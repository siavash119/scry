//! Shared Font Awesome Classic Solid SVG icons and icon-button helpers for the Iced frontend.

use std::sync::OnceLock;
use std::time::Duration;

use iced::widget::{button, container, row, svg, text, tooltip};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Padding, Widget as _};
use scry_core::IconId;

use crate::theme::{AppPalette, contrast_text_on_color};
use crate::toolbar::{toolbar_button_style, toolbar_toggle_button_style};

const TOOLTIP_DELAY: Duration = Duration::from_millis(350);

/// Returns the native [`iced::window::Icon`] for the requested light/dark app icon variant.
pub fn app_window_icon(variant: scry_core::AppIconVariant) -> Option<iced::window::Icon> {
    let (rgba, w, h) = scry_runtime::load_app_icon_rgba(variant)?;
    iced::window::icon::from_rgba(rgba.to_vec(), w, h).ok()
}

/// Returns the cached [`svg::Handle`] for `id` (lazily initialized once per `IconId`).
pub fn svg_handle(id: IconId) -> svg::Handle {
    static HANDLES: [OnceLock<svg::Handle>; IconId::COUNT] =
        [const { OnceLock::new() }; IconId::COUNT];
    HANDLES[id.index()]
        .get_or_init(|| svg::Handle::from_memory(id.svg_bytes()))
        .clone()
}

/// Renders `id` as a tinted `size`×`size` px SVG widget.
pub fn icon<'a, Message: 'a>(id: IconId, size: f32, color: Color) -> Element<'a, Message> {
    let px = size.max(8.0);
    svg(svg_handle(id))
        .width(Length::Fixed(px))
        .height(Length::Fixed(px))
        .content_fit(ContentFit::Contain)
        .style(move |_theme, _status| svg::Style { color: Some(color) })
        .boxed()
}

/// Renders an inline `IconId` SVG followed by a single-line text label.
pub fn icon_label<'a, Message: 'a>(
    id: IconId,
    icon_size: f32,
    icon_color: Color,
    label: impl Into<String>,
    text_size: f32,
    text_color: Color,
) -> Element<'a, Message> {
    row![
        icon(id, icon_size, icon_color),
        text(label.into())
            .size(text_size)
            .wrapping(text::Wrapping::None)
            .color(text_color),
    ]
    .spacing(5)
    .align_y(Alignment::Center)
    .boxed()
}

/// Wraps `content` in a themed [`iced::widget::tooltip`] with a 350ms hover delay.
pub fn with_tooltip<'a, Message: 'a>(
    content: Element<'a, Message>,
    tip: impl Into<String>,
    p: &AppPalette,
) -> Element<'a, Message> {
    let tip_str = tip.into();
    if tip_str.is_empty() {
        return content;
    }
    let pal = *p;
    let tip_box = container(
        text(tip_str)
            .size(11.5)
            .wrapping(text::Wrapping::None)
            .color(pal.text_primary),
    )
    .padding([4, 8])
    .style(move |_theme| container::Style {
        background: Some(Background::Color(pal.bg_surface)),
        border: Border {
            color: pal.border_color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    });
    tooltip(content, tip_box)
        .position(tooltip::Position::FollowCursor)
        .gap(8)
        .delay(TOOLTIP_DELAY)
        .boxed()
}

/// Renders a palette-tinted SVG icon that switches to `hover_color` when hovered.
pub fn hover_icon<'a, Message: 'a>(
    id: IconId,
    size: f32,
    rest_color: Color,
    hover_color: Color,
) -> Element<'a, Message> {
    let px = size.max(8.0);
    svg(svg_handle(id))
        .width(Length::Fixed(px))
        .height(Length::Fixed(px))
        .content_fit(ContentFit::Contain)
        .style(move |_theme, status| svg::Style {
            color: Some(if matches!(status, svg::Status::Hovered) {
                hover_color
            } else {
                rest_color
            }),
        })
        .boxed()
}

/// Frameless ghost icon button (transparent idle, subtle `bg_card_hover` on hover) with a
/// themed hover tooltip. Used for inline card footer/header actions, file-info rows, and
/// dockable-panel header buttons.
pub fn ghost_icon_button<'a, Message: 'a + Clone>(
    id: IconId,
    size: f32,
    p: &AppPalette,
    active_color: Option<Color>,
    tip: impl Into<String>,
    msg: Message,
) -> Element<'a, Message> {
    let pal = *p;
    let fg = active_color.unwrap_or(pal.text_muted);
    let hover_fg = active_color.unwrap_or(pal.text_primary);
    let px = size.max(8.0);
    let svg_el = svg(svg_handle(id))
        .width(Length::Fixed(px))
        .height(Length::Fixed(px))
        .content_fit(ContentFit::Contain)
        .style(move |_theme, status| svg::Style {
            color: Some(if matches!(status, svg::Status::Hovered) {
                hover_fg
            } else {
                fg
            }),
        });
    let btn = button(svg_el)
        .padding(Padding::from([3.0, 5.0]))
        .style(move |_t, status| button::Style {
            background: if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                Some(Background::Color(pal.bg_card_hover))
            } else {
                None
            },
            text_color: if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                hover_fg
            } else {
                fg
            },
            border: Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .on_press(msg)
        .boxed();
    with_tooltip(btn, tip, p)
}

/// Bordered icon-only toolbar button (`bg_input` + `1px` border) with a themed hover tooltip.
pub fn toolbar_icon_button<'a, Message: 'a + Clone>(
    id: IconId,
    size: f32,
    p: &AppPalette,
    active_color: Option<Color>,
    tip: impl Into<String>,
    msg: Message,
) -> Element<'a, Message> {
    let pal = *p;
    let fg = active_color.unwrap_or(pal.text_primary);
    let inner_h = (size * 1.3).round().max(size);
    let btn = button(
        container(icon(id, size, fg))
            .height(Length::Fixed(inner_h))
            .align_y(Alignment::Center),
    )
    .padding(Padding::from([4.0, 8.0]))
        .style(move |_theme, status| {
            let mut st = toolbar_button_style(&pal, status);
            if let Some(ac) = active_color {
                st.border.color = ac;
                st.text_color = ac;
            }
            st
        })
        .on_press(msg)
        .boxed();
    with_tooltip(btn, tip, p)
}

/// Bordered icon + concise text toolbar button (for state/count-bearing controls like
/// `Archive` / `Archived`, `Auto 60s`, compose triggers, etc.).
pub fn toolbar_icon_label_button<'a, Message: 'a + Clone>(
    id: IconId,
    icon_size: f32,
    label: impl Into<String>,
    text_size: f32,
    p: &AppPalette,
    active_color: Option<Color>,
    msg: Message,
) -> Element<'a, Message> {
    let pal = *p;
    let fg = active_color.unwrap_or(pal.text_primary);
    button(icon_label(id, icon_size, fg, label, text_size, fg))
        .padding(Padding::from([4.0, 8.0]))
        .style(move |_theme, status| {
            let mut st = toolbar_button_style(&pal, status);
            if let Some(ac) = active_color {
                st.border.color = ac;
                st.text_color = ac;
            }
            st
        })
        .on_press(msg)
        .boxed()
}

/// Bordered icon + concise text toggleable toolbar button (solid `accent` fill with high-contrast
/// foreground when active; `bg_card` + `border_color` when inactive).
pub fn toolbar_icon_toggle_button<'a, Message: 'a + Clone>(
    id: IconId,
    icon_size: f32,
    label: impl Into<String>,
    text_size: f32,
    is_active: bool,
    p: &AppPalette,
    msg: Message,
) -> Element<'a, Message> {
    let pal = *p;
    let fg = if is_active {
        contrast_text_on_color(&pal, pal.accent)
    } else {
        pal.text_secondary
    };
    button(
        row![
            icon(id, icon_size, fg),
            text(label.into())
                .size(text_size)
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([4.0, 8.0]))
    .style(move |_theme, status| toolbar_toggle_button_style(&pal, is_active, status))
    .on_press(msg)
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_55_icons_render_tinted_pixels_in_headless_vello() {
        use iced::advanced::Widget as _;
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::Headless;

        let mut renderer = iced::futures::executor::block_on(
            <iced::Renderer as Headless>::new(
                iced::advanced::renderer::Settings::default(),
                Some("vello-cpu"),
            ),
        )
        .expect("vello-cpu renderer");

        let vp = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(32.0, 32.0));
        let limits = Limits::new(iced::Size::ZERO, iced::Size::new(32.0, 32.0));

        for &id in &IconId::ALL {
            let mut el: Element<'_, ()> = icon(id, 24.0, Color::from_rgb8(0, 220, 120));
            let mut tree = iced::advanced::widget::Tree::new(&el);
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
            assert!(
                (tree.size.width - 24.0).abs() < 0.5 && (tree.size.height - 24.0).abs() < 0.5,
                "expected 24x24 layout for IconId::{id:?}, got {:?}",
                tree.size
            );
            <iced::Renderer as iced::advanced::Renderer>::reset(&mut renderer, vp);
            el.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &iced::advanced::renderer::Style::default(),
                iced::advanced::Layout::new(tree.size),
                iced::advanced::mouse::Cursor::Unavailable,
                &vp,
            );
            let rgba = renderer.screenshot(iced::Size::new(32, 32), 1.0, Color::BLACK);
            let green_pixels = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[1] > 150 && px[0] < 60)
                .count();
            assert!(
                green_pixels > 15,
                "expected tinted green pixels for IconId::{id:?} ({}), got only {green_pixels}",
                id.slug()
            );
        }
    }
}
