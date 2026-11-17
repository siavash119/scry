use bough_core::{DomainKey, DomainKeyCode, DomainNamedKey, KeyPressInput};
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
