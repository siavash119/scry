//! Pure-Rust RSS / Atom / JSON Feed domain models, route parsing, OPML, and HTML autodiscovery.

pub mod autodiscover;
pub mod opml;

use std::path::PathBuf;

use scry_core::{
    CardWidthMode, DEFAULT_ROLLING_MAX_AGE_DAYS, DEFAULT_ROLLING_MAX_SIZE_MIB,
    PluginArchiveOverride, RetentionPolicy, clamp_stream_item_key,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use autodiscover::discover_feed_urls;
pub use opml::{OpmlOutline, export_opml, parse_opml};

pub const DEFAULT_RSS_MAX_CARD_WIDTH_PX: u32 = 820;
pub const DEFAULT_RSS_AUTO_REFRESH_MINUTES: u32 = 30;
pub const DEFAULT_RSS_REQUEST_MIN_INTERVAL_MS: u64 = 500;
pub const DEFAULT_RSS_USER_AGENT: &str = "scry-rss/0.1 (+https://github.com/scry)";

/// Typed navigation route for `RssPlugin`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RssRoute {
    /// Unified subscriptions dashboard (`rss://subscriptions` / `rss:subscriptions`).
    Subscriptions,
    /// Single RSS / Atom / JSON Feed stream (`rss:<url>`, `feed:<url>`, or direct feed URL).
    Feed { url: String },
    /// Single article reader view for an entry within a feed.
    Article { feed_url: String, entry_id: String },
}

const DIRECT_FEED_PATH_SUFFIXES: &[&str] = &[
    ".rss",
    ".atom",
    ".xml",
    "/feed",
    "/feed/",
    "/rss",
    "/rss/",
    "/atom",
    "/atom/",
    "/feed.json",
    "/index.xml",
];

fn normalize_feed_target_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if let Some(rest) = trimmed.strip_prefix("//") {
        format!("https://{rest}")
    } else if trimmed.contains("://") {
        return None;
    } else {
        format!("https://{trimmed}")
    };
    let parsed = url::Url::parse(&candidate).ok()?;
    match parsed.scheme() {
        "http" | "https" if parsed.host_str().is_some() => Some(parsed.to_string()),
        _ => None,
    }
}

fn is_direct_feed_url(url: &url::Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return false;
    }
    let path_lower = url.path().to_ascii_lowercase();
    DIRECT_FEED_PATH_SUFFIXES
        .iter()
        .any(|suffix| path_lower.ends_with(suffix))
}

impl RssRoute {
    /// Parses a user-entered URL or short-protocol URI into an [`RssRoute`].
    ///
    /// Claims:
    /// - `rss://subscriptions`, `rss:subscriptions`
    /// - `rss://article?feed=<url>&id=<entry_id>`
    /// - `rss:<url>`, `feed:<url>` (and `rss://<url>`, `feed://<url>`)
    /// - Direct unclaimed HTTP(S) feed URLs ending in `.rss`, `.atom`, `.xml`,
    ///   `/feed`, `/feed/`, `/rss`, `/rss/`, `/atom`, `/atom/`, `/feed.json`, `/index.xml`.
    pub fn parse_route(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower == "rss://subscriptions"
            || lower == "rss://subscriptions/"
            || lower == "rss:subscriptions"
            || lower == "feed:subscriptions"
        {
            return Some(Self::Subscriptions);
        }

        if lower.starts_with("rss://article?") || lower.starts_with("rss:article?") {
            let synthetic = if lower.starts_with("rss://") {
                trimmed.to_string()
            } else {
                format!("rss://{}", &trimmed[4..])
            };
            if let Ok(parsed) = url::Url::parse(&synthetic) {
                let mut feed_url: Option<String> = None;
                let mut entry_id: Option<String> = None;
                for (k, v) in parsed.query_pairs() {
                    if k == "feed" && !v.trim().is_empty() {
                        feed_url = Some(v.into_owned());
                    } else if k == "id" && !v.trim().is_empty() {
                        entry_id = Some(v.into_owned());
                    }
                }
                if let (Some(feed_url), Some(entry_id)) = (feed_url, entry_id) {
                    return Some(Self::Article { feed_url, entry_id });
                }
            }
            return None;
        }

        if lower.starts_with("rss:") || lower.starts_with("feed:") {
            let rest = if lower.starts_with("rss:") {
                &trimmed[4..]
            } else {
                &trimmed[5..]
            };
            let stripped = rest.strip_prefix("//").unwrap_or(rest).trim();
            if stripped.eq_ignore_ascii_case("subscriptions")
                || stripped.eq_ignore_ascii_case("subscriptions/")
            {
                return Some(Self::Subscriptions);
            }
            let url = normalize_feed_target_url(stripped)?;
            return Some(Self::Feed { url });
        }

        if let Ok(parsed) = url::Url::parse(trimmed)
            && is_direct_feed_url(&parsed)
        {
            return Some(Self::Feed {
                url: parsed.to_string(),
            });
        }

        None
    }

    /// Alias for [`Self::parse_route`] matching other plugins.
    pub fn parse(raw: &str) -> Option<Self> {
        Self::parse_route(raw)
    }

    /// Canonical URI representation for tab metadata, history, and round-trip parsing.
    pub fn canonical_url(&self) -> String {
        match self {
            Self::Subscriptions => "rss://subscriptions".to_string(),
            Self::Feed { url } => format!("rss:{url}"),
            Self::Article { feed_url, entry_id } => {
                let mut serializer = url::form_urlencoded::Serializer::new(String::new());
                serializer.append_pair("feed", feed_url);
                serializer.append_pair("id", entry_id);
                format!("rss://article?{}", serializer.finish())
            }
        }
    }

    /// Human-readable default tab title for this route.
    pub fn default_title(&self) -> String {
        match self {
            Self::Subscriptions => "RSS Subscriptions".to_string(),
            Self::Feed { url } => {
                if let Ok(parsed) = url::Url::parse(url)
                    && let Some(host) = parsed.host_str()
                {
                    let host_clean = host.strip_prefix("www.").unwrap_or(host);
                    let path = parsed.path().trim_matches('/');
                    if path.is_empty() {
                        format!("RSS · {host_clean}")
                    } else {
                        format!("RSS · {host_clean}/{path}")
                    }
                } else {
                    format!("RSS · {url}")
                }
            }
            Self::Article { feed_url, entry_id } => {
                let host = url::Url::parse(feed_url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_else(|| feed_url.clone());
                let short_id: String = entry_id.chars().take(24).collect();
                format!("Article · {host} ({short_id})")
            }
        }
    }
}

/// Computes a stable, deterministic `u64` stream item key for `(feed_url, entry_id)` clamped
/// strictly below `VIRTUAL_STREAM_SENTINEL_START`.
pub fn compute_entry_key(feed_url: &str, entry_id: &str) -> u64 {
    let mut hasher = Sha256::new();
    hasher.update(feed_url.as_bytes());
    hasher.update([0u8]);
    hasher.update(entry_id.as_bytes());
    let digest = hasher.finalize();
    let mut raw_bytes = [0u8; 8];
    raw_bytes.copy_from_slice(&digest[..8]);
    clamp_stream_item_key(u64::from_be_bytes(raw_bytes))
}

/// Cached feed metadata persisted in SQLite `feeds` table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RssFeed {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub site_url: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub last_fetched_ts: Option<i64>,
    #[serde(default)]
    pub is_archived: bool,
    #[serde(default)]
    pub is_full_media: bool,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
}

/// Single parsed RSS / Atom / JSON Feed entry persisted in SQLite `entries` table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RssEntry {
    pub key: u64,
    pub feed_url: String,
    pub entry_id: String,
    pub title: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub published_ts: Option<i64>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub content_text: String,
    #[serde(default)]
    pub media_url: Option<String>,
    #[serde(default)]
    pub is_read: bool,
}

impl RssEntry {
    /// Returns the best available body text (`content_text` if non-empty, else `summary`).
    pub fn body_text(&self) -> &str {
        if !self.content_text.trim().is_empty() {
            &self.content_text
        } else {
            &self.summary
        }
    }
}

/// User subscription entry persisted in SQLite `subscriptions` table and exported via OPML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedSubscription {
    pub feed_url: String,
    pub title: String,
    #[serde(default)]
    pub site_url: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub last_fetched_ts: Option<i64>,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
}

fn default_max_card_width() -> u32 {
    DEFAULT_RSS_MAX_CARD_WIDTH_PX
}

fn default_auto_refresh_minutes() -> u32 {
    DEFAULT_RSS_AUTO_REFRESH_MINUTES
}

fn default_request_min_interval_ms() -> u64 {
    DEFAULT_RSS_REQUEST_MIN_INTERVAL_MS
}

fn default_rolling_max_age_days() -> u32 {
    DEFAULT_ROLLING_MAX_AGE_DAYS
}

fn default_rolling_max_mb() -> u32 {
    DEFAULT_ROLLING_MAX_SIZE_MIB
}

/// Persisted settings for `RssPlugin` (`<config_dir>/plugins/rss.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RssSettings {
    pub storage_directory: Option<PathBuf>,
    pub card_width_mode: CardWidthMode,
    #[serde(default = "default_max_card_width")]
    pub max_card_width: u32,
    pub show_unread_only_default: bool,
    #[serde(default = "default_auto_refresh_minutes")]
    pub auto_refresh_minutes: u32,
    #[serde(default = "default_request_min_interval_ms")]
    pub request_min_interval_ms: u64,
    pub retention_policy: RetentionPolicy,
    #[serde(default = "default_rolling_max_age_days")]
    pub rolling_cache_max_age_days: u32,
    #[serde(default = "default_rolling_max_mb")]
    pub rolling_cache_max_mb: u32,
    pub archive_override: PluginArchiveOverride,
    pub card_layout_override: scry_core::PluginCardLayoutOverride,
    pub user_agent: Option<String>,
}

impl Default for RssSettings {
    fn default() -> Self {
        Self {
            storage_directory: None,
            card_width_mode: CardWidthMode::Tight,
            max_card_width: DEFAULT_RSS_MAX_CARD_WIDTH_PX,
            show_unread_only_default: false,
            auto_refresh_minutes: DEFAULT_RSS_AUTO_REFRESH_MINUTES,
            request_min_interval_ms: DEFAULT_RSS_REQUEST_MIN_INTERVAL_MS,
            retention_policy: RetentionPolicy::default(),
            rolling_cache_max_age_days: DEFAULT_ROLLING_MAX_AGE_DAYS,
            rolling_cache_max_mb: DEFAULT_ROLLING_MAX_SIZE_MIB,
            archive_override: PluginArchiveOverride::default(),
            card_layout_override: scry_core::PluginCardLayoutOverride::inherited(),
            user_agent: None,
        }
    }
}

impl RssSettings {
    pub fn effective_card_layout(
        &self,
        global: scry_core::CardLayoutSettings,
    ) -> scry_core::CardLayoutSettings {
        self.card_layout_override.resolve(global)
    }

    pub fn sync_effective_card_layout(&mut self, global: scry_core::CardLayoutSettings) {
        let eff = self.effective_card_layout(global);
        self.card_width_mode = eff.card_width_mode;
        self.max_card_width = eff.max_card_width;
    }

    pub fn effective_user_agent(&self, shell_ua: Option<&str>) -> String {
        if let Some(ref custom) = self.user_agent {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        if let Some(ua) = shell_ua {
            let trimmed = ua.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        DEFAULT_RSS_USER_AGENT.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_route_short_protocols_and_subscriptions() {
        assert_eq!(
            RssRoute::parse_route("rss://subscriptions"),
            Some(RssRoute::Subscriptions)
        );
        assert_eq!(
            RssRoute::parse_route("rss:subscriptions"),
            Some(RssRoute::Subscriptions)
        );
        assert_eq!(
            RssRoute::parse_route("rss:https://blog.rust-lang.org/feed.xml"),
            Some(RssRoute::Feed {
                url: "https://blog.rust-lang.org/feed.xml".to_string()
            })
        );
        assert_eq!(
            RssRoute::parse_route("feed:https://example.com/atom.xml"),
            Some(RssRoute::Feed {
                url: "https://example.com/atom.xml".to_string()
            })
        );
        assert_eq!(
            RssRoute::parse_route("rss:example.com/blog"),
            Some(RssRoute::Feed {
                url: "https://example.com/blog".to_string()
            })
        );
    }

    #[test]
    fn test_parse_route_direct_feed_urls_and_rejects_normal_web_urls() {
        for url in [
            "https://example.com/posts.rss",
            "https://example.com/posts.atom",
            "https://example.com/index.xml",
            "https://example.com/feed",
            "https://example.com/feed/",
            "https://example.com/rss",
            "https://example.com/rss/",
            "https://example.com/atom",
            "https://example.com/atom/",
            "https://example.com/feed.json",
        ] {
            let parsed = RssRoute::parse_route(url);
            assert!(
                matches!(parsed, Some(RssRoute::Feed { .. })),
                "expected feed route for {url}, got {parsed:?}"
            );
        }

        assert_eq!(RssRoute::parse_route("https://example.com/"), None);
        assert_eq!(RssRoute::parse_route("https://example.com/about"), None);
        assert_eq!(RssRoute::parse_route("https://boards.4chan.org/g/"), None);
        assert_eq!(RssRoute::parse_route("https://www.reddit.com/r/rust/"), None);
    }

    #[test]
    fn test_route_canonical_round_trip() {
        let routes = [
            RssRoute::Subscriptions,
            RssRoute::Feed {
                url: "https://blog.rust-lang.org/feed.xml".to_string(),
            },
            RssRoute::Article {
                feed_url: "https://blog.rust-lang.org/feed.xml".to_string(),
                entry_id: "urn:uuid:1234-5678?foo=bar&baz=1".to_string(),
            },
        ];
        for route in routes {
            let uri = route.canonical_url();
            assert_eq!(RssRoute::parse_route(&uri), Some(route));
        }
    }

    #[test]
    fn test_compute_entry_key_is_deterministic_and_below_sentinel() {
        let k1 = compute_entry_key("https://a.test/feed.xml", "post-1");
        let k2 = compute_entry_key("https://a.test/feed.xml", "post-1");
        let k3 = compute_entry_key("https://a.test/feed.xml", "post-2");
        assert_eq!(k1, k2);
        assert_ne!(k1, k3);
        assert!(k1 < scry_core::VIRTUAL_STREAM_SENTINEL_START);
    }

    #[test]
    fn test_rss_settings_default_and_empty_json_deserialization() {
        let parsed: RssSettings = serde_json::from_str("{}").expect("empty json");
        assert_eq!(parsed, RssSettings::default());
        assert_eq!(parsed.max_card_width, DEFAULT_RSS_MAX_CARD_WIDTH_PX);
        assert_eq!(parsed.auto_refresh_minutes, DEFAULT_RSS_AUTO_REFRESH_MINUTES);
        assert_eq!(
            parsed.request_min_interval_ms,
            DEFAULT_RSS_REQUEST_MIN_INTERVAL_MS
        );
    }
}
