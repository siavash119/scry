//! Non-interactive floating `QuoteHoverPreview` overlay and lightweight hover-trigger channel
//! for `scry-iced`.

use std::sync::{Arc, Mutex};

use iced::advanced::Widget as _;
use iced::widget::{column, container, image, row, text};
use iced::{Alignment, Border, Element, Length, Padding, Point, Rectangle, Shadow, Size, Vector, Widget as _};
use scry_core::{
    MediaKey, QUOTE_HOVER_PREVIEW_THUMB_BOX, QuoteHoverPreviewCard, QuoteHoverPreviewStatus, TabId,
    compute_quote_hover_preview_max_size, compute_quote_hover_preview_pos,
};

use crate::media::{MediaCache, compute_aspect_fitted_size, handle_pixel_dimensions};
use crate::rich_text::build_iced_rich_text_spans;
use crate::theme::AppPalette;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteHoverHit {
    pub target_key: String,
    pub origin_keys: Vec<String>,
}

/// Shared per-tab channel connecting descendant hover triggers (`ClickSlopRichText`,
/// `ReadOnlyEditorGuard`, and [`quote_hover_trigger`]) to an enclosing
/// [`QuoteHoverPreviewOverlay`] without requiring per-frame plugin message round-trips.
#[derive(Debug, Default, Clone)]
pub struct QuoteHoverChannel {
    slot: Arc<Mutex<Option<QuoteHoverHit>>>,
    active_key: Arc<Mutex<Option<String>>>,
}

impl QuoteHoverChannel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears the per-event hit slot before dispatching `child.update(...)`.
    pub fn begin_event(&self) {
        if let Ok(mut guard) = self.slot.lock() {
            *guard = None;
        }
    }

    /// Reports a hovered quote/backlink key from a descendant widget.
    /// The enclosing [`QuoteHoverPreviewOverlay`] pairs this key with its own un-scrolled
    /// cursor coordinates so scrolled content offsets never skew popup placement.
    pub fn report_hit(&self, key: String) {
        if let Ok(mut guard) = self.slot.lock() {
            *guard = Some(QuoteHoverHit {
                target_key: key,
                origin_keys: Vec::new(),
            });
        }
    }

    /// Returns `true` if a descendant widget has already reported a hover hit during this event.
    pub fn has_hit(&self) -> bool {
        self.slot.lock().ok().is_some_and(|g| g.is_some())
    }

    /// Stamps the originating card's canonical hover keys onto the current hover hit if no
    /// nearer nested card has already claimed origin ownership.
    pub fn set_hit_origin_if_unset(&self, origin_keys: &[String]) {
        if origin_keys.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.slot.lock()
            && let Some(ref mut hit) = *guard
            && hit.origin_keys.is_empty()
        {
            hit.origin_keys.extend(origin_keys.iter().cloned());
        }
    }

    /// Reads the reported [`QuoteHoverHit`] after `child.update(...)` completes.
    pub fn take_hit(&self) -> Option<QuoteHoverHit> {
        self.slot.lock().ok().and_then(|mut guard| guard.take())
    }

    /// Updates the currently active quote-hover target key (written by
    /// [`QuoteHoverPreviewOverlay`] whenever the hovered target changes or dismisses).
    pub fn set_active_key(&self, key: Option<String>) {
        if let Ok(mut guard) = self.active_key.lock() {
            *guard = key;
        }
    }

    /// Returns `true` when any key in `keys` matches the currently active hovered quote target.
    pub fn is_any_active_key(&self, keys: &[String]) -> bool {
        self.active_key
            .lock()
            .ok()
            .is_some_and(|guard| guard.as_deref().is_some_and(|k| keys.iter().any(|cand| cand == k)))
    }

    /// Returns `true` when `key` matches the currently active hovered quote target.
    pub fn is_active_key(&self, key: &str) -> bool {
        self.active_key
            .lock()
            .ok()
            .is_some_and(|guard| guard.as_deref() == Some(key))
    }
}

/// Wraps any clickable pill/link widget (such as Chan `Replies: >>67890` or X `Replies: @handle`)
/// so hovering it reports `(key, cursor_pos)` into `channel` without capturing or interfering
/// with clicks, right-clicks, or drag-selection.
pub fn quote_hover_trigger<'a, Message: 'a>(
    child: Element<'a, Message>,
    key: String,
    channel: QuoteHoverChannel,
) -> Element<'a, Message> {
    QuoteHoverTrigger {
        child,
        key,
        channel,
    }
    .boxed()
}

struct QuoteHoverTrigger<'a, Message> {
    child: Element<'a, Message>,
    key: String,
    channel: QuoteHoverChannel,
}

impl<'a, Message> iced::advanced::widget::Meta for QuoteHoverTrigger<'a, Message> {}

impl<'a, Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for QuoteHoverTrigger<'a, Message>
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
        viewport: &Rectangle,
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
        viewport: &Rectangle,
    ) {
        self.child.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
        if matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
        ) && let Some(pos) = cursor.position()
            && viewport.contains(pos)
            && layout.bounds().contains(pos)
        {
            self.channel.report_hit(self.key.clone());
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.child.mouse_interaction(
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
        viewport: &Rectangle,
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
        viewport: &Rectangle,
        translation: Vector,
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

/// Wraps a rendered post card so that when the enclosing [`QuoteHoverPreviewOverlay`] is
/// currently hovering a quote/reply targeting `target_key`, a crisp 2px rounded border is drawn
/// over the visible card bounds with zero layout shift.
pub fn quote_hover_target<'a, Message: 'a>(
    child: Element<'a, Message>,
    target_key: String,
    channel: QuoteHoverChannel,
    palette: &AppPalette,
) -> Element<'a, Message> {
    quote_hover_target_any(child, vec![target_key], channel, palette)
}

/// Like [`quote_hover_target`], matching against any of `target_keys` (e.g. Chan cross-thread
/// inline replies reachable via either `>>>/board/post` or `>>>/board/thread#ppost`).
pub fn quote_hover_target_any<'a, Message: 'a>(
    child: Element<'a, Message>,
    target_keys: Vec<String>,
    channel: QuoteHoverChannel,
    palette: &AppPalette,
) -> Element<'a, Message> {
    QuoteHoverTarget {
        child,
        target_keys,
        channel,
        border_color: crate::rich_text::rich_quote_link_color(palette),
    }
    .boxed()
}

struct QuoteHoverTarget<'a, Message> {
    child: Element<'a, Message>,
    target_keys: Vec<String>,
    channel: QuoteHoverChannel,
    border_color: iced::Color,
}

impl<'a, Message> iced::advanced::widget::Meta for QuoteHoverTarget<'a, Message> {}

impl<'a, Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for QuoteHoverTarget<'a, Message>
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
        viewport: &Rectangle,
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
        viewport: &Rectangle,
    ) {
        let is_cursor_move = matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
        );
        let had_hit_before = is_cursor_move && self.channel.has_hit();
        self.child.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
        if is_cursor_move && !had_hit_before {
            self.channel.set_hit_origin_if_unset(&self.target_keys);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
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
        viewport: &Rectangle,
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
        if self.channel.is_any_active_key(&self.target_keys) {
            let bounds = layout.bounds();
            if bounds.intersects(viewport) {
                use iced::advanced::Renderer as _;
                renderer.fill_quad(
                    iced::advanced::renderer::Quad {
                        bounds,
                        border: Border {
                            color: self.border_color,
                            width: 2.0,
                            radius: 6.0.into(),
                        },
                        shadow: Shadow::default(),
                        snap: true,
                    },
                    iced::Background::Color(iced::Color::TRANSPARENT),
                );
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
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

/// Builds a read-only floating `QuoteHoverPreview` card element from a [`QuoteHoverPreviewCard`].
pub fn build_quote_hover_preview_card<Message: 'static>(
    card: &QuoteHoverPreviewCard,
    palette: AppPalette,
    font_scale: f32,
    cached_thumb: Option<iced::widget::image::Handle>,
) -> Element<'static, Message> {
    let scale = font_scale.clamp(0.75, 2.0);
    let inner: Element<'static, Message> = match &card.status {
        QuoteHoverPreviewStatus::Loading(msg) => text(msg.clone())
            .size(12.5 * scale)
            .color(palette.text_muted)
            .boxed(),
        QuoteHoverPreviewStatus::Unavailable(msg) => text(msg.clone())
            .size(12.5 * scale)
            .color(palette.text_muted)
            .boxed(),
        QuoteHoverPreviewStatus::Ready => {
            let mut header = row![].spacing(6).align_y(Alignment::Center);
            if !card.author.is_empty() {
                header = header.push(
                    text(card.author.clone())
                        .size(12.5 * scale)
                        .color(palette.accent)
                        .font(iced::Font {
                            weight: iced::font::Weight::Bold,
                            ..iced::Font::DEFAULT
                        })
                        .boxed(),
                );
            }
            if card.is_op {
                let p = palette;
                header = header.push(
                    container(text("OP").size(10.5 * scale).color(p.accent))
                        .padding(Padding::from([1.0, 5.0]))
                        .style(move |_| container::Style {
                            background: Some(p.bg_card_hover.into()),
                            border: Border {
                                color: p.accent,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        })
                        .boxed(),
                );
            }
            if card.is_you {
                let p = palette;
                header = header.push(
                    container(text("(You)").size(10.5 * scale).color(p.accent_orange))
                        .padding(Padding::from([1.0, 5.0]))
                        .style(move |_| container::Style {
                            background: Some(p.bg_card_hover.into()),
                            border: Border {
                                color: p.accent_orange,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        })
                        .boxed(),
                );
            }
            for chip in &card.header_meta {
                if !chip.is_empty() {
                    header = header.push(
                        text(chip.clone())
                            .size(11.5 * scale)
                            .color(palette.text_muted)
                            .boxed(),
                    );
                }
            }

            let mut col = column![header.wrap()].spacing(6).width(Length::Shrink);

            if let Some(ref title) = card.title
                && !title.is_empty()
            {
                col = col.push(
                    text(title.clone())
                        .size(13.0 * scale)
                        .color(palette.text_primary)
                        .font(iced::Font {
                            weight: iced::font::Weight::Bold,
                            ..iced::Font::DEFAULT
                        })
                        .boxed(),
                );
            }

            let body_el: Option<Element<'static, Message>> = if !card.body_spans.is_empty() {
                let spans = build_iced_rich_text_spans(
                    &card.body_spans,
                    palette.text_primary,
                    &palette,
                    false,
                );
                Some(
                    iced::widget::rich_text(spans)
                        .size(13.0 * scale)
                        .color(palette.text_primary)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                        .selectable(false)
                        .boxed(),
                )
            } else {
                None
            };

            if let Some(handle) = cached_thumb {
                let thumb_sz = handle_pixel_dimensions(&handle)
                    .map(|(w, h)| {
                        compute_aspect_fitted_size(
                            w,
                            h,
                            QUOTE_HOVER_PREVIEW_THUMB_BOX,
                            Some(QUOTE_HOVER_PREVIEW_THUMB_BOX),
                        )
                    })
                    .unwrap_or(Size::new(
                        QUOTE_HOVER_PREVIEW_THUMB_BOX,
                        QUOTE_HOVER_PREVIEW_THUMB_BOX,
                    ));
                let thumb_el: Element<'static, Message> = image(handle)
                    .width(Length::Fixed(thumb_sz.width))
                    .height(Length::Fixed(thumb_sz.height))
                    .content_fit(iced::ContentFit::Contain)
                    .boxed();
                if let Some(body) = body_el {
                    col = col.push(
                        row![thumb_el, body]
                            .spacing(10)
                            .align_y(Alignment::Start)
                            .boxed(),
                    );
                } else {
                    col = col.push(thumb_el);
                }
            } else if let Some(body) = body_el {
                col = col.push(body);
            }

            col.boxed()
        }
    };

    container(crate::rich_text::clip_layer(inner))
        .padding(Padding::from([10.0, 12.0]))
        .clip(true)
        .style(move |_theme| container::Style {
            background: Some(palette.bg_card.into()),
            border: Border {
                color: palette.accent,
                width: 1.5,
                radius: 8.0.into(),
            },
            shadow: Shadow {
                color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.38),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 12.0,
            },
            ..Default::default()
        })
        .boxed()
}

/// Resolves an already-cached thumbnail handle from `MediaCache` without blocking decode or I/O.
fn peek_preview_thumbnail(
    card: &QuoteHoverPreviewCard,
    media_cache: Option<&MediaCache>,
) -> Option<iced::widget::image::Handle> {
    let cache = media_cache?;
    if let Some(ref path) = card.thumbnail_path
        && let Some(handle) = cache.peek_cached_handle(&MediaKey::disk(path.clone()))
    {
        return Some(handle);
    }
    if let Some(ref url) = card.thumbnail_url
        && let Some(handle) = cache.peek_cached_handle(&MediaKey::ephemeral(url.clone()))
    {
        return Some(handle);
    }
    None
}

#[derive(Debug, Default)]
struct QuoteHoverOverlayState {
    last_tab_id: Option<TabId>,
    active: Option<(QuoteHoverHit, Point)>,
    last_reported_key: Option<String>,
    pointer_down: bool,
}

type HoverCardResolver<'a> = Box<dyn Fn(&str) -> Option<QuoteHoverPreviewCard> + 'a>;
type HoverChangeCallback<'a, Message> = Box<dyn Fn(Option<String>) -> Message + 'a>;

/// Root wrapper widget that tracks active quote/backlink hover hits from `channel` and renders a
/// strictly non-interactive floating [`QuoteHoverPreviewCard`] via `Widget::overlay`.
pub struct QuoteHoverPreviewOverlay<'a, Message: 'static> {
    child: Element<'a, Message>,
    channel: QuoteHoverChannel,
    tab_id: TabId,
    enabled: bool,
    palette: AppPalette,
    font_scale: f32,
    media_cache: Option<&'a MediaCache>,
    resolve_card: HoverCardResolver<'a>,
    on_hover_change: Option<HoverChangeCallback<'a, Message>>,
    preview_el: Option<Element<'static, Message>>,
}

impl<'a, Message: 'static> QuoteHoverPreviewOverlay<'a, Message> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        child: Element<'a, Message>,
        channel: QuoteHoverChannel,
        tab_id: TabId,
        enabled: bool,
        palette: AppPalette,
        font_scale: f32,
        media_cache: Option<&'a MediaCache>,
        resolve_card: impl Fn(&str) -> Option<QuoteHoverPreviewCard> + 'a,
    ) -> Self {
        Self {
            child,
            channel,
            tab_id,
            enabled,
            palette,
            font_scale,
            media_cache,
            resolve_card: Box::new(resolve_card),
            on_hover_change: None,
            preview_el: None,
        }
    }

    /// Optional callback invoked only when the hovered key transitions (`None -> Some(k)`,
    /// `Some(a) -> Some(b)`, or `Some(k) -> None`), e.g. for Chan's debounced cross-thread fetch.
    pub fn on_hover_change(mut self, f: impl Fn(Option<String>) -> Message + 'a) -> Self {
        self.on_hover_change = Some(Box::new(f));
        self
    }

    fn set_active(
        &self,
        state: &mut QuoteHoverOverlayState,
        next: Option<(QuoteHoverHit, Point)>,
        shell: &mut iced::advanced::Shell<'_, Message>,
    ) {
        let next_key = next.as_ref().map(|(h, _)| h.target_key.clone());
        let reported_changed = state.last_reported_key != next_key;
        let pos_changed = state.active != next;
        if pos_changed {
            state.active = next;
            shell.request_redraw();
        }
        if reported_changed {
            state.last_reported_key = next_key.clone();
            self.channel.set_active_key(next_key.clone());
            if let Some(ref cb) = self.on_hover_change {
                shell.publish(cb(next_key));
            }
        }
    }
}

impl<'a, Message: 'static> iced::advanced::widget::Meta for QuoteHoverPreviewOverlay<'a, Message> {}

impl<'a, Message: 'static> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for QuoteHoverPreviewOverlay<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<QuoteHoverOverlayState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(QuoteHoverOverlayState::default())
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        let state = tree.state.downcast_mut::<QuoteHoverOverlayState>();
        if state.last_tab_id != Some(self.tab_id) || !self.enabled {
            state.last_tab_id = Some(self.tab_id);
            state.active = None;
            state.last_reported_key = None;
            self.channel.set_active_key(None);
        }
        if tree.children.len() < 2 {
            tree.children
                .resize_with(2, iced::advanced::widget::Tree::empty);
        }
        tree.children[0].diff(&mut self.child);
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
        viewport: &Rectangle,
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
        viewport: &Rectangle,
    ) {
        let is_cursor_move = matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
        );
        if is_cursor_move {
            self.channel.begin_event();
        }

        self.child.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );

        let state = tree.state.downcast_mut::<QuoteHoverOverlayState>();
        if !self.enabled {
            self.set_active(state, None, shell);
            return;
        }

        match event {
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. }) => {
                if state.pointer_down {
                    self.set_active(state, None, shell);
                } else {
                    let hit = self
                        .channel
                        .take_hit()
                        .and_then(|h| cursor.position().map(|pos| (h, pos)));
                    self.set_active(state, hit, shell);
                }
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_)) => {
                state.pointer_down = true;
                self.set_active(state, None, shell);
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(_)) => {
                state.pointer_down = false;
            }
            iced::Event::Mouse(
                iced::mouse::Event::CursorLeft | iced::mouse::Event::WheelScrolled { .. },
            )
            | iced::Event::Touch(iced::touch::Event::FingerPressed { .. })
            | iced::Event::Window(iced::window::Event::Unfocused) => {
                if matches!(
                    event,
                    iced::Event::Mouse(iced::mouse::Event::CursorLeft)
                        | iced::Event::Window(iced::window::Event::Unfocused)
                ) {
                    state.pointer_down = false;
                }
                self.set_active(state, None, shell);
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.child.mouse_interaction(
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
        viewport: &Rectangle,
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
        viewport: &Rectangle,
        translation: Vector,
        window: Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let [child_tree, preview_tree, ..] = tree.children.as_mut_slice() else {
            return Vec::new();
        };
        let mut overlays = self.child.overlay(
            child_tree,
            layout,
            renderer,
            viewport,
            translation,
            window,
        );

        if !self.enabled {
            return overlays;
        }
        let state = tree.state.downcast_mut::<QuoteHoverOverlayState>();
        let Some((hit, anchor_local)) = state.active.clone() else {
            return overlays;
        };
        let Some(raw_card) = (self.resolve_card)(&hit.target_key) else {
            return overlays;
        };
        let card = raw_card.with_parent_origin_keys(&hit.origin_keys);
        let cached_thumb = peek_preview_thumbnail(&card, self.media_cache);
        let el = build_quote_hover_preview_card(&card, self.palette, self.font_scale, cached_thumb);
        self.preview_el = Some(el);

        if let Some(ref mut preview) = self.preview_el {
            preview_tree.diff(preview);
            let [max_w, max_h] =
                compute_quote_hover_preview_max_size([window.width, window.height]);
            preview.layout(
                preview_tree,
                renderer,
                &iced::advanced::layout::Limits::new(Size::ZERO, Size::new(max_w, max_h)),
            );
            let popup_sz = preview_tree.size;
            let anchor_win = anchor_local + translation;
            let [px, py] = compute_quote_hover_preview_pos(
                [anchor_win.x, anchor_win.y],
                [popup_sz.width, popup_sz.height],
                [window.width, window.height],
            );
            overlays.push(iced::advanced::overlay::Element::new(Box::new(
                NonInteractiveHoverOverlay {
                    layout: iced::advanced::Layout::new(popup_sz).move_to(Point::new(px, py)),
                    content: preview,
                    tree: preview_tree,
                    window,
                },
            )));
        }
        overlays
    }
}

struct NonInteractiveHoverOverlay<'a, Message> {
    layout: iced::advanced::Layout,
    content: &'a mut Element<'static, Message>,
    tree: &'a mut iced::advanced::widget::Tree,
    window: Size,
}

impl<'a, Message> iced::advanced::Overlay<Message, iced::Theme, iced::Renderer>
    for NonInteractiveHoverOverlay<'a, Message>
{
    fn index(&self) -> f32 {
        20.0
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        cursor: iced::advanced::mouse::Cursor,
    ) {
        use iced::advanced::Renderer as _;
        let viewport = Rectangle::with_size(self.window);
        renderer.with_layer(viewport, |renderer| {
            self.content
                .draw(self.tree, renderer, theme, style, self.layout, cursor, &viewport);
        });
    }

    fn mouse_interaction(
        &self,
        _cursor: iced::advanced::mouse::Cursor,
        _renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        // Strictly pointer pass-through.
        iced::advanced::mouse::Interaction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Tree;

    #[tokio::test]
    async fn quote_hover_overlay_shows_on_trigger_hover_is_passthrough_and_dismisses_cleanly() {
        let palette = crate::theme::resolve_palette(scry_core::ThemePreset::TokyoNight.id(), None);
        let channel = QuoteHoverChannel::new();
        let pill = quote_hover_trigger(
            container(text(">>12345").size(13.0))
                .padding([2, 6])
                .boxed(),
            "chan:local:12345".to_string(),
            channel.clone(),
        );
        let mut el: Element<'static, Option<String>> = QuoteHoverPreviewOverlay::new(
            pill,
            channel.clone(),
            1,
            true,
            palette,
            1.0,
            None,
            |key| {
                (key == "chan:local:12345").then(|| QuoteHoverPreviewCard {
                    author: "Anonymous".to_string(),
                    header_meta: vec!["No.12345".to_string()],
                    body_spans: vec![scry_core::RichTextSpan::plain("Preview body text")],
                    ..QuoteHoverPreviewCard::default()
                })
            },
        )
        .on_hover_change(|k| k)
        .boxed();

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("vello-cpu");
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(800.0, 600.0));
        let limits = Limits::new(Size::ZERO, viewport.size());
        let mut tree = Tree::new(&el);
        el.diff(&mut tree);
        el.layout(&mut tree, &renderer, &limits);
        let lay = iced::advanced::Layout::new(tree.size);
        let inside = Point::new(10.0, 8.0);

        // 1. Hovering the trigger activates the overlay and fires on_hover_change once.
        let mut bus = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: inside }),
                lay,
                iced::mouse::Cursor::Available(inside),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position: Point::new(12.0, 8.0),
                }),
                lay,
                iced::mouse::Cursor::Available(Point::new(12.0, 8.0)),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let transitions: Vec<Option<String>> = bus.drain().map(|(m, _)| m).collect();
        assert_eq!(transitions, vec![Some("chan:local:12345".to_string())]);

        let overlays = el.overlay(
            &mut tree,
            lay,
            &renderer,
            &viewport,
            Vector::ZERO,
            viewport.size(),
        );
        assert_eq!(overlays.len(), 1);
        assert_eq!(
            overlays[0]
                .as_overlay()
                .mouse_interaction(iced::mouse::Cursor::Available(inside), &renderer),
            iced::mouse::Interaction::None
        );
        assert!(
            channel.is_active_key("chan:local:12345"),
            "active hover key must be exposed on QuoteHoverChannel so visible target cards highlight"
        );
        drop(overlays);

        // 2. WheelScrolled immediately dismisses the overlay and notifies on_hover_change(None).
        let mut bus2 = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus2,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                    delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
                }),
                lay,
                iced::mouse::Cursor::Available(inside),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let dismiss_msgs: Vec<Option<String>> = bus2.drain().map(|(m, _)| m).collect();
        assert_eq!(dismiss_msgs, vec![None]);
        let overlays_after = el.overlay(
            &mut tree,
            lay,
            &renderer,
            &viewport,
            Vector::ZERO,
            viewport.size(),
        );
        assert!(overlays_after.is_empty());
        drop(overlays_after);
        assert!(
            !channel.is_active_key("chan:local:12345"),
            "dismissing hover must clear QuoteHoverChannel active key"
        );

        // 3. Switching tabs or disabling overlay in diff() clears channel.active_key immediately.
        channel.set_active_key(Some("chan:local:12345".to_string()));
        assert!(channel.is_active_key("chan:local:12345"));
        let mut switched: Element<'static, Option<String>> = QuoteHoverPreviewOverlay::new(
            container(text("tab2")).boxed(),
            channel.clone(),
            2,
            true,
            palette,
            1.0,
            None,
            |_| None,
        )
        .boxed();
        tree.diff(&mut switched);
        assert!(
            !channel.is_active_key("chan:local:12345"),
            "tab switch in QuoteHoverPreviewOverlay::diff must clear QuoteHoverChannel active key"
        );
    }
}
