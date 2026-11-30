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
    let mut out = Vec::with_capacity(spans.len());

    for item in spans {
        if item.text.is_empty() {
            continue;
        }
        let mut sp = span(item.text.clone());

        let (mut fg, mut bg_opt, use_mono) = match item.style {
            RichTextStyle::Plain => (
                if item.link.is_some() {
                    palette.accent
                } else {
                    default_text_color
                },
                None,
                false,
            ),
            RichTextStyle::Muted => (palette.text_muted, None, false),
            RichTextStyle::Accent => (palette.accent, None, false),
            RichTextStyle::AccentOrange => (palette.accent_orange, None, false),
            RichTextStyle::Quote => (palette.accent_green, None, false),
            RichTextStyle::PinkQuote => (pink_col, None, false),
            RichTextStyle::Danger => (palette.danger, None, false),
            RichTextStyle::Callout => (palette.accent_orange, Some(palette.bg_input), false),
            RichTextStyle::Spoiler { revealed: false } => {
                (palette.text_muted, Some(palette.bg_input), false)
            }
            RichTextStyle::Spoiler { revealed: true } => {
                (default_text_color, Some(palette.bg_input), false)
            }
            RichTextStyle::InlineCode | RichTextStyle::BlockCode => {
                (code_col, Some(palette.bg_input), true)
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
        if use_mono {
            sp = sp.font(Font::MONOSPACE);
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

/// Renders domain-neutral [`RichTextSpan<Link>`]s as a selectable `iced::widget::rich_text`
/// element, suppressing interactive link targets and selection when `for_screenshot` is `true`.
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
    let built = build_iced_rich_text_spans(spans, default_text_color, palette, !for_screenshot);
    let mut widget = rich_text(built)
        .size(font_size.max(8.0))
        .color(default_text_color)
        .width(Length::Fill)
        .wrapping(text::Wrapping::WordOrGlyph)
        .on_link_click(on_link);
    if !for_screenshot && selectable {
        widget = widget.selectable(true);
    }
    widget.boxed()
}

/// Clickable card/quote container wrapper that lets child widgets (such as `rich_text` inline
/// links) handle pointer clicks first and only publishes `on_click` on a clean primary click
/// (`ButtonPressed` + `ButtonReleased` within 5px) when no child widget captured the release.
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

#[derive(Debug, Default, Clone, Copy)]
struct ClickAreaState {
    press_pos: Option<iced::Point>,
    child_captured_press: bool,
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
        iced::advanced::widget::tree::Tag::of::<ClickAreaState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(ClickAreaState::default())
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
        let was_captured_before = shell.is_event_captured();
        self.child.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
        let child_captured = !was_captured_before && shell.is_event_captured();

        let st = tree.state.downcast_mut::<ClickAreaState>();
        match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
                if let Some(pos) = cursor.position()
                    && layout.bounds().contains(pos)
                {
                    st.press_pos = Some(pos);
                    st.child_captured_press = child_captured;
                } else {
                    st.press_pos = None;
                    st.child_captured_press = false;
                }
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                let prev = st.press_pos.take();
                let pressed_on_child_link = std::mem::replace(&mut st.child_captured_press, false);
                if !child_captured
                    && !pressed_on_child_link
                    && let (Some(orig), Some(cur)) = (prev, cursor.position())
                    && layout.bounds().contains(cur)
                    && orig.distance(cur) <= 5.0
                {
                    shell.publish(self.on_click.clone());
                    shell.capture_event();
                }
            }
            _ => {}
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
        if inner != iced::advanced::mouse::Interaction::None
            && inner != iced::advanced::mouse::Interaction::Text
        {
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
}

#[cfg(test)]
mod tests {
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
    }
}
