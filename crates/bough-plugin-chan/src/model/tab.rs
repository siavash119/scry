use serde::{Deserialize, Serialize};

use crate::model::api::endpoint::{ChanSite, SiteId, SiteRegistry};

pub use bough_core::{
     MAX_CLOSED_TABS, MAX_CLOSED_WINDOWS, MAX_ROUTE_HISTORY, NavAction, NavOutcome, RouteHistory,
    RouteHistoryEntry, RouteMeta, ShellTabKind, TabBadge, TabId, sanitize_tab_title,
};

/// Imageboard-specific route variants hosted inside [`bough_core::ShellTabKind::View`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChanRoute {
    Board {
        board_code: String,
        page: u32,
        site: String,
    },
    Thread {
        board_code: String,
        thread_no: u64,
        title: String,
        site: String,
    },
    Catalog {
        board_code: String,
        site: String,
    },
    Archive {
        board_code: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
    },
    Custom {
        url: String,
        title: String,
    },
}

impl ChanRoute {
    /// Returns the normalized [`SiteId`] for board/catalog/thread routes (or explicit site-filtered `Archive` routes).
    pub fn effective_site_id(&self) -> Option<SiteId> {
        let raw = match self {
            Self::Board { site, .. } | Self::Thread { site, .. } | Self::Catalog { site, .. } => {
                site.trim()
            }
            Self::Archive { site: Some(s), .. } if !s.trim().is_empty() => s.trim(),
            Self::Archive { .. } | Self::Custom { .. } => return None,
        };
        if raw.is_empty()
            || matches!(
                raw.to_ascii_lowercase().as_str(),
                "4chan" | "4channel" | "4chan.org"
            )
        {
            Some(SiteId::four_chan())
        } else if matches!(
            raw.to_ascii_lowercase().as_str(),
            "8chan" | "8chan.moe" | "8chan.se" | "8chan.cc"
        ) {
            Some(SiteId::eight_chan_moe())
        } else {
            SiteId::parse(raw).or_else(|| SiteId::slugify(raw))
        }
    }

    /// Formats the canonical site-qualified URI for this route using `registry` to resolve custom [`ChanSite`] origins.
    pub fn canonical_uri_with_registry(&self, registry: &SiteRegistry) -> Option<String> {
        match self {
            Self::Board {
                board_code,
                page,
                site,
            } => {
                let chan_site = registry.site_for_route_str(site);
                Some(chan_site.canonical_board_uri(board_code, *page))
            }
            Self::Thread {
                board_code,
                thread_no,
                site,
                ..
            } => {
                let chan_site = registry.site_for_route_str(site);
                Some(chan_site.canonical_thread_uri(board_code, *thread_no, None))
            }
            Self::Catalog { board_code, site } => {
                let chan_site = registry.site_for_route_str(site);
                Some(chan_site.canonical_catalog_uri(board_code))
            }
            Self::Archive {
                board_code: Some(b),
                site: Some(s),
            } if !s.trim().is_empty() => Some(format!("{}:/{}/archive", s.trim(), b)),
            Self::Archive {
                board_code: None,
                site: Some(s),
            } if !s.trim().is_empty() => Some(format!("{}:archive", s.trim())),
            Self::Archive {
                board_code: Some(b),
                ..
            } => Some(format!("/{}/archive", b)),
            Self::Archive {
                board_code: None, ..
            } => Some("archive".to_string()),
            Self::Custom { url, .. } => Some(url.clone()),
        }
    }
}

fn builtin_or_shorthand_site_for_route(site: &str) -> Option<ChanSite> {
    let trimmed = site.trim();
    if trimmed.is_empty()
        || matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "4chan" | "4channel" | "4chan.org"
        )
    {
        Some(ChanSite::four_chan())
    } else if matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "8chan" | "8chan.moe" | "8chan.se" | "8chan.cc"
    ) {
        Some(ChanSite::eight_chan_moe())
    } else {
        None
    }
}

impl RouteMeta for ChanRoute {
    fn canonical_uri(&self) -> Option<String> {
        match self {
            Self::Board {
                board_code,
                page,
                site,
            } => {
                if let Some(chan_site) = builtin_or_shorthand_site_for_route(site) {
                    Some(chan_site.canonical_board_uri(board_code, *page))
                } else {
                    let s = site.trim();
                    if *page <= 1 {
                        Some(format!("{s}:/{board_code}/"))
                    } else {
                        Some(format!("{s}:/{board_code}/{page}"))
                    }
                }
            }
            Self::Thread {
                board_code,
                thread_no,
                site,
                ..
            } => {
                if let Some(chan_site) = builtin_or_shorthand_site_for_route(site) {
                    Some(chan_site.canonical_thread_uri(board_code, *thread_no, None))
                } else {
                    Some(format!("{}:/{}/thread/{}", site.trim(), board_code, thread_no))
                }
            }
            Self::Catalog { board_code, site } => {
                if let Some(chan_site) = builtin_or_shorthand_site_for_route(site) {
                    Some(chan_site.canonical_catalog_uri(board_code))
                } else {
                    Some(format!("{}:/{}/catalog", site.trim(), board_code))
                }
            }
            Self::Archive {
                board_code: Some(b),
                site: Some(s),
            } if !s.trim().is_empty() => Some(format!("{}:/{}/archive", s.trim(), b)),
            Self::Archive {
                board_code: None,
                site: Some(s),
            } if !s.trim().is_empty() => Some(format!("{}:archive", s.trim())),
            Self::Archive {
                board_code: Some(b),
                ..
            } => Some(format!("/{}/archive", b)),
            Self::Archive {
                board_code: None, ..
            } => Some("archive".to_string()),
            Self::Custom { url, .. } => Some(url.clone()),
        }
    }

    fn default_title(&self) -> String {
        match self {
            Self::Board { board_code, .. } => format!("/{}/ - Board", board_code),
            Self::Thread {
                board_code,
                thread_no,
                title,
                ..
            } => {
                if title.trim().is_empty() {
                    format!("/{}/ - #{}", board_code, thread_no)
                } else {
                    format!("/{}/ - {} (#{})", board_code, title, thread_no)
                }
            }
            Self::Catalog { board_code, .. } => format!("/{}/ - Catalog", board_code),
            Self::Archive {
                board_code: Some(b),
                site: Some(s),
            } if !s.trim().is_empty() => format!("[{}] /{}/ - Archive", s.trim(), b),
            Self::Archive {
                board_code: None,
                site: Some(s),
            } if !s.trim().is_empty() => format!("[{}] Local Archive", s.trim()),
            Self::Archive {
                board_code: Some(b),
                ..
            } => format!("/{}/ - Archive", b),
            Self::Archive {
                board_code: None, ..
            } => "Local Archive".to_string(),
            Self::Custom { url, title } => {
                if title.trim().is_empty() {
                    url.clone()
                } else {
                    title.clone()
                }
            }
        }
    }

    fn default_icon(&self) -> &'static str {
        match self {
            Self::Board { .. } => "📌",
            Self::Thread { .. } => "💬",
            Self::Catalog { .. } => "📋",
            Self::Archive { .. } => "💾",
            Self::Custom { .. } => "🌐",
        }
    }

    fn display_type(&self) -> &'static str {
        match self {
            Self::Board { .. } => "Board",
            Self::Thread { .. } => "Thread",
            Self::Catalog { .. } => "Catalog",
            Self::Archive { .. } => "Archive",
            Self::Custom { .. } => "Custom",
        }
    }
}

pub type TabKind = ShellTabKind<ChanRoute>;
pub type TabNode = bough_core::TabNode<ChanRoute>;
pub type FlatTabItem = bough_core::FlatTabItem<ChanRoute>;
pub type TabSubtree = bough_core::TabSubtree<ChanRoute>;
pub type ClosedTabEntry = bough_core::ClosedTabEntry<ChanRoute>;
pub type WindowTreeSnapshot = bough_core::WindowTreeSnapshot<ChanRoute>;
pub type ClosedWindowEntry = bough_core::ClosedWindowEntry<ChanRoute>;
pub type TabTree = bough_core::TabTree<ChanRoute>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildThreadInfo {
    pub tab_id: TabId,
    pub board_code: String,
    pub thread_no: u64,
    pub title: String,
    pub site: String,
    #[serde(default)]
    pub is_private: bool,
}

/// Convenience constructors on [`TabKind`] (`ShellTabKind<ChanRoute>`).
pub trait ChanTabKindExt {
    fn board(board_code: impl Into<String>, site: impl Into<String>) -> Self;
    fn board_page(board_code: impl Into<String>, page: u32, site: impl Into<String>) -> Self;
    fn thread(
        board_code: impl Into<String>,
        thread_no: u64,
        title: impl Into<String>,
        site: impl Into<String>,
    ) -> Self;
    fn catalog(board_code: impl Into<String>, site: impl Into<String>) -> Self;
    fn archive(board_code: Option<String>) -> Self;
    fn archive_for_site(site: Option<String>, board_code: Option<String>) -> Self;
    fn custom(url: impl Into<String>, title: impl Into<String>) -> Self;
}

impl ChanTabKindExt for TabKind {
    fn board(board_code: impl Into<String>, site: impl Into<String>) -> Self {
        Self::View(ChanRoute::Board {
            board_code: board_code.into(),
            page: 1,
            site: site.into(),
        })
    }

    fn board_page(board_code: impl Into<String>, page: u32, site: impl Into<String>) -> Self {
        Self::View(ChanRoute::Board {
            board_code: board_code.into(),
            page,
            site: site.into(),
        })
    }

    fn thread(
        board_code: impl Into<String>,
        thread_no: u64,
        title: impl Into<String>,
        site: impl Into<String>,
    ) -> Self {
        Self::View(ChanRoute::Thread {
            board_code: board_code.into(),
            thread_no,
            title: title.into(),
            site: site.into(),
        })
    }

    fn catalog(board_code: impl Into<String>, site: impl Into<String>) -> Self {
        Self::View(ChanRoute::Catalog {
            board_code: board_code.into(),
            site: site.into(),
        })
    }

    fn archive(board_code: Option<String>) -> Self {
        Self::View(ChanRoute::Archive {
            board_code,
            site: None,
        })
    }

    fn archive_for_site(site: Option<String>, board_code: Option<String>) -> Self {
        Self::View(ChanRoute::Archive { board_code, site })
    }

    fn custom(url: impl Into<String>, title: impl Into<String>) -> Self {
        Self::View(ChanRoute::Custom {
            url: url.into(),
            title: title.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chan_route_meta_and_tab_kind_constructors() {
        let board = TabKind::board("g", "4chan");
        assert_eq!(
            board.canonical_uri().as_deref(),
            Some("https://boards.4chan.org/g/")
        );
        assert_eq!(
            board.as_view().map(RouteMeta::default_title).as_deref(),
            Some("/g/ - Board")
        );
        assert_eq!(board.default_icon(), "📌");

        let board_p2 = TabKind::board_page("g", 2, "4chan");
        assert_eq!(
            board_p2.canonical_uri().as_deref(),
            Some("https://boards.4chan.org/g/2")
        );

        let catalog = TabKind::catalog("g", "4chan");
        assert_eq!(
            catalog.canonical_uri().as_deref(),
            Some("https://boards.4chan.org/g/catalog")
        );
        assert_eq!(
            catalog.as_view().map(RouteMeta::default_title).as_deref(),
            Some("/g/ - Catalog")
        );
        assert_eq!(catalog.default_icon(), "📋");

        let thread = TabKind::thread("g", 12345, "VCG", "4chan");
        assert_eq!(
            thread.canonical_uri().as_deref(),
            Some("https://boards.4chan.org/g/thread/12345")
        );
        assert_eq!(
            thread.as_view().map(RouteMeta::default_title).as_deref(),
            Some("/g/ - VCG (#12345)")
        );
        assert_eq!(thread.default_icon(), "💬");

        let moe_catalog = TabKind::catalog("v", "8chan.moe");
        assert_eq!(
            moe_catalog.canonical_uri().as_deref(),
            Some("https://8chan.moe/v/catalog.html")
        );
        let moe_thread = TabKind::thread("v", 123, "Vidya", "8chan.moe");
        assert_eq!(
            moe_thread.canonical_uri().as_deref(),
            Some("https://8chan.moe/v/res/123.html")
        );

        let archive_all = TabKind::archive(None);
        assert_eq!(archive_all.canonical_uri().as_deref(), Some("archive"));
        assert_eq!(
            archive_all
                .as_view()
                .map(RouteMeta::default_title)
                .as_deref(),
            Some("Local Archive")
        );

        let archive_g = TabKind::archive(Some("g".to_string()));
        assert_eq!(archive_g.canonical_uri().as_deref(), Some("/g/archive"));
        assert_eq!(
            archive_g.as_view().map(RouteMeta::default_title).as_deref(),
            Some("/g/ - Archive")
        );
    }
}
