use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bough_core::{CookieClass, CookieDomainSpec, CookieImportBatch, OriginCookieJar, StoredCookie};
use bough_runtime::{BrowserCookieImportReport, SharedCookieStore, current_unix_timestamp};

use crate::client::XEndpoints;

/// Strictly allowlisted `.x.com` session cookies sent on authenticated GraphQL and upload calls.
/// Excludes stale Cloudflare cookies (`cf_clearance`, `__cf_bm`) and guest cookies (`guest_id`)
/// that trigger X automation rejection (`226`) or CSRF mismatches (`403`).
pub const X_ALLOWED_SESSION_COOKIES: &[&str] = &["auth_token", "ct0", "kdt", "twid", "lang"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XSessionHeaders {
    pub cookie_header: String,
    pub csrf_token: Option<String>,
    pub user_agent: String,
}

pub fn x_cookie_domain_specs() -> Vec<CookieDomainSpec> {
    vec![
        CookieDomainSpec::new("x.com")
            .with_aliases(["twitter.com"])
            .with_default_bare_cookie_name("auth_token"),
    ]
}

fn is_allowed_session_cookie(name: &str) -> bool {
    X_ALLOWED_SESSION_COOKIES.contains(&name.trim())
}

fn decode_percent_ascii(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

#[derive(Clone)]
pub struct XCookieStore {
    inner: SharedCookieStore,
}

impl Default for XCookieStore {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl XCookieStore {
    pub fn in_memory() -> Self {
        let store = Self {
            inner: SharedCookieStore::in_memory_with_specs("x.com", &x_cookie_domain_specs()),
        };
        store.normalize_in_place();
        store
    }

    pub fn from_shared(inner: SharedCookieStore) -> Self {
        let store = Self { inner };
        store.normalize_in_place();
        store
    }

    pub fn load_from_path(path: impl AsRef<Path>) -> Self {
        let store = Self {
            inner: SharedCookieStore::load_from_path(path, "x.com", &x_cookie_domain_specs()),
        };
        store.normalize_in_place();
        store
    }

    pub fn shared(&self) -> SharedCookieStore {
        self.inner.clone()
    }

    /// Normalizes `.x.com` / `twitter.com` session cookies in place:
    /// 1. Consolidates allowlisted session cookies (`auth_token`, `ct0`, `kdt`, `twid`, `lang`)
    ///    into the canonical `"x.com"` jar with `host_only = false` and `path = "/"` so subdomains
    ///    (`upload.x.com`, `api.x.com`) receive them.
    /// 2. Deduplicates `ct0` across sibling jars (`x.com` vs `.x.com` vs `twitter.com`).
    /// 3. Strips non-allowlisted gateway/tracking cookies (`cf_clearance`, `__cf_bm`, `guest_id`)
    ///    from X jars so stale Cloudflare cookies never trigger error `226`.
    pub fn normalize_in_place(&self) {
        let specs = x_cookie_domain_specs();
        self.inner.write(|store| {
            let mut merged_cookies: BTreeMap<String, StoredCookie> = BTreeMap::new();
            let mut best_ua: Option<(String, bool)> = None;

            let matching_keys: Vec<String> = store
                .origins
                .keys()
                .filter(|k| specs.iter().any(|s| s.matches_host(k)))
                .cloned()
                .collect();

            // Process aliases first, then primary "x.com" last so "x.com" wins on conflicts.
            let mut ordered_keys = matching_keys;
            ordered_keys.sort_by_key(|k| usize::from(k == "x.com"));

            for key in &ordered_keys {
                if let Some(jar) = store.origins.get(key) {
                    if let Some(ref ua) = jar.user_agent
                        && !ua.trim().is_empty()
                        && best_ua
                            .as_ref()
                            .is_none_or(|(_, prev_ver)| jar.ua_verified || !*prev_ver)
                    {
                        best_ua = Some((ua.clone(), jar.ua_verified));
                    }
                    for cookie in jar.cookies.values() {
                        if !is_allowed_session_cookie(&cookie.name) || cookie.value.trim().is_empty()
                        {
                            continue;
                        }
                        let mut normalized = cookie.clone();
                        normalized.name = normalized.name.trim().to_string();
                        normalized.domain = "x.com".to_string();
                        normalized.host_only = false;
                        normalized.path = "/".to_string();
                        normalized.secure = normalized.name != "lang";
                        normalized.class = CookieClass::Account;
                        merged_cookies.insert(normalized.name.clone(), normalized);
                    }
                }
            }

            for key in &ordered_keys {
                if key != "x.com" {
                    store.origins.remove(key);
                }
            }

            if !merged_cookies.is_empty() || best_ua.is_some() {
                let x_jar = store
                    .origins
                    .entry("x.com".to_string())
                    .or_insert_with(|| OriginCookieJar {
                        domain_key: "x.com".to_string(),
                        cookies: BTreeMap::new(),
                        user_agent: None,
                        ua_verified: false,
                    });
                x_jar.domain_key = "x.com".to_string();
                x_jar.cookies = merged_cookies;
                if let Some((ua, verified)) = best_ua {
                    x_jar.user_agent = Some(ua);
                    x_jar.ua_verified = verified;
                }
            } else if let Some(x_jar) = store.origins.get_mut("x.com") {
                x_jar
                    .cookies
                    .retain(|name, c| is_allowed_session_cookie(name) && !c.value.trim().is_empty());
            }

            // Also normalize any private_overlay X entries (`host_only = false`, allowlist only).
            let priv_keys: Vec<String> = store
                .private_overlay
                .keys()
                .filter(|k| specs.iter().any(|s| s.matches_host(k)))
                .cloned()
                .collect();
            let mut merged_priv: BTreeMap<String, StoredCookie> = BTreeMap::new();
            for key in &priv_keys {
                if let Some(ov) = store.private_overlay.remove(key) {
                    for (_, mut cookie) in ov {
                        if is_allowed_session_cookie(&cookie.name) && !cookie.value.trim().is_empty()
                        {
                            cookie.domain = "x.com".to_string();
                            cookie.host_only = false;
                            cookie.path = "/".to_string();
                            cookie.secure = cookie.name != "lang";
                            cookie.class = CookieClass::Account;
                            merged_priv.insert(cookie.name.clone(), cookie);
                        }
                    }
                }
            }
            if !merged_priv.is_empty() {
                store.private_overlay.insert("x.com".to_string(), merged_priv);
            }
        });
    }

    pub fn import_from_browser_dirs(
        &self,
        dirs: &[PathBuf],
        is_private: bool,
    ) -> BrowserCookieImportReport {
        let mut report = self
            .inner
            .import_from_browser_dirs_with_privacy(dirs, is_private);
        self.normalize_in_place();
        report.imported_count = self.active_cookie_count(is_private);
        report
    }

    pub fn import_from_local_browsers(
        &self,
        is_sandboxed: bool,
        is_private: bool,
    ) -> BrowserCookieImportReport {
        let mut report = self
            .inner
            .import_from_local_browsers_with_privacy(is_sandboxed, is_private);
        self.normalize_in_place();
        report.imported_count = self.active_cookie_count(is_private);
        report
    }

    pub fn import_from_raw_str(
        &self,
        raw: &str,
        is_private: bool,
    ) -> (usize, CookieImportBatch) {
        let (_, batch) = self.inner.import_from_str_with_privacy(
            raw,
            Some("x.com"),
            "auth_token",
            true,
            is_private,
        );
        self.normalize_in_place();
        (self.active_cookie_count(is_private), batch)
    }

    pub fn save(&self) -> Result<(), String> {
        self.normalize_in_place();
        self.inner.save()
    }

    pub fn save_nonblocking(&self, is_sandboxed: bool) {
        self.normalize_in_place();
        self.inner.save_nonblocking(is_sandboxed);
    }

    pub fn active_cookie_count(&self, is_private: bool) -> usize {
        let now = current_unix_timestamp();
        self.inner.read(|store| {
            if is_private {
                store
                    .private_overlay
                    .get("x.com")
                    .map_or(0, |m| {
                        m.values()
                            .filter(|c| is_allowed_session_cookie(&c.name) && !c.is_expired(now))
                            .count()
                    })
            } else {
                store
                    .origins
                    .get("x.com")
                    .map_or(0, |j| {
                        j.cookies
                            .values()
                            .filter(|c| is_allowed_session_cookie(&c.name) && !c.is_expired(now))
                            .count()
                    })
            }
        })
    }

    pub fn has_authenticated_session(&self, is_private: bool) -> bool {
        let allow_in_priv = self.inner.use_account_cookies_in_private_tabs();
        if is_private && !allow_in_priv {
            return false;
        }
        let now = current_unix_timestamp();
        self.inner.read(|store| {
            let from_priv = is_private
                .then(|| store.private_overlay.get("x.com"))
                .flatten()
                .and_then(|m| m.get("auth_token"))
                .filter(|c| !c.value.trim().is_empty() && !c.is_expired(now));
            if from_priv.is_some() {
                return true;
            }
            store
                .origins
                .get("x.com")
                .and_then(|j| j.cookies.get("auth_token"))
                .is_some_and(|c| !c.value.trim().is_empty() && !c.is_expired(now))
        })
    }

    pub fn logged_in_twid(&self, is_private: bool) -> Option<String> {
        let allow_in_priv = self.inner.use_account_cookies_in_private_tabs();
        if is_private && !allow_in_priv {
            return None;
        }
        let now = current_unix_timestamp();
        let raw_twid = self.inner.read(|store| {
            if is_private
                && let Some(ov) = store.private_overlay.get("x.com")
                && let Some(c) = ov.get("twid")
                && !c.value.trim().is_empty()
                && !c.is_expired(now)
            {
                return Some(c.value.clone());
            }
            store
                .origins
                .get("x.com")
                .and_then(|j| j.cookies.get("twid"))
                .filter(|c| !c.value.trim().is_empty() && !c.is_expired(now))
                .map(|c| c.value.clone())
        })?;
        let decoded = decode_percent_ascii(raw_twid.trim().trim_matches('"'));
        let digits = decoded
            .strip_prefix("u=")
            .unwrap_or(&decoded)
            .trim()
            .to_string();
        (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then_some(digits)
    }

    pub fn user_agent(&self, is_private: bool) -> String {
        let home_url = XEndpoints::default().web_home_url();
        self.inner
            .effective_user_agent_for_url(&home_url, is_private)
    }

    /// Builds outgoing session headers (`Cookie`, `x-csrf-token`, and `User-Agent`) for `url`
    /// when `url` belongs to an authenticated X origin and an active `auth_token` session is
    /// permitted under `is_private`.
    pub fn session_headers_for_url(
        &self,
        url: &str,
        endpoints: &XEndpoints,
        is_private: bool,
    ) -> Option<XSessionHeaders> {
        if !endpoints.is_session_cookie_origin(url) {
            return None;
        }
        let allow_in_priv = self.inner.use_account_cookies_in_private_tabs();
        if is_private && !allow_in_priv {
            return None;
        }

        let now = current_unix_timestamp();
        let specs = x_cookie_domain_specs();
        let cookies_map: BTreeMap<String, String> = self.inner.read(|store| {
            let mut map = BTreeMap::new();
            let mut keys: Vec<&String> = store
                .origins
                .keys()
                .filter(|k| specs.iter().any(|s| s.matches_host(k)))
                .collect();
            keys.sort_by_key(|k| usize::from(*k == "x.com"));

            for key in keys {
                if let Some(jar) = store.origins.get(key) {
                    for &allowed in X_ALLOWED_SESSION_COOKIES {
                        if let Some(c) = jar.cookies.get(allowed)
                            && !c.value.trim().is_empty()
                            && !c.is_expired(now)
                        {
                            map.insert(allowed.to_string(), c.value.trim().to_string());
                        }
                    }
                }
            }

            if is_private {
                for (key, ov) in &store.private_overlay {
                    if specs.iter().any(|s| s.matches_host(key)) {
                        for &allowed in X_ALLOWED_SESSION_COOKIES {
                            if let Some(c) = ov.get(allowed) {
                                if c.value.trim().is_empty() || c.is_expired(now) {
                                    map.remove(allowed);
                                } else {
                                    map.insert(allowed.to_string(), c.value.trim().to_string());
                                }
                            }
                        }
                    }
                }
            }
            map
        });

        let auth_token = cookies_map.get("auth_token")?.trim();
        if auth_token.is_empty() {
            return None;
        }

        let mut ordered_pairs = Vec::with_capacity(X_ALLOWED_SESSION_COOKIES.len());
        for &name in X_ALLOWED_SESSION_COOKIES {
            if let Some(val) = cookies_map.get(name)
                && !val.is_empty()
            {
                ordered_pairs.push(format!("{name}={val}"));
            }
        }
        if ordered_pairs.is_empty() {
            return None;
        }

        let csrf_token = cookies_map
            .get("ct0")
            .cloned()
            .filter(|v| !v.trim().is_empty());
        let user_agent = self.user_agent(is_private);

        Some(XSessionHeaders {
            cookie_header: ordered_pairs.join("; "),
            csrf_token,
            user_agent,
        })
    }

    /// Exports allowlisted `.x.com` session cookies in Netscape `cookies.txt` format scoped
    /// strictly to `.x.com` so `yt-dlp` authenticates X API/syndication calls when permitted
    /// under `is_private` without ever sending `.x.com` cookies to `twimg.com` CDN hosts.
    pub fn netscape_cookies_txt(&self, is_private: bool) -> Option<String> {
        let allow_in_priv = self.inner.use_account_cookies_in_private_tabs();
        if is_private && !allow_in_priv {
            return None;
        }
        let now = current_unix_timestamp();
        let specs = x_cookie_domain_specs();
        let cookies_map: BTreeMap<String, String> = self.inner.read(|store| {
            let mut map = BTreeMap::new();
            let mut keys: Vec<&String> = store
                .origins
                .keys()
                .filter(|k| specs.iter().any(|s| s.matches_host(k)))
                .collect();
            keys.sort_by_key(|k| usize::from(*k == "x.com"));
            for key in keys {
                if let Some(jar) = store.origins.get(key) {
                    for &allowed in X_ALLOWED_SESSION_COOKIES {
                        if let Some(c) = jar.cookies.get(allowed)
                            && !c.value.trim().is_empty()
                            && !c.is_expired(now)
                        {
                            map.insert(allowed.to_string(), c.value.trim().to_string());
                        }
                    }
                }
            }
            if is_private {
                for (key, ov) in &store.private_overlay {
                    if specs.iter().any(|s| s.matches_host(key)) {
                        for &allowed in X_ALLOWED_SESSION_COOKIES {
                            if let Some(c) = ov.get(allowed) {
                                if c.value.trim().is_empty() || c.is_expired(now) {
                                    map.remove(allowed);
                                } else {
                                    map.insert(allowed.to_string(), c.value.trim().to_string());
                                }
                            }
                        }
                    }
                }
            }
            map
        });

        let auth_token = cookies_map.get("auth_token")?.trim();
        if auth_token.is_empty() {
            return None;
        }
        let mut out = String::from("# Netscape HTTP Cookie File\n");
        for &name in X_ALLOWED_SESSION_COOKIES {
            if let Some(val) = cookies_map.get(name)
                && !val.is_empty()
                && !val.contains(['\n', '\r', '\t'])
            {
                let secure_str = if name == "lang" { "FALSE" } else { "TRUE" };
                out.push_str(&format!(
                    ".x.com\tTRUE\t/\t{secure_str}\t0\t{name}\t{val}\n"
                ));
            }
        }
        Some(out)
    }

    /// Ingests `Set-Cookie` headers from an X API/web response, immediately deduplicating and
    /// rotating `ct0` (while discarding non-allowlisted `cf_clearance` / `__cf_bm` cookies) so
    /// subsequent requests mirror the rotated `ct0` in `x-csrf-token`.
    pub fn ingest_response_set_cookies(
        &self,
        url: &str,
        set_cookies: &[String],
        is_successful: bool,
        is_private: bool,
        is_sandboxed: bool,
    ) -> bool {
        if set_cookies.is_empty() {
            return false;
        }
        let filtered: Vec<String> = set_cookies
            .iter()
            .filter(|raw| {
                let first_pair = raw.split(';').next().unwrap_or("");
                let name = first_pair.split('=').next().unwrap_or("").trim();
                is_allowed_session_cookie(name)
            })
            .cloned()
            .collect();
        if filtered.is_empty() {
            return false;
        }
        // Ingest against canonical X web home URL so Secure `.x.com` Set-Cookie headers
        // apply identically in both production HTTPS and `http://127.0.0.1:<port>` loopback tests.
        let _ = url;
        let canonical_home = XEndpoints::default().web_home_url();
        let changed = self.inner.ingest_set_cookie_headers_for_url(
            &canonical_home,
            &filtered,
            is_successful,
            is_private,
        );
        self.normalize_in_place();
        if changed && !is_private {
            self.inner.save_nonblocking(is_sandboxed);
        }
        changed
    }
}
