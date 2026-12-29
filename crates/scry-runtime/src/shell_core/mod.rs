//! Toolkit-independent `ShellCore` shell state machine, `HostCapabilities`, `ShellFrame`
//! projection, `HostEffects` side-effect bundle, and `settle()` headless async executor.
//!
//! Unifies `ShellWorkspace` commit reconciliation, `SettingsController` outcome orchestration,
//! `PluginOutcome` application, window-scoped `ShellCommand` execution, URL claiming, logical
//! `DockablePanel` lifecycle, `ContainerViewMode` resolution, `UnifiedFeed` stream navigation,
//! and capability-aware degradation for single-window or non-detached hosts.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use scry_core::{
    ContainerViewMode, CustomColors, ExternalOpenRequest, FeedItem, HistoryDirection,
    HistoryPruneOp, KeyModifiers, KeyPressInput, KeySequenceState, MediaKey, PluginTabStore,
    STREAM_ACTION_JUMP_BACK, STREAM_ACTION_JUMP_FORWARD, ScreenshotCaptureScope, ShellCommand,
    ShellTabKind, Size2D, SubtreeDropPos, TabId, TabModifyOp, TabTree, TestSandbox, VirtualStream,
    WindowGeometry,
};

use crate::media::MediaStore;
use crate::plugin::{
    ClipboardPayload, ClipboardReadData, ClipboardReadKind, ClipboardReadRequest, CrossUrlRequest,
    PluginEvent, PluginInputEvent, PluginInputRole, PluginPanelAction, PluginScreenshotRequest,
    PluginTask, PluginUpdateContext, ScreenshotWorkerPool, ScrollIntent, ScrollOp, TabSearchState,
    screenshot_worker_concurrency,
};
use crate::profile::ShellProfile;
use crate::route::{PluginHeaderAction, PluginRoute, SYSTEM_PLUGIN_ID, SettingsStatus};
use crate::router::{RouterHeaderAction, RouterMessage, RuntimeRouter};
use crate::settings_controller::{
    ExternalLaunchRecord, PendingSettingsReset, SettingsController,
    SettingsEvent, SettingsPickerKind, SettingsPluginHost,
};
use crate::settings_spec::FileDialogRequest;
use crate::workspace::{RuntimeWindowId, ShellWorkspace};

mod archive_explorer;
mod commands;
mod context_sidebar;
mod dockable_panels;
mod keybind_help;
mod hint_mode;
mod tray;

pub use tray::TrayHideStrategy;
mod media_lightbox;
mod open_tabs_search;
mod outcomes;
mod quick_switcher;
mod saved_media;
mod screenshots;
mod unified_feed;
mod workspace;

pub use archive_explorer::{
    ArchiveExplorerAction, ArchiveExplorerState, ArchivePluginEntry, PendingArchiveDelete,
    archive_entry_display_title, format_archive_entry_metadata, format_archive_entry_scope,
};
pub use keybind_help::{
    KeybindCheatSheetAction, KeybindCheatSheetEntry, KeybindCheatSheetGroup,
    KeybindCheatSheetPluginSource, KeybindCheatSheetSectionKind, KeybindCheatSheetState,
    balance_keybind_groups_into_columns, build_keybind_cheat_sheet_groups,
};
pub use open_tabs_search::{OpenTabsSearchAction, OpenTabsSearchState};
pub use quick_switcher::{QuickSwitcherAction, QuickSwitcherState};
pub use media_lightbox::{
    LightboxOriginalFetcher, LightboxRect, LightboxStatus, LightboxStatusTone,
    MediaLightboxAction, MediaLightboxItem, MediaLightboxRequest, MediaLightboxState,
    MediaLightboxZoom, fit_contained_rect,
};
pub use saved_media::{MediaBytesFetcher, SavedMediaExportRequest};

#[cfg(test)]
mod tests;

pub use context_sidebar::{ContextSidebarViewModel, ContextSidebarWindowState};
pub use dockable_panels::{LogicalPanelId, LogicalPanelState, LogicalPanelUiAction, PanelBounds};
pub use outcomes::{apply_plugin_outcome_core_mutations, apply_settings_tab_section_update};
pub use workspace::{resolve_container_view_mode, resolve_target_window};

use screenshots::ShellScreenshotCompletion;

/// Declares the OS/host capabilities available to a [`ShellCore`] frontend adapter.
///
/// Desktop multi-window toolkits (`scry-iced`, `scry-egui`) use [`HostCapabilities::desktop`].
/// Single-window or web/TUI/mobile frontends disable `multi_window` and/or
/// `detached_auxiliary_windows`, causing `ShellCore` to degrade `SettingsWindow` open requests
/// to opening/focusing an inline `scry://settings` `SettingsTab`, degrade `NewWindow` /
/// `NewPrivateWindow` / `MoveTabToNewWindow` cleanly without spawning secondary OS windows, and
/// keep `DockablePanel`s docked inline rather than detached `AuxiliaryWindow`s.
/// Canonical sidebar width bounds and reset default shared across `ShellCore` and all frontends.
pub const MIN_SIDEBAR_WIDTH: f32 = 140.0;
pub const MAX_SIDEBAR_WIDTH: f32 = 700.0;
pub const DEFAULT_SIDEBAR_WIDTH: f32 = 250.0;
pub const MIN_CONTENT_WIDTH: f32 = 320.0;
pub const MIN_CONTENT_HEIGHT: f32 = 240.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostCapabilities {
    pub multi_window: bool,
    pub detached_auxiliary_windows: bool,
    pub native_file_dialogs: bool,
    pub image_clipboard: bool,
    pub offscreen_capture: bool,
    /// Horizontal pixel width consumed by the toolkit's sidebar resize divider when visible.
    pub sidebar_divider_width: f32,
    /// Vertical pixel overhead consumed by toolkit chrome above/around the content pane.
    pub chrome_overhead_height: f32,
}

impl Default for HostCapabilities {
    fn default() -> Self {
        Self::desktop()
    }
}

impl HostCapabilities {
    /// Full desktop multi-window capabilities (`scry-iced`, `scry-egui`).
    pub const fn desktop() -> Self {
        Self {
            multi_window: true,
            detached_auxiliary_windows: true,
            native_file_dialogs: true,
            image_clipboard: true,
            offscreen_capture: true,
            sidebar_divider_width: 0.0,
            chrome_overhead_height: 0.0,
        }
    }

    /// Single-window host capabilities (no secondary OS windows or detached auxiliary windows).
    pub const fn single_window() -> Self {
        Self {
            multi_window: false,
            detached_auxiliary_windows: false,
            native_file_dialogs: false,
            image_clipboard: false,
            offscreen_capture: false,
            sidebar_divider_width: 0.0,
            chrome_overhead_height: 0.0,
        }
    }

    /// Headless test capability set (multi-window workspace enabled, native OS modals disabled).
    pub const fn headless() -> Self {
        Self {
            multi_window: true,
            detached_auxiliary_windows: true,
            native_file_dialogs: false,
            image_clipboard: true,
            offscreen_capture: false,
            sidebar_divider_width: 0.0,
            chrome_overhead_height: 0.0,
        }
    }

    /// Configures toolkit-specific chrome insets used by [`ShellCore::compute_content_pane_size`].
    pub const fn with_chrome_insets(
        mut self,
        sidebar_divider_width: f32,
        chrome_overhead_height: f32,
    ) -> Self {
        self.sidebar_divider_width = sidebar_divider_width;
        self.chrome_overhead_height = chrome_overhead_height;
        self
    }
}


/// Per-window transient sidebar URL bar, search bar, history popover, and tab-rename chrome state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeWindowChrome {
    pub sidebar_url_input: String,
    pub is_search_open: bool,
    pub is_history_open: bool,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub pending_focus_url: bool,
    pub pending_focus_search: bool,
    pub pending_focus_rename: bool,
}

impl RuntimeWindowChrome {
    pub fn for_tree(tree: &TabTree<PluginRoute>) -> Self {
        let mut ch = Self::default();
        ch.sync_url_from_tree(tree);
        ch
    }

    pub fn sync_url_from_tree(&mut self, tree: &TabTree<PluginRoute>) {
        self.sidebar_url_input = tree
            .active_tab_id
            .and_then(|tid| tree.nodes.get(&tid))
            .and_then(|n| n.kind.canonical_uri())
            .unwrap_or_default();
    }

    pub fn clear_tab_ephemeral(&mut self, tab_id: TabId) {
        if self.context_menu_tab == Some(tab_id) {
            self.context_menu_tab = None;
        }
        if self.renaming_tab == Some(tab_id) {
            self.renaming_tab = None;
            self.renaming_title.clear();
        }
    }
}

/// Logical widget focus request emitted in [`HostEffects`] so UI frontends can focus the matching
/// toolkit widget ID without embedding widget IDs inside `scry-runtime`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellFocusRequest {
    SidebarUrlInput(RuntimeWindowId),
    BottomSearchInput(RuntimeWindowId),
    QuickSwitcherInput(RuntimeWindowId),
    OpenTabsSearchInput(RuntimeWindowId),
    KeybindHelpInput(RuntimeWindowId),
    SettingsSearchInput {
        is_window: bool,
    },
    ArchiveSearchInput,
    TabRenameInput(RuntimeWindowId),
    FilterPostsInput(TabId),
    PluginInput {
        plugin_id: String,
        role: PluginInputRole,
        select_all: bool,
    },
    Cycle {
        reverse: bool,
    },
    Unfocus,
}

/// View-layer lifecycle notification emitted in [`HostEffects::view_events`] so GUI frontends
/// keep disjoint `PluginView` state synchronized with [`ShellCore`] without borrowing conflicts.
#[derive(Debug, Clone)]
pub enum ViewLifecycleStep {
    TabStashed {
        plugin_id: Option<String>,
        tab_id: TabId,
        is_private: bool,
    },
    NotifyPrivateTabClosed {
        except_plugin_id: String,
        tab_id: TabId,
    },
    /// True tab disposal (e.g., closing a tab permanently or discarding from undo history).
    TabClosed {
        tab_id: TabId,
    },
    /// Non-closing view reset emitted on tab activation, background open, or cross-plugin
    /// navigation so non-owning plugins drop stale view state for `tab_id`.
    /// `evict_media` is `true` only when `tab_id` previously belonged to a different plugin
    /// (cross-plugin navigation), signalling that the previous plugin's ephemeral media on
    /// `tab_id` should be purged.
    TabViewReset {
        except_plugin_id: Option<String>,
        tab_id: TabId,
        evict_media: bool,
    },
    PruneClosed,
    PurgeAllPrivate,
    ShellSettingsChanged,
    PluginSettingsSynced,
    PluginUpdated {
        plugin_id: String,
        ctx: PluginUpdateContext,
        scroll_intents: Vec<ScrollIntent>,
    },
    PluginEvent {
        plugin_id: String,
        ctx: PluginUpdateContext,
        event: PluginEvent<PluginRoute>,
        tab_reset: Option<TabId>,
        scroll_intents: Vec<ScrollIntent>,
    },
}

/// Boxed `'static` async future producing a follow-up [`ShellAction`] for [`HostEffects::shell_tasks`].
pub type ShellAsyncFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = ShellAction> + Send + 'static>>;

/// Declarative host side-effect bundle returned by [`ShellCore::boot`], [`ShellCore::dispatch`],
/// and [`ShellCore::settle`].
#[derive(Default)]
pub struct HostEffects {
    pub plugin_tasks: PluginTask<RouterMessage>,
    pub shell_tasks: Vec<ShellAsyncFuture>,
    pub clipboard_writes: Vec<ClipboardPayload>,
    pub clipboard_reads: Vec<ClipboardReadRequest<RouterMessage>>,
    pub settings_clipboard_reads: Vec<ClipboardReadRequest<SettingsEvent>>,
    pub file_dialogs: Vec<FileDialogRequest<RouterMessage>>,
    pub settings_pickers: Vec<SettingsPickerKind>,
    pub screenshot_requests: Vec<(String, PluginScreenshotRequest<RouterMessage>)>,
    pub view_events: Vec<ViewLifecycleStep>,
    pub opened_windows: Vec<(RuntimeWindowId, WindowGeometry)>,
    pub closed_windows: Vec<RuntimeWindowId>,
    pub focused_window: Option<RuntimeWindowId>,
    pub request_user_attention: Option<RuntimeWindowId>,
    pub matched_existing_tab: Option<TabId>,
    pub open_settings_window: Option<String>,
    pub close_settings_window: bool,
    pub opened_auxiliary_panels: Vec<LogicalPanelId>,
    pub closed_auxiliary_panels: Vec<LogicalPanelId>,
    pub focus_requests: Vec<ShellFocusRequest>,
    pub scroll_intents: Vec<(String, Vec<ScrollIntent>)>,
    pub unified_feed_scroll_ops: Vec<(TabId, ScrollOp)>,
    pub archive_scroll_ops: Vec<ScrollOp>,
    pub purged_private_media_keys: HashSet<MediaKey>,
    pub clear_private_clipboard: bool,
    pub launched_external_urls: Vec<String>,
    pub session_saved: bool,
    pub key_consumed: bool,
    pub export_keybind_cheat_sheet_png: Option<RuntimeWindowId>,
    pub hide_to_tray: bool,
    pub restore_from_tray: bool,
    pub tray_recreate_rids: Vec<RuntimeWindowId>,
    pub teardown_tray: bool,
    pub quit_application: bool,
}

impl HostEffects {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn merge(&mut self, other: Self) {
        self.plugin_tasks.extend(other.plugin_tasks);
        self.shell_tasks.extend(other.shell_tasks);
        self.clipboard_writes.extend(other.clipboard_writes);
        self.clipboard_reads.extend(other.clipboard_reads);
        self.settings_clipboard_reads
            .extend(other.settings_clipboard_reads);
        self.file_dialogs.extend(other.file_dialogs);
        self.settings_pickers.extend(other.settings_pickers);
        self.screenshot_requests.extend(other.screenshot_requests);
        self.view_events.extend(other.view_events);
        self.opened_windows.extend(other.opened_windows);
        self.closed_windows.extend(other.closed_windows);
        if other.focused_window.is_some() {
            self.focused_window = other.focused_window;
        }
        if other.request_user_attention.is_some() {
            self.request_user_attention = other.request_user_attention;
        }
        if other.matched_existing_tab.is_some() {
            self.matched_existing_tab = other.matched_existing_tab;
        }
        if other.open_settings_window.is_some() {
            self.open_settings_window = other.open_settings_window;
        }
        if other.close_settings_window {
            self.close_settings_window = true;
        }
        self.opened_auxiliary_panels
            .extend(other.opened_auxiliary_panels);
        self.closed_auxiliary_panels
            .extend(other.closed_auxiliary_panels);
        self.focus_requests.extend(other.focus_requests);
        self.scroll_intents.extend(other.scroll_intents);
        self.unified_feed_scroll_ops
            .extend(other.unified_feed_scroll_ops);
        self.archive_scroll_ops.extend(other.archive_scroll_ops);
        self.purged_private_media_keys
            .extend(other.purged_private_media_keys);
        if other.clear_private_clipboard {
            self.clear_private_clipboard = true;
        }
        self.launched_external_urls
            .extend(other.launched_external_urls);
        if other.session_saved {
            self.session_saved = true;
        }
        if other.key_consumed {
            self.key_consumed = true;
        }
        if other.export_keybind_cheat_sheet_png.is_some() {
            self.export_keybind_cheat_sheet_png = other.export_keybind_cheat_sheet_png;
        }
        if other.hide_to_tray {
            self.hide_to_tray = true;
        }
        if other.restore_from_tray {
            self.restore_from_tray = true;
        }
        for rid in other.tray_recreate_rids {
            if !self.tray_recreate_rids.contains(&rid) {
                self.tray_recreate_rids.push(rid);
            }
        }
        if other.teardown_tray {
            self.teardown_tray = true;
        }
        if other.quit_application {
            self.quit_application = true;
        }
    }
}

/// Exclusive full-window modal overlay state machine owned by [`ShellCore`].
/// Enforces single-active-modal exclusivity across `QuickSwitcher` and `MediaLightbox`
/// so opening one always dismisses the other and non-modal windows are never hijacked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveModal {
    #[default]
    None,
    QuickSwitcher(RuntimeWindowId),
    OpenTabsSearch(RuntimeWindowId),
    MediaLightbox(RuntimeWindowId),
    KeybindHelp(RuntimeWindowId),
    HintMode(RuntimeWindowId),
}

impl ActiveModal {
    pub fn window_id(self) -> Option<RuntimeWindowId> {
        match self {
            Self::None => None,
            Self::QuickSwitcher(wid)
            | Self::OpenTabsSearch(wid)
            | Self::MediaLightbox(wid)
            | Self::KeybindHelp(wid)
            | Self::HintMode(wid) => Some(wid),
        }
    }

    pub fn is_open(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Active content surface projected for a browser window in [`ShellFrame`].
#[derive(Debug)]
pub enum ActiveSurface<'a> {
    Blank,
    SettingsTab {
        tab_id: TabId,
        section: &'a str,
    },
    ArchiveTab {
        tab_id: TabId,
        plugin_filter: Option<&'a str>,
    },
    UnclaimedUrl {
        tab_id: TabId,
        url: &'a str,
    },
    DormantPlugin {
        tab_id: TabId,
        route: &'a PluginRoute,
        plugin_name: Option<&'static str>,
    },
    PluginTab {
        tab_id: TabId,
        route: &'a PluginRoute,
        is_private: bool,
    },
    Container {
        container_id: TabId,
        title: &'a str,
        is_private: bool,
        configured_mode: ContainerViewMode,
        resolved_mode: ContainerViewMode,
        custom_plugin_id: Option<&'static str>,
        descendants: Vec<(TabId, &'a PluginRoute)>,
        feed_items: Vec<FeedItem>,
        unprojected_tabs: usize,
    },
}

/// Projected panel descriptor in [`WindowFrame::docked_panels`] or [`ShellFrame::detached_panels`].
#[derive(Debug)]
pub struct PanelFrame<'a> {
    pub id: &'a LogicalPanelId,
    pub state: &'a LogicalPanelState,
    pub target_tab: Option<TabId>,
}

/// Projected read-only view model for a single browser window inside [`ShellFrame`].
#[derive(Debug)]
pub struct WindowFrame<'a> {
    pub id: RuntimeWindowId,
    pub title: String,
    pub is_focused: bool,
    pub is_private_window: bool,
    pub geometry: WindowGeometry,
    pub sidebar_width: f32,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub chrome: &'a RuntimeWindowChrome,
    pub content_colors: CustomColors,
    pub sidebar_colors: CustomColors,
    pub active_surface: ActiveSurface<'a>,
    pub docked_panels: Vec<PanelFrame<'a>>,
    pub search: Option<&'a TabSearchState>,
    pub header_actions: Vec<(String, PluginHeaderAction)>,
}

/// Projected read-only view model for the singleton `SettingsWindow` inside [`ShellFrame`].
#[derive(Debug)]
pub struct SettingsWindowFrame<'a> {
    pub section: &'a str,
    pub width: f32,
    pub height: f32,
    pub colors: CustomColors,
    pub status: Option<&'a SettingsStatus>,
    pub pending_reset: Option<&'a PendingSettingsReset>,
}

/// Borrowed per-frame shell projection computed by [`ShellCore::frame`].
#[derive(Debug)]
pub struct ShellFrame<'a> {
    pub focused_window_id: Option<RuntimeWindowId>,
    pub windows: Vec<WindowFrame<'a>>,
    pub settings_window: Option<SettingsWindowFrame<'a>>,
    pub detached_panels: Vec<PanelFrame<'a>>,
    pub global_colors: CustomColors,
    pub ui_scale: f32,
}

/// Startup configuration passed to [`ShellCore::boot`].
pub struct ShellBoot<R = RuntimeRouter> {
    pub profile: ShellProfile,
    pub router: R,
    pub capabilities: HostCapabilities,
    pub initial_tree: Option<TabTree<PluginRoute>>,
    pub private_window: bool,
    pub custom_container_plugins: Option<HashSet<String>>,
    pub cli_proxy_override: Option<scry_core::ProxyPolicy>,
}

impl<R> ShellBoot<R> {
    pub fn new(profile: ShellProfile, router: R) -> Self {
        Self {
            profile,
            router,
            capabilities: HostCapabilities::desktop(),
            initial_tree: None,
            private_window: false,
            custom_container_plugins: None,
            cli_proxy_override: None,
        }
    }

    pub fn with_cli_proxy_override(mut self, policy: Option<scry_core::ProxyPolicy>) -> Self {
        self.cli_proxy_override = policy;
        self
    }

    pub fn with_capabilities(mut self, capabilities: HostCapabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn with_initial_tree(mut self, tree: TabTree<PluginRoute>) -> Self {
        self.initial_tree = Some(tree);
        self
    }

    pub fn private(mut self, private_window: bool) -> Self {
        self.private_window = private_window;
        self
    }

    pub fn with_custom_container_plugins(mut self, plugins: HashSet<String>) -> Self {
        self.custom_container_plugins = Some(plugins);
        self
    }
}

/// Toolkit-free user, window, settings, and plugin actions accepted by [`ShellCore::dispatch`].
pub enum ShellAction {
    Command {
        window_id: Option<RuntimeWindowId>,
        command: ShellCommand,
    },
    CloseOverlay {
        window_id: Option<RuntimeWindowId>,
        is_input_focused: bool,
    },
    KeyPressed {
        window_id: Option<RuntimeWindowId>,
        input: KeyPressInput,
        is_input_focused: bool,
    },
    SettingsWindowKeyPressed {
        input: KeyPressInput,
        is_input_focused: bool,
    },
    DetachedPanelKeyPressed {
        panel_id: LogicalPanelId,
        input: KeyPressInput,
        is_input_focused: bool,
    },
    ModifiersChanged(KeyModifiers),
    MouseNav {
        window_id: Option<RuntimeWindowId>,
        forward: bool,
    },
    SubmitUrl {
        window_id: Option<RuntimeWindowId>,
        url: Option<String>,
    },
    SetUrlInput {
        window_id: RuntimeWindowId,
        text: String,
    },
    ExternalOpen(ExternalOpenRequest),
    CrossUrl(CrossUrlRequest),
    OpenSettings {
        section: Option<String>,
    },
    OpenSettingsTab {
        window_id: Option<RuntimeWindowId>,
        section: Option<String>,
    },
    OpenArchiveTab {
        window_id: Option<RuntimeWindowId>,
        plugin_filter: Option<String>,
    },
    ArchiveExplorer {
        window_id: Option<RuntimeWindowId>,
        action: ArchiveExplorerAction,
    },
    ArchiveExplorerLoaded {
        request_gen: u64,
        result: Result<Vec<crate::agent_bridge::AgentArchiveEntry>, String>,
    },
    ArchiveExplorerBodySearchLoaded {
        request_gen: u64,
        result: Result<Vec<crate::agent_bridge::AgentSearchHit>, String>,
    },
    ArchiveExportPicked {
        url: String,
        format: crate::agent_bridge::ArchiveExportFormat,
        path: Option<PathBuf>,
    },
    ArchiveExportCompleted {
        result: Result<PathBuf, String>,
    },
    ArchiveExplorerDeleted {
        result: Result<(), String>,
    },
    ArchiveExplorerRescanned {
        result: Result<String, String>,
    },
    QuickSwitcher {
        window_id: Option<RuntimeWindowId>,
        action: QuickSwitcherAction,
    },
    OpenTabsSearch {
        window_id: Option<RuntimeWindowId>,
        action: OpenTabsSearchAction,
    },
    KeybindHelp {
        window_id: Option<RuntimeWindowId>,
        action: KeybindCheatSheetAction,
    },
    QuickSwitcherArchivesLoaded {
        request_gen: u64,
        entries: Vec<crate::agent_bridge::AgentArchiveEntry>,
    },
    OpenTabsSearchColdHitsLoaded {
        request_gen: u64,
        hits: Vec<scry_core::OpenTabSearchHit>,
    },
    OpenMediaLightbox {
        window_id: Option<RuntimeWindowId>,
        request: MediaLightboxRequest,
    },
    MediaLightbox {
        window_id: Option<RuntimeWindowId>,
        action: MediaLightboxAction,
    },
    SaveMediaExport(SavedMediaExportRequest),
    SavedMediaAsPicked {
        export_id: u64,
        path: Option<PathBuf>,
    },
    SavedMediaExportFinished {
        tab_id: Option<TabId>,
        from_lightbox: bool,
        lightbox_save_gen: u64,
        result: Result<PathBuf, String>,
    },
    MediaLightboxOriginalLoaded {
        request_gen: u64,
        slide_index: usize,
        result: Result<(MediaKey, Option<Vec<u8>>), String>,
    },
    CloseSettingsWindow,
    SettingsWindowResized {
        width: f32,
        height: f32,
    },
    Settings(SettingsEvent),
    PluginMessage(RouterMessage),
    PluginEvent {
        plugin_id: String,
        window_id: Option<RuntimeWindowId>,
        event: PluginEvent<PluginRoute>,
    },
    HeaderAction {
        window_id: Option<RuntimeWindowId>,
        action: RouterHeaderAction,
    },
    SelectTab {
        window_id: Option<RuntimeWindowId>,
        tab_id: TabId,
    },
    ModifyTab {
        window_id: RuntimeWindowId,
        op: TabModifyOp<PluginRoute>,
    },
    CloseTab(TabId),
    /// Toggles the persisted `WatchedTab` desktop notification subscription on `TabId`.
    ToggleWatchTab(TabId),
    /// Closes multiple tabs (e.g. a `TabSelection` batch close).
    CloseTabs(Vec<TabId>),
    CloseChildTabs(TabId),
    CloseSubtreeDeadTabs(TabId),
    CloseWindowDeadTabs(RuntimeWindowId),
    MoveSubtree {
        tab_id: TabId,
        target_window: RuntimeWindowId,
        pos: SubtreeDropPos,
    },
    /// Moves multiple selected subtrees together in visible order.
    MoveSubtrees {
        tab_ids: Vec<TabId>,
        target_window: RuntimeWindowId,
        pos: SubtreeDropPos,
    },
    MoveTabToNewWindow(TabId),
    /// Moves multiple selected subtrees together into one new window.
    MoveTabsToNewWindow(Vec<TabId>),
    ReopenClosedEntry {
        window_id: Option<RuntimeWindowId>,
        index: usize,
    },
    PruneClosedHistory {
        window_id: Option<RuntimeWindowId>,
        op: HistoryPruneOp,
    },
    ToggleHistoryPopover(RuntimeWindowId),
    CloseHistoryPopover(RuntimeWindowId),
    StartTabRename {
        window_id: RuntimeWindowId,
        tab_id: TabId,
    },
    SetTabRenameTitle {
        window_id: RuntimeWindowId,
        title: String,
    },
    CommitTabRename {
        window_id: RuntimeWindowId,
    },
    CancelTabRename {
        window_id: RuntimeWindowId,
    },
    SetFolderOverviewScroll {
        container_id: TabId,
        is_private: bool,
        offset_y: f32,
    },
    FocusWindow(RuntimeWindowId),
    /// Updates OS window focus state for desktop notification suppression on the active tab.
    SetOsWindowFocused {
        window_id: RuntimeWindowId,
        focused: bool,
    },
    CloseWindow(RuntimeWindowId),
    /// Hides the browser windows into the host OS `SystemTray` while keeping background polling,
    /// `WatchedTab` alerts, `PrivateTab`s in RAM, and single-instance IPC active.
    HideToTray,
    /// Restores browser windows from the host OS `SystemTray`.
    RestoreFromTray,
    /// Dispatches a host OS `SystemTray` menu/click event (`ToggleVisibility`, `OpenSettings`,
    /// `QuitApplication`) through `ShellCore`'s canonical tray state machine.
    SystemTrayEvent(crate::system_tray::SystemTrayEvent),
    /// Explicitly terminates the application: persists non-private session, purges all private
    /// tabs/windows/media/cookies, and emits `HostEffects::quit_application = true`.
    QuitApplication,
    ResizeWindow {
        window_id: RuntimeWindowId,
        width: f32,
        height: f32,
        content_width: f32,
        content_height: f32,
    },
    SetSidebarWidth {
        window_id: RuntimeWindowId,
        width: f32,
    },
    ResetSidebarWidth {
        window_id: RuntimeWindowId,
    },
    SetSidebarVisible {
        window_id: RuntimeWindowId,
        visible: bool,
    },
    FileDropped {
        window_id: RuntimeWindowId,
        path: PathBuf,
    },
    SearchQueryChanged {
        window_id: RuntimeWindowId,
        query: String,
    },
    SearchStep {
        window_id: Option<RuntimeWindowId>,
        forward: bool,
    },
    SearchToggleHighlight {
        window_id: RuntimeWindowId,
    },
    SearchClose {
        window_id: RuntimeWindowId,
    },
    PanelAction {
        plugin_id: String,
        action: PluginPanelAction,
    },
    PanelUi {
        panel_id: LogicalPanelId,
        action: LogicalPanelUiAction,
    },
    UnifiedFeedStreamAction {
        container_id: TabId,
        action_id: String,
    },
    SetContainerViewMode {
        container_id: TabId,
        mode: ContainerViewMode,
    },
    CaptureTabScreenshot {
        tab_id: TabId,
        scope: ScreenshotCaptureScope,
    },
    SaveTabScreenshotAs {
        tab_id: TabId,
    },
    SaveScreenshotAsPicked {
        tab_id: TabId,
        path: Option<PathBuf>,
    },
    DismissTabScreenshotStatus(TabId),
    ToggleUnifiedFeedCardSelection {
        container_id: TabId,
        item_key: u64,
    },
    ClearUnifiedFeedSelection {
        container_id: TabId,
    },
    ToggleUnifiedFeedSelectedOnly {
        container_id: TabId,
    },
    SetUnifiedFeedFilterQuery {
        container_id: TabId,
        query: String,
    },
    ToggleUnifiedFeedFilterStub {
        container_id: TabId,
        item_key: u64,
    },
    ContextSidebar {
        window_id: Option<RuntimeWindowId>,
        action: scry_core::ContextSidebarAction,
    },
}


/// Recorded desktop notification emitted for a non-private tab's `TabBadge` activity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopNotificationRecord {
    pub tab_id: TabId,
    pub title: String,
    pub body: String,
    pub icon_path: Option<std::path::PathBuf>,
}

/// Toolkit-independent browser shell state machine owning `ShellWorkspace`, `SettingsController`,
/// `RuntimeRouter` (or a frontend `ViewRouter`), `MediaStore`, `ScreenshotWorkerPool`, per-window
/// chrome, logical `DockablePanel`s, per-tab `TabSearchState`, and `UnifiedFeed` virtual streams.
/// Internal per-tab toast record owned by [`ShellCore`].
#[derive(Debug, Clone)]
pub(super) struct TabToastEntry {
    pub toast: scry_core::TabToast,
    pub expires_at: Option<Instant>,
    pub seq: u64,
}

pub struct ShellCore<R = RuntimeRouter> {
    capabilities: HostCapabilities,
    custom_container_plugins: Option<HashSet<String>>,
    settings: SettingsController,
    router: R,
    workspace: ShellWorkspace,
    os_focused_window: Option<RuntimeWindowId>,
    tray: tray::TrayVisibilityState,
    media: MediaStore,
    screenshot_pool: ScreenshotWorkerPool,
    chrome: HashMap<RuntimeWindowId, RuntimeWindowChrome>,
    sidebar_widths: HashMap<RuntimeWindowId, f32>,
    context_sidebars: HashMap<RuntimeWindowId, ContextSidebarWindowState>,
    dockable_panels: HashMap<LogicalPanelId, LogicalPanelState>,
    search_states: HashMap<TabId, TabSearchState>,
    unified_feeds: PluginTabStore<VirtualStream<u8>>,
    unified_feed_filters: PluginTabStore<(String, crate::text_matcher::CompiledTextMatcher)>,
    folder_overview_scrolls: PluginTabStore<f32>,
    archive_explorer: ArchiveExplorerState,
    bookmarks: scry_core::BookmarkStore,
    visit_history: scry_core::VisitHistoryStore,
    quick_switcher: QuickSwitcherState,
    open_tabs_search: OpenTabsSearchState,
    hint_mode: scry_core::HintModeState,
    keybind_help: KeybindCheatSheetState,
    media_lightbox: MediaLightboxState,
    active_modal: ActiveModal,
    next_saved_media_export_id: u64,
    pending_saved_media_exports: HashMap<u64, SavedMediaExportRequest>,
    plugin_merged_containers: HashMap<TabId, (String, Vec<(TabId, PluginRoute)>)>,
    syncing_container_inputs: bool,
    next_screenshot_seq: u64,
    latest_clipboard_screenshot_seq: u64,
    latest_toast_screenshot_seq: HashMap<TabId, u64>,
    private_screenshot_epoch: Arc<AtomicU64>,
    clipboard_holds_private_screenshot: bool,
    tab_toasts: HashMap<TabId, TabToastEntry>,
    staged_save_screenshot_path: Option<PathBuf>,
    current_modifiers: KeyModifiers,
    key_seq_state: KeySequenceState,
    count_prefix: scry_core::CountPrefix,
    sandbox_clipboard: Option<ClipboardPayload>,
    recorded_external_urls: Vec<String>,
    recorded_external_media: Vec<String>,
    recorded_notifications: Vec<DesktopNotificationRecord>,
    empty_chrome: RuntimeWindowChrome,
    settle_capture: bool,
    queued_effects: HostEffects,
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    /// Boots a new [`ShellCore`] from `boot`, restoring saved session JSON (when non-private and
    /// `initial_tree` is `None`), initializing all registered plugins, and reconciling the initial
    /// workspace topology.
    pub fn boot(boot: ShellBoot<R>) -> (Self, HostEffects) {
        let settings = SettingsController::load(boot.profile);
        let default_geom = WindowGeometry {
            width: settings.window_width.max(480.0),
            height: settings.window_height.max(360.0),
            sidebar_visible: true,
        };
        let mut router = boot.router;
        let is_standalone = settings.profile().is_standalone;

        let (workspace, init_ws_fx) = if let Some(tree) = boot.initial_tree {
            ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, default_geom)
        } else if boot.private_window {
            let mut tree = TabTree::new_private_window();
            tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, default_geom)
        } else if let Some(saved_ws) = settings.read_session_json().and_then(|json| {
            if let Ok((mut ws, fx)) =
                ShellWorkspace::from_session_json(&json, RuntimeWindowId::unique)
            {
                if ws.len() == 1
                    && let Some(pid) = ws.primary_id()
                {
                    let _ = ws.set_window_geometry(
                        pid,
                        WindowGeometry {
                            width: default_geom.width,
                            height: default_geom.height,
                            sidebar_visible: ws
                                .window(pid)
                                .map(|w| w.geometry.sidebar_visible)
                                .unwrap_or(true),
                        },
                    );
                }
                return Some((ws, fx));
            }
            let tree: TabTree<PluginRoute> = serde_json::from_str(&json).ok()?;
            Some(ShellWorkspace::from_single_tree(
                RuntimeWindowId::unique(),
                tree,
                default_geom,
            ))
        }) {
            saved_ws
        } else {
            let tree = router.as_mut().default_tree(is_standalone);
            ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, default_geom)
        };

        let mut chrome = HashMap::new();
        let mut sidebar_widths = HashMap::new();
        for &wid in workspace.window_ids() {
            if let Some(win) = workspace.window(wid) {
                chrome.insert(wid, RuntimeWindowChrome::for_tree(win.tab_tree()));
                sidebar_widths.insert(wid, settings.sidebar_width);
            }
        }

        router
            .as_mut()
            .set_cli_proxy_override(boot.cli_proxy_override);
        let init_tasks = router.as_mut().init_all(settings.profile(), &settings);
        let media = MediaStore::new();
        media.set_residency_config(settings.media_residency_config());
        let bookmarks =
            quick_switcher::load_bookmarks_from_disk(&settings.profile().bookmarks_file_path());
        let visit_history = quick_switcher::load_visit_history_from_disk(
            &settings.profile().visit_history_file_path(),
        );
        let mut core = Self {
            capabilities: boot.capabilities,
            custom_container_plugins: boot.custom_container_plugins,
            settings,
            router,
            workspace,
            os_focused_window: None,
            tray: tray::TrayVisibilityState::default(),
            media,
            screenshot_pool: ScreenshotWorkerPool::new_lazy(screenshot_worker_concurrency()),
            chrome,
            sidebar_widths,
            context_sidebars: HashMap::new(),
            dockable_panels: HashMap::new(),
            search_states: HashMap::new(),
            unified_feeds: PluginTabStore::new(),
            unified_feed_filters: PluginTabStore::new(),
            folder_overview_scrolls: PluginTabStore::new(),
            plugin_merged_containers: HashMap::new(),
            syncing_container_inputs: false,
            next_screenshot_seq: 1,
            latest_clipboard_screenshot_seq: 0,
            latest_toast_screenshot_seq: HashMap::new(),
            private_screenshot_epoch: Arc::new(AtomicU64::new(1)),
            clipboard_holds_private_screenshot: false,
            tab_toasts: HashMap::new(),
            staged_save_screenshot_path: None,
            current_modifiers: KeyModifiers::default(),
            key_seq_state: KeySequenceState::default(),
            count_prefix: scry_core::CountPrefix::default(),
            sandbox_clipboard: None,
            recorded_external_urls: Vec::new(),
            recorded_external_media: Vec::new(),
            recorded_notifications: Vec::new(),
            empty_chrome: RuntimeWindowChrome::default(),
            archive_explorer: ArchiveExplorerState::default(),
            bookmarks,
            visit_history,
            quick_switcher: QuickSwitcherState::default(),
            open_tabs_search: OpenTabsSearchState::default(),
            hint_mode: scry_core::HintModeState::default(),
            keybind_help: KeybindCheatSheetState::default(),
            media_lightbox: MediaLightboxState::default(),
            active_modal: ActiveModal::None,
            next_saved_media_export_id: 0,
            pending_saved_media_exports: HashMap::new(),
            settle_capture: false,
            queued_effects: HostEffects::none(),
        };

        let mut effects = HostEffects::none();
        core.settings
            .sync_cookie_import_sources_to_host(&core.router);
        effects.plugin_tasks.extend(init_tasks);
        effects.merge(core.commit_workspace_effects(init_ws_fx));
        (core, effects)
    }

    /// Creates an isolated sandboxed [`ShellCore`] backed by a fresh [`TestSandbox`], enabling
    /// settle-capture mode and queuing initial boot tasks so [`ShellCore::settle`] drains them
    /// cleanly in headless tests.
    pub fn sandboxed(test_name: &str, router: R) -> (TestSandbox, Self) {
        Self::sandboxed_with_capabilities(test_name, router, HostCapabilities::desktop())
    }

    /// Creates an isolated sandboxed [`ShellCore`] with custom [`HostCapabilities`].
    pub fn sandboxed_with_capabilities(
        test_name: &str,
        router: R,
        capabilities: HostCapabilities,
    ) -> (TestSandbox, Self) {
        let sandbox = TestSandbox::new(test_name);
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let (mut core, boot_fx) =
            Self::boot(ShellBoot::new(profile, router).with_capabilities(capabilities));
        core.settle_capture = true;
        core.queued_effects.merge(boot_fx);
        (sandbox, core)
    }

    pub fn settle_capture(&self) -> bool {
        self.settle_capture
    }

    /// Enables or disables buffering of async/callback effects for [`ShellCore::settle`].
    /// Live GUI hosts keep this `false` (the default on [`ShellCore::boot`]) so [`ShellCore::dispatch`]
    /// returns full [`HostEffects`] directly with zero internal buffering.
    pub fn set_settle_capture(&mut self, enabled: bool) {
        self.settle_capture = enabled;
        if !enabled {
            self.queued_effects = HostEffects::none();
        }
    }

    pub fn recorded_notifications(&self) -> &[DesktopNotificationRecord] {
        &self.recorded_notifications
    }

    pub fn os_focused_window(&self) -> Option<RuntimeWindowId> {
        self.os_focused_window
    }

    pub fn archive_explorer(&self) -> &ArchiveExplorerState {
        &self.archive_explorer
    }

    pub fn archive_explorer_mut(&mut self) -> &mut ArchiveExplorerState {
        &mut self.archive_explorer
    }

    pub fn capabilities(&self) -> HostCapabilities {
        self.capabilities
    }

    pub fn set_capabilities(&mut self, capabilities: HostCapabilities) -> HostEffects {
        self.capabilities = capabilities;
        let mut fx = HostEffects::none();
        if !self.can_detach_panels() {
            for (id, st) in &mut self.dockable_panels {
                if st.is_detached {
                    st.is_detached = false;
                    if st.is_open {
                        fx.closed_auxiliary_panels.push(id.clone());
                    }
                }
            }
            self.sync_plugins_open_panels();
        }
        if !self.can_open_settings_window() && self.settings.is_window_open() {
            let sec = self.settings.window_section().to_string();
            self.settings.mark_window_closed();
            fx.close_settings_window = true;
            fx.merge(self.open_settings_tab_internal(None, Some(&sec)));
        }
        if self.settle_capture {
            self.buffer_settle_effects(&mut fx);
        }
        fx
    }


    pub fn settings(&self) -> &SettingsController {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut SettingsController {
        &mut self.settings
    }

    pub fn router(&self) -> &R {
        &self.router
    }

    pub fn router_mut(&mut self) -> &mut R {
        &mut self.router
    }

    pub fn router_mut_and_workspace(&mut self) -> (&mut R, &ShellWorkspace) {
        (&mut self.router, &self.workspace)
    }

    pub fn workspace(&self) -> &ShellWorkspace {
        &self.workspace
    }

    pub fn workspace_mut(&mut self) -> &mut ShellWorkspace {
        &mut self.workspace
    }

    /// Currently active exclusive full-window modal overlay, if any.
    pub fn active_modal(&self) -> ActiveModal {
        self.active_modal
    }

    /// Closes whichever exclusive full-window modal (`QuickSwitcher` or `MediaLightbox`) is active.
    pub(super) fn close_active_modal_internal(&mut self) -> HostEffects {
        match self.active_modal {
            ActiveModal::None => HostEffects::none(),
            ActiveModal::QuickSwitcher(_) => self.close_quick_switcher_internal(),
            ActiveModal::OpenTabsSearch(_) => self.close_open_tabs_search_internal(),
            ActiveModal::MediaLightbox(_) => self.close_media_lightbox_internal(),
            ActiveModal::KeybindHelp(_) => self.close_keybind_help_internal(),
            ActiveModal::HintMode(_) => self.close_hint_mode_internal(),
        }
    }

    /// Closes the active full-window modal if it belongs to `wid`.
    pub(super) fn close_active_modal_for_window(&mut self, wid: RuntimeWindowId) -> HostEffects {
        if self.active_modal.window_id() == Some(wid) {
            self.close_active_modal_internal()
        } else {
            HostEffects::none()
        }
    }

    pub fn media_store(&self) -> &MediaStore {
        &self.media
    }

    pub fn media_store_mut(&mut self) -> &mut MediaStore {
        &mut self.media
    }

    pub fn sandbox_clipboard(&self) -> Option<&ClipboardPayload> {
        self.sandbox_clipboard.as_ref()
    }

    pub fn set_sandbox_clipboard(&mut self, payload: Option<ClipboardPayload>) {
        self.sandbox_clipboard = payload;
    }

    pub fn read_internal_clipboard(&self, kind: ClipboardReadKind) -> ClipboardReadData {
        self.read_sandbox_clipboard(kind)
    }

    pub fn merge_fallback_clipboard_read(
        &self,
        kind: ClipboardReadKind,
        os_data: ClipboardReadData,
    ) -> ClipboardReadData {
        if !self.capabilities.image_clipboard
            && os_data.text.is_none()
            && os_data.image_png.is_none()
            && matches!(kind, ClipboardReadKind::Image | ClipboardReadKind::TextOrImage)
        {
            return self.read_sandbox_clipboard(ClipboardReadKind::Image);
        }
        os_data
    }

    pub fn recorded_external_urls(&self) -> &[String] {
        &self.recorded_external_urls
    }

    pub fn external_launches(&self) -> &[ExternalLaunchRecord] {
        self.settings.external_launches()
    }

    pub fn set_sandbox_browser_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.settings.set_sandbox_browser_dirs(dirs);
        self.settings
            .sync_cookie_import_sources_to_host(&self.router);
    }

    pub fn set_sandbox_path_dirs(&mut self, dirs: Option<Vec<PathBuf>>) {
        self.settings.set_sandbox_path_dirs(dirs);
    }

    pub fn recorded_external_media(&self) -> &[String] {
        &self.recorded_external_media
    }

    pub fn external_media_player(&self) -> crate::player::ExternalMediaPlayer {
        crate::player::ExternalMediaPlayer::from_settings(self.settings.shell_settings())
            .with_proxy_policy(self.effective_global_proxy_policy())
    }

    /// Returns the ephemeral process-level CLI `--proxy` override, if any.
    pub fn cli_proxy_override(&self) -> Option<&scry_core::ProxyPolicy> {
        self.router.as_ref().cli_proxy_override()
    }

    /// Sets or clears the ephemeral CLI `--proxy` override without mutating persisted
    /// [`scry_core::ShellSettings`], immediately broadcasting each plugin's effective
    /// [`scry_core::ProxyPolicy`].
    pub fn set_cli_proxy_override(&mut self, policy: Option<scry_core::ProxyPolicy>) {
        self.router.as_mut().set_cli_proxy_override(policy);
        self.broadcast_proxy_policies();
    }

    /// Returns the effective global [`scry_core::ProxyPolicy`] (`cli_proxy_override` if set,
    /// otherwise `ShellSettings.network_proxy.global`).
    pub fn effective_global_proxy_policy(&self) -> scry_core::ProxyPolicy {
        self.router
            .as_ref()
            .cli_proxy_override()
            .cloned()
            .unwrap_or_else(|| self.settings.shell_settings().network_proxy.global.clone())
    }

    /// Returns the effective [`scry_core::ProxyPolicy`] for `plugin_id` (per-plugin override if
    /// set, else `cli_proxy_override` if set, else `ShellSettings.network_proxy.global`).
    pub fn effective_proxy_policy_for_plugin(&self, plugin_id: &str) -> scry_core::ProxyPolicy {
        self.settings
            .shell_settings()
            .network_proxy
            .effective_for_plugin(plugin_id, self.router.as_ref().cli_proxy_override())
            .clone()
    }

    /// Broadcasts the effective [`scry_core::ProxyPolicy`] to every registered plugin.
    pub fn broadcast_proxy_policies(&mut self) {
        let cli_override = self.router.as_ref().cli_proxy_override().cloned();
        self.router.as_mut().broadcast_proxy_policies(
            &self.settings.shell_settings().network_proxy,
            cli_override.as_ref(),
        );
    }


    /// Reloads `shell.json` from the active profile I/O store and applies all registered plugins'
    /// legacy shared keybind migrations onto the refreshed settings.
    pub fn reload_settings_from_io(&mut self) {
        self.settings = self.settings.reload_from_io();
        self.router.as_mut().recompile_plugin_keybinds(&self.settings);
        self.router.as_mut().sync_shell_settings(&self.settings);
        self.settings
            .sync_cookie_import_sources_to_host(&self.router);
    }


    pub fn window_chrome(&self, wid: RuntimeWindowId) -> &RuntimeWindowChrome {
        self.chrome.get(&wid).unwrap_or(&self.empty_chrome)
    }

    pub fn window_chrome_mut(&mut self, wid: RuntimeWindowId) -> &mut RuntimeWindowChrome {
        self.chrome.entry(wid).or_default()
    }

    pub fn sidebar_width(&self, wid: RuntimeWindowId) -> f32 {
        self.sidebar_widths
            .get(&wid)
            .copied()
            .unwrap_or(self.settings.sidebar_width)
    }

    /// Updates a window's live sidebar width without writing settings to disk (used during drag)
    /// and notifies plugins of the resulting content viewport width change.
    pub fn set_sidebar_width_live(&mut self, window_id: RuntimeWindowId, width: f32) -> HostEffects {
        self.apply_sidebar_width(window_id, width, false)
    }

    pub(super) fn apply_sidebar_width(
        &mut self,
        window_id: RuntimeWindowId,
        width: f32,
        persist: bool,
    ) -> HostEffects {
        let clamped = width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        if self.workspace.contains_window(window_id) {
            self.sidebar_widths.insert(window_id, clamped);
            self.settings.set_sidebar_width(clamped, persist);
            return self.notify_window_content_resized(window_id);
        }
        HostEffects::none()
    }

    /// Computes the content-pane `(width, height)` for `window_id` given outer window dimensions,
    /// accounting for sidebar visibility and toolkit chrome insets declared in [`HostCapabilities`].
    pub fn compute_content_pane_size(
        &self,
        window_id: RuntimeWindowId,
        window_width: f32,
        window_height: f32,
    ) -> (f32, f32) {
        let sidebar_vis = self
            .workspace
            .window(window_id)
            .is_none_or(|w| w.geometry.sidebar_visible);
        let sidebar_w = if sidebar_vis {
            self.sidebar_width(window_id) + self.capabilities.sidebar_divider_width
        } else {
            0.0
        };
        let context_sidebar_w = self.project_context_sidebar(window_id).total_width();
        let content_width = (window_width - sidebar_w - context_sidebar_w).max(MIN_CONTENT_WIDTH);
        let content_height =
            (window_height - self.capabilities.chrome_overhead_height).max(MIN_CONTENT_HEIGHT);
        (content_width, content_height)
    }

    pub(super) fn notify_window_content_resized(
        &mut self,
        window_id: RuntimeWindowId,
    ) -> HostEffects {
        let Some(win) = self.workspace.window(window_id) else {
            return HostEffects::none();
        };
        let geom = win.geometry;
        let (content_width, content_height) =
            self.compute_content_pane_size(window_id, geom.width, geom.height);
        self.notify_content_resized(window_id, content_width, content_height)
    }

    fn notify_content_resized(
        &mut self,
        window_id: RuntimeWindowId,
        content_width: f32,
        content_height: f32,
    ) -> HostEffects {
        for (_, feed_stream) in self.unified_feeds.iter_live_mut() {
            feed_stream.set_viewport_size(content_width, content_height);
        }
        let active_tab = self
            .workspace
            .window(window_id)
            .and_then(|w| w.active_tab_id());
        let ctx = self.make_plugin_update_ctx(Some(window_id));
        let steps = self.router.as_mut().notify_window_resized_detailed(
            &self.workspace,
            active_tab,
            content_width,
            content_height,
            ctx,
            &mut self.media,
        );
        let mut fx = HostEffects::none();
        for step in steps {
            if let Some(ev) = step.event {
                fx.view_events.push(ViewLifecycleStep::PluginEvent {
                    plugin_id: step.plugin_id.clone(),
                    ctx: step.ctx,
                    event: ev,
                    tab_reset: step.tab_reset,
                    scroll_intents: step.outcome.scroll_intents.clone(),
                });
            }
            fx.merge(self.apply_plugin_outcome_internal(Some(&step.plugin_id), step.outcome));
        }
        fx
    }

    pub fn search_state(&self, tab_id: TabId) -> Option<&TabSearchState> {
        self.search_states.get(&tab_id)
    }

    pub fn search_states(&self) -> &HashMap<TabId, TabSearchState> {
        &self.search_states
    }

    pub fn search_states_mut(&mut self) -> &mut HashMap<TabId, TabSearchState> {
        &mut self.search_states
    }


    pub fn current_modifiers(&self) -> KeyModifiers {
        self.current_modifiers
    }

    pub fn set_modifiers(&mut self, modifiers: KeyModifiers) {
        self.current_modifiers = modifiers;
    }

    pub fn apply_settings_with<T>(
        &mut self,
        f: impl FnOnce(&mut SettingsController, &mut R) -> T,
    ) -> T {
        f(&mut self.settings, &mut self.router)
    }

    pub fn has_pending_key_sequence(&self) -> bool {
        self.settings.has_pending_key_sequence()
            || !self.key_seq_state.pending.is_empty()
            || !self.count_prefix.is_empty()
    }

    pub fn pending_count_prefix(&self) -> Option<u32> {
        self.count_prefix.value()
    }

    pub fn clear_all_key_sequences(&mut self) {
        self.settings.clear_key_sequence();
        self.key_seq_state.clear();
        self.count_prefix.clear();
    }


    /// resulting declarative [`HostEffects`]. When `settle_capture` is enabled
    /// ([`ShellCore::sandboxed`] / [`ShellCore::set_settle_capture`]), async tasks and host
    /// callbacks are buffered for [`ShellCore::settle`]; otherwise full [`HostEffects`] are
    /// returned directly to the live GUI host without buffering.
    pub fn dispatch(&mut self, action: ShellAction) -> HostEffects {
        let mut fx = self.dispatch_inner(action);
        if self.settle_capture {
            self.buffer_settle_effects(&mut fx);
        }
        fx
    }

    pub(super) fn buffer_settle_effects(&mut self, out: &mut HostEffects) {
        self.queued_effects
            .plugin_tasks
            .extend(std::mem::take(&mut out.plugin_tasks));
        self.queued_effects
            .shell_tasks
            .extend(std::mem::take(&mut out.shell_tasks));
        self.queued_effects
            .clipboard_reads
            .extend(std::mem::take(&mut out.clipboard_reads));
        self.queued_effects
            .settings_clipboard_reads
            .extend(std::mem::take(&mut out.settings_clipboard_reads));
        self.queued_effects
            .file_dialogs
            .extend(std::mem::take(&mut out.file_dialogs));
        self.queued_effects
            .settings_pickers
            .extend(std::mem::take(&mut out.settings_pickers));
        self.queued_effects
            .screenshot_requests
            .extend(std::mem::take(&mut out.screenshot_requests));
    }

    /// Drains all queued `PluginTask`s (both immediate messages and async futures),
    /// `SettingsAsyncFuture`s, and headless clipboard/file-dialog/screenshot callbacks until
    /// quiescent, returning the aggregated non-task [`HostEffects`].
    pub async fn settle(&mut self) -> HostEffects {
        let mut total = HostEffects::none();
        loop {
            let pending = std::mem::take(&mut self.queued_effects);
            let (ready_msgs, plugin_futs) = pending.plugin_tasks.into_parts();
            let shell_futs = pending.shell_tasks;
            let clip_reads = pending.clipboard_reads;
            let settings_clip_reads = pending.settings_clipboard_reads;
            let file_dialogs = pending.file_dialogs;
            let settings_pickers = pending.settings_pickers;
            let screenshots = pending.screenshot_requests;

            total.clipboard_writes.extend(pending.clipboard_writes);
            total.view_events.extend(pending.view_events);
            total.opened_windows.extend(pending.opened_windows);
            total.closed_windows.extend(pending.closed_windows);
            if pending.focused_window.is_some() {
                total.focused_window = pending.focused_window;
            }
            if pending.matched_existing_tab.is_some() {
                total.matched_existing_tab = pending.matched_existing_tab;
            }
            if pending.open_settings_window.is_some() {
                total.open_settings_window = pending.open_settings_window;
            }
            if pending.close_settings_window {
                total.close_settings_window = true;
            }
            total
                .opened_auxiliary_panels
                .extend(pending.opened_auxiliary_panels);
            total
                .closed_auxiliary_panels
                .extend(pending.closed_auxiliary_panels);
            total.focus_requests.extend(pending.focus_requests);
            total.scroll_intents.extend(pending.scroll_intents);
            total
                .unified_feed_scroll_ops
                .extend(pending.unified_feed_scroll_ops);
            total.archive_scroll_ops.extend(pending.archive_scroll_ops);
            total
                .purged_private_media_keys
                .extend(pending.purged_private_media_keys);
            if pending.clear_private_clipboard {
                total.clear_private_clipboard = true;
            }
            total
                .launched_external_urls
                .extend(pending.launched_external_urls);
            if pending.session_saved {
                total.session_saved = true;
            }
            if pending.key_consumed {
                total.key_consumed = true;
            }

            let has_work = !ready_msgs.is_empty()
                || !plugin_futs.is_empty()
                || !shell_futs.is_empty()
                || !clip_reads.is_empty()
                || !settings_clip_reads.is_empty()
                || !file_dialogs.is_empty()
                || !settings_pickers.is_empty()
                || !screenshots.is_empty();
            if !has_work {
                break;
            }

            for msg in ready_msgs {
                let step_fx = self.dispatch_inner(ShellAction::PluginMessage(msg));
                self.queued_effects.merge(step_fx);
            }

            if !clip_reads.is_empty()
                || !settings_clip_reads.is_empty()
                || !file_dialogs.is_empty()
                || !settings_pickers.is_empty()
                || !screenshots.is_empty()
            {
                struct HeadlessSettleAdapter {
                    actions: Vec<ShellAction>,
                }
                impl crate::host_effects::HostEffectAdapter for HeadlessSettleAdapter {
                    fn read_os_clipboard(
                        &mut self,
                        _kind: ClipboardReadKind,
                        fallback_image: Option<ClipboardReadData>,
                        on_done: Box<dyn FnOnce(ClipboardReadData) -> ShellAction + Send>,
                    ) {
                        self.actions
                            .push(on_done(fallback_image.unwrap_or_default()));
                    }

                    fn run_os_file_dialog(
                        &mut self,
                        _spec: crate::settings_spec::FileDialogSpec,
                        on_picked: Box<dyn FnOnce(Option<PathBuf>) -> ShellAction + Send>,
                    ) {
                        self.actions.push(on_picked(None));
                    }

                    fn resolve_screenshot_renderer(
                        &mut self,
                        _plugin_id: &str,
                    ) -> Result<Option<crate::host_effects::ScreenshotRenderJob>, String> {
                        Err(
                            "Screenshot rasterizer not available on headless ShellCore"
                                .to_string(),
                        )
                    }

                    fn enqueue_immediate_action(&mut self, action: ShellAction) {
                        self.actions.push(action);
                    }
                }

                let mut policy = self.host_effect_policy();
                policy.is_sandboxed = true;
                let mut adapter = HeadlessSettleAdapter {
                    actions: Vec::new(),
                };
                crate::host_effects::HostEffectExecutor::execute_runtime_batch(
                    &policy,
                    crate::host_effects::RuntimeEffectBatch {
                        clipboard_reads: clip_reads,
                        settings_clipboard_reads: settings_clip_reads,
                        file_dialogs,
                        settings_pickers,
                        screenshot_requests: screenshots,
                    },
                    &mut adapter,
                );
                for action in adapter.actions {
                    let step_fx = self.dispatch_inner(action);
                    self.queued_effects.merge(step_fx);
                }
            }

            for fut in plugin_futs {
                let msg = fut.await;
                let step_fx = self.dispatch_inner(ShellAction::PluginMessage(msg));
                self.queued_effects.merge(step_fx);
            }
            for fut in shell_futs {
                let act = fut.await;
                let step_fx = self.dispatch_inner(act);
                self.queued_effects.merge(step_fx);
            }
        }
        total
    }

    /// Builds the toolkit-free [`crate::HostEffectPolicyInput`] snapshot used by
    /// [`crate::HostEffectExecutor`] across `BrowserShell` adapters and headless tests.
    pub fn host_effect_policy(&self) -> crate::host_effects::HostEffectPolicyInput<'_> {
        crate::host_effects::HostEffectPolicyInput {
            is_sandboxed: self.settings.profile().is_sandboxed,
            capabilities: self.capabilities,
            screenshot_pool: &self.screenshot_pool,
            private_bytes: self.media.private_bytes(),
            internal_text_clipboard: self.read_internal_clipboard(ClipboardReadKind::Text),
            internal_image_clipboard: self.read_internal_clipboard(ClipboardReadKind::Image),
        }
    }

    /// Builds [`crate::HostEffectPolicyInput`] lazily for `batch`, avoiding expensive RGBA→PNG
    /// re-encoding of cached internal clipboard screenshots on batches that do not read images.
    pub fn host_effect_policy_for_batch(
        &self,
        batch: &crate::host_effects::RuntimeEffectBatch,
    ) -> crate::host_effects::HostEffectPolicyInput<'_> {
        let needs_internal = self.settings.profile().is_sandboxed || !self.capabilities.image_clipboard;
        let internal_text_clipboard = if needs_internal && batch.has_clipboard_reads() {
            self.read_internal_clipboard(ClipboardReadKind::Text)
        } else {
            ClipboardReadData::default()
        };
        let internal_image_clipboard = if needs_internal && batch.has_image_clipboard_reads() {
            self.read_internal_clipboard(ClipboardReadKind::Image)
        } else {
            ClipboardReadData::default()
        };
        crate::host_effects::HostEffectPolicyInput {
            is_sandboxed: self.settings.profile().is_sandboxed,
            capabilities: self.capabilities,
            screenshot_pool: &self.screenshot_pool,
            private_bytes: self.media.private_bytes(),
            internal_text_clipboard,
            internal_image_clipboard,
        }
    }

    // --- Internal Implementation ---

    pub(super) fn can_open_settings_window(&self) -> bool {
        self.capabilities.multi_window && self.capabilities.detached_auxiliary_windows
    }

    pub(super) fn can_detach_panels(&self) -> bool {
        self.capabilities.multi_window && self.capabilities.detached_auxiliary_windows
    }

    pub(super) fn dispatch_plugin_event_and_record(
        &mut self,
        plugin_id: &str,
        ctx: PluginUpdateContext,
        event: PluginEvent<PluginRoute>,
    ) -> HostEffects {
        let skip_cid = match &event {
            PluginEvent::ContainerActivated { container_id, .. }
            | PluginEvent::ContainerChildrenChanged { container_id, .. }
            | PluginEvent::ContainerInputsChanged { container_id, .. } => Some(*container_id),
            _ => None,
        };
        let (pout, tab_reset) = self.router.as_mut().dispatch_event_with_meta(
            &self.workspace,
            plugin_id,
            ctx,
            &mut self.media,
            event.clone(),
        );
        let mut fx = HostEffects::none();
        fx.view_events.push(ViewLifecycleStep::PluginEvent {
            plugin_id: plugin_id.to_string(),
            ctx,
            event,
            tab_reset,
            scroll_intents: pout.scroll_intents.clone(),
        });
        fx.merge(self.apply_plugin_outcome_with_skip(Some(plugin_id), pout, skip_cid));
        fx
    }

    fn dispatch_inner(&mut self, action: ShellAction) -> HostEffects {
        match action {
            ShellAction::Command { window_id, command } => {
                self.execute_shell_command_internal(window_id, command)
            }
            ShellAction::CloseOverlay {
                window_id,
                is_input_focused,
            } => {
                let eff_wid = resolve_target_window(&self.workspace, window_id);
                self.execute_close_overlay_internal(eff_wid, is_input_focused)
            }
            ShellAction::KeyPressed {
                window_id,
                input,
                is_input_focused,
            } => self.handle_key_pressed_internal(window_id, input, is_input_focused),
            ShellAction::SettingsWindowKeyPressed {
                input,
                is_input_focused,
            } => self.handle_settings_window_key_internal(input, is_input_focused),
            ShellAction::DetachedPanelKeyPressed {
                panel_id,
                input,
                is_input_focused,
            } => self.handle_detached_panel_key_internal(panel_id, input, is_input_focused),
            ShellAction::ModifiersChanged(mods) => {
                self.current_modifiers = mods;
                HostEffects::none()
            }
            ShellAction::MouseNav { window_id, forward } => {
                let mut fx = HostEffects::none();
                if let Some(wid) = window_id
                    && self.workspace.contains_window(wid)
                    && self.workspace.focused_id() != Some(wid)
                {
                    let ws_fx = self.workspace.focus_window(wid);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
                let eff_wid = resolve_target_window(&self.workspace, window_id);
                let ctx = self.make_plugin_update_ctx(eff_wid);
                let active_pid = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
                    .map(str::to_string);
                if let Some(ref pid) = active_pid
                    && let Some(pout) = self.router.as_mut().dispatch_input(
                        &self.workspace,
                        pid,
                        ctx,
                        &mut self.media,
                        PluginInputEvent::MouseNav { forward },
                    )
                {
                    fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                        plugin_id: pid.clone(),
                        ctx,
                        scroll_intents: pout.scroll_intents.clone(),
                    });
                    fx.merge(self.apply_plugin_outcome_internal(Some(pid), pout));
                    return fx;
                }
                if active_pid.is_none()
                    && let Some(cid) = self.active_unified_feed_container(eff_wid)
                {
                    let jump_action = if forward {
                        STREAM_ACTION_JUMP_FORWARD
                    } else {
                        STREAM_ACTION_JUMP_BACK
                    };
                    let jump_fx = self.handle_unified_feed_stream_action_internal(cid, jump_action);
                    if !jump_fx.unified_feed_scroll_ops.is_empty() {
                        fx.merge(jump_fx);
                        return fx;
                    }
                }
                if let Some(wid) = eff_wid
                    && let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let direction = if forward {
                        HistoryDirection::Forward
                    } else {
                        HistoryDirection::Back
                    };
                    fx.merge(self.step_tab_route_history(wid, active_id, direction));
                }
                fx
            }
            ShellAction::SubmitUrl { window_id, url } => {
                let Some(wid) = resolve_target_window(&self.workspace, window_id) else {
                    return HostEffects::none();
                };
                if let Some(u) = url {
                    self.chrome.entry(wid).or_default().sidebar_url_input = u;
                }
                self.submit_window_url_internal(wid)
            }
            ShellAction::SetUrlInput { window_id, text } => {
                if self.workspace.contains_window(window_id) {
                    self.chrome.entry(window_id).or_default().sidebar_url_input = text;
                }
                HostEffects::none()
            }
            ShellAction::ExternalOpen(req) => self.handle_external_open_internal(req),
            ShellAction::CrossUrl(req) => self.handle_cross_url_internal(req),
            ShellAction::OpenSettings { section } => {
                self.open_settings_internal(section.as_deref())
            }
            ShellAction::OpenSettingsTab { window_id, section } => {
                self.open_settings_tab_internal(window_id, section.as_deref())
            }
            ShellAction::OpenArchiveTab {
                window_id,
                plugin_filter,
            } => self.open_archive_tab_internal(window_id, plugin_filter),
            ShellAction::ArchiveExplorer { window_id, action } => {
                self.handle_archive_explorer_action(window_id, action)
            }
            ShellAction::ArchiveExplorerLoaded {
                request_gen,
                result,
            } => self.handle_archive_explorer_loaded(request_gen, result),
            ShellAction::ArchiveExplorerBodySearchLoaded {
                request_gen,
                result,
            } => self.handle_archive_explorer_body_search_loaded(request_gen, result),
            ShellAction::ArchiveExportPicked { url, format, path } => {
                self.handle_archive_export_picked(url, format, path)
            }
            ShellAction::ArchiveExportCompleted { result } => {
                self.handle_archive_export_completed(result)
            }
            ShellAction::ArchiveExplorerDeleted { result } => {
                self.handle_archive_explorer_deleted(result)
            }
            ShellAction::ArchiveExplorerRescanned { result } => {
                self.handle_archive_explorer_rescanned(result)
            }
            ShellAction::QuickSwitcher { window_id, action } => {
                self.handle_quick_switcher_action(window_id, action)
            }
            ShellAction::OpenTabsSearch { window_id, action } => {
                self.handle_open_tabs_search_action(window_id, action)
            }
            ShellAction::KeybindHelp { window_id, action } => {
                self.handle_keybind_help_action(window_id, action)
            }
            ShellAction::QuickSwitcherArchivesLoaded {
                request_gen,
                entries,
            } => self.handle_quick_switcher_archives_loaded(request_gen, entries),
            ShellAction::OpenTabsSearchColdHitsLoaded { request_gen, hits } => {
                self.handle_open_tabs_search_cold_hits_loaded(request_gen, hits)
            }
            ShellAction::OpenMediaLightbox { window_id, request } => {
                self.open_media_lightbox_internal(window_id, request)
            }
            ShellAction::MediaLightbox { window_id, action } => {
                self.handle_media_lightbox_action(window_id, action)
            }
            ShellAction::SaveMediaExport(req) => self.start_saved_media_export_internal(req),
            ShellAction::SavedMediaAsPicked { export_id, path } => {
                self.handle_saved_media_as_picked(export_id, path)
            }
            ShellAction::SavedMediaExportFinished {
                tab_id,
                from_lightbox,
                lightbox_save_gen,
                result,
            } => self.handle_saved_media_export_finished(
                tab_id,
                from_lightbox,
                lightbox_save_gen,
                result,
            ),
            ShellAction::MediaLightboxOriginalLoaded {
                request_gen,
                slide_index,
                result,
            } => self.handle_media_lightbox_original_loaded(request_gen, slide_index, result),
            ShellAction::CloseSettingsWindow => {
                self.settings.mark_window_closed();
                let mut fx = HostEffects::none();
                fx.close_settings_window = true;
                fx
            }
            ShellAction::SettingsWindowResized { width, height } => {
                self.settings.on_settings_window_resized(width, height);
                HostEffects::none()
            }
            ShellAction::Settings(ev) => {
                let sout = self.settings.handle(ev, &mut self.router);
                self.apply_settings_outcome_internal(sout)
            }
            ShellAction::PluginMessage(rmsg) => {
                if rmsg.plugin_id == SYSTEM_PLUGIN_ID
                    && let Some(comp) = rmsg.downcast_ref::<ShellScreenshotCompletion>().cloned()
                {
                    return self.finish_stream_screenshot_completion(comp);
                }
                let pid = rmsg.plugin_id.clone();
                let ctx = self.make_plugin_update_ctx(None);
                let pout = self.router.as_mut().update_plugin(
                    &self.workspace,
                    ctx,
                    &mut self.media,
                    rmsg,
                );
                let mut fx = HostEffects::none();
                fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                    plugin_id: pid.clone(),
                    ctx,
                    scroll_intents: pout.scroll_intents.clone(),
                });
                fx.merge(self.apply_plugin_outcome_internal(Some(&pid), pout));
                fx
            }
            ShellAction::PluginEvent {
                plugin_id,
                window_id,
                event,
            } => {
                let ctx = self.make_plugin_update_ctx(window_id);
                self.dispatch_plugin_event_and_record(&plugin_id, ctx, event)
            }
            ShellAction::HeaderAction { window_id, action } => match action {
                RouterHeaderAction::OpenSettings => self.open_settings_internal(None),
                RouterHeaderAction::PluginAction {
                    plugin_id,
                    action_id,
                } => {
                    let ctx = self.make_plugin_update_ctx(window_id);
                    self.dispatch_plugin_event_and_record(
                        &plugin_id,
                        ctx,
                        PluginEvent::HeaderAction(action_id),
                    )
                }
            },
            ShellAction::SelectTab { window_id, tab_id } => {
                self.key_seq_state.clear();
                self.count_prefix.clear();
                self.settings.clear_key_sequence();
                let wid = window_id
                    .filter(|w| self.workspace.contains_window(*w))
                    .or_else(|| self.workspace.window_containing_tab(tab_id))
                    .or_else(|| self.workspace.focused_id());
                let Some(wid) = wid else {
                    return HostEffects::none();
                };
                let mut fx = self.close_active_modal_for_window(wid);
                let ws_fx = self.workspace.modify_tab(wid, TabModifyOp::Select(tab_id));
                fx.merge(self.commit_workspace_effects(ws_fx));
                fx
            }
            ShellAction::ModifyTab { window_id, op } => match op {
                TabModifyOp::StepHistory { tab_id, direction } => {
                    self.step_tab_route_history(window_id, tab_id, direction)
                }
                TabModifyOp::UpdateRouteInPlace {
                    tab_id,
                    title,
                    kind,
                    record_history,
                } => {
                    let prev = if record_history {
                        self.capture_tab_kind_and_scroll(tab_id)
                    } else {
                        None
                    };
                    let ws_fx = self.workspace.modify_tab(
                        window_id,
                        TabModifyOp::UpdateRouteInPlace {
                            tab_id,
                            title,
                            kind,
                            record_history,
                        },
                    );
                    if record_history {
                        self.stamp_back_history_scroll_if_kind_changed(window_id, tab_id, prev);
                    }
                    self.commit_workspace_effects(ws_fx)
                }
                other => {
                    let ws_fx = self.workspace.modify_tab(window_id, other);
                    self.commit_workspace_effects(ws_fx)
                }
            },
            ShellAction::CloseTab(id) => {
                let ws_fx = self.workspace.close_tab(id);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::ToggleWatchTab(tid) => self.toggle_watch_tab_internal(tid),
            ShellAction::CloseTabs(ids) => {
                let ws_fx = self.workspace.close_tabs(&ids);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::CloseChildTabs(id) => {
                let ws_fx = self.workspace.close_child_tabs(id);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::CloseSubtreeDeadTabs(id) => {
                let ws_fx = self.workspace.close_subtree_dead_tabs(id);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::CloseWindowDeadTabs(wid) => {
                let ws_fx = self.workspace.close_window_dead_tabs(wid);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::MoveSubtree {
                tab_id,
                target_window,
                pos,
            } => {
                let ws_fx = self.workspace.move_subtree(tab_id, target_window, pos);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::MoveSubtrees {
                tab_ids,
                target_window,
                pos,
            } => {
                let ws_fx = self.workspace.move_subtrees(&tab_ids, target_window, pos);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::MoveTabToNewWindow(id) => {
                if !self.capabilities.multi_window {
                    return HostEffects::none();
                }
                let ws_fx = self
                    .workspace
                    .tear_off_subtree(id, RuntimeWindowId::unique);
                if ws_fx.opened_windows.is_empty() {
                    HostEffects::none()
                } else {
                    self.commit_workspace_effects(ws_fx)
                }
            }
            ShellAction::MoveTabsToNewWindow(ids) => {
                if !self.capabilities.multi_window {
                    return HostEffects::none();
                }
                let ws_fx = self
                    .workspace
                    .tear_off_subtrees(&ids, RuntimeWindowId::unique);
                if ws_fx.opened_windows.is_empty() {
                    HostEffects::none()
                } else {
                    self.commit_workspace_effects(ws_fx)
                }
            }
            ShellAction::ReopenClosedEntry { window_id, index } => {
                let Some(wid) = resolve_target_window(&self.workspace, window_id) else {
                    return HostEffects::none();
                };
                let ws_fx = self.workspace.reopen_closed_tab(wid, Some(index));
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::PruneClosedHistory { window_id, op } => {
                let wid = resolve_target_window(&self.workspace, window_id);
                let ws_fx = self.workspace.prune_closed_history(wid, op);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::ToggleHistoryPopover(wid) => {
                if self.workspace.contains_window(wid) {
                    let ch = self.chrome.entry(wid).or_default();
                    ch.is_history_open = !ch.is_history_open;
                }
                HostEffects::none()
            }
            ShellAction::CloseHistoryPopover(wid) => {
                if let Some(ch) = self.chrome.get_mut(&wid) {
                    ch.is_history_open = false;
                }
                HostEffects::none()
            }
            ShellAction::StartTabRename { window_id, tab_id } => {
                let mut fx = HostEffects::none();
                if let Some(title) = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| w.tab_tree().nodes.get(&tab_id))
                    .map(|n| n.title.clone())
                {
                    let ch = self.chrome.entry(window_id).or_default();
                    ch.renaming_tab = Some(tab_id);
                    ch.renaming_title = title;
                    ch.pending_focus_rename = true;
                    fx.focus_requests
                        .push(ShellFocusRequest::TabRenameInput(window_id));
                }
                fx
            }
            ShellAction::SetTabRenameTitle { window_id, title } => {
                if self.workspace.contains_window(window_id) {
                    self.chrome.entry(window_id).or_default().renaming_title = title;
                }
                HostEffects::none()
            }
            ShellAction::CommitTabRename { window_id } => {
                let pending = self.chrome.get_mut(&window_id).and_then(|ch| {
                    let tid = ch.renaming_tab.take()?;
                    let title = std::mem::take(&mut ch.renaming_title);
                    Some((tid, title))
                });
                if let Some((tid, raw_title)) = pending {
                    let trimmed = raw_title.trim();
                    if !trimmed.is_empty() {
                        let ws_fx = self.workspace.modify_tab(
                            window_id,
                            TabModifyOp::Rename {
                                tab_id: tid,
                                title: trimmed.to_string(),
                            },
                        );
                        let mut fx = self.commit_workspace_effects(ws_fx);
                        fx.focus_requests.push(ShellFocusRequest::Unfocus);
                        return fx;
                    }
                }
                let mut fx = HostEffects::none();
                fx.focus_requests.push(ShellFocusRequest::Unfocus);
                fx
            }
            ShellAction::CancelTabRename { window_id } => {
                if let Some(ch) = self.chrome.get_mut(&window_id) {
                    ch.renaming_tab = None;
                    ch.renaming_title.clear();
                }
                let mut fx = HostEffects::none();
                fx.focus_requests.push(ShellFocusRequest::Unfocus);
                fx
            }
            ShellAction::SetFolderOverviewScroll {
                container_id,
                is_private,
                offset_y,
            } => {
                self.folder_overview_scrolls
                    .insert(container_id, offset_y.max(0.0), is_private);
                HostEffects::none()
            }
            ShellAction::FocusWindow(wid) => {
                let ws_fx = self.workspace.focus_window(wid);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::SetOsWindowFocused { window_id, focused } => {
                if focused {
                    self.os_focused_window = Some(window_id);
                } else if self.os_focused_window == Some(window_id) {
                    self.os_focused_window = None;
                }
                HostEffects::none()
            }
            ShellAction::CloseWindow(wid) => {
                let ws_fx = self.workspace.close_window(wid);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::HideToTray => self.hide_to_tray_internal(),
            ShellAction::RestoreFromTray => self.restore_from_tray_internal(),
            ShellAction::SystemTrayEvent(ev) => self.handle_system_tray_event_internal(ev),
            ShellAction::QuitApplication => self.quit_application_internal(),
            ShellAction::ResizeWindow {
                window_id,
                width,
                height,
                content_width,
                content_height,
            } => {
                let sidebar_vis = self
                    .workspace
                    .window(window_id)
                    .is_none_or(|w| w.geometry.sidebar_visible);
                let ws_fx = self.workspace.set_window_geometry(
                    window_id,
                    WindowGeometry {
                        width,
                        height,
                        sidebar_visible: sidebar_vis,
                    },
                );
                let mut fx = self.commit_workspace_effects(ws_fx);
                self.settings.save_window_size(width, height);
                fx.merge(self.notify_content_resized(window_id, content_width, content_height));
                fx
            }
            ShellAction::SetSidebarWidth { window_id, width } => {
                self.apply_sidebar_width(window_id, width, true)
            }
            ShellAction::ResetSidebarWidth { window_id } => {
                self.apply_sidebar_width(window_id, DEFAULT_SIDEBAR_WIDTH, true)
            }
            ShellAction::SetSidebarVisible { window_id, visible } => {
                if let Some(win) = self.workspace.window(window_id)
                    && win.geometry.sidebar_visible != visible
                {
                    let ws_fx = self.workspace.toggle_sidebar(window_id);
                    let mut fx = self.commit_workspace_effects(ws_fx);
                    fx.merge(self.notify_window_content_resized(window_id));
                    return fx;
                }
                HostEffects::none()
            }
            ShellAction::FileDropped { window_id, path } => {
                let active_tab = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| w.active_tab_id());
                let ctx = self.make_plugin_update_ctx(Some(window_id));
                let is_standalone = self.settings.profile().is_standalone;
                let mut fx = HostEffects::none();
                let pids: Vec<&'static str> = self.router.as_ref().registered_ids();
                for pid in pids {
                    if !self
                        .router
                        .as_ref()
                        .is_plugin_enabled(pid, &self.settings, is_standalone)
                    {
                        continue;
                    }
                    fx.merge(self.dispatch_plugin_event_and_record(
                        pid,
                        ctx,
                        PluginEvent::FileDropped {
                            window_id: Some(window_id),
                            active_tab,
                            path: path.clone(),
                        },
                    ));
                }
                fx
            }
            ShellAction::SearchQueryChanged { window_id, query } => {
                let Some(active_id) = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| w.active_tab_id())
                else {
                    return HostEffects::none();
                };
                let st = self.search_states.entry(active_id).or_default();
                st.query = query.clone();
                if let Some(pid) = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
                    .map(str::to_string)
                {
                    let ctx = self.make_plugin_update_ctx(Some(window_id));
                    return self.dispatch_plugin_event_and_record(
                        &pid,
                        ctx,
                        PluginEvent::SearchQueryChanged {
                            tab_id: active_id,
                            query,
                        },
                    );
                }
                HostEffects::none()
            }
            ShellAction::SearchStep { window_id, forward } => {
                self.step_search_internal(window_id, forward)
            }
            ShellAction::SearchToggleHighlight { window_id } => {
                let Some(active_id) = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| w.active_tab_id())
                else {
                    return HostEffects::none();
                };
                let enabled = {
                    let st = self.search_states.entry(active_id).or_default();
                    st.highlight_enabled = !st.highlight_enabled;
                    st.highlight_enabled
                };
                if let Some(pid) = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
                    .map(str::to_string)
                {
                    let ctx = self.make_plugin_update_ctx(Some(window_id));
                    return self.dispatch_plugin_event_and_record(
                        &pid,
                        ctx,
                        PluginEvent::SearchToggleHighlight {
                            tab_id: active_id,
                            enabled,
                        },
                    );
                }
                HostEffects::none()
            }
            ShellAction::SearchClose { window_id } => self.close_search_internal(window_id),
            ShellAction::PanelAction { plugin_id, action } => {
                self.handle_plugin_panel_action_internal(&plugin_id, action)
            }
            ShellAction::PanelUi { panel_id, action } => {
                self.handle_panel_ui_action_internal(&panel_id, action)
            }
            ShellAction::UnifiedFeedStreamAction {
                container_id,
                action_id,
            } => self.handle_unified_feed_stream_action_internal(container_id, &action_id),
            ShellAction::SetContainerViewMode { container_id, mode } => {
                self.cancel_hint_mode();
                if let Some(wid) = self.workspace.window_containing_tab(container_id) {
                    let ws_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::SetContainerViewMode {
                            tab_id: container_id,
                            mode,
                        },
                    );
                    self.commit_workspace_effects(ws_fx)
                } else {
                    HostEffects::none()
                }
            }
            ShellAction::CaptureTabScreenshot { tab_id, scope } => {
                self.start_tab_screenshot_internal(tab_id, scope, None, None)
            }
            ShellAction::SaveTabScreenshotAs { tab_id } => {
                self.start_save_screenshot_as_internal(tab_id, None)
            }
            ShellAction::SaveScreenshotAsPicked { tab_id, path } => {
                if let Some(dest) = path {
                    self.start_tab_screenshot_internal(
                        tab_id,
                        ScreenshotCaptureScope::SelectedOrFocused,
                        Some(dest),
                        None,
                    )
                } else {
                    HostEffects::none()
                }
            }
            ShellAction::DismissTabScreenshotStatus(tab_id) => {
                self.tab_toasts.remove(&tab_id);
                HostEffects::none()
            }
            ShellAction::ToggleUnifiedFeedCardSelection {
                container_id,
                item_key,
            } => {
                self.toggle_unified_feed_card_selection_internal(container_id, item_key);
                HostEffects::none()
            }
            ShellAction::ClearUnifiedFeedSelection { container_id } => {
                self.clear_unified_feed_selection_internal(container_id);
                HostEffects::none()
            }
            ShellAction::ToggleUnifiedFeedSelectedOnly { container_id } => {
                self.toggle_unified_feed_selected_only_internal(container_id);
                HostEffects::none()
            }
            ShellAction::SetUnifiedFeedFilterQuery {
                container_id,
                query,
            } => {
                let is_priv = self.workspace.is_tab_private(container_id);
                let matcher = crate::text_matcher::CompiledTextMatcher::compile_search(&query);
                *self
                    .unified_feed_filters
                    .entry_or_default(container_id, is_priv) = (query, matcher);
                if let Some(wid) = self.workspace.window_containing_tab(container_id)
                    && let Some(win) = self.workspace.window(wid)
                {
                    let len = self
                        .collect_sorted_unified_feed_items(win.tab_tree(), container_id)
                        .len();
                    self.unified_feeds
                        .entry_or_default(container_id, is_priv)
                        .clamp_focus_index(len);
                }
                HostEffects::none()
            }
            ShellAction::ToggleUnifiedFeedFilterStub {
                container_id,
                item_key,
            } => {
                let is_priv = self.workspace.is_tab_private(container_id);
                self.unified_feeds
                    .entry_or_default(container_id, is_priv)
                    .toggle_filter_stub_expanded(item_key);
                HostEffects::none()
            }
            ShellAction::ContextSidebar { window_id, action } => {
                self.handle_context_sidebar_action(window_id, action)
            }
        }
    }


    pub fn make_plugin_update_ctx(
        &self,
        window_override: Option<RuntimeWindowId>,
    ) -> PluginUpdateContext {
        let eff_wid = resolve_target_window(&self.workspace, window_override);
        let (active_tab, is_private, window_size) = eff_wid
            .and_then(|w| self.workspace.window(w))
            .map(|win| {
                let act = win.active_tab_id();
                let priv_flag = win.tab_tree().is_private_context(act);
                let sz = Size2D::new(win.geometry.width, win.geometry.height);
                (act, priv_flag, sz)
            })
            .unwrap_or((None, false, Size2D::new(1280.0, 840.0)));
        PluginUpdateContext {
            active_tab,
            is_private,
            current_window: eff_wid,
            window_size,
            modifiers: self.current_modifiers,
            post_font_size: self.settings.shell_settings().post_font_size,
            timestamp_display_mode: self.settings.shell_settings().timestamp_display_mode,
        }
    }

    pub(super) fn read_sandbox_clipboard(&self, kind: ClipboardReadKind) -> ClipboardReadData {
        let Some(ref last) = self.sandbox_clipboard else {
            return ClipboardReadData::default();
        };
        match (kind, last) {
            (
                ClipboardReadKind::Text | ClipboardReadKind::TextOrImage,
                ClipboardPayload::Text(s),
            ) => ClipboardReadData {
                text: Some(s.clone()),
                ..Default::default()
            },
            (ClipboardReadKind::Files, ClipboardPayload::Files(files)) => ClipboardReadData {
                files: files.clone(),
                ..Default::default()
            },
            (
                ClipboardReadKind::Image | ClipboardReadKind::TextOrImage,
                ClipboardPayload::RgbaImage {
                    width,
                    height,
                    rgba,
                },
            ) => {
                let png = image::RgbaImage::from_raw(*width, *height, (**rgba).clone()).and_then(
                    |img| {
                        let mut buf = Vec::new();
                        image::DynamicImage::ImageRgba8(img)
                            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
                            .ok()?;
                        Some(buf)
                    },
                );
                ClipboardReadData {
                    image_png: png,
                    ..Default::default()
                }
            }
            _ => ClipboardReadData::default(),
        }
    }

}

/// Translates a [`scry_core::StreamCommandResult`] into a toolkit-agnostic [`ScrollOp`].
pub(super) fn stream_command_result_to_scroll_op<SubKey>(
    res: &scry_core::StreamCommandResult<SubKey>,
    item_keys: &[u64],
) -> Option<ScrollOp> {
    if let Some(y) = res.scroll_to_y {
        return Some(ScrollOp::ScrollToY(y));
    }
    if let Some(dy) = res.scroll_delta {
        return Some(ScrollOp::ScrollBy(dy));
    }
    let target = res.scroll_target.as_ref()?;
    let op = match *target {
        scry_core::StreamScrollTarget::SnapStart => ScrollOp::SnapTop,
        scry_core::StreamScrollTarget::SnapEnd => ScrollOp::SnapBottom,
        scry_core::StreamScrollTarget::FocusStep { index, is_down, .. }
        | scry_core::StreamScrollTarget::FocusBody { index, is_down, .. } => {
            let item_key = item_keys.get(index).copied().unwrap_or(index as u64);
            ScrollOp::AlignItem {
                item_key,
                sub_path: None,
                slot: crate::ScrollSlot::Card,
                mode: crate::ScrollAlignMode::FocusStep { is_down },
            }
        }
        scry_core::StreamScrollTarget::AlignEdge {
            index, align_top, ..
        }
        | scry_core::StreamScrollTarget::AlignBody {
            index, align_top, ..
        } => {
            let item_key = item_keys.get(index).copied().unwrap_or(index as u64);
            ScrollOp::AlignItem {
                item_key,
                sub_path: None,
                slot: crate::ScrollSlot::Card,
                mode: crate::ScrollAlignMode::AlignEdge { align_top },
            }
        }
    };
    Some(op)
}
