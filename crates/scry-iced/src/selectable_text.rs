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
    QuoteLink,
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

    /// Returns byte-indexed `(Range<usize>, BodyHighlight)` spans that should render with a 1px
    /// underline in [`build_selectable_body`]. Defaults to all `Accent` and `QuoteLink` ranges
    /// from [`Self::highlight_line`].
    fn underline_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)> {
        self.highlight_line(line)
            .into_iter()
            .filter(|(_, hl)| matches!(hl, BodyHighlight::Accent | BodyHighlight::QuoteLink))
            .collect()
    }

    /// Optional byte-indexed `(Range<usize>, hover_preview_key)` spans in `line` for
    /// `QuoteHoverPreview` on hydrated `SelectableBody` editors. Defaults to empty.
    fn hover_preview_ranges(&self, _line: &str) -> Vec<(Range<usize>, String)> {
        Vec::new()
    }

    /// Returns byte-indexed clickable token ranges in `line` for hover pointer feedback.
    /// Defaults to scanning [`Self::token_at_col`] across the line; override for single-pass O(N)
    /// tokenization.
    fn clickable_ranges(&self, line: &str) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut cur_start: Option<usize> = None;
        for (char_col, (byte_idx, _)) in line.char_indices().enumerate() {
            if self.token_at_col(line, char_col).is_some() {
                if cur_start.is_none() {
                    cur_start = Some(byte_idx);
                }
            } else if let Some(start) = cur_start.take() {
                ranges.push(start..byte_idx);
            }
        }
        if let Some(start) = cur_start {
            ranges.push(start..line.len());
        }
        ranges
    }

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

    fn clickable_ranges(&self, line: &str) -> Vec<Range<usize>> {
        scan_url_spans(line).into_iter().map(|(range, _)| range).collect()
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
        BodyHighlight::QuoteLink => crate::rich_text::rich_quote_link_color(palette),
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

/// A single text span inside [`ReadOnlyEditorGuard`] used for both pointer-hover link
/// hit-testing and 1px underline rendering over clickable/underlined tokens.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyTokenSpan {
    pub text: String,
    pub clickable: bool,
    pub underline_color: Option<Color>,
    pub hover_preview_key: Option<String>,
}

struct TokenParagraphCache {
    fingerprint: Option<u64>,
    bounds: Size,
    font_size: f32,
    hint_factor: Option<f32>,
    paragraph: Option<<iced::Renderer as iced::advanced::text::Renderer>::Paragraph>,
    clickable_spans: Vec<bool>,
    underline_spans: Vec<(usize, Color)>,
    hover_keys: Vec<Option<String>>,
}

#[derive(Default)]
struct ReadOnlyEditorGuardState {
    pending_press: Option<Point>,
    dragged: bool,
    laid_out_fingerprint: Option<u64>,
    token_paragraph_cache: Option<TokenParagraphCache>,
    hovering_clickable_token: bool,
}

type TokenSpansBuilder<'a> = Box<dyn Fn() -> Vec<BodyTokenSpan> + 'a>;

/// Read-only wrapper around [`text_editor::TextEditor`] that suppresses `Focusable`/`TextInput`
/// registration in `Widget::operate`, keeps `is_window_focused = false` so no blinking caret or
/// 500ms redraw timer runs, distinguishes single-click release from drag-selection, shows a
/// `Pointer` cursor over clickable tokens, renders 1px underlines beneath underlined tokens, and
/// forwards optional secondary-button clicks with local coordinates.
pub struct ReadOnlyEditorGuard<'a, Message> {
    children: [Element<'a, Message>; 1],
    fingerprint: Option<u64>,
    token_spans_builder: Option<(f32, TokenSpansBuilder<'a>)>,
    hover_channel: Option<crate::quote_hover_preview::QuoteHoverChannel>,
    on_primary_release: Option<Box<dyn Fn() -> Message + 'a>>,
    on_secondary_press: Option<Box<dyn Fn(Point) -> Message + 'a>>,
}

impl<'a, Message> ReadOnlyEditorGuard<'a, Message> {
    pub fn new(editor: Element<'a, Message>) -> Self {
        Self {
            children: [editor],
            fingerprint: None,
            token_spans_builder: None,
            hover_channel: None,
            on_primary_release: None,
            on_secondary_press: None,
        }
    }

    pub fn with_hover_channel(
        mut self,
        channel: Option<crate::quote_hover_preview::QuoteHoverChannel>,
    ) -> Self {
        self.hover_channel = channel;
        self
    }

    pub fn with_fingerprint(mut self, fingerprint: u64) -> Self {
        self.fingerprint = Some(fingerprint);
        self
    }

    pub fn with_token_spans(
        mut self,
        font_size: f32,
        builder: impl Fn() -> Vec<BodyTokenSpan> + 'a,
    ) -> Self {
        self.token_spans_builder = Some((font_size, Box::new(builder)));
        self
    }

    fn ensure_token_paragraph_cache(
        &self,
        state: &mut ReadOnlyEditorGuardState,
        bounds_sz: Size,
        renderer: &iced::Renderer,
    ) {
        let Some((font_size, ref build_spans)) = self.token_spans_builder else {
            return;
        };
        use iced::advanced::Renderer as _;
        let hint_factor = renderer.hint_factor();
        let needs_rebuild = state.token_paragraph_cache.as_ref().is_none_or(|c| {
            c.fingerprint != self.fingerprint
                || (c.bounds.width - bounds_sz.width).abs() > 0.5
                || (c.bounds.height - bounds_sz.height).abs() > 0.5
                || (c.font_size - font_size).abs() > 0.01
                || c.hint_factor.map(f32::to_bits) != hint_factor.map(f32::to_bits)
        });
        if !needs_rebuild {
            return;
        }
        let built = build_spans();
        let has_interactive_or_underline = built
            .iter()
            .any(|sp| sp.clickable || sp.underline_color.is_some() || sp.hover_preview_key.is_some());
        if !has_interactive_or_underline {
            state.token_paragraph_cache = Some(TokenParagraphCache {
                fingerprint: self.fingerprint,
                bounds: bounds_sz,
                font_size,
                hint_factor,
                paragraph: None,
                clickable_spans: Vec::new(),
                underline_spans: Vec::new(),
                hover_keys: Vec::new(),
            });
            return;
        }
        use iced::advanced::text::{Paragraph as _, Renderer as _};
        let clickable_spans: Vec<bool> = built.iter().map(|sp| sp.clickable).collect();
        let hover_keys: Vec<Option<String>> =
            built.iter().map(|sp| sp.hover_preview_key.clone()).collect();
        let underline_spans: Vec<(usize, Color)> = built
            .iter()
            .enumerate()
            .filter_map(|(idx, sp)| sp.underline_color.map(|c| (idx, c)))
            .collect();
        let spans: Vec<iced::advanced::text::Span<'_, bool>> = built
            .iter()
            .map(|sp| {
                let mut out_sp = iced::advanced::text::Span::new(sp.text.as_str());
                if sp.clickable || sp.hover_preview_key.is_some() {
                    out_sp = out_sp.link(true);
                }
                out_sp
            })
            .collect();
        let paragraph =
            <iced::Renderer as iced::advanced::text::Renderer>::Paragraph::with_spans(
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
                    hint_factor,
                },
            );
        state.token_paragraph_cache = Some(TokenParagraphCache {
            fingerprint: self.fingerprint,
            bounds: bounds_sz,
            font_size,
            hint_factor,
            paragraph: Some(paragraph),
            clickable_spans,
            underline_spans,
            hover_keys,
        });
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
            self.ensure_token_paragraph_cache(state, tree.size, renderer);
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

                if self.token_spans_builder.is_some() {
                    if let Some(local_pt) = cursor.position_in(layout.bounds()) {
                        self.ensure_token_paragraph_cache(state, layout.bounds().size(), renderer);
                        let (over_tok, hover_key) = state
                            .token_paragraph_cache
                            .as_ref()
                            .map(|c| {
                                use iced::advanced::text::Paragraph as _;
                                let hit = c.paragraph.as_ref().and_then(|p| p.hit_span(local_pt));
                                let clickable = hit
                                    .and_then(|idx| c.clickable_spans.get(idx).copied())
                                    .unwrap_or(false);
                                let hkey = hit
                                    .and_then(|idx| c.hover_keys.get(idx))
                                    .and_then(|k| k.as_ref())
                                    .cloned();
                                (clickable, hkey)
                            })
                            .unwrap_or((false, None));
                        if let Some(ref ch) = self.hover_channel
                            && let Some(key) = hover_key
                            && let Some(pos) = cursor.position()
                            && viewport.contains(pos)
                        {
                            ch.report_hit(key);
                        }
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

        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<ReadOnlyEditorGuardState>();
        let Some(cache) = state.token_paragraph_cache.as_ref() else {
            return;
        };
        let Some(paragraph) = cache.paragraph.as_ref() else {
            return;
        };
        if cache.underline_spans.is_empty() {
            return;
        }

        use iced::advanced::Renderer as _;
        use iced::advanced::text::Paragraph as _;
        let scale = renderer.scale().map(|s| s.total()).unwrap_or(1.0);
        for &(span_idx, color) in &cache.underline_spans {
            for region in paragraph.span_bounds(span_idx) {
                if let Some(clipped) = crate::rich_text::snap_underline_quad(
                    bounds,
                    region,
                    region.height,
                    scale,
                    true,
                    &clip,
                ) {
                    renderer.fill_quad(
                        iced::advanced::renderer::Quad {
                            bounds: clipped,
                            snap: true,
                            ..Default::default()
                        },
                        color,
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
    build_selectable_body_with_hover(content, generation, highlighter, style, None, on_event)
}

/// Same as [`build_selectable_body`], plus optional `QuoteHoverChannel` reporting for tokens
/// returned by [`BodyLineHighlighter::hover_preview_ranges`].
pub fn build_selectable_body_with_hover<'a, Message: Clone + 'a, T: 'static>(
    content: &'a text_editor::Content,
    generation: Option<u64>,
    highlighter: Arc<dyn BodyLineHighlighter<T>>,
    style: SelectableBodyStyle<'_>,
    hover_channel: Option<crate::quote_hover_preview::QuoteHoverChannel>,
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
        .with_hover_channel(hover_channel)
        .with_token_spans(s_body, move || {
            let is_valid_span_range = |s: &str, r: &Range<usize>| -> bool {
                r.start < r.end
                    && r.end <= s.len()
                    && s.is_char_boundary(r.start)
                    && s.is_char_boundary(r.end)
            };
            let push_token_span = |out: &mut Vec<BodyTokenSpan>,
                                   seg: &str,
                                   clickable: bool,
                                   underline_color: Option<Color>,
                                   hover_preview_key: Option<String>| {
                if seg.is_empty() {
                    return;
                }
                if let Some(last) = out.last_mut()
                    && last.clickable == clickable
                    && last.underline_color == underline_color
                    && last.hover_preview_key == hover_preview_key
                {
                    last.text.push_str(seg);
                } else {
                    out.push(BodyTokenSpan {
                        text: seg.to_string(),
                        clickable,
                        underline_color,
                        hover_preview_key,
                    });
                }
            };

            let mut out: Vec<BodyTokenSpan> = Vec::new();
            let mut any_special = false;
            let mut lines_iter = content.lines().peekable();
            let mut boundaries: Vec<usize> = Vec::new();
            while let Some(line) = lines_iter.next() {
                let text_str = line.text.as_ref();
                let underlines: Vec<(Range<usize>, Color)> = hover_hl
                    .underline_line(text_str)
                    .into_iter()
                    .filter_map(|(r, hl)| {
                        if is_valid_span_range(text_str, &r) {
                            format_body_highlight(hl, &p).color.map(|c| (r, c))
                        } else {
                            None
                        }
                    })
                    .collect();
                let clickables: Vec<Range<usize>> = hover_hl
                    .clickable_ranges(text_str)
                    .into_iter()
                    .filter(|r| is_valid_span_range(text_str, r))
                    .collect();
                let hover_ranges: Vec<(Range<usize>, String)> = hover_hl
                    .hover_preview_ranges(text_str)
                    .into_iter()
                    .filter(|(r, _)| is_valid_span_range(text_str, r))
                    .collect();

                if underlines.is_empty() && clickables.is_empty() && hover_ranges.is_empty() {
                    push_token_span(&mut out, text_str, false, None, None);
                } else {
                    any_special = true;
                    boundaries.clear();
                    boundaries.push(0);
                    boundaries.push(text_str.len());
                    for (r, _) in &underlines {
                        boundaries.push(r.start);
                        boundaries.push(r.end);
                    }
                    for r in &clickables {
                        boundaries.push(r.start);
                        boundaries.push(r.end);
                    }
                    for (r, _) in &hover_ranges {
                        boundaries.push(r.start);
                        boundaries.push(r.end);
                    }
                    boundaries.sort_unstable();
                    boundaries.dedup();
                    for win in boundaries.windows(2) {
                        let (start, end) = (win[0], win[1]);
                        if start >= end {
                            continue;
                        }
                        let Some(seg) = text_str.get(start..end) else {
                            continue;
                        };
                        let underline_color = underlines
                            .iter()
                            .find(|(r, _)| r.start <= start && end <= r.end)
                            .map(|(_, c)| *c);
                        let clickable = clickables
                            .iter()
                            .any(|r| r.start <= start && end <= r.end);
                        let hover_key = hover_ranges
                            .iter()
                            .find(|(r, _)| r.start <= start && end <= r.end)
                            .map(|(_, k)| k.clone());
                        push_token_span(&mut out, seg, clickable, underline_color, hover_key);
                    }
                }

                if lines_iter.peek().is_some() {
                    push_token_span(&mut out, "\n", false, None, None);
                }
            }
            if !any_special {
                out.clear();
            }
            out
        })
        .on_primary_release(move || on_rel_cb(SelectableBodyEvent::PrimaryReleased))
        .on_secondary_press(move |pt| on_event(SelectableBodyEvent::SecondaryPressed(pt)))
        .into_element()
}

/// Renders an unhydrated fallback body element when a card lies outside the hydrated buffer pool,
/// using [`UrlLineHighlighter`] for link coloring and underlines.
pub fn build_unhydrated_body_fallback<'a, Message: Clone + 'a>(
    body_str: &str,
    style: SelectableBodyStyle<'_>,
    on_focus: Option<Message>,
) -> Element<'a, Message> {
    build_unhydrated_body_fallback_highlighted::<Message, String>(
        body_str,
        &UrlLineHighlighter,
        style,
        on_focus,
    )
}

/// Renders an unhydrated fallback body element using `highlighter` so syntax colors and 1px
/// underlines match [`build_selectable_body`] even before a card's editor buffer is hydrated.
pub fn build_unhydrated_body_fallback_highlighted<'a, Message: Clone + 'a, T: 'static>(
    body_str: &str,
    highlighter: &dyn BodyLineHighlighter<T>,
    style: SelectableBodyStyle<'_>,
    on_focus: Option<Message>,
) -> Element<'a, Message> {
    let scale = style.font_scale.clamp(0.5, 3.0);
    let s_body = (style.base_font_size * scale).round().max(8.0);
    let p = style.palette;

    let mut spans: Vec<iced::widget::text::Span<'a, std::convert::Infallible>> = Vec::new();
    let mut any_styled = false;
    let mut lines_iter = body_str.split('\n').peekable();
    let mut boundaries: Vec<usize> = Vec::new();
    while let Some(line) = lines_iter.next() {
        let len = line.len();
        let valid = |r: &Range<usize>| {
            r.start < r.end && r.end <= len && line.is_char_boundary(r.start) && line.is_char_boundary(r.end)
        };
        let highlights: Vec<(Range<usize>, BodyHighlight)> = highlighter
            .highlight_line(line)
            .into_iter()
            .filter(|(r, _)| valid(r))
            .collect();
        let underlines: Vec<(Range<usize>, BodyHighlight)> = highlighter
            .underline_line(line)
            .into_iter()
            .filter(|(r, _)| valid(r))
            .collect();

        if highlights.is_empty() && underlines.is_empty() {
            if !line.is_empty() {
                spans.push(iced::widget::span(line.to_string()).color(p.text_primary));
            }
        } else {
            any_styled = true;
            boundaries.clear();
            boundaries.push(0);
            boundaries.push(len);
            for (r, _) in &highlights {
                boundaries.push(r.start);
                boundaries.push(r.end);
            }
            for (r, _) in &underlines {
                boundaries.push(r.start);
                boundaries.push(r.end);
            }
            boundaries.sort_unstable();
            boundaries.dedup();
            for win in boundaries.windows(2) {
                let (start, end) = (win[0], win[1]);
                if start >= end {
                    continue;
                }
                let Some(seg) = line.get(start..end) else {
                    continue;
                };
                let hl = highlights
                    .iter()
                    .find(|(r, _)| r.start <= start && end <= r.end)
                    .map(|(_, h)| *h);
                let ul = underlines
                    .iter()
                    .find(|(r, _)| r.start <= start && end <= r.end)
                    .map(|(_, h)| *h);
                let color = hl
                    .or(ul)
                    .and_then(|h| format_body_highlight(h, p).color)
                    .unwrap_or(p.text_primary);
                let mut sp = iced::widget::span(seg.to_string()).color(color);
                if ul.is_some() {
                    sp = sp.underline(true);
                }
                spans.push(sp);
            }
        }

        if lines_iter.peek().is_some() {
            spans.push(iced::widget::span("\n").color(p.text_primary));
        }
    }

    let body_el: Element<'a, Message> = if any_styled {
        crate::rich_text::wrap_snapped_rich_text(
            spans,
            s_body,
            p.text_primary,
            iced::widget::text::Wrapping::Word,
            |w| w.on_link_click(iced::never).boxed(),
        )
    } else {
        text(body_str.to_string())
            .size(s_body)
            .color(p.text_primary)
            .boxed()
    };
    if let Some(msg) = on_focus {
        mouse_area(body_el).on_press(msg).boxed()
    } else {
        body_el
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

    /// Removes any hydrated chunk entries for `(item_key, sub_key)` with `attachment_idx >= from_chunk`.
    pub fn truncate_chunks_from(
        &mut self,
        item_key: u64,
        sub_key: Option<&SubKey>,
        from_chunk: usize,
    ) where
        SubKey: PartialEq,
    {
        self.entries.retain(|k, _| {
            !(k.item_key == item_key
                && k.sub_key.as_ref() == sub_key
                && k.attachment_idx >= from_chunk)
        });
    }
}

impl<SubKey: Clone + Eq + Hash> HydratedBodyPool<SubKey> {
    pub fn contains(&self, item_key: u64, sub_key: Option<&SubKey>) -> bool {
        let key = StreamItemKey::new(item_key, sub_key.cloned());
        self.entries.contains_key(&key)
    }

    pub fn get(&self, item_key: u64, sub_key: Option<&SubKey>) -> Option<&HydratedBodyEntry> {
        self.get_chunk(item_key, sub_key, 0)
    }

    pub fn get_chunk(
        &self,
        item_key: u64,
        sub_key: Option<&SubKey>,
        chunk_idx: usize,
    ) -> Option<&HydratedBodyEntry> {
        let key = StreamItemKey::with_attachment(item_key, sub_key.cloned(), chunk_idx);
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
        self.ensure_chunk(item_key, sub_key, 0, text);
    }

    /// Ensures a hydrated [`HydratedBodyEntry`] exists for `(item_key, sub_key, chunk_idx)`.
    pub fn ensure_chunk(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        chunk_idx: usize,
        text: &str,
    ) {
        let key = StreamItemKey::with_attachment(item_key, sub_key, chunk_idx);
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
            self.entries.retain(|k, _| {
                active_keys.contains(k)
                    || active_keys.contains(&StreamItemKey::new(k.item_key, k.sub_key.clone()))
            });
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
        self.apply_chunk_event(item_key, sub_key, 0, fallback_text, event, highlighter)
    }

    /// Processes a [`SelectableBodyEvent`] for an interleaved body text chunk at `chunk_idx`.
    pub fn apply_chunk_event<T: 'static>(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        chunk_idx: usize,
        fallback_text: Option<&str>,
        event: SelectableBodyEvent,
        highlighter: &dyn BodyLineHighlighter<T>,
    ) -> BodyInteractionOutcome<T> {
        let key = StreamItemKey::with_attachment(item_key, sub_key, chunk_idx);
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

    #[test]
    fn selectable_body_renders_distinct_quote_and_url_colors_with_underlines() {
        struct QuoteAndUrlHl {
            enable_underlines: bool,
        }

        impl BodyLineHighlighter<()> for QuoteAndUrlHl {
            fn config_hash(&self) -> u64 {
                u64::from(self.enable_underlines)
            }

            fn highlight_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)> {
                let mut out = Vec::new();
                if let Some(pos) = line.find(">>12345") {
                    out.push((pos..(pos + 7), BodyHighlight::QuoteLink));
                }
                if let Some(pos) = line.find(">>99999 (You)") {
                    out.push((pos..(pos + 13), BodyHighlight::AccentOrange));
                }
                for (r, _) in scan_url_spans(line) {
                    out.push((r, BodyHighlight::Accent));
                }
                out.sort_by_key(|(r, _)| r.start);
                out
            }

            fn underline_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)> {
                if self.enable_underlines {
                    self.highlight_line(line)
                } else {
                    Vec::new()
                }
            }
        }

        let body_text = "See >>12345 and >>99999 (You) at https://example.org/docs";
        let content_underlined = text_editor::Content::with_text(body_text);
        let content_plain = text_editor::Content::with_text(body_text);

        let quote_col = crate::rich_text::rich_quote_link_color(&DARK_PALETTE);
        assert_ne!(quote_col, DARK_PALETTE.accent);
        assert_ne!(quote_col, DARK_PALETTE.accent_orange);

        let el_underlined = build_selectable_body::<(), ()>(
            &content_underlined,
            Some(1),
            Arc::new(QuoteAndUrlHl {
                enable_underlines: true,
            }),
            SelectableBodyStyle::new(&DARK_PALETTE, 1.0, 14.0),
            |_| (),
        );
        let el_no_underline = build_selectable_body::<(), ()>(
            &content_plain,
            Some(2),
            Arc::new(QuoteAndUrlHl {
                enable_underlines: false,
            }),
            SelectableBodyStyle::new(&DARK_PALETTE, 1.0, 14.0),
            |_| (),
        );

        let (wu, hu, rgba_u, _) =
            crate::screenshot::render_element_to_png(el_underlined, 560.0, &DARK_PALETTE)
                .expect("render underlined selectable body");
        let (wn, hn, rgba_n, _) =
            crate::screenshot::render_element_to_png(el_no_underline, 560.0, &DARK_PALETTE)
                .expect("render non-underlined selectable body");
        assert_eq!((wu, hu), (wn, hn));

        let near = |px: &[u8; 4], target: Color| -> bool {
            let [tr, tg, tb, _] = target.into_rgba8();
            px[0].abs_diff(tr) <= 24 && px[1].abs_diff(tg) <= 24 && px[2].abs_diff(tb) <= 24
        };

        let mut total_diff = 0usize;
        let mut sample_diffs: Vec<[u8; 4]> = Vec::new();
        let mut quote_underline_px = 0usize;
        let mut you_underline_px = 0usize;
        let mut url_underline_px = 0usize;
        for (pu, pn) in rgba_u
            .as_chunks::<4>()
            .0
            .iter()
            .zip(rgba_n.as_chunks::<4>().0.iter())
        {
            if pu != pn {
                total_diff += 1;
                if sample_diffs.len() < 8 {
                    sample_diffs.push(*pu);
                }
                if near(pu, quote_col) {
                    quote_underline_px += 1;
                } else if near(pu, DARK_PALETTE.accent_orange) {
                    you_underline_px += 1;
                } else if near(pu, DARK_PALETTE.accent) {
                    url_underline_px += 1;
                }
            }
        }
        assert!(
            quote_underline_px >= 20,
            "Expected visible QuoteLink underline pixels in iced selectable body, got {quote_underline_px} (wu={wu}, hu={hu}, total_diff={total_diff}, you={you_underline_px}, url={url_underline_px}, quote_col={:?}, samples={sample_diffs:?})",
            quote_col.into_rgba8()
        );
        assert!(
            you_underline_px >= 20,
            "Expected visible (You) AccentOrange underline pixels in iced selectable body, got {you_underline_px}"
        );
        assert!(
            url_underline_px >= 40,
            "Expected visible Accent URL underline pixels in iced selectable body, got {url_underline_px}"
        );
    }

    #[test]
    fn selectable_body_underline_thickness_is_consistent_across_lines() {
        use iced::widget::{Space, column};

        struct AllQuoteHl {
            enable_underlines: bool,
        }

        impl BodyLineHighlighter<()> for AllQuoteHl {
            fn config_hash(&self) -> u64 {
                u64::from(self.enable_underlines)
            }

            fn highlight_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)> {
                if line.is_empty() {
                    Vec::new()
                } else {
                    vec![(0..line.len(), BodyHighlight::QuoteLink)]
                }
            }

            fn underline_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)> {
                if self.enable_underlines {
                    self.highlight_line(line)
                } else {
                    Vec::new()
                }
            }
        }

        let body_text = (0..6)
            .map(|i| format!(">>100000{i} underlined link sample"))
            .collect::<Vec<_>>()
            .join("\n");

        let mut failures = Vec::new();
        for (top_pad, font_size) in [(0.0_f32, 14.0_f32), (10.5, 14.0), (10.3, 13.5)] {
            let content_u = text_editor::Content::with_text(&body_text);
            let content_n = text_editor::Content::with_text(&body_text);
            let el_u = column![
                Space::new().height(top_pad),
                build_selectable_body::<(), ()>(
                    &content_u,
                    Some(101),
                    Arc::new(AllQuoteHl {
                        enable_underlines: true
                    }),
                    SelectableBodyStyle::new(&DARK_PALETTE, 1.0, font_size),
                    |_| (),
                ),
            ]
            .boxed();
            let el_n = column![
                Space::new().height(top_pad),
                build_selectable_body::<(), ()>(
                    &content_n,
                    Some(102),
                    Arc::new(AllQuoteHl {
                        enable_underlines: false
                    }),
                    SelectableBodyStyle::new(&DARK_PALETTE, 1.0, font_size),
                    |_| (),
                ),
            ]
            .boxed();

            let (wu, hu, rgba_u, _) =
                crate::screenshot::render_element_to_png(el_u, 420.0, &DARK_PALETTE)
                    .expect("render underlined selectable body");
            let (wn, hn, rgba_n, _) =
                crate::screenshot::render_element_to_png(el_n, 420.0, &DARK_PALETTE)
                    .expect("render non-underlined selectable body");
            assert_eq!((wu, hu), (wn, hn));

            let bands = crate::rich_text::tests::measure_underline_bands(wu, hu, &rgba_u, &rgba_n);
            assert_eq!(bands.len(), 6, "top_pad={top_pad}, font_size={font_size}: bands={bands:?}");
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
                    "top_pad={top_pad}, font_size={font_size}: rows {min_rows}..={max_rows}, peak {min_peak}..={max_peak}, bands={bands:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "Inconsistent selectable_body underline rendering:\n{}",
            failures.join("\n")
        );
    }
}
