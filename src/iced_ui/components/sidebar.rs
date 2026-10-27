use iced::widget::{
    button, column, container, mouse_area, row, scrollable, text, text_input, tooltip, Container, Id,
    Space,
};
use iced::{Alignment, Element, Length};
use crate::iced_ui::theme::{
    ACCENT, ACCENT_GREEN, BG_CARD, BG_INPUT, BG_SURFACE, BORDER_COLOR, DANGER, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::model::tab::{TabId, TabTree};

pub const TAB_RENAME_INPUT_ID: &str = "tab_rename_input";
pub const SIDEBAR_URL_INPUT_ID: &str = "sidebar_url_input";

/// Formats a tab's display title, truncating with an ellipsis ('…') if it exceeds available sidebar width.
pub fn truncate_tab_title(
    title: &str,
    depth: usize,
    has_prefix: bool,
    has_unread: bool,
    sidebar_width: f32,
) -> (String, bool) {
    let overhead = 54.0
        + (depth as f32 * 12.0)
        + (if has_unread { 34.0 } else { 0.0 })
        + (if has_prefix { 20.0 } else { 0.0 });
    let available_width = (sidebar_width - overhead).max(20.0);
    let max_visible_chars = (available_width / 7.2) as usize;

    let char_count = title.chars().count();
    if char_count > max_visible_chars && max_visible_chars > 3 {
        let keep_chars = max_visible_chars.saturating_sub(1);
        let truncated: String = title.chars().take(keep_chars).collect();
        (format!("{}…", truncated.trim_end()), true)
    } else {
        (title.to_string(), false)
    }
}

/// Determines if a tab's title is cut off given the sidebar width, indentation depth, and unread badge.
pub fn is_tab_title_cut_off(
    title: &str,
    depth: usize,
    has_prefix: bool,
    has_unread: bool,
    sidebar_width: f32,
) -> bool {
    truncate_tab_title(title, depth, has_prefix, has_unread, sidebar_width).1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropPosition {
    Before,
    Into,
    After,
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
    UrlInputChanged(String),
    UrlSubmitted,
    OpenArchives,
    OpenSettings,
    DragStarted(TabId),
    DragOver(DropTarget),
    DragLeave,
    Drop,
    CancelDrag,
    MoveTabUp(TabId),
    MoveTabDown(TabId),
    IncreaseIndent(TabId),
    DecreaseIndent(TabId),
    TabContextMenu(TabId),
    CloseContextMenu,
    CloseTab(TabId),
    StartRename(TabId),
    RenameInputChanged(String),
    RenameSubmitted,
    CancelRename,
}

pub struct Sidebar;

impl Sidebar {
    pub fn view<'a>(
        tab_tree: &'a TabTree,
        url_input: &'a str,
        dragged_tab: Option<TabId>,
        drop_target: Option<DropTarget>,
        context_menu_tab: Option<TabId>,
        renaming_tab: Option<TabId>,
        renaming_title: &'a str,
        width: f32,
    ) -> Element<'a, SidebarMessage> {
        let input_widget = text_input("Open /board/ or URL...", url_input)
            .id(Id::new(SIDEBAR_URL_INPUT_ID))
            .on_input(SidebarMessage::UrlInputChanged)
            .on_submit(SidebarMessage::UrlSubmitted)
            .padding([5, 8])
            .size(12)
            .width(Length::Fill);

        let go_btn = button(text("→").size(12))
            .on_press(SidebarMessage::UrlSubmitted)
            .padding([4, 8])
            .style(|_theme, _status| iced::widget::button::Style {
                background: Some(ACCENT.into()),
                text_color: TEXT_PRIMARY,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let nav_box = row![input_widget, go_btn]
            .spacing(4)
            .align_y(Alignment::Center);

        let archives_btn = button(text("📁 Archives").size(11))
            .on_press(SidebarMessage::OpenArchives)
            .width(Length::FillPortion(1))
            .padding([4, 6])
            .style(|_theme, _status| iced::widget::button::Style {
                background: Some(BG_CARD.into()),
                text_color: TEXT_SECONDARY,
                border: iced::Border {
                    color: BORDER_COLOR,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            });

        let settings_btn = button(text("⚙ Settings").size(11))
            .on_press(SidebarMessage::OpenSettings)
            .width(Length::FillPortion(1))
            .padding([4, 6])
            .style(|_theme, _status| iced::widget::button::Style {
                background: Some(BG_CARD.into()),
                text_color: TEXT_SECONDARY,
                border: iced::Border {
                    color: BORDER_COLOR,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            });

        let top_actions = row![archives_btn, settings_btn]
            .spacing(4)
            .width(Length::Fill);

        let mut tab_list = column![].spacing(3);

        if let Some(dragged_id) = dragged_tab {
            let dragged_title = tab_tree.get_node(dragged_id).map(|n| n.title.as_str()).unwrap_or("tab");
            let cancel_btn = button(text("Cancel ✕").size(10).color(TEXT_PRIMARY))
                .padding([2, 6])
                .style(|_theme, _status| iced::widget::button::Style {
                    background: Some(DANGER.into()),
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
                        .color(ACCENT),
                    Space::new().width(Length::Fill),
                    cancel_btn,
                ]
                .align_y(Alignment::Center),
            )
            .padding([4, 6])
            .style(|_theme| iced::widget::container::Style {
                background: Some(BG_INPUT.into()),
                border: iced::Border {
                    color: ACCENT,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            });

            tab_list = tab_list.push(banner);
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

            let (display_title, is_cut_off) = truncate_tab_title(
                &tab.title,
                tab.depth,
                !prefix.is_empty(),
                tab.total_unread_count > 0,
                width,
            );

            let label = format!("{}{}", prefix, display_title);

            let is_target_before = drop_target == Some(DropTarget { target_id: id, position: DropPosition::Before });
            let is_target_into = drop_target == Some(DropTarget { target_id: id, position: DropPosition::Into });
            let is_target_after = drop_target == Some(DropTarget { target_id: id, position: DropPosition::After });

            if is_dragging && !is_drag_root && !is_drag_child && is_target_before {
                let indicator = mouse_area(
                    container(
                        row![
                            text("───").size(10).color(ACCENT),
                            text(" ▲ Insert before ").size(10).color(ACCENT),
                            text("───").size(10).color(ACCENT),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .padding([2, 4])
                    .center_x(Length::Fill)
                    .style(|_theme| iced::widget::container::Style {
                        background: Some(BG_CARD.into()),
                        border: iced::Border {
                            color: ACCENT,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    }),
                )
                .on_press(SidebarMessage::Drop);
                tab_list = tab_list.push(indicator);
            }

            let tab_btn = button(
                text(label)
                    .size(13)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(if is_active {
                        TEXT_PRIMARY
                    } else if is_drag_child {
                        TEXT_MUTED
                    } else {
                        TEXT_SECONDARY
                    }),
            )
            .on_press(if is_dragging {
                SidebarMessage::Drop
            } else {
                SidebarMessage::TabSelected(id)
            })
            .width(Length::Fill)
            .padding([5, 6])
            .style(move |_theme, status| {
                let bg = if is_drag_root {
                    Some(BG_INPUT.into())
                } else if is_target_into {
                    Some(BG_CARD.into())
                } else if is_active {
                    Some(ACCENT.into())
                } else if matches!(status, iced::widget::button::Status::Hovered) {
                    Some(BG_CARD.into())
                } else {
                    None
                };

                let border = if is_drag_root {
                    iced::Border {
                        color: ACCENT,
                        width: 2.0,
                        radius: 4.0.into(),
                    }
                } else if is_target_into {
                    iced::Border {
                        color: ACCENT,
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

            let mut tab_entry = row![].spacing(2).align_y(Alignment::Center);

            // Ergonomic grab handle on left
            let grab_handle = mouse_area(
                container(text("⠿").size(13).color(if is_drag_root { ACCENT } else { TEXT_MUTED }))
                    .padding([2, 2]),
            )
            .interaction(if is_drag_root {
                iced::mouse::Interaction::Grabbing
            } else {
                iced::mouse::Interaction::Grab
            })
            .on_press(SidebarMessage::DragStarted(id));

            tab_entry = tab_entry.push(grab_handle);

            if tab.depth > 0 {
                tab_entry = tab_entry.push(Space::new().width(Length::Fixed((tab.depth as f32) * 12.0)));
            }

            if is_renaming {
                let rename_input = text_input("Tab title...", renaming_title)
                    .id(Id::new(TAB_RENAME_INPUT_ID))
                    .on_input(SidebarMessage::RenameInputChanged)
                    .on_submit(SidebarMessage::RenameSubmitted)
                    .padding([3, 6])
                    .size(12)
                    .width(Length::Fill);

                let save_btn = button(text("✓").size(11).color(ACCENT_GREEN))
                    .padding([2, 5])
                    .style(|_theme, _status| iced::widget::button::Style {
                        background: Some(BG_INPUT.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .on_press(SidebarMessage::RenameSubmitted);

                let cancel_btn = button(text("✕").size(10).color(DANGER))
                    .padding([2, 5])
                    .style(|_theme, _status| iced::widget::button::Style {
                        background: Some(BG_INPUT.into()),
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

                tab_entry = tab_entry.push(rename_row);
            } else if is_cut_off && !is_dragging {
                let tooltip_box = container(
                    text(tab.title.clone())
                        .size(11)
                        .color(TEXT_PRIMARY),
                )
                .padding([4, 8])
                .style(|_theme| iced::widget::container::Style {
                    background: Some(BG_CARD.into()),
                    border: iced::Border {
                        color: ACCENT,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });

                let tab_with_tooltip = tooltip(tab_btn, tooltip_box, tooltip::Position::Top).gap(4.0);
                tab_entry = tab_entry.push(tab_with_tooltip);
            } else {
                tab_entry = tab_entry.push(tab_btn);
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
                    .color(ACCENT),
                )
                .padding([1, 4])
                .style(|_theme| iced::widget::container::Style {
                    background: Some(BG_INPUT.into()),
                    border: iced::Border {
                        color: ACCENT,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                });
                tab_entry = tab_entry.push(drag_badge);
            } else if is_target_into {
                let nest_badge = container(
                    text("📥 nest into").size(9).color(ACCENT),
                )
                .padding([1, 4])
                .style(|_theme| iced::widget::container::Style {
                    background: Some(BG_INPUT.into()),
                    border: iced::Border {
                        color: ACCENT,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                });
                tab_entry = tab_entry.push(nest_badge);
            } else if !is_dragging && !is_renaming {
                if tab.total_unread_count > 0 {
                    let badge = container(
                        text(format!("+{}", tab.total_unread_count))
                            .size(10)
                            .color(TEXT_PRIMARY),
                    )
                    .padding([2, 5])
                    .style(|_theme| iced::widget::container::Style {
                        background: Some(ACCENT.into()),
                        border: iced::Border {
                            radius: 10.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                    tab_entry = tab_entry.push(badge);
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
                    .into()
            } else if is_renaming {
                tab_entry.into()
            } else {
                mouse_area(tab_entry)
                    .on_right_press(SidebarMessage::TabContextMenu(id))
                    .on_middle_press(SidebarMessage::CloseTab(id))
                    .into()
            };

            tab_list = tab_list.push(entry_element);

            // Right-click Context Menu
            if context_menu_tab == Some(id) {
                let mut menu_items = column![].spacing(2);

                // Rename Tab
                let rename_btn = button(
                    row![
                        text("✏").size(11).color(ACCENT),
                        text("Rename Tab (F2)").size(11).color(TEXT_PRIMARY),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(|_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) {
                        Some(BG_INPUT.into())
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
                        text("▲").size(10).color(if can_up { ACCENT } else { TEXT_MUTED }),
                        text("Move Up").size(11).color(if can_up { TEXT_PRIMARY } else { TEXT_MUTED }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) && can_up {
                        Some(BG_INPUT.into())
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
                        text("▼").size(10).color(if can_down { ACCENT } else { TEXT_MUTED }),
                        text("Move Down").size(11).color(if can_down { TEXT_PRIMARY } else { TEXT_MUTED }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) && can_down {
                        Some(BG_INPUT.into())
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
                        text("⇥").size(11).color(if can_indent { ACCENT } else { TEXT_MUTED }),
                        text("Indent").size(11).color(if can_indent { TEXT_PRIMARY } else { TEXT_MUTED }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) && can_indent {
                        Some(BG_INPUT.into())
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
                        text("⇤").size(11).color(if can_outdent { ACCENT } else { TEXT_MUTED }),
                        text("Outdent").size(11).color(if can_outdent { TEXT_PRIMARY } else { TEXT_MUTED }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) && can_outdent {
                        Some(BG_INPUT.into())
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
                        text("✕").size(10).color(DANGER),
                        text("Close Tab").size(11).color(TEXT_PRIMARY),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(|_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) {
                        Some(BG_INPUT.into())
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
                    .style(|_theme| iced::widget::container::Style {
                        background: Some(BG_CARD.into()),
                        border: iced::Border {
                            color: ACCENT,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    });

                let mut menu_entry = row![].align_y(Alignment::Center);
                if tab.depth > 0 {
                    menu_entry = menu_entry.push(Space::new().width(Length::Fixed((tab.depth as f32) * 12.0 + 16.0)));
                } else {
                    menu_entry = menu_entry.push(Space::new().width(Length::Fixed(16.0)));
                }
                menu_entry = menu_entry.push(menu_container);
                tab_list = tab_list.push(menu_entry);
            }

            if is_dragging && !is_drag_root && !is_drag_child && is_target_after {
                let indicator = mouse_area(
                    container(
                        row![
                            text("───").size(10).color(ACCENT),
                            text(" ▼ Insert after ").size(10).color(ACCENT),
                            text("───").size(10).color(ACCENT),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .padding([2, 4])
                    .center_x(Length::Fill)
                    .style(|_theme| iced::widget::container::Style {
                        background: Some(BG_CARD.into()),
                        border: iced::Border {
                            color: ACCENT,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    }),
                )
                .on_press(SidebarMessage::Drop);
                tab_list = tab_list.push(indicator);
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
                    .color(if is_drop_root { ACCENT } else { TEXT_MUTED }),
                )
                .padding([6, 10])
                .center_x(Length::Fill)
                .style(move |_theme| iced::widget::container::Style {
                    background: if is_drop_root { Some(BG_CARD.into()) } else { None },
                    border: iced::Border {
                        color: if is_drop_root { ACCENT } else { BORDER_COLOR },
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

            tab_list = tab_list.push(root_end_zone);
        }

        let content = column![
            text("OPEN URL OR BOARD").size(10).color(TEXT_MUTED),
            nav_box,
            top_actions,
            Space::new().height(Length::Fixed(6.0)),
            text("TABS").size(10).color(TEXT_MUTED),
            scrollable(tab_list),
        ]
        .spacing(6)
        .padding(8);

        Container::new(content)
            .width(Length::Fixed(width.max(120.0)))
            .height(Length::Fill)
            .style(|_theme| iced::widget::container::Style {
                background: Some(BG_SURFACE.into()),
                border: iced::Border {
                    color: BORDER_COLOR,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                text_color: Some(TEXT_PRIMARY),
                ..Default::default()
            })
            .into()
    }
}
