pub mod navbar;
pub mod sidebar;
pub mod content;
pub mod archive_view;
pub mod board_view;
pub mod catalog_view;
pub mod thread_view;
pub mod container_merged_view;
pub mod search_bar;
pub mod post_card;
pub mod rich_comment;
pub mod toolbar;
pub mod gallery_card;
pub mod nested_replies;
pub mod page_layout;

use std::path::Path;
use iced::Widget;
use iced::widget::{container, image, text, tooltip};
use iced::{Element, Length};
use crate::iced_ui::theme::AppPalette;
use crate::model::api::client::{country_flag_path, is_real_media_file, spawn_background_flag_download};

/// Converts a 2-letter ISO country code into its Unicode flag emoji representation (e.g. "US" -> "🇺🇸").
pub fn country_code_to_emoji(code: &str) -> String {
    let clean = code.trim().to_uppercase();
    if clean.len() == 2 {
        let chars: Vec<char> = clean.chars().collect();
        if chars[0].is_ascii_alphabetic() && chars[1].is_ascii_alphabetic() {
            let b0 = chars[0] as u32 - 'A' as u32 + 0x1F1E6;
            let b1 = chars[1] as u32 - 'A' as u32 + 0x1F1E6;
            if let (Some(c0), Some(c1)) = (char::from_u32(b0), char::from_u32(b1)) {
                return format!("{}{}", c0, c1);
            }
        }
    }
    format!("[{}]", code)
}

/// Renders a country flag badge showing only the flag icon, displaying the country name on mouse hover via tooltip.
pub fn render_flag_badge<'a, Message: 'a>(
    storage_dir: &Path,
    country_code: &'a str,
    country_name: Option<&'a str>,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let flag_path = country_flag_path(storage_dir, country_code);
    let has_image = flag_path.exists() && is_real_media_file(&flag_path);

    if !has_image {
        spawn_background_flag_download(country_code, &flag_path);
    }

    let label = country_name.unwrap_or(country_code);

    let flag_content: Element<'a, Message> = if has_image {
        image(flag_path)
            .width(Length::Fixed(16.0))
            .height(Length::Fixed(11.0))
            .boxed()
    } else {
        text(country_code_to_emoji(country_code))
            .size(13)
            .boxed()
    };

    let p = *palette;
    let tooltip_content = container(text(label).size(11).color(p.text_primary))
        .padding([3, 6])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_card.into()),
            border: iced::Border {
                color: p.accent,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });

    tooltip(flag_content, tooltip_content, tooltip::Position::Top)
        .gap(4.0)
        .boxed()
}
