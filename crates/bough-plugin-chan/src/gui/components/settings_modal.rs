use iced::Widget;
use iced::widget::{
    button, column, container, pick_list, row, scrollable, text, text_editor, text_input, Space,
};
use iced::{Alignment, Element, Length};

use crate::gui::theme::{AppPalette, CustomColorsExt};
use crate::model::command::{default_keybinds, AppCommand};
use crate::model::tab::{ChanTabTreeExt, TabTree};
pub use crate::model::filter::{
    count_active_filter_rules, FilterCategoryOption, FilterCategorySpec, FilterField,
};
pub use crate::model::settings::{
    AppSettings, CustomColors, PostCardWidthMode, ScreenshotFilenameConfig, ScreenshotStorageMode,
    SettingsTab, DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE, DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
    DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS, DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
    DEFAULT_SCREENSHOT_THREAD_TEMPLATE,
};

pub type SettingsModalState =
    crate::model::settings::SettingsModalState<iced::widget::text_editor::Content>;
pub type FilterCategoryDisplay = FilterField;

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
    ScreenshotThreadTemplateChanged(String),
    ScreenshotContainerTemplateChanged(String),
    ScreenshotTargetSingleChanged(String),
    ScreenshotTargetSelectedChanged(String),
    ScreenshotTargetFullChanged(String),
    SaveScreenshotFilenameConfig,
    ResetScreenshotFilenameConfig,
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
    PostCardWidthModeSelected(PostCardWidthMode),
    PostCardMaxWidthInputChanged(String),
    IncreasePostCardMaxWidth,
    DecreasePostCardMaxWidth,
    ZeroPostCardMaxWidth,
    ResetPostCardMaxWidth,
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
    OpenEmailVerificationSignIn,
    ClearCookies,
    UserAgentChanged(String),
    DefaultNameChanged(String),
    DeletionPasswordChanged(String),
    SavePostingDefaults,
}

pub struct SettingsModal;

impl SettingsModal {
    pub fn count_active_filter_rules(text: &str) -> usize {
        count_active_filter_rules(text)
    }

    pub fn view_plugin_section<'a>(
        section_id: &str,
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        detail_width: f32,
        viewport_height: f32,
        palette: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *palette;
        match section_id {
            "auth" => Self::view_auth_tab(state, settings, detail_width, &p),
            "storage" => Self::view_plugin_archives_section(state, settings, detail_width, &p),
            "screenshots" => Self::view_screenshots_card(state, settings, detail_width, &p),
            "filters" => {
                Self::view_filters_tab(state, settings, detail_width, viewport_height, &p)
            }
            _ => Self::view_plugin_general_section(state, settings, detail_width, &p),
        }
    }

    pub fn view<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        palette: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        Self::view_for_viewport(state, settings, palette, 860.0, 640.0, false)
    }

    pub fn view_for_viewport<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        palette: &AppPalette,
        viewport_width: f32,
        viewport_height: f32,
        is_dedicated_window: bool,
    ) -> Element<'a, SettingsMessage> {
        let p = *palette;

        let effective_w = if is_dedicated_window {
            viewport_width.max(460.0)
        } else {
            (viewport_width - 32.0).clamp(460.0, 960.0)
        };
        let effective_h = if is_dedicated_window {
            viewport_height.max(360.0)
        } else {
            (viewport_height - 32.0).clamp(360.0, 760.0)
        };

        let use_compact_top_nav = effective_w < 680.0;
        let nav_rail_width = 155.0;
        let detail_width = if use_compact_top_nav {
            (effective_w - 36.0).max(320.0)
        } else {
            (effective_w - nav_rail_width - 50.0).max(320.0)
        };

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

        // Active Tab Detail Content
        let tab_body: Element<'a, SettingsMessage> = match state.active_tab {
            SettingsTab::General => Self::view_general_tab(state, settings, detail_width, &p),
            SettingsTab::Auth => Self::view_auth_tab(state, settings, detail_width, &p),
            SettingsTab::Storage => Self::view_storage_tab(state, settings, &p),
            SettingsTab::Theme => Self::view_theme_tab(settings, detail_width, &p),
            SettingsTab::Keybinds => Self::view_keybinds_tab(state, settings, detail_width, &p),
            SettingsTab::Filters => {
                Self::view_filters_tab(state, settings, detail_width, effective_h, &p)
            }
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

        let divider_h = || {
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                move |_theme| iced::widget::container::Style {
                    background: Some(p.border_color.into()),
                    ..Default::default()
                },
            )
        };

        let active_tab = state.active_tab;
        let body_area: Element<'a, SettingsMessage> = if use_compact_top_nav {
            let mut top_nav_row = row![].spacing(6).align_y(Alignment::Center);
            for tab in SettingsTab::ALL {
                let is_active = active_tab == tab;
                let nav_btn = Self::nav_tab_button(tab, is_active, false, &p);
                top_nav_row = top_nav_row.push(nav_btn);
            }
            column![
                top_nav_row.wrap(),
                divider_h(),
                detail_pane,
            ]
            .spacing(10)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
        } else {
            let mut nav_col = column![].spacing(4).width(Length::Fixed(nav_rail_width));
            for tab in SettingsTab::ALL {
                let is_active = active_tab == tab;
                let nav_btn = Self::nav_tab_button(tab, is_active, true, &p);
                nav_col = nav_col.push(nav_btn);
            }
            row![
                nav_col,
                container(Space::new().width(Length::Fixed(1.0)).height(Length::Fill)).style(
                    move |_theme| iced::widget::container::Style {
                        background: Some(p.border_color.into()),
                        ..Default::default()
                    }
                ),
                detail_pane,
            ]
            .spacing(14)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
        };

        // Persistent Footer Bar with Scoped Status Message + Done Button
        let status_element: Element<'a, SettingsMessage> =
            if let Some(msg) = state.status_for_tab(state.active_tab) {
                container(Self::view_status_badge(msg, &p))
                    .width(Length::Fill)
                    .boxed()
            } else {
                Space::new().width(Length::Fill).boxed()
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

        let footer = row![status_element, close_btn]
            .align_y(Alignment::Center)
            .spacing(10);

        let modal_content = column![
            title_row,
            divider_h(),
            body_area,
            divider_h(),
            footer,
        ]
        .spacing(10)
        .width(Length::Fill)
        .height(Length::Fill);

        if is_dedicated_window {
            container(modal_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(16)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_surface.into()),
                    ..Default::default()
                })
                .boxed()
        } else {
            let modal_card = container(modal_content)
                .width(Length::Fixed(effective_w))
                .height(Length::Fixed(effective_h))
                .padding(16)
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

    fn nav_tab_button<'a>(
        tab: SettingsTab,
        is_active: bool,
        full_width: bool,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        let label_color = if is_active {
            p.text_primary
        } else {
            p.text_secondary
        };
        let content: Element<'a, SettingsMessage> = if full_width {
            row![
                text(tab.label()).size(12).color(label_color),
                Space::new().width(Length::Fill),
            ]
            .align_y(Alignment::Center)
            .boxed()
        } else {
            text(tab.label()).size(12).color(label_color).boxed()
        };

        let mut btn = button(content)
            .padding(if full_width { [8, 12] } else { [6, 10] })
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

        if full_width {
            btn = btn.width(Length::Fill);
        }
        btn.boxed()
    }

    fn view_browsing_appearance_card<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

        let font_controls = row![
            text(format!("{:.1}x", settings.post_font_scale))
                .size(12)
                .color(p.text_primary),
            Self::stepper_button("－", SettingsMessage::DecreaseFontSize, &p),
            Self::stepper_button("＋", SettingsMessage::IncreaseFontSize, &p),
            Self::reset_chip_button("Reset", SettingsMessage::ResetFontSize, &p),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .wrap();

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
        .align_y(Alignment::Center)
        .wrap();

        let width_mode = settings.post_card_width_mode;
        let width_mode_tight = Self::segmented_choice_button(
            width_mode == PostCardWidthMode::Tight,
            "Tight (Hug Content)",
            SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
            &p,
        );
        let width_mode_fixed = Self::segmented_choice_button(
            width_mode == PostCardWidthMode::Fixed,
            "Fixed Width",
            SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Fixed),
            &p,
        );
        let width_mode_expand = Self::segmented_choice_button(
            width_mode == PostCardWidthMode::Expand,
            "Expand (Full Width)",
            SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Expand),
            &p,
        );
        let width_mode_controls = row![width_mode_tight, width_mode_fixed, width_mode_expand]
            .spacing(6)
            .align_y(Alignment::Center)
            .wrap();

        let effective_card_w = settings.effective_post_card_max_width();
        let card_w_status = match (width_mode, effective_card_w > 0.0) {
            (PostCardWidthMode::Expand, _) => "Full Stream Width".to_string(),
            (PostCardWidthMode::Tight, true) => format!("Max {:.0}px", effective_card_w),
            (PostCardWidthMode::Tight, false) => "0px (Unlimited)".to_string(),
            (PostCardWidthMode::Fixed, true) => format!("Fixed {:.0}px", effective_card_w),
            (PostCardWidthMode::Fixed, false) => "0px (Expand)".to_string(),
        };

        let card_w_input = text_input("0", &state.post_card_max_width_input)
            .on_input(SettingsMessage::PostCardMaxWidthInputChanged)
            .padding([3, 6])
            .size(11)
            .width(Length::Fixed(68.0))
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let card_width_controls = row![
            text(card_w_status).size(11).color(p.text_muted),
            card_w_input,
            Self::stepper_button("－40px", SettingsMessage::DecreasePostCardMaxWidth, &p),
            Self::stepper_button("＋40px", SettingsMessage::IncreasePostCardMaxWidth, &p),
            Self::reset_chip_button("0 (No Cap)", SettingsMessage::ZeroPostCardMaxWidth, &p),
            Self::reset_chip_button("Reset", SettingsMessage::ResetPostCardMaxWidth, &p),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .wrap();

        Self::section_card(
            "BROWSING & APPEARANCE",
            Some("Typography scale, post card horizontal width layout, and OP post preview height."),
            column![
                Self::setting_row(
                    "Post Font Scale",
                    Some("Scales post comments, headers, and inline nested replies (0.6x – 2.5x)."),
                    font_controls.boxed(),
                    detail_width,
                    &p,
                ),
                Self::setting_row(
                    "Post Card Width Mode",
                    Some("Tight shrinks post cards horizontally to fit content up to max width; Fixed forces exact width; Expand stretches to full stream width."),
                    width_mode_controls.boxed(),
                    detail_width,
                    &p,
                ),
                Self::setting_row(
                    "Post Card Max / Fixed Width",
                    Some("Width in px for Tight max width or Fixed width (0 = unlimited / expand, or >= 240px with no upper limit)."),
                    card_width_controls.boxed(),
                    detail_width,
                    &p,
                ),
                Self::setting_row(
                    "OP Post Max Height",
                    Some("Caps long OP comments in Index & Archive views (0 = unlimited)."),
                    op_height_controls.boxed(),
                    detail_width,
                    &p,
                ),
            ]
            .spacing(10)
            .boxed(),
            &p,
        )
    }

    fn view_live_updates_card<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        detail_width: f32,
        include_auto_archive: bool,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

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
        .align_y(Alignment::Center)
        .wrap();

        let mut rows_col = column![].spacing(10);
        if include_auto_archive {
            let archive_toggle = Self::toggle_button(
                settings.auto_archive,
                "Enabled",
                "Disabled",
                SettingsMessage::ToggleAutoArchive,
                &p,
            );
            rows_col = rows_col.push(Self::setting_row(
                "Auto-Archive Viewed Threads",
                Some("Automatically save viewed thread JSON, thumbnails, and archive.db metadata."),
                archive_toggle,
                detail_width,
                &p,
            ));
        }
        rows_col = rows_col
            .push(Self::setting_row(
                "Auto-Update Open Threads",
                Some("Poll open thread tabs in the background for new replies."),
                update_toggle,
                detail_width,
                &p,
            ))
            .push(Self::setting_row(
                "Auto-Update Interval",
                Some("Polling interval in seconds for active thread auto-refresh (10s – 3600s)."),
                interval_controls.boxed(),
                detail_width,
                &p,
            ));

        Self::section_card(
            if include_auto_archive {
                "THREAD UPDATES & ARCHIVING"
            } else {
                "THREAD AUTO-UPDATES"
            },
            Some(if include_auto_archive {
                "Offline-first thread persistence and background polling interval."
            } else {
                "Background polling behavior and refresh interval for open thread tabs."
            }),
            rows_col.boxed(),
            &p,
        )
    }

    fn view_plugin_general_section<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        column![
            Self::view_browsing_appearance_card(state, settings, detail_width, p),
            Self::view_live_updates_card(state, settings, detail_width, false, p),
        ]
        .spacing(12)
        .boxed()
    }

    fn view_plugin_archives_section<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        let archive_toggle = Self::toggle_button(
            settings.auto_archive,
            "Enabled",
            "Disabled",
            SettingsMessage::ToggleAutoArchive,
            &p,
        );
        let auto_archive_card = Self::section_card(
            "AUTOMATIC THREAD ARCHIVING",
            Some("Offline-first persistence when browsing boards and threads."),
            Self::setting_row(
                "Auto-Archive Viewed Threads",
                Some("Automatically save viewed thread JSON, thumbnails, and archive.db metadata."),
                archive_toggle,
                detail_width,
                &p,
            ),
            &p,
        );

        let active_archive_str = settings.storage_directory.to_string_lossy();
        let archive_dirty = state.storage_input.trim() != active_archive_str.as_ref();
        let archive_dir_card = Self::section_card(
            "LOCAL ARCHIVES & DATABASE (archive.db)",
            Some("Root directory for archived thread JSON, downloaded media files, and SQLite index."),
            Self::path_editor_block(
                "Enter archive directory path...",
                &state.storage_input,
                SettingsMessage::StorageInputChanged,
                SettingsMessage::SaveStorageDirectory,
                archive_dirty,
                format!(
                    "Active: {}  •  SQLite DB: archive.db",
                    settings.storage_directory.display()
                ),
                Some(SettingsMessage::OpenStorageDirectoryInFileManager),
                SettingsMessage::ResetStorageDirectoryToDefault,
                &p,
            ),
            &p,
        );

        column![auto_archive_card, archive_dir_card]
            .spacing(12)
            .boxed()
    }

    fn view_screenshots_card<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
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
                    .wrap()
                    .boxed(),
                detail_width,
                &p,
            ),
            Self::setting_row(
                "Storage Location Mode",
                Some("Hard Path uses one dedicated folder; Relative saves inside each thread's archive folder."),
                row![mode_hard_btn, mode_rel_btn]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .wrap()
                    .boxed(),
                detail_width,
                &p,
            ),
        ]
        .spacing(10);

        if is_shot_hard_path {
            let is_dirty = state.screenshots_input.trim()
                != settings.screenshots_directory.to_string_lossy().as_ref();

            screenshots_rows = screenshots_rows.push(Self::path_editor_block(
                "Enter screenshots directory path...",
                &state.screenshots_input,
                SettingsMessage::ScreenshotsInputChanged,
                SettingsMessage::SaveScreenshotsDirectory,
                is_dirty,
                format!("Active: {}", settings.screenshots_directory.display()),
                Some(SettingsMessage::OpenScreenshotsDirectoryInFileManager),
                SettingsMessage::ResetScreenshotsDirectoryToDefault,
                &p,
            ));
        } else {
            screenshots_rows = screenshots_rows.push(
                container(
                    text(format!(
                        "Active (Relative): {}/{{board}}/{{YYYY-MM}}/{{thread_no}}/screenshots/ (or {}/screenshots/ for mixed containers)",
                        settings.storage_directory.display(),
                        settings.storage_directory.display()
                    ))
                    .size(11)
                    .color(p.text_muted),
                )
                .width(Length::Fill)
                .boxed(),
            );
        }

        let staged_fn_cfg = state.staged_screenshot_filename_config();
        let fn_dirty = state.is_screenshot_filename_config_dirty(settings);
        let sample_single_thread = ("g".to_string(), 110203754);
        let preview_post = staged_fn_cfg.format_filename(
            Some(&sample_single_thread),
            "/g/ - Tech",
            crate::model::session::ScreenshotScope::SelectedOrFocused,
            &[110203754],
            crate::gui::components::thread_view::ThreadViewMode::All,
        );
        let preview_container = staged_fn_cfg.format_filename(
            None,
            "Tech Group",
            crate::model::session::ScreenshotScope::EntireThread,
            &[110203754, 110203800],
            crate::gui::components::thread_view::ThreadViewMode::All,
        );

        let thread_tmpl_input = text_input(
            DEFAULT_SCREENSHOT_THREAD_TEMPLATE,
            &state.screenshot_thread_template_input,
        )
        .on_input(SettingsMessage::ScreenshotThreadTemplateChanged)
        .on_submit(SettingsMessage::SaveScreenshotFilenameConfig)
        .padding([5, 8])
        .size(11)
        .width(Length::Fill)
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status))
        .boxed();

        let container_tmpl_input = text_input(
            DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE,
            &state.screenshot_container_template_input,
        )
        .on_input(SettingsMessage::ScreenshotContainerTemplateChanged)
        .on_submit(SettingsMessage::SaveScreenshotFilenameConfig)
        .padding([5, 8])
        .size(11)
        .width(Length::Fill)
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status))
        .boxed();

        let target_single_input = text_input(
            DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
            &state.screenshot_target_single_input,
        )
        .on_input(SettingsMessage::ScreenshotTargetSingleChanged)
        .on_submit(SettingsMessage::SaveScreenshotFilenameConfig)
        .padding([5, 8])
        .size(11)
        .width(Length::Fill)
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status))
        .boxed();

        let target_selected_input = text_input(
            DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS,
            &state.screenshot_target_selected_input,
        )
        .on_input(SettingsMessage::ScreenshotTargetSelectedChanged)
        .on_submit(SettingsMessage::SaveScreenshotFilenameConfig)
        .padding([5, 8])
        .size(11)
        .width(Length::Fill)
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status))
        .boxed();

        let target_full_input = text_input(
            DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
            &state.screenshot_target_full_input,
        )
        .on_input(SettingsMessage::ScreenshotTargetFullChanged)
        .on_submit(SettingsMessage::SaveScreenshotFilenameConfig)
        .padding([5, 8])
        .size(11)
        .width(Length::Fill)
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status))
        .boxed();

        let save_tmpl_btn = Self::save_path_button(
            "Save Templates",
            fn_dirty,
            SettingsMessage::SaveScreenshotFilenameConfig,
            &p,
        );
        let reset_tmpl_btn = Self::reset_chip_button(
            "Reset Templates",
            SettingsMessage::ResetScreenshotFilenameConfig,
            &p,
        );

        let filename_templates_block = column![
            Self::setting_row(
                "Thread Filename Template",
                Some("Base pattern for single-thread captures ({%Y%m%d%H%M%S}, {board}, {thread}, {target}, {title})."),
                thread_tmpl_input,
                detail_width,
                &p,
            ),
            Self::setting_row(
                "Container Filename Template",
                Some("Base pattern for multi-thread container captures ({%Y%m%d%H%M%S}, {title}, {target})."),
                container_tmpl_input,
                detail_width,
                &p,
            ),
            Self::setting_row(
                "Single Post {target}",
                Some("Expansion of {target} when capturing a single focused post ({post})."),
                target_single_input,
                detail_width,
                &p,
            ),
            Self::setting_row(
                "Selected Posts {target}",
                Some("Expansion of {target} when capturing multiple selected posts ({first}, {last}, {count})."),
                target_selected_input,
                detail_width,
                &p,
            ),
            Self::setting_row(
                "Full Stream {target}",
                Some("Expansion of {target} when capturing an entire thread or container ({mode})."),
                target_full_input,
                detail_width,
                &p,
            ),
            row![
                text(format!(
                    "Preview: {}  •  {}",
                    preview_post, preview_container
                ))
                .size(10)
                .color(p.text_muted),
                Space::new().width(Length::Fill),
                save_tmpl_btn,
                reset_tmpl_btn,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
        ]
        .spacing(8)
        .boxed();

        screenshots_rows = screenshots_rows.push(filename_templates_block);

        Self::section_card(
            "SCREENSHOTS",
            Some("Offscreen PNG rendering destinations, directory routing, and filename templates."),
            screenshots_rows.boxed(),
            &p,
        )
    }

    fn view_general_tab<'a>(
        state: &'a SettingsModalState,
        settings: &'a AppSettings,
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        column![
            Self::view_browsing_appearance_card(state, settings, detail_width, p),
            Self::view_live_updates_card(state, settings, detail_width, true, p),
            Self::view_screenshots_card(state, settings, detail_width, p),
        ]
        .spacing(12)
        .boxed()
    }

    fn view_auth_tab<'a>(
        state: &'a SettingsModalState,
        _settings: &'a AppSettings,
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

        // 1. Card: Posting Defaults & Identity (Auto-Saved on edit)
        let def_name_input = text_input("Anonymous", &state.default_name_input)
            .on_input(SettingsMessage::DefaultNameChanged)
            .on_submit(SettingsMessage::SavePostingDefaults)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let del_pwd_input = text_input("Deletion password", &state.deletion_password_input)
            .on_input(SettingsMessage::DeletionPasswordChanged)
            .on_submit(SettingsMessage::SavePostingDefaults)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let ua_input = text_input("Browser User-Agent...", &state.user_agent_input)
            .on_input(SettingsMessage::UserAgentChanged)
            .on_submit(SettingsMessage::SavePostingDefaults)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let name_col = column![
            text("Default Name").size(11).color(p.text_secondary),
            def_name_input,
        ]
        .spacing(4);

        let pwd_col = column![
            text("Deletion Password").size(11).color(p.text_secondary),
            del_pwd_input,
        ]
        .spacing(4);

        let name_pwd_group: Element<'a, SettingsMessage> = if detail_width < 460.0 {
            column![name_col.width(Length::Fill), pwd_col.width(Length::Fill)]
                .spacing(8)
                .boxed()
        } else {
            row![
                name_col.width(Length::FillPortion(1)),
                pwd_col.width(Length::FillPortion(1)),
            ]
            .spacing(10)
            .boxed()
        };

        let posting_card = Self::section_card(
            "POSTING DEFAULTS & USER-AGENT",
            Some("Saved automatically as you type. User-Agent must match your browser when importing cf_clearance."),
            column![
                name_pwd_group,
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
            .align_y(Alignment::Center)
            .wrap();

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

        let import_input_btn = Self::primary_button(
            "📥 Import Cookies",
            SettingsMessage::ImportRawCookies,
            &p,
        );

        let open_signin_btn = Self::action_button(
            "🌐 Open sys.4chan.org/signin",
            SettingsMessage::OpenEmailVerificationSignIn,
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
            Some("To bypass IP range blocks, verify your email at sys.4chan.org/signin, paste your '4chan_pass' cookie or Request Headers JSON below, and click Import Cookies."),
            column![
                status_pills_row,
                text(cookie_list_str).size(11).color(p.text_muted),
                row![raw_cookie_input, import_input_btn]
                    .spacing(8)
                    .align_y(Alignment::Center),
                row![open_signin_btn, clear_cookies_btn]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .wrap(),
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

        let pass_controls: Element<'a, SettingsMessage> = if detail_width < 480.0 {
            column![
                row![pass_token_input, pass_pin_input]
                    .spacing(8)
                    .align_y(Alignment::Center),
                login_pass_btn,
            ]
            .spacing(8)
            .boxed()
        } else {
            row![pass_token_input, pass_pin_input, login_pass_btn]
                .spacing(8)
                .align_y(Alignment::Center)
                .boxed()
        };

        let pass_card = Self::section_card(
            "4CHAN PASS LOGIN",
            Some("Authenticate directly with your 4chan Pass Token and PIN to bypass CAPTCHAs."),
            pass_controls,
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

        let archive_card = Self::section_card(
            "LOCAL ARCHIVES & DATABASE (archive.db)",
            Some("Root directory for archived thread JSON, media files, and SQLite index. (Env override: RSCHAN_ARCHIVE_PATH)"),
            Self::path_editor_block(
                "Enter archive directory path...",
                &state.storage_input,
                SettingsMessage::StorageInputChanged,
                SettingsMessage::SaveStorageDirectory,
                archive_dirty,
                format!(
                    "Active: {}  •  SQLite DB: archive.db",
                    settings.storage_directory.display()
                ),
                Some(SettingsMessage::OpenStorageDirectoryInFileManager),
                SettingsMessage::ResetStorageDirectoryToDefault,
                &p,
            ),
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

        let config_card = Self::section_card(
            "CONFIGURATION FILE (settings.json)",
            Some("Location of settings.json storing preferences, theme colors, keybinds, and filters. (Env override: RSCHAN_CONFIG_PATH)"),
            Self::path_editor_block(
                "Enter settings.json path...",
                &state.config_input,
                SettingsMessage::ConfigInputChanged,
                SettingsMessage::SaveConfigPath,
                config_dirty,
                format!("Active: {}", active_config_path),
                None,
                SettingsMessage::ResetConfigPathToDefault,
                &p,
            ),
            &p,
        );

        // 3. Tab Session State File Path Card
        let active_session_path = settings
            .session_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| TabTree::session_file_path().to_string_lossy().to_string());
        let session_dirty = state.session_input.trim() != active_session_path;

        let session_card = Self::section_card(
            "TAB SESSION STATE (tab_tree_session.json)",
            Some("Location of tab_tree_session.json persisting open tabs, hierarchy, and unread counters. (Env override: RSCHAN_SESSION_PATH)"),
            Self::path_editor_block(
                "Enter tab_tree_session.json path...",
                &state.session_input,
                SettingsMessage::SessionInputChanged,
                SettingsMessage::SaveSessionPath,
                session_dirty,
                format!("Active: {}", active_session_path),
                None,
                SettingsMessage::ResetSessionPathToDefault,
                &p,
            ),
            &p,
        );

        column![archive_card, config_card, session_card]
            .spacing(12)
            .boxed()
    }

    #[allow(clippy::too_many_arguments)]
    fn path_editor_block<'a>(
        placeholder: &'static str,
        input_value: &'a str,
        on_input: fn(String) -> SettingsMessage,
        save_msg: SettingsMessage,
        is_dirty: bool,
        active_summary: String,
        open_folder_msg: Option<SettingsMessage>,
        reset_msg: SettingsMessage,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        let path_input = text_input(placeholder, input_value)
            .on_input(on_input)
            .on_submit(save_msg.clone())
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status));

        let input_row = row![
            path_input,
            Self::save_path_button("💾 Save Path", is_dirty, save_msg, &p),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let active_row = container(text(active_summary).size(11).color(p.text_muted))
            .width(Length::Fill);

        let mut actions_row = row![].spacing(8).align_y(Alignment::Center);
        if let Some(open_msg) = open_folder_msg {
            actions_row = actions_row.push(Self::action_button("📂 Open Folder", open_msg, &p));
        }
        actions_row = actions_row.push(Self::reset_chip_button("↺ Default", reset_msg, &p));

        column![input_row, active_row, actions_row.wrap()]
            .spacing(6)
            .boxed()
    }

    fn view_theme_tab<'a>(
        settings: &'a AppSettings,
        detail_width: f32,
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
        .align_y(Alignment::Center)
        .wrap();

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
            .align_y(Alignment::Center)
            .wrap();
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

            let cols_per_row = if detail_width < 520.0 { 1 } else { 2 };

            for (group_title, tokens) in groups {
                let mut grid_col = column![].spacing(6);
                for pair in tokens.chunks(cols_per_row) {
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
                            text(*label)
                                .size(11)
                                .color(p.text_secondary)
                                .width(Length::Fill),
                            input,
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center)
                        .width(Length::FillPortion(1));

                        pair_row = pair_row.push(cell.boxed());
                    }
                    if cols_per_row == 2 && pair.len() == 1 {
                        pair_row =
                            pair_row.push(Space::new().width(Length::FillPortion(1)).boxed());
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
        detail_width: f32,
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

        let header_controls: Element<'a, SettingsMessage> = if detail_width < 480.0 {
            column![search_input, reset_all_btn].spacing(6).boxed()
        } else {
            row![search_input, reset_all_btn]
                .spacing(8)
                .align_y(Alignment::Center)
                .boxed()
        };

        let header_card = Self::section_card(
            "FILTER & MANAGE KEYBINDINGS",
            Some("Separate multiple chords with commas (e.g. 'j, Down'). Conflicting chords are automatically reassigned."),
            header_controls,
            &p,
        );

        let mut sections_col = column![header_card].spacing(12);
        let mut total_matches = 0usize;
        let key_input_w = if detail_width < 460.0 { 135.0 } else { 175.0 };

        for section in AppCommand::KEYBIND_SECTIONS {
            let section_title = section.title;
            let mut section_rows = column![].spacing(6);
            let mut section_count = 0usize;

            for &cmd in section.commands {
                let action = cmd.action_name();
                let label = cmd.label();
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
                    .width(Length::Fixed(key_input_w))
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
                    text(label)
                        .size(11)
                        .color(if is_modified {
                            p.accent
                        } else {
                            p.text_primary
                        })
                        .width(Length::Fill),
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
        detail_width: f32,
        effective_height: f32,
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

        let filter_header: Element<'a, SettingsMessage> = if detail_width < 560.0 {
            column![
                row![
                    text("Filter Field:").size(12).color(p.text_secondary),
                    cat_picker,
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                row![clear_cat_btn, total_badge]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .wrap(),
            ]
            .spacing(6)
            .boxed()
        } else {
            row![
                text("Filter Field:").size(12).color(p.text_secondary),
                cat_picker,
                clear_cat_btn,
                total_badge,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .boxed()
        };

        let editor_content = state
            .filter_inputs
            .get(&state.active_filter_category)
            .unwrap_or(&state.default_editor_content);

        let editor_height = (effective_height - 290.0).clamp(180.0, 560.0);
        let editor = text_editor(editor_content)
            .on_action(SettingsMessage::FilterAction)
            .height(Length::Fixed(editor_height))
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
                filter_header,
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
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        let mut label_col = column![text(label).size(12).color(p.text_primary)].spacing(2);
        if let Some(desc) = description {
            label_col = label_col.push(text(desc).size(10).color(p.text_muted).boxed());
        }

        if detail_width < 520.0 {
            column![label_col.width(Length::Fill), control]
                .spacing(6)
                .width(Length::Fill)
                .boxed()
        } else {
            row![label_col.width(Length::Fill), control]
                .spacing(12)
                .align_y(Alignment::Center)
                .boxed()
        }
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
        let is_ok = msg.trim_start().starts_with('✓');
        let badge_color = if is_ok { p.accent_green } else { p.danger };
        container(text(msg).size(11).color(badge_color))
            .padding([4, 8])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color: badge_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::renderer::Headless;
    use iced::advanced::{layout, Widget as AdvancedWidget};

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

    #[tokio::test]
    async fn test_settings_modal_responsive_layout_across_viewports_and_tabs() {
        let mut settings = AppSettings {
            theme: "custom".to_string(),
            storage_directory: std::path::PathBuf::from(
                "/home/testuser/.local/share/rschan/very/deep/nested/archives/directory/path",
            ),
            screenshots_directory: std::path::PathBuf::from(
                "/home/testuser/.local/share/rschan/very/deep/nested/screenshots/directory/path",
            ),
            ..Default::default()
        };
        let palette = settings.resolve_palette();
        settings.custom_colors = Some(CustomColors::from_palette(&palette));

        let mut state = SettingsModalState::new(&settings);
        state.is_open = true;

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("headless tiny-skia renderer should initialize");

        for &(vp_w, vp_h, is_dedicated) in &[
            (540.0_f32, 420.0_f32, true),
            (640.0_f32, 480.0_f32, false),
            (860.0_f32, 640.0_f32, true),
            (1280.0_f32, 900.0_f32, false),
        ] {
            for tab in SettingsTab::ALL {
                state.select_tab(tab);
                state.set_status(
                    tab,
                    "✓ Long status message verifying footer wrapping alongside the Done button",
                );
                let mut root = SettingsModal::view_for_viewport(
                    &state,
                    &settings,
                    &palette,
                    vp_w,
                    vp_h,
                    is_dedicated,
                );
                let mut tree = iced::advanced::widget::Tree::empty();
                tree.diff(&mut root);
                let limits =
                    layout::Limits::new(iced::Size::ZERO, iced::Size::new(vp_w, vp_h));
                root.layout(&mut tree, &renderer, &limits);
                assert!(
                    tree.size.width <= vp_w + 0.5 && tree.size.height <= vp_h + 0.5,
                    "SettingsModal tab {:?} at {}x{} (dedicated={}) overflowed viewport: {:?}",
                    tab,
                    vp_w,
                    vp_h,
                    is_dedicated,
                    tree.size
                );
            }
        }
    }
}
