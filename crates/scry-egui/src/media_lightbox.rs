//! Shared in-window `MediaLightbox` modal overlay for `scry-egui`.
//!
//! Renders images and GIFs directly from [`MediaStore`] via `file://` and `private://` URIs
//! with zero extra background caches, and provides a clean external-player launch card for videos.

use egui::{
    Align, Align2, Button, Color32, CornerRadius, Direction, Frame, Id, Image, Label, Layout,
    Margin, Order, RichText, ScrollArea, Sense, Stroke, Vec2, vec2,
};
use scry_core::{CardMediaTileKind, MediaKey};
use scry_runtime::{MediaLightboxAction, MediaLightboxState, MediaLightboxZoom, MediaStore};

use crate::media::{media_key_to_uri, trilinear_mipmap_texture_options};
use crate::theme::AppPalette;

const VIEWPORT_MARGIN: f32 = 24.0;
const MIN_CONTAINER_WIDTH: f32 = 320.0;
const MIN_CONTAINER_HEIGHT: f32 = 240.0;
const CONTAINER_INNER_MARGIN: i8 = 10;
const TOP_BAR_HEIGHT: f32 = 30.0;
const VIDEO_CARD_MAX_WIDTH: f32 = 440.0;

fn status_pill_color(message: &str, palette: &AppPalette) -> Color32 {
    let lower = message.to_ascii_lowercase();
    if lower.contains("fail") || lower.contains("error") || lower.contains("unable") {
        palette.danger
    } else {
        palette.accent_green
    }
}

/// Renders the shared in-window `MediaLightbox` overlay and dimmed full-viewport backdrop.
///
/// Returns a [`MediaLightboxAction`] when the user clicks the backdrop, top-bar controls,
/// or the external video player button.
pub fn show_media_lightbox(
    ctx: &egui::Context,
    state: &MediaLightboxState,
    media: &MediaStore,
    palette: &AppPalette,
) -> Option<MediaLightboxAction> {
    if !state.is_open {
        return None;
    }

    let viewport_rect = ctx.content_rect();
    let mut action: Option<MediaLightboxAction> = None;

    egui::Area::new(Id::unique("scry_media_lightbox_backdrop"))
        .order(Order::Foreground)
        .fade_in(false)
        .fixed_pos(viewport_rect.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(viewport_rect.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(208));
            if resp.clicked() {
                action = Some(MediaLightboxAction::Close);
            }
        });

    let outer_w = (viewport_rect.width() - VIEWPORT_MARGIN * 2.0)
        .max(viewport_rect.width().min(MIN_CONTAINER_WIDTH))
        .max(1.0);
    let outer_h = (viewport_rect.height() - VIEWPORT_MARGIN * 2.0)
        .max(viewport_rect.height().min(MIN_CONTAINER_HEIGHT))
        .max(1.0);
    let margin_px = f32::from(CONTAINER_INNER_MARGIN) * 2.0;
    let inner_w = (outer_w - margin_px).max(1.0);
    let inner_h = (outer_h - margin_px).max(1.0);

    let container_frame = Frame::NONE
        .fill(palette.bg_surface)
        .stroke(Stroke::new(1.0, palette.border_color))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(CONTAINER_INNER_MARGIN));

    let current_item = state.current_item();
    let is_video = current_item.is_some_and(|it| it.kind == CardMediaTileKind::Video);
    let has_multiple = state.len() > 1;

    egui::Area::new(Id::unique("scry_media_lightbox_container"))
        .order(Order::Foreground)
        .fade_in(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            container_frame.show(ui, |ui| {
                ui.set_min_size(vec2(inner_w, inner_h));
                ui.set_max_size(vec2(inner_w, inner_h));

                // Top bar: lay out fixed right-side controls first so long titles never clip them.
                ui.allocate_ui_with_layout(
                    vec2(inner_w, TOP_BAR_HEIGHT),
                    Layout::right_to_left(Align::Center),
                    |bar_ui| {
                        bar_ui.spacing_mut().item_spacing.x = 6.0;

                        if bar_ui
                            .add(Button::new(
                                RichText::new("✕").size(13.0).color(palette.text_primary),
                            ))
                            .on_hover_text("Close")
                            .clicked()
                        {
                            action = Some(MediaLightboxAction::Close);
                        }

                        if bar_ui
                            .add_enabled(
                                current_item.is_some(),
                                Button::new(
                                    RichText::new("💾").size(13.0).color(palette.text_primary),
                                ),
                            )
                            .on_hover_text("Save As")
                            .clicked()
                        {
                            action = Some(MediaLightboxAction::SaveAs);
                        }

                        if bar_ui
                            .add_enabled(
                                current_item.is_some(),
                                Button::new(
                                    RichText::new("Save").size(12.0).color(palette.text_primary),
                                ),
                            )
                            .clicked()
                        {
                            action = Some(MediaLightboxAction::SaveQuick);
                        }

                        if !is_video {
                            if bar_ui
                                .add_enabled(
                                    current_item.is_some(),
                                    Button::new(
                                        RichText::new("+").size(13.0).color(palette.text_primary),
                                    ),
                                )
                                .on_hover_text("Zoom in")
                                .clicked()
                            {
                                action = Some(MediaLightboxAction::ZoomIn);
                            }

                            let zoom_label = state.zoom.label();
                            if bar_ui
                                .add_enabled(
                                    current_item.is_some(),
                                    Button::new(
                                        RichText::new(zoom_label)
                                            .size(12.0)
                                            .color(palette.text_primary),
                                    ),
                                )
                                .on_hover_text("Toggle Fit / 1:1")
                                .clicked()
                            {
                                action = Some(MediaLightboxAction::ToggleZoom);
                            }

                            if bar_ui
                                .add_enabled(
                                    current_item.is_some(),
                                    Button::new(
                                        RichText::new("-").size(13.0).color(palette.text_primary),
                                    ),
                                )
                                .on_hover_text("Zoom out")
                                .clicked()
                            {
                                action = Some(MediaLightboxAction::ZoomOut);
                            }
                        }

                        if bar_ui
                            .add_enabled(
                                has_multiple,
                                Button::new(
                                    RichText::new("Next").size(12.0).color(palette.text_primary),
                                ),
                            )
                            .clicked()
                        {
                            action = Some(MediaLightboxAction::Next);
                        }

                        if bar_ui
                            .add_enabled(
                                has_multiple,
                                Button::new(
                                    RichText::new("Prev").size(12.0).color(palette.text_primary),
                                ),
                            )
                            .clicked()
                        {
                            action = Some(MediaLightboxAction::Prev);
                        }

                        if let Some(status) = state
                            .status_message
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                        {
                            let fg = status_pill_color(status, palette);
                            let [r, g, b, _] = fg.to_srgba_unmultiplied();
                            let bg = Color32::from_rgba_unmultiplied(r, g, b, 34);
                            Frame::NONE
                                .fill(bg)
                                .stroke(Stroke::new(1.0, fg))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(6, 2))
                                .show(bar_ui, |pill_ui| {
                                    pill_ui.add(
                                        Label::new(RichText::new(status).size(11.5).color(fg))
                                            .truncate(),
                                    );
                                });
                        }

                        // Remaining space on the left: counter pill, title, and subtitle.
                        bar_ui.with_layout(Layout::left_to_right(Align::Center), |left_ui| {
                            left_ui.spacing_mut().item_spacing.x = 8.0;

                            if !state.is_empty() {
                                let display_idx = state.index.saturating_add(1).min(state.len());
                                let counter = format!("{display_idx} / {}", state.len());
                                Frame::NONE
                                    .fill(palette.bg_card)
                                    .stroke(Stroke::new(1.0, palette.border_subtle))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(6, 2))
                                    .show(left_ui, |pill_ui| {
                                        pill_ui.label(
                                            RichText::new(counter)
                                                .size(11.5)
                                                .strong()
                                                .color(palette.text_primary),
                                        );
                                    });
                            }

                            if let Some(item) = current_item {
                                let heading = if !item.title.trim().is_empty() {
                                    item.title.as_str()
                                } else {
                                    item.suggested_filename.as_str()
                                };
                                if !heading.is_empty() {
                                    left_ui.add(
                                        Label::new(
                                            RichText::new(heading)
                                                .size(13.0)
                                                .strong()
                                                .color(palette.text_primary),
                                        )
                                        .truncate(),
                                    );
                                }
                                if !item.subtitle.trim().is_empty() {
                                    left_ui.add(
                                        Label::new(
                                            RichText::new(&item.subtitle)
                                                .size(11.5)
                                                .color(palette.text_muted),
                                        )
                                        .truncate(),
                                    );
                                }
                            }
                        });
                    },
                );

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);

                // Main media stage.
                let stage_size = ui.available_size().max(vec2(1.0, 1.0));
                let Some(item) = current_item else {
                    ui.allocate_ui_with_layout(
                        stage_size,
                        Layout::centered_and_justified(Direction::LeftToRight),
                        |stage_ui| {
                            stage_ui.label(
                                RichText::new("No media available.")
                                    .size(13.0)
                                    .color(palette.text_muted),
                            );
                        },
                    );
                    return;
                };

                match item.kind {
                    CardMediaTileKind::Video => {
                        let video_clicked = show_video_stage(ui, stage_size, item, palette);
                        if video_clicked {
                            action = Some(MediaLightboxAction::OpenExternalVideo);
                        }
                    }
                    CardMediaTileKind::Image | CardMediaTileKind::Gif => {
                        let stage_rect = ui.available_rect_before_wrap();
                        if action.is_none() {
                            let (wheel_y, ctrl_held, pointer_in_stage) = ui.ctx().input(|i| {
                                let in_stage = i
                                    .pointer
                                    .hover_pos()
                                    .is_some_and(|p| stage_rect.contains(p));
                                let single_frame_wheel_y: f32 = i
                                    .events
                                    .iter()
                                    .filter_map(|e| match e {
                                        egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                                        _ => None,
                                    })
                                    .sum();
                                (
                                    single_frame_wheel_y,
                                    i.modifiers.ctrl || i.modifiers.command,
                                    in_stage,
                                )
                            });
                            if pointer_in_stage
                                && wheel_y.abs() > 0.0
                                && (matches!(state.zoom, MediaLightboxZoom::Fit) || ctrl_held)
                            {
                                action = Some(if wheel_y > 0.0 {
                                    MediaLightboxAction::ZoomIn
                                } else {
                                    MediaLightboxAction::ZoomOut
                                });
                            }
                        }
                        show_image_stage(ui, stage_size, state, item, media, palette);
                    }
                }
            });
        });

    action
}

fn show_video_stage(
    ui: &mut egui::Ui,
    stage_size: Vec2,
    item: &scry_runtime::MediaLightboxItem,
    palette: &AppPalette,
) -> bool {
    let mut open_clicked = false;
    let card_w = (stage_size.x - 32.0).clamp(220.0, VIDEO_CARD_MAX_WIDTH);
    let title_text = if !item.title.trim().is_empty() {
        item.title.as_str()
    } else if !item.suggested_filename.trim().is_empty() {
        item.suggested_filename.as_str()
    } else {
        "Video attachment"
    };

    ui.allocate_ui_with_layout(
        stage_size,
        Layout::centered_and_justified(Direction::TopDown),
        |stage_ui| {
            Frame::NONE
                .fill(palette.bg_card)
                .stroke(Stroke::new(1.0, palette.border_color))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(20))
                .show(stage_ui, |card_ui| {
                    card_ui.set_max_width(card_w);
                    card_ui.vertical_centered(|col_ui| {
                        col_ui.spacing_mut().item_spacing.y = 10.0;

                        Frame::NONE
                            .fill(palette.accent)
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(col_ui, |badge_ui| {
                                badge_ui.label(
                                    RichText::new("▶ VIDEO")
                                        .size(11.5)
                                        .strong()
                                        .color(crate::theme::contrast_text_on_color(
                                            palette,
                                            palette.accent,
                                        )),
                                );
                            });

                        col_ui.add(
                            Label::new(
                                RichText::new(title_text)
                                    .size(14.0)
                                    .strong()
                                    .color(palette.text_primary),
                            )
                            .wrap(),
                        );

                        if !item.subtitle.trim().is_empty() {
                            col_ui.add(
                                Label::new(
                                    RichText::new(&item.subtitle)
                                        .size(12.0)
                                        .color(palette.text_secondary),
                                )
                                .wrap(),
                            );
                        }

                        if !item.suggested_filename.trim().is_empty()
                            && item.suggested_filename != title_text
                        {
                            col_ui.add(
                                Label::new(
                                    RichText::new(&item.suggested_filename)
                                        .size(11.5)
                                        .color(palette.text_muted),
                                )
                                .wrap(),
                            );
                        }

                        col_ui.add_space(4.0);
                        let btn = Button::new(
                            RichText::new("Open in Media Player")
                                .size(13.0)
                                .strong()
                                .color(crate::theme::contrast_text_on_color(
                                    palette,
                                    palette.accent,
                                )),
                        )
                        .fill(palette.accent)
                        .corner_radius(CornerRadius::same(6));
                        if col_ui.add_sized(vec2(200.0, 32.0), btn).clicked() {
                            open_clicked = true;
                        }
                    });
                });
        },
    );

    open_clicked
}

fn is_lightbox_key_ready(key: &MediaKey, media: &MediaStore) -> bool {
    match key {
        MediaKey::Disk(p) => p.is_file(),
        MediaKey::Ephemeral(_) => media.has_private_bytes(key),
    }
}

fn resolve_display_key<'a>(
    item: &'a scry_runtime::MediaLightboxItem,
    media: &MediaStore,
) -> Option<&'a MediaKey> {
    if is_lightbox_key_ready(&item.media_key, media) {
        Some(&item.media_key)
    } else {
        item.fallback_thumbnail
            .as_ref()
            .filter(|k| is_lightbox_key_ready(k, media))
    }
}

fn show_image_stage(
    ui: &mut egui::Ui,
    stage_size: Vec2,
    state: &MediaLightboxState,
    item: &scry_runtime::MediaLightboxItem,
    media: &MediaStore,
    palette: &AppPalette,
) {
    let Some(display_key) = resolve_display_key(item, media) else {
        ui.allocate_ui_with_layout(
            stage_size,
            Layout::centered_and_justified(Direction::LeftToRight),
            |stage_ui| {
                stage_ui.label(
                    RichText::new("Loading media...")
                        .size(13.0)
                        .color(palette.text_muted),
                );
            },
        );
        return;
    };

    let is_streamed_gif =
        item.kind == CardMediaTileKind::Gif && is_lightbox_key_ready(&item.media_key, media);
    let fallback_uri = item
        .fallback_thumbnail
        .as_ref()
        .filter(|k| is_lightbox_key_ready(k, media))
        .map(media_key_to_uri);

    if is_streamed_gif {
        let (nat_w, nat_h) = media
            .resolve_full_dimensions(item.media_key.clone())
            .or(item.natural_dims)
            .unwrap_or((
                stage_size.x.round().max(1.0) as u32,
                stage_size.y.round().max(1.0) as u32,
            ));
        let nat_w_f = (nat_w.max(1)) as f32;
        let nat_h_f = (nat_h.max(1)) as f32;
        let target_size = match state.zoom {
            MediaLightboxZoom::Fit => {
                let scale = (stage_size.x / nat_w_f)
                    .min(stage_size.y / nat_h_f)
                    .clamp(0.05, 1.0);
                vec2((nat_w_f * scale).max(1.0), (nat_h_f * scale).max(1.0))
            }
            MediaLightboxZoom::Actual | MediaLightboxZoom::Custom(_) => {
                let scale = state.zoom.scale_factor().unwrap_or(1.0);
                vec2((nat_w_f * scale).max(1.0), (nat_h_f * scale).max(1.0))
            }
        };
        let render_gif = |target_ui: &mut egui::Ui| {
            let _ = crate::media::render_streamed_gif_media(
                target_ui,
                Id::unique(("scry_media_lightbox_gif", state.index)),
                media,
                None,
                &item.media_key,
                fallback_uri.as_deref(),
                target_size,
                CornerRadius::ZERO,
                trilinear_mipmap_texture_options(),
                palette,
                false,
            );
        };
        match state.zoom {
            MediaLightboxZoom::Fit => {
                ui.allocate_ui_with_layout(
                    stage_size,
                    Layout::centered_and_justified(Direction::LeftToRight),
                    render_gif,
                );
            }
            MediaLightboxZoom::Actual | MediaLightboxZoom::Custom(_) => {
                ScrollArea::both()
                    .id_salt(("scry_media_lightbox_scroll", state.index))
                    .auto_shrink([false, false])
                    .max_width(stage_size.x)
                    .max_height(stage_size.y)
                    .show(ui, |scroll_ui| {
                        if target_size.y < stage_size.y {
                            scroll_ui.add_space((stage_size.y - target_size.y) * 0.5);
                        }
                        scroll_ui.vertical_centered(render_gif);
                    });
            }
        }
        return;
    }

    let uri = media_key_to_uri(display_key);
    let image = Image::new(uri).texture_options(trilinear_mipmap_texture_options());

    match state.zoom {
        MediaLightboxZoom::Fit => {
            ui.allocate_ui_with_layout(
                stage_size,
                Layout::centered_and_justified(Direction::LeftToRight),
                |stage_ui| {
                    stage_ui.add(image.max_size(stage_size).shrink_to_fit());
                },
            );
        }
        MediaLightboxZoom::Actual | MediaLightboxZoom::Custom(_) => {
            let scale = state.zoom.scale_factor().unwrap_or(1.0);
            let (nat_w, nat_h) = media
                .resolve_full_dimensions(item.media_key.clone())
                .or(item.natural_dims)
                .or_else(|| {
                    item.fallback_thumbnail
                        .as_ref()
                        .and_then(|k| media.resolve_full_dimensions(k.clone()))
                })
                .unwrap_or((
                    stage_size.x.round().max(1.0) as u32,
                    stage_size.y.round().max(1.0) as u32,
                ));
            let target_size = vec2(
                ((nat_w.max(1) as f32) * scale).max(1.0),
                ((nat_h.max(1) as f32) * scale).max(1.0),
            );

            ScrollArea::both()
                .id_salt(("scry_media_lightbox_scroll", state.index))
                .auto_shrink([false, false])
                .max_width(stage_size.x)
                .max_height(stage_size.y)
                .show(ui, |scroll_ui| {
                    if target_size.y < stage_size.y {
                        scroll_ui.add_space((stage_size.y - target_size.y) * 0.5);
                    }
                    scroll_ui.vertical_centered(|center_ui| {
                        center_ui.add(image.fit_to_exact_size(target_size));
                    });
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::install_scry_image_loaders;
    use crate::theme::DARK_PALETTE;
    use image::{ImageFormat, Rgba, RgbaImage};
    use scry_runtime::MediaLightboxItem;
    use std::io::Cursor;

    fn sample_png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(
            width,
            height,
            Rgba([80, 140, 220, 255]),
        ))
        .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .expect("encode png");
        buf
    }

    #[test]
    fn test_media_lightbox_headless_image_zoom_and_video_render() {
        let ctx = egui::Context::default();
        let media = MediaStore::default();
        install_scry_image_loaders(&ctx, media.private_bytes().clone());

        let img_key = MediaKey::ephemeral("lightbox_test/sample.png");
        media.store_private_bytes(&img_key, sample_png_bytes(64, 48));

        let thumb_key = MediaKey::ephemeral("lightbox_test/thumb.png");
        media.store_private_bytes(&thumb_key, sample_png_bytes(16, 12));

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0));
        let items = vec![
            MediaLightboxItem {
                media_key: img_key,
                fallback_thumbnail: Some(thumb_key.clone()),
                kind: CardMediaTileKind::Image,
                title: "Sample Image".to_string(),
                subtitle: "64x48 PNG".to_string(),
                suggested_filename: "sample.png".to_string(),
                external_url: None,
                natural_dims: Some((64, 48)),
                original_fetcher: None,
            },
            MediaLightboxItem {
                media_key: MediaKey::ephemeral("lightbox_test/missing_full.png"),
                fallback_thumbnail: Some(thumb_key),
                kind: CardMediaTileKind::Gif,
                title: "Fallback GIF".to_string(),
                subtitle: "Loading full".to_string(),
                suggested_filename: "fallback.gif".to_string(),
                external_url: None,
                natural_dims: Some((320, 240)),
                original_fetcher: None,
            },
            MediaLightboxItem {
                media_key: MediaKey::ephemeral("lightbox_test/clip.webm"),
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Video,
                title: "Demo Clip".to_string(),
                subtitle: "0:12 WebM".to_string(),
                suggested_filename: "clip.webm".to_string(),
                external_url: Some("https://example.com/clip.webm".to_string()),
                natural_dims: Some((1280, 720)),
                original_fetcher: None,
            },
        ];

        // 1. Image in Fit mode with status pill
        let fit_state = MediaLightboxState {
            is_open: true,
            window_id: None,
            items: items.clone(),
            index: 0,
            zoom: MediaLightboxZoom::Fit,
            is_private: true,
            status_message: Some("Saved to Downloads".to_string()),
            ..Default::default()
        };
        let mut fit_action = None;
        let mut out_fit = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                fit_action = show_media_lightbox(ui.ctx(), &fit_state, &media, &DARK_PALETTE);
            },
        );
        out_fit.textures_delta.clear();
        assert!(fit_action.is_none());
        assert!(!out_fit.shapes.is_empty());

        // 2. Image in Actual (1:1) and Custom(150) zoom modes
        for zoom in [MediaLightboxZoom::Actual, MediaLightboxZoom::Custom(150)] {
            let zoom_state = MediaLightboxState {
                is_open: true,
                window_id: None,
                items: items.clone(),
                index: 1,
                zoom,
                is_private: false,
                status_message: None,
                ..Default::default()
            };
            let mut zoom_action = None;
            let mut out_zoom = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    zoom_action =
                        show_media_lightbox(ui.ctx(), &zoom_state, &media, &DARK_PALETTE);
                },
            );
            out_zoom.textures_delta.clear();
            assert!(zoom_action.is_none());
            assert!(!out_zoom.shapes.is_empty());
        }

        // 3. Video slide card
        let video_state = MediaLightboxState {
            is_open: true,
            window_id: None,
            items,
            index: 2,
            zoom: MediaLightboxZoom::Fit,
            is_private: false,
            status_message: None,
            ..Default::default()
        };
        let mut video_action = None;
        let mut out_video = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                video_action = show_media_lightbox(ui.ctx(), &video_state, &media, &DARK_PALETTE);
            },
        );
        out_video.textures_delta.clear();
        assert!(video_action.is_none());
        assert!(!out_video.shapes.is_empty());
    }
}
