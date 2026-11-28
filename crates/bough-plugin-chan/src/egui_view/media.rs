//! `ChanEguiView` media configuration (`Thumbnail ↔ Fit ↔ 1:1`, GIFs, `.webm`/`.mp4` video
//! badges, file-info sub-headers, and country flag rendering) over [`bough_egui::CardMedia`].

use bough_core::{ImageScalingMode, MediaExpansionMode, TabId};
use bough_egui::{AppPalette, CardMedia, CardMediaKind, CardMediaResponse, media_key_to_uri, trilinear_mipmap_texture_options};
use bough_runtime::MediaStore;
use egui::{CornerRadius, Image, RichText, Sense, Ui, Vec2};

pub use crate::core::geometry::{country_code_to_emoji, format_filesize, format_post_file_info};
use crate::model::api::post::{MediaRef, Post};
use crate::model::repository::ChanRepository;

/// Parameters configuring a [`CardMedia`] instance for a post or nested reply.
#[derive(Clone, Copy)]
pub struct EguiPostMediaConfig<'a> {
    pub tab_id: Option<TabId>,
    pub repo: &'a ChanRepository,
    pub is_private: bool,
    pub board_code: &'a str,
    pub thread_no: u64,
    pub post: &'a Post,
    pub current_path: &'a [u64],
    pub expansion_mode: MediaExpansionMode,
    pub max_thumbnail_box: f32,
    pub max_inner_width: f32,
    pub max_expanded_height: f32,
    pub col_gap: f32,
    pub font_scale: f32,
    pub extra_min_text_width: f32,
    pub image_scaling_mode: ImageScalingMode,
    pub for_screenshot: bool,
}

/// Builds a configured [`bough_egui::CardMedia`] for `cfg.post` if it has an attached file.
pub fn configure_egui_post_media(cfg: EguiPostMediaConfig<'_>) -> Option<CardMedia> {
    let post = cfg.post;
    if !post.has_file() {
        return None;
    }

    let is_video = post.is_video();
    let is_gif = post
        .ext
        .as_deref()
        .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));

    let kind = if is_video {
        let badge_label = if post
            .ext
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case(".mp4"))
        {
            "▶ MP4".to_string()
        } else {
            "▶ WEBM".to_string()
        };
        CardMediaKind::Video { badge_label }
    } else if is_gif {
        CardMediaKind::AnimatedGif
    } else {
        CardMediaKind::StaticImage
    };

    let thumb_key = cfg
        .repo
        .peek_media(cfg.is_private, &post.thread_thumb_ref(cfg.board_code, cfg.thread_no));
    let full_key = if cfg.expansion_mode.is_expanded() && !is_video {
        cfg.repo.peek_media(
            cfg.is_private,
            &post.thread_original_ref(cfg.board_code, cfg.thread_no),
        )
    } else {
        None
    };

    let tn_dims = post.tn_w.zip(post.tn_h).filter(|&(w, h)| w > 0 && h > 0);
    let natural_dims = post.w.zip(post.h).filter(|&(w, h)| w > 0 && h > 0);

    Some(
        CardMedia::new(("chan_egui_post_media", cfg.tab_id, cfg.current_path))
            .tab_id(cfg.tab_id)
            .thumbnail_maybe(thumb_key)
            .full_media_maybe(full_key)
            .thumbnail_dims(tn_dims)
            .natural_dims(natural_dims)
            .kind(kind)
            .expansion_mode(cfg.expansion_mode)
            .max_thumbnail_box(cfg.max_thumbnail_box)
            .layout_bounds(
                cfg.max_inner_width.max(160.0),
                cfg.max_expanded_height.max(200.0),
            )
            .col_gap(cfg.col_gap)
            .font_scale(cfg.font_scale)
            .extra_min_text_width(cfg.extra_min_text_width)
            .image_scaling_mode(cfg.image_scaling_mode)
            .for_screenshot(cfg.for_screenshot),
    )
}

/// Renders a configured [`CardMedia`] widget inside `ui`.
pub fn show_egui_post_media(
    ui: &mut Ui,
    media: CardMedia,
    store: &MediaStore,
    palette: &AppPalette,
) -> CardMediaResponse {
    media.show(ui, store, palette)
}

/// Renders a country flag badge (using the local/ephemeral flag PNG if cached, or Unicode flag
/// emoji fallback) with optional hover tooltip for `country_name`.
#[allow(clippy::too_many_arguments)]
pub fn render_country_flag_badge(
    ui: &mut Ui,
    tab_id: Option<TabId>,
    repo: &ChanRepository,
    is_private: bool,
    media_store: &MediaStore,
    code: &str,
    country_name: Option<&str>,
    font_scale: f32,
    palette: &AppPalette,
) {
    let scale = font_scale.clamp(0.5, 3.0);
    let f_ref = MediaRef::flag(Some(repo.site().id.clone()), code);
    let flag_key = repo.peek_media(is_private, &f_ref);
    let resp = if let Some(ref key) = flag_key
        && media_store.is_media_available(key.clone())
    {
        if let Some(tid) = tab_id {
            bough_egui::record_tab_private_media(ui.ctx(), tid, key);
        }
        let uri = media_key_to_uri(key);
        ui.add(
            Image::from_uri(uri)
                .texture_options(trilinear_mipmap_texture_options())
                .fit_to_exact_size(Vec2::new((16.0 * scale).round(), (11.0 * scale).round()))
                .corner_radius(CornerRadius::same(1))
                .sense(Sense::hover()),
        )
    } else {
        let emoji = country_code_to_emoji(code);
        ui.label(
            RichText::new(emoji)
                .size((11.0 * scale).round())
                .color(palette.text_secondary),
        )
    };
    if let Some(cname) = country_name.filter(|s| !s.is_empty()) {
        resp.on_hover_text(format!("{cname} ({code})"));
    }
}

/// Renders a post's country or custom LynxChan flag badge (`post.flag_ref()` / `post.country`),
/// displaying the country/flag name on hover.
#[allow(clippy::too_many_arguments)]
pub fn render_post_flag_badge(
    ui: &mut Ui,
    tab_id: Option<TabId>,
    repo: &ChanRepository,
    is_private: bool,
    media_store: &MediaStore,
    post: &Post,
    font_scale: f32,
    palette: &AppPalette,
) {
    let Some(f_ref) = post.flag_ref() else {
        if let Some(ref code) = post.country {
            render_country_flag_badge(
                ui,
                tab_id,
                repo,
                is_private,
                media_store,
                code,
                post.country_name.as_deref(),
                font_scale,
                palette,
            );
        }
        return;
    };
    let scale = font_scale.clamp(0.5, 3.0);
    let flag_key = repo.peek_media(is_private, &f_ref);
    let resp = if let Some(ref key) = flag_key
        && media_store.is_media_available(key.clone())
    {
        if let Some(tid) = tab_id {
            bough_egui::record_tab_private_media(ui.ctx(), tid, key);
        }
        let uri = media_key_to_uri(key);
        ui.add(
            Image::from_uri(uri)
                .texture_options(trilinear_mipmap_texture_options())
                .fit_to_exact_size(Vec2::new((16.0 * scale).round(), (11.0 * scale).round()))
                .corner_radius(CornerRadius::same(1))
                .sense(Sense::hover()),
        )
    } else if let Some(ref code) = post.country {
        let emoji = country_code_to_emoji(code);
        ui.label(
            RichText::new(emoji)
                .size((11.0 * scale).round())
                .color(palette.text_secondary),
        )
    } else {
        return;
    };
    if let Some(cname) = post.country_name.as_deref().filter(|s| !s.is_empty()) {
        if let Some(ref code) = post.country {
            resp.on_hover_text(format!("{cname} ({code})"));
        } else {
            resp.on_hover_text(cname);
        }
    }
}
