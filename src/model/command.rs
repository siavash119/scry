use crate::model::tab::TabId;
use dioxus::prelude::{Code, Key, Modifiers};
use serde::{Deserialize, Serialize};

/// High-level application commands triggered by user keybindings or menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppCommand {
    // Tab and Sidebar Management
    SelectNextTab,
    SelectPrevTab,
    NewTab,
    NewContainer,
    CloseActiveTab,
    ToggleSidebar,
    MoveTabUp,
    MoveTabDown,
    IncreaseIndent,
    DecreaseIndent,
    CollapseActiveTab,
    ExpandActiveTab,
    RenameActiveTab,

    // View-Specific Actions
    NavigateNext,
    NavigatePrev,
    NavigateTop,
    NavigateBottom,
    OpenSelected,
    ToggleImagesOnly,
    ToggleGallery,
    RefreshView,
    ToggleInlineExpand,
    ToggleAllInlineExpand,
    ExpandImage,
    ToggleVideoPlayback,
    ToggleVideoMute,
    NextPage,
    PrevPage,
    OpenSearch,
    FindNext,
    FindPrev,
    ToggleAutoUpdate,
    IncreaseFontSize,
    DecreaseFontSize,
    ResetFontSize,
    CloseOverlay,
}

/// A dispatched command tagged with a monotonic event ID and optional target_tab_id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEvent {
    pub id: u64,
    pub target_tab_id: Option<TabId>,
    pub command: AppCommand,
}

impl CommandEvent {
    pub fn new(id: u64, target_tab_id: Option<TabId>, command: AppCommand) -> Self {
        Self { id, target_tab_id, command }
    }
}

/// Translates raw keyboard events and modifier states into high-level application commands.
pub fn parse_key_command(
    key: &Key,
    code: &Code,
    modifiers: &Modifiers,
    is_input_focused: bool,
) -> Option<AppCommand> {
    let ctrl = modifiers.ctrl();
    let shift = modifiers.shift();
    let alt = modifiers.alt();

    let is_tab_key = *code == Code::Tab
        || *key == Key::Tab
        || matches!(key, Key::Character(s) if s.eq_ignore_ascii_case("tab") || s.eq_ignore_ascii_case("backtab") || s == "ISO_Left_Tab");

    if ctrl {
        // Ctrl+Tab / Ctrl+Shift+Tab: Tab cycling
        if is_tab_key {
            return if shift {
                Some(AppCommand::SelectPrevTab)
            } else {
                Some(AppCommand::SelectNextTab)
            };
        }

        match key {
            Key::Character(c) if c.eq_ignore_ascii_case("t") => {
                if shift {
                    Some(AppCommand::NewContainer)
                } else {
                    Some(AppCommand::NewTab)
                }
            }
            Key::Character(c) if c.eq_ignore_ascii_case("n") => Some(AppCommand::NewContainer),
            Key::Character(c) if c.eq_ignore_ascii_case("w") => Some(AppCommand::CloseActiveTab),
            Key::Character(c) if c.eq_ignore_ascii_case("b") => Some(AppCommand::ToggleSidebar),
            Key::Character(c) if c.eq_ignore_ascii_case("f") => Some(AppCommand::OpenSearch),
            Key::Character(c) if c == "=" || c == "+" => Some(AppCommand::IncreaseFontSize),
            Key::Character(c) if c == "-" || c == "_" => Some(AppCommand::DecreaseFontSize),
            Key::Character(c) if c == "0" => Some(AppCommand::ResetFontSize),
            Key::Character(c) if c == "]" => Some(AppCommand::IncreaseIndent),
            Key::Character(c) if c == "[" => Some(AppCommand::DecreaseIndent),
            Key::ArrowRight => Some(AppCommand::IncreaseIndent),
            Key::ArrowLeft => Some(AppCommand::DecreaseIndent),
            Key::ArrowUp if shift => Some(AppCommand::MoveTabUp),
            Key::ArrowDown if shift => Some(AppCommand::MoveTabDown),
            _ => match code {
                Code::Equal | Code::NumpadAdd => Some(AppCommand::IncreaseFontSize),
                Code::Minus | Code::NumpadSubtract => Some(AppCommand::DecreaseFontSize),
                Code::Digit0 | Code::Numpad0 => Some(AppCommand::ResetFontSize),
                _ => None,
            },
        }
    } else if alt {
        match key {
            Key::ArrowUp => Some(AppCommand::MoveTabUp),
            Key::ArrowDown => Some(AppCommand::MoveTabDown),
            Key::ArrowRight => Some(AppCommand::IncreaseIndent),
            Key::ArrowLeft => Some(AppCommand::DecreaseIndent),
            _ => None,
        }
    } else {
        // Global overlay dismissal works even in inputs
        if *key == Key::Escape {
            return Some(AppCommand::CloseOverlay);
        }

        // Single-key navigation shortcuts are ignored while typing inside text fields
        if is_input_focused {
            return None;
        }

        match key {
            // Arrow navigation for tabs in sidebar
            Key::F2 => Some(AppCommand::RenameActiveTab),
            Key::ArrowUp => Some(AppCommand::SelectPrevTab),
            Key::ArrowDown => Some(AppCommand::SelectNextTab),
            Key::ArrowLeft => Some(AppCommand::CollapseActiveTab),
            Key::ArrowRight => Some(AppCommand::ExpandActiveTab),

            // Vim navigation for posts & threads
            Key::Character(c) if c == "j" || c == "J" => Some(AppCommand::NavigateNext),
            Key::Character(c) if c == "k" || c == "K" => Some(AppCommand::NavigatePrev),
            Key::Character(c) if c == "g" => Some(AppCommand::NavigateTop),
            Key::Character(c) if c == "G" => Some(AppCommand::NavigateBottom),
            Key::Character(c) if c.eq_ignore_ascii_case("o") => Some(AppCommand::OpenSelected),
            Key::Enter => Some(AppCommand::OpenSelected),
            Key::Character(c) if c.eq_ignore_ascii_case("i") => Some(AppCommand::ToggleImagesOnly),
            Key::Character(c) if c.eq_ignore_ascii_case("v") => Some(AppCommand::ToggleGallery),
            Key::Character(c) if c.eq_ignore_ascii_case("r") => Some(AppCommand::RefreshView),
            Key::Character(c) if c == "e" => Some(AppCommand::ToggleInlineExpand),
            Key::Character(c) if c == "E" => Some(AppCommand::ToggleAllInlineExpand),
            Key::Character(c) if c.eq_ignore_ascii_case("x") => Some(AppCommand::ExpandImage),
            Key::Character(c) if c == " " || *code == Code::Space => Some(AppCommand::ToggleVideoPlayback),
            Key::Character(c) if c.eq_ignore_ascii_case("m") => Some(AppCommand::ToggleVideoMute),
            Key::Character(c) if (c == "/" || *code == Code::Slash) && !ctrl && !alt => Some(AppCommand::OpenSearch),
            _ if !ctrl && !alt && *code == Code::Slash => Some(AppCommand::OpenSearch),
            Key::Character(c)
                if (c == "N" || (shift && c.eq_ignore_ascii_case("n")))
                    || (shift && *code == Code::KeyN) =>
            {
                Some(AppCommand::FindPrev)
            }
            Key::Character(c) if !shift && !ctrl && !alt && (c == "n" || *code == Code::KeyN) => {
                Some(AppCommand::FindNext)
            }
            _ if shift && !ctrl && !alt && *code == Code::KeyN => Some(AppCommand::FindPrev),
            _ if !shift && !ctrl && !alt && *code == Code::KeyN => Some(AppCommand::FindNext),
            Key::Character(c) if c.eq_ignore_ascii_case("p") => Some(AppCommand::PrevPage),
            Key::Character(c) if !ctrl && !alt && (c.eq_ignore_ascii_case("u") || *code == Code::KeyU) => {
                Some(AppCommand::ToggleAutoUpdate)
            }
            _ if !shift && !ctrl && !alt && *code == Code::KeyU => Some(AppCommand::ToggleAutoUpdate),

            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ctrl_tab_and_shift_tab() {
        let mut ctrl_mod = Modifiers::CONTROL;
        let tab_key = Key::Tab;
        let tab_code = Code::Tab;

        assert_eq!(
            parse_key_command(&tab_key, &tab_code, &ctrl_mod, false),
            Some(AppCommand::SelectNextTab)
        );

        ctrl_mod |= Modifiers::SHIFT;
        assert_eq!(
            parse_key_command(&tab_key, &tab_code, &ctrl_mod, false),
            Some(AppCommand::SelectPrevTab)
        );

        // Also works with Backtab keysym
        let backtab_key = Key::Character("Backtab".to_string());
        assert_eq!(
            parse_key_command(&backtab_key, &tab_code, &ctrl_mod, false),
            Some(AppCommand::SelectPrevTab)
        );
    }

    #[test]
    fn test_parse_vim_keys_ignore_in_input() {
        let empty_mod = Modifiers::empty();
        let j_key = Key::Character("j".to_string());
        let code = Code::KeyJ;

        // Outside input: triggers NavigateNext
        assert_eq!(
            parse_key_command(&j_key, &code, &empty_mod, false),
            Some(AppCommand::NavigateNext)
        );

        // Inside input: ignored so user can type 'j'
        assert_eq!(
            parse_key_command(&j_key, &code, &empty_mod, true),
            None
        );
    }

    #[test]
    fn test_parse_ctrl_equals_minus_font_size() {
        let ctrl_mod = Modifiers::CONTROL;

        // Ctrl+= / Ctrl++ -> IncreaseFontSize
        let eq_key = Key::Character("=".to_string());
        assert_eq!(
            parse_key_command(&eq_key, &Code::Equal, &ctrl_mod, false),
            Some(AppCommand::IncreaseFontSize)
        );
        let plus_key = Key::Character("+".to_string());
        assert_eq!(
            parse_key_command(&plus_key, &Code::Equal, &ctrl_mod, false),
            Some(AppCommand::IncreaseFontSize)
        );
        assert_eq!(
            parse_key_command(&plus_key, &Code::NumpadAdd, &ctrl_mod, false),
            Some(AppCommand::IncreaseFontSize)
        );

        // Ctrl+- / Ctrl+_ -> DecreaseFontSize
        let minus_key = Key::Character("-".to_string());
        assert_eq!(
            parse_key_command(&minus_key, &Code::Minus, &ctrl_mod, false),
            Some(AppCommand::DecreaseFontSize)
        );
        let underscore_key = Key::Character("_".to_string());
        assert_eq!(
            parse_key_command(&underscore_key, &Code::Minus, &ctrl_mod, false),
            Some(AppCommand::DecreaseFontSize)
        );
        assert_eq!(
            parse_key_command(&minus_key, &Code::NumpadSubtract, &ctrl_mod, false),
            Some(AppCommand::DecreaseFontSize)
        );

        // Ctrl+0 -> ResetFontSize
        let zero_key = Key::Character("0".to_string());
        assert_eq!(
            parse_key_command(&zero_key, &Code::Digit0, &ctrl_mod, false),
            Some(AppCommand::ResetFontSize)
        );
    }

    #[test]
    fn test_escape_always_closes_overlay() {
        let empty_mod = Modifiers::empty();
        let esc = Key::Escape;
        let code = Code::Escape;

        assert_eq!(
            parse_key_command(&esc, &code, &empty_mod, false),
            Some(AppCommand::CloseOverlay)
        );
        assert_eq!(
            parse_key_command(&esc, &code, &empty_mod, true),
            Some(AppCommand::CloseOverlay)
        );
    }

    #[test]
    fn test_parse_open_selected_key_o_and_enter() {
        let empty_mod = Modifiers::empty();
        let o_key = Key::Character("o".to_string());
        let code_o = Code::KeyO;

        assert_eq!(
            parse_key_command(&o_key, &code_o, &empty_mod, false),
            Some(AppCommand::OpenSelected)
        );

        let enter_key = Key::Enter;
        let code_enter = Code::Enter;
        assert_eq!(
            parse_key_command(&enter_key, &code_enter, &empty_mod, false),
            Some(AppCommand::OpenSelected)
        );

        // Inside text input: 'o' is ignored for typing
        assert_eq!(
            parse_key_command(&o_key, &code_o, &empty_mod, true),
            None
        );
    }

    #[test]
    fn test_parse_toggle_auto_update_key_u() {
        let empty_mod = Modifiers::empty();
        let u_key = Key::Character("u".to_string());
        let code_u = Code::KeyU;

        assert_eq!(
            parse_key_command(&u_key, &code_u, &empty_mod, false),
            Some(AppCommand::ToggleAutoUpdate)
        );

        let cap_u_key = Key::Character("U".to_string());
        assert_eq!(
            parse_key_command(&cap_u_key, &code_u, &empty_mod, false),
            Some(AppCommand::ToggleAutoUpdate)
        );

        // Inside text input: 'u' is ignored for typing
        assert_eq!(
            parse_key_command(&u_key, &code_u, &empty_mod, true),
            None
        );
    }

    #[test]
    fn test_parse_toggle_inline_expand_key_e() {
        let empty_mod = Modifiers::empty();
        let e_key = Key::Character("e".to_string());
        let code_e = Code::KeyE;

        assert_eq!(
            parse_key_command(&e_key, &code_e, &empty_mod, false),
            Some(AppCommand::ToggleInlineExpand)
        );

        let cap_e_key = Key::Character("E".to_string());
        assert_eq!(
            parse_key_command(&cap_e_key, &code_e, &empty_mod, false),
            Some(AppCommand::ToggleAllInlineExpand)
        );

        let x_key = Key::Character("x".to_string());
        let code_x = Code::KeyX;

        assert_eq!(
            parse_key_command(&x_key, &code_x, &empty_mod, false),
            Some(AppCommand::ExpandImage)
        );
    }

    #[test]
    fn test_parse_video_controls() {
        let empty_mod = Modifiers::empty();
        let space_key = Key::Character(" ".to_string());
        let code_space = Code::Space;

        assert_eq!(
            parse_key_command(&space_key, &code_space, &empty_mod, false),
            Some(AppCommand::ToggleVideoPlayback)
        );

        let m_key = Key::Character("m".to_string());
        let code_m = Code::KeyM;

        assert_eq!(
            parse_key_command(&m_key, &code_m, &empty_mod, false),
            Some(AppCommand::ToggleVideoMute)
        );

        // Inside text inputs, space and 'm' must not trigger commands
        assert_eq!(
            parse_key_command(&space_key, &code_space, &empty_mod, true),
            None
        );
        assert_eq!(
            parse_key_command(&m_key, &code_m, &empty_mod, true),
            None
        );
    }

    #[test]
    fn test_parse_search_keybinds_slash_ctrl_f_n_and_capital_n() {
        let empty_mod = Modifiers::empty();
        let ctrl_mod = Modifiers::CONTROL;
        let shift_mod = Modifiers::SHIFT;

        // 1. Slash '/' opens search
        let slash_key = Key::Character("/".to_string());
        let code_slash = Code::Slash;
        assert_eq!(
            parse_key_command(&slash_key, &code_slash, &empty_mod, false),
            Some(AppCommand::OpenSearch)
        );

        // Slash ignored inside text input so user can type '/'
        assert_eq!(
            parse_key_command(&slash_key, &code_slash, &empty_mod, true),
            None
        );

        // 2. Ctrl+f opens search even if an input was focused
        let f_key = Key::Character("f".to_string());
        let code_f = Code::KeyF;
        assert_eq!(
            parse_key_command(&f_key, &code_f, &ctrl_mod, false),
            Some(AppCommand::OpenSearch)
        );
        assert_eq!(
            parse_key_command(&f_key, &code_f, &ctrl_mod, true),
            Some(AppCommand::OpenSearch)
        );

        // 3. 'n' goes to next search result
        let n_key = Key::Character("n".to_string());
        let code_n = Code::KeyN;
        assert_eq!(
            parse_key_command(&n_key, &code_n, &empty_mod, false),
            Some(AppCommand::FindNext)
        );

        // 4. 'N' (or Shift+n) goes to prev search result
        let cap_n_key = Key::Character("N".to_string());
        assert_eq!(
            parse_key_command(&cap_n_key, &code_n, &empty_mod, false),
            Some(AppCommand::FindPrev)
        );
        assert_eq!(
            parse_key_command(&n_key, &code_n, &shift_mod, false),
            Some(AppCommand::FindPrev)
        );
    }
}
