pub mod content;
pub mod archive_view;
pub mod board_view;
pub mod catalog_view;
pub mod post_stream_view;
pub mod thread_view;
pub mod container_merged_view;
pub mod post_card;
pub mod rich_comment;
pub mod gallery_card;
pub mod nested_replies;
pub mod quick_reply;

use bough_iced::AppPalette;
pub use post_stream_view::{
    cf_challenge_banner_id, cf_challenge_import_browser_btn_id, cf_challenge_open_browser_btn_id,
    cf_challenge_paste_btn_id, cf_challenge_retry_btn_id, cf_challenge_unmatched_ua_id,
};
use iced::Widget;
use iced::widget::{container, image, text, tooltip};
use iced::{Element, Length};
use crate::gui::app::TabSession;
use crate::model::filter::FilterRule;
use crate::model::repository::ChanRepository;
use crate::model::settings::{GalleryLayoutMode, PostCardWidthMode};
use crate::model::tab::TabId;

/// Shared rendering context passed across all view components (`ThreadView`, `ContainerMergedView`,
/// `BoardView`, `CatalogView`, `ArchiveView`, `nested_replies`, and `post_card`).
#[derive(Clone, Copy)]
pub struct ViewContext<'a, 'h> {
    pub tab_id: TabId,
    pub tab_state: &'a TabSession,
    pub view_cache: &'a crate::gui::app::state::ChanTabViewCache,
    pub repo: &'a ChanRepository,
    pub is_private: bool,
    pub media: &'a bough_iced::MediaCache,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub max_thumbnail_size: f32,
    pub highlight_matches: Option<&'h [usize]>,
    pub font_scale: f32,
    pub op_comment_max_height: f32,
    pub post_card_width_mode: PostCardWidthMode,
    pub post_card_max_width: f32,
    pub gallery_layout_mode: GalleryLayoutMode,
    pub palette: &'h AppPalette,
    pub filters: &'a [FilterRule],
    pub is_refreshing: bool,
    pub image_scaling_mode: bough_core::ImageScalingMode,
    pub smooth_wheel_scrolling: bool,
    pub scale_factor: f32,
    pub modifiers: iced::keyboard::Modifiers,
}

impl<'a, 'h> ViewContext<'a, 'h> {
    pub fn with_layout(self, viewport_width: f32, viewport_height: f32, max_thumbnail_size: f32) -> Self {
        Self {
            viewport_width,
            viewport_height,
            max_thumbnail_size,
            ..self
        }
    }

    pub fn with_thumbnail_size(self, max_thumbnail_size: f32) -> Self {
        Self {
            max_thumbnail_size,
            ..self
        }
    }

    /// Resolves a pre-fetched country flag image handle without side-effecting downloads.
    pub fn resolve_flag_handle(&self, country_code: &str) -> Option<iced::widget::image::Handle> {
        let f_ref = crate::model::api::post::MediaRef::flag(
            Some(self.repo.site().id.clone()),
            country_code,
        );
        self.repo
            .peek_media(self.is_private, &f_ref)
            .map(|p| self.media.resolve_handle(&p))
    }

    /// Resolves a post's flag handle (`post.flag_ref()` / `post.country`) across multi-site stores.
    pub fn resolve_post_flag_handle(
        &self,
        post: &crate::model::api::post::Post,
    ) -> Option<iced::widget::image::Handle> {
        let f_ref = post.flag_ref().or_else(|| {
            post.country.as_deref().map(|code| {
                crate::model::api::post::MediaRef::flag(Some(self.repo.site().id.clone()), code)
            })
        })?;
        self.repo
            .peek_media(self.is_private, &f_ref)
            .map(|p| self.media.resolve_handle(&p))
    }

    /// Returns the maximum outer width in pixels for a post card inside an available stream width.
    pub fn effective_max_card_width(&self, available_stream_width: f32) -> f32 {
        let avail = available_stream_width.max(180.0);
        match self.post_card_width_mode {
            PostCardWidthMode::Expand => avail,
            PostCardWidthMode::Tight | PostCardWidthMode::Fixed => {
                if self.post_card_max_width > 0.0 {
                    self.post_card_max_width.min(avail).max(180.0)
                } else {
                    avail
                }
            }
        }
    }
}

pub use crate::core::PostStreamMessage;

pub use crate::core::geometry::country_code_to_emoji;

/// Renders a country flag badge showing only the flag icon, displaying the country name on mouse hover via tooltip.
pub fn render_flag_badge<'a, Message: 'a>(
    flag_handle: Option<iced::widget::image::Handle>,
    country_code: &str,
    country_name: Option<&str>,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let label = country_name.unwrap_or(country_code).to_string();

    let flag_content: Element<'a, Message> = if let Some(handle) = flag_handle {
        image(handle)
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
