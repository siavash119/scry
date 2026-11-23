//! Toolkit-independent `ChanCore` (`PluginCore`) owning URL claiming, `TabSession` state
//! orchestration, async Tokio tasks (`PluginTask`), `TabBadge` rollups, `Container` merged streams,
//! `PostDraft` / CAPTCHA / deletion workflows, declarative `ChanSettingsSection`s, `ScrollIntent`s,
//! `ClipboardPayload`/`ClipboardRead`, `FileDialog`s, `ChanScreenshotJob` resolution, and CLI dispatch.

pub mod geometry;
pub mod message;
pub mod plugin;
pub mod screenshot;
pub mod tasks;
pub mod update;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use bough_core::{CustomColors, KeyModifiers, PluginTabStore};
use bough_runtime::{
    ClipboardPayload, ExternalMediaPlayer, PluginContext, PluginOutcome, PluginTopology,
    ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamScrollerKind,
};

use crate::model::api::ChanClient;
use crate::model::archive_store::ArchiveStore;
use crate::model::cookie_store::ChanCookieStore;
use crate::model::filter::FilterRule;
use crate::model::session::{NavTarget, NestedReplyPath, PendingFrameRequest};
use crate::model::settings::AppSettings;
use crate::model::tab::{ChanRoute, ChildThreadInfo, TabId, TabKind};

pub use message::{
    ArchiveMessage, BoardMessage, CatalogMessage, Message, PostStreamMessage, QuickReplyMessage,
    StreamViewport,
};
pub use crate::model::session::{TabSession, is_post_visible, is_thread_visible};
pub use crate::model::settings::{ChanSettingsState as GenericChanSettingsState, SettingsMessage};
pub use screenshot::{ChanScreenshotJob, RenderedScreenshot, resolve_screenshot_output_path};
pub use tasks::{
    download_and_load_clipboard_media_payload, download_and_open_video,
    download_thread_post_original, load_media_clipboard_payload,
};
pub use update::quick_reply::QUICK_REPLY_PANEL_KEY;

pub const CHAN_PLUGIN_ID: &str = "chan";

pub type ChanSettingsState = crate::model::settings::ChanSettingsState<String>;
pub type ChanTopology<'a> = PluginTopology<'a, ChanRoute>;
pub type ChanOutcome = PluginOutcome<ChanRoute, Message>;

/// Presentation-cache synchronization hints emitted by [`ChanCore`] during domain updates and
/// drained by toolkit `PluginView` adapters (such as `ChanIcedView`).
#[derive(Debug, Clone)]
pub enum ViewSyncHint {
    EnsureTab {
        tab_id: TabId,
        is_private: bool,
    },
    EnsurePostAt {
        tab_id: TabId,
        is_private: bool,
        idx: usize,
    },
    EnsurePostNo {
        tab_id: TabId,
        is_private: bool,
        post_no: u64,
    },
    EnsureNestedPath {
        tab_id: TabId,
        is_private: bool,
        path: NestedReplyPath,
        post_no: u64,
    },
    HydrateNavTarget {
        tab_id: TabId,
        is_private: bool,
        tab_kind: TabKind,
        nav: NavTarget,
    },
    SyncDraftEditor {
        tab_id: TabId,
        is_private: bool,
    },
    RebuildComments {
        tab_id: TabId,
        is_private: bool,
    },
    InvalidateAllExpandedMediaLayouts,
    InvalidateTabAllLayouts(TabId),
    InvalidateTabPostLayout {
        tab_id: TabId,
        post_no: u64,
    },
    WarmCaptchaChallenge {
        tab_id: TabId,
    },
    SyncGif(bough_core::MediaKey),
}

/// Toolkit-independent imageboard and local SQLite archiver core plugin (`PluginCore`).
pub struct ChanCore {
    pub default_state: TabSession,
    pub settings: AppSettings,
    pub settings_state: ChanSettingsState,
    pub client: ChanClient,
    pub archive: ArchiveStore,
    pub is_refreshing: bool,
    pub current_modifiers: KeyModifiers,
    pub window_width: f32,
    pub window_height: f32,
    pub compiled_filters: Vec<FilterRule>,
    pub media_player: ExternalMediaPlayer,
    pub cookie_store: ChanCookieStore,
    pub shell_default_user_agent: String,
    pub use_account_cookies_in_private_tabs: bool,
    pub sandbox_browser_dirs: Vec<PathBuf>,
    pub last_clipboard_payload: Option<ClipboardPayload>,
    pub next_screenshot_seq: u64,
    pub latest_clipboard_screenshot_seq: u64,
    pub latest_private_clipboard_screenshot: Option<(u64, u64)>,
    pub private_screenshot_epoch: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub plugin_ctx: Option<PluginContext>,
    pub pending_route_target_posts: HashMap<(String, u64), u64>,
    pub pending_post_url_lookups: std::collections::HashSet<(String, u64)>,
    pub public_cross_threads: HashMap<(String, u64), std::sync::Arc<crate::model::api::Thread>>,
    pub public_post_to_thread: HashMap<(String, u64), u64>,
    pub public_negative_cross_posts: std::collections::HashSet<(String, u64)>,
    pub public_board_you_posts: HashMap<String, HashMap<u64, String>>,
    view_hints: Mutex<Vec<ViewSyncHint>>,
}

impl Default for ChanCore {
    fn default() -> Self {
        Self::new_plugin()
    }
}

impl ChanCore {
    pub fn new() -> Self {
        Self::new_plugin()
    }

    pub fn new_plugin() -> Self {
        Self::with_settings(AppSettings::default())
    }

    pub fn with_settings(settings: AppSettings) -> Self {
        let settings_state = ChanSettingsState::new(&settings);
        let compiled_filters = settings.compile_filters();
        let cookie_store = ChanCookieStore::in_memory();
        cookie_store.sync_domain_specs(&settings.site, &settings.external_archives);
        let mut client = ChanClient::with_fixtures(settings.site.clone());
        client.set_cookie_store(cookie_store.shared().clone());
        client.set_default_user_agent(&settings.user_agent);
        settings.apply_to_client(&client);
        client.set_external_archives(
            settings
                .external_archives
                .iter()
                .filter(|p| p.is_loopback())
                .cloned()
                .collect(),
        );
        let archive = ArchiveStore::new(&settings.storage_directory);
        let default_state = TabSession {
            show_archive_subposts: settings.show_archive_subposts,
            stream: bough_core::VirtualStream {
                viewport_width: (1280.0_f32 - 250.0).max(400.0),
                viewport_height: (840.0_f32 - 80.0).max(300.0),
                ..Default::default()
            },
            ..Default::default()
        };
        let shell_default_user_agent = bough_core::DEFAULT_SHELL_USER_AGENT.to_string();
        Self {
            default_state,
            settings,
            settings_state,
            client,
            archive,
            is_refreshing: false,
            current_modifiers: KeyModifiers::EMPTY,
            window_width: 1030.0,
            window_height: 840.0,
            compiled_filters,
            media_player: ExternalMediaPlayer::new(),
            cookie_store,
            shell_default_user_agent,
            use_account_cookies_in_private_tabs: false,
            sandbox_browser_dirs: Vec::new(),
            last_clipboard_payload: None,
            next_screenshot_seq: 1,
            latest_clipboard_screenshot_seq: 0,
            latest_private_clipboard_screenshot: None,
            private_screenshot_epoch: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            plugin_ctx: None,
            pending_route_target_posts: HashMap::new(),
            pending_post_url_lookups: std::collections::HashSet::new(),
            public_cross_threads: HashMap::new(),
            public_post_to_thread: HashMap::new(),
            public_negative_cross_posts: std::collections::HashSet::new(),
            public_board_you_posts: HashMap::new(),
            view_hints: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn effective_clipboard_screenshot_seq(&self) -> u64 {
        let cur_epoch = self
            .private_screenshot_epoch
            .load(std::sync::atomic::Ordering::Acquire);
        let priv_seq = self
            .latest_private_clipboard_screenshot
            .filter(|&(_, ep)| ep == cur_epoch)
            .map_or(0, |(s, _)| s);
        self.latest_clipboard_screenshot_seq.max(priv_seq)
    }

    pub(crate) fn push_view_hint(&self, hint: ViewSyncHint) {
        if let Ok(mut guard) = self.view_hints.lock() {
            guard.push(hint);
        }
    }

    pub fn take_view_hints(&self) -> Vec<ViewSyncHint> {
        if let Ok(mut guard) = self.view_hints.lock() {
            std::mem::take(&mut *guard)
        } else {
            Vec::new()
        }
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn view_hints_len(&self) -> usize {
        self.view_hints.lock().map_or(0, |g| g.len())
    }

    pub fn is_sandboxed(&self) -> bool {
        self.plugin_ctx.as_ref().is_none_or(|c| c.is_sandboxed)
    }

    pub fn set_sandbox_browser_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.sandbox_browser_dirs = dirs;
    }

    pub(crate) fn trigger_cf_retry(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        cross_child_key: Option<u64>,
    ) -> bough_runtime::PluginTask<Message> {
        if let Some(ck) = cross_child_key {
            let target_opt = tabs
                .get(tab_id)
                .and_then(|s| s.cross_quote_states.get(&ck))
                .map(|cs| {
                    (
                        cs.board_code().to_string(),
                        cs.resolved_thread_no(),
                        cs.post_key(),
                    )
                });
            if let Some((board_code, thread_no, post_key)) = target_opt {
                let clean_board = ArchiveStore::clean_board(&board_code);
                let raw_no = crate::model::api::post::decode_archive_subpost_key(post_key)
                    .map(|(n, _)| n)
                    .unwrap_or(post_key);
                self.public_negative_cross_posts
                    .remove(&(clean_board.clone(), raw_no));
                if let Some(st) = tabs.get_mut(tab_id) {
                    st.negative_cross_posts.remove(&(clean_board, raw_no));
                }
                return self.request_cross_quote_resolution(
                    tabs,
                    topo,
                    tab_id,
                    board_code,
                    thread_no,
                    post_key,
                    crate::model::api::RequestPriority::Interactive,
                );
            }
            return bough_runtime::PluginTask::none();
        }
        self.manual_refresh_tab(tabs, topo, out, tab_id)
    }

    pub fn should_use_fixture_transport(&self) -> bool {
        self.is_sandboxed() && !self.settings.site.is_loopback()
    }

    pub(crate) fn effective_client_external_archives(
        &self,
    ) -> Vec<crate::model::api::ExternalArchiveProvider> {
        if self.is_sandboxed() {
            self.settings
                .external_archives
                .iter()
                .filter(|p| p.is_loopback())
                .cloned()
                .collect()
        } else {
            self.settings.external_archives.clone()
        }
    }

    pub fn effective_default_user_agent(&self) -> String {
        let chan_ua = self.settings.user_agent.trim();
        if !chan_ua.is_empty() && chan_ua != bough_core::DEFAULT_SHELL_USER_AGENT {
            chan_ua.to_string()
        } else {
            self.shell_default_user_agent.clone()
        }
    }

    pub fn sync_cookie_and_privacy_to_client(&self) {
        self.cookie_store
            .sync_domain_specs(&self.settings.site, &self.settings.external_archives);
        self.client
            .set_default_user_agent(self.effective_default_user_agent());
        self.client
            .set_use_account_cookies_in_private_tabs(self.use_account_cookies_in_private_tabs);
        self.client.set_is_sandboxed(self.is_sandboxed());
    }

    pub fn rebuild_client(&mut self) {
        let prev_private = self.client.private_bytes().clone();
        let mut next = if self.should_use_fixture_transport() {
            ChanClient::with_fixtures(self.settings.site.clone())
        } else {
            ChanClient::new_with_rate_limits(
                self.settings.site.clone(),
                self.settings.rate_limit_config(),
            )
        };
        next.share_session_state_from(&self.client);
        next.set_cookie_store(self.cookie_store.shared().clone());
        self.settings.apply_to_client(&next);
        next.set_external_archives(self.effective_client_external_archives());
        next.bind_private_bytes(prev_private);
        self.client = next;
        self.sync_cookie_and_privacy_to_client();
    }

    pub fn rebuild_archive(&mut self) {
        self.archive = ArchiveStore::new(&self.settings.storage_directory);
    }

    pub fn default_storage_directory(&self) -> PathBuf {
        self.plugin_ctx
            .as_ref()
            .map(|c| c.default_data_subdir("storage"))
            .unwrap_or_else(AppSettings::default_storage_dir)
    }

    pub fn default_screenshots_directory(&self) -> PathBuf {
        self.plugin_ctx
            .as_ref()
            .map(|c| c.default_data_subdir("screenshots"))
            .unwrap_or_else(AppSettings::default_screenshots_dir)
    }

    pub fn effective_theme_colors(&self) -> CustomColors {
        self.plugin_ctx
            .as_ref()
            .map(|c| c.effective_theme.clone())
            .unwrap_or_default()
    }

    pub fn scroller_kind_for_tab_kind(tab_kind: &TabKind) -> Option<StreamScrollerKind> {
        match tab_kind {
            TabKind::View(ChanRoute::Thread { .. }) => Some(StreamScrollerKind::Thread),
            TabKind::View(ChanRoute::Board { .. }) => Some(StreamScrollerKind::Board),
            TabKind::View(ChanRoute::Catalog { .. }) => Some(StreamScrollerKind::Catalog),
            TabKind::Container => Some(StreamScrollerKind::Container),
            TabKind::View(ChanRoute::Archive { .. }) => Some(StreamScrollerKind::Archive),
            _ => None,
        }
    }

    /// Consumes a queued [`PendingFrameRequest`] on `tab_id` and translates it into a toolkit-free [`ScrollIntent`].
    pub fn take_pending_frame_scroll_intent(
        &self,
        tabs: &mut PluginTabStore<TabSession>,
        tab_id: TabId,
        tab_kind: &TabKind,
    ) -> Option<ScrollIntent> {
        let scroller = Self::scroller_kind_for_tab_kind(tab_kind)?;
        let request = tabs.get_mut(tab_id)?.take_pending_frame_request()?;
        let op = match request {
            PendingFrameRequest::ScrollToPost(post_no) => ScrollOp::AlignItem {
                item_key: post_no,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge { align_top: true },
            },
            PendingFrameRequest::CheckExpandedMedia(path) => {
                let item_key = *path.first()?;
                let (is_expanded, is_selected) = tabs
                    .get(tab_id)
                    .map(|s| {
                        (
                            s.is_media_path_expanded(&path),
                            s.is_focused_media_path(tab_kind, &path, &self.compiled_filters),
                        )
                    })
                    .unwrap_or((false, false));
                let sub_path = (path.len() > 1).then_some(path);
                ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::Media,
                    mode: ScrollAlignMode::ExpandedMedia {
                        is_expanded,
                        is_selected,
                    },
                }
            }
            PendingFrameRequest::CheckExpandedCard(path) => {
                let item_key = *path.first()?;
                let sub_path = (path.len() > 1).then_some(path);
                ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::ExpandedCard,
                }
            }
            PendingFrameRequest::CheckCollapsedCard(path) => {
                let item_key = *path.first()?;
                let sub_path = (path.len() > 1).then_some(path);
                ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::CollapsedCard,
                }
            }
        };
        Some(ScrollIntent {
            tab_id,
            scroller,
            op,
        })
    }

    pub fn tab_kind(topo: ChanTopology<'_>, tab_id: TabId) -> Option<TabKind> {
        if topo.is_container(tab_id) {
            Some(TabKind::Container)
        } else if let Some(route) = topo.route(tab_id) {
            Some(TabKind::View(route.clone()))
        } else if topo
            .workspace
            .get_tab(tab_id)
            .is_some_and(|n| matches!(n.kind, bough_core::ShellTabKind::Blank))
        {
            Some(TabKind::Blank)
        } else {
            None
        }
    }

    pub fn active_tab_kind(topo: ChanTopology<'_>) -> Option<(TabId, TabKind)> {
        let id = topo.active_tab?;
        Some((id, Self::tab_kind(topo, id)?))
    }

    pub fn is_replaceable_blank(topo: ChanTopology<'_>, tab_id: TabId) -> bool {
        topo.workspace
            .get_tab(tab_id)
            .is_some_and(|n| {
                matches!(n.kind, bough_core::ShellTabKind::Blank) && n.children.is_empty()
            })
    }

    pub fn tab_unread_count(topo: ChanTopology<'_>, tab_id: TabId) -> usize {
        topo.tab_badge(tab_id).map_or(0, |b| b.primary_count)
    }

    pub fn tab_unread_you_count(topo: ChanTopology<'_>, tab_id: TabId) -> usize {
        topo.tab_badge(tab_id).map_or(0, |b| b.highlight_count)
    }

    pub fn is_tab_dead(topo: ChanTopology<'_>, tab_id: TabId) -> bool {
        topo.tab_badge(tab_id)
            .is_some_and(|b| b.alert_label.as_deref() == Some("404"))
    }

    pub fn collect_child_threads(
        topo: ChanTopology<'_>,
        container_id: TabId,
    ) -> Vec<ChildThreadInfo> {
        let container_is_private = topo.is_tab_private(container_id);
        topo.container_children(container_id)
            .into_iter()
            .filter_map(|(cid, route)| {
                if let ChanRoute::Thread {
                    board_code,
                    thread_no,
                    title,
                    site,
                } = route
                {
                    Some(ChildThreadInfo {
                        tab_id: cid,
                        board_code: board_code.clone(),
                        thread_no: *thread_no,
                        title: title.clone(),
                        site: site.clone(),
                        is_private: container_is_private || topo.is_tab_private(cid),
                    })
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn is_tab_private(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> bool {
        tabs.is_tab_private(tab_id) || topo.is_tab_private(tab_id)
    }

    pub fn is_active_context_private(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> bool {
        topo.workspace
            .focused_window()
            .is_some_and(|w| w.is_private_window())
            || topo
                .active_tab
                .is_some_and(|id| self.is_tab_private(tabs, topo, id))
    }

    /// Returns `Some(&self.archive)` for public tabs and `None` for private tabs so private tabs
    /// never read or write local archive files or SQLite state.
    pub fn archive_for_tab(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> Option<&ArchiveStore> {
        (!self.is_tab_private(tabs, topo, tab_id)).then_some(&self.archive)
    }

    pub(crate) fn index_public_thread(
        &mut self,
        board_code: &str,
        thread_no: u64,
        thread: &std::sync::Arc<crate::model::api::Thread>,
    ) {
        let clean = ArchiveStore::clean_board(board_code);
        if clean.is_empty() || thread_no == 0 {
            return;
        }
        for p in &thread.posts {
            if p.no > 0 {
                self.public_post_to_thread
                    .insert((clean.clone(), p.no), thread_no);
            }
        }
        self.public_cross_threads
            .insert((clean, thread_no), std::sync::Arc::clone(thread));
    }

    /// Returns `true` if `(board_code, thread_no)` is present in the shared non-private cross-thread RAM cache.
    pub fn has_public_cross_thread(&self, board_code: &str, thread_no: u64) -> bool {
        let clean = ArchiveStore::clean_board(board_code);
        self.public_cross_threads.contains_key(&(clean, thread_no))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn request_cross_quote_resolution(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        board_code: String,
        known_thread_no: Option<u64>,
        post_key: u64,
        priority: crate::model::api::RequestPriority,
    ) -> bough_runtime::PluginTask<Message> {
        use crate::model::api::post::{decode_archive_subpost_key, encode_cross_thread_child_key};
        use crate::model::session::CrossQuoteState;

        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let clean_board = ArchiveStore::clean_board(&board_code);
        let raw_no = decode_archive_subpost_key(post_key)
            .map(|(n, _)| n)
            .unwrap_or(post_key);
        let child_key = encode_cross_thread_child_key(&clean_board, post_key);

        let is_negatively_cached = if is_private {
            tabs.get(tab_id).is_some_and(|s| {
                s.negative_cross_posts
                    .contains(&(clean_board.clone(), raw_no))
            })
        } else {
            self.public_negative_cross_posts
                .contains(&(clean_board.clone(), raw_no))
        };
        if is_negatively_cached {
            let st = tabs.entry_or_default(tab_id, is_private);
            st.set_cross_quote_state(
                child_key,
                CrossQuoteState::NotFound {
                    board_code: clean_board,
                    post_key,
                },
            );
            self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
            return bough_runtime::PluginTask::none();
        }

        let resolved_thread_no = known_thread_no.filter(|&t| t > 0).or_else(|| {
            if is_private {
                tabs.get(tab_id).and_then(|s| {
                    s.cross_threads.iter().find_map(|((b, t), th)| {
                        (b == &clean_board && th.find_post(post_key).is_some()).then_some(*t)
                    })
                })
            } else {
                self.public_post_to_thread
                    .get(&(clean_board.clone(), raw_no))
                    .copied()
            }
        });

        let cached_arc = resolved_thread_no.and_then(|t_no| {
            if let Some(arc) = tabs
                .get(tab_id)
                .and_then(|s| s.cross_threads.get(&(clean_board.clone(), t_no)).cloned())
            {
                return Some(arc);
            }
            if !is_private {
                if let Some(arc) = self
                    .public_cross_threads
                    .get(&(clean_board.clone(), t_no))
                    .cloned()
                {
                    return Some(arc);
                }
                for open in topo.open_tabs() {
                    if !open.is_private
                        && let ChanRoute::Thread {
                            board_code: ref b,
                            thread_no: open_t,
                            ..
                        } = *open.route
                        && open_t == t_no
                        && b.eq_ignore_ascii_case(&clean_board)
                        && let Some(td) = tabs.get(open.tab_id).and_then(|s| s.thread_data())
                    {
                        return Some(std::sync::Arc::new(td.clone()));
                    }
                }
            }
            None
        });

        if let (Some(t_no), Some(th_arc)) = (resolved_thread_no, cached_arc) {
            let has_board_you =
                is_private || self.public_board_you_posts.contains_key(&clean_board);
            if th_arc.find_post(post_key).is_some() && has_board_you {
                let st = tabs.entry_or_default(tab_id, is_private);
                if !is_private
                    && let Some(byou) = self.public_board_you_posts.get(&clean_board)
                {
                    let prev = st.cross_board_you_posts.insert(clean_board.clone(), byou.clone());
                    if prev.as_ref() != Some(byou) {
                        st.bump_body_pool_clear_epoch();
                    }
                }
                st.insert_cross_thread(&clean_board, t_no, th_arc);
                st.set_cross_quote_state(
                    child_key,
                    CrossQuoteState::Resolved {
                        board_code: clean_board,
                        thread_no: t_no,
                        post_key,
                    },
                );
                self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                return bough_runtime::PluginTask::none();
            }

            if th_arc.is_dead() && th_arc.external_archive_synced {
                if !is_private {
                    self.public_negative_cross_posts
                        .insert((clean_board.clone(), raw_no));
                }
                let st = tabs.entry_or_default(tab_id, is_private);
                if is_private {
                    st.negative_cross_posts
                        .insert((clean_board.clone(), raw_no));
                }
                st.set_cross_quote_state(
                    child_key,
                    CrossQuoteState::NotFound {
                        board_code: clean_board,
                        post_key,
                    },
                );
                self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                return bough_runtime::PluginTask::none();
            }

            // Stale-cache refresh: target_post_no is absent from non-dead/unsynced cached thread!
            let st = tabs.entry_or_default(tab_id, is_private);
            st.set_cross_quote_state(
                child_key,
                CrossQuoteState::Loading {
                    board_code: clean_board.clone(),
                    thread_no: Some(t_no),
                    post_key,
                },
            );
            self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
            return crate::core::tasks::resolve_and_fetch_cross_quote(
                self.client.for_tab(is_private),
                (!is_private).then(|| self.archive.clone()),
                tab_id,
                child_key,
                clean_board,
                Some(t_no),
                post_key,
                Some((*th_arc).clone()),
                true,
                priority,
            );
        }

        let st = tabs.entry_or_default(tab_id, is_private);
        st.set_cross_quote_state(
            child_key,
            CrossQuoteState::Loading {
                board_code: clean_board.clone(),
                thread_no: resolved_thread_no,
                post_key,
            },
        );
        self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
        crate::core::tasks::resolve_and_fetch_cross_quote(
            self.client.for_tab(is_private),
            (!is_private).then(|| self.archive.clone()),
            tab_id,
            child_key,
            clean_board,
            resolved_thread_no,
            post_key,
            None,
            false,
            priority,
        )
    }

    pub(crate) fn resolve_quote_for_tab_path(
        &self,
        tabs: &PluginTabStore<TabSession>,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: &[u64],
        raw_target: &crate::model::api::post::QuoteTarget,
    ) -> crate::model::api::post::ResolvedQuote {
        use crate::model::api::post::{QuoteTarget, ResolvedQuote, is_cross_thread_child_key};

        let root_single_thread = match tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => Some((ArchiveStore::clean_board(board_code), *thread_no)),
            _ => None,
        };

        if let Some(state) = tabs.get(tab_id) {
            if !path.is_empty()
                && let Some((post, post_board, post_thread_no, opt_thread)) =
                    state.post_and_thread_at_path(tab_kind, path)
            {
                let is_cross_parent = path
                    .last()
                    .is_some_and(|&k| is_cross_thread_child_key(k));
                let r = post.resolve_quote_target(
                    &post_board,
                    post_thread_no,
                    |k| {
                        if let Some(t) = opt_thread {
                            t.find_post(k).is_some()
                        } else {
                            state
                                .post_stream(tab_kind)
                                .is_some_and(|s| s.find_by_no(k).is_some())
                        }
                    },
                    raw_target,
                );
                if is_cross_parent
                    && let ResolvedQuote::Local(local_k) = r
                {
                    let clean_pb = ArchiveStore::clean_board(&post_board);
                    let matches_root = root_single_thread
                        .as_ref()
                        .is_some_and(|(rb, rt)| rb == &clean_pb && *rt == post_thread_no);
                    if !matches_root {
                        return ResolvedQuote::CrossThread {
                            board_code: clean_pb,
                            thread_no: Some(post_thread_no),
                            post_key: local_k,
                        };
                    }
                }
                return r;
            }

            if path.is_empty()
                && let Some((fpost, fthread, fboard)) =
                    state.focused_post_with_context(tab_kind, &self.compiled_filters)
            {
                let is_cross_focus = state
                    .focused_nested_path()
                    .and_then(|p| p.last())
                    .is_some_and(|&k| is_cross_thread_child_key(k));
                let clean_fb = ArchiveStore::clean_board(&fboard);
                let r = fpost.resolve_quote_target(
                    &clean_fb,
                    fthread,
                    |k| {
                        if is_cross_focus {
                            state
                                .cross_threads
                                .get(&(clean_fb.clone(), fthread))
                                .is_some_and(|t| t.find_post(k).is_some())
                        } else {
                            state
                                .post_stream(tab_kind)
                                .is_some_and(|s| s.find_by_no(k).is_some())
                        }
                    },
                    raw_target,
                );
                if is_cross_focus
                    && let ResolvedQuote::Local(local_k) = r
                {
                    let matches_root = root_single_thread
                        .as_ref()
                        .is_some_and(|(rb, rt)| rb == &clean_fb && *rt == fthread);
                    if !matches_root {
                        return ResolvedQuote::CrossThread {
                            board_code: clean_fb,
                            thread_no: Some(fthread),
                            post_key: local_k,
                        };
                    }
                }
                // Also check if another post in the stream holds an explicit `<a href>` link for this quote
                if let ResolvedQuote::CrossThread {
                    ref board_code,
                    thread_no: None,
                    post_key,
                } = r
                    && let Some(stream) = state.post_stream(tab_kind)
                {
                    let raw_no = crate::model::api::post::decode_archive_subpost_key(post_key)
                        .map(|(n, _)| n)
                        .unwrap_or(post_key);
                    for item in stream.iter() {
                        if let Some(link) = item.post.effective_quote_link_targets().iter().find(|l| {
                            l.post_no == raw_no && l.board_code.eq_ignore_ascii_case(board_code)
                        }) {
                            return ResolvedQuote::CrossThread {
                                board_code: board_code.clone(),
                                thread_no: (link.thread_no > 0).then_some(link.thread_no),
                                post_key,
                            };
                        }
                    }
                }
                return r;
            }
        }

        match raw_target {
            QuoteTarget::Url(u) => ResolvedQuote::Url(u.clone()),
            QuoteTarget::CrossBoard(b) => ResolvedQuote::CrossBoard(ArchiveStore::clean_board(b)),
            QuoteTarget::Local(k) => {
                let in_stream = tabs
                    .get(tab_id)
                    .and_then(|s| s.post_stream(tab_kind))
                    .is_some_and(|s| s.find_by_no(*k).is_some());
                if in_stream {
                    ResolvedQuote::Local(*k)
                } else if let Some((rb, _)) = root_single_thread {
                    if tabs
                        .get(tab_id)
                        .and_then(|s| s.thread_data())
                        .is_some()
                    {
                        ResolvedQuote::CrossThread {
                            board_code: rb,
                            thread_no: None,
                            post_key: *k,
                        }
                    } else {
                        ResolvedQuote::Local(*k)
                    }
                } else {
                    ResolvedQuote::Local(*k)
                }
            }
            QuoteTarget::CrossThread {
                board_code,
                thread_no,
                post_no,
            } => {
                let clean_b = ArchiveStore::clean_board(board_code);
                match post_no {
                    Some(p_no) => ResolvedQuote::CrossThread {
                        board_code: clean_b,
                        thread_no: (*thread_no > 0).then_some(*thread_no),
                        post_key: *p_no,
                    },
                    None => ResolvedQuote::CrossThread {
                        board_code: clean_b,
                        thread_no: None,
                        post_key: *thread_no,
                    },
                }
            }
        }
    }

    /// Resolves the archive target directory corresponding to the active view.
    pub fn active_target_archive_dir(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> PathBuf {
        let storage_dir = self.settings.storage_directory.clone();
        let store = if self.archive.storage_dir() == storage_dir {
            self.archive.clone()
        } else {
            ArchiveStore::new(&storage_dir)
        };
        if let Some((active_id, kind)) = Self::active_tab_kind(topo) {
            match kind {
                TabKind::View(ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                }) => {
                    let op_time = tabs
                        .get(active_id)
                        .and_then(|s| s.thread_data())
                        .and_then(|t| t.op().map(|op| op.time))
                        .unwrap_or(1729324800);
                    store.resolve_thread_dir(&board_code, op_time, thread_no)
                }
                TabKind::View(ChanRoute::Board { board_code, .. }) => {
                    storage_dir.join(ArchiveStore::clean_board(&board_code))
                }
                TabKind::Container => {
                    if let Some(state) = tabs.get(active_id)
                        && let Some(item) = state.merged_posts().get(state.focused_idx)
                    {
                        store.resolve_thread_dir(&item.board_code, item.post.time, item.thread_no)
                    } else {
                        storage_dir
                    }
                }
                TabKind::View(ChanRoute::Archive { board_code }) => {
                    if let Some(b) = board_code {
                        storage_dir.join(ArchiveStore::clean_board(&b))
                    } else {
                        storage_dir
                    }
                }
                _ => storage_dir,
            }
        } else {
            storage_dir
        }
    }
}
