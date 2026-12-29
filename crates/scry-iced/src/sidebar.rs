use iced::advanced::Widget as _;
use iced::advanced::widget::text::Ellipsis;
use iced::widget::{
    Container, Id, Space, button, column, container, mouse_area, row, scrollable, stack, text,
    text_input, tooltip,
};
use iced::{Alignment, Element, Length, Widget};

use scry_core::{RouteMeta, SidebarTabStyle, TabId, TabTree};
use scry_runtime::{
    RouterHeaderAction, SidebarBadgeKind, SidebarClosedHistoryModel, SidebarContextMenuModel,
    SidebarHeaderButtonModel, SidebarRowModel, SidebarViewModel, project_closed_history,
    project_sidebar_rows, project_tab_context_menu,
};
use crate::theme::{AppPalette, contrast_text_on_color, text_input_style};
use crate::toolbar::{
    toolbar_button_style, toolbar_disabled_button_style, toolbar_toggle_button_style,
};

pub const SIDEBAR_URL_INPUT_ID: &str = "sidebar_url_input";
pub const TAB_RENAME_INPUT_ID: &str = "tab_rename_input";
pub const SIDEBAR_NEW_TAB_BTN_ID: &str = "sidebar_new_tab_btn";
pub const SIDEBAR_NEW_CONTAINER_BTN_ID: &str = "sidebar_new_container_btn";
pub const SIDEBAR_NEW_PRIVATE_TAB_BTN_ID: &str = "sidebar_new_private_tab_btn";
pub const SIDEBAR_TAB_CONTEXT_MENU_ID: &str = "sidebar_tab_context_menu";
pub const SIDEBAR_TABS_SCROLLABLE_ID: &str = "sidebar_tabs_scrollable";

pub(crate) fn sidebar_badge_style(
    p: &AppPalette,
    kind: SidebarBadgeKind,
) -> (iced::Color, iced::Color, Option<iced::Color>) {
    match kind {
        SidebarBadgeKind::Alert => (p.danger, contrast_text_on_color(p, p.danger), None),
        SidebarBadgeKind::Highlight => (
            p.accent_orange,
            contrast_text_on_color(p, p.accent_orange),
            None,
        ),
        SidebarBadgeKind::Unread => (p.bg_input, p.text_secondary, Some(p.border_subtle)),
    }
}

pub fn sidebar_tabs_scrollable_id(window_id: Option<iced::window::Id>) -> Id {
    match window_id {
        Some(wid) => Id::from(format!("{SIDEBAR_TABS_SCROLLABLE_ID}_{wid}")),
        None => Id::new(SIDEBAR_TABS_SCROLLABLE_ID),
    }
}

pub fn sidebar_tab_row_id(window_id: Option<iced::window::Id>, tab_id: TabId) -> Id {
    match window_id {
        Some(wid) => Id::from(format!("sidebar_tab_row_{wid}_{tab_id}")),
        None => Id::from(format!("sidebar_tab_row_{tab_id}")),
    }
}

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

pub fn tab_close_btn_id(tab_id: TabId) -> Id {
    Id::from(format!("sidebar_close_tab_btn_{tab_id}"))
}

pub fn tab_collapse_btn_id(tab_id: TabId) -> Id {
    Id::from(format!("sidebar_collapse_tab_btn_{tab_id}"))
}

const NAV_BOX_HEIGHT: f32 = 28.0;
const TOP_ACTIONS_HEIGHT: f32 = 24.0;
const TABS_HEADER_SPACE_TOP: f32 = 2.0;
const TABS_HEADER_HEIGHT: f32 = 22.0;
const DRAG_TAB_BAR_HEIGHT: f32 = 2.0;
const DRAG_TAB_ROW_HEIGHT: f32 = 26.0;
const TAB_LIST_SPACING: f32 = 3.0;

struct SidebarMetrics {
    tab_row_h: f32,
    nav_box_h: f32,
    tabs_header_h: f32,
    tabs_start_y: f32,
    drag_item_h: f32,
    drag_stride: f32,
}

fn scaled_tabs_header_height(ui_font_size: u16) -> f32 {
    let tabs_hdr_pt = crate::toolbar::scaled_toolbar_pt(10.0, ui_font_size);
    (tabs_hdr_pt + 12.0).round().max(TABS_HEADER_HEIGHT)
}

fn scaled_sidebar_metrics_with_ui_font(tab_font_size: u16, ui_font_size: u16) -> SidebarMetrics {
    let tab_pt = f32::from(scry_core::normalize_tab_font_size(tab_font_size));
    let ui_pt = f32::from(scry_core::normalize_ui_font_size(ui_font_size));
    let ui_small_pt = (ui_pt - 2.0).max(8.0);
    let top_actions_h = (ui_small_pt + 13.0).max(TOP_ACTIONS_HEIGHT);
    let tabs_header_h = scaled_tabs_header_height(ui_font_size);
    let tab_row_h = (tab_pt + 12.0).max(DRAG_TAB_ROW_HEIGHT);
    let nav_box_h = (tab_pt + 16.0).max(NAV_BOX_HEIGHT);
    let tabs_start_y = 8.0
        + nav_box_h
        + 6.0
        + top_actions_h
        + 6.0
        + TABS_HEADER_SPACE_TOP
        + 6.0
        + tabs_header_h
        + 6.0;
    let drag_item_h = DRAG_TAB_BAR_HEIGHT * 2.0 + tab_row_h;
    let drag_stride = drag_item_h + TAB_LIST_SPACING;
    SidebarMetrics {
        tab_row_h,
        nav_box_h,
        tabs_header_h,
        tabs_start_y,
        drag_item_h,
        drag_stride,
    }
}

/// Returns the `(top_y, bottom_y)` vertical bounds in sidebar-local logical pixels for visible tab
/// row `row_idx` at `tab_font_size` and the default UI chrome font size.
pub fn sidebar_tab_row_y_bounds(row_idx: usize, tab_font_size: u16) -> (f32, f32) {
    sidebar_tab_row_y_bounds_scaled(row_idx, tab_font_size, scry_core::DEFAULT_UI_FONT_SIZE_PT)
}

/// Returns the `(top_y, bottom_y)` vertical bounds in sidebar-local logical pixels for visible tab
/// row `row_idx` at `(tab_font_size, ui_font_size)`.
pub fn sidebar_tab_row_y_bounds_scaled(
    row_idx: usize,
    tab_font_size: u16,
    ui_font_size: u16,
) -> (f32, f32) {
    let m = scaled_sidebar_metrics_with_ui_font(tab_font_size, ui_font_size);
    let top = m.tabs_start_y + (row_idx as f32) * m.drag_stride;
    (top, top + m.drag_item_h)
}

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

#[derive(Debug, Clone, Copy, Default)]
pub struct SidebarScrollViewport {
    pub scroll_y: f32,
    pub viewport_height: f32,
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

/// Ordered button slot in the sidebar's top action row (alongside History & Settings).
#[derive(Debug, Clone)]
pub enum SidebarHeaderButton<A> {
    Host(SidebarActionSpec<A>),
    HistoryToggle,
    ContextSidebarToggle { is_active: bool },
    MinimapToggle { is_active: bool },
    OpenSettings { is_active: bool, action: A },
}

#[derive(Debug, Clone)]
pub enum SidebarMessage<A = ()> {
    NavigateBack,
    NavigateForward,
    TabSelected(TabId),
    ToggleCollapse(TabId),
    CloseTab(TabId),
    CloseChildTabs(TabId),
    CloseSubtreeDeadTabs(TabId),
    UrlInputChanged(String),
    UrlSubmitted,
    HeaderAction(A),
    ToggleHistory,
    ToggleContextSidebar,
    ToggleMinimap,
    NewTab(Option<TabId>),
    NewContainer(Option<TabId>),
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
    ToggleWatchTab(TabId),
    RenameInputChanged(String),
    RenameSubmitted,
    CancelRename,
    MoveTabUp(TabId),
    MoveTabDown(TabId),
    IncreaseIndent(TabId),
    DecreaseIndent(TabId),
    PromoteChildTabs(TabId),
    ClearTabSelection,
    Scrolled {
        window_id: Option<iced::window::Id>,
        scroll_y: f32,
        viewport_height: f32,
    },
}

pub struct SidebarViewParams<'a, R, A = ()> {
    pub window_id: Option<iced::window::Id>,
    pub tab_tree: &'a TabTree<R>,
    pub closed_history: scry_core::ClosedHistorySlice<'a, R>,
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
    pub tab_style: SidebarTabStyle,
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

struct RenderedSidebarSpec<A> {
    window_id: Option<iced::window::Id>,
    is_private_window: bool,
    tabs_header_label: &'static str,
    can_go_back: bool,
    can_go_forward: bool,
    url_input: String,
    url_placeholder: String,
    header_buttons: Vec<SidebarHeaderButton<A>>,
    rows: Vec<SidebarRowModel>,
    selected_tab_count: usize,
    context_menu: Option<SidebarContextMenuModel>,
    closed_history: Option<SidebarClosedHistoryModel>,
    dragged_tab: Option<TabId>,
    drop_target: Option<DropTarget>,
    is_targeting_own_descendant: bool,
    renaming_tab: Option<TabId>,
    renaming_title: String,
    is_history_open: bool,
    smooth_wheel_scrolling: bool,
    ui_font_size: u16,
    tab_font_size: u16,
    tab_style: SidebarTabStyle,
    palette: AppPalette,
    tab_blink: Option<TabBlinkState>,
    scroll_y: f32,
    viewport_height: f32,
}

fn header_buttons_from_model(
    model_buttons: &[SidebarHeaderButtonModel],
) -> Vec<SidebarHeaderButton<RouterHeaderAction>> {
    model_buttons
        .iter()
        .map(|slot| match slot {
            SidebarHeaderButtonModel::Plugin {
                plugin_id,
                action_id,
                icon,
                label,
                is_active,
            } => SidebarHeaderButton::Host(SidebarActionSpec {
                icon: icon.clone(),
                label: label.clone(),
                is_active: *is_active,
                action: RouterHeaderAction::PluginAction {
                    plugin_id: plugin_id.clone(),
                    action_id: action_id.clone(),
                },
            }),
            SidebarHeaderButtonModel::HistoryToggle { .. } => SidebarHeaderButton::HistoryToggle,
            SidebarHeaderButtonModel::ContextSidebarToggle { is_active } => {
                SidebarHeaderButton::ContextSidebarToggle {
                    is_active: *is_active,
                }
            }
            SidebarHeaderButtonModel::MinimapToggle { is_active } => {
                SidebarHeaderButton::MinimapToggle {
                    is_active: *is_active,
                }
            }
            SidebarHeaderButtonModel::OpenSettings { is_active } => {
                SidebarHeaderButton::OpenSettings {
                    is_active: *is_active,
                    action: RouterHeaderAction::OpenSettings,
                }
            }
        })
        .collect()
}

impl Sidebar {
    pub fn hit_test_drop_target<R: RouteMeta + Clone>(
        tab_tree: &TabTree<R>,
        dragged_id: TabId,
        cursor_y: f32,
        tab_font_size: u16,
    ) -> Option<DropTarget> {
        Self::hit_test_drop_target_scaled(
            tab_tree,
            dragged_id,
            cursor_y,
            tab_font_size,
            scry_core::DEFAULT_UI_FONT_SIZE_PT,
        )
    }

    pub fn hit_test_drop_target_scaled<R: RouteMeta + Clone>(
        tab_tree: &TabTree<R>,
        dragged_id: TabId,
        cursor_y: f32,
        tab_font_size: u16,
        ui_font_size: u16,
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

        let m = scaled_sidebar_metrics_with_ui_font(tab_font_size, ui_font_size);
        let tabs_start_y = m.tabs_start_y;
        let item_h = m.drag_item_h;
        let stride = m.drag_stride;
        let before_cutoff = item_h * 0.28;
        let after_cutoff = item_h * 0.72;

        if cursor_y < tabs_start_y {
            return Some(DropTarget {
                target_id: valid_targets[0],
                position: DropPosition::Before,
            });
        }

        let total_tabs_h = (visible.len() as f32) * stride;
        if cursor_y >= tabs_start_y + total_tabs_h {
            return Some(DropTarget {
                target_id: dragged_id,
                position: DropPosition::RootEnd,
            });
        }

        let rel_y = (cursor_y - tabs_start_y).max(0.0);
        let idx = ((rel_y / stride).floor() as usize).min(visible.len().saturating_sub(1));
        let tab = &visible[idx];
        if tab.id == dragged_id {
            return None;
        }
        let in_row_y = rel_y - (idx as f32) * stride;
        let position = if in_row_y < before_cutoff {
            DropPosition::Before
        } else if in_row_y > after_cutoff {
            DropPosition::After
        } else {
            DropPosition::Into
        };
        Some(DropTarget {
            target_id: tab.id,
            position,
        })
    }

    /// Renders a window's `Sidebar` directly from a [`SidebarViewModel`] projected by `ShellCore`.
    #[allow(clippy::too_many_arguments)]
    pub fn view_from_model<'a, R: RouteMeta + Clone>(
        model: &SidebarViewModel,
        tab_tree: &TabTree<R>,
        window_id: Option<iced::window::Id>,
        dragged_tab: Option<TabId>,
        drop_target: Option<DropTarget>,
        palette: AppPalette,
        tab_blink: Option<&TabBlinkState>,
        width: f32,
        scroll_viewport: SidebarScrollViewport,
    ) -> Element<'a, SidebarMessage<RouterHeaderAction>> {
        let is_targeting_own_descendant =
            dragged_tab.zip(drop_target).is_some_and(|(d, dt)| {
                dt.position != DropPosition::RootEnd && tab_tree.is_descendant(d, dt.target_id)
            });
        Self::render_sidebar_spec(
            RenderedSidebarSpec {
                window_id,
                is_private_window: model.is_private_window,
                tabs_header_label: model.tabs_header_label,
                can_go_back: model.can_go_back,
                can_go_forward: model.can_go_forward,
                url_input: model.url_input.clone(),
                url_placeholder: model.url_placeholder.clone(),
                header_buttons: header_buttons_from_model(&model.header_buttons),
                rows: model.rows.clone(),
                selected_tab_count: model.selected_tab_count,
                context_menu: model.context_menu,
                closed_history: model.closed_history.clone(),
                dragged_tab,
                drop_target,
                is_targeting_own_descendant,
                renaming_tab: model.renaming_tab,
                renaming_title: model.renaming_title.clone(),
                is_history_open: model.is_history_open,
                smooth_wheel_scrolling: model.smooth_wheel_scrolling,
                ui_font_size: model.ui_font_size,
                tab_font_size: model.tab_font_size,
                tab_style: model.tab_style,
                palette,
                tab_blink: tab_blink.cloned(),
                scroll_y: scroll_viewport.scroll_y,
                viewport_height: scroll_viewport.viewport_height,
            },
            |d, id| tab_tree.is_descendant(d, id),
            width,
        )
    }

    pub fn view_for_window<'a, R, A>(
        params: SidebarViewParams<'_, R, A>,
        width: f32,
    ) -> Element<'a, SidebarMessage<A>>
    where
        R: RouteMeta + Clone,
        A: Clone + 'a,
    {
        let tab_tree = params.tab_tree;
        let can_go_back = tab_tree
            .active_tab_id
            .is_some_and(|id| tab_tree.can_go_back(id));
        let can_go_forward = tab_tree
            .active_tab_id
            .is_some_and(|id| tab_tree.can_go_forward(id));
        let is_targeting_own_descendant =
            params.dragged_tab.zip(params.drop_target).is_some_and(|(d, dt)| {
                dt.position != DropPosition::RootEnd && tab_tree.is_descendant(d, dt.target_id)
            });
        let rows = project_sidebar_rows(tab_tree);
        let context_menu = params
            .context_menu_tab
            .and_then(|tid| project_tab_context_menu(tab_tree, tid, true));
        let closed_history = params
            .is_history_open
            .then(|| project_closed_history(params.closed_history));
        let tabs_header_label = if tab_tree.is_private_window {
            "TABS [PRIVATE]"
        } else {
            "TABS"
        };

        Self::render_sidebar_spec(
            RenderedSidebarSpec {
                window_id: params.window_id,
                is_private_window: tab_tree.is_private_window,
                tabs_header_label,
                can_go_back,
                can_go_forward,
                url_input: params.url_input.to_string(),
                url_placeholder: params.url_placeholder.to_string(),
                header_buttons: params.header_buttons,
                rows,
                selected_tab_count: tab_tree.selected_tab_count(),
                context_menu,
                closed_history,
                dragged_tab: params.dragged_tab,
                drop_target: params.drop_target,
                is_targeting_own_descendant,
                renaming_tab: params.renaming_tab,
                renaming_title: params.renaming_title.to_string(),
                is_history_open: params.is_history_open,
                smooth_wheel_scrolling: params.smooth_wheel_scrolling,
                ui_font_size: params.ui_font_size,
                tab_font_size: params.tab_font_size,
                tab_style: params.tab_style,
                palette: params.palette,
                tab_blink: params.tab_blink.cloned(),
                scroll_y: 0.0,
                viewport_height: 0.0,
            },
            |d, id| tab_tree.is_descendant(d, id),
            width,
        )
    }

    fn render_sidebar_spec<'a, A: Clone + 'a>(
        spec: RenderedSidebarSpec<A>,
        is_descendant_of: impl Fn(TabId, TabId) -> bool,
        width: f32,
    ) -> Element<'a, SidebarMessage<A>> {
        let window_id = spec.window_id;
        let url_input = spec.url_input;
        let url_placeholder = spec.url_placeholder;
        let ui_pt = f32::from(scry_core::normalize_ui_font_size(spec.ui_font_size));
        let ui_small_pt = (ui_pt - 2.0).max(8.0);
        let tab_pt = f32::from(scry_core::normalize_tab_font_size(spec.tab_font_size));
        let tab_style = spec.tab_style;
        let dragged_tab = spec.dragged_tab;
        let drop_target = spec.drop_target;
        let context_menu = spec.context_menu;
        let renaming_tab = spec.renaming_tab;
        let renaming_title = spec.renaming_title;
        let is_history_open = spec.is_history_open;
        let smooth_wheel_scrolling = spec.smooth_wheel_scrolling;
        let p = spec.palette;
        let tab_blink = spec.tab_blink.as_ref();
        let can_go_back = spec.can_go_back;
        let can_go_forward = spec.can_go_forward;

        let tab_icon_pt = (tab_pt - 1.0).max(9.0);
        let metrics = scaled_sidebar_metrics_with_ui_font(spec.tab_font_size, spec.ui_font_size);
        let tab_row_h = metrics.tab_row_h;
        let nav_box_h = metrics.nav_box_h;
        let tabs_header_h = metrics.tabs_header_h;
        let drag_item_h = metrics.drag_item_h;
        let drag_before_cutoff = drag_item_h * 0.28;
        let drag_after_cutoff = drag_item_h * 0.72;

        let back_fg = if can_go_back {
            p.text_primary
        } else {
            p.text_muted
        };
        let back_btn_base = button(crate::icons::icon(
            scry_core::IconId::ArrowLeft,
            tab_icon_pt,
            back_fg,
        ))
        .padding([4, 6])
        .style(move |_theme, status| {
            if can_go_back {
                toolbar_button_style(&p, status)
            } else {
                toolbar_disabled_button_style(&p)
            }
        });
        let back_btn = if can_go_back {
            crate::icons::with_tooltip(
                back_btn_base.on_press(SidebarMessage::NavigateBack).boxed(),
                "Back",
                &p,
            )
        } else {
            back_btn_base.boxed()
        };

        let fwd_fg = if can_go_forward {
            p.text_primary
        } else {
            p.text_muted
        };
        let fwd_btn_base = button(crate::icons::icon(
            scry_core::IconId::ArrowRight,
            tab_icon_pt,
            fwd_fg,
        ))
        .padding([4, 6])
        .style(move |_theme, status| {
            if can_go_forward {
                toolbar_button_style(&p, status)
            } else {
                toolbar_disabled_button_style(&p)
            }
        });
        let fwd_btn = if can_go_forward {
            crate::icons::with_tooltip(
                fwd_btn_base
                    .on_press(SidebarMessage::NavigateForward)
                    .boxed(),
                "Forward",
                &p,
            )
        } else {
            fwd_btn_base.boxed()
        };

        let input_widget = text_input(url_placeholder, url_input)
            .id(sidebar_url_input_id(window_id))
            .on_input(SidebarMessage::UrlInputChanged)
            .on_submit(SidebarMessage::UrlSubmitted)
            .padding([5, 8])
            .size(tab_pt)
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status));

        let go_fg = contrast_text_on_color(&p, p.accent);
        let go_btn = crate::icons::with_tooltip(
            button(crate::icons::icon(
                scry_core::IconId::ArrowRight,
                tab_icon_pt,
                go_fg,
            ))
            .on_press(SidebarMessage::UrlSubmitted)
            .padding([4, 8])
            .style(move |_theme, status| {
                let bg = if matches!(
                    status,
                    iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
                ) {
                    p.accent_hover
                } else {
                    p.accent
                };
                iced::widget::button::Style {
                    background: Some(bg.into()),
                    text_color: contrast_text_on_color(&p, bg),
                    border: iced::Border {
                        radius: 4.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            })
            .boxed(),
            "Go",
            &p,
        );

        let nav_box = row![back_btn, fwd_btn, input_widget, go_btn]
            .spacing(4)
            .height(Length::Fixed(nav_box_h))
            .align_y(Alignment::Center);

        let default_buttons = [SidebarHeaderButton::HistoryToggle];
        let buttons_slice = if spec.header_buttons.is_empty() {
            &default_buttons[..]
        } else {
            spec.header_buttons.as_slice()
        };

        let mut top_actions: iced::widget::Row<Element<'_, SidebarMessage<A>>> =
            row![].spacing(4).width(Length::Fill);

        for slot in buttons_slice {
            match slot {
                SidebarHeaderButton::Host(btn_spec) => {
                    let is_active = btn_spec.is_active;
                    let btn_content: Element<'_, SidebarMessage<A>> = if btn_spec.icon.is_empty() {
                        row![
                            text(btn_spec.label.clone())
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                        ]
                        .align_y(Alignment::Center)
                        .boxed()
                    } else {
                        row![
                            text(btn_spec.icon.clone())
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                            text(btn_spec.label.clone())
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                        ]
                        .spacing(3)
                        .align_y(Alignment::Center)
                        .boxed()
                    };
                    let btn = button(btn_content)
                        .on_press(SidebarMessage::HeaderAction(btn_spec.action.clone()))
                        .padding([4, 8])
                        .style(move |_theme, status| {
                            toolbar_toggle_button_style(&p, is_active, status)
                        });
                    top_actions = top_actions.push(btn.boxed());
                }
                SidebarHeaderButton::OpenSettings { is_active, action } => {
                    let is_active = *is_active;
                    let fg = if is_active {
                        contrast_text_on_color(&p, p.accent)
                    } else {
                        p.text_secondary
                    };
                    let settings_btn = button(
                        row![
                            crate::icons::icon(scry_core::IconId::Gear, ui_small_pt, fg),
                            text("Settings")
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .on_press(SidebarMessage::HeaderAction(action.clone()))
                    .padding([4, 8])
                    .style(move |_theme, status| {
                        toolbar_toggle_button_style(&p, is_active, status)
                    });
                    top_actions = top_actions.push(settings_btn.boxed());
                }
                SidebarHeaderButton::HistoryToggle => {
                    let hist_fg = if is_history_open {
                        contrast_text_on_color(&p, p.accent)
                    } else {
                        p.text_secondary
                    };
                    let history_btn = button(
                        row![
                            crate::icons::icon(scry_core::IconId::Clock, ui_small_pt, hist_fg),
                            text("History")
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .on_press(SidebarMessage::ToggleHistory)
                    .padding([4, 8])
                    .style(move |_theme, status| {
                        toolbar_toggle_button_style(&p, is_history_open, status)
                    });
                    top_actions = top_actions.push(history_btn.boxed());
                }
                SidebarHeaderButton::ContextSidebarToggle { is_active } => {
                    let is_active = *is_active;
                    let ctx_fg = if is_active {
                        contrast_text_on_color(&p, p.accent)
                    } else {
                        p.text_secondary
                    };
                    let ctx_btn = button(
                        row![
                            crate::icons::icon(scry_core::IconId::Globe, ui_small_pt, ctx_fg),
                            text("Info")
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .on_press(SidebarMessage::ToggleContextSidebar)
                    .padding([4, 8])
                    .style(move |_theme, status| {
                        toolbar_toggle_button_style(&p, is_active, status)
                    });
                    top_actions = top_actions.push(ctx_btn.boxed());
                }
                SidebarHeaderButton::MinimapToggle { is_active } => {
                    let is_active = *is_active;
                    let map_fg = if is_active {
                        contrast_text_on_color(&p, p.accent)
                    } else {
                        p.text_secondary
                    };
                    let map_btn = button(
                        row![
                            crate::icons::icon(scry_core::IconId::ChartColumn, ui_small_pt, map_fg),
                            text("Map")
                                .size(ui_small_pt)
                                .wrapping(iced::widget::text::Wrapping::None),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .on_press(SidebarMessage::ToggleMinimap)
                    .padding([4, 8])
                    .style(move |_theme, status| {
                        toolbar_toggle_button_style(&p, is_active, status)
                    });
                    top_actions = top_actions.push(map_btn.boxed());
                }
            }
        }

        let mut tab_list: iced::widget::Column<Element<'_, SidebarMessage<A>>> =
            column![].spacing(TAB_LIST_SPACING);

        let is_targeting_own_descendant = spec.is_targeting_own_descendant;
        let virtualize_tabs = spec.rows.len() > 64
            && dragged_tab.is_none()
            && renaming_tab.is_none()
            && spec.context_menu.is_none();
        let tab_plan = if virtualize_tabs {
            let est_heights = vec![tab_row_h; spec.rows.len()];
            let active_vis_idx = spec.rows.iter().position(|r| r.is_active);
            scry_core::compute_virtual_stream_plan_with_params(
                &est_heights,
                spec.scroll_y,
                spec.viewport_height,
                active_vis_idx,
                scry_core::VirtualStreamPlanParams {
                    card_spacing: TAB_LIST_SPACING,
                    threshold: 64,
                    overscan_px: 300.0,
                    min_viewport_height: 400.0,
                    min_mounted_items: 24,
                    chunk_size: 8,
                },
            )
        } else {
            scry_core::VirtualStreamPlan {
                top_spacer_px: 0.0,
                first_range: 0..spec.rows.len(),
                middle_spacer_px: 0.0,
                second_range: None,
                bottom_spacer_px: 0.0,
            }
        };

        let mut row_ranges: Vec<(f32, std::ops::Range<usize>)> = Vec::with_capacity(2);
        row_ranges.push((tab_plan.top_spacer_px, tab_plan.first_range.clone()));
        if let Some(second) = tab_plan.second_range.clone() {
            row_ranges.push((tab_plan.middle_spacer_px, second));
        }

        for (spacer_before_px, range) in row_ranges {
            if spacer_before_px > 0.5 {
                tab_list = tab_list.push(
                    Space::new()
                        .height(Length::Fixed(spacer_before_px))
                        .boxed(),
                );
            }
            for tab in &spec.rows[range] {
            let is_active = tab.is_active;
            let id = tab.id;
            let is_drag_root = dragged_tab == Some(id);
            let is_drag_child = !is_targeting_own_descendant
                && dragged_tab.is_some_and(|d| is_descendant_of(d, id));
            let is_dragging = dragged_tab.is_some();
            let is_renaming = renaming_tab == Some(id);

            let has_badge = tab.badge.is_some();
            let is_cut_off = is_tab_title_cut_off(
                &tab.title,
                tab.depth,
                !tab.prefix.is_empty(),
                has_badge,
                width,
            );
            let show_collapse_btn =
                (tab.is_container || tab.has_children) && !is_dragging && !is_renaming;
            let label = if show_collapse_btn {
                tab.title.clone()
            } else {
                tab.display_label.clone()
            };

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
                p.match_highlight
            } else if is_drag_child {
                p.text_muted
            } else {
                p.text_secondary
            };

            let is_selected = tab.is_selected;
            let show_close_btn = !is_dragging && !is_renaming;
            let trailing_badge: Option<Element<'_, SidebarMessage<A>>> = if is_drag_root {
                let desc_count = if is_targeting_own_descendant {
                    0
                } else {
                    tab.descendant_count
                };
                let drag_label = if is_selected && spec.selected_tab_count >= 2 {
                    format!("{} tabs", spec.selected_tab_count)
                } else if desc_count > 0 {
                    format!("+{} moving", desc_count)
                } else {
                    "moving".to_string()
                };
                Some(
                    container(text(drag_label).size(9).color(p.accent))
                    .padding([1, 4])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_input.into()),
                        border: iced::Border {
                            color: p.accent,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed(),
                )
            } else if is_target_before || is_target_into || is_target_after {
                let (badge_icon, badge_text) = if is_target_before {
                    (scry_core::IconId::ChevronUp, "before")
                } else if is_target_after {
                    (scry_core::IconId::ChevronDown, "after")
                } else {
                    (scry_core::IconId::Inbox, "nest into")
                };
                Some(
                    container(crate::icons::icon_label(
                        badge_icon, 8.5, p.accent, badge_text, 9.0, p.accent,
                    ))
                    .padding([1, 4])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_input.into()),
                        border: iced::Border {
                            color: p.accent,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed(),
                )
            } else if show_close_btn {
                tab.badge.as_ref().map(|badge| {
                    let font_sz = match badge.kind {
                        SidebarBadgeKind::Alert => 9,
                        SidebarBadgeKind::Highlight | SidebarBadgeKind::Unread => 10,
                    };
                    let (badge_bg, badge_fg, badge_border) = sidebar_badge_style(&p, badge.kind);
                    container(text(badge.label.clone()).size(font_sz).color(badge_fg))
                        .padding([1, 5])
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(badge_bg.into()),
                            border: iced::Border {
                                radius: 10.0.into(),
                                width: if badge_border.is_some() { 1.0 } else { 0.0 },
                                color: badge_border.unwrap_or(iced::Color::TRANSPARENT),
                            },
                            ..Default::default()
                        })
                        .boxed()
                })
            } else {
                None
            };

            let mut tab_inner_row = row![]
                .spacing(4)
                .height(Length::Fill)
                .align_y(Alignment::Center);
            if tab.is_container {
                let folder_icon = if tab.is_collapsed {
                    scry_core::IconId::Folder
                } else {
                    scry_core::IconId::FolderOpen
                };
                tab_inner_row = tab_inner_row.push(crate::icons::icon(
                    folder_icon,
                    (tab_pt - 1.0).max(10.0),
                    tab_text_color,
                ));
            }
            if tab.is_private {
                tab_inner_row = tab_inner_row.push(crate::icons::icon(
                    scry_core::IconId::Mask,
                    (tab_pt - 1.0).max(10.0),
                    p.accent,
                ));
            }
            if tab.watched {
                tab_inner_row = tab_inner_row.push(crate::icons::icon(
                    scry_core::IconId::Bell,
                    (tab_pt - 2.0).clamp(9.0, 12.0),
                    p.accent,
                ));
            }
            tab_inner_row = tab_inner_row.push(
                text(label)
                    .size(tab_pt)
                    .width(Length::Fill)
                    .align_y(Alignment::Center)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .ellipsis(Ellipsis::End)
                    .color(tab_text_color)
                    .boxed(),
            );
            if let Some(b) = trailing_badge {
                tab_inner_row = tab_inner_row.push(b);
            }

            let tab_btn = button(tab_inner_row)
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(iced::Padding {
                    top: 0.0,
                    right: if show_close_btn { 22.0 } else { 6.0 },
                    bottom: 0.0,
                    left: if show_collapse_btn { 22.0 } else { 6.0 },
                })
                .style(move |_theme, status| {
                    let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                    let bg = if is_blinking {
                        Some(iced::Color { a: 0.22, ..p.match_highlight }.into())
                    } else if is_drag_root {
                        Some(p.bg_input.into())
                    } else if is_target_into {
                        Some(p.bg_card.into())
                    } else if is_target_before || is_target_after {
                        Some(iced::Color { a: 0.14, ..p.accent }.into())
                    } else if is_selected {
                        Some(iced::Color { a: 0.18, ..p.accent }.into())
                    } else {
                        match tab_style {
                            SidebarTabStyle::Minimal => {
                                if is_active {
                                    Some(p.bg_card_hover.into())
                                } else if is_hovered {
                                    Some(p.bg_card.into())
                                } else {
                                    None
                                }
                            }
                            SidebarTabStyle::Filled => {
                                if is_active || is_hovered {
                                    Some(p.bg_card_hover.into())
                                } else {
                                    Some(p.bg_card.into())
                                }
                            }
                        }
                    };

                    let border = if is_blinking {
                        iced::Border {
                            color: p.match_highlight,
                            width: 1.0,
                            radius: 4.0.into(),
                        }
                    } else if is_target_before || is_target_after {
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
                    } else if is_selected && !is_active {
                        iced::Border {
                            color: p.accent,
                            width: 1.0,
                            radius: 4.0.into(),
                        }
                    } else {
                        match tab_style {
                            SidebarTabStyle::Minimal => {
                                if is_active {
                                    iced::Border {
                                        color: p.accent,
                                        width: 1.5,
                                        radius: 4.0.into(),
                                    }
                                } else {
                                    iced::Border {
                                        radius: 4.0.into(),
                                        ..Default::default()
                                    }
                                }
                            }
                            SidebarTabStyle::Filled => {
                                if is_active {
                                    iced::Border {
                                        color: p.accent,
                                        width: 1.5,
                                        radius: 4.0.into(),
                                    }
                                } else if is_hovered {
                                    iced::Border {
                                        color: p.border_color,
                                        width: 1.0,
                                        radius: 4.0.into(),
                                    }
                                } else {
                                    iced::Border {
                                        color: p.border_subtle,
                                        width: 1.0,
                                        radius: 4.0.into(),
                                    }
                                }
                            }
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
                .height(Length::Fixed(tab_row_h))
                .align_y(Alignment::Center);

            if tab.depth > 0 {
                tab_entry = tab_entry
                    .push(Space::new().width(Length::Fixed((tab.depth as f32) * 12.0)).boxed());
            }

            if is_renaming {
                let rename_input = text_input("Tab title...", renaming_title.clone())
                    .id(tab_rename_input_id(window_id))
                    .on_input(SidebarMessage::RenameInputChanged)
                    .on_submit(SidebarMessage::RenameSubmitted)
                    .padding([3, 6])
                    .size(tab_pt)
                    .width(Length::Fill)
                    .style(move |_theme, status| text_input_style(&p, status));

                let save_btn = crate::icons::ghost_icon_button(
                    scry_core::IconId::Check,
                    10.0,
                    &p,
                    Some(p.accent_green),
                    "Save",
                    SidebarMessage::RenameSubmitted,
                );

                let cancel_btn = crate::icons::ghost_icon_button(
                    scry_core::IconId::Xmark,
                    10.0,
                    &p,
                    Some(p.danger),
                    "Cancel",
                    SidebarMessage::CancelRename,
                );

                let rename_row = row![rename_input, save_btn, cancel_btn]
                    .spacing(2)
                    .align_y(Alignment::Center)
                    .width(Length::Fill);

                tab_entry = tab_entry.push(rename_row.boxed());
            } else {
                let pill_el: Element<'_, SidebarMessage<A>> = if is_cut_off && !is_dragging {
                    let tooltip_box = crate::settings_form::CappedShrinkBox {
                        content: container(
                            text(tab.title.clone())
                                .size(11)
                                .wrapping(text::Wrapping::WordOrGlyph)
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
                        })
                        .boxed(),
                        max_width: 320.0,
                    };

                    tooltip(tab_btn, tooltip_box)
                        .position(tooltip::Position::Auto {
                            preference: iced::widget::overlay::Side::Right,
                        })
                        .gap(6.0)
                        .snap_within_viewport(true)
                        .boxed()
                } else {
                    tab_btn.boxed()
                };

                let collapse_overlay: Option<Element<'_, SidebarMessage<A>>> = if show_collapse_btn
                {
                    let chevron_icon = if tab.is_collapsed {
                        scry_core::IconId::ChevronRight
                    } else {
                        scry_core::IconId::ChevronDown
                    };
                    let chevron_idle_fg = if is_active {
                        p.text_primary
                    } else {
                        p.text_secondary
                    };
                    let chevron_hover_fg = p.accent;
                    let collapse_btn = container(
                        button(
                            container(
                                iced::widget::svg(crate::icons::svg_handle(chevron_icon))
                                    .width(Length::Fixed(9.0))
                                    .height(Length::Fixed(9.0))
                                    .style(move |_theme, status| iced::widget::svg::Style {
                                        color: Some(
                                            if matches!(status, iced::widget::svg::Status::Hovered)
                                            {
                                                chevron_hover_fg
                                            } else {
                                                chevron_idle_fg
                                            },
                                        ),
                                    }),
                            )
                            .center_x(Length::Fixed(16.0))
                            .center_y(Length::Fixed(16.0)),
                        )
                        .padding(0)
                        .width(Length::Fixed(16.0))
                        .height(Length::Fixed(16.0))
                        .style(move |_theme, status| {
                            let hovered = matches!(
                                status,
                                iced::widget::button::Status::Hovered
                                    | iced::widget::button::Status::Pressed
                            );
                            iced::widget::button::Style {
                                background: if hovered {
                                    Some(p.bg_input.into())
                                } else {
                                    None
                                },
                                border: iced::Border {
                                    radius: 3.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }
                        })
                        .on_press(SidebarMessage::ToggleCollapse(id)),
                    )
                    .id(tab_collapse_btn_id(id));

                    Some(
                        container(collapse_btn)
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .align_x(iced::alignment::Horizontal::Left)
                            .align_y(iced::alignment::Vertical::Center)
                            .padding([0, 3])
                            .boxed(),
                    )
                } else {
                    None
                };

                if show_close_btn {
                    let close_idle_fg = if is_active {
                        p.text_secondary
                    } else {
                        p.text_muted
                    };
                    let close_hover_fg = contrast_text_on_color(&p, p.danger);
                    let close_btn = container(
                        button(
                            container(
                                iced::widget::svg(crate::icons::svg_handle(
                                    scry_core::IconId::Xmark,
                                ))
                                .width(Length::Fixed(9.0))
                                .height(Length::Fixed(9.0))
                                .style(move |_theme, status| iced::widget::svg::Style {
                                    color: Some(
                                        if matches!(status, iced::widget::svg::Status::Hovered) {
                                            close_hover_fg
                                        } else {
                                            close_idle_fg
                                        },
                                    ),
                                }),
                            )
                            .center_x(Length::Fixed(16.0))
                            .center_y(Length::Fixed(16.0)),
                        )
                        .padding(0)
                        .width(Length::Fixed(16.0))
                        .height(Length::Fixed(16.0))
                        .style(move |_theme, status| {
                            let hovered = matches!(
                                status,
                                iced::widget::button::Status::Hovered
                                    | iced::widget::button::Status::Pressed
                            );
                            iced::widget::button::Style {
                                background: if hovered {
                                    Some(p.danger.into())
                                } else {
                                    None
                                },
                                text_color: if hovered {
                                    close_hover_fg
                                } else {
                                    close_idle_fg
                                },
                                border: iced::Border {
                                    radius: 3.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }
                        })
                        .on_press(SidebarMessage::CloseTab(id)),
                    )
                    .id(tab_close_btn_id(id));

                    let close_overlay = container(close_btn)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .align_x(iced::alignment::Horizontal::Right)
                        .align_y(iced::alignment::Vertical::Center)
                        .padding([0, 3]);

                    let stacked = if let Some(col_ov) = collapse_overlay {
                        stack![pill_el, col_ov, close_overlay]
                    } else {
                        stack![pill_el, close_overlay]
                    };
                    tab_entry = tab_entry.push(
                        stacked
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .boxed(),
                    );
                } else if let Some(col_ov) = collapse_overlay {
                    tab_entry = tab_entry.push(
                        stack![pill_el, col_ov]
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .boxed(),
                    );
                } else {
                    tab_entry = tab_entry.push(pill_el);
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
                        let pos = if point.y < drag_before_cutoff {
                            DropPosition::Before
                        } else if point.y > drag_after_cutoff {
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
                let popup_menu = context_menu
                    .filter(|cm| cm.tab_id == id)
                    .map(|cm| build_tab_context_menu_popup(&cm, ui_small_pt.max(11.0), &p));
                TabRowMouseArea {
                    content: tab_entry.boxed(),
                    context_menu: popup_menu,
                    on_press: Some(SidebarMessage::TabPressed(id)),
                    on_release: Some(SidebarMessage::Drop),
                    on_right_press: Some(SidebarMessage::TabContextMenu(id)),
                    on_middle_press: Some(SidebarMessage::CloseTab(id)),
                    on_close_menu: Some(SidebarMessage::CloseContextMenu),
                }
                .boxed()
            };

            tab_list = tab_list.push(
                container(entry_element)
                    .id(sidebar_tab_row_id(window_id, id))
                    .width(Length::Fill)
                    .boxed(),
            );
            }
        }
        if tab_plan.bottom_spacer_px > 0.5 {
            tab_list = tab_list.push(
                Space::new()
                    .height(Length::Fixed(tab_plan.bottom_spacer_px))
                    .boxed(),
            );
        }

        if let Some(dragged_id) = dragged_tab {
            let is_drop_root = drop_target
                .map(|d| d.position == DropPosition::RootEnd)
                .unwrap_or(false);
            let drop_content: Element<'_, SidebarMessage<A>> = if is_drop_root {
                crate::icons::icon_label(
                    scry_core::IconId::Inbox,
                    11.0,
                    p.accent,
                    "Drop to move to end of root tabs",
                    11.0,
                    p.accent,
                )
            } else {
                text("── Move to end of root tabs ──")
                    .size(11)
                    .color(p.text_muted)
                    .boxed()
            };
            let root_end_zone = mouse_area(
                container(drop_content)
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
        // Group top actions + optional closed-history drawer into one fixed child slot (`1`) so
        // toggling history never shifts `scrollable(tab_list)`'s child index (`4`) in `Tree::diff`.
        let mut top_section: iced::widget::Column<Element<'_, SidebarMessage<A>>> =
            column![top_actions_wrapped.boxed()].spacing(6);

        if let Some(ref hist) = spec.closed_history {
            let hist_hdr_pt = crate::toolbar::scaled_toolbar_pt(10.0, spec.ui_font_size);
            let hist_item_pt = crate::toolbar::scaled_toolbar_pt(11.0, spec.ui_font_size);
            let hist_micro_pt = crate::toolbar::scaled_toolbar_pt(9.0, spec.ui_font_size);
            let mut hist_col: iced::widget::Column<Element<'_, SidebarMessage<A>>> =
                column![].spacing(4);

            let hist_header_el: Element<'_, SidebarMessage<A>> = if hist.is_private_scope {
                crate::icons::icon_label(
                    scry_core::IconId::Mask,
                    hist_hdr_pt,
                    p.text_secondary,
                    hist.header_label,
                    hist_hdr_pt,
                    p.text_secondary,
                )
            } else {
                text(hist.header_label)
                    .size(hist_hdr_pt)
                    .color(p.text_secondary)
                    .boxed()
            };
            let mut header_row: iced::widget::Row<Element<'_, SidebarMessage<A>>> = row![
                hist_header_el,
                Space::new().width(Length::Fill).boxed(),
            ]
            .spacing(4)
            .align_y(Alignment::Center);

            if !hist.is_empty() {
                let clear_all_btn = button(text("Clear All").size(hist_hdr_pt).color(p.danger))
                    .padding([1, 5])
                    .style(move |_theme, status| {
                        let hov = matches!(
                            status,
                            iced::widget::button::Status::Hovered
                                | iced::widget::button::Status::Pressed
                        );
                        iced::widget::button::Style {
                            background: Some(
                                if hov { p.bg_card_hover } else { p.bg_card }.into(),
                            ),
                            border: iced::Border {
                                color: p.border_color,
                                width: 1.0,
                                radius: 3.0.into(),
                            },
                            ..Default::default()
                        }
                    })
                    .on_press(SidebarMessage::ClearAllHistory);
                header_row = header_row.push(clear_all_btn.boxed());
            }

            let close_hist_btn = crate::icons::ghost_icon_button(
                scry_core::IconId::Xmark,
                hist_hdr_pt,
                &p,
                None,
                "Close History",
                SidebarMessage::ToggleHistory,
            );
            header_row = header_row.push(close_hist_btn);
            hist_col = hist_col.push(header_row.boxed());

            if hist.is_empty() {
                hist_col = hist_col.push(
                    text("No recently closed tabs or windows")
                        .size(hist_item_pt)
                        .color(p.text_muted)
                        .boxed(),
                );
            } else {
                if !hist.windows.is_empty() {
                    let clear_win_btn =
                        button(text("Clear").size(hist_micro_pt).color(p.text_muted))
                        .padding([1, 4])
                        .style(move |_theme, status| {
                            let hov = matches!(
                                status,
                                iced::widget::button::Status::Hovered
                                    | iced::widget::button::Status::Pressed
                            );
                            iced::widget::button::Style {
                                background: Some(
                                    if hov { p.bg_card_hover } else { p.bg_card }.into(),
                                ),
                                border: iced::Border {
                                    color: p.border_color,
                                    width: 1.0,
                                    radius: 2.0.into(),
                                },
                                ..Default::default()
                            }
                        })
                        .on_press(SidebarMessage::ClearClosedWindows);
                    hist_col = hist_col.push(
                        row![
                            text("Windows").size(hist_hdr_pt).color(p.text_secondary),
                            Space::new().width(Length::Fill),
                            clear_win_btn,
                        ]
                        .align_y(Alignment::Center)
                        .boxed(),
                    );

                    for entry in &hist.windows {
                        let idx = entry.index;
                        let open_btn = button(
                            row![
                                crate::icons::icon(entry.icon_id, hist_hdr_pt, p.text_secondary),
                                text(entry.display_label.clone())
                                    .size(hist_item_pt)
                                    .wrapping(iced::widget::text::Wrapping::None)
                                    .ellipsis(Ellipsis::End)
                                    .color(p.text_primary),
                            ]
                            .spacing(5)
                            .align_y(Alignment::Center),
                        )
                        .width(Length::Fill)
                        .padding([3, 6])
                        .style(move |_theme, status| iced::widget::button::Style {
                            background: if matches!(
                                status,
                                iced::widget::button::Status::Hovered
                                    | iced::widget::button::Status::Pressed
                            ) {
                                Some(p.bg_card_hover.into())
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

                        let del_btn = crate::icons::ghost_icon_button(
                            scry_core::IconId::Xmark,
                            hist_hdr_pt,
                            &p,
                            Some(p.danger),
                            "Remove from History",
                            SidebarMessage::DeleteClosedWindow(idx),
                        );

                        hist_col = hist_col.push(
                            row![open_btn.boxed(), del_btn]
                                .spacing(2)
                                .align_y(Alignment::Center)
                                .boxed(),
                        );
                    }
                }

                if !hist.tabs.is_empty() {
                    let clear_tabs_btn =
                        button(text("Clear").size(hist_micro_pt).color(p.text_muted))
                        .padding([1, 4])
                        .style(move |_theme, status| {
                            let hov = matches!(
                                status,
                                iced::widget::button::Status::Hovered
                                    | iced::widget::button::Status::Pressed
                            );
                            iced::widget::button::Style {
                                background: Some(
                                    if hov { p.bg_card_hover } else { p.bg_card }.into(),
                                ),
                                border: iced::Border {
                                    color: p.border_color,
                                    width: 1.0,
                                    radius: 2.0.into(),
                                },
                                ..Default::default()
                            }
                        })
                        .on_press(SidebarMessage::ClearClosedTabs);
                    hist_col = hist_col.push(
                        row![
                            text("Tabs").size(hist_hdr_pt).color(p.text_secondary),
                            Space::new().width(Length::Fill),
                            clear_tabs_btn,
                        ]
                        .align_y(Alignment::Center)
                        .boxed(),
                    );

                    for entry in &hist.tabs {
                        let idx = entry.index;
                        let open_btn = button(
                            row![
                                crate::icons::icon(entry.icon_id, hist_hdr_pt, p.text_secondary),
                                text(entry.display_label.clone())
                                    .size(hist_item_pt)
                                    .wrapping(iced::widget::text::Wrapping::None)
                                    .ellipsis(Ellipsis::End)
                                    .color(p.text_primary),
                            ]
                            .spacing(5)
                            .align_y(Alignment::Center),
                        )
                        .width(Length::Fill)
                        .padding([3, 6])
                        .style(move |_theme, status| iced::widget::button::Style {
                            background: if matches!(
                                status,
                                iced::widget::button::Status::Hovered
                                    | iced::widget::button::Status::Pressed
                            ) {
                                Some(p.bg_card_hover.into())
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

                        let del_btn = crate::icons::ghost_icon_button(
                            scry_core::IconId::Xmark,
                            hist_hdr_pt,
                            &p,
                            Some(p.danger),
                            "Remove from History",
                            SidebarMessage::DeleteClosedTab(idx),
                        );

                        hist_col = hist_col.push(
                            row![open_btn.boxed(), del_btn]
                                .spacing(2)
                                .align_y(Alignment::Center)
                                .boxed(),
                        );
                    }
                }
            }

            let hist_panel = container(crate::scroll_ops::autoscroll_scrollable(
                scrollable(hist_col)
                    .direction(crate::scroll_ops::slim_vertical_scrollbar())
                    .smooth_scroll(smooth_wheel_scrolling)
                    .height(Length::Shrink),
            ))
            .height(Length::Shrink)
            .width(Length::Fill)
            .padding(6)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_card.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            });
            top_section = top_section.push(hist_panel.boxed());
        }

        let mut content: iced::widget::Column<Element<'_, SidebarMessage<A>>> =
            column![nav_box.boxed(), top_section.boxed()]
                .spacing(6)
                .padding(8);

        let tabs_header_label = spec.tabs_header_label;
        let new_tab_btn = make_tabs_header_icon_button(
            SIDEBAR_NEW_TAB_BTN_ID,
            scry_core::IconId::Plus,
            "New Tab",
            SidebarMessage::NewTab(None),
            spec.ui_font_size,
            &p,
        );
        let new_container_btn = make_tabs_header_icon_button(
            SIDEBAR_NEW_CONTAINER_BTN_ID,
            scry_core::IconId::Folder,
            "New Container Folder",
            SidebarMessage::NewContainer(None),
            spec.ui_font_size,
            &p,
        );
        let new_private_btn = make_tabs_header_icon_button(
            SIDEBAR_NEW_PRIVATE_TAB_BTN_ID,
            scry_core::IconId::Mask,
            "New Private Tab",
            SidebarMessage::NewPrivateTab(None),
            spec.ui_font_size,
            &p,
        );
        let tabs_hdr_pt = crate::toolbar::scaled_toolbar_pt(10.0, spec.ui_font_size);
        let tabs_hdr_icon_pt = crate::toolbar::scaled_toolbar_pt(9.0, spec.ui_font_size);
        let tabs_header_el: Element<'_, SidebarMessage<A>> = if spec.is_private_window {
            crate::icons::icon_label(
                scry_core::IconId::Mask,
                tabs_hdr_pt,
                p.text_muted,
                tabs_header_label,
                tabs_hdr_pt,
                p.text_muted,
            )
        } else {
            text(tabs_header_label)
                .size(tabs_hdr_pt)
                .color(p.text_muted)
                .boxed()
        };
        let mut tabs_header_row: iced::widget::Row<Element<'_, SidebarMessage<A>>> =
            row![tabs_header_el]
                .spacing(3)
                .height(Length::Fixed(tabs_header_h))
                .width(Length::Fill)
                .align_y(Alignment::Center);
        if spec.selected_tab_count > 0 {
            let sel_pill = button(
                row![
                    text(format!("{} selected", spec.selected_tab_count))
                        .size(tabs_hdr_pt)
                        .color(p.accent),
                    crate::icons::icon(scry_core::IconId::Xmark, tabs_hdr_icon_pt, p.accent),
                ]
                .spacing(3)
                .align_y(Alignment::Center),
            )
            .padding([1, 5])
            .style(move |_theme, status| {
                let hov = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if hov {
                            p.bg_card_hover
                        } else {
                            iced::Color { a: 0.16, ..p.accent }
                        }
                        .into(),
                    ),
                    text_color: p.accent,
                    border: iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(SidebarMessage::ClearTabSelection)
            .boxed();
            tabs_header_row = tabs_header_row.push(sel_pill);
        }
        tabs_header_row = tabs_header_row
            .push(Space::new().width(Length::Fill).boxed())
            .push(new_tab_btn)
            .push(new_container_btn)
            .push(new_private_btn);

        let prev_scroll_y = spec.scroll_y;
        let prev_viewport_h = spec.viewport_height;
        content = content
            .push(Space::new().height(Length::Fixed(TABS_HEADER_SPACE_TOP)).boxed())
            .push(tabs_header_row.boxed())
            .push(crate::scroll_ops::autoscroll_scrollable(
                scrollable(tab_list)
                    .id(sidebar_tabs_scrollable_id(window_id))
                    .direction(crate::scroll_ops::slim_vertical_scrollbar())
                    .on_scroll(move |ev| {
                        let y = ev.viewport.absolute_offset().y;
                        let h = ev.viewport.bounds.height;
                        let changed = (y - prev_scroll_y).abs() > 8.0
                            || (h - prev_viewport_h).abs() > 8.0
                            || (y == 0.0 && prev_scroll_y > 0.0);
                        changed.then_some(SidebarMessage::Scrolled {
                            window_id,
                            scroll_y: y,
                            viewport_height: h,
                        })
                    })
                    .smooth_scroll(smooth_wheel_scrolling),
            ));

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

fn make_tabs_header_icon_button<'a, A: Clone + 'a>(
    id: &'static str,
    icon_id: scry_core::IconId,
    tip_text: &'static str,
    msg: SidebarMessage<A>,
    ui_font_size: u16,
    palette: &AppPalette,
) -> Element<'a, SidebarMessage<A>> {
    let p = *palette;
    let tabs_header_h = scaled_tabs_header_height(ui_font_size);
    let icon_pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    let btn_w = (tabs_header_h + 2.0).max(24.0);
    let btn = container(
        button(
            container(crate::icons::icon(icon_id, icon_pt, p.text_secondary))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .padding(0)
        .width(Length::Fixed(btn_w))
        .height(Length::Fixed(tabs_header_h))
        .style(move |_theme, status| {
            let hovered = matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            );
            iced::widget::button::Style {
                background: Some(if hovered { p.bg_card_hover } else { p.bg_card }.into()),
                text_color: if hovered { p.text_primary } else { p.text_secondary },
                border: iced::Border {
                    color: if hovered { p.border_color } else { p.border_subtle },
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            }
        })
        .on_press(msg),
    )
    .id(Id::new(id));

    let tip_box = container(text(tip_text).size(11).color(p.text_primary))
        .padding([3, 7])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_card.into()),
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });

    tooltip(btn, tip_box).position(tooltip::Position::Top)
        .gap(4.0)
        .boxed()
}

fn build_tab_context_menu_popup<'a, A: Clone + 'a>(
    menu: &SidebarContextMenuModel,
    font_pt: f32,
    palette: &AppPalette,
) -> Element<'a, SidebarMessage<A>> {
    let id = menu.tab_id;
    let p = *palette;
    let make_item = |label: &str,
                     enabled: bool,
                     danger: bool,
                     msg: Option<SidebarMessage<A>>|
     -> Element<'a, SidebarMessage<A>> {
        let fg = if !enabled {
            p.text_muted
        } else if danger {
            p.danger
        } else {
            p.text_primary
        };
        let b = button(
            text(label.to_string())
                .size(font_pt)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(fg),
        )
        .width(Length::Fill)
        .padding([5, 10])
        .style(move |_theme, status| iced::widget::button::Style {
            background: if enabled
                && matches!(
                    status,
                    iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
                )
            {
                Some(p.bg_card_hover.into())
            } else {
                None
            },
            border: iced::Border {
                radius: 3.0.into(),
                ..Default::default()
            },
            ..Default::default()
        });
        if let Some(m) = msg.filter(|_| enabled) {
            b.on_press(m).boxed()
        } else {
            b.boxed()
        }
    };

    let make_sep = || -> Element<'a, SidebarMessage<A>> {
        container(
            Space::new()
                .width(Length::Fill)
                .height(Length::Fixed(1.0)),
        )
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .padding([0, 4])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.border_subtle.into()),
            ..Default::default()
        })
        .boxed()
    };

    let is_batch = menu.selected_count >= 2;
    let n = menu.selected_count;
    let items: iced::widget::Column<Element<'_, SidebarMessage<A>>> = if is_batch {
        column![
            make_item(
                &format!("Move {n} Tabs to New Window"),
                menu.can_move_to_new_window,
                false,
                Some(SidebarMessage::MoveTabToNewWindow(id)),
            ),
            make_sep(),
            make_item(
                "Move Up",
                menu.can_move_up,
                false,
                Some(SidebarMessage::MoveTabUp(id)),
            ),
            make_item(
                "Move Down",
                menu.can_move_down,
                false,
                Some(SidebarMessage::MoveTabDown(id)),
            ),
            make_item(
                &format!("Indent {n} Tabs"),
                menu.can_increase_indent,
                false,
                Some(SidebarMessage::IncreaseIndent(id)),
            ),
            make_item(
                &format!("Promote {n} Tabs"),
                menu.can_decrease_indent,
                false,
                Some(SidebarMessage::DecreaseIndent(id)),
            ),
            make_item(
                "Promote All Children",
                menu.can_promote_children,
                false,
                Some(SidebarMessage::PromoteChildTabs(id)),
            ),
            make_sep(),
            make_item(
                "Clear Selection",
                true,
                false,
                Some(SidebarMessage::ClearTabSelection),
            ),
            make_item(
                &format!("Close {n} Selected Tabs"),
                menu.can_close_tab,
                true,
                Some(SidebarMessage::CloseTab(id)),
            ),
        ]
        .spacing(2)
        .padding(4)
        .width(Length::Fill)
    } else {
        column![
            make_item(
                "New Child Tab",
                menu.can_new_child_tab,
                false,
                Some(SidebarMessage::NewTab(Some(id))),
            ),
            make_item(
                "New Private Child Tab",
                menu.can_new_private_child_tab,
                false,
                Some(SidebarMessage::NewPrivateTab(Some(id))),
            ),
            make_item(
                "New Private Window",
                menu.can_new_private_window,
                false,
                Some(SidebarMessage::NewPrivateWindow),
            ),
            make_item(
                "Rename Tab",
                menu.can_rename,
                false,
                Some(SidebarMessage::StartRename(id)),
            ),
            make_item(
                if menu.is_watched {
                    "Unwatch Tab"
                } else {
                    "Watch Tab"
                },
                menu.can_toggle_watch,
                false,
                Some(SidebarMessage::ToggleWatchTab(id)),
            ),
            make_item(
                "Move Subtree to New Window",
                menu.can_move_to_new_window,
                false,
                Some(SidebarMessage::MoveTabToNewWindow(id)),
            ),
            make_sep(),
            make_item(
                "Move Up",
                menu.can_move_up,
                false,
                Some(SidebarMessage::MoveTabUp(id)),
            ),
            make_item(
                "Move Down",
                menu.can_move_down,
                false,
                Some(SidebarMessage::MoveTabDown(id)),
            ),
            make_item(
                "Indent (Make Child)",
                menu.can_increase_indent,
                false,
                Some(SidebarMessage::IncreaseIndent(id)),
            ),
            make_item(
                "Outdent",
                menu.can_decrease_indent,
                false,
                Some(SidebarMessage::DecreaseIndent(id)),
            ),
            make_item(
                "Promote All Children",
                menu.can_promote_children,
                false,
                Some(SidebarMessage::PromoteChildTabs(id)),
            ),
            make_sep(),
            make_item(
                "Close Child Tabs",
                menu.can_close_child_tabs,
                true,
                Some(SidebarMessage::CloseChildTabs(id)),
            ),
            make_item(
                "Close 404'd Threads",
                menu.can_close_dead_tabs,
                true,
                Some(SidebarMessage::CloseSubtreeDeadTabs(id)),
            ),
            make_item(
                "Close Tab",
                menu.can_close_tab,
                true,
                Some(SidebarMessage::CloseTab(id)),
            ),
        ]
        .spacing(2)
        .padding(4)
        .width(Length::Fill)
    };

    container(items)
        .id(Id::new(SIDEBAR_TAB_CONTEXT_MENU_ID))
        .width(Length::Fixed(208.0))
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_card.into()),
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 6.0.into(),
            },
            shadow: iced::Shadow {
                color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.36),
                offset: iced::Vector::new(0.0, 4.0),
                blur_radius: 12.0,
            },
            text_color: Some(p.text_primary),
            snap: true,
        })
        .boxed()
}

#[derive(Default)]
struct TabRowMouseState {
    click_offset: Option<iced::Vector>,
    pressed_row: bool,
}

struct TabRowMouseArea<'a, Message> {
    content: Element<'a, Message>,
    context_menu: Option<Element<'a, Message>>,
    on_press: Option<Message>,
    on_release: Option<Message>,
    on_right_press: Option<Message>,
    on_middle_press: Option<Message>,
    on_close_menu: Option<Message>,
}

fn ensure_diff_child<M>(
    children: &mut Vec<iced::advanced::widget::Tree>,
    idx: usize,
    elem: &mut Element<'_, M>,
) {
    if let Some(slot) = children.get_mut(idx) {
        slot.diff(elem);
    } else {
        let mut t = iced::advanced::widget::Tree::empty();
        t.diff(elem);
        children.push(t);
    }
}

impl<Message> iced::advanced::widget::Meta for TabRowMouseArea<'_, Message> {}

impl<Message: Clone> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for TabRowMouseArea<'_, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<TabRowMouseState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(TabRowMouseState::default())
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        ensure_diff_child(&mut tree.children, 0, &mut self.content);
        if let Some(menu) = &mut self.context_menu {
            ensure_diff_child(&mut tree.children, 1, menu);
            tree.children.truncate(2);
        } else {
            tree.children.truncate(1);
        }
    }

    fn size(&self) -> iced::Size<Length> {
        self.content.size()
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        if let Some(child_tree) = tree.children.first_mut() {
            self.content.layout(child_tree, renderer, limits);
            tree.size = child_tree.size;
        }
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        if let Some(child_tree) = tree.children.first_mut() {
            self.content
                .operate(child_tree, layout, viewport, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        if let Some(child_tree) = tree.children.first_mut() {
            self.content
                .update(child_tree, event, layout, cursor, renderer, shell, viewport);
        }

        if shell.is_event_captured() || !cursor.is_over(layout.bounds()) {
            if matches!(
                event,
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left))
                    | iced::Event::Touch(iced::touch::Event::FingerLifted { .. })
            ) {
                let state: &mut TabRowMouseState = tree.state.downcast_mut();
                state.pressed_row = false;
            }
            return;
        }

        match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
            | iced::Event::Touch(iced::touch::Event::FingerPressed { .. }) => {
                let state: &mut TabRowMouseState = tree.state.downcast_mut();
                state.pressed_row = true;
                if let Some(msg) = self.on_press.as_ref() {
                    shell.publish(msg.clone());
                    shell.capture_event();
                }
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left))
            | iced::Event::Touch(iced::touch::Event::FingerLifted { .. }) => {
                let state: &mut TabRowMouseState = tree.state.downcast_mut();
                let was_pressed = std::mem::replace(&mut state.pressed_row, false);
                if was_pressed
                    && let Some(msg) = self.on_release.as_ref()
                {
                    shell.publish(msg.clone());
                }
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Right)) => {
                if let Some(pos) = cursor.position() {
                    let state: &mut TabRowMouseState = tree.state.downcast_mut();
                    state.click_offset = Some(pos - layout.bounds().position());
                }
                if let Some(msg) = self.on_right_press.as_ref() {
                    shell.publish(msg.clone());
                    shell.capture_event();
                }
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Middle)) => {
                if let Some(msg) = self.on_middle_press.as_ref() {
                    shell.publish(msg.clone());
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        let content_interaction = tree.children.first().map_or(
            iced::advanced::mouse::Interaction::None,
            |child_tree| {
                self.content
                    .mouse_interaction(child_tree, layout, cursor, viewport, renderer)
            },
        );
        if content_interaction == iced::advanced::mouse::Interaction::None
            && cursor.is_over(layout.bounds())
        {
            iced::advanced::mouse::Interaction::Pointer
        } else {
            content_interaction
        }
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        if let Some(child_tree) = tree.children.first() {
            self.content
                .draw(child_tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
        window: iced::Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let [content_tree, rest @ ..] = tree.children.as_mut_slice() else {
            return Vec::new();
        };
        let mut overlays = self.content.overlay(
            content_tree,
            layout,
            renderer,
            viewport,
            translation,
            window,
        );
        if let (Some(menu), Some(menu_tree)) = (self.context_menu.as_mut(), rest.first_mut()) {
            let state: &TabRowMouseState = tree.state.downcast_ref();
            menu.layout(
                menu_tree,
                renderer,
                &iced::advanced::layout::Limits::new(iced::Size::ZERO, window),
            );
            let menu_size = menu_tree.size;
            let row_bounds = layout.bounds();
            let row_window_pos = row_bounds.position() + translation;
            let anchor = state.click_offset.map_or_else(
                || {
                    iced::Point::new(
                        row_window_pos.x + 24.0,
                        row_window_pos.y + row_bounds.height + 2.0,
                    )
                },
                |off| row_window_pos + off,
            );
            let max_x = (window.width - menu_size.width - 4.0).max(4.0);
            let max_y = (window.height - menu_size.height - 4.0).max(4.0);
            let clamped_pos =
                iced::Point::new(anchor.x.clamp(4.0, max_x), anchor.y.clamp(4.0, max_y));
            let anchor_bounds = iced::Rectangle::new(row_window_pos, row_bounds.size());

            overlays.push(iced::advanced::overlay::Element::new(Box::new(
                TabContextMenuOverlay {
                    layout: iced::advanced::Layout::new(menu_size).move_to(clamped_pos),
                    anchor_bounds,
                    menu,
                    tree: menu_tree,
                    close_msg: self.on_close_menu.clone(),
                    window,
                },
            )));
        }
        overlays
    }
}

struct TabContextMenuOverlay<'a, 'b, Message> {
    layout: iced::advanced::Layout,
    anchor_bounds: iced::Rectangle,
    menu: &'b mut Element<'a, Message>,
    tree: &'b mut iced::advanced::widget::Tree,
    close_msg: Option<Message>,
    window: iced::Size,
}

impl<Message: Clone> iced::advanced::Overlay<Message, iced::Theme, iced::Renderer>
    for TabContextMenuOverlay<'_, '_, Message>
{
    fn index(&self) -> f32 {
        10.0
    }

    fn operate(
        &mut self,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        let viewport = iced::Rectangle::with_size(self.window);
        operation.container(None, self.layout.bounds(), &viewport);
        operation.traverse(&mut |op| {
            self.menu
                .operate(self.tree, self.layout, &viewport, renderer, op);
        });
    }

    fn update(
        &mut self,
        event: &iced::Event,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
    ) {
        let viewport = iced::Rectangle::with_size(self.window);
        self.menu.update(
            self.tree,
            event,
            self.layout,
            cursor,
            renderer,
            shell,
            &viewport,
        );
        if shell.is_event_captured() {
            return;
        }
        let menu_bounds = self.layout.bounds();
        match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(btn)) => {
                if cursor.is_over(menu_bounds) {
                    shell.capture_event();
                } else {
                    if let Some(msg) = self.close_msg.as_ref() {
                        shell.publish(msg.clone());
                    }
                    if !matches!(btn, iced::mouse::Button::Right)
                        || cursor.is_over(self.anchor_bounds)
                    {
                        shell.capture_event();
                    }
                }
            }
            iced::Event::Touch(iced::touch::Event::FingerPressed { .. }) => {
                if cursor.is_over(menu_bounds) {
                    shell.capture_event();
                } else {
                    if let Some(msg) = self.close_msg.as_ref() {
                        shell.publish(msg.clone());
                    }
                    shell.capture_event();
                }
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            }) => {
                if let Some(msg) = self.close_msg.as_ref() {
                    shell.publish(msg.clone());
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        let viewport = iced::Rectangle::with_size(self.window);
        let inner = self
            .menu
            .mouse_interaction(self.tree, self.layout, cursor, &viewport, renderer);
        if inner != iced::advanced::mouse::Interaction::None {
            inner
        } else if cursor.is_over(self.layout.bounds()) {
            iced::advanced::mouse::Interaction::Idle
        } else {
            iced::advanced::mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        cursor: iced::advanced::mouse::Cursor,
    ) {
        let viewport = iced::Rectangle::with_size(self.window);
        use iced::advanced::Renderer as _;
        renderer.with_layer(viewport, |renderer| {
            self.menu
                .draw(self.tree, renderer, theme, style, self.layout, cursor, &viewport);
        });
    }

    fn overlay<'c>(
        &'c mut self,
        renderer: &iced::Renderer,
    ) -> Vec<iced::advanced::overlay::Element<'c, Message, iced::Theme, iced::Renderer>> {
        let viewport = iced::Rectangle::with_size(self.window);
        self.menu.overlay(
            self.tree,
            self.layout,
            renderer,
            &viewport,
            iced::Vector::ZERO,
            self.window,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Tree;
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
                Some("vello-cpu"),
            ),
        )
        .expect("tiny-skia renderer");

        let tab_tree: TabTree<DummyRoute> = TabTree::new();
        let closed_history = scry_core::ClosedHistorySlice {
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
                    tab_style: SidebarTabStyle::Minimal,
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

            // Container -> Column [nav_box (0), top_section (1) -> [top_actions_wrapped (0), ...], ...]
            let col_tree = &tree.children[0];
            let top_sec_tree = &col_tree.children[1];
            let wrap_tree = &top_sec_tree.children[0];
            let base_x =
                col_tree.translation.x + top_sec_tree.translation.x + wrap_tree.translation.x;
            let base_y =
                col_tree.translation.y + top_sec_tree.translation.y + wrap_tree.translation.y;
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

    #[test]
    fn test_sidebar_tabs_header_creation_buttons_and_popout_context_menu_overlay() {
        let mut renderer = iced::futures::executor::block_on(
            <iced::Renderer as Headless>::new(
                iced::advanced::renderer::Settings::default(),
                Some("vello-cpu"),
            ),
        )
        .expect("tiny-skia renderer");

        let mut tab_tree: TabTree<DummyRoute> = TabTree::new();
        let t1 = tab_tree.add_tab(
            None,
            "First Root Tab".to_string(),
            scry_core::ShellTabKind::View(DummyRoute),
        );
        let t2 = tab_tree.add_tab(
            None,
            "Second Root Tab".to_string(),
            scry_core::ShellTabKind::View(DummyRoute),
        );
        assert_ne!(t1, t2);
        let closed_history = scry_core::ClosedHistorySlice {
            tabs: &[],
            windows: &[],
            is_private_scope: false,
        };

        struct FindIdBounds {
            target: Id,
            found: Option<iced::Rectangle>,
        }
        impl iced::advanced::widget::Operation for FindIdBounds {
            fn traverse(
                &mut self,
                operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation),
            ) {
                if self.found.is_none() {
                    operate(self);
                }
            }
            fn container(
                &mut self,
                id: Option<&Id>,
                bounds: iced::Rectangle,
                _viewport: &iced::Rectangle,
            ) {
                if id == Some(&self.target) {
                    self.found = Some(bounds);
                }
            }
        }

        let build_sidebar =
            |ctx_tab: Option<TabId>, tab_style: SidebarTabStyle| -> Element<'_, SidebarMessage<()>> {
                Sidebar::view_for_window(
                    SidebarViewParams {
                        window_id: None,
                        tab_tree: &tab_tree,
                        closed_history,
                        url_input: "",
                        url_placeholder: "Enter URL...",
                        header_buttons: vec![SidebarHeaderButton::HistoryToggle],
                        dragged_tab: None,
                        drop_target: None,
                        context_menu_tab: ctx_tab,
                        renaming_tab: None,
                        renaming_title: "",
                        is_history_open: false,
                        smooth_wheel_scrolling: false,
                        ui_font_size: 13,
                        tab_font_size: 12,
                        tab_style,
                        palette: DARK_PALETTE,
                        tab_blink: None,
                    },
                    250.0,
                )
            };

        let window_size = Size::new(800.0, 420.0);
        let viewport = iced::Rectangle::with_size(window_size);

        // 1. Measure idle tree (`context_menu_tab: None`) and verify header buttons + tab row y-coords
        let mut idle_elem = build_sidebar(None, SidebarTabStyle::Minimal);
        let mut tree = Tree::empty();
        tree.diff(&mut idle_elem);
        idle_elem.layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(250.0, window_size.height)),
        );
        let root_layout = iced::advanced::Layout::new(tree.size);

        for expected_btn_id in [
            SIDEBAR_NEW_TAB_BTN_ID,
            SIDEBAR_NEW_CONTAINER_BTN_ID,
            SIDEBAR_NEW_PRIVATE_TAB_BTN_ID,
        ] {
            let mut op = FindIdBounds {
                target: Id::new(expected_btn_id),
                found: None,
            };
            idle_elem.operate(&mut tree, root_layout, &viewport, &renderer, &mut op);
            let bounds = op
                .found
                .unwrap_or_else(|| panic!("expected TABS header button `{expected_btn_id}`"));
            assert!(bounds.width >= 14.0 && bounds.height >= 14.0);
        }

        // Container -> Column [nav_box(0), top_actions(1), space(2), tabs_header(3), autoscroll_guard(4) -> scrollable(0)]
        let measure_tab_row_ys = |t: &Tree| -> Vec<f32> {
            let col_t = &t.children[0];
            let guard_t = &col_t.children[4];
            let scroller_t = &guard_t.children[0];
            let list_t = &scroller_t.children[0];
            let base_y = col_t.translation.y
                + guard_t.translation.y
                + scroller_t.translation.y
                + list_t.translation.y;
            list_t
                .children
                .iter()
                .map(|row_t| base_y + row_t.translation.y)
                .collect()
        };
        let ys_idle = measure_tab_row_ys(&tree);
        assert_eq!(ys_idle.len(), 2);

        // 2. Simulate right-click near bottom of `t1` row and open pop-out context menu
        let headless_win = iced::window::Headless;
        let mut bus = iced::advanced::shell::Bus::new();
        {
            let mut shell = iced::advanced::Shell::new(
                &headless_win,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            idle_elem.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                    iced::mouse::Button::Right,
                )),
                root_layout,
                iced::advanced::mouse::Cursor::Available(iced::Point::new(
                    190.0,
                    ys_idle[0] + 12.0,
                )),
                &renderer,
                &mut shell,
                &viewport,
            );
        }
        let messages: Vec<_> = bus.into_iter().collect();
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, SidebarMessage::TabContextMenu(id) if *id == t1))
        );

        let mut open_elem = build_sidebar(Some(t1), SidebarTabStyle::Filled);
        tree.diff(&mut open_elem);
        open_elem.layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(250.0, window_size.height)),
        );
        let ys_open = measure_tab_row_ys(&tree);
        assert_eq!(
            ys_open, ys_idle,
            "Opening pop-out tab context menu must NOT shift sibling tab row y-positions in the tree!"
        );

        // 3. Verify floating overlay renders, clamps inside window bounds, and dismisses on outside click
        open_elem.draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            root_layout,
            iced::advanced::mouse::Cursor::Unavailable,
            &viewport,
        );
        {
            let small_win = Size::new(320.0, 420.0);
            let mut overlays = open_elem.overlay(
                &mut tree,
                root_layout,
                &renderer,
                &iced::Rectangle::with_size(small_win),
                iced::Vector::ZERO,
                small_win,
            );
            assert!(
                !overlays.is_empty(),
                "Expected floating pop-out context menu overlay when context_menu_tab is Some(t1)"
            );
            let mut menu_bounds_op = FindIdBounds {
                target: Id::new(SIDEBAR_TAB_CONTEXT_MENU_ID),
                found: None,
            };
            for ov in &mut overlays {
                ov.as_overlay_mut().operate(&renderer, &mut menu_bounds_op);
            }
            let menu_bounds = menu_bounds_op
                .found
                .expect("expected SIDEBAR_TAB_CONTEXT_MENU_ID inside floating overlay");
            assert!(
                menu_bounds.x >= 4.0
                    && menu_bounds.x + menu_bounds.width <= small_win.width - 3.5
                    && menu_bounds.y >= 4.0
                    && menu_bounds.y + menu_bounds.height <= small_win.height - 3.5,
                "Pop-out context menu must clamp inside window bounds! got {menu_bounds:?} in {small_win:?}"
            );
            for ov in &overlays {
                ov.as_overlay().draw(
                    &mut renderer,
                    &iced::Theme::Dark,
                    &iced::advanced::renderer::Style::default(),
                    iced::advanced::mouse::Cursor::Unavailable,
                );
            }
        }

        // Click outside the menu (far bottom-right of 800x420 window) -> publishes CloseContextMenu
        let mut full_overlays = open_elem.overlay(
            &mut tree,
            root_layout,
            &renderer,
            &viewport,
            iced::Vector::ZERO,
            window_size,
        );
        let mut close_bus = iced::advanced::shell::Bus::new();
        {
            let mut close_shell = iced::advanced::Shell::new(
                &headless_win,
                iced::advanced::shell::Waker::noop(),
                &mut close_bus,
            );
            for ov in &mut full_overlays {
                ov.as_overlay_mut().update(
                    &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                        iced::mouse::Button::Left,
                    )),
                    iced::advanced::mouse::Cursor::Available(iced::Point::new(760.0, 390.0)),
                    &renderer,
                    &mut close_shell,
                );
            }
        }
        let close_msgs: Vec<_> = close_bus.into_iter().collect();
        assert!(
            close_msgs
                .iter()
                .any(|m| matches!(m, SidebarMessage::CloseContextMenu)),
            "Outside click must dismiss the pop-out tab context menu"
        );

        // 4. Verify each tab row exposes an `'✕'` close button that emits `CloseTab(t2)` without `TabPressed`
        let mut idle_for_close = build_sidebar(None, SidebarTabStyle::Minimal);
        let mut close_tree = Tree::empty();
        close_tree.diff(&mut idle_for_close);
        idle_for_close.layout(
            &mut close_tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(250.0, window_size.height)),
        );
        let mut find_t2_close = FindIdBounds {
            target: tab_close_btn_id(t2),
            found: None,
        };
        idle_for_close.operate(
            &mut close_tree,
            root_layout,
            &viewport,
            &renderer,
            &mut find_t2_close,
        );
        let t2_close_bounds = find_t2_close
            .found
            .expect("expected tab close '✕' button on row t2");
        let t2_close_center = t2_close_bounds.center();

        let mut close_tab_bus = iced::advanced::shell::Bus::new();
        for ev in [
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ] {
            let mut close_tab_shell = iced::advanced::Shell::new(
                &headless_win,
                iced::advanced::shell::Waker::noop(),
                &mut close_tab_bus,
            );
            idle_for_close.update(
                &mut close_tree,
                &ev,
                root_layout,
                iced::advanced::mouse::Cursor::Available(t2_close_center),
                &renderer,
                &mut close_tab_shell,
                &viewport,
            );
        }
        let close_tab_msgs: Vec<_> = close_tab_bus.into_iter().collect();
        assert!(
            close_tab_msgs
                .iter()
                .any(|m| matches!(m, SidebarMessage::CloseTab(id) if *id == t2)),
            "Clicking tab '✕' button must emit CloseTab(t2), got: {close_tab_msgs:?}"
        );
        assert!(
            !close_tab_msgs
                .iter()
                .any(|m| matches!(m, SidebarMessage::TabPressed(_))),
            "Clicking tab '✕' button must NOT trigger TabPressed selection/drag, got: {close_tab_msgs:?}"
        );
    }

    #[test]
    fn test_sidebar_collapse_arrow_click_emits_toggle_collapse_without_tab_pressed() {
        let renderer = iced::futures::executor::block_on(
            <iced::Renderer as Headless>::new(
                iced::advanced::renderer::Settings::default(),
                Some("vello-cpu"),
            ),
        )
        .expect("vello-cpu renderer");

        let mut tab_tree: TabTree<DummyRoute> = TabTree::new();
        let parent = tab_tree.add_tab(
            None,
            "Parent Branch".to_string(),
            scry_core::ShellTabKind::View(DummyRoute),
        );
        let _child = tab_tree.add_tab(
            Some(parent),
            "Child Tab".to_string(),
            scry_core::ShellTabKind::View(DummyRoute),
        );
        let closed_history = scry_core::ClosedHistorySlice {
            tabs: &[],
            windows: &[],
            is_private_scope: false,
        };

        struct FindIdBounds {
            target: Id,
            found: Option<iced::Rectangle>,
        }
        impl iced::advanced::widget::Operation for FindIdBounds {
            fn container(
                &mut self,
                id: Option<&Id>,
                bounds: iced::Rectangle,
                _viewport: &iced::Rectangle,
            ) {
                if id == Some(&self.target) {
                    self.found = Some(bounds);
                }
            }
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
                operate(self);
            }
        }

        let window_size = Size::new(250.0, 420.0);
        let viewport = iced::Rectangle::with_size(window_size);
        let root_layout = iced::advanced::Layout::new(window_size);
        let headless_win = iced::window::Headless;

        let mut sidebar_el: Element<'_, SidebarMessage<()>> = Sidebar::view_for_window(
            SidebarViewParams {
                window_id: None,
                tab_tree: &tab_tree,
                closed_history,
                url_input: "",
                url_placeholder: "Enter URL...",
                header_buttons: vec![SidebarHeaderButton::HistoryToggle],
                dragged_tab: None,
                drop_target: None,
                context_menu_tab: None,
                renaming_tab: None,
                renaming_title: "",
                is_history_open: false,
                smooth_wheel_scrolling: false,
                ui_font_size: 13,
                tab_font_size: 12,
                tab_style: SidebarTabStyle::Filled,
                palette: DARK_PALETTE,
                tab_blink: None,
            },
            250.0,
        );
        let mut tree = Tree::empty();
        tree.diff(&mut sidebar_el);
        sidebar_el.layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, window_size),
        );

        let mut find_collapse = FindIdBounds {
            target: tab_collapse_btn_id(parent),
            found: None,
        };
        sidebar_el.operate(
            &mut tree,
            root_layout,
            &viewport,
            &renderer,
            &mut find_collapse,
        );
        let collapse_bounds = find_collapse
            .found
            .expect("expected collapse arrow button on parent tab with children");
        let center = collapse_bounds.center();

        let mut bus = iced::advanced::shell::Bus::new();
        for ev in [
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ] {
            let mut sh = iced::advanced::Shell::new(
                &headless_win,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            sidebar_el.update(
                &mut tree,
                &ev,
                root_layout,
                iced::advanced::mouse::Cursor::Available(center),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let msgs: Vec<_> = bus.into_iter().collect();
        assert!(
            msgs.iter()
                .any(|m| matches!(m, SidebarMessage::ToggleCollapse(id) if *id == parent)),
            "Clicking collapse arrow must emit ToggleCollapse(parent), got: {msgs:?}"
        );
        assert!(
            !msgs.iter().any(|m| matches!(m, SidebarMessage::TabPressed(_))),
            "Clicking collapse arrow must NOT trigger TabPressed, got: {msgs:?}"
        );
    }

    #[test]
    fn iced_sidebar_multi_selection_pill_drag_badge_and_batch_context_menu() {
        let renderer = iced::futures::executor::block_on(
            <iced::Renderer as Headless>::new(
                iced::advanced::renderer::Settings::default(),
                Some("vello-cpu"),
            ),
        )
        .expect("vello-cpu renderer");

        let mut tab_tree: TabTree<DummyRoute> = TabTree::new();
        let t1 = tab_tree.add_tab(
            None,
            "Alpha".into(),
            scry_core::ShellTabKind::View(DummyRoute),
        );
        let t2 = tab_tree.add_tab(
            None,
            "Beta".into(),
            scry_core::ShellTabKind::View(DummyRoute),
        );
        let _t2c = tab_tree.add_tab(
            Some(t2),
            "Beta Child".into(),
            scry_core::ShellTabKind::View(DummyRoute),
        );
        tab_tree.select_tab(t1);
        tab_tree.toggle_tab_selected(t2);
        assert_eq!(tab_tree.selected_tab_count(), 2);

        let closed_history = scry_core::ClosedHistorySlice {
            tabs: &[],
            windows: &[],
            is_private_scope: false,
        };
        let window_size = Size::new(250.0, 600.0);
        let mut sidebar_el: Element<'_, SidebarMessage<()>> = Sidebar::view_for_window(
            SidebarViewParams {
                window_id: None,
                tab_tree: &tab_tree,
                closed_history,
                url_input: "",
                url_placeholder: "Enter URL...",
                header_buttons: vec![SidebarHeaderButton::HistoryToggle],
                dragged_tab: Some(t2),
                drop_target: None,
                context_menu_tab: Some(t2),
                renaming_tab: None,
                renaming_title: "",
                is_history_open: false,
                smooth_wheel_scrolling: false,
                ui_font_size: 13,
                tab_font_size: 12,
                tab_style: SidebarTabStyle::Filled,
                palette: DARK_PALETTE,
                tab_blink: None,
            },
            250.0,
        );
        let mut tree = Tree::empty();
        tree.diff(&mut sidebar_el);
        sidebar_el.layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, window_size),
        );
        assert!(
            !tree.children.is_empty(),
            "Headless scry-iced sidebar with multi-selection pill, drag badge, and batch menu must build widget tree cleanly"
        );
    }

    #[test]
    fn test_iced_sidebar_elided_tab_tooltip_wraps_within_max_width() {
        let renderer = iced::futures::executor::block_on(
            <iced::Renderer as Headless>::new(
                iced::advanced::renderer::Settings::default(),
                Some("vello-cpu"),
            ),
        )
        .expect("vello-cpu renderer");

        let long_title = "Very long thread subject that should wrap cleanly inside the 320px sidebar tab tooltip without stretching horizontally across the entire application viewport";
        let short_title = "/g/ - Tech";

        let make_box = |title: &str| {
            let p = DARK_PALETTE;
            crate::settings_form::CappedShrinkBox {
                content: container(
                    text(title.to_string())
                        .size(11)
                        .wrapping(text::Wrapping::WordOrGlyph)
                        .color(p.text_primary),
                )
                .padding([4, 8])
                .boxed(),
                max_width: 320.0,
            }
            .boxed()
        };

        let mut long_el: Element<'_, SidebarMessage<()>> = make_box(long_title);
        let mut long_tree = Tree::empty();
        long_tree.diff(&mut long_el);
        long_el.layout(
            &mut long_tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(1280.0, 720.0)),
        );
        let long_size = long_tree.size;

        let mut short_el: Element<'_, SidebarMessage<()>> = make_box(short_title);
        let mut short_tree = Tree::empty();
        short_tree.diff(&mut short_el);
        short_el.layout(
            &mut short_tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(1280.0, 720.0)),
        );
        let short_size = short_tree.size;

        assert!(
            long_size.width <= 320.5,
            "Wrapped tab tooltip must cap width at 320px, got {long_size:?}"
        );
        assert!(
            long_size.height > short_size.height * 1.5,
            "Long tab title must wrap onto multiple lines: long={long_size:?}, short={short_size:?}"
        );
        assert!(
            short_size.width < 150.0,
            "Short tab title tooltip must shrink to fit rather than expanding to 320px, got {short_size:?}"
        );
    }

    #[test]
    fn hit_test_drop_target_matches_sidebar_tab_row_y_bounds_across_font_sizes() {
        let mut tree: TabTree<DummyRoute> = TabTree::new();
        let t0 = tree.add_tab(None, "First".into(), scry_core::ShellTabKind::View(DummyRoute));
        let t1 = tree.add_tab(None, "Second".into(), scry_core::ShellTabKind::View(DummyRoute));
        let _t2 = tree.add_tab(None, "Third".into(), scry_core::ShellTabKind::View(DummyRoute));

        for font_size in [scry_core::DEFAULT_TAB_FONT_SIZE_PT, 16] {
            let (row1_top, row1_bottom) = sidebar_tab_row_y_bounds(1, font_size);
            let row1_h = row1_bottom - row1_top;
            assert!(row1_h > 20.0);

            assert_eq!(
                Sidebar::hit_test_drop_target(&tree, t0, row1_top + row1_h * 0.15, font_size),
                Some(DropTarget {
                    target_id: t1,
                    position: DropPosition::Before,
                }),
                "top third of row 1 must hit-test Before at font_size={font_size}"
            );
            assert_eq!(
                Sidebar::hit_test_drop_target(&tree, t0, row1_top + row1_h * 0.50, font_size),
                Some(DropTarget {
                    target_id: t1,
                    position: DropPosition::Into,
                }),
                "middle third of row 1 must hit-test Into at font_size={font_size}"
            );
            assert_eq!(
                Sidebar::hit_test_drop_target(&tree, t0, row1_top + row1_h * 0.85, font_size),
                Some(DropTarget {
                    target_id: t1,
                    position: DropPosition::After,
                }),
                "bottom third of row 1 must hit-test After at font_size={font_size}"
            );

            let (_row2_top, row2_bottom) = sidebar_tab_row_y_bounds(2, font_size);
            assert_eq!(
                Sidebar::hit_test_drop_target(&tree, t0, row2_bottom + 20.0, font_size),
                Some(DropTarget {
                    target_id: t0,
                    position: DropPosition::RootEnd,
                }),
                "below last row must hit-test RootEnd at font_size={font_size}"
            );
        }

        let (top_default, _) = sidebar_tab_row_y_bounds_scaled(
            0,
            scry_core::DEFAULT_TAB_FONT_SIZE_PT,
            scry_core::DEFAULT_UI_FONT_SIZE_PT,
        );
        let (top_large_ui, _) = sidebar_tab_row_y_bounds_scaled(
            0,
            scry_core::DEFAULT_TAB_FONT_SIZE_PT,
            24,
        );
        assert!(
            top_large_ui > top_default + 10.0,
            "tabs_start_y must shift downward when ui_font_size grows to 24pt: default={top_default}, large={top_large_ui}"
        );
    }
}
