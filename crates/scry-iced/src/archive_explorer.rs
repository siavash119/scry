//! Native Iced view for the unified cross-plugin Archive Explorer (`scry://archive`).

use iced::widget::text::Wrapping;
use iced::widget::{column, container, row, scrollable, text, text_input};
use iced::{Alignment, Border, Element, Length, Padding, Widget};
use scry_runtime::{
    AgentArchiveEntry, ArchiveExplorerAction, ArchiveExplorerState, PendingArchiveDelete,
};

use crate::settings_form::settings_danger_button;
use crate::theme::{AppPalette, text_input_style};
use crate::toolbar::{Toolbar, toolbar_button, toolbar_pill, toolbar_toggle_button};

/// Renders the unified `scry://archive` Explorer view for the Iced frontend.
pub fn view_archive_explorer<'a>(
    state: &'a ArchiveExplorerState,
    palette: AppPalette,
) -> Element<'a, ArchiveExplorerAction> {
    let header = build_header_bar(state, &palette);
    let search_bar = build_search_bar(state, &palette);

    let mut page = column![header, search_bar]
        .width(Length::Fill)
        .height(Length::Fill);

    if let Some(status) = state
        .status_message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        page = page.push(build_status_banner(status, &palette));
    }

    if let Some(pending) = state.pending_delete.as_ref() {
        page = page.push(build_delete_confirmation_banner(pending, &palette));
    }

    let body = if state.entries.is_empty() {
        build_empty_state(state, &palette)
    } else {
        build_entries_list(&state.entries, state.focused_idx, &palette)
    };
    page = page.push(body);

    container(page)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme| container::Style {
            background: Some(palette.bg_base.into()),
            ..Default::default()
        })
        .boxed()
}

fn build_header_bar<'a>(
    state: &'a ArchiveExplorerState,
    palette: &AppPalette,
) -> Element<'a, ArchiveExplorerAction> {
    let mut toolbar = Toolbar::new(palette)
        .title("Archives")
        .push_pill(format!("{} archived", state.entries.len()))
        .push_left(toolbar_toggle_button(
            "All",
            state.plugin_filter.is_none(),
            palette,
            ArchiveExplorerAction::SetPluginFilter(None),
        ));

    for (id, display_name, _) in &state.available_plugins {
        let is_active = state.plugin_filter.as_deref() == Some(id.as_str());
        toolbar = toolbar.push_left(toolbar_toggle_button(
            display_name.as_str(),
            is_active,
            palette,
            ArchiveExplorerAction::SetPluginFilter(Some(id.clone())),
        ));
    }

    toolbar = toolbar
        .push_toggle_button(
            "Full Media Only",
            state.full_media_only,
            ArchiveExplorerAction::ToggleFullMediaOnly,
        )
        .push_right_button("Refresh", ArchiveExplorerAction::Refresh);

    if let Some(pid) = state.active_rescan_plugin() {
        toolbar = toolbar
            .push_right_button(
                "Rescan",
                ArchiveExplorerAction::RescanPlugin {
                    plugin_id: pid.to_string(),
                    clean_rebuild: false,
                },
            )
            .push_right_button(
                "Rebuild DB",
                ArchiveExplorerAction::RescanPlugin {
                    plugin_id: pid.to_string(),
                    clean_rebuild: true,
                },
            );
    }

    toolbar.view()
}

fn build_search_bar<'a>(
    state: &'a ArchiveExplorerState,
    palette: &AppPalette,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let input = text_input("Search archived threads...", &state.query)
        .on_input(ArchiveExplorerAction::SetQuery)
        .padding([8, 10])
        .width(Length::Fill)
        .style(move |_theme, status| text_input_style(&p, status));

    container(input)
        .width(Length::Fill)
        .padding([10, 16])
        .boxed()
}

fn build_status_banner<'a>(
    status: &'a str,
    palette: &AppPalette,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let inner = container(
        text(status)
            .size(12)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary),
    )
    .width(Length::Fill)
    .padding([8, 12])
    .style(move |_theme| container::Style {
        background: Some(p.bg_card_alt.into()),
        border: Border {
            color: p.accent,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    });

    container(inner)
        .width(Length::Fill)
        .padding([0, 16])
        .boxed()
}

fn build_delete_confirmation_banner<'a>(
    pending: &'a PendingArchiveDelete,
    palette: &AppPalette,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let label_title = if pending.title.trim().is_empty() {
        pending.thread_id.as_str()
    } else {
        pending.title.as_str()
    };
    let prompt = format!("Delete archived thread \"{label_title}\"?");

    let banner = container(
        row![
            text(prompt)
                .size(13)
                .wrapping(Wrapping::WordOrGlyph)
                .color(p.text_primary)
                .width(Length::Fill),
            settings_danger_button("Confirm Delete", &p, ArchiveExplorerAction::ConfirmDelete),
            toolbar_button("Cancel", &p, ArchiveExplorerAction::CancelDelete),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding([10, 12])
    .style(move |_theme| container::Style {
        background: Some(p.bg_card.into()),
        border: Border {
            color: p.danger,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    });

    container(banner)
        .width(Length::Fill)
        .padding([8, 16])
        .boxed()
}

fn build_empty_state<'a>(
    state: &'a ArchiveExplorerState,
    palette: &AppPalette,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let has_filters = !state.query.trim().is_empty()
        || state.plugin_filter.is_some()
        || state.full_media_only;
    let msg = if has_filters {
        "No archived threads match the current filters."
    } else {
        "No archived threads found."
    };

    container(
        text(msg)
            .size(14)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_secondary),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .padding(24)
    .boxed()
}

fn build_entries_list<'a>(
    entries: &'a [AgentArchiveEntry],
    focused_idx: usize,
    palette: &AppPalette,
) -> Element<'a, ArchiveExplorerAction> {
    let mut list = column![]
        .spacing(10)
        .width(Length::Fill)
        .padding(Padding {
            top: 4.0,
            right: 16.0,
            bottom: 16.0,
            left: 16.0,
        });
    for (idx, entry) in entries.iter().enumerate() {
        list = list.push(build_entry_card(entry, idx == focused_idx, palette));
    }

    scrollable(list)
        .auto_scroll(true)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn build_entry_card<'a>(
    entry: &'a AgentArchiveEntry,
    is_focused: bool,
    palette: &AppPalette,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let scope_label = scry_runtime::format_archive_entry_scope(entry);
    let title_str = entry_display_title(entry);
    let metadata_str = scry_runtime::format_archive_entry_metadata(entry);

    let mut badge_row = row![toolbar_pill(scope_label, &p)]
        .spacing(6)
        .align_y(Alignment::Center);

    if entry.is_full_media_archived {
        let full_media_badge = container(
            text("Full Media")
                .size(11)
                .wrapping(Wrapping::None)
                .color(p.accent_green),
        )
        .padding([3, 8])
        .style(move |_theme| container::Style {
            background: Some(p.bg_input.into()),
            border: Border {
                color: p.accent_green,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });
        badge_row = badge_row.push(full_media_badge.boxed());
    }

    let mut actions_row = row![
        toolbar_button(
            "Open",
            &p,
            ArchiveExplorerAction::OpenEntry {
                url: entry.url.clone(),
                background: false,
            },
        ),
        toolbar_button(
            "Open in Background",
            &p,
            ArchiveExplorerAction::OpenEntry {
                url: entry.url.clone(),
                background: true,
            },
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if let Some(folder) = entry.folder_path.as_ref() {
        actions_row = actions_row.push(toolbar_button(
            "Open Folder",
            &p,
            ArchiveExplorerAction::OpenFolder(folder.clone()),
        ));
    }

    actions_row = actions_row.push(settings_danger_button(
        "Delete",
        &p,
        ArchiveExplorerAction::RequestDelete {
            plugin_id: entry.plugin_id.clone(),
            site: entry.site.clone(),
            container: entry.container.clone(),
            thread_id: entry.thread_id.clone(),
            title: title_str.to_string(),
        },
    ));

    let card_content = column![
        badge_row,
        text(title_str)
            .size(14)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary),
        text(metadata_str)
            .size(12)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_secondary),
        actions_row,
    ]
    .spacing(6)
    .width(Length::Fill);

    let border_color = if is_focused {
        p.accent
    } else {
        p.border_color
    };
    let border_width = if is_focused { 1.5 } else { 1.0 };
    container(card_content)
        .width(Length::Fill)
        .padding(12)
        .style(move |_theme| container::Style {
            background: Some(p.bg_card.into()),
            border: Border {
                color: border_color,
                width: border_width,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

fn entry_display_title(entry: &AgentArchiveEntry) -> &str {
    let trimmed = entry.title.trim();
    if !trimmed.is_empty() {
        trimmed
    } else if !entry.url.trim().is_empty() {
        entry.url.trim()
    } else {
        entry.thread_id.as_str()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::theme::DARK_PALETTE;

    fn sample_entry(full_media: bool, with_folder: bool) -> AgentArchiveEntry {
        AgentArchiveEntry {
            plugin_id: "chan".to_string(),
            site: "4chan".to_string(),
            container: "g".to_string(),
            thread_id: "123456".to_string(),
            url: "https://boards.4chan.org/g/thread/123456".to_string(),
            title: "Rust desktop GUI discussion".to_string(),
            author: Some("Anonymous".to_string()),
            timestamp_unix: 1_700_000_000,
            replies_count: 42,
            is_full_media_archived: full_media,
            folder_path: with_folder.then(|| PathBuf::from("/tmp/archive/g/123456")),
        }
    }

    #[test]
    fn scope_and_metadata_formatting_handles_present_and_missing_fields() {
        let entry = sample_entry(true, true);
        assert_eq!(
            scry_runtime::format_archive_entry_scope(&entry),
            "4chan / g"
        );
        assert!(scry_runtime::format_archive_entry_metadata(&entry).contains("42 replies"));
        assert_eq!(entry_display_title(&entry), "Rust desktop GUI discussion");

        let mut minimal = sample_entry(false, false);
        minimal.site = "chan".to_string();
        minimal.author = None;
        minimal.replies_count = 1;
        minimal.title = "   ".to_string();
        assert_eq!(
            scry_runtime::format_archive_entry_scope(&minimal),
            "chan / g"
        );
        assert!(scry_runtime::format_archive_entry_metadata(&minimal).contains("1 reply"));
        assert_eq!(
            entry_display_title(&minimal),
            "https://boards.4chan.org/g/thread/123456"
        );
    }

    #[test]
    fn view_archive_explorer_builds_for_empty_and_populated_states() {
        let empty = ArchiveExplorerState::default();
        let _ = view_archive_explorer(&empty, DARK_PALETTE);

        let populated = ArchiveExplorerState {
            plugin_filter: Some("chan".to_string()),
            query: "rust".to_string(),
            full_media_only: true,
            entries: vec![sample_entry(true, true), sample_entry(false, false)],
            focused_idx: 0,
            available_plugins: vec![
                ("chan".to_string(), "Chan".to_string(), true),
                ("x".to_string(), "X".to_string(), false),
            ],
            pending_delete: Some(PendingArchiveDelete {
                plugin_id: "chan".to_string(),
                site: "4chan".to_string(),
                container: "g".to_string(),
                thread_id: "123456".to_string(),
                title: "Rust desktop GUI discussion".to_string(),
            }),
            status_message: Some("Rescanned 2 archived threads.".to_string()),
            loaded_once: true,
            ..Default::default()
        };
        let _ = view_archive_explorer(&populated, DARK_PALETTE);
    }
}
