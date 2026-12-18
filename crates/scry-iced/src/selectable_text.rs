//! Window-hydrated, read-only selectable card body text widget (`SelectableBody`), monotonic
//! `ContentGeneration` tracking, default clickable URL scanner/highlighter, and pluggable
//! `BodyLineHighlighter` strategy.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use scry_core::{
    StreamItemKey, VIRTUAL_STREAM_THRESHOLD, VirtualStreamPlan, clamp_stream_item_key,
};
use iced::advanced::text::highlighter;
use iced::widget::{mouse_area, text, text_editor};
use iced::{Color, Element, Length, Point, Rectangle, Size, Vector, Widget};

use crate::theme::{AppPalette, text_selection_color};

static NEXT_CONTENT_GENERATION: AtomicU64 = AtomicU64::new(1);

/// Monotonically increasing generation tag attached to each [`text_editor::Content`] slot (and
/// refreshed automatically on [`Clone`]) so Iced's line highlighter always resets `current_line`
/// to `0` when a buffer is replaced or a stashed tab state is cloned.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct ContentGeneration(u64);

impl ContentGeneration {
    pub fn next() -> Self {
        Self(NEXT_CONTENT_GENERATION.fetch_add(1, Ordering::Relaxed))
    }

    pub fn get(&self) -> u64 {
        self.0
    }
}

impl Default for ContentGeneration {
    fn default() -> Self {
        Self::next()
    }
}

impl Clone for ContentGeneration {
    fn clone(&self) -> Self {
        Self::next()
    }
}

/// Semantic or explicit color token applied to a byte range by a [`BodyLineHighlighter`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BodyHighlight {
    Accent,
    AccentGreen,
    AccentOrange,
    Danger,
    Pinktext,
    Code,
    Muted,
    CustomColor(Color),
}

/// Resolved clickable token emitted when single-clicking or secondary-clicking inside a
/// [`SelectableBody`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BodyClickedToken<T = String> {
    Url(String),
    Custom(T),
}

/// Scans `line` for `http://` and `https://` URLs without regular expressions, trimming trailing
/// sentence punctuation while preserving balanced parentheses inside URLs.
pub fn scan_url_spans(line: &str) -> Vec<(Range<usize>, String)> {
    scry_core::scan_url_ranges(line)
        .into_iter()
        .map(|(r, u)| (r, u.to_string()))
        .collect()
}

/// Resolves an `http://` or `https://` URL at character column `char_col` in `line`, if any.
pub fn url_at_char_col(line: &str, char_col: usize) -> Option<String> {
    let (byte_idx, ch) = line.char_indices().nth(char_col)?;
    if ch.is_whitespace() {
        return None;
    }
    for (range, url) in scan_url_spans(line) {
        if range.contains(&byte_idx) {
            return Some(url);
        }
    }
    None
}

/// Pluggable line-highlighting and token hit-testing strategy for [`SelectableBody`].
pub trait BodyLineHighlighter<T = String>: Send + Sync + 'static {
    /// Optional state hash mixed into highlighter settings when highlight rules depend on runtime
    /// configuration.
    fn config_hash(&self) -> u64 {
        0
    }

    /// Returns byte-indexed `(Range<usize>, BodyHighlight)` spans for `line`.
    fn highlight_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)>;

    /// Resolves an optional clickable token at character column `char_col` in `line`.
    fn token_at_col(&self, line: &str, char_col: usize) -> Option<BodyClickedToken<T>> {
        url_at_char_col(line, char_col).map(BodyClickedToken::Url)
    }
}

/// Built-in default [`BodyLineHighlighter`] coloring and activating `http://` and `https://` URLs.
#[derive(Debug, Default, Clone, Copy)]
pub struct UrlLineHighlighter;

impl<T: 'static> BodyLineHighlighter<T> for UrlLineHighlighter {
    fn highlight_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)> {
        scan_url_spans(line)
            .into_iter()
            .map(|(range, _)| (range, BodyHighlight::Accent))
            .collect()
    }
}

/// Returns the shared zero-allocation default [`UrlLineHighlighter`].
pub fn default_url_highlighter() -> Arc<dyn BodyLineHighlighter<String>> {
    static DEFAULT_HL: OnceLock<Arc<dyn BodyLineHighlighter<String>>> = OnceLock::new();
    Arc::clone(DEFAULT_HL.get_or_init(|| Arc::new(UrlLineHighlighter)))
}

/// Returns a typed [`UrlLineHighlighter`] implementing [`BodyLineHighlighter<T>`].
pub fn default_typed_url_highlighter<T: 'static>() -> Arc<dyn BodyLineHighlighter<T>> {
    Arc::new(UrlLineHighlighter)
}

/// Computes a deterministic `u64` settings fingerprint combining buffer address, line count, full
/// line text, monotonic [`ContentGeneration`], active [`AppPalette`] highlight colors, and custom
/// highlighter `config_hash` so Iced's `TextEditor` resets `current_line` to `0` whenever a slot
/// is replaced or re-themed.
pub fn compute_body_highlighter_fingerprint(
    content: &text_editor::Content,
    generation: Option<u64>,
    palette: &AppPalette,
    extra_config_hash: u64,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (content as *const text_editor::Content as usize).hash(&mut hasher);
    content.line_count().hash(&mut hasher);
    for line in content.lines() {
        line.text.hash(&mut hasher);
    }
    generation.hash(&mut hasher);
    palette.accent.into_rgba8().hash(&mut hasher);
    palette.accent_green.into_rgba8().hash(&mut hasher);
    palette.accent_orange.into_rgba8().hash(&mut hasher);
    palette.danger.into_rgba8().hash(&mut hasher);
    palette.text_secondary.into_rgba8().hash(&mut hasher);
    palette.text_muted.into_rgba8().hash(&mut hasher);
    palette.text_primary.into_rgba8().hash(&mut hasher);
    extra_config_hash.hash(&mut hasher);
    hasher.finish()
}

/// Settings passed to [`BodyTextParser`] inside `TextEditor::highlight_with`.
pub struct BodyHighlighterSettings<T = String> {
    pub fingerprint: u64,
    pub highlighter: Arc<dyn BodyLineHighlighter<T>>,
}

impl<T> Clone for BodyHighlighterSettings<T> {
    fn clone(&self) -> Self {
        Self {
            fingerprint: self.fingerprint,
            highlighter: Arc::clone(&self.highlighter),
        }
    }
}

impl<T> PartialEq for BodyHighlighterSettings<T> {
    fn eq(&self, other: &Self) -> bool {
        self.fingerprint == other.fingerprint
            && Arc::ptr_eq(&self.highlighter, &other.highlighter)
    }
}

/// Iced [`iced::advanced::text::parser::Parser`] adapter delegating line spans to a pluggable
/// [`BodyLineHighlighter`].
pub struct BodyTextParser<T = String> {
    current_line: usize,
    highlighter: Arc<dyn BodyLineHighlighter<T>>,
}

impl<T: 'static> iced::advanced::text::parser::Parser for BodyTextParser<T> {
    type Settings = BodyHighlighterSettings<T>;
    type Output = BodyHighlight;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, BodyHighlight)>;

    fn new(settings: &Self::Settings) -> Self {
        Self {
            current_line: 0,
            highlighter: Arc::clone(&settings.highlighter),
        }
    }

    fn update(&mut self, new_settings: &Self::Settings) {
        self.current_line = 0;
        self.highlighter = Arc::clone(&new_settings.highlighter);
    }

    fn change_line(&mut self, line: usize) {
        self.current_line = line;
    }

    fn parse_line(&mut self, line: &str) -> Self::Iterator<'_> {
        self.current_line += 1;
        let len = line.len();
        let valid_spans: Vec<(Range<usize>, BodyHighlight)> = self
            .highlighter
            .highlight_line(line)
            .into_iter()
            .filter(|(r, _)| {
                r.start < r.end
                    && r.end <= len
                    && line.is_char_boundary(r.start)
                    && line.is_char_boundary(r.end)
            })
            .collect();
        valid_spans.into_iter()
    }

    fn current_line(&self) -> usize {
        self.current_line
    }
}

fn blend_iced_colors(a: Color, b: Color, weight_a: f32) -> Color {
    let wa = weight_a.clamp(0.0, 1.0);
    let wb = 1.0 - wa;
    Color {
        r: (a.r * wa + b.r * wb).clamp(0.0, 1.0),
        g: (a.g * wa + b.g * wb).clamp(0.0, 1.0),
        b: (a.b * wa + b.b * wb).clamp(0.0, 1.0),
        a: (a.a * wa + b.a * wb).clamp(0.0, 1.0),
    }
}

/// Maps a [`BodyHighlight`] token onto an [`AppPalette`] [`highlighter::Style`].
pub fn format_body_highlight(highlight: BodyHighlight, palette: &AppPalette) -> highlighter::Style {
    let color = match highlight {
        BodyHighlight::Accent => palette.accent,
        BodyHighlight::AccentGreen => palette.accent_green,
        BodyHighlight::AccentOrange => palette.accent_orange,
        BodyHighlight::Danger => palette.danger,
        BodyHighlight::Pinktext => {
            let rose = blend_iced_colors(palette.danger, palette.accent, 0.58);
            blend_iced_colors(rose, palette.text_primary, 0.85)
        }
        BodyHighlight::Code => blend_iced_colors(palette.accent, palette.text_secondary, 0.65),
        BodyHighlight::Muted => palette.text_muted,
        BodyHighlight::CustomColor(c) => c,
    };
    highlighter::Style {
        color: Some(color),
        style: None,
    }
}

/// Key-binding filter for read-only selectable body editors: permits `Copy`, `SelectAll`,
/// keyboard `Select` motions, and `Unfocus`, while returning `None` for all editing and navigation
/// keys so single-key Vim stream shortcuts remain active.
pub fn read_only_body_key_binding<Message>(
    key_press: text_editor::KeyPress,
) -> Option<text_editor::Binding<Message>> {
    if !key_press.is_focused {
        return None;
    }
    match text_editor::Binding::<Message>::from_key_press(key_press) {
        Some(text_editor::Binding::Copy) => Some(text_editor::Binding::Copy),
        Some(text_editor::Binding::SelectAll) => Some(text_editor::Binding::SelectAll),
        Some(text_editor::Binding::Select(motion)) => Some(text_editor::Binding::Select(motion)),
        Some(text_editor::Binding::Unfocus) => Some(text_editor::Binding::Unfocus),
        _ => None,
    }
}

/// Low-level interaction event emitted by [`SelectableBody`].
#[derive(Debug, Clone, PartialEq)]
pub enum SelectableBodyEvent {
    EditorAction(text_editor::Action),
    PrimaryReleased,
    SecondaryPressed(Point),
}

/// Pointer movement deadzone (in logical pixels) tolerated during a primary mouse click on a
/// read-only body before drag-selection begins. Below this distance (or whenever zero full
/// characters are selected), releasing the primary button still registers as a token click.
pub const CLICK_DRAG_SLOP_PX: f32 = 7.5;

struct HoverTokenParagraphCache {
    fingerprint: Option<u64>,
    bounds: Size,
    paragraph: <iced::Renderer as iced::advanced::text::Renderer>::Paragraph,
    clickable_spans: Vec<bool>,
}

#[derive(Default)]
struct ReadOnlyEditorGuardState {
    pending_press: Option<Point>,
    dragged: bool,
    laid_out_fingerprint: Option<u64>,
    hover_hit_cache: Option<HoverTokenParagraphCache>,
    hovering_clickable_token: bool,
}

type HoverSpansBuilder<'a> = Box<dyn Fn() -> Vec<(String, bool)> + 'a>;

/// Read-only wrapper around [`text_editor::TextEditor`] that suppresses `Focusable`/`TextInput`
/// registration in `Widget::operate`, keeps `is_window_focused = false` so no blinking caret or
/// 500ms redraw timer runs, distinguishes single-click release from drag-selection, shows a
/// `Pointer` cursor over clickable tokens, and forwards optional secondary-button clicks with
/// local coordinates.
pub struct ReadOnlyEditorGuard<'a, Message> {
    children: [Element<'a, Message>; 1],
    fingerprint: Option<u64>,
    hover_spans_builder: Option<(f32, HoverSpansBuilder<'a>)>,
    on_primary_release: Option<Box<dyn Fn() -> Message + 'a>>,
    on_secondary_press: Option<Box<dyn Fn(Point) -> Message + 'a>>,
}

impl<'a, Message> ReadOnlyEditorGuard<'a, Message> {
    pub fn new(editor: Element<'a, Message>) -> Self {
        Self {
            children: [editor],
            fingerprint: None,
            hover_spans_builder: None,
            on_primary_release: None,
            on_secondary_press: None,
        }
    }

    pub fn with_fingerprint(mut self, fingerprint: u64) -> Self {
        self.fingerprint = Some(fingerprint);
        self
    }

    pub fn with_hover_spans(
        mut self,
        font_size: f32,
        builder: impl Fn() -> Vec<(String, bool)> + 'a,
    ) -> Self {
        self.hover_spans_builder = Some((font_size, Box::new(builder)));
        self
    }

    pub fn on_primary_release(mut self, callback: impl Fn() -> Message + 'a) -> Self {
        self.on_primary_release = Some(Box::new(callback));
        self
    }

    pub fn on_secondary_press(mut self, callback: impl Fn(Point) -> Message + 'a) -> Self {
        self.on_secondary_press = Some(Box::new(callback));
        self
    }

    pub fn into_element(self) -> Element<'a, Message>
    where
        Message: 'a,
    {
        self.boxed()
    }
}

impl<Message> iced::advanced::widget::Meta for ReadOnlyEditorGuard<'_, Message> {}

impl<Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for ReadOnlyEditorGuard<'_, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<ReadOnlyEditorGuardState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(ReadOnlyEditorGuardState::default())
    }

    fn size(&self) -> Size<Length> {
        iced::advanced::Widget::size(&self.children[0])
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(&mut self.children);
        if let Some(fp) = self.fingerprint {
            let state = tree.state.downcast_mut::<ReadOnlyEditorGuardState>();
            if state.laid_out_fingerprint != Some(fp) {
                tree.size = Size::ZERO;
                if let Some(child_tree) = tree.children.first_mut() {
                    child_tree.size = Size::ZERO;
                }
            }
        }
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        if let Some(child_tree) = tree.children.first_mut() {
            self.children[0].layout(child_tree, renderer, limits);
            tree.size = child_tree.size;
            let state = tree.state.downcast_mut::<ReadOnlyEditorGuardState>();
            state.laid_out_fingerprint = self.fingerprint;
        }
    }

    fn operate(
        &mut self,
        _tree: &mut iced::advanced::widget::Tree,
        _layout: iced::advanced::Layout,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
        _operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        // Intentionally empty: read-only card bodies must never register as Focusable or TextInput
        // targets so clicking or selecting card text never blocks single-key stream shortcuts.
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
        let state = tree.state.downcast_mut::<ReadOnlyEditorGuardState>();
        let Some((child_layout, child_tree)) = layout.iter_mut(&mut tree.children).next() else {
            return;
        };

        let mut suppress_cursor_move_for_click_slop = false;
        match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
                if let Some(pt) = cursor.position_in(layout.bounds()) {
                    state.pending_press = Some(pt);
                    state.dragged = false;
                } else {
                    state.pending_press = None;
                    state.dragged = false;
                }
            }
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. }) => {
                if let Some(origin) = state.pending_press {
                    if let Some(cur) = cursor.position_from(layout.bounds().position()) {
                        if (cur.x - origin.x).hypot(cur.y - origin.y) >= CLICK_DRAG_SLOP_PX {
                            state.dragged = true;
                        } else if !state.dragged {
                            suppress_cursor_move_for_click_slop = true;
                        }
                    } else if !state.dragged {
                        suppress_cursor_move_for_click_slop = true;
                    }
                }

                if let Some((font_size, ref build_spans)) = self.hover_spans_builder {
                    if let Some(local_pt) = cursor.position_in(layout.bounds()) {
                        let bounds_sz = layout.bounds().size();
                        let needs_rebuild = state.hover_hit_cache.as_ref().is_none_or(|c| {
                            c.fingerprint != self.fingerprint
                                || (c.bounds.width - bounds_sz.width).abs() > 0.5
                                || (c.bounds.height - bounds_sz.height).abs() > 0.5
                        });
                        if needs_rebuild {
                            use iced::advanced::Renderer as _;
                            use iced::advanced::text::{Paragraph as _, Renderer as _};
                            let built = build_spans();
                            let clickable_spans: Vec<bool> =
                                built.iter().map(|(_, is_tok)| *is_tok).collect();
                            let spans: Vec<iced::advanced::text::Span<'_, bool>> = built
                                .iter()
                                .map(|(txt, is_tok)| {
                                    let mut sp = iced::advanced::text::Span::new(txt.as_str());
                                    if *is_tok {
                                        sp = sp.link(true);
                                    }
                                    sp
                                })
                                .collect();
                            let paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph::with_spans(
                                iced::advanced::Text {
                                    content: spans.as_slice(),
                                    bounds: bounds_sz,
                                    size: iced::Pixels(font_size),
                                    line_height: renderer.line_height(),
                                    font: renderer.font(),
                                    align_x: iced::advanced::text::Alignment::Default,
                                    align_y: iced::alignment::Vertical::Top,
                                    shaping: iced::advanced::text::Shaping::Advanced,
                                    wrapping: iced::widget::text::Wrapping::default(),
                                    ellipsis: iced::advanced::text::Ellipsis::None,
                                    hint_factor: renderer.hint_factor(),
                                },
                            );
                            state.hover_hit_cache = Some(HoverTokenParagraphCache {
                                fingerprint: self.fingerprint,
                                bounds: bounds_sz,
                                paragraph,
                                clickable_spans,
                            });
                        }
                        let over_tok = state.hover_hit_cache.as_ref().is_some_and(|c| {
                            use iced::advanced::text::Paragraph as _;
                            c.paragraph
                                .hit_span(local_pt)
                                .and_then(|idx| c.clickable_spans.get(idx).copied())
                                .unwrap_or(false)
                        });
                        if state.hovering_clickable_token != over_tok {
                            state.hovering_clickable_token = over_tok;
                            shell.request_redraw();
                        }
                    } else if std::mem::replace(&mut state.hovering_clickable_token, false) {
                        shell.request_redraw();
                    }
                }
            }
            _ => {}
        }

        if !matches!(event, iced::Event::Window(iced::window::Event::Focused))
            && !suppress_cursor_move_for_click_slop
        {
            self.children[0].update(
                child_tree,
                event,
                child_layout,
                cursor,
                renderer,
                shell,
                viewport,
            );
        }

        if matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
                | iced::Event::Touch(iced::touch::Event::FingerPressed { .. })
        ) {
            self.children[0].update(
                child_tree,
                &iced::Event::Window(iced::window::Event::Unfocused),
                child_layout,
                cursor,
                renderer,
                shell,
                viewport,
            );
        }

        if matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left))
        ) {
            let had_press = state.pending_press.take().is_some();
            let _was_dragged = std::mem::replace(&mut state.dragged, false);
            if had_press
                && cursor.is_over(layout.bounds())
                && let Some(ref on_rel) = self.on_primary_release
            {
                shell.publish(on_rel());
                shell.capture_event();
                return;
            }
        }

        if shell.is_event_captured() {
            return;
        }

        if matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Right))
        ) && let Some(ref on_sec) = self.on_secondary_press
            && let Some(pt) = cursor.position_in(layout.bounds())
        {
            shell.publish(on_sec(pt));
            shell.capture_event();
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
        let state = tree.state.downcast_ref::<ReadOnlyEditorGuardState>();
        if state.hovering_clickable_token && !state.dragged && cursor.is_over(layout.bounds()) {
            return iced::advanced::mouse::Interaction::Pointer;
        }
        let Some((child_layout, child_tree)) = layout.iter(&tree.children).next() else {
            return iced::advanced::mouse::Interaction::default();
        };
        self.children[0].mouse_interaction(child_tree, child_layout, cursor, viewport, renderer)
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
        if let Some((child_layout, child_tree)) = layout.iter(&tree.children).next() {
            self.children[0].draw(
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
        viewport: &Rectangle,
        translation: Vector,
        window: Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        iced::advanced::overlay::from_children(
            &mut self.children,
            tree,
            layout,
            renderer,
            viewport,
            translation,
            window,
        )
    }
}

/// Typography and palette parameters for [`build_selectable_body`] and [`build_unhydrated_body_fallback`].
#[derive(Debug, Clone, Copy)]
pub struct SelectableBodyStyle<'a> {
    pub palette: &'a AppPalette,
    pub font_scale: f32,
    pub base_font_size: f32,
}

impl<'a> SelectableBodyStyle<'a> {
    pub fn new(palette: &'a AppPalette, font_scale: f32, base_font_size: f32) -> Self {
        Self {
            palette,
            font_scale,
            base_font_size,
        }
    }
}

/// Builds a borderless, read-only selectable body text widget backed by `content` with syntax
/// highlighting, drag-selection, clipboard copy, single-click token activation, and optional
/// secondary-click token activation.
pub fn build_selectable_body<'a, Message: Clone + 'a, T: 'static>(
    content: &'a text_editor::Content,
    generation: Option<u64>,
    highlighter: Arc<dyn BodyLineHighlighter<T>>,
    style: SelectableBodyStyle<'_>,
    on_event: impl Fn(SelectableBodyEvent) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let p = *style.palette;
    let scale = style.font_scale.clamp(0.5, 3.0);
    let s_body = (style.base_font_size * scale).round().max(8.0);
    let fingerprint = compute_body_highlighter_fingerprint(
        content,
        generation,
        style.palette,
        highlighter.config_hash() ^ u64::from(s_body.to_bits()),
    );
    let hover_hl = Arc::clone(&highlighter);
    let settings = BodyHighlighterSettings {
        fingerprint,
        highlighter,
    };

    let on_action_cb = on_event.clone();
    let on_rel_cb = on_event.clone();
    let editor = text_editor(content)
        .size(s_body)
        .padding(0)
        .key_binding(read_only_body_key_binding)
        .highlight_with::<BodyTextParser<T>>(
            settings,
            move |hl: BodyHighlight, _theme: &iced::Theme| format_body_highlight(hl, &p),
        )
        .style(move |_theme, _status| text_editor::Style {
            background: iced::Background::Color(Color::TRANSPARENT),
            border: iced::Border::default(),
            placeholder: p.text_muted,
            value: p.text_primary,
            selection: text_selection_color(&p),
        })
        .on_action(move |action| on_action_cb(SelectableBodyEvent::EditorAction(action)))
        .boxed();

    ReadOnlyEditorGuard::new(editor)
        .with_fingerprint(fingerprint)
        .with_hover_spans(s_body, move || {
            let mut out: Vec<(String, bool)> = Vec::new();
            let mut lines_iter = content.lines().peekable();
            while let Some(line) = lines_iter.next() {
                let text_str = line.text.as_ref();
                let mut cur_run = String::new();
                let mut cur_tok = false;
                for (char_col, ch) in text_str.chars().enumerate() {
                    let is_tok = hover_hl.token_at_col(text_str, char_col).is_some();
                    if cur_run.is_empty() {
                        cur_tok = is_tok;
                        cur_run.push(ch);
                    } else if is_tok == cur_tok {
                        cur_run.push(ch);
                    } else {
                        out.push((std::mem::take(&mut cur_run), cur_tok));
                        cur_tok = is_tok;
                        cur_run.push(ch);
                    }
                }
                if lines_iter.peek().is_some() {
                    if !cur_run.is_empty() && !cur_tok {
                        cur_run.push('\n');
                    } else {
                        if !cur_run.is_empty() {
                            out.push((std::mem::take(&mut cur_run), cur_tok));
                        }
                        cur_tok = false;
                        cur_run.push('\n');
                    }
                }
                if !cur_run.is_empty() {
                    out.push((cur_run, cur_tok));
                }
            }
            out
        })
        .on_primary_release(move || on_rel_cb(SelectableBodyEvent::PrimaryReleased))
        .on_secondary_press(move |pt| on_event(SelectableBodyEvent::SecondaryPressed(pt)))
        .into_element()
}

/// Renders an unhydrated fallback body element when a card lies outside the hydrated buffer pool.
pub fn build_unhydrated_body_fallback<'a, Message: Clone + 'a>(
    body_str: &str,
    style: SelectableBodyStyle<'_>,
    on_focus: Option<Message>,
) -> Element<'a, Message> {
    let scale = style.font_scale.clamp(0.5, 3.0);
    let s_body = (style.base_font_size * scale).round().max(8.0);
    let txt = text(body_str.to_string())
        .size(s_body)
        .color(style.palette.text_primary);
    if let Some(msg) = on_focus {
        mouse_area(txt).on_press(msg).boxed()
    } else {
        txt.boxed()
    }
}

/// Outcome of processing a [`SelectableBodyEvent`] or `text_editor::Action` inside [`HydratedBodyPool`].
#[derive(Debug, Clone, PartialEq)]
pub enum BodyInteractionOutcome<T = String> {
    None,
    Focused,
    ScrollDelta(f32),
    TokenClicked(BodyClickedToken<T>),
    TokenSecondaryClicked(BodyClickedToken<T>),
}

/// Hydrated read-only [`text_editor::Content`] buffer paired with its [`ContentGeneration`].
#[derive(Debug, Clone)]
pub struct HydratedBodyEntry {
    pub content: text_editor::Content,
    pub generation: ContentGeneration,
    pending_single_click: bool,
}

impl HydratedBodyEntry {
    pub fn new(text: &str) -> Self {
        Self {
            content: text_editor::Content::with_text(text),
            generation: ContentGeneration::next(),
            pending_single_click: false,
        }
    }
}

/// Window-hydrated pool of read-only [`text_editor::Content`] buffers keyed by [`StreamItemKey`].
#[derive(Debug, Clone)]
pub struct HydratedBodyPool<SubKey = ()> {
    entries: HashMap<StreamItemKey<SubKey>, HydratedBodyEntry>,
}

impl<SubKey> Default for HydratedBodyPool<SubKey> {
    fn default() -> Self {
        Self::new()
    }
}

impl<SubKey> HydratedBodyPool<SubKey> {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn retain(&mut self, mut predicate: impl FnMut(u64, Option<&SubKey>) -> bool) {
        self.entries
            .retain(|k, _| predicate(k.item_key, k.sub_key.as_ref()));
    }
}

impl<SubKey: Clone + Eq + Hash> HydratedBodyPool<SubKey> {
    pub fn contains(&self, item_key: u64, sub_key: Option<&SubKey>) -> bool {
        let key = StreamItemKey::new(item_key, sub_key.cloned());
        self.entries.contains_key(&key)
    }

    pub fn get(&self, item_key: u64, sub_key: Option<&SubKey>) -> Option<&HydratedBodyEntry> {
        let key = StreamItemKey::new(item_key, sub_key.cloned());
        self.entries.get(&key)
    }

    pub fn get_mut(
        &mut self,
        item_key: u64,
        sub_key: Option<&SubKey>,
    ) -> Option<&mut HydratedBodyEntry> {
        let key = StreamItemKey::new(item_key, sub_key.cloned());
        self.entries.get_mut(&key)
    }

    /// Ensures a hydrated [`HydratedBodyEntry`] exists for `(item_key, sub_key)` with `text`,
    /// preserving any existing up-to-date buffer so active selections and laid-out line coordinates
    /// remain intact, and minting a fresh [`ContentGeneration`] when text changes.
    pub fn ensure_entry(&mut self, item_key: u64, sub_key: Option<SubKey>, text: &str) {
        let key = StreamItemKey::new(item_key, sub_key);
        let up_to_date = self
            .entries
            .get(&key)
            .is_some_and(|existing| existing.content.text() == text);
        if !up_to_date {
            self.entries.insert(key, HydratedBodyEntry::new(text));
        }
    }

    /// Unconditionally replaces `(item_key, sub_key)` with a newly allocated [`text_editor::Content`]
    /// and a fresh monotonic [`ContentGeneration`].
    pub fn replace_entry(&mut self, item_key: u64, sub_key: Option<SubKey>, text: &str) {
        let key = StreamItemKey::new(item_key, sub_key);
        self.entries.insert(key, HydratedBodyEntry::new(text));
    }

    /// Synchronizes hydrated root buffers strictly to `plan.hydration_indices()` (plus any
    /// `extra_retained` keys such as expanded nested sub-items), pruning unmounted buffers when
    /// `total_len > VIRTUAL_STREAM_THRESHOLD`.
    pub fn sync_with_plan<'b>(
        &mut self,
        total_len: usize,
        plan: &VirtualStreamPlan,
        extra_retained: &[StreamItemKey<SubKey>],
        mut item_body: impl FnMut(usize) -> Option<(u64, Cow<'b, str>)>,
    ) {
        let mut active_keys: HashSet<StreamItemKey<SubKey>> =
            HashSet::with_capacity(plan.mounted_count() + extra_retained.len());
        for k in extra_retained {
            active_keys.insert(k.clone());
        }

        for idx in plan.hydration_indices() {
            if let Some((raw_key, body)) = item_body(idx) {
                let safe_key = clamp_stream_item_key(raw_key);
                if !body.is_empty() {
                    self.ensure_entry(safe_key, None, &body);
                    active_keys.insert(StreamItemKey::root(safe_key));
                }
            }
        }

        if total_len > VIRTUAL_STREAM_THRESHOLD {
            self.entries.retain(|k, _| active_keys.contains(k));
        }
    }

    /// Processes a [`SelectableBodyEvent`] from [`build_selectable_body`], blocking edit mutations,
    /// forwarding mouse-wheel `Action::Scroll` deltas, preserving drag-selections, and resolving
    /// single-click or secondary-click tokens through `highlighter`.
    pub fn apply_event<T: 'static>(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        fallback_text: Option<&str>,
        event: SelectableBodyEvent,
        highlighter: &dyn BodyLineHighlighter<T>,
    ) -> BodyInteractionOutcome<T> {
        let key = StreamItemKey::new(item_key, sub_key);
        if !self.entries.contains_key(&key)
            && let Some(txt) = fallback_text
        {
            self.entries.insert(key.clone(), HydratedBodyEntry::new(txt));
        }

        match event {
            SelectableBodyEvent::EditorAction(text_editor::Action::Edit(_)) => {
                BodyInteractionOutcome::None
            }
            SelectableBodyEvent::EditorAction(text_editor::Action::Scroll { lines }) => {
                BodyInteractionOutcome::ScrollDelta((lines as f32) * 24.0)
            }
            SelectableBodyEvent::EditorAction(text_editor::Action::Click(pos, kind)) => {
                let Some(entry) = self.entries.get_mut(&key) else {
                    return BodyInteractionOutcome::Focused;
                };
                entry.content.perform(text_editor::Action::Click(pos, kind));
                entry.pending_single_click = kind == iced::advanced::mouse::click::Kind::Single
                    && entry.content.selection().is_none();
                BodyInteractionOutcome::Focused
            }
            SelectableBodyEvent::EditorAction(text_editor::Action::Drag(pos)) => {
                if let Some(entry) = self.entries.get_mut(&key) {
                    entry.content.perform(text_editor::Action::Drag(pos));
                    if entry.content.selection().is_some() {
                        entry.pending_single_click = false;
                    }
                }
                BodyInteractionOutcome::None
            }
            SelectableBodyEvent::EditorAction(action) => {
                if let Some(entry) = self.entries.get_mut(&key) {
                    entry.pending_single_click = false;
                    crate::perform_text_editor_action(&mut entry.content, action);
                }
                BodyInteractionOutcome::None
            }
            SelectableBodyEvent::PrimaryReleased => {
                let Some(entry) = self.entries.get_mut(&key) else {
                    return BodyInteractionOutcome::None;
                };
                let was_single = std::mem::replace(&mut entry.pending_single_click, false);
                if was_single && entry.content.selection().is_none() {
                    let cursor = entry.content.cursor();
                    if let Some(line) = entry.content.line(cursor.position.line)
                        && let Some(token) =
                            highlighter.token_at_col(&line.text, cursor.position.index)
                    {
                        return BodyInteractionOutcome::TokenClicked(token);
                    }
                }
                BodyInteractionOutcome::None
            }
            SelectableBodyEvent::SecondaryPressed(point) => {
                let Some(entry) = self.entries.get_mut(&key) else {
                    return BodyInteractionOutcome::None;
                };
                entry.pending_single_click = false;
                entry.content.perform(text_editor::Action::Click(
                    point,
                    iced::advanced::mouse::click::Kind::Single,
                ));
                let cursor = entry.content.cursor();
                if let Some(line) = entry.content.line(cursor.position.line)
                    && let Some(token) =
                        highlighter.token_at_col(&line.text, cursor.position.index)
                {
                    return BodyInteractionOutcome::TokenSecondaryClicked(token);
                }
                BodyInteractionOutcome::None
            }
        }
    }

    /// Direct programmatic `text_editor::Action` handler that resolves single-click tokens
    /// immediately without waiting for a separate mouse-release event.
    pub fn apply_direct_action<T: 'static>(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        fallback_text: Option<&str>,
        action: text_editor::Action,
        highlighter: &dyn BodyLineHighlighter<T>,
    ) -> BodyInteractionOutcome<T> {
        match action {
            text_editor::Action::Click(pos, kind) => {
                let _ = self.apply_event(
                    item_key,
                    sub_key.clone(),
                    fallback_text,
                    SelectableBodyEvent::EditorAction(text_editor::Action::Click(pos, kind)),
                    highlighter,
                );
                if kind == iced::advanced::mouse::click::Kind::Single {
                    let out = self.apply_event(
                        item_key,
                        sub_key,
                        None,
                        SelectableBodyEvent::PrimaryReleased,
                        highlighter,
                    );
                    if !matches!(out, BodyInteractionOutcome::None) {
                        return out;
                    }
                }
                BodyInteractionOutcome::Focused
            }
            other => self.apply_event(
                item_key,
                sub_key,
                fallback_text,
                SelectableBodyEvent::EditorAction(other),
                highlighter,
            ),
        }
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

    #[tokio::test]
    async fn selectable_body_tolerates_click_jitter_and_zero_char_drag_while_preserving_multi_char_selection()
     {
        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            None,
        )
        .await
        .expect("headless renderer");
        let viewport = Rectangle::with_size(Size::new(480.0, 120.0));
        let limits = Limits::new(Size::ZERO, viewport.size());
        let body_text = "Check https://example.org/docs for details";

        let mut pool: HydratedBodyPool<()> = HydratedBodyPool::new();
        pool.ensure_entry(1, None, body_text);
        let hl: Arc<dyn BodyLineHighlighter<()>> = Arc::new(UrlLineHighlighter);

        fn build_el<'a>(
            pool: &'a HydratedBodyPool<()>,
            hl: &Arc<dyn BodyLineHighlighter<()>>,
        ) -> Element<'a, SelectableBodyEvent> {
            let entry = pool.get(1, None).expect("hydrated entry");
            build_selectable_body::<SelectableBodyEvent, ()>(
                &entry.content,
                None,
                Arc::clone(hl),
                SelectableBodyStyle::new(&DARK_PALETTE, 1.0, 14.0),
                std::convert::identity,
            )
        }

        let mut tree = {
            let el = build_el(&pool, &hl);
            Tree::new(&el)
        };
        {
            let mut el = build_el(&pool, &hl);
            el.diff(&mut tree);
            el.layout(&mut tree, &renderer, &limits);
        }

        // URL starts after "Check " (~52px from left on line 0)
        let prose_pt = Point::new(8.0, 9.0);
        let url_pt = Point::new(72.0, 9.0);
        let jitter_pt = Point::new(url_pt.x + 6.0, url_pt.y + 2.0);

        // Hovering over URL sets Interaction::Pointer; hovering over prose sets Interaction::Text!
        {
            let mut el = build_el(&pool, &hl);
            el.diff(&mut tree);
            el.layout(&mut tree, &renderer, &limits);
            let lay = Layout::new(tree.size);
            let mut bus = iced::advanced::shell::Bus::new();
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: url_pt }),
                lay,
                iced::mouse::Cursor::Available(url_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            assert_eq!(
                el.mouse_interaction(
                    &tree,
                    lay,
                    iced::mouse::Cursor::Available(url_pt),
                    &viewport,
                    &renderer,
                ),
                iced::mouse::Interaction::Pointer,
                "Hovering over clickable URL token in SelectableBody must show Pointer cursor"
            );

            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: prose_pt }),
                lay,
                iced::mouse::Cursor::Available(prose_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            assert_eq!(
                el.mouse_interaction(
                    &tree,
                    lay,
                    iced::mouse::Cursor::Available(prose_pt),
                    &viewport,
                    &renderer,
                ),
                iced::mouse::Interaction::Text,
                "Hovering over non-clickable prose in SelectableBody must show Text cursor"
            );
        }

        let mut events = Vec::new();
        {
            let mut el = build_el(&pool, &hl);
            el.diff(&mut tree);
            el.layout(&mut tree, &renderer, &limits);
            let lay = Layout::new(tree.size);
            let mut bus = iced::advanced::shell::Bus::new();
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                lay,
                iced::mouse::Cursor::Available(url_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position: jitter_pt,
                }),
                lay,
                iced::mouse::Cursor::Available(jitter_pt),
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
                iced::mouse::Cursor::Available(jitter_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            drop(sh);
            events.extend(bus.drain().map(|(m, _)| m));
        }

        let mut clicked_urls: Vec<BodyClickedToken<()>> = Vec::new();
        for ev in events {
            if let BodyInteractionOutcome::TokenClicked(u) =
                pool.apply_event::<()>(1, None, Some(body_text), ev, &UrlLineHighlighter)
            {
                clicked_urls.push(u);
            }
        }
        assert_eq!(
            clicked_urls,
            vec![BodyClickedToken::Url(
                "https://example.org/docs".to_string()
            )],
            "Jittered (~6.3px) click on URL in SelectableBody must still fire TokenClicked"
        );
        assert!(
            pool.get(1, None)
                .and_then(|e| e.content.selection())
                .is_none(),
            "Jittered click must not leave any character selected"
        );

        // Intentional drag (+55px) across URL must select text and NOT fire TokenClicked!
        let drag_pt = Point::new(url_pt.x + 55.0, url_pt.y);
        let mut drag_events = Vec::new();
        {
            let mut el = build_el(&pool, &hl);
            el.diff(&mut tree);
            el.layout(&mut tree, &renderer, &limits);
            let lay = Layout::new(tree.size);
            let mut bus = iced::advanced::shell::Bus::new();
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                lay,
                iced::mouse::Cursor::Available(url_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            el.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: drag_pt }),
                lay,
                iced::mouse::Cursor::Available(drag_pt),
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
                iced::mouse::Cursor::Available(drag_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            drop(sh);
            drag_events.extend(bus.drain().map(|(m, _)| m));
        }
        let mut drag_clicked: Vec<BodyClickedToken<()>> = Vec::new();
        for ev in drag_events {
            if let BodyInteractionOutcome::TokenClicked(u) =
                pool.apply_event::<()>(1, None, Some(body_text), ev, &UrlLineHighlighter)
            {
                drag_clicked.push(u);
            }
        }
        assert!(
            drag_clicked.is_empty(),
            "Intentional multi-character drag across URL must NOT fire TokenClicked"
        );
        assert!(
            pool.get(1, None)
                .and_then(|e| e.content.selection())
                .is_some_and(|s| !s.is_empty()),
            "Intentional drag across URL must leave selected text intact"
        );
    }
}
