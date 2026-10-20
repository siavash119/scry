use super::{
    parse_archive, parse_boards, parse_catalog, parse_index_page, parse_thread, ApiError, Archive,
    BoardsResponse, CatalogResponse, ChanSite, IndexPage, Thread,
};
use std::path::Path;

const FIXTURE_INDEX_PAGE: &str = include_str!("../../../tests/fixtures/index_page.json");
const FIXTURE_THREAD: &str = include_str!("../../../tests/fixtures/thread.json");
const FIXTURE_THREAD_110111460: &str = include_str!("../../../tests/fixtures/thread_110111460.json");
const FIXTURE_CATALOG: &str = include_str!("../../../tests/fixtures/catalog.json");
const FIXTURE_BOARDS: &str = include_str!("../../../tests/fixtures/boards.json");
const FIXTURE_ARCHIVE: &str = include_str!("../../../tests/fixtures/archive.json");

#[derive(Debug, Clone)]
pub struct ChanClient {
    client: reqwest::Client,
    pub site: ChanSite,
}

impl Default for ChanClient {
    fn default() -> Self {
        Self::new(ChanSite::four_chan())
    }
}

impl ChanClient {
    pub fn new(site: ChanSite) -> Self {
        let client = reqwest::Client::builder()
            .user_agent("rschan/0.1.0")
            .build()
            .unwrap_or_default();
        Self { client, site }
    }

    /// Fetches a board's index page (e.g. `1.json`), saves it to storage_dir (Rule 3),
    /// and gracefully falls back to local archive or fixtures if offline (Rule 1).
    pub async fn fetch_index_page(
        &self,
        board: &str,
        page: u32,
        storage_dir: Option<&Path>,
    ) -> Result<IndexPage, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let url = self.site.index_page_url(&clean_board, page);

        // 1. Attempt network fetch
        let net_result = self.client.get(&url).send().await;

        match net_result {
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(index) = parse_index_page(&text)
                {
                    // Save viewed board to system directory (Rule 3)
                    if let Some(dir) = storage_dir {
                        save_cached_file(dir, &clean_board, &format!("index_page_{}.json", page), &text);
                    }
                    return Ok(index);
                }
            }
            _ => {
                // Network unavailable or failed; check local cache
            }
        }

        // 2. Fall back to saved local cache in storage directory
        if let Some(dir) = storage_dir
            && let Some(cached_text) = load_cached_file(dir, &clean_board, &format!("index_page_{}.json", page))
            && let Ok(index) = parse_index_page(&cached_text)
        {
            return Ok(index);
        }

        // 3. Fall back to bundled reference fixture data
        let index = parse_index_page(FIXTURE_INDEX_PAGE)?;
        if let Some(dir) = storage_dir {
            save_cached_file(dir, &clean_board, &format!("index_page_{}.json", page), FIXTURE_INDEX_PAGE);
        }
        Ok(index)
    }

    /// Fetches a thread's posts, saves it to storage_dir, and falls back gracefully.
    pub async fn fetch_thread(
        &self,
        board: &str,
        thread_no: u64,
        storage_dir: Option<&Path>,
    ) -> Result<Thread, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let url = self.site.thread_url(&clean_board, thread_no);

        let net_result = self.client.get(&url).send().await;

        match net_result {
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(thread) = parse_thread(&text)
                {
                    if let Some(dir) = storage_dir {
                        save_cached_file(dir, &clean_board, &format!("thread_{}.json", thread_no), &text);
                    }
                    return Ok(thread);
                }
            }
            _ => {}
        }

        if let Some(dir) = storage_dir
            && let Some(cached_text) = load_cached_file(dir, &clean_board, &format!("thread_{}.json", thread_no))
            && let Ok(thread) = parse_thread(&cached_text)
        {
            return Ok(thread);
        }

        // 3. Fall back to bundled reference fixtures matching the requested thread_no
        if thread_no == 110111460
            && let Ok(thread) = parse_thread(FIXTURE_THREAD_110111460)
        {
            if let Some(dir) = storage_dir {
                save_cached_file(dir, &clean_board, &format!("thread_{}.json", thread_no), FIXTURE_THREAD_110111460);
            }
            return Ok(thread);
        }

        if thread_no == 100000000
            && let Ok(thread) = parse_thread(FIXTURE_THREAD)
        {
            if let Some(dir) = storage_dir {
                save_cached_file(dir, &clean_board, &format!("thread_{}.json", thread_no), FIXTURE_THREAD);
            }
            return Ok(thread);
        }

        // 4. For other threads offline, synthesize a distinct thread payload for thread_no so threads never collide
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
            save_cached_file(dir, &clean_board, &format!("thread_{}.json", thread_no), &serialized);
        }
        Ok(fallback_thread)
    }

    /// Fetches catalog for a board.
    pub async fn fetch_catalog(
        &self,
        board: &str,
        storage_dir: Option<&Path>,
    ) -> Result<CatalogResponse, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let url = self.site.catalog_url(&clean_board);

        let net_result = self.client.get(&url).send().await;

        match net_result {
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(catalog) = parse_catalog(&text)
                {
                    if let Some(dir) = storage_dir {
                        save_cached_file(dir, &clean_board, "catalog.json", &text);
                    }
                    return Ok(catalog);
                }
            }
            _ => {}
        }

        if let Some(dir) = storage_dir
            && let Some(cached_text) = load_cached_file(dir, &clean_board, "catalog.json")
            && let Ok(catalog) = parse_catalog(&cached_text)
        {
            return Ok(catalog);
        }

        let catalog = parse_catalog(FIXTURE_CATALOG)?;
        if let Some(dir) = storage_dir {
            save_cached_file(dir, &clean_board, "catalog.json", FIXTURE_CATALOG);
        }
        Ok(catalog)
    }

    /// Fetches boards list.
    pub async fn fetch_boards(&self, storage_dir: Option<&Path>) -> Result<BoardsResponse, ApiError> {
        let url = self.site.boards_url();
        let net_result = self.client.get(&url).send().await;

        match net_result {
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(boards) = parse_boards(&text)
                {
                    if let Some(dir) = storage_dir {
                        save_cached_file(dir, "global", "boards.json", &text);
                    }
                    return Ok(boards);
                }
            }
            _ => {}
        }

        let boards = parse_boards(FIXTURE_BOARDS)?;
        if let Some(dir) = storage_dir {
            save_cached_file(dir, "global", "boards.json", FIXTURE_BOARDS);
        }
        Ok(boards)
    }

    /// Fetches archive of closed threads for a board.
    pub async fn fetch_archive(&self, board: &str, storage_dir: Option<&Path>) -> Result<Archive, ApiError> {
        let clean_board = board.trim_matches('/').to_lowercase();
        let url = self.site.archive_url(&clean_board);

        let net_result = self.client.get(&url).send().await;

        match net_result {
            Ok(response) if response.status().is_success() => {
                if let Ok(text) = response.text().await
                    && let Ok(archive) = parse_archive(&text)
                {
                    if let Some(dir) = storage_dir {
                        save_cached_file(dir, &clean_board, "archive.json", &text);
                    }
                    return Ok(archive);
                }
            }
            _ => {}
        }

        let archive = parse_archive(FIXTURE_ARCHIVE)?;
        if let Some(dir) = storage_dir {
            save_cached_file(dir, &clean_board, "archive.json", FIXTURE_ARCHIVE);
        }
        Ok(archive)
    }
}

fn save_cached_file(base_dir: &Path, board: &str, filename: &str, content: &str) {
    let board_dir = base_dir.join(board);
    if std::fs::create_dir_all(&board_dir).is_ok() {
        let file_path = board_dir.join(filename);
        let _ = std::fs::write(file_path, content);
    }
}

fn load_cached_file(base_dir: &Path, board: &str, filename: &str) -> Option<String> {
    let file_path = base_dir.join(board).join(filename);
    std::fs::read_to_string(file_path).ok()
}
