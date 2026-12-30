use super::*;

type RawBoundsLayout = (Vec<(usize, f32, f32)>, f32);
type SharedBoundsLayout = (std::sync::Arc<[(usize, f32, f32)]>, f32);
type StreamFingerprint = (usize, u64, u64, usize);

/// Shared stream + visibility identity shared by [`CachedHeadlessBounds`] and [`CachedMinimapItems`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct VisibilityCacheIdentity {
    fingerprint: StreamFingerprint,
    route_epoch: u64,
    stream_items_epoch: u64,
    board_code: String,
    view_mode: ThreadViewMode,
    show_archive_subposts: bool,
    search_filter: String,
    active_poster_id: Option<String>,
    poster_id_filter_only: bool,
    selected_sig: u64,
    you_sig: u64,
    filters_sig: u64,
}

impl VisibilityCacheIdentity {
    fn from_vis(vis: &StreamVisibilityCache, revisions: SessionRevisions) -> Self {
        Self {
            fingerprint: vis.fingerprint,
            route_epoch: revisions.route_epoch,
            stream_items_epoch: revisions.stream_items_epoch,
            board_code: vis.board_code.clone(),
            view_mode: vis.view_mode,
            show_archive_subposts: vis.show_archive_subposts,
            search_filter: vis.search_filter.clone(),
            active_poster_id: vis.active_poster_id.clone(),
            poster_id_filter_only: vis.poster_id_filter_only,
            selected_sig: vis.selected_sig,
            you_sig: vis.you_sig,
            filters_sig: vis.filters_sig,
        }
    }

    fn matches(&self, vis: &StreamVisibilityCache, revisions: SessionRevisions) -> bool {
        self.fingerprint == vis.fingerprint
            && self.route_epoch == revisions.route_epoch
            && self.stream_items_epoch == revisions.stream_items_epoch
            && self.board_code == vis.board_code
            && self.view_mode == vis.view_mode
            && self.show_archive_subposts == vis.show_archive_subposts
            && self.search_filter == vis.search_filter
            && self.active_poster_id == vis.active_poster_id
            && self.poster_id_filter_only == vis.poster_id_filter_only
            && self.selected_sig == vis.selected_sig
            && self.you_sig == vis.you_sig
            && self.filters_sig == vis.filters_sig
    }
}

/// Cache key for headless per-post bounds stored on [`TabSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadlessBoundsLayoutKey {
    pub font_scale_bits: u32,
    pub width_mode: crate::model::settings::PostCardWidthMode,
    pub max_card_width_bits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StreamBoundsCacheKey {
    vis: VisibilityCacheIdentity,
    is_container: bool,
    layout_epoch: u64,
    layout: HeadlessBoundsLayoutKey,
    viewport_w_px: i32,
    viewport_h_px: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct CachedHeadlessBounds {
    key: StreamBoundsCacheKey,
    raw_bounds: std::sync::Arc<[(usize, f32, f32)]>,
    raw_total_h: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct CachedMinimapItems {
    vis: VisibilityCacheIdentity,
    search_active: bool,
    search_query: String,
    items: std::sync::Arc<[scry_core::MinimapItem]>,
}

/// Estimated scroll destination and per-card bounds produced when scrubbing a variable-height
/// Chan post stream via the minimap.
#[derive(Debug, Clone)]
pub struct EstimatedScrubTarget {
    pub target_y: f32,
    pub raw_bounds: std::sync::Arc<[(usize, f32, f32)]>,
    pub raw_total_h: f32,
}

impl TabSession {
    pub fn thread_session(&self) -> Option<&ThreadSession> {
        match &self.route {
            RouteSession::Thread(s) => Some(s),
            _ => None,
        }
    }

    pub(super) fn thread_session_mut(&mut self) -> &mut ThreadSession {
        if !matches!(self.route, RouteSession::Thread(_)) {
            self.route = RouteSession::Thread(ThreadSession::default());
        }
        match &mut self.route {
            RouteSession::Thread(s) => s,
            _ => unreachable!(),
        }
    }

    pub fn thread_data(&self) -> Option<&Thread> {
        self.thread_session().and_then(|s| s.thread.as_ref())
    }

    pub(crate) fn thread_data_mut(&mut self) -> Option<&mut Thread> {
        match &mut self.route {
            RouteSession::Thread(s) => s.thread.as_mut(),
            _ => None,
        }
    }

    pub fn set_thread_data(&mut self, thread: Option<Thread>) {
        if thread.is_some() {
            self.auth_recovery = None;
            self.load_error = None;
        }
        self.thread_session_mut().thread = thread;
        self.stream.viewport_index_band = None;
        self.bump_route_epoch();
    }

    pub fn pending_target_post(&self) -> Option<u64> {
        self.thread_session().and_then(|s| s.pending_target_post)
    }

    pub fn set_pending_target_post(&mut self, post_no: Option<u64>) {
        self.thread_session_mut().pending_target_post = post_no;
    }

    pub fn last_auto_thread_title(&self) -> Option<&str> {
        self.thread_session()
            .and_then(|s| s.last_auto_title.as_deref())
    }

    pub fn set_last_auto_thread_title(&mut self, title: Option<String>) {
        self.thread_session_mut().last_auto_title = title;
    }

    pub fn take_pending_target_post(&mut self) -> Option<u64> {
        match &mut self.route {
            RouteSession::Thread(s) => s.pending_target_post.take(),
            _ => None,
        }
    }

    pub fn auto_update_override(&self) -> Option<bool> {
        self.thread_session().and_then(|s| s.auto_update_override)
    }

    pub fn set_auto_update_override(&mut self, val: Option<bool>) {
        self.thread_session_mut().auto_update_override = val;
    }

    pub fn is_auto_updating(&self) -> bool {
        self.thread_session().is_some_and(|s| s.is_auto_updating)
    }

    pub fn set_is_auto_updating(&mut self, val: bool) {
        self.thread_session_mut().is_auto_updating = val;
    }

    pub fn set_last_refresh_at(&mut self, at: std::time::Instant) {
        self.thread_session_mut().last_refresh_at = at;
    }

    pub fn mark_dead(&mut self) {
        self.thread_session_mut().is_dead = true;
    }

    /// Initializes an empty [`RouteSession::Thread`] when restoring an inactive thread tab so
    /// periodic `AutoUpdateTick` polling recognizes it without waiting for tab activation.
    pub fn ensure_thread_route(&mut self) {
        let _ = self.thread_session_mut();
    }

    pub fn board_session(&self) -> Option<&BoardSession> {
        match &self.route {
            RouteSession::Board(s) => Some(s),
            _ => None,
        }
    }

    pub(super) fn board_session_mut(&mut self) -> &mut BoardSession {
        if !matches!(self.route, RouteSession::Board(_)) {
            self.route = RouteSession::Board(BoardSession::default());
        }
        match &mut self.route {
            RouteSession::Board(s) => s,
            _ => unreachable!(),
        }
    }

    pub fn board_data(&self) -> Option<&IndexPage> {
        self.board_session().and_then(|s| s.page.as_ref())
    }

    pub(crate) fn board_data_mut(&mut self) -> Option<&mut IndexPage> {
        match &mut self.route {
            RouteSession::Board(s) => s.page.as_mut(),
            _ => None,
        }
    }

    pub fn set_board_data(&mut self, page: Option<IndexPage>) {
        if page.is_some() {
            self.auth_recovery = None;
            self.load_error = None;
        }
        self.board_session_mut().page = page;
        self.bump_route_epoch();
    }

    pub fn catalog_session(&self) -> Option<&CatalogSession> {
        match &self.route {
            RouteSession::Catalog(s) => Some(s),
            _ => None,
        }
    }

    pub(super) fn catalog_session_mut(&mut self) -> &mut CatalogSession {
        if !matches!(self.route, RouteSession::Catalog(_)) {
            self.route = RouteSession::Catalog(CatalogSession::default());
        }
        match &mut self.route {
            RouteSession::Catalog(s) => s,
            _ => unreachable!(),
        }
    }

    pub fn catalog_data(&self) -> Option<&[CatalogThread]> {
        self.catalog_session().and_then(|s| s.threads.as_deref())
    }

    pub fn set_catalog_data(&mut self, threads: Option<Vec<CatalogThread>>) {
        if threads.is_some() {
            self.auth_recovery = None;
            self.load_error = None;
        }
        self.catalog_session_mut().threads = threads;
        self.bump_route_epoch();
    }

    pub fn catalog_sort(&self) -> CatalogSort {
        self.catalog_session().map(|s| s.sort).unwrap_or_default()
    }

    pub fn set_catalog_sort(&mut self, sort: CatalogSort) {
        self.catalog_session_mut().sort = sort;
        self.bump_stream_items_epoch();
        self.invalidate_all_layouts();
    }

    pub fn archive_session(&self) -> Option<&ArchiveSession> {
        match &self.route {
            RouteSession::Archive(s) => Some(s),
            _ => None,
        }
    }

    pub(super) fn archive_session_mut(&mut self) -> &mut ArchiveSession {
        if !matches!(self.route, RouteSession::Archive(_)) {
            self.route = RouteSession::Archive(ArchiveSession::default());
        }
        match &mut self.route {
            RouteSession::Archive(s) => s,
            _ => unreachable!(),
        }
    }

    pub fn archive_threads(&self) -> Option<&[ArchivedThreadRecord]> {
        self.archive_session().and_then(|s| s.threads.as_deref())
    }

    pub fn set_archive_threads(&mut self, threads: Option<Vec<ArchivedThreadRecord>>) {
        self.archive_session_mut().threads = threads;
        self.bump_route_epoch();
    }

    pub fn set_archive_loaded(
        &mut self,
        threads: Vec<ArchivedThreadRecord>,
        boards: Vec<String>,
    ) {
        let mut sites: Vec<String> = threads
            .iter()
            .map(|r| r.effective_site().to_string())
            .collect();
        sites.sort();
        sites.dedup();
        self.set_archive_loaded_with_sites(threads, sites, boards);
    }

    pub fn set_archive_loaded_with_sites(
        &mut self,
        threads: Vec<ArchivedThreadRecord>,
        sites: Vec<String>,
        boards: Vec<String>,
    ) {
        let arch = self.archive_session_mut();
        arch.threads = Some(threads);
        arch.sites = sites;
        arch.boards = boards;
        self.bump_route_epoch();
    }

    pub fn begin_archive_scan(&mut self, status_message: String) {
        let arch = self.archive_session_mut();
        arch.is_scanning = true;
        arch.scan_status_message = Some(status_message);
    }

    pub fn complete_archive_scan(
        &mut self,
        result: Result<(Vec<ArchivedThreadRecord>, Vec<String>, String), String>,
    ) {
        let mapped = result.map(|(threads, boards, status)| {
            let mut sites: Vec<String> = threads
                .iter()
                .map(|r| r.effective_site().to_string())
                .collect();
            sites.sort();
            sites.dedup();
            (threads, sites, boards, status)
        });
        self.complete_archive_scan_with_sites(mapped);
    }

    #[allow(clippy::type_complexity)]
    pub fn complete_archive_scan_with_sites(
        &mut self,
        result: Result<(Vec<ArchivedThreadRecord>, Vec<String>, Vec<String>, String), String>,
    ) {
        let arch = self.archive_session_mut();
        arch.is_scanning = false;
        match result {
            Ok((threads, sites, boards, status)) => {
                arch.threads = Some(threads);
                arch.sites = sites;
                arch.boards = boards;
                arch.scan_status_message = Some(status);
                self.bump_route_epoch();
            }
            Err(err_status) => {
                arch.scan_status_message = Some(err_status);
            }
        }
    }

    pub fn remove_archived_thread_record(
        &mut self,
        board_code: &str,
        thread_no: u64,
        status_message: String,
    ) {
        self.remove_archived_thread_record_for_site(None, board_code, thread_no, status_message);
    }

    pub fn remove_archived_thread_record_for_site(
        &mut self,
        site: Option<&str>,
        board_code: &str,
        thread_no: u64,
        status_message: String,
    ) {
        let arch = self.archive_session_mut();
        if let Some(ref mut threads) = arch.threads {
            threads.retain(|t| {
                let site_matches = site.is_none_or(|s| t.effective_site().eq_ignore_ascii_case(s));
                !(site_matches && t.board == board_code && t.thread_no == thread_no)
            });
        }
        arch.scan_status_message = Some(status_message);
        self.bump_stream_items_epoch();
        self.invalidate_all_layouts();
    }

    pub fn set_archive_full_media_only(&mut self, full_media_only: bool) {
        if self.archive_full_media_only() != full_media_only {
            self.archive_session_mut().full_media_only = full_media_only;
            self.stream.focused_idx = 0;
            self.bump_stream_items_epoch();
            self.bump_focus_epoch();
            self.invalidate_all_layouts();
        }
    }

    pub fn toggle_archive_full_media_only(&mut self) -> bool {
        let next = !self.archive_full_media_only();
        self.set_archive_full_media_only(next);
        next
    }

    pub fn close_archive_site_picker(&mut self) {
        if let RouteSession::Archive(ref mut s) = self.route {
            s.site_picker_open = false;
        }
    }

    pub fn close_archive_board_picker(&mut self) {
        if let RouteSession::Archive(ref mut s) = self.route {
            s.board_picker_open = false;
        }
    }

    pub fn archive_sites(&self) -> &[String] {
        self.archive_session()
            .map(|s| s.sites.as_slice())
            .unwrap_or(&[])
    }

    pub fn archive_boards(&self) -> &[String] {
        self.archive_session()
            .map(|s| s.boards.as_slice())
            .unwrap_or(&[])
    }

    pub fn archive_full_media_only(&self) -> bool {
        self.archive_session().is_some_and(|s| s.full_media_only)
    }

    pub fn archive_site_picker_open(&self) -> bool {
        self.archive_session().is_some_and(|s| s.site_picker_open)
    }

    pub fn archive_site_picker_idx(&self) -> usize {
        self.archive_session().map(|s| s.site_picker_idx).unwrap_or(0)
    }

    pub fn archive_board_picker_open(&self) -> bool {
        self.archive_session().is_some_and(|s| s.board_picker_open)
    }

    pub fn archive_board_picker_idx(&self) -> usize {
        self.archive_session().map(|s| s.board_picker_idx).unwrap_or(0)
    }

    pub fn is_scanning(&self) -> bool {
        self.archive_session().is_some_and(|s| s.is_scanning)
    }

    pub fn scan_status_message(&self) -> Option<&str> {
        self.archive_session()
            .and_then(|s| s.scan_status_message.as_deref())
    }

    pub fn merged_session(&self) -> Option<&ContainerMergedSession> {
        match &self.route {
            RouteSession::ContainerMerged(s) => Some(s),
            _ => None,
        }
    }

    pub(super) fn merged_session_mut(&mut self) -> &mut ContainerMergedSession {
        if !matches!(self.route, RouteSession::ContainerMerged(_)) {
            self.route = RouteSession::ContainerMerged(ContainerMergedSession::default());
        }
        match &mut self.route {
            RouteSession::ContainerMerged(s) => s,
            _ => unreachable!(),
        }
    }

    pub fn merged_posts(&self) -> &[MergedPostItem] {
        self.merged_session()
            .map(|s| s.posts.as_slice())
            .unwrap_or(&[])
    }

    pub(crate) fn merged_posts_mut(&mut self) -> Option<&mut Vec<MergedPostItem>> {
        match &mut self.route {
            RouteSession::ContainerMerged(s) => Some(&mut s.posts),
            _ => None,
        }
    }

    pub fn set_merged_posts(&mut self, posts: Vec<MergedPostItem>) {
        let (was_empty, prev_focused_key, same_keys, dirty_opt) = {
            let prev = self.merged_posts();
            if prev.is_empty() || posts.is_empty() {
                (true, None, false, None)
            } else {
                let focused_identity = prev.get(self.stream.focused_idx).map(|it| {
                    (
                        it.site_id.clone(),
                        it.board_code.clone(),
                        it.thread_no,
                        it.post.stream_key(),
                    )
                });
                let exact_same_keys = prev.len() == posts.len()
                    && prev.iter().zip(&posts).all(|(a, b)| {
                        a.site_id == b.site_id
                            && a.board_code == b.board_code
                            && a.thread_no == b.thread_no
                            && a.post.stream_key() == b.post.stream_key()
                    });
                if exact_same_keys {
                    let mut dirty = Vec::new();
                    let mut overflow = false;
                    for (old_it, new_it) in prev.iter().zip(&posts) {
                        let old_p = &old_it.post;
                        let new_p = &new_it.post;
                        if old_p.deleted != new_p.deleted
                            || old_p.filedeleted != new_p.filedeleted
                            || old_p.closed != new_p.closed
                            || old_p.archived != new_p.archived
                            || old_p.sticky != new_p.sticky
                            || old_p.com != new_p.com
                        {
                            let k = new_p.stream_key();
                            if !dirty.contains(&k) {
                                dirty.push(k);
                            }
                            if dirty.len() > DIRTY_POST_RING_CAPACITY {
                                overflow = true;
                                break;
                            }
                        }
                    }
                    (
                        false,
                        focused_identity,
                        true,
                        if overflow { None } else { Some(dirty) },
                    )
                } else {
                    let prev_map: std::collections::HashMap<(&str, &str, u64, u64), &Post> = prev
                        .iter()
                        .map(|it| {
                            (
                                (
                                    it.site_id.as_str(),
                                    it.board_code.as_str(),
                                    it.thread_no,
                                    it.post.stream_key(),
                                ),
                                &it.post,
                            )
                        })
                        .collect();
                    let mut dirty = Vec::new();
                    let mut overflow = false;
                    for new_it in &posts {
                        let key_tuple = (
                            new_it.site_id.as_str(),
                            new_it.board_code.as_str(),
                            new_it.thread_no,
                            new_it.post.stream_key(),
                        );
                        let new_p = &new_it.post;
                        match prev_map.get(&key_tuple) {
                            Some(old_p) => {
                                if old_p.deleted != new_p.deleted
                                    || old_p.filedeleted != new_p.filedeleted
                                    || old_p.closed != new_p.closed
                                    || old_p.archived != new_p.archived
                                    || old_p.sticky != new_p.sticky
                                    || old_p.com != new_p.com
                                {
                                    let k = new_p.stream_key();
                                    if !dirty.contains(&k) {
                                        dirty.push(k);
                                    }
                                }
                            }
                            None => {
                                let k = new_p.stream_key();
                                if !dirty.contains(&k) {
                                    dirty.push(k);
                                }
                                for q in new_p.extract_reply_quotes() {
                                    if !dirty.contains(&q) {
                                        dirty.push(q);
                                    }
                                }
                            }
                        }
                        if dirty.len() > DIRTY_POST_RING_CAPACITY {
                            overflow = true;
                            break;
                        }
                    }
                    (
                        false,
                        focused_identity,
                        false,
                        if overflow { None } else { Some(dirty) },
                    )
                }
            }
        };

        let new_len = posts.len();
        self.merged_session_mut().posts = posts;

        if was_empty {
            self.bump_route_epoch();
            return;
        }

        if let Some((ref fs, ref fb, ft, fk)) = prev_focused_key {
            if let Some(new_idx) = self.merged_posts().iter().position(|it| {
                it.site_id == *fs
                    && it.board_code == *fb
                    && it.thread_no == ft
                    && it.post.stream_key() == fk
            }) {
                if new_idx != self.stream.focused_idx {
                    self.stream.focused_idx = new_idx;
                    self.bump_focus_epoch();
                }
            } else if self.stream.focused_idx >= new_len {
                self.stream.focused_idx = new_len.saturating_sub(1);
                self.bump_focus_epoch();
            }
        } else if self.stream.focused_idx >= new_len {
            self.stream.focused_idx = new_len.saturating_sub(1);
            self.bump_focus_epoch();
        }

        if same_keys {
            match dirty_opt {
                Some(dirty_nos) if dirty_nos.is_empty() => {}
                Some(dirty_nos) => self.bump_comments_for_posts(&dirty_nos),
                None => self.bump_all_comments_and_layouts(),
            }
        } else {
            self.bump_stream_items_epoch();
            match dirty_opt {
                Some(dirty_nos) if dirty_nos.is_empty() => {}
                Some(dirty_nos) => self.bump_comments_for_posts(&dirty_nos),
                None => self.bump_all_comments_and_layouts(),
            }
        }
    }

    pub fn set_merged_container_thread_ids(&mut self, thread_ids: Vec<u64>) {
        self.merged_session_mut().thread_ids = thread_ids;
    }

    pub fn merged_container_thread_ids(&self) -> &[u64] {
        self.merged_session()
            .map(|s| s.thread_ids.as_slice())
            .unwrap_or(&[])
    }

    pub fn clear_merged_container_thread_ids(&mut self) {
        if let RouteSession::ContainerMerged(s) = &mut self.route {
            s.thread_ids.clear();
        }
    }

    /// Returns a unified `PostStream` view when `tab_kind` is `TabKind::Thread` or `TabKind::Container`.
    pub fn post_stream<'a>(&'a self, tab_kind: &'a TabKind) -> Option<PostStream<'a>> {
        match tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => self.thread_data().map(|thread| PostStream::SingleThread {
                board_code,
                thread_no: *thread_no,
                thread,
            }),
            TabKind::Container => {
                let posts = self.merged_posts();
                (!posts.is_empty()).then_some(PostStream::MergedContainer(posts))
            }
            _ => None,
        }
    }

    /// Returns a unified `PostStream` view using `default_board` when `thread_data` is loaded,
    /// or `merged_posts` when a container stream is loaded.
    pub fn post_stream_with_board<'a>(&'a self, default_board: &'a str) -> Option<PostStream<'a>> {
        if let Some(thread) = self.thread_data() {
            let thread_no = thread.op().map(|p| p.no).unwrap_or(0);
            Some(PostStream::SingleThread {
                board_code: default_board,
                thread_no,
                thread,
            })
        } else {
            let posts = self.merged_posts();
            (!posts.is_empty()).then_some(PostStream::MergedContainer(posts))
        }
    }

    /// Sets or clears the transient screenshot status banner and records its timestamp.
    pub fn set_screenshot_status(&mut self, status: Option<String>) {
        self.screenshot_status_set_at = status.as_ref().map(|_| std::time::Instant::now());
        self.screenshot_status = status;
    }

    /// Sets an in-progress screenshot status banner without starting the expiration timer.
    pub fn set_screenshot_in_progress_status(&mut self, status: String) {
        self.screenshot_status_set_at = None;
        self.screenshot_status = Some(status);
    }

    /// Clears `screenshot_status` if it has been visible for at least `max_age`.
    pub fn expire_screenshot_status_if_older_than(
        &mut self,
        now: std::time::Instant,
        max_age: std::time::Duration,
    ) -> bool {
        if self.screenshot_status.is_some()
            && self
                .screenshot_status_set_at
                .map(|t| now.saturating_duration_since(t) >= max_age)
                .unwrap_or(true)
        {
            self.screenshot_status = None;
            self.screenshot_status_set_at = None;
            true
        } else {
            false
        }
    }

    /// Returns true if this tab has been marked dead (404 Not Found), archived, or closed.
    pub fn is_dead(&self) -> bool {
        self.thread_session()
            .is_some_and(|s| s.is_dead || s.thread.as_ref().is_some_and(Thread::is_dead))
    }

    /// Returns `true` if periodic auto-updating is enabled for this thread tab.
    pub fn is_auto_update_enabled(&self, global_default: bool) -> bool {
        !self.is_dead() && self.auto_update_override().unwrap_or(global_default)
    }

    /// Toggles per-thread auto-updating (`u` or toolbar button) and resets the refresh timer when enabling.
    pub fn toggle_auto_update(&mut self, global_default: bool) -> bool {
        let ts = self.thread_session_mut();
        let next = !ts.auto_update_override.unwrap_or(global_default);
        ts.auto_update_override = Some(next);
        if next {
            ts.last_refresh_at = std::time::Instant::now();
        }
        next
    }

    /// Resets this thread's auto-update timer to `Instant::now()`.
    pub fn reset_refresh_timer(&mut self) {
        self.thread_session_mut().last_refresh_at = std::time::Instant::now();
    }

    /// Returns the remaining seconds until the next auto-update for this thread.
    pub fn remaining_auto_update_secs(
        &self,
        interval_secs: u64,
        now: std::time::Instant,
    ) -> u64 {
        let Some(ts) = self.thread_session() else {
            return interval_secs;
        };
        let elapsed = now.saturating_duration_since(ts.last_refresh_at).as_secs();
        interval_secs.saturating_sub(elapsed)
    }

    /// Returns `true` if this thread tab is eligible and due for a periodic auto-update at `now`.
    pub fn is_auto_update_due(
        &self,
        global_default: bool,
        interval_secs: u64,
        now: std::time::Instant,
    ) -> bool {
        let Some(ts) = self.thread_session() else {
            return false;
        };
        self.is_auto_update_enabled(global_default)
            && !ts.is_auto_updating
            && now.saturating_duration_since(ts.last_refresh_at)
                >= std::time::Duration::from_secs(interval_secs)
    }

    /// Recalculates remaining unread count based on current scroll position and focused post.
    pub fn update_unread_count(&mut self) -> usize {
        let total_posts = match self.thread_data() {
            Some(t) => t.posts.len(),
            None => return self.unread_count,
        };

        if total_posts == 0 || self.unread_count == 0 {
            return 0;
        }

        let first_unread_idx = total_posts.saturating_sub(self.unread_count);

        let is_at_bottom = self.stream.content_height > self.stream.viewport_height
            && self.stream.scroll_y > 0.0
            && self.stream.scroll_y >= self.stream.content_height - self.stream.viewport_height - 60.0;

        if is_at_bottom {
            self.unread_count = 0;
            self.unread_you_count = 0;
            return 0;
        }

        let mut max_reached = self.stream.focused_idx;
        if self.stream.scroll_y > 0.0
            && self.stream.content_height > self.stream.viewport_height
            && self.stream.viewport_height > 0.0
        {
            let scroll_bottom = self.stream.scroll_y + self.stream.viewport_height;
            let progress = (scroll_bottom / self.stream.content_height).clamp(0.0, 1.0);
            let passed_posts = ((total_posts as f32) * progress).floor() as usize;
            if passed_posts > 0 {
                let reached_idx = passed_posts - 1;
                max_reached = max_reached.max(reached_idx);
            }
        }

        if max_reached >= first_unread_idx {
            let remaining = total_posts.saturating_sub(max_reached + 1);
            self.unread_count = self.unread_count.min(remaining);
        }

        self.recalculate_unread_you_count();
        self.unread_count
    }

    /// Returns a precomputed `StreamIndexData` (backlinks map, cleaned comments, local quotes,
    /// and post number index) for the active `Thread` or `Container` stream, rebuilding only
    /// Computes an $O(1)$ stream content fingerprint `(len, first_no, last_no, com_sig)` for cache invalidation.
    pub fn stream_fingerprint(&self) -> (usize, u64, u64, usize) {
        let Some(stream) = self.post_stream_with_board("") else {
            return (0, 0, 0, 0);
        };
        let len = stream.len();
        if len == 0 {
            return (0, 0, 0, 0);
        }
        let first_post = stream.get(0).map(|i| i.post);
        let last_post = stream.get(len - 1).map(|i| i.post);
        let first_no = first_post.map(|p| p.no).unwrap_or(0);
        let last_no = last_post.map(|p| p.no).unwrap_or(0);
        let com_sig = first_post
            .and_then(|p| p.com.as_ref().map(|c| c.len()))
            .unwrap_or(0)
            ^ last_post
                .and_then(|p| p.com.as_ref().map(|c| c.len().rotate_left(16)))
                .unwrap_or(0);
        (len, first_no, last_no, com_sig)
    }

    /// Returns the cached `StreamIndexData` for the active single-thread or merged container stream,
    /// rebuilding it only when the stream's fingerprint changes.
    pub fn stream_index(&self) -> std::sync::Arc<StreamIndexData> {
        let Some(stream) = self.post_stream_with_board("") else {
            return std::sync::Arc::new(StreamIndexData::default());
        };
        let len = stream.len();
        if len == 0 {
            return std::sync::Arc::new(StreamIndexData::default());
        }
        let fp = self.stream_fingerprint();

        if let Ok(guard) = self.stream_index_cache.read()
            && let Some(ref cached) = *guard
            && cached.fingerprint == fp
        {
            return std::sync::Arc::clone(cached);
        }

        let single_thread_replies = match stream {
            PostStream::SingleThread { thread, .. } => Some(thread.replies_map()),
            PostStream::MergedContainer(_) => None,
        };
        let mut total_images = 0usize;
        let mut replies_map: HashMap<u64, Vec<u64>> = match &single_thread_replies {
            Some(precomputed) => (**precomputed).clone(),
            None => HashMap::with_capacity(len / 2),
        };
        let mut clean_comments: HashMap<u64, String> = HashMap::with_capacity(len);
        let mut local_quotes_by_post: HashMap<u64, Vec<u64>> = HashMap::with_capacity(len / 2);
        let mut post_index_by_no: HashMap<u64, usize> = HashMap::with_capacity(len);
        let mut poster_id_counts: HashMap<String, usize> = HashMap::new();

        for item in stream.iter() {
            let post = item.post;
            let p_key = post.stream_key();
            if post.has_file() {
                total_images += post.attachment_count().max(1);
            }
            if let Some(pid) = post.normalized_poster_id() {
                *poster_id_counts.entry(pid.to_string()).or_insert(0) += 1;
            }
            post_index_by_no.insert(p_key, item.index);
            if single_thread_replies.is_none() {
                for q in post.extract_reply_quotes() {
                    if q != p_key {
                        let list = replies_map.entry(q).or_default();
                        if !list.contains(&p_key) {
                            list.push(p_key);
                        }
                    }
                }
            }
            if let Some(clean) = post.clean_com() {
                if clean.contains(">>") {
                    let mut local_quotes = Vec::new();
                    for word in clean.split_whitespace() {
                        if word.contains(">>")
                            && let Some(QuoteTarget::Local(q_no)) =
                                crate::model::api::post::parse_quote_target(word)
                            && !local_quotes.contains(&q_no)
                        {
                            local_quotes.push(q_no);
                        }
                    }
                    if !local_quotes.is_empty() {
                        local_quotes_by_post.insert(p_key, local_quotes);
                    }
                }
                clean_comments.insert(p_key, clean);
            }
        }

        let unique_poster_ids = poster_id_counts.len();
        let built = std::sync::Arc::new(StreamIndexData {
            fingerprint: fp,
            total_images,
            replies_map,
            clean_comments,
            local_quotes_by_post,
            post_index_by_no,
            poster_id_counts,
            unique_poster_ids,
        });

        if let Ok(mut guard) = self.stream_index_cache.write() {
            *guard = Some(std::sync::Arc::clone(&built));
        }

        built
    }

    /// Returns the cached cleaned comment for `post` in the active stream (or cleans on demand if outside the stream).
    pub fn cached_clean_comment(&self, post: &Post) -> Option<String> {
        post.com.as_ref()?;
        if let Some(clean) = self.stream_index().clean_comments.get(&post.stream_key()) {
            return Some(clean.clone());
        }
        post.clean_com()
    }

    /// Returns a cached `StreamVisibilityCache` for the active `Thread` or `Container` stream,
    /// rebuilding only when the stream fingerprint, view mode, search filter, selected posts,
    /// `(You)` posts, or filter rules change.
    pub fn stream_visibility(
        &self,
        default_board: &str,
        filters: &[FilterRule],
    ) -> std::sync::Arc<StreamVisibilityCache> {
        let Some(stream) = self.post_stream_with_board(default_board) else {
            return std::sync::Arc::new(StreamVisibilityCache::default());
        };
        let idx_data = self.stream_index();
        let fp = idx_data.fingerprint;
        if fp.0 == 0 {
            return std::sync::Arc::new(StreamVisibilityCache::default());
        }

        use std::hash::{Hash, Hasher};
        let selected_sig = self.stream.selection.state_hash();
        let you_sig = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.you_map.flat_you_posts.len().hash(&mut h);
            self.you_map.by_site_board.len().hash(&mut h);
            let mut xor_keys = 0u64;
            for &no in self.you_map.flat_you_posts.keys() {
                xor_keys ^= no.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            }
            for ((s, b), map) in &self.you_map.by_site_board {
                let mut kh = std::collections::hash_map::DefaultHasher::new();
                s.hash(&mut kh);
                b.hash(&mut kh);
                map.len().hash(&mut kh);
                for &no in map.keys() {
                    kh.write_u64(no);
                }
                xor_keys ^= kh.finish();
            }
            xor_keys.hash(&mut h);
            h.finish()
        };
        let filters_sig = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            filters.len().hash(&mut h);
            for rule in filters {
                rule.signature_hash().hash(&mut h);
            }
            h.finish()
        };

        if let Ok(guard) = self.visibility_cache.read()
            && let Some(ref cached) = *guard
            && cached.fingerprint == fp
            && cached.board_code == default_board
            && cached.view_mode == self.view_mode
            && cached.show_archive_subposts == self.show_archive_subposts
            && cached.search_filter == self.search_filter
            && cached.active_poster_id == self.active_poster_id
            && cached.poster_id_filter_only == self.poster_id_filter_only
            && cached.selected_sig == selected_sig
            && cached.you_sig == you_sig
            && cached.filters_sig == filters_sig
        {
            return std::sync::Arc::clone(cached);
        }

        let mut visible_indices = Vec::with_capacity(stream.len());
        let mut visible_you_reply_indices = Vec::new();
        let mut collapsed_stub_reasons = HashMap::new();
        let mut highlighted_post_keys = std::collections::HashSet::new();
        let check_you =
            !self.you_map.flat_you_posts.is_empty() || !self.you_map.by_site_board.is_empty();
        let compiled_search = CompiledSearchFilter::new(&self.search_filter);

        for item in stream.iter() {
            let precleaned_com = idx_data.clean_comments.get(&item.post.no).map(String::as_str);
            if !self.is_post_visible_with_compiled(
                item.post,
                item.board_code,
                self.view_mode,
                &compiled_search,
                precleaned_com,
                filters,
            ) {
                continue;
            }
            if !filters.is_empty() {
                match crate::model::filter::evaluate_post_filter_rules(
                    item.post,
                    item.board_code,
                    filters,
                ) {
                    Some((crate::model::filter::FilterAction::CollapseStub, reason)) => {
                        collapsed_stub_reasons.insert(item.post.stream_key(), reason);
                    }
                    Some((crate::model::filter::FilterAction::Highlight, _)) => {
                        highlighted_post_keys.insert(item.post.stream_key());
                    }
                    _ => {}
                }
            }
            if let Some(ref target_id) = self.active_poster_id
                && item.post.normalized_poster_id() == Some(target_id.as_str())
            {
                highlighted_post_keys.insert(item.post.stream_key());
            }
            visible_indices.push(item.index);
            if check_you
                && (self.is_post_you(item.board_code, item.post)
                    || self.post_quotes_you(item.board_code, item.post))
            {
                visible_you_reply_indices.push(item.index);
            }
        }

        let built = std::sync::Arc::new(StreamVisibilityCache {
            fingerprint: fp,
            board_code: default_board.to_string(),
            view_mode: self.view_mode,
            show_archive_subposts: self.show_archive_subposts,
            search_filter: self.search_filter.clone(),
            active_poster_id: self.active_poster_id.clone(),
            poster_id_filter_only: self.poster_id_filter_only,
            selected_sig,
            you_sig,
            filters_sig,
            visible_indices,
            visible_you_reply_indices,
            collapsed_stub_reasons,
            highlighted_post_keys,
        });

        if let Ok(mut guard) = self.visibility_cache.write() {
            *guard = Some(std::sync::Arc::clone(&built));
        }

        built
    }

    /// Returns the currently cached `StreamVisibilityCache` if its stream fingerprint, view mode,
    /// archive-subpost flag, and search filter match this session (avoiding `board_code`/`filters`
    /// cache thrashing from view-layer body pool syncs), falling back to `stream_visibility("", &[])`.
    pub fn cached_or_default_stream_visibility(&self) -> std::sync::Arc<StreamVisibilityCache> {
        let fp = self.stream_index().fingerprint;
        if fp.0 != 0
            && let Ok(guard) = self.visibility_cache.read()
            && let Some(ref cached) = *guard
            && cached.fingerprint == fp
            && cached.view_mode == self.view_mode
            && cached.show_archive_subposts == self.show_archive_subposts
            && cached.search_filter == self.search_filter
            && cached.active_poster_id == self.active_poster_id
            && cached.poster_id_filter_only == self.poster_id_filter_only
        {
            return std::sync::Arc::clone(cached);
        }
        self.stream_visibility("", &[])
    }

    /// Keeps `PostFocus` (`self.focused_idx`) clamped inside the active scroll viewport
    /// (`[scroll_y, scroll_y + viewport_height]`) across `Thread`, `Container`, `Board`, and `Archive` views,
    /// delegating stream card height estimation to `estimate_fn`.
    pub fn clamp_focus_to_viewport_with_estimator(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        estimate_fn: impl Fn(&Self, &StreamPostRef<'_>, bool, &StreamIndexData) -> f32,
    ) -> bool {
        self.sync_viewport_with_estimator(tab_kind, filters, estimate_fn, true)
    }

    /// Returns cached `Arc<[scry_core::MinimapItem]>` for the current stream, visibility, search,
    /// and `(You)` state, invoking `build_fn` only on cache miss so per-frame minimap projection
    /// during dragging/scrolling is `O(1)` with zero HTML stripping or `String` allocations.
    pub fn cached_or_build_minimap_items(
        &self,
        vis: &StreamVisibilityCache,
        search_active: bool,
        build_fn: impl FnOnce() -> Vec<scry_core::MinimapItem>,
    ) -> std::sync::Arc<[scry_core::MinimapItem]> {
        if let Ok(guard) = self.minimap_items_cache.read()
            && let Some(ref cached) = *guard
            && cached.vis.matches(vis, self.revisions)
            && cached.search_active == search_active
            && (!search_active || cached.search_query == self.in_page_search_query)
        {
            return std::sync::Arc::clone(&cached.items);
        }
        let items: std::sync::Arc<[scry_core::MinimapItem]> = build_fn().into();
        let entry = std::sync::Arc::new(CachedMinimapItems {
            vis: VisibilityCacheIdentity::from_vis(vis, self.revisions),
            search_active,
            search_query: if search_active {
                self.in_page_search_query.clone()
            } else {
                String::new()
            },
            items: std::sync::Arc::clone(&items),
        });
        if let Ok(mut guard) = self.minimap_items_cache.write() {
            *guard = Some(entry);
        }
        items
    }

    fn build_post_stream_raw_bounds_with_vis(
        &self,
        tab_kind: &TabKind,
        vis: &StreamVisibilityCache,
        estimate_fn: impl Fn(&Self, &StreamPostRef<'_>, bool, &StreamIndexData) -> f32,
    ) -> Option<RawBoundsLayout> {
        let stream = self.post_stream(tab_kind)?;
        let is_container = matches!(tab_kind, TabKind::Container);
        let stream_index = self.stream_index();
        let mut raw_bounds: Vec<(usize, f32, f32)> = Vec::with_capacity(vis.visible_indices.len());
        let mut cursor = 12.0f32;
        for &orig_idx in &vis.visible_indices {
            let Some(item) = stream.get(orig_idx) else {
                continue;
            };
            let h = estimate_fn(self, &item, is_container, &stream_index);
            let top = cursor;
            let bottom = cursor + h;
            raw_bounds.push((item.index, top, bottom));
            cursor = bottom + 12.0;
        }
        Some((raw_bounds, cursor.max(1.0)))
    }

    fn build_post_stream_raw_bounds(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        estimate_fn: impl Fn(&Self, &StreamPostRef<'_>, bool, &StreamIndexData) -> f32,
    ) -> Option<RawBoundsLayout> {
        let default_board = match tab_kind {
            TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        let vis = self.stream_visibility(default_board, filters);
        self.build_post_stream_raw_bounds_with_vis(tab_kind, &vis, estimate_fn)
    }

    fn cached_or_build_post_stream_raw_bounds(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        layout_key: HeadlessBoundsLayoutKey,
        estimate_fn: impl Fn(&Self, &StreamPostRef<'_>, bool, &StreamIndexData) -> f32,
    ) -> Option<SharedBoundsLayout> {
        let is_container = matches!(tab_kind, TabKind::Container);
        let default_board = match tab_kind {
            TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        let vis = self.stream_visibility(default_board, filters);
        let viewport_w_px = self.stream.viewport_width.round() as i32;
        let viewport_h_px = self.stream.viewport_height.round() as i32;
        if let Ok(guard) = self.headless_bounds_cache.read()
            && let Some(ref cached) = *guard
            && cached.key.vis.matches(&vis, self.revisions)
            && cached.key.is_container == is_container
            && cached.key.layout_epoch == self.revisions.layout_epoch
            && cached.key.layout == layout_key
            && cached.key.viewport_w_px == viewport_w_px
            && cached.key.viewport_h_px == viewport_h_px
        {
            return Some((std::sync::Arc::clone(&cached.raw_bounds), cached.raw_total_h));
        }
        let (bounds_vec, raw_total_h) =
            self.build_post_stream_raw_bounds_with_vis(tab_kind, &vis, estimate_fn)?;
        let raw_bounds: std::sync::Arc<[(usize, f32, f32)]> = bounds_vec.into();
        let entry = std::sync::Arc::new(CachedHeadlessBounds {
            key: StreamBoundsCacheKey {
                vis: VisibilityCacheIdentity::from_vis(&vis, self.revisions),
                is_container,
                layout_epoch: self.revisions.layout_epoch,
                layout: layout_key,
                viewport_w_px,
                viewport_h_px,
            },
            raw_bounds: std::sync::Arc::clone(&raw_bounds),
            raw_total_h,
        });
        if let Ok(mut guard) = self.headless_bounds_cache.write() {
            *guard = Some(entry);
        }
        Some((raw_bounds, raw_total_h))
    }

    /// Computes per-card bounds via `estimate_fn` (reusing `headless_bounds_cache` when
    /// `layout_key` is provided on non-Gallery post streams) to update `stream.viewport_index_band`
    /// and optionally clamp `focused_idx` when `clamp_focus` is `true`.
    ///
    /// In `ThreadViewMode::Gallery`, multi-column media tiles are used only for focus clamping;
    /// `viewport_index_band` is cleared so the post-space minimap uses uniform pixel-space ratios
    /// rather than multi-column tile bounds.
    pub fn sync_viewport_with_estimator(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        estimate_fn: impl Fn(&Self, &StreamPostRef<'_>, bool, &StreamIndexData) -> f32,
        clamp_focus: bool,
    ) -> bool {
        self.sync_viewport_with_estimator_cached(tab_kind, filters, None, estimate_fn, clamp_focus)
    }

    /// Like [`Self::sync_viewport_with_estimator`], but caches computed post-stream bounds on
    /// `TabSession` keyed by `layout_key` + session revisions so repeated scroll/scrub passes are
    /// `O(log N)` instead of re-estimating every card.
    pub fn sync_viewport_with_estimator_cached(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        layout_key: Option<HeadlessBoundsLayoutKey>,
        estimate_fn: impl Fn(&Self, &StreamPostRef<'_>, bool, &StreamIndexData) -> f32,
        clamp_focus: bool,
    ) -> bool {
        let mut owned_bounds: Vec<(usize, f32, f32)> = Vec::new();
        let mut cached_bounds: Option<std::sync::Arc<[(usize, f32, f32)]>> = None;
        let mut raw_total_h = 0.0f32;
        let is_gallery = self.view_mode == ThreadViewMode::Gallery;

        if is_gallery {
            if let Some(stream) = self.post_stream(tab_kind) {
                let default_board = match tab_kind {
                    TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
                    _ => "",
                };
                use crate::core::geometry::{
                    GALLERY_CARD_OUTER_WIDTH, GRID_CARD_GAP, GRID_VIEWPORT_PADDING,
                };
                let avail_w = self
                    .stream
                    .effective_grid_inner_width(GRID_VIEWPORT_PADDING, GALLERY_CARD_OUTER_WIDTH);
                let cols = scry_core::compute_uniform_grid_columns(
                    avail_w,
                    GALLERY_CARD_OUTER_WIDTH,
                    GRID_CARD_GAP,
                )
                .max(1);
                let tiles = self.visible_gallery_tiles(&stream, default_board, filters);
                for (tile_i, tile) in tiles.iter().enumerate() {
                    let row_idx = tile_i / cols;
                    let top = 16.0 + (row_idx as f32) * 232.0;
                    let bottom = top + 220.0;
                    owned_bounds.push((tile.item.index, top, bottom));
                }
                let total_rows = tiles.len().div_ceil(cols);
                raw_total_h = (32.0 + (total_rows as f32) * 232.0).max(1.0);
            }
        } else if let Some(lkey) = layout_key
            && let Some((arc_bounds, total_h)) =
                self.cached_or_build_post_stream_raw_bounds(tab_kind, filters, lkey, &estimate_fn)
        {
            cached_bounds = Some(arc_bounds);
            raw_total_h = total_h;
        } else if layout_key.is_none()
            && let Some((bounds, total_h)) =
                self.build_post_stream_raw_bounds(tab_kind, filters, &estimate_fn)
        {
            owned_bounds = bounds;
            raw_total_h = total_h;
        } else if let TabKind::View(ChanRoute::Board { board_code, .. }) = tab_kind
            && let Some(index) = self.board_data()
        {
            let mut cursor = 16.0f32;
            for (idx, thread) in index.threads.iter().enumerate() {
                if !is_thread_visible(thread, board_code, &self.search_filter, filters) {
                    continue;
                }
                let h = 220.0 + (thread.replies().len() as f32) * 115.0;
                let top = cursor;
                let bottom = cursor + h;
                owned_bounds.push((idx, top, bottom));
                cursor = bottom + 16.0;
            }
            raw_total_h = cursor.max(1.0);
        }

        let bounds_slice: &[(usize, f32, f32)] = match cached_bounds.as_deref() {
            Some(slice) => slice,
            None => &owned_bounds,
        };

        if clamp_focus {
            let moved = self.clamp_focus_to_bounds(bounds_slice, raw_total_h);
            if is_gallery {
                self.stream.viewport_index_band = None;
            }
            moved
        } else if is_gallery {
            self.stream.viewport_index_band = None;
            false
        } else {
            self.stream
                .update_viewport_index_ratios_from_bounds(bounds_slice, raw_total_h);
            false
        }
    }

    /// Estimates the exact scroll offset `target_y` (along with the cached per-card
    /// `(raw_bounds, raw_total_h)`) needed to bring `target_vis_idx` into view on variable-height
    /// post streams.
    ///
    /// Returns `None` in `Gallery` mode or when no visible post stream is present.
    pub fn estimate_scroll_y_for_visible_index(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        target_vis_idx: usize,
        layout_key: HeadlessBoundsLayoutKey,
        estimate_fn: impl Fn(&Self, &StreamPostRef<'_>, bool, &StreamIndexData) -> f32,
    ) -> Option<EstimatedScrubTarget> {
        if self.view_mode == ThreadViewMode::Gallery {
            return None;
        }
        let (raw_bounds, raw_total_h) =
            self.cached_or_build_post_stream_raw_bounds(tab_kind, filters, layout_key, estimate_fn)?;
        if raw_bounds.is_empty() {
            return None;
        }
        let scale = self.stream.raw_bounds_scale(raw_total_h);
        let total_h = (raw_total_h * scale).max(1.0);
        let vh = if self.stream.viewport_height.is_finite() && self.stream.viewport_height > 0.0 {
            self.stream.viewport_height
        } else {
            700.0
        };
        let max_scroll = (total_h - vh).max(0.0);
        let clamped_idx = target_vis_idx.min(raw_bounds.len() - 1);
        let target_y = if clamped_idx == 0 {
            0.0
        } else {
            (raw_bounds[clamped_idx].1 * scale).clamp(0.0, max_scroll)
        };
        Some(EstimatedScrubTarget {
            target_y,
            raw_bounds,
            raw_total_h,
        })
    }

    /// Returns `true` if `post_no` is tracked as a `(You)` post on the active site in this tab session.
    pub fn is_you_post(&self, post_no: u64) -> bool {
        self.you_map.flat_you_posts.contains_key(&post_no)
    }

    /// Returns the `(SiteId, BoardCode)`-qualified `(You)` map when present.
    pub fn you_posts_for_site_board<'a>(
        &'a self,
        site_id: &crate::model::api::SiteId,
        board_code: &str,
    ) -> Option<&'a HashMap<u64, String>> {
        let clean_b = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        self.you_map
            .by_site_board
            .get(&(site_id.clone(), clean_b))
            .map(std::sync::Arc::as_ref)
    }

    /// Returns the `(SiteId, BoardCode)`-qualified `(You)` map for `post`, preventing cross-site
    /// and cross-board post number collisions (e.g. `4chan:/v/#500` vs `8chan.moe:/v/#500`).
    pub fn you_posts_for_post<'a>(
        &'a self,
        fallback_board: &str,
        post: &Post,
    ) -> &'a HashMap<u64, String> {
        let clean_b = crate::model::archive_store::ArchiveStore::clean_board(
            post.effective_board(fallback_board),
        );
        if let Some(ref post_site) = post.site_id {
            if !clean_b.is_empty()
                && let Some(m) = self
                    .you_map
                    .by_site_board
                    .get(&(post_site.clone(), clean_b))
            {
                return m.as_ref();
            }
            if post_site == &self.you_map.active_site && self.you_map.by_site_board.is_empty() {
                return &self.you_map.flat_you_posts;
            }
            return self.you_map.empty_map.as_ref();
        }
        self.you_posts_for_board("", &clean_b)
            .unwrap_or(&self.you_map.flat_you_posts)
    }

    /// `(SiteId, BoardCode)`-qualified `(You)` check for `post`.
    pub fn is_post_you(&self, fallback_board: &str, post: &Post) -> bool {
        self.you_posts_for_post(fallback_board, post)
            .contains_key(&post.no)
    }

    /// `(SiteId, BoardCode)`-qualified `↩ (You)` quote check for `post`.
    pub fn post_quotes_you(&self, fallback_board: &str, post: &Post) -> bool {
        if post.com.is_none() {
            return false;
        }
        let local_you = self.you_posts_for_post(fallback_board, post);
        let eff_site = post.site_id.as_ref().unwrap_or(&self.you_map.active_site);
        for target in post.extract_quote_targets() {
            match target {
                QuoteTarget::Local(q_no) => {
                    let raw_q = crate::model::api::post::decode_archive_subpost_key(q_no)
                        .map(|(n, _)| n)
                        .unwrap_or(q_no);
                    if local_you.contains_key(&q_no) || local_you.contains_key(&raw_q) {
                        return true;
                    }
                }
                QuoteTarget::CrossThread {
                    board_code: ref qb,
                    thread_no: qt,
                    post_no: qp_opt,
                } => {
                    let q_target = qp_opt.unwrap_or(qt);
                    if post.site_id.is_some() {
                        if self
                            .you_posts_for_site_board(eff_site, qb)
                            .is_some_and(|m| m.contains_key(&q_target))
                        {
                            return true;
                        }
                    } else if self.is_you_post_on_board(fallback_board, qb, q_target) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Returns the `(You)` map for `target_board` when known (`Some(&self.you_posts)` when `target_board`
    /// matches `host_board` or when `host_board` is empty and `cross_board_you_posts` has no override;
    /// otherwise `self.cross_board_you_posts.get(&clean_target)`).
    pub fn you_posts_for_board<'a>(
        &'a self,
        host_board: &str,
        target_board: &str,
    ) -> Option<&'a HashMap<u64, String>> {
        let clean_host = crate::model::archive_store::ArchiveStore::clean_board(host_board);
        let clean_target = crate::model::archive_store::ArchiveStore::clean_board(target_board);
        if clean_target.is_empty() {
            return Some(&self.you_map.flat_you_posts);
        }
        let active_key = (self.you_map.active_site.clone(), clean_target);
        if !clean_host.is_empty() {
            if clean_host == active_key.1 {
                Some(&self.you_map.flat_you_posts)
            } else {
                self.you_map
                    .by_site_board
                    .get(&active_key)
                    .map(std::sync::Arc::as_ref)
            }
        } else if let Some(board_map) = self.you_map.by_site_board.get(&active_key) {
            Some(board_map.as_ref())
        } else if !self.you_map.has_boards_for_site(&self.you_map.active_site) {
            Some(&self.you_map.flat_you_posts)
        } else {
            None
        }
    }

    /// Board-qualified `(You)` check preventing cross-board post number collisions.
    pub fn is_you_post_on_board(&self, host_board: &str, post_board: &str, post_no: u64) -> bool {
        self.you_posts_for_board(host_board, post_board)
            .is_some_and(|m| m.contains_key(&post_no))
    }

    /// Board-qualified `↩ (You)` quote check for inline cross-board and container cards.
    pub fn quotes_you_post_on_board(
        &self,
        host_board: &str,
        post_board: &str,
        post: &Post,
    ) -> bool {
        if post.site_id.is_some() {
            return self.post_quotes_you(post_board, post);
        }
        let clean_host = crate::model::archive_store::ArchiveStore::clean_board(host_board);
        let clean_post_board = crate::model::archive_store::ArchiveStore::clean_board(post_board);
        if clean_post_board.is_empty()
            || (!clean_host.is_empty() && clean_host == clean_post_board)
        {
            return self.quotes_you_post(post);
        }
        if post.com.is_none() {
            return false;
        }
        let board_you = self.you_posts_for_board(host_board, &clean_post_board);
        for target in post.extract_quote_targets() {
            match target {
                QuoteTarget::Local(q_no) => {
                    let raw_q = crate::model::api::post::decode_archive_subpost_key(q_no)
                        .map(|(n, _)| n)
                        .unwrap_or(q_no);
                    if board_you.is_some_and(|m| m.contains_key(&q_no) || m.contains_key(&raw_q)) {
                        return true;
                    }
                }
                QuoteTarget::CrossThread {
                    board_code: ref qb,
                    thread_no: qt,
                    post_no: qp_opt,
                } => {
                    let q_target = qp_opt.unwrap_or(qt);
                    if self.is_you_post_on_board(host_board, qb, q_target) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Returns `true` if `post` contains a local quote (`>>123456`) referencing any `(You)` post.
    pub fn quotes_you_post(&self, post: &Post) -> bool {
        if post.site_id.is_some() && !self.you_map.by_site_board.is_empty() {
            return self.post_quotes_you("", post);
        }
        if self.you_map.flat_you_posts.is_empty() {
            return false;
        }
        if post.com.is_none() {
            return false;
        }
        let idx = self.stream_index();
        if idx.post_index_by_no.contains_key(&post.no) {
            return idx.local_quotes_by_post.get(&post.no).is_some_and(|quotes| {
                quotes
                    .iter()
                    .any(|q_no| self.you_map.flat_you_posts.contains_key(q_no))
            });
        }
        post.extract_quote_targets()
            .into_iter()
            .any(|target| matches!(target, QuoteTarget::Local(q_no) if self.you_map.flat_you_posts.contains_key(&q_no)))
    }

    /// Recomputes `unread_you_count` among the currently unread posts at the tail of `thread_data`.
    pub fn recalculate_unread_you_count(&mut self) -> usize {
        if self.unread_count == 0
            || (self.you_map.flat_you_posts.is_empty() && self.you_map.by_site_board.is_empty())
        {
            self.unread_you_count = 0;
            return 0;
        }
        let Some(thread) = self.thread_data() else {
            self.unread_you_count = 0;
            return 0;
        };
        let total = thread.posts.len();
        let start_idx = total.saturating_sub(self.unread_count);
        let mut count = 0;
        for post in &thread.posts[start_idx..] {
            if self.post_quotes_you("", post) {
                count += 1;
            }
        }
        self.unread_you_count = count;
        count
    }

    /// Opens the Quick Reply / New Thread composer and appends `>>{post_no}` (plus optional quoted selection).
    pub fn quote_post_into_draft(
        &mut self,
        post_no: u64,
        selected_text: Option<&str>,
        default_name: &str,
    ) {
        self.quote_post_with_context_into_draft(post_no, "", 0, selected_text, default_name);
    }

    /// Context-aware post quoting into `self.draft`:
    /// - When the composer is closed OR has empty content (`comment.trim().is_empty()` and no file/clipboard attachment),
    ///   automatically sets `PostDestination::Reply { board_code, thread_no }` (when provided) and inserts `>>{post_no}`.
    /// - When the composer is already open with non-empty content, keeps `PostDestination` locked and inserts
    ///   `>>{post_no}` for same-board targets or `>>>/{post_board}/{post_no}` for cross-board targets.
    pub fn quote_post_with_context_into_draft(
        &mut self,
        post_no: u64,
        post_board: &str,
        post_thread_no: u64,
        selected_text: Option<&str>,
        default_name: &str,
    ) {
        let clean_board = post_board.trim_matches('/').to_string();
        let auto_set_destination = !self.draft.is_open || self.draft.is_content_empty();

        self.draft.is_open = true;
        self.draft.is_collapsed = false;
        self.draft.preview_mode = false;
        self.draft.captcha_focused = false;
        if self.draft.name.is_empty() && !default_name.trim().is_empty() {
            self.draft.name = default_name.to_string();
        }

        if auto_set_destination && !clean_board.is_empty() && post_thread_no > 0 {
            self.draft.set_destination(PostDestination::Reply {
                board_code: clean_board.clone(),
                thread_no: post_thread_no,
            });
        }

        let is_cross_board = !clean_board.is_empty()
            && self
                .draft
                .destination
                .as_ref()
                .is_some_and(|dest| !dest.board_code().eq_ignore_ascii_case(&clean_board));

        let display_no = crate::model::api::post::format_post_key_display(post_no);
        let quote_line = if is_cross_board {
            format!(">>>/{}/{}", clean_board, display_no)
        } else {
            format!(">>{}", display_no)
        };
        if self.draft.comment.is_empty() {
            self.draft.comment_cursor = None;
        }
        let (start_b, end_b) = self.draft.resolved_comment_byte_range();
        let before = &self.draft.comment[..start_b];
        let mut insert_buf = String::new();
        if !before.is_empty() && !before.ends_with('\n') {
            insert_buf.push('\n');
        }
        let dup_at_cursor = before == format!("{quote_line}\n")
            || before.ends_with(&format!("\n{quote_line}\n"));
        if !dup_at_cursor {
            insert_buf.push_str(&quote_line);
            insert_buf.push('\n');
        }
        if let Some(sel) = selected_text {
            let trimmed = sel.trim();
            if !trimmed.is_empty() {
                for line in trimmed.lines() {
                    insert_buf.push_str("> ");
                    insert_buf.push_str(line.trim_end());
                    insert_buf.push('\n');
                }
            }
        }
        self.draft.comment.replace_range(start_b..end_b, &insert_buf);
        let next_b = start_b + insert_buf.len();
        self.draft.comment_cursor = Some((next_b, next_b));
        self.bump_draft_epoch();
    }

    /// Toggles the Quick Reply / New Thread composer open or closed, returning `true` if now open.
    pub fn toggle_quick_reply(&mut self, default_name: &str) -> bool {
        if self.draft.is_open && self.draft.is_collapsed {
            self.draft.is_collapsed = false;
            self.bump_draft_epoch();
            return true;
        }
        self.draft.is_open = !self.draft.is_open;
        self.draft.is_collapsed = false;
        if self.draft.is_open && self.draft.name.is_empty() && !default_name.trim().is_empty() {
            self.draft.name = default_name.to_string();
        }
        self.bump_draft_epoch();
        self.draft.is_open
    }

    /// Opens the inline post deletion confirmation bar for `post_no` if it is a `(You)` post.
    pub fn open_delete_confirmation(
        &mut self,
        post_no: u64,
        board_code: &str,
        has_file: bool,
        default_password: &str,
    ) {
        self.open_delete_confirmation_with_context(
            None,
            None,
            post_no,
            board_code,
            has_file,
            default_password,
        );
    }

    /// Opens the inline post deletion confirmation bar with explicit `(site_id, thread_no)` context
    /// so `8chan.moe` replies in `PrivateTab`s or mixed-site `Container`s retain their parent `thread_no`
    /// and `(SiteId, BoardCode)`-qualified `(You)` password.
    pub fn open_delete_confirmation_with_context(
        &mut self,
        site_id: Option<crate::model::api::SiteId>,
        thread_no: Option<u64>,
        post_no: u64,
        board_code: &str,
        has_file: bool,
        default_password: &str,
    ) {
        let clean_b = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        let eff_site = site_id
            .clone()
            .unwrap_or_else(|| self.you_map.active_site.clone());
        let site_board_pwd = (!clean_b.is_empty())
            .then(|| {
                self.you_map
                    .by_site_board
                    .get(&(eff_site.clone(), clean_b.clone()))
                    .and_then(|m| m.get(&post_no).cloned())
            })
            .flatten();
        let is_you = site_board_pwd.is_some()
            || (eff_site == self.you_map.active_site && self.is_you_post(post_no));
        if !is_you {
            return;
        }
        if let Some(prev) = self.delete_confirm.as_ref().map(|d| d.post_no)
            && prev != post_no
        {
            self.invalidate_post_layout(prev);
        }
        let pwd = site_board_pwd
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                (eff_site == self.you_map.active_site)
                    .then(|| {
                        self.you_map
                            .flat_you_posts
                            .get(&post_no)
                            .filter(|s| !s.trim().is_empty())
                            .cloned()
                    })
                    .flatten()
            })
            .unwrap_or_else(|| default_password.to_string());
        let resolved_thread = thread_no.or_else(|| self.lookup_loaded_thread_no_for_post(post_no));
        self.delete_confirm = Some(DeleteConfirmationState {
            site_id,
            thread_no: resolved_thread,
            post_no,
            board_code: board_code.trim_matches('/').to_string(),
            has_file,
            password: pwd,
            is_deleting: false,
            error: None,
        });
        self.invalidate_post_layout(post_no);
    }

    pub(super) fn lookup_loaded_thread_no_for_post(&self, post_no: u64) -> Option<u64> {
        match &self.route {
            RouteSession::Thread(ts) => ts.thread.as_ref().and_then(|t| {
                t.find_post(post_no)
                    .map(|p| if p.resto > 0 { p.resto } else { p.no })
                    .or_else(|| t.op().map(|op| op.no))
            }),
            RouteSession::ContainerMerged(ms) => ms
                .posts
                .iter()
                .find(|i| i.post.no == post_no || i.post.stream_key() == post_no)
                .map(|i| i.thread_no),
            RouteSession::Board(bs) => bs.page.as_ref().and_then(|idx| {
                idx.threads.iter().find_map(|pt| {
                    pt.find_post(post_no)
                        .and_then(|_| pt.op().map(|op| op.no))
                })
            }),
            _ => None,
        }
    }

    pub fn cancel_delete_confirmation(&mut self) {
        if let Some(prev) = self.delete_confirm.take() {
            self.invalidate_post_layout(prev.post_no);
        }
    }

    pub fn set_delete_password(&mut self, pwd: String) {
        if let Some(ref mut del) = self.delete_confirm {
            del.password = pwd;
        }
    }

    /// Validates and transitions `self.delete_confirm` into `is_deleting = true`, returning the `DeletePostRequest`.
    pub fn prepare_delete_request(&mut self, image_only: bool) -> Option<DeletePostRequest> {
        let post_no = self.delete_confirm.as_ref()?.post_no;
        if self.delete_confirm.as_ref().is_some_and(|d| d.is_deleting) {
            return None;
        }
        let fallback_thread_no = self.lookup_loaded_thread_no_for_post(post_no);
        let req = {
            let del = self.delete_confirm.as_mut()?;
            del.is_deleting = true;
            del.error = None;
            let eff_thread = del.thread_no.or(fallback_thread_no);
            del.thread_no = eff_thread;
            DeletePostRequest {
                board: del.board_code.clone(),
                thread_no: eff_thread,
                post_no: del.post_no,
                password: del.password.clone(),
                image_only: image_only && del.has_file,
            }
        };
        self.invalidate_post_layout(post_no);
        Some(req)
    }

    /// Applies the result of a `mode=usrdel` post deletion to `delete_confirm`, `thread_data`, and `merged_posts`.
    /// Returns `true` if the deletion succeeded.
    pub fn apply_delete_outcome(
        &mut self,
        post_no: u64,
        image_only: bool,
        result: Result<(), String>,
    ) -> bool {
        match result {
            Ok(()) => {
                self.delete_confirm = None;
                match &mut self.route {
                    RouteSession::Thread(ts) => {
                        if let Some(ref mut thread) = ts.thread
                            && let Some(post) = thread.posts.iter_mut().find(|p| p.no == post_no)
                        {
                            if image_only {
                                post.filedeleted = Some(1);
                            } else {
                                post.deleted = Some(1);
                            }
                        }
                    }
                    RouteSession::ContainerMerged(ms) => {
                        if let Some(item) = ms.posts.iter_mut().find(|i| i.post.no == post_no) {
                            if image_only {
                                item.post.filedeleted = Some(1);
                            } else {
                                item.post.deleted = Some(1);
                            }
                        }
                    }
                    _ => {}
                }
                self.bump_stream_items_epoch();
                self.bump_comments_for_posts(&[post_no]);
                true
            }
            Err(err) => {
                if let Some(ref mut del) = self.delete_confirm {
                    del.is_deleting = false;
                    del.error = Some(err);
                }
                self.invalidate_post_layout(post_no);
                false
            }
        }
    }

    /// Records a live in-session `(You)` post so background SQLite merges never overwrite it.
    pub fn record_live_you_post(
        &mut self,
        board_code: Option<&str>,
        post_no: u64,
        password: &str,
    ) {
        let site = self.you_map.active_site.clone();
        self.record_live_you_post_for_site(&site, board_code, post_no, password);
    }

    pub fn record_live_you_post_for_site(
        &mut self,
        site_id: &crate::model::api::SiteId,
        board_code: Option<&str>,
        post_no: u64,
        password: &str,
    ) {
        let clean_b = board_code
            .map(crate::model::archive_store::ArchiveStore::clean_board)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.thread_data()
                    .and_then(|t| t.find_post(post_no).or_else(|| t.op()))
                    .and_then(|p| {
                        (p.site_id.as_ref().is_none_or(|s| s == site_id))
                            .then_some(p.origin_board.as_deref())
                            .flatten()
                    })
                    .map(crate::model::archive_store::ArchiveStore::clean_board)
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| {
                let mut iter = self
                    .you_map
                    .by_site_board
                    .keys()
                    .filter(|(s, _)| s == site_id)
                    .map(|(_, b)| b.clone());
                let first = iter.next()?;
                iter.next().is_none().then_some(first)
            });
        self.you_map
            .explicitly_unmarked
            .remove(&(site_id.clone(), None, post_no));
        if let Some(ref cb) = clean_b {
            self.you_map
                .explicitly_unmarked
                .remove(&(site_id.clone(), Some(cb.clone()), post_no));
        }
        self.you_map.explicitly_marked.insert(
            (site_id.clone(), clean_b.clone(), post_no),
            password.to_string(),
        );
        if site_id == &self.you_map.active_site {
            self.you_map
                .flat_you_posts
                .insert(post_no, password.to_string());
        }
        if let Some(ref cb) = clean_b {
            let key = (site_id.clone(), cb.clone());
            let bm_arc = self
                .you_map
                .by_site_board
                .entry(key)
                .or_insert_with(|| std::sync::Arc::new(HashMap::new()));
            std::sync::Arc::make_mut(bm_arc).insert(post_no, password.to_string());
        }
        if let Some(affected) = self.affected_posts_for_you_change(post_no) {
            self.bump_comments_for_posts(&affected);
        } else {
            self.bump_all_comments_and_layouts();
        }
    }

    /// Applies the result of a post/thread submission to `you_posts` and `draft`.
    pub fn apply_submission_outcome(
        &mut self,
        result: Result<&PostSubmissionOutcome, String>,
        password: &str,
        is_pinned: bool,
    ) {
        match result {
            Ok(outcome) => {
                if outcome.post_no > 0 {
                    self.record_live_you_post(Some(&outcome.board), outcome.post_no, password);
                }
                let stay_open = is_pinned || self.draft.keep_open;
                self.draft.clear_after_submit();
                self.draft.is_open = stay_open;
                self.draft.status_info = if outcome.post_no > 0 {
                    Some(format!("✓ Posted #{}!", outcome.post_no))
                } else {
                    Some("✓ Post submitted!".to_string())
                };
                self.bump_draft_epoch();
            }
            Err(err) => {
                self.draft.is_submitting = false;
                self.draft.status_error = Some(err);
                self.bump_draft_epoch();
            }
        }
    }

    /// Updates `you_posts`, clears `delete_confirm` if `post_no` was unmarked, and recalculates unread `(You)` counts.
    pub fn apply_you_post_toggle(&mut self, post_no: u64, is_you: bool, password: &str) {
        self.apply_you_post_toggle_on_board(None, post_no, is_you, password);
    }

    /// Board-aware `(You)` toggle recording explicit session marks/unmarks so in-flight background SQLite fetches preserve them.
    pub fn apply_you_post_toggle_on_board(
        &mut self,
        board_code: Option<&str>,
        post_no: u64,
        is_you: bool,
        password: &str,
    ) {
        let site = self.you_map.active_site.clone();
        self.apply_you_post_toggle_for_site(&site, board_code, post_no, is_you, password);
    }

    pub fn apply_you_post_toggle_for_site(
        &mut self,
        site_id: &crate::model::api::SiteId,
        board_code: Option<&str>,
        post_no: u64,
        is_you: bool,
        password: &str,
    ) {
        if is_you {
            self.record_live_you_post_for_site(site_id, board_code, post_no, password);
        } else {
            let clean_b = board_code
                .map(crate::model::archive_store::ArchiveStore::clean_board)
                .filter(|s| !s.is_empty());
            if site_id == &self.you_map.active_site {
                self.you_map.flat_you_posts.remove(&post_no);
            }
            self.you_map
                .explicitly_marked
                .remove(&(site_id.clone(), None, post_no));
            if let Some(ref cb) = clean_b {
                self.you_map
                    .explicitly_marked
                    .remove(&(site_id.clone(), Some(cb.clone()), post_no));
            } else {
                self.you_map
                    .explicitly_marked
                    .retain(|(s, _, no), _| !(s == site_id && *no == post_no));
            }
            self.you_map
                .explicitly_unmarked
                .insert((site_id.clone(), clean_b.clone(), post_no));

            if let Some(cb) = clean_b {
                let key = (site_id.clone(), cb);
                if let Some(bm_arc) = self.you_map.by_site_board.get_mut(&key) {
                    std::sync::Arc::make_mut(bm_arc).remove(&post_no);
                }
            } else {
                for ((s, _cb), bm_arc) in &mut self.you_map.by_site_board {
                    if s == site_id && bm_arc.contains_key(&post_no) {
                        std::sync::Arc::make_mut(bm_arc).remove(&post_no);
                    }
                }
            }
            if self
                .delete_confirm
                .as_ref()
                .map(|d| d.post_no == post_no)
                .unwrap_or(false)
            {
                self.delete_confirm = None;
            }
            if let Some(affected) = self.affected_posts_for_you_change(post_no) {
                self.bump_comments_for_posts(&affected);
            } else {
                self.bump_all_comments_and_layouts();
            }
        }
        self.recalculate_unread_you_count();
    }

    /// Merges a single board's background SQLite `(You)` map with live `TabSession` `(You)` marks/unmarks and `GhostPost`s.
    pub fn merge_single_board_you_posts(
        &mut self,
        board_code: &str,
        db_you: HashMap<u64, String>,
    ) -> bool {
        let mut per_board = HashMap::with_capacity(1);
        per_board.insert(
            crate::model::archive_store::ArchiveStore::clean_board(board_code),
            db_you,
        );
        self.merge_background_you_posts(per_board)
    }

    /// Merges per-board background SQLite `(You)` maps for `active_site` into `self.you_map`.
    pub fn merge_background_you_posts(
        &mut self,
        per_board_db_you: HashMap<String, HashMap<u64, String>>,
    ) -> bool {
        let active_site = self.you_map.active_site.clone();
        let mapped: HashMap<(crate::model::api::SiteId, String), HashMap<u64, String>> =
            per_board_db_you
                .into_iter()
                .map(|(b, m)| ((active_site.clone(), b), m))
                .collect();
        self.merge_site_board_you_posts(mapped)
    }

    /// Merges `(SiteId, BoardCode)`-qualified SQLite `(You)` maps into [`YouPostMap`] while
    /// preserving live `ToggleYou` additions/removals, in-flight post submissions, and `GhostPost`s.
    pub fn merge_site_board_you_posts(
        &mut self,
        per_site_board_db_you: HashMap<
            (crate::model::api::SiteId, String),
            HashMap<u64, String>,
        >,
    ) -> bool {
        let active_site = self.you_map.active_site.clone();
        let mut ghost_ids: std::collections::HashSet<(crate::model::api::SiteId, u64)> =
            std::collections::HashSet::new();
        if let Some(td) = self.thread_data() {
            for p in &td.posts {
                if p.is_deleted() {
                    let s = p.site_id.clone().unwrap_or_else(|| active_site.clone());
                    ghost_ids.insert((s, p.no));
                }
            }
        }
        for item in self.merged_posts() {
            if item.post.is_deleted() {
                ghost_ids.insert((item.site_id.clone(), item.post.no));
            }
        }

        let mut next_flat = HashMap::new();
        for (&no, pwd) in &self.you_map.flat_you_posts {
            let was_db = self
                .you_map
                .db_synced
                .iter()
                .any(|(s, _, dno)| s == &active_site && *dno == no);
            if (!was_db || ghost_ids.contains(&(active_site.clone(), no)))
                && !self.you_map.is_unmarked(&active_site, None, no)
            {
                next_flat.insert(no, pwd.clone());
            }
        }

        let mut new_db_synced = std::collections::HashSet::new();
        let mut cross_changed = false;

        for ((site, board), db_map) in per_site_board_db_you {
            let clean_b = crate::model::archive_store::ArchiveStore::clean_board(&board);
            if clean_b.is_empty() {
                continue;
            }
            for &no in db_map.keys() {
                new_db_synced.insert((site.clone(), clean_b.clone(), no));
            }
            let mut effective_board_map = HashMap::with_capacity(db_map.len());
            if let Some(prev_bm) = self.you_map.by_site_board.get(&(site.clone(), clean_b.clone()))
            {
                for (&no, pwd) in prev_bm.as_ref() {
                    if ghost_ids.contains(&(site.clone(), no))
                        && !self.you_map.is_unmarked(&site, Some(&clean_b), no)
                    {
                        effective_board_map.insert(no, pwd.clone());
                    }
                }
            }
            for (no, pwd) in db_map {
                if !self.you_map.is_unmarked(&site, Some(&clean_b), no) {
                    effective_board_map
                        .entry(no)
                        .and_modify(|existing| {
                            if existing.is_empty() && !pwd.is_empty() {
                                *existing = pwd.clone();
                            }
                        })
                        .or_insert(pwd);
                }
            }
            for ((msite, opt_b, mno), pwd) in &self.you_map.explicitly_marked {
                if msite == &site && opt_b.as_deref().is_none_or(|eb| eb == clean_b) {
                    effective_board_map.insert(*mno, pwd.clone());
                }
            }
            if site == active_site {
                for (&no, pwd) in &effective_board_map {
                    if !self.you_map.is_unmarked(&site, Some(&clean_b), no) {
                        next_flat
                            .entry(no)
                            .and_modify(|existing| {
                                if existing.is_empty() && !pwd.is_empty() {
                                    *existing = pwd.clone();
                                }
                            })
                            .or_insert_with(|| pwd.clone());
                    }
                }
            }
            let effective_arc = std::sync::Arc::new(effective_board_map);
            let prev = self
                .you_map
                .by_site_board
                .insert((site.clone(), clean_b), std::sync::Arc::clone(&effective_arc));
            if prev.as_ref().is_none_or(|p| **p != *effective_arc) {
                cross_changed = true;
            }
        }

        for ((msite, _opt_b, mno), pwd) in &self.you_map.explicitly_marked {
            if msite == &active_site {
                next_flat.insert(*mno, pwd.clone());
            }
        }
        for (usite, _opt_b, uno) in &self.you_map.explicitly_unmarked {
            if usite == &active_site {
                next_flat.remove(uno);
            }
        }

        self.you_map.db_synced = new_db_synced;
        let you_changed = self.you_map.flat_you_posts != next_flat;
        self.you_map.flat_you_posts = next_flat;
        self.you_posts_loaded = true;
        self.recalculate_unread_you_count();
        if you_changed || cross_changed {
            self.bump_all_comments_and_layouts();
        }
        you_changed || cross_changed
    }

    /// Preserves any in-memory `GhostPost`s (`deleted` / `filedeleted`) or posts present in `self.thread_data()`
    /// for the same OP thread that were absent from an in-flight background `incoming` fetch.
    pub fn merge_in_flight_ghost_posts(&self, incoming: Thread) -> Thread {
        let Some(existing) = self.thread_data() else {
            return incoming;
        };
        let existing_op = existing.op().map(|p| p.no).unwrap_or(0);
        let incoming_op = incoming.op().map(|p| p.no).unwrap_or(0);
        if existing_op == 0 || existing_op != incoming_op {
            return incoming;
        }

        let needs_merge = existing.posts.iter().any(|ep| {
            let found = incoming.find_post(ep.stream_key());
            match found {
                None => ep.subnum == 0,
                Some(ip) => {
                    (ep.is_deleted() && !ip.is_deleted())
                        || (ep.filedeleted == Some(1) && ip.filedeleted != Some(1))
                }
            }
        });

        if !needs_merge {
            return incoming;
        }

        let merged = existing.merge_with_remote(&incoming);
        merged.warm_index();
        merged
    }

    /// Returns `true` if `record` is visible in the current `ArchiveView` (`archive_full_media_only` + `search_filter`).
    pub fn is_archive_record_visible_in_view(&self, record: &ArchivedThreadRecord) -> bool {
        is_archive_record_visible_with_options(
            record,
            &self.search_filter,
            self.archive_full_media_only(),
        )
    }

    pub(super) fn stream_item_len(&self, tab_kind: &TabKind, filters: &[FilterRule]) -> usize {
        if let Some(stream) = self.post_stream(tab_kind) {
            return stream.len();
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { .. }) => self
                .board_data()
                .map(|index| index.threads.len())
                .unwrap_or(0),
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                self.visible_catalog_threads(board_code, filters).len()
            }
            _ => 0,
        }
    }

    pub(super) fn is_stream_item_visible(
        &self,
        idx: usize,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> bool {
        if let Some(stream) = self.post_stream(tab_kind) {
            return stream
                .get(idx)
                .is_some_and(|item| self.is_post_visible_in_tab(item.post, item.board_code, filters));
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => self
                .board_data()
                .and_then(|index| index.threads.get(idx))
                .is_some_and(|t| is_thread_visible(t, board_code, &self.search_filter, filters)),
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                idx < self.visible_catalog_threads(board_code, filters).len()
            }
            _ => false,
        }
    }

    pub(super) fn stream_item_id_at(
        &self,
        idx: usize,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<u64> {
        if let Some(stream) = self.post_stream(tab_kind) {
            return stream.get(idx).map(|item| item.post.stream_key());
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => self
                .board_data()
                .and_then(|index| index.threads.get(idx))
                .and_then(|t| t.op())
                .map(|op| {
                    crate::core::geometry::stream_item_cache_key(
                        crate::model::api::BoardSpec::is_multiboard_code(board_code),
                        op.effective_board(board_code),
                        op.no,
                    )
                }),
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => self
                .visible_catalog_threads(board_code, filters)
                .get(idx)
                .map(|t| t.stream_item_key(board_code)),
            _ => None,
        }
    }

    pub(super) fn first_visible_stream_idx(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<usize> {
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container) {
            let default_board = match tab_kind {
                TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
                _ => "",
            };
            return self
                .stream_visibility(default_board, filters)
                .visible_indices
                .first()
                .copied();
        }
        let len = self.stream_item_len(tab_kind, filters);
        (0..len).find(|&i| self.is_stream_item_visible(i, tab_kind, filters))
    }

    pub(super) fn last_visible_stream_idx(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<usize> {
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container) {
            let default_board = match tab_kind {
                TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
                _ => "",
            };
            return self
                .stream_visibility(default_board, filters)
                .visible_indices
                .last()
                .copied();
        }
        let len = self.stream_item_len(tab_kind, filters);
        (0..len).rfind(|&i| self.is_stream_item_visible(i, tab_kind, filters))
    }

    /// Looks up a post by its `post_no` (or synthetic cross-thread child key) together with its
    /// `(thread_no, board_code)` context across `Thread`, `Container`, `Board`, and `Archive` tabs.
    pub fn post_with_context_by_no(
        &self,
        tab_kind: &TabKind,
        post_no: u64,
    ) -> Option<(Post, u64, String)> {
        if crate::model::api::post::is_cross_thread_child_key(post_no) {
            return self
                .cross_post_by_child_key(post_no)
                .map(|(p, t_no, b)| (p.clone(), t_no, b.to_string()));
        }
        if let Some(stream) = self.post_stream(tab_kind) {
            let item = stream.find_by_no(post_no)?;
            return Some((item.post.clone(), item.thread_no, item.board_code.to_string()));
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                let index = self.board_data()?;
                index.threads.iter().find_map(|t| {
                    let op_no = t.op().map(|o| o.no).unwrap_or(post_no);
                    t.find_post(post_no).map(|p| {
                        let eff_b = p.effective_board(board_code).to_string();
                        (p.clone(), op_no, eff_b)
                    })
                })
            }
            _ => None,
        }
    }

    /// Returns `true` if `post` is visible under the specified `mode`, taking `self.selected_posts`,
    /// `self.search_filter`, and `filters` into account.
    pub fn is_post_visible_with_mode(
        &self,
        post: &Post,
        board_code: &str,
        mode: ThreadViewMode,
        filters: &[FilterRule],
    ) -> bool {
        if !self.show_archive_subposts && post.is_archive_subpost() {
            return false;
        }
        if self.poster_id_filter_only
            && let Some(ref target_id) = self.active_poster_id
            && post.normalized_poster_id() != Some(target_id.as_str())
        {
            return false;
        }
        if mode == ThreadViewMode::SelectedOnly
            && !self.stream.is_card_selected(post.stream_key())
            && !self.stream.is_card_selected(post.no)
        {
            return false;
        }
        is_post_visible(post, board_code, mode, &self.search_filter, filters)
    }

    /// Fast variant of [`Self::is_post_visible_with_mode`] accepting a pre-compiled
    /// [`CompiledSearchFilter`] and optional pre-cleaned comment from [`StreamIndexData`].
    pub(crate) fn is_post_visible_with_compiled(
        &self,
        post: &Post,
        board_code: &str,
        mode: ThreadViewMode,
        compiled_search: &CompiledSearchFilter,
        precleaned_com: Option<&str>,
        filters: &[FilterRule],
    ) -> bool {
        if !self.show_archive_subposts && post.is_archive_subpost() {
            return false;
        }
        if self.poster_id_filter_only
            && let Some(ref target_id) = self.active_poster_id
            && post.normalized_poster_id() != Some(target_id.as_str())
        {
            return false;
        }
        if mode == ThreadViewMode::SelectedOnly
            && !self.stream.is_card_selected(post.stream_key())
            && !self.stream.is_card_selected(post.no)
        {
            return false;
        }
        is_post_visible_compiled(
            post,
            board_code,
            mode,
            compiled_search,
            precleaned_com,
            filters,
        )
    }

    /// Returns `true` if `post` is visible in this tab's active `view_mode`.
    pub fn is_post_visible_in_tab(
        &self,
        post: &Post,
        board_code: &str,
        filters: &[FilterRule],
    ) -> bool {
        self.is_post_visible_with_mode(post, board_code, self.view_mode, filters)
    }

    /// Resolves the currently focused post (preferring `stream.sub_focus` when inside an inline
    /// nested reply, otherwise `focused_idx` with fallback to the first visible post) along with its
    /// `(thread_no, board_code)` context across all 5 `TabKind` views.
    pub fn focused_post_with_context(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(Post, u64, String)> {
        if let Some(stream) = self.post_stream(tab_kind) {
            let item = if let Some(nested_path) = self.focused_nested_path()
                && let Some(&target_no) = nested_path.last()
            {
                if crate::model::api::post::is_cross_thread_child_key(target_no) {
                    return self
                        .cross_post_by_child_key(target_no)
                        .map(|(p, t_no, b)| (p.clone(), t_no, b.to_string()));
                }
                stream.find_by_no(target_no)?
            } else {
                stream
                    .get(self.stream.focused_idx)
                    .filter(|i| self.is_post_visible_in_tab(i.post, i.board_code, filters))
                    .or_else(|| {
                        stream
                            .iter()
                            .find(|i| self.is_post_visible_in_tab(i.post, i.board_code, filters))
                    })?
            };
            return Some((item.post.clone(), item.thread_no, item.board_code.to_string()));
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                let index = self.board_data()?;
                let thread = index
                    .threads
                    .get(self.stream.focused_idx)
                    .filter(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    .or_else(|| {
                        index
                            .threads
                            .iter()
                            .find(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    })?;
                let op = thread.op()?;
                let post = if let Some(nested_path) = self.focused_nested_path()
                    && let Some(&target_no) = nested_path.last()
                {
                    thread.find_post(target_no).unwrap_or(op)
                } else {
                    op
                };
                let eff_b = post.effective_board(op.effective_board(board_code)).to_string();
                Some((post.clone(), op.no, eff_b))
            }
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                let visible = self.visible_catalog_threads(board_code, filters);
                let ct = visible
                    .get(self.stream.focused_idx)
                    .or_else(|| visible.first())?;
                let eff_b = ct.effective_board(board_code).to_string();
                let post = Post {
                    no: ct.no,
                    tim: ct.tim,
                    ext: ct.ext.clone(),
                    time: ct.time,
                    com: ct.com.clone(),
                    sub: ct.sub.clone(),
                    site_id: ct.site_id.clone(),
                    origin_board: Some(eff_b.clone()),
                    ..Default::default()
                };
                Some((post, ct.no, eff_b))
            }
            _ => None,
        }
    }

    /// Returns `true` when `path` refers to the currently focused ("selected") post or
    /// nested/preview reply in `tab_kind`.
    pub fn is_focused_media_path(
        &self,
        tab_kind: &TabKind,
        path: &[u64],
        filters: &[FilterRule],
    ) -> bool {
        if path.is_empty() {
            return false;
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            if let Some(nested_path) = self.focused_nested_path() {
                return path == nested_path
                    || (path.len() == 1 && nested_path.last() == path.first());
            }
            return path.len() == 1
                && self
                    .focused_post_with_context(tab_kind, filters)
                    .is_some_and(|(p, _, _)| p.no == path[0]);
        }
        if let Some(nested_path) = self.focused_nested_path() {
            return path == nested_path;
        }
        path.len() == 1
            && self
                .focused_post_with_context(tab_kind, filters)
                .is_some_and(|(p, _, _)| p.stream_key() == path[0])
    }

}
