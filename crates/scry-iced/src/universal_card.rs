//! Domain-neutral `UniversalCard` builder, `cosmic_text` exact text-shaping measurement helpers,
//! and Iced wrappers over [`scry_core::UniversalCardSpec`] geometry calculation.

use scry_core::{CardOuterWidth, CardWidthMode, Size2D};
use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Color, Element, Length, Padding, Size, Widget};

pub use scry_core::{
    CardActionSpec, CardActionTone, CardBadgeSpec, CardMediaSpec, CardPadding,
    CollapsedCardStubSpec, DEFAULT_COLLAPSED_STUB_EXPAND_LABEL,
    DEFAULT_EXPANDED_STUB_COLLAPSE_LABEL, HeaderItemSpec, MIN_NESTED_CARD_WIDTH_PX,
    MULTI_MEDIA_ITEM_GAP, NESTED_CARD_RAIL_INDENT, NESTED_CARD_RAIL_INDENT_PX,
    NESTED_CARD_RAIL_OVERHEAD_PX, NESTED_CARD_RAIL_WIDTH, NestedCardWidthTree, TextMeasurer,
    UniversalCardSpec, WrappedPillsSpec, child_nested_avail_width,
    compute_nested_card_outer_width, nested_card_rail_overhead, resolve_nested_tree_outer_widths,
};

use crate::collapsible::{
    CollapsibleContainer, DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL, DEFAULT_COLLAPSIBLE_EXPAND_LABEL,
    collapsible_toggle_button,
};
use crate::media::BuiltCardMedia;
use crate::theme::{AppPalette, contrast_text_on_highlight};

/// Converts a toolkit-free [`CardPadding`] into an [`iced::Padding`].
pub fn card_padding_to_iced(padding: CardPadding) -> Padding {
    Padding {
        top: padding.top,
        right: padding.right,
        bottom: padding.bottom,
        left: padding.left,
    }
}

/// Converts an [`iced::Padding`] into a toolkit-free [`CardPadding`].
pub fn card_padding_from_iced(padding: Padding) -> CardPadding {
    CardPadding {
        top: padding.top,
        right: padding.right,
        bottom: padding.bottom,
        left: padding.left,
    }
}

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

/// [`TextMeasurer`] adapter backed by `iced`'s `cosmic_text` paragraph shaper.
#[derive(Debug, Clone, Copy, Default)]
pub struct IcedTextMeasurer;

impl TextMeasurer for IcedTextMeasurer {
    fn measure_text(&self, text_str: &str, font_size: f32, max_width: f32) -> Size2D {
        let sz = measure_exact_text_size(text_str, font_size, max_width);
        Size2D::new(sz.width, sz.height)
    }
}

/// Computes the exact natural outer pixel width for a [`UniversalCard`] under [`CardWidthMode::Tight`].
pub fn compute_universal_card_width(
    spec: &UniversalCardSpec<'_>,
    avail_stream_w: f32,
    max_card_width: f32,
) -> f32 {
    scry_core::compute_universal_card_width(
        spec,
        avail_stream_w,
        max_card_width,
        Some(&IcedTextMeasurer),
    )
}

/// Computes `(Length, outer_width_px, outer_height_px)` for a [`UniversalCard`] from its paired
/// [`UniversalCardSpec`], using exact `cosmic_text` shaping when `exact_shaping == true` and fast
/// zero-allocation arithmetic line-wrapping outside the lookahead window on massive streams.
pub fn compute_universal_card_geometry(
    spec: &UniversalCardSpec<'_>,
    mode: CardWidthMode,
    max_card_width: f32,
    viewport_width: f32,
    viewport_height: f32,
    horizontal_stream_padding: f32,
    exact_shaping: bool,
) -> (Length, f32, f32) {
    let (outer_w_kind, card_outer_w, outer_h) = scry_core::compute_universal_card_geometry(
        spec,
        mode,
        max_card_width,
        viewport_width,
        viewport_height,
        horizontal_stream_padding,
        exact_shaping,
        Some(&IcedTextMeasurer),
    );
    let width_len = match outer_w_kind {
        CardOuterWidth::Fill => Length::Fill,
        CardOuterWidth::Fixed(w) => Length::Fixed(w),
    };
    (width_len, card_outer_w, outer_h)
}

/// Resolves the `(Length, outer_width_px)` pair for a mounted stream card under `mode`, reusing
/// `cached_exact` in [`CardWidthMode::Tight`] and only calling `spec_for_item` on a cache miss.
#[allow(clippy::too_many_arguments)]
pub fn resolve_stream_card_width<'s>(
    mode: CardWidthMode,
    max_card_width: f32,
    viewport_width: f32,
    viewport_height: f32,
    horizontal_stream_padding: f32,
    cached_exact: Option<(f32, f32)>,
    spec_for_item: impl FnOnce() -> UniversalCardSpec<'s>,
) -> (Length, f32) {
    match mode {
        CardWidthMode::Expand => (
            Length::Fill,
            (viewport_width - horizontal_stream_padding).max(200.0),
        ),
        CardWidthMode::Fixed => {
            let avail = (viewport_width - horizontal_stream_padding).max(200.0);
            let fw = if max_card_width > 0.0 {
                avail.min(max_card_width.max(220.0))
            } else {
                avail
            };
            (Length::Fixed(fw), fw)
        }
        CardWidthMode::Tight => {
            if let Some((w, _)) = cached_exact.filter(|&(w, _)| w > 0.0) {
                (Length::Fixed(w), w)
            } else {
                let spec = spec_for_item();
                let (len_v, w, _) = compute_universal_card_geometry(
                    &spec,
                    mode,
                    max_card_width,
                    viewport_width,
                    viewport_height,
                    horizontal_stream_padding,
                    true,
                );
                (len_v, w)
            }
        }
    }
}

/// Renders a standard themed pill badge inside a [`UniversalCard`] header.
pub fn universal_card_pill<'a, Message: 'a>(
    label: impl Into<String>,
    palette: &AppPalette,
) -> Element<'a, Message> {
    universal_card_pill_scaled(label, 1.0, palette)
}

/// Renders a font-scaled themed pill badge inside a [`UniversalCard`] header.
pub fn universal_card_pill_scaled<'a, Message: 'a>(
    label: impl Into<String>,
    font_scale: f32,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let p = *palette;
    let sz = scry_core::scaled_font_pt(11.0, font_scale);
    container(
        text(label.into())
            .size(sz)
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
    universal_card_clickable_pill_scaled(label, 1.0, on_press, palette)
}

fn universal_card_clickable_pill_style(
    p: AppPalette,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let is_hovered = matches!(
        status,
        iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
    );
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
}

/// Renders a scaled compact clickable badge pill with a leading [`scry_core::IconId`] SVG icon
/// inside a [`UniversalCard`] header.
pub fn universal_card_clickable_icon_pill_scaled<'a, Message: Clone + 'a>(
    id: scry_core::IconId,
    label: impl Into<String>,
    font_scale: f32,
    on_press: Message,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let p = *palette;
    let sz = scry_core::scaled_font_pt(11.0, font_scale);
    button(
        row![
            crate::icons::icon(id, sz, p.text_secondary),
            text(label.into())
                .size(sz)
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding([2, 6])
    .style(move |_theme, status| universal_card_clickable_pill_style(p, status))
    .on_press(on_press)
    .boxed()
}

/// Renders a scaled compact clickable badge pill inside a [`UniversalCard`] header.
pub fn universal_card_clickable_pill_scaled<'a, Message: Clone + 'a>(
    label: impl Into<String>,
    font_scale: f32,
    on_press: Message,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let p = *palette;
    let sz = scry_core::scaled_font_pt(11.0, font_scale);
    button(
        text(label.into())
            .size(sz)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([2, 6])
    .style(move |_theme, status| universal_card_clickable_pill_style(p, status))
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
    universal_card_action_button_scaled(label, 1.0, on_press, palette)
}

/// Renders a font-scaled compact right-aligned action button inside a [`UniversalCard`] header.
pub fn universal_card_action_button_scaled<'a, Message: Clone + 'a>(
    label: impl Into<String>,
    font_scale: f32,
    on_press: Option<Message>,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let p = *palette;
    let sz = scry_core::scaled_font_pt(12.0, font_scale);
    let mut btn = button(
        text(label.into())
            .size(sz)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([4, 8])
    .style(move |_theme, status| {
        let is_disabled = matches!(status, iced::widget::button::Status::Disabled);
        let is_hovered = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        iced::widget::button::Style {
            background: Some(if is_hovered { p.bg_card_hover } else { p.bg_input }.into()),
            text_color: if is_disabled {
                p.text_muted
            } else if is_hovered {
                p.accent
            } else {
                p.text_primary
            },
            border: iced::Border {
                color: if is_disabled {
                    p.border_subtle
                } else if is_hovered {
                    p.accent
                } else {
                    p.border_color
                },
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

/// Renders a compact, borderless root-card selection checkbox (`☐` / `✓`) inside a
/// [`UniversalCard`] header with a fixed-width centered glyph slot so toggling between `☐` and `✓`
/// never shifts sibling header items horizontally.
pub fn universal_card_selection_checkbox<'a, Message: Clone + 'a>(
    is_selected: bool,
    font_scale: f32,
    on_toggle: Message,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let p = *palette;
    let scale = font_scale.clamp(0.5, 3.0);
    let glyph_size = scry_core::scaled_font_pt(11.0, font_scale);
    let pad = (2.0 * scale).round();
    let glyph_slot_w = (glyph_size + 2.0).ceil();
    button(
        container(
            text(if is_selected { "✓" } else { "☐" })
                .size(glyph_size)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .width(Length::Fixed(glyph_slot_w))
        .center_x(Length::Fixed(glyph_slot_w)),
    )
    .padding([pad, pad])
    .style(move |_theme, status| {
        let is_hovered = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        let bg = if is_selected {
            Some(if is_hovered { p.accent_hover } else { p.accent })
        } else if is_hovered {
            Some(p.bg_card_hover)
        } else {
            None
        };
        let fg = if let Some(fill) = bg.filter(|_| is_selected) {
            crate::theme::contrast_text_on_color(&p, fill)
        } else if is_hovered {
            p.text_primary
        } else {
            p.text_secondary
        };
        iced::widget::button::Style {
            background: bg.map(Into::into),
            text_color: fg,
            border: iced::Border {
                color: iced::Color::TRANSPARENT,
                width: 0.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        }
    })
    .on_press(on_toggle)
    .boxed()
}

/// Descriptor for a single media attachment slot inside an Iced [`UniversalCard`].
pub struct IcedMediaItem<'a, Message> {
    pub element: Element<'a, Message>,
    pub should_push_down: bool,
    pub is_active: bool,
    pub on_select: Option<Message>,
}

/// Domain-neutral structured card builder arranging header metadata, right-aligned actions,
/// optional sub-headers, optional left or pushed-down media (`0..N` slots), heading/pills/body/footer
/// column, and optional nested child cards with alternating row backgrounds and semantic borders.
pub struct UniversalCard<'a, Message> {
    idx: usize,
    palette: AppPalette,
    card_id: Option<iced::widget::Id>,
    body_id: Option<iced::widget::Id>,
    width: Length,
    padding: Padding,
    is_compact: bool,
    pointer_cursor: bool,
    font_scale: f32,
    is_focused: bool,
    is_matched: bool,
    for_screenshot: bool,
    semantic_border: Option<(Color, f32)>,
    background_override: Option<Color>,
    selectable: Option<(bool, Message)>,
    collapsed_stub: Option<(String, Message)>,
    expanded_stub_collapse: Option<Message>,
    on_press: Option<Message>,
    on_alt_press: Option<Message>,
    on_middle_press: Option<Message>,
    modifiers: iced::keyboard::Modifiers,
    header_items: Vec<Element<'a, Message>>,
    right_header_items: Vec<Element<'a, Message>>,
    sub_headers: Vec<Element<'a, Message>>,
    media_items: Vec<IcedMediaItem<'a, Message>>,
    media_after_body: Option<Element<'a, Message>>,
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
            pointer_cursor: false,
            font_scale: 1.0,
            is_focused: false,
            is_matched: false,
            for_screenshot: false,
            semantic_border: None,
            background_override: None,
            selectable: None,
            collapsed_stub: None,
            expanded_stub_collapse: None,
            on_press: None,
            on_alt_press: None,
            on_middle_press: None,
            modifiers: iced::keyboard::Modifiers::empty(),
            header_items: Vec::new(),
            right_header_items: Vec::new(),
            sub_headers: Vec::new(),
            media_items: Vec::new(),
            media_after_body: None,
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
            self.pointer_cursor = true;
            self.padding = Padding {
                top: 8.0,
                right: 10.0,
                bottom: 8.0,
                left: 10.0,
            };
        }
        self
    }

    pub fn pointer_cursor(mut self, pointer: bool) -> Self {
        self.pointer_cursor = pointer;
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

    pub fn for_screenshot(mut self, for_screenshot: bool) -> Self {
        self.for_screenshot = for_screenshot;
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

    pub fn selectable(mut self, is_selected: bool, on_toggle: Message) -> Self {
        if self.on_alt_press.is_none() {
            self.on_alt_press = Some(on_toggle.clone());
        }
        self.selectable = Some((is_selected, on_toggle));
        self
    }

    pub fn selectable_maybe(mut self, state: Option<(bool, Message)>) -> Self {
        if let Some((_, ref on_toggle)) = state
            && self.on_alt_press.is_none()
        {
            self.on_alt_press = Some(on_toggle.clone());
        }
        self.selectable = state;
        self
    }

    /// Configures this [`UniversalCard`] as a compact single-row collapsed filter stub
    /// (`Filtered … — activate to expand` with `IconId::VolumeXmark`), wiring both card click and a right-aligned
    /// `"Expand"` button to `on_expand`.
    pub fn collapsed_stub(mut self, stub: CollapsedCardStubSpec<'_>, on_expand: Message) -> Self {
        let lbl = stub.format_label();
        self.is_compact = true;
        self.padding.top = 6.0;
        self.padding.bottom = 6.0;
        self.header_items.clear();
        self.right_header_items.clear();
        self.sub_headers.clear();
        self.media_items.clear();
        self.media_after_body = None;
        self.heading = None;
        self.pills_row = None;
        self.body = None;
        self.footer = None;
        self.extra_children.clear();
        self.collapsed_stub = Some((lbl, on_expand.clone()));
        self.on_press = Some(on_expand);
        self
    }

    /// Attaches a compact `IconId::VolumeXmark` + `"Collapse"` header pill on a card that was expanded from a
    /// collapsed filter stub so the user can re-collapse it inline.
    pub fn expanded_filter_stub(mut self, on_collapse: Message) -> Self {
        self.expanded_stub_collapse = Some(on_collapse);
        self
    }

    pub fn expanded_filter_stub_maybe(mut self, on_collapse: Option<Message>) -> Self {
        self.expanded_stub_collapse = on_collapse;
        self
    }

    pub fn on_alt_press(mut self, msg: Message) -> Self {
        self.on_alt_press = Some(msg);
        self
    }

    pub fn on_alt_press_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_alt_press = msg;
        self
    }

    pub fn modifiers(mut self, modifiers: iced::keyboard::Modifiers) -> Self {
        self.modifiers = modifiers;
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
        self.media_items.clear();
        self.media_items.push(IcedMediaItem {
            element: media,
            should_push_down,
            is_active: false,
            on_select: None,
        });
        self
    }

    /// Attaches a [`BuiltCardMedia`] created via [`crate::media::CardMedia::build`], automatically
    /// applying its `should_push_down` stacking rule.
    pub fn card_media(mut self, built: BuiltCardMedia<'a, Message>) -> Self {
        self.media_items.clear();
        self.media_items.push(IcedMediaItem {
            element: built.element,
            should_push_down: built.should_push_down,
            is_active: false,
            on_select: None,
        });
        self
    }

    pub fn push_media_item(
        mut self,
        element: Element<'a, Message>,
        should_push_down: bool,
        is_active: bool,
        on_select: Option<Message>,
    ) -> Self {
        self.media_items.push(IcedMediaItem {
            element,
            should_push_down,
            is_active,
            on_select,
        });
        self
    }

    pub fn push_card_media(
        self,
        built: BuiltCardMedia<'a, Message>,
        is_active: bool,
        on_select: Option<Message>,
    ) -> Self {
        self.push_media_item(built.element, built.should_push_down, is_active, on_select)
    }

    pub fn media_items(mut self, items: impl IntoIterator<Item = IcedMediaItem<'a, Message>>) -> Self {
        self.media_items = items.into_iter().collect();
        self
    }

    /// Attaches a media element rendered directly below the card's body text (and above its footer).
    pub fn media_after_body(mut self, media: Element<'a, Message>) -> Self {
        self.media_after_body = Some(media);
        self
    }

    /// Attaches a [`crate::media_grid::BuiltCardMediaGrid`], automatically routing to
    /// [`Self::media_after_body`] when `built.after_body` is `true` or pushed-down [`Self::media`] otherwise.
    pub fn card_media_grid(
        mut self,
        built: crate::media_grid::BuiltCardMediaGrid<'a, Message>,
    ) -> Self {
        if built.after_body {
            self.media_after_body = Some(built.element);
        } else {
            self.media_items.clear();
            self.media_items.push(IcedMediaItem {
                element: built.element,
                should_push_down: true,
                is_active: false,
                on_select: None,
            });
        }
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

    /// Appends an inline nested child card wrapped in a depth-indented vertical connector rail,
    /// highlighting the rail in `palette.accent` when `is_focused && !self.for_screenshot`.
    pub fn push_nested_child(
        self,
        child: impl Into<Element<'a, Message>>,
        row_width: Length,
        is_focused: bool,
    ) -> Self {
        let rail = universal_card_nested_rail(
            child,
            row_width,
            is_focused,
            self.for_screenshot,
            &self.palette,
        );
        self.push_extra_child(rail)
    }

    pub fn into_element(mut self) -> Element<'a, Message> {
        let p = self.palette;
        let is_compact = self.is_compact;
        let scale = self.font_scale;
        let s_sub = ((if is_compact { 13.0 } else { 15.0 }) * scale).round();
        let header_body_gap = if is_compact { 6.0 } else { 8.0 };
        let col_gap = if is_compact { 10.0 } else { 12.0 };
        let right_spacing = if is_compact { 4.0 } else { 6.0 };

        if let Some((stub_lbl, on_expand)) = self.collapsed_stub.take() {
            self.header_items.clear();
            self.right_header_items.clear();
            let sz = (12.0 * scale).round();
            self.header_items.push(crate::icons::icon_label(
                scry_core::IconId::VolumeXmark,
                sz,
                p.text_muted,
                stub_lbl,
                sz,
                p.text_muted,
            ));
            if !self.for_screenshot {
                self.right_header_items
                    .push(universal_card_clickable_pill_scaled(
                        DEFAULT_COLLAPSED_STUB_EXPAND_LABEL,
                        scale,
                        on_expand,
                        &p,
                    ));
            }
        }

        let is_selected_card = !self.for_screenshot
            && self.selectable.as_ref().is_some_and(|(sel, _)| *sel);
        if !self.for_screenshot
            && let Some((is_sel, toggle_msg)) = self.selectable.take()
        {
            let chk = universal_card_selection_checkbox(is_sel, scale, toggle_msg, &p);
            self.header_items.insert(0, chk);
        }

        if !self.for_screenshot
            && let Some(collapse_msg) = self.expanded_stub_collapse.take()
        {
            self.header_items
                .push(universal_card_clickable_icon_pill_scaled(
                    scry_core::IconId::VolumeXmark,
                    DEFAULT_EXPANDED_STUB_COLLAPSE_LABEL,
                    scale,
                    collapse_msg,
                    &p,
                ));
        }

        if self.is_matched && !self.for_screenshot {
            let match_fg = contrast_text_on_highlight(&p);
            let match_pill = container(
                text("MATCH")
                    .size((10.0 * scale).round())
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
                    .font(iced::Font {
                        weight: iced::font::Weight::Bold,
                        ..iced::Font::DEFAULT
                    })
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
        if let Some(after_el) = self.media_after_body {
            right_col = right_col.push(after_el);
            has_right_items = true;
        }
        if let Some(footer_el) = self.footer {
            right_col = right_col.push(footer_el);
            has_right_items = true;
        }

        let mut card_col = column![top_header_col.boxed()]
            .spacing(header_body_gap)
            .width(Length::Fill);

        if !self.media_items.is_empty() {
            let push_down = self.media_items.iter().any(|m| m.should_push_down);
            let for_shot = self.for_screenshot;
            let media_el: Element<'a, Message> = if self.media_items.len() == 1
                && !self.media_items[0].is_active
                && self.media_items[0].on_select.is_none()
            {
                self.media_items.pop().map_or_else(
                    || iced::widget::Space::new().boxed(),
                    |it| it.element,
                )
            } else {
                let mut slots = Vec::with_capacity(self.media_items.len());
                for item in self.media_items {
                    let show_active = item.is_active && !for_shot;
                    let framed: Element<'a, Message> = container(item.element)
                        .padding(0)
                        .style(move |_theme| iced::widget::container::Style {
                            border: iced::Border {
                                color: if show_active {
                                    p.accent
                                } else {
                                    Color::TRANSPARENT
                                },
                                width: if show_active { 2.0 } else { 0.0 },
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        })
                        .boxed();
                    let slot_el = if !for_shot && item.on_select.is_some() {
                        UniversalCardMouseArea {
                            child: framed,
                            on_press: item.on_select,
                            on_alt_press: None,
                            on_middle_press: None,
                            alt_held: self.modifiers.alt(),
                            pointer_interaction: false,
                        }
                        .boxed()
                    } else {
                        framed
                    };
                    slots.push(slot_el);
                }
                column(slots)
                    .spacing(MULTI_MEDIA_ITEM_GAP)
                    .align_x(Alignment::Start)
                    .boxed()
            };

            if push_down {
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

        let (border_color, border_width) = if self.is_focused && !self.for_screenshot {
            (p.accent, 2.0)
        } else if self.is_matched && !self.for_screenshot {
            (p.match_highlight, 2.0)
        } else if let Some((sem_col, sem_w)) = self.semantic_border {
            (sem_col, sem_w)
        } else if is_selected_card {
            (p.accent, 1.5)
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

        let show_pointer = is_compact || self.pointer_cursor;
        if !self.for_screenshot
            && (self.on_press.is_some()
                || self.on_alt_press.is_some()
                || self.on_middle_press.is_some())
        {
            UniversalCardMouseArea {
                child: outer.boxed(),
                on_press: self.on_press,
                on_alt_press: self.on_alt_press,
                on_middle_press: self.on_middle_press,
                alt_held: self.modifiers.alt(),
                pointer_interaction: show_pointer,
            }
            .boxed()
        } else {
            outer.boxed()
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct UniversalCardMouseState {
    click: crate::rich_text::DeferredClickState,
}

struct UniversalCardMouseArea<'a, Message> {
    child: Element<'a, Message>,
    on_press: Option<Message>,
    on_alt_press: Option<Message>,
    on_middle_press: Option<Message>,
    alt_held: bool,
    pointer_interaction: bool,
}

impl<'a, Message> iced::advanced::widget::Meta for UniversalCardMouseArea<'a, Message> {}

impl<'a, Message: Clone> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for UniversalCardMouseArea<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<UniversalCardMouseState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(UniversalCardMouseState::default())
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.child));
    }

    fn size(&self) -> Size<Length> {
        self.child.size()
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        self.child.layout(&mut tree.children[0], renderer, limits);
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
        self.child
            .operate(&mut tree.children[0], layout, viewport, renderer, operation);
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
        tree.state
            .downcast_mut::<UniversalCardMouseState>()
            .click
            .observe_modifiers(event);
        self.child.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
        let st = tree.state.downcast_mut::<UniversalCardMouseState>();
        match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
            | iced::Event::Touch(iced::touch::Event::FingerPressed { .. }) => {
                let press_pos = match event {
                    iced::Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => {
                        Some(*position)
                    }
                    _ => cursor.position(),
                };
                // Alt+Click is reserved for multi-select (`on_alt_press`) on outer
                // selectable cards; always suppress deferred `on_press` while Alt is
                // held so nested cards/media slots never double-fire on release.
                let alt_active = self.alt_held || st.click.alt_held();
                if alt_active
                    && !shell.is_event_captured()
                    && let Some(pos) = press_pos
                    && layout.bounds().contains(pos)
                {
                    st.click.clear();
                    if let Some(ref alt_msg) = self.on_alt_press {
                        shell.publish(alt_msg.clone());
                        shell.capture_event();
                    }
                } else {
                    // Do NOT capture ButtonPressed(Left) so iced_winit's native TextSelection
                    // can begin drag-selecting across selectable `rich_text` children.
                    st.click
                        .record_press(event, cursor, layout.bounds(), shell.is_event_captured());
                }
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Middle))
                if !shell.is_event_captured() && cursor.is_over(layout.bounds()) =>
            {
                if !crate::media::take_iced_middle_over_full_res_media()
                    && let Some(ref mid) = self.on_middle_press
                {
                    shell.publish(mid.clone());
                    shell.capture_event();
                }
            }
            _ => {
                if st.click.handle_release_or_cancel(
                    event,
                    cursor,
                    layout,
                    viewport,
                    renderer,
                    &mut self.child,
                    &mut tree.children[0],
                    shell.is_event_captured(),
                    self.on_press.is_some(),
                ) && let Some(ref msg) = self.on_press
                {
                    shell.publish(msg.clone());
                    shell.capture_event();
                }
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        let child_interaction = self.child.mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        );
        if child_interaction != iced::advanced::mouse::Interaction::None {
            child_interaction
        } else if self.pointer_interaction && cursor.is_over(layout.bounds()) {
            iced::advanced::mouse::Interaction::Pointer
        } else {
            iced::advanced::mouse::Interaction::None
        }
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
        self.child.draw(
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
        window: Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.child.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
            window,
        )
    }
}

/// Resolves the vertical connector rail color for an inline nested reply card, suppressing active
/// focus highlight chrome when `for_screenshot == true`.
pub fn nested_card_rail_color(
    is_focused: bool,
    for_screenshot: bool,
    palette: &AppPalette,
) -> Color {
    if is_focused && !for_screenshot {
        palette.accent
    } else {
        palette.border_subtle
    }
}

/// Resolves a theme-harmonized recessed surface color for an inline nested reply card or embedded
/// quote sub-card via [`scry_core::nested_card_surface_rgba`] (guaranteeing exact bit-for-bit
/// parity with `scry-egui` across all dark, light, and translucent custom themes).
pub fn nested_card_surface(palette: &AppPalette, is_alt: bool) -> Color {
    let [r, g, b, a] = scry_core::nested_card_surface_rgba(
        palette.bg_base.into_rgba8(),
        palette.bg_card.into_rgba8(),
        palette.bg_card_alt.into_rgba8(),
        palette.bg_card_hover.into_rgba8(),
        is_alt,
    );
    Color::from_rgba8(r, g, b, f32::from(a) / 255.0)
}

/// Renders the unified inline nested-reply close (`×`) button shared across plugins:
/// calm neutral card fill + `border_subtle` + `text_muted` icon at rest, transitioning to
/// `bg_card_hover` + `danger` border + `danger` icon on hover/press.
pub fn nested_card_close_button<'a, Message: 'a + Clone>(
    icon_px: f32,
    palette: &AppPalette,
    on_press: Message,
) -> Element<'a, Message> {
    let p_copy = *palette;
    let btn = iced::widget::button(crate::icons::hover_icon(
        scry_core::IconId::Xmark,
        icon_px,
        p_copy.text_muted,
        p_copy.danger,
    ))
    .padding([3, 6])
    .style(move |_theme, status| {
        let hov = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        iced::widget::button::Style {
            background: Some(
                if hov {
                    p_copy.bg_card_hover
                } else {
                    p_copy.bg_card
                }
                .into(),
            ),
            text_color: if hov { p_copy.danger } else { p_copy.text_muted },
            border: iced::Border {
                color: if hov {
                    p_copy.danger
                } else {
                    p_copy.border_subtle
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    })
    .on_press(on_press)
    .boxed();
    crate::icons::with_tooltip(btn, "Close", palette)
}

/// Wraps an inline nested reply card in a depth-indented (`NESTED_CARD_RAIL_INDENT`) vertical
/// connector rail that shrinks cleanly inside unbounded vertical `Scrollable` limits.
pub fn universal_card_nested_rail<'a, Message: 'a>(
    child: impl Into<Element<'a, Message>>,
    row_width: Length,
    is_focused: bool,
    for_screenshot: bool,
    palette: &AppPalette,
) -> Element<'a, Message> {
    universal_card_nested_rail_with_indent(
        child,
        NESTED_CARD_RAIL_INDENT,
        row_width,
        is_focused,
        for_screenshot,
        palette,
    )
}

/// Wraps an inline nested reply card in a custom-width (`indent_width`) vertical connector rail.
pub fn universal_card_nested_rail_with_indent<'a, Message: 'a>(
    child: impl Into<Element<'a, Message>>,
    indent_width: f32,
    row_width: Length,
    is_focused: bool,
    for_screenshot: bool,
    palette: &AppPalette,
) -> Element<'a, Message> {
    NestedCardRail {
        child: child.into(),
        indent_width: indent_width.max(4.0),
        row_width,
        rail_color: nested_card_rail_color(is_focused, for_screenshot, palette),
        rail_width: NESTED_CARD_RAIL_WIDTH,
    }
    .boxed()
}

struct NestedCardRailTag;

struct NestedCardRail<'a, Message> {
    child: Element<'a, Message>,
    indent_width: f32,
    row_width: Length,
    rail_color: Color,
    rail_width: f32,
}

impl<Message> iced::advanced::widget::Meta for NestedCardRail<'_, Message> {}

impl<Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for NestedCardRail<'_, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<NestedCardRailTag>()
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.row_width, Length::Shrink)
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.child));
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        let indent = self.indent_width.max(4.0);
        let row_limits = limits.width(self.row_width).height(Length::Shrink);
        let child_limits = row_limits.shrink(Size::new(indent, 0.0));
        self.child
            .layout(&mut tree.children[0], renderer, &child_limits);
        let child_size = tree.children[0].size;
        tree.children[0].translation = iced::Vector::new(indent, 0.0);

        tree.size = row_limits.resolve(
            self.row_width,
            Length::Shrink,
            Size::new(indent + child_size.width, child_size.height),
        );
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        operation.traverse(&mut |operation| {
            let mut iter = layout.iter_mut(&mut tree.children);
            if let Some((child_layout, child_tree)) = iter.next() {
                self.child
                    .operate(child_tree, child_layout, viewport, renderer, operation);
            }
        });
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
        let mut iter = layout.iter_mut(&mut tree.children);
        if let Some((child_layout, child_tree)) = iter.next() {
            self.child.update(
                child_tree,
                event,
                child_layout,
                cursor,
                renderer,
                shell,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        let mut iter = layout.iter(&tree.children);
        if let Some((child_layout, child_tree)) = iter.next() {
            self.child.mouse_interaction(
                child_tree,
                child_layout,
                cursor,
                viewport,
                renderer,
            )
        } else {
            iced::advanced::mouse::Interaction::None
        }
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
        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        if bounds.height > 2.0 {
            use iced::advanced::Renderer as _;
            let rail_x = bounds.x + ((self.indent_width - self.rail_width) * 0.5).max(2.0).round();
            let rail_y = bounds.y + 2.0;
            let rail_h = (bounds.height - 4.0).max(1.0);
            renderer.fill_quad(
                iced::advanced::renderer::Quad {
                    bounds: iced::Rectangle {
                        x: rail_x,
                        y: rail_y,
                        width: self.rail_width,
                        height: rail_h,
                    },
                    border: iced::Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: (self.rail_width * 0.5).into(),
                    },
                    shadow: iced::Shadow::default(),
                    snap: true,
                },
                self.rail_color,
            );
        }
        let mut iter = layout.iter(&tree.children);
        if let Some((child_layout, child_tree)) = iter.next() {
            self.child.draw(
                child_tree,
                renderer,
                theme,
                style,
                child_layout,
                cursor,
                viewport,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
        window: Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let mut iter = layout.iter_mut(&mut tree.children);
        if let Some((child_layout, child_tree)) = iter.next() {
            self.child.overlay(
                child_tree,
                child_layout,
                renderer,
                viewport,
                translation,
                window,
            )
        } else {
            Vec::new()
        }
    }
}

/// Renders a horizontal row of declarative [`CardBadgeSpec`] pills for a [`UniversalCard`].
pub fn universal_card_badge_row<'a, M: 'a>(
    badges: &[CardBadgeSpec],
    palette: &AppPalette,
) -> Element<'a, M> {
    universal_card_badge_row_scaled(badges, 1.0, palette)
}

/// Renders a font-scaled horizontal row of declarative [`CardBadgeSpec`] pills.
pub fn universal_card_badge_row_scaled<'a, M: 'a>(
    badges: &[CardBadgeSpec],
    font_scale: f32,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let icon_pt = scry_core::scaled_font_pt(10.5, font_scale);
    let label_pt = scry_core::scaled_font_pt(11.0, font_scale);
    let items: Vec<Element<'a, M>> = badges
        .iter()
        .map(|b| {
            let (bg, fg) = match b.tone {
                CardActionTone::Neutral => (p.bg_input, p.text_secondary),
                CardActionTone::Accent => (p.accent, crate::theme::contrast_text_on_color(&p, p.accent)),
                CardActionTone::Success => (
                    p.accent_green,
                    crate::theme::contrast_text_on_color(&p, p.accent_green),
                ),
                CardActionTone::Warning => (
                    p.accent_orange,
                    crate::theme::contrast_text_on_color(&p, p.accent_orange),
                ),
                CardActionTone::Danger => (p.danger, crate::theme::contrast_text_on_color(&p, p.danger)),
            };
            let content: Element<'a, M> = if let Some(icon_id) = b.icon {
                crate::icons::icon_label(icon_id, icon_pt, fg, b.label.clone(), label_pt, fg)
            } else {
                text(b.label.clone()).size(label_pt).color(fg).boxed()
            };
            let is_neutral = b.tone == CardActionTone::Neutral;
            container(content)
                .padding([2, 6])
                .style(move |_theme| container::Style {
                    background: Some(bg.into()),
                    border: iced::Border {
                        color: p.border_subtle,
                        width: if is_neutral { 1.0 } else { 0.0 },
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .boxed()
        })
        .collect();
    row(items).spacing(6).align_y(Alignment::Center).wrap().boxed()
}

/// Renders a horizontal footer bar of declarative [`CardActionSpec`] buttons for a [`UniversalCard`].
pub fn universal_card_action_footer<'a, M: Clone + 'a>(
    actions: Vec<CardActionSpec<M>>,
    palette: &AppPalette,
) -> Element<'a, M> {
    universal_card_action_footer_scaled(actions, 1.0, palette)
}

/// Renders a font-scaled horizontal footer bar of declarative [`CardActionSpec`] buttons.
pub fn universal_card_action_footer_scaled<'a, M: Clone + 'a>(
    actions: Vec<CardActionSpec<M>>,
    font_scale: f32,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let icon_pt = scry_core::scaled_font_pt(11.5, font_scale);
    let label_pt = scry_core::scaled_font_pt(12.0, font_scale);
    let items: Vec<Element<'a, M>> = actions
        .into_iter()
        .map(|act| {
            let fg = if act.active {
                match act.tone {
                    CardActionTone::Neutral | CardActionTone::Accent => p.accent,
                    CardActionTone::Success => p.accent_green,
                    CardActionTone::Warning => p.accent_orange,
                    CardActionTone::Danger => p.danger,
                }
            } else {
                p.text_muted
            };
            let content: Element<'a, M> = if let Some(icon_id) = act.icon {
                if act.label.is_empty() {
                    crate::icons::icon(icon_id, label_pt, fg)
                } else {
                    crate::icons::icon_label(icon_id, icon_pt, fg, act.label, label_pt, fg)
                }
            } else {
                text(act.label).size(label_pt).color(fg).boxed()
            };
            let mut btn = button(content)
                .padding([3, 7])
                .style(move |_theme, status| {
                    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: Some(if hovered { p.bg_card_hover } else { p.bg_input }.into()),
                        text_color: if hovered { p.text_primary } else { fg },
                        border: iced::Border {
                            color: if hovered {
                                p.accent
                            } else if act.active {
                                fg
                            } else {
                                p.border_subtle
                            },
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    }
                });
            if let Some(msg) = act.on_press {
                btn = btn.on_press(msg);
            }
            let el: Element<'a, M> = btn.boxed();
            if let Some(tip) = act.tooltip {
                crate::icons::with_tooltip(el, tip, &p)
            } else {
                el
            }
        })
        .collect();
    row(items).spacing(6).align_y(Alignment::Center).wrap().boxed()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::widget::{Operation as _, Tree};
    use iced::advanced::{Layout, Widget as _, layout, renderer, renderer::Headless};

    #[tokio::test]
    async fn test_universal_card_nested_rail_indents_child_and_honors_focus_and_screenshot() {
        let palette = crate::DARK_PALETTE;
        assert_eq!(
            nested_card_rail_color(true, false, &palette),
            palette.accent,
            "Focused nested path rail must highlight in palette.accent"
        );
        assert_eq!(
            nested_card_rail_color(false, false, &palette),
            palette.border_subtle,
            "Unfocused nested path rail must render in palette.border_subtle"
        );
        assert_eq!(
            nested_card_rail_color(true, true, &palette),
            palette.border_subtle,
            "Screenshot mode must suppress accent focus chrome on nested rail"
        );

        let renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia");

        let parent_id = iced::widget::Id::from("test_parent_uc");
        let nested_id = iced::widget::Id::from("test_nested_uc");
        let nested_el: Element<'_, ()> = UniversalCard::new(1, &palette)
            .id(nested_id.clone())
            .padding(8)
            .body(text("Nested reply body").size(13).boxed())
            .focused(true)
            .into_element();
        let card_el: Element<'_, ()> = UniversalCard::new(0, &palette)
            .id(parent_id.clone())
            .padding(12)
            .body(text("Root post body").size(14).boxed())
            .push_nested_child(nested_el, Length::Fill, true)
            .into_element();
        let mut elem: Element<'_, ()> = iced::widget::scrollable(card_el)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed();

        let limits = layout::Limits::new(Size::ZERO, Size::new(640.0, 480.0));
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);
        let sz = tree.size;
        assert!(
            sz.height.is_finite() && sz.height > 40.0,
            "NestedCardRail inside unbounded vertical Scrollable limits must resolve finite Shrink height, got {:?}",
            sz
        );

        let vp = iced::Rectangle::with_size(Size::new(640.0, 800.0));
        let mut op_parent = crate::find_bounds(parent_id);
        elem.operate(
            &mut tree,
            Layout::new(sz),
            &vp,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op_parent),
        );
        let mut op_nested = crate::find_bounds(nested_id);
        elem.operate(
            &mut tree,
            Layout::new(sz),
            &vp,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op_nested),
        );
        let parent_pl = match op_parent.finish() {
            iced::advanced::widget::operation::Outcome::Some(r) => r,
            _ => None,
        }
        .expect("parent placement");
        let nested_pl = match op_nested.finish() {
            iced::advanced::widget::operation::Outcome::Some(r) => r,
            _ => None,
        }
        .expect("nested placement");

        let expected_x =
            parent_pl.card_screen_bounds.x + 12.0 + scry_core::NESTED_CARD_RAIL_INDENT;
        assert!(
            (nested_pl.card_screen_bounds.x - expected_x).abs() <= 1.0,
            "Nested child card X ({}) must be indented by padding + NESTED_CARD_RAIL_INDENT ({})",
            nested_pl.card_screen_bounds.x,
            expected_x
        );
    }

    #[test]
    fn nested_card_surface_harmonizes_across_all_presets_including_yotsuba() {
        assert_eq!(
            scry_core::ThemePreset::Yotsuba.colors().bg_base,
            "#ffffee",
            "Yotsuba bg_base must be classic #ffffee cream"
        );
        for preset in scry_core::ThemePreset::ALL {
            let p = crate::theme::resolve_palette(preset.id(), None);
            let even = nested_card_surface(&p, false);
            let odd = nested_card_surface(&p, true);
            assert_ne!(
                even.into_rgba8(),
                odd.into_rgba8(),
                "Even/odd nested surfaces must be distinct for preset {:?}",
                preset
            );
            if matches!(
                preset,
                scry_core::ThemePreset::Yotsuba
                    | scry_core::ThemePreset::YotsubaB
                    | scry_core::ThemePreset::Photon
            ) {
                assert_ne!(
                    even.into_rgba8(),
                    [255, 255, 255, 255],
                    "Light preset {:?} nested card must not render as stark white bg_input",
                    preset
                );
                assert_ne!(
                    odd.into_rgba8(),
                    [255, 255, 255, 255],
                    "Light preset {:?} alt nested card must not render as stark white bg_input",
                    preset
                );
            }
        }
    }

    #[tokio::test]
    async fn universal_card_on_press_does_not_capture_left_press_so_selectable_body_can_drag_select() {
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::Tree;

        #[derive(Debug, Clone, PartialEq, Eq)]
        enum CardMsg {
            FocusCard,
            LinkClicked,
        }

        let palette = crate::theme::resolve_palette(scry_core::ThemePreset::TokyoNight.id(), None);
        let spans = vec![scry_core::RichTextSpan::<()>::plain(
            "Hello selectable X post text for drag selection",
        )];
        let body = crate::rich_text::render_rich_text_spans(
            &spans,
            14.0,
            palette.text_primary,
            &palette,
            true,
            false,
            |()| CardMsg::LinkClicked,
        );
        let mut el: Element<'static, CardMsg> = UniversalCard::new(0, &palette)
            .width(Length::Fixed(480.0))
            .on_press(CardMsg::FocusCard)
            .body(body)
            .into_element();

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("vello-cpu");
        let viewport = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(600.0, 200.0));
        let limits = Limits::new(iced::Size::ZERO, viewport.size());
        let mut tree = Tree::new(&el);
        el.diff(&mut tree);
        el.layout(&mut tree, &renderer, &limits);
        let lay = iced::advanced::Layout::new(tree.size);

        // 1. Left-press on body prose must NOT capture the event so iced_winit's native
        //    TextSelection can begin a drag-to-select across selectable `rich_text`.
        let p_start = iced::Point::new(24.0, 18.0);
        let p_drag = iced::Point::new(140.0, 18.0);
        let mut bus = iced::advanced::shell::Bus::new();
        let press_captured = {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                lay,
                iced::mouse::Cursor::Available(p_start),
                &renderer,
                &mut sh,
                &viewport,
            );
            let captured = sh.is_event_captured();
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: p_drag }),
                lay,
                iced::mouse::Cursor::Available(p_drag),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                lay,
                iced::mouse::Cursor::Available(p_drag),
                &renderer,
                &mut sh,
                &viewport,
            );
            captured
        };
        assert!(
            !press_captured,
            "UniversalCard must NOT capture ButtonPressed(Left) over selectable body text"
        );
        let drag_msgs: Vec<CardMsg> = bus.drain().map(|(m, _)| m).collect();
        assert!(
            drag_msgs.is_empty(),
            "Dragging across selectable body text must not fire card on_press, got {drag_msgs:?}"
        );

        // 2. Plain click (press + release within slop, no selection) MUST still fire FocusCard.
        let mut bus2 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus2,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                lay,
                iced::mouse::Cursor::Available(p_start),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                lay,
                iced::mouse::Cursor::Available(p_start),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let click_msgs: Vec<CardMsg> = bus2.drain().map(|(m, _)| m).collect();
        assert_eq!(click_msgs, vec![CardMsg::FocusCard]);
    }

    #[tokio::test]
    async fn universal_card_respects_pre_captured_events_unfocus_and_touch() {
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::Tree;

        #[derive(Debug, Clone, PartialEq, Eq)]
        enum CardMsg {
            Focus,
            AltFocus,
            Middle,
        }

        let palette = crate::theme::resolve_palette(scry_core::ThemePreset::TokyoNight.id(), None);
        let mut el: Element<'static, CardMsg> = UniversalCard::new(0, &palette)
            .width(Length::Fixed(320.0))
            .on_press(CardMsg::Focus)
            .on_alt_press(CardMsg::AltFocus)
            .on_middle_press(CardMsg::Middle)
            .body(iced::widget::text("Hello card").size(14.0).boxed())
            .into_element();

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("vello-cpu");
        let viewport = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(400.0, 200.0));
        let limits = Limits::new(iced::Size::ZERO, viewport.size());
        let mut tree = Tree::new(&el);
        el.diff(&mut tree);
        el.layout(&mut tree, &renderer, &limits);
        let lay = iced::advanced::Layout::new(tree.size);
        let p = iced::Point::new(20.0, 16.0);

        // 1. Pre-captured events (e.g. from an overlay/modal) must NEVER fire card handlers.
        let mut bus = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            sh.capture_event();
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                    iced::mouse::Button::Middle,
                )),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        assert!(
            bus.drain().next().is_none(),
            "Pre-captured events must not trigger UniversalCard handlers"
        );

        // 2. Window::Unfocused cancels an in-progress press.
        let mut bus2 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus2,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Window(iced::window::Event::Unfocused),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        assert!(
            bus2.drain().next().is_none(),
            "Window::Unfocused must clear pending press state"
        );

        // 3. Touch tap works even with Cursor::Unavailable, and FingerLost cancels press.
        let mut bus3 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus3,
            );
            let id = iced::touch::Finger(1);
            el.update(
                &mut tree,
                &iced::Event::Touch(iced::touch::Event::FingerPressed { id, position: p }),
                lay,
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Touch(iced::touch::Event::FingerLost { id, position: p }),
                lay,
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Touch(iced::touch::Event::FingerLifted { id, position: p }),
                lay,
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        assert!(
            bus3.drain().next().is_none(),
            "Touch::FingerLost must cancel pending press state"
        );

        let mut bus4 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus4,
            );
            let id = iced::touch::Finger(2);
            el.update(
                &mut tree,
                &iced::Event::Touch(iced::touch::Event::FingerPressed { id, position: p }),
                lay,
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Touch(iced::touch::Event::FingerLifted { id, position: p }),
                lay,
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let touch_msgs: Vec<CardMsg> = bus4.drain().map(|(m, _)| m).collect();
        assert_eq!(touch_msgs, vec![CardMsg::Focus]);

        // 4. Multi-touch finger ID isolation: a second finger press/lift/lost must not
        //    clobber an active primary finger tap.
        let mut bus5 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus5,
            );
            let f1 = iced::touch::Finger(10);
            let f2 = iced::touch::Finger(11);
            el.update(
                &mut tree,
                &iced::Event::Touch(iced::touch::Event::FingerPressed { id: f1, position: p }),
                lay,
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Touch(iced::touch::Event::FingerPressed { id: f2, position: p }),
                lay,
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Touch(iced::touch::Event::FingerLost { id: f2, position: p }),
                lay,
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Touch(iced::touch::Event::FingerLifted { id: f1, position: p }),
                lay,
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let multi_touch_msgs: Vec<CardMsg> = bus5.drain().map(|(m, _)| m).collect();
        assert_eq!(multi_touch_msgs, vec![CardMsg::Focus]);
    }

    #[tokio::test]
    async fn alt_click_on_quoted_link_yielding_area_does_not_double_fire_and_unfocus_clears_alt() {
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::Tree;

        #[derive(Debug, Clone, PartialEq, Eq)]
        enum Msg {
            FocusCard,
            AltSelectCard,
            OpenQuoted,
        }

        let palette = crate::theme::resolve_palette(scry_core::ThemePreset::TokyoNight.id(), None);
        let quoted = crate::rich_text::link_yielding_click_area(
            iced::widget::container(iced::widget::text("Quoted post").size(13.0))
                .padding(8)
                .width(Length::Fill)
                .boxed(),
            Some(Msg::OpenQuoted),
        );
        let mut el: Element<'static, Msg> = UniversalCard::new(0, &palette)
            .width(Length::Fixed(320.0))
            .on_press(Msg::FocusCard)
            .on_alt_press(Msg::AltSelectCard)
            .push_extra_child(quoted)
            .into_element();

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("vello-cpu");
        let viewport = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(400.0, 200.0));
        let limits = Limits::new(iced::Size::ZERO, viewport.size());
        let mut tree = Tree::new(&el);
        el.diff(&mut tree);
        el.layout(&mut tree, &renderer, &limits);
        let lay = iced::advanced::Layout::new(tree.size);
        let p = lay.bounds().center();

        // 1. Alt+Click over nested LinkYieldingClickArea must emit ONLY AltSelectCard,
        //    never OpenQuoted on ButtonReleased.
        let mut bus = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            el.update(
                &mut tree,
                &iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
                    iced::keyboard::Modifiers::ALT,
                )),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let alt_msgs: Vec<Msg> = bus.drain().map(|(m, _)| m).collect();
        assert_eq!(alt_msgs, vec![Msg::AltSelectCard]);

        // 2. Window::Unfocused (e.g. Alt+Tab away) clears cached ALT modifier so a
        //    subsequent plain click fires OpenQuoted cleanly.
        let mut bus2 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus2,
            );
            el.update(
                &mut tree,
                &iced::Event::Window(iced::window::Event::Unfocused),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                lay,
                iced::mouse::Cursor::Available(p),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let post_unfocus_msgs: Vec<Msg> = bus2.drain().map(|(m, _)| m).collect();
        assert_eq!(post_unfocus_msgs, vec![Msg::OpenQuoted]);
    }
}
