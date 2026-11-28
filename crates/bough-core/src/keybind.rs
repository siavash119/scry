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
    Home,
    End,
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

    /// Returns `true` if `self` and `other` are identical or one is a chord-prefix of the other.
    pub fn conflicts_with(&self, other: &Self) -> bool {
        let min_len = self.steps.len().min(other.steps.len());
        min_len > 0 && self.steps[..min_len] == other.steps[..min_len]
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct CompiledSequenceEntry<A> {
    action_id: String,
    action: A,
    sequence: KeybindSequence,
    allow_while_input_focused: bool,
}

/// Unified multi-stroke [`KeybindSequence`] lookup and prefix-matching table shared by both
/// [`CompiledKeybinds`] (`ShellCommand`, `AppCommand`) and [`CompiledPluginKeybinds`].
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
        if matches!(input.key, DomainKey::Named(DomainNamedKey::Escape))
            || input.code == DomainKeyCode::Escape
        {
            state.clear();
            return SequenceMatchOutcome::None;
        }

        if state.plugin_id.as_deref() != Some(scope_id) {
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
                    state.plugin_id = Some(scope_id.to_string());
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
                state.plugin_id = Some(scope_id.to_string());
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
        self.sequences.match_input_with(
            "__shell__",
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
        let entries: Vec<(String, String, Vec<String>, bool)> = specs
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
        let mut full_entries = entries;
        for action_id in user_overrides.keys() {
            if !specs.iter().any(|s| &s.action_id == action_id) {
                full_entries.push((action_id.clone(), action_id.clone(), Vec::new(), false));
            }
        }
        Self {
            sequences: CompiledSequenceMap::compile_specs(&full_entries, user_overrides),
        }
    }

    pub fn match_input(
        &self,
        plugin_id: &str,
        input: &KeyPressInput,
        is_input_focused: bool,
        state: &mut KeySequenceState,
    ) -> SequenceMatchOutcome {
        self.sequences.match_input_with(
            plugin_id,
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
        DomainKeyCode::Home => Some("home"),
        DomainKeyCode::End => Some("end"),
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
    IncreaseUiScale,
    DecreaseUiScale,
    ResetUiScale,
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
        Self::CloseChildTabs,
        Self::CloseSubtreeDeadTabs,
        Self::CloseWindowDeadTabs,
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
        Self::IncreaseUiScale,
        Self::DecreaseUiScale,
        Self::ResetUiScale,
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
            Self::CloseChildTabs => "close_child_tabs",
            Self::CloseSubtreeDeadTabs => "close_subtree_dead_tabs",
            Self::CloseWindowDeadTabs => "close_window_dead_tabs",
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
            Self::IncreaseUiScale => "increase_ui_scale",
            Self::DecreaseUiScale => "decrease_ui_scale",
            Self::ResetUiScale => "reset_ui_scale",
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
            Self::CloseChildTabs => "Close Child Tabs",
            Self::CloseSubtreeDeadTabs => "Close 404'd Threads in Subtree",
            Self::CloseWindowDeadTabs => "Close All 404'd Threads in Window",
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
            Self::IncreaseUiScale => "Increase UI & Font Scale",
            Self::DecreaseUiScale => "Decrease UI & Font Scale",
            Self::ResetUiScale => "Reset UI & Font Scale",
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
        "close_child_tabs".to_string(),
        vec![
            "X".to_string(),
            "Shift+x".to_string(),
            "Ctrl+Alt+w".to_string(),
        ],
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
    m.insert(
        "open_search".to_string(),
        vec!["/".to_string(), "Ctrl+Shift+f".to_string()],
    );
    m.insert("find_next".to_string(), vec!["n".to_string()]);
    m.insert(
        "find_prev".to_string(),
        vec!["N".to_string(), "Shift+n".to_string()],
    );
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
    m.insert("close_overlay".to_string(), vec!["Escape".to_string()]);
    m
}

/// Canonical action identifier for stepping focus to the next item in a [`crate::VirtualStream`].
pub const STREAM_ACTION_NEXT: &str = "stream_next";
/// Canonical action identifier for stepping focus to the previous item in a [`crate::VirtualStream`].
pub const STREAM_ACTION_PREV: &str = "stream_prev";
/// Canonical action identifier for jumping focus to the top of a [`crate::VirtualStream`].
pub const STREAM_ACTION_TOP: &str = "stream_top";
/// Canonical action identifier for jumping focus to the bottom of a [`crate::VirtualStream`].
pub const STREAM_ACTION_BOTTOM: &str = "stream_bottom";
/// Canonical action identifier for activating/opening the focused item in a [`crate::VirtualStream`].
pub const STREAM_ACTION_ACTIVATE: &str = "stream_activate";
/// Canonical action identifier for toggling `Fit ↔ 1:1` full-resolution inline media zoom on the
/// focused item in a [`crate::VirtualStream`].
pub const STREAM_ACTION_ZOOM_MEDIA: &str = "stream_zoom_media";
/// Canonical action identifier for stepping backward (`Ctrl+o`) in a [`crate::StreamJumpList`].
pub const STREAM_ACTION_JUMP_BACK: &str = "stream_jump_back";
/// Canonical action identifier for stepping forward (`Ctrl+i`) in a [`crate::StreamJumpList`].
pub const STREAM_ACTION_JUMP_FORWARD: &str = "stream_jump_forward";

/// Reusable single-chord and multi-chord stream navigation keybinding specs (`j`/`ArrowDown`,
/// `k`/`ArrowUp`, `g g`/`Home`, `G`/`End`, `Enter`/`o`, `z`, `Ctrl+o`, `Ctrl+i`, all blocked while
/// a text input holds focus) with zero [`ShellCommand`] collisions.
pub fn default_stream_keybind_specs() -> Vec<PluginKeybindSpec> {
    vec![
        PluginKeybindSpec {
            action_id: STREAM_ACTION_NEXT.to_string(),
            label: "Next Item".to_string(),
            default_sequences: vec!["j".to_string(), "ArrowDown".to_string()],
            allow_while_input_focused: false,
            category: Some("Stream Navigation".to_string()),
        },
        PluginKeybindSpec {
            action_id: STREAM_ACTION_PREV.to_string(),
            label: "Previous Item".to_string(),
            default_sequences: vec!["k".to_string(), "ArrowUp".to_string()],
            allow_while_input_focused: false,
            category: Some("Stream Navigation".to_string()),
        },
        PluginKeybindSpec {
            action_id: STREAM_ACTION_TOP.to_string(),
            label: "Jump to Top".to_string(),
            default_sequences: vec!["g g".to_string(), "Home".to_string()],
            allow_while_input_focused: false,
            category: Some("Stream Navigation".to_string()),
        },
        PluginKeybindSpec {
            action_id: STREAM_ACTION_BOTTOM.to_string(),
            label: "Jump to Bottom".to_string(),
            default_sequences: vec!["G".to_string(), "End".to_string()],
            allow_while_input_focused: false,
            category: Some("Stream Navigation".to_string()),
        },
        PluginKeybindSpec {
            action_id: STREAM_ACTION_ACTIVATE.to_string(),
            label: "Open Focused Item".to_string(),
            default_sequences: vec!["Enter".to_string(), "o".to_string()],
            allow_while_input_focused: false,
            category: Some("Stream Navigation".to_string()),
        },
        PluginKeybindSpec {
            action_id: STREAM_ACTION_ZOOM_MEDIA.to_string(),
            label: "Toggle Full-Resolution Media Zoom".to_string(),
            default_sequences: vec!["z".to_string()],
            allow_while_input_focused: false,
            category: Some("Stream Navigation".to_string()),
        },
        PluginKeybindSpec {
            action_id: STREAM_ACTION_JUMP_BACK.to_string(),
            label: "Jump Backward in Stream".to_string(),
            default_sequences: vec!["Ctrl+o".to_string()],
            allow_while_input_focused: false,
            category: Some("Stream Navigation".to_string()),
        },
        PluginKeybindSpec {
            action_id: STREAM_ACTION_JUMP_FORWARD.to_string(),
            label: "Jump Forward in Stream".to_string(),
            default_sequences: vec!["Ctrl+i".to_string()],
            allow_while_input_focused: false,
            category: Some("Stream Navigation".to_string()),
        },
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
    let claimed: Vec<KeybindSequence> = new_sequences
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
                overrides.insert(other_action, filtered);
            }
        }
    }

    overrides.insert(action_id.to_string(), new_sequences);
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
            "increase_ui_scale" => Some(Self::IncreaseUiScale),
            "decrease_ui_scale" => Some(Self::DecreaseUiScale),
            "reset_ui_scale" => Some(Self::ResetUiScale),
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
}
