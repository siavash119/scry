//! Origin-scoped [`CookieStore`] (`AccessCookie` vs. `AccountCookie`), RFC 6265 domain/path/expiry
//! matching, `PrivateTab` ephemeral RAM overlay, legacy flat `cookies.json` migration, and
//! multi-format clipboard/file cookie import parsers.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Supported local desktop browser families for SQLite cookie snapshot import and targeted external launch.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum BrowserKind {
    Firefox,
    LibreWolf,
    Zen,
    Chrome,
    Edge,
    Brave,
    Chromium,
    Vivaldi,
    Safari,
}

impl BrowserKind {
    pub const ALL: &'static [Self] = &[
        Self::Firefox,
        Self::LibreWolf,
        Self::Zen,
        Self::Chrome,
        Self::Edge,
        Self::Brave,
        Self::Chromium,
        Self::Vivaldi,
        Self::Safari,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Firefox => "firefox",
            Self::LibreWolf => "librewolf",
            Self::Zen => "zen",
            Self::Chrome => "chrome",
            Self::Edge => "edge",
            Self::Brave => "brave",
            Self::Chromium => "chromium",
            Self::Vivaldi => "vivaldi",
            Self::Safari => "safari",
        }
    }

    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "firefox" | "firefox-esr" => Some(Self::Firefox),
            "librewolf" => Some(Self::LibreWolf),
            "zen" | "zen-browser" => Some(Self::Zen),
            "chrome" | "google-chrome" | "google_chrome" | "google-chrome-stable" => {
                Some(Self::Chrome)
            }
            "edge" | "msedge" | "microsoft-edge" | "microsoft_edge" | "microsoft-edge-stable" => {
                Some(Self::Edge)
            }
            "brave" | "brave-browser" | "brave-browser-stable" => Some(Self::Brave),
            "chromium" | "chromium-browser" => Some(Self::Chromium),
            "vivaldi" | "vivaldi-stable" => Some(Self::Vivaldi),
            "safari" => Some(Self::Safari),
            _ => None,
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Firefox => "Firefox",
            Self::LibreWolf => "LibreWolf",
            Self::Zen => "Zen",
            Self::Chrome => "Google Chrome",
            Self::Edge => "Microsoft Edge",
            Self::Brave => "Brave",
            Self::Chromium => "Chromium",
            Self::Vivaldi => "Vivaldi",
            Self::Safari => "Safari",
        }
    }

    pub const fn candidate_binaries(self) -> &'static [&'static str] {
        match self {
            Self::Firefox => &["firefox", "firefox-esr"],
            Self::LibreWolf => &["librewolf"],
            Self::Zen => &["zen-browser", "zen"],
            Self::Chrome => &["google-chrome-stable", "google-chrome", "chrome"],
            Self::Edge => &["microsoft-edge-stable", "microsoft-edge", "msedge"],
            Self::Brave => &["brave-browser", "brave-browser-stable", "brave"],
            Self::Chromium => &["chromium", "chromium-browser"],
            Self::Vivaldi => &["vivaldi-stable", "vivaldi"],
            Self::Safari => &[],
        }
    }

    pub const fn secret_tool_application(self) -> Option<&'static str> {
        match self.secret_tool_applications() {
            [first, ..] => Some(first),
            [] => None,
        }
    }

    /// Ordered Linux Secret Service / KWallet application labels to query for this Chromium browser.
    pub const fn secret_tool_applications(self) -> &'static [&'static str] {
        match self {
            Self::Chrome => &["chrome"],
            Self::Edge => &["edge", "microsoft-edge", "chrome"],
            Self::Brave => &["brave"],
            Self::Chromium => &["chromium"],
            Self::Vivaldi => &["vivaldi", "chrome"],
            Self::Firefox | Self::LibreWolf | Self::Zen | Self::Safari => &[],
        }
    }

    /// macOS Keychain `(service, account)` pair storing Chromium's `v10` Safe Storage password.
    pub const fn macos_keychain_service_and_account(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Chrome => Some(("Chrome Safe Storage", "Chrome")),
            Self::Edge => Some(("Microsoft Edge Safe Storage", "Microsoft Edge")),
            Self::Brave => Some(("Brave Safe Storage", "Brave")),
            Self::Chromium => Some(("Chromium Safe Storage", "Chromium")),
            Self::Vivaldi => Some(("Vivaldi Safe Storage", "Vivaldi")),
            Self::Firefox | Self::LibreWolf | Self::Zen | Self::Safari => None,
        }
    }
}

/// User-selected browser/profile source for local cookie import and recovery browser launch.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CookieImportSource {
    /// Scan all detected local browser profiles and resolve conflicts by newest cookie timestamp.
    #[default]
    Auto,
    /// Import from all profiles of a specific browser family (and launch its binary on Open in Browser).
    Browser(BrowserKind),
    /// Import from a specific named profile of a browser family (`<browser>:<profile>`).
    BrowserProfile {
        kind: BrowserKind,
        profile: String,
    },
    /// Import from an explicit custom browser profile directory.
    CustomDir(PathBuf),
}

impl CookieImportSource {
    pub fn parse_spec(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
            return Self::Auto;
        }
        if !trimmed.contains('/') && !trimmed.contains('\\') {
            if let Some(kind) = BrowserKind::from_slug(trimmed) {
                return Self::Browser(kind);
            }
            if let Some((lhs, rhs)) = trimmed.split_once(':')
                && let Some(kind) = BrowserKind::from_slug(lhs.trim())
            {
                let prof = rhs.trim();
                if prof.is_empty() {
                    return Self::Browser(kind);
                }
                return Self::BrowserProfile {
                    kind,
                    profile: prof.to_string(),
                };
            }
        }
        Self::CustomDir(PathBuf::from(trimmed))
    }

    pub const fn browser_kind(&self) -> Option<BrowserKind> {
        match self {
            Self::Browser(k) | Self::BrowserProfile { kind: k, .. } => Some(*k),
            Self::Auto | Self::CustomDir(_) => None,
        }
    }

    pub fn id_slug(&self) -> String {
        match self {
            Self::Auto => "auto".to_string(),
            Self::Browser(k) => k.slug().to_string(),
            Self::BrowserProfile { kind, profile } => {
                let clean: String = profile
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                    .collect();
                format!("{}_{clean}", kind.slug())
            }
            Self::CustomDir(_) => "custom_dir".to_string(),
        }
    }

    pub fn display_label(&self) -> String {
        match self {
            Self::Auto => "Auto (Newest)".to_string(),
            Self::Browser(k) => k.display_name().to_string(),
            Self::BrowserProfile { kind, profile } => {
                format!("{} ({profile})", kind.display_name())
            }
            Self::CustomDir(path) => {
                let leaf = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty());
                match leaf {
                    Some(name) => format!("Custom: {name}"),
                    None => "Custom Dir".to_string(),
                }
            }
        }
    }
}

/// Selectable browser/profile source choice presented in **Session & Privacy** and inline on `AuthRecoveryBanner`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookieImportSourceOption {
    pub source: CookieImportSource,
    pub label: String,
}

impl CookieImportSourceOption {
    pub fn new(source: CookieImportSource, label: impl Into<String>) -> Self {
        Self {
            source,
            label: label.into(),
        }
    }
}

/// Privacy classification distinguishing anonymous gateway clearance cookies (`Access`) from
/// login/session cookies (`Account`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum CookieClass {
    /// Anti-bot clearance or network-gateway cookie (`AccessCookie`, e.g. `cf_clearance`, `__cf_bm`),
    /// sent in both normal tabs and `PrivateTab`s.
    Access,
    /// Login, identity, or user-session cookie (`AccountCookie`, safe default), sent in normal tabs
    /// and withheld in `PrivateTab`s unless account cookies in private tabs are enabled.
    #[default]
    Account,
}

impl CookieClass {
    /// Returns `true` if `cookie_name` is a known anonymous anti-bot / network-gateway cookie.
    pub fn is_builtin_access_cookie_name(cookie_name: &str) -> bool {
        let lower = cookie_name.trim().to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "cf_clearance" | "__cf_bm" | "_cfuvid" | "_tcs" | "pb_clearance"
        ) || lower.starts_with("cf_chl_")
            || lower.starts_with("__ddg")
            || lower.starts_with("powblock")
            || lower.starts_with("pow_")
    }

    pub fn classify_default(
        cookie_name: &str,
        domain_key: &str,
        domain_specs: &[CookieDomainSpec],
    ) -> Self {
        if Self::is_builtin_access_cookie_name(cookie_name) {
            return Self::Access;
        }
        let trimmed = cookie_name.trim();
        let norm_domain = normalize_cookie_domain(domain_key);
        for spec in domain_specs {
            if spec.matches_host(&norm_domain)
                && spec
                    .access_cookie_names
                    .iter()
                    .any(|n| n.trim().eq_ignore_ascii_case(trimmed))
            {
                return Self::Access;
            }
        }
        Self::Account
    }

    pub const fn toggled(self) -> Self {
        match self {
            Self::Access => Self::Account,
            Self::Account => Self::Access,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Access => "Access",
            Self::Account => "Account",
        }
    }
}

/// Plugin-declared origin domain group, custom `AccessCookie` names, optional session-cookie
/// allowlist, primary-domain consolidation, and optional bare-token fallback cookie name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CookieDomainSpec {
    pub primary_domain: String,
    #[serde(default)]
    pub alias_domains: Vec<String>,
    #[serde(default)]
    pub access_cookie_names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_cookie_names: Option<Vec<String>>,
    #[serde(default)]
    pub consolidate_to_primary_domain: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_bare_cookie_name: Option<String>,
}

impl CookieDomainSpec {
    pub fn new(primary_domain: impl Into<String>) -> Self {
        Self {
            primary_domain: normalize_cookie_domain(&primary_domain.into()),
            alias_domains: Vec::new(),
            access_cookie_names: Vec::new(),
            allowed_cookie_names: None,
            consolidate_to_primary_domain: false,
            default_bare_cookie_name: None,
        }
    }

    pub fn with_aliases<I, S>(mut self, aliases: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.alias_domains = aliases
            .into_iter()
            .map(|s| normalize_cookie_domain(&s.into()))
            .filter(|s| !s.is_empty())
            .collect();
        self
    }

    pub fn with_access_cookies<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.access_cookie_names = names
            .into_iter()
            .map(|s| s.into().trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        self
    }

    pub fn with_allowed_cookies<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let list: Vec<String> = names
            .into_iter()
            .map(|s| s.into().trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        self.allowed_cookie_names = Some(list);
        self
    }

    pub fn with_consolidate_to_primary_domain(mut self, consolidate: bool) -> Self {
        self.consolidate_to_primary_domain = consolidate;
        self
    }

    pub fn with_default_bare_cookie_name(mut self, name: impl Into<String>) -> Self {
        let trimmed = name.into().trim().to_string();
        self.default_bare_cookie_name = (!trimmed.is_empty()).then_some(trimmed);
        self
    }

    pub fn allows_cookie_name(&self, cookie_name: &str) -> bool {
        let trimmed = cookie_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        match &self.allowed_cookie_names {
            Some(allowed) => allowed.iter().any(|n| n.trim() == trimmed),
            None => true,
        }
    }

    pub fn matches_host(&self, host: &str) -> bool {
        let primary = normalize_cookie_domain(&self.primary_domain);
        if !primary.is_empty() && host_matches_domain(host, &primary) {
            return true;
        }
        self.alias_domains.iter().any(|alias| {
            let norm = normalize_cookie_domain(alias);
            !norm.is_empty() && host_matches_domain(host, &norm)
        })
    }

    pub fn is_root_domain(&self, domain: &str) -> bool {
        let norm = normalize_cookie_domain(domain);
        if norm.is_empty() {
            return false;
        }
        if normalize_cookie_domain(&self.primary_domain) == norm {
            return true;
        }
        self.alias_domains
            .iter()
            .any(|alias| normalize_cookie_domain(alias) == norm)
    }

    pub fn all_domains(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(1 + self.alias_domains.len());
        let primary = normalize_cookie_domain(&self.primary_domain);
        if !primary.is_empty() {
            out.push(primary);
        }
        for alias in &self.alias_domains {
            let norm = normalize_cookie_domain(alias);
            if !norm.is_empty() && !out.contains(&norm) {
                out.push(norm);
            }
        }
        out
    }
}

/// A single cookie stored inside an [`OriginCookieJar`] or `PrivateTab` overlay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    #[serde(default)]
    pub host_only: bool,
    #[serde(default = "default_cookie_path")]
    pub path: String,
    #[serde(default)]
    pub secure: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    #[serde(default)]
    pub class: CookieClass,
    #[serde(default)]
    pub class_overridden: bool,
}

fn default_cookie_path() -> String {
    "/".to_string()
}

impl StoredCookie {
    pub fn is_expired(&self, now_unix: u64) -> bool {
        self.expires_at.is_some_and(|exp| exp <= now_unix)
    }
}

/// Cookies and optional bound `User-Agent` scoped to a single normalized `domain_key`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OriginCookieJar {
    pub domain_key: String,
    #[serde(default)]
    pub cookies: BTreeMap<String, StoredCookie>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub ua_verified: bool,
}

/// Auto-detected input format produced by [`parse_cookie_import_input`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CookieImportFormat {
    Empty,
    Curl,
    RequestHeadersJson,
    RequestCookiesJson,
    RawHttpHeaders,
    CookieEditorJson,
    NetscapeCookiesTxt,
    CookieHeaderOrBareToken,
}

/// A parsed cookie entry ready to be applied to a [`CookieStore`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedCookieEntry {
    pub domain_key: String,
    pub cookie: StoredCookie,
}

/// Batch of cookies, bound `User-Agent`s, and metadata parsed from user clipboard/file input.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CookieImportBatch {
    pub format: Option<CookieImportFormat>,
    pub entries: Vec<ImportedCookieEntry>,
    pub user_agents: BTreeMap<String, String>,
    pub verified_ua_domains: Vec<String>,
    pub metadata: BTreeMap<String, String>,
    pub warnings: Vec<String>,
}

impl CookieImportBatch {
    /// Filters this import batch strictly to origins and cookie allowlists matching `domain_specs`,
    /// applying primary-domain consolidation where declared.
    pub fn filtered_to_specs(&self, domain_specs: &[CookieDomainSpec]) -> Self {
        if domain_specs.is_empty() {
            return Self {
                format: self.format,
                entries: Vec::new(),
                user_agents: BTreeMap::new(),
                verified_ua_domains: Vec::new(),
                metadata: BTreeMap::new(),
                warnings: self.warnings.clone(),
            };
        }
        let find_spec = |d: &str| domain_specs.iter().find(|s| s.matches_host(d));
        let mut entries: Vec<ImportedCookieEntry> = Vec::new();
        for e in &self.entries {
            let matched = find_spec(&e.cookie.domain).or_else(|| find_spec(&e.domain_key));
            let Some(spec) = matched else {
                continue;
            };
            if !spec.allows_cookie_name(&e.cookie.name) {
                continue;
            }
            let mut next = e.clone();
            next.cookie.name = next.cookie.name.trim().to_string();
            if spec.consolidate_to_primary_domain {
                let primary = normalize_cookie_domain(&spec.primary_domain);
                next.domain_key = primary.clone();
                next.cookie.domain = primary;
                next.cookie.host_only = false;
                next.cookie.path = "/".to_string();
            } else {
                next.domain_key = resolve_domain_key(&next.cookie.domain, domain_specs);
            }
            entries.push(next);
        }

        let keep_ua_for_spec = |spec: &CookieDomainSpec| -> bool {
            if spec.allowed_cookie_names.is_none() || self.entries.is_empty() {
                return true;
            }
            let primary = normalize_cookie_domain(&spec.primary_domain);
            entries
                .iter()
                .any(|e| resolve_domain_key(&e.cookie.domain, domain_specs) == primary)
        };

        let user_agents: BTreeMap<String, String> = self
            .user_agents
            .iter()
            .filter_map(|(k, v)| {
                let spec = find_spec(k)?;
                if !keep_ua_for_spec(spec) {
                    return None;
                }
                Some((resolve_domain_key(k, domain_specs), v.clone()))
            })
            .collect();
        let verified_ua_domains: Vec<String> = self
            .verified_ua_domains
            .iter()
            .filter_map(|k| {
                let spec = find_spec(k)?;
                if !keep_ua_for_spec(spec) {
                    return None;
                }
                Some(resolve_domain_key(k, domain_specs))
            })
            .collect();
        let metadata = if !entries.is_empty() || !user_agents.is_empty() {
            self.metadata.clone()
        } else {
            BTreeMap::new()
        };
        Self {
            format: self.format,
            entries,
            user_agents,
            verified_ua_domains,
            metadata,
            warnings: self.warnings.clone(),
        }
    }
}

/// Structured RFC 6265 `Set-Cookie` record parsed at the runtime seam (via the `cookie` crate)
/// and ingested into [`CookieStore::ingest_parsed_set_cookies_for_url`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSetCookie {
    pub name: String,
    pub value: String,
    pub domain: Option<String>,
    pub path: Option<String>,
    pub secure: bool,
    pub max_age: Option<i64>,
    pub expires_unix: Option<u64>,
}

/// Per-plugin origin-scoped cookie and `User-Agent` store with ephemeral `PrivateTab` overlay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CookieStore {
    #[serde(default)]
    pub origins: BTreeMap<String, OriginCookieJar>,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
    #[serde(skip)]
    pub private_overlay: BTreeMap<String, BTreeMap<String, StoredCookie>>,
    #[serde(skip)]
    pub private_user_agents: BTreeMap<String, String>,
}

impl CookieStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or updates a [`StoredCookie`] in its resolved [`OriginCookieJar`], enforcing any
    /// matching [`CookieDomainSpec`] allowlist and primary-domain consolidation, and preserving
    /// manual `class_overridden` choices. Returns `true` if the cookie was accepted.
    pub fn upsert_cookie(
        &mut self,
        mut cookie: StoredCookie,
        domain_specs: &[CookieDomainSpec],
    ) -> bool {
        cookie.name = cookie.name.trim().to_string();
        if cookie.name.is_empty() {
            return false;
        }
        cookie.domain = normalize_cookie_domain(&cookie.domain);
        if cookie.domain.is_empty() {
            return false;
        }
        if cookie.path.trim().is_empty() || !cookie.path.starts_with('/') {
            cookie.path = "/".to_string();
        }
        if let Some(spec) = domain_specs.iter().find(|s| s.matches_host(&cookie.domain)) {
            if !spec.allows_cookie_name(&cookie.name) {
                return false;
            }
            if spec.consolidate_to_primary_domain {
                let primary = normalize_cookie_domain(&spec.primary_domain);
                cookie.domain = primary;
                cookie.host_only = false;
                cookie.path = "/".to_string();
            }
        }
        let domain_key = resolve_domain_key(&cookie.domain, domain_specs);
        if domain_key.is_empty() {
            return false;
        }
        let jar = self
            .origins
            .entry(domain_key.clone())
            .or_insert_with(|| OriginCookieJar {
                domain_key: domain_key.clone(),
                cookies: BTreeMap::new(),
                user_agent: None,
                ua_verified: false,
            });
        if !cookie.class_overridden
            && let Some(existing) = jar.cookies.get(&cookie.name)
            && existing.class_overridden
        {
            cookie.class = existing.class;
            cookie.class_overridden = true;
        }
        jar.cookies.insert(cookie.name.clone(), cookie);
        true
    }

    /// Enforces [`CookieDomainSpec`] allowlists and primary-domain consolidation across both
    /// persisted `origins` and ephemeral `private_overlay` jars in place.
    pub fn enforce_domain_specs(&mut self, domain_specs: &[CookieDomainSpec]) {
        if domain_specs.is_empty() {
            return;
        }
        let mut keys: Vec<String> = self.origins.keys().cloned().collect();
        // Process alias keys before canonical primary domains so primary-domain cookies win on collision.
        keys.sort_by_key(|k| {
            let norm = normalize_cookie_domain(k);
            usize::from(
                domain_specs
                    .iter()
                    .any(|s| normalize_cookie_domain(&s.primary_domain) == norm),
            )
        });
        let old_origins = std::mem::take(&mut self.origins);
        for key in keys {
            let Some(jar) = old_origins.get(&key) else {
                continue;
            };
            let source_dom = if jar.domain_key.trim().is_empty() {
                &key
            } else {
                &jar.domain_key
            };
            let norm_key = resolve_domain_key(source_dom, domain_specs);
            if norm_key.is_empty() {
                continue;
            }
            if let Some(ref ua) = jar.user_agent
                && !ua.trim().is_empty()
            {
                let should_set_ua = self
                    .origins
                    .get(&norm_key)
                    .and_then(|dest| dest.user_agent.as_ref().map(|_| dest.ua_verified))
                    .is_none_or(|prev_ver| jar.ua_verified || !prev_ver);
                if should_set_ua {
                    self.set_domain_user_agent(&norm_key, Some(ua.clone()));
                    if let Some(dest) = self.origins.get_mut(&norm_key) {
                        dest.ua_verified = jar.ua_verified;
                    }
                }
            }
            for cookie in jar.cookies.values() {
                let mut c = cookie.clone();
                if !c.class_overridden {
                    c.class = CookieClass::classify_default(&c.name, &norm_key, domain_specs);
                }
                let _ = self.upsert_cookie(c, domain_specs);
            }
        }
        self.origins
            .retain(|_, jar| !jar.cookies.is_empty() || jar.user_agent.is_some());

        let mut priv_keys: Vec<String> = self.private_overlay.keys().cloned().collect();
        priv_keys.sort_by_key(|k| {
            let norm = normalize_cookie_domain(k);
            usize::from(
                domain_specs
                    .iter()
                    .any(|s| normalize_cookie_domain(&s.primary_domain) == norm),
            )
        });
        let old_priv = std::mem::take(&mut self.private_overlay);
        for key in priv_keys {
            let Some(ov_map) = old_priv.get(&key) else {
                continue;
            };
            let norm_key = resolve_domain_key(&key, domain_specs);
            if norm_key.is_empty() {
                continue;
            }
            let matched_spec = domain_specs.iter().find(|s| s.matches_host(&norm_key));
            for cookie in ov_map.values() {
                if let Some(spec) = matched_spec
                    && !spec.allows_cookie_name(&cookie.name)
                {
                    continue;
                }
                let mut c = cookie.clone();
                c.name = c.name.trim().to_string();
                if let Some(spec) = matched_spec
                    && spec.consolidate_to_primary_domain
                {
                    c.domain = normalize_cookie_domain(&spec.primary_domain);
                    c.host_only = false;
                    c.path = "/".to_string();
                }
                self.private_overlay
                    .entry(norm_key.clone())
                    .or_default()
                    .insert(c.name.clone(), c);
            }
        }
    }

    /// Toggles a stored cookie's [`CookieClass`] (`Access <-> Account`) and marks `class_overridden = true`.
    pub fn toggle_cookie_class(
        &mut self,
        domain_key: &str,
        cookie_name: &str,
    ) -> Option<CookieClass> {
        let norm_key = normalize_cookie_domain(domain_key);
        let jar = self.origins.get_mut(&norm_key)?;
        let cookie = jar.cookies.get_mut(cookie_name)?;
        cookie.class = cookie.class.toggled();
        cookie.class_overridden = true;
        Some(cookie.class)
    }

    pub fn remove_cookie(&mut self, domain_key: &str, cookie_name: &str) -> bool {
        let norm_key = normalize_cookie_domain(domain_key);
        let Some(jar) = self.origins.get_mut(&norm_key) else {
            return false;
        };
        jar.cookies.remove(cookie_name).is_some()
    }

    pub fn clear_domain(&mut self, domain_key: &str) -> bool {
        let norm_key = normalize_cookie_domain(domain_key);
        let removed_jar = self.origins.remove(&norm_key).is_some();
        let removed_ov = self.private_overlay.remove(&norm_key).is_some();
        let removed_ua = self.private_user_agents.remove(&norm_key).is_some();
        removed_jar || removed_ov || removed_ua
    }

    pub fn clear_all(&mut self) {
        self.origins.clear();
        self.metadata.clear();
        self.private_overlay.clear();
        self.private_user_agents.clear();
    }

    /// Sets or clears the bound `User-Agent` for `domain_key`. Non-empty `User-Agent`s mark
    /// `ua_verified = true`; clearing marks `ua_verified = false`.
    pub fn set_domain_user_agent(&mut self, domain_key: &str, user_agent: Option<String>) {
        let norm_key = normalize_cookie_domain(domain_key);
        if norm_key.is_empty() {
            return;
        }
        let cleaned = user_agent
            .map(|ua| {
                ua.chars()
                    .filter(|&c| c != '\r' && c != '\n')
                    .collect::<String>()
                    .trim()
                    .to_string()
            })
            .filter(|ua| !ua.is_empty());

        if let Some(ua) = cleaned {
            let jar = self
                .origins
                .entry(norm_key.clone())
                .or_insert_with(|| OriginCookieJar {
                    domain_key: norm_key,
                    cookies: BTreeMap::new(),
                    user_agent: None,
                    ua_verified: false,
                });
            jar.user_agent = Some(ua);
            jar.ua_verified = true;
        } else if let Some(jar) = self.origins.get_mut(&norm_key) {
            jar.user_agent = None;
            jar.ua_verified = false;
        }
    }

    /// Returns `true` when `domain_key` stores a non-empty `cf_clearance` cookie while lacking a
    /// verified or explicitly configured per-domain `User-Agent`.
    pub fn has_unverified_clearance_ua(&self, domain_key: &str) -> bool {
        self.has_unverified_clearance_ua_in_context(domain_key, false)
    }

    /// Context-aware variant of [`Self::has_unverified_clearance_ua`] that also inspects
    /// `private_overlay` and `private_user_agents` when `is_private` is `true`.
    pub fn has_unverified_clearance_ua_in_context(&self, domain_key: &str, is_private: bool) -> bool {
        let norm_key = normalize_cookie_domain(domain_key);
        if is_private {
            let ov_clearance = self
                .private_overlay
                .get(&norm_key)
                .and_then(|m| m.get("cf_clearance"));
            let has_clearance = match ov_clearance {
                Some(c) => !c.value.trim().is_empty(),
                None => self
                    .origins
                    .get(&norm_key)
                    .and_then(|j| j.cookies.get("cf_clearance"))
                    .is_some_and(|c| !c.value.trim().is_empty()),
            };
            if !has_clearance {
                return false;
            }
            let has_priv_ua = self
                .private_user_agents
                .get(&norm_key)
                .is_some_and(|ua| !ua.trim().is_empty());
            if has_priv_ua {
                return false;
            }
            let Some(jar) = self.origins.get(&norm_key) else {
                return true;
            };
            let has_domain_ua = jar
                .user_agent
                .as_deref()
                .is_some_and(|ua| !ua.trim().is_empty());
            return !jar.ua_verified && !has_domain_ua;
        }

        let Some(jar) = self.origins.get(&norm_key) else {
            return false;
        };
        let has_clearance = jar
            .cookies
            .get("cf_clearance")
            .is_some_and(|c| !c.value.trim().is_empty());
        if !has_clearance {
            return false;
        }
        let has_domain_ua = jar
            .user_agent
            .as_deref()
            .is_some_and(|ua| !ua.trim().is_empty());
        !jar.ua_verified && !has_domain_ua
    }

    /// Formats the RFC 6265 `Cookie` request header for `url` at `now_unix`, respecting sibling
    /// aliases in `domain_specs`, cross-domain isolation, path/secure/expiry rules, and `PrivateTab`
    /// `AccessCookie` vs. `AccountCookie` filtering.
    pub fn cookie_header_for_url(
        &self,
        url: &str,
        now_unix: u64,
        is_private: bool,
        allow_account_in_private: bool,
        domain_specs: &[CookieDomainSpec],
    ) -> Option<String> {
        let (req_host, req_path, is_secure_ctx) = extract_url_parts(url)?;
        let matched_spec = domain_specs.iter().find(|s| s.matches_host(&req_host));

        // Collect candidate domain_keys in deterministic order without cross-domain contamination.
        let mut candidate_keys: Vec<String> = Vec::new();
        if let Some(spec) = matched_spec {
            let primary = normalize_cookie_domain(&spec.primary_domain);
            if !primary.is_empty() {
                candidate_keys.push(primary);
            }
            for key in self.origins.keys().chain(self.private_overlay.keys()) {
                if spec.matches_host(key) && !candidate_keys.contains(key) {
                    candidate_keys.push(key.clone());
                }
            }
        } else {
            for key in self.origins.keys().chain(self.private_overlay.keys()) {
                let claimed_by_other_spec = domain_specs.iter().any(|s| s.matches_host(key));
                if !claimed_by_other_spec
                    && host_matches_domain(&req_host, key)
                    && !candidate_keys.contains(key)
                {
                    candidate_keys.push(key.clone());
                }
            }
        }

        if candidate_keys.is_empty() {
            return None;
        }

        // Effective cookies keyed by name; RFC 6265 §5.4 orders longer paths before shorter paths.
        let mut effective: BTreeMap<String, StoredCookie> = BTreeMap::new();
        for key in &candidate_keys {
            if let Some(jar) = self.origins.get(key) {
                for cookie in jar.cookies.values() {
                    if !cookie_matches_request(
                        cookie,
                        &req_host,
                        &req_path,
                        is_secure_ctx,
                        now_unix,
                        matched_spec,
                    ) {
                        continue;
                    }
                    if is_private && !allow_account_in_private && cookie.class != CookieClass::Access
                    {
                        continue;
                    }
                    insert_preferring_longer_path(&mut effective, cookie.clone());
                }
            }

            if is_private && let Some(ov_map) = self.private_overlay.get(key) {
                for ov_cookie in ov_map.values() {
                    if ov_cookie.value.is_empty() || ov_cookie.is_expired(now_unix) {
                        effective.remove(&ov_cookie.name);
                        continue;
                    }
                    if !cookie_matches_request(
                        ov_cookie,
                        &req_host,
                        &req_path,
                        is_secure_ctx,
                        now_unix,
                        matched_spec,
                    ) {
                        continue;
                    }
                    if !allow_account_in_private && ov_cookie.class != CookieClass::Access {
                        continue;
                    }
                    effective.insert(ov_cookie.name.clone(), ov_cookie.clone());
                }
            }
        }

        if effective.is_empty() {
            return None;
        }

        // Sort by path length descending, then cookie name ascending for deterministic headers.
        let mut list: Vec<&StoredCookie> = effective
            .values()
            .filter(|c| !c.name.trim().is_empty() && !c.value.trim().is_empty())
            .collect();
        if list.is_empty() {
            return None;
        }
        list.sort_by(|a, b| {
            b.path
                .len()
                .cmp(&a.path.len())
                .then_with(|| a.name.cmp(&b.name))
        });
        let joined = list
            .into_iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ");
        Some(joined)
    }

    /// Resolves the bound `User-Agent` for `url`, falling back to `fallback_ua` when the target
    /// origin has no bound `User-Agent`.
    pub fn user_agent_for_url(
        &self,
        url: &str,
        fallback_ua: &str,
        domain_specs: &[CookieDomainSpec],
    ) -> String {
        self.user_agent_for_url_in_context(url, fallback_ua, false, domain_specs)
    }

    /// Resolves the bound `User-Agent` for `url` under `(is_private)`, checking ephemeral
    /// `private_user_agents` first when `is_private == true` (and ignoring `private_user_agents`
    /// completely on normal non-private requests).
    pub fn user_agent_for_url_in_context(
        &self,
        url: &str,
        fallback_ua: &str,
        is_private: bool,
        domain_specs: &[CookieDomainSpec],
    ) -> String {
        let Some((req_host, _, _)) = extract_url_parts(url) else {
            return fallback_ua.to_string();
        };
        if let Some(spec) = domain_specs.iter().find(|s| s.matches_host(&req_host)) {
            let primary = normalize_cookie_domain(&spec.primary_domain);
            if is_private
                && let Some(priv_ua) = self
                    .private_user_agents
                    .get(&primary)
                    .map(String::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            {
                return priv_ua.to_string();
            }
            if let Some(ua) = self
                .origins
                .get(&primary)
                .and_then(|j| j.user_agent.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return ua.to_string();
            }
            return fallback_ua.to_string();
        }

        // Longest suffix-matching non-spec origin jar (preferring private_user_agents when is_private)
        if is_private {
            let mut best_priv: Option<(&str, &str)> = None;
            for (key, ua_val) in &self.private_user_agents {
                if domain_specs.iter().any(|s| s.matches_host(key)) {
                    continue;
                }
                let ua = ua_val.trim();
                if !ua.is_empty()
                    && host_matches_domain(&req_host, key)
                    && best_priv.is_none_or(|(prev_k, _)| key.len() > prev_k.len())
                {
                    best_priv = Some((key.as_str(), ua));
                }
            }
            if let Some((_, ua)) = best_priv {
                return ua.to_string();
            }
        }

        let mut best_match: Option<(&str, &str)> = None;
        for (key, jar) in &self.origins {
            if domain_specs.iter().any(|s| s.matches_host(key)) {
                continue;
            }
            if host_matches_domain(&req_host, key)
                && let Some(ua) = jar.user_agent.as_deref().map(str::trim).filter(|s| !s.is_empty())
                && best_match.is_none_or(|(prev_k, _)| key.len() > prev_k.len())
            {
                best_match = Some((key.as_str(), ua));
            }
        }
        best_match
            .map(|(_, ua)| ua.to_string())
            .unwrap_or_else(|| fallback_ua.to_string())
    }

    /// Ingests pre-parsed RFC 6265 `Set-Cookie` records for `url`.
    ///
    /// - `cf_clearance` and `Account` cookies are ONLY updated or deleted when `is_successful == true` (`2xx`),
    ///   never overwritten by `403`/`503` challenge responses.
    /// - Rolling gateway cookies (`__cf_bm`, `_tcs`, `_cfuvid`) update even on non-`2xx` responses.
    /// - When `is_private == true`, mutations write exclusively to `self.private_overlay` and this
    ///   method returns `false` (indicating persisted `origins` did not change).
    pub fn ingest_parsed_set_cookies_for_url(
        &mut self,
        url: &str,
        parsed_cookies: &[ParsedSetCookie],
        is_successful: bool,
        is_private: bool,
        now_unix: u64,
        domain_specs: &[CookieDomainSpec],
    ) -> bool {
        let Some((req_host, req_path, _)) = extract_url_parts(url) else {
            return false;
        };
        let mut persisted_mutated = false;

        for pc in parsed_cookies {
            let name = pc.name.trim();
            if name.is_empty() {
                continue;
            }
            if !is_successful && !is_rolling_cookie_name(name) {
                continue;
            }
            let val = pc.value.trim();

            let attr_domain = pc
                .domain
                .as_deref()
                .map(normalize_cookie_domain)
                .filter(|d| !d.is_empty());
            let attr_path = pc
                .path
                .as_deref()
                .filter(|p| p.starts_with('/'))
                .map(str::to_string);

            let (mut cookie_domain, mut host_only) = if let Some(dom) = attr_domain {
                // RFC 6265 §5.3 step 6: reject Set-Cookie whose Domain attribute does not domain-match request host.
                if !host_matches_domain(&req_host, &dom) {
                    continue;
                }
                (dom, false)
            } else {
                (req_host.clone(), true)
            };

            let mut cookie_path =
                attr_path.unwrap_or_else(|| default_cookie_path_for_request(&req_path));
            if let Some(spec) = domain_specs.iter().find(|s| s.matches_host(&cookie_domain)) {
                if !spec.allows_cookie_name(name) {
                    continue;
                }
                if spec.consolidate_to_primary_domain {
                    cookie_domain = normalize_cookie_domain(&spec.primary_domain);
                    host_only = false;
                    cookie_path = "/".to_string();
                }
            }
            let domain_key = resolve_domain_key(&cookie_domain, domain_specs);
            if domain_key.is_empty() {
                continue;
            }

            let expires_at: Option<u64> = if let Some(ma) = pc.max_age {
                if ma <= 0 {
                    Some(0)
                } else {
                    Some(now_unix.saturating_add(ma as u64))
                }
            } else {
                pc.expires_unix
            };

            let is_deletion = val.is_empty()
                || val.eq_ignore_ascii_case("deleted")
                || val == "\"\""
                || expires_at.is_some_and(|exp| exp <= now_unix);

            let (resolved_class, resolved_override) =
                self.resolve_existing_or_default_class(&domain_key, name, is_private, domain_specs);

            if is_private {
                let ov_jar = self.private_overlay.entry(domain_key).or_default();
                if is_deletion {
                    ov_jar.insert(
                        name.to_string(),
                        StoredCookie {
                            name: name.to_string(),
                            value: String::new(),
                            domain: cookie_domain,
                            host_only,
                            path: cookie_path,
                            secure: pc.secure,
                            expires_at: Some(0),
                            class: resolved_class,
                            class_overridden: resolved_override,
                        },
                    );
                } else {
                    ov_jar.insert(
                        name.to_string(),
                        StoredCookie {
                            name: name.to_string(),
                            value: val.to_string(),
                            domain: cookie_domain,
                            host_only,
                            path: cookie_path,
                            secure: pc.secure,
                            expires_at,
                            class: resolved_class,
                            class_overridden: resolved_override,
                        },
                    );
                }
            } else if is_deletion {
                if let Some(jar) = self.origins.get_mut(&domain_key)
                    && jar.cookies.remove(name).is_some()
                {
                    persisted_mutated = true;
                }
            } else {
                let candidate = StoredCookie {
                    name: name.to_string(),
                    value: val.to_string(),
                    domain: cookie_domain,
                    host_only,
                    path: cookie_path,
                    secure: pc.secure,
                    expires_at,
                    class: resolved_class,
                    class_overridden: resolved_override,
                };
                let already_same = self
                    .origins
                    .get(&domain_key)
                    .and_then(|j| j.cookies.get(name))
                    .is_some_and(|prev| prev == &candidate);
                if !already_same && self.upsert_cookie(candidate, domain_specs) {
                    persisted_mutated = true;
                }
            }
        }

        persisted_mutated
    }

    pub fn ingest_set_cookie_headers_for_url(
        &mut self,
        url: &str,
        set_cookies: &[String],
        is_successful: bool,
        is_private: bool,
        now_unix: u64,
        domain_specs: &[CookieDomainSpec],
    ) -> bool {
        let mut parsed = Vec::with_capacity(set_cookies.len());
        for raw_sc in set_cookies {
            let mut segments = raw_sc.split(';');
            let Some(first_seg) = segments.next() else {
                continue;
            };
            let Some((raw_name, raw_val)) = first_seg.split_once('=') else {
                continue;
            };
            let name = raw_name.trim();
            if name.is_empty() {
                continue;
            }
            let mut domain: Option<String> = None;
            let mut path: Option<String> = None;
            let mut secure = false;
            let mut max_age: Option<i64> = None;
            let mut expires_unix: Option<u64> = None;

            for seg in segments {
                let s = seg.trim();
                if s.is_empty() {
                    continue;
                }
                if let Some((ak, av)) = s.split_once('=') {
                    let k = ak.trim().to_ascii_lowercase();
                    let v = av.trim().trim_matches('"');
                    match k.as_str() {
                        "domain" => domain = Some(v.to_string()),
                        "path" => path = Some(v.to_string()),
                        "max-age" => max_age = v.parse::<i64>().ok(),
                        "expires" => expires_unix = parse_http_date_unix(v),
                        _ => {}
                    }
                } else if s.eq_ignore_ascii_case("secure") {
                    secure = true;
                }
            }
            parsed.push(ParsedSetCookie {
                name: name.to_string(),
                value: raw_val.trim().to_string(),
                domain,
                path,
                secure,
                max_age,
                expires_unix,
            });
        }
        self.ingest_parsed_set_cookies_for_url(
            url,
            &parsed,
            is_successful,
            is_private,
            now_unix,
            domain_specs,
        )
    }

    fn resolve_existing_or_default_class(
        &self,
        domain_key: &str,
        cookie_name: &str,
        check_private: bool,
        domain_specs: &[CookieDomainSpec],
    ) -> (CookieClass, bool) {
        if check_private
            && let Some(ov) = self
                .private_overlay
                .get(domain_key)
                .and_then(|m| m.get(cookie_name))
            && ov.class_overridden
        {
            return (ov.class, true);
        }
        if let Some(persisted) = self
            .origins
            .get(domain_key)
            .and_then(|j| j.cookies.get(cookie_name))
            && persisted.class_overridden
        {
            return (persisted.class, true);
        }
        (
            CookieClass::classify_default(cookie_name, domain_key, domain_specs),
            false,
        )
    }

    /// Purges all ephemeral `PrivateTab` `Set-Cookie` rotations, imported cookies, and `User-Agent` bindings.
    pub fn clear_private_overlay(&mut self) {
        self.private_overlay.clear();
        self.private_user_agents.clear();
    }

    /// Applies a [`CookieImportBatch`] into this store, preserving manual `class_overridden`
    /// flags and updating per-domain `User-Agent`s and metadata. Returns the number of cookies imported.
    pub fn apply_import_batch(
        &mut self,
        batch: &CookieImportBatch,
        domain_specs: &[CookieDomainSpec],
    ) -> usize {
        self.apply_import_batch_with_privacy(batch, domain_specs, false)
    }

    /// Applies a [`CookieImportBatch`] either into persisted `origins` (`is_private == false`)
    /// or exclusively into ephemeral `private_overlay` + `private_user_agents` (`is_private == true`).
    pub fn apply_import_batch_with_privacy(
        &mut self,
        batch: &CookieImportBatch,
        domain_specs: &[CookieDomainSpec],
        is_private: bool,
    ) -> usize {
        let can_bind_ua = |norm_key: &str| -> bool {
            let Some(spec) = domain_specs.iter().find(|s| s.matches_host(norm_key)) else {
                return true;
            };
            if spec.allowed_cookie_names.is_none() || batch.entries.is_empty() {
                return true;
            }
            batch.entries.iter().any(|e| {
                resolve_domain_key(&e.cookie.domain, domain_specs) == norm_key
                    && spec.allows_cookie_name(&e.cookie.name)
            })
        };

        if is_private {
            for (dom, ua) in &batch.user_agents {
                let norm_key = resolve_domain_key(dom, domain_specs);
                if !can_bind_ua(&norm_key) {
                    continue;
                }
                let cleaned: String = ua
                    .chars()
                    .filter(|&c| c != '\r' && c != '\n')
                    .collect::<String>()
                    .trim()
                    .to_string();
                if !norm_key.is_empty() && !cleaned.is_empty() {
                    self.private_user_agents.insert(norm_key, cleaned);
                }
            }

            let mut count = 0usize;
            for entry in &batch.entries {
                let mut norm_dom = normalize_cookie_domain(&entry.cookie.domain);
                let norm_key = resolve_domain_key(&norm_dom, domain_specs);
                let clean_name = entry.cookie.name.trim().to_string();
                if norm_key.is_empty() || norm_dom.is_empty() || clean_name.is_empty() {
                    continue;
                }
                let mut host_only = entry.cookie.host_only;
                let mut path = if entry.cookie.path.trim().is_empty()
                    || !entry.cookie.path.starts_with('/')
                {
                    "/".to_string()
                } else {
                    entry.cookie.path.clone()
                };
                if let Some(spec) = domain_specs.iter().find(|s| s.matches_host(&norm_dom)) {
                    if !spec.allows_cookie_name(&clean_name) {
                        continue;
                    }
                    if spec.consolidate_to_primary_domain {
                        norm_dom = normalize_cookie_domain(&spec.primary_domain);
                        host_only = false;
                        path = "/".to_string();
                    }
                }
                let (resolved_class, resolved_override) = if entry.cookie.class_overridden {
                    (entry.cookie.class, true)
                } else {
                    self.resolve_existing_or_default_class(&norm_key, &clean_name, true, domain_specs)
                };
                let ov_jar = self.private_overlay.entry(norm_key).or_default();
                if entry.cookie.value.is_empty() || entry.cookie.value.eq_ignore_ascii_case("deleted") {
                    ov_jar.insert(
                        clean_name.clone(),
                        StoredCookie {
                            name: clean_name,
                            value: String::new(),
                            domain: norm_dom,
                            host_only,
                            path,
                            secure: entry.cookie.secure,
                            expires_at: Some(0),
                            class: resolved_class,
                            class_overridden: resolved_override,
                        },
                    );
                } else {
                    ov_jar.insert(
                        clean_name.clone(),
                        StoredCookie {
                            name: clean_name,
                            value: entry.cookie.value.clone(),
                            domain: norm_dom,
                            host_only,
                            path,
                            secure: entry.cookie.secure,
                            expires_at: entry.cookie.expires_at,
                            class: resolved_class,
                            class_overridden: resolved_override,
                        },
                    );
                    count += 1;
                }
            }
            return count;
        }

        for (dom, ua) in &batch.user_agents {
            let norm_key = resolve_domain_key(dom, domain_specs);
            if !can_bind_ua(&norm_key) {
                continue;
            }
            if !norm_key.is_empty() && !ua.trim().is_empty() {
                self.set_domain_user_agent(&norm_key, Some(ua.clone()));
                if let Some(jar) = self.origins.get_mut(&norm_key) {
                    jar.ua_verified = batch
                        .verified_ua_domains
                        .iter()
                        .any(|d| resolve_domain_key(d, domain_specs) == norm_key)
                        || !ua.trim().is_empty();
                }
            }
        }

        for (mk, mv) in &batch.metadata {
            if mv.is_empty() || mv.eq_ignore_ascii_case("deleted") {
                self.metadata.remove(mk);
            } else {
                self.metadata.insert(mk.clone(), mv.clone());
            }
        }

        let mut count = 0usize;
        for entry in &batch.entries {
            let norm_key = resolve_domain_key(&entry.cookie.domain, domain_specs);
            if norm_key.is_empty() {
                continue;
            }
            if entry.cookie.value.is_empty() || entry.cookie.value.eq_ignore_ascii_case("deleted") {
                let _ = self.remove_cookie(&norm_key, &entry.cookie.name);
            } else {
                let mut cookie = entry.cookie.clone();
                if !cookie.class_overridden {
                    cookie.class =
                        CookieClass::classify_default(&cookie.name, &norm_key, domain_specs);
                }
                if self.upsert_cookie(cookie, domain_specs) {
                    count += 1;
                }
            }
        }
        count
    }

    pub fn import_from_str(
        &mut self,
        raw: &str,
        fallback_domain: Option<&str>,
        bare_token_cookie_name: &str,
        domain_specs: &[CookieDomainSpec],
        strict_domain_filter: bool,
    ) -> (usize, CookieImportBatch) {
        self.import_from_str_with_privacy(
            raw,
            fallback_domain,
            bare_token_cookie_name,
            domain_specs,
            strict_domain_filter,
            false,
        )
    }

    pub fn import_from_str_with_privacy(
        &mut self,
        raw: &str,
        fallback_domain: Option<&str>,
        bare_token_cookie_name: &str,
        domain_specs: &[CookieDomainSpec],
        strict_domain_filter: bool,
        is_private: bool,
    ) -> (usize, CookieImportBatch) {
        let parsed =
            parse_cookie_import_input(raw, fallback_domain, bare_token_cookie_name, domain_specs);
        let batch = if strict_domain_filter {
            parsed.filtered_to_specs(domain_specs)
        } else {
            parsed
        };
        let count = self.apply_import_batch_with_privacy(&batch, domain_specs, is_private);
        (count, batch)
    }

    /// Loads [`CookieStore`] from JSON and normalizes domain keys against `domain_specs`.
    pub fn load_from_json(
        json_str: &str,
        domain_specs: &[CookieDomainSpec],
    ) -> Result<Self, String> {
        let trimmed = json_str.trim();
        if trimmed.is_empty() {
            return Ok(Self::new());
        }
        let val: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid cookies JSON: {e}"))?;
        if !val.is_object() {
            return Err("Invalid cookies JSON: top-level value must be an object".to_string());
        }

        let mut raw_store: Self =
            serde_json::from_value(val).map_err(|e| format!("Invalid CookieStore schema: {e}"))?;
        if domain_specs.is_empty() {
            let mut normalized = Self {
                origins: BTreeMap::new(),
                metadata: raw_store.metadata,
                private_overlay: BTreeMap::new(),
                private_user_agents: BTreeMap::new(),
            };
            for (raw_key, jar) in raw_store.origins {
                let key_source = if jar.domain_key.trim().is_empty() {
                    &raw_key
                } else {
                    &jar.domain_key
                };
                let norm_key = normalize_cookie_domain(key_source);
                if norm_key.is_empty() {
                    continue;
                }
                if let Some(ua) = jar.user_agent {
                    normalized.set_domain_user_agent(&norm_key, Some(ua));
                    if let Some(dest_jar) = normalized.origins.get_mut(&norm_key) {
                        dest_jar.ua_verified = jar.ua_verified;
                    }
                }
                for (_, mut c) in jar.cookies {
                    if !c.class_overridden {
                        c.class = CookieClass::classify_default(&c.name, &norm_key, domain_specs);
                    }
                    let _ = normalized.upsert_cookie(c, domain_specs);
                }
            }
            return Ok(normalized);
        }
        raw_store.enforce_domain_specs(domain_specs);
        Ok(raw_store)
    }
}

fn is_rolling_cookie_name(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "__cf_bm" | "_tcs" | "_cfuvid"
    )
}

fn default_cookie_path_for_request(req_path: &str) -> String {
    if !req_path.starts_with('/') || req_path == "/" {
        return "/".to_string();
    }
    match req_path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(idx) if req_path.is_char_boundary(idx) => req_path[..idx].to_string(),
        Some(_) => "/".to_string(),
    }
}

/// Pure-Rust HTTP-date (`Expires=Wed, 21 Oct 2037 07:28:00 GMT` / RFC 850 `Wednesday, 21-Oct-37 07:28:00 GMT`
/// / asctime `Wed Oct 21 07:28:00 2037`) parser returning Unix timestamp in seconds.
fn parse_http_date_unix(raw: &str) -> Option<u64> {
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return None;
    }
    // Strip optional weekday prefix (`Wed, ` or `Wednesday, `)
    let after_dow = match cleaned.split_once(',') {
        Some((_, rest)) => rest.trim(),
        None => cleaned,
    };

    let tokens: Vec<&str> = after_dow
        .split(|c: char| c.is_ascii_whitespace() || c == '-')
        .filter(|t| !t.is_empty())
        .collect();

    // IMF-fixdate / RFC 850 (after stripping weekday `,`): `[dd, Mon, yyyy, hh:mm:ss, GMT]` -> tokens[0] is numeric day
    // asctime (no `,`): `[Dow, Mon, dd, hh:mm:ss, yyyy]` -> tokens[0] is alphabetic weekday
    let (day, mon_str, year_raw, time_str) =
        if tokens.len() >= 4 && tokens[0].bytes().all(|b| b.is_ascii_digit()) {
            let d = tokens[0].parse::<u32>().ok()?;
            let y = tokens[2].parse::<i64>().ok()?;
            (d, tokens[1], y, tokens[3])
        } else if tokens.len() >= 5 && tokens[3].contains(':') {
            // asctime: `Wed Oct 21 07:28:00 2037`
            let d = tokens[2].parse::<u32>().ok()?;
            let y = tokens[4].parse::<i64>().ok()?;
            (d, tokens[1], y, tokens[3])
        } else {
            return None;
        };

    let month: u32 = match mon_str.to_ascii_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    };

    // RFC 6265 §5.1.1 two-digit year expansion
    let year = if (0..=69).contains(&year_raw) {
        2000 + year_raw
    } else if (70..=99).contains(&year_raw) {
        1900 + year_raw
    } else {
        year_raw
    };
    if year < 1970 || !(1..=31).contains(&day) {
        return Some(0);
    }

    let mut t_parts = time_str.split(':');
    let hour = t_parts.next()?.parse::<u64>().ok()?;
    let min = t_parts.next()?.parse::<u64>().ok()?;
    let sec = t_parts.next()?.parse::<u64>().ok()?;
    if hour > 23 || min > 59 || sec > 60 {
        return None;
    }

    let days = days_from_civil(year, month, day)?;
    if days < 0 {
        return Some(0);
    }
    Some(
        (days as u64)
            .saturating_mul(86_400)
            .saturating_add(hour * 3_600 + min * 60 + sec),
    )
}

/// Howard Hinnant `days_from_civil`: days since `1970-01-01` for Gregorian `(y, m, d)`.
fn days_from_civil(y: i64, m: u32, d: u32) -> Option<i64> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 {
        y_adj / 400
    } else {
        (y_adj - 399) / 400
    };
    let yoe = (y_adj - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + u64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + (doe as i64) - 719_468)
}

fn insert_preferring_longer_path(
    map: &mut BTreeMap<String, StoredCookie>,
    candidate: StoredCookie,
) {
    if let Some(existing) = map.get(&candidate.name)
        && existing.path.len() > candidate.path.len()
    {
        return;
    }
    map.insert(candidate.name.clone(), candidate);
}

fn cookie_matches_request(
    cookie: &StoredCookie,
    req_host: &str,
    req_path: &str,
    is_secure_ctx: bool,
    now_unix: u64,
    matched_spec: Option<&CookieDomainSpec>,
) -> bool {
    if cookie.value.is_empty() || cookie.is_expired(now_unix) {
        return false;
    }
    if cookie.secure && !is_secure_ctx {
        return false;
    }
    if !path_matches(req_path, &cookie.path) {
        return false;
    }
    let c_dom = normalize_cookie_domain(&cookie.domain);
    if c_dom.is_empty() {
        return false;
    }
    if cookie.host_only {
        req_host == c_dom
    } else if host_matches_domain(req_host, &c_dom) {
        true
    } else if let Some(spec) = matched_spec {
        spec.is_root_domain(&c_dom) && spec.matches_host(req_host)
    } else {
        false
    }
}

/// RFC 6265 §5.1.4 path-match algorithm.
pub fn path_matches(request_path: &str, cookie_path: &str) -> bool {
    let req = if request_path.is_empty() {
        "/"
    } else {
        request_path
    };
    let cpath = if cookie_path.is_empty() {
        "/"
    } else {
        cookie_path
    };
    if req == cpath {
        return true;
    }
    if let Some(rest) = req.strip_prefix(cpath) {
        cpath.ends_with('/') || rest.starts_with('/')
    } else {
        false
    }
}

/// Normalizes a cookie domain or hostname (lowercase ASCII, stripped of leading/trailing `.` and ports).
pub fn normalize_cookie_domain(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let without_scheme = if let Some((_, after)) = trimmed.split_once("://") {
        after
    } else {
        trimmed
    };
    let authority = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let host_part = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else if let Some((h, _port)) = authority.rsplit_once(':') {
        h
    } else {
        authority
    };
    host_part
        .trim()
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

fn is_ip_literal(host: &str) -> bool {
    if host.contains(':') {
        return true;
    }
    let mut parts = 0usize;
    for seg in host.split('.') {
        if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        parts += 1;
    }
    parts == 4
}

/// Extracts `(lowercase_host, path, is_secure_context)` from an HTTP/HTTPS URL or host string.
fn extract_url_parts(url: &str) -> Option<(String, String, bool)> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (scheme_opt, after_scheme) = if let Some((sch, rest)) = trimmed.split_once("://") {
        (Some(sch.trim().to_ascii_lowercase()), rest)
    } else if let Some(rest) = trimmed.strip_prefix("//") {
        (None, rest)
    } else {
        (None, trimmed)
    };

    let split_idx = after_scheme.find(['/', '?', '#']);
    let (authority, tail) = match split_idx {
        Some(idx) if after_scheme.is_char_boundary(idx) => {
            (&after_scheme[..idx], &after_scheme[idx..])
        }
        _ => (after_scheme, "/"),
    };
    let authority_no_userinfo = match authority.rsplit_once('@') {
        Some((_, host_port)) => host_port,
        None => authority,
    };
    let host = if let Some(v6) = authority_no_userinfo.strip_prefix('[') {
        v6.split(']').next().unwrap_or("").to_ascii_lowercase()
    } else if let Some((h, _port)) = authority_no_userinfo.rsplit_once(':') {
        h.to_ascii_lowercase()
    } else {
        authority_no_userinfo.to_ascii_lowercase()
    };
    let clean_host = host.trim().trim_end_matches('.').to_string();
    if clean_host.is_empty() {
        return None;
    }

    let raw_path = tail.split(['?', '#']).next().unwrap_or("/");
    let clean_path = if raw_path.starts_with('/') {
        raw_path.to_string()
    } else {
        format!("/{raw_path}")
    };

    let is_loopback = matches!(clean_host.as_str(), "127.0.0.1" | "localhost" | "::1");
    let is_secure_ctx = match scheme_opt.as_deref() {
        Some("https" | "wss") => true,
        Some("http" | "ws") => is_loopback,
        Some(_) => false,
        None => true,
    };

    Some((clean_host, clean_path, is_secure_ctx))
}

pub fn extract_url_host(url: &str) -> Option<String> {
    extract_url_parts(url).map(|(h, _, _)| h)
}

/// RFC 6265 §5.1.3 domain-matching: `host` equals `domain`, or `host` is a subdomain of `domain`
/// (and neither is an IP address literal).
pub fn host_matches_domain(host: &str, domain: &str) -> bool {
    let h = normalize_cookie_domain(host);
    let d = normalize_cookie_domain(domain);
    if h.is_empty() || d.is_empty() {
        return false;
    }
    if h == d {
        return true;
    }
    if is_ip_literal(&h) || is_ip_literal(&d) {
        return false;
    }
    if let Some(prefix) = h.strip_suffix(d.as_str()) {
        prefix.ends_with('.')
    } else {
        false
    }
}

/// Maps a host or cookie domain onto its canonical `OriginCookieJar` `domain_key`, grouping
/// sibling aliases declared in `domain_specs` while keeping all other domains isolated.
pub fn resolve_domain_key(host_or_domain: &str, domain_specs: &[CookieDomainSpec]) -> String {
    let norm = normalize_cookie_domain(host_or_domain);
    if norm.is_empty() {
        return String::new();
    }
    for spec in domain_specs {
        if spec.matches_host(&norm) {
            return normalize_cookie_domain(&spec.primary_domain);
        }
    }
    norm
}

/// Resolves the cookie name to assign to a bare single-token paste (`!input.contains('=')`)
/// for `target_domain`, preferring [`CookieDomainSpec::default_bare_cookie_name`] on the matching
/// domain spec and defaulting to `"cf_clearance"`.
pub fn resolve_bare_cookie_name<'a>(
    target_domain: Option<&str>,
    domain_specs: &'a [CookieDomainSpec],
) -> &'a str {
    if let Some(dom) = target_domain
        .map(normalize_cookie_domain)
        .filter(|d| !d.is_empty())
        && let Some(spec) = domain_specs.iter().find(|s| s.matches_host(&dom))
        && let Some(name) = spec
            .default_bare_cookie_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        return name;
    }
    "cf_clearance"
}

/// Formats a cookie expiration timestamp (`Option<u64>` Unix seconds) relative to `now_unix`.
pub fn format_cookie_expiry(expires_at: Option<u64>, now_unix: u64) -> String {
    let Some(exp) = expires_at else {
        return "Session".to_string();
    };
    if exp <= now_unix {
        return "Expired".to_string();
    }
    let rem = exp.saturating_sub(now_unix);
    let days = rem / 86_400;
    let hours = (rem % 86_400) / 3_600;
    let mins = (rem % 3_600) / 60;
    if days > 0 {
        format!("expires in {days}d {hours}h")
    } else if hours > 0 {
        format!("expires in {hours}h {mins}m")
    } else if mins > 0 {
        format!("expires in {mins}m")
    } else {
        format!("expires in {rem}s")
    }
}

/// Auto-detects and parses user cookie input across:
/// 1. DevTools **Copy as cURL** (POSIX `'...'`, ANSI `$'...'`, `"..."`, `\` continuations),
/// 2. Firefox DevTools **`requestHeaders` JSON** & **Raw HTTP/1.1 + HTTP/2 Request Headers**,
/// 3. **`Cookie-Editor` / `EditThisCookie` JSON Array**,
/// 4. **Netscape `cookies.txt`** (including `#HttpOnly_.domain` rows),
/// 5. **Hostless `Cookie: k=v` / `k=v; ...` / bare single token**.
pub fn parse_cookie_import_input(
    raw: &str,
    fallback_domain: Option<&str>,
    bare_token_cookie_name: &str,
    domain_specs: &[CookieDomainSpec],
) -> CookieImportBatch {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return CookieImportBatch {
            format: Some(CookieImportFormat::Empty),
            ..CookieImportBatch::default()
        };
    }

    // 1. DevTools Copy as cURL
    if looks_like_curl_command(trimmed) {
        return parse_curl_cookie_input(trimmed, fallback_domain, domain_specs);
    }

    // 2a. JSON object -> Firefox DevTools `requestHeaders` JSON or `Request Cookies` JSON
    if trimmed.starts_with('{')
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
    {
        if let Some(batch) = parse_request_headers_json(&val, fallback_domain, domain_specs) {
            return batch;
        }
        if let Some(batch) = parse_request_cookies_json(&val, fallback_domain, domain_specs) {
            return batch;
        }
    }

    // 3. JSON array -> Cookie-Editor / EditThisCookie JSON
    if trimmed.starts_with('[')
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
        && let Some(arr) = val.as_array()
    {
        return parse_cookie_editor_json_array(arr, fallback_domain, domain_specs);
    }

    // 4. Netscape `cookies.txt`
    if looks_like_netscape_cookies_txt(trimmed) {
        return parse_netscape_cookies_txt(trimmed, domain_specs);
    }

    // 2b. Multiline Raw HTTP/1.1 or HTTP/2 Request Headers
    if looks_like_raw_http_headers(trimmed) {
        return parse_raw_http_headers(trimmed, fallback_domain, domain_specs);
    }

    // 5. Hostless `Cookie: k=v; ...` or bare single token
    parse_hostless_cookie_or_bare_token(
        trimmed,
        fallback_domain,
        bare_token_cookie_name,
        domain_specs,
    )
}

fn looks_like_curl_command(trimmed: &str) -> bool {
    let lower_prefix: String = trimmed.chars().take(12).collect::<String>().to_ascii_lowercase();
    for cmd in ["curl.exe", "curl"] {
        if let Some(after) = lower_prefix.strip_prefix(cmd)
            && after
                .chars()
                .next()
                .is_some_and(|c| c.is_whitespace() || c == '\\' || c == '^')
        {
            return true;
        }
    }
    false
}

fn tokenize_shell_command(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            // Unquoted line continuation (`\<LF>`, `\<CR><LF>`) or Windows cmd `^<CR><LF>`
            '\\' => match chars.peek().copied() {
                Some('\n') => {
                    let _ = chars.next();
                }
                Some('\r') => {
                    let _ = chars.next();
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                    }
                }
                Some(escaped) => {
                    let _ = chars.next();
                    cur.push(escaped);
                    in_word = true;
                }
                None => {}
            },
            '^' if matches!(chars.peek(), Some('\r' | '\n')) => {
                let first = chars.next();
                if first == Some('\r') && chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
            }
            '$' if chars.peek() == Some(&'\'') => {
                let _ = chars.next(); // consume `'`
                in_word = true;
                parse_ansi_c_quoted(&mut chars, &mut cur);
            }
            '\'' => {
                in_word = true;
                for sc in chars.by_ref() {
                    if sc == '\'' {
                        break;
                    }
                    cur.push(sc);
                }
            }
            '"' => {
                in_word = true;
                while let Some(dc) = chars.next() {
                    if dc == '"' {
                        if chars.peek() == Some(&'"') {
                            // Windows cmd escaped `""`
                            let _ = chars.next();
                            cur.push('"');
                            continue;
                        }
                        break;
                    } else if dc == '\\' {
                        match chars.peek().copied() {
                            Some('\n') => {
                                let _ = chars.next();
                            }
                            Some('\r') => {
                                let _ = chars.next();
                                if chars.peek() == Some(&'\n') {
                                    let _ = chars.next();
                                }
                            }
                            Some(esc @ ('"' | '\\' | '$' | '`')) => {
                                let _ = chars.next();
                                cur.push(esc);
                            }
                            Some(other) => {
                                cur.push('\\');
                                cur.push(other);
                                let _ = chars.next();
                            }
                            None => cur.push('\\'),
                        }
                    } else {
                        cur.push(dc);
                    }
                }
            }
            c if c.is_whitespace() => {
                if in_word {
                    tokens.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            other => {
                cur.push(other);
                in_word = true;
            }
        }
    }
    if in_word {
        tokens.push(cur);
    }
    tokens
}

fn parse_ansi_c_quoted<I: Iterator<Item = char>>(
    chars: &mut std::iter::Peekable<I>,
    out: &mut String,
) {
    while let Some(c) = chars.next() {
        if c == '\'' {
            break;
        }
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(esc) = chars.next() else {
            break;
        };
        match esc {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '\\' => out.push('\\'),
            '\'' => out.push('\''),
            '"' => out.push('"'),
            'x' => {
                let mut hex = String::new();
                for _ in 0..2 {
                    if let Some(&hc) = chars.peek()
                        && hc.is_ascii_hexdigit()
                    {
                        hex.push(hc);
                        let _ = chars.next();
                    }
                }
                if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                    out.push(char::from(byte));
                }
            }
            'u' | 'U' => {
                let max_digits = if esc == 'u' { 4 } else { 8 };
                let mut hex = String::new();
                for _ in 0..max_digits {
                    if let Some(&hc) = chars.peek()
                        && hc.is_ascii_hexdigit()
                    {
                        hex.push(hc);
                        let _ = chars.next();
                    }
                }
                if let Ok(code) = u32::from_str_radix(&hex, 16)
                    && let Some(uc) = char::from_u32(code)
                {
                    out.push(uc);
                }
            }
            other => out.push(other),
        }
    }
}

fn parse_curl_cookie_input(
    trimmed: &str,
    fallback_domain: Option<&str>,
    domain_specs: &[CookieDomainSpec],
) -> CookieImportBatch {
    let tokens = tokenize_shell_command(trimmed);
    let mut batch = CookieImportBatch {
        format: Some(CookieImportFormat::Curl),
        ..CookieImportBatch::default()
    };

    let mut target_url: Option<String> = None;
    let mut fallback_host_hdr: Option<String> = None;
    let mut referer_url: Option<String> = None;
    let mut found_ua: Option<String> = None;
    let mut raw_cookie_headers: Vec<String> = Vec::new();

    let mut idx = 1usize; // skip `curl` / `curl.exe`
    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        match tok {
            "-H" | "--header" => {
                if let Some(hdr) = tokens.get(idx + 1) {
                    ingest_header_line_fields(
                        hdr,
                        &mut fallback_host_hdr,
                        &mut referer_url,
                        &mut found_ua,
                        &mut raw_cookie_headers,
                    );
                    idx += 2;
                    continue;
                }
            }
            "-b" | "--cookie" => {
                if let Some(cval) = tokens.get(idx + 1) {
                    raw_cookie_headers.push(cval.clone());
                    idx += 2;
                    continue;
                }
            }
            "-A" | "--user-agent" => {
                if let Some(uaval) = tokens.get(idx + 1) {
                    if !uaval.trim().is_empty() {
                        found_ua = Some(uaval.trim().to_string());
                    }
                    idx += 2;
                    continue;
                }
            }
            "--url" => {
                if let Some(uval) = tokens.get(idx + 1) {
                    target_url = Some(uval.clone());
                    idx += 2;
                    continue;
                }
            }
            "-e" | "--referer" => {
                if let Some(rval) = tokens.get(idx + 1) {
                    referer_url = Some(rval.clone());
                    idx += 2;
                    continue;
                }
            }
            "-X" | "--request" | "-d" | "--data" | "--data-raw" | "--data-binary"
            | "--data-urlencode" | "-o" | "--output" | "-u" | "--user" | "-x" | "--proxy"
            | "--connect-timeout" | "-m" | "--max-time" => {
                idx += 2;
                continue;
            }
            _ => {
                if let Some(hdr) = tok.strip_prefix("--header=") {
                    ingest_header_line_fields(
                        hdr,
                        &mut fallback_host_hdr,
                        &mut referer_url,
                        &mut found_ua,
                        &mut raw_cookie_headers,
                    );
                } else if let Some(cval) = tok.strip_prefix("--cookie=") {
                    raw_cookie_headers.push(cval.to_string());
                } else if let Some(uaval) = tok.strip_prefix("--user-agent=") {
                    if !uaval.trim().is_empty() {
                        found_ua = Some(uaval.trim().to_string());
                    }
                } else if let Some(uval) = tok.strip_prefix("--url=") {
                    target_url = Some(uval.to_string());
                } else if let Some(rval) = tok.strip_prefix("--referer=") {
                    referer_url = Some(rval.to_string());
                } else if !tok.starts_with('-')
                    && (tok.starts_with("http://")
                        || tok.starts_with("https://")
                        || target_url.is_none())
                {
                    target_url = Some(tok.to_string());
                }
            }
        }
        idx += 1;
    }

    let resolved_host = target_url
        .as_deref()
        .and_then(extract_url_host)
        .or_else(|| fallback_host_hdr.as_deref().map(normalize_cookie_domain))
        .or_else(|| referer_url.as_deref().and_then(extract_url_host))
        .or_else(|| fallback_domain.map(normalize_cookie_domain))
        .unwrap_or_default();

    let is_https = target_url
        .as_deref()
        .and_then(extract_url_parts)
        .map(|(_, _, sec)| sec)
        .unwrap_or(true);

    populate_header_based_batch(
        &mut batch,
        &resolved_host,
        is_https,
        found_ua,
        &raw_cookie_headers,
        domain_specs,
    );
    batch
}

fn split_http_header_line(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if let Some(after_colon) = trimmed.strip_prefix(':') {
        // HTTP/2 pseudo-header (`:authority: desuarchive.org`)
        let (pseudo_name, val) = after_colon.split_once(':')?;
        let name_end = 1 + pseudo_name.len();
        if trimmed.is_char_boundary(name_end) {
            return Some((&trimmed[..name_end], val.trim()));
        }
        return None;
    }
    let (name, val) = trimmed.split_once(':')?;
    Some((name.trim(), val.trim()))
}

fn ingest_header_line_fields(
    line: &str,
    host_out: &mut Option<String>,
    referer_or_origin_out: &mut Option<String>,
    ua_out: &mut Option<String>,
    cookies_out: &mut Vec<String>,
) {
    let Some((name, raw_val)) = split_http_header_line(line) else {
        return;
    };
    let val = raw_val.trim().trim_matches('"').trim_matches('\'');
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "cookie" if !val.is_empty() => {
            cookies_out.push(val.to_string());
        }
        "user-agent" if !val.is_empty() => {
            *ua_out = Some(val.to_string());
        }
        "host" | ":authority" if !val.is_empty() => {
            *host_out = Some(val.to_string());
        }
        "origin" | "referer" if !val.is_empty() && referer_or_origin_out.is_none() => {
            *referer_or_origin_out = Some(val.to_string());
        }
        _ => {}
    }
}

fn populate_header_based_batch(
    batch: &mut CookieImportBatch,
    resolved_host: &str,
    is_https: bool,
    found_ua: Option<String>,
    raw_cookie_headers: &[String],
    domain_specs: &[CookieDomainSpec],
) {
    let domain_key = resolve_domain_key(resolved_host, domain_specs);
    if domain_key.is_empty() {
        batch.warnings.push(
            "Could not determine target domain; select a domain or include Host / URL.".to_string(),
        );
        return;
    }

    if let Some(ua) = found_ua.filter(|s| !s.trim().is_empty()) {
        batch.user_agents.insert(domain_key.clone(), ua);
        if !batch.verified_ua_domains.contains(&domain_key) {
            batch.verified_ua_domains.push(domain_key.clone());
        }
    }

    for raw_hdr in raw_cookie_headers {
        parse_cookie_pair_string_into_batch(
            raw_hdr,
            &domain_key,
            is_https,
            domain_specs,
            batch,
        );
    }
}

fn parse_request_headers_json(
    val: &serde_json::Value,
    fallback_domain: Option<&str>,
    domain_specs: &[CookieDomainSpec],
) -> Option<CookieImportBatch> {
    let arr = val
        .get("requestHeaders")
        .and_then(|rh| rh.get("headers"))
        .and_then(|h| h.as_array())
        .or_else(|| val.get("headers").and_then(|h| h.as_array()))?;

    let mut batch = CookieImportBatch {
        format: Some(CookieImportFormat::RequestHeadersJson),
        ..CookieImportBatch::default()
    };
    let mut host_hdr: Option<String> = None;
    let mut referer_or_origin: Option<String> = None;
    let mut found_ua: Option<String> = None;
    let mut raw_cookies: Vec<String> = Vec::new();

    for item in arr {
        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let value = item
            .get("value")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "cookie" if !value.is_empty() => {
                raw_cookies.push(value.to_string());
            }
            "user-agent" if !value.is_empty() => {
                found_ua = Some(value.to_string());
            }
            "host" | ":authority" if !value.is_empty() => {
                host_hdr = Some(value.to_string());
            }
            "origin" | "referer" if !value.is_empty() && referer_or_origin.is_none() => {
                referer_or_origin = Some(value.to_string());
            }
            _ => {}
        }
    }

    let resolved_host = host_hdr
        .as_deref()
        .map(normalize_cookie_domain)
        .or_else(|| referer_or_origin.as_deref().and_then(extract_url_host))
        .or_else(|| fallback_domain.map(normalize_cookie_domain))
        .unwrap_or_default();

    populate_header_based_batch(
        &mut batch,
        &resolved_host,
        true,
        found_ua,
        &raw_cookies,
        domain_specs,
    );
    Some(batch)
}

fn parse_request_cookies_json(
    val: &serde_json::Value,
    fallback_domain: Option<&str>,
    domain_specs: &[CookieDomainSpec],
) -> Option<CookieImportBatch> {
    let root = val.as_object()?;
    let cookies_obj = root
        .iter()
        .find(|(k, v)| {
            v.is_object()
                && matches!(
                    k.trim().to_ascii_lowercase().as_str(),
                    "request cookies" | "requestcookies" | "request_cookies"
                )
        })
        .and_then(|(_, v)| v.as_object())?;

    let mut batch = CookieImportBatch {
        format: Some(CookieImportFormat::RequestCookiesJson),
        ..CookieImportBatch::default()
    };

    let top_host = root
        .get("domain")
        .or_else(|| root.get("host"))
        .and_then(|v| v.as_str())
        .map(normalize_cookie_domain)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            root.get("url")
                .and_then(|v| v.as_str())
                .and_then(extract_url_host)
        })
        .or_else(|| fallback_domain.map(normalize_cookie_domain).filter(|s| !s.is_empty()))
        .unwrap_or_default();

    let mut missing_domain = false;
    for (raw_name, raw_val) in cookies_obj {
        let name = raw_name.trim();
        if name.is_empty() {
            continue;
        }
        let (value, entry_domain_raw, path, host_only_opt, secure_opt, expires_at) = match raw_val {
            serde_json::Value::String(s) => (
                s.trim().to_string(),
                None,
                "/".to_string(),
                None,
                None,
                None,
            ),
            serde_json::Value::Number(n) => (
                n.to_string(),
                None,
                "/".to_string(),
                None,
                None,
                None,
            ),
            serde_json::Value::Bool(b) => (
                b.to_string(),
                None,
                "/".to_string(),
                None,
                None,
                None,
            ),
            serde_json::Value::Object(inner) => {
                let v = inner
                    .get("value")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let dom = inner
                    .get("domain")
                    .and_then(|x| x.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let p = inner
                    .get("path")
                    .and_then(|x| x.as_str())
                    .filter(|p| p.starts_with('/'))
                    .unwrap_or("/")
                    .to_string();
                let ho = inner.get("hostOnly").and_then(|x| x.as_bool());
                let sec = inner.get("secure").and_then(|x| x.as_bool());
                let exp = inner
                    .get("expirationDate")
                    .or_else(|| inner.get("expires"))
                    .and_then(|x| {
                        x.as_u64()
                            .or_else(|| x.as_i64().filter(|&n| n > 0).map(|n| n as u64))
                            .or_else(|| {
                                x.as_f64()
                                    .filter(|f| f.is_finite() && *f > 0.0)
                                    .map(|f| f as u64)
                            })
                    })
                    .filter(|&e| e > 0);
                (v, dom, p, ho, sec, exp)
            }
            _ => continue,
        };

        let norm_domain = entry_domain_raw
            .map(normalize_cookie_domain)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| top_host.clone());
        if norm_domain.is_empty() {
            missing_domain = true;
            continue;
        }
        let domain_key = resolve_domain_key(&norm_domain, domain_specs);
        let stored_domain = if entry_domain_raw.is_some() {
            norm_domain.clone()
        } else {
            domain_key.clone()
        };
        let host_only = host_only_opt
            .unwrap_or_else(|| entry_domain_raw.is_some_and(|raw_d| !raw_d.starts_with('.')));
        let is_loopback = stored_domain == "localhost"
            || stored_domain == "::1"
            || stored_domain.starts_with("127.");
        let secure = secure_opt.unwrap_or(!is_loopback);
        let class = CookieClass::classify_default(name, &domain_key, domain_specs);

        batch.entries.push(ImportedCookieEntry {
            domain_key,
            cookie: StoredCookie {
                name: name.to_string(),
                value,
                domain: stored_domain,
                host_only,
                path,
                secure,
                expires_at,
                class,
                class_overridden: false,
            },
        });
    }

    if batch.entries.is_empty() && missing_domain {
        batch.warnings.push(
            "Could not determine target domain for Request Cookies JSON; select or enter a target domain."
                .to_string(),
        );
    }

    Some(batch)
}

fn parse_cookie_editor_json_array(
    arr: &[serde_json::Value],
    fallback_domain: Option<&str>,
    domain_specs: &[CookieDomainSpec],
) -> CookieImportBatch {
    let mut batch = CookieImportBatch {
        format: Some(CookieImportFormat::CookieEditorJson),
        ..CookieImportBatch::default()
    };

    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let name = obj
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            continue;
        }
        let value = obj
            .get("value")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let raw_domain = obj
            .get("domain")
            .and_then(|v| v.as_str())
            .or(fallback_domain)
            .unwrap_or("")
            .trim();
        let norm_domain = normalize_cookie_domain(raw_domain);
        if norm_domain.is_empty() {
            continue;
        }
        let host_only = obj
            .get("hostOnly")
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| !raw_domain.starts_with('.'));
        let path = obj
            .get("path")
            .and_then(|v| v.as_str())
            .filter(|p| p.starts_with('/'))
            .unwrap_or("/")
            .to_string();
        let secure = obj.get("secure").and_then(|v| v.as_bool()).unwrap_or(false);
        let is_session = obj.get("session").and_then(|v| v.as_bool()).unwrap_or(false);
        let expires_at = if is_session {
            None
        } else {
            obj.get("expirationDate")
                .or_else(|| obj.get("expires"))
                .and_then(|v| {
                    v.as_u64()
                        .or_else(|| v.as_i64().filter(|&n| n > 0).map(|n| n as u64))
                        .or_else(|| {
                            v.as_f64()
                                .filter(|f| f.is_finite() && *f > 0.0)
                                .map(|f| f as u64)
                        })
                })
                .filter(|&exp| exp > 0)
        };

        let domain_key = resolve_domain_key(&norm_domain, domain_specs);
        let class = CookieClass::classify_default(name, &domain_key, domain_specs);
        batch.entries.push(ImportedCookieEntry {
            domain_key,
            cookie: StoredCookie {
                name: name.to_string(),
                value: value.to_string(),
                domain: norm_domain,
                host_only,
                path,
                secure,
                expires_at,
                class,
                class_overridden: false,
            },
        });
    }

    batch
}

fn strip_httponly_netscape_prefix(line: &str) -> Option<&str> {
    let prefix = "#httponly_";
    if line.len() >= prefix.len()
        && line.is_char_boundary(prefix.len())
        && line[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        Some(&line[prefix.len()..])
    } else {
        None
    }
}

fn looks_like_netscape_cookies_txt(trimmed: &str) -> bool {
    for line in trimmed.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if l.to_ascii_lowercase().contains("netscape http cookie file") {
            return true;
        }
        let candidate = strip_httponly_netscape_prefix(l).unwrap_or(l);
        if candidate.starts_with('#') {
            continue;
        }
        if candidate.split('\t').count() >= 7 {
            return true;
        }
    }
    false
}

fn parse_netscape_cookies_txt(
    trimmed: &str,
    domain_specs: &[CookieDomainSpec],
) -> CookieImportBatch {
    let mut batch = CookieImportBatch {
        format: Some(CookieImportFormat::NetscapeCookiesTxt),
        ..CookieImportBatch::default()
    };

    for raw_line in trimmed.lines() {
        let line = raw_line.trim_matches(['\r', '\n']);
        let trimmed_line = line.trim();
        if trimmed_line.is_empty() {
            continue;
        }
        let effective_line = match strip_httponly_netscape_prefix(trimmed_line) {
            Some(stripped) => stripped,
            None if trimmed_line.starts_with('#') => continue,
            None => line,
        };

        let cols: Vec<&str> = effective_line.splitn(7, '\t').collect();
        if cols.len() < 7 {
            continue;
        }
        let raw_domain = cols[0].trim();
        let include_subdomains = cols[1].trim().eq_ignore_ascii_case("true");
        let raw_path = cols[2].trim();
        let secure = cols[3].trim().eq_ignore_ascii_case("true");
        let expiry_raw = cols[4].trim().parse::<i64>().unwrap_or(0);
        let name = cols[5].trim();
        let value = cols[6].trim();

        if name.is_empty() {
            continue;
        }
        let norm_domain = normalize_cookie_domain(raw_domain);
        if norm_domain.is_empty() {
            continue;
        }
        let host_only = !include_subdomains && !raw_domain.starts_with('.');
        let path = if raw_path.starts_with('/') {
            raw_path.to_string()
        } else {
            "/".to_string()
        };
        let expires_at = if expiry_raw > 0 {
            Some(expiry_raw as u64)
        } else {
            None
        };
        let domain_key = resolve_domain_key(&norm_domain, domain_specs);
        let class = CookieClass::classify_default(name, &domain_key, domain_specs);
        batch.entries.push(ImportedCookieEntry {
            domain_key,
            cookie: StoredCookie {
                name: name.to_string(),
                value: value.to_string(),
                domain: norm_domain,
                host_only,
                path,
                secure,
                expires_at,
                class,
                class_overridden: false,
            },
        });
    }

    batch
}

fn looks_like_raw_http_headers(trimmed: &str) -> bool {
    if !trimmed.contains('\n') {
        return false;
    }
    let mut header_like_lines = 0usize;
    for line in trimmed.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if let Some((name, _)) = split_http_header_line(l) {
            let lower = name.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "host"
                    | ":authority"
                    | "cookie"
                    | "user-agent"
                    | "accept"
                    | "referer"
                    | "origin"
                    | ":method"
                    | ":path"
                    | ":scheme"
            ) {
                header_like_lines += 1;
            }
        }
    }
    header_like_lines >= 2
        || (header_like_lines >= 1
            && trimmed
                .lines()
                .any(|l| l.trim().to_ascii_uppercase().contains(" HTTP/")))
}

fn parse_raw_http_headers(
    trimmed: &str,
    fallback_domain: Option<&str>,
    domain_specs: &[CookieDomainSpec],
) -> CookieImportBatch {
    let mut batch = CookieImportBatch {
        format: Some(CookieImportFormat::RawHttpHeaders),
        ..CookieImportBatch::default()
    };
    let mut host_hdr: Option<String> = None;
    let mut referer_or_origin: Option<String> = None;
    let mut found_ua: Option<String> = None;
    let mut raw_cookies: Vec<String> = Vec::new();

    for line in trimmed.lines() {
        ingest_header_line_fields(
            line,
            &mut host_hdr,
            &mut referer_or_origin,
            &mut found_ua,
            &mut raw_cookies,
        );
    }

    let resolved_host = host_hdr
        .as_deref()
        .map(normalize_cookie_domain)
        .or_else(|| referer_or_origin.as_deref().and_then(extract_url_host))
        .or_else(|| fallback_domain.map(normalize_cookie_domain))
        .unwrap_or_default();

    populate_header_based_batch(
        &mut batch,
        &resolved_host,
        true,
        found_ua,
        &raw_cookies,
        domain_specs,
    );
    batch
}

fn parse_hostless_cookie_or_bare_token(
    trimmed: &str,
    fallback_domain: Option<&str>,
    bare_token_cookie_name: &str,
    domain_specs: &[CookieDomainSpec],
) -> CookieImportBatch {
    let mut batch = CookieImportBatch {
        format: Some(CookieImportFormat::CookieHeaderOrBareToken),
        ..CookieImportBatch::default()
    };

    let Some(fb) = fallback_domain.map(normalize_cookie_domain).filter(|s| !s.is_empty()) else {
        batch.warnings.push(
            "Hostless Cookie string or token requires a target domain selection.".to_string(),
        );
        return batch;
    };
    let domain_key = resolve_domain_key(&fb, domain_specs);
    let before = batch.entries.len() + batch.metadata.len();
    parse_cookie_pair_string_into_batch(trimmed, &domain_key, true, domain_specs, &mut batch);

    if batch.entries.len() + batch.metadata.len() == before
        && !trimmed.contains('=')
        && !trimmed.contains(char::is_whitespace)
    {
        let clean_tok = trimmed.trim_matches('"').trim_matches('\'');
        if !clean_tok.is_empty() {
            let eff_name = if bare_token_cookie_name.trim().is_empty() {
                resolve_bare_cookie_name(Some(&fb), domain_specs)
            } else {
                bare_token_cookie_name.trim()
            };
            let class = CookieClass::classify_default(eff_name, &domain_key, domain_specs);
            batch.entries.push(ImportedCookieEntry {
                domain_key: domain_key.clone(),
                cookie: StoredCookie {
                    name: eff_name.to_string(),
                    value: clean_tok.to_string(),
                    domain: domain_key,
                    host_only: false,
                    path: "/".to_string(),
                    secure: true,
                    expires_at: None,
                    class,
                    class_overridden: false,
                },
            });
        }
    }

    batch
}

fn parse_cookie_pair_string_into_batch(
    raw: &str,
    domain_key: &str,
    secure: bool,
    domain_specs: &[CookieDomainSpec],
    batch: &mut CookieImportBatch,
) {
    let trimmed = raw.trim();
    let body = if trimmed.len() >= 7
        && trimmed.is_char_boundary(7)
        && trimmed[..7].eq_ignore_ascii_case("cookie:")
    {
        trimmed[7..].trim()
    } else {
        trimmed
    };

    for pair in body.split(';') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let Some((raw_k, raw_v)) = pair.split_once('=') else {
            continue;
        };
        let key = raw_k.trim();
        let val = raw_v.trim().trim_matches('"').trim_matches('\'');
        if key.is_empty() {
            continue;
        }
        let lower_k = key.to_ascii_lowercase();
        if matches!(
            lower_k.as_str(),
            "path" | "domain" | "expires" | "max-age" | "samesite" | "secure" | "httponly"
        ) {
            continue;
        }
        if matches!(
            lower_k.as_str(),
            "4chan-ticket" | "captcha_ticket" | "ticket"
        ) {
            batch
                .metadata
                .insert("captcha_ticket".to_string(), val.to_string());
            continue;
        }
        let class = CookieClass::classify_default(key, domain_key, domain_specs);
        batch.entries.push(ImportedCookieEntry {
            domain_key: domain_key.to_string(),
            cookie: StoredCookie {
                name: key.to_string(),
                value: val.to_string(),
                domain: domain_key.to_string(),
                host_only: false,
                path: "/".to_string(),
                secure,
                expires_at: None,
                class,
                class_overridden: false,
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{DEFAULT_SHELL_USER_AGENT, SettingsBundle, ShellSettings};
    use std::collections::HashMap;

    #[test]
    fn test_cookie_classification_rfc6265_alias_isolation_private_filtering_and_shell_settings() {
        // 1. ShellSettings clean default UA (no custom app suffix) & SettingsBundle roundtrip
        let mut shell = ShellSettings::default();
        assert_eq!(shell.default_user_agent, DEFAULT_SHELL_USER_AGENT);
        assert!(!shell.default_user_agent.to_ascii_lowercase().contains("scry"));
        assert!(!shell.use_account_cookies_in_private_tabs);

        shell.default_user_agent = "   \r\n ".to_string();
        shell.use_account_cookies_in_private_tabs = true;
        let bundle = SettingsBundle::new(shell, HashMap::new());
        assert_eq!(bundle.shell.default_user_agent, DEFAULT_SHELL_USER_AGENT);
        assert!(bundle.shell.use_account_cookies_in_private_tabs);
        let json = bundle.to_json_pretty().expect("serialize bundle");
        let restored = SettingsBundle::from_json_str(&json).expect("deserialize bundle");
        assert_eq!(restored, bundle);

        // 2. CookieClass automatic classification (gateway Access vs safe Account default)
        let specs = vec![
            CookieDomainSpec::new("primary-board.example")
                .with_aliases(["alt-board.example"])
                .with_access_cookies(["custom_gate_tok"]),
            CookieDomainSpec::new("desuarchive.org"),
            CookieDomainSpec::new("archive.4plebs.org"),
        ];

        for gw in [
            "cf_clearance",
            "__cf_bm",
            "_cfuvid",
            "cf_chl_2",
            "cf_chl_rc_m",
            "_tcs",
            "__ddg1_",
            "__ddgmark_",
            "custom_gate_tok",
        ] {
            assert_eq!(
                CookieClass::classify_default(gw, "primary-board.example", &specs),
                CookieClass::Access,
                "expected Access for {gw}"
            );
        }
        assert_eq!(
            CookieClass::classify_default("custom_gate_tok", "desuarchive.org", &specs),
            CookieClass::Account,
            "plugin access cookie should scope to its declared CookieDomainSpec"
        );
        for acct in ["session_id", "pass_id", "auth_token"] {
            assert_eq!(
                CookieClass::classify_default(acct, "primary-board.example", &specs),
                CookieClass::Account,
                "expected Account for {acct}"
            );
        }

        // 3. RFC 6265 sibling alias grouping vs cross-domain isolation, path, secure, expiry, and PrivateTab filtering
        let mut store = CookieStore::new();
        let now = 1_750_000_000u64;

        store.upsert_cookie(
            StoredCookie {
                name: "cf_clearance".to_string(),
                value: "board_cf".to_string(),
                domain: ".primary-board.example".to_string(),
                host_only: false,
                path: "/".to_string(),
                secure: true,
                expires_at: Some(now + 3600),
                class: CookieClass::Access,
                class_overridden: false,
            },
            &specs,
        );
        store.upsert_cookie(
            StoredCookie {
                name: "pass_id".to_string(),
                value: "secret_pass".to_string(),
                domain: ".primary-board.example".to_string(),
                host_only: false,
                path: "/".to_string(),
                secure: true,
                expires_at: Some(now + 3600),
                class: CookieClass::Account,
                class_overridden: false,
            },
            &specs,
        );
        store.upsert_cookie(
            StoredCookie {
                name: "admin_only".to_string(),
                value: "sub_path_tok".to_string(),
                domain: "sys.primary-board.example".to_string(),
                host_only: true,
                path: "/admin".to_string(),
                secure: true,
                expires_at: Some(now + 3600),
                class: CookieClass::Account,
                class_overridden: false,
            },
            &specs,
        );
        store.upsert_cookie(
            StoredCookie {
                name: "expired_tok".to_string(),
                value: "stale".to_string(),
                domain: ".primary-board.example".to_string(),
                host_only: false,
                path: "/".to_string(),
                secure: false,
                expires_at: Some(now),
                class: CookieClass::Access,
                class_overridden: false,
            },
            &specs,
        );
        store.upsert_cookie(
            StoredCookie {
                name: "cf_clearance".to_string(),
                value: "desu_cf".to_string(),
                domain: ".desuarchive.org".to_string(),
                host_only: false,
                path: "/".to_string(),
                secure: true,
                expires_at: Some(now + 7200),
                class: CookieClass::Access,
                class_overridden: false,
            },
            &specs,
        );

        // Missing-UA warning for cf_clearance when ua_verified is false and domain UA unset
        assert!(store.has_unverified_clearance_ua("desuarchive.org"));
        store.set_domain_user_agent(
            "desuarchive.org",
            Some("Mozilla/5.0 CustomBrowser/135.0".to_string()),
        );
        assert!(!store.has_unverified_clearance_ua("desuarchive.org"));
        assert_eq!(
            store.user_agent_for_url(
                "https://desuarchive.org/_/api/chan/thread/g/1/",
                DEFAULT_SHELL_USER_AGENT,
                &specs,
            ),
            "Mozilla/5.0 CustomBrowser/135.0"
        );
        assert_eq!(
            store.user_agent_for_url(
                "https://archive.4plebs.org/_/api/chan/thread/g/1/",
                DEFAULT_SHELL_USER_AGENT,
                &specs,
            ),
            DEFAULT_SHELL_USER_AGENT
        );

        // Sibling alias `boards.alt-board.example` receives domain cookies from `primary-board.example`
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://boards.alt-board.example/g/catalog.json",
                    now,
                    false,
                    false,
                    &specs,
                )
                .as_deref(),
            Some("cf_clearance=board_cf; pass_id=secret_pass")
        );

        // Host-only + `/admin` path boundary (`RFC 6265 §5.1.4`: `/admin/panel` matches, `/administrator` does NOT)
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://sys.primary-board.example/admin/panel",
                    now,
                    false,
                    false,
                    &specs,
                )
                .as_deref(),
            Some("admin_only=sub_path_tok; cf_clearance=board_cf; pass_id=secret_pass")
        );
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://sys.primary-board.example/administrator",
                    now,
                    false,
                    false,
                    &specs,
                )
                .as_deref(),
            Some("cf_clearance=board_cf; pass_id=secret_pass")
        );

        // Secure cookies withheld over plain non-loopback http://
        assert_eq!(
            store.cookie_header_for_url(
                "http://boards.primary-board.example/g/",
                now,
                false,
                false,
                &specs,
            ),
            None
        );

        // Strict cross-domain isolation: desuarchive.org gets ONLY desu_cf, archive.4plebs.org & CDN get None!
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://desuarchive.org/_/api/chan/thread/g/1/",
                    now,
                    false,
                    false,
                    &specs,
                )
                .as_deref(),
            Some("cf_clearance=desu_cf")
        );
        assert_eq!(
            store.cookie_header_for_url(
                "https://archive.4plebs.org/_/api/chan/thread/g/1/",
                now,
                false,
                false,
                &specs,
            ),
            None
        );
        assert_eq!(
            store.cookie_header_for_url(
                "https://desu-usergeneratedcontent.xyz/g/image/123.jpg",
                now,
                false,
                false,
                &specs,
            ),
            None
        );

        // PrivateTab filtering: default withholds Account cookies (`pass_id`), opt-in includes both
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://boards.primary-board.example/g/",
                    now,
                    true,
                    false,
                    &specs,
                )
                .as_deref(),
            Some("cf_clearance=board_cf")
        );
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://boards.primary-board.example/g/",
                    now,
                    true,
                    true,
                    &specs,
                )
                .as_deref(),
            Some("cf_clearance=board_cf; pass_id=secret_pass")
        );

        // Manual override (`Access <-> Account`) persists across re-upserts!
        assert_eq!(
            store.toggle_cookie_class("primary-board.example", "pass_id"),
            Some(CookieClass::Access)
        );
        store.upsert_cookie(
            StoredCookie {
                name: "pass_id".to_string(),
                value: "rotated_pass".to_string(),
                domain: ".primary-board.example".to_string(),
                host_only: false,
                path: "/".to_string(),
                secure: true,
                expires_at: Some(now + 3600),
                class: CookieClass::Account,
                class_overridden: false,
            },
            &specs,
        );
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://boards.primary-board.example/g/",
                    now,
                    true,
                    false,
                    &specs,
                )
                .as_deref(),
            Some("cf_clearance=board_cf; pass_id=rotated_pass")
        );
    }

    #[test]
    fn test_set_cookie_ingestion_2xx_clearance_guard_and_private_overlay() {
        let specs = vec![
            CookieDomainSpec::new("primary-board.example")
                .with_aliases(["alt-board.example"])
                .with_access_cookies(["pass_enabled"]),
            CookieDomainSpec::new("desuarchive.org"),
        ];
        let now = 1_750_000_000u64;

        // 1. Seed CookieStore with initial cookies and metadata["captcha_ticket"]
        let mut store = CookieStore::new();
        for (name, val, class) in [
            ("cf_clearance", "working_cf_tok", CookieClass::Access),
            ("__cf_bm", "initial_bm", CookieClass::Access),
            ("user_session", "secret_acct_tok", CookieClass::Account),
        ] {
            let _ = store.upsert_cookie(
                StoredCookie {
                    name: name.to_string(),
                    value: val.to_string(),
                    domain: "primary-board.example".to_string(),
                    host_only: false,
                    path: "/".to_string(),
                    secure: true,
                    expires_at: None,
                    class,
                    class_overridden: false,
                },
                &specs,
            );
        }
        store
            .metadata
            .insert("captcha_ticket".to_string(), "ticket_abc_999".to_string());
        assert_eq!(
            store.metadata.get("captcha_ticket").map(String::as_str),
            Some("ticket_abc_999")
        );
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://boards.primary-board.example/g/",
                    now,
                    false,
                    false,
                    &specs,
                )
                .as_deref(),
            Some("__cf_bm=initial_bm; cf_clearance=working_cf_tok; user_session=secret_acct_tok")
        );

        // 2. Non-2xx (403/503 challenge) Set-Cookie NEVER overwrites or deletes `cf_clearance` (or Account cookies),
        //    while rolling cookies (`__cf_bm`, `_tcs`, `_cfuvid`) DO rotate!
        let challenge_headers = vec![
            "cf_clearance=deleted; Domain=.primary-board.example; Path=/; Max-Age=0; Secure; HttpOnly".to_string(),
            "cf_clearance=bad_403_val; Domain=.primary-board.example; Path=/; Max-Age=3600; Secure".to_string(),
            "user_session=deleted; Domain=.primary-board.example; Path=/; Max-Age=0".to_string(),
            "__cf_bm=rotated_403_bm; Domain=.primary-board.example; Path=/; Max-Age=1800; Secure; HttpOnly".to_string(),
            "_cfuvid=uvid_403; Domain=.primary-board.example; Path=/; Secure".to_string(),
            "_tcs=tcs_403; Domain=.primary-board.example; Path=/; Secure".to_string(),
            // Cross-domain Domain= spoofing attempt from primary-board.example targeting desuarchive.org must be rejected!
            "__cf_bm=spoofed; Domain=.desuarchive.org; Path=/; Secure".to_string(),
        ];
        assert!(store.ingest_set_cookie_headers_for_url(
            "https://boards.primary-board.example/g/",
            &challenge_headers,
            false,
            false,
            now,
            &specs,
        ));
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://boards.primary-board.example/g/",
                    now,
                    false,
                    false,
                    &specs,
                )
                .as_deref(),
            Some("__cf_bm=rotated_403_bm; _cfuvid=uvid_403; _tcs=tcs_403; cf_clearance=working_cf_tok; user_session=secret_acct_tok")
        );
        assert!(!store.origins.contains_key("desuarchive.org"));

        // 3. 2xx response updates `cf_clearance` and parses `Expires=` HTTP-date
        let ok_headers = vec![
            "cf_clearance=fresh_200_cf; Domain=.primary-board.example; Path=/; Expires=Wed, 21 Oct 2037 07:28:00 GMT; Secure; HttpOnly".to_string(),
        ];
        assert!(store.ingest_set_cookie_headers_for_url(
            "https://boards.primary-board.example/g/",
            &ok_headers,
            true,
            false,
            now,
            &specs,
        ));
        let updated_cf = store
            .origins
            .get("primary-board.example")
            .and_then(|j| j.cookies.get("cf_clearance"))
            .expect("updated cf_clearance");
        assert_eq!(updated_cf.value, "fresh_200_cf");
        assert!(updated_cf.expires_at.expect("parsed Expires") > 2_100_000_000);

        // 4. PrivateTab (`is_private == true`) writes Set-Cookie rotations ONLY into `private_overlay`
        //    (never mutating `origins` or serialized JSON), and `clear_private_overlay()` wipes it!
        let origins_snapshot_before = store.origins.clone();
        let priv_headers = vec![
            "__cf_bm=ephemeral_private_bm; Domain=.primary-board.example; Path=/; Max-Age=1800; Secure".to_string(),
        ];
        let persisted_changed = store.ingest_set_cookie_headers_for_url(
            "https://boards.primary-board.example/g/",
            &priv_headers,
            false,
            true,
            now,
            &specs,
        );
        assert!(
            !persisted_changed,
            "PrivateTab Set-Cookie must not report persisted origins mutation"
        );
        assert_eq!(store.origins, origins_snapshot_before);

        // Private tab sees the rotated `__cf_bm` (and only Access cookies by default)
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://boards.primary-board.example/g/",
                    now,
                    true,
                    false,
                    &specs,
                )
                .as_deref(),
            Some("__cf_bm=ephemeral_private_bm; _cfuvid=uvid_403; _tcs=tcs_403; cf_clearance=fresh_200_cf")
        );
        // Normal tab STILL sees the persisted `__cf_bm=rotated_403_bm`!
        assert!(
            store
                .cookie_header_for_url(
                    "https://boards.primary-board.example/g/",
                    now,
                    false,
                    false,
                    &specs,
                )
                .expect("normal header")
                .contains("__cf_bm=rotated_403_bm")
        );

        // Serialized JSON excludes `private_overlay`
        let serialized = serde_json::to_string_pretty(&store).expect("serialize store");
        assert!(!serialized.contains("ephemeral_private_bm"));
        let reloaded = CookieStore::load_from_json(&serialized, &specs).expect("reload schema");
        assert_eq!(reloaded.origins, store.origins);
        assert_eq!(reloaded.metadata, store.metadata);

        // Purging private overlay restores PrivateTab view back to persisted Access cookies
        store.clear_private_overlay();
        assert!(store.private_overlay.is_empty());
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://boards.primary-board.example/g/",
                    now,
                    true,
                    false,
                    &specs,
                )
                .as_deref(),
            Some("__cf_bm=rotated_403_bm; _cfuvid=uvid_403; _tcs=tcs_403; cf_clearance=fresh_200_cf")
        );
    }

    #[test]
    fn test_parse_all_five_import_formats_ua_verification_and_domain_spec_filtering() {
        let specs = vec![
            CookieDomainSpec::new("primary-board.example").with_aliases(["alt-board.example"]),
            CookieDomainSpec::new("desuarchive.org"),
            CookieDomainSpec::new("archive.4plebs.org"),
        ];
        let now = 1_750_000_000u64;
        let mut store = CookieStore::new();

        // 1a. DevTools Copy as cURL (Chrome 124+ ANSI $'...' + `-b` + multiline `\`)
        let chrome_curl = concat!(
            "curl 'https://desuarchive.org/g/thread/110203754/' \\\n",
            "  -H 'accept: text/html,application/xhtml+xml' \\\n",
            "  -b $'cf_clearance=desu_curl_cf\\x2d1; __cf_bm=desu_curl_bm' \\\n",
            "  -H $'user-agent: Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36'"
        );
        let (cnt_curl, batch_curl) =
            store.import_from_str(chrome_curl, None, "cf_clearance", &specs, false);
        assert_eq!(batch_curl.format, Some(CookieImportFormat::Curl));
        assert_eq!(cnt_curl, 2);
        assert!(!store.has_unverified_clearance_ua("desuarchive.org"));
        assert_eq!(
            store.user_agent_for_url("https://desuarchive.org/g/", "fallback", &specs),
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36"
        );
        assert_eq!(
            store
                .cookie_header_for_url("https://desuarchive.org/g/", now, true, false, &specs)
                .as_deref(),
            Some("__cf_bm=desu_curl_bm; cf_clearance=desu_curl_cf-1")
        );

        // 1b. DevTools Copy as cURL with `--url`, `-A`, and `-H "Cookie: ..."`
        let posix_curl = r#"curl --url "https://boards.alt-board.example/g/" -A 'Mozilla/5.0 Firefox/136.0' -H "Cookie: cf_clearance=board_cf; posting_pass=my_pass""#;
        let (cnt_pcurl, _) =
            store.import_from_str(posix_curl, None, "posting_pass", &specs, false);
        assert_eq!(cnt_pcurl, 2);
        assert_eq!(
            store.user_agent_for_url("https://sys.primary-board.example/post", "fallback", &specs),
            "Mozilla/5.0 Firefox/136.0"
        );
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://sys.primary-board.example/post",
                    now,
                    false,
                    false,
                    &specs
                )
                .as_deref(),
            Some("cf_clearance=board_cf; posting_pass=my_pass")
        );

        // 2a. Firefox DevTools `requestHeaders` JSON (with `Host` header)
        let ff_json = r#"{
            "requestHeaders": {
                "headers": [
                    {"name": "Host", "value": "archive.4plebs.org"},
                    {"name": "User-Agent", "value": "Mozilla/5.0 (X11; Linux x86_64; rv:136.0) Gecko/20100101 Firefox/136.0"},
                    {"name": "Cookie", "value": "cf_clearance=plebs_cf; session_tok=plebs_sess"}
                ]
            }
        }"#;
        let (cnt_ff, batch_ff) =
            store.import_from_str(ff_json, None, "cf_clearance", &specs, false);
        assert_eq!(
            batch_ff.format,
            Some(CookieImportFormat::RequestHeadersJson)
        );
        assert_eq!(cnt_ff, 2);
        assert!(!store.has_unverified_clearance_ua("archive.4plebs.org"));
        assert_eq!(
            store
                .cookie_header_for_url(
                    "https://archive.4plebs.org/_/api/chan/thread/g/1/",
                    now,
                    true,
                    false,
                    &specs
                )
                .as_deref(),
            Some("cf_clearance=plebs_cf")
        );

        // 2b. Raw HTTP/2 pseudo-headers (`:authority:`)
        let raw_h2 = "\
:authority: archive.4plebs.org
:method: GET
:path: /g/
cookie: cf_clearance=plebs_cf_v2; __cf_bm=plebs_bm_v2
user-agent: Mozilla/5.0 Firefox/137.0";
        let (cnt_h2, batch_h2) =
            store.import_from_str(raw_h2, None, "cf_clearance", &specs, false);
        assert_eq!(batch_h2.format, Some(CookieImportFormat::RawHttpHeaders));
        assert_eq!(cnt_h2, 2);
        assert_eq!(
            store.user_agent_for_url("https://archive.4plebs.org/g/", "fallback", &specs),
            "Mozilla/5.0 Firefox/137.0"
        );

        // 3. Cookie-Editor JSON array (mixed domains + strict_domain_filter + missing-UA warning on new domain!)
        let mut filtered_store = CookieStore::new();
        let cookie_editor_json = r#"[
            {
                "domain": ".desuarchive.org",
                "expirationDate": 1795000000.75,
                "hostOnly": false,
                "name": "cf_clearance",
                "path": "/",
                "secure": true,
                "session": false,
                "value": "editor_desu_cf"
            },
            {
                "domain": ".github.com",
                "expirationDate": 1795000000,
                "hostOnly": false,
                "name": "user_session",
                "path": "/",
                "secure": true,
                "value": "unrelated_github_cookie"
            }
        ]"#;
        let (cnt_ce, batch_ce) = filtered_store.import_from_str(
            cookie_editor_json,
            None,
            "cf_clearance",
            &specs,
            true,
        );
        assert_eq!(batch_ce.format, Some(CookieImportFormat::CookieEditorJson));
        assert_eq!(cnt_ce, 1, "unrelated .github.com must be filtered out");
        assert!(!filtered_store.origins.contains_key("github.com"));
        // Imported from Cookie-Editor without User-Agent -> triggers unverified clearance UA warning!
        assert!(filtered_store.has_unverified_clearance_ua("desuarchive.org"));
        assert_eq!(
            filtered_store
                .origins
                .get("desuarchive.org")
                .and_then(|j| j.cookies.get("cf_clearance"))
                .and_then(|c| c.expires_at),
            Some(1_795_000_000)
        );

        // 4. Netscape `cookies.txt` (including `#HttpOnly_.domain` rows and `#` comment lines)
        let netscape_txt = "\
# Netscape HTTP Cookie File
# https://curl.se/docs/http-cookies.html

#HttpOnly_.desuarchive.org\tTRUE\t/\tTRUE\t1800000000\t__cf_bm\tnetscape_bm_val
primary-board.example\tFALSE\t/\tTRUE\t0\tpass_id\tnetscape_pass_val
.unrelated.example\tTRUE\t/\tFALSE\t1800000000\tfoo\tbar
";
        let (cnt_ns, batch_ns) = filtered_store.import_from_str(
            netscape_txt,
            None,
            "cf_clearance",
            &specs,
            true,
        );
        assert_eq!(
            batch_ns.format,
            Some(CookieImportFormat::NetscapeCookiesTxt)
        );
        assert_eq!(cnt_ns, 2);
        assert!(!filtered_store.origins.contains_key("unrelated.example"));
        let ns_bm = filtered_store
            .origins
            .get("desuarchive.org")
            .and_then(|j| j.cookies.get("__cf_bm"))
            .expect("netscape #HttpOnly_ cookie");
        assert_eq!(ns_bm.value, "netscape_bm_val");
        assert!(!ns_bm.host_only);
        assert_eq!(ns_bm.class, CookieClass::Access);
        let ns_pass = filtered_store
            .origins
            .get("primary-board.example")
            .and_then(|j| j.cookies.get("pass_id"))
            .expect("netscape session cookie");
        assert!(ns_pass.host_only);
        assert_eq!(ns_pass.expires_at, None);

        // 5. Hostless `Cookie: k=v; captcha_ticket=...` and bare single token
        let mut bare_store = CookieStore::new();
        let (cnt_hdr, _) = bare_store.import_from_str(
            "Cookie: cf_clearance=raw_cf; captcha_ticket=tkt_777",
            Some("primary-board.example"),
            "posting_pass",
            &specs,
            false,
        );
        assert_eq!(cnt_hdr, 1);
        assert_eq!(
            bare_store.metadata.get("captcha_ticket").map(String::as_str),
            Some("tkt_777")
        );
        let (cnt_bare, batch_bare) = bare_store.import_from_str(
            "bare_token_xyz_987",
            Some("primary-board.example"),
            "posting_pass",
            &specs,
            false,
        );
        assert_eq!(
            batch_bare.format,
            Some(CookieImportFormat::CookieHeaderOrBareToken)
        );
        assert_eq!(cnt_bare, 1);
        assert_eq!(
            bare_store
                .cookie_header_for_url(
                    "https://boards.primary-board.example/g/",
                    now,
                    false,
                    false,
                    &specs
                )
                .as_deref(),
            Some("cf_clearance=raw_cf; posting_pass=bare_token_xyz_987")
        );

        // 6. DevTools `Request Cookies` JSON object (with and without explicit domain)
        let req_cookies_json = r#"{
    "Request Cookies": {
        "__cf_bm": "bm_val_1",
        "_cfuvid": "uvid_val_2",
        "_tcs": "tcs_val_3",
        "4chan_pass": "pass_val_4",
        "cf_clearance": "cf_val_5",
        "csrf": "csrf_val_6"
    }
}"#;
        let mut no_dom_store = CookieStore::new();
        let (cnt_no_dom, batch_no_dom) = no_dom_store.import_from_str(
            req_cookies_json,
            None,
            "posting_pass",
            &specs,
            false,
        );
        assert_eq!(
            batch_no_dom.format,
            Some(CookieImportFormat::RequestCookiesJson)
        );
        assert_eq!(cnt_no_dom, 0);
        assert!(!batch_no_dom.warnings.is_empty());

        let mut req_cookies_store = CookieStore::new();
        let (cnt_rc, batch_rc) = req_cookies_store.import_from_str(
            req_cookies_json,
            Some("primary-board.example"),
            "posting_pass",
            &specs,
            false,
        );
        assert_eq!(
            batch_rc.format,
            Some(CookieImportFormat::RequestCookiesJson)
        );
        assert_eq!(cnt_rc, 6);
        assert!(
            batch_rc.user_agents.is_empty(),
            "Request Cookies JSON must leave domain on global fallback User-Agent"
        );
        assert_eq!(
            req_cookies_store.user_agent_for_url(
                "https://boards.primary-board.example/g/",
                "GlobalUA/1.0",
                &specs
            ),
            "GlobalUA/1.0"
        );
        let pub_rc_hdr = req_cookies_store
            .cookie_header_for_url(
                "https://boards.primary-board.example/g/",
                now,
                false,
                false,
                &specs,
            )
            .expect("public request cookies header");
        assert!(pub_rc_hdr.contains("4chan_pass=pass_val_4"));
        assert!(pub_rc_hdr.contains("cf_clearance=cf_val_5"));
        assert!(pub_rc_hdr.contains("csrf=csrf_val_6"));
        let priv_rc_hdr = req_cookies_store
            .cookie_header_for_url(
                "https://boards.primary-board.example/g/",
                now,
                true,
                false,
                &specs,
            )
            .expect("private request cookies header");
        assert!(priv_rc_hdr.contains("cf_clearance=cf_val_5"));
        assert!(priv_rc_hdr.contains("__cf_bm=bm_val_1"));
        assert!(!priv_rc_hdr.contains("4chan_pass="));
        assert!(!priv_rc_hdr.contains("csrf="));
    }
}
