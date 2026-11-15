use iced::Element;

pub use bough_iced::sidebar::{
    DropPosition, DropTarget, SIDEBAR_URL_INPUT_ID, SidebarActionSpec, SidebarHeaderButton,
    TAB_RENAME_INPUT_ID, TabBlinkState, is_tab_title_cut_off, truncate_tab_title,
};

use crate::model::tab::{TabId, TabTree};

/// `rschan`-specific header actions injected into [`bough_iced::Sidebar`]'s top action row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RschanSidebarAction {
    OpenArchives,
    OpenSettings,
}

pub type SidebarMessage = bough_iced::SidebarMessage<RschanSidebarAction>;

pub struct SidebarViewParams<'a> {
    pub tab_tree: &'a TabTree,
    pub url_input: &'a str,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: &'a str,
    pub is_history_open: bool,
    pub drop_target: Option<DropTarget>,
}

pub struct Sidebar;

impl Sidebar {
    pub fn hit_test_drop_target(
        tab_tree: &TabTree,
        dragged_id: TabId,
        cursor_y: f32,
    ) -> Option<DropTarget> {
        bough_iced::Sidebar::hit_test_drop_target(tab_tree, dragged_id, cursor_y)
    }

    pub fn view<'a>(
        app: &'a crate::gui::app::IcedApp,
        width: f32,
    ) -> Element<'a, SidebarMessage> {
        let drop_target = if app.drop_target_window.is_none()
            || app.drop_target_window == app.main_window_id
        {
            app.drop_target
        } else {
            None
        };
        Self::view_for_window(
            app,
            SidebarViewParams {
                tab_tree: &app.tab_tree,
                url_input: &app.sidebar_url_input,
                context_menu_tab: app.context_menu_tab,
                renaming_tab: app.renaming_tab,
                renaming_title: &app.renaming_title,
                is_history_open: app.is_history_open,
                drop_target,
            },
            width,
        )
    }

    pub fn view_for_window<'a>(
        app: &'a crate::gui::app::IcedApp,
        params: SidebarViewParams<'a>,
        width: f32,
    ) -> Element<'a, SidebarMessage> {
        let header_buttons = vec![
            SidebarHeaderButton::Host(SidebarActionSpec {
                icon: "💾".to_string(),
                label: "Archive".to_string(),
                is_active: false,
                action: RschanSidebarAction::OpenArchives,
            }),
            SidebarHeaderButton::HistoryToggle,
            SidebarHeaderButton::Host(SidebarActionSpec {
                icon: "⚙".to_string(),
                label: "Settings".to_string(),
                is_active: app.settings_modal.is_open,
                action: RschanSidebarAction::OpenSettings,
            }),
        ];

        bough_iced::Sidebar::view_for_window(
            bough_iced::SidebarViewParams {
                tab_tree: params.tab_tree,
                history_tree: &app.tab_tree,
                url_input: params.url_input,
                url_placeholder: "Open /board/ or URL...",
                header_buttons,
                dragged_tab: app.dragged_tab,
                drop_target: params.drop_target,
                context_menu_tab: params.context_menu_tab,
                renaming_tab: params.renaming_tab,
                renaming_title: params.renaming_title,
                is_history_open: params.is_history_open,
                palette: app.active_palette,
                tab_blink: app.tab_blink.as_ref(),
            },
            width,
        )
    }
}
