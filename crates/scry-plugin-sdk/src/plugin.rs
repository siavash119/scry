//! Toolkit-independent `PluginCore` trait, `PluginTopology`, `PluginSnapshot`, `PluginStateRef`,
//! `PluginUpdateContext`, `PluginSubscriptions`, and `PluginOutcome` effects.

use std::any::Any;
use std::future::Future;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use scry_core::{
    AuthRecoveryAction, ContainerViewMode, FeedItem, KeyModifiers, KeyPressInput, NavAction,
    PluginCliSubcommand, PluginKeybindSpec, PluginTabStore, ShellCommand, Size2D, TabBadge, TabId,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::media::MediaStore;
use crate::profile::PluginContext;
use crate::route::{PluginHeaderAction, PluginRoute, PluginRouteMeta, PluginSettingsSection, SettingsStatus};
use crate::settings_spec::{FileDialogRequest, SettingsSectionSpec};
use crate::workspace::{RuntimeWindowId, ShellWorkspace};

/// In-page search match counter and active match index reported by a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchStatus {
    pub match_count: usize,
    pub current_match_idx: Option<usize>,
}

/// Alias for [`SearchStatus`].
pub type SearchMatchStatus = SearchStatus;

/// Per-tab in-page search bar query and highlight toggle state owned by the shell.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TabSearchState {
    pub query: String,
    pub highlight_enabled: bool,
}

/// Declarative commands emitted by a plugin for shell-hosted `DockablePanel`s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginPanelAction {
    Open {
        panel_key: String,
        pin_to_tab: Option<TabId>,
    },
    OpenForTab {
        panel_key: String,
        tab_id: TabId,
    },
    Toggle {
        panel_key: String,
    },
    ToggleForTab {
        panel_key: String,
        tab_id: TabId,
    },
    Close {
        panel_key: String,
    },
    CloseForTab {
        panel_key: String,
        tab_id: TabId,
    },
    SetPin {
        panel_key: String,
        pinned_tab_id: Option<TabId>,
    },
    SetDetached {
        panel_key: String,
        tab_id: Option<TabId>,
        detached: bool,
    },
    ToggleDetach {
        panel_key: String,
        tab_id: Option<TabId>,
    },
}

/// Navigation mode when a plugin requests opening an arbitrary URL that may belong to another plugin
/// or an external browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossUrlMode {
    OpenChild,
    OpenChildBackground,
    OpenPrivateChild,
    OpenPrivateChildBackground,
    OpenBackground,
    ReplaceActive,
    ForceExternal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossUrlRequest {
    pub source_tab: Option<TabId>,
    pub url: String,
    pub mode: CrossUrlMode,
}

#[derive(Debug, Clone)]
pub struct RouteInPlaceUpdate<R> {
    pub tab_id: TabId,
    pub route: R,
    pub new_title: Option<String>,
    pub record_history: bool,
}

/// Toolkit-free context supplied to [`PluginCore::update`], [`PluginCore::on_event`], and [`PluginCore::on_input`].
#[derive(Debug, Clone, Copy)]
pub struct PluginUpdateContext {
    pub active_tab: Option<TabId>,
    pub is_private: bool,
    pub current_window: Option<RuntimeWindowId>,
    pub window_size: Size2D,
    pub modifiers: KeyModifiers,
    pub post_font_size: u16,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
}

impl PluginUpdateContext {
    pub fn effective_post_font_scale(&self) -> f32 {
        scry_core::post_font_scale(self.post_font_size)
    }
}

impl Default for PluginUpdateContext {
    fn default() -> Self {
        Self {
            active_tab: None,
            is_private: false,
            current_window: None,
            window_size: Size2D::new(1280.0, 840.0),
            modifiers: KeyModifiers::EMPTY,
            post_font_size: scry_core::DEFAULT_POST_FONT_SIZE_PT,
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
        }
    }
}

/// Lightweight borrowed descriptor of a live open tab belonging to a plugin.
#[derive(Debug)]
pub struct LivePluginTab<'a, R> {
    pub tab_id: TabId,
    pub parent_id: Option<TabId>,
    pub route: &'a R,
    pub title: &'a str,
    pub badge: &'a TabBadge,
    pub is_private: bool,
}

impl<R> Clone for LivePluginTab<'_, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R> Copy for LivePluginTab<'_, R> {}

/// Read-only snapshot of an open `DockablePanel` owned by a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPanelInfo {
    pub panel_key: String,
    pub tab_id: Option<TabId>,
    pub pinned_tab_id: Option<TabId>,
    pub is_detached: bool,
}

/// Read-only shell context supplied to [`PluginCore::sidebar_header_actions`].
#[derive(Debug, Clone, Copy, Default)]
pub struct PluginHeaderContext<'a> {
    pub open_panels: &'a [OpenPanelInfo],
    pub active_route: Option<&'a PluginRoute>,
}

impl<'a> PluginHeaderContext<'a> {
    pub fn new(open_panels: &'a [OpenPanelInfo], active_route: Option<&'a PluginRoute>) -> Self {
        Self {
            open_panels,
            active_route,
        }
    }

    pub fn active_typed<R: DeserializeOwned + Send + Sync + 'static>(&self) -> Option<&'a R> {
        self.active_route.and_then(|r| r.typed::<R>())
    }

    pub fn is_panel_open(&self, panel_key: &str) -> bool {
        self.open_panels.iter().any(|p| p.panel_key == panel_key)
    }

    pub fn is_tab_panel_open(&self, panel_key: &str, tab_id: TabId) -> bool {
        self.open_panels.iter().any(|p| {
            p.panel_key == panel_key && (p.tab_id == Some(tab_id) || p.tab_id.is_none())
        })
    }

    pub fn panel_pinned_tab(&self, panel_key: &str) -> Option<TabId> {
        self.open_panels
            .iter()
            .find(|p| p.panel_key == panel_key && p.tab_id.is_none())
            .and_then(|p| p.pinned_tab_id)
    }

    pub fn is_panel_detached(&self, panel_key: &str) -> bool {
        self.open_panels
            .iter()
            .any(|p| p.panel_key == panel_key && p.is_detached)
    }
}

/// Zero-sync live topology view over [`ShellWorkspace`] scoped to a single plugin.
pub struct PluginTopology<'a, R> {
    pub workspace: &'a ShellWorkspace,
    pub plugin_id: &'a str,
    pub active_tab: Option<TabId>,
    pub open_panels: &'a [OpenPanelInfo],
    _marker: PhantomData<fn() -> &'a R>,
}

impl<R> Clone for PluginTopology<'_, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R> Copy for PluginTopology<'_, R> {}

impl<'a, R> PluginTopology<'a, R> {
    pub fn new(
        workspace: &'a ShellWorkspace,
        plugin_id: &'a str,
        active_tab: Option<TabId>,
        open_panels: &'a [OpenPanelInfo],
    ) -> Self {
        Self {
            workspace,
            plugin_id,
            active_tab,
            open_panels,
            _marker: PhantomData,
        }
    }

    pub fn tab_title(&self, tab_id: TabId) -> Option<&'a str> {
        self.workspace.get_tab(tab_id).map(|n| n.title.as_str())
    }

    pub fn tab_badge(&self, tab_id: TabId) -> Option<&'a TabBadge> {
        self.workspace.get_tab(tab_id).map(|n| &n.badge)
    }

    pub fn tab_parent(&self, tab_id: TabId) -> Option<TabId> {
        self.workspace.get_tab(tab_id).and_then(|n| n.parent_id)
    }

    pub fn is_tab_private(&self, tab_id: TabId) -> bool {
        self.workspace.is_tab_private(tab_id)
    }

    pub fn is_container(&self, tab_id: TabId) -> bool {
        self.workspace
            .get_tab(tab_id)
            .is_some_and(|n| n.is_container())
    }

    pub fn container_view_mode(&self, tab_id: TabId) -> Option<ContainerViewMode> {
        self.workspace
            .get_tab(tab_id)
            .filter(|n| n.is_container())
            .map(|n| n.container_view_mode)
    }

    pub fn is_panel_open(&self, panel_key: &str) -> bool {
        self.open_panels.iter().any(|p| p.panel_key == panel_key)
    }

    pub fn is_tab_panel_open(&self, panel_key: &str, tab_id: TabId) -> bool {
        self.open_panels.iter().any(|p| {
            p.panel_key == panel_key && (p.tab_id == Some(tab_id) || p.tab_id.is_none())
        })
    }

    pub fn is_tab_panel_detached(&self, panel_key: &str, tab_id: TabId) -> bool {
        self.open_panels.iter().any(|p| {
            p.panel_key == panel_key
                && (p.tab_id == Some(tab_id) || p.tab_id.is_none())
                && p.is_detached
        })
    }

    pub fn panel_pinned_tab(&self, panel_key: &str) -> Option<TabId> {
        self.open_panels
            .iter()
            .find(|p| p.panel_key == panel_key && p.tab_id.is_none())
            .and_then(|p| p.pinned_tab_id)
    }

    pub fn is_panel_detached(&self, panel_key: &str) -> bool {
        self.open_panels
            .iter()
            .any(|p| p.panel_key == panel_key && p.is_detached)
    }
}

impl<'a, R: DeserializeOwned + Send + Sync + 'static> PluginTopology<'a, R> {
    pub fn route(&self, tab_id: TabId) -> Option<&'a R> {
        let node = self.workspace.get_tab(tab_id)?;
        let pr = node.kind.as_view()?;
        if pr.plugin_id != self.plugin_id {
            return None;
        }
        pr.typed::<R>()
    }

    pub fn active_route(&self) -> Option<(TabId, &'a R)> {
        let tid = self.active_tab?;
        Some((tid, self.route(tid)?))
    }

    pub fn container_children(&self, container_id: TabId) -> Vec<(TabId, &'a R)> {
        self.workspace
            .container_descendants(container_id)
            .into_iter()
            .filter(|(_, pr, _, _)| pr.plugin_id == self.plugin_id)
            .filter_map(|(cid, pr, _, _)| Some((cid, pr.typed::<R>()?)))
            .collect()
    }

    pub fn open_tabs(&self) -> Vec<LivePluginTab<'a, R>> {
        let mut out = Vec::new();
        for (_, win) in self.workspace.iter_windows() {
            let tree = win.tab_tree();
            let is_priv_win = tree.is_private_window;
            let mut stack: Vec<TabId> = tree.root_tabs.iter().rev().copied().collect();
            while let Some(tid) = stack.pop() {
                if let Some(node) = tree.nodes.get(&tid) {
                    if let Some(pr) = node.kind.as_view()
                        && pr.plugin_id == self.plugin_id
                        && let Some(typed) = pr.typed::<R>()
                    {
                        out.push(LivePluginTab {
                            tab_id: tid,
                            parent_id: node.parent_id,
                            route: typed,
                            title: node.title.as_str(),
                            badge: &node.badge,
                            is_private: is_priv_win || node.is_private,
                        });
                    }
                    for &child_id in node.children.iter().rev() {
                        stack.push(child_id);
                    }
                }
            }
        }
        out
    }
}

/// Read-only snapshot of shell-managed per-tab state, live [`ShellWorkspace`] topology, open panels, and media store.
pub struct PluginSnapshot<'a, R, S, M = MediaStore> {
    pub tabs: &'a PluginTabStore<S>,
    pub topology: PluginTopology<'a, R>,
    pub media: &'a M,
}

impl<R, S, M> Clone for PluginSnapshot<'_, R, S, M> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R, S, M> Copy for PluginSnapshot<'_, R, S, M> {}

impl<'a, R, S, M> std::ops::Deref for PluginSnapshot<'a, R, S, M> {
    type Target = PluginTopology<'a, R>;

    fn deref(&self) -> &Self::Target {
        &self.topology
    }
}

impl<'a, R, S, M> PluginSnapshot<'a, R, S, M> {
    pub fn topology(&self) -> PluginTopology<'a, R> {
        self.topology
    }

    pub fn tab(&self, id: TabId) -> Option<&'a S> {
        self.tabs.get(id)
    }

    pub fn is_tab_private(&self, tab_id: TabId) -> bool {
        self.topology.is_tab_private(tab_id) || self.tabs.is_tab_private(tab_id)
    }

    pub fn map_media<'b, N>(&self, media: &'b N) -> PluginSnapshot<'b, R, S, N>
    where
        'a: 'b,
    {
        PluginSnapshot {
            tabs: self.tabs,
            topology: self.topology,
            media,
        }
    }
}

/// Mutable handle to shell-managed per-tab state, live [`ShellWorkspace`] topology, open panels, and media store.
pub struct PluginStateRef<'a, R, S, M = MediaStore> {
    pub tabs: &'a mut PluginTabStore<S>,
    pub topology: PluginTopology<'a, R>,
    pub media: &'a mut M,
}

impl<'a, R, S, M> std::ops::Deref for PluginStateRef<'a, R, S, M> {
    type Target = PluginTopology<'a, R>;

    fn deref(&self) -> &Self::Target {
        &self.topology
    }
}

impl<'a, R, S, M> PluginStateRef<'a, R, S, M> {
    pub fn topology(&self) -> PluginTopology<'a, R> {
        self.topology
    }

    pub fn tab(&self, id: TabId) -> Option<&S> {
        self.tabs.get(id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut S> {
        self.tabs.get_mut(id)
    }

    pub fn tab_or_default(&mut self, id: TabId, is_private: bool) -> &mut S
    where
        S: Default,
    {
        self.tabs.entry_or_default(id, is_private)
    }

    pub fn is_tab_private(&self, tab_id: TabId) -> bool {
        self.topology.is_tab_private(tab_id) || self.tabs.is_tab_private(tab_id)
    }

    pub fn as_snapshot(&self) -> PluginSnapshot<'_, R, S, M> {
        PluginSnapshot {
            tabs: self.tabs,
            topology: self.topology,
            media: self.media,
        }
    }
}

/// Declarative inline `AuthRecoveryBanner` action request emitted by [`PluginOutcome`] and
/// executed centrally by `ShellCore`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthRecoveryRequest {
    pub tab_id: Option<TabId>,
    pub sub_key: Option<u64>,
    pub is_private: bool,
    pub domain: String,
    pub browser_url: String,
    pub action: AuthRecoveryAction,
    pub sandbox_browser_dirs: Vec<PathBuf>,
}

/// Central shell completion payload delivered to [`PluginEvent::AuthRecoveryResolved`] after
/// `ShellCore` executes a browser cookie import, clipboard paste, or manual retry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthRecoveryResolution {
    pub tab_id: Option<TabId>,
    pub sub_key: Option<u64>,
    pub is_private: bool,
    pub is_manual_retry: bool,
    pub imported_count: usize,
    pub status_feedback: Option<String>,
}

/// Lifecycle, search, panel, and shell events delivered to [`PluginCore::on_event`].
#[derive(Debug, Clone)]
pub enum PluginEvent<R> {
    ProfilePathsChanged(Box<PluginContext>),
    SessionTreeLoaded(Vec<(TabId, R, TabBadge, bool)>),
    TabActivated {
        tab_id: TabId,
        route: R,
        is_private: bool,
    },
    TabOpenedBackground {
        tab_id: TabId,
        route: R,
        is_private: bool,
    },
    TabRestored {
        tab_id: TabId,
        route: R,
        is_private: bool,
    },
    AllPrivateClosed,
    ContainerActivated {
        container_id: TabId,
        descendants: Vec<(TabId, R)>,
        is_private: bool,
    },
    ContainerChildrenChanged {
        container_id: TabId,
        descendants: Vec<(TabId, R)>,
        is_private: bool,
    },
    ContainerInputsChanged {
        container_id: TabId,
        descendants: Vec<(TabId, R)>,
        is_private: bool,
    },
    HeaderAction(String),
    KeybindAction(String),
    CountedKeybindAction {
        action_id: String,
        count: u32,
    },
    WindowResized {
        active_tab: Option<TabId>,
        content_width: f32,
        content_height: f32,
    },
    FileDropped {
        window_id: Option<RuntimeWindowId>,
        active_tab: Option<TabId>,
        path: PathBuf,
    },
    SearchQueryChanged {
        tab_id: TabId,
        query: String,
    },
    SearchStep {
        tab_id: TabId,
        forward: bool,
        query: String,
    },
    SearchToggleHighlight {
        tab_id: TabId,
        enabled: bool,
    },
    SearchClosed {
        tab_id: TabId,
    },
    PanelClosed {
        panel_key: String,
        target_tab: Option<TabId>,
    },
    PanelPinChanged {
        panel_key: String,
        pinned_tab_id: Option<TabId>,
    },
    AuthRecoveryResolved(AuthRecoveryResolution),
}

/// Raw input events delivered to [`PluginCore::on_input`] when a plugin needs custom modal handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginInputEvent {
    RawKeyPress {
        input: KeyPressInput,
        is_input_focused: bool,
    },
    CloseOverlay {
        is_input_focused: bool,
    },
    MouseNav {
        forward: bool,
    },
}

/// Boxed `Send` future producing a plugin message `M`.
pub type PluginBoxFuture<M> = Pin<Box<dyn Future<Output = M> + Send + 'static>>;

/// Toolkit-free asynchronous and immediate task batch returned by [`PluginCore`] methods.
pub struct PluginTask<M> {
    ready: Vec<M>,
    futures: Vec<PluginBoxFuture<M>>,
}

impl<M> Default for PluginTask<M> {
    fn default() -> Self {
        Self::none()
    }
}

impl<M> std::fmt::Debug for PluginTask<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginTask")
            .field("ready_len", &self.ready.len())
            .field("futures_len", &self.futures.len())
            .finish()
    }
}

impl<M> PluginTask<M> {
    pub fn none() -> Self {
        Self {
            ready: Vec::new(),
            futures: Vec::new(),
        }
    }

    pub fn ready(msg: M) -> Self {
        Self {
            ready: vec![msg],
            futures: Vec::new(),
        }
    }

    pub fn done(msg: M) -> Self {
        Self::ready(msg)
    }

    pub fn future(fut: impl Future<Output = M> + Send + 'static) -> Self {
        Self {
            ready: Vec::new(),
            futures: vec![Box::pin(fut)],
        }
    }

    pub fn perform<T: Send + 'static>(
        fut: impl Future<Output = T> + Send + 'static,
        map: impl FnOnce(T) -> M + Send + 'static,
    ) -> Self
    where
        M: Send + 'static,
    {
        Self::future(async move { map(fut.await) })
    }

    pub fn batch(tasks: impl IntoIterator<Item = Self>) -> Self {
        let mut out = Self::none();
        for t in tasks {
            out.extend(t);
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.ready.is_empty() && self.futures.is_empty()
    }

    pub fn len(&self) -> usize {
        self.ready.len() + self.futures.len()
    }

    pub fn extend(&mut self, other: Self) {
        self.ready.extend(other.ready);
        self.futures.extend(other.futures);
    }

    pub fn into_parts(self) -> (Vec<M>, Vec<PluginBoxFuture<M>>) {
        (self.ready, self.futures)
    }

    pub fn map<N: Send + 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> PluginTask<N>
    where
        M: Send + 'static,
    {
        let ready = self.ready.into_iter().map(&f).collect();
        let futures = self
            .futures
            .into_iter()
            .map(|fut| {
                let f_c = f.clone();
                let mapped: PluginBoxFuture<N> = Box::pin(async move { f_c(fut.await) });
                mapped
            })
            .collect();
        PluginTask { ready, futures }
    }

    /// Awaits all immediate and asynchronous tasks in order, returning the collected messages.
    pub async fn collect_all(self) -> Vec<M> {
        let mut out = self.ready;
        for fut in self.futures {
            out.push(fut.await);
        }
        out
    }

    /// Spawns all asynchronous tasks concurrently on the active Tokio runtime (mirroring
    /// `BrowserShell`'s concurrent task execution) and collects every resulting message.
    pub async fn collect_all_concurrent(self) -> Vec<M>
    where
        M: Send + 'static,
    {
        let mut out = self.ready;
        let mut join_set = tokio::task::JoinSet::new();
        for fut in self.futures {
            join_set.spawn(fut);
        }
        while let Some(res) = join_set.join_next().await {
            if let Ok(msg) = res {
                out.push(msg);
            }
        }
        out
    }
}

/// Logical scrollable surface targeted by a [`ScrollIntent`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StreamScrollerKind {
    Primary,
    Board,
    Catalog,
    Thread,
    Container,
    Custom(String),
}

/// Intra-item sub-region targeted by [`ScrollOp::AlignItem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollSlot {
    Card,
    Body,
    Media,
    /// Specific attachment/tile (`1..N`) on a multi-attachment item; index `0` normalizes to
    /// [`Self::Media`] via [`Self::for_media_attachment`].
    MediaAttachment(usize),
}

impl ScrollSlot {
    /// Returns [`Self::Media`] for attachment `0` and [`Self::MediaAttachment`] for `attachment_idx >= 1`.
    pub const fn for_media_attachment(attachment_idx: usize) -> Self {
        if attachment_idx == 0 {
            Self::Media
        } else {
            Self::MediaAttachment(attachment_idx)
        }
    }

    /// Returns `true` when this slot targets inline media (`Media` or `MediaAttachment`).
    pub const fn is_media(self) -> bool {
        matches!(self, Self::Media | Self::MediaAttachment(_))
    }

    /// Returns the targeted 0-based media attachment/tile index (`0` for non-indexed slots).
    pub const fn media_attachment_index(self) -> usize {
        match self {
            Self::MediaAttachment(idx) => idx,
            Self::Card | Self::Body | Self::Media => 0,
        }
    }
}

/// Semantic viewport alignment rule for [`ScrollOp::AlignItem`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrollAlignMode {
    FocusStep { is_down: bool },
    AlignEdge { align_top: bool },
    ExpandedCard,
    CollapsedCard,
    ExpandedMedia { is_expanded: bool, is_selected: bool },
}

impl From<ScrollAlignMode> for scry_core::ScrollAlignmentMode {
    fn from(value: ScrollAlignMode) -> Self {
        match value {
            ScrollAlignMode::FocusStep { is_down } => Self::FocusStep { is_down },
            ScrollAlignMode::AlignEdge { align_top } => Self::AlignEdge { align_top },
            ScrollAlignMode::ExpandedCard => Self::ExpandedCard,
            ScrollAlignMode::CollapsedCard => Self::CollapsedCard,
            ScrollAlignMode::ExpandedMedia { .. } => Self::ExpandedMedia,
        }
    }
}

/// Semantic scroll operation emitted by [`PluginCore`] without widget-tree IDs.
#[derive(Debug, Clone, PartialEq)]
pub enum ScrollOp {
    SnapTop,
    SnapBottom,
    ScrollBy(f32),
    ScrollToY(f32),
    AlignItem {
        item_key: u64,
        sub_path: Option<Vec<u64>>,
        slot: ScrollSlot,
        mode: ScrollAlignMode,
    },
}

/// Toolkit-free scroll request emitted in [`PluginOutcome`].
#[derive(Debug, Clone, PartialEq)]
pub struct ScrollIntent {
    pub tab_id: TabId,
    pub scroller: StreamScrollerKind,
    pub op: ScrollOp,
}

/// Translates a [`scry_core::StreamScrollTarget`] into a toolkit-free [`ScrollIntent`] using
/// caller-provided `item_key_at` (`index -> Option<u64>`) and `sub_path_of`
/// (`SubKey -> Option<Vec<u64>>`) projections.
pub fn stream_scroll_target_to_intent<SubKey>(
    tab_id: TabId,
    scroller: StreamScrollerKind,
    target: scry_core::StreamScrollTarget<SubKey>,
    mut item_key_at: impl FnMut(usize) -> Option<u64>,
    mut sub_path_of: impl FnMut(SubKey) -> Option<Vec<u64>>,
) -> Option<ScrollIntent> {
    let op = match target {
        scry_core::StreamScrollTarget::SnapStart => ScrollOp::SnapTop,
        scry_core::StreamScrollTarget::SnapEnd => ScrollOp::SnapBottom,
        scry_core::StreamScrollTarget::FocusStep {
            index,
            sub_key,
            is_down,
        } => ScrollOp::AlignItem {
            item_key: item_key_at(index)?,
            sub_path: sub_key.and_then(&mut sub_path_of),
            slot: ScrollSlot::Card,
            mode: ScrollAlignMode::FocusStep { is_down },
        },
        scry_core::StreamScrollTarget::FocusBody {
            index,
            sub_key,
            is_down,
        } => ScrollOp::AlignItem {
            item_key: item_key_at(index)?,
            sub_path: sub_key.and_then(&mut sub_path_of),
            slot: ScrollSlot::Body,
            mode: ScrollAlignMode::FocusStep { is_down },
        },
        scry_core::StreamScrollTarget::AlignEdge {
            index,
            sub_key,
            align_top,
        } => ScrollOp::AlignItem {
            item_key: item_key_at(index)?,
            sub_path: sub_key.and_then(&mut sub_path_of),
            slot: ScrollSlot::Card,
            mode: ScrollAlignMode::AlignEdge { align_top },
        },
        scry_core::StreamScrollTarget::AlignBody {
            index,
            sub_key,
            align_top,
        } => ScrollOp::AlignItem {
            item_key: item_key_at(index)?,
            sub_path: sub_key.and_then(&mut sub_path_of),
            slot: ScrollSlot::Body,
            mode: ScrollAlignMode::AlignEdge { align_top },
        },
    };
    Some(ScrollIntent {
        tab_id,
        scroller,
        op,
    })
}

/// Translates a [`scry_core::NestedStreamOutcome`] (`scroll_to_y` / `scroll_delta` /
/// `scroll_target`) into a toolkit-free [`ScrollIntent`].
pub fn nested_stream_outcome_to_scroll_intent<SubKey: Clone>(
    tab_id: TabId,
    scroller: StreamScrollerKind,
    outcome: &scry_core::NestedStreamOutcome<SubKey>,
    item_key_at: impl FnMut(usize) -> Option<u64>,
    sub_path_of: impl FnMut(SubKey) -> Option<Vec<u64>>,
) -> Option<ScrollIntent> {
    if let Some(y) = outcome.scroll_to_y {
        return Some(ScrollIntent {
            tab_id,
            scroller,
            op: ScrollOp::ScrollToY(y),
        });
    }
    if let Some(delta) = outcome.scroll_delta {
        return Some(ScrollIntent {
            tab_id,
            scroller,
            op: ScrollOp::ScrollBy(delta),
        });
    }
    outcome.scroll_target.clone().and_then(|target| {
        stream_scroll_target_to_intent(tab_id, scroller, target, item_key_at, sub_path_of)
    })
}

/// Toolkit-free `Tab` / `Shift+Tab` focus traversal intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusCycleIntent {
    pub reverse: bool,
}

/// Semantic, toolkit-neutral input role within a plugin surface.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PluginInputRole {
    ComposerBody,
    CaptchaAnswer,
    CaptchaChallenge,
    ConfirmationSecret,
    Custom(&'static str),
}

/// Toolkit-free semantic input focus or unfocus intent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusTarget {
    FilterPostsInput(TabId),
    PluginInput {
        role: PluginInputRole,
        select_all: bool,
    },
    Unfocus,
}

/// Toolkit-free clipboard write payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardPayload {
    Text(String),
    RgbaImage {
        width: u32,
        height: u32,
        rgba: Arc<Vec<u8>>,
    },
    Files(Vec<PathBuf>),
}

/// Requested clipboard data type for [`ClipboardReadRequest`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardReadKind {
    Text,
    Image,
    TextOrImage,
    Files,
}

/// Toolkit-free clipboard read result delivered to [`ClipboardReadRequest::on_read`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardReadData {
    pub text: Option<String>,
    pub image_png: Option<Vec<u8>>,
    pub files: Vec<PathBuf>,
}

/// Normalizes a local file path that may be formatted as a `file://` URI (e.g. from pasting
/// a Dolphin file URI into a path input or OS clipboard `file_list()`) or wrapped in matching
/// shell quotes (`'...'` / `"..."`), stripping `file://` / `file://localhost/` and
/// percent-decoding `%XX` escapes.
pub fn normalize_local_file_path(path: PathBuf) -> PathBuf {
    let raw = path.to_string_lossy();
    let trimmed = unwrap_matching_quotes(raw.trim());
    if let Some(decoded) = normalize_file_uri_str(trimmed) {
        return decoded;
    }
    if trimmed.len() != raw.len() {
        PathBuf::from(trimmed)
    } else {
        path
    }
}

/// Parses a clipboard text payload consisting solely of `file://` URIs (e.g. `text/uri-list`
/// copied from Dolphin, Nautilus, or Finder) into existing local file paths.
///
/// Returns an empty `Vec` if any non-comment line is not a `file://` URI so normal prose or
/// web URLs are never misclassified as file attachments.
pub fn parse_clipboard_file_uris(raw: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut saw_uri_line = false;
    for line in raw.lines() {
        let trimmed = unwrap_matching_quotes(line.trim());
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some(path) = normalize_file_uri_str(trimmed) else {
            return Vec::new();
        };
        saw_uri_line = true;
        if path.is_file() {
            paths.push(path);
        }
    }
    if saw_uri_line { paths } else { Vec::new() }
}

fn unwrap_matching_quotes(s: &str) -> &str {
    if s.len() >= 2
        && ((s.starts_with('\'') && s.ends_with('\''))
            || (s.starts_with('"') && s.ends_with('"')))
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

fn normalize_file_uri_str(trimmed: &str) -> Option<PathBuf> {
    let scheme = trimmed.get(..7)?;
    if !scheme.eq_ignore_ascii_case("file://") {
        return None;
    }
    let after_scheme = trimmed.get(7..)?;
    // Strip optional `localhost` authority only when followed by `/` (never `localhostname/...`).
    let path_and_more = if after_scheme
        .get(..10)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("localhost/"))
    {
        after_scheme.get(9..)?
    } else {
        after_scheme
    };
    // Strip URI query (`?`) and fragment (`#`) before percent-decoding so `%3F`/`%23` remain literal.
    let raw_path = path_and_more.split(['?', '#']).next().unwrap_or("");
    if raw_path.is_empty() {
        return None;
    }
    let decoded_bytes = percent_decode_uri_bytes(raw_path);
    if decoded_bytes.is_empty() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        Some(PathBuf::from(OsString::from_vec(decoded_bytes)))
    }
    #[cfg(not(unix))]
    {
        let decoded = String::from_utf8_lossy(&decoded_bytes);
        #[cfg(windows)]
        let normalized = decoded
            .strip_prefix('/')
            .filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
            .unwrap_or(&decoded);
        #[cfg(not(windows))]
        let normalized = decoded.as_ref();
        Some(PathBuf::from(normalized))
    }
}

fn percent_decode_uri_bytes(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let (Some(&h1), Some(&h2)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(n1), Some(n2)) = (hex_nibble(h1), hex_nibble(h2))
        {
            out.push((n1 << 4) | n2);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Toolkit-free clipboard read request emitted in [`PluginOutcome`].
pub struct ClipboardReadRequest<M> {
    pub kind: ClipboardReadKind,
    pub on_read: Arc<dyn Fn(ClipboardReadData) -> M + Send + Sync>,
}

impl<M> Clone for ClipboardReadRequest<M> {
    fn clone(&self) -> Self {
        Self {
            kind: self.kind,
            on_read: Arc::clone(&self.on_read),
        }
    }
}

impl<M> std::fmt::Debug for ClipboardReadRequest<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipboardReadRequest")
            .field("kind", &self.kind)
            .finish()
    }
}

impl<M: 'static> ClipboardReadRequest<M> {
    pub fn new(
        kind: ClipboardReadKind,
        on_read: impl Fn(ClipboardReadData) -> M + Send + Sync + 'static,
    ) -> Self {
        Self {
            kind,
            on_read: Arc::new(on_read),
        }
    }

    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> ClipboardReadRequest<N> {
        let cb = self.on_read;
        ClipboardReadRequest {
            kind: self.kind,
            on_read: Arc::new(move |data| f(cb(data))),
        }
    }
}

/// Offscreen PNG/RGBA screenshot buffer returned by a frontend `PluginView` rasterizer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedScreenshot {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    pub png_bytes: Vec<u8>,
}

/// Auto-sized worker count (`2..=4` threads) for background media, async runtime, and HTTP tasks.
pub fn default_io_worker_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 4))
        .unwrap_or(2)
}

/// Auto-sized process-wide concurrency bound (`1..=2` jobs) for offscreen screenshot rasterization
/// and PNG encoding so rapid `PostScreenshot` triggers cannot exhaust RAM or VRAM.
pub fn screenshot_worker_concurrency() -> usize {
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(1, 2))
        .unwrap_or(1)
}

type ScreenshotJobFn = Box<dyn FnOnce() + Send + 'static>;

/// Thread-safe in-flight counter with `Condvar` idle waiting for background host tasks.
#[derive(Default, Clone)]
pub struct InFlightTracker {
    inner: Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>,
}

/// RAII guard decrementing an [`InFlightTracker`] and waking idle waiters on drop.
pub struct InFlightTaskGuard {
    inner: Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>,
}

impl InFlightTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn acquire(&self) -> InFlightTaskGuard {
        let mut guard = self.inner.0.lock().unwrap_or_else(|e| e.into_inner());
        *guard = guard.saturating_add(1);
        drop(guard);
        InFlightTaskGuard {
            inner: Arc::clone(&self.inner),
        }
    }

    pub fn in_flight(&self) -> usize {
        *self.inner.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        let (lock, cvar) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        while *guard > 0 {
            let now = std::time::Instant::now();
            if now >= deadline {
                return false;
            }
            let (next_guard, res) = cvar
                .wait_timeout(guard, deadline.saturating_duration_since(now))
                .unwrap_or_else(|e| e.into_inner());
            guard = next_guard;
            if res.timed_out() && *guard > 0 {
                return false;
            }
        }
        true
    }
}

impl Drop for InFlightTaskGuard {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        *guard = guard.saturating_sub(1);
        let now_zero = *guard == 0;
        drop(guard);
        if now_zero {
            cvar.notify_all();
        }
    }
}

struct ScreenshotPoolState {
    jobs: std::collections::VecDeque<ScreenshotJobFn>,
    next_seq: u64,
    next_drain_seq: u64,
    in_flight_seqs: std::collections::BTreeSet<u64>,
    ready_by_seq: std::collections::BTreeMap<u64, Option<Box<dyn Any + Send>>>,
    aborted: bool,
    shutdown: bool,
    active_wakers: usize,
}

struct ScreenshotPoolShared {
    state: std::sync::Mutex<ScreenshotPoolState>,
    cvar: std::sync::Condvar,
    async_notify: tokio::sync::Notify,
}

impl ScreenshotPoolShared {
    fn is_seq_drainable(&self, seq: u64) -> bool {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.aborted || guard.next_drain_seq > seq {
            return true;
        }
        guard
            .in_flight_seqs
            .first()
            .is_none_or(|&oldest| oldest > seq)
    }
}

/// Cancellation handle passed to offscreen screenshot worker closures.
#[derive(Clone)]
pub struct ScreenshotCancelToken {
    shared: Arc<ScreenshotPoolShared>,
}

impl ScreenshotCancelToken {
    pub fn is_aborted(&self) -> bool {
        let guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.aborted
    }
}

/// Sequence-stamped async completion ticket returned by [`ScreenshotWorkerPool::submit`].
#[derive(Clone)]
pub struct ScreenshotJobTicket {
    seq: u64,
    shared: Arc<ScreenshotPoolShared>,
}

impl ScreenshotJobTicket {
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// Waits asynchronously until this job (and any earlier in-flight jobs) can be drained in
    /// monotonic sequence order, then drains all ready completions of type `M`.
    pub async fn wait_ready_batch<M: Send + 'static>(self) -> Vec<M> {
        loop {
            let notified = self.shared.async_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.shared.is_seq_drainable(self.seq) {
                return ScreenshotWorkerPool::drain_ready_from_shared(&self.shared);
            }
            notified.await;
        }
    }
}

struct ScreenshotSlotFinishGuard {
    seq: u64,
    shared: Arc<ScreenshotPoolShared>,
    finished: bool,
}

impl ScreenshotSlotFinishGuard {
    fn finish(mut self, payload: Option<Box<dyn Any + Send>>) {
        self.finished = true;
        self.commit_finish(payload);
    }

    fn finish_and_wake(mut self, payload: Box<dyn Any + Send>, on_wake: impl FnOnce()) {
        self.finished = true;
        {
            let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.in_flight_seqs.remove(&self.seq);
            if !guard.aborted {
                guard.ready_by_seq.insert(self.seq, Some(payload));
            }
            guard.active_wakers = guard.active_wakers.saturating_add(1);
        }
        struct WakerGuard<'a>(&'a ScreenshotPoolShared);
        impl Drop for WakerGuard<'_> {
            fn drop(&mut self) {
                let mut guard = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.active_wakers = guard.active_wakers.saturating_sub(1);
                drop(guard);
                self.0.cvar.notify_all();
                self.0.async_notify.notify_waiters();
            }
        }
        let _waker_guard = WakerGuard(&self.shared);
        on_wake();
    }

    fn commit_finish(&self, payload: Option<Box<dyn Any + Send>>) {
        let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.in_flight_seqs.remove(&self.seq);
        if !guard.aborted {
            guard.ready_by_seq.insert(self.seq, payload);
        }
        drop(guard);
        self.shared.cvar.notify_all();
        self.shared.async_notify.notify_waiters();
    }
}

impl Drop for ScreenshotSlotFinishGuard {
    fn drop(&mut self) {
        if !self.finished {
            self.commit_finish(None);
        }
    }
}

/// Persistent bounded (`1..=2` threads) worker pool (`scry-screenshot-worker-0..N`) executing both
/// offscreen screenshot rasterization and `on_complete` persistence inside each worker slot while
/// owning in-flight tracking, monotonic sequence-ordered completion draining, `wait_idle`, and
/// shutdown `abort_and_wait`.
pub struct ScreenshotWorkerPool {
    shared: Arc<ScreenshotPoolShared>,
    worker_count: usize,
    workers: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl ScreenshotWorkerPool {
    pub fn new(worker_count: usize) -> Self {
        let pool = Self::new_lazy(worker_count);
        pool.ensure_workers_spawned();
        pool
    }

    pub fn new_lazy(worker_count: usize) -> Self {
        let limit = worker_count.clamp(1, 2);
        let shared = Arc::new(ScreenshotPoolShared {
            state: std::sync::Mutex::new(ScreenshotPoolState {
                jobs: std::collections::VecDeque::new(),
                next_seq: 1,
                next_drain_seq: 1,
                in_flight_seqs: std::collections::BTreeSet::new(),
                ready_by_seq: std::collections::BTreeMap::new(),
                aborted: false,
                shutdown: false,
                active_wakers: 0,
            }),
            cvar: std::sync::Condvar::new(),
            async_notify: tokio::sync::Notify::new(),
        });
        Self {
            shared,
            worker_count: limit,
            workers: std::sync::Mutex::new(Vec::with_capacity(limit)),
        }
    }

    fn ensure_workers_spawned(&self) -> usize {
        let mut workers = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        if !workers.is_empty() {
            return workers.len();
        }
        for idx in 0..self.worker_count {
            let shared = Arc::clone(&self.shared);
            if let Ok(handle) = std::thread::Builder::new()
                .name(format!("scry-screenshot-worker-{idx}"))
                .spawn(move || Self::worker_loop(shared))
            {
                workers.push(handle);
            }
        }
        let spawned = workers.len();
        if spawned == 0 {
            let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.shutdown = true;
        }
        spawned
    }

    fn is_current_thread_worker(&self) -> bool {
        let current_id = std::thread::current().id();
        let guard = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        guard.iter().any(|jh| jh.thread().id() == current_id)
    }

    pub fn worker_count(&self) -> usize {
        self.worker_count
    }

    pub fn in_flight_count(&self) -> usize {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_flight_seqs
            .len()
    }

    pub fn pending_count(&self) -> usize {
        let guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        let unconsumed = guard.ready_by_seq.values().filter(|v| v.is_some()).count();
        guard.in_flight_seqs.len().saturating_add(unconsumed)
    }

    pub fn is_aborted(&self) -> bool {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .aborted
    }

    pub fn worker_thread_names(&self) -> Vec<String> {
        let guard = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .iter()
            .map(|jh| jh.thread().name().unwrap_or_default().to_string())
            .collect()
    }

    pub fn shutdown(&self) {
        let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.shutdown = true;
        drop(guard);
        self.shared.cvar.notify_all();
        self.shared.async_notify.notify_waiters();
    }

    pub fn is_shutdown(&self) -> bool {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .shutdown
    }

    /// Cancels queued and in-flight screenshot jobs, clears unconsumed completions, wakes any
    /// waiting tickets, and blocks until active worker slots exit their current job.
    pub fn abort_and_wait(&self) {
        let dropped_jobs: Vec<ScreenshotJobFn> = {
            let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.aborted = true;
            guard.shutdown = true;
            guard.ready_by_seq.clear();
            guard.next_drain_seq = guard.next_seq;
            guard.jobs.drain(..).collect()
        };
        drop(dropped_jobs);
        self.shared.cvar.notify_all();
        self.shared.async_notify.notify_waiters();

        if self.is_current_thread_worker() {
            return;
        }
        let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        while !guard.in_flight_seqs.is_empty() || guard.active_wakers > 0 {
            guard = self.shared.cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Waits up to `timeout` for all queued and running screenshot worker slots to finish.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        while !guard.in_flight_seqs.is_empty() || guard.active_wakers > 0 {
            let now = std::time::Instant::now();
            if now >= deadline {
                return false;
            }
            let (next_guard, res) = self
                .shared
                .cvar
                .wait_timeout(guard, deadline.saturating_duration_since(now))
                .unwrap_or_else(|e| e.into_inner());
            guard = next_guard;
            if res.timed_out() && (!guard.in_flight_seqs.is_empty() || guard.active_wakers > 0) {
                return false;
            }
        }
        true
    }

    fn drain_ready_from_shared<M: Send + 'static>(shared: &ScreenshotPoolShared) -> Vec<M> {
        let mut boxed_items: Vec<Box<dyn Any + Send>> = Vec::new();
        let mut advanced = false;
        {
            let mut guard = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            if guard.aborted {
                guard.ready_by_seq.clear();
                guard.next_drain_seq = guard.next_seq;
                return Vec::new();
            }
            while guard.next_drain_seq < guard.next_seq {
                let seq = guard.next_drain_seq;
                if guard.in_flight_seqs.contains(&seq) {
                    break;
                }
                guard.next_drain_seq = seq.saturating_add(1);
                advanced = true;
                if let Some(Some(payload)) = guard.ready_by_seq.remove(&seq) {
                    boxed_items.push(payload);
                }
            }
        }
        if advanced {
            shared.async_notify.notify_waiters();
        }
        let mut out = Vec::with_capacity(boxed_items.len());
        for any_box in boxed_items {
            if let Ok(typed) = any_box.downcast::<M>() {
                out.push(*typed);
            }
        }
        out
    }

    /// Drains completed screenshot replies of type `M` in strict monotonic dispatch sequence order,
    /// holding newer completions behind any still-in-flight older sequence number.
    pub fn drain_ready<M: Send + 'static>(&self) -> Vec<M> {
        Self::drain_ready_from_shared(&self.shared)
    }

    /// Enqueues a sequence-ordered screenshot job onto the bounded worker pool.
    ///
    /// Inside the worker slot, runs `render_fn(&cancel)` and `on_complete(res)` (including disk or
    /// clipboard buffer persistence) before releasing the in-flight slot and invoking `on_wake()`.
    /// If the pool is aborted, shut down, or unavailable, synchronously invokes `on_complete(Err(...))`
    /// and returns `Err(fallback_reply)` so callers never strand a pending capture status.
    pub fn submit<M, RenderFn, WakeFn>(
        &self,
        on_complete: Box<dyn FnOnce(Result<RenderedScreenshot, String>) -> M + Send>,
        render_fn: RenderFn,
        on_wake: WakeFn,
    ) -> Result<ScreenshotJobTicket, M>
    where
        M: Send + 'static,
        RenderFn: FnOnce(&ScreenshotCancelToken) -> Option<Result<RenderedScreenshot, String>>
            + Send
            + 'static,
        WakeFn: FnOnce() + Send + 'static,
    {
        {
            let guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            if guard.shutdown || guard.aborted {
                drop(guard);
                drop(render_fn);
                drop(on_wake);
                return Err(on_complete(Err(
                    "Screenshot worker pool unavailable".to_string(),
                )));
            }
        }
        if self.ensure_workers_spawned() == 0 {
            drop(render_fn);
            drop(on_wake);
            return Err(on_complete(Err(
                "Screenshot worker pool unavailable".to_string(),
            )));
        }

        let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.shutdown || guard.aborted {
            drop(guard);
            drop(render_fn);
            drop(on_wake);
            return Err(on_complete(Err(
                "Screenshot worker pool unavailable".to_string(),
            )));
        }

        let seq = guard.next_seq;
        guard.next_seq = guard.next_seq.saturating_add(1);
        guard.in_flight_seqs.insert(seq);

        let finish_guard = ScreenshotSlotFinishGuard {
            seq,
            shared: Arc::clone(&self.shared),
            finished: false,
        };
        let cancel = ScreenshotCancelToken {
            shared: Arc::clone(&self.shared),
        };
        guard.jobs.push_back(Box::new(move || {
            if cancel.is_aborted() {
                drop(on_complete);
                finish_guard.finish(None);
                return;
            }
            match render_fn(&cancel) {
                Some(res) if !cancel.is_aborted() => {
                    let reply = on_complete(res);
                    finish_guard.finish_and_wake(Box::new(reply), on_wake);
                }
                _ => {
                    drop(on_complete);
                    finish_guard.finish(None);
                }
            }
        }));
        drop(guard);
        self.shared.cvar.notify_one();

        Ok(ScreenshotJobTicket {
            seq,
            shared: Arc::clone(&self.shared),
        })
    }

    fn worker_loop(shared: Arc<ScreenshotPoolShared>) {
        loop {
            let job = {
                let mut guard = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if guard.aborted {
                        return;
                    }
                    if let Some(next_job) = guard.jobs.pop_front() {
                        break next_job;
                    }
                    if guard.shutdown {
                        return;
                    }
                    guard = shared.cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
                }
            };
            job();
        }
    }
}

impl Drop for ScreenshotWorkerPool {
    fn drop(&mut self) {
        self.abort_and_wait();
        let mut guard = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        let current_id = std::thread::current().id();
        for jh in guard.drain(..) {
            if jh.thread().id() != current_id {
                let _ = jh.join();
            }
        }
    }
}

/// Synthetic renderer identifier targeting built-in `UnifiedFeed` offscreen screenshot capture.
pub const UNIFIED_FEED_SCREENSHOT_PLUGIN_ID: &str = "__unified_feed__";

/// Toolkit-free snapshot of a `Container`'s `UnifiedFeed` cards and stream state prepared by
/// `ShellCore` for offscreen `StreamScreenshot` rasterization.
#[derive(Debug, Clone)]
pub struct UnifiedFeedScreenshotJob {
    pub container_id: TabId,
    pub items: Vec<FeedItem>,
    pub collapsed_stub_reasons: std::collections::HashMap<u64, String>,
    pub stream: scry_core::VirtualStream<u8>,
    pub render_width: f32,
    pub render_height: f32,
    pub font_scale: f32,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub card_width_mode: scry_core::CardWidthMode,
    pub max_card_width: f32,
    pub crop_to_content_width: bool,
    pub effective_theme: scry_core::CustomColors,
    pub is_private: bool,
}

/// Self-contained offscreen capture snapshot prepared by [`PluginCore::prepare_screenshot`] (or
/// `ShellCore` for `UnifiedFeed`) and orchestrated by `ShellCore` onto [`ScreenshotWorkerPool`].
pub struct PreparedStreamScreenshot {
    pub plugin_id: String,
    pub tab_id: TabId,
    pub is_private: bool,
    pub metadata: scry_core::ScreenshotFilenameContext,
    pub preformatted_filename: Option<String>,
    pub archive_screenshots_dir: Option<PathBuf>,
    pub payload: Box<dyn Any + Send + Sync>,
}

impl std::fmt::Debug for PreparedStreamScreenshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedStreamScreenshot")
            .field("plugin_id", &self.plugin_id)
            .field("tab_id", &self.tab_id)
            .field("is_private", &self.is_private)
            .field("metadata", &self.metadata)
            .field("archive_screenshots_dir", &self.archive_screenshots_dir)
            .finish()
    }
}

/// Declarative intent requesting `ShellCore` to capture or prompt `Save Screenshot As…` for a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamScreenshotIntent {
    Capture {
        tab_id: TabId,
        scope: scry_core::ScreenshotCaptureScope,
    },
    SaveAs {
        tab_id: TabId,
    },
}

/// Toolkit-free offscreen screenshot rasterization request emitted by [`PluginCore`].
pub struct PluginScreenshotRequest<M> {
    pub tab_id: Option<TabId>,
    pub payload: Box<dyn Any + Send + Sync>,
    pub on_complete: Box<dyn FnOnce(Result<RenderedScreenshot, String>) -> M + Send>,
}

impl<M> std::fmt::Debug for PluginScreenshotRequest<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginScreenshotRequest")
            .field("tab_id", &self.tab_id)
            .finish()
    }
}

impl<M: 'static> PluginScreenshotRequest<M> {
    pub fn new<P: Any + Send + Sync + 'static>(
        tab_id: Option<TabId>,
        payload: P,
        on_complete: impl FnOnce(Result<RenderedScreenshot, String>) -> M + Send + 'static,
    ) -> Self {
        Self {
            tab_id,
            payload: Box::new(payload),
            on_complete: Box::new(on_complete),
        }
    }

    pub fn map<N: 'static>(
        self,
        f: impl FnOnce(M) -> N + Send + 'static,
    ) -> PluginScreenshotRequest<N> {
        let cb = self.on_complete;
        PluginScreenshotRequest {
            tab_id: self.tab_id,
            payload: self.payload,
            on_complete: Box::new(move |res| f(cb(res))),
        }
    }
}

/// Periodic timer subscription spec declared by [`PluginCore::subscriptions`].
pub struct PluginTimerSpec<M> {
    pub id: &'static str,
    pub every: Duration,
    pub on_tick: Arc<dyn Fn() -> M + Send + Sync>,
}

impl<M> Clone for PluginTimerSpec<M> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            every: self.every,
            on_tick: Arc::clone(&self.on_tick),
        }
    }
}

impl<M> std::fmt::Debug for PluginTimerSpec<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginTimerSpec")
            .field("id", &self.id)
            .field("every", &self.every)
            .finish()
    }
}

impl<M: 'static> PluginTimerSpec<M> {
    pub fn new(
        id: &'static str,
        every: Duration,
        on_tick: impl Fn() -> M + Send + Sync + 'static,
    ) -> Self {
        Self {
            id,
            every,
            on_tick: Arc::new(on_tick),
        }
    }

    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> PluginTimerSpec<N> {
        let cb = self.on_tick;
        PluginTimerSpec {
            id: self.id,
            every: self.every,
            on_tick: Arc::new(move || f(cb())),
        }
    }
}

/// Event-driven `tokio::sync::Notify` wakeup spec declared by [`PluginCore::subscriptions`].
pub struct PluginWakeupSpec<M> {
    pub id: &'static str,
    pub notify: Arc<tokio::sync::Notify>,
    pub on_wake: Arc<dyn Fn() -> M + Send + Sync>,
}

impl<M> Clone for PluginWakeupSpec<M> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            notify: Arc::clone(&self.notify),
            on_wake: Arc::clone(&self.on_wake),
        }
    }
}

impl<M> std::fmt::Debug for PluginWakeupSpec<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginWakeupSpec")
            .field("id", &self.id)
            .finish()
    }
}

impl<M: 'static> PluginWakeupSpec<M> {
    pub fn new(
        id: &'static str,
        notify: Arc<tokio::sync::Notify>,
        on_wake: impl Fn() -> M + Send + Sync + 'static,
    ) -> Self {
        Self {
            id,
            notify,
            on_wake: Arc::new(on_wake),
        }
    }

    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> PluginWakeupSpec<N> {
        let cb = self.on_wake;
        PluginWakeupSpec {
            id: self.id,
            notify: self.notify,
            on_wake: Arc::new(move || f(cb())),
        }
    }
}

/// Declarative non-visual background timers and `Notify` wakeups for a [`PluginCore`].
#[derive(Debug)]
pub struct PluginSubscriptions<M> {
    pub timers: Vec<PluginTimerSpec<M>>,
    pub wakeups: Vec<PluginWakeupSpec<M>>,
}

impl<M> Default for PluginSubscriptions<M> {
    fn default() -> Self {
        Self::none()
    }
}

impl<M> Clone for PluginSubscriptions<M> {
    fn clone(&self) -> Self {
        Self {
            timers: self.timers.clone(),
            wakeups: self.wakeups.clone(),
        }
    }
}

impl<M> PluginSubscriptions<M> {
    pub fn none() -> Self {
        Self {
            timers: Vec::new(),
            wakeups: Vec::new(),
        }
    }

    pub fn new() -> Self {
        Self::none()
    }

    pub fn is_empty(&self) -> bool {
        self.timers.is_empty() && self.wakeups.is_empty()
    }

    pub fn with_timer(mut self, spec: PluginTimerSpec<M>) -> Self {
        self.timers.push(spec);
        self
    }

    pub fn with_wakeup(mut self, spec: PluginWakeupSpec<M>) -> Self {
        self.wakeups.push(spec);
        self
    }

    pub fn extend(&mut self, other: Self) {
        self.timers.extend(other.timers);
        self.wakeups.extend(other.wakeups);
    }
}

impl<M: 'static> PluginSubscriptions<M> {
    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> PluginSubscriptions<N> {
        PluginSubscriptions {
            timers: self
                .timers
                .into_iter()
                .map(|t| t.map(f.clone()))
                .collect(),
            wakeups: self
                .wakeups
                .into_iter()
                .map(|w| w.map(f.clone()))
                .collect(),
        }
    }
}

/// Toolkit-free declarative side-effect bundle returned by [`PluginCore`] update and lifecycle methods.
/// Typed per-tab transient notification emitted by a [`PluginCore`] for `ShellCore`'s floating
/// [`scry_core::TabToast`] overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabToastIntent {
    pub tab_id: TabId,
    pub toast: scry_core::TabToast,
    pub ttl: Option<Duration>,
}

impl TabToastIntent {
    pub fn new(tab_id: TabId, toast: scry_core::TabToast, ttl: Option<Duration>) -> Self {
        Self { tab_id, toast, ttl }
    }
}

#[derive(Debug)]
pub struct PluginOutcome<R, M> {
    pub tasks: PluginTask<M>,
    pub scroll_intents: Vec<ScrollIntent>,
    pub focus_cycle: Option<FocusCycleIntent>,
    pub focus_target: Option<FocusTarget>,
    pub clipboard_write: Option<ClipboardPayload>,
    pub clipboard_reads: Vec<ClipboardReadRequest<M>>,
    pub file_dialogs: Vec<FileDialogRequest<M>>,
    pub screenshot_requests: Vec<PluginScreenshotRequest<M>>,
    pub stream_screenshot_intents: Vec<StreamScreenshotIntent>,
    pub auth_recovery_requests: Vec<AuthRecoveryRequest>,
    pub tab_toasts: Vec<TabToastIntent>,
    pub nav_actions: Vec<(Option<TabId>, NavAction<R>)>,
    pub private_nav_actions: Vec<(Option<TabId>, NavAction<R>)>,
    pub cross_url_actions: Vec<CrossUrlRequest>,
    pub badge_updates: Vec<(TabId, TabBadge)>,
    pub notification_icon_updates: Vec<(TabId, std::path::PathBuf)>,
    pub title_updates: Vec<(TabId, String)>,
    pub route_updates: Vec<RouteInPlaceUpdate<R>>,
    pub shell_commands: Vec<ShellCommand>,
    pub open_settings_section: Option<String>,
    pub open_lightbox: Option<crate::media_requests::MediaLightboxRequest>,
    pub saved_media_exports: Vec<crate::media_requests::SavedMediaExportRequest>,
    pub settings_status: Option<SettingsStatus>,
    pub shell_settings_messages: Vec<crate::shell_settings_msg::ShellSettingsMessage>,
    pub panel_actions: Vec<PluginPanelAction>,
    pub save_settings: bool,
}

impl<R, M> Default for PluginOutcome<R, M> {
    fn default() -> Self {
        Self::none()
    }
}

impl<R, M> PluginOutcome<R, M> {
    pub fn none() -> Self {
        Self {
            tasks: PluginTask::none(),
            scroll_intents: Vec::new(),
            focus_cycle: None,
            focus_target: None,
            clipboard_write: None,
            clipboard_reads: Vec::new(),
            file_dialogs: Vec::new(),
            screenshot_requests: Vec::new(),
            stream_screenshot_intents: Vec::new(),
            auth_recovery_requests: Vec::new(),
            tab_toasts: Vec::new(),
            nav_actions: Vec::new(),
            private_nav_actions: Vec::new(),
            cross_url_actions: Vec::new(),
            badge_updates: Vec::new(),
            notification_icon_updates: Vec::new(),
            title_updates: Vec::new(),
            route_updates: Vec::new(),
            shell_commands: Vec::new(),
            open_settings_section: None,
            open_lightbox: None,
            saved_media_exports: Vec::new(),
            settings_status: None,
            shell_settings_messages: Vec::new(),
            panel_actions: Vec::new(),
            save_settings: false,
        }
    }

    pub fn from_task(tasks: PluginTask<M>) -> Self {
        Self {
            tasks,
            ..Self::none()
        }
    }

    pub fn with_task(mut self, task: PluginTask<M>) -> Self {
        self.tasks.extend(task);
        self
    }

    pub fn push_task(&mut self, task: PluginTask<M>) {
        self.tasks.extend(task);
    }

    pub fn merge(&mut self, other: Self) {
        self.tasks.extend(other.tasks);
        self.scroll_intents.extend(other.scroll_intents);
        if other.focus_cycle.is_some() {
            self.focus_cycle = other.focus_cycle;
        }
        if other.focus_target.is_some() {
            self.focus_target = other.focus_target;
        }
        if other.clipboard_write.is_some() {
            self.clipboard_write = other.clipboard_write;
        }
        self.clipboard_reads.extend(other.clipboard_reads);
        self.file_dialogs.extend(other.file_dialogs);
        self.screenshot_requests.extend(other.screenshot_requests);
        self.stream_screenshot_intents
            .extend(other.stream_screenshot_intents);
        self.auth_recovery_requests
            .extend(other.auth_recovery_requests);
        self.tab_toasts.extend(other.tab_toasts);
        self.nav_actions.extend(other.nav_actions);
        self.private_nav_actions.extend(other.private_nav_actions);
        self.cross_url_actions.extend(other.cross_url_actions);
        self.badge_updates.extend(other.badge_updates);
        self.notification_icon_updates
            .extend(other.notification_icon_updates);
        self.title_updates.extend(other.title_updates);
        self.route_updates.extend(other.route_updates);
        self.shell_commands.extend(other.shell_commands);
        if other.open_settings_section.is_some() {
            self.open_settings_section = other.open_settings_section;
        }
        if other.open_lightbox.is_some() {
            self.open_lightbox = other.open_lightbox;
        }
        self.saved_media_exports.extend(other.saved_media_exports);
        if other.settings_status.is_some() {
            self.settings_status = other.settings_status;
        }
        self.shell_settings_messages
            .extend(other.shell_settings_messages);
        self.panel_actions.extend(other.panel_actions);
        self.save_settings |= other.save_settings;
    }

    pub fn with_scroll_intent(mut self, intent: ScrollIntent) -> Self {
        self.scroll_intents.push(intent);
        self
    }

    pub fn with_focus_cycle(mut self, cycle: FocusCycleIntent) -> Self {
        self.focus_cycle = Some(cycle);
        self
    }

    pub fn with_focus_target(mut self, target: FocusTarget) -> Self {
        self.focus_target = Some(target);
        self
    }

    pub fn with_clipboard(mut self, payload: ClipboardPayload) -> Self {
        self.clipboard_write = Some(payload);
        self
    }

    pub fn with_clipboard_read(mut self, req: ClipboardReadRequest<M>) -> Self {
        self.clipboard_reads.push(req);
        self
    }

    pub fn with_file_dialog(mut self, req: FileDialogRequest<M>) -> Self {
        self.file_dialogs.push(req);
        self
    }

    pub fn with_screenshot_request(mut self, req: PluginScreenshotRequest<M>) -> Self {
        self.screenshot_requests.push(req);
        self
    }

    pub fn with_stream_screenshot(mut self, intent: StreamScreenshotIntent) -> Self {
        self.stream_screenshot_intents.push(intent);
        self
    }

    pub fn with_auth_recovery(mut self, req: AuthRecoveryRequest) -> Self {
        self.auth_recovery_requests.push(req);
        self
    }

    pub fn with_tab_toast(
        mut self,
        tab_id: TabId,
        toast: scry_core::TabToast,
        ttl: Option<Duration>,
    ) -> Self {
        self.tab_toasts.push(TabToastIntent::new(tab_id, toast, ttl));
        self
    }

    pub fn push_tab_toast(
        &mut self,
        tab_id: TabId,
        toast: scry_core::TabToast,
        ttl: Option<Duration>,
    ) {
        self.tab_toasts.push(TabToastIntent::new(tab_id, toast, ttl));
    }

    pub fn with_nav(mut self, source_tab: Option<TabId>, action: NavAction<R>) -> Self {
        self.nav_actions.push((source_tab, action));
        self
    }

    pub fn with_private_nav(mut self, source_tab: Option<TabId>, action: NavAction<R>) -> Self {
        self.private_nav_actions.push((source_tab, action));
        self
    }

    pub fn with_cross_url(
        mut self,
        source_tab: Option<TabId>,
        url: impl Into<String>,
        mode: CrossUrlMode,
    ) -> Self {
        self.cross_url_actions.push(CrossUrlRequest {
            source_tab,
            url: url.into(),
            mode,
        });
        self
    }

    pub fn with_badge(mut self, tab_id: TabId, badge: TabBadge) -> Self {
        self.badge_updates.push((tab_id, badge));
        self
    }

    pub fn with_notification_icon(mut self, tab_id: TabId, path: std::path::PathBuf) -> Self {
        self.notification_icon_updates.push((tab_id, path));
        self
    }

    pub fn with_title(mut self, tab_id: TabId, title: impl Into<String>) -> Self {
        self.title_updates.push((tab_id, title.into()));
        self
    }

    pub fn with_route_update(
        mut self,
        tab_id: TabId,
        route: R,
        new_title: Option<String>,
        record_history: bool,
    ) -> Self {
        self.route_updates.push(RouteInPlaceUpdate {
            tab_id,
            route,
            new_title,
            record_history,
        });
        self
    }

    pub fn with_shell_cmd(mut self, cmd: ShellCommand) -> Self {
        self.shell_commands.push(cmd);
        self
    }

    pub fn with_open_settings(mut self, section: impl Into<String>) -> Self {
        self.open_settings_section = Some(section.into());
        self
    }

    pub fn with_open_lightbox(mut self, req: crate::media_requests::MediaLightboxRequest) -> Self {
        self.open_lightbox = Some(req);
        self
    }

    pub fn with_saved_media_export(mut self, req: crate::media_requests::SavedMediaExportRequest) -> Self {
        self.saved_media_exports.push(req);
        self
    }

    pub fn with_settings_status(mut self, status: SettingsStatus) -> Self {
        self.settings_status = Some(status);
        self
    }

    pub fn with_panel_action(mut self, action: PluginPanelAction) -> Self {
        self.panel_actions.push(action);
        self
    }

    pub fn with_save_settings(mut self) -> Self {
        self.save_settings = true;
        self
    }
}

/// Toolkit-independent core plugin contract owning routes, pure `TabState`, settings, declarative
/// `SettingsSectionSpec`s, scoped keybinds, background tasks, `FeedItem`s, and headless CLI subcommands.
pub trait PluginCore: Any + Send + 'static {
    type Route: Serialize
        + DeserializeOwned
        + Clone
        + PartialEq
        + std::fmt::Debug
        + Send
        + Sync
        + 'static;
    type Settings: Serialize
        + DeserializeOwned
        + Default
        + Clone
        + PartialEq
        + std::fmt::Debug
        + Send
        + Sync
        + 'static;
    type Message: Clone + std::fmt::Debug + Send + 'static;
    type TabState: Default + Send + 'static;

    fn id(&self) -> &'static str;

    fn name(&self) -> &'static str;

    fn display_name(&self) -> &'static str {
        self.name()
    }

    fn short_display_name(&self) -> &str {
        self.display_name()
    }

    fn description(&self) -> &'static str {
        ""
    }

    fn init(
        &mut self,
        _ctx: &PluginContext,
        _settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        PluginTask::none()
    }

    fn settings(&self) -> Self::Settings {
        Self::Settings::default()
    }

    fn export_settings(&self) -> Self::Settings {
        self.settings()
    }

    fn apply_settings(
        &mut self,
        _settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) {
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta;

    #[allow(clippy::type_complexity)]
    fn parse_url(
        &mut self,
        input: &str,
        active_route: Option<&Self::Route>,
        is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)>;

    fn routes_match(&self, a: &Self::Route, b: &Self::Route) -> bool {
        a == b
    }

    fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
        Vec::new()
    }

    fn sidebar_header_actions(&self, _ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        Vec::new()
    }

    /// Returns `(default_width, default_height, min_width, min_height)` for a plugin-owned `DockablePanel`.
    fn panel_default_geometry(&self, _panel_key: &str) -> (f32, f32, f32, f32) {
        (420.0, 380.0, 300.0, 180.0)
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        Vec::new()
    }

    /// Whether `ShellCore` should dispatch `SharedKeybind` (`ShellSettings::stream_keybinds`) actions
    /// as `PluginEvent::KeybindAction(action_id)` to this plugin when its tab or composer panel is active.
    fn supports_shared_stream_keybinds(&self) -> bool {
        false
    }

    /// Whether a plugin-owned custom interactive widget (such as a mouseless CAPTCHA challenge)
    /// currently holds keyboard focus when toolkit text-input focus (`is_input_focused`) is `false`.
    fn has_focused_custom_control(
        &self,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        false
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message>;

    fn on_event(
        &mut self,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
        _event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    /// Optional read-only scroll-restoration hook consulted automatically by `RuntimeRouter` after
    /// [`PluginEvent::TabActivated`] and [`PluginEvent::TabRestored`]. When this returns
    /// `Some((scroller, y))` with finite `y >= 0.0` and the plugin has not already emitted any
    /// [`ScrollIntent`] for `tab_id` (such as `SnapBottom` or `AlignItem`), `RuntimeRouter` appends
    /// `ScrollIntent { tab_id, scroller, op: ScrollOp::ScrollToY(y) }`.
    ///
    /// **Always return `Some((scroller, 0.0))` when a tab is at the top** (never filter `y > 0.0`):
    /// in `iced`, `Tree::diff` reuses `scrollable::State` by widget position across tab switches, so
    /// omitting `ScrollToY(0.0)` leaks the previously active tab's scroll offset into the new tab.
    fn tab_scroll_restore(
        &self,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
        _tab_id: TabId,
    ) -> Option<(StreamScrollerKind, f32)> {
        None
    }

    /// Optional per-tab manual [`scry_core::RefreshWave`] consulted by UnifiedFeed container
    /// toolbars so refreshing a container shows live `Refreshing...` / `Refreshing (k/n)` progress
    /// and disables the Refresh button until child tabs finish loading.
    fn tab_refresh_wave(
        &self,
        _tab_id: TabId,
        _snapshot: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> scry_core::RefreshWave {
        scry_core::RefreshWave::default()
    }

    fn on_input(
        &mut self,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
        _input: PluginInputEvent,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        None
    }

    fn supports_custom_container(&self) -> bool {
        false
    }

    /// Optional preferred `(CardWidthMode, max_card_width_px)` advertised by this plugin so
    /// `UnifiedFeed` containers in `Auto` card-width mode match participating plugins' card geometry.
    fn preferred_card_width(&self) -> Option<(scry_core::CardWidthMode, f32)> {
        None
    }

    fn feed_items(
        &self,
        _tab_id: TabId,
        _route: &Self::Route,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        Vec::new()
    }

    fn has_feed_items(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        !self.feed_items(tab_id, route, snap).is_empty()
    }

    fn is_panel_active(
        &self,
        _panel_key: &str,
        _target_tab: Option<TabId>,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        true
    }

    fn search_status(
        &self,
        _tab_id: TabId,
        _query: &str,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> SearchStatus {
        SearchStatus::default()
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        Vec::new()
    }

    fn settings_section_spec(&self, _section_id: &str) -> SettingsSectionSpec<Self::Message> {
        SettingsSectionSpec::empty()
    }

    fn subscriptions(
        &self,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> PluginSubscriptions<Self::Message> {
        PluginSubscriptions::none()
    }

    fn on_tab_closed(&mut self, _tab_id: TabId, _is_private: bool) {}

    fn cookie_store(&self) -> Option<crate::cookies::SharedCookieStore> {
        None
    }

    fn cookie_domains(&self) -> Vec<scry_core::CookieDomainSpec> {
        Vec::new()
    }

    fn on_cookies_updated(&mut self) {}

    fn on_shell_settings_changed(&mut self, _settings: &scry_core::ShellSettings) {}

    /// Optional hook invoked after [`Self::on_shell_settings_changed`] with mutable access to
    /// this plugin's live [`PluginTabStore`] and the active tab ID (if known), allowing plugins
    /// to propagate global `ShellSettings` changes (such as `link_embed_mode`) across all open
    /// tabs and schedule follow-up background tasks (such as `AutoLoad` embed resolution).
    fn on_shell_settings_changed_with_tabs(
        &mut self,
        _settings: &scry_core::ShellSettings,
        _tabs: &mut PluginTabStore<Self::TabState>,
        _active_tab: Option<TabId>,
    ) -> PluginTask<Self::Message> {
        PluginTask::none()
    }

    /// Notified by `ShellCore` when the effective [`scry_core::ProxyPolicy`] for this plugin
    /// changes (at startup or live from Settings), allowing plugins to rebuild HTTP clients
    /// without restarting.
    fn on_proxy_policy_changed(&mut self, _policy: &scry_core::ProxyPolicy) {}

    /// Optional archive screenshot directory for `tab_id` when `ShellSettings::screenshot_storage_mode`
    /// is [`scry_core::ScreenshotStorageMode::RelativeToArchive`].
    ///
    /// Returns `Some(dir)` when the stream is archived/pinned locally; returns `None` for unarchived
    /// streams so `ShellCore` falls back cleanly to the global `screenshots_directory`.
    fn archive_screenshot_dir(
        &self,
        _tab_id: TabId,
        _route: &Self::Route,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Option<PathBuf> {
        None
    }

    /// Prepares a toolkit-free [`PreparedStreamScreenshot`] snapshot for offscreen rasterization
    /// orchestrated by `ShellCore`.
    fn prepare_screenshot(
        &mut self,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
        _tab_id: TabId,
        _scope: scry_core::ScreenshotCaptureScope,
        _render_width_override: Option<u32>,
        _effective_theme: scry_core::CustomColors,
    ) -> Result<PreparedStreamScreenshot, String> {
        Err(format!("{} does not support stream screenshots", self.name()))
    }

    /// Notified by `ShellCore` when a centralized stream screenshot copies an image to the
    /// clipboard for this plugin.
    fn on_screenshot_clipboard_written(&mut self, _payload: &ClipboardPayload) {}

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        &[]
    }

    /// Returns `true` when this plugin claims `<URL>` for top-level multi-plugin CLI dispatch
    /// (such as `scry download <URL>` and `scry screenshot <URL>`), honoring custom origins or
    /// site registries configured in `ctx.config_file`.
    fn claims_cli_url(&self, _ctx: &PluginContext, _url: &str) -> bool {
        false
    }

    fn execute_cli(
        &self,
        _ctx: &PluginContext,
        _subcommand: &str,
        _args: &[String],
    ) -> Result<(), i32> {
        Err(1)
    }

        /// Optional object-safe stateless headless capability facet covering `AgentBridge`
    /// (`fetch`, `search`, `list_archives`, `save_media`, `archive_thread`) and `ArchiveExplorer`
    /// (`delete_archive_entry`, `supports_archive_rescan`, `rescan_archive`), usable both
    /// synchronously in CLI/MCP mode and off the GUI thread via `tokio::task::spawn_blocking`.
    fn agent_ops(&self) -> Option<Arc<dyn PluginAgentOps>> {
        None
    }

    /// Searches a single open tab's live in-memory posts/comments on the UI thread.
    /// Implementations **MUST NOT** perform synchronous disk/SQLite or network I/O here;
    /// cold/unhydrated non-private tabs should instead return a background task from
    /// [`PluginCore::spawn_cold_open_tab_search_task`].
    fn search_open_tab(
        &self,
        _tab_id: TabId,
        _route: &Self::Route,
        _is_private: bool,
        _matcher: &crate::CompiledTextMatcher,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<OpenTabMatch> {
        Vec::new()
    }

    /// Optional off-thread local-store fallback task for a cold/unhydrated non-private tab.
    /// Returns `None` for private tabs, already-hydrated tabs, or routes without local cache.
    fn spawn_cold_open_tab_search_task(
        &self,
        _tab_id: TabId,
        _route: &Self::Route,
        _is_private: bool,
        _query: String,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Option<std::pin::Pin<Box<dyn std::future::Future<Output = Vec<OpenTabMatch>> + Send>>>
    {
        None
    }

    /// Focuses and emits a `ScrollOp::AlignItem` scroll intent for `item_key` inside `tab_id`
    /// when a user activates a match from `OpenTabsSearch`.
    fn focus_item_in_tab(
        &mut self,
        _tab_id: TabId,
        _item_key: u64,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    /// Collects visible-viewport [`scry_core::HintCandidate`]s in reading order (top-to-bottom,
    /// left-to-right) when `HintMode` is entered on `tab_id`.
    /// Implementations **MUST NOT** perform synchronous disk/SQLite or network I/O here.
    fn collect_visible_hint_targets(
        &self,
        _tab_id: TabId,
        _route: &Self::Route,
        _is_private: bool,
        _viewport_width: f32,
        _viewport_height: f32,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::HintCandidate> {
        Vec::new()
    }

    /// Activates a plugin-owned `HintTarget` (identified by `target_id`) when the user completes
    /// its `HintLabel` in `HintMode`.
    fn activate_hint_target(
        &mut self,
        _tab_id: TabId,
        _route: &Self::Route,
        _is_private: bool,
        _target_id: &str,
        _kind: scry_core::HintActivationKind,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    /// Cheap `O(1)` capability query returning [`scry_core::ContextSidebarCapabilities`] for
    /// `tab_id` without running full per-item `MinimapSpec` projection. Used to decide whether
    /// the left sidebar header shows the `Info` and/or `Map` toggle buttons for the active tab.
    fn context_sidebar_capabilities(
        &self,
        _tab_id: TabId,
        _route: Option<&Self::Route>,
    ) -> scry_core::ContextSidebarCapabilities {
        scry_core::ContextSidebarCapabilities::NONE
    }

    /// Projects contextual secondary panels (`ThreadMinimap`, info cards, etc.) for the right-edge
    /// `ContextSidebar` when `tab_id` is active. `route` is `None` for homogeneous plugin-merged
    /// `Container` tabs. Implementations **MUST NOT** perform synchronous disk/SQLite or network I/O.
    fn project_context_sidebar(
        &self,
        _tab_id: TabId,
        _route: Option<&Self::Route>,
        _is_private: bool,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::ContextSidebarPanelSpec> {
        Vec::new()
    }

    /// Invoked when `ContextSidebar` is open and displaying `tab_id`, allowing a plugin to kick
    /// off lazy non-blocking metadata fetches (e.g. subreddit info) without doing I/O during view
    /// projection.
    fn on_context_sidebar_visible(
        &mut self,
        _tab_id: TabId,
        _route: Option<&Self::Route>,
        _is_private: bool,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    /// Handles a panel-originated [`scry_core::ContextSidebarAction`] (e.g. link click or manual
    /// refresh) for `tab_id`.
    fn on_context_sidebar_action(
        &mut self,
        _tab_id: TabId,
        _route: Option<&Self::Route>,
        _is_private: bool,
        _action: &scry_core::ContextSidebarAction,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }
}

/// Single matched item returned by [`PluginCore::search_open_tab`] during `OpenTabsSearch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenTabMatch {
    pub item_key: u64,
    pub author: String,
    pub snippet: String,
    pub score: i32,
}

/// Object-safe, stateless `'static + Send + Sync` capability facet exposed by a [`PluginCore`]
/// via [`PluginCore::agent_ops`] for headless `AgentBridge` and off-thread `ArchiveExplorer` /
/// `QuickSwitcher` operations.
pub trait PluginAgentOps: Send + Sync + 'static {
    /// Headless `AgentBridge` read/fetch hook returning a normalized [`crate::agent_dto::AgentDocument`]
    /// for a URL or route claimed by this plugin.
    fn agent_fetch(
        &self,
        _ctx: &PluginContext,
        _url: &str,
        _opts: &crate::agent_dto::AgentFetchOptions,
    ) -> Result<crate::agent_dto::AgentDocument, String> {
        Err("Plugin does not support agent fetch".to_string())
    }

    /// Headless `AgentBridge` search hook across local archives and/or live remote endpoints.
    fn agent_search(
        &self,
        _ctx: &PluginContext,
        _opts: &crate::agent_dto::AgentSearchOptions,
    ) -> Result<Vec<crate::agent_dto::AgentSearchHit>, String> {
        Ok(Vec::new())
    }

    /// Headless `AgentBridge` archive-listing hook (also reused off-thread by `scry://archive` and `QuickSwitcher`).
    fn agent_list_archives(
        &self,
        _ctx: &PluginContext,
        _opts: &crate::agent_dto::PluginArchiveScanOptions,
    ) -> Result<Vec<crate::agent_dto::AgentArchiveEntry>, String> {
        Ok(Vec::new())
    }

    /// Headless `AgentBridge` media-export hook saving a single verified original media file into
    /// `SavedMedia` (or an explicit `output` path).
    fn agent_save_media(
        &self,
        _ctx: &PluginContext,
        _url: &str,
        _post_id: Option<&str>,
        _attachment_idx: usize,
        _output: Option<&std::path::Path>,
    ) -> Result<crate::agent_dto::AgentSaveMediaResult, String> {
        Err("Plugin does not support agent media export".to_string())
    }

    /// Headless `AgentBridge` silent archiving hook (never writes to stdout, safe for MCP stdio).
    fn agent_archive_thread(
        &self,
        _ctx: &PluginContext,
        _url: &str,
    ) -> Result<crate::agent_dto::AgentArchiveEntry, String> {
        Err("Plugin does not support agent thread archiving".to_string())
    }

    /// Deletes a permanently archived entry (used off-thread by `scry://archive`).
    fn delete_archive_entry(
        &self,
        _ctx: &PluginContext,
        _site: &str,
        _container: &str,
        _thread_id: &str,
    ) -> Result<(), String> {
        Err("Plugin does not support archive deletion".to_string())
    }

    /// Returns `true` when this plugin exposes on-disk archive rescan / database rebuild actions
    /// in the unified `scry://archive` Explorer (e.g., `ChanPlugin`).
    fn supports_archive_rescan(&self) -> bool {
        false
    }

    /// Rescans this plugin's local archive directory (or performs a clean DB rebuild when
    /// `clean_rebuild` is `true`), returning a concise human-readable status summary.
    fn rescan_archive(
        &self,
        _ctx: &PluginContext,
        _clean_rebuild: bool,
    ) -> Result<String, String> {
        Err("Plugin does not support archive rescan".to_string())
    }
}

/// Associated route, message, and tab-state descriptor enabling typed router and shell accessors
/// (`plugin_tabs::<P>`, `send_plugin_message::<P>`, `encode_route::<P>`) for any [`PluginCore`].
pub trait RegisteredPluginTypes: Any + Send + 'static {
    type Route: Serialize
        + DeserializeOwned
        + Clone
        + PartialEq
        + std::fmt::Debug
        + Send
        + Sync
        + 'static;
    type Message: Clone + std::fmt::Debug + Send + 'static;
    type TabState: Default + Send + 'static;
}

impl<C: PluginCore> RegisteredPluginTypes for C {
    type Route = C::Route;
    type Message = C::Message;
    type TabState = C::TabState;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_local_file_path_handles_uri_edge_cases_and_quotes() {
        assert_eq!(
            normalize_local_file_path(PathBuf::from("file:///home/arya/ss/my%20pic%231%3F.png?v=1#frag")),
            PathBuf::from("/home/arya/ss/my pic#1?.png")
        );
        assert_eq!(
            normalize_local_file_path(PathBuf::from("FILE://LOCALHOST/tmp/a%20b.png")),
            PathBuf::from("/tmp/a b.png")
        );
        // Must NOT strip `localhost` from `localhostname/...`
        assert_eq!(
            normalize_local_file_path(PathBuf::from("file://localhostname/tmp/a.png")),
            PathBuf::from("localhostname/tmp/a.png")
        );
        // Empty path after scheme stays unnormalized rather than becoming ""
        assert_eq!(
            normalize_local_file_path(PathBuf::from("file://")),
            PathBuf::from("file://")
        );
        // Shell-quoted paths unwrap cleanly
        assert_eq!(
            normalize_local_file_path(PathBuf::from("'/home/arya/my file.png'")),
            PathBuf::from("/home/arya/my file.png")
        );
        assert_eq!(
            normalize_local_file_path(PathBuf::from("\"file:///home/arya/my%20file.png\"")),
            PathBuf::from("/home/arya/my file.png")
        );
    }
}
