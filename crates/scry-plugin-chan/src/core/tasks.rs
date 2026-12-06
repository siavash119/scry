//! Toolkit-free asynchronous Tokio tasks (`PluginTask<Message>`) backed by [`ScopedChanRepo`] and [`MaintenanceRepo`].

use std::collections::HashMap;

use scry_runtime::PluginTask;

use crate::core::message::{IngestionPhase, Message};
use crate::model::api::RequestPriority;
use crate::model::api::post::Thread;
use crate::model::repository::{ChanRepository, MaintenanceRepo, ScopedChanRepo};
use crate::model::tab::{ChildThreadInfo, TabId, TabKind};

pub fn load_board_initial(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
    page: u32,
    stale_after_mins: u32,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move {
            repo.load_board_cached_or_remote(&clean_b, page, stale_after_mins)
                .await
        },
        move |(phase, result)| Message::PreparedBoardLoaded {
            tab_id,
            board_code: b_for_msg,
            page,
            phase,
            result,
        },
    )
}

pub fn fetch_board_remote(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
    page: u32,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move { repo.fetch_board_prepared(&clean_b, page).await },
        move |result| Message::PreparedBoardLoaded {
            tab_id,
            board_code: b_for_msg,
            page,
            phase: IngestionPhase::RemoteSynced,
            result,
        },
    )
}

pub fn load_catalog_initial(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
    stale_after_mins: u32,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move {
            repo.load_catalog_cached_or_remote(&clean_b, stale_after_mins)
                .await
        },
        move |(phase, result)| Message::PreparedCatalogLoaded {
            tab_id,
            board_code: b_for_msg,
            phase,
            result,
        },
    )
}

pub fn fetch_catalog_remote(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move { repo.fetch_catalog_prepared(&clean_b).await },
        move |result| Message::PreparedCatalogLoaded {
            tab_id,
            board_code: b_for_msg,
            phase: IngestionPhase::RemoteSynced,
            result,
        },
    )
}

pub fn load_thread_initial(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move { repo.load_thread_cached_or_remote(&clean_b, thread_no).await },
        move |(phase, result)| Message::PreparedThreadLoaded {
            tab_id,
            board_code: b_for_msg,
            thread_no,
            is_auto_update: false,
            phase,
            result,
        },
    )
}

pub fn load_thread_restored_background(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    allow_remote_poll: bool,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move {
            repo.load_restored_thread_background(&clean_b, thread_no, allow_remote_poll)
                .await
        },
        move |opt| match opt {
            Some((phase, result)) => Message::PreparedThreadLoaded {
                tab_id,
                board_code: b_for_msg,
                thread_no,
                is_auto_update: true,
                phase,
                result,
            },
            None => Message::Noop,
        },
    )
}

pub fn fetch_thread(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
) -> PluginTask<Message> {
    fetch_thread_with_existing(repo, None, tab_id, board_code, thread_no)
}

pub fn archive_thread_task(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    thread: Option<Thread>,
    trigger_full_media: bool,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move { repo.archive_thread(&clean_b, thread_no, thread).await },
        move |res| match res {
            Ok(is_fully_archived) => Message::ThreadArchiveToggled {
                tab_id,
                board_code: b_for_msg,
                thread_no,
                is_archived: true,
                is_fully_archived,
                trigger_full_media,
                result: Ok(()),
            },
            Err(e) => Message::ThreadArchiveToggled {
                tab_id,
                board_code: b_for_msg,
                thread_no,
                is_archived: false,
                is_fully_archived: false,
                trigger_full_media: false,
                result: Err(e),
            },
        },
    )
}

pub fn unarchive_thread_task(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    policy: scry_core::RetentionPolicy,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move { repo.unarchive_thread(&clean_b, thread_no, policy).await },
        move |res| Message::ThreadArchiveToggled {
            tab_id,
            board_code: b_for_msg,
            thread_no,
            is_archived: false,
            is_fully_archived: false,
            trigger_full_media: false,
            result: res,
        },
    )
}

pub fn archive_thread_full_media_task(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    thread: Thread,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move { repo.archive_thread_full_media(&clean_b, thread_no, thread).await },
        move |result| Message::ThreadFullMediaArchived {
            tab_id,
            board_code: b_for_msg,
            thread_no,
            result,
        },
    )
}

pub fn fetch_thread_with_existing(
    repo: ScopedChanRepo,
    existing_in_ram: Option<Thread>,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
) -> PluginTask<Message> {
    fetch_thread_with_existing_and_mode(
        repo,
        existing_in_ram,
        tab_id,
        board_code,
        thread_no,
        RequestPriority::Interactive,
        false,
        false,
    )
}

pub fn fetch_thread_with_existing_and_opt_out(
    repo: ScopedChanRepo,
    existing_in_ram: Option<Thread>,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    explicitly_unarchived: bool,
) -> PluginTask<Message> {
    fetch_thread_with_existing_and_mode(
        repo,
        existing_in_ram,
        tab_id,
        board_code,
        thread_no,
        RequestPriority::Interactive,
        false,
        explicitly_unarchived,
    )
}

pub fn fetch_thread_auto_update(
    repo: ScopedChanRepo,
    existing_in_ram: Option<Thread>,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    priority: RequestPriority,
) -> PluginTask<Message> {
    fetch_thread_auto_update_with_opt_out(
        repo,
        existing_in_ram,
        tab_id,
        board_code,
        thread_no,
        priority,
        false,
    )
}

pub fn fetch_thread_auto_update_with_opt_out(
    repo: ScopedChanRepo,
    existing_in_ram: Option<Thread>,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    priority: RequestPriority,
    explicitly_unarchived: bool,
) -> PluginTask<Message> {
    fetch_thread_with_existing_and_mode(
        repo,
        existing_in_ram,
        tab_id,
        board_code,
        thread_no,
        priority,
        true,
        explicitly_unarchived,
    )
}

#[allow(clippy::too_many_arguments)]
fn fetch_thread_with_existing_and_mode(
    repo: ScopedChanRepo,
    existing_in_ram: Option<Thread>,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    priority: RequestPriority,
    is_auto_update: bool,
    explicitly_unarchived: bool,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move {
            repo.fetch_thread_prepared_with_opt_out(
                &clean_b,
                thread_no,
                existing_in_ram,
                priority,
                explicitly_unarchived,
            )
                .await
        },
        move |result| Message::PreparedThreadLoaded {
            tab_id,
            board_code: b_for_msg,
            thread_no,
            is_auto_update,
            phase: IngestionPhase::RemoteSynced,
            result,
        },
    )
}

pub fn fetch_thread_from_post_url(
    repo: ScopedChanRepo,
    tab_id: TabId,
    board_code: &str,
    post_no: u64,
) -> PluginTask<Message> {
    let clean_b = ChanRepository::clean_board(board_code);
    PluginTask::perform(
        async move { repo.resolve_post_url_thread_prepared(&clean_b, post_no).await },
        move |(board_code, resolved_thread_no, result)| Message::PreparedArchivePostThreadResolved {
            tab_id,
            board_code,
            post_no,
            resolved_thread_no,
            result,
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub fn resolve_and_fetch_cross_quote(
    repo: ScopedChanRepo,
    tab_id: TabId,
    child_key: u64,
    board_code: String,
    known_thread_no: Option<u64>,
    post_key: u64,
    existing_in_ram: Option<Thread>,
    force_refresh: bool,
    priority: RequestPriority,
) -> PluginTask<Message> {
    let site_id = repo.site_id().clone();
    PluginTask::perform(
        async move {
            repo.resolve_and_fetch_cross_quote_prepared(
                &board_code,
                known_thread_no,
                post_key,
                existing_in_ram,
                force_refresh,
                priority,
            )
            .await
        },
        move |(board_code, outcome)| Message::CrossQuoteResolved {
            tab_id,
            site_id,
            child_key,
            board_code,
            post_key,
            outcome,
        },
    )
}

pub fn resolve_cross_thread_right_click(
    repo: ScopedChanRepo,
    source_tab_id: TabId,
    board_code: String,
    post_key: u64,
) -> PluginTask<Message> {
    let site_id = repo.site_id().clone();
    PluginTask::perform(
        async move {
            repo.resolve_post_thread_no(&board_code, post_key, RequestPriority::Interactive)
                .await
        },
        move |(board_code, resolved_thread_no)| Message::CrossThreadRightClickResolved {
            source_tab_id,
            site_id,
            board_code,
            post_key,
            resolved_thread_no,
        },
    )
}

pub fn load_container_initial(
    repo: ScopedChanRepo,
    target_tab_id: TabId,
    threads: Vec<ChildThreadInfo>,
    in_ram: HashMap<TabId, Thread>,
) -> PluginTask<Message> {
    let expected_child_ids: Vec<TabId> = threads.iter().map(|t| t.tab_id).collect();
    PluginTask::perform(
        async move { repo.load_container_cached_or_remote(threads, in_ram).await },
        move |(phase, result)| Message::PreparedMergedLoaded {
            tab_id: target_tab_id,
            expected_child_ids,
            phase,
            result,
        },
    )
}

pub fn fetch_container_remote(
    repo: ScopedChanRepo,
    target_tab_id: TabId,
    threads: Vec<ChildThreadInfo>,
) -> PluginTask<Message> {
    let expected_child_ids: Vec<TabId> = threads.iter().map(|t| t.tab_id).collect();
    PluginTask::perform(
        async move { repo.fetch_container_prepared(threads).await },
        move |result| Message::PreparedMergedLoaded {
            tab_id: target_tab_id,
            expected_child_ids,
            phase: IngestionPhase::RemoteSynced,
            result,
        },
    )
}

pub fn fetch_you_posts_for_tab(
    repo: ScopedChanRepo,
    tab_id: TabId,
    expected_kind: TabKind,
    child_threads: Vec<ChildThreadInfo>,
) -> PluginTask<Message> {
    let expected_container_child_ids: Vec<TabId> =
        child_threads.iter().map(|c| c.tab_id).collect();
    let kind_for_worker = expected_kind.clone();
    PluginTask::perform(
        async move {
            repo.load_you_posts_for_tab(kind_for_worker, child_threads)
                .await
        },
        move |per_site_board_you_posts| Message::PreparedYouPostsLoaded {
            tab_id,
            expected_kind,
            expected_container_child_ids,
            per_site_board_you_posts,
        },
    )
}

pub fn fetch_archive_threads(
    maint: MaintenanceRepo,
    tab_id: TabId,
    board_code: Option<String>,
) -> PluginTask<Message> {
    fetch_archive_threads_filtered(maint, tab_id, None, board_code)
}

pub fn fetch_archive_threads_filtered(
    maint: MaintenanceRepo,
    tab_id: TabId,
    site: Option<String>,
    board_code: Option<String>,
) -> PluginTask<Message> {
    PluginTask::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                maint.list_indexed_threads_filtered(
                    site.as_deref(),
                    board_code.as_deref(),
                    Some(1000),
                    None,
                )
            })
            .await
            .map_err(|e| e.to_string())?
        },
        move |result| Message::ArchiveThreadsFilteredLoaded { tab_id, result },
    )
}

pub fn rescan_archive_task(
    maint: MaintenanceRepo,
    tab_id: TabId,
    board_code: Option<String>,
    clean_rebuild: bool,
) -> PluginTask<Message> {
    rescan_archive_filtered_task(maint, tab_id, None, board_code, clean_rebuild)
}

pub fn rescan_archive_filtered_task(
    maint: MaintenanceRepo,
    tab_id: TabId,
    site: Option<String>,
    board_code: Option<String>,
    clean_rebuild: bool,
) -> PluginTask<Message> {
    PluginTask::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                maint.rescan_and_list_indexed_threads_filtered(
                    site.as_deref(),
                    board_code.as_deref(),
                    clean_rebuild,
                )
            })
            .await
            .map_err(|e| e.to_string())?
        },
        move |result| Message::ArchiveRescanFilteredComplete { tab_id, result },
    )
}

pub fn delete_archived_thread_task(
    maint: MaintenanceRepo,
    active_archive_tab: Option<(TabId, Option<String>)>,
    board_code: String,
    thread_no: u64,
) -> PluginTask<Message> {
    let mapped = active_archive_tab.map(|(tid, bf)| (tid, None, bf));
    delete_archived_thread_for_site_task(maint, mapped, None, board_code, thread_no)
}

pub fn delete_archived_thread_for_site_task(
    maint: MaintenanceRepo,
    active_archive_tab: Option<(TabId, Option<String>, Option<String>)>,
    target_site: Option<String>,
    board_code: String,
    thread_no: u64,
) -> PluginTask<Message> {
    PluginTask::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                if let Some(ref site) = target_site {
                    maint.delete_thread_for_site(site, &board_code, thread_no);
                } else {
                    maint.delete_thread(&board_code, thread_no);
                }
                active_archive_tab.map(|(tab_id, site_filter, board_filter)| {
                    let result = maint.list_indexed_threads_filtered(
                        site_filter.as_deref(),
                        board_filter.as_deref(),
                        Some(1000),
                        None,
                    );
                    (tab_id, result)
                })
            })
            .await
            .ok()
            .flatten()
        },
        |maybe_loaded| match maybe_loaded {
            Some((tab_id, result)) => Message::ArchiveThreadsFilteredLoaded { tab_id, result },
            None => Message::Noop,
        },
    )
}
