pub mod content;
pub mod board_view;
pub mod post_stream_view;
pub mod thread_view;
pub mod container_merged_view;
pub mod post_card;
pub mod rich_comment;
pub mod gallery_card;
pub mod nested_replies;
pub mod quick_reply;

use scry_iced::AppPalette;
use iced::Widget;
use iced::widget::{container, image, text, tooltip};
use iced::{Element, Length};
use crate::gui::app::TabSession;
use crate::model::filter::FilterRule;
use crate::model::repository::ChanRepository;
use crate::model::settings::{GalleryLayoutMode, PostCardWidthMode};
use crate::model::tab::TabId;

/// Shared rendering context passed across all view components (`ThreadView`, `ContainerMergedView`,
/// `BoardView`, `CatalogView`, `nested_replies`, and `post_card`).
#[derive(Clone, Copy)]
pub struct ViewContext<'a, 'h> {
    pub tab_id: TabId,
    pub tab_state: &'a TabSession,
    pub view_cache: &'a crate::gui::app::state::ChanTabViewCache,
    pub repo: &'a ChanRepository,
    pub is_private: bool,
    pub supports_posting: bool,
    pub media: &'a scry_iced::MediaCache,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub max_thumbnail_size: f32,
    pub highlight_matches: Option<&'h [usize]>,
    pub ui_font_size: u16,
    pub font_scale: f32,
    pub op_comment_max_height: f32,
    pub post_card_width_mode: PostCardWidthMode,
    pub post_card_max_width: f32,
    pub gallery_layout_mode: GalleryLayoutMode,
    pub show_flag_names: bool,
    pub palette: &'h AppPalette,
    pub filters: &'a [FilterRule],
    pub is_refreshing: bool,
    pub image_scaling_mode: scry_core::ImageScalingMode,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub smooth_wheel_scrolling: bool,
    pub scale_factor: f32,
    pub modifiers: iced::keyboard::Modifiers,
    pub hint_mode: Option<&'h scry_core::HintModeState>,
    pub hover_channel: Option<&'h scry_iced::QuoteHoverChannel>,
    pub quote_hover_preview: bool,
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

    /// Returns `true` when `board_code` has `[math]`/`[eqn]` TeX tags enabled.
    pub fn board_has_math_tags(&self, board_code: &str) -> bool {
        self.repo.board_has_math_tags(self.is_private, board_code)
    }

    /// Returns `true` when `post`'s originating `ChanSite` supports posting/replying/deleting.
    pub fn post_supports_posting(&self, post: &crate::model::api::post::Post) -> bool {
        post.site_id
            .as_ref()
            .map(|sid| self.repo.resolve_site(sid).supports_posting())
            .unwrap_or(self.supports_posting)
    }

    /// Resolves a pre-fetched country flag image handle without side-effecting downloads.
    pub fn resolve_flag_handle(&self, country_code: &str) -> Option<iced::widget::image::Handle> {
        let f_ref = crate::model::api::post::MediaRef::flag(
            Some(self.repo.site().id.clone()),
            country_code,
        );
        self.repo
            .peek_media(self.is_private, &f_ref)
            .map(|p| self.media.resolve_handle_nonblocking(&p))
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
            .map(|p| self.media.resolve_handle_nonblocking(&p))
    }

    /// Resolves cached `16×11` Extra Flag PNG handles `(Option<handle>, region_label)` for `post`.
    /// Always empty in `PrivateTab`s or for posts without a native geo `country_name`.
    /// When `show_flag_names` is enabled, regions without a cached PNG still appear with `None`
    /// so their text label renders inline.
    pub fn resolve_extra_flag_handles(
        &self,
        post: &crate::model::api::post::Post,
    ) -> Vec<(Option<iced::widget::image::Handle>, String)> {
        if self.is_private || post.extra_flag_regions.is_empty() {
            return Vec::new();
        }
        let Some(cname) = post.country_name.as_deref().filter(|s| !s.is_empty()) else {
            return Vec::new();
        };
        let cache_dir = self.repo.extra_flags_cache_dir();
        let mut out = Vec::new();
        for (lvl, seg_name) in post.extra_flag_regions.iter().enumerate() {
            let handle = crate::model::extra_flags::local_flag_png_path(
                &cache_dir,
                cname,
                &post.extra_flag_regions,
                lvl,
            )
            .filter(|p| p.is_file())
            .map(|local_p| {
                let key = scry_core::MediaKey::Disk(local_p);
                self.media.resolve_handle_nonblocking(&key)
            });
            if handle.is_some() || self.show_flag_names {
                out.push((handle, seg_name.clone()));
            }
        }
        out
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

    tooltip(flag_content, tooltip_content).position(tooltip::Position::Top)
        .gap(4.0)
        .boxed()
}

/// Renders a single `16×11` Extra Flag PNG icon with its region name as a hover tooltip.
pub fn render_extra_flag_badge<'a, Message: 'a>(
    flag_handle: iced::widget::image::Handle,
    region_label: String,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let flag_content: Element<'a, Message> = image(flag_handle)
        .width(Length::Fixed(16.0))
        .height(Length::Fixed(11.0))
        .boxed();

    let p = *palette;
    let tooltip_content = container(text(region_label).size(11).color(p.text_primary))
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

    tooltip(flag_content, tooltip_content)
        .position(tooltip::Position::Top)
        .gap(4.0)
        .boxed()
}
