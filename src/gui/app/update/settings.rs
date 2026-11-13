use std::path::PathBuf;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::IcedApp;
use crate::gui::components::settings_modal::{SettingsMessage, SettingsTab};
use crate::model::settings::{AppSettings, CustomColors, ScreenshotStorageMode};

impl IcedApp {
    pub(crate) fn open_settings(&mut self) -> Task<Message> {
        self.settings_modal.open(&self.settings);
        self.settings_modal.sync_cookies(&self.cookie_store);
        Task::none()
    }

    pub(crate) fn handle_settings_message(&mut self, msg: SettingsMessage) -> Task<Message> {
        match msg {
            SettingsMessage::Open => self.open_settings(),
            SettingsMessage::Close => {
                self.settings_modal.close();
                Task::none()
            }
            SettingsMessage::TabSelected(tab) => {
                if self.settings_modal.active_tab != tab {
                    self.settings_modal.clear_status();
                }
                self.settings_modal.active_tab = tab;
                Task::none()
            }
            SettingsMessage::ThemeSelected(theme) => {
                self.settings.theme = theme;
                if self.settings.theme == "custom" && self.settings.custom_colors.is_none() {
                    self.settings.custom_colors =
                        Some(CustomColors::from_palette(&self.active_palette));
                }
                self.active_palette = self.settings.resolve_palette();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::CustomColorInputChanged { field, value } => {
                if self.settings.custom_colors.is_none() {
                    self.settings.custom_colors =
                        Some(CustomColors::from_palette(&self.active_palette));
                }
                if let Some(colors) = &mut self.settings.custom_colors {
                    colors.set_field(&field, value);
                }
                self.active_palette = self.settings.resolve_palette();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::ResetCustomColors(base) => {
                let palette = match base.to_lowercase().as_str() {
                    "light" => crate::gui::theme::LIGHT_PALETTE,
                    _ => crate::gui::theme::DARK_PALETTE,
                };
                self.settings.custom_colors = Some(CustomColors::from_palette(&palette));
                self.active_palette = self.settings.resolve_palette();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::StorageInputChanged(val) => {
                self.settings_modal.storage_input = val;
                Task::none()
            }
            SettingsMessage::SaveStorageDirectory => {
                let trimmed = self.settings_modal.storage_input.trim();
                if !trimmed.is_empty() {
                    let new_dir = PathBuf::from(trimmed);
                    let _ = std::fs::create_dir_all(&new_dir);
                    self.settings.storage_directory = new_dir.clone();
                    let _ = self.settings.save();
                    self.settings_modal.set_status(
                        SettingsTab::Storage,
                        format!("✓ Saved & Active: {}", new_dir.display()),
                    );
                }
                Task::none()
            }
            SettingsMessage::ResetStorageDirectoryToDefault => {
                let default_dir = AppSettings::default_storage_dir();
                self.settings_modal.storage_input = default_dir.to_string_lossy().to_string();
                let _ = std::fs::create_dir_all(&default_dir);
                self.settings.storage_directory = default_dir.clone();
                let _ = self.settings.save();
                self.settings_modal.set_status(
                    SettingsTab::Storage,
                    format!("✓ Reset to Default: {}", default_dir.display()),
                );
                Task::none()
            }
            SettingsMessage::OpenStorageDirectoryInFileManager => {
                let _ = std::fs::create_dir_all(&self.settings.storage_directory);
                let _ = crate::gui::video::open_native_player(
                    &self.settings.storage_directory.to_string_lossy(),
                );
                Task::none()
            }
            SettingsMessage::ConfigInputChanged(val) => {
                self.settings_modal.config_input = val;
                Task::none()
            }
            SettingsMessage::SaveConfigPath => {
                let trimmed = self.settings_modal.config_input.trim();
                if !trimmed.is_empty() {
                    let new_path = PathBuf::from(trimmed);
                    if let Some(parent) = new_path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = self.settings.save_to(&new_path);
                    self.settings.config_path = Some(new_path.clone());
                    let _ = self.settings.save();
                    self.settings_modal.set_status(
                        SettingsTab::Storage,
                        format!("✓ Config Path Saved: {}", new_path.display()),
                    );
                }
                Task::none()
            }
            SettingsMessage::ResetConfigPathToDefault => {
                let default_path = AppSettings::default_settings_file_path();
                self.settings_modal.config_input = default_path.to_string_lossy().to_string();
                self.settings.config_path = None;
                let _ = self.settings.save();
                self.settings_modal.set_status(
                    SettingsTab::Storage,
                    format!("✓ Config Path Reset to Default: {}", default_path.display()),
                );
                Task::none()
            }
            SettingsMessage::SessionInputChanged(val) => {
                self.settings_modal.session_input = val;
                Task::none()
            }
            SettingsMessage::SaveSessionPath => {
                let trimmed = self.settings_modal.session_input.trim();
                if !trimmed.is_empty() {
                    let new_path = PathBuf::from(trimmed);
                    if let Some(parent) = new_path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    self.settings.session_path = Some(new_path.clone());
                    let _ = self.settings.save();
                    let _ = self.tab_tree.save_session_to(&new_path);
                    self.settings_modal.set_status(
                        SettingsTab::Storage,
                        format!("✓ Session Path Saved: {}", new_path.display()),
                    );
                }
                Task::none()
            }
            SettingsMessage::ResetSessionPathToDefault => {
                let default_path = crate::model::tab::TabTree::default_session_file_path();
                self.settings_modal.session_input = default_path.to_string_lossy().to_string();
                self.settings.session_path = None;
                let _ = self.settings.save();
                let _ = self.tab_tree.save_session_to(&default_path);
                self.settings_modal.set_status(
                    SettingsTab::Storage,
                    format!("✓ Session Path Reset to Default: {}", default_path.display()),
                );
                Task::none()
            }
            SettingsMessage::ToggleAutoArchive => {
                self.settings.auto_archive = !self.settings.auto_archive;
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::ToggleAutoUpdate => {
                self.settings.auto_update_threads = !self.settings.auto_update_threads;
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::ToggleScreenshotSaveToArchive => {
                self.settings.screenshot_save_to_archive =
                    !self.settings.screenshot_save_to_archive;
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::ToggleScreenshotCopyToClipboard => {
                self.settings.screenshot_copy_to_clipboard =
                    !self.settings.screenshot_copy_to_clipboard;
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::ScreenshotStorageModeSelected(mode) => {
                self.settings.screenshot_storage_mode = mode;
                let _ = self.settings.save();
                let target_tab = self.settings_modal.active_tab;
                self.settings_modal.set_status(
                    target_tab,
                    match mode {
                        ScreenshotStorageMode::HardPath => format!(
                            "✓ Screenshot location set to Hard Path: {}",
                            self.settings.screenshots_directory.display()
                        ),
                        ScreenshotStorageMode::RelativeToData => format!(
                            "✓ Screenshot location set to Relative to Data ({}/screenshots/ & {{thread}}/screenshots/)",
                            self.settings.storage_directory.display()
                        ),
                    },
                );
                Task::none()
            }
            SettingsMessage::ScreenshotsInputChanged(val) => {
                self.settings_modal.screenshots_input = val;
                Task::none()
            }
            SettingsMessage::SaveScreenshotsDirectory => {
                let trimmed = self.settings_modal.screenshots_input.trim();
                if !trimmed.is_empty() {
                    let new_dir = PathBuf::from(trimmed);
                    let _ = std::fs::create_dir_all(&new_dir);
                    self.settings.screenshots_directory = new_dir.clone();
                    let _ = self.settings.save();
                    let target_tab = self.settings_modal.active_tab;
                    self.settings_modal.set_status(
                        target_tab,
                        format!("✓ Screenshots Path Saved: {}", new_dir.display()),
                    );
                }
                Task::none()
            }
            SettingsMessage::ResetScreenshotsDirectoryToDefault => {
                let default_dir = AppSettings::default_screenshots_dir();
                self.settings_modal.screenshots_input = default_dir.to_string_lossy().to_string();
                let _ = std::fs::create_dir_all(&default_dir);
                self.settings.screenshots_directory = default_dir.clone();
                let _ = self.settings.save();
                let target_tab = self.settings_modal.active_tab;
                self.settings_modal.set_status(
                    target_tab,
                    format!("✓ Screenshots Path Reset to Default: {}", default_dir.display()),
                );
                Task::none()
            }
            SettingsMessage::OpenScreenshotsDirectoryInFileManager => {
                let _ = std::fs::create_dir_all(&self.settings.screenshots_directory);
                if !crate::model::settings::is_test_env() {
                    let _ = crate::gui::video::open_native_player(
                        &self.settings.screenshots_directory.to_string_lossy(),
                    );
                }
                Task::none()
            }
            SettingsMessage::AutoUpdateIntervalInputChanged(val) => {
                self.settings_modal.auto_update_interval_input = val.clone();
                if let Ok(parsed) = val.trim().parse::<u64>() {
                    self.settings.auto_update_interval_secs =
                        AppSettings::clamp_auto_update_interval_secs(parsed);
                    let _ = self.settings.save();
                }
                Task::none()
            }
            SettingsMessage::IncreaseAutoUpdateInterval => {
                let cur = self.settings.effective_auto_update_interval_secs();
                let next = AppSettings::clamp_auto_update_interval_secs(cur.saturating_add(5));
                self.settings.auto_update_interval_secs = next;
                self.settings_modal.auto_update_interval_input = next.to_string();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::DecreaseAutoUpdateInterval => {
                let cur = self.settings.effective_auto_update_interval_secs();
                let next = AppSettings::clamp_auto_update_interval_secs(cur.saturating_sub(5));
                self.settings.auto_update_interval_secs = next;
                self.settings_modal.auto_update_interval_input = next.to_string();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::ResetAutoUpdateInterval => {
                let next = crate::model::settings::DEFAULT_AUTO_UPDATE_INTERVAL_SECS;
                self.settings.auto_update_interval_secs = next;
                self.settings_modal.auto_update_interval_input = next.to_string();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::IncreaseFontSize => {
                let cur = self.settings.post_font_scale;
                self.settings.post_font_scale = ((cur + 0.1).min(2.5) * 10.0).round() / 10.0;
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::DecreaseFontSize => {
                let cur = self.settings.post_font_scale;
                self.settings.post_font_scale = ((cur - 0.1).max(0.6) * 10.0).round() / 10.0;
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::ResetFontSize => {
                self.settings.post_font_scale = 1.0;
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::OpCommentMaxHeightInputChanged(val) => {
                self.settings_modal.op_comment_max_height_input = val.clone();
                if let Ok(parsed) = val.trim().parse::<f32>() {
                    self.settings.op_comment_max_height =
                        AppSettings::clamp_op_comment_max_height(parsed);
                    let _ = self.settings.save();
                }
                Task::none()
            }
            SettingsMessage::IncreaseOpCommentMaxHeight => {
                let cur = self.settings.effective_op_comment_max_height();
                let next = if cur <= 0.0 {
                    crate::model::settings::DEFAULT_OP_COMMENT_MAX_HEIGHT
                } else {
                    AppSettings::clamp_op_comment_max_height(cur + 20.0)
                };
                self.settings.op_comment_max_height = next;
                self.settings_modal.op_comment_max_height_input = (next.round() as u32).to_string();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::DecreaseOpCommentMaxHeight => {
                let cur = self.settings.effective_op_comment_max_height();
                let next = if cur <= crate::model::settings::MIN_OP_COMMENT_MAX_HEIGHT {
                    crate::model::settings::MIN_OP_COMMENT_MAX_HEIGHT
                } else {
                    AppSettings::clamp_op_comment_max_height(cur - 20.0)
                };
                self.settings.op_comment_max_height = next;
                self.settings_modal.op_comment_max_height_input = (next.round() as u32).to_string();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::ResetOpCommentMaxHeight => {
                let next = crate::model::settings::DEFAULT_OP_COMMENT_MAX_HEIGHT;
                self.settings.op_comment_max_height = next;
                self.settings_modal.op_comment_max_height_input = (next.round() as u32).to_string();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::KeybindSearchChanged(val) => {
                self.settings_modal.keybind_search_input = val;
                Task::none()
            }
            SettingsMessage::ResetKeybindsToDefault => {
                self.settings.keybinds = crate::model::command::default_keybinds();
                self.settings_modal.sync_keybind_inputs(&self.settings);
                let _ = self.settings.save();
                self.settings_modal.set_status(
                    SettingsTab::Keybinds,
                    "✓ Keybindings reset to defaults",
                );
                Task::none()
            }
            SettingsMessage::ResetSingleActionKeybind(action) => {
                let defaults = crate::model::command::default_keybinds();
                let default_chords_str = defaults
                    .get(&action)
                    .map(|v| v.join(", "))
                    .unwrap_or_default();
                self.settings
                    .update_action_keybinds(&action, &default_chords_str);
                self.settings_modal.sync_keybind_inputs(&self.settings);
                let _ = self.settings.save();
                self.settings_modal.set_status(
                    SettingsTab::Keybinds,
                    format!("✓ Reset '{}' to default", action),
                );
                Task::none()
            }
            SettingsMessage::UpdateActionKeybinds { action, keys_str } => {
                self.settings_modal
                    .keybind_inputs
                    .insert(action.clone(), keys_str.clone());
                self.settings.update_action_keybinds(&action, &keys_str);
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::FilterCategorySelected(category) => {
                self.settings_modal.active_filter_category = category;
                Task::none()
            }
            SettingsMessage::FilterAction(action) => {
                let cat = self.settings_modal.active_filter_category.clone();
                let content = self
                    .settings_modal
                    .filter_inputs
                    .entry(cat.clone())
                    .or_default();
                content.perform(action);
                let text = content.text();
                self.settings.post_filters.insert(cat, text);
                self.compiled_filters = self.settings.compile_filters();
                let _ = self.settings.save();
                let tab_ids: Vec<_> = self.tab_tree.nodes.keys().copied().collect();
                for tab_id in tab_ids {
                    self.ensure_focused_item_visible(tab_id);
                }
                Task::none()
            }
            SettingsMessage::UpdatePostFilter {
                category,
                filter_text,
            } => {
                self.settings_modal.filter_inputs.insert(
                    category.clone(),
                    iced::widget::text_editor::Content::with_text(&filter_text),
                );
                self.settings.post_filters.insert(category, filter_text);
                self.compiled_filters = self.settings.compile_filters();
                let _ = self.settings.save();
                let tab_ids: Vec<_> = self.tab_tree.nodes.keys().copied().collect();
                for tab_id in tab_ids {
                    self.ensure_focused_item_visible(tab_id);
                }
                Task::none()
            }
            SettingsMessage::ClearFilterCategory(category) => {
                self.settings_modal.filter_inputs.insert(
                    category.clone(),
                    iced::widget::text_editor::Content::new(),
                );
                self.settings.post_filters.remove(&category);
                self.compiled_filters = self.settings.compile_filters();
                let _ = self.settings.save();
                let tab_ids: Vec<_> = self.tab_tree.nodes.keys().copied().collect();
                for tab_id in tab_ids {
                    self.ensure_focused_item_visible(tab_id);
                }
                self.settings_modal.set_status(
                    SettingsTab::Filters,
                    format!("✓ Cleared filter rules for '{}'", category),
                );
                Task::none()
            }
            SettingsMessage::SavePostFilters => Task::none(),
            SettingsMessage::PassTokenChanged(val) => {
                self.settings_modal.pass_token_input = val;
                Task::none()
            }
            SettingsMessage::PassPinChanged(val) => {
                self.settings_modal.pass_pin_input = val;
                Task::none()
            }
            SettingsMessage::LoginPass => {
                let token = self.settings_modal.pass_token_input.trim().to_string();
                let pin = self.settings_modal.pass_pin_input.trim().to_string();
                if token.is_empty() || pin.is_empty() {
                    self.settings_modal.set_status(
                        SettingsTab::Auth,
                        "Please enter both your 4chan Pass Token and PIN.",
                    );
                    return Task::none();
                }
                self.settings_modal.is_authenticating_pass = true;
                self.settings_modal.clear_status();
                let cookie_header = self.cookie_store.cookie_header_value();
                let ua = self.settings.user_agent.clone();
                Task::perform(
                    async move {
                        let client =
                            crate::model::api::client::ChanClient::new(crate::model::api::ChanSite::four_chan());
                        client
                            .authenticate_pass(&token, &pin, &ua, cookie_header.as_deref())
                            .await
                    },
                    |res| Message::Settings(SettingsMessage::PassLoginCompleted(res)),
                )
            }
            SettingsMessage::PassLoginCompleted(result) => {
                self.settings_modal.is_authenticating_pass = false;
                match result {
                    Ok(outcome) => {
                        self.cookie_store
                            .ingest_set_cookie_headers(&outcome.set_cookies);
                        self.cookie_store.set("pass_enabled", "1");
                        let _ = self.cookie_store.save();
                        self.settings_modal.sync_cookies(&self.cookie_store);
                        self.settings_modal.pass_pin_input.clear();
                        self.settings_modal.set_status(
                            SettingsTab::Auth,
                            format!("✓ {}", outcome.message),
                        );
                    }
                    Err(err) => {
                        self.settings_modal.set_status(
                            SettingsTab::Auth,
                            format!("Pass login failed: {}", err),
                        );
                    }
                }
                Task::none()
            }
            SettingsMessage::RawCookieInputChanged(val) => {
                self.settings_modal.raw_cookie_input = val;
                Task::none()
            }
            SettingsMessage::ImportRawCookies => {
                let (count, extracted_ua) = self
                    .cookie_store
                    .import_headers_or_cookies(&self.settings_modal.raw_cookie_input);
                let _ = self.cookie_store.save();
                self.settings_modal.sync_cookies(&self.cookie_store);
                self.settings_modal.raw_cookie_input.clear();
                if let Some(ua) = extracted_ua {
                    self.settings.user_agent = ua.clone();
                    self.settings_modal.user_agent_input = ua;
                    let _ = self.settings.save();
                    self.settings_modal.set_status(
                        SettingsTab::Auth,
                        format!(
                            "✓ Imported {} cookie(s) & updated matching User-Agent",
                            count
                        ),
                    );
                } else {
                    self.settings_modal.set_status(
                        SettingsTab::Auth,
                        format!("✓ Imported {} cookie(s) into cookies.json", count),
                    );
                }
                Task::none()
            }
            SettingsMessage::PasteHeadersFromClipboard => {
                iced::clipboard::read(iced::clipboard::Kind::Text).map(|res| {
                    if let Ok(content_arc) = res
                        && let iced::clipboard::Content::Text(ref txt) = *content_arc
                    {
                        return Message::Settings(SettingsMessage::RawCookieInputChanged(
                            txt.clone(),
                        ));
                    }
                    Message::AnimationTick
                })
                .chain(Task::done(Message::Settings(
                    SettingsMessage::ImportRawCookies,
                )))
            }
            SettingsMessage::OpenEmailVerificationSignIn => {
                if !crate::model::settings::is_test_env() {
                    let _ = crate::gui::video::open_native_player("https://sys.4chan.org/signin");
                }
                self.settings_modal.set_status(
                    SettingsTab::Auth,
                    "🌐 Opened https://sys.4chan.org/signin — verify your email in browser, then copy '4chan_pass' (or Request Headers) and click Paste.",
                );
                Task::none()
            }
            SettingsMessage::ClearCookies => {
                self.cookie_store.clear();
                let _ = self.cookie_store.save();
                self.settings_modal.sync_cookies(&self.cookie_store);
                self.settings_modal.set_status(
                    SettingsTab::Auth,
                    "✓ Cleared all stored cookies",
                );
                Task::none()
            }
            SettingsMessage::UserAgentChanged(val) => {
                self.settings_modal.user_agent_input = val.clone();
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    self.settings.user_agent = trimmed.to_string();
                    let _ = self.settings.save();
                }
                Task::none()
            }
            SettingsMessage::DefaultNameChanged(val) => {
                self.settings_modal.default_name_input = val.clone();
                self.settings.default_post_name = val.trim().to_string();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::DeletionPasswordChanged(val) => {
                self.settings_modal.deletion_password_input = val.clone();
                self.settings.deletion_password = val.trim().to_string();
                let _ = self.settings.save();
                Task::none()
            }
            SettingsMessage::SavePostingDefaults => {
                let ua = self.settings_modal.user_agent_input.trim().to_string();
                if !ua.is_empty() {
                    self.settings.user_agent = ua;
                }
                self.settings.default_post_name =
                    self.settings_modal.default_name_input.trim().to_string();
                self.settings.deletion_password = self
                    .settings_modal
                    .deletion_password_input
                    .trim()
                    .to_string();
                let _ = self.settings.save();
                self.settings_modal.set_status(
                    SettingsTab::Auth,
                    "✓ Saved posting defaults & User-Agent",
                );
                Task::none()
            }
        }
    }
}
