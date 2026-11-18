//! Non-imageboard multi-view browser showcase built on `bough-iced`.
//!
//! Composes two independent `ViewPlugin`s inside a single `BrowserShell`:
//! 1. `NotesPlugin` (`note://<slug>`): interlinked workspace notes with live in-page `SearchBar`
//!    match counting/stepping, shell-managed `NoteTabState`, in-place navigation (`[◀][▶]` `RouteHistory`),
//!    child tree tabs, cross-plugin links (`bookmarks://all`), and `FeedItem` projection.
//! 2. `BookmarksPlugin` (`bookmarks://<filter>`): reading list & service monitor demonstrating
//!    `TabBadge` primary unread counts, `@pinned` highlight badges, `OFFLINE` alert pills, and
//!    `FeedItem` projection for cross-plugin `Container` `UnifiedFeed` folders.

use std::borrow::Cow;
use std::collections::HashMap;

use bough_iced::{
    AppPalette, BrowserShell, CardWidthMode, CrossUrlMode, FeedItem, HeaderItemSpec, NavAction,
    PageLayout, PluginEvent, PluginKeybindSpec, PluginOutcome, PluginRouteMeta, PluginSnapshot,
    PluginStateRef, PluginUpdateContext, PluginViewContext, SearchStatus, SelectableBodyStyle,
    ShellProfile, TabBadge, TabId, Toolbar, UniversalCard, UniversalCardSpec, ViewPlugin,
    ViewRouter, VirtualStreamConfig, VirtualStreamController, VirtualStreamMessage,
    VirtualStreamOutcome, VirtualStreamUpdateParams, default_stream_keybind_specs,
    text_input_style, universal_card_action_button, universal_card_pill,
};
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length, Task, Widget};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct NoteRoute {
    slug: String,
}

#[derive(Debug, Clone, Default)]
struct NoteTabState {
    draft: String,
    search_cursor: usize,
}

#[derive(Debug, Clone)]
struct NoteDoc {
    title: String,
    lines: Vec<String>,
    links: Vec<(String, String)>,
    updated_ts: i64,
}

#[derive(Debug, Clone)]
enum NotesMessage {
    DraftChanged(TabId, String),
    AppendLine(TabId),
    NavigateInPlace(String, String),
    OpenChildTab(String, String),
    OpenBookmarks,
}

struct NotesPlugin {
    docs: HashMap<String, NoteDoc>,
}

impl NotesPlugin {
    fn new() -> Self {
        let mut docs = HashMap::new();
        docs.insert(
            "welcome".to_string(),
            NoteDoc {
                title: "Welcome to Bough".to_string(),
                lines: vec![
                    "Bough is a general-purpose Tree Style Tab desktop browser shell for iced."
                        .to_string(),
                    "Every tab maintains its own Back/Forward RouteHistory stack in the sidebar."
                        .to_string(),
                    "Press / to search lines in this note and step matches with Enter.".to_string(),
                    "Open Settings in the sidebar to customize per-plugin themes or shortcuts."
                        .to_string(),
                ],
                links: vec![
                    ("architecture".to_string(), "Architecture Notes".to_string()),
                    ("roadmap".to_string(), "Plugin Roadmap".to_string()),
                ],
                updated_ts: 1_700_000_200,
            },
        );
        docs.insert(
            "architecture".to_string(),
            NoteDoc {
                title: "Architecture Notes".to_string(),
                lines: vec![
                    "bough-core holds pure Rust tree, badge, keybind, feed, and session state."
                        .to_string(),
                    "bough-iced renders the Tree Style Tab sidebar, SettingsTab, and SearchBar."
                        .to_string(),
                    "ViewRouter dispatches URL schemes like note:// and bookmarks:// to ViewPlugins."
                        .to_string(),
                ],
                links: vec![
                    ("welcome".to_string(), "Welcome to Bough".to_string()),
                    ("roadmap".to_string(), "Plugin Roadmap".to_string()),
                ],
                updated_ts: 1_700_000_150,
            },
        );
        docs.insert(
            "roadmap".to_string(),
            NoteDoc {
                title: "Plugin Roadmap".to_string(),
                lines: vec![
                    "Custom views can represent knowledge bases, log viewers, dashboards, or feeds."
                        .to_string(),
                    "Container tabs combine FeedItems across plugins into a Unified Feed."
                        .to_string(),
                ],
                links: vec![("welcome".to_string(), "Welcome to Bough".to_string())],
                updated_ts: 1_700_000_100,
            },
        );
        Self { docs }
    }

    fn ensure_doc(&mut self, slug: &str) -> &NoteDoc {
        self.docs
            .entry(slug.to_string())
            .or_insert_with(|| NoteDoc {
                title: format!("Note: {}", slug),
                lines: vec![format!("Fresh workspace note for '{}'.", slug)],
                links: vec![("welcome".to_string(), "Welcome to Bough".to_string())],
                updated_ts: 1_700_000_050,
            })
    }

    fn matching_line_indices_for_slug(&self, slug: &str, query: &str) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        if q.is_empty() || slug.is_empty() {
            return Vec::new();
        }
        let Some(doc) = self.docs.get(slug) else {
            return Vec::new();
        };
        doc.lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| line.to_lowercase().contains(&q).then_some(i))
            .collect()
    }
}

impl ViewPlugin for NotesPlugin {
    type Route = NoteRoute;
    type Settings = ();
    type Message = NotesMessage;
    type TabState = NoteTabState;

    fn id(&self) -> &'static str {
        "notes"
    }

    fn name(&self) -> &'static str {
        "Workspace Notes"
    }

    fn description(&self) -> &'static str {
        "Interlinked markdown-style notes (`note://<slug>`)."
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        let title = self
            .docs
            .get(&route.slug)
            .map(|d| d.title.clone())
            .unwrap_or_else(|| format!("Note: {}", route.slug));
        PluginRouteMeta {
            canonical_uri: Some(format!("note://{}", route.slug)),
            default_title: title,
            icon: "📝".to_string(),
            display_type: "Note".to_string(),
        }
    }

    fn parse_url(
        &mut self,
        input: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, Task<Self::Message>)> {
        let raw_slug = input.strip_prefix("note://")?;
        let slug = if raw_slug.trim().is_empty() {
            "welcome"
        } else {
            raw_slug.trim()
        };
        let title = self.ensure_doc(slug).title.clone();
        Some((
            NavAction::FocusOrOpen {
                route: NoteRoute {
                    slug: slug.to_string(),
                },
                title,
                focus: true,
            },
            Task::none(),
        ))
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        match msg {
            NotesMessage::DraftChanged(tid, val) => {
                let is_priv = state.is_tab_private(tid);
                state.tab_or_default(tid, is_priv).draft = val;
                PluginOutcome::none()
            }
            NotesMessage::AppendLine(tid) => {
                let route_slug = state.route(tid).map(|r| r.slug.clone());
                let text_line = state
                    .tab_mut(tid)
                    .map(|tab| std::mem::take(&mut tab.draft))
                    .unwrap_or_default();
                if !text_line.trim().is_empty()
                    && let Some(slug) = route_slug
                    && let Some(doc) = self.docs.get_mut(&slug)
                {
                    doc.lines.push(text_line.trim().to_string());
                }
                PluginOutcome::none()
            }
            NotesMessage::NavigateInPlace(slug, title) => {
                self.ensure_doc(&slug);
                PluginOutcome::none().with_nav(
                    ctx.active_tab,
                    NavAction::ReplaceActive {
                        route: NoteRoute { slug },
                        title,
                    },
                )
            }
            NotesMessage::OpenChildTab(slug, title) => {
                self.ensure_doc(&slug);
                PluginOutcome::none().with_nav(
                    ctx.active_tab,
                    NavAction::OpenNew {
                        route: NoteRoute { slug },
                        title,
                    },
                )
            }
            NotesMessage::OpenBookmarks => PluginOutcome::none().with_cross_url(
                ctx.active_tab,
                "bookmarks://all",
                CrossUrlMode::OpenChild,
            ),
        }
    }

    fn on_event(
        &mut self,
        _ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        match event {
            PluginEvent::SessionTreeLoaded(tabs) => {
                for (tid, route, _badge, is_priv) in tabs {
                    self.ensure_doc(&route.slug);
                    let _ = state.tab_or_default(tid, is_priv);
                }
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
                self.ensure_doc(&route.slug);
                let _ = state.tab_or_default(tab_id, is_private);
            }
            PluginEvent::SearchQueryChanged { tab_id, .. }
            | PluginEvent::SearchClosed { tab_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_cursor = 0;
                }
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
                let count = self.matching_line_indices_for_slug(&slug, &query).len();
                if count > 0 {
                    let cur = state.tab(tab_id).map(|t| t.search_cursor).unwrap_or(0);
                    let next = if forward {
                        (cur + 1) % count
                    } else if cur == 0 {
                        count - 1
                    } else {
                        cur - 1
                    };
                    state.tab_or_default(tab_id, is_priv).search_cursor = next;
                }
            }
            _ => {}
        }
        PluginOutcome::none()
    }

    fn view<'a>(
        &'a self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, Self::Message> {
        let p = ctx.palette;
        let doc_opt = self.docs.get(&route.slug);
        let title_str = doc_opt
            .map(|d| d.title.clone())
            .unwrap_or_else(|| format!("Note: {}", route.slug));
        let line_count = doc_opt.map(|d| d.lines.len()).unwrap_or(0);

        let mut toolbar = Toolbar::new(&p)
            .title(format!("📝 {}", title_str))
            .push_pill(format!("{} paragraphs", line_count))
            .push_right_button("🔖 Bookmarks", NotesMessage::OpenBookmarks);

        if ctx.is_private {
            toolbar = toolbar.push_pill("🕶️ Private");
        }

        let query = ctx.search.map(|s| s.query.as_str()).unwrap_or("");
        let highlight_on = ctx.search.map(|s| s.highlight_enabled).unwrap_or(true);
        let matches = self.matching_line_indices_for_slug(&route.slug, query);
        let active_match_line = snap
            .tab(tab_id)
            .map(|t| t.search_cursor)
            .and_then(|idx| matches.get(idx).copied());

        let mut body_col: iced::widget::Column<Element<'_, Self::Message>> =
            column![].spacing(10).padding(20);

        if let Some(doc) = doc_opt {
            for (idx, line) in doc.lines.iter().enumerate() {
                let is_match = highlight_on && matches.contains(&idx);
                let is_current = highlight_on && active_match_line == Some(idx);
                let card = container(text(line.clone()).size(14).color(if is_current {
                    bough_iced::contrast_text_on_highlight(&p)
                } else {
                    p.text_primary
                }))
                .width(Length::Fill)
                .padding([10, 14])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(
                        if is_current {
                            p.match_highlight
                        } else if is_match {
                            p.bg_card_hover
                        } else {
                            p.bg_card
                        }
                        .into(),
                    ),
                    border: iced::Border {
                        color: if is_match {
                            p.match_highlight
                        } else {
                            p.border_color
                        },
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                });
                body_col = body_col.push(card.boxed());
            }

            if !doc.links.is_empty() {
                let mut links_row: iced::widget::Row<Element<'_, Self::Message>> =
                    row![text("Linked Notes:").size(12).color(p.text_muted).boxed()]
                        .spacing(8)
                        .align_y(Alignment::Center);
                for (target_slug, target_title) in &doc.links {
                    let s1 = target_slug.clone();
                    let t1 = target_title.clone();
                    let in_place_btn = button(text(format!("→ {}", target_title)).size(12))
                        .padding([4, 8])
                        .on_press(NotesMessage::NavigateInPlace(s1, t1));

                    let s2 = target_slug.clone();
                    let t2 = target_title.clone();
                    let child_btn =
                        button(text(format!("↳ {} (Child Tab)", target_title)).size(12))
                            .padding([4, 8])
                            .on_press(NotesMessage::OpenChildTab(s2, t2));

                    links_row = links_row.push(in_place_btn.boxed()).push(child_btn.boxed());
                }
                body_col = body_col.push(Space::new().height(Length::Fixed(6.0)).boxed());
                body_col = body_col.push(links_row.boxed());
            }
        }

        let draft_val = snap.tab(tab_id).map(|t| t.draft.as_str()).unwrap_or("");
        let input = text_input("Append a paragraph to this note...", draft_val)
            .on_input(move |v| NotesMessage::DraftChanged(tab_id, v))
            .on_submit(NotesMessage::AppendLine(tab_id))
            .padding([6, 10])
            .size(13)
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status));
        let add_btn = button(text("+ Append").size(12))
            .padding([6, 12])
            .on_press(NotesMessage::AppendLine(tab_id));

        body_col = body_col.push(
            row![input, add_btn]
                .spacing(8)
                .align_y(Alignment::Center)
                .boxed(),
        );

        PageLayout::view(
            toolbar.view(),
            scrollable(body_col)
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
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        let Some(doc) = self.docs.get(&route.slug) else {
            return Vec::new();
        };
        let summary = doc.lines.first().cloned().unwrap_or_default();
        vec![FeedItem {
            id: route.slug.clone(),
            plugin_id: "notes".to_string(),
            plugin_badge: "📝 Notes".to_string(),
            source_tab_id: tab_id,
            source_label: format!("note://{}", route.slug),
            timestamp_unix: doc.updated_ts,
            timestamp_display: "Workspace".to_string(),
            author: None,
            title: Some(doc.title.clone()),
            body_summary: summary,
            thumbnail_path: None,
            target_url: format!("note://{}", route.slug),
            is_unread: false,
            is_highlighted: false,
        }]
    }

    fn search_status(
        &self,
        tab_id: TabId,
        query: &str,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> SearchStatus {
        let slug = snap.route(tab_id).map(|r| r.slug.as_str()).unwrap_or("");
        let matches = self.matching_line_indices_for_slug(slug, query);
        if matches.is_empty() {
            SearchStatus::default()
        } else {
            let idx = snap
                .tab(tab_id)
                .map(|t| t.search_cursor)
                .unwrap_or(0)
                .min(matches.len() - 1);
            SearchStatus {
                match_count: matches.len(),
                current_match_idx: Some(idx),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct BookmarksRoute {
    filter: String,
}

#[derive(Debug, Clone)]
struct BookmarkEntry {
    id: u64,
    title: String,
    summary: String,
    target_uri: String,
    unread: bool,
    pinned: bool,
    offline: bool,
}

#[derive(Debug, Clone)]
enum BookmarksMessage {
    Stream(TabId, VirtualStreamMessage),
    ToggleUnread(TabId, usize),
    TogglePinned(TabId, usize),
    ToggleOffline(TabId, usize),
    OpenTarget(String),
    OpenTargetBackground(String),
}

struct BookmarksPlugin {
    entries: Vec<BookmarkEntry>,
    fallback_stream: VirtualStreamController,
}

impl BookmarksPlugin {
    fn new() -> Self {
        Self {
            entries: vec![
                BookmarkEntry {
                    id: 1,
                    title: "Welcome Note".to_string(),
                    summary: "Overview of Tree Style Tabs, RouteHistory, and per-plugin themes."
                        .to_string(),
                    target_uri: "note://welcome".to_string(),
                    unread: true,
                    pinned: true,
                    offline: false,
                },
                BookmarkEntry {
                    id: 2,
                    title: "Architecture Spec".to_string(),
                    summary: "Strict split between pure bough-core state and bough-iced widgets."
                        .to_string(),
                    target_uri: "note://architecture".to_string(),
                    unread: true,
                    pinned: false,
                    offline: false,
                },
                BookmarkEntry {
                    id: 3,
                    title: "Plugin Roadmap".to_string(),
                    summary: "Cross-plugin Container UnifiedFeed and VirtualStream adoption."
                        .to_string(),
                    target_uri: "note://roadmap".to_string(),
                    unread: false,
                    pinned: false,
                    offline: false,
                },
            ],
            fallback_stream: VirtualStreamController::new(),
        }
    }

    fn compute_badge(&self) -> TabBadge {
        let unread_count = self.entries.iter().filter(|e| e.unread).count();
        let pinned_unread = self.entries.iter().filter(|e| e.unread && e.pinned).count();
        let any_offline = self.entries.iter().any(|e| e.offline);
        TabBadge {
            primary_count: unread_count,
            highlight_count: pinned_unread,
            highlight_label: (pinned_unread > 0).then(|| "Pinned".to_string()),
            alert_label: any_offline.then(|| "OFFLINE".to_string()),
        }
    }

    fn status_labels(item: &BookmarkEntry) -> (&'static str, &'static str, &'static str, &'static str) {
        (
            if item.offline { "OFFLINE" } else { "READY" },
            if item.unread { "Unread: ON" } else { "Unread: OFF" },
            if item.pinned { "Pinned: ON" } else { "Pinned: OFF" },
            if item.offline { "Alert: OFFLINE" } else { "Status: OK" },
        )
    }

    fn stream_cfg(&self, tab_id: TabId) -> VirtualStreamConfig {
        let mut cfg = VirtualStreamConfig::new(format!("bookmarks_scroller_{tab_id}"));
        cfg.width_mode = CardWidthMode::Expand;
        cfg.state_hash = self.entries.iter().fold(0u64, |acc, e| {
            (acc << 3) ^ (u64::from(e.unread) | (u64::from(e.pinned) << 1) | (u64::from(e.offline) << 2))
        });
        cfg
    }

    fn card_id(tab_id: TabId, idx: usize) -> iced::widget::Id {
        iced::widget::Id::from(format!("bookmark_card_{tab_id}_{idx}"))
    }

    fn card_spec(&self, idx: usize) -> (u64, UniversalCardSpec<'_>) {
        let item = &self.entries[idx];
        let (pill, unread_lbl, pinned_lbl, alert_lbl) = Self::status_labels(item);
        let btn = |label: &'static str| HeaderItemSpec {
            label: Cow::Borrowed(label),
            font_size: 12.0,
            horizontal_padding: 16.0,
        };
        (
            item.id,
            UniversalCardSpec {
                header_items: vec![
                    HeaderItemSpec {
                        label: Cow::Borrowed(pill),
                        font_size: 11.0,
                        horizontal_padding: 12.0,
                    },
                    HeaderItemSpec {
                        label: Cow::Borrowed(&item.title),
                        font_size: 13.0,
                        horizontal_padding: 0.0,
                    },
                    HeaderItemSpec {
                        label: Cow::Borrowed(&item.target_uri),
                        font_size: 11.0,
                        horizontal_padding: 0.0,
                    },
                ],
                right_header_items: vec![
                    btn(unread_lbl),
                    btn(pinned_lbl),
                    btn(alert_lbl),
                    btn("Open →"),
                ],
                body_text: Some(Cow::Borrowed(&item.summary)),
                ..UniversalCardSpec::default()
            },
        )
    }

    fn render_card<'a>(
        &'a self,
        tab_id: TabId,
        ctrl: &'a VirtualStreamController,
        idx: usize,
        width_len: Length,
        p: AppPalette,
    ) -> Element<'a, BookmarksMessage> {
        let item = &self.entries[idx];
        let (pill, unread_lbl, pinned_lbl, alert_lbl) = Self::status_labels(item);
        let border = if item.offline {
            Some((p.danger, 2.0))
        } else if item.pinned {
            Some((p.accent_orange, 2.0))
        } else if item.unread {
            Some((p.accent, 1.5))
        } else {
            None
        };
        UniversalCard::new(idx, &p)
            .id(Self::card_id(tab_id, idx))
            .width(width_len)
            .focused(idx == ctrl.focused_idx())
            .semantic_border(border)
            .on_press(BookmarksMessage::Stream(
                tab_id,
                VirtualStreamMessage::FocusItem {
                    index: idx,
                    sub_key: None,
                },
            ))
            .on_middle_press(BookmarksMessage::OpenTargetBackground(
                item.target_uri.clone(),
            ))
            .push_header_item(universal_card_pill(pill, &p))
            .push_header_item(text(item.title.clone()).size(13).color(p.accent).boxed())
            .push_header_item(text(item.target_uri.clone()).size(11).color(p.text_muted).boxed())
            .push_right_header_item(universal_card_action_button(
                unread_lbl,
                Some(BookmarksMessage::ToggleUnread(tab_id, idx)),
                &p,
            ))
            .push_right_header_item(universal_card_action_button(
                pinned_lbl,
                Some(BookmarksMessage::TogglePinned(tab_id, idx)),
                &p,
            ))
            .push_right_header_item(universal_card_action_button(
                alert_lbl,
                Some(BookmarksMessage::ToggleOffline(tab_id, idx)),
                &p,
            ))
            .push_right_header_item(universal_card_action_button(
                "Open →",
                Some(BookmarksMessage::OpenTarget(item.target_uri.clone())),
                &p,
            ))
            .body(ctrl.selectable_body(
                idx,
                item.id,
                None,
                &item.summary,
                SelectableBodyStyle::new(&p, 1.0, 13.0),
                move |m| BookmarksMessage::Stream(tab_id, m),
            ))
            .into_element()
    }

    fn apply_stream_outcome(
        &self,
        active_tab: Option<TabId>,
        out: VirtualStreamOutcome,
        task: Task<BookmarksMessage>,
    ) -> PluginOutcome<BookmarksRoute, BookmarksMessage> {
        let res = PluginOutcome::from_task(task);
        match out {
            VirtualStreamOutcome::LinkClicked(url) => {
                res.with_cross_url(active_tab, url, CrossUrlMode::OpenChild)
            }
            VirtualStreamOutcome::Activated(idx) => {
                if let Some(entry) = self.entries.get(idx) {
                    res.with_cross_url(
                        active_tab,
                        entry.target_uri.clone(),
                        CrossUrlMode::OpenChild,
                    )
                } else {
                    res
                }
            }
            _ => res,
        }
    }
}

impl ViewPlugin for BookmarksPlugin {
    type Route = BookmarksRoute;
    type Settings = ();
    type Message = BookmarksMessage;
    type TabState = VirtualStreamController;

    fn id(&self) -> &'static str {
        "bookmarks"
    }

    fn name(&self) -> &'static str {
        "Bookmarks & Service Monitor"
    }

    fn description(&self) -> &'static str {
        "Reading list and service status monitor (`bookmarks://<filter>`)."
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        default_stream_keybind_specs()
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(format!("bookmarks://{}", route.filter)),
            default_title: format!("Bookmarks ({})", route.filter),
            icon: "🔖".to_string(),
            display_type: "Bookmarks".to_string(),
        }
    }

    fn parse_url(
        &mut self,
        input: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, Task<Self::Message>)> {
        let filter = input.strip_prefix("bookmarks://")?;
        let clean = if filter.trim().is_empty() {
            "all"
        } else {
            filter.trim()
        };
        Some((
            NavAction::FocusOrOpen {
                route: BookmarksRoute {
                    filter: clean.to_string(),
                },
                title: format!("Bookmarks ({})", clean),
                focus: true,
            },
            Task::none(),
        ))
    }

    fn on_event(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let entries = &self.entries;
        match event {
            PluginEvent::SessionTreeLoaded(tabs) => {
                for (tid, _, _, is_priv) in tabs {
                    state
                        .tab_or_default(tid, is_priv)
                        .hydrate_bodies(entries.len(), |i| {
                            entries.get(i).map(|e| (e.id, Cow::Borrowed(e.summary.as_str())))
                        });
                }
            }
            PluginEvent::TabActivated {
                tab_id, is_private, ..
            }
            | PluginEvent::TabOpenedBackground {
                tab_id, is_private, ..
            }
            | PluginEvent::TabRestored {
                tab_id, is_private, ..
            } => {
                state
                    .tab_or_default(tab_id, is_private)
                    .hydrate_bodies(entries.len(), |i| {
                        entries.get(i).map(|e| (e.id, Cow::Borrowed(e.summary.as_str())))
                    });
            }
            PluginEvent::KeybindAction(action) => {
                if let Some(tid) = ctx.active_tab {
                    let is_priv = state.is_tab_private(tid);
                    let (out, task) = state.tab_or_default(tid, is_priv).handle_stream_keybind(
                        &action,
                        entries.len(),
                        format!("bookmarks_scroller_{tid}"),
                        move |idx, _| Self::card_id(tid, idx),
                        move |m| BookmarksMessage::Stream(tid, m),
                    );
                    return self.apply_stream_outcome(ctx.active_tab, out, task);
                }
            }
            _ => {}
        }
        PluginOutcome::none()
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        match msg {
            BookmarksMessage::Stream(tid, smsg) => {
                let is_priv = state.is_tab_private(tid);
                let cfg = self.stream_cfg(tid);
                let est = state
                    .tab(tid)
                    .unwrap_or(&self.fallback_stream)
                    .estimate_card_heights(self.entries.len(), &cfg, |i| self.card_spec(i));
                let card_id_fn = |idx: usize, _: Option<&()>| Self::card_id(tid, idx);
                let entries = &self.entries;
                let (out, task) = state.tab_or_default(tid, is_priv).update_with_bodies(
                    smsg,
                    VirtualStreamUpdateParams::new(cfg.scroller_id, &est, &card_id_fn),
                    |i| entries.get(i).map(|e| (e.id, Cow::Borrowed(e.summary.as_str()))),
                    move |m| BookmarksMessage::Stream(tid, m),
                );
                self.apply_stream_outcome(ctx.active_tab, out, task)
            }
            BookmarksMessage::ToggleUnread(tid, idx) => {
                if let Some(entry) = self.entries.get_mut(idx) {
                    entry.unread = !entry.unread;
                }
                PluginOutcome::none().with_badge(tid, self.compute_badge())
            }
            BookmarksMessage::TogglePinned(tid, idx) => {
                if let Some(entry) = self.entries.get_mut(idx) {
                    entry.pinned = !entry.pinned;
                }
                PluginOutcome::none().with_badge(tid, self.compute_badge())
            }
            BookmarksMessage::ToggleOffline(tid, idx) => {
                if let Some(entry) = self.entries.get_mut(idx) {
                    entry.offline = !entry.offline;
                }
                PluginOutcome::none().with_badge(tid, self.compute_badge())
            }
            BookmarksMessage::OpenTarget(uri) => {
                PluginOutcome::none().with_cross_url(ctx.active_tab, uri, CrossUrlMode::OpenChild)
            }
            BookmarksMessage::OpenTargetBackground(uri) => PluginOutcome::none().with_cross_url(
                ctx.active_tab,
                uri,
                CrossUrlMode::OpenBackground,
            ),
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
        let badge = self.compute_badge();
        let toolbar = Toolbar::new(&p)
            .title(format!("🔖 Bookmarks ({})", route.filter))
            .push_pill(format!("{} unread", badge.primary_count))
            .push_pill(format!("{} pinned", badge.highlight_count))
            .view();

        let ctrl = snap.tab(tab_id).unwrap_or(&self.fallback_stream);
        let stream = ctrl.view_cards_with_keys(
            self.entries.len(),
            self.stream_cfg(tab_id),
            |idx| self.entries[idx].id,
            |idx| self.card_spec(idx).1,
            |idx, width_len, _outer_w| self.render_card(tab_id, ctrl, idx, width_len, p),
            move |m| BookmarksMessage::Stream(tab_id, m),
        );

        PageLayout::view(toolbar, stream, &p)
    }
}

fn build_demo_router() -> ViewRouter {
    ViewRouter::new()
        .with_plugin(NotesPlugin::new())
        .with_plugin(BookmarksPlugin::new())
        .with_initial_typed_tab::<NotesPlugin>(
            "notes",
            None,
            &NoteRoute {
                slug: "welcome".to_string(),
            },
        )
        .with_initial_typed_tab::<BookmarksPlugin>(
            "bookmarks",
            Some(0),
            &BookmarksRoute {
                filter: "all".to_string(),
            },
        )
}

fn main() -> iced::Result {
    let profile = ShellProfile::multi_plugin("bough-multi-view", "Bough Multi-View")
        .with_url_placeholder("Open note://<slug> or bookmarks://all...");
    BrowserShell::run(profile, build_demo_router)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bough_iced::{ShellCommand, ShellMessage, VirtualStreamMessage};

    #[test]
    fn test_multi_view_cross_plugin_routing_and_badges() {
        let tmp = std::env::temp_dir().join(format!(
            "bough-multi-view-example-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(2)
        ));
        let profile = ShellProfile::sandboxed("bough-multi-view", "Bough Multi-View", false, &tmp);
        let (mut shell, _) = BrowserShell::new(profile, build_demo_router());
        assert_eq!(shell.focused_tree().expect("focused tree").nodes.len(), 2);

        // Select child bookmarks tab and focus card #2 via VirtualStreamController
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::SelectNextTab));
        let bookmarks_tab = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .unwrap_or(0);
        let _ = shell.send_plugin_message::<BookmarksPlugin>(
            "bookmarks",
            BookmarksMessage::Stream(
                bookmarks_tab,
                VirtualStreamMessage::FocusItem {
                    index: 2,
                    sub_key: None,
                },
            ),
        );
        assert_eq!(
            shell
                .plugin_tabs::<BookmarksPlugin>("bookmarks")
                .and_then(|s| s.get(bookmarks_tab))
                .map(|ctrl| ctrl.focused_idx()),
            Some(2)
        );

        let _ = shell.send_plugin_message::<BookmarksPlugin>(
            "bookmarks",
            BookmarksMessage::ToggleOffline(bookmarks_tab, 0),
        );
        let node = shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&bookmarks_tab));
        assert_eq!(
            node.and_then(|n| n.badge.alert_label.as_deref()),
            Some("OFFLINE")
        );

        // Cross-plugin navigation from BookmarksPlugin -> NotesPlugin via CrossUrlRequest
        let _ = shell.send_plugin_message::<BookmarksPlugin>(
            "bookmarks",
            BookmarksMessage::OpenTarget("note://roadmap".to_string()),
        );
        assert_eq!(shell.focused_tree().expect("focused tree").nodes.len(), 3);
        assert_eq!(shell.active_url_input(), "note://roadmap");
        let _ = shell.view();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_bookmarks_plugin_stream_keybinds_and_card_spec_heights() {
        use bough_iced::{DomainKeyCode, DomainNamedKey, KeyPressInput};

        let tmp = std::env::temp_dir().join(format!(
            "bough-multi-view-stream-keys-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(3)
        ));
        let profile = ShellProfile::sandboxed("bough-multi-view", "Bough Multi-View", false, &tmp);
        let (mut shell, _) = BrowserShell::new(profile, build_demo_router());
        let win_id = shell.focused_window_id();

        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::SelectNextTab));
        let bookmarks_tab = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .unwrap_or(0);

        let focused = |s: &BrowserShell| {
            s.plugin_tabs::<BookmarksPlugin>("bookmarks")
                .and_then(|tabs| tabs.get(bookmarks_tab))
                .map(|ctrl| ctrl.focused_idx())
        };
        assert_eq!(focused(&shell), Some(0));

        // j -> index 1
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
            is_input_focused: false,
        });
        assert_eq!(focused(&shell), Some(1));

        // G -> index 2 (bottom)
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("G", DomainKeyCode::KeyG).with_shift(),
            is_input_focused: false,
        });
        assert_eq!(focused(&shell), Some(2));

        // k -> index 1
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("k", DomainKeyCode::KeyK),
            is_input_focused: false,
        });
        assert_eq!(focused(&shell), Some(1));

        // g g -> index 0 (top)
        for _ in 0..2 {
            let _ = shell.update(ShellMessage::KeyPressed {
                window_id: win_id,
                input: KeyPressInput::char("g", DomainKeyCode::KeyG),
                is_input_focused: false,
            });
        }
        assert_eq!(focused(&shell), Some(0));

        // j -> index 1 ("note://architecture"), then Enter activates bookmark #1 into a child tab
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
            is_input_focused: false,
        });
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
            is_input_focused: false,
        });
        assert_eq!(shell.active_url_input(), "note://architecture");

        // Card height estimation uses UniversalCardSpec with all 3 left + 4 right header items
        let plugin = BookmarksPlugin::new();
        let (_, spec) = plugin.card_spec(0);
        assert_eq!(spec.header_items.len(), 3);
        assert_eq!(spec.right_header_items.len(), 4);
        let mut wide_ctrl: VirtualStreamController = VirtualStreamController::new();
        wide_ctrl.stream.viewport_width = 1280.0;
        let mut narrow_ctrl: VirtualStreamController = VirtualStreamController::new();
        narrow_ctrl.stream.viewport_width = 360.0;
        let cfg = plugin.stream_cfg(bookmarks_tab);
        let wide_h = wide_ctrl.estimate_card_heights(plugin.entries.len(), &cfg, |i| plugin.card_spec(i));
        let narrow_h =
            narrow_ctrl.estimate_card_heights(plugin.entries.len(), &cfg, |i| plugin.card_spec(i));
        assert!(
            narrow_h[0] > wide_h[0],
            "Narrow viewport must wrap the 7 header items and increase estimated card height ({} vs {})",
            narrow_h[0],
            wide_h[0]
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
