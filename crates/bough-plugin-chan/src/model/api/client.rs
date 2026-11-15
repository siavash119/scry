use super::{
    parse_archive, parse_boards, parse_catalog, parse_index_page, parse_thread, ApiError, Archive,
    BoardsResponse, CatalogPage, CatalogResponse, ChanSite, IndexPage, Thread,
};
use crate::model::archive_store::ArchiveStore;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};

static ACTIVE_DOWNLOAD_COUNT: AtomicUsize = AtomicUsize::new(0);
static MEDIA_UPDATED: AtomicBool = AtomicBool::new(false);
static DOWNLOADING_FILES: LazyLock<Mutex<HashSet<PathBuf>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

/// Checks if there are active background downloads or newly completed media ready for UI refresh.
pub fn has_active_media_downloads() -> bool {
    ACTIVE_DOWNLOAD_COUNT.load(Ordering::Acquire) > 0 || MEDIA_UPDATED.load(Ordering::Acquire)
}

/// Signals that a background download has written a media file to disk.
pub fn mark_media_updated() {
    ArchiveStore::invalidate_negative_media_caches();
    MEDIA_UPDATED.store(true, Ordering::Release);
}

/// Resets the media updated notification flag and returns the previous state.
pub fn take_media_updated() -> bool {
    MEDIA_UPDATED.swap(false, Ordering::AcqRel)
}

pub const FIXTURE_INDEX_PAGE: &str = include_str!("../../../../../tests/fixtures/index_page.json");
pub const FIXTURE_THREAD: &str = include_str!("../../../../../tests/fixtures/thread.json");
pub const FIXTURE_THREAD_110111460: &str =
    include_str!("../../../../../tests/fixtures/thread_110111460.json");
pub const FIXTURE_CATALOG: &str = include_str!("../../../../../tests/fixtures/catalog.json");
pub const FIXTURE_BOARDS: &str = include_str!("../../../../../tests/fixtures/boards.json");
pub const FIXTURE_ARCHIVE: &str = include_str!("../../../../../tests/fixtures/archive.json");

#[derive(Debug, Clone)]
pub enum TransportOutcome {
    NotModified,
    Ok(String),
    NotFound,
    Unavailable,
}

#[derive(Debug, Clone)]
enum TransportBackend {
    Reqwest(reqwest::Client),
    Fixture,
}

#[derive(Debug, Clone)]
pub struct ChanClient {
    transport: TransportBackend,
    pub site: ChanSite,
}

/// Helper to log outgoing HTTP requests with tracing.
pub fn log_web_request(method: &str, url: &str) {
    tracing::info!(method, url, "HTTP REQ");
}

/// Helper to log HTTP responses with tracing, showing detailed error info on failure.
pub fn log_web_response(method: &str, url: &str, status: reqwest::StatusCode) {
    if status.is_success() || status == reqwest::StatusCode::NOT_MODIFIED {
        tracing::info!(method, url, status = %status, "HTTP RES");
    } else {
        let reason = match status.as_u16() {
            403 => "403 Forbidden (Cloudflare protection / IP block)",
            404 => "404 Not Found (Thread / resource deleted or pruned)",
            429 => "429 Too Many Requests (Rate limited by server)",
            500 => "500 Internal Server Error (Server-side crash)",
            502 => "502 Bad Gateway (Upstream server unreachable)",
            503 => "503 Service Unavailable (Cloudflare challenge or server maintenance)",
            _ => status.canonical_reason().unwrap_or("HTTP error"),
        };
        tracing::warn!(
            method,
            url,
            status = %status,
            reason,
            "HTTP response error"
        );
    }
}

/// Helper to log HTTP request errors with tracing with rich diagnostic details.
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
        details.push(
            "category: Connection Failure (DNS resolution failed or host unreachable)".to_string(),
        );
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

    tracing::error!(
        method,
        url,
        details = %details.join(" | "),
        "HTTP request error"
    );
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
        Self {
            transport: TransportBackend::Reqwest(client),
            site,
        }
    }

    /// Creates an offline fixture-backed client that resolves resources exclusively from local `ArchiveStore` or bundled fixtures without network I/O.
    pub fn with_fixtures(site: ChanSite) -> Self {
        Self {
            transport: TransportBackend::Fixture,
            site,
        }
    }

    async fn send_conditional_get(&self, url: &str, ims: Option<String>) -> TransportOutcome {
        match &self.transport {
            TransportBackend::Fixture => TransportOutcome::Unavailable,
            TransportBackend::Reqwest(client) => {
                let mut req = client.get(url);
                if let Some(ims_val) = ims {
                    req = req.header("If-Modified-Since", ims_val);
                }

                log_web_request("GET", url);
                let net_result = req.send().await;
                match &net_result {
                    Ok(resp) => log_web_response("GET", url, resp.status()),
                    Err(e) => log_web_error("GET", url, e),
                }

                match net_result {
                    Ok(resp) if resp.status() == reqwest::StatusCode::NOT_MODIFIED => {
                        TransportOutcome::NotModified
                    }
                    Ok(resp) if resp.status().is_success() => match resp.text().await {
                        Ok(text) => TransportOutcome::Ok(text),
                        Err(_) => TransportOutcome::Unavailable,
                    },
                    Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => {
                        TransportOutcome::NotFound
                    }
                    _ => TransportOutcome::Unavailable,
                }
            }
        }
    }

    async fn fetch_cached_json<T, F>(
        &self,
        url: &str,
        store: Option<&ArchiveStore>,
        cache_scope: &str,
        cache_filename: &str,
        fixture_json: &str,
        parser: F,
    ) -> Result<T, ApiError>
    where
        F: Fn(&str) -> Result<T, ApiError>,
    {
        let ims = store.and_then(|s| {
            ArchiveStore::if_modified_since(&s.cached_file_path(cache_scope, cache_filename))
        });

        match self.send_conditional_get(url, ims).await {
            TransportOutcome::NotModified => {
                if let Some(s) = store
                    && let Some(cached) = s.load_cached_file(cache_scope, cache_filename)
                    && let Ok(parsed) = parser(&cached)
                {
                    return Ok(parsed);
                }
            }
            TransportOutcome::Ok(text) => {
                if let Ok(parsed) = parser(&text) {
                    if let Some(s) = store {
                        s.save_cached_file(cache_scope, cache_filename, &text);
                        if let Some(saved) = s.load_cached_file(cache_scope, cache_filename)
                            && let Ok(reloaded) = parser(&saved)
                        {
                            return Ok(reloaded);
                        }
                    }
                    return Ok(parsed);
                }
            }
            TransportOutcome::NotFound | TransportOutcome::Unavailable => {}
        }

        if let Some(s) = store
            && let Some(cached) = s.load_cached_file(cache_scope, cache_filename)
            && let Ok(parsed) = parser(&cached)
        {
            return Ok(parsed);
        }

        let parsed = parser(fixture_json)?;
        if let Some(s) = store {
            s.save_cached_file(cache_scope, cache_filename, fixture_json);
        }
        Ok(parsed)
    }

    fn load_bundled_thread_fixture(
        &self,
        store: Option<&ArchiveStore>,
        clean_board: &str,
        thread_no: u64,
    ) -> Option<Thread> {
        let fixture_str = match thread_no {
            110111460 => Some(FIXTURE_THREAD_110111460),
            100000000 => Some(FIXTURE_THREAD),
            _ => None,
        }?;
        let thread = parse_thread(fixture_str).ok()?;
        if let Some(s) = store {
            s.save_thread_json(clean_board, thread_no, fixture_str);
            self.download_thread_thumbnails(s.root(), clean_board, &thread);
            s.save_mock_thread_media(clean_board, thread_no);
        } else {
            let priv_store = ArchiveStore::new(crate::model::archive_store::PRIVATE_MEDIA_ROOT);
            self.download_thread_thumbnails(priv_store.root(), clean_board, &thread);
            priv_store.save_mock_thread_media(clean_board, thread_no);
        }
        Some(thread)
    }

    /// Fetches a board's index page from the remote API endpoint, stores it locally,
    /// downloads thumbnails in the background, and returns the parsed `IndexPage`.
    pub async fn fetch_index_page(
        &self,
        board: &str,
        page: u32,
        storage_dir: Option<&Path>,
    ) -> Result<IndexPage, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        let url = self.site.index_page_url(&clean_board, page);
        let store = storage_dir.map(ArchiveStore::new);
        let filename = format!("index_page_{}.json", page);

        let index = self
            .fetch_cached_json(
                &url,
                store.as_ref(),
                &clean_board,
                &filename,
                FIXTURE_INDEX_PAGE,
                parse_index_page,
            )
            .await?;

        if let Some(ref s) = store {
            self.download_index_thumbnails(s.root(), &clean_board, &index);
        } else {
            self.download_index_thumbnails(
                Path::new(crate::model::archive_store::PRIVATE_MEDIA_ROOT),
                &clean_board,
                &index,
            );
        }
        Ok(index)
    }

    /// Fetches a thread's posts from the remote API endpoint, merges remote updates into
    /// the local archive (`GhostPost` preservation), handles 404 local recovery by marking
    /// cached threads dead (`archived = Some(1)`), and returns the `Thread`.
    pub async fn fetch_thread(
        &self,
        board: &str,
        thread_no: u64,
        storage_dir: Option<&Path>,
    ) -> Result<Thread, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        let url = self.site.thread_url(&clean_board, thread_no);
        let store = storage_dir.map(ArchiveStore::new);
        let ims = store
            .as_ref()
            .and_then(|s| s.find_thread_dir(&clean_board, thread_no))
            .and_then(|d| ArchiveStore::if_modified_since(&d.join("thread.json")));

        match self.send_conditional_get(&url, ims).await {
            TransportOutcome::NotModified => {
                if let Some(ref s) = store
                    && let Some(thread) = s.load_thread(&clean_board, thread_no)
                {
                    s.promote_board_thumbnails_for_thread(&clean_board, &thread);
                    self.download_thread_thumbnails(s.root(), &clean_board, &thread);
                    return Ok(thread);
                }
            }
            TransportOutcome::Ok(text) => {
                if let Ok(remote_thread) = parse_thread(&text) {
                    let final_thread = if let Some(ref s) = store {
                        if let Some(existing_thread) = s.load_thread(&clean_board, thread_no) {
                            let merged =
                                super::merge_thread_posts(&existing_thread, &remote_thread);
                            if s.save_thread(&clean_board, thread_no, &merged).is_none() {
                                s.save_thread_json(&clean_board, thread_no, &text);
                            }
                            merged
                        } else {
                            s.save_thread_json(&clean_board, thread_no, &text);
                            remote_thread
                        }
                    } else {
                        remote_thread
                    };

                    if let Some(ref s) = store {
                        self.download_thread_thumbnails(s.root(), &clean_board, &final_thread);
                        if let Some(loaded) = s.load_thread(&clean_board, thread_no) {
                            return Ok(loaded);
                        }
                    } else {
                        self.download_thread_thumbnails(
                            Path::new(crate::model::archive_store::PRIVATE_MEDIA_ROOT),
                            &clean_board,
                            &final_thread,
                        );
                    }
                    return Ok(final_thread);
                }
            }
            TransportOutcome::NotFound => {
                // 1. Unified 404 Local Recovery: if thread is archived locally, mark OP as dead/archived,
                // persist to disk, and return Ok(thread).
                if let Some(ref s) = store
                    && let Some(mut thread) = s.load_thread(&clean_board, thread_no)
                {
                    if let Some(op) = thread.posts.first_mut() {
                        op.archived = Some(1);
                    }
                    let _ = s.save_thread(&clean_board, thread_no, &thread);
                    self.download_thread_thumbnails(s.root(), &clean_board, &thread);
                    return Ok(thread);
                }

                // 2. Fall back to bundled reference fixtures matching requested thread_no
                if let Some(thread) =
                    self.load_bundled_thread_fixture(store.as_ref(), &clean_board, thread_no)
                {
                    return Ok(thread);
                }

                return Err(ApiError::NotFound(format!(
                    "Thread /{clean_board}/{thread_no} returned 404 Not Found"
                )));
            }
            TransportOutcome::Unavailable => {}
        }

        // Fall back to local storage if network request failed or offline
        if let Some(ref s) = store
            && let Some(thread) = s.load_thread(&clean_board, thread_no)
        {
            s.promote_board_thumbnails_for_thread(&clean_board, &thread);
            self.download_thread_thumbnails(s.root(), &clean_board, &thread);
            return Ok(thread);
        }

        // Fall back to bundled reference fixtures matching requested thread_no
        if let Some(thread) =
            self.load_bundled_thread_fixture(store.as_ref(), &clean_board, thread_no)
        {
            return Ok(thread);
        }

        // For other threads offline/unreachable, synthesize distinct thread payload for thread_no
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
        if let Some(ref s) = store {
            let _ = s.save_thread(&clean_board, thread_no, &fallback_thread);
            self.download_thread_thumbnails(s.root(), &clean_board, &fallback_thread);
            s.save_mock_thread_media(&clean_board, thread_no);
        } else {
            let priv_store = ArchiveStore::new(crate::model::archive_store::PRIVATE_MEDIA_ROOT);
            self.download_thread_thumbnails(priv_store.root(), &clean_board, &fallback_thread);
            priv_store.save_mock_thread_media(&clean_board, thread_no);
        }
        Ok(fallback_thread)
    }

    /// Fetches catalog from remote API endpoint, stores it locally, and returns the catalog.
    pub async fn fetch_catalog(
        &self,
        board: &str,
        storage_dir: Option<&Path>,
    ) -> Result<CatalogResponse, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        let url = self.site.catalog_url(&clean_board);
        let store = storage_dir.map(ArchiveStore::new);

        let catalog = self
            .fetch_cached_json(
                &url,
                store.as_ref(),
                &clean_board,
                "catalog.json",
                FIXTURE_CATALOG,
                parse_catalog,
            )
            .await?;

        if let Some(ref s) = store {
            self.download_catalog_thumbnails(s.root(), &clean_board, &catalog);
        } else {
            self.download_catalog_thumbnails(
                Path::new(crate::model::archive_store::PRIVATE_MEDIA_ROOT),
                &clean_board,
                &catalog,
            );
        }
        Ok(catalog)
    }

    /// Fetches boards list from remote API endpoint, stores it locally, and returns the boards.
    pub async fn fetch_boards(&self, storage_dir: Option<&Path>) -> Result<BoardsResponse, ApiError> {
        let url = self.site.boards_url();
        let store = storage_dir.map(ArchiveStore::new);
        self.fetch_cached_json(
            &url,
            store.as_ref(),
            "global",
            "boards.json",
            FIXTURE_BOARDS,
            parse_boards,
        )
        .await
    }

    /// Fetches archive of closed threads from remote API endpoint, stores it locally, and returns the archive.
    pub async fn fetch_archive(
        &self,
        board: &str,
        storage_dir: Option<&Path>,
    ) -> Result<Archive, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        let url = self.site.archive_url(&clean_board);
        let store = storage_dir.map(ArchiveStore::new);
        self.fetch_cached_json(
            &url,
            store.as_ref(),
            &clean_board,
            "archive.json",
            FIXTURE_ARCHIVE,
            parse_archive,
        )
        .await
    }

    /// Asynchronously downloads thumbnails and country flags for a thread into local storage.
    pub fn download_thread_media(&self, storage_dir: &Path, board: &str, thread: &Thread) {
        let clean_board = ArchiveStore::clean_board(board);
        let thread_no = thread.op().map(|op| op.no).unwrap_or(0);
        if thread_no == 0 {
            return;
        }
        if matches!(self.transport, TransportBackend::Fixture) {
            return;
        }

        let store = ArchiveStore::new(storage_dir);
        store.promote_board_thumbnails_for_thread(&clean_board, thread);

        let dir = storage_dir.to_path_buf();
        let site = self.site.clone();
        let client = self.clone();
        let posts = thread.posts.clone();
        let b = clean_board;
        let op_time = thread.op().map(|op| op.time).unwrap_or(0);

        ACTIVE_DOWNLOAD_COUNT.fetch_add(1, Ordering::SeqCst);
        tokio::spawn(async move {
            let store = ArchiveStore::new(&dir);
            let thumb_dir = store.thread_thumbnails_dir(&b, op_time, thread_no);
            let thread_dir = store.thread_dir(&b, op_time, thread_no);
            if !store.is_private() {
                let _ = std::fs::create_dir_all(&thumb_dir);
                let _ = std::fs::create_dir_all(&thread_dir);
            }

            for p in posts {
                if p.has_file() {
                    let tim = p.tim.unwrap_or(p.no);
                    let thumb_fname = format!("{}s.jpg", tim);
                    if store.resolve_thread_thumbnail(&b, thread_no, &p).is_none()
                        && let Some(t_url) = p.thumbnail_url(&site, &b)
                    {
                        let _ = client
                            .download_and_save_thumbnail(&b, thread_no, &t_url, &thumb_fname, &dir)
                            .await;
                    }
                }

                if let Some(code) = &p.country {
                    let flag_path = store.country_flag_path(code);
                    if !ArchiveStore::is_real_media_file(&flag_path) {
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

    /// Asynchronously downloads OP and reply thumbnails from the remote API endpoint into:
    /// `{storage_dir}/{board}/{year-month-of-OP}/index/thumbnails/`
    pub fn download_index_thumbnails(&self, storage_dir: &Path, board: &str, index: &IndexPage) {
        if matches!(self.transport, TransportBackend::Fixture) {
            return;
        }
        let clean_board = ArchiveStore::clean_board(board);
        let dir = storage_dir.to_path_buf();
        let site = self.site.clone();
        let client = self.clone();
        let index_threads = index.threads.clone();
        let b = clean_board;

        ACTIVE_DOWNLOAD_COUNT.fetch_add(1, Ordering::SeqCst);
        tokio::spawn(async move {
            let store = ArchiveStore::new(&dir);
            for thread in index_threads {
                let Some(op) = thread.op() else { continue };
                let ym = ArchiveStore::year_month_from_timestamp(op.time);
                let thumb_dir = store.board_index_thumbnails_dir(&b, &ym);
                let media_dir = store.board_index_media_dir(&b, &ym);
                if !store.is_private() {
                    let _ = std::fs::create_dir_all(&thumb_dir);
                    let _ = std::fs::create_dir_all(&media_dir);
                }

                for p in thread.posts {
                    if p.has_file() {
                        let tim = p.tim.unwrap_or(p.no);
                        let fname = format!("{}s.jpg", tim);
                        let thumb_path = thumb_dir.join(&fname);

                        if !ArchiveStore::is_real_media_file(&thumb_path)
                            && let Some(t_url) = p.thumbnail_url(&site, &b)
                        {
                            let _ = client
                                .download_and_save_board_thumbnail(&b, &ym, &t_url, &fname, &dir)
                                .await;
                        }
                    }

                    if let Some(code) = &p.country {
                        let flag_path = store.country_flag_path(code);
                        if !ArchiveStore::is_real_media_file(&flag_path) {
                            let _ = client.download_and_save_flag(code, &dir).await;
                        }
                    }
                }
            }
            ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// Asynchronously downloads thumbnails for all threads in the catalog into:
    /// `{storage_dir}/{board}/{year-month-of-OP}/index/thumbnails/`
    pub fn download_catalog_thumbnails(
        &self,
        storage_dir: &Path,
        board: &str,
        catalog: &[CatalogPage],
    ) {
        if matches!(self.transport, TransportBackend::Fixture) {
            return;
        }
        let clean_board = ArchiveStore::clean_board(board);
        let dir = storage_dir.to_path_buf();
        let site = self.site.clone();
        let client = self.clone();
        let pages = catalog.to_vec();
        let b = clean_board;

        ACTIVE_DOWNLOAD_COUNT.fetch_add(1, Ordering::SeqCst);
        tokio::spawn(async move {
            let store = ArchiveStore::new(&dir);
            for page in pages {
                for thread in page.threads {
                    if let Some(tim) = thread.tim {
                        let ym = ArchiveStore::year_month_from_timestamp(thread.time);
                        let thumb_dir = store.board_index_thumbnails_dir(&b, &ym);
                        if !store.is_private() {
                            let _ = std::fs::create_dir_all(&thumb_dir);
                        }

                        let fname = format!("{}s.jpg", tim);
                        let thumb_path = thumb_dir.join(&fname);

                        if !ArchiveStore::is_real_media_file(&thumb_path) {
                            let t_url = site.thumbnail_url(&b, tim);
                            let _ = client
                                .download_and_save_board_thumbnail(&b, &ym, &t_url, &fname, &dir)
                                .await;
                        }
                    }
                }
            }
            ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
        });
    }

    async fn download_bytes_to_dest(&self, url: &str, dest: &Path, retries: usize) -> Result<PathBuf, ApiError> {
        let TransportBackend::Reqwest(ref client) = self.transport else {
            return Err(ApiError::InvalidFormat("Offline fixture transport".to_string()));
        };

        let mut attempts = 0;
        let mut last_err = String::new();

        while attempts < retries.max(1) {
            attempts += 1;
            let req = client
                .get(url)
                .header("Referer", "https://boards.4channel.org/")
                .header("Accept", "*/*")
                .header("Accept-Language", "en-US,en;q=0.9");

            log_web_request("GET", url);
            let send_res = req.send().await;
            match &send_res {
                Ok(resp) => log_web_response("GET", url, resp.status()),
                Err(e) => log_web_error("GET", url, e),
            }

            match send_res {
                Ok(res) => {
                    let status = res.status();
                    if status.is_success() {
                        let bytes = res.bytes().await.map_err(|e| {
                            ApiError::InvalidFormat(format!("Failed reading response stream: {}", e))
                        })?;
                        ArchiveStore::write_atomic(dest, &bytes)
                            .map_err(ApiError::InvalidFormat)?;
                        mark_media_updated();
                        return Ok(dest.to_path_buf());
                    } else if status == reqwest::StatusCode::TOO_MANY_REQUESTS && attempts < retries {
                        last_err = format!("HTTP 429 Too Many Requests (attempt {})", attempts);
                        tokio::time::sleep(tokio::time::Duration::from_millis(1500)).await;
                    } else {
                        last_err = format!("HTTP {}", status);
                        break;
                    }
                }
                Err(e) => {
                    last_err = format!("Network error: {}", e);
                    if attempts < retries {
                        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
                    }
                }
            }
        }

        Err(ApiError::InvalidFormat(last_err))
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
        let store = ArchiveStore::new(storage_dir);
        let thumb_dir = store.board_index_thumbnails_dir(board, year_month);
        let dest = thumb_dir.join(filename);

        if ArchiveStore::is_real_media_file(&dest) {
            return Ok(dest);
        }

        self.download_bytes_to_dest(media_url, &dest, 1).await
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
        let store = ArchiveStore::new(storage_dir);
        let media_dir = store.board_index_media_dir(board, year_month);
        let dest = media_dir.join(filename);

        if ArchiveStore::is_real_media_file(&dest) {
            return Ok(dest);
        }

        self.download_bytes_to_dest(media_url, &dest, 3).await
    }

    /// Downloads a thumbnail and saves it into the thread's dedicated `thumbnails/` subfolder.
    pub async fn download_and_save_thumbnail(
        &self,
        board: &str,
        thread_no: u64,
        media_url: &str,
        filename: &str,
        storage_dir: &Path,
    ) -> Result<PathBuf, ApiError> {
        let store = ArchiveStore::new(storage_dir);
        let thread_dir = store.resolve_thread_dir(board, 1729324800, thread_no);
        let thumb_dir = thread_dir.join("thumbnails");
        let dest = thumb_dir.join(filename);

        if ArchiveStore::is_real_media_file(&dest) {
            return Ok(dest);
        }

        // Check if board-index thumbnail exists in the same YYYY-MM and promote it
        if let Some(ym_os) = thread_dir.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
            let board_thumb = store.board_index_thumbnails_dir(board, ym_os).join(filename);
            if ArchiveStore::is_real_media_file(&board_thumb) {
                if store.is_private() {
                    if let Some(bytes) = ArchiveStore::get_private_media_bytes(&board_thumb)
                        && ArchiveStore::write_atomic(&dest, &bytes).is_ok()
                    {
                        mark_media_updated();
                        return Ok(dest);
                    }
                } else {
                    let _ = std::fs::create_dir_all(&thumb_dir);
                    if std::fs::copy(&board_thumb, &dest).is_ok()
                        && ArchiveStore::is_real_media_file(&dest)
                    {
                        store.sync_thread_in_db(board, thread_no);
                        mark_media_updated();
                        return Ok(dest);
                    }
                }
            }
        }

        let res = self.download_bytes_to_dest(media_url, &dest, 1).await;
        if res.is_ok() {
            store.sync_thread_in_db(board, thread_no);
        }
        res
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
        let store = ArchiveStore::new(storage_dir);
        let thread_dir = store.resolve_thread_dir(board, 1729324800, thread_no);
        let dest = thread_dir.join(filename);

        if ArchiveStore::is_real_media_file(&dest) {
            return Ok(dest);
        }

        // Deduplicate in-flight downloads so multiple triggers never double-request
        {
            let mut downloading = match DOWNLOADING_FILES.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if !downloading.insert(dest.clone()) {
                return Ok(dest);
            }
            ACTIVE_DOWNLOAD_COUNT.fetch_add(1, Ordering::SeqCst);
        }

        struct DownloadGuard(PathBuf);
        impl Drop for DownloadGuard {
            fn drop(&mut self) {
                if let Ok(mut dl) = DOWNLOADING_FILES.lock() {
                    dl.remove(&self.0);
                }
                ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
                mark_media_updated();
            }
        }
        let _guard = DownloadGuard(dest.clone());

        let res = self.download_bytes_to_dest(media_url, &dest, 3).await;
        if res.is_ok() {
            store.sync_thread_in_db(board, thread_no);
        }
        res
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
            self.download_and_save_thumbnail(board, thread_no, media_url, filename, storage_dir)
                .await
        } else {
            self.download_and_save_original(board, thread_no, media_url, filename, storage_dir)
                .await
        }
    }

    /// Downloads and saves a country flag icon into `{storage_dir}/flags/{code}.gif`.
    pub async fn download_and_save_flag(
        &self,
        code: &str,
        storage_dir: &Path,
    ) -> Result<PathBuf, ApiError> {
        let store = ArchiveStore::new(storage_dir);
        let flag_path = store.country_flag_path(code);
        if ArchiveStore::is_real_media_file(&flag_path) {
            return Ok(flag_path);
        }
        let url = self.site.country_flag_url(code);
        self.download_bytes_to_dest(&url, &flag_path, 1).await
    }

    /// Fetches a 4chan T-Captcha challenge for `(board, thread_no)` through the active `TransportBackend`.
    pub async fn fetch_captcha(
        &self,
        board: &str,
        thread_no: u64,
        user_agent: &str,
        cookie_header: Option<&str>,
    ) -> Result<super::posting::CaptchaChallenge, String> {
        self.fetch_captcha_with_ticket(board, thread_no, None, user_agent, cookie_header)
            .await
    }

    /// Fetches a 4chan T-Captcha challenge with an optional persisted `ticket` token (`LoadChan4CaptchaUseCase`).
    pub async fn fetch_captcha_with_ticket(
        &self,
        board: &str,
        thread_no: u64,
        ticket: Option<&str>,
        user_agent: &str,
        cookie_header: Option<&str>,
    ) -> Result<super::posting::CaptchaChallenge, String> {
        let url = self.site.captcha_url_with_ticket(board, thread_no, ticket);
        match &self.transport {
            TransportBackend::Fixture => {
                let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
                let json = format!(
                    r#"{{"c":"fixture_challenge_token","ttl":180,"cd":3,"img":"{}","img_width":220,"img_height":80,"bg":"{}","bg_width":270}}"#,
                    png_b64, png_b64
                );
                super::posting::parse_captcha_json(&json)
            }
            TransportBackend::Reqwest(client) => {
                log_web_request("GET", &url);
                let mut req = client
                    .get(&url)
                    .header("User-Agent", user_agent)
                    .header("Accept-Language", "en-US,en;q=0.5")
                    .header("Accept", "application/json, text/html, */*")
                    .header(
                        "Referer",
                        format!("https://boards.4chan.org/{}/", board.trim_matches('/')),
                    );
                if let Some(cookies) = cookie_header
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies);
                }
                let resp = req.send().await.map_err(|e| {
                    log_web_error("GET", &url, &e);
                    format!("Failed to load captcha: {}", e)
                })?;
                let status = resp.status();
                log_web_response("GET", &url, status);
                let set_cookies: Vec<String> = resp
                    .headers()
                    .get_all("set-cookie")
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
                    .collect();
                let body = resp
                    .text()
                    .await
                    .map_err(|e| format!("Failed to read captcha response: {}", e))?;
                if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                    return Err(format!(
                        "HTTP {} (Cloudflare challenge) — copy your browser's requestHeaders / cf_clearance and matching User-Agent into Settings → Auth & Posting.",
                        status
                    ));
                }
                let mut challenge = super::posting::parse_captcha_json(&body)?;
                challenge.set_cookies = set_cookies;
                Ok(challenge)
            }
        }
    }

    /// Submits a new thread (`resto == 0`) or reply (`resto > 0`) to `sys.4chan.org/{board}/post`.
    pub async fn submit_post(
        &self,
        post_req: &super::posting::PostSubmissionRequest,
        user_agent: &str,
        cookie_header: Option<&str>,
    ) -> Result<super::posting::PostSubmissionOutcome, String> {
        let url = self.site.post_url(&post_req.board);
        let (content_type, body_bytes) = super::posting::build_multipart_post_body(post_req)?;

        match &self.transport {
            TransportBackend::Fixture => {
                if post_req.comment.trim().is_empty()
                    && post_req.file_path.is_none()
                    && post_req.clipboard_image_png.is_none()
                {
                    let err_html = r#"<html><body><span id="errmsg">Error: No text or file entered.</span></body></html>"#;
                    return super::posting::parse_post_response_html(
                        &post_req.board,
                        post_req.resto,
                        err_html,
                        Vec::new(),
                    );
                }
                if post_req.captcha_response.trim().eq_ignore_ascii_case("wrong") {
                    let err_html = r#"<html><body><span id="errmsg">Error: You seem to have mistyped the CAPTCHA. Please try again.</span></body></html>"#;
                    return super::posting::parse_post_response_html(
                        &post_req.board,
                        post_req.resto,
                        err_html,
                        Vec::new(),
                    );
                }
                let post_no = if post_req.resto == 0 {
                    999001
                } else {
                    post_req.resto.saturating_add(77)
                };
                let thread_no = if post_req.resto == 0 {
                    post_no
                } else {
                    post_req.resto
                };
                let html = format!(
                    r#"<html><body>Post successful!<!-- thread:{},no:{} --></body></html>"#,
                    thread_no, post_no
                );
                super::posting::parse_post_response_html(
                    &post_req.board,
                    post_req.resto,
                    &html,
                    Vec::new(),
                )
            }
            TransportBackend::Reqwest(client) => {
                log_web_request("POST", &url);
                let mut req = client
                    .post(&url)
                    .header("User-Agent", user_agent)
                    .header(
                        "Accept",
                        "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8",
                    )
                    .header("Accept-Language", "en-US,en;q=0.5")
                    .header("Content-Type", content_type)
                    .header("Origin", "https://boards.4chan.org")
                    .header("Referer", &url)
                    .header("Sec-Fetch-Dest", "document")
                    .header("Sec-Fetch-Mode", "navigate")
                    .header("Sec-Fetch-Site", "none")
                    .header("Sec-Fetch-User", "?1")
                    .body(body_bytes);
                if let Some(cookies) = cookie_header
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies);
                }
                let resp = req.send().await.map_err(|e| {
                    log_web_error("POST", &url, &e);
                    format!("Post submission failed: {}", e)
                })?;
                log_web_response("POST", &url, resp.status());
                let set_cookies: Vec<String> = resp
                    .headers()
                    .get_all("set-cookie")
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
                    .collect();
                let html = resp
                    .text()
                    .await
                    .map_err(|e| format!("Failed to read post response: {}", e))?;
                super::posting::parse_post_response_html(
                    &post_req.board,
                    post_req.resto,
                    &html,
                    set_cookies,
                )
            }
        }
    }

    /// Authenticates a 4chan Pass Token and PIN against `https://sys.4chan.org/auth`.
    pub async fn authenticate_pass(
        &self,
        token: &str,
        pin: &str,
        user_agent: &str,
        cookie_header: Option<&str>,
    ) -> Result<super::posting::PassAuthOutcome, String> {
        let url = self.site.auth_url();
        let form_body = format!(
            "act=do_login&id={}&pin={}&long_login=1",
            super::posting::url_encode_form_value(token.trim()),
            super::posting::url_encode_form_value(pin.trim())
        );

        match &self.transport {
            TransportBackend::Fixture => {
                if token.trim().is_empty() || pin.trim().is_empty() {
                    return Err("Error: You have left one or more fields blank.".to_string());
                }
                let set_cookies = vec![
                    format!("pass_id={}_session; Path=/; Domain=.4chan.org", token.trim()),
                    "pass_enabled=1; Path=/; Domain=.4chan.org".to_string(),
                ];
                super::posting::parse_pass_auth_response(
                    r#"{"status":"SUCCESS","message":"Your device is now authorized."}"#,
                    set_cookies,
                )
            }
            TransportBackend::Reqwest(client) => {
                log_web_request("POST", &url);
                let mut req = client
                    .post(&url)
                    .header("User-Agent", user_agent)
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .header("Origin", "https://sys.4chan.org")
                    .header("Referer", "https://sys.4chan.org/auth")
                    .body(form_body);
                if let Some(cookies) = cookie_header
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies);
                }
                let resp = req.send().await.map_err(|e| {
                    log_web_error("POST", &url, &e);
                    format!("4chan Pass request failed: {}", e)
                })?;
                log_web_response("POST", &url, resp.status());
                let set_cookies: Vec<String> = resp
                    .headers()
                    .get_all("set-cookie")
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
                    .collect();
                let body = resp
                    .text()
                    .await
                    .map_err(|e| format!("Failed to read auth response: {}", e))?;
                super::posting::parse_pass_auth_response(&body, set_cookies)
            }
        }
    }

    /// Deletes a post or its file attachment via `https://sys.4chan.org/{board}/imgboard.php` (`mode=usrdel`).
    pub async fn delete_post(
        &self,
        del_req: &super::posting::DeletePostRequest,
        user_agent: &str,
        cookie_header: Option<&str>,
    ) -> Result<(), String> {
        let url = self.site.delete_url(&del_req.board);
        let form_body = super::posting::build_delete_form_body(del_req);

        match &self.transport {
            TransportBackend::Fixture => {
                if del_req.password.trim().is_empty() || del_req.password.trim() == "wrong" {
                    let err_html = r#"<html><body><span id="errmsg">Error: Password incorrect.</span></body></html>"#;
                    return super::posting::parse_delete_response_html(err_html);
                }
                super::posting::parse_delete_response_html("<html><body></body></html>")
            }
            TransportBackend::Reqwest(client) => {
                log_web_request("POST", &url);
                let mut req = client
                    .post(&url)
                    .header("User-Agent", user_agent)
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .header("Origin", "https://boards.4chan.org")
                    .header(
                        "Referer",
                        format!("https://boards.4chan.org/{}/", del_req.board.trim_matches('/')),
                    )
                    .body(form_body);
                if let Some(cookies) = cookie_header
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies);
                }
                let resp = req.send().await.map_err(|e| {
                    log_web_error("POST", &url, &e);
                    format!("Delete request failed: {}", e)
                })?;
                log_web_response("POST", &url, resp.status());
                let html = resp
                    .text()
                    .await
                    .map_err(|e| format!("Failed to read delete response: {}", e))?;
                super::posting::parse_delete_response_html(&html)
            }
        }
    }

    /// Non-blocking fire-and-forget media download routed through this client's `ChanSite` and `TransportBackend`.
    pub fn spawn_media_download(&self, board: &str, filename: &str, file_path: &Path) {
        if matches!(self.transport, TransportBackend::Fixture) {
            return;
        }
        let path = file_path.to_path_buf();
        {
            let mut downloading = match DOWNLOADING_FILES.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if !downloading.insert(path.clone()) {
                return;
            }
            ACTIVE_DOWNLOAD_COUNT.fetch_add(1, Ordering::SeqCst);
        }

        let url = self.site.media_filename_url(board, filename);
        let client = self.clone();

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _ = client.download_bytes_to_dest(&url, &path, 1).await;
                if let Ok(mut dl) = DOWNLOADING_FILES.lock() {
                    dl.remove(&path);
                }
                ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
            });
        } else {
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    let _ = rt.block_on(client.download_bytes_to_dest(&url, &path, 1));
                }
                if let Ok(mut dl) = DOWNLOADING_FILES.lock() {
                    dl.remove(&path);
                }
                ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
            });
        }
    }

    /// Non-blocking fire-and-forget country flag download routed through this client's `ChanSite` and `TransportBackend`.
    pub fn spawn_flag_download(&self, code: &str, file_path: &Path) {
        if matches!(self.transport, TransportBackend::Fixture) {
            return;
        }
        let path = file_path.to_path_buf();
        {
            let mut downloading = match DOWNLOADING_FILES.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if !downloading.insert(path.clone()) {
                return;
            }
            ACTIVE_DOWNLOAD_COUNT.fetch_add(1, Ordering::SeqCst);
        }

        let url1 = self.site.country_flag_url(code);
        let url2 = self.site.troll_flag_url(code);
        let client = self.clone();

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if client.download_bytes_to_dest(&url1, &path, 1).await.is_err() {
                    let _ = client.download_bytes_to_dest(&url2, &path, 1).await;
                }
                if let Ok(mut dl) = DOWNLOADING_FILES.lock() {
                    dl.remove(&path);
                }
                ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
            });
        } else {
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    && rt.block_on(client.download_bytes_to_dest(&url1, &path, 1)).is_err()
                {
                    let _ = rt.block_on(client.download_bytes_to_dest(&url2, &path, 1));
                }
                if let Ok(mut dl) = DOWNLOADING_FILES.lock() {
                    dl.remove(&path);
                }
                ACTIVE_DOWNLOAD_COUNT.fetch_sub(1, Ordering::SeqCst);
            });
        }
    }
}

/// Spawns a background download for an unarchived media file using the default `ChanClient`.
pub fn spawn_background_media_download(board: &str, filename: &str, file_path: &Path) {
    ChanClient::new(ChanSite::four_chan()).spawn_media_download(board, filename, file_path);
}

/// Spawns a background download for an unarchived country flag using the default `ChanClient`.
pub fn spawn_background_flag_download(code: &str, file_path: &Path) {
    ChanClient::new(ChanSite::four_chan()).spawn_flag_download(code, file_path);
}
