//! Configurable [`ForumSite`] registry and engine metadata.

use serde::{Deserialize, Serialize};
use url::Url;

/// Supported forum software engines behind the [`crate::engine::ForumEngine`] trait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ForumEngineKind {
    #[default]
    XenForo2,
}

impl ForumEngineKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::XenForo2 => "XenForo 2.x",
        }
    }
}

/// Optional custom route path prefixes for a [`ForumSite`] (e.g. XDA Forums uses `f` / `t` / `m`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct ForumRoutePrefixes {
    pub subforum: String,
    pub thread: String,
    pub member: String,
    pub whats_new: String,
}

impl Default for ForumRoutePrefixes {
    fn default() -> Self {
        Self {
            subforum: "forums".to_string(),
            thread: "threads".to_string(),
            member: "members".to_string(),
            whats_new: "whats-new/posts".to_string(),
        }
    }
}

impl ForumRoutePrefixes {
    pub fn short_xenforo() -> Self {
        Self {
            subforum: "f".to_string(),
            thread: "t".to_string(),
            member: "m".to_string(),
            whats_new: "whats-new/posts".to_string(),
        }
    }
}

/// A registered forum site claimed by `ForumPlugin`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct ForumSite {
    pub site_id: String,
    pub name: String,
    /// Canonical base URL without trailing slash (e.g. `https://vi-control.net/community`).
    pub base_url: String,
    pub engine: ForumEngineKind,
    /// XenForo cookie prefix (usually `"xf_"`).
    pub cookie_prefix: String,
    pub route_prefixes: ForumRoutePrefixes,
    pub enabled: bool,
    pub is_builtin: bool,
}

impl Default for ForumSite {
    fn default() -> Self {
        Self {
            site_id: String::new(),
            name: String::new(),
            base_url: String::new(),
            engine: ForumEngineKind::XenForo2,
            cookie_prefix: "xf_".to_string(),
            route_prefixes: ForumRoutePrefixes::default(),
            enabled: true,
            is_builtin: false,
        }
    }
}

/// Normalizes a hostname by lowercasing and stripping a leading `"www."` for apex/www matching.
pub fn normalize_host(host: &str) -> String {
    let lower = host.trim().to_ascii_lowercase();
    lower.strip_prefix("www.").unwrap_or(&lower).to_string()
}

/// Normalizes a site base URL by trimming trailing slashes.
pub fn normalize_base_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

/// Builds a deterministic, URL-safe `site_id` from a base URL (e.g. `vi-control.net/community` → `vi-control-net-community`).
pub fn derive_site_id(base_url: &str) -> String {
    let Ok(parsed) = Url::parse(base_url) else {
        return "custom-forum".to_string();
    };
    let host = parsed.host_str().map(normalize_host).unwrap_or_default();
    let path = parsed.path().trim_matches('/');
    let mut raw = if path.is_empty() {
        host
    } else {
        format!("{host}-{path}")
    };
    raw = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let collapsed: String = raw
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if collapsed.is_empty() {
        "custom-forum".to_string()
    } else {
        collapsed
    }
}

impl ForumSite {
    pub fn canonical_base(&self) -> String {
        normalize_base_url(&self.base_url)
    }

    pub fn host_normalized(&self) -> Option<String> {
        Url::parse(&self.base_url)
            .ok()
            .and_then(|u| u.host_str().map(normalize_host))
    }

    pub fn cookie_domain(&self) -> Option<String> {
        self.host_normalized()
    }

    /// Returns the base path without trailing slash (e.g. `"/community"` or `""`).
    pub fn base_path(&self) -> String {
        Url::parse(&self.base_url)
            .ok()
            .map(|u| u.path().trim_end_matches('/').to_string())
            .unwrap_or_default()
    }

    /// Checks whether `url` belongs to this site (matching normalized host and base path prefix).
    pub fn matches_url(&self, url: &Url) -> bool {
        if !self.enabled {
            return false;
        }
        let Some(site_host) = self.host_normalized() else {
            return false;
        };
        let Some(url_host) = url.host_str().map(normalize_host) else {
            return false;
        };
        if site_host != url_host {
            return false;
        }
        let base_path = self.base_path();
        if base_path.is_empty() {
            return true;
        }
        let p = url.path();
        p == base_path || p.starts_with(&format!("{base_path}/"))
    }

    /// Strips this site's `base_path` from `url.path()` and returns the relative path segments.
    pub fn relative_path<'a>(&self, path: &'a str) -> Option<&'a str> {
        let base_path = self.base_path();
        if base_path.is_empty() {
            return Some(path.trim_start_matches('/'));
        }
        if path == base_path {
            return Some("");
        }
        let prefix = format!("{base_path}/");
        path.strip_prefix(&prefix)
    }

    pub fn site_index_url(&self) -> String {
        format!("{}/", self.canonical_base())
    }

    pub fn whats_new_url(&self, page: u32) -> String {
        let seg = self.route_prefixes.whats_new.trim_matches('/');
        if page <= 1 {
            format!("{}/{seg}/", self.canonical_base())
        } else {
            format!("{}/{seg}/?page={page}", self.canonical_base())
        }
    }

    pub fn subforum_url(&self, slug: &str, id: Option<u64>, page: u32) -> String {
        let seg = self.route_prefixes.subforum.trim_matches('/');
        let slug_part = match id {
            Some(num) if !slug.is_empty() => format!("{slug}.{num}"),
            Some(num) => num.to_string(),
            None => slug.to_string(),
        };
        if page <= 1 {
            format!("{}/{seg}/{slug_part}/", self.canonical_base())
        } else {
            format!("{}/{seg}/{slug_part}/page-{page}", self.canonical_base())
        }
    }

    pub fn thread_url(&self, slug: &str, id: u64, page: u32, focus_post_id: Option<u64>) -> String {
        let seg = self.route_prefixes.thread.trim_matches('/');
        let slug_part = if slug.is_empty() {
            id.to_string()
        } else {
            format!("{slug}.{id}")
        };
        let mut out = if page <= 1 {
            format!("{}/{seg}/{slug_part}/", self.canonical_base())
        } else {
            format!("{}/{seg}/{slug_part}/page-{page}", self.canonical_base())
        };
        if let Some(pid) = focus_post_id {
            out.push_str(&format!("#post-{pid}"));
        }
        out
    }

    pub fn member_url(&self, slug: &str, id: u64) -> String {
        let seg = self.route_prefixes.member.trim_matches('/');
        let slug_part = if slug.is_empty() {
            id.to_string()
        } else {
            format!("{slug}.{id}")
        };
        format!("{}/{seg}/{slug_part}/", self.canonical_base())
    }

    /// Resolves a potentially relative `href` or `src` from this site's HTML to an absolute
    /// `http://` or `https://` URL, rejecting non-HTTP schemes (`javascript:`, `file:`, `data:`,
    /// `smb:`, `scry:`, etc.).
    pub fn resolve_href(&self, href: &str) -> Option<String> {
        let trimmed = href.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return None;
        }
        let base = Url::parse(&format!("{}/", self.canonical_base())).ok()?;
        let joined = base.join(trimmed).ok()?;
        if !matches!(joined.scheme(), "http" | "https") {
            return None;
        }
        Some(joined.to_string())
    }
}

/// Registry of built-in and user-configured [`ForumSite`]s.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumSiteRegistry {
    pub sites: Vec<ForumSite>,
}

impl Default for ForumSiteRegistry {
    fn default() -> Self {
        Self {
            sites: Self::builtin_presets(),
        }
    }
}

impl ForumSiteRegistry {
    pub fn builtin_presets() -> Vec<ForumSite> {
        vec![
            ForumSite {
                site_id: "vi-control".to_string(),
                name: "VI-Control".to_string(),
                base_url: "https://vi-control.net/community".to_string(),
                engine: ForumEngineKind::XenForo2,
                cookie_prefix: "xf_".to_string(),
                route_prefixes: ForumRoutePrefixes::default(),
                enabled: true,
                is_builtin: true,
            },
            ForumSite {
                site_id: "xdaforums".to_string(),
                name: "XDA Forums".to_string(),
                base_url: "https://xdaforums.com".to_string(),
                engine: ForumEngineKind::XenForo2,
                cookie_prefix: "xf_".to_string(),
                route_prefixes: ForumRoutePrefixes::short_xenforo(),
                enabled: true,
                is_builtin: true,
            },
            ForumSite {
                site_id: "ignboards".to_string(),
                name: "IGN Boards".to_string(),
                base_url: "https://www.ignboards.com".to_string(),
                engine: ForumEngineKind::XenForo2,
                cookie_prefix: "xf_".to_string(),
                route_prefixes: ForumRoutePrefixes::default(),
                enabled: true,
                is_builtin: true,
            },
        ]
    }

    /// Ensures any newly added built-in presets exist in a deserialized registry without
    /// clobbering user customizations.
    pub fn ensure_builtins(&mut self) {
        for preset in Self::builtin_presets() {
            if !self.sites.iter().any(|s| s.site_id == preset.site_id) {
                self.sites.push(preset);
            }
        }
    }

    pub fn by_id(&self, site_id: &str) -> Option<&ForumSite> {
        self.sites.iter().find(|s| s.site_id == site_id)
    }

    pub fn by_id_mut(&mut self, site_id: &str) -> Option<&mut ForumSite> {
        self.sites.iter_mut().find(|s| s.site_id == site_id)
    }

    pub fn match_url(&self, url: &Url) -> Option<&ForumSite> {
        // Prefer longest base_path match so subpath sites beat root-path sites on the same host.
        self.sites
            .iter()
            .filter(|s| s.matches_url(url))
            .max_by_key(|s| s.base_path().len())
    }

    pub fn add_custom_site(
        &mut self,
        name: String,
        base_url: String,
        cookie_prefix: String,
    ) -> Result<ForumSite, String> {
        let normalized = normalize_base_url(&base_url);
        let parsed = Url::parse(&normalized)
            .map_err(|e| format!("Invalid forum URL '{base_url}': {e}"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err("Forum base URL must use http:// or https:// with a valid host".to_string());
        }
        let site_id = derive_site_id(&normalized);
        if self.sites.iter().any(|s| s.site_id == site_id) {
            return Err(format!("A forum site with id '{site_id}' is already registered"));
        }
        let display_name = if name.trim().is_empty() {
            parsed
                .host_str()
                .map(normalize_host)
                .unwrap_or_else(|| site_id.clone())
        } else {
            name.trim().to_string()
        };
        let prefix = if cookie_prefix.trim().is_empty() {
            "xf_".to_string()
        } else {
            cookie_prefix.trim().to_string()
        };
        let site = ForumSite {
            site_id,
            name: display_name,
            base_url: normalized,
            engine: ForumEngineKind::XenForo2,
            cookie_prefix: prefix,
            route_prefixes: ForumRoutePrefixes::default(),
            enabled: true,
            is_builtin: false,
        };
        self.sites.push(site.clone());
        Ok(site)
    }

    pub fn remove_custom_site(&mut self, site_id: &str) -> bool {
        let before = self.sites.len();
        self.sites.retain(|s| s.site_id != site_id || s.is_builtin);
        self.sites.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_href_requires_http_or_https_scheme() {
        let site = ForumSiteRegistry::builtin_presets()
            .into_iter()
            .next()
            .expect("builtin forum preset");

        assert_eq!(
            site.resolve_href("/community/threads/test.1/").as_deref(),
            Some("https://vi-control.net/community/threads/test.1/")
        );
        assert_eq!(
            site.resolve_href("https://example.com/a").as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(site.resolve_href("JavaScript:alert(1)"), None);
        assert_eq!(site.resolve_href("javascript:void(0)"), None);
        assert_eq!(site.resolve_href("file:///etc/passwd"), None);
        assert_eq!(site.resolve_href("data:text/html,<script>alert(1)</script>"), None);
        assert_eq!(site.resolve_href("smb://internal/share"), None);
        assert_eq!(site.resolve_href("scry://settings"), None);
    }
}
