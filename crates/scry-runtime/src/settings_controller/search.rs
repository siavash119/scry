//! Toolkit-free [`SettingsSearch`] engine across global shell and enabled plugin declarative
//! [`SettingsSectionSpec`]s.

use crate::router::{RouterMessage, RuntimeRouter};
use crate::settings_spec::{SettingsCardSpec, SettingsControlSpec, SettingsSectionSpec};

use super::{
    PluginSettingsSummary, SettingsController, ShellSettingsMessage, ordered_settings_sections,
};

/// Per-surface (`SettingsWindow` or `SettingsTab`) live search query and view state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsSearchState {
    pub query: String,
    pub results_active: bool,
}

impl SettingsSearchState {
    /// Returns `true` when the trimmed search query is non-empty.
    pub fn has_query(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Returns `true` when the detail pane should display the unified `SettingsSearch` results
    /// instead of a single selected section.
    pub fn is_showing_results(&self) -> bool {
        self.results_active && self.has_query()
    }

    /// Updates the search query and activates the results view whenever the query is non-empty.
    pub fn set_query(&mut self, query: String) {
        self.results_active = !query.trim().is_empty();
        self.query = query;
    }

    /// Re-activates the search results view when a non-empty query is preserved.
    pub fn show_results(&mut self) {
        if self.has_query() {
            self.results_active = true;
        }
    }

    /// Switches back to a full section view while preserving the query text in the search input.
    pub fn hide_results_keeping_query(&mut self) {
        self.results_active = false;
    }

    /// Clears the query text completely and exits the search results view.
    pub fn clear(&mut self) {
        self.query.clear();
        self.results_active = false;
    }
}

/// Unified action emitted by live interactive controls rendered inside [`SettingsSearchResults`].
#[derive(Debug, Clone)]
pub enum SettingsSearchAction {
    Shell(ShellSettingsMessage),
    Plugin(RouterMessage),
}

/// One matched settings section inside [`SettingsSearchResults`].
#[derive(Debug)]
pub struct SettingsSearchGroup {
    pub section_id: String,
    pub section_title: String,
    pub match_count: usize,
    pub spec: SettingsSectionSpec<SettingsSearchAction>,
}

impl SettingsSearchGroup {
    /// Returns a formatted match-count pill label (e.g. `"1 match"` or `"4 matches"`).
    pub fn match_count_label(&self) -> String {
        if self.match_count == 1 {
            "1 match".to_string()
        } else {
            format!("{} matches", self.match_count)
        }
    }
}

/// Live-filtered, directly interactive `SettingsSearch` results grouped by section.
#[derive(Debug)]
pub struct SettingsSearchResults {
    pub query: String,
    pub total_matches: usize,
    pub groups: Vec<SettingsSearchGroup>,
}

impl SettingsSearchResults {
    pub fn empty(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            total_matches: 0,
            groups: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub fn section_count(&self) -> usize {
        self.groups.len()
    }

    /// Returns a formatted summary header (e.g. `"5 matches across 2 sections for \"scroll\""`).
    pub fn summary_label(&self) -> String {
        let match_word = if self.total_matches == 1 {
            "match"
        } else {
            "matches"
        };
        let sec_word = if self.section_count() == 1 {
            "section"
        } else {
            "sections"
        };
        format!(
            "{} {match_word} across {} {sec_word} for \"{}\"",
            self.total_matches,
            self.section_count(),
            self.query.trim(),
        )
    }
}

/// Resolves a human-readable section title (with plugin prefix for plugin sections, e.g.
/// `"4chan / 8chan · Reading & Thread Updates"`) for any normalized settings section identifier.
pub fn settings_section_display_title(
    section_id: &str,
    plugins: &[PluginSettingsSummary],
) -> String {
    match section_id {
        "appearance" => "Appearance".to_string(),
        "media" => "Media & Playback".to_string(),
        "screenshots" => "Screenshots".to_string(),
        "keybindings" => "Keybindings".to_string(),
        "privacy" => "Session & Privacy".to_string(),
        "plugins" => "Plugins".to_string(),
        "backup" => "Backup & Reset".to_string(),
        other => {
            if let Some((pid, sec)) = other.split_once(':')
                && let Some(plug) = plugins.iter().find(|p| p.plugin_id == pid)
                && let Some((_, label)) = plug.sections.iter().find(|(s, _)| s == sec)
            {
                return format!("{} · {}", plug.plugin_name, label);
            }
            other.to_string()
        }
    }
}

/// Returns the ordered list of section IDs for `SettingsSearch`: standard rail order with
/// `"keybindings"` placed last so normal settings are never buried under keybinding matches.
pub fn ordered_search_sections(
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
) -> Vec<String> {
    let mut sections = ordered_settings_sections(is_standalone, plugins);
    if let Some(pos) = sections.iter().position(|s| s == "keybindings") {
        let kb = sections.remove(pos);
        sections.push(kb);
    }
    sections
}

fn push_haystack_piece(buf: &mut String, piece: &str) {
    let trimmed = piece.trim();
    if trimmed.is_empty() {
        return;
    }
    if !buf.is_empty() {
        buf.push(' ');
    }
    buf.push_str(&trimmed.to_lowercase());
}

fn all_tokens_match(haystack_lower: &str, tokens: &[String]) -> bool {
    tokens.iter().all(|tok| haystack_lower.contains(tok.as_str()))
}

fn append_control_searchable_text<M>(ctrl: &SettingsControlSpec<M>, buf: &mut String) {
    match ctrl {
        SettingsControlSpec::Toggle {
            label, description, ..
        } => {
            push_haystack_piece(buf, label);
            if let Some(d) = description {
                push_haystack_piece(buf, d);
            }
        }
        SettingsControlSpec::Stepper {
            label,
            description,
            extra_chips,
            ..
        } => {
            push_haystack_piece(buf, label);
            if let Some(d) = description {
                push_haystack_piece(buf, d);
            }
            for chip in extra_chips {
                push_haystack_piece(buf, &chip.label);
            }
        }
        SettingsControlSpec::TextInput {
            label,
            description,
            placeholder,
            trailing_button,
            ..
        } => {
            push_haystack_piece(buf, label);
            if let Some(d) = description {
                push_haystack_piece(buf, d);
            }
            push_haystack_piece(buf, placeholder);
            if let Some(tb) = trailing_button {
                push_haystack_piece(buf, &tb.label);
            }
        }
        SettingsControlSpec::InputRow {
            fields,
            trailing_buttons,
        } => {
            for fld in fields {
                if let Some(l) = &fld.label {
                    push_haystack_piece(buf, l);
                }
                push_haystack_piece(buf, &fld.placeholder);
            }
            for btn in trailing_buttons {
                push_haystack_piece(buf, &btn.label);
            }
        }
        SettingsControlSpec::SegmentedChoices {
            label,
            description,
            options,
            trailing_badges,
            ..
        } => {
            if let Some(l) = label {
                push_haystack_piece(buf, l);
            }
            if let Some(d) = description {
                push_haystack_piece(buf, d);
            }
            for opt in options {
                push_haystack_piece(buf, &opt.label);
                if let Some(b) = &opt.badge {
                    push_haystack_piece(buf, b);
                }
            }
            for badge in trailing_badges {
                push_haystack_piece(buf, &badge.label);
            }
        }
        SettingsControlSpec::Dropdown {
            label,
            description,
            selected,
            placeholder,
            ..
        } => {
            push_haystack_piece(buf, label);
            if let Some(d) = description {
                push_haystack_piece(buf, d);
            }
            if let Some(s) = selected {
                push_haystack_piece(buf, s);
            }
            push_haystack_piece(buf, placeholder);
        }
        SettingsControlSpec::ImagePreviewRow {
            label,
            description,
            images,
        } => {
            push_haystack_piece(buf, label);
            if let Some(d) = description {
                push_haystack_piece(buf, d);
            }
            for (_, img_label) in images {
                push_haystack_piece(buf, img_label);
            }
        }
        SettingsControlSpec::PathRow(data) => {
            push_haystack_piece(buf, &data.label);
            if let Some(d) = &data.description {
                push_haystack_piece(buf, d);
            }
            push_haystack_piece(buf, &data.placeholder);
        }
        SettingsControlSpec::TextArea {
            label,
            description,
            summary_badge,
            placeholder,
            footer_caption,
            ..
        } => {
            if let Some(l) = label {
                push_haystack_piece(buf, l);
            }
            if let Some(d) = description {
                push_haystack_piece(buf, d);
            }
            if let Some(b) = summary_badge {
                push_haystack_piece(buf, b);
            }
            push_haystack_piece(buf, placeholder);
            if let Some(f) = footer_caption {
                push_haystack_piece(buf, f);
            }
        }
        SettingsControlSpec::StatusBadges { badges } => {
            for badge in badges {
                push_haystack_piece(buf, &badge.label);
            }
        }
        SettingsControlSpec::InfoCallout {
            text,
            trailing_button,
            ..
        } => {
            push_haystack_piece(buf, text);
            if let Some(tb) = trailing_button {
                push_haystack_piece(buf, &tb.label);
            }
        }
        SettingsControlSpec::ButtonRow {
            label,
            description,
            buttons,
        } => {
            if let Some(l) = label {
                push_haystack_piece(buf, l);
            }
            if let Some(d) = description {
                push_haystack_piece(buf, d);
            }
            for btn in buttons {
                push_haystack_piece(buf, &btn.label);
            }
        }
        SettingsControlSpec::ColorHexRow {
            label, description, ..
        } => {
            push_haystack_piece(buf, label);
            if let Some(d) = description {
                push_haystack_piece(buf, d);
            }
        }
        SettingsControlSpec::SectionHeader { title } => {
            push_haystack_piece(buf, title);
        }
        SettingsControlSpec::KeybindCaptureRow {
            label,
            description,
            sequences,
            csv_value,
            ..
        } => {
            push_haystack_piece(buf, label);
            if let Some(d) = description {
                push_haystack_piece(buf, d);
            }
            for seq in sequences {
                push_haystack_piece(buf, seq);
            }
            push_haystack_piece(buf, csv_value);
        }
    }
}

fn filter_card_for_search<M>(
    card: SettingsCardSpec<M>,
    section_title_lower: &str,
    tokens: &[String],
) -> Option<(SettingsCardSpec<M>, usize)> {
    let mut header_haystack = section_title_lower.to_string();
    push_haystack_piece(&mut header_haystack, &card.title);
    if let Some(sub) = &card.subtitle {
        push_haystack_piece(&mut header_haystack, sub);
    }

    // If the card title/subtitle + section title already satisfies every token, keep the entire
    // card unchanged so full card context (callouts, action rows, etc.) is preserved.
    if all_tokens_match(&header_haystack, tokens) {
        let count = card
            .controls
            .iter()
            .filter(|c| !matches!(c, SettingsControlSpec::SectionHeader { .. }))
            .count()
            .max(1);
        return Some((card, count));
    }

    let mut matched_controls: Vec<SettingsControlSpec<M>> = Vec::new();
    let mut pending_header: Option<SettingsControlSpec<M>> = None;
    let mut active_header_title = String::new();
    let mut match_count = 0usize;

    for ctrl in card.controls {
        if let SettingsControlSpec::SectionHeader { ref title } = ctrl {
            active_header_title = title.to_lowercase();
            pending_header = Some(ctrl);
            continue;
        }

        let mut ctrl_haystack = header_haystack.clone();
        if !active_header_title.is_empty() {
            push_haystack_piece(&mut ctrl_haystack, &active_header_title);
        }
        append_control_searchable_text(&ctrl, &mut ctrl_haystack);

        if all_tokens_match(&ctrl_haystack, tokens) {
            if let Some(hdr) = pending_header.take() {
                matched_controls.push(hdr);
            }
            matched_controls.push(ctrl);
            match_count += 1;
        }
    }

    if match_count == 0 {
        return None;
    }

    Some((
        SettingsCardSpec {
            id: card.id,
            title: card.title,
            subtitle: card.subtitle,
            reset_action: card.reset_action,
            controls: matched_controls,
        },
        match_count,
    ))
}

impl SettingsController {
    /// Returns the `SettingsSearch` state for the standalone `SettingsWindow`.
    pub fn window_search(&self) -> &SettingsSearchState {
        &self.window_search
    }

    /// Returns the `SettingsSearch` state for the in-window `SettingsTab`.
    pub fn tab_search(&self) -> &SettingsSearchState {
        &self.tab_search
    }

    /// Returns the `SettingsSearch` state for either `SettingsWindow` (`is_window = true`) or
    /// `SettingsTab` (`is_window = false`).
    pub fn search_state(&self, is_window: bool) -> &SettingsSearchState {
        if is_window {
            &self.window_search
        } else {
            &self.tab_search
        }
    }

    /// Mutable accessor for either `SettingsWindow` (`is_window = true`) or `SettingsTab`
    /// (`is_window = false`) search state.
    pub fn search_state_mut(&mut self, is_window: bool) -> &mut SettingsSearchState {
        if is_window {
            &mut self.window_search
        } else {
            &mut self.tab_search
        }
    }

    /// Unified `Esc` precedence handler for `SettingsWindow` and `SettingsTab`:
    /// 1. Cancel active keybind recording for this surface.
    /// 2. Cancel pending reset confirmation banner.
    /// 3. Clear active `SettingsSearch` query (without closing `SettingsWindow`).
    ///
    /// Returns `true` if `Esc` was consumed by one of the above; `false` if the caller may fall
    /// through to normal `Esc` behavior (such as closing `SettingsWindow`).
    pub fn handle_settings_escape(&mut self, from_window: bool) -> bool {
        if self.cancel_keybind_recording_for_surface(from_window) {
            return true;
        }
        if self.cancel_pending_reset() {
            return true;
        }
        let search = self.search_state_mut(from_window);
        if search.has_query() {
            search.clear();
            return true;
        }
        false
    }

    /// Searches all global shell and enabled plugin declarative settings sections for `query`,
    /// returning live interactive [`SettingsSearchResults`] ordered with `"keybindings"` last.
    pub fn search_settings(&self, query: &str, router: &RuntimeRouter) -> SettingsSearchResults {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return SettingsSearchResults::empty(query);
        }
        let tokens: Vec<String> = trimmed
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        if tokens.is_empty() {
            return SettingsSearchResults::empty(query);
        }

        let plugins = router.settings_summaries(&self.settings, self.profile.is_standalone);
        let section_ids = ordered_search_sections(self.profile.is_standalone, &plugins);

        let mut groups = Vec::new();
        let mut total_matches = 0usize;

        for sec_id in section_ids {
            let section_title = settings_section_display_title(&sec_id, &plugins);
            let mut section_title_lower = String::new();
            push_haystack_piece(&mut section_title_lower, &section_title);
            // Also include the raw plugin_id / section slug so queries like "chan font" or
            // "x cache" match cleanly even when the display name differs.
            if let Some((pid, sub)) = sec_id.split_once(':') {
                push_haystack_piece(&mut section_title_lower, pid);
                push_haystack_piece(&mut section_title_lower, sub);
            } else {
                push_haystack_piece(&mut section_title_lower, &sec_id);
            }

            let raw_spec: SettingsSectionSpec<SettingsSearchAction> = if sec_id == "keybindings" {
                self.build_keybindings_spec_for_search(&plugins)
                    .map(SettingsSearchAction::Shell)
            } else if sec_id.contains(':') {
                router
                    .plugin_settings_section_spec(&sec_id, &self.settings, self.profile.is_standalone)
                    .unwrap_or_default()
                    .map(SettingsSearchAction::Plugin)
            } else {
                self.global_section_spec(&sec_id, router)
                    .map(SettingsSearchAction::Shell)
            };

            let mut matched_cards = Vec::new();
            let mut sec_matches = 0usize;
            for card in raw_spec.cards {
                if let Some((filtered_card, count)) =
                    filter_card_for_search(card, &section_title_lower, &tokens)
                {
                    matched_cards.push(filtered_card);
                    sec_matches += count;
                }
            }

            if sec_matches > 0 {
                total_matches += sec_matches;
                groups.push(SettingsSearchGroup {
                    section_id: sec_id,
                    section_title,
                    match_count: sec_matches,
                    spec: SettingsSectionSpec::new(matched_cards),
                });
            }
        }

        SettingsSearchResults {
            query: query.to_string(),
            total_matches,
            groups,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::ShellProfile;
    use crate::settings_spec::{SettingsButtonSpec, SettingsCardSpec, SettingsTone};
    use scry_core::TestSandbox;
    use std::sync::Arc;

    #[test]
    fn test_settings_search_state_lifecycle_preserves_query_on_jump() {
        let mut st = SettingsSearchState::default();
        assert!(!st.has_query());
        assert!(!st.is_showing_results());

        st.set_query("timestamp".to_string());
        assert!(st.has_query());
        assert!(st.is_showing_results());

        // Jump to section preserves query text while hiding results view
        st.hide_results_keeping_query();
        assert!(st.has_query());
        assert_eq!(st.query, "timestamp");
        assert!(!st.is_showing_results());

        // Back to search results re-activates results view
        st.show_results();
        assert!(st.is_showing_results());

        // Clear wipes query and exits results view
        st.clear();
        assert!(!st.has_query());
        assert!(!st.is_showing_results());
        assert!(st.query.is_empty());
    }

    #[test]
    fn test_settings_search_multi_token_and_keybindings_last_ordering() {
        let sandbox = TestSandbox::new("settings_search_order");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let ctrl = SettingsController::load(profile);
        let router = RuntimeRouter::new();

        // "scroll" matches both Appearance ("Smooth Wheel Scrolling") and Keybindings rows.
        // Appearance MUST come before Keybindings (Q11).
        let res = ctrl.search_settings("scroll", &router);
        assert!(
            res.total_matches >= 2,
            "expected matches in appearance and keybindings, got {}",
            res.total_matches
        );
        let sec_ids: Vec<&str> = res.groups.iter().map(|g| g.section_id.as_str()).collect();
        assert!(
            sec_ids.contains(&"appearance") && sec_ids.contains(&"keybindings"),
            "expected both appearance and keybindings in {sec_ids:?}"
        );
        assert_eq!(
            sec_ids.last().copied(),
            Some("keybindings"),
            "keybindings must always be ordered last in SettingsSearch results: {sec_ids:?}"
        );

        // Multi-token AND across section + control label: "appearance timestamp"
        let ts_res = ctrl.search_settings("appearance timestamp", &router);
        assert_eq!(ts_res.groups.len(), 1);
        assert_eq!(ts_res.groups[0].section_id, "appearance");
        assert!(ts_res.total_matches >= 1);

        // Local Keybindings filter must NOT hide keybindings from global SettingsSearch (Q4)
        let mut ctrl_filtered = ctrl.clone();
        ctrl_filtered.set_keybind_filter_query("zzz_no_such_local_filter");
        let kb_res = ctrl_filtered.search_settings("scroll", &router);
        assert!(
            kb_res.groups.iter().any(|g| g.section_id == "keybindings"),
            "global SettingsSearch must ignore Keybindings-local filter query"
        );
    }

    #[test]
    fn test_filter_card_for_search_header_vs_control_granularity_and_section_header() {
        let card: SettingsCardSpec<u8> = SettingsCardSpec::new(
            "Scrolling & Navigation",
            vec![
                SettingsControlSpec::InfoCallout {
                    id: None,
                    text: "Unrelated callout note".to_string(),
                    tone: SettingsTone::Muted,
                    trailing_button: None,
                },
                SettingsControlSpec::SectionHeader {
                    title: "Stream".to_string(),
                },
                SettingsControlSpec::Toggle {
                    id: None,
                    label: "Smooth Wheel Scrolling".to_string(),
                    description: Some("Interpolate wheel deltas".to_string()),
                    value: true,
                    enabled: true,
                    on_toggle: Arc::new(|_| 1),
                },
                SettingsControlSpec::ButtonRow {
                    label: None,
                    description: None,
                    buttons: vec![SettingsButtonSpec::secondary("Rebuild Cache", 2)],
                },
            ],
        );

        // Control-level match: keeps immediate SectionHeader + matched control, drops unrelated callout/button
        let (filtered, count) = filter_card_for_search(
            card,
            "appearance",
            &["smooth".to_string(), "wheel".to_string()],
        )
        .expect("should match Smooth Wheel Scrolling");
        assert_eq!(count, 1);
        assert_eq!(filtered.controls.len(), 2);
        assert!(matches!(
            filtered.controls[0],
            SettingsControlSpec::SectionHeader { ref title } if title == "Stream"
        ));
        assert!(matches!(
            filtered.controls[1],
            SettingsControlSpec::Toggle { ref label, .. } if label == "Smooth Wheel Scrolling"
        ));

        // Card-header match: keeps entire card unchanged (including callout & button row)
        let card2: SettingsCardSpec<u8> = SettingsCardSpec::new(
            "Cookie Import",
            vec![
                SettingsControlSpec::InfoCallout {
                    id: None,
                    text: "Helper explanation".to_string(),
                    tone: SettingsTone::Muted,
                    trailing_button: None,
                },
                SettingsControlSpec::ButtonRow {
                    label: None,
                    description: None,
                    buttons: vec![SettingsButtonSpec::secondary("Import Now", 3)],
                },
            ],
        );
        let (full_card, full_count) =
            filter_card_for_search(card2, "privacy", &["cookie".to_string()])
                .expect("card header should match");
        assert_eq!(full_count, 2);
        assert_eq!(full_card.controls.len(), 2);
    }

    #[test]
    fn test_handle_settings_escape_precedence_and_surface_isolation() {
        let sandbox = TestSandbox::new("settings_search_esc");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let mut ctrl = SettingsController::load(profile);

        ctrl.search_state_mut(true).set_query("theme".to_string());
        ctrl.search_state_mut(false).set_query("cookie".to_string());

        // Esc on SettingsWindow clears only window_search, leaving tab_search untouched
        assert!(ctrl.handle_settings_escape(true));
        assert!(!ctrl.window_search().has_query());
        assert_eq!(ctrl.tab_search().query, "cookie");

        // Second Esc on SettingsWindow with empty query returns false (caller may close window)
        assert!(!ctrl.handle_settings_escape(true));
    }

    #[test]
    fn test_settings_search_standalone_profile_excludes_plugins_section() {
        let sandbox = TestSandbox::new("settings_search_standalone");
        let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", true, sandbox.path());
        let ctrl = SettingsController::load(profile);
        let router = RuntimeRouter::new();

        // Standalone profiles have no "plugins" management section
        let res = ctrl.search_settings("plugins", &router);
        assert!(
            !res.groups.iter().any(|g| g.section_id == "plugins"),
            "standalone profile SettingsSearch must exclude 'plugins' section"
        );
    }
}
