use iced::advanced::widget::text::Ellipsis;
use iced::widget::{
    button, column, container, mouse_area, row, scrollable, text, text_input, tooltip, Container,
    Id, Space,
};
use iced::{Alignment, Element, Length, Widget};

use bough_core::{RouteMeta, TabId, TabTree};
use crate::theme::{text_input_style, AppPalette};
use crate::toolbar::{toolbar_button_style, toolbar_disabled_button_style};

pub const SIDEBAR_URL_INPUT_ID: &str = "sidebar_url_input";
pub const TAB_RENAME_INPUT_ID: &str = "tab_rename_input";

pub fn sidebar_url_input_id(window_id: Option<iced::window::Id>) -> Id {
    match window_id {
        Some(wid) => Id::from(format!("{SIDEBAR_URL_INPUT_ID}_{wid}")),
        None => Id::new(SIDEBAR_URL_INPUT_ID),
    }
}

pub fn tab_rename_input_id(window_id: Option<iced::window::Id>) -> Id {
    match window_id {
        Some(wid) => Id::from(format!("{TAB_RENAME_INPUT_ID}_{wid}")),
        None => Id::new(TAB_RENAME_INPUT_ID),
    }
}

const NAV_BOX_HEIGHT: f32 = 28.0;
const TOP_ACTIONS_HEIGHT: f32 = 24.0;
const TABS_HEADER_HEIGHT: f32 = 14.0;
const DRAG_TAB_BAR_HEIGHT: f32 = 2.0;
const DRAG_TAB_ROW_HEIGHT: f32 = 26.0;
const TAB_LIST_SPACING: f32 = 3.0;
const DRAG_TAB_STRIDE: f32 = DRAG_TAB_BAR_HEIGHT * 2.0 + DRAG_TAB_ROW_HEIGHT + TAB_LIST_SPACING;
const DRAG_BEFORE_CUTOFF: f32 = 9.0;
const DRAG_AFTER_CUTOFF: f32 = 21.0;
const DRAG_TABS_START_Y: f32 =
    8.0 + NAV_BOX_HEIGHT + 6.0 + TOP_ACTIONS_HEIGHT + 6.0 + 6.0 + 6.0 + TABS_HEADER_HEIGHT + 6.0;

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
pub struct TabBlinkState {
    pub tab_id: TabId,
    pub start_time: std::time::Instant,
}

/// Host-supplied button descriptor for the sidebar's top action row.
#[derive(Debug, Clone)]
pub struct SidebarActionSpec<A> {
    pub icon: String,
    pub label: String,
    pub is_active: bool,
    pub action: A,
}

/// Ordered button slot in the sidebar's top action row (alongside `🕓 History`).
#[derive(Debug, Clone)]
pub enum SidebarHeaderButton<A> {
    Host(SidebarActionSpec<A>),
    HistoryToggle,
}

#[derive(Debug, Clone)]
pub enum SidebarMessage<A = ()> {
    NavigateBack,
    NavigateForward,
    TabSelected(TabId),
    CloseTab(TabId),
    CloseChildTabs(TabId),
    CloseSubtreeDeadTabs(TabId),
    UrlInputChanged(String),
    UrlSubmitted,
    HeaderAction(A),
    ToggleHistory,
    NewPrivateTab(Option<TabId>),
    NewPrivateWindow,
    ReopenClosedTab(usize),
    DeleteClosedTab(usize),
    ClearClosedTabs,
    ReopenClosedWindow(usize),
    DeleteClosedWindow(usize),
    ClearClosedWindows,
    ClearAllHistory,
    MoveTabToNewWindow(TabId),
    TabPressed(TabId),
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

pub struct SidebarViewParams<'a, R, A = ()> {
    pub window_id: Option<iced::window::Id>,
    pub tab_tree: &'a TabTree<R>,
    pub closed_history: bough_core::ClosedHistorySlice<'a, R>,
    pub url_input: &'a str,
    pub url_placeholder: &'a str,
    pub header_buttons: Vec<SidebarHeaderButton<A>>,
    pub dragged_tab: Option<TabId>,
    pub drop_target: Option<DropTarget>,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: &'a str,
    pub is_history_open: bool,
    pub smooth_wheel_scrolling: bool,
    pub ui_font_size: u16,
    pub tab_font_size: u16,
    pub palette: AppPalette,
    pub tab_blink: Option<&'a TabBlinkState>,
}

pub struct Sidebar;

/// Intelligently truncates tab titles when they exceed available sidebar width,
/// reserving space for tree depth indentation, prefix icons, and badge counters.
pub fn truncate_tab_title(
    title: &str,
    depth: usize,
    has_prefix: bool,
    has_badge: bool,
    sidebar_width: f32,
) -> (String, bool) {
    let mut overhead = 68.0;
    overhead += (depth as f32) * 12.0;
    if has_prefix {
        overhead += 28.0;
    }
    if has_badge {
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
    has_badge: bool,
    sidebar_width: f32,
) -> bool {
    truncate_tab_title(title, depth, has_prefix, has_badge, sidebar_width).1
}

impl Sidebar {
    pub fn hit_test_drop_target<R: RouteMeta + Clone>(
        tab_tree: &TabTree<R>,
        dragged_id: TabId,
        cursor_y: f32,
    ) -> Option<DropTarget> {
        let visible = tab_tree.flatten_visible();
        let valid_targets: Vec<TabId> = visible
            .iter()
            .map(|t| t.id)
            .filter(|&id| id != dragged_id)
            .collect();
        if valid_targets.is_empty() {
            return if tab_tree.nodes.contains_key(&dragged_id) {
                None
            } else {
                Some(DropTarget {
                    target_id: dragged_id,
                    position: DropPosition::RootEnd,
                })
            };
        }

        if cursor_y < DRAG_TABS_START_Y {
            return Some(DropTarget {
                target_id: valid_targets[0],
                position: DropPosition::Before,
            });
        }

        let total_tabs_h = (visible.len() as f32) * DRAG_TAB_STRIDE;
        if cursor_y >= DRAG_TABS_START_Y + total_tabs_h {
            return Some(DropTarget {
                target_id: dragged_id,
                position: DropPosition::RootEnd,
            });
        }

        let rel_y = (cursor_y - DRAG_TABS_START_Y).max(0.0);
        let idx = ((rel_y / DRAG_TAB_STRIDE).floor() as usize).min(visible.len().saturating_sub(1));
        let tab = &visible[idx];
        if tab.id == dragged_id {
            return None;
        }
        let in_row_y = rel_y - (idx as f32) * DRAG_TAB_STRIDE;
        let position = if in_row_y < DRAG_BEFORE_CUTOFF {
            DropPosition::Before
        } else if in_row_y > DRAG_AFTER_CUTOFF {
            DropPosition::After
        } else {
            DropPosition::Into
        };
        Some(DropTarget {
            target_id: tab.id,
            position,
        })
    }

    pub fn view_for_window<'a, R, A>(
        params: SidebarViewParams<'a, R, A>,
        width: f32,
    ) -> Element<'a, SidebarMessage<A>>
    where
        R: RouteMeta + Clone,
        A: Clone + 'a,
    {
        let window_id = params.window_id;
        let tab_tree = params.tab_tree;
        let closed_history = params.closed_history;
        let url_input = params.url_input;
        let ui_pt = f32::from(bough_core::normalize_ui_font_size(params.ui_font_size));
        let ui_small_pt = (ui_pt - 2.0).max(8.0);
        let tab_pt = f32::from(bough_core::normalize_tab_font_size(params.tab_font_size));
        let dragged_tab = params.dragged_tab;
        let drop_target = params.drop_target;
        let context_menu_tab = params.context_menu_tab;
        let renaming_tab = params.renaming_tab;
        let renaming_title = params.renaming_title;
        let is_history_open = params.is_history_open;
        let smooth_wheel_scrolling = params.smooth_wheel_scrolling;
        let p = params.palette;
        let tab_blink = params.tab_blink;

        let can_go_back = tab_tree
            .active_tab_id
            .is_some_and(|id| tab_tree.can_go_back(id));
        let can_go_forward = tab_tree
            .active_tab_id
            .is_some_and(|id| tab_tree.can_go_forward(id));

        let back_btn_base = button(text("◀").size(10))
            .padding([4, 6])
            .style(move |_theme, status| {
                if can_go_back {
                    toolbar_button_style(&p, status)
                } else {
                    toolbar_disabled_button_style(&p)
                }
            });
        let back_btn = if can_go_back {
            back_btn_base.on_press(SidebarMessage::NavigateBack)
        } else {
            back_btn_base
        };

        let fwd_btn_base = button(text("▶").size(10))
            .padding([4, 6])
            .style(move |_theme, status| {
                if can_go_forward {
                    toolbar_button_style(&p, status)
                } else {
                    toolbar_disabled_button_style(&p)
                }
            });
        let fwd_btn = if can_go_forward {
            fwd_btn_base.on_press(SidebarMessage::NavigateForward)
        } else {
            fwd_btn_base
        };

        let input_widget = text_input(params.url_placeholder, url_input)
            .id(sidebar_url_input_id(window_id))
            .on_input(SidebarMessage::UrlInputChanged)
            .on_submit(SidebarMessage::UrlSubmitted)
            .padding([5, 8])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status));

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

        let nav_box = row![back_btn, fwd_btn, input_widget, go_btn]
            .spacing(4)
            .height(Length::Fixed(NAV_BOX_HEIGHT))
            .align_y(Alignment::Center);

        let default_buttons = [SidebarHeaderButton::HistoryToggle];
        let buttons_slice = if params.header_buttons.is_empty() {
            &default_buttons[..]
        } else {
            params.header_buttons.as_slice()
        };

        let mut top_actions: iced::widget::Row<Element<'_, SidebarMessage<A>>> =
            row![].spacing(4).width(Length::Fill);

        for slot in buttons_slice {
            match slot {
                SidebarHeaderButton::Host(spec) => {
                    let is_active = spec.is_active;
                    let btn = button(
                        row![
                            text(spec.icon.clone())
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                            text(spec.label.clone())
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                        ]
                        .spacing(3)
                        .align_y(Alignment::Center),
                    )
                    .on_press(SidebarMessage::HeaderAction(spec.action.clone()))
                    .padding([4, 6])
                    .style(move |_theme, status| iced::widget::button::Style {
                        background: if is_active {
                            Some(p.accent.into())
                        } else if matches!(status, iced::widget::button::Status::Hovered) {
                            Some(p.bg_input.into())
                        } else {
                            Some(p.bg_card.into())
                        },
                        text_color: p.text_primary,
                        border: iced::Border {
                            color: if is_active { p.accent } else { p.border_color },
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    });
                    top_actions = top_actions.push(btn.boxed());
                }
                SidebarHeaderButton::HistoryToggle => {
                    let history_btn = button(
                        row![
                            text("🕓")
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                            text("History")
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                        ]
                        .spacing(3)
                        .align_y(Alignment::Center),
                    )
                    .on_press(SidebarMessage::ToggleHistory)
                    .padding([4, 6])
                    .style(move |_theme, status| iced::widget::button::Style {
                        background: if is_history_open {
                            Some(p.accent.into())
                        } else if matches!(status, iced::widget::button::Status::Hovered) {
                            Some(p.bg_input.into())
                        } else {
                            Some(p.bg_card.into())
                        },
                        text_color: p.text_primary,
                        border: iced::Border {
                            color: if is_history_open {
                                p.accent
                            } else {
                                p.border_color
                            },
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    });
                    top_actions = top_actions.push(history_btn.boxed());
                }
            }
        }

        let mut tab_list: iced::widget::Column<Element<'_, SidebarMessage<A>>> =
            column![].spacing(TAB_LIST_SPACING);

        let is_targeting_own_descendant =
            dragged_tab.zip(drop_target).is_some_and(|(d, dt)| {
                dt.position != DropPosition::RootEnd && tab_tree.is_descendant(d, dt.target_id)
            });

        for tab in tab_tree.flatten_visible() {
            let is_active = tab.is_active;
            let id = tab.id;
            let is_drag_root = dragged_tab == Some(id);
            let is_drag_child = !is_targeting_own_descendant
                && dragged_tab
                    .map(|d| tab_tree.is_descendant(d, id))
                    .unwrap_or(false);
            let is_dragging = dragged_tab.is_some();
            let is_renaming = renaming_tab == Some(id);

            let tree_prefix = if tab.is_container {
                if tab.is_collapsed {
                    "📁 ▶ "
                } else {
                    "📁 ▼ "
                }
            } else if tab.has_children {
                if tab.is_collapsed {
                    "▶ "
                } else {
                    "▼ "
                }
            } else if tab.depth > 0 {
                "↳ "
            } else {
                ""
            };
            let prefix = if tab.is_private {
                format!("{}🕶️ ", tree_prefix)
            } else {
                tree_prefix.to_string()
            };

            let has_badge = tab.total_primary_count > 0 || tab.badge.alert_label.is_some();
            let is_cut_off = is_tab_title_cut_off(
                &tab.title,
                tab.depth,
                !prefix.is_empty(),
                has_badge,
                width,
            );

            let label = format!("{}{}", prefix, tab.title);

            let is_target_before = drop_target
                == Some(DropTarget {
                    target_id: id,
                    position: DropPosition::Before,
                });
            let is_target_into = drop_target
                == Some(DropTarget {
                    target_id: id,
                    position: DropPosition::Into,
                });
            let is_target_after = drop_target
                == Some(DropTarget {
                    target_id: id,
                    position: DropPosition::After,
                });

            let is_blinking = tab_blink
                .map(|b| {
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
                })
                .unwrap_or(false);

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
                    .size(tab_pt)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .ellipsis(Ellipsis::End)
                    .color(tab_text_color),
            )
            .width(Length::Fill)
            .padding([5, 6])
            .style(move |_theme, status| {
                let bg = if is_blinking {
                    Some(iced::Color { a: 0.22, ..p.accent }.into())
                } else if is_drag_root {
                    Some(p.bg_input.into())
                } else if is_target_into {
                    Some(p.bg_card.into())
                } else if is_target_before || is_target_after {
                    Some(iced::Color { a: 0.14, ..p.accent }.into())
                } else if is_active {
                    Some(p.accent.into())
                } else if matches!(status, iced::widget::button::Status::Hovered) {
                    Some(p.bg_card.into())
                } else {
                    None
                };

                let border = if is_blinking || is_target_before || is_target_after {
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

            let mut tab_entry: iced::widget::Row<Element<'_, SidebarMessage<A>>> = row![]
                .spacing(2)
                .height(Length::Fixed(DRAG_TAB_ROW_HEIGHT))
                .align_y(Alignment::Center);

            if tab.depth > 0 {
                tab_entry = tab_entry
                    .push(Space::new().width(Length::Fixed((tab.depth as f32) * 12.0)).boxed());
            }

            if is_renaming {
                let rename_input = text_input("Tab title...", renaming_title)
                    .id(tab_rename_input_id(window_id))
                    .on_input(SidebarMessage::RenameInputChanged)
                    .on_submit(SidebarMessage::RenameSubmitted)
                    .padding([3, 6])
                    .size(tab_pt)
                    .width(Length::Fill)
                    .style(move |_theme, status| text_input_style(&p, status));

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

                let tab_with_tooltip =
                    tooltip(tab_btn, tooltip_box, tooltip::Position::Top).gap(4.0);
                tab_entry = tab_entry.push(tab_with_tooltip.boxed());
            } else {
                tab_entry = tab_entry.push(tab_btn.boxed());
            }

            if is_drag_root {
                let desc_count = if is_targeting_own_descendant {
                    0
                } else {
                    tab_tree.count_descendants(id)
                };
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
            } else if is_target_before || is_target_into || is_target_after {
                let badge_text = if is_target_before {
                    "▲ before"
                } else if is_target_after {
                    "▼ after"
                } else {
                    "📥 nest into"
                };
                let placement_badge = container(text(badge_text).size(9).color(p.accent))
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
                tab_entry = tab_entry.push(placement_badge.boxed());
            } else if !is_dragging && !is_renaming {
                if let Some(alert) = &tab.badge.alert_label {
                    let alert_badge = container(
                        text(alert.clone())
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
                    tab_entry = tab_entry.push(alert_badge.boxed());
                } else if tab.total_primary_count > 0 {
                    let has_hl = tab.total_highlight_count > 0;
                    let badge_label = if has_hl {
                        let hl_lbl = tab.effective_highlight_label.as_deref().unwrap_or("You");
                        format!(
                            "+{} ({} {})",
                            tab.total_primary_count, tab.total_highlight_count, hl_lbl
                        )
                    } else {
                        format!("+{}", tab.total_primary_count)
                    };
                    let badge_bg = if has_hl { p.accent_orange } else { p.accent };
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

            let indent_px = (tab.depth as f32) * 12.0;
            let make_drop_line = |active: bool| {
                let line = container(
                    Space::new()
                        .width(Length::Fill)
                        .height(Length::Fixed(DRAG_TAB_BAR_HEIGHT)),
                )
                .width(Length::Fill)
                .height(Length::Fixed(DRAG_TAB_BAR_HEIGHT))
                .style(move |_theme| iced::widget::container::Style {
                    background: if active {
                        Some(p.accent.into())
                    } else {
                        None
                    },
                    border: iced::Border {
                        radius: 1.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                row![
                    Space::new()
                        .width(Length::Fixed(indent_px))
                        .height(Length::Fixed(DRAG_TAB_BAR_HEIGHT)),
                    line,
                ]
                .height(Length::Fixed(DRAG_TAB_BAR_HEIGHT))
                .width(Length::Fill)
            };

            let entry_element: Element<'a, SidebarMessage<A>> = if is_dragging && !is_drag_root {
                let item_col = column![
                    make_drop_line(is_target_before).boxed(),
                    tab_entry.boxed(),
                    make_drop_line(is_target_after).boxed(),
                ]
                .spacing(0)
                .width(Length::Fill);

                mouse_area(item_col)
                    .interaction(iced::mouse::Interaction::Grabbing)
                    .on_move(move |point| {
                        let pos = if point.y < DRAG_BEFORE_CUTOFF {
                            DropPosition::Before
                        } else if point.y > DRAG_AFTER_CUTOFF {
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
                    .on_release(SidebarMessage::Drop)
                    .boxed()
            } else if is_dragging {
                let item_col = column![
                    make_drop_line(false).boxed(),
                    tab_entry.boxed(),
                    make_drop_line(false).boxed(),
                ]
                .spacing(0)
                .width(Length::Fill);

                mouse_area(item_col)
                    .interaction(iced::mouse::Interaction::Grabbing)
                    .on_enter(SidebarMessage::DragLeave)
                    .on_move(|_| SidebarMessage::DragLeave)
                    .on_release(SidebarMessage::Drop)
                    .boxed()
            } else if is_renaming {
                tab_entry.boxed()
            } else {
                mouse_area(tab_entry)
                    .interaction(iced::mouse::Interaction::Pointer)
                    .on_press(SidebarMessage::TabPressed(id))
                    .on_release(SidebarMessage::Drop)
                    .on_right_press(SidebarMessage::TabContextMenu(id))
                    .on_middle_press(SidebarMessage::CloseTab(id))
                    .boxed()
            };

            tab_list = tab_list.push(entry_element);

            if context_menu_tab == Some(id) {
                let mut menu_items = column![].spacing(2);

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

                let can_up = tab_tree.can_move_up(id);
                let up_btn = button(
                    row![
                        text("▲")
                            .size(10)
                            .color(if can_up { p.accent } else { p.text_muted }),
                        text("Move Up").size(11).color(if can_up {
                            p.text_primary
                        } else {
                            p.text_muted
                        }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered) && can_up
                    {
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

                let can_down = tab_tree.can_move_down(id);
                let down_btn = button(
                    row![
                        text("▼")
                            .size(10)
                            .color(if can_down { p.accent } else { p.text_muted }),
                        text("Move Down").size(11).color(if can_down {
                            p.text_primary
                        } else {
                            p.text_muted
                        }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered)
                        && can_down
                    {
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
                    menu_items =
                        menu_items.push(down_btn.on_press(SidebarMessage::MoveTabDown(id)));
                } else {
                    menu_items = menu_items.push(down_btn);
                }

                let can_indent = tab_tree.can_increase_indent(id);
                let indent_btn = button(
                    row![
                        text("⇥")
                            .size(11)
                            .color(if can_indent { p.accent } else { p.text_muted }),
                        text("Indent").size(11).color(if can_indent {
                            p.text_primary
                        } else {
                            p.text_muted
                        }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered)
                        && can_indent
                    {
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
                    menu_items =
                        menu_items.push(indent_btn.on_press(SidebarMessage::IncreaseIndent(id)));
                } else {
                    menu_items = menu_items.push(indent_btn);
                }

                let can_outdent = tab_tree.can_decrease_indent(id);
                let outdent_btn = button(
                    row![
                        text("⇤")
                            .size(11)
                            .color(if can_outdent { p.accent } else { p.text_muted }),
                        text("Outdent").size(11).color(if can_outdent {
                            p.text_primary
                        } else {
                            p.text_muted
                        }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered)
                        && can_outdent
                    {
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
                    menu_items =
                        menu_items.push(outdent_btn.on_press(SidebarMessage::DecreaseIndent(id)));
                } else {
                    menu_items = menu_items.push(outdent_btn);
                }

                let new_priv_tab_btn = button(
                    row![
                        text("🕶️").size(11).color(p.accent),
                        text("New Private Tab").size(11).color(p.text_primary),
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
                .on_press(SidebarMessage::NewPrivateTab(Some(id)));
                menu_items = menu_items.push(new_priv_tab_btn);

                let new_priv_win_btn = button(
                    row![
                        text("🕶️").size(11).color(p.accent),
                        text("New Private Window").size(11).color(p.text_primary),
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
                .on_press(SidebarMessage::NewPrivateWindow);
                menu_items = menu_items.push(new_priv_win_btn);

                let can_move_win = tab_tree.can_move_to_new_window(id);
                let move_win_btn = button(
                    row![
                        text("↗")
                            .size(11)
                            .color(if can_move_win { p.accent } else { p.text_muted }),
                        text("Move to New Window").size(11).color(if can_move_win {
                            p.text_primary
                        } else {
                            p.text_muted
                        }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered)
                        && can_move_win
                    {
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
                if can_move_win {
                    menu_items = menu_items
                        .push(move_win_btn.on_press(SidebarMessage::MoveTabToNewWindow(id)));
                } else {
                    menu_items = menu_items.push(move_win_btn);
                }

                let can_close_children = tab.has_children;
                let close_children_btn = button(
                    row![
                        text("✕")
                            .size(10)
                            .color(if can_close_children {
                                p.danger
                            } else {
                                p.text_muted
                            }),
                        text("Close Child Tabs").size(11).color(if can_close_children {
                            p.text_primary
                        } else {
                            p.text_muted
                        }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered)
                        && can_close_children
                    {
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
                if can_close_children {
                    menu_items = menu_items
                        .push(close_children_btn.on_press(SidebarMessage::CloseChildTabs(id)));
                } else {
                    menu_items = menu_items.push(close_children_btn);
                }

                let can_close_dead = tab.has_dead_in_subtree;
                let close_dead_btn = button(
                    row![
                        text("✕")
                            .size(10)
                            .color(if can_close_dead {
                                p.danger
                            } else {
                                p.text_muted
                            }),
                        text("Close 404'd Threads").size(11).color(if can_close_dead {
                            p.text_primary
                        } else {
                            p.text_muted
                        }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([4, 8])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if matches!(status, iced::widget::button::Status::Hovered)
                        && can_close_dead
                    {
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
                if can_close_dead {
                    menu_items = menu_items
                        .push(close_dead_btn.on_press(SidebarMessage::CloseSubtreeDeadTabs(id)));
                } else {
                    menu_items = menu_items.push(close_dead_btn);
                }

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

                let mut menu_entry: iced::widget::Row<Element<'_, SidebarMessage<A>>> =
                    row![].align_y(Alignment::Center);
                if tab.depth > 0 {
                    menu_entry = menu_entry.push(
                        Space::new()
                            .width(Length::Fixed((tab.depth as f32) * 12.0))
                            .boxed(),
                    );
                }
                menu_entry = menu_entry.push(menu_container.boxed());
                tab_list = tab_list.push(menu_entry.boxed());
            }
        }

        if let Some(dragged_id) = dragged_tab {
            let is_drop_root = drop_target
                .map(|d| d.position == DropPosition::RootEnd)
                .unwrap_or(false);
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
                    background: if is_drop_root {
                        Some(p.bg_card.into())
                    } else {
                        None
                    },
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
            .on_move(move |_point| {
                SidebarMessage::DragOver(DropTarget {
                    target_id: dragged_id,
                    position: DropPosition::RootEnd,
                })
            })
            .on_press(SidebarMessage::Drop)
            .on_release(SidebarMessage::Drop);

            tab_list = tab_list.push(root_end_zone.boxed());
        }

        let top_actions_wrapped = top_actions.wrap().vertical_spacing(4);
        let mut content: iced::widget::Column<Element<'_, SidebarMessage<A>>> =
            column![nav_box.boxed(), top_actions_wrapped.boxed()]
                .spacing(6)
                .padding(8);

        if is_history_open {
            let closed_tabs = closed_history.tabs;
            let closed_windows = closed_history.windows;
            let hist_header = if closed_history.is_private_scope {
                "🕶️ RECENTLY CLOSED PRIVATE"
            } else {
                "RECENTLY CLOSED"
            };
            let mut hist_col: iced::widget::Column<Element<'_, SidebarMessage<A>>> =
                column![].spacing(4);

            let mut header_row = row![
                text(hist_header).size(10).color(p.accent),
                Space::new().width(Length::Fill),
            ]
            .spacing(4)
            .align_y(Alignment::Center);

            if !closed_tabs.is_empty() || !closed_windows.is_empty() {
                let clear_all_btn = button(text("Clear All").size(10).color(p.danger))
                    .padding([1, 5])
                    .style(move |_theme, _status| iced::widget::button::Style {
                        background: Some(p.bg_input.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .on_press(SidebarMessage::ClearAllHistory);
                header_row = header_row.push(clear_all_btn.boxed());
            }

            let close_hist_btn = button(text("✕").size(10).color(p.text_muted))
                .padding([1, 5])
                .style(move |_theme, _status| iced::widget::button::Style {
                    background: None,
                    ..Default::default()
                })
                .on_press(SidebarMessage::ToggleHistory);
            header_row = header_row.push(close_hist_btn.boxed());
            hist_col = hist_col.push(header_row.boxed());

            if closed_tabs.is_empty() && closed_windows.is_empty() {
                hist_col = hist_col.push(
                    text("No recently closed tabs or windows")
                        .size(11)
                        .color(p.text_muted)
                        .boxed(),
                );
            } else {
                if !closed_windows.is_empty() {
                    let clear_win_btn = button(text("Clear").size(9).color(p.text_muted))
                        .padding([1, 4])
                        .style(move |_theme, _status| iced::widget::button::Style {
                            background: Some(p.bg_input.into()),
                            border: iced::Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .on_press(SidebarMessage::ClearClosedWindows);
                    hist_col = hist_col.push(
                        row![
                            text("Windows").size(10).color(p.text_secondary),
                            Space::new().width(Length::Fill),
                            clear_win_btn,
                        ]
                        .align_y(Alignment::Center)
                        .boxed(),
                    );

                    for (idx, entry) in closed_windows.iter().enumerate().rev().take(15) {
                        let label = format!("🪟 {}", entry.display_title());
                        let open_btn = button(
                            text(label)
                                .size(11)
                                .wrapping(iced::widget::text::Wrapping::None)
                                .ellipsis(Ellipsis::End)
                                .color(p.text_primary),
                        )
                        .width(Length::Fill)
                        .padding([3, 6])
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
                        .on_press(SidebarMessage::ReopenClosedWindow(idx));

                        let del_btn = button(text("✕").size(10).color(p.danger))
                            .padding([2, 5])
                            .style(move |_theme, _status| iced::widget::button::Style {
                                background: None,
                                ..Default::default()
                            })
                            .on_press(SidebarMessage::DeleteClosedWindow(idx));

                        hist_col = hist_col.push(
                            row![open_btn, del_btn]
                                .spacing(2)
                                .align_y(Alignment::Center)
                                .boxed(),
                        );
                    }
                }

                if !closed_tabs.is_empty() {
                    let clear_tabs_btn = button(text("Clear").size(9).color(p.text_muted))
                        .padding([1, 4])
                        .style(move |_theme, _status| iced::widget::button::Style {
                            background: Some(p.bg_input.into()),
                            border: iced::Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .on_press(SidebarMessage::ClearClosedTabs);
                    hist_col = hist_col.push(
                        row![
                            text("Tabs").size(10).color(p.text_secondary),
                            Space::new().width(Length::Fill),
                            clear_tabs_btn,
                        ]
                        .align_y(Alignment::Center)
                        .boxed(),
                    );

                    for (idx, entry) in closed_tabs.iter().enumerate().rev().take(25) {
                        let icon = entry
                            .subtree
                            .root_node()
                            .map(|n| n.kind.default_icon())
                            .unwrap_or("📄");
                        let desc = entry.descendant_count();
                        let label = if desc > 0 {
                            format!("{} {} (+{})", icon, entry.title(), desc)
                        } else {
                            format!("{} {}", icon, entry.title())
                        };
                        let open_btn = button(
                            text(label)
                                .size(11)
                                .wrapping(iced::widget::text::Wrapping::None)
                                .ellipsis(Ellipsis::End)
                                .color(p.text_primary),
                        )
                        .width(Length::Fill)
                        .padding([3, 6])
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
                        .on_press(SidebarMessage::ReopenClosedTab(idx));

                        let del_btn = button(text("✕").size(10).color(p.danger))
                            .padding([2, 5])
                            .style(move |_theme, _status| iced::widget::button::Style {
                                background: None,
                                ..Default::default()
                            })
                            .on_press(SidebarMessage::DeleteClosedTab(idx));

                        hist_col = hist_col.push(
                            row![open_btn, del_btn]
                                .spacing(2)
                                .align_y(Alignment::Center)
                                .boxed(),
                        );
                    }
                }
            }

            let hist_panel = container(
                scrollable(hist_col)
                    .auto_scroll(true)
                    .smooth_scroll(smooth_wheel_scrolling)
                    .height(Length::Shrink),
            )
                .height(Length::Shrink)
                .width(Length::Fill)
                .padding(6)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_card.into()),
                    border: iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });
            content = content.push(hist_panel.boxed());
        }

        let tabs_header_label = if tab_tree.is_private_window {
            "🕶️ TABS [PRIVATE]"
        } else {
            "TABS"
        };
        content = content
            .push(Space::new().height(Length::Fixed(6.0)).boxed())
            .push(
                container(text(tabs_header_label).size(10).color(p.text_muted))
                    .height(Length::Fixed(TABS_HEADER_HEIGHT))
                    .align_y(Alignment::Center)
                    .boxed(),
            )
            .push(
                scrollable(tab_list)
                    .auto_scroll(true)
                    .smooth_scroll(smooth_wheel_scrolling)
                    .boxed(),
            );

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Tree;
    use iced::advanced::Widget as _;
    use iced::Size;

    #[derive(Debug, Clone)]
    struct DummyRoute;

    impl RouteMeta for DummyRoute {
        fn canonical_uri(&self) -> Option<String> {
            Some("test://home".to_string())
        }
        fn default_title(&self) -> String {
            "Home".to_string()
        }
        fn default_icon(&self) -> &str {
            "📄"
        }
        fn display_type(&self) -> &str {
            "Test"
        }
    }

    fn header_buttons_fixture() -> Vec<SidebarHeaderButton<&'static str>> {
        vec![
            SidebarHeaderButton::Host(SidebarActionSpec {
                icon: "💾".to_string(),
                label: "Archive".to_string(),
                is_active: false,
                action: "archive",
            }),
            SidebarHeaderButton::Host(SidebarActionSpec {
                icon: "+".to_string(),
                label: "Scratch".to_string(),
                is_active: false,
                action: "scratch",
            }),
            SidebarHeaderButton::HistoryToggle,
            SidebarHeaderButton::Host(SidebarActionSpec {
                icon: "⚙".to_string(),
                label: "Settings".to_string(),
                is_active: false,
                action: "settings",
            }),
        ]
    }

    #[test]
    fn test_sidebar_header_buttons_wrap_cleanly_without_squishing() {
        let renderer = iced::futures::executor::block_on(
            <iced::Renderer as Headless>::new(
                iced::advanced::renderer::Settings::default(),
                Some("tiny-skia"),
            ),
        )
        .expect("tiny-skia renderer");

        let tab_tree: TabTree<DummyRoute> = TabTree::new();
        let closed_history = bough_core::ClosedHistorySlice {
            tabs: &[],
            windows: &[],
            is_private_scope: false,
        };

        let measure_top_action_buttons = |sidebar_w: f32| -> Vec<(f32, f32, f32, f32)> {
            let mut elem = Sidebar::view_for_window(
                SidebarViewParams {
                    window_id: None,
                    tab_tree: &tab_tree,
                    closed_history,
                    url_input: "",
                    url_placeholder: "Enter URL...",
                    header_buttons: header_buttons_fixture(),
                    dragged_tab: None,
                    drop_target: None,
                    context_menu_tab: None,
                    renaming_tab: None,
                    renaming_title: "",
                    is_history_open: false,
                    smooth_wheel_scrolling: false,
                    ui_font_size: 13,
                    tab_font_size: 12,
                    palette: DARK_PALETTE,
                    tab_blink: None,
                },
                sidebar_w,
            );
            let mut tree = Tree::empty();
            tree.diff(&mut elem);
            elem.layout(
                &mut tree,
                &renderer,
                &Limits::new(Size::ZERO, Size::new(sidebar_w, 720.0)),
            );

            // Container -> Column [nav_box (0), top_actions_wrapped (1), ...]
            let col_tree = &tree.children[0];
            let wrap_tree = &col_tree.children[1];
            let base_x = col_tree.translation.x + wrap_tree.translation.x;
            let base_y = col_tree.translation.y + wrap_tree.translation.y;
            wrap_tree
                .children
                .iter()
                .map(|btn_t| {
                    (
                        base_x + btn_t.translation.x,
                        base_y + btn_t.translation.y,
                        btn_t.size.width,
                        btn_t.size.height,
                    )
                })
                .collect()
        };

        // 1. Wide sidebar (360px): all 4 buttons fit on a single row at their natural widths
        let wide_btns = measure_top_action_buttons(360.0);
        assert_eq!(wide_btns.len(), 4);
        let first_y = wide_btns[0].1;
        for (idx, &(x, y, w, h)) in wide_btns.iter().enumerate() {
            assert!(
                (y - first_y).abs() < 1.0,
                "At 360px width, button #{idx} must sit on row 0 (y={y:.1}, expected {first_y:.1})"
            );
            assert!(
                w >= 50.0 && h <= 30.0,
                "Button #{idx} must preserve natural single-line pill geometry, got {w:.1}x{h:.1}"
            );
            assert!(x + w <= 360.0 - 7.5);
        }

        // 2. Narrow sidebar (160px): buttons wrap cleanly onto multiple rows without squishing widths or heights
        let narrow_btns = measure_top_action_buttons(160.0);
        assert_eq!(narrow_btns.len(), 4);
        for (idx, ((_, _, wide_w, wide_h), &(nx, _ny, nw, nh))) in
            wide_btns.iter().zip(narrow_btns.iter()).enumerate()
        {
            assert!(
                (nw - *wide_w).abs() < 1.0 && (nh - *wide_h).abs() < 1.0,
                "At 160px width, button #{idx} must wrap instead of squishing! narrow=({nw:.1}x{nh:.1}) vs wide=({wide_w:.1}x{wide_h:.1})"
            );
            assert!(
                nx + nw <= 160.0,
                "Wrapped button #{idx} overflowed 160px sidebar! x={nx:.1}, w={nw:.1}"
            );
        }
        let min_y = narrow_btns
            .iter()
            .map(|b| b.1)
            .fold(f32::INFINITY, f32::min);
        let max_y = narrow_btns
            .iter()
            .map(|b| b.1)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_y - min_y >= 20.0,
            "At 160px width, 4 sidebar header buttons must wrap across multiple rows! min_y={min_y:.1}, max_y={max_y:.1}"
        );
    }
}
