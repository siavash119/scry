use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::Hash;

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
                    "alt" => alt = true,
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
            && (ch.is_ascii_uppercase() || ch == '}' || ch == '{')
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
            "slash" => "/",
            "comma" => ",",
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

/// Pre-compiled lookup table mapping normalized [`KeybindChord`]s to actions `C`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledKeybinds<C: KeybindAction> {
    map: HashMap<KeybindChord, C>,
}

impl<C: KeybindAction> Default for CompiledKeybinds<C> {
    fn default() -> Self {
        Self::compile(&C::default_keybinds())
    }
}

impl<C: KeybindAction> CompiledKeybinds<C> {
    /// Compiles user-configured keybindings merged with `C::default_keybinds()`,
    /// stripping any user-overridden chords from conflicting default actions.
    pub fn compile(user_overrides: &HashMap<String, Vec<String>>) -> Self {
        let mut effective_config = C::default_keybinds();

        let user_chords: Vec<KeybindChord> = user_overrides
            .values()
            .flat_map(|chords| chords.iter().filter_map(|c| KeybindChord::parse(c)))
            .collect();

        for (action, chords) in effective_config.iter_mut() {
            if !user_overrides.contains_key(action) {
                chords.retain(|c| {
                    if let Some(chord) = KeybindChord::parse(c) {
                        !user_chords.contains(&chord)
                    } else {
                        true
                    }
                });
            }
        }

        for (action, chords) in user_overrides {
            effective_config.insert(action.clone(), chords.clone());
        }

        Self {
            map: compile_action_map(&effective_config),
        }
    }

    pub fn get(&self, chord: &KeybindChord) -> Option<C> {
        self.map.get(chord).copied()
    }

    pub fn as_map(&self) -> &HashMap<KeybindChord, C> {
        &self.map
    }
}

/// Compiles a raw string-to-chord-list map into a [`HashMap<KeybindChord, C>`] in deterministic key order.
pub fn compile_action_map<C: KeybindAction>(
    config: &HashMap<String, Vec<String>>,
) -> HashMap<KeybindChord, C> {
    let mut keys: Vec<&String> = config.keys().collect();
    keys.sort();
    let mut map = HashMap::new();
    for action_name in keys {
        if let Some(chords) = config.get(action_name)
            && let Some(cmd) = C::from_action_name(action_name)
        {
            for chord_str in chords {
                if let Some(chord) = KeybindChord::parse(chord_str) {
                    map.insert(chord, cmd);
                }
            }
        }
    }
    map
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

    pub fn format_display(&self) -> String {
        self.steps
            .iter()
            .map(KeybindChord::format_display)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl KeybindChord {
    pub fn format_display(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            if self.key.len() == 1
                && self.key.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && !self.ctrl
                && !self.alt
            {
                return self.key.to_ascii_uppercase();
            }
            parts.push("Shift".to_string());
        }
        parts.push(self.key.clone());
        parts.join("+")
    }
}

/// Remappable keybind action specification declared by a plugin for unified Settings UI and sequence matching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginKeybindSpec {
    pub action_id: String,
    pub label: String,
    pub default_sequences: Vec<String>,
    pub allow_while_input_focused: bool,
    #[serde(default)]
    pub category: Option<String>,
}

/// Collision report when a plugin's first-stroke chord overlaps a global [`ShellCommand`] chord.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindCollision {
    pub plugin_id: String,
    pub plugin_action_id: String,
    pub shell_command: ShellCommand,
    pub chord: KeybindChord,
}

#[derive(Debug, Clone)]
struct CompiledPluginEntry {
    action_id: String,
    sequence: KeybindSequence,
    allow_while_input_focused: bool,
}

/// Compiled multi-key sequence table for a single plugin, supporting single-chord (`"j"`, `"Ctrl+r"`)
/// and multi-stroke (`"g g"`, `"Ctrl+k Ctrl+c"`) bindings.
#[derive(Debug, Clone, Default)]
pub struct CompiledPluginKeybinds {
    entries: Vec<CompiledPluginEntry>,
}

/// Result of feeding a [`KeyPressInput`] into [`CompiledPluginKeybinds::match_input`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SequenceMatchOutcome {
    None,
    PendingPrefix,
    Matched(String),
}

/// Per-window or per-shell pending multi-key chord prefix buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeySequenceState {
    pub pending: Vec<KeybindChord>,
    pub plugin_id: Option<String>,
}

impl KeySequenceState {
    pub fn clear(&mut self) {
        self.pending.clear();
        self.plugin_id = None;
    }
}

impl CompiledPluginKeybinds {
    pub fn compile(
        specs: &[PluginKeybindSpec],
        user_overrides: &HashMap<String, Vec<String>>,
    ) -> Self {
        let mut effective: HashMap<String, (Vec<String>, bool)> = HashMap::new();
        for spec in specs {
            effective.insert(
                spec.action_id.clone(),
                (
                    spec.default_sequences.clone(),
                    spec.allow_while_input_focused,
                ),
            );
        }

        let overridden_seqs: Vec<KeybindSequence> = user_overrides
            .values()
            .flat_map(|list| list.iter().filter_map(|s| KeybindSequence::parse(s)))
            .collect();

        for (action_id, (seqs, _)) in effective.iter_mut() {
            if !user_overrides.contains_key(action_id) {
                seqs.retain(|raw| {
                    KeybindSequence::parse(raw)
                        .map(|parsed| !overridden_seqs.contains(&parsed))
                        .unwrap_or(true)
                });
            }
        }

        for (action_id, custom_seqs) in user_overrides {
            let allow_in_input = specs
                .iter()
                .find(|s| s.action_id == *action_id)
                .map(|s| s.allow_while_input_focused)
                .unwrap_or(false);
            effective.insert(action_id.clone(), (custom_seqs.clone(), allow_in_input));
        }

        let mut sorted_keys: Vec<String> = effective.keys().cloned().collect();
        sorted_keys.sort();

        let mut entries = Vec::new();
        for action_id in sorted_keys {
            if let Some((raw_seqs, allow_while_input_focused)) = effective.get(&action_id) {
                for raw in raw_seqs {
                    if let Some(sequence) = KeybindSequence::parse(raw) {
                        entries.push(CompiledPluginEntry {
                            action_id: action_id.clone(),
                            sequence,
                            allow_while_input_focused: *allow_while_input_focused,
                        });
                    }
                }
            }
        }
        Self { entries }
    }

    fn step_candidates(
        &self,
        prefix: &[KeybindChord],
        candidates: &[KeybindChord],
        is_input_focused: bool,
    ) -> Result<Option<String>, KeybindChord> {
        for cand in candidates {
            let mut exact_match: Option<String> = None;
            let mut has_longer_prefix = false;

            for entry in &self.entries {
                if is_input_focused
                    && (!entry.allow_while_input_focused
                        || is_editing_chord_blocked_in_input(cand))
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
                            exact_match = Some(entry.action_id.clone());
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

    pub fn match_input(
        &self,
        plugin_id: &str,
        input: &KeyPressInput,
        is_input_focused: bool,
        state: &mut KeySequenceState,
    ) -> SequenceMatchOutcome {
        if matches!(input.key, DomainKey::Named(DomainNamedKey::Escape))
            || input.code == DomainKeyCode::Escape
        {
            state.clear();
            return SequenceMatchOutcome::None;
        }

        if state.plugin_id.as_deref() != Some(plugin_id) {
            state.clear();
        }

        let candidates = extract_candidate_chords(input);
        if candidates.is_empty() {
            return SequenceMatchOutcome::None;
        }

        if !state.pending.is_empty() {
            match self.step_candidates(&state.pending, &candidates, is_input_focused) {
                Ok(Some(act)) => {
                    state.clear();
                    return SequenceMatchOutcome::Matched(act);
                }
                Err(next_chord) => {
                    state.plugin_id = Some(plugin_id.to_string());
                    state.pending.push(next_chord);
                    return SequenceMatchOutcome::PendingPrefix;
                }
                Ok(None) => {
                    state.clear();
                }
            }
        }

        match self.step_candidates(&[], &candidates, is_input_focused) {
            Ok(Some(act)) => {
                state.clear();
                SequenceMatchOutcome::Matched(act)
            }
            Err(first_chord) => {
                state.plugin_id = Some(plugin_id.to_string());
                state.pending.push(first_chord);
                SequenceMatchOutcome::PendingPrefix
            }
            Ok(None) => SequenceMatchOutcome::None,
        }
    }

    pub fn detect_shell_collisions(
        &self,
        plugin_id: &str,
        shell: &CompiledKeybinds<ShellCommand>,
    ) -> Vec<KeybindCollision> {
        let mut collisions = Vec::new();
        for entry in &self.entries {
            if let Some(first) = entry.sequence.steps.first()
                && let Some(shell_cmd) = shell.get(first)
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

/// Extracts candidate [`KeybindChord`]s from an incoming [`KeyPressInput`], accounting for
/// logical character keys, uppercase/punctuation shift inference, and physical keycode fallbacks.
pub fn extract_candidate_chords(input: &KeyPressInput) -> Vec<KeybindChord> {
    let ctrl = input.ctrl;
    let shift = input.shift;
    let alt = input.alt;
    let key = &input.key;
    let code = &input.code;
    let mut candidates = Vec::new();

    let is_tab = *code == DomainKeyCode::Tab
        || matches!(key, DomainKey::Named(DomainNamedKey::Tab))
        || matches!(key, DomainKey::Character(s) if s.eq_ignore_ascii_case("tab") || s.eq_ignore_ascii_case("backtab") || s == "ISO_Left_Tab");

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

/// Translates a [`KeyPressInput`] into an action `C` using a pre-compiled [`CompiledKeybinds<C>`].
pub fn parse_action_with_compiled<C: KeybindAction>(
    input: &KeyPressInput,
    is_input_focused: bool,
    compiled: &CompiledKeybinds<C>,
) -> Option<C> {
    if (matches!(input.key, DomainKey::Named(DomainNamedKey::Escape))
        || input.code == DomainKeyCode::Escape)
        && let Some(close_cmd) = C::close_overlay_action()
    {
        return Some(close_cmd);
    }

    let candidates = extract_candidate_chords(input);
    for candidate in &candidates {
        if let Some(cmd) = compiled.get(candidate) {
            if is_input_focused && cmd.is_blocked_while_input_focused(candidate) {
                continue;
            }
            return Some(cmd);
        }
    }

    None
}

/// Browser-shell-level keyboard commands built into [`BrowserShell`](crate) for Tree Style Tab
/// management, multi-window browsing, private windows/tabs, per-tab route history, and search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShellCommand {
    SelectNextTab,
    SelectPrevTab,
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
    ReopenClosedTab,
    ReopenClosedWindow,
    MoveTabToNewWindow,
    ClearClosedHistory,
    ToggleSidebar,
    MoveTabUp,
    MoveTabDown,
    IncreaseIndent,
    DecreaseIndent,
    CollapseActiveTab,
    ExpandActiveTab,
    RenameActiveTab,
    FocusUrlInput,
    NavigateBack,
    NavigateForward,
    OpenSearch,
    FindNext,
    FindPrev,
    OpenSettings,
    CloseOverlay,
}

impl ShellCommand {
    pub const ALL: &'static [Self] = &[
        Self::SelectNextTab,
        Self::SelectPrevTab,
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
        Self::ReopenClosedTab,
        Self::ReopenClosedWindow,
        Self::MoveTabToNewWindow,
        Self::ClearClosedHistory,
        Self::ToggleSidebar,
        Self::MoveTabUp,
        Self::MoveTabDown,
        Self::IncreaseIndent,
        Self::DecreaseIndent,
        Self::CollapseActiveTab,
        Self::ExpandActiveTab,
        Self::RenameActiveTab,
        Self::FocusUrlInput,
        Self::NavigateBack,
        Self::NavigateForward,
        Self::OpenSearch,
        Self::FindNext,
        Self::FindPrev,
        Self::OpenSettings,
        Self::CloseOverlay,
    ];

    pub fn action_name(self) -> &'static str {
        match self {
            Self::SelectNextTab => "select_next_tab",
            Self::SelectPrevTab => "select_prev_tab",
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
            Self::ReopenClosedTab => "reopen_closed_tab",
            Self::ReopenClosedWindow => "reopen_closed_window",
            Self::MoveTabToNewWindow => "move_tab_to_new_window",
            Self::ClearClosedHistory => "clear_closed_history",
            Self::ToggleSidebar => "toggle_sidebar",
            Self::MoveTabUp => "move_tab_up",
            Self::MoveTabDown => "move_tab_down",
            Self::IncreaseIndent => "increase_indent",
            Self::DecreaseIndent => "decrease_indent",
            Self::CollapseActiveTab => "collapse_active_tab",
            Self::ExpandActiveTab => "expand_active_tab",
            Self::RenameActiveTab => "rename_active_tab",
            Self::FocusUrlInput => "focus_url_input",
            Self::NavigateBack => "navigate_back",
            Self::NavigateForward => "navigate_forward",
            Self::OpenSearch => "open_search",
            Self::FindNext => "find_next",
            Self::FindPrev => "find_prev",
            Self::OpenSettings => "open_settings",
            Self::CloseOverlay => "close_overlay",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::SelectNextTab => "Next Tab",
            Self::SelectPrevTab => "Previous Tab",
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
            Self::ReopenClosedTab => "Reopen Closed Tab",
            Self::ReopenClosedWindow => "Reopen Closed Window",
            Self::MoveTabToNewWindow => "Move Tab Subtree to New Window",
            Self::ClearClosedHistory => "Clear Closed Tabs & Windows History",
            Self::ToggleSidebar => "Toggle Sidebar",
            Self::MoveTabUp => "Move Tab Up",
            Self::MoveTabDown => "Move Tab Down",
            Self::IncreaseIndent => "Indent Tab (Make Child)",
            Self::DecreaseIndent => "Outdent Tab (Promote)",
            Self::CollapseActiveTab => "Collapse Tree Branch",
            Self::ExpandActiveTab => "Expand Tree Branch",
            Self::RenameActiveTab => "Rename Active Tab",
            Self::FocusUrlInput => "Focus URL Input",
            Self::NavigateBack => "Navigate Back in Tab History",
            Self::NavigateForward => "Navigate Forward in Tab History",
            Self::OpenSearch => "Open In-Page Search Bar",
            Self::FindNext => "Next Search Match",
            Self::FindPrev => "Previous Search Match",
            Self::OpenSettings => "Open Settings",
            Self::CloseOverlay => "Close Overlay / Cancel",
        }
    }
}

/// Default keybindings for standalone [`ShellCommand`] consumers.
pub fn default_shell_keybinds() -> HashMap<String, Vec<String>> {
    let mut m = HashMap::new();
    m.insert(
        "select_next_tab".to_string(),
        vec!["Ctrl+Tab".to_string(), "Ctrl+PageDown".to_string()],
    );
    m.insert(
        "select_prev_tab".to_string(),
        vec!["Ctrl+Shift+Tab".to_string(), "Ctrl+PageUp".to_string()],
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
    m.insert("clear_closed_history".to_string(), Vec::new());
    m.insert("toggle_sidebar".to_string(), vec!["Ctrl+b".to_string()]);
    m.insert(
        "move_tab_up".to_string(),
        vec![
            "Alt+K".to_string(),
            "Alt+Shift+k".to_string(),
            "Ctrl+Shift+ArrowUp".to_string(),
            "Ctrl+Shift+Up".to_string(),
            "Alt+ArrowUp".to_string(),
            "Alt+Up".to_string(),
        ],
    );
    m.insert(
        "move_tab_down".to_string(),
        vec![
            "Alt+J".to_string(),
            "Alt+Shift+j".to_string(),
            "Ctrl+Shift+ArrowDown".to_string(),
            "Ctrl+Shift+Down".to_string(),
            "Alt+ArrowDown".to_string(),
            "Alt+Down".to_string(),
        ],
    );
    m.insert(
        "increase_indent".to_string(),
        vec![
            "Alt+L".to_string(),
            "Alt+Shift+l".to_string(),
            "Ctrl+]".to_string(),
            "Ctrl+ArrowRight".to_string(),
            "Ctrl+Right".to_string(),
            "Alt+ArrowRight".to_string(),
            "Alt+Right".to_string(),
        ],
    );
    m.insert(
        "decrease_indent".to_string(),
        vec![
            "Alt+H".to_string(),
            "Alt+Shift+h".to_string(),
            "Ctrl+[".to_string(),
            "Ctrl+ArrowLeft".to_string(),
            "Ctrl+Left".to_string(),
            "Alt+ArrowLeft".to_string(),
            "Alt+Left".to_string(),
        ],
    );
    m.insert(
        "collapse_active_tab".to_string(),
        vec!["h".to_string(), "ArrowLeft".to_string(), "Left".to_string()],
    );
    m.insert(
        "expand_active_tab".to_string(),
        vec![
            "l".to_string(),
            "ArrowRight".to_string(),
            "Right".to_string(),
        ],
    );
    m.insert("rename_active_tab".to_string(), vec!["F2".to_string()]);
    m.insert("focus_url_input".to_string(), vec!["Ctrl+l".to_string()]);
    m.insert("navigate_back".to_string(), vec!["Alt+[".to_string()]);
    m.insert("navigate_forward".to_string(), vec!["Alt+]".to_string()]);
    m.insert("open_search".to_string(), vec!["/".to_string()]);
    m.insert("find_next".to_string(), vec!["n".to_string()]);
    m.insert(
        "find_prev".to_string(),
        vec!["N".to_string(), "Shift+n".to_string()],
    );
    m.insert("open_settings".to_string(), vec!["Ctrl+,".to_string()]);
    m.insert("close_overlay".to_string(), vec!["Escape".to_string()]);
    m
}

/// Assigns `new_chords` to `action_name` in `shell_keybinds`, stripping any newly claimed
/// [`KeybindChord`]s from all other shell actions (both previously customized entries and defaults).
pub fn assign_shell_keybind_exclusive(
    shell_keybinds: &mut HashMap<String, Vec<String>>,
    action_name: &str,
    new_chords: Vec<String>,
) {
    let claimed: Vec<KeybindChord> = new_chords
        .iter()
        .filter_map(|c| KeybindChord::parse(c))
        .collect();

    if !claimed.is_empty() {
        let defaults = default_shell_keybinds();
        let mut all_actions: Vec<String> = defaults.keys().cloned().collect();
        for k in shell_keybinds.keys() {
            if !all_actions.contains(k) {
                all_actions.push(k.clone());
            }
        }
        for other_action in all_actions {
            if other_action == action_name {
                continue;
            }
            let current = shell_keybinds
                .get(&other_action)
                .cloned()
                .unwrap_or_else(|| defaults.get(&other_action).cloned().unwrap_or_default());
            let prev_len = current.len();
            let filtered: Vec<String> = current
                .into_iter()
                .filter(|raw| {
                    KeybindChord::parse(raw)
                        .map(|parsed| !claimed.contains(&parsed))
                        .unwrap_or(true)
                })
                .collect();
            if filtered.len() != prev_len || shell_keybinds.contains_key(&other_action) {
                shell_keybinds.insert(other_action, filtered);
            }
        }
    }

    shell_keybinds.insert(action_name.to_string(), new_chords);
}

/// Assigns `new_sequences` to `action_id` in `plugin_overrides`, stripping any newly claimed
/// [`KeybindSequence`]s from all other actions belonging to the same plugin scope.
pub fn assign_plugin_keybind_exclusive(
    plugin_overrides: &mut HashMap<String, Vec<String>>,
    specs: &[PluginKeybindSpec],
    action_id: &str,
    new_sequences: Vec<String>,
) {
    let claimed: Vec<KeybindSequence> = new_sequences
        .iter()
        .filter_map(|s| KeybindSequence::parse(s))
        .collect();

    if !claimed.is_empty() {
        let mut all_actions: Vec<String> = specs.iter().map(|s| s.action_id.clone()).collect();
        for k in plugin_overrides.keys() {
            if !all_actions.contains(k) {
                all_actions.push(k.clone());
            }
        }
        for other_action in all_actions {
            if other_action == action_id {
                continue;
            }
            let current = plugin_overrides
                .get(&other_action)
                .cloned()
                .unwrap_or_else(|| {
                    specs
                        .iter()
                        .find(|s| s.action_id == other_action)
                        .map(|s| s.default_sequences.clone())
                        .unwrap_or_default()
                });
            let prev_len = current.len();
            let filtered: Vec<String> = current
                .into_iter()
                .filter(|raw| {
                    KeybindSequence::parse(raw)
                        .map(|parsed| !claimed.contains(&parsed))
                        .unwrap_or(true)
                })
                .collect();
            if filtered.len() != prev_len || plugin_overrides.contains_key(&other_action) {
                plugin_overrides.insert(other_action, filtered);
            }
        }
    }

    plugin_overrides.insert(action_id.to_string(), new_sequences);
}

impl KeybindAction for ShellCommand {
    fn from_action_name(name: &str) -> Option<Self> {
        match name.trim().to_lowercase().as_str() {
            "select_next_tab" => Some(Self::SelectNextTab),
            "select_prev_tab" => Some(Self::SelectPrevTab),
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
            "reopen_closed_tab" => Some(Self::ReopenClosedTab),
            "reopen_closed_window" => Some(Self::ReopenClosedWindow),
            "move_tab_to_new_window" => Some(Self::MoveTabToNewWindow),
            "clear_closed_history" => Some(Self::ClearClosedHistory),
            "toggle_sidebar" => Some(Self::ToggleSidebar),
            "move_tab_up" => Some(Self::MoveTabUp),
            "move_tab_down" => Some(Self::MoveTabDown),
            "increase_indent" => Some(Self::IncreaseIndent),
            "decrease_indent" => Some(Self::DecreaseIndent),
            "collapse_active_tab" => Some(Self::CollapseActiveTab),
            "expand_active_tab" => Some(Self::ExpandActiveTab),
            "rename_active_tab" => Some(Self::RenameActiveTab),
            "focus_url_input" => Some(Self::FocusUrlInput),
            "navigate_back" => Some(Self::NavigateBack),
            "navigate_forward" => Some(Self::NavigateForward),
            "open_search" => Some(Self::OpenSearch),
            "find_next" => Some(Self::FindNext),
            "find_prev" => Some(Self::FindPrev),
            "open_settings" => Some(Self::OpenSettings),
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
        )
    }
}

/// Parses a comma-separated list of single-stroke [`KeybindChord`]s from a settings input field.
/// An empty/whitespace-only string returns `Ok(Vec::new())` (cleanly unbinding the action);
/// any empty comma segment (e.g. `"Ctrl+t, "`) or unparseable chord returns `Err`.
pub fn parse_shell_chord_csv(raw_csv: &str) -> Result<Vec<String>, String> {
    if raw_csv.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for seg in raw_csv.split(',') {
        let trimmed = seg.trim();
        if trimmed.is_empty() {
            return Err("Incomplete comma-separated chord".to_string());
        }
        if KeybindChord::parse(trimmed).is_none() {
            return Err(format!("Invalid key chord: '{trimmed}'"));
        }
        out.push(trimmed.to_string());
    }
    Ok(out)
}

/// Parses a comma-separated list of [`KeybindSequence`]s (single-stroke or multi-stroke like `"g g"`).
/// An empty/whitespace-only string returns `Ok(Vec::new())` (cleanly unbinding the action);
/// any empty comma segment or unparseable sequence returns `Err`.
pub fn parse_plugin_sequence_csv(raw_csv: &str) -> Result<Vec<String>, String> {
    if raw_csv.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for seg in raw_csv.split(',') {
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
