//! Lightweight reference starter [`ViewPlugin`] for Bough (`bough-plugin-notes`).
//!
//! Demonstrates how third-party plugin authors (e.g., for `x.com` or `youtube.com`) build an
//! isolated crate on `bough-iced` with:
//! - Typed `NotesRoute` & persisted `NotesSettings` (`<config_dir>/plugins/notes.json`)
//! - Shell-managed per-tab state (`NoteTabState` via `PluginTabStore`) with closed-tab undo restore
//! - Isolated `<data_dir>/plugins/notes/` storage with strict private-browsing RAM isolation
//! - Scoped single-key (`a`, `q`, `G`) and multi-key (`g g`) shortcuts
//! - Dockable & detachable `"quick_note"` scratchpad panel (`DockablePanelContent`)
//! - Cross-plugin clickable URLs (`with_cross_url`)
//! - In-page search (`SearchStatus` + `scroll_into_view`) and chronological `FeedItem` projection

use std::collections::HashMap;
use std::path::PathBuf;

use bough_iced::{
    AppPalette, CrossUrlMode, DockablePanelContent, FeedItem, NavAction, PageLayout, PluginContext,
    PluginEvent, PluginHeaderAction, PluginHeaderContext, PluginKeybindSpec, PluginOutcome,
    PluginPanelAction, PluginRouteMeta, PluginSettingsSection, PluginSnapshot, PluginStateRef,
    PluginTabStore, PluginUpdateContext, PluginViewContext, SETTINGS_ROW_STACK_BREAKPOINT,
    ScrollAlignmentMode, SearchStatus, TabId, Toolbar, ViewPlugin, scroll_into_view, settings_card,
    settings_row, settings_toggle_row, text_input_style, toolbar_button, toolbar_pill,
};
use iced::widget::operation::scrollable::{RelativeOffset, snap_to};
use iced::widget::{Id, Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length, Task, Widget};
use serde::{Deserialize, Serialize};

pub const NOTES_PLUGIN_ID: &str = "notes";
pub const QUICK_NOTE_PANEL_KEY: &str = "quick_note";
const NOTES_SCROLLABLE_ID: &str = "notes_plugin_scroll";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesRoute {
    pub slug: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteTabState {
    pub draft: String,
    pub search_cursor: usize,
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
}

pub struct NotesPlugin {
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

impl Default for NotesPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl NotesPlugin {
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
                title: "Welcome to Bough Notes".to_string(),
                author: self.settings.default_author.clone(),
                updated_unix: 1_710_000_200,
                paragraphs: vec![
                    "Starter reference ViewPlugin demonstrating isolated plugin routes, settings, and storage."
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

    fn sanitize_slug(raw: &str) -> String {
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

    fn get_note(&self, slug: &str, is_private: bool) -> Option<&NoteDocument> {
        if is_private {
            self.private_notes
                .get(slug)
                .or_else(|| self.notes.get(slug))
        } else {
            self.notes.get(slug)
        }
    }

    fn note_toolbar_pills(&self, doc: Option<&NoteDocument>) -> Vec<String> {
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
            bough_iced::persist_file_nonblocking(path, json, self.is_sandboxed);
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

    fn matching_indices_for_slug(&self, slug: &str, is_private: bool, query: &str) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        if q.is_empty() || slug.is_empty() {
            return Vec::new();
        }
        let Some(doc) = self.get_note(slug, is_private) else {
            return Vec::new();
        };
        doc.paragraphs
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.to_lowercase().contains(&q).then_some(i))
            .collect()
    }
}

impl ViewPlugin for NotesPlugin {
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

    fn description(&self) -> &'static str {
        "Starter reference plugin for local notes (notes://<slug>, note:<slug>, https://notes.local/<slug>)."
    }

    fn init(
        &mut self,
        ctx: &PluginContext,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> Task<Self::Message> {
        self.settings = settings;
        self.data_dir = Some(ctx.plugin_data_dir.clone());
        self.is_sandboxed = ctx.is_sandboxed;
        self.load_notes_from_disk(&ctx.plugin_data_dir);
        Task::none()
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

    fn parse_url(
        &mut self,
        input: &str,
        _active_route: Option<&Self::Route>,
        is_private: bool,
    ) -> Option<(NavAction<Self::Route>, Task<Self::Message>)> {
        let slug = Self::parse_slug_from_url(input)?;
        let doc = self.ensure_note(&slug, is_private);
        Some((
            NavAction::FocusOrOpen {
                route: NotesRoute { slug },
                title: doc.title,
                focus: true,
            },
            Task::none(),
        ))
    }

    fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
        let slug = Self::sanitize_slug(&self.settings.default_note_slug);
        vec![(
            "Welcome to Bough Notes".to_string(),
            NotesRoute { slug },
        )]
    }

    fn sidebar_header_actions(&self, ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        vec![PluginHeaderAction {
            action_id: QUICK_NOTE_PANEL_KEY.to_string(),
            icon: "📝".to_string(),
            label: "Quick Note".to_string(),
            is_active: ctx.is_panel_open(QUICK_NOTE_PANEL_KEY),
        }]
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        vec![
            PluginKeybindSpec {
                action_id: "scroll_top".to_string(),
                label: "Scroll to Top of Note".to_string(),
                default_sequences: vec!["g g".to_string()],
                allow_while_input_focused: false,
                category: Some("Note Navigation".to_string()),
            },
            PluginKeybindSpec {
                action_id: "scroll_bottom".to_string(),
                label: "Scroll to Bottom of Note".to_string(),
                default_sequences: vec!["G".to_string()],
                allow_while_input_focused: false,
                category: Some("Note Navigation".to_string()),
            },
            PluginKeybindSpec {
                action_id: "new_note".to_string(),
                label: "Create New Child Note".to_string(),
                default_sequences: vec!["a".to_string()],
                allow_while_input_focused: false,
                category: Some("Note Actions".to_string()),
            },
            PluginKeybindSpec {
                action_id: "toggle_scratchpad".to_string(),
                label: "Toggle Quick Note Scratchpad".to_string(),
                default_sequences: vec!["q".to_string()],
                allow_while_input_focused: false,
                category: Some("Note Actions".to_string()),
            },
        ]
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
        }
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
            PluginEvent::KeybindAction(action_id) => {
                self.last_action_log = Some(action_id.clone());
                match action_id.as_str() {
                    "scroll_top" => PluginOutcome::none().with_task(snap_to(
                        Id::new(NOTES_SCROLLABLE_ID),
                        RelativeOffset::START,
                        iced::widget::operation::Animation::Instant,
                    )),
                    "scroll_bottom" => PluginOutcome::none().with_task(snap_to(
                        Id::new(NOTES_SCROLLABLE_ID),
                        RelativeOffset::END,
                        iced::widget::operation::Animation::Instant,
                    )),
                    "new_note" => {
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
                    "toggle_scratchpad" => {
                        PluginOutcome::none().with_panel_action(PluginPanelAction::Toggle {
                            panel_key: QUICK_NOTE_PANEL_KEY.to_string(),
                        })
                    }
                    _ => PluginOutcome::none(),
                }
            }
            PluginEvent::SearchQueryChanged { tab_id, .. }
            | PluginEvent::SearchClosed { tab_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_cursor = 0;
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
                    let cur = state.tab(tab_id).map(|t| t.search_cursor).unwrap_or(0);
                    let next = if forward {
                        (cur + 1) % count
                    } else if cur == 0 {
                        count - 1
                    } else {
                        cur - 1
                    };
                    state.tab_or_default(tab_id, is_priv).search_cursor = next;
                    let target_para_idx = matches[next];
                    return PluginOutcome::none().with_task(scroll_into_view(
                        NOTES_SCROLLABLE_ID,
                        format!("note_para_{target_para_idx}"),
                        ScrollAlignmentMode::FocusStep { is_down: forward },
                    ));
                }
                PluginOutcome::none()
            }
            _ => PluginOutcome::none(),
        }
    }

    fn view<'a>(
        &'a self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, Self::Message> {
        let p = ctx.palette;
        let doc = self.get_note(&route.slug, ctx.is_private);
        let title_str = doc
            .map(|d| d.title.clone())
            .unwrap_or_else(|| format!("Note: {}", route.slug));

        let mut toolbar = Toolbar::new(&p).title(format!("📝 {}", title_str));
        for pill in self.note_toolbar_pills(doc) {
            toolbar = toolbar.push_pill(pill);
        }
        toolbar = toolbar.push_toggle_button(
            "📝 Scratchpad",
            snap.is_panel_open(QUICK_NOTE_PANEL_KEY),
            NotesMessage::ToggleScratchpad,
        );

        let query = ctx.search.map(|s| s.query.as_str()).unwrap_or("");
        let highlight_on = ctx.search.map(|s| s.highlight_enabled).unwrap_or(true);
        let matches = self.matching_indices_for_slug(&route.slug, ctx.is_private, query);
        let current_match = snap
            .tab(tab_id)
            .map(|t| t.search_cursor)
            .and_then(|idx| matches.get(idx).copied());

        let mut col: iced::widget::Column<Element<'a, Self::Message>> =
            column![].spacing(10).padding(20);

        if let Some(d) = doc {
            for (idx, para) in d.paragraphs.iter().enumerate() {
                let is_curr = highlight_on && current_match == Some(idx);
                let is_hit = highlight_on && matches.contains(&idx);
                col = col.push(
                    container(text(para.clone()).size(14).color(if is_curr {
                        bough_iced::contrast_text_on_highlight(&p)
                    } else {
                        p.text_primary
                    }))
                    .id(Id::from(format!("note_para_{idx}")))
                    .width(Length::Fill)
                    .padding([10, 14])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(
                            if is_curr {
                                p.match_highlight
                            } else if is_hit {
                                p.bg_card_hover
                            } else {
                                p.bg_card
                            }
                            .into(),
                        ),
                        border: iced::Border {
                            color: p.border_color,
                            width: 1.0,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed(),
                );
            }

            if !d.cross_links.is_empty() {
                let mut link_row: iced::widget::Row<Element<'a, Self::Message>> =
                    row![text("Links:").size(13).color(p.text_secondary).boxed()]
                        .spacing(8)
                        .align_y(Alignment::Center);
                for (label, url) in &d.cross_links {
                    link_row = link_row.push(toolbar_button(
                        label.clone(),
                        &p,
                        NotesMessage::OpenCrossLink(url.clone()),
                    ));
                }
                col = col.push(link_row.boxed());
            }
        }

        let draft_val = snap.tab(tab_id).map(|t| t.draft.as_str()).unwrap_or("");
        let composer = row![
            text_input("Add paragraph to note...", draft_val)
                .size(13)
                .padding([8, 12])
                .width(Length::Fill)
                .style(move |_theme, status| text_input_style(&p, status))
                .on_input(move |v| NotesMessage::DraftChanged(tab_id, v))
                .on_submit(NotesMessage::AppendParagraph(tab_id)),
            button(text("Append").size(13).color(p.text_primary))
                .padding([8, 14])
                .on_press(NotesMessage::AppendParagraph(tab_id)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        col = col.push(Space::new().height(Length::Fixed(6.0)).boxed());
        col = col.push(composer.boxed());

        PageLayout::view(
            toolbar.view(),
            scrollable(col)
                .id(Id::new(NOTES_SCROLLABLE_ID))
                .auto_scroll(true)
                .height(Length::Fill)
                .boxed(),
            &p,
        )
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

    fn view_panel<'a>(
        &'a self,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
        _window_size: iced::Size,
        _is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, Self::Message>> {
        if panel_key != QUICK_NOTE_PANEL_KEY {
            return None;
        }
        let p = palette;
        let target_slug = target_tab.and_then(|tid| snap.route(tid).map(|r| r.slug.as_str()));
        let target_label = match target_slug {
            Some(slug) => format!("Target: notes://{slug}"),
            None => "No active note tab".to_string(),
        };
        let badge = toolbar_pill(target_label, &p);

        let input = text_input("Jot down a quick thought...", &self.scratchpad_draft)
            .size(13)
            .padding([8, 12])
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status))
            .on_input(NotesMessage::ScratchpadChanged)
            .on_submit(NotesMessage::CommitScratchpadToActiveNote(target_tab));

        let actions = row![
            toolbar_button(
                "Append to Note",
                &p,
                NotesMessage::CommitScratchpadToActiveNote(target_tab),
            ),
            toolbar_button("Clear", &p, NotesMessage::ClearScratchpad),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap();

        let body = column![
            text("Scratchpad persists across tab switches until committed or cleared.")
                .size(12)
                .color(p.text_muted),
            input,
            actions,
        ]
        .spacing(10)
        .padding(12)
        .width(Length::Fill)
        .boxed();

        Some(
            DockablePanelContent::new("📝 Quick Note Scratchpad", body)
                .with_badge(badge)
                .with_min_size(300.0, 170.0),
        )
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
            label: "Defaults".to_string(),
        }]
    }

    fn view_settings_section<'a>(
        &'a self,
        _section_id: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, Self::Message> {
        let p = palette;
        let detail_width = viewport_size.width;
        let input_width = if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
            Length::Fill
        } else {
            Length::Fixed(240.0)
        };

        let author_control = text_input("Author name", &self.settings.default_author)
            .size(13)
            .padding([6, 10])
            .width(input_width)
            .style(move |_theme, status| text_input_style(&p, status))
            .on_input(NotesMessage::SetDefaultAuthor)
            .boxed();

        let slug_control = text_input("welcome", &self.settings.default_note_slug)
            .size(13)
            .padding([6, 10])
            .width(input_width)
            .style(move |_theme, status| text_input_style(&p, status))
            .on_input(NotesMessage::SetDefaultSlug)
            .boxed();

        let card_body = column![
            settings_row(
                "Default Author",
                Some("Author attribution saved on newly created workspace notes."),
                author_control,
                detail_width,
                &p,
            ),
            settings_row(
                "Default Note Slug",
                Some("Initial note opened when launching Workspace Notes standalone."),
                slug_control,
                detail_width,
                &p,
            ),
            settings_toggle_row(
                "Show Timestamps in Note Toolbar",
                Some("Display last-updated UTC timestamps in the note header bar."),
                self.settings.show_timestamps,
                NotesMessage::ToggleShowTimestamps,
                detail_width,
                &p,
            ),
        ]
        .spacing(12)
        .width(Length::Fill)
        .boxed();

        settings_card(
            "Workspace Notes Defaults",
            Some("Configure default metadata and toolbar display for local notes."),
            None,
            card_body,
            &p,
        )
    }
}

fn current_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_774_900_000)
}

fn format_unix_timestamp_utc(unix_secs: i64) -> String {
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
mod tests {
    use super::*;
    use bough_iced::{
        BrowserShell, DomainKey, DomainKeyCode, DomainNamedKey, KeyPressInput, ShellCommand,
        ShellMessage, ShellProfile, SidebarMessage, ViewRouter,
    };

    #[test]
    fn test_notes_plugin_url_schemes_persistence_and_gg_sequence() {
        let tmp = bough_iced::TestSandbox::new("bough-plugin-notes-test");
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

        // Multi-key `g g` sequence triggers `scroll_top` on NotesPlugin!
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
            input: g_press.clone(),
            is_input_focused: false,
        });
        assert_eq!(
            shell
                .plugin::<NotesPlugin>("notes")
                .and_then(|p| p.last_action_log.as_deref()),
            None,
            "single g should buffer prefix without firing yet"
        );
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: None,
            input: g_press,
            is_input_focused: false,
        });
        assert_eq!(
            shell
                .plugin::<NotesPlugin>("notes")
                .and_then(|p| p.last_action_log.as_deref()),
            Some("scroll_top"),
            "second g completes g g sequence!"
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

        let _ = shell.view();
    }

    #[test]
    fn test_notes_plugin_tab_store_undo_restore_and_quick_note_dockable_panel() {
        let tmp = bough_iced::TestSandbox::new("bough-plugin-notes-panel-test");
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
            assert_eq!(actions[0].icon, "📝");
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
