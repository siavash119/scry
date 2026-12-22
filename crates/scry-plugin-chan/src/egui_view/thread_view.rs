//! Unified `PostStream` (`Thread` and `PluginMerged` `Container`) across `All`, `ImagesOnly`,
//! `SelectedOnly`, and `Gallery` modes, plus `render_posts_unvirtualized` for offscreen
//! `PostScreenshot` reuse by Ticket `05`.

use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use scry_core::{ImageScalingMode, TabId};
use scry_egui::{
    AppPalette, CardSlotRects, EguiViewContext, PluginSnapshot, compute_egui_stream_geometry_key,
    mark_card_pointer_consumed, media_key_to_uri, reset_card_interaction_flags,
    trilinear_mipmap_texture_options, was_card_pointer_consumed,
};
use scry_plugin_sdk::{MediaStore, ScrollOp};
use egui::{
    Align, CornerRadius, CursorIcon, Frame, Id, Image, Margin, RichText, Sense,
    Stroke, Ui, Vec2,
};

use crate::core::geometry::{
    GALLERY_CARD_OUTER_WIDTH, GRID_CARD_GAP, GRID_VIEWPORT_PADDING, GalleryMediaKindPill,
    GalleryTileRef, StreamPostGeometryParams, compute_attachment_gallery_card_metrics,
    compute_stream_post_card_geometry_with_measurer, project_attachment_overlay_pills,
    project_gallery_tiles, project_stream_gallery_tiles_for_posts, source_thread_badge_for_site,
};
use crate::core::screenshot::ChanScreenshotJob;
use crate::core::{ChanCore, Message, PostStreamMessage, StreamViewport, TabSession};
use crate::egui_view::media::format_filesize;
use crate::egui_view::post_card::{StreamCardEnv, render_stream_post_card};
use crate::egui_view::state::ChanEguiTabCache;
use crate::egui_view::{
    egui_gallery_card_id, ui_chan_toolbar, ui_toolbar_button, ui_toolbar_filter_input,
    ui_toolbar_pill, ui_toolbar_refresh_button, ui_toolbar_toggle_button,
};
use crate::model::session::{StreamPostRef, ThreadViewMode};
use crate::model::tab::{ChanRoute, TabKind};

/// Variant distinguishing a single `Thread` stream from a `PluginMerged` `Container` stream.
#[derive(Clone, Copy)]
pub enum EguiPostStreamVariant<'a> {
    Thread {
        board_code: &'a str,
        thread_no: u64,
        auto_update: bool,
        auto_update_secs: u64,
        unread_count: usize,
        is_dead: bool,
    },
    Container {
        container_title: &'a str,
        child_thread_count: usize,
    },
}

impl<'a> EguiPostStreamVariant<'a> {
    pub fn is_container(&self) -> bool {
        matches!(self, Self::Container { .. })
    }

    pub fn default_board(&self) -> &'a str {
        match self {
            Self::Thread { board_code, .. } => board_code,
            Self::Container { .. } => "",
        }
    }

    pub fn tab_kind(&self) -> TabKind {
        match self {
            Self::Thread {
                board_code,
                thread_no,
                ..
            } => TabKind::View(ChanRoute::Thread {
                board_code: (*board_code).to_string(),
                thread_no: *thread_no,
                title: String::new(),
                site: "4chan".to_string(),
            }),
            Self::Container { .. } => TabKind::Container,
        }
    }
}

/// Renders the shared `scry_egui::AuthRecoveryBanner` for `ChanPlugin` thread, board, catalog,
/// and inline cross-quote challenge states.
#[allow(clippy::too_many_arguments)]
pub(crate) fn show_chan_auth_recovery_banner_egui(
    ui: &mut Ui,
    tab_id: Option<TabId>,
    base_state: &scry_core::AuthRecoveryState,
    cookie_store: &scry_plugin_sdk::SharedCookieStore,
    is_private: bool,
    cross_child_key: Option<u64>,
    font_scale: f32,
    p: &AppPalette,
    out_messages: &mut Vec<Message>,
) {
    let unmatched =
        cookie_store.has_unverified_clearance_ua_in_context(&base_state.domain, is_private);
    let state = base_state.clone().with_unmatched_user_agent(unmatched);
    let active_src = cookie_store.cookie_import_source();
    let src_opts = cookie_store.available_import_sources();
    let resp = scry_egui::AuthRecoveryBanner::new(&state, p)
        .id_salt(("chan_egui_auth_recovery", tab_id, cross_child_key))
        .font_scale(font_scale)
        .import_source(&active_src, &src_opts)
        .show(ui);
    if let Some(action) = resp.action {
        mark_card_pointer_consumed(ui.ctx());
        out_messages.push(Message::PostStream(PostStreamMessage::AuthRecovery {
            cross_child_key,
            domain: state.domain,
            browser_url: state.browser_url,
            action,
        }));
    }
}

/// Renders a `Thread` or `PluginMerged` `Container` tab surface, including the top toolbar,
/// view-mode switcher (`All`, `ImagesOnly`, `Gallery`, `SelectedOnly`), in-page search match
/// highlights, virtualized `VirtualList` stream, and `MiddleClickAutoScroll`.
#[allow(clippy::too_many_arguments)]
pub fn ui_post_stream(
    ui: &mut Ui,
    tab_cache: &mut ChanEguiTabCache,
    core: &ChanCore,
    tab_id: TabId,
    variant: EguiPostStreamVariant<'_>,
    snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
    ctx: &EguiViewContext<'_>,
    out_messages: &mut Vec<Message>,
) {
    let p = ctx.palette;
    let session = snap.tab(tab_id).unwrap_or(&core.default_state);
    let is_private = ctx.is_private || core.is_tab_private(snap.tabs, snap.topology(), tab_id);
    let tab_kind = variant.tab_kind();
    let font_scale = scry_core::post_font_scale(ctx.post_font_size);
    let width_mode = core.settings.post_card_width_mode;
    let max_card_width = core.settings.effective_post_card_max_width();

    tab_cache.sync_session_frame_checks(session, &tab_kind, &core.compiled_filters);

    let view_mode = session.view_mode();
    let stream_opt = session.post_stream_with_board(variant.default_board());
    let stream_index = session.stream_index();
    let total_posts = stream_opt.as_ref().map_or(0, |s| s.len());
    let total_images = stream_index.total_images;

    // 1. Top Toolbar
    let selected_count = session.selected_posts().len();
    ui_chan_toolbar(
        ui,
        &p,
        out_messages,
        |left_ui, out_messages| {
            match variant {
                EguiPostStreamVariant::Thread {
                    board_code,
                    thread_no,
                    unread_count,
                    is_dead,
                    ..
                } => {
                    if ui_toolbar_button(left_ui, &format!("← /{board_code}/"), &p).clicked() {
                        out_messages.push(Message::PostStream(PostStreamMessage::BackToBoard));
                    }
                    left_ui.label(
                        RichText::new(format!("Thread #{thread_no}"))
                            .size(14.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui_toolbar_pill(left_ui, &format!("{total_posts} posts"), &p);
                    ui_toolbar_pill(left_ui, &format!("{total_images} images"), &p);
                    if let Some(unique_pill) = session.thread_unique_posters_pill() {
                        ui_toolbar_pill(left_ui, &unique_pill, &p);
                    }

                    if is_dead {
                        let _ = scry_egui::universal_card_colored_pill(
                            left_ui,
                            "404",
                            11.0,
                            egui::vec2(7.0, 2.0),
                            4,
                            p.danger,
                            Stroke::NONE,
                            scry_egui::contrast_text_on_color(&p, p.danger),
                        );
                    }
                    if let Some(domain) = session
                        .thread_data()
                        .and_then(|t| t.external_archive_source.as_deref())
                    {
                        let pill_resp = egui::Frame::new()
                            .fill(p.bg_card)
                            .stroke(egui::Stroke::new(1.0, p.border_color))
                            .corner_radius(4.0)
                            .inner_margin(egui::Margin::symmetric(7, 3))
                            .show(left_ui, |pill_ui| {
                                pill_ui.horizontal(|row_ui| {
                                    row_ui.spacing_mut().item_spacing.x = 5.0;
                                    scry_egui::icons::egui_icon(
                                        row_ui,
                                        scry_core::IconId::BoxArchive,
                                        10.5,
                                        p.text_muted,
                                    );
                                    row_ui.label(
                                        RichText::new(domain).size(11.0).color(p.text_muted),
                                    );
                                });
                            });
                        scry_egui::toolbar::record_toolbar_item_width(
                            left_ui,
                            pill_resp.response.rect.width(),
                        );
                    }

                    if let Some(action) = scry_egui::ui_archive_toolbar_controls(
                        left_ui,
                        session.archive_state(),
                        is_private,
                        !session.is_fully_archived(),
                        &p,
                    ) {
                        match action {
                            scry_egui::ArchiveToolbarAction::ToggleArchive => {
                                out_messages.push(Message::PostStream(
                                    PostStreamMessage::ToggleArchiveThread,
                                ));
                            }
                            scry_egui::ArchiveToolbarAction::ArchiveFullMedia => {
                                out_messages.push(Message::PostStream(
                                    PostStreamMessage::ArchiveThreadFullMedia,
                                ));
                            }
                        }
                    }

                    if unread_count > 0 {
                        let unread_you = session.unread_you_count();
                        let badge_lbl = if unread_you > 0 {
                            format!("▼ +{unread_count} new ({unread_you} You)")
                        } else {
                            format!("▼ +{unread_count} new")
                        };
                        let badge_bg = if unread_you > 0 {
                            p.accent_orange
                        } else {
                            p.accent_green
                        };
                        let badge_fg = scry_egui::contrast_text_on_color(&p, badge_bg);
                        let btn = egui::Button::new(
                            RichText::new(badge_lbl).size(12.0).color(badge_fg),
                        )
                        .fill(badge_bg)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(4));
                        if left_ui.add(btn).clicked() {
                            out_messages
                                .push(Message::PostStream(PostStreamMessage::JumpToNewPosts));
                        }
                    }
                }
                EguiPostStreamVariant::Container {
                    container_title,
                    child_thread_count,
                } => {
                    scry_egui::icons::egui_icon(
                        left_ui,
                        scry_core::IconId::Folder,
                        13.5,
                        p.text_primary,
                    );
                    left_ui.label(
                        RichText::new(container_title)
                            .size(14.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui_toolbar_pill(left_ui, &format!("{child_thread_count} threads"), &p);
                    ui_toolbar_pill(left_ui, &format!("{total_posts} posts"), &p);
                    ui_toolbar_pill(left_ui, &format!("{total_images} images"), &p);
                    if let Some(unique_pill) = session.thread_unique_posters_pill() {
                        ui_toolbar_pill(left_ui, &unique_pill, &p);
                    }
                }
            }

            if ui_toolbar_refresh_button(left_ui, session.manual_refresh_wave(), &p).clicked() {
                out_messages.push(Message::PostStream(PostStreamMessage::Refresh));
            }

            let you_reply_count = session
                .visible_you_reply_indices(&tab_kind, &core.compiled_filters)
                .len();
            if you_reply_count > 0
                && scry_egui::icons::egui_toolbar_icon_label_button(
                    left_ui,
                    scry_core::IconId::Reply,
                    &format!("{you_reply_count} (You)"),
                    &p,
                )
                .clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::JumpToNextYouReply));
            }

            if scry_egui::icons::egui_toolbar_icon_toggle_button(
                left_ui,
                scry_core::IconId::Pen,
                "Reply",
                session.draft().is_open,
                &p,
            )
            .clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::ToggleQuickReply));
            }

            let shot_lbl = if selected_count > 0 {
                format!("Selected ({selected_count})")
            } else {
                "Post".to_string()
            };
            if scry_egui::icons::egui_toolbar_icon_label_button(
                left_ui,
                scry_core::IconId::Camera,
                &shot_lbl,
                &p,
            )
            .clicked()
            {
                out_messages.push(Message::PostStream(
                    PostStreamMessage::ScreenshotSelectedPosts,
                ));
            }
            if scry_egui::icons::egui_toolbar_icon_label_button(
                left_ui,
                scry_core::IconId::Camera,
                "Thread",
                &p,
            )
            .clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::ScreenshotThread));
            }
            if selected_count > 0
                && scry_egui::icons::egui_toolbar_icon_label_button(
                    left_ui,
                    scry_core::IconId::Xmark,
                    &format!("Clear ({selected_count})"),
                    &p,
                )
                .clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::ClearSelectedPosts));
            }
        },
        |right_ui, out_messages| {
            // Right-aligned controls in left-to-right visual order
            if ui_toolbar_toggle_button(
                right_ui,
                "All Posts",
                view_mode == ThreadViewMode::All,
                &p,
            )
            .clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::ViewModeChanged(
                    ThreadViewMode::All,
                )));
            }
            if scry_egui::icons::egui_toolbar_icon_toggle_button(
                right_ui,
                scry_core::IconId::Camera,
                "Images",
                view_mode == ThreadViewMode::ImagesOnly,
                &p,
            )
            .clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::ViewModeChanged(
                    ThreadViewMode::ImagesOnly,
                )));
            }
            if scry_egui::icons::egui_toolbar_icon_toggle_button(
                right_ui,
                scry_core::IconId::Image,
                "Gallery",
                view_mode == ThreadViewMode::Gallery,
                &p,
            )
            .clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::ViewModeChanged(
                    ThreadViewMode::Gallery,
                )));
            }

            let sel_lbl = if selected_count > 0 {
                format!("Selected ({selected_count})")
            } else {
                "Selected".to_string()
            };
            let sel_target = if view_mode == ThreadViewMode::SelectedOnly {
                ThreadViewMode::All
            } else {
                ThreadViewMode::SelectedOnly
            };
            if scry_egui::icons::egui_toolbar_icon_toggle_button(
                right_ui,
                scry_core::IconId::Check,
                &sel_lbl,
                view_mode == ThreadViewMode::SelectedOnly,
                &p,
            )
            .clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::ViewModeChanged(
                    sel_target,
                )));
            }

            if let Some(next_filter) =
                ui_toolbar_filter_input(right_ui, tab_id, session.search_filter(), &p)
            {
                out_messages.push(Message::PostStream(PostStreamMessage::FilterChanged(
                    next_filter,
                )));
            }

            if let EguiPostStreamVariant::Container { .. } = variant {
                let bg_wave = session.background_refresh_wave();
                if bg_wave.is_active() {
                    let pill_resp = egui::Frame::new()
                        .fill(p.bg_card)
                        .stroke(egui::Stroke::new(1.0, p.border_color))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(7, 3))
                        .show(right_ui, |pill_ui| {
                            pill_ui.horizontal(|row_ui| {
                                row_ui.spacing_mut().item_spacing.x = 5.0;
                                scry_egui::icons::egui_icon(
                                    row_ui,
                                    scry_core::IconId::Clock,
                                    11.0,
                                    p.text_muted,
                                );
                                row_ui.label(
                                    egui::RichText::new(bg_wave.auto_button_label("Auto"))
                                        .size(11.0)
                                        .color(p.text_muted),
                                );
                            });
                        });
                    scry_egui::toolbar::record_toolbar_item_width(
                        right_ui,
                        pill_resp.response.rect.width(),
                    );
                }
            }

            if let EguiPostStreamVariant::Thread {
                auto_update,
                auto_update_secs,
                is_dead,
                ..
            } = variant
            {
                if is_dead {
                    let (_, ctrl_pt, _, _) = scry_egui::theme::ui_chrome_font_sizes(right_ui);
                    let r = scry_egui::icons::egui_toolbar_icon_label_button_sized(
                        right_ui,
                        scry_core::IconId::Clock,
                        "Auto: OFF (Dead)",
                        0.0,
                        ctrl_pt,
                        false,
                        &scry_egui::icons::IconButtonStyle::toolbar_disabled(&p),
                    );
                    scry_egui::toolbar::record_toolbar_item_width(right_ui, r.rect.width());
                } else {
                    let lbl = if auto_update {
                        format!("Auto ({auto_update_secs}s): ON")
                    } else {
                        format!("Auto ({auto_update_secs}s): OFF")
                    };
                    if scry_egui::icons::egui_toolbar_icon_toggle_button(
                        right_ui,
                        scry_core::IconId::Clock,
                        &lbl,
                        auto_update,
                        &p,
                    )
                    .clicked()
                    {
                        out_messages.push(Message::PostStream(PostStreamMessage::ToggleAutoUpdate));
                    }
                }
            }
        },
    );

    // Compute in-page search match indices if active
    let highlight_matches: BTreeSet<usize> = if session.in_page_search_highlight()
        && !session.in_page_search_query().trim().is_empty()
    {
        session
            .matching_visible_post_indices(variant.default_board(), &core.compiled_filters)
            .into_iter()
            .collect()
    } else {
        BTreeSet::new()
    };

    let vp_rect_avail = ui.available_rect_before_wrap();
    let vp_w = vp_rect_avail.width().max(240.0);
    let vp_h = vp_rect_avail.height().max(200.0);

    // Floating active-PosterId overlay chip (zero toolbar height/width shift).
    ui_poster_id_overlay_chip(ui.ctx(), tab_id, vp_rect_avail, session, &p, out_messages);
    let hover_slot_id = crate::egui_view::egui_chan_hover_preview_slot_id(tab_id);
    ui.ctx().data_mut(|d| {
        d.remove_temp::<(String, egui::Pos2)>(hover_slot_id);
    });

    // 2. Gallery View Mode
    if view_mode == ThreadViewMode::Gallery {
        render_gallery_mode_body(
            ui,
            tab_cache,
            core,
            tab_id,
            variant,
            session,
            is_private,
            snap.media,
            &p,
            font_scale,
            ctx.timestamp_display_mode,
            ctx.scroll,
            out_messages,
        );
        return;
    }

    // 2.5 Inline AuthRecoveryBanner (when a previously loaded thread hits a challenge on refresh)
    if stream_opt.is_some()
        && let Some(rec) = session.auth_recovery()
    {
        let is_priv = core.is_tab_private(snap.tabs, snap.topology(), tab_id);
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                show_chan_auth_recovery_banner_egui(
                    ui,
                    Some(tab_id),
                    rec,
                    core.cookie_store.shared(),
                    is_priv,
                    None,
                    font_scale,
                    &p,
                    out_messages,
                );
            });
    }

    // 3. Empty / Loading / 404 / AuthRecoveryBanner States when stream is None
    let Some(ref stream) = stream_opt else {
        if let Some(rec) = session.auth_recovery() {
            let is_priv = core.is_tab_private(snap.tabs, snap.topology(), tab_id);
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(24, 28))
                .show(ui, |ui| {
                    show_chan_auth_recovery_banner_egui(
                        ui,
                        Some(tab_id),
                        rec,
                        core.cookie_store.shared(),
                        is_priv,
                        None,
                        font_scale,
                        &p,
                        out_messages,
                    );
                });
            return;
        }
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            match variant {
                EguiPostStreamVariant::Thread { is_dead: true, .. } => {
                    ui.label(RichText::new("404 Not Found").size(22.0).color(p.danger));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "This thread does not exist or has been pruned from the server.",
                        )
                        .size(13.0)
                        .color(p.text_secondary),
                    );
                }
                EguiPostStreamVariant::Thread { is_dead: false, .. } => {
                    ui.label(
                        RichText::new("Loading thread posts...")
                            .size(14.0)
                            .color(p.text_muted),
                    );
                }
                EguiPostStreamVariant::Container {
                    child_thread_count, ..
                } => {
                    let msg = if child_thread_count == 0 {
                        "No child threads inside this container. Add threads to view merged posts!"
                    } else {
                        "Loading merged child thread posts..."
                    };
                    ui.label(RichText::new(msg).size(14.0).color(p.text_muted));
                }
            }
        });
        return;
    };

    let vis = session.stream_visibility(variant.default_board(), &core.compiled_filters);
    let visible_items: Vec<StreamPostRef<'_>> = vis
        .visible_indices
        .iter()
        .filter_map(|&idx| stream.get(idx))
        .collect();

    if visible_items.is_empty() && view_mode == ThreadViewMode::SelectedOnly {
        ui.vertical_centered(|ui| {
            ui.add_space(36.0);
            ui.label(
                RichText::new(
                    "No selected posts to display. Click ☐ on a post header to select posts.",
                )
                .size(14.0)
                .color(p.text_muted),
            );
        });
        return;
    }

    // 4. Synchronize VirtualList geometry keys (preserving measured card heights across view_mode
    // switches while resetting VirtualList row offsets when filter/view_mode changes!)
    let mut width_hasher = std::collections::hash_map::DefaultHasher::new();
    variant.is_container().hash(&mut width_hasher);
    ctx.timestamp_display_mode.hash(&mut width_hasher);
    ((ui.ctx().pixels_per_point() * 1000.0).round() as u32).hash(&mut width_hasher);
    let width_geom_key = compute_egui_stream_geometry_key(
        vp_w,
        vp_h,
        font_scale,
        width_mode,
        max_card_width,
        width_hasher.finish(),
        false,
    );

    let mut filter_hasher = std::collections::hash_map::DefaultHasher::new();
    width_geom_key.hash(&mut filter_hasher);
    (view_mode as u8).hash(&mut filter_hasher);
    session.search_filter().hash(&mut filter_hasher);
    session.show_archive_subposts().hash(&mut filter_hasher);
    session.poster_id_filter_only().hash(&mut filter_hasher);
    if session.poster_id_filter_only() {
        session.active_poster_id().hash(&mut filter_hasher);
    }
    vis.filters_sig.hash(&mut filter_hasher);
    let geom_key = filter_hasher.finish();

    tab_cache
        .post_stream
        .ensure_geometry_keys(width_geom_key, geom_key);

    let mut per_post_est_hasher = std::collections::hash_map::DefaultHasher::new();
    width_geom_key.hash(&mut per_post_est_hasher);
    session
        .stream()
        .expansion_state_hash()
        .hash(&mut per_post_est_hasher);
    vis.filters_sig.hash(&mut per_post_est_hasher);
    session.nested_quotes().len().hash(&mut per_post_est_hasher);
    session.you_posts().len().hash(&mut per_post_est_hasher);
    session
        .delete_confirm()
        .map(|d| d.post_no)
        .hash(&mut per_post_est_hasher);
    let per_post_est_key = per_post_est_hasher.finish();

    let mut est_hasher = std::collections::hash_map::DefaultHasher::new();
    geom_key.hash(&mut est_hasher);
    per_post_est_key.hash(&mut est_hasher);
    session.revisions().stream_items_epoch.hash(&mut est_hasher);
    let est_state_key = est_hasher.finish();

    let focused_item_key = vis
        .visible_indices
        .binary_search(&session.focused_idx())
        .ok()
        .and_then(|vis_i| visible_items.get(vis_i))
        .map(|it| it.post.stream_key());
    tab_cache.post_stream.set_focused_item_key(focused_item_key);

    let geom_params = StreamPostGeometryParams {
        is_container: variant.is_container(),
        font_scale,
        viewport_width: vp_w,
        viewport_height: vp_h,
        width_mode,
        max_card_width,
        timestamp_display_mode: ctx.timestamp_display_mode,
    };

    let env = StreamCardEnv {
        tab_id: Some(tab_id),
        is_container: variant.is_container(),
        repo: &core.repo,
        is_private,
        media_store: snap.media,
        session,
        stream,
        stream_index: &stream_index,
        palette: &p,
        font_scale,
        width_mode,
        max_card_width,
        viewport_width: vp_w,
        viewport_height: vp_h,
        image_scaling_mode: ctx.image_scaling_mode,
        timestamp_display_mode: ctx.timestamp_display_mode,
        show_flag_names: core.settings.show_flag_names,
        hint_mode: ctx.hint_mode,
        for_screenshot: false,
    };

    let mut nested_slots: Vec<crate::egui_view::post_card::NestedSlotEntry> = Vec::new();
    let ChanEguiTabCache {
        post_stream,
        rich_comments,
        ..
    } = tab_cache;
    post_stream.set_scroll_prefs(ctx.scroll);

    let actual_vp_rect = post_stream.show_virtual_cards_estimated(
        ui,
        (
            "chan_egui_post_stream",
            tab_id,
            variant.is_container(),
            view_mode as u8,
        ),
        per_post_est_key,
        est_state_key,
        visible_items.len(),
        |vis_i| visible_items[vis_i].post.stream_key(),
        |vis_i, _| {
            let item = &visible_items[vis_i];
            compute_stream_post_card_geometry_with_measurer(
                session,
                Some(stream),
                item,
                &stream_index,
                geom_params,
                false,
                false,
                None,
            )
            .1
        },
        12.0,
        12.0,
        12.0,
        &p,
        |row_ui, vis_i| {
            let item = visible_items[vis_i];
            let is_matched = highlight_matches.contains(&item.index);
            let card_resp = render_stream_post_card(
                row_ui,
                env,
                item.post,
                item.index,
                item.board_code,
                item.thread_no,
                is_matched,
                Some(rich_comments),
                &mut nested_slots,
                out_messages,
            );
            let stream_key = item.post.stream_key();
            if !card_resp.media_slot_rects.is_empty() {
                nested_slots.push((
                    stream_key,
                    None,
                    CardSlotRects {
                        card_rect: card_resp.card_rect,
                        body_rect: card_resp.body_rect,
                        media_rect: card_resp.media_rect,
                    },
                    card_resp.media_slot_rects,
                ));
            }
            (
                stream_key,
                CardSlotRects {
                    card_rect: card_resp.card_rect,
                    body_rect: card_resp.body_rect,
                    media_rect: card_resp.media_rect,
                },
            )
        },
    );

    for (root_no, sub_path, slots, media_rects) in nested_slots {
        if sub_path.is_some() {
            tab_cache
                .post_stream
                .record_slot_rects(root_no, sub_path.clone(), slots);
        }
        tab_cache
            .post_stream
            .record_media_attachment_rects(root_no, sub_path, &media_rects);
    }

    // Sync viewport metrics back to ChanCore TabSession when changed outside deadband
    let actual_scroll_y = tab_cache.post_stream.stream.scroll_y;
    let actual_content_h = tab_cache.post_stream.stream.content_height;
    if !tab_cache.post_stream.is_stabilizing_scroll()
        && !tab_cache.post_stream.is_catching_up_rows()
        && (!session.stream().is_within_scroll_deadband(
            actual_scroll_y,
            actual_vp_rect.width(),
            actual_vp_rect.height(),
            actual_content_h,
        ) || session.stream().pending_scroll_realign.is_some())
    {
        let suppress_focus_clamp = tab_cache.post_stream.take_core_clamp_suppression();
        let cur_focused_vis = vis
            .visible_indices
            .binary_search(&session.focused_idx())
            .ok();
        let clamped_focused_idx = if suppress_focus_clamp {
            None
        } else {
            tab_cache
                .post_stream
                .resolve_clamped_focus_from_slots(
                    cur_focused_vis,
                    session.focused_nested_path(),
                    actual_vp_rect,
                    visible_items.len(),
                    |vis_i| visible_items[vis_i].post.stream_key(),
                )
                .and_then(|vis_i| visible_items.get(vis_i).map(|it| it.index))
        };
        out_messages.push(Message::PostStream(PostStreamMessage::Scrolled(
            StreamViewport {
                scroll_y: actual_scroll_y,
                viewport_y: actual_vp_rect.min.y,
                viewport_width: actual_vp_rect.width(),
                viewport_height: actual_vp_rect.height(),
                grid_inner_width: None,
                content_height: actual_content_h,
                suppress_focus_clamp,
                clamped_focused_idx,
            },
        )));
    }

    // Floating `QuoteHoverPreview` popup + 150ms debounced cross-thread fetch trigger.
    let last_key_id = egui::Id::unique(("scry_chan_last_hover_key", tab_id));
    let active_hover = if ctx.quote_hover_preview
        && ctx.hint_mode.is_none()
        && !scry_egui::should_dismiss_quote_hover_this_frame(ui.ctx())
    {
        ui.ctx()
            .data(|d| d.get_temp::<(String, egui::Pos2)>(hover_slot_id))
    } else {
        None
    };
    let next_key = active_hover.as_ref().map(|(k, _)| k.clone());
    let prev_key: Option<String> = ui.ctx().data(|d| d.get_temp::<String>(last_key_id));
    if prev_key != next_key {
        ui.ctx().data_mut(|d| match &next_key {
            Some(k) => {
                d.insert_temp(last_key_id, k.clone());
            }
            None => {
                d.remove_temp::<String>(last_key_id);
            }
        });
        out_messages.push(Message::PostStream(PostStreamMessage::QuoteHoverChanged {
            tab_id,
            key: next_key,
        }));
    }
    if let Some((ref key, pos)) = active_hover
        && stream_opt.is_some()
    {
        let default_board = variant.default_board();
        let scoped_repo = core.repo.for_site(session.active_site_id());
        if let Some(card) = crate::core::quote_hover::resolve_chan_quote_hover_preview_card(
            key,
            default_board,
            session,
            Some(&scoped_repo),
            is_private,
            ctx.timestamp_display_mode,
        ) {
            scry_egui::show_quote_hover_preview(
                ui.ctx(),
                pos,
                &card,
                &p,
                font_scale,
                Some(snap.media),
            );
        }
    }
}

fn exact_egui_gallery_tile_height(
    att: &crate::model::api::post::PostAttachment,
    font_scale: f32,
    gallery_layout_mode: crate::model::settings::GalleryLayoutMode,
) -> f32 {
    compute_attachment_gallery_card_metrics(att, font_scale, gallery_layout_mode).egui_outer_height
}

#[allow(clippy::too_many_arguments)]
fn render_gallery_mode_body(
    ui: &mut Ui,
    tab_cache: &mut ChanEguiTabCache,
    core: &ChanCore,
    tab_id: TabId,
    variant: EguiPostStreamVariant<'_>,
    session: &TabSession,
    is_private: bool,
    media_store: &MediaStore,
    palette: &AppPalette,
    font_scale: f32,
    timestamp_display_mode: scry_core::TimestampDisplayMode,
    scroll_prefs: scry_core::ScrollPrefs,
    out_messages: &mut Vec<Message>,
) {
    let smooth_keyboard_scrolling = scroll_prefs.smooth_keyboard;
    reset_card_interaction_flags(ui.ctx());
    let p = *palette;
    let pre_rect = ui.available_rect_before_wrap();
    let vp_h = pre_rect.height().max(200.0);

    let wheel_scrolled = ui.input(|i| i.smooth_scroll_delta.y.abs() > 0.1);
    if wheel_scrolled {
        tab_cache.gallery_suppress_next_clamp = false;
    }

    if tab_cache.gallery_scroll.pending_ops.iter().any(|op| {
        matches!(
            op,
            ScrollOp::SnapTop | ScrollOp::SnapBottom | ScrollOp::AlignItem { .. }
        )
    }) {
        tab_cache.gallery_suppress_next_clamp = true;
    }

    let mut rendered_gallery_cards: Vec<(usize, egui::Rect)> = Vec::new();
    let mut rendered_avail_w: Option<f32> = None;
    let mut content_origin_y = 0.0_f32;
    let stream_opt = session.post_stream_with_board(variant.default_board());
    let pad_i8 = GRID_VIEWPORT_PADDING.round() as i8;
    let surf = tab_cache.gallery_scroll.show_viewport(
        ui,
        ("chan_egui_gallery_scroll", tab_id, variant.is_container()),
        smooth_keyboard_scrolling,
        scroll_prefs.focus_alignment,
        &p,
        |ui, rel_viewport, scroll_plan| {
        content_origin_y = ui.min_rect().min.y;
        Frame::NONE.inner_margin(Margin::same(pad_i8)).show(ui, |ui| {
            let Some(ref stream) = stream_opt else {
                ui.label(
                    RichText::new("Loading gallery media...")
                        .size(14.0)
                        .color(p.text_muted),
                );
                return;
            };

            let vis = session.stream_visibility(variant.default_board(), &core.compiled_filters);
            let gallery_tiles: Vec<GalleryTileRef<'_>> =
                project_gallery_tiles(stream, &vis.visible_indices);

            if gallery_tiles.is_empty() {
                ui.label(
                    RichText::new("No media attachments match the current filter.")
                        .size(14.0)
                        .color(p.text_muted),
                );
                return;
            };

            let avail_w = ui.available_width();
            rendered_avail_w = Some((avail_w - 4.0).max(GALLERY_CARD_OUTER_WIDTH));
            let gallery_layout_mode = core.settings.gallery_layout_mode;
            let grid_layout = scry_core::UniformGridLayout::from_item_heights(
                gallery_tiles.len(),
                avail_w - 4.0,
                GALLERY_CARD_OUTER_WIDTH,
                GRID_CARD_GAP,
                GRID_CARD_GAP,
                |flat_idx| {
                    exact_egui_gallery_tile_height(
                        &gallery_tiles[flat_idx].attachment,
                        font_scale,
                        gallery_layout_mode,
                    )
                },
            );

            let rendered = scry_egui::show_virtual_uniform_grid_rows(
                ui,
                rel_viewport,
                GRID_VIEWPORT_PADDING,
                vp_h,
                avail_w,
                &grid_layout,
                12,
                scroll_plan,
                |flat_idx| gallery_tiles[flat_idx].tile_key,
                |flat_idx| {
                    exact_egui_gallery_tile_height(
                        &gallery_tiles[flat_idx].attachment,
                        font_scale,
                        gallery_layout_mode,
                    )
                },
                |row_ui, flat_idx| {
                    render_single_gallery_tile(
                        row_ui,
                        Some(tab_id),
                        variant.is_container(),
                        &core.repo,
                        is_private,
                        media_store,
                        session,
                        &gallery_tiles[flat_idx],
                        font_scale,
                        gallery_layout_mode,
                        timestamp_display_mode,
                        &p,
                        false,
                        out_messages,
                    )
                },
            );
            for (flat_idx, rect) in rendered {
                rendered_gallery_cards.push((gallery_tiles[flat_idx].item.index, rect));
            }
        });
        },
    );

    if surf.autoscroll_active {
        tab_cache.gallery_suppress_next_clamp = false;
    }
    let actual_vp = surf.viewport_rect;
    let actual_scroll_y = surf.scroll_y;
    let actual_content_h = surf.content_height;
    let prev_gallery_y = surf.prev_scroll_y;
    let grid_inner_changed = match (session.grid_inner_width(), rendered_avail_w) {
        (Some(prev), Some(cur)) => (prev - cur).abs() >= 1.0,
        (None, Some(_)) => true,
        _ => false,
    };
    let _ = vp_h;

    if !surf.deferred_scroll_issued
        && (grid_inner_changed
            || (prev_gallery_y - actual_scroll_y).abs() >= 1.0
            || (session.scroll_y() - actual_scroll_y).abs() >= 1.0
            || (session.viewport_width() - actual_vp.width()).abs() >= 1.0
            || (session.viewport_height() - actual_vp.height()).abs() >= 1.0)
    {
        let suppress_focus_clamp = std::mem::take(&mut tab_cache.gallery_suppress_next_clamp);
        let laid_out_scroll_y = (actual_vp.min.y - content_origin_y).max(0.0);
        let post_layout_dy = actual_scroll_y - laid_out_scroll_y;
        if post_layout_dy.abs() > 0.5 {
            for (_, r) in &mut rendered_gallery_cards {
                *r = r.translate(Vec2::new(0.0, -post_layout_dy));
            }
        }
        let clamped_focused_idx = if suppress_focus_clamp {
            None
        } else {
            scry_egui::resolve_clamped_focus_by_rects(
                Some(session.focused_idx()),
                actual_vp,
                &rendered_gallery_cards,
            )
        };
        out_messages.push(Message::PostStream(PostStreamMessage::Scrolled(
            StreamViewport {
                scroll_y: actual_scroll_y,
                viewport_y: actual_vp.min.y,
                viewport_width: actual_vp.width(),
                viewport_height: actual_vp.height(),
                grid_inner_width: rendered_avail_w,
                content_height: actual_content_h,
                suppress_focus_clamp,
                clamped_focused_idx,
            },
        )));
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_single_gallery_tile(
    ui: &mut Ui,
    tab_id: Option<TabId>,
    is_container: bool,
    repo: &crate::model::repository::ChanRepository,
    is_private: bool,
    media_store: &MediaStore,
    session: &TabSession,
    tile: &GalleryTileRef<'_>,
    font_scale: f32,
    gallery_layout_mode: crate::model::settings::GalleryLayoutMode,
    timestamp_display_mode: scry_core::TimestampDisplayMode,
    palette: &AppPalette,
    for_screenshot: bool,
    out_messages: &mut Vec<Message>,
) -> egui::Rect {
    let p = *palette;
    let scale = font_scale.clamp(0.5, 3.0);
    let item = tile.item;
    let post = item.post;
    let att = tile.attachment.as_ref();
    let att_idx = tile.attachment_idx;
    let p_no = post.no;
    let p_key = post.stream_key();
    let active_att = session.active_attachment_at_path(&[p_key], tile.attachment_count);
    let is_focused =
        !for_screenshot && item.index == session.focused_idx() && att_idx == active_att;
    let is_selected = !for_screenshot && session.is_post_selected(p_no);

    let metrics = compute_attachment_gallery_card_metrics(att, scale, gallery_layout_mode);
    let border_col = if is_focused { p.accent } else { p.border_color };
    let border_w: f32 = if is_focused { 2.0 } else { 1.0 };
    let custom_border = border_w > 1.0;
    let inner_w: f32 = metrics.outer_width - 16.0 - 2.0;
    let header_h = metrics.header_h;
    let fname_h = metrics.fname_h;
    let meta_h = metrics.meta_h;

    let mut prepared = Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(
            1.0,
            if custom_border {
                egui::Color32::TRANSPARENT
            } else {
                border_col
            },
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .begin(ui);

    let mut thumb_clicked = false;
    let mut thumb_right_clicked = false;
    let mut inner_btn_clicked = false;

    {
        let root_cui = &mut prepared.content_ui;
        root_cui.set_min_width(inner_w);
        root_cui.set_max_width(inner_w);
        root_cui.vertical(|cui| {
            cui.set_min_width(inner_w);
            cui.set_max_width(inner_w);
            let inner_top = cui.max_rect().min;
            let inner_clip = cui
                .clip_rect()
                .intersect(egui::Rect::from_min_size(inner_top, Vec2::new(inner_w, 10_000.0)));
            cui.set_clip_rect(inner_clip);
            cui.spacing_mut().item_spacing.y = 4.0;

            // 1. Header row (strictly bounded to `inner_w` x `header_h`)
            cui.allocate_ui_with_layout(
                Vec2::new(inner_w, header_h),
                egui::Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_size(Vec2::new(inner_w, header_h));
                    ui.set_max_size(Vec2::new(inner_w, header_h));
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if !for_screenshot
                        && scry_egui::universal_card_select_checkbox_toggled(
                            ui,
                            is_selected,
                            10.0,
                            2,
                            &p,
                        )
                    {
                        inner_btn_clicked = true;
                        out_messages.push(Message::PostStream(
                            PostStreamMessage::ToggleSelectPost(p_no),
                        ));
                    }

                    let num_str = if tile.attachment_count >= 2 {
                        format!("#{p_no} [{}/{}]", att_idx + 1, tile.attachment_count)
                    } else {
                        format!("#{p_no}")
                    };

                    if is_container {
                        let rem_before_badge = ui.available_width().max(40.0);
                        let num_font =
                            egui::FontId::proportional((11.0 * scale).round().max(8.0));
                        let num_w = ui.fonts_mut(|f| {
                            f.layout_no_wrap(num_str.clone(), num_font.clone(), p.text_secondary)
                                .size()
                                .x
                        });
                        let badge_max_w = (rem_before_badge - num_w - 14.0).max(36.0);
                        let src_badge = source_thread_badge_for_site(
                            item.site_id,
                            &repo.site().id,
                            item.board_code,
                            item.thread_no,
                            scale,
                        );
                        Frame::NONE
                            .fill(p.bg_input)
                            .stroke(Stroke::new(1.0, p.border_color))
                            .corner_radius(CornerRadius::same(3))
                            .inner_margin(Margin::symmetric(4, 1))
                            .show(ui, |ui| {
                                render_elided_single_line(
                                    ui,
                                    src_badge.label.into_owned(),
                                    10.0,
                                    p.accent,
                                    badge_max_w,
                                    Align::LEFT,
                                );
                            });
                        let rem_right = ui.available_width().max(1.0);
                        let (r_rect, r_resp) =
                            ui.allocate_exact_size(Vec2::new(rem_right, header_h), Sense::hover());
                        let num_col = if is_focused {
                            p.accent
                        } else {
                            p.text_muted
                        };
                        render_elided_in_rect(
                            ui,
                            r_rect,
                            num_str,
                            (11.0 * scale).round(),
                            num_col,
                            Align::RIGHT,
                        );
                        if let Some(date) = crate::core::geometry::format_chan_post_timestamp(
                            post,
                            timestamp_display_mode,
                        ) {
                            r_resp.on_hover_text(date);
                        }
                    } else {
                        ui.label(
                            RichText::new(num_str)
                                .size((11.0 * scale).round())
                                .color(if is_focused {
                                    p.accent
                                } else {
                                    p.text_muted
                                }),
                        );
                        let rem_w = ui.available_width().max(1.0);
                        let (auth_rect, _) =
                            ui.allocate_exact_size(Vec2::new(rem_w, header_h), Sense::hover());
                        render_elided_in_rect(
                            ui,
                            auth_rect,
                            post.clean_name(),
                            (10.0 * scale).round(),
                            p.text_muted,
                            Align::RIGHT,
                        );
                    }
                },
            );

            // 2. Centered Thumbnail Slot + Overlaid Corner Pills (card size never changes with pills)
            let (t_w, t_h, slot_h) = (metrics.thumb_w, metrics.thumb_h, metrics.slot_h);
            let thumb_key = repo.peek_media(
                is_private,
                &post.thread_thumb_ref_at(item.board_code, item.thread_no, att_idx),
            );

            let (box_rect, _) =
                cui.allocate_exact_size(Vec2::new(inner_w, slot_h), Sense::hover());
            let img_rect = egui::Rect::from_center_size(box_rect.center(), Vec2::new(t_w, t_h));
            let hit_id = Id::unique((
                "chan_egui_gallery_thumb",
                tab_id,
                item.board_code,
                tile.tile_key,
            ));
            let sense = if for_screenshot {
                Sense::hover()
            } else {
                Sense::click()
            };
            let resp = cui.interact(img_rect, hit_id, sense);
            if !for_screenshot && resp.hovered() {
                cui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }

            if let Some(ref key) = thumb_key
                && media_store.is_media_available(key.clone())
            {
                if let Some(tid) = tab_id {
                    scry_egui::record_tab_private_media(cui.ctx(), tid, key);
                }
                let uri = media_key_to_uri(key);
                Image::from_uri(uri)
                    .texture_options(trilinear_mipmap_texture_options())
                    .fit_to_exact_size(Vec2::new(t_w, t_h))
                    .maintain_aspect_ratio(false)
                    .corner_radius(CornerRadius::same(4))
                    .paint_at(cui, img_rect);
            } else {
                cui.painter_at(img_rect).rect(
                    img_rect,
                    CornerRadius::same(4),
                    p.bg_input,
                    Stroke::new(1.0, p.border_subtle),
                    egui::StrokeKind::Inside,
                );
                cui.painter_at(img_rect).text(
                    img_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "📷 Loading...",
                    egui::FontId::proportional(11.0),
                    p.text_muted,
                );
            }

            if !for_screenshot {
                let ptr_primary = resp.hovered()
                    && cui
                        .ctx()
                        .input(|i| i.pointer.button_clicked(egui::PointerButton::Primary));
                let ptr_secondary = resp.hovered()
                    && cui
                        .ctx()
                        .input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary));
                if resp.clicked() || ptr_primary {
                    thumb_clicked = true;
                } else if resp.secondary_clicked() || ptr_secondary {
                    thumb_right_clicked = true;
                }
            }

            let has_local_orig = repo
                .peek_media(
                    is_private,
                    &post.thread_original_ref_at(item.board_code, item.thread_no, att_idx),
                )
                .is_some();
            let is_spoiler = att.spoiler || (att_idx == 0 && post.is_spoiler());
            let pills = project_attachment_overlay_pills(
                att.is_video(),
                Some(att.ext.as_str()),
                is_spoiler,
                has_local_orig,
            );

            if pills.has_any() {
                let overlay_painter = cui.painter_at(box_rect);
                let inset = box_rect.shrink(3.0);
                if let Some(spoiler_lbl) = pills.spoiler_top_left {
                    paint_gallery_corner_pill(
                        &overlay_painter,
                        inset.left_top(),
                        egui::Align2::LEFT_TOP,
                        spoiler_lbl,
                        p.danger.gamma_multiply(0.92),
                        scry_egui::theme::contrast_text_on_color(&p, p.danger),
                        None,
                    );
                }
                if let Some(kind_pill) = pills.media_kind_bottom_left {
                    let bg_col = match kind_pill {
                        GalleryMediaKindPill::Mp4 | GalleryMediaKindPill::Webm => p.accent,
                        GalleryMediaKindPill::Gif => p.accent_green,
                    };
                    paint_gallery_corner_pill(
                        &overlay_painter,
                        inset.left_bottom(),
                        egui::Align2::LEFT_BOTTOM,
                        kind_pill.label(),
                        bg_col.gamma_multiply(0.92),
                        scry_egui::theme::contrast_text_on_color(&p, bg_col),
                        None,
                    );
                }
                if let Some(local_lbl) = pills.local_bottom_right {
                    let local_bg = egui::Color32::from_rgba_unmultiplied(
                        p.bg_base.r(),
                        p.bg_base.g(),
                        p.bg_base.b(),
                        228,
                    );
                    paint_gallery_corner_pill(
                        &overlay_painter,
                        inset.right_bottom(),
                        egui::Align2::RIGHT_BOTTOM,
                        local_lbl,
                        local_bg,
                        p.accent_green,
                        Some(Stroke::new(1.0, p.accent_green)),
                    );
                }
            }

            // 3. Filename & dimensions (single-line elided strictly within `inner_w`)
            let fname_decoded = crate::model::api::post::decode_html_entities(&att.filename);
            let fname = if fname_decoded.trim().is_empty() {
                "file"
            } else {
                fname_decoded.trim()
            };
            let ext = if att.ext.starts_with('.') || att.ext.is_empty() {
                std::borrow::Cow::Borrowed(att.ext.as_str())
            } else {
                std::borrow::Cow::Owned(format!(".{}", att.ext))
            };
            let full_fname = format!("{fname}{ext}");
            let (fn_rect, fn_resp) =
                cui.allocate_exact_size(Vec2::new(inner_w, fname_h), Sense::hover());
            let was_elided = render_elided_in_rect(
                cui,
                fn_rect,
                full_fname.clone(),
                (11.0 * scale).round(),
                p.text_primary,
                Align::Center,
            );
            if was_elided && !for_screenshot {
                fn_resp.on_hover_text(full_fname);
            }

            let dim_str = format!("{}x{}", att.w.unwrap_or(0), att.h.unwrap_or(0));
            let meta_str = if att.fsize > 0 {
                format!("{dim_str} • {}", format_filesize(att.fsize))
            } else {
                dim_str
            };
            let (meta_rect, _) =
                cui.allocate_exact_size(Vec2::new(inner_w, meta_h), Sense::hover());
            render_elided_in_rect(
                cui,
                meta_rect,
                meta_str,
                (10.0 * scale).round(),
                p.text_muted,
                Align::Center,
            );
        });
    }

    let outer = prepared.end(ui);
    let card_rect = outer.rect;

    if custom_border {
        ui.painter().rect_stroke(
            card_rect,
            CornerRadius::same(6),
            Stroke::new(border_w, border_col),
            egui::StrokeKind::Inside,
        );
    }

    if let Some(tid) = tab_id {
        let gid = egui_gallery_card_id(tid, tile.tile_key);
        ui.ctx().data_mut(|d| d.insert_temp(gid, card_rect));
    }

    if !for_screenshot
        && ui.rect_contains_pointer(card_rect)
        && !was_card_pointer_consumed(ui.ctx())
    {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if thumb_clicked {
            mark_card_pointer_consumed(ui.ctx());
            out_messages.push(Message::PostStream(
                PostStreamMessage::FocusGalleryAttachment {
                    post_idx: item.index,
                    post_key: post.stream_key(),
                    attachment_idx: att_idx,
                },
            ));
            out_messages.push(Message::PostStream(
                PostStreamMessage::OpenAttachmentExternal {
                    post_no: p_no,
                    attachment_idx: att_idx,
                },
            ));
        } else if thumb_right_clicked
            || (!inner_btn_clicked
                && ui
                    .ctx()
                    .input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)))
        {
            mark_card_pointer_consumed(ui.ctx());
            if is_container {
                out_messages.push(Message::PostStream(PostStreamMessage::OpenThreadOnSite {
                    site: item.site_id.map(|s| s.as_str().to_string()),
                    board_code: item.board_code.to_string(),
                    thread_no: item.thread_no,
                    post_no: p_no,
                }));
            } else {
                out_messages.push(Message::PostStream(
                    PostStreamMessage::FocusGalleryAttachment {
                        post_idx: item.index,
                        post_key: post.stream_key(),
                        attachment_idx: att_idx,
                    },
                ));
                out_messages.push(Message::PostStream(
                    PostStreamMessage::SelectPostAndSwitchView {
                        post_no: p_no,
                        mode: ThreadViewMode::All,
                    },
                ));
            }
        } else if !inner_btn_clicked
            && ui
                .ctx()
                .input(|i| i.pointer.button_pressed(egui::PointerButton::Primary))
        {
            mark_card_pointer_consumed(ui.ctx());
            out_messages.push(Message::PostStream(
                PostStreamMessage::FocusGalleryAttachment {
                    post_idx: item.index,
                    post_key: post.stream_key(),
                    attachment_idx: att_idx,
                },
            ));
            if ui.ctx().input(|i| i.modifiers.alt) {
                out_messages.push(Message::PostStream(PostStreamMessage::ToggleSelectPost(
                    p_no,
                )));
            }
        }
    }

    card_rect
}

/// Renders target `job.plan.post_nos` unvirtualized with `for_screenshot = true` (`PostCard`
/// vertical stream or `Gallery` wrapping grid) and returns the laid-out maximum outer card width
/// for `job.crop_to_content_width` cropping in `egui_view/screenshot.rs`.
pub(crate) fn render_posts_unvirtualized(
    ui: &mut Ui,
    job: &ChanScreenshotJob,
    media_store: &MediaStore,
    palette: &AppPalette,
) -> f32 {
    let p = *palette;
    let is_container = matches!(job.tab_kind, TabKind::Container);
    let default_board = match &job.tab_kind {
        TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
        _ => "",
    };
    let Some(stream) = job.session.post_stream_with_board(default_board) else {
        return job.render_width;
    };
    let stream_index = job.session.stream_index();

    if job.plan.view_mode == ThreadViewMode::Gallery {
        let mut max_right = 0.0_f32;
        let origin_x = ui.cursor().min.x;
        Frame::NONE
            .fill(p.bg_base)
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_width((job.render_width - 32.0).max(190.0));
                ui.set_max_width((job.render_width - 32.0).max(190.0));
                let tiles = project_stream_gallery_tiles_for_posts(&stream, &job.plan.post_nos);
                let cols = ((ui.available_width() - 4.0 + 12.0) / (190.0 + 12.0))
                    .floor()
                    .max(1.0) as usize;
                let mut sink = Vec::new();
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                for chunk in tiles.chunks(cols) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        for tile in chunk {
                            let r = render_single_gallery_tile(
                                ui,
                                None,
                                is_container,
                                &job.repo,
                                job.is_private,
                                media_store,
                                &job.session,
                                tile,
                                job.font_scale,
                                job.gallery_layout_mode,
                                scry_core::TimestampDisplayMode::SystemTime,
                                &p,
                                true,
                                &mut sink,
                            );
                            max_right = max_right.max(r.max.x - origin_x + 16.0);
                        }
                    });
                }
            });
        return max_right.max(job.render_width);
    }

    let env = StreamCardEnv {
        tab_id: None,
        is_container,
        repo: &job.repo,
        is_private: job.is_private,
        media_store,
        session: &job.session,
        stream: &stream,
        stream_index: &stream_index,
        palette: &p,
        font_scale: job.font_scale,
        width_mode: job.post_card_width_mode,
        max_card_width: job.post_card_max_width,
        viewport_width: job.render_width,
        viewport_height: job.render_height,
        image_scaling_mode: ImageScalingMode::default(),
        timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
        show_flag_names: job.show_flag_names,
        hint_mode: None,
        for_screenshot: true,
    };

    let mut max_card_outer_w = 0.0_f32;
    let mut nested_sink = Vec::new();
    let mut msg_sink = Vec::new();

    Frame::NONE
        .fill(p.bg_base)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let inner_avail = (job.render_width - 24.0).max(200.0);
            if !job.crop_to_content_width {
                ui.set_min_width(inner_avail);
            }
            ui.set_max_width(inner_avail);
            ui.spacing_mut().item_spacing.y = 12.0;

            for item in stream.iter() {
                if !job.plan.post_nos.contains(&item.post.stream_key())
                    && !job.plan.post_nos.contains(&item.post.no)
                {
                    continue;
                }
                let resp = render_stream_post_card(
                    ui,
                    env,
                    item.post,
                    item.index,
                    item.board_code,
                    item.thread_no,
                    false,
                    None,
                    &mut nested_sink,
                    &mut msg_sink,
                );
                max_card_outer_w = max_card_outer_w.max(resp.card_rect.width());
            }
        });

    let _ = Instant::now;
    if max_card_outer_w > 0.0 {
        (max_card_outer_w + 24.0).min(job.render_width)
    } else {
        job.render_width
    }
}

fn render_elided_single_line(
    ui: &mut Ui,
    text: String,
    font_size: f32,
    color: egui::Color32,
    max_width: f32,
    halign: Align,
) {
    let mut job = egui::text::LayoutJob::single_section(
        text,
        egui::TextFormat {
            font_id: egui::FontId::proportional(font_size.max(8.0)),
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = max_width.max(12.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    job.halign = halign;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let sz = Vec2::new(galley.size().x.min(max_width), galley.size().y.max(11.0));
    let (rect, _) = ui.allocate_exact_size(sz, Sense::hover());
    let pos = match halign {
        Align::LEFT => rect.left_top(),
        Align::Center => rect.center_top(),
        Align::RIGHT => rect.right_top(),
    };
    ui.painter_at(rect).galley(pos, galley, color);
}

fn render_elided_in_rect(
    ui: &mut Ui,
    rect: egui::Rect,
    text: String,
    font_size: f32,
    color: egui::Color32,
    halign: Align,
) -> bool {
    let mut job = egui::text::LayoutJob::single_section(
        text,
        egui::TextFormat {
            font_id: egui::FontId::proportional(font_size.max(8.0)),
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = (rect.width() - 2.0).max(8.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    job.halign = halign;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let elided = galley.elided;
    let y = rect.min.y + ((rect.height() - galley.size().y) * 0.5).max(0.0);
    let pos = match halign {
        Align::LEFT => egui::pos2(rect.min.x, y),
        Align::Center => egui::pos2(rect.center().x, y),
        Align::RIGHT => egui::pos2(rect.max.x, y),
    };
    ui.painter_at(rect).galley(pos, galley, color);
    elided
}

fn paint_gallery_corner_pill(
    painter: &egui::Painter,
    anchor: egui::Pos2,
    align: egui::Align2,
    label: &str,
    bg: egui::Color32,
    fg: egui::Color32,
    border: Option<Stroke>,
) {
    let galley = painter.layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(9.0),
        fg,
    );
    let pad = Vec2::new(4.0, 1.5);
    let pill_size = galley.size() + pad * 2.0;
    let pill_rect = align.anchor_size(anchor, pill_size);
    painter.rect_filled(pill_rect, CornerRadius::same(3), bg);
    if let Some(stroke) = border {
        painter.rect_stroke(pill_rect, CornerRadius::same(3), stroke, egui::StrokeKind::Inside);
    }
    painter.galley(pill_rect.min + pad, galley, fg);
}

fn ui_poster_id_overlay_chip(
    ctx: &egui::Context,
    tab_id: TabId,
    stream_rect: egui::Rect,
    session: &TabSession,
    p: &AppPalette,
    out_messages: &mut Vec<Message>,
) {
    let Some(active_pid) = session.active_poster_id() else {
        return;
    };
    let pid_count = session.poster_id_count(active_pid);
    let [r, g, b] = crate::model::api::post::poster_id_badge_rgb(active_pid);
    let badge_fill = egui::Color32::from_rgb(r, g, b);
    let badge_fg = scry_egui::contrast_text_on_color(p, badge_fill);

    let anchor_pos = egui::pos2(
        (stream_rect.right() - 18.0).max(stream_rect.left() + 8.0),
        stream_rect.top() + 8.0,
    );
    egui::Area::new(egui::Id::unique(("chan_poster_id_overlay", tab_id)))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(anchor_pos)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_color))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 2],
                    blur: 8,
                    spread: 0,
                    color: egui::Color32::from_black_alpha(70),
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 0.0);
                        let _ = scry_egui::universal_card_colored_pill(
                            ui,
                            &format!("ID: {active_pid} ({pid_count})"),
                            11.5,
                            egui::vec2(6.0, 2.0),
                            4,
                            badge_fill,
                            Stroke::new(1.5, p.match_highlight),
                            badge_fg,
                        );
                        if ui_toolbar_button(ui, "▲", p)
                            .on_hover_text("Previous post by this ID")
                            .clicked()
                        {
                            out_messages.push(Message::PostStream(
                                PostStreamMessage::NavigatePosterId(false),
                            ));
                        }
                        if ui_toolbar_button(ui, "▼", p)
                            .on_hover_text("Next post by this ID")
                            .clicked()
                        {
                            out_messages.push(Message::PostStream(
                                PostStreamMessage::NavigatePosterId(true),
                            ));
                        }
                        if ui_toolbar_toggle_button(ui, "Only", session.poster_id_filter_only(), p)
                            .on_hover_text("Filter thread to only posts by this ID")
                            .clicked()
                        {
                            out_messages.push(Message::PostStream(
                                PostStreamMessage::TogglePosterIdFilterOnly,
                            ));
                        }
                        if ui_toolbar_button(ui, "×", p)
                            .on_hover_text("Clear Poster ID highlight")
                            .clicked()
                        {
                            out_messages
                                .push(Message::PostStream(PostStreamMessage::ClearPosterId));
                        }
                    });
                });
        });
}
