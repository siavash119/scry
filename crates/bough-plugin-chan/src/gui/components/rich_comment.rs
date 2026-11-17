use iced::Widget;
use iced::advanced::text::highlighter;
use iced::widget::{
    button, column, container, mouse_area, rich_text, row, span, text, text_editor, Space,
};
use iced::{Element, Length};
use bough_iced::theme::{AppPalette, ACCENT, ACCENT_GREEN, text_selection_color};
use crate::gui::components::{PostStreamMessage, ViewContext};
pub use crate::model::api::post::{
    parse_quote_target, tokenize_comment_line, tokenize_comment_spans, CommentSpan, CommentToken,
    QuoteTarget,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChanHighlight {
    Greentext,
    Quote,
    Url,
}

pub struct ChanHighlighter {
    current_line: usize,
}

impl ChanHighlighter {
    pub fn new<S>(_settings: &S) -> Self {
        Self { current_line: 0 }
    }

    /// Computes a content-bound settings fingerprint for [`ChanHighlighter`] so Iced's
    /// `TextEditor` resets `current_line` to `0` whenever a widget tree slot is bound
    /// to a different or updated `text_editor::Content` buffer.
    pub fn settings_for_content(content: &text_editor::Content) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (content as *const text_editor::Content as usize).hash(&mut hasher);
        content.line_count().hash(&mut hasher);
        for line in content.lines() {
            line.text.hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Computes a settings fingerprint incorporating `settings_for_content`, an optional
    /// per-buffer monotonic `generation` ID (distinguishing fresh `Content` allocations placed
    /// at reused `HashMap` bucket addresses), and active `AppPalette` highlight tokens.
    pub fn settings_for_comment(
        content: &text_editor::Content,
        generation: Option<u64>,
        palette: &AppPalette,
    ) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        Self::settings_for_content(content).hash(&mut hasher);
        generation.hash(&mut hasher);
        palette.accent.into_rgba8().hash(&mut hasher);
        palette.accent_green.into_rgba8().hash(&mut hasher);
        hasher.finish()
    }

    pub fn highlight_line<'a>(&'a mut self, line: &'a str) -> std::vec::IntoIter<(std::ops::Range<usize>, ChanHighlight)> {
        <Self as iced::advanced::text::parser::Parser>::parse_line(self, line)
    }
}

/// Measures the exact wrapped layout bounds (`Size { width, height }`) of `text_str` using
/// `iced`'s own `cosmic_text` paragraph shaper with the identical `LineHeight::default()`,
/// `Font::DEFAULT`, and `Wrapping::WordOrGlyph` used by `TextEditor` and `Text` widgets.
pub fn measure_exact_text_size(text_str: &str, font_size: f32, max_width: f32) -> iced::Size {
    use iced::advanced::text::Paragraph as _;
    let paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph::with_text(
        iced::advanced::Text {
            content: text_str,
            bounds: iced::Size::new(max_width.max(1.0), f32::INFINITY),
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

/// Measures the exact wrapped layout height of `text_str` using `iced`'s own `cosmic_text`
/// paragraph shaper with the identical `LineHeight::default()`, `Font::DEFAULT`, and
/// `Wrapping::WordOrGlyph` used by `TextEditor` and `Text` widgets.
pub fn measure_exact_text_height(text_str: &str, font_size: f32, max_width: f32) -> f32 {
    measure_exact_text_size(text_str, font_size, max_width).height
}

impl iced::advanced::text::parser::Parser for ChanHighlighter {
    type Settings = u64;
    type Output = ChanHighlight;
    type Iterator<'a> = std::vec::IntoIter<(std::ops::Range<usize>, Self::Output)>;

    fn new(_settings: &Self::Settings) -> Self {
        Self { current_line: 0 }
    }

    fn update(&mut self, _new_settings: &Self::Settings) {
        self.current_line = 0;
    }

    fn change_line(&mut self, line: usize) {
        self.current_line = line;
    }

    fn parse_line(&mut self, line: &str) -> Self::Iterator<'_> {
        self.current_line += 1;
        let trimmed = line.trim();
        let is_greentext = trimmed.starts_with('>') && !trimmed.starts_with(">>");
        let mut ranges: Vec<(std::ops::Range<usize>, ChanHighlight)> = Vec::new();

        for s in tokenize_comment_spans(line) {
            let highlight = match s.token {
                CommentToken::Quote { .. } => Some(ChanHighlight::Quote),
                CommentToken::Url { .. } => Some(ChanHighlight::Url),
                CommentToken::Text(_) if is_greentext => Some(ChanHighlight::Greentext),
                CommentToken::Text(_) => None,
            };
            if let Some(kind) = highlight
                && !s.range.is_empty()
            {
                if let Some((prev_range, prev_kind)) = ranges.last_mut()
                    && *prev_kind == kind
                    && prev_range.end == s.range.start
                {
                    prev_range.end = s.range.end;
                } else {
                    ranges.push((s.range, kind));
                }
            }
        }

        ranges.into_iter()
    }

    fn current_line(&self) -> usize {
        self.current_line
    }
}

pub fn chan_highlighter_format(
    highlight: ChanHighlight,
    _theme: &iced::Theme,
) -> highlighter::Style {
    match highlight {
        ChanHighlight::Greentext => highlighter::Style {
            color: Some(ACCENT_GREEN),
            style: None,
        },
        ChanHighlight::Quote | ChanHighlight::Url => highlighter::Style {
            color: Some(ACCENT),
            style: None,
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuoteAction {
    LeftClicked {
        path: Vec<u64>,
        target: QuoteTarget,
    },
    RightClicked {
        target: QuoteTarget,
    },
}

/// Key-binding filter for read-only selectable comment `TextEditor` widgets.
/// Allows Copy (`Ctrl+C`), SelectAll (`Ctrl+A`), keyboard selection (`Shift+Arrows`),
/// and Unfocus (`Escape`), while ignoring all text-insertion/editing and navigation keys
/// so single-key Vim commands (`j`, `k`, `g`, `G`, `c`, `e`, `/`, etc.) are never captured.
pub fn read_only_comment_key_binding<Message>(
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

/// Lightweight widget wrapper for read-only post comments that hides the blinking caret cursor
/// (while preserving text selection highlighting, copy, and click/drag selection) and optionally
/// forwards right-button mouse clicks with local coordinates.
pub struct RightClickArea<'a, Message, W> {
    content: W,
    on_right_press: Option<Box<dyn Fn(iced::Point) -> Message + 'a>>,
}

impl<'a, Message, W> RightClickArea<'a, Message, W> {
    pub fn new(content: W, on_right_press: impl Fn(iced::Point) -> Message + 'a) -> Self {
        Self {
            content,
            on_right_press: Some(Box::new(on_right_press)),
        }
    }

    pub fn read_only(content: W) -> Self {
        Self {
            content,
            on_right_press: None,
        }
    }
}

impl<Message, W> iced::advanced::widget::Meta for RightClickArea<'_, Message, W> {}

impl<Message, W, Theme, Renderer> iced::advanced::Widget<Message, Theme, Renderer>
    for RightClickArea<'_, Message, W>
where
    Renderer: iced::advanced::Renderer,
    W: iced::advanced::Widget<Message, Theme, Renderer>,
{
    fn size(&self) -> iced::Size<Length> {
        self.content.size()
    }

    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        self.content.tag()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        self.content.state()
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        self.content.diff(tree);
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        self.content.layout(tree, renderer, limits);
    }

    fn operate(
        &mut self,
        _tree: &mut iced::advanced::widget::Tree,
        _layout: iced::advanced::Layout,
        _viewport: &iced::Rectangle,
        _renderer: &Renderer,
        _operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        // Read-only post comments must not register as `Focusable` / `TextInput` targets
        // so they never steal input focus or show a blinking caret via `focus_next`.
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        // Never forward `window::Event::Focused` to read-only post comments, and keep
        // `focus.is_window_focused = false` via `window::Event::Unfocused` so `TextEditor`
        // never draws a blinking caret cursor or schedules 500ms blink redraws on posts,
        // while keeping `state.focus.is_some()` active for range selection & `Ctrl+C` copy.
        if !matches!(event, iced::Event::Window(iced::window::Event::Focused)) {
            self.content
                .update(tree, event, layout, cursor, renderer, shell, viewport);
        }

        if matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
                | iced::Event::Touch(iced::touch::Event::FingerPressed { .. })
        ) {
            self.content.update(
                tree,
                &iced::Event::Window(iced::window::Event::Unfocused),
                layout,
                cursor,
                renderer,
                shell,
                viewport,
            );
        }

        if shell.is_event_captured() {
            return;
        }

        if let iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Right)) =
            event
            && let Some(on_right_press) = &self.on_right_press
            && let Some(point) = cursor.position_in(layout.bounds())
        {
            shell.publish(on_right_press(point));
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.content
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        self.content
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
        window: iced::Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, Theme, Renderer>> {
        self.content
            .overlay(tree, layout, renderer, viewport, translation, window)
    }
}

fn build_comment_editor<'a, Message: 'a + Clone>(
    content: &'a text_editor::Content,
    generation: Option<u64>,
    palette: &AppPalette,
    font_scale: f32,
    base_font_size: f32,
    on_action: impl Fn(text_editor::Action) -> Message + 'a,
) -> text_editor::TextEditor<'a, ChanHighlighter, Message> {
    let p = *palette;
    let scale = font_scale.clamp(0.5, 3.0);
    let s_body = (base_font_size * scale).round();

    let settings = ChanHighlighter::settings_for_comment(content, generation, palette);

    text_editor(content)
        .size(s_body)
        .padding(0)
        .key_binding(read_only_comment_key_binding)
        .highlight_with::<ChanHighlighter>(
            settings,
            move |highlight: ChanHighlight, _theme: &iced::Theme| match highlight {
                ChanHighlight::Greentext => highlighter::Style {
                    color: Some(p.accent_green),
                    style: None,
                },
                ChanHighlight::Quote | ChanHighlight::Url => highlighter::Style {
                    color: Some(p.accent),
                    style: None,
                },
            },
        )
        .style(move |_theme, _status| text_editor::Style {
            background: iced::Background::Color(iced::Color::TRANSPARENT),
            border: iced::Border::default(),
            placeholder: p.text_muted,
            value: p.text_primary,
            selection: text_selection_color(&p),
        })
        .on_action(on_action)
}

/// Renders a selectable comment widget backed by `text_editor::Content` with syntax highlighting,
/// left-click quote/URL activation, and right-click quote jumping, falling back to interactive
/// clickable text when the buffer is not yet populated.
pub fn render_selectable_comment<'a>(
    ctx: ViewContext<'a, '_>,
    raw_com: &str,
    current_path: &[u64],
    post_no: u64,
    base_font_size: f32,
) -> Element<'a, PostStreamMessage> {
    if let Some(content) = ctx.tab_state.comment_contents.get(current_path) {
        let generation = ctx.tab_state.comment_generation(current_path);
        let path_for_action = current_path.to_vec();
        let path_for_right = current_path.to_vec();
        let editor = build_comment_editor(
            content,
            generation,
            ctx.palette,
            ctx.font_scale,
            base_font_size,
            move |action| PostStreamMessage::CommentAction {
                path: path_for_action.clone(),
                post_no,
                action,
            },
        );

        RightClickArea::new(editor, move |point| PostStreamMessage::CommentRightClicked {
            path: path_for_right.clone(),
            post_no,
            point,
        })
        .boxed()
    } else {
        let index = ctx.tab_state.stream_index();
        let clean = index
            .clean_comments
            .get(&post_no)
            .cloned()
            .unwrap_or_else(|| crate::model::api::clean_html_comment(raw_com));
        let annotated = if ctx.tab_state.you_posts.is_empty() {
            clean
        } else {
            crate::model::api::annotate_you_quotes(&clean, &ctx.tab_state.you_posts)
        };
        render_cleaned_comment_with_clickable_quotes(
            &annotated,
            current_path,
            ctx.font_scale * (base_font_size / 13.0),
            ctx.palette,
            |action| match action {
                QuoteAction::LeftClicked { path, target } => PostStreamMessage::QuoteLeftClicked { path, target },
                QuoteAction::RightClicked { target } => PostStreamMessage::QuoteRightClicked { target },
            },
        )
    }
}

/// Renders a selectable comment widget for static/preview contexts (e.g. Board Index and Local Archive).
pub fn render_selectable_comment_static<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    raw_com: &str,
    current_path: &[u64],
    post_no: u64,
    base_font_size: f32,
    on_action: impl Fn(Vec<u64>, u64, text_editor::Action) -> Message + 'a,
) -> Element<'a, Message> {
    if let Some(content) = ctx.tab_state.comment_contents.get(current_path) {
        let generation = ctx.tab_state.comment_generation(current_path);
        let path_for_action = current_path.to_vec();
        let editor = build_comment_editor(
            content,
            generation,
            ctx.palette,
            ctx.font_scale,
            base_font_size,
            move |action| on_action(path_for_action.clone(), post_no, action),
        );
        RightClickArea::read_only(editor).boxed()
    } else {
        render_comment_static(raw_com, ctx.font_scale * (base_font_size / 13.0), ctx.palette)
    }
}

/// Deterministic widget ID for an OP comment container in Board Index or Archive views.
pub fn op_comment_container_id(post_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("op_comment_{}", post_no))
}

/// Computes `(overflows, visible_comment_height, total_container_height)` for a [`CollapsibleComment`].
pub fn compute_collapsible_comment_metrics(
    full_comment_height: f32,
    button_height: f32,
    max_height: f32,
    spacing: f32,
    is_expanded: bool,
) -> (bool, f32, f32) {
    let overflows =
        max_height.is_finite() && max_height > 0.0 && full_comment_height > max_height + 0.5;
    if !overflows {
        (false, full_comment_height, full_comment_height)
    } else {
        let visible_h = if is_expanded {
            full_comment_height
        } else {
            full_comment_height.min(max_height)
        };
        let total_h = visible_h + spacing + button_height;
        (true, visible_h, total_h)
    }
}

/// Custom layout widget that measures its child comment's exact unbounded height at layout time.
/// When the comment's full laid-out height exceeds `max_height` (and `max_height > 0.0`):
/// - When collapsed (`is_expanded == false`), caps and clips the comment height to `max_height`
///   with overflow hidden (`renderer.with_layer` + cursor hit-test masking) and renders the
///   expand button directly beneath it.
/// - When expanded (`is_expanded == true`), renders the full comment height and places the
///   collapse button beneath it.
///
/// When the comment fits within `max_height`, the toggle button is hidden with zero bounds.
pub struct CollapsibleComment<'a, Message> {
    id: Option<iced::widget::Id>,
    children: [Element<'a, Message>; 2],
    max_height: f32,
    is_expanded: bool,
    spacing: f32,
}

impl<'a, Message> CollapsibleComment<'a, Message> {
    pub fn new(
        id: Option<iced::widget::Id>,
        comment: Element<'a, Message>,
        toggle_button: Element<'a, Message>,
        max_height: f32,
        is_expanded: bool,
    ) -> Self {
        Self {
            id,
            children: [comment, toggle_button],
            max_height,
            is_expanded,
            spacing: 6.0,
        }
    }

    fn visible_comment_bounds(
        &self,
        comment_bounds: iced::Rectangle,
        button_bounds: iced::Rectangle,
    ) -> iced::Rectangle {
        let overflows = button_bounds.height > 0.0;
        if overflows && !self.is_expanded && self.max_height.is_finite() && self.max_height > 0.0 {
            iced::Rectangle {
                height: comment_bounds.height.min(self.max_height),
                ..comment_bounds
            }
        } else {
            comment_bounds
        }
    }
}

impl<Message> iced::advanced::widget::Meta for CollapsibleComment<'_, Message> {}

impl<Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for CollapsibleComment<'_, Message>
{
    fn size(&self) -> iced::Size<Length> {
        iced::Size::new(Length::Fill, Length::Shrink)
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(&mut self.children);
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        let max_w = limits.max.width;
        let unbounded_limits = iced::advanced::layout::Limits::with_flags(
            iced::Size::ZERO,
            iced::Size::new(max_w, f32::INFINITY),
            iced::Size::new(false, true),
            iced::Size::new(false, true),
        );

        self.children[0].layout(&mut tree.children[0], renderer, &unbounded_limits);
        let full_comment_size = tree.children[0].size;
        let full_h = full_comment_size.height;

        self.children[1].layout(&mut tree.children[1], renderer, &unbounded_limits);
        let btn_size = tree.children[1].size;

        let (overflows, visible_h, total_h) = compute_collapsible_comment_metrics(
            full_h,
            btn_size.height,
            self.max_height,
            self.spacing,
            self.is_expanded,
        );

        tree.children[0].translation = iced::Vector::ZERO;

        if !overflows {
            let zero_limits =
                iced::advanced::layout::Limits::new(iced::Size::ZERO, iced::Size::ZERO);
            self.children[1].layout(&mut tree.children[1], renderer, &zero_limits);
            tree.children[1].size = iced::Size::ZERO;
            tree.children[1].translation = iced::Vector::ZERO;
            tree.size = iced::Size::new(full_comment_size.width.max(max_w), total_h);
        } else {
            tree.children[0].size.height = visible_h;
            tree.children[1].translation = iced::Vector::new(0.0, visible_h + self.spacing);
            let total_w = full_comment_size.width.max(btn_size.width).max(max_w);
            tree.size = iced::Size::new(total_w, total_h);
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
        operation.container(self.id.as_ref(), layout.bounds(), viewport);
        operation.traverse(&mut |operation| {
            let mut iter = layout.iter_mut(&mut tree.children);
            if let Some((comment_layout, comment_tree)) = iter.next() {
                self.children[0].operate(comment_tree, comment_layout, viewport, renderer, operation);
            }
            if let Some((button_layout, button_tree)) = iter.next()
                && button_layout.bounds().height > 0.0
            {
                self.children[1].operate(button_tree, button_layout, viewport, renderer, operation);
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
        let Some((comment_layout, comment_tree)) = iter.next() else {
            return;
        };
        let Some((button_layout, button_tree)) = iter.next() else {
            return;
        };
        let button_bounds = button_layout.bounds();
        let overflows = button_bounds.height > 0.0;

        if overflows {
            self.children[1].update(
                button_tree,
                event,
                button_layout,
                cursor,
                renderer,
                shell,
                viewport,
            );
            if shell.is_event_captured() {
                return;
            }
        }

        let visible_bounds = self.visible_comment_bounds(comment_layout.bounds(), button_bounds);
        let comment_cursor = if overflows && !self.is_expanded && !cursor.is_over(visible_bounds) {
            iced::advanced::mouse::Cursor::Unavailable
        } else {
            cursor
        };

        self.children[0].update(
            comment_tree,
            event,
            comment_layout,
            comment_cursor,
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
        let mut iter = layout.iter(&tree.children);
        let Some((comment_layout, comment_tree)) = iter.next() else {
            return iced::advanced::mouse::Interaction::default();
        };
        let Some((button_layout, button_tree)) = iter.next() else {
            return iced::advanced::mouse::Interaction::default();
        };
        let button_bounds = button_layout.bounds();
        let overflows = button_bounds.height > 0.0;

        let button_interaction = if overflows {
            self.children[1].mouse_interaction(
                button_tree,
                button_layout,
                cursor,
                viewport,
                renderer,
            )
        } else {
            iced::advanced::mouse::Interaction::default()
        };

        let visible_bounds = self.visible_comment_bounds(comment_layout.bounds(), button_bounds);
        let comment_cursor = if overflows && !self.is_expanded && !cursor.is_over(visible_bounds) {
            iced::advanced::mouse::Cursor::Unavailable
        } else {
            cursor
        };
        let comment_interaction = self.children[0].mouse_interaction(
            comment_tree,
            comment_layout,
            comment_cursor,
            viewport,
            renderer,
        );

        button_interaction.max(comment_interaction)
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
        if !layout.bounds().intersects(viewport) {
            return;
        }
        let mut iter = layout.iter(&tree.children);
        let Some((comment_layout, comment_tree)) = iter.next() else {
            return;
        };
        let Some((button_layout, button_tree)) = iter.next() else {
            return;
        };
        let button_bounds = button_layout.bounds();
        let overflows = button_bounds.height > 0.0;
        let visible_bounds = self.visible_comment_bounds(comment_layout.bounds(), button_bounds);
        let comment_cursor = if overflows && !self.is_expanded && !cursor.is_over(visible_bounds) {
            iced::advanced::mouse::Cursor::Unavailable
        } else {
            cursor
        };

        if let Some(clipped_viewport) = visible_bounds.intersection(viewport) {
            if overflows && !self.is_expanded {
                use iced::advanced::Renderer as _;
                renderer.with_layer(clipped_viewport, |renderer| {
                    self.children[0].draw(
                        comment_tree,
                        renderer,
                        theme,
                        style,
                        comment_layout,
                        comment_cursor,
                        &clipped_viewport,
                    );
                });
            } else {
                self.children[0].draw(
                    comment_tree,
                    renderer,
                    theme,
                    style,
                    comment_layout,
                    comment_cursor,
                    viewport,
                );
            }
        }

        if overflows && button_bounds.intersects(viewport) {
            self.children[1].draw(
                button_tree,
                renderer,
                theme,
                style,
                button_layout,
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
        window: iced::Size,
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

/// Renders a selectable static OP comment wrapped in [`CollapsibleComment`] so comments exceeding
/// `ctx.op_comment_max_height * scale` are clipped with overflow hidden by default and can be
/// expanded/collapsed via a toggle button or keyboard command.
#[allow(clippy::too_many_arguments)]
pub fn render_collapsible_op_comment<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    raw_com: &str,
    current_path: &[u64],
    post_no: u64,
    base_font_size: f32,
    is_expanded: bool,
    on_toggle_expand: Message,
    on_action: impl Fn(Vec<u64>, u64, text_editor::Action) -> Message + 'a,
) -> Element<'a, Message> {
    let comment_el = render_selectable_comment_static(
        ctx,
        raw_com,
        current_path,
        post_no,
        base_font_size,
        on_action,
    );

    let scale = ctx.font_scale.clamp(0.5, 3.0);
    let max_height = if ctx.op_comment_max_height > 0.0 && ctx.op_comment_max_height.is_finite() {
        (ctx.op_comment_max_height * scale).round()
    } else {
        f32::INFINITY
    };

    let p = *ctx.palette;
    let btn_label = if is_expanded {
        "▲ Collapse Post"
    } else {
        "▼ Show Full Post"
    };
    let toggle_btn = button(
        text(btn_label)
            .size((11.0 * scale).round())
            .color(p.accent),
    )
    .padding([3, 8])
    .style(move |_theme, status| button::Style {
        background: Some(
            if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                p.bg_card_hover.into()
            } else {
                p.bg_input.into()
            },
        ),
        text_color: p.accent,
        border: iced::Border {
            color: p.border_color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .on_press(on_toggle_expand)
    .boxed();

    CollapsibleComment::new(
        Some(op_comment_container_id(post_no)),
        comment_el,
        toggle_btn,
        max_height,
        is_expanded,
    )
    .boxed()
}

/// Renders HTML-decoded comment text with syntax coloring (greentext in green, quotes in blue)
/// and interactive mouse areas for quote backlinks (left click to expand, right click to jump).
pub fn render_comment_with_clickable_quotes<'a, Message: 'a + Clone>(
    raw_com: &str,
    current_path: &[u64],
    font_scale: f32,
    palette: &AppPalette,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let clean = crate::model::api::clean_html_comment(raw_com);
    render_cleaned_comment_with_clickable_quotes(&clean, current_path, font_scale, palette, map_action)
}

/// Renders already HTML-cleaned comment text with syntax coloring (greentext in green, quotes in blue)
/// and interactive mouse areas for quote backlinks (left click to expand, right click to jump).
pub fn render_cleaned_comment_with_clickable_quotes<'a, Message: 'a + Clone>(
    clean: &str,
    current_path: &[u64],
    font_scale: f32,
    palette: &AppPalette,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let scale = font_scale.clamp(0.5, 3.0);
    let s_body = (13.0 * scale).round();
    let line_height_px = (s_body * 1.3).round();
    let mut com_column = column![].spacing(0);

    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            com_column = com_column.push(Space::new().height(Length::Fixed(line_height_px)).boxed());
            continue;
        }

        let is_greentext = trimmed.starts_with('>') && !trimmed.starts_with(">>");
        let default_color = if is_greentext { palette.accent_green } else { palette.text_primary };
        let mut line_row = row![].spacing(0);

        for token in tokenize_comment_line(line) {
            match token {
                CommentToken::Text(t) => {
                    line_row = line_row.push(
                        text(t.to_string())
                            .size(s_body)
                            .color(default_color)
                            .selectable(true)
                            .boxed(),
                    );
                }
                CommentToken::Quote { text: t, target } => {
                    let quote_link = mouse_area(
                        text(t.to_string())
                            .size(s_body)
                            .color(palette.accent)
                            .selectable(true),
                    )
                    .on_press(map_action(QuoteAction::LeftClicked {
                        path: current_path.to_vec(),
                        target: target.clone(),
                    }))
                    .on_right_press(map_action(QuoteAction::RightClicked {
                        target,
                    }))
                    .interaction(iced::mouse::Interaction::Pointer);

                    line_row = line_row.push(quote_link.boxed());
                }
                CommentToken::Url { text: t, url } => {
                    let url_link = mouse_area(
                        text(t.to_string())
                            .size(s_body)
                            .color(palette.accent)
                            .selectable(true),
                    )
                    .on_press(map_action(QuoteAction::LeftClicked {
                        path: current_path.to_vec(),
                        target: QuoteTarget::Url(url),
                    }))
                    .interaction(iced::mouse::Interaction::Pointer);

                    line_row = line_row.push(url_link.boxed());
                }
            }
        }

        com_column = com_column.push(line_row.wrap().boxed());
    }

    com_column.boxed()
}

/// Builds syntax-highlighted [`iced::widget::text::Span`] fragments for a cleaned post comment,
/// coloring quote tokens (`>>123456`, `>>>/board/thread`) and URLs in `palette.accent`,
/// greentext text segments in `palette.accent_green`, and normal text in `default_text_color`.
pub fn build_highlighted_comment_spans<'a, Link>(
    clean: &str,
    default_text_color: iced::Color,
    palette: &AppPalette,
) -> Vec<iced::widget::text::Span<'a, Link>> {
    let mut spans = Vec::new();
    for (idx, line) in clean.split('\n').enumerate() {
        if idx > 0 {
            spans.push(span("\n").color(default_text_color));
        }
        if line.is_empty() {
            continue;
        }
        let trimmed = line.trim();
        let is_greentext = trimmed.starts_with('>') && !trimmed.starts_with(">>");
        let line_default_color = if is_greentext {
            palette.accent_green
        } else {
            default_text_color
        };
        for tok in tokenize_comment_line(line) {
            match tok {
                CommentToken::Text(t) => {
                    if !t.is_empty() {
                        spans.push(span(t.to_string()).color(line_default_color));
                    }
                }
                CommentToken::Quote { text: qt, .. } | CommentToken::Url { text: qt, .. } => {
                    if !qt.is_empty() {
                        spans.push(span(qt.to_string()).color(palette.accent));
                    }
                }
            }
        }
    }
    spans
}

/// Renders formatted comment text without interactive quote click actions.
/// Useful for board index previews or static contexts where quote nesting is not supported.
pub fn render_comment_static<'a, Message: 'a>(
    raw_com: &str,
    font_scale: f32,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let scale = font_scale.clamp(0.5, 3.0);
    let s_body = (13.0 * scale).round();
    let clean = crate::model::api::clean_html_comment(raw_com);
    if clean.is_empty() {
        return Space::new().boxed();
    }
    let spans = build_highlighted_comment_spans::<std::convert::Infallible>(
        &clean,
        palette.text_primary,
        palette,
    );
    rich_text(spans)
        .on_link_click(iced::never)
        .size(s_body)
        .color(palette.text_primary)
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        .selectable(true)
        .boxed()
}

/// Renders reply backlinks row with clickable mouse areas.
pub fn render_reply_backlinks<'a, Message: 'a + Clone>(
    replies: Vec<u64>,
    current_path: &[u64],
    bg_color: iced::Color,
    text_size: f32,
    palette: &AppPalette,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Option<Element<'a, Message>> {
    render_reply_backlinks_with_you(
        replies,
        current_path,
        bg_color,
        text_size,
        palette,
        &std::collections::HashMap::new(),
        map_action,
    )
}

/// Renders reply backlinks row with clickable mouse areas, annotating replies from `(You)` posts.
pub fn render_reply_backlinks_with_you<'a, Message: 'a + Clone>(
    replies: Vec<u64>,
    current_path: &[u64],
    bg_color: iced::Color,
    text_size: f32,
    palette: &AppPalette,
    you_posts: &std::collections::HashMap<u64, String>,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Option<Element<'a, Message>> {
    if replies.is_empty() {
        return None;
    }

    let p = *palette;
    let mut r_row = row![
        text("Replies:").size(text_size).color(p.text_muted)
    ].spacing(6).align_y(iced::Alignment::Center);

    for reply_no in replies {
        let is_you = you_posts.contains_key(&reply_no);
        let label = if is_you {
            format!(">>{} (You)", reply_no)
        } else {
            format!(">>{}", reply_no)
        };
        let border_col = if is_you { p.accent_green } else { p.border_color };
        let path = current_path.to_vec();
        let reply_btn = mouse_area(
            container(text(label).size(text_size).color(p.accent))
                .padding([1, 4])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(bg_color.into()),
                    border: iced::Border {
                        color: border_col,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                }),
        )
        .on_press(map_action(QuoteAction::LeftClicked {
            path,
            target: crate::model::api::post::QuoteTarget::Local(reply_no),
        }))
        .on_right_press(map_action(QuoteAction::RightClicked {
            target: crate::model::api::post::QuoteTarget::Local(reply_no),
        }))
        .interaction(iced::mouse::Interaction::Pointer);

        r_row = r_row.push(reply_btn.boxed());
    }

    Some(r_row.wrap().vertical_spacing(4).boxed())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tokenize_comment_line() {
        let tokens = tokenize_comment_line("Check out >>123456 and (>>789012)! Also https://example.com");
        assert_eq!(tokens.len(), 6);
        assert_eq!(tokens[0], CommentToken::Text("Check out "));
        assert_eq!(tokens[1], CommentToken::Quote {
            text: ">>123456",
            target: QuoteTarget::Local(123456),
        });
        assert_eq!(tokens[2], CommentToken::Text(" and ("));
        assert_eq!(tokens[3], CommentToken::Quote {
            text: ">>789012",
            target: QuoteTarget::Local(789012),
        });
        assert_eq!(tokens[4], CommentToken::Text(")! Also "));
        assert_eq!(tokens[5], CommentToken::Url {
            text: "https://example.com",
            url: "https://example.com".to_string(),
        });
    }

    #[test]
    fn test_tokenize_cross_thread_quote() {
        let tokens = tokenize_comment_line("See >>>/g/110111460 for details.");
        assert_eq!(tokens.len(), 3);
        assert_eq!(tokens[0], CommentToken::Text("See "));
        assert_eq!(tokens[1], CommentToken::Quote {
            text: ">>>/g/110111460",
            target: QuoteTarget::CrossThread {
                board_code: "g".to_string(),
                thread_no: 110111460,
                post_no: None,
            },
        });
        assert_eq!(tokens[2], CommentToken::Text(" for details."));
    }

    #[test]
    fn test_chan_highlighter_resets_current_line_when_bound_content_changes() {
        use iced::advanced::text::parser::Parser;

        let prev_content = text_editor::Content::with_text(
            &(0..15).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n"),
        );
        let prev_settings = ChanHighlighter::settings_for_content(&prev_content);
        let mut highlighter = <ChanHighlighter as Parser>::new(&prev_settings);

        for line in prev_content.lines() {
            let _ = highlighter.parse_line(&line.text).count();
        }
        assert_eq!(highlighter.current_line(), 15);

        // Post 110307168 from /g/ thread 110304960 (10 lines; current_line 15 > last_visible_line 9
        // previously caused Iced's Editor::highlight to return early without highlighting).
        let raw_110307168 = "<a href=\"#p110304960\" class=\"quotelink\">&gt;&gt;110304960</a><br><span class=\"quote\">&gt;We can move data and processes cleanly.</span><br>Show us in detail how you do a vendor migrations for databases, queues, identities, etc. spanning 50 teams and hundreds of microservices without downtime.<br><br><span class=\"quote\">&gt;Just write a script to move the Petabytes of S3 bro!</span><br><br><a href=\"#p110305199\" class=\"quotelink\">&gt;&gt;110305199</a><br>You still have vendor specific glue even with Terraform.<br><br>You seem experienced enough where I don&#039;t think you are simple, so why be obtuse?";
        let clean_110307168 = crate::model::api::clean_html_comment(raw_110307168);
        let next_content = text_editor::Content::with_text(&clean_110307168);
        let next_settings = ChanHighlighter::settings_for_content(&next_content);

        assert_ne!(prev_settings, next_settings);

        highlighter.update(&next_settings);
        assert_eq!(
            highlighter.current_line(),
            0,
            "ChanHighlighter::update must reset current_line to 0 when bound to a new Content buffer"
        );

        let lines: Vec<String> = next_content.lines().map(|l| l.text.into_owned()).collect();
        assert_eq!(lines.len(), 10);

        let line1_spans: Vec<_> = highlighter.parse_line(&lines[1]).collect();
        assert_eq!(line1_spans, vec![(0..lines[1].len(), ChanHighlight::Greentext)]);

        let line4_spans: Vec<_> = highlighter.parse_line(&lines[4]).collect();
        assert_eq!(line4_spans, vec![(0..lines[4].len(), ChanHighlight::Greentext)]);
    }

    #[test]
    fn test_chan_highlighter_in_place_slot_replacement_and_greentext_quotes() {
        use iced::advanced::text::parser::Parser;

        // 1. Overwriting a HashMap slot in-place preserves `&Content` address and `line_count`;
        // `settings_for_content` must still distinguish differing text, and `settings_for_comment`
        // must distinguish a fresh `ContentGeneration` even when text is identical.
        let mut map = std::collections::HashMap::new();
        map.insert(1u64, text_editor::Content::with_text("plain line"));
        let ptr_before = map.get(&1).unwrap() as *const text_editor::Content as usize;
        let settings_before = ChanHighlighter::settings_for_content(map.get(&1).unwrap());

        map.insert(1u64, text_editor::Content::with_text(">>123456"));
        let ptr_after = map.get(&1).unwrap() as *const text_editor::Content as usize;
        let settings_after = ChanHighlighter::settings_for_content(map.get(&1).unwrap());
        assert_eq!(ptr_before, ptr_after, "in-place HashMap replacement reuses bucket slot");
        assert_ne!(settings_before, settings_after);

        let palette = AppPalette::default();
        let s_gen1 = ChanHighlighter::settings_for_comment(map.get(&1).unwrap(), Some(1), &palette);
        let s_gen2 = ChanHighlighter::settings_for_comment(map.get(&1).unwrap(), Some(2), &palette);
        assert_ne!(s_gen1, s_gen2);

        // 2. Quotes and URLs embedded inside greentext lines receive `Quote` / `Url` highlights
        // while surrounding greentext text segments stay `Greentext`.
        let mut hl = <ChanHighlighter as Parser>::new(&0);
        let line = ">implying >>123456 is https://example.com real";
        let spans: Vec<_> = hl.parse_line(line).collect();
        assert_eq!(
            spans,
            vec![
                (0..10, ChanHighlight::Greentext),
                (10..18, ChanHighlight::Quote),
                (18..22, ChanHighlight::Greentext),
                (22..41, ChanHighlight::Url),
                (41..46, ChanHighlight::Greentext),
            ]
        );
    }
}
