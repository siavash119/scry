pub use crate::model::filter::{
    FilterCategoryOption, FilterCategorySpec, FilterField, count_active_filter_rules,
};
pub use crate::model::settings::{
    AppSettings, CustomColors, DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE,
    DEFAULT_SCREENSHOT_TARGET_FULL_STREAM, DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS,
    DEFAULT_SCREENSHOT_TARGET_SINGLE_POST, DEFAULT_SCREENSHOT_THREAD_TEMPLATE, GalleryLayoutMode,
    PostCardWidthMode, ScreenshotFilenameConfig, ScreenshotStorageMode, SettingsMessage,
    chan_settings_section_spec,
};

pub type ChanSettingsState = crate::model::settings::ChanSettingsState<String>;
pub type FilterCategoryDisplay = FilterField;

pub struct ChanSettingsView;

impl ChanSettingsView {
    pub fn count_active_filter_rules(text: &str) -> usize {
        count_active_filter_rules(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bough_iced::settings_form::render_settings_section_spec;
    use bough_iced::theme::DARK_PALETTE;
    use iced::advanced::Widget as AdvancedWidget;
    use iced::advanced::layout;
    use iced::advanced::renderer::Headless;
    use std::collections::HashMap;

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
        let text_areas: HashMap<String, (String, iced::widget::text_editor::Content)> =
            HashMap::new();
        let fallback_editor = iced::widget::text_editor::Content::new();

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
                for section_id in [
                    "general",
                    "auth",
                    "storage",
                    "external_archives",
                    "screenshots",
                    "filters",
                ] {
                    let spec = chan_settings_section_spec(
                        section_id,
                        &state,
                        &settings,
                        &default_storage,
                        &default_screenshots,
                    );
                    let mut root = render_settings_section_spec(
                        spec,
                        &text_areas,
                        &fallback_editor,
                        iced::Size::new(detail_w, 640.0),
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
