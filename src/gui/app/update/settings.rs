use std::path::PathBuf;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::IcedApp;
use crate::gui::components::settings_modal::SettingsMessage;
use crate::model::settings::{AppSettings, CustomColors};

impl IcedApp {
    pub(crate) fn open_settings(&mut self) -> Task<Message> {
        self.settings_modal.open(&self.settings);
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
                    self.settings_modal.status_message =
                        Some(format!("✓ Saved & Active: {}", new_dir.display()));
                }
                Task::none()
            }
            SettingsMessage::ResetStorageDirectoryToDefault => {
                let default_dir = AppSettings::default_storage_dir();
                self.settings_modal.storage_input = default_dir.to_string_lossy().to_string();
                let _ = std::fs::create_dir_all(&default_dir);
                self.settings.storage_directory = default_dir.clone();
                let _ = self.settings.save();
                self.settings_modal.status_message =
                    Some(format!("✓ Reset to Default: {}", default_dir.display()));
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
                    self.settings_modal.status_message =
                        Some(format!("✓ Config Path Saved: {}", new_path.display()));
                }
                Task::none()
            }
            SettingsMessage::ResetConfigPathToDefault => {
                let default_path = AppSettings::default_settings_file_path();
                self.settings_modal.config_input = default_path.to_string_lossy().to_string();
                self.settings.config_path = None;
                let _ = self.settings.save();
                self.settings_modal.status_message = Some(format!(
                    "✓ Config Path Reset to Default: {}",
                    default_path.display()
                ));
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
                    self.settings_modal.status_message =
                        Some(format!("✓ Session Path Saved: {}", new_path.display()));
                }
                Task::none()
            }
            SettingsMessage::ResetSessionPathToDefault => {
                let default_path = crate::model::tab::TabTree::default_session_file_path();
                self.settings_modal.session_input = default_path.to_string_lossy().to_string();
                self.settings.session_path = None;
                let _ = self.settings.save();
                let _ = self.tab_tree.save_session_to(&default_path);
                self.settings_modal.status_message = Some(format!(
                    "✓ Session Path Reset to Default: {}",
                    default_path.display()
                ));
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
            SettingsMessage::ResetKeybindsToDefault => {
                self.settings.keybinds = crate::model::command::default_keybinds();
                self.settings_modal.sync_keybind_inputs(&self.settings);
                let _ = self.settings.save();
                self.settings_modal.status_message =
                    Some("✓ Keybindings reset to defaults".to_string());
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
            SettingsMessage::SavePostFilters => Task::none(),
        }
    }
}
