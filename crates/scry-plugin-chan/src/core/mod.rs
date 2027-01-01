//! Toolkit-independent `ChanCore` (`PluginCore`) owning URL claiming, `TabSession` state
//! orchestration, async Tokio tasks (`PluginTask`), `TabBadge` rollups, `Container` merged streams,
//! `PostDraft` / CAPTCHA / deletion workflows, declarative `ChanSettingsSection`s, `ScrollIntent`s,
//! `ClipboardPayload`/`ClipboardRead`, `FileDialog`s, `ChanScreenshotJob` resolution, and CLI dispatch.

pub(crate) mod agent_bridge;
pub mod geometry;
pub(crate) mod link_embed;
pub mod message;
pub mod page_spec;
pub mod plugin;
pub mod quote_hover;
pub mod screenshot;
pub mod tasks;
pub mod update;

#[cfg(test)]
mod link_embed_tests;

use std::collections::HashMap;
use std::path::PathBuf;

use scry_core::{CustomColors, KeyModifiers, PluginTabStore};
use scry_plugin_sdk::{
    ClipboardPayload, ExternalMediaPlayer, PluginContext, PluginOutcome, PluginTopology,
    ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamScrollerKind,
};

use crate::model::cookie_store::ChanCookieStore;
use crate::model::filter::FilterRule;
use crate::model::repository::{ChanRepository, ScopedChanRepo};
use crate::model::session::PendingFrameRequest;
use crate::model::settings::AppSettings;
use crate::model::tab::{ChanRoute, ChildThreadInfo, TabId, TabKind};

pub use geometry::{
    LocalNestedPost, NestedStatusKind, POST_BADGE_BASE_FONT_PT, POST_BADGE_BASE_H_PADDING_PX,
    PostBadgeKind, PostCardSpecParams, PostHeaderBadge, PostHeaderSpecParams, ProjectedNestedKind,
    ProjectedNestedPost, ProjectedNestedReply, StreamPostGeometryParams, archive_card_cache_key,
    build_post_header_specs, build_post_universal_card_spec, build_projected_nested_post_spec,
    build_stream_post_universal_card_spec, clamp_focus_to_viewport_headless,
    compute_stream_post_card_geometry_with_measurer, country_code_to_emoji,
    estimate_nested_replies_height_headless, estimate_stream_post_height_headless,
    fast_archive_card_height_estimate, format_chan_post_timestamp, format_filesize,
    format_post_file_info, post_badge_metrics,
    post_media_spec_from_metadata, project_nested_replies, project_post_status_badges,
    project_stream_nested_replies, source_thread_badge, source_thread_badge_for_site,
    stream_item_cache_key,
};
pub use message::{
    BoardMessage, CatalogMessage, CrossQuoteFetchOutcome, IngestionPhase, Message,
    PostStreamMessage, PreparedBoardData, PreparedCatalogData, PreparedMergedData,
    PreparedThreadData, PreparedThreadError, QuickReplyMessage, StreamViewport,
    chan_auth_recovery_scope,
};
pub use crate::model::session::{
    DirtyPosts, ScrolledViewportInfo, SessionRevisions, SessionTransition, TabSession,
    is_post_visible, is_thread_visible,
};
pub use crate::model::settings::{
    ChanSettingsState, SettingsMessage, SettingsNumericField, SettingsReconciliation,
    reconcile_settings_change,
};
pub use screenshot::{ChanScreenshotJob, RenderedScreenshot, resolve_screenshot_output_path};
pub use update::quick_reply::{
    QUICK_REPLY_DEFAULT_HEIGHT, QUICK_REPLY_DEFAULT_WIDTH, QUICK_REPLY_MIN_HEIGHT,
    QUICK_REPLY_MIN_WIDTH, QUICK_REPLY_PANEL_KEY,
};

pub const CHAN_PLUGIN_ID: &str = "chan";

pub type ChanTopology<'a> = PluginTopology<'a, ChanRoute>;
pub type ChanOutcome = PluginOutcome<ChanRoute, Message>;

/// Active global screenshot preferences supplied by the host shell via [`PluginContext`] /
/// [`scry_core::ShellSettings`]. Not persisted in `plugins/chan.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChanScreenshotPrefs {
    pub save_to_disk: bool,
    pub copy_to_clipboard: bool,
    pub screenshots_directory: PathBuf,
    pub storage_mode: scry_core::ScreenshotStorageMode,
    pub filename_config: scry_core::ScreenshotFilenameConfig,
}

impl Default for ChanScreenshotPrefs {
    fn default() -> Self {
        Self {
            save_to_disk: true,
            copy_to_clipboard: true,
            screenshots_directory: default_chan_screenshots_dir(),
            storage_mode: scry_core::ScreenshotStorageMode::HardPath,
            filename_config: scry_core::ScreenshotFilenameConfig::default(),
        }
    }
}

impl ChanScreenshotPrefs {
    pub fn from_context(ctx: &PluginContext) -> Self {
        Self {
            save_to_disk: ctx.screenshot_save_to_disk,
            copy_to_clipboard: ctx.screenshot_copy_to_clipboard,
            screenshots_directory: ctx.screenshots_directory.clone(),
            storage_mode: ctx.screenshot_storage_mode,
            filename_config: ctx.screenshot_filename_config.clone().normalized(),
        }
    }

    pub fn update_from_shell(
        &mut self,
        shell: &scry_core::ShellSettings,
        default_screenshots_dir: PathBuf,
    ) {
        self.save_to_disk = shell.screenshot_save_to_disk;
        self.copy_to_clipboard = shell.screenshot_copy_to_clipboard;
        self.screenshots_directory = shell
            .screenshots_directory_override
            .as_ref()
            .filter(|p| !p.as_os_str().is_empty())
            .cloned()
            .unwrap_or(default_screenshots_dir);
        self.storage_mode = shell.screenshot_storage_mode;
        self.filename_config = shell.screenshot_filename_config.clone().normalized();
    }
}

fn default_chan_user_media_dir(os_user_dir: Option<PathBuf>, fallback_subdir: &str) -> PathBuf {
    if let Some(dir) = os_user_dir.filter(|p| !p.as_os_str().is_empty()) {
        dir.join("scry")
    } else if let Some(data) = dirs::data_dir().filter(|p| !p.as_os_str().is_empty()) {
        data.join("scry").join(fallback_subdir)
    } else if let Some(home) = dirs::home_dir().filter(|p| !p.as_os_str().is_empty()) {
        home.join(".local")
            .join("share")
            .join("scry")
            .join(fallback_subdir)
    } else {
        PathBuf::from("scry").join(fallback_subdir)
    }
}

pub fn default_chan_screenshots_dir() -> PathBuf {
    default_chan_user_media_dir(scry_plugin_sdk::profile::os_user_picture_dir(), "screenshots")
}

pub fn default_chan_saved_media_dir() -> PathBuf {
    default_chan_user_media_dir(scry_plugin_sdk::profile::os_user_download_dir(), "saved_media")
}

pub(crate) fn suggested_saved_media_filename(
    site_id: &str,
    board_code: &str,
    post: &crate::model::api::Post,
) -> String {
    let clean_board = ChanRepository::clean_board(board_code);
    let orig_filename = if let Some(att) = post.attachments.first() {
        let dot_ext = if att.ext.trim().is_empty() {
            ".jpg".to_string()
        } else if att.ext.trim().starts_with('.') {
            att.ext.trim().to_ascii_lowercase()
        } else {
            format!(".{}", att.ext.trim().to_ascii_lowercase())
        };
        let raw_name = att.filename.trim();
        if raw_name.is_empty() {
            att.original_filename()
        } else if raw_name
            .to_ascii_lowercase()
            .ends_with(&dot_ext.to_ascii_lowercase())
        {
            raw_name.to_string()
        } else {
            format!("{raw_name}{dot_ext}")
        }
    } else {
        let dot_ext = post
            .ext
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(|e| {
                if e.starts_with('.') {
                    e.to_ascii_lowercase()
                } else {
                    format!(".{}", e.to_ascii_lowercase())
                }
            })
            .unwrap_or_else(|| ".jpg".to_string());
        let raw_name = post.filename.as_deref().map(str::trim).unwrap_or("");
        if raw_name.is_empty() {
            crate::model::archive_store::ArchiveStore::post_original_filename(post)
        } else if raw_name
            .to_ascii_lowercase()
            .ends_with(&dot_ext.to_ascii_lowercase())
        {
            raw_name.to_string()
        } else {
            format!("{raw_name}{dot_ext}")
        }
    };
    let raw = format!("{site_id}_{clean_board}_{}_{orig_filename}", post.no);
    scry_plugin_sdk::sanitize_saved_media_filename(&raw)
}

/// Toolkit-independent imageboard and local SQLite archiver core plugin (`PluginCore`).
pub struct ChanCore {
    pub default_state: TabSession,
    pub settings: AppSettings,
    pub settings_state: ChanSettingsState,
    pub global_archive: scry_core::ArchiveSettings,
    pub global_card_layout: scry_core::CardLayoutSettings,
    pub saved_media_dir: PathBuf,
    pub screenshot_prefs: ChanScreenshotPrefs,
    pub repo: ChanRepository,
    pub is_refreshing: bool,
    pub current_modifiers: KeyModifiers,
    pub window_width: f32,
    pub window_height: f32,
    pub compiled_filters: Vec<FilterRule>,
    pub media_player: ExternalMediaPlayer,
    pub cookie_store: ChanCookieStore,
    pub sandbox_browser_dirs: Vec<PathBuf>,
    pub last_clipboard_payload: Option<ClipboardPayload>,
    pub next_screenshot_seq: u64,
    pub latest_clipboard_screenshot_seq: u64,
    pub latest_private_clipboard_screenshot: Option<(u64, u64)>,
    pub private_screenshot_epoch: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub plugin_ctx: Option<PluginContext>,
    pub media_store: Option<scry_plugin_sdk::MediaStore>,
    pub pending_route_target_posts:
        HashMap<(crate::model::api::SiteId, String, u64), u64>,
    pub hover_fetch_generations: HashMap<TabId, u64>,
    pub pending_post_url_lookups:
        std::collections::HashSet<(crate::model::api::SiteId, String, u64)>,
    /// Cached native 4chan `board_flags` options keyed by lowercase board code (`code -> label`).
    pub fourchan_board_flags: HashMap<String, Vec<(String, String)>>,
    pub fourchan_boards_loading: bool,
    /// Extra Flags (`api.flagtism.com`) exponential backoff, session query cache, and PNG 404 cache.
    pub extra_flags_backoff: crate::model::extra_flags::ExtraFlagsBackoff,
    pub extra_flags_queried: HashMap<(String, String, u64), Option<u64>>,
    pub extra_flags_png_404: std::collections::HashSet<String>,
    pub extra_flags_cache_dir: PathBuf,
    pub pending_open_tab_focus: HashMap<TabId, u64>,
    pub link_embed_service: scry_plugin_sdk::LinkEmbedService,
    pub link_embed_mode: scry_core::LinkEmbedMode,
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
        cookie_store
            .sync_registry_domain_specs(&settings.site_registry, &settings.external_archives);
        let repo = ChanRepository::from_settings(&settings, cookie_store.shared().clone(), true);
        repo.set_external_archives(
            settings
                .external_archives
                .iter()
                .filter(|p| p.is_loopback())
                .cloned()
                .collect(),
        );
        let default_state = TabSession::with_default_viewport(
            settings.show_archive_subposts,
            (1280.0_f32 - 250.0).max(400.0),
            (840.0_f32 - 80.0).max(300.0),
        );
        let extra_flags_cache_dir = settings.storage_directory.join("extra_flags_cache");
        Self {
            default_state,
            settings,
            settings_state,
            global_archive: scry_core::ArchiveSettings::default(),
            global_card_layout: scry_core::CardLayoutSettings::default(),
            saved_media_dir: default_chan_saved_media_dir(),
            screenshot_prefs: ChanScreenshotPrefs::default(),
            repo,
            is_refreshing: false,
            current_modifiers: KeyModifiers::EMPTY,
            window_width: 1030.0,
            window_height: 840.0,
            compiled_filters,
            media_player: ExternalMediaPlayer::new(),
            cookie_store,
            sandbox_browser_dirs: Vec::new(),
            last_clipboard_payload: None,
            next_screenshot_seq: 1,
            latest_clipboard_screenshot_seq: 0,
            latest_private_clipboard_screenshot: None,
            private_screenshot_epoch: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            plugin_ctx: None,
            media_store: None,
            pending_route_target_posts: HashMap::new(),
            hover_fetch_generations: HashMap::new(),
            pending_post_url_lookups: std::collections::HashSet::new(),
            fourchan_board_flags: HashMap::new(),
            fourchan_boards_loading: false,
            extra_flags_backoff: crate::model::extra_flags::ExtraFlagsBackoff::default(),
            extra_flags_queried: HashMap::new(),
            extra_flags_png_404: std::collections::HashSet::new(),
            extra_flags_cache_dir,
            pending_open_tab_focus: HashMap::new(),
            link_embed_service: scry_plugin_sdk::LinkEmbedService::new(None),
            link_embed_mode: scry_core::LinkEmbedMode::default(),
        }
    }

    pub fn board_flag_options_for(&self, board_code: &str) -> &[(String, String)] {
        let key = board_code.trim().trim_matches('/').to_ascii_lowercase();
        self.fourchan_board_flags
            .get(&key)
            .map(Vec::as_slice)
            .unwrap_or(&[])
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

    /// Resolves effective [`scry_core::ArchiveSettings`] combining `self.global_archive` with
    /// `self.settings.archive_override`.
    pub fn effective_archive_settings(&self) -> scry_core::ArchiveSettings {
        self.settings.effective_archive_settings(self.global_archive)
    }

    /// Resolves the effective directory for user-exported `SavedMedia`.
    pub fn effective_saved_media_dir(&self) -> PathBuf {
        if !self.saved_media_dir.as_os_str().is_empty() {
            self.saved_media_dir.clone()
        } else if let Some(ref ctx) = self.plugin_ctx {
            ctx.saved_media_dir.clone()
        } else {
            default_chan_saved_media_dir()
        }
    }

    pub fn is_sandboxed(&self) -> bool {
        self.plugin_ctx.as_ref().is_none_or(|c| c.is_sandboxed)
    }

    pub fn set_sandbox_browser_dirs(&mut self, dirs: Vec<PathBuf>) {
        let detected = scry_plugin_sdk::discover_browser_profiles_in_dirs(&dirs);
        let active_src = self.cookie_store.shared().cookie_import_source();
        let opts = scry_plugin_sdk::build_cookie_import_source_options(&detected, &active_src);
        self.cookie_store.shared().set_available_import_sources(opts);
        self.sandbox_browser_dirs = dirs;
    }

    pub(crate) fn trigger_cf_retry(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        cross_child_key: Option<u64>,
    ) -> scry_plugin_sdk::PluginTask<Message> {
        if let Some(ck) = cross_child_key {
            let target_opt = tabs
                .get(tab_id)
                .and_then(|s| s.cross_quote_states().get(&ck))
                .map(|cs| {
                    (
                        cs.board_code().to_string(),
                        cs.resolved_thread_no(),
                        cs.post_key(),
                    )
                });
            if let Some((board_code, thread_no, post_key)) = target_opt {
                let clean_board = ChanRepository::clean_board(&board_code);
                let raw_no = crate::model::api::post::decode_archive_subpost_key(post_key)
                    .map(|(n, _)| n)
                    .unwrap_or(post_key);
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                if is_private {
                    if let Some(st) = tabs.get_mut(tab_id) {
                        st.remove_negative_cross_post(&clean_board, raw_no);
                    }
                } else {
                    self.repo
                        .remove_public_negative_cross_post(&clean_board, raw_no);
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
            return scry_plugin_sdk::PluginTask::none();
        }
        self.manual_refresh_tab(tabs, topo, out, tab_id)
    }

    pub fn should_use_fixture_transport(&self) -> bool {
        self.is_sandboxed()
            && !self
                .settings
                .site_registry
                .sites
                .iter()
                .any(crate::model::api::ChanSite::is_loopback)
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

    pub fn sync_cookie_and_privacy_to_repo(&self) {
        self.cookie_store.sync_registry_domain_specs(
            &self.settings.site_registry,
            &self.settings.external_archives,
        );
        self.repo.set_is_sandboxed(self.is_sandboxed());
    }

    /// Reconciles `ChanRepository`, `ChanCookieStore`, `compiled_filters`, and live `TabSession`s
    /// deterministically by diffing `prev` against `self.settings` (shared across UI settings
    /// edits, profile rebinds, and `SettingsBundle` imports).
    pub fn reconcile_settings_change(
        &mut self,
        prev: &AppSettings,
        mut tabs: Option<&mut PluginTabStore<TabSession>>,
        topo: Option<ChanTopology<'_>>,
    ) -> SettingsReconciliation {
        let diff = reconcile_settings_change(prev, &self.settings);

        if self.plugin_ctx.is_some() && diff.storage_dir_changed {
            let _ = std::fs::create_dir_all(&self.settings.storage_directory);
        }

        if diff.storage_dir_changed
            || diff.rolling_cache_dir_changed
            || self.repo.maintenance().storage_dir() != self.settings.storage_directory
            || self.repo.archive_store().rolling_cache_root()
                != self.effective_rolling_cache_dir()
        {
            self.rebuild_repo_storage();
        }

        if diff.archive_naming_changed
            || self.repo.archive_naming_config() != self.settings.archive_naming_config
        {
            self.repo
                .set_archive_naming_config(self.settings.archive_naming_config.clone());
        }

        if diff.sites_changed
            || self.repo.site() != self.settings.default_site_config()
            || self.repo.is_fixture() != self.should_use_fixture_transport()
        {
            self.rebuild_repo_transport();
        } else {
            self.repo
                .set_cookie_store(self.cookie_store.shared().clone());
            let desired_rl = self.settings.rate_limit_config();
            if diff.rate_limits_changed || self.repo.rate_limit_config() != desired_rl {
                self.repo.apply_rate_limits(desired_rl);
            }
            let desired_archives = self.effective_client_external_archives();
            if diff.external_archives_changed || self.repo.external_archives() != desired_archives {
                self.repo.set_external_archives(desired_archives);
            }
            let desired_arch = self.effective_archive_settings();
            if diff.archive_override_changed
                || self.repo.archive_settings() != desired_arch
            {
                self.repo.set_archive_settings(desired_arch);
            }
            if diff.sites_changed
                || diff.external_archives_changed
                || self.cookie_store.shared().domain_specs()
                    != self.settings.all_cookie_domain_specs()
                || self.repo.is_sandboxed() != self.is_sandboxed()
            {
                self.sync_cookie_and_privacy_to_repo();
            }
        }

        self.default_state
            .set_show_archive_subposts(self.settings.show_archive_subposts);

        if diff.filters_changed {
            self.compiled_filters = self.settings.compile_filters();
        }

        if prev.extra_flags_enabled && !self.settings.extra_flags_enabled {
            self.extra_flags_queried.clear();
            if let Some(tabs) = tabs.as_deref_mut() {
                let tab_ids: Vec<_> = tabs.iter_live().map(|(id, _)| id).collect();
                for tab_id in tab_ids {
                    if let Some(st) = tabs.get_mut(tab_id) {
                        let mut cleared = false;
                        if let Some(thread) = st.thread_data_mut() {
                            for p in &mut thread.posts {
                                if !p.extra_flag_regions.is_empty() {
                                    p.extra_flag_regions.clear();
                                    cleared = true;
                                }
                            }
                        }
                        if let Some(bp) = st.board_data_mut() {
                            for t in &mut bp.threads {
                                for p in &mut t.posts {
                                    if !p.extra_flag_regions.is_empty() {
                                        p.extra_flag_regions.clear();
                                        cleared = true;
                                    }
                                }
                            }
                        }
                        if let Some(merged) = st.merged_posts_mut() {
                            for item in merged.iter_mut() {
                                if !item.post.extra_flag_regions.is_empty() {
                                    item.post.extra_flag_regions.clear();
                                    cleared = true;
                                }
                            }
                        }
                        if cleared {
                            st.bump_stream_items_epoch();
                        }
                    }
                }
            }
        }

        if let Some(tabs) = tabs
            && (diff.filters_changed || diff.show_archive_subposts_changed)
        {
            let show_subposts = self.settings.show_archive_subposts;
            let tab_ids: Vec<_> = tabs.iter_live().map(|(id, _)| id).collect();
            for tab_id in tab_ids {
                if let Some(st) = tabs.get_mut(tab_id) {
                    st.set_show_archive_subposts(show_subposts);
                    if diff.filters_changed {
                        st.invalidate_all_layouts();
                    }
                }
                if let Some(topo) = topo {
                    self.ensure_focused_item_visible(tabs, topo, tab_id);
                }
            }
        }

        diff
    }

    pub fn rebuild_repo_transport(&mut self) {
        let force_fixture = self.should_use_fixture_transport();
        let ext_archives = self.effective_client_external_archives();
        self.repo.rebuild_transport(
            &self.settings,
            self.cookie_store.shared().clone(),
            force_fixture,
            ext_archives,
            self.global_archive,
        );
        self.sync_cookie_and_privacy_to_repo();
    }

    pub fn rebuild_repo_storage(&mut self) {
        let rolling = self.effective_rolling_cache_dir();
        self.repo
            .rebind_storage_and_rolling_cache(&self.settings.storage_directory, Some(rolling));
        self.repo
            .set_archive_naming_config(self.settings.archive_naming_config.clone());
    }

    pub fn default_rolling_cache_directory(&self) -> PathBuf {
        self.plugin_ctx
            .as_ref()
            .filter(|c| !c.rolling_cache_dir.as_os_str().is_empty())
            .map(|c| c.rolling_cache_dir.clone())
            .unwrap_or_else(|| self.settings.storage_directory.join("rolling_cache"))
    }

    pub fn effective_rolling_cache_dir(&self) -> PathBuf {
        self.settings
            .effective_rolling_cache_dir_with_default(&self.default_rolling_cache_directory())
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
            .map(|c| c.screenshots_directory.clone())
            .unwrap_or_else(default_chan_screenshots_dir)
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
            PendingFrameRequest::CheckExpandedMedia {
                path,
                attachment_idx,
            } => {
                let item_key = *path.first()?;
                let (is_expanded, is_selected) = tabs
                    .get(tab_id)
                    .map(|s| {
                        (
                            s.attachment_expansion_mode_at_path(&path, attachment_idx)
                                .is_expanded(),
                            s.is_focused_media_path(tab_kind, &path, &self.compiled_filters),
                        )
                    })
                    .unwrap_or((false, false));
                let sub_path = (path.len() > 1).then_some(path);
                ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::for_media_attachment(attachment_idx),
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
            .is_some_and(|n| matches!(n.kind, scry_core::ShellTabKind::Blank))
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

    /// Resolves the normalized [`SiteId`](crate::model::api::SiteId) for a [`ChanRoute`] against `self.settings.site_registry`.
    pub fn route_site_id(&self, route: &ChanRoute) -> crate::model::api::SiteId {
        match route {
            ChanRoute::Board { site, .. }
            | ChanRoute::Thread { site, .. }
            | ChanRoute::Catalog { site, .. } => {
                if site.trim().is_empty() {
                    crate::model::api::SiteId::four_chan()
                } else {
                    self.settings
                        .site_registry
                        .resolve_site_alias(site)
                        .or_else(|| route.effective_site_id())
                        .unwrap_or_else(|| self.settings.site_registry.default_site.clone())
                }
            }
            ChanRoute::Custom { .. } => self.settings.site_registry.default_site.clone(),
        }
    }

    /// Resolves the [`SiteId`](crate::model::api::SiteId) of `tab_id` from live topology
    /// (inferring a single-site `Container`'s site from its child tabs), falling back to `default_site`.
    pub fn tab_site_id(
        &self,
        topo: ChanTopology<'_>,
        tab_id: Option<TabId>,
    ) -> crate::model::api::SiteId {
        let Some(id) = tab_id else {
            return self.settings.site_registry.default_site.clone();
        };
        if let Some(r) = topo.route(id) {
            return self.route_site_id(r);
        }
        if matches!(Self::tab_kind(topo, id), Some(TabKind::Container)) {
            let mut common: Option<crate::model::api::SiteId> = None;
            let mut mixed = false;
            for (_, route) in topo.container_children(id) {
                let s = self.route_site_id(route);
                match &common {
                    None => common = Some(s),
                    Some(prev) if prev == &s => {}
                    Some(_) => {
                        mixed = true;
                        break;
                    }
                }
            }
            if !mixed
                && let Some(sole) = common
            {
                return sole;
            }
        }
        self.settings.site_registry.default_site.clone()
    }

    /// Returns `true` when `site_id` supports posting/replying/deleting (e.g. `4chan`, `8chan.moe`).
    /// Returns `false` for read-only sites such as `umigalaxy.com`.
    pub fn site_supports_posting(&self, site_id: &crate::model::api::SiteId) -> bool {
        self.settings
            .site_registry
            .get_by_id(site_id)
            .map(crate::model::api::ChanSite::supports_posting)
            .unwrap_or_else(|| self.repo.resolve_site(site_id).supports_posting())
    }

    /// Returns `true` when the `ChanSite` for `route` supports posting.
    pub fn route_supports_posting(&self, route: &ChanRoute) -> bool {
        self.site_supports_posting(&self.route_site_id(route))
    }

    /// Returns `true` when `tab_id` supports posting.
    ///
    /// For a `Container` tab, returns `true` when at least one child route belongs to a
    /// posting-capable `ChanSite` (or when the container has no children and the default site
    /// supports posting). Returns `false` when all child routes are on read-only `ChanSite`s.
    pub fn tab_supports_posting(&self, topo: ChanTopology<'_>, tab_id: TabId) -> bool {
        if let Some(route) = topo.route(tab_id) {
            return self.route_supports_posting(route);
        }
        if matches!(Self::tab_kind(topo, tab_id), Some(TabKind::Container)) {
            let mut has_children = false;
            for (_, route) in topo.container_children(tab_id) {
                has_children = true;
                if self.route_supports_posting(route) {
                    return true;
                }
            }
            if has_children {
                return false;
            }
        }
        self.site_supports_posting(&self.settings.site_registry.default_site)
    }

    /// Builds a non-intrusive `TabToast` explaining that `site_id` is read-only.
    pub(crate) fn read_only_posting_toast_for_site(
        &self,
        site_id: &crate::model::api::SiteId,
    ) -> scry_core::TabToast {
        let site = self
            .settings
            .site_registry
            .get_by_id(site_id)
            .cloned()
            .unwrap_or_else(|| self.repo.resolve_site(site_id));
        let label = if site.name.trim().is_empty() {
            site.id.as_str()
        } else {
            site.name.as_str()
        };
        scry_core::TabToast::info(format!("{label} is read-only — posting is not supported"))
    }

    /// Returns `true` if `site_id` supports posting; otherwise emits a read-only `TabToast` on
    /// `tab_id` and returns `false`.
    pub(crate) fn guard_posting_for_site(
        &self,
        out: &mut ChanOutcome,
        tab_id: TabId,
        site_id: &crate::model::api::SiteId,
    ) -> bool {
        if self.site_supports_posting(site_id) {
            return true;
        }
        out.push_tab_toast(
            tab_id,
            self.read_only_posting_toast_for_site(site_id),
            Some(std::time::Duration::from_secs(3)),
        );
        false
    }

    /// Returns `true` if `tab_id` supports posting; otherwise emits a read-only `TabToast` on
    /// `tab_id` and returns `false`.
    pub(crate) fn guard_posting_for_tab(
        &self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
    ) -> bool {
        if self.tab_supports_posting(topo, tab_id) {
            return true;
        }
        let site_id = if let Some(route) = topo.route(tab_id) {
            self.route_site_id(route)
        } else if matches!(Self::tab_kind(topo, tab_id), Some(TabKind::Container)) {
            topo.container_children(tab_id)
                .into_iter()
                .map(|(_, r)| self.route_site_id(r))
                .find(|sid| !self.site_supports_posting(sid))
                .unwrap_or_else(|| self.tab_site_id(topo, Some(tab_id)))
        } else {
            self.tab_site_id(topo, Some(tab_id))
        };
        out.push_tab_toast(
            tab_id,
            self.read_only_posting_toast_for_site(&site_id),
            Some(std::time::Duration::from_secs(3)),
        );
        false
    }

    /// Resolves the originating [`SiteId`](crate::model::api::SiteId) of a specific post or
    /// `(board_code, thread_no)` item inside `tab_id` (especially mixed-site `Container` streams).
    pub fn resolve_container_post_site_id(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        board_code: &str,
        thread_no: u64,
        post: Option<&crate::model::api::Post>,
    ) -> crate::model::api::SiteId {
        if let Some(sid) = post.and_then(|p| p.site_id.clone()) {
            return sid;
        }
        let clean_b = ChanRepository::clean_board(board_code);
        if matches!(Self::tab_kind(topo, tab_id), Some(TabKind::Container)) {
            if let Some(state) = tabs.get(tab_id) {
                if let Some(p) = post
                    && let Some(item) = state.merged_posts().iter().find(|i| {
                        (i.post.stream_key() == p.stream_key() || i.post.no == p.no)
                            && (thread_no == 0 || i.thread_no == thread_no)
                            && (clean_b.is_empty() || i.board_code.eq_ignore_ascii_case(&clean_b))
                    })
                {
                    return item.site_id.clone();
                }
                if thread_no > 0
                    && let Some(item) = state.merged_posts().iter().find(|i| {
                        i.thread_no == thread_no
                            && (clean_b.is_empty() || i.board_code.eq_ignore_ascii_case(&clean_b))
                    })
                {
                    return item.site_id.clone();
                }
                if !clean_b.is_empty() {
                    let mut matched_site: Option<crate::model::api::SiteId> = None;
                    let mut ambiguous = false;
                    for item in state.merged_posts() {
                        if item.board_code.eq_ignore_ascii_case(&clean_b) {
                            match &matched_site {
                                None => matched_site = Some(item.site_id.clone()),
                                Some(prev) if prev == &item.site_id => {}
                                Some(_) => {
                                    ambiguous = true;
                                    break;
                                }
                            }
                        }
                    }
                    if !ambiguous
                        && let Some(sid) = matched_site
                    {
                        return sid;
                    }
                }
            }
            for child in Self::collect_child_threads(topo, tab_id) {
                if thread_no > 0
                    && child.thread_no == thread_no
                    && (clean_b.is_empty() || child.board_code.eq_ignore_ascii_case(&clean_b))
                {
                    return if child.site.trim().is_empty() {
                        self.settings.site_registry.default_site.clone()
                    } else {
                        self.settings
                            .site_registry
                            .site_for_route_str(&child.site)
                            .id
                            .clone()
                    };
                }
            }
            if !clean_b.is_empty() {
                let mut matched_site: Option<crate::model::api::SiteId> = None;
                let mut ambiguous = false;
                for child in Self::collect_child_threads(topo, tab_id) {
                    if child.board_code.eq_ignore_ascii_case(&clean_b) {
                        let s = if child.site.trim().is_empty() {
                            self.settings.site_registry.default_site.clone()
                        } else {
                            self.settings
                                .site_registry
                                .site_for_route_str(&child.site)
                                .id
                                .clone()
                        };
                        match &matched_site {
                            None => matched_site = Some(s),
                            Some(prev) if prev == &s => {}
                            Some(_) => {
                                ambiguous = true;
                                break;
                            }
                        }
                    }
                }
                if !ambiguous
                    && let Some(sid) = matched_site
                {
                    return sid;
                }
            }
        }
        self.tab_site_id(topo, Some(tab_id))
    }

    /// Resolves the originating [`SiteId`](crate::model::api::SiteId) for the post at `path`
    /// (or the focused post when `path` is empty).
    pub fn resolve_path_site_id(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        path: &[u64],
    ) -> crate::model::api::SiteId {
        if let Some(kind) = Self::tab_kind(topo, tab_id)
            && let Some(state) = tabs.get(tab_id)
        {
            if !path.is_empty() {
                if let Some((post, b_code, t_no, _)) = state.post_and_thread_at_path(&kind, path) {
                    if let Some(sid) = post.site_id.clone() {
                        return sid;
                    }
                    return self.resolve_container_post_site_id(
                        tabs,
                        topo,
                        tab_id,
                        &b_code,
                        t_no,
                        Some(post),
                    );
                }
                if let Some(&root_key) = path.first()
                    && let Some(item) = state
                        .merged_posts()
                        .iter()
                        .find(|i| i.post.stream_key() == root_key || i.post.no == root_key)
                {
                    return item.site_id.clone();
                }
            } else if let Some((fpost, t_no, b_code)) =
                state.focused_post_with_context(&kind, &self.compiled_filters)
            {
                return self.resolve_container_post_site_id(
                    tabs,
                    topo,
                    tab_id,
                    &b_code,
                    t_no,
                    Some(&fpost),
                );
            }
        }
        self.tab_site_id(topo, Some(tab_id))
    }

    /// Returns a capability- and site-scoped [`ScopedChanRepo`] for a specific post inside `tab_id`
    /// (routing mixed-site `Container` posts to their originating `SiteId` rather than `default_site`).
    pub fn scoped_repo_for_post(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        board_code: &str,
        thread_no: u64,
        post: Option<&crate::model::api::Post>,
    ) -> ScopedChanRepo {
        let site_id =
            self.resolve_container_post_site_id(tabs, topo, tab_id, board_code, thread_no, post);
        self.repo
            .scoped_for_site(&site_id, self.is_tab_private(tabs, topo, tab_id))
    }

    /// Formats a tab title prefixed with `[<site>] ` when `site_id != default_site`.
    pub fn format_site_tab_title(
        &self,
        site_id: &crate::model::api::SiteId,
        base_title: &str,
    ) -> String {
        self.settings.site_registry.format_tab_title(site_id, base_title)
    }

    pub fn is_replaceable_blank(topo: ChanTopology<'_>, tab_id: TabId) -> bool {
        topo.workspace
            .get_tab(tab_id)
            .is_some_and(|n| {
                matches!(n.kind, scry_core::ShellTabKind::Blank) && n.children.is_empty()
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

    /// Returns a capability- and site-scoped [`ScopedChanRepo`] for `tab_id` (`Private` when
    /// `tab_id` is private so `ArchiveStore` disk reads/writes and SQLite `(You)` queries are
    /// unrepresentable).
    pub fn scoped_repo_for_tab(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> ScopedChanRepo {
        let site_id = self.tab_site_id(topo, Some(tab_id));
        self.repo
            .scoped_for_site(&site_id, self.is_tab_private(tabs, topo, tab_id))
    }

    /// Returns `true` if `(board_code, thread_no)` is present in the shared non-private cross-thread RAM cache.
    pub fn has_public_cross_thread(&self, board_code: &str, thread_no: u64) -> bool {
        self.repo.has_public_cross_thread(board_code, thread_no)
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
    ) -> scry_plugin_sdk::PluginTask<Message> {
        self.request_cross_quote_resolution_for_site(
            tabs,
            topo,
            tab_id,
            None,
            board_code,
            known_thread_no,
            post_key,
            priority,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn request_cross_quote_resolution_for_site(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        explicit_site: Option<crate::model::api::SiteId>,
        board_code: String,
        known_thread_no: Option<u64>,
        post_key: u64,
        priority: crate::model::api::RequestPriority,
    ) -> scry_plugin_sdk::PluginTask<Message> {
        use crate::model::api::post::{decode_archive_subpost_key, encode_cross_thread_child_key};
        use crate::model::session::CrossQuoteState;

        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let site_id = explicit_site.unwrap_or_else(|| self.tab_site_id(topo, Some(tab_id)));
        let scoped = self.repo.scoped_for_site(&site_id, is_private);
        let clean_board = ChanRepository::clean_board(&board_code);
        let raw_no = decode_archive_subpost_key(post_key)
            .map(|(n, _)| n)
            .unwrap_or(post_key);
        let child_key = encode_cross_thread_child_key(&clean_board, post_key);

        let is_negatively_cached = if is_private {
            tabs.get(tab_id).is_some_and(|s| {
                s.negative_cross_posts()
                    .contains(&(clean_board.clone(), raw_no))
            })
        } else {
            self.repo
                .is_public_negative_cross_post_for_site(&site_id, &clean_board, raw_no)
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
            return scry_plugin_sdk::PluginTask::none();
        }

        let resolved_thread_no = known_thread_no.filter(|&t| t > 0).or_else(|| {
            if is_private {
                tabs.get(tab_id).and_then(|s| {
                    s.cross_threads().iter().find_map(|((b, t), th)| {
                        (b == &clean_board && th.find_post(post_key).is_some()).then_some(*t)
                    })
                })
            } else {
                self.repo
                    .lookup_public_post_thread_no_for_site(&site_id, &clean_board, raw_no)
            }
        });

        let cached_arc = resolved_thread_no.and_then(|t_no| {
            if let Some(arc) = tabs
                .get(tab_id)
                .and_then(|s| s.cross_threads().get(&(clean_board.clone(), t_no)).cloned())
            {
                return Some(arc);
            }
            if !is_private {
                if let Some(arc) =
                    self.repo
                        .get_public_cross_thread_for_site(&site_id, &clean_board, t_no)
                {
                    return Some(arc);
                }
                for open in topo.open_tabs() {
                    if !open.is_private
                        && self.route_site_id(open.route) == site_id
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
            let public_byou = (!is_private)
                .then(|| {
                    self.repo
                        .get_public_board_you_posts_arc_for_site(&site_id, &clean_board)
                })
                .flatten();
            let has_board_you = is_private || public_byou.is_some();
            if th_arc.find_post(post_key).is_some() && has_board_you {
                let st = tabs.entry_or_default(tab_id, is_private);
                if let Some(byou_arc) = public_byou {
                    st.sync_site_board_you_arc(&site_id, &clean_board, byou_arc);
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
                return scry_plugin_sdk::PluginTask::none();
            }

            if th_arc.is_dead() && th_arc.external_archive_synced {
                if !is_private {
                    self.repo
                        .insert_public_negative_cross_post_for_site(&site_id, &clean_board, raw_no);
                }
                let st = tabs.entry_or_default(tab_id, is_private);
                if is_private {
                    st.insert_negative_cross_post(clean_board.clone(), raw_no);
                }
                st.set_cross_quote_state(
                    child_key,
                    CrossQuoteState::NotFound {
                        board_code: clean_board,
                        post_key,
                    },
                );
                return scry_plugin_sdk::PluginTask::none();
            }

            let st = tabs.entry_or_default(tab_id, is_private);
            st.set_cross_quote_state(
                child_key,
                CrossQuoteState::Loading {
                    board_code: clean_board.clone(),
                    thread_no: Some(t_no),
                    post_key,
                },
            );
            return crate::core::tasks::resolve_and_fetch_cross_quote(
                scoped,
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
        crate::core::tasks::resolve_and_fetch_cross_quote(
            scoped,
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
            }) => Some((ChanRepository::clean_board(board_code), *thread_no)),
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
                    let clean_pb = ChanRepository::clean_board(&post_board);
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
                let clean_fb = ChanRepository::clean_board(&fboard);
                let r = fpost.resolve_quote_target(
                    &clean_fb,
                    fthread,
                    |k| {
                        if is_cross_focus {
                            state
                                .cross_threads()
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
            QuoteTarget::CrossBoard(b) => ResolvedQuote::CrossBoard(ChanRepository::clean_board(b)),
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
                let clean_b = ChanRepository::clean_board(board_code);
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
        let resolve_dir =
            |site_id: &crate::model::api::SiteId, board: &str, op_time: u64, thread_no: u64| -> PathBuf {
                if self.repo.maintenance().storage_dir() == storage_dir {
                    self.repo
                        .for_site(site_id)
                        .resolve_thread_dir(board, op_time, thread_no)
                } else {
                    crate::model::archive_store::ArchiveStore::with_site_and_naming(
                        &storage_dir,
                        site_id.clone(),
                        self.settings.archive_naming_config.clone(),
                    )
                    .resolve_thread_dir(board, op_time, thread_no)
                }
            };
        if let Some((active_id, kind)) = Self::active_tab_kind(topo) {
            match kind {
                TabKind::View(
                    ref route @ ChanRoute::Thread {
                        ref board_code,
                        thread_no,
                        ..
                    },
                ) => {
                    let site_id = self.route_site_id(route);
                    let op_time = tabs
                        .get(active_id)
                        .and_then(|s| s.thread_data())
                        .and_then(|t| t.op().map(|op| op.time))
                        .unwrap_or(1729324800);
                    resolve_dir(&site_id, board_code, op_time, thread_no)
                }
                TabKind::View(ref route @ ChanRoute::Board { ref board_code, .. }) => {
                    let site_id = self.route_site_id(route);
                    storage_dir
                        .join(site_id.as_str())
                        .join(ChanRepository::clean_board(board_code))
                }
                TabKind::Container => {
                    if let Some(state) = tabs.get(active_id)
                        && let Some(item) = state.merged_posts().get(state.focused_idx())
                    {
                        let site_id = item
                            .post
                            .site_id
                            .clone()
                            .unwrap_or_else(|| self.settings.site_registry.default_site.clone());
                        resolve_dir(&site_id, &item.board_code, item.post.time, item.thread_no)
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

    /// Smart, non-creating target directory resolver for `OpenFileExplorer` (`Ctrl+e`):
    /// 1. Permanent archive folder if the active thread is permanently archived,
    /// 2. Else `rolling_cache/` folder if the active thread exists in `RollingCache`,
    /// 3. Else `effective_saved_media_dir()` (or `storage_directory` if that doesn't exist).
    ///
    /// Never creates empty permanent thread directories on disk.
    pub fn active_file_explorer_target_dir(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> PathBuf {
        let storage_dir = self.settings.storage_directory.clone();
        let rolling_root = self.effective_rolling_cache_dir();
        let resolve_existing_thread =
            |site_id: &crate::model::api::SiteId, board: &str, thread_no: u64| -> Option<PathBuf> {
                let store = if self.repo.maintenance().storage_dir() == storage_dir
                    && self.repo.archive_store().rolling_cache_root() == rolling_root
                {
                    self.repo.for_site(site_id).archive_store().clone()
                } else {
                    crate::model::archive_store::ArchiveStore::with_site_and_naming(
                        &storage_dir,
                        site_id.clone(),
                        self.settings.archive_naming_config.clone(),
                    )
                    .with_rolling_cache_dir(Some(rolling_root.clone()))
                };
                store
                    .find_permanent_thread_dir(board, thread_no)
                    .or_else(|| store.find_rolling_thread_dir(board, thread_no))
            };

        if let Some((active_id, kind)) = Self::active_tab_kind(topo) {
            match kind {
                TabKind::View(
                    ref route @ ChanRoute::Thread {
                        ref board_code,
                        thread_no,
                        ..
                    },
                ) => {
                    let site_id = self.route_site_id(route);
                    if let Some(dir) = resolve_existing_thread(&site_id, board_code, thread_no) {
                        return dir;
                    }
                }
                TabKind::Container => {
                    if let Some(state) = tabs.get(active_id)
                        && let Some(item) = state.merged_posts().get(state.focused_idx())
                    {
                        let site_id = item
                            .post
                            .site_id
                            .clone()
                            .unwrap_or_else(|| self.settings.site_registry.default_site.clone());
                        if let Some(dir) =
                            resolve_existing_thread(&site_id, &item.board_code, item.thread_no)
                        {
                            return dir;
                        }
                    }
                }
                TabKind::View(ref route @ ChanRoute::Board { ref board_code, .. }) => {
                    let site_id = self.route_site_id(route);
                    let candidate = storage_dir
                        .join(site_id.as_str())
                        .join(ChanRepository::clean_board(board_code));
                    if candidate.exists() {
                        return candidate;
                    }
                }
                _ => {}
            }
        }

        let saved_media = self.effective_saved_media_dir();
        if saved_media.exists() || !storage_dir.exists() {
            saved_media
        } else {
            storage_dir
        }
    }
}
