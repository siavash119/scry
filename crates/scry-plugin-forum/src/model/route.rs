//! URL parsing and canonical route normalization for `ForumPlugin`.

use serde::{Deserialize, Serialize};
use url::Url;

use super::site::{ForumSite, ForumSiteRegistry, derive_site_id, normalize_base_url};

/// A normalized route claimed by `ForumPlugin`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ForumRoute {
    SiteIndex {
        site_id: String,
    },
    Subforum {
        site_id: String,
        subforum_id: Option<u64>,
        slug: String,
        page: u32,
    },
    WhatsNew {
        site_id: String,
        page: u32,
    },
    Thread {
        site_id: String,
        thread_id: u64,
        slug: String,
        page: u32,
        focus_post_id: Option<u64>,
    },
    Member {
        site_id: String,
        member_id: u64,
        slug: String,
    },
    /// Unregistered `forum:<url>` route awaiting XenForo 2.x auto-detection.
    ProbeUrl {
        raw_url: String,
    },
}

impl ForumRoute {
    pub fn site_id(&self) -> Option<&str> {
        match self {
            Self::SiteIndex { site_id }
            | Self::Subforum { site_id, .. }
            | Self::WhatsNew { site_id, .. }
            | Self::Thread { site_id, .. }
            | Self::Member { site_id, .. } => Some(site_id.as_str()),
            Self::ProbeUrl { .. } => None,
        }
    }

    pub fn is_listing(&self) -> bool {
        matches!(self, Self::Subforum { .. } | Self::WhatsNew { .. })
    }

    pub fn is_thread(&self) -> bool {
        matches!(self, Self::Thread { .. })
    }

    /// Parses a URL or `forum:` shorthand against `registry`.
    pub fn parse(raw: &str, registry: &ForumSiteRegistry) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }

        // Explicit `forum:` shorthand
        if let Some(rest) = trimmed
            .strip_prefix("forum:")
            .or_else(|| trimmed.strip_prefix("FORUM:"))
        {
            let rest = rest.trim().trim_start_matches("//");
            if rest.is_empty() {
                return registry.sites.first().map(|s| Self::SiteIndex {
                    site_id: s.site_id.clone(),
                });
            }
            // Match registered site_id shorthand like `forum:vi-control` or `forum:xdaforums`
            if let Some(site) = registry
                .sites
                .iter()
                .find(|s| s.enabled && s.site_id.eq_ignore_ascii_case(rest))
            {
                return Some(Self::SiteIndex {
                    site_id: site.site_id.clone(),
                });
            }
            // Otherwise treat as a full URL (prepending https:// if scheme omitted)
            let candidate = if rest.starts_with("http://") || rest.starts_with("https://") {
                rest.to_string()
            } else {
                format!("https://{rest}")
            };
            if let Some(route) = Self::parse_http_url(&candidate, registry) {
                return Some(route);
            }
            if let Ok(parsed) = Url::parse(&candidate)
                && matches!(parsed.scheme(), "http" | "https")
                && parsed.host_str().is_some()
            {
                return Some(Self::ProbeUrl {
                    raw_url: parsed.to_string(),
                });
            }
            return None;
        }

        Self::parse_http_url(trimmed, registry)
    }

    fn parse_http_url(raw: &str, registry: &ForumSiteRegistry) -> Option<Self> {
        let parsed = Url::parse(raw).ok()?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return None;
        }
        let site = registry.match_url(&parsed)?;
        Self::parse_for_site(&parsed, site)
    }

    /// Parses `parsed` relative to a known [`ForumSite`].
    pub fn parse_for_site(parsed: &Url, site: &ForumSite) -> Option<Self> {
        let rel = site.relative_path(parsed.path())?;
        let segments: Vec<&str> = rel
            .trim_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();

        let query_page = parsed
            .query_pairs()
            .find(|(k, _)| k == "page")
            .and_then(|(_, v)| v.parse::<u32>().ok())
            .filter(|&p| p >= 1);

        let focus_post_id = parsed
            .fragment()
            .and_then(|f| f.strip_prefix("post-"))
            .and_then(|n| n.parse::<u64>().ok());

        if segments.is_empty() || (segments.len() == 1 && segments[0] == "forums") {
            return Some(Self::SiteIndex {
                site_id: site.site_id.clone(),
            });
        }

        let head = segments[0];

        // WhatsNew: /whats-new/ or /whats-new/posts/ or custom whats_new prefix
        if head == "whats-new" {
            let page = segments
                .iter()
                .find_map(|s| parse_page_segment(s))
                .or(query_page)
                .unwrap_or(1);
            return Some(Self::WhatsNew {
                site_id: site.site_id.clone(),
                page,
            });
        }

        let subforum_prefix = site.route_prefixes.subforum.trim_matches('/');
        let thread_prefix = site.route_prefixes.thread.trim_matches('/');
        let member_prefix = site.route_prefixes.member.trim_matches('/');

        // Subforum: /forums/<slug>.<id>/[page-N], /f/<slug>.<id>/[page-N], or ID-less URL Portion /forums/announcements/
        if (head == "forums" || head == "f" || head == subforum_prefix) && segments.len() >= 2 {
            if segments[1] == "-" {
                return Some(Self::SiteIndex {
                    site_id: site.site_id.clone(),
                });
            }
            let (slug, subforum_id) = match parse_slug_and_id(segments[1]) {
                Some((s, id)) => (s, Some(id)),
                None => (segments[1].to_string(), None),
            };
            let page = segments
                .get(2)
                .and_then(|s| parse_page_segment(s))
                .or(query_page)
                .unwrap_or(1);
            return Some(Self::Subforum {
                site_id: site.site_id.clone(),
                subforum_id,
                slug,
                page,
            });
        }

        // Thread: /threads/<slug>.<id>/[page-N|post-M][#post-M] or /t/<slug>.<id>/...
        if (head == "threads" || head == "t" || head == thread_prefix)
            && segments.len() >= 2
            && let Some((slug, id)) = parse_slug_and_id(segments[1])
        {
            let mut page = query_page.unwrap_or(1);
            let mut focus_post = focus_post_id;
            for seg in segments.iter().skip(2) {
                if let Some(p) = parse_page_segment(seg) {
                    page = p;
                } else if let Some(pid) = seg
                    .strip_prefix("post-")
                    .and_then(|n| n.parse::<u64>().ok())
                {
                    focus_post = Some(pid);
                }
            }
            return Some(Self::Thread {
                site_id: site.site_id.clone(),
                thread_id: id,
                slug,
                page,
                focus_post_id: focus_post,
            });
        }

        // Member: /members/<slug>.<id>/ or /m/<slug>.<id>/
        if (head == "members" || head == "m" || head == member_prefix)
            && segments.len() >= 2
            && let Some((slug, id)) = parse_slug_and_id(segments[1])
        {
            return Some(Self::Member {
                site_id: site.site_id.clone(),
                member_id: id,
                slug,
            });
        }

        // Unrecognized subpath on a registered forum site -> do not swallow non-forum URLs
        None
    }

    /// Formats the canonical URL for this route using `registry`.
    pub fn canonical_url(&self, registry: &ForumSiteRegistry) -> String {
        match self {
            Self::ProbeUrl { raw_url } => raw_url.clone(),
            Self::SiteIndex { site_id } => registry
                .by_id(site_id)
                .map(ForumSite::site_index_url)
                .unwrap_or_else(|| format!("forum:{site_id}")),
            Self::Subforum {
                site_id,
                subforum_id,
                slug,
                page,
            } => registry
                .by_id(site_id)
                .map(|s| s.subforum_url(slug, *subforum_id, *page))
                .unwrap_or_else(|| match subforum_id {
                    Some(id) => format!("forum:{site_id}/forums/{slug}.{id}/"),
                    None => format!("forum:{site_id}/forums/{slug}/"),
                }),
            Self::WhatsNew { site_id, page } => registry
                .by_id(site_id)
                .map(|s| s.whats_new_url(*page))
                .unwrap_or_else(|| format!("forum:{site_id}/whats-new/posts/")),
            Self::Thread {
                site_id,
                thread_id,
                slug,
                page,
                focus_post_id,
            } => registry
                .by_id(site_id)
                .map(|s| s.thread_url(slug, *thread_id, *page, *focus_post_id))
                .unwrap_or_else(|| format!("forum:{site_id}/threads/{slug}.{thread_id}/")),
            Self::Member {
                site_id,
                member_id,
                slug,
            } => registry
                .by_id(site_id)
                .map(|s| s.member_url(slug, *member_id))
                .unwrap_or_else(|| format!("forum:{site_id}/members/{slug}.{member_id}/")),
        }
    }

    pub fn display_title(&self, registry: &ForumSiteRegistry) -> String {
        let site_name = self
            .site_id()
            .and_then(|id| registry.by_id(id))
            .map(|s| s.name.as_str())
            .unwrap_or("Forum");
        match self {
            Self::SiteIndex { .. } => site_name.to_string(),
            Self::Subforum {
                slug, subforum_id, ..
            } => {
                if !slug.is_empty() {
                    format!("{site_name} — {}", slug.replace('-', " "))
                } else if let Some(id) = subforum_id {
                    format!("{site_name} — Forum #{id}")
                } else {
                    format!("{site_name} — Subforum")
                }
            }
            Self::WhatsNew { .. } => format!("{site_name} — What's New"),
            Self::Thread {
                slug, thread_id, ..
            } => {
                if slug.is_empty() {
                    format!("{site_name} — Thread #{thread_id}")
                } else {
                    format!("{site_name} — {}", slug.replace('-', " "))
                }
            }
            Self::Member { slug, member_id, .. } => {
                if slug.is_empty() {
                    format!("{site_name} — Member #{member_id}")
                } else {
                    format!("{site_name} — {slug}")
                }
            }
            Self::ProbeUrl { raw_url } => format!("Forum — {raw_url}"),
        }
    }

    /// Derives a candidate [`ForumSite`] from an unregistered `ProbeUrl` once XenForo 2.x is detected.
    pub fn derive_probed_site(raw_url: &str, title: Option<&str>, cookie_prefix: Option<&str>) -> Option<ForumSite> {
        let parsed = Url::parse(raw_url).ok()?;
        let scheme = parsed.scheme();
        let host = parsed.host_str()?;
        let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
        // Strip known XenForo route suffixes to recover the base path (e.g. /community)
        let path = parsed.path();
        let base_path = strip_xenforo_route_suffix(path);
        let base_url = normalize_base_url(&format!("{scheme}://{host}{port}{base_path}"));
        let site_id = derive_site_id(&base_url);
        let name = title
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| host.to_string());
        Some(ForumSite {
            site_id,
            name,
            base_url,
            engine: super::site::ForumEngineKind::XenForo2,
            cookie_prefix: cookie_prefix
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .unwrap_or("xf_")
                .to_string(),
            route_prefixes: super::site::ForumRoutePrefixes::default(),
            enabled: true,
            is_builtin: false,
        })
    }
}

fn strip_xenforo_route_suffix(path: &str) -> String {
    let segs: Vec<&str> = path.trim_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    let mut keep = Vec::new();
    for seg in segs {
        if matches!(
            seg,
            "forums" | "f" | "threads" | "t" | "members" | "m" | "whats-new" | "posts"
        ) {
            break;
        }
        keep.push(seg);
    }
    if keep.is_empty() {
        String::new()
    } else {
        format!("/{}", keep.join("/"))
    }
}

/// Parses XenForo `<slug>.<id>` or bare `<id>` path segments.
pub fn parse_slug_and_id(seg: &str) -> Option<(String, u64)> {
    let seg = seg.trim();
    if seg.is_empty() {
        return None;
    }
    if let Ok(id) = seg.parse::<u64>() {
        return Some((String::new(), id));
    }
    let (slug, id_str) = seg.rsplit_once('.')?;
    let id = id_str.parse::<u64>().ok()?;
    Some((slug.to_string(), id))
}

fn parse_page_segment(seg: &str) -> Option<u32> {
    seg.strip_prefix("page-")
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|&p| p >= 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vi_control_xda_ign_and_shorthand_routes() {
        let reg = ForumSiteRegistry::default();

        // VI-Control (subpath /community, standard /forums/ & /threads/)
        assert_eq!(
            ForumRoute::parse("https://vi-control.net/community/", &reg),
            Some(ForumRoute::SiteIndex {
                site_id: "vi-control".into()
            })
        );
        assert_eq!(
            ForumRoute::parse(
                "https://vi-control.net/community/forums/sample-talk.32/page-3",
                &reg
            ),
            Some(ForumRoute::Subforum {
                site_id: "vi-control".into(),
                subforum_id: Some(32),
                slug: "sample-talk".into(),
                page: 3,
            })
        );
        assert_eq!(
            ForumRoute::parse(
                "https://vi-control.net/community/forums/announcements/",
                &reg
            ),
            Some(ForumRoute::Subforum {
                site_id: "vi-control".into(),
                subforum_id: None,
                slug: "announcements".into(),
                page: 1,
            })
        );
        assert_eq!(
            ForumRoute::parse(
                "https://vi-control.net/community/threads/the-unfinished-christmas-sale.177502/post-5948650",
                &reg
            ),
            Some(ForumRoute::Thread {
                site_id: "vi-control".into(),
                thread_id: 177502,
                slug: "the-unfinished-christmas-sale".into(),
                page: 1,
                focus_post_id: Some(5948650),
            })
        );
        assert_eq!(
            ForumRoute::parse(
                "https://vi-control.net/community/threads/the-unfinished-christmas-sale.177502/page-2#post-5948650",
                &reg
            ),
            Some(ForumRoute::Thread {
                site_id: "vi-control".into(),
                thread_id: 177502,
                slug: "the-unfinished-christmas-sale".into(),
                page: 2,
                focus_post_id: Some(5948650),
            })
        );

        // XDA Forums (root /, short route-filter /f/ & /t/ & /m/)
        assert_eq!(
            ForumRoute::parse("https://xdaforums.com/f/general-discussion.256/", &reg),
            Some(ForumRoute::Subforum {
                site_id: "xdaforums".into(),
                subforum_id: Some(256),
                slug: "general-discussion".into(),
                page: 1,
            })
        );
        assert_eq!(
            ForumRoute::parse("https://www.xdaforums.com/t/pixel-root-guide.4600001/page-5#post-89001", &reg),
            Some(ForumRoute::Thread {
                site_id: "xdaforums".into(),
                thread_id: 4600001,
                slug: "pixel-root-guide".into(),
                page: 5,
                focus_post_id: Some(89001),
            })
        );

        // IGN Boards (www. ↔ apex normalization)
        assert_eq!(
            ForumRoute::parse("https://ignboards.com/whats-new/posts/?page=2", &reg),
            Some(ForumRoute::WhatsNew {
                site_id: "ignboards".into(),
                page: 2,
            })
        );

        // Shorthand & ProbeUrl
        assert_eq!(
            ForumRoute::parse("forum:vi-control", &reg),
            Some(ForumRoute::SiteIndex {
                site_id: "vi-control".into()
            })
        );
        assert!(matches!(
            ForumRoute::parse("forum:https://custom-xf.example.org/forums/general.5/", &reg),
            Some(ForumRoute::ProbeUrl { .. })
        ));
    }
}
