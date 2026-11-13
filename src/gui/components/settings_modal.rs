use std::collections::HashMap;
use iced::Widget;
use iced::widget::{
    button, column, container, pick_list, row, scrollable, text, text_editor, text_input, Space,
};
use iced::{Alignment, Element, Length};

use crate::gui::theme::AppPalette;
use crate::model::command::default_keybinds;
use crate::model::settings::{AppSettings, CustomColors, ScreenshotStorageMode};
use crate::model::tab::TabTree;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Auth,
    Storage,
    Theme,
    Keybinds,
    Filters,
}

impl SettingsTab {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Auth,
        Self::Storage,
        Self::Theme,
        Self::Keybinds,
        Self::Filters,
    ];

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn from_index(idx: usize) -> Option<Self> {
        Self::ALL.get(idx).copied()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "⚙ General",
            Self::Auth => "🔐 Auth & Posting",
            Self::Storage => "💾 Storage",
            Self::Theme => "🎨 Theme",
            Self::Keybinds => "⌨ Keybinds",
            Self::Filters => "🔍 Filters",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General Preferences & Screenshots",
            Self::Auth => "Authentication, Cookies & Posting Defaults",
            Self::Storage => "Local Storage & Configuration Paths",
            Self::Theme => "Theme Presets & Custom Palette",
            Self::Keybinds => "Keyboard Shortcuts",
            Self::Filters => "Post Filters (4chan X Compatible)",
        }
    }
}

#[derive(Debug, Clone)]
pub enum SettingsMessage {
    Open,
    Close,
    TabSelected(SettingsTab),
    ThemeSelected(String),
    CustomColorInputChanged { field: String, value: String },
    ResetCustomColors(String),
    StorageInputChanged(String),
    SaveStorageDirectory,
    ResetStorageDirectoryToDefault,
    OpenStorageDirectoryInFileManager,
    ConfigInputChanged(String),
    SaveConfigPath,
    ResetConfigPathToDefault,
    SessionInputChanged(String),
    SaveSessionPath,
    ResetSessionPathToDefault,
    ToggleAutoArchive,
    ToggleAutoUpdate,
    ToggleScreenshotSaveToArchive,
    ToggleScreenshotCopyToClipboard,
    ScreenshotStorageModeSelected(ScreenshotStorageMode),
    ScreenshotsInputChanged(String),
    SaveScreenshotsDirectory,
    ResetScreenshotsDirectoryToDefault,
    OpenScreenshotsDirectoryInFileManager,
    AutoUpdateIntervalInputChanged(String),
    IncreaseAutoUpdateInterval,
    DecreaseAutoUpdateInterval,
    ResetAutoUpdateInterval,
    IncreaseFontSize,
    DecreaseFontSize,
    ResetFontSize,
    OpCommentMaxHeightInputChanged(String),
    IncreaseOpCommentMaxHeight,
    DecreaseOpCommentMaxHeight,
    ResetOpCommentMaxHeight,
    KeybindSearchChanged(String),
    ResetKeybindsToDefault,
    ResetSingleActionKeybind(String),
    UpdateActionKeybinds { action: String, keys_str: String },
    FilterCategorySelected(String),
    FilterAction(text_editor::Action),
    UpdatePostFilter { category: String, filter_text: String },
    ClearFilterCategory(String),
    SavePostFilters,
    PassTokenChanged(String),
    PassPinChanged(String),
    LoginPass,
    PassLoginCompleted(Result<crate::model::api::PassAuthOutcome, String>),
    RawCookieInputChanged(String),
    ImportRawCookies,
    PasteHeadersFromClipboard,
    OpenEmailVerificationSignIn,
    ClearCookies,
    UserAgentChanged(String),
    DefaultNameChanged(String),
    DeletionPasswordChanged(String),
    SavePostingDefaults,
}

pub struct SettingsModalState {
    pub is_open: bool,
    pub active_tab: SettingsTab,
    pub active_filter_category: String,
    pub storage_input: String,
    pub screenshots_input: String,
    pub config_input: String,
    pub session_input: String,
    pub status_message: Option<String>,
    pub status_message_tab: Option<SettingsTab>,
    pub keybind_search_input: String,
    pub keybind_inputs: HashMap<String, String>,
    pub filter_inputs: HashMap<String, text_editor::Content>,
    pub default_editor_content: text_editor::Content,
    pub pass_token_input: String,
    pub pass_pin_input: String,
    pub raw_cookie_input: String,
    pub user_agent_input: String,
    pub default_name_input: String,
    pub deletion_password_input: String,
    pub auto_update_interval_input: String,
    pub op_comment_max_height_input: String,
    pub is_authenticating_pass: bool,
    pub active_cookie_names: Vec<String>,
    pub has_active_pass: bool,
    pub has_posting_cookie: bool,
    pub has_captcha_ticket: bool,
}

impl Default for SettingsModalState {
    fn default() -> Self {
        Self::new(&AppSettings::default())
    }
}

impl SettingsModalState {
    pub fn new(settings: &AppSettings) -> Self {
        let storage_input = settings.storage_directory.to_string_lossy().to_string();
        let screenshots_input = settings.screenshots_directory.to_string_lossy().to_string();
        let config_input = settings
            .config_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| AppSettings::settings_file_path().to_string_lossy().to_string());
        let session_input = settings
            .session_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| TabTree::session_file_path().to_string_lossy().to_string());
        let mut filter_inputs = HashMap::new();
        for (cat, text) in &settings.post_filters {
            filter_inputs.insert(cat.clone(), text_editor::Content::with_text(text));
        }

        Self {
            is_open: false,
            active_tab: SettingsTab::General,
            active_filter_category: "comment".to_string(),
            storage_input,
            screenshots_input,
            config_input,
            session_input,
            status_message: None,
            status_message_tab: None,
            keybind_search_input: String::new(),
            keybind_inputs: HashMap::new(),
            filter_inputs,
            default_editor_content: text_editor::Content::new(),
            pass_token_input: String::new(),
            pass_pin_input: String::new(),
            raw_cookie_input: String::new(),
            user_agent_input: settings.user_agent.clone(),
            default_name_input: settings.default_post_name.clone(),
            deletion_password_input: settings.deletion_password.clone(),
            auto_update_interval_input: settings.effective_auto_update_interval_secs().to_string(),
            op_comment_max_height_input: (settings.effective_op_comment_max_height().round() as u32)
                .to_string(),
            is_authenticating_pass: false,
            active_cookie_names: Vec::new(),
            has_active_pass: false,
            has_posting_cookie: false,
            has_captcha_ticket: false,
        }
    }

    pub fn sync_cookies(&mut self, cookie_store: &crate::model::cookie_store::CookieStore) {
        self.active_cookie_names = cookie_store.cookie_names();
        self.has_active_pass = cookie_store.has_active_pass();
        self.has_posting_cookie = cookie_store.has_posting_cookie();
        self.has_captcha_ticket = cookie_store
            .captcha_ticket
            .as_ref()
            .map(|t| !t.trim().is_empty())
            .unwrap_or(false);
    }

    /// Opens the settings modal and synchronizes all transient text/editor buffers from `settings`.
    pub fn open(&mut self, settings: &AppSettings) {
        self.is_open = true;
        self.storage_input = settings.storage_directory.to_string_lossy().to_string();
        self.screenshots_input = settings.screenshots_directory.to_string_lossy().to_string();
        self.config_input = settings
            .config_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| AppSettings::settings_file_path().to_string_lossy().to_string());
        self.session_input = settings
            .session_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| TabTree::session_file_path().to_string_lossy().to_string());
        self.user_agent_input = settings.user_agent.clone();
        self.default_name_input = settings.default_post_name.clone();
        self.deletion_password_input = settings.deletion_password.clone();
        self.auto_update_interval_input = settings.effective_auto_update_interval_secs().to_string();
        self.op_comment_max_height_input =
            (settings.effective_op_comment_max_height().round() as u32).to_string();
        self.clear_status();
        self.keybind_inputs.clear();
        for (action, chords) in &settings.keybinds {
            self.keybind_inputs.insert(action.clone(), chords.join(", "));
        }
        self.filter_inputs.clear();
        for (cat, text) in &settings.post_filters {
            self.filter_inputs
                .insert(cat.clone(), text_editor::Content::with_text(text));
        }
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.clear_status();
    }

    pub fn set_status(&mut self, tab: SettingsTab, message: impl Into<String>) {
        self.status_message = Some(message.into());
        self.status_message_tab = Some(tab);
    }

    pub fn clear_status(&mut self) {
        self.status_message = None;
        self.status_message_tab = None;
    }

    pub fn status_for_tab(&self, tab: SettingsTab) -> Option<&str> {
        if self.status_message_tab == Some(tab) {
            self.status_message.as_deref()
        } else {
            None
        }
    }

    pub fn sync_keybind_inputs(&mut self, settings: &AppSettings) {
        self.keybind_inputs.clear();
        for (action, chords) in &settings.keybinds {
            self.keybind_inputs.insert(action.clone(), chords.join(", "));
        }
    }
}

pub struct SettingsModal;

impl SettingsModal {
    pub const ACTION_ITEMS: &'static [(&'static str, &'static str)] = &[
        ("increase_indent", "Indent Tab (Make Child)"),
        ("decrease_indent", "Outdent Tab (Promote)"),
        ("move_tab_up", "Move Tab Up"),
        ("move_tab_down", "Move Tab Down"),
        ("collapse_active_tab", "Collapse Active Tab"),
        ("expand_active_tab", "Expand Active Tab"),
        ("navigate_next", "Navigate Next Post"),
        ("navigate_prev", "Navigate Prev Post"),
        ("navigate_top", "Navigate First Post (Top)"),
        ("navigate_bottom", "Navigate Last Post (Bottom)"),
        ("navigate_next_nested", "Select Next Nested Reply"),
        ("navigate_prev_nested", "Select Prev Nested Reply"),
        ("jump_backward", "Jump Backward in Jump List"),
        ("jump_forward", "Jump Forward in Jump List"),
        ("open_selected", "Open Selected"),
        ("open_thread_background", "Open Thread in Background"),
        ("toggle_images_only", "Toggle Images Only Mode"),
        ("toggle_gallery", "Toggle Gallery Mode"),
        ("toggle_selected_only", "Toggle Selected Posts Mode"),
        ("toggle_catalog", "Toggle Board Index / Catalog"),
        ("cycle_catalog_sort", "Cycle Catalog Sort Mode"),
        ("next_page", "Next Board Index Page"),
        ("prev_page", "Previous Board Index Page"),
        ("toggle_inline_expand", "Expand Selected Media"),
        ("toggle_all_inline_expand", "Expand All Media"),
        ("toggle_video_playback", "Play / Pause Video"),
        ("toggle_video_mute", "Toggle Video Mute"),
        ("toggle_post_nesting", "Toggle Root Post Nesting / Expand OP Post"),
        ("toggle_sub_nesting", "Toggle Sub-Post Nesting / Expand All OP Posts"),
        ("copy_post_text", "Copy Post Text"),
        ("copy_post_media", "Copy Post Media (Original)"),
        ("open_image_external", "Open Image External"),
        ("open_file_explorer", "Open Archive Folder in File Manager"),
        ("scroll_selected_to_top", "Scroll Selected to Top"),
        ("scroll_selected_to_bottom", "Scroll Selected to Bottom"),
        ("refresh_view", "Refresh View"),
        ("refresh_all_threads", "Refresh All Threads"),
        ("toggle_auto_update", "Toggle Auto-Update"),
        ("close_active_tab", "Close Active Tab"),
        ("new_tab", "New Tab"),
        ("new_container", "New Container Tab"),
        ("select_next_tab", "Select Next Tab"),
        ("select_prev_tab", "Select Previous Tab"),
        ("switch_parent_tab", "Select Parent Tab"),
        ("switch_child_tab", "Select First Child Tab"),
        ("switch_next_sibling_tab", "Select Next Sibling Tab"),
        ("switch_prev_sibling_tab", "Select Previous Sibling Tab"),
        ("toggle_sidebar", "Toggle Sidebar"),
        ("open_search", "Open Search"),
        ("find_next", "Find Next Search Match"),
        ("find_prev", "Find Previous Search Match"),
        ("scroll_view_up", "Scroll View Up"),
        ("scroll_view_down", "Scroll View Down"),
        ("scroll_view_page_up", "Scroll View Page Up"),
        ("scroll_view_page_down", "Scroll View Page Down"),
        ("increase_font_size", "Increase Font Size"),
        ("decrease_font_size", "Decrease Font Size"),
        ("reset_font_size", "Reset Font Size"),
        ("rename_active_tab", "Rename Tab"),
        ("focus_url_input", "Focus URL Input"),
        ("focus_filter_input", "Focus Filter Posts Input"),
        ("open_settings", "Open Settings"),
        ("open_archive", "Open Local Archive"),
        ("archive_cycle_board", "Scroll Post Body to Bottom / Archive: Cycle Board"),
        ("archive_rescan", "Archive: Rescan Local Archive"),
        ("archive_toggle_full_media", "Archive: Toggle Full Media Filter"),
        ("quote_selected_post", "Quote Selected Post into Reply"),
        ("toggle_quick_reply", "Toggle Quick Reply / New Thread"),
        ("load_captcha", "Load / Reload CAPTCHA"),
        ("toggle_post_preview", "Toggle Post Edit / Preview"),
        ("toggle_captcha_focus", "Toggle Editor / CAPTCHA Focus"),
        ("submit_post", "Submit Post / Reply"),
        ("delete_selected_post", "Delete Selected Post / Thread"),
        ("toggle_post_you", "Toggle (You) on Selected Post"),
        ("navigate_next_you_reply", "Jump to Next (You) Post / Reply"),
        ("navigate_prev_you_reply", "Jump to Prev (You) Post / Reply"),
        ("jump_to_new_posts", "Jump to First New Post"),
        ("toggle_post_selection", "Mark / Unmark Post for Screenshot"),
        ("screenshot_selected_posts", "Screenshot Focused / Selected Post(s)"),
        ("screenshot_thread", "Screenshot Entire Thread / Container"),
        ("close_overlay", "Close Overlay / Modal"),
    ];

    pub const KEYBIND_SECTIONS: &'static [(&'static str, &'static [(&'static str, &'static str)])] = &[
        (
            "TAB TREE & SIDEBAR",
            &[
                ("new_tab", "New Tab"),
                ("new_container", "New Container Tab"),
                ("close_active_tab", "Close Active Tab"),
                ("rename_active_tab", "Rename Tab"),
                ("select_next_tab", "Select Next Tab"),
                ("select_prev_tab", "Select Previous Tab"),
                ("switch_parent_tab", "Select Parent Tab"),
                ("switch_child_tab", "Select First Child Tab"),
                ("switch_next_sibling_tab", "Select Next Sibling Tab"),
                ("switch_prev_sibling_tab", "Select Previous Sibling Tab"),
                ("collapse_active_tab", "Collapse Active Tab"),
                ("expand_active_tab", "Expand Active Tab"),
                ("increase_indent", "Indent Tab (Make Child)"),
                ("decrease_indent", "Outdent Tab (Promote)"),
                ("move_tab_up", "Move Tab Up"),
                ("move_tab_down", "Move Tab Down"),
                ("toggle_sidebar", "Toggle Sidebar"),
            ],
        ),
        (
            "POST & THREAD NAVIGATION",
            &[
                ("navigate_next", "Navigate Next Post"),
                ("navigate_prev", "Navigate Prev Post"),
                ("navigate_top", "Navigate First Post (Top)"),
                ("navigate_bottom", "Navigate Last Post (Bottom)"),
                ("navigate_next_nested", "Select Next Nested Reply"),
                ("navigate_prev_nested", "Select Prev Nested Reply"),
                ("toggle_post_nesting", "Toggle Root Post Nesting / Expand OP Post"),
                ("toggle_sub_nesting", "Toggle Sub-Post Nesting / Expand All OP Posts"),
                ("jump_to_new_posts", "Jump to First New Post"),
                ("jump_backward", "Jump Backward in Jump List"),
                ("jump_forward", "Jump Forward in Jump List"),
                ("scroll_selected_to_top", "Scroll Selected to Top"),
                ("scroll_selected_to_bottom", "Scroll Selected to Bottom"),
                ("scroll_view_up", "Scroll View Up"),
                ("scroll_view_down", "Scroll View Down"),
                ("scroll_view_page_up", "Scroll View Page Up"),
                ("scroll_view_page_down", "Scroll View Page Down"),
                ("open_selected", "Open Selected"),
                ("open_thread_background", "Open Thread in Background"),
                ("next_page", "Next Board Index Page"),
                ("prev_page", "Previous Board Index Page"),
            ],
        ),
        (
            "VIEW MODES, MEDIA & APPEARANCE",
            &[
                ("toggle_catalog", "Toggle Board Index / Catalog"),
                ("cycle_catalog_sort", "Cycle Catalog Sort Mode"),
                ("toggle_images_only", "Toggle Images Only Mode"),
                ("toggle_gallery", "Toggle Gallery Mode"),
                ("toggle_selected_only", "Toggle Selected Posts Mode"),
                ("toggle_inline_expand", "Expand Selected Media"),
                ("toggle_all_inline_expand", "Expand All Media"),
                ("toggle_video_playback", "Play / Pause Video"),
                ("toggle_video_mute", "Toggle Video Mute"),
                ("open_image_external", "Open Image External"),
                ("copy_post_text", "Copy Post Text"),
                ("copy_post_media", "Copy Post Media (Original)"),
                ("increase_font_size", "Increase Font Size"),
                ("decrease_font_size", "Decrease Font Size"),
                ("reset_font_size", "Reset Font Size"),
            ],
        ),
        (
            "POSTING, (YOU) & DELETION",
            &[
                ("toggle_quick_reply", "Toggle Quick Reply / New Thread"),
                ("quote_selected_post", "Quote Selected Post into Reply"),
                ("load_captcha", "Load / Reload CAPTCHA"),
                ("toggle_post_preview", "Toggle Post Edit / Preview"),
                ("toggle_captcha_focus", "Toggle Editor / CAPTCHA Focus"),
                ("submit_post", "Submit Post / Reply"),
                ("delete_selected_post", "Delete Selected Post / Thread"),
                ("toggle_post_you", "Toggle (You) on Selected Post"),
                ("navigate_next_you_reply", "Jump to Next (You) Post / Reply"),
                ("navigate_prev_you_reply", "Jump to Prev (You) Post / Reply"),
            ],
        ),
        (
            "SCREENSHOTS",
            &[
                ("toggle_post_selection", "Mark / Unmark Post for Screenshot"),
                ("screenshot_selected_posts", "Screenshot Focused / Selected Post(s)"),
                ("screenshot_thread", "Screenshot Entire Thread / Container"),
            ],
        ),
        (
            "SEARCH, ARCHIVE & APPLICATION",
            &[
                ("focus_url_input", "Focus URL Input"),
                ("focus_filter_input", "Focus Filter Posts Input"),
                ("open_search", "Open Search"),
                ("find_next", "Find Next Search Match"),
                ("find_prev", "Find Previous Search Match"),
                ("refresh_view", "Refresh View"),
                ("refresh_all_threads", "Refresh All Threads"),
                ("toggle_auto_update", "Toggle Auto-Update"),
                ("open_archive", "Open Local Archive"),
                ("archive_cycle_board", "Scroll Post Body to Bottom / Archive: Cycle Board"),
                ("archive_rescan", "Archive: Rescan Local Archive"),
                ("archive_toggle_full_media", "Archive: Toggle Full Media Filter"),
                ("open_file_explorer", "Open Archive Folder in File Manager"),
                ("open_settings", "Open Settings"),
                ("close_overlay", "Close Overlay / Modal"),
            ],
        ),
    ];

    pub fn count_active_filter_rules(text: &str) -> usize {
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .count()
    }

    pub fn view<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        palette: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *palette;

        // Top Header Bar
        let title_row = row![
            text("⚙ Application Settings").size(16).color(p.text_primary),
            Space::new().width(Length::Fill),
            button(text("✕").size(14).color(p.text_muted))
                .padding([2, 8])
                .style(move |_theme, status| {
                    let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                    iced::widget::button::Style {
                        background: if is_hovered {
                            Some(p.bg_card_hover.into())
                        } else {
                            None
                        },
                        text_color: if is_hovered {
                            p.text_primary
                        } else {
                            p.text_muted
                        },
                        border: iced::Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                })
                .on_press(SettingsMessage::Close),
        ]
        .align_y(Alignment::Center);

        // Left Category Navigation Rail
        let active_tab = state.active_tab;
        let mut nav_col = column![].spacing(4).width(Length::Fixed(170.0));
        for tab in SettingsTab::ALL {
            let is_active = active_tab == tab;
            let nav_btn = button(
                row![
                    text(tab.label()).size(12).color(if is_active {
                        p.text_primary
                    } else {
                        p.text_secondary
                    }),
                    Space::new().width(Length::Fill),
                ]
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: if is_active {
                        Some(p.accent.into())
                    } else if is_hovered {
                        Some(p.bg_card_hover.into())
                    } else {
                        Some(p.bg_card.into())
                    },
                    text_color: if is_active || is_hovered {
                        p.text_primary
                    } else {
                        p.text_secondary
                    },
                    border: iced::Border {
                        color: if is_active {
                            p.accent
                        } else if is_hovered {
                            p.border_color
                        } else {
                            p.border_subtle
                        },
                        width: 1.0,
                        radius: 5.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(SettingsMessage::TabSelected(tab));

            nav_col = nav_col.push(nav_btn.boxed());
        }

        nav_col = nav_col.push(Space::new().height(Length::Fill).boxed());
        nav_col = nav_col.push(
            container(
                text("Switch tabs:\nCtrl+Tab / Alt+1..6")
                    .size(10)
                    .color(p.text_muted),
            )
            .padding([6, 8])
            .width(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color: p.border_subtle,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed(),
        );

        // Active Tab Detail Content
        let tab_body: Element<'a, SettingsMessage> = match state.active_tab {
            SettingsTab::General => Self::view_general_tab(state, settings, &p),
            SettingsTab::Auth => Self::view_auth_tab(state, settings, &p),
            SettingsTab::Storage => Self::view_storage_tab(state, settings, &p),
            SettingsTab::Theme => Self::view_theme_tab(settings, &p),
            SettingsTab::Keybinds => Self::view_keybinds_tab(state, settings, &p),
            SettingsTab::Filters => Self::view_filters_tab(state, settings, &p),
        };

        let scrollable_detail = scrollable(
            container(tab_body)
                .width(Length::Fill)
                .padding(iced::Padding {
                    top: 0.0,
                    right: 12.0,
                    bottom: 4.0,
                    left: 0.0,
                }),
        )
        .auto_scroll(true)
        .height(Length::Fill);

        let detail_pane = column![
            text(state.active_tab.title())
                .size(14)
                .color(p.text_primary),
            scrollable_detail,
        ]
        .spacing(10)
        .width(Length::Fill)
        .height(Length::Fill);

        let body_split = row![
            nav_col,
            container(Space::new().width(Length::Fixed(1.0)).height(Length::Fill))
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.border_color.into()),
                    ..Default::default()
                }),
            detail_pane,
        ]
        .spacing(14)
        .height(Length::Fixed(440.0));

        // Persistent Footer Bar with Scoped Status Message + Done Button
        let status_element: Element<'a, SettingsMessage> =
            if let Some(msg) = state.status_for_tab(state.active_tab) {
                Self::view_status_badge(msg, &p)
            } else {
                Space::new().width(Length::Shrink).boxed()
            };

        let close_btn = button(text("Done").size(12).color(p.text_primary))
            .padding([6, 18])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if is_hovered {
                            p.accent_hover
                        } else {
                            p.accent
                        }
                        .into(),
                    ),
                    text_color: p.text_primary,
                    border: iced::Border {
                        radius: 4.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            })
            .on_press(SettingsMessage::Close);

        let footer = row![status_element, Space::new().width(Length::Fill), close_btn]
            .align_y(Alignment::Center)
            .spacing(10);

        let divider_h = || {
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                move |_theme| iced::widget::container::Style {
                    background: Some(p.border_color.into()),
                    ..Default::default()
                },
            )
        };

        let modal_content = column![
            title_row,
            divider_h(),
            body_split,
            divider_h(),
            footer,
        ]
        .spacing(10);

        let modal_card = container(modal_content)
            .width(Length::Fixed(780.0))
            .padding(18)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_surface.into()),
                border: iced::Border {
                    color: p.accent,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            });

        container(modal_card)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(|_theme| iced::widget::container::Style {
                background: Some(iced::Color::from_rgba(0.0, 0.0, 0.0, 0.75).into()),
                ..Default::default()
            })
            .boxed()
    }

    fn view_general_tab<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

        // 1. Card: Browsing & Appearance
        let font_controls = row![
            text(format!("{:.1}x", settings.post_font_scale))
                .size(12)
                .color(p.text_primary),
            Self::stepper_button("－", SettingsMessage::DecreaseFontSize, &p),
            Self::stepper_button("＋", SettingsMessage::IncreaseFontSize, &p),
            Self::reset_chip_button("Reset", SettingsMessage::ResetFontSize, &p),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let effective_op_max_h = settings.effective_op_comment_max_height();
        let op_max_h_status = if effective_op_max_h > 0.0 {
            format!("{:.0}px", effective_op_max_h)
        } else {
            "Unlimited".to_string()
        };

        let op_max_h_input = text_input("180", &state.op_comment_max_height_input)
            .on_input(SettingsMessage::OpCommentMaxHeightInputChanged)
            .padding([3, 6])
            .size(11)
            .width(Length::Fixed(54.0))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let op_height_controls = row![
            text(op_max_h_status).size(11).color(p.text_muted),
            op_max_h_input,
            Self::stepper_button("－20px", SettingsMessage::DecreaseOpCommentMaxHeight, &p),
            Self::stepper_button("＋20px", SettingsMessage::IncreaseOpCommentMaxHeight, &p),
            Self::reset_chip_button("Reset", SettingsMessage::ResetOpCommentMaxHeight, &p),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let appearance_card = Self::section_card(
            "BROWSING & APPEARANCE",
            Some("Typography scale and OP post preview height in Board Index & Archive views."),
            column![
                Self::setting_row(
                    "Post Font Scale",
                    Some("Scales post comments, headers, and inline nested replies (0.6x – 2.5x)."),
                    font_controls.boxed(),
                    &p,
                ),
                Self::setting_row(
                    "OP Post Max Height",
                    Some("Caps long OP comments in Index & Archive views (0 = unlimited)."),
                    op_height_controls.boxed(),
                    &p,
                ),
            ]
            .spacing(10)
            .boxed(),
            &p,
        );

        // 2. Card: Thread Updates & Archiving
        let archive_toggle = Self::toggle_button(
            settings.auto_archive,
            "Enabled",
            "Disabled",
            SettingsMessage::ToggleAutoArchive,
            &p,
        );

        let update_toggle = Self::toggle_button(
            settings.auto_update_threads,
            "Enabled",
            "Disabled",
            SettingsMessage::ToggleAutoUpdate,
            &p,
        );

        let interval_input = text_input("30", &state.auto_update_interval_input)
            .on_input(SettingsMessage::AutoUpdateIntervalInputChanged)
            .padding([3, 6])
            .size(11)
            .width(Length::Fixed(50.0))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let interval_controls = row![
            text(format!("{}s", settings.effective_auto_update_interval_secs()))
                .size(11)
                .color(p.text_muted),
            interval_input,
            Self::stepper_button("－5s", SettingsMessage::DecreaseAutoUpdateInterval, &p),
            Self::stepper_button("＋5s", SettingsMessage::IncreaseAutoUpdateInterval, &p),
            Self::reset_chip_button("Reset", SettingsMessage::ResetAutoUpdateInterval, &p),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let archiving_card = Self::section_card(
            "THREAD UPDATES & ARCHIVING",
            Some("Offline-first thread persistence and background polling interval."),
            column![
                Self::setting_row(
                    "Auto-Archive Viewed Threads",
                    Some("Automatically save viewed thread JSON, thumbnails, and archive.db metadata."),
                    archive_toggle,
                    &p,
                ),
                Self::setting_row(
                    "Auto-Update Open Threads",
                    Some("Poll open thread tabs in the background for new replies."),
                    update_toggle,
                    &p,
                ),
                Self::setting_row(
                    "Auto-Update Interval",
                    Some("Polling interval in seconds for active thread auto-refresh (10s – 3600s)."),
                    interval_controls.boxed(),
                    &p,
                ),
            ]
            .spacing(10)
            .boxed(),
            &p,
        );

        // 3. Card: Screenshots (Single Unified Home)
        let is_shot_hard_path = settings.screenshot_storage_mode == ScreenshotStorageMode::HardPath;
        let is_shot_relative =
            settings.screenshot_storage_mode == ScreenshotStorageMode::RelativeToData;

        let save_disk_toggle = Self::toggle_button(
            settings.screenshot_save_to_archive,
            "Save PNG to Disk",
            "Disk Save Off",
            SettingsMessage::ToggleScreenshotSaveToArchive,
            &p,
        );

        let copy_clip_toggle = Self::toggle_button(
            settings.screenshot_copy_to_clipboard,
            "Copy to Clipboard",
            "Clipboard Off",
            SettingsMessage::ToggleScreenshotCopyToClipboard,
            &p,
        );

        let mode_hard_btn = Self::segmented_choice_button(
            is_shot_hard_path,
            "Hard Path (Default)",
            SettingsMessage::ScreenshotStorageModeSelected(ScreenshotStorageMode::HardPath),
            &p,
        );

        let mode_rel_btn = Self::segmented_choice_button(
            is_shot_relative,
            "Relative to Archive / Thread",
            SettingsMessage::ScreenshotStorageModeSelected(ScreenshotStorageMode::RelativeToData),
            &p,
        );

        let mut screenshots_rows = column![
            Self::setting_row(
                "Capture Outputs",
                Some("Choose whether rendered post/thread screenshots are saved to disk and/or clipboard."),
                row![save_disk_toggle, copy_clip_toggle]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .boxed(),
                &p,
            ),
            Self::setting_row(
                "Storage Location Mode",
                Some("Hard Path uses one dedicated folder; Relative saves inside each thread's archive folder."),
                row![mode_hard_btn, mode_rel_btn]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .boxed(),
                &p,
            ),
        ]
        .spacing(10);

        if is_shot_hard_path {
            let is_dirty = state.screenshots_input.trim()
                != settings.screenshots_directory.to_string_lossy().as_ref();

            let screenshots_input = text_input(
                "Enter screenshots directory path...",
                &state.screenshots_input,
            )
            .on_input(SettingsMessage::ScreenshotsInputChanged)
            .on_submit(SettingsMessage::SaveScreenshotsDirectory)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

            let screenshots_actions = row![
                Self::save_path_button(
                    "💾 Save Path",
                    is_dirty,
                    SettingsMessage::SaveScreenshotsDirectory,
                    &p
                ),
                Self::action_button(
                    "📂 Open Folder",
                    SettingsMessage::OpenScreenshotsDirectoryInFileManager,
                    &p
                ),
                Self::reset_chip_button(
                    "↺ Default",
                    SettingsMessage::ResetScreenshotsDirectoryToDefault,
                    &p
                ),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            screenshots_rows = screenshots_rows.push(
                column![
                    screenshots_input,
                    row![
                        text(format!(
                            "Active: {}",
                            settings.screenshots_directory.display()
                        ))
                        .size(11)
                        .color(p.text_muted),
                        Space::new().width(Length::Fill),
                        screenshots_actions,
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                ]
                .spacing(6)
                .boxed(),
            );
        } else {
            screenshots_rows = screenshots_rows.push(
                text(format!(
                    "Active (Relative): {}/{{board}}/{{YYYY-MM}}/{{thread_no}}/screenshots/ (or {}/screenshots/ for mixed containers)",
                    settings.storage_directory.display(),
                    settings.storage_directory.display()
                ))
                .size(11)
                .color(p.text_muted)
                .boxed(),
            );
        }

        let screenshots_card = Self::section_card(
            "SCREENSHOTS",
            Some("Offscreen PNG rendering destinations and directory routing."),
            screenshots_rows.boxed(),
            &p,
        );

        column![appearance_card, archiving_card, screenshots_card]
            .spacing(12)
            .boxed()
    }

    fn view_auth_tab<'a>(
        state: &'a SettingsModalState,
        _settings: &'a AppSettings,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

        // 1. Card: Posting Defaults & Identity (Auto-Saved on edit)
        let def_name_input = text_input("Anonymous", &state.default_name_input)
            .on_input(SettingsMessage::DefaultNameChanged)
            .on_submit(SettingsMessage::SavePostingDefaults)
            .padding([6, 10])
            .size(12)
            .width(Length::FillPortion(1))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let del_pwd_input = text_input("Deletion password", &state.deletion_password_input)
            .on_input(SettingsMessage::DeletionPasswordChanged)
            .on_submit(SettingsMessage::SavePostingDefaults)
            .padding([6, 10])
            .size(12)
            .width(Length::FillPortion(1))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let ua_input = text_input("Browser User-Agent...", &state.user_agent_input)
            .on_input(SettingsMessage::UserAgentChanged)
            .on_submit(SettingsMessage::SavePostingDefaults)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let posting_card = Self::section_card(
            "POSTING DEFAULTS & USER-AGENT",
            Some("Saved automatically as you type. User-Agent must match your browser when importing cf_clearance."),
            column![
                row![
                    column![
                        text("Default Name").size(11).color(p.text_secondary),
                        def_name_input,
                    ]
                    .spacing(4)
                    .width(Length::FillPortion(1)),
                    column![
                        text("Deletion Password").size(11).color(p.text_secondary),
                        del_pwd_input,
                    ]
                    .spacing(4)
                    .width(Length::FillPortion(1)),
                ]
                .spacing(10),
                column![
                    text("HTTP User-Agent").size(11).color(p.text_secondary),
                    ua_input,
                ]
                .spacing(4),
            ]
            .spacing(8)
            .boxed(),
            &p,
        );

        // 2. Card: Session Status, Email Verification & Cookie Jar
        let email_badge = Self::status_pill(
            if state.has_posting_cookie {
                "✓ Email Verified (4chan_pass)"
            } else {
                "○ Email Unverified"
            },
            if state.has_posting_cookie {
                p.accent_green
            } else {
                p.accent_orange
            },
            &p,
        );

        let pass_badge = Self::status_pill(
            if state.has_active_pass {
                "✓ 4chan Pass Active"
            } else {
                "○ No 4chan Pass"
            },
            if state.has_active_pass {
                p.accent_green
            } else {
                p.text_muted
            },
            &p,
        );

        let ticket_badge = Self::status_pill(
            if state.has_captcha_ticket {
                "✓ Captcha Ticket Saved"
            } else {
                "○ No Captcha Ticket"
            },
            if state.has_captcha_ticket {
                p.accent_green
            } else {
                p.text_muted
            },
            &p,
        );

        let status_pills_row = row![email_badge, pass_badge, ticket_badge]
            .spacing(6)
            .align_y(Alignment::Center);

        let cookie_list_str = if state.active_cookie_names.is_empty() {
            "Stored cookies in cookies.json: None".to_string()
        } else {
            format!(
                "Stored cookies in cookies.json: {}",
                state.active_cookie_names.join(", ")
            )
        };

        let raw_cookie_input = text_input(
            "Paste 4chan_pass value, Cookie header, or Firefox DevTools Request Headers JSON...",
            &state.raw_cookie_input,
        )
        .on_input(SettingsMessage::RawCookieInputChanged)
        .on_submit(SettingsMessage::ImportRawCookies)
        .padding([6, 10])
        .size(12)
        .width(Length::Fill)
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let open_signin_btn = Self::action_button(
            "🌐 1. Open sys.4chan.org/signin",
            SettingsMessage::OpenEmailVerificationSignIn,
            &p,
        );

        let paste_clipboard_btn = Self::primary_button(
            "📋 2. Paste & Import Clipboard",
            SettingsMessage::PasteHeadersFromClipboard,
            &p,
        );

        let import_input_btn = Self::action_button(
            "📥 Import Input Box",
            SettingsMessage::ImportRawCookies,
            &p,
        );

        let clear_cookies_btn = button(text("🗑 Clear Cookies").size(11))
            .padding([5, 10])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if is_hovered {
                            p.danger_hover
                        } else {
                            p.danger
                        }
                        .into(),
                    ),
                    text_color: p.text_primary,
                    border: iced::Border {
                        radius: 4.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            })
            .on_press(SettingsMessage::ClearCookies);

        let cookies_card = Self::section_card(
            "EMAIL VERIFICATION & COOKIE JAR (cookies.json)",
            Some("To bypass IP range blocks, verify your email at sys.4chan.org/signin, copy the '4chan_pass' cookie or Request Headers JSON, and click Paste & Import."),
            column![
                status_pills_row,
                text(cookie_list_str).size(11).color(p.text_muted),
                raw_cookie_input,
                row![
                    open_signin_btn,
                    paste_clipboard_btn,
                    import_input_btn,
                    Space::new().width(Length::Fill),
                    clear_cookies_btn,
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .boxed(),
            &p,
        );

        // 3. Card: 4chan Pass Authentication
        let pass_token_input = text_input("4chan Pass Token (10 chars)", &state.pass_token_input)
            .on_input(SettingsMessage::PassTokenChanged)
            .padding([6, 10])
            .size(12)
            .width(Length::FillPortion(2))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let pass_pin_input = text_input("PIN", &state.pass_pin_input)
            .on_input(SettingsMessage::PassPinChanged)
            .on_submit(SettingsMessage::LoginPass)
            .padding([6, 10])
            .size(12)
            .width(Length::FillPortion(1))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let login_pass_btn = button(
            text(if state.is_authenticating_pass {
                "⏳ Authenticating..."
            } else {
                "🔑 Login 4chan Pass"
            })
            .size(11),
        )
        .padding([6, 12])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.accent.into()),
            text_color: p.text_primary,
            border: iced::Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .on_press_maybe(if state.is_authenticating_pass {
            None
        } else {
            Some(SettingsMessage::LoginPass)
        });

        let pass_card = Self::section_card(
            "4CHAN PASS LOGIN",
            Some("Authenticate directly with your 4chan Pass Token and PIN to bypass CAPTCHAs."),
            row![pass_token_input, pass_pin_input, login_pass_btn]
                .spacing(8)
                .align_y(Alignment::Center)
                .boxed(),
            &p,
        );

        column![posting_card, cookies_card, pass_card]
            .spacing(12)
            .boxed()
    }

    fn view_storage_tab<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

        // 1. Archive & Database Path Card
        let active_archive_str = settings.storage_directory.to_string_lossy();
        let archive_dirty = state.storage_input.trim() != active_archive_str.as_ref();

        let archive_input = text_input("Enter archive directory path...", &state.storage_input)
            .on_input(SettingsMessage::StorageInputChanged)
            .on_submit(SettingsMessage::SaveStorageDirectory)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let archive_card = Self::section_card(
            "LOCAL ARCHIVES & DATABASE (archive.db)",
            Some("Root directory for archived thread JSON, media files, and SQLite index. (Env override: RSCHAN_ARCHIVE_PATH)"),
            column![
                archive_input,
                row![
                    text(format!(
                        "Active: {} (DB: {})",
                        settings.storage_directory.display(),
                        settings.storage_directory.join("archive.db").display()
                    ))
                    .size(11)
                    .color(p.text_muted),
                    Space::new().width(Length::Fill),
                    Self::save_path_button(
                        "💾 Save Path",
                        archive_dirty,
                        SettingsMessage::SaveStorageDirectory,
                        &p
                    ),
                    Self::action_button(
                        "📂 Open Folder",
                        SettingsMessage::OpenStorageDirectoryInFileManager,
                        &p
                    ),
                    Self::reset_chip_button(
                        "↺ Default",
                        SettingsMessage::ResetStorageDirectoryToDefault,
                        &p
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .boxed(),
            &p,
        );

        // 2. Configuration File Path Card
        let active_config_path = settings
            .config_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| {
                AppSettings::settings_file_path()
                    .to_string_lossy()
                    .to_string()
            });
        let config_dirty = state.config_input.trim() != active_config_path;

        let config_input = text_input("Enter settings.json path...", &state.config_input)
            .on_input(SettingsMessage::ConfigInputChanged)
            .on_submit(SettingsMessage::SaveConfigPath)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let config_card = Self::section_card(
            "CONFIGURATION FILE (settings.json)",
            Some("Location of settings.json storing preferences, theme colors, keybinds, and filters. (Env override: RSCHAN_CONFIG_PATH)"),
            column![
                config_input,
                row![
                    text(format!("Active: {}", active_config_path))
                        .size(11)
                        .color(p.text_muted),
                    Space::new().width(Length::Fill),
                    Self::save_path_button(
                        "💾 Save Path",
                        config_dirty,
                        SettingsMessage::SaveConfigPath,
                        &p
                    ),
                    Self::reset_chip_button(
                        "↺ Default",
                        SettingsMessage::ResetConfigPathToDefault,
                        &p
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .boxed(),
            &p,
        );

        // 3. Tab Session State File Path Card
        let active_session_path = settings
            .session_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| TabTree::session_file_path().to_string_lossy().to_string());
        let session_dirty = state.session_input.trim() != active_session_path;

        let session_input =
            text_input("Enter tab_tree_session.json path...", &state.session_input)
                .on_input(SettingsMessage::SessionInputChanged)
                .on_submit(SettingsMessage::SaveSessionPath)
                .padding([6, 10])
                .size(12)
                .width(Length::Fill)
                .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let session_card = Self::section_card(
            "TAB SESSION STATE (tab_tree_session.json)",
            Some("Location of tab_tree_session.json persisting open tabs, hierarchy, and unread counters. (Env override: RSCHAN_SESSION_PATH)"),
            column![
                session_input,
                row![
                    text(format!("Active: {}", active_session_path))
                        .size(11)
                        .color(p.text_muted),
                    Space::new().width(Length::Fill),
                    Self::save_path_button(
                        "💾 Save Path",
                        session_dirty,
                        SettingsMessage::SaveSessionPath,
                        &p
                    ),
                    Self::reset_chip_button(
                        "↺ Default",
                        SettingsMessage::ResetSessionPathToDefault,
                        &p
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .boxed(),
            &p,
        );

        column![archive_card, config_card, session_card]
            .spacing(12)
            .boxed()
    }

    fn view_theme_tab<'a>(
        settings: &'a AppSettings,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

        let is_dark = settings.theme.eq_ignore_ascii_case("dark");
        let is_light = settings.theme.eq_ignore_ascii_case("light");
        let is_custom = settings.theme.eq_ignore_ascii_case("custom");

        let preset_row = row![
            Self::segmented_choice_button(
                is_dark,
                "🌙 Dark Preset",
                SettingsMessage::ThemeSelected("dark".to_string()),
                &p
            ),
            Self::segmented_choice_button(
                is_light,
                "☀️ Light Preset",
                SettingsMessage::ThemeSelected("light".to_string()),
                &p
            ),
            Self::segmented_choice_button(
                is_custom,
                "🎨 Custom Theme",
                SettingsMessage::ThemeSelected("custom".to_string()),
                &p
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let mut preset_card_col = column![preset_row.boxed()].spacing(8);

        if is_custom {
            let reset_row = row![
                text("Initialize Custom Palette From:")
                    .size(11)
                    .color(p.text_muted),
                Self::reset_chip_button(
                    "↺ Dark Preset Colors",
                    SettingsMessage::ResetCustomColors("dark".to_string()),
                    &p
                ),
                Self::reset_chip_button(
                    "↺ Light Preset Colors",
                    SettingsMessage::ResetCustomColors("light".to_string()),
                    &p
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            preset_card_col = preset_card_col.push(reset_row.boxed());
        }

        let preset_card = Self::section_card(
            "ACTIVE THEME PRESET",
            Some("Choose a built-in palette or switch to Custom Theme to edit all 19 semantic color tokens."),
            preset_card_col.boxed(),
            &p,
        );

        let mut col = column![preset_card].spacing(12);

        if is_custom {
            let colors = settings
                .custom_colors
                .clone()
                .unwrap_or_else(|| CustomColors::from_palette(&p));

            let groups = [
                (
                    "BACKGROUNDS (7 TOKENS)",
                    vec![
                        ("bg_base", "Base Canvas", colors.bg_base),
                        ("bg_surface", "Surface / Modal", colors.bg_surface),
                        ("bg_card", "Card (Even)", colors.bg_card),
                        ("bg_card_alt", "Card (Odd)", colors.bg_card_alt),
                        ("bg_card_hover", "Card Hover", colors.bg_card_hover),
                        ("bg_input", "Input / Nested", colors.bg_input),
                        ("bg_input_alt", "Nested Alt", colors.bg_input_alt),
                    ],
                ),
                (
                    "BORDERS (2 TOKENS)",
                    vec![
                        ("border_color", "Primary Border", colors.border_color),
                        ("border_subtle", "Subtle Border", colors.border_subtle),
                    ],
                ),
                (
                    "TEXT (3 TOKENS)",
                    vec![
                        ("text_primary", "Primary Text", colors.text_primary),
                        ("text_secondary", "Secondary Text", colors.text_secondary),
                        ("text_muted", "Muted Text", colors.text_muted),
                    ],
                ),
                (
                    "ACCENTS & STATUS (7 TOKENS)",
                    vec![
                        ("accent", "Primary Accent", colors.accent),
                        ("accent_hover", "Accent Hover", colors.accent_hover),
                        ("accent_green", "Greentext / Unread", colors.accent_green),
                        ("accent_orange", "Warning / (You)", colors.accent_orange),
                        ("danger", "Danger / 404", colors.danger),
                        ("danger_hover", "Danger Hover", colors.danger_hover),
                        ("match_highlight", "Search Match", colors.match_highlight),
                    ],
                ),
            ];

            for (group_title, tokens) in groups {
                let mut grid_col = column![].spacing(6);
                for pair in tokens.chunks(2) {
                    let mut pair_row = row![].spacing(12).align_y(Alignment::Center);
                    for (field, label, val) in pair {
                        let parsed_c = crate::gui::theme::hex_to_color(val).unwrap_or(p.accent);
                        let swatch = container(
                            Space::new()
                                .width(Length::Fixed(16.0))
                                .height(Length::Fixed(16.0)),
                        )
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(parsed_c.into()),
                            border: iced::Border {
                                color: p.border_color,
                                width: 1.0,
                                radius: 3.0.into(),
                            },
                            ..Default::default()
                        });

                        let field_str = (*field).to_string();
                        let input = text_input("#hex", val.clone())
                            .on_input(move |v| SettingsMessage::CustomColorInputChanged {
                                field: field_str.clone(),
                                value: v,
                            })
                            .padding([3, 6])
                            .size(11)
                            .width(Length::Fixed(82.0))
                            .style(move |_theme, status| {
                                crate::gui::theme::text_input_style(&p, status)
                            });

                        let cell = row![
                            swatch,
                            text(*label).size(11).color(p.text_secondary),
                            Space::new().width(Length::Fill),
                            input,
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center)
                        .width(Length::FillPortion(1));

                        pair_row = pair_row.push(cell.boxed());
                    }
                    if pair.len() == 1 {
                        pair_row = pair_row.push(Space::new().width(Length::FillPortion(1)).boxed());
                    }
                    grid_col = grid_col.push(pair_row.boxed());
                }

                col = col.push(Self::section_card(group_title, None, grid_col.boxed(), &p));
            }
        }

        col.boxed()
    }

    fn view_keybinds_tab<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        let defaults = default_keybinds();
        let query = state.keybind_search_input.trim().to_lowercase();

        let search_input = text_input(
            "Filter keybinds by action name or key chord (e.g. 'nested', 'screenshot', 'Ctrl+t')...",
            &state.keybind_search_input,
        )
        .on_input(SettingsMessage::KeybindSearchChanged)
        .padding([6, 10])
        .size(12)
        .width(Length::Fill)
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let reset_all_btn = Self::reset_chip_button(
            "↺ Reset All to Default",
            SettingsMessage::ResetKeybindsToDefault,
            &p,
        );

        let header_card = Self::section_card(
            "FILTER & MANAGE KEYBINDINGS",
            Some("Separate multiple chords with commas (e.g. 'j, Down'). Conflicting chords are automatically reassigned."),
            row![search_input, reset_all_btn]
                .spacing(8)
                .align_y(Alignment::Center)
                .boxed(),
            &p,
        );

        let mut sections_col = column![header_card].spacing(12);
        let mut total_matches = 0usize;

        for &(section_title, items) in Self::KEYBIND_SECTIONS {
            let mut section_rows = column![].spacing(6);
            let mut section_count = 0usize;

            for &(action, label) in items {
                let current_keys = state
                    .keybind_inputs
                    .get(action)
                    .cloned()
                    .unwrap_or_else(|| {
                        settings
                            .keybinds
                            .get(action)
                            .map(|v| v.join(", "))
                            .unwrap_or_default()
                    });

                if !query.is_empty()
                    && !label.to_lowercase().contains(&query)
                    && !action.to_lowercase().contains(&query)
                    && !current_keys.to_lowercase().contains(&query)
                {
                    continue;
                }

                section_count += 1;
                total_matches += 1;

                let default_chords = defaults.get(action).cloned().unwrap_or_default();
                let current_chords = settings.keybinds.get(action).cloned().unwrap_or_default();
                let is_modified = current_chords != default_chords;

                let action_cloned = action.to_string();
                let key_input = text_input("Unbound", current_keys)
                    .on_input(move |val| SettingsMessage::UpdateActionKeybinds {
                        action: action_cloned.clone(),
                        keys_str: val,
                    })
                    .padding([3, 8])
                    .size(11)
                    .width(Length::Fixed(175.0))
                    .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

                let reset_single: Element<'a, SettingsMessage> = if is_modified {
                    Self::reset_chip_button(
                        "↺",
                        SettingsMessage::ResetSingleActionKeybind(action.to_string()),
                        &p,
                    )
                } else {
                    Space::new().width(Length::Fixed(24.0)).boxed()
                };

                let row_item = row![
                    text(label).size(11).color(if is_modified {
                        p.accent
                    } else {
                        p.text_primary
                    }),
                    Space::new().width(Length::Fill),
                    key_input,
                    reset_single,
                ]
                .spacing(6)
                .align_y(Alignment::Center);

                section_rows = section_rows.push(row_item.boxed());
            }

            if section_count > 0 {
                sections_col = sections_col.push(Self::section_card(
                    section_title,
                    None,
                    section_rows.boxed(),
                    &p,
                ));
            }
        }

        if total_matches == 0 {
            sections_col = sections_col.push(
                container(
                    text(format!(
                        "No keybindings match '{}'.",
                        state.keybind_search_input
                    ))
                    .size(12)
                    .color(p.text_muted),
                )
                .padding(16)
                .width(Length::Fill)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_card.into()),
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
            );
        }

        sections_col.boxed()
    }

    fn view_filters_tab<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

        let mut total_rules = 0usize;
        let options: Vec<FilterCategoryOption> = FilterCategoryDisplay::ALL
            .iter()
            .map(|&category| {
                let key = category.as_key();
                let count = state
                    .filter_inputs
                    .get(key)
                    .map(|c| Self::count_active_filter_rules(&c.text()))
                    .or_else(|| {
                        settings
                            .post_filters
                            .get(key)
                            .map(|t| Self::count_active_filter_rules(t))
                    })
                    .unwrap_or(0);
                total_rules += count;
                FilterCategoryOption {
                    category,
                    rule_count: count,
                }
            })
            .collect();

        let selected_cat = FilterCategoryDisplay::from_key(&state.active_filter_category);
        let selected_opt = options
            .iter()
            .copied()
            .find(|o| o.category == selected_cat)
            .unwrap_or(FilterCategoryOption {
                category: selected_cat,
                rule_count: 0,
            });

        let cat_picker = pick_list(Some(selected_opt), options, |choice| choice.to_string())
            .on_select(|choice| {
                SettingsMessage::FilterCategorySelected(choice.category.as_key().to_string())
            })
            .padding([6, 10])
            .width(Length::Fill)
            .style(move |_theme, _status| iced::widget::pick_list::Style {
                text_color: p.text_primary,
                placeholder_color: p.text_muted,
                handle_color: p.accent,
                background: p.bg_input.into(),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
            });

        let clear_cat_btn = Self::reset_chip_button(
            "↺ Clear Category",
            SettingsMessage::ClearFilterCategory(state.active_filter_category.clone()),
            &p,
        );

        let total_badge = Self::status_pill(
            &format!("{} total active rules", total_rules),
            if total_rules > 0 {
                p.accent
            } else {
                p.text_muted
            },
            &p,
        );

        let editor_content = state
            .filter_inputs
            .get(&state.active_filter_category)
            .unwrap_or(&state.default_editor_content);

        let editor = text_editor(editor_content)
            .on_action(SettingsMessage::FilterAction)
            .height(Length::Fixed(250.0))
            .padding(10)
            .style(move |_theme, _status| iced::widget::text_editor::Style {
                background: p.bg_input.into(),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                placeholder: p.text_muted,
                value: p.text_primary,
                selection: p.accent,
            });

        let filters_card = Self::section_card(
            "4CHAN X FILTER RULES",
            Some("Enter one rule per line: /regex/flags; [boards:g,v;] [op:only|no;] [file:only|no;] [highlight]"),
            column![
                row![
                    text("Filter Field:").size(12).color(p.text_secondary),
                    cat_picker,
                    clear_cat_btn,
                    total_badge,
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                editor,
                text("Lines starting with # are comments. Rules are compiled and applied immediately as you type.")
                    .size(11)
                    .color(p.text_muted),
            ]
            .spacing(8)
            .boxed(),
            &p,
        );

        column![filters_card].spacing(12).boxed()
    }

    fn section_card<'a>(
        title: &'static str,
        subtitle: Option<&'static str>,
        body: Element<'a, SettingsMessage>,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        let mut header_col = column![text(title).size(11).color(p.accent)].spacing(2);
        if let Some(sub) = subtitle {
            header_col = header_col.push(text(sub).size(11).color(p.text_muted).boxed());
        }

        container(column![header_col, body].spacing(10))
            .width(Length::Fill)
            .padding(12)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_card.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    }

    fn setting_row<'a>(
        label: &'static str,
        description: Option<&'static str>,
        control: Element<'a, SettingsMessage>,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        let mut label_col = column![text(label).size(12).color(p.text_primary)].spacing(2);
        if let Some(desc) = description {
            label_col = label_col.push(text(desc).size(10).color(p.text_muted).boxed());
        }

        row![
            label_col.width(Length::Fill),
            control,
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .boxed()
    }

    fn toggle_button<'a>(
        enabled: bool,
        enabled_text: &'static str,
        disabled_text: &'static str,
        msg: SettingsMessage,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        let label = if enabled {
            format!("✓ {}", enabled_text)
        } else {
            format!("○ {}", disabled_text)
        };
        button(text(label).size(11))
            .padding([5, 10])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if enabled {
                            if is_hovered {
                                p.accent_hover
                            } else {
                                p.accent
                            }
                        } else if is_hovered {
                            p.bg_card_hover
                        } else {
                            p.bg_input
                        }
                        .into(),
                    ),
                    text_color: if enabled || is_hovered {
                        p.text_primary
                    } else {
                        p.text_secondary
                    },
                    border: iced::Border {
                        color: if enabled { p.accent } else { p.border_color },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(msg)
            .boxed()
    }

    fn segmented_choice_button<'a>(
        is_selected: bool,
        label: &'static str,
        msg: SettingsMessage,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        let text_label = if is_selected {
            format!("✓ {}", label)
        } else {
            format!("○ {}", label)
        };
        button(text(text_label).size(11))
            .padding([5, 10])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if is_selected {
                            if is_hovered {
                                p.accent_hover
                            } else {
                                p.accent
                            }
                        } else if is_hovered {
                            p.bg_card_hover
                        } else {
                            p.bg_input
                        }
                        .into(),
                    ),
                    text_color: if is_selected || is_hovered {
                        p.text_primary
                    } else {
                        p.text_secondary
                    },
                    border: iced::Border {
                        color: if is_selected { p.accent } else { p.border_color },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(msg)
            .boxed()
    }

    fn stepper_button<'a>(
        label: &'static str,
        msg: SettingsMessage,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        button(text(label).size(11))
            .padding([3, 8])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if is_hovered {
                            p.bg_card_hover
                        } else {
                            p.bg_input
                        }
                        .into(),
                    ),
                    text_color: p.text_primary,
                    border: iced::Border {
                        color: if is_hovered { p.accent } else { p.border_color },
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(msg)
            .boxed()
    }

    fn reset_chip_button<'a>(
        label: &'static str,
        msg: SettingsMessage,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        button(text(label).size(11))
            .padding([4, 8])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if is_hovered {
                            p.bg_card_hover
                        } else {
                            p.bg_input
                        }
                        .into(),
                    ),
                    text_color: if is_hovered {
                        p.text_primary
                    } else {
                        p.text_muted
                    },
                    border: iced::Border {
                        color: if is_hovered {
                            p.border_color
                        } else {
                            p.border_subtle
                        },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(msg)
            .boxed()
    }

    fn action_button<'a>(
        label: &'static str,
        msg: SettingsMessage,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        button(text(label).size(11))
            .padding([5, 10])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if is_hovered {
                            p.bg_card_hover
                        } else {
                            p.bg_input
                        }
                        .into(),
                    ),
                    text_color: p.text_primary,
                    border: iced::Border {
                        color: if is_hovered { p.accent } else { p.border_color },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(msg)
            .boxed()
    }

    fn primary_button<'a>(
        label: &'static str,
        msg: SettingsMessage,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        button(text(label).size(11))
            .padding([5, 10])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if is_hovered {
                            p.accent_hover
                        } else {
                            p.accent
                        }
                        .into(),
                    ),
                    text_color: p.text_primary,
                    border: iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(msg)
            .boxed()
    }

    fn save_path_button<'a>(
        label: &'static str,
        is_dirty: bool,
        msg: SettingsMessage,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        button(text(label).size(11))
            .padding([5, 10])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if is_dirty {
                            if is_hovered {
                                p.accent_hover
                            } else {
                                p.accent
                            }
                        } else if is_hovered {
                            p.bg_card_hover
                        } else {
                            p.bg_input
                        }
                        .into(),
                    ),
                    text_color: if is_dirty || is_hovered {
                        p.text_primary
                    } else {
                        p.text_secondary
                    },
                    border: iced::Border {
                        color: if is_dirty { p.accent } else { p.border_color },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(msg)
            .boxed()
    }

    fn status_pill<'a>(
        label: &str,
        color: iced::Color,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        container(text(label.to_string()).size(11).color(color))
            .padding([3, 8])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    }

    fn view_status_badge<'a>(msg: &'a str, palette: &AppPalette) -> Element<'a, SettingsMessage> {
        let p = *palette;
        container(text(msg).size(11).color(p.accent_green))
            .padding([4, 8])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color: p.accent_green,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterCategoryOption {
    pub category: FilterCategoryDisplay,
    pub rule_count: usize,
}

impl std::fmt::Display for FilterCategoryOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.rule_count > 0 {
            write!(f, "{} ({} active)", self.category, self.rule_count)
        } else {
            write!(f, "{}", self.category)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterCategoryDisplay {
    General,
    Comment,
    Subject,
    Name,
    Tripcode,
    UniqueId,
    PostNumber,
    PassDate,
    Capcode,
    Flag,
    Filename,
    Dimensions,
    Filesize,
    Md5,
}

impl FilterCategoryDisplay {
    pub const ALL: [Self; 14] = [
        Self::General,
        Self::Comment,
        Self::Subject,
        Self::Name,
        Self::Tripcode,
        Self::UniqueId,
        Self::PostNumber,
        Self::PassDate,
        Self::Capcode,
        Self::Flag,
        Self::Filename,
        Self::Dimensions,
        Self::Filesize,
        Self::Md5,
    ];

    pub fn as_key(&self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Comment => "comment",
            Self::Subject => "subject",
            Self::Name => "name",
            Self::Tripcode => "tripcode",
            Self::UniqueId => "id",
            Self::PostNumber => "postid",
            Self::PassDate => "pass",
            Self::Capcode => "capcode",
            Self::Flag => "flag",
            Self::Filename => "filename",
            Self::Dimensions => "dimensions",
            Self::Filesize => "filesize",
            Self::Md5 => "md5",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "general" => Self::General,
            "comment" => Self::Comment,
            "subject" => Self::Subject,
            "name" => Self::Name,
            "tripcode" => Self::Tripcode,
            "id" => Self::UniqueId,
            "postid" => Self::PostNumber,
            "pass" => Self::PassDate,
            "capcode" => Self::Capcode,
            "flag" => Self::Flag,
            "filename" => Self::Filename,
            "dimensions" => Self::Dimensions,
            "filesize" => Self::Filesize,
            "md5" => Self::Md5,
            _ => Self::Comment,
        }
    }
}

impl std::fmt::Display for FilterCategoryDisplay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::General => write!(f, "General (Subject, Name, Comment, Filename)"),
            Self::Comment => write!(f, "Comment"),
            Self::Subject => write!(f, "Subject"),
            Self::Name => write!(f, "Name"),
            Self::Tripcode => write!(f, "Tripcode"),
            Self::UniqueId => write!(f, "Unique ID"),
            Self::PostNumber => write!(f, "Post Number"),
            Self::PassDate => write!(f, "Pass Date"),
            Self::Capcode => write!(f, "Capcode"),
            Self::Flag => write!(f, "Country Flag"),
            Self::Filename => write!(f, "Filename"),
            Self::Dimensions => write!(f, "Image Dimensions"),
            Self::Filesize => write!(f, "Filesize"),
            Self::Md5 => write!(f, "Image MD5"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::command::AppCommand;

    #[test]
    fn test_settings_modal_action_items_cover_all_app_commands() {
        for &cmd in AppCommand::all() {
            let name = cmd.action_name();
            assert!(
                SettingsModal::ACTION_ITEMS
                    .iter()
                    .any(|&(action, _)| action == name),
                "AppCommand::{:?} ({}) is missing from SettingsModal::ACTION_ITEMS",
                cmd,
                name
            );
        }
        assert_eq!(
            SettingsModal::ACTION_ITEMS.len(),
            AppCommand::all().len(),
            "SettingsModal::ACTION_ITEMS length must match AppCommand::all().len()"
        );
    }

    #[test]
    fn test_keybind_sections_partition_all_action_items_exactly() {
        let mut seen = Vec::new();
        for &(_section, items) in SettingsModal::KEYBIND_SECTIONS {
            for &(action, _label) in items {
                assert!(
                    !seen.contains(&action),
                    "Duplicate action '{}' in SettingsModal::KEYBIND_SECTIONS",
                    action
                );
                seen.push(action);
            }
        }
        for &(action, _) in SettingsModal::ACTION_ITEMS {
            assert!(
                seen.contains(&action),
                "Action '{}' is missing from SettingsModal::KEYBIND_SECTIONS",
                action
            );
        }
        assert_eq!(seen.len(), SettingsModal::ACTION_ITEMS.len());
    }

    #[test]
    fn test_settings_modal_status_message_is_scoped_to_owning_tab() {
        let mut state = SettingsModalState::default();
        state.set_status(SettingsTab::Keybinds, "✓ Keybindings reset to defaults");

        assert_eq!(
            state.status_for_tab(SettingsTab::Keybinds),
            Some("✓ Keybindings reset to defaults")
        );
        assert_eq!(state.status_for_tab(SettingsTab::Auth), None);
        assert_eq!(state.status_for_tab(SettingsTab::Storage), None);
        assert_eq!(state.status_for_tab(SettingsTab::General), None);
    }
}
