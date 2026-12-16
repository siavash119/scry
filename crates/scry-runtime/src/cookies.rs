//! Thread-safe per-plugin [`SharedCookieStore`] (`<plugin_data_dir>/cookies.json` with `0600`
//! Unix permissions) and read-only SQLite snapshot cookie importers for Gecko (`Firefox`,
//! `LibreWolf`, `Zen`) and Linux Chromium (`Chrome`, `Brave`, `Chromium`) profiles.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use aes_gcm::{Aes256Gcm, KeyInit as AeadKeyInit, Nonce, aead::Aead};
pub use scry_core::BrowserKind;
use scry_core::{
    CookieClass, CookieDomainSpec, CookieImportBatch, CookieImportSource, CookieImportSourceOption,
    CookieStore, ImportedCookieEntry, ParsedSetCookie, StoredCookie, normalize_cookie_domain,
    parse_cookie_import_input, resolve_domain_key,
};

const WEBKIT_TO_UNIX_EPOCH_SECS: i64 = 11_644_473_600;
static TEMP_SNAPSHOT_SEQ: AtomicU64 = AtomicU64::new(1);

/// Returns the current wall-clock Unix timestamp in seconds.
pub fn current_unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Discovered local browser profile eligible for [`CookieImportSource`] selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedBrowserProfile {
    pub kind: BrowserKind,
    pub profile_name: String,
    pub profile_dir: PathBuf,
}

impl DetectedBrowserProfile {
    pub fn matches_profile_query(&self, query: &str) -> bool {
        let q = query.trim();
        if q.is_empty() {
            return true;
        }
        if self.profile_name.eq_ignore_ascii_case(q) {
            return true;
        }
        if let Some(dir_name) = self.profile_dir.file_name().and_then(|s| s.to_str()) {
            if dir_name.eq_ignore_ascii_case(q) {
                return true;
            }
            if let Some((_, suffix)) = dir_name.split_once('.')
                && suffix.eq_ignore_ascii_case(q)
            {
                return true;
            }
        }
        false
    }
}

/// Summary and extracted [`CookieImportBatch`] produced by local browser SQLite snapshot discovery.
#[derive(Debug, Clone, Default)]
pub struct BrowserCookieImportReport {
    pub batch: CookieImportBatch,
    pub imported_count: usize,
    pub scanned_profiles: Vec<String>,
    pub diagnostics: Vec<String>,
}

impl BrowserCookieImportReport {
    fn push_diagnostic_unique(&mut self, msg: String) {
        if !self.diagnostics.contains(&msg) {
            self.diagnostics.push(msg);
        }
    }
}

#[derive(Debug)]
struct SharedCookieStoreInner {
    store: CookieStore,
    cookie_path: Option<PathBuf>,
    legacy_fallback_domain: String,
    domain_specs: Vec<CookieDomainSpec>,
    cf_challenged_domains: HashSet<String>,
    default_user_agent: String,
    use_account_cookies_in_private_tabs: bool,
    cookie_import_source: CookieImportSource,
    available_import_sources: Vec<CookieImportSourceOption>,
}

/// Thread-safe handle wrapping [`CookieStore`], per-plugin `cookies.json` persistence, and
/// transient Cloudflare challenge tracking.
#[derive(Debug, Clone)]
pub struct SharedCookieStore {
    inner: Arc<RwLock<SharedCookieStoreInner>>,
}

/// Enabled plugin cookie target exposed to [`crate::SettingsController`] and multi-plugin cookie import.
#[derive(Debug, Clone)]
pub struct PluginCookieTarget {
    pub plugin_id: String,
    pub plugin_name: String,
    pub store: SharedCookieStore,
    pub domains: Vec<CookieDomainSpec>,
}

impl Default for SharedCookieStore {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl SharedCookieStore {
    pub fn in_memory() -> Self {
        Self::in_memory_with_specs("", &[])
    }

    pub fn in_memory_with_specs(
        legacy_fallback_domain: &str,
        domain_specs: &[CookieDomainSpec],
    ) -> Self {
        Self {
            inner: Arc::new(RwLock::new(SharedCookieStoreInner {
                store: CookieStore::new(),
                cookie_path: None,
                legacy_fallback_domain: legacy_fallback_domain.to_string(),
                domain_specs: domain_specs.to_vec(),
                cf_challenged_domains: HashSet::new(),
                default_user_agent: scry_core::DEFAULT_SHELL_USER_AGENT.to_string(),
                use_account_cookies_in_private_tabs: false,
                cookie_import_source: CookieImportSource::Auto,
                available_import_sources: vec![CookieImportSourceOption::new(
                    CookieImportSource::Auto,
                    CookieImportSource::Auto.display_label(),
                )],
            })),
        }
    }

    /// Loads [`CookieStore`] from `path` (using `legacy_fallback_domain` as default domain for
    /// bare cookie imports), or initializes an empty store bound to `path`.
    pub fn load_from_path(
        path: impl AsRef<Path>,
        legacy_fallback_domain: &str,
        domain_specs: &[CookieDomainSpec],
    ) -> Self {
        let path_buf = path.as_ref().to_path_buf();
        let store = match std::fs::read_to_string(&path_buf) {
            Ok(raw) => CookieStore::load_from_json(&raw, domain_specs).unwrap_or_default(),
            Err(_) => CookieStore::new(),
        };
        Self {
            inner: Arc::new(RwLock::new(SharedCookieStoreInner {
                store,
                cookie_path: Some(path_buf),
                legacy_fallback_domain: legacy_fallback_domain.to_string(),
                domain_specs: domain_specs.to_vec(),
                cf_challenged_domains: HashSet::new(),
                default_user_agent: scry_core::DEFAULT_SHELL_USER_AGENT.to_string(),
                use_account_cookies_in_private_tabs: false,
                cookie_import_source: CookieImportSource::Auto,
                available_import_sources: vec![CookieImportSourceOption::new(
                    CookieImportSource::Auto,
                    CookieImportSource::Auto.display_label(),
                )],
            })),
        }
    }

    pub fn cookie_path(&self) -> Option<PathBuf> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.cookie_path.clone()
    }

    pub fn set_cookie_path(&self, path: Option<PathBuf>) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.cookie_path = path;
    }

    pub fn legacy_fallback_domain(&self) -> String {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.legacy_fallback_domain.clone()
    }

    pub fn domain_specs(&self) -> Vec<CookieDomainSpec> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.domain_specs.clone()
    }

    pub fn set_domain_specs(&self, domain_specs: Vec<CookieDomainSpec>) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.store.enforce_domain_specs(&domain_specs);
        guard.domain_specs = domain_specs;
    }

    pub fn default_user_agent(&self) -> String {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.default_user_agent.clone()
    }

    pub fn set_default_user_agent(&self, ua: impl Into<String>) {
        let cleaned: String = ua
            .into()
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .collect();
        let trimmed = cleaned.trim();
        let next = if trimmed.is_empty() {
            scry_core::DEFAULT_SHELL_USER_AGENT.to_string()
        } else {
            trimmed.to_string()
        };
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.default_user_agent = next;
    }

    pub fn use_account_cookies_in_private_tabs(&self) -> bool {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.use_account_cookies_in_private_tabs
    }

    pub fn set_use_account_cookies_in_private_tabs(&self, enabled: bool) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.use_account_cookies_in_private_tabs = enabled;
    }

    /// Synchronizes global fallback `default_user_agent`, `PrivateTab` `AccountCookie` policy,
    /// and active [`CookieImportSource`] from [`scry_core::ShellSettings`].
    pub fn sync_shell_privacy_policy(&self, settings: &scry_core::ShellSettings) {
        let cleaned: String = settings
            .default_user_agent
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .collect();
        let trimmed = cleaned.trim();
        let next_ua = if trimmed.is_empty() {
            scry_core::DEFAULT_SHELL_USER_AGENT.to_string()
        } else {
            trimmed.to_string()
        };
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.default_user_agent = next_ua;
        guard.use_account_cookies_in_private_tabs = settings.use_account_cookies_in_private_tabs;
        guard.cookie_import_source = settings.cookie_import_source.clone();
    }

    pub fn cookie_import_source(&self) -> CookieImportSource {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.cookie_import_source.clone()
    }

    pub fn set_cookie_import_source(&self, source: CookieImportSource) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.cookie_import_source = source;
    }

    pub fn available_import_sources(&self) -> Vec<CookieImportSourceOption> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.available_import_sources.clone()
    }

    pub fn set_available_import_sources(&self, sources: Vec<CookieImportSourceOption>) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.available_import_sources = sources;
    }

    /// Resolves the outgoing RFC 6265 `Cookie` header for `url` under `is_private` and the active
    /// `use_account_cookies_in_private_tabs` policy stored on this handle.
    pub fn effective_cookie_header_for_url(&self, url: &str, is_private: bool) -> Option<String> {
        let now = current_unix_timestamp();
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.store.cookie_header_for_url(
            url,
            now,
            is_private,
            guard.use_account_cookies_in_private_tabs,
            &guard.domain_specs,
        )
    }

    /// Resolves the outgoing `User-Agent` for `url`, preferring any per-domain override in
    /// `CookieStore` (`PrivateTab` overlay first when `is_private == true`, then persisted domain
    /// binding) and falling back to this handle's global `default_user_agent`.
    pub fn effective_user_agent_for_url(&self, url: &str, is_private: bool) -> String {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.store.user_agent_for_url_in_context(
            url,
            &guard.default_user_agent,
            is_private,
            &guard.domain_specs,
        )
    }

    pub fn snapshot(&self) -> CookieStore {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.store.clone()
    }

    pub fn read<R>(&self, f: impl FnOnce(&CookieStore) -> R) -> R {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        f(&guard.store)
    }

    pub fn write<R>(&self, f: impl FnOnce(&mut CookieStore) -> R) -> R {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        f(&mut guard.store)
    }

    /// Atomically persists the underlying [`CookieStore`] to `cookie_path` with `0600` Unix
    /// permissions (excluding `private_overlay`). No-op when `cookie_path` is `None`.
    pub fn save(&self) -> Result<(), String> {
        let (path_opt, json) = {
            let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
            let Some(ref p) = guard.cookie_path else {
                return Ok(());
            };
            let serialized = serde_json::to_string_pretty(&guard.store)
                .map_err(|e| format!("Failed to serialize CookieStore: {e}"))?;
            (Some(p.clone()), serialized)
        };
        let Some(path) = path_opt else {
            return Ok(());
        };
        write_atomic_0600(&path, json.as_bytes())
    }

    /// Persists the underlying [`CookieStore`] atomically (`0600` Unix permissions) off the GUI
    /// thread via a FIFO background writer thread in production (`!is_sandboxed`), or
    /// synchronously inside `ShellProfile::sandboxed` test profiles for deterministic assertions.
    pub fn save_nonblocking(&self, is_sandboxed: bool) {
        let (path_opt, json) = {
            let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
            let Some(ref p) = guard.cookie_path else {
                return;
            };
            let Ok(serialized) = serde_json::to_string_pretty(&guard.store) else {
                return;
            };
            (Some(p.clone()), serialized)
        };
        let Some(path) = path_opt else {
            return;
        };
        if is_sandboxed {
            let _ = write_atomic_0600(&path, json.as_bytes());
            return;
        }
        static COOKIE_BG_WRITER: std::sync::OnceLock<std::sync::mpsc::Sender<(PathBuf, String)>> =
            std::sync::OnceLock::new();
        let tx = COOKIE_BG_WRITER.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<(PathBuf, String)>();
            let _ = std::thread::Builder::new()
                .name("scry-cookie-writer".to_string())
                .spawn(move || {
                    while let Ok((p, c)) = rx.recv() {
                        let _ = write_atomic_0600(&p, c.as_bytes());
                    }
                });
            tx
        });
        if tx.send((path.clone(), json.clone())).is_err() {
            let _ = write_atomic_0600(&path, json.as_bytes());
        }
    }

    /// Clears all ephemeral `PrivateTab` `Set-Cookie` mutations from memory.
    pub fn clear_private_overlay(&self) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.store.clear_private_overlay();
    }

    pub fn clear_domain(&self, domain_key: &str) -> bool {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let norm = resolve_domain_key(domain_key, &guard.domain_specs);
        guard.cf_challenged_domains.remove(&norm);
        guard.store.clear_domain(&norm)
    }

    pub fn clear_all(&self) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.cf_challenged_domains.clear();
        guard.store.clear_all();
    }

    pub fn metadata_value(&self, key: &str) -> Option<String> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.store.metadata.get(key).cloned()
    }

    pub fn set_metadata_value(&self, key: impl Into<String>, value: Option<String>) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let k = key.into();
        match value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
            Some(v) => {
                guard.store.metadata.insert(k, v);
            }
            None => {
                guard.store.metadata.remove(&k);
            }
        }
    }

    /// Records that `domain` returned a Cloudflare `403`/`503` challenge.
    pub fn mark_cf_challenged(&self, domain: &str) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let norm = resolve_domain_key(domain, &guard.domain_specs);
        if !norm.is_empty() {
            guard.cf_challenged_domains.insert(norm);
        }
    }

    /// Clears transient Cloudflare challenge state for `domain`.
    pub fn clear_cf_challenged(&self, domain: &str) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let norm = resolve_domain_key(domain, &guard.domain_specs);
        guard.cf_challenged_domains.remove(&norm);
    }

    /// Returns `true` if `domain` is currently marked as blocked by a Cloudflare challenge.
    pub fn is_cf_challenged(&self, domain: &str) -> bool {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let norm = resolve_domain_key(domain, &guard.domain_specs);
        guard.cf_challenged_domains.contains(&norm)
    }

    pub fn cf_challenged_domains(&self) -> Vec<String> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut list: Vec<String> = guard.cf_challenged_domains.iter().cloned().collect();
        list.sort();
        list
    }

    pub fn cookie_header_for_url(
        &self,
        url: &str,
        is_private: bool,
        allow_account_in_private: bool,
    ) -> Option<String> {
        self.cookie_header_for_url_at(
            url,
            current_unix_timestamp(),
            is_private,
            allow_account_in_private,
        )
    }

    pub fn cookie_header_for_url_at(
        &self,
        url: &str,
        now_unix: u64,
        is_private: bool,
        allow_account_in_private: bool,
    ) -> Option<String> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.store.cookie_header_for_url(
            url,
            now_unix,
            is_private,
            allow_account_in_private,
            &guard.domain_specs,
        )
    }

    pub fn user_agent_for_url(&self, url: &str, fallback_ua: &str) -> String {
        self.user_agent_for_url_in_context(url, fallback_ua, false)
    }

    pub fn user_agent_for_url_in_context(
        &self,
        url: &str,
        fallback_ua: &str,
        is_private: bool,
    ) -> String {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard
            .store
            .user_agent_for_url_in_context(url, fallback_ua, is_private, &guard.domain_specs)
    }

    pub fn has_unverified_clearance_ua(&self, domain_key: &str) -> bool {
        self.has_unverified_clearance_ua_in_context(domain_key, false)
    }

    pub fn has_unverified_clearance_ua_in_context(
        &self,
        domain_key: &str,
        is_private: bool,
    ) -> bool {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let norm = resolve_domain_key(domain_key, &guard.domain_specs);
        guard
            .store
            .has_unverified_clearance_ua_in_context(&norm, is_private)
    }

    pub fn ingest_set_cookie_headers_for_url(
        &self,
        url: &str,
        set_cookies: &[String],
        is_successful: bool,
        is_private: bool,
    ) -> bool {
        let now = current_unix_timestamp();
        let parsed: Vec<ParsedSetCookie> = set_cookies
            .iter()
            .filter_map(|raw| parse_set_cookie_with_crate(raw))
            .collect();
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let specs = guard.domain_specs.clone();
        if is_successful
            && let Some(host) = scry_core::extract_url_host(url)
        {
            let norm = resolve_domain_key(&host, &specs);
            guard.cf_challenged_domains.remove(&norm);
        }
        guard.store.ingest_parsed_set_cookies_for_url(
            url,
            &parsed,
            is_successful,
            is_private,
            now,
            &specs,
        )
    }

    pub fn apply_import_batch(&self, batch: &CookieImportBatch) -> usize {
        self.apply_import_batch_with_privacy(batch, false)
    }

    pub fn apply_import_batch_with_privacy(
        &self,
        batch: &CookieImportBatch,
        is_private: bool,
    ) -> usize {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let specs = guard.domain_specs.clone();
        let count = guard
            .store
            .apply_import_batch_with_privacy(batch, &specs, is_private);
        for entry in &batch.entries {
            let norm = resolve_domain_key(&entry.cookie.domain, &specs);
            guard.cf_challenged_domains.remove(&norm);
        }
        count
    }

    pub fn import_from_str(
        &self,
        raw: &str,
        fallback_domain: Option<&str>,
        bare_token_cookie_name: &str,
        strict_domain_filter: bool,
    ) -> (usize, CookieImportBatch) {
        self.import_from_str_with_privacy(
            raw,
            fallback_domain,
            bare_token_cookie_name,
            strict_domain_filter,
            false,
        )
    }

    pub fn import_from_str_with_privacy(
        &self,
        raw: &str,
        fallback_domain: Option<&str>,
        bare_token_cookie_name: &str,
        strict_domain_filter: bool,
        is_private: bool,
    ) -> (usize, CookieImportBatch) {
        let specs = self.domain_specs();
        let parsed =
            parse_cookie_import_input(raw, fallback_domain, bare_token_cookie_name, &specs);
        let batch = if strict_domain_filter {
            parsed.filtered_to_specs(&specs)
        } else {
            parsed
        };
        let count = self.apply_import_batch_with_privacy(&batch, is_private);
        (count, batch)
    }

    pub fn import_from_browser_dirs(&self, dirs: &[PathBuf]) -> BrowserCookieImportReport {
        self.import_from_browser_dirs_with_privacy(dirs, false)
    }

    pub fn import_from_browser_dirs_with_privacy(
        &self,
        dirs: &[PathBuf],
        is_private: bool,
    ) -> BrowserCookieImportReport {
        let specs = self.domain_specs();
        self.import_from_browser_dirs_with_specs(dirs, &specs, is_private)
    }

    pub fn import_from_browser_dirs_with_specs(
        &self,
        dirs: &[PathBuf],
        specs: &[CookieDomainSpec],
        is_private: bool,
    ) -> BrowserCookieImportReport {
        let mut report = import_cookies_from_browser_dirs(dirs, specs);
        let filtered = report.batch.filtered_to_specs(specs);
        report.imported_count = self.apply_import_batch_with_privacy(&filtered, is_private);
        report.batch = filtered;
        report
    }

    pub fn import_from_local_browsers(&self, is_sandboxed: bool) -> BrowserCookieImportReport {
        self.import_from_local_browsers_with_privacy(is_sandboxed, false)
    }

    pub fn import_from_local_browsers_with_privacy(
        &self,
        is_sandboxed: bool,
        is_private: bool,
    ) -> BrowserCookieImportReport {
        let specs = self.domain_specs();
        self.import_from_local_browsers_with_specs(&specs, is_sandboxed, is_private)
    }

    pub fn import_from_local_browsers_with_specs(
        &self,
        specs: &[CookieDomainSpec],
        is_sandboxed: bool,
        is_private: bool,
    ) -> BrowserCookieImportReport {
        let source = self.cookie_import_source();
        self.import_from_source_with_specs(&source, specs, is_sandboxed, None, is_private)
    }

    pub fn import_from_source_with_specs(
        &self,
        source: &CookieImportSource,
        specs: &[CookieDomainSpec],
        is_sandboxed: bool,
        sandbox_dirs: Option<&[PathBuf]>,
        is_private: bool,
    ) -> BrowserCookieImportReport {
        let mut report = import_cookies_from_source(source, specs, is_sandboxed, sandbox_dirs);
        let filtered = report.batch.filtered_to_specs(specs);
        report.imported_count = self.apply_import_batch_with_privacy(&filtered, is_private);
        report.batch = filtered;
        report
    }

    /// Exports cookies applicable to `url` (respecting `CookieDomainSpec` allowlists and
    /// `PrivateTab` `Access` vs. `Account` privacy rules) in Netscape `cookies.txt` format for
    /// transient `0600` `yt-dlp` staging.
    pub fn netscape_cookies_for_url(&self, url: &str, is_private: bool) -> Option<String> {
        let host = scry_core::extract_url_host(url)?;
        let specs = self.domain_specs();
        let domain_key = resolve_domain_key(&host, &specs);
        if domain_key.is_empty() {
            return None;
        }
        let matching_spec = specs.iter().find(|s| s.matches_host(&domain_key));
        let allow_acct_in_priv = self.use_account_cookies_in_private_tabs();
        let now = current_unix_timestamp();

        let rows: Vec<(String, String, String, bool, u64, String, String)> = self.read(|store| {
            let mut merged: BTreeMap<String, scry_core::StoredCookie> = BTreeMap::new();
            if let Some(jar) = store.origins.get(&domain_key) {
                for c in jar.cookies.values() {
                    if c.value.trim().is_empty() || c.is_expired(now) {
                        continue;
                    }
                    if let Some(spec) = matching_spec
                        && !spec.allows_cookie_name(&c.name)
                    {
                        continue;
                    }
                    if is_private && c.class == CookieClass::Account && !allow_acct_in_priv {
                        continue;
                    }
                    merged.insert(c.name.clone(), c.clone());
                }
            }
            if is_private
                && let Some(ov) = store.private_overlay.get(&domain_key)
            {
                for c in ov.values() {
                    if c.value.trim().is_empty() || c.is_expired(now) {
                        merged.remove(&c.name);
                        continue;
                    }
                    if let Some(spec) = matching_spec
                        && !spec.allows_cookie_name(&c.name)
                    {
                        continue;
                    }
                    merged.insert(c.name.clone(), c.clone());
                }
            }
            let dot_domain = format!(".{}", domain_key.trim_start_matches('.'));
            merged
                .into_values()
                .filter(|c| !c.value.contains(['\n', '\r', '\t']) && !c.name.contains(['\n', '\r', '\t']))
                .map(|c| {
                    let dom = if c.host_only {
                        domain_key.trim_start_matches('.').to_string()
                    } else {
                        dot_domain.clone()
                    };
                    let path = if c.path.trim().is_empty() || c.path.contains(['\n', '\r', '\t']) {
                        "/".to_string()
                    } else {
                        c.path
                    };
                    (
                        dom,
                        if c.host_only {
                            "FALSE".to_string()
                        } else {
                            "TRUE".to_string()
                        },
                        path,
                        c.secure,
                        c.expires_at.unwrap_or(0),
                        c.name,
                        c.value,
                    )
                })
                .collect()
        });

        if rows.is_empty() {
            return None;
        }
        let mut out = String::from("# Netscape HTTP Cookie File\n");
        for (dom, sub, path, secure, exp, name, val) in rows {
            let sec_str = if secure { "TRUE" } else { "FALSE" };
            out.push_str(&format!("{dom}\t{sub}\t{path}\t{sec_str}\t{exp}\t{name}\t{val}\n"));
        }
        Some(out)
    }
}

use crate::verified_io::write_atomic_0600;

/// RAII temporary snapshot directory ensuring copied browser SQLite files (`cookies.sqlite`,
/// `Cookies`, `-wal`, `-shm`) are always deleted on drop.
struct TempSnapshotDir {
    path: PathBuf,
}

impl TempSnapshotDir {
    fn new(tag: &str) -> Result<Self, String> {
        let base = if scry_core::is_test_env() {
            scry_core::test_temp_root()
        } else {
            std::env::temp_dir()
        };
        let seq = TEMP_SNAPSHOT_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let dir = base.join(format!("scry-cookie-snap-{tag}-{pid}-{seq}"));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create temp snapshot dir {}: {e}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        Ok(Self { path: dir })
    }

    fn copy_sqlite_with_wal(&self, src_db: &Path, dst_name: &str) -> Result<PathBuf, String> {
        let dst_db = self.path.join(dst_name);
        std::fs::copy(src_db, &dst_db).map_err(|e| {
            format!(
                "Failed to snapshot SQLite file {} -> {}: {e}",
                src_db.display(),
                dst_db.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dst_db, std::fs::Permissions::from_mode(0o600));
        }

        if let Some(src_name) = src_db.file_name().and_then(|s| s.to_str()) {
            for suffix in ["-wal", "-shm"] {
                let src_sidecar = src_db.with_file_name(format!("{src_name}{suffix}"));
                if src_sidecar.is_file() {
                    let dst_sidecar = self.path.join(format!("{dst_name}{suffix}"));
                    if std::fs::copy(&src_sidecar, &dst_sidecar).is_ok() {
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            let _ = std::fs::set_permissions(
                                &dst_sidecar,
                                std::fs::Permissions::from_mode(0o600),
                            );
                        }
                    }
                }
            }
        }
        Ok(dst_db)
    }
}

impl Drop for TempSnapshotDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn open_snapshot_connection(snap_db: &Path) -> Result<rusqlite::Connection, String> {
    use rusqlite::OpenFlags;

    let ro_flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if let Ok(conn) = rusqlite::Connection::open_with_flags(snap_db, ro_flags) {
        // Probe schema read to ensure WAL index works in read-only mode; if `-wal` was copied
        // without `-shm`, fallback to opening our private temp snapshot with `PRAGMA query_only = ON`.
        let probe_ok = conn
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
            .is_ok();
        if probe_ok {
            return Ok(conn);
        }
    }

    let rw_snap_flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = rusqlite::Connection::open_with_flags(snap_db, rw_snap_flags)
        .map_err(|e| format!("Failed to open SQLite snapshot {}: {e}", snap_db.display()))?;
    let _ = conn.execute_batch("PRAGMA query_only = ON;");
    Ok(conn)
}

/// Pure cross-platform browser profile root generator for Linux, macOS, and Windows.
pub fn browser_root_candidates_for_os(
    target_os: &str,
    home: Option<&Path>,
    appdata: Option<&Path>,
    local_appdata: Option<&Path>,
) -> Vec<(BrowserKind, PathBuf)> {
    match target_os {
        "macos" => {
            let Some(h) = home else {
                return Vec::new();
            };
            let app_support = h.join("Library/Application Support");
            vec![
                (BrowserKind::Firefox, app_support.join("Firefox")),
                (BrowserKind::Firefox, app_support.join("Firefox/Profiles")),
                (BrowserKind::LibreWolf, app_support.join("LibreWolf")),
                (
                    BrowserKind::LibreWolf,
                    app_support.join("LibreWolf/Profiles"),
                ),
                (BrowserKind::Zen, app_support.join("zen")),
                (BrowserKind::Zen, app_support.join("zen/Profiles")),
                (BrowserKind::Chrome, app_support.join("Google/Chrome")),
                (BrowserKind::Edge, app_support.join("Microsoft Edge")),
                (
                    BrowserKind::Brave,
                    app_support.join("BraveSoftware/Brave-Browser"),
                ),
                (BrowserKind::Chromium, app_support.join("Chromium")),
                (BrowserKind::Vivaldi, app_support.join("Vivaldi")),
                (
                    BrowserKind::Safari,
                    h.join("Library/Containers/com.apple.Safari/Data/Library/Cookies"),
                ),
                (BrowserKind::Safari, h.join("Library/Cookies")),
            ]
        }
        "windows" => {
            let mut out = Vec::new();
            let roaming = appdata
                .map(Path::to_path_buf)
                .or_else(|| home.map(|h| h.join("AppData/Roaming")));
            let local = local_appdata
                .map(Path::to_path_buf)
                .or_else(|| home.map(|h| h.join("AppData/Local")));
            if let Some(roam) = roaming {
                out.push((BrowserKind::Firefox, roam.join("Mozilla/Firefox")));
                out.push((BrowserKind::Firefox, roam.join("Mozilla/Firefox/Profiles")));
                out.push((BrowserKind::LibreWolf, roam.join("librewolf")));
                out.push((BrowserKind::LibreWolf, roam.join("librewolf/Profiles")));
                out.push((BrowserKind::Zen, roam.join("zen")));
                out.push((BrowserKind::Zen, roam.join("zen/Profiles")));
            }
            if let Some(loc) = local {
                out.push((BrowserKind::Chrome, loc.join("Google/Chrome/User Data")));
                out.push((BrowserKind::Edge, loc.join("Microsoft/Edge/User Data")));
                out.push((
                    BrowserKind::Brave,
                    loc.join("BraveSoftware/Brave-Browser/User Data"),
                ));
                out.push((BrowserKind::Chromium, loc.join("Chromium/User Data")));
                out.push((BrowserKind::Vivaldi, loc.join("Vivaldi/User Data")));
            }
            out
        }
        _ => {
            let Some(h) = home else {
                return Vec::new();
            };
            let config_base = appdata
                .map(Path::to_path_buf)
                .unwrap_or_else(|| h.join(".config"));
            vec![
                // Gecko native + Flatpak + Snap
                (BrowserKind::Firefox, h.join(".mozilla/firefox")),
                (
                    BrowserKind::Firefox,
                    h.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
                ),
                (
                    BrowserKind::Firefox,
                    h.join("snap/firefox/common/.mozilla/firefox"),
                ),
                (BrowserKind::LibreWolf, h.join(".librewolf")),
                (
                    BrowserKind::LibreWolf,
                    h.join(".var/app/io.gitlab.librewolf-community/.librewolf"),
                ),
                (BrowserKind::Zen, h.join(".zen")),
                (
                    BrowserKind::Zen,
                    h.join(".var/app/app.zen_browser.zen/.zen"),
                ),
                // Chromium native + Flatpak + Snap
                (BrowserKind::Chrome, config_base.join("google-chrome")),
                (
                    BrowserKind::Chrome,
                    h.join(".var/app/com.google.Chrome/config/google-chrome"),
                ),
                (BrowserKind::Edge, config_base.join("microsoft-edge")),
                (
                    BrowserKind::Edge,
                    h.join(".var/app/com.microsoft.Edge/config/microsoft-edge"),
                ),
                (
                    BrowserKind::Brave,
                    config_base.join("BraveSoftware/Brave-Browser"),
                ),
                (
                    BrowserKind::Brave,
                    h.join(".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser"),
                ),
                (
                    BrowserKind::Brave,
                    h.join("snap/brave/current/.config/BraveSoftware/Brave-Browser"),
                ),
                (BrowserKind::Chromium, config_base.join("chromium")),
                (
                    BrowserKind::Chromium,
                    h.join(".var/app/org.chromium.Chromium/config/chromium"),
                ),
                (
                    BrowserKind::Chromium,
                    h.join("snap/chromium/common/chromium"),
                ),
                (BrowserKind::Vivaldi, config_base.join("vivaldi")),
                (
                    BrowserKind::Vivaldi,
                    h.join(".var/app/com.vivaldi.Vivaldi/config/vivaldi"),
                ),
            ]
        }
    }
}

/// Enumerates detected browser profiles under explicit root/profile directories.
pub fn discover_browser_profiles_in_dirs(dirs: &[PathBuf]) -> Vec<DetectedBrowserProfile> {
    let mut targets = Vec::new();
    for dir in dirs {
        discover_profile_dbs_under(dir, &mut targets);
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for target in targets {
        match target {
            DiscoveredProfileDb::Gecko {
                kind,
                profile_name,
                profile_dir,
                ..
            } => {
                if seen.insert(profile_dir.clone()) {
                    out.push(DetectedBrowserProfile {
                        kind,
                        profile_name,
                        profile_dir,
                    });
                }
            }
            DiscoveredProfileDb::Chromium {
                kind,
                profile_name,
                profile_dir,
                ..
            } => {
                if seen.insert(profile_dir.clone()) {
                    out.push(DetectedBrowserProfile {
                        kind,
                        profile_name,
                        profile_dir,
                    });
                }
            }
            DiscoveredProfileDb::Safari { profile_dir, .. } => {
                if seen.insert(profile_dir.clone()) {
                    out.push(DetectedBrowserProfile {
                        kind: BrowserKind::Safari,
                        profile_name: "Default".to_string(),
                        profile_dir,
                    });
                }
            }
        }
    }
    out
}

/// Enumerates detected local desktop browser profiles on the current machine.
/// Returns an empty list whenever `is_sandboxed` is `true` or inside `TestSandbox` test environments.
pub fn discover_local_browser_profiles(is_sandboxed: bool) -> Vec<DetectedBrowserProfile> {
    if is_sandboxed || scry_core::is_test_env() {
        return Vec::new();
    }
    let roots: Vec<PathBuf> = discover_local_browser_roots(false)
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    discover_browser_profiles_in_dirs(&roots)
}

/// Builds the ordered list of [`CookieImportSourceOption`] choices from detected browser profiles
/// and the user's current [`CookieImportSource`].
pub fn build_cookie_import_source_options(
    detected: &[DetectedBrowserProfile],
    current: &CookieImportSource,
) -> Vec<CookieImportSourceOption> {
    let mut out = vec![CookieImportSourceOption::new(
        CookieImportSource::Auto,
        CookieImportSource::Auto.display_label(),
    )];
    let mut push_unique = |src: CookieImportSource, label: String| {
        if !out.iter().any(|o| o.source == src) {
            out.push(CookieImportSourceOption::new(src, label));
        }
    };

    for &kind in BrowserKind::ALL {
        let profiles: Vec<&DetectedBrowserProfile> =
            detected.iter().filter(|p| p.kind == kind).collect();
        if profiles.is_empty() {
            continue;
        }
        push_unique(
            CookieImportSource::Browser(kind),
            kind.display_name().to_string(),
        );
        if profiles.len() > 1 {
            for prof in profiles {
                let src = CookieImportSource::BrowserProfile {
                    kind,
                    profile: prof.profile_name.clone(),
                };
                let lbl = src.display_label();
                push_unique(src, lbl);
            }
        }
    }

    if *current != CookieImportSource::Auto {
        push_unique(current.clone(), current.display_label());
    }

    out
}

fn select_candidate_profile_dirs(
    is_sandboxed: bool,
    sandbox_dirs: Option<&[PathBuf]>,
    predicate: impl Fn(&DetectedBrowserProfile) -> bool,
) -> Vec<PathBuf> {
    let candidate_profiles = match sandbox_dirs {
        Some(dirs) if !dirs.is_empty() => discover_browser_profiles_in_dirs(dirs),
        _ => discover_local_browser_profiles(is_sandboxed),
    };
    candidate_profiles
        .into_iter()
        .filter(predicate)
        .map(|p| p.profile_dir)
        .collect()
}

/// Imports cookies matching `domain_specs` from `source` (`Auto`, a specific `Browser`,
/// `BrowserProfile`, or `CustomDir`), honoring `sandbox_dirs` when staged in tests.
pub fn import_cookies_from_source(
    source: &CookieImportSource,
    domain_specs: &[CookieDomainSpec],
    is_sandboxed: bool,
    sandbox_dirs: Option<&[PathBuf]>,
) -> BrowserCookieImportReport {
    let suppress_host_secrets = is_sandboxed || scry_core::is_test_env();
    import_cookies_from_source_with_secret_provider(
        source,
        domain_specs,
        is_sandboxed,
        sandbox_dirs,
        move |kind| {
            if suppress_host_secrets {
                Ok(None)
            } else {
                lookup_os_chromium_safe_storage_password(kind)
            }
        },
    )
}

/// Imports cookies matching `domain_specs` from `source` using a customizable Chromium `v11`
/// keyring password lookup callback (invoked for `Auto`, `Browser`, `BrowserProfile`, and `CustomDir`).
pub fn import_cookies_from_source_with_secret_provider<F>(
    source: &CookieImportSource,
    domain_specs: &[CookieDomainSpec],
    is_sandboxed: bool,
    sandbox_dirs: Option<&[PathBuf]>,
    secret_provider: F,
) -> BrowserCookieImportReport
where
    F: FnMut(BrowserKind) -> Result<Option<String>, String>,
{
    match source {
        CookieImportSource::Auto => match sandbox_dirs {
            Some(dirs) if !dirs.is_empty() => {
                import_cookies_from_browser_dirs_with_secret_provider(
                    dirs,
                    domain_specs,
                    secret_provider,
                )
            }
            _ => {
                if is_sandboxed || scry_core::is_test_env() {
                    let mut rep = BrowserCookieImportReport::default();
                    rep.diagnostics.push(
                        "Automatic local browser discovery is disabled in sandboxed profiles."
                            .to_string(),
                    );
                    return rep;
                }
                let roots = discover_local_browser_roots(false);
                if roots.is_empty() {
                    let mut rep = BrowserCookieImportReport::default();
                    rep.diagnostics.push(
                        "No supported local Firefox/LibreWolf/Zen, Chrome/Brave/Chromium/Vivaldi, or Safari profiles found."
                            .to_string(),
                    );
                    return rep;
                }
                let dirs: Vec<PathBuf> = roots.into_iter().map(|(_, p)| p).collect();
                import_cookies_from_browser_dirs_with_secret_provider(
                    &dirs,
                    domain_specs,
                    secret_provider,
                )
            }
        },
        CookieImportSource::CustomDir(dir) => {
            let allow_safari_tcc = std::fs::metadata(dir).err().is_some_and(|e| {
                e.kind() == std::io::ErrorKind::PermissionDenied && is_safari_cookie_path_hint(dir)
            });
            if !dir.exists() && !allow_safari_tcc {
                let mut rep = BrowserCookieImportReport::default();
                rep.diagnostics.push(format!(
                    "Browser profile or directory '{}' does not exist.",
                    dir.display()
                ));
                return rep;
            }
            import_cookies_from_browser_dirs_with_secret_provider(
                std::slice::from_ref(dir),
                domain_specs,
                secret_provider,
            )
        }
        CookieImportSource::Browser(target_kind) => {
            let matched_dirs =
                select_candidate_profile_dirs(is_sandboxed, sandbox_dirs, |p| p.kind == *target_kind);
            if matched_dirs.is_empty() {
                let mut rep = BrowserCookieImportReport::default();
                rep.diagnostics.push(format!(
                    "No {} browser profile found.",
                    target_kind.display_name()
                ));
                return rep;
            }
            import_cookies_from_browser_dirs_with_secret_provider(
                &matched_dirs,
                domain_specs,
                secret_provider,
            )
        }
        CookieImportSource::BrowserProfile { kind, profile } => {
            let matched_dirs = select_candidate_profile_dirs(is_sandboxed, sandbox_dirs, |p| {
                p.kind == *kind && p.matches_profile_query(profile)
            });
            if matched_dirs.is_empty() {
                let mut rep = BrowserCookieImportReport::default();
                rep.diagnostics.push(format!(
                    "No {} profile matching '{}' found.",
                    kind.display_name(),
                    profile
                ));
                return rep;
            }
            import_cookies_from_browser_dirs_with_secret_provider(
                &matched_dirs,
                domain_specs,
                secret_provider,
            )
        }
    }
}

/// Discovers standard local Gecko and Chromium browser roots on the current machine.
/// Returns an empty list whenever `is_sandboxed` is `true` or inside `TestSandbox` test environments.
pub fn discover_local_browser_roots(is_sandboxed: bool) -> Vec<(BrowserKind, PathBuf)> {
    if is_sandboxed || scry_core::is_test_env() {
        return Vec::new();
    }
    let target_os = std::env::consts::OS;
    let home = dirs::home_dir();
    let appdata = if target_os == "windows" {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(dirs::config_dir)
    } else {
        dirs::config_dir()
    };
    let local_appdata = if target_os == "windows" {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(dirs::data_local_dir)
    } else {
        dirs::data_local_dir()
    };

    browser_root_candidates_for_os(
        target_os,
        home.as_deref(),
        appdata.as_deref(),
        local_appdata.as_deref(),
    )
    .into_iter()
    .filter(|(kind, p)| {
        p.is_dir()
            || (*kind == BrowserKind::Safari
                && std::fs::metadata(p)
                    .err()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied))
    })
    .collect()
}

/// Imports cookies matching `domain_specs` from local desktop browsers when `!is_sandboxed`.
pub fn import_from_local_browsers(
    domain_specs: &[CookieDomainSpec],
    is_sandboxed: bool,
) -> BrowserCookieImportReport {
    if is_sandboxed || scry_core::is_test_env() {
        let mut rep = BrowserCookieImportReport::default();
        rep.diagnostics.push(
            "Automatic local browser discovery is disabled in sandboxed profiles.".to_string(),
        );
        return rep;
    }
    let roots = discover_local_browser_roots(false);
    if roots.is_empty() {
        let mut rep = BrowserCookieImportReport::default();
        rep.diagnostics.push(
            "No supported local Firefox/LibreWolf/Zen, Chrome/Brave/Chromium/Vivaldi, or Safari profiles found."
                .to_string(),
        );
        return rep;
    }

    let dirs: Vec<PathBuf> = roots.into_iter().map(|(_, p)| p).collect();
    import_cookies_from_browser_dirs_with_secret_provider(
        &dirs,
        domain_specs,
        lookup_os_chromium_safe_storage_password,
    )
}

/// Imports cookies matching `domain_specs` from explicit browser profile or root directories
/// (safe for `TestSandbox` fixtures as well as `--from-browser <dir>` CLI invocations).
pub fn import_cookies_from_browser_dirs(
    dirs: &[PathBuf],
    domain_specs: &[CookieDomainSpec],
) -> BrowserCookieImportReport {
    let is_test = scry_core::is_test_env();
    import_cookies_from_browser_dirs_with_secret_provider(dirs, domain_specs, move |kind| {
        if is_test {
            Ok(None)
        } else {
            lookup_os_chromium_safe_storage_password(kind)
        }
    })
}

/// Imports cookies matching `domain_specs` from explicit browser directories using a customizable
/// Chromium `v11` keyring password lookup callback.
pub fn import_cookies_from_browser_dirs_with_secret_provider<F>(
    dirs: &[PathBuf],
    domain_specs: &[CookieDomainSpec],
    mut secret_provider: F,
) -> BrowserCookieImportReport
where
    F: FnMut(BrowserKind) -> Result<Option<String>, String>,
{
    let mut report = BrowserCookieImportReport::default();
    if domain_specs.is_empty() || dirs.is_empty() {
        return report;
    }

    let mut discovered_targets: Vec<DiscoveredProfileDb> = Vec::new();
    for dir in dirs {
        discover_profile_dbs_under(dir, &mut discovered_targets);
    }

    let mut secret_cache: HashMap<BrowserKind, Option<String>> = HashMap::new();
    // Deduplicate cookies by `(domain_key, cookie_name)` preferring newest cookie creation/update/access timestamp,
    // breaking exact ties by expiry and pairing each domain's User-Agent with the newest winning cookie.
    let mut merged_entries: BTreeMap<(String, String), (u64, ImportedCookieEntry)> = BTreeMap::new();
    let mut best_domain_ua_ts: HashMap<String, u64> = HashMap::new();

    for target in discovered_targets {
        match target {
            DiscoveredProfileDb::Gecko {
                kind,
                profile_dir,
                cookies_sqlite,
                ..
            } => {
                report.scanned_profiles.push(format!(
                    "{} ({})",
                    kind.display_name(),
                    profile_dir.display()
                ));
                import_gecko_profile(
                    kind,
                    &profile_dir,
                    &cookies_sqlite,
                    domain_specs,
                    &mut merged_entries,
                    &mut best_domain_ua_ts,
                    &mut report,
                );
            }
            DiscoveredProfileDb::Chromium {
                kind,
                browser_root,
                profile_dir,
                cookies_db,
                ..
            } => {
                report.scanned_profiles.push(format!(
                    "{} ({})",
                    kind.display_name(),
                    profile_dir.display()
                ));
                import_chromium_profile(
                    kind,
                    &browser_root,
                    &profile_dir,
                    &cookies_db,
                    domain_specs,
                    cfg!(target_os = "macos"),
                    &mut secret_provider,
                    &mut secret_cache,
                    &mut merged_entries,
                    &mut best_domain_ua_ts,
                    &mut report,
                );
            }
            DiscoveredProfileDb::Safari {
                profile_dir,
                binarycookies_path,
            } => {
                report.scanned_profiles.push(format!(
                    "{} ({})",
                    BrowserKind::Safari.display_name(),
                    profile_dir.display()
                ));
                import_safari_profile(
                    &binarycookies_path,
                    domain_specs,
                    &mut merged_entries,
                    &mut best_domain_ua_ts,
                    &mut report,
                );
            }
        }
    }

    report.batch.entries = merged_entries.into_values().map(|(_, e)| e).collect();
    report.imported_count = report.batch.entries.len();
    report
}

enum DiscoveredProfileDb {
    Gecko {
        kind: BrowserKind,
        profile_name: String,
        profile_dir: PathBuf,
        cookies_sqlite: PathBuf,
    },
    Chromium {
        kind: BrowserKind,
        browser_root: PathBuf,
        profile_name: String,
        profile_dir: PathBuf,
        cookies_db: PathBuf,
    },
    Safari {
        profile_dir: PathBuf,
        binarycookies_path: PathBuf,
    },
}

fn default_gecko_profile_name(profile_dir: &Path) -> String {
    let raw = profile_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("default");
    if let Some((prefix, suffix)) = raw.split_once('.')
        && !prefix.is_empty()
        && !suffix.is_empty()
        && prefix.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return suffix.to_string();
    }
    raw.to_string()
}

fn default_chromium_profile_name(profile_dir: &Path) -> String {
    profile_dir
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Default")
        .to_string()
}

fn infer_gecko_kind(path: &Path) -> BrowserKind {
    for comp in path.components() {
        let seg = comp.as_os_str().to_string_lossy().to_ascii_lowercase();
        if seg.contains("librewolf") {
            return BrowserKind::LibreWolf;
        }
        if seg == "zen" || seg == ".zen" || seg == "app.zen_browser.zen" {
            return BrowserKind::Zen;
        }
    }
    BrowserKind::Firefox
}

fn infer_chromium_kind(path: &Path) -> BrowserKind {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.contains("microsoft-edge")
        || lower.contains("microsoft edge")
        || lower.contains("microsoft/edge")
        || lower.contains("microsoft\\edge")
        || lower.contains("msedge")
    {
        BrowserKind::Edge
    } else if lower.contains("brave") {
        BrowserKind::Brave
    } else if lower.contains("vivaldi") {
        BrowserKind::Vivaldi
    } else if lower.contains("chromium") {
        BrowserKind::Chromium
    } else {
        BrowserKind::Chrome
    }
}

type SandboxTimestampedCookieRow<'a> = (&'a str, &'a str, &'a str, &'a str, i64, bool, i64, i64);

/// Seeds a synthetic Gecko (`Firefox`) profile directory (`compatibility.ini` + `cookies.sqlite`
/// `moz_cookies` rows `(name, value, host, path, expiry_unix, is_secure)`) inside a test sandbox.
pub fn seed_sandbox_gecko_profile(
    profile_dir: &Path,
    firefox_version: &str,
    rows: &[(&str, &str, &str, &str, i64, bool)],
) -> Result<(), String> {
    let expanded: Vec<SandboxTimestampedCookieRow<'_>> = rows
        .iter()
        .map(|&(name, val, host, path, exp, sec)| (name, val, host, path, exp, sec, 0, 0))
        .collect();
    seed_sandbox_gecko_profile_with_timestamps(profile_dir, firefox_version, &expanded)
}

/// Seeds a synthetic Gecko (`Firefox`) profile directory with explicit `(creation_unix_us, last_accessed_unix_us)`
/// microsecond timestamps per cookie row inside a test sandbox.
#[allow(clippy::type_complexity)]
pub fn seed_sandbox_gecko_profile_with_timestamps(
    profile_dir: &Path,
    firefox_version: &str,
    rows: &[(&str, &str, &str, &str, i64, bool, i64, i64)],
) -> Result<(), String> {
    std::fs::create_dir_all(profile_dir)
        .map_err(|e| format!("Failed to create gecko dir {}: {e}", profile_dir.display()))?;
    std::fs::write(
        profile_dir.join("compatibility.ini"),
        format!("[Compatibility]\nLastVersion={firefox_version}\n"),
    )
    .map_err(|e| format!("Failed to write compatibility.ini: {e}"))?;
    let conn = rusqlite::Connection::open(profile_dir.join("cookies.sqlite"))
        .map_err(|e| format!("Failed to open cookies.sqlite: {e}"))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS moz_cookies (
            id INTEGER PRIMARY KEY,
            name TEXT,
            value TEXT,
            host TEXT,
            path TEXT,
            expiry INTEGER,
            isSecure INTEGER,
            creationTime INTEGER DEFAULT 0,
            lastAccessed INTEGER DEFAULT 0
        );",
    )
    .map_err(|e| format!("Failed to create moz_cookies: {e}"))?;
    for &(name, val, host, path, expiry, is_sec, creation_us, last_accessed_us) in rows {
        conn.execute(
            "INSERT INTO moz_cookies (name, value, host, path, expiry, isSecure, creationTime, lastAccessed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                name,
                val,
                host,
                path,
                expiry,
                i64::from(is_sec),
                creation_us,
                last_accessed_us
            ],
        )
        .map_err(|e| format!("Failed to insert moz_cookies row: {e}"))?;
    }
    Ok(())
}

/// Seeds a synthetic Chromium (`Google Chrome` / `Chromium`) browser root (`Last Version` +
/// `Default/Cookies` plaintext rows `(host_key, name, value, path, expiry_unix, is_secure)`) inside a test sandbox.
pub fn seed_sandbox_chromium_profile(
    browser_root: &Path,
    chrome_version: &str,
    rows: &[(&str, &str, &str, &str, i64, bool)],
) -> Result<(), String> {
    let expanded: Vec<SandboxTimestampedCookieRow<'_>> = rows
        .iter()
        .map(|&(host, name, val, path, exp, sec)| (host, name, val, path, exp, sec, 0, 0))
        .collect();
    seed_sandbox_chromium_profile_with_timestamps(browser_root, chrome_version, &expanded)
}

/// Seeds a synthetic Chromium browser root (`Last Version` + `Default/Cookies`) with explicit
/// `(creation_unix_us, last_update_unix_us)` Unix microsecond timestamps converted into WebKit UTC microseconds.
#[allow(clippy::type_complexity)]
pub fn seed_sandbox_chromium_profile_with_timestamps(
    browser_root: &Path,
    chrome_version: &str,
    rows: &[(&str, &str, &str, &str, i64, bool, i64, i64)],
) -> Result<(), String> {
    let default_dir = browser_root.join("Default");
    std::fs::create_dir_all(&default_dir).map_err(|e| {
        format!(
            "Failed to create chromium dir {}: {e}",
            default_dir.display()
        )
    })?;
    std::fs::write(browser_root.join("Last Version"), format!("{chrome_version}\n"))
        .map_err(|e| format!("Failed to write Last Version: {e}"))?;
    let conn = rusqlite::Connection::open(default_dir.join("Cookies"))
        .map_err(|e| format!("Failed to open Cookies DB: {e}"))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);
         INSERT OR REPLACE INTO meta (key, value) VALUES ('version', '20');
         CREATE TABLE IF NOT EXISTS cookies (
             host_key TEXT NOT NULL,
             name TEXT NOT NULL,
             value TEXT NOT NULL,
             encrypted_value BLOB NOT NULL,
             path TEXT NOT NULL,
             expires_utc INTEGER NOT NULL,
             is_secure INTEGER NOT NULL,
             creation_utc INTEGER NOT NULL DEFAULT 0,
             last_access_utc INTEGER NOT NULL DEFAULT 0,
             last_update_utc INTEGER NOT NULL DEFAULT 0
         );",
    )
    .map_err(|e| format!("Failed to create cookies table: {e}"))?;
    let webkit_offset_us = WEBKIT_TO_UNIX_EPOCH_SECS.saturating_mul(1_000_000);
    for &(host_key, name, val, path, expiry_unix, is_sec, creation_unix_us, last_update_unix_us) in rows {
        let expires_utc = if expiry_unix <= 0 {
            0i64
        } else {
            expiry_unix
                .saturating_add(WEBKIT_TO_UNIX_EPOCH_SECS)
                .saturating_mul(1_000_000)
        };
        let creation_utc = if creation_unix_us <= 0 {
            0i64
        } else {
            creation_unix_us.saturating_add(webkit_offset_us)
        };
        let last_update_utc = if last_update_unix_us <= 0 {
            0i64
        } else {
            last_update_unix_us.saturating_add(webkit_offset_us)
        };
        let empty_blob: &[u8] = &[];
        conn.execute(
            "INSERT INTO cookies (host_key, name, value, encrypted_value, path, expires_utc, is_secure, creation_utc, last_access_utc, last_update_utc)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            rusqlite::params![
                host_key,
                name,
                val,
                empty_blob,
                path,
                expires_utc,
                i64::from(is_sec),
                creation_utc,
                last_update_utc,
                last_update_utc
            ],
        )
        .map_err(|e| format!("Failed to insert cookies row: {e}"))?;
    }
    Ok(())
}

/// Returns `true` if `path` is a SQLite database file (by well-known browser cookie filename,
/// `.sqlite`/`.sqlite3`/`.db` extension, or the 16-byte `"SQLite format 3\0"` magic header).
pub fn is_sqlite_cookie_file(path: &Path) -> bool {
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if fname == "cookies.sqlite" || fname == "Cookies" {
        return true;
    }
    if let Some(ext) = path.extension().and_then(|s| s.to_str())
        && matches!(
            ext.to_ascii_lowercase().as_str(),
            "sqlite" | "sqlite3" | "db"
        )
    {
        return true;
    }
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 16];
    std::io::Read::read_exact(&mut f, &mut magic).is_ok() && &magic == b"SQLite format 3\0"
}

/// Imports cookies matching `domain_specs` from a single browser SQLite database file
/// (`cookies.sqlite`, `Cookies`, or `.sqlite`/`.db` file) via a read-only snapshot copy.
pub fn import_cookies_from_sqlite_file(
    path: &Path,
    domain_specs: &[CookieDomainSpec],
) -> BrowserCookieImportReport {
    import_cookies_from_browser_dirs(&[path.to_path_buf()], domain_specs)
}

fn is_safari_cookie_path_hint(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let trimmed = lower.trim_end_matches(['/', '\\']);
    trimmed.contains("com.apple.safari")
        || trimmed.ends_with("library/cookies")
        || trimmed.ends_with(".binarycookies")
}

fn discover_profile_dbs_under(dir: &Path, out: &mut Vec<DiscoveredProfileDb>) {
    match std::fs::metadata(dir) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && is_safari_cookie_path_hint(dir) => {
            let binarycookies_path = if dir
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("binarycookies"))
            {
                dir.to_path_buf()
            } else {
                dir.join("Cookies.binarycookies")
            };
            let profile_dir = binarycookies_path
                .parent()
                .unwrap_or(dir)
                .to_path_buf();
            out.push(DiscoveredProfileDb::Safari {
                profile_dir,
                binarycookies_path,
            });
            return;
        }
        Err(_) => return,
    }

    // Direct SQLite or Safari binarycookies file passed
    if dir.is_file() {
        let fname = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let parent = dir.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        if fname.eq_ignore_ascii_case("Cookies.binarycookies")
            || dir
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("binarycookies"))
        {
            out.push(DiscoveredProfileDb::Safari {
                profile_dir: parent,
                binarycookies_path: dir.to_path_buf(),
            });
            return;
        }
        if fname == "cookies.sqlite" {
            out.push(DiscoveredProfileDb::Gecko {
                kind: infer_gecko_kind(dir),
                profile_name: default_gecko_profile_name(&parent),
                profile_dir: parent,
                cookies_sqlite: dir.to_path_buf(),
            });
        } else if fname == "Cookies" {
            let prof_dir = if parent.file_name().and_then(|s| s.to_str()) == Some("Network") {
                parent
                    .parent()
                    .unwrap_or(parent.as_path())
                    .to_path_buf()
            } else {
                parent
            };
            let root = prof_dir.parent().unwrap_or(prof_dir.as_path()).to_path_buf();
            out.push(DiscoveredProfileDb::Chromium {
                kind: infer_chromium_kind(dir),
                browser_root: root,
                profile_name: default_chromium_profile_name(&prof_dir),
                profile_dir: prof_dir,
                cookies_db: dir.to_path_buf(),
            });
        } else if is_sqlite_cookie_file(dir)
            && let Ok(snap) = TempSnapshotDir::new("probe")
            && let Ok(snap_db) = snap.copy_sqlite_with_wal(dir, "probe.sqlite")
            && let Ok(conn) = open_snapshot_connection(&snap_db)
        {
            let has_gecko = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='moz_cookies'",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0)
                > 0;
            if has_gecko {
                out.push(DiscoveredProfileDb::Gecko {
                    kind: infer_gecko_kind(dir),
                    profile_name: default_gecko_profile_name(&parent),
                    profile_dir: parent,
                    cookies_sqlite: dir.to_path_buf(),
                });
            } else {
                let root = parent.parent().unwrap_or(parent.as_path()).to_path_buf();
                out.push(DiscoveredProfileDb::Chromium {
                    kind: infer_chromium_kind(dir),
                    browser_root: root,
                    profile_name: default_chromium_profile_name(&parent),
                    profile_dir: parent,
                    cookies_db: dir.to_path_buf(),
                });
            }
        }
        return;
    }

    // 0. Direct Safari cookie directory (`<dir>/Cookies.binarycookies`)
    let direct_safari = dir.join("Cookies.binarycookies");
    match std::fs::metadata(&direct_safari) {
        Ok(meta) if meta.is_file() => {
            out.push(DiscoveredProfileDb::Safari {
                profile_dir: dir.to_path_buf(),
                binarycookies_path: direct_safari,
            });
            return;
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::PermissionDenied
                && is_safari_cookie_path_hint(dir) =>
        {
            out.push(DiscoveredProfileDb::Safari {
                profile_dir: dir.to_path_buf(),
                binarycookies_path: direct_safari,
            });
            return;
        }
        _ => {}
    }

    // 1. Direct Gecko profile directory (`<dir>/cookies.sqlite`)
    let direct_gecko = dir.join("cookies.sqlite");
    if direct_gecko.is_file() {
        out.push(DiscoveredProfileDb::Gecko {
            kind: infer_gecko_kind(dir),
            profile_name: default_gecko_profile_name(dir),
            profile_dir: dir.to_path_buf(),
            cookies_sqlite: direct_gecko,
        });
        return;
    }

    // 2. Direct Chromium profile directory (`<dir>/Cookies` or `<dir>/Network/Cookies`)
    for rel in ["Cookies", "Network/Cookies"] {
        let direct_cr = dir.join(rel);
        if direct_cr.is_file() {
            let root = dir.parent().unwrap_or(dir).to_path_buf();
            out.push(DiscoveredProfileDb::Chromium {
                kind: infer_chromium_kind(dir),
                browser_root: root,
                profile_name: default_chromium_profile_name(dir),
                profile_dir: dir.to_path_buf(),
                cookies_db: direct_cr,
            });
            return;
        }
    }

    // 3. Browser root directory: check `profiles.ini` (Gecko) and immediate subdirectories
    let mut seen_profile_dirs: HashSet<PathBuf> = HashSet::new();
    let profiles_ini = dir.join("profiles.ini");
    if profiles_ini.is_file()
        && let Ok(ini_text) = std::fs::read_to_string(&profiles_ini)
    {
        for (prof_name, p) in parse_gecko_profiles_ini_named(dir, &ini_text) {
            let db = p.join("cookies.sqlite");
            if db.is_file() && seen_profile_dirs.insert(p.clone()) {
                let resolved_name =
                    prof_name.unwrap_or_else(|| default_gecko_profile_name(&p));
                out.push(DiscoveredProfileDb::Gecko {
                    kind: infer_gecko_kind(&p),
                    profile_name: resolved_name,
                    profile_dir: p,
                    cookies_sqlite: db,
                });
            }
        }
    }

    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut subdirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    subdirs.sort();

    for sub in subdirs {
        let gecko_db = sub.join("cookies.sqlite");
        if gecko_db.is_file() && seen_profile_dirs.insert(sub.clone()) {
            out.push(DiscoveredProfileDb::Gecko {
                kind: infer_gecko_kind(&sub),
                profile_name: default_gecko_profile_name(&sub),
                profile_dir: sub,
                cookies_sqlite: gecko_db,
            });
            continue;
        }

        let sub_name = sub.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if sub_name == "Default"
            || sub_name.starts_with("Profile ")
            || sub.join("Cookies").is_file()
            || sub.join("Network/Cookies").is_file()
        {
            for rel in ["Cookies", "Network/Cookies"] {
                let cr_db = sub.join(rel);
                if cr_db.is_file() && seen_profile_dirs.insert(sub.clone()) {
                    out.push(DiscoveredProfileDb::Chromium {
                        kind: infer_chromium_kind(dir),
                        browser_root: dir.to_path_buf(),
                        profile_name: default_chromium_profile_name(&sub),
                        profile_dir: sub.clone(),
                        cookies_db: cr_db,
                    });
                    break;
                }
            }
        }
    }
}

fn parse_gecko_profiles_ini_named(root: &Path, ini_text: &str) -> Vec<(Option<String>, PathBuf)> {
    let mut out = Vec::new();
    let mut cur_name: Option<String> = None;
    let mut cur_path: Option<String> = None;
    let mut cur_is_rel = true;

    let flush = |name_opt: Option<String>,
                 path_opt: Option<String>,
                 is_rel: bool,
                 dest: &mut Vec<(Option<String>, PathBuf)>| {
        if let Some(p) = path_opt
            && !p.is_empty()
        {
            let resolved = if is_rel {
                root.join(p)
            } else {
                PathBuf::from(p)
            };
            dest.push((name_opt.filter(|n| !n.is_empty()), resolved));
        }
    };

    for line in ini_text.lines() {
        let l = line.trim();
        if l.starts_with('[') && l.ends_with(']') {
            flush(cur_name.take(), cur_path.take(), cur_is_rel, &mut out);
            cur_is_rel = true;
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("Name") {
                cur_name = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("Path") {
                cur_path = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("IsRelative") {
                cur_is_rel = val != "0";
            }
        }
    }
    flush(cur_name, cur_path, cur_is_rel, &mut out);
    out
}

fn build_sql_host_filter(col_name: &str, domain_specs: &[CookieDomainSpec]) -> (String, Vec<String>) {
    let mut clauses = Vec::new();
    let mut params = Vec::new();
    for spec in domain_specs {
        for dom in spec.all_domains() {
            if dom.is_empty() {
                continue;
            }
            let p_exact_idx = params.len() + 1;
            params.push(dom.clone());
            let p_sub_idx = params.len() + 1;
            params.push(format!("%.{}", dom));
            clauses.push(format!(
                "(LOWER(LTRIM({col_name}, '.')) = ?{p_exact_idx} OR LOWER(LTRIM({col_name}, '.')) LIKE ?{p_sub_idx})"
            ));
        }
    }
    if clauses.is_empty() {
        ("1 = 0".to_string(), params)
    } else {
        (clauses.join(" OR "), params)
    }
}

/// Formats a Gecko (`Firefox`) `User-Agent` matching `target_os` (`"macos"`, `"windows"`, or `"linux"`).
pub fn format_gecko_user_agent_for_os(target_os: &str, major: u32) -> String {
    let os_token = match target_os {
        "macos" => "Macintosh; Intel Mac OS X 10.15",
        "windows" => "Windows NT 10.0; Win64; x64",
        _ => "X11; Linux x86_64",
    };
    format!("Mozilla/5.0 ({os_token}; rv:{major}.0) Gecko/20100101 Firefox/{major}.0")
}

/// Formats a Reduced Chromium (`Chrome`) `User-Agent` matching `target_os` (`"macos"`, `"windows"`, or `"linux"`).
pub fn format_chromium_user_agent_for_os(target_os: &str, major: u32) -> String {
    let os_token = match target_os {
        "macos" => "Macintosh; Intel Mac OS X 10_15_7",
        "windows" => "Windows NT 10.0; Win64; x64",
        _ => "X11; Linux x86_64",
    };
    format!(
        "Mozilla/5.0 ({os_token}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36"
    )
}

pub fn derive_gecko_user_agent_for_os(profile_dir: &Path, target_os: &str) -> Option<String> {
    let compat_path = profile_dir.join("compatibility.ini");
    let text = std::fs::read_to_string(compat_path).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim().eq_ignore_ascii_case("LastVersion")
        {
            let major_str = v.trim().split(['.', '_']).next().unwrap_or("").trim();
            if !major_str.is_empty()
                && major_str.bytes().all(|b| b.is_ascii_digit())
                && let Ok(major) = major_str.parse::<u32>()
                && major > 0
            {
                return Some(format_gecko_user_agent_for_os(target_os, major));
            }
        }
    }
    None
}

fn derive_gecko_user_agent(profile_dir: &Path) -> Option<String> {
    derive_gecko_user_agent_for_os(profile_dir, std::env::consts::OS)
}

pub fn derive_chromium_user_agent_for_os(
    browser_root: &Path,
    profile_dir: &Path,
    target_os: &str,
) -> Option<String> {
    for candidate in [
        browser_root.join("Last Version"),
        profile_dir.join("Last Version"),
    ] {
        if let Ok(text) = std::fs::read_to_string(candidate) {
            let major_str = text.trim().split('.').next().unwrap_or("").trim();
            if !major_str.is_empty()
                && major_str.bytes().all(|b| b.is_ascii_digit())
                && let Ok(major) = major_str.parse::<u32>()
                && major > 0
            {
                return Some(format_chromium_user_agent_for_os(target_os, major));
            }
        }
    }
    None
}

fn derive_chromium_user_agent(browser_root: &Path, profile_dir: &Path) -> Option<String> {
    derive_chromium_user_agent_for_os(browser_root, profile_dir, std::env::consts::OS)
}

fn file_mtime_unix_us(path: &Path) -> u64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

fn normalize_unix_timestamp_us(raw: i64) -> u64 {
    if raw <= 0 {
        0
    } else if raw >= 100_000_000_000_000 {
        raw as u64
    } else if raw >= 100_000_000_000 {
        (raw as u64).saturating_mul(1_000)
    } else {
        (raw as u64).saturating_mul(1_000_000)
    }
}

fn normalize_chromium_timestamp_us(raw_utc: i64) -> u64 {
    let webkit_offset_us = WEBKIT_TO_UNIX_EPOCH_SECS.saturating_mul(1_000_000);
    if raw_utc > webkit_offset_us {
        (raw_utc - webkit_offset_us) as u64
    } else {
        normalize_unix_timestamp_us(raw_utc)
    }
}

fn table_has_column(conn: &rusqlite::Connection, table: &str, col_name: &str) -> bool {
    let sql = format!("PRAGMA table_info({table})");
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return false;
    };
    let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(1)) else {
        return false;
    };
    rows.flatten()
        .any(|name| name.eq_ignore_ascii_case(col_name))
}

fn record_domain_ua_if_fresher(
    report: &mut BrowserCookieImportReport,
    best_domain_ua_ts: &mut HashMap<String, u64>,
    domain_key: &str,
    cand_ts_us: u64,
    ua: &str,
) {
    let prev_ts = best_domain_ua_ts.get(domain_key).copied().unwrap_or(0);
    if !report.batch.user_agents.contains_key(domain_key) || cand_ts_us >= prev_ts {
        best_domain_ua_ts.insert(domain_key.to_string(), cand_ts_us);
        report
            .batch
            .user_agents
            .insert(domain_key.to_string(), ua.to_string());
        if !report
            .batch
            .verified_ua_domains
            .iter()
            .any(|d| d == domain_key)
        {
            report
                .batch
                .verified_ua_domains
                .push(domain_key.to_string());
        }
    }
}

fn import_gecko_profile(
    kind: BrowserKind,
    profile_dir: &Path,
    cookies_sqlite: &Path,
    domain_specs: &[CookieDomainSpec],
    merged_entries: &mut BTreeMap<(String, String), (u64, ImportedCookieEntry)>,
    best_domain_ua_ts: &mut HashMap<String, u64>,
    report: &mut BrowserCookieImportReport,
) {
    let db_mtime_us = file_mtime_unix_us(cookies_sqlite);
    let snap = match TempSnapshotDir::new("gecko") {
        Ok(s) => s,
        Err(e) => {
            report.push_diagnostic_unique(e);
            return;
        }
    };
    let snap_db = match snap.copy_sqlite_with_wal(cookies_sqlite, "cookies.sqlite") {
        Ok(p) => p,
        Err(e) => {
            report.push_diagnostic_unique(e);
            return;
        }
    };
    let conn = match open_snapshot_connection(&snap_db) {
        Ok(c) => c,
        Err(e) => {
            report.push_diagnostic_unique(format!("{}: {e}", kind.display_name()));
            return;
        }
    };

    let has_creation = table_has_column(&conn, "moz_cookies", "creationTime");
    let has_last_accessed = table_has_column(&conn, "moz_cookies", "lastAccessed");
    let has_update = table_has_column(&conn, "moz_cookies", "updateTime");
    let c_expr = if has_creation { "COALESCE(creationTime, 0)" } else { "0" };
    let a_expr = if has_last_accessed { "COALESCE(lastAccessed, 0)" } else { "0" };
    let u_expr = if has_update { "COALESCE(updateTime, 0)" } else { "0" };

    let (where_sql, sql_params) = build_sql_host_filter("host", domain_specs);
    let query = format!(
        "SELECT name, value, host, path, expiry, isSecure, {c_expr}, {a_expr}, {u_expr} FROM moz_cookies WHERE {where_sql}"
    );
    let mut stmt = match conn.prepare(&query) {
        Ok(s) => s,
        Err(e) => {
            report.push_diagnostic_unique(format!(
                "{} query failed on {}: {e}",
                kind.display_name(),
                profile_dir.display()
            ));
            return;
        }
    };

    let derived_ua = derive_gecko_user_agent(profile_dir);
    let rows_res = stmt.query_map(rusqlite::params_from_iter(sql_params.iter()), |row| {
        Ok((
            row.get::<_, String>(0).unwrap_or_default(),
            row.get::<_, String>(1).unwrap_or_default(),
            row.get::<_, String>(2).unwrap_or_default(),
            row.get::<_, String>(3).unwrap_or_else(|_| "/".to_string()),
            row.get::<_, i64>(4).unwrap_or(0),
            row.get::<_, i64>(5).unwrap_or(0),
            row.get::<_, i64>(6).unwrap_or(0),
            row.get::<_, i64>(7).unwrap_or(0),
            row.get::<_, i64>(8).unwrap_or(0),
        ))
    });

    let Ok(rows) = rows_res else {
        return;
    };

    for (name, value, raw_host, raw_path, expiry_raw, is_sec, c_raw, a_raw, u_raw) in rows.flatten()
    {
        let clean_name = name.trim();
        let clean_val = value.trim();
        if clean_name.is_empty() || clean_val.is_empty() {
            continue;
        }
        let mut norm_dom = normalize_cookie_domain(&raw_host);
        if norm_dom.is_empty() {
            continue;
        }
        let Some(matched_spec) = domain_specs.iter().find(|s| s.matches_host(&norm_dom)) else {
            continue;
        };
        if !matched_spec.allows_cookie_name(clean_name) {
            continue;
        }
        let mut host_only = !raw_host.trim().starts_with('.');
        let mut path = if raw_path.starts_with('/') {
            raw_path
        } else {
            "/".to_string()
        };
        if matched_spec.consolidate_to_primary_domain {
            norm_dom = normalize_cookie_domain(&matched_spec.primary_domain);
            host_only = false;
            path = "/".to_string();
        }
        let expires_at = if expiry_raw <= 0 {
            None
        } else if expiry_raw > 100_000_000_000 {
            // Firefox 128+ millisecond schema support alongside Unix seconds
            Some((expiry_raw / 1_000) as u64)
        } else {
            Some(expiry_raw as u64)
        };
        let row_ts_us = normalize_unix_timestamp_us(c_raw)
            .max(normalize_unix_timestamp_us(a_raw))
            .max(normalize_unix_timestamp_us(u_raw));
        let freshness_ts_us = if row_ts_us > 0 { row_ts_us } else { db_mtime_us };
        let domain_key = resolve_domain_key(&norm_dom, domain_specs);
        let class = CookieClass::classify_default(clean_name, &domain_key, domain_specs);

        if let Some(ref ua) = derived_ua {
            record_domain_ua_if_fresher(
                report,
                best_domain_ua_ts,
                &domain_key,
                freshness_ts_us,
                ua,
            );
        }

        insert_fresher_entry(
            merged_entries,
            freshness_ts_us,
            ImportedCookieEntry {
                domain_key,
                cookie: StoredCookie {
                    name: clean_name.to_string(),
                    value: clean_val.to_string(),
                    domain: norm_dom,
                    host_only,
                    path,
                    secure: is_sec != 0,
                    expires_at,
                    class,
                    class_overridden: false,
                },
            },
        );
    }

    import_gecko_sessionstore_cookies(
        profile_dir,
        domain_specs,
        derived_ua.as_deref(),
        merged_entries,
        best_domain_ua_ts,
        report,
    );
}

fn decompress_mozlz4_sessionstore(data: &[u8]) -> Option<Vec<u8>> {
    const MAGIC: &[u8; 8] = b"mozLz40\0";
    const MAX_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
    if data.len() < 12 || &data[..8] != MAGIC {
        return None;
    }
    let expected_len = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
    if expected_len > MAX_UNCOMPRESSED_BYTES {
        return None;
    }
    let src = &data[12..];
    let mut out = Vec::with_capacity(expected_len.min(4 * 1024 * 1024));
    let mut i = 0usize;
    while i < src.len() {
        let token = src[i];
        i += 1;
        let mut lit_len = usize::from(token >> 4);
        if lit_len == 15 {
            loop {
                let b = *src.get(i)?;
                i += 1;
                lit_len = lit_len.checked_add(usize::from(b))?;
                if b != 255 {
                    break;
                }
            }
        }
        let lit_end = i.checked_add(lit_len)?;
        let lit_slice = src.get(i..lit_end)?;
        if out.len().saturating_add(lit_slice.len()) > MAX_UNCOMPRESSED_BYTES {
            return None;
        }
        out.extend_from_slice(lit_slice);
        i = lit_end;
        if i >= src.len() {
            break;
        }
        let lo = *src.get(i)? as usize;
        let hi = *src.get(i.checked_add(1)?)? as usize;
        i += 2;
        let offset = lo | (hi << 8);
        if offset == 0 || offset > out.len() {
            return None;
        }
        let mut match_len = usize::from(token & 0x0f).checked_add(4)?;
        if (token & 0x0f) == 15 {
            loop {
                let b = *src.get(i)?;
                i += 1;
                match_len = match_len.checked_add(usize::from(b))?;
                if b != 255 {
                    break;
                }
            }
        }
        if out.len().saturating_add(match_len) > MAX_UNCOMPRESSED_BYTES {
            return None;
        }
        let start = out.len() - offset;
        for j in 0..match_len {
            let byte = *out.get(start + j)?;
            out.push(byte);
        }
    }
    (out.len() == expected_len).then_some(out)
}

fn import_gecko_sessionstore_cookies(
    profile_dir: &Path,
    domain_specs: &[CookieDomainSpec],
    derived_ua: Option<&str>,
    merged_entries: &mut BTreeMap<(String, String), (u64, ImportedCookieEntry)>,
    best_domain_ua_ts: &mut HashMap<String, u64>,
    report: &mut BrowserCookieImportReport,
) {
    for rel in [
        "sessionstore-backups/recovery.jsonlz4",
        "sessionstore.jsonlz4",
    ] {
        let path = profile_dir.join(rel);
        let file_ts_us = file_mtime_unix_us(&path);
        let Ok(compressed) = std::fs::read(&path) else {
            continue;
        };
        let Some(raw) = decompress_mozlz4_sessionstore(&compressed) else {
            continue;
        };
        let Ok(val) = serde_json::from_slice::<serde_json::Value>(&raw) else {
            continue;
        };
        let Some(arr) = val.get("cookies").and_then(serde_json::Value::as_array) else {
            continue;
        };
        for item in arr {
            let Some(name) = item.get("name").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let Some(value) = item.get("value").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let Some(raw_host) = item.get("host").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let clean_name = name.trim();
            let clean_val = value.trim();
            if clean_name.is_empty() || clean_val.is_empty() {
                continue;
            }
            let mut norm_dom = normalize_cookie_domain(raw_host);
            if norm_dom.is_empty() {
                continue;
            }
            let Some(matched_spec) = domain_specs.iter().find(|s| s.matches_host(&norm_dom)) else {
                continue;
            };
            if !matched_spec.allows_cookie_name(clean_name) {
                continue;
            }
            let mut host_only = !raw_host.trim().starts_with('.');
            let mut cookie_path = item
                .get("path")
                .and_then(serde_json::Value::as_str)
                .filter(|p| p.starts_with('/'))
                .unwrap_or("/")
                .to_string();
            if matched_spec.consolidate_to_primary_domain {
                norm_dom = normalize_cookie_domain(&matched_spec.primary_domain);
                host_only = false;
                cookie_path = "/".to_string();
            }
            let secure = item
                .get("secure")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true);
            let domain_key = resolve_domain_key(&norm_dom, domain_specs);
            let class = CookieClass::classify_default(clean_name, &domain_key, domain_specs);
            if let Some(ua) = derived_ua {
                record_domain_ua_if_fresher(report, best_domain_ua_ts, &domain_key, file_ts_us, ua);
            }
            insert_fresher_entry(
                merged_entries,
                file_ts_us,
                ImportedCookieEntry {
                    domain_key,
                    cookie: StoredCookie {
                        name: clean_name.to_string(),
                        value: clean_val.to_string(),
                        domain: norm_dom,
                        host_only,
                        path: cookie_path,
                        secure,
                        expires_at: None,
                        class,
                        class_overridden: false,
                    },
                },
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn import_chromium_profile<F>(
    kind: BrowserKind,
    browser_root: &Path,
    profile_dir: &Path,
    cookies_db: &Path,
    domain_specs: &[CookieDomainSpec],
    macos_v10_keychain: bool,
    secret_provider: &mut F,
    secret_cache: &mut HashMap<BrowserKind, Option<String>>,
    merged_entries: &mut BTreeMap<(String, String), (u64, ImportedCookieEntry)>,
    best_domain_ua_ts: &mut HashMap<String, u64>,
    report: &mut BrowserCookieImportReport,
) where
    F: FnMut(BrowserKind) -> Result<Option<String>, String>,
{
    let db_mtime_us = file_mtime_unix_us(cookies_db);
    let snap = match TempSnapshotDir::new("chromium") {
        Ok(s) => s,
        Err(e) => {
            report.push_diagnostic_unique(e);
            return;
        }
    };
    let snap_db = match snap.copy_sqlite_with_wal(cookies_db, "Cookies") {
        Ok(p) => p,
        Err(e) => {
            report.push_diagnostic_unique(e);
            return;
        }
    };
    let conn = match open_snapshot_connection(&snap_db) {
        Ok(c) => c,
        Err(e) => {
            report.push_diagnostic_unique(format!("{}: {e}", kind.display_name()));
            return;
        }
    };

    let db_version = read_chromium_meta_version(&conn);
    #[cfg(target_os = "windows")]
    let mut windows_dpapi_key: Option<Option<[u8; 32]>> = None;
    let has_creation = table_has_column(&conn, "cookies", "creation_utc");
    let has_last_access = table_has_column(&conn, "cookies", "last_access_utc");
    let has_last_update = table_has_column(&conn, "cookies", "last_update_utc");
    let c_expr = if has_creation { "COALESCE(creation_utc, 0)" } else { "0" };
    let a_expr = if has_last_access { "COALESCE(last_access_utc, 0)" } else { "0" };
    let u_expr = if has_last_update { "COALESCE(last_update_utc, 0)" } else { "0" };

    let (where_sql, sql_params) = build_sql_host_filter("host_key", domain_specs);
    let query = format!(
        "SELECT host_key, name, value, encrypted_value, path, expires_utc, is_secure, {c_expr}, {a_expr}, {u_expr} FROM cookies WHERE {where_sql}"
    );
    let mut stmt = match conn.prepare(&query) {
        Ok(s) => s,
        Err(e) => {
            report.push_diagnostic_unique(format!(
                "{} query failed on {}: {e}",
                kind.display_name(),
                profile_dir.display()
            ));
            return;
        }
    };

    let derived_ua = derive_chromium_user_agent(browser_root, profile_dir);
    let rows_res = stmt.query_map(rusqlite::params_from_iter(sql_params.iter()), |row| {
        Ok((
            row.get::<_, String>(0).unwrap_or_default(),
            row.get::<_, String>(1).unwrap_or_default(),
            row.get::<_, String>(2).unwrap_or_default(),
            row.get::<_, Vec<u8>>(3).unwrap_or_default(),
            row.get::<_, String>(4).unwrap_or_else(|_| "/".to_string()),
            row.get::<_, i64>(5).unwrap_or(0),
            row.get::<_, i64>(6).unwrap_or(0),
            row.get::<_, i64>(7).unwrap_or(0),
            row.get::<_, i64>(8).unwrap_or(0),
            row.get::<_, i64>(9).unwrap_or(0),
        ))
    });

    let Ok(rows) = rows_res else {
        return;
    };

    for (raw_host, name, plain_val, enc_val, raw_path, expires_utc, is_sec, c_utc, a_utc, u_utc) in
        rows.flatten()
    {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            continue;
        }
        let mut norm_dom = normalize_cookie_domain(&raw_host);
        if norm_dom.is_empty() {
            continue;
        }
        let Some(matched_spec) = domain_specs.iter().find(|s| s.matches_host(&norm_dom)) else {
            continue;
        };
        if !matched_spec.allows_cookie_name(clean_name) {
            continue;
        }

        let resolved_val = if !plain_val.is_empty() && enc_val.is_empty() {
            plain_val
        } else if let Some(ciphertext) = enc_val.strip_prefix(b"v10") {
            #[cfg(target_os = "windows")]
            let win_key_opt = *windows_dpapi_key.get_or_insert_with(|| {
                match load_windows_chromium_dpapi_key(cookies_db) {
                    Ok(k) => k,
                    Err(err) => {
                        report.push_diagnostic_unique(format!(
                            "{} Windows DPAPI Local State key unavailable ({err}); import via Copy as cURL or Cookie-Editor.",
                            kind.display_name()
                        ));
                        None
                    }
                }
            });
            #[cfg(target_os = "windows")]
            if let Some(ref win_key) = win_key_opt {
                match decrypt_chromium_aes_gcm(win_key, ciphertext, db_version >= 24) {
                    Ok(v) => v,
                    Err(err) => {
                        report.push_diagnostic_unique(format!(
                            "{} Windows v10 AES-GCM decryption failed for {}: {err}",
                            kind.display_name(),
                            clean_name
                        ));
                        continue;
                    }
                }
            } else {
                report.push_diagnostic_unique(format!(
                    "{} Windows Local State DPAPI key unavailable; import via Copy as cURL or Cookie-Editor.",
                    kind.display_name()
                ));
                continue;
            }
            #[cfg(not(target_os = "windows"))]
            if macos_v10_keychain {
                let secret_opt = if let Some(cached) = secret_cache.get(&kind) {
                    cached.clone()
                } else {
                    let fetched = match secret_provider(kind) {
                        Ok(opt) => opt.filter(|s| !s.is_empty()),
                        Err(err) => {
                            report.push_diagnostic_unique(format!(
                                "{} macOS Keychain lookup failed ({err}); unlock Keychain or import via Copy as cURL / Cookie-Editor.",
                                kind.display_name()
                            ));
                            None
                        }
                    };
                    secret_cache.insert(kind, fetched.clone());
                    fetched
                };
                if let Some(secret) = secret_opt {
                    match decrypt_chromium_aes_cbc(
                        secret.as_bytes(),
                        ciphertext,
                        1003,
                        db_version >= 24,
                    ) {
                        Ok(v) => v,
                        Err(err) => {
                            report.push_diagnostic_unique(format!(
                                "{} macOS v10 cookie decryption failed for {}: {err}",
                                kind.display_name(),
                                clean_name
                            ));
                            continue;
                        }
                    }
                } else {
                    // Fallback for Chromium launched with `--use-mock-keychain` (`"peanuts"`, 1003 iterations)
                    match decrypt_chromium_aes_cbc(
                        b"peanuts",
                        ciphertext,
                        1003,
                        db_version >= 24,
                    ) {
                        Ok(v) => v,
                        Err(_) => {
                            report.push_diagnostic_unique(format!(
                                "{} macOS Keychain Safe Storage secret unavailable; allow Keychain access or import via Copy as cURL / Cookie-Editor.",
                                kind.display_name()
                            ));
                            continue;
                        }
                    }
                }
            } else {
                match decrypt_chromium_aes_cbc(b"peanuts", ciphertext, 1, db_version >= 24) {
                    Ok(v) => v,
                    Err(err) => {
                        report.push_diagnostic_unique(format!(
                            "{} v10 cookie decryption failed for {}: {err}",
                            kind.display_name(),
                            clean_name
                        ));
                        continue;
                    }
                }
            }
        } else if let Some(ciphertext) = enc_val.strip_prefix(b"v11") {
            #[cfg(target_os = "windows")]
            {
                let win_key_opt = *windows_dpapi_key.get_or_insert_with(|| {
                    match load_windows_chromium_dpapi_key(cookies_db) {
                        Ok(k) => k,
                        Err(err) => {
                            report.push_diagnostic_unique(format!(
                                "{} Windows DPAPI Local State key unavailable ({err}); import via Copy as cURL or Cookie-Editor.",
                                kind.display_name()
                            ));
                            None
                        }
                    }
                });
                if let Some(ref win_key) = win_key_opt {
                    match decrypt_chromium_aes_gcm(win_key, ciphertext, db_version >= 24) {
                        Ok(v) => v,
                        Err(err) => {
                            report.push_diagnostic_unique(format!(
                                "{} Windows v11 AES-GCM decryption failed for {}: {err}",
                                kind.display_name(),
                                clean_name
                            ));
                            continue;
                        }
                    }
                } else {
                    report.push_diagnostic_unique(format!(
                        "{} Windows Local State DPAPI key unavailable; import via Copy as cURL or Cookie-Editor.",
                        kind.display_name()
                    ));
                    continue;
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                let secret_opt = if let Some(cached) = secret_cache.get(&kind) {
                    cached.clone()
                } else {
                    let fetched = match secret_provider(kind) {
                        Ok(opt) => opt.filter(|s| !s.is_empty()),
                        Err(err) => {
                            report.push_diagnostic_unique(format!(
                                "{} v11 keyring lookup failed ({err}); unlock keyring or import via Copy as cURL / Cookie-Editor.",
                                kind.display_name()
                            ));
                            None
                        }
                    };
                    secret_cache.insert(kind, fetched.clone());
                    fetched
                };

                let Some(secret) = secret_opt else {
                    report.push_diagnostic_unique(format!(
                        "{} v11 Safe Storage secret unavailable; unlock desktop keyring or import via Copy as cURL / Cookie-Editor.",
                        kind.display_name()
                    ));
                    continue;
                };

                match decrypt_chromium_aes_cbc(secret.as_bytes(), ciphertext, 1, db_version >= 24) {
                    Ok(v) => v,
                    Err(err) => {
                        report.push_diagnostic_unique(format!(
                            "{} v11 cookie decryption failed ({err}); import via Copy as cURL or Cookie-Editor.",
                            kind.display_name()
                        ));
                        continue;
                    }
                }
            }
        } else if enc_val.starts_with(b"v20") {
            report.push_diagnostic_unique(format!(
                "{} uses Chrome 127+ App-Bound Encryption (v20) which cannot be read externally without process injection. Use Firefox / LibreWolf / Zen, or click Paste Cookies (DevTools → Copy as cURL).",
                kind.display_name()
            ));
            continue;
        } else if enc_val.is_empty() {
            plain_val
        } else {
            let prefix_disp = String::from_utf8_lossy(&enc_val[..enc_val.len().min(3)]);
            report.push_diagnostic_unique(format!(
                "{} cookie encryption '{}' is not supported directly; import via Copy as cURL or Cookie-Editor.",
                kind.display_name(),
                prefix_disp
            ));
            continue;
        };

        if resolved_val.trim().is_empty() {
            continue;
        }

        let expires_at = if expires_utc <= 0 {
            None
        } else {
            let unix_secs = (expires_utc / 1_000_000) - WEBKIT_TO_UNIX_EPOCH_SECS;
            if unix_secs <= 0 {
                Some(0)
            } else {
                Some(unix_secs as u64)
            }
        };

        let mut host_only = !raw_host.trim().starts_with('.');
        let mut path = if raw_path.starts_with('/') {
            raw_path
        } else {
            "/".to_string()
        };
        if matched_spec.consolidate_to_primary_domain {
            norm_dom = normalize_cookie_domain(&matched_spec.primary_domain);
            host_only = false;
            path = "/".to_string();
        }
        let row_ts_us = normalize_chromium_timestamp_us(u_utc)
            .max(normalize_chromium_timestamp_us(c_utc))
            .max(normalize_chromium_timestamp_us(a_utc));
        let freshness_ts_us = if row_ts_us > 0 { row_ts_us } else { db_mtime_us };
        let domain_key = resolve_domain_key(&norm_dom, domain_specs);
        let class = CookieClass::classify_default(clean_name, &domain_key, domain_specs);

        if let Some(ref ua) = derived_ua {
            record_domain_ua_if_fresher(
                report,
                best_domain_ua_ts,
                &domain_key,
                freshness_ts_us,
                ua,
            );
        }

        insert_fresher_entry(
            merged_entries,
            freshness_ts_us,
            ImportedCookieEntry {
                domain_key,
                cookie: StoredCookie {
                    name: clean_name.to_string(),
                    value: resolved_val,
                    domain: norm_dom,
                    host_only,
                    path,
                    secure: is_sec != 0,
                    expires_at,
                    class,
                    class_overridden: false,
                },
            },
        );
    }
}

fn insert_fresher_entry(
    merged: &mut BTreeMap<(String, String), (u64, ImportedCookieEntry)>,
    cand_ts_us: u64,
    candidate: ImportedCookieEntry,
) {
    let key = (candidate.domain_key.clone(), candidate.cookie.name.clone());
    if let Some((existing_ts_us, existing)) = merged.get(&key) {
        if *existing_ts_us > cand_ts_us {
            return;
        }
        if *existing_ts_us == cand_ts_us {
            let existing_exp = existing.cookie.expires_at.unwrap_or(u64::MAX);
            let cand_exp = candidate.cookie.expires_at.unwrap_or(u64::MAX);
            if existing_exp > cand_exp {
                return;
            }
        }
    }
    merged.insert(key, (cand_ts_us, candidate));
}

fn read_chromium_meta_version(conn: &rusqlite::Connection) -> i64 {
    conn.query_row(
        "SELECT value FROM meta WHERE key = 'version'",
        [],
        |row| {
            let val: rusqlite::types::Value = row.get(0)?;
            let parsed = match val {
                rusqlite::types::Value::Integer(n) => n,
                rusqlite::types::Value::Text(s) => s.trim().parse::<i64>().unwrap_or(0),
                _ => 0,
            };
            Ok(parsed)
        },
    )
    .unwrap_or(0)
}

/// Parses a single RFC 6265 `Set-Cookie` response header using the `cookie` crate into
/// a toolkit/dependency-free [`ParsedSetCookie`] DTO for [`CookieStore`].
fn parse_set_cookie_with_crate(raw: &str) -> Option<ParsedSetCookie> {
    let parsed = cookie::Cookie::parse(raw).ok()?;
    let name = parsed.name().trim();
    if name.is_empty() {
        return None;
    }
    let expires_unix = parsed.expires().and_then(|exp| match exp {
        cookie::Expiration::DateTime(dt) => {
            let ts = dt.unix_timestamp();
            Some(if ts <= 0 { 0 } else { ts as u64 })
        }
        cookie::Expiration::Session => None,
    });
    Some(ParsedSetCookie {
        name: name.to_string(),
        value: parsed.value().trim().to_string(),
        domain: parsed.domain().map(str::to_string),
        path: parsed.path().map(str::to_string),
        secure: parsed.secure().unwrap_or(false),
        max_age: parsed.max_age().map(|d| d.whole_seconds()),
        expires_unix,
    })
}

/// Decrypts Chromium `v10` / `v11` AES-128-CBC ciphertext (`PBKDF2-HMAC-SHA1(password, "saltysalt", iterations, 16)`,
/// `IV = [0x20; 16]`, PKCS#7 padding; `iterations = 1` on Linux, `iterations = 1003` on macOS),
/// stripping the leading 32-byte SHA-256 host digest when `strip_v24_digest` is `true`.
fn decrypt_chromium_aes_cbc(
    password: &[u8],
    ciphertext: &[u8],
    iterations: u32,
    strip_v24_digest: bool,
) -> Result<String, String> {
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(16) {
        return Err("invalid AES-128-CBC ciphertext block length".to_string());
    }
    let mut key = [0u8; 16];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password, b"saltysalt", iterations.max(1), &mut key);
    let iv = [0x20u8; 16];
    let decryptor = cbc::Decryptor::<aes::Aes128>::new_from_slices(&key, &iv)
        .map_err(|_| "invalid AES-128-CBC key/IV length".to_string())?;
    let mut buf = ciphertext.to_vec();
    let plaintext = decryptor
        .decrypt_padded::<Pkcs7>(&mut buf)
        .map_err(|_| "invalid PKCS#7 padding".to_string())?;

    let value_slice = if strip_v24_digest && plaintext.len() >= 32 {
        &plaintext[32..]
    } else {
        plaintext
    };

    std::str::from_utf8(value_slice)
        .map(str::to_string)
        .map_err(|_| "decrypted cookie value is not valid UTF-8".to_string())
}

/// Decrypts Windows Chromium `v10` / `v11` AES-256-GCM ciphertext (`12-byte nonce || ciphertext || 16-byte tag`),
/// stripping the leading 32-byte SHA-256 host digest when `strip_v24_digest` is `true`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn decrypt_chromium_aes_gcm(
    key: &[u8; 32],
    payload: &[u8],
    strip_v24_digest: bool,
) -> Result<String, String> {
    if payload.len() < 12 + 16 {
        return Err("AES-256-GCM payload shorter than nonce + tag".to_string());
    }
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| "invalid AES-256-GCM key length".to_string())?;
    let nonce = Nonce::try_from(&payload[..12])
        .map_err(|_| "invalid AES-256-GCM nonce length".to_string())?;
    let plaintext = cipher
        .decrypt(&nonce, &payload[12..])
        .map_err(|_| "AES-256-GCM authentication failed".to_string())?;
    let value_slice = if strip_v24_digest && plaintext.len() >= 32 {
        &plaintext[32..]
    } else {
        &plaintext[..]
    };
    std::str::from_utf8(value_slice)
        .map(str::to_string)
        .map_err(|_| "decrypted cookie value is not valid UTF-8".to_string())
}

/// Extracts and DPAPI-decrypts `os_crypt.encrypted_key` from Chromium's `Local State` JSON on Windows.
#[cfg(target_os = "windows")]
fn load_windows_chromium_dpapi_key(cookies_db: &Path) -> Result<Option<[u8; 32]>, String> {
    use base64::Engine as _;
    let mut cur = cookies_db.parent();
    let mut local_state_path = None;
    for _ in 0..4 {
        let Some(dir) = cur else { break };
        let cand = dir.join("Local State");
        if cand.is_file() {
            local_state_path = Some(cand);
            break;
        }
        cur = dir.parent();
    }
    let Some(path) = local_state_path else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("read Local State: {e}"))?;
    let val: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("parse Local State JSON: {e}"))?;
    let Some(enc_b64) = val
        .get("os_crypt")
        .and_then(|o| o.get("encrypted_key"))
        .and_then(|v| v.as_str())
    else {
        return Ok(None);
    };
    let raw = base64::engine::general_purpose::STANDARD
        .decode(enc_b64.trim())
        .map_err(|e| format!("decode os_crypt.encrypted_key: {e}"))?;
    let Some(dpapi_blob) = raw.strip_prefix(b"DPAPI") else {
        return Err("os_crypt.encrypted_key missing DPAPI prefix".to_string());
    };
    let decrypted = windows_dpapi_unprotect(dpapi_blob)?;
    let key: [u8; 32] = decrypted
        .try_into()
        .map_err(|_| "DPAPI-unprotected key is not 32 bytes".to_string())?;
    Ok(Some(key))
}

#[cfg(target_os = "windows")]
fn windows_dpapi_unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptUnprotectData};

    let Ok(cb_data) = u32::try_from(blob.len()) else {
        return Err("DPAPI blob exceeds u32 length".to_string());
    };
    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: cb_data,
        pbData: blob.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: `in_blob` points to valid `blob` bytes for the duration of `CryptUnprotectData`,
    // and `out_blob.pbData` is freed with `LocalFree` immediately after copying.
    let ok = unsafe {
        CryptUnprotectData(
            &mut in_blob,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
            &mut out_blob,
        )
    };
    if ok == 0 {
        return Err("CryptUnprotectData failed".to_string());
    }
    let out = if out_blob.pbData.is_null() || out_blob.cbData == 0 {
        Vec::new()
    } else {
        // SAFETY: `CryptUnprotectData` succeeded and allocated `cbData` bytes at `pbData`.
        let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
        let v = slice.to_vec();
        // SAFETY: `pbData` was allocated by `CryptUnprotectData` and must be freed via `LocalFree`.
        unsafe {
            LocalFree(out_blob.pbData as *mut core::ffi::c_void);
        }
        v
    };
    Ok(out)
}

fn lookup_os_chromium_safe_storage_password(kind: BrowserKind) -> Result<Option<String>, String> {
    #[cfg(target_os = "linux")]
    {
        let apps = kind.secret_tool_applications();
        if apps.is_empty() {
            return Ok(None);
        }
        let mut last_err: Option<String> = None;
        for &app_name in apps {
            match std::process::Command::new("secret-tool")
                .args(["lookup", "application", app_name])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .output()
            {
                Ok(output) if output.status.success() => {
                    let secret = String::from_utf8_lossy(&output.stdout)
                        .trim_end_matches(['\r', '\n'])
                        .to_string();
                    if !secret.is_empty() {
                        return Ok(Some(secret));
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    last_err = Some(format!("secret-tool unavailable: {e}"));
                    break;
                }
            }
        }
        // Fallback for KDE Plasma / KWallet desktops when `secret-tool` is unavailable or empty.
        if let Some((service, _)) = kind.macos_keychain_service_and_account()
            && let Ok(output) = std::process::Command::new("kwallet-query")
                .args(["-f", "Chrome Keys", "-r", service, "kdewallet"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .output()
            && output.status.success()
        {
            let secret = String::from_utf8_lossy(&output.stdout)
                .trim_end_matches(['\r', '\n'])
                .to_string();
            if !secret.is_empty() {
                return Ok(Some(secret));
            }
        }
        if let Some(err) = last_err {
            return Err(err);
        }
        Ok(None)
    }
    #[cfg(target_os = "macos")]
    {
        let Some((service, account)) = kind.macos_keychain_service_and_account() else {
            return Ok(None);
        };
        match security_framework::passwords::get_generic_password(service, account) {
            Ok(bytes) => {
                let secret = String::from_utf8_lossy(&bytes)
                    .trim_end_matches(['\r', '\n'])
                    .to_string();
                if secret.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(secret))
                }
            }
            Err(err) => {
                // errSecItemNotFound (-25300) -> allow fallback to mock keychain ("peanuts").
                if err.code() == -25300 {
                    Ok(None)
                } else {
                    Err(err.to_string())
                }
            }
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = kind;
        Ok(None)
    }
}

/// Mac Absolute Time epoch (`2001-01-01T00:00:00Z`) expressed as Unix seconds.
const MAC_ABSOLUTE_EPOCH_UNIX_SECS: f64 = 978_307_200.0;
/// Hard safety cap on Safari `Cookies.binarycookies` file size (32 MiB).
const MAX_SAFARI_BINARYCOOKIES_BYTES: usize = 32 * 1024 * 1024;
/// Hard safety cap on parsed cookie records to prevent pointer-aliasing bombs.
const MAX_SAFARI_COOKIES: usize = 50_000;

#[derive(Debug, Clone, PartialEq, Eq)]
struct SafariCookieRecord {
    domain: String,
    name: String,
    path: String,
    value: String,
    expires_unix: Option<u64>,
    creation_unix_us: u64,
    is_secure: bool,
}

fn read_be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(u32::from_be_bytes(arr))
}

fn read_le_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(u32::from_le_bytes(arr))
}

fn read_le_f64(bytes: &[u8], offset: usize) -> Option<f64> {
    let slice = bytes.get(offset..offset.checked_add(8)?)?;
    let arr: [u8; 8] = slice.try_into().ok()?;
    Some(f64::from_le_bytes(arr))
}

fn read_nul_terminated_str(record: &[u8], offset: usize) -> Option<String> {
    let tail = record.get(offset..)?;
    let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
    Some(String::from_utf8_lossy(&tail[..end]).into_owned())
}

/// Pure-Rust, zero-panic parser for Safari's `Cookies.binarycookies` (`cook`) binary format.
fn parse_safari_binarycookies(bytes: &[u8]) -> Result<Vec<SafariCookieRecord>, String> {
    if bytes.get(0..4) != Some(b"cook") {
        return Err("invalid Safari Cookies.binarycookies magic header".to_string());
    }
    let num_pages = read_be_u32(bytes, 4)
        .ok_or_else(|| "truncated Safari Cookies.binarycookies page count".to_string())?
        as usize;
    let table_end = 8usize
        .checked_add(num_pages.checked_mul(4).ok_or_else(|| "page table overflow".to_string())?)
        .ok_or_else(|| "page table offset overflow".to_string())?;
    if table_end > bytes.len() {
        return Err("truncated Safari Cookies.binarycookies page size table".to_string());
    }

    let mut page_sizes = Vec::with_capacity(num_pages);
    for i in 0..num_pages {
        let sz = read_be_u32(bytes, 8 + i * 4)
            .ok_or_else(|| "truncated page size entry".to_string())? as usize;
        page_sizes.push(sz);
    }

    let mut out = Vec::new();
    let mut total_str_bytes = 0usize;
    let max_str_bytes = bytes.len().saturating_mul(2).max(4096);
    let mut cursor = table_end;
    for page_size in page_sizes {
        let Some(page_end) = cursor.checked_add(page_size) else {
            break;
        };
        let Some(page) = bytes.get(cursor..page_end) else {
            break;
        };
        cursor = page_end;

        let Some(num_cookies) = read_le_u32(page, 4) else {
            continue;
        };
        let num_cookies = num_cookies as usize;
        let Some(min_record_off) = 8usize.checked_add(num_cookies.saturating_mul(4)) else {
            continue;
        };
        if min_record_off > page.len() {
            continue;
        }
        let mut seen_offsets = HashSet::new();
        for ci in 0..num_cookies {
            if out.len() >= MAX_SAFARI_COOKIES || total_str_bytes >= max_str_bytes {
                break;
            }
            let Some(off_pos) = 8usize.checked_add(ci.saturating_mul(4)) else {
                break;
            };
            let Some(cookie_off) = read_le_u32(page, off_pos) else {
                break;
            };
            let cookie_off = cookie_off as usize;
            if cookie_off < min_record_off || !seen_offsets.insert(cookie_off) {
                continue;
            }
            let Some(rec_size) = read_le_u32(page, cookie_off) else {
                continue;
            };
            let rec_size = rec_size as usize;
            let Some(rec_end) = cookie_off.checked_add(rec_size) else {
                continue;
            };
            let Some(record) = page.get(cookie_off..rec_end) else {
                continue;
            };
            if record.len() < 56 {
                continue;
            }
            let flags = read_le_u32(record, 8).unwrap_or(0);
            let url_off = read_le_u32(record, 16).unwrap_or(0) as usize;
            let name_off = read_le_u32(record, 20).unwrap_or(0) as usize;
            let path_off = read_le_u32(record, 24).unwrap_or(0) as usize;
            let val_off = read_le_u32(record, 28).unwrap_or(0) as usize;
            let exp_mac = read_le_f64(record, 40).unwrap_or(0.0);
            let create_mac = read_le_f64(record, 48).unwrap_or(0.0);

            let Some(domain) = read_nul_terminated_str(record, url_off) else {
                continue;
            };
            let Some(name) = read_nul_terminated_str(record, name_off) else {
                continue;
            };
            let path = read_nul_terminated_str(record, path_off).unwrap_or_else(|| "/".to_string());
            let value = read_nul_terminated_str(record, val_off).unwrap_or_default();

            let expires_unix = if exp_mac.is_finite() && exp_mac > 0.0 {
                let u = exp_mac + MAC_ABSOLUTE_EPOCH_UNIX_SECS;
                (u > 0.0 && u < (u64::MAX as f64)).then_some(u as u64)
            } else {
                None
            };
            let creation_unix_us = if create_mac.is_finite() && create_mac > 0.0 {
                let secs = (create_mac + MAC_ABSOLUTE_EPOCH_UNIX_SECS).max(0.0);
                let us = secs * 1_000_000.0;
                if us.is_finite() && us < (u64::MAX as f64) {
                    us as u64
                } else {
                    0
                }
            } else {
                0
            };

            total_str_bytes = total_str_bytes
                .saturating_add(domain.len())
                .saturating_add(name.len())
                .saturating_add(path.len())
                .saturating_add(value.len());
            if total_str_bytes > max_str_bytes {
                break;
            }

            out.push(SafariCookieRecord {
                domain,
                name,
                path,
                value,
                expires_unix,
                creation_unix_us,
                is_secure: (flags & 0x1) != 0,
            });
        }
    }
    Ok(out)
}

fn import_safari_profile(
    binarycookies_path: &Path,
    domain_specs: &[CookieDomainSpec],
    merged_entries: &mut BTreeMap<(String, String), (u64, ImportedCookieEntry)>,
    best_domain_ua_ts: &mut HashMap<String, u64>,
    report: &mut BrowserCookieImportReport,
) {
    use std::io::Read;

    let file = match std::fs::File::open(binarycookies_path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            report.push_diagnostic_unique(
                "Safari cookie store requires Full Disk Access on macOS (System Settings → Privacy & Security → Full Disk Access), or import via Copy as cURL / Cookie-Editor."
                    .to_string(),
            );
            return;
        }
        Err(e) => {
            report.push_diagnostic_unique(format!(
                "Safari cookie read failed ({}): {e}",
                binarycookies_path.display()
            ));
            return;
        }
    };
    let mut bytes = Vec::new();
    if let Err(e) = file
        .take((MAX_SAFARI_BINARYCOOKIES_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
    {
        report.push_diagnostic_unique(format!(
            "Safari cookie read failed ({}): {e}",
            binarycookies_path.display()
        ));
        return;
    }
    if bytes.len() > MAX_SAFARI_BINARYCOOKIES_BYTES {
        report.push_diagnostic_unique(format!(
            "Safari cookie file exceeds {} MiB safety limit ({})",
            MAX_SAFARI_BINARYCOOKIES_BYTES / (1024 * 1024),
            binarycookies_path.display()
        ));
        return;
    }

    let records = match parse_safari_binarycookies(&bytes) {
        Ok(r) => r,
        Err(err) => {
            report.push_diagnostic_unique(format!("Safari cookie parse failed: {err}"));
            return;
        }
    };

    let file_mtime_us = file_mtime_unix_us(binarycookies_path);
    for rec in records {
        let clean_name = rec.name.trim();
        let clean_val = rec.value.trim();
        if clean_name.is_empty() || clean_val.is_empty() {
            continue;
        }
        let mut norm_dom = normalize_cookie_domain(&rec.domain);
        if norm_dom.is_empty() {
            continue;
        }
        let Some(matched_spec) = domain_specs.iter().find(|s| s.matches_host(&norm_dom)) else {
            continue;
        };
        if !matched_spec.allows_cookie_name(clean_name) {
            continue;
        }
        let mut host_only = !rec.domain.trim().starts_with('.');
        let mut clean_path = if rec.path.trim().starts_with('/') {
            rec.path.trim().to_string()
        } else {
            "/".to_string()
        };
        if matched_spec.consolidate_to_primary_domain {
            norm_dom = normalize_cookie_domain(&matched_spec.primary_domain);
            host_only = false;
            clean_path = "/".to_string();
        }
        let freshness_ts_us = if rec.creation_unix_us > 0 {
            rec.creation_unix_us
        } else {
            file_mtime_us
        };
        let domain_key = resolve_domain_key(&norm_dom, domain_specs);
        let class = CookieClass::classify_default(clean_name, &domain_key, domain_specs);
        let _ = best_domain_ua_ts;
        insert_fresher_entry(
            merged_entries,
            freshness_ts_us,
            ImportedCookieEntry {
                domain_key,
                cookie: StoredCookie {
                    name: clean_name.to_string(),
                    value: clean_val.to_string(),
                    domain: norm_dom,
                    host_only,
                    path: clean_path,
                    secure: rec.is_secure,
                    expires_at: rec.expires_unix,
                    class,
                    class_overridden: false,
                },
            },
        );
    }
}

/// Shared CLI synopsis for unified `import-cookies` subcommands across `scry`, `scry-chan`, and `scry-x`.
pub const IMPORT_COOKIES_SYNOPSIS: &str =
    "[--from-browser [<BROWSER[:PROFILE]|DIR>]] [--file <FILE>] [--raw <INPUT>] [--domain <DOMAIN>] [<INPUT>]";

/// Unified parsed arguments for `import-cookies` across top-level `scry`, `scry <plugin>`, and standalone binaries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnifiedImportCookiesArgs {
    /// `None` when `--from-browser` was not passed; `Some(None)` for bare `--from-browser`;
    /// `Some(Some(spec))` for `--from-browser <BROWSER[:PROFILE]|DIR>`.
    pub from_browser: Option<Option<String>>,
    /// `true` when `from_browser` was populated implicitly because no `--from-browser`, `--file`,
    /// or `--raw` flags were supplied (so `default_source` applies instead of explicit bare `Auto`).
    pub implicit_browser_fallback: bool,
    pub file: Option<PathBuf>,
    pub raw_input: Option<String>,
    pub domain: Option<String>,
    pub help_requested: bool,
}

/// Target cookie store and its declared [`CookieDomainSpec`]s for unified CLI cookie imports.
#[derive(Clone)]
pub struct CookieCliTarget {
    pub plugin_id: String,
    pub store: SharedCookieStore,
    pub domain_specs: Vec<CookieDomainSpec>,
}

/// Aggregated result returned by [`execute_import_cookies_cli_on_targets`].
#[derive(Debug, Clone, Default)]
pub struct CookieCliImportSummary {
    pub imported_count: usize,
    pub updated_files: Vec<PathBuf>,
    pub domains: Vec<String>,
    pub bound_user_agents: Vec<(String, String)>,
    pub diagnostics: Vec<String>,
}

/// Parses unified `import-cookies` CLI flags (`--from-browser [<BROWSER[:PROFILE]|DIR>]`,
/// `--file <FILE>`, `--raw <INPUT>`, `--domain <DOMAIN>`, and positional `<INPUT>`).
pub fn parse_import_cookies_cli_args(
    args: &[String],
    default_to_browser_when_empty: bool,
) -> Result<UnifiedImportCookiesArgs, String> {
    let mut parsed = UnifiedImportCookiesArgs::default();
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0usize;

    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" | "help" => {
                parsed.help_requested = true;
                return Ok(parsed);
            }
            "--from-browser" => {
                let maybe_spec = args
                    .get(i + 1)
                    .filter(|next| !next.starts_with('-'))
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                if maybe_spec.is_some() {
                    i += 1;
                }
                parsed.from_browser = Some(maybe_spec);
            }
            "--file" | "-f" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing file path after --file".to_string());
                };
                parsed.file = Some(PathBuf::from(next));
                i += 1;
            }
            "--raw" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing cookie string after --raw".to_string());
                };
                parsed.raw_input = Some(next.clone());
                i += 1;
            }
            "--domain" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing value after --domain".to_string());
                };
                parsed.domain = Some(next.trim().to_string());
                i += 1;
            }
            _ if arg.starts_with("--from-browser=") => {
                let val = arg.trim_start_matches("--from-browser=").trim();
                parsed.from_browser = Some((!val.is_empty()).then(|| val.to_string()));
            }
            _ if arg.starts_with("--file=") => {
                let val = arg.trim_start_matches("--file=");
                if val.is_empty() {
                    return Err("Missing file path after --file=".to_string());
                }
                parsed.file = Some(PathBuf::from(val));
            }
            _ if arg.starts_with("--raw=") => {
                let val = arg.trim_start_matches("--raw=");
                parsed.raw_input = Some(val.to_string());
            }
            _ if arg.starts_with("--domain=") => {
                let val = arg.trim_start_matches("--domain=").trim();
                parsed.domain = Some(val.to_string());
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown flag for import-cookies: {other}"));
            }
            pos => {
                positional.push(pos.to_string());
            }
        }
        i += 1;
    }

    if !positional.is_empty() && parsed.raw_input.is_none() && parsed.file.is_none() {
        if positional.len() == 1 {
            let candidate = PathBuf::from(&positional[0]);
            if candidate.is_file() {
                parsed.file = Some(candidate);
            } else {
                parsed.raw_input = Some(positional[0].clone());
            }
        } else {
            parsed.raw_input = Some(positional.join(" "));
        }
    }

    if parsed.from_browser.is_none()
        && parsed.file.is_none()
        && parsed.raw_input.is_none()
        && default_to_browser_when_empty
    {
        parsed.from_browser = Some(None);
        parsed.implicit_browser_fallback = true;
    }

    Ok(parsed)
}

fn effective_cli_specs_for_target(
    declared: &[CookieDomainSpec],
    domain_override: Option<&str>,
) -> Vec<CookieDomainSpec> {
    let Some(dom) = domain_override.map(normalize_cookie_domain).filter(|d| !d.is_empty()) else {
        return declared.to_vec();
    };
    declared
        .iter()
        .filter(|s| s.matches_host(&dom))
        .cloned()
        .collect()
}

fn parse_cli_raw_batch(
    raw: &str,
    fallback_domain: Option<&str>,
    specs: &[CookieDomainSpec],
) -> scry_core::CookieImportBatch {
    let bare_name = scry_core::resolve_bare_cookie_name(fallback_domain, specs);
    let mut parsed = parse_cookie_import_input(raw, fallback_domain, bare_name, specs);
    if parsed.entries.is_empty()
        && parsed.user_agents.is_empty()
        && parsed.metadata.is_empty()
        && raw.trim().starts_with('{')
        && let Ok(loaded) = CookieStore::load_from_json(raw, specs)
    {
        for (dkey, jar) in loaded.origins {
            if let Some(ua) = jar.user_agent {
                parsed.user_agents.insert(dkey.clone(), ua);
                if jar.ua_verified && !parsed.verified_ua_domains.contains(&dkey) {
                    parsed.verified_ua_domains.push(dkey);
                }
            }
            for (_, cookie) in jar.cookies {
                parsed.entries.push(ImportedCookieEntry {
                    domain_key: resolve_domain_key(&cookie.domain, specs),
                    cookie,
                });
            }
        }
        parsed.metadata = loaded.metadata;
    }
    parsed
}

/// Executes unified `import-cookies` across one or more [`CookieCliTarget`] stores, enforcing
/// every plugin's [`CookieDomainSpec`] allowlists and primary-domain consolidation.
pub fn execute_import_cookies_cli_on_targets(
    parsed: &UnifiedImportCookiesArgs,
    default_source: &CookieImportSource,
    is_sandboxed: bool,
    always_save_single_target: bool,
    targets: &[CookieCliTarget],
) -> Result<CookieCliImportSummary, String> {
    if targets.is_empty() {
        return Err("No enabled plugins declare cookie domains.".to_string());
    }

    let has_domain_override = parsed
        .domain
        .as_deref()
        .map(normalize_cookie_domain)
        .is_some_and(|d| !d.is_empty());

    let resolved_targets: Vec<(&CookieCliTarget, Vec<CookieDomainSpec>)> = targets
        .iter()
        .filter_map(|t| {
            t.store.set_domain_specs(t.domain_specs.clone());
            let specs = effective_cli_specs_for_target(&t.domain_specs, parsed.domain.as_deref());
            if has_domain_override && specs.is_empty() {
                return None;
            }
            Some((t, specs))
        })
        .collect();

    let mut combined_specs: Vec<CookieDomainSpec> = Vec::new();
    for (_, specs) in &resolved_targets {
        for s in specs {
            if !combined_specs.contains(s) {
                combined_specs.push(s.clone());
            }
        }
    }

    let mut summary = CookieCliImportSummary::default();
    if resolved_targets.is_empty() {
        if let Some(ref dom) = parsed.domain {
            summary
                .diagnostics
                .push(format!("No target plugin claims cookie domain '{}'.", dom.trim()));
        }
        return Ok(summary);
    }
    let mut touched_indices: HashSet<usize> = HashSet::new();

    // 1. `--from-browser [<BROWSER[:PROFILE]|DIR>]`
    if let Some(ref browser_opt) = parsed.from_browser {
        let source = match browser_opt {
            Some(spec) => CookieImportSource::parse_spec(spec),
            None if parsed.implicit_browser_fallback => default_source.clone(),
            None => CookieImportSource::Auto,
        };
        let report = import_cookies_from_source(&source, &combined_specs, is_sandboxed, None);
        for diag in report.diagnostics {
            if !summary.diagnostics.contains(&diag) {
                summary.diagnostics.push(diag);
            }
        }
        for (idx, (target, specs)) in resolved_targets.iter().enumerate() {
            let filtered = report.batch.filtered_to_specs(specs);
            let cnt = target.store.apply_import_batch(&filtered);
            if cnt > 0 {
                summary.imported_count = summary.imported_count.saturating_add(cnt);
                touched_indices.insert(idx);
            }
        }
    }

    // 2. `--file <FILE>` (SQLite or text cookie export)
    if let Some(ref file_path) = parsed.file {
        if !file_path.exists() {
            return Err(format!(
                "Failed to read cookie file {}: file does not exist",
                file_path.display()
            ));
        }
        if is_sqlite_cookie_file(file_path) {
            let report = import_cookies_from_sqlite_file(file_path, &combined_specs);
            for diag in report.diagnostics {
                if !summary.diagnostics.contains(&diag) {
                    summary.diagnostics.push(diag);
                }
            }
            for (idx, (target, specs)) in resolved_targets.iter().enumerate() {
                let filtered = report.batch.filtered_to_specs(specs);
                let cnt = target.store.apply_import_batch(&filtered);
                if cnt > 0 {
                    summary.imported_count = summary.imported_count.saturating_add(cnt);
                    touched_indices.insert(idx);
                }
            }
        } else {
            let content = std::fs::read_to_string(file_path)
                .map_err(|e| format!("Failed to read cookie file {}: {e}", file_path.display()))?;
            for (idx, (target, specs)) in resolved_targets.iter().enumerate() {
                let fb = parsed
                    .domain
                    .as_deref()
                    .or_else(|| {
                        (targets.len() == 1)
                            .then(|| specs.first().map(|s| s.primary_domain.as_str()))
                            .flatten()
                    });
                let batch_raw = parse_cli_raw_batch(&content, fb, specs);
                let filtered = if !specs.is_empty() {
                    batch_raw.filtered_to_specs(specs)
                } else {
                    batch_raw
                };
                let cnt = target.store.apply_import_batch(&filtered);
                let ua_cnt = filtered.user_agents.len();
                let applied = cnt.max(usize::from(ua_cnt > 0));
                if applied > 0 {
                    summary.imported_count = summary.imported_count.saturating_add(applied);
                    touched_indices.insert(idx);
                }
            }
        }
    }

    // 3. `--raw <INPUT>` / positional raw string
    if let Some(ref raw_str) = parsed.raw_input {
        for (idx, (target, specs)) in resolved_targets.iter().enumerate() {
            let fb = parsed
                .domain
                .as_deref()
                .or_else(|| {
                    (targets.len() == 1)
                        .then(|| specs.first().map(|s| s.primary_domain.as_str()))
                        .flatten()
                });
            let batch_raw = parse_cli_raw_batch(raw_str, fb, specs);
            let filtered = if !specs.is_empty() {
                batch_raw.filtered_to_specs(specs)
            } else {
                batch_raw
            };
            let cnt = target.store.apply_import_batch(&filtered);
            let ua_cnt = filtered.user_agents.len();
            let applied = cnt.max(usize::from(ua_cnt > 0));
            if applied > 0 {
                summary.imported_count = summary.imported_count.saturating_add(applied);
                touched_indices.insert(idx);
            }
        }
    }

    if always_save_single_target && resolved_targets.len() == 1 {
        touched_indices.insert(0);
    }

    for (idx, (target, _)) in resolved_targets.iter().enumerate() {
        if touched_indices.contains(&idx) {
            target.store.save()?;
            if let Some(p) = target.store.cookie_path()
                && !summary.updated_files.contains(&p)
            {
                summary.updated_files.push(p);
            }
        }
        let snap = target.store.snapshot();
        for (dom, jar) in &snap.origins {
            if (!jar.cookies.is_empty() || jar.user_agent.is_some())
                && !summary.domains.contains(dom)
            {
                summary.domains.push(dom.clone());
            }
            if let Some(ref ua) = jar.user_agent
                && !summary
                    .bound_user_agents
                    .iter()
                    .any(|(d, u)| d == dom && u == ua)
            {
                summary.bound_user_agents.push((dom.clone(), ua.clone()));
            }
        }
    }

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::{BlockCipherEncrypt, KeyInit};
    use scry_core::{CookieClass, TestSandbox};
    use sha2::{Digest, Sha256};

    const WEBKIT_EPOCH_OFFSET_SECS: i64 = 11_644_473_600;

    fn encrypt_chromium_cookie_value(
        prefix: &[u8; 3],
        password: &[u8],
        host_key_for_v24: Option<&str>,
        plaintext_val: &str,
    ) -> Vec<u8> {
        let mut key = [0u8; 16];
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password, b"saltysalt", 1, &mut key);

        let mut payload = Vec::new();
        if let Some(host) = host_key_for_v24 {
            let digest = Sha256::digest(host.as_bytes());
            payload.extend_from_slice(&digest);
        }
        payload.extend_from_slice(plaintext_val.as_bytes());

        // PKCS#7 pad to 16-byte block size
        let pad_len = 16 - (payload.len() % 16);
        payload.extend(std::iter::repeat_n(pad_len as u8, pad_len));

        // AES-128-CBC encrypt with IV = [0x20; 16]
        let cipher = aes::Aes128::new((&key).into());
        let mut prev_block = [0x20u8; 16];
        let mut out = Vec::with_capacity(3 + payload.len());
        out.extend_from_slice(prefix);
        for chunk in payload.as_chunks::<16>().0 {
            let mut block = [0u8; 16];
            for i in 0..16 {
                block[i] = chunk[i] ^ prev_block[i];
            }
            let mut ga = aes::Block::from(block);
            cipher.encrypt_block(&mut ga);
            let encrypted: [u8; 16] = ga.into();
            out.extend_from_slice(&encrypted);
            prev_block = encrypted;
        }
        out
    }

    #[test]
    fn test_shared_cookie_store_0600_persistence_cf_tracking_and_gecko_chromium_sqlite_snapshots()
     {
        let sandbox = TestSandbox::new("scry_runtime_cookies_sqlite");
        let specs = vec![
            CookieDomainSpec::new("primary-board.example").with_aliases(["alt-board.example"]),
            CookieDomainSpec::new("desuarchive.org"),
            CookieDomainSpec::new("archive.4plebs.org"),
        ];

        // 1. Canonical origins load + atomic 0600 save + CF challenge tracking
        let chan_cookie_path = sandbox.join("plugins/chan/cookies.json");
        std::fs::create_dir_all(chan_cookie_path.parent().unwrap()).unwrap();
        let mut seed = CookieStore::new();
        seed.metadata
            .insert("captcha_ticket".to_string(), "tkt_1".to_string());
        std::fs::write(
            &chan_cookie_path,
            serde_json::to_string_pretty(&seed).unwrap(),
        )
        .unwrap();

        let shared =
            SharedCookieStore::load_from_path(&chan_cookie_path, "primary-board.example", &specs);
        assert_eq!(
            shared.read(|s| s.metadata.get("captcha_ticket").cloned()),
            Some("tkt_1".to_string())
        );
        shared.mark_cf_challenged("boards.desuarchive.org");
        assert!(shared.is_cf_challenged("desuarchive.org"));
        shared.save().expect("atomic 0600 save");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&chan_cookie_path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "cookies.json must have 0600 permissions");
        }

        // 2. Gecko (`Firefox`) live WAL `cookies.sqlite` + `compatibility.ini` fixture
        let ff_profile = sandbox.join("firefox_root/abcd1234.default-release");
        std::fs::create_dir_all(&ff_profile).unwrap();
        std::fs::write(
            ff_profile.join("compatibility.ini"),
            "[Compatibility]\nLastVersion=136.0.2_20250318120000/20250318120000\nLastOSABI=Linux_x86_64-gcc3\n",
        )
        .unwrap();
        let ff_db_path = ff_profile.join("cookies.sqlite");
        // Keep connection open in WAL mode with uncheckpointed WAL frames to simulate a running Firefox instance!
        let ff_live_conn = rusqlite::Connection::open(&ff_db_path).unwrap();
        ff_live_conn
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA wal_autocheckpoint = 0;
                 CREATE TABLE moz_cookies (
                     id INTEGER PRIMARY KEY,
                     name TEXT,
                     value TEXT,
                     host TEXT,
                     path TEXT,
                     expiry INTEGER,
                     isSecure INTEGER
                 );
                 INSERT INTO moz_cookies (name, value, host, path, expiry, isSecure) VALUES
                     ('cf_clearance', 'ff_desu_cf', '.desuarchive.org', '/', 1900000000, 1),
                     ('__cf_bm', 'ff_desu_bm', '.desuarchive.org', '/', 1900000000, 1),
                     ('bank_session', 'top_secret_bank', '.mybank.example', '/', 1900000000, 1);",
            )
            .unwrap();

        let ff_report =
            import_cookies_from_browser_dirs(&[sandbox.join("firefox_root")], &specs);
        assert_eq!(ff_report.batch.entries.len(), 2, "must import only matching domain_specs");
        assert_eq!(
            ff_report.batch.user_agents.get("desuarchive.org").map(String::as_str),
            Some("Mozilla/5.0 (X11; Linux x86_64; rv:136.0) Gecko/20100101 Firefox/136.0")
        );
        assert!(
            ff_report
                .batch
                .verified_ua_domains
                .contains(&"desuarchive.org".to_string())
        );
        // Importing batch into `shared` automatically clears `cf_challenged_domains` for `desuarchive.org`!
        assert_eq!(shared.apply_import_batch(&ff_report.batch), 2);
        assert!(!shared.is_cf_challenged("desuarchive.org"));
        drop(ff_live_conn);

        // 3. Linux Chromium (`Chrome` / `Brave`) DB version 24 (32-byte SHA-256 host digest prefix!)
        //    with plaintext, `v10` ("peanuts"), `v11` (keyring secret), WebKit `expires_utc`, and `Last Version` UA
        let chrome_root = sandbox.join("google-chrome");
        let chrome_default = chrome_root.join("Default");
        std::fs::create_dir_all(&chrome_default).unwrap();
        std::fs::write(chrome_root.join("Last Version"), "134.0.6998.88\n").unwrap();

        let chrome_db_path = chrome_default.join("Cookies");
        let chrome_conn = rusqlite::Connection::open(&chrome_db_path).unwrap();
        chrome_conn
            .execute_batch(
                "CREATE TABLE meta (key LONGVARCHAR NOT NULL UNIQUE PRIMARY KEY, value LONGVARCHAR);
                 INSERT INTO meta (key, value) VALUES ('version', '24');
                 CREATE TABLE cookies (
                     host_key TEXT NOT NULL,
                     name TEXT NOT NULL,
                     value TEXT NOT NULL,
                     encrypted_value BLOB NOT NULL,
                     path TEXT NOT NULL,
                     expires_utc INTEGER NOT NULL,
                     is_secure INTEGER NOT NULL
                 );",
            )
            .unwrap();

        let target_unix_exp: i64 = 1_850_000_000;
        let webkit_exp_utc: i64 = (target_unix_exp + WEBKIT_EPOCH_OFFSET_SECS) * 1_000_000;

        let v10_blob = encrypt_chromium_cookie_value(
            b"v10",
            b"peanuts",
            Some(".archive.4plebs.org"),
            "v10_plebs_cf_val",
        );
        let v11_blob = encrypt_chromium_cookie_value(
            b"v11",
            b"my_gnome_keyring_secret",
            Some(".alt-board.example"),
            "v11_board_pass_val",
        );
        let unrelated_blob = encrypt_chromium_cookie_value(
            b"v10",
            b"peanuts",
            Some(".google.com"),
            "should_never_be_imported",
        );

        chrome_conn
            .execute(
                "INSERT INTO cookies (host_key, name, value, encrypted_value, path, expires_utc, is_secure)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![
                    ".archive.4plebs.org",
                    "cf_clearance",
                    "",
                    v10_blob,
                    "/",
                    webkit_exp_utc,
                    1i64
                ],
            )
            .unwrap();
        chrome_conn
            .execute(
                "INSERT INTO cookies (host_key, name, value, encrypted_value, path, expires_utc, is_secure)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![
                    ".alt-board.example",
                    "posting_pass",
                    "",
                    v11_blob,
                    "/",
                    webkit_exp_utc,
                    1i64
                ],
            )
            .unwrap();
        chrome_conn
            .execute(
                "INSERT INTO cookies (host_key, name, value, encrypted_value, path, expires_utc, is_secure)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![
                    "archive.4plebs.org",
                    "plain_gate",
                    "plain_val",
                    Vec::<u8>::new(),
                    "/",
                    0i64,
                    1i64
                ],
            )
            .unwrap();
        chrome_conn
            .execute(
                "INSERT INTO cookies (host_key, name, value, encrypted_value, path, expires_utc, is_secure)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![
                    ".google.com",
                    "SID",
                    "",
                    unrelated_blob,
                    "/",
                    webkit_exp_utc,
                    1i64
                ],
            )
            .unwrap();
        drop(chrome_conn);

        // 3a. With v11 secret provider available -> decrypts both v10 and v11 + strips 32-byte DB v24 SHA-256 host digest!
        let cr_report = import_cookies_from_browser_dirs_with_secret_provider(
            std::slice::from_ref(&chrome_root),
            &specs,
            |kind| {
                assert_eq!(kind, BrowserKind::Chrome);
                Ok(Some("my_gnome_keyring_secret".to_string()))
            },
        );
        assert_eq!(cr_report.batch.entries.len(), 3);
        assert_eq!(
            cr_report
                .batch
                .user_agents
                .get("archive.4plebs.org")
                .map(String::as_str),
            Some("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36")
        );

        let mut check_store = CookieStore::new();
        assert_eq!(check_store.apply_import_batch(&cr_report.batch, &specs), 3);
        let plebs_cf = check_store
            .origins
            .get("archive.4plebs.org")
            .and_then(|j| j.cookies.get("cf_clearance"))
            .expect("v10 decrypted cf_clearance");
        assert_eq!(plebs_cf.value, "v10_plebs_cf_val");
        assert_eq!(plebs_cf.expires_at, Some(target_unix_exp as u64));
        assert_eq!(plebs_cf.class, CookieClass::Access);
        assert!(!check_store.has_unverified_clearance_ua("archive.4plebs.org"));

        let board_pass = check_store
            .origins
            .get("primary-board.example")
            .and_then(|j| j.cookies.get("posting_pass"))
            .expect("v11 decrypted posting_pass mapped to primary-board.example");
        assert_eq!(board_pass.value, "v11_board_pass_val");
        assert_eq!(board_pass.class, CookieClass::Account);

        // 3b. `CookieImportSource::CustomDir` must also forward `secret_provider` so encrypted Chromium v11 cookies decrypt!
        let custom_dir_report = import_cookies_from_source_with_secret_provider(
            &CookieImportSource::CustomDir(chrome_root.clone()),
            &specs,
            false,
            None,
            |kind| {
                assert_eq!(kind, BrowserKind::Chrome);
                Ok(Some("my_gnome_keyring_secret".to_string()))
            },
        );
        assert_eq!(
            custom_dir_report.batch.entries.len(),
            3,
            "CustomDir must pass secret_provider to decrypt v11 Chromium cookies"
        );

        // 3c. When v11 secret is unavailable -> v10 + plaintext still succeed AND report includes helpful fallback hint!
        let cr_no_secret = import_cookies_from_browser_dirs_with_secret_provider(
            std::slice::from_ref(&chrome_root),
            &specs,
            |_| Ok(None),
        );
        assert_eq!(cr_no_secret.batch.entries.len(), 2);
        assert!(
            cr_no_secret
                .diagnostics
                .iter()
                .any(|d| d.contains("v11") && d.contains("Copy as cURL")),
            "expected helpful v11 fallback hint, got {:?}",
            cr_no_secret.diagnostics
        );

        // 4. Sandbox isolation: `import_from_local_browsers(..., is_sandboxed: true)` never touches host ~/.mozilla or ~/.config
        let sandboxed_auto = import_from_local_browsers(&specs, true);
        assert!(sandboxed_auto.batch.entries.is_empty());
        assert!(sandboxed_auto.scanned_profiles.is_empty());
    }

    #[test]
    fn test_plugin_core_cookie_hooks_per_plugin_file_isolation_and_all_private_closed_purge()
    {
        use crate::{
            MediaStore, PluginContext, PluginCore, PluginOutcome, PluginRouteMeta, PluginStateRef,
            PluginTask, PluginUpdateContext, RuntimeRouter, RuntimeWindowId, ShellProfile,
            ShellWorkspace,
        };
        use scry_core::{
            KeyModifiers, NavAction, PluginTabStore, ShellSettings, ShellTabKind, TabTree,
            WindowGeometry,
        };
        use serde::{Deserialize, Serialize};

        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        struct DummyRoute(String);

        struct CookieTestPlugin {
            id: &'static str,
            name: &'static str,
            prefix: &'static str,
            domains: Vec<CookieDomainSpec>,
            store: SharedCookieStore,
            cookies_updated_count: usize,
        }

        impl CookieTestPlugin {
            fn new(id: &'static str, name: &'static str, prefix: &'static str, domain: &str) -> Self {
                let specs = vec![CookieDomainSpec::new(domain)];
                Self {
                    id,
                    name,
                    prefix,
                    domains: specs.clone(),
                    store: SharedCookieStore::in_memory_with_specs(domain, &specs),
                    cookies_updated_count: 0,
                }
            }
        }

        impl PluginCore for CookieTestPlugin {
            type Route = DummyRoute;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                self.id
            }

            fn name(&self) -> &'static str {
                self.name
            }

            fn init(
                &mut self,
                ctx: &PluginContext,
                _settings: Self::Settings,
                _tabs: &mut PluginTabStore<Self::TabState>,
            ) -> PluginTask<Self::Message> {
                self.store = SharedCookieStore::load_from_path(
                    ctx.plugin_data_dir.join("cookies.json"),
                    &self.domains[0].primary_domain,
                    &self.domains,
                );
                PluginTask::none()
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("{}{}", self.prefix, route.0)),
                    default_title: route.0.clone(),
                    icon: "🍪".to_string(),
                    display_type: "CookieTest".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let rest = input.strip_prefix(self.prefix)?;
                Some((
                    NavAction::OpenNew {
                        route: DummyRoute(rest.to_string()),
                        title: rest.to_string(),
                    },
                    PluginTask::none(),
                ))
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                PluginOutcome::none()
            }

            fn cookie_store(&self) -> Option<SharedCookieStore> {
                Some(self.store.clone())
            }

            fn cookie_domains(&self) -> Vec<CookieDomainSpec> {
                self.domains.clone()
            }

            fn on_cookies_updated(&mut self) {
                self.cookies_updated_count += 1;
            }
        }

        let sandbox = TestSandbox::new("scry_runtime_router_cookies");
        let profile = ShellProfile::sandboxed("scry-test", "scry", false, &sandbox);
        let shell_settings = ShellSettings::default();

        let mut router = RuntimeRouter::new();
        router.register_plugin(CookieTestPlugin::new(
            "alpha",
            "Alpha",
            "alpha://",
            "alpha.example",
        ));
        router.register_plugin(CookieTestPlugin::new(
            "beta",
            "Beta",
            "beta://",
            "beta.example",
        ));
        let _ = router.init_all(&profile, &shell_settings);

        let targets = router.enabled_plugin_cookie_targets(&shell_settings, false);
        assert_eq!(targets.len(), 2);

        // Multi-plugin Cookie-Editor JSON dispatched across enabled targets isolates each plugin's `cookies.json`!
        let mixed_export = r#"[
            {"domain": ".alpha.example", "name": "cf_clearance", "value": "alpha_cf", "path": "/", "secure": true},
            {"domain": ".beta.example", "name": "cf_clearance", "value": "beta_cf", "path": "/", "secure": true},
            {"domain": ".unclaimed.example", "name": "cf_clearance", "value": "ignored_cf", "path": "/", "secure": true}
        ]"#;
        for target in &targets {
            let (cnt, _) = target
                .store
                .import_from_str(mixed_export, None, "cf_clearance", true);
            assert_eq!(cnt, 1, "each plugin should import only its own domain");
            assert_eq!(target.domains.len(), 1);
            target.store.save().expect("save plugin cookies.json");
            router.notify_plugin_cookies_updated(&target.plugin_id);
        }

        let alpha_file = sandbox.path().join("data/plugins/alpha/cookies.json");
        let beta_file = sandbox.path().join("data/plugins/beta/cookies.json");
        assert!(alpha_file.is_file());
        assert!(beta_file.is_file());
        let alpha_disk = std::fs::read_to_string(&alpha_file).unwrap();
        let beta_disk = std::fs::read_to_string(&beta_file).unwrap();
        assert!(alpha_disk.contains("alpha_cf") && !alpha_disk.contains("beta_cf"));
        assert!(beta_disk.contains("beta_cf") && !beta_disk.contains("alpha_cf"));
        assert_eq!(
            router.plugin::<CookieTestPlugin>("alpha").unwrap().cookies_updated_count,
            1
        );
        assert_eq!(
            router.plugin::<CookieTestPlugin>("beta").unwrap().cookies_updated_count,
            1
        );

        // Export SettingsBundle and verify credentials (`alpha_cf` / `beta_cf`) are 100% excluded!
        let bundle = scry_core::SettingsBundle::new(
            shell_settings.for_portable_export(),
            router.export_all_plugin_settings(),
        );
        let bundle_json = bundle.to_json_pretty().unwrap();
        assert!(!bundle_json.contains("alpha_cf"));
        assert!(!bundle_json.contains("beta_cf"));

        // PrivateTab Set-Cookie rotation lives in RAM overlay until last PrivateTab closes (`AllPrivateClosed`)!
        let alpha_store = router.plugin_cookie_store("alpha").expect("alpha store");
        alpha_store.ingest_set_cookie_headers_for_url(
            "https://alpha.example/page",
            &["__cf_bm=priv_rolling_bm; Domain=.alpha.example; Path=/; Secure".to_string()],
            false,
            true,
        );
        assert_eq!(
            alpha_store
                .cookie_header_for_url("https://alpha.example/page", true, false)
                .as_deref(),
            Some("__cf_bm=priv_rolling_bm; cf_clearance=alpha_cf")
        );

        let wid = RuntimeWindowId::unique();
        let mut tree = TabTree::new();
        tree.add_tab(None, "Home".to_string(), ShellTabKind::Blank);
        let (mut ws, _) = ShellWorkspace::from_single_tree(wid, tree, WindowGeometry::default());

        let priv_wid = RuntimeWindowId::unique();
        let mut priv_tree = TabTree::new_private_window();
        priv_tree.add_private_tab(None, "Secret".to_string(), ShellTabKind::Blank);
        let _ = ws.open_window(priv_wid, priv_tree, WindowGeometry::default(), false);
        let close_fx = ws.close_window(priv_wid);
        assert!(close_fx.all_private_closed);

        let mut media = MediaStore::new();
        let _ = router.reconcile(
            &ws,
            &close_fx,
            KeyModifiers::default(),
            &mut media,
            &shell_settings,
            false,
        );

        // `AllPrivateClosed` automatically purged `private_overlay` while preserving persisted `alpha_cf`!
        assert_eq!(
            alpha_store
                .cookie_header_for_url("https://alpha.example/page", true, false)
                .as_deref(),
            Some("cf_clearance=alpha_cf")
        );
    }

    #[test]
    fn test_cross_platform_browser_root_candidates_and_os_coherent_derived_user_agents() {
        let sandbox = TestSandbox::new("cross_platform_browser_roots_and_ua");
        let home = Path::new("/mock/home/alice");
        let linux_cfg = Path::new("/mock/home/alice/.config");
        let win_roaming = Path::new("C:/Users/Alice/AppData/Roaming");
        let win_local = Path::new("C:/Users/Alice/AppData/Local");

        // 1. Linux native + Flatpak + Snap Gecko & Chromium roots
        let linux_roots =
            browser_root_candidates_for_os("linux", Some(home), Some(linux_cfg), None);
        assert_eq!(linux_roots.len(), 19);
        assert!(
            linux_roots.contains(&(BrowserKind::Firefox, home.join(".mozilla/firefox")))
                && linux_roots.contains(&(
                    BrowserKind::Firefox,
                    home.join(".var/app/org.mozilla.firefox/.mozilla/firefox")
                ))
                && linux_roots.contains(&(
                    BrowserKind::Firefox,
                    home.join("snap/firefox/common/.mozilla/firefox")
                ))
                && linux_roots.contains(&(BrowserKind::LibreWolf, home.join(".librewolf")))
                && linux_roots.contains(&(BrowserKind::Zen, home.join(".zen")))
                && linux_roots.contains(&(BrowserKind::Chrome, linux_cfg.join("google-chrome")))
                && linux_roots.contains(&(BrowserKind::Edge, linux_cfg.join("microsoft-edge")))
                && linux_roots.contains(&(
                    BrowserKind::Brave,
                    linux_cfg.join("BraveSoftware/Brave-Browser")
                ))
                && linux_roots.contains(&(BrowserKind::Chromium, linux_cfg.join("chromium")))
                && linux_roots.contains(&(BrowserKind::Vivaldi, linux_cfg.join("vivaldi")))
        );

        // 2. macOS Application Support Gecko & Chromium roots
        let mac_roots = browser_root_candidates_for_os("macos", Some(home), None, None);
        let mac_expected = [
            (
                BrowserKind::Firefox,
                home.join("Library/Application Support/Firefox"),
            ),
            (
                BrowserKind::Firefox,
                home.join("Library/Application Support/Firefox/Profiles"),
            ),
            (
                BrowserKind::LibreWolf,
                home.join("Library/Application Support/LibreWolf"),
            ),
            (
                BrowserKind::LibreWolf,
                home.join("Library/Application Support/LibreWolf/Profiles"),
            ),
            (
                BrowserKind::Zen,
                home.join("Library/Application Support/zen"),
            ),
            (
                BrowserKind::Zen,
                home.join("Library/Application Support/zen/Profiles"),
            ),
            (
                BrowserKind::Chrome,
                home.join("Library/Application Support/Google/Chrome"),
            ),
            (
                BrowserKind::Edge,
                home.join("Library/Application Support/Microsoft Edge"),
            ),
            (
                BrowserKind::Brave,
                home.join("Library/Application Support/BraveSoftware/Brave-Browser"),
            ),
            (
                BrowserKind::Chromium,
                home.join("Library/Application Support/Chromium"),
            ),
            (
                BrowserKind::Vivaldi,
                home.join("Library/Application Support/Vivaldi"),
            ),
            (
                BrowserKind::Safari,
                home.join("Library/Containers/com.apple.Safari/Data/Library/Cookies"),
            ),
            (BrowserKind::Safari, home.join("Library/Cookies")),
        ];
        assert_eq!(mac_roots, mac_expected);

        // 3. Windows %APPDATA% & %LOCALAPPDATA% Gecko & Chromium roots
        let win_roots = browser_root_candidates_for_os(
            "windows",
            None,
            Some(win_roaming),
            Some(win_local),
        );
        let win_expected = [
            (BrowserKind::Firefox, win_roaming.join("Mozilla/Firefox")),
            (
                BrowserKind::Firefox,
                win_roaming.join("Mozilla/Firefox/Profiles"),
            ),
            (BrowserKind::LibreWolf, win_roaming.join("librewolf")),
            (
                BrowserKind::LibreWolf,
                win_roaming.join("librewolf/Profiles"),
            ),
            (BrowserKind::Zen, win_roaming.join("zen")),
            (BrowserKind::Zen, win_roaming.join("zen/Profiles")),
            (
                BrowserKind::Chrome,
                win_local.join("Google/Chrome/User Data"),
            ),
            (
                BrowserKind::Edge,
                win_local.join("Microsoft/Edge/User Data"),
            ),
            (
                BrowserKind::Brave,
                win_local.join("BraveSoftware/Brave-Browser/User Data"),
            ),
            (
                BrowserKind::Chromium,
                win_local.join("Chromium/User Data"),
            ),
            (
                BrowserKind::Vivaldi,
                win_local.join("Vivaldi/User Data"),
            ),
        ];
        assert_eq!(win_roots, win_expected);

        // 4. Coherent OS-specific derived Gecko & Chromium User-Agent strings
        let gecko_prof = sandbox.path().join("gecko_ua_prof");
        seed_sandbox_gecko_profile(&gecko_prof, "138.0.4", &[]).expect("seed gecko");
        let chrome_root = sandbox.path().join("chrome_ua_root");
        seed_sandbox_chromium_profile(&chrome_root, "136.0.7103.92", &[]).expect("seed chromium");
        let chrome_prof = chrome_root.join("Default");

        assert_eq!(
            derive_gecko_user_agent_for_os(&gecko_prof, "linux").as_deref(),
            Some("Mozilla/5.0 (X11; Linux x86_64; rv:138.0) Gecko/20100101 Firefox/138.0")
        );
        assert_eq!(
            derive_gecko_user_agent_for_os(&gecko_prof, "macos").as_deref(),
            Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:138.0) Gecko/20100101 Firefox/138.0")
        );
        assert_eq!(
            derive_gecko_user_agent_for_os(&gecko_prof, "windows").as_deref(),
            Some("Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:138.0) Gecko/20100101 Firefox/138.0")
        );

        assert_eq!(
            derive_chromium_user_agent_for_os(&chrome_root, &chrome_prof, "linux").as_deref(),
            Some("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36")
        );
        assert_eq!(
            derive_chromium_user_agent_for_os(&chrome_root, &chrome_prof, "macos").as_deref(),
            Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36")
        );
        assert_eq!(
            derive_chromium_user_agent_for_os(&chrome_root, &chrome_prof, "windows").as_deref(),
            Some("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36")
        );

        // 5. Gecko `mozLz40\0` sessionstore (`sessionstore-backups/recovery.jsonlz4`) session-only
        //    clearance cookie extraction (`powblock`, `terms`, `POW_FP` classified as `CookieClass::Access`)
        let moe_specs = vec![
            CookieDomainSpec::new("8chan.moe")
                .with_access_cookies(["powblock", "POW_FP", "pow_fp", "pb_clearance", "terms"]),
        ];
        let gecko_sess_root = sandbox.path().join("gecko_sessionstore_root");
        let gecko_sess_prof = gecko_sess_root.join("efgh5678.default-release");
        seed_sandbox_gecko_profile(
            &gecko_sess_prof,
            "160.0",
            &[("POW_FP", "fp_test_token", "8chan.moe", "/", 1_900_000_000, true)],
        )
        .expect("seed gecko 8chan");
        let backups_dir = gecko_sess_prof.join("sessionstore-backups");
        std::fs::create_dir_all(&backups_dir).expect("backups dir");
        let session_json = br#"{"cookies":[{"host":"8chan.moe","value":"pb_sess_ok","path":"/","name":"powblock","secure":true},{"host":"8chan.moe","value":"1","path":"/","name":"terms"}]}"#;
        // Pure literal LZ4 block (`token = 0xF0` + `len - 15` varint + raw bytes) inside `mozLz40\0`
        let mut mozlz4 = Vec::new();
        mozlz4.extend_from_slice(b"mozLz40\0");
        mozlz4.extend_from_slice(&(session_json.len() as u32).to_le_bytes());
        mozlz4.push(0xF0);
        let mut rem = session_json.len() - 15;
        while rem >= 255 {
            mozlz4.push(255);
            rem -= 255;
        }
        mozlz4.push(rem as u8);
        mozlz4.extend_from_slice(session_json);
        std::fs::write(backups_dir.join("recovery.jsonlz4"), &mozlz4).expect("write jsonlz4");

        let moe_report = import_cookies_from_browser_dirs(&[gecko_sess_root], &moe_specs);
        assert_eq!(moe_report.batch.entries.len(), 3);
        let moe_store = SharedCookieStore::in_memory_with_specs("8chan.moe", &moe_specs);
        moe_store.apply_import_batch(&moe_report.batch);
        let priv_hdr = moe_store
            .cookie_header_for_url("https://8chan.moe/t/1.json", true, false)
            .expect("private access cookies");
        assert!(priv_hdr.contains("powblock=pb_sess_ok"), "got: {priv_hdr}");
        assert!(priv_hdr.contains("terms=1"), "got: {priv_hdr}");
        assert!(priv_hdr.contains("POW_FP=fp_test_token"), "got: {priv_hdr}");
        assert_eq!(
            CookieClass::classify_default("POW_FP", "8chan.moe", &[]),
            CookieClass::Access
        );
        assert_eq!(
            CookieClass::classify_default("powblock", "8chan.moe", &[]),
            CookieClass::Access
        );
    }

    #[test]
    fn test_cli_domain_isolation_and_bare_from_browser_auto() {
        let sandbox = scry_core::TestSandbox::new("cookie_cli_domain_and_bare_auto");
        let chan_specs = vec![
            CookieDomainSpec::new("4chan.org")
                .with_aliases(["4cdn.org"])
                .with_access_cookies(["cf_clearance"]),
        ];
        let x_specs = vec![
            CookieDomainSpec::new("x.com")
                .with_aliases(["twitter.com"])
                .with_allowed_cookies(["auth_token", "ct0"])
                .with_consolidate_to_primary_domain(true),
        ];

        let chan_store = SharedCookieStore::load_from_path(
            sandbox.join("chan_cookies.json"),
            "4chan.org",
            &chan_specs,
        );
        let x_store = SharedCookieStore::load_from_path(
            sandbox.join("x_cookies.json"),
            "x.com",
            &x_specs,
        );
        let targets = vec![
            CookieCliTarget {
                plugin_id: "chan".to_string(),
                store: chan_store.clone(),
                domain_specs: chan_specs.clone(),
            },
            CookieCliTarget {
                plugin_id: "x".to_string(),
                store: x_store.clone(),
                domain_specs: x_specs.clone(),
            },
        ];

        // 1. `--domain twitter.com --raw ...` must ONLY target XPlugin, retain XPlugin's allowlist + consolidation,
        //    and NEVER leak `twitter.com` / `cf_clearance` / `guest_id` into ChanPlugin!
        let parsed_dom_x = parse_import_cookies_cli_args(
            &[
                "--domain".to_string(),
                "twitter.com".to_string(),
                "--raw".to_string(),
                "Cookie: auth_token=x_secret; cf_clearance=drop_cf; guest_id=drop_guest".to_string(),
            ],
            true,
        )
        .expect("parse --domain twitter.com");
        let sum_x = execute_import_cookies_cli_on_targets(
            &parsed_dom_x,
            &CookieImportSource::Auto,
            true,
            false,
            &targets,
        )
        .expect("execute --domain twitter.com");
        assert_eq!(sum_x.imported_count, 1);
        assert!(
            chan_store.snapshot().origins.is_empty(),
            "ChanPlugin must NOT receive twitter.com/x.com cookies on --domain twitter.com, got: {:?}",
            chan_store.snapshot().origins
        );
        let x_snap = x_store.snapshot();
        assert_eq!(x_snap.origins["x.com"].cookies["auth_token"].value, "x_secret");
        assert!(!x_snap.origins["x.com"].cookies.contains_key("cf_clearance"));
        assert!(!x_snap.origins["x.com"].cookies.contains_key("guest_id"));

        // 2. `--domain 4chan.org --raw ...` must ONLY target ChanPlugin and NEVER leak `4chan.org` into XPlugin!
        let parsed_dom_chan = parse_import_cookies_cli_args(
            &[
                "--domain".to_string(),
                "4chan.org".to_string(),
                "--raw".to_string(),
                "Cookie: 4chan_pass=chan_secret".to_string(),
            ],
            true,
        )
        .expect("parse --domain 4chan.org");
        let sum_chan = execute_import_cookies_cli_on_targets(
            &parsed_dom_chan,
            &CookieImportSource::Auto,
            true,
            false,
            &targets,
        )
        .expect("execute --domain 4chan.org");
        assert_eq!(sum_chan.imported_count, 1);
        assert!(
            !x_store.snapshot().origins.contains_key("4chan.org"),
            "XPlugin must NOT receive 4chan.org cookies on --domain 4chan.org"
        );
        assert_eq!(
            chan_store.snapshot().origins["4chan.org"].cookies["4chan_pass"].value,
            "chan_secret"
        );

        // 3. Explicit bare `--from-browser` resolves to `CookieImportSource::Auto` even when `default_source`
        //    is configured to `CustomDir(specific_dir)`, whereas empty args uses `default_source`!
        let custom_gecko = sandbox.join("custom_gecko");
        seed_sandbox_gecko_profile(
            &custom_gecko,
            "139.0",
            &[("ct0", "from_default_custom_dir", ".x.com", "/", 2_100_000_000, true)],
        )
        .expect("seed custom_gecko");
        let default_src = CookieImportSource::CustomDir(custom_gecko);

        let parsed_bare_flag =
            parse_import_cookies_cli_args(&["--from-browser".to_string()], true).expect("bare --from-browser");
        let sum_bare = execute_import_cookies_cli_on_targets(
            &parsed_bare_flag,
            &default_src,
            true,
            false,
            std::slice::from_ref(&targets[1]),
        )
        .expect("execute bare --from-browser");
        assert_eq!(
            sum_bare.imported_count, 0,
            "Explicit bare --from-browser must resolve to Auto (sandboxed=0) rather than CustomDir default_source!"
        );

        let parsed_empty = parse_import_cookies_cli_args(&[], true).expect("empty args");
        let sum_empty = execute_import_cookies_cli_on_targets(
            &parsed_empty,
            &default_src,
            true,
            false,
            std::slice::from_ref(&targets[1]),
        )
        .expect("execute empty args with default_source");
        assert_eq!(
            sum_empty.imported_count, 1,
            "Empty import-cookies args must fall back to configured default_source"
        );
        assert_eq!(
            x_store.snapshot().origins["x.com"].cookies["ct0"].value,
            "from_default_custom_dir"
        );
    }

    fn encrypt_test_chromium_aes_cbc(
        password: &[u8],
        iterations: u32,
        plaintext: &[u8],
    ) -> Vec<u8> {
        use aes::cipher::{BlockCipherEncrypt, KeyInit};
        let mut key = [0u8; 16];
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password, b"saltysalt", iterations, &mut key);
        let cipher = aes::Aes128::new((&key).into());
        let pad_len = 16 - (plaintext.len() % 16);
        let mut padded = plaintext.to_vec();
        padded.extend(std::iter::repeat_n(pad_len as u8, pad_len));
        let mut prev = [0x20u8; 16];
        let mut out = Vec::with_capacity(padded.len());
        for chunk in padded.as_chunks::<16>().0 {
            let mut blk = [0u8; 16];
            for i in 0..16 {
                blk[i] = chunk[i] ^ prev[i];
            }
            let mut block = aes::Block::from(blk);
            cipher.encrypt_block(&mut block);
            let enc: [u8; 16] = block.into();
            out.extend_from_slice(&enc);
            prev = enc;
        }
        out
    }

    fn build_synthetic_binarycookies(records: &[(&str, &str, &str, &str, f64, bool)]) -> Vec<u8> {
        let mut page = Vec::new();
        page.extend_from_slice(&0x0000_0100u32.to_le_bytes());
        page.extend_from_slice(&(records.len() as u32).to_le_bytes());
        let offsets_pos = page.len();
        page.resize(offsets_pos + records.len() * 4, 0);
        page.extend_from_slice(&0u32.to_le_bytes());

        for (i, &(domain, name, path, value, exp_mac, is_sec)) in records.iter().enumerate() {
            let rec_off = page.len() as u32;
            page[offsets_pos + i * 4..offsets_pos + (i + 1) * 4]
                .copy_from_slice(&rec_off.to_le_bytes());

            let mut rec = vec![0u8; 56];
            let url_off = rec.len() as u32;
            rec.extend_from_slice(domain.as_bytes());
            rec.push(0);
            let name_off = rec.len() as u32;
            rec.extend_from_slice(name.as_bytes());
            rec.push(0);
            let path_off = rec.len() as u32;
            rec.extend_from_slice(path.as_bytes());
            rec.push(0);
            let val_off = rec.len() as u32;
            rec.extend_from_slice(value.as_bytes());
            rec.push(0);

            let rec_size = rec.len() as u32;
            rec[0..4].copy_from_slice(&rec_size.to_le_bytes());
            rec[8..12].copy_from_slice(&(u32::from(is_sec)).to_le_bytes());
            rec[16..20].copy_from_slice(&url_off.to_le_bytes());
            rec[20..24].copy_from_slice(&name_off.to_le_bytes());
            rec[24..28].copy_from_slice(&path_off.to_le_bytes());
            rec[28..32].copy_from_slice(&val_off.to_le_bytes());
            rec[40..48].copy_from_slice(&exp_mac.to_le_bytes());
            rec[48..56].copy_from_slice(&750_000_000.0f64.to_le_bytes());
            page.extend_from_slice(&rec);
        }

        let mut file = Vec::new();
        file.extend_from_slice(b"cook");
        file.extend_from_slice(&1u32.to_be_bytes());
        file.extend_from_slice(&(page.len() as u32).to_be_bytes());
        file.extend_from_slice(&page);
        file
    }

    #[test]
    fn macos_chromium_v10_keychain_1003_iterations_and_mock_fallback() {
        let sandbox = scry_core::TestSandbox::new("macos_v10_keychain");
        let chrome_root = sandbox.join("Google/Chrome");
        let default_dir = chrome_root.join("Default");
        std::fs::create_dir_all(&default_dir).expect("create chrome dir");

        let keychain_secret = b"macos-keychain-super-secret";
        let mut payload = vec![0xABu8; 32]; // 32-byte SHA-256 host digest for meta.version >= 24
        payload.extend_from_slice(b"mac_auth_token_value");
        let mut enc_v10 = b"v10".to_vec();
        enc_v10.extend_from_slice(&encrypt_test_chromium_aes_cbc(
            keychain_secret,
            1003,
            &payload,
        ));

        let cookies_db = default_dir.join("Cookies");
        let conn = rusqlite::Connection::open(&cookies_db).expect("open db");
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
             INSERT INTO meta (key, value) VALUES ('version', '24');
             CREATE TABLE cookies (
                 host_key TEXT, name TEXT, value TEXT, encrypted_value BLOB,
                 path TEXT, expires_utc INTEGER, is_secure INTEGER,
                 creation_utc INTEGER, last_access_utc INTEGER, last_update_utc INTEGER
             );",
        )
        .expect("schema");
        conn.execute(
            "INSERT INTO cookies VALUES ('.x.com', 'auth_token', '', ?1, '/', 13400000000000000, 1, 13300000000000000, 13300000000000000, 13300000000000000)",
            rusqlite::params![enc_v10],
        )
        .expect("insert auth_token");
        drop(conn);

        let domain_specs = vec![CookieDomainSpec::new("x.com")];

        // 1. macOS path decrypts v10 using Keychain secret + 1003 PBKDF2 iterations and caches lookup.
        let mut lookups = 0usize;
        let mut secret_cache = HashMap::new();
        let mut merged = BTreeMap::new();
        let mut best_ua = HashMap::new();
        let mut report = BrowserCookieImportReport::default();
        import_chromium_profile(
            BrowserKind::Chrome,
            &chrome_root,
            &default_dir,
            &cookies_db,
            &domain_specs,
            true,
            &mut |k| {
                assert_eq!(k, BrowserKind::Chrome);
                lookups += 1;
                Ok(Some(
                    String::from_utf8(keychain_secret.to_vec()).expect("utf8"),
                ))
            },
            &mut secret_cache,
            &mut merged,
            &mut best_ua,
            &mut report,
        );
        assert_eq!(lookups, 1);
        assert_eq!(
            merged
                .get(&("x.com".to_string(), "auth_token".to_string()))
                .map(|(_, e)| e.cookie.value.as_str()),
            Some("mac_auth_token_value")
        );

        // 2. Linux v10 path (1 iteration + "peanuts") fails with PKCS#7 error on macOS ciphertext.
        let linux_err = decrypt_chromium_aes_cbc(b"peanuts", &enc_v10[3..], 1, true);
        assert!(linux_err.is_err());

        // 3. Mock-keychain fallback ("peanuts" @ 1003 iterations) succeeds when Keychain returns None.
        let mock_ct = encrypt_test_chromium_aes_cbc(b"peanuts", 1003, &payload);
        assert_eq!(
            decrypt_chromium_aes_cbc(b"peanuts", &mock_ct, 1003, true).expect("mock keychain"),
            "mac_auth_token_value"
        );
    }

    #[test]
    fn safari_binarycookies_parser_discovery_and_malformed_safety() {
        let sandbox = scry_core::TestSandbox::new("safari_binarycookies");
        let safari_dir = sandbox.join("Library/Containers/com.apple.Safari/Data/Library/Cookies");
        std::fs::create_dir_all(&safari_dir).expect("create safari dir");
        let bin_path = safari_dir.join("Cookies.binarycookies");
        let bytes = build_synthetic_binarycookies(&[
            (".x.com", "auth_token", "/", "safari_auth_123", 1_000_000_000.0, true),
            (".example.org", "ignored", "/", "nope", 1_000_000_000.0, false),
        ]);
        std::fs::write(&bin_path, &bytes).expect("write binarycookies");

        // Discovery recognizes Safari directory and direct .binarycookies file.
        let detected = discover_browser_profiles_in_dirs(std::slice::from_ref(&safari_dir));
        assert_eq!(detected.len(), 1);
        assert_eq!(detected[0].kind, BrowserKind::Safari);

        let domain_specs = vec![CookieDomainSpec::new("x.com")];
        let report =
            import_cookies_from_browser_dirs(std::slice::from_ref(&safari_dir), &domain_specs);
        assert_eq!(report.imported_count, 1);
        assert_eq!(report.batch.entries[0].cookie.name, "auth_token");
        assert_eq!(report.batch.entries[0].cookie.value, "safari_auth_123");
        assert!(report.batch.entries[0].cookie.secure);
        assert_eq!(
            report.batch.entries[0].cookie.expires_at,
            Some(1_978_307_200)
        );

        // macOS root candidates include Safari.
        let mac_roots =
            browser_root_candidates_for_os("macos", Some(Path::new("/Users/test")), None, None);
        assert!(mac_roots.iter().any(|(k, _)| *k == BrowserKind::Safari));

        // Malformed/truncated payloads never panic.
        assert!(parse_safari_binarycookies(b"").is_err());
        assert!(parse_safari_binarycookies(b"nope").is_err());
        assert!(parse_safari_binarycookies(b"cook\x00\x00\x00\x05").is_err());
    }

    #[test]
    fn windows_aes_gcm_cookie_crate_edge_and_profiles_ini_roots_work() {
        // 1. Windows Chromium v10/v11 AES-256-GCM decryption round-trip (with and without v24 32B host digest)
        let key = [0x42u8; 32];
        let nonce_bytes = [0x11u8; 12];
        let cipher = Aes256Gcm::new_from_slice(&key).expect("valid key");
        let nonce = Nonce::from(nonce_bytes);
        let ct = cipher.encrypt(&nonce, b"win_clearance_tok".as_ref()).expect("encrypt");
        let mut payload = Vec::with_capacity(12 + ct.len());
        payload.extend_from_slice(&nonce_bytes);
        payload.extend_from_slice(&ct);
        assert_eq!(
            decrypt_chromium_aes_gcm(&key, &payload, false).expect("decrypt v10"),
            "win_clearance_tok"
        );

        let mut v24_plain = vec![0xAAu8; 32];
        v24_plain.extend_from_slice(b"v24_win_tok");
        let ct_v24 = cipher.encrypt(&nonce, v24_plain.as_slice()).expect("encrypt v24");
        let mut payload_v24 = Vec::with_capacity(12 + ct_v24.len());
        payload_v24.extend_from_slice(&nonce_bytes);
        payload_v24.extend_from_slice(&ct_v24);
        assert_eq!(
            decrypt_chromium_aes_gcm(&key, &payload_v24, true).expect("decrypt v24"),
            "v24_win_tok"
        );
        assert!(decrypt_chromium_aes_gcm(&key, b"short", false).is_err());

        // 2. `cookie` crate Set-Cookie parsing handles RFC 6265 attributes + Expires
        let parsed = parse_set_cookie_with_crate(
            "cf_clearance=abc123; Domain=.4chan.org; Path=/; Secure; Max-Age=3600",
        )
        .expect("parse Set-Cookie");
        assert_eq!(parsed.name, "cf_clearance");
        assert_eq!(parsed.value, "abc123");
        assert_eq!(parsed.domain.as_deref(), Some("4chan.org"));
        assert_eq!(parsed.path.as_deref(), Some("/"));
        assert!(parsed.secure);
        assert_eq!(parsed.max_age, Some(3600));

        // 3. Microsoft Edge + macOS/Windows Firefox parent root (for profiles.ini)
        let linux_roots = browser_root_candidates_for_os(
            "linux",
            Some(Path::new("/home/u")),
            Some(Path::new("/home/u/.config")),
            None,
        );
        assert!(linux_roots.iter().any(|(k, _)| *k == BrowserKind::Edge));
        let mac_roots =
            browser_root_candidates_for_os("macos", Some(Path::new("/Users/u")), None, None);
        assert!(mac_roots.iter().any(|(k, _)| *k == BrowserKind::Edge));
        assert!(mac_roots.contains(&(
            BrowserKind::Firefox,
            PathBuf::from("/Users/u/Library/Application Support/Firefox")
        )));
        let win_roots = browser_root_candidates_for_os(
            "windows",
            Some(Path::new("C:/Users/u")),
            Some(Path::new("C:/Users/u/AppData/Roaming")),
            Some(Path::new("C:/Users/u/AppData/Local")),
        );
        assert!(win_roots.iter().any(|(k, _)| *k == BrowserKind::Edge));
        assert!(win_roots.contains(&(
            BrowserKind::Firefox,
            PathBuf::from("C:/Users/u/AppData/Roaming/Mozilla/Firefox")
        )));
        assert_eq!(
            infer_chromium_kind(Path::new("/home/u/.config/microsoft-edge/Default/Cookies")),
            BrowserKind::Edge
        );
        assert_eq!(BrowserKind::Vivaldi.secret_tool_applications(), &["vivaldi", "chrome"]);
        assert_eq!(BrowserKind::from_slug(BrowserKind::Edge.slug()), Some(BrowserKind::Edge));
    }
}
