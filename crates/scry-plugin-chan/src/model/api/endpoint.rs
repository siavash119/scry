use std::borrow::Borrow;
use std::fmt;
use std::sync::{Arc, LazyLock};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::external_archive::{
    ExternalArchiveProvider, default_external_archive_providers, extract_domain_from_url,
};
use super::post::encode_archive_subpost_key;

/// Canonical built-in [`SiteId`] string for 4chan (`"4chan"`).
pub const FOUR_CHAN_SITE_ID: &str = "4chan";
/// Canonical built-in [`SiteId`] string for `8chan.moe` (`"8chan.moe"`).
pub const EIGHT_CHAN_MOE_SITE_ID: &str = "8chan.moe";
/// Canonical built-in [`SiteId`] string for Umi Galaxy (`"umigalaxy.com"`).
pub const UMI_GALAXY_SITE_ID: &str = "umigalaxy.com";

/// Validates an external archive CDN media or thumbnail URL (`http`/`https` only, no userinfo,
/// and no literal loopback/private/link-local/metadata hosts unless `allow_loopback` is `true`
/// and the URL targets loopback).
pub fn validate_external_archive_media_url(raw: &str, allow_loopback: bool) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    let candidate = if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        trimmed.to_string()
    };
    let parsed = reqwest::Url::parse(&candidate).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host_str()?;
    if scry_plugin_sdk::http::is_non_public_host_literal(host)
        && !(allow_loopback && scry_plugin_sdk::http::is_loopback_url(parsed.as_str()))
    {
        return None;
    }
    Some(parsed.to_string())
}

/// Validated, lowercase, filesystem- and URI-safe identifier for a registered [`ChanSite`]
/// (e.g. `"4chan"`, `"8chan.moe"`, `"lain-lynx"`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SiteId(Arc<str>);

impl Default for SiteId {
    fn default() -> Self {
        Self::four_chan()
    }
}

impl SiteId {
    pub fn four_chan() -> Self {
        Self(Arc::from(FOUR_CHAN_SITE_ID))
    }

    pub fn eight_chan_moe() -> Self {
        Self(Arc::from(EIGHT_CHAN_MOE_SITE_ID))
    }

    pub fn umi_galaxy() -> Self {
        Self(Arc::from(UMI_GALAXY_SITE_ID))
    }

    /// Validates and normalizes a raw [`SiteId`] slug (`1..=64` ASCII `[a-z0-9._-]` chars,
    /// starting and ending with `[a-z0-9]`, with no `".."` path traversal).
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 64 {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("..") {
            return None;
        }
        let bytes = lower.as_bytes();
        let first = bytes.first().copied()?;
        let last = bytes.last().copied()?;
        if !first.is_ascii_alphanumeric() || !last.is_ascii_alphanumeric() {
            return None;
        }
        if !lower
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        {
            return None;
        }
        Some(Self(Arc::from(lower)))
    }

    /// Derives a valid [`SiteId`] slug from a display name or host string when possible.
    pub fn slugify(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if let Some(exact) = Self::parse(trimmed) {
            return Some(exact);
        }
        let mut out = String::with_capacity(trimmed.len().min(64));
        let mut prev_sep = true;
        for ch in trimmed.chars() {
            let lower = ch.to_ascii_lowercase();
            if lower.is_ascii_alphanumeric() {
                out.push(lower);
                prev_sep = false;
            } else if matches!(lower, '.' | '_') && !prev_sep {
                out.push(lower);
                prev_sep = true;
            } else if !prev_sep {
                out.push('-');
                prev_sep = true;
            }
            if out.len() >= 64 {
                break;
            }
        }
        let cleaned = out.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        Self::parse(cleaned)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_builtin(&self) -> bool {
        matches!(
            self.as_str(),
            FOUR_CHAN_SITE_ID | EIGHT_CHAN_MOE_SITE_ID | UMI_GALAXY_SITE_ID
        )
    }

    /// Resolves a built-in site name, shorthand alias, or known host string to its canonical
    /// built-in [`SiteId`] (`"4chan"`, `"8chan.moe"`, or `"umigalaxy.com"`).
    pub fn resolve_builtin_alias(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        let normalized = lower.strip_prefix("www.").unwrap_or(&lower);
        match normalized {
            "4chan"
            | "4channel"
            | "4chan.org"
            | "4channel.org"
            | "4cdn.org"
            | "boards.4chan.org"
            | "boards.4channel.org"
            | "a.4cdn.org" => Some(Self::four_chan()),
            "8chan" | "8chan.moe" | "8chan.se" | "8chan.cc" => Some(Self::eight_chan_moe()),
            "umigalaxy" | "umigalaxy.com" | "slop.umigalaxy.com" => Some(Self::umi_galaxy()),
            _ => None,
        }
    }
}

impl fmt::Display for SiteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for SiteId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for SiteId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for SiteId {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for SiteId {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for SiteId {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Serialize for SiteId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for SiteId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw)
            .or_else(|| Self::slugify(&raw))
            .ok_or_else(|| serde::de::Error::custom(format!("invalid SiteId: '{raw}'")))
    }
}

/// Concrete wire protocol dialect spoken by a [`ChanSite`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ChanDialect {
    #[default]
    FourChan,
    LynxChan,
    UmiGalaxy,
}

impl ChanDialect {
    pub const fn label(self) -> &'static str {
        match self {
            Self::FourChan => "4chan",
            Self::LynxChan => "LynxChan",
            Self::UmiGalaxy => "Umi Galaxy",
        }
    }

    pub const fn as_key(self) -> &'static str {
        match self {
            Self::FourChan => "four_chan",
            Self::LynxChan => "lynx_chan",
            Self::UmiGalaxy => "umi_galaxy",
        }
    }

    pub const fn supports_posting(self) -> bool {
        crate::model::draft::SiteCapabilities::for_dialect(self).supports_posting
    }
}

/// Validated, lowercase single-board identifier (`1..=32` ASCII `[a-z0-9_-]` characters,
/// starting and ending with `[a-z0-9]`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BoardCode(Arc<str>);

impl BoardCode {
    /// Validates and normalizes a single board code (`1..=32` ASCII `[a-z0-9_-]` characters,
    /// starting and ending with `[a-z0-9]`).
    pub fn parse(raw: &str) -> Option<Self> {
        let cleaned = raw.trim().trim_matches('/');
        if cleaned.is_empty() || cleaned.len() > 32 {
            return None;
        }
        let lower = cleaned.to_ascii_lowercase();
        let bytes = lower.as_bytes();
        let first = bytes.first().copied()?;
        let last = bytes.last().copied()?;
        if !first.is_ascii_alphanumeric() || !last.is_ascii_alphanumeric() {
            return None;
        }
        if !lower
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        {
            return None;
        }
        Some(Self(Arc::from(lower)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BoardCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for BoardCode {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for BoardCode {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for BoardCode {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for BoardCode {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for BoardCode {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Serialize for BoardCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for BoardCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| serde::de::Error::custom(format!("invalid BoardCode: '{raw}'")))
    }
}

/// Site-wide LynxChan overboard feed variant (`/overboard/` vs `/sfw/`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverboardKind {
    All,
    Sfw,
}

impl OverboardKind {
    pub const fn as_route_code(self) -> &'static str {
        match self {
            Self::All => "overboard",
            Self::Sfw => "sfw",
        }
    }
}

/// Validated board specification: single board, composite `MultiBoard` (`2..=10` unique boards),
/// or LynxChan site-wide overboard (`/overboard/`, `/sfw/`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BoardSpec {
    Single(BoardCode),
    Multi(Vec<BoardCode>),
    Overboard(OverboardKind),
}

impl BoardSpec {
    /// Parses a board or composite `b1+b2+...` / overboard specification under `dialect`.
    pub fn parse_for_dialect(raw: &str, dialect: ChanDialect) -> Option<Self> {
        let cleaned = raw.trim().trim_matches('/');
        if cleaned.is_empty() {
            return None;
        }
        if dialect == ChanDialect::LynxChan {
            if cleaned.eq_ignore_ascii_case("overboard") {
                return Some(Self::Overboard(OverboardKind::All));
            }
            if cleaned.eq_ignore_ascii_case("sfw") {
                return Some(Self::Overboard(OverboardKind::Sfw));
            }
        } else if dialect == ChanDialect::UmiGalaxy && cleaned.eq_ignore_ascii_case("overboard") {
            return Some(Self::Overboard(OverboardKind::All));
        }
        if cleaned.contains('+') {
            let mut unique: Vec<BoardCode> = Vec::new();
            for part in cleaned.split('+') {
                let b = BoardCode::parse(part)?;
                if !unique.contains(&b) {
                    unique.push(b);
                }
            }
            return match unique.len() {
                0 => None,
                1 => unique.into_iter().next().map(Self::Single),
                2..=10 => Some(Self::Multi(unique)),
                _ => None,
            };
        }
        BoardCode::parse(cleaned).map(Self::Single)
    }

    pub fn as_route_code(&self) -> String {
        match self {
            Self::Single(b) => b.as_str().to_string(),
            Self::Multi(bs) => bs.iter().map(|b| b.as_str()).collect::<Vec<_>>().join("+"),
            Self::Overboard(kind) => kind.as_route_code().to_string(),
        }
    }

    pub fn is_multi_or_overboard(&self) -> bool {
        !matches!(self, Self::Single(_))
    }

    /// Returns `true` if `raw` denotes a composite `MultiBoard` (`b1+b2+...`) or LynxChan site-wide
    /// overboard (`overboard` / `sfw`).
    pub fn is_multiboard_code(raw: &str) -> bool {
        let cleaned = raw.trim().trim_matches('/');
        cleaned.contains('+')
            || cleaned.eq_ignore_ascii_case("overboard")
            || cleaned.eq_ignore_ascii_case("sfw")
    }

    pub fn boards(&self) -> &[BoardCode] {
        match self {
            Self::Single(b) => std::slice::from_ref(b),
            Self::Multi(bs) => bs.as_slice(),
            Self::Overboard(_) => &[],
        }
    }
}

/// Site-qualified board/multiboard/overboard target.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BoardTarget {
    pub site: SiteId,
    pub spec: BoardSpec,
}

/// Site-qualified single-board thread identity (`(site, board, thread_no)`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ThreadKey {
    pub site: SiteId,
    pub board: BoardCode,
    pub thread_no: u64,
}

/// Site-aware target destination parsed from user input (full URL, `<site>:/...` shorthand, or bare shorthand).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SiteParsedTarget {
    Board {
        target: BoardTarget,
        page: u32,
    },
    Catalog(BoardTarget),
    Thread(ThreadKey),
    ArchivePost {
        site: SiteId,
        board: BoardCode,
        post_no: u64,
    },
    Archive {
        board_code: Option<String>,
    },
}

/// Configurable endpoint and URL resolver for imageboards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChanSite {
    #[serde(default)]
    pub id: SiteId,
    pub name: String,
    #[serde(default)]
    pub dialect: ChanDialect,
    pub api_base: String,
    pub image_base: String,
    pub static_base: String,
    #[serde(default = "default_sys_base")]
    pub sys_base: String,
}

/// Default primary cookie domain key for 4chan (`4chan.org`).
pub const DEFAULT_CHAN_COOKIE_DOMAIN: &str = "4chan.org";
/// Default primary cookie domain key for `8chan.moe` (`8chan.moe`).
pub const EIGHT_CHAN_MOE_COOKIE_DOMAIN: &str = "8chan.moe";
/// Default primary cookie domain key for Umi Galaxy (`umigalaxy.com`).
pub const UMI_GALAXY_COOKIE_DOMAIN: &str = "umigalaxy.com";

const EIGHT_CHAN_MOE_BASE_URL: &str = "https://8chan.moe";
const UMI_GALAXY_BASE_URL: &str = "https://umigalaxy.com";
const UMI_GALAXY_MEDIA_BASE_URL: &str = "https://media.umigalaxy.com";

static FALLBACK_FOUR_CHAN_SITE: LazyLock<ChanSite> = LazyLock::new(ChanSite::four_chan);

fn default_sys_base() -> String {
    "https://sys.4chan.org".to_string()
}

impl Default for ChanSite {
    fn default() -> Self {
        Self::four_chan()
    }
}

impl ChanSite {
    /// Standard 4chan endpoint configuration (`ChanDialect::FourChan`).
    pub fn four_chan() -> Self {
        Self {
            id: SiteId::four_chan(),
            name: "4chan".to_string(),
            dialect: ChanDialect::FourChan,
            api_base: "https://a.4cdn.org".to_string(),
            image_base: "https://i.4cdn.org".to_string(),
            static_base: "https://s.4cdn.org".to_string(),
            sys_base: "https://sys.4chan.org".to_string(),
        }
    }

    /// Standard `8chan.moe` endpoint configuration (`ChanDialect::LynxChan`, single-origin `https://8chan.moe`).
    pub fn eight_chan_moe() -> Self {
        Self {
            id: SiteId::eight_chan_moe(),
            name: "8chan.moe".to_string(),
            dialect: ChanDialect::LynxChan,
            api_base: EIGHT_CHAN_MOE_BASE_URL.to_string(),
            image_base: EIGHT_CHAN_MOE_BASE_URL.to_string(),
            static_base: EIGHT_CHAN_MOE_BASE_URL.to_string(),
            sys_base: EIGHT_CHAN_MOE_BASE_URL.to_string(),
        }
    }

    /// Standard Umi Galaxy endpoint configuration (`ChanDialect::UmiGalaxy`, read-only Lite SSR).
    pub fn umi_galaxy() -> Self {
        Self {
            id: SiteId::umi_galaxy(),
            name: "Umi Galaxy".to_string(),
            dialect: ChanDialect::UmiGalaxy,
            api_base: UMI_GALAXY_BASE_URL.to_string(),
            image_base: UMI_GALAXY_MEDIA_BASE_URL.to_string(),
            static_base: UMI_GALAXY_BASE_URL.to_string(),
            sys_base: UMI_GALAXY_BASE_URL.to_string(),
        }
    }

    /// Returns the canonical built-in preset for `id` if `id` is `"4chan"`, `"8chan.moe"`, or `"umigalaxy.com"`.
    pub fn builtin_preset(id: &SiteId) -> Option<Self> {
        match id.as_str() {
            FOUR_CHAN_SITE_ID => Some(Self::four_chan()),
            EIGHT_CHAN_MOE_SITE_ID => Some(Self::eight_chan_moe()),
            UMI_GALAXY_SITE_ID => Some(Self::umi_galaxy()),
            _ => None,
        }
    }

    /// Flexible site constructor for custom 4chan-dialect endpoints (including loopback test servers).
    pub fn custom(
        name: impl Into<String>,
        api_base: impl Into<String>,
        image_base: impl Into<String>,
        static_base: impl Into<String>,
    ) -> Self {
        let name = name.into();
        let trimmed = name.trim();
        let id = if trimmed.eq_ignore_ascii_case("loopback")
            || trimmed.eq_ignore_ascii_case("4chan-loopback")
            || trimmed.eq_ignore_ascii_case("dead-4chan")
        {
            SiteId::four_chan()
        } else {
            SiteId::parse(&name)
                .or_else(|| SiteId::slugify(&name))
                .unwrap_or_else(SiteId::four_chan)
        };
        let api = api_base.into().trim_end_matches('/').to_string();
        let sys = if api.starts_with("http://127.")
            || api.starts_with("http://[::1]")
            || api.starts_with("http://localhost")
        {
            api.clone()
        } else {
            default_sys_base()
        };
        Self {
            id,
            name,
            dialect: ChanDialect::FourChan,
            api_base: api,
            image_base: image_base.into().trim_end_matches('/').to_string(),
            static_base: static_base.into().trim_end_matches('/').to_string(),
            sys_base: sys,
        }
    }

    /// Returns `true` when `api_base` targets a local loopback HTTP endpoint (`127.*`, `[::1]`, or `localhost`).
    pub fn is_loopback(&self) -> bool {
        let trimmed = self.api_base.trim().trim_end_matches('/');
        if trimmed.ends_with(":9") {
            return false;
        }
        scry_plugin_sdk::http::is_loopback_url(trimmed)
    }

    /// Primary normalized cookie domain key for this [`ChanSite`].
    pub fn primary_cookie_domain(&self) -> String {
        let sys_dom = scry_core::normalize_cookie_domain(&self.sys_base);
        let api_dom = scry_core::normalize_cookie_domain(&self.api_base);
        for d in [&sys_dom, &api_dom] {
            if d == "4chan.org"
                || d.ends_with(".4chan.org")
                || d == "4channel.org"
                || d.ends_with(".4channel.org")
                || d == "4cdn.org"
                || d.ends_with(".4cdn.org")
            {
                return DEFAULT_CHAN_COOKIE_DOMAIN.to_string();
            }
            if d == EIGHT_CHAN_MOE_COOKIE_DOMAIN || d.ends_with(".8chan.moe") {
                return EIGHT_CHAN_MOE_COOKIE_DOMAIN.to_string();
            }
            if d == UMI_GALAXY_COOKIE_DOMAIN || d.ends_with(".umigalaxy.com") {
                return UMI_GALAXY_COOKIE_DOMAIN.to_string();
            }
        }
        if !api_dom.is_empty() {
            api_dom
        } else if !sys_dom.is_empty() {
            sys_dom
        } else if self.dialect == ChanDialect::LynxChan {
            EIGHT_CHAN_MOE_COOKIE_DOMAIN.to_string()
        } else if self.dialect == ChanDialect::UmiGalaxy {
            UMI_GALAXY_COOKIE_DOMAIN.to_string()
        } else {
            DEFAULT_CHAN_COOKIE_DOMAIN.to_string()
        }
    }

    /// Builds the [`scry_core::CookieDomainSpec`] grouping this [`ChanSite`]'s API, media, static,
    /// and posting domains:
    /// - `4chan.org` (`FourChan`): aliases `4channel.org` + `4cdn.org`, bare cookie fallback `"4chan_pass"`.
    /// - `8chan.moe` / `LynxChan`: single-origin / configured aliases, gateway/CAPTCHA access cookies
    ///   (`powblock`, `powblock_clearance`, `captchaid`, `captchaexpiration`, `bypass`) while keeping
    ///   `login`/`hash` as `Account` cookies, and NO `"4chan_pass"` bare cookie fallback.
    pub fn cookie_domain_spec(&self) -> scry_core::CookieDomainSpec {
        let primary = self.primary_cookie_domain();
        if primary == DEFAULT_CHAN_COOKIE_DOMAIN {
            return scry_core::CookieDomainSpec::new(DEFAULT_CHAN_COOKIE_DOMAIN)
                .with_aliases(["4channel.org", "4cdn.org"])
                .with_default_bare_cookie_name("4chan_pass");
        }
        let mut aliases = Vec::new();
        for base in [
            &self.api_base,
            &self.image_base,
            &self.static_base,
            &self.sys_base,
        ] {
            let norm = scry_core::normalize_cookie_domain(base);
            if !norm.is_empty() && norm != primary && !aliases.contains(&norm) {
                aliases.push(norm);
            }
        }
        if primary == UMI_GALAXY_COOKIE_DOMAIN {
            for extra in ["media.umigalaxy.com", "slop.umigalaxy.com"] {
                if !aliases.iter().any(|a| a == extra) {
                    aliases.push(extra.to_string());
                }
            }
        }
        let spec = scry_core::CookieDomainSpec::new(&primary).with_aliases(aliases);
        if self.dialect == ChanDialect::LynxChan || primary == EIGHT_CHAN_MOE_COOKIE_DOMAIN {
            spec.with_access_cookies([
                "powblock",
                "powblock_clearance",
                "POW_FP",
                "pow_fp",
                "pb_clearance",
                "terms",
                "disclaimer",
                "captchaid",
                "captchaexpiration",
                "bypass",
            ])
        } else if self.dialect == ChanDialect::UmiGalaxy || primary == UMI_GALAXY_COOKIE_DOMAIN {
            spec
        } else {
            spec.with_default_bare_cookie_name("4chan_pass")
        }
    }

    /// Board referer URL used on `ChanSite` media and posting requests.
    pub fn board_referer_url(&self, board: &str) -> String {
        let b = board.trim().trim_matches('/');
        if self.primary_cookie_domain() == DEFAULT_CHAN_COOKIE_DOMAIN {
            if b.is_empty() {
                "https://boards.4channel.org/".to_string()
            } else {
                format!("https://boards.4chan.org/{b}/")
            }
        } else if self.dialect == ChanDialect::UmiGalaxy {
            let base = self.api_base.trim().trim_end_matches('/');
            if b.is_empty() {
                format!("{base}/explore")
            } else {
                format!("{base}/explore/{b}")
            }
        } else {
            let base = self.api_base.trim().trim_end_matches('/');
            if b.is_empty() {
                format!("{base}/")
            } else {
                format!("{base}/{b}/")
            }
        }
    }

    /// Site `Origin` header value used on `ChanSite` POST/delete requests.
    pub fn site_origin_url(&self) -> String {
        if self.primary_cookie_domain() == DEFAULT_CHAN_COOKIE_DOMAIN {
            "https://boards.4chan.org".to_string()
        } else {
            self.sys_base.trim().trim_end_matches('/').to_string()
        }
    }

    /// Builds the full list of [`scry_core::CookieDomainSpec`]s for `ChanSite` plus all configured
    /// `ExternalArchive` providers.
    pub fn all_cookie_domain_specs(
        &self,
        external_archives: &[ExternalArchiveProvider],
    ) -> Vec<scry_core::CookieDomainSpec> {
        let mut out = Vec::with_capacity(1 + external_archives.len());
        let chan_spec = self.cookie_domain_spec();
        out.push(chan_spec);
        for arch in external_archives {
            if let Some(spec) = arch.cookie_domain_spec()
                && !out.iter().any(|s| s.primary_domain == spec.primary_domain)
            {
                out.push(spec);
            }
        }
        out
    }

    /// Human-facing HTML origin base URL for canonical route URIs and browser links.
    pub fn html_base_url(&self) -> String {
        if self.id == FOUR_CHAN_SITE_ID && !self.is_loopback() {
            "https://boards.4chan.org".to_string()
        } else {
            self.api_base.trim().trim_end_matches('/').to_string()
        }
    }

    /// Canonical site-qualified URI for a board index page.
    pub fn canonical_board_uri(&self, board_code: &str, page: u32) -> String {
        let base = self.html_base_url();
        let b = board_code.trim().trim_matches('/');
        match self.dialect {
            ChanDialect::FourChan => {
                if page <= 1 {
                    format!("{base}/{b}/")
                } else {
                    format!("{base}/{b}/{page}")
                }
            }
            ChanDialect::LynxChan => {
                if page <= 1 {
                    format!("{base}/{b}/")
                } else {
                    format!("{base}/{b}/{page}.html")
                }
            }
            ChanDialect::UmiGalaxy => {
                if page <= 1 {
                    format!("{base}/explore/{b}")
                } else {
                    format!("{base}/explore/{b}?page={page}")
                }
            }
        }
    }

    /// Canonical site-qualified URI for a catalog view.
    pub fn canonical_catalog_uri(&self, board_code: &str) -> String {
        let base = self.html_base_url();
        let b = board_code.trim().trim_matches('/');
        match self.dialect {
            ChanDialect::FourChan => format!("{base}/{b}/catalog"),
            ChanDialect::LynxChan => format!("{base}/{b}/catalog.html"),
            ChanDialect::UmiGalaxy => format!("{base}/explore/{b}/catalog"),
        }
    }

    /// Canonical site-qualified URI for a thread (with optional `#p{post}` / `#{post}` fragment).
    pub fn canonical_thread_uri(
        &self,
        board_code: &str,
        thread_no: u64,
        post_no: Option<u64>,
    ) -> String {
        let base = self.html_base_url();
        let b = board_code.trim().trim_matches('/');
        match self.dialect {
            ChanDialect::FourChan => match post_no {
                Some(p) => format!("{base}/{b}/thread/{thread_no}#p{p}"),
                None => format!("{base}/{b}/thread/{thread_no}"),
            },
            ChanDialect::LynxChan => match post_no {
                Some(p) => format!("{base}/{b}/res/{thread_no}.html#{p}"),
                None => format!("{base}/{b}/res/{thread_no}.html"),
            },
            ChanDialect::UmiGalaxy => match post_no {
                Some(p) => format!("{base}/explore/{b}/{thread_no}#p{p}"),
                None => format!("{base}/explore/{b}/{thread_no}"),
            },
        }
    }

    /// Returns `true` when `candidate_host` belongs to one of this site's configured origin hosts
    /// (`api_base`, `image_base`, `static_base`, `sys_base`, `site_id`, or `media.<site_id>`).
    fn is_allowed_media_or_static_host(&self, candidate_host: &str) -> bool {
        let norm = |h: &str| {
            h.trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_ascii_lowercase()
        };
        let target = norm(candidate_host);
        if target.is_empty() {
            return false;
        }
        for base in [
            self.api_base.as_str(),
            self.image_base.as_str(),
            self.static_base.as_str(),
            self.sys_base.as_str(),
        ] {
            if let Ok(parsed) = reqwest::Url::parse(base)
                && let Some(h) = parsed.host_str()
                && norm(h) == target
            {
                return true;
            }
        }
        let site_id = norm(self.id.as_str());
        !site_id.is_empty()
            && site_id.contains('.')
            && (target == site_id || target == format!("media.{site_id}"))
    }

    /// Resolves a relative or same-site absolute media/static path against this site's origin.
    /// Rejects non-`http`/`https` schemes, URLs with userinfo, and third-party or unrelated
    /// loopback hosts.
    pub fn resolve_media_or_static_url(&self, raw_path_or_url: &str) -> Option<String> {
        let trimmed = raw_path_or_url.trim();
        if trimmed.is_empty() {
            return None;
        }

        let is_proto_rel = trimmed.starts_with("//");
        let has_scheme = !is_proto_rel
            && trimmed
                .split(['/', '?', '#'])
                .next()
                .is_some_and(|prefix| prefix.contains(':'));

        if is_proto_rel || has_scheme {
            let candidate = if is_proto_rel {
                format!("https:{trimmed}")
            } else {
                trimmed.to_string()
            };
            let parsed = reqwest::Url::parse(&candidate).ok()?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return None;
            }
            if !parsed.username().is_empty() || parsed.password().is_some() {
                return None;
            }
            let host = parsed.host_str()?;
            if !self.is_allowed_media_or_static_host(host) {
                return None;
            }
            return Some(parsed.to_string());
        }

        let base = if trimmed.starts_with("/.static/") || trimmed.starts_with(".static/") {
            self.static_base.trim().trim_end_matches('/')
        } else {
            self.image_base.trim().trim_end_matches('/')
        };
        let joined = format!("{base}/{}", trimmed.trim_start_matches('/'));
        let parsed = reqwest::Url::parse(&joined).ok()?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return None;
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return None;
        }
        Some(parsed.to_string())
    }

    /// Validates an external archive CDN media or thumbnail URL (e.g. `https://i.4pcdn.org/...` or
    /// `https://desu-usergeneratedcontent.xyz/...`), allowing loopback URLs only when this site
    /// itself is configured against a loopback endpoint (e.g. in tests).
    pub fn resolve_external_archive_media_url(&self, raw: &str) -> Option<String> {
        let allow_loopback = self.is_loopback()
            || scry_plugin_sdk::http::is_loopback_url(self.image_base.trim());
        validate_external_archive_media_url(raw, allow_loopback)
    }

    /// URL for boards list endpoint (`/boards.json` on `FourChan`, `/webring.json` on `LynxChan`,
    /// `/explore` on `UmiGalaxy`).
    pub fn boards_url(&self) -> String {
        match self.dialect {
            ChanDialect::FourChan => format!("{}/boards.json", self.api_base),
            ChanDialect::LynxChan => format!("{}/webring.json", self.api_base),
            ChanDialect::UmiGalaxy => format!("{}/explore", self.api_base),
        }
    }

    /// Secondary LynxChan front-page `/index.json` endpoint containing top boards.
    pub fn lynxchan_index_json_url(&self) -> String {
        format!("{}/index.json", self.api_base)
    }

    /// Paginated LynxChan `/boards.js?json=1&page={page}` directory endpoint.
    pub fn lynxchan_boards_js_url(&self, page: u32) -> String {
        format!("{}/boards.js?json=1&page={}", self.api_base, page.max(1))
    }

    /// URL for catalog endpoint (`/{board}/catalog.json` on `FourChan`/`LynxChan`,
    /// `/explore/{board}/catalog` on `UmiGalaxy`).
    pub fn catalog_url(&self, board: &str) -> String {
        let b = board.trim_matches('/');
        match self.dialect {
            ChanDialect::FourChan | ChanDialect::LynxChan => {
                format!("{}/{}/catalog.json", self.api_base, b)
            }
            ChanDialect::UmiGalaxy => format!("{}/explore/{}/catalog", self.api_base, b),
        }
    }

    /// URL for threads index endpoint: `/{board}/threads.json`
    pub fn threads_url(&self, board: &str) -> String {
        format!("{}/{}/threads.json", self.api_base, board.trim_matches('/'))
    }

    /// URL for a single index page (`/{board}/{page}.json` on `FourChan`/`LynxChan`,
    /// `/explore/{board}[?page={page}]` on `UmiGalaxy`).
    pub fn index_page_url(&self, board: &str, page: u32) -> String {
        let b = board.trim_matches('/');
        let p = page.max(1);
        match self.dialect {
            ChanDialect::FourChan | ChanDialect::LynxChan => {
                format!("{}/{}/{}.json", self.api_base, b, p)
            }
            ChanDialect::UmiGalaxy => {
                if p <= 1 {
                    format!("{}/explore/{}", self.api_base, b)
                } else {
                    format!("{}/explore/{}?page={}", self.api_base, b, p)
                }
            }
        }
    }

    /// URL for a full thread endpoint (`/{board}/thread/{thread_no}.json` on `FourChan`,
    /// `/{board}/res/{thread_no}.json` on `LynxChan`, `/explore/{board}/{thread_no}` on `UmiGalaxy`).
    pub fn thread_url(&self, board: &str, thread_no: u64) -> String {
        let b = board.trim_matches('/');
        match self.dialect {
            ChanDialect::FourChan => format!("{}/{}/thread/{}.json", self.api_base, b, thread_no),
            ChanDialect::LynxChan => format!("{}/{}/res/{}.json", self.api_base, b, thread_no),
            ChanDialect::UmiGalaxy => format!("{}/explore/{}/{}", self.api_base, b, thread_no),
        }
    }

    /// URL for the archive endpoint (`/{board}/archive.json` on `FourChan`,
    /// `/archives.js?json=1&boards={board}` on `LynxChan`).
    pub fn archive_url(&self, board: &str) -> String {
        let b = board.trim_matches('/');
        match self.dialect {
            ChanDialect::FourChan => format!("{}/{}/archive.json", self.api_base, b),
            ChanDialect::LynxChan => format!("{}/archives.js?json=1&boards={}", self.api_base, b),
            ChanDialect::UmiGalaxy => format!("{}/explore/{}/archive", self.api_base, b),
        }
    }

    /// URL for full-size uploaded image: `/{board}/{tim}{ext}`
    pub fn image_url(&self, board: &str, tim: u64, ext: &str) -> String {
        let clean_ext = if ext.starts_with('.') { ext.to_string() } else { format!(".{}", ext) };
        format!("{}/{}/{}{}", self.image_base, board.trim_matches('/'), tim, clean_ext)
    }

    /// URL for thumbnail image: `/{board}/{tim}s.jpg`
    pub fn thumbnail_url(&self, board: &str, tim: u64) -> String {
        format!("{}/{}/{}s.jpg", self.image_base, board.trim_matches('/'), tim)
    }

    /// URL for a media or thumbnail filename on a board: `/{board}/{filename}`
    pub fn media_filename_url(&self, board: &str, filename: &str) -> String {
        format!(
            "{}/{}/{}",
            self.image_base.trim_end_matches('/'),
            board.trim_matches('/'),
            filename
        )
    }

    /// URL for spoiler placeholder image.
    pub fn spoiler_url(&self, custom_spoiler: Option<u8>) -> String {
        if let Some(cs) = custom_spoiler && cs > 0 {
            format!("{}/image/spoiler-{}.png", self.static_base, cs)
        } else {
            format!("{}/image/spoiler.png", self.static_base)
        }
    }

    /// URL for country flag icon.
    pub fn country_flag_url(&self, country_code: &str) -> String {
        format!("{}/image/country/{}.gif", self.static_base, country_code.to_lowercase())
    }

    /// URL for troll/board-specific country flag icon.
    pub fn troll_flag_url(&self, country_code: &str) -> String {
        format!(
            "{}/image/country/troll/{}.gif",
            self.static_base,
            country_code.to_lowercase()
        )
    }

    /// URL for submitting a new thread or reply (`mode=regist`).
    pub fn post_url(&self, board: &str) -> String {
        format!("{}/{}/post", self.sys_base, board.trim_matches('/'))
    }

    /// URL for deleting a post or its file attachment (`mode=usrdel` via `imgboard.php`).
    pub fn delete_url(&self, board: &str) -> String {
        format!("{}/{}/imgboard.php", self.sys_base, board.trim_matches('/'))
    }

    /// URL for fetching a 4chan T-Captcha challenge.
    pub fn captcha_url(&self, board: &str, thread_no: u64) -> String {
        self.captcha_url_with_ticket(board, thread_no, None)
    }

    /// URL for fetching a 4chan T-Captcha challenge with an optional persisted `ticket` token.
    pub fn captcha_url_with_ticket(&self, board: &str, thread_no: u64, ticket: Option<&str>) -> String {
        let b = board.trim_matches('/');
        let mut url = if thread_no > 0 {
            format!("{}/captcha?board={}&thread_id={}", self.sys_base, b, thread_no)
        } else {
            format!("{}/captcha?board={}", self.sys_base, b)
        };
        if let Some(t) = ticket
            && !t.trim().is_empty()
        {
            url.push_str("&ticket=");
            url.push_str(t.trim());
        }
        url
    }

    /// URL for authenticating a 4chan Pass Token and PIN.
    pub fn auth_url(&self) -> String {
        format!("{}/auth", self.sys_base)
    }

    /// URL for email verification sign-in (`/signin`).
    pub fn signin_url(&self) -> String {
        format!("{}/signin", self.sys_base)
    }

    /// URL for LynxChan new-thread submission (`POST /newThread.js?json=1`).
    pub fn lynxchan_new_thread_url(&self) -> String {
        format!("{}/newThread.js?json=1", self.sys_base.trim_end_matches('/'))
    }

    /// URL for LynxChan reply submission (`POST /replyThread.js?json=1`).
    pub fn lynxchan_reply_thread_url(&self) -> String {
        format!(
            "{}/replyThread.js?json=1",
            self.sys_base.trim_end_matches('/')
        )
    }

    /// URL for LynxChan post/upload deletion (`POST /contentActions.js?json=1`).
    pub fn lynxchan_content_actions_url(&self) -> String {
        format!(
            "{}/contentActions.js?json=1",
            self.sys_base.trim_end_matches('/')
        )
    }

    /// URL for LynxChan distorted-image CAPTCHA challenge (`GET /captcha.js`).
    pub fn lynxchan_captcha_url(&self) -> String {
        format!("{}/captcha.js", self.sys_base.trim_end_matches('/'))
    }

    /// URL for LynxChan CAPTCHA pre-verification (`POST /solveCaptcha.js?json=1`).
    pub fn lynxchan_solve_captcha_url(&self) -> String {
        format!(
            "{}/solveCaptcha.js?json=1",
            self.sys_base.trim_end_matches('/')
        )
    }

    /// URL for LynxChan block-bypass renewal (`POST /renewBypass.js?json=1`).
    pub fn lynxchan_renew_bypass_url(&self) -> String {
        format!(
            "{}/renewBypass.js?json=1",
            self.sys_base.trim_end_matches('/')
        )
    }

    /// Relative path for a content-addressed LynxChan original upload (`/.media/{sha256}.{ext}`).
    pub fn lynxchan_media_path(&self, sha256: &str, ext: &str) -> String {
        let dot_ext = if ext.starts_with('.') {
            ext.to_ascii_lowercase()
        } else {
            format!(".{}", ext.to_ascii_lowercase())
        };
        format!("/.media/{sha256}{dot_ext}")
    }

    /// Relative path for an extensionless content-addressed LynxChan thumbnail (`/.media/t_{sha256}`).
    pub fn lynxchan_thumb_path(&self, sha256: &str) -> String {
        format!("/.media/t_{sha256}")
    }

    /// Full URL for a content-addressed LynxChan original upload (`{image_base}/.media/{sha256}.{ext}`).
    pub fn lynxchan_media_url(&self, sha256: &str, ext: &str) -> String {
        format!(
            "{}{}",
            self.image_base.trim_end_matches('/'),
            self.lynxchan_media_path(sha256, ext)
        )
    }

    /// Full URL for a content-addressed LynxChan thumbnail (`{image_base}/.media/t_{sha256}`).
    pub fn lynxchan_thumb_url(&self, sha256: &str) -> String {
        format!(
            "{}{}",
            self.image_base.trim_end_matches('/'),
            self.lynxchan_thumb_path(sha256)
        )
    }

    /// Returns the [`crate::model::draft::SiteCapabilities`] for this site's wire dialect.
    pub fn capabilities(&self) -> crate::model::draft::SiteCapabilities {
        crate::model::draft::SiteCapabilities::for_dialect(self.dialect)
    }

    /// Returns `true` when this site's dialect supports posting, replying, and deletion.
    pub fn supports_posting(&self) -> bool {
        self.capabilities().supports_posting
    }

    /// Normalizes trimmed URL fields, falling back any empty field to the built-in preset for
    /// this site's dialect (`ChanSite::four_chan`, `ChanSite::eight_chan_moe`, or `ChanSite::umi_galaxy`).
    /// Returns the canonical built-in [`ChanSite`] preset for `dialect`.
    pub fn default_for_dialect(dialect: ChanDialect) -> Self {
        match dialect {
            ChanDialect::FourChan => Self::four_chan(),
            ChanDialect::LynxChan => Self::eight_chan_moe(),
            ChanDialect::UmiGalaxy => Self::umi_galaxy(),
        }
    }

    pub fn normalize(&mut self) {
        if self.id == EIGHT_CHAN_MOE_SITE_ID {
            self.dialect = ChanDialect::LynxChan;
        } else if self.id == FOUR_CHAN_SITE_ID {
            self.dialect = ChanDialect::FourChan;
        } else if self.id == UMI_GALAXY_SITE_ID {
            self.dialect = ChanDialect::UmiGalaxy;
        }
        let def = Self::default_for_dialect(self.dialect);
        let norm_name = self.name.trim();
        self.name = if norm_name.is_empty() {
            if self.id.is_builtin() {
                def.name
            } else {
                self.id.as_str().to_string()
            }
        } else {
            norm_name.to_string()
        };
        let norm_url = |val: &str, fallback: String| {
            let trimmed = val.trim().trim_end_matches('/');
            if trimmed.is_empty() {
                fallback
            } else {
                trimmed.to_string()
            }
        };
        self.api_base = norm_url(&self.api_base, def.api_base);
        let custom_fallback = (!self.id.is_builtin()).then(|| self.api_base.clone());
        self.image_base = norm_url(
            &self.image_base,
            custom_fallback.clone().unwrap_or(def.image_base),
        );
        self.static_base = norm_url(
            &self.static_base,
            custom_fallback.clone().unwrap_or(def.static_base),
        );
        self.sys_base = norm_url(&self.sys_base, custom_fallback.unwrap_or(def.sys_base));
    }
}

fn default_builtin_sites() -> Vec<ChanSite> {
    vec![
        ChanSite::four_chan(),
        ChanSite::eight_chan_moe(),
        ChanSite::umi_galaxy(),
    ]
}

/// Multi-site registry owning built-in `"4chan"`, `"8chan.moe"`, and `"umigalaxy.com"`
/// [`ChanSite`] entries, optional user-added custom sites, and the selectable `default_site`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteRegistry {
    #[serde(default = "default_builtin_sites")]
    pub sites: Vec<ChanSite>,
    #[serde(default = "SiteId::four_chan")]
    pub default_site: SiteId,
}

impl Default for SiteRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl SiteRegistry {
    pub fn new() -> Self {
        Self {
            sites: default_builtin_sites(),
            default_site: SiteId::four_chan(),
        }
    }

    /// Creates a registry containing the built-in presets plus `site` set as `default_site`.
    pub fn with_default_site(mut site: ChanSite) -> Self {
        site.normalize();
        let mut reg = Self::new();
        let id = reg.upsert_site(site);
        reg.default_site = id;
        reg
    }

    /// Normalizes all sites, deduplicates by [`SiteId`], ensures built-in `"4chan"`,
    /// `"8chan.moe"`, and `"umigalaxy.com"` exist, and guarantees `default_site` references a
    /// registered site.
    pub fn normalize(&mut self) {
        let mut deduped: Vec<ChanSite> = Vec::with_capacity(self.sites.len().max(2));
        for mut site in self.sites.drain(..) {
            site.normalize();
            if !deduped.iter().any(|existing| existing.id == site.id) {
                deduped.push(site);
            }
        }
        if !deduped.iter().any(|s| s.id == FOUR_CHAN_SITE_ID) {
            deduped.insert(0, ChanSite::four_chan());
        }
        if !deduped.iter().any(|s| s.id == EIGHT_CHAN_MOE_SITE_ID) {
            let insert_idx = deduped
                .iter()
                .position(|s| s.id == FOUR_CHAN_SITE_ID)
                .map_or(0, |i| i + 1);
            deduped.insert(insert_idx, ChanSite::eight_chan_moe());
        }
        if !deduped.iter().any(|s| s.id == UMI_GALAXY_SITE_ID) {
            let insert_idx = deduped
                .iter()
                .position(|s| s.id == EIGHT_CHAN_MOE_SITE_ID)
                .or_else(|| deduped.iter().position(|s| s.id == FOUR_CHAN_SITE_ID))
                .map_or(0, |i| i + 1);
            deduped.insert(insert_idx, ChanSite::umi_galaxy());
        }
        self.sites = deduped;
        if !self.sites.iter().any(|s| s.id == self.default_site) {
            self.default_site = SiteId::four_chan();
        }
    }

    pub fn get(&self, id: &str) -> Option<&ChanSite> {
        let trimmed = id.trim();
        self.sites
            .iter()
            .find(|s| s.id.as_str().eq_ignore_ascii_case(trimmed))
    }

    pub fn get_by_id(&self, id: &SiteId) -> Option<&ChanSite> {
        self.get(id.as_str())
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut ChanSite> {
        let trimmed = id.trim();
        self.sites
            .iter_mut()
            .find(|s| s.id.as_str().eq_ignore_ascii_case(trimmed))
    }

    pub fn default_chan_site(&self) -> &ChanSite {
        self.get(self.default_site.as_str())
            .or_else(|| self.get(FOUR_CHAN_SITE_ID))
            .or_else(|| self.sites.first())
            .unwrap_or(&FALLBACK_FOUR_CHAN_SITE)
    }

    pub fn default_chan_site_mut(&mut self) -> &mut ChanSite {
        if !self.sites.iter().any(|s| s.id == self.default_site) {
            self.normalize();
        }
        let target = self.default_site.clone();
        if let Some(idx) = self.sites.iter().position(|s| s.id == target) {
            &mut self.sites[idx]
        } else {
            self.sites.insert(0, ChanSite::four_chan());
            self.default_site = SiteId::four_chan();
            &mut self.sites[0]
        }
    }

    pub fn set_default_site(&mut self, id: &SiteId) -> bool {
        if let Some(found) = self.get(id.as_str()).map(|s| s.id.clone()) {
            self.default_site = found;
            true
        } else {
            false
        }
    }

    /// Updates an existing site matching `site.id` in place, or appends `site` if not yet present.
    pub fn upsert_site(&mut self, mut site: ChanSite) -> SiteId {
        site.normalize();
        let id = site.id.clone();
        if let Some(existing) = self.sites.iter_mut().find(|s| s.id == id) {
            *existing = site;
        } else {
            self.sites.push(site);
        }
        id
    }

    /// Appends a new user-defined custom [`ChanSite`], failing if `site.id` is already registered.
    pub fn add_custom_site(&mut self, mut site: ChanSite) -> Result<SiteId, String> {
        site.normalize();
        if self.get_by_id(&site.id).is_some() {
            return Err(format!("ChanSite '{}' is already registered.", site.id));
        }
        let id = site.id.clone();
        self.sites.push(site);
        Ok(id)
    }

    /// Resets a built-in site (`"4chan"`, `"8chan.moe"`, or `"umigalaxy.com"`) back to its factory preset.
    pub fn reset_site(&mut self, id: &SiteId) -> Option<ChanSite> {
        let preset = ChanSite::builtin_preset(id)?;
        let _ = self.upsert_site(preset.clone());
        Some(preset)
    }

    /// Removes a custom [`ChanSite`] by `id` (rejecting built-in `"4chan"`, `"8chan.moe"`, and `"umigalaxy.com"`).
    /// Resets `default_site` to `"4chan"` when the removed site was the active default.
    pub fn remove_custom_site(&mut self, id: &SiteId) -> Result<ChanSite, String> {
        if id.is_builtin() {
            return Err(format!(
                "Built-in ChanSite '{id}' cannot be deleted (use Reset Endpoints instead)."
            ));
        }
        let Some(idx) = self.sites.iter().position(|s| &s.id == id) else {
            return Err(format!("ChanSite '{id}' not found."));
        };
        let removed = self.sites.remove(idx);
        if self.default_site == removed.id {
            self.default_site = SiteId::four_chan();
        }
        Ok(removed)
    }

    /// Builds the deduplicated list of [`scry_core::CookieDomainSpec`]s across all registered
    /// [`ChanSite`]s (leading with `default_site` so primary cookie helpers target the active
    /// default site) followed by all configured `ExternalArchive` providers.
    pub fn all_cookie_domain_specs(
        &self,
        external_archives: &[ExternalArchiveProvider],
    ) -> Vec<scry_core::CookieDomainSpec> {
        let mut out = Vec::with_capacity(self.sites.len() + external_archives.len());
        let def_spec = self.default_chan_site().cookie_domain_spec();
        out.push(def_spec);
        for site in &self.sites {
            let spec = site.cookie_domain_spec();
            if !out.iter().any(|s| s.primary_domain == spec.primary_domain) {
                out.push(spec);
            }
        }
        for arch in external_archives {
            if let Some(spec) = arch.cookie_domain_spec()
                && !out.iter().any(|s| s.primary_domain == spec.primary_domain)
            {
                out.push(spec);
            }
        }
        out
    }

    /// Resolves a site alias, `SiteId`, or persisted route `site` string to a registered [`SiteId`].
    pub fn resolve_site_alias(&self, raw: &str) -> Option<SiteId> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(builtin) = SiteId::resolve_builtin_alias(trimmed) {
            return Some(builtin);
        }
        self.sites
            .iter()
            .find(|s| {
                s.id.as_str().eq_ignore_ascii_case(trimmed)
                    || s.name.eq_ignore_ascii_case(trimmed)
            })
            .map(|s| s.id.clone())
    }

    /// Resolves `raw_route_site` to a registered [`ChanSite`], defaulting empty strings to `"4chan"`.
    pub fn site_for_route_str(&self, raw_route_site: &str) -> &ChanSite {
        if raw_route_site.trim().is_empty() {
            return self
                .get(FOUR_CHAN_SITE_ID)
                .unwrap_or_else(|| self.default_chan_site());
        }
        if let Some(id) = self.resolve_site_alias(raw_route_site)
            && let Some(found) = self.get_by_id(&id)
        {
            return found;
        }
        self.default_chan_site()
    }

    /// Formats a tab title with a `[<site>] ` prefix when `site_id != self.default_site`.
    pub fn format_tab_title(&self, site_id: &SiteId, base_title: &str) -> String {
        let stripped = strip_site_title_prefix(base_title);
        if site_id == &self.default_site {
            stripped.to_string()
        } else {
            format!("[{}] {}", site_id.as_str(), stripped)
        }
    }

    /// Parses a full URL, `<site>:/...` shorthand, or bare shorthand into a [`SiteParsedTarget`]
    /// and optional fragment post number across all registered [`ChanSite`]s and enabled `archives`.
    pub fn parse_target_url_with_post(
        &self,
        input: &str,
        archives: &[ExternalArchiveProvider],
    ) -> Option<(SiteParsedTarget, Option<u64>)> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }

        let fragment_post = trimmed
            .split_once('#')
            .and_then(|(_, frag)| parse_fragment_post_key(frag));

        let mut from_external_archive = false;
        let mut is_explicit_http_url = false;
        let mut has_explicit_site = false;
        let (site_id, path) = if let Some(rest) = trimmed.strip_prefix("chan://") {
            (self.default_site.clone(), rest)
        } else if let Some(rest) = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
        {
            is_explicit_http_url = true;
            if let Some((matched_id, chan_rest)) = self.strip_registered_site_host(rest) {
                has_explicit_site = true;
                (matched_id, chan_rest)
            } else {
                let arch_rest = strip_recognized_archive_host(rest, archives)?;
                from_external_archive = true;
                (SiteId::four_chan(), arch_rest)
            }
        } else if let Some((prefix, after_colon)) = trimmed.split_once(':') {
            let rest = after_colon
                .strip_prefix("//")
                .or_else(|| after_colon.strip_prefix('/'))?;
            let matched_id = self.resolve_site_alias(prefix)?;
            has_explicit_site = true;
            (matched_id, rest)
        } else if let Some((matched_id, rest)) = self.strip_registered_site_host(trimmed) {
            is_explicit_http_url = true;
            has_explicit_site = true;
            (matched_id, rest)
        } else if let Some(arch_rest) = strip_recognized_archive_host(trimmed, archives) {
            from_external_archive = true;
            (SiteId::four_chan(), arch_rest)
        } else {
            (self.default_site.clone(), trimmed)
        };

        let dialect = self
            .get_by_id(&site_id)
            .map(|s| s.dialect)
            .unwrap_or(ChanDialect::FourChan);

        let path_no_frag = path.split('#').next().unwrap_or(path);
        let (path_only, query_opt) = path_no_frag
            .split_once('?')
            .map_or((path_no_frag, None), |(p, q)| (p, Some(q)));
        let query_page = query_opt.and_then(parse_query_page_param);
        let segments: Vec<&str> = path_only
            .split('/')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();

        if dialect == ChanDialect::UmiGalaxy
            && !from_external_archive
            && (is_explicit_http_url
                || segments
                    .first()
                    .is_some_and(|s| s.eq_ignore_ascii_case("explore")))
        {
            let explore_segs = match segments.as_slice() {
                [] => &[][..],
                [first, rest @ ..] if first.eq_ignore_ascii_case("explore") => rest,
                _ => return None,
            };
            let target = match explore_segs {
                [] => Some(SiteParsedTarget::Board {
                    target: BoardTarget {
                        site: site_id,
                        spec: BoardSpec::Overboard(OverboardKind::All),
                    },
                    page: query_page.unwrap_or(1),
                }),
                [spec_raw] => {
                    let spec = parse_spec_segment(spec_raw, dialect, false)?;
                    Some(SiteParsedTarget::Board {
                        target: BoardTarget {
                            site: site_id,
                            spec,
                        },
                        page: query_page.unwrap_or(1),
                    })
                }
                [spec_raw, third] if third.eq_ignore_ascii_case("catalog") => {
                    let spec = parse_spec_segment(spec_raw, dialect, false)?;
                    Some(SiteParsedTarget::Catalog(BoardTarget {
                        site: site_id,
                        spec,
                    }))
                }
                [board_raw, thread_no_str, ..] if !board_raw.eq_ignore_ascii_case("overboard") => {
                    let thread_no = thread_no_str.parse::<u64>().ok().filter(|&n| n > 0)?;
                    let board = BoardCode::parse(board_raw)?;
                    Some(SiteParsedTarget::Thread(ThreadKey {
                        site: site_id,
                        board,
                        thread_no,
                    }))
                }
                _ => None,
            };
            return Some((target?, fragment_post));
        }

        let (target, implied_post) = match segments.as_slice() {
            [] if has_explicit_site
                && !from_external_archive
                && matches!(dialect, ChanDialect::LynxChan | ChanDialect::UmiGalaxy) =>
            (
                Some(SiteParsedTarget::Board {
                    target: BoardTarget {
                        site: site_id,
                        spec: BoardSpec::Overboard(OverboardKind::All),
                    },
                    page: query_page.unwrap_or(1),
                }),
                None,
            ),
            [cmd]
                if !from_external_archive
                    && (cmd.eq_ignore_ascii_case("archive")
                        || cmd.eq_ignore_ascii_case("archives")
                        || cmd.eq_ignore_ascii_case("local")) =>
            {
                (Some(SiteParsedTarget::Archive { board_code: None }), None)
            }
            [spec_raw] => {
                let spec = parse_spec_segment(spec_raw, dialect, from_external_archive)?;
                (
                    Some(SiteParsedTarget::Board {
                        target: BoardTarget {
                            site: site_id,
                            spec,
                        },
                        page: query_page.unwrap_or(1),
                    }),
                    None,
                )
            }
            [first, second] => {
                if !from_external_archive
                    && (second.eq_ignore_ascii_case("archive")
                        || second.eq_ignore_ascii_case("archives"))
                    && let Some(b) = BoardCode::parse(first)
                {
                    (
                        Some(SiteParsedTarget::Archive {
                            board_code: Some(b.as_str().to_string()),
                        }),
                        None,
                    )
                } else if (second.eq_ignore_ascii_case("catalog")
                    || second.eq_ignore_ascii_case("catalog.html")
                    || second.eq_ignore_ascii_case("catalog.json"))
                    && let Some(spec) = parse_spec_segment(first, dialect, from_external_archive)
                {
                    (
                        Some(SiteParsedTarget::Catalog(BoardTarget {
                            site: site_id,
                            spec,
                        })),
                        None,
                    )
                } else if first.eq_ignore_ascii_case("catalog")
                    && let Some(spec) = parse_spec_segment(second, dialect, from_external_archive)
                {
                    (
                        Some(SiteParsedTarget::Catalog(BoardTarget {
                            site: site_id,
                            spec,
                        })),
                        None,
                    )
                } else if second.eq_ignore_ascii_case("index.html")
                    && let Some(spec) = parse_spec_segment(first, dialect, from_external_archive)
                {
                    (
                        Some(SiteParsedTarget::Board {
                            target: BoardTarget {
                                site: site_id,
                                spec,
                            },
                            page: 1,
                        }),
                        None,
                    )
                } else if let Some(page_num_str) = second
                    .strip_suffix(".html")
                    .or_else(|| second.strip_suffix(".json"))
                    && let Ok(page) = page_num_str.parse::<u32>()
                    && page >= 1
                    && let Some(spec) = parse_spec_segment(first, dialect, from_external_archive)
                {
                    (
                        Some(SiteParsedTarget::Board {
                            target: BoardTarget {
                                site: site_id,
                                spec,
                            },
                            page,
                        }),
                        None,
                    )
                } else if let Some(spec) = parse_spec_segment(first, dialect, from_external_archive)
                    && let Ok(num) = second.parse::<u64>()
                {
                    match spec {
                        BoardSpec::Multi(_) | BoardSpec::Overboard(_) => {
                            let page = u32::try_from(num).ok().filter(|&p| p >= 1)?;
                            (
                                Some(SiteParsedTarget::Board {
                                    target: BoardTarget {
                                        site: site_id,
                                        spec,
                                    },
                                    page,
                                }),
                                None,
                            )
                        }
                        BoardSpec::Single(board) => {
                            if is_explicit_http_url
                                && !from_external_archive
                                && dialect == ChanDialect::FourChan
                                && (2..=15).contains(&num)
                            {
                                (
                                    Some(SiteParsedTarget::Board {
                                        target: BoardTarget {
                                            site: site_id,
                                            spec: BoardSpec::Single(board),
                                        },
                                        page: num as u32,
                                    }),
                                    None,
                                )
                            } else {
                                (
                                    Some(SiteParsedTarget::Thread(ThreadKey {
                                        site: site_id,
                                        board,
                                        thread_no: num,
                                    })),
                                    None,
                                )
                            }
                        }
                    }
                } else {
                    (None, None)
                }
            }
            [board_raw, kind_seg, thread_no_str, ..]
                if kind_seg.eq_ignore_ascii_case("thread")
                    || kind_seg.eq_ignore_ascii_case("res")
                    || kind_seg.eq_ignore_ascii_case("last") =>
            {
                let board = BoardCode::parse(board_raw)?;
                let clean_no = thread_no_str
                    .strip_suffix(".html")
                    .or_else(|| thread_no_str.strip_suffix(".json"))
                    .unwrap_or(thread_no_str);
                if let Ok(thread_no) = clean_no.parse::<u64>() {
                    (
                        Some(SiteParsedTarget::Thread(ThreadKey {
                            site: site_id,
                            board,
                            thread_no,
                        })),
                        None,
                    )
                } else {
                    (None, None)
                }
            }
            [board_raw, page_kw, page_str]
                if page_kw.eq_ignore_ascii_case("page")
                    && let Ok(page) = page_str.parse::<u32>()
                    && page >= 1 =>
            {
                let spec = parse_spec_segment(board_raw, dialect, from_external_archive)?;
                (
                    Some(SiteParsedTarget::Board {
                        target: BoardTarget {
                            site: site_id,
                            spec,
                        },
                        page,
                    }),
                    None,
                )
            }
            [board_raw, post_kw, post_no_str, ..] if post_kw.eq_ignore_ascii_case("post") => {
                let board = BoardCode::parse(board_raw)?;
                if let Some(post_key) = parse_fragment_post_key(post_no_str) {
                    let raw_no = super::post::decode_archive_subpost_key(post_key)
                        .map(|(no, _)| no)
                        .unwrap_or(post_key);
                    (
                        Some(SiteParsedTarget::ArchivePost {
                            site: site_id,
                            board,
                            post_no: raw_no,
                        }),
                        Some(post_key),
                    )
                } else {
                    (None, None)
                }
            }
            _ => (None, None),
        };

        Some((target?, fragment_post.or(implied_post)))
    }

    fn strip_registered_site_host<'a>(&self, s: &'a str) -> Option<(SiteId, &'a str)> {
        let (host_part, rest) = match s.find(['/', '?', '#']) {
            Some(idx) => {
                let host = s.get(..idx)?;
                let after = if s.as_bytes().get(idx) == Some(&b'/') {
                    s.get(idx + 1..)?
                } else {
                    s.get(idx..)?
                };
                (host, after)
            }
            None => (s, ""),
        };

        if host_part.contains('.')
            && let Some(builtin) = SiteId::resolve_builtin_alias(host_part)
        {
            return Some((builtin, rest));
        }
        for site in &self.sites {
            let bases: &[&String] = if site.dialect == ChanDialect::UmiGalaxy {
                &[&site.api_base, &site.sys_base, &site.static_base]
            } else {
                &[
                    &site.api_base,
                    &site.sys_base,
                    &site.image_base,
                    &site.static_base,
                ]
            };
            for base in bases {
                let authority = extract_authority_from_url(base);
                if !authority.is_empty() && host_matches_configured(host_part, authority) {
                    return Some((site.id.clone(), rest));
                }
            }
        }
        None
    }
}

/// Strips a leading `[<site_id>] ` prefix from a formatted tab title when `<site_id>` is a valid [`SiteId`].
pub fn strip_site_title_prefix(title: &str) -> &str {
    let trimmed = title.trim();
    if let Some(after_open) = trimmed.strip_prefix('[')
        && let Some((inside, rest)) = after_open.split_once("] ")
        && SiteId::parse(inside).is_some()
    {
        return rest;
    }
    trimmed
}

fn extract_authority_from_url(url: &str) -> &str {
    let trimmed = url.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
}

fn parse_query_page_param(query: &str) -> Option<u32> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k.trim().eq_ignore_ascii_case("page")
            && let Ok(page) = v.trim().parse::<u32>()
            && page >= 1
        {
            return Some(page);
        }
    }
    None
}

fn parse_spec_segment(
    raw: &str,
    dialect: ChanDialect,
    from_external_archive: bool,
) -> Option<BoardSpec> {
    if from_external_archive {
        BoardCode::parse(raw).map(BoardSpec::Single)
    } else {
        BoardSpec::parse_for_dialect(raw, dialect)
    }
}

/// A target destination parsed from user input (URL or shorthand format).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParsedTarget {
    Board { board_code: String },
    Catalog { board_code: String },
    Thread { board_code: String, thread_no: u64 },
    ArchivePost { board_code: String, post_no: u64 },
    Archive { board_code: Option<String> },
}

fn host_matches_configured(host_part: &str, candidate: &str) -> bool {
    !candidate.is_empty()
        && (host_part.eq_ignore_ascii_case(candidate)
            || host_part
                .strip_prefix("www.")
                .is_some_and(|h| h.eq_ignore_ascii_case(candidate)))
}

fn strip_recognized_archive_host<'a>(
    s: &'a str,
    archives: &[ExternalArchiveProvider],
) -> Option<&'a str> {
    let slash_idx = s.find('/')?;
    let host_part = s.get(..slash_idx)?;
    let rest = s.get(slash_idx + 1..)?;

    for arch in archives.iter().filter(|a| a.enabled) {
        let dom = extract_domain_from_url(&arch.domain);
        let base_host = extract_domain_from_url(&arch.base_url);
        if host_matches_configured(host_part, &dom)
            || host_matches_configured(host_part, &base_host)
        {
            return Some(rest);
        }
    }

    None
}

fn parse_fragment_post_key(frag: &str) -> Option<u64> {
    let f = frag
        .trim()
        .trim_start_matches(['p', 'P', 'q', 'Q']);
    if f.is_empty() {
        return None;
    }
    if let Some((no_str, sub_str)) = f.split_once([',', '_']) {
        let no = no_str.parse::<u64>().ok()?;
        let sub = sub_str.parse::<u64>().ok().unwrap_or(0);
        Some(encode_archive_subpost_key(no, sub))
    } else {
        f.parse::<u64>().ok()
    }
}

/// Parses an input string (4chan/`8chan.moe` URL, configured/built-in `ExternalArchive` URL,
/// `<site>:/...` shorthand, or bare `board` / `board/thread_no`) into a [`ParsedTarget`] and an
/// optional `#p<post_no>` / `#q<post_no>` / `#<post_no>` fragment.
pub fn parse_target_url_with_post_and_archives(
    input: &str,
    archives: &[ExternalArchiveProvider],
) -> Option<(ParsedTarget, Option<u64>)> {
    let reg = SiteRegistry::default();
    let (site_target, post) = reg.parse_target_url_with_post(input, archives)?;
    let legacy = match site_target {
        SiteParsedTarget::Board { target, .. } => ParsedTarget::Board {
            board_code: target.spec.as_route_code(),
        },
        SiteParsedTarget::Catalog(target) => ParsedTarget::Catalog {
            board_code: target.spec.as_route_code(),
        },
        SiteParsedTarget::Thread(key) => ParsedTarget::Thread {
            board_code: key.board.as_str().to_string(),
            thread_no: key.thread_no,
        },
        SiteParsedTarget::ArchivePost { board, post_no, .. } => ParsedTarget::ArchivePost {
            board_code: board.as_str().to_string(),
            post_no,
        },
        SiteParsedTarget::Archive { board_code } => ParsedTarget::Archive { board_code },
    };
    Some((legacy, post))
}

/// Parses an input string (full URL, shorthand `board`, or `board/thread_no`) into a board/thread target
/// and an optional `#p<post_no>` fragment post number using built-in `ExternalArchive` providers.
pub fn parse_target_url_with_post(input: &str) -> Option<(ParsedTarget, Option<u64>)> {
    parse_target_url_with_post_and_archives(input, &default_external_archive_providers())
}

/// Parses an input string (full URL, shorthand `board`, or `board/thread_no`) into a board or thread target.
pub fn parse_target_url(input: &str) -> Option<ParsedTarget> {
    parse_target_url_with_post(input).map(|(target, _)| target)
}

/// Parses an input string with explicit `ExternalArchive` providers into a [`ParsedTarget`].
pub fn parse_target_url_with_archives(
    input: &str,
    archives: &[ExternalArchiveProvider],
) -> Option<ParsedTarget> {
    parse_target_url_with_post_and_archives(input, archives).map(|(target, _)| target)
}

pub const DEFAULT_CHAN_API_MIN_INTERVAL_MS: u64 = 1050;
pub const DEFAULT_CHAN_MEDIA_MAX_CONCURRENT: usize = 6;
pub const DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS: u64 = 1500;
pub const DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT: usize = 3;
pub const DEFAULT_ARCHIVE_API_BURST: usize = 2;
pub const CHAN_SAME_THREAD_MIN_POLL_INTERVAL: std::time::Duration =
    std::time::Duration::from_secs(10);

const CHAN_SITE_BUCKET_PREFIX: &str = "chan:site";
const CHAN_ARCHIVE_BUCKET_PREFIX: &str = "chan:archive";

/// Logical remote origin bucket key mapping imageboard sites and external archives onto
/// [`scry_plugin_sdk::EndpointRateLimiter`] bucket namespaces.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RateLimitOrigin {
    ChanSite,
    Site(SiteId),
    ExternalArchive(String),
}

impl RateLimitOrigin {
    pub fn for_site(site_id: &SiteId) -> Self {
        if site_id == FOUR_CHAN_SITE_ID {
            Self::ChanSite
        } else {
            Self::Site(site_id.clone())
        }
    }

    pub fn external_archive(domain: impl Into<String>) -> Self {
        let normalized = domain
            .into()
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        Self::ExternalArchive(normalized)
    }

    pub fn bucket_key(&self) -> String {
        match self {
            Self::ChanSite => format!("{CHAN_SITE_BUCKET_PREFIX}:{FOUR_CHAN_SITE_ID}"),
            Self::Site(site_id) => {
                if site_id == FOUR_CHAN_SITE_ID {
                    format!("{CHAN_SITE_BUCKET_PREFIX}:{FOUR_CHAN_SITE_ID}")
                } else {
                    format!("{CHAN_SITE_BUCKET_PREFIX}:{site_id}")
                }
            }
            Self::ExternalArchive(domain) => format!("{CHAN_ARCHIVE_BUCKET_PREFIX}:{domain}"),
        }
    }
}

/// Imageboard rate-limiter and media concurrency configuration projected onto
/// [`scry_plugin_sdk::EndpointRateLimitConfig`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitConfig {
    pub enforce_rate_limits: bool,
    pub chan_api_min_interval_ms: u64,
    pub chan_media_max_concurrent: usize,
    pub archive_api_min_interval_ms: u64,
    pub archive_media_max_concurrent: usize,
    pub archive_interval_overrides_ms: std::collections::HashMap<String, u64>,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            enforce_rate_limits: true,
            chan_api_min_interval_ms: DEFAULT_CHAN_API_MIN_INTERVAL_MS,
            chan_media_max_concurrent: DEFAULT_CHAN_MEDIA_MAX_CONCURRENT,
            archive_api_min_interval_ms: DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS,
            archive_media_max_concurrent: DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT,
            archive_interval_overrides_ms: std::collections::HashMap::new(),
        }
    }
}

impl RateLimitConfig {
    pub fn api_params_for(&self, origin: &RateLimitOrigin) -> (std::time::Duration, f64) {
        let ep = self.to_endpoint_config();
        let bcfg = ep.bucket_for(&origin.bucket_key());
        (bcfg.min_interval, bcfg.burst as f64)
    }

    pub fn media_limit_for(&self, origin: &RateLimitOrigin) -> usize {
        self.to_endpoint_config()
            .media_limit_for(&origin.bucket_key())
    }

    pub fn to_endpoint_config(&self) -> scry_plugin_sdk::EndpointRateLimitConfig {
        use scry_plugin_sdk::{EndpointBucketConfig, EndpointRateLimitConfig};
        use std::collections::HashMap;
        use std::time::Duration;

        let site_bucket =
            EndpointBucketConfig::new(Duration::from_millis(self.chan_api_min_interval_ms.max(1)))
                .with_burst(1)
                .with_background_floor(0);
        let archive_bucket = EndpointBucketConfig::new(Duration::from_millis(
            self.archive_api_min_interval_ms.max(1),
        ))
        .with_burst(DEFAULT_ARCHIVE_API_BURST)
        .with_background_floor(0);

        let mut bucket_overrides = HashMap::new();
        bucket_overrides.insert(CHAN_SITE_BUCKET_PREFIX.to_string(), site_bucket);
        bucket_overrides.insert(CHAN_ARCHIVE_BUCKET_PREFIX.to_string(), archive_bucket);
        for (domain, ms) in &self.archive_interval_overrides_ms {
            let norm = domain
                .trim()
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_ascii_lowercase();
            if !norm.is_empty() {
                bucket_overrides.insert(
                    format!("{CHAN_ARCHIVE_BUCKET_PREFIX}:{norm}"),
                    EndpointBucketConfig::new(Duration::from_millis((*ms).max(1)))
                        .with_burst(DEFAULT_ARCHIVE_API_BURST)
                        .with_background_floor(0),
                );
            }
        }

        let mut media_concurrency_overrides = HashMap::new();
        media_concurrency_overrides.insert(
            CHAN_SITE_BUCKET_PREFIX.to_string(),
            self.chan_media_max_concurrent.max(1),
        );
        media_concurrency_overrides.insert(
            CHAN_ARCHIVE_BUCKET_PREFIX.to_string(),
            self.archive_media_max_concurrent.max(1),
        );

        let mut resource_min_interval_overrides = HashMap::new();
        resource_min_interval_overrides.insert(
            CHAN_SITE_BUCKET_PREFIX.to_string(),
            CHAN_SAME_THREAD_MIN_POLL_INTERVAL,
        );

        EndpointRateLimitConfig {
            enforce_rate_limits: self.enforce_rate_limits,
            default_bucket: site_bucket,
            bucket_overrides,
            default_media_max_concurrent: self.chan_media_max_concurrent.max(1),
            media_concurrency_overrides,
            default_resource_min_interval: None,
            resource_min_interval_overrides,
        }
    }

    pub fn from_endpoint_config(cfg: &scry_plugin_sdk::EndpointRateLimitConfig) -> Self {
        let mut archive_interval_overrides_ms = std::collections::HashMap::new();
        let prefix = format!("{CHAN_ARCHIVE_BUCKET_PREFIX}:");
        for (k, v) in &cfg.bucket_overrides {
            if let Some(domain) = k.strip_prefix(&prefix)
                && !domain.is_empty()
            {
                archive_interval_overrides_ms
                    .insert(domain.to_string(), v.min_interval.as_millis() as u64);
            }
        }
        Self {
            enforce_rate_limits: cfg.enforce_rate_limits,
            chan_api_min_interval_ms: cfg
                .bucket_for(CHAN_SITE_BUCKET_PREFIX)
                .min_interval
                .as_millis() as u64,
            chan_media_max_concurrent: cfg
                .media_concurrency_overrides
                .get(CHAN_SITE_BUCKET_PREFIX)
                .copied()
                .unwrap_or(cfg.default_media_max_concurrent),
            archive_api_min_interval_ms: cfg
                .bucket_for(CHAN_ARCHIVE_BUCKET_PREFIX)
                .min_interval
                .as_millis() as u64,
            archive_media_max_concurrent: cfg
                .media_concurrency_overrides
                .get(CHAN_ARCHIVE_BUCKET_PREFIX)
                .copied()
                .unwrap_or(DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT),
            archive_interval_overrides_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_target_url_shorthands() {
        // Shorthand board: "g", "/g/", "/g"
        assert_eq!(
            parse_target_url("g"),
            Some(ParsedTarget::Board { board_code: "g".to_string() })
        );
        assert_eq!(
            parse_target_url("/g/"),
            Some(ParsedTarget::Board { board_code: "g".to_string() })
        );
        assert_eq!(
            parse_target_url("/v"),
            Some(ParsedTarget::Board { board_code: "v".to_string() })
        );

        // Shorthand thread: "g/123456", "/g/123456", "g/thread/123456"
        assert_eq!(
            parse_target_url("g/123456"),
            Some(ParsedTarget::Thread { board_code: "g".to_string(), thread_no: 123456 })
        );
        assert_eq!(
            parse_target_url("/g/123456"),
            Some(ParsedTarget::Thread { board_code: "g".to_string(), thread_no: 123456 })
        );
        assert_eq!(
            parse_target_url("g/thread/123456"),
            Some(ParsedTarget::Thread { board_code: "g".to_string(), thread_no: 123456 })
        );
    }

    #[test]
    fn test_parse_target_url_full_urls() {
        assert_eq!(
            parse_target_url("https://boards.4channel.org/g/"),
            Some(ParsedTarget::Board { board_code: "g".to_string() })
        );
        assert_eq!(
            parse_target_url("https://boards.4chan.org/v/thread/998877"),
            Some(ParsedTarget::Thread { board_code: "v".to_string(), thread_no: 998877 })
        );
        assert_eq!(
            parse_target_url("https://boards.4channel.org/biz/thread/112233/crypto-general"),
            Some(ParsedTarget::Thread { board_code: "biz".to_string(), thread_no: 112233 })
        );
        assert_eq!(
            parse_target_url("chan://g"),
            Some(ParsedTarget::Board { board_code: "g".to_string() })
        );
        assert_eq!(
            parse_target_url("chan://g/123456"),
            Some(ParsedTarget::Thread { board_code: "g".to_string(), thread_no: 123456 })
        );
        assert_eq!(
            parse_target_url_with_post("https://boards.4chan.org/g/thread/123456#p123789"),
            Some((
                ParsedTarget::Thread {
                    board_code: "g".to_string(),
                    thread_no: 123456
                },
                Some(123789)
            ))
        );
    }

    #[test]
    fn test_parse_target_url_rejects_foreign_domains_and_schemes() {
        assert_eq!(parse_target_url("https://example.com"), None);
        assert_eq!(parse_target_url("https://example.com/12345"), None);
        assert_eq!(parse_target_url("https://notes.local/welcome"), None);
        assert_eq!(parse_target_url("notes://welcome"), None);
        assert_eq!(parse_target_url("note:todo"), None);
        assert_eq!(parse_target_url("scry://settings"), None);
        assert_eq!(parse_target_url("example.com"), None);
    }

    #[test]
    fn test_parse_target_url_respects_configured_enabled_archives_and_rejects_wildcard_subdomains() {
        let mut archives = default_external_archive_providers();
        // Enabled palanq matches both domain (`palanq.win`) and base_url host (`archive.palanq.win`)
        assert_eq!(
            parse_target_url_with_post_and_archives(
                "https://archive.palanq.win/c/thread/12345/#p12350",
                &archives,
            ),
            Some((
                ParsedTarget::Thread {
                    board_code: "c".to_string(),
                    thread_no: 12345,
                },
                Some(12350),
            ))
        );
        assert_eq!(
            parse_target_url_with_post_and_archives(
                "https://palanq.win/c/thread/12345",
                &archives,
            ),
            Some((
                ParsedTarget::Thread {
                    board_code: "c".to_string(),
                    thread_no: 12345,
                },
                None,
            ))
        );

        // Unconfigured `archive.<domain>` wildcard subdomain must NOT match
        assert_eq!(
            parse_target_url_with_post_and_archives(
                "https://archive.desuarchive.org/g/thread/12345",
                &archives,
            ),
            None
        );

        // Disabling palanq stops claiming both `palanq.win` and `archive.palanq.win`
        for a in &mut archives {
            if a.id == "palanq" {
                a.enabled = false;
            }
        }
        assert_eq!(
            parse_target_url_with_post_and_archives(
                "https://archive.palanq.win/c/thread/12345",
                &archives,
            ),
            None
        );
        assert_eq!(
            parse_target_url_with_post_and_archives(
                "https://palanq.win/c/thread/12345",
                &archives,
            ),
            None
        );

        // Deleting desuarchive from configured archives stops claiming `desuarchive.org`
        archives.retain(|a| a.id != "desuarchive");
        assert_eq!(
            parse_target_url_with_post_and_archives(
                "https://desuarchive.org/g/thread/12345",
                &archives,
            ),
            None
        );
        // Empty configured archives list claims zero archive domains
        assert_eq!(
            parse_target_url_with_post_and_archives(
                "https://desuarchive.org/g/thread/12345",
                &[],
            ),
            None
        );
    }

    #[test]
    fn test_site_id_dialect_eight_chan_moe_and_site_registry_crud() {
        use scry_core::CookieClass;

        // 1. SiteId validation
        assert_eq!(SiteId::four_chan().as_str(), "4chan");
        assert_eq!(SiteId::eight_chan_moe().as_str(), "8chan.moe");
        assert_eq!(
            SiteId::parse("  My_Site-01.org ").map(|id| id.as_str().to_string()),
            Some("my_site-01.org".to_string())
        );
        assert_eq!(SiteId::parse(""), None);
        assert_eq!(SiteId::parse("../evil"), None);
        assert_eq!(SiteId::parse("bad/slash"), None);
        assert_eq!(SiteId::parse("bad:colon"), None);

        // 2. Built-in 4chan vs 8chan.moe origins, dialects, and CookieDomainSpecs
        let four = ChanSite::four_chan();
        assert_eq!(four.id, SiteId::four_chan());
        assert_eq!(four.dialect, ChanDialect::FourChan);
        let four_spec = four.cookie_domain_spec();
        assert_eq!(four_spec.primary_domain, "4chan.org");
        assert_eq!(
            four_spec.default_bare_cookie_name.as_deref(),
            Some("4chan_pass")
        );

        let moe = ChanSite::eight_chan_moe();
        assert_eq!(moe.id, SiteId::eight_chan_moe());
        assert_eq!(moe.name, "8chan.moe");
        assert_eq!(moe.dialect, ChanDialect::LynxChan);
        assert_eq!(moe.api_base, "https://8chan.moe");
        assert_eq!(moe.image_base, "https://8chan.moe");
        assert_eq!(moe.static_base, "https://8chan.moe");
        assert_eq!(moe.sys_base, "https://8chan.moe");
        let moe_spec = moe.cookie_domain_spec();
        assert_eq!(moe_spec.primary_domain, "8chan.moe");
        assert_eq!(
            moe_spec.default_bare_cookie_name, None,
            "8chan.moe must NEVER fall back bare cookies to 4chan_pass"
        );
        let specs = [moe_spec.clone()];
        assert_eq!(
            CookieClass::classify_default("powblock", "8chan.moe", &specs),
            CookieClass::Access
        );
        assert_eq!(
            CookieClass::classify_default("bypass", "8chan.moe", &specs),
            CookieClass::Access
        );
        assert_eq!(
            CookieClass::classify_default("login", "8chan.moe", &specs),
            CookieClass::Account
        );
        assert_eq!(
            CookieClass::classify_default("hash", "8chan.moe", &specs),
            CookieClass::Account
        );

        // 3. SiteRegistry pre-seeded with 4chan & 8chan.moe, default_site = 4chan, CRUD & domain specs
        let mut reg = SiteRegistry::default();
        assert_eq!(reg.default_site, SiteId::four_chan());
        assert_eq!(reg.default_chan_site().id, SiteId::four_chan());
        assert!(reg.get("4chan").is_some());
        assert!(reg.get("8chan.moe").is_some());

        // Built-in sites cannot be removed
        assert!(reg.remove_custom_site(&SiteId::four_chan()).is_err());
        assert!(reg.remove_custom_site(&SiteId::eight_chan_moe()).is_err());

        // Add custom LynxChan site, select as default, inspect all_cookie_domain_specs, then remove -> default resets to 4chan
        let custom_id = SiteId::parse("lain-lynx").unwrap();
        let custom_site = ChanSite {
            id: custom_id.clone(),
            name: "Lain Lynx".to_string(),
            dialect: ChanDialect::LynxChan,
            api_base: "https://chan.example.org/".to_string(),
            image_base: "https://chan.example.org/".to_string(),
            static_base: "https://chan.example.org/".to_string(),
            sys_base: "https://chan.example.org/".to_string(),
        };
        assert_eq!(reg.add_custom_site(custom_site).unwrap(), custom_id);
        assert!(reg.add_custom_site(ChanSite::four_chan()).is_err());
        assert!(reg.set_default_site(&custom_id));
        assert_eq!(reg.default_chan_site().api_base, "https://chan.example.org");

        let all_specs = reg.all_cookie_domain_specs(&default_external_archive_providers());
        assert_eq!(
            all_specs[0].primary_domain, "chan.example.org",
            "default_site domain spec must lead so primary_chan_domain resolves to active default site"
        );
        assert!(all_specs.iter().any(|s| s.primary_domain == "4chan.org"));
        assert!(all_specs.iter().any(|s| s.primary_domain == "8chan.moe"));
        assert!(all_specs.iter().any(|s| s.primary_domain == "desuarchive.org"));

        let removed = reg.remove_custom_site(&custom_id).unwrap();
        assert_eq!(removed.id, custom_id);
        assert_eq!(
            reg.default_site,
            SiteId::four_chan(),
            "removing the active default custom site must fall back default_site to 4chan"
        );
    }

    #[test]
    fn test_umi_galaxy_builtin_site_dialect_and_capabilities() {
        assert_eq!(UMI_GALAXY_SITE_ID, "umigalaxy.com");
        let id = SiteId::umi_galaxy();
        assert_eq!(id.as_str(), "umigalaxy.com");
        assert!(id.is_builtin());

        let site = ChanSite::umi_galaxy();
        assert_eq!(site.id, id);
        assert_eq!(site.dialect, ChanDialect::UmiGalaxy);
        assert_eq!(site.dialect.label(), "Umi Galaxy");
        assert_eq!(site.dialect.as_key(), "umi_galaxy");
        assert_eq!(site.api_base, "https://umigalaxy.com");
        assert_eq!(site.image_base, "https://media.umigalaxy.com");
        assert_eq!(site.static_base, "https://umigalaxy.com");
        assert_eq!(site.sys_base, "https://umigalaxy.com");
        assert!(!site.supports_posting());
        assert!(!site.capabilities().supports_posting);
        assert!(ChanSite::four_chan().supports_posting());
        assert!(ChanSite::eight_chan_moe().supports_posting());
        assert!(ChanDialect::FourChan.supports_posting());
        assert!(ChanDialect::LynxChan.supports_posting());
        assert!(!ChanDialect::UmiGalaxy.supports_posting());

        let cookie_spec = site.cookie_domain_spec();
        assert_eq!(cookie_spec.primary_domain, "umigalaxy.com");
        assert_eq!(cookie_spec.default_bare_cookie_name, None);
        assert!(cookie_spec.alias_domains.iter().any(|a| a == "media.umigalaxy.com"));
        assert!(cookie_spec.alias_domains.iter().any(|a| a == "slop.umigalaxy.com"));

        let mut reg = SiteRegistry::default();
        assert_eq!(reg.default_site, SiteId::four_chan());
        assert!(reg.get(FOUR_CHAN_SITE_ID).is_some());
        assert!(reg.get(EIGHT_CHAN_MOE_SITE_ID).is_some());
        assert!(reg.get(UMI_GALAXY_SITE_ID).is_some());
        assert!(reg.remove_custom_site(&SiteId::umi_galaxy()).is_err());
        assert_eq!(
            reg.resolve_site_alias("umigalaxy"),
            Some(SiteId::umi_galaxy())
        );
        assert_eq!(
            reg.resolve_site_alias("umigalaxy.com"),
            Some(SiteId::umi_galaxy())
        );
        assert_eq!(
            reg.resolve_site_alias("slop.umigalaxy.com"),
            Some(SiteId::umi_galaxy())
        );
        // Normalize restores missing umigalaxy.com built-in
        reg.sites.retain(|s| s.id != UMI_GALAXY_SITE_ID);
        reg.normalize();
        assert!(reg.get(UMI_GALAXY_SITE_ID).is_some());
    }

    #[test]
    fn test_board_code_allows_internal_hyphens_and_enforces_safety() {
        // Valid single-char, underscore, and internal-hyphen board codes
        assert_eq!(BoardCode::parse("g").map(|b| b.as_str().to_string()), Some("g".to_string()));
        assert_eq!(
            BoardCode::parse("/Anime-Manga/").map(|b| b.as_str().to_string()),
            Some("anime-manga".to_string())
        );
        assert_eq!(
            BoardCode::parse("a-b_c-1").map(|b| b.as_str().to_string()),
            Some("a-b_c-1".to_string())
        );
        let max_32 = format!("a{}z", "-".repeat(30));
        assert!(BoardCode::parse(&max_32).is_some());
        assert!(BoardCode::parse(&format!("a{}z", "b".repeat(31))).is_none());

        // Leading/trailing hyphen or underscore, empty, path traversal, and MultiBoard `+` rejected
        assert!(BoardCode::parse("").is_none());
        assert!(BoardCode::parse("-").is_none());
        assert!(BoardCode::parse("_").is_none());
        assert!(BoardCode::parse("-anime").is_none());
        assert!(BoardCode::parse("anime-").is_none());
        assert!(BoardCode::parse("_anime").is_none());
        assert!(BoardCode::parse("anime_").is_none());
        assert!(BoardCode::parse("..").is_none());
        assert!(BoardCode::parse("a..b").is_none());
        assert!(BoardCode::parse("anime-manga+technology").is_none());

        // MultiBoard `+` with hyphenated boards works cleanly
        let multi = BoardSpec::parse_for_dialect("anime-manga+technology+ai", ChanDialect::UmiGalaxy)
            .expect("hyphenated multi-board must parse");
        assert_eq!(multi.as_route_code(), "anime-manga+technology+ai");
        assert_eq!(multi.boards().len(), 3);
    }

    #[test]
    fn test_umi_galaxy_url_routing_canonical_urls_and_unclaimed_paths() {
        let reg = SiteRegistry::default();
        let archives = default_external_archive_providers();
        let umi = SiteId::umi_galaxy();

        // Overboard dialect parsing
        assert_eq!(
            BoardSpec::parse_for_dialect("overboard", ChanDialect::UmiGalaxy),
            Some(BoardSpec::Overboard(OverboardKind::All))
        );
        // Umi Galaxy has no /sfw/ overboard variant — it parses as a normal single board
        assert_eq!(
            BoardSpec::parse_for_dialect("sfw", ChanDialect::UmiGalaxy),
            Some(BoardSpec::Single(BoardCode::parse("sfw").unwrap()))
        );

        // Canonical URLs & API URLs
        let site = ChanSite::umi_galaxy();
        assert_eq!(site.boards_url(), "https://umigalaxy.com/explore");
        assert_eq!(
            site.catalog_url("anime-manga"),
            "https://umigalaxy.com/explore/anime-manga/catalog"
        );
        assert_eq!(
            site.index_page_url("anime-manga", 1),
            "https://umigalaxy.com/explore/anime-manga"
        );
        assert_eq!(
            site.index_page_url("technology", 2),
            "https://umigalaxy.com/explore/technology?page=2"
        );
        assert_eq!(
            site.thread_url("technology", 3721),
            "https://umigalaxy.com/explore/technology/3721"
        );
        assert_eq!(
            site.canonical_board_uri("anime-manga", 1),
            "https://umigalaxy.com/explore/anime-manga"
        );
        assert_eq!(
            site.canonical_board_uri("technology", 3),
            "https://umigalaxy.com/explore/technology?page=3"
        );
        assert_eq!(
            site.canonical_catalog_uri("overboard"),
            "https://umigalaxy.com/explore/overboard/catalog"
        );
        assert_eq!(
            site.canonical_thread_uri("technology", 3721, None),
            "https://umigalaxy.com/explore/technology/3721"
        );
        assert_eq!(
            site.canonical_thread_uri("technology", 3721, Some(3750)),
            "https://umigalaxy.com/explore/technology/3721#p3750"
        );

        // Bare root & /explore -> overboard page 1
        let overboard_page1 = (
            SiteParsedTarget::Board {
                target: BoardTarget {
                    site: umi.clone(),
                    spec: BoardSpec::Overboard(OverboardKind::All),
                },
                page: 1,
            },
            None,
        );
        for url in [
            "https://umigalaxy.com",
            "https://umigalaxy.com/",
            "https://www.umigalaxy.com/",
            "https://slop.umigalaxy.com/explore",
            "https://umigalaxy.com/explore",
            "https://umigalaxy.com/explore/",
            "https://umigalaxy.com/explore/overboard",
        ] {
            assert_eq!(
                reg.parse_target_url_with_post(url, &archives),
                Some(overboard_page1.clone()),
                "expected overboard page 1 for {url}"
            );
        }

        // Overboard catalog
        assert_eq!(
            reg.parse_target_url_with_post("https://umigalaxy.com/explore/overboard/catalog", &archives),
            Some((
                SiteParsedTarget::Catalog(BoardTarget {
                    site: umi.clone(),
                    spec: BoardSpec::Overboard(OverboardKind::All),
                }),
                None,
            ))
        );

        // Board index with hyphenated board, ?page=N, and catalog
        assert_eq!(
            reg.parse_target_url_with_post("https://umigalaxy.com/explore/anime-manga", &archives),
            Some((
                SiteParsedTarget::Board {
                    target: BoardTarget {
                        site: umi.clone(),
                        spec: BoardSpec::Single(BoardCode::parse("anime-manga").unwrap()),
                    },
                    page: 1,
                },
                None,
            ))
        );
        assert_eq!(
            reg.parse_target_url_with_post("https://umigalaxy.com/explore/technology?page=2", &archives),
            Some((
                SiteParsedTarget::Board {
                    target: BoardTarget {
                        site: umi.clone(),
                        spec: BoardSpec::Single(BoardCode::parse("technology").unwrap()),
                    },
                    page: 2,
                },
                None,
            ))
        );
        assert_eq!(
            reg.parse_target_url_with_post("https://umigalaxy.com/explore/anime-manga/catalog", &archives),
            Some((
                SiteParsedTarget::Catalog(BoardTarget {
                    site: umi.clone(),
                    spec: BoardSpec::Single(BoardCode::parse("anime-manga").unwrap()),
                }),
                None,
            ))
        );

        // Thread URLs: bare, with slug, with #p{post} and #q{post}
        assert_eq!(
            reg.parse_target_url_with_post("https://umigalaxy.com/explore/technology/1529", &archives),
            Some((
                SiteParsedTarget::Thread(ThreadKey {
                    site: umi.clone(),
                    board: BoardCode::parse("technology").unwrap(),
                    thread_no: 1529,
                }),
                None,
            ))
        );
        assert_eq!(
            reg.parse_target_url_with_post(
                "https://umigalaxy.com/explore/technology/3721/av1g-av1-general#p3750",
                &archives,
            ),
            Some((
                SiteParsedTarget::Thread(ThreadKey {
                    site: umi.clone(),
                    board: BoardCode::parse("technology").unwrap(),
                    thread_no: 3721,
                }),
                Some(3750),
            ))
        );
        assert_eq!(
            reg.parse_target_url_with_post(
                "https://umigalaxy.com/explore/anime-manga/133/classic-anime#q140",
                &archives,
            ),
            Some((
                SiteParsedTarget::Thread(ThreadKey {
                    site: umi.clone(),
                    board: BoardCode::parse("anime-manga").unwrap(),
                    thread_no: 133,
                }),
                Some(140),
            ))
        );

        // Non-imageboard paths and media host MUST remain unclaimed
        for unclaimed in [
            "https://umigalaxy.com/clans",
            "https://umigalaxy.com/clans/founders-clan",
            "https://umigalaxy.com/profile",
            "https://umigalaxy.com/profile/void",
            "https://umigalaxy.com/media",
            "https://umigalaxy.com/lists",
            "https://umigalaxy.com/community",
            "https://umigalaxy.com/community/clans/founders-clan",
            "https://umigalaxy.com/about",
            "https://umigalaxy.com/explore/technology/codex",
            "https://umigalaxy.com/explore/technology/archive",
            "https://umigalaxy.com/explore/overboard/123",
            "https://media.umigalaxy.com/",
            "https://media.umigalaxy.com/explore/technology/123",
        ] {
            assert_eq!(
                reg.parse_target_url_with_post(unclaimed, &archives),
                None,
                "non-imageboard path must stay unclaimed: {unclaimed}"
            );
        }

        // Shorthand routing (`umigalaxy:/`, `umigalaxy:/technology?page=2`, `umigalaxy:/anime-manga/catalog`)
        assert_eq!(
            reg.parse_target_url_with_post("umigalaxy:/", &archives),
            Some(overboard_page1)
        );
        assert_eq!(
            reg.parse_target_url_with_post("umigalaxy:/technology?page=2", &archives),
            Some((
                SiteParsedTarget::Board {
                    target: BoardTarget {
                        site: umi.clone(),
                        spec: BoardSpec::Single(BoardCode::parse("technology").unwrap()),
                    },
                    page: 2,
                },
                None,
            ))
        );
        assert_eq!(
            reg.parse_target_url_with_post("umigalaxy:/anime-manga/catalog", &archives),
            Some((
                SiteParsedTarget::Catalog(BoardTarget {
                    site: umi.clone(),
                    spec: BoardSpec::Single(BoardCode::parse("anime-manga").unwrap()),
                }),
                None,
            ))
        );

        // ChanRoute canonical_uri & effective_site_id for Umi Galaxy
        use crate::model::tab::{ChanRoute, RouteMeta};
        let route_board = ChanRoute::Board {
            board_code: "anime-manga".to_string(),
            page: 2,
            site: "umigalaxy.com".to_string(),
        };
        assert_eq!(route_board.effective_site_id(), Some(umi.clone()));
        assert_eq!(
            route_board.canonical_uri().as_deref(),
            Some("https://umigalaxy.com/explore/anime-manga?page=2")
        );
        let route_thread = ChanRoute::Thread {
            board_code: "technology".to_string(),
            thread_no: 3721,
            title: String::new(),
            site: "umigalaxy".to_string(),
        };
        assert_eq!(route_thread.effective_site_id(), Some(umi));
        assert_eq!(
            route_thread.canonical_uri().as_deref(),
            Some("https://umigalaxy.com/explore/technology/3721")
        );
    }

    #[test]
    fn resolve_media_or_static_url_accepts_same_site_and_rejects_third_party_or_unsafe() {
        let fourchan = ChanSite::four_chan();
        assert_eq!(
            fourchan
                .resolve_media_or_static_url("https://i.4cdn.org/g/123456.jpg")
                .as_deref(),
            Some("https://i.4cdn.org/g/123456.jpg")
        );
        assert_eq!(
            fourchan
                .resolve_media_or_static_url("//s.4cdn.org/image/flags/us.gif")
                .as_deref(),
            Some("https://s.4cdn.org/image/flags/us.gif")
        );
        assert_eq!(
            fourchan
                .resolve_media_or_static_url("/g/123456.jpg")
                .as_deref(),
            Some("https://i.4cdn.org/g/123456.jpg")
        );
        assert_eq!(
            fourchan.resolve_media_or_static_url("https://evil.example/a.jpg"),
            None
        );
        assert_eq!(
            fourchan.resolve_media_or_static_url("//evil.example/a.jpg"),
            None
        );
        assert_eq!(
            fourchan.resolve_media_or_static_url("http://127.0.0.1:9999/ssrf"),
            None
        );
        assert_eq!(
            fourchan.resolve_media_or_static_url("javascript:alert(1)"),
            None
        );
        assert_eq!(
            fourchan.resolve_media_or_static_url("data:image/png;base64,AAAA"),
            None
        );
        assert_eq!(
            fourchan.resolve_media_or_static_url("file:///etc/passwd"),
            None
        );
        assert_eq!(
            fourchan.resolve_media_or_static_url("https://user:pass@i.4cdn.org/g/1.jpg"),
            None
        );

        let umi = ChanSite::umi_galaxy();
        assert_eq!(
            umi.resolve_media_or_static_url("https://media.umigalaxy.com/img/abc.webp")
                .as_deref(),
            Some("https://media.umigalaxy.com/img/abc.webp")
        );
        assert_eq!(
            umi.resolve_media_or_static_url("https://evil.example/a.jpg"),
            None
        );

        // Loopback test site preserves its own loopback origin while rejecting other hosts.
        let mut loopback = ChanSite::four_chan();
        loopback.api_base = "http://127.0.0.1:18080".to_string();
        loopback.image_base = "http://127.0.0.1:18080".to_string();
        loopback.static_base = "http://127.0.0.1:18080".to_string();
        assert_eq!(
            loopback
                .resolve_media_or_static_url("http://127.0.0.1:18080/media/a.jpg")
                .as_deref(),
            Some("http://127.0.0.1:18080/media/a.jpg")
        );
        assert_eq!(
            loopback.resolve_media_or_static_url("https://evil.example/a.jpg"),
            None
        );
    }
}
