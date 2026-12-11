//! Conversion between `egui::Key` / `egui::Modifiers` / `egui::Event` and domain `KeyPressInput`.

use scry_core::{DomainKey, DomainKeyCode, DomainNamedKey, KeyModifiers, KeyPressInput};
use egui::{Key, Modifiers};

/// Converts [`egui::Modifiers`] into toolkit-independent [`KeyModifiers`].
pub fn modifiers_from_egui(mods: Modifiers) -> KeyModifiers {
    KeyModifiers {
        ctrl: mods.ctrl || mods.command,
        alt: mods.alt,
        shift: mods.shift,
        logo: mods.mac_cmd,
    }
}

/// Maps an [`egui::Key`] + [`egui::Modifiers`] into a domain [`KeyPressInput`].
pub fn key_press_input_from_egui(key: Key, mods: Modifiers) -> KeyPressInput {
    let (dom_key, code) = match key {
        Key::A => (
            DomainKey::Character(if mods.shift { "A" } else { "a" }.to_string()),
            DomainKeyCode::KeyA,
        ),
        Key::B => (
            DomainKey::Character(if mods.shift { "B" } else { "b" }.to_string()),
            DomainKeyCode::KeyB,
        ),
        Key::C => (
            DomainKey::Character(if mods.shift { "C" } else { "c" }.to_string()),
            DomainKeyCode::KeyC,
        ),
        Key::D => (
            DomainKey::Character(if mods.shift { "D" } else { "d" }.to_string()),
            DomainKeyCode::KeyD,
        ),
        Key::E => (
            DomainKey::Character(if mods.shift { "E" } else { "e" }.to_string()),
            DomainKeyCode::KeyE,
        ),
        Key::F => (
            DomainKey::Character(if mods.shift { "F" } else { "f" }.to_string()),
            DomainKeyCode::KeyF,
        ),
        Key::G => (
            DomainKey::Character(if mods.shift { "G" } else { "g" }.to_string()),
            DomainKeyCode::KeyG,
        ),
        Key::H => (
            DomainKey::Character(if mods.shift { "H" } else { "h" }.to_string()),
            DomainKeyCode::KeyH,
        ),
        Key::I => (
            DomainKey::Character(if mods.shift { "I" } else { "i" }.to_string()),
            DomainKeyCode::KeyI,
        ),
        Key::J => (
            DomainKey::Character(if mods.shift { "J" } else { "j" }.to_string()),
            DomainKeyCode::KeyJ,
        ),
        Key::K => (
            DomainKey::Character(if mods.shift { "K" } else { "k" }.to_string()),
            DomainKeyCode::KeyK,
        ),
        Key::L => (
            DomainKey::Character(if mods.shift { "L" } else { "l" }.to_string()),
            DomainKeyCode::KeyL,
        ),
        Key::M => (
            DomainKey::Character(if mods.shift { "M" } else { "m" }.to_string()),
            DomainKeyCode::KeyM,
        ),
        Key::N => (
            DomainKey::Character(if mods.shift { "N" } else { "n" }.to_string()),
            DomainKeyCode::KeyN,
        ),
        Key::O => (
            DomainKey::Character(if mods.shift { "O" } else { "o" }.to_string()),
            DomainKeyCode::KeyO,
        ),
        Key::P => (
            DomainKey::Character(if mods.shift { "P" } else { "p" }.to_string()),
            DomainKeyCode::KeyP,
        ),
        Key::Q => (
            DomainKey::Character(if mods.shift { "Q" } else { "q" }.to_string()),
            DomainKeyCode::KeyQ,
        ),
        Key::R => (
            DomainKey::Character(if mods.shift { "R" } else { "r" }.to_string()),
            DomainKeyCode::KeyR,
        ),
        Key::S => (
            DomainKey::Character(if mods.shift { "S" } else { "s" }.to_string()),
            DomainKeyCode::KeyS,
        ),
        Key::T => (
            DomainKey::Character(if mods.shift { "T" } else { "t" }.to_string()),
            DomainKeyCode::KeyT,
        ),
        Key::U => (
            DomainKey::Character(if mods.shift { "U" } else { "u" }.to_string()),
            DomainKeyCode::KeyU,
        ),
        Key::V => (
            DomainKey::Character(if mods.shift { "V" } else { "v" }.to_string()),
            DomainKeyCode::KeyV,
        ),
        Key::W => (
            DomainKey::Character(if mods.shift { "W" } else { "w" }.to_string()),
            DomainKeyCode::KeyW,
        ),
        Key::X => (
            DomainKey::Character(if mods.shift { "X" } else { "x" }.to_string()),
            DomainKeyCode::KeyX,
        ),
        Key::Y => (
            DomainKey::Character(if mods.shift { "Y" } else { "y" }.to_string()),
            DomainKeyCode::KeyY,
        ),
        Key::Z => (
            DomainKey::Character(if mods.shift { "Z" } else { "z" }.to_string()),
            DomainKeyCode::KeyZ,
        ),
        Key::Num0 => (DomainKey::Character("0".to_string()), DomainKeyCode::Digit0),
        Key::Num1 => (DomainKey::Character("1".to_string()), DomainKeyCode::Digit1),
        Key::Num2 => (DomainKey::Character("2".to_string()), DomainKeyCode::Digit2),
        Key::Num3 => (DomainKey::Character("3".to_string()), DomainKeyCode::Digit3),
        Key::Num4 => (DomainKey::Character("4".to_string()), DomainKeyCode::Digit4),
        Key::Num5 => (DomainKey::Character("5".to_string()), DomainKeyCode::Digit5),
        Key::Num6 => (DomainKey::Character("6".to_string()), DomainKeyCode::Digit6),
        Key::Num7 => (DomainKey::Character("7".to_string()), DomainKeyCode::Digit7),
        Key::Num8 => (DomainKey::Character("8".to_string()), DomainKeyCode::Digit8),
        Key::Num9 => (DomainKey::Character("9".to_string()), DomainKeyCode::Digit9),
        Key::Slash => (
            DomainKey::Character(if mods.shift { "?" } else { "/" }.to_string()),
            DomainKeyCode::Slash,
        ),
        Key::Questionmark => (DomainKey::Character("?".to_string()), DomainKeyCode::Slash),
        Key::Comma => (
            DomainKey::Character(if mods.shift { "<" } else { "," }.to_string()),
            DomainKeyCode::Comma,
        ),
        Key::Period => (
            DomainKey::Character(if mods.shift { ">" } else { "." }.to_string()),
            DomainKeyCode::Period,
        ),
        Key::Minus => (DomainKey::Character("-".to_string()), DomainKeyCode::Minus),
        Key::Plus => (DomainKey::Character("+".to_string()), DomainKeyCode::Equal),
        Key::Equals => (DomainKey::Character("=".to_string()), DomainKeyCode::Equal),
        Key::OpenBracket => (
            DomainKey::Character(if mods.shift { "{" } else { "[" }.to_string()),
            DomainKeyCode::BracketLeft,
        ),
        Key::CloseBracket => (
            DomainKey::Character(if mods.shift { "}" } else { "]" }.to_string()),
            DomainKeyCode::BracketRight,
        ),
        Key::OpenCurlyBracket => (
            DomainKey::Character("{".to_string()),
            DomainKeyCode::BracketLeft,
        ),
        Key::CloseCurlyBracket => (
            DomainKey::Character("}".to_string()),
            DomainKeyCode::BracketRight,
        ),
        Key::Tab => (DomainKey::Named(DomainNamedKey::Tab), DomainKeyCode::Tab),
        Key::Escape => (
            DomainKey::Named(DomainNamedKey::Escape),
            DomainKeyCode::Escape,
        ),
        Key::Enter => (
            DomainKey::Named(DomainNamedKey::Enter),
            DomainKeyCode::Enter,
        ),
        Key::Space => (
            DomainKey::Named(DomainNamedKey::Space),
            DomainKeyCode::Space,
        ),
        Key::Backspace => (
            DomainKey::Named(DomainNamedKey::Backspace),
            DomainKeyCode::Backspace,
        ),
        Key::Delete => (
            DomainKey::Named(DomainNamedKey::Delete),
            DomainKeyCode::Delete,
        ),
        Key::ArrowUp => (
            DomainKey::Named(DomainNamedKey::ArrowUp),
            DomainKeyCode::ArrowUp,
        ),
        Key::ArrowDown => (
            DomainKey::Named(DomainNamedKey::ArrowDown),
            DomainKeyCode::ArrowDown,
        ),
        Key::ArrowLeft => (
            DomainKey::Named(DomainNamedKey::ArrowLeft),
            DomainKeyCode::ArrowLeft,
        ),
        Key::ArrowRight => (
            DomainKey::Named(DomainNamedKey::ArrowRight),
            DomainKeyCode::ArrowRight,
        ),
        Key::PageUp => (
            DomainKey::Named(DomainNamedKey::PageUp),
            DomainKeyCode::PageUp,
        ),
        Key::PageDown => (
            DomainKey::Named(DomainNamedKey::PageDown),
            DomainKeyCode::PageDown,
        ),
        Key::Home => (DomainKey::Named(DomainNamedKey::Home), DomainKeyCode::Home),
        Key::End => (DomainKey::Named(DomainNamedKey::End), DomainKeyCode::End),
        Key::F1 => (DomainKey::Named(DomainNamedKey::F1), DomainKeyCode::F1),
        Key::F2 => (DomainKey::Named(DomainNamedKey::F2), DomainKeyCode::F2),
        _ => (DomainKey::Unidentified, DomainKeyCode::Other),
    };

    KeyPressInput {
        key: dom_key,
        code,
        ctrl: mods.ctrl || mods.command,
        shift: mods.shift,
        alt: mods.alt,
        command: mods.mac_cmd,
    }
}

/// Requests focus on `widget_id` and selects all characters when it is a `TextEdit`.
pub fn focus_and_select_all_text_edit(ctx: &egui::Context, widget_id: egui::Id, char_len: usize) {
    ctx.memory_mut(|m| m.request_focus(widget_id));
    if let Some(mut state) = egui::TextEdit::load_state(ctx, widget_id) {
        let range = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(char_len),
        );
        state.cursor.set_char_range(Some(range));
        state.store(ctx, widget_id);
    }
}

/// Clears any focused widget in `ctx`.
pub fn unfocus_all(ctx: &egui::Context) {
    ctx.memory_mut(|m| {
        if let Some(focused) = m.focused() {
            m.surrender_focus(focused);
        }
    });
}
