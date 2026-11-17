use bough_core::{ContainerViewMode, FeedItem, RouteMeta, TabId, TabTree};
use iced::widget::{Space, button, column, container, image, row, scrollable, text};
use iced::{Alignment, ContentFit, Element, Length, Widget};

use crate::page_layout::PageLayout;
use crate::theme::AppPalette;
use crate::toolbar::{Toolbar, toolbar_button, toolbar_toggle_button};

/// Messages emitted by built-in `Blank`, `Container` (Overview & Unified Feed), Dormant Plugin,
/// and Unclaimed URL views.
#[derive(Debug, Clone)]
pub enum DefaultViewMessage {
    FocusChild(TabId),
    CloseChild(TabId),
    OpenNewChildTab,
    FocusUrlBar,
    SetContainerMode(TabId, ContainerViewMode),
    ToggleFeedSortOrder,
    OpenFeedItem {
        source_tab_id: TabId,
        target_url: String,
    },
    EnablePlugin(String),
    OpenSettingsSection(String),
    OpenExplicitFallbackBrowser(String),
}

/// Built-in default surface for a `ShellTabKind::Blank` tab.
pub fn view_blank_tab<'a>(
    is_private: bool,
    url_hint: &'a str,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let heading = if is_private {
        "🕶️ Private Tab"
    } else {
        "New Tab"
    };
    let subtitle = if is_private {
        "Ephemeral session — closed tabs stay out of persistent history."
    } else {
        url_hint
    };

    let open_url_btn = toolbar_button("Open URL Bar", &p, DefaultViewMessage::FocusUrlBar);

    let card = container(
        column![
            text(heading).size(22).color(p.text_primary),
            text(subtitle).size(13).color(p.text_secondary),
            Space::new().height(Length::Fixed(8.0)),
            open_url_btn,
        ]
        .spacing(8)
        .align_x(Alignment::Center),
    )
    .padding([28, 36])
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_surface.into()),
        border: iced::Border {
            color: p.border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    });

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_base.into()),
            ..Default::default()
        })
        .boxed()
}

/// Non-destructive dormant tab placeholder rendered when a tab's owning plugin is disabled.
pub fn view_dormant_plugin_tab<'a>(
    plugin_id: &str,
    plugin_name: &str,
    tab_title: &str,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let pid = plugin_id.to_string();
    let title_line = format!("Plugin \"{}\" ({}) is currently disabled", plugin_name, plugin_id);
    let sub_line = format!(
        "\"{}\" is preserved in your tab tree and will resume as soon as the plugin is re-enabled.",
        tab_title
    );

    let actions = row![
        toolbar_button(
            "Enable Plugin",
            &p,
            DefaultViewMessage::EnablePlugin(pid),
        ),
        toolbar_button(
            "Manage Plugins",
            &p,
            DefaultViewMessage::OpenSettingsSection("plugins".to_string()),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let card = container(
        column![
            text("⏸ Dormant Tab").size(20).color(p.accent_orange),
            text(title_line).size(15).color(p.text_primary),
            text(sub_line).size(13).color(p.text_secondary),
            Space::new().height(Length::Fixed(8.0)),
            actions,
        ]
        .spacing(8)
        .align_x(Alignment::Center),
    )
    .padding([28, 36])
    .width(Length::Fixed(560.0))
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_surface.into()),
        border: iced::Border {
            color: p.border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    });

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_base.into()),
            ..Default::default()
        })
        .boxed()
}

/// Safe fallback tab rendered when CLI/IPC opens a URL unclaimed by any enabled plugin and no
/// explicit fallback browser binary is configured (preventing OS default-browser spawn loops).
pub fn view_unclaimed_url_tab<'a>(
    url: &str,
    has_explicit_fallback: bool,
    is_standalone: bool,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let url_owned = url.to_string();
    let msg_line = format!("No enabled plugin claims: {}", url);

    let mut action_row: iced::widget::Row<Element<'_, DefaultViewMessage>> =
        row![].spacing(8).align_y(Alignment::Center);
    if has_explicit_fallback {
        action_row = action_row.push(toolbar_button(
            "Open in Fallback Browser",
            &p,
            DefaultViewMessage::OpenExplicitFallbackBrowser(url_owned),
        ));
    }
    action_row = action_row.push(toolbar_button(
        "Configure Fallback Browser",
        &p,
        DefaultViewMessage::OpenSettingsSection("privacy".to_string()),
    ));
    if !is_standalone {
        action_row = action_row.push(toolbar_button(
            "Manage Plugins",
            &p,
            DefaultViewMessage::OpenSettingsSection("plugins".to_string()),
        ));
    }

    let card = container(
        column![
            text("🌐 Unclaimed External Link")
                .size(20)
                .color(p.text_primary),
            text(msg_line).size(14).color(p.text_secondary),
            text("Configure an explicit fallback browser command in Settings to open unclaimed links safely without OS default-browser loops.")
                .size(12)
                .color(p.text_muted),
            Space::new().height(Length::Fixed(8.0)),
            action_row,
        ]
        .spacing(8)
        .align_x(Alignment::Center),
    )
    .padding([28, 36])
    .width(Length::Fixed(600.0))
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_surface.into()),
        border: iced::Border {
            color: p.border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    });

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_base.into()),
            ..Default::default()
        })
        .boxed()
}

/// Renders a mode-switcher header bar for `Container` tabs (`Auto`, `Merged Stream`,
/// `Unified Feed`, and `Folder Overview`).
pub fn build_container_mode_bar<'a>(
    container_id: TabId,
    configured_mode: ContainerViewMode,
    resolved_mode: ContainerViewMode,
    can_plugin_merge: bool,
    has_feed_items: bool,
    unprojected_plugin_count: usize,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let mut bar: iced::widget::Row<Element<'_, DefaultViewMessage>> =
        row![text("View:").size(12).color(p.text_muted).boxed()]
            .spacing(6)
            .align_y(Alignment::Center);

    bar = bar.push(toolbar_toggle_button(
        "Auto",
        configured_mode == ContainerViewMode::Auto,
        &p,
        DefaultViewMessage::SetContainerMode(container_id, ContainerViewMode::Auto),
    ));
    if can_plugin_merge {
        bar = bar.push(toolbar_toggle_button(
            "Merged Stream",
            configured_mode == ContainerViewMode::PluginMerged,
            &p,
            DefaultViewMessage::SetContainerMode(container_id, ContainerViewMode::PluginMerged),
        ));
    }
    if has_feed_items || !can_plugin_merge {
        bar = bar.push(toolbar_toggle_button(
            "Unified Feed",
            configured_mode == ContainerViewMode::UnifiedFeed,
            &p,
            DefaultViewMessage::SetContainerMode(container_id, ContainerViewMode::UnifiedFeed),
        ));
    }
    bar = bar.push(toolbar_toggle_button(
        "Folder Overview",
        configured_mode == ContainerViewMode::FolderOverview,
        &p,
        DefaultViewMessage::SetContainerMode(container_id, ContainerViewMode::FolderOverview),
    ));

    if resolved_mode == ContainerViewMode::UnifiedFeed && unprojected_plugin_count > 0 {
        let note = format!(
            "{} child tab(s) have no feed items yet",
            unprojected_plugin_count
        );
        bar = bar.push(Space::new().width(Length::Fixed(8.0)).boxed());
        bar = bar.push(text(note).size(11).color(p.text_muted).boxed());
    }

    container(bar)
        .width(Length::Fill)
        .padding([6, 12])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_surface.into()),
            border: iced::Border {
                color: p.border_subtle,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

/// Built-in cross-plugin chronological `UnifiedFeed` surface for `Container` folders.
pub fn view_container_unified_feed<'a>(
    folder_title: &str,
    items: &[FeedItem],
    newest_first: bool,
    mode_bar: Option<Element<'a, DefaultViewMessage>>,
    media_cache: &crate::media::MediaCache,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let sort_label = if newest_first {
        "Sort: Newest"
    } else {
        "Sort: Oldest"
    };

    let toolbar = Toolbar::new(palette)
        .title(format!("📁 {}", folder_title))
        .push_pill(format!("{} feed items", items.len()))
        .push_button(sort_label, DefaultViewMessage::ToggleFeedSortOrder)
        .push_right_button("+ New Child Tab", DefaultViewMessage::OpenNewChildTab)
        .view();

    let body: Element<'a, DefaultViewMessage> = if items.is_empty() {
        container(
            column![
                text("No Unified Feed Items Yet")
                    .size(16)
                    .color(p.text_primary),
                text("Open or refresh tabs inside this container to populate the cross-plugin timeline.")
                    .size(13)
                    .color(p.text_muted),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .boxed()
    } else {
        let mut feed_col: iced::widget::Column<Element<'_, DefaultViewMessage>> =
            column![].spacing(8).padding(16);

        for item in items {
            let header_text = match (&item.author, &item.title) {
                (Some(a), Some(t)) if !t.is_empty() => format!("{} — {}", a, t),
                (None, Some(t)) if !t.is_empty() => t.clone(),
                (Some(a), _) => a.clone(),
                _ => item.source_label.clone(),
            };
            let badge_str = format!("{} {}", item.plugin_badge, item.source_label);
            let time_str = item.timestamp_display.clone();
            let body_str = item.body_summary.clone();
            let is_hl = item.is_highlighted;
            let is_unread = item.is_unread;

            let meta_row = row![
                container(text(badge_str).size(11).color(p.text_primary))
                    .padding([2, 6])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_card_alt.into()),
                        border: iced::Border {
                            color: p.border_subtle,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    }),
                text(header_text).size(13).color(p.accent),
                Space::new().width(Length::Fill),
                text(time_str).size(11).color(p.text_muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            let text_col = column![meta_row, text(body_str).size(13).color(p.text_primary)]
                .spacing(6)
                .width(Length::Fill);

            let card_inner: Element<'_, DefaultViewMessage> =
                if let Some(ref thumb_path) = item.thumbnail_path {
                    let thumb = container(
                        image(media_cache.resolve_handle(thumb_path))
                            .width(Length::Fixed(56.0))
                            .height(Length::Fixed(56.0))
                            .content_fit(ContentFit::Cover),
                    )
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_card_alt.into()),
                        border: iced::Border {
                            color: p.border_subtle,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed();
                    row![thumb, text_col.boxed()]
                        .spacing(12)
                        .align_y(Alignment::Center)
                        .width(Length::Fill)
                        .boxed()
                } else {
                    text_col.boxed()
                };

            let card_btn = button(card_inner)
                .width(Length::Fill)
                .padding([10, 14])
            .style(move |_theme, status| iced::widget::button::Style {
                background: Some(
                    if matches!(status, iced::widget::button::Status::Hovered) {
                        p.bg_card_hover
                    } else {
                        p.bg_card
                    }
                    .into(),
                ),
                border: iced::Border {
                    color: if is_hl {
                        p.accent_orange
                    } else if is_unread {
                        p.accent
                    } else {
                        p.border_color
                    },
                    width: if is_hl || is_unread { 1.5 } else { 1.0 },
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .on_press(DefaultViewMessage::OpenFeedItem {
                source_tab_id: item.source_tab_id,
                target_url: item.target_url.clone(),
            });

            feed_col = feed_col.push(card_btn.boxed());
        }

        scrollable(feed_col)
            .auto_scroll(true)
            .height(Length::Fill)
            .boxed()
    };

    let full_body = if let Some(bar) = mode_bar {
        column![bar, body]
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        body
    };

    PageLayout::view(toolbar, full_body, palette)
}

/// Built-in default overview surface for a `ShellTabKind::Container` folder tab.
pub fn view_container_overview<'a, R: RouteMeta + Clone>(
    container_id: TabId,
    tab_tree: &'a TabTree<R>,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    view_container_overview_with_bar(container_id, tab_tree, None, palette)
}

pub fn view_container_overview_with_bar<'a, R: RouteMeta + Clone>(
    container_id: TabId,
    tab_tree: &'a TabTree<R>,
    mode_bar: Option<Element<'a, DefaultViewMessage>>,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let folder_title = tab_tree
        .nodes
        .get(&container_id)
        .map(|n| n.title.clone())
        .unwrap_or_else(|| "Container".to_string());

    let mut descendants = Vec::new();
    collect_descendants_with_depth(tab_tree, container_id, 0, &mut descendants);

    let toolbar = Toolbar::new(palette)
        .title(format!("📁 {}", folder_title))
        .push_pill(format!("{} child tabs", descendants.len()))
        .push_right_button("+ New Child Tab", DefaultViewMessage::OpenNewChildTab)
        .view();

    let content_body: Element<'a, DefaultViewMessage> = if descendants.is_empty() {
        container(
            column![
                text("Empty Container").size(16).color(p.text_primary),
                text("Drag tabs into this container or open a new child tab.")
                    .size(13)
                    .color(p.text_muted),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .boxed()
    } else {
        let mut list_col: iced::widget::Column<Element<'_, DefaultViewMessage>> =
            column![].spacing(6).padding(16);

        for (child_id, rel_depth) in descendants {
            let Some(node) = tab_tree.nodes.get(&child_id) else {
                continue;
            };
            let icon = node.kind.default_icon().to_string();
            let uri_hint = node.kind.canonical_uri().unwrap_or_default();

            let mut row_items: iced::widget::Row<Element<'_, DefaultViewMessage>> =
                row![].spacing(8).align_y(Alignment::Center);

            if rel_depth > 0 {
                row_items = row_items.push(
                    Space::new()
                        .width(Length::Fixed((rel_depth as f32) * 16.0))
                        .boxed(),
                );
            }

            let focus_btn = button(
                row![
                    text(icon).size(14),
                    text(node.title.clone()).size(14).color(p.text_primary),
                    text(uri_hint).size(12).color(p.text_muted),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .style(move |_theme, status| iced::widget::button::Style {
                background: Some(
                    if matches!(status, iced::widget::button::Status::Hovered) {
                        p.bg_card_hover
                    } else {
                        p.bg_card
                    }
                    .into(),
                ),
                border: iced::Border {
                    color: if matches!(status, iced::widget::button::Status::Hovered) {
                        p.accent
                    } else {
                        p.border_color
                    },
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .on_press(DefaultViewMessage::FocusChild(child_id));

            row_items = row_items.push(focus_btn.boxed());

            if let Some(alert) = &node.badge.alert_label {
                let pill = container(text(alert.clone()).size(11).color(p.text_primary))
                    .padding([3, 7])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.danger.into()),
                        border: iced::Border {
                            radius: 10.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                row_items = row_items.push(pill.boxed());
            } else if node.badge.primary_count > 0 {
                let label = if node.badge.highlight_count > 0 {
                    let hl = node.badge.highlight_label.as_deref().unwrap_or("You");
                    format!(
                        "+{} ({} {})",
                        node.badge.primary_count, node.badge.highlight_count, hl
                    )
                } else {
                    format!("+{}", node.badge.primary_count)
                };
                let bg = if node.badge.highlight_count > 0 {
                    p.accent_orange
                } else {
                    p.accent
                };
                let pill = container(text(label).size(11).color(p.text_primary))
                    .padding([3, 7])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(bg.into()),
                        border: iced::Border {
                            radius: 10.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                row_items = row_items.push(pill.boxed());
            }

            let close_btn = button(text("✕").size(12).color(p.danger))
                .padding([6, 10])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: Some(
                        if matches!(status, iced::widget::button::Status::Hovered) {
                            p.bg_card_hover
                        } else {
                            p.bg_card
                        }
                        .into(),
                    ),
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(DefaultViewMessage::CloseChild(child_id));

            row_items = row_items.push(close_btn.boxed());
            list_col = list_col.push(row_items.boxed());
        }

        scrollable(list_col)
            .auto_scroll(true)
            .height(Length::Fill)
            .boxed()
    };

    let full_body = if let Some(bar) = mode_bar {
        column![bar, content_body]
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        content_body
    };

    PageLayout::view(toolbar, full_body, palette)
}

fn collect_descendants_with_depth<R: RouteMeta + Clone>(
    tab_tree: &TabTree<R>,
    parent_id: TabId,
    depth: usize,
    out: &mut Vec<(TabId, usize)>,
) {
    if let Some(node) = tab_tree.nodes.get(&parent_id) {
        for &child_id in &node.children {
            out.push((child_id, depth));
            collect_descendants_with_depth(tab_tree, child_id, depth + 1, out);
        }
    }
}
