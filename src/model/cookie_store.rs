use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Persistent cookie jar for imageboard authentication (`pass_id`, `pass_enabled`, `4chan_pass`, `cf_clearance`, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CookieStore {
    pub cookies: BTreeMap<String, String>,
    #[serde(default)]
    pub captcha_ticket: Option<String>,
    #[serde(skip)]
    pub cookie_path: Option<PathBuf>,
}

impl CookieStore {
    /// Returns the default path for `cookies.json` (`dirs::data_local_dir()/rschan/cookies.json`),
    /// respecting test isolation and environment overrides.
    pub fn default_cookie_file_path(config_path: Option<&Path>) -> PathBuf {
        if let Ok(file) = std::env::var("RSCHAN_COOKIES_FILE") {
            let trimmed = file.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        if let Some(cfg) = config_path
            && let Some(parent) = cfg.parent()
        {
            return parent.join("cookies.json");
        }
        if let Ok(dir) = std::env::var("RSCHAN_CONFIG_DIR") {
            let trimmed = dir.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("cookies.json");
            }
        }
        if crate::model::settings::is_test_env()
            && std::env::var("RSCHAN_ALLOW_REAL_CONFIG_IN_TEST").is_err()
        {
            return std::env::temp_dir()
                .join(format!("rschan_test_{}", std::process::id()))
                .join("cookies.json");
        }
        if std::env::var("RSCHAN_TEST_ISOLATION").is_ok() {
            return std::env::temp_dir()
                .join(format!("rschan_test_{}", std::process::id()))
                .join("cookies.json");
        }
        Self::os_default_cookie_file_path()
    }

    /// Returns the OS-native machine-local data path (`dirs::data_local_dir()/rschan/cookies.json`).
    pub fn os_default_cookie_file_path() -> PathBuf {
        if let Some(data_dir) = dirs::data_local_dir() {
            return data_dir.join("rschan").join("cookies.json");
        }
        if let Some(home) = dirs::home_dir() {
            return home
                .join(".local")
                .join("share")
                .join("rschan")
                .join("cookies.json");
        }
        PathBuf::from("cookies.json")
    }

    /// Loads `CookieStore` from `cookies.json` or returns an empty store if missing/corrupt.
    pub fn load_or_default(config_path: Option<&Path>) -> Self {
        let path = Self::default_cookie_file_path(config_path);
        Self::load_from_path(&path)
    }

    /// Loads `CookieStore` from an explicit file path.
    pub fn load_from_path(path: &Path) -> Self {
        if let Ok(content) = std::fs::read_to_string(path)
            && let Ok(mut store) = serde_json::from_str::<Self>(&content)
        {
            store.cookie_path = Some(path.to_path_buf());
            return store;
        }
        Self {
            cookies: BTreeMap::new(),
            captcha_ticket: None,
            cookie_path: Some(path.to_path_buf()),
        }
    }

    /// Persists the cookie store to disk with `0600` permissions on Unix.
    pub fn save(&self) -> Result<(), String> {
        let path = self
            .cookie_path
            .clone()
            .unwrap_or_else(|| Self::default_cookie_file_path(None));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| e.to_string())?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }

        Ok(())
    }

    /// Returns `true` if paid 4chan Pass cookies (`pass_id` with `pass_enabled=1`) are present.
    /// Note: `4chan_pass` is 4chan's posting/email-verification cookie (`POSTING_COOKIE` in KurobaEx),
    /// not a paid 4chan Pass (`pass_id`), so users with `4chan_pass` still request `/captcha`.
    pub fn has_active_pass(&self) -> bool {
        let has_pass_id = self
            .cookies
            .get("pass_id")
            .map(|v| !v.trim().is_empty() && v != "0" && v != "deleted")
            .unwrap_or(false);
        let pass_enabled = self
            .cookies
            .get("pass_enabled")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(true);
        has_pass_id && pass_enabled
    }

    /// Returns `true` if 4chan's `4chan_pass` posting/email-verification cookie is present.
    pub fn has_posting_cookie(&self) -> bool {
        self.cookies
            .get("4chan_pass")
            .map(|v| !v.trim().is_empty() && v != "0" && v != "deleted")
            .unwrap_or(false)
    }

    /// Formats all stored cookies as an HTTP `Cookie` request header value (`k1=v1; k2=v2`).
    pub fn cookie_header_value(&self) -> Option<String> {
        if self.cookies.is_empty() {
            return None;
        }
        let parts: Vec<String> = self
            .cookies
            .iter()
            .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
            .map(|(k, v)| format!("{}={}", k.trim(), v.trim()))
            .collect();
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("; "))
        }
    }

    /// Imports a raw `Cookie:` header string, multi-line HTTP headers, or Firefox DevTools `requestHeaders` JSON.
    /// Returns `(number_of_cookies_imported, extracted_user_agent)`.
    pub fn import_headers_or_cookies(&mut self, raw: &str) -> (usize, Option<String>) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return (0, None);
        }

        // 1. Check if input is Firefox DevTools `requestHeaders` JSON (`{"requestHeaders":{"headers":[...]}}` or `{"headers":[...]}`)
        if trimmed.starts_with('{')
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
        {
            let headers_arr = val
                .get("requestHeaders")
                .and_then(|rh| rh.get("headers"))
                .and_then(|h| h.as_array())
                .or_else(|| val.get("headers").and_then(|h| h.as_array()));
            if let Some(arr) = headers_arr {
                let mut total_cookies = 0;
                let mut found_ua = None;
                for item in arr {
                    let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let value = item.get("value").and_then(|v| v.as_str()).unwrap_or("");
                    if name.eq_ignore_ascii_case("cookie") {
                        total_cookies += self.import_cookie_pairs(value);
                    } else if name.eq_ignore_ascii_case("user-agent") && !value.trim().is_empty() {
                        found_ua = Some(value.trim().to_string());
                    }
                }
                return (total_cookies, found_ua);
            }
        }

        // 2. Check if input contains multi-line HTTP headers (e.g. `Cookie: ...\nUser-Agent: ...`)
        if trimmed.contains('\n') {
            let mut total_cookies = 0;
            let mut found_ua = None;
            for line in trimmed.lines() {
                let l = line.trim();
                if let Some((h_name, h_val)) = l.split_once(':') {
                    let hn = h_name.trim();
                    let hv = h_val.trim().trim_matches('"').trim_matches('\'');
                    if hn.eq_ignore_ascii_case("cookie") {
                        total_cookies += self.import_cookie_pairs(hv);
                    } else if hn.eq_ignore_ascii_case("user-agent") && !hv.is_empty() {
                        found_ua = Some(hv.to_string());
                    }
                }
            }
            if total_cookies > 0 || found_ua.is_some() {
                return (total_cookies, found_ua);
            }
        }

        // 3. Fallback: single-line `Cookie: k1=v1; k2=v2` or `k1=v1; k2=v2`
        let count = self.import_cookie_pairs(trimmed);
        if count == 0 && !trimmed.contains('=') && !trimmed.contains(char::is_whitespace) {
            // Treat a bare single-token string (e.g. copied from DevTools Storage -> Cookies -> 4chan_pass Value)
            // as the `4chan_pass` email-verification cookie.
            let clean_val = trimmed.trim_matches('"').trim_matches('\'');
            if !clean_val.is_empty() {
                self.cookies
                    .insert("4chan_pass".to_string(), clean_val.to_string());
                return (1, None);
            }
        }
        (count, None)
    }

    /// Imports a `4chan_pass` email-verification cookie (either a bare token value from DevTools Storage,
    /// `4chan_pass=...`, `Cookie: ...`, or Firefox DevTools `requestHeaders` JSON).
    pub fn import_email_verification_or_headers(&mut self, raw: &str) -> (usize, Option<String>) {
        self.import_headers_or_cookies(raw)
    }

    /// Imports a raw `Cookie:` header string (e.g. `"cf_clearance=abc; pass_id=xyz; pass_enabled=1"`).
    /// Returns the number of cookies imported.
    pub fn import_raw_cookie_header(&mut self, raw: &str) -> usize {
        self.import_headers_or_cookies(raw).0
    }

    fn import_cookie_pairs(&mut self, raw: &str) -> usize {
        let mut count = 0;
        let cleaned = raw
            .trim()
            .strip_prefix("Cookie:")
            .or_else(|| raw.trim().strip_prefix("cookie:"))
            .unwrap_or(raw)
            .trim();
        for pair in cleaned.split(';') {
            let pair = pair.trim();
            if pair.is_empty() {
                continue;
            }
            if let Some((k, v)) = pair.split_once('=') {
                let key = k.trim();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                // Skip cookie attributes if someone pasted a Set-Cookie string
                if matches!(
                    key.to_ascii_lowercase().as_str(),
                    "path" | "domain" | "expires" | "max-age" | "samesite" | "secure" | "httponly"
                ) {
                    continue;
                }
                if matches!(
                    key.to_ascii_lowercase().as_str(),
                    "4chan-ticket" | "captcha_ticket" | "ticket"
                ) {
                    if val.is_empty() || val == "deleted" {
                        self.captcha_ticket = None;
                    } else {
                        self.captcha_ticket = Some(val.to_string());
                        count += 1;
                    }
                    continue;
                }
                if !key.is_empty() {
                    if val.is_empty() || val == "deleted" {
                        self.cookies.remove(key);
                    } else {
                        self.cookies.insert(key.to_string(), val.to_string());
                        count += 1;
                    }
                }
            }
        }
        count
    }

    /// Sets a single cookie key/value pair.
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.cookies.insert(key.into(), value.into());
    }

    /// Returns the sorted list of stored cookie names.
    pub fn cookie_names(&self) -> Vec<String> {
        self.cookies.keys().cloned().collect()
    }

    /// Ingests `Set-Cookie` header values returned by the server.
    pub fn ingest_set_cookie_headers(&mut self, set_cookies: &[String]) {
        self.ingest_response_cookies(set_cookies, true);
    }

    /// Ingests `Set-Cookie` headers from an HTTP response, following KurobaEx's Cloudflare & 4chan cookie rules:
    /// - `cf_clearance` is only updated on successful (`2xx`) responses so a 403 challenge response never overwrites a working clearance.
    /// - Session cookies (`__cf_bm`, `_tcs`) are accepted from any response (including 403 challenge responses).
    /// - `4chan_pass`, `pass_id`, `pass_enabled`, and other cookies are updated on successful responses.
    pub fn ingest_response_cookies(&mut self, set_cookies: &[String], is_successful: bool) {
        for raw_sc in set_cookies {
            let first_segment = raw_sc.split(';').next().unwrap_or("").trim();
            if let Some((k, v)) = first_segment.split_once('=') {
                let key = k.trim();
                let val = v.trim();
                if key.is_empty() {
                    continue;
                }
                if !is_successful && !matches!(key, "__cf_bm" | "_tcs") {
                    continue;
                }
                if val.is_empty() || val == "deleted" || val == "\"\"" {
                    self.cookies.remove(key);
                } else {
                    self.cookies.insert(key.to_string(), val.to_string());
                }
            }
        }
    }

    /// Updates or removes the persisted 4chan captcha `ticket` token (`LoadChan4CaptchaUseCase.updateCaptchaTicket`).
    pub fn update_captcha_ticket(&mut self, new_ticket: Option<&str>, remove_ticket: bool) {
        if remove_ticket {
            self.captcha_ticket = None;
        } else if let Some(t) = new_ticket
            && !t.trim().is_empty()
        {
            self.captcha_ticket = Some(t.trim().to_string());
        }
    }

    /// Clears all stored cookies and captcha tickets.
    pub fn clear(&mut self) {
        self.cookies.clear();
        self.captcha_ticket = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cookie_store_parse_save_and_pass_detection() {
        let tmp = std::env::temp_dir().join(format!(
            "rschan_cookie_test_{}/cookies.json",
            std::process::id()
        ));
        let mut store = CookieStore::load_from_path(&tmp);
        assert!(!store.has_active_pass());
        assert_eq!(store.cookie_header_value(), None);

        store.import_raw_cookie_header("Cookie: cf_clearance=cf123; pass_id=muh_pass; pass_enabled=1");
        assert!(store.has_active_pass());
        assert_eq!(
            store.cookie_header_value().as_deref(),
            Some("cf_clearance=cf123; pass_enabled=1; pass_id=muh_pass")
        );

        store.save().expect("Should save cookies.json");
        let reloaded = CookieStore::load_from_path(&tmp);
        assert_eq!(reloaded.cookies, store.cookies);
        assert!(reloaded.has_active_pass());

        let _ = std::fs::remove_dir_all(tmp.parent().unwrap());
    }

    #[test]
    fn test_cookie_store_imports_firefox_devtools_request_headers_json() {
        let mut store = CookieStore::default();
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
            store.cookies.get("cf_clearance").map(|s| s.as_str()),
            Some("cf_token_123")
        );
        assert_eq!(
            store.cookies.get("__cf_bm").map(|s| s.as_str()),
            Some("bm_token_456")
        );
        assert_eq!(
            store.cookies.get("_tcs").map(|s| s.as_str()),
            Some("tcs_789")
        );
    }

    #[test]
    fn test_cookie_store_os_default_uses_data_local_dir() {
        let os_path = CookieStore::os_default_cookie_file_path();
        if let Some(local_data) = dirs::data_local_dir() {
            assert_eq!(os_path, local_data.join("rschan").join("cookies.json"));
        }
        let custom_cfg = PathBuf::from("/tmp/rschan_custom_cfg_dir/settings.json");
        assert_eq!(
            CookieStore::default_cookie_file_path(Some(&custom_cfg)),
            PathBuf::from("/tmp/rschan_custom_cfg_dir/cookies.json")
        );
    }
}
