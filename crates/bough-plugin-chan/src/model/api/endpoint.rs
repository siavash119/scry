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
        matches!(self.as_str(), FOUR_CHAN_SITE_ID | EIGHT_CHAN_MOE_SITE_ID)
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
}

impl ChanDialect {
    pub const fn label(self) -> &'static str {
        match self {
            Self::FourChan => "4chan",
            Self::LynxChan => "LynxChan",
        }
    }

    pub const fn as_key(self) -> &'static str {
        match self {
            Self::FourChan => "four_chan",
            Self::LynxChan => "lynx_chan",
        }
    }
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

const EIGHT_CHAN_MOE_BASE_URL: &str = "https://8chan.moe";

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

    /// Returns the canonical built-in preset for `id` if `id` is `"4chan"` or `"8chan.moe"`.
    pub fn builtin_preset(id: &SiteId) -> Option<Self> {
        match id.as_str() {
            FOUR_CHAN_SITE_ID => Some(Self::four_chan()),
            EIGHT_CHAN_MOE_SITE_ID => Some(Self::eight_chan_moe()),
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
        let id = SiteId::parse(&name)
            .or_else(|| SiteId::slugify(&name))
            .unwrap_or_else(SiteId::four_chan);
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
        let lower = self.api_base.trim().trim_end_matches('/').to_ascii_lowercase();
        if lower.ends_with(":9") {
            return false;
        }
        lower.starts_with("http://127.")
            || lower.starts_with("http://[::1]:")
            || lower == "http://[::1]"
            || lower.starts_with("http://localhost:")
            || lower == "http://localhost"
    }

    /// Primary normalized cookie domain key for this [`ChanSite`].
    pub fn primary_cookie_domain(&self) -> String {
        let sys_dom = bough_core::normalize_cookie_domain(&self.sys_base);
        let api_dom = bough_core::normalize_cookie_domain(&self.api_base);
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
        }
        if !api_dom.is_empty() {
            api_dom
        } else if !sys_dom.is_empty() {
            sys_dom
        } else if self.dialect == ChanDialect::LynxChan {
            EIGHT_CHAN_MOE_COOKIE_DOMAIN.to_string()
        } else {
            DEFAULT_CHAN_COOKIE_DOMAIN.to_string()
        }
    }

    /// Builds the [`bough_core::CookieDomainSpec`] grouping this [`ChanSite`]'s API, media, static,
    /// and posting domains:
    /// - `4chan.org` (`FourChan`): aliases `4channel.org` + `4cdn.org`, bare cookie fallback `"4chan_pass"`.
    /// - `8chan.moe` / `LynxChan`: single-origin / configured aliases, gateway/CAPTCHA access cookies
    ///   (`powblock`, `powblock_clearance`, `captchaid`, `captchaexpiration`, `bypass`) while keeping
    ///   `login`/`hash` as `Account` cookies, and NO `"4chan_pass"` bare cookie fallback.
    pub fn cookie_domain_spec(&self) -> bough_core::CookieDomainSpec {
        let primary = self.primary_cookie_domain();
        if primary == DEFAULT_CHAN_COOKIE_DOMAIN {
            return bough_core::CookieDomainSpec::new(DEFAULT_CHAN_COOKIE_DOMAIN)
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
            let norm = bough_core::normalize_cookie_domain(base);
            if !norm.is_empty() && norm != primary && !aliases.contains(&norm) {
                aliases.push(norm);
            }
        }
        let spec = bough_core::CookieDomainSpec::new(&primary).with_aliases(aliases);
        if self.dialect == ChanDialect::LynxChan || primary == EIGHT_CHAN_MOE_COOKIE_DOMAIN {
            spec.with_access_cookies([
                "powblock",
                "powblock_clearance",
                "captchaid",
                "captchaexpiration",
                "bypass",
            ])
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

    /// Builds the full list of [`bough_core::CookieDomainSpec`]s for `ChanSite` plus all configured
    /// `ExternalArchive` providers.
    pub fn all_cookie_domain_specs(
        &self,
        external_archives: &[ExternalArchiveProvider],
    ) -> Vec<bough_core::CookieDomainSpec> {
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

    /// URL for boards list endpoint: `/boards.json`
    pub fn boards_url(&self) -> String {
        format!("{}/boards.json", self.api_base)
    }

    /// URL for catalog endpoint: `/{board}/catalog.json`
    pub fn catalog_url(&self, board: &str) -> String {
        format!("{}/{}/catalog.json", self.api_base, board.trim_matches('/'))
    }

    /// URL for threads index endpoint: `/{board}/threads.json`
    pub fn threads_url(&self, board: &str) -> String {
        format!("{}/{}/threads.json", self.api_base, board.trim_matches('/'))
    }

    /// URL for a single index page: `/{board}/{page}.json` (e.g. page 1 is `1.json`)
    pub fn index_page_url(&self, board: &str, page: u32) -> String {
        format!("{}/{}/{}.json", self.api_base, board.trim_matches('/'), page)
    }

    /// URL for a full thread endpoint: `/{board}/thread/{thread_no}.json`
    pub fn thread_url(&self, board: &str, thread_no: u64) -> String {
        format!("{}/{}/thread/{}.json", self.api_base, board.trim_matches('/'), thread_no)
    }

    /// URL for the archive endpoint: `/{board}/archive.json`
    pub fn archive_url(&self, board: &str) -> String {
        format!("{}/{}/archive.json", self.api_base, board.trim_matches('/'))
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

    /// Normalizes trimmed URL fields, falling back any empty field to the built-in preset for
    /// this site's dialect (`ChanSite::four_chan` or `ChanSite::eight_chan_moe`).
    pub fn normalize(&mut self) {
        if self.id == EIGHT_CHAN_MOE_SITE_ID {
            self.dialect = ChanDialect::LynxChan;
        } else if self.id == FOUR_CHAN_SITE_ID {
            self.dialect = ChanDialect::FourChan;
        }
        let def = match self.dialect {
            ChanDialect::FourChan => Self::four_chan(),
            ChanDialect::LynxChan => Self::eight_chan_moe(),
        };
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
    vec![ChanSite::four_chan(), ChanSite::eight_chan_moe()]
}

/// Multi-site registry owning built-in `"4chan"` and `"8chan.moe"` [`ChanSite`] entries,
/// optional user-added custom sites, and the selectable `default_site`.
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

    /// Normalizes all sites, deduplicates by [`SiteId`], ensures built-in `"4chan"` and
    /// `"8chan.moe"` exist, and guarantees `default_site` references a registered site.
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

    /// Resets a built-in site (`"4chan"` or `"8chan.moe"`) back to its factory preset.
    pub fn reset_site(&mut self, id: &SiteId) -> Option<ChanSite> {
        let preset = ChanSite::builtin_preset(id)?;
        let _ = self.upsert_site(preset.clone());
        Some(preset)
    }

    /// Removes a custom [`ChanSite`] by `id` (rejecting built-in `"4chan"` and `"8chan.moe"`).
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

    /// Builds the deduplicated list of [`bough_core::CookieDomainSpec`]s across all registered
    /// [`ChanSite`]s (leading with `default_site` so primary cookie helpers target the active
    /// default site) followed by all configured `ExternalArchive` providers.
    pub fn all_cookie_domain_specs(
        &self,
        external_archives: &[ExternalArchiveProvider],
    ) -> Vec<bough_core::CookieDomainSpec> {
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

fn is_valid_board_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 16
        && code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn strip_recognized_chan_host(s: &str) -> Option<&str> {
    for prefix in [
        "boards.4channel.org/",
        "boards.4chan.org/",
        "www.4channel.org/",
        "www.4chan.org/",
        "4channel.org/",
        "4chan.org/",
        "a.4cdn.org/",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            return Some(rest);
        }
    }
    None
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

/// Parses an input string (4chan URL, configured/built-in `ExternalArchive` URL, shorthand `board`,
/// or `board/thread_no`) into a [`ParsedTarget`] and an optional `#p<post_no>` / `#q<post_no>` / `#<post_no>` fragment.
pub fn parse_target_url_with_post_and_archives(
    input: &str,
    archives: &[ExternalArchiveProvider],
) -> Option<(ParsedTarget, Option<u64>)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    let fragment_post = trimmed
        .split_once('#')
        .and_then(|(_, frag)| parse_fragment_post_key(frag));

    let mut from_external_archive = false;
    let path = if let Some(rest) = trimmed.strip_prefix("chan://") {
        rest
    } else if let Some(rest) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
    {
        if let Some(chan_rest) = strip_recognized_chan_host(rest) {
            chan_rest
        } else {
            let arch_rest = strip_recognized_archive_host(rest, archives)?;
            from_external_archive = true;
            arch_rest
        }
    } else if trimmed.contains("://") || trimmed.contains(':') {
        return None;
    } else if let Some(rest) = strip_recognized_chan_host(trimmed) {
        rest
    } else if let Some(arch_rest) = strip_recognized_archive_host(trimmed, archives) {
        from_external_archive = true;
        arch_rest
    } else {
        trimmed
    };

    // Strip any URL fragment (#p12345) or query string (?...) before splitting segments
    let path = path.split(['#', '?']).next().unwrap_or(path);

    // Split path into clean segments
    let segments: Vec<&str> = path
        .split('/')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();

    let (target, implied_post) = match segments.as_slice() {
        // e.g. "archive" or "archives" or "local" -> Archive all boards
        [cmd]
            if !from_external_archive
                && (cmd.eq_ignore_ascii_case("archive")
                    || cmd.eq_ignore_ascii_case("archives")
                    || cmd.eq_ignore_ascii_case("local")) =>
        {
            (Some(ParsedTarget::Archive { board_code: None }), None)
        }
        // e.g. "g" -> Board
        [board] if is_valid_board_code(board) => (
            Some(ParsedTarget::Board {
                board_code: board.to_lowercase(),
            }),
            None,
        ),
        // e.g. "g", "catalog" -> Catalog, or "g", "archive" -> Archive, or "g", "12345" -> Thread
        [board, second] => {
            if !from_external_archive
                && (second.eq_ignore_ascii_case("archive")
                    || second.eq_ignore_ascii_case("archives"))
                && is_valid_board_code(board)
            {
                (
                    Some(ParsedTarget::Archive {
                        board_code: Some(board.to_lowercase()),
                    }),
                    None,
                )
            } else if second.eq_ignore_ascii_case("catalog") && is_valid_board_code(board) {
                (
                    Some(ParsedTarget::Catalog {
                        board_code: board.to_lowercase(),
                    }),
                    None,
                )
            } else if board.eq_ignore_ascii_case("catalog") && is_valid_board_code(second) {
                (
                    Some(ParsedTarget::Catalog {
                        board_code: second.to_lowercase(),
                    }),
                    None,
                )
            } else if is_valid_board_code(board)
                && let Ok(thread_no) = second.parse::<u64>()
            {
                (
                    Some(ParsedTarget::Thread {
                        board_code: board.to_lowercase(),
                        thread_no,
                    }),
                    None,
                )
            } else {
                (None, None)
            }
        }
        // e.g. "g", "thread", "12345" or "g", "thread", "12345", "slug"
        [board, "thread", thread_no_str, ..] if is_valid_board_code(board) => {
            let clean_no = thread_no_str.strip_suffix(".json").unwrap_or(thread_no_str);
            if let Ok(thread_no) = clean_no.parse::<u64>() {
                (
                    Some(ParsedTarget::Thread {
                        board_code: board.to_lowercase(),
                        thread_no,
                    }),
                    None,
                )
            } else {
                (None, None)
            }
        }
        // e.g. FoolFuuka direct post URL: "g", "post", "77702"
        [board, "post", post_no_str, ..] if is_valid_board_code(board) => {
            if let Some(post_key) = parse_fragment_post_key(post_no_str) {
                let raw_no = super::post::decode_archive_subpost_key(post_key)
                    .map(|(no, _)| no)
                    .unwrap_or(post_key);
                (
                    Some(ParsedTarget::ArchivePost {
                        board_code: board.to_lowercase(),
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
        assert_eq!(parse_target_url("bough://settings"), None);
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
        use bough_core::CookieClass;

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
}
