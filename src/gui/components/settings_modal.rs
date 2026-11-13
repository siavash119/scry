use std::collections::HashMap;
use iced::Widget;
use iced::widget::{
    button, column, container, pick_list, row, scrollable, text, text_editor, text_input, Space,
};
use iced::{Element, Length};

use crate::gui::theme::AppPalette;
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
    ResetKeybindsToDefault,
    UpdateActionKeybinds { action: String, keys_str: String },
    FilterCategorySelected(String),
    FilterAction(text_editor::Action),
    UpdatePostFilter { category: String, filter_text: String },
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

    pub fn view<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        palette: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *palette;

        let title_row = row![
            text("⚙ Application Settings").size(18).color(p.text_primary),
            Space::new().width(Length::Fill),
            button(text("✕").size(14).color(p.text_muted))
                .padding([2, 6])
                .style(|_theme, _status| iced::widget::button::Style::default())
                .on_press(SettingsMessage::Close),
        ]
        .align_y(iced::Alignment::Center);

        // Section: Storage (Archive Directory & Database, Config Path, Session Path)
        let archive_header = text("LOCAL ARCHIVES & DATABASE (archive.db)")
            .size(11)
            .color(p.accent);
        let archive_desc = text(
            "Directory for thread JSON, media files, and SQLite metadata database. (Override via env var RSCHAN_ARCHIVE_PATH or RSCHAN_STORAGE_PATH)",
        )
        .size(12)
        .color(p.text_muted);

        let archive_input = text_input("Enter archive directory path...", &state.storage_input)
            .on_input(SettingsMessage::StorageInputChanged)
            .on_submit(SettingsMessage::SaveStorageDirectory)
            .padding([6, 10])
            .size(13)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let save_archive_btn = button(
            row![text("💾").size(12), text("Save Archive Path").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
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
        .on_press(SettingsMessage::SaveStorageDirectory);

        let open_archive_btn = button(
            row![text("📂").size(12), text("Open in File Manager").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([6, 10])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::OpenStorageDirectoryInFileManager);

        let reset_archive_btn = button(
            row![text("↺").size(12), text("Reset Default").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([6, 10])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_muted,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ResetStorageDirectoryToDefault);

        let archive_actions = row![save_archive_btn, open_archive_btn, reset_archive_btn]
            .spacing(6)
            .align_y(iced::Alignment::Center);

        let active_archive_info = text(format!(
            "Active: {} (Database: {})",
            settings.storage_directory.display(),
            settings.storage_directory.join("archive.db").display()
        ))
        .size(11)
        .color(p.text_muted);

        // Section: Config File Path
        let config_header = text("CONFIGURATION FILE (settings.json)")
            .size(11)
            .color(p.accent);
        let config_desc = text(
            "Location of settings.json storing preferences, theme colors, keybinds, and filters. (Override via env var RSCHAN_CONFIG_PATH or RSCHAN_SETTINGS_PATH)",
        )
        .size(12)
        .color(p.text_muted);

        let config_input = text_input("Enter settings.json path...", &state.config_input)
            .on_input(SettingsMessage::ConfigInputChanged)
            .on_submit(SettingsMessage::SaveConfigPath)
            .padding([6, 10])
            .size(13)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let save_config_btn = button(
            row![text("💾").size(12), text("Save Config Path").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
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
        .on_press(SettingsMessage::SaveConfigPath);

        let reset_config_btn = button(
            row![text("↺").size(12), text("Reset Default").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([6, 10])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_muted,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ResetConfigPathToDefault);

        let config_actions = row![save_config_btn, reset_config_btn]
            .spacing(6)
            .align_y(iced::Alignment::Center);

        let active_config_path = settings
            .config_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| {
                AppSettings::settings_file_path()
                    .to_string_lossy()
                    .to_string()
            });
        let active_config_info = text(format!("Active: {}", active_config_path))
            .size(11)
            .color(p.text_muted);

        // Section: Session State File Path
        let session_header = text("TAB SESSION STATE (tab_tree_session.json)")
            .size(11)
            .color(p.accent);
        let session_desc = text(
            "Location of tab_tree_session.json persisting open tabs, hierarchies, and unread counts. (Override via env var RSCHAN_SESSION_PATH)",
        )
        .size(12)
        .color(p.text_muted);

        let session_input = text_input("Enter tab_tree_session.json path...", &state.session_input)
            .on_input(SettingsMessage::SessionInputChanged)
            .on_submit(SettingsMessage::SaveSessionPath)
            .padding([6, 10])
            .size(13)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let save_session_btn = button(
            row![text("💾").size(12), text("Save Session Path").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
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
        .on_press(SettingsMessage::SaveSessionPath);

        let reset_session_btn = button(
            row![text("↺").size(12), text("Reset Default").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([6, 10])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_muted,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ResetSessionPathToDefault);

        let session_actions = row![save_session_btn, reset_session_btn]
            .spacing(6)
            .align_y(iced::Alignment::Center);

        let active_session_path = settings
            .session_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| TabTree::session_file_path().to_string_lossy().to_string());
        let active_session_info = text(format!("Active: {}", active_session_path))
            .size(11)
            .color(p.text_muted);

        // Section: Screenshots Storage Location
        let screenshots_header = text("SCREENSHOTS STORAGE LOCATION")
            .size(11)
            .color(p.accent);
        let screenshots_desc = text(
            "1. Hard Path (Default): saves all screenshots into the dedicated folder below ({data_folder}/rschan/screenshots/).\n2. Relative to Data: saves single-thread screenshots in {thread_folder}/screenshots/ and mixed-thread container screenshots in {archives_folder}/screenshots/.",
        )
        .size(12)
        .color(p.text_muted);

        let is_shot_hard_path = settings.screenshot_storage_mode == ScreenshotStorageMode::HardPath;
        let is_shot_relative =
            settings.screenshot_storage_mode == ScreenshotStorageMode::RelativeToData;

        let shot_hard_btn_storage = button(
            text(if is_shot_hard_path {
                "✓ 1. Hard Path (Default)"
            } else {
                "○ 1. Hard Path (Default)"
            })
            .size(12),
        )
        .padding([6, 12])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: if is_shot_hard_path {
                Some(p.accent.into())
            } else {
                Some(p.bg_card.into())
            },
            text_color: p.text_primary,
            border: iced::Border {
                color: if is_shot_hard_path {
                    p.accent
                } else {
                    p.border_color
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ScreenshotStorageModeSelected(
            ScreenshotStorageMode::HardPath,
        ));

        let shot_relative_btn_storage = button(
            text(if is_shot_relative {
                "✓ 2. Relative to Data (Archive / Thread screenshots/)"
            } else {
                "○ 2. Relative to Data (Archive / Thread screenshots/)"
            })
            .size(12),
        )
        .padding([6, 12])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: if is_shot_relative {
                Some(p.accent.into())
            } else {
                Some(p.bg_card.into())
            },
            text_color: p.text_primary,
            border: iced::Border {
                color: if is_shot_relative {
                    p.accent
                } else {
                    p.border_color
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ScreenshotStorageModeSelected(
            ScreenshotStorageMode::RelativeToData,
        ));

        let shot_mode_row_storage = row![shot_hard_btn_storage, shot_relative_btn_storage]
            .spacing(6)
            .align_y(iced::Alignment::Center);

        let screenshots_input = text_input(
            "Enter screenshots directory path...",
            &state.screenshots_input,
        )
        .on_input(SettingsMessage::ScreenshotsInputChanged)
        .on_submit(SettingsMessage::SaveScreenshotsDirectory)
        .padding([6, 10])
        .size(13)
        .width(Length::Fill)
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let save_screenshots_btn = button(
            row![text("💾").size(12), text("Save Screenshots Path").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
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
        .on_press(SettingsMessage::SaveScreenshotsDirectory);

        let open_screenshots_btn = button(
            row![text("📂").size(12), text("Open in File Manager").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([6, 10])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::OpenScreenshotsDirectoryInFileManager);

        let reset_screenshots_btn = button(
            row![text("↺").size(12), text("Reset Default").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([6, 10])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_muted,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ResetScreenshotsDirectoryToDefault);

        let screenshots_actions = row![
            save_screenshots_btn,
            open_screenshots_btn,
            reset_screenshots_btn
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);

        let active_screenshots_info = text(match settings.screenshot_storage_mode {
            ScreenshotStorageMode::HardPath => {
                format!("Active (Hard Path): {}", settings.screenshots_directory.display())
            }
            ScreenshotStorageMode::RelativeToData => format!(
                "Active (Relative to Data): {}/{{board}}/{{YYYY-MM}}/{{thread_no}}/screenshots/ (single thread) | {}/screenshots/ (mixed threads)",
                settings.storage_directory.display(),
                settings.storage_directory.display(),
            ),
        })
        .size(11)
        .color(p.text_muted);

        let mut storage_col = column![
            archive_header,
            archive_desc,
            archive_input,
            archive_actions,
            active_archive_info,
            Space::new().height(Length::Fixed(12.0)),
            screenshots_header,
            screenshots_desc,
            shot_mode_row_storage,
            screenshots_input,
            screenshots_actions,
            active_screenshots_info,
            Space::new().height(Length::Fixed(12.0)),
            config_header,
            config_desc,
            config_input,
            config_actions,
            active_config_info,
            Space::new().height(Length::Fixed(12.0)),
            session_header,
            session_desc,
            session_input,
            session_actions,
            active_session_info,
        ]
        .spacing(8);

        if let Some(msg) = state.status_for_tab(SettingsTab::Storage) {
            let status_badge = Self::view_status_badge(msg, &p);
            storage_col = storage_col.push(Space::new().height(Length::Fixed(4.0)).boxed());
            storage_col = storage_col.push(status_badge);
        }

        // Section: Theme & Colors
        let theme_header = text("THEME & COLORS").size(11).color(p.accent);
        let theme_desc = text("Select a preset theme or customize all 19 application colors.")
            .size(12)
            .color(p.text_muted);

        let is_dark = settings.theme.eq_ignore_ascii_case("dark");
        let is_light = settings.theme.eq_ignore_ascii_case("light");
        let is_custom = settings.theme.eq_ignore_ascii_case("custom");

        let dark_btn = button(text("🌙 Dark Preset").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if is_dark {
                    Some(p.accent.into())
                } else {
                    Some(p.bg_card.into())
                },
                text_color: p.text_primary,
                border: iced::Border {
                    color: if is_dark { p.accent } else { p.border_color },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::ThemeSelected("dark".to_string()));

        let light_btn = button(text("☀️ Light Preset").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if is_light {
                    Some(p.accent.into())
                } else {
                    Some(p.bg_card.into())
                },
                text_color: p.text_primary,
                border: iced::Border {
                    color: if is_light { p.accent } else { p.border_color },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::ThemeSelected("light".to_string()));

        let custom_btn = button(text("🎨 Custom Theme").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if is_custom {
                    Some(p.accent.into())
                } else {
                    Some(p.bg_card.into())
                },
                text_color: p.text_primary,
                border: iced::Border {
                    color: if is_custom { p.accent } else { p.border_color },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::ThemeSelected("custom".to_string()));

        let theme_buttons = row![dark_btn, light_btn, custom_btn]
            .spacing(8)
            .align_y(iced::Alignment::Center);

        let mut theme_col = column![theme_header, theme_desc, theme_buttons].spacing(8);

        if is_custom {
            let colors = settings
                .custom_colors
                .clone()
                .unwrap_or_else(|| CustomColors::from_palette(&p));

            let reset_dark_btn = button(text("↺ Reset to Dark Colors").size(11))
                .padding([4, 8])
                .style(move |_theme, _status| iced::widget::button::Style {
                    background: Some(p.bg_card.into()),
                    text_color: p.text_secondary,
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(SettingsMessage::ResetCustomColors("dark".to_string()));

            let reset_light_btn = button(text("↺ Reset to Light Colors").size(11))
                .padding([4, 8])
                .style(move |_theme, _status| iced::widget::button::Style {
                    background: Some(p.bg_card.into()),
                    text_color: p.text_secondary,
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(SettingsMessage::ResetCustomColors("light".to_string()));

            let reset_row = row![reset_dark_btn, reset_light_btn].spacing(6);

            let color_fields = [
                ("bg_base", "Base Background", colors.bg_base),
                ("bg_surface", "Surface Background", colors.bg_surface),
                ("bg_card", "Card Background", colors.bg_card),
                ("bg_card_alt", "Card Alt Background", colors.bg_card_alt),
                ("bg_card_hover", "Card Hover", colors.bg_card_hover),
                ("bg_input", "Input Background", colors.bg_input),
                ("bg_input_alt", "Input Alt Background", colors.bg_input_alt),
                ("border_color", "Border Color", colors.border_color),
                ("border_subtle", "Subtle Border", colors.border_subtle),
                ("accent", "Accent Color", colors.accent),
                ("accent_hover", "Accent Hover", colors.accent_hover),
                ("accent_green", "Accent Green", colors.accent_green),
                ("accent_orange", "Accent Orange", colors.accent_orange),
                ("danger", "Danger Color", colors.danger),
                ("danger_hover", "Danger Hover", colors.danger_hover),
                ("text_primary", "Primary Text", colors.text_primary),
                ("text_secondary", "Secondary Text", colors.text_secondary),
                ("text_muted", "Muted Text", colors.text_muted),
                ("match_highlight", "Search Match Highlight", colors.match_highlight),
            ];

            let mut custom_items_col = column![reset_row].spacing(6);

            for (field, label, val) in color_fields {
                let parsed_c = crate::gui::theme::hex_to_color(&val).unwrap_or(p.accent);
                let swatch = container(
                    Space::new()
                        .width(Length::Fixed(18.0))
                        .height(Length::Fixed(18.0)),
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

                let field_str = field.to_string();
                let input = text_input("#hex", val)
                    .on_input(move |v| SettingsMessage::CustomColorInputChanged {
                        field: field_str.clone(),
                        value: v,
                    })
                    .padding([3, 6])
                    .size(11)
                    .width(Length::Fixed(90.0))
                    .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

                let item_row = row![
                    swatch,
                    text(label).size(11).color(p.text_secondary),
                    Space::new().width(Length::Fill),
                    input,
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center);

                custom_items_col = custom_items_col.push(item_row.boxed());
            }

            let custom_container = container(custom_items_col.padding(8))
                .width(Length::Fill)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_card.into()),
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });

            theme_col = theme_col.push(custom_container.boxed());
        }

        // Section: General Preferences
        let prefs_header = text("GENERAL PREFERENCES").size(11).color(p.accent);

        let archive_btn = button(
            text(if settings.auto_archive {
                "✓ Auto-Archive Viewed Threads (Enabled)"
            } else {
                "○ Auto-Archive Viewed Threads (Disabled)"
            })
            .size(12),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ToggleAutoArchive);

        let update_btn = button(
            text(if settings.auto_update_threads {
                "✓ Auto-Update Threads (Enabled)"
            } else {
                "○ Auto-Update Threads (Disabled)"
            })
            .size(12),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ToggleAutoUpdate);

        let font_label = text(format!("Post Font Scale: {:.1}x", settings.post_font_scale))
            .size(12)
            .color(p.text_secondary);

        let dec_font_btn = button(text("－").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::DecreaseFontSize);

        let inc_font_btn = button(text("＋").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::IncreaseFontSize);

        let reset_font_btn = button(text("Reset").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_muted,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::ResetFontSize);

        let font_row = row![font_label, dec_font_btn, inc_font_btn, reset_font_btn]
            .spacing(8)
            .align_y(iced::Alignment::Center);

        let interval_label = text(format!(
            "Auto-Update Interval: {}s",
            settings.effective_auto_update_interval_secs()
        ))
        .size(12)
        .color(p.text_secondary);

        let interval_input = text_input("30", &state.auto_update_interval_input)
            .on_input(SettingsMessage::AutoUpdateIntervalInputChanged)
            .padding([3, 6])
            .size(11)
            .width(Length::Fixed(56.0))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let dec_interval_btn = button(text("－5s").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::DecreaseAutoUpdateInterval);

        let inc_interval_btn = button(text("＋5s").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::IncreaseAutoUpdateInterval);

        let reset_interval_btn = button(text("Reset (30s)").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_muted,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::ResetAutoUpdateInterval);

        let interval_row = row![
            interval_label,
            interval_input,
            dec_interval_btn,
            inc_interval_btn,
            reset_interval_btn
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);

        let effective_op_max_h = settings.effective_op_comment_max_height();
        let op_max_h_label = text(if effective_op_max_h > 0.0 {
            format!("OP Post Max Height (Index/Archive): {:.0}px", effective_op_max_h)
        } else {
            "OP Post Max Height (Index/Archive): Unlimited".to_string()
        })
        .size(12)
        .color(p.text_secondary);

        let op_max_h_input = text_input("180", &state.op_comment_max_height_input)
            .on_input(SettingsMessage::OpCommentMaxHeightInputChanged)
            .padding([3, 6])
            .size(11)
            .width(Length::Fixed(56.0))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let dec_op_max_h_btn = button(text("－20px").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::DecreaseOpCommentMaxHeight);

        let inc_op_max_h_btn = button(text("＋20px").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::IncreaseOpCommentMaxHeight);

        let reset_op_max_h_btn = button(text("Reset (180px)").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_muted,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::ResetOpCommentMaxHeight);

        let op_max_h_row = row![
            op_max_h_label,
            op_max_h_input,
            dec_op_max_h_btn,
            inc_op_max_h_btn,
            reset_op_max_h_btn
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);

        let screenshot_save_btn = button(
            text(if settings.screenshot_save_to_archive {
                "✓ Save Screenshots to Disk"
            } else {
                "○ Save Screenshots to Disk"
            })
            .size(12),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ToggleScreenshotSaveToArchive);

        let screenshot_clip_btn = button(
            text(if settings.screenshot_copy_to_clipboard {
                "✓ Copy Screenshots to Clipboard"
            } else {
                "○ Copy Screenshots to Clipboard"
            })
            .size(12),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ToggleScreenshotCopyToClipboard);

        let shot_hard_btn_general = button(
            text(if is_shot_hard_path {
                "✓ Location: Hard Path (Default)"
            } else {
                "○ Location: Hard Path (Default)"
            })
            .size(12),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: if is_shot_hard_path {
                Some(p.accent.into())
            } else {
                Some(p.bg_card.into())
            },
            text_color: p.text_primary,
            border: iced::Border {
                color: if is_shot_hard_path {
                    p.accent
                } else {
                    p.border_color
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ScreenshotStorageModeSelected(
            ScreenshotStorageMode::HardPath,
        ));

        let shot_relative_btn_general = button(
            text(if is_shot_relative {
                "✓ Location: Relative to Data (Archive / Thread)"
            } else {
                "○ Location: Relative to Data (Archive / Thread)"
            })
            .size(12),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: if is_shot_relative {
                Some(p.accent.into())
            } else {
                Some(p.bg_card.into())
            },
            text_color: p.text_primary,
            border: iced::Border {
                color: if is_shot_relative {
                    p.accent
                } else {
                    p.border_color
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ScreenshotStorageModeSelected(
            ScreenshotStorageMode::RelativeToData,
        ));

        let mut prefs_col = column![
            prefs_header,
            row![archive_btn, update_btn].spacing(6),
            row![screenshot_save_btn, screenshot_clip_btn].spacing(6),
            row![shot_hard_btn_general, shot_relative_btn_general].spacing(6),
            interval_row,
            font_row,
            op_max_h_row,
        ]
        .spacing(6);

        if let Some(msg) = state.status_for_tab(SettingsTab::General) {
            prefs_col = prefs_col.push(Self::view_status_badge(msg, &p));
        }

        // Section: Keybindings
        let keybinds_header = text("KEYBINDINGS").size(11).color(p.accent);
        let keybinds_desc = text(
            "Configure custom keybindings. Separate multiple keys with commas (e.g. 'j, Down').",
        )
        .size(11)
        .color(p.text_muted);

        let reset_keys_btn = button(
            row![text("↺").size(11), text("Reset Keybindings to Default").size(11)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_muted,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(SettingsMessage::ResetKeybindsToDefault);

        let mut reset_keys_row = row![reset_keys_btn]
            .spacing(8)
            .align_y(iced::Alignment::Center);
        if let Some(msg) = state.status_for_tab(SettingsTab::Keybinds) {
            reset_keys_row = reset_keys_row.push(Self::view_status_badge(msg, &p));
        }

        let mut keybinds_col = column![keybinds_header, keybinds_desc, reset_keys_row].spacing(6);

        for &(action, label) in Self::ACTION_ITEMS {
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
            let action_cloned = action.to_string();
            let key_input = text_input("Keys...", current_keys)
                .on_input(move |val| SettingsMessage::UpdateActionKeybinds {
                    action: action_cloned.clone(),
                    keys_str: val,
                })
                .padding([2, 6])
                .size(11)
                .width(Length::Fixed(190.0))
                .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

            let action_row = row![
                text(label).size(11).color(p.text_primary),
                Space::new().width(Length::Fill),
                key_input,
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center);

            keybinds_col = keybinds_col.push(action_row.boxed());
        }

        // Section: 4chan X Compatible Post Filters Tab
        let selected_cat = FilterCategoryDisplay::from_key(&state.active_filter_category);

        let cat_picker = pick_list(
            Some(selected_cat),
            &FilterCategoryDisplay::ALL[..],
            |choice| choice.to_string(),
        )
        .on_select(|choice| SettingsMessage::FilterCategorySelected(choice.as_key().to_string()))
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

        let editor_content = state
            .filter_inputs
            .get(&state.active_filter_category)
            .unwrap_or(&state.default_editor_content);

        let editor = text_editor(editor_content)
            .on_action(SettingsMessage::FilterAction)
            .height(Length::Fixed(240.0))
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

        let filters_col = column![
            text("POST FILTERS (4chan X COMPATIBLE)").size(11).color(p.accent),
            text("Select a filter type below. Enter one 4chan X filter rule per line: /regex/flags; [boards:g,v;] [op:only|no;] [file:only|no;] [highlight]")
                .size(12)
                .color(p.text_muted),
            row![
                text("Filter Type:").size(12).color(p.text_primary),
                cat_picker,
            ]
            .spacing(10)
            .align_y(iced::Alignment::Center),
            editor,
            text("Lines starting with # are comments. Rules are parsed line by line and immediately applied to posts.")
                .size(11)
                .color(p.text_muted),
        ]
        .spacing(8);

        // Section: Auth & Posting Tab
        let pass_status_text = if state.has_active_pass {
            "✓ 4chan Pass Active (Captcha Bypassed)"
        } else {
            "○ 4chan Pass Not Active (Uses In-App Captcha)"
        };
        let pass_status_col = if state.has_active_pass {
            p.accent_green
        } else {
            p.text_muted
        };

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
            .size(12),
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

        let (email_status_text, email_status_col) = if state.has_posting_cookie {
            (
                "✓ Email Verified (4chan_pass cookie is active — bypasses IP range blocks & cooldowns)",
                p.accent_green,
            )
        } else {
            (
                "○ Email Not Verified (verify at sys.4chan.org/signin if your IP range is blocked)",
                p.accent_orange,
            )
        };

        let open_signin_btn = button(text("🌐 1. Open sys.4chan.org/signin").size(12))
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
            .on_press(SettingsMessage::OpenEmailVerificationSignIn);

        let paste_email_cookie_btn =
            button(text("📋 2. Paste 4chan_pass / Headers from Clipboard").size(12))
                .padding([6, 12])
                .style(move |_theme, _status| iced::widget::button::Style {
                    background: Some(p.bg_card.into()),
                    text_color: p.text_primary,
                    border: iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(SettingsMessage::PasteHeadersFromClipboard);

        let ticket_status = if state.has_captcha_ticket {
            " | Captcha Ticket: ✓ Saved"
        } else {
            " | Captcha Ticket: None"
        };
        let cookie_summary = if state.active_cookie_names.is_empty() {
            format!("Stored cookies: None{}", ticket_status)
        } else {
            format!(
                "Stored cookies: {}{}",
                state.active_cookie_names.join(", "),
                ticket_status
            )
        };

        let raw_cookie_input = text_input(
            "Paste 4chan_pass value, Cookie header, or DevTools requestHeaders JSON...",
            &state.raw_cookie_input,
        )
        .on_input(SettingsMessage::RawCookieInputChanged)
        .on_submit(SettingsMessage::ImportRawCookies)
        .padding([6, 10])
        .size(12)
        .width(Length::Fill)
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let import_cookie_btn = button(text("📥 Import Cookies").size(12))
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
            .on_press(SettingsMessage::ImportRawCookies);

        let paste_clipboard_headers_btn = button(text("📋 Paste & Import Clipboard (JSON / Headers)").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    color: p.accent,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::PasteHeadersFromClipboard);

        let clear_cookie_btn = button(text("🗑 Clear Cookies").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.danger.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::ClearCookies);

        let ua_input = text_input("Browser User-Agent...", &state.user_agent_input)
            .on_input(SettingsMessage::UserAgentChanged)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let def_name_input = text_input("Anonymous", &state.default_name_input)
            .on_input(SettingsMessage::DefaultNameChanged)
            .padding([6, 10])
            .size(12)
            .width(Length::FillPortion(1))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let del_pwd_input = text_input("Deletion password", &state.deletion_password_input)
            .on_input(SettingsMessage::DeletionPasswordChanged)
            .padding([6, 10])
            .size(12)
            .width(Length::FillPortion(1))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let save_posting_btn = button(text("💾 Save Posting Defaults").size(12))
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
            .on_press(SettingsMessage::SavePostingDefaults);

        let mut auth_col = column![
            text("4CHAN EMAIL VERIFICATION (sys.4chan.org/signin — 4chan_pass)")
                .size(11)
                .color(p.accent),
            text(email_status_text).size(12).color(email_status_col),
            text("1. Open sys.4chan.org/signin in Firefox, enter your email, and open the link sent to your email until it says 'This session is now verified.'\n2. Copy the '4chan_pass' cookie (DevTools Shift+F9 → Cookies → https://sys.4chan.org) or Request Headers JSON, then click Paste:")
                .size(11)
                .color(p.text_muted),
            row![open_signin_btn, paste_email_cookie_btn]
                .spacing(6)
                .align_y(iced::Alignment::Center),
            Space::new().height(Length::Fixed(6.0)),
            text("4CHAN PASS AUTHENTICATION").size(11).color(p.accent),
            text(pass_status_text).size(12).color(pass_status_col),
            row![pass_token_input, pass_pin_input, login_pass_btn]
                .spacing(6)
                .align_y(iced::Alignment::Center),
            Space::new().height(Length::Fixed(8.0)),
            text("COOKIE JAR & BROWSER HEADER IMPORT (cookies.json)")
                .size(11)
                .color(p.accent),
            text(cookie_summary).size(11).color(p.text_muted),
            raw_cookie_input,
            row![import_cookie_btn, paste_clipboard_headers_btn, clear_cookie_btn]
                .spacing(6)
                .align_y(iced::Alignment::Center),
            Space::new().height(Length::Fixed(8.0)),
            text("POSTING DEFAULTS & USER-AGENT").size(11).color(p.accent),
            text("User-Agent (must match browser if importing cf_clearance):")
                .size(11)
                .color(p.text_muted),
            ua_input,
            row![
                column![
                    text("Default Name:").size(11).color(p.text_muted),
                    def_name_input,
                ]
                .spacing(4)
                .width(Length::FillPortion(1)),
                column![
                    text("Deletion Password:").size(11).color(p.text_muted),
                    del_pwd_input,
                ]
                .spacing(4)
                .width(Length::FillPortion(1)),
            ]
            .spacing(8),
            save_posting_btn,
        ]
        .spacing(6);

        if let Some(msg) = state.status_for_tab(SettingsTab::Auth) {
            auth_col = auth_col.push(Self::view_status_badge(msg, &p));
        }

        // Settings Tabs Bar
        let active_tab = state.active_tab;
        let tab_button = move |tab: SettingsTab, label: &'static str| -> Element<'a, SettingsMessage> {
            let is_active = active_tab == tab;
            button(text(label).size(12))
                .padding([6, 10])
                .style(move |_theme, _status| iced::widget::button::Style {
                    background: if is_active {
                        Some(p.accent.into())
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
                })
                .on_press(SettingsMessage::TabSelected(tab))
                .boxed()
        };

        let tabs_bar = row![
            tab_button(SettingsTab::General, "⚙ General"),
            tab_button(SettingsTab::Auth, "🔐 Auth & Posting"),
            tab_button(SettingsTab::Storage, "💾 Storage"),
            tab_button(SettingsTab::Theme, "🎨 Theme"),
            tab_button(SettingsTab::Keybinds, "⌨ Keybinds"),
            tab_button(SettingsTab::Filters, "🔍 Filters"),
        ]
        .spacing(6);

        let active_tab_content: Element<'_, SettingsMessage> = match state.active_tab {
            SettingsTab::General => prefs_col.boxed(),
            SettingsTab::Auth => auth_col.boxed(),
            SettingsTab::Storage => storage_col.boxed(),
            SettingsTab::Theme => theme_col.boxed(),
            SettingsTab::Keybinds => keybinds_col.boxed(),
            SettingsTab::Filters => filters_col.boxed(),
        };

        let scrollable_body = scrollable(
            container(active_tab_content)
                .width(Length::Fill)
                .padding(iced::Padding {
                    top: 0.0,
                    right: 16.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
        )
        .auto_scroll(true)
        .height(Length::Fixed(440.0));

        let close_btn = button(text("Done").size(13).color(p.text_primary))
            .padding([6, 16])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.accent.into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .on_press(SettingsMessage::Close);

        let footer = row![Space::new().width(Length::Fill), close_btn];

        let modal_content = column![
            title_row,
            tabs_bar,
            Space::new().height(Length::Fixed(4.0)),
            scrollable_body,
            Space::new().height(Length::Fixed(6.0)),
            footer,
        ]
        .spacing(8);

        let modal_card = container(modal_content)
            .width(Length::Fixed(640.0))
            .padding(20)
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

    fn view_status_badge<'a>(msg: &'a str, palette: &AppPalette) -> Element<'a, SettingsMessage> {
        let p = *palette;
        container(text(msg).size(12).color(p.accent_green))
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
    fn test_settings_modal_status_message_is_scoped_to_owning_tab() {
        let mut state = SettingsModalState::default();
        state.set_status(SettingsTab::Keybinds, "✓ Keybindings reset to defaults");

        assert_eq!(
            state.status_for_tab(SettingsTab::Keybinds),
            Some("✓ Keybindings reset to defaults")
        );
        assert_eq!(state.status_for_tab(SettingsTab::Auth), None);
        assert_eq!(state.status_for_tab(SettingsTab::Storage), None);

        state.clear_status();
        assert_eq!(state.status_for_tab(SettingsTab::Keybinds), None);
    }
}
