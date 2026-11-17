use iced::Widget;
use iced::widget::text::Wrapping;
use iced::widget::{
    Space, button, column, container, pick_list, row, text, text_editor, text_input,
};
use iced::{Alignment, Element, Length};

use bough_iced::{
    SETTINGS_ROW_STACK_BREAKPOINT, SettingsPathRowSpec, settings_card, settings_danger_button,
    settings_path_row, settings_reset_chip, settings_row, settings_segmented_buttons,
    settings_stepper, settings_toggle_row, toolbar_button, toolbar_disabled_button_style,
    toolbar_pill, toolbar_toggle_button,
};

use bough_iced::theme::{AppPalette, text_editor_style, text_input_style};
pub use crate::model::filter::{
    FilterCategoryOption, FilterCategorySpec, FilterField, count_active_filter_rules,
};
pub use crate::model::settings::{
    AppSettings, CustomColors, DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE,
    DEFAULT_SCREENSHOT_TARGET_FULL_STREAM, DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS,
    DEFAULT_SCREENSHOT_TARGET_SINGLE_POST, DEFAULT_SCREENSHOT_THREAD_TEMPLATE, PostCardWidthMode,
    ScreenshotFilenameConfig, ScreenshotStorageMode,
};

pub type ChanSettingsState =
    crate::model::settings::ChanSettingsState<iced::widget::text_editor::Content>;
pub type FilterCategoryDisplay = FilterField;

#[derive(Debug, Clone)]
pub enum SettingsMessage {
    StorageInputChanged(String),
    SaveStorageDirectory,
    BrowseStorageDirectory,
    StorageDirectoryPicked(Option<std::path::PathBuf>),
    ResetStorageDirectoryToDefault,
    OpenStorageDirectoryInFileManager,
    ToggleAutoArchive,
    ToggleAutoUpdate,
    ToggleScreenshotSaveToArchive,
    ToggleScreenshotCopyToClipboard,
    ScreenshotStorageModeSelected(ScreenshotStorageMode),
    ScreenshotsInputChanged(String),
    SaveScreenshotsDirectory,
    BrowseScreenshotsDirectory,
    ScreenshotsDirectoryPicked(Option<std::path::PathBuf>),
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
    FilterCategorySelected(String),
    FilterAction(text_editor::Action),
    UpdatePostFilter {
        category: String,
        filter_text: String,
    },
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
    SiteNameChanged(String),
    SiteApiBaseChanged(String),
    SiteImageBaseChanged(String),
    SiteStaticBaseChanged(String),
    SiteSysBaseChanged(String),
    SaveSiteConfig,
    ResetSiteConfig,
}

pub struct ChanSettingsView;

impl ChanSettingsView {
    pub fn count_active_filter_rules(text: &str) -> usize {
        count_active_filter_rules(text)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn view_plugin_section<'a>(
        section_id: &str,
        state: &'a ChanSettingsState,
        settings: &'a AppSettings,
        default_storage_dir: &std::path::Path,
        default_screenshots_dir: &std::path::Path,
        detail_width: f32,
        viewport_height: f32,
        palette: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *palette;
        match section_id {
            "auth" => Self::view_auth_section(state, settings, detail_width, &p),
            "storage" => {
                Self::view_storage_section(state, settings, default_storage_dir, detail_width, &p)
            }
            "screenshots" => Self::view_screenshots_section(
                state,
                settings,
                default_screenshots_dir,
                detail_width,
                &p,
            ),
            "filters" => {
                Self::view_filters_section(state, settings, detail_width, viewport_height, &p)
            }
            _ => Self::view_general_section(state, settings, detail_width, &p),
        }
    }

    fn view_general_section<'a>(
        state: &'a ChanSettingsState,
        settings: &'a AppSettings,
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

        let can_dec_font =
            settings.post_font_scale > crate::model::settings::MIN_POST_FONT_SCALE + 0.01;
        let can_inc_font =
            settings.post_font_scale < crate::model::settings::MAX_POST_FONT_SCALE - 0.01;
        let font_modified =
            (settings.post_font_scale - crate::model::settings::DEFAULT_POST_FONT_SCALE).abs()
                > 0.01;
        let font_controls = settings_stepper(
            format!("{:.1}x", settings.post_font_scale),
            can_dec_font.then_some(SettingsMessage::DecreaseFontSize),
            can_inc_font.then_some(SettingsMessage::IncreaseFontSize),
            font_modified.then_some(SettingsMessage::ResetFontSize),
            &p,
        );

        let width_mode = settings.post_card_width_mode;
        let width_mode_controls = settings_segmented_buttons(
            vec![
                (
                    "Tight (Hug Content)".to_string(),
                    width_mode == PostCardWidthMode::Tight,
                    SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
                ),
                (
                    "Fixed Width".to_string(),
                    width_mode == PostCardWidthMode::Fixed,
                    SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Fixed),
                ),
                (
                    "Expand (Full Width)".to_string(),
                    width_mode == PostCardWidthMode::Expand,
                    SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Expand),
                ),
            ],
            &p,
        );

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
            .padding([4, 6])
            .size(11)
            .width(Length::Fixed(68.0))
            .style(move |_theme, status| text_input_style(&p, status));

        let card_width_controls = row![
            toolbar_pill(card_w_status, &p),
            card_w_input,
            toolbar_button("−40px", &p, SettingsMessage::DecreasePostCardMaxWidth),
            toolbar_button("+40px", &p, SettingsMessage::IncreasePostCardMaxWidth),
            settings_reset_chip("0 (No Cap)", &p, SettingsMessage::ZeroPostCardMaxWidth),
            settings_reset_chip("Reset", &p, SettingsMessage::ResetPostCardMaxWidth),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .wrap()
        .boxed();

        let effective_op_max_h = settings.effective_op_comment_max_height();
        let op_max_h_status = if effective_op_max_h > 0.0 {
            format!("{:.0}px", effective_op_max_h)
        } else {
            "Unlimited".to_string()
        };

        let op_max_h_input = text_input("180", &state.op_comment_max_height_input)
            .on_input(SettingsMessage::OpCommentMaxHeightInputChanged)
            .padding([4, 6])
            .size(11)
            .width(Length::Fixed(56.0))
            .style(move |_theme, status| text_input_style(&p, status));

        let op_height_controls = row![
            toolbar_pill(op_max_h_status, &p),
            op_max_h_input,
            toolbar_button("−20px", &p, SettingsMessage::DecreaseOpCommentMaxHeight),
            toolbar_button("+20px", &p, SettingsMessage::IncreaseOpCommentMaxHeight),
            settings_reset_chip("Reset", &p, SettingsMessage::ResetOpCommentMaxHeight),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .wrap()
        .boxed();

        let appearance_card = settings_card(
            "Browsing & Appearance",
            Some("Typography scale, post card horizontal width layout, and OP post preview height."),
            None,
            column![
                settings_row(
                    "Post Font Scale",
                    Some("Scales post comments, headers, and inline nested replies (0.6x – 2.5x)."),
                    font_controls,
                    detail_width,
                    &p,
                ),
                settings_row(
                    "Post Card Width Mode",
                    Some("Tight shrinks post cards horizontally to fit content up to max width; Fixed forces exact width; Expand stretches to full stream width."),
                    width_mode_controls,
                    detail_width,
                    &p,
                ),
                settings_row(
                    "Post Card Max / Fixed Width",
                    Some("Width in px for Tight max width or Fixed width (0 = unlimited / expand, or >= 240px with no upper limit)."),
                    card_width_controls,
                    detail_width,
                    &p,
                ),
                settings_row(
                    "OP Post Max Height",
                    Some("Caps long OP comments in Index & Archive views (0 = unlimited)."),
                    op_height_controls,
                    detail_width,
                    &p,
                ),
            ]
            .spacing(12)
            .boxed(),
            &p,
        );

        let interval_input = text_input("30", &state.auto_update_interval_input)
            .on_input(SettingsMessage::AutoUpdateIntervalInputChanged)
            .padding([4, 6])
            .size(11)
            .width(Length::Fixed(54.0))
            .style(move |_theme, status| text_input_style(&p, status));

        let interval_controls = row![
            toolbar_pill(
                format!("{}s", settings.effective_auto_update_interval_secs()),
                &p,
            ),
            interval_input,
            toolbar_button("−5s", &p, SettingsMessage::DecreaseAutoUpdateInterval),
            toolbar_button("+5s", &p, SettingsMessage::IncreaseAutoUpdateInterval),
            settings_reset_chip("Reset", &p, SettingsMessage::ResetAutoUpdateInterval),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .wrap()
        .boxed();

        let updates_card = settings_card(
            "Thread Auto-Updates",
            Some("Background polling behavior and refresh interval for open thread tabs."),
            None,
            column![
                settings_toggle_row(
                    "Auto-Update Open Threads",
                    Some("Poll open thread tabs in the background for new replies."),
                    settings.auto_update_threads,
                    |_| SettingsMessage::ToggleAutoUpdate,
                    detail_width,
                    &p,
                ),
                settings_row(
                    "Auto-Update Interval",
                    Some("Polling interval in seconds for active thread auto-refresh (10s – 3600s)."),
                    interval_controls,
                    detail_width,
                    &p,
                ),
            ]
            .spacing(12)
            .boxed(),
            &p,
        );

        let default_site = crate::model::api::ChanSite::four_chan();
        let site_dirty = state.is_site_config_dirty(settings);
        let site_modified = settings.site != default_site;
        let site_input_w = if detail_width >= SETTINGS_ROW_STACK_BREAKPOINT {
            Length::Fixed(280.0)
        } else {
            Length::Fill
        };
        let site_reset = (site_modified || site_dirty)
            .then(|| ("Reset".to_string(), SettingsMessage::ResetSiteConfig));
        let site_footer_actions = row![
            toolbar_button("Save Endpoints", &p, SettingsMessage::SaveSiteConfig),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .boxed();

        let site_card = settings_card(
            "Imageboard Endpoints (ChanSite)",
            Some("Base URLs for JSON API, uploaded media, static assets, and post/captcha submission."),
            site_reset,
            column![
                settings_row(
                    "Site Name",
                    Some("Display label for the configured imageboard."),
                    text_input(default_site.name, &state.site_name_input)
                        .on_input(SettingsMessage::SiteNameChanged)
                        .on_submit(SettingsMessage::SaveSiteConfig)
                        .padding([5, 8])
                        .size(11)
                        .width(site_input_w)
                        .style(move |_theme, status| text_input_style(&p, status))
                        .boxed(),
                    detail_width,
                    &p,
                ),
                settings_row(
                    "API Base URL",
                    Some("JSON read API base endpoint (boards, catalog, index pages, and threads)."),
                    text_input(default_site.api_base, &state.site_api_base_input)
                        .on_input(SettingsMessage::SiteApiBaseChanged)
                        .on_submit(SettingsMessage::SaveSiteConfig)
                        .padding([5, 8])
                        .size(11)
                        .width(site_input_w)
                        .style(move |_theme, status| text_input_style(&p, status))
                        .boxed(),
                    detail_width,
                    &p,
                ),
                settings_row(
                    "Image CDN Base URL",
                    Some("Full-size media and thumbnail CDN base URL."),
                    text_input(default_site.image_base, &state.site_image_base_input)
                        .on_input(SettingsMessage::SiteImageBaseChanged)
                        .on_submit(SettingsMessage::SaveSiteConfig)
                        .padding([5, 8])
                        .size(11)
                        .width(site_input_w)
                        .style(move |_theme, status| text_input_style(&p, status))
                        .boxed(),
                    detail_width,
                    &p,
                ),
                settings_row(
                    "Static Assets Base URL",
                    Some("Spoiler placeholders and country flag assets base URL."),
                    text_input(default_site.static_base, &state.site_static_base_input)
                        .on_input(SettingsMessage::SiteStaticBaseChanged)
                        .on_submit(SettingsMessage::SaveSiteConfig)
                        .padding([5, 8])
                        .size(11)
                        .width(site_input_w)
                        .style(move |_theme, status| text_input_style(&p, status))
                        .boxed(),
                    detail_width,
                    &p,
                ),
                settings_row(
                    "System / Posting Base URL",
                    Some("Post submission, deletion, Pass authentication, and captcha base URL."),
                    text_input(default_site.sys_base, &state.site_sys_base_input)
                        .on_input(SettingsMessage::SiteSysBaseChanged)
                        .on_submit(SettingsMessage::SaveSiteConfig)
                        .padding([5, 8])
                        .size(11)
                        .width(site_input_w)
                        .style(move |_theme, status| text_input_style(&p, status))
                        .boxed(),
                    detail_width,
                    &p,
                ),
                site_footer_actions,
            ]
            .spacing(12)
            .boxed(),
            &p,
        );

        column![appearance_card, updates_card, site_card]
            .spacing(12)
            .boxed()
    }

    fn view_storage_section<'a>(
        state: &'a ChanSettingsState,
        settings: &'a AppSettings,
        default_storage_dir: &std::path::Path,
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

        let auto_archive_card = settings_card(
            "Automatic Thread Archiving",
            Some("Offline-first persistence when browsing boards and threads."),
            None,
            settings_toggle_row(
                "Auto-Archive Viewed Threads",
                Some("Automatically save viewed thread JSON, thumbnails, and archive.db metadata."),
                settings.auto_archive,
                |_| SettingsMessage::ToggleAutoArchive,
                detail_width,
                &p,
            ),
            &p,
        );

        let active_storage = settings.storage_directory.to_string_lossy().to_string();
        let archive_path_row = settings_path_row(
            SettingsPathRowSpec::new(
                "Archives & Database Directory",
                "Enter archive directory path...",
                &state.storage_input,
                active_storage,
                SettingsMessage::StorageInputChanged,
                SettingsMessage::BrowseStorageDirectory,
            )
            .description(
                "Root directory for archived thread JSON, downloaded media files, and archive.db.",
            )
            .show_active_caption(true)
            .on_save(SettingsMessage::SaveStorageDirectory)
            .on_open_folder(SettingsMessage::OpenStorageDirectoryInFileManager)
            .on_reset(
                (settings.storage_directory != default_storage_dir)
                    .then_some(SettingsMessage::ResetStorageDirectoryToDefault),
            ),
            &p,
        );

        let archive_dir_card = settings_card(
            "Local Archives & Database",
            Some("SQLite index (archive.db) and per-board archived thread folders."),
            None,
            archive_path_row,
            &p,
        );

        column![auto_archive_card, archive_dir_card]
            .spacing(12)
            .boxed()
    }

    fn view_screenshots_section<'a>(
        state: &'a ChanSettingsState,
        settings: &'a AppSettings,
        default_screenshots_dir: &std::path::Path,
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;
        let is_shot_hard_path = settings.screenshot_storage_mode == ScreenshotStorageMode::HardPath;

        let capture_outputs = row![
            toolbar_toggle_button(
                if settings.screenshot_save_to_archive {
                    "✓ Save PNG to Disk"
                } else {
                    "○ Disk Save Off"
                },
                settings.screenshot_save_to_archive,
                &p,
                SettingsMessage::ToggleScreenshotSaveToArchive,
            ),
            toolbar_toggle_button(
                if settings.screenshot_copy_to_clipboard {
                    "✓ Copy to Clipboard"
                } else {
                    "○ Clipboard Off"
                },
                settings.screenshot_copy_to_clipboard,
                &p,
                SettingsMessage::ToggleScreenshotCopyToClipboard,
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .wrap()
        .boxed();

        let storage_mode_controls = settings_segmented_buttons(
            vec![
                (
                    "Hard Path (Default)".to_string(),
                    is_shot_hard_path,
                    SettingsMessage::ScreenshotStorageModeSelected(ScreenshotStorageMode::HardPath),
                ),
                (
                    "Relative to Archive / Thread".to_string(),
                    !is_shot_hard_path,
                    SettingsMessage::ScreenshotStorageModeSelected(
                        ScreenshotStorageMode::RelativeToData,
                    ),
                ),
            ],
            &p,
        );

        let mut destination_rows = column![
            settings_row(
                "Capture Outputs",
                Some("Choose whether rendered post/thread screenshots are saved to disk and/or clipboard."),
                capture_outputs,
                detail_width,
                &p,
            ),
            settings_row(
                "Storage Location Mode",
                Some("Hard Path uses one dedicated folder; Relative saves inside each thread's archive folder."),
                storage_mode_controls,
                detail_width,
                &p,
            ),
        ]
        .spacing(12);

        if is_shot_hard_path {
            let active_screenshots = settings.screenshots_directory.to_string_lossy().to_string();
            destination_rows = destination_rows.push(settings_path_row(
                SettingsPathRowSpec::new(
                    "Screenshots Directory",
                    "Enter screenshots directory path...",
                    &state.screenshots_input,
                    active_screenshots,
                    SettingsMessage::ScreenshotsInputChanged,
                    SettingsMessage::BrowseScreenshotsDirectory,
                )
                .description(
                    "Dedicated directory where rendered PNG screenshots are written in Hard Path mode.",
                )
                .show_active_caption(true)
                .on_save(SettingsMessage::SaveScreenshotsDirectory)
                .on_open_folder(SettingsMessage::OpenScreenshotsDirectoryInFileManager)
                .on_reset(
                    (settings.screenshots_directory != default_screenshots_dir)
                        .then_some(SettingsMessage::ResetScreenshotsDirectoryToDefault),
                ),
                &p,
            ));
        } else {
            destination_rows = destination_rows.push(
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

        let destination_card = settings_card(
            "Screenshot Destinations",
            Some("Offscreen PNG rendering outputs and directory routing."),
            None,
            destination_rows.boxed(),
            &p,
        );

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

        let tmpl_input_width = if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
            Length::Fill
        } else {
            Length::Fixed(240.0)
        };

        let thread_tmpl_input = text_input(
            DEFAULT_SCREENSHOT_THREAD_TEMPLATE,
            &state.screenshot_thread_template_input,
        )
        .on_input(SettingsMessage::ScreenshotThreadTemplateChanged)
        .on_submit(SettingsMessage::SaveScreenshotFilenameConfig)
        .padding([5, 8])
        .size(11)
        .width(tmpl_input_width)
        .style(move |_theme, status| text_input_style(&p, status))
        .boxed();

        let container_tmpl_input = text_input(
            DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE,
            &state.screenshot_container_template_input,
        )
        .on_input(SettingsMessage::ScreenshotContainerTemplateChanged)
        .on_submit(SettingsMessage::SaveScreenshotFilenameConfig)
        .padding([5, 8])
        .size(11)
        .width(tmpl_input_width)
        .style(move |_theme, status| text_input_style(&p, status))
        .boxed();

        let target_single_input = text_input(
            DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
            &state.screenshot_target_single_input,
        )
        .on_input(SettingsMessage::ScreenshotTargetSingleChanged)
        .on_submit(SettingsMessage::SaveScreenshotFilenameConfig)
        .padding([5, 8])
        .size(11)
        .width(tmpl_input_width)
        .style(move |_theme, status| text_input_style(&p, status))
        .boxed();

        let target_selected_input = text_input(
            DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS,
            &state.screenshot_target_selected_input,
        )
        .on_input(SettingsMessage::ScreenshotTargetSelectedChanged)
        .on_submit(SettingsMessage::SaveScreenshotFilenameConfig)
        .padding([5, 8])
        .size(11)
        .width(tmpl_input_width)
        .style(move |_theme, status| text_input_style(&p, status))
        .boxed();

        let target_full_input = text_input(
            DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
            &state.screenshot_target_full_input,
        )
        .on_input(SettingsMessage::ScreenshotTargetFullChanged)
        .on_submit(SettingsMessage::SaveScreenshotFilenameConfig)
        .padding([5, 8])
        .size(11)
        .width(tmpl_input_width)
        .style(move |_theme, status| text_input_style(&p, status))
        .boxed();

        let save_tmpl_btn: Element<'a, SettingsMessage> = if fn_dirty {
            toolbar_toggle_button(
                "Save Templates",
                true,
                &p,
                SettingsMessage::SaveScreenshotFilenameConfig,
            )
        } else {
            button(text("Save Templates").size(12).wrapping(Wrapping::None))
                .padding([4, 8])
                .style(move |_theme, _status| toolbar_disabled_button_style(&p))
                .boxed()
        };

        let templates_body = column![
            settings_row(
                "Thread Filename Template",
                Some("Base pattern for single-thread captures ({%Y%m%d%H%M%S}, {board}, {thread}, {target}, {title})."),
                thread_tmpl_input,
                detail_width,
                &p,
            ),
            settings_row(
                "Container Filename Template",
                Some("Base pattern for multi-thread container captures ({%Y%m%d%H%M%S}, {title}, {target})."),
                container_tmpl_input,
                detail_width,
                &p,
            ),
            settings_row(
                "Single Post {target}",
                Some("Expansion of {target} when capturing a single focused post ({post})."),
                target_single_input,
                detail_width,
                &p,
            ),
            settings_row(
                "Selected Posts {target}",
                Some("Expansion of {target} when capturing multiple selected posts ({first}, {last}, {count})."),
                target_selected_input,
                detail_width,
                &p,
            ),
            settings_row(
                "Full Stream {target}",
                Some("Expansion of {target} when capturing an entire thread or container ({mode})."),
                target_full_input,
                detail_width,
                &p,
            ),
            row![
                text(format!("Preview: {}  •  {}", preview_post, preview_container))
                    .size(11)
                    .color(p.text_muted),
                Space::new().width(Length::Fill),
                save_tmpl_btn,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
        ]
        .spacing(10)
        .boxed();

        let templates_card = settings_card(
            "Filename Templates",
            Some("Format tokens for generated PNG filenames."),
            Some((
                "Reset Templates".to_string(),
                SettingsMessage::ResetScreenshotFilenameConfig,
            )),
            templates_body,
            &p,
        );

        column![destination_card, templates_card]
            .spacing(12)
            .boxed()
    }

    fn view_auth_section<'a>(
        state: &'a ChanSettingsState,
        settings: &'a AppSettings,
        detail_width: f32,
        p: &AppPalette,
    ) -> Element<'a, SettingsMessage> {
        let p = *p;

        let def_name_input = text_input("Anonymous", &state.default_name_input)
            .on_input(SettingsMessage::DefaultNameChanged)
            .on_submit(SettingsMessage::SavePostingDefaults)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status));

        let del_pwd_input = text_input("Deletion password", &state.deletion_password_input)
            .on_input(SettingsMessage::DeletionPasswordChanged)
            .on_submit(SettingsMessage::SavePostingDefaults)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status));

        let ua_input = text_input("Browser User-Agent...", &state.user_agent_input)
            .on_input(SettingsMessage::UserAgentChanged)
            .on_submit(SettingsMessage::SavePostingDefaults)
            .padding([6, 10])
            .size(12)
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status));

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

        let name_pwd_group: Element<'a, SettingsMessage> =
            if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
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

        let posting_card = settings_card(
            "Posting Defaults & User-Agent",
            Some("Saved automatically as you type. User-Agent must match your browser when importing cf_clearance."),
            None,
            column![
                name_pwd_group,
                column![
                    text("HTTP User-Agent").size(11).color(p.text_secondary),
                    ua_input,
                ]
                .spacing(4),
            ]
            .spacing(10)
            .boxed(),
            &p,
        );

        let email_badge = Self::colored_status_pill(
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

        let pass_badge = Self::colored_status_pill(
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

        let ticket_badge = Self::colored_status_pill(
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
        .style(move |_theme, status| text_input_style(&p, status));

        let import_input_btn = toolbar_toggle_button(
            "📥 Import Cookies",
            !state.raw_cookie_input.trim().is_empty(),
            &p,
            SettingsMessage::ImportRawCookies,
        );

        let cookie_input_row: Element<'a, SettingsMessage> =
            if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
                column![raw_cookie_input, import_input_btn]
                    .spacing(6)
                    .boxed()
            } else {
                row![raw_cookie_input, import_input_btn]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .boxed()
            };

        let signin_url = settings.site.signin_url();
        let signin_display = signin_url
            .strip_prefix("https://")
            .or_else(|| signin_url.strip_prefix("http://"))
            .unwrap_or(&signin_url);
        let open_signin_btn = toolbar_button(
            format!("🌐 Open {signin_display}"),
            &p,
            SettingsMessage::OpenEmailVerificationSignIn,
        );
        let clear_cookies_btn =
            settings_danger_button("🗑 Clear Cookies", &p, SettingsMessage::ClearCookies);

        let cookies_subtitle = format!(
            "To bypass IP range blocks, verify your email at {signin_display}, paste your '4chan_pass' cookie or Request Headers JSON below, and click Import Cookies."
        );
        let cookies_card = settings_card(
            "Email Verification & Cookie Jar",
            Some(&cookies_subtitle),
            None,
            column![
                status_pills_row,
                text(cookie_list_str).size(11).color(p.text_muted),
                cookie_input_row,
                row![open_signin_btn, clear_cookies_btn]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .wrap(),
            ]
            .spacing(8)
            .boxed(),
            &p,
        );

        let pass_token_input = text_input("4chan Pass Token (10 chars)", &state.pass_token_input)
            .on_input(SettingsMessage::PassTokenChanged)
            .padding([6, 10])
            .size(12)
            .width(Length::FillPortion(2))
            .style(move |_theme, status| text_input_style(&p, status));

        let pass_pin_input = text_input("PIN", &state.pass_pin_input)
            .on_input(SettingsMessage::PassPinChanged)
            .on_submit(SettingsMessage::LoginPass)
            .padding([6, 10])
            .size(12)
            .width(Length::FillPortion(1))
            .style(move |_theme, status| text_input_style(&p, status));

        let login_pass_btn: Element<'a, SettingsMessage> = if state.is_authenticating_pass {
            button(text("⏳ Authenticating...").size(12).wrapping(Wrapping::None))
                .padding([4, 8])
                .style(move |_theme, _status| toolbar_disabled_button_style(&p))
                .boxed()
        } else {
            toolbar_toggle_button("🔑 Login 4chan Pass", true, &p, SettingsMessage::LoginPass)
        };

        let pass_controls: Element<'a, SettingsMessage> =
            if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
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

        let pass_card = settings_card(
            "4chan Pass Login",
            Some("Authenticate directly with your 4chan Pass Token and PIN to bypass CAPTCHAs."),
            None,
            pass_controls,
            &p,
        );

        column![posting_card, cookies_card, pass_card]
            .spacing(12)
            .boxed()
    }

    fn view_filters_section<'a>(
        state: &'a ChanSettingsState,
        settings: &'a AppSettings,
        detail_width: f32,
        viewport_height: f32,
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

        let clear_cat_btn = settings_reset_chip(
            "↺ Clear Category",
            &p,
            SettingsMessage::ClearFilterCategory(state.active_filter_category.clone()),
        );

        let total_badge = toolbar_pill(format!("{} total active rules", total_rules), &p);

        let filter_header: Element<'a, SettingsMessage> =
            if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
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

        let editor_height = (viewport_height - 290.0).clamp(180.0, 560.0);
        let editor = text_editor(editor_content)
            .on_action(SettingsMessage::FilterAction)
            .height(Length::Fixed(editor_height))
            .padding(10)
            .style(move |_theme, status| text_editor_style(&p, status));

        let filters_card = settings_card(
            "4chan X Filter Rules",
            Some("Enter one rule per line: /regex/flags; [boards:g,v;] [op:only|no;] [file:only|no;] [highlight]"),
            None,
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

    fn colored_status_pill<'a>(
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use bough_iced::theme::DARK_PALETTE;
    use iced::advanced::Widget as AdvancedWidget;
    use iced::advanced::layout;
    use iced::advanced::renderer::Headless;

    #[tokio::test]
    async fn test_view_plugin_section_responsive_layout_across_all_sections() {
        let default_storage = std::path::PathBuf::from("/tmp/rschan-test-default/archives");
        let default_screenshots = std::path::PathBuf::from("/tmp/rschan-test-default/screenshots");

        let mut settings = AppSettings {
            storage_directory: std::path::PathBuf::from(
                "/home/testuser/.local/share/rschan/very/deep/nested/archives/directory/path",
            ),
            screenshots_directory: std::path::PathBuf::from(
                "/home/testuser/.local/share/rschan/very/deep/nested/screenshots/directory/path",
            ),
            ..Default::default()
        };

        let state = ChanSettingsState::new(&settings);

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("headless tiny-skia renderer should initialize");

        for storage_mode in [
            ScreenshotStorageMode::HardPath,
            ScreenshotStorageMode::RelativeToData,
        ] {
            settings.screenshot_storage_mode = storage_mode;
            for detail_w in [380.0_f32, 760.0_f32] {
                for section_id in ["general", "auth", "storage", "screenshots", "filters"] {
                    let mut root = ChanSettingsView::view_plugin_section(
                        section_id,
                        &state,
                        &settings,
                        &default_storage,
                        &default_screenshots,
                        detail_w,
                        640.0,
                        &DARK_PALETTE,
                    );
                    let mut tree = iced::advanced::widget::Tree::empty();
                    tree.diff(&mut root);
                    let limits = layout::Limits::new(
                        iced::Size::ZERO,
                        iced::Size::new(detail_w, f32::INFINITY),
                    );
                    root.layout(&mut tree, &renderer, &limits);
                    assert!(
                        tree.size.width <= detail_w + 0.5
                            && tree.size.height.is_finite()
                            && tree.size.height > 0.0,
                        "Plugin section '{}' (mode={:?}) at width {} overflowed or produced non-finite height: {:?}",
                        section_id,
                        storage_mode,
                        detail_w,
                        tree.size
                    );
                }
            }
        }
    }
}
