//! Native Iced view for the unified cross-plugin Archive Explorer (`scry://archive`).

use std::sync::Arc;

use iced::widget::text::Wrapping;
use iced::widget::{Space, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Border, Element, Length, Padding, Widget};
use scry_core::MediaKey;
use scry_runtime::{
    AgentArchiveEntry, AgentSearchHit, ArchiveExplorerAction, ArchiveExplorerState,
    ArchiveExportFormat, ArchiveSortOrder, archive_entry_display_title,
};

use crate::media::{CardMedia, MediaCache};
use crate::scroll_ops::autoscroll_scrollable;
use crate::theme::{AppPalette, text_input_style};
use crate::toolbar::Toolbar;
use crate::virtual_stream::{
    KeyedVirtualColumn, StreamScrollFilter, VirtualSliceMountSpec, VirtualStreamController,
    VirtualStreamMessage, mount_virtual_stream_slice, should_emit_stream_scroll,
};

/// Stable scrollable ID for the unified `scry://archive` list.
pub fn archive_explorer_scroller_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_archive_explorer_scroll")
}

/// Stable widget ID for an individual `scry://archive` card at `idx`.
pub fn archive_explorer_card_id(idx: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("scry_archive_card_{idx}"))
}

/// Renders the unified `scry://archive` Explorer backed by [`VirtualStreamController`] and
/// [`MediaCache`] for full virtualization, OP thumbnails, and `FocusScrollAlignment` scrolling.
#[allow(clippy::too_many_arguments)]
pub fn view_archive_explorer<'a, Message: 'static + Clone>(
    state: &'a ArchiveExplorerState,
    stream_ctrl: &'a VirtualStreamController<()>,
    media_cache: &'a MediaCache,
    palette: AppPalette,
    viewport_height: f32,
    smooth_wheel: bool,
    on_action: impl Fn(ArchiveExplorerAction) -> Message + Copy + 'a,
    on_stream: impl Fn(VirtualStreamMessage<()>) -> Message + Copy + 'a,
) -> Element<'a, Message> {
    view_archive_explorer_scaled(
        state,
        stream_ctrl,
        media_cache,
        crate::UiChromeContext::default_for(palette),
        viewport_height,
        smooth_wheel,
        on_action,
        on_stream,
    )
}

/// Renders the unified `scry://archive` Explorer with top toolbars scaled via [`crate::UiChromeContext`].
#[allow(clippy::too_many_arguments)]
pub fn view_archive_explorer_scaled<'a, Message: 'static + Clone>(
    state: &'a ArchiveExplorerState,
    stream_ctrl: &'a VirtualStreamController<()>,
    media_cache: &'a MediaCache,
    chrome: crate::UiChromeContext,
    viewport_height: f32,
    smooth_wheel: bool,
    on_action: impl Fn(ArchiveExplorerAction) -> Message + Copy + 'a,
    on_stream: impl Fn(VirtualStreamMessage<()>) -> Message + Copy + 'a,
) -> Element<'a, Message> {
    let palette = chrome.palette;
    let ui_font_size = chrome.ui_font_size;
    let header = build_header_bar(state, &palette, ui_font_size)
        .map(on_action)
        .boxed();
    let sort_bar = build_sort_and_options_bar(state, &palette, ui_font_size)
        .map(on_action)
        .boxed();
    let facet_bar =
        build_facet_filter_bar(state, &palette, ui_font_size).map(|el| el.map(on_action).boxed());
    let search_bar = build_search_bar(state, &palette, ui_font_size)
        .map(on_action)
        .boxed();

    let mut page_children: Vec<Element<'a, Message>> = vec![header, sort_bar];
    if let Some(facets) = facet_bar {
        page_children.push(facets);
    }
    page_children.push(search_bar);

    if let Some(status) = state
        .status_message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        page_children.push(
            build_status_banner(status, &palette, ui_font_size)
                .map(on_action)
                .boxed(),
        );
    }

    if let Some(prompt) = state.delete_confirmation_prompt() {
        page_children.push(
            build_delete_confirmation_banner(prompt, &palette, ui_font_size)
                .map(on_action)
                .boxed(),
        );
    }

    let body_active = state.is_body_search_active();
    let total_items = state.active_item_count();
    let body: Element<'a, Message> = if body_active && total_items == 0 {
        build_body_hits_empty_state(state, &palette, ui_font_size)
            .map(on_action)
            .boxed()
    } else if !body_active && total_items == 0 {
        build_empty_state(state, &palette, ui_font_size)
            .map(on_action)
            .boxed()
    } else {
        let geometry_key = state.stream_geometry_key();

        let measured_cache = Arc::clone(&stream_ctrl.measured_cache);
        let mut vcol = KeyedVirtualColumn::new(Arc::clone(&measured_cache), geometry_key)
            .spacing(10.0)
            .padding(0.0)
            .cache_item_layouts(false);

        mount_virtual_stream_slice(
            &mut vcol,
            VirtualSliceMountSpec {
                stream: &stream_ctrl.stream,
                cache: &measured_cache,
                geometry_key,
                len: total_items,
                focused_vis_idx: Some(state.focused_idx().min(total_items.saturating_sub(1))),
                spacing: 10.0,
                unvirtualized: total_items <= 20,
                skip_premeasure_below_threshold: false,
                viewport_height_override: (viewport_height > 0.0).then_some(viewport_height),
            },
            |idx| state.item_key_at(idx).unwrap_or(idx as u64 + 1),
            |idx, _exact| (800.0, state.estimated_card_height(idx)),
            |idx, _| {
                let is_focused = idx == state.focused_idx();
                let card_el = if body_active {
                    state.body_hits.get(idx).map(|hit| {
                        build_body_hit_card(hit, idx, is_focused, &palette, ui_font_size)
                    })
                } else {
                    state.entries.get(idx).map(|entry| {
                        build_entry_card(
                            entry,
                            idx,
                            is_focused,
                            Some(media_cache),
                            &palette,
                            ui_font_size,
                        )
                    })
                };
                card_el
                    .map(|el| el.map(on_action).boxed())
                    .unwrap_or_else(|| {
                        Space::new()
                            .width(Length::Fill)
                            .height(Length::Fixed(1.0))
                            .boxed()
                    })
            },
        );

        let list_wrap = container(vcol.into_element())
            .width(Length::Fill)
            .padding(Padding {
                top: 4.0,
                right: 16.0,
                bottom: 16.0,
                left: 16.0,
            });
        let scroll_filter = StreamScrollFilter::from_stream(&stream_ctrl.stream);
        autoscroll_scrollable(
            scrollable(list_wrap)
                .id(archive_explorer_scroller_id())
                .smooth_scroll(smooth_wheel)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |vp| {
                    should_emit_stream_scroll(scroll_filter, vp)
                        .then_some(on_stream(VirtualStreamMessage::Scrolled(vp.viewport)))
                }),
        )
    };

    // Always keep `body` at child index 1 inside `page` so toggling optional facet, status, or
    // delete-confirmation banners never shifts `archive_explorer_scroller_id()` in `Tree::diff`.
    let header_block = iced::widget::Column::with_children(page_children)
        .width(Length::Fill)
        .boxed();
    let page = column![header_block, body]
        .width(Length::Fill)
        .height(Length::Fill);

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
    ui_font_size: u16,
) -> Element<'a, ArchiveExplorerAction> {
    let count_pill = state.count_pill_label();
    let mut toolbar = Toolbar::new(palette)
        .ui_font_size(ui_font_size)
        .title("Archives")
        .push_pill(count_pill)
        .refresh(state.is_loading, ArchiveExplorerAction::Refresh)
        .push_left(crate::toolbar::toolbar_toggle_button_scaled(
            "All",
            state.plugin_filter.is_none(),
            palette,
            ui_font_size,
            ArchiveExplorerAction::SetPluginFilter(None),
        ));

    for plugin in &state.available_plugins {
        let is_active = state.plugin_filter.as_deref() == Some(plugin.id.as_str());
        toolbar = toolbar.push_left(crate::toolbar::toolbar_toggle_button_scaled(
            plugin.display_name.as_str(),
            is_active,
            palette,
            ui_font_size,
            ArchiveExplorerAction::SetPluginFilter(Some(plugin.id.clone())),
        ));
    }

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

fn build_sort_and_options_bar<'a>(
    state: &'a ArchiveExplorerState,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let label_pt = crate::toolbar::scaled_toolbar_pt(11.5, ui_font_size);
    let mut children: Vec<Element<'a, ArchiveExplorerAction>> = Vec::new();
    children.push(
        text("Sort:")
            .size(label_pt)
            .wrapping(Wrapping::None)
            .color(p.text_muted)
            .boxed(),
    );
    for order in ArchiveSortOrder::ALL {
        children.push(crate::toolbar::toolbar_toggle_button_scaled(
            order.label(),
            state.sort_order == order,
            palette,
            ui_font_size,
            ArchiveExplorerAction::SetSortOrder(order),
        ));
    }
    children.push(Space::new().width(Length::Fixed(8.0)).boxed());
    children.push(crate::toolbar::toolbar_toggle_button_scaled(
        scry_runtime::ARCHIVE_EXPLORER_SEARCH_BODIES_LABEL,
        state.search_bodies,
        palette,
        ui_font_size,
        ArchiveExplorerAction::ToggleSearchBodies,
    ));
    children.push(crate::toolbar::toolbar_toggle_button_scaled(
        "Full Media Only",
        state.full_media_only,
        palette,
        ui_font_size,
        ArchiveExplorerAction::ToggleFullMediaOnly,
    ));

    let items = iced::widget::Row::with_children(children)
        .spacing(6)
        .align_y(Alignment::Center);

    container(
        scrollable(items)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(0).scroller_width(0),
            ))
            .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(Padding {
        top: 8.0,
        right: 16.0,
        bottom: 0.0,
        left: 16.0,
    })
    .boxed()
}

fn build_facet_filter_bar<'a>(
    state: &'a ArchiveExplorerState,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Option<Element<'a, ArchiveExplorerAction>> {
    let show_sites = state.show_site_facets();
    let show_containers = state.show_container_facets();
    if !show_sites && !show_containers {
        return None;
    }

    let p = *palette;
    let label_pt = crate::toolbar::scaled_toolbar_pt(11.5, ui_font_size);
    let mut children: Vec<Element<'a, ArchiveExplorerAction>> = Vec::new();

    if show_sites {
        children.push(
            text("Site:")
                .size(label_pt)
                .wrapping(Wrapping::None)
                .color(p.text_muted)
                .boxed(),
        );
        children.push(crate::toolbar::toolbar_toggle_button_scaled(
            "All Sites",
            state.site_filter.is_none(),
            palette,
            ui_font_size,
            ArchiveExplorerAction::SetSiteFilter(None),
        ));
        for site in &state.available_sites {
            let active = state
                .site_filter
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(site));
            children.push(crate::toolbar::toolbar_toggle_button_scaled(
                site.as_str(),
                active,
                palette,
                ui_font_size,
                ArchiveExplorerAction::SetSiteFilter(Some(site.clone())),
            ));
        }
        if show_containers {
            children.push(Space::new().width(Length::Fixed(8.0)).boxed());
        }
    }

    if show_containers {
        children.push(
            text(state.container_facet_label())
                .size(label_pt)
                .wrapping(Wrapping::None)
                .color(p.text_muted)
                .boxed(),
        );
        children.push(crate::toolbar::toolbar_toggle_button_scaled(
            "All",
            state.container_filter.is_none(),
            palette,
            ui_font_size,
            ArchiveExplorerAction::SetContainerFilter(None),
        ));
        for container_code in &state.available_containers {
            let active = state
                .container_filter
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(container_code));
            let display = state.format_container_pill_label(container_code);
            children.push(crate::toolbar::toolbar_toggle_button_scaled(
                display,
                active,
                palette,
                ui_font_size,
                ArchiveExplorerAction::SetContainerFilter(Some(container_code.clone())),
            ));
        }
    }
    let items = iced::widget::Row::with_children(children)
        .spacing(6)
        .align_y(Alignment::Center);

    Some(
        container(
            scrollable(items)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new().width(0).scroller_width(0),
                ))
                .width(Length::Fill),
        )
        .width(Length::Fill)
        .padding(Padding {
            top: 8.0,
            right: 16.0,
            bottom: 0.0,
            left: 16.0,
        })
        .boxed(),
    )
}

/// Stable widget ID for the `scry://archive` search input so `Ctrl+f` / `/` can focus it.
pub fn archive_search_input_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_archive_explorer_search")
}

fn build_search_bar<'a>(
    state: &'a ArchiveExplorerState,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let placeholder = state.search_placeholder();
    let input = text_input(placeholder, &state.query)
        .id(archive_search_input_id())
        .size(crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size))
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
    ui_font_size: u16,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let inner = container(
        text(status)
            .size(crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size))
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary),
    )
    .width(Length::Fill)
    .padding([8, 12])
    .style(move |_theme| container::Style {
        background: Some(p.bg_card.into()),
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
    prompt: String,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;

    let banner = container(
        row![
            text(prompt)
                .size(crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size))
                .wrapping(Wrapping::WordOrGlyph)
                .color(p.text_primary)
                .width(Length::Fill),
            crate::settings_form::settings_danger_button_scaled(
                "Confirm Delete",
                &p,
                ui_font_size,
                ArchiveExplorerAction::ConfirmDelete,
            ),
            crate::toolbar::toolbar_button_scaled(
                "Cancel",
                &p,
                ui_font_size,
                ArchiveExplorerAction::CancelDelete,
            ),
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
    ui_font_size: u16,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let has_filters = state.has_active_filters();
    let msg = if has_filters {
        scry_runtime::ARCHIVE_EXPLORER_EMPTY_FILTERED
    } else {
        scry_runtime::ARCHIVE_EXPLORER_EMPTY_ALL
    };

    container(
        text(msg)
            .size(crate::toolbar::scaled_toolbar_pt(14.0, ui_font_size))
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

fn build_full_media_badge<'a>(
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    container(
        text("Full Media")
            .size(crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size))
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
    })
    .boxed()
}

fn build_open_export_buttons<'a>(
    url: &str,
    title: &str,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Vec<Element<'a, ArchiveExplorerAction>> {
    vec![
        crate::toolbar::toolbar_toggle_button_scaled(
            "Open",
            true,
            palette,
            ui_font_size,
            ArchiveExplorerAction::OpenEntry {
                url: url.to_string(),
                background: false,
            },
        ),
        crate::toolbar::toolbar_button_scaled(
            "Open in Background",
            palette,
            ui_font_size,
            ArchiveExplorerAction::OpenEntry {
                url: url.to_string(),
                background: true,
            },
        ),
        crate::toolbar::toolbar_button_scaled(
            scry_runtime::ARCHIVE_EXPLORER_EXPORT_MD_LABEL,
            palette,
            ui_font_size,
            ArchiveExplorerAction::ExportEntry {
                url: url.to_string(),
                title: title.to_string(),
                format: ArchiveExportFormat::Markdown,
            },
        ),
        crate::toolbar::toolbar_button_scaled(
            scry_runtime::ARCHIVE_EXPLORER_EXPORT_JSON_LABEL,
            palette,
            ui_font_size,
            ArchiveExplorerAction::ExportEntry {
                url: url.to_string(),
                title: title.to_string(),
                format: ArchiveExportFormat::Json,
            },
        ),
    ]
}

fn wrap_archive_card<'a>(
    content: Element<'a, ArchiveExplorerAction>,
    idx: usize,
    is_focused: bool,
    palette: &AppPalette,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let border_color = if is_focused {
        p.accent
    } else {
        p.border_color
    };
    let border_width = if is_focused { 2.0 } else { 1.0 };
    container(content)
        .id(archive_explorer_card_id(idx))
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

fn build_entry_card<'a>(
    entry: &'a AgentArchiveEntry,
    idx: usize,
    is_focused: bool,
    media_cache: Option<&'a MediaCache>,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let scope_label = scry_runtime::format_archive_entry_scope(entry);
    let title_str = archive_entry_display_title(entry);
    let metadata_str = scry_runtime::format_archive_entry_metadata(entry);

    let mut badge_row = row![crate::toolbar::toolbar_pill_scaled(
        scope_label,
        &p,
        ui_font_size
    )]
    .spacing(6)
    .align_y(Alignment::Center);

    if entry.is_full_media_archived {
        badge_row = badge_row.push(build_full_media_badge(&p, ui_font_size));
    }

    let mut action_btns = build_open_export_buttons(&entry.url, title_str, &p, ui_font_size);

    if let Some(folder) = entry.folder_path.as_ref() {
        action_btns.push(crate::toolbar::toolbar_button_scaled(
            "Open Folder",
            &p,
            ui_font_size,
            ArchiveExplorerAction::OpenFolder(folder.clone()),
        ));
    }

    action_btns.push(crate::settings_form::settings_danger_button_scaled(
        "Delete",
        &p,
        ui_font_size,
        ArchiveExplorerAction::RequestDelete {
            plugin_id: entry.plugin_id.clone(),
            site: entry.site.clone(),
            container: entry.container.clone(),
            thread_id: entry.thread_id.clone(),
            title: title_str.to_string(),
        },
    ));
    let actions_row = iced::widget::Row::with_children(action_btns)
        .spacing(6)
        .align_y(Alignment::Center)
        .wrap()
        .vertical_spacing(6);

    let text_col = column![
        badge_row.wrap().vertical_spacing(4),
        text(title_str)
            .size(crate::toolbar::scaled_toolbar_pt(14.0, ui_font_size))
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary),
        text(metadata_str)
            .size(crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size))
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_secondary),
        actions_row,
    ]
    .spacing(6)
    .width(Length::Fill);

    let card_body: Element<'a, ArchiveExplorerAction> = if let (Some(thumb_path), Some(cache)) =
        (entry.thumbnail_path.as_deref(), media_cache)
    {
        let thumb_built = CardMedia::new()
            .thumbnail(MediaKey::disk(thumb_path))
            .max_thumbnail_box(70.0)
            .build(cache, &p);
        let thumb_box = container(thumb_built.element)
            .width(Length::Fixed(96.0))
            .height(Length::Fixed(72.0))
            .center_x(Length::Fixed(96.0))
            .center_y(Length::Fixed(72.0))
            .clip(true)
            .style(move |_theme| container::Style {
                background: Some(p.bg_surface.into()),
                border: Border {
                    color: p.border_subtle,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            });
        row![thumb_box, text_col]
            .spacing(12)
            .align_y(Alignment::Start)
            .width(Length::Fill)
            .boxed()
    } else {
        text_col.boxed()
    };

    wrap_archive_card(card_body, idx, is_focused, &p)
}

fn hit_display_title(hit: &AgentSearchHit) -> &str {
    ArchiveExplorerState::body_hit_display_title(hit)
}

fn build_body_hits_empty_state<'a>(
    state: &'a ArchiveExplorerState,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let msg = if state.is_loading {
        "Searching archived post and article bodies..."
    } else {
        scry_runtime::ARCHIVE_EXPLORER_EMPTY_BODY_SEARCH
    };

    container(
        text(msg)
            .size(crate::toolbar::scaled_toolbar_pt(14.0, ui_font_size))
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

fn build_body_hit_card<'a>(
    hit: &'a AgentSearchHit,
    idx: usize,
    is_focused: bool,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, ArchiveExplorerAction> {
    let p = *palette;
    let source_pill = ArchiveExplorerState::body_hit_source_pill(hit);
    let title_str = hit_display_title(hit);

    let mut badge_row = row![crate::toolbar::toolbar_pill_scaled(
        source_pill,
        &p,
        ui_font_size
    )]
    .spacing(6)
    .align_y(Alignment::Center);

    if hit.is_full_media_archived {
        badge_row = badge_row.push(build_full_media_badge(&p, ui_font_size));
    }

    let mut card_content = column![
        badge_row.wrap().vertical_spacing(4),
        text(title_str)
            .size(crate::toolbar::scaled_toolbar_pt(14.0, ui_font_size))
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary),
    ]
    .spacing(6)
    .width(Length::Fill);

    if let Some(author) = hit
        .author
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        card_content = card_content.push(
            text(author)
                .size(crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size))
                .wrapping(Wrapping::WordOrGlyph)
                .color(p.text_secondary)
                .boxed(),
        );
    }

    let snippet = hit.snippet.trim();
    if !snippet.is_empty() {
        card_content = card_content.push(
            text(snippet)
                .size(crate::toolbar::scaled_toolbar_pt(12.5, ui_font_size))
                .wrapping(Wrapping::WordOrGlyph)
                .color(p.text_secondary)
                .boxed(),
        );
    }

    let actions_row = iced::widget::Row::with_children(build_open_export_buttons(
        &hit.url,
        title_str,
        &p,
        ui_font_size,
    ))
    .spacing(6)
    .align_y(Alignment::Center)
    .wrap()
    .vertical_spacing(6);
    card_content = card_content.push(actions_row.boxed());

    wrap_archive_card(card_content.boxed(), idx, is_focused, &p)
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
            thumbnail_path: None,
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
        assert_eq!(
            archive_entry_display_title(&entry),
            "Rust desktop GUI discussion"
        );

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
            archive_entry_display_title(&minimal),
            "https://boards.4chan.org/g/thread/123456"
        );
    }

    #[test]
    fn view_archive_explorer_builds_for_empty_and_populated_states() {
        #[derive(Clone)]
        #[allow(dead_code)]
        enum Msg {
            Action(ArchiveExplorerAction),
            Stream(VirtualStreamMessage<()>),
        }

        let ctrl = VirtualStreamController::new();
        let cache = MediaCache::new();

        let empty = ArchiveExplorerState::default();
        let _ = view_archive_explorer(
            &empty,
            &ctrl,
            &cache,
            DARK_PALETTE,
            800.0,
            false,
            Msg::Action,
            Msg::Stream,
        );

        let populated = ArchiveExplorerState {
            plugin_filter: Some("chan".to_string()),
            query: "rust".to_string(),
            full_media_only: true,
            entries: vec![sample_entry(true, true), sample_entry(false, false)],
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
            pending_delete: Some(scry_runtime::PendingArchiveDelete {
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
        let _ = view_archive_explorer(
            &populated,
            &ctrl,
            &cache,
            DARK_PALETTE,
            800.0,
            false,
            Msg::Action,
            Msg::Stream,
        );

        // Body-search mode: empty (loading & non-loading) and populated hits.
        let body_empty = ArchiveExplorerState {
            search_bodies: true,
            query: "wasm".to_string(),
            is_loading: true,
            ..Default::default()
        };
        let _ = view_archive_explorer(
            &body_empty,
            &ctrl,
            &cache,
            DARK_PALETTE,
            800.0,
            false,
            Msg::Action,
            Msg::Stream,
        );

        let body_hits_state = ArchiveExplorerState {
            search_bodies: true,
            query: "rust".to_string(),
            body_hits: vec![
                AgentSearchHit {
                    plugin_id: "chan".to_string(),
                    source: "archive".to_string(),
                    url: "https://boards.4chan.org/g/thread/123456".to_string(),
                    title: "Rust desktop GUI discussion".to_string(),
                    snippet: "We switched the archive explorer to zero-DB body search.".to_string(),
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
                    title: "   ".to_string(),
                    snippet: "Local note body match.".to_string(),
                    author: None,
                    timestamp_unix: 0,
                    replies_count: None,
                    is_archived: true,
                    is_full_media_archived: false,
                },
            ],
            ..Default::default()
        };
        let _ = view_archive_explorer(
            &body_hits_state,
            &ctrl,
            &cache,
            DARK_PALETTE,
            800.0,
            false,
            Msg::Action,
            Msg::Stream,
        );
    }
}
