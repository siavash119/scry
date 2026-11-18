//! Domain-neutral `UniversalCard` builder, `cosmic_text` exact text-shaping measurement helpers,
//! and paired `UniversalCardSpec` width/height geometry calculator.

use std::borrow::Cow;

use bough_core::CardWidthMode;
use iced::widget::{button, column, container, mouse_area, row, text};
use iced::{Alignment, Color, Element, Length, Padding, Size, Widget};

use crate::collapsible::{
    CollapsibleContainer, DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL, DEFAULT_COLLAPSIBLE_EXPAND_LABEL,
    collapsible_toggle_button,
};
use crate::media::{
    BuiltCardMedia, compute_fitted_expanded_image_dims, compute_thumbnail_pixel_dims,
    should_push_down_expanded_media,
};
use crate::theme::{AppPalette, contrast_text_on_highlight};

/// Measures the exact wrapped layout bounds (`Size { width, height }`) of `text_str` using
/// `iced`'s `cosmic_text` paragraph shaper with default `LineHeight`, `Font::DEFAULT`, and
/// `Wrapping::WordOrGlyph`.
pub fn measure_exact_text_size(text_str: &str, font_size: f32, max_width: f32) -> Size {
    use iced::advanced::text::Paragraph as _;
    let paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph::with_text(
        iced::advanced::Text {
            content: text_str,
            bounds: Size::new(max_width.max(1.0), f32::INFINITY),
            size: iced::Pixels(font_size),
            line_height: iced::widget::text::LineHeight::default(),
            font: iced::Font::DEFAULT,
            align_x: iced::widget::text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: iced::widget::text::Shaping::Auto,
            wrapping: iced::widget::text::Wrapping::WordOrGlyph,
            ellipsis: iced::advanced::widget::text::Ellipsis::None,
            hint_factor: None,
        },
    );
    paragraph.min_bounds()
}

/// Measures the exact wrapped layout height of `text_str` using `iced`'s `cosmic_text` shaper.
pub fn measure_exact_text_height(text_str: &str, font_size: f32, max_width: f32) -> f32 {
    measure_exact_text_size(text_str, font_size, max_width).height
}

/// Declarative measurement descriptor for a single pill, badge, metadata label, or action button
/// inside a [`UniversalCard`] header row.
#[derive(Debug, Clone)]
pub struct HeaderItemSpec<'a> {
    pub label: Cow<'a, str>,
    pub font_size: f32,
    pub horizontal_padding: f32,
}

/// Declarative media geometry descriptor for [`UniversalCardSpec`].
#[derive(Debug, Clone, Copy, Default)]
pub enum CardMediaSpec {
    #[default]
    None,
    Fixed {
        width: f32,
        height: f32,
    },
    Thumbnail {
        tn_w: Option<u32>,
        tn_h: Option<u32>,
        orig_w: Option<u32>,
        orig_h: Option<u32>,
        max_box: f32,
        extra_height: f32,
    },
    ExpandedImage {
        orig_w: u32,
        orig_h: u32,
        max_expanded_height: f32,
    },
    FullResImage {
        orig_w: u32,
        orig_h: u32,
        scrollbar_allowance: f32,
    },
}

/// Declarative wrapped-pill row descriptor (e.g. reply backlinks or tag chips) for [`UniversalCardSpec`].
#[derive(Debug, Clone)]
pub struct WrappedPillsSpec<'a> {
    pub prefix_label: Option<Cow<'a, str>>,
    pub sample_label: Cow<'a, str>,
    pub pill_count: usize,
    pub font_size: f32,
    pub pill_horizontal_padding: f32,
}

/// Declarative geometry specification paired with [`UniversalCard`] so callers get automatic
/// [`CardWidthMode`] natural `Tight` width sizing and zero-drift virtualization height estimation.
#[derive(Debug, Clone)]
pub struct UniversalCardSpec<'a> {
    pub font_scale: f32,
    pub is_compact: bool,
    pub padding: Padding,
    pub header_items: Vec<HeaderItemSpec<'a>>,
    pub right_header_items: Vec<HeaderItemSpec<'a>>,
    pub is_matched: bool,
    pub sub_header_texts: Vec<Cow<'a, str>>,
    pub extra_header_height: f32,
    pub media: CardMediaSpec,
    pub heading_text: Option<Cow<'a, str>>,
    pub wrapped_pills: Option<WrappedPillsSpec<'a>>,
    pub body_text: Option<Cow<'a, str>>,
    pub body_max_collapsed_height: Option<f32>,
    pub is_body_expanded: bool,
    pub footer_min_width: f32,
    pub footer_height: f32,
    pub extra_children_height: f32,
    pub min_inner_width: f32,
}

impl<'a> Default for UniversalCardSpec<'a> {
    fn default() -> Self {
        Self {
            font_scale: 1.0,
            is_compact: false,
            padding: Padding {
                top: 10.0,
                right: 14.0,
                bottom: 10.0,
                left: 14.0,
            },
            header_items: Vec::new(),
            right_header_items: Vec::new(),
            is_matched: false,
            sub_header_texts: Vec::new(),
            extra_header_height: 0.0,
            media: CardMediaSpec::None,
            heading_text: None,
            wrapped_pills: None,
            body_text: None,
            body_max_collapsed_height: None,
            is_body_expanded: false,
            footer_min_width: 0.0,
            footer_height: 0.0,
            extra_children_height: 0.0,
            min_inner_width: 0.0,
        }
    }
}

fn resolve_media_dims(
    media: CardMediaSpec,
    max_inner_w: f32,
    col_gap: f32,
    font_scale: f32,
    min_inner_w: f32,
) -> (bool, f32, f32, bool) {
    match media {
        CardMediaSpec::None => (false, 0.0, 0.0, false),
        CardMediaSpec::Fixed { width, height } => {
            (true, width.max(0.0), height.max(0.0), false)
        }
        CardMediaSpec::Thumbnail {
            tn_w,
            tn_h,
            orig_w,
            orig_h,
            max_box,
            extra_height,
        } => {
            let (tw, th) = compute_thumbnail_pixel_dims(tn_w, tn_h, orig_w, orig_h, max_box);
            (true, tw, th + extra_height.max(0.0), false)
        }
        CardMediaSpec::ExpandedImage {
            orig_w,
            orig_h,
            max_expanded_height,
        } => {
            let (ew, eh) = compute_fitted_expanded_image_dims(
                orig_w,
                orig_h,
                max_inner_w,
                max_expanded_height,
            );
            let push_down = should_push_down_expanded_media(
                max_inner_w,
                ew,
                col_gap,
                font_scale,
                min_inner_w,
            );
            (true, ew, eh, push_down)
        }
        CardMediaSpec::FullResImage {
            orig_w,
            orig_h,
            scrollbar_allowance,
        } => {
            let nat_w = (orig_w.max(1)) as f32;
            let nat_h = (orig_h.max(1)) as f32;
            if nat_w > max_inner_w + 0.5 {
                (
                    true,
                    max_inner_w,
                    nat_h + scrollbar_allowance.max(0.0),
                    true,
                )
            } else {
                let push_down = should_push_down_expanded_media(
                    max_inner_w,
                    nat_w,
                    col_gap,
                    font_scale,
                    min_inner_w,
                );
                (true, nat_w, nat_h, push_down)
            }
        }
    }
}

/// Computes the exact natural outer pixel width for a [`UniversalCard`] under [`CardWidthMode::Tight`].
pub fn compute_universal_card_width(
    spec: &UniversalCardSpec<'_>,
    avail_stream_w: f32,
    max_card_width: f32,
) -> f32 {
    let scale = spec.font_scale.clamp(0.5, 3.0);
    let s_body = ((if spec.is_compact { 11.0 } else { 13.0 }) * scale).round();
    let s_sub = ((if spec.is_compact { 13.0 } else { 15.0 }) * scale).round();
    let h_pad = (spec.padding.left + spec.padding.right).max(0.0);
    let col_gap = if spec.is_compact { 10.0 } else { 12.0 };

    let eff_cap = if max_card_width > 0.0 {
        avail_stream_w.min(max_card_width.max(220.0))
    } else {
        avail_stream_w
    }
    .max(160.0);
    let max_inner_w = (eff_cap - h_pad).max(120.0);

    // 1. Header single-line natural width
    let mut header_w = 0.0f32;
    let mut header_count = 0usize;
    for item in &spec.header_items {
        let w = measure_exact_text_size(&item.label, item.font_size, f32::INFINITY)
            .width
            .ceil()
            + item.horizontal_padding;
        header_w += w;
        header_count += 1;
    }
    if spec.is_matched {
        let w = measure_exact_text_size("MATCH", 10.0, f32::INFINITY)
            .width
            .ceil()
            + 10.0;
        header_w += w;
        header_count += 1;
    }
    if header_count > 1 {
        header_w += ((header_count - 1) as f32) * 8.0;
    }

    let mut right_w = 0.0f32;
    for (i, item) in spec.right_header_items.iter().enumerate() {
        if i > 0 {
            right_w += 8.0;
        }
        right_w += measure_exact_text_size(&item.label, item.font_size, f32::INFINITY)
            .width
            .ceil()
            + item.horizontal_padding;
    }
    if right_w > 0.0 {
        header_w = if header_w > 0.0 {
            header_w + 8.0 + right_w
        } else {
            right_w
        };
    }

    let mut sub_header_max_w = 0.0f32;
    for sub in &spec.sub_header_texts {
        if !sub.is_empty() {
            let sw = measure_exact_text_size(sub, 11.0 * scale, max_inner_w)
                .width
                .ceil()
                + 4.0;
            sub_header_max_w = sub_header_max_w.max(sw);
        }
    }

    // 2. Media + right-hand column natural width
    let (has_media, media_w, _, push_down) = resolve_media_dims(
        spec.media,
        max_inner_w,
        col_gap,
        scale,
        spec.footer_min_width,
    );
    let max_right_w = if has_media && !push_down {
        (max_inner_w - media_w - col_gap).max(80.0)
    } else {
        max_inner_w
    };

    let mut right_nat_w = spec.footer_min_width.min(max_right_w);
    if let Some(ref heading) = spec.heading_text
        && !heading.is_empty()
    {
        let hw = measure_exact_text_size(heading, s_sub, max_right_w)
            .width
            .ceil();
        right_nat_w = right_nat_w.max(hw);
    }
    if let Some(ref pills) = spec.wrapped_pills
        && pills.pill_count > 0
    {
        let prefix_w = pills
            .prefix_label
            .as_deref()
            .map_or(0.0, |lbl| {
                measure_exact_text_size(lbl, pills.font_size, max_right_w)
                    .width
                    .ceil()
                    + 6.0
            });
        let single_pill_w = measure_exact_text_size(&pills.sample_label, pills.font_size, max_right_w)
            .width
            .ceil()
            + pills.pill_horizontal_padding;
        let pills_w = prefix_w
            + (pills.pill_count as f32) * single_pill_w
            + (pills.pill_count.saturating_sub(1) as f32) * 6.0;
        right_nat_w = right_nat_w.max(pills_w.min(max_right_w));
    }
    if let Some(ref body) = spec.body_text
        && !body.is_empty()
    {
        let sz = measure_exact_text_size(body, s_body, max_right_w);
        right_nat_w = right_nat_w.max((sz.width.ceil() + 6.0).min(max_right_w));
        if let Some(cap_h) = spec.body_max_collapsed_height
            && cap_h.is_finite()
            && cap_h > 0.0
            && sz.height > cap_h + 0.5
        {
            let btn_w = measure_exact_text_size(
                DEFAULT_COLLAPSIBLE_EXPAND_LABEL,
                (11.0 * scale).round(),
                max_right_w,
            )
            .width
            .ceil()
                + 16.0;
            right_nat_w = right_nat_w.max(btn_w.min(max_right_w));
        }
    }

    let body_zone_w = if has_media {
        if push_down {
            media_w.max(right_nat_w)
        } else if right_nat_w > 0.0 {
            media_w + col_gap + right_nat_w
        } else {
            media_w
        }
    } else {
        right_nat_w
    };

    let min_outer = 220.0_f32.min(eff_cap);
    let stream_cap = avail_stream_w.max(eff_cap).max(min_outer);
    let body_outer = (sub_header_max_w.max(body_zone_w) + h_pad)
        .ceil()
        .clamp(min_outer, eff_cap);
    let header_and_children_outer = ((header_w + 4.0).max(spec.min_inner_width) + h_pad)
        .ceil()
        .clamp(min_outer, stream_cap);
    body_outer.max(header_and_children_outer)
}

/// Computes `(Length, outer_width_px, outer_height_px)` for a [`UniversalCard`] from its paired
/// [`UniversalCardSpec`], using exact `cosmic_text` shaping when `exact_shaping == true` and fast
/// zero-allocation arithmetic line-wrapping outside the lookahead window on massive streams.
pub fn compute_universal_card_geometry(
    spec: &UniversalCardSpec<'_>,
    mode: CardWidthMode,
    max_card_width: f32,
    viewport_width: f32,
    _viewport_height: f32,
    horizontal_stream_padding: f32,
    exact_shaping: bool,
) -> (Length, f32, f32) {
    let scale = spec.font_scale.clamp(0.5, 3.0);
    let s_body = ((if spec.is_compact { 11.0 } else { 13.0 }) * scale).round();
    let s_sub = ((if spec.is_compact { 13.0 } else { 15.0 }) * scale).round();
    let line_h = s_body * 1.3;
    let sub_line_h = s_sub * 1.3;

    let h_pad = (spec.padding.left + spec.padding.right).max(0.0);
    let v_pad = (spec.padding.top + spec.padding.bottom).max(0.0);
    let header_body_gap = if spec.is_compact { 6.0 } else { 8.0 };
    let col_gap = if spec.is_compact { 10.0 } else { 12.0 };
    let right_spacing = if spec.is_compact { 4.0 } else { 6.0 };

    let avail_stream_w = (viewport_width - horizontal_stream_padding.max(0.0)).max(200.0);
    let eff_max_w = if matches!(mode, CardWidthMode::Expand) || max_card_width <= 0.0 {
        avail_stream_w
    } else {
        avail_stream_w.min(max_card_width.max(200.0))
    };

    let (width_len, card_outer_w) = match mode {
        CardWidthMode::Expand => (Length::Fill, avail_stream_w),
        CardWidthMode::Fixed => {
            if max_card_width > 0.0 {
                (Length::Fixed(eff_max_w), eff_max_w)
            } else {
                (Length::Fill, avail_stream_w)
            }
        }
        CardWidthMode::Tight => {
            let w = if exact_shaping {
                compute_universal_card_width(spec, avail_stream_w, max_card_width)
            } else {
                eff_max_w
            };
            (Length::Fixed(w), w)
        }
    };

    let max_inner_w = (eff_max_w - h_pad).max(120.0);
    let inner_width = (card_outer_w - h_pad).max(120.0);

    // 1. Header zone height
    let has_tall_right_buttons = spec
        .right_header_items
        .iter()
        .any(|it| it.horizontal_padding >= 12.0 || it.font_size >= 12.0);
    let has_pills = spec.is_matched
        || !spec.right_header_items.is_empty()
        || spec
            .header_items
            .iter()
            .any(|it| it.horizontal_padding > 0.0);
    let base_header_h = line_h.max(if has_tall_right_buttons {
        23.6
    } else if has_pills {
        19.0
    } else {
        17.0
    });

    let mut top_header_h = base_header_h;
    for sub in &spec.sub_header_texts {
        if !sub.is_empty() {
            let sh = if exact_shaping {
                measure_exact_text_height(sub, 11.0 * scale, inner_width).max(15.0)
            } else {
                16.0
            };
            top_header_h += 2.0 + sh;
        }
    }
    if spec.extra_header_height > 0.0 {
        top_header_h += 2.0 + spec.extra_header_height;
    }

    // 2. Media + right column height
    let (has_media, media_w, media_h, push_down) = resolve_media_dims(
        spec.media,
        max_inner_w,
        col_gap,
        scale,
        spec.footer_min_width,
    );
    let right_col_w = if has_media && !push_down {
        (inner_width - media_w - col_gap).max(40.0)
    } else {
        inner_width
    };

    let mut right_items = 0usize;
    let mut right_h = 0.0f32;

    if let Some(ref heading) = spec.heading_text
        && !heading.is_empty()
    {
        let hh = if exact_shaping {
            measure_exact_text_height(heading, s_sub, right_col_w).max(sub_line_h)
        } else {
            let approx_chars = (right_col_w / (s_sub * 0.55)).max(12.0);
            let lines = ((heading.chars().count() as f32) / approx_chars).ceil().max(1.0);
            lines * sub_line_h
        };
        right_h += hh;
        right_items += 1;
    }

    if let Some(ref pills) = spec.wrapped_pills
        && pills.pill_count > 0
    {
        let (prefix_w, pill_w, pill_h) = if exact_shaping {
            let pw = pills
                .prefix_label
                .as_deref()
                .map_or(0.0, |lbl| {
                    measure_exact_text_size(lbl, pills.font_size, right_col_w).width
                });
            let sz = measure_exact_text_size(&pills.sample_label, pills.font_size, right_col_w);
            (pw, sz.width + pills.pill_horizontal_padding, sz.height + 2.0)
        } else {
            (45.0, 58.0, 16.3)
        };
        let mut row_x = prefix_w;
        let mut rows = 1usize;
        for _ in 0..pills.pill_count {
            if row_x > 0.0 && row_x + 6.0 + pill_w > right_col_w {
                rows += 1;
                row_x = pill_w;
            } else {
                row_x = if row_x > 0.0 {
                    row_x + 6.0 + pill_w
                } else {
                    pill_w
                };
            }
        }
        let rows_f = rows as f32;
        right_h += rows_f * pill_h + (rows_f - 1.0).max(0.0) * 4.0;
        right_items += 1;
    }

    if let Some(ref body) = spec.body_text
        && !body.is_empty()
    {
        let raw_body_h = if exact_shaping {
            measure_exact_text_height(body, s_body, right_col_w).max(line_h)
        } else {
            let approx_chars = (right_col_w / (s_body * 0.54)).max(12.0) as usize;
            let mut total_lines = 0usize;
            for line in body.split('\n') {
                let len = line.len();
                total_lines += if len == 0 {
                    1
                } else {
                    len.div_ceil(approx_chars)
                };
            }
            (total_lines.max(1) as f32) * line_h
        };
        let eff_body_h = if let Some(cap_h) = spec.body_max_collapsed_height
            && cap_h.is_finite()
            && cap_h > 0.0
            && raw_body_h > cap_h + 0.5
        {
            let toggle_h = (11.0 * scale).round() * 1.3 + 12.0;
            let visible_h = if spec.is_body_expanded {
                raw_body_h
            } else {
                cap_h
            };
            visible_h + toggle_h
        } else {
            raw_body_h
        };
        right_h += eff_body_h;
        right_items += 1;
    }

    if spec.footer_height > 0.0 {
        right_h += spec.footer_height;
        right_items += 1;
    }

    if right_items > 1 {
        right_h += ((right_items - 1) as f32) * right_spacing;
    }

    let body_zone_h = if has_media {
        if push_down {
            if right_items > 0 {
                media_h + header_body_gap + right_h
            } else {
                media_h
            }
        } else {
            media_h.max(right_h)
        }
    } else {
        right_h
    };

    let mut inner_h = top_header_h;
    if has_media || right_items > 0 {
        inner_h += header_body_gap + body_zone_h;
    }
    if spec.extra_children_height > 0.0 {
        inner_h += 12.0 + spec.extra_children_height;
    }

    let outer_h = (v_pad + inner_h).max(24.0);
    (width_len, card_outer_w, outer_h)
}

/// Renders a standard themed pill badge inside a [`UniversalCard`] header.
pub fn universal_card_pill<'a, Message: 'a>(
    label: impl Into<String>,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let p = *palette;
    container(
        text(label.into())
            .size(11)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(p.text_primary),
    )
    .padding([2, 6])
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_card_alt.into()),
        border: iced::Border {
            color: p.border_subtle,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

/// Renders a compact clickable badge pill inside a [`UniversalCard`] header.
pub fn universal_card_clickable_pill<'a, Message: Clone + 'a>(
    label: impl Into<String>,
    on_press: Message,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let p = *palette;
    button(
        text(label.into())
            .size(11)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([2, 6])
    .style(move |_theme, status| {
        let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
        iced::widget::button::Style {
            background: Some(if is_hovered { p.bg_card_hover } else { p.bg_card_alt }.into()),
            text_color: if is_hovered { p.accent } else { p.text_secondary },
            border: iced::Border {
                color: if is_hovered { p.accent } else { p.border_subtle },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    })
    .on_press(on_press)
    .boxed()
}

/// Renders a standard compact right-aligned action button (such as `"Open →"`) inside a
/// [`UniversalCard`] header.
pub fn universal_card_action_button<'a, Message: Clone + 'a>(
    label: impl Into<String>,
    on_press: Option<Message>,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let p = *palette;
    let mut btn = button(
        text(label.into())
            .size(12)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([4, 8])
    .style(move |_theme, status| {
        let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
        iced::widget::button::Style {
            background: Some(if is_hovered { p.bg_card_hover } else { p.bg_input }.into()),
            text_color: if is_hovered { p.accent } else { p.text_primary },
            border: iced::Border {
                color: if is_hovered { p.accent } else { p.border_color },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    });
    if let Some(msg) = on_press {
        btn = btn.on_press(msg);
    }
    btn.boxed()
}

/// Domain-neutral structured card builder arranging header metadata, right-aligned actions,
/// optional sub-headers, optional left or pushed-down media, heading/pills/body/footer column,
/// and optional nested child cards with alternating row backgrounds and semantic borders.
pub struct UniversalCard<'a, Message> {
    idx: usize,
    palette: AppPalette,
    card_id: Option<iced::widget::Id>,
    body_id: Option<iced::widget::Id>,
    width: Length,
    padding: Padding,
    is_compact: bool,
    font_scale: f32,
    is_focused: bool,
    is_matched: bool,
    semantic_border: Option<(Color, f32)>,
    background_override: Option<Color>,
    on_press: Option<Message>,
    on_middle_press: Option<Message>,
    header_items: Vec<Element<'a, Message>>,
    right_header_items: Vec<Element<'a, Message>>,
    sub_headers: Vec<Element<'a, Message>>,
    media: Option<Element<'a, Message>>,
    should_push_down_media: bool,
    heading: Option<(String, Option<Color>)>,
    pills_row: Option<Element<'a, Message>>,
    body: Option<Element<'a, Message>>,
    footer: Option<Element<'a, Message>>,
    extra_children: Vec<Element<'a, Message>>,
}

impl<'a, Message: Clone + 'a> UniversalCard<'a, Message> {
    pub fn new(idx: usize, palette: &AppPalette) -> Self {
        Self {
            idx,
            palette: *palette,
            card_id: None,
            body_id: None,
            width: Length::Fill,
            padding: Padding {
                top: 10.0,
                right: 14.0,
                bottom: 10.0,
                left: 14.0,
            },
            is_compact: false,
            font_scale: 1.0,
            is_focused: false,
            is_matched: false,
            semantic_border: None,
            background_override: None,
            on_press: None,
            on_middle_press: None,
            header_items: Vec::new(),
            right_header_items: Vec::new(),
            sub_headers: Vec::new(),
            media: None,
            should_push_down_media: false,
            heading: None,
            pills_row: None,
            body: None,
            footer: None,
            extra_children: Vec::new(),
        }
    }

    pub fn id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.card_id = Some(id.into());
        self
    }

    pub fn body_id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.body_id = Some(id.into());
        self
    }

    pub fn width(mut self, width: Length) -> Self {
        self.width = width;
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    pub fn compact(mut self, is_compact: bool) -> Self {
        self.is_compact = is_compact;
        if is_compact {
            self.padding = Padding {
                top: 8.0,
                right: 10.0,
                bottom: 8.0,
                left: 10.0,
            };
        }
        self
    }

    pub fn font_scale(mut self, font_scale: f32) -> Self {
        self.font_scale = font_scale.clamp(0.5, 3.0);
        self
    }

    pub fn focused(mut self, is_focused: bool) -> Self {
        self.is_focused = is_focused;
        self
    }

    pub fn matched(mut self, is_matched: bool) -> Self {
        self.is_matched = is_matched;
        self
    }

    pub fn semantic_border(mut self, border: Option<(Color, f32)>) -> Self {
        self.semantic_border = border;
        self
    }

    pub fn background_override(mut self, bg: Option<Color>) -> Self {
        self.background_override = bg;
        self
    }

    pub fn on_press(mut self, msg: Message) -> Self {
        self.on_press = Some(msg);
        self
    }

    pub fn on_press_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_press = msg;
        self
    }

    pub fn on_middle_press(mut self, msg: Message) -> Self {
        self.on_middle_press = Some(msg);
        self
    }

    pub fn on_middle_press_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_middle_press = msg;
        self
    }

    pub fn push_header_item(mut self, item: Element<'a, Message>) -> Self {
        self.header_items.push(item);
        self
    }

    pub fn push_right_header_item(mut self, item: Element<'a, Message>) -> Self {
        self.right_header_items.push(item);
        self
    }

    pub fn push_sub_header(mut self, sub: Element<'a, Message>) -> Self {
        self.sub_headers.push(sub);
        self
    }

    pub fn media(mut self, media: Element<'a, Message>, should_push_down: bool) -> Self {
        self.media = Some(media);
        self.should_push_down_media = should_push_down;
        self
    }

    /// Attaches a [`BuiltCardMedia`] created via [`crate::media::CardMedia::build`], automatically
    /// applying its `should_push_down` stacking rule.
    pub fn card_media(mut self, built: BuiltCardMedia<'a, Message>) -> Self {
        self.media = Some(built.element);
        self.should_push_down_media = built.should_push_down;
        self
    }

    pub fn heading(mut self, title: impl Into<String>, color_override: Option<Color>) -> Self {
        self.heading = Some((title.into(), color_override));
        self
    }

    pub fn pills_row(mut self, row_el: Element<'a, Message>) -> Self {
        self.pills_row = Some(row_el);
        self
    }

    pub fn body(mut self, body_el: Element<'a, Message>) -> Self {
        self.body = Some(body_el);
        self
    }

    /// Wraps `body_el` in a height-capped [`CollapsibleContainer`] using default `"▼ Show Full"` /
    /// `"▲ Collapse"` toggle labels.
    pub fn collapsible_body(
        self,
        body_el: Element<'a, Message>,
        max_height: f32,
        is_expanded: bool,
        on_toggle: Message,
    ) -> Self {
        let p = self.palette;
        let scale = self.font_scale;
        self.body(
            CollapsibleContainer::themed(body_el, max_height, is_expanded, on_toggle, &p, scale)
                .into_element(),
        )
    }

    /// Wraps `body_el` in a height-capped [`CollapsibleContainer`] tagged with `container_id`.
    pub fn collapsible_body_with_id(
        self,
        container_id: impl Into<iced::widget::Id>,
        body_el: Element<'a, Message>,
        max_height: f32,
        is_expanded: bool,
        on_toggle: Message,
    ) -> Self {
        let p = self.palette;
        let scale = self.font_scale;
        self.body(
            CollapsibleContainer::themed(body_el, max_height, is_expanded, on_toggle, &p, scale)
                .id(container_id)
                .into_element(),
        )
    }

    /// Wraps `body_el` in a height-capped [`CollapsibleContainer`] with custom `(expand_label, collapse_label)` labels.
    pub fn collapsible_body_with_labels(
        self,
        container_id: Option<iced::widget::Id>,
        body_el: Element<'a, Message>,
        max_height: f32,
        is_expanded: bool,
        labels: (impl Into<String>, impl Into<String>),
        on_toggle: Message,
    ) -> Self {
        let p = self.palette;
        let scale = self.font_scale;
        let btn = collapsible_toggle_button(
            is_expanded,
            labels.0,
            labels.1,
            on_toggle,
            &p,
            scale,
        );
        self.body(
            CollapsibleContainer::new(
                body_el,
                btn,
                max_height.max(0.0),
                is_expanded,
            )
            .id_maybe(container_id)
            .into_element(),
        )
    }

    /// Convenience alias exposing default expand/collapse labels.
    pub fn default_collapsible_labels() -> (&'static str, &'static str) {
        (
            DEFAULT_COLLAPSIBLE_EXPAND_LABEL,
            DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL,
        )
    }

    pub fn footer(mut self, footer_el: Element<'a, Message>) -> Self {
        self.footer = Some(footer_el);
        self
    }

    pub fn push_extra_child(mut self, child: Element<'a, Message>) -> Self {
        self.extra_children.push(child);
        self
    }

    pub fn into_element(mut self) -> Element<'a, Message> {
        let p = self.palette;
        let is_compact = self.is_compact;
        let scale = self.font_scale;
        let s_sub = ((if is_compact { 13.0 } else { 15.0 }) * scale).round();
        let header_body_gap = if is_compact { 6.0 } else { 8.0 };
        let col_gap = if is_compact { 10.0 } else { 12.0 };
        let right_spacing = if is_compact { 4.0 } else { 6.0 };

        if self.is_matched {
            let match_fg = contrast_text_on_highlight(&p);
            let match_pill = container(
                text("MATCH")
                    .size(10)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(match_fg),
            )
            .padding([1, 5])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.match_highlight.into()),
                border: iced::Border {
                    radius: 3.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .boxed();
            self.header_items.push(match_pill);
        }

        let header_row = row(self.header_items)
            .spacing(8)
            .align_y(Alignment::Center);

        let top_header_row: Element<'a, Message> = if self.right_header_items.is_empty() {
            header_row.wrap().boxed()
        } else {
            let right_row = row(self.right_header_items)
                .spacing(8)
                .align_y(Alignment::Center);
            row![
                container(header_row.wrap()).width(Length::Fill),
                right_row
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .boxed()
        };

        let mut top_header_col = column![top_header_row].spacing(2).width(Length::Fill);
        for sub in self.sub_headers {
            top_header_col = top_header_col.push(sub);
        }

        let mut right_col: iced::widget::Column<Element<'a, Message>> =
            column![].spacing(right_spacing).width(Length::Fill);
        let mut has_right_items = false;

        if let Some((heading_str, color_opt)) = self.heading
            && !heading_str.is_empty()
        {
            right_col = right_col.push(
                text(heading_str)
                    .size(s_sub)
                    .color(color_opt.unwrap_or(p.text_primary))
                    .boxed(),
            );
            has_right_items = true;
        }
        if let Some(pills_el) = self.pills_row {
            right_col = right_col.push(pills_el);
            has_right_items = true;
        }
        if let Some(body_el) = self.body {
            right_col = right_col.push(body_el);
            has_right_items = true;
        }
        if let Some(footer_el) = self.footer {
            right_col = right_col.push(footer_el);
            has_right_items = true;
        }

        let mut card_col = column![top_header_col.boxed()]
            .spacing(header_body_gap)
            .width(Length::Fill);

        if let Some(media_el) = self.media {
            if self.should_push_down_media {
                card_col = card_col.push(media_el);
                if has_right_items {
                    card_col = card_col.push(right_col.boxed());
                }
            } else if has_right_items {
                card_col = card_col.push(
                    row![media_el, right_col.boxed()]
                        .spacing(col_gap)
                        .align_y(Alignment::Start)
                        .width(Length::Fill)
                        .boxed(),
                );
            } else {
                card_col = card_col.push(media_el);
            }
        } else if has_right_items {
            card_col = card_col.push(right_col.boxed());
        }

        let (card_content, outer_padding): (Element<'a, Message>, Padding) =
            if let Some(b_id) = self.body_id {
                if self.extra_children.is_empty() {
                    let body_container = container(card_col)
                        .id(b_id)
                        .padding(self.padding)
                        .width(Length::Fill)
                        .boxed();
                    (body_container, 0.0.into())
                } else {
                    let body_container = container(card_col)
                        .id(b_id)
                        .padding(Padding {
                            top: self.padding.top,
                            right: 0.0,
                            bottom: 0.0,
                            left: 0.0,
                        })
                        .width(Length::Fill)
                        .boxed();
                    let extra_col = column(self.extra_children)
                        .spacing(6)
                        .width(Length::Fill);
                    let extra_container = container(extra_col)
                        .padding(Padding {
                            top: 0.0,
                            right: 0.0,
                            bottom: self.padding.bottom,
                            left: 0.0,
                        })
                        .width(Length::Fill)
                        .boxed();
                    (
                        column![body_container, extra_container]
                            .spacing(12)
                            .width(Length::Fill)
                            .boxed(),
                        Padding {
                            top: 0.0,
                            right: self.padding.right,
                            bottom: 0.0,
                            left: self.padding.left,
                        },
                    )
                }
            } else if self.extra_children.is_empty() {
                (card_col.boxed(), self.padding)
            } else {
                let extra_col = column(self.extra_children)
                    .spacing(6)
                    .width(Length::Fill)
                    .boxed();
                (
                    column![card_col.boxed(), extra_col]
                        .spacing(12)
                        .width(Length::Fill)
                        .boxed(),
                    self.padding,
                )
            };

        let bg = self.background_override.unwrap_or(if self.idx.is_multiple_of(2) {
            p.bg_card
        } else {
            p.bg_card_alt
        });

        let (border_color, border_width) = if self.is_focused {
            (p.accent, 2.0)
        } else if self.is_matched {
            (p.match_highlight, 2.0)
        } else if let Some((sem_col, sem_w)) = self.semantic_border {
            (sem_col, sem_w)
        } else {
            (p.border_color, 1.0)
        };
        let card_radius = if is_compact { 4.0 } else { 6.0 };

        let mut outer = container(card_content)
            .padding(outer_padding)
            .width(self.width)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(bg.into()),
                border: iced::Border {
                    color: border_color,
                    width: border_width,
                    radius: card_radius.into(),
                },
                ..Default::default()
            });

        if let Some(id) = self.card_id {
            outer = outer.id(id);
        }

        if self.on_press.is_some() || self.on_middle_press.is_some() {
            let mut area = mouse_area(outer);
            if let Some(msg) = self.on_press {
                area = area.on_press(msg);
            }
            if let Some(mid) = self.on_middle_press {
                area = area.on_middle_press(mid);
            }
            if is_compact {
                area = area.interaction(iced::mouse::Interaction::Pointer);
            }
            area.boxed()
        } else {
            outer.boxed()
        }
    }
}
