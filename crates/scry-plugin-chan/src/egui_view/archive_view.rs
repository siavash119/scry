//! Virtualized `Archive` Explorer view (`egui_virtual_list::VirtualList` via
//! [`scry_egui::EguiVirtualStreamState`]) with board picker dropdown, `FullMediaArchive` filter,
//! collapsible OP comments, rescan/rebuild controls, and `MiddleClickAutoScroll`.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};

use scry_core::{
    CardMediaSpec, CardPadding, CardWidthMode, HeaderItemSpec, TabId, UniversalCardSpec,
};
use scry_egui::{
    CardSlotRects, EguiViewContext, PluginSnapshot, UniversalCard, compute_egui_card_width,
    compute_egui_stream_geometry_key, mark_card_pointer_consumed, mark_middle_press_consumed,
    universal_card_colored_pill,
};
use scry_runtime::MediaStore;
use egui::{
    Area, CornerRadius, Frame, Id, Margin, Order, PointerButton, Pos2, RichText, Stroke, Ui,
};

use crate::core::geometry::{archive_card_cache_key_for_site, fast_archive_card_height_estimate};
use crate::core::{ArchiveMessage, ChanCore, Message, StreamViewport, TabSession};
use crate::egui_view::media::{EguiPostMediaConfig, configure_egui_post_media, show_egui_post_media};
use crate::egui_view::post_card::{push_comment_interaction_message, render_status_pill};
use crate::egui_view::rich_comment::render_selectable_rich_comment;
use crate::egui_view::state::ChanEguiTabCache;
use crate::egui_view::{
    egui_archive_card_id, egui_post_comment_id, ui_chan_toolbar, ui_toolbar_button,
    ui_toolbar_filter_input, ui_toolbar_pill, ui_toolbar_toggle_button,
};
use crate::model::api::clean_html_comment;
use crate::model::db::{ArchivedThreadRecord, format_unix_timestamp};
use crate::model::session::is_archive_record_visible_with_options;
use crate::model::tab::{ChanRoute, TabKind};

#[allow(clippy::too_many_arguments)]
pub fn ui_archive_view(
    ui: &mut Ui,
    tab_cache: &mut ChanEguiTabCache,
    core: &ChanCore,
    tab_id: TabId,
    route: &ChanRoute,
    site_filter: Option<&str>,
    board_filter: Option<&str>,
    snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
    ctx: &EguiViewContext<'_>,
    out_messages: &mut Vec<Message>,
) {
    let p = ctx.palette;
    let session = snap.tab(tab_id).unwrap_or(&core.default_state);
    let is_private = ctx.is_private || core.is_tab_private(snap.tabs, snap.topology(), tab_id);
    let tab_kind = TabKind::View(route.clone());
    let font_scale = scry_core::post_font_scale(ctx.post_font_size);
    let width_mode = core.settings.post_card_width_mode;
    let max_card_width = core.settings.effective_post_card_max_width();
    let op_max_h_setting = core.settings.effective_op_comment_max_height();

    tab_cache.sync_session_frame_checks(session, &tab_kind, &core.compiled_filters);

    let threads = session.archive_threads();
    let all_sites = session.archive_sites();
    let all_boards = session.archive_boards();
    let full_media_only = session.archive_full_media_only();
    let is_site_picker_open = session.archive_site_picker_open();
    let site_picker_focused_idx = session.archive_site_picker_idx();
    let is_board_picker_open = session.archive_board_picker_open();
    let board_picker_focused_idx = session.archive_board_picker_idx();
    let is_scanning = session.is_scanning();
    let scan_status_message = session.scan_status_message();

    let clean_site_filter = site_filter.map(str::trim).filter(|s| !s.is_empty());
    let base_title = match board_filter {
        Some(b) => format!("/{}/ - Local Archive", b.trim_matches('/')),
        None => "💾 Local Archive".to_string(),
    };
    let title_text = match clean_site_filter {
        Some(s) => format!("[{s}] {base_title}"),
        None => base_title,
    };
    let selected_site_display = match clean_site_filter {
        Some(s) => s.to_string(),
        None => "All Sites".to_string(),
    };
    let selected_board_display = match board_filter {
        Some(b) => b.trim_start_matches('/').to_string(),
        None => "All Boards".to_string(),
    };

    let visible_count = threads.map_or(0, |records| {
        records
            .iter()
            .filter(|r| {
                is_archive_record_visible_with_options(r, session.search_filter(), full_media_only)
            })
            .count()
    });

    let mut site_picker_btn_rect: Option<egui::Rect> = None;
    let mut picker_btn_rect: Option<egui::Rect> = None;

    // 1. Top Toolbar
    ui_chan_toolbar(
        ui,
        &p,
        out_messages,
        |left_ui, out_messages| {
            left_ui.label(
                RichText::new(&title_text)
                    .size(14.0)
                    .strong()
                    .color(p.text_primary),
            );
            ui_toolbar_pill(left_ui, &format!("{visible_count} Threads"), &p);

            let site_picker_lbl = format!(
                "{selected_site_display} {}",
                if is_site_picker_open { "▲" } else { "▼" }
            );
            let s_resp =
                ui_toolbar_toggle_button(left_ui, &site_picker_lbl, is_site_picker_open, &p);
            site_picker_btn_rect = Some(s_resp.rect);
            if s_resp.clicked() {
                out_messages.push(Message::Archive(ArchiveMessage::ToggleSitePicker));
            }

            let picker_lbl = format!(
                "{selected_board_display} {}",
                if is_board_picker_open { "▲" } else { "▼" }
            );
            let p_resp = ui_toolbar_toggle_button(left_ui, &picker_lbl, is_board_picker_open, &p);
            picker_btn_rect = Some(p_resp.rect);
            if p_resp.clicked() {
                out_messages.push(Message::Archive(ArchiveMessage::ToggleBoardPicker));
            }

            let fm_lbl = if full_media_only {
                "✓ 💾 Full Media"
            } else {
                "💾 Full Media"
            };
            if ui_toolbar_toggle_button(left_ui, fm_lbl, full_media_only, &p).clicked() {
                out_messages.push(Message::Archive(ArchiveMessage::ToggleFullMediaOnly));
            }

            if let Some(status) = scan_status_message {
                ui_toolbar_pill(left_ui, status, &p);
            }
        },
        |right_ui, out_messages| {
            // Right-aligned controls in left-to-right visual order
            if let Some(next_filter) =
                ui_toolbar_filter_input(right_ui, tab_id, session.search_filter(), &p)
            {
                out_messages.push(Message::Archive(ArchiveMessage::FilterChanged(next_filter)));
            }
            let rescan_lbl = if is_scanning {
                "⏳ Scanning..."
            } else {
                "🔄 Rescan Archive"
            };
            if ui_toolbar_toggle_button(right_ui, rescan_lbl, is_scanning, &p).clicked() {
                out_messages.push(Message::Archive(ArchiveMessage::RescanArchive));
            }
            if ui_toolbar_button(right_ui, "↺ Rebuild DB", &p).clicked() {
                out_messages.push(Message::Archive(ArchiveMessage::RebuildDatabase));
            }
        },
    );

    let highlight_matches: BTreeSet<usize> = if session.in_page_search_highlight()
        && !session.in_page_search_query().trim().is_empty()
    {
        session
            .matching_visible_post_indices(board_filter.unwrap_or(""), &core.compiled_filters)
            .into_iter()
            .collect()
    } else {
        BTreeSet::new()
    };

    let vp_rect_avail = ui.available_rect_before_wrap();
    let vp_w = vp_rect_avail.width().max(240.0);
    let vp_h = vp_rect_avail.height().max(200.0);

    // 2. Main Archive Body (Loading / Empty / VirtualList)
    match threads {
        None => {
            ui.vertical_centered(|ui| {
                ui.add_space(32.0);
                ui.label(
                    RichText::new("Loading local archive database...")
                        .size(14.0)
                        .color(p.text_muted),
                );
            });
        }
        Some(records) => {
            let filtered: Vec<(usize, &ArchivedThreadRecord)> = records
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    is_archive_record_visible_with_options(
                        r,
                        session.search_filter(),
                        full_media_only,
                    )
                })
                .collect();

            if filtered.is_empty() {
                let empty_msg = if records.is_empty() {
                    "No archived threads found in local database. Click 'Rescan Archive' to scan local folders."
                } else if full_media_only {
                    "No archived threads match the full media filter."
                } else {
                    "No archived threads match the active search filter."
                };
                ui.vertical_centered(|ui| {
                    ui.add_space(36.0);
                    ui.label(RichText::new(empty_msg).size(14.0).color(p.text_muted));
                    ui.add_space(10.0);
                    if ui_toolbar_button(ui, "🔄 Rescan Archive Now", &p).clicked() {
                        out_messages.push(Message::Archive(ArchiveMessage::RescanArchive));
                    }
                });
            } else {
                let mut width_hasher = std::collections::hash_map::DefaultHasher::new();
                "archive_egui_view".hash(&mut width_hasher);
                (op_max_h_setting.max(0.0).round() as u32).hash(&mut width_hasher);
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
                clean_site_filter.hash(&mut filter_hasher);
                board_filter.hash(&mut filter_hasher);
                full_media_only.hash(&mut filter_hasher);
                session.search_filter().hash(&mut filter_hasher);
                let geom_key = filter_hasher.finish();
                tab_cache
                    .archive_stream
                    .ensure_geometry_keys(width_geom_key, geom_key);

                let mut est_cfg_hasher = std::collections::hash_map::DefaultHasher::new();
                width_geom_key.hash(&mut est_cfg_hasher);
                session
                    .stream()
                    .expansion_state_hash()
                    .hash(&mut est_cfg_hasher);
                let est_cfg_key = est_cfg_hasher.finish();

                let mut est_state_hasher = std::collections::hash_map::DefaultHasher::new();
                geom_key.hash(&mut est_state_hasher);
                est_cfg_key.hash(&mut est_state_hasher);
                records.len().hash(&mut est_state_hasher);
                let est_state_key = est_state_hasher.finish();

                let record_item_key = |r: &ArchivedThreadRecord| -> u64 {
                    archive_card_cache_key_for_site(r.effective_site(), &r.board, r.thread_no)
                };

                let focused_archive_key = filtered
                    .iter()
                    .find(|&&(orig_i, _)| orig_i == session.focused_idx())
                    .map(|&(_, r)| record_item_key(r));
                tab_cache
                    .archive_stream
                    .set_focused_item_key(focused_archive_key);

                let ChanEguiTabCache {
                    archive_stream,
                    rich_comments,
                    ..
                } = tab_cache;
                archive_stream.set_scroll_prefs(ctx.scroll);

                let actual_vp = archive_stream.show_virtual_cards_estimated(
                    ui,
                    ("chan_egui_archive_stream", tab_id, clean_site_filter, board_filter),
                    est_cfg_key,
                    est_state_key,
                    filtered.len(),
                    |vis_i| record_item_key(filtered[vis_i].1),
                    |vis_i, _| fast_archive_card_height_estimate(filtered[vis_i].1, font_scale),
                    12.0,
                    12.0,
                    12.0,
                    &p,
                    |row_ui, vis_i| {
                        let (orig_idx, record) = filtered[vis_i];
                        let is_matched = highlight_matches.contains(&orig_idx);
                        let resp = render_archive_record_card(
                            row_ui,
                            tab_id,
                            vis_i,
                            orig_idx,
                            record,
                            is_matched,
                            vp_h,
                            core,
                            session,
                            is_private,
                            snap.media,
                            rich_comments,
                            ctx,
                            out_messages,
                        );
                        (
                            record_item_key(record),
                            CardSlotRects {
                                card_rect: resp.card_rect,
                                body_rect: resp.body_rect,
                                media_rect: resp.media_rect,
                            },
                        )
                    },
                );

                let actual_scroll_y = tab_cache.archive_stream.stream.scroll_y;
                let actual_content_h = tab_cache.archive_stream.stream.content_height;
                if !tab_cache.archive_stream.is_stabilizing_scroll()
                    && (!session.stream().is_within_scroll_deadband(
                        actual_scroll_y,
                        actual_vp.width(),
                        actual_vp.height(),
                        actual_content_h,
                    ) || session.stream().pending_scroll_realign.is_some())
                {
                    let suppress_focus_clamp =
                        tab_cache.archive_stream.take_core_clamp_suppression();
                    let cur_focused_vis = filtered
                        .iter()
                        .position(|&(orig_i, _)| orig_i == session.focused_idx());
                    let clamped_focused_idx = if suppress_focus_clamp {
                        None
                    } else {
                        tab_cache
                            .archive_stream
                            .resolve_clamped_focus_from_slots(
                                cur_focused_vis,
                                None,
                                actual_vp,
                                filtered.len(),
                                |vis_i| record_item_key(filtered[vis_i].1),
                            )
                            .and_then(|vis_i| filtered.get(vis_i).map(|&(orig_i, _)| orig_i))
                    };
                    out_messages.push(Message::Archive(ArchiveMessage::Scrolled(StreamViewport {
                        scroll_y: actual_scroll_y,
                        viewport_y: actual_vp.min.y,
                        viewport_width: actual_vp.width(),
                        viewport_height: actual_vp.height(),
                        grid_inner_width: None,
                        content_height: actual_content_h,
                        suppress_focus_clamp,
                        clamped_focused_idx,
                    })));
                }
            }
        }
    }

    // 3. Floating Site & Board Picker Dropdowns
    if is_site_picker_open {
        let anchor_pos = site_picker_btn_rect.map_or_else(
            || Pos2::new(vp_rect_avail.min.x + 120.0, vp_rect_avail.min.y + 4.0),
            |r| Pos2::new(r.min.x, r.max.y + 4.0),
        );
        let mut site_options = Vec::with_capacity(all_sites.len() + 1);
        site_options.push("All Sites".to_string());
        for s in all_sites {
            site_options.push(s.clone());
        }

        let area_resp = Area::new(Id::unique(("chan_egui_archive_site_picker", tab_id)))
            .order(Order::Foreground)
            .fixed_pos(anchor_pos)
            .show(ui.ctx(), |ui| {
                Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0, p.accent))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.set_min_width(160.0);
                        ui.set_max_width(200.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (idx, opt) in site_options.iter().enumerate() {
                            let is_focused = idx == site_picker_focused_idx;
                            let is_selected = opt == &selected_site_display;
                            let prefix = if is_selected { "✓ " } else { "  " };
                            let fg = if is_focused {
                                p.accent
                            } else if is_selected {
                                p.text_primary
                            } else {
                                p.text_secondary
                            };
                            let bg = if is_focused { p.bg_card_alt } else { p.bg_card };
                            let stroke = if is_focused {
                                Stroke::new(1.0, p.accent)
                            } else {
                                Stroke::NONE
                            };
                            let btn = egui::Button::new(
                                RichText::new(format!("{prefix}{opt}")).size(12.0).color(fg),
                            )
                            .fill(bg)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::same(3));
                            if ui.add_sized([176.0, 24.0], btn).clicked() {
                                out_messages.push(Message::Archive(ArchiveMessage::SiteSelected(
                                    opt.clone(),
                                )));
                            }
                        }
                    });
            });

        let clicked_outside = ui.ctx().input(|i| {
            i.pointer.button_clicked(PointerButton::Primary)
                && i.pointer.interact_pos().is_some_and(|pt| {
                    !area_resp.response.rect.contains(pt)
                        && !site_picker_btn_rect.is_some_and(|br| br.contains(pt))
                })
        });
        if clicked_outside {
            out_messages.push(Message::Archive(ArchiveMessage::CloseSitePicker));
        }
    }

    if is_board_picker_open {
        let anchor_pos = picker_btn_rect.map_or_else(
            || Pos2::new(vp_rect_avail.min.x + 120.0, vp_rect_avail.min.y + 4.0),
            |r| Pos2::new(r.min.x, r.max.y + 4.0),
        );
        let mut board_options = Vec::with_capacity(all_boards.len() + 1);
        board_options.push("All Boards".to_string());
        for b in all_boards {
            board_options.push(b.trim_start_matches('/').to_string());
        }

        let area_resp = Area::new(Id::unique(("chan_egui_archive_board_picker", tab_id)))
            .order(Order::Foreground)
            .fixed_pos(anchor_pos)
            .show(ui.ctx(), |ui| {
                Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0, p.accent))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.set_min_width(160.0);
                        ui.set_max_width(180.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (idx, opt) in board_options.iter().enumerate() {
                            let is_focused = idx == board_picker_focused_idx;
                            let is_selected = opt == &selected_board_display;
                            let prefix = if is_selected { "✓ " } else { "  " };
                            let fg = if is_focused {
                                p.accent
                            } else if is_selected {
                                p.text_primary
                            } else {
                                p.text_secondary
                            };
                            let bg = if is_focused { p.bg_card_alt } else { p.bg_card };
                            let stroke = if is_focused {
                                Stroke::new(1.0, p.accent)
                            } else {
                                Stroke::NONE
                            };
                            let btn = egui::Button::new(
                                RichText::new(format!("{prefix}{opt}")).size(12.0).color(fg),
                            )
                            .fill(bg)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::same(3));
                            if ui.add_sized([156.0, 24.0], btn).clicked() {
                                out_messages.push(Message::Archive(ArchiveMessage::BoardSelected(
                                    opt.clone(),
                                )));
                            }
                        }
                    });
            });

        let clicked_outside = ui.ctx().input(|i| {
            i.pointer.button_clicked(PointerButton::Primary)
                && i.pointer.interact_pos().is_some_and(|pt| {
                    !area_resp.response.rect.contains(pt)
                        && !picker_btn_rect.is_some_and(|br| br.contains(pt))
                })
        });
        if clicked_outside {
            out_messages.push(Message::Archive(ArchiveMessage::CloseBoardPicker));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_archive_record_card(
    ui: &mut Ui,
    tab_id: TabId,
    vis_idx: usize,
    orig_idx: usize,
    record: &ArchivedThreadRecord,
    is_matched: bool,
    vp_h: f32,
    core: &ChanCore,
    session: &TabSession,
    is_private: bool,
    media_store: &MediaStore,
    comment_cache: &crate::egui_view::state::RichCommentCache,
    ctx: &EguiViewContext<'_>,
    out_messages: &mut Vec<Message>,
) -> scry_egui::UniversalCardResponse {
    let p = ctx.palette;
    let scale = scry_core::post_font_scale(ctx.post_font_size);
    let s_body = (13.0 * scale).round();
    let s_meta = (11.0 * scale).round();
    let width_mode = core.settings.post_card_width_mode;
    let max_card_width = core.settings.effective_post_card_max_width();
    let op_max_h = core.settings.effective_op_comment_max_height();

    let is_focused = orig_idx == session.focused_idx();
    let thread_no = record.thread_no;
    let record_site = record.effective_site().to_string();
    let default_site = core.settings.site_registry.default_site.as_str();
    let board_code = record.board.clone();
    let board_pill_label = if record_site != default_site {
        format!("{record_site}:/{board_code}/")
    } else {
        format!("/{board_code}/")
    };
    let op_path = vec![thread_no];
    let expansion_mode = session.stream().root_media_expansion_mode(thread_no);
    let is_comment_expanded = session.stream().is_root_body_expanded(thread_no);

    let raw_title = record
        .subject
        .as_deref()
        .or(record.comment.as_deref())
        .unwrap_or("Thread");
    let clean_title = raw_title
        .replace("\r\n", " ")
        .replace(['\n', '\r'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let open_title = format!("/{board_code}/ - {clean_title}");

    let avail_stream_w = ui.available_width().max(240.0);
    let max_outer_w = match width_mode {
        CardWidthMode::Expand => avail_stream_w,
        CardWidthMode::Fixed | CardWidthMode::Tight => {
            if max_card_width > 0.0 {
                avail_stream_w.min(max_card_width.max(200.0))
            } else {
                avail_stream_w
            }
        }
    };
    let max_exp_h = (vp_h - 140.0).max(200.0);

    let op_post = record.to_op_post();
    let configured_media = configure_egui_post_media(EguiPostMediaConfig {
        tab_id: Some(tab_id),
        repo: &core.repo,
        is_private,
        board_code: &record.board,
        thread_no,
        post: &op_post,
        current_path: &op_path,
        expansion_mode,
        max_thumbnail_box: 150.0,
        max_inner_width: (max_outer_w - 28.0).max(160.0),
        max_expanded_height: max_exp_h,
        col_gap: 12.0,
        font_scale: scale,
        extra_min_text_width: 360.0,
        image_scaling_mode: ctx.image_scaling_mode,
        for_screenshot: false,
    });
    let media_spec = configured_media
        .as_ref()
        .map_or(CardMediaSpec::None, |m| m.resolve_spec(media_store));
    let should_push_down = configured_media
        .as_ref()
        .is_some_and(|m| m.should_push_down(media_store));

    let padding = CardPadding {
        top: 10.0,
        right: 12.0,
        bottom: 10.0,
        left: 12.0,
    };
    let body_cap = if op_max_h > 0.0 && op_max_h.is_finite() {
        Some((op_max_h * scale).round())
    } else {
        None
    };

    let explicit_outer_w = match width_mode {
        CardWidthMode::Expand => Some(avail_stream_w),
        CardWidthMode::Fixed => Some(max_outer_w),
        CardWidthMode::Tight => {
            let mut header_items = vec![
                HeaderItemSpec {
                    label: Cow::Borrowed(&board_pill_label),
                    font_size: s_meta,
                    horizontal_padding: 14.0,
                },
                HeaderItemSpec {
                    label: Cow::Owned(format!("#{thread_no}")),
                    font_size: s_body,
                    horizontal_padding: 0.0,
                },
                HeaderItemSpec {
                    label: Cow::Owned(
                        record
                            .author
                            .as_deref()
                            .filter(|a| !a.is_empty())
                            .map(clean_html_comment)
                            .unwrap_or_else(|| "Anonymous".to_string()),
                    ),
                    font_size: s_body,
                    horizontal_padding: 0.0,
                },
            ];
            if let Some(trip) = record.tripcode.as_deref().filter(|t| !t.is_empty()) {
                header_items.push(HeaderItemSpec {
                    label: Cow::Borrowed(trip),
                    font_size: s_body,
                    horizontal_padding: 0.0,
                });
            }
            header_items.push(HeaderItemSpec {
                label: Cow::Owned(format_unix_timestamp(record.op_time)),
                font_size: s_meta,
                horizontal_padding: 0.0,
            });
            if record.is_sticky {
                header_items.push(HeaderItemSpec {
                    label: Cow::Borrowed("📌 Sticky"),
                    font_size: 11.0,
                    horizontal_padding: 12.0,
                });
            }
            if record.is_closed {
                header_items.push(HeaderItemSpec {
                    label: Cow::Borrowed("🔒 Closed"),
                    font_size: 11.0,
                    horizontal_padding: 12.0,
                });
            }
            if record.is_dead {
                header_items.push(HeaderItemSpec {
                    label: Cow::Borrowed("💀 Dead"),
                    font_size: 11.0,
                    horizontal_padding: 12.0,
                });
            }
            if record.is_fully_archived {
                header_items.push(HeaderItemSpec {
                    label: Cow::Borrowed("💾 Full Media"),
                    font_size: 11.0,
                    horizontal_padding: 12.0,
                });
            }
            let right_items = vec![
                HeaderItemSpec {
                    label: Cow::Borrowed("Open Thread →"),
                    font_size: 12.0,
                    horizontal_padding: 20.0,
                },
                HeaderItemSpec {
                    label: Cow::Borrowed("🗑 Delete"),
                    font_size: 12.0,
                    horizontal_padding: 20.0,
                },
            ];
            let clean_sub = record
                .subject
                .as_deref()
                .map(clean_html_comment)
                .filter(|s| !s.is_empty());
            let clean_com = record
                .comment
                .as_deref()
                .map(clean_html_comment)
                .filter(|c| !c.is_empty());
            let spec = UniversalCardSpec {
                font_scale: scale,
                is_compact: false,
                padding,
                header_items,
                right_header_items: right_items,
                is_matched,
                sub_header_texts: Vec::new(),
                extra_header_height: 0.0,
                media_items: UniversalCardSpec::media_items_from_single(media_spec),
                heading_text: clean_sub.map(Cow::Owned),
                wrapped_pills: None,
                body_text: clean_com.map(Cow::Owned),
                body_max_collapsed_height: body_cap,
                is_body_expanded: is_comment_expanded,
                footer_min_width: 420.0,
                footer_height: (s_meta * 1.3).max(16.0),
                extra_children_height: 0.0,
                min_inner_width: 420.0,
            };
            Some(
                compute_egui_card_width(ui.ctx(), &spec, avail_stream_w, max_card_width)
                    .min(avail_stream_w),
            )
        }
    };

    let msg_cell: RefCell<Vec<Message>> = RefCell::new(Vec::new());
    let resp = {
        let msg_ref = &msg_cell;
        let board_pill_hdr = board_pill_label;
        let site_right = record_site.clone();
        let board_right = board_code.clone();
        let open_title_right = open_title.clone();
        let card_key = archive_card_cache_key_for_site(&record_site, &board_code, thread_no);
        let dom_id_key = if record_site.is_empty() || record_site == "4chan" {
            thread_no
        } else {
            card_key
        };

        let mut card = UniversalCard::new(vis_idx, &p)
            .id(egui_archive_card_id(tab_id, dom_id_key))
            .padding(padding)
            .outer_width(explicit_outer_w)
            .font_scale(scale)
            .focused(is_focused)
            .matched(is_matched)
            .sense_click(true)
            .sense_middle_click(true);

        card = card.header_left(move |ui| {
            let _ = universal_card_colored_pill(
                ui,
                &board_pill_hdr,
                s_meta,
                egui::vec2(5.0, 1.0),
                4,
                p.bg_input,
                Stroke::new(1.0, p.border_color),
                p.accent,
            );
            ui.label(
                RichText::new(format!("#{thread_no}"))
                    .size(s_body)
                    .color(if is_focused {
                        p.accent
                    } else {
                        p.text_primary
                    }),
            );
            let author_clean = record
                .author
                .as_deref()
                .filter(|a| !a.is_empty())
                .map(clean_html_comment)
                .unwrap_or_else(|| "Anonymous".to_string());
            ui.label(
                RichText::new(author_clean)
                    .size(s_body)
                    .color(p.text_secondary),
            );
            if let Some(trip) = record.tripcode.as_deref().filter(|t| !t.is_empty()) {
                ui.label(RichText::new(trip).size(s_body).color(p.accent_green));
            }
            ui.label(
                RichText::new(format_unix_timestamp(record.op_time))
                    .size(s_meta)
                    .color(p.text_muted),
            );
            if record.is_sticky {
                render_status_pill(
                    ui,
                    "📌 Sticky",
                    p.accent_green,
                    scry_egui::contrast_text_on_color(&p, p.accent_green),
                );
            }
            if record.is_closed {
                render_status_pill(ui, "🔒 Closed", p.bg_input, p.text_secondary);
            }
            if record.is_dead {
                render_status_pill(
                    ui,
                    "💀 Dead",
                    p.danger,
                    scry_egui::contrast_text_on_color(&p, p.danger),
                );
            }
            if record.is_fully_archived {
                render_status_pill(ui, "💾 Full Media", p.bg_input, p.accent_green);
            }
        });

        card = card.header_right(move |ui| {
            ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
            let del_btn = egui::Button::new(RichText::new("🗑 Delete").size(12.0).color(p.danger))
                .small()
                .fill(p.bg_input)
                .stroke(Stroke::new(1.0, p.danger))
                .corner_radius(CornerRadius::same(4));
            if ui.add(del_btn).clicked() {
                mark_card_pointer_consumed(ui.ctx());
                if let Ok(mut g) = msg_ref.try_borrow_mut() {
                    g.push(Message::Archive(ArchiveMessage::DeleteThreadForSite {
                        site: site_right.clone(),
                        board_code: board_right.clone(),
                        thread_no,
                    }));
                }
            }

            let open_btn = egui::Button::new(
                RichText::new("Open Thread →")
                    .size(12.0)
                    .color(p.text_primary),
            )
            .small()
            .fill(p.bg_input)
            .stroke(Stroke::new(1.0, p.border_color))
            .corner_radius(CornerRadius::same(4));
            let o_resp = ui.add(open_btn);
            if o_resp.clicked() {
                mark_card_pointer_consumed(ui.ctx());
                if let Ok(mut g) = msg_ref.try_borrow_mut() {
                    g.push(Message::Archive(ArchiveMessage::OpenThreadOnSite {
                        site: site_right.clone(),
                        board_code: board_right.clone(),
                        thread_no,
                        title: open_title_right.clone(),
                    }));
                }
            } else if o_resp.middle_clicked() {
                mark_middle_press_consumed(ui.ctx());
                if let Ok(mut g) = msg_ref.try_borrow_mut() {
                    g.push(Message::Archive(ArchiveMessage::OpenThreadBackgroundOnSite {
                        site: site_right,
                        board_code: board_right,
                        thread_no,
                        title: open_title_right,
                    }));
                }
            }
        });

        if let Some(cm) = configured_media {
            card = card.media(should_push_down, move |ui| {
                let m_resp = show_egui_post_media(ui, cm, media_store, &p);
                if let Ok(mut g) = msg_ref.try_borrow_mut() {
                    if m_resp.toggle_zoom_clicked {
                        g.push(Message::Archive(ArchiveMessage::ToggleZoomMedia(thread_no)));
                    } else if m_resp.toggle_expand_clicked {
                        g.push(Message::Archive(ArchiveMessage::ToggleExpandMedia(
                            thread_no,
                        )));
                    }
                }
            });
        }

        if let Some(sub) = record
            .subject
            .as_deref()
            .map(clean_html_comment)
            .filter(|s| !s.is_empty())
        {
            card = card.heading(sub, None);
        }

        if let Some(raw_com) = record.comment.as_deref().filter(|c| !c.is_empty()) {
            let com_id = egui_post_comment_id(tab_id, &op_path);
            let path_for_com = op_path;
            let cap_px = body_cap.unwrap_or(f32::INFINITY);
            card = card.collapsible_body_with_labels(
                Id::unique(("chan_egui_archive_op_body", tab_id, thread_no)),
                cap_px,
                is_comment_expanded,
                ("▼ Show Full Post", "▲ Collapse Post"),
                move |ui| {
                    if let Some(act) = render_selectable_rich_comment(
                        ui,
                        Some(com_id),
                        Some(comment_cache),
                        raw_com,
                        false,
                        session.you_posts(),
                        session.dirty_all_epoch(),
                        session.active_highlight_matcher(),
                        &path_for_com,
                        13.0,
                        scale,
                        &p,
                        true,
                    ) && let Ok(mut g) = msg_ref.try_borrow_mut()
                    {
                        push_comment_interaction_message(act, &mut g);
                    }
                },
            );
        }

        let replies_str = format!("💬 {} replies", record.replies_count);
        let images_str = format!("🖼 {} images", record.images_count);
        let folder_str = format!("📁 {}", record.folder_path);
        let bumped_str = format!("Last bumped: {}", format_unix_timestamp(record.last_modified));
        card = card.footer(move |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.label(RichText::new(replies_str).size(s_meta).color(p.text_muted));
                ui.label(RichText::new(images_str).size(s_meta).color(p.text_muted));
                ui.label(RichText::new(folder_str).size(s_meta).color(p.text_muted));
                ui.label(RichText::new(bumped_str).size(s_meta).color(p.text_muted));
            });
        });

        card.show(ui)
    };

    out_messages.extend(msg_cell.into_inner());
    if resp.body_toggle_clicked {
        out_messages.push(Message::Archive(ArchiveMessage::ToggleExpandComment(
            thread_no,
        )));
    }
    if resp.clicked {
        out_messages.push(Message::Archive(ArchiveMessage::ThreadFocused(orig_idx)));
    }
    if resp.middle_clicked {
        out_messages.push(Message::Archive(ArchiveMessage::OpenThreadBackgroundOnSite {
            site: record_site,
            board_code,
            thread_no,
            title: open_title,
        }));
    }
    resp
}
