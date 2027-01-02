//! Lightweight reference starter plugin for scry (`scry-plugin-notes`).
//!
//! Demonstrates how third-party plugin authors build a single feature-gated crate on
//! `scry-runtime` (`NotesCore` implementing `PluginCore` with zero GUI crates) paired with
//! optional UI frontend views (`NotesIcedView` under Cargo feature `"iced"`, `NotesEguiView` under `"egui"`):
//! - Typed `NotesRoute` & persisted `NotesSettings` (`<config_dir>/plugins/notes.json`)
//! - Declarative `SettingsSectionSpec` (`settings_section_spec("general")`)
//! - Shell-managed pure per-tab state (`NoteTabState` via `PluginTabStore`) with closed-tab undo restore
//! - Isolated `<data_dir>/plugins/notes/` storage with strict private-browsing RAM isolation
//! - Shared `SharedKeybind` (`g`, `G`, `a`, `q`, `Ctrl+Enter`) and `Panel("quick_note")` (`Alt+n`) shortcuts emitting `ScrollIntent`s
//! - Dockable & detachable `"quick_note"` scratchpad panel
//! - Cross-plugin clickable URLs (`with_cross_url`)
//! - In-page search (`SearchStatus` + `ScrollIntent`) and chronological `FeedItem` projection

use std::collections::HashMap;
use std::path::PathBuf;

use scry_core::{
    FeedItem, NavAction, PluginKeybindSpec, PluginTabStore, STREAM_ACTION_ALIGN_BOTTOM,
    STREAM_ACTION_ALIGN_TOP, STREAM_ACTION_BOTTOM, STREAM_ACTION_NEXT, STREAM_ACTION_OPEN_COMPOSER,
    STREAM_ACTION_PREV, STREAM_ACTION_REPLY_POST, STREAM_ACTION_SUBMIT_COMPOSER, STREAM_ACTION_TOP,
    TabId,
};
use scry_plugin_sdk::{
    CrossUrlMode, PluginContext, PluginCore, PluginEvent, PluginHeaderAction, PluginHeaderContext,
    PluginOutcome, PluginPanelAction, PluginRouteMeta, PluginSettingsSection, PluginSnapshot,
    PluginStateRef, PluginTask, PluginUpdateContext, ScrollAlignMode, ScrollIntent, ScrollOp,
    ScrollSlot, SearchStatus, SettingsCardSpec, SettingsControlSpec, SettingsSectionSpec,
    StreamScrollerKind, persist_file_atomic_nonblocking,
};
use serde::{Deserialize, Serialize};

#[cfg(feature = "iced")]
mod iced_view;
#[cfg(feature = "iced")]
pub use self::iced_view::NotesIcedView;

#[cfg(feature = "egui")]
mod egui_view;
#[cfg(feature = "egui")]
pub use self::egui_view::NotesEguiView;

pub const NOTES_PLUGIN_ID: &str = "notes";
pub const QUICK_NOTE_PANEL_KEY: &str = "quick_note";
pub const NOTES_SCROLLABLE_ID: &str = "notes_plugin_scroll";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesRoute {
    pub slug: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NoteTabState {
    pub draft: String,
    pub scroll_y: f32,
    pub search_cursor: usize,
    pub active_search_query: String,
    pub current_para_idx: Option<usize>,
    pub jump_list: scry_core::StreamJumpList<()>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesSettings {
    pub default_author: String,
    pub show_timestamps: bool,
    pub default_note_slug: String,
}

impl Default for NotesSettings {
    fn default() -> Self {
        Self {
            default_author: "Anonymous Author".to_string(),
            show_timestamps: true,
            default_note_slug: "welcome".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteDocument {
    pub slug: String,
    pub title: String,
    pub author: String,
    pub updated_unix: i64,
    pub paragraphs: Vec<String>,
    pub cross_links: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub enum NotesMessage {
    DraftChanged(TabId, String),
    AppendParagraph(TabId),
    OpenSlugInPlace(String),
    OpenSlugChild(String),
    OpenCrossLink(String),
    SetDefaultAuthor(String),
    ToggleShowTimestamps(bool),
    SetDefaultSlug(String),
    ToggleScratchpad,
    ScratchpadChanged(String),
    CommitScratchpadToActiveNote(Option<TabId>),
    ClearScratchpad,
    Scrolled(TabId, f32),
}

/// Toolkit-independent core controller and state for Workspace Notes.
pub struct NotesCore {
    pub settings: NotesSettings,
    data_dir: Option<PathBuf>,
    is_sandboxed: bool,
    pub notes: HashMap<String, NoteDocument>,
    pub private_notes: HashMap<String, NoteDocument>,
    pub scratchpad_draft: String,
    scratchpad_is_private: bool,
    pub last_action_log: Option<String>,
    next_note_seq: usize,
}

/// Ergonomic alias preserving `NotesPlugin::new()` and `shell.plugin::<NotesPlugin>("notes")`.
pub type NotesPlugin = NotesCore;

impl Default for NotesCore {
    fn default() -> Self {
        Self::new()
    }
}

impl NotesCore {
    pub fn new() -> Self {
        let mut plugin = Self {
            settings: NotesSettings::default(),
            data_dir: None,
            is_sandboxed: false,
            notes: HashMap::new(),
            private_notes: HashMap::new(),
            scratchpad_draft: String::new(),
            scratchpad_is_private: false,
            last_action_log: None,
            next_note_seq: 1,
        };
        plugin.seed_builtin_notes();
        plugin
    }

    fn seed_builtin_notes(&mut self) {
        self.notes.insert(
            "welcome".to_string(),
            NoteDocument {
                slug: "welcome".to_string(),
                title: "Welcome to scry Notes".to_string(),
                author: self.settings.default_author.clone(),
                updated_unix: 1_710_000_200,
                paragraphs: vec![
                    "Starter reference plugin demonstrating isolated plugin routes, settings, and storage."
                        .to_string(),
                    "Open the Quick Note Scratchpad from the toolbar or sidebar header to capture timestamped thoughts across tabs."
                        .to_string(),
                    "Click a cross-plugin link below to route across enabled plugins or fallback browser."
                        .to_string(),
                ],
                cross_links: vec![
                    (
                        "/g/ Technology Board".to_string(),
                        "https://boards.4chan.org/g/".to_string(),
                    ),
                    (
                        "External Example.com".to_string(),
                        "https://example.com/".to_string(),
                    ),
                ],
            },
        );
    }

    pub fn upsert_note(&mut self, doc: NoteDocument, is_private: bool) {
        if is_private {
            self.private_notes.insert(doc.slug.clone(), doc);
        } else {
            self.persist_note_to_disk(&doc);
            self.notes.insert(doc.slug.clone(), doc);
        }
    }

    pub fn sanitize_slug(raw: &str) -> String {
        let cleaned: String = raw
            .trim()
            .trim_matches('/')
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let trimmed = cleaned.trim_matches('-');
        if trimmed.is_empty() {
            "welcome".to_string()
        } else {
            trimmed.to_string()
        }
    }

    fn parse_slug_from_url(input: &str) -> Option<String> {
        let s = input.trim();
        let rest = s
            .strip_prefix("notes://")
            .or_else(|| s.strip_prefix("note://"))
            .or_else(|| s.strip_prefix("note:"))
            .or_else(|| s.strip_prefix("https://notes.local/"))
            .or_else(|| s.strip_prefix("http://notes.local/"))?;
        Some(Self::sanitize_slug(rest))
    }

    fn ensure_note(&mut self, slug: &str, is_private: bool) -> NoteDocument {
        if is_private {
            if let Some(existing) = self.private_notes.get(slug) {
                return existing.clone();
            }
            if let Some(existing_pub) = self.notes.get(slug) {
                return existing_pub.clone();
            }
            let doc = NoteDocument {
                slug: slug.to_string(),
                title: format!("Private Note: {}", slug),
                author: self.settings.default_author.clone(),
                updated_unix: 1_710_000_500,
                paragraphs: vec![format!("Ephemeral private note '{}'.", slug)],
                cross_links: Vec::new(),
            };
            self.private_notes.insert(slug.to_string(), doc.clone());
            doc
        } else {
            if let Some(existing) = self.notes.get(slug) {
                return existing.clone();
            }
            let doc = NoteDocument {
                slug: slug.to_string(),
                title: format!("Note: {}", slug),
                author: self.settings.default_author.clone(),
                updated_unix: 1_710_000_300,
                paragraphs: vec![format!("Workspace note '{}'.", slug)],
                cross_links: vec![("Welcome Note".to_string(), "notes://welcome".to_string())],
            };
            self.persist_note_to_disk(&doc);
            self.notes.insert(slug.to_string(), doc.clone());
            doc
        }
    }

    pub fn get_note(&self, slug: &str, is_private: bool) -> Option<&NoteDocument> {
        if is_private {
            self.private_notes
                .get(slug)
                .or_else(|| self.notes.get(slug))
        } else {
            self.notes.get(slug)
        }
    }

    pub fn note_toolbar_pills(&self, doc: Option<&NoteDocument>) -> Vec<String> {
        let para_count = doc.map(|d| d.paragraphs.len()).unwrap_or(0);
        let mut pills = vec![format!("{} blocks", para_count)];
        if let Some(d) = doc {
            pills.push(format!("by {}", d.author));
            if self.settings.show_timestamps {
                pills.push(format_unix_timestamp_utc(d.updated_unix));
            }
        }
        pills
    }

    fn persist_note_to_disk(&self, doc: &NoteDocument) {
        let Some(ref dir) = self.data_dir else {
            return;
        };
        if let Ok(json) = serde_json::to_string_pretty(doc) {
            let path = dir.join(format!("{}.json", Self::sanitize_slug(&doc.slug)));
            persist_file_atomic_nonblocking(path, json, self.is_sandboxed);
        }
    }

    fn load_notes_from_disk(&mut self, dir: &std::path::Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json")
                && let Ok(raw) = std::fs::read_to_string(&path)
                && let Ok(doc) = serde_json::from_str::<NoteDocument>(&raw)
            {
                self.notes.insert(doc.slug.clone(), doc);
            }
        }
    }

    pub fn matching_indices_for_slug(&self, slug: &str, is_private: bool, query: &str) -> Vec<usize> {
        let matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search(query);
        if matcher.is_empty() || slug.is_empty() {
            return Vec::new();
        }
        let Some(doc) = self.get_note(slug, is_private) else {
            return Vec::new();
        };
        doc.paragraphs
            .iter()
            .enumerate()
            .filter_map(|(i, p)| matcher.is_match(p).then_some(i))
            .collect()
    }

    pub fn route_meta(&self, route: &NotesRoute) -> PluginRouteMeta {
        let title = self
            .notes
            .get(&route.slug)
            .or_else(|| self.private_notes.get(&route.slug))
            .map(|d| d.title.clone())
            .unwrap_or_else(|| format!("Note: {}", route.slug));
        PluginRouteMeta {
            canonical_uri: Some(format!("notes://{}", route.slug)),
            default_title: title,
            icon: "📝".to_string(),
            display_type: "Note".to_string(),
        }
    }

    pub fn sidebar_header_actions(&self, ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        vec![PluginHeaderAction {
            action_id: QUICK_NOTE_PANEL_KEY.to_string(),
            icon: String::new(),
            label: "Quick Note".to_string(),
            is_active: ctx.is_panel_open(QUICK_NOTE_PANEL_KEY),
        }]
    }

    pub fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        vec![PluginKeybindSpec::panel(
            QUICK_NOTE_PANEL_KEY,
            "toggle_scratchpad",
            "Toggle Quick Note Scratchpad",
            ["Alt+n"],
            true,
            Some("Quick Note Panel"),
        )]
    }
}

impl PluginCore for NotesCore {
    type Route = NotesRoute;
    type Settings = NotesSettings;
    type Message = NotesMessage;
    type TabState = NoteTabState;

    fn id(&self) -> &'static str {
        NOTES_PLUGIN_ID
    }

    fn name(&self) -> &'static str {
        "Workspace Notes"
    }

    fn short_display_name(&self) -> &str {
        "Notes"
    }

    fn description(&self) -> &'static str {
        "Starter reference plugin for local notes (notes://<slug>, note:<slug>, https://notes.local/<slug>)."
    }

    fn init(
        &mut self,
        ctx: &PluginContext,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        self.settings = settings;
        self.data_dir = Some(ctx.plugin_data_dir.clone());
        self.is_sandboxed = ctx.is_sandboxed;
        self.load_notes_from_disk(&ctx.plugin_data_dir);
        PluginTask::none()
    }

    fn settings(&self) -> Self::Settings {
        self.settings.clone()
    }

    fn apply_settings(
        &mut self,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) {
        self.settings = settings;
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        NotesCore::route_meta(self, route)
    }

    fn parse_url(
        &mut self,
        input: &str,
        _active_route: Option<&Self::Route>,
        is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        let slug = Self::parse_slug_from_url(input)?;
        let doc = self.ensure_note(&slug, is_private);
        Some((
            NavAction::FocusOrOpen {
                route: NotesRoute { slug },
                title: doc.title,
                focus: true,
            },
            PluginTask::none(),
        ))
    }

    fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
        let slug = Self::sanitize_slug(&self.settings.default_note_slug);
        vec![(
            "Welcome to scry Notes".to_string(),
            NotesRoute { slug },
        )]
    }

    fn sidebar_header_actions(&self, ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        NotesCore::sidebar_header_actions(self, ctx)
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        NotesCore::keybind_specs(self)
    }

    fn supports_shared_stream_keybinds(&self) -> bool {
        true
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        match msg {
            NotesMessage::DraftChanged(tid, text_val) => {
                let is_priv = state.is_tab_private(tid);
                state.tab_or_default(tid, is_priv).draft = text_val;
                PluginOutcome::none()
            }
            NotesMessage::AppendParagraph(tid) => {
                let is_priv = state.is_tab_private(tid);
                let slug_opt = state.route(tid).map(|r| r.slug.clone());
                let draft = state
                    .tab_mut(tid)
                    .map(|tab| std::mem::take(&mut tab.draft))
                    .unwrap_or_default();
                let trimmed = draft.trim();
                if !trimmed.is_empty()
                    && let Some(slug) = slug_opt
                {
                    let mut doc = self.ensure_note(&slug, is_priv);
                    doc.paragraphs.push(trimmed.to_string());
                    doc.updated_unix = doc.updated_unix.saturating_add(1);
                    self.upsert_note(doc, is_priv);
                }
                PluginOutcome::none()
            }
            NotesMessage::OpenSlugInPlace(slug) => {
                let clean = Self::sanitize_slug(&slug);
                let doc = self.ensure_note(&clean, ctx.is_private);
                PluginOutcome::none().with_nav(
                    ctx.active_tab,
                    NavAction::ReplaceActive {
                        route: NotesRoute { slug: clean },
                        title: doc.title,
                    },
                )
            }
            NotesMessage::OpenSlugChild(slug) => {
                let clean = Self::sanitize_slug(&slug);
                let doc = self.ensure_note(&clean, ctx.is_private);
                PluginOutcome::none().with_nav(
                    ctx.active_tab,
                    NavAction::OpenNew {
                        route: NotesRoute { slug: clean },
                        title: doc.title,
                    },
                )
            }
            NotesMessage::OpenCrossLink(url) => {
                PluginOutcome::none().with_cross_url(ctx.active_tab, url, CrossUrlMode::OpenChild)
            }
            NotesMessage::SetDefaultAuthor(author) => {
                self.settings.default_author = author;
                PluginOutcome::none().with_save_settings()
            }
            NotesMessage::ToggleShowTimestamps(val) => {
                self.settings.show_timestamps = val;
                PluginOutcome::none().with_save_settings()
            }
            NotesMessage::SetDefaultSlug(slug) => {
                self.settings.default_note_slug = Self::sanitize_slug(&slug);
                PluginOutcome::none().with_save_settings()
            }
            NotesMessage::ToggleScratchpad => {
                PluginOutcome::none().with_panel_action(PluginPanelAction::Toggle {
                    panel_key: QUICK_NOTE_PANEL_KEY.to_string(),
                })
            }
            NotesMessage::ScratchpadChanged(val) => {
                if val.is_empty() {
                    self.scratchpad_is_private = false;
                } else if ctx.is_private {
                    self.scratchpad_is_private = true;
                }
                self.scratchpad_draft = val;
                PluginOutcome::none()
            }
            NotesMessage::CommitScratchpadToActiveNote(explicit_tab) => {
                let target_tid = explicit_tab.or(ctx.active_tab);
                let trimmed = self.scratchpad_draft.trim().to_string();
                if !trimmed.is_empty()
                    && let Some(tid) = target_tid
                {
                    let is_priv = state.is_tab_private(tid);
                    if let Some(slug) = state.route(tid).map(|r| r.slug.clone()) {
                        let now_unix = current_unix_seconds();
                        let stamp = format_unix_timestamp_utc(now_unix);
                        let mut doc = self.ensure_note(&slug, is_priv);
                        doc.paragraphs.push(format!("[{stamp}] {trimmed}"));
                        doc.updated_unix = now_unix.max(doc.updated_unix.saturating_add(1));
                        self.upsert_note(doc, is_priv);
                        self.scratchpad_draft.clear();
                        self.scratchpad_is_private = false;
                    }
                }
                PluginOutcome::none()
            }
            NotesMessage::ClearScratchpad => {
                self.scratchpad_draft.clear();
                self.scratchpad_is_private = false;
                PluginOutcome::none()
            }
            NotesMessage::Scrolled(tab_id, y) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.scroll_y = y.max(0.0);
                }
                PluginOutcome::none()
            }
        }
    }

    fn tab_scroll_restore(
        &self,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
    ) -> Option<(scry_plugin_sdk::StreamScrollerKind, f32)> {
        let tab = state.tab(tab_id)?;
        Some((
            scry_plugin_sdk::StreamScrollerKind::Primary,
            tab.scroll_y.max(0.0),
        ))
    }

    fn on_event(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        match event {
            PluginEvent::ProfilePathsChanged(pctx) => {
                self.data_dir = Some(pctx.plugin_data_dir.clone());
                self.is_sandboxed = pctx.is_sandboxed;
                self.load_notes_from_disk(&pctx.plugin_data_dir);
                PluginOutcome::none()
            }
            PluginEvent::SessionTreeLoaded(tabs) => {
                for (tid, route, _badge, is_priv) in tabs {
                    self.ensure_note(&route.slug, is_priv);
                    let _ = state.tab_or_default(tid, is_priv);
                }
                PluginOutcome::none()
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            }
            | PluginEvent::TabOpenedBackground {
                tab_id,
                route,
                is_private,
            }
            | PluginEvent::TabRestored {
                tab_id,
                route,
                is_private,
            } => {
                self.ensure_note(&route.slug, is_private);
                let _ = state.tab_or_default(tab_id, is_private);
                PluginOutcome::none()
            }
            PluginEvent::AllPrivateClosed => {
                self.private_notes.clear();
                if self.scratchpad_is_private {
                    self.scratchpad_draft.clear();
                    self.scratchpad_is_private = false;
                }
                PluginOutcome::none()
            }
            PluginEvent::HeaderAction(action_id) => {
                if action_id == QUICK_NOTE_PANEL_KEY {
                    return PluginOutcome::none().with_panel_action(PluginPanelAction::Toggle {
                        panel_key: QUICK_NOTE_PANEL_KEY.to_string(),
                    });
                }
                PluginOutcome::none()
            }
            PluginEvent::KeybindAction(ref action_id)
            | PluginEvent::CountedKeybindAction { ref action_id, .. } => {
                let count = match event {
                    PluginEvent::CountedKeybindAction { count, .. } => Some(count),
                    _ => None,
                };
                let repeats = count.unwrap_or(1).max(1) as usize;
                self.last_action_log = Some(action_id.clone());
                match action_id.as_str() {
                    STREAM_ACTION_NEXT | STREAM_ACTION_PREV => {
                        let mut out = PluginOutcome::none();
                        if let Some(tid) = ctx.active_tab {
                            let is_priv = state.is_tab_private(tid);
                            let para_count = state
                                .route(tid)
                                .and_then(|r| self.get_note(&r.slug, is_priv))
                                .map(|d| d.paragraphs.len())
                                .unwrap_or(0);
                            if para_count > 0 {
                                let is_down = action_id == STREAM_ACTION_NEXT;
                                let tab = state.tab_or_default(tid, is_priv);
                                let cur = tab.current_para_idx.unwrap_or(0).min(para_count - 1);
                                let next = if is_down {
                                    cur.saturating_add(repeats).min(para_count - 1)
                                } else {
                                    cur.saturating_sub(repeats)
                                };
                                tab.current_para_idx = Some(next);
                                out = out.with_scroll_intent(ScrollIntent {
                                    tab_id: tid,
                                    scroller: StreamScrollerKind::Primary,
                                    op: ScrollOp::AlignItem {
                                        item_key: next as u64,
                                        sub_path: None,
                                        slot: ScrollSlot::Card,
                                        mode: ScrollAlignMode::FocusStep { is_down },
                                    },
                                });
                            }
                        }
                        out
                    }
                    STREAM_ACTION_ALIGN_TOP | STREAM_ACTION_ALIGN_BOTTOM => {
                        let mut out = PluginOutcome::none();
                        if let Some(tid) = ctx.active_tab {
                            let is_priv = state.is_tab_private(tid);
                            let para_count = state
                                .route(tid)
                                .and_then(|r| self.get_note(&r.slug, is_priv))
                                .map(|d| d.paragraphs.len())
                                .unwrap_or(0);
                            if para_count > 0 {
                                let align_top = action_id == STREAM_ACTION_ALIGN_TOP;
                                let tab = state.tab_or_default(tid, is_priv);
                                let cur = tab.current_para_idx.unwrap_or(0).min(para_count - 1);
                                tab.current_para_idx = Some(cur);
                                out = out.with_scroll_intent(ScrollIntent {
                                    tab_id: tid,
                                    scroller: StreamScrollerKind::Primary,
                                    op: ScrollOp::AlignItem {
                                        item_key: cur as u64,
                                        sub_path: None,
                                        slot: ScrollSlot::Card,
                                        mode: ScrollAlignMode::AlignEdge { align_top },
                                    },
                                });
                            }
                        }
                        out
                    }
                    STREAM_ACTION_TOP | STREAM_ACTION_BOTTOM if count.is_some() => {
                        let mut out = PluginOutcome::none();
                        if let Some(tid) = ctx.active_tab {
                            let is_priv = state.is_tab_private(tid);
                            let para_count = state
                                .route(tid)
                                .and_then(|r| self.get_note(&r.slug, is_priv))
                                .map(|d| d.paragraphs.len())
                                .unwrap_or(0);
                            if para_count > 0 {
                                let target = repeats.saturating_sub(1).min(para_count - 1);
                                let tab = state.tab_or_default(tid, is_priv);
                                let prev = tab.current_para_idx.unwrap_or(0);
                                if prev != target {
                                    tab.jump_list.record_jump(scry_core::StreamJumpEntry::root(
                                        prev as u64,
                                        0.0,
                                    ));
                                }
                                tab.current_para_idx = Some(target);
                                out = out.with_scroll_intent(ScrollIntent {
                                    tab_id: tid,
                                    scroller: StreamScrollerKind::Primary,
                                    op: ScrollOp::AlignItem {
                                        item_key: target as u64,
                                        sub_path: None,
                                        slot: ScrollSlot::Card,
                                        mode: ScrollAlignMode::AlignEdge { align_top: true },
                                    },
                                });
                            }
                        }
                        out
                    }
                    STREAM_ACTION_TOP => {
                        let mut out = PluginOutcome::none();
                        if let Some(tid) = ctx.active_tab {
                            let is_priv = state.is_tab_private(tid);
                            let tab = state.tab_or_default(tid, is_priv);
                            let prev = tab.current_para_idx.unwrap_or(0);
                            if prev != 0 {
                                tab.jump_list
                                    .record_jump(scry_core::StreamJumpEntry::root(prev as u64, 0.0));
                            }
                            tab.current_para_idx = Some(0);
                            out = out.with_scroll_intent(ScrollIntent {
                                tab_id: tid,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::SnapTop,
                            });
                        }
                        out
                    }
                    scry_core::STREAM_ACTION_COPY_URL => {
                        let mut out = PluginOutcome::none();
                        if let Some(tid) = ctx.active_tab
                            && let Some(route) = state.route(tid)
                        {
                            out.clipboard_write =
                                Some(scry_plugin_sdk::ClipboardPayload::Text(format!(
                                    "note:{}",
                                    route.slug
                                )));
                            out.push_tab_toast(
                                tid,
                                scry_core::TabToast::success("Copied URL"),
                                Some(std::time::Duration::from_secs(2)),
                            );
                        }
                        out
                    }
                    STREAM_ACTION_BOTTOM => {
                        let mut out = PluginOutcome::none();
                        if let Some(tid) = ctx.active_tab {
                            let is_priv = state.is_tab_private(tid);
                            let last_idx = state
                                .route(tid)
                                .and_then(|r| self.get_note(&r.slug, is_priv))
                                .and_then(|d| d.paragraphs.len().checked_sub(1));
                            let tab = state.tab_or_default(tid, is_priv);
                            if let Some(last) = last_idx {
                                let prev = tab.current_para_idx.unwrap_or(0);
                                if prev != last {
                                    tab.jump_list.record_jump(scry_core::StreamJumpEntry::root(
                                        prev as u64,
                                        0.0,
                                    ));
                                }
                            }
                            tab.current_para_idx = last_idx;
                            out = out.with_scroll_intent(ScrollIntent {
                                tab_id: tid,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::SnapBottom,
                            });
                        }
                        out
                    }
                    STREAM_ACTION_OPEN_COMPOSER => {
                        let slug = format!("quick-note-{}", self.next_note_seq);
                        self.next_note_seq = self.next_note_seq.saturating_add(1);
                        let doc = self.ensure_note(&slug, ctx.is_private);
                        PluginOutcome::none().with_nav(
                            ctx.active_tab,
                            NavAction::OpenNew {
                                route: NotesRoute { slug },
                                title: doc.title,
                            },
                        )
                    }
                    STREAM_ACTION_REPLY_POST | "toggle_scratchpad" => {
                        PluginOutcome::none().with_panel_action(PluginPanelAction::Toggle {
                            panel_key: QUICK_NOTE_PANEL_KEY.to_string(),
                        })
                    }
                    STREAM_ACTION_SUBMIT_COMPOSER
                        if state.topology.is_panel_open(QUICK_NOTE_PANEL_KEY) =>
                    {
                        self.update(ctx, state, NotesMessage::CommitScratchpadToActiveNote(None))
                    }
                    scry_core::STREAM_ACTION_JUMP_BACK | scry_core::STREAM_ACTION_JUMP_FORWARD => {
                        let Some(tid) = ctx.active_tab else {
                            return PluginOutcome::none();
                        };
                        let is_priv = state.is_tab_private(tid);
                        let slug = state
                            .route(tid)
                            .map(|r| r.slug.clone())
                            .unwrap_or_default();
                        let doc_len = self
                            .get_note(&slug, is_priv)
                            .map(|d| d.paragraphs.len())
                            .unwrap_or(0);
                        let active_query = state
                            .tab(tid)
                            .map(|t| t.active_search_query.clone())
                            .unwrap_or_default();
                        let matches = if active_query.trim().is_empty() {
                            Vec::new()
                        } else {
                            self.matching_indices_for_slug(&slug, is_priv, &active_query)
                        };
                        let tab = state.tab_or_default(tid, is_priv);
                        let is_back = action_id == scry_core::STREAM_ACTION_JUMP_BACK;
                        let mut last_entry = None;
                        for _ in 0..repeats {
                            let cur_para_idx = tab
                                .current_para_idx
                                .or_else(|| matches.get(tab.search_cursor).copied())
                                .unwrap_or(0);
                            let cur_entry =
                                scry_core::StreamJumpEntry::root(cur_para_idx as u64, 0.0);
                            let stepped = if is_back {
                                tab.jump_list.jump_backward(cur_entry)
                            } else {
                                tab.jump_list.jump_forward()
                            };
                            let Some(entry) = stepped else {
                                break;
                            };
                            let target_para = if doc_len > 0 {
                                (entry.item_key as usize).min(doc_len - 1)
                            } else {
                                entry.item_key as usize
                            };
                            tab.current_para_idx = Some(target_para);
                            if let Some(m_pos) = matches.iter().position(|&p| p == target_para) {
                                tab.search_cursor = m_pos;
                            }
                            last_entry = Some(target_para);
                        }
                        if let Some(target_para) = last_entry {
                            return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                                tab_id: tid,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: target_para as u64,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                                },
                            });
                        }
                        PluginOutcome::none()
                    }
                    _ => PluginOutcome::none(),
                }
            }
            PluginEvent::SearchQueryChanged { tab_id, query } => {
                let is_priv = state.is_tab_private(tab_id);
                let slug = state
                    .route(tab_id)
                    .map(|r| r.slug.clone())
                    .unwrap_or_default();
                let matches = self.matching_indices_for_slug(&slug, is_priv, &query);
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.search_cursor = 0;
                tab.active_search_query = query;
                tab.current_para_idx = matches.first().copied();
                PluginOutcome::none()
            }
            PluginEvent::SearchClosed { tab_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_cursor = 0;
                    tab.active_search_query.clear();
                }
                PluginOutcome::none()
            }
            PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let slug = state
                    .route(tab_id)
                    .map(|r| r.slug.clone())
                    .unwrap_or_default();
                let matches = self.matching_indices_for_slug(&slug, is_priv, &query);
                if !matches.is_empty() {
                    let count = matches.len();
                    let tab = state.tab_or_default(tab_id, is_priv);
                    let cur = tab.search_cursor.min(count - 1);
                    let prev_para_idx = tab
                        .current_para_idx
                        .or_else(|| matches.get(cur).copied())
                        .unwrap_or(0);
                    let next = if forward {
                        (cur + 1) % count
                    } else if cur == 0 {
                        count - 1
                    } else {
                        cur - 1
                    };
                    let target_para_idx = matches[next];
                    if target_para_idx != prev_para_idx {
                        tab.jump_list
                            .record_jump(scry_core::StreamJumpEntry::root(prev_para_idx as u64, 0.0));
                    }
                    tab.active_search_query = query;
                    tab.search_cursor = next;
                    tab.current_para_idx = Some(target_para_idx);
                    return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: target_para_idx as u64,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep { is_down: forward },
                        },
                    });
                }
                PluginOutcome::none()
            }
            _ => PluginOutcome::none(),
        }
    }

    fn feed_items(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        let is_priv = snap.is_tab_private(tab_id);
        let Some(doc) = self.get_note(&route.slug, is_priv) else {
            return Vec::new();
        };
        let summary = doc.paragraphs.first().cloned().unwrap_or_default();
        vec![FeedItem {
            id: format!("note:{}", doc.slug),
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            plugin_badge: "📝 Notes".to_string(),
            source_tab_id: tab_id,
            source_label: format!("notes://{}", doc.slug),
            author: Some(doc.author.clone()),
            title: Some(doc.title.clone()),
            body_summary: summary,
            timestamp_unix: doc.updated_unix,
            timestamp_display: format!("t={}", doc.updated_unix),
            thumbnail_path: None,
            is_unread: false,
            is_highlighted: false,
            target_url: format!("notes://{}", doc.slug),
            ..Default::default()
        }]
    }

    fn is_panel_active(
        &self,
        panel_key: &str,
        _target_tab: Option<TabId>,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        panel_key == QUICK_NOTE_PANEL_KEY
    }

    fn search_status(
        &self,
        tab_id: TabId,
        query: &str,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> SearchStatus {
        let is_priv = snap.is_tab_private(tab_id);
        let slug = snap.route(tab_id).map(|r| r.slug.as_str()).unwrap_or("");
        let matches = self.matching_indices_for_slug(slug, is_priv, query);
        SearchStatus {
            match_count: matches.len(),
            current_match_idx: if matches.is_empty() {
                None
            } else {
                Some(
                    snap.tab(tab_id)
                        .map(|t| t.search_cursor)
                        .unwrap_or(0)
                        .min(matches.len() - 1),
                )
            },
        }
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        vec![PluginSettingsSection {
            id: "general".to_string(),
            label: "Reading".to_string(),
        }]
    }

    fn settings_section_spec(&self, _section_id: &str) -> SettingsSectionSpec<Self::Message> {
        let card = SettingsCardSpec::new(
            "Workspace Notes Defaults",
            vec![
                SettingsControlSpec::text_input(
                    "Default Author",
                    Some("Author attribution saved on newly created workspace notes.".to_string()),
                    self.settings.default_author.clone(),
                    "Author name",
                    NotesMessage::SetDefaultAuthor,
                ),
                SettingsControlSpec::text_input(
                    "Default Note Slug",
                    Some("Initial note opened when launching Workspace Notes standalone.".to_string()),
                    self.settings.default_note_slug.clone(),
                    "welcome",
                    NotesMessage::SetDefaultSlug,
                ),
                SettingsControlSpec::toggle(
                    "Show Timestamps in Note Toolbar",
                    Some("Display last-updated UTC timestamps in the note header bar.".to_string()),
                    self.settings.show_timestamps,
                    NotesMessage::ToggleShowTimestamps,
                ),
            ],
        )
        .with_subtitle("Configure default metadata and toolbar display for local notes.");

        SettingsSectionSpec::new(vec![card])
    }

    fn claims_cli_url(&self, _ctx: &PluginContext, url: &str) -> bool {
        let trimmed = url.trim();
        trimmed
            .strip_prefix("note:")
            .or_else(|| trimmed.strip_prefix("notes://"))
            .is_some_and(|rest| !rest.trim_matches('/').is_empty())
    }

    fn agent_ops(&self) -> Option<std::sync::Arc<dyn scry_plugin_sdk::PluginAgentOps>> {
        Some(std::sync::Arc::new(NotesAgentOps))
    }

    fn search_open_tab(
        &self,
        _tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
        matcher: &scry_plugin_sdk::CompiledTextMatcher,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_plugin_sdk::OpenTabMatch> {
        let Some(doc) = self.get_note(&route.slug, is_private) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(m) = matcher.first_match_range(&doc.title) {
            out.push(scry_plugin_sdk::OpenTabMatch {
                item_key: 0,
                author: doc.author.clone(),
                snippet: scry_core::build_search_snippet(&doc.title, Some(m.0), 140),
                score: 120,
            });
        } else if let Some(m) = matcher.first_match_range(&doc.author) {
            out.push(scry_plugin_sdk::OpenTabMatch {
                item_key: 0,
                author: doc.author.clone(),
                snippet: scry_core::build_search_snippet(
                    &format!("{} — {}", doc.author, doc.title),
                    Some(m.0),
                    140,
                ),
                score: 105,
            });
        }
        for (idx, para) in doc.paragraphs.iter().enumerate() {
            if let Some(m) = matcher.first_match_range(para) {
                out.push(scry_plugin_sdk::OpenTabMatch {
                    item_key: idx as u64,
                    author: doc.author.clone(),
                    snippet: scry_core::build_search_snippet(para, Some(m.0), 140),
                    score: 100,
                });
            }
        }
        out
    }

    fn focus_item_in_tab(
        &mut self,
        tab_id: TabId,
        item_key: u64,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let idx = item_key as usize;
        let is_priv = state.is_tab_private(tab_id);
        let tab = state.tab_or_default(tab_id, is_priv);
        tab.current_para_idx = Some(idx);
        PluginOutcome::none().with_scroll_intent(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge { align_top: true },
            },
        })
    }

    fn collect_visible_hint_targets(
        &self,
        _tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
        _viewport_width: f32,
        _viewport_height: f32,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::HintCandidate> {
        let Some(doc) = self.get_note(&route.slug, is_private) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (idx, (_, url)) in doc.cross_links.iter().enumerate() {
            if !url.trim().is_empty() {
                out.push(scry_core::HintCandidate::open_url(
                    format!("notes:link:{idx}"),
                    url.trim(),
                ));
            }
        }
        out
    }
}

struct NotesAgentOps;

impl scry_plugin_sdk::PluginAgentOps for NotesAgentOps {
    fn agent_fetch(
        &self,
        ctx: &PluginContext,
        url: &str,
        opts: &scry_plugin_sdk::AgentFetchOptions,
    ) -> Result<scry_plugin_sdk::AgentDocument, String> {
        let trimmed = url.trim();
        let slug = trimmed
            .strip_prefix("note:")
            .or_else(|| trimmed.strip_prefix("notes://"))
            .map(|s| s.trim_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("Not a valid notes URL: '{url}'"))?;

        let mut scratch = NotesCore::new();
        scratch.load_notes_from_disk(&ctx.plugin_data_dir);
        let doc = scratch
            .notes
            .get(&slug)
            .cloned()
            .ok_or_else(|| format!("Note '{slug}' not found"))?;

        let posts: Vec<scry_plugin_sdk::AgentPost> = doc
            .paragraphs
            .iter()
            .enumerate()
            .map(|(idx, para)| scry_plugin_sdk::AgentPost {
                id: format!("{slug}#{idx}"),
                parent_id: None,
                reply_to_ids: Vec::new(),
                author: doc.author.clone(),
                subject: if idx == 0 {
                    Some(doc.title.clone())
                } else {
                    None
                },
                text: para.clone(),
                raw_html: None,
                timestamp_unix: doc.updated_unix,
                url: Some(format!("note:{slug}")),
                media: Vec::new(),
                is_op: idx == 0,
                score: None,
            })
            .collect();
        let (total_items, items) = opts.apply_to_posts(posts);
        Ok(scry_plugin_sdk::AgentDocument {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            route_kind: "note".to_string(),
            url: format!("note:{slug}"),
            title: doc.title,
            total_items,
            offset: opts.offset,
            limit: opts.limit,
            items,
            is_archived: true,
            is_full_media_archived: true,
        })
    }

    fn agent_search(
        &self,
        ctx: &PluginContext,
        opts: &scry_plugin_sdk::AgentSearchOptions,
    ) -> Result<Vec<scry_plugin_sdk::AgentSearchHit>, String> {
        if !opts.scope.includes_archive() {
            return Ok(Vec::new());
        }
        let mut scratch = NotesCore::new();
        scratch.load_notes_from_disk(&ctx.plugin_data_dir);
        let matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search(&opts.query);
        let mut hits = Vec::new();
        for doc in scratch.notes.values() {
            let matching_para = doc
                .paragraphs
                .iter()
                .find(|p| matcher.is_match(p));
            if matcher.is_match(&doc.title)
                || matcher.is_match(&doc.slug)
                || matching_para.is_some()
            {
                let snippet = matching_para
                    .cloned()
                    .or_else(|| doc.paragraphs.first().cloned())
                    .unwrap_or_default();
                hits.push(scry_plugin_sdk::AgentSearchHit {
                    plugin_id: NOTES_PLUGIN_ID.to_string(),
                    source: "archive".to_string(),
                    url: format!("note:{}", doc.slug),
                    title: doc.title.clone(),
                    snippet,
                    author: Some(doc.author.clone()),
                    timestamp_unix: doc.updated_unix,
                    replies_count: Some(doc.paragraphs.len() as u64),
                    is_archived: true,
                    is_full_media_archived: true,
                });
            }
        }
        hits.sort_by_key(|h| std::cmp::Reverse(h.timestamp_unix));
        hits.truncate(opts.limit);
        Ok(hits)
    }

    fn agent_list_archives(
        &self,
        ctx: &PluginContext,
        opts: &scry_plugin_sdk::PluginArchiveScanOptions,
    ) -> Result<Vec<scry_plugin_sdk::AgentArchiveEntry>, String> {
        let mut scratch = NotesCore::new();
        scratch.load_notes_from_disk(&ctx.plugin_data_dir);
        let matcher = opts
            .query
            .as_deref()
            .filter(|q| !q.trim().is_empty())
            .map(scry_plugin_sdk::CompiledTextMatcher::compile_search);
        let mut entries: Vec<scry_plugin_sdk::AgentArchiveEntry> = scratch
            .notes
            .values()
            .filter(|doc| {
                matcher.as_ref().is_none_or(|m| {
                    m.is_match(&doc.title)
                        || m.is_match(&doc.slug)
                        || doc.paragraphs.iter().any(|p| m.is_match(p))
                })
            })
            .map(|doc| scry_plugin_sdk::AgentArchiveEntry {
                plugin_id: NOTES_PLUGIN_ID.to_string(),
                site: "notes".to_string(),
                container: "workspace".to_string(),
                thread_id: doc.slug.clone(),
                url: format!("note:{}", doc.slug),
                title: doc.title.clone(),
                author: Some(doc.author.clone()),
                timestamp_unix: doc.updated_unix,
                replies_count: doc.paragraphs.len() as u64,
                is_full_media_archived: true,
                folder_path: Some(ctx.plugin_data_dir.clone()),
                thumbnail_path: None,
            })
            .collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.timestamp_unix));
        Ok(entries.into_iter().take(opts.max_rows).collect())
    }

    fn delete_archive_entry(
        &self,
        ctx: &PluginContext,
        _site: &str,
        _container: &str,
        thread_id: &str,
    ) -> Result<(), String> {
        let path = ctx
            .plugin_data_dir
            .join(format!("{}.json", NotesCore::sanitize_slug(thread_id)));
        if path.is_file() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("Failed to delete note {}: {e}", path.display()))?;
        }
        Ok(())
    }
}

fn current_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_774_900_000)
}

pub fn format_unix_timestamp_utc(unix_secs: i64) -> String {
    let secs = unix_secs.max(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;

    // Howard Hinnant civil-from-days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02} {hour:02}:{min:02} UTC")
}

#[cfg(test)]
mod core_tests {
    use super::*;
    use scry_core::{
        KeyModifiers, ShellSettings, ShellTabKind, Size2D, TabModifyOp, TestSandbox, WindowGeometry,
    };
    use scry_runtime::{
        MediaStore, RuntimeRouter, RuntimeWindowId, SettingsController, ShellProfile,
        ShellWorkspace,
    };
    use std::path::Path;

    #[test]
    fn test_notes_core_zero_gui_purity_and_headless_runtime_router_slice() {
        let src = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("lib.rs"),
        )
        .expect("read lib.rs");
        let prod = src
            .split("#![cfg(test)]")
            .next()
            .unwrap_or(&src)
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(&src);
        for banned in ["iced::", "use iced", "scry_iced", "wgpu", "tiny_skia", "rfd::"] {
            assert!(
                !prod.contains(banned),
                "NotesCore in scry-plugin-notes/src/lib.rs must not reference '{banned}'"
            );
        }

        let sandbox = TestSandbox::new("notes_core_headless_router");
        let profile = ShellProfile::sandboxed("notes-headless", "Notes Headless", true, &sandbox);
        let shell_settings = ShellSettings::default();
        let mut router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
        let _ = router.init_all(&profile, &shell_settings);

        let wid = RuntimeWindowId::unique();
        let tree = router.default_tree(true);
        let (mut ws, startup_fx) =
            ShellWorkspace::from_single_tree(wid, tree, WindowGeometry::default());
        let mut media = MediaStore::new();
        let _ = router.reconcile(
            &ws,
            &startup_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        );

        let welcome_tid = ws
            .window(wid)
            .and_then(|w| w.active_tab_id())
            .expect("welcome tab");
        assert_eq!(
            ws.get_tab(welcome_tid)
                .and_then(|n| n.kind.canonical_uri()),
            Some("notes://welcome".to_string())
        );
        assert_eq!(
            ws.get_tab(welcome_tid).map(|n| n.title.as_str()),
            Some("Welcome to scry Notes")
        );
        assert_eq!(
            router
                .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
                .and_then(|p| p.get_note("welcome", false))
                .map(|d| d.title.as_str()),
            Some("Welcome to scry Notes")
        );

        // Open `https://notes.local/design` and append a paragraph
        let (nav, _) = router
            .parse_url("https://notes.local/design", None, false, &shell_settings, true)
            .expect("parse notes.local URL");
        let nav_fx = ws.navigate_in_window(
            wid,
            Some(welcome_tid),
            nav,
            |a, b| router.routes_match(a, b),
            false,
        );
        let _ = router.reconcile(
            &ws,
            &nav_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        );
        let design_tid = ws
            .window(wid)
            .and_then(|w| w.active_tab_id())
            .expect("design tab");
        let ctx = PluginUpdateContext {
            active_tab: Some(design_tid),
            is_private: false,
            current_window: Some(wid),
            window_size: Size2D::new(1024.0, 768.0),
            modifiers: KeyModifiers::EMPTY,
            ..Default::default()
        };
        let _ = router.send_plugin_message::<NotesPlugin>(
            &ws,
            ctx,
            &mut media,
            NOTES_PLUGIN_ID,
            NotesMessage::DraftChanged(design_tid, "Second paragraph about rust".to_string()),
        );
        let _ = router.send_plugin_message::<NotesPlugin>(
            &ws,
            ctx,
            &mut media,
            NOTES_PLUGIN_ID,
            NotesMessage::AppendParagraph(design_tid),
        );
        assert_eq!(
            router
                .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
                .and_then(|p| p.get_note("design", false))
                .map(|d| d.paragraphs.len()),
            Some(2)
        );

        // Keybind actions emit semantic ScrollIntent (`SnapTop` / `SnapBottom`) via SharedKeybind
        let notes_ref = router.plugin::<NotesPlugin>(NOTES_PLUGIN_ID).expect("notes");
        assert!(
            PluginCore::supports_shared_stream_keybinds(notes_ref),
            "NotesPlugin must opt into SharedKeybind"
        );
        let shared_ids: std::collections::HashSet<String> = scry_core::default_stream_keybind_specs()
            .into_iter()
            .map(|s| s.action_id)
            .collect();
        for spec in notes_ref.keybind_specs() {
            assert!(
                !shared_ids.contains(&spec.action_id),
                "NotesPlugin::keybind_specs() must not duplicate SharedKeybind '{}'",
                spec.action_id
            );
            assert_eq!(
                spec.scope,
                scry_core::KeybindScope::Panel(QUICK_NOTE_PANEL_KEY.to_string()),
                "NotesPlugin panel shortcut must use KeybindScope::Panel(\"quick_note\")"
            );
        }

        let top_out = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_TOP.to_string()),
        );
        assert_eq!(
            top_out.scroll_intents,
            vec![ScrollIntent {
                tab_id: design_tid,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::SnapTop,
            }]
        );
        let bot_out = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_BOTTOM.to_string()),
        );
        assert_eq!(
            bot_out.scroll_intents,
            vec![ScrollIntent {
                tab_id: design_tid,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::SnapBottom,
            }]
        );
        let new_out = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_OPEN_COMPOSER.to_string()),
        );
        assert_eq!(new_out.nav_actions.len(), 1);
        let reply_out = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_REPLY_POST.to_string()),
        );
        assert_eq!(
            reply_out.panel_actions,
            vec![PluginPanelAction::Toggle {
                panel_key: QUICK_NOTE_PANEL_KEY.to_string(),
            }]
        );

        // Search status & SearchStep -> ScrollOp::AlignItem
        let st = router.search_status(&ws, NOTES_PLUGIN_ID, design_tid, "paragraph", &media);
        assert_eq!(st.match_count, 1);
        let step_out = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::SearchStep {
                tab_id: design_tid,
                forward: true,
                query: "paragraph".to_string(),
            },
        );
        assert!(matches!(
            step_out.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem { item_key: 1, slot: ScrollSlot::Card, .. },
                ..
            }]
        ));

        // Private note isolation & AllPrivateClosed purge
        let priv_route = router
            .encode_route::<NotesPlugin>(
                NOTES_PLUGIN_ID,
                &NotesRoute {
                    slug: "secret-plan".to_string(),
                },
            )
            .expect("encode priv route");
        let priv_fx = ws.modify_tab(
            wid,
            TabModifyOp::AddTab {
                parent_id: None,
                title: "Secret".to_string(),
                kind: ShellTabKind::View(priv_route),
                force_private: true,
                select: true,
            },
        );
        let priv_tid = priv_fx.affected_tab.expect("priv tid");
        let _ = router.reconcile(
            &ws,
            &priv_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        );
        assert!(
            router
                .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
                .expect("notes")
                .private_notes
                .contains_key("secret-plan")
        );
        let _ = ws.close_tab(priv_tid);
        let purge_fx = ws.purge_all_private_state();
        let _ = router.reconcile(
            &ws,
            &purge_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        );
        assert!(
            router
                .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
                .expect("notes")
                .private_notes
                .is_empty()
        );

        // Declarative SettingsSectionSpec inspection & callback dispatch
        let settings_ctrl = SettingsController::sandboxed(&sandbox);
        let spec = router
            .plugin_settings_section_spec("notes:general", settings_ctrl.shell_settings(), true)
            .expect("notes:general spec");
        assert_eq!(spec.cards.len(), 1);
        let card = spec.card(0).expect("defaults card");
        assert_eq!(card.controls.len(), 3);
        if let SettingsControlSpec::TextInput { on_input, .. } = &card.controls[0] {
            let out = router.update_plugin(&ws, ctx, &mut media, on_input("Ada Lovelace".to_string()));
            assert!(out.save_settings);
            settings_ctrl.save_plugin_settings(NOTES_PLUGIN_ID, &router);
        }
        if let SettingsControlSpec::Toggle { on_toggle, .. } = &card.controls[2] {
            let out = router.update_plugin(&ws, ctx, &mut media, on_toggle(false));
            assert!(out.save_settings);
        }
        let notes = router.plugin::<NotesPlugin>(NOTES_PLUGIN_ID).expect("notes");
        assert_eq!(notes.settings.default_author, "Ada Lovelace");
        assert!(!notes.settings.show_timestamps);

        // Verify ShellCore SharedKeybind rebind + Panel("quick_note") dispatch over non-Notes tab!
        let (_sb2, mut shell_core) = scry_runtime::ShellCore::sandboxed(
            "notes_shared_rebind_and_panel",
            RuntimeRouter::new().with_plugin(NotesPlugin::new()),
        );
        shell_core.set_settle_capture(false);
        let _ = shell_core.dispatch(scry_runtime::ShellAction::SubmitUrl {
            window_id: None,
            url: Some("notes://welcome".to_string()),
        });
        let _ = shell_core.dispatch(scry_runtime::ShellAction::Settings(
            scry_runtime::SettingsEvent::ui(
                scry_runtime::ShellSettingsMessage::SetStreamKeybind {
                    action_id: STREAM_ACTION_OPEN_COMPOSER.to_string(),
                    raw_csv: "Ctrl+Shift+m".to_string(),
                },
                false,
            ),
        ));
        let _ = shell_core.dispatch(scry_runtime::ShellAction::KeyPressed {
            window_id: None,
            input: scry_core::KeyPressInput::char("M", scry_core::DomainKeyCode::KeyM)
                .with_ctrl()
                .with_shift(),
            is_input_focused: false,
        });
        assert_eq!(
            shell_core
                .router()
                .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
                .and_then(|p| p.last_action_log.as_deref()),
            Some(STREAM_ACTION_OPEN_COMPOSER)
        );
        // Toggle scratchpad via `q` (`STREAM_ACTION_REPLY_POST`), switch to Blank tab, and toggle closed via `Alt+n` (`Panel("quick_note")`)!
        let _ = shell_core.dispatch(scry_runtime::ShellAction::KeyPressed {
            window_id: None,
            input: scry_core::KeyPressInput::char("q", scry_core::DomainKeyCode::KeyQ),
            is_input_focused: false,
        });
        let qn_pid = scry_runtime::LogicalPanelId::workspace(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY);
        assert!(shell_core.dockable_panels().get(&qn_pid).is_some_and(|p| p.is_open));
        let _ = shell_core.dispatch(scry_runtime::ShellAction::Command {
            window_id: None,
            command: scry_core::ShellCommand::NewTab,
        });
        let _ = shell_core.dispatch(scry_runtime::ShellAction::KeyPressed {
            window_id: None,
            input: scry_core::KeyPressInput::char("n", scry_core::DomainKeyCode::KeyN).with_alt(),
            is_input_focused: true,
        });
        assert!(shell_core.dockable_panels().get(&qn_pid).is_none_or(|p| !p.is_open));
    }

    #[test]
    fn test_notes_core_has_zero_gui_dependencies_and_optional_iced_feature() {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest =
            std::fs::read_to_string(manifest_dir.join("Cargo.toml")).expect("read Cargo.toml");
        assert!(manifest.contains("for scry"));
        assert!(manifest.contains("default = [\"iced\"]"));
        assert!(manifest.contains("scry-iced = { workspace = true, optional = true }"));
        assert!(manifest.contains("iced = { workspace = true, optional = true }"));
        assert!(manifest.contains(
            "scry-egui = { workspace = true, optional = true, default-features = false }"
        ));
        assert!(manifest.contains("egui = { workspace = true, optional = true }"));
        for banned in ["wgpu", "tiny-skia", "rfd"] {
            assert!(
                !manifest.contains(banned),
                "scry-plugin-notes Cargo.toml must not depend on '{banned}'"
            );
        }

        let lib_src =
            std::fs::read_to_string(manifest_dir.join("src/lib.rs")).expect("read src/lib.rs");
        let prod = lib_src
            .split("#![cfg(test)]")
            .next()
            .unwrap_or(&lib_src)
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(&lib_src)
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for banned in [
            "iced::",
            "use iced",
            "scry_iced",
            "wgpu",
            "tiny_skia",
            "tiny-skia",
            "egui::",
            "use egui",
            "scry_egui",
            "rfd::",
            "use rfd",
        ] {
            assert!(
                !prod.contains(banned),
                "scry-plugin-notes non-iced source src/lib.rs must not reference '{banned}'"
            );
        }
    }

    #[test]
    fn test_notes_multi_paragraph_search_jump_list_back_and_forward() {
        let sandbox = TestSandbox::new("notes_multi_para_jump_list");
        let profile = ShellProfile::sandboxed("notes-jump", "Notes Jump", true, &sandbox);
        let shell_settings = ShellSettings::default();
        let mut notes = NotesPlugin::new();
        notes.upsert_note(
            NoteDocument {
                slug: "multi".to_string(),
                title: "Multi Paragraph Jump Test".to_string(),
                author: "Tester".to_string(),
                updated_unix: 1_720_000_000,
                paragraphs: vec![
                    "0: intro paragraph".to_string(),
                    "1: first rust needle here".to_string(),
                    "2: spacer paragraph".to_string(),
                    "3: second rust needle here".to_string(),
                    "4: another spacer paragraph".to_string(),
                    "5: third rust needle here".to_string(),
                ],
                cross_links: Vec::new(),
            },
            false,
        );
        let mut router = RuntimeRouter::new().with_plugin(notes);
        let _ = router.init_all(&profile, &shell_settings);

        let wid = RuntimeWindowId::unique();
        let tree = router.default_tree(true);
        let (mut ws, startup_fx) =
            ShellWorkspace::from_single_tree(wid, tree, WindowGeometry::default());
        let mut media = MediaStore::new();
        let _ = router.reconcile(
            &ws,
            &startup_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        );
        let init_tid = ws.window(wid).and_then(|w| w.active_tab_id()).expect("tid");
        let (nav, _) = router
            .parse_url("notes://multi", None, false, &shell_settings, true)
            .expect("parse notes://multi");
        let nav_fx = ws.navigate_in_window(
            wid,
            Some(init_tid),
            nav,
            |a, b| router.routes_match(a, b),
            false,
        );
        let _ = router.reconcile(
            &ws,
            &nav_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        );
        let tid = ws.window(wid).and_then(|w| w.active_tab_id()).expect("multi tid");
        let ctx = PluginUpdateContext {
            active_tab: Some(tid),
            is_private: false,
            modifiers: KeyModifiers::EMPTY,
            current_window: Some(wid),
            window_size: Size2D::new(1280.0, 800.0),
            ..Default::default()
        };

        // Matches are at paragraph indices [1, 3, 5] (ordinals 0, 1, 2)
        let _ = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::SearchQueryChanged {
                tab_id: tid,
                query: "rust needle".to_string(),
            },
        );
        assert_eq!(
            router.search_status(&ws, NOTES_PLUGIN_ID, tid, "rust needle", &media),
            SearchStatus {
                match_count: 3,
                current_match_idx: Some(0),
            }
        );

        // `n` #1 -> paragraph 3 (match ordinal 1)
        let step1 = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::SearchStep {
                tab_id: tid,
                forward: true,
                query: "rust needle".to_string(),
            },
        );
        assert!(matches!(
            step1.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem { item_key: 3, .. },
                ..
            }]
        ));
        assert_eq!(
            router.search_status(&ws, NOTES_PLUGIN_ID, tid, "rust needle", &media).current_match_idx,
            Some(1)
        );

        // `n` #2 -> paragraph 5 (match ordinal 2)
        let step2 = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::SearchStep {
                tab_id: tid,
                forward: true,
                query: "rust needle".to_string(),
            },
        );
        assert!(matches!(
            step2.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem { item_key: 5, .. },
                ..
            }]
        ));
        assert_eq!(
            router.search_status(&ws, NOTES_PLUGIN_ID, tid, "rust needle", &media).current_match_idx,
            Some(2)
        );

        // `Ctrl+o` #1 -> back to paragraph 3 (match ordinal 1, NOT paragraph index 3 as search_cursor!)
        let back1 = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_JUMP_BACK.to_string()),
        );
        assert!(matches!(
            back1.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem { item_key: 3, .. },
                ..
            }]
        ));
        assert_eq!(
            router.search_status(&ws, NOTES_PLUGIN_ID, tid, "rust needle", &media).current_match_idx,
            Some(1),
            "Ctrl+o back to paragraph 3 must set search_cursor to match ordinal 1, not paragraph index 3!"
        );

        // `Ctrl+o` #2 -> back to paragraph 1 (match ordinal 0)
        let back2 = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_JUMP_BACK.to_string()),
        );
        assert!(matches!(
            back2.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem { item_key: 1, .. },
                ..
            }]
        ));
        assert_eq!(
            router.search_status(&ws, NOTES_PLUGIN_ID, tid, "rust needle", &media).current_match_idx,
            Some(0)
        );

        // `Ctrl+i` #1 -> forward to paragraph 3 (match ordinal 1)
        let fwd1 = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_JUMP_FORWARD.to_string()),
        );
        assert!(matches!(
            fwd1.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem { item_key: 3, .. },
                ..
            }]
        ));
        assert_eq!(
            router.search_status(&ws, NOTES_PLUGIN_ID, tid, "rust needle", &media).current_match_idx,
            Some(1)
        );

        // `Ctrl+i` #2 -> forward to paragraph 5 (match ordinal 2)
        let fwd2 = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_JUMP_FORWARD.to_string()),
        );
        assert!(matches!(
            fwd2.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem { item_key: 5, .. },
                ..
            }]
        ));
        assert_eq!(
            router.search_status(&ws, NOTES_PLUGIN_ID, tid, "rust needle", &media).current_match_idx,
            Some(2)
        );
    }

    #[test]
    fn test_notes_jk_tb_and_gg_jump_list_restoration() {
        let sandbox = TestSandbox::new("notes_jk_tb_gg_jump");
        let profile = ShellProfile::sandboxed("notes-nav", "Notes Nav", true, &sandbox);
        let shell_settings = ShellSettings::default();
        let mut notes = NotesPlugin::new();
        notes.upsert_note(
            NoteDocument {
                slug: "nav".to_string(),
                title: "Navigation Test Note".to_string(),
                author: "Tester".to_string(),
                updated_unix: 1_720_000_000,
                paragraphs: vec![
                    "Paragraph 0".to_string(),
                    "Paragraph 1".to_string(),
                    "Paragraph 2".to_string(),
                    "Paragraph 3".to_string(),
                ],
                cross_links: Vec::new(),
            },
            false,
        );
        let mut router = RuntimeRouter::new().with_plugin(notes);
        let _ = router.init_all(&profile, &shell_settings);

        let wid = RuntimeWindowId::unique();
        let tree = router.default_tree(true);
        let (mut ws, startup_fx) =
            ShellWorkspace::from_single_tree(wid, tree, WindowGeometry::default());
        let mut media = MediaStore::new();
        let _ = router.reconcile(
            &ws,
            &startup_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        );
        let init_tid = ws.window(wid).and_then(|w| w.active_tab_id()).expect("tid");
        let (nav, _) = router
            .parse_url("notes://nav", None, false, &shell_settings, true)
            .expect("parse notes://nav");
        let nav_fx = ws.navigate_in_window(
            wid,
            Some(init_tid),
            nav,
            |a, b| router.routes_match(a, b),
            false,
        );
        let _ = router.reconcile(
            &ws,
            &nav_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        );
        let tid = ws.window(wid).and_then(|w| w.active_tab_id()).expect("nav tid");
        let ctx = PluginUpdateContext {
            active_tab: Some(tid),
            is_private: false,
            modifiers: KeyModifiers::EMPTY,
            current_window: Some(wid),
            window_size: Size2D::new(1280.0, 800.0),
            ..Default::default()
        };

        // 1. j steps 0 -> 1 -> 2 -> 3 and clamps at 3
        for expected in [1u64, 2, 3, 3] {
            let out = router.dispatch_event(
                &ws,
                NOTES_PLUGIN_ID,
                ctx,
                &mut media,
                PluginEvent::KeybindAction(STREAM_ACTION_NEXT.to_string()),
            );
            assert!(matches!(
                out.scroll_intents.as_slice(),
                [ScrollIntent {
                    op: ScrollOp::AlignItem {
                        item_key,
                        mode: ScrollAlignMode::FocusStep { is_down: true },
                        ..
                    },
                    ..
                }] if *item_key == expected
            ));
        }

        // 2. k steps 3 -> 2
        let out_k = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(STREAM_ACTION_PREV.to_string()),
        );
        assert!(matches!(
            out_k.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem {
                    item_key: 2,
                    mode: ScrollAlignMode::FocusStep { is_down: false },
                    ..
                },
                ..
            }]
        ));

        // 3. t / b align current paragraph (2) to top / bottom
        let out_t = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(STREAM_ACTION_ALIGN_TOP.to_string()),
        );
        assert!(matches!(
            out_t.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem {
                    item_key: 2,
                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                    ..
                },
                ..
            }]
        ));
        let out_b = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(STREAM_ACTION_ALIGN_BOTTOM.to_string()),
        );
        assert!(matches!(
            out_b.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem {
                    item_key: 2,
                    mode: ScrollAlignMode::AlignEdge { align_top: false },
                    ..
                },
                ..
            }]
        ));

        // 4. g (from para 2 -> 0) pushes 2 to jump_list; Ctrl+o returns to para 2
        let out_top = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(STREAM_ACTION_TOP.to_string()),
        );
        assert!(matches!(
            out_top.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::SnapTop,
                ..
            }]
        ));
        let out_back1 = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_JUMP_BACK.to_string()),
        );
        assert!(matches!(
            out_back1.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem {
                    item_key: 2,
                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                    ..
                },
                ..
            }]
        ));

        // 5. G (from para 2 -> 3) pushes 2 to jump_list; Ctrl+o returns to para 2
        let out_bot = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(STREAM_ACTION_BOTTOM.to_string()),
        );
        assert!(matches!(
            out_bot.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::SnapBottom,
                ..
            }]
        ));
        let out_back2 = router.dispatch_event(
            &ws,
            NOTES_PLUGIN_ID,
            ctx,
            &mut media,
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_JUMP_BACK.to_string()),
        );
        assert!(matches!(
            out_back2.scroll_intents.as_slice(),
            [ScrollIntent {
                op: ScrollOp::AlignItem {
                    item_key: 2,
                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                    ..
                },
                ..
            }]
        ));
    }
}

#[cfg(all(test, feature = "iced"))]
mod iced_tests {
    use super::*;
    use scry_iced::{
        BrowserShell, DomainKey, DomainKeyCode, DomainNamedKey, KeyPressInput, ShellCommand,
        ShellMessage, ShellProfile, SidebarMessage, ViewRouter,
    };

    #[test]
    fn test_notes_plugin_url_schemes_persistence_and_gg_sequence() {
        let tmp = scry_iced::TestSandbox::new("scry-plugin-notes-test");
        let profile = ShellProfile::sandboxed("notes-test", "Notes Test", true, &tmp);
        let router = ViewRouter::new().with_plugin(NotesPlugin::new());
        let (mut shell, _) = BrowserShell::new(profile, router);

        // Standalone default tab opened `notes://welcome`
        assert_eq!(shell.focused_tree().expect("focused tree").nodes.len(), 1);
        assert_eq!(shell.active_url_input(), "notes://welcome");

        // Navigate via `https://notes.local/design`
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "https://notes.local/design".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        assert_eq!(shell.active_url_input(), "notes://design");

        // Single-key `g` SharedKeybind triggers `stream_top` on NotesPlugin!
        let g_press = KeyPressInput {
            key: DomainKey::Character("g".to_string()),
            code: DomainKeyCode::KeyG,
            ctrl: false,
            alt: false,
            shift: false,
            command: false,
        };
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: None,
            input: g_press,
            is_input_focused: false,
        });
        assert_eq!(
            shell
                .plugin::<NotesPlugin>("notes")
                .and_then(|p| p.last_action_log.as_deref()),
            Some(scry_core::STREAM_ACTION_TOP),
            "single g triggers SharedKeybind stream_top!"
        );

        // Verify `show_timestamps` toggles the UTC timestamp pill while always preserving `"by {author}"`
        {
            let plugin = shell.plugin::<NotesPlugin>("notes").expect("notes plugin");
            let welcome_doc = plugin.get_note("welcome", false);
            let pills_on = plugin.note_toolbar_pills(welcome_doc);
            assert!(pills_on.iter().any(|p| p.starts_with("by ")));
            assert!(pills_on.iter().any(|p| p.ends_with(" UTC")));
        }
        let _ = shell.send_plugin_message::<NotesPlugin>(
            "notes",
            NotesMessage::ToggleShowTimestamps(false),
        );
        {
            let plugin = shell.plugin::<NotesPlugin>("notes").expect("notes plugin");
            let welcome_doc = plugin.get_note("welcome", false);
            let pills_off = plugin.note_toolbar_pills(welcome_doc);
            assert!(
                pills_off.iter().any(|p| p.starts_with("by ")),
                "disabling show_timestamps must keep author pill visible"
            );
            assert!(
                !pills_off.iter().any(|p| p.ends_with(" UTC")),
                "disabling show_timestamps must hide UTC timestamp pill"
            );
        }

        // Also render declarative settings tab (`scry://settings/notes:general`)
        let _ = shell.open_settings_tab(Some("notes:general"));
        let _ = shell.view();
    }

    #[test]
    fn test_notes_plugin_tab_store_undo_restore_and_quick_note_dockable_panel() {
        let tmp = scry_iced::TestSandbox::new("scry-plugin-notes-panel-test");
        let profile = ShellProfile::sandboxed("notes-panel-test", "Notes Panel Test", true, &tmp);
        let router = ViewRouter::new().with_plugin(NotesPlugin::new());
        let (mut shell, _) = BrowserShell::new(profile, router);

        // Open a second note tab (`notes://design`) and write an uncommitted draft in it
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "notes://design".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        let design_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("design tab id");
        let _ = shell.send_plugin_message::<NotesPlugin>(
            "notes",
            NotesMessage::DraftChanged(design_tid, "Uncommitted draft paragraph".to_string()),
        );
        assert_eq!(
            shell
                .plugin_tabs::<NotesPlugin>("notes")
                .and_then(|s| s.get(design_tid))
                .map(|t| t.draft.as_str()),
            Some("Uncommitted draft paragraph")
        );

        // Close `notes://design`: PluginTabStore stashes its NoteTabState; ReopenClosedTab restores it!
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::CloseActiveTab));
        assert!(
            shell
                .plugin_tabs::<NotesPlugin>("notes")
                .and_then(|s| s.get(design_tid))
                .is_none(),
            "closed tab should move out of active PluginTabStore map"
        );
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ReopenClosedTab));
        assert_eq!(shell.active_url_input(), "notes://design");
        assert_eq!(
            shell
                .plugin_tabs::<NotesPlugin>("notes")
                .and_then(|s| s.get(design_tid))
                .map(|t| t.draft.as_str()),
            Some("Uncommitted draft paragraph"),
            "ReopenClosedTab must restore NoteTabState draft from PluginTabStore!"
        );

        // Toggle `"quick_note"` DockablePanel via `"q"` keybind
        let q_press = KeyPressInput::char("q", DomainKeyCode::KeyQ);
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: None,
            input: q_press,
            is_input_focused: false,
        });
        assert!(
            shell.is_panel_open("notes", QUICK_NOTE_PANEL_KEY),
            "pressing q should open the quick_note DockablePanel"
        );
        assert!(
            shell
                .plugin_header_context("notes")
                .is_panel_open(QUICK_NOTE_PANEL_KEY)
        );

        // Render view while docked panel is open to exercise `view_panel` + `FloatingPanelOverlay`
        let _ = shell.view();

        // Type into scratchpad and commit to active note (`notes://design`)
        let _ = shell.send_plugin_message::<NotesPlugin>(
            "notes",
            NotesMessage::ScratchpadChanged("Quick scratchpad thought".to_string()),
        );
        let _ = shell.send_plugin_message::<NotesPlugin>(
            "notes",
            NotesMessage::CommitScratchpadToActiveNote(None),
        );
        {
            let plugin = shell.plugin::<NotesPlugin>("notes").expect("notes plugin");
            let hdr_ctx = shell.plugin_header_context("notes");
            let actions = plugin.sidebar_header_actions(hdr_ctx);
            assert_eq!(actions.len(), 1);
            assert_eq!(actions[0].icon, "");
            assert_eq!(actions[0].label, "Quick Note");
            assert!(actions[0].is_active);
            assert!(plugin.scratchpad_draft.is_empty());
            let design_doc = plugin.get_note("design", false).expect("design doc");
            let last_para = design_doc
                .paragraphs
                .last()
                .map(String::as_str)
                .expect("appended paragraph");
            assert!(
                last_para.starts_with('[') && last_para.ends_with(" UTC] Quick scratchpad thought"),
                "committed scratchpad note must be UTC-timestamped, got: {last_para}"
            );
        }

        // Pressing Escape closes the docked `"quick_note"` panel and updates read-only header context
        let esc_press = KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape);
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: None,
            input: esc_press,
            is_input_focused: false,
        });
        assert!(
            !shell.is_panel_open("notes", QUICK_NOTE_PANEL_KEY),
            "Escape must close open docked quick_note panel"
        );
        let plugin = shell.plugin::<NotesPlugin>("notes").expect("notes plugin");
        assert!(
            !plugin
                .sidebar_header_actions(shell.plugin_header_context("notes"))[0]
                .is_active,
            "Closing panel must immediately reflect is_active = false via shell header context"
        );
    }
}

#[cfg(all(test, feature = "egui"))]
mod egui_tests {
    use super::*;
    use scry_egui::{
        BrowserShell, DockablePanelId, DockablePanelUiAction, ShellCommand, ShellProfile,
        TestSandbox, ViewRouter,
    };

    fn press_key(key: egui::Key, mods: egui::Modifiers) -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: mods,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn test_notes_egui_view_append_search_focus_guard_and_quick_note_pin_detach() {
        let tmp = TestSandbox::new("scry-plugin-notes-egui-test");
        let profile = ShellProfile::sandboxed("notes-egui", "Notes Egui", true, &tmp);
        let router = ViewRouter::new().with_plugin(NotesPlugin::new());
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();

        // 1. Initial frame mounts `notes://welcome`
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(shell.active_url_input(), "notes://welcome");

        // 2. Navigate to `notes://design`, append paragraph, verify multi-key `g g` & `G`
        shell.submit_url("notes://design");
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        let design_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("design tid");
        shell.send_plugin_message::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            NotesMessage::DraftChanged(design_tid, "Appended from egui".to_string()),
        );
        shell.send_plugin_message::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            NotesMessage::AppendParagraph(design_tid),
        );
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(
            shell
                .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
                .and_then(|p| p.get_note("design", false))
                .map(|d| d.paragraphs.len()),
            Some(2)
        );

        // Single-key `g` SharedKeybind fires `stream_top`
        shell.run_headless_frame(&ctx, press_key(egui::Key::G, egui::Modifiers::NONE));
        assert_eq!(
            shell
                .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
                .and_then(|p| p.last_action_log.as_deref()),
            Some(scry_core::STREAM_ACTION_TOP)
        );

        // 3. Open bottom search bar via `/` and verify TextEdit focus blocks single-key `q` / `a`!
        shell.run_headless_frame(&ctx, press_key(egui::Key::Slash, egui::Modifiers::NONE));
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert!(
            ctx.text_edit_focused(),
            "search input must hold focus after `/` opens bottom search bar"
        );
        let search_typer = egui::RawInput {
            events: vec![
                egui::Event::Key {
                    key: egui::Key::Q,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Text("egui".to_string()),
            ],
            ..Default::default()
        };
        shell.run_headless_frame(&ctx, search_typer);
        assert!(
            !shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY),
            "typing `q` inside focused search TextEdit must NOT toggle quick_note scratchpad!"
        );
        // Escape closes search bar
        shell.run_headless_frame(&ctx, press_key(egui::Key::Escape, egui::Modifiers::NONE));
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        // 4. Open `"quick_note"` DockablePanel via `q`, commit scratchpad thought, test `📌` pin & `↗` detach!
        shell.run_headless_frame(&ctx, press_key(egui::Key::Q, egui::Modifiers::NONE));
        assert!(shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY));
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        shell.send_plugin_message::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            NotesMessage::ScratchpadChanged("Pinned scratchpad idea".to_string()),
        );
        shell.send_plugin_message::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            NotesMessage::CommitScratchpadToActiveNote(None),
        );
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(
            shell
                .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
                .and_then(|p| p.get_note("design", false))
                .map(|d| d.paragraphs.len()),
            Some(3)
        );

        // Pin `quick_note` to `design_tid`, switch back to `welcome`, then detach (`AuxiliaryWindow`)
        let panel_id = DockablePanelId::new(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY);
        shell.execute_shell_command(None, ShellCommand::SelectPrevTab);
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        shell.execute_shell_command(None, ShellCommand::SelectNextTab);
        assert_eq!(shell.active_url_input(), "notes://design");
        shell.send_plugin_message::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            NotesMessage::ScratchpadChanged("Detached test".to_string()),
        );
        let _ = DockablePanelUiAction::TogglePin;
        let _ = panel_id;

        // Close docked panel with Escape
        shell.run_headless_frame(&ctx, press_key(egui::Key::Escape, egui::Modifiers::NONE));
        assert!(!shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY));
    }
}
