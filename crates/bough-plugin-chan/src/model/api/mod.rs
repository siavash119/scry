pub mod archive;
pub mod board;
pub mod catalog;
pub mod client;
pub mod endpoint;
pub mod external_archive;
pub mod index;
pub mod post;
pub mod posting;
pub mod rate_limiter;

pub use archive::Archive;
pub use board::{Board, BoardCooldowns, BoardsResponse};
pub use catalog::{CatalogExt, CatalogPage, CatalogResponse, CatalogThread};
pub use client::ChanClient;
pub use endpoint::ChanSite;
pub use external_archive::{
    ArchivesImportReport, ExternalArchiveKind, ExternalArchiveProvider,
    default_external_archive_providers, extract_domain_from_url, format_board_csv,
    import_4chan_x_archives_json, parse_board_csv, unique_provider_id,
};
pub use rate_limiter::{RateLimitConfig, RateLimitOrigin, RateLimiter, RequestPriority};
pub use index::{IndexPage, PageThread, PageThreadStub, ThreadsIndexResponse, ThreadsPage};
pub use post::{
    annotate_you_quotes, clean_html_comment, decode_html_entities, extract_html_quote_targets,
    merge_thread_posts, quote_target_at_col, tokenize_comment_line, tokenize_comment_spans,
    CommentSpan, CommentToken, Post, QuoteLinkTarget, ResolvedQuote, Thread,
};
pub use posting::{
    CaptchaChallenge, CaptchaTask, DeletePostRequest, PassAuthOutcome, PostSubmissionOutcome,
    PostSubmissionRequest,
};

use std::fmt;

#[derive(Debug)]
pub enum ApiError {
    Json(serde_json::Error),
    InvalidFormat(String),
    NotFound(String),
    CloudflareChallenge {
        domain: String,
        url: String,
        message: String,
    },
}

impl ApiError {
    pub fn is_not_found(&self) -> bool {
        matches!(self, ApiError::NotFound(_))
    }

    pub fn is_cloudflare_challenge(&self) -> bool {
        matches!(self, ApiError::CloudflareChallenge { .. })
    }

    pub fn cloudflare_challenge_details(&self) -> Option<(&str, &str, &str)> {
        match self {
            ApiError::CloudflareChallenge {
                domain,
                url,
                message,
            } => Some((domain.as_str(), url.as_str(), message.as_str())),
            _ => None,
        }
    }

    /// Parses a formatted [`ApiError::CloudflareChallenge`] display string back into
    /// `(domain, url, message)`.
    pub fn parse_cloudflare_challenge_error(err: &str) -> Option<(String, String, String)> {
        let rest = err.strip_prefix("Cloudflare challenge on ")?;
        let (domain, after_dom) = rest.split_once(" (")?;
        let (url, message) = after_dom.split_once("): ")?;
        let domain = domain.trim();
        let url = url.trim();
        if domain.is_empty() || url.is_empty() {
            return None;
        }
        Some((domain.to_string(), url.to_string(), message.to_string()))
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Json(err) => write!(f, "JSON parse error: {}", err),
            ApiError::InvalidFormat(msg) => write!(f, "Invalid API format: {}", msg),
            ApiError::NotFound(msg) => write!(f, "404 Not Found: {}", msg),
            ApiError::CloudflareChallenge {
                domain,
                url,
                message,
            } => write!(f, "Cloudflare challenge on {domain} ({url}): {message}"),
        }
    }
}

impl std::error::Error for ApiError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ApiError::Json(err) => Some(err),
            ApiError::InvalidFormat(_)
            | ApiError::NotFound(_)
            | ApiError::CloudflareChallenge { .. } => None,
        }
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(err: serde_json::Error) -> Self {
        ApiError::Json(err)
    }
}

/// Parses the `/boards.json` endpoint response.
pub fn parse_boards(json_str: &str) -> Result<BoardsResponse, ApiError> {
    let response: BoardsResponse = serde_json::from_str(json_str)?;
    Ok(response)
}

/// Parses the `/{board}/catalog.json` endpoint response.
pub fn parse_catalog(json_str: &str) -> Result<CatalogResponse, ApiError> {
    let pages: CatalogResponse = serde_json::from_str(json_str)?;
    Ok(pages)
}

/// Parses the `/{board}/thread/{thread_no}.json` endpoint response.
pub fn parse_thread(json_str: &str) -> Result<Thread, ApiError> {
    let thread: Thread = serde_json::from_str(json_str)?;
    Ok(thread)
}

/// Parses the `/{board}/archive.json` endpoint response.
pub fn parse_archive(json_str: &str) -> Result<Archive, ApiError> {
    let thread_ids: Vec<u64> = serde_json::from_str(json_str)?;
    Ok(Archive::new(thread_ids))
}

/// Parses a single index page from `/{board}/{page}.json` (e.g. `1.json`).
pub fn parse_index_page(json_str: &str) -> Result<IndexPage, ApiError> {
    let index: IndexPage = serde_json::from_str(json_str)?;
    Ok(index)
}

/// Parses the `/{board}/threads.json` index endpoint response.
pub fn parse_threads_index(json_str: &str) -> Result<ThreadsIndexResponse, ApiError> {
    let pages: ThreadsIndexResponse = serde_json::from_str(json_str)?;
    Ok(pages)
}
