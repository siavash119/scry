//! Native `egui` view for the unified cross-plugin Archive Explorer (`scry://archive`).

use egui::{CornerRadius, Frame, Id, Margin, RichText, ScrollArea, Stroke, TextEdit, Ui};
use scry_core::MediaKey;
use scry_runtime::{
    AgentArchiveEntry, AgentSearchHit, ArchiveExplorerAction, ArchiveExplorerState,
    ArchiveExportFormat, ArchiveSortOrder, archive_entry_display_title,
};

use crate::theme::AppPalette;
use crate::virtual_stream::{CardSlotRects, EguiVirtualStreamState};

/// Renders the unified `scry://archive` Explorer surface and returns any interactive
/// [`ArchiveExplorerAction`] triggered during this frame.
pub fn show_archive_explorer(
    ui: &mut Ui,
    state: &ArchiveExplorerState,
    palette: &AppPalette,
) -> Option<ArchiveExplorerAction> {
    show_archive_explorer_with_focus(ui, state, palette, false)
}

pub fn show_archive_explorer_with_focus(
    ui: &mut Ui,
    state: &ArchiveExplorerState,
    palette: &AppPalette,
    focus_search: bool,
) -> Option<ArchiveExplorerAction> {
    let mut ephemeral = EguiVirtualStreamState::new();
    show_archive_explorer_with_stream(ui, state, &mut ephemeral, palette, focus_search)
}

/// Renders the unified `scry://archive` Explorer surface backed by a persistent
/// [`EguiVirtualStreamState`] for virtualization, `MiddleClickAutoScroll`, and
/// `FocusScrollAlignment`-aware keyboard scroll ops.
pub fn show_archive_explorer_with_stream(
    ui: &mut Ui,
    state: &ArchiveExplorerState,
    stream: &mut EguiVirtualStreamState<()>,
    palette: &AppPalette,
    focus_search: bool,
) -> Option<ArchiveExplorerAction> {
    let p = *palette;
    let mut action: Option<ArchiveExplorerAction> = None;
    let focused_idx = state.focused_idx();
    stream.stream.focused_idx = focused_idx;

    Frame::NONE.fill(p.bg_base).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

        // Row 1: Flush top toolbar (Title + count pill + plugin filters + right-aligned refresh/rescan).
        ui_header_bar(ui, state, &p, &mut action);

        Frame::NONE
            .inner_margin(Margin::symmetric(20, 14))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);

                // Row 2: Individual sort buttons + Search Bodies / Full Media Only toggles.
                ui_sort_and_options_bar(ui, state, &p, &mut action);

                // Site / Board-Container sub-filter bar (when facets are available).
                ui_facet_filter_bar(ui, state, &p, &mut action);

                // Search input row.
                let mut query_buf = state.query.clone();
                let hint_text = state.search_placeholder();
                let search_resp = ui.add(
                    TextEdit::singleline(&mut query_buf)
                        .id(Id::unique("scry_archive_explorer_search"))
                        .desired_width(f32::INFINITY)
                        .hint_text(hint_text)
                        .margin(Margin::symmetric(10, 7)),
                );
                if focus_search {
                    search_resp.request_focus();
                }
                if search_resp.changed() && action.is_none() {
                    action = Some(ArchiveExplorerAction::SetQuery(query_buf));
                }

                // Inline status banner.
                let sz = crate::theme::ui_chrome_font_sizes(ui);
                let (body_pt, ctrl_pt) = (sz.body, sz.control);
                if let Some(status) = state.status_message.as_deref()
                    && !status.is_empty()
                {
                    Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0, p.accent))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(status).size(ctrl_pt).color(p.text_primary));
                        });
                }

                // Two-step delete confirmation banner.
                if let Some(prompt) = state.delete_confirmation_prompt() {
                    Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.5, p.danger))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(prompt)
                                        .size(body_pt)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                if danger_button(ui, "Confirm Delete", &p).clicked()
                                    && action.is_none()
                                {
                                    action = Some(ArchiveExplorerAction::ConfirmDelete);
                                }
                                if secondary_button(ui, "Cancel", &p).clicked() && action.is_none()
                                {
                                    action = Some(ArchiveExplorerAction::CancelDelete);
                                }
                            });
                        });
                }

                // Virtualized scrollable body-hit list, entry list, or empty state.
                let body_active = state.is_body_search_active();
                if body_active {
                    if state.body_hits.is_empty() {
                        ui_empty_scroll_box(
                            ui,
                            "scry_archive_explorer_body_hits_scroll",
                            if state.is_loading {
                                "Searching archived post and article bodies..."
                            } else {
                                scry_runtime::ARCHIVE_EXPLORER_EMPTY_BODY_SEARCH
                            },
                            &p,
                        );
                    } else {
                        let items_state_key = state.stream_geometry_key();
                        let width_bucket = (ui.available_width() / 16.0).round() as u64;
                        let est_config_key = (width_bucket << 1) | 1;
                        crate::scroll_ops::with_solid_vertical_scrollbar(ui, |ui| {
                            stream.show_virtual_cards_estimated(
                                ui,
                                "scry_archive_explorer_body_hits_scroll",
                                est_config_key,
                                items_state_key,
                                state.body_hits.len(),
                                |idx| state.item_key_at(idx).unwrap_or(idx as u64 + 1),
                                |idx, _| state.estimated_card_height(idx),
                                0.0,
                                4.0,
                                8.0,
                                &p,
                                |ui, idx| {
                                    let key = state.item_key_at(idx).unwrap_or(idx as u64 + 1);
                                    let card_rect = ui
                                        .push_id(("archive_body_hit", key), |ui| {
                                            if let Some(hit) = state.body_hits.get(idx) {
                                                ui_body_hit_card(
                                                    ui,
                                                    hit,
                                                    idx == focused_idx,
                                                    &p,
                                                    &mut action,
                                                );
                                            }
                                        })
                                        .response
                                        .rect;
                                    (
                                        key,
                                        CardSlotRects {
                                            card_rect,
                                            body_rect: card_rect,
                                            media_rect: None,
                                        },
                                    )
                                },
                            );
                        });
                    }
                } else if state.entries.is_empty() {
                    let message = if state.has_active_filters() {
                        scry_runtime::ARCHIVE_EXPLORER_EMPTY_FILTERED
                    } else {
                        scry_runtime::ARCHIVE_EXPLORER_EMPTY_ALL
                    };
                    ui_empty_scroll_box(ui, "scry_archive_explorer_scroll", message, &p);
                } else {
                    let items_state_key = state.stream_geometry_key();
                    let width_bucket = (ui.available_width() / 16.0).round() as u64;
                    let est_config_key = width_bucket << 1;
                    crate::scroll_ops::with_solid_vertical_scrollbar(ui, |ui| {
                        stream.show_virtual_cards_estimated(
                            ui,
                            "scry_archive_explorer_scroll",
                            est_config_key,
                            items_state_key,
                            state.entries.len(),
                            |idx| state.item_key_at(idx).unwrap_or(idx as u64 + 1),
                            |idx, _| state.estimated_card_height(idx),
                            0.0,
                            4.0,
                            8.0,
                            &p,
                            |ui, idx| {
                                let key = state.item_key_at(idx).unwrap_or(idx as u64 + 1);
                                let card_rect = ui
                                    .push_id(("archive_entry", key), |ui| {
                                        if let Some(entry) = state.entries.get(idx) {
                                            ui_archive_entry_card(
                                                ui,
                                                entry,
                                                idx == focused_idx,
                                                &p,
                                                &mut action,
                                            );
                                        }
                                    })
                                    .response
                                    .rect;
                                (
                                    key,
                                    CardSlotRects {
                                        card_rect,
                                        body_rect: card_rect,
                                        media_rect: None,
                                    },
                                )
                            },
                        );
                    });
                }
            });
    });

    action
}

fn ui_header_bar(
    ui: &mut Ui,
    state: &ArchiveExplorerState,
    p: &AppPalette,
    action: &mut Option<ArchiveExplorerAction>,
) {
    let count_pill = state.count_pill_label();
    let _ = crate::toolbar::ui_responsive_toolbar(
        ui,
        "scry_archive_explorer_header",
        p,
        action,
        |left_ui, action| {
            let body_pt = crate::theme::ui_chrome_font_sizes(left_ui).body;
            left_ui.label(
                RichText::new("Archives")
                    .size(body_pt + 5.0)
                    .color(p.text_primary),
            );
            crate::toolbar::ui_toolbar_pill(left_ui, &count_pill, p);
            let wave = scry_core::RefreshWave::from_active(state.is_loading);
            if crate::toolbar::ui_toolbar_refresh_button(left_ui, wave, p).clicked()
                && action.is_none()
            {
                *action = Some(ArchiveExplorerAction::Refresh);
            }

            let all_active = state.plugin_filter.is_none();
            if toggle_pill_button(left_ui, "All", all_active, p).clicked() && action.is_none() {
                *action = Some(ArchiveExplorerAction::SetPluginFilter(None));
            }
            for plugin in &state.available_plugins {
                let active = state.plugin_filter.as_deref() == Some(plugin.id.as_str());
                if toggle_pill_button(left_ui, &plugin.display_name, active, p).clicked()
                    && action.is_none()
                {
                    *action = Some(ArchiveExplorerAction::SetPluginFilter(Some(
                        plugin.id.clone(),
                    )));
                }
            }
        },
        |right_ui, action| {
            if let Some(pid) = state.active_rescan_plugin() {
                if secondary_button(right_ui, "Rescan", p).clicked() && action.is_none() {
                    *action = Some(ArchiveExplorerAction::RescanPlugin {
                        plugin_id: pid.to_string(),
                        clean_rebuild: false,
                    });
                }
                if secondary_button(right_ui, "Rebuild DB", p).clicked() && action.is_none() {
                    *action = Some(ArchiveExplorerAction::RescanPlugin {
                        plugin_id: pid.to_string(),
                        clean_rebuild: true,
                    });
                }
            }
        },
    );
}

fn ui_sort_and_options_bar(
    ui: &mut Ui,
    state: &ArchiveExplorerState,
    p: &AppPalette,
    action: &mut Option<ArchiveExplorerAction>,
) {
    ui.horizontal_wrapped(|ui| {
        let small_pt = crate::theme::ui_chrome_font_sizes(ui).small;
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);

        ui.label(RichText::new("Sort:").size(small_pt).color(p.text_muted));
        for order in ArchiveSortOrder::ALL {
            let active = state.sort_order == order;
            if toggle_pill_button(ui, order.label(), active, p).clicked() && action.is_none() {
                *action = Some(ArchiveExplorerAction::SetSortOrder(order));
            }
        }

        ui.add_space(8.0);

        if toggle_pill_button(
            ui,
            scry_runtime::ARCHIVE_EXPLORER_SEARCH_BODIES_LABEL,
            state.search_bodies,
            p,
        )
        .clicked()
            && action.is_none()
        {
            *action = Some(ArchiveExplorerAction::ToggleSearchBodies);
        }

        if toggle_pill_button(ui, "Full Media Only", state.full_media_only, p).clicked()
            && action.is_none()
        {
            *action = Some(ArchiveExplorerAction::ToggleFullMediaOnly);
        }
    });
}

fn ui_facet_filter_bar(
    ui: &mut Ui,
    state: &ArchiveExplorerState,
    p: &AppPalette,
    action: &mut Option<ArchiveExplorerAction>,
) {
    let show_sites = state.show_site_facets();
    let show_containers = state.show_container_facets();
    if !show_sites && !show_containers {
        return;
    }

    ui.horizontal_wrapped(|ui| {
        let small_pt = crate::theme::ui_chrome_font_sizes(ui).small;
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);

        if show_sites {
            ui.label(RichText::new("Site:").size(small_pt).color(p.text_muted));
            let all_sites = state.site_filter.is_none();
            if toggle_pill_button(ui, "All Sites", all_sites, p).clicked() && action.is_none() {
                *action = Some(ArchiveExplorerAction::SetSiteFilter(None));
            }
            for site in &state.available_sites {
                let active = state
                    .site_filter
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(site));
                if toggle_pill_button(ui, site, active, p).clicked() && action.is_none() {
                    *action = Some(ArchiveExplorerAction::SetSiteFilter(Some(site.clone())));
                }
            }
            if show_containers {
                ui.add_space(6.0);
            }
        }

        if show_containers {
            ui.label(
                RichText::new(state.container_facet_label())
                    .size(small_pt)
                    .color(p.text_muted),
            );
            let all_containers = state.container_filter.is_none();
            if toggle_pill_button(ui, "All", all_containers, p).clicked() && action.is_none() {
                *action = Some(ArchiveExplorerAction::SetContainerFilter(None));
            }
            for container in &state.available_containers {
                let active = state
                    .container_filter
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(container));
                let display = state.format_container_pill_label(container);
                if toggle_pill_button(ui, &display, active, p).clicked() && action.is_none() {
                    *action = Some(ArchiveExplorerAction::SetContainerFilter(Some(
                        container.clone(),
                    )));
                }
            }
        }
    });
}

fn ui_empty_scroll_box(ui: &mut Ui, id_salt: &str, message: &str, p: &AppPalette) {
    ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(24, 28))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let title_pt = crate::theme::ui_chrome_font_sizes(ui).title;
                        ui.label(
                            RichText::new(message)
                                .size(title_pt)
                                .color(p.text_secondary),
                        );
                    });
                });
        });
}

fn ui_common_open_export_buttons(
    ui: &mut Ui,
    url: &str,
    title: &str,
    p: &AppPalette,
    action: &mut Option<ArchiveExplorerAction>,
) {
    if accent_button(ui, "Open", p).clicked() && action.is_none() {
        *action = Some(ArchiveExplorerAction::OpenEntry {
            url: url.to_string(),
            background: false,
        });
    }
    if secondary_button(ui, "Open in Background", p).clicked() && action.is_none() {
        *action = Some(ArchiveExplorerAction::OpenEntry {
            url: url.to_string(),
            background: true,
        });
    }
    if secondary_button(ui, scry_runtime::ARCHIVE_EXPLORER_EXPORT_MD_LABEL, p).clicked()
        && action.is_none()
    {
        *action = Some(ArchiveExplorerAction::ExportEntry {
            url: url.to_string(),
            title: title.to_string(),
            format: ArchiveExportFormat::Markdown,
        });
    }
    if secondary_button(ui, scry_runtime::ARCHIVE_EXPLORER_EXPORT_JSON_LABEL, p).clicked()
        && action.is_none()
    {
        *action = Some(ArchiveExplorerAction::ExportEntry {
            url: url.to_string(),
            title: title.to_string(),
            format: ArchiveExportFormat::Json,
        });
    }
}

fn ui_archive_entry_card(
    ui: &mut Ui,
    entry: &AgentArchiveEntry,
    is_focused: bool,
    p: &AppPalette,
    action: &mut Option<ArchiveExplorerAction>,
) {
    let stroke = if is_focused {
        Stroke::new(2.0, p.accent)
    } else {
        Stroke::new(1.0, p.border_color)
    };
    Frame::NONE
        .fill(p.bg_card)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                if let Some(thumb_path) = entry.thumbnail_path.as_deref() {
                    let uri = crate::media::media_key_to_uri(&MediaKey::disk(thumb_path));
                    Frame::NONE
                        .fill(p.bg_surface)
                        .stroke(Stroke::new(1.0, p.border_subtle))
                        .corner_radius(CornerRadius::same(4))
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(96.0, 72.0),
                                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                                |ui| {
                                    ui.add(
                                        egui::Image::new(uri)
                                            .fit_to_exact_size(egui::vec2(96.0, 72.0))
                                            .corner_radius(CornerRadius::same(4)),
                                    );
                                },
                            );
                        });
                    ui.add_space(6.0);
                }

                ui.vertical(|ui| {
                    let sz = crate::theme::ui_chrome_font_sizes(ui);
                    let (ctrl_pt, title_pt) = (sz.control, sz.title);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);

                    // Top badge row: plugin/site/container pill + optional Full Media badge.
                    ui.horizontal_wrapped(|ui| {
                        let scope_label = scry_runtime::format_archive_entry_scope(entry);
                        ui_pill(
                            ui,
                            &scope_label,
                            p.bg_input,
                            p.border_subtle,
                            p.text_secondary,
                        );

                        if entry.is_full_media_archived {
                            ui_pill(ui, "Full Media", p.bg_input, p.accent_green, p.accent_green);
                        }
                    });

                    // Entry title (canonical fallback: title -> url -> thread_id).
                    let title_text = archive_entry_display_title(entry);
                    ui.label(
                        RichText::new(title_text)
                            .size(title_pt)
                            .strong()
                            .color(p.text_primary),
                    );

                    // Author + reply count metadata.
                    let meta_text = scry_runtime::format_archive_entry_metadata(entry);
                    ui.label(RichText::new(meta_text).size(ctrl_pt).color(p.text_secondary));

                    // Action buttons row.
                    ui.horizontal_wrapped(|ui| {
                        ui_common_open_export_buttons(ui, &entry.url, title_text, p, action);
                        if let Some(folder_path) = &entry.folder_path
                            && secondary_button(ui, "Open Folder", p).clicked()
                            && action.is_none()
                        {
                            *action = Some(ArchiveExplorerAction::OpenFolder(folder_path.clone()));
                        }
                        if danger_button(ui, "Delete", p).clicked() && action.is_none() {
                            *action = Some(ArchiveExplorerAction::RequestDelete {
                                plugin_id: entry.plugin_id.clone(),
                                site: entry.site.clone(),
                                container: entry.container.clone(),
                                thread_id: entry.thread_id.clone(),
                                title: title_text.to_string(),
                            });
                        }
                    });
                });
            });
        });
}

fn ui_body_hit_card(
    ui: &mut Ui,
    hit: &AgentSearchHit,
    is_focused: bool,
    p: &AppPalette,
    action: &mut Option<ArchiveExplorerAction>,
) {
    let stroke = if is_focused {
        Stroke::new(2.0, p.accent)
    } else {
        Stroke::new(1.0, p.border_color)
    };
    Frame::NONE
        .fill(p.bg_card)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);

            // Top badge row: plugin/source pill + optional Full Media badge.
            ui.horizontal_wrapped(|ui| {
                let source_label = ArchiveExplorerState::body_hit_source_pill(hit);
                ui_pill(
                    ui,
                    &source_label,
                    p.bg_input,
                    p.border_subtle,
                    p.text_secondary,
                );

                if hit.is_full_media_archived {
                    ui_pill(ui, "Full Media", p.bg_input, p.accent_green, p.accent_green);
                }
            });

            // Hit title.
            let sz = crate::theme::ui_chrome_font_sizes(ui);
            let (body_pt, ctrl_pt, title_pt) = (sz.body, sz.control, sz.title);
            let title_text = ArchiveExplorerState::body_hit_display_title(hit);
            ui.label(
                RichText::new(title_text)
                    .size(title_pt)
                    .strong()
                    .color(p.text_primary),
            );

            // Optional author.
            if let Some(author) = hit
                .author
                .as_deref()
                .map(str::trim)
                .filter(|a| !a.is_empty())
            {
                ui.label(RichText::new(author).size(ctrl_pt).color(p.text_secondary));
            }

            // Matched snippet.
            let snippet = hit.snippet.trim();
            if !snippet.is_empty() {
                ui.label(RichText::new(snippet).size(body_pt).color(p.text_secondary));
            }

            // Action buttons row.
            ui.horizontal_wrapped(|ui| {
                ui_common_open_export_buttons(ui, &hit.url, title_text, p, action);
            });
        });
}

fn ui_pill(
    ui: &mut Ui,
    label: &str,
    fill: egui::Color32,
    border: egui::Color32,
    fg: egui::Color32,
) {
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            let small_pt = crate::theme::ui_chrome_font_sizes(ui).small;
            ui.label(RichText::new(label).size(small_pt).color(fg));
        });
}

fn toggle_pill_button(ui: &mut Ui, label: &str, active: bool, p: &AppPalette) -> egui::Response {
    crate::toolbar::ui_toolbar_toggle_button(ui, label, active, p)
}

fn accent_button(ui: &mut Ui, label: &str, p: &AppPalette) -> egui::Response {
    let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
    crate::toolbar::ui_primary_button(ui, label, ctrl_pt, 4, p)
}

fn secondary_button(ui: &mut Ui, label: &str, p: &AppPalette) -> egui::Response {
    crate::toolbar::ui_toolbar_button(ui, label, p)
}

fn danger_button(ui: &mut Ui, label: &str, p: &AppPalette) -> egui::Response {
    crate::settings_view::ui_settings_danger_button(ui, label, p)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use scry_runtime::{AgentArchiveEntry, ArchiveExplorerState, PendingArchiveDelete};

    use super::*;
    use crate::theme::DARK_PALETTE;

    fn sample_entry() -> AgentArchiveEntry {
        AgentArchiveEntry {
            plugin_id: "chan".to_string(),
            site: "4chan".to_string(),
            container: "g".to_string(),
            thread_id: "12345".to_string(),
            url: "https://boards.4chan.org/g/thread/12345".to_string(),
            title: "Rust desktop GUI thread".to_string(),
            author: Some("Anonymous".to_string()),
            timestamp_unix: 1_700_000_000,
            replies_count: 42,
            is_full_media_archived: true,
            folder_path: Some(PathBuf::from("/tmp/archive/g/12345")),
            thumbnail_path: None,
        }
    }

    #[test]
    fn test_archive_explorer_renders_empty_and_populated_states_cleanly() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 768.0));

        // Empty state
        let empty = ArchiveExplorerState::default();
        let mut emitted = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    emitted = show_archive_explorer(ui, &empty, &DARK_PALETTE);
                });
            },
        );
        out.textures_delta.clear();
        assert_eq!(emitted, None);

        // Populated state with status + pending delete + rescan plugin
        let state = ArchiveExplorerState {
            plugin_filter: Some("chan".to_string()),
            query: "rust".to_string(),
            full_media_only: true,
            entries: vec![sample_entry()],
            available_plugins: vec![
                scry_runtime::ArchivePluginEntry {
                    id: "chan".to_string(),
                    display_name: "Chan".to_string(),
                    can_rescan: true,
                },
                scry_runtime::ArchivePluginEntry {
                    id: "x".to_string(),
                    display_name: "X".to_string(),
                    can_rescan: false,
                },
            ],
            pending_delete: Some(PendingArchiveDelete {
                plugin_id: "chan".to_string(),
                site: "4chan".to_string(),
                container: "g".to_string(),
                thread_id: "12345".to_string(),
                title: "Rust desktop GUI thread".to_string(),
            }),
            status_message: Some("Rescanned 1 thread".to_string()),
            loaded_once: true,
            ..Default::default()
        };
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    emitted = show_archive_explorer(ui, &state, &DARK_PALETTE);
                });
            },
        );
        out.textures_delta.clear();
        assert_eq!(emitted, None);

        // Body-search active: empty & populated states.
        let body_empty = ArchiveExplorerState {
            search_bodies: true,
            query: "wasm".to_string(),
            is_loading: true,
            ..Default::default()
        };
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    emitted = show_archive_explorer(ui, &body_empty, &DARK_PALETTE);
                });
            },
        );
        out.textures_delta.clear();
        assert_eq!(emitted, None);

        let body_hits_state = ArchiveExplorerState {
            search_bodies: true,
            query: "rust".to_string(),
            body_hits: vec![
                AgentSearchHit {
                    plugin_id: "chan".to_string(),
                    source: "archive".to_string(),
                    url: "https://boards.4chan.org/g/thread/12345".to_string(),
                    title: "Rust desktop GUI thread".to_string(),
                    snippet: "Zero-DB body search matches archived post content.".to_string(),
                    author: Some("Anonymous".to_string()),
                    timestamp_unix: 1_700_000_000,
                    replies_count: Some(42),
                    is_archived: true,
                    is_full_media_archived: true,
                },
                AgentSearchHit {
                    plugin_id: "notes".to_string(),
                    source: "archive".to_string(),
                    url: "note:welcome".to_string(),
                    title: "  ".to_string(),
                    snippet: "Local note body hit.".to_string(),
                    author: None,
                    timestamp_unix: 0,
                    replies_count: None,
                    is_archived: true,
                    is_full_media_archived: false,
                },
            ],
            ..Default::default()
        };
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    emitted = show_archive_explorer(ui, &body_hits_state, &DARK_PALETTE);
                });
            },
        );
        out.textures_delta.clear();
        assert_eq!(emitted, None);
    }

    #[test]
    fn test_format_helpers() {
        let entry = sample_entry();
        assert_eq!(
            scry_runtime::format_archive_entry_scope(&entry),
            "4chan / g"
        );
        assert!(scry_runtime::format_archive_entry_metadata(&entry).contains("42 replies"));

        let singular = AgentArchiveEntry {
            author: None,
            replies_count: 1,
            site: String::new(),
            ..entry
        };
        assert_eq!(
            scry_runtime::format_archive_entry_scope(&singular),
            "chan / g"
        );
        assert!(scry_runtime::format_archive_entry_metadata(&singular).contains("1 reply"));
    }

    #[test]
    fn test_browser_shell_opens_and_renders_scry_archive_tab() {
        use scry_core::TestSandbox;
        use scry_runtime::{ShellAction, ShellProfile};

        use crate::{BrowserShell, ViewRouter};

        let sandbox = TestSandbox::new("egui_archive_explorer_tab");
        let profile = ShellProfile::sandboxed("scry-test", "scry-test", true, &sandbox);
        let mut shell = BrowserShell::new(profile, ViewRouter::new());
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 768.0));

        let _ = shell.dispatch_shell(ShellAction::OpenArchiveTab {
            window_id: None,
            plugin_filter: None,
        });
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
        );

        assert!(shell.core.archive_explorer().loaded_once);
    }
}
