//! Native Iced full-viewport `MediaLightbox` modal overlay for inspecting images,
//! animated GIFs, and launching videos in an external player.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::text::Wrapping;
use iced::widget::{
    Space, Stack, button, column, container, image, mouse_area, opaque, row, scrollable, text,
};
use iced::{Alignment, Border, Color, ContentFit, Element, Length, Padding, Shadow, Vector, Widget};
use scry_core::CardMediaTileKind;
use scry_runtime::{MediaLightboxAction, MediaLightboxItem, MediaLightboxState};

use crate::media::{MediaCache, handle_pixel_dimensions};
use crate::shell::ShellMessage;
use crate::theme::AppPalette;
use crate::toolbar::{toolbar_button_style, toolbar_pill};

/// Renders the full-viewport `MediaLightbox` overlay over a dimmed backdrop.
///
/// Resolves image and animated GIF handles directly from `media` (`MediaCache`) without
/// allocating any secondary caches.
pub fn view_media_lightbox<'a>(
    state: &'a MediaLightboxState,
    media: &'a MediaCache,
    theme: AppPalette,
    on_action: impl Fn(MediaLightboxAction) -> ShellMessage + Copy + 'a,
) -> Element<'a, ShellMessage> {
    let p = theme;

    let backdrop = mouse_area(
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| container::Style {
                background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.82).into()),
                ..Default::default()
            }),
    )
    .on_press(on_action(MediaLightboxAction::Close))
    .boxed();

    let top_bar = opaque(build_top_bar(state, &p, on_action)).boxed();
    let viewport = build_viewport(state, media, &p, on_action);

    let mut layout_col = column![top_bar, viewport]
        .spacing(0)
        .width(Length::Fill)
        .height(Length::Fill);

    if let Some(status_msg) = state.status_message.as_deref()
        && !status_msg.trim().is_empty()
    {
        layout_col = layout_col.push(opaque(build_status_bar(status_msg, &p)).boxed());
    }

    let foreground = container(layout_col)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed();

    Stack::with_children(vec![backdrop, foreground])
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn build_top_bar<'a>(
    state: &'a MediaLightboxState,
    palette: &AppPalette,
    on_action: impl Fn(MediaLightboxAction) -> ShellMessage + Copy + 'a,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    let current = state.current_item();

    let mut left = row![].spacing(10).align_y(Alignment::Center);
    if !state.is_empty() {
        let counter = format!(
            "{} / {}",
            state.index.saturating_add(1).min(state.len()),
            state.len()
        );
        left = left.push(toolbar_pill(counter, &p));
    }

    if let Some(item) = current {
        let display_title = if !item.title.trim().is_empty() {
            item.title.as_str()
        } else {
            item.suggested_filename.as_str()
        };

        let mut meta_col = column![].spacing(2).width(Length::Fill);
        if !display_title.is_empty() {
            meta_col = meta_col.push(
                text(display_title)
                    .size(13)
                    .wrapping(Wrapping::None)
                    .color(p.text_primary)
                    .boxed(),
            );
        }
        if !item.subtitle.trim().is_empty() {
            meta_col = meta_col.push(
                text(item.subtitle.as_str())
                    .size(11)
                    .wrapping(Wrapping::None)
                    .color(p.text_secondary)
                    .boxed(),
            );
        }
        left = left.push(container(meta_col).width(Length::Fill).clip(true).boxed());
    } else {
        left = left.push(Space::new().width(Length::Fill).boxed());
    }

    let mut controls = row![].spacing(6).align_y(Alignment::Center);

    if state.len() > 1 {
        controls = controls.push(lightbox_bar_button(
            "Prev",
            &p,
            on_action(MediaLightboxAction::Prev),
        ));
        controls = controls.push(lightbox_bar_button(
            "Next",
            &p,
            on_action(MediaLightboxAction::Next),
        ));
    }

    if let Some(item) = current {
        if item.kind != CardMediaTileKind::Video {
            controls = controls.push(lightbox_bar_button(
                "-",
                &p,
                on_action(MediaLightboxAction::ZoomOut),
            ));
            controls = controls.push(lightbox_bar_button(
                state.zoom.label(),
                &p,
                on_action(MediaLightboxAction::ToggleZoom),
            ));
            controls = controls.push(lightbox_bar_button(
                "+",
                &p,
                on_action(MediaLightboxAction::ZoomIn),
            ));
        }

        controls = controls.push(lightbox_bar_button(
            "Save",
            &p,
            on_action(MediaLightboxAction::SaveQuick),
        ));
        controls = controls.push(lightbox_bar_button(
            "💾",
            &p,
            on_action(MediaLightboxAction::SaveAs),
        ));
    }

    controls = controls.push(lightbox_bar_button(
        "✕",
        &p,
        on_action(MediaLightboxAction::Close),
    ));

    let bar_row = row![left.width(Length::Fill), controls]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Length::Fill);

    container(bar_row)
        .width(Length::Fill)
        .padding([8, 14])
        .style(move |_theme| container::Style {
            background: Some(p.bg_surface.into()),
            border: Border {
                color: p.border_subtle,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

fn build_viewport<'a>(
    state: &'a MediaLightboxState,
    media: &'a MediaCache,
    palette: &AppPalette,
    on_action: impl Fn(MediaLightboxAction) -> ShellMessage + Copy + 'a,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    let Some(item) = state.current_item() else {
        let empty_card = opaque(build_centered_card(
            column![
                text("No media selected.")
                    .size(14)
                    .color(p.text_secondary)
                    .wrapping(Wrapping::WordOrGlyph),
                lightbox_bar_button("Close", &p, on_action(MediaLightboxAction::Close)),
            ]
            .spacing(12)
            .align_x(Alignment::Center)
            .boxed(),
            &p,
        ));
        return container(empty_card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .padding(24)
            .boxed();
    };

    if item.kind == CardMediaTileKind::Video {
        return build_video_viewport(item, &p, on_action);
    }

    let Some(handle) = resolve_lightbox_handle(item, media) else {
        let placeholder_card = opaque(build_centered_card(
            column![
                text("Media not yet loaded.")
                    .size(14)
                    .color(p.text_secondary)
                    .wrapping(Wrapping::WordOrGlyph),
            ]
            .spacing(8)
            .align_x(Alignment::Center)
            .boxed(),
            &p,
        ));
        return container(placeholder_card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .padding(24)
            .boxed();
    };

    if let Some(scale) = state.zoom.scale_factor()
        && let Some((nat_w, nat_h)) = resolve_natural_dimensions(item, media, &handle)
        && nat_w > 0
        && nat_h > 0
    {
        let scaled_w = (nat_w as f32 * scale).max(1.0);
        let scaled_h = (nat_h as f32 * scale).max(1.0);

        let img_el = image(handle)
            .width(Length::Fixed(scaled_w))
            .height(Length::Fixed(scaled_h))
            .content_fit(ContentFit::Fill);

        let scrolled = scrollable(container(img_el).padding(16))
            .direction(scrollable::Direction::Both {
                vertical: scrollable::Scrollbar::default(),
                horizontal: scrollable::Scrollbar::default(),
            })
            .auto_scroll(true)
            .width(Length::Fill)
            .height(Length::Fill);

        return container(opaque(scrolled.boxed()))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding {
                top: 12.0,
                right: 16.0,
                bottom: 12.0,
                left: 16.0,
            })
            .boxed();
    }

    // Fit mode (or fallback when natural dimensions are unknown).
    let fitted = image(handle)
        .width(Length::Fill)
        .height(Length::Fill)
        .content_fit(ContentFit::Contain);

    container(fitted)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .padding(Padding {
            top: 16.0,
            right: 24.0,
            bottom: 16.0,
            left: 24.0,
        })
        .boxed()
}

fn build_video_viewport<'a>(
    item: &'a MediaLightboxItem,
    palette: &AppPalette,
    on_action: impl Fn(MediaLightboxAction) -> ShellMessage + Copy + 'a,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    let display_name = if !item.title.trim().is_empty() {
        item.title.as_str()
    } else if !item.suggested_filename.trim().is_empty() {
        item.suggested_filename.as_str()
    } else {
        "Video"
    };

    let mut card_col = column![
        text(display_name)
            .size(16)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary),
    ]
    .spacing(8)
    .align_x(Alignment::Center);

    if !item.subtitle.trim().is_empty() {
        card_col = card_col.push(
            text(item.subtitle.as_str())
                .size(12)
                .wrapping(Wrapping::WordOrGlyph)
                .color(p.text_secondary)
                .boxed(),
        );
    }

    let open_btn = button(
        text("Open in Media Player")
            .size(13)
            .wrapping(Wrapping::None)
            .color(p.text_primary),
    )
    .padding([8, 16])
    .on_press(on_action(MediaLightboxAction::OpenExternalVideo))
    .style(move |_theme, status| {
        let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(if is_hovered { p.accent_hover } else { p.accent }.into()),
            text_color: p.text_primary,
            border: Border {
                color: if is_hovered { p.accent_hover } else { p.accent },
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    });

    card_col = card_col.push(open_btn.boxed());

    container(opaque(build_centered_card(card_col.boxed(), &p)))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .padding(24)
        .boxed()
}

fn build_centered_card<'a>(
    content: Element<'a, ShellMessage>,
    palette: &AppPalette,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    container(content)
        .padding([22, 28])
        .width(Length::Shrink.max(480.0))
        .style(move |_theme| container::Style {
            background: Some(p.bg_card.into()),
            border: Border {
                color: p.border_color,
                width: 1.0,
                radius: 10.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
                offset: Vector::new(0.0, 10.0),
                blur_radius: 28.0,
            },
            ..Default::default()
        })
        .boxed()
}

fn build_status_bar<'a>(status_msg: &'a str, palette: &AppPalette) -> Element<'a, ShellMessage> {
    let p = *palette;
    let lower = status_msg.to_ascii_lowercase();
    let is_err = lower.contains("failed") || lower.contains("error") || lower.contains("unable");
    let fg = if is_err { p.danger } else { p.accent_green };

    container(
        text(status_msg)
            .size(12)
            .wrapping(Wrapping::WordOrGlyph)
            .color(fg),
    )
    .width(Length::Fill)
    .padding([6, 14])
    .align_x(Horizontal::Center)
    .style(move |_theme| container::Style {
        background: Some(p.bg_surface.into()),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

fn lightbox_bar_button<'a>(
    label: impl Into<String>,
    palette: &AppPalette,
    message: ShellMessage,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    button(
        text(label.into())
            .size(12)
            .wrapping(Wrapping::None)
            .color(p.text_primary),
    )
    .padding([4, 10])
    .on_press(message)
    .style(move |_theme, status| toolbar_button_style(&p, status))
    .boxed()
}

fn resolve_lightbox_handle(
    item: &MediaLightboxItem,
    media: &MediaCache,
) -> Option<iced::widget::image::Handle> {
    if item.kind == CardMediaTileKind::Gif
        && let Some(gif_handle) = media.gif_frame_handle(item.media_key.clone())
        && handle_pixel_dimensions(&gif_handle).is_some()
    {
        return Some(gif_handle);
    }

    let primary = media.resolve_handle_ref_nonblocking(&item.media_key);
    if handle_pixel_dimensions(&primary).is_some() {
        return Some(primary);
    }

    if let Some(thumb_key) = &item.fallback_thumbnail {
        let thumb = media.resolve_handle_ref_nonblocking(thumb_key);
        if handle_pixel_dimensions(&thumb).is_some() {
            return Some(thumb);
        }
    }

    None
}

fn resolve_natural_dimensions(
    item: &MediaLightboxItem,
    media: &MediaCache,
    handle: &iced::widget::image::Handle,
) -> Option<(u32, u32)> {
    media
        .resolve_full_dimensions(item.media_key.clone())
        .or(item.natural_dims)
        .or_else(|| handle_pixel_dimensions(handle))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use scry_core::MediaKey;
    use scry_runtime::MediaLightboxZoom;

    use super::*;
    use crate::theme::DARK_PALETTE;

    #[test]
    fn view_media_lightbox_builds_for_empty_populated_and_video_states() {
        let media = MediaCache::new();

        // 1. Empty state
        let empty = MediaLightboxState {
            is_open: true,
            ..Default::default()
        };
        let _ = view_media_lightbox(&empty, &media, DARK_PALETTE, ShellMessage::MediaLightbox);

        // 2. Populated image state (Fit, Actual, and Custom zoom + status message)
        let image_item = MediaLightboxItem {
            media_key: MediaKey::Disk(PathBuf::from("/nonexistent/sample.png")),
            fallback_thumbnail: Some(MediaKey::Disk(PathBuf::from("/nonexistent/thumb.jpg"))),
            kind: CardMediaTileKind::Image,
            title: "sample.png".to_string(),
            subtitle: "1920x1080 — 245 KB".to_string(),
            suggested_filename: "sample.png".to_string(),
            external_url: None,
            natural_dims: Some((1920, 1080)),
            original_fetcher: None,
        };
        let gif_item = MediaLightboxItem {
            media_key: MediaKey::Disk(PathBuf::from("/nonexistent/anim.gif")),
            fallback_thumbnail: None,
            kind: CardMediaTileKind::Gif,
            title: "anim.gif".to_string(),
            subtitle: "480x360".to_string(),
            suggested_filename: "anim.gif".to_string(),
            external_url: None,
            natural_dims: Some((480, 360)),
            original_fetcher: None,
        };

        for zoom in [
            MediaLightboxZoom::Fit,
            MediaLightboxZoom::Actual,
            MediaLightboxZoom::Custom(150),
        ] {
            let populated = MediaLightboxState {
                is_open: true,
                window_id: None,
                items: vec![image_item.clone(), gif_item.clone()],
                index: 0,
                zoom,
                is_private: false,
                status_message: Some("Saved to /tmp/sample.png".to_string()),
                ..Default::default()
            };
            let _ =
                view_media_lightbox(&populated, &media, DARK_PALETTE, ShellMessage::MediaLightbox);
        }

        // 3. Video item state
        let video_state = MediaLightboxState {
            is_open: true,
            window_id: None,
            items: vec![MediaLightboxItem {
                media_key: MediaKey::Disk(PathBuf::from("/nonexistent/clip.webm")),
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Video,
                title: "clip.webm".to_string(),
                subtitle: "1280x720 — 4.2 MB".to_string(),
                suggested_filename: "clip.webm".to_string(),
                external_url: Some("https://example.com/clip.webm".to_string()),
                natural_dims: Some((1280, 720)),
                original_fetcher: None,
            }],
            index: 0,
            zoom: MediaLightboxZoom::Fit,
            is_private: false,
            status_message: None,
            ..Default::default()
        };
        let _ =
            view_media_lightbox(&video_state, &media, DARK_PALETTE, ShellMessage::MediaLightbox);
    }
}
