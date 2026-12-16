use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use scry_core::{CookieClass, CookieDomainSpec, StoredCookie};
use scry_plugin_sdk::SharedCookieStore;

use crate::model::api::ExternalArchiveProvider;
use crate::model::api::endpoint::{ChanSite, DEFAULT_CHAN_COOKIE_DOMAIN, SiteRegistry};

const CAPTCHA_TICKET_METADATA_KEY: &str = "captcha_ticket";

/// Per-plugin cookie store wrapper over scry's [`SharedCookieStore`] (`plugins/chan/cookies.json`),
/// providing `ChanSite` authentication helpers (`has_active_pass`, `has_posting_cookie`,
/// `captcha_ticket`, `update_captcha_ticket`) and seamless migration of legacy flat `cookies.json` files.
#[derive(Debug, Clone)]
pub struct ChanCookieStore {
    shared: SharedCookieStore,
}

impl Default for ChanCookieStore {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl PartialEq for ChanCookieStore {
    fn eq(&self, other: &Self) -> bool {
        self.shared.snapshot() == other.shared.snapshot()
            && self.shared.cookie_path() == other.shared.cookie_path()
    }
}

impl Eq for ChanCookieStore {}

impl ChanCookieStore {
    pub fn default_domain_specs() -> Vec<CookieDomainSpec> {
        SiteRegistry::default().all_cookie_domain_specs(
            &crate::model::api::default_external_archive_providers(),
        )
    }

    pub fn in_memory() -> Self {
        let specs = Self::default_domain_specs();
        Self {
            shared: SharedCookieStore::in_memory_with_specs(DEFAULT_CHAN_COOKIE_DOMAIN, &specs),
        }
    }

    pub fn from_shared(shared: SharedCookieStore) -> Self {
        Self { shared }
    }

    pub fn shared(&self) -> &SharedCookieStore {
        &self.shared
    }

    /// Returns the OS-native machine-local standalone data path (`dirs::data_local_dir()/scry-chan/cookies.json`),
    /// strictly isolated inside `scry_core::test_process_temp_dir()` during test runs.
    pub fn os_default_cookie_file_path() -> PathBuf {
        if scry_core::is_test_env() {
            return scry_core::test_process_temp_dir()
                .join("plugins")
                .join("chan")
                .join("cookies.json");
        }
        if let Some(data_dir) = dirs::data_local_dir() {
            return data_dir.join("scry-chan").join("cookies.json");
        }
        if let Some(home) = dirs::home_dir() {
            return home
                .join(".local")
                .join("share")
                .join("scry-chan")
                .join("cookies.json");
        }
        PathBuf::from("cookies.json")
    }

    /// Loads [`ChanCookieStore`] from an explicit file path, automatically migrating legacy flat
    /// `{"cookies": {...}, "captcha_ticket": "..."}` files into the `4chan.org` origin scope.
    pub fn load_from_path(path: &Path) -> Self {
        let specs = Self::default_domain_specs();
        Self {
            shared: SharedCookieStore::load_from_path(path, DEFAULT_CHAN_COOKIE_DOMAIN, &specs),
        }
    }

    /// Loads [`ChanCookieStore`] from `path` with explicit `ChanSite` and `ExternalArchive` domain specs.
    pub fn load_from_path_with_site(
        path: &Path,
        site: &ChanSite,
        external_archives: &[ExternalArchiveProvider],
    ) -> Self {
        let specs = site.all_cookie_domain_specs(external_archives);
        let fallback = site.primary_cookie_domain();
        Self {
            shared: SharedCookieStore::load_from_path(path, &fallback, &specs),
        }
    }

    /// Loads [`ChanCookieStore`] from `path` with all [`SiteRegistry`] sites and `ExternalArchive` domain specs.
    pub fn load_from_path_with_registry(
        path: &Path,
        registry: &SiteRegistry,
        external_archives: &[ExternalArchiveProvider],
    ) -> Self {
        let specs = registry.all_cookie_domain_specs(external_archives);
        let fallback = registry.default_chan_site().primary_cookie_domain();
        Self {
            shared: SharedCookieStore::load_from_path(path, &fallback, &specs),
        }
    }

    pub fn cookie_path(&self) -> Option<PathBuf> {
        self.shared.cookie_path()
    }

    pub fn set_cookie_path(&self, path: Option<PathBuf>) {
        self.shared.set_cookie_path(path);
    }

    pub fn is_empty(&self) -> bool {
        self.shared.read(|s| {
            s.origins.values().all(|j| j.cookies.is_empty() && j.user_agent.is_none())
                && s.metadata.is_empty()
        })
    }

    pub fn sync_domain_specs(
        &self,
        site: &ChanSite,
        external_archives: &[ExternalArchiveProvider],
    ) {
        self.shared
            .set_domain_specs(site.all_cookie_domain_specs(external_archives));
    }

    pub fn sync_registry_domain_specs(
        &self,
        registry: &SiteRegistry,
        external_archives: &[ExternalArchiveProvider],
    ) {
        self.shared
            .set_domain_specs(registry.all_cookie_domain_specs(external_archives));
    }

    pub fn primary_chan_domain(&self) -> String {
        self.shared
            .domain_specs()
            .first()
            .map(|s| s.primary_domain.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_CHAN_COOKIE_DOMAIN.to_string())
    }

    /// Persists the cookie store to its bound `cookie_path` with `0600` permissions on Unix.
    pub fn save(&self) -> Result<(), String> {
        self.shared.save()
    }

    pub fn save_nonblocking(&self, is_sandboxed: bool) {
        self.shared.save_nonblocking(is_sandboxed);
    }

    /// Persists the cookie store to an explicit file path with `0600` permissions on Unix.
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let prev = self.shared.cookie_path();
        self.shared.set_cookie_path(Some(path.to_path_buf()));
        let res = self.shared.save();
        self.shared.set_cookie_path(prev);
        res
    }

    /// Returns the stored value of `name` inside the primary `ChanSite` origin jar (`4chan.org`).
    pub fn chan_cookie_value(&self, name: &str) -> Option<String> {
        let target = self.primary_chan_domain();
        self.shared.read(|store| {
            store
                .origins
                .get(&target)
                .and_then(|jar| jar.cookies.get(name.trim()))
                .map(|c| c.value.clone())
        })
    }

    /// Returns all non-empty cookies in the primary `ChanSite` origin jar as a `BTreeMap`.
    pub fn chan_cookies_map(&self) -> BTreeMap<String, String> {
        let target = self.primary_chan_domain();
        self.shared.read(|store| {
            store
                .origins
                .get(&target)
                .map(|jar| {
                    jar.cookies
                        .iter()
                        .filter(|(_, c)| !c.value.trim().is_empty())
                        .map(|(k, c)| (k.clone(), c.value.clone()))
                        .collect()
                })
                .unwrap_or_default()
        })
    }

    /// Returns `true` if paid 4chan Pass cookies (`pass_id` with `pass_enabled=1`) are present.
    pub fn has_active_pass(&self) -> bool {
        let map = self.chan_cookies_map();
        let has_pass_id = map
            .get("pass_id")
            .is_some_and(|v| !v.trim().is_empty() && v != "0" && v != "deleted");
        let pass_enabled = map
            .get("pass_enabled")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(true);
        has_pass_id && pass_enabled
    }

    /// Returns `true` if paid 4chan Pass cookies are available for `(is_private, allow_account_in_private)`.
    pub fn has_active_pass_for_tab(&self, is_private: bool, allow_account_in_private: bool) -> bool {
        if is_private && !allow_account_in_private {
            return false;
        }
        self.has_active_pass()
    }

    /// Returns `true` if paid 4chan Pass cookies are active for `site` (strictly `ChanDialect::FourChan`)
    /// under `is_private` tab rules.
    pub fn has_active_fourchan_pass_for_site(&self, site: &ChanSite, is_private: bool) -> bool {
        if site.dialect != crate::model::api::ChanDialect::FourChan {
            return false;
        }
        if is_private && !self.shared.use_account_cookies_in_private_tabs() {
            return false;
        }
        let domain = site.primary_cookie_domain();
        self.shared.read(|store| {
            let Some(jar) = store.origins.get(&domain) else {
                return false;
            };
            let has_pass_id = jar
                .cookies
                .get("pass_id")
                .is_some_and(|c| !c.value.trim().is_empty() && c.value != "0" && c.value != "deleted");
            let pass_enabled = jar
                .cookies
                .get("pass_enabled")
                .map(|c| c.value == "1" || c.value.eq_ignore_ascii_case("true"))
                .unwrap_or(true);
            has_pass_id && pass_enabled
        })
    }

    /// Reads a cookie value for a specific `domain` (checking ephemeral `private_overlay` first when `is_private`).
    pub fn cookie_value_for_domain(
        &self,
        domain: &str,
        name: &str,
        is_private: bool,
    ) -> Option<String> {
        let norm = scry_core::normalize_cookie_domain(domain);
        let key = name.trim();
        self.shared.read(|store| {
            if is_private
                && let Some(ov_jar) = store.private_overlay.get(&norm)
                && let Some(c) = ov_jar.get(key)
            {
                return Some(c.value.clone());
            }
            store
                .origins
                .get(&norm)
                .and_then(|jar| jar.cookies.get(key))
                .filter(|c| {
                    !is_private
                        || c.class == CookieClass::Access
                        || self.shared.use_account_cookies_in_private_tabs()
                })
                .map(|c| c.value.clone())
        })
    }

    /// Returns `true` if 4chan's `4chan_pass` posting/email-verification cookie is present.
    pub fn has_posting_cookie(&self) -> bool {
        self.chan_cookie_value("4chan_pass")
            .is_some_and(|v| !v.trim().is_empty() && v != "0" && v != "deleted")
    }

    /// Returns the persisted 4chan CAPTCHA `ticket` metadata token (`Some(...)` when non-empty).
    pub fn captcha_ticket(&self) -> Option<String> {
        self.shared
            .metadata_value(CAPTCHA_TICKET_METADATA_KEY)
            .filter(|t| !t.trim().is_empty())
    }

    /// Returns the persisted 4chan CAPTCHA `ticket` token if allowed for `is_private` under
    /// `SharedCookieStore`'s active `use_account_cookies_in_private_tabs` policy.
    pub fn captcha_ticket_for_tab(&self, is_private: bool) -> Option<String> {
        if is_private && !self.shared.use_account_cookies_in_private_tabs() {
            return None;
        }
        self.captcha_ticket()
    }

    /// Formats all stored primary `ChanSite` cookies as an HTTP `Cookie` request header value.
    pub fn cookie_header_value(&self) -> Option<String> {
        let map = self.chan_cookies_map();
        if map.is_empty() {
            return None;
        }
        let parts: Vec<String> = map
            .into_iter()
            .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
            .map(|(k, v)| format!("{}={}", k.trim(), v.trim()))
            .collect();
        (!parts.is_empty()).then(|| parts.join("; "))
    }

    /// Resolves the strict [`CookieDomainSpec`] filter list for `target_domain`:
    /// - When `target_domain` is `None` (or empty), returns all declared `ChanPlugin` domain specs.
    /// - When `target_domain` is `Some(domain)`, returns only the declared `CookieDomainSpec`(s)
    ///   matching `domain` (or empty if `domain` is not claimed by `ChanPlugin`).
    pub fn domain_specs_for_target(&self, target_domain: Option<&str>) -> Vec<CookieDomainSpec> {
        let all_specs = self.shared.domain_specs();
        let Some(dom) = target_domain
            .map(scry_core::normalize_cookie_domain)
            .filter(|s| !s.is_empty())
        else {
            return all_specs;
        };
        all_specs
            .into_iter()
            .filter(|s| s.matches_host(&dom))
            .collect()
    }

    /// Imports cookies/headers/cURL/JSON/`cookies.txt` into the shared origin-scoped store
    /// (defaulting hostless pastes to `ChanSite` and bare tokens to `CookieDomainSpec::default_bare_cookie_name`),
    /// strictly filtered to `ChanPlugin`'s declared domain specs.
    /// Returns `(number_of_cookies_imported, extracted_chan_user_agent)`.
    pub fn import_headers_or_cookies(&mut self, raw: &str) -> (usize, Option<String>) {
        self.import_for_domain(raw, None)
    }

    /// Imports cookies/headers/cURL/JSON/`cookies.txt` using `fallback_domain` when hostless,
    /// strictly filtering to `ChanPlugin`'s declared `CookieDomainSpec`s (and strictly to the
    /// matching `CookieDomainSpec` when `fallback_domain` is `Some(...)`).
    pub fn import_for_domain(
        &self,
        raw: &str,
        fallback_domain: Option<&str>,
    ) -> (usize, Option<String>) {
        self.import_for_domain_with_privacy(raw, fallback_domain, false)
    }

    /// Context-aware variant of [`Self::import_for_domain`]: when `is_private == true`, routes
    /// imported cookies and bound `User-Agent`s into `CookieStore`'s ephemeral `private_overlay`
    /// without mutating persisted `origins`.
    pub fn import_for_domain_with_privacy(
        &self,
        raw: &str,
        fallback_domain: Option<&str>,
        is_private: bool,
    ) -> (usize, Option<String>) {
        self.import_raw_with_specs(
            raw,
            fallback_domain,
            &self.domain_specs_for_target(fallback_domain),
            is_private,
        )
    }

    /// Imports cookies/headers/cURL/JSON/`cookies.txt` using `fallback_domain` for hostless inputs
    /// while filtering strictly against `filter_specs`.
    pub fn import_raw_with_specs(
        &self,
        raw: &str,
        fallback_domain: Option<&str>,
        filter_specs: &[CookieDomainSpec],
        is_private: bool,
    ) -> (usize, Option<String>) {
        let primary = self.primary_chan_domain();
        let all_specs = self.shared.domain_specs();
        let eff_fallback = fallback_domain
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&primary);
        let bare_name = scry_core::resolve_bare_cookie_name(Some(eff_fallback), &all_specs);
        let parsed = scry_core::parse_cookie_import_input(
            raw,
            Some(eff_fallback),
            bare_name,
            &all_specs,
        );
        let batch = parsed.filtered_to_specs(filter_specs);
        let count = self.shared.apply_import_batch_with_privacy(&batch, is_private);
        let extracted_ua = batch
            .user_agents
            .get(&primary)
            .cloned()
            .or_else(|| batch.user_agents.values().next().cloned());
        (count, extracted_ua)
    }

    /// Imports matching cookies from explicit browser profile directories, strictly filtered to
    /// `target_domain` (when `Some`) or all declared `ChanPlugin` domains (`None`).
    pub fn import_browser_dirs_for_domain(
        &self,
        dirs: &[PathBuf],
        target_domain: Option<&str>,
        is_private: bool,
    ) -> scry_plugin_sdk::BrowserCookieImportReport {
        let filter_specs = self.domain_specs_for_target(target_domain);
        self.shared
            .import_from_browser_dirs_with_specs(dirs, &filter_specs, is_private)
    }

    /// Imports matching cookies from discovered local desktop browser profiles, strictly filtered
    /// to `target_domain` (when `Some`) or all declared `ChanPlugin` domains (`None`).
    pub fn import_local_browsers_for_domain(
        &self,
        target_domain: Option<&str>,
        is_sandboxed: bool,
        is_private: bool,
    ) -> scry_plugin_sdk::BrowserCookieImportReport {
        let filter_specs = self.domain_specs_for_target(target_domain);
        self.shared
            .import_from_local_browsers_with_specs(&filter_specs, is_sandboxed, is_private)
    }

    /// Imports matching cookies from a single browser SQLite database file (`cookies.sqlite` or
    /// Chromium `Cookies`), strictly filtered to `target_domain` (when `Some`) or all declared
    /// `ChanPlugin` domains (`None`).
    pub fn import_sqlite_file_for_domain(
        &self,
        file_path: &Path,
        target_domain: Option<&str>,
        is_private: bool,
    ) -> scry_plugin_sdk::BrowserCookieImportReport {
        let filter_specs = self.domain_specs_for_target(target_domain);
        let mut report = scry_plugin_sdk::import_cookies_from_sqlite_file(file_path, &filter_specs);
        let filtered = report.batch.filtered_to_specs(&filter_specs);
        report.imported_count = self
            .shared
            .apply_import_batch_with_privacy(&filtered, is_private);
        report.batch = filtered;
        report
    }

    pub fn import_email_verification_or_headers(&mut self, raw: &str) -> (usize, Option<String>) {
        self.import_headers_or_cookies(raw)
    }

    pub fn import_email_verification_or_headers_for_tab(
        &self,
        raw: &str,
        is_private: bool,
    ) -> (usize, Option<String>) {
        self.import_for_domain_with_privacy(raw, None, is_private)
    }

    pub fn import_raw_cookie_header(&mut self, raw: &str) -> usize {
        self.import_headers_or_cookies(raw).0
    }

    /// Sets a single cookie key/value pair inside the primary `ChanSite` origin jar.
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let name = key.into().trim().to_string();
        let val = value.into();
        if name.is_empty() {
            return;
        }
        let target = self.primary_chan_domain();
        let specs = self.shared.domain_specs();
        let class = CookieClass::classify_default(&name, &target, &specs);
        let secure = !target.starts_with("127.") && target != "localhost" && target != "::1";
        self.shared.write(|store| {
            store.upsert_cookie(
                StoredCookie {
                    name,
                    value: val,
                    domain: target,
                    host_only: false,
                    path: "/".to_string(),
                    secure,
                    expires_at: None,
                    class,
                    class_overridden: false,
                },
                &specs,
            );
        });
    }

    pub fn remove_chan_cookie(&mut self, name: &str) -> bool {
        let target = self.primary_chan_domain();
        self.shared
            .write(|store| store.remove_cookie(&target, name.trim()))
    }

    /// Returns the sorted list of stored cookie names in the primary `ChanSite` origin jar.
    pub fn cookie_names(&self) -> Vec<String> {
        self.chan_cookies_map().into_keys().collect()
    }

    /// Ingests `Set-Cookie` header values returned by `ChanSite` (`sys.4chan.org`).
    pub fn ingest_set_cookie_headers(&mut self, set_cookies: &[String]) {
        self.ingest_response_cookies(set_cookies, true);
    }

    /// Ingests `Set-Cookie` headers from a `ChanSite` response on a normal (non-private) tab.
    pub fn ingest_response_cookies(&mut self, set_cookies: &[String], is_successful: bool) {
        self.ingest_response_cookies_for_tab(set_cookies, is_successful, false);
    }

    /// Ingests `Set-Cookie` headers from a `ChanSite` response, routing `PrivateTab` mutations
    /// exclusively to the ephemeral RAM overlay.
    pub fn ingest_response_cookies_for_tab(
        &self,
        set_cookies: &[String],
        is_successful: bool,
        is_private: bool,
    ) -> bool {
        let target = self.primary_chan_domain();
        let synthetic_url = if target.starts_with("127.") || target == "localhost" {
            format!("http://{target}/")
        } else {
            format!("https://{target}/")
        };
        self.shared.ingest_set_cookie_headers_for_url(
            &synthetic_url,
            set_cookies,
            is_successful,
            is_private,
        )
    }

    /// Updates or removes the persisted 4chan captcha `ticket` token.
    pub fn update_captcha_ticket(&self, new_ticket: Option<&str>, remove_ticket: bool) {
        if remove_ticket {
            self.shared
                .set_metadata_value(CAPTCHA_TICKET_METADATA_KEY, None);
        } else if let Some(t) = new_ticket
            && !t.trim().is_empty()
        {
            self.shared
                .set_metadata_value(CAPTCHA_TICKET_METADATA_KEY, Some(t.trim().to_string()));
        }
    }

    /// Clears all stored cookies and captcha tickets across all origins in this plugin's store.
    pub fn clear(&self) {
        self.shared.clear_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cookie_store_parse_save_and_pass_detection() {
        let sandbox = crate::model::settings::TestSandbox::new("cookie");
        let tmp = sandbox.join("cookies.json");
        let mut store = ChanCookieStore::load_from_path(&tmp);
        assert!(!store.has_active_pass());
        assert_eq!(store.cookie_header_value(), None);

        store.import_raw_cookie_header("Cookie: cf_clearance=cf123; pass_id=muh_pass; pass_enabled=1");
        assert!(store.has_active_pass());
        assert_eq!(
            store.cookie_header_value().as_deref(),
            Some("cf_clearance=cf123; pass_enabled=1; pass_id=muh_pass")
        );

        store.save().expect("Should save cookies.json");
        let reloaded = ChanCookieStore::load_from_path(&tmp);
        assert_eq!(reloaded.chan_cookies_map(), store.chan_cookies_map());
        assert!(reloaded.has_active_pass());
    }

    #[test]
    fn test_cookie_store_imports_firefox_devtools_request_headers_json() {
        let mut store = ChanCookieStore::default();
        let raw_json = r#"{
	"requestHeaders": {
		"headers": [
			{
				"name": "Cookie",
				"value": "cf_clearance=cf_token_123; __cf_bm=bm_token_456; _tcs=tcs_789"
			},
			{
				"name": "User-Agent",
				"value": "Mozilla/5.0 (X11; Linux x86_64; rv:160.0) Gecko/20100101 Firefox/160.0"
			}
		]
	}
}"#;
        let (count, ua) = store.import_headers_or_cookies(raw_json);
        assert_eq!(count, 3);
        assert_eq!(
            ua.as_deref(),
            Some("Mozilla/5.0 (X11; Linux x86_64; rv:160.0) Gecko/20100101 Firefox/160.0")
        );
        assert_eq!(
            store.chan_cookie_value("cf_clearance").as_deref(),
            Some("cf_token_123")
        );
        assert_eq!(
            store.chan_cookie_value("__cf_bm").as_deref(),
            Some("bm_token_456")
        );
        assert_eq!(
            store.chan_cookie_value("_tcs").as_deref(),
            Some("tcs_789")
        );
    }

    #[test]
    fn test_cookie_store_os_default_test_isolation_and_unbound_in_memory_save() {
        let os_path = ChanCookieStore::os_default_cookie_file_path();
        assert!(
            os_path.starts_with(scry_core::test_process_temp_dir()),
            "os_default_cookie_file_path() MUST resolve inside test_process_temp_dir() during tests, got: {}",
            os_path.display()
        );
        assert_eq!(
            os_path,
            scry_core::test_process_temp_dir()
                .join("plugins")
                .join("chan")
                .join("cookies.json")
        );
        let mut in_mem = ChanCookieStore::default();
        in_mem.set("4chan_pass", "tok");
        assert!(in_mem.cookie_path().is_none());
        assert!(in_mem.save().is_ok());
    }
}
