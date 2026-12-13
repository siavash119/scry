//! Shared vector SVG icons for the Iced frontend.

use std::sync::OnceLock;

use iced::{Color, ContentFit, Element, Length, Widget as _, widget::svg};

/// Font Awesome Free 6 Classic Solid `download` icon (`viewBox="0 0 512 512"`, CC BY 4.0).
/// Source: https://fontawesome.com/icons/classic/solid/download
pub const DOWNLOAD_SVG: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">"#,
    r#"<path fill="currentColor" d="M288 32c0-17.7-14.3-32-32-32s-32 14.3-32 32v242.7"#,
    r#"l-73.4-73.4c-12.5-12.5-32.8-12.5-45.3 0s-12.5 32.8 0 45.3l128 128"#,
    r#"c12.5 12.5 32.8 12.5 45.3 0l128-128c12.5-12.5 12.5-32.8 0-45.3"#,
    r#"s-32.8-12.5-45.3 0L288 274.7V32zM64 352c-35.3 0-64 28.7-64 64v32"#,
    r#"c0 35.3 28.7 64 64 64h384c35.3 0 64-28.7 64-64v-32c0-35.3-28.7-64-64-64"#,
    r#"H346.5l-45.3 45.3c-25 25-65.5 25-90.5 0L165.5 352H64z"#,
    r#"m368 56a24 24 0 1 1 0 48 24 24 0 1 1 0-48z"/>"#,
    r#"</svg>"#,
);

/// Returns the cached [`svg::Handle`] for the solid download icon.
pub fn download_svg_handle() -> svg::Handle {
    static HANDLE: OnceLock<svg::Handle> = OnceLock::new();
    HANDLE
        .get_or_init(|| svg::Handle::from_memory(DOWNLOAD_SVG.as_bytes()))
        .clone()
}

/// Renders the Font Awesome Classic Solid download SVG icon tinted to `color` at `size`×`size` px.
pub fn download_icon<'a, Message: 'a>(size: f32, color: Color) -> Element<'a, Message> {
    let px = size.max(8.0);
    svg(download_svg_handle())
        .width(Length::Fixed(px))
        .height(Length::Fixed(px))
        .content_fit(ContentFit::Contain)
        .style(move |_theme, _status| svg::Style { color: Some(color) })
        .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_download_svg_renders_tinted_pixels_in_headless_vello() {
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

        let mut el: Element<'_, ()> = download_icon(24.0, Color::from_rgb8(0, 220, 120));
        let mut tree = iced::advanced::widget::Tree::new(&el);
        tree.diff(&mut el);
        el.layout(
            &mut tree,
            &renderer,
            &Limits::new(iced::Size::ZERO, iced::Size::new(32.0, 32.0)),
        );
        assert!(
            (tree.size.width - 24.0).abs() < 0.5 && (tree.size.height - 24.0).abs() < 0.5,
            "expected 24x24 svg icon layout, got {:?}",
            tree.size
        );
        let vp = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(32.0, 32.0));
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
            green_pixels > 40,
            "expected tinted green download SVG pixels, got only {green_pixels}"
        );
    }
}
