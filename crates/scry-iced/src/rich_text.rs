//! Shared [`RichTextSpan<Link>`] renderer, palette-derived rich-text colors, inline search-match
//! span highlighting, and link-yielding clickable container wrapper for `scry-iced`.

use iced::widget::{rich_text, span, text};
use iced::{Color, Element, Font, Length, Size, Widget};
use scry_core::{RichTextSpan, RichTextStyle};

use crate::theme::{AppPalette, contrast_text_on_highlight};

fn blend_color(a: Color, b: Color, weight_a: f32) -> Color {
    let wa = weight_a.clamp(0.0, 1.0);
    let wb = 1.0 - wa;
    Color {
        r: (a.r * wa + b.r * wb).clamp(0.0, 1.0),
        g: (a.g * wa + b.g * wb).clamp(0.0, 1.0),
        b: (a.b * wa + b.b * wb).clamp(0.0, 1.0),
        a: (a.a * wa + b.a * wb).clamp(0.0, 1.0),
    }
}

/// Derives the secondary quote (`<pinktext`) color purely from [`AppPalette`] semantic tokens.
pub fn rich_pinktext_color(p: &AppPalette) -> Color {
    let rose = blend_color(p.danger, p.accent, 0.58);
    blend_color(rose, p.text_primary, 0.85)
}

/// Derives the inline/block code monospace text color purely from [`AppPalette`] semantic tokens.
pub fn rich_code_text_color(p: &AppPalette) -> Color {
    blend_color(p.accent, p.text_secondary, 0.65)
}

/// Derives the inline quote-link (`>>12345`, `>>>/board/12345`) color via
/// [`scry_core::quote_link_color_rgba`] (guaranteeing exact bit-for-bit parity with `scry-egui`).
pub fn rich_quote_link_color(p: &AppPalette) -> Color {
    let [r, g, b, a] = scry_core::quote_link_color_rgba(
        p.accent.into_rgba8(),
        p.danger.into_rgba8(),
        p.text_primary.into_rgba8(),
    );
    Color::from_rgba8(r, g, b, f32::from(a) / 255.0)
}

/// Converts domain-neutral [`RichTextSpan<Link>`] fragments into styled [`text::Span<'a, Link>`]s.
///
/// When `interactive_links` is `false` (such as offscreen `for_screenshot` rendering or preview
/// cards), `.link(...)` is omitted so spans remain non-interactive while preserving identical
/// syntax colors and search-match highlights.
pub fn build_iced_rich_text_spans<'a, Link: Clone>(
    spans: &[RichTextSpan<Link>],
    default_text_color: Color,
    palette: &AppPalette,
    interactive_links: bool,
) -> Vec<text::Span<'a, Link>> {
    let pink_col = rich_pinktext_color(palette);
    let code_col = rich_code_text_color(palette);
    let quote_link_col = rich_quote_link_color(palette);
    let mut out = Vec::with_capacity(spans.len());

    for item in spans {
        if item.text.is_empty() {
            continue;
        }
        let mut sp = span(item.text.clone());

        let (mut fg, mut bg_opt, use_mono, use_italic, use_box_border) = match item.style {
            RichTextStyle::Plain => (
                if item.link.is_some() {
                    palette.accent
                } else {
                    default_text_color
                },
                None,
                false,
                false,
                false,
            ),
            RichTextStyle::Muted => (palette.text_muted, None, false, false, false),
            RichTextStyle::Accent => (palette.accent, None, false, false, false),
            RichTextStyle::QuoteLink => (quote_link_col, None, false, false, false),
            RichTextStyle::AccentOrange => (palette.accent_orange, None, false, false, false),
            RichTextStyle::Quote => (palette.accent_green, None, false, false, false),
            RichTextStyle::PinkQuote => (pink_col, None, false, false, false),
            RichTextStyle::Danger => (palette.danger, None, false, false, false),
            RichTextStyle::Callout => {
                (palette.accent_orange, Some(palette.bg_input), false, false, false)
            }
            RichTextStyle::Spoiler { revealed: false } => {
                (palette.border_color, Some(palette.border_color), false, false, false)
            }
            RichTextStyle::Spoiler { revealed: true } => {
                (palette.text_primary, Some(palette.bg_card_hover), false, false, false)
            }
            RichTextStyle::InlineCode | RichTextStyle::BlockCode => {
                (code_col, Some(palette.bg_input), true, false, false)
            }
            RichTextStyle::MathInline => (default_text_color, None, false, true, false),
            RichTextStyle::MathBlock { boxed } => {
                (palette.text_primary, Some(palette.bg_input), false, false, boxed)
            }
        };

        if item.highlight {
            bg_opt = Some(palette.match_highlight);
            fg = contrast_text_on_highlight(palette);
        }

        sp = sp.color(fg);
        if let Some(bg) = bg_opt {
            sp = sp.background(bg);
        }
        if use_box_border {
            sp = sp.border(iced::Border {
                color: palette.border_color,
                width: 1.0,
                radius: 3.0.into(),
            });
            sp = sp.padding([2, 6]);
        }
        let use_bold = item.bold || item.is_parent_ref;
        if use_mono {
            sp = sp.font(Font {
                weight: if use_bold {
                    iced::font::Weight::Bold
                } else {
                    iced::font::Weight::Normal
                },
                ..Font::MONOSPACE
            });
        } else if use_italic || use_bold {
            sp = sp.font(Font {
                weight: if use_bold {
                    iced::font::Weight::Bold
                } else {
                    iced::font::Weight::Normal
                },
                style: if use_italic {
                    iced::font::Style::Italic
                } else {
                    iced::font::Style::Normal
                },
                ..Font::DEFAULT
            });
        }
        if item.underline {
            sp = sp.underline(true);
        }
        if interactive_links && let Some(ref lnk) = item.link {
            sp = sp.link(lnk.clone());
        }

        out.push(sp);
    }

    out
}

/// Computes a physical-pixel-snapped underline quad so every underline renders with identical
/// crisp vertical thickness across lines, fractional widget Y offsets, and HiDPI display scales.
///
/// Upstream `iced::widget::rich_text` draws `1.0` logical-px quads at fractional line baselines
/// with `Quad::snap = false`, causing lines within the same paragraph to oscillate between crisp
/// 1px lines and blurry 2px lines whenever `font_size * line_height` or the widget's Y offset is
/// non-integer. Quantizing both Y and thickness to whole physical pixels eliminates that drift.
pub(crate) fn snap_underline_quad(
    bounds: iced::Rectangle,
    region: iced::Rectangle,
    baseline_y: f32,
    scale: f32,
    clamp_to_bounds_bottom: bool,
    clip: &iced::Rectangle,
) -> Option<iced::Rectangle> {
    let eff_scale = scale.max(0.5);
    let thickness_phys = (1.0 * eff_scale).round().max(1.0);
    let thickness = thickness_phys / eff_scale;
    let left = ((bounds.x + region.x) * eff_scale).floor() / eff_scale;
    let right = ((bounds.x + region.x + region.width) * eff_scale).ceil() / eff_scale;
    let width = (right - left).max(0.0);
    if width <= 0.0 {
        return None;
    }
    let mut y_phys = ((bounds.y + region.y + baseline_y) * eff_scale).round();
    if clamp_to_bounds_bottom {
        let min_y_phys = (bounds.y * eff_scale).ceil();
        let max_y_phys = ((bounds.y + bounds.height) * eff_scale).floor() - thickness_phys;
        if max_y_phys >= min_y_phys {
            y_phys = y_phys.clamp(min_y_phys, max_y_phys);
        }
    }
    let quad = iced::Rectangle::new(
        iced::Point::new(left, y_phys / eff_scale),
        iced::Size::new(width, thickness),
    );
    let clipped = quad.intersection(clip)?;
    if clipped.width > 0.0 && clipped.height > 0.0 {
        Some(clipped)
    } else {
        None
    }
}

/// Wraps an `iced::widget::rich_text` element so underlined spans are drawn using
/// physical-pixel-snapped quads ([`snap_underline_quad`]) instead of upstream `iced`'s unsnapped
/// fractional-Y underline quads.
///
/// Constructs the base `rich_text(spans).size(font_size).color(default_color).wrapping(wrapping)`
/// and passes it to `configure` so layout parameters cannot drift between the rendered text and
/// the snapped underline layout paragraph. When no span has `underline == true`, this is
/// zero-cost and returns `configure(base)` directly with no wrapper widget.
pub fn wrap_snapped_rich_text<'a, Link, Message>(
    mut spans: Vec<text::Span<'a, Link>>,
    font_size: f32,
    default_color: Color,
    wrapping: text::Wrapping,
    configure: impl FnOnce(text::Rich<'a, Link, Message, iced::Theme>) -> Element<'a, Message>,
) -> Element<'a, Message>
where
    Link: Clone + 'static,
    Message: 'a,
{
    if !spans.iter().any(|sp| sp.underline) {
        let base = rich_text(spans)
            .size(font_size)
            .color(default_color)
            .wrapping(wrapping);
        return configure(base);
    }

    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    font_size.to_bits().hash(&mut hasher);
    std::mem::discriminant(&wrapping).hash(&mut hasher);

    let mut span_specs = Vec::with_capacity(spans.len());
    let mut underlines = Vec::new();
    for (idx, sp) in spans.iter_mut().enumerate() {
        let text_owned = sp.text.as_ref().to_string();
        text_owned.hash(&mut hasher);
        if let Some(sz) = sp.size {
            sz.0.to_bits().hash(&mut hasher);
        }
        match sp.line_height {
            Some(text::LineHeight::Relative(r)) => {
                1u8.hash(&mut hasher);
                r.to_bits().hash(&mut hasher);
            }
            Some(text::LineHeight::Absolute(p)) => {
                2u8.hash(&mut hasher);
                p.0.to_bits().hash(&mut hasher);
            }
            None => 0u8.hash(&mut hasher),
        }
        if let Some(f) = sp.font {
            format!("{f:?}").hash(&mut hasher);
        }
        if sp.underline {
            sp.underline = false;
            underlines.push(SnappedUnderlineSpan {
                index: idx,
                color: sp.color.unwrap_or(default_color),
                size: sp.size,
                line_height: sp.line_height,
            });
        }
        span_specs.push(SnappedLayoutSpan {
            text: text_owned,
            size: sp.size,
            line_height: sp.line_height,
            font: sp.font,
        });
    }

    let base = rich_text(spans)
        .size(font_size)
        .color(default_color)
        .wrapping(wrapping);
    let child = configure(base);
    SnappedUnderlineWrapper {
        child,
        spec: SnappedUnderlineSpec {
            content_hash: hasher.finish(),
            font_size: iced::Pixels(font_size),
            wrapping,
            spans: span_specs,
            underlines,
        },
    }
    .boxed()
}

struct SnappedLayoutSpan {
    text: String,
    size: Option<iced::Pixels>,
    line_height: Option<text::LineHeight>,
    font: Option<Font>,
}

struct SnappedUnderlineSpan {
    index: usize,
    color: Color,
    size: Option<iced::Pixels>,
    line_height: Option<text::LineHeight>,
}

struct SnappedUnderlineSpec {
    content_hash: u64,
    font_size: iced::Pixels,
    wrapping: text::Wrapping,
    spans: Vec<SnappedLayoutSpan>,
    underlines: Vec<SnappedUnderlineSpan>,
}

struct SnappedParagraphCache {
    content_hash: u64,
    bounds: Size,
    hint_factor: Option<f32>,
    paragraph: <iced::Renderer as iced::advanced::text::Renderer>::Paragraph,
}

#[derive(Default)]
struct SnappedUnderlineState {
    cache: Option<SnappedParagraphCache>,
}

struct SnappedUnderlineWrapper<'a, Message> {
    child: Element<'a, Message>,
    spec: SnappedUnderlineSpec,
}

impl<'a, Message> iced::advanced::widget::Meta for SnappedUnderlineWrapper<'a, Message> {}

impl<'a, Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for SnappedUnderlineWrapper<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<SnappedUnderlineState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(SnappedUnderlineState::default())
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.child));
    }

    fn size(&self) -> Size<Length> {
        iced::advanced::Widget::size(&self.child)
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        iced::advanced::Widget::layout(&mut self.child, &mut tree.children[0], renderer, limits);
        tree.size = tree.children[0].size;

        use iced::advanced::Renderer as _;
        use iced::advanced::text::{Paragraph as _, Renderer as _};
        let child_len = iced::advanced::Widget::size(&self.child);
        let bounds = limits
            .width(child_len.width)
            .height(child_len.height)
            .bounds();
        let hint_factor = renderer.hint_factor();
        let state = tree.state.downcast_mut::<SnappedUnderlineState>();
        let needs_rebuild = state.cache.as_ref().is_none_or(|c| {
            c.content_hash != self.spec.content_hash
                || c.bounds.width.to_bits() != bounds.width.to_bits()
                || c.bounds.height.to_bits() != bounds.height.to_bits()
                || c.hint_factor.map(f32::to_bits) != hint_factor.map(f32::to_bits)
        });
        if needs_rebuild {
            let text_spans: Vec<iced::advanced::text::Span<'_, ()>> = self
                .spec
                .spans
                .iter()
                .map(|s| {
                    let mut sp = iced::advanced::text::Span::new(s.text.as_str());
                    if let Some(sz) = s.size {
                        sp = sp.size(sz);
                    }
                    if let Some(lh) = s.line_height {
                        sp = sp.line_height(lh);
                    }
                    if let Some(f) = s.font {
                        sp = sp.font(f);
                    }
                    sp
                })
                .collect();
            let paragraph =
                <iced::Renderer as iced::advanced::text::Renderer>::Paragraph::with_spans(
                    iced::advanced::Text {
                        content: text_spans.as_slice(),
                        bounds,
                        size: self.spec.font_size,
                        line_height: renderer.line_height(),
                        font: renderer.font(),
                        align_x: iced::advanced::text::Alignment::Default,
                        align_y: iced::alignment::Vertical::Top,
                        shaping: iced::advanced::text::Shaping::Advanced,
                        wrapping: self.spec.wrapping,
                        ellipsis: iced::advanced::text::Ellipsis::None,
                        hint_factor,
                    },
                );
            state.cache = Some(SnappedParagraphCache {
                content_hash: self.spec.content_hash,
                bounds,
                hint_factor,
                paragraph,
            });
        }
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

        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<SnappedUnderlineState>();
        let Some(cache) = state.cache.as_ref() else {
            return;
        };

        use iced::advanced::Renderer as _;
        use iced::advanced::text::{Paragraph as _, Renderer as _};
        let scale = renderer.scale().map(|s| s.total()).unwrap_or(1.0);
        let default_lh = renderer.line_height();
        for ul in &self.spec.underlines {
            let size = ul.size.unwrap_or(self.spec.font_size);
            let line_height = ul.line_height.unwrap_or(default_lh).to_absolute(size);
            let baseline_y = size.0 + (line_height.0 - size.0) / 2.0;
            for region in cache.paragraph.span_bounds(ul.index) {
                if let Some(clipped) =
                    snap_underline_quad(bounds, region, baseline_y, scale, false, &clip)
                {
                    renderer.fill_quad(
                        iced::advanced::renderer::Quad {
                            bounds: clipped,
                            snap: true,
                            ..Default::default()
                        },
                        ul.color,
                    );
                }
            }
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

/// Wraps `child` in a real renderer clip layer (`Renderer::with_layer`) intersected with the
/// incoming `viewport`, so both text glyphs and `fill_quad` decorations (such as `rich_text`
/// underlines, strikethroughs, and span backgrounds) are strictly clipped to the widget's bounds.
///
/// Unlike `container(...).clip(true)` (which only narrows `viewport` without calling
/// `renderer.with_layer`), this prevents overflowing `rich_text` underlines and code/spoiler
/// background quads from bleeding into sibling widgets below.
pub fn clip_layer<'a, Message: 'a>(child: Element<'a, Message>) -> Element<'a, Message> {
    ClipLayer { child }.boxed()
}

struct ClipLayer<'a, Message> {
    child: Element<'a, Message>,
}

impl<'a, Message> iced::advanced::widget::Meta for ClipLayer<'a, Message> {}

impl<'a, Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for ClipLayer<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::stateless()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::None
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.child));
    }

    fn size(&self) -> Size<Length> {
        iced::advanced::Widget::size(&self.child)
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
        let clipped = layout.bounds().intersection(viewport).unwrap_or_default();
        iced::advanced::Widget::operate(
            &mut self.child,
            &mut tree.children[0],
            layout,
            &clipped,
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
        let clipped = layout.bounds().intersection(viewport).unwrap_or_default();
        let masked_cursor = if cursor.is_over(clipped) {
            cursor
        } else {
            iced::advanced::mouse::Cursor::Unavailable
        };
        iced::advanced::Widget::update(
            &mut self.child,
            &mut tree.children[0],
            event,
            layout,
            masked_cursor,
            renderer,
            shell,
            &clipped,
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
        let Some(clipped) = layout.bounds().intersection(viewport) else {
            return iced::advanced::mouse::Interaction::None;
        };
        if !cursor.is_over(clipped) {
            return iced::advanced::mouse::Interaction::None;
        }
        iced::advanced::Widget::mouse_interaction(
            &self.child,
            &tree.children[0],
            layout,
            cursor,
            &clipped,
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
        use iced::advanced::Renderer as _;
        let Some(clipped) = layout.bounds().intersection(viewport) else {
            return;
        };
        renderer.with_layer(clipped, |renderer| {
            iced::advanced::Widget::draw(
                &self.child,
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                &clipped,
            );
        });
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

/// Default pointer-movement deadzone (in logical pixels) for clickable card/quote containers and
/// inline rich-text links before drag-to-select engages.
pub const RICH_CLICK_SLOP_PX: f32 = 8.0;

/// Renders domain-neutral [`RichTextSpan<Link>`]s as a selectable `iced::widget::rich_text`
/// element, suppressing interactive link targets and selection when `for_screenshot` is `true`.
///
/// When interactive (`!for_screenshot`), wraps `rich_text` in [`ClickSlopRichText`] so slight
/// pointer jitter during a click (sub-character movement or zero selected characters) still
/// activates inline links cleanly without highlighting stray single characters, while intentional
/// drags smoothly transition into text selection.
#[allow(clippy::too_many_arguments)]
pub fn render_rich_text_spans<'a, Link, Message>(
    spans: &[RichTextSpan<Link>],
    font_size: f32,
    default_text_color: Color,
    palette: &AppPalette,
    selectable: bool,
    for_screenshot: bool,
    on_link: impl Fn(Link) -> Message + 'a,
) -> Element<'a, Message>
where
    Link: Clone + 'static,
    Message: Clone + 'a,
{
    render_rich_text_spans_with_hover(
        spans,
        font_size,
        default_text_color,
        palette,
        selectable,
        for_screenshot,
        None,
        on_link,
    )
}

/// Same as [`render_rich_text_spans`], plus optional `QuoteHoverChannel` reporting whenever the
/// pointer hovers a span carrying `hover_preview_key: Some(...)`.
#[allow(clippy::too_many_arguments)]
pub fn render_rich_text_spans_with_hover<'a, Link, Message>(
    spans: &[RichTextSpan<Link>],
    font_size: f32,
    default_text_color: Color,
    palette: &AppPalette,
    selectable: bool,
    for_screenshot: bool,
    hover_channel: Option<crate::quote_hover_preview::QuoteHoverChannel>,
    on_link: impl Fn(Link) -> Message + 'a,
) -> Element<'a, Message>
where
    Link: Clone + 'static,
    Message: Clone + 'a,
{
    let eff_size = font_size.max(8.0);
    let has_hidden_spoiler = !for_screenshot
        && spans
            .iter()
            .any(|s| matches!(s.style, RichTextStyle::Spoiler { revealed: false }));
    let revealed_child = if has_hidden_spoiler {
        let revealed_spans_vec: Vec<RichTextSpan<Link>> = spans
            .iter()
            .cloned()
            .map(|mut s| {
                if matches!(s.style, RichTextStyle::Spoiler { revealed: false }) {
                    s.style = RichTextStyle::Spoiler { revealed: true };
                }
                s
            })
            .collect();
        let built_rev = build_iced_rich_text_spans(
            &revealed_spans_vec,
            default_text_color,
            palette,
            false,
        );
        Some(wrap_snapped_rich_text(
            built_rev,
            eff_size,
            default_text_color,
            text::Wrapping::WordOrGlyph,
            move |w| {
                let mut rev_widget = w.width(Length::Fill);
                if selectable {
                    rev_widget = rev_widget.selectable(true);
                }
                rev_widget.boxed()
            },
        ))
    } else {
        None
    };

    let hover_hits = if !for_screenshot
        && let Some(channel) = hover_channel
        && spans.iter().any(|s| s.hover_preview_key.is_some())
    {
        use std::hash::{Hash as _, Hasher as _};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        eff_size.to_bits().hash(&mut hasher);
        let mut hover_spans = Vec::with_capacity(spans.len());
        for s in spans {
            s.text.hash(&mut hasher);
            s.hover_preview_key.hash(&mut hasher);
            let is_code = s.is_code();
            let is_italic = matches!(s.style, RichTextStyle::MathInline);
            let is_bold = s.bold;
            is_code.hash(&mut hasher);
            is_italic.hash(&mut hasher);
            is_bold.hash(&mut hasher);
            hover_spans.push(RichHoverSpanSpec {
                text: s.text.clone(),
                key: s.hover_preview_key.clone(),
                is_italic,
                is_code,
                is_bold,
            });
        }
        Some(RichTextHoverHits {
            channel,
            font_size: eff_size,
            content_hash: hasher.finish(),
            spans: hover_spans,
        })
    } else {
        None
    };

    let built = build_iced_rich_text_spans(spans, default_text_color, palette, !for_screenshot);
    let widget = wrap_snapped_rich_text(
        built,
        eff_size,
        default_text_color,
        text::Wrapping::WordOrGlyph,
        move |w| {
            let mut w = w.width(Length::Fill).on_link_click(on_link);
            if !for_screenshot && selectable {
                w = w.selectable(true);
            }
            w.boxed()
        },
    );
    if for_screenshot {
        return widget;
    }
    let slop_px = (eff_size * 0.58).clamp(7.5, 11.0);
    ClickSlopRichText {
        child: widget,
        revealed_child,
        slop_px,
        selectable,
        hover_hits,
    }
    .boxed()
}

struct RichHoverSpanSpec {
    text: String,
    key: Option<String>,
    is_italic: bool,
    is_code: bool,
    is_bold: bool,
}

struct RichTextHoverHits {
    channel: crate::quote_hover_preview::QuoteHoverChannel,
    font_size: f32,
    content_hash: u64,
    spans: Vec<RichHoverSpanSpec>,
}

struct RichHoverParagraphCache {
    content_hash: u64,
    bounds: Size,
    hint_factor: Option<f32>,
    paragraph: <iced::Renderer as iced::advanced::text::Renderer>::Paragraph,
}

#[derive(Default)]
struct RichClickSlopState {
    press_origin: Option<iced::Point>,
    pressed_on_link: bool,
    drag_selected_chars: bool,
    custom_link_drag_selection: bool,
    spoiler_hovered: bool,
    hover_paragraph: Option<RichHoverParagraphCache>,
}

struct ClickSlopRichText<'a, Message> {
    child: Element<'a, Message>,
    revealed_child: Option<Element<'a, Message>>,
    slop_px: f32,
    selectable: bool,
    hover_hits: Option<RichTextHoverHits>,
}

impl<'a, Message> iced::advanced::widget::Meta for ClickSlopRichText<'a, Message> {}

impl<'a, Message> ClickSlopRichText<'a, Message> {
    fn deselect_child(
        &mut self,
        child_tree: &mut iced::advanced::widget::Tree,
        rev_tree: Option<&mut iced::advanced::widget::Tree>,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) {
        use iced::advanced::Widget as _;
        let mut desel = iced::advanced::widget::operation::text::deselect();
        self.child
            .operate(child_tree, layout, viewport, renderer, &mut desel);
        if let Some(ref mut rev) = self.revealed_child
            && let Some(rt) = rev_tree
        {
            let mut desel_rev = iced::advanced::widget::operation::text::deselect();
            rev.operate(rt, layout, viewport, renderer, &mut desel_rev);
        }
    }
}

#[derive(Clone, Copy)]
enum TextSelectionMutation {
    Select(iced::Point, iced::Point, iced::advanced::text::Target),
    SelectAll,
    Deselect,
}

struct SlopTextAdapter<'a> {
    inner: &'a mut dyn iced::advanced::widget::operation::Text,
    slop_px: f32,
    mutation: &'a mut Option<TextSelectionMutation>,
}

impl iced::advanced::widget::operation::Text for SlopTextAdapter<'_> {
    fn text(&self) -> iced::advanced::text::Fragment<'_> {
        self.inner.text()
    }

    fn select(
        &mut self,
        start: iced::Point,
        end: iced::Point,
        target: iced::advanced::text::Target,
    ) {
        if target == iced::advanced::text::Target::Character && start.distance(end) <= self.slop_px
        {
            self.inner.deselect();
            *self.mutation = Some(TextSelectionMutation::Deselect);
            return;
        }
        self.inner.select(start, end, target);
        if target == iced::advanced::text::Target::Character
            && self.inner.copy().is_none_or(|s| s.is_empty())
        {
            self.inner.deselect();
            *self.mutation = Some(TextSelectionMutation::Deselect);
        } else {
            *self.mutation = Some(TextSelectionMutation::Select(start, end, target));
        }
    }

    fn select_all(&mut self) {
        self.inner.select_all();
        *self.mutation = Some(TextSelectionMutation::SelectAll);
    }

    fn deselect(&mut self) {
        self.inner.deselect();
        *self.mutation = Some(TextSelectionMutation::Deselect);
    }

    fn copy(&mut self) -> Option<String> {
        self.inner.copy()
    }
}

struct SlopOperationAdapter<'a> {
    inner: &'a mut dyn iced::advanced::widget::Operation,
    slop_px: f32,
    mutation: &'a mut Option<TextSelectionMutation>,
}

impl iced::advanced::widget::Operation for SlopOperationAdapter<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        let slop_px = self.slop_px;
        let mutation = &mut *self.mutation;
        self.inner.traverse(&mut |next_op| {
            let mut wrapped = SlopOperationAdapter {
                inner: next_op,
                slop_px,
                mutation,
            };
            operate(&mut wrapped);
        });
    }

    fn container(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        viewport: &iced::Rectangle,
    ) {
        self.inner.container(id, bounds, viewport);
    }

    fn scrollable(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        content: iced::Size,
        translation: iced::Vector,
        state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        self.inner
            .scrollable(id, bounds, content, translation, state);
    }

    fn focusable(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        self.inner.focusable(id, bounds, state);
    }

    fn text_input(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::TextInput,
    ) {
        self.inner.text_input(id, bounds, state);
    }

    fn text(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Text,
    ) {
        let mut adapted = SlopTextAdapter {
            inner: state,
            slop_px: self.slop_px,
            mutation: self.mutation,
        };
        self.inner.text(id, bounds, &mut adapted);
    }

    fn custom(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        self.inner.custom(id, bounds, state);
    }

    fn finish(&self) -> iced::advanced::widget::operation::Outcome<()> {
        self.inner.finish()
    }
}

impl<'a, Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for ClickSlopRichText<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<RichClickSlopState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(RichClickSlopState::default())
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        if let Some(ref mut rev) = self.revealed_child {
            tree.diff_children(&mut [&mut self.child, rev]);
        } else {
            tree.diff_children(std::slice::from_mut(&mut self.child));
        }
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
        if let Some(ref mut rev) = self.revealed_child
            && tree.children.len() > 1
        {
            rev.layout(&mut tree.children[1], renderer, limits);
        }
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
        let mut mutation: Option<TextSelectionMutation> = None;
        let mut adapted = SlopOperationAdapter {
            inner: operation,
            slop_px: self.slop_px,
            mutation: &mut mutation,
        };
        self.child
            .operate(&mut tree.children[0], layout, viewport, renderer, &mut adapted);
        // Mirror selection/deselection mutations (never `copy`) onto `revealed_child` so
        // hovered spoiler paragraphs display the exact same live selection highlight.
        if let Some(m) = mutation
            && let Some(ref mut rev) = self.revealed_child
            && let Some(rev_tree) = tree.children.get_mut(1)
        {
            match m {
                TextSelectionMutation::Select(start, end, target) => {
                    let mut sel = iced::advanced::widget::operation::text::select(start, end, target);
                    rev.operate(rev_tree, layout, viewport, renderer, &mut sel);
                }
                TextSelectionMutation::SelectAll => {
                    let mut all = iced::advanced::widget::operation::text::select_all();
                    rev.operate(rev_tree, layout, viewport, renderer, &mut all);
                }
                TextSelectionMutation::Deselect => {
                    let mut desel = iced::advanced::widget::operation::text::deselect();
                    rev.operate(rev_tree, layout, viewport, renderer, &mut desel);
                }
            }
        }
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
        let st = tree.state.downcast_mut::<RichClickSlopState>();
        if self.revealed_child.is_some()
            && matches!(
                event,
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
                    | iced::Event::Mouse(iced::mouse::Event::CursorLeft)
            )
        {
            let now_hovered = cursor.is_over(layout.bounds());
            if st.spoiler_hovered != now_hovered {
                st.spoiler_hovered = now_hovered;
                shell.request_redraw();
            }
        }
        if let Some(ref hover) = self.hover_hits
            && matches!(
                event,
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
            )
            && let Some(pos) = cursor.position()
            && viewport.contains(pos)
            && layout.bounds().contains(pos)
        {
            use iced::advanced::Renderer as _;
            use iced::advanced::text::{Paragraph as _, Renderer as _};
            let bounds_sz = layout.bounds().size();
            let hint_factor = renderer.hint_factor();
            let needs_rebuild = st.hover_paragraph.as_ref().is_none_or(|c| {
                c.content_hash != hover.content_hash
                    || (c.bounds.width - bounds_sz.width).abs() > 0.5
                    || (c.bounds.height - bounds_sz.height).abs() > 0.5
                    || c.hint_factor.map(f32::to_bits) != hint_factor.map(f32::to_bits)
            });
            if needs_rebuild {
                let text_spans: Vec<iced::advanced::text::Span<'_, usize>> = hover
                    .spans
                    .iter()
                    .enumerate()
                    .map(|(idx, span)| {
                        let mut sp = iced::advanced::text::Span::new(span.text.as_str());
                        if span.key.is_some() {
                            sp = sp.link(idx);
                        }
                        if span.is_code {
                            let mut f = iced::Font::MONOSPACE;
                            if span.is_bold {
                                f.weight = iced::font::Weight::Bold;
                            }
                            sp = sp.font(f);
                        } else if span.is_italic || span.is_bold {
                            sp = sp.font(iced::Font {
                                weight: if span.is_bold {
                                    iced::font::Weight::Bold
                                } else {
                                    iced::font::Weight::Normal
                                },
                                style: if span.is_italic {
                                    iced::font::Style::Italic
                                } else {
                                    iced::font::Style::Normal
                                },
                                ..iced::Font::DEFAULT
                            });
                        }
                        sp
                    })
                    .collect();
                let paragraph =
                    <iced::Renderer as iced::advanced::text::Renderer>::Paragraph::with_spans(
                        iced::advanced::Text {
                            content: text_spans.as_slice(),
                            bounds: bounds_sz,
                            size: iced::Pixels(hover.font_size),
                            line_height: renderer.line_height(),
                            font: renderer.font(),
                            align_x: iced::advanced::text::Alignment::Default,
                            align_y: iced::alignment::Vertical::Top,
                            shaping: iced::advanced::text::Shaping::Advanced,
                            wrapping: text::Wrapping::WordOrGlyph,
                            ellipsis: iced::advanced::text::Ellipsis::None,
                            hint_factor,
                        },
                    );
                st.hover_paragraph = Some(RichHoverParagraphCache {
                    content_hash: hover.content_hash,
                    bounds: bounds_sz,
                    hint_factor,
                    paragraph,
                });
            }
            if let Some(ref cache) = st.hover_paragraph {
                let local_pt = iced::Point::new(pos.x - layout.bounds().x, pos.y - layout.bounds().y);
                if let Some(span_idx) = cache.paragraph.hit_span(local_pt)
                    && let Some(span) = hover.spans.get(span_idx)
                    && let Some(ref key) = span.key
                {
                    hover.channel.report_hit(key.clone());
                }
            }
        }
        let (first, rest) = tree.children.split_at_mut(1);
        let child_tree = &mut first[0];
        let mut rev_tree = rest.first_mut();

        match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
                if std::mem::replace(&mut st.custom_link_drag_selection, false) {
                    self.deselect_child(child_tree, rev_tree.as_deref_mut(), layout, viewport, renderer);
                    shell.request_redraw();
                }
                if let Some(pos) = cursor.position()
                    && layout.bounds().contains(pos)
                {
                    // Ensure `Rich.hovered_link` is synchronized with `pos` before press.
                    self.child.update(
                        child_tree,
                        &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: pos }),
                        layout,
                        iced::advanced::mouse::Cursor::Available(pos),
                        renderer,
                        shell,
                        viewport,
                    );
                    let was_captured = shell.is_event_captured();
                    self.child
                        .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                    let captured_by_link = !was_captured && shell.is_event_captured();
                    st.press_origin = Some(pos);
                    st.pressed_on_link = captured_by_link;
                    st.drag_selected_chars = false;
                } else {
                    st.press_origin = None;
                    st.pressed_on_link = false;
                    st.drag_selected_chars = false;
                    self.child
                        .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                }
            }
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                if let Some(origin) = st.press_origin {
                    let dist = origin.distance(*position);
                    if !st.drag_selected_chars && dist <= self.slop_px {
                        // Within click-slop deadzone: keep `Rich` locked onto `origin` so minor
                        // pointer drift near the edge of a link never drops `hovered_link`.
                        self.child.update(
                            child_tree,
                            &iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                                position: origin,
                            }),
                            layout,
                            iced::advanced::mouse::Cursor::Available(origin),
                            renderer,
                            shell,
                            viewport,
                        );
                    } else if st.pressed_on_link && self.selectable {
                        // Press started on a link (which captured `ButtonPressed`), so drive
                        // paragraph selection directly once the drag selects >= 1 character!
                        let mut sel = iced::advanced::widget::operation::text::select(
                            origin,
                            *position,
                            iced::advanced::text::Target::Character,
                        );
                        self.child
                            .operate(child_tree, layout, viewport, renderer, &mut sel);
                        if let Some(ref mut rev) = self.revealed_child
                            && let Some(rt) = rev_tree.as_deref_mut()
                        {
                            let mut sel_rev = iced::advanced::widget::operation::text::select(
                                origin,
                                *position,
                                iced::advanced::text::Target::Character,
                            );
                            rev.operate(rt, layout, viewport, renderer, &mut sel_rev);
                        }
                        if element_has_text_selection(
                            &mut self.child,
                            child_tree,
                            layout,
                            viewport,
                            renderer,
                        ) {
                            st.drag_selected_chars = true;
                            st.custom_link_drag_selection = true;
                            self.child.update(
                                child_tree,
                                event,
                                layout,
                                iced::advanced::mouse::Cursor::Unavailable,
                                renderer,
                                shell,
                                viewport,
                            );
                            shell.request_redraw();
                        } else if st.drag_selected_chars {
                            self.deselect_child(
                                child_tree,
                                rev_tree.as_deref_mut(),
                                layout,
                                viewport,
                                renderer,
                            );
                            shell.request_redraw();
                        } else {
                            self.deselect_child(
                                child_tree,
                                rev_tree.as_deref_mut(),
                                layout,
                                viewport,
                                renderer,
                            );
                            self.child
                                .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                        }
                    } else {
                        self.child
                            .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                    }
                } else {
                    self.child
                        .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                }
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                let origin = st.press_origin.take();
                let pressed_on_link = std::mem::replace(&mut st.pressed_on_link, false);
                let drag_selected_chars = std::mem::replace(&mut st.drag_selected_chars, false);
                if pressed_on_link {
                    if drag_selected_chars {
                        // Intentional multi-character drag selection: cancel `span_pressed`
                        // without firing `on_link_click`, leaving the text highlighted.
                        self.child.update(
                            child_tree,
                            &iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                                position: iced::Point::ORIGIN,
                            }),
                            layout,
                            iced::advanced::mouse::Cursor::Unavailable,
                            renderer,
                            shell,
                            viewport,
                        );
                        self.child.update(
                            child_tree,
                            event,
                            layout,
                            iced::advanced::mouse::Cursor::Unavailable,
                            renderer,
                            shell,
                            viewport,
                        );
                    } else if let (Some(orig), Some(cur)) = (origin, cursor.position()) {
                        self.deselect_child(child_tree, rev_tree, layout, viewport, renderer);
                        let effective_pos = if orig.distance(cur) <= self.slop_px {
                            orig
                        } else {
                            cur
                        };
                        self.child.update(
                            child_tree,
                            &iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                                position: effective_pos,
                            }),
                            layout,
                            iced::advanced::mouse::Cursor::Available(effective_pos),
                            renderer,
                            shell,
                            viewport,
                        );
                        self.child.update(
                            child_tree,
                            event,
                            layout,
                            iced::advanced::mouse::Cursor::Available(effective_pos),
                            renderer,
                            shell,
                            viewport,
                        );
                    } else {
                        self.child
                            .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                    }
                } else {
                    self.child
                        .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                }
            }
            _ => {
                self.child
                    .update(child_tree, event, layout, cursor, renderer, shell, viewport);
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
        let st = tree.state.downcast_ref::<RichClickSlopState>();
        if st.drag_selected_chars {
            return iced::advanced::mouse::Interaction::Text;
        }
        self.child
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        if cursor.is_over(layout.bounds())
            && let Some(ref rev) = self.revealed_child
            && tree.children.len() > 1
        {
            rev.draw(
                &tree.children[1],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
            return;
        }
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

/// Clickable card/quote container wrapper that lets child widgets (such as `rich_text` inline
/// links) handle pointer clicks first and only publishes `on_click` on a clean primary click
/// (`ButtonPressed` + `ButtonReleased` within [`RICH_CLICK_SLOP_PX`] and with zero selected text)
/// when no child widget captured the release.
pub fn link_yielding_click_area<'a, Message: Clone + 'a>(
    child: Element<'a, Message>,
    on_click: Option<Message>,
) -> Element<'a, Message> {
    let Some(msg) = on_click else {
        return child;
    };
    LinkYieldingClickArea {
        child,
        on_click: msg,
    }
    .boxed()
}

/// Returns `true` when any descendant widget inside `child` currently holds a
/// non-empty native text selection (queried via `operation::text::copy()`).
pub(crate) fn element_has_text_selection<Message>(
    child: &mut Element<'_, Message>,
    child_tree: &mut iced::advanced::widget::Tree,
    layout: iced::advanced::Layout,
    viewport: &iced::Rectangle,
    renderer: &iced::Renderer,
) -> bool {
    use iced::advanced::Widget as _;
    use iced::advanced::widget::Operation;
    let mut copy = iced::advanced::widget::operation::text::copy();
    child.operate(
        child_tree,
        layout,
        viewport,
        renderer,
        &mut iced::advanced::widget::operation::black_box(&mut copy),
    );
    matches!(
        copy.finish(),
        iced::advanced::widget::operation::Outcome::Some(s) if !s.is_empty()
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeferredClickSource {
    Mouse,
    Touch(iced::touch::Finger),
}

/// Shared press-and-release click state machine for container wrappers
/// ([`LinkYieldingClickArea`] and `UniversalCardMouseArea`) that leave
/// `ButtonPressed(Left)` uncaptured so `iced_winit`'s native text selection
/// can start across selectable `rich_text` children, then fire a click on
/// release within [`RICH_CLICK_SLOP_PX`] when no text is selected.
///
/// Tracks keyboard modifiers so `Alt+Click` (used by outer selectable
/// `UniversalCard`s for multi-select) suppresses deferred click-on-release
/// in nested wrappers and never double-fires on release.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct DeferredClickState {
    press: Option<(DeferredClickSource, iced::Point)>,
    modifiers: iced::keyboard::Modifiers,
}

impl DeferredClickState {
    pub(crate) fn clear(&mut self) {
        self.press = None;
    }

    pub(crate) fn observe_modifiers(&mut self, event: &iced::Event) {
        match event {
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(mods)) => {
                self.modifiers = *mods;
            }
            iced::Event::Window(iced::window::Event::Unfocused) => {
                self.modifiers = iced::keyboard::Modifiers::empty();
            }
            _ => {}
        }
    }

    pub(crate) fn alt_held(&self) -> bool {
        self.modifiers.alt()
    }

    pub(crate) fn record_press(
        &mut self,
        event: &iced::Event,
        cursor: iced::advanced::mouse::Cursor,
        bounds: iced::Rectangle,
        already_captured: bool,
    ) {
        let Some((src, pos)) = (match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
                cursor.position().map(|p| (DeferredClickSource::Mouse, p))
            }
            iced::Event::Touch(iced::touch::Event::FingerPressed { id, position }) => {
                Some((DeferredClickSource::Touch(*id), *position))
            }
            _ => None,
        }) else {
            return;
        };
        if !already_captured && !self.modifiers.alt() && bounds.contains(pos) {
            if self.press.is_none() || matches!(self.press, Some((prev_src, _)) if prev_src == src)
            {
                self.press = Some((src, pos));
            }
        } else if matches!(self.press, Some((prev_src, _)) if prev_src == src) {
            self.press = None;
        }
    }

    /// Processes a release or cancellation event. Returns `true` iff a clean
    /// click completed within [`RICH_CLICK_SLOP_PX`] and with zero selected text.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn handle_release_or_cancel<Message>(
        &mut self,
        event: &iced::Event,
        cursor: iced::advanced::mouse::Cursor,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        child: &mut Element<'_, Message>,
        child_tree: &mut iced::advanced::widget::Tree,
        already_captured: bool,
        has_handler: bool,
    ) -> bool {
        let (prev, release_pos) = match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                let prev = match self.press {
                    Some((DeferredClickSource::Mouse, orig)) => {
                        self.press = None;
                        Some(orig)
                    }
                    _ => None,
                };
                (prev, cursor.position())
            }
            iced::Event::Touch(iced::touch::Event::FingerLifted { id, position }) => {
                let prev = match self.press {
                    Some((DeferredClickSource::Touch(prev_id), orig)) if prev_id == *id => {
                        self.press = None;
                        Some(orig)
                    }
                    _ => None,
                };
                (prev, Some(*position))
            }
            iced::Event::Touch(iced::touch::Event::FingerLost { id, .. }) => {
                if matches!(
                    self.press,
                    Some((DeferredClickSource::Touch(prev_id), _)) if prev_id == *id
                ) {
                    self.press = None;
                }
                return false;
            }
            iced::Event::Window(iced::window::Event::Unfocused) => {
                self.press = None;
                return false;
            }
            _ => return false,
        };

        if !already_captured
            && has_handler
            && let (Some(orig), Some(cur)) = (prev, release_pos)
            && layout.bounds().contains(cur)
            && orig.distance(cur) <= RICH_CLICK_SLOP_PX
        {
            !element_has_text_selection(child, child_tree, layout, viewport, renderer)
        } else {
            false
        }
    }
}

struct LinkYieldingClickArea<'a, Message> {
    child: Element<'a, Message>,
    on_click: Message,
}

impl<'a, Message> iced::advanced::widget::Meta for LinkYieldingClickArea<'a, Message> {}

impl<'a, Message: Clone> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for LinkYieldingClickArea<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<DeferredClickState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(DeferredClickState::default())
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
            .downcast_mut::<DeferredClickState>()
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

        let st = tree.state.downcast_mut::<DeferredClickState>();
        match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
            | iced::Event::Touch(iced::touch::Event::FingerPressed { .. }) => {
                st.record_press(event, cursor, layout.bounds(), shell.is_event_captured());
            }
            _ => {
                if st.handle_release_or_cancel(
                    event,
                    cursor,
                    layout,
                    viewport,
                    renderer,
                    &mut self.child,
                    &mut tree.children[0],
                    shell.is_event_captured(),
                    true,
                ) {
                    shell.publish(self.on_click.clone());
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
        let inner = self.child.mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        );
        if inner != iced::advanced::mouse::Interaction::None {
            return inner;
        }
        if cursor.is_over(layout.bounds()) {
            iced::advanced::mouse::Interaction::Pointer
        } else {
            inner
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
        window: iced::Size,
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;
    use iced::advanced::Layout;
    use iced::advanced::graphics::core::Widget as _;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Tree;
    use iced::widget::container;
    use scry_core::split_spans_with_match_ranges;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum TestLink {
        Mention(String),
        Hashtag(String),
        Url(String),
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum TestMsg {
        Link(TestLink),
        QuotedCardClicked,
    }

    #[tokio::test]
    async fn iced_rich_text_renders_inline_links_highlights_and_yields_outer_click_area_to_links() {
        let raw_spans = vec![
            RichTextSpan::link("@alice", TestLink::Mention("alice".to_string())),
            RichTextSpan::plain(" posted about "),
            RichTextSpan::link("#rustlang", TestLink::Hashtag("rustlang".to_string())),
            RichTextSpan::plain(" at "),
            RichTextSpan::link(
                "https://example.org",
                TestLink::Url("https://example.org".to_string()),
            )
            .with_underline(true),
        ];
        let highlighted =
            split_spans_with_match_ranges(raw_spans, std::slice::from_ref(&(20..29)));
        let built = build_iced_rich_text_spans(
            &highlighted,
            DARK_PALETTE.text_primary,
            &DARK_PALETTE,
            true,
        );
        assert!(
            built.iter().any(|sp| {
                sp.highlight
                    .as_ref()
                    .is_some_and(|h| h.background == DARK_PALETTE.match_highlight.into())
            })
        );
        assert!(built.iter().any(|sp| sp.underline));

        let non_interactive = build_iced_rich_text_spans(
            &highlighted,
            DARK_PALETTE.text_primary,
            &DARK_PALETTE,
            false,
        );
        assert!(non_interactive.iter().all(|sp| sp.link.is_none()));

        let code_built = build_iced_rich_text_spans::<TestLink>(
            &[
                RichTextSpan::styled("let x = 1;", RichTextStyle::InlineCode),
                RichTextSpan::styled("fn main() {}", RichTextStyle::BlockCode),
            ],
            DARK_PALETTE.text_primary,
            &DARK_PALETTE,
            false,
        );
        assert_eq!(code_built.len(), 2);
        for sp in &code_built {
            assert_eq!(
                sp.highlight.as_ref().map(|h| h.background),
                Some(DARK_PALETTE.bg_input.into()),
                "InlineCode and BlockCode must use palette.bg_input matching egui"
            );
        }

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            None,
        )
        .await
        .expect("headless renderer");
        let viewport = iced::Rectangle::with_size(Size::new(500.0, 200.0));
        let limits = Limits::new(Size::ZERO, viewport.size());

        let mut el: Element<'static, TestMsg> = {
            let body = render_rich_text_spans(
                &highlighted,
                14.0,
                DARK_PALETTE.text_primary,
                &DARK_PALETTE,
                false,
                false,
                TestMsg::Link,
            );
            link_yielding_click_area(
                container(body).padding([12, 16]).width(Length::Fill).boxed(),
                Some(TestMsg::QuotedCardClicked),
            )
        };
        let mut tree = Tree::new(&el);
        el.diff(&mut tree);
        el.layout(&mut tree, &renderer, &limits);
        let lay = Layout::new(tree.size);

        // 1. Click on @alice at the start of the first line -> emits TestMsg::Link(Mention("alice")), NOT QuotedCardClicked!
        let link_pt = iced::Point::new(22.0, 18.0);
        let mut bus = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: link_pt }),
                lay,
                iced::mouse::Cursor::Available(link_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                lay,
                iced::mouse::Cursor::Available(link_pt),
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
                iced::mouse::Cursor::Available(link_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let msgs: Vec<TestMsg> = bus.drain().map(|(m, _)| m).collect();
        assert_eq!(
            msgs,
            vec![TestMsg::Link(TestLink::Mention("alice".to_string()))]
        );

        // 2. Click on non-link area of the quoted card -> emits TestMsg::QuotedCardClicked!
        let pad_pt = iced::Point::new(460.0, 18.0);
        let mut bus2 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus2,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: pad_pt }),
                lay,
                iced::mouse::Cursor::Available(pad_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                lay,
                iced::mouse::Cursor::Available(pad_pt),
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
                iced::mouse::Cursor::Available(pad_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let msgs2: Vec<TestMsg> = bus2.drain().map(|(m, _)| m).collect();
        assert_eq!(msgs2, vec![TestMsg::QuotedCardClicked]);

        // 3. Selectable rich text: jittered click (~6px) on @alice still clicks link without
        // selecting text, jittered click (~6.5px) on prose still clicks outer card, while an
        // intentional multi-character drag (>= 36px) starting on @alice selects text instead of
        // firing the link!
        let mut sel_el: Element<'static, TestMsg> = {
            let body = render_rich_text_spans(
                &highlighted,
                14.0,
                DARK_PALETTE.text_primary,
                &DARK_PALETTE,
                true,
                false,
                TestMsg::Link,
            );
            link_yielding_click_area(
                container(body).padding([12, 16]).width(Length::Fill).boxed(),
                Some(TestMsg::QuotedCardClicked),
            )
        };
        let mut sel_tree = Tree::new(&sel_el);
        sel_el.diff(&mut sel_tree);
        sel_el.layout(&mut sel_tree, &renderer, &limits);
        let sel_lay = Layout::new(sel_tree.size);

        let jitter_link_end = iced::Point::new(link_pt.x + 6.0, link_pt.y + 1.5);
        let mut bus3 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus3,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: link_pt }),
                sel_lay,
                iced::mouse::Cursor::Available(link_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                sel_lay,
                iced::mouse::Cursor::Available(link_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position: jitter_link_end,
                }),
                sel_lay,
                iced::mouse::Cursor::Available(jitter_link_end),
                &renderer,
                &mut sh,
                &viewport,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                sel_lay,
                iced::mouse::Cursor::Available(jitter_link_end),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let msgs3: Vec<TestMsg> = bus3.drain().map(|(m, _)| m).collect();
        assert_eq!(
            msgs3,
            vec![TestMsg::Link(TestLink::Mention("alice".to_string()))],
            "Jittered (~6px) click on selectable @alice link must still fire Link click"
        );

        // Jittered click (~6.5px) on card padding/prose -> fires QuotedCardClicked!
        let jitter_pad_end = iced::Point::new(pad_pt.x - 6.0, pad_pt.y + 2.0);
        let mut bus4 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus4,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                sel_lay,
                iced::mouse::Cursor::Available(pad_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position: jitter_pad_end,
                }),
                sel_lay,
                iced::mouse::Cursor::Available(jitter_pad_end),
                &renderer,
                &mut sh,
                &viewport,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                sel_lay,
                iced::mouse::Cursor::Available(jitter_pad_end),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let msgs4: Vec<TestMsg> = bus4.drain().map(|(m, _)| m).collect();
        assert_eq!(
            msgs4,
            vec![TestMsg::QuotedCardClicked],
            "Sub-8px jitter on LinkYieldingClickArea must still fire QuotedCardClicked"
        );

        // Intentional drag (+45px) starting on @alice -> selects text and suppresses Link click!
        let drag_link_end = iced::Point::new(link_pt.x + 45.0, link_pt.y);
        let mut bus5 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus5,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: link_pt }),
                sel_lay,
                iced::mouse::Cursor::Available(link_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                sel_lay,
                iced::mouse::Cursor::Available(link_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position: drag_link_end,
                }),
                sel_lay,
                iced::mouse::Cursor::Available(drag_link_end),
                &renderer,
                &mut sh,
                &viewport,
            );
            sel_el.update(
                &mut sel_tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                sel_lay,
                iced::mouse::Cursor::Available(drag_link_end),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let msgs5: Vec<TestMsg> = bus5.drain().map(|(m, _)| m).collect();
        assert!(
            msgs5.is_empty(),
            "Intentional multi-character drag starting on a link must select text instead of firing click"
        );
        let copied = {
            use iced::advanced::widget::Operation;
            let mut copy = iced::advanced::widget::operation::text::copy();
            sel_el.operate(
                &mut sel_tree,
                sel_lay,
                &viewport,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut copy),
            );
            match copy.finish() {
                iced::advanced::widget::operation::Outcome::Some(s) => s,
                _ => String::new(),
            }
        };
        assert!(
            !copied.is_empty(),
            "Dragging +45px from @alice must produce a non-empty text selection"
        );
    }

    pub(crate) fn measure_underline_bands(
        wu: u32,
        hu: u32,
        rgba_u: &[u8],
        rgba_n: &[u8],
    ) -> Vec<(usize, Vec<u8>)> {
        let mut row_max_diff = vec![0u8; hu as usize];
        for y in 0..hu {
            let mut best = 0u8;
            for x in 40..160.min(wu) {
                let idx = ((y * wu + x) * 4) as usize;
                let d = rgba_u[idx]
                    .abs_diff(rgba_n[idx])
                    .max(rgba_u[idx + 1].abs_diff(rgba_n[idx + 1]))
                    .max(rgba_u[idx + 2].abs_diff(rgba_n[idx + 2]));
                if d > best {
                    best = d;
                }
            }
            row_max_diff[y as usize] = best;
        }
        let mut bands: Vec<(usize, Vec<u8>)> = Vec::new();
        let mut y = 0usize;
        while y < row_max_diff.len() {
            if row_max_diff[y] > 4 {
                let start = y;
                let mut prof = Vec::new();
                while y < row_max_diff.len() && row_max_diff[y] > 4 {
                    prof.push(row_max_diff[y]);
                    y += 1;
                }
                bands.push((start, prof));
            } else {
                y += 1;
            }
        }
        bands
    }

    #[test]
    fn underline_thickness_is_consistent_across_lines() {
        use crate::theme::DARK_PALETTE;
        use iced::widget::{column, container};

        let make_el = |underlined: bool, font_size: f32| -> Element<'static, ()> {
            let mut spans: Vec<RichTextSpan<String>> = Vec::new();
            for i in 0..6 {
                if i > 0 {
                    spans.push(RichTextSpan::plain("\n"));
                }
                spans.push(
                    RichTextSpan::styled(
                        format!(">>100000{i} underlined link sample"),
                        RichTextStyle::QuoteLink,
                    )
                    .with_underline(underlined),
                );
            }
            let rt = render_rich_text_spans(
                &spans,
                font_size,
                DARK_PALETTE.text_primary,
                &DARK_PALETTE,
                false,
                true,
                |_| (),
            );
            container(column![rt]).padding(10).boxed()
        };

        let mut failures = Vec::new();
        for font_size in [12.0_f32, 13.0, 13.5, 14.0, 15.4, 17.6] {
            let (wu, hu, rgba_u, _) = crate::screenshot::render_element_to_png(
                make_el(true, font_size),
                420.0,
                &DARK_PALETTE,
            )
            .expect("render underlined");
            let (wn, hn, rgba_n, _) = crate::screenshot::render_element_to_png(
                make_el(false, font_size),
                420.0,
                &DARK_PALETTE,
            )
            .expect("render non-underlined");
            assert_eq!((wu, hu), (wn, hn));

            let bands = measure_underline_bands(wu, hu, &rgba_u, &rgba_n);
            assert_eq!(
                bands.len(),
                6,
                "font_size={font_size}: expected 6 underline bands, got {:?}",
                bands
            );
            let min_rows = bands.iter().map(|(_, p)| p.len()).min().unwrap_or(0);
            let max_rows = bands.iter().map(|(_, p)| p.len()).max().unwrap_or(0);
            let min_peak = bands
                .iter()
                .map(|(_, p)| p.iter().copied().max().unwrap_or(0))
                .min()
                .unwrap_or(0);
            let max_peak = bands
                .iter()
                .map(|(_, p)| p.iter().copied().max().unwrap_or(0))
                .max()
                .unwrap_or(0);
            if min_rows != max_rows || max_rows > 1 || max_peak.abs_diff(min_peak) > 5 {
                failures.push(format!(
                    "font_size={font_size}: inconsistent underline bands (rows {min_rows}..={max_rows}, peak {min_peak}..={max_peak}): {bands:?}"
                ));
            }
        }

        assert!(
            failures.is_empty(),
            "Inconsistent underline rendering detected:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn snap_underline_quad_produces_exact_physical_pixel_alignment_across_scales() {
        let clip = iced::Rectangle::new(iced::Point::ORIGIN, Size::new(500.0, 500.0));
        for scale in [1.0_f32, 1.1, 1.25, 1.5, 2.0] {
            let expected_phys_h = (1.0 * scale).round().max(1.0);
            for offset_y in [0.0_f32, 0.25, 0.33, 0.5, 0.67, 10.3, 10.5] {
                let bounds = iced::Rectangle::new(
                    iced::Point::new(10.25, offset_y),
                    Size::new(300.0, 200.0),
                );
                let region = iced::Rectangle::new(
                    iced::Point::new(0.0, 18.2 * 3.0),
                    Size::new(120.4, 22.88),
                );
                let quad = snap_underline_quad(bounds, region, 19.6, scale, false, &clip)
                    .expect("snapped quad");
                let top_phys = quad.y * scale;
                let bot_phys = (quad.y + quad.height) * scale;
                assert!(
                    (top_phys - top_phys.round()).abs() < 1e-4,
                    "scale={scale}, offset_y={offset_y}: top_phys={top_phys} must be integer"
                );
                assert!(
                    ((bot_phys - top_phys) - expected_phys_h).abs() < 1e-4,
                    "scale={scale}, offset_y={offset_y}: phys height={} must equal {expected_phys_h}",
                    bot_phys - top_phys
                );
            }
        }
    }
}
