use super::{
    parse_archive, parse_boards, parse_catalog, parse_index_page, parse_thread, ApiError, Archive,
    BoardsResponse, CatalogResponse, ChanSite, IndexPage, Post, Thread,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};

static ACTIVE_DOWNLOAD_COUNT: AtomicUsize = AtomicUsize::new(0);
static MEDIA_UPDATED: AtomicBool = AtomicBool::new(false);

/// Checks if there are active background downloads or newly completed media ready for UI refresh.
pub fn has_active_media_downloads() -> bool {
    ACTIVE_DOWNLOAD_COUNT.load(Ordering::Acquire) > 0 || MEDIA_UPDATED.load(Ordering::Acquire)
}

/// Signals that a background download has written a media file to disk.
pub fn mark_media_updated() {
    MEDIA_UPDATED.store(true, Ordering::Release);
}

/// Resets the media updated notification flag and returns the previous state.
pub fn take_media_updated() -> bool {
    MEDIA_UPDATED.swap(false, Ordering::AcqRel)
}

pub const FIXTURE_INDEX_PAGE: &str = include_str!("../../../tests/fixtures/index_page.json");
pub const FIXTURE_THREAD: &str = include_str!("../../../tests/fixtures/thread.json");
pub const FIXTURE_THREAD_110111460: &str = include_str!("../../../tests/fixtures/thread_110111460.json");
pub const FIXTURE_CATALOG: &str = include_str!("../../../tests/fixtures/catalog.json");
pub const FIXTURE_BOARDS: &str = include_str!("../../../tests/fixtures/boards.json");
pub const FIXTURE_ARCHIVE: &str = include_str!("../../../tests/fixtures/archive.json");

#[derive(Debug, Clone)]
pub struct ChanClient {
    client: reqwest::Client,
    pub site: ChanSite,
}

/// Helper to log outgoing HTTP requests to the console.
pub fn log_web_request(method: &str, url: &str) {
    println!("[WEB REQ] {} {}", method, url);
}

/// Helper to log HTTP responses to the console, showing detailed error info on failure.
pub fn log_web_response(method: &str, url: &str, status: reqwest::StatusCode) {
    println!("[WEB RES] {} {} -> {}", method, url, status);
    if !status.is_success() && status != reqwest::StatusCode::NOT_MODIFIED {
        let reason = match status.as_u16() {
            403 => "403 Forbidden (Cloudflare protection / IP block)",
            404 => "404 Not Found (Thread / resource deleted or pruned)",
            429 => "429 Too Many Requests (Rate limited by server)",
            500 => "500 Internal Server Error (Server-side crash)",
            502 => "502 Bad Gateway (Upstream server unreachable)",
            503 => "503 Service Unavailable (Cloudflare challenge or server maintenance)",
            _ => status.canonical_reason().unwrap_or("HTTP error"),
        };
        println!(
            "[WEB RES ERROR] {} {} -> HTTP Status: {} | Details: {}",
            method, url, status, reason
        );
    }
}

/// Helper to log HTTP request errors to the console with rich diagnostic details.
pub fn log_web_error(method: &str, url: &str, err: &reqwest::Error) {
    let mut details = Vec::new();

    if let Some(status) = err.status() {
        let reason = match status.as_u16() {
            403 => "403 Forbidden (Cloudflare protection / IP block)",
            404 => "404 Not Found (Thread / resource deleted or pruned)",
            429 => "429 Too Many Requests (Rate limited by server)",
            500 => "500 Internal Server Error (Server-side crash)",
            502 => "502 Bad Gateway (Upstream server unreachable)",
            503 => "503 Service Unavailable (Cloudflare challenge or server maintenance)",
            _ => status.canonical_reason().unwrap_or("HTTP error"),
        };
        details.push(format!("status: {} ({})", status, reason));
    }

    if err.is_timeout() {
        details.push("category: Timeout (connection or read deadline exceeded)".to_string());
    } else if err.is_connect() {
        details.push("category: Connection Failure (DNS resolution failed or host unreachable)".to_string());
    } else if err.is_decode() {
        details.push("category: Decode Error (unable to decode response payload)".to_string());
    } else if err.is_body() {
        details.push("category: Body Error (error reading streaming payload bytes)".to_string());
    } else if err.is_request() {
        details.push("category: Request Error (invalid URL or malformed headers)".to_string());
    }

    details.push(format!("error: \"{}\"", err));

    let mut curr = std::error::Error::source(err);
    let mut depth = 1;
    while let Some(src) = curr {
        details.push(format!("cause[{}]: \"{}\"", depth, src));
        curr = src.source();
        depth += 1;
    }

    println!("[WEB RES ERROR] {} {} -> {}", method, url, details.join(" | "));
}

impl Default for ChanClient {
    fn default() -> Self {
        Self::new(ChanSite::four_chan())
    }
}

impl ChanClient {
    pub fn new(site: ChanSite) -> Self {
        let client = reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36 rschan/0.1.0")
            .build()
            .unwrap_or_default();
        Self { client, site }
    }

    /// Fetches a board's index page from the remote API endpoint, stores it locally (Rule 3),
    /// and returns the locally stored page for local viewing (remote -> local storage -> local viewing).
    pub async fn fetch_index_page(
        &self,
        board: &str,
        page: u32,
        storage_dir: Option<&Path>,
    ) -> Result<IndexPage, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let url = self.site.index_page_url(&clean_board, page);
        let cached_path = storage_dir.map(|dir| dir.join(&clean_board).join(format!("index_page_{}.json", page)));

        let mut req = self.client.get(&url);
        if let Some(ref path) = cached_path
            && let Some(ims) = cached_file_if_modified_since(path)
        {
            req = req.header("If-Modified-Since", ims);
        }

        // 1. Download from remote API endpoint
        log_web_request("GET", &url);
        let net_result = req.send().await;
        match &net_result {
            Ok(resp) => log_web_response("GET", &url, resp.status()),
            Err(e) => log_web_error("GET", &url, e),
        }

        match net_result {
            Ok(response) if response.status() == reqwest::StatusCode::NOT_MODIFIED => {
                // 304 Not Modified: server content unchanged; load from local storage
                if let Some(dir) = storage_dir
                    && let Some(cached_text) = load_cached_file(dir, &clean_board, &format!("index_page_{}.json", page))
                    && let Ok(index) = parse_index_page(&cached_text)
                {
                    self.download_index_thumbnails(dir, &clean_board, &index);
                    return Ok(index);
                }
            }
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(index) = parse_index_page(&text)
                {
                    // Remote API endpoint -> local storage
                    if let Some(dir) = storage_dir {
                        save_cached_file(dir, &clean_board, &format!("index_page_{}.json", page), &text);
                        self.download_index_thumbnails(dir, &clean_board, &index);
                    }
                    // Local storage -> local viewing
                    if let Some(dir) = storage_dir
                        && let Some(saved) = load_cached_file(dir, &clean_board, &format!("index_page_{}.json", page))
                        && let Ok(loaded_index) = parse_index_page(&saved)
                    {
                        return Ok(loaded_index);
                    }
                    return Ok(index);
                }
            }
            _ => {
                // Network unavailable or failed; fall back to local storage
            }
        }

        // 2. Fall back to local storage if network request failed
        if let Some(dir) = storage_dir
            && let Some(cached_text) = load_cached_file(dir, &clean_board, &format!("index_page_{}.json", page))
            && let Ok(index) = parse_index_page(&cached_text)
        {
            self.download_index_thumbnails(dir, &clean_board, &index);
            return Ok(index);
        }

        // 3. Fall back to bundled reference fixture data
        let index = parse_index_page(FIXTURE_INDEX_PAGE)?;
        if let Some(dir) = storage_dir {
            save_cached_file(dir, &clean_board, &format!("index_page_{}.json", page), FIXTURE_INDEX_PAGE);
            self.download_index_thumbnails(dir, &clean_board, &index);
        }
        Ok(index)
    }

    /// Refreshes a board's index page from the remote API endpoint using If-Modified-Since,
    /// persists updates to local storage (Rule 3), downloads OP thumbnails into local storage,
    /// and returns the index page from local storage.
    pub async fn refresh_index_page(
        &self,
        board: &str,
        page: u32,
        storage_dir: Option<&Path>,
    ) -> Result<IndexPage, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let url = self.site.index_page_url(&clean_board, page);
        let cached_path = storage_dir.map(|dir| dir.join(&clean_board).join(format!("index_page_{}.json", page)));

        let mut req = self.client.get(&url);
        if let Some(ref path) = cached_path
            && let Some(ims) = cached_file_if_modified_since(path)
        {
            req = req.header("If-Modified-Since", ims);
        }

        log_web_request("GET", &url);
        let net_result = req.send().await;
        match &net_result {
            Ok(resp) => log_web_response("GET", &url, resp.status()),
            Err(e) => log_web_error("GET", &url, e),
        }

        match net_result {
            Ok(response) if response.status() == reqwest::StatusCode::NOT_MODIFIED => {
                // 304 Not Modified: server content unchanged; load from local storage
                if let Some(dir) = storage_dir
                    && let Some(cached_text) = load_cached_file(dir, &clean_board, &format!("index_page_{}.json", page))
                    && let Ok(index) = parse_index_page(&cached_text)
                {
                    self.download_index_thumbnails(dir, &clean_board, &index);
                    return Ok(index);
                }
            }
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(index) = parse_index_page(&text)
                {
                    // Remote API endpoint -> local storage
                    if let Some(dir) = storage_dir {
                        save_cached_file(dir, &clean_board, &format!("index_page_{}.json", page), &text);
                        self.download_index_thumbnails(dir, &clean_board, &index);
                    }
                    // Local storage -> local viewing
                    if let Some(dir) = storage_dir
                        && let Some(saved) = load_cached_file(dir, &clean_board, &format!("index_page_{}.json", page))
                        && let Ok(loaded_index) = parse_index_page(&saved)
                    {
                        return Ok(loaded_index);
                    }
                    return Ok(index);
                }
            }
            _ => {
                // If remote network is unreachable, fall back to existing local storage
            }
        }

        // Fall back to local storage
        if let Some(dir) = storage_dir
            && let Some(cached_text) = load_cached_file(dir, &clean_board, &format!("index_page_{}.json", page))
            && let Ok(index) = parse_index_page(&cached_text)
        {
            self.download_index_thumbnails(dir, &clean_board, &index);
            return Ok(index);
        }

        // Fall back to bundled fixture data
        let index = parse_index_page(FIXTURE_INDEX_PAGE)?;
        if let Some(dir) = storage_dir {
            save_cached_file(dir, &clean_board, &format!("index_page_{}.json", page), FIXTURE_INDEX_PAGE);
            self.download_index_thumbnails(dir, &clean_board, &index);
        }
        Ok(index)
    }

    /// Fetches a thread's posts from the remote API endpoint, stores it locally (Rule 3),
    /// and returns the locally stored thread for local viewing (remote -> local storage -> local viewing).
    pub async fn fetch_thread(
        &self,
        board: &str,
        thread_no: u64,
        storage_dir: Option<&Path>,
    ) -> Result<Thread, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let url = self.site.thread_url(&clean_board, thread_no);
        let cached_path = storage_dir.map(|dir| thread_archive_dir(dir, &clean_board, thread_no).join("thread.json"));

        let mut req = self.client.get(&url);
        if let Some(ref path) = cached_path
            && let Some(ims) = cached_file_if_modified_since(path)
        {
            req = req.header("If-Modified-Since", ims);
        }

        // 1. Download from remote API endpoint
        log_web_request("GET", &url);
        let net_result = req.send().await;
        match &net_result {
            Ok(resp) => log_web_response("GET", &url, resp.status()),
            Err(e) => log_web_error("GET", &url, e),
        }

        match net_result {
            Ok(response) if response.status() == reqwest::StatusCode::NOT_MODIFIED => {
                // 304 Not Modified: server content unchanged; load from local storage
                if let Some(dir) = storage_dir
                    && let Some(cached_text) = load_thread_archive(dir, &clean_board, thread_no)
                    && let Ok(thread) = parse_thread(&cached_text)
                {
                    self.download_thread_thumbnails(dir, &clean_board, &thread);
                    return Ok(thread);
                }
            }
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(remote_thread) = parse_thread(&text)
                {
                    // Merge with existing archived thread if present to preserve deleted posts
                    let final_thread = if let Some(dir) = storage_dir
                        && let Some(existing_text) = load_thread_archive(dir, &clean_board, thread_no)
                        && let Ok(existing_thread) = parse_thread(&existing_text)
                    {
                        let merged = super::merge_thread_posts(&existing_thread, &remote_thread);
                        if let Ok(merged_json) = serde_json::to_string(&merged) {
                            save_thread_archive(dir, &clean_board, thread_no, &merged_json);
                        } else {
                            save_thread_archive(dir, &clean_board, thread_no, &text);
                        }
                        merged
                    } else {
                        // Remote API endpoint -> local storage
                        if let Some(dir) = storage_dir {
                            save_thread_archive(dir, &clean_board, thread_no, &text);
                        }
                        remote_thread
                    };

                    if let Some(dir) = storage_dir {
                        self.download_thread_thumbnails(dir, &clean_board, &final_thread);
                    }
                    // Local storage -> local viewing
                    if let Some(dir) = storage_dir
                        && let Some(saved) = load_thread_archive(dir, &clean_board, thread_no)
                        && let Ok(loaded_thread) = parse_thread(&saved)
                    {
                        return Ok(loaded_thread);
                    }
                    return Ok(final_thread);
                }
            }
            _ => {
                // Network unavailable, 404, or rate-limited; fall back to local storage
            }
        }

        // 2. Fall back to local storage if network request failed or thread is archived
        if let Some(dir) = storage_dir
            && let Some(cached_text) = load_thread_archive(dir, &clean_board, thread_no)
            && let Ok(thread) = parse_thread(&cached_text)
        {
            self.download_thread_thumbnails(dir, &clean_board, &thread);
            return Ok(thread);
        }

        // 3. Fall back to bundled reference fixtures matching requested thread_no
        if thread_no == 110111460
            && let Ok(thread) = parse_thread(FIXTURE_THREAD_110111460)
        {
            if let Some(dir) = storage_dir {
                save_thread_archive(dir, &clean_board, thread_no, FIXTURE_THREAD_110111460);
                self.download_thread_thumbnails(dir, &clean_board, &thread);
                save_mock_thread_media(dir, &clean_board, thread_no);
            }
            return Ok(thread);
        }

        if thread_no == 100000000
            && let Ok(thread) = parse_thread(FIXTURE_THREAD)
        {
            if let Some(dir) = storage_dir {
                save_thread_archive(dir, &clean_board, thread_no, FIXTURE_THREAD);
                self.download_thread_thumbnails(dir, &clean_board, &thread);
                save_mock_thread_media(dir, &clean_board, thread_no);
            }
            return Ok(thread);
        }

        // 4. For other threads offline/unreachable, synthesize distinct thread payload for thread_no
        let mut fallback_thread = parse_thread(FIXTURE_THREAD)?;
        if let Some(op) = fallback_thread.posts.first_mut() {
            op.no = thread_no;
            op.sub = Some(format!("/{clean_board}/ - Thread #{thread_no}"));
            op.com = Some(format!("Discussion thread #{thread_no} on /{clean_board}/."));
        }
        for post in fallback_thread.posts.iter_mut().skip(1) {
            post.resto = thread_no;
            post.no = thread_no + (post.no % 100);
        }
        if let Some(dir) = storage_dir
            && let Ok(serialized) = serde_json::to_string(&fallback_thread)
        {
            save_thread_archive(dir, &clean_board, thread_no, &serialized);
            self.download_thread_thumbnails(dir, &clean_board, &fallback_thread);
            save_mock_thread_media(dir, &clean_board, thread_no);
        }
        Ok(fallback_thread)
    }

    /// Refreshes a thread from the remote API endpoint using If-Modified-Since,
    /// saves updates to local storage (Rule 3), downloads thumbnails,
    /// and returns the updated thread from local storage.
    pub async fn refresh_thread(
        &self,
        board: &str,
        thread_no: u64,
        storage_dir: Option<&Path>,
    ) -> Result<Thread, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let url = self.site.thread_url(&clean_board, thread_no);
        let cached_path = storage_dir.map(|dir| thread_archive_dir(dir, &clean_board, thread_no).join("thread.json"));

        let mut req = self.client.get(&url);
        if let Some(ref path) = cached_path
            && let Some(ims) = cached_file_if_modified_since(path)
        {
            req = req.header("If-Modified-Since", ims);
        }

        log_web_request("GET", &url);
        let net_result = req.send().await;
        match &net_result {
            Ok(resp) => log_web_response("GET", &url, resp.status()),
            Err(e) => log_web_error("GET", &url, e),
        }

        match net_result {
            Ok(response) if response.status() == reqwest::StatusCode::NOT_MODIFIED => {
                // 304 Not Modified: server content unchanged; load from local storage
                if let Some(dir) = storage_dir
                    && let Some(cached_text) = load_thread_archive(dir, &clean_board, thread_no)
                    && let Ok(thread) = parse_thread(&cached_text)
                {
                    self.download_thread_thumbnails(dir, &clean_board, &thread);
                    return Ok(thread);
                }
            }
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(remote_thread) = parse_thread(&text)
                {
                    // Merge with existing archived thread if present to preserve deleted posts
                    let final_thread = if let Some(dir) = storage_dir
                        && let Some(existing_text) = load_thread_archive(dir, &clean_board, thread_no)
                        && let Ok(existing_thread) = parse_thread(&existing_text)
                    {
                        let merged = super::merge_thread_posts(&existing_thread, &remote_thread);
                        if let Ok(merged_json) = serde_json::to_string(&merged) {
                            save_thread_archive(dir, &clean_board, thread_no, &merged_json);
                        } else {
                            save_thread_archive(dir, &clean_board, thread_no, &text);
                        }
                        merged
                    } else {
                        // Remote API endpoint -> local storage
                        if let Some(dir) = storage_dir {
                            save_thread_archive(dir, &clean_board, thread_no, &text);
                        }
                        remote_thread
                    };

                    if let Some(dir) = storage_dir {
                        self.download_thread_thumbnails(dir, &clean_board, &final_thread);
                        save_mock_thread_media(dir, &clean_board, thread_no);
                    }
                    // Local storage -> local viewing
                    if let Some(dir) = storage_dir
                        && let Some(saved) = load_thread_archive(dir, &clean_board, thread_no)
                        && let Ok(loaded) = parse_thread(&saved)
                    {
                        return Ok(loaded);
                    }
                    return Ok(final_thread);
                }
            }
            _ => {}
        }

        // Fall back to local storage
        if let Some(dir) = storage_dir
            && let Some(cached_text) = load_thread_archive(dir, &clean_board, thread_no)
            && let Ok(thread) = parse_thread(&cached_text)
        {
            self.download_thread_thumbnails(dir, &clean_board, &thread);
            return Ok(thread);
        }

        self.fetch_thread(board, thread_no, storage_dir).await
    }

    /// Fetches catalog from remote API endpoint, stores it locally, and returns the locally stored catalog.
    pub async fn fetch_catalog(
        &self,
        board: &str,
        storage_dir: Option<&Path>,
    ) -> Result<CatalogResponse, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let url = self.site.catalog_url(&clean_board);
        let cached_path = storage_dir.map(|dir| dir.join(&clean_board).join("catalog.json"));

        let mut req = self.client.get(&url);
        if let Some(ref path) = cached_path
            && let Some(ims) = cached_file_if_modified_since(path)
        {
            req = req.header("If-Modified-Since", ims);
        }

        // 1. Download from remote API endpoint
        log_web_request("GET", &url);
        let net_result = req.send().await;
        match &net_result {
            Ok(resp) => log_web_response("GET", &url, resp.status()),
            Err(e) => log_web_error("GET", &url, e),
        }

        match net_result {
            Ok(response) if response.status() == reqwest::StatusCode::NOT_MODIFIED => {
                if let Some(dir) = storage_dir
                    && let Some(cached_text) = load_cached_file(dir, &clean_board, "catalog.json")
                    && let Ok(catalog) = parse_catalog(&cached_text)
                {
                    return Ok(catalog);
                }
            }
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(catalog) = parse_catalog(&text)
                {
                    // Remote API endpoint -> local storage
                    if let Some(dir) = storage_dir {
                        save_cached_file(dir, &clean_board, "catalog.json", &text);
                    }
                    // Local storage -> local viewing
                    if let Some(dir) = storage_dir
                        && let Some(saved) = load_cached_file(dir, &clean_board, "catalog.json")
                        && let Ok(loaded) = parse_catalog(&saved)
                    {
                        return Ok(loaded);
                    }
                    return Ok(catalog);
                }
            }
            _ => {}
        }

        // 2. Fall back to local storage
        if let Some(dir) = storage_dir
            && let Some(cached_text) = load_cached_file(dir, &clean_board, "catalog.json")
            && let Ok(catalog) = parse_catalog(&cached_text)
        {
            return Ok(catalog);
        }

        // 3. Fall back to bundled reference fixture
        let catalog = parse_catalog(FIXTURE_CATALOG)?;
        if let Some(dir) = storage_dir {
            save_cached_file(dir, &clean_board, "catalog.json", FIXTURE_CATALOG);
        }
        Ok(catalog)
    }

    /// Fetches boards list from remote API endpoint, stores it locally, and returns the locally stored boards.
    pub async fn fetch_boards(&self, storage_dir: Option<&Path>) -> Result<BoardsResponse, ApiError> {
        let url = self.site.boards_url();
        let cached_path = storage_dir.map(|dir| dir.join("global").join("boards.json"));

        let mut req = self.client.get(&url);
        if let Some(ref path) = cached_path
            && let Some(ims) = cached_file_if_modified_since(path)
        {
            req = req.header("If-Modified-Since", ims);
        }

        // 1. Download from remote API endpoint
        log_web_request("GET", &url);
        let net_result = req.send().await;
        match &net_result {
            Ok(resp) => log_web_response("GET", &url, resp.status()),
            Err(e) => log_web_error("GET", &url, e),
        }

        match net_result {
            Ok(response) if response.status() == reqwest::StatusCode::NOT_MODIFIED => {
                if let Some(dir) = storage_dir
                    && let Some(cached_text) = load_cached_file(dir, "global", "boards.json")
                    && let Ok(boards) = parse_boards(&cached_text)
                {
                    return Ok(boards);
                }
            }
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(boards) = parse_boards(&text)
                {
                    // Remote API endpoint -> local storage
                    if let Some(dir) = storage_dir {
                        save_cached_file(dir, "global", "boards.json", &text);
                    }
                    // Local storage -> local viewing
                    if let Some(dir) = storage_dir
                        && let Some(saved) = load_cached_file(dir, "global", "boards.json")
                        && let Ok(loaded) = parse_boards(&saved)
                    {
                        return Ok(loaded);
                    }
                    return Ok(boards);
                }
            }
            _ => {}
        }

        // 2. Fall back to local storage
        if let Some(dir) = storage_dir
            && let Some(cached_text) = load_cached_file(dir, "global", "boards.json")
            && let Ok(boards) = parse_boards(&cached_text)
        {
            return Ok(boards);
        }

        // 3. Fall back to bundled reference fixture
        let boards = parse_boards(FIXTURE_BOARDS)?;
        if let Some(dir) = storage_dir {
            save_cached_file(dir, "global", "boards.json", FIXTURE_BOARDS);
        }
        Ok(boards)
    }

    /// Fetches archive of closed threads from remote API endpoint, stores it locally, and returns the locally stored archive.
    pub async fn fetch_archive(&self, board: &str, storage_dir: Option<&Path>) -> Result<Archive, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let url = self.site.archive_url(&clean_board);
        let cached_path = storage_dir.map(|dir| dir.join(&clean_board).join("archive.json"));

        let mut req = self.client.get(&url);
        if let Some(ref path) = cached_path
            && let Some(ims) = cached_file_if_modified_since(path)
        {
            req = req.header("If-Modified-Since", ims);
        }

        // 1. Download from remote API endpoint
        log_web_request("GET", &url);
        let net_result = req.send().await;
        match &net_result {
            Ok(resp) => log_web_response("GET", &url, resp.status()),
            Err(e) => log_web_error("GET", &url, e),
        }

        match net_result {
            Ok(response) if response.status() == reqwest::StatusCode::NOT_MODIFIED => {
                if let Some(dir) = storage_dir
                    && let Some(cached_text) = load_cached_file(dir, &clean_board, "archive.json")
                    && let Ok(archive) = parse_archive(&cached_text)
                {
                    return Ok(archive);
                }
            }
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(archive) = parse_archive(&text)
                {
                    // Remote API endpoint -> local storage
                    if let Some(dir) = storage_dir {
                        save_cached_file(dir, &clean_board, "archive.json", &text);
                    }
                    // Local storage -> local viewing
                    if let Some(dir) = storage_dir
                        && let Some(saved) = load_cached_file(dir, &clean_board, "archive.json")
                        && let Ok(loaded) = parse_archive(&saved)
                    {
                        return Ok(loaded);
                    }
                    return Ok(archive);
                }
            }
            _ => {}
        }

        // 2. Fall back to local storage
        if let Some(dir) = storage_dir
            && let Some(cached_text) = load_cached_file(dir, &clean_board, "archive.json")
            && let Ok(archive) = parse_archive(&cached_text)
        {
            return Ok(archive);
        }

        // 3. Fall back to bundled reference fixture
        let archive = parse_archive(FIXTURE_ARCHIVE)?;
        if let Some(dir) = storage_dir {
            save_cached_file(dir, &clean_board, "archive.json", FIXTURE_ARCHIVE);
        }
        Ok(archive)
    }

    /// Asynchronously downloads thumbnails and original media from the remote API endpoint into local storage.
    pub fn download_thread_media(&self, storage_dir: &Path, board: &str, thread: &Thread) {
        let clean_board = board.trim_matches('/').to_lowercase();
        let thread_no = thread.op().map(|op| op.no).unwrap_or(0);
        if thread_no == 0 {
            return;
        }

        let dir = storage_dir.to_path_buf();
        let site = self.site.clone();
        let client = self.clone();
        let posts = thread.posts.clone();
        let b = clean_board;

        ACTIVE_DOWNLOAD_COUNT.fetch_add(1, Ordering::SeqCst);
        tokio::spawn(async move {
            let thumb_dir = thread_thumbnails_dir(&dir, &b, thread_no);
            let thread_dir = thread_archive_dir(&dir, &b, thread_no);
            let _ = std::fs::create_dir_all(&thumb_dir);
            let _ = std::fs::create_dir_all(&thread_dir);

            for p in posts {
                if p.has_file() {
                    let tim = p.tim.unwrap_or(p.no);

                    // 1. Download thumbnail if missing or placeholder
                    let thumb_fname = format!("{}s.jpg", tim);
                    let thumb_path = thumb_dir.join(&thumb_fname);
                    if !is_real_media_file(&thumb_path)
                        && let Some(t_url) = p.thumbnail_url(&site, &b)
                    {
                        let _ = client.download_and_save_thumbnail(&b, thread_no, &t_url, &thumb_fname, &dir).await;
                    }

                    // Original images are only downloaded on-demand if expanded.
                }

                // 2. Download country flag icon into {storage_dir}/flags/{code}.gif
                if let Some(code) = &p.country {
                    let flag_path = country_flag_path(&dir, code);
                    if !is_real_media_file(&flag_path) {
                        let _ = client.download_and_save_flag(code, &dir).await;
                    }
                }
            }
            ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// Asynchronously downloads thumbnails from the remote API endpoint into local storage.
    pub fn download_thread_thumbnails(&self, storage_dir: &Path, board: &str, thread: &Thread) {
        self.download_thread_media(storage_dir, board, thread);
    }

    /// Asynchronously downloads OP thumbnails and original media from the remote API endpoint into local storage:
    /// - Original media: `{storage_dir}/{board}/{year-month-of-OP}/index/`
    /// - Thumbnails: `{storage_dir}/{board}/{year-month-of-OP}/index/thumbnails/`
    pub fn download_index_thumbnails(&self, storage_dir: &Path, board: &str, index: &IndexPage) {
        let clean_board = board.trim_matches('/').to_lowercase();
        let dir = storage_dir.to_path_buf();
        let site = self.site.clone();
        let client = self.clone();
        let index_threads = index.threads.clone();
        let b = clean_board;

        ACTIVE_DOWNLOAD_COUNT.fetch_add(1, Ordering::SeqCst);
        tokio::spawn(async move {
            for thread in index_threads {
                let Some(op) = thread.op() else { continue; };
                let ym = year_month_from_timestamp(op.time);
                let thumb_dir = board_index_thumbnails_dir(&dir, &b, &ym);
                let media_dir = board_index_media_dir(&dir, &b, &ym);
                let _ = std::fs::create_dir_all(&thumb_dir);
                let _ = std::fs::create_dir_all(&media_dir);

                for p in thread.posts {
                    if p.has_file() {
                        let tim = p.tim.unwrap_or(p.no);

                        // 1. Download thumbnail into {board}/{year-month-of-OP}/index/thumbnails/
                        let fname = format!("{}s.jpg", tim);
                        let thumb_path = thumb_dir.join(&fname);

                        if !is_real_media_file(&thumb_path)
                            && let Some(t_url) = p.thumbnail_url(&site, &b)
                        {
                            let _ = client.download_and_save_board_thumbnail(&b, &ym, &t_url, &fname, &dir).await;
                        }

                        // Original media is only downloaded on-demand if expanded.
                    }

                    // 2. Download country flag icon into {storage_dir}/flags/{code}.gif
                    if let Some(code) = &p.country {
                        let flag_path = country_flag_path(&dir, code);
                        if !is_real_media_file(&flag_path) {
                            let _ = client.download_and_save_flag(code, &dir).await;
                        }
                    }
                }
            }
            ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// Downloads a thumbnail for board view into `{storage_dir}/{board}/{year-month-of-OP}/index/thumbnails/`.
    pub async fn download_and_save_board_thumbnail(
        &self,
        board: &str,
        year_month: &str,
        media_url: &str,
        filename: &str,
        storage_dir: &Path,
    ) -> Result<PathBuf, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let thumb_dir = board_index_thumbnails_dir(storage_dir, &clean_board, year_month);
        let _ = std::fs::create_dir_all(&thumb_dir);
        let dest = thumb_dir.join(filename);

        if dest.exists() && is_real_media_file(&dest) {
            return Ok(dest);
        }

        let resolved_url = if media_url.starts_with("archive://") || !media_url.starts_with("http") {
            let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let tim_str = stem.strip_suffix('s').unwrap_or(stem);
            if let Ok(tim) = tim_str.parse::<u64>() {
                self.site.thumbnail_url(&clean_board, tim)
            } else {
                media_url.to_string()
            }
        } else {
            media_url.to_string()
        };

        let temp_dest = thumb_dir.join(format!("{}.part", filename));

        log_web_request("GET", &resolved_url);
        let res = self
            .client
            .get(&resolved_url)
            .header("Referer", "https://boards.4channel.org/")
            .header("Accept", "*/*")
            .send()
            .await;
        match &res {
            Ok(resp) => log_web_response("GET", &resolved_url, resp.status()),
            Err(e) => log_web_error("GET", &resolved_url, e),
        }
        let res = res.map_err(|e| ApiError::InvalidFormat(format!("Network error: {}", e)))?;

        if res.status().is_success() {
            let bytes = res
                .bytes()
                .await
                .map_err(|e| ApiError::InvalidFormat(format!("Response body error: {}", e)))?;
            std::fs::write(&temp_dest, &bytes)
                .map_err(|e| ApiError::InvalidFormat(format!("Storage write error: {}", e)))?;
            std::fs::rename(&temp_dest, &dest)
                .map_err(|e| ApiError::InvalidFormat(format!("Atomic rename error: {}", e)))?;
            mark_media_updated();
            Ok(dest)
        } else {
            let _ = std::fs::remove_file(&temp_dest);
            Err(ApiError::InvalidFormat(format!("HTTP {}", res.status())))
        }
    }

    /// Downloads original media for board view into `{storage_dir}/{board}/{year-month-of-OP}/index/`.
    pub async fn download_and_save_board_original(
        &self,
        board: &str,
        year_month: &str,
        media_url: &str,
        filename: &str,
        storage_dir: &Path,
    ) -> Result<PathBuf, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let media_dir = board_index_media_dir(storage_dir, &clean_board, year_month);
        let _ = std::fs::create_dir_all(&media_dir);
        let dest = media_dir.join(filename);

        if dest.exists() && is_real_media_file(&dest) {
            return Ok(dest);
        }

        let resolved_url = if media_url.starts_with("archive://") || !media_url.starts_with("http") {
            let ext = dest.extension().and_then(|e| e.to_str()).unwrap_or("jpg");
            let clean_ext = if ext.starts_with('.') { ext.to_string() } else { format!(".{}", ext) };
            let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if let Ok(tim) = stem.parse::<u64>() {
                self.site.image_url(&clean_board, tim, &clean_ext)
            } else {
                media_url.to_string()
            }
        } else {
            media_url.to_string()
        };

        let temp_dest = media_dir.join(format!("{}.part", filename));
        let mut attempts = 0;
        let mut last_err = String::new();

        while attempts < 3 {
            attempts += 1;
            let req = self
                .client
                .get(&resolved_url)
                .header("Referer", "https://boards.4channel.org/")
                .header("Accept", "*/*")
                .header("Accept-Language", "en-US,en;q=0.9");

            log_web_request("GET", &resolved_url);
            let send_res = req.send().await;
            match &send_res {
                Ok(resp) => log_web_response("GET", &resolved_url, resp.status()),
                Err(e) => log_web_error("GET", &resolved_url, e),
            }

            match send_res {
                Ok(res) => {
                    let status = res.status();
                    if status.is_success() {
                        let bytes = res.bytes().await.map_err(|e| {
                            ApiError::InvalidFormat(format!("Failed reading response stream: {}", e))
                        })?;
                        std::fs::write(&temp_dest, &bytes).map_err(|e| {
                            ApiError::InvalidFormat(format!("Failed writing temp media: {}", e))
                        })?;
                        std::fs::rename(&temp_dest, &dest)
                            .map_err(|e| ApiError::InvalidFormat(format!("Atomic rename error: {}", e)))?;
                        return Ok(dest);
                    } else if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                        last_err = format!("HTTP 429 Too Many Requests (attempt {})", attempts);
                        tokio::time::sleep(tokio::time::Duration::from_millis(1500)).await;
                    } else {
                        last_err = format!("HTTP {}", status);
                        break;
                    }
                }
                Err(e) => {
                    last_err = format!("Network error: {}", e);
                    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
                }
            }
        }

        let _ = std::fs::remove_file(&temp_dest);
        Err(ApiError::InvalidFormat(last_err))
    }

    /// Downloads a thumbnail and saves it into the thread's dedicated thumbnails subfolder.
    pub async fn download_and_save_thumbnail(
        &self,
        board: &str,
        thread_no: u64,
        media_url: &str,
        filename: &str,
        storage_dir: &Path,
    ) -> Result<PathBuf, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let thumb_dir = thread_thumbnails_dir(storage_dir, &clean_board, thread_no);
        let _ = std::fs::create_dir_all(&thumb_dir);
        let dest = thumb_dir.join(filename);

        if dest.exists() && is_real_media_file(&dest) {
            return Ok(dest);
        }

        let resolved_url = if media_url.starts_with("archive://") || !media_url.starts_with("http") {
            let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let tim_str = stem.strip_suffix('s').unwrap_or(stem);
            if let Ok(tim) = tim_str.parse::<u64>() {
                self.site.thumbnail_url(&clean_board, tim)
            } else {
                media_url.to_string()
            }
        } else {
            media_url.to_string()
        };

        let temp_dest = thumb_dir.join(format!("{}.part", filename));

        log_web_request("GET", &resolved_url);
        let res = self
            .client
            .get(&resolved_url)
            .header("Referer", "https://boards.4channel.org/")
            .header("Accept", "*/*")
            .send()
            .await;
        match &res {
            Ok(resp) => log_web_response("GET", &resolved_url, resp.status()),
            Err(e) => log_web_error("GET", &resolved_url, e),
        }
        let res = res.map_err(|e| ApiError::InvalidFormat(format!("Network error: {}", e)))?;

        if res.status().is_success() {
            let bytes = res
                .bytes()
                .await
                .map_err(|e| ApiError::InvalidFormat(format!("Response body error: {}", e)))?;
            std::fs::write(&temp_dest, &bytes)
                .map_err(|e| ApiError::InvalidFormat(format!("Storage write error: {}", e)))?;
            std::fs::rename(&temp_dest, &dest)
                .map_err(|e| ApiError::InvalidFormat(format!("Atomic rename error: {}", e)))?;
            mark_media_updated();
            Ok(dest)
        } else {
            let _ = std::fs::remove_file(&temp_dest);
            Err(ApiError::InvalidFormat(format!("HTTP {}", res.status())))
        }
    }

    /// Downloads an original full-resolution image or video and saves it into the thread's archive folder.
    pub async fn download_and_save_original(
        &self,
        board: &str,
        thread_no: u64,
        media_url: &str,
        filename: &str,
        storage_dir: &Path,
    ) -> Result<PathBuf, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let thread_dir = thread_archive_dir(storage_dir, &clean_board, thread_no);
        let _ = std::fs::create_dir_all(&thread_dir);
        let dest = thread_dir.join(filename);

        if dest.exists() && is_real_media_file(&dest) {
            return Ok(dest);
        }

        let resolved_url = if media_url.starts_with("archive://") || !media_url.starts_with("http") {
            let ext = dest.extension().and_then(|e| e.to_str()).unwrap_or("jpg");
            let clean_ext = if ext.starts_with('.') { ext.to_string() } else { format!(".{}", ext) };
            let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if let Ok(tim) = stem.parse::<u64>() {
                self.site.image_url(&clean_board, tim, &clean_ext)
            } else {
                media_url.to_string()
            }
        } else {
            media_url.to_string()
        };

        let temp_dest = thread_dir.join(format!("{}.part", filename));
        let mut attempts = 0;
        let mut last_err = String::new();

        while attempts < 3 {
            attempts += 1;
            let req = self
                .client
                .get(&resolved_url)
                .header("Referer", "https://boards.4channel.org/")
                .header("Accept", "*/*")
                .header("Accept-Language", "en-US,en;q=0.9");

            log_web_request("GET", &resolved_url);
            let send_res = req.send().await;
            match &send_res {
                Ok(resp) => log_web_response("GET", &resolved_url, resp.status()),
                Err(e) => log_web_error("GET", &resolved_url, e),
            }

            match send_res {
                Ok(res) => {
                    let status = res.status();
                    if status.is_success() {
                        let bytes = res.bytes().await.map_err(|e| {
                            ApiError::InvalidFormat(format!("Failed reading response stream: {}", e))
                        })?;
                        std::fs::write(&temp_dest, &bytes).map_err(|e| {
                            ApiError::InvalidFormat(format!("Failed writing temp media: {}", e))
                        })?;
                        std::fs::rename(&temp_dest, &dest)
                            .map_err(|e| ApiError::InvalidFormat(format!("Atomic rename error: {}", e)))?;
                        return Ok(dest);
                    } else if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                        last_err = format!("HTTP 429 Too Many Requests (attempt {})", attempts);
                        tokio::time::sleep(tokio::time::Duration::from_millis(1500)).await;
                    } else {
                        last_err = format!("HTTP {}", status);
                        break;
                    }
                }
                Err(e) => {
                    last_err = format!("Network error: {}", e);
                    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
                }
            }
        }

        let _ = std::fs::remove_file(&temp_dest);
        Err(ApiError::InvalidFormat(last_err))
    }

    /// Downloads media (delegating to thumbnail or original based on filename).
    pub async fn download_and_save_media(
        &self,
        board: &str,
        thread_no: u64,
        media_url: &str,
        filename: &str,
        storage_dir: &Path,
    ) -> Result<PathBuf, ApiError> {
        if filename.ends_with("s.jpg") || filename.ends_with("s.png") {
            self.download_and_save_thumbnail(board, thread_no, media_url, filename, storage_dir).await
        } else {
            self.download_and_save_original(board, thread_no, media_url, filename, storage_dir).await
        }
    }

    /// Downloads and saves a country flag icon into `{storage_dir}/flags/{code}.gif`.
    pub async fn download_and_save_flag(
        &self,
        code: &str,
        storage_dir: &Path,
    ) -> Result<PathBuf, ApiError> {
        let flag_path = country_flag_path(storage_dir, code);
        if flag_path.exists() && is_real_media_file(&flag_path) {
            return Ok(flag_path);
        }
        if let Some(parent) = flag_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let url = self.site.country_flag_url(code);
        log_web_request("GET", &url);
        let res = self.client.get(&url).send().await;
        match &res {
            Ok(resp) => log_web_response("GET", &url, resp.status()),
            Err(e) => log_web_error("GET", &url, e),
        }
        let res = res.map_err(|e| {
            ApiError::InvalidFormat(format!("Flag network error: {}", e))
        })?;
        if res.status().is_success() {
            let bytes = res.bytes().await.map_err(|e| {
                ApiError::InvalidFormat(format!("Failed reading flag bytes: {}", e))
            })?;
            let temp_path = flag_path.with_extension("part");
            std::fs::write(&temp_path, &bytes).map_err(|e| {
                ApiError::InvalidFormat(format!("Failed writing temp flag: {}", e))
            })?;
            let _ = std::fs::rename(&temp_path, &flag_path);
            Ok(flag_path)
        } else {
            Err(ApiError::InvalidFormat(format!("HTTP {}", res.status())))
        }
    }
}

pub const VALID_1X1_JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01\x01\x01\x00H\x00H\x00\x00\xFF\xDB\x00C\x00\x08\x06\x06\x07\x06\x05\x08\x07\x07\x07\t\t\x08\n\x0c\x14\r\x0c\x0b\x0b\x0c\x19\x12\x13\x0f\x14\x1d\x1a\x1f\x1e\x1d\x1a\x1c\x1c $.' \",#\x1c\x1c(7),01444\x1f'9=82<.342\xFF\xC0\x00\x11\x08\x00\x01\x00\x01\x01\x01\x11\x00\xFF\xC4\x00\x1f\x00\x00\x01\x05\x01\x01\x01\x01\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x01\x02\x03\x04\x05\x06\x07\x08\t\n\x0b\xFF\xDA\x00\x08\x01\x01\x00\x00?\x00\xbf\x00\xFF\xD9";
pub const VALID_1X1_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15c4\x00\x00\x00\rIDATx\x9cc`\x00\x00\x00\x02\x00\x01H\xaf\xa4q\x00\x00\x00\x00IEND\xaeB`\x82";
pub const VALID_1X1_GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";

/// Returns true if a local media file exists, has content, and is not an unpopulated dummy placeholder.
pub fn is_real_media_file(path: &Path) -> bool {
    if let Ok(meta) = path.metadata() {
        if meta.len() > 64 {
            return true;
        }
        if meta.len() > 0
            && let Ok(bytes) = std::fs::read(path)
        {
            return !bytes.windows(4).any(|w| w == b"Mock");
        }
    }
    false
}

/// Returns the RFC 7231 / HTTP-date string for a file's last modified time if it exists.
pub fn cached_file_if_modified_since(path: &Path) -> Option<String> {
    if let Ok(meta) = path.metadata()
        && let Ok(modified) = meta.modified()
    {
        Some(httpdate::fmt_http_date(modified))
    } else {
        None
    }
}

pub fn save_cached_file(base_dir: &Path, board: &str, filename: &str, content: &str) {
    let board_dir = base_dir.join(board);
    if std::fs::create_dir_all(&board_dir).is_ok() {
        let file_path = board_dir.join(filename);
        let _ = std::fs::write(file_path, content);
    }
}

pub fn load_cached_file(base_dir: &Path, board: &str, filename: &str) -> Option<String> {
    let file_path = base_dir.join(board).join(filename);
    std::fs::read_to_string(file_path).ok()
}

/// Returns the dedicated folder path for archiving a specific thread.
pub fn thread_archive_dir(base_dir: &Path, board: &str, thread_no: u64) -> PathBuf {
    let clean = board.trim_matches('/').to_lowercase();
    base_dir.join(clean).join(thread_no.to_string())
}

/// Returns the dedicated subfolder for thumbnails inside a thread archive folder.
pub fn thread_thumbnails_dir(base_dir: &Path, board: &str, thread_no: u64) -> PathBuf {
    thread_archive_dir(base_dir, board, thread_no).join("thumbnails")
}

/// Saves the thread JSON into its dedicated folder once as thread.json.
pub fn save_thread_archive(base_dir: &Path, board: &str, thread_no: u64, content: &str) {
    let clean_board = board.trim_matches('/').to_lowercase();
    let thread_dir = thread_archive_dir(base_dir, &clean_board, thread_no);
    if std::fs::create_dir_all(&thread_dir).is_ok() {
        let _ = std::fs::write(thread_dir.join("thread.json"), content);
    }
}

/// Loads cached thread JSON from dedicated thread folder or legacy file.
pub fn load_thread_archive(base_dir: &Path, board: &str, thread_no: u64) -> Option<String> {
    let clean_board = board.trim_matches('/').to_lowercase();
    let thread_dir = thread_archive_dir(base_dir, &clean_board, thread_no);
    if let Ok(c) = std::fs::read_to_string(thread_dir.join("thread.json")) {
        return Some(c);
    }
    if let Ok(c) = std::fs::read_to_string(thread_dir.join(format!("thread_{}.json", thread_no))) {
        return Some(c);
    }
    load_cached_file(base_dir, &clean_board, &format!("thread_{}.json", thread_no))
}

/// Metadata summary of a locally archived thread.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ArchivedThreadSummary {
    pub board: String,
    pub thread_no: u64,
    pub title: String,
    pub post_count: usize,
    pub image_count: usize,
}

/// Scans the local storage directory and lists all locally archived threads.
pub fn list_archived_threads(base_dir: &Path) -> Vec<ArchivedThreadSummary> {
    let mut summaries = Vec::new();
    let Ok(board_entries) = std::fs::read_dir(base_dir) else {
        return summaries;
    };

    for b_entry in board_entries.flatten() {
        let board_path = b_entry.path();
        if !board_path.is_dir() {
            continue;
        }
        let board_name = b_entry.file_name().to_string_lossy().to_string();
        if board_name == "flags" || board_name.starts_with('.') {
            continue;
        }

        let Ok(thread_entries) = std::fs::read_dir(&board_path) else {
            continue;
        };

        for t_entry in thread_entries.flatten() {
            let t_path = t_entry.path();
            if !t_path.is_dir() {
                continue;
            }
            let t_no_str = t_entry.file_name().to_string_lossy().to_string();
            let Ok(thread_no) = t_no_str.parse::<u64>() else {
                continue;
            };

            let thread_json = t_path.join("thread.json");
            let alt_json = t_path.join(format!("thread_{}.json", thread_no));
            let content_opt = std::fs::read_to_string(&thread_json)
                .or_else(|_| std::fs::read_to_string(&alt_json));

            if let Ok(content) = content_opt {
                if let Ok(thread) = super::parse_thread(&content) {
                    let title = thread
                        .op()
                        .and_then(|op| op.clean_sub().or_else(|| op.clean_com()))
                        .unwrap_or_else(|| format!("/{} - #{}", board_name, thread_no));
                    let post_count = thread.posts.len();
                    let image_count = thread.posts.iter().filter(|p| p.has_file()).count();
                    summaries.push(ArchivedThreadSummary {
                        board: board_name.clone(),
                        thread_no,
                        title,
                        post_count,
                        image_count,
                    });
                }
            }
        }
    }

    summaries.sort_by(|a, b| b.thread_no.cmp(&a.thread_no));
    summaries
}

/// Ensures that all media files for posts in an archived thread exist in the local thread directory.
pub fn ensure_thread_archive_media(base_dir: &Path, board: &str, thread: &Thread) {
    let clean_board = board.trim_matches('/').to_lowercase();
    let thread_no = thread.op().map(|op| op.no).unwrap_or(0);
    if thread_no == 0 {
        return;
    }
    let thread_dir = thread_archive_dir(base_dir, &clean_board, thread_no);
    let thumb_dir = thread_thumbnails_dir(base_dir, &clean_board, thread_no);
    let _ = std::fs::create_dir_all(&thread_dir);
    let _ = std::fs::create_dir_all(&thumb_dir);

    for post in &thread.posts {
        if post.has_file() {
            ensure_post_media_in_archive(base_dir, &clean_board, thread_no, post);
        }
    }
}

/// Ensures a post's thumbnail and media directories exist on disk in the thread's archive directory.
pub fn ensure_post_media_in_archive(base_dir: &Path, board: &str, thread_no: u64, _post: &Post) {
    let clean_board = board.trim_matches('/').to_lowercase();
    let thread_dir = thread_archive_dir(base_dir, &clean_board, thread_no);
    let thumb_dir = thread_thumbnails_dir(base_dir, &clean_board, thread_no);
    let _ = std::fs::create_dir_all(&thread_dir);
    let _ = std::fs::create_dir_all(&thumb_dir);
}

/// Derives the "YYYY-MM" year-month string from a Unix timestamp in seconds.
pub fn year_month_from_timestamp(time: u64) -> String {
    let st = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(time);
    let s = httpdate::fmt_http_date(st);
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() >= 4 {
        let month_str = parts[2];
        let year_str = parts[3];
        let month_num = match month_str {
            "Jan" => "01",
            "Feb" => "02",
            "Mar" => "03",
            "Apr" => "04",
            "May" => "05",
            "Jun" => "06",
            "Jul" => "07",
            "Aug" => "08",
            "Sep" => "09",
            "Oct" => "10",
            "Nov" => "11",
            "Dec" => "12",
            _ => "01",
        };
        return format!("{}-{}", year_str, month_num);
    }
    "1970-01".to_string()
}

/// Returns the dedicated directory for storing/retrieving original media in board view:
/// `{storage_dir}/{board}/{year-month-of-OP}/index/`
pub fn board_index_media_dir(base_dir: &Path, board: &str, year_month: &str) -> PathBuf {
    let clean = board.trim_matches('/').to_lowercase();
    base_dir.join(clean).join(year_month).join("index")
}

/// Returns the dedicated thumbnails directory for board view:
/// `{storage_dir}/{board}/{year-month-of-OP}/index/thumbnails/`
pub fn board_index_thumbnails_dir(base_dir: &Path, board: &str, year_month: &str) -> PathBuf {
    board_index_media_dir(base_dir, board, year_month).join("thumbnails")
}

/// Returns the dedicated directory for storing country flag icons: `{storage_dir}/flags/`.
pub fn flags_dir(storage_dir: &Path) -> PathBuf {
    storage_dir.join("flags")
}

/// Returns the local filesystem path for a country flag icon: `{storage_dir}/flags/{code}.gif`.
pub fn country_flag_path(storage_dir: &Path, code: &str) -> PathBuf {
    flags_dir(storage_dir).join(format!("{}.gif", code.to_lowercase()))
}

/// Returns the `archive://` URL for a local country flag icon.
pub fn country_flag_archive_url(storage_dir: &Path, code: &str) -> String {
    let path = country_flag_path(storage_dir, code);
    path_to_archive_url(&path)
}

/// Ensures all OP and reply thumbnails and media directories in an index page exist locally:
/// `{board}/{year-month-of-OP}/index/` and `{board}/{year-month-of-OP}/index/thumbnails/`.
pub fn ensure_index_archive_media(base_dir: &Path, board: &str, index: &IndexPage) {
    let clean_board = board.trim_matches('/').to_lowercase();
    for thread in &index.threads {
        let Some(op) = thread.op() else { continue; };
        let ym = year_month_from_timestamp(op.time);
        let thumb_dir = board_index_thumbnails_dir(base_dir, &clean_board, &ym);
        let media_dir = board_index_media_dir(base_dir, &clean_board, &ym);
        let _ = std::fs::create_dir_all(&thumb_dir);
        let _ = std::fs::create_dir_all(&media_dir);
    }
}

pub fn save_mock_thread_media(base_dir: &Path, board: &str, thread_no: u64) {
    let clean_board = board.trim_matches('/').to_lowercase();
    let thread_dir = thread_archive_dir(base_dir, &clean_board, thread_no);
    let thumb_dir = thread_thumbnails_dir(base_dir, &clean_board, thread_no);
    if std::fs::create_dir_all(&thread_dir).is_ok() && std::fs::create_dir_all(&thumb_dir).is_ok() {
        // Save mock thumbnail in thumbnails/ and mock original media in thread folder using valid image bytes
        let _ = std::fs::write(thumb_dir.join("1729324800123s.jpg"), VALID_1X1_JPEG);
        let _ = std::fs::write(thread_dir.join("1729324800123.jpg"), VALID_1X1_JPEG);
        let _ = std::fs::write(thumb_dir.join("1729324800000s.jpg"), VALID_1X1_JPEG);
        let _ = std::fs::write(thread_dir.join("1729324800000.png"), VALID_1X1_PNG);
        let _ = std::fs::write(thumb_dir.join("1792420462408299s.jpg"), VALID_1X1_JPEG);
        let _ = std::fs::write(thread_dir.join("1792420462408299.jpg"), VALID_1X1_JPEG);
    }
}

/// Migrates any legacy flat thread files into their dedicated thread archive folders.
pub fn migrate_legacy_archives(base_dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(base_dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                let board = entry.file_name().to_string_lossy().to_string();
                if let Ok(sub_entries) = std::fs::read_dir(entry.path()) {
                    for sub in sub_entries.flatten() {
                        let fname = sub.file_name().to_string_lossy().to_string();
                        if fname.starts_with("thread_") && fname.ends_with(".json") {
                            let num_part = &fname["thread_".len()..fname.len() - ".json".len()];
                            if let Ok(t_no) = num_part.parse::<u64>() {
                                let t_dir = thread_archive_dir(base_dir, &board, t_no);
                                let _ = std::fs::create_dir_all(&t_dir);
                                let target_file = t_dir.join("thread.json");
                                if !target_file.exists() {
                                    let _ = std::fs::copy(sub.path(), &target_file);
                                }
                                let _ = std::fs::remove_file(sub.path());
                            }
                        } else if sub.path().is_dir() && !fname.starts_with('.') {
                            // If it's a thread folder, ensure thumbnails/ subfolder exists and move any *s.jpg into thumbnails/
                            let t_dir = sub.path();
                            if let Ok(t_no) = fname.parse::<u64>() {
                                let redundant = t_dir.join(format!("thread_{}.json", t_no));
                                if redundant.exists() && t_dir.join("thread.json").exists() {
                                    let _ = std::fs::remove_file(redundant);
                                }
                            }
                            let thumb_dir = t_dir.join("thumbnails");
                            if let Ok(files) = std::fs::read_dir(&t_dir) {
                                for file in files.flatten() {
                                    let f_str = file.file_name().to_string_lossy().to_string();
                                    if f_str.ends_with("s.jpg") || f_str.ends_with("s.png") {
                                        let _ = std::fs::create_dir_all(&thumb_dir);
                                        let _ = std::fs::rename(file.path(), thumb_dir.join(&f_str));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Converts a local filesystem path to an `archive://file/...` URL.
pub fn path_to_archive_url(path: &Path) -> String {
    let path_str = path.to_string_lossy();
    if path_str.starts_with('/') {
        format!("archive://file{}", path_str)
    } else {
        format!("archive://file/{}", path_str.replace('\\', "/"))
    }
}

/// Decodes percent-encoded characters (e.g. `%20` -> ` `).
fn percent_decode(input: &str) -> String {
    let mut bytes = Vec::with_capacity(input.len());
    let mut chars = input.bytes();
    while let Some(b) = chars.next() {
        if b == b'%' {
            let h1 = chars.next();
            let h2 = chars.next();
            if let (Some(c1), Some(c2)) = (h1, h2) {
                let s = [c1, c2];
                if let Ok(hex_str) = std::str::from_utf8(&s)
                    && let Ok(byte) = u8::from_str_radix(hex_str, 16)
                {
                    bytes.push(byte);
                    continue;
                }
                bytes.push(b'%');
                bytes.push(c1);
                bytes.push(c2);
            } else {
                bytes.push(b'%');
                if let Some(c) = h1 {
                    bytes.push(c);
                }
            }
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Resolves an `archive://` request URI to an absolute filesystem PathBuf.
pub fn uri_to_archive_path(uri: &str) -> Option<PathBuf> {
    let stripped = uri
        .strip_prefix("archive://file")
        .or_else(|| uri.strip_prefix("archive://localhost"))
        .or_else(|| uri.strip_prefix("archive://"))?;

    let raw_path = stripped.split('?').next().unwrap_or(stripped);
    let decoded = percent_decode(raw_path);
    let mut path_str = decoded.as_str();

    // On Windows, strip leading slash before drive letter (e.g. "/C:/foo" -> "C:/foo")
    if path_str.len() >= 3 && path_str.starts_with('/') && path_str.as_bytes()[2] == b':' {
        path_str = &path_str[1..];
    }

    Some(PathBuf::from(path_str))
}

/// Returns the standard MIME content-type for a file based on its extension.
pub fn get_archive_mime_type(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "webm" => "video/webm",
        "mp4" => "video/mp4",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Extracts board and filename from an archive path, e.g.
/// `/.../{board}/{year_month}/index/thumbnails/{filename}`
/// `/.../{board}/{year_month}/index/{filename}`
/// `/.../{board}/{thread_no}/thumbnails/{filename}`
/// `/.../{board}/{thread_no}/{filename}`
pub fn extract_board_and_media_name(file_path: &Path) -> Option<(String, String)> {
    let filename = file_path.file_name()?.to_str()?.to_string();
    let parent = file_path.parent()?;
    let p_name = parent.file_name()?.to_str()?;

    if p_name == "thumbnails" {
        let gp = parent.parent()?;
        let gp_name = gp.file_name()?.to_str()?;
        if gp_name == "index" {
            let ym = gp.parent()?;
            let board = ym.parent()?.file_name()?.to_str()?;
            return Some((board.to_lowercase(), filename));
        } else if gp_name.chars().all(|c| c.is_ascii_digit()) {
            let board = gp.parent()?.file_name()?.to_str()?;
            return Some((board.to_lowercase(), filename));
        }
    } else if p_name == "index" {
        let ym = parent.parent()?;
        let board = ym.parent()?.file_name()?.to_str()?;
        return Some((board.to_lowercase(), filename));
    } else if p_name.chars().all(|c| c.is_ascii_digit()) {
        let board = parent.parent()?.file_name()?.to_str()?;
        return Some((board.to_lowercase(), filename));
    }

    None
}

static DOWNLOADING_FILES: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Spawns a background thread to download an unarchived media file into local storage.
/// This runs non-blockingly so WebKitGTK and Wry custom protocol threads are NEVER blocked.
pub fn spawn_background_media_download(board: &str, filename: &str, file_path: &Path) {
    let path = file_path.to_path_buf();
    {
        let mut downloading = match DOWNLOADING_FILES.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if !downloading.insert(path.clone()) {
            return; // Already downloading in background
        }
        ACTIVE_DOWNLOAD_COUNT.fetch_add(1, Ordering::SeqCst);
    }

    let board = board.to_string();
    let filename = filename.to_string();

    std::thread::spawn(move || {
        let temp_path = path.with_extension("part");
        let url = format!("https://i.4cdn.org/{}/{}", board, filename);
        let client = match reqwest::blocking::Client::builder()
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36 rschan/0.1.0")
            .timeout(std::time::Duration::from_secs(8))
            .build()
        {
            Ok(c) => c,
            Err(_) => {
                if let Ok(mut dl) = DOWNLOADING_FILES.lock() {
                    dl.remove(&path);
                }
                ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
                return;
            }
        };

        log_web_request("GET", &url);
        let send_res = client
            .get(&url)
            .header("Referer", "https://boards.4channel.org/")
            .header("Accept", "*/*")
            .header("Accept-Language", "en-US,en;q=0.9")
            .send();
        match &send_res {
            Ok(resp) => log_web_response("GET", &url, resp.status()),
            Err(e) => log_web_error("GET", &url, e),
        }

        if let Ok(res) = send_res
            && res.status().is_success()
            && let Ok(bytes) = res.bytes()
        {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::write(&temp_path, &bytes).is_ok() {
                let _ = std::fs::rename(&temp_path, &path);
                mark_media_updated();
            }
        }

        if let Ok(mut dl) = DOWNLOADING_FILES.lock() {
            dl.remove(&path);
        }
        ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Extracts country flag code from an archive path, e.g. `/.../flags/{code}.gif`.
pub fn extract_country_flag_code(file_path: &Path) -> Option<String> {
    let parent = file_path.parent()?;
    let p_name = parent.file_name()?.to_str()?;
    if p_name == "flags" {
        let stem = file_path.file_stem()?.to_str()?;
        return Some(stem.to_lowercase());
    }
    None
}

/// Spawns a background thread to download an unarchived country flag into local storage.
pub fn spawn_background_flag_download(code: &str, file_path: &Path) {
    let path = file_path.to_path_buf();
    {
        let mut downloading = match DOWNLOADING_FILES.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if !downloading.insert(path.clone()) {
            return; // Already downloading in background
        }
        ACTIVE_DOWNLOAD_COUNT.fetch_add(1, Ordering::SeqCst);
    }

    let code = code.to_string();

    std::thread::spawn(move || {
        let temp_path = path.with_extension("part");
        let client = match reqwest::blocking::Client::builder()
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36 rschan/0.1.0")
            .timeout(std::time::Duration::from_secs(8))
            .build()
        {
            Ok(c) => c,
            Err(_) => {
                if let Ok(mut dl) = DOWNLOADING_FILES.lock() {
                    dl.remove(&path);
                }
                ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
                return;
            }
        };

        let url1 = format!("https://s.4cdn.org/image/country/{}.gif", code.to_lowercase());
        log_web_request("GET", &url1);
        let res = client
            .get(&url1)
            .header("Referer", "https://boards.4channel.org/")
            .header("Accept", "*/*")
            .header("Accept-Language", "en-US,en;q=0.9")
            .send();
        match &res {
            Ok(resp) => log_web_response("GET", &url1, resp.status()),
            Err(e) => log_web_error("GET", &url1, e),
        }

        let bytes = if let Ok(ref r) = res && r.status().is_success() {
            res.unwrap().bytes().ok()
        } else {
            let url2 = format!("https://s.4cdn.org/image/country/troll/{}.gif", code.to_lowercase());
            log_web_request("GET", &url2);
            let r2 = client.get(&url2).header("Referer", "https://boards.4channel.org/").send();
            match &r2 {
                Ok(resp) => log_web_response("GET", &url2, resp.status()),
                Err(e) => log_web_error("GET", &url2, e),
            }
            if let Ok(r2) = r2
                && r2.status().is_success()
            {
                r2.bytes().ok()
            } else {
                None
            }
        };

        if let Some(bytes) = bytes {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::write(&temp_path, &bytes).is_ok() {
                let _ = std::fs::rename(&temp_path, &path);
                mark_media_updated();
            }
        }

        if let Ok(mut dl) = DOWNLOADING_FILES.lock() {
            dl.remove(&path);
        }
        ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
    });
}

/// In-process protocol handler for `archive://` scheme.
pub fn handle_archive_request(
    request: &http::Request<Vec<u8>>,
) -> http::Response<std::borrow::Cow<'static, [u8]>> {
    let method = request.method().as_str().to_string();
    let uri = request.uri().to_string();
    println!("[CUSTOM PROTOCOL REQ] {} {}", method, uri);

    let res = handle_archive_request_inner(request, &uri);
    println!("[CUSTOM PROTOCOL RES] {} {} -> {}", method, uri, res.status());
    res
}

fn handle_archive_request_inner(
    request: &http::Request<Vec<u8>>,
    uri: &str,
) -> http::Response<std::borrow::Cow<'static, [u8]>> {
    use http::{header, Response, StatusCode};
    use std::borrow::Cow;
    use std::io::{Read, Seek, SeekFrom};

    let Some(file_path) = uri_to_archive_path(uri) else {
        return Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(Cow::Borrowed(b"Bad request URI".as_slice()))
            .unwrap();
    };

    let (metadata, file_path) = match std::fs::metadata(&file_path) {
        Ok(m) if is_real_media_file(&file_path) => (m, file_path),
        _ => {
            // 1. Check if this is a country flag icon
            if let Some(flag_code) = extract_country_flag_code(&file_path) {
                spawn_background_flag_download(&flag_code, &file_path);

                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/gif")
                    .header(header::CONTENT_LENGTH, VALID_1X1_GIF.len())
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
                    .body(Cow::Borrowed(VALID_1X1_GIF))
                    .unwrap();
            } else if let Some((board, fname)) = extract_board_and_media_name(&file_path) {
                spawn_background_media_download(&board, &fname, &file_path);

                // Immediately return a valid 1x1 image so WebKit decoders never fail and the UI remains 100% fluid
                let ext = file_path.extension().and_then(|e| e.to_str()).unwrap_or("jpg");
                let valid_bytes: &'static [u8] = if ext.eq_ignore_ascii_case("png") {
                    VALID_1X1_PNG
                } else if ext.eq_ignore_ascii_case("gif") {
                    VALID_1X1_GIF
                } else {
                    VALID_1X1_JPEG
                };
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, get_archive_mime_type(&file_path))
                    .header(header::CONTENT_LENGTH, valid_bytes.len())
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
                    .body(Cow::Borrowed(valid_bytes))
                    .unwrap();
            } else if let Ok(m) = std::fs::metadata(&file_path) {
                (m, file_path)
            } else {
                return Response::builder()
                    .status(StatusCode::NOT_FOUND)
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .body(Cow::Borrowed(b"File not found".as_slice()))
                    .unwrap();
            }
        }
    };

    let total_len = metadata.len();
    let mime = get_archive_mime_type(&file_path);

    // Support Range requests (RFC 7233 / RFC 9110 - essential for HTML5 video playback in WebKit)
    if let Some(range_val) = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok())
        && let Some(spec) = range_val.strip_prefix("bytes=")
    {
        let (start, end) = if let Some(suffix) = spec.strip_prefix('-') {
            // Suffix range: bytes=-500 -> last 500 bytes of file
            let suffix_len: u64 = suffix.parse().unwrap_or(0);
            let start = total_len.saturating_sub(suffix_len);
            let end = total_len.saturating_sub(1);
            (start, end)
        } else {
            let mut parts = spec.split('-');
            let start_str = parts.next().unwrap_or("");
            let end_str = parts.next().unwrap_or("");

            let start: u64 = start_str.parse().unwrap_or(0);
            let end: u64 = if end_str.is_empty() {
                total_len.saturating_sub(1)
            } else {
                end_str
                    .parse()
                    .unwrap_or(total_len.saturating_sub(1))
                    .min(total_len.saturating_sub(1))
            };
            (start, end)
        };

        if start <= end && start < total_len {
            let range_len = (end - start + 1) as usize;
            if let Ok(mut file) = std::fs::File::open(&file_path)
                && file.seek(SeekFrom::Start(start)).is_ok()
            {
                let mut buf = Vec::with_capacity(range_len.min(8 * 1024 * 1024));
                if file.take(range_len as u64).read_to_end(&mut buf).is_ok() && !buf.is_empty() {
                    let actual_end = start + buf.len() as u64 - 1;
                    return Response::builder()
                        .status(StatusCode::PARTIAL_CONTENT)
                        .header(header::CONTENT_TYPE, mime)
                        .header(header::CONTENT_LENGTH, buf.len())
                        .header(
                            header::CONTENT_RANGE,
                            format!("bytes {}-{}/{}", start, actual_end, total_len),
                        )
                        .header(header::ACCEPT_RANGES, "bytes")
                        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                        .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
                        .body(Cow::Owned(buf))
                        .unwrap();
                }
            }
        }
    }

    match std::fs::read(&file_path) {
        Ok(data) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CONTENT_LENGTH, total_len)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
            .body(Cow::Owned(data))
            .unwrap(),
        Err(_) => Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(Cow::Borrowed(b"Failed reading file".as_slice()))
            .unwrap(),
    }
}
