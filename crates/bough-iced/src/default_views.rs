use iced::widget::{button, column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length, Widget};

use bough_core::{RouteMeta, TabId, TabTree};
use crate::page_layout::PageLayout;
use crate::theme::AppPalette;
use crate::toolbar::{toolbar_button, Toolbar};

/// Messages emitted by the built-in default `Blank` and `Container` overview surfaces.
#[derive(Debug, Clone)]
pub enum DefaultViewMessage {
    FocusChild(TabId),
    CloseChild(TabId),
    OpenNewChildTab,
    FocusUrlBar,
}

/// Built-in default surface for a `ShellTabKind::Blank` tab when the host does not override it.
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

/// Built-in default overview surface for a `ShellTabKind::Container` folder tab.
pub fn view_container_overview<'a, R: RouteMeta + Clone>(
    container_id: TabId,
    tab_tree: &'a TabTree<R>,
    palette: &'a AppPalette,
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

    if descendants.is_empty() {
        let empty = container(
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
        .boxed();

        return PageLayout::view(toolbar, empty, palette);
    }

    let mut list_col: iced::widget::Column<Element<'_, DefaultViewMessage>> =
        column![].spacing(6).padding(16);

    for (child_id, rel_depth) in descendants {
        let Some(node) = tab_tree.nodes.get(&child_id) else {
            continue;
        };
        let icon = node.kind.default_icon();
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

    PageLayout::view(toolbar, scrollable(list_col).height(Length::Fill).boxed(), palette)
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
