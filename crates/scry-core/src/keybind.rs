use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::Hash;

/// Fixed height of every non-stacked 3-track keybind capture row (`30.0`px).
pub const KEYBIND_ROW_HEIGHT: f32 = 30.0;

/// Fixed inner control height (`26.0`px) inside a `30.0`px keybind capture row.
pub const KEYBIND_CONTROL_HEIGHT: f32 = 26.0;

/// Fixed horizontal width (`220.0`px) of Track 2 (direct-type chord input / live capture readout).
pub const KEYBIND_TRACK2_WIDTH: f32 = 220.0;

/// Fixed horizontal width (`64.0`px) of Track 3 Slot A (`Record` / `✓ Save`).
pub const KEYBIND_TRACK3_RECORD_WIDTH: f32 = 64.0;

/// Fixed horizontal gap (`6.0`px) between Slot A and Slot B inside Track 3.
pub const KEYBIND_TRACK3_GAP: f32 = 6.0;

/// Fixed horizontal width (`54.0`px) of Track 3 Slot B (`Reset` / `Cancel` — permanent, never omitted).
pub const KEYBIND_TRACK3_RESET_WIDTH: f32 = 54.0;

/// Fixed total width (`124.0`px) of Track 3 (`64px + 6px + 54px`).
pub const KEYBIND_TRACK3_WIDTH: f32 =
    KEYBIND_TRACK3_RECORD_WIDTH + KEYBIND_TRACK3_GAP + KEYBIND_TRACK3_RESET_WIDTH;

/// Fixed horizontal gap (`8.0`px) between Track 1, Track 2, and Track 3.
pub const KEYBIND_TRACK_GAP: f32 = 8.0;

/// Locked header row height (`24.0`px) for settings cards so unmodified and modified headers never shift vertically.
pub const SETTINGS_CARD_HEADER_HEIGHT: f32 = 24.0;

/// Toolkit-independent representation of named non-character keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DomainNamedKey {
    Tab,
    Escape,
    Enter,
    Space,
    Backspace,
    Delete,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    PageUp,
    PageDown,
    Home,
    End,
    F1,
    F2,
    Other,
}

/// Toolkit-independent representation of a logical keyboard key.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DomainKey {
    Character(String),
    Named(DomainNamedKey),
    Unidentified,
}

/// Toolkit-independent representation of a physical keyboard key code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DomainKeyCode {
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadSubtract,
    Equal,
    Minus,
    BracketLeft,
    BracketRight,
    Slash,
    Comma,
    Period,
    Tab,
    Escape,
    Enter,
    Space,
    Backspace,
    Delete,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    PageUp,
    PageDown,
    Home,
    End,
    F1,
    F2,
    Other,
}

/// Toolkit-independent keyboard input snapshot decoupling domain models from GUI key types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPressInput {
    pub key: DomainKey,
    pub code: DomainKeyCode,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub command: bool,
}

impl KeyPressInput {
    pub fn new(key: DomainKey, code: DomainKeyCode) -> Self {
        Self {
            key,
            code,
            ctrl: false,
            shift: false,
            alt: false,
            command: false,
        }
    }

    pub fn char(ch: impl Into<String>, code: DomainKeyCode) -> Self {
        Self::new(DomainKey::Character(ch.into()), code)
    }

    pub fn named(named: DomainNamedKey, code: DomainKeyCode) -> Self {
        Self::new(DomainKey::Named(named), code)
    }

    pub fn with_ctrl(mut self) -> Self {
        self.ctrl = true;
        self
    }

    pub fn with_shift(mut self) -> Self {
        self.shift = true;
        self
    }

    pub fn with_alt(mut self) -> Self {
        self.alt = true;
        self
    }

    pub fn with_command(mut self) -> Self {
        self.command = true;
        self
    }

    pub fn has_ctrl_or_cmd(&self) -> bool {
        self.ctrl || self.command
    }

    pub fn modifiers(&self) -> KeyModifiers {
        KeyModifiers {
            ctrl: self.ctrl,
            alt: self.alt,
            shift: self.shift,
            logo: self.command,
        }
    }
}

/// Toolkit-independent active keyboard modifier snapshot (`Ctrl`, `Alt`, `Shift`, `Logo`/`Super`/`Command`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyModifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
}

impl KeyModifiers {
    pub const EMPTY: Self = Self {
        ctrl: false,
        alt: false,
        shift: false,
        logo: false,
    };

    pub fn empty() -> Self {
        Self::EMPTY
    }

    pub fn is_empty(self) -> bool {
        !self.ctrl && !self.alt && !self.shift && !self.logo
    }

    pub fn command(self) -> bool {
        self.ctrl || self.logo
    }
}

/// Normalized representation of a keyboard chord combination (e.g. `Ctrl+Shift+t`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeybindChord {
    pub key: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeybindChord {
    pub fn parse(s: &str) -> Option<Self> {
        let s_trimmed = s.trim();
        if s_trimmed.is_empty() {
            return None;
        }

        let (mods_part, key_part) = if s_trimmed.len() > 2 && s_trimmed.ends_with("++") {
            (&s_trimmed[..s_trimmed.len() - 2], "+")
        } else if s_trimmed == "+" {
            ("", "+")
        } else if let Some(last_plus) = s_trimmed.rfind('+') {
            (&s_trimmed[..last_plus], &s_trimmed[last_plus + 1..])
        } else {
            ("", s_trimmed)
        };

        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;

        if !mods_part.is_empty() {
            for m in mods_part.split('+') {
                match m.trim().to_lowercase().as_str() {
                    "ctrl" | "control" | "cmd" | "super" => ctrl = true,
                    "shift" => shift = true,
                    "alt" | "opt" | "option" => alt = true,
                    _ => return None,
                }
            }
        }

        let key_trim = key_part.trim();
        if key_trim.is_empty() {
            return None;
        }
        let mut chars = key_trim.chars();
        if let Some(ch) = chars.next()
            && chars.next().is_none()
            && (ch.is_ascii_uppercase() || matches!(ch, '}' | '{' | '<' | '>' | '?'))
            && !shift
        {
            shift = true;
        }

        let key_lower = key_trim.to_lowercase();
        let norm_key = match key_lower.as_str() {
            "esc" | "escape" => "escape",
            "up" | "arrowup" => "arrowup",
            "down" | "arrowdown" => "arrowdown",
            "left" | "arrowleft" => "arrowleft",
            "right" | "arrowright" => "arrowright",
            "pageup" | "pgup" => "pageup",
            "pagedown" | "pgdn" => "pagedown",
            "home" => "home",
            "end" => "end",
            "space" => "space",
            "enter" | "return" => "enter",
            "backspace" | "bs" => "backspace",
            "del" | "delete" => "delete",
            "tab" => "tab",
            "/" | "?" | "slash" => "/",
            "," | "<" | "comma" => ",",
            "." | ">" | "period" => ".",
            "minus" => "-",
            "equal" => "=",
            "]" | "}" | "bracketright" => "]",
            "[" | "{" | "bracketleft" => "[",
            "f1" | "f2" | "f3" | "f4" | "f5" | "f6" | "f7" | "f8" | "f9" | "f10" | "f11"
            | "f12" => key_lower.as_str(),
            other if other.chars().count() == 1 => other,
            _ => return None,
        };

        Some(Self {
            key: norm_key.to_string(),
            ctrl,
            shift,
            alt,
        })
    }
}

/// Trait implemented by command enums (such as [`ShellCommand`] or host app commands)
/// so they can be compiled into a [`CompiledKeybinds`] lookup table.
pub trait KeybindAction: Copy + Eq + Hash {
    fn from_action_name(name: &str) -> Option<Self>;
    fn default_keybinds() -> HashMap<String, Vec<String>>;
    fn close_overlay_action() -> Option<Self>;
    fn is_blocked_while_input_focused(&self, candidate: &KeybindChord) -> bool;
}

/// Returns `true` if `candidate` uses an unmodified key, text-navigation key, or standard
/// clipboard/undo shortcut (`Ctrl+a/c/x/v/z/y`) that must never be intercepted while a text
/// input or editor holds focus.
pub fn is_editing_chord_blocked_in_input(candidate: &KeybindChord) -> bool {
    if !candidate.ctrl && !candidate.alt {
        return true;
    }

    let k = candidate.key.as_str();
    if matches!(
        k,
        "arrowup"
            | "up"
            | "arrowdown"
            | "down"
            | "arrowleft"
            | "left"
            | "arrowright"
            | "right"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
            | "backspace"
            | "delete"
            | "space"
    ) {
        return true;
    }

    candidate.ctrl
        && !candidate.alt
        && !candidate.shift
        && matches!(k, "a" | "c" | "x" | "v" | "z" | "y")
}

/// Ordered sequence of one or more [`KeybindChord`]s (e.g. single-stroke `"Ctrl+t"` or multi-stroke `"g g"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeybindSequence {
    pub steps: Vec<KeybindChord>,
}

impl KeybindSequence {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let mut steps = Vec::new();
        for token in trimmed.split_whitespace() {
            steps.push(KeybindChord::parse(token)?);
        }
        if steps.is_empty() {
            None
        } else {
            Some(Self { steps })
        }
    }

    /// Formats this sequence in canonical storage casing (`Ctrl+...`, `Alt+...`).
    pub fn format_display(&self) -> String {
        self.format_display_for_platform(false)
    }

    /// Formats this sequence for UI display on the target platform:
    /// - On macOS (`is_macos == true`): renders `Ctrl+` as `Cmd+` and `Alt+` as `Opt+`,
    ///   except `Ctrl+Tab` / `Ctrl+Shift+Tab` remain `Ctrl+...` (since `Cmd+Tab` is the
    ///   macOS app switcher).
    /// - Elsewhere (`is_macos == false`): identical to [`Self::format_display`].
    pub fn format_display_for_platform(&self, is_macos: bool) -> String {
        self.steps
            .iter()
            .map(|c| c.format_display_for_platform(is_macos))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Formats this sequence for UI display on the current host OS.
    pub fn format_display_for_os(&self) -> String {
        self.format_display_for_platform(cfg!(target_os = "macos"))
    }

    /// Returns `true` if `self` and `other` are identical or one is a chord-prefix of the other.
    pub fn conflicts_with(&self, other: &Self) -> bool {
        let min_len = self.steps.len().min(other.steps.len());
        min_len > 0 && self.steps[..min_len] == other.steps[..min_len]
    }
}

impl KeybindChord {
    fn canonical_key_display(key: &str) -> &str {
        match key {
            "escape" => "Escape",
            "arrowup" => "ArrowUp",
            "arrowdown" => "ArrowDown",
            "arrowleft" => "ArrowLeft",
            "arrowright" => "ArrowRight",
            "pageup" => "PageUp",
            "pagedown" => "PageDown",
            "home" => "Home",
            "end" => "End",
            "space" => "Space",
            "enter" => "Enter",
            "backspace" => "Backspace",
            "delete" => "Delete",
            "tab" => "Tab",
            "f1" => "F1",
            "f2" => "F2",
            "f3" => "F3",
            "f4" => "F4",
            "f5" => "F5",
            "f6" => "F6",
            "f7" => "F7",
            "f8" => "F8",
            "f9" => "F9",
            "f10" => "F10",
            "f11" => "F11",
            "f12" => "F12",
            other => other,
        }
    }

    /// Formats this chord in canonical storage casing (`Ctrl+...`, `Alt+...`).
    pub fn format_display(&self) -> String {
        self.format_display_for_platform(false)
    }

    /// Formats this chord for UI display on the target platform (`Cmd+`/`Opt+` on macOS,
    /// keeping `Ctrl+Tab` / `Ctrl+Shift+Tab` as `Ctrl+...`).
    pub fn format_display_for_platform(&self, is_macos: bool) -> String {
        if !self.ctrl && !self.alt && self.shift {
            if self.key == "]" {
                return "}".to_string();
            }
            if self.key == "[" {
                return "{".to_string();
            }
            if self.key == "," {
                return "<".to_string();
            }
            if self.key == "." {
                return ">".to_string();
            }
            if self.key == "/" {
                return "?".to_string();
            }
            if self.key.len() == 1
                && self.key.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            {
                return self.key.to_ascii_uppercase();
            }
        }
        let mut parts = Vec::new();
        if self.ctrl {
            let keep_ctrl_on_macos = !self.alt && self.key == "tab";
            if is_macos && !keep_ctrl_on_macos {
                parts.push("Cmd".to_string());
            } else {
                parts.push("Ctrl".to_string());
            }
        }
        if self.alt {
            if is_macos {
                parts.push("Opt".to_string());
            } else {
                parts.push("Alt".to_string());
            }
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        parts.push(Self::canonical_key_display(&self.key).to_string());
        parts.join("+")
    }

    /// Formats this chord for UI display on the current host OS.
    pub fn format_display_for_os(&self) -> String {
        self.format_display_for_platform(cfg!(target_os = "macos"))
    }
}

/// Formats a raw keybind sequence string for UI display on the specified platform
/// (`Cmd+`/`Opt+` on macOS with `Ctrl+Tab`/`Ctrl+Shift+Tab` preserved; canonical elsewhere).
pub fn format_keybind_for_platform(raw: &str, is_macos: bool) -> String {
    KeybindSequence::parse(raw)
        .map(|seq| seq.format_display_for_platform(is_macos))
        .unwrap_or_else(|| raw.to_string())
}

/// Formats a raw keybind sequence string for UI display on the current host OS.
pub fn format_keybind_for_os(raw: &str) -> String {
    format_keybind_for_platform(raw, cfg!(target_os = "macos"))
}

/// Execution scope of a [`PluginKeybindSpec`] within the four-stage `ShellCore` key dispatcher.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeybindScope {
    #[default]
    Tab,
    /// Fires when the owning plugin has `panel_key` open in the focused window.
    Panel(String),
    /// Used on SharedKeybind composer panel specs (`submit_composer`, `paste_composer_clipboard`, `attach_composer_file`):
    /// fires when ANY plugin owns an open DockablePanel in the focused window, routed to the active-tab plugin's open panel
    /// (if it has one open) or else the last/first open panel in that window.
    AnyOpenPanel,
}

/// Remappable keybind action specification declared by a plugin or shared registry for unified Settings UI and sequence matching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PluginKeybindSpec {
    pub action_id: String,
    pub label: String,
    pub default_sequences: Vec<String>,
    pub allow_while_input_focused: bool,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub scope: KeybindScope,
}

impl PluginKeybindSpec {
    pub fn tab(
        action_id: impl Into<String>,
        label: impl Into<String>,
        default_sequences: impl IntoIterator<Item = impl Into<String>>,
        category: Option<impl Into<String>>,
    ) -> Self {
        let raw: Vec<String> = default_sequences.into_iter().map(Into::into).collect();
        Self {
            action_id: action_id.into(),
            label: label.into(),
            default_sequences: deduplicate_keybind_sequences(&raw),
            allow_while_input_focused: false,
            category: category.map(Into::into),
            scope: KeybindScope::Tab,
        }
    }

    pub fn allow_in_input(mut self, allow: bool) -> Self {
        self.allow_while_input_focused = allow;
        self
    }

    pub fn panel(
        panel_key: impl Into<String>,
        action_id: impl Into<String>,
        label: impl Into<String>,
        default_sequences: impl IntoIterator<Item = impl Into<String>>,
        allow_while_input_focused: bool,
        category: Option<impl Into<String>>,
    ) -> Self {
        let raw: Vec<String> = default_sequences.into_iter().map(Into::into).collect();
        Self {
            action_id: action_id.into(),
            label: label.into(),
            default_sequences: deduplicate_keybind_sequences(&raw),
            allow_while_input_focused,
            category: category.map(Into::into),
            scope: KeybindScope::Panel(panel_key.into()),
        }
    }

    pub fn any_panel(
        action_id: impl Into<String>,
        label: impl Into<String>,
        default_sequences: impl IntoIterator<Item = impl Into<String>>,
        allow_while_input_focused: bool,
        category: Option<impl Into<String>>,
    ) -> Self {
        let raw: Vec<String> = default_sequences.into_iter().map(Into::into).collect();
        Self {
            action_id: action_id.into(),
            label: label.into(),
            default_sequences: deduplicate_keybind_sequences(&raw),
            allow_while_input_focused,
            category: category.map(Into::into),
            scope: KeybindScope::AnyOpenPanel,
        }
    }
}

/// Parses each string via [`KeybindSequence::parse`], keeping only the first entry for each unique
/// [`KeybindSequence`] formatted in canonical display casing via [`KeybindSequence::format_display`].
pub fn deduplicate_keybind_sequences(raw: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(raw.len());
    for entry in raw {
        let trimmed = entry.trim();
        if let Some(parsed) = KeybindSequence::parse(trimmed) {
            let formatted = parsed.format_display();
            if seen.insert(parsed) {
                out.push(formatted);
            }
        }
    }
    out
}

/// Collision report when a plugin's leading chord overlaps a global [`ShellCommand`] leading chord.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindCollision {
    pub plugin_id: String,
    pub plugin_action_id: String,
    pub shell_command: ShellCommand,
    pub chord: KeybindChord,
}

/// Result of feeding a [`KeyPressInput`] into [`CompiledSequenceMap`], [`CompiledKeybinds`], or [`CompiledPluginKeybinds`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SequenceMatchOutcome<A = String> {
    None,
    PendingPrefix,
    Matched(A),
}

/// Strongly-typed dispatch scope owning a pending multi-chord prefix in [`KeySequenceState`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeySequenceScope {
    Shell,
    SharedStream,
    SharedPanel,
    UnifiedFeed,
    PluginTab(String),
    PluginPanel {
        plugin_id: String,
        panel_key: String,
        detached: bool,
    },
    DetachedSharedPanel(String),
    Custom(String),
}

impl KeySequenceScope {
    pub fn from_id(scope_id: &str) -> Self {
        match scope_id {
            "__shell__" => Self::Shell,
            "__shared_stream__" => Self::SharedStream,
            "__shared_panel__" => Self::SharedPanel,
            "__unified_feed__" => Self::UnifiedFeed,
            other => Self::Custom(other.to_string()),
        }
    }
}

/// Per-window or per-shell pending multi-key chord prefix buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeySequenceState {
    pub pending: Vec<KeybindChord>,
    pub scope: Option<KeySequenceScope>,
}

impl KeySequenceState {
    pub fn clear(&mut self) {
        self.pending.clear();
        self.scope = None;
    }

    pub fn matches_scope(&self, target: &KeySequenceScope) -> bool {
        self.scope.as_ref() == Some(target)
    }
}

/// Maximum numeric count prefix (`99_999`, 5 digits) to prevent overflow or runaway repetition.
pub const MAX_KEYBIND_COUNT_PREFIX: u32 = 99_999;

/// Vim-style numeric count prefix accumulator (e.g. `100G`, `15j`, `2e`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CountPrefix {
    value: Option<u32>,
}

impl CountPrefix {
    pub const fn is_empty(&self) -> bool {
        self.value.is_none()
    }

    pub const fn value(&self) -> Option<u32> {
        self.value
    }

    pub fn take(&mut self) -> Option<u32> {
        self.value.take()
    }

    pub fn clear(&mut self) {
        self.value = None;
    }

    /// Pushes a decimal digit (`0..=9`). Bare leading `0` is ignored and returns `false`.
    pub fn push_digit(&mut self, digit: u8) -> bool {
        if digit > 9 {
            return false;
        }
        if self.value.is_none() && digit == 0 {
            return false;
        }
        let next = self
            .value
            .unwrap_or(0)
            .saturating_mul(10)
            .saturating_add(u32::from(digit))
            .min(MAX_KEYBIND_COUNT_PREFIX);
        self.value = Some(next);
        true
    }

    /// Attempts to consume an unmodified ASCII digit keypress (`0`–`9`).
    /// Shifted or modified keys are never consumed; bare leading `0` is ignored.
    pub fn try_consume_key(&mut self, input: &KeyPressInput) -> bool {
        if input.ctrl || input.alt || input.command || input.shift {
            return false;
        }
        let digit = match &input.key {
            DomainKey::Character(s) if s.len() == 1 => {
                let b = s.as_bytes()[0];
                b.is_ascii_digit().then(|| b - b'0')
            }
            _ => match input.code {
                DomainKeyCode::Digit0 => Some(0),
                DomainKeyCode::Digit1 => Some(1),
                DomainKeyCode::Digit2 => Some(2),
                DomainKeyCode::Digit3 => Some(3),
                DomainKeyCode::Digit4 => Some(4),
                DomainKeyCode::Digit5 => Some(5),
                DomainKeyCode::Digit6 => Some(6),
                DomainKeyCode::Digit7 => Some(7),
                DomainKeyCode::Digit8 => Some(8),
                DomainKeyCode::Digit9 => Some(9),
                _ => None,
            },
        };
        match digit {
            Some(d) => self.push_digit(d),
            None => false,
        }
    }

    /// Formats the currently accumulated count for subtle HUD display.
    pub fn display_text(&self) -> Option<String> {
        self.value.map(|v| v.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CompiledSequenceEntry<A> {
    action_id: String,
    action: A,
    sequence: KeybindSequence,
    allow_while_input_focused: bool,
}

/// Unified multi-stroke [`KeybindSequence`] lookup and prefix-matching table shared by both
/// [`CompiledKeybinds`] (`ShellCommand`, `ChanCommand`) and [`CompiledPluginKeybinds`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledSequenceMap<A> {
    entries: Vec<CompiledSequenceEntry<A>>,
}

impl<A> Default for CompiledSequenceMap<A> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<A: Clone> CompiledSequenceMap<A> {
    /// Compiles `(action_id, action, default_sequences, allow_while_input_focused)` specs with
    /// `user_overrides`, automatically stripping any user-claimed sequences (or conflicting
    /// prefixes) from non-overridden factory default actions.
    pub fn compile_specs(
        specs: &[(String, A, Vec<String>, bool)],
        user_overrides: &HashMap<String, Vec<String>>,
    ) -> Self {
        let mut effective: HashMap<String, (A, Vec<String>, bool)> = HashMap::new();
        for (action_id, action, default_seqs, allow_in_input) in specs {
            effective.insert(
                action_id.clone(),
                (action.clone(), default_seqs.clone(), *allow_in_input),
            );
        }

        let overridden_seqs: Vec<KeybindSequence> = user_overrides
            .iter()
            .filter(|(action_id, _)| effective.contains_key(*action_id))
            .flat_map(|(_, list)| list.iter().filter_map(|s| KeybindSequence::parse(s)))
            .collect();

        for (action_id, (_, seqs, _)) in &mut effective {
            if !user_overrides.contains_key(action_id) {
                seqs.retain(|raw| {
                    KeybindSequence::parse(raw)
                        .map(|parsed| !overridden_seqs.iter().any(|c| c.conflicts_with(&parsed)))
                        .unwrap_or(true)
                });
            }
        }

        for (action_id, custom_seqs) in user_overrides {
            if let Some(( _, seqs, _)) = effective.get_mut(action_id) {
                *seqs = custom_seqs.clone();
            }
        }

        let mut sorted_keys: Vec<String> = effective.keys().cloned().collect();
        sorted_keys.sort();

        let mut entries = Vec::new();
        for action_id in sorted_keys {
            if let Some((action, raw_seqs, allow_while_input_focused)) = effective.remove(&action_id)
            {
                for raw in raw_seqs {
                    if let Some(sequence) = KeybindSequence::parse(&raw) {
                        entries.push(CompiledSequenceEntry {
                            action_id: action_id.clone(),
                            action: action.clone(),
                            sequence,
                            allow_while_input_focused,
                        });
                    }
                }
            }
        }

        Self { entries }
    }

    pub fn get_single(&self, chord: &KeybindChord) -> Option<&A> {
        self.entries
            .iter()
            .find(|e| e.sequence.steps.len() == 1 && &e.sequence.steps[0] == chord)
            .map(|e| &e.action)
    }

    pub fn leading_action(&self, chord: &KeybindChord) -> Option<&A> {
        self.entries
            .iter()
            .find(|e| e.sequence.steps.first() == Some(chord))
            .map(|e| &e.action)
    }

    fn step_candidates<F>(
        &self,
        prefix: &[KeybindChord],
        candidates: &[KeybindChord],
        is_input_focused: bool,
        is_blocked_when_focused: &F,
    ) -> Result<Option<A>, KeybindChord>
    where
        F: Fn(&A, &KeybindChord, bool) -> bool,
    {
        for cand in candidates {
            let mut exact_match: Option<A> = None;
            let mut has_longer_prefix = false;

            for entry in &self.entries {
                if is_input_focused
                    && is_blocked_when_focused(
                        &entry.action,
                        cand,
                        entry.allow_while_input_focused,
                    )
                {
                    continue;
                }
                let steps = &entry.sequence.steps;
                if steps.len() > prefix.len()
                    && steps[..prefix.len()] == *prefix
                    && &steps[prefix.len()] == cand
                {
                    if steps.len() == prefix.len() + 1 {
                        if exact_match.is_none() {
                            exact_match = Some(entry.action.clone());
                        }
                    } else {
                        has_longer_prefix = true;
                    }
                }
            }
            if has_longer_prefix {
                return Err(cand.clone());
            }
            if let Some(act) = exact_match {
                return Ok(Some(act));
            }
        }
        Ok(None)
    }

    pub fn match_input_with<F>(
        &self,
        scope_id: &str,
        input: &KeyPressInput,
        is_input_focused: bool,
        state: &mut KeySequenceState,
        is_blocked_when_focused: F,
    ) -> SequenceMatchOutcome<A>
    where
        F: Fn(&A, &KeybindChord, bool) -> bool,
    {
        self.match_input_scoped_with(
            &KeySequenceScope::from_id(scope_id),
            input,
            is_input_focused,
            state,
            is_blocked_when_focused,
        )
    }

    pub fn match_input_scoped_with<F>(
        &self,
        scope: &KeySequenceScope,
        input: &KeyPressInput,
        is_input_focused: bool,
        state: &mut KeySequenceState,
        is_blocked_when_focused: F,
    ) -> SequenceMatchOutcome<A>
    where
        F: Fn(&A, &KeybindChord, bool) -> bool,
    {
        if matches!(input.key, DomainKey::Named(DomainNamedKey::Escape))
            || input.code == DomainKeyCode::Escape
        {
            state.clear();
            return SequenceMatchOutcome::None;
        }

        if !state.matches_scope(scope) {
            state.clear();
        }

        let candidates = extract_candidate_chords(input);
        if candidates.is_empty() {
            return SequenceMatchOutcome::None;
        }

        if !state.pending.is_empty() {
            match self.step_candidates(
                &state.pending,
                &candidates,
                is_input_focused,
                &is_blocked_when_focused,
            ) {
                Ok(Some(act)) => {
                    state.clear();
                    return SequenceMatchOutcome::Matched(act);
                }
                Err(next_chord) => {
                    state.scope = Some(scope.clone());
                    state.pending.push(next_chord);
                    return SequenceMatchOutcome::PendingPrefix;
                }
                Ok(None) => {
                    state.clear();
                }
            }
        }

        match self.step_candidates(&[], &candidates, is_input_focused, &is_blocked_when_focused) {
            Ok(Some(act)) => {
                state.clear();
                SequenceMatchOutcome::Matched(act)
            }
            Err(first_chord) => {
                state.scope = Some(scope.clone());
                state.pending.push(first_chord);
                SequenceMatchOutcome::PendingPrefix
            }
            Ok(None) => SequenceMatchOutcome::None,
        }
    }
}

/// Pre-compiled sequence lookup table mapping single-stroke and multi-stroke [`KeybindSequence`]s
/// to actions `C`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledKeybinds<C: KeybindAction> {
    sequences: CompiledSequenceMap<C>,
}

impl<C: KeybindAction> Default for CompiledKeybinds<C> {
    fn default() -> Self {
        Self::from_overrides(&HashMap::new())
    }
}

impl<C: KeybindAction> CompiledKeybinds<C> {
    /// Compiles `user_overrides` layered over `defaults`, automatically stripping any
    /// user-claimed sequences from non-overridden default actions.
    pub fn compile_with_defaults(
        defaults: &HashMap<String, Vec<String>>,
        user_overrides: &HashMap<String, Vec<String>>,
    ) -> Self {
        let mut specs: Vec<(String, C, Vec<String>, bool)> = Vec::new();
        for (action_name, default_seqs) in defaults {
            if let Some(cmd) = C::from_action_name(action_name) {
                specs.push((action_name.clone(), cmd, default_seqs.clone(), true));
            }
        }
        for action_name in user_overrides.keys() {
            if !defaults.contains_key(action_name)
                && let Some(cmd) = C::from_action_name(action_name)
            {
                specs.push((action_name.clone(), cmd, Vec::new(), true));
            }
        }
        Self {
            sequences: CompiledSequenceMap::compile_specs(&specs, user_overrides),
        }
    }

    /// Compiles `user_overrides` layered over `C::default_keybinds()` without requiring callers
    /// to pre-merge defaults (preserving conflict stripping).
    pub fn from_overrides(user_overrides: &HashMap<String, Vec<String>>) -> Self {
        Self::compile_with_defaults(&C::default_keybinds(), user_overrides)
    }

    /// Alias for [`Self::from_overrides`].
    pub fn compile(user_overrides: &HashMap<String, Vec<String>>) -> Self {
        Self::from_overrides(user_overrides)
    }

    pub fn get(&self, chord: &KeybindChord) -> Option<C> {
        self.sequences.get_single(chord).copied()
    }

    pub fn leading_chord_command(&self, chord: &KeybindChord) -> Option<C> {
        self.sequences.leading_action(chord).copied()
    }

    pub fn sequences(&self) -> &CompiledSequenceMap<C> {
        &self.sequences
    }

    /// Feeds `input` into the multi-chord sequence matcher for action type `C`.
    pub fn match_input(
        &self,
        input: &KeyPressInput,
        is_input_focused: bool,
        state: &mut KeySequenceState,
    ) -> SequenceMatchOutcome<C> {
        if (matches!(input.key, DomainKey::Named(DomainNamedKey::Escape))
            || input.code == DomainKeyCode::Escape)
            && let Some(close_cmd) = C::close_overlay_action()
        {
            state.clear();
            return SequenceMatchOutcome::Matched(close_cmd);
        }
        self.sequences.match_input_scoped_with(
            &KeySequenceScope::Shell,
            input,
            is_input_focused,
            state,
            |cmd, cand, _| cmd.is_blocked_while_input_focused(cand),
        )
    }

    /// Evaluates a single key press statelessly (ignoring multi-chord prefixes).
    pub fn match_single(&self, input: &KeyPressInput, is_input_focused: bool) -> Option<C> {
        let mut state = KeySequenceState::default();
        match self.match_input(input, is_input_focused, &mut state) {
            SequenceMatchOutcome::Matched(cmd) => Some(cmd),
            SequenceMatchOutcome::PendingPrefix | SequenceMatchOutcome::None => None,
        }
    }
}

/// Compiles a raw string-to-chord-list map into a [`HashMap<KeybindChord, C>`] in deterministic key order.
pub fn compile_action_map<C: KeybindAction>(
    config: &HashMap<String, Vec<String>>,
) -> HashMap<KeybindChord, C> {
    let compiled = CompiledKeybinds::<C>::compile_with_defaults(&HashMap::new(), config);
    let mut map = HashMap::new();
    for entry in &compiled.sequences.entries {
        if entry.sequence.steps.len() == 1 {
            map.insert(entry.sequence.steps[0].clone(), entry.action);
        }
    }
    map
}

/// Compiled multi-key sequence table for a single plugin, backed by [`CompiledSequenceMap`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompiledPluginKeybinds {
    sequences: CompiledSequenceMap<String>,
}

impl CompiledPluginKeybinds {
    pub fn compile(
        specs: &[PluginKeybindSpec],
        user_overrides: &HashMap<String, Vec<String>>,
    ) -> Self {
        Self::compile_for_scope(specs, user_overrides, |_| true)
    }

    pub fn compile_for_scope(
        specs: &[PluginKeybindSpec],
        user_overrides: &HashMap<String, Vec<String>>,
        predicate: impl Fn(&KeybindScope) -> bool,
    ) -> Self {
        let mut full_entries: Vec<(String, String, Vec<String>, bool)> = specs
            .iter()
            .map(|s| {
                (
                    s.action_id.clone(),
                    s.action_id.clone(),
                    s.default_sequences.clone(),
                    s.allow_while_input_focused,
                )
            })
            .collect();
        for action_id in user_overrides.keys() {
            if !specs.iter().any(|s| &s.action_id == action_id) {
                full_entries.push((action_id.clone(), action_id.clone(), Vec::new(), false));
            }
        }
        let mut sequences = CompiledSequenceMap::compile_specs(&full_entries, user_overrides);
        sequences.entries.retain(|entry| {
            let scope = specs
                .iter()
                .find(|s| s.action_id == entry.action_id)
                .map_or(&KeybindScope::Tab, |s| &s.scope);
            predicate(scope)
        });
        Self { sequences }
    }

    pub fn is_empty(&self) -> bool {
        self.sequences.entries.is_empty()
    }

    pub fn match_input(
        &self,
        plugin_id: &str,
        input: &KeyPressInput,
        is_input_focused: bool,
        state: &mut KeySequenceState,
    ) -> SequenceMatchOutcome {
        self.match_input_scoped(
            &KeySequenceScope::from_id(plugin_id),
            input,
            is_input_focused,
            state,
        )
    }

    pub fn match_input_scoped(
        &self,
        scope: &KeySequenceScope,
        input: &KeyPressInput,
        is_input_focused: bool,
        state: &mut KeySequenceState,
    ) -> SequenceMatchOutcome {
        self.sequences.match_input_scoped_with(
            scope,
            input,
            is_input_focused,
            state,
            |_, cand, allow_while_input_focused| {
                !allow_while_input_focused || is_editing_chord_blocked_in_input(cand)
            },
        )
    }

    pub fn detect_shell_collisions(
        &self,
        plugin_id: &str,
        shell: &CompiledKeybinds<ShellCommand>,
    ) -> Vec<KeybindCollision> {
        let mut collisions = Vec::new();
        for entry in &self.sequences.entries {
            if let Some(first) = entry.sequence.steps.first()
                && let Some(shell_cmd) = shell.leading_chord_command(first)
            {
                collisions.push(KeybindCollision {
                    plugin_id: plugin_id.to_string(),
                    plugin_action_id: entry.action_id.clone(),
                    shell_command: shell_cmd,
                    chord: first.clone(),
                });
            }
        }
        collisions
    }
}

/// Scoped compilation of [`PluginKeybindSpec`]s splitting `KeybindScope::Tab`,
/// per-panel `KeybindScope::Panel(panel_key)`, and `KeybindScope::AnyOpenPanel`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompiledScopedKeybinds {
    pub tab_map: CompiledPluginKeybinds,
    pub panel_maps: HashMap<String, CompiledPluginKeybinds>,
    pub any_panel_map: CompiledPluginKeybinds,
}

impl CompiledScopedKeybinds {
    pub fn compile(
        specs: &[PluginKeybindSpec],
        user_overrides: &HashMap<String, Vec<String>>,
    ) -> Self {
        let tab_map = CompiledPluginKeybinds::compile_for_scope(specs, user_overrides, |s| {
            matches!(s, KeybindScope::Tab)
        });
        let any_panel_map = CompiledPluginKeybinds::compile_for_scope(specs, user_overrides, |s| {
            matches!(s, KeybindScope::AnyOpenPanel)
        });
        let mut panel_keys: Vec<String> = Vec::new();
        for spec in specs {
            if let KeybindScope::Panel(ref pkey) = spec.scope
                && !panel_keys.iter().any(|k| k == pkey)
            {
                panel_keys.push(pkey.clone());
            }
        }
        let mut panel_maps = HashMap::with_capacity(panel_keys.len());
        for pkey in panel_keys {
            let compiled = CompiledPluginKeybinds::compile_for_scope(specs, user_overrides, |s| {
                matches!(s, KeybindScope::Panel(k) if k == &pkey)
            });
            panel_maps.insert(pkey, compiled);
        }
        Self {
            tab_map,
            panel_maps,
            any_panel_map,
        }
    }
}

/// Extracts candidate [`KeybindChord`]s from an incoming [`KeyPressInput`], accounting for
/// logical character keys, uppercase/punctuation shift inference, and physical keycode fallbacks.
pub fn extract_candidate_chords(input: &KeyPressInput) -> Vec<KeybindChord> {
    let shift = input.shift;
    let alt = input.alt;
    let key = &input.key;
    let code = &input.code;
    let mut candidates = Vec::new();

    let is_tab = *code == DomainKeyCode::Tab
        || matches!(key, DomainKey::Named(DomainNamedKey::Tab))
        || matches!(key, DomainKey::Character(s) if s.eq_ignore_ascii_case("tab") || s.eq_ignore_ascii_case("backtab") || s == "ISO_Left_Tab");

    // Primary modifier accepts either `Ctrl` or `Cmd` (`input.has_ctrl_or_cmd()`), except for
    // `Tab` without `Alt` where `Cmd+Tab` / `Cmd+Shift+Tab` are reserved by macOS's app switcher
    // and tab cycling stays on physical `Ctrl`. Reject bare `Cmd+Tab` instead of stripping `Cmd`
    // into a plain `Tab` candidate.
    let keep_ctrl_on_macos = is_tab && !alt;
    if keep_ctrl_on_macos && input.command && !input.ctrl {
        return Vec::new();
    }
    let ctrl = if keep_ctrl_on_macos {
        input.ctrl
    } else {
        input.has_ctrl_or_cmd()
    };

    if is_tab {
        candidates.push(KeybindChord {
            key: "tab".to_string(),
            ctrl,
            shift,
            alt,
        });
        if matches!(key, DomainKey::Character(s) if s.eq_ignore_ascii_case("backtab") || s == "ISO_Left_Tab")
        {
            candidates.push(KeybindChord {
                key: "tab".to_string(),
                ctrl,
                shift: true,
                alt,
            });
        }
    }

    match key {
        DomainKey::Character(c) => {
            let ch = c.chars().next().unwrap_or(' ');
            if ch.is_ascii_uppercase() {
                candidates.push(KeybindChord {
                    key: c.to_lowercase(),
                    ctrl,
                    shift: true,
                    alt,
                });
            } else {
                candidates.push(KeybindChord {
                    key: c.to_lowercase(),
                    ctrl,
                    shift,
                    alt,
                });
            }

            if c == "+" || c == "=" {
                candidates.push(KeybindChord {
                    key: "+".to_string(),
                    ctrl,
                    shift,
                    alt,
                });
                candidates.push(KeybindChord {
                    key: "=".to_string(),
                    ctrl,
                    shift,
                    alt,
                });
            }
            if c == "-" || c == "_" {
                candidates.push(KeybindChord {
                    key: "-".to_string(),
                    ctrl,
                    shift,
                    alt,
                });
                candidates.push(KeybindChord {
                    key: "_".to_string(),
                    ctrl,
                    shift,
                    alt,
                });
            }
            if c == "]" || c == "\u{1d}" {
                candidates.push(KeybindChord {
                    key: "]".to_string(),
                    ctrl,
                    shift,
                    alt,
                });
            }
            if c == "}" {
                candidates.push(KeybindChord {
                    key: "]".to_string(),
                    ctrl,
                    shift: true,
                    alt,
                });
            }
            if c == "[" || c == "\u{1b}" {
                candidates.push(KeybindChord {
                    key: "[".to_string(),
                    ctrl,
                    shift,
                    alt,
                });
            }
            if c == "{" {
                candidates.push(KeybindChord {
                    key: "[".to_string(),
                    ctrl,
                    shift: true,
                    alt,
                });
            }
            if c == "<" {
                candidates.push(KeybindChord {
                    key: ",".to_string(),
                    ctrl,
                    shift: true,
                    alt,
                });
            }
            if c == ">" {
                candidates.push(KeybindChord {
                    key: ".".to_string(),
                    ctrl,
                    shift: true,
                    alt,
                });
            }
            if c == "?" {
                candidates.push(KeybindChord {
                    key: "/".to_string(),
                    ctrl,
                    shift: true,
                    alt,
                });
            }
        }
        DomainKey::Named(DomainNamedKey::Escape) => {
            candidates.push(KeybindChord {
                key: "escape".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::Enter) => {
            candidates.push(KeybindChord {
                key: "enter".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::Space) => {
            candidates.push(KeybindChord {
                key: "space".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::ArrowUp) => {
            candidates.push(KeybindChord {
                key: "arrowup".to_string(),
                ctrl,
                shift,
                alt,
            });
            candidates.push(KeybindChord {
                key: "up".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::ArrowDown) => {
            candidates.push(KeybindChord {
                key: "arrowdown".to_string(),
                ctrl,
                shift,
                alt,
            });
            candidates.push(KeybindChord {
                key: "down".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::ArrowLeft) => {
            candidates.push(KeybindChord {
                key: "arrowleft".to_string(),
                ctrl,
                shift,
                alt,
            });
            candidates.push(KeybindChord {
                key: "left".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::ArrowRight) => {
            candidates.push(KeybindChord {
                key: "arrowright".to_string(),
                ctrl,
                shift,
                alt,
            });
            candidates.push(KeybindChord {
                key: "right".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::PageUp) => {
            candidates.push(KeybindChord {
                key: "pageup".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::PageDown) => {
            candidates.push(KeybindChord {
                key: "pagedown".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::Home) => {
            candidates.push(KeybindChord {
                key: "home".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::End) => {
            candidates.push(KeybindChord {
                key: "end".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::F1) => {
            candidates.push(KeybindChord {
                key: "f1".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::F2) => {
            candidates.push(KeybindChord {
                key: "f2".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        DomainKey::Named(DomainNamedKey::Delete) => {
            candidates.push(KeybindChord {
                key: "delete".to_string(),
                ctrl,
                shift,
                alt,
            });
        }
        _ => {}
    }

    let code_key = match code {
        DomainKeyCode::KeyA => Some("a"),
        DomainKeyCode::KeyB => Some("b"),
        DomainKeyCode::KeyC => Some("c"),
        DomainKeyCode::KeyD => Some("d"),
        DomainKeyCode::KeyE => Some("e"),
        DomainKeyCode::KeyF => Some("f"),
        DomainKeyCode::KeyG => Some("g"),
        DomainKeyCode::KeyH => Some("h"),
        DomainKeyCode::KeyI => Some("i"),
        DomainKeyCode::KeyJ => Some("j"),
        DomainKeyCode::KeyK => Some("k"),
        DomainKeyCode::KeyL => Some("l"),
        DomainKeyCode::KeyM => Some("m"),
        DomainKeyCode::KeyN => Some("n"),
        DomainKeyCode::KeyO => Some("o"),
        DomainKeyCode::KeyP => Some("p"),
        DomainKeyCode::KeyQ => Some("q"),
        DomainKeyCode::KeyR => Some("r"),
        DomainKeyCode::KeyS => Some("s"),
        DomainKeyCode::KeyT => Some("t"),
        DomainKeyCode::KeyU => Some("u"),
        DomainKeyCode::KeyV => Some("v"),
        DomainKeyCode::KeyW => Some("w"),
        DomainKeyCode::KeyX => Some("x"),
        DomainKeyCode::KeyY => Some("y"),
        DomainKeyCode::KeyZ => Some("z"),
        DomainKeyCode::Digit0 | DomainKeyCode::Numpad0 => Some("0"),
        DomainKeyCode::Digit1 | DomainKeyCode::Numpad1 => Some("1"),
        DomainKeyCode::Digit2 | DomainKeyCode::Numpad2 => Some("2"),
        DomainKeyCode::Digit3 | DomainKeyCode::Numpad3 => Some("3"),
        DomainKeyCode::Digit4 | DomainKeyCode::Numpad4 => Some("4"),
        DomainKeyCode::Digit5 | DomainKeyCode::Numpad5 => Some("5"),
        DomainKeyCode::Digit6 | DomainKeyCode::Numpad6 => Some("6"),
        DomainKeyCode::Digit7 | DomainKeyCode::Numpad7 => Some("7"),
        DomainKeyCode::Digit8 | DomainKeyCode::Numpad8 => Some("8"),
        DomainKeyCode::Digit9 | DomainKeyCode::Numpad9 => Some("9"),
        DomainKeyCode::BracketRight => Some("]"),
        DomainKeyCode::BracketLeft => Some("["),
        DomainKeyCode::Slash => Some("/"),
        DomainKeyCode::Comma => Some(","),
        DomainKeyCode::Period => Some("."),
        DomainKeyCode::Tab => Some("tab"),
        DomainKeyCode::Escape => Some("escape"),
        DomainKeyCode::Enter => Some("enter"),
        DomainKeyCode::Space => Some("space"),
        DomainKeyCode::ArrowUp => Some("arrowup"),
        DomainKeyCode::ArrowDown => Some("arrowdown"),
        DomainKeyCode::ArrowLeft => Some("arrowleft"),
        DomainKeyCode::ArrowRight => Some("arrowright"),
        DomainKeyCode::PageUp => Some("pageup"),
        DomainKeyCode::PageDown => Some("pagedown"),
        DomainKeyCode::Home => Some("home"),
        DomainKeyCode::End => Some("end"),
        DomainKeyCode::F1 => Some("f1"),
        DomainKeyCode::F2 => Some("f2"),
        DomainKeyCode::Delete => Some("delete"),
        _ => None,
    };

    if let Some(ck) = code_key {
        let code_chord = KeybindChord {
            key: ck.to_string(),
            ctrl,
            shift,
            alt,
        };
        if !candidates.contains(&code_chord) {
            candidates.push(code_chord);
        }
    }

    if *code == DomainKeyCode::Equal || *code == DomainKeyCode::NumpadAdd {
        candidates.push(KeybindChord {
            key: "=".to_string(),
            ctrl,
            shift,
            alt,
        });
        candidates.push(KeybindChord {
            key: "+".to_string(),
            ctrl,
            shift,
            alt,
        });
    }
    if *code == DomainKeyCode::Minus || *code == DomainKeyCode::NumpadSubtract {
        candidates.push(KeybindChord {
            key: "-".to_string(),
            ctrl,
            shift,
            alt,
        });
        candidates.push(KeybindChord {
            key: "_".to_string(),
            ctrl,
            shift,
            alt,
        });
    }
    if *code == DomainKeyCode::BracketRight {
        candidates.push(KeybindChord {
            key: "]".to_string(),
            ctrl,
            shift,
            alt,
        });
    }
    if *code == DomainKeyCode::BracketLeft {
        candidates.push(KeybindChord {
            key: "[".to_string(),
            ctrl,
            shift,
            alt,
        });
    }
    if *code == DomainKeyCode::ArrowRight {
        candidates.push(KeybindChord {
            key: "arrowright".to_string(),
            ctrl,
            shift,
            alt,
        });
        candidates.push(KeybindChord {
            key: "right".to_string(),
            ctrl,
            shift,
            alt,
        });
    }
    if *code == DomainKeyCode::ArrowLeft {
        candidates.push(KeybindChord {
            key: "arrowleft".to_string(),
            ctrl,
            shift,
            alt,
        });
        candidates.push(KeybindChord {
            key: "left".to_string(),
            ctrl,
            shift,
            alt,
        });
    }
    if *code == DomainKeyCode::ArrowUp {
        candidates.push(KeybindChord {
            key: "arrowup".to_string(),
            ctrl,
            shift,
            alt,
        });
        candidates.push(KeybindChord {
            key: "up".to_string(),
            ctrl,
            shift,
            alt,
        });
    }
    if *code == DomainKeyCode::ArrowDown {
        candidates.push(KeybindChord {
            key: "arrowdown".to_string(),
            ctrl,
            shift,
            alt,
        });
        candidates.push(KeybindChord {
            key: "down".to_string(),
            ctrl,
            shift,
            alt,
        });
    }

    candidates
}

/// Translates a [`KeyPressInput`] into a single-stroke action `C` using a pre-compiled [`CompiledKeybinds<C>`].
pub fn parse_action_with_compiled<C: KeybindAction>(
    input: &KeyPressInput,
    is_input_focused: bool,
    compiled: &CompiledKeybinds<C>,
) -> Option<C> {
    compiled.match_single(input, is_input_focused)
}

/// Browser-shell-level keyboard commands built into [`BrowserShell`](crate) for Tree Style Tab
/// management, multi-window browsing, private windows/tabs, per-tab route history, and search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShellCommand {
    SelectNextTab,
    SelectPrevTab,
    TabJumpBack,
    TabJumpForward,
    SwitchLastActiveTab,
    SwitchParentTab,
    SwitchChildTab,
    SwitchPrevSiblingTab,
    SwitchNextSiblingTab,
    NewTab,
    NewPrivateTab,
    NewWindow,
    NewPrivateWindow,
    NewContainer,
    CloseActiveTab,
    CloseChildTabs,
    CloseSubtreeDeadTabs,
    CloseWindowDeadTabs,
    ReopenClosedTab,
    ReopenClosedWindow,
    MoveTabToNewWindow,
    ClearClosedHistory,
    ToggleSidebar,
    ToggleContextSidebar,
    ToggleMinimap,
    MoveTabUp,
    MoveTabDown,
    IncreaseIndent,
    DecreaseIndent,
    PromoteChildTabs,
    ToggleTabSelection,
    SelectNextTabExtend,
    SelectPrevTabExtend,
    SelectAllTabs,
    ClearTabSelection,
    CollapseActiveTab,
    ExpandActiveTab,
    RenameActiveTab,
    FocusUrlInput,
    NavigateBack,
    NavigateForward,
    OpenSearch,
    FindNext,
    FindPrev,
    IncreaseUiScale,
    DecreaseUiScale,
    ResetUiScale,
    OpenSettings,
    OpenArchive,
    OpenQuickSwitcher,
    SearchOpenTabs,
    EnterHintMode,
    ToggleKeybindHelp,
    ToggleBookmark,
    ToggleWatchTab,
    NextUnreadTab,
    QuitApplication,
    CloseOverlay,
}

impl ShellCommand {
    pub const ALL: &'static [Self] = &[
        Self::SelectNextTab,
        Self::SelectPrevTab,
        Self::TabJumpBack,
        Self::TabJumpForward,
        Self::SwitchLastActiveTab,
        Self::SwitchParentTab,
        Self::SwitchChildTab,
        Self::SwitchPrevSiblingTab,
        Self::SwitchNextSiblingTab,
        Self::NewTab,
        Self::NewPrivateTab,
        Self::NewWindow,
        Self::NewPrivateWindow,
        Self::NewContainer,
        Self::CloseActiveTab,
        Self::CloseChildTabs,
        Self::CloseSubtreeDeadTabs,
        Self::CloseWindowDeadTabs,
        Self::ReopenClosedTab,
        Self::ReopenClosedWindow,
        Self::MoveTabToNewWindow,
        Self::ClearClosedHistory,
        Self::ToggleSidebar,
        Self::ToggleContextSidebar,
        Self::ToggleMinimap,
        Self::MoveTabUp,
        Self::MoveTabDown,
        Self::IncreaseIndent,
        Self::DecreaseIndent,
        Self::PromoteChildTabs,
        Self::ToggleTabSelection,
        Self::SelectNextTabExtend,
        Self::SelectPrevTabExtend,
        Self::SelectAllTabs,
        Self::ClearTabSelection,
        Self::CollapseActiveTab,
        Self::ExpandActiveTab,
        Self::RenameActiveTab,
        Self::FocusUrlInput,
        Self::NavigateBack,
        Self::NavigateForward,
        Self::OpenSearch,
        Self::FindNext,
        Self::FindPrev,
        Self::IncreaseUiScale,
        Self::DecreaseUiScale,
        Self::ResetUiScale,
        Self::OpenSettings,
        Self::OpenArchive,
        Self::OpenQuickSwitcher,
        Self::SearchOpenTabs,
        Self::EnterHintMode,
        Self::ToggleKeybindHelp,
        Self::ToggleBookmark,
        Self::ToggleWatchTab,
        Self::NextUnreadTab,
        Self::QuitApplication,
        Self::CloseOverlay,
    ];

    pub fn action_name(self) -> &'static str {
        match self {
            Self::SelectNextTab => "select_next_tab",
            Self::SelectPrevTab => "select_prev_tab",
            Self::TabJumpBack => "tab_jump_back",
            Self::TabJumpForward => "tab_jump_forward",
            Self::SwitchLastActiveTab => "switch_last_active_tab",
            Self::SwitchParentTab => "switch_parent_tab",
            Self::SwitchChildTab => "switch_child_tab",
            Self::SwitchPrevSiblingTab => "switch_prev_sibling_tab",
            Self::SwitchNextSiblingTab => "switch_next_sibling_tab",
            Self::NewTab => "new_tab",
            Self::NewPrivateTab => "new_private_tab",
            Self::NewWindow => "new_window",
            Self::NewPrivateWindow => "new_private_window",
            Self::NewContainer => "new_container",
            Self::CloseActiveTab => "close_active_tab",
            Self::CloseChildTabs => "close_child_tabs",
            Self::CloseSubtreeDeadTabs => "close_subtree_dead_tabs",
            Self::CloseWindowDeadTabs => "close_window_dead_tabs",
            Self::ReopenClosedTab => "reopen_closed_tab",
            Self::ReopenClosedWindow => "reopen_closed_window",
            Self::MoveTabToNewWindow => "move_tab_to_new_window",
            Self::ClearClosedHistory => "clear_closed_history",
            Self::ToggleSidebar => "toggle_sidebar",
            Self::ToggleContextSidebar => "toggle_context_sidebar",
            Self::ToggleMinimap => "toggle_minimap",
            Self::MoveTabUp => "move_tab_up",
            Self::MoveTabDown => "move_tab_down",
            Self::IncreaseIndent => "increase_indent",
            Self::DecreaseIndent => "decrease_indent",
            Self::PromoteChildTabs => "promote_child_tabs",
            Self::ToggleTabSelection => "toggle_tab_selection",
            Self::SelectNextTabExtend => "select_next_tab_extend",
            Self::SelectPrevTabExtend => "select_prev_tab_extend",
            Self::SelectAllTabs => "select_all_tabs",
            Self::ClearTabSelection => "clear_tab_selection",
            Self::CollapseActiveTab => "collapse_active_tab",
            Self::ExpandActiveTab => "expand_active_tab",
            Self::RenameActiveTab => "rename_active_tab",
            Self::FocusUrlInput => "focus_url_input",
            Self::NavigateBack => "navigate_back",
            Self::NavigateForward => "navigate_forward",
            Self::OpenSearch => "open_search",
            Self::FindNext => "find_next",
            Self::FindPrev => "find_prev",
            Self::IncreaseUiScale => "increase_ui_scale",
            Self::DecreaseUiScale => "decrease_ui_scale",
            Self::ResetUiScale => "reset_ui_scale",
            Self::OpenSettings => "open_settings",
            Self::OpenArchive => "open_archive",
            Self::OpenQuickSwitcher => "open_quick_switcher",
            Self::SearchOpenTabs => "search_open_tabs",
            Self::EnterHintMode => "enter_hint_mode",
            Self::ToggleKeybindHelp => "toggle_keybind_help",
            Self::ToggleBookmark => "toggle_bookmark",
            Self::ToggleWatchTab => "toggle_watch_tab",
            Self::NextUnreadTab => "next_unread_tab",
            Self::QuitApplication => "quit_application",
            Self::CloseOverlay => "close_overlay",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::SelectNextTab => "Next Tab",
            Self::SelectPrevTab => "Previous Tab",
            Self::TabJumpBack => "Jump Back in Tab Jump List",
            Self::TabJumpForward => "Jump Forward in Tab Jump List",
            Self::SwitchLastActiveTab => "Switch to Last Active Tab",
            Self::SwitchParentTab => "Switch to Parent Tab",
            Self::SwitchChildTab => "Switch to Child Tab",
            Self::SwitchPrevSiblingTab => "Switch to Previous Sibling Tab",
            Self::SwitchNextSiblingTab => "Switch to Next Sibling Tab",
            Self::NewTab => "New Tab",
            Self::NewPrivateTab => "New Private Tab",
            Self::NewWindow => "New Window",
            Self::NewPrivateWindow => "New Private Window",
            Self::NewContainer => "New Container Tab",
            Self::CloseActiveTab => "Close Active Tab",
            Self::CloseChildTabs => "Close Child Tabs",
            Self::CloseSubtreeDeadTabs => "Close 404'd Threads in Subtree",
            Self::CloseWindowDeadTabs => "Close All 404'd Threads in Window",
            Self::ReopenClosedTab => "Reopen Closed Tab",
            Self::ReopenClosedWindow => "Reopen Closed Window",
            Self::MoveTabToNewWindow => "Move Tab Subtree to New Window",
            Self::ClearClosedHistory => "Clear Closed Tabs & Windows History",
            Self::ToggleSidebar => "Toggle Sidebar",
            Self::ToggleContextSidebar => "Toggle Info Sidebar",
            Self::ToggleMinimap => "Toggle Minimap",
            Self::MoveTabUp => "Move Tab Up",
            Self::MoveTabDown => "Move Tab Down",
            Self::IncreaseIndent => "Indent Tab (Make Child)",
            Self::DecreaseIndent => "Outdent Tab (Promote)",
            Self::PromoteChildTabs => "Promote All Children",
            Self::ToggleTabSelection => "Toggle Active Tab Selection",
            Self::SelectNextTabExtend => "Extend Tab Selection Down",
            Self::SelectPrevTabExtend => "Extend Tab Selection Up",
            Self::SelectAllTabs => "Select All Visible Tabs",
            Self::ClearTabSelection => "Clear Tab Selection",
            Self::CollapseActiveTab => "Collapse Tree Branch",
            Self::ExpandActiveTab => "Expand Tree Branch",
            Self::RenameActiveTab => "Rename Active Tab",
            Self::FocusUrlInput => "Focus URL Input",
            Self::NavigateBack => "Navigate Back in Tab History",
            Self::NavigateForward => "Navigate Forward in Tab History",
            Self::OpenSearch => "Open In-Page Search Bar",
            Self::FindNext => "Next Search Match",
            Self::FindPrev => "Previous Search Match",
            Self::IncreaseUiScale => "Increase UI & Font Scale",
            Self::DecreaseUiScale => "Decrease UI & Font Scale",
            Self::ResetUiScale => "Reset UI & Font Scale",
            Self::OpenSettings => "Open Settings",
            Self::OpenArchive => "Open Archive Explorer",
            Self::OpenQuickSwitcher => "Open Quick Switcher",
            Self::SearchOpenTabs => "Search Across Open Tabs",
            Self::EnterHintMode => "Enter Hint Mode",
            Self::ToggleKeybindHelp => "Toggle Keybind Cheat Sheet",
            Self::ToggleBookmark => "Bookmark / Unbookmark Active Tab",
            Self::ToggleWatchTab => "Watch / Unwatch Tab",
            Self::NextUnreadTab => "Jump to Next Unread / Highlighted Tab",
            Self::QuitApplication => "Quit Application",
            Self::CloseOverlay => "Close Overlay / Cancel",
        }
    }
}

/// Groups all 38 [`ShellCommand`] variants into 4 Title-Case categories for Settings UI headers.
pub fn shell_command_category(cmd: ShellCommand) -> &'static str {
    match cmd {
        ShellCommand::FocusUrlInput
        | ShellCommand::NavigateBack
        | ShellCommand::NavigateForward
        | ShellCommand::SelectNextTab
        | ShellCommand::SelectPrevTab
        | ShellCommand::TabJumpBack
        | ShellCommand::TabJumpForward
        | ShellCommand::SwitchLastActiveTab
        | ShellCommand::ReopenClosedTab
        | ShellCommand::ReopenClosedWindow
        | ShellCommand::ClearClosedHistory => "Navigation & History",
        ShellCommand::NewTab
        | ShellCommand::NewPrivateTab
        | ShellCommand::NewWindow
        | ShellCommand::NewPrivateWindow
        | ShellCommand::NewContainer
        | ShellCommand::CloseActiveTab
        | ShellCommand::CloseChildTabs
        | ShellCommand::CloseSubtreeDeadTabs
        | ShellCommand::CloseWindowDeadTabs
        | ShellCommand::MoveTabToNewWindow
        | ShellCommand::ToggleTabSelection
        | ShellCommand::SelectNextTabExtend
        | ShellCommand::SelectPrevTabExtend
        | ShellCommand::SelectAllTabs
        | ShellCommand::ClearTabSelection
        | ShellCommand::RenameActiveTab
        | ShellCommand::ToggleWatchTab
        | ShellCommand::QuitApplication => "Tabs & Windows",
        ShellCommand::SwitchParentTab
        | ShellCommand::SwitchChildTab
        | ShellCommand::SwitchPrevSiblingTab
        | ShellCommand::SwitchNextSiblingTab
        | ShellCommand::MoveTabUp
        | ShellCommand::MoveTabDown
        | ShellCommand::IncreaseIndent
        | ShellCommand::DecreaseIndent
        | ShellCommand::PromoteChildTabs
        | ShellCommand::CollapseActiveTab
        | ShellCommand::ExpandActiveTab => "Tree Structure",
        ShellCommand::OpenSearch
        | ShellCommand::FindNext
        | ShellCommand::FindPrev
        | ShellCommand::ToggleSidebar
        | ShellCommand::ToggleContextSidebar
        | ShellCommand::ToggleMinimap
        | ShellCommand::IncreaseUiScale
        | ShellCommand::DecreaseUiScale
        | ShellCommand::ResetUiScale
        | ShellCommand::OpenSettings
        | ShellCommand::OpenArchive
        | ShellCommand::OpenQuickSwitcher
        | ShellCommand::SearchOpenTabs
        | ShellCommand::EnterHintMode
        | ShellCommand::ToggleKeybindHelp
        | ShellCommand::ToggleBookmark
        | ShellCommand::NextUnreadTab
        | ShellCommand::CloseOverlay => "Search & Appearance",
    }
}

/// Default keybindings for standalone [`ShellCommand`] consumers.
pub fn default_shell_keybinds() -> HashMap<String, Vec<String>> {
    let mut m = HashMap::new();
    m.insert(
        "select_next_tab".to_string(),
        vec![
            "Ctrl+Tab".to_string(),
            "Ctrl+PageDown".to_string(),
            "Ctrl+Alt+j".to_string(),
        ],
    );
    m.insert(
        "select_prev_tab".to_string(),
        vec![
            "Ctrl+Shift+Tab".to_string(),
            "Ctrl+PageUp".to_string(),
            "Ctrl+Alt+k".to_string(),
        ],
    );
    m.insert(
        "tab_jump_back".to_string(),
        vec!["Ctrl+Shift+o".to_string()],
    );
    m.insert(
        "tab_jump_forward".to_string(),
        vec!["Ctrl+Shift+i".to_string()],
    );
    m.insert(
        "switch_last_active_tab".to_string(),
        vec!["Ctrl+6".to_string()],
    );
    m.insert(
        "switch_parent_tab".to_string(),
        vec![
            "Alt+p".to_string(),
            "Alt+h".to_string(),
            "Ctrl+1".to_string(),
        ],
    );
    m.insert(
        "switch_child_tab".to_string(),
        vec![
            "Alt+c".to_string(),
            "Alt+l".to_string(),
            "Ctrl+4".to_string(),
        ],
    );
    m.insert(
        "switch_prev_sibling_tab".to_string(),
        vec!["Alt+k".to_string(), "Ctrl+2".to_string()],
    );
    m.insert(
        "switch_next_sibling_tab".to_string(),
        vec!["Alt+j".to_string(), "Ctrl+3".to_string()],
    );
    m.insert("new_tab".to_string(), vec!["Ctrl+t".to_string()]);
    m.insert("new_private_tab".to_string(), vec!["Ctrl+Alt+t".to_string()]);
    m.insert("new_window".to_string(), vec!["Ctrl+n".to_string()]);
    m.insert(
        "new_private_window".to_string(),
        vec!["Ctrl+Alt+n".to_string()],
    );
    m.insert(
        "new_container".to_string(),
        vec!["Alt+t".to_string(), "Ctrl+Shift+g".to_string()],
    );
    m.insert(
        "close_active_tab".to_string(),
        vec!["Ctrl+w".to_string(), "x".to_string()],
    );
    m.insert(
        "close_child_tabs".to_string(),
        vec!["X".to_string(), "Ctrl+Alt+w".to_string()],
    );
    m.insert(
        "close_subtree_dead_tabs".to_string(),
        vec!["Alt+x".to_string()],
    );
    m.insert("close_window_dead_tabs".to_string(), Vec::new());
    m.insert(
        "reopen_closed_tab".to_string(),
        vec!["Ctrl+Shift+t".to_string()],
    );
    m.insert(
        "reopen_closed_window".to_string(),
        vec!["Ctrl+Shift+n".to_string()],
    );
    m.insert(
        "move_tab_to_new_window".to_string(),
        vec!["Ctrl+Shift+w".to_string(), "Alt+w".to_string()],
    );
    m.insert(
        "quit_application".to_string(),
        vec!["Ctrl+Shift+q".to_string()],
    );
    m.insert("clear_closed_history".to_string(), Vec::new());
    m.insert("toggle_sidebar".to_string(), vec!["Ctrl+b".to_string()]);
    m.insert(
        "toggle_context_sidebar".to_string(),
        vec!["Ctrl+Shift+b".to_string()],
    );
    m.insert(
        "toggle_minimap".to_string(),
        vec!["Alt+Shift+b".to_string()],
    );
    m.insert(
        "move_tab_up".to_string(),
        vec![
            "Alt+Shift+k".to_string(),
            "Ctrl+Shift+ArrowUp".to_string(),
            "Alt+ArrowUp".to_string(),
        ],
    );
    m.insert(
        "move_tab_down".to_string(),
        vec![
            "Alt+Shift+j".to_string(),
            "Ctrl+Shift+ArrowDown".to_string(),
            "Alt+ArrowDown".to_string(),
        ],
    );
    m.insert(
        "increase_indent".to_string(),
        vec![
            "Alt+Shift+l".to_string(),
            "Ctrl+]".to_string(),
            "Ctrl+ArrowRight".to_string(),
            "Alt+ArrowRight".to_string(),
        ],
    );
    m.insert(
        "decrease_indent".to_string(),
        vec![
            "Alt+Shift+h".to_string(),
            "Ctrl+[".to_string(),
            "Ctrl+ArrowLeft".to_string(),
            "Alt+ArrowLeft".to_string(),
        ],
    );
    m.insert(
        "promote_child_tabs".to_string(),
        vec!["Ctrl+Alt+[".to_string()],
    );
    m.insert(
        "toggle_tab_selection".to_string(),
        vec!["Ctrl+Alt+Shift+Space".to_string()],
    );
    m.insert(
        "select_next_tab_extend".to_string(),
        vec![
            "Ctrl+Alt+Shift+j".to_string(),
            "Ctrl+Shift+PageDown".to_string(),
        ],
    );
    m.insert(
        "select_prev_tab_extend".to_string(),
        vec![
            "Ctrl+Alt+Shift+k".to_string(),
            "Ctrl+Shift+PageUp".to_string(),
        ],
    );
    m.insert("select_all_tabs".to_string(), Vec::new());
    m.insert("clear_tab_selection".to_string(), Vec::new());
    m.insert(
        "collapse_active_tab".to_string(),
        vec!["Ctrl+Alt+h".to_string(), "ArrowLeft".to_string()],
    );
    m.insert(
        "expand_active_tab".to_string(),
        vec!["Ctrl+Alt+l".to_string(), "ArrowRight".to_string()],
    );
    m.insert("rename_active_tab".to_string(), vec!["F2".to_string()]);
    m.insert("focus_url_input".to_string(), vec!["Ctrl+l".to_string()]);
    m.insert("navigate_back".to_string(), vec!["Alt+[".to_string()]);
    m.insert("navigate_forward".to_string(), vec!["Alt+]".to_string()]);
    m.insert(
        "open_search".to_string(),
        vec!["/".to_string(), "Ctrl+Shift+f".to_string()],
    );
    m.insert("find_next".to_string(), vec!["n".to_string()]);
    m.insert("find_prev".to_string(), vec!["N".to_string()]);
    m.insert(
        "increase_ui_scale".to_string(),
        vec!["Ctrl+=".to_string(), "Ctrl++".to_string()],
    );
    m.insert(
        "decrease_ui_scale".to_string(),
        vec!["Ctrl+-".to_string(), "Ctrl+_".to_string()],
    );
    m.insert("reset_ui_scale".to_string(), vec!["Ctrl+0".to_string()]);
    m.insert("open_settings".to_string(), vec!["Ctrl+,".to_string()]);
    m.insert(
        "open_archive".to_string(),
        vec!["Ctrl+Shift+a".to_string()],
    );
    m.insert(
        "open_quick_switcher".to_string(),
        vec!["Ctrl+Shift+k".to_string()],
    );
    m.insert(
        "search_open_tabs".to_string(),
        vec!["Ctrl+Alt+f".to_string()],
    );
    m.insert(
        "enter_hint_mode".to_string(),
        vec!["Ctrl+Shift+u".to_string(), ";".to_string()],
    );
    m.insert(
        "toggle_keybind_help".to_string(),
        vec!["F1".to_string(), "?".to_string()],
    );
    m.insert(
        "toggle_bookmark".to_string(),
        vec!["Ctrl+Shift+d".to_string()],
    );
    m.insert(
        "toggle_watch_tab".to_string(),
        vec!["Ctrl+Alt+b".to_string()],
    );
    m.insert("next_unread_tab".to_string(), vec!["Ctrl+Alt+u".to_string()]);
    m.insert("close_overlay".to_string(), vec!["Escape".to_string()]);
    for seqs in m.values_mut() {
        *seqs = deduplicate_keybind_sequences(seqs);
    }
    m
}

// --- Canonical SharedKeybind (`ShellSettings::stream_keybinds`) Action Identifiers ---

pub const STREAM_ACTION_NEXT: &str = "stream_next";
pub const STREAM_ACTION_PREV: &str = "stream_prev";
pub const STREAM_ACTION_TOP: &str = "stream_top";
pub const STREAM_ACTION_BOTTOM: &str = "stream_bottom";
pub const STREAM_ACTION_ALIGN_TOP: &str = "stream_align_top";
pub const STREAM_ACTION_ALIGN_BOTTOM: &str = "stream_align_bottom";
pub const STREAM_ACTION_SCROLL_UP: &str = "stream_scroll_up";
pub const STREAM_ACTION_SCROLL_DOWN: &str = "stream_scroll_down";
pub const STREAM_ACTION_PAGE_UP: &str = "stream_page_up";
pub const STREAM_ACTION_PAGE_DOWN: &str = "stream_page_down";
pub const STREAM_ACTION_JUMP_BACK: &str = "stream_jump_back";
pub const STREAM_ACTION_JUMP_FORWARD: &str = "stream_jump_forward";

pub const STREAM_ACTION_TOGGLE_POST_NESTING: &str = "toggle_post_nesting";
pub const STREAM_ACTION_TOGGLE_ROOT_NESTING: &str = "toggle_root_nesting";
pub const STREAM_ACTION_NEXT_NESTED: &str = "navigate_next_nested";
pub const STREAM_ACTION_PREV_NESTED: &str = "navigate_prev_nested";
pub const STREAM_ACTION_CLOSE_NESTED: &str = "close_focused_nested_post";
pub const STREAM_ACTION_JUMP_TO_NESTED_POST: &str = "jump_to_focused_nested_post";
pub const STREAM_ACTION_NEST_PARENT: &str = "stream_nest_parent";
pub const STREAM_ACTION_NEST_CHILD: &str = "stream_nest_child";
pub const STREAM_ACTION_NEST_ROOT: &str = "stream_nest_root";
pub const STREAM_ACTION_NEST_EXPAND_SUBTREE: &str = "stream_nest_expand_subtree";

pub const STREAM_ACTION_ACTIVATE: &str = "stream_activate";
pub const STREAM_ACTION_OPEN_BACKGROUND: &str = "stream_open_background";
pub const STREAM_ACTION_OPEN_PRIVATE: &str = "stream_open_private";
pub const STREAM_ACTION_OPEN_PRIVATE_BACKGROUND: &str = "stream_open_private_background";
pub const STREAM_ACTION_TOGGLE_INLINE_EXPAND: &str = "toggle_inline_expand";
pub const STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND: &str = "toggle_post_attachments_expand";
pub const STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND: &str = "toggle_all_inline_expand";
pub const STREAM_ACTION_ZOOM_MEDIA: &str = "stream_zoom_media";
pub const STREAM_ACTION_OPEN_LIGHTBOX: &str = "stream_open_lightbox";
pub const STREAM_ACTION_PREV_ATTACHMENT: &str = "navigate_prev_attachment";
pub const STREAM_ACTION_NEXT_ATTACHMENT: &str = "navigate_next_attachment";
pub const STREAM_ACTION_OPEN_EXTERNAL_MEDIA: &str = "open_external_media";
pub const STREAM_ACTION_OPEN_IN_BROWSER: &str = "open_in_browser";
pub const STREAM_ACTION_REFRESH: &str = "refresh_stream";
pub const STREAM_ACTION_TOGGLE_AUTO_REFRESH: &str = "toggle_auto_refresh";
pub const STREAM_ACTION_TOGGLE_MEDIA_ONLY: &str = "toggle_media_only";
pub const STREAM_ACTION_TOGGLE_CATALOG: &str = "toggle_catalog";
pub const STREAM_ACTION_TOGGLE_CATALOG_NAVIGATION_MODE: &str = "toggle_catalog_navigation_mode";
pub const STREAM_ACTION_COPY_TEXT: &str = "copy_post_text";
pub const STREAM_ACTION_COPY_MEDIA: &str = "copy_post_media";
pub const STREAM_ACTION_COPY_URL: &str = "copy_post_url";
pub const STREAM_ACTION_FOCUS_FILTER: &str = "focus_filter_input";
pub const STREAM_ACTION_DELETE_POST: &str = "delete_focused_post";

pub const STREAM_ACTION_TOGGLE_SELECTION: &str = "toggle_stream_selection";
pub const STREAM_ACTION_CLEAR_SELECTION: &str = "clear_stream_selection";
pub const STREAM_ACTION_TOGGLE_SELECTED_ONLY: &str = "toggle_selected_only";
pub const STREAM_ACTION_SCREENSHOT_SELECTED: &str = "screenshot_selected";
pub const STREAM_ACTION_SCREENSHOT_STREAM: &str = "screenshot_stream";
pub const STREAM_ACTION_SCREENSHOT_SAVE_AS: &str = "screenshot_save_as";

pub const STREAM_ACTION_OPEN_COMPOSER: &str = "open_composer";
pub const STREAM_ACTION_REPLY_POST: &str = "reply_focused_post";
pub const STREAM_ACTION_SUBMIT_COMPOSER: &str = "submit_composer";
pub const STREAM_ACTION_PASTE_COMPOSER: &str = "paste_composer_clipboard";
pub const STREAM_ACTION_ATTACH_COMPOSER: &str = "attach_composer_file";

pub const STREAM_ACTION_TOGGLE_ARCHIVE_THREAD: &str = "toggle_archive_thread";
pub const STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA: &str = "archive_thread_full_media";
pub const STREAM_ACTION_SAVE_FOCUSED_MEDIA: &str = "save_focused_media";
pub const STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS: &str = "save_focused_media_as";
pub const STREAM_ACTION_OPEN_FILE_EXPLORER: &str = "open_file_explorer";

/// Typed enum covering all 59 canonical `SharedKeybind` (`ShellSettings::stream_keybinds`)
/// `STREAM_ACTION_*` identifiers, enabling exhaustive `match` dispatch across `UnifiedFeed`,
/// `ArchiveExplorer`, and stream-backed plugins (`ChanCore`, `XCore`, `RedditCore`, `RssCore`, `NotesCore`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharedStreamAction {
    // 1. Stream Navigation & Scrolling (12)
    Next,
    Prev,
    Top,
    Bottom,
    AlignTop,
    AlignBottom,
    ScrollUp,
    ScrollDown,
    PageUp,
    PageDown,
    JumpBack,
    JumpForward,

    // 2. Inline Reply Nesting (10)
    TogglePostNesting,
    ToggleRootNesting,
    NextNested,
    PrevNested,
    CloseNested,
    JumpToNestedPost,
    NestParent,
    NestChild,
    NestRoot,
    NestExpandSubtree,

    // 3. Media & Stream Actions (21)
    Activate,
    OpenBackground,
    OpenPrivate,
    OpenPrivateBackground,
    ToggleInlineExpand,
    TogglePostMediaExpand,
    ToggleAllMediaExpand,
    ZoomMedia,
    OpenLightbox,
    PrevAttachment,
    NextAttachment,
    OpenExternalMedia,
    OpenInBrowser,
    Refresh,
    ToggleAutoRefresh,
    ToggleMediaOnly,
    ToggleCatalog,
    ToggleCatalogNavigationMode,
    CopyText,
    CopyMedia,
    CopyUrl,
    FocusFilter,
    DeletePost,

    // 4. Screenshots & Selection (6)
    ToggleSelection,
    ClearSelection,
    ToggleSelectedOnly,
    ScreenshotSelected,
    ScreenshotStream,
    ScreenshotSaveAs,

    // 5. Composer & Replies (5)
    OpenComposer,
    ReplyPost,
    SubmitComposer,
    PasteComposer,
    AttachComposer,

    // 6. Archiving (5)
    ToggleArchiveThread,
    ArchiveThreadFullMedia,
    SaveFocusedMedia,
    SaveFocusedMediaAs,
    OpenFileExplorer,
}

impl SharedStreamAction {
    /// All 61 canonical `SharedKeybind` stream actions in registry order.
    pub const ALL: [Self; 61] = [
        Self::Next,
        Self::Prev,
        Self::Top,
        Self::Bottom,
        Self::AlignTop,
        Self::AlignBottom,
        Self::ScrollUp,
        Self::ScrollDown,
        Self::PageUp,
        Self::PageDown,
        Self::JumpBack,
        Self::JumpForward,
        Self::TogglePostNesting,
        Self::ToggleRootNesting,
        Self::NextNested,
        Self::PrevNested,
        Self::CloseNested,
        Self::JumpToNestedPost,
        Self::NestParent,
        Self::NestChild,
        Self::NestRoot,
        Self::NestExpandSubtree,
        Self::Activate,
        Self::OpenBackground,
        Self::OpenPrivate,
        Self::OpenPrivateBackground,
        Self::ToggleInlineExpand,
        Self::TogglePostMediaExpand,
        Self::ToggleAllMediaExpand,
        Self::ZoomMedia,
        Self::OpenLightbox,
        Self::PrevAttachment,
        Self::NextAttachment,
        Self::OpenExternalMedia,
        Self::OpenInBrowser,
        Self::Refresh,
        Self::ToggleAutoRefresh,
        Self::ToggleMediaOnly,
        Self::ToggleCatalog,
        Self::ToggleCatalogNavigationMode,
        Self::CopyText,
        Self::CopyMedia,
        Self::CopyUrl,
        Self::FocusFilter,
        Self::DeletePost,
        Self::ToggleSelection,
        Self::ClearSelection,
        Self::ToggleSelectedOnly,
        Self::ScreenshotSelected,
        Self::ScreenshotStream,
        Self::ScreenshotSaveAs,
        Self::OpenComposer,
        Self::ReplyPost,
        Self::SubmitComposer,
        Self::PasteComposer,
        Self::AttachComposer,
        Self::ToggleArchiveThread,
        Self::ArchiveThreadFullMedia,
        Self::SaveFocusedMedia,
        Self::SaveFocusedMediaAs,
        Self::OpenFileExplorer,
    ];

    /// Parses a canonical `STREAM_ACTION_*` string identifier into a [`SharedStreamAction`].
    pub fn from_action_id(action_id: &str) -> Option<Self> {
        match action_id {
            STREAM_ACTION_NEXT => Some(Self::Next),
            STREAM_ACTION_PREV => Some(Self::Prev),
            STREAM_ACTION_TOP => Some(Self::Top),
            STREAM_ACTION_BOTTOM => Some(Self::Bottom),
            STREAM_ACTION_ALIGN_TOP => Some(Self::AlignTop),
            STREAM_ACTION_ALIGN_BOTTOM => Some(Self::AlignBottom),
            STREAM_ACTION_SCROLL_UP => Some(Self::ScrollUp),
            STREAM_ACTION_SCROLL_DOWN => Some(Self::ScrollDown),
            STREAM_ACTION_PAGE_UP => Some(Self::PageUp),
            STREAM_ACTION_PAGE_DOWN => Some(Self::PageDown),
            STREAM_ACTION_JUMP_BACK => Some(Self::JumpBack),
            STREAM_ACTION_JUMP_FORWARD => Some(Self::JumpForward),
            STREAM_ACTION_TOGGLE_POST_NESTING => Some(Self::TogglePostNesting),
            STREAM_ACTION_TOGGLE_ROOT_NESTING => Some(Self::ToggleRootNesting),
            STREAM_ACTION_NEXT_NESTED => Some(Self::NextNested),
            STREAM_ACTION_PREV_NESTED => Some(Self::PrevNested),
            STREAM_ACTION_CLOSE_NESTED => Some(Self::CloseNested),
            STREAM_ACTION_JUMP_TO_NESTED_POST => Some(Self::JumpToNestedPost),
            STREAM_ACTION_NEST_PARENT => Some(Self::NestParent),
            STREAM_ACTION_NEST_CHILD => Some(Self::NestChild),
            STREAM_ACTION_NEST_ROOT => Some(Self::NestRoot),
            STREAM_ACTION_NEST_EXPAND_SUBTREE => Some(Self::NestExpandSubtree),
            STREAM_ACTION_ACTIVATE => Some(Self::Activate),
            STREAM_ACTION_OPEN_BACKGROUND => Some(Self::OpenBackground),
            STREAM_ACTION_OPEN_PRIVATE => Some(Self::OpenPrivate),
            STREAM_ACTION_OPEN_PRIVATE_BACKGROUND => Some(Self::OpenPrivateBackground),
            STREAM_ACTION_TOGGLE_INLINE_EXPAND => Some(Self::ToggleInlineExpand),
            STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND => Some(Self::TogglePostMediaExpand),
            STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND => Some(Self::ToggleAllMediaExpand),
            STREAM_ACTION_ZOOM_MEDIA => Some(Self::ZoomMedia),
            STREAM_ACTION_OPEN_LIGHTBOX => Some(Self::OpenLightbox),
            STREAM_ACTION_PREV_ATTACHMENT => Some(Self::PrevAttachment),
            STREAM_ACTION_NEXT_ATTACHMENT => Some(Self::NextAttachment),
            STREAM_ACTION_OPEN_EXTERNAL_MEDIA => Some(Self::OpenExternalMedia),
            STREAM_ACTION_OPEN_IN_BROWSER => Some(Self::OpenInBrowser),
            STREAM_ACTION_REFRESH => Some(Self::Refresh),
            STREAM_ACTION_TOGGLE_AUTO_REFRESH => Some(Self::ToggleAutoRefresh),
            STREAM_ACTION_TOGGLE_MEDIA_ONLY => Some(Self::ToggleMediaOnly),
            STREAM_ACTION_TOGGLE_CATALOG => Some(Self::ToggleCatalog),
            STREAM_ACTION_TOGGLE_CATALOG_NAVIGATION_MODE => Some(Self::ToggleCatalogNavigationMode),
            STREAM_ACTION_COPY_TEXT => Some(Self::CopyText),
            STREAM_ACTION_COPY_MEDIA => Some(Self::CopyMedia),
            STREAM_ACTION_COPY_URL => Some(Self::CopyUrl),
            STREAM_ACTION_FOCUS_FILTER => Some(Self::FocusFilter),
            STREAM_ACTION_DELETE_POST => Some(Self::DeletePost),
            STREAM_ACTION_TOGGLE_SELECTION => Some(Self::ToggleSelection),
            STREAM_ACTION_CLEAR_SELECTION => Some(Self::ClearSelection),
            STREAM_ACTION_TOGGLE_SELECTED_ONLY => Some(Self::ToggleSelectedOnly),
            STREAM_ACTION_SCREENSHOT_SELECTED => Some(Self::ScreenshotSelected),
            STREAM_ACTION_SCREENSHOT_STREAM => Some(Self::ScreenshotStream),
            STREAM_ACTION_SCREENSHOT_SAVE_AS => Some(Self::ScreenshotSaveAs),
            STREAM_ACTION_OPEN_COMPOSER => Some(Self::OpenComposer),
            STREAM_ACTION_REPLY_POST => Some(Self::ReplyPost),
            STREAM_ACTION_SUBMIT_COMPOSER => Some(Self::SubmitComposer),
            STREAM_ACTION_PASTE_COMPOSER => Some(Self::PasteComposer),
            STREAM_ACTION_ATTACH_COMPOSER => Some(Self::AttachComposer),
            STREAM_ACTION_TOGGLE_ARCHIVE_THREAD => Some(Self::ToggleArchiveThread),
            STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA => Some(Self::ArchiveThreadFullMedia),
            STREAM_ACTION_SAVE_FOCUSED_MEDIA => Some(Self::SaveFocusedMedia),
            STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS => Some(Self::SaveFocusedMediaAs),
            STREAM_ACTION_OPEN_FILE_EXPLORER => Some(Self::OpenFileExplorer),
            _ => None,
        }
    }

    /// Returns the canonical `STREAM_ACTION_*` string identifier for this action.
    pub const fn as_action_id(self) -> &'static str {
        match self {
            Self::Next => STREAM_ACTION_NEXT,
            Self::Prev => STREAM_ACTION_PREV,
            Self::Top => STREAM_ACTION_TOP,
            Self::Bottom => STREAM_ACTION_BOTTOM,
            Self::AlignTop => STREAM_ACTION_ALIGN_TOP,
            Self::AlignBottom => STREAM_ACTION_ALIGN_BOTTOM,
            Self::ScrollUp => STREAM_ACTION_SCROLL_UP,
            Self::ScrollDown => STREAM_ACTION_SCROLL_DOWN,
            Self::PageUp => STREAM_ACTION_PAGE_UP,
            Self::PageDown => STREAM_ACTION_PAGE_DOWN,
            Self::JumpBack => STREAM_ACTION_JUMP_BACK,
            Self::JumpForward => STREAM_ACTION_JUMP_FORWARD,
            Self::TogglePostNesting => STREAM_ACTION_TOGGLE_POST_NESTING,
            Self::ToggleRootNesting => STREAM_ACTION_TOGGLE_ROOT_NESTING,
            Self::NextNested => STREAM_ACTION_NEXT_NESTED,
            Self::PrevNested => STREAM_ACTION_PREV_NESTED,
            Self::CloseNested => STREAM_ACTION_CLOSE_NESTED,
            Self::JumpToNestedPost => STREAM_ACTION_JUMP_TO_NESTED_POST,
            Self::NestParent => STREAM_ACTION_NEST_PARENT,
            Self::NestChild => STREAM_ACTION_NEST_CHILD,
            Self::NestRoot => STREAM_ACTION_NEST_ROOT,
            Self::NestExpandSubtree => STREAM_ACTION_NEST_EXPAND_SUBTREE,
            Self::Activate => STREAM_ACTION_ACTIVATE,
            Self::OpenBackground => STREAM_ACTION_OPEN_BACKGROUND,
            Self::OpenPrivate => STREAM_ACTION_OPEN_PRIVATE,
            Self::OpenPrivateBackground => STREAM_ACTION_OPEN_PRIVATE_BACKGROUND,
            Self::ToggleInlineExpand => STREAM_ACTION_TOGGLE_INLINE_EXPAND,
            Self::TogglePostMediaExpand => STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND,
            Self::ToggleAllMediaExpand => STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
            Self::ZoomMedia => STREAM_ACTION_ZOOM_MEDIA,
            Self::OpenLightbox => STREAM_ACTION_OPEN_LIGHTBOX,
            Self::PrevAttachment => STREAM_ACTION_PREV_ATTACHMENT,
            Self::NextAttachment => STREAM_ACTION_NEXT_ATTACHMENT,
            Self::OpenExternalMedia => STREAM_ACTION_OPEN_EXTERNAL_MEDIA,
            Self::OpenInBrowser => STREAM_ACTION_OPEN_IN_BROWSER,
            Self::Refresh => STREAM_ACTION_REFRESH,
            Self::ToggleAutoRefresh => STREAM_ACTION_TOGGLE_AUTO_REFRESH,
            Self::ToggleMediaOnly => STREAM_ACTION_TOGGLE_MEDIA_ONLY,
            Self::ToggleCatalog => STREAM_ACTION_TOGGLE_CATALOG,
            Self::ToggleCatalogNavigationMode => STREAM_ACTION_TOGGLE_CATALOG_NAVIGATION_MODE,
            Self::CopyText => STREAM_ACTION_COPY_TEXT,
            Self::CopyMedia => STREAM_ACTION_COPY_MEDIA,
            Self::CopyUrl => STREAM_ACTION_COPY_URL,
            Self::FocusFilter => STREAM_ACTION_FOCUS_FILTER,
            Self::DeletePost => STREAM_ACTION_DELETE_POST,
            Self::ToggleSelection => STREAM_ACTION_TOGGLE_SELECTION,
            Self::ClearSelection => STREAM_ACTION_CLEAR_SELECTION,
            Self::ToggleSelectedOnly => STREAM_ACTION_TOGGLE_SELECTED_ONLY,
            Self::ScreenshotSelected => STREAM_ACTION_SCREENSHOT_SELECTED,
            Self::ScreenshotStream => STREAM_ACTION_SCREENSHOT_STREAM,
            Self::ScreenshotSaveAs => STREAM_ACTION_SCREENSHOT_SAVE_AS,
            Self::OpenComposer => STREAM_ACTION_OPEN_COMPOSER,
            Self::ReplyPost => STREAM_ACTION_REPLY_POST,
            Self::SubmitComposer => STREAM_ACTION_SUBMIT_COMPOSER,
            Self::PasteComposer => STREAM_ACTION_PASTE_COMPOSER,
            Self::AttachComposer => STREAM_ACTION_ATTACH_COMPOSER,
            Self::ToggleArchiveThread => STREAM_ACTION_TOGGLE_ARCHIVE_THREAD,
            Self::ArchiveThreadFullMedia => STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA,
            Self::SaveFocusedMedia => STREAM_ACTION_SAVE_FOCUSED_MEDIA,
            Self::SaveFocusedMediaAs => STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS,
            Self::OpenFileExplorer => STREAM_ACTION_OPEN_FILE_EXPLORER,
        }
    }

    /// Bridges the 15 domain-neutral navigation/scroll/selection variants directly into
    /// [`crate::StreamCommand`].
    pub const fn as_stream_command(self) -> Option<crate::StreamCommand> {
        match self {
            Self::Next => Some(crate::StreamCommand::Next),
            Self::Prev => Some(crate::StreamCommand::Prev),
            Self::Top => Some(crate::StreamCommand::Top),
            Self::Bottom => Some(crate::StreamCommand::Bottom),
            Self::AlignTop => Some(crate::StreamCommand::AlignTop),
            Self::AlignBottom => Some(crate::StreamCommand::AlignBottom),
            Self::ScrollUp => Some(crate::StreamCommand::ScrollUp),
            Self::ScrollDown => Some(crate::StreamCommand::ScrollDown),
            Self::PageUp => Some(crate::StreamCommand::PageUp),
            Self::PageDown => Some(crate::StreamCommand::PageDown),
            Self::JumpBack => Some(crate::StreamCommand::JumpBack),
            Self::JumpForward => Some(crate::StreamCommand::JumpForward),
            Self::ToggleSelection => Some(crate::StreamCommand::ToggleSelection),
            Self::ClearSelection => Some(crate::StreamCommand::ClearSelection),
            Self::ToggleSelectedOnly => Some(crate::StreamCommand::ToggleSelectedOnly),
            _ => None,
        }
    }

    /// Bridges the 20 stream + nested-tree navigation variants directly into
    /// [`crate::NestedStreamCommand`].
    pub const fn as_nested_stream_command(self) -> Option<crate::NestedStreamCommand> {
        if let Some(cmd) = self.as_stream_command() {
            return Some(crate::NestedStreamCommand::Stream(cmd));
        }
        match self {
            Self::NestParent => Some(crate::NestedStreamCommand::NestParent),
            Self::NestChild => Some(crate::NestedStreamCommand::NestChild),
            Self::NestRoot => Some(crate::NestedStreamCommand::NestRoot),
            Self::NestExpandSubtree => Some(crate::NestedStreamCommand::NestExpandSubtree),
            Self::NextNested => Some(crate::NestedStreamCommand::NextNested),
            Self::PrevNested => Some(crate::NestedStreamCommand::PrevNested),
            Self::JumpToNestedPost => Some(crate::NestedStreamCommand::JumpToNestedPost),
            _ => None,
        }
    }
}

/// Canonical plugin-scoped action ID for toggling spoiler text/content reveal on the focused post.
pub const ACTION_TOGGLE_POST_SPOILERS: &str = "toggle_post_spoilers";
/// Canonical plugin-scoped action ID for toggling spoiler text/content reveal across the active tab.
pub const ACTION_TOGGLE_ALL_SPOILERS: &str = "toggle_all_spoilers";

/// Canonical `KeybindScope::Tab` keybind specifications for spoiler-capable content plugins
/// (`chan`, `reddit`, `forum`), sharing `Alt+r` (focused post) and `Alt+Shift+r` (entire tab)
/// without colliding with non-spoiler plugins (such as `x`, which binds `Alt+r` to repost hiding).
pub fn spoiler_reveal_keybind_specs(category: Option<&str>) -> [PluginKeybindSpec; 2] {
    [
        PluginKeybindSpec::tab(
            ACTION_TOGGLE_POST_SPOILERS,
            "Toggle Spoiler Reveal on Focused Post",
            ["Alt+r"],
            category,
        ),
        PluginKeybindSpec::tab(
            ACTION_TOGGLE_ALL_SPOILERS,
            "Toggle Reveal All Spoilers in Tab",
            ["Alt+Shift+r"],
            category,
        ),
    ]
}

/// Canonical 54-action `SharedKeybind` registry (`ShellSettings::stream_keybinds`) governing
/// `UnifiedFeed` and opted-in stream/composer plugins (`ChanPlugin`, `XPlugin`, `RedditPlugin`, `NotesPlugin`)
/// with zero [`ShellCommand`] collisions.
pub fn default_stream_keybind_specs() -> Vec<PluginKeybindSpec> {
    const NAV: Option<&str> = Some("Stream Navigation");
    const NEST: Option<&str> = Some("Inline Reply Nesting");
    const MEDIA: Option<&str> = Some("Media & Stream Actions");
    const SHOT: Option<&str> = Some("Screenshots & Selection");
    const COMP: Option<&str> = Some("Composer & Replies");
    const ARCHIVE: Option<&str> = Some("Archiving");

    vec![
        // 1. Stream Navigation & Scrolling (12)
        PluginKeybindSpec::tab(STREAM_ACTION_NEXT, "Next Item", ["j"], NAV),
        PluginKeybindSpec::tab(STREAM_ACTION_PREV, "Previous Item", ["k"], NAV),
        PluginKeybindSpec::tab(STREAM_ACTION_TOP, "Jump to Top", ["g", "Home"], NAV),
        PluginKeybindSpec::tab(STREAM_ACTION_BOTTOM, "Jump to Bottom", ["G", "End"], NAV),
        PluginKeybindSpec::tab(STREAM_ACTION_ALIGN_TOP, "Align Focused Item to Top", ["t"], NAV),
        PluginKeybindSpec::tab(
            STREAM_ACTION_ALIGN_BOTTOM,
            "Align Focused Item to Bottom",
            ["b"],
            NAV,
        ),
        PluginKeybindSpec::tab(STREAM_ACTION_SCROLL_UP, "Scroll View Up", ["ArrowUp"], NAV),
        PluginKeybindSpec::tab(
            STREAM_ACTION_SCROLL_DOWN,
            "Scroll View Down",
            ["ArrowDown"],
            NAV,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_PAGE_UP,
            "Scroll Page Up",
            ["Ctrl+u", "PageUp"],
            NAV,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_PAGE_DOWN,
            "Scroll Page Down",
            ["Ctrl+d", "PageDown"],
            NAV,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_JUMP_BACK,
            "Jump Backward in Stream",
            ["Ctrl+o"],
            NAV,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_JUMP_FORWARD,
            "Jump Forward in Stream",
            ["Ctrl+i"],
            NAV,
        ),
        // 2. Inline Reply Nesting (6)
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_POST_NESTING,
            "Toggle Inline Replies",
            ["c"],
            NEST,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_ROOT_NESTING,
            "Toggle Root Inline Replies",
            ["C"],
            NEST,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_NEXT_NESTED,
            "Next Inline Nested Reply",
            ["J", "Shift+ArrowDown"],
            NEST,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_PREV_NESTED,
            "Previous Inline Nested Reply",
            ["K", "Shift+ArrowUp"],
            NEST,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_CLOSE_NESTED,
            "Close Focused Nested Reply",
            ["d"],
            NEST,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_JUMP_TO_NESTED_POST,
            "Jump to Focused Nested Post",
            ["T"],
            NEST,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_NEST_PARENT,
            "Go to Parent Comment Level",
            ["h"],
            NEST,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_NEST_CHILD,
            "Go Deeper into Child Replies",
            ["l"],
            NEST,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_NEST_ROOT,
            "Return to Root Comment",
            ["H"],
            NEST,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_NEST_EXPAND_SUBTREE,
            "Expand Full Nested Reply Tree",
            ["L"],
            NEST,
        ),
        // 3. Media, Links & Stream Actions (17)
        PluginKeybindSpec::tab(
            STREAM_ACTION_ACTIVATE,
            "Open Focused Item",
            ["Enter", "o"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_OPEN_BACKGROUND,
            "Open Focused Item in Background",
            ["Alt+o"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_OPEN_PRIVATE,
            "Open Focused Item in Private Tab",
            ["Ctrl+Alt+o"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_OPEN_PRIVATE_BACKGROUND,
            "Open Focused Item in Private Tab (Background)",
            ["Alt+Shift+o", "Ctrl+Alt+Shift+o"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_INLINE_EXPAND,
            "Expand Focused Media",
            ["e"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND,
            "Expand All Post Media",
            ["Alt+e"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
            "Expand All Stream Media",
            ["E"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_ZOOM_MEDIA,
            "Toggle 1:1 Media Zoom",
            ["z"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_OPEN_LIGHTBOX,
            "Open Media Lightbox",
            ["Z"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_PREV_ATTACHMENT,
            "Previous Media Attachment",
            ["{", "Shift+ArrowLeft"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_NEXT_ATTACHMENT,
            "Next Media Attachment",
            ["}", "Shift+ArrowRight"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_OPEN_EXTERNAL_MEDIA,
            "Open Media in External Player / Viewer",
            ["O"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_OPEN_IN_BROWSER,
            "Open in External Web Browser",
            ["w"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(STREAM_ACTION_REFRESH, "Refresh Stream", ["r"], MEDIA),
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_AUTO_REFRESH,
            "Toggle Auto-Refresh",
            ["u"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_MEDIA_ONLY,
            "Toggle Media-Only Filter",
            ["i"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_CATALOG,
            "Toggle Catalog View",
            ["V"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_CATALOG_NAVIGATION_MODE,
            "Toggle Catalog Grid Navigation",
            ["Alt+Shift+g"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_COPY_TEXT,
            "Copy Focused Post Text",
            ["y"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_COPY_MEDIA,
            "Copy Focused Media",
            ["Y"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_COPY_URL,
            "Copy Focused Post URL",
            ["Alt+y"],
            MEDIA,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_FOCUS_FILTER,
            "Focus Filter Input",
            ["Ctrl+f"],
            MEDIA,
        )
        .allow_in_input(true),
        PluginKeybindSpec::tab(
            STREAM_ACTION_DELETE_POST,
            "Delete Focused Post",
            ["D", "Delete"],
            MEDIA,
        ),
        // 4. Screenshots & Selection (6)
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_SELECTION,
            "Mark / Unmark Focused Card",
            ["Alt+s"],
            SHOT,
        )
        .allow_in_input(true),
        PluginKeybindSpec::tab(
            STREAM_ACTION_CLEAR_SELECTION,
            "Clear Marked Cards",
            ["Ctrl+Alt+s"],
            SHOT,
        )
        .allow_in_input(true),
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_SELECTED_ONLY,
            "Toggle Selected Cards Filter",
            ["Alt+Shift+v"],
            SHOT,
        )
        .allow_in_input(true),
        PluginKeybindSpec::tab(
            STREAM_ACTION_SCREENSHOT_SELECTED,
            "Screenshot Focused / Selected Card(s)",
            ["P"],
            SHOT,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_SCREENSHOT_STREAM,
            "Screenshot Entire Stream",
            ["Ctrl+Shift+p"],
            SHOT,
        )
        .allow_in_input(true),
        PluginKeybindSpec::tab(
            STREAM_ACTION_SCREENSHOT_SAVE_AS,
            "Save Screenshot As…",
            ["Alt+Shift+p"],
            SHOT,
        )
        .allow_in_input(true),
        // 5. Shared Composer Actions (5)
        PluginKeybindSpec::tab(
            STREAM_ACTION_OPEN_COMPOSER,
            "Open Composer / New Post",
            ["a"],
            COMP,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_REPLY_POST,
            "Reply / Quote Focused Post",
            ["q"],
            COMP,
        ),
        PluginKeybindSpec::any_panel(
            STREAM_ACTION_SUBMIT_COMPOSER,
            "Submit Composer Draft",
            ["Ctrl+Enter", "Ctrl+s"],
            true,
            COMP,
        ),
        PluginKeybindSpec::any_panel(
            STREAM_ACTION_PASTE_COMPOSER,
            "Paste Clipboard into Composer",
            ["Alt+v"],
            true,
            COMP,
        ),
        PluginKeybindSpec::any_panel(
            STREAM_ACTION_ATTACH_COMPOSER,
            "Attach File to Composer",
            ["Alt+a"],
            true,
            COMP,
        ),
        // 6. Shared Archiving & Saving Actions (5)
        PluginKeybindSpec::tab(
            STREAM_ACTION_TOGGLE_ARCHIVE_THREAD,
            "Archive / Unarchive Current Thread",
            ["A"],
            ARCHIVE,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA,
            "Archive Full Media for Current Thread",
            ["Alt+Shift+a"],
            ARCHIVE,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_SAVE_FOCUSED_MEDIA,
            "Quick-Save Focused Media",
            ["S"],
            ARCHIVE,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS,
            "Save Focused Media As…",
            ["Alt+Shift+s"],
            ARCHIVE,
        ),
        PluginKeybindSpec::tab(
            STREAM_ACTION_OPEN_FILE_EXPLORER,
            "Open Archive / Cache Folder in File Manager",
            ["Ctrl+e"],
            ARCHIVE,
        ),
    ]
}

/// Assigns `new_sequences` to `action_id` in `overrides`, stripping any newly claimed
/// [`KeybindSequence`]s (and conflicting prefixes) from all other actions in the same scope.
pub fn assign_keybind_exclusive(
    overrides: &mut HashMap<String, Vec<String>>,
    defaults: &HashMap<String, Vec<String>>,
    action_id: &str,
    new_sequences: Vec<String>,
) {
    let deduped_new = deduplicate_keybind_sequences(&new_sequences);
    let claimed: Vec<KeybindSequence> = deduped_new
        .iter()
        .filter_map(|s| KeybindSequence::parse(s))
        .collect();

    if !claimed.is_empty() {
        let mut all_actions: Vec<String> = defaults.keys().cloned().collect();
        for k in overrides.keys() {
            if !all_actions.contains(k) {
                all_actions.push(k.clone());
            }
        }
        for other_action in all_actions {
            if other_action == action_id {
                continue;
            }
            let current = overrides
                .get(&other_action)
                .cloned()
                .unwrap_or_else(|| defaults.get(&other_action).cloned().unwrap_or_default());
            let prev_len = current.len();
            let filtered: Vec<String> = current
                .into_iter()
                .filter(|raw| {
                    KeybindSequence::parse(raw)
                        .map(|parsed| !claimed.iter().any(|c| c.conflicts_with(&parsed)))
                        .unwrap_or(true)
                })
                .collect();
            if filtered.len() != prev_len || overrides.contains_key(&other_action) {
                overrides.insert(other_action, deduplicate_keybind_sequences(&filtered));
            }
        }
    }

    overrides.insert(action_id.to_string(), deduped_new);
}

/// Assigns `new_sequences` to `action_name` in `shell_keybinds`, stripping any newly claimed
/// [`KeybindSequence`]s from all other shell actions (both customized entries and defaults).
pub fn assign_shell_keybind_exclusive(
    shell_keybinds: &mut HashMap<String, Vec<String>>,
    action_name: &str,
    new_sequences: Vec<String>,
) {
    let defaults = default_shell_keybinds();
    assign_keybind_exclusive(shell_keybinds, &defaults, action_name, new_sequences);
}

/// Assigns `new_sequences` to `action_id` in `plugin_overrides`, stripping any newly claimed
/// [`KeybindSequence`]s from all other actions belonging to the same plugin scope.
pub fn assign_plugin_keybind_exclusive(
    plugin_overrides: &mut HashMap<String, Vec<String>>,
    specs: &[PluginKeybindSpec],
    action_id: &str,
    new_sequences: Vec<String>,
) {
    let defaults: HashMap<String, Vec<String>> = specs
        .iter()
        .map(|s| (s.action_id.clone(), s.default_sequences.clone()))
        .collect();
    assign_keybind_exclusive(plugin_overrides, &defaults, action_id, new_sequences);
}

impl KeybindAction for ShellCommand {
    fn from_action_name(name: &str) -> Option<Self> {
        match name.trim().to_lowercase().as_str() {
            "select_next_tab" => Some(Self::SelectNextTab),
            "select_prev_tab" => Some(Self::SelectPrevTab),
            "tab_jump_back" => Some(Self::TabJumpBack),
            "tab_jump_forward" => Some(Self::TabJumpForward),
            "switch_last_active_tab" => Some(Self::SwitchLastActiveTab),
            "switch_parent_tab" => Some(Self::SwitchParentTab),
            "switch_child_tab" => Some(Self::SwitchChildTab),
            "switch_prev_sibling_tab" => Some(Self::SwitchPrevSiblingTab),
            "switch_next_sibling_tab" => Some(Self::SwitchNextSiblingTab),
            "new_tab" => Some(Self::NewTab),
            "new_private_tab" => Some(Self::NewPrivateTab),
            "new_window" => Some(Self::NewWindow),
            "new_private_window" => Some(Self::NewPrivateWindow),
            "new_container" => Some(Self::NewContainer),
            "close_active_tab" => Some(Self::CloseActiveTab),
            "close_child_tabs" => Some(Self::CloseChildTabs),
            "close_subtree_dead_tabs" => Some(Self::CloseSubtreeDeadTabs),
            "close_window_dead_tabs" => Some(Self::CloseWindowDeadTabs),
            "reopen_closed_tab" => Some(Self::ReopenClosedTab),
            "reopen_closed_window" => Some(Self::ReopenClosedWindow),
            "move_tab_to_new_window" => Some(Self::MoveTabToNewWindow),
            "clear_closed_history" => Some(Self::ClearClosedHistory),
            "toggle_sidebar" => Some(Self::ToggleSidebar),
            "toggle_context_sidebar" => Some(Self::ToggleContextSidebar),
            "toggle_minimap" => Some(Self::ToggleMinimap),
            "move_tab_up" => Some(Self::MoveTabUp),
            "move_tab_down" => Some(Self::MoveTabDown),
            "increase_indent" => Some(Self::IncreaseIndent),
            "decrease_indent" => Some(Self::DecreaseIndent),
            "promote_child_tabs" => Some(Self::PromoteChildTabs),
            "toggle_tab_selection" => Some(Self::ToggleTabSelection),
            "select_next_tab_extend" => Some(Self::SelectNextTabExtend),
            "select_prev_tab_extend" => Some(Self::SelectPrevTabExtend),
            "select_all_tabs" => Some(Self::SelectAllTabs),
            "clear_tab_selection" => Some(Self::ClearTabSelection),
            "collapse_active_tab" => Some(Self::CollapseActiveTab),
            "expand_active_tab" => Some(Self::ExpandActiveTab),
            "rename_active_tab" => Some(Self::RenameActiveTab),
            "focus_url_input" => Some(Self::FocusUrlInput),
            "navigate_back" => Some(Self::NavigateBack),
            "navigate_forward" => Some(Self::NavigateForward),
            "open_search" => Some(Self::OpenSearch),
            "find_next" => Some(Self::FindNext),
            "find_prev" => Some(Self::FindPrev),
            "increase_ui_scale" => Some(Self::IncreaseUiScale),
            "decrease_ui_scale" => Some(Self::DecreaseUiScale),
            "reset_ui_scale" => Some(Self::ResetUiScale),
            "open_settings" => Some(Self::OpenSettings),
            "open_archive" => Some(Self::OpenArchive),
            "open_quick_switcher" => Some(Self::OpenQuickSwitcher),
            "search_open_tabs" => Some(Self::SearchOpenTabs),
            "enter_hint_mode" => Some(Self::EnterHintMode),
            "toggle_keybind_help" => Some(Self::ToggleKeybindHelp),
            "toggle_bookmark" => Some(Self::ToggleBookmark),
            "toggle_watch_tab" => Some(Self::ToggleWatchTab),
            "next_unread_tab" => Some(Self::NextUnreadTab),
            "quit_application" => Some(Self::QuitApplication),
            "close_overlay" => Some(Self::CloseOverlay),
            _ => None,
        }
    }

    fn default_keybinds() -> HashMap<String, Vec<String>> {
        default_shell_keybinds()
    }

    fn close_overlay_action() -> Option<Self> {
        Some(Self::CloseOverlay)
    }

    fn is_blocked_while_input_focused(&self, candidate: &KeybindChord) -> bool {
        if matches!(self, Self::ToggleKeybindHelp)
            && !candidate.ctrl
            && !candidate.alt
            && !candidate.shift
            && candidate.key == "f1"
        {
            return false;
        }
        if is_editing_chord_blocked_in_input(candidate) {
            return true;
        }
        matches!(
            self,
            Self::MoveTabUp
                | Self::MoveTabDown
                | Self::IncreaseIndent
                | Self::DecreaseIndent
                | Self::CollapseActiveTab
                | Self::ExpandActiveTab
                | Self::EnterHintMode
        )
    }
}

/// Splits `raw_csv` on sequence-separating commas while keeping literal `,` keys intact
/// (e.g. `"Ctrl+,"`, `"Ctrl+,, F2"`, `","`, `", , F2"`, or `"F2, ,"`).
fn split_keybind_sequence_csv(raw_csv: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    for ch in raw_csv.chars() {
        if ch == ',' {
            let is_literal_comma_key = current.trim().is_empty()
                || (current.ends_with('+') && !current.ends_with("++"));
            if is_literal_comma_key {
                current.push(ch);
            } else {
                segments.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    segments.push(current);
    segments
}

/// Parses a comma-separated list of [`KeybindSequence`]s (single-stroke like `"Ctrl+t"` / `"Ctrl+,"`
/// or multi-stroke like `"g t"` / `"Ctrl+k Ctrl+c"`).
/// An empty/whitespace-only string returns `Ok(Vec::new())` (cleanly unbinding the action);
/// any empty comma segment or unparseable sequence returns `Err`.
pub fn parse_keybind_sequence_csv(raw_csv: &str) -> Result<Vec<String>, String> {
    if raw_csv.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for seg in split_keybind_sequence_csv(raw_csv) {
        let trimmed = seg.trim();
        if trimmed.is_empty() {
            return Err("Incomplete comma-separated sequence".to_string());
        }
        if KeybindSequence::parse(trimmed).is_none() {
            return Err(format!("Invalid key sequence: '{trimmed}'"));
        }
        out.push(trimmed.to_string());
    }
    Ok(out)
}

/// Alias for [`parse_keybind_sequence_csv`] used by Browser Shell keybind inputs.
pub fn parse_shell_chord_csv(raw_csv: &str) -> Result<Vec<String>, String> {
    parse_keybind_sequence_csv(raw_csv)
}

/// Alias for [`parse_keybind_sequence_csv`] used by plugin keybind inputs.
pub fn parse_plugin_sequence_csv(raw_csv: &str) -> Result<Vec<String>, String> {
    parse_keybind_sequence_csv(raw_csv)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shell_command_override_conflict_stripping_preserves_secondary_chords() {
        // Default `close_active_tab` has two chords: `["Ctrl+w", "x"]`.
        // Rebinding `open_settings` solely via `user_overrides` (without pre-merging defaults!)
        // to `"Ctrl+w"` must strip `"Ctrl+w"` from `CloseActiveTab` while keeping `"x"` intact.
        let mut overrides = HashMap::new();
        overrides.insert("open_settings".to_string(), vec!["Ctrl+w".to_string()]);
        overrides.insert("reopen_closed_tab".to_string(), vec!["Ctrl+t".to_string()]);

        let compiled = CompiledKeybinds::<ShellCommand>::from_overrides(&overrides);

        let ctrl_w = KeyPressInput::char("w", DomainKeyCode::KeyW).with_ctrl();
        let x_key = KeyPressInput::char("x", DomainKeyCode::KeyX);
        let ctrl_t = KeyPressInput::char("t", DomainKeyCode::KeyT).with_ctrl();
        let ctrl_comma = KeyPressInput::char(",", DomainKeyCode::Comma).with_ctrl();

        assert_eq!(
            compiled.match_single(&ctrl_w, false),
            Some(ShellCommand::OpenSettings),
            "User override Ctrl+w must trigger OpenSettings"
        );
        assert_eq!(
            compiled.match_single(&x_key, false),
            Some(ShellCommand::CloseActiveTab),
            "Non-conflicting secondary default chord 'x' on CloseActiveTab must be preserved"
        );
        assert_eq!(
            compiled.match_single(&ctrl_t, false),
            Some(ShellCommand::ReopenClosedTab),
            "User override Ctrl+t must strip default NewTab binding without pre-merge defeating stripping"
        );
        assert_eq!(
            compiled.match_single(&ctrl_comma, false),
            None,
            "Overridden open_settings must drop its replaced default Ctrl+,"
        );
    }

    #[test]
    fn test_shell_command_multi_chord_sequence_matching_and_collision_detection() {
        let mut overrides = HashMap::new();
        overrides.insert("new_tab".to_string(), vec!["g t".to_string()]);

        let compiled = CompiledKeybinds::<ShellCommand>::from_overrides(&overrides);
        let mut seq_state = KeySequenceState::default();

        let g_key = KeyPressInput::char("g", DomainKeyCode::KeyG);
        let t_key = KeyPressInput::char("t", DomainKeyCode::KeyT);
        let x_key = KeyPressInput::char("x", DomainKeyCode::KeyX);
        let esc_key = KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape);

        // 1. Two-chord sequence `g t` fires `ShellCommand::NewTab`
        assert_eq!(
            compiled.match_input(&g_key, false, &mut seq_state),
            SequenceMatchOutcome::PendingPrefix
        );
        assert_eq!(
            compiled.match_input(&t_key, false, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::NewTab)
        );
        assert!(seq_state.pending.is_empty());

        // 2. Aborting `g` prefix with `x` immediately falls back to root `CloseActiveTab`
        assert_eq!(
            compiled.match_input(&g_key, false, &mut seq_state),
            SequenceMatchOutcome::PendingPrefix
        );
        assert_eq!(
            compiled.match_input(&x_key, false, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::CloseActiveTab)
        );

        // 3. Escape clears pending prefix and resolves to CloseOverlay
        assert_eq!(
            compiled.match_input(&g_key, false, &mut seq_state),
            SequenceMatchOutcome::PendingPrefix
        );
        assert_eq!(
            compiled.match_input(&esc_key, false, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::CloseOverlay)
        );
        assert!(seq_state.pending.is_empty());

        // 4. Plugin collision detector catches leading-chord overlap against multi-chord ShellCommand
        let plugin_specs = vec![PluginKeybindSpec {
            action_id: "jump_top".to_string(),
            label: "Jump Top".to_string(),
            default_sequences: vec!["g g".to_string()],
            allow_while_input_focused: false,
            category: None,
            scope: KeybindScope::Tab,
        }];
        let plugin_compiled = CompiledPluginKeybinds::compile(&plugin_specs, &HashMap::new());
        let collisions = plugin_compiled.detect_shell_collisions("notes", &compiled);
        assert_eq!(collisions.len(), 1);
        assert_eq!(collisions[0].shell_command, ShellCommand::NewTab);
        assert_eq!(collisions[0].plugin_action_id, "jump_top");
    }

    #[test]
    fn test_open_search_default_chords_and_input_focus_behavior() {
        let compiled = CompiledKeybinds::<ShellCommand>::default();
        let mut seq_state = KeySequenceState::default();

        let slash = KeyPressInput::char("/", DomainKeyCode::Slash);
        let ctrl_shift_f_lower = KeyPressInput::char("f", DomainKeyCode::KeyF)
            .with_ctrl()
            .with_shift();
        let ctrl_shift_f_upper = KeyPressInput::char("F", DomainKeyCode::KeyF)
            .with_ctrl()
            .with_shift();
        let ctrl_l = KeyPressInput::char("l", DomainKeyCode::KeyL).with_ctrl();

        assert_eq!(
            compiled.match_input(&slash, false, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::OpenSearch)
        );
        assert_eq!(
            compiled.match_input(&slash, true, &mut seq_state),
            SequenceMatchOutcome::None,
            "Unmodified '/' must not intercept typing while an input is focused"
        );
        assert_eq!(
            compiled.match_input(&ctrl_shift_f_lower, true, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::OpenSearch),
            "Ctrl+Shift+f must open/focus search even while another input is focused"
        );
        assert_eq!(
            compiled.match_input(&ctrl_shift_f_upper, true, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::OpenSearch),
            "Ctrl+Shift+F (uppercase key character) must also resolve to OpenSearch"
        );
        assert_eq!(
            compiled.match_input(&ctrl_l, true, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::FocusUrlInput)
        );
    }

    #[test]
    fn test_parse_keybind_sequence_csv_preserves_literal_comma_chords_and_all_shell_defaults() {
        let defaults = default_shell_keybinds();
        for &cmd in ShellCommand::ALL {
            let act = cmd.action_name();
            let seqs = defaults.get(act).cloned().unwrap_or_default();
            let csv = seqs.join(", ");
            assert_eq!(
                parse_keybind_sequence_csv(&csv),
                Ok(seqs),
                "Default keybind CSV '{csv}' for '{act}' must validate cleanly without error"
            );
        }

        assert_eq!(
            parse_keybind_sequence_csv("Ctrl+,"),
            Ok(vec!["Ctrl+,".to_string()])
        );
        assert_eq!(
            parse_keybind_sequence_csv("Ctrl+,, F2"),
            Ok(vec!["Ctrl+,".to_string(), "F2".to_string()])
        );
        assert_eq!(
            parse_keybind_sequence_csv("Ctrl+,, Alt+,"),
            Ok(vec!["Ctrl+,".to_string(), "Alt+,".to_string()])
        );
        assert_eq!(parse_keybind_sequence_csv(","), Ok(vec![",".to_string()]));
        assert_eq!(
            parse_keybind_sequence_csv(", , F2"),
            Ok(vec![",".to_string(), "F2".to_string()])
        );
        assert_eq!(
            parse_keybind_sequence_csv("F2, ,"),
            Ok(vec!["F2".to_string(), ",".to_string()])
        );
        assert_eq!(
            parse_keybind_sequence_csv("Ctrl++, Ctrl+-"),
            Ok(vec!["Ctrl++".to_string(), "Ctrl+-".to_string()])
        );
        assert_eq!(
            parse_keybind_sequence_csv("g Ctrl+,"),
            Ok(vec!["g Ctrl+,".to_string()])
        );

        assert!(parse_keybind_sequence_csv("Ctrl+,, ").is_err());
        assert!(parse_keybind_sequence_csv(", , ").is_err());
        assert!(parse_keybind_sequence_csv("Ctrl+").is_err());
    }

    #[test]
    fn test_shared_stream_action_round_trip_covers_all_default_specs() {
        let specs = default_stream_keybind_specs();
        assert_eq!(
            specs.len(),
            SharedStreamAction::ALL.len(),
            "SharedStreamAction::ALL must match default_stream_keybind_specs() count"
        );
        for (spec, expected) in specs.iter().zip(SharedStreamAction::ALL.iter().copied()) {
            let parsed = SharedStreamAction::from_action_id(&spec.action_id);
            assert_eq!(
                parsed,
                Some(expected),
                "spec action_id '{}' must parse to {:?}",
                spec.action_id,
                expected
            );
            assert_eq!(expected.as_action_id(), spec.action_id);
            assert_eq!(
                expected.as_stream_command(),
                crate::StreamCommand::from_action_name(&spec.action_id)
            );
            assert_eq!(
                expected.as_nested_stream_command(),
                crate::NestedStreamCommand::from_action_name(&spec.action_id)
            );
        }
        assert_eq!(SharedStreamAction::from_action_id("nonexistent_action"), None);
    }

    #[test]
    fn test_count_prefix_lifecycle_cap_zero_and_virtual_stream_groups() {
        let mut cp = CountPrefix::default();
        assert!(cp.is_empty());
        // Bare leading 0 is ignored
        assert!(!cp.try_consume_key(&KeyPressInput::char("0", DomainKeyCode::Digit0)));
        assert!(cp.is_empty());
        // Non-digit ASCII below '0' (like '/') must not panic or consume
        assert!(!cp.try_consume_key(&KeyPressInput::char("/", DomainKeyCode::Slash)));
        // Modified digits must not consume
        assert!(!cp.try_consume_key(&KeyPressInput::char("1", DomainKeyCode::Digit1).with_ctrl()));
        // Accumulate 105
        assert!(cp.try_consume_key(&KeyPressInput::char("1", DomainKeyCode::Digit1)));
        assert!(cp.try_consume_key(&KeyPressInput::char("0", DomainKeyCode::Digit0)));
        assert!(cp.try_consume_key(&KeyPressInput::char("5", DomainKeyCode::Digit5)));
        assert_eq!(cp.value(), Some(105));
        assert_eq!(cp.display_text().as_deref(), Some("105"));
        // Cap at MAX_KEYBIND_COUNT_PREFIX (99_999)
        for _ in 0..4 {
            assert!(cp.try_consume_key(&KeyPressInput::char("9", DomainKeyCode::Digit9)));
        }
        assert_eq!(cp.take(), Some(MAX_KEYBIND_COUNT_PREFIX));
        assert!(cp.is_empty());

        // VirtualStream Group 1 (1-based jump + jump_list) & Group 2 (relative steps + scroll scaling)
        let keys: Vec<u64> = (1..=200).collect();
        let mut stream = crate::VirtualStream::<()>::default();
        let res = stream.execute_command_with_count(crate::StreamCommand::Bottom, Some(100), &keys, 80.0);
        assert!(res.handled && res.focus_changed);
        assert_eq!(stream.focused_idx, 99, "100G must land on 1-based item #100 (idx 99)");

        let res_down = stream.execute_command_with_count(crate::StreamCommand::Next, Some(15), &keys, 80.0);
        assert!(res_down.focus_changed);
        assert_eq!(stream.focused_idx, 114, "15j must advance 15 items");

        let res_up = stream.execute_command_with_count(crate::StreamCommand::Prev, Some(20), &keys, 80.0);
        assert!(res_up.focus_changed);
        assert_eq!(stream.focused_idx, 94, "20k must step back 20 items");

        let res_clamped = stream.execute_command_with_count(crate::StreamCommand::Top, Some(999), &keys, 80.0);
        assert!(res_clamped.focus_changed);
        assert_eq!(stream.focused_idx, 199, "999g must clamp to last item");

        // JumpBack twice restores 94 -> 0
        let res_back = stream.execute_command_with_count(crate::StreamCommand::JumpBack, Some(2), &keys, 80.0);
        assert!(res_back.jump_restored);
        assert_eq!(stream.focused_idx, 0);

        // Scroll scaling
        let res_scroll = stream.execute_command_with_count(crate::StreamCommand::ScrollDown, Some(3), &keys, 80.0);
        assert_eq!(res_scroll.scroll_delta, Some(240.0));
    }

    #[test]
    fn angle_bracket_chords_parse_format_and_match_shifted_comma_and_period() {
        let lt = KeybindChord::parse("<").expect("parse '<'");
        let gt = KeybindChord::parse(">").expect("parse '>'");
        assert_eq!(lt, KeybindChord::parse("Shift+,").expect("parse 'Shift+,'"));
        assert_eq!(gt, KeybindChord::parse("Shift+.").expect("parse 'Shift+.'"));
        assert_eq!(lt.format_display(), "<");
        assert_eq!(gt.format_display(), ">");

        let lt_candidates = extract_candidate_chords(&KeyPressInput {
            key: DomainKey::Character("<".to_string()),
            code: DomainKeyCode::Comma,
            ctrl: false,
            shift: true,
            alt: false,
            command: false,
        });
        assert!(lt_candidates.contains(&lt));

        let gt_candidates = extract_candidate_chords(&KeyPressInput {
            key: DomainKey::Character(">".to_string()),
            code: DomainKeyCode::Period,
            ctrl: false,
            shift: true,
            alt: false,
            command: false,
        });
        assert!(gt_candidates.contains(&gt));

        // Physical code fallback when logical char is unshifted '.' with Shift held
        let gt_code_only = extract_candidate_chords(&KeyPressInput {
            key: DomainKey::Character(".".to_string()),
            code: DomainKeyCode::Period,
            ctrl: false,
            shift: true,
            alt: false,
            command: false,
        });
        assert!(gt_code_only.contains(&gt));
    }

    #[test]
    fn f1_and_question_mark_toggle_keybind_help_and_input_focus_rules() {
        let qm = KeybindChord::parse("?").expect("? parses");
        assert_eq!(qm.key, "/");
        assert!(qm.shift);
        assert_eq!(qm.format_display(), "?");

        let f1 = KeybindChord::parse("F1").expect("F1 parses");
        assert_eq!(f1.key, "f1");
        assert_eq!(f1.format_display(), "F1");

        let compiled = CompiledKeybinds::<ShellCommand>::default();
        let mut seq_state = KeySequenceState::default();
        let f1_input = KeyPressInput::named(DomainNamedKey::F1, DomainKeyCode::F1);
        let qm_input = KeyPressInput::char("?", DomainKeyCode::Slash).with_shift();

        // Both F1 and ? trigger ToggleKeybindHelp when no input is focused
        assert_eq!(
            compiled.match_input(&f1_input, false, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::ToggleKeybindHelp)
        );
        assert_eq!(
            compiled.match_input(&qm_input, false, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::ToggleKeybindHelp)
        );
        // When an input IS focused, F1 still works while ? is blocked so users can type '?'
        assert_eq!(
            compiled.match_input(&f1_input, true, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::ToggleKeybindHelp)
        );
        assert_eq!(
            compiled.match_input(&qm_input, true, &mut seq_state),
            SequenceMatchOutcome::None
        );
    }

    #[test]
    fn macos_modifier_aliases_and_platform_display_formatting() {
        // Parsing accepts Cmd/Super and Opt/Option aliases and normalizes to canonical Ctrl/Alt.
        let cmd_opt = KeybindChord::parse("Cmd+Opt+t").expect("Cmd+Opt+t parses");
        assert!(cmd_opt.ctrl && cmd_opt.alt && !cmd_opt.shift && cmd_opt.key == "t");
        assert_eq!(cmd_opt.format_display(), "Ctrl+Alt+t");
        assert_eq!(cmd_opt.format_display_for_platform(false), "Ctrl+Alt+t");
        assert_eq!(cmd_opt.format_display_for_platform(true), "Cmd+Opt+t");

        let option_alias = KeybindChord::parse("Option+Shift+o").expect("Option+Shift+o parses");
        assert!(!option_alias.ctrl && option_alias.alt && option_alias.shift);
        assert_eq!(option_alias.format_display(), "Alt+Shift+o");
        assert_eq!(option_alias.format_display_for_platform(true), "Opt+Shift+o");

        // Ctrl+Tab and Ctrl+Shift+Tab stay displayed as Ctrl+ even on macOS (Cmd+Tab is app switcher).
        assert_eq!(format_keybind_for_platform("Ctrl+Tab", true), "Ctrl+Tab");
        assert_eq!(
            format_keybind_for_platform("Ctrl+Shift+Tab", true),
            "Ctrl+Shift+Tab"
        );
        assert_eq!(
            format_keybind_for_platform("Ctrl+Shift+u", true),
            "Cmd+Shift+u"
        );
        assert_eq!(
            format_keybind_for_platform("Ctrl+Alt+f", true),
            "Cmd+Opt+f"
        );
        // Multi-chord sequences format each step cleanly.
        assert_eq!(
            format_keybind_for_platform("Ctrl+k Alt+c", true),
            "Cmd+k Opt+c"
        );
        assert_eq!(format_keybind_for_platform("g g", true), "g g");

        // Matching accepts Cmd (command) on macOS for Ctrl+t, while Ctrl+Tab stays on physical Ctrl.
        let compiled = CompiledKeybinds::<ShellCommand>::default();
        let mut seq_state = KeySequenceState::default();
        let cmd_t = KeyPressInput::char("t", DomainKeyCode::KeyT).with_command();
        assert_eq!(
            compiled.match_input(&cmd_t, false, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::NewTab)
        );
        let ctrl_tab = KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab).with_ctrl();
        assert_eq!(
            compiled.match_input(&ctrl_tab, false, &mut seq_state),
            SequenceMatchOutcome::Matched(ShellCommand::SelectNextTab)
        );
        let cmd_tab = KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab).with_command();
        assert!(
            extract_candidate_chords(&cmd_tab).is_empty(),
            "Cmd+Tab must not degrade into a plain Tab candidate"
        );
        assert_eq!(
            compiled.match_input(&cmd_tab, false, &mut seq_state),
            SequenceMatchOutcome::None
        );
        // Ctrl+Alt+Tab displays as Cmd+Opt+Tab on macOS and matches Cmd+Opt+Tab consistently.
        assert_eq!(
            format_keybind_for_platform("Ctrl+Alt+Tab", true),
            "Cmd+Opt+Tab"
        );
        let cmd_opt_tab = KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab)
            .with_command()
            .with_alt();
        let cmd_opt_tab_chords = extract_candidate_chords(&cmd_opt_tab);
        assert!(
            cmd_opt_tab_chords
                .iter()
                .any(|c| c.key == "tab" && c.ctrl && c.alt && !c.shift),
            "Cmd+Opt+Tab must match Ctrl+Alt+Tab: {cmd_opt_tab_chords:?}"
        );
    }
}
