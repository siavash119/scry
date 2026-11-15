use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::IcedApp;
use crate::gui::components::settings_modal::{SettingsMessage, SettingsTab};
use crate::gui::theme::CustomColorsExt;
use crate::model::settings::CustomColors;

impl IcedApp {
    pub(crate) fn open_settings(&mut self) -> Task<Message> {
        self.settings_modal.open(&self.settings);
        self.settings_modal.sync_cookies(&self.cookie_store);
        if let Some(win_id) = self.settings_window_id {
            return iced::window::gain_focus(win_id);
        }
        if self.main_window_id.is_some() {
            let w = self.settings.settings_window_width.max(540.0);
            let h = self.settings.settings_window_height.max(420.0);
            self.settings_window_width = w;
            self.settings_window_height = h;
            let (win_id, open_task) = iced::window::open(iced::window::Settings {
                size: iced::Size::new(w, h),
                position: iced::window::Position::Centered,
                min_size: Some(iced::Size::new(540.0, 420.0)),
                #[cfg(target_os = "linux")]
                platform_specific: iced::window::settings::PlatformSpecific {
                    application_id: "rschan,settings".to_string(),
                    override_redirect: false,
                },
                ..Default::default()
            });
            self.settings_window_id = Some(win_id);
            return open_task.map(Message::SettingsWindowOpened);
        }
        Task::none()
    }

    pub(crate) fn close_settings(&mut self) -> Task<Message> {
        self.settings_modal.close();
        if let Some(win_id) = self.settings_window_id.take() {
            return iced::window::close(win_id);
        }
        Task::none()
    }

    pub(crate) fn persist_settings(&mut self) {
        if self.plugin_ctx.is_some() {
            self.pending_outcome.save_settings = true;
        } else {
            let _ = self.settings.save();
        }
    }

    fn refresh_filters_and_save(&mut self) {
        self.compiled_filters = self.settings.compile_filters();
        self.persist_settings();
        let tab_ids: Vec<_> = self.tab_tree.nodes.keys().copied().collect();
        for tab_id in tab_ids {
            self.ensure_focused_item_visible(tab_id);
        }
    }

    pub(crate) fn handle_settings_message(&mut self, msg: SettingsMessage) -> Task<Message> {
        match msg {
            SettingsMessage::Open => {
                if self.plugin_ctx.is_some() {
                    self.settings_modal.sync_cookies(&self.cookie_store);
                    self.pending_outcome.open_settings_section = Some("chan:general".to_string());
                    return Task::none();
                }
                self.open_settings()
            }
            SettingsMessage::Close => self.close_settings(),
            SettingsMessage::TabSelected(tab) => {
                self.settings_modal.select_tab(tab);
                Task::none()
            }
            SettingsMessage::ThemeSelected(theme) => {
                self.settings.theme = theme;
                if self.settings.theme == "custom" && self.settings.custom_colors.is_none() {
                    self.settings.custom_colors =
                        Some(CustomColors::from_palette(&self.active_palette));
                }
                self.active_palette = self.settings.resolve_palette();
                self.persist_settings();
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
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ResetCustomColors(base) => {
                let palette = match base.to_lowercase().as_str() {
                    "light" => crate::gui::theme::LIGHT_PALETTE,
                    _ => crate::gui::theme::DARK_PALETTE,
                };
                self.settings.custom_colors = Some(CustomColors::from_palette(&palette));
                self.active_palette = self.settings.resolve_palette();
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::StorageInputChanged(val) => {
                self.settings_modal.storage_input = val;
                Task::none()
            }
            SettingsMessage::SaveStorageDirectory => {
                if let Some(new_dir) = self.settings_modal.apply_storage_path(&mut self.settings) {
                    let _ = std::fs::create_dir_all(&new_dir);
                    self.persist_settings();
                }
                Task::none()
            }
            SettingsMessage::ResetStorageDirectoryToDefault => {
                let default_dir = if let Some(ref ctx) = self.plugin_ctx {
                    let dir = ctx.plugin_data_dir.join("storage");
                    self.settings.storage_directory = dir.clone();
                    self.settings_modal.storage_input = dir.to_string_lossy().to_string();
                    self.settings_modal.set_plugin_section_status(
                        "storage",
                        SettingsTab::Storage,
                        format!("✓ Reset to Default: {}", dir.display()),
                    );
                    dir
                } else {
                    self.settings_modal.reset_storage_path(&mut self.settings)
                };
                let _ = std::fs::create_dir_all(&default_dir);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::OpenStorageDirectoryInFileManager => {
                let _ = std::fs::create_dir_all(&self.settings.storage_directory);
                let is_sandboxed = self
                    .plugin_ctx
                    .as_ref()
                    .is_some_and(|c| c.is_sandboxed)
                    || crate::model::settings::is_test_env();
                if !is_sandboxed {
                    let _ = crate::gui::video::open_native_player(
                        &self.settings.storage_directory.to_string_lossy(),
                    );
                }
                Task::none()
            }
            SettingsMessage::ConfigInputChanged(val) => {
                self.settings_modal.config_input = val;
                Task::none()
            }
            SettingsMessage::SaveConfigPath => {
                if let Some(new_path) = self.settings_modal.apply_config_path(&mut self.settings) {
                    if let Some(parent) = new_path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = self.settings.save_to(&new_path);
                    self.persist_settings();
                }
                Task::none()
            }
            SettingsMessage::ResetConfigPathToDefault => {
                let _ = self.settings_modal.reset_config_path(&mut self.settings);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::SessionInputChanged(val) => {
                self.settings_modal.session_input = val;
                Task::none()
            }
            SettingsMessage::SaveSessionPath => {
                if let Some(new_path) = self.settings_modal.apply_session_path(&mut self.settings) {
                    if let Some(parent) = new_path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    self.persist_settings();
                    if self.plugin_ctx.is_none() {
                        let _ = self.tab_tree.save_session_to(&new_path);
                    }
                }
                Task::none()
            }
            SettingsMessage::ResetSessionPathToDefault => {
                let default_path = self.settings_modal.reset_session_path(&mut self.settings);
                self.persist_settings();
                if self.plugin_ctx.is_none() {
                    let _ = self.tab_tree.save_session_to(&default_path);
                }
                Task::none()
            }
            SettingsMessage::ToggleAutoArchive => {
                self.settings.auto_archive = !self.settings.auto_archive;
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ToggleAutoUpdate => {
                self.settings.auto_update_threads = !self.settings.auto_update_threads;
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ToggleScreenshotSaveToArchive => {
                self.settings.screenshot_save_to_archive =
                    !self.settings.screenshot_save_to_archive;
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ToggleScreenshotCopyToClipboard => {
                self.settings.screenshot_copy_to_clipboard =
                    !self.settings.screenshot_copy_to_clipboard;
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ScreenshotStorageModeSelected(mode) => {
                self.settings_modal
                    .select_screenshot_storage_mode(&mut self.settings, mode);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ScreenshotsInputChanged(val) => {
                self.settings_modal.screenshots_input = val;
                Task::none()
            }
            SettingsMessage::SaveScreenshotsDirectory => {
                if let Some(new_dir) = self
                    .settings_modal
                    .apply_screenshots_path(&mut self.settings)
                {
                    let _ = std::fs::create_dir_all(&new_dir);
                    self.persist_settings();
                }
                Task::none()
            }
            SettingsMessage::ResetScreenshotsDirectoryToDefault => {
                let default_dir = if let Some(ref ctx) = self.plugin_ctx {
                    let dir = ctx.plugin_data_dir.join("screenshots");
                    self.settings.screenshots_directory = dir.clone();
                    self.settings_modal.screenshots_input = dir.to_string_lossy().to_string();
                    let active_tab = self.settings_modal.active_tab;
                    self.settings_modal.set_plugin_section_status(
                        "screenshots",
                        active_tab,
                        format!("✓ Screenshots Path Reset to Default: {}", dir.display()),
                    );
                    dir
                } else {
                    self.settings_modal
                        .reset_screenshots_path(&mut self.settings)
                };
                let _ = std::fs::create_dir_all(&default_dir);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::OpenScreenshotsDirectoryInFileManager => {
                let _ = std::fs::create_dir_all(&self.settings.screenshots_directory);
                let is_sandboxed = self
                    .plugin_ctx
                    .as_ref()
                    .is_some_and(|c| c.is_sandboxed)
                    || crate::model::settings::is_test_env();
                if !is_sandboxed {
                    let _ = crate::gui::video::open_native_player(
                        &self.settings.screenshots_directory.to_string_lossy(),
                    );
                }
                Task::none()
            }
            SettingsMessage::ScreenshotThreadTemplateChanged(val) => {
                self.settings_modal.screenshot_thread_template_input = val;
                Task::none()
            }
            SettingsMessage::ScreenshotContainerTemplateChanged(val) => {
                self.settings_modal.screenshot_container_template_input = val;
                Task::none()
            }
            SettingsMessage::ScreenshotTargetSingleChanged(val) => {
                self.settings_modal.screenshot_target_single_input = val;
                Task::none()
            }
            SettingsMessage::ScreenshotTargetSelectedChanged(val) => {
                self.settings_modal.screenshot_target_selected_input = val;
                Task::none()
            }
            SettingsMessage::ScreenshotTargetFullChanged(val) => {
                self.settings_modal.screenshot_target_full_input = val;
                Task::none()
            }
            SettingsMessage::SaveScreenshotFilenameConfig => {
                self.settings_modal
                    .apply_screenshot_filename_config(&mut self.settings);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ResetScreenshotFilenameConfig => {
                self.settings_modal
                    .reset_screenshot_filename_config(&mut self.settings);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::AutoUpdateIntervalInputChanged(val) => {
                self.settings_modal.auto_update_interval_input = val;
                if self
                    .settings_modal
                    .apply_auto_update_interval_input(&mut self.settings)
                {
                    self.persist_settings();
                }
                Task::none()
            }
            SettingsMessage::IncreaseAutoUpdateInterval => {
                self.settings_modal
                    .step_auto_update_interval(&mut self.settings, 5);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::DecreaseAutoUpdateInterval => {
                self.settings_modal
                    .step_auto_update_interval(&mut self.settings, -5);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ResetAutoUpdateInterval => {
                self.settings_modal
                    .reset_auto_update_interval(&mut self.settings);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::IncreaseFontSize => {
                self.settings.step_font_scale(0.1);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::DecreaseFontSize => {
                self.settings.step_font_scale(-0.1);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ResetFontSize => {
                self.settings.reset_font_scale();
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::OpCommentMaxHeightInputChanged(val) => {
                self.settings_modal.op_comment_max_height_input = val;
                if self
                    .settings_modal
                    .apply_op_comment_max_height_input(&mut self.settings)
                {
                    self.persist_settings();
                }
                Task::none()
            }
            SettingsMessage::IncreaseOpCommentMaxHeight => {
                self.settings_modal
                    .step_op_comment_max_height(&mut self.settings, 20.0);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::DecreaseOpCommentMaxHeight => {
                self.settings_modal
                    .step_op_comment_max_height(&mut self.settings, -20.0);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ResetOpCommentMaxHeight => {
                self.settings_modal
                    .reset_op_comment_max_height(&mut self.settings);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::PostCardWidthModeSelected(mode) => {
                self.settings.post_card_width_mode = mode;
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::PostCardMaxWidthInputChanged(val) => {
                self.settings_modal.post_card_max_width_input = val;
                if self
                    .settings_modal
                    .apply_post_card_max_width_input(&mut self.settings)
                {
                    self.persist_settings();
                }
                Task::none()
            }
            SettingsMessage::IncreasePostCardMaxWidth => {
                self.settings_modal
                    .step_post_card_max_width(&mut self.settings, 40.0);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::DecreasePostCardMaxWidth => {
                self.settings_modal
                    .step_post_card_max_width(&mut self.settings, -40.0);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ZeroPostCardMaxWidth => {
                self.settings_modal
                    .set_zero_post_card_max_width(&mut self.settings);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ResetPostCardMaxWidth => {
                self.settings_modal
                    .reset_post_card_max_width(&mut self.settings);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::KeybindSearchChanged(val) => {
                self.settings_modal.keybind_search_input = val;
                Task::none()
            }
            SettingsMessage::ResetKeybindsToDefault => {
                self.settings_modal.reset_all_keybinds(&mut self.settings);
                self.compiled_keybinds = self.settings.compile_keybinds();
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::ResetSingleActionKeybind(action) => {
                self.settings_modal
                    .reset_keybind_action(&mut self.settings, &action);
                self.compiled_keybinds = self.settings.compile_keybinds();
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::UpdateActionKeybinds { action, keys_str } => {
                self.settings_modal
                    .update_action_keybinds(&mut self.settings, &action, &keys_str);
                self.compiled_keybinds = self.settings.compile_keybinds();
                self.persist_settings();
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
                self.refresh_filters_and_save();
                Task::none()
            }
            SettingsMessage::UpdatePostFilter {
                category,
                filter_text,
            } => {
                self.settings_modal
                    .update_post_filter(&mut self.settings, category, filter_text);
                self.refresh_filters_and_save();
                Task::none()
            }
            SettingsMessage::ClearFilterCategory(category) => {
                self.settings_modal
                    .clear_filter_category(&mut self.settings, &category);
                self.refresh_filters_and_save();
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
                        let client = crate::model::api::client::ChanClient::new(
                            crate::model::api::ChanSite::four_chan(),
                        );
                        client
                            .authenticate_pass(&token, &pin, &ua, cookie_header.as_deref())
                            .await
                    },
                    |res| Message::Settings(SettingsMessage::PassLoginCompleted(res)),
                )
            }
            SettingsMessage::PassLoginCompleted(result) => {
                if self
                    .settings_modal
                    .apply_pass_auth_outcome(&mut self.cookie_store, result)
                {
                    let _ = self.cookie_store.save();
                }
                Task::none()
            }
            SettingsMessage::RawCookieInputChanged(val) => {
                self.settings_modal.raw_cookie_input = val;
                Task::none()
            }
            SettingsMessage::ImportRawCookies => {
                let ua_updated = self
                    .settings_modal
                    .apply_imported_cookies(&mut self.settings, &mut self.cookie_store);
                let _ = self.cookie_store.save();
                if ua_updated {
                    self.persist_settings();
                }
                Task::none()
            }
            SettingsMessage::OpenEmailVerificationSignIn => {
                if self.plugin_ctx.is_some() {
                    self.pending_outcome
                        .cross_url_actions
                        .push(bough_iced::CrossUrlRequest {
                            source_tab: self.tab_tree.active_tab_id,
                            url: "https://sys.4chan.org/signin".to_string(),
                            mode: bough_iced::CrossUrlMode::ForceExternal,
                        });
                } else if !crate::model::settings::is_test_env() {
                    let _ = crate::gui::video::open_native_player("https://sys.4chan.org/signin");
                }
                self.settings_modal.set_status(
                    SettingsTab::Auth,
                    "🌐 Opened https://sys.4chan.org/signin — verify your email in browser, then paste '4chan_pass' (or Request Headers) and click Import Cookies.",
                );
                Task::none()
            }
            SettingsMessage::ClearCookies => {
                self.settings_modal
                    .clear_all_cookies(&mut self.cookie_store);
                let _ = self.cookie_store.save();
                Task::none()
            }
            SettingsMessage::UserAgentChanged(val) => {
                if self
                    .settings_modal
                    .update_user_agent(&mut self.settings, val)
                {
                    self.persist_settings();
                }
                Task::none()
            }
            SettingsMessage::DefaultNameChanged(val) => {
                self.settings_modal
                    .update_default_name(&mut self.settings, val);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::DeletionPasswordChanged(val) => {
                self.settings_modal
                    .update_deletion_password(&mut self.settings, val);
                self.persist_settings();
                Task::none()
            }
            SettingsMessage::SavePostingDefaults => {
                self.settings_modal.save_posting_defaults(&mut self.settings);
                self.persist_settings();
                Task::none()
            }
        }
    }
}
