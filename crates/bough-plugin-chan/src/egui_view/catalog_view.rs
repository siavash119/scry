//! Responsive 2D wrapping `Catalog` grid view (`/{board}/catalog`) with sort selector
//! (`BumpOrder`, `Date`, `Replies`, `Images`), search filter, child/background thread opening,
//! and `MiddleClickAutoScroll`.

use std::collections::BTreeSet;

use bough_core::{MediaKey, TabId};
use bough_egui::{
    EguiViewContext, PluginSnapshot, compute_thumbnail_pixel_dims, contrast_text_on_highlight,
    mark_card_pointer_consumed, mark_middle_press_consumed, media_key_to_uri,
    record_tab_private_media, reset_card_interaction_flags, trilinear_mipmap_texture_options,
};
use bough_runtime::{MediaStore, ScrollOp};
use egui::{
    Align, CornerRadius, CursorIcon, Frame, Image, Layout, Margin, PointerButton, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2,
};

use crate::core::{CatalogMessage, ChanCore, Message, TabSession};
use crate::egui_view::rich_comment::build_comment_layout_job;
use crate::egui_view::state::ChanEguiTabCache;
use crate::egui_view::{
    egui_catalog_card_id, ui_chan_toolbar, ui_toolbar_button, ui_toolbar_filter_input,
    ui_toolbar_pill, ui_toolbar_refresh_button, ui_toolbar_toggle_button,
};
use crate::model::api::ChanClient;
use crate::model::api::catalog::CatalogThread;
use crate::model::archive_store::ArchiveStore;
use crate::model::session::CatalogSort;
use crate::model::tab::ChanRoute;

#[allow(clippy::too_many_arguments)]
pub fn ui_catalog_view(
    ui: &mut Ui,
    tab_cache: &mut ChanEguiTabCache,
    core: &ChanCore,
    tab_id: TabId,
    _route: &ChanRoute,
    board_code: &str,
    snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
    ctx: &EguiViewContext<'_>,
    out_messages: &mut Vec<Message>,
) {
    let p = ctx.palette;
    let session = snap.tab(tab_id).unwrap_or(&core.default_state);
    let archive = core.archive_for_tab(snap.tabs, snap.topology(), tab_id);
    let font_scale = core.settings.post_font_scale;
    let scale = font_scale.clamp(0.5, 3.0);
    let active_sort = session.catalog_sort();
    let threads = session.visible_catalog_threads(board_code, &core.compiled_filters);
    let total_count = threads.len();

    // 1. Top Toolbar
    ui_chan_toolbar(ui, &p, |left_ui, right_ui| {
        left_ui.label(
            RichText::new(format!("/{board_code}/ - Catalog"))
                .size(14.0)
                .strong()
                .color(p.text_primary),
        );
        ui_toolbar_pill(left_ui, &format!("{total_count} threads"), &p);

        if ui_toolbar_button(left_ui, "📌 Index", &p).clicked() {
            out_messages.push(Message::Catalog(CatalogMessage::BackToBoard));
        }
        if ui_toolbar_toggle_button(left_ui, "✏ New Thread", session.draft.is_open, &p).clicked() {
            out_messages.push(Message::Catalog(CatalogMessage::ToggleQuickReply));
        }

        // Right-to-left controls
        if ui_toolbar_refresh_button(right_ui, core.is_refreshing, &p).clicked() {
            out_messages.push(Message::Catalog(CatalogMessage::Refresh));
        }
        if let Some(next_filter) =
            ui_toolbar_filter_input(right_ui, tab_id, &session.search_filter, &p)
        {
            out_messages.push(Message::Catalog(CatalogMessage::FilterChanged(next_filter)));
        }
        for (sort_val, label) in [
            (CatalogSort::Images, "Image Count"),
            (CatalogSort::Replies, "Reply Count"),
            (CatalogSort::Date, "Creation Date"),
            (CatalogSort::BumpOrder, "Bump Order"),
        ] {
            if ui_toolbar_toggle_button(right_ui, label, active_sort == sort_val, &p).clicked() {
                out_messages.push(Message::Catalog(CatalogMessage::SortChanged(sort_val)));
            }
        }
    });

    let highlight_matches: BTreeSet<usize> = if session.in_page_search_highlight
        && !session.in_page_search_query.trim().is_empty()
    {
        session
            .matching_visible_post_indices(board_code, &core.compiled_filters)
            .into_iter()
            .collect()
    } else {
        BTreeSet::new()
    };

    reset_card_interaction_flags(ui.ctx());

    let mut override_y = tab_cache
        .catalog_autoscroll
        .pre_scroll_step(ui.ctx(), tab_cache.catalog_scroll_y);
    let mut smooth_delta_y: Option<f32> = None;
    let mut align_thread_no: Option<u64> = None;
    for op in std::mem::take(&mut tab_cache.pending_catalog_ops) {
        match op {
            ScrollOp::SnapTop => {
                if ctx.smooth_keyboard_scrolling {
                    smooth_delta_y = Some(-tab_cache.catalog_scroll_y);
                } else {
                    override_y = Some(0.0);
                }
            }
            ScrollOp::SnapBottom => {
                if ctx.smooth_keyboard_scrolling {
                    smooth_delta_y = Some(1_000_000.0);
                } else {
                    override_y = Some(1_000_000.0);
                }
            }
            ScrollOp::ScrollToY(y) => {
                let ty = y.max(0.0);
                if ctx.smooth_keyboard_scrolling {
                    smooth_delta_y = Some(ty - tab_cache.catalog_scroll_y);
                } else {
                    override_y = Some(ty);
                }
            }
            ScrollOp::ScrollBy(dy) => {
                if ctx.smooth_keyboard_scrolling {
                    smooth_delta_y = Some(smooth_delta_y.unwrap_or(0.0) + dy);
                } else {
                    override_y = Some((tab_cache.catalog_scroll_y + dy).max(0.0));
                }
            }
            ScrollOp::AlignItem { item_key, .. } => align_thread_no = Some(item_key),
        }
    }

    let mut sa = ScrollArea::vertical()
        .id_salt(("chan_egui_catalog_scroll", tab_id))
        .animated(ctx.smooth_keyboard_scrolling)
        .auto_shrink([false, false]);
    if let Some(y) = override_y {
        sa = sa.vertical_scroll_offset(y);
    }

    let clean_board = ArchiveStore::clean_board(board_code);

    let sa_out = sa.show(ui, |ui| {
        if let Some(dy) = smooth_delta_y {
            ui.scroll_with_delta(egui::vec2(0.0, -dy));
        }
        Frame::NONE.inner_margin(Margin::same(16)).show(ui, |ui| {
            if threads.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(36.0);
                    ui.label(
                        RichText::new("No catalog threads found matching filter.")
                            .size(14.0)
                            .color(p.text_muted),
                    );
                });
                return;
            }

            let card_outer_w = 186.0_f32;
            let gap = 12.0_f32;
            let avail_w = ui.available_width().max(card_outer_w);
            let cols = ((avail_w + gap) / (card_outer_w + gap)).floor().max(1.0) as usize;

            ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
            for (row_idx, chunk) in threads.chunks(cols).enumerate() {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (col_idx, thread) in chunk.iter().enumerate() {
                        let idx = row_idx * cols + col_idx;
                        let is_focused = idx == session.focused_idx;
                        let is_matched = highlight_matches.contains(&idx);
                        let rect = render_catalog_card(
                            ui,
                            tab_id,
                            &clean_board,
                            board_code,
                            thread,
                            is_focused,
                            is_matched,
                            scale,
                            &core.client,
                            archive,
                            snap.media,
                            &p,
                            out_messages,
                        );
                        if align_thread_no == Some(thread.no) {
                            ui.scroll_to_rect(rect, Some(Align::Center));
                        }
                    }
                });
            }
        });
    });

    tab_cache.catalog_scroll_y = sa_out.state.clamped_offset().y.max(0.0);
    tab_cache
        .catalog_autoscroll
        .post_scroll_area(ui, sa_out.inner_rect, &p);
}

fn resolve_catalog_thumbnail_key(
    clean_board: &str,
    thread: &CatalogThread,
    client: &ChanClient,
    archive: Option<&ArchiveStore>,
) -> Option<MediaKey> {
    let tim = thread.tim?;
    let fname = format!("{tim}s.jpg");
    let ym = ArchiveStore::year_month_from_timestamp(thread.time);
    if let Some(store) = archive {
        let p1 = store.board_index_thumbnails_dir(clean_board, &ym).join(&fname);
        if store.is_valid_media(&p1) {
            Some(MediaKey::Disk(p1))
        } else {
            let p2 = store
                .thread_thumbnails_dir(clean_board, thread.time, thread.no)
                .join(&fname);
            store.is_valid_media(&p2).then_some(MediaKey::Disk(p2))
        }
    } else {
        let k1 = ChanClient::private_board_thumbnail_filename_key(clean_board, &ym, &fname);
        if client.has_valid_private_media(&k1) {
            Some(k1)
        } else {
            let k2 =
                ChanClient::private_thread_thumbnail_filename_key(clean_board, thread.no, &fname);
            client.has_valid_private_media(&k2).then_some(k2)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_catalog_card(
    ui: &mut Ui,
    tab_id: TabId,
    clean_board: &str,
    board_code: &str,
    thread: &CatalogThread,
    is_focused: bool,
    is_matched: bool,
    scale: f32,
    client: &ChanClient,
    archive: Option<&ArchiveStore>,
    media_store: &MediaStore,
    palette: &bough_egui::AppPalette,
    out_messages: &mut Vec<Message>,
) -> Rect {
    let p = *palette;
    let s_title = (12.0 * scale).round();
    let s_com = (11.0 * scale).round();
    let s_stats = (10.0 * scale).round();

    let border_col = if is_matched {
        p.match_highlight
    } else if is_focused {
        p.accent
    } else {
        p.border_color
    };
    let border_w = if is_matched || is_focused { 2.0 } else { 1.0 };

    let mut prepared = Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(border_w, border_col))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .begin(ui);

    let inner_w = (186.0 - 16.0 - 2.0 * border_w).max(150.0);
    let text_wrap_w = (inner_w - 4.0).max(140.0);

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
                .intersect(Rect::from_min_size(inner_top, Vec2::new(inner_w, 10_000.0)));
            cui.set_clip_rect(inner_clip);
            cui.spacing_mut().item_spacing.y = 4.0;

            // 1. 150x150 Centered Thumbnail Box
            let thumb_key = resolve_catalog_thumbnail_key(clean_board, thread, client, archive);
            cui.vertical_centered(|ui| {
                let (box_rect, _) = ui.allocate_exact_size(Vec2::new(150.0, 150.0), Sense::hover());
                if let Some(ref key) = thumb_key
                    && media_store.is_media_available(key.clone())
                {
                    record_tab_private_media(ui.ctx(), tab_id, key);
                    let (tw, th) = compute_thumbnail_pixel_dims(
                        thread.tn_w,
                        thread.tn_h,
                        thread.w,
                        thread.h,
                        150.0,
                    );
                    let img_rect = Rect::from_center_size(box_rect.center(), Vec2::new(tw, th));
                    let mut img_ui = ui.new_child(
                        UiBuilder::new()
                            .max_rect(img_rect)
                            .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
                    );
                    let uri = media_key_to_uri(key);
                    img_ui.add(
                        Image::from_uri(uri)
                            .texture_options(trilinear_mipmap_texture_options())
                            .fit_to_exact_size(Vec2::new(tw, th))
                            .maintain_aspect_ratio(false)
                            .corner_radius(CornerRadius::same(4)),
                    );
                } else {
                    ui.painter_at(box_rect).rect(
                        box_rect,
                        CornerRadius::same(4),
                        p.bg_input,
                        Stroke::new(1.0, p.border_subtle),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter_at(box_rect).text(
                        box_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "🖼",
                        egui::FontId::proportional(24.0),
                        p.text_muted,
                    );
                }
            });

            // 2. Stats row: R: X / I: Y + Sticky / Closed / MATCH
            let replies_count = thread.replies.unwrap_or(0);
            let images_count = thread.images.unwrap_or(0);
            let mut stats_text = format!("R: {replies_count} / I: {images_count}");
            if thread.is_sticky() {
                stats_text.push_str(" 📌");
            }
            if thread.is_closed() {
                stats_text.push_str(" 🔒");
            }
            cui.vertical_centered(|ui| {
                let mut stats_job = egui::text::LayoutJob::single_section(
                    stats_text,
                    egui::TextFormat {
                        font_id: egui::FontId::proportional(s_stats.max(8.0)),
                        color: p.text_muted,
                        ..Default::default()
                    },
                );
                stats_job.wrap.max_width = text_wrap_w;
                stats_job.wrap.max_rows = 2;
                stats_job.halign = Align::Center;
                let stats_galley = ui.fonts_mut(|f| f.layout_job(stats_job));
                let stats_h = stats_galley.size().y.max(12.0);
                let (stats_rect, _) =
                    ui.allocate_exact_size(Vec2::new(inner_w, stats_h), Sense::hover());
                ui.painter_at(stats_rect).galley(
                    Pos2::new(stats_rect.center().x, stats_rect.min.y),
                    stats_galley,
                    p.text_muted,
                );
                if is_matched {
                    let fg = contrast_text_on_highlight(&p);
                    Frame::NONE
                        .fill(p.match_highlight)
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(Margin::symmetric(4, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new("MATCH").size(9.0).strong().color(fg));
                        });
                }
            });

            // 3. Subject (word-wrapped with character-break fallback for unbroken tokens, capped at 3 rows)
            let clean_sub = thread.clean_sub();
            if !clean_sub.is_empty() {
                let mut sub_job = egui::text::LayoutJob::single_section(
                    clean_sub.to_owned(),
                    egui::TextFormat {
                        font_id: egui::FontId::proportional(s_title.max(9.0)),
                        color: p.accent,
                        ..Default::default()
                    },
                );
                sub_job.wrap.max_width = text_wrap_w;
                sub_job.wrap.max_rows = 3;
                sub_job.wrap.overflow_character = Some('…');
                sub_job.halign = Align::Center;
                let mut sub_galley = cui.fonts_mut(|f| f.layout_job(sub_job.clone()));
                if sub_galley.size().x > text_wrap_w + 0.5 {
                    sub_job.wrap.break_anywhere = true;
                    sub_galley = cui.fonts_mut(|f| f.layout_job(sub_job));
                }
                let sub_h = sub_galley.size().y.max(14.0);
                let (sub_rect, _) =
                    cui.allocate_exact_size(Vec2::new(inner_w, sub_h), Sense::hover());
                cui.painter_at(sub_rect).galley(
                    Pos2::new(sub_rect.center().x, sub_rect.min.y),
                    sub_galley,
                    p.accent,
                );
            }

            // 4. Highlighted Teaser Comment (height-capped & strictly clamped to text_wrap_w)
            let clean_com = thread.clean_com();
            if !clean_com.is_empty() {
                let max_com_h = (72.0 * scale).round();
                let (mut job, _) =
                    build_comment_layout_job(clean_com, text_wrap_w, s_com, p.text_secondary, &p);
                job.halign = Align::Center;
                let mut galley = cui.fonts_mut(|f| f.layout_job(job.clone()));
                if galley.size().x > text_wrap_w + 0.5 {
                    job.wrap.break_anywhere = true;
                    galley = cui.fonts_mut(|f| f.layout_job(job));
                }
                let used_h = galley.size().y.clamp(0.0, max_com_h);
                let (com_rect, _) =
                    cui.allocate_exact_size(Vec2::new(inner_w, used_h), Sense::hover());
                let com_clip = cui.clip_rect().intersect(com_rect);
                cui.painter().with_clip_rect(com_clip).galley(
                    Pos2::new(com_rect.center().x, com_rect.min.y),
                    galley,
                    p.text_secondary,
                );
            } else {
                let _ = Pos2::ZERO;
            }
        });
    }

    let outer = prepared.end(ui);
    let card_rect = outer.rect;
    let cid = egui_catalog_card_id(tab_id, thread.no);
    ui.ctx().data_mut(|d| d.insert_temp(cid, card_rect));

    if ui.rect_contains_pointer(card_rect) {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let open_title = format!("/{board_code}/ - {}", thread.display_title());
        if ui
            .ctx()
            .input(|i| i.pointer.button_clicked(PointerButton::Primary))
        {
            mark_card_pointer_consumed(ui.ctx());
            out_messages.push(Message::Catalog(CatalogMessage::OpenThread {
                board_code: board_code.to_string(),
                thread_no: thread.no,
                title: open_title,
            }));
        } else if ui.ctx().input(|i| {
            i.pointer.button_clicked(PointerButton::Middle)
                || i.pointer.button_pressed(PointerButton::Middle)
        }) {
            mark_middle_press_consumed(ui.ctx());
            if ui
                .ctx()
                .input(|i| i.pointer.button_clicked(PointerButton::Middle))
            {
                out_messages.push(Message::Catalog(CatalogMessage::OpenThreadBackground {
                    board_code: board_code.to_string(),
                    thread_no: thread.no,
                    title: open_title,
                }));
            }
        }
    }

    card_rect
}
