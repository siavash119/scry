use scry_core::{DomainKey, DomainKeyCode, DomainNamedKey, KeyPressInput};
use iced::{Element, Length, Widget};

struct HasFocusedInput {
    is_focused: bool,
}

impl iced::advanced::widget::Operation for HasFocusedInput {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        if !self.is_focused {
            operate(self);
        }
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        _bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        if state.is_focused() {
            self.is_focused = true;
        }
    }
}

/// Widget wrapper that captures keyboard events (`shell.capture_event()`) whenever any
/// descendant `Focusable` widget (`TextInput` or `TextEditor`) is focused, preventing
/// keys like `Enter`, arrow keys, `Tab`, `Delete`, `PageUp`/`PageDown`, etc. from leaking
/// out of text editors or inputs into global application keybindings.
pub struct FocusKeyboardCapturer<'a, Message> {
    content: Element<'a, Message>,
}

impl<'a, Message> FocusKeyboardCapturer<'a, Message> {
    pub fn new(content: Element<'a, Message>) -> Self {
        Self { content }
    }
}

pub fn capture_focused_keyboard<'a, Message: 'a>(
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    FocusKeyboardCapturer::new(content).boxed()
}

impl<Message> iced::advanced::widget::Meta for FocusKeyboardCapturer<'_, Message> {}

impl<Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for FocusKeyboardCapturer<'_, Message>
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
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        self.content.layout(tree, renderer, limits);
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .operate(tree, layout, viewport, renderer, operation);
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
        let is_keyboard = matches!(event, iced::Event::Keyboard(_));
        let mut was_focused = false;
        if is_keyboard {
            let mut op = HasFocusedInput { is_focused: false };
            self.content
                .operate(tree, layout, viewport, renderer, &mut op);
            was_focused = op.is_focused;
        }

        self.content
            .update(tree, event, layout, cursor, renderer, shell, viewport);

        if is_keyboard && !shell.is_event_captured() {
            let is_let_through = matches!(
                event,
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key,
                    modifiers,
                    ..
                }) if matches!(
                    key.as_ref(),
                    iced::keyboard::Key::Named(
                        iced::keyboard::key::Named::Escape | iced::keyboard::key::Named::Tab
                    )
                ) || modifiers.control()
                    || modifiers.command()
                    || modifiers.alt()
            );
            if !is_let_through {
                let mut is_now_focused = was_focused;
                if !is_now_focused {
                    let mut op = HasFocusedInput { is_focused: false };
                    self.content
                        .operate(tree, layout, viewport, renderer, &mut op);
                    is_now_focused = op.is_focused;
                }
                if is_now_focused {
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
        self.content
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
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
        self.content
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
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
        self.content
            .overlay(tree, layout, renderer, viewport, translation, window)
    }
}

/// Converts an `iced::keyboard` key event into the `iced`-free [`KeyPressInput`] domain struct.
pub fn key_press_input_from_iced(
    key: &iced::keyboard::Key,
    code: &iced::keyboard::key::Code,
    modifiers: &iced::keyboard::Modifiers,
) -> KeyPressInput {
    use iced::keyboard::key::{Code, Named};
    use iced::keyboard::Key;

    let domain_key = match key {
        Key::Character(s) => DomainKey::Character(s.to_string()),
        Key::Named(named) => DomainKey::Named(match named {
            Named::Tab => DomainNamedKey::Tab,
            Named::Escape => DomainNamedKey::Escape,
            Named::Enter => DomainNamedKey::Enter,
            Named::Space => DomainNamedKey::Space,
            Named::Backspace => DomainNamedKey::Backspace,
            Named::Delete => DomainNamedKey::Delete,
            Named::ArrowUp => DomainNamedKey::ArrowUp,
            Named::ArrowDown => DomainNamedKey::ArrowDown,
            Named::ArrowLeft => DomainNamedKey::ArrowLeft,
            Named::ArrowRight => DomainNamedKey::ArrowRight,
            Named::PageUp => DomainNamedKey::PageUp,
            Named::PageDown => DomainNamedKey::PageDown,
            Named::Home => DomainNamedKey::Home,
            Named::End => DomainNamedKey::End,
            Named::F1 => DomainNamedKey::F1,
            Named::F2 => DomainNamedKey::F2,
            _ => DomainNamedKey::Other,
        }),
        Key::Unidentified => DomainKey::Unidentified,
    };

    let domain_code = match code {
        Code::KeyA => DomainKeyCode::KeyA,
        Code::KeyB => DomainKeyCode::KeyB,
        Code::KeyC => DomainKeyCode::KeyC,
        Code::KeyD => DomainKeyCode::KeyD,
        Code::KeyE => DomainKeyCode::KeyE,
        Code::KeyF => DomainKeyCode::KeyF,
        Code::KeyG => DomainKeyCode::KeyG,
        Code::KeyH => DomainKeyCode::KeyH,
        Code::KeyI => DomainKeyCode::KeyI,
        Code::KeyJ => DomainKeyCode::KeyJ,
        Code::KeyK => DomainKeyCode::KeyK,
        Code::KeyL => DomainKeyCode::KeyL,
        Code::KeyM => DomainKeyCode::KeyM,
        Code::KeyN => DomainKeyCode::KeyN,
        Code::KeyO => DomainKeyCode::KeyO,
        Code::KeyP => DomainKeyCode::KeyP,
        Code::KeyQ => DomainKeyCode::KeyQ,
        Code::KeyR => DomainKeyCode::KeyR,
        Code::KeyS => DomainKeyCode::KeyS,
        Code::KeyT => DomainKeyCode::KeyT,
        Code::KeyU => DomainKeyCode::KeyU,
        Code::KeyV => DomainKeyCode::KeyV,
        Code::KeyW => DomainKeyCode::KeyW,
        Code::KeyX => DomainKeyCode::KeyX,
        Code::KeyY => DomainKeyCode::KeyY,
        Code::KeyZ => DomainKeyCode::KeyZ,
        Code::Digit0 => DomainKeyCode::Digit0,
        Code::Digit1 => DomainKeyCode::Digit1,
        Code::Digit2 => DomainKeyCode::Digit2,
        Code::Digit3 => DomainKeyCode::Digit3,
        Code::Digit4 => DomainKeyCode::Digit4,
        Code::Digit5 => DomainKeyCode::Digit5,
        Code::Digit6 => DomainKeyCode::Digit6,
        Code::Digit7 => DomainKeyCode::Digit7,
        Code::Digit8 => DomainKeyCode::Digit8,
        Code::Digit9 => DomainKeyCode::Digit9,
        Code::Numpad0 => DomainKeyCode::Numpad0,
        Code::Numpad1 => DomainKeyCode::Numpad1,
        Code::Numpad2 => DomainKeyCode::Numpad2,
        Code::Numpad3 => DomainKeyCode::Numpad3,
        Code::Numpad4 => DomainKeyCode::Numpad4,
        Code::Numpad5 => DomainKeyCode::Numpad5,
        Code::Numpad6 => DomainKeyCode::Numpad6,
        Code::Numpad7 => DomainKeyCode::Numpad7,
        Code::Numpad8 => DomainKeyCode::Numpad8,
        Code::Numpad9 => DomainKeyCode::Numpad9,
        Code::NumpadAdd => DomainKeyCode::NumpadAdd,
        Code::NumpadSubtract => DomainKeyCode::NumpadSubtract,
        Code::Equal => DomainKeyCode::Equal,
        Code::Minus => DomainKeyCode::Minus,
        Code::BracketLeft => DomainKeyCode::BracketLeft,
        Code::BracketRight => DomainKeyCode::BracketRight,
        Code::Slash => DomainKeyCode::Slash,
        Code::Comma => DomainKeyCode::Comma,
        Code::Period => DomainKeyCode::Period,
        Code::Tab => DomainKeyCode::Tab,
        Code::Escape => DomainKeyCode::Escape,
        Code::Enter => DomainKeyCode::Enter,
        Code::Space => DomainKeyCode::Space,
        Code::Backspace => DomainKeyCode::Backspace,
        Code::Delete => DomainKeyCode::Delete,
        Code::ArrowUp => DomainKeyCode::ArrowUp,
        Code::ArrowDown => DomainKeyCode::ArrowDown,
        Code::ArrowLeft => DomainKeyCode::ArrowLeft,
        Code::ArrowRight => DomainKeyCode::ArrowRight,
        Code::PageUp => DomainKeyCode::PageUp,
        Code::PageDown => DomainKeyCode::PageDown,
        Code::Home => DomainKeyCode::Home,
        Code::End => DomainKeyCode::End,
        Code::F1 => DomainKeyCode::F1,
        Code::F2 => DomainKeyCode::F2,
        _ => DomainKeyCode::Other,
    };

    KeyPressInput {
        key: domain_key,
        code: domain_code,
        ctrl: modifiers.control(),
        shift: modifiers.shift(),
        alt: modifiers.alt(),
        command: modifiers.command(),
    }
}

/// Performs an `iced::widget::text_editor::Action` while normalizing `cosmic_text`'s cursor
/// affinity before vertical navigation (`Up`/`Down`/`PageUp`/`PageDown`).
///
/// Upstream `cosmic_text::Buffer::layout_cursor` matches cursor positions strictly by
/// `(line, index, affinity)` against laid-out glyphs and falls back to `(line, 0, 0)` on any
/// mismatch. Two common sequences leave an unmatchable affinity:
/// 1. End-of-line motions (`End`, `DocumentEnd`) or typing at EOL after an `Up`/`Down`/`Left`
///    motion leave `(line, line_len, Affinity::After)`, while the final glyph only matches
///    `Affinity::Before`.
/// 2. Word-wrapping omits the trailing break space from the visual `LayoutLine`, so arriving at
///    the byte before a wrap space via `ArrowLeft` (`Affinity::After`) or the byte after a wrap
///    space via `ArrowRight` (`Affinity::Before`) matches no glyph.
///
/// Normalizing affinity right before vertical motion keeps `ArrowUp`/`ArrowDown` moving by a
/// single visual line instead of jumping back to the start of the wrapped paragraph.
pub fn perform_text_editor_action(
    content: &mut iced::widget::text_editor::Content,
    action: iced::widget::text_editor::Action,
) {
    use iced::widget::text_editor::{Action, Motion};

    let is_select = matches!(
        action,
        Action::Select(Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown)
    );
    let is_move = matches!(
        action,
        Action::Move(Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown)
    );

    if is_move || is_select {
        let cursor = content.cursor();
        // When `Action::Move` runs with an active selection, `iced` only collapses the selection
        // to its start/end without invoking vertical motion; leave the cursor untouched.
        if !(is_move && cursor.selection.is_some()) {
            let line_idx = cursor.position.line;
            let col = cursor.position.index;
            if col > 0
                && let Some(line) = content.line(line_idx)
            {
                let text = line.text.as_ref();
                let len = text.len();
                if col >= len {
                    // End of logical line: force Affinity::Before so layout_cursor matches the
                    // final glyph's `glyph.end` on the last visual line.
                    content.move_to(cursor);
                } else if text.is_char_boundary(col) {
                    let prev_ws = text[..col]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_whitespace);
                    let next_ws = text[col..].chars().next().is_some_and(char::is_whitespace);
                    match (prev_ws, next_ws) {
                        (false, true) => {
                            // Right before a (possibly wrap-dropped) space: force Affinity::Before
                            // so layout_cursor matches `glyph.end` of the preceding non-space glyph.
                            content.move_to(cursor);
                        }
                        (true, false) => {
                            // Right after a (possibly wrap-dropped) space (e.g. start of a wrapped
                            // visual line): step forward one grapheme then back to `col` so
                            // cosmic_text lands on `(line, col, Affinity::After)` matching
                            // `glyph.start`. For `Action::Select` with an existing anchor, only
                            // needed when extending forward (anchor <= head), where stepping
                            // forward and back preserves the anchor without collapsing selection.
                            let can_step = match cursor.selection {
                                None => true,
                                Some(anchor) => {
                                    anchor.line < line_idx
                                        || (anchor.line == line_idx && anchor.index <= col)
                                }
                            };
                            if can_step {
                                let step = |m: Motion| {
                                    if cursor.selection.is_some() {
                                        Action::Select(m)
                                    } else {
                                        Action::Move(m)
                                    }
                                };
                                // Probe direction: on LTR lines Right increases index (so Right
                                // then Left leaves Affinity::After); on RTL lines Right decreases
                                // index (so undo with Left, then Left then Right leaves
                                // Affinity::After).
                                content.perform(step(Motion::Right));
                                let after_right = content.cursor().position;
                                if after_right.line == line_idx && after_right.index > col {
                                    content.perform(step(Motion::Left));
                                } else {
                                    content.perform(step(Motion::Left));
                                    content.perform(step(Motion::Left));
                                    if content.cursor().position.line == line_idx
                                        && content.cursor().position.index > col
                                    {
                                        content.perform(step(Motion::Right));
                                    } else {
                                        content.move_to(cursor);
                                    }
                                }
                            }
                        }
                        (true, true) if is_move || cursor.selection.is_some() => {
                            // Inside a multi-space run (potentially dropped at a wrap break):
                            // anchor to the end of the preceding non-space token with
                            // Affinity::Before so vertical motion stays on the same visual line.
                            // Skipped when starting a new selection (`is_select && selection.is_none()`)
                            // so the selection anchor stays at `col`.
                            let trimmed = text[..col].trim_end().len();
                            if trimmed > 0 && trimmed < col {
                                content.move_to(iced::widget::text_editor::Cursor {
                                    position: iced::widget::text::Position {
                                        line: line_idx,
                                        index: trimmed,
                                    },
                                    selection: cursor.selection,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    content.perform(action);
}

std::thread_local! {
    static FOCUS_SELECT_ALL_RECORDER: std::cell::RefCell<Option<Vec<iced::widget::Id>>> =
        const { std::cell::RefCell::new(None) };
}

/// Scoped recorder for testing which widget [`iced::widget::Id`]s were passed to
/// [`focus_and_select_all`]. Has zero runtime cost when no guard is active.
pub struct FocusSelectAllRecorder;

impl Default for FocusSelectAllRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl FocusSelectAllRecorder {
    pub fn new() -> Self {
        FOCUS_SELECT_ALL_RECORDER.with(|cell| {
            *cell.borrow_mut() = Some(Vec::new());
        });
        Self
    }

    pub fn take(&self) -> Vec<iced::widget::Id> {
        FOCUS_SELECT_ALL_RECORDER.with(|cell| {
            let mut slot = cell.borrow_mut();
            if let Some(ref mut vec) = *slot {
                std::mem::take(vec)
            } else {
                Vec::new()
            }
        })
    }
}

impl Drop for FocusSelectAllRecorder {
    fn drop(&mut self) {
        FOCUS_SELECT_ALL_RECORDER.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

struct ContainsFocusable<'a> {
    target: &'a iced::widget::Id,
    found: bool,
}

impl<T> iced::advanced::widget::Operation<T> for ContainsFocusable<'_> {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<T>),
    ) {
        if !self.found {
            operate(self);
        }
    }

    fn focusable(
        &mut self,
        id: Option<&iced::widget::Id>,
        _bounds: iced::Rectangle,
        _state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        if id == Some(self.target) {
            self.found = true;
        }
    }
}

struct FocusAndSelectAll {
    target: iced::widget::Id,
    depth: usize,
    last_root_matched: bool,
}

impl<T> iced::advanced::widget::Operation<T> for FocusAndSelectAll {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<T>),
    ) {
        if self.depth == 0 {
            let mut probe = ContainsFocusable {
                target: &self.target,
                found: false,
            };
            operate(&mut probe);
            self.last_root_matched = probe.found;
            if !probe.found {
                return;
            }
        }
        self.depth = self.depth.saturating_add(1);
        operate(self);
        self.depth = self.depth.saturating_sub(1);
    }

    fn text_input(
        &mut self,
        id: Option<&iced::widget::Id>,
        _bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::TextInput,
    ) {
        if self.last_root_matched && id == Some(&self.target) {
            state.select_all();
        }
    }

    fn focusable(
        &mut self,
        id: Option<&iced::widget::Id>,
        _bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        if !self.last_root_matched {
            return;
        }
        if id == Some(&self.target) {
            state.focus();
        } else {
            state.unfocus();
        }
    }
}

/// Builds a widget [`iced::advanced::widget::Operation`] that focuses `target`, selects all of
/// its current text, unfocuses sibling inputs in the same window tree, and leaves other window
/// trees that do not contain `target` untouched.
pub fn focus_and_select_all_operation<T>(
    target: impl Into<iced::widget::Id>,
) -> impl iced::advanced::widget::Operation<T> {
    FocusAndSelectAll {
        target: target.into(),
        depth: 0,
        last_root_matched: true,
    }
}

/// Focuses the `TextInput` widget with `target` and selects all of its current text.
pub fn focus_and_select_all<T: Send + 'static>(
    target: impl Into<iced::widget::Id>,
) -> iced::Task<T> {
    let id = target.into();
    FOCUS_SELECT_ALL_RECORDER.with(|cell| {
        if let Some(ref mut vec) = *cell.borrow_mut() {
            vec.push(id.clone());
        }
    });
    iced::advanced::widget::operate(focus_and_select_all_operation(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::Tree;
    use iced::widget::{Id, column, text_input};
    use iced::{Event, Rectangle, Size};

    #[tokio::test]
    async fn test_focus_and_select_all_operation_selects_full_text_and_isolates_windows() {
        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        else {
            return;
        };

        let limits = layout::Limits::new(Size::ZERO, Size::new(800.0, 600.0));
        let viewport = Rectangle::with_size(Size::new(800.0, 600.0));

        fn build_win_a(url: &str) -> Element<'_, String> {
            column![
                text_input("URL", url)
                    .id(Id::new("url_win_a"))
                    .on_input(|s| format!("win_a_url:{s}")),
            ]
            .boxed()
        }
        fn build_win_b<'a>(url: &'a str, filter: &'a str) -> Element<'a, String> {
            column![
                text_input("URL", url)
                    .id(Id::new("url_win_b"))
                    .on_input(|s| format!("win_b_url:{s}")),
                text_input("Filter", filter)
                    .id(Id::new("filter_win_b"))
                    .on_input(|s| format!("win_b_filter:{s}")),
            ]
            .boxed()
        }

        let mut tree_a = Tree::empty();
        let mut tree_b = Tree::empty();

        {
            let mut el_a = build_win_a("https://boards.4chan.org/a/");
            tree_a.diff(&mut el_a);
            el_a.layout(&mut tree_a, &renderer, &limits);
            let size_a = tree_a.size;
            let mut op_a = focus_and_select_all_operation::<()>(Id::new("url_win_a"));
            el_a.operate(
                &mut tree_a,
                iced::advanced::Layout::new(size_a),
                &viewport,
                &renderer,
                &mut op_a,
            );
        }

        {
            let mut el_b = build_win_b("https://boards.4chan.org/g/", "thinkpad");
            tree_b.diff(&mut el_b);
            el_b.layout(&mut tree_b, &renderer, &limits);
            let size_b = tree_b.size;

            // Simulate multi-window broadcast of focusing url_win_b across both Window A and Window B:
            let mut op_b = focus_and_select_all_operation::<()>(Id::new("url_win_b"));
            let mut el_a = build_win_a("https://boards.4chan.org/a/");
            el_a.layout(&mut tree_a, &renderer, &limits);
            let size_a = tree_a.size;
            el_a.operate(
                &mut tree_a,
                iced::advanced::Layout::new(size_a),
                &viewport,
                &renderer,
                &mut op_b,
            );
            el_b.operate(
                &mut tree_b,
                iced::advanced::Layout::new(size_b),
                &viewport,
                &renderer,
                &mut op_b,
            );

            // Typing a single character 'x' in Window B replaces the entire selected URL rather than appending:
            let type_x = Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character("x".into()),
                modified_key: iced::keyboard::Key::Character("x".into()),
                physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyX),
                location: iced::keyboard::Location::Standard,
                modifiers: iced::keyboard::Modifiers::empty(),
                text: Some("x".into()),
                repeat: false,
            });
            let mut bus_b = iced::advanced::shell::Bus::new();
            let mut shell_b = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus_b,
            );
            el_b.update(
                &mut tree_b,
                &type_x,
                iced::advanced::Layout::new(size_b),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut shell_b,
                &viewport,
            );
            drop(shell_b);
            let msgs_b: Vec<String> = bus_b.into_iter().collect();
            assert_eq!(msgs_b, vec!["win_b_url:x".to_string()]);

            // Meanwhile Window A's focused URL input was NOT unfocused by Window B's operation:
            let mut bus_a = iced::advanced::shell::Bus::new();
            let mut shell_a = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus_a,
            );
            el_a.update(
                &mut tree_a,
                &type_x,
                iced::advanced::Layout::new(size_a),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut shell_a,
                &viewport,
            );
            drop(shell_a);
            let msgs_a: Vec<String> = bus_a.into_iter().collect();
            assert_eq!(msgs_a, vec!["win_a_url:x".to_string()]);
        }

        // Switching focus inside Window B from url_win_b to filter_win_b unfocuses url_win_b and selects all in filter_win_b:
        {
            let mut el_b = build_win_b("x", "thinkpad");
            tree_b.diff(&mut el_b);
            el_b.layout(&mut tree_b, &renderer, &limits);
            let size_b = tree_b.size;
            let mut op_filter = focus_and_select_all_operation::<()>(Id::new("filter_win_b"));
            el_b.operate(
                &mut tree_b,
                iced::advanced::Layout::new(size_b),
                &viewport,
                &renderer,
                &mut op_filter,
            );

            let type_z = Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character("z".into()),
                modified_key: iced::keyboard::Key::Character("z".into()),
                physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyZ),
                location: iced::keyboard::Location::Standard,
                modifiers: iced::keyboard::Modifiers::empty(),
                text: Some("z".into()),
                repeat: false,
            });
            let mut bus_b = iced::advanced::shell::Bus::new();
            let mut shell_b = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus_b,
            );
            el_b.update(
                &mut tree_b,
                &type_z,
                iced::advanced::Layout::new(size_b),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut shell_b,
                &viewport,
            );
            drop(shell_b);
            let msgs_b: Vec<String> = bus_b.into_iter().collect();
            assert_eq!(msgs_b, vec!["win_b_filter:z".to_string()]);
        }
    }
}
