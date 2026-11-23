//! Non-imageboard multi-view browser showcase built on `bough-runtime` + `bough-iced`.
//!
//! Composes two independent `(PluginCore, PluginView)` pairs inside a single `BrowserShell`:
//! 1. `NotesCore` + `NotesIcedView` (`note://<slug>`): interlinked workspace notes with live
//!    in-page `SearchBar` match counting/stepping, shell-managed `NoteTabState`, in-place
//!    navigation (`[◀][▶]` `RouteHistory`), child tree tabs, cross-plugin links (`bookmarks://all`),
//!    and `FeedItem` projection.
//! 2. `BookmarksCore` + `BookmarksIcedView` (`bookmarks://<filter>`): reading list & service
//!    monitor demonstrating pure `VirtualStream<()>` `TabState`, `UniversalCardSpec` geometry,
//!    `TabBadge` primary unread counts, `@pinned` highlight badges, `OFFLINE` alert pills, and
//!    `VirtualStreamController` cache lifecycle hooks inside `PluginView`.

use std::borrow::Cow;
use std::collections::HashMap;

use bough_core::{
    CardWidthMode, FeedItem, HeaderItemSpec, NavAction, PluginKeybindSpec, STREAM_ACTION_ACTIVATE,
    STREAM_ACTION_BOTTOM, STREAM_ACTION_NEXT, STREAM_ACTION_PREV, STREAM_ACTION_TOP,
    StreamScrollTarget, TabBadge, TabId, UniversalCardSpec, VirtualStream,
    default_stream_keybind_specs,
};
use bough_iced::{
    AppPalette, BrowserShell, IntoRegisteredPlugin, PageLayout,
    PluginSnapshot as ViewSnapshot, PluginStateRef as ViewStateRef, PluginView, PluginViewContext,
    RegisteredPluginBundle, SelectableBodyStyle, ShellProfile, Toolbar,
    UniversalCard, ViewEvent, ViewRouter, VirtualStreamConfig, VirtualStreamController,
    VirtualStreamMessage, VirtualStreamOutcome, VirtualStreamUpdateParams, execute_scroll_intents,
    text_input_style, toolbar_button, universal_card_action_button, universal_card_pill,
};
use bough_runtime::{
    CrossUrlMode, PluginCore, PluginEvent, PluginOutcome, PluginRouteMeta, PluginSnapshot,
    PluginStateRef, PluginTask, PluginUpdateContext, ScrollAlignMode, ScrollIntent, ScrollOp,
    ScrollSlot, SearchStatus, StreamScrollerKind,
};
use iced::widget::{Space, column, container, row, scrollable, text, text_input};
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

struct NotesCore {
    docs: HashMap<String, NoteDoc>,
}

type NotesPlugin = NotesCore;

impl NotesCore {
    fn new() -> Self {
        let mut docs = HashMap::new();
        docs.insert(
            "welcome".to_string(),
            NoteDoc {
                title: "Welcome to Bough".to_string(),
                lines: vec![
                    "Bough is a general-purpose Tree Style Tab desktop browser shell."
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
                    "bough-core and bough-runtime hold pure Rust tree, badge, keybind, feed, and plugin state."
                        .to_string(),
                    "bough-iced renders the Tree Style Tab sidebar, SettingsTab, SearchBar, and PluginViews."
                        .to_string(),
                    "RuntimeRouter and ViewRouter dispatch URL schemes like note:// and bookmarks://."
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

impl PluginCore for NotesCore {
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
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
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
            PluginTask::none(),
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

#[derive(Default)]
struct NotesIcedView;

impl IntoRegisteredPlugin for NotesCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, NotesIcedView)
    }
}

impl PluginView<NotesCore> for NotesIcedView {
    type ViewMessage = ();

    fn view<'a>(
        &'a self,
        core: &'a NotesCore,
        tab_id: TabId,
        route: &NoteRoute,
        snap: ViewSnapshot<'a, NoteRoute, NoteTabState>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<NotesMessage, ()>> {
        let p = ctx.palette;
        let doc_opt = core.docs.get(&route.slug);
        let title_str = doc_opt
            .map(|d| d.title.clone())
            .unwrap_or_else(|| format!("Note: {}", route.slug));
        let line_count = doc_opt.map(|d| d.lines.len()).unwrap_or(0);

        let mut toolbar = Toolbar::new(&p)
            .title(format!("📝 {}", title_str))
            .push_pill(format!("{} paragraphs", line_count))
            .push_right_button("🔖 Bookmarks", ViewEvent::Core(NotesMessage::OpenBookmarks));

        if ctx.is_private {
            toolbar = toolbar.push_pill("🕶️ Private");
        }

        let query = ctx.search.map(|s| s.query.as_str()).unwrap_or("");
        let highlight_on = ctx.search.map(|s| s.highlight_enabled).unwrap_or(true);
        let matches = core.matching_line_indices_for_slug(&route.slug, query);
        let active_match_line = snap
            .tab(tab_id)
            .map(|t| t.search_cursor)
            .and_then(|idx| matches.get(idx).copied());

        let mut body_col: iced::widget::Column<Element<'_, ViewEvent<NotesMessage, ()>>> =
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
                let mut links_row: iced::widget::Row<Element<'_, ViewEvent<NotesMessage, ()>>> =
                    row![text("Linked Notes:").size(12).color(p.text_muted).boxed()]
                        .spacing(8)
                        .align_y(Alignment::Center);
                for (target_slug, target_title) in &doc.links {
                    let s1 = target_slug.clone();
                    let t1 = target_title.clone();
                    let in_place_btn = toolbar_button(
                        format!("→ {}", target_title),
                        &p,
                        ViewEvent::Core(NotesMessage::NavigateInPlace(s1, t1)),
                    );

                    let s2 = target_slug.clone();
                    let t2 = target_title.clone();
                    let child_btn = toolbar_button(
                        format!("↳ {} (Child Tab)", target_title),
                        &p,
                        ViewEvent::Core(NotesMessage::OpenChildTab(s2, t2)),
                    );

                    links_row = links_row.push(in_place_btn).push(child_btn);
                }
                body_col = body_col.push(Space::new().height(Length::Fixed(6.0)).boxed());
                body_col = body_col.push(links_row.boxed());
            }
        }

        let draft_val = snap.tab(tab_id).map(|t| t.draft.as_str()).unwrap_or("");
        let input = text_input("Append a paragraph to this note...", draft_val)
            .on_input(move |v| ViewEvent::Core(NotesMessage::DraftChanged(tab_id, v)))
            .on_submit(ViewEvent::Core(NotesMessage::AppendLine(tab_id)))
            .padding([6, 10])
            .size(13)
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status));
        let add_btn = toolbar_button(
            "+ Append",
            &p,
            ViewEvent::Core(NotesMessage::AppendLine(tab_id)),
        );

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
                .smooth_scroll(ctx.smooth_wheel_scrolling)
                .height(Length::Fill)
                .boxed(),
            &p,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct BookmarksRoute {
    filter: String,
}

#[derive(Debug, Clone, Default)]
struct BookmarkTabState {
    stream: VirtualStream<()>,
}

impl BookmarkTabState {
    fn focused_idx(&self) -> usize {
        self.stream.focused_idx
    }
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
    FocusItem(TabId, usize),
    ToggleUnread(TabId, usize),
    TogglePinned(TabId, usize),
    ToggleOffline(TabId, usize),
    OpenTarget(String),
    OpenTargetBackground(String),
}

#[derive(Debug, Clone)]
enum BookmarksViewMessage {
    Stream(TabId, VirtualStreamMessage),
}

struct BookmarksCore {
    entries: Vec<BookmarkEntry>,
}

type BookmarksPlugin = BookmarksCore;

impl BookmarksCore {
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
                    summary: "Strict split between pure bough-runtime cores and bough-iced views."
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

    fn status_labels(
        item: &BookmarkEntry,
    ) -> (&'static str, &'static str, &'static str, &'static str) {
        (
            if item.offline { "OFFLINE" } else { "READY" },
            if item.unread {
                "Unread: ON"
            } else {
                "Unread: OFF"
            },
            if item.pinned {
                "Pinned: ON"
            } else {
                "Pinned: OFF"
            },
            if item.offline {
                "Alert: OFFLINE"
            } else {
                "Status: OK"
            },
        )
    }

    fn state_hash(&self) -> u64 {
        self.entries.iter().fold(0u64, |acc, e| {
            (acc << 3)
                ^ (u64::from(e.unread)
                    | (u64::from(e.pinned) << 1)
                    | (u64::from(e.offline) << 2))
        })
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

    fn scroll_intent_from_target(
        &self,
        tab_id: TabId,
        target: StreamScrollTarget<()>,
    ) -> ScrollIntent {
        let op = match target {
            StreamScrollTarget::SnapStart => ScrollOp::SnapTop,
            StreamScrollTarget::SnapEnd => ScrollOp::SnapBottom,
            StreamScrollTarget::FocusStep { index, is_down, .. } => ScrollOp::AlignItem {
                item_key: index as u64,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::FocusStep { is_down },
            },
            StreamScrollTarget::FocusBody { index, is_down, .. } => ScrollOp::AlignItem {
                item_key: index as u64,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down },
            },
            StreamScrollTarget::AlignEdge {
                index, align_top, ..
            } => ScrollOp::AlignItem {
                item_key: index as u64,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge { align_top },
            },
            StreamScrollTarget::AlignBody {
                index, align_top, ..
            } => ScrollOp::AlignItem {
                item_key: index as u64,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::AlignEdge { align_top },
            },
        };
        ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op,
        }
    }
}

impl PluginCore for BookmarksCore {
    type Route = BookmarksRoute;
    type Settings = ();
    type Message = BookmarksMessage;
    type TabState = BookmarkTabState;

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
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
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
            PluginTask::none(),
        ))
    }

    fn on_event(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let len = self.entries.len();
        match event {
            PluginEvent::SessionTreeLoaded(tabs) => {
                for (tid, _, _, is_priv) in tabs {
                    let _ = state.tab_or_default(tid, is_priv);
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
                let _ = state.tab_or_default(tab_id, is_private);
            }
            PluginEvent::KeybindAction(action) => {
                if let Some(tid) = ctx.active_tab {
                    let is_priv = state.is_tab_private(tid);
                    let stream = &mut state.tab_or_default(tid, is_priv).stream;
                    match action.as_str() {
                        STREAM_ACTION_NEXT => {
                            if let Some(target) = stream.navigate_next(len, None) {
                                return PluginOutcome::none()
                                    .with_scroll_intent(self.scroll_intent_from_target(tid, target));
                            }
                        }
                        STREAM_ACTION_PREV => {
                            if let Some(target) = stream.navigate_prev(len, None) {
                                return PluginOutcome::none()
                                    .with_scroll_intent(self.scroll_intent_from_target(tid, target));
                            }
                        }
                        STREAM_ACTION_TOP => {
                            if let Some(target) = stream.navigate_top(len) {
                                return PluginOutcome::none()
                                    .with_scroll_intent(self.scroll_intent_from_target(tid, target));
                            }
                        }
                        STREAM_ACTION_BOTTOM => {
                            if let Some(target) = stream.navigate_bottom(len) {
                                return PluginOutcome::none()
                                    .with_scroll_intent(self.scroll_intent_from_target(tid, target));
                            }
                        }
                        STREAM_ACTION_ACTIVATE => {
                            let idx = stream.focused_idx;
                            if let Some(entry) = self.entries.get(idx) {
                                return PluginOutcome::none().with_cross_url(
                                    ctx.active_tab,
                                    entry.target_uri.clone(),
                                    CrossUrlMode::OpenChild,
                                );
                            }
                        }
                        _ => {}
                    }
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
            BookmarksMessage::FocusItem(tid, idx) => {
                let is_priv = state.is_tab_private(tid);
                let len = self.entries.len();
                let clamped = idx.min(len.saturating_sub(1));
                state.tab_or_default(tid, is_priv).stream.set_focus(clamped, None);
                PluginOutcome::none()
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
}

struct BookmarksIcedView {
    streams: HashMap<TabId, (bool, VirtualStreamController)>,
    fallback_stream: VirtualStreamController,
}

impl Default for BookmarksIcedView {
    fn default() -> Self {
        Self::new()
    }
}

impl BookmarksIcedView {
    fn new() -> Self {
        Self {
            streams: HashMap::new(),
            fallback_stream: VirtualStreamController::new(),
        }
    }

    fn stream_cfg(core: &BookmarksCore, tab_id: TabId) -> VirtualStreamConfig {
        let mut cfg = VirtualStreamConfig::new(format!("bookmarks_scroller_{tab_id}"));
        cfg.width_mode = CardWidthMode::Expand;
        cfg.state_hash = core.state_hash();
        cfg
    }

    fn card_id(tab_id: TabId, idx: usize) -> iced::widget::Id {
        iced::widget::Id::from(format!("bookmark_card_{tab_id}_{idx}"))
    }

    fn ensure_tab_controller(
        &mut self,
        core: &BookmarksCore,
        tab_id: TabId,
        is_private: bool,
        tab_state: Option<&BookmarkTabState>,
    ) -> &mut VirtualStreamController {
        let entries = &core.entries;
        let (_, ctrl) = self
            .streams
            .entry(tab_id)
            .or_insert_with(|| (is_private, VirtualStreamController::new()));
        if let Some(ts) = tab_state {
            ctrl.stream = ts.stream.clone();
        }
        ctrl.hydrate_bodies(entries.len(), |i| {
            entries
                .get(i)
                .map(|e| (e.id, Cow::Borrowed(e.summary.as_str())))
        });
        ctrl
    }

    fn render_card<'a>(
        core: &'a BookmarksCore,
        tab_id: TabId,
        ctrl: &'a VirtualStreamController,
        focused_idx: usize,
        idx: usize,
        width_len: Length,
        p: AppPalette,
    ) -> Element<'a, ViewEvent<BookmarksMessage, BookmarksViewMessage>> {
        let item = &core.entries[idx];
        let (pill, unread_lbl, pinned_lbl, alert_lbl) = BookmarksCore::status_labels(item);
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
            .focused(idx == focused_idx)
            .semantic_border(border)
            .on_press(ViewEvent::Core(BookmarksMessage::FocusItem(tab_id, idx)))
            .on_middle_press(ViewEvent::Core(BookmarksMessage::OpenTargetBackground(
                item.target_uri.clone(),
            )))
            .push_header_item(universal_card_pill(pill, &p))
            .push_header_item(text(item.title.clone()).size(13).color(p.accent).boxed())
            .push_header_item(text(item.target_uri.clone()).size(11).color(p.text_muted).boxed())
            .push_right_header_item(universal_card_action_button(
                unread_lbl,
                Some(ViewEvent::Core(BookmarksMessage::ToggleUnread(tab_id, idx))),
                &p,
            ))
            .push_right_header_item(universal_card_action_button(
                pinned_lbl,
                Some(ViewEvent::Core(BookmarksMessage::TogglePinned(tab_id, idx))),
                &p,
            ))
            .push_right_header_item(universal_card_action_button(
                alert_lbl,
                Some(ViewEvent::Core(BookmarksMessage::ToggleOffline(
                    tab_id, idx,
                ))),
                &p,
            ))
            .push_right_header_item(universal_card_action_button(
                "Open →",
                Some(ViewEvent::Core(BookmarksMessage::OpenTarget(
                    item.target_uri.clone(),
                ))),
                &p,
            ))
            .body(ctrl.selectable_body(
                idx,
                item.id,
                None,
                &item.summary,
                SelectableBodyStyle::new(&p, 1.0, 13.0),
                move |m| ViewEvent::View(BookmarksViewMessage::Stream(tab_id, m)),
            ))
            .into_element()
    }
}

impl IntoRegisteredPlugin for BookmarksCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, BookmarksIcedView::new())
    }
}

impl PluginView<BookmarksCore> for BookmarksIcedView {
    type ViewMessage = BookmarksViewMessage;

    fn view<'a>(
        &'a self,
        core: &'a BookmarksCore,
        tab_id: TabId,
        route: &BookmarksRoute,
        snap: ViewSnapshot<'a, BookmarksRoute, BookmarkTabState>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<BookmarksMessage, BookmarksViewMessage>> {
        let p = ctx.palette;
        let badge = core.compute_badge();
        let toolbar = Toolbar::new(&p)
            .title(format!("🔖 Bookmarks ({})", route.filter))
            .push_pill(format!("{} unread", badge.primary_count))
            .push_pill(format!("{} pinned", badge.highlight_count))
            .view();

        let focused_idx = snap.tab(tab_id).map_or(0, BookmarkTabState::focused_idx);
        let ctrl = self
            .streams
            .get(&tab_id)
            .map(|(_, c)| c)
            .unwrap_or(&self.fallback_stream);
        let stream = ctrl.view_cards_with_keys(
            core.entries.len(),
            Self::stream_cfg(core, tab_id),
            |idx| core.entries[idx].id,
            |idx| core.card_spec(idx).1,
            |idx, width_len, _outer_w| {
                Self::render_card(core, tab_id, ctrl, focused_idx, idx, width_len, p)
            },
            move |m| ViewEvent::View(BookmarksViewMessage::Stream(tab_id, m)),
        );

        PageLayout::view(toolbar, stream, &p)
    }

    fn on_core_event(
        &mut self,
        core: &BookmarksCore,
        ctx: PluginUpdateContext,
        state: ViewStateRef<'_, BookmarksRoute, BookmarkTabState>,
        event: &PluginEvent<BookmarksRoute>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<BookmarksMessage, BookmarksViewMessage>> {
        match event {
            PluginEvent::SessionTreeLoaded(tabs) => {
                for (tid, _, _, is_priv) in tabs {
                    self.ensure_tab_controller(core, *tid, *is_priv, state.tab(*tid));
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
                self.ensure_tab_controller(core, *tab_id, *is_private, state.tab(*tab_id));
            }
            _ => {
                if let Some(tid) = ctx.active_tab {
                    self.ensure_tab_controller(core, tid, state.is_tab_private(tid), state.tab(tid));
                }
            }
        }
        self.on_core_outcome(core, ctx, state, scroll_intents)
    }

    fn on_core_outcome(
        &mut self,
        core: &BookmarksCore,
        ctx: PluginUpdateContext,
        state: ViewStateRef<'_, BookmarksRoute, BookmarkTabState>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<BookmarksMessage, BookmarksViewMessage>> {
        if let Some(tid) = ctx.active_tab {
            self.ensure_tab_controller(core, tid, state.is_tab_private(tid), state.tab(tid));
        }
        execute_scroll_intents(
            scroll_intents,
            |tid, _| iced::widget::Id::from(format!("bookmarks_scroller_{tid}")),
            |tid, item_key, _, _| Self::card_id(tid, item_key as usize),
        )
    }

    fn handle_view_message(
        &mut self,
        core: &mut BookmarksCore,
        ctx: PluginUpdateContext,
        mut state: ViewStateRef<'_, BookmarksRoute, BookmarkTabState>,
        msg: BookmarksViewMessage,
    ) -> bough_iced::PluginViewUpdateResult<BookmarksCore, BookmarksViewMessage> {
        match msg {
            BookmarksViewMessage::Stream(tid, smsg) => {
                let is_priv = state.is_tab_private(tid);
                let cfg = Self::stream_cfg(core, tid);
                let ctrl = self.ensure_tab_controller(core, tid, is_priv, state.tab(tid));
                let est =
                    ctrl.estimate_card_heights(core.entries.len(), &cfg, |i| core.card_spec(i));
                let card_id_fn = |idx: usize, _: Option<&()>| Self::card_id(tid, idx);
                let entries = &core.entries;
                let (out, task) = ctrl.update_with_bodies(
                    smsg,
                    VirtualStreamUpdateParams::new(cfg.scroller_id, &est, &card_id_fn),
                    |i| {
                        entries
                            .get(i)
                            .map(|e| (e.id, Cow::Borrowed(e.summary.as_str())))
                    },
                    move |m| ViewEvent::View(BookmarksViewMessage::Stream(tid, m)),
                );
                state.tab_or_default(tid, is_priv).stream = ctrl.stream.clone();
                let core_out = match out {
                    VirtualStreamOutcome::LinkClicked(url) => Some(
                        PluginOutcome::none().with_cross_url(
                            ctx.active_tab,
                            url,
                            CrossUrlMode::OpenChild,
                        ),
                    ),
                    VirtualStreamOutcome::Activated(idx) => {
                        core.entries.get(idx).map(|entry| {
                            PluginOutcome::none().with_cross_url(
                                ctx.active_tab,
                                entry.target_uri.clone(),
                                CrossUrlMode::OpenChild,
                            )
                        })
                    }
                    _ => None,
                };
                (core_out, task)
            }
        }
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.streams.remove(&tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.streams.remove(&tab_id);
    }

    fn on_all_private_closed(&mut self) {
        self.streams.retain(|_, (is_priv, _)| !*is_priv);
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
    use bough_core::TestSandbox;
    use bough_iced::{ShellCommand, ShellMessage};

    #[test]
    fn test_multi_view_headless_runtime_router_cores() {
        use bough_core::{KeyModifiers, ShellSettings, Size2D, WindowGeometry};
        use bough_runtime::{
            MediaStore, RuntimeRouter, RuntimeWindowId, ShellProfile as RtProfile, ShellWorkspace,
        };

        let sandbox = TestSandbox::new("multi_view_headless_router");
        let profile = RtProfile::sandboxed("mv-headless", "MV Headless", false, &sandbox);
        let settings = ShellSettings::default();
        let mut router = RuntimeRouter::new()
            .with_plugin(NotesCore::new())
            .with_plugin(BookmarksCore::new())
            .with_initial_typed_tab::<NotesCore>(
                "notes",
                None,
                &NoteRoute {
                    slug: "welcome".to_string(),
                },
            )
            .with_initial_typed_tab::<BookmarksCore>(
                "bookmarks",
                Some(0),
                &BookmarksRoute {
                    filter: "all".to_string(),
                },
            );
        let _ = router.init_all(&profile, &settings);
        let wid = RuntimeWindowId::unique();
        let (ws, fx) =
            ShellWorkspace::from_single_tree(wid, router.default_tree(false), WindowGeometry::default());
        let mut media = MediaStore::new();
        let _ = router.reconcile(&ws, &fx, KeyModifiers::EMPTY, &mut media, &settings, false);

        let ctx = PluginUpdateContext {
            active_tab: Some(1),
            is_private: false,
            current_window: Some(wid),
            window_size: Size2D::new(960.0, 720.0),
            modifiers: KeyModifiers::EMPTY,
        };
        let out = router.dispatch_event(
            &ws,
            "bookmarks",
            ctx,
            &mut media,
            PluginEvent::KeybindAction(STREAM_ACTION_NEXT.to_string()),
        );
        assert_eq!(out.scroll_intents.len(), 1);
        assert_eq!(
            router
                .plugin_tabs::<BookmarksCore>("bookmarks")
                .and_then(|s| s.get(1))
                .map(BookmarkTabState::focused_idx),
            Some(1)
        );
    }

    #[test]
    fn test_multi_view_cross_plugin_routing_and_badges() {
        let sandbox = TestSandbox::new("multi_view_cross_plugin");
        let profile =
            ShellProfile::sandboxed("bough-multi-view", "Bough Multi-View", false, &sandbox);
        let (mut shell, _) = BrowserShell::new(profile, build_demo_router());
        assert_eq!(shell.focused_tree().expect("focused tree").nodes.len(), 2);

        // Select child bookmarks tab and focus card #2
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::SelectNextTab));
        let bookmarks_tab = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .unwrap_or(0);
        let _ = shell.send_plugin_message::<BookmarksPlugin>(
            "bookmarks",
            BookmarksMessage::FocusItem(bookmarks_tab, 2),
        );
        assert_eq!(
            shell
                .plugin_tabs::<BookmarksPlugin>("bookmarks")
                .and_then(|s| s.get(bookmarks_tab))
                .map(BookmarkTabState::focused_idx),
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
    }

    #[test]
    fn test_bookmarks_plugin_stream_keybinds_and_card_spec_heights() {
        use bough_iced::{DomainKeyCode, DomainNamedKey, KeyPressInput};

        let sandbox = TestSandbox::new("multi_view_stream_keys");
        let profile =
            ShellProfile::sandboxed("bough-multi-view", "Bough Multi-View", false, &sandbox);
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
                .map(BookmarkTabState::focused_idx)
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
        let cfg = BookmarksIcedView::stream_cfg(&plugin, bookmarks_tab);
        let wide_h =
            wide_ctrl.estimate_card_heights(plugin.entries.len(), &cfg, |i| plugin.card_spec(i));
        let narrow_h =
            narrow_ctrl.estimate_card_heights(plugin.entries.len(), &cfg, |i| plugin.card_spec(i));
        assert!(
            narrow_h[0] > wide_h[0],
            "Narrow viewport must wrap the 7 header items and increase estimated card height ({} vs {})",
            narrow_h[0],
            wide_h[0]
        );
    }
}
