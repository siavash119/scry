//! Compact, deterministic-height inline `LinkEmbed` preview card renderer for `scry-iced`.
//!
//! Renders YouTube and X `LinkEmbedSpec<M>` cards across all four [`LinkEmbedState`] states
//! (`Unloaded`, `Loading`, `Loaded`, `Failed`) using embedded [`IconId`] SVGs (zero raw UI
//! emojis), `HintMode` badge integration, and cached-only `for_screenshot` suppression.

use iced::widget::{Column, Row, button, container, image, row, space, text};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Padding, Widget as _};
use scry_core::{
    HintModeState, IconId, LINK_EMBED_STUB_HEIGHT_PX, LINK_EMBED_X_CARD_MAX_HEIGHT_PX,
    LINK_EMBED_X_CARD_MIN_HEIGHT_PX, LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX,
    LINK_EMBED_YOUTUBE_THUMB_HEIGHT_PX, LINK_EMBED_YOUTUBE_THUMB_WIDTH_PX, LinkEmbedData,
    LinkEmbedProvider, LinkEmbedSpec, LinkEmbedState, clamp_x_embed_body_lines, scaled_font_pt,
    truncate_link_embed_snippet,
};

use crate::hint_mode::view_hint_badge;
use crate::icons::{ghost_icon_button, icon};
use crate::media::{MediaCache, SharedPrivateBytes, load_image_handle_from_bytes};
use crate::theme::AppPalette;

/// Rendering context for [`view_link_embed`].
#[derive(Clone, Copy)]
pub struct LinkEmbedRenderOptions<'a> {
    pub palette: &'a AppPalette,
    pub font_scale: f32,
    pub for_screenshot: bool,
    pub hint_mode: Option<&'a HintModeState>,
    pub media_cache: Option<&'a MediaCache>,
    pub private_bytes: Option<&'a SharedPrivateBytes>,
}

impl<'a> LinkEmbedRenderOptions<'a> {
    pub fn new(palette: &'a AppPalette, font_scale: f32) -> Self {
        Self {
            palette,
            font_scale,
            for_screenshot: false,
            hint_mode: None,
            media_cache: None,
            private_bytes: None,
        }
    }

    pub fn for_screenshot(mut self, for_screenshot: bool) -> Self {
        self.for_screenshot = for_screenshot;
        self
    }

    pub fn with_hint_mode(mut self, hint_mode: Option<&'a HintModeState>) -> Self {
        self.hint_mode = hint_mode;
        self
    }

    pub fn with_media_cache(mut self, media_cache: Option<&'a MediaCache>) -> Self {
        self.media_cache = media_cache;
        self
    }

    pub fn with_private_bytes(mut self, private_bytes: Option<&'a SharedPrivateBytes>) -> Self {
        self.private_bytes = private_bytes;
        self
    }
}

fn provider_icon(provider: LinkEmbedProvider) -> IconId {
    match provider {
        LinkEmbedProvider::YouTube => IconId::Play,
        LinkEmbedProvider::X => IconId::QuoteRight,
    }
}

fn provider_accent(provider: LinkEmbedProvider, p: &AppPalette) -> Color {
    match provider {
        LinkEmbedProvider::YouTube => p.danger,
        LinkEmbedProvider::X => p.accent,
    }
}

fn resolve_thumbnail_handle(
    data: &LinkEmbedData,
    opts: &LinkEmbedRenderOptions<'_>,
) -> Option<image::Handle> {
    let media_key = data.thumbnail_media_key.as_ref()?;
    if let Some(cache) = opts.media_cache {
        if opts.for_screenshot {
            return Some(cache.resolve_handle_ref(media_key));
        }
        return Some(cache.resolve_handle_ref_nonblocking(media_key));
    }
    if let Some(eph_key) = media_key.as_ephemeral_key()
        && let Some(priv_bytes) = opts.private_bytes
        && let Ok(guard) = priv_bytes.read()
        && let Some(bytes) = guard.get(eph_key)
    {
        return load_image_handle_from_bytes(bytes);
    }
    if let Some(path) = media_key.as_disk_path() {
        return crate::media::try_load_image_handle_from_path(path);
    }
    None
}

fn embed_card_surface_style(p: AppPalette, accent_border: Option<Color>) -> container::Style {
    container::Style {
        background: Some(Background::Color(p.bg_surface)),
        border: Border {
            color: accent_border.unwrap_or(p.border_color),
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

fn embed_interactive_button_style(
    p: AppPalette,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered {
                p.bg_card_hover
            } else {
                p.bg_surface
            })),
            text_color: p.text_primary,
            border: Border {
                color: if hovered { p.accent } else { p.border_color },
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }
}

fn embed_primary_button_style(
    p: AppPalette,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered {
                p.bg_card_hover
            } else {
                Color::TRANSPARENT
            })),
            text_color: p.text_primary,
            border: Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

fn active_hint_badge<'a, M: 'a>(
    spec: &LinkEmbedSpec<M>,
    opts: &LinkEmbedRenderOptions<'_>,
) -> Option<Element<'a, M>> {
    if opts.for_screenshot {
        return None;
    }
    let hm = opts.hint_mode.filter(|h| h.active)?;
    let hint_id = spec.hint_id.as_deref()?;
    let badge = hm.badge_for(hint_id)?;
    Some(view_hint_badge(badge, opts.palette))
}

fn wrap_with_hint_id<'a, M: 'a>(
    el: Element<'a, M>,
    hint_id: Option<&str>,
) -> Element<'a, M> {
    if let Some(hid) = hint_id {
        container(el)
            .id(iced::widget::Id::from(hid.to_string()))
            .width(Length::Fill)
            .boxed()
    } else {
        el
    }
}

fn clamp_layout_scale(font_scale: f32) -> f32 {
    if font_scale.is_finite() {
        font_scale.clamp(0.5, 3.0)
    } else {
        1.0
    }
}

/// Renders a single [`LinkEmbedSpec`] card in `scry-iced`.
///
/// Returns `None` when `opts.for_screenshot` is `true` and `spec.state` is not
/// [`LinkEmbedState::Loaded`], suppressing unloaded/loading/failed stubs from screenshots.
pub fn view_link_embed<'a, M: Clone + 'a>(
    spec: &LinkEmbedSpec<M>,
    opts: &LinkEmbedRenderOptions<'_>,
) -> Option<Element<'a, M>> {
    if opts.for_screenshot && !spec.state.is_loaded() {
        return None;
    }

    let scale = clamp_layout_scale(opts.font_scale);
    let p = *opts.palette;

    match &spec.state {
        LinkEmbedState::Unloaded => Some(view_unloaded_stub(spec, opts, scale, p)),
        LinkEmbedState::Loading => Some(view_loading_stub(spec, scale, p)),
        LinkEmbedState::Failed(err) => Some(view_failed_stub(spec, err, opts, scale, p)),
        LinkEmbedState::Loaded(data) => match data.provider {
            LinkEmbedProvider::YouTube => Some(view_youtube_loaded(spec, data, opts, scale, p)),
            LinkEmbedProvider::X => Some(view_x_loaded(spec, data, opts, scale, p)),
        },
    }
}

fn view_unloaded_stub<'a, M: Clone + 'a>(
    spec: &LinkEmbedSpec<M>,
    opts: &LinkEmbedRenderOptions<'_>,
    scale: f32,
    p: AppPalette,
) -> Element<'a, M> {
    let stub_h = (LINK_EMBED_STUB_HEIGHT_PX * scale).round();
    let s_label = scaled_font_pt(11.5, scale).max(9.0);
    let s_url = scaled_font_pt(11.0, scale).max(9.0);
    let icon_sz = scaled_font_pt(12.0, scale).max(10.0);
    let accent = provider_accent(spec.key.provider, &p);

    let mut content: Row<Element<'a, M>> = Row::new()
        .spacing(6)
        .align_y(Alignment::Center)
        .push(icon(provider_icon(spec.key.provider), icon_sz, accent))
        .push(
            text(spec.key.provider.label())
                .size(s_label)
                .font(iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..iced::Font::DEFAULT
                })
                .color(p.text_primary)
                .wrapping(text::Wrapping::None)
                .boxed(),
        )
        .push(
            text(truncate_link_embed_snippet(&spec.key.canonical_url, 48))
                .size(s_url)
                .color(p.text_muted)
                .wrapping(text::Wrapping::None)
                .boxed(),
        )
        .push(space::horizontal().boxed());

    if let Some(badge) = active_hint_badge(spec, opts) {
        content = content.push(badge);
    }

    content = content.push(
        text("Load preview")
            .size(s_label)
            .color(p.accent)
            .wrapping(text::Wrapping::None)
            .boxed(),
    );

    let inner = container(content)
        .width(Length::Fill)
        .height(Length::Fixed(stub_h))
        .padding(Padding::from([0.0, 10.0]))
        .align_y(Alignment::Center);

    let el = if let Some(msg) = spec.on_load.clone() {
        button(inner)
            .padding(0)
            .width(Length::Fill)
            .style(embed_interactive_button_style(p))
            .on_press(msg)
            .boxed()
    } else {
        inner
            .style(move |_| embed_card_surface_style(p, None))
            .boxed()
    };

    wrap_with_hint_id(el, spec.hint_id.as_deref())
}

fn view_loading_stub<'a, M: Clone + 'a>(
    spec: &LinkEmbedSpec<M>,
    scale: f32,
    p: AppPalette,
) -> Element<'a, M> {
    let stub_h = (LINK_EMBED_STUB_HEIGHT_PX * scale).round();
    let s_label = scaled_font_pt(11.5, scale).max(9.0);
    let s_url = scaled_font_pt(11.0, scale).max(9.0);
    let icon_sz = scaled_font_pt(12.0, scale).max(10.0);

    let content = row![
        icon(IconId::Spinner, icon_sz, p.accent),
        text(format!(
            "Loading {} preview…",
            spec.key.provider.label()
        ))
        .size(s_label)
        .color(p.text_secondary)
        .wrapping(text::Wrapping::None),
        text(truncate_link_embed_snippet(&spec.key.canonical_url, 40))
            .size(s_url)
            .color(p.text_muted)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    container(content)
        .width(Length::Fill)
        .height(Length::Fixed(stub_h))
        .padding(Padding::from([0.0, 10.0]))
        .align_y(Alignment::Center)
        .style(move |_| embed_card_surface_style(p, None))
        .boxed()
}

fn view_failed_stub<'a, M: Clone + 'a>(
    spec: &LinkEmbedSpec<M>,
    err: &str,
    opts: &LinkEmbedRenderOptions<'_>,
    scale: f32,
    p: AppPalette,
) -> Element<'a, M> {
    let stub_h = (LINK_EMBED_STUB_HEIGHT_PX * scale).round();
    let s_label = scaled_font_pt(11.0, scale).max(9.0);
    let icon_sz = scaled_font_pt(12.0, scale).max(10.0);

    let mut content: Row<Element<'a, M>> = Row::new()
        .spacing(6)
        .align_y(Alignment::Center)
        .push(icon(IconId::TriangleExclamation, icon_sz, p.danger))
        .push(
            text(truncate_link_embed_snippet(
                &format!("{} preview failed: {}", spec.key.provider.label(), err),
                56,
            ))
            .size(s_label)
            .color(p.text_secondary)
            .wrapping(text::Wrapping::None)
            .boxed(),
        )
        .push(space::horizontal().boxed());

    if let Some(badge) = active_hint_badge(spec, opts) {
        content = content.push(badge);
    }

    if let Some(retry_msg) = spec.on_load.clone() {
        content = content.push(ghost_icon_button(
            IconId::RotateRight,
            icon_sz,
            &p,
            Some(p.accent),
            "Retry preview",
            retry_msg,
        ));
    }

    if let Some(browser_msg) = spec.on_open_browser.clone() {
        content = content.push(ghost_icon_button(
            IconId::ArrowUpRightFromSquare,
            icon_sz,
            &p,
            None,
            "Open in Browser",
            browser_msg,
        ));
    }

    let card = container(content)
        .width(Length::Fill)
        .height(Length::Fixed(stub_h))
        .padding(Padding::from([0.0, 8.0]))
        .align_y(Alignment::Center)
        .style(move |_| embed_card_surface_style(p, Some(p.danger)))
        .boxed();

    wrap_with_hint_id(card, spec.hint_id.as_deref())
}

fn view_youtube_loaded<'a, M: Clone + 'a>(
    spec: &LinkEmbedSpec<M>,
    data: &LinkEmbedData,
    opts: &LinkEmbedRenderOptions<'_>,
    scale: f32,
    p: AppPalette,
) -> Element<'a, M> {
    let card_h = (LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX * scale)
        .max(LINK_EMBED_YOUTUBE_THUMB_HEIGHT_PX + 8.0)
        .round();
    let thumb_w = LINK_EMBED_YOUTUBE_THUMB_WIDTH_PX;
    let thumb_h = LINK_EMBED_YOUTUBE_THUMB_HEIGHT_PX;
    let s_title = scaled_font_pt(12.5, scale).max(10.0);
    let s_meta = scaled_font_pt(11.0, scale).max(9.0);
    let icon_sz = scaled_font_pt(12.0, scale).max(10.0);

    let thumb_el: Element<'a, M> = if let Some(handle) = resolve_thumbnail_handle(data, opts) {
        container(
            image(handle)
                .width(Length::Fixed(thumb_w))
                .height(Length::Fixed(thumb_h))
                .content_fit(ContentFit::Cover),
        )
        .width(Length::Fixed(thumb_w))
        .height(Length::Fixed(thumb_h))
        .clip(true)
        .style(move |_| container::Style {
            background: Some(Background::Color(p.bg_card)),
            border: Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .boxed()
    } else {
        container(icon(IconId::Play, 20.0, p.danger))
            .width(Length::Fixed(thumb_w))
            .height(Length::Fixed(thumb_h))
            .center_x(Length::Fixed(thumb_w))
            .center_y(Length::Fixed(thumb_h))
            .style(move |_| container::Style {
                background: Some(Background::Color(p.bg_card)),
                border: Border {
                    color: p.border_subtle,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    };

    let title_str = if data.title.is_empty() {
        truncate_link_embed_snippet(&data.display_url, 64)
    } else {
        truncate_link_embed_snippet(&data.title, 96)
    };
    let channel_str = if data.author_name.is_empty() {
        "YouTube".to_string()
    } else {
        data.author_name.clone()
    };

    let mut meta_row: Row<Element<'a, M>> = Row::new()
        .spacing(5)
        .align_y(Alignment::Center)
        .push(icon(IconId::Play, scaled_font_pt(10.0, scale).max(9.0), p.danger))
        .push(
            text(channel_str)
                .size(s_meta)
                .color(p.text_secondary)
                .wrapping(text::Wrapping::None)
                .boxed(),
        );
    if let Some(badge) = active_hint_badge(spec, opts) {
        meta_row = meta_row.push(badge);
    }

    let text_col: Column<Element<'a, M>> = Column::new()
        .spacing(3)
        .width(Length::Fill)
        .push(
            text(title_str)
                .size(s_title)
                .font(iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..iced::Font::DEFAULT
                })
                .color(p.text_primary)
                .boxed(),
        )
        .push(meta_row.boxed());

    let primary_body = row![thumb_el, text_col]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill);

    let primary_el: Element<'a, M> = if !opts.for_screenshot
        && let Some(primary_msg) = spec.on_primary.clone()
    {
        button(primary_body)
            .padding(Padding::from([4.0, 6.0]))
            .width(Length::Fill)
            .style(embed_primary_button_style(p))
            .on_press(primary_msg)
            .boxed()
    } else {
        container(primary_body)
            .padding(Padding::from([4.0, 6.0]))
            .width(Length::Fill)
            .boxed()
    };

    let mut outer_row: Row<Element<'a, M>> = Row::new()
        .spacing(4)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .push(primary_el);

    if !opts.for_screenshot
        && let Some(browser_msg) = spec.on_open_browser.clone()
    {
        outer_row = outer_row.push(ghost_icon_button(
            IconId::ArrowUpRightFromSquare,
            icon_sz,
            &p,
            None,
            "Open in Browser",
            browser_msg,
        ));
    }

    let card = container(outer_row)
        .width(Length::Fill)
        .height(Length::Fixed(card_h))
        .padding(Padding::from([0.0, 4.0]))
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| embed_card_surface_style(p, None))
        .boxed();

    wrap_with_hint_id(card, spec.hint_id.as_deref())
}

fn view_x_loaded<'a, M: Clone + 'a>(
    spec: &LinkEmbedSpec<M>,
    data: &LinkEmbedData,
    opts: &LinkEmbedRenderOptions<'_>,
    scale: f32,
    p: AppPalette,
) -> Element<'a, M> {
    let min_h = (LINK_EMBED_X_CARD_MIN_HEIGHT_PX * scale).round();
    let max_h = (LINK_EMBED_X_CARD_MAX_HEIGHT_PX * scale).round();
    let card_h = scry_core::estimate_link_embed_height(&spec.state, scale, opts.for_screenshot)
        .clamp(min_h, max_h)
        .round();
    let s_author = scaled_font_pt(12.0, scale).max(10.0);
    let s_meta = scaled_font_pt(11.0, scale).max(9.0);
    let s_body = scaled_font_pt(12.0, scale).max(10.0);
    let icon_sz = scaled_font_pt(12.0, scale).max(10.0);

    let mut header: Row<Element<'a, M>> = Row::new()
        .spacing(6)
        .align_y(Alignment::Center)
        .push(icon(
            IconId::QuoteRight,
            scaled_font_pt(11.0, scale).max(9.0),
            p.accent,
        ));

    if !data.author_name.is_empty() {
        header = header.push(
            text(data.author_name.clone())
                .size(s_author)
                .font(iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..iced::Font::DEFAULT
                })
                .color(p.text_primary)
                .wrapping(text::Wrapping::None)
                .boxed(),
        );
    }
    if let Some(ref handle) = data.author_handle {
        header = header.push(
            text(handle.clone())
                .size(s_meta)
                .color(p.text_muted)
                .wrapping(text::Wrapping::None)
                .boxed(),
        );
    }
    if let Some(ref ts) = data.timestamp_label {
        header = header.push(
            text(format!("· {ts}"))
                .size(s_meta)
                .color(p.text_muted)
                .wrapping(text::Wrapping::None)
                .boxed(),
        );
    }
    if let Some(badge) = active_hint_badge(spec, opts) {
        header = header.push(badge);
    }

    let mut body_col: Column<Element<'a, M>> = Column::new()
        .spacing(4)
        .width(Length::Fill)
        .push(header.boxed());
    if let Some(ref raw_body) = data.body_text {
        let clamped = clamp_x_embed_body_lines(raw_body, 4, 240);
        if !clamped.is_empty() {
            body_col = body_col.push(text(clamped).size(s_body).color(p.text_primary).boxed());
        }
    }

    let primary_el: Element<'a, M> = if !opts.for_screenshot
        && let Some(primary_msg) = spec.on_primary.clone()
    {
        button(body_col)
            .padding(Padding::from([6.0, 8.0]))
            .width(Length::Fill)
            .style(embed_primary_button_style(p))
            .on_press(primary_msg)
            .boxed()
    } else {
        container(body_col)
            .padding(Padding::from([6.0, 8.0]))
            .width(Length::Fill)
            .boxed()
    };

    let mut outer_row: Row<Element<'a, M>> = Row::new()
        .spacing(4)
        .align_y(Alignment::Start)
        .width(Length::Fill)
        .push(primary_el);

    if !opts.for_screenshot
        && let Some(browser_msg) = spec.on_open_browser.clone()
    {
        outer_row = outer_row.push(
            container(ghost_icon_button(
                IconId::ArrowUpRightFromSquare,
                icon_sz,
                &p,
                None,
                "Open in Browser",
                browser_msg,
            ))
            .padding(Padding::from([4.0, 4.0]))
            .boxed(),
        );
    }

    let card = container(outer_row)
        .width(Length::Fill)
        .height(Length::Fixed(card_h))
        .clip(true)
        .style(move |_| embed_card_surface_style(p, None))
        .boxed();

    wrap_with_hint_id(card, spec.hint_id.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::LinkEmbedKey;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum TestMsg {
        Load,
        Primary,
        Browser,
    }

    fn yt_spec(state: LinkEmbedState) -> LinkEmbedSpec<TestMsg> {
        LinkEmbedSpec {
            key: LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key"),
            raw_url: "https://youtu.be/dQw4w9WgXcQ".into(),
            state,
            on_load: Some(TestMsg::Load),
            on_primary: Some(TestMsg::Primary),
            on_open_browser: Some(TestMsg::Browser),
            hint_id: Some("chan:embed:100:0".into()),
        }
    }

    fn loaded_yt_data() -> LinkEmbedData {
        LinkEmbedData {
            provider: LinkEmbedProvider::YouTube,
            canonical_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
            display_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
            title: "Never Gonna Give You Up".into(),
            author_name: "Rick Astley".into(),
            author_handle: None,
            body_text: None,
            timestamp_label: None,
            thumbnail_url: None,
            thumbnail_media_key: None,
        }
    }

    fn loaded_x_data() -> LinkEmbedData {
        LinkEmbedData {
            provider: LinkEmbedProvider::X,
            canonical_url: "https://x.com/jack/status/20".into(),
            display_url: "https://x.com/jack/status/20".into(),
            title: "jack (@jack)".into(),
            author_name: "jack".into(),
            author_handle: Some("@jack".into()),
            body_text: Some("just setting up my twttr".into()),
            timestamp_label: Some("March 21, 2006".into()),
            thumbnail_url: None,
            thumbnail_media_key: None,
        }
    }

    #[test]
    fn test_view_link_embed_all_states_and_screenshot_suppression() {
        let palette = AppPalette::default();
        let live_opts = LinkEmbedRenderOptions::new(&palette, 1.0);
        let shot_opts = LinkEmbedRenderOptions::new(&palette, 1.0).for_screenshot(true);

        // Live mode renders all 4 states.
        assert!(view_link_embed(&yt_spec(LinkEmbedState::Unloaded), &live_opts).is_some());
        assert!(view_link_embed(&yt_spec(LinkEmbedState::Loading), &live_opts).is_some());
        assert!(
            view_link_embed(&yt_spec(LinkEmbedState::Failed("HTTP 404".into())), &live_opts)
                .is_some()
        );
        assert!(
            view_link_embed(&yt_spec(LinkEmbedState::loaded(loaded_yt_data())), &live_opts)
                .is_some()
        );

        let x_spec = LinkEmbedSpec {
            key: LinkEmbedKey::parse("https://x.com/jack/status/20").expect("x key"),
            raw_url: "https://x.com/jack/status/20".into(),
            state: LinkEmbedState::loaded(loaded_x_data()),
            on_load: Some(TestMsg::Load),
            on_primary: Some(TestMsg::Primary),
            on_open_browser: Some(TestMsg::Browser),
            hint_id: Some("chan:embed:100:1".into()),
        };
        assert!(view_link_embed(&x_spec, &live_opts).is_some());

        // Screenshot mode suppresses Unloaded/Loading/Failed, renders Loaded.
        assert!(view_link_embed(&yt_spec(LinkEmbedState::Unloaded), &shot_opts).is_none());
        assert!(view_link_embed(&yt_spec(LinkEmbedState::Loading), &shot_opts).is_none());
        assert!(
            view_link_embed(&yt_spec(LinkEmbedState::Failed("HTTP 500".into())), &shot_opts)
                .is_none()
        );
        assert!(
            view_link_embed(&yt_spec(LinkEmbedState::loaded(loaded_yt_data())), &shot_opts)
                .is_some()
        );
        assert!(view_link_embed(&x_spec, &shot_opts).is_some());
    }

    #[test]
    fn test_view_link_embed_with_active_hint_mode() {
        let palette = AppPalette::default();
        let hm = HintModeState::enter(
            Some(1),
            vec![scry_core::HintCandidate::plugin_action(
                "chan:embed:100:0",
                "chan",
                1,
                "embed:100:0",
                None,
            )],
            "sadfjklewcmpgh",
        );
        let opts = LinkEmbedRenderOptions::new(&palette, 1.0).with_hint_mode(Some(&hm));
        assert!(view_link_embed(&yt_spec(LinkEmbedState::Unloaded), &opts).is_some());
        assert!(
            view_link_embed(&yt_spec(LinkEmbedState::loaded(loaded_yt_data())), &opts).is_some()
        );
    }
}
