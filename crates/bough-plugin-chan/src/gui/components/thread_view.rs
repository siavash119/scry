use std::path::Path;
use iced::Element;

pub use crate::gui::components::rich_comment::{
    chan_highlighter_format, render_comment_with_clickable_quotes, render_selectable_comment,
    ChanHighlight, ChanHighlighter, QuoteAction,
};
pub use crate::gui::components::PostStreamMessage;
pub use crate::gui::media::{calculate_expanded_image_size, calculate_thumbnail_size};
pub use crate::model::session::ThreadViewMode;

use crate::gui::components::post_stream_view::{PostStreamVariant, PostStreamView};
use crate::gui::components::ViewContext;
use crate::gui::theme::AppPalette;
use crate::model::api::post::Post;

pub const THREAD_SCROLLABLE_ID: &str = "thread_scrollable";

pub fn gallery_post_card_id(post_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("gallery_post_{}", post_no))
}

pub fn post_path_card_id(path: &[u64]) -> iced::widget::Id {
    let s = format!(
        "post_card_{}",
        path.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("_")
    );
    iced::widget::Id::from(s)
}

pub fn post_card_id(post_no: u64) -> iced::widget::Id {
    post_path_card_id(&[post_no])
}

pub fn post_body_path_card_id(path: &[u64]) -> iced::widget::Id {
    let s = format!(
        "post_body_card_{}",
        path.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("_")
    );
    iced::widget::Id::from(s)
}

pub fn post_body_card_id(post_no: u64) -> iced::widget::Id {
    post_body_path_card_id(&[post_no])
}

/// Renders backlink buttons for posts that quoted the given post (e.g. `Replies: >>123456 >>789012`).
pub fn render_reply_backlinks<'a>(
    replies: Vec<u64>,
    current_path: &[u64],
    bg_color: iced::Color,
    text_size: f32,
    palette: &AppPalette,
) -> Option<Element<'a, PostStreamMessage>> {
    crate::gui::components::rich_comment::render_reply_backlinks(
        replies,
        current_path,
        bg_color,
        text_size,
        palette,
        |action| match action {
            QuoteAction::LeftClicked { path, target } => {
                PostStreamMessage::QuoteLeftClicked { path, target }
            }
            QuoteAction::RightClicked { target } => PostStreamMessage::QuoteRightClicked { target },
        },
    )
}

pub struct ThreadView;

impl ThreadView {
    pub fn view<'a>(
        board_code: &'a str,
        thread_no: u64,
        auto_update: bool,
        auto_update_secs: u64,
        unread_count: usize,
        is_dead: bool,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        PostStreamView::view(
            PostStreamVariant::Thread {
                board_code,
                thread_no,
                auto_update,
                auto_update_secs,
                unread_count,
                is_dead,
            },
            ctx,
        )
    }

    pub fn render_screenshot_element<'a>(
        board_code: &'a str,
        thread_no: u64,
        post_nos: &[u64],
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        PostStreamView::render_screenshot_element(
            PostStreamVariant::Thread {
                board_code,
                thread_no,
                auto_update: false,
                auto_update_secs: 0,
                unread_count: 0,
                is_dead: false,
            },
            post_nos,
            ctx,
        )
    }
}

pub(crate) fn check_original_media_exists(
    storage_dir: &Path,
    board_code: &str,
    thread_no: u64,
    post: &Post,
) -> bool {
    crate::model::archive_store::ArchiveStore::new(storage_dir)
        .get_existing_thread_media(board_code, thread_no, post)
        .is_some()
}

pub(crate) fn format_filesize(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
