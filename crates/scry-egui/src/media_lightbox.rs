//! Shared in-window `MediaLightbox` modal overlay for `scry-egui`.
//!
//! Renders images and GIFs directly from [`MediaStore`] via `file://` and `private://` URIs
//! with zero extra background caches, and provides a clean external-player launch card for videos.

use egui::{
    Align, Align2, Button, Color32, CornerRadius, Direction, Frame, Id, Label, Layout,
    Margin, Order, RichText, ScrollArea, Sense, Stroke, Vec2, vec2,
};
use scry_core::CardMediaTileKind;
use scry_runtime::{
    LightboxStatusTone, MediaLightboxAction, MediaLightboxItem, MediaLightboxState,
    MediaLightboxZoom, MediaStore,
};

use crate::media::{media_key_to_uri, trilinear_mipmap_texture_options};
use crate::theme::AppPalette;

const VIEWPORT_MARGIN: f32 = 24.0;
const MIN_CONTAINER_WIDTH: f32 = 320.0;
const MIN_CONTAINER_HEIGHT: f32 = 240.0;
const CONTAINER_INNER_MARGIN: i8 = 10;
const TOP_BAR_HEIGHT: f32 = 30.0;
const VIDEO_CARD_MAX_WIDTH: f32 = 440.0;

fn status_pill_color(tone: LightboxStatusTone, palette: &AppPalette) -> Color32 {
    match tone {
        LightboxStatusTone::Error => palette.danger,
        LightboxStatusTone::Info => palette.accent,
        LightboxStatusTone::Success => palette.accent_green,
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
    show_media_lightbox_with_scaling(
        ctx,
        state,
        media,
        palette,
        scry_core::ImageScalingMode::default(),
    )
}

pub fn show_media_lightbox_with_scaling(
    ctx: &egui::Context,
    state: &MediaLightboxState,
    media: &MediaStore,
    palette: &AppPalette,
    image_scaling_mode: scry_core::ImageScalingMode,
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
                let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
                let top_bar_h = (ctrl_pt + 18.0).max(TOP_BAR_HEIGHT);
                ui.allocate_ui_with_layout(
                    vec2(inner_w, top_bar_h),
                    Layout::right_to_left(Align::Center),
                    |bar_ui| {
                        bar_ui.spacing_mut().item_spacing.x = 6.0;

                        if crate::icons::egui_toolbar_icon_button(
                            bar_ui,
                            scry_core::IconId::Xmark,
                            ctrl_pt,
                            palette,
                            None,
                            "Close",
                        )
                        .clicked()
                        {
                            action = Some(MediaLightboxAction::Close);
                        }

                        if current_item.is_some() {
                            if crate::icons::egui_toolbar_icon_button(
                                bar_ui,
                                scry_core::IconId::Download,
                                ctrl_pt,
                                palette,
                                None,
                                "Save As…",
                            )
                            .clicked()
                            {
                                action = Some(MediaLightboxAction::SaveAs);
                            }

                            if crate::toolbar::ui_toolbar_button(bar_ui, "Save", palette).clicked()
                            {
                                action = Some(MediaLightboxAction::SaveQuick);
                            }

                            if !is_video {
                                if crate::toolbar::ui_toolbar_button(bar_ui, "+", palette)
                                    .on_hover_text("Zoom in")
                                    .clicked()
                                {
                                    action = Some(MediaLightboxAction::ZoomIn);
                                }

                                let zoom_label = state.zoom.label();
                                if crate::toolbar::ui_toolbar_button_sized(
                                    bar_ui,
                                    &zoom_label,
                                    crate::toolbar::scaled_egui_toolbar_width(56.0, ctrl_pt),
                                    palette,
                                )
                                .on_hover_text("Toggle Fit / 1:1")
                                .clicked()
                                {
                                    action = Some(MediaLightboxAction::ToggleZoom);
                                }

                                if crate::toolbar::ui_toolbar_button(bar_ui, "-", palette)
                                    .on_hover_text("Zoom out")
                                    .clicked()
                                {
                                    action = Some(MediaLightboxAction::ZoomOut);
                                }
                            }
                        }

                        if has_multiple {
                            if crate::icons::egui_toolbar_icon_button(
                                bar_ui,
                                scry_core::IconId::ChevronRight,
                                ctrl_pt,
                                palette,
                                None,
                                "Next",
                            )
                            .clicked()
                            {
                                action = Some(MediaLightboxAction::Next);
                            }
                            if crate::icons::egui_toolbar_icon_button(
                                bar_ui,
                                scry_core::IconId::ChevronLeft,
                                ctrl_pt,
                                palette,
                                None,
                                "Previous",
                            )
                            .clicked()
                            {
                                action = Some(MediaLightboxAction::Prev);
                            }
                        }

                        // Remaining space on the left: counter pill, title, and subtitle.
                        bar_ui.with_layout(Layout::left_to_right(Align::Center), |left_ui| {
                            left_ui.spacing_mut().item_spacing.x = 8.0;

                            if let Some(counter) = state.counter_label() {
                                Frame::NONE
                                    .fill(palette.bg_card)
                                    .stroke(Stroke::new(1.0, palette.border_subtle))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(6, 2))
                                    .show(left_ui, |pill_ui| {
                                        let small_pt = crate::ui_chrome_font_sizes(pill_ui).small;
                                        pill_ui.label(
                                            RichText::new(counter)
                                                .size(small_pt)
                                                .strong()
                                                .color(palette.text_primary),
                                        );
                                    });
                            }

                            if let Some(item) = current_item {
                                let sz = crate::ui_chrome_font_sizes(left_ui);
                                let (body_pt, small_pt) = (sz.body, sz.small);
                                let heading = item.display_title();
                                if !heading.is_empty() {
                                    left_ui.add(
                                        Label::new(
                                            RichText::new(heading)
                                                .size(body_pt)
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
                                                .size(small_pt)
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

                // Main media stage (full height — status pill floats as a zero-shift overlay).
                let avail_stage = ui.available_size();
                let stage_size = vec2(avail_stage.x.max(1.0), avail_stage.y.max(1.0));
                let Some(item) = current_item else {
                    ui.allocate_ui_with_layout(
                        stage_size,
                        Layout::centered_and_justified(Direction::LeftToRight),
                        |stage_ui| {
                            stage_ui.label(
                                RichText::new("No media available.")
                                    .size(ctrl_pt + 1.0)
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
                        show_image_stage(
                            ui,
                            stage_size,
                            state,
                            item,
                            media,
                            palette,
                            image_scaling_mode,
                        );
                    }
                }
            });
        });

    if let Some(status) = state
        .status
        .as_ref()
        .filter(|s| !s.text.trim().is_empty())
    {
        let fg = status_pill_color(status.tone, palette);
        egui::Area::new(Id::unique("scry_media_lightbox_status_pill"))
            .order(Order::Tooltip)
            .interactable(false)
            .fade_in(false)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -28.0))
            .show(ctx, |ui| {
                let small_pt = crate::theme::ui_chrome_font_sizes(ui).small;
                Frame::NONE
                    .fill(palette.bg_card)
                    .stroke(Stroke::new(1.0, palette.border_color))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 6))
                    .show(ui, |s_ui| {
                        s_ui.set_max_width(560.0);
                        s_ui.add(
                            Label::new(RichText::new(&status.text).size(small_pt).color(fg)).wrap(),
                        );
                    });
            });
    }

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
    let title_text = item.video_display_title();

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
                                let badge_fg = crate::theme::contrast_text_on_color(
                                    palette,
                                    palette.accent,
                                );
                                badge_ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    let small_pt = crate::ui_chrome_font_sizes(ui).small;
                                    crate::icons::egui_icon(
                                        ui,
                                        scry_core::IconId::Play,
                                        small_pt,
                                        badge_fg,
                                    );
                                    ui.label(
                                        RichText::new("VIDEO")
                                            .size(small_pt)
                                            .strong()
                                            .color(badge_fg),
                                    );
                                });
                            });

                        let sz = crate::ui_chrome_font_sizes(col_ui);
                        let (body_pt, ctrl_pt, small_pt, title_pt) =
                            (sz.body, sz.control, sz.small, sz.title);
                        col_ui.add(
                            Label::new(
                                RichText::new(title_text)
                                    .size(title_pt)
                                    .strong()
                                    .color(palette.text_primary),
                            )
                            .wrap(),
                        );

                        if !item.subtitle.trim().is_empty() {
                            col_ui.add(
                                Label::new(
                                    RichText::new(&item.subtitle)
                                        .size(ctrl_pt)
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
                                        .size(small_pt)
                                        .color(palette.text_muted),
                                )
                                .wrap(),
                            );
                        }

                        col_ui.add_space(4.0);
                        let prev_widgets = col_ui.visuals().widgets.clone();
                        {
                            let w = &mut col_ui.visuals_mut().widgets;
                            let idle_fg =
                                crate::theme::contrast_text_on_color(palette, palette.accent);
                            let hover_fg = crate::theme::contrast_text_on_color(
                                palette,
                                palette.accent_hover,
                            );
                            w.inactive.weak_bg_fill = palette.accent;
                            w.inactive.bg_fill = palette.accent;
                            w.inactive.bg_stroke = Stroke::new(1.0, palette.accent);
                            w.inactive.fg_stroke.color = idle_fg;
                            w.hovered.weak_bg_fill = palette.accent_hover;
                            w.hovered.bg_fill = palette.accent_hover;
                            w.hovered.bg_stroke = Stroke::new(1.0, palette.accent_hover);
                            w.hovered.fg_stroke.color = hover_fg;
                            w.active.weak_bg_fill = palette.accent_hover;
                            w.active.bg_fill = palette.accent_hover;
                            w.active.bg_stroke = Stroke::new(1.0, palette.accent_hover);
                            w.active.fg_stroke.color = hover_fg;
                        }
                        let btn = Button::new(RichText::new("Open in Media Player").size(body_pt))
                            .corner_radius(CornerRadius::same(6));
                        let btn_w = (200.0 * (body_pt / 13.0).max(1.0)).round();
                        let btn_h = (body_pt + 19.0).max(32.0);
                        if col_ui.add_sized(vec2(btn_w, btn_h), btn).clicked() {
                            open_clicked = true;
                        }
                        col_ui.visuals_mut().widgets = prev_widgets;
                    });
                });
        },
    );

    open_clicked
}

fn show_zoomable_stage(
    ui: &mut egui::Ui,
    stage_size: Vec2,
    state: &MediaLightboxState,
    target_size: Vec2,
    render_content: impl FnOnce(&mut egui::Ui),
) {
    match state.zoom {
        MediaLightboxZoom::Fit => {
            ui.allocate_ui_with_layout(
                stage_size,
                Layout::centered_and_justified(Direction::LeftToRight),
                render_content,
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
                    scroll_ui.vertical_centered(render_content);
                });
        }
    }
}

fn show_image_stage(
    ui: &mut egui::Ui,
    stage_size: Vec2,
    state: &MediaLightboxState,
    item: &MediaLightboxItem,
    media: &MediaStore,
    palette: &AppPalette,
    image_scaling_mode: scry_core::ImageScalingMode,
) {
    let Some(display_key) = item.resolve_display_key(media) else {
        ui.allocate_ui_with_layout(
            stage_size,
            Layout::centered_and_justified(Direction::LeftToRight),
            |stage_ui| {
                let body_pt = crate::ui_chrome_font_sizes(stage_ui).body;
                stage_ui.label(
                    RichText::new("Loading media...")
                        .size(body_pt)
                        .color(palette.text_muted),
                );
            },
        );
        return;
    };

    let is_streamed_gif = item.kind == CardMediaTileKind::Gif
        && MediaLightboxItem::is_key_ready(&item.media_key, media);
    let fallback_uri = item
        .fallback_thumbnail
        .as_ref()
        .filter(|k| MediaLightboxItem::is_key_ready(k, media))
        .map(media_key_to_uri);

    if is_streamed_gif {
        let dims = item.resolve_natural_dims(media).unwrap_or((
            stage_size.x.round().max(1.0) as u32,
            stage_size.y.round().max(1.0) as u32,
        ));
        let (target_w, target_h) =
            state.zoom.display_size(dims, (stage_size.x, stage_size.y), false);
        let target_size = vec2(target_w, target_h);
        show_zoomable_stage(ui, stage_size, state, target_size, |target_ui| {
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
        });
        return;
    }

    let Some(dims) = item.resolve_natural_dims(media) else {
        // Unknown natural dimensions: preserve true aspect ratio via egui's shrink_to_fit.
        let uri = media_key_to_uri(display_key);
        let img = egui::Image::new(uri).texture_options(trilinear_mipmap_texture_options());
        show_zoomable_stage(ui, stage_size, state, stage_size, |target_ui| {
            target_ui.add(img.max_size(stage_size).shrink_to_fit());
        });
        return;
    };

    let (target_w, target_h) =
        state.zoom.display_size(dims, (stage_size.x, stage_size.y), false);
    let target_size = vec2(target_w, target_h);
    show_zoomable_stage(ui, stage_size, state, target_size, |target_ui| {
        let _ = crate::media::render_static_media_with_scaling(
            target_ui,
            Id::unique(("scry_media_lightbox_static", state.index)),
            media,
            display_key,
            fallback_uri.as_deref(),
            target_size,
            CornerRadius::ZERO,
            trilinear_mipmap_texture_options(),
            image_scaling_mode,
            palette,
            false,
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::MediaKey;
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
                source_item_key: None,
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
                source_item_key: None,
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
                source_item_key: None,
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
            status: Some(scry_runtime::LightboxStatus::success("Saved to Downloads")),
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
                status: None,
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
            status: None,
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

    #[test]
    fn test_media_lightbox_status_pill_causes_zero_image_zoom_shift() {
        use std::sync::Arc;

        let ctx = egui::Context::default();
        let media = MediaStore::new();
        let mut png_bytes = Vec::new();
        let img = image::RgbaImage::from_pixel(1600, 1200, image::Rgba([80, 160, 220, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .expect("encode png");
        let img_key = MediaKey::ephemeral("lightbox_zero_shift/full.png");
        if let MediaKey::Ephemeral(ref k) = img_key {
            media
                .private_bytes()
                .write()
                .expect("write private_bytes")
                .insert(k.clone(), Arc::from(png_bytes));
        }
        let item = MediaLightboxItem {
            media_key: img_key,
            fallback_thumbnail: None,
            kind: CardMediaTileKind::Image,
            title: "Sample".to_string(),
            subtitle: "1600x1200".to_string(),
            suggested_filename: "sample.png".to_string(),
            external_url: None,
            natural_dims: Some((1600, 1200)),
            original_fetcher: None,
            source_item_key: None,
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let extract_textured_rect = |shapes: &[egui::epaint::ClippedShape]| -> Option<egui::Rect> {
            shapes.iter().find_map(|cs| match &cs.shape {
                egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                    Some(m.calc_bounds())
                }
                _ => None,
            })
        };

        let with_status = MediaLightboxState {
            is_open: true,
            window_id: None,
            items: vec![item],
            index: 0,
            zoom: MediaLightboxZoom::Fit,
            is_private: false,
            status: Some(scry_runtime::LightboxStatus {
                text: "Loading full image...".to_string(),
                tone: LightboxStatusTone::Info,
            }),
            ..Default::default()
        };
        let without_status = MediaLightboxState {
            status: None,
            ..with_status.clone()
        };

        // Prime texture loader + measure with status pill active.
        let mut rect_with = None;
        for _ in 0..2 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let _ = show_media_lightbox(ui.ctx(), &with_status, &media, &DARK_PALETTE);
                },
            );
            out.textures_delta.clear();
            rect_with = extract_textured_rect(&out.shapes);
        }
        let mut out_without = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = show_media_lightbox(ui.ctx(), &without_status, &media, &DARK_PALETTE);
            },
        );
        out_without.textures_delta.clear();
        let rect_without = extract_textured_rect(&out_without.shapes);
        assert_eq!(
            rect_with, rect_without,
            "Floating lightbox status pill must not shift or resize Fit-mode image geometry"
        );
    }
}
