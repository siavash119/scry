//! Responsive 2D wrapping `Catalog` grid view (`/{board}/catalog`) with sort selector
//! (`BumpOrder`, `Date`, `Replies`, `Images`), search filter, child/background thread opening,
//! and `MiddleClickAutoScroll`.

use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};

use scry_core::{TabId, UniformGridLayout};
use scry_egui::{
    EguiViewContext, PluginSnapshot, contrast_text_on_highlight, mark_card_pointer_consumed,
    mark_middle_press_consumed, media_key_to_uri, record_tab_private_media,
    reset_card_interaction_flags, show_virtual_uniform_grid_rows, trilinear_mipmap_texture_options,
    was_card_pointer_consumed, was_middle_press_consumed,
};
use scry_plugin_sdk::MediaStore;
use egui::{
    Align, CornerRadius, CursorIcon, Frame, Image, Layout, Margin, PointerButton, Pos2, Rect,
    RichText, Sense, Stroke, Ui, UiBuilder, Vec2,
};

use crate::core::geometry::{
    CATALOG_CARD_OUTER_WIDTH, CATALOG_MAX_SUBJECT_ROWS, CATALOG_MAX_TEASER_ROWS, GRID_CARD_GAP,
    GRID_VIEWPORT_PADDING, compute_catalog_thread_card_metrics,
};
use crate::core::{CatalogMessage, ChanCore, Message, TabSession};
use crate::egui_view::rich_comment::build_comment_layout_job_with_math;
use crate::egui_view::state::ChanEguiTabCache;
use crate::egui_view::{
    egui_catalog_card_id, ui_chan_toolbar, ui_toolbar_button, ui_toolbar_filter_input,
    ui_toolbar_pill, ui_toolbar_refresh_button, ui_toolbar_toggle_button,
};
use crate::model::api::catalog::CatalogThread;
use crate::model::repository::ChanRepository;
use crate::model::session::CatalogSort;
use crate::model::settings::GalleryLayoutMode;
use crate::model::tab::ChanRoute;

fn egui_catalog_card_border(
    is_focused: bool,
    is_matched: bool,
    p: &scry_egui::AppPalette,
) -> (egui::Color32, f32) {
    if is_focused {
        (p.accent, 2.0)
    } else if is_matched {
        (p.match_highlight, 2.0)
    } else {
        (p.border_color, 1.0)
    }
}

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
    let is_private = ctx.is_private || core.is_tab_private(snap.tabs, snap.topology(), tab_id);
    let scale = scry_core::post_font_scale(ctx.post_font_size);
    let active_sort = session.catalog_sort();
    let threads = session.visible_catalog_threads(board_code, &core.compiled_filters);
    let total_count = threads.len();

    // 1. Top Toolbar
    ui_chan_toolbar(
        ui,
        &p,
        out_messages,
        |left_ui, out_messages| {
            left_ui.label(
                RichText::new(format!("/{board_code}/ - Catalog"))
                    .size(14.0)
                    .strong()
                    .color(p.text_primary),
            );
            ui_toolbar_pill(left_ui, &format!("{total_count} threads"), &p);
            if let Some(refreshed_lbl) = scry_plugin_sdk::format_last_refreshed_pill(
                session.last_refreshed_unix(),
                ctx.timestamp_display_mode,
            ) {
                ui_toolbar_pill(left_ui, &refreshed_lbl, &p);
            }
            if ui_toolbar_refresh_button(left_ui, session.manual_refresh_wave(), &p).clicked() {
                out_messages.push(Message::Catalog(CatalogMessage::Refresh));
            }

            if ui_toolbar_button(left_ui, "Index", &p).clicked() {
                out_messages.push(Message::Catalog(CatalogMessage::BackToBoard));
            }
            if scry_egui::icons::egui_toolbar_icon_toggle_button(
                left_ui,
                scry_core::IconId::Pen,
                "New Thread",
                session.draft().is_open,
                &p,
            )
            .clicked()
            {
                out_messages.push(Message::Catalog(CatalogMessage::ToggleQuickReply));
            }
        },
        |right_ui, out_messages| {
            // Right-aligned controls in left-to-right visual order
            for (sort_val, label) in [
                (CatalogSort::BumpOrder, "Bump Order"),
                (CatalogSort::Date, "Creation Date"),
                (CatalogSort::Replies, "Reply Count"),
                (CatalogSort::Images, "Image Count"),
            ] {
                if ui_toolbar_toggle_button(right_ui, label, active_sort == sort_val, &p).clicked()
                {
                    out_messages.push(Message::Catalog(CatalogMessage::SortChanged(sort_val)));
                }
            }
            if let Some(next_filter) =
                ui_toolbar_filter_input(right_ui, tab_id, session.search_filter(), &p)
            {
                out_messages.push(Message::Catalog(CatalogMessage::FilterChanged(next_filter)));
            }
        },
    );

    let highlight_matches: BTreeSet<usize> = if session.in_page_search_highlight()
        && !session.in_page_search_query().trim().is_empty()
    {
        session
            .matching_visible_post_indices(board_code, &core.compiled_filters)
            .into_iter()
            .collect()
    } else {
        BTreeSet::new()
    };

    reset_card_interaction_flags(ui.ctx());
    let pre_vp_rect = ui.available_rect_before_wrap();
    let vp_h = pre_vp_rect.height().max(200.0);
    let gallery_layout_mode = core.settings.gallery_layout_mode;

    let mut cat_key_hasher = std::collections::hash_map::DefaultHasher::new();
    ((scale * 1000.0).round() as u32).hash(&mut cat_key_hasher);
    (gallery_layout_mode as u8).hash(&mut cat_key_hasher);
    ((ui.ctx().pixels_per_point() * 1000.0).round() as u32).hash(&mut cat_key_hasher);
    let cat_geom_key = cat_key_hasher.finish();
    if tab_cache.catalog_geom_key != cat_geom_key {
        tab_cache.catalog_geom_key = cat_geom_key;
        tab_cache.catalog_measured_heights.clear();
    }

    let mut newly_measured: Vec<(u64, f32)> = Vec::new();
    let mut rendered_avail_w: Option<f32> = None;
    let measured_map = &tab_cache.catalog_measured_heights;
    let pad_i8 = GRID_VIEWPORT_PADDING.round() as i8;

    let surf = tab_cache.catalog_scroll.show_viewport(
        ui,
        ("chan_egui_catalog_scroll", tab_id),
        ctx.smooth_keyboard_scrolling,
        ctx.scroll.focus_alignment,
        &p,
        |ui, rel_viewport, scroll_plan| {
        Frame::NONE.inner_margin(Margin::same(pad_i8)).show(ui, |ui| {
            if let Some(rec) = session.auth_recovery() {
                crate::egui_view::thread_view::show_chan_auth_recovery_banner_egui(
                    ui,
                    Some(tab_id),
                    rec,
                    core.cookie_store.shared(),
                    is_private,
                    None,
                    scale,
                    &p,
                    out_messages,
                );
                ui.add_space(12.0);
            } else if let Some(err) = session.load_error() {
                Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0, p.danger))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                scry_egui::icons::egui_icon(
                                    ui,
                                    scry_core::IconId::TriangleExclamation,
                                    13.5,
                                    p.danger,
                                );
                                ui.label(
                                    RichText::new("Unable to load catalog")
                                        .size(14.0)
                                        .strong()
                                        .color(p.danger),
                                );
                            });
                            ui.label(RichText::new(err).size(12.0).color(p.text_secondary));
                            if scry_egui::icons::egui_toolbar_icon_label_button(
                                ui,
                                scry_core::IconId::RotateRight,
                                "Retry",
                                &p,
                            )
                            .clicked()
                            {
                                out_messages.push(Message::Catalog(CatalogMessage::Refresh));
                            }
                        });
                    });
                ui.add_space(12.0);
            }

            if threads.is_empty() {
                if session.auth_recovery().is_none() && session.load_error().is_none() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(36.0);
                        ui.label(
                            RichText::new("No catalog threads found matching filter.")
                                .size(14.0)
                                .color(p.text_muted),
                        );
                    });
                }
                return;
            }

            let avail_w = ui.available_width().max(CATALOG_CARD_OUTER_WIDTH);
            rendered_avail_w = Some(avail_w);
            let card_keys: Vec<u64> = threads
                .iter()
                .map(|t| t.stream_item_key(board_code))
                .collect();
            let card_heights: Vec<f32> = threads
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    if gallery_layout_mode == GalleryLayoutMode::Tight
                        && let Some(&mh) = measured_map.get(&card_keys[i])
                    {
                        mh
                    } else {
                        compute_catalog_thread_card_metrics(t, scale, gallery_layout_mode, None)
                            .egui_outer_height
                    }
                })
                .collect();
            let grid_layout = UniformGridLayout::from_item_heights(
                threads.len(),
                avail_w,
                CATALOG_CARD_OUTER_WIDTH,
                GRID_CARD_GAP,
                GRID_CARD_GAP,
                |idx| card_heights[idx],
            );

            let _ = show_virtual_uniform_grid_rows(
                ui,
                rel_viewport,
                GRID_VIEWPORT_PADDING,
                vp_h,
                avail_w,
                &grid_layout,
                6,
                scroll_plan,
                |idx| card_keys[idx],
                |idx| card_heights[idx],
                |row_ui, idx| {
                    let thread = threads[idx];
                    let is_focused = idx == session.focused_idx();
                    let is_matched = highlight_matches.contains(&idx);
                    let rect = render_catalog_card(
                        row_ui,
                        tab_id,
                        board_code,
                        thread,
                        is_focused,
                        is_matched,
                        scale,
                        gallery_layout_mode,
                        &core.repo,
                        is_private,
                        snap.media,
                        &p,
                        out_messages,
                    );
                    if let Some(badge) = ctx
                        .hint_mode
                        .and_then(|hm| hm.badge_for(&format!("cat:{}", thread.no)))
                    {
                        scry_egui::hint_mode::paint_hint_corner_badge(row_ui, rect, badge, &p);
                    }
                    if rect.height() > 0.0 {
                        newly_measured.push((card_keys[idx], rect.height()));
                    }
                    rect
                },
            );
        });
        },
    );

    for (t_no, h) in newly_measured {
        tab_cache.catalog_measured_heights.insert(t_no, h);
    }

    let actual_scroll_y = surf.scroll_y;
    let actual_vp = surf.viewport_rect;
    let actual_content_h = surf.content_height;
    let grid_inner_changed = match (session.grid_inner_width(), rendered_avail_w) {
        (Some(prev), Some(cur)) => (prev - cur).abs() >= 1.0,
        (None, Some(_)) => true,
        _ => false,
    };
    if grid_inner_changed
        || (session.viewport_width() - actual_vp.width()).abs() >= 1.0
        || (session.viewport_height() - actual_vp.height()).abs() >= 1.0
        || (session.scroll_y() - actual_scroll_y).abs() >= 1.0
    {
        out_messages.push(Message::Board(crate::core::BoardMessage::Scrolled(
            crate::core::StreamViewport {
                scroll_y: actual_scroll_y,
                viewport_y: actual_vp.min.y,
                viewport_width: actual_vp.width(),
                viewport_height: actual_vp.height(),
                grid_inner_width: rendered_avail_w,
                content_height: actual_content_h,
                suppress_focus_clamp: surf.has_programmatic_target,
                clamped_focused_idx: None,
            },
        )));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_catalog_card(
    ui: &mut Ui,
    tab_id: TabId,
    board_code: &str,
    thread: &CatalogThread,
    is_focused: bool,
    is_matched: bool,
    scale: f32,
    gallery_layout_mode: GalleryLayoutMode,
    repo: &ChanRepository,
    is_private: bool,
    media_store: &MediaStore,
    palette: &scry_egui::AppPalette,
    out_messages: &mut Vec<Message>,
) -> Rect {
    let p = *palette;
    let metrics =
        compute_catalog_thread_card_metrics(thread, scale, gallery_layout_mode, None);
    let s_title = metrics.s_title;
    let s_com = metrics.s_com;
    let s_stats = metrics.s_stats;
    let stats_h = metrics.stats_h;
    let teaser_row_h = metrics.teaser_row_h;
    let max_text_h = metrics.max_text_h;

    let (border_col, border_w) = egui_catalog_card_border(is_focused, is_matched, &p);
    let custom_border = border_w > 1.0;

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

    let inner_w: f32 = metrics.outer_width - 16.0 - 2.0;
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

            // 1. Thumbnail Slot (`Tight` hugs proportional `th`; `Fixed` locks uniform `150x150` slot)
            let thumb_key = repo.peek_media(is_private, &thread.thumb_ref(board_code));
            let (tw, th, slot_h) = (metrics.thumb_w, metrics.thumb_h, metrics.slot_h);

            let (slot_rect, _) = cui.allocate_exact_size(Vec2::new(inner_w, slot_h), Sense::hover());
            if let Some(ref key) = thumb_key
                && media_store.is_media_available(key.clone())
            {
                record_tab_private_media(cui.ctx(), tab_id, key);
                let img_rect = Rect::from_center_size(slot_rect.center(), Vec2::new(tw, th));
                let mut img_ui = cui.new_child(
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
                let ph_h = if thread.has_file() {
                    th.max(28.0)
                } else {
                    64.0
                };
                let ph_rect = Rect::from_center_size(slot_rect.center(), Vec2::new(tw, ph_h));
                cui.painter_at(slot_rect).rect(
                    ph_rect,
                    CornerRadius::same(4),
                    p.bg_input,
                    Stroke::new(1.0, p.border_subtle),
                    egui::StrokeKind::Inside,
                );
                let icon_rect = egui::Rect::from_center_size(ph_rect.center(), egui::vec2(22.0, 22.0));
                scry_egui::icons::paint_icon(cui, icon_rect, scry_core::IconId::Image, p.text_muted);
            }

            // 2. Fixed single-line Stats row: optional `/board/` pill + R: X / I: Y + inline 📌 / 🔒 / MATCH
            let eff_board = thread.effective_board(board_code);
            let is_multiboard = crate::model::api::BoardSpec::is_multiboard_code(board_code);
            let replies_count = thread.replies.unwrap_or(0);
            let images_count = thread.images.unwrap_or(0);
            let is_sticky = thread.is_sticky();
            let is_closed = thread.is_closed();
            let stats_text = format!("R: {replies_count} / I: {images_count}");
            let badge_icons_w = (if is_sticky { 13.0 } else { 0.0 })
                + (if is_closed { 13.0 } else { 0.0 });

            let (stats_rect, _) =
                cui.allocate_exact_size(Vec2::new(inner_w, stats_h), Sense::hover());
            let board_galley = is_multiboard.then(|| {
                cui.fonts_mut(|f| {
                    f.layout_no_wrap(
                        format!("/{eff_board}/"),
                        egui::FontId::proportional((s_stats - 1.0).max(8.0)),
                        p.text_secondary,
                    )
                })
            });
            let board_pill_w = board_galley
                .as_ref()
                .map_or(0.0, |g| (g.size().x + 6.0).ceil() + 4.0);
            let match_galley = is_matched.then(|| {
                let fg = contrast_text_on_highlight(&p);
                cui.fonts_mut(|f| {
                    f.layout_no_wrap(
                        "MATCH".to_owned(),
                        egui::FontId::proportional(9.0),
                        fg,
                    )
                })
            });
            let match_pill_w = match_galley
                .as_ref()
                .map_or(0.0, |g| (g.size().x + 8.0).ceil() + 4.0);
            let avail_stats_w =
                (text_wrap_w - board_pill_w - badge_icons_w - match_pill_w).max(40.0);

            let mut stats_job = egui::text::LayoutJob::single_section(
                stats_text,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(s_stats.max(8.0)),
                    color: p.text_muted,
                    ..Default::default()
                },
            );
            stats_job.wrap.max_width = avail_stats_w;
            stats_job.wrap.max_rows = 1;
            stats_job.wrap.overflow_character = Some('…');
            let stats_galley = cui.fonts_mut(|f| f.layout_job(stats_job));
            let group_w = board_pill_w + stats_galley.size().x + badge_icons_w + match_pill_w;
            let group_left = (stats_rect.center().x - group_w * 0.5).max(stats_rect.min.x);
            let mut cursor_x = group_left;
            if let Some(bg) = board_galley {
                let pill_w = (bg.size().x + 6.0).ceil();
                let pill_h = (bg.size().y + 2.0).ceil().min(stats_h);
                let pill_rect = Rect::from_min_size(
                    Pos2::new(cursor_x, stats_rect.center().y - pill_h * 0.5),
                    Vec2::new(pill_w, pill_h),
                );
                cui.painter_at(stats_rect).rect(
                    pill_rect,
                    CornerRadius::same(3),
                    p.bg_card_alt,
                    Stroke::new(1.0, p.border_subtle),
                    egui::StrokeKind::Inside,
                );
                cui.painter_at(pill_rect).galley(
                    Pos2::new(
                        pill_rect.center().x - bg.size().x * 0.5,
                        pill_rect.center().y - bg.size().y * 0.5,
                    ),
                    bg,
                    p.text_secondary,
                );
                cursor_x += pill_w + 4.0;
            }
            let stats_y = stats_rect.min.y + ((stats_h - stats_galley.size().y) * 0.5).max(0.0);
            cui.painter_at(stats_rect).galley(
                Pos2::new(cursor_x, stats_y),
                stats_galley.clone(),
                p.text_muted,
            );
            cursor_x += stats_galley.size().x;
            if is_sticky {
                cursor_x += 3.0;
                let icon_rect = Rect::from_center_size(
                    Pos2::new(cursor_x + 5.0, stats_rect.center().y),
                    Vec2::new(10.0, 10.0),
                );
                scry_egui::icons::paint_icon(
                    cui,
                    icon_rect,
                    scry_core::IconId::Thumbtack,
                    p.accent_orange,
                );
                cursor_x += 10.0;
            }
            if is_closed {
                cursor_x += 3.0;
                let icon_rect = Rect::from_center_size(
                    Pos2::new(cursor_x + 5.0, stats_rect.center().y),
                    Vec2::new(10.0, 10.0),
                );
                scry_egui::icons::paint_icon(
                    cui,
                    icon_rect,
                    scry_core::IconId::Lock,
                    p.text_muted,
                );
                cursor_x += 10.0;
            }
            if let Some(mg) = match_galley {
                let fg = contrast_text_on_highlight(&p);
                let pill_w = (mg.size().x + 8.0).ceil();
                let pill_h = (mg.size().y + 2.0).ceil().min(stats_h);
                let pill_rect = Rect::from_min_size(
                    Pos2::new(
                        (cursor_x + 4.0).min(stats_rect.max.x - pill_w),
                        stats_rect.center().y - pill_h * 0.5,
                    ),
                    Vec2::new(pill_w, pill_h),
                );
                cui.painter_at(stats_rect)
                    .rect_filled(pill_rect, CornerRadius::same(2), p.match_highlight);
                cui.painter_at(pill_rect).galley(
                    Pos2::new(
                        pill_rect.center().x - mg.size().x * 0.5,
                        pill_rect.center().y - mg.size().y * 0.5,
                    ),
                    mg,
                    fg,
                );
            }

            // 3. Unified Teaser Text Slot (Subject + Comment share `MAX_TEASER_ROWS * teaser_row_h`)
            let clean_sub = thread.clean_sub();
            let sub_galley_and_h = (!clean_sub.is_empty()).then(|| {
                let mut sub_job = egui::text::LayoutJob::single_section(
                    clean_sub.to_owned(),
                    egui::TextFormat {
                        font_id: egui::FontId::proportional(s_title.max(9.0)),
                        line_height: Some(teaser_row_h),
                        color: p.accent,
                        ..Default::default()
                    },
                );
                sub_job.wrap.max_width = text_wrap_w;
                sub_job.wrap.max_rows = CATALOG_MAX_SUBJECT_ROWS;
                sub_job.wrap.overflow_character = Some('…');
                sub_job.halign = Align::Center;
                let mut galley = cui.fonts_mut(|f| f.layout_job(sub_job.clone()));
                if galley.size().x > text_wrap_w + 0.5 {
                    sub_job.wrap.break_anywhere = true;
                    galley = cui.fonts_mut(|f| f.layout_job(sub_job));
                }
                let rows = galley.rows.len().clamp(1, CATALOG_MAX_SUBJECT_ROWS);
                (galley, rows, (rows as f32) * teaser_row_h)
            });

            let sub_rows = sub_galley_and_h.as_ref().map_or(0, |(_, r, _)| *r);
            let sub_h = sub_galley_and_h.as_ref().map_or(0.0, |(_, _, h)| *h);
            let max_com_rows = CATALOG_MAX_TEASER_ROWS.saturating_sub(sub_rows);

            let clean_com = thread.clean_com();
            let enable_math_tags = repo.board_has_math_tags(is_private, eff_board);
            let com_galley_and_h = (!clean_com.is_empty() && max_com_rows > 0).then(|| {
                let (mut job, _) = build_comment_layout_job_with_math(
                    clean_com,
                    &[],
                    text_wrap_w,
                    s_com,
                    p.text_secondary,
                    &p,
                    enable_math_tags,
                );
                for sec in &mut job.sections {
                    sec.format.line_height = Some(teaser_row_h);
                }
                job.halign = Align::Center;
                job.wrap.max_rows = max_com_rows;
                job.wrap.overflow_character = Some('…');
                let mut galley = cui.fonts_mut(|f| f.layout_job(job.clone()));
                if galley.size().x > text_wrap_w + 0.5 {
                    job.wrap.break_anywhere = true;
                    galley = cui.fonts_mut(|f| f.layout_job(job));
                }
                let rows = galley.rows.len().clamp(1, max_com_rows);
                (galley, (rows as f32) * teaser_row_h)
            });
            let com_h = com_galley_and_h.as_ref().map_or(0.0, |(_, h)| *h);

            let allocated_text_h = match gallery_layout_mode {
                GalleryLayoutMode::Tight => (sub_h + com_h).min(max_text_h),
                GalleryLayoutMode::Fixed => max_text_h,
            };

            if allocated_text_h > 0.0 {
                let (text_rect, _) =
                    cui.allocate_exact_size(Vec2::new(inner_w, allocated_text_h), Sense::hover());
                let text_clip = cui.clip_rect().intersect(text_rect);
                if let Some((sub_galley, _, _)) = sub_galley_and_h {
                    cui.painter().with_clip_rect(text_clip).galley(
                        Pos2::new(text_rect.center().x, text_rect.min.y),
                        sub_galley,
                        p.accent,
                    );
                }
                if let Some((com_galley, _)) = com_galley_and_h {
                    let com_top = text_rect.min.y + sub_h;
                    let com_clip = text_clip.intersect(Rect::from_min_max(
                        Pos2::new(text_rect.min.x, com_top),
                        text_rect.max,
                    ));
                    cui.painter().with_clip_rect(com_clip).galley(
                        Pos2::new(text_rect.center().x, com_top),
                        com_galley,
                        p.text_secondary,
                    );
                }
            }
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
    let eff_board = thread.effective_board(board_code);
    let cid = egui_catalog_card_id(tab_id, thread.stream_item_key(board_code));
    ui.ctx().data_mut(|d| d.insert_temp(cid, card_rect));

    if ui.rect_contains_pointer(card_rect) && !was_card_pointer_consumed(ui.ctx()) {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let open_title = format!("/{eff_board}/ - {}", thread.display_title());
        if ui
            .ctx()
            .input(|i| i.pointer.button_clicked(PointerButton::Primary))
        {
            mark_card_pointer_consumed(ui.ctx());
            out_messages.push(Message::Catalog(CatalogMessage::OpenThread {
                board_code: eff_board.to_string(),
                thread_no: thread.no,
                title: open_title,
            }));
        } else if !was_middle_press_consumed(ui.ctx())
            && ui.ctx().input(|i| {
                i.pointer.button_clicked(PointerButton::Middle)
                    || i.pointer.button_pressed(PointerButton::Middle)
            })
        {
            mark_middle_press_consumed(ui.ctx());
            if ui
                .ctx()
                .input(|i| i.pointer.button_clicked(PointerButton::Middle))
            {
                out_messages.push(Message::Catalog(CatalogMessage::OpenThreadBackground {
                    board_code: eff_board.to_string(),
                    thread_no: thread.no,
                    title: open_title,
                }));
            }
        }
    }

    card_rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egui_catalog_card_border_prefers_focus_over_search_match() {
        let p = scry_egui::DARK_PALETTE;
        assert_eq!(egui_catalog_card_border(true, true, &p), (p.accent, 2.0));
        assert_eq!(egui_catalog_card_border(true, false, &p), (p.accent, 2.0));
        assert_eq!(
            egui_catalog_card_border(false, true, &p),
            (p.match_highlight, 2.0)
        );
        assert_eq!(
            egui_catalog_card_border(false, false, &p),
            (p.border_color, 1.0)
        );
    }
}
