//! Pure, toolkit-free domain model for **`HintMode`** — `foot`-terminal-style keyboard jump
//! labels for visible URLs, quotes, backlinks, and catalog tiles.

use std::collections::{HashMap, VecDeque};

use crate::TabId;

/// Default home-row-first hint label alphabet matching `foot` terminal URL mode.
pub const DEFAULT_HINT_LABEL_ALPHABET: &str = "sadfjklewcmpgh";

/// Filters `raw` into a deduplicated sequence of lowercase ASCII alphanumeric characters without
/// applying the minimum-length fallback (suitable for live Settings text-input drafts).
pub fn clean_hint_label_alphabet_draft(raw: &str) -> String {
    let mut seen = [false; 128];
    let mut out = String::new();
    for ch in raw.chars() {
        let lower = ch.to_ascii_lowercase();
        if (lower.is_ascii_lowercase() || lower.is_ascii_digit())
            && (lower as usize) < seen.len()
            && !seen[lower as usize]
        {
            seen[lower as usize] = true;
            out.push(lower);
        }
    }
    out
}

/// Normalizes a user-configured hint label alphabet into a deduplicated sequence of lowercase
/// ASCII alphanumeric characters, falling back to [`DEFAULT_HINT_LABEL_ALPHABET`] if fewer than
/// 2 unique characters remain.
pub fn normalize_hint_label_alphabet(raw: &str) -> String {
    let out = clean_hint_label_alphabet_draft(raw);
    if out.len() < 2 {
        DEFAULT_HINT_LABEL_ALPHABET.to_string()
    } else {
        out
    }
}

/// Generates `count` strictly prefix-free [`HintLabel`](HintTarget::label) strings from `alphabet`.
///
/// Guarantees:
/// - Returned vector has exact length `count`.
/// - No label is a prefix of any other label, so an exact match can fire immediately without
///   pressing `Enter`.
/// - Shortest labels are assigned first in home-row alphabet order.
pub fn generate_prefix_free_hint_labels(count: usize, alphabet: &str) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    let norm = normalize_hint_label_alphabet(alphabet);
    let chars: Vec<char> = norm.chars().collect();
    let k = chars.len();
    if k < 2 {
        return Vec::new();
    }
    if count <= k {
        return chars.into_iter().take(count).map(|c| c.to_string()).collect();
    }

    // Build a minimal prefix-free k-ary leaf set by expanding the lowest-priority (tail) single-
    // character leaves first so high-priority home-row keys remain 1-character labels whenever
    // possible.
    let mut rank = [usize::MAX; 128];
    for (idx, &c) in chars.iter().enumerate() {
        if (c as usize) < rank.len() {
            rank[c as usize] = idx;
        }
    }

    let mut leaves: VecDeque<String> = chars.iter().rev().map(|c| c.to_string()).collect();
    while leaves.len() < count {
        let Some(prefix) = leaves.pop_front() else {
            break;
        };
        for &c in &chars {
            let mut next = String::with_capacity(prefix.len() + 1);
            next.push_str(&prefix);
            next.push(c);
            leaves.push_back(next);
        }
    }

    let mut out: Vec<String> = leaves.into_iter().collect();
    out.sort_by(|a, b| {
        a.len().cmp(&b.len()).then_with(|| {
            let a_ranks = a
                .bytes()
                .map(|byte| rank.get(byte as usize).copied().unwrap_or(usize::MAX));
            let b_ranks = b
                .bytes()
                .map(|byte| rank.get(byte as usize).copied().unwrap_or(usize::MAX));
            a_ranks.cmp(b_ranks)
        })
    });
    out.truncate(count);
    out
}

/// Modifier-driven activation kind selected by the final keystroke of a [`HintModeState`] sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintActivationKind {
    /// Plain lowercase final key: default action (Scry-routed URL, inline quote nest, foreground
    /// catalog thread open).
    Primary,
    /// `Shift` on final key: secondary action (`ForceExternal` browser for URLs, right-click
    /// jump-to-post for Chan quotes/backlinks, background tab for catalog tiles).
    Secondary,
    /// `Ctrl` on final key: open URL or catalog tile in a background child tab.
    Background,
    /// `Alt` on final key: copy canonical URL to the clipboard instead of opening.
    CopyUrl,
}

/// Action payload attached to a [`HintTarget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HintTargetAction {
    /// Route a URL through `ShellCore`'s `CrossUrlRequest` pipeline (`OpenChild` / `ForceExternal`
    /// / `OpenChildBackground` / clipboard copy).
    OpenUrl { url: String },
    /// Dispatch a plugin-owned target activation (`chan`, `reddit`, `x`, `rss`, `notes`).
    PluginAction {
        plugin_id: String,
        tab_id: TabId,
        target_id: String,
        /// Optional canonical URL used when the user activates with [`HintActivationKind::CopyUrl`].
        copy_url: Option<String>,
    },
}

impl HintTargetAction {
    /// Returns the canonical URL for clipboard copy (`Alt` activation), if available.
    pub fn copyable_url(&self) -> Option<&str> {
        match self {
            Self::OpenUrl { url } => (!url.trim().is_empty()).then_some(url.as_str()),
            Self::PluginAction { copy_url, .. } => {
                copy_url.as_deref().filter(|u| !u.trim().is_empty())
            }
        }
    }
}

/// Unlabelled candidate emitted by a plugin or `UnifiedFeed` before [`HintModeState::enter`]
/// assigns prefix-free labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintCandidate {
    /// Deterministic per-view target identifier used to match badges during rendering.
    pub id: String,
    /// Action executed when this candidate's hint label is completed.
    pub action: HintTargetAction,
}

impl HintCandidate {
    pub fn open_url(id: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            action: HintTargetAction::OpenUrl { url: url.into() },
        }
    }

    pub fn plugin_action(
        id: impl Into<String>,
        plugin_id: impl Into<String>,
        tab_id: TabId,
        target_id: impl Into<String>,
        copy_url: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            action: HintTargetAction::PluginAction {
                plugin_id: plugin_id.into(),
                tab_id,
                target_id: target_id.into(),
                copy_url,
            },
        }
    }
}

/// Labelled actionable target inside an active [`HintModeState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintTarget {
    pub label: String,
    pub id: String,
    pub action: HintTargetAction,
}

/// Read-only badge display info for rendering a single [`HintTarget`] label in a UI frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HintBadgeView<'a> {
    pub label: &'a str,
    pub matched_len: usize,
    pub is_dimmed: bool,
}

/// Outcome of feeding a character into [`HintModeState::push_char`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HintKeyOutcome {
    /// Exact prefix-free match found; caller should close `HintMode` and execute the action.
    Matched {
        target: HintTarget,
        kind: HintActivationKind,
    },
    /// One or more labels still start with the typed prefix; remain in `HintMode`.
    PrefixMatched,
    /// No label starts with the typed prefix; `HintMode` has been cancelled.
    Cancelled,
}

/// Ephemeral runtime state for **`HintMode`**.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HintModeState {
    pub active: bool,
    pub tab_id: Option<TabId>,
    pub typed: String,
    pub targets: Vec<HintTarget>,
    by_id: HashMap<String, usize>,
    targets_hash: u64,
}

impl HintModeState {
    /// Enters `HintMode` for `tab_id` with `candidates`, assigning prefix-free labels from
    /// `alphabet`. Duplicate candidate IDs are skipped (first visible occurrence wins).
    /// Returns an inactive state if `candidates` is empty.
    pub fn enter(
        tab_id: Option<TabId>,
        candidates: Vec<HintCandidate>,
        alphabet: &str,
    ) -> Self {
        let mut deduped = Vec::with_capacity(candidates.len());
        let mut seen_ids = std::collections::HashSet::with_capacity(candidates.len());
        for cand in candidates {
            if !cand.id.is_empty() && seen_ids.insert(cand.id.clone()) {
                deduped.push(cand);
            }
        }
        if deduped.is_empty() {
            return Self::default();
        }
        let labels = generate_prefix_free_hint_labels(deduped.len(), alphabet);
        let mut targets = Vec::with_capacity(deduped.len());
        let mut by_id = HashMap::with_capacity(deduped.len());
        let mut targets_hash = 0xcbf2_9ce4_8422_2325u64;
        for (idx, (cand, label)) in deduped.into_iter().zip(labels).enumerate() {
            for b in cand.id.bytes().chain(std::iter::once(0xff)).chain(label.bytes()) {
                targets_hash ^= u64::from(b);
                targets_hash = targets_hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
            by_id.insert(cand.id.clone(), idx);
            targets.push(HintTarget {
                label,
                id: cand.id,
                action: cand.action,
            });
        }
        Self {
            active: true,
            tab_id,
            typed: String::new(),
            targets,
            by_id,
            targets_hash,
        }
    }

    /// Cancels `HintMode` and clears all ephemeral targets and typed prefix.
    pub fn cancel(&mut self) {
        self.active = false;
        self.tab_id = None;
        self.typed.clear();
        self.targets.clear();
        self.by_id.clear();
        self.targets_hash = 0;
    }

    /// Feeds a lowercase ASCII character into `HintMode`, returning whether a target matched,
    /// a prefix narrowed, or the mode cancelled on a non-matching key.
    pub fn push_char(&mut self, ch: char, kind: HintActivationKind) -> HintKeyOutcome {
        if !self.active {
            return HintKeyOutcome::Cancelled;
        }
        let lower = ch.to_ascii_lowercase();
        if !lower.is_ascii_lowercase() && !lower.is_ascii_digit() {
            self.cancel();
            return HintKeyOutcome::Cancelled;
        }
        self.typed.push(lower);
        if let Some(exact) = self.targets.iter().find(|t| t.label == self.typed).cloned() {
            self.cancel();
            return HintKeyOutcome::Matched {
                target: exact,
                kind,
            };
        }
        if self.targets.iter().any(|t| t.label.starts_with(&self.typed)) {
            HintKeyOutcome::PrefixMatched
        } else {
            self.cancel();
            HintKeyOutcome::Cancelled
        }
    }

    /// Pops the last typed character (`Backspace`). Returns `true` if a character was removed.
    pub fn pop_char(&mut self) -> bool {
        self.typed.pop().is_some()
    }

    /// Lightweight deterministic state hash for virtual layout cache invalidation.
    /// Returns `0` when `HintMode` is inactive.
    pub fn state_hash(&self) -> u64 {
        if !self.active {
            return 0;
        }
        let mut h = 0x9e37_79b9_7f4a_7c15u64 ^ self.targets_hash ^ (self.targets.len() as u64);
        for b in self.typed.bytes() {
            h = h.rotate_left(7) ^ u64::from(b);
        }
        h | 1
    }

    /// Returns the display badge for a target ID if `HintMode` is active and `id` is tagged.
    pub fn badge_for(&self, id: &str) -> Option<HintBadgeView<'_>> {
        if !self.active {
            return None;
        }
        let &idx = self.by_id.get(id)?;
        let target = self.targets.get(idx)?;
        let matches = target.label.starts_with(&self.typed);
        Some(HintBadgeView {
            label: target.label.as_str(),
            matched_len: if matches { self.typed.len() } else { 0 },
            is_dimmed: !self.typed.is_empty() && !matches,
        })
    }

    /// Returns the number of targets whose label still matches the typed prefix.
    pub fn remaining_count(&self) -> usize {
        if !self.active {
            return 0;
        }
        self.targets
            .iter()
            .filter(|t| t.label.starts_with(&self.typed))
            .count()
    }
}

/// Injects high-contrast inline `[label]` badge spans directly before each tagged link span in
/// `spans` when `hint_mode` is active, dimming labels that no longer match the typed prefix.
/// Contiguous spans sharing the same `link` (e.g. from search-match highlighting splits) only
/// receive a single badge on the first span so link indices stay synchronized with collection.
/// Shared identically by all UI rich-text renderers.
pub fn inject_hint_badges_in_spans<Link: Clone + PartialEq>(
    spans: Vec<crate::RichTextSpan<Link>>,
    hint_mode: Option<&HintModeState>,
    mut id_for_link: impl FnMut(&Link) -> Option<String>,
) -> Vec<crate::RichTextSpan<Link>> {
    let Some(hm) = hint_mode.filter(|h| h.active) else {
        return spans;
    };
    let mut out = Vec::with_capacity(spans.len().saturating_add(8));
    let mut prev_link: Option<Link> = None;
    for span in spans {
        let is_same_as_prev = span.link.is_some() && span.link == prev_link;
        if let Some(ref link) = span.link
            && !is_same_as_prev
            && let Some(id) = id_for_link(link)
            && let Some(badge) = hm.badge_for(&id)
        {
            let style = if badge.is_dimmed {
                crate::RichTextStyle::Muted
            } else {
                crate::RichTextStyle::Callout
            };
            let mut badge_span =
                crate::RichTextSpan::styled(format!("[{}] ", badge.label), style);
            badge_span.bold = !badge.is_dimmed;
            out.push(badge_span);
        }
        prev_link = span.link.clone();
        out.push(span);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_strictly_prefix_free(labels: &[String]) {
        for (i, a) in labels.iter().enumerate() {
            assert!(!a.is_empty(), "hint label must be non-empty");
            for (j, b) in labels.iter().enumerate() {
                if i != j {
                    assert!(
                        !b.starts_with(a.as_str()),
                        "labels must be prefix-free: {a:?} is a prefix of {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn normalize_alphabet_deduplicates_lowercases_and_falls_back() {
        assert_eq!(
            normalize_hint_label_alphabet("A S D f a s !@# "),
            "asdf"
        );
        assert_eq!(
            normalize_hint_label_alphabet("a"),
            DEFAULT_HINT_LABEL_ALPHABET
        );
        assert_eq!(
            normalize_hint_label_alphabet("   !!!  "),
            DEFAULT_HINT_LABEL_ALPHABET
        );
    }

    #[test]
    fn prefix_free_generator_covers_small_medium_and_large_counts() {
        for count in [0, 1, 2, 5, 14, 15, 28, 60, 220] {
            let labels = generate_prefix_free_hint_labels(count, DEFAULT_HINT_LABEL_ALPHABET);
            assert_eq!(labels.len(), count);
            assert_strictly_prefix_free(&labels);
        }
        // With 4-char alphabet "sadf" and 6 targets: first 3 stay 1-char home-row ("s","a","d").
        let six = generate_prefix_free_hint_labels(6, "sadf");
        assert_eq!(six, vec!["s", "a", "d", "fs", "fa", "fd"]);
        assert_strictly_prefix_free(&six);
    }

    #[test]
    fn hint_mode_state_prefix_matching_backspace_cancel_and_modifiers() {
        let cands: Vec<HintCandidate> = (0..6)
            .map(|i| HintCandidate::open_url(format!("u:{i}"), format!("https://example.com/{i}")))
            .collect();
        let mut hm = HintModeState::enter(Some(7), cands, "sadf");
        assert!(hm.active);
        assert_eq!(hm.remaining_count(), 6);
        assert_eq!(hm.badge_for("u:0").map(|b| b.label), Some("s"));
        assert_eq!(hm.badge_for("u:3").map(|b| b.label), Some("fs"));

        // Prefix narrowing on 'f'
        assert_eq!(
            hm.push_char('f', HintActivationKind::Primary),
            HintKeyOutcome::PrefixMatched
        );
        assert_eq!(hm.remaining_count(), 3);
        assert!(hm.badge_for("u:0").expect("badge").is_dimmed);
        let b3 = hm.badge_for("u:3").expect("badge");
        assert!(!b3.is_dimmed);
        assert_eq!(b3.matched_len, 1);

        // Backspace restores all 6
        assert!(hm.pop_char());
        assert_eq!(hm.remaining_count(), 6);

        // Exact match with Shift (Secondary) fires immediately and closes HintMode
        assert_eq!(
            hm.push_char('f', HintActivationKind::Primary),
            HintKeyOutcome::PrefixMatched
        );
        match hm.push_char('a', HintActivationKind::Secondary) {
            HintKeyOutcome::Matched { target, kind } => {
                assert_eq!(target.id, "u:4");
                assert_eq!(kind, HintActivationKind::Secondary);
            }
            other => panic!("expected Matched, got {other:?}"),
        }
        assert!(!hm.active);

        // Non-matching key cancels immediately
        let mut hm2 = HintModeState::enter(
            Some(7),
            vec![HintCandidate::open_url("u:0", "https://example.com")],
            "sadf",
        );
        assert_eq!(
            hm2.push_char('z', HintActivationKind::Primary),
            HintKeyOutcome::Cancelled
        );
        assert!(!hm2.active);
    }
}
