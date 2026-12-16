//! Shared headless `AgentBridge` DTOs and formatting helpers across `scry` plugins.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Shared UI copy constants for `scry://archive` (`ArchiveExplorer`) across `scry-iced` and `scry-egui`.
pub const ARCHIVE_EXPLORER_SEARCH_BODIES_LABEL: &str = "Search Bodies";
pub const ARCHIVE_EXPLORER_EXPORT_MD_LABEL: &str = "Export MD";
pub const ARCHIVE_EXPLORER_EXPORT_JSON_LABEL: &str = "Export JSON";
pub const ARCHIVE_EXPLORER_EMPTY_FILTERED: &str = "No archived entries match the current filters.";
pub const ARCHIVE_EXPLORER_EMPTY_ALL: &str =
    "No archived entries yet. Archive a thread or document to browse it here offline.";
pub const ARCHIVE_EXPLORER_EMPTY_BODY_SEARCH: &str =
    "No archived post or article bodies match the current query.";

/// Normalized media attachment descriptor returned by `AgentBridge` (never inline base64).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMediaItem {
    pub url: String,
    pub filename: String,
    /// One of `"image"`, `"gif"`, `"video"`, or `"other"`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<PathBuf>,
}

/// Normalized post / comment / note entry returned by `AgentBridge::fetch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPost {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reply_to_ids: Vec<String>,
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_html: Option<String>,
    pub timestamp_unix: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<AgentMediaItem>,
    #[serde(default)]
    pub is_op: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<i64>,
}

/// Normalized document returned by `scry fetch <url> --json` / MCP `scry_read`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDocument {
    pub plugin_id: String,
    /// E.g. `"thread"`, `"board"`, `"catalog"`, `"timeline"`, `"listing"`, `"note"`.
    pub route_kind: String,
    pub url: String,
    pub title: String,
    pub total_items: usize,
    pub offset: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    pub items: Vec<AgentPost>,
    #[serde(default)]
    pub is_archived: bool,
    #[serde(default)]
    pub is_full_media_archived: bool,
}

/// Export file format for archived threads and documents (`scry://archive` and `scry export`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveExportFormat {
    Markdown,
    Json,
}

impl ArchiveExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Json => "json",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown",
            Self::Json => "JSON",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "md" | "markdown" => Some(Self::Markdown),
            "json" => Some(Self::Json),
            _ => None,
        }
    }
}

/// Formats an [`AgentDocument`] into portable Markdown or pretty-printed JSON.
pub fn format_agent_document_export(
    doc: &AgentDocument,
    format: ArchiveExportFormat,
) -> Result<String, String> {
    match format {
        ArchiveExportFormat::Json => serde_json::to_string_pretty(doc)
            .map_err(|e| format!("Failed to serialize export JSON: {e}")),
        ArchiveExportFormat::Markdown => {
            use std::fmt::Write as _;

            let mut out = String::new();
            let title = if doc.title.trim().is_empty() {
                doc.url.as_str()
            } else {
                doc.title.trim()
            };
            let _ = writeln!(out, "# {title}\n");
            let _ = writeln!(out, "- **Source:** {}", doc.route_kind);
            let _ = writeln!(out, "- **URL:** {}", doc.url);
            let _ = writeln!(out, "- **Plugin:** {}", doc.plugin_id);
            let _ = writeln!(out, "- **Items:** {}", doc.items.len());
            for item in &doc.items {
                let author = if item.author.trim().is_empty() {
                    "Anonymous"
                } else {
                    item.author.trim()
                };
                let _ = writeln!(out, "\n## {author} (#{})", item.id);
                if item.timestamp_unix > 0
                    && let Some(dt) = chrono::DateTime::from_timestamp(item.timestamp_unix, 0)
                {
                    let _ = writeln!(out, "*{}*", dt.format("%Y-%m-%d %H:%M:%S UTC"));
                }
                if let Some(ref subject) = item.subject
                    && !subject.trim().is_empty()
                {
                    let _ = writeln!(out, "\n**Subject:** {}", subject.trim());
                }
                if !item.text.trim().is_empty() {
                    let _ = writeln!(out, "\n{}", item.text.trim_end());
                }
                if !item.media.is_empty() {
                    let _ = writeln!(out, "\n### Media");
                    for m in &item.media {
                        let label = if m.filename.trim().is_empty() {
                            m.url.as_str()
                        } else {
                            m.filename.trim()
                        };
                        if let Some(ref local) = m.local_path {
                            let _ = writeln!(
                                out,
                                "- [{}] [{}]({}) (local: `{}`)",
                                m.kind,
                                label,
                                m.url,
                                local.display()
                            );
                        } else {
                            let _ = writeln!(out, "- [{}] [{}]({})", m.kind, label, m.url);
                        }
                    }
                }
            }
            Ok(out)
        }
    }
}

/// Filtering and pagination options for `scry fetch` / MCP `scry_read`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentFetchOptions {
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub post_ids: Vec<String>,
    #[serde(default)]
    pub media_only: bool,
    #[serde(default)]
    pub include_raw_html: bool,
}

impl AgentFetchOptions {
    /// Applies `post_ids`, `media_only`, `include_raw_html`, `offset`, and `limit` consistently
    /// across all plugins, returning `(total_matching, sliced_items)`.
    pub fn apply_to_posts(&self, mut posts: Vec<AgentPost>) -> (usize, Vec<AgentPost>) {
        if !self.post_ids.is_empty() {
            posts.retain(|p| self.post_ids.iter().any(|wanted| wanted == &p.id));
        }
        if self.media_only {
            posts.retain(|p| !p.media.is_empty());
        }
        if !self.include_raw_html {
            for post in &mut posts {
                post.raw_html = None;
            }
        }
        let total = posts.len();
        let sliced: Vec<AgentPost> = if let Some(limit) = self.limit {
            posts.into_iter().skip(self.offset).take(limit).collect()
        } else {
            posts.into_iter().skip(self.offset).collect()
        };
        (total, sliced)
    }
}

/// Search scope for `scry search` / MCP `scry_search`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentSearchScope {
    #[default]
    Archive,
    Live,
    All,
}

impl AgentSearchScope {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "archive" | "local" => Some(Self::Archive),
            "live" | "remote" => Some(Self::Live),
            "all" | "both" => Some(Self::All),
            _ => None,
        }
    }

    pub fn includes_archive(self) -> bool {
        matches!(self, Self::Archive | Self::All)
    }

    pub fn includes_live(self) -> bool {
        matches!(self, Self::Live | Self::All)
    }

    /// Canonical default search scope: `Live` when a remote target (board/subreddit/handle) or
    /// live-searchable plugin (`x`/`reddit`) is specified, else `Archive` (zero surprise network calls).
    pub fn default_for(plugin: Option<&str>, target: Option<&str>) -> Self {
        if target.is_some() || matches!(plugin, Some("x" | "reddit")) {
            Self::Live
        } else {
            Self::Archive
        }
    }
}

/// Runs an async future synchronously from a headless `AgentBridge` plugin hook without panicking,
/// safely handling both existing Tokio worker contexts and plain synchronous threads.
pub fn run_agent_async_blocking<F, T>(fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("Failed to initialize async runtime: {e}"))?;
            Ok(rt.block_on(fut))
        })
        .join()
        .map_err(|_| "Background agent runtime thread panicked".to_string())?
    } else {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to initialize async runtime: {e}"))?;
        Ok(rt.block_on(fut))
    }
}

/// Collapses whitespace and truncates `text` to at most `max_chars` Unicode scalar values.
pub fn truncate_agent_snippet(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (idx, ch) in collapsed.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// Options for `scry search` / MCP `scry_search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSearchOptions {
    pub query: String,
    pub scope: AgentSearchScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// Optional plugin-specific remote target (board code, subreddit name, X handle, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default = "default_search_limit")]
    pub limit: usize,
}

pub fn default_search_limit() -> usize {
    25
}

/// Normalized search hit returned across local archives and live remote endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSearchHit {
    pub plugin_id: String,
    /// `"archive"` or `"live"`.
    pub source: String,
    pub url: String,
    pub title: String,
    pub snippet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default)]
    pub timestamp_unix: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies_count: Option<u64>,
    #[serde(default)]
    pub is_archived: bool,
    #[serde(default)]
    pub is_full_media_archived: bool,
}

/// Normalized archived thread / local document entry reused by both `AgentBridge` and
/// Milestone 2's unified `scry://archive` Explorer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentArchiveEntry {
    pub plugin_id: String,
    pub site: String,
    /// Board code, subreddit, X handle, or note namespace.
    pub container: String,
    pub thread_id: String,
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default)]
    pub timestamp_unix: i64,
    #[serde(default)]
    pub replies_count: u64,
    #[serde(default)]
    pub is_full_media_archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_path: Option<PathBuf>,
    /// Local OP/header thumbnail path on disk when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_path: Option<PathBuf>,
}

/// Sort order for `scry archive list` / MCP `scry_archive_list` / `scry://archive`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveSortOrder {
    #[default]
    Newest,
    Oldest,
    MostReplies,
    TitleAsc,
}

impl ArchiveSortOrder {
    /// All sort orders in display order for individual sort controls.
    pub const ALL: [Self; 4] = [
        Self::Newest,
        Self::Oldest,
        Self::MostReplies,
        Self::TitleAsc,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Newest => "Newest",
            Self::Oldest => "Oldest",
            Self::MostReplies => "Most Replies",
            Self::TitleAsc => "Title A–Z",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Newest => Self::Oldest,
            Self::Oldest => Self::MostReplies,
            Self::MostReplies => Self::TitleAsc,
            Self::TitleAsc => Self::Newest,
        }
    }

    pub fn from_str_lossy(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "newest" | "desc" | "time_desc" => Some(Self::Newest),
            "oldest" | "asc" | "time_asc" => Some(Self::Oldest),
            "most_replies" | "replies" | "replies_desc" => Some(Self::MostReplies),
            "title_asc" | "title" | "alpha" => Some(Self::TitleAsc),
            _ => None,
        }
    }
}

/// Narrow read-only scan options passed across the [`crate::PluginAgentOps`] seam.
///
/// Global `sort`, `offset`, `limit` slicing, and cross-plugin `site`/`container` filtering
/// are owned centrally by `agent_queries.rs` so plugin adapters cannot introduce double-offset
/// or ignored-sort regressions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginArchiveScanOptions {
    pub query: Option<String>,
    pub full_media_only: bool,
    pub site_hint: Option<String>,
    pub container_hint: Option<String>,
    pub max_rows: usize,
}

impl Default for PluginArchiveScanOptions {
    fn default() -> Self {
        Self {
            query: None,
            full_media_only: false,
            site_hint: None,
            container_hint: None,
            max_rows: default_archive_limit(),
        }
    }
}

/// Query options for `scry archive list` / MCP `scry_archive_list` / `scry://archive`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentArchiveListOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default)]
    pub full_media_only: bool,
    #[serde(default)]
    pub sort: ArchiveSortOrder,
    #[serde(default = "default_archive_limit")]
    pub limit: usize,
    #[serde(default)]
    pub offset: usize,
}

pub fn default_archive_limit() -> usize {
    50
}

impl Default for AgentArchiveListOptions {
    fn default() -> Self {
        Self {
            plugin: None,
            site: None,
            container: None,
            query: None,
            full_media_only: false,
            sort: ArchiveSortOrder::Newest,
            limit: default_archive_limit(),
            offset: 0,
        }
    }
}

/// Result of saving an individual media file via `scry save-media` / MCP `scry_save_media`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSaveMediaResult {
    pub plugin_id: String,
    pub source_url: String,
    pub saved_path: PathBuf,
    pub bytes: usize,
    pub sha256: String,
}

/// Non-private live GUI tab snapshot returned over local Unix IPC.
///
/// `PrivateTab`s and `PrivateWindow`s are strictly excluded and never represented here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTabInfo {
    pub window_id: u64,
    pub tab_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tab_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    pub url: String,
    pub title: String,
    pub is_active: bool,
    pub is_container: bool,
}

/// Result of querying open non-private GUI tabs via `scry tabs` / MCP `scry_tabs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentIpcTabsResponse {
    pub gui_running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolkit: Option<String>,
    #[serde(default)]
    pub tabs: Vec<AgentTabInfo>,
}

/// Result of opening URLs in a live GUI instance via `scry open` / MCP `scry_open`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentIpcOpenResponse {
    pub gui_running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolkit: Option<String>,
    #[serde(default)]
    pub opened_urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

