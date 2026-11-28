//! Unified `PostStream` (`Thread` and `PluginMerged` `Container`) across `All`, `ImagesOnly`,
//! `SelectedOnly`, and `Gallery` modes, plus `render_posts_unvirtualized` for offscreen
//! `PostScreenshot` reuse by Ticket `05`.

use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use bough_core::{ImageScalingMode, TabId};
use bough_egui::{
    AppPalette, CardSlotRects, EguiViewContext, PluginSnapshot, compute_egui_stream_geometry_key,
    compute_thumbnail_pixel_dims, mark_card_pointer_consumed, media_key_to_uri,
    reset_card_interaction_flags, trilinear_mipmap_texture_options, was_card_pointer_consumed,
};
use bough_runtime::{MediaStore, ScrollOp};
use egui::{
    Align, CornerRadius, CursorIcon, Frame, Id, Image, Margin, RichText, ScrollArea, Sense,
    Stroke, Ui, Vec2,
};

use crate::core::geometry::{
    StreamPostGeometryParams, compute_stream_post_card_geometry_with_measurer,
};
use crate::core::screenshot::ChanScreenshotJob;
use crate::core::{ChanCore, Message, PostStreamMessage, StreamViewport, TabSession};
use crate::egui_view::media::format_filesize;
use crate::egui_view::post_card::{StreamCardEnv, render_stream_post_card};
use crate::egui_view::state::ChanEguiTabCache;
use crate::egui_view::{
    egui_gallery_card_id, ui_chan_toolbar, ui_toolbar_button, ui_toolbar_disabled_button,
    ui_toolbar_filter_input, ui_toolbar_pill, ui_toolbar_refresh_button, ui_toolbar_toggle_button,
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

/// Renders an inline Cloudflare `403`/`503` clearance recovery card with 1-click browser open,
/// local browser cookie import, clipboard `cURL`/`cookies.txt` paste, and manual retry
/// (shared between thread streams and inline cross-thread quote cards).
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_cf_challenge_banner_egui(
    ui: &mut Ui,
    domain: &str,
    url: &str,
    has_unverified_ua: bool,
    cross_child_key: Option<u64>,
    font_scale: f32,
    p: &AppPalette,
    out_messages: &mut Vec<Message>,
) {
    let scale = font_scale.clamp(0.5, 3.0);
    let s_title = (14.0 * scale).round();
    let s_body = (12.0 * scale).round();
    let s_btn = (12.0 * scale).round();

    Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.5, p.accent_orange))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width().clamp(260.0, 760.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                ui.label(
                    RichText::new(format!("🛡 Cloudflare Clearance Required ({domain})"))
                        .size(s_title)
                        .strong()
                        .color(p.accent_orange),
                );
                ui.label(
                    RichText::new(
                        "Solve the challenge in your browser on the same network, then click Import from Local Browser or Copy as cURL -> Paste from Clipboard.",
                    )
                    .size(s_body)
                    .color(p.text_secondary),
                );

                if has_unverified_ua {
                    Frame::NONE
                        .fill(p.bg_input)
                        .stroke(Stroke::new(1.0, p.accent_orange))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(
                                    "⚠ Unmatched User-Agent: cf_clearance is present for this domain without a verified matching User-Agent. Import via Copy as cURL or set your browser's exact User-Agent in Session & Privacy.",
                                )
                                .size((11.5 * scale).round())
                                .color(p.accent_orange),
                            );
                        });
                }

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                    let make_btn = |label: &str, primary: bool| {
                        egui::Button::new(RichText::new(label).size(s_btn).color(p.text_primary))
                            .fill(if primary { p.accent } else { p.bg_input })
                            .stroke(Stroke::new(
                                1.0,
                                if primary { p.accent } else { p.border_subtle },
                            ))
                            .corner_radius(CornerRadius::same(5))
                    };

                    if ui.add(make_btn("🌐 Open in Browser", false)).clicked() {
                        mark_card_pointer_consumed(ui.ctx());
                        out_messages.push(Message::PostStream(
                            PostStreamMessage::CfOpenInBrowser {
                                url: url.to_string(),
                            },
                        ));
                    }
                    if ui
                        .add(make_btn("📥 Import from Local Browser", true))
                        .clicked()
                    {
                        mark_card_pointer_consumed(ui.ctx());
                        out_messages.push(Message::PostStream(
                            PostStreamMessage::CfImportFromBrowser { cross_child_key },
                        ));
                    }
                    if ui.add(make_btn("📋 Paste from Clipboard", true)).clicked() {
                        mark_card_pointer_consumed(ui.ctx());
                        out_messages.push(Message::PostStream(
                            PostStreamMessage::CfPasteFromClipboard { cross_child_key },
                        ));
                    }
                    if ui.add(make_btn("↻ Retry", false)).clicked() {
                        mark_card_pointer_consumed(ui.ctx());
                        out_messages.push(Message::PostStream(PostStreamMessage::CfRetry {
                            cross_child_key,
                        }));
                    }
                });
            });
        });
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
    let font_scale = core.settings.effective_post_font_scale();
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

                    if is_dead {
                        let _ = bough_egui::universal_card_colored_pill(
                            left_ui,
                            "404",
                            11.0,
                            egui::vec2(7.0, 2.0),
                            4,
                            p.danger,
                            Stroke::NONE,
                            p.text_primary,
                        );
                    }
                    if let Some(domain) = session
                        .thread_data()
                        .and_then(|t| t.external_archive_source.as_deref())
                    {
                        ui_toolbar_pill(left_ui, &format!("🏛 {domain}"), &p);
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
                        let btn = egui::Button::new(
                            RichText::new(badge_lbl).size(12.0).color(p.text_primary),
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
                    left_ui.label(
                        RichText::new(format!("📁 {container_title}"))
                            .size(14.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui_toolbar_pill(left_ui, &format!("{child_thread_count} threads"), &p);
                    ui_toolbar_pill(left_ui, &format!("{total_posts} posts"), &p);
                    ui_toolbar_pill(left_ui, &format!("{total_images} images"), &p);
                }
            }

            let you_reply_count = session
                .visible_you_reply_indices(&tab_kind, &core.compiled_filters)
                .len();
            if you_reply_count > 0
                && ui_toolbar_button(left_ui, &format!("↩ {you_reply_count} (You)"), &p).clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::JumpToNextYouReply));
            }

            if ui_toolbar_toggle_button(left_ui, "✏ Reply", session.draft().is_open, &p).clicked() {
                out_messages.push(Message::PostStream(PostStreamMessage::ToggleQuickReply));
            }

            let shot_lbl = if selected_count > 0 {
                format!("📸 Selected ({selected_count})")
            } else {
                "📸 Post".to_string()
            };
            if ui_toolbar_button(left_ui, &shot_lbl, &p).clicked() {
                out_messages.push(Message::PostStream(
                    PostStreamMessage::ScreenshotSelectedPosts,
                ));
            }
            if ui_toolbar_button(left_ui, "📸 Thread", &p).clicked() {
                out_messages.push(Message::PostStream(PostStreamMessage::ScreenshotThread));
            }
            if selected_count > 0
                && ui_toolbar_button(left_ui, &format!("✕ Clear ({selected_count})"), &p).clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::ClearSelectedPosts));
            }
            if let Some(status) = session.screenshot_status() {
                ui_toolbar_pill(left_ui, status, &p);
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
            if ui_toolbar_toggle_button(
                right_ui,
                "📷 Images",
                view_mode == ThreadViewMode::ImagesOnly,
                &p,
            )
            .clicked()
            {
                out_messages.push(Message::PostStream(PostStreamMessage::ViewModeChanged(
                    ThreadViewMode::ImagesOnly,
                )));
            }
            if ui_toolbar_toggle_button(
                right_ui,
                "🖼 Gallery",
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
                format!("✓ Selected ({selected_count})")
            } else {
                "✓ Selected".to_string()
            };
            let sel_target = if view_mode == ThreadViewMode::SelectedOnly {
                ThreadViewMode::All
            } else {
                ThreadViewMode::SelectedOnly
            };
            if ui_toolbar_toggle_button(
                right_ui,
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

            if ui_toolbar_refresh_button(right_ui, core.is_refreshing, &p).clicked() {
                out_messages.push(Message::PostStream(PostStreamMessage::Refresh));
            }

            if let EguiPostStreamVariant::Thread {
                auto_update,
                auto_update_secs,
                is_dead,
                ..
            } = variant
            {
                if is_dead {
                    ui_toolbar_disabled_button(right_ui, "⏱ Auto: OFF (Dead)", &p);
                } else {
                    let lbl = if auto_update {
                        format!("⏱ Auto ({auto_update_secs}s): ON")
                    } else {
                        format!("⏱ Auto ({auto_update_secs}s): OFF")
                    };
                    if ui_toolbar_toggle_button(right_ui, &lbl, auto_update, &p).clicked() {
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
            ctx.smooth_keyboard_scrolling,
            out_messages,
        );
        return;
    }

    // 2.5 Inline Cloudflare Challenge Banner (when a previously loaded thread hits a CF challenge on refresh)
    if stream_opt.is_some()
        && let Some(cf) = session.cf_challenge()
    {
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                render_cf_challenge_banner_egui(
                    ui,
                    &cf.domain,
                    &cf.url,
                    core.cookie_store
                        .shared()
                        .has_unverified_clearance_ua_in_context(
                            &cf.domain,
                            core.is_tab_private(snap.tabs, snap.topology(), tab_id),
                        ),
                    None,
                    font_scale,
                    &p,
                    out_messages,
                );
            });
    }

    // 3. Empty / Loading / 404 / Cloudflare Challenge States when stream is None
    let Some(ref stream) = stream_opt else {
        if let Some(cf) = session.cf_challenge() {
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(24, 28))
                .show(ui, |ui| {
                    render_cf_challenge_banner_egui(
                        ui,
                        &cf.domain,
                        &cf.url,
                        core.cookie_store
                            .shared()
                            .has_unverified_clearance_ua_in_context(
                                &cf.domain,
                                core.is_tab_private(snap.tabs, snap.topology(), tab_id),
                            ),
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
    let geom_key = filter_hasher.finish();

    let prev_geom_key = tab_cache.post_stream.geometry_key;
    tab_cache
        .post_stream
        .ensure_geometry_keys(width_geom_key, geom_key);
    let geom_reset = prev_geom_key != 0 && prev_geom_key != geom_key;

    let mut per_post_est_hasher = std::collections::hash_map::DefaultHasher::new();
    width_geom_key.hash(&mut per_post_est_hasher);
    session
        .stream()
        .expansion_state_hash()
        .hash(&mut per_post_est_hasher);
    session.nested_quotes().len().hash(&mut per_post_est_hasher);
    session.you_posts().len().hash(&mut per_post_est_hasher);
    session
        .delete_confirm()
        .map(|d| d.post_no)
        .hash(&mut per_post_est_hasher);
    let per_post_est_key = per_post_est_hasher.finish();
    if tab_cache.cached_est_width_key != per_post_est_key {
        tab_cache.cached_est_heights.clear();
        tab_cache.cached_est_width_key = per_post_est_key;
    }

    let mut est_hasher = std::collections::hash_map::DefaultHasher::new();
    geom_key.hash(&mut est_hasher);
    per_post_est_key.hash(&mut est_hasher);
    session.revisions().stream_items_epoch.hash(&mut est_hasher);
    let est_state_key = est_hasher.finish();

    if tab_cache.est_heights_key != est_state_key
        || tab_cache.est_heights.len() != visible_items.len()
    {
        let new_visible_post_nos: Vec<u64> =
            visible_items.iter().map(|it| it.post.stream_key()).collect();
        let geom_params = StreamPostGeometryParams {
            is_container: variant.is_container(),
            font_scale,
            viewport_width: vp_w,
            viewport_height: vp_h,
            width_mode,
            max_card_width,
        };
        let mut new_est_heights: Vec<f32> = Vec::with_capacity(visible_items.len());
        for item in &visible_items {
            let sk = item.post.stream_key();
            let h = if let Some(&mh) = tab_cache.post_stream.measured_heights.get(&sk) {
                mh
            } else if let Some(&eh) = tab_cache.cached_est_heights.get(&sk) {
                eh
            } else {
                let (_, eh) = compute_stream_post_card_geometry_with_measurer(
                    session,
                    Some(stream),
                    item,
                    &stream_index,
                    geom_params,
                    false,
                    false,
                    None,
                );
                tab_cache.cached_est_heights.insert(sk, eh);
                eh
            };
            new_est_heights.push(h);
        }

        if !geom_reset
            && !tab_cache.est_visible_post_nos.is_empty()
            && !new_visible_post_nos.starts_with(&tab_cache.est_visible_post_nos)
        {
            // Visible items changed mid-stream (e.g. chronological child-thread post insertion in a Container):
            // keep the currently focused post anchored in place and only reset VirtualList when rows
            // at or above the mounted viewport actually shifted!
            if let Some(cur_vis_i) = vis.visible_indices.binary_search(&session.focused_idx()).ok()
                && let Some(&focused_key) = new_visible_post_nos.get(cur_vis_i)
                && let Some(old_vis_i) = tab_cache
                    .est_visible_post_nos
                    .iter()
                    .position(|&k| k == focused_key)
                && old_vis_i != cur_vis_i
                && tab_cache.post_stream.stream.scroll_y > 1.0
            {
                let old_above: f32 = tab_cache.est_heights[..old_vis_i]
                    .iter()
                    .map(|h| h.max(24.0) + 12.0)
                    .sum();
                let new_above: f32 = new_est_heights[..cur_vis_i]
                    .iter()
                    .map(|h| h.max(24.0) + 12.0)
                    .sum();
                let delta_y = new_above - old_above;
                if delta_y.abs() > 1.0 {
                    tab_cache.post_stream.queue_scroll_op(ScrollOp::ScrollToY(
                        (tab_cache.post_stream.stream.scroll_y + delta_y).max(0.0),
                    ));
                }
            }

            let first_diff = tab_cache
                .est_visible_post_nos
                .iter()
                .zip(&new_visible_post_nos)
                .position(|(a, b)| a != b)
                .unwrap_or_else(|| {
                    tab_cache
                        .est_visible_post_nos
                        .len()
                        .min(new_visible_post_nos.len())
                });
            if first_diff <= tab_cache.post_stream.last_mounted_range.end {
                tab_cache.post_stream.reset_list_preserving_heights();
                tab_cache.post_stream.suppress_core_focus_clamp();
            }
        } else if geom_reset {
            tab_cache.post_stream.suppress_core_focus_clamp();
        }

        tab_cache.est_heights_key = est_state_key;
        tab_cache.est_visible_post_nos = new_visible_post_nos;
        tab_cache.est_heights = new_est_heights;
    } else {
        // Refine any recently measured heights in O(rendered_range.len()) instead of O(1,200)!
        let prev_range = tab_cache.post_stream.last_rendered_range.clone();
        let end = prev_range.end.min(tab_cache.est_heights.len());
        for vis_i in prev_range.start.min(end)..end {
            let pno = tab_cache.est_visible_post_nos[vis_i];
            if let Some(&mh) = tab_cache.post_stream.measured_heights.get(&pno) {
                tab_cache.est_heights[vis_i] = mh;
            }
        }
    }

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
        for_screenshot: false,
    };

    let mut nested_slots: Vec<(u64, Option<Vec<u64>>, CardSlotRects)> = Vec::new();
    let ChanEguiTabCache {
        post_stream,
        est_heights,
        rich_comments,
        ..
    } = tab_cache;
    post_stream.set_smooth_keyboard_scrolling(ctx.smooth_keyboard_scrolling);

    let actual_vp_rect = post_stream.show_virtual_cards(
        ui,
        (
            "chan_egui_post_stream",
            tab_id,
            variant.is_container(),
            view_mode as u8,
        ),
        visible_items.len(),
        est_heights.as_slice(),
        |vis_i| visible_items[vis_i].post.stream_key(),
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
            (
                item.post.stream_key(),
                CardSlotRects {
                    card_rect: card_resp.card_rect,
                    body_rect: card_resp.body_rect,
                    media_rect: card_resp.media_rect,
                },
            )
        },
    );

    for (root_no, sub_path, slots) in nested_slots {
        tab_cache
            .post_stream
            .record_slot_rects(root_no, sub_path, slots);
    }

    // Refine est_heights for all items laid out on this frame (including off-screen rows above)
    let cur_range = tab_cache.post_stream.last_rendered_range.clone();
    let end = cur_range.end.min(tab_cache.est_heights.len());
    for (vis_i, item) in visible_items
        .iter()
        .enumerate()
        .take(end)
        .skip(cur_range.start.min(end))
    {
        if let Some(&mh) = tab_cache
            .post_stream
            .measured_heights
            .get(&item.post.stream_key())
        {
            tab_cache.est_heights[vis_i] = mh;
        }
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
                content_height: actual_content_h,
                suppress_focus_clamp,
                clamped_focused_idx,
            },
        )));
    }
}

fn exact_egui_gallery_card_height(
    post: &crate::model::api::post::Post,
    font_scale: f32,
    gallery_layout_mode: crate::model::settings::GalleryLayoutMode,
) -> f32 {
    let scale = font_scale.clamp(0.5, 3.0);
    let header_h = (16.0 * scale).round().max(14.0);
    let fname_h = (15.0 * scale).round().max(13.0);
    let meta_h = (14.0 * scale).round().max(12.0);
    let slot_h = match gallery_layout_mode {
        crate::model::settings::GalleryLayoutMode::Tight => {
            let (_, t_h) =
                compute_thumbnail_pixel_dims(post.tn_w, post.tn_h, post.w, post.h, 150.0);
            t_h.max(28.0)
        }
        crate::model::settings::GalleryLayoutMode::Fixed => 150.0,
    };
    // 4 rows separated by 3 * 4px item_spacing (12px) + 8px inner_margin * 2 (16px) + 1px stroke * 2 (2px) = 30px
    header_h + slot_h + fname_h + meta_h + 30.0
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
    smooth_keyboard_scrolling: bool,
    out_messages: &mut Vec<Message>,
) {
    reset_card_interaction_flags(ui.ctx());
    let p = *palette;
    let pre_rect = ui.available_rect_before_wrap();
    let vp_h = pre_rect.height().max(200.0);

    let wheel_scrolled = ui.input(|i| i.smooth_scroll_delta.y.abs() > 0.1);
    if wheel_scrolled {
        tab_cache.gallery_suppress_next_clamp = false;
    }

    let scroll_id_salt = ("chan_egui_gallery_scroll", tab_id, variant.is_container());
    let scroll_id = ui.make_persistent_id(scroll_id_salt);
    let known_max_y = bough_egui::load_known_max_scroll_y(ui.ctx(), scroll_id);
    let auto_override_y = tab_cache
        .gallery_autoscroll
        .pre_scroll_step(ui.ctx(), tab_cache.gallery_scroll_y);
    if auto_override_y.is_some() {
        tab_cache.gallery_suppress_next_clamp = false;
    }
    let mut scroll_plan = bough_egui::NonVirtualScrollPlan::new(
        tab_cache.gallery_scroll_y,
        known_max_y,
        auto_override_y,
    );
    for op in std::mem::take(&mut tab_cache.pending_gallery_ops) {
        if matches!(
            op,
            ScrollOp::SnapTop | ScrollOp::SnapBottom | ScrollOp::AlignItem { .. }
        ) {
            tab_cache.gallery_suppress_next_clamp = true;
        }
        scroll_plan.apply_op(&op, smooth_keyboard_scrolling);
    }

    let mut sa = ScrollArea::vertical()
        .id_salt(scroll_id_salt)
        .animated(smooth_keyboard_scrolling)
        .auto_shrink([false, false]);
    if let Some(y) = scroll_plan.override_y {
        sa = sa.vertical_scroll_offset(y);
    }

    let mut rendered_gallery_cards: Vec<(usize, egui::Rect)> = Vec::new();
    let mut content_origin_y = 0.0_f32;
    let mut deferred_scroll_issued = false;
    let stream_opt = session.post_stream_with_board(variant.default_board());
    let sa_out = sa.show_viewport(ui, |ui, rel_viewport| {
        content_origin_y = ui.min_rect().min.y;
        scroll_plan.begin_content(ui);
        Frame::NONE.inner_margin(Margin::same(16)).show(ui, |ui| {
            let Some(ref stream) = stream_opt else {
                ui.label(
                    RichText::new("Loading gallery media...")
                        .size(14.0)
                        .color(p.text_muted),
                );
                return;
            };

            let vis = session.stream_visibility(variant.default_board(), &core.compiled_filters);
            let gallery_items: Vec<StreamPostRef<'_>> = vis
                .visible_indices
                .iter()
                .filter_map(|&idx| stream.get(idx))
                .filter(|it| it.post.has_file())
                .collect();

            if gallery_items.is_empty() {
                ui.label(
                    RichText::new("No media attachments match the current filter.")
                        .size(14.0)
                        .color(p.text_muted),
                );
                return;
            };

            let avail_w = ui.available_width();
            let cols = ((avail_w - 4.0 + 12.0) / (190.0 + 12.0))
                .floor()
                .max(1.0) as usize;
            let gallery_layout_mode = core.settings.gallery_layout_mode;
            ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
            let row_count = gallery_items.len().div_ceil(cols);

            if row_count <= 12 {
                for chunk in gallery_items.chunks(cols) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        for &item in chunk {
                            let rect = render_single_gallery_card(
                                ui,
                                Some(tab_id),
                                variant.is_container(),
                                &core.repo,
                                is_private,
                                media_store,
                                session,
                                item,
                                font_scale,
                                gallery_layout_mode,
                                &p,
                                false,
                                out_messages,
                            );
                            rendered_gallery_cards.push((item.index, rect));
                            if scroll_plan.target_sub_path(item.post.no).is_some() {
                                scroll_plan.record_aligned_rect(rect);
                            }
                        }
                    });
                }
            } else {
                let list_top = ui.cursor().min;
                let mut row_y: Vec<f32> = Vec::with_capacity(row_count);
                let mut row_h: Vec<f32> = Vec::with_capacity(row_count);
                let mut acc_y = 0.0_f32;
                for chunk in gallery_items.chunks(cols) {
                    let rh = chunk
                        .iter()
                        .map(|&it| {
                            exact_egui_gallery_card_height(it.post, font_scale, gallery_layout_mode)
                        })
                        .fold(0.0_f32, f32::max);
                    row_y.push(acc_y);
                    row_h.push(rh);
                    acc_y += rh + 12.0;
                }
                let total_rows_h = (acc_y - 12.0).max(0.0);

                let vis_top = if rel_viewport.min.y.is_finite() {
                    (rel_viewport.min.y - 16.0).max(0.0)
                } else {
                    0.0
                };
                let vis_bottom = if rel_viewport.max.y.is_finite() {
                    (rel_viewport.max.y - 16.0).max(vis_top + 1.0)
                } else {
                    vis_top + vp_h
                };
                const GALLERY_OVERSCAN_PX: f32 = 300.0;
                let mount_top = (vis_top - GALLERY_OVERSCAN_PX).max(0.0);
                let mount_bottom = vis_bottom + GALLERY_OVERSCAN_PX;

                let mut start_row = row_y
                    .partition_point(|&y| y <= mount_top)
                    .saturating_sub(1)
                    .min(row_count - 1);
                while start_row + 1 < row_count && row_y[start_row] + row_h[start_row] <= mount_top
                {
                    start_row += 1;
                }
                let end_row = row_y
                    .partition_point(|&y| y <= mount_bottom)
                    .max(start_row + 1)
                    .min(row_count);

                let slice_top = egui::pos2(list_top.x, list_top.y + row_y[start_row]);
                let mut slice_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(egui::Rect::from_min_size(
                            slice_top,
                            Vec2::new(avail_w, total_rows_h + 10_000.0),
                        ))
                        .layout(*ui.layout()),
                );
                slice_ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);

                for row_idx in start_row..end_row {
                    let c_start = row_idx * cols;
                    let c_end = (c_start + cols).min(gallery_items.len());
                    let chunk = &gallery_items[c_start..c_end];
                    slice_ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        for &item in chunk {
                            let rect = render_single_gallery_card(
                                ui,
                                Some(tab_id),
                                variant.is_container(),
                                &core.repo,
                                is_private,
                                media_store,
                                session,
                                item,
                                font_scale,
                                gallery_layout_mode,
                                &p,
                                false,
                                out_messages,
                            );
                            rendered_gallery_cards.push((item.index, rect));
                            if scroll_plan.target_sub_path(item.post.no).is_some() {
                                scroll_plan.record_aligned_rect(rect);
                            }
                        }
                    });
                }

                // Synthesize exact screen-space rect for any unmounted `AlignItem` target so
                // `j`/`k`/`G` in Gallery mode jumps directly to the destination row in 1 pass.
                for (flat_idx, &item) in gallery_items.iter().enumerate() {
                    let r = flat_idx / cols;
                    if (r < start_row || r >= end_row)
                        && scroll_plan.target_sub_path(item.post.no).is_some()
                    {
                        let col = flat_idx % cols;
                        let ch = exact_egui_gallery_card_height(
                            item.post,
                            font_scale,
                            gallery_layout_mode,
                        );
                        let synth_rect = egui::Rect::from_min_size(
                            egui::pos2(
                                list_top.x + (col as f32) * (190.0 + 12.0),
                                list_top.y + row_y[r],
                            ),
                            Vec2::new(190.0, ch),
                        );
                        scroll_plan.record_aligned_rect(synth_rect);
                        break;
                    }
                }

                ui.advance_cursor_after_rect(egui::Rect::from_min_size(
                    list_top,
                    Vec2::new(avail_w, total_rows_h),
                ));
            }
        });
        deferred_scroll_issued = scroll_plan.end_content(ui, smooth_keyboard_scrolling);
    });

    let actual_vp = sa_out.inner_rect;
    let max_y = bough_egui::store_known_max_scroll_y(
        ui.ctx(),
        sa_out.id,
        sa_out.content_size.y,
        actual_vp.height(),
    );
    tab_cache.gallery_autoscroll.set_max_scroll_y(max_y);
    let actual_scroll_y = sa_out.state.clamped_offset().y.max(0.0);
    let actual_content_h = sa_out.content_size.y.max(actual_vp.height());
    let prev_gallery_y = tab_cache.gallery_scroll_y;
    tab_cache.gallery_scroll_y = actual_scroll_y;
    let _ = vp_h;

    if deferred_scroll_issued {
        // Request one settle frame after scroll_with_delta_animation adjusts ScrollArea offset
        ui.ctx().request_repaint();
    } else if (prev_gallery_y - actual_scroll_y).abs() >= 1.0
        || (session.scroll_y() - actual_scroll_y).abs() >= 1.0
        || (session.viewport_height() - actual_vp.height()).abs() >= 1.0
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
            bough_egui::resolve_clamped_focus_by_rects(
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
                content_height: actual_content_h,
                suppress_focus_clamp,
                clamped_focused_idx,
            },
        )));
    }

    tab_cache
        .gallery_autoscroll
        .post_scroll_area(ui, actual_vp, &p);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_single_gallery_card(
    ui: &mut Ui,
    tab_id: Option<TabId>,
    is_container: bool,
    repo: &crate::model::repository::ChanRepository,
    is_private: bool,
    media_store: &MediaStore,
    session: &TabSession,
    item: StreamPostRef<'_>,
    font_scale: f32,
    gallery_layout_mode: crate::model::settings::GalleryLayoutMode,
    palette: &AppPalette,
    for_screenshot: bool,
    out_messages: &mut Vec<Message>,
) -> egui::Rect {
    let p = *palette;
    let scale = font_scale.clamp(0.5, 3.0);
    let post = item.post;
    let p_no = post.no;
    let is_focused = !for_screenshot && item.index == session.focused_idx();
    let is_selected = !for_screenshot && session.is_post_selected(p_no);

    let border_col = if is_focused { p.accent } else { p.border_color };
    let border_w: f32 = if is_focused { 2.0 } else { 1.0 };
    let custom_border = border_w > 1.0;
    let inner_w: f32 = 190.0 - 16.0 - 2.0;
    let header_h = (16.0 * scale).round().max(14.0);
    let fname_h = (15.0 * scale).round().max(13.0);
    let meta_h = (14.0 * scale).round().max(12.0);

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
                        && crate::egui_view::post_card::render_post_select_checkbox_toggled(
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

                    if is_container {
                        let rem_before_badge = ui.available_width().max(40.0);
                        let num_str = format!("#{p_no}");
                        let num_font =
                            egui::FontId::proportional((11.0 * scale).round().max(8.0));
                        let num_w = ui.fonts_mut(|f| {
                            f.layout_no_wrap(num_str.clone(), num_font.clone(), p.text_secondary)
                                .size()
                                .x
                        });
                        let badge_max_w = (rem_before_badge - num_w - 14.0).max(36.0);
                        Frame::NONE
                            .fill(p.bg_input)
                            .stroke(Stroke::new(1.0, p.border_color))
                            .corner_radius(CornerRadius::same(3))
                            .inner_margin(Margin::symmetric(4, 1))
                            .show(ui, |ui| {
                                render_elided_single_line(
                                    ui,
                                    format!("/{}/#{}", item.board_code, item.thread_no),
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
                            p.text_secondary
                        };
                        render_elided_in_rect(
                            ui,
                            r_rect,
                            num_str,
                            (11.0 * scale).round(),
                            num_col,
                            Align::RIGHT,
                        );
                        if let Some(date) = post.now.as_deref().filter(|d| !d.is_empty()) {
                            r_resp.on_hover_text(date);
                        }
                    } else {
                        ui.label(
                            RichText::new(format!("#{p_no}"))
                                .size((11.0 * scale).round())
                                .color(if is_focused {
                                    p.accent
                                } else {
                                    p.text_secondary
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
            let (t_w, t_h) =
                compute_thumbnail_pixel_dims(post.tn_w, post.tn_h, post.w, post.h, 150.0);
            let slot_h = match gallery_layout_mode {
                crate::model::settings::GalleryLayoutMode::Tight => t_h.max(28.0),
                crate::model::settings::GalleryLayoutMode::Fixed => 150.0,
            };
            let thumb_key = repo.peek_media(
                is_private,
                crate::model::repository::MediaQuery::ThreadThumbnail {
                    board: item.board_code,
                    thread_no: item.thread_no,
                    post,
                },
            );

            let (box_rect, _) =
                cui.allocate_exact_size(Vec2::new(inner_w, slot_h), Sense::hover());
            let img_rect = egui::Rect::from_center_size(box_rect.center(), Vec2::new(t_w, t_h));
            let hit_id = Id::unique(("chan_egui_gallery_thumb", tab_id, item.board_code, p_no));
            let sense = if for_screenshot {
                Sense::hover()
            } else {
                Sense::click()
            };
            let resp = cui.interact(img_rect, hit_id, sense);

            if let Some(ref key) = thumb_key
                && media_store.is_media_available(key.clone())
            {
                if let Some(tid) = tab_id {
                    bough_egui::record_tab_private_media(cui.ctx(), tid, key);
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

            let is_video = post.is_video();
            let is_gif = post
                .ext
                .as_deref()
                .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
            let is_spoiler = post.is_spoiler();
            let has_local_orig = repo
                .peek_media(
                    is_private,
                    crate::model::repository::MediaQuery::ThreadOriginal {
                        board: item.board_code,
                        thread_no: item.thread_no,
                        post,
                    },
                )
                .is_some();

            if is_video || is_gif || is_spoiler || has_local_orig {
                let overlay_painter = cui.painter_at(box_rect);
                let inset = box_rect.shrink(3.0);
                if is_spoiler {
                    paint_gallery_corner_pill(
                        &overlay_painter,
                        inset.left_top(),
                        egui::Align2::LEFT_TOP,
                        "⚠ SPOILER",
                        p.danger.gamma_multiply(0.92),
                        bough_egui::theme::contrast_text_on_color(&p, p.danger),
                        None,
                    );
                }
                if is_video {
                    let tag = if post
                        .ext
                        .as_deref()
                        .is_some_and(|e| e.eq_ignore_ascii_case(".mp4"))
                    {
                        "▶ MP4"
                    } else {
                        "▶ WEBM"
                    };
                    paint_gallery_corner_pill(
                        &overlay_painter,
                        inset.left_bottom(),
                        egui::Align2::LEFT_BOTTOM,
                        tag,
                        p.accent.gamma_multiply(0.92),
                        bough_egui::theme::contrast_text_on_color(&p, p.accent),
                        None,
                    );
                } else if is_gif {
                    paint_gallery_corner_pill(
                        &overlay_painter,
                        inset.left_bottom(),
                        egui::Align2::LEFT_BOTTOM,
                        "▶ GIF",
                        p.accent_green.gamma_multiply(0.92),
                        bough_egui::theme::contrast_text_on_color(&p, p.accent_green),
                        None,
                    );
                }
                if has_local_orig {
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
                        "💾 Local",
                        local_bg,
                        p.accent_green,
                        Some(Stroke::new(1.0, p.accent_green)),
                    );
                }
            }

            // 3. Filename & dimensions (single-line elided strictly within `inner_w`)
            let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
            let ext = post.ext.as_deref().unwrap_or("");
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

            let dim_str = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
            let meta_str = match post.fsize {
                Some(sz) => format!("{dim_str} • {}", format_filesize(sz)),
                None => dim_str,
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
        let gid = egui_gallery_card_id(tid, p_no);
        ui.ctx().data_mut(|d| d.insert_temp(gid, card_rect));
    }

    if !for_screenshot
        && ui.rect_contains_pointer(card_rect)
        && !was_card_pointer_consumed(ui.ctx())
    {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if thumb_clicked {
            mark_card_pointer_consumed(ui.ctx());
            out_messages.push(Message::PostStream(PostStreamMessage::PostFocused(
                item.index,
            )));
            out_messages.push(Message::PostStream(PostStreamMessage::OpenMediaExternal(
                p_no,
            )));
        } else if thumb_right_clicked
            || (!inner_btn_clicked
                && ui
                    .ctx()
                    .input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)))
        {
            mark_card_pointer_consumed(ui.ctx());
            if is_container {
                out_messages.push(Message::PostStream(PostStreamMessage::OpenThread {
                    board_code: item.board_code.to_string(),
                    thread_no: item.thread_no,
                    post_no: p_no,
                }));
            } else {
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
            out_messages.push(Message::PostStream(PostStreamMessage::PostFocused(
                item.index,
            )));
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
                let items: Vec<StreamPostRef<'_>> = stream
                    .iter()
                    .filter(|it| {
                        (job.plan.post_nos.contains(&it.post.stream_key())
                            || job.plan.post_nos.contains(&it.post.no))
                            && it.post.has_file()
                    })
                    .collect();
                let cols = ((ui.available_width() - 4.0 + 12.0) / (190.0 + 12.0))
                    .floor()
                    .max(1.0) as usize;
                let mut sink = Vec::new();
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                for chunk in items.chunks(cols) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        for &item in chunk {
                            let r = render_single_gallery_card(
                                ui,
                                None,
                                is_container,
                                &job.repo,
                                job.is_private,
                                media_store,
                                &job.session,
                                item,
                                job.font_scale,
                                job.gallery_layout_mode,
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
