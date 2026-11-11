use std::path::PathBuf;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::IcedApp;
use crate::model::settings::AppSettings;

impl IcedApp {
    pub(crate) fn open_settings(&mut self) -> Task<Message> {
        self.is_settings_open = true;
        self.settings_storage_input = self.settings.storage_directory.to_string_lossy().to_string();
        self.settings_config_input = self.settings.config_path.as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| AppSettings::settings_file_path().to_string_lossy().to_string());
        self.settings_session_input = self.settings.session_path.as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| crate::model::tab::TabTree::session_file_path().to_string_lossy().to_string());
        self.settings_status_message = None;
        self.settings_keybind_inputs.clear();
        for (action, chords) in &self.settings.keybinds {
            self.settings_keybind_inputs.insert(action.clone(), chords.join(", "));
        }
        self.settings_filter_inputs.clear();
        for (cat, text) in &self.settings.post_filters {
            self.settings_filter_inputs.insert(cat.clone(), iced::widget::text_editor::Content::with_text(text));
        }
        Task::none()
    }

    pub(crate) fn close_settings(&mut self) -> Task<Message> {
        self.is_settings_open = false;
        self.settings_status_message = None;
        Task::none()
    }

    pub(crate) fn select_theme(&mut self, theme: String) -> Task<Message> {
        self.settings.theme = theme;
        if self.settings.theme == "custom" && self.settings.custom_colors.is_none() {
            self.settings.custom_colors = Some(crate::model::settings::CustomColors::from_palette(&self.active_palette));
        }
        self.active_palette = self.settings.resolve_palette();
        let _ = self.settings.save();
        Task::none()
    }

    pub(crate) fn update_custom_color(&mut self, field: String, value: String) -> Task<Message> {
        if self.settings.custom_colors.is_none() {
            self.settings.custom_colors = Some(crate::model::settings::CustomColors::from_palette(&self.active_palette));
        }
        if let Some(colors) = &mut self.settings.custom_colors {
            match field.as_str() {
                "bg_base" => colors.bg_base = value,
                "bg_surface" => colors.bg_surface = value,
                "bg_card" => colors.bg_card = value,
                "bg_card_alt" => colors.bg_card_alt = value,
                "bg_card_hover" => colors.bg_card_hover = value,
                "bg_input" => colors.bg_input = value,
                "bg_input_alt" => colors.bg_input_alt = value,
                "border_color" => colors.border_color = value,
                "border_subtle" => colors.border_subtle = value,
                "accent" => colors.accent = value,
                "accent_hover" => colors.accent_hover = value,
                "accent_green" => colors.accent_green = value,
                "accent_orange" => colors.accent_orange = value,
                "danger" => colors.danger = value,
                "danger_hover" => colors.danger_hover = value,
                "text_primary" => colors.text_primary = value,
                "text_secondary" => colors.text_secondary = value,
                "text_muted" => colors.text_muted = value,
                "match_highlight" => colors.match_highlight = value,
                _ => {}
            }
        }
        self.active_palette = self.settings.resolve_palette();
        let _ = self.settings.save();
        Task::none()
    }

    pub(crate) fn reset_custom_colors(&mut self, base: String) -> Task<Message> {
        let palette = match base.to_lowercase().as_str() {
            "light" => crate::gui::theme::LIGHT_PALETTE,
            _ => crate::gui::theme::DARK_PALETTE,
        };
        self.settings.custom_colors = Some(crate::model::settings::CustomColors::from_palette(&palette));
        self.active_palette = self.settings.resolve_palette();
        let _ = self.settings.save();
        Task::none()
    }

    pub(crate) fn save_storage_directory(&mut self) -> Task<Message> {
        let trimmed = self.settings_storage_input.trim();
        if !trimmed.is_empty() {
            let new_dir = PathBuf::from(trimmed);
            let _ = std::fs::create_dir_all(&new_dir);
            self.settings.storage_directory = new_dir.clone();
            let _ = self.settings.save();
            self.settings_status_message = Some(format!("✓ Saved & Active: {}", new_dir.display()));
        }
        Task::none()
    }

    pub(crate) fn reset_storage_directory_to_default(&mut self) -> Task<Message> {
        let default_dir = AppSettings::default_storage_dir();
        self.settings_storage_input = default_dir.to_string_lossy().to_string();
        let _ = std::fs::create_dir_all(&default_dir);
        self.settings.storage_directory = default_dir.clone();
        let _ = self.settings.save();
        self.settings_status_message = Some(format!("✓ Reset to Default: {}", default_dir.display()));
        Task::none()
    }

    pub(crate) fn save_config_path(&mut self) -> Task<Message> {
        let trimmed = self.settings_config_input.trim();
        if !trimmed.is_empty() {
            let new_path = PathBuf::from(trimmed);
            if let Some(parent) = new_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = self.settings.save_to(&new_path);
            self.settings.config_path = Some(new_path.clone());
            let _ = self.settings.save();
            self.settings_status_message = Some(format!("✓ Config Path Saved: {}", new_path.display()));
        }
        Task::none()
    }

    pub(crate) fn reset_config_path_to_default(&mut self) -> Task<Message> {
        let default_path = AppSettings::default_settings_file_path();
        self.settings_config_input = default_path.to_string_lossy().to_string();
        self.settings.config_path = None;
        let _ = self.settings.save();
        self.settings_status_message = Some(format!("✓ Config Path Reset to Default: {}", default_path.display()));
        Task::none()
    }

    pub(crate) fn save_session_path(&mut self) -> Task<Message> {
        let trimmed = self.settings_session_input.trim();
        if !trimmed.is_empty() {
            let new_path = PathBuf::from(trimmed);
            if let Some(parent) = new_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            self.settings.session_path = Some(new_path.clone());
            let _ = self.settings.save();
            let _ = self.tab_tree.save_session_to(&new_path);
            self.settings_status_message = Some(format!("✓ Session Path Saved: {}", new_path.display()));
        }
        Task::none()
    }

    pub(crate) fn reset_session_path_to_default(&mut self) -> Task<Message> {
        let default_path = crate::model::tab::TabTree::default_session_file_path();
        self.settings_session_input = default_path.to_string_lossy().to_string();
        self.settings.session_path = None;
        let _ = self.settings.save();
        let _ = self.tab_tree.save_session_to(&default_path);
        self.settings_status_message = Some(format!("✓ Session Path Reset to Default: {}", default_path.display()));
        Task::none()
    }

    pub(crate) fn open_storage_directory_in_file_manager(&mut self) -> Task<Message> {
        let _ = std::fs::create_dir_all(&self.settings.storage_directory);
        let _ = crate::gui::video::open_native_player(&self.settings.storage_directory.to_string_lossy());
        Task::none()
    }

    pub(crate) fn toggle_settings_auto_archive(&mut self) -> Task<Message> {
        self.settings.auto_archive = !self.settings.auto_archive;
        let _ = self.settings.save();
        Task::none()
    }

    pub(crate) fn toggle_settings_auto_update(&mut self) -> Task<Message> {
        self.settings.auto_update_threads = !self.settings.auto_update_threads;
        let _ = self.settings.save();
        Task::none()
    }

    pub(crate) fn increase_font_size(&mut self) -> Task<Message> {
        let cur = self.settings.post_font_scale;
        self.settings.post_font_scale = ((cur + 0.1).min(2.5) * 10.0).round() / 10.0;
        let _ = self.settings.save();
        Task::none()
    }

    pub(crate) fn decrease_font_size(&mut self) -> Task<Message> {
        let cur = self.settings.post_font_scale;
        self.settings.post_font_scale = ((cur - 0.1).max(0.6) * 10.0).round() / 10.0;
        let _ = self.settings.save();
        Task::none()
    }

    pub(crate) fn reset_font_size(&mut self) -> Task<Message> {
        self.settings.post_font_scale = 1.0;
        let _ = self.settings.save();
        Task::none()
    }

    pub(crate) fn reset_keybinds_to_default(&mut self) -> Task<Message> {
        self.settings.keybinds = crate::model::command::default_keybinds();
        self.settings_keybind_inputs.clear();
        for (action, chords) in &self.settings.keybinds {
            self.settings_keybind_inputs.insert(action.clone(), chords.join(", "));
        }
        let _ = self.settings.save();
        self.settings_status_message = Some("✓ Keybindings reset to defaults".to_string());
        Task::none()
    }

    pub(crate) fn update_action_keybinds(&mut self, action: String, keys_str: String) -> Task<Message> {
        self.settings_keybind_inputs.insert(action.clone(), keys_str.clone());

        let keys: Vec<String> = keys_str
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        for (other_action, other_keys) in self.settings.keybinds.iter_mut() {
            if other_action != &action {
                other_keys.retain(|k| {
                    let other_chord = crate::model::command::KeybindChord::parse(k);
                    !keys.iter().any(|new_k| crate::model::command::KeybindChord::parse(new_k) == other_chord)
                });
            }
        }

        self.settings.keybinds.insert(action, keys);
        let _ = self.settings.save();
        Task::none()
    }

    pub(crate) fn select_settings_tab(&mut self, tab: crate::gui::app::SettingsTab) -> Task<Message> {
        self.settings_active_tab = tab;
        Task::none()
    }

    pub(crate) fn select_filter_category(&mut self, category: String) -> Task<Message> {
        self.settings_active_filter_category = category;
        Task::none()
    }

    pub(crate) fn handle_filter_action(&mut self, action: iced::widget::text_editor::Action) -> Task<Message> {
        let cat = self.settings_active_filter_category.clone();
        let content = self.settings_filter_inputs.entry(cat.clone()).or_default();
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

    pub(crate) fn update_post_filter(&mut self, category: String, filter_text: String) -> Task<Message> {
        self.settings_filter_inputs.insert(category.clone(), iced::widget::text_editor::Content::with_text(&filter_text));
        self.settings.post_filters.insert(category, filter_text);
        self.compiled_filters = self.settings.compile_filters();
        let _ = self.settings.save();
        let tab_ids: Vec<_> = self.tab_tree.nodes.keys().copied().collect();
        for tab_id in tab_ids {
            self.ensure_focused_item_visible(tab_id);
        }
        Task::none()
    }
}
