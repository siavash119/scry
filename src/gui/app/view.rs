use iced::Widget;
use iced::widget::{
    button, column, container, mouse_area, pick_list, row, scrollable, stack, text, text_editor,
    text_input, Space,
};
use iced::{Element, Length};

use crate::gui::app::message::Message;
use crate::gui::app::{IcedApp, SettingsTab};
use crate::gui::components::content::ContentArea;
use crate::gui::components::sidebar::Sidebar;

impl IcedApp {
    pub fn view(&self) -> Element<'_, Message> {
        let palette = &self.active_palette;
        let p = *palette;
        let sidebar = if self.sidebar_visible {
            let width = if self.settings.sidebar_width < 100.0 {
                250.0
            } else {
                self.settings.sidebar_width
            };
            Some(
                Sidebar::view(
                    &self.tab_tree,
                    &self.sidebar_url_input,
                    self.dragged_tab,
                    self.drop_target,
                    self.context_menu_tab,
                    self.renaming_tab,
                    &self.renaming_title,
                    width,
                    palette,
                    self.tab_blink.as_ref(),
                )
                .map(Message::Sidebar)
                .boxed(),
            )
        } else {
            None
        };

        let active_state = self
            .tab_tree
            .active_tab_id
            .and_then(|id| self.tab_states.get(&id))
            .unwrap_or(&self.default_state);

        let content_area = ContentArea::view(
            &self.tab_tree,
            active_state,
            self.is_refreshing,
            self.settings.auto_update_threads,
            self.settings.post_font_scale,
            &self.settings.storage_directory,
            &self.gif_cache,
            self.animation_start.elapsed(),
            self.is_search_open,
            palette,
            &self.compiled_filters,
        );

        let mut main_body = row![].width(Length::Fill).height(Length::Fill);
        if let Some(s) = sidebar {
            main_body = main_body.push(s);

            let is_resizing = self.is_resizing_sidebar;
            let resizer = mouse_area(
                container(Space::new())
                    .width(Length::Fixed(5.0))
                    .height(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: if is_resizing {
                            Some(p.accent.into())
                        } else {
                            Some(p.border_color.into())
                        },
                        ..Default::default()
                    }),
            )
            .interaction(iced::mouse::Interaction::ResizingHorizontally)
            .on_press(Message::SidebarResizeStarted)
            .on_release(Message::SidebarResizeEnded)
            .on_double_click(Message::SidebarResizeReset);

            main_body = main_body.push(resizer.boxed());
        }
        main_body = main_body.push(content_area);

        let base_layout = container(main_body)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                ..Default::default()
            });

        if self.is_settings_open {
            stack![base_layout, self.view_settings_modal()]
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed()
        } else {
            base_layout.boxed()
        }
    }

    fn view_settings_modal<'a>(&'a self) -> Element<'a, Message> {
        let p = self.active_palette;

        let title_row = row![
            text("⚙ Application Settings").size(18).color(p.text_primary),
            Space::new().width(Length::Fill),
            button(text("✕").size(14).color(p.text_muted))
                .padding([2, 6])
                .style(|_theme, _status| iced::widget::button::Style::default())
                .on_press(Message::CloseSettings),
        ]
        .align_y(iced::Alignment::Center);

        // Section: Storage (Archive Directory & Database, Config Path, Session Path)
        let archive_header = text("LOCAL ARCHIVES & DATABASE (archive.db)").size(11).color(p.accent);
        let archive_desc = text(
            "Directory for thread JSON, media files, and SQLite metadata database. (Override via env var RSCHAN_ARCHIVE_PATH or RSCHAN_STORAGE_PATH)",
        )
        .size(12)
        .color(p.text_muted);

        let archive_input = text_input("Enter archive directory path...", &self.settings_storage_input)
            .on_input(Message::SettingsStorageInputChanged)
            .on_submit(Message::SaveStorageDirectory)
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
        .on_press(Message::SaveStorageDirectory);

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
        .on_press(Message::OpenStorageDirectoryInFileManager);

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
        .on_press(Message::ResetStorageDirectoryToDefault);

        let archive_actions = row![save_archive_btn, open_archive_btn, reset_archive_btn]
            .spacing(6)
            .align_y(iced::Alignment::Center);

        let active_archive_info = text(format!(
            "Active: {} (Database: {})",
            self.settings.storage_directory.display(),
            self.settings.storage_directory.join("archive.db").display()
        ))
        .size(11)
        .color(p.text_muted);

        // Section: Config File Path
        let config_header = text("CONFIGURATION FILE (settings.json)").size(11).color(p.accent);
        let config_desc = text(
            "Location of settings.json storing preferences, theme colors, keybinds, and filters. (Override via env var RSCHAN_CONFIG_PATH or RSCHAN_SETTINGS_PATH)",
        )
        .size(12)
        .color(p.text_muted);

        let config_input = text_input("Enter settings.json path...", &self.settings_config_input)
            .on_input(Message::SettingsConfigInputChanged)
            .on_submit(Message::SaveConfigPath)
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
        .on_press(Message::SaveConfigPath);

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
        .on_press(Message::ResetConfigPathToDefault);

        let config_actions = row![save_config_btn, reset_config_btn]
            .spacing(6)
            .align_y(iced::Alignment::Center);

        let active_config_path = self.settings.config_path.as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| crate::model::settings::AppSettings::settings_file_path().to_string_lossy().to_string());
        let active_config_info = text(format!("Active: {}", active_config_path))
            .size(11)
            .color(p.text_muted);

        // Section: Session State File Path
        let session_header = text("TAB SESSION STATE (tab_tree_session.json)").size(11).color(p.accent);
        let session_desc = text(
            "Location of tab_tree_session.json persisting open tabs, hierarchies, and unread counts. (Override via env var RSCHAN_SESSION_PATH)",
        )
        .size(12)
        .color(p.text_muted);

        let session_input = text_input("Enter tab_tree_session.json path...", &self.settings_session_input)
            .on_input(Message::SettingsSessionInputChanged)
            .on_submit(Message::SaveSessionPath)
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
        .on_press(Message::SaveSessionPath);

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
        .on_press(Message::ResetSessionPathToDefault);

        let session_actions = row![save_session_btn, reset_session_btn]
            .spacing(6)
            .align_y(iced::Alignment::Center);

        let active_session_path = self.settings.session_path.as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| crate::model::tab::TabTree::session_file_path().to_string_lossy().to_string());
        let active_session_info = text(format!("Active: {}", active_session_path))
            .size(11)
            .color(p.text_muted);

        let mut storage_col = column![
            archive_header,
            archive_desc,
            archive_input,
            archive_actions,
            active_archive_info,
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

        if let Some(msg) = &self.settings_status_message {
            let status_badge = container(text(msg).size(12).color(p.accent_green))
                .padding([4, 8])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_input.into()),
                    border: iced::Border {
                        color: p.accent_green,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });
            storage_col = storage_col.push(Space::new().height(Length::Fixed(4.0)).boxed());
            storage_col = storage_col.push(status_badge.boxed());
        }

        // Section: Theme & Colors
        let theme_header = text("THEME & COLORS").size(11).color(p.accent);
        let theme_desc = text(
            "Select a preset theme or customize all 19 application colors.",
        )
        .size(12)
        .color(p.text_muted);

        let is_dark = self.settings.theme.eq_ignore_ascii_case("dark");
        let is_light = self.settings.theme.eq_ignore_ascii_case("light");
        let is_custom = self.settings.theme.eq_ignore_ascii_case("custom");

        let dark_btn = button(text("🌙 Dark Preset").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if is_dark { Some(p.accent.into()) } else { Some(p.bg_card.into()) },
                text_color: p.text_primary,
                border: iced::Border {
                    color: if is_dark { p.accent } else { p.border_color },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .on_press(Message::ThemeSelected("dark".to_string()));

        let light_btn = button(text("☀️ Light Preset").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if is_light { Some(p.accent.into()) } else { Some(p.bg_card.into()) },
                text_color: p.text_primary,
                border: iced::Border {
                    color: if is_light { p.accent } else { p.border_color },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .on_press(Message::ThemeSelected("light".to_string()));

        let custom_btn = button(text("🎨 Custom Theme").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if is_custom { Some(p.accent.into()) } else { Some(p.bg_card.into()) },
                text_color: p.text_primary,
                border: iced::Border {
                    color: if is_custom { p.accent } else { p.border_color },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .on_press(Message::ThemeSelected("custom".to_string()));

        let theme_buttons = row![dark_btn, light_btn, custom_btn]
            .spacing(8)
            .align_y(iced::Alignment::Center);

        let mut theme_col = column![
            theme_header,
            theme_desc,
            theme_buttons,
        ]
        .spacing(8);

        if is_custom {
            let colors = self.settings.custom_colors.clone().unwrap_or_else(|| {
                crate::model::settings::CustomColors::from_palette(&p)
            });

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
                .on_press(Message::ResetCustomColors("dark".to_string()));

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
                .on_press(Message::ResetCustomColors("light".to_string()));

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
                let swatch = container(Space::new().width(Length::Fixed(18.0)).height(Length::Fixed(18.0)))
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
                    .on_input(move |v| Message::CustomColorInputChanged {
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
            text(if self.settings.auto_archive {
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
        .on_press(Message::ToggleSettingsAutoArchive);

        let update_btn = button(
            text(if self.settings.auto_update_threads {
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
        .on_press(Message::ToggleSettingsAutoUpdate);

        let font_label = text(format!("Post Font Scale: {:.1}x", self.settings.post_font_scale))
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
            .on_press(Message::DecreaseFontSize);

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
            .on_press(Message::IncreaseFontSize);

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
            .on_press(Message::ResetFontSize);

        let font_row = row![
            font_label,
            dec_font_btn,
            inc_font_btn,
            reset_font_btn,
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);

        let prefs_col = column![
            prefs_header,
            row![archive_btn, update_btn].spacing(6),
            font_row,
        ]
        .spacing(6);

        // Section: Keybindings
        let keybinds_header = text("KEYBINDINGS").size(11).color(p.accent);
        let keybinds_desc = text("Configure custom keybindings. Separate multiple keys with commas (e.g. 'j, Down').")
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
        .on_press(Message::ResetKeybindsToDefault);

        let mut keybinds_col = column![
            keybinds_header,
            keybinds_desc,
            reset_keys_btn,
        ]
        .spacing(6);

        let action_items = [
            ("increase_indent", "Indent Tab (Make Child)"),
            ("decrease_indent", "Outdent Tab (Promote)"),
            ("move_tab_up", "Move Tab Up"),
            ("move_tab_down", "Move Tab Down"),
            ("collapse_active_tab", "Collapse Active Tab"),
            ("expand_active_tab", "Expand Active Tab"),
            ("navigate_next", "Navigate Next Post"),
            ("navigate_prev", "Navigate Prev Post"),
            ("navigate_next_nested", "Select Next Nested Reply"),
            ("navigate_prev_nested", "Select Prev Nested Reply"),
            ("jump_backward", "Jump Backward in Jump List"),
            ("jump_forward", "Jump Forward in Jump List"),
            ("open_selected", "Open Selected"),
            ("open_thread_background", "Open Thread in Background"),
            ("toggle_images_only", "Toggle Images Only Mode"),
            ("toggle_gallery", "Toggle Gallery Mode"),
            ("toggle_inline_expand", "Expand Selected Media"),
            ("toggle_all_inline_expand", "Expand All Media"),
            ("toggle_video_playback", "Play / Pause Video"),
            ("toggle_video_mute", "Toggle Video Mute"),
            ("toggle_post_nesting", "Toggle Root Post Nesting"),
            ("toggle_sub_nesting", "Toggle Sub-Post Nesting"),
            ("copy_post_text", "Copy Post Text"),
            ("copy_post_media", "Copy Post Media (Original)"),
            ("open_image_external", "Open Image External"),
            ("scroll_selected_to_top", "Scroll Selected to Top"),
            ("scroll_selected_to_bottom", "Scroll Selected to Bottom"),
            ("refresh_view", "Refresh View"),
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
            ("scroll_view_up", "Scroll View Up"),
            ("scroll_view_down", "Scroll View Down"),
            ("scroll_view_page_up", "Scroll View Page Up"),
            ("scroll_view_page_down", "Scroll View Page Down"),
            ("rename_active_tab", "Rename Tab"),
            ("focus_url_input", "Focus URL Input"),
            ("focus_filter_input", "Focus Filter Posts Input"),
            ("open_settings", "Open Settings"),
            ("open_archive", "Open Local Archive"),
            ("archive_cycle_board", "Archive: Select / Cycle Board"),
            ("archive_rescan", "Archive: Rescan Local Archive"),
            ("archive_toggle_full_media", "Archive: Toggle Full Media Filter"),
        ];

        for (action, label) in action_items {
            let current_keys = self.settings_keybind_inputs
                .get(action)
                .cloned()
                .unwrap_or_else(|| {
                    self.settings.keybinds.get(action).map(|v| v.join(", ")).unwrap_or_default()
                });
            let action_cloned = action.to_string();
            let key_input = text_input("Keys...", current_keys)
                .on_input(move |val| Message::UpdateActionKeybinds {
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
        let selected_cat = FilterCategoryDisplay::from_key(&self.settings_active_filter_category);

        let cat_picker = pick_list(
            Some(selected_cat),
            &FilterCategoryDisplay::ALL[..],
            |choice| choice.to_string(),
        ).on_select(|choice| Message::FilterCategorySelected(choice.as_key().to_string()))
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

        let editor_content = self
            .settings_filter_inputs
            .get(&self.settings_active_filter_category)
            .unwrap_or(&self.default_editor_content);

        let editor = text_editor(editor_content)
            .on_action(Message::FilterAction)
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

        // Settings Tabs Bar
        let tab_button = move |tab: SettingsTab, label: &'static str| -> Element<'a, Message> {
            let is_active = self.settings_active_tab == tab;
            button(text(label).size(12))
                .padding([6, 12])
                .style(move |_theme, _status| iced::widget::button::Style {
                    background: if is_active { Some(p.accent.into()) } else { Some(p.bg_card.into()) },
                    text_color: p.text_primary,
                    border: iced::Border {
                        color: if is_active { p.accent } else { p.border_color },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(Message::SettingsTabSelected(tab))
                .boxed()
        };

        let tabs_bar = row![
            tab_button(SettingsTab::General, "⚙ General"),
            tab_button(SettingsTab::Storage, "💾 Storage"),
            tab_button(SettingsTab::Theme, "🎨 Theme & Colors"),
            tab_button(SettingsTab::Keybinds, "⌨ Keybinds"),
            tab_button(SettingsTab::Filters, "🔍 Post Filters"),
        ]
        .spacing(6);

        let active_tab_content: Element<'_, Message> = match self.settings_active_tab {
            SettingsTab::General => prefs_col.boxed(),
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
                })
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
            .on_press(Message::CloseSettings);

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
