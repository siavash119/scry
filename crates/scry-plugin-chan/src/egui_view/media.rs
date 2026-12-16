//! `ChanEguiView` media configuration (`Thumbnail ↔ Fit ↔ 1:1`, GIFs, `.webm`/`.mp4` video
//! badges, file-info sub-headers, and country flag rendering) over [`scry_egui::CardMedia`].

use scry_core::{ImageScalingMode, MediaExpansionMode, TabId};
use scry_egui::{AppPalette, CardMedia, CardMediaKind, CardMediaResponse, media_key_to_uri, trilinear_mipmap_texture_options};
use scry_plugin_sdk::MediaStore;
use egui::{CornerRadius, Image, RichText, Sense, Ui, Vec2};

pub use crate::core::geometry::{
    country_code_to_emoji, format_attachment_file_info, format_filesize, format_post_all_file_infos,
    format_post_file_info,
};
use crate::model::api::post::{MediaRef, Post};
use crate::model::repository::ChanRepository;
use crate::model::session::TabSession;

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

/// Builds a configured [`scry_egui::CardMedia`] for attachment `attachment_idx` on `cfg.post`.
pub fn configure_egui_attachment_media(
    cfg: EguiPostMediaConfig<'_>,
    attachment_idx: usize,
) -> Option<CardMedia> {
    let post = cfg.post;
    let att = post.attachment_at(attachment_idx)?;
    let is_video = att.is_video();
    let is_gif = att.ext.eq_ignore_ascii_case(".gif") || att.ext.eq_ignore_ascii_case("gif");
    let has_soundpost = crate::model::soundpost::filename_has_soundpost_tag(&att.filename);

    let kind = if is_video {
        let base_lbl =
            if att.ext.eq_ignore_ascii_case(".mp4") || att.ext.eq_ignore_ascii_case("mp4") {
                "▶ MP4"
            } else {
                "▶ WEBM"
            };
        let badge_label = if has_soundpost {
            format!("{base_lbl} 🔊")
        } else {
            base_lbl.to_string()
        };
        CardMediaKind::Video { badge_label }
    } else if is_gif {
        CardMediaKind::AnimatedGif
    } else {
        CardMediaKind::StaticImage
    };

    let thumb_key = cfg.repo.peek_media(
        cfg.is_private,
        &post.thread_thumb_ref_at(cfg.board_code, cfg.thread_no, attachment_idx),
    );
    let full_key = if cfg.expansion_mode.is_expanded() && !is_video {
        cfg.repo.peek_media(
            cfg.is_private,
            &post.thread_original_ref_at(cfg.board_code, cfg.thread_no, attachment_idx),
        )
    } else {
        None
    };

    let tn_dims = att.tn_w.zip(att.tn_h).filter(|&(w, h)| w > 0 && h > 0);
    let natural_dims = att.w.zip(att.h).filter(|&(w, h)| w > 0 && h > 0);

    let media = if attachment_idx == 0 {
        CardMedia::new(("chan_egui_post_media", cfg.tab_id, cfg.current_path))
    } else {
        CardMedia::new((
            "chan_egui_post_media_att",
            cfg.tab_id,
            cfg.current_path,
            attachment_idx,
        ))
    };

    Some(
        media
            .tab_id(cfg.tab_id)
            .thumbnail_maybe(thumb_key)
            .full_media_maybe(full_key)
            .thumbnail_dims(tn_dims)
            .natural_dims(natural_dims)
            .kind(kind)
        .corner_badge((!is_video && has_soundpost).then(|| "🔊".to_string()))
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

/// Builds `0..N` configured `(attachment_idx, CardMedia)` items across all attachments on `cfg_base.post`.
pub fn configure_egui_post_media_items(
    cfg_base: EguiPostMediaConfig<'_>,
    session: &TabSession,
) -> Vec<(usize, CardMedia)> {
    let count = cfg_base.post.attachment_count();
    if count == 0 {
        return Vec::new();
    }
    (0..count)
        .filter_map(|att_idx| {
            let mode = session.attachment_expansion_mode_at_path(cfg_base.current_path, att_idx);
            let cfg = EguiPostMediaConfig {
                expansion_mode: mode,
                ..cfg_base
            };
            configure_egui_attachment_media(cfg, att_idx).map(|cm| (att_idx, cm))
        })
        .collect()
}

/// Builds a configured [`scry_egui::CardMedia`] for `cfg.post` if it has an attached file.
pub fn configure_egui_post_media(cfg: EguiPostMediaConfig<'_>) -> Option<CardMedia> {
    configure_egui_attachment_media(cfg, 0)
}

/// Builds a configured [`scry_egui::CardMedia`] for `attachment_idx` (`0..N`) on `cfg.post`.
pub fn configure_egui_post_attachment_media(
    cfg: EguiPostMediaConfig<'_>,
    attachment_idx: usize,
) -> Option<CardMedia> {
    let post = cfg.post;
    let att = post.attachment_at(attachment_idx)?;
    let is_video = att.is_video();
    let is_gif = att.ext.eq_ignore_ascii_case(".gif");
    let has_soundpost = crate::model::soundpost::filename_has_soundpost_tag(&att.filename);
    let kind = if is_video {
        let base_lbl = if att.ext.eq_ignore_ascii_case(".mp4") {
            "▶ MP4"
        } else {
            "▶ WEBM"
        };
        let badge_label = if has_soundpost {
            format!("{base_lbl} 🔊")
        } else {
            base_lbl.to_string()
        };
        CardMediaKind::Video { badge_label }
    } else if is_gif {
        CardMediaKind::AnimatedGif
    } else {
        CardMediaKind::StaticImage
    };

    let thumb_key = cfg.repo.peek_media(
        cfg.is_private,
        &post.thread_thumb_ref_at(cfg.board_code, cfg.thread_no, attachment_idx),
    );
    let full_key = if cfg.expansion_mode.is_expanded() && !is_video {
        cfg.repo.peek_media(
            cfg.is_private,
            &post.thread_original_ref_at(cfg.board_code, cfg.thread_no, attachment_idx),
        )
    } else {
        None
    };

    let tn_dims = att.tn_w.zip(att.tn_h).filter(|&(w, h)| w > 0 && h > 0);
    let natural_dims = att.w.zip(att.h).filter(|&(w, h)| w > 0 && h > 0);

    let media = if attachment_idx == 0 {
        CardMedia::new(("chan_egui_post_media", cfg.tab_id, cfg.current_path))
    } else {
        CardMedia::new((
            "chan_egui_post_media_att",
            cfg.tab_id,
            cfg.current_path,
            attachment_idx,
        ))
    };

    Some(
        media
            .tab_id(cfg.tab_id)
            .thumbnail_maybe(thumb_key)
            .full_media_maybe(full_key)
            .thumbnail_dims(tn_dims)
            .natural_dims(natural_dims)
            .kind(kind)
        .corner_badge((!is_video && has_soundpost).then(|| "🔊".to_string()))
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

/// Builds all `0..N` configured [`scry_egui::CardMedia`] slots for `cfg.post` using per-attachment
/// expansion state in `session`.
pub fn configure_egui_post_all_media(
    cfg: EguiPostMediaConfig<'_>,
    session: &crate::model::session::TabSession,
) -> Vec<(usize, CardMedia)> {
    let count = cfg.post.attachment_count();
    if count == 0 {
        return Vec::new();
    }
    (0..count)
        .filter_map(|att_idx| {
            let mode = session.attachment_expansion_mode_at_path(cfg.current_path, att_idx);
            configure_egui_post_attachment_media(
                EguiPostMediaConfig {
                    expansion_mode: mode,
                    ..cfg
                },
                att_idx,
            )
            .map(|cm| (att_idx, cm))
        })
        .collect()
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
            scry_egui::record_tab_private_media(ui.ctx(), tid, key);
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
    show_flag_names: bool,
    palette: &AppPalette,
) {
    let scale = font_scale.clamp(0.5, 3.0);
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
            if show_flag_names {
                let name_label = post
                    .country_name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(code.as_str());
                ui.label(
                    RichText::new(name_label)
                        .size((11.0 * scale).round())
                        .color(palette.text_muted),
                );
            }
            render_extra_flag_badges(
                ui,
                repo,
                is_private,
                post,
                font_scale,
                show_flag_names,
                palette,
            );
        }
        return;
    };
    let flag_key = repo.peek_media(is_private, &f_ref);
    let resp = if let Some(ref key) = flag_key
        && media_store.is_media_available(key.clone())
    {
        if let Some(tid) = tab_id {
            scry_egui::record_tab_private_media(ui.ctx(), tid, key);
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
    if show_flag_names
        && let Some(name_label) = post
            .country_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .or(post.country.as_deref())
    {
        ui.label(
            RichText::new(name_label)
                .size((11.0 * scale).round())
                .color(palette.text_muted),
        );
    }
    render_extra_flag_badges(
        ui,
        repo,
        is_private,
        post,
        font_scale,
        show_flag_names,
        palette,
    );
}

/// Renders cached `16×11` Extra Flag PNG icons immediately after the native country flag.
/// Always skipped in `PrivateTab`s or when the post has no native geo `country_name`.
pub fn render_extra_flag_badges(
    ui: &mut Ui,
    repo: &ChanRepository,
    is_private: bool,
    post: &Post,
    font_scale: f32,
    show_flag_names: bool,
    palette: &AppPalette,
) {
    if is_private || post.extra_flag_regions.is_empty() {
        return;
    }
    let Some(cname) = post.country_name.as_deref().filter(|s| !s.is_empty()) else {
        return;
    };
    let scale = font_scale.clamp(0.5, 3.0);
    let cache_dir = repo.extra_flags_cache_dir();
    for (lvl, seg_name) in post.extra_flag_regions.iter().enumerate() {
        let rendered_img = if let Some(local_p) = crate::model::extra_flags::local_flag_png_path(
            &cache_dir,
            cname,
            &post.extra_flag_regions,
            lvl,
        ) && local_p.is_file()
        {
            let key = scry_core::MediaKey::Disk(local_p);
            let uri = media_key_to_uri(&key);
            ui.add(
                Image::from_uri(uri)
                    .texture_options(trilinear_mipmap_texture_options())
                    .fit_to_exact_size(Vec2::new((16.0 * scale).round(), (11.0 * scale).round()))
                    .corner_radius(CornerRadius::same(1))
                    .sense(Sense::hover()),
            )
            .on_hover_text(seg_name.as_str());
            true
        } else {
            false
        };
        if show_flag_names && (rendered_img || !seg_name.trim().is_empty()) {
            ui.label(
                RichText::new(seg_name.as_str())
                    .size((11.0 * scale).round())
                    .color(palette.text_muted),
            );
        }
    }
}
