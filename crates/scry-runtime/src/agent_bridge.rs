//! Headless **AgentBridge** domain types, CLI runners, and built-in stdio MCP server (`scry mcp`).
//!
//! All operations execute against registered [`crate::PluginCore`] instances, `CookieStore`,
//! `EndpointRateLimiter`, local `ThreadArchive` / `RollingCache`, `SavedMedia`, and the
//! privacy-isolated local Unix IPC socket — with zero GUI dependencies.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ipc::{send_ipc_rpc_discover, send_ipc_rpc_on_socket};
use crate::profile::ShellProfile;
use crate::router::RuntimeRouter;
use scry_core::ShellSettings;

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

fn default_search_limit() -> usize {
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

fn default_archive_limit() -> usize {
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

/// Request/response RPC messages sent over `scry`'s local `0600` Unix domain socket.
///
/// Uses an explicit `"rpc"` tag so it is strictly disjoint from legacy [`scry_core::ExternalOpenRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "rpc", rename_all = "snake_case")]
pub enum IpcRpcRequest {
    ListTabs,
    GetActiveTab,
    OpenUrls {
        urls: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        container_title: Option<String>,
        #[serde(default)]
        background: bool,
    },
}

/// Reply sent back over the open Unix domain socket for an [`IpcRpcRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcRpcResponse {
    Tabs {
        tabs: Vec<AgentTabInfo>,
    },
    ActiveTab {
        tab: Option<AgentTabInfo>,
    },
    Opened {
        urls: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        container_title: Option<String>,
    },
    Error {
        message: String,
    },
}

/// Queries live GUI tabs over the local Unix socket without ever spawning a GUI window.
pub fn query_live_gui_tabs(
    profile: &ShellProfile,
    active_only: bool,
    explicit_socket: Option<&Path>,
) -> AgentIpcTabsResponse {
    let req = if active_only {
        IpcRpcRequest::GetActiveTab
    } else {
        IpcRpcRequest::ListTabs
    };
    let reply = if let Some(sock) = explicit_socket {
        send_ipc_rpc_on_socket(sock, &req).map(|r| (profile.toolkit_id.clone(), r))
    } else {
        send_ipc_rpc_discover(profile, &req)
    };
    match reply {
        Some((toolkit, IpcRpcResponse::Tabs { tabs })) => AgentIpcTabsResponse {
            gui_running: true,
            toolkit: Some(toolkit),
            tabs,
        },
        Some((toolkit, IpcRpcResponse::ActiveTab { tab })) => AgentIpcTabsResponse {
            gui_running: true,
            toolkit: Some(toolkit),
            tabs: tab.into_iter().collect(),
        },
        Some((toolkit, _)) => AgentIpcTabsResponse {
            gui_running: true,
            toolkit: Some(toolkit),
            tabs: Vec::new(),
        },
        None => AgentIpcTabsResponse {
            gui_running: false,
            toolkit: None,
            tabs: Vec::new(),
        },
    }
}

/// Opens `urls` (optionally grouped in a named `Container` tab) in a live GUI instance over IPC.
pub fn open_urls_in_live_gui(
    profile: &ShellProfile,
    urls: Vec<String>,
    container_title: Option<String>,
    background: bool,
    explicit_socket: Option<&Path>,
) -> AgentIpcOpenResponse {
    let req = IpcRpcRequest::OpenUrls {
        urls: urls.clone(),
        container_title: container_title.clone(),
        background,
    };
    let reply = if let Some(sock) = explicit_socket {
        send_ipc_rpc_on_socket(sock, &req).map(|r| (profile.toolkit_id.clone(), r))
    } else {
        send_ipc_rpc_discover(profile, &req)
    };
    match reply {
        Some((
            toolkit,
            IpcRpcResponse::Opened {
                urls: opened_urls,
                container_title,
            },
        )) => AgentIpcOpenResponse {
            gui_running: true,
            toolkit: Some(toolkit),
            opened_urls,
            container_title,
            error: None,
        },
        Some((toolkit, IpcRpcResponse::Error { message })) => AgentIpcOpenResponse {
            gui_running: true,
            toolkit: Some(toolkit),
            opened_urls: Vec::new(),
            container_title,
            error: Some(message),
        },
        Some((toolkit, _)) => AgentIpcOpenResponse {
            gui_running: true,
            toolkit: Some(toolkit),
            opened_urls: Vec::new(),
            container_title,
            error: Some("Unexpected IPC response from running GUI".to_string()),
        },
        None => AgentIpcOpenResponse {
            gui_running: false,
            toolkit: None,
            opened_urls: Vec::new(),
            container_title,
            error: None,
        },
    }
}

/// Dispatches top-level `AgentBridge` CLI subcommands (`fetch`, `search`, `archive`,
/// `export`, `save-media`, `tabs`, `open`, `mcp`).
pub fn execute_agent_cli_subcommand(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    match subcommand {
        "fetch" => run_cli_fetch(router, profile, shell_settings, args),
        "search" => run_cli_search(router, profile, shell_settings, args),
        "archive" => run_cli_archive(router, profile, shell_settings, args),
        "export" => run_cli_export(router, profile, shell_settings, args),
        "save-media" => run_cli_save_media(router, profile, shell_settings, args),
        "tabs" => run_cli_tabs(profile, args),
        "open" => run_cli_open(profile, args),
        "mcp" => {
            let stdin = std::io::stdin();
            let stdout = std::io::stdout();
            let mut reader = stdin.lock();
            let mut writer = stdout.lock();
            run_mcp_stdio_server(router, profile, shell_settings, &mut reader, &mut writer)
                .map_err(|e| {
                    eprintln!("MCP server error: {e}");
                    1
                })
        }
        _ => Err(2),
    }
}

fn print_json_or_pretty<T: Serialize>(value: &T, pretty: bool) -> Result<(), i32> {
    let serialized = if pretty {
        serde_json::to_string_pretty(value)
    } else {
        serde_json::to_string(value)
    };
    match serialized {
        Ok(text) => {
            println!("{text}");
            Ok(())
        }
        Err(e) => {
            eprintln!("Failed to serialize JSON output: {e}");
            Err(1)
        }
    }
}

fn run_cli_fetch(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    args: &[String],
) -> Result<(), i32> {
    if args.is_empty() || args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
        println!(
            "Usage: {} fetch <URL> [--json] [--limit N] [--offset N] [--posts id1,id2] [--media-only] [--include-raw-html]",
            profile.app_id
        );
        return Ok(());
    }
    let mut url: Option<String> = None;
    let mut opts = AgentFetchOptions::default();
    let mut json_mode = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--json" {
            json_mode = true;
            i += 1;
        } else if a == "--media-only" {
            opts.media_only = true;
            i += 1;
        } else if a == "--include-raw-html" {
            opts.include_raw_html = true;
            i += 1;
        } else if a == "--limit" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --limit");
                return Err(2);
            };
            opts.limit = v.parse::<usize>().ok();
            i += 2;
        } else if let Some(v) = a.strip_prefix("--limit=") {
            opts.limit = v.parse::<usize>().ok();
            i += 1;
        } else if a == "--offset" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --offset");
                return Err(2);
            };
            opts.offset = v.parse::<usize>().unwrap_or(0);
            i += 2;
        } else if let Some(v) = a.strip_prefix("--offset=") {
            opts.offset = v.parse::<usize>().unwrap_or(0);
            i += 1;
        } else if a == "--posts" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --posts");
                return Err(2);
            };
            opts.post_ids.extend(
                v.split(',')
                    .map(|s| s.trim().trim_start_matches('#').to_string())
                    .filter(|s| !s.is_empty()),
            );
            i += 2;
        } else if let Some(v) = a.strip_prefix("--posts=") {
            opts.post_ids.extend(
                v.split(',')
                    .map(|s| s.trim().trim_start_matches('#').to_string())
                    .filter(|s| !s.is_empty()),
            );
            i += 1;
        } else if !a.starts_with('-') && url.is_none() {
            url = Some(a.to_string());
            i += 1;
        } else {
            i += 1;
        }
    }

    let Some(target_url) = url else {
        eprintln!("Missing <URL> argument for 'fetch'");
        return Err(2);
    };

    let doc = router
        .agent_fetch(profile, shell_settings, &target_url, &opts)
        .map_err(|e| {
            eprintln!("{e}");
            1
        })?;

    if json_mode {
        print_json_or_pretty(&doc, true)
    } else {
        println!(
            "[{}] {} ({} — {} of {} items)",
            doc.plugin_id,
            doc.title,
            doc.url,
            doc.items.len(),
            doc.total_items
        );
        for item in &doc.items {
            println!("--- #{} by {} ---", item.id, item.author);
            if let Some(ref sub) = item.subject
                && !sub.is_empty()
            {
                println!("Subject: {sub}");
            }
            if !item.text.is_empty() {
                println!("{}", item.text);
            }
            for m in &item.media {
                println!("  [{}] {} ({})", m.kind, m.filename, m.url);
            }
        }
        Ok(())
    }
}

fn run_cli_export(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    args: &[String],
) -> Result<(), i32> {
    if args.is_empty() || args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
        println!(
            "Usage: {} export <URL> [--format markdown|json] [--output <PATH>]",
            profile.app_id
        );
        return Ok(());
    }

    let mut url: Option<String> = None;
    let mut format = ArchiveExportFormat::Markdown;
    let mut output: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if matches!(a, "--format" | "-f") {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for {a}");
                return Err(2);
            };
            let Some(parsed) = ArchiveExportFormat::parse(v) else {
                eprintln!("Invalid --format '{v}'. Expected markdown or json.");
                return Err(2);
            };
            format = parsed;
            i += 2;
        } else if let Some(v) = a.strip_prefix("--format=") {
            let Some(parsed) = ArchiveExportFormat::parse(v) else {
                eprintln!("Invalid --format='{v}'. Expected markdown or json.");
                return Err(2);
            };
            format = parsed;
            i += 1;
        } else if matches!(a, "--output" | "-o") {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for {a}");
                return Err(2);
            };
            output = Some(PathBuf::from(v));
            i += 2;
        } else if let Some(v) = a.strip_prefix("--output=") {
            output = Some(PathBuf::from(v));
            i += 1;
        } else if !a.starts_with('-') && url.is_none() {
            url = Some(a.to_string());
            i += 1;
        } else {
            i += 1;
        }
    }

    let Some(target_url) = url else {
        eprintln!("Missing <URL> argument for 'export'");
        return Err(2);
    };

    let doc = router
        .agent_fetch(
            profile,
            shell_settings,
            &target_url,
            &AgentFetchOptions::default(),
        )
        .map_err(|e| {
            eprintln!("{e}");
            1
        })?;

    let formatted = format_agent_document_export(&doc, format).map_err(|e| {
        eprintln!("{e}");
        1
    })?;

    if let Some(out_path) = output {
        crate::verified_io::write_atomic_0600(&out_path, formatted.as_bytes()).map_err(|e| {
            eprintln!("Failed to write export file '{}': {e}", out_path.display());
            1
        })?;
    } else if formatted.ends_with('\n') {
        print!("{formatted}");
    } else {
        println!("{formatted}");
    }
    Ok(())
}

fn run_cli_search(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    args: &[String],
) -> Result<(), i32> {
    if args.is_empty() || args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
        println!(
            "Usage: {} search <QUERY> [--scope archive|live|all] [--plugin chan|x|reddit|notes] [--board B | --subreddit S | --target T] [--limit N] [--json]",
            profile.app_id
        );
        return Ok(());
    }

    let mut query_parts: Vec<String> = Vec::new();
    let mut explicit_scope: Option<AgentSearchScope> = None;
    let mut plugin: Option<String> = None;
    let mut target: Option<String> = None;
    let mut limit: usize = default_search_limit();
    let mut json_mode = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--json" {
            json_mode = true;
            i += 1;
        } else if a == "--scope" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --scope");
                return Err(2);
            };
            explicit_scope = AgentSearchScope::parse(v);
            if explicit_scope.is_none() {
                eprintln!("Invalid --scope '{v}'. Expected archive, live, or all.");
                return Err(2);
            }
            i += 2;
        } else if let Some(v) = a.strip_prefix("--scope=") {
            explicit_scope = AgentSearchScope::parse(v);
            if explicit_scope.is_none() {
                eprintln!("Invalid --scope='{v}'. Expected archive, live, or all.");
                return Err(2);
            }
            i += 1;
        } else if a == "--plugin" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --plugin");
                return Err(2);
            };
            plugin = Some(v.trim().to_ascii_lowercase());
            i += 2;
        } else if let Some(v) = a.strip_prefix("--plugin=") {
            plugin = Some(v.trim().to_ascii_lowercase());
            i += 1;
        } else if a == "--board" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --board");
                return Err(2);
            };
            plugin.get_or_insert_with(|| "chan".to_string());
            target = Some(v.trim().trim_matches('/').to_string());
            i += 2;
        } else if let Some(v) = a.strip_prefix("--board=") {
            plugin.get_or_insert_with(|| "chan".to_string());
            target = Some(v.trim().trim_matches('/').to_string());
            i += 1;
        } else if a == "--subreddit" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --subreddit");
                return Err(2);
            };
            plugin.get_or_insert_with(|| "reddit".to_string());
            target = Some(v.trim().trim_start_matches("r/").trim_matches('/').to_string());
            i += 2;
        } else if let Some(v) = a.strip_prefix("--subreddit=") {
            plugin.get_or_insert_with(|| "reddit".to_string());
            target = Some(v.trim().trim_start_matches("r/").trim_matches('/').to_string());
            i += 1;
        } else if a == "--target" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --target");
                return Err(2);
            };
            target = Some(v.trim().to_string());
            i += 2;
        } else if let Some(v) = a.strip_prefix("--target=") {
            target = Some(v.trim().to_string());
            i += 1;
        } else if a == "--limit" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --limit");
                return Err(2);
            };
            limit = v.parse::<usize>().unwrap_or(limit).clamp(1, 500);
            i += 2;
        } else if let Some(v) = a.strip_prefix("--limit=") {
            limit = v.parse::<usize>().unwrap_or(limit).clamp(1, 500);
            i += 1;
        } else if !a.starts_with('-') {
            query_parts.push(a.to_string());
            i += 1;
        } else {
            i += 1;
        }
    }

    let query = query_parts.join(" ").trim().to_string();
    if query.is_empty() {
        eprintln!("Missing <QUERY> for 'search'");
        return Err(2);
    }

    let scope = explicit_scope
        .unwrap_or_else(|| AgentSearchScope::default_for(plugin.as_deref(), target.as_deref()));

    let opts = AgentSearchOptions {
        query,
        scope,
        plugin,
        target,
        limit,
    };

    let hits = router
        .agent_search(profile, shell_settings, &opts)
        .map_err(|e| {
        eprintln!("{e}");
        1
    })?;

    if json_mode {
        print_json_or_pretty(&hits, true)
    } else {
        for hit in &hits {
            println!(
                "[{}|{}] {} — {}",
                hit.plugin_id, hit.source, hit.title, hit.url
            );
            if !hit.snippet.is_empty() {
                println!("  {}", hit.snippet);
            }
        }
        Ok(())
    }
}

fn run_cli_archive(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    args: &[String],
) -> Result<(), i32> {
    if args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
        println!(
            "Usage: {} archive [list|add] [--plugin P] [--query Q] [--full-media-only] [--limit N] [--offset N] [--json]",
            profile.app_id
        );
        return Ok(());
    }

    let first = args.first().map(String::as_str).unwrap_or("list");
    if matches!(first, "add" | "full-media" | "download") {
        let rest = args.get(1..).unwrap_or(&[]);
        let json_mode = rest.iter().any(|a| a == "--json");
        let Some(target_url) = rest.iter().find(|a| !a.starts_with('-')) else {
            eprintln!("Missing <URL> for 'archive {first}'");
            return Err(2);
        };
        let entry = router
            .agent_archive_thread(profile, shell_settings, target_url)
            .map_err(|e| {
                eprintln!("{e}");
                1
            })?;
        return if json_mode {
            print_json_or_pretty(&entry, true)
        } else {
            println!("Archived [{}] {} — {}", entry.plugin_id, entry.title, entry.url);
            Ok(())
        };
    }

    let list_args = if first == "list" {
        args.get(1..).unwrap_or(&[])
    } else {
        args
    };

    let mut opts = AgentArchiveListOptions::default();
    let mut json_mode = false;
    let mut i = 0;
    while i < list_args.len() {
        let a = list_args[i].as_str();
        if a == "--json" {
            json_mode = true;
            i += 1;
        } else if a == "--full-media-only" {
            opts.full_media_only = true;
            i += 1;
        } else if a == "--plugin" {
            let Some(v) = list_args.get(i + 1) else {
                eprintln!("Missing value for --plugin");
                return Err(2);
            };
            opts.plugin = Some(v.trim().to_ascii_lowercase());
            i += 2;
        } else if let Some(v) = a.strip_prefix("--plugin=") {
            opts.plugin = Some(v.trim().to_ascii_lowercase());
            i += 1;
        } else if a == "--query" || a == "-q" {
            let Some(v) = list_args.get(i + 1) else {
                eprintln!("Missing value for --query");
                return Err(2);
            };
            opts.query = Some(v.clone());
            i += 2;
        } else if let Some(v) = a.strip_prefix("--query=") {
            opts.query = Some(v.to_string());
            i += 1;
        } else if a == "--limit" {
            let Some(v) = list_args.get(i + 1) else {
                eprintln!("Missing value for --limit");
                return Err(2);
            };
            opts.limit = v.parse::<usize>().unwrap_or(opts.limit).clamp(1, 500);
            i += 2;
        } else if let Some(v) = a.strip_prefix("--limit=") {
            opts.limit = v.parse::<usize>().unwrap_or(opts.limit).clamp(1, 500);
            i += 1;
        } else if a == "--offset" {
            let Some(v) = list_args.get(i + 1) else {
                eprintln!("Missing value for --offset");
                return Err(2);
            };
            opts.offset = v.parse::<usize>().unwrap_or(0);
            i += 2;
        } else if let Some(v) = a.strip_prefix("--offset=") {
            opts.offset = v.parse::<usize>().unwrap_or(0);
            i += 1;
        } else {
            i += 1;
        }
    }

    let entries = router
        .agent_list_archives(profile, shell_settings, &opts)
        .map_err(|e| {
        eprintln!("{e}");
        1
    })?;

    if json_mode {
        print_json_or_pretty(&entries, true)
    } else {
        for e in &entries {
            let badge = if e.is_full_media_archived {
                " [full]"
            } else {
                ""
            };
            println!(
                "[{}|{}]{} {} — {}",
                e.plugin_id, e.container, badge, e.title, e.url
            );
        }
        Ok(())
    }
}

fn run_cli_save_media(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    args: &[String],
) -> Result<(), i32> {
    if args.is_empty() || args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
        println!(
            "Usage: {} save-media <URL> [--post ID] [--index N] [--output PATH] [--json]",
            profile.app_id
        );
        return Ok(());
    }

    let mut url: Option<String> = None;
    let mut post_id: Option<String> = None;
    let mut attachment_idx: usize = 0;
    let mut output: Option<PathBuf> = None;
    let mut json_mode = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--json" {
            json_mode = true;
            i += 1;
        } else if a == "--post" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --post");
                return Err(2);
            };
            post_id = Some(v.trim().trim_start_matches('#').to_string());
            i += 2;
        } else if let Some(v) = a.strip_prefix("--post=") {
            post_id = Some(v.trim().trim_start_matches('#').to_string());
            i += 1;
        } else if a == "--index" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --index");
                return Err(2);
            };
            attachment_idx = v.parse::<usize>().unwrap_or(0);
            i += 2;
        } else if let Some(v) = a.strip_prefix("--index=") {
            attachment_idx = v.parse::<usize>().unwrap_or(0);
            i += 1;
        } else if a == "--output" || a == "-o" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --output");
                return Err(2);
            };
            output = Some(PathBuf::from(v));
            i += 2;
        } else if let Some(v) = a.strip_prefix("--output=") {
            output = Some(PathBuf::from(v));
            i += 1;
        } else if !a.starts_with('-') && url.is_none() {
            url = Some(a.to_string());
            i += 1;
        } else {
            i += 1;
        }
    }

    let Some(target_url) = url else {
        eprintln!("Missing <URL> for 'save-media'");
        return Err(2);
    };

    let result = router
        .agent_save_media(
            profile,
            shell_settings,
            &target_url,
            post_id.as_deref(),
            attachment_idx,
            output.as_deref(),
        )
        .map_err(|e| {
            eprintln!("{e}");
            1
        })?;

    if json_mode {
        print_json_or_pretty(&result, true)
    } else {
        println!(
            "Saved {} ({} bytes, sha256={})",
            result.saved_path.display(),
            result.bytes,
            result.sha256
        );
        Ok(())
    }
}

fn run_cli_tabs(profile: &ShellProfile, args: &[String]) -> Result<(), i32> {
    if args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
        println!("Usage: {} tabs [--active] [--json]", profile.app_id);
        return Ok(());
    }
    let active_only = args.iter().any(|a| a == "--active");
    let json_mode = args.iter().any(|a| a == "--json");
    let res = query_live_gui_tabs(profile, active_only, None);
    if json_mode {
        print_json_or_pretty(&res, true)
    } else if !res.gui_running {
        println!("No running {} GUI instance found.", profile.app_id);
        Ok(())
    } else {
        for t in &res.tabs {
            let active_mark = if t.is_active { "*" } else { " " };
            let kind = if t.is_container { "container" } else { "tab" };
            println!(
                "{active_mark} [w{} t{} {kind}] {} — {}",
                t.window_id, t.tab_id, t.title, t.url
            );
        }
        Ok(())
    }
}

fn run_cli_open(profile: &ShellProfile, args: &[String]) -> Result<(), i32> {
    if args.is_empty() || args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
        println!(
            "Usage: {} open <URL...> [--container TITLE] [--background] [--json]",
            profile.app_id
        );
        return Ok(());
    }
    let mut urls: Vec<String> = Vec::new();
    let mut container_title: Option<String> = None;
    let mut background = false;
    let mut json_mode = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--json" {
            json_mode = true;
            i += 1;
        } else if a == "--background" || a == "-b" {
            background = true;
            i += 1;
        } else if a == "--container" {
            let Some(v) = args.get(i + 1) else {
                eprintln!("Missing value for --container");
                return Err(2);
            };
            container_title = Some(v.clone());
            i += 2;
        } else if let Some(v) = a.strip_prefix("--container=") {
            container_title = Some(v.to_string());
            i += 1;
        } else if !a.starts_with('-') {
            urls.push(a.to_string());
            i += 1;
        } else {
            i += 1;
        }
    }
    if urls.is_empty() {
        eprintln!("Missing at least one <URL> for 'open'");
        return Err(2);
    }
    let res = open_urls_in_live_gui(profile, urls, container_title, background, None);
    if json_mode {
        print_json_or_pretty(&res, true)
    } else if !res.gui_running {
        println!("No running {} GUI instance found.", profile.app_id);
        Ok(())
    } else {
        println!(
            "Opened {} URL(s) in running {} GUI.",
            res.opened_urls.len(),
            profile.app_id
        );
        Ok(())
    }
}

/// Runs the built-in stdio Model Context Protocol (MCP) JSON-RPC 2.0 server (`scry mcp`).
///
/// Accepts generic `BufRead`/`Write` streams so tests can exercise the full JSON-RPC lifecycle
/// (`initialize`, `tools/list`, `tools/call`) in memory without spawning a subprocess.
pub fn run_mcp_stdio_server<R, W>(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    reader: &mut R,
    writer: &mut W,
) -> std::io::Result<()>
where
    R: BufRead,
    W: Write,
{
    let mut line = String::new();
    loop {
        line.clear();
        let bytes = reader.read_line(&mut line)?;
        if bytes == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                writeln!(writer, "{err_resp}")?;
                writer.flush()?;
                continue;
            }
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        // JSON-RPC notifications (no `id`) receive no response.
        let Some(req_id) = id else {
            continue;
        };

        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": format!("{}-mcp", profile.app_id),
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            }),
            "ping" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {}
            }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": { "tools": mcp_tool_definitions() }
            }),
            "tools/call" => handle_mcp_tool_call(router, profile, shell_settings, req_id, &params),
            other => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": { "code": -32601, "message": format!("Method not found: {other}") }
            }),
        };

        writeln!(writer, "{response}")?;
        writer.flush()?;
    }
    Ok(())
}

/// Returns the JSON Schema definitions for all 7 built-in `AgentBridge` MCP tools.
pub fn mcp_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "scry_search",
            "description": "Search local scry archives (default) or live remote feeds (4chan, 8chan.moe, X, Reddit, Notes) and return structured hits.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query string." },
                    "scope": { "type": "string", "enum": ["archive", "live", "all"], "description": "Defaults to live when target or x/reddit plugin is set, else archive." },
                    "plugin": { "type": "string", "description": "Optional plugin filter: chan, x, reddit, or notes." },
                    "target": { "type": "string", "description": "Optional remote board code (e.g. g), subreddit (e.g. rust), or handle." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 25 }
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "scry_read",
            "description": "Fetch and read a thread, board, catalog, timeline, subreddit listing, or note URL in compact structured JSON.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "Target URL or scry route (e.g. https://boards.4chan.org/g/thread/..., https://x.com/..., https://reddit.com/r/rust, note:welcome)." },
                    "limit": { "type": "integer", "minimum": 1, "description": "Optional max number of posts/items to return." },
                    "offset": { "type": "integer", "minimum": 0, "default": 0 },
                    "post_ids": { "type": "array", "items": { "type": "string" }, "description": "Optional specific post IDs to filter." },
                    "media_only": { "type": "boolean", "default": false },
                    "include_raw_html": { "type": "boolean", "default": false }
                },
                "required": ["url"]
            }
        }),
        json!({
            "name": "scry_archive_list",
            "description": "List permanently archived threads (ThreadArchive) across Chan, X, Reddit, and local Notes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "plugin": { "type": "string", "description": "Optional plugin filter: chan, x, reddit, rss, notes." },
                    "site": { "type": "string", "description": "Optional site filter (e.g. 4chan, 8chan.moe, reddit.com, x.com)." },
                    "container": { "type": "string", "description": "Optional board/subreddit/container filter (e.g. pol, g, r/rust)." },
                    "query": { "type": "string", "description": "Optional substring filter over titles/authors/sites/containers/IDs." },
                    "full_media_only": { "type": "boolean", "default": false },
                    "sort": { "type": "string", "enum": ["newest", "oldest", "most_replies", "title_asc"], "default": "newest" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 50 },
                    "offset": { "type": "integer", "minimum": 0, "default": 0 }
                }
            }
        }),
        json!({
            "name": "scry_archive_thread",
            "description": "Download and permanently archive a thread (including media) into scry's local ThreadArchive.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "Thread URL to archive." }
                },
                "required": ["url"]
            }
        }),
        json!({
            "name": "scry_save_media",
            "description": "Save an individual media attachment (image, GIF, or video) to scry's SavedMedia directory or an explicit path, returning the verified file path and SHA-256.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "Thread/post URL or direct media URL." },
                    "post_id": { "type": "string", "description": "Optional post ID within the thread." },
                    "attachment_idx": { "type": "integer", "minimum": 0, "default": 0 },
                    "output_path": { "type": "string", "description": "Optional explicit destination file path." }
                },
                "required": ["url"]
            }
        }),
        json!({
            "name": "scry_tabs",
            "description": "List open non-private tabs in the live running scry GUI over local IPC (PrivateTabs are strictly invisible).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "active_only": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "scry_open",
            "description": "Open one or more URLs in the live running scry GUI, optionally grouped inside a new named Container tab (never spawns a GUI if not running).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "urls": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                    "container_title": { "type": "string", "description": "Optional Container folder title to group opened tabs." },
                    "background": { "type": "boolean", "default": false }
                },
                "required": ["urls"]
            }
        }),
    ]
}

fn mcp_tool_ok(id: Value, payload: &impl Serialize) -> Value {
    let text = serde_json::to_string_pretty(payload).unwrap_or_else(|_| "{}".to_string());
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": text }],
            "isError": false
        }
    })
}

fn mcp_tool_err(id: Value, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": message.into() }],
            "isError": true
        }
    })
}

fn handle_mcp_tool_call(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    id: Value,
    params: &Value,
) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match name {
        "scry_search" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if query.is_empty() {
                return mcp_tool_err(id, "Missing required argument 'query'");
            }
            let plugin = args
                .get("plugin")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty());
            let target = args
                .get("target")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let scope = args
                .get("scope")
                .and_then(Value::as_str)
                .and_then(AgentSearchScope::parse)
                .unwrap_or_else(|| {
                    AgentSearchScope::default_for(plugin.as_deref(), target.as_deref())
                });
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .map(|n| (n as usize).clamp(1, 500))
                .unwrap_or_else(default_search_limit);
            let opts = AgentSearchOptions {
                query,
                scope,
                plugin,
                target,
                limit,
            };
            match router.agent_search(profile, shell_settings, &opts) {
                Ok(hits) => mcp_tool_ok(id, &hits),
                Err(e) => mcp_tool_err(id, e),
            }
        }
        "scry_read" => {
            let url = args
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if url.is_empty() {
                return mcp_tool_err(id, "Missing required argument 'url'");
            }
            let opts = AgentFetchOptions {
                limit: args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize),
                offset: args
                    .get("offset")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize)
                    .unwrap_or(0),
                post_ids: args
                    .get("post_ids")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(|s| s.trim().trim_start_matches('#').to_string())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default(),
                media_only: args
                    .get("media_only")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                include_raw_html: args
                    .get("include_raw_html")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            };
            match router.agent_fetch(profile, shell_settings, &url, &opts) {
                Ok(doc) => mcp_tool_ok(id, &doc),
                Err(e) => mcp_tool_err(id, e),
            }
        }
        "scry_archive_list" => {
            let opts = AgentArchiveListOptions {
                plugin: args
                    .get("plugin")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty()),
                site: args
                    .get("site")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
                container: args
                    .get("container")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().trim_matches('/').to_string())
                    .filter(|s| !s.is_empty()),
                query: args
                    .get("query")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
                full_media_only: args
                    .get("full_media_only")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                sort: args
                    .get("sort")
                    .and_then(Value::as_str)
                    .and_then(ArchiveSortOrder::from_str_lossy)
                    .unwrap_or_default(),
                limit: args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .map(|n| (n as usize).clamp(1, 500))
                    .unwrap_or_else(default_archive_limit),
                offset: args
                    .get("offset")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize)
                    .unwrap_or(0),
            };
            match router.agent_list_archives(profile, shell_settings, &opts) {
                Ok(entries) => mcp_tool_ok(id, &entries),
                Err(e) => mcp_tool_err(id, e),
            }
        }
        "scry_archive_thread" => {
            let url = args
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if url.is_empty() {
                return mcp_tool_err(id, "Missing required argument 'url'");
            }
            match router.agent_archive_thread(profile, shell_settings, &url) {
                Ok(entry) => mcp_tool_ok(id, &entry),
                Err(e) => mcp_tool_err(id, e),
            }
        }
        "scry_save_media" => {
            let url = args
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if url.is_empty() {
                return mcp_tool_err(id, "Missing required argument 'url'");
            }
            let post_id = args
                .get("post_id")
                .and_then(Value::as_str)
                .map(|s| s.trim().trim_start_matches('#').to_string())
                .filter(|s| !s.is_empty());
            let attachment_idx = args
                .get("attachment_idx")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(0);
            let output_path = args
                .get("output_path")
                .and_then(Value::as_str)
                .map(PathBuf::from);
            match router.agent_save_media(
                profile,
                shell_settings,
                &url,
                post_id.as_deref(),
                attachment_idx,
                output_path.as_deref(),
            ) {
                Ok(saved) => mcp_tool_ok(id, &saved),
                Err(e) => mcp_tool_err(id, e),
            }
        }
        "scry_tabs" => {
            let active_only = args
                .get("active_only")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let res = query_live_gui_tabs(profile, active_only, None);
            mcp_tool_ok(id, &res)
        }
        "scry_open" => {
            let urls: Vec<String> = args
                .get("urls")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            if urls.is_empty() {
                return mcp_tool_err(id, "Missing non-empty 'urls' array");
            }
            let container_title = args
                .get("container_title")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let background = args
                .get("background")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let res = open_urls_in_live_gui(profile, urls, container_title, background, None);
            mcp_tool_ok(id, &res)
        }
        other => mcp_tool_err(id, format!("Unknown tool: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_agent_fetch_options_apply_filters_pagination_and_html_stripping() {
        let posts = vec![
            AgentPost {
                id: "100".to_string(),
                parent_id: None,
                reply_to_ids: vec![],
                author: "OP".to_string(),
                subject: Some("Thread".to_string()),
                text: "Hello".to_string(),
                raw_html: Some("<p>Hello</p>".to_string()),
                timestamp_unix: 1,
                url: None,
                media: vec![AgentMediaItem {
                    url: "https://i.4cdn.org/g/1.png".to_string(),
                    filename: "1.png".to_string(),
                    kind: "image".to_string(),
                    width: Some(100),
                    height: Some(100),
                    local_path: None,
                }],
                is_op: true,
                score: None,
            },
            AgentPost {
                id: "101".to_string(),
                parent_id: Some("100".to_string()),
                reply_to_ids: vec!["100".to_string()],
                author: "Anon".to_string(),
                subject: None,
                text: "Reply without media".to_string(),
                raw_html: Some("<p>Reply</p>".to_string()),
                timestamp_unix: 2,
                url: None,
                media: vec![],
                is_op: false,
                score: None,
            },
            AgentPost {
                id: "102".to_string(),
                parent_id: Some("100".to_string()),
                reply_to_ids: vec!["100".to_string()],
                author: "Anon2".to_string(),
                subject: None,
                text: "Reply with media".to_string(),
                raw_html: Some("<p>Reply 2</p>".to_string()),
                timestamp_unix: 3,
                url: None,
                media: vec![AgentMediaItem {
                    url: "https://i.4cdn.org/g/2.png".to_string(),
                    filename: "2.png".to_string(),
                    kind: "image".to_string(),
                    width: None,
                    height: None,
                    local_path: None,
                }],
                is_op: false,
                score: None,
            },
        ];

        let opts = AgentFetchOptions {
            limit: Some(1),
            offset: 1,
            post_ids: vec![],
            media_only: true,
            include_raw_html: false,
        };
        let (total, sliced) = opts.apply_to_posts(posts.clone());
        assert_eq!(total, 2);
        assert_eq!(sliced.len(), 1);
        assert_eq!(sliced[0].id, "102");
        assert!(sliced[0].raw_html.is_none());

        let id_opts = AgentFetchOptions {
            post_ids: vec!["101".to_string()],
            include_raw_html: true,
            ..Default::default()
        };
        let (total_id, sliced_id) = id_opts.apply_to_posts(posts);
        assert_eq!(total_id, 1);
        assert_eq!(sliced_id[0].raw_html.as_deref(), Some("<p>Reply</p>"));
    }

    #[test]
    fn test_ipc_rpc_request_disjoint_from_external_open_request() {
        let rpc_json = serde_json::to_string(&IpcRpcRequest::ListTabs).expect("serialize rpc");
        assert!(
            serde_json::from_str::<scry_core::ExternalOpenRequest>(&rpc_json).is_err(),
            "IpcRpcRequest must never accidentally deserialize as legacy ExternalOpenRequest"
        );
        let legacy_json =
            serde_json::to_string(&scry_core::ExternalOpenRequest::default()).expect("legacy");
        assert!(
            serde_json::from_str::<IpcRpcRequest>(&legacy_json).is_err(),
            "Legacy ExternalOpenRequest must never accidentally deserialize as IpcRpcRequest"
        );
    }

    #[test]
    fn test_mcp_stdio_initialize_tools_list_and_tabs_when_no_gui_running() {
        let sandbox = scry_core::TestSandbox::new("mcp_stdio_unit");
        let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
        let router = RuntimeRouter::new();
        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"scry_tabs","arguments":{}}}"#,
            "\n"
        );
        let mut reader = std::io::Cursor::new(input.as_bytes());
        let mut out: Vec<u8> = Vec::new();
        let settings = ShellSettings::default();
        run_mcp_stdio_server(&router, &profile, &settings, &mut reader, &mut out).expect("mcp run");
        let text = String::from_utf8(out).expect("utf8");
        let lines: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).expect("valid json"))
            .collect();
        // Notification produces no reply, so exactly 3 responses.
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0]["id"], 1);
        assert_eq!(lines[0]["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(lines[1]["id"], 2);
        let tools = lines[1]["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 7);
        assert_eq!(lines[2]["id"], 3);
        assert_eq!(lines[2]["result"]["isError"], false);
        let tabs_text = lines[2]["result"]["content"][0]["text"]
            .as_str()
            .expect("tabs text");
        let tabs_resp: AgentIpcTabsResponse =
            serde_json::from_str(tabs_text).expect("parse tabs response");
        assert!(!tabs_resp.gui_running);
        assert!(tabs_resp.tabs.is_empty());
    }

    #[test]
    fn test_archive_export_format_parsing_and_document_markdown_and_json_export() {
        assert_eq!(
            ArchiveExportFormat::parse("md"),
            Some(ArchiveExportFormat::Markdown)
        );
        assert_eq!(
            ArchiveExportFormat::parse("Markdown"),
            Some(ArchiveExportFormat::Markdown)
        );
        assert_eq!(
            ArchiveExportFormat::parse("JSON"),
            Some(ArchiveExportFormat::Json)
        );
        assert_eq!(ArchiveExportFormat::parse("yaml"), None);
        assert_eq!(ArchiveExportFormat::Markdown.extension(), "md");
        assert_eq!(ArchiveExportFormat::Json.extension(), "json");
        assert_eq!(ArchiveExportFormat::Markdown.label(), "Markdown");
        assert_eq!(ArchiveExportFormat::Json.label(), "JSON");

        let doc = AgentDocument {
            plugin_id: "chan".to_string(),
            route_kind: "thread".to_string(),
            url: "https://boards.4chan.org/g/thread/12345".to_string(),
            title: "Rust Async Discussion".to_string(),
            total_items: 2,
            offset: 0,
            limit: None,
            items: vec![
                AgentPost {
                    id: "12345".to_string(),
                    parent_id: None,
                    reply_to_ids: vec![],
                    author: String::new(),
                    subject: Some("OP Subject".to_string()),
                    text: "First post body".to_string(),
                    raw_html: None,
                    timestamp_unix: 1_700_000_000,
                    url: None,
                    media: vec![AgentMediaItem {
                        url: "https://i.4cdn.org/g/12345.png".to_string(),
                        filename: "diagram.png".to_string(),
                        kind: "image".to_string(),
                        width: Some(800),
                        height: Some(600),
                        local_path: Some(PathBuf::from("/archive/diagram.png")),
                    }],
                    is_op: true,
                    score: None,
                },
                AgentPost {
                    id: "12346".to_string(),
                    parent_id: Some("12345".to_string()),
                    reply_to_ids: vec!["12345".to_string()],
                    author: "Ferris".to_string(),
                    subject: None,
                    text: "Second post reply".to_string(),
                    raw_html: None,
                    timestamp_unix: 0,
                    url: None,
                    media: vec![],
                    is_op: false,
                    score: None,
                },
            ],
            is_archived: true,
            is_full_media_archived: true,
        };

        let md = format_agent_document_export(&doc, ArchiveExportFormat::Markdown)
            .expect("format markdown");
        assert!(md.starts_with("# Rust Async Discussion\n"));
        assert!(md.contains("- **Source:** thread"));
        assert!(md.contains("- **URL:** https://boards.4chan.org/g/thread/12345"));
        assert!(md.contains("- **Plugin:** chan"));
        assert!(md.contains("- **Items:** 2"));
        assert!(md.contains("## Anonymous (#12345)"));
        assert!(md.contains("*2023-11-14 22:13:20 UTC*"));
        assert!(md.contains("**Subject:** OP Subject"));
        assert!(md.contains("First post body"));
        assert!(md.contains(
            "- [image] [diagram.png](https://i.4cdn.org/g/12345.png) (local: `/archive/diagram.png`)"
        ));
        assert!(md.contains("## Ferris (#12346)"));
        assert!(md.contains("Second post reply"));

        let json_out =
            format_agent_document_export(&doc, ArchiveExportFormat::Json).expect("format json");
        let parsed: AgentDocument =
            serde_json::from_str(&json_out).expect("deserialize exported json");
        assert_eq!(parsed, doc);
    }
}
