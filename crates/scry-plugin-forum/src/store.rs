//! Two-tier SQLite WAL persistence (`ForumStore` in `forum_store.sqlite`), backed by
//! [`scry_runtime::DocumentStore`].
//!
//! - `RollingCache` rows (`scry_listings` and `scry_documents WHERE archived = 0`) obey
//!   `RetentionPolicy`, age/size pruning, and `Clear Rolling Cache`.
//! - `ThreadArchive` rows (`scry_documents WHERE archived = 1`) are eviction-exempt and exposed in
//!   `ArchiveExplorer` (`scry://archive`) and `AgentBridge`.
//! - `PrivateTab`s MUST never read from or write to `forum_store.sqlite`.

use std::path::Path;

use scry_core::ArchiveSettings;
use scry_runtime::{DocumentStore, DocumentWrite};
use serde::{Deserialize, Serialize};

use crate::model::forum::{ForumListingPage, ForumSiteIndexPage, ForumThreadState};

#[derive(Debug, Clone, Default)]
pub struct ForumStoreStats {
    pub rolling_listings: u64,
    pub rolling_threads: u64,
    pub archived_threads: u64,
    pub db_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct ForumArchivedThreadSummary {
    pub site_id: String,
    pub thread_id: u64,
    pub subforum_id: u64,
    pub title: String,
    pub author: String,
    pub url: String,
    pub loaded_pages: u32,
    pub total_pages: u32,
    pub post_count: usize,
    pub archived_at_unix: u64,
}

#[derive(Debug, Clone)]
pub struct ForumSearchHit {
    pub site_id: String,
    pub thread_id: u64,
    pub title: String,
    pub author: String,
    pub url: String,
    pub snippet: String,
    pub archived: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ForumThreadExtraMeta {
    site_id: String,
    thread_id: u64,
    subforum_id: u64,
    loaded_pages: u32,
    total_pages: u32,
}

#[derive(Debug, Clone)]
pub struct ForumStore {
    docs: DocumentStore,
}

impl ForumStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            docs: DocumentStore::new(data_dir.join("forum_store.sqlite")),
        }
    }

    pub fn db_path(&self) -> &Path {
        self.docs.db_path()
    }

    fn thread_doc_key(site_id: &str, thread_id: u64) -> String {
        format!("{site_id}:{thread_id}")
    }

    pub fn save_site_index(
        &self,
        site_id: &str,
        page: &ForumSiteIndexPage,
        archive_settings: &ArchiveSettings,
    ) -> Result<(), String> {
        let json = serde_json::to_string(page).map_err(|e| format!("Serialize site index: {e}"))?;
        let key = format!("index:{site_id}");
        self.docs.save_listing(&key, &json, archive_settings)
    }

    pub fn load_site_index(&self, site_id: &str) -> Result<Option<ForumSiteIndexPage>, String> {
        let key = format!("index:{site_id}");
        match self.docs.load_listing(&key)? {
            Some((s, _)) => serde_json::from_str(&s)
                .map(Some)
                .map_err(|e| format!("Decode site index: {e}")),
            None => Ok(None),
        }
    }

    pub fn save_listing(
        &self,
        cache_key: &str,
        _site_id: &str,
        page: &ForumListingPage,
        archive_settings: &ArchiveSettings,
    ) -> Result<(), String> {
        let json = serde_json::to_string(page).map_err(|e| format!("Serialize listing: {e}"))?;
        self.docs.save_listing(cache_key, &json, archive_settings)
    }

    pub fn load_listing(&self, cache_key: &str) -> Result<Option<ForumListingPage>, String> {
        match self.docs.load_listing(cache_key)? {
            Some((s, _)) => serde_json::from_str(&s)
                .map(Some)
                .map_err(|e| format!("Decode listing: {e}")),
            None => Ok(None),
        }
    }

    pub fn save_thread(
        &self,
        state: &ForumThreadState,
        canonical_url: &str,
        explicit_archive: bool,
        archive_settings: &ArchiveSettings,
    ) -> Result<(), String> {
        let json = serde_json::to_string(state).map_err(|e| format!("Serialize thread: {e}"))?;
        let extra = serde_json::to_string(&ForumThreadExtraMeta {
            site_id: state.site_id.clone(),
            thread_id: state.thread_id,
            subforum_id: state.subforum_id.unwrap_or(0),
            loaded_pages: state.pages.len() as u32,
            total_pages: state.total_pages,
        })
        .unwrap_or_else(|_| "{}".to_string());
        let doc_key = Self::thread_doc_key(&state.site_id, state.thread_id);
        let searchable = state.searchable_text();
        let author = state.first_author();
        let _ = self.docs.save_document(
            DocumentWrite {
                doc_key: &doc_key,
                title: &state.title,
                author,
                url: canonical_url,
                item_count: state.post_count(),
                searchable_text: &searchable,
                payload_json: &json,
                extra_meta_json: &extra,
                explicit_archive,
            },
            archive_settings,
        )?;
        Ok(())
    }

    pub fn load_thread(
        &self,
        site_id: &str,
        thread_id: u64,
    ) -> Result<Option<(ForumThreadState, bool)>, String> {
        let doc_key = Self::thread_doc_key(site_id, thread_id);
        match self.docs.load_document(&doc_key)? {
            Some(rec) => {
                let state: ForumThreadState = serde_json::from_str(&rec.payload_json)
                    .map_err(|e| format!("Decode thread: {e}"))?;
                Ok(Some((state, rec.archived)))
            }
            None => Ok(None),
        }
    }

    pub fn is_thread_archived(&self, site_id: &str, thread_id: u64) -> Result<bool, String> {
        self.docs
            .is_document_archived(&Self::thread_doc_key(site_id, thread_id))
    }

    pub fn set_thread_archived(
        &self,
        site_id: &str,
        thread_id: u64,
        archived: bool,
    ) -> Result<bool, String> {
        self.docs
            .set_document_archived(&Self::thread_doc_key(site_id, thread_id), archived)
    }

    pub fn delete_archived_thread(&self, site_id: &str, thread_id: u64) -> Result<bool, String> {
        self.docs
            .delete_document(&Self::thread_doc_key(site_id, thread_id))
    }

    pub fn list_archived_threads(
        &self,
        limit: usize,
    ) -> Result<Vec<ForumArchivedThreadSummary>, String> {
        let rows = self.docs.list_archived_documents(limit)?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let meta: ForumThreadExtraMeta =
                    serde_json::from_str(&r.extra_meta_json).unwrap_or_default();
                ForumArchivedThreadSummary {
                    site_id: meta.site_id,
                    thread_id: meta.thread_id,
                    subforum_id: meta.subforum_id,
                    title: r.title,
                    author: r.author,
                    url: r.url,
                    loaded_pages: meta.loaded_pages.max(1),
                    total_pages: meta.total_pages.max(1),
                    post_count: r.item_count,
                    archived_at_unix: r.cached_at_unix.max(0) as u64,
                }
            })
            .collect())
    }

    pub fn search_threads(
        &self,
        query: &str,
        archived_only: bool,
        limit: usize,
    ) -> Result<Vec<ForumSearchHit>, String> {
        let hits = self.docs.search_documents(query, archived_only, limit)?;
        Ok(hits
            .into_iter()
            .map(|h| {
                let meta: ForumThreadExtraMeta =
                    serde_json::from_str(&h.extra_meta_json).unwrap_or_default();
                ForumSearchHit {
                    site_id: meta.site_id,
                    thread_id: meta.thread_id,
                    title: h.title,
                    author: h.author,
                    url: h.url,
                    snippet: h.snippet,
                    archived: h.archived,
                }
            })
            .collect())
    }

    pub fn clear_rolling_cache(&self) -> Result<u64, String> {
        self.docs.clear_rolling_cache().map(|n| n as u64)
    }

    pub fn stats(&self) -> ForumStoreStats {
        let s = self.docs.stats();
        ForumStoreStats {
            rolling_listings: s.rolling_listings as u64,
            rolling_threads: s.rolling_documents as u64,
            archived_threads: s.archived_documents as u64,
            db_bytes: s.db_bytes,
        }
    }
}

pub fn make_snippet(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}
