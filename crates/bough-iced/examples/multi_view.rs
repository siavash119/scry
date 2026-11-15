//! Non-imageboard multi-view browser showcase built on `bough-iced`.
//!
//! Composes two independent `ViewPlugin`s inside a single `BrowserShell<ViewRouter>`:
//! 1. `NotesPlugin` (`note://<slug>`): interlinked workspace notes with live in-page `SearchBar`
//!    match counting/stepping, in-place navigation (`[◀][▶]` `RouteHistory`), and child tree tabs.
//! 2. `BookmarksPlugin` (`bookmarks://<filter>`): reading list & service monitor demonstrating
//!    `TabBadge` primary unread counts, `@pinned` highlight badges, and `OFFLINE` alert pills.

use std::collections::HashMap;

use bough_iced::{
    text_input_style, toolbar_pill, AppPalette, BrowserShell, HostOutcome, NavAction, PageLayout,
    PluginRoute, SearchStatus, TabBadge, TabId, TabSearchState, Toolbar, ViewPlugin, ViewRouter,
};
use iced::widget::{button, column, container, row, scrollable, text, text_input, Space};
use iced::{Alignment, Element, Length, Task, Widget};

#[derive(Debug, Clone)]
struct NoteDoc {
    title: String,
    lines: Vec<String>,
    links: Vec<(String, String)>,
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
    drafts: HashMap<TabId, String>,
    active_slugs: HashMap<TabId, String>,
    search_cursor: HashMap<TabId, usize>,
}

impl NotesPlugin {
    fn new() -> Self {
        let mut docs = HashMap::new();
        docs.insert(
            "welcome".to_string(),
            NoteDoc {
                title: "Welcome to Bough".to_string(),
                lines: vec![
                    "Bough is a general-purpose Tree Style Tab desktop browser shell for iced.".to_string(),
                    "Every tab maintains its own Back/Forward RouteHistory stack in the sidebar.".to_string(),
                    "Press Ctrl+F to search lines in this note and step matches with Enter.".to_string(),
                    "Right-click any tab to indent, outdent, rename, or open a Private Tab.".to_string(),
                ],
                links: vec![
                    ("architecture".to_string(), "Architecture Notes".to_string()),
                    ("roadmap".to_string(), "Plugin Roadmap".to_string()),
                ],
            },
        );
        docs.insert(
            "architecture".to_string(),
            NoteDoc {
                title: "Architecture Notes".to_string(),
                lines: vec![
                    "bough-core holds pure Rust tree, badge, keybind, and session state.".to_string(),
                    "bough-iced renders the Tree Style Tab sidebar, Toolbar, PageLayout, and SearchBar.".to_string(),
                    "ViewRouter dispatches URL schemes like note:// and bookmarks:// to ViewPlugins.".to_string(),
                ],
                links: vec![
                    ("welcome".to_string(), "Welcome to Bough".to_string()),
                    ("roadmap".to_string(), "Plugin Roadmap".to_string()),
                ],
            },
        );
        docs.insert(
            "roadmap".to_string(),
            NoteDoc {
                title: "Plugin Roadmap".to_string(),
                lines: vec![
                    "Custom views can represent knowledge bases, log viewers, dashboards, or feeds.".to_string(),
                    "Container tabs group related research branches into collapsible folders.".to_string(),
                ],
                links: vec![("welcome".to_string(), "Welcome to Bough".to_string())],
            },
        );
        Self {
            docs,
            drafts: HashMap::new(),
            active_slugs: HashMap::new(),
            search_cursor: HashMap::new(),
        }
    }

    fn ensure_doc(&mut self, slug: &str) -> &NoteDoc {
        self.docs
            .entry(slug.to_string())
            .or_insert_with(|| NoteDoc {
                title: format!("Note: {}", slug),
                lines: vec![format!("Fresh workspace note for '{}'.", slug)],
                links: vec![("welcome".to_string(), "Welcome to Bough".to_string())],
            })
    }

    fn matching_line_indices(&self, tab_id: TabId, query: &str) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let Some(slug) = self.active_slugs.get(&tab_id) else {
            return Vec::new();
        };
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
    type Message = NotesMessage;

    fn id(&self) -> &'static str {
        "notes"
    }

    fn parse_url(
        &mut self,
        input: &str,
        _is_private: bool,
    ) -> Option<(PluginRoute, Task<Self::Message>)> {
        let raw_slug = input.strip_prefix("note://")?;
        let slug = if raw_slug.trim().is_empty() {
            "welcome"
        } else {
            raw_slug.trim()
        };
        let title = self.ensure_doc(slug).title.clone();
        Some((
            PluginRoute {
                plugin_id: "notes".to_string(),
                uri: format!("note://{}", slug),
                title,
                icon: "📝".to_string(),
            },
            Task::none(),
        ))
    }

    fn on_tab_activated(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        _is_private: bool,
    ) -> Task<Self::Message> {
        let slug = route
            .uri
            .strip_prefix("note://")
            .unwrap_or("welcome")
            .to_string();
        self.ensure_doc(&slug);
        self.active_slugs.insert(tab_id, slug);
        Task::none()
    }

    fn on_tab_closed(&mut self, tab_id: TabId, _is_private: bool) {
        self.drafts.remove(&tab_id);
        self.active_slugs.remove(&tab_id);
        self.search_cursor.remove(&tab_id);
    }

    fn update(
        &mut self,
        active_tab: Option<TabId>,
        _is_private: bool,
        msg: Self::Message,
    ) -> HostOutcome<PluginRoute, Self::Message> {
        match msg {
            NotesMessage::DraftChanged(tid, val) => {
                self.drafts.insert(tid, val);
                HostOutcome::none()
            }
            NotesMessage::AppendLine(tid) => {
                let text_line = self.drafts.remove(&tid).unwrap_or_default();
                if !text_line.trim().is_empty()
                    && let Some(slug) = self.active_slugs.get(&tid).cloned()
                    && let Some(doc) = self.docs.get_mut(&slug)
                {
                    doc.lines.push(text_line.trim().to_string());
                }
                HostOutcome::none()
            }
            NotesMessage::NavigateInPlace(slug, title) => {
                self.ensure_doc(&slug);
                HostOutcome::none().with_nav(
                    active_tab,
                    NavAction::ReplaceActive {
                        route: PluginRoute {
                            plugin_id: "notes".to_string(),
                            uri: format!("note://{}", slug),
                            title: title.clone(),
                            icon: "📝".to_string(),
                        },
                        title,
                    },
                )
            }
            NotesMessage::OpenChildTab(slug, title) => {
                self.ensure_doc(&slug);
                HostOutcome::none().with_nav(
                    active_tab,
                    NavAction::OpenNew {
                        route: PluginRoute {
                            plugin_id: "notes".to_string(),
                            uri: format!("note://{}", slug),
                            title: title.clone(),
                            icon: "📝".to_string(),
                        },
                        title,
                    },
                )
            }
            NotesMessage::OpenBookmarks => HostOutcome::none().with_nav(
                active_tab,
                NavAction::FocusOrOpen {
                    route: PluginRoute {
                        plugin_id: "bookmarks".to_string(),
                        uri: "bookmarks://all".to_string(),
                        title: "Bookmarks & Monitor".to_string(),
                        icon: "🔖".to_string(),
                    },
                    title: "Bookmarks & Monitor".to_string(),
                    focus: true,
                },
            ),
        }
    }

    fn view<'a>(
        &'a self,
        tab_id: TabId,
        route: &'a PluginRoute,
        is_private: bool,
        search: Option<&'a TabSearchState>,
        palette: &'a AppPalette,
    ) -> Element<'a, Self::Message> {
        let p = *palette;
        let slug = route.uri.strip_prefix("note://").unwrap_or("welcome");
        let doc_opt = self.docs.get(slug);
        let line_count = doc_opt.map(|d| d.lines.len()).unwrap_or(0);

        let mut toolbar = Toolbar::new(palette)
            .title(format!("📝 {}", route.title))
            .push_pill(format!("{} paragraphs", line_count))
            .push_right_button("🔖 Bookmarks", NotesMessage::OpenBookmarks);

        if is_private {
            toolbar = toolbar.push_pill("🕶️ Private");
        }

        let query = search.map(|s| s.query.as_str()).unwrap_or("");
        let highlight_on = search.map(|s| s.highlight_enabled).unwrap_or(true);
        let matches = self.matching_line_indices(tab_id, query);
        let active_match_line = self
            .search_cursor
            .get(&tab_id)
            .copied()
            .and_then(|idx| matches.get(idx).copied());

        let mut body_col: iced::widget::Column<Element<'_, Self::Message>> =
            column![].spacing(10).padding(20);

        if let Some(doc) = doc_opt {
            for (idx, line) in doc.lines.iter().enumerate() {
                let is_match = highlight_on && matches.contains(&idx);
                let is_current = highlight_on && active_match_line == Some(idx);
                let card = container(text(line.clone()).size(14).color(if is_current {
                    iced::Color::BLACK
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
                        color: if is_match { p.match_highlight } else { p.border_color },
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
                    let child_btn = button(text(format!("↳ {} (Child Tab)", target_title)).size(12))
                        .padding([4, 8])
                        .on_press(NotesMessage::OpenChildTab(s2, t2));

                    links_row = links_row.push(in_place_btn.boxed()).push(child_btn.boxed());
                }
                body_col = body_col.push(Space::new().height(Length::Fixed(6.0)).boxed());
                body_col = body_col.push(links_row.boxed());
            }
        }

        let draft_val = self.drafts.get(&tab_id).map(String::as_str).unwrap_or("");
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
            scrollable(body_col).height(Length::Fill).boxed(),
            palette,
        )
    }

    fn search_status(&self, tab_id: TabId, query: &str) -> SearchStatus {
        let matches = self.matching_line_indices(tab_id, query);
        if matches.is_empty() {
            SearchStatus::default()
        } else {
            let idx = self
                .search_cursor
                .get(&tab_id)
                .copied()
                .unwrap_or(0)
                .min(matches.len() - 1);
            SearchStatus {
                match_count: matches.len(),
                current_match_idx: Some(idx),
            }
        }
    }

    fn on_search_query_changed(
        &mut self,
        tab_id: TabId,
        _query: &str,
    ) -> Task<Self::Message> {
        self.search_cursor.insert(tab_id, 0);
        Task::none()
    }

    fn on_search_step(
        &mut self,
        tab_id: TabId,
        forward: bool,
        query: &str,
    ) -> Task<Self::Message> {
        let count = self.matching_line_indices(tab_id, query).len();
        if count > 0 {
            let cur = self.search_cursor.get(&tab_id).copied().unwrap_or(0);
            let next = if forward {
                (cur + 1) % count
            } else if cur == 0 {
                count - 1
            } else {
                cur - 1
            };
            self.search_cursor.insert(tab_id, next);
        }
        Task::none()
    }
}

#[derive(Debug, Clone)]
struct BookmarkEntry {
    title: String,
    target_uri: String,
    unread: bool,
    pinned: bool,
    offline: bool,
}

#[derive(Debug, Clone)]
enum BookmarksMessage {
    ToggleUnread(TabId, usize),
    TogglePinned(TabId, usize),
    ToggleOffline(TabId, usize),
    OpenTarget(String, String),
}

struct BookmarksPlugin {
    entries: Vec<BookmarkEntry>,
}

impl BookmarksPlugin {
    fn new() -> Self {
        Self {
            entries: vec![
                BookmarkEntry {
                    title: "Welcome Note".to_string(),
                    target_uri: "note://welcome".to_string(),
                    unread: true,
                    pinned: true,
                    offline: false,
                },
                BookmarkEntry {
                    title: "Architecture Spec".to_string(),
                    target_uri: "note://architecture".to_string(),
                    unread: true,
                    pinned: false,
                    offline: false,
                },
                BookmarkEntry {
                    title: "Plugin Roadmap".to_string(),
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
}

impl ViewPlugin for BookmarksPlugin {
    type Message = BookmarksMessage;

    fn id(&self) -> &'static str {
        "bookmarks"
    }

    fn parse_url(
        &mut self,
        input: &str,
        _is_private: bool,
    ) -> Option<(PluginRoute, Task<Self::Message>)> {
        let filter = input.strip_prefix("bookmarks://")?;
        let clean = if filter.trim().is_empty() {
            "all"
        } else {
            filter.trim()
        };
        Some((
            PluginRoute {
                plugin_id: "bookmarks".to_string(),
                uri: format!("bookmarks://{}", clean),
                title: format!("Bookmarks ({})", clean),
                icon: "🔖".to_string(),
            },
            Task::none(),
        ))
    }

    fn update(
        &mut self,
        active_tab: Option<TabId>,
        _is_private: bool,
        msg: Self::Message,
    ) -> HostOutcome<PluginRoute, Self::Message> {
        match msg {
            BookmarksMessage::ToggleUnread(tid, idx) => {
                if let Some(entry) = self.entries.get_mut(idx) {
                    entry.unread = !entry.unread;
                }
                HostOutcome::none().with_badge(tid, self.compute_badge())
            }
            BookmarksMessage::TogglePinned(tid, idx) => {
                if let Some(entry) = self.entries.get_mut(idx) {
                    entry.pinned = !entry.pinned;
                }
                HostOutcome::none().with_badge(tid, self.compute_badge())
            }
            BookmarksMessage::ToggleOffline(tid, idx) => {
                if let Some(entry) = self.entries.get_mut(idx) {
                    entry.offline = !entry.offline;
                }
                HostOutcome::none().with_badge(tid, self.compute_badge())
            }
            BookmarksMessage::OpenTarget(uri, title) => HostOutcome::none().with_nav(
                active_tab,
                NavAction::OpenNew {
                    route: PluginRoute {
                        plugin_id: String::new(),
                        uri,
                        title: title.clone(),
                        icon: "📝".to_string(),
                    },
                    title,
                },
            ),
        }
    }

    fn view<'a>(
        &'a self,
        tab_id: TabId,
        route: &'a PluginRoute,
        _is_private: bool,
        _search: Option<&'a TabSearchState>,
        palette: &'a AppPalette,
    ) -> Element<'a, Self::Message> {
        let p = *palette;
        let badge = self.compute_badge();
        let toolbar = Toolbar::new(palette)
            .title(format!("🔖 {}", route.title))
            .push_pill(format!("{} unread", badge.primary_count))
            .push_pill(format!("{} pinned", badge.highlight_count))
            .view();

        let mut list: iced::widget::Column<Element<'_, Self::Message>> =
            column![].spacing(8).padding(20);

        for (idx, item) in self.entries.iter().enumerate() {
            let open_btn = button(
                row![
                    text(item.title.clone()).size(14).color(p.text_primary),
                    text(item.target_uri.clone()).size(12).color(p.text_muted),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .on_press(BookmarksMessage::OpenTarget(
                item.target_uri.clone(),
                item.title.clone(),
            ));

            let unread_btn = button(
                text(if item.unread { "Unread: ON" } else { "Unread: OFF" }).size(11),
            )
            .padding([6, 10])
            .on_press(BookmarksMessage::ToggleUnread(tab_id, idx));

            let pin_btn = button(
                text(if item.pinned { "Pinned: ON" } else { "Pinned: OFF" }).size(11),
            )
            .padding([6, 10])
            .on_press(BookmarksMessage::TogglePinned(tab_id, idx));

            let off_btn = button(
                text(if item.offline {
                    "Alert: OFFLINE"
                } else {
                    "Status: OK"
                })
                .size(11),
            )
            .padding([6, 10])
            .on_press(BookmarksMessage::ToggleOffline(tab_id, idx));

            let status_pill = if item.offline {
                toolbar_pill("OFFLINE", palette)
            } else {
                toolbar_pill("READY", palette)
            };

            list = list.push(
                row![open_btn, status_pill, unread_btn, pin_btn, off_btn]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .boxed(),
            );
        }

        PageLayout::view(toolbar, scrollable(list).height(Length::Fill).boxed(), palette)
    }
}

fn build_demo_router() -> ViewRouter {
    ViewRouter::new("Bough Multi-View")
        .with_url_placeholder("Open note://<slug> or bookmarks://all...")
        .with_plugin(NotesPlugin::new())
        .with_plugin(BookmarksPlugin::new())
        .with_initial_tab(
            None,
            PluginRoute {
                plugin_id: "notes".to_string(),
                uri: "note://welcome".to_string(),
                title: "Welcome to Bough".to_string(),
                icon: "📝".to_string(),
            },
        )
        .with_initial_tab(
            Some(0),
            PluginRoute {
                plugin_id: "bookmarks".to_string(),
                uri: "bookmarks://all".to_string(),
                title: "Bookmarks (all)".to_string(),
                icon: "🔖".to_string(),
            },
        )
}

fn main() -> iced::Result {
    iced::daemon(
        || BrowserShell::boot_daemon(build_demo_router()),
        BrowserShell::update,
        BrowserShell::view_window,
    )
    .title(BrowserShell::window_title)
    .subscription(BrowserShell::subscription)
    .run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bough_iced::{RouterMessage, ShellCommand, ShellMessage};

    #[test]
    fn test_multi_view_cross_plugin_routing_and_badges() {
        let (mut shell, _) = BrowserShell::new(build_demo_router());
        assert_eq!(shell.tab_tree.nodes.len(), 2);

        // Select child bookmarks tab and toggle offline alert badge
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::SelectNextTab));
        let bookmarks_tab = shell.tab_tree.active_tab_id.unwrap_or(0);
        let _ = shell.update(ShellMessage::View(RouterMessage {
            plugin_id: "bookmarks".to_string(),
            payload: Box::new(BookmarksMessage::ToggleOffline(bookmarks_tab, 0)),
        }));
        let node = shell.tab_tree.nodes.get(&bookmarks_tab);
        assert_eq!(
            node.and_then(|n| n.badge.alert_label.as_deref()),
            Some("OFFLINE")
        );

        // Cross-plugin navigation from BookmarksPlugin -> NotesPlugin via URI resolution
        let _ = shell.update(ShellMessage::View(RouterMessage {
            plugin_id: "bookmarks".to_string(),
            payload: Box::new(BookmarksMessage::OpenTarget(
                "note://roadmap".to_string(),
                "Plugin Roadmap".to_string(),
            )),
        }));
        assert_eq!(shell.tab_tree.nodes.len(), 3);
        assert_eq!(shell.sidebar_url_input, "note://roadmap");
        let _ = shell.view();
    }
}
