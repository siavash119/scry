use iced::advanced::widget::text::Ellipsis;
use iced::Widget;
use iced::widget::{
    button, column, container, mouse_area, row, scrollable, text, text_input, tooltip, Container, Id,
    Space,
};
use iced::{Alignment, Element, Length};
use crate::model::tab::TabId;

pub const SIDEBAR_URL_INPUT_ID: &str = "sidebar_url_input";
pub const TAB_RENAME_INPUT_ID: &str = "tab_rename_input";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropPosition {
    Before,
    After,
    Into,
    RootEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DropTarget {
    pub target_id: TabId,
    pub position: DropPosition,
}

#[derive(Debug, Clone)]
pub enum SidebarMessage {
    TabSelected(TabId),
    CloseTab(TabId),
    UrlInputChanged(String),
    UrlSubmitted,
    OpenArchives,
    OpenSettings,
    DragStarted(TabId),
    DragOver(DropTarget),
    DragLeave,
    Drop,
    CancelDrag,
    TabContextMenu(TabId),
    CloseContextMenu,
    StartRename(TabId),
    RenameInputChanged(String),
    RenameSubmitted,
    CancelRename,
    MoveTabUp(TabId),
    MoveTabDown(TabId),
    IncreaseIndent(TabId),
    DecreaseIndent(TabId),
}

pub struct Sidebar;

/// Intelligently truncates tab titles when they exceed available sidebar width,
/// reserving space for tree depth indentation, drag handle, and unread counters.
pub fn truncate_tab_title(
    title: &str,
    depth: usize,
    has_prefix: bool,
    has_unread: bool,
    sidebar_width: f32,
) -> (String, bool) {
    let mut overhead = 68.0;
    overhead += (depth as f32) * 12.0;
    if has_prefix {
        overhead += 28.0;
    }
    if has_unread {
        overhead += 36.0;
    }

    let available_w = (sidebar_width - overhead).max(20.0);
    let avg_char_w = 7.5;
    let max_chars = ((available_w / avg_char_w).floor() as usize).max(3);

    let char_count = title.chars().count();
    if char_count > max_chars {
        let truncated: String = title.chars().take(max_chars.saturating_sub(1)).collect();
        (format!("{}…", truncated), true)
    } else {
        (title.to_string(), false)
    }
}

pub fn is_tab_title_cut_off(
    title: &str,
    depth: usize,
    has_prefix: bool,
    has_unread: bool,
    sidebar_width: f32,
) -> bool {
    truncate_tab_title(title, depth, has_prefix, has_unread, sidebar_width).1
}

impl Sidebar {
    pub fn view<'a>(
        app: &'a crate::gui::app::IcedApp,
        width: f32,
    ) -> Element<'a, SidebarMessage> {
        let tab_tree = &app.tab_tree;
        let url_input = &app.sidebar_url_input;
        let dragged_tab = app.dragged_tab;
        let drop_target = app.drop_target;
        let context_menu_tab = app.context_menu_tab;
        let renaming_tab = app.renaming_tab;
        let renaming_title = &app.renaming_title;
        let palette = &app.active_palette;
        let tab_blink = app.tab_blink.as_ref();
        let p = *palette;
        let input_widget = text_input("Open /board/ or URL...", url_input)
            .id(Id::new(SIDEBAR_URL_INPUT_ID))
            .on_input(SidebarMessage::UrlInputChanged)
            .on_submit(SidebarMessage::UrlSubmitted)
            .padding([5, 8])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let go_btn = button(text("→").size(12))
            .on_press(SidebarMessage::UrlSubmitted)
            .padding([4, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.accent.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let nav_box = row![input_widget, go_btn]
            .spacing(4)
            .align_y(Alignment::Center);

        let archives_btn = button(
            row![text("💾").size(12), text("Archive").size(11)]
                .spacing(4)
                .align_y(Alignment::Center),
        )
        .on_press(SidebarMessage::OpenArchives)
        .width(Length::FillPortion(1))
        .padding([4, 6])
        .style(move |_theme, status| iced::widget::button::Style {
            background: if matches!(status, iced::widget::button::Status::Hovered) {
                Some(p.bg_input.into())
            } else {
                Some(p.bg_card.into())
            },
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });

        let settings_btn = button(
            row![text("⚙").size(12), text("Settings").size(11)]
                .spacing(4)
                .align_y(Alignment::Center),
        )
        .on_press(SidebarMessage::OpenSettings)
        .width(Length::FillPortion(1))
        .padding([4, 6])
        .style(move |_theme, status| iced::widget::button::Style {
            background: if matches!(status, iced::widget::button::Status::Hovered) {
                Some(p.bg_input.into())
            } else {
                Some(p.bg_card.into())
            },
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });

        let top_actions = row![archives_btn, settings_btn]
            .spacing(4)
            .width(Length::Fill);

        let mut tab_list: iced::widget::Column<Element<'_, SidebarMessage>> = column![].spacing(3);

        if let Some(dragged_id) = dragged_tab {
            let dragged_title = tab_tree.get_node(dragged_id).map(|n| n.title.as_str()).unwrap_or("tab");
            let cancel_btn = button(text("Cancel ✕").size(10).color(p.text_primary))
                .padding([2, 6])
                .style(move |_theme, _status| iced::widget::button::Style {
                    background: Some(p.danger.into()),
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .on_press(SidebarMessage::CancelDrag);

            let banner = container(
                row![
                    text(format!("Moving: {}", dragged_title))
                        .size(11)
                        .color(p.accent),
                    Space::new().width(Length::Fill),
                    cancel_btn,
                ]
                .align_y(Alignment::Center),
            )
            .padding([4, 6])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color: p.accent,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            });

            tab_list = tab_list.push(banner.boxed());
        }

        for tab in tab_tree.flatten_visible() {
            let is_active = tab.is_active;
            let id = tab.id;
            let is_drag_root = dragged_tab == Some(id);
            let is_drag_child = dragged_tab.map(|d| tab_tree.is_descendant(d, id)).unwrap_or(false);
            let is_dragging = dragged_tab.is_some();
            let is_renaming = renaming_tab == Some(id);

            let prefix = if tab.is_container {
                if tab.is_collapsed { "📁 ▶ " } else { "📁 ▼ " }
            } else if tab.has_children {
                if tab.is_collapsed { "▶ " } else { "▼ " }
            } else if tab.depth > 0 {
                "↳ "
            } else {
                ""
            };

            let is_cut_off = is_tab_title_cut_off(
                &tab.title,
                tab.depth,
                !prefix.is_empty(),
                tab.total_unread_count > 0 || tab.is_dead,
                width,
            );

            let label = format!("{}{}", prefix, tab.title);

            let is_target_before = drop_target == Some(DropTarget { target_id: id, position: DropPosition::Before });
            let is_target_into = drop_target == Some(DropTarget { target_id: id, position: DropPosition::Into });
            let is_target_after = drop_target == Some(DropTarget { target_id: id, position: DropPosition::After });

            if is_dragging && !is_drag_root && !is_drag_child && is_target_before {
                let indicator = mouse_area(
                    container(
                        row![
                            text("───").size(10).color(p.accent),
                            text(" ▲ Insert before ").size(10).color(p.accent),
                            text("───").size(10).color(p.accent),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .padding([2, 4])
                    .center_x(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_card.into()),
                        border: iced::Border {
                            color: p.accent,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    }),
                )
                .on_press(SidebarMessage::Drop);
                tab_list = tab_list.push(indicator.boxed());
            }

            let is_blinking = tab_blink.map(|b| {
                if b.tab_id == id {
                    let elapsed = b.start_time.elapsed();
                    if elapsed < std::time::Duration::from_millis(700) {
                        (elapsed.as_millis() / 180) % 2 == 0
                    } else {
                        false
                    }
                } else {
                    false
                }
            }).unwrap_or(false);

            let tab_text_color = if is_active {
                p.text_primary
            } else if is_blinking {
                p.accent
            } else if is_drag_child {
                p.text_muted
            } else {
                p.text_secondary
            };

            let tab_btn = button(
                text(label)
                    .size(13)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .ellipsis(Ellipsis::End)
                    .color(tab_text_color),
            )
            .on_press(if is_dragging {
                SidebarMessage::Drop
            } else {
                SidebarMessage::TabSelected(id)
            })
            .width(Length::Fill)
            .padding([5, 6])
            .style(move |_theme, status| {
                let bg = if is_blinking {
                    Some(iced::Color { a: 0.22, ..p.accent }.into())
                } else if is_drag_root {
                    Some(p.bg_input.into())
                } else if is_target_into {
                    Some(p.bg_card.into())
                } else if is_active {
                    Some(p.accent.into())
                } else if matches!(status, iced::widget::button::Status::Hovered) {
                    Some(p.bg_card.into())
                } else {
                    None
                };

                let border = if is_blinking {
                    iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 4.0.into(),
                    }
                } else if is_drag_root || is_target_into {
                    iced::Border {
                        color: p.accent,
                        width: 2.0,
                        radius: 4.0.into(),
                    }
                } else {
                    iced::Border {
                        radius: 4.0.into(),
                        ..Default::default()
                    }
                };

                iced::widget::button::Style {
                    background: bg,
                    border,
                    ..Default::default()
                }
            });

            let mut tab_entry: iced::widget::Row<Element<'_, SidebarMessage>> = row![].spacing(2).align_y(Alignment::Center);

            // Ergonomic grab handle on left
            let grab_handle = mouse_area(
                container(text("⠿").size(13).color(if is_drag_root { p.accent } else { p.text_muted }))
                    .padding([2, 2]),
            )
            .interaction(if is_drag_root {
                iced::mouse::Interaction::Grabbing
            } else {
                iced::mouse::Interaction::Grab
            })
            .on_press(SidebarMessage::DragStarted(id));

            tab_entry = tab_entry.push(grab_handle.boxed());

            if tab.depth > 0 {
                tab_entry = tab_entry.push(Space::new().width(Length::Fixed((tab.depth as f32) * 12.0)).boxed());
            }

            if is_renaming {
                let rename_input = text_input("Tab title...", renaming_title)
                    .id(Id::new(TAB_RENAME_INPUT_ID))
                    .on_input(SidebarMessage::RenameInputChanged)
                    .on_submit(SidebarMessage::RenameSubmitted)
                    .padding([3, 6])
                    .size(12)
                    .width(Length::Fill)
                    .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

                let save_btn = button(text("✓").size(11).color(p.accent_green))
                    .padding([2, 5])
                    .style(move |_theme, _status| iced::widget::button::Style {
                        background: Some(p.bg_input.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .on_press(SidebarMessage::RenameSubmitted);

                let cancel_btn = button(text("✕").size(10).color(p.danger))
                    .padding([2, 5])
                    .style(move |_theme, _status| iced::widget::button::Style {
                        background: Some(p.bg_input.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .on_press(SidebarMessage::CancelRename);

                let rename_row = row![rename_input, save_btn, cancel_btn]
                    .spacing(2)
                    .align_y(Alignment::Center)
                    .width(Length::Fill);

                tab_entry = tab_entry.push(rename_row.boxed());
            } else if is_cut_off && !is_dragging {
                let tooltip_box = container(
                    text(tab.title.clone())
                        .size(11)
                        .color(p.text_primary),
                )
                .padding([4, 8])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_card.into()),
                    border: iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });

                let tab_with_tooltip = tooltip(tab_btn, tooltip_box, tooltip::Position::Top).gap(4.0);
                tab_entry = tab_entry.push(tab_with_tooltip.boxed());
            } else {
                tab_entry = tab_entry.push(tab_btn.boxed());
            }

            if is_drag_root {
                let desc_count = tab_tree.count_descendants(id);
                let drag_badge = container(
                    text(if desc_count > 0 {
                        format!("+{} moving", desc_count)
                    } else {
                        "moving".to_string()
                    })
                    .size(9)
                    .color(p.accent),
                )
                .padding([1, 4])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_input.into()),
                    border: iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                });
                tab_entry = tab_entry.push(drag_badge.boxed());
            } else if is_target_into {
                let nest_badge = container(
                    text("📥 nest into").size(9).color(p.accent),
                )
                .padding([1, 4])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_input.into()),
                    border: iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                });
                tab_entry = tab_entry.push(nest_badge.boxed());
            } else if !is_dragging && !is_renaming {
                if tab.is_dead {
                    let dead_badge = container(
                        text("404")
                            .size(9)
                            .color(p.text_primary),
                    )
                    .padding([2, 5])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.danger.into()),
                        border: iced::Border {
                            radius: 10.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                    tab_entry = tab_entry.push(dead_badge.boxed());
                } else if tab.total_unread_count > 0 {
                    let has_you = tab.total_unread_you_count > 0;
                    let badge_label = if has_you {
                        format!("+{} ({} You)", tab.total_unread_count, tab.total_unread_you_count)
                    } else {
                        format!("+{}", tab.total_unread_count)
                    };
                    let badge_bg = if has_you { p.accent_orange } else { p.accent };
                    let badge = container(
                        text(badge_label)
                            .size(10)
                            .color(p.text_primary),
                    )
                    .padding([2, 5])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(badge_bg.into()),
                        border: iced::Border {
                            radius: 10.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                    tab_entry = tab_entry.push(badge.boxed());
                }
            }

            let entry_element: Element<'a, SidebarMessage> = if is_dragging && !is_drag_root && !is_drag_child {
                mouse_area(tab_entry)
                    .interaction(iced::mouse::Interaction::Grabbing)
                    .on_move(move |point| {
                        let pos = if point.y < 8.0 {
                            DropPosition::Before
                        } else if point.y > 22.0 {
                            DropPosition::After
                        } else {
                            DropPosition::Into
                        };
                        SidebarMessage::DragOver(DropTarget {
                            target_id: id,
                            position: pos,
                        })
                    })
                    .on_press(SidebarMessage::Drop)
                    .boxed()
            } else if is_renaming {
                tab_entry.boxed()
            } else {
                mouse_area(tab_entry)
                    .on_right_press(SidebarMessage::TabContextMenu(id))
                    .on_middle_press(SidebarMessage::CloseTab(id))
                    .boxed()
            };

            tab_list = tab_list.push(entry_element);

            // Right-click Context Menu
            if context_menu_tab == Some(id) {
                let mut menu_items = column![].spacing(2);

                // Rename Tab
                let rename_btn = button(
                    row![
                        text("✏").size(11).color(p.accent),
                        text("Rename Tab").size(11).color(p.text_primary),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) {
                        Some(p.bg_input.into())
                    } else {
                        None
                    },
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .on_press(SidebarMessage::StartRename(id));
                menu_items = menu_items.push(rename_btn);

                // Move Up
                let can_up = tab_tree.can_move_up(id);
                let up_btn = button(
                    row![
                        text("▲").size(10).color(if can_up { p.accent } else { p.text_muted }),
                        text("Move Up").size(11).color(if can_up { p.text_primary } else { p.text_muted }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) && can_up {
                        Some(p.bg_input.into())
                    } else {
                        None
                    },
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                if can_up {
                    menu_items = menu_items.push(up_btn.on_press(SidebarMessage::MoveTabUp(id)));
                } else {
                    menu_items = menu_items.push(up_btn);
                }

                // Move Down
                let can_down = tab_tree.can_move_down(id);
                let down_btn = button(
                    row![
                        text("▼").size(10).color(if can_down { p.accent } else { p.text_muted }),
                        text("Move Down").size(11).color(if can_down { p.text_primary } else { p.text_muted }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) && can_down {
                        Some(p.bg_input.into())
                    } else {
                        None
                    },
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                if can_down {
                    menu_items = menu_items.push(down_btn.on_press(SidebarMessage::MoveTabDown(id)));
                } else {
                    menu_items = menu_items.push(down_btn);
                }

                // Indent
                let can_indent = tab_tree.can_increase_indent(id);
                let indent_btn = button(
                    row![
                        text("⇥").size(11).color(if can_indent { p.accent } else { p.text_muted }),
                        text("Indent").size(11).color(if can_indent { p.text_primary } else { p.text_muted }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) && can_indent {
                        Some(p.bg_input.into())
                    } else {
                        None
                    },
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                if can_indent {
                    menu_items = menu_items.push(indent_btn.on_press(SidebarMessage::IncreaseIndent(id)));
                } else {
                    menu_items = menu_items.push(indent_btn);
                }

                // Outdent
                let can_outdent = tab_tree.can_decrease_indent(id);
                let outdent_btn = button(
                    row![
                        text("⇤").size(11).color(if can_outdent { p.accent } else { p.text_muted }),
                        text("Outdent").size(11).color(if can_outdent { p.text_primary } else { p.text_muted }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) && can_outdent {
                        Some(p.bg_input.into())
                    } else {
                        None
                    },
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                if can_outdent {
                    menu_items = menu_items.push(outdent_btn.on_press(SidebarMessage::DecreaseIndent(id)));
                } else {
                    menu_items = menu_items.push(outdent_btn);
                }

                // Close Tab
                let close_btn = button(
                    row![
                        text("✕").size(10).color(p.danger),
                        text("Close Tab").size(11).color(p.text_primary),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) {
                        Some(p.bg_input.into())
                    } else {
                        None
                    },
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .on_press(SidebarMessage::CloseTab(id));
                menu_items = menu_items.push(close_btn);

                let menu_container = container(menu_items.padding(4))
                    .width(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_card.into()),
                        border: iced::Border {
                            color: p.accent,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    });

                let mut menu_entry: iced::widget::Row<Element<'_, SidebarMessage>> = row![].align_y(Alignment::Center);
                if tab.depth > 0 {
                    menu_entry = menu_entry.push(Space::new().width(Length::Fixed((tab.depth as f32) * 12.0 + 16.0)).boxed());
                } else {
                    menu_entry = menu_entry.push(Space::new().width(Length::Fixed(16.0)).boxed());
                }
                menu_entry = menu_entry.push(menu_container.boxed());
                tab_list = tab_list.push(menu_entry.boxed());
            }

            if is_dragging && !is_drag_root && !is_drag_child && is_target_after {
                let indicator = mouse_area(
                    container(
                        row![
                            text("───").size(10).color(p.accent),
                            text(" ▼ Insert after ").size(10).color(p.accent),
                            text("───").size(10).color(p.accent),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .padding([2, 4])
                    .center_x(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_card.into()),
                        border: iced::Border {
                            color: p.accent,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    }),
                )
                .on_press(SidebarMessage::Drop);
                tab_list = tab_list.push(indicator.boxed());
            }
        }

        if let Some(dragged_id) = dragged_tab {
            let is_drop_root = drop_target.map(|d| d.position == DropPosition::RootEnd).unwrap_or(false);
            let root_end_zone = mouse_area(
                container(
                    text(if is_drop_root {
                        "📥 Drop to move to end of root tabs"
                    } else {
                        "── Move to end of root tabs ──"
                    })
                    .size(11)
                    .color(if is_drop_root { p.accent } else { p.text_muted }),
                )
                .padding([6, 10])
                .center_x(Length::Fill)
                .style(move |_theme| iced::widget::container::Style {
                    background: if is_drop_root { Some(p.bg_card.into()) } else { None },
                    border: iced::Border {
                        color: if is_drop_root { p.accent } else { p.border_color },
                        width: if is_drop_root { 2.0 } else { 1.0 },
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }),
            )
            .interaction(iced::mouse::Interaction::Grabbing)
            .on_enter(SidebarMessage::DragOver(DropTarget {
                target_id: dragged_id,
                position: DropPosition::RootEnd,
            }))
            .on_press(SidebarMessage::Drop);

            tab_list = tab_list.push(root_end_zone.boxed());
        }

        let content = column![
            nav_box,
            top_actions,
            Space::new().height(Length::Fixed(6.0)),
            text("TABS").size(10).color(p.text_muted),
            scrollable(tab_list),
        ]
        .spacing(6)
        .padding(8);

        Container::new(content)
            .width(Length::Fixed(width.max(120.0)))
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_surface.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                text_color: Some(p.text_primary),
                ..Default::default()
            })
            .boxed()
    }
}
