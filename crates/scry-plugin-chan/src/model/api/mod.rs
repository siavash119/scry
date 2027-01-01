pub mod archive;
pub mod board;
pub mod catalog;
pub(crate) mod client;
pub mod endpoint;
pub mod external_archive;
pub mod index;
pub(crate) mod lynxchan;
pub mod post;
pub mod posting;

pub use archive::Archive;
pub use board::{Board, BoardCooldowns, BoardsResponse};
pub use catalog::{CatalogExt, CatalogPage, CatalogResponse, CatalogThread};
pub(crate) use client::ChanClient;
pub use client::{
    EphemeralMediaBytes, TransportOutcome, log_web_error, log_web_request, log_web_response,
};
pub use endpoint::{
    BoardCode, BoardSpec, BoardTarget, CHAN_SAME_THREAD_MIN_POLL_INTERVAL, ChanDialect, ChanSite,
    DEFAULT_ARCHIVE_API_BURST, DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS,
    DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT, DEFAULT_CHAN_API_MIN_INTERVAL_MS,
    DEFAULT_CHAN_MEDIA_MAX_CONCURRENT, EIGHT_CHAN_MOE_SITE_ID, FOUR_CHAN_SITE_ID, OverboardKind,
    RateLimitConfig, RateLimitOrigin, SiteId, SiteParsedTarget, SiteRegistry, ThreadKey,
    UMI_GALAXY_SITE_ID, strip_site_title_prefix,
};
pub use external_archive::{
    ArchivesImportReport, ExternalArchiveKind, ExternalArchiveProvider,
    default_external_archive_providers, extract_domain_from_url, format_board_csv,
    import_4chan_x_archives_json, parse_board_csv, unique_provider_id,
};
pub use scry_plugin_sdk::RequestPriority;
pub use index::{IndexPage, PageThread, PageThreadStub, ThreadsIndexResponse, ThreadsPage};
pub use post::{
    QUOTE_OP_SUFFIX, QUOTE_YOU_SUFFIX, annotate_quote_references, board_has_math_tags,
    build_comment_rich_spans, build_comment_rich_spans_with_matcher,
    build_comment_rich_spans_with_math, clean_html_comment, contains_math_or_eqn_tag,
    contains_rich_inline_markup,
    decode_html_entities, extract_html_quote_targets, format_math_tags_plain, is_you_quote_text, merge_thread_posts, quote_target_at_col, sanitize_flag_id,
    sanitize_markup_for_lynxchan, tokenize_comment_line, tokenize_comment_spans,
    tokenize_rich_comment_line, tokenize_rich_comment_line_stripped, tokenize_rich_line,
    CommentSpan, CommentToken,
    LynxChanAttachmentSpec, MediaRef, Post, PostAttachment, QuoteLinkTarget, ResolvedQuote,
    RichCommentSpan, RichCommentStyle, Thread,
};
pub use posting::{
    BypassRenewOutcome, CaptchaChallenge, CaptchaTask, DeletePostRequest, ImageTextCaptcha,
    PassAuthOutcome, PostSubmissionOutcome, PostSubmissionRequest, PostWriteError,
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
}

/// Cloneable typed error payload carried on `ChanCore` async thread/post fetch messages,
/// preserving structured Cloudflare challenge details and 404 status without string parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChanTaskError {
    NotFound(String),
    CloudflareChallenge {
        domain: String,
        url: String,
        message: String,
    },
    Other(String),
}

impl ChanTaskError {
    pub const fn is_not_found(&self) -> bool {
        matches!(self, Self::NotFound(_))
    }

    pub const fn is_cloudflare_challenge(&self) -> bool {
        matches!(self, Self::CloudflareChallenge { .. })
    }
}

impl fmt::Display for ChanTaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(msg) => write!(f, "404 Not Found: {msg}"),
            Self::CloudflareChallenge {
                domain,
                url,
                message,
            } => write!(f, "Cloudflare challenge on {domain} ({url}): {message}"),
            Self::Other(msg) => f.write_str(msg),
        }
    }
}

impl From<ApiError> for ChanTaskError {
    fn from(err: ApiError) -> Self {
        match err {
            ApiError::NotFound(msg) => Self::NotFound(msg),
            ApiError::CloudflareChallenge {
                domain,
                url,
                message,
            } => Self::CloudflareChallenge {
                domain,
                url,
                message,
            },
            ApiError::Json(e) => Self::Other(format!("JSON parse error: {e}")),
            ApiError::InvalidFormat(msg) => Self::Other(format!("Invalid API format: {msg}")),
        }
    }
}

impl From<&ApiError> for ChanTaskError {
    fn from(err: &ApiError) -> Self {
        match err {
            ApiError::NotFound(msg) => Self::NotFound(msg.clone()),
            ApiError::CloudflareChallenge {
                domain,
                url,
                message,
            } => Self::CloudflareChallenge {
                domain: domain.clone(),
                url: url.clone(),
                message: message.clone(),
            },
            ApiError::Json(e) => Self::Other(format!("JSON parse error: {e}")),
            ApiError::InvalidFormat(msg) => Self::Other(format!("Invalid API format: {msg}")),
        }
    }
}

impl From<String> for ChanTaskError {
    fn from(s: String) -> Self {
        if let Some(after) = s.strip_prefix("Cloudflare challenge on ")
            && let Some((domain_part, rest)) = after.split_once(" (")
            && let Some((url_part, msg_part)) = rest.split_once("): ")
        {
            return Self::CloudflareChallenge {
                domain: domain_part.trim().to_string(),
                url: url_part.trim().to_string(),
                message: msg_part.trim().to_string(),
            };
        }
        if s.contains("404") || s.contains("Not Found") {
            Self::NotFound(s)
        } else {
            Self::Other(s)
        }
    }
}

impl From<&str> for ChanTaskError {
    fn from(s: &str) -> Self {
        Self::from(s.to_string())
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

pub(crate) fn parse_site_boards(json_str: &str, site: &ChanSite) -> Result<BoardsResponse, ApiError> {
    match site.dialect {
        ChanDialect::FourChan => parse_boards(json_str),
        ChanDialect::LynxChan => lynxchan::parse_lynxchan_boards(json_str),
        ChanDialect::UmiGalaxy => Err(ApiError::InvalidFormat(
            "Umi Galaxy HTML ingestion pending Ticket 02".to_string(),
        )),
    }
}

pub(crate) fn parse_site_catalog(
    json_str: &str,
    site: &ChanSite,
    board: &str,
) -> Result<CatalogResponse, ApiError> {
    match site.dialect {
        ChanDialect::FourChan => {
            let mut pages = parse_catalog(json_str)?;
            let clean_b = board.trim_matches('/').to_ascii_lowercase();
            for page in &mut pages {
                for ct in &mut page.threads {
                    ct.site_id = Some(site.id.clone());
                    if ct.origin_board.is_none() && !clean_b.is_empty() && !clean_b.contains('+') {
                        ct.origin_board = Some(clean_b.clone());
                    }
                }
            }
            Ok(pages)
        }
        ChanDialect::LynxChan => lynxchan::parse_lynxchan_catalog(json_str, &site.id, board),
        ChanDialect::UmiGalaxy => Err(ApiError::InvalidFormat(
            "Umi Galaxy HTML ingestion pending Ticket 02".to_string(),
        )),
    }
}

pub(crate) fn parse_site_thread(
    json_str: &str,
    site: &ChanSite,
    board: &str,
    thread_no: u64,
) -> Result<Thread, ApiError> {
    match site.dialect {
        ChanDialect::FourChan => {
            let mut thread = parse_thread(json_str)?;
            thread.stamp_context(&site.id, board, thread_no);
            Ok(thread)
        }
        ChanDialect::LynxChan => lynxchan::parse_lynxchan_thread(json_str, &site.id, board),
        ChanDialect::UmiGalaxy => Err(ApiError::InvalidFormat(
            "Umi Galaxy HTML ingestion pending Ticket 02".to_string(),
        )),
    }
}

pub(crate) fn parse_site_index_page(
    json_str: &str,
    site: &ChanSite,
    board: &str,
) -> Result<IndexPage, ApiError> {
    match site.dialect {
        ChanDialect::FourChan => {
            let mut page = parse_index_page(json_str)?;
            let clean_b = board.trim_matches('/').to_ascii_lowercase();
            for pt in &mut page.threads {
                let tno = pt.op().map(|op| op.no).unwrap_or(0);
                for p in &mut pt.posts {
                    p.stamp_context(&site.id, &clean_b, tno);
                }
            }
            Ok(page)
        }
        ChanDialect::LynxChan => lynxchan::parse_lynxchan_index_page(json_str, &site.id, board),
        ChanDialect::UmiGalaxy => Err(ApiError::InvalidFormat(
            "Umi Galaxy HTML ingestion pending Ticket 02".to_string(),
        )),
    }
}

#[allow(dead_code)]
pub(crate) fn parse_site_archive(json_str: &str, site: &ChanSite) -> Result<Archive, ApiError> {
    match site.dialect {
        ChanDialect::FourChan => parse_archive(json_str),
        ChanDialect::LynxChan => lynxchan::parse_lynxchan_archive(json_str),
        ChanDialect::UmiGalaxy => Err(ApiError::NotFound(
            "Umi Galaxy does not provide a remote board archive".to_string(),
        )),
    }
}
