//! Native Iced full-viewport `MediaLightbox` modal overlay for inspecting images,
//! animated GIFs, and launching videos in an external player.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::text::Wrapping;
use iced::widget::{
    Space, Stack, button, column, container, image, mouse_area, opaque, row, scrollable, text,
};
use iced::{Alignment, Border, Color, ContentFit, Element, Length, Padding, Shadow, Vector, Widget};
use scry_core::CardMediaTileKind;
use scry_runtime::{
    LightboxRect, LightboxStatus, LightboxStatusTone, MediaLightboxAction, MediaLightboxItem,
    MediaLightboxState, fit_contained_rect,
};

use crate::media::{MediaCache, handle_pixel_dimensions};
use crate::shell::ShellMessage;
use crate::theme::AppPalette;
use crate::toolbar::toolbar_button_style;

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
    view_media_lightbox_with_modifiers(
        state,
        media,
        theme,
        iced::keyboard::Modifiers::default(),
        scry_core::ImageScalingMode::default(),
        1.0,
        on_action,
    )
}

pub fn view_media_lightbox_with_modifiers<'a>(
    state: &'a MediaLightboxState,
    media: &'a MediaCache,
    theme: AppPalette,
    modifiers: iced::keyboard::Modifiers,
    image_scaling_mode: scry_core::ImageScalingMode,
    scale_factor: f32,
    on_action: impl Fn(MediaLightboxAction) -> ShellMessage + Copy + 'a,
) -> Element<'a, ShellMessage> {
    view_media_lightbox_with_options(
        state,
        media,
        LightboxViewOptions {
            chrome: crate::UiChromeContext::default_for(theme),
            modifiers,
            image_scaling_mode,
            scale_factor,
            filmstrip_viewport: FilmstripViewport::default(),
        },
        on_action,
    )
}

/// Default assumed filmstrip viewport height before the first `on_scroll` callback arrives.
pub const DEFAULT_FILMSTRIP_VIEWPORT_H: f32 = 720.0;
const FILMSTRIP_PAD_Y: f32 = 8.0;

/// Tracked scroll offset and viewport height of the virtualized `MediaLightbox` thumbnail filmstrip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilmstripViewport {
    pub scroll_y: f32,
    pub viewport_h: f32,
}

impl Default for FilmstripViewport {
    fn default() -> Self {
        Self {
            scroll_y: 0.0,
            viewport_h: DEFAULT_FILMSTRIP_VIEWPORT_H,
        }
    }
}

impl FilmstripViewport {
    #[inline]
    pub fn sanitized_viewport_h(viewport_h: f32) -> f32 {
        if viewport_h.is_finite() && viewport_h > 0.0 {
            viewport_h
        } else {
            DEFAULT_FILMSTRIP_VIEWPORT_H
        }
    }
}

/// Change-detection key for syncing the virtualized `MediaLightbox` filmstrip scroll position.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FilmstripSyncKey {
    pub visible: bool,
    pub open_gen: u64,
    pub index: usize,
    pub total: usize,
}

/// Display and viewport options for rendering the `MediaLightbox` overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightboxViewOptions {
    pub chrome: crate::UiChromeContext,
    pub modifiers: iced::keyboard::Modifiers,
    pub image_scaling_mode: scry_core::ImageScalingMode,
    pub scale_factor: f32,
    pub filmstrip_viewport: FilmstripViewport,
}

pub fn view_media_lightbox_with_options<'a>(
    state: &'a MediaLightboxState,
    media: &'a MediaCache,
    options: LightboxViewOptions,
    on_action: impl Fn(MediaLightboxAction) -> ShellMessage + Copy + 'a,
) -> Element<'a, ShellMessage> {
    let LightboxViewOptions {
        chrome,
        modifiers,
        image_scaling_mode,
        scale_factor,
        filmstrip_viewport,
    } = options;
    let p = chrome.palette;
    let ui_font_size = chrome.ui_font_size;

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

    let top_bar = opaque(build_top_bar(state, &p, ui_font_size, on_action)).boxed();
    let is_fit_mode = matches!(state.zoom, scry_runtime::MediaLightboxZoom::Fit);
    let current_image = state
        .current_item()
        .filter(|item| !matches!(item.kind, CardMediaTileKind::Video));
    let fit_image_dims = if is_fit_mode {
        current_image.and_then(|item| {
            let handle = resolve_lightbox_handle(item, media)?;
            resolve_natural_dimensions(item, media, &handle)
        })
    } else {
        None
    };
    let raw_viewport = build_viewport(
        state,
        media,
        &p,
        ui_font_size,
        image_scaling_mode,
        scale_factor,
        on_action,
    );
    let viewport = if current_image.is_some() {
        LightboxWheelZoom {
            child: raw_viewport,
            zoom_without_modifier: is_fit_mode,
            modifiers,
            fit_image_dims,
            on_zoom_in: on_action(MediaLightboxAction::ZoomIn),
            on_zoom_out: on_action(MediaLightboxAction::ZoomOut),
        }
        .boxed()
    } else {
        raw_viewport
    };

    let main_body: Element<'a, ShellMessage> = if state.show_filmstrip() {
        let filmstrip = opaque(build_filmstrip(
            state,
            media,
            &p,
            ui_font_size,
            filmstrip_viewport,
            on_action,
        ))
        .boxed();
        row![viewport, filmstrip]
            .spacing(0)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        viewport
    };

    let layout_col = column![top_bar, main_body]
        .spacing(0)
        .width(Length::Fill)
        .height(Length::Fill);

    let foreground = container(layout_col)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed();

    let mut layers = vec![backdrop, foreground];
    if let Some(status) = state.status.as_ref().filter(|s| !s.text.trim().is_empty()) {
        layers.push(
            container(opaque(build_status_bar(status, &p, ui_font_size)))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Bottom)
                .padding(16)
                .boxed(),
        );
    }

    Stack::with_children(layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn build_top_bar<'a>(
    state: &'a MediaLightboxState,
    palette: &AppPalette,
    ui_font_size: u16,
    on_action: impl Fn(MediaLightboxAction) -> ShellMessage + Copy + 'a,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    let current = state.current_item();
    let title_pt = crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size);
    let ctrl_pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    let small_pt = crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size);

    let mut left = row![].spacing(10).align_y(Alignment::Center);
    if let Some(counter) = state.counter_label() {
        left = left.push(crate::toolbar::toolbar_pill_scaled(
            counter,
            &p,
            ui_font_size,
        ));
    }

    if let Some(item) = current {
        let display_title = item.display_title();

        let mut meta_col = column![].spacing(2).width(Length::Fill);
        if !display_title.is_empty() {
            meta_col = meta_col.push(
                text(display_title)
                    .size(title_pt)
                    .wrapping(Wrapping::None)
                    .color(p.text_primary)
                    .boxed(),
            );
        }
        if !item.subtitle.trim().is_empty() {
            meta_col = meta_col.push(
                text(item.subtitle.as_str())
                    .size(small_pt)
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
        controls = controls.push(crate::icons::toolbar_icon_button(
            scry_core::IconId::ChevronLeft,
            ctrl_pt,
            &p,
            None,
            "Previous",
            on_action(MediaLightboxAction::Prev),
        ));
        controls = controls.push(crate::icons::toolbar_icon_button(
            scry_core::IconId::ChevronRight,
            ctrl_pt,
            &p,
            None,
            "Next",
            on_action(MediaLightboxAction::Next),
        ));
        controls = controls.push(crate::icons::toolbar_icon_button(
            scry_core::IconId::Image,
            ctrl_pt,
            &p,
            state.filmstrip_open.then_some(p.accent),
            "Toggle Filmstrip",
            on_action(MediaLightboxAction::ToggleFilmstrip),
        ));
    }

    if let Some(item) = current {
        if item.kind != CardMediaTileKind::Video {
            controls = controls.push(crate::icons::with_tooltip(
                lightbox_bar_button("-", &p, ui_font_size, on_action(MediaLightboxAction::ZoomOut)),
                "Zoom out",
                &p,
            ));
            controls = controls.push(crate::icons::with_tooltip(
                button(
                    text(state.zoom.label())
                        .size(ctrl_pt)
                        .wrapping(Wrapping::None)
                        .align_x(iced::alignment::Horizontal::Center)
                        .width(Length::Fill),
                )
                .width(Length::Fixed(crate::toolbar::scaled_toolbar_width(
                    56.0,
                    ui_font_size,
                )))
                .padding([4, 8])
                .on_press(on_action(MediaLightboxAction::ToggleZoom))
                .style(move |_theme, status| toolbar_button_style(&p, status))
                .boxed(),
                "Toggle Fit / 1:1",
                &p,
            ));
            controls = controls.push(crate::icons::with_tooltip(
                lightbox_bar_button("+", &p, ui_font_size, on_action(MediaLightboxAction::ZoomIn)),
                "Zoom in",
                &p,
            ));
        }

        controls = controls.push(lightbox_bar_button(
            "Save",
            &p,
            ui_font_size,
            on_action(MediaLightboxAction::SaveQuick),
        ));
        controls = controls.push(crate::icons::toolbar_icon_button(
            scry_core::IconId::Download,
            ctrl_pt,
            &p,
            None,
            "Save As…",
            on_action(MediaLightboxAction::SaveAs),
        ));
    }

    controls = controls.push(crate::icons::toolbar_icon_button(
        scry_core::IconId::Xmark,
        ctrl_pt,
        &p,
        None,
        "Close",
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
    ui_font_size: u16,
    image_scaling_mode: scry_core::ImageScalingMode,
    scale_factor: f32,
    on_action: impl Fn(MediaLightboxAction) -> ShellMessage + Copy + 'a,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    let msg_pt = crate::toolbar::scaled_toolbar_pt(14.0, ui_font_size);
    let Some(item) = state.current_item() else {
        let empty_card = opaque(build_centered_card(
            column![
                text("No media selected.")
                    .size(msg_pt)
                    .color(p.text_secondary)
                    .wrapping(Wrapping::WordOrGlyph),
                lightbox_bar_button(
                    "Close",
                    &p,
                    ui_font_size,
                    on_action(MediaLightboxAction::Close)
                ),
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
        return build_video_viewport(item, &p, ui_font_size, on_action);
    }

    let Some(handle) = resolve_lightbox_handle(item, media) else {
        let placeholder_card = opaque(build_centered_card(
            column![
                text("Media not yet loaded.")
                    .size(msg_pt)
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

    let is_static_full_ready = item.kind != CardMediaTileKind::Gif
        && media.is_media_available(item.media_key.clone());
    let natural_dims = resolve_natural_dimensions(item, media, &handle);

    if let Some(scale) = state.zoom.scale_factor()
        && let Some((nat_w, nat_h)) = natural_dims
        && nat_w > 0
        && nat_h > 0
    {
        let scaled_w = (nat_w as f32 * scale).max(1.0);
        let scaled_h = (nat_h as f32 * scale).max(1.0);

        let img_el: Element<'a, ShellMessage> = if is_static_full_ready {
            crate::media::AspectFittedImage::new(handle, scaled_w, Some(scaled_h))
                .natural_size(Some((nat_w, nat_h)))
                .allow_upscale(true)
                .media_source(
                    media,
                    item.media_key.clone(),
                    image_scaling_mode,
                    scale_factor,
                )
                .boxed()
        } else {
            image(handle)
                .width(Length::Fixed(scaled_w))
                .height(Length::Fixed(scaled_h))
                .content_fit(ContentFit::Fill)
                .boxed()
        };

        let scrolled = crate::scroll_ops::autoscroll_scrollable(
            scrollable(container(img_el).padding(16))
                .direction(scrollable::Direction::Both {
                    vertical: scrollable::Scrollbar::default(),
                    horizontal: scrollable::Scrollbar::default(),
                })
                .width(Length::Fill)
                .height(Length::Fill),
        );

        return container(opaque(scrolled))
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
    // Clicks inside the aspect-fitted image bounds are captured by `LightboxWheelZoom`,
    // while clicks on the dark letterboxed margin fall through to `backdrop` to dismiss.
    let fitted: Element<'a, ShellMessage> = if is_static_full_ready
        && let Some((nat_w, nat_h)) = natural_dims
        && nat_w > 0
        && nat_h > 0
    {
        crate::media::AspectFittedImage::new(handle, f32::INFINITY, Some(f32::INFINITY))
            .natural_size(Some((nat_w, nat_h)))
            .allow_upscale(true)
            .media_source(
                media,
                item.media_key.clone(),
                image_scaling_mode,
                scale_factor,
            )
            .boxed()
    } else {
        image(handle)
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(ContentFit::Contain)
            .boxed()
    };

    container(fitted)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .padding(Padding {
            top: FIT_VIEWPORT_PAD_Y,
            right: FIT_VIEWPORT_PAD_X,
            bottom: FIT_VIEWPORT_PAD_Y,
            left: FIT_VIEWPORT_PAD_X,
        })
        .boxed()
}

fn build_video_viewport<'a>(
    item: &'a MediaLightboxItem,
    palette: &AppPalette,
    ui_font_size: u16,
    on_action: impl Fn(MediaLightboxAction) -> ShellMessage + Copy + 'a,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    let display_name = item.video_display_title();
    let title_pt = crate::toolbar::scaled_toolbar_pt(16.0, ui_font_size);
    let sub_pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    let btn_pt = crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size);

    let mut card_col = column![
        text(display_name)
            .size(title_pt)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary),
    ]
    .spacing(8)
    .align_x(Alignment::Center);

    if !item.subtitle.trim().is_empty() {
        card_col = card_col.push(
            text(item.subtitle.as_str())
                .size(sub_pt)
                .wrapping(Wrapping::WordOrGlyph)
                .color(p.text_secondary)
                .boxed(),
        );
    }

    let open_btn = button(text("Open in Media Player").size(btn_pt).wrapping(Wrapping::None))
        .padding([8, 16])
        .on_press(on_action(MediaLightboxAction::OpenExternalVideo))
        .style(move |_theme, status| {
            let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let bg = if is_hovered { p.accent_hover } else { p.accent };
            button::Style {
                background: Some(bg.into()),
                text_color: crate::theme::contrast_text_on_color(&p, bg),
                border: Border {
                    color: bg,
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

fn build_status_bar<'a>(
    status: &'a LightboxStatus,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    let pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    let fg = match status.tone {
        LightboxStatusTone::Error => p.danger,
        LightboxStatusTone::Info => p.accent,
        LightboxStatusTone::Success => p.accent_green,
    };

    let status_w = (crate::universal_card::measure_exact_text_size(
        status.text.as_str(),
        pt,
        520.0,
    )
    .width
    .ceil()
        + 28.0)
        .clamp(64.0, 548.0);
    container(
        text(status.text.as_str())
            .size(pt)
            .wrapping(Wrapping::WordOrGlyph)
            .color(fg),
    )
    .width(Length::Fixed(status_w))
    .padding([6, 12])
    .align_x(Horizontal::Center)
    .style(move |_theme| container::Style {
        background: Some(p.bg_card.into()),
        border: Border {
            color: p.border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: iced::Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.28),
            offset: iced::Vector::new(0.0, 2.0),
            blur_radius: 8.0,
        },
        ..Default::default()
    })
    .boxed()
}

fn lightbox_bar_button<'a>(
    label: impl Into<String>,
    palette: &AppPalette,
    ui_font_size: u16,
    message: ShellMessage,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    lightbox_bar_icon_button(
        text(label.into())
            .size(crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size))
            .wrapping(Wrapping::None)
            .color(p.text_primary)
            .boxed(),
        palette,
        message,
    )
}

fn lightbox_bar_icon_button<'a>(
    content: Element<'a, ShellMessage>,
    palette: &AppPalette,
    message: ShellMessage,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    button(content)
        .padding([4, 8])
        .on_press(message)
        .style(move |_theme, status| toolbar_button_style(&p, status))
        .boxed()
}

/// Stable widget identifier for the right-edge `MediaLightbox` thumbnail filmstrip `Scrollable`.
pub const MEDIA_LIGHTBOX_FILMSTRIP_SCROLL_ID: &str = "scry_media_lightbox_filmstrip";

/// Exact tile height + row step (including 6px gap) for the virtualized filmstrip.
pub fn filmstrip_row_metrics(ui_font_size: u16) -> (f32, f32) {
    let idx_pt = crate::toolbar::scaled_toolbar_pt(9.0, ui_font_size).clamp(8.0, 14.0);
    // 64px thumb + 2px spacing + index line + 6px button vertical padding + 4px border allowance
    let tile_h = (64.0 + 2.0 + (idx_pt * 1.35).ceil() + 10.0).ceil();
    let row_step = tile_h + 6.0;
    (tile_h, row_step)
}

/// Computes the scroll Y offset that comfortably frames `index` inside the filmstrip,
/// clamped to `[0.0, max_scroll]` for `viewport_h` (accounting for top/bottom strip padding).
pub fn filmstrip_scroll_y_for_index(
    index: usize,
    total: usize,
    ui_font_size: u16,
    viewport_h: f32,
) -> f32 {
    if total <= 1 {
        return 0.0;
    }
    let (_, row_step) = filmstrip_row_metrics(ui_font_size);
    let vh = FilmstripViewport::sanitized_viewport_h(viewport_h);
    let content_h = total as f32 * row_step + 2.0 * FILMSTRIP_PAD_Y;
    let max_scroll = (content_h - vh).max(0.0);
    let target = if index <= 2 {
        0.0
    } else {
        FILMSTRIP_PAD_Y + (index - 2) as f32 * row_step
    };
    target.clamp(0.0, max_scroll)
}

/// Returns `true` when tile `index` is already fully inside `viewport`'s visible vertical band.
pub fn filmstrip_index_is_visible(
    index: usize,
    ui_font_size: u16,
    viewport: FilmstripViewport,
) -> bool {
    let (_, row_step) = filmstrip_row_metrics(ui_font_size);
    let sy = if viewport.scroll_y.is_finite() {
        viewport.scroll_y.max(0.0)
    } else {
        0.0
    };
    let vh = FilmstripViewport::sanitized_viewport_h(viewport.viewport_h);
    let tile_top = FILMSTRIP_PAD_Y + index as f32 * row_step;
    let tile_bottom = tile_top + row_step;
    tile_top >= sy && tile_bottom <= sy + vh
}

/// Computes `(visible_range, top_spacer_px, bottom_spacer_px)` for the uniform-height
/// virtualized filmstrip. Total height `top_spacer + visible.len() * row_step + bottom_spacer`
/// is always identically `total * row_step`.
pub fn filmstrip_visible_range(
    total: usize,
    scroll_y: f32,
    viewport_h: f32,
    row_step: f32,
) -> (std::ops::Range<usize>, f32, f32) {
    const VIRTUALIZE_THRESHOLD: usize = 32;
    const OVERSCAN_ROWS: usize = 6;
    const CHUNK: usize = 4;

    if total == 0 {
        return (0..0, 0.0, 0.0);
    }
    if total <= VIRTUALIZE_THRESHOLD || !row_step.is_finite() || row_step <= 1.0 {
        return (0..total, 0.0, 0.0);
    }
    let vh = FilmstripViewport::sanitized_viewport_h(viewport_h);
    let content_h = total as f32 * row_step + 2.0 * FILMSTRIP_PAD_Y;
    let max_scroll = (content_h - vh).max(0.0);
    let sy = if scroll_y.is_finite() {
        scroll_y.clamp(0.0, max_scroll)
    } else {
        0.0
    };
    let list_sy = (sy - FILMSTRIP_PAD_Y).max(0.0);
    let first_vis = (list_sy / row_step).floor().max(0.0) as usize;
    let last_vis = ((list_sy + vh) / row_step).ceil().max(0.0) as usize;
    let start = (first_vis.saturating_sub(OVERSCAN_ROWS) / CHUNK) * CHUNK;
    let end = (last_vis.saturating_add(OVERSCAN_ROWS + CHUNK - 1) / CHUNK * CHUNK).min(total);
    let start = start.min(end);
    let top_spacer = start as f32 * row_step;
    let bottom_spacer = (total - end) as f32 * row_step;
    (start..end, top_spacer, bottom_spacer)
}

/// Returns a scroll `Task` that scrolls the `MediaLightbox` thumbnail filmstrip so `index` is
/// comfortably visible when opening, stepping, or toggling the filmstrip.
pub fn filmstrip_scroll_to_index_task(
    index: usize,
    total: usize,
    ui_font_size: u16,
    viewport_h: f32,
) -> iced::Task<ShellMessage> {
    if total <= 1 {
        return iced::Task::none();
    }
    let y = filmstrip_scroll_y_for_index(index, total, ui_font_size, viewport_h);
    iced::widget::operation::scrollable::scroll_to(
        iced::widget::Id::new(MEDIA_LIGHTBOX_FILMSTRIP_SCROLL_ID),
        iced::widget::operation::scrollable::AbsoluteOffset {
            x: Some(0.0),
            y: Some(y),
        },
        iced::widget::operation::Animation::default(),
    )
}

fn resolve_filmstrip_thumb_handle(
    item: &MediaLightboxItem,
    media: &MediaCache,
) -> Option<iced::widget::image::Handle> {
    if let Some(thumb_key) = &item.fallback_thumbnail {
        let thumb = media.resolve_handle_ref_nonblocking(thumb_key);
        if handle_pixel_dimensions(&thumb).is_some() {
            return Some(thumb);
        }
    }
    let primary = media.resolve_handle_ref_nonblocking(&item.media_key);
    if handle_pixel_dimensions(&primary).is_some() {
        return Some(primary);
    }
    None
}

fn build_filmstrip<'a>(
    state: &'a MediaLightboxState,
    media: &'a MediaCache,
    palette: &AppPalette,
    ui_font_size: u16,
    viewport: FilmstripViewport,
    on_action: impl Fn(MediaLightboxAction) -> ShellMessage + Copy + 'a,
) -> Element<'a, ShellMessage> {
    let p = *palette;
    let badge_pt = crate::toolbar::scaled_toolbar_pt(9.0, ui_font_size).clamp(8.0, 14.0);
    let idx_pt = crate::toolbar::scaled_toolbar_pt(9.0, ui_font_size).clamp(8.0, 14.0);
    let thumb_w = 86.0;
    let thumb_h = 64.0;
    let (tile_h, row_step) = filmstrip_row_metrics(ui_font_size);
    let (visible_range, top_spacer, bottom_spacer) = filmstrip_visible_range(
        state.items.len(),
        viewport.scroll_y,
        viewport.viewport_h,
        row_step,
    );

    let mut strip_col: iced::widget::Column<Element<'a, ShellMessage>> = column![]
        .spacing(0)
        .padding(Padding::from([FILMSTRIP_PAD_Y, 6.0]))
        .width(Length::Fill)
        .align_x(Alignment::Center);

    if top_spacer > 0.0 {
        strip_col = strip_col.push(
            Space::new()
                .width(Length::Fill)
                .height(Length::Fixed(top_spacer))
                .boxed(),
        );
    }

    for idx in visible_range {
        let Some(item) = state.items.get(idx) else {
            continue;
        };
        let is_active = idx == state.index;
        let thumb_inner: Element<'a, ShellMessage> =
            if let Some(handle) = resolve_filmstrip_thumb_handle(item, media) {
                image(handle)
                    .content_fit(ContentFit::Cover)
                    .width(Length::Fixed(thumb_w))
                    .height(Length::Fixed(thumb_h))
                    .boxed()
            } else {
                let icon_id = match item.kind {
                    CardMediaTileKind::Video => scry_core::IconId::Play,
                    CardMediaTileKind::Image | CardMediaTileKind::Gif => scry_core::IconId::Image,
                };
                container(crate::icons::icon(icon_id, 18.0, p.text_muted))
                    .width(Length::Fixed(thumb_w))
                    .height(Length::Fixed(thumb_h))
                    .center_x(Length::Fixed(thumb_w))
                    .center_y(Length::Fixed(thumb_h))
                    .style(move |_theme| container::Style {
                        background: Some(p.bg_base.into()),
                        ..Default::default()
                    })
                    .boxed()
            };

        let badge_label = match item.kind {
            CardMediaTileKind::Video => Some(("VID", p.accent)),
            CardMediaTileKind::Gif => Some(("GIF", p.accent_green)),
            CardMediaTileKind::Image => None,
        };
        let tile_visual: Element<'a, ShellMessage> = if let Some((lbl, bg)) = badge_label {
            let fg = crate::theme::contrast_text_on_color(&p, bg);
            let badge = container(text(lbl).size(badge_pt).color(fg).wrapping(Wrapping::None))
                .padding([1, 4])
                .style(move |_theme| container::Style {
                    background: Some(Color { a: 0.92, ..bg }.into()),
                    border: Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            let overlay = container(badge)
                .width(Length::Fixed(thumb_w))
                .height(Length::Fixed(thumb_h))
                .align_x(Horizontal::Right)
                .align_y(Vertical::Bottom)
                .padding(3)
                .boxed();
            Stack::with_children(vec![thumb_inner, overlay])
                .width(Length::Fixed(thumb_w))
                .height(Length::Fixed(thumb_h))
                .boxed()
        } else {
            thumb_inner
        };

        let tile_content = column![
            container(tile_visual)
                .width(Length::Fixed(thumb_w))
                .height(Length::Fixed(thumb_h))
                .clip(true),
            text(format!("{}", idx + 1))
                .size(idx_pt)
                .color(if is_active {
                    p.accent
                } else {
                    p.text_muted
                })
                .wrapping(Wrapping::None),
        ]
        .spacing(2)
        .align_x(Alignment::Center);

        let tile_btn = button(tile_content)
            .padding(3)
            .height(Length::Fixed(tile_h))
            .on_press(on_action(MediaLightboxAction::JumpTo(idx)))
            .style(move |_theme, status| {
                let hovered = matches!(
                    status,
                    iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
                );
                iced::widget::button::Style {
                    background: Some(
                        if is_active || hovered {
                            p.bg_card_hover
                        } else {
                            p.bg_base
                        }
                        .into(),
                    ),
                    border: Border {
                        color: if is_active {
                            p.accent
                        } else if hovered {
                            p.border_color
                        } else {
                            p.border_subtle
                        },
                        width: if is_active { 2.0 } else { 1.0 },
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .boxed();

        let row_wrap = container(tile_btn)
            .width(Length::Fill)
            .height(Length::Fixed(row_step))
            .padding(Padding {
                top: 0.0,
                right: 0.0,
                bottom: 6.0,
                left: 0.0,
            })
            .center_x(Length::Fill)
            .boxed();

        strip_col = strip_col.push(row_wrap);
    }

    if bottom_spacer > 0.0 {
        strip_col = strip_col.push(
            Space::new()
                .width(Length::Fill)
                .height(Length::Fixed(bottom_spacer))
                .boxed(),
        );
    }

    container(
        scrollable(strip_col)
            .id(iced::widget::Id::new(MEDIA_LIGHTBOX_FILMSTRIP_SCROLL_ID))
            .direction(crate::scroll_ops::slim_vertical_scrollbar())
            .auto_scroll(true)
            .on_scroll(|vp| ShellMessage::MediaLightboxFilmstripScrolled {
                scroll_y: vp.viewport.absolute_offset().y.max(0.0),
                viewport_h: vp.viewport.bounds.height.max(1.0),
            })
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fixed(116.0))
    .height(Length::Fill)
    .style(move |_theme| container::Style {
        background: Some(Color { a: 0.94, ..p.bg_card }.into()),
        border: Border {
            color: p.border_color,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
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

struct LightboxWheelZoom<'a, Message> {
    child: Element<'a, Message>,
    zoom_without_modifier: bool,
    modifiers: iced::keyboard::Modifiers,
    fit_image_dims: Option<(u32, u32)>,
    on_zoom_in: Message,
    on_zoom_out: Message,
}

const FIT_VIEWPORT_PAD_X: f32 = 24.0;
const FIT_VIEWPORT_PAD_Y: f32 = 16.0;

fn fit_contained_image_bounds(
    viewport_bounds: iced::Rectangle,
    natural_dims: (u32, u32),
) -> iced::Rectangle {
    let fitted = fit_contained_rect(
        LightboxRect::new(
            viewport_bounds.x,
            viewport_bounds.y,
            viewport_bounds.width,
            viewport_bounds.height,
        ),
        FIT_VIEWPORT_PAD_X,
        FIT_VIEWPORT_PAD_Y,
        natural_dims,
    );
    iced::Rectangle {
        x: fitted.x,
        y: fitted.y,
        width: fitted.width,
        height: fitted.height,
    }
}

impl<'a, Message> iced::advanced::widget::Meta for LightboxWheelZoom<'a, Message> {}

impl<'a, Message: Clone + 'a> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for LightboxWheelZoom<'a, Message>
{
    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.child));
    }

    fn size(&self) -> iced::Size<Length> {
        self.child.size()
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        iced::advanced::Widget::layout(&mut self.child, &mut tree.children[0], renderer, limits);
        tree.size = tree.children[0].size;
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        iced::advanced::Widget::operate(
            &mut self.child,
            &mut tree.children[0],
            layout,
            viewport,
            renderer,
            operation,
        );
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        if let iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) =
            event
            && let Some(dims) = self.fit_image_dims
            && let Some(pos) = cursor.position()
            && fit_contained_image_bounds(layout.bounds(), dims).contains(pos)
        {
            // Swallow left-clicks on the fitted image itself so they do not fall through
            // to the backdrop `mouse_area` and close the lightbox; clicks in the letterbox
            // margin outside the image bounds still dismiss cleanly.
            shell.capture_event();
            return;
        }
        if let iced::Event::Mouse(iced::mouse::Event::WheelScrolled { delta }) = event
            && cursor.is_over(layout.bounds())
            && (self.zoom_without_modifier
                || self.modifiers.command()
                || self.modifiers.control())
        {
            let dy = match delta {
                iced::mouse::ScrollDelta::Lines { y, .. } => *y,
                iced::mouse::ScrollDelta::Pixels { y, .. } => *y,
            };
            if dy > 0.0 {
                shell.publish(self.on_zoom_in.clone());
                shell.capture_event();
                return;
            } else if dy < 0.0 {
                shell.publish(self.on_zoom_out.clone());
                shell.capture_event();
                return;
            }
        }
        iced::advanced::Widget::update(
            &mut self.child,
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        iced::advanced::Widget::mouse_interaction(
            &self.child,
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        iced::advanced::Widget::draw(
            &self.child,
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
        window: iced::Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        iced::advanced::Widget::overlay(
            &mut self.child,
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
            window,
        )
    }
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
            source_item_key: None,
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
            source_item_key: None,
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
                status: Some(LightboxStatus::success("Saved to /tmp/sample.png")),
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
                source_item_key: None,
            }],
            index: 0,
            zoom: MediaLightboxZoom::Fit,
            is_private: false,
            status: None,
            ..Default::default()
        };
        let _ =
            view_media_lightbox(&video_state, &media, DARK_PALETTE, ShellMessage::MediaLightbox);

        // 4. Both TiledCpu and DirectGpu scaling modes build cleanly at Fit, 100%, and 200% zoom.
        for mode in scry_core::ImageScalingMode::ALL {
            for zoom in [
                MediaLightboxZoom::Fit,
                MediaLightboxZoom::Actual,
                MediaLightboxZoom::Custom(200),
            ] {
                let st = MediaLightboxState {
                    is_open: true,
                    window_id: None,
                    items: vec![MediaLightboxItem {
                        media_key: MediaKey::ephemeral("lightbox_scaling_test"),
                        fallback_thumbnail: None,
                        kind: CardMediaTileKind::Image,
                        title: "sample.png".to_string(),
                        subtitle: "640x480".to_string(),
                        suggested_filename: "sample.png".to_string(),
                        external_url: None,
                        natural_dims: Some((640, 480)),
                        original_fetcher: None,
                        source_item_key: None,
                    }],
                    index: 0,
                    zoom,
                    is_private: false,
                    status: None,
                    ..Default::default()
                };
                let _ = view_media_lightbox_with_modifiers(
                    &st,
                    &media,
                    DARK_PALETTE,
                    iced::keyboard::Modifiers::default(),
                    *mode,
                    1.5,
                    ShellMessage::MediaLightbox,
                );
            }
        }

        // 5. Filmstrip open with multiple slides (Image + GIF + Video) and single-slide auto-hide.
        let multi_filmstrip = MediaLightboxState {
            is_open: true,
            window_id: None,
            items: vec![
                image_item.clone(),
                gif_item.clone(),
                MediaLightboxItem {
                    media_key: MediaKey::Disk(PathBuf::from("/nonexistent/clip.webm")),
                    fallback_thumbnail: None,
                    kind: CardMediaTileKind::Video,
                    title: "clip.webm".to_string(),
                    subtitle: "1280x720".to_string(),
                    suggested_filename: "clip.webm".to_string(),
                    external_url: Some("https://example.com/clip.webm".to_string()),
                    natural_dims: Some((1280, 720)),
                    original_fetcher: None,
                    source_item_key: None,
                },
            ],
            index: 1,
            zoom: MediaLightboxZoom::Fit,
            filmstrip_open: true,
            is_private: false,
            status: None,
            ..Default::default()
        };
        assert!(multi_filmstrip.show_filmstrip());
        let _ = view_media_lightbox(
            &multi_filmstrip,
            &media,
            DARK_PALETTE,
            ShellMessage::MediaLightbox,
        );
        let _ = filmstrip_scroll_to_index_task(1, 3, scry_core::DEFAULT_UI_FONT_SIZE_PT, 720.0);

        let single_filmstrip = MediaLightboxState {
            is_open: true,
            window_id: None,
            items: vec![image_item],
            index: 0,
            zoom: MediaLightboxZoom::Fit,
            filmstrip_open: true,
            is_private: false,
            status: None,
            ..Default::default()
        };
        assert!(!single_filmstrip.show_filmstrip());
        let _ = view_media_lightbox(
            &single_filmstrip,
            &media,
            DARK_PALETTE,
            ShellMessage::MediaLightbox,
        );
    }

    #[test]
    fn filmstrip_virtualization_window_bounds_and_invariant_total_height() {
        let (_, row_step) = filmstrip_row_metrics(scry_core::DEFAULT_UI_FONT_SIZE_PT);
        assert!(row_step > 70.0);

        // Small lists (<= 32) mount all items with zero spacers.
        let (r_small, top_s, bot_s) = filmstrip_visible_range(12, 0.0, 720.0, row_step);
        assert_eq!(r_small, 0..12);
        assert_eq!(top_s, 0.0);
        assert_eq!(bot_s, 0.0);

        // Large 400-item gallery scrolled to the middle mounts only a bounded window
        // while preserving exact total height `top + visible * row_step + bottom == total * row_step`.
        let total = 400usize;
        let scroll_y = 200.0 * row_step;
        let (range, top, bottom) = filmstrip_visible_range(total, scroll_y, 720.0, row_step);
        assert!(range.contains(&200));
        assert!(range.len() < 40, "expected bounded virtual window, got {}", range.len());
        let reconstructed = top + (range.len() as f32 * row_step) + bottom;
        assert!((reconstructed - (total as f32 * row_step)).abs() < 0.01);

        // NaN / negative scroll_y never panics or underflows.
        let (r_nan, top_nan, _) = filmstrip_visible_range(total, f32::NAN, 720.0, row_step);
        assert_eq!(r_nan.start, 0);
        assert_eq!(top_nan, 0.0);

        // Oversized scroll_y past end of list clamps to max_scroll so bottom tiles stay mounted
        // (never returns an empty range).
        let (r_over, top_over, bot_over) =
            filmstrip_visible_range(total, 999_999.0, 1400.0, row_step);
        assert_eq!(r_over.end, total);
        assert!(r_over.contains(&(total - 1)));
        assert!(!r_over.is_empty());
        assert_eq!(bot_over, 0.0);
        let reconstructed_over = top_over + (r_over.len() as f32 * row_step) + bot_over;
        assert!((reconstructed_over - (total as f32 * row_step)).abs() < 0.01);

        // Jumping near the bottom on a tall viewport clamps scroll_y to max_scroll so no blank tail.
        let tall_vh = 1400.0;
        let max_scroll = (total as f32 * row_step + 2.0 * FILMSTRIP_PAD_Y - tall_vh).max(0.0);
        let jump_y = filmstrip_scroll_y_for_index(
            total - 1,
            total,
            scry_core::DEFAULT_UI_FONT_SIZE_PT,
            tall_vh,
        );
        assert!((jump_y - max_scroll).abs() < 0.01);

        // Visibility check avoids yanking an already-visible tile when clicked.
        let vp = FilmstripViewport {
            scroll_y: 10.0 * row_step,
            viewport_h: 720.0,
        };
        assert!(filmstrip_index_is_visible(
            12,
            scry_core::DEFAULT_UI_FONT_SIZE_PT,
            vp
        ));
        assert!(!filmstrip_index_is_visible(
            0,
            scry_core::DEFAULT_UI_FONT_SIZE_PT,
            vp
        ));
    }
}
