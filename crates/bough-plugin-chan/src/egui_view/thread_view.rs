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
    reset_card_interaction_flags, trilinear_mipmap_texture_options,
};
use bough_runtime::{MediaStore, ScrollOp};
use egui::{
    Align, CornerRadius, CursorIcon, Frame, Image, Layout, Margin, RichText, ScrollArea, Sense,
    Stroke, Ui, Vec2,
};

use crate::core::geometry::estimate_stream_post_height_headless;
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
    let archive = core.archive_for_tab(snap.tabs, snap.topology(), tab_id);
    let tab_kind = variant.tab_kind();
    let font_scale = core.settings.post_font_scale;
    let width_mode = core.settings.post_card_width_mode;
    let max_card_width = core.settings.effective_post_card_max_width();

    tab_cache.sync_session_frame_checks(session, &tab_kind, &core.compiled_filters);

    let view_mode = session.view_mode;
    let stream_opt = session.post_stream_with_board(variant.default_board());
    let stream_index = session.stream_index();
    let total_posts = stream_opt.as_ref().map_or(0, |s| s.len());
    let total_images = stream_index.total_images;

    // 1. Top Toolbar
    ui_chan_toolbar(ui, &p, |left_ui, right_ui| {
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
                    Frame::NONE
                        .fill(p.danger)
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(7, 2))
                        .show(left_ui, |ui| {
                            ui.label(RichText::new("404").size(11.0).strong().color(p.text_primary));
                        });
                }

                if unread_count > 0 {
                    let unread_you = session.unread_you_count;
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
                        out_messages.push(Message::PostStream(PostStreamMessage::JumpToNewPosts));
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

        if ui_toolbar_toggle_button(left_ui, "✏ Reply", session.draft.is_open, &p).clicked() {
            out_messages.push(Message::PostStream(PostStreamMessage::ToggleQuickReply));
        }

        let selected_count = session.selected_posts.len();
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
        if let Some(ref status) = session.screenshot_status {
            ui_toolbar_pill(left_ui, status, &p);
        }

        // Right-to-left controls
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

        if ui_toolbar_refresh_button(right_ui, core.is_refreshing, &p).clicked() {
            out_messages.push(Message::PostStream(PostStreamMessage::Refresh));
        }

        if let Some(next_filter) =
            ui_toolbar_filter_input(right_ui, tab_id, &session.search_filter, &p)
        {
            out_messages.push(Message::PostStream(PostStreamMessage::FilterChanged(
                next_filter,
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
    });

    // Compute in-page search match indices if active
    let highlight_matches: BTreeSet<usize> = if session.in_page_search_highlight
        && !session.in_page_search_query.trim().is_empty()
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
            archive,
            snap.media,
            &p,
            font_scale,
            out_messages,
        );
        return;
    }

    // 3. Empty / Loading / 404 States when stream is None
    let Some(ref stream) = stream_opt else {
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

    // 4. Synchronize VirtualList geometry key & cached O(1) height estimates
    let mut state_hasher = std::collections::hash_map::DefaultHasher::new();
    variant.is_container().hash(&mut state_hasher);
    (view_mode as u8).hash(&mut state_hasher);
    session.search_filter.hash(&mut state_hasher);
    session.stream.expansion_state_hash().hash(&mut state_hasher);
    session.nested_quotes.len().hash(&mut state_hasher);
    session.you_posts.len().hash(&mut state_hasher);
    session
        .delete_confirm
        .as_ref()
        .map(|d| d.post_no)
        .hash(&mut state_hasher);

    let geom_key = compute_egui_stream_geometry_key(
        vp_w,
        vp_h,
        font_scale,
        width_mode,
        max_card_width,
        state_hasher.finish(),
        !session.stream.expanded_media.is_empty(),
    );
    tab_cache.post_stream.ensure_geometry_key(geom_key);

    if tab_cache.est_heights_key != geom_key || tab_cache.est_heights.len() != visible_items.len() {
        tab_cache.est_heights_key = geom_key;
        tab_cache.est_visible_post_nos = visible_items.iter().map(|it| it.post.no).collect();
        tab_cache.est_heights = visible_items
            .iter()
            .map(|item| {
                tab_cache
                    .post_stream
                    .measured_heights
                    .get(&item.post.no)
                    .copied()
                    .unwrap_or_else(|| {
                        estimate_stream_post_height_headless(
                            session,
                            item,
                            variant.is_container(),
                            &stream_index,
                            font_scale,
                            width_mode,
                            max_card_width,
                        )
                    })
            })
            .collect();
    } else {
        // Refine any recently measured heights in O(mounted_range.len()) instead of O(1,200)!
        let prev_range = tab_cache.post_stream.last_mounted_range.clone();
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
        client: &core.client,
        archive,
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
    let est_heights_snapshot: Vec<f32> = tab_cache.est_heights.clone();
    let ChanEguiTabCache {
        post_stream,
        rich_comments,
        ..
    } = tab_cache;

    let actual_vp_rect = post_stream.show_virtual_cards(
        ui,
        ("chan_egui_post_stream", tab_id, variant.is_container()),
        visible_items.len(),
        &est_heights_snapshot,
        |vis_i| visible_items[vis_i].post.no,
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
                item.post.no,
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

    // Refine est_heights for newly mounted items on this frame
    let cur_range = tab_cache.post_stream.last_mounted_range.clone();
    let end = cur_range.end.min(tab_cache.est_heights.len());
    for (vis_i, item) in visible_items
        .iter()
        .enumerate()
        .take(end)
        .skip(cur_range.start.min(end))
    {
        if let Some(&mh) = tab_cache.post_stream.measured_heights.get(&item.post.no) {
            tab_cache.est_heights[vis_i] = mh;
        }
    }

    // Sync viewport metrics back to ChanCore TabSession when changed outside deadband
    let actual_scroll_y = tab_cache.post_stream.stream.scroll_y;
    let actual_content_h = tab_cache.post_stream.stream.content_height;
    if !session.stream.is_within_scroll_deadband(
        actual_scroll_y,
        actual_vp_rect.width(),
        actual_vp_rect.height(),
        actual_content_h,
    ) || session.pending_scroll_realign.is_some()
    {
        out_messages.push(Message::PostStream(PostStreamMessage::Scrolled(
            StreamViewport {
                scroll_y: actual_scroll_y,
                viewport_y: actual_vp_rect.min.y,
                viewport_width: actual_vp_rect.width(),
                viewport_height: actual_vp_rect.height(),
                content_height: actual_content_h,
            },
        )));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_gallery_mode_body(
    ui: &mut Ui,
    tab_cache: &mut ChanEguiTabCache,
    core: &ChanCore,
    tab_id: TabId,
    variant: EguiPostStreamVariant<'_>,
    session: &TabSession,
    archive: Option<&crate::model::archive_store::ArchiveStore>,
    media_store: &MediaStore,
    palette: &AppPalette,
    font_scale: f32,
    out_messages: &mut Vec<Message>,
) {
    reset_card_interaction_flags(ui.ctx());
    let p = *palette;
    let pre_rect = ui.available_rect_before_wrap();
    let vp_h = pre_rect.height().max(200.0);

    let mut override_y = tab_cache
        .gallery_autoscroll
        .pre_scroll_step(ui.ctx(), tab_cache.gallery_scroll_y);
    let mut align_post_no: Option<u64> = None;
    for op in std::mem::take(&mut tab_cache.pending_gallery_ops) {
        match op {
            ScrollOp::SnapTop => override_y = Some(0.0),
            ScrollOp::SnapBottom => override_y = Some(1_000_000.0),
            ScrollOp::ScrollToY(y) => override_y = Some(y.max(0.0)),
            ScrollOp::ScrollBy(dy) => {
                override_y = Some((tab_cache.gallery_scroll_y + dy).max(0.0));
            }
            ScrollOp::AlignItem { item_key, .. } => align_post_no = Some(item_key),
        }
    }

    let mut sa = ScrollArea::vertical()
        .id_salt(("chan_egui_gallery_scroll", tab_id, variant.is_container()))
        .auto_shrink([false, false]);
    if let Some(y) = override_y {
        sa = sa.vertical_scroll_offset(y);
    }

    let stream_opt = session.post_stream_with_board(variant.default_board());
    let sa_out = sa.show(ui, |ui| {
        Frame::NONE.inner_margin(Margin::same(16)).show(ui, |ui| {
            let Some(ref stream) = stream_opt else {
                ui.label(
                    RichText::new("Loading gallery media...")
                        .size(14.0)
                        .color(p.text_muted),
                );
                return;
            };

            let gallery_items: Vec<StreamPostRef<'_>> = stream
                .iter()
                .filter(|it| {
                    it.post.has_file()
                        && session.is_post_visible_in_tab(
                            it.post,
                            it.board_code,
                            &core.compiled_filters,
                        )
                })
                .collect();

            if gallery_items.is_empty() {
                ui.label(
                    RichText::new("No media attachments match the current filter.")
                        .size(14.0)
                        .color(p.text_muted),
                );
                return;
            }

            let cols = ((ui.available_width() + 12.0) / (190.0 + 12.0))
                .floor()
                .max(1.0) as usize;
            ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
            for chunk in gallery_items.chunks(cols) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for &item in chunk {
                        let rect = render_single_gallery_card(
                            ui,
                            Some(tab_id),
                            variant.is_container(),
                            &core.client,
                            archive,
                            media_store,
                            session,
                            item,
                            font_scale,
                            &p,
                            false,
                            out_messages,
                        );
                        if align_post_no == Some(item.post.no) {
                            ui.scroll_to_rect(rect, Some(Align::Center));
                        }
                    }
                });
            }
        });
    });

    tab_cache.gallery_scroll_y = sa_out.state.clamped_offset().y.max(0.0);
    let _ = vp_h;
    tab_cache
        .gallery_autoscroll
        .post_scroll_area(ui, sa_out.inner_rect, &p);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_single_gallery_card(
    ui: &mut Ui,
    tab_id: Option<TabId>,
    is_container: bool,
    client: &crate::model::api::ChanClient,
    archive: Option<&crate::model::archive_store::ArchiveStore>,
    media_store: &MediaStore,
    session: &TabSession,
    item: StreamPostRef<'_>,
    font_scale: f32,
    palette: &AppPalette,
    for_screenshot: bool,
    out_messages: &mut Vec<Message>,
) -> egui::Rect {
    let p = *palette;
    let scale = font_scale.clamp(0.5, 3.0);
    let post = item.post;
    let p_no = post.no;
    let is_focused = !for_screenshot && item.index == session.focused_idx;
    let is_selected = !for_screenshot && session.is_post_selected(p_no);

    let border_col = if is_focused { p.accent } else { p.border_color };
    let border_w = if is_focused { 2.0 } else { 1.0 };

    let mut prepared = Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(border_w, border_col))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .begin(ui);

    let mut thumb_clicked = false;
    let mut thumb_right_clicked = false;
    let mut inner_btn_clicked = false;

    {
        let cui = &mut prepared.content_ui;
        cui.set_min_width(174.0);
        cui.set_max_width(174.0);
        cui.spacing_mut().item_spacing.y = 4.0;

        // 1. Header row
        cui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if !for_screenshot {
                let chk_lbl = if is_selected { "✓" } else { "☐" };
                let chk_fg = if is_selected {
                    p.text_primary
                } else {
                    p.text_muted
                };
                let chk_bg = if is_selected {
                    p.accent
                } else {
                    egui::Color32::TRANSPARENT
                };
                let btn = egui::Button::new(RichText::new(chk_lbl).size(10.0).color(chk_fg))
                    .fill(chk_bg)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(2));
                if ui.add(btn).clicked() {
                    inner_btn_clicked = true;
                    mark_card_pointer_consumed(ui.ctx());
                    out_messages.push(Message::PostStream(PostStreamMessage::ToggleSelectPost(
                        p_no,
                    )));
                }
            }

            if is_container {
                Frame::NONE
                    .fill(p.bg_input)
                    .stroke(Stroke::new(1.0, p.border_color))
                    .corner_radius(CornerRadius::same(3))
                    .inner_margin(Margin::symmetric(4, 1))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("/{}/#{}", item.board_code, item.thread_no))
                                .size(10.0)
                                .color(p.accent),
                        );
                    });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let lbl = ui.label(
                        RichText::new(format!("#{p_no}"))
                            .size((11.0 * scale).round())
                            .color(if is_focused {
                                p.accent
                            } else {
                                p.text_secondary
                            }),
                    );
                    if let Some(date) = post.now.as_deref().filter(|d| !d.is_empty()) {
                        lbl.on_hover_text(date);
                    }
                });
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
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(post.clean_name())
                                .size((10.0 * scale).round())
                                .color(p.text_muted),
                        )
                        .truncate(),
                    );
                });
            }
        });

        // 2. Centered Thumbnail
        let (t_w, t_h) = compute_thumbnail_pixel_dims(post.tn_w, post.tn_h, post.w, post.h, 150.0);
        let thumb_key = client
            .resolve_thread_thumbnail(archive, item.board_code, item.thread_no, post)
            .or_else(|| client.resolve_board_thumbnail(archive, item.board_code, post));

        cui.vertical_centered(|ui| {
            let sense = if for_screenshot {
                Sense::hover()
            } else {
                Sense::click()
            };
            let resp = if let Some(ref key) = thumb_key
                && media_store.is_media_available(key.clone())
            {
                if let Some(tid) = tab_id {
                    bough_egui::record_tab_private_media(ui.ctx(), tid, key);
                }
                let uri = media_key_to_uri(key);
                ui.add(
                    Image::from_uri(uri)
                        .texture_options(trilinear_mipmap_texture_options())
                        .fit_to_exact_size(Vec2::new(t_w, t_h))
                        .corner_radius(CornerRadius::same(4))
                        .sense(sense),
                )
            } else {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(t_w, t_h), sense);
                ui.painter_at(r).rect(
                    r,
                    CornerRadius::same(4),
                    p.bg_input,
                    Stroke::new(1.0, p.border_subtle),
                    egui::StrokeKind::Inside,
                );
                ui.painter_at(r).text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    "📷 Loading...",
                    egui::FontId::proportional(11.0),
                    p.text_muted,
                );
                resp
            };
            if !for_screenshot {
                if resp.clicked() {
                    thumb_clicked = true;
                } else if resp.secondary_clicked() {
                    thumb_right_clicked = true;
                }
            }
        });

        // 3. Badges row
        let is_video = post.is_video();
        let is_gif = post
            .ext
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
        let is_spoiler = post.is_spoiler();
        let has_local_orig = client
            .resolve_thread_media(archive, item.board_code, item.thread_no, post)
            .is_some();

        if is_video || is_gif || is_spoiler || has_local_orig {
            cui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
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
                    crate::egui_view::post_card::render_status_pill(
                        ui,
                        tag,
                        p.accent,
                        p.text_primary,
                    );
                } else if is_gif {
                    crate::egui_view::post_card::render_status_pill(
                        ui,
                        "▶ GIF",
                        p.accent_green,
                        p.text_primary,
                    );
                }
                if is_spoiler {
                    crate::egui_view::post_card::render_status_pill(
                        ui,
                        "⚠️ SPOILER",
                        p.danger,
                        p.text_primary,
                    );
                }
                if has_local_orig {
                    crate::egui_view::post_card::render_status_pill(
                        ui,
                        "💾 Local",
                        p.bg_input,
                        p.accent_green,
                    );
                }
            });
        }

        // 4. Filename & dimensions
        let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
        let ext = post.ext.as_deref().unwrap_or("");
        cui.add(
            egui::Label::new(
                RichText::new(format!("{fname}{ext}"))
                    .size((11.0 * scale).round())
                    .color(p.text_primary),
            )
            .truncate(),
        );

        let dim_str = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
        let meta_str = match post.fsize {
            Some(sz) => format!("{dim_str} • {}", format_filesize(sz)),
            None => dim_str,
        };
        cui.add(
            egui::Label::new(
                RichText::new(meta_str)
                    .size((10.0 * scale).round())
                    .color(p.text_muted),
            )
            .truncate(),
        );
    }

    let outer = prepared.end(ui);
    let card_rect = outer.rect;

    if let Some(tid) = tab_id {
        let gid = egui_gallery_card_id(tid, p_no);
        ui.ctx().data_mut(|d| d.insert_temp(gid, card_rect));
    }

    if !for_screenshot && ui.rect_contains_pointer(card_rect) {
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
                .input(|i| i.pointer.button_clicked(egui::PointerButton::Primary))
        {
            mark_card_pointer_consumed(ui.ctx());
            out_messages.push(Message::PostStream(PostStreamMessage::PostFocused(
                item.index,
            )));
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
    let archive = job.archive.as_ref();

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
                    .filter(|it| job.plan.post_nos.contains(&it.post.no) && it.post.has_file())
                    .collect();
                let cols = ((ui.available_width() + 12.0) / (190.0 + 12.0))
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
                                &job.client,
                                archive,
                                media_store,
                                &job.session,
                                item,
                                job.font_scale,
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
        client: &job.client,
        archive,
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
                if !job.plan.post_nos.contains(&item.post.no) {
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
