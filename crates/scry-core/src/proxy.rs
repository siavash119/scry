//! Network proxy routing domain model ([`ProxyMode`], [`ProxyPolicy`], [`NetworkProxySettings`]),
//! strict proxy URL validation, credential redaction, CLI `--proxy` parsing, and subprocess
//! (`yt-dlp` / external media player) proxy propagation helpers.

use std::collections::BTreeMap;
use std::net::Ipv6Addr;

use serde::{Deserialize, Serialize};

/// Supported proxy URL schemes for [`ProxyMode::Manual`].
pub const SUPPORTED_PROXY_SCHEMES: &[&str] = &["http", "https", "socks5", "socks5h"];

/// Routing mode governing how outbound HTTP/media traffic connects to remote origins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyMode {
    /// Inherit operating-system / shell environment proxy variables (`HTTP_PROXY`, `HTTPS_PROXY`,
    /// `ALL_PROXY`, `NO_PROXY`).
    #[default]
    System,
    /// Connect directly and ignore any system/environment proxy variables.
    Direct,
    /// Route traffic through an explicit proxy URL (`http://`, `https://`, `socks5://`, or
    /// `socks5h://`) with an optional `no_proxy` bypass list, failing closed if unreachable.
    Manual,
}

impl ProxyMode {
    pub const ALL: [Self; 3] = [Self::System, Self::Direct, Self::Manual];

    pub const fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Direct => "direct",
            Self::Manual => "manual",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Direct => "Direct (No Proxy)",
            Self::Manual => "Manual",
        }
    }
}

/// A single network routing policy (`System`, `Direct`, or `Manual` with an explicit proxy URL
/// and optional `no_proxy` bypass list).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProxyPolicy {
    #[serde(default)]
    pub mode: ProxyMode,
    /// Explicit proxy URL used when `mode == ProxyMode::Manual`
    /// (`http://`, `https://`, `socks5://`, or `socks5h://`, with optional `user:pass@`).
    #[serde(default)]
    pub url: String,
    /// Optional comma-separated host/CIDR bypass list (same syntax as `NO_PROXY`), used in
    /// `Manual` mode.
    #[serde(default)]
    pub no_proxy: String,
}

impl ProxyPolicy {
    /// Returns a [`ProxyMode::System`] policy.
    pub fn system() -> Self {
        Self {
            mode: ProxyMode::System,
            url: String::new(),
            no_proxy: String::new(),
        }
    }

    /// Returns a [`ProxyMode::Direct`] policy.
    pub fn direct() -> Self {
        Self {
            mode: ProxyMode::Direct,
            url: String::new(),
            no_proxy: String::new(),
        }
    }

    /// Returns a [`ProxyMode::Manual`] policy with the given URL and optional `no_proxy` list.
    pub fn manual(url: impl Into<String>, no_proxy: impl Into<String>) -> Self {
        Self {
            mode: ProxyMode::Manual,
            url: url.into(),
            no_proxy: no_proxy.into(),
        }
        .normalized()
    }

    /// Strips CR/LF control characters and trims surrounding whitespace from `url` and `no_proxy`.
    pub fn normalized(mut self) -> Self {
        self.url = strip_newlines_and_trim(&self.url);
        self.no_proxy = strip_newlines_and_trim(&self.no_proxy);
        self
    }

    /// Validates this policy.
    ///
    /// `System` and `Direct` always succeed. `Manual` requires a syntactically valid proxy URL
    /// using `http://`, `https://`, `socks5://`, or `socks5h://` with a non-empty host and valid
    /// optional port (`1..=65535`). Error messages always redact any embedded `user:pass@`
    /// credentials.
    pub fn validate(&self) -> Result<(), String> {
        if self.mode != ProxyMode::Manual {
            return Ok(());
        }
        if self.no_proxy.contains('\r') || self.no_proxy.contains('\n') {
            return Err("Manual proxy bypass list (no_proxy) cannot contain newlines".to_string());
        }
        let raw = self.url.trim();
        if raw.is_empty() {
            return Err("Manual proxy URL cannot be empty".to_string());
        }
        let safe = redact_proxy_url(raw);
        if raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(format!(
                "Invalid proxy URL '{safe}': must not contain whitespace or control characters"
            ));
        }
        let Some((scheme, rest)) = raw.split_once("://") else {
            return Err(format!(
                "Invalid proxy URL '{safe}': missing scheme (expected http://, https://, socks5://, or socks5h://)"
            ));
        };
        let scheme_lower = scheme.to_ascii_lowercase();
        if !SUPPORTED_PROXY_SCHEMES.contains(&scheme_lower.as_str()) {
            return Err(format!(
                "Unsupported proxy scheme '{scheme}' in '{safe}' (expected http, https, socks5, or socks5h)"
            ));
        }
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if authority.is_empty() {
            return Err(format!("Invalid proxy URL '{safe}': missing host"));
        }
        let host_port = match authority.rsplit_once('@') {
            Some((_userinfo, hp)) => hp,
            None => authority,
        };
        if host_port.is_empty() {
            return Err(format!("Invalid proxy URL '{safe}': missing host"));
        }
        validate_host_port(host_port, &safe)?;
        Ok(())
    }

    /// Returns a human-readable summary of this policy with any embedded `user:pass@` credentials
    /// replaced by `***@`.
    pub fn redacted_display(&self) -> String {
        match self.mode {
            ProxyMode::System => "System".to_string(),
            ProxyMode::Direct => "Direct".to_string(),
            ProxyMode::Manual => {
                let trimmed = self.url.trim();
                if trimmed.is_empty() {
                    "Manual (unset)".to_string()
                } else {
                    redact_proxy_url(trimmed)
                }
            }
        }
    }

    /// Parses a CLI `--proxy <url|direct|system>` value into a validated [`ProxyPolicy`].
    pub fn parse_cli_override(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(
                "Proxy value cannot be empty (expected 'system', 'direct', or a proxy URL)"
                    .to_string(),
            );
        }
        if trimmed.eq_ignore_ascii_case("system") {
            return Ok(Self::system());
        }
        if trimmed.eq_ignore_ascii_case("direct") {
            return Ok(Self::direct());
        }
        let policy = Self::manual(trimmed, "");
        policy.validate()?;
        Ok(policy)
    }

    /// Returns the `--proxy` argument value to pass to `yt-dlp`:
    /// - `System` → `None` (inherit environment)
    /// - `Direct` → `Some("")` (`yt-dlp --proxy ""` disables proxy)
    /// - `Manual` → `Some(url)` when non-empty
    pub fn yt_dlp_proxy_arg(&self) -> Option<String> {
        match self.mode {
            ProxyMode::System => None,
            ProxyMode::Direct => Some(String::new()),
            ProxyMode::Manual => {
                let trimmed = self.url.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
        }
    }

    /// Returns environment variable overrides (`(KEY, Some(value))` to set, `(KEY, None)` to
    /// remove) for spawned external media players and helper subprocesses:
    /// - `System` → empty (inherit process environment unchanged)
    /// - `Direct` → remove `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY` (both cases)
    /// - `Manual` → set `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` (both cases) to `url`, and set
    ///   or clear `NO_PROXY`/`no_proxy` according to `self.no_proxy`.
    pub fn child_env_overrides(&self) -> Vec<(&'static str, Option<String>)> {
        match self.mode {
            ProxyMode::System => Vec::new(),
            ProxyMode::Direct => vec![
                ("HTTP_PROXY", None),
                ("HTTPS_PROXY", None),
                ("ALL_PROXY", None),
                ("NO_PROXY", None),
                ("http_proxy", None),
                ("https_proxy", None),
                ("all_proxy", None),
                ("no_proxy", None),
            ],
            ProxyMode::Manual => {
                let url = self.url.trim();
                if url.is_empty() {
                    return Vec::new();
                }
                let url_val = Some(url.to_string());
                let no_proxy_val = {
                    let np = self.no_proxy.trim();
                    if np.is_empty() {
                        None
                    } else {
                        Some(np.to_string())
                    }
                };
                vec![
                    ("HTTP_PROXY", url_val.clone()),
                    ("HTTPS_PROXY", url_val.clone()),
                    ("ALL_PROXY", url_val.clone()),
                    ("NO_PROXY", no_proxy_val.clone()),
                    ("http_proxy", url_val.clone()),
                    ("https_proxy", url_val.clone()),
                    ("all_proxy", url_val),
                    ("no_proxy", no_proxy_val),
                ]
            }
        }
    }
}

/// Global [`ProxyPolicy`] plus optional per-`ViewPlugin` overrides persisted in `ShellSettings`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NetworkProxySettings {
    #[serde(default)]
    pub global: ProxyPolicy,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_overrides: BTreeMap<String, ProxyPolicy>,
}

impl NetworkProxySettings {
    /// Normalizes the global policy and all per-plugin overrides, dropping empty plugin IDs.
    pub fn normalized(mut self) -> Self {
        self.global = self.global.normalized();
        let mut cleaned = BTreeMap::new();
        for (k, v) in self.plugin_overrides {
            let key = k.trim().to_string();
            if !key.is_empty() {
                cleaned.insert(key, v.normalized());
            }
        }
        self.plugin_overrides = cleaned;
        self
    }

    /// Sets or removes (`None` = inherit global) a per-plugin [`ProxyPolicy`] override.
    pub fn set_plugin_override(
        &mut self,
        plugin_id: impl Into<String>,
        policy: Option<ProxyPolicy>,
    ) {
        let key = plugin_id.into().trim().to_string();
        if key.is_empty() {
            return;
        }
        match policy {
            Some(p) => {
                self.plugin_overrides.insert(key, p.normalized());
            }
            None => {
                self.plugin_overrides.remove(&key);
            }
        }
    }

    /// Resolves the saved [`ProxyPolicy`] for `plugin_id` (per-plugin override if set, else
    /// `self.global`).
    pub fn resolve_for_plugin(&self, plugin_id: &str) -> &ProxyPolicy {
        self.plugin_overrides.get(plugin_id).unwrap_or(&self.global)
    }

    /// Resolves the effective [`ProxyPolicy`] for `plugin_id`, applying an optional ephemeral CLI
    /// `--proxy` override on top of `self.global` while preserving explicit per-plugin overrides.
    pub fn effective_for_plugin<'a>(
        &'a self,
        plugin_id: &str,
        cli_override: Option<&'a ProxyPolicy>,
    ) -> &'a ProxyPolicy {
        if let Some(plugin_policy) = self.plugin_overrides.get(plugin_id) {
            plugin_policy
        } else if let Some(cli) = cli_override {
            cli
        } else {
            &self.global
        }
    }
}

/// Splits a cleaned URL into `(scheme, userinfo, host_port, suffix)` when an `@` userinfo
/// segment is present in the authority.
fn split_url_userinfo(cleaned: &str) -> Option<(&str, &str, &str, &str)> {
    let (scheme, rest) = cleaned.split_once("://")?;
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, suffix) = rest.split_at(authority_end);
    let (userinfo, host_port) = authority.rsplit_once('@')?;
    Some((scheme, userinfo, host_port, suffix))
}

/// Redacts embedded `user:pass@` credentials in a proxy URL (`http://alice:s3cr3t@proxy.local:8080`
/// → `http://***@proxy.local:8080`).
pub fn redact_proxy_url(raw: &str) -> String {
    let cleaned = strip_newlines_and_trim(raw);
    if let Some((scheme, _, host_port, suffix)) = split_url_userinfo(&cleaned) {
        return format!("{scheme}://***@{host_port}{suffix}");
    }
    cleaned
}

/// Strips embedded `user:pass@` credentials from a proxy URL for portable export
/// (`http://alice:s3cr3t@proxy.local:8080` → `http://proxy.local:8080`), preserving scheme, host,
/// port, and suffix without leaking credentials.
pub fn strip_proxy_credentials(raw: &str) -> String {
    let cleaned = strip_newlines_and_trim(raw);
    if let Some((scheme, _, host_port, suffix)) = split_url_userinfo(&cleaned) {
        return format!("{scheme}://{host_port}{suffix}");
    }
    cleaned
}

/// Scrubs any inline `<scheme>://<userinfo>@<host>` occurrences from an arbitrary error string
/// (covering `http://`, `https://`, `socks5://`, `socks5h://` even when `proxy_url` is unknown).
fn scrub_inline_proxy_credentials(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("://") {
        let after_scheme = &rest[pos + 3..];
        let auth_end = after_scheme
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '#' | '\'' | '"' | ')' | ']' | ',' | ';'))
            .unwrap_or(after_scheme.len());
        let authority = &after_scheme[..auth_end];
        if let Some((_, host_port)) = authority.rsplit_once('@') {
            out.push_str(&rest[..pos + 3]);
            out.push_str("***@");
            out.push_str(host_port);
            rest = &after_scheme[auth_end..];
        } else {
            out.push_str(&rest[..pos + 3]);
            rest = after_scheme;
        }
    }
    out.push_str(rest);
    out
}

/// Redacts any occurrences of `proxy_url` (and its embedded `userinfo@` segment, if present)
/// as well as any inline `scheme://userinfo@host` URLs inside a transport or builder error string
/// so credentials never leak into logs or UI banners.
pub fn redact_proxy_error(raw_error: &str, proxy_url: &str) -> String {
    let mut out = raw_error.to_string();
    let trimmed_url = proxy_url.trim();
    if !trimmed_url.is_empty() {
        let redacted_url = redact_proxy_url(trimmed_url);
        out = out.replace(trimmed_url, &redacted_url);
        if let Some((_, userinfo, _, _)) = split_url_userinfo(trimmed_url)
            && !userinfo.is_empty()
        {
            out = out.replace(&format!("{userinfo}@"), "***@");
            if let Some((_, pass)) = userinfo.split_once(':')
                && !pass.is_empty()
            {
                out = out.replace(pass, "***");
            }
        }
    }
    scrub_inline_proxy_credentials(&out)
}

fn strip_newlines_and_trim(raw: &str) -> String {
    raw.chars()
        .filter(|&c| c != '\r' && c != '\n')
        .collect::<String>()
        .trim()
        .to_string()
}

fn validate_host_port(host_port: &str, safe_url: &str) -> Result<(), String> {
    if let Some(after_open) = host_port.strip_prefix('[') {
        let Some((ipv6_str, port_part)) = after_open.split_once(']') else {
            return Err(format!(
                "Invalid proxy URL '{safe_url}': unclosed IPv6 bracket"
            ));
        };
        if ipv6_str.is_empty() {
            return Err(format!(
                "Invalid proxy URL '{safe_url}': empty IPv6 address"
            ));
        }
        // Strip optional zone ID (`%eth0`) before parsing IPv6 literal.
        let addr_only = ipv6_str.split('%').next().unwrap_or(ipv6_str);
        if addr_only.parse::<Ipv6Addr>().is_err() {
            return Err(format!(
                "Invalid proxy URL '{safe_url}': invalid IPv6 host"
            ));
        }
        if !port_part.is_empty() {
            let Some(port_digits) = port_part.strip_prefix(':') else {
                return Err(format!(
                    "Invalid proxy URL '{safe_url}': unexpected characters after IPv6 host"
                ));
            };
            validate_port(port_digits, safe_url)?;
        }
        return Ok(());
    }

    let (host, port_opt) = match host_port.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (host_port, None),
    };
    if host.is_empty() {
        return Err(format!("Invalid proxy URL '{safe_url}': missing host"));
    }
    if host
        .chars()
        .any(|c| matches!(c, '[' | ']' | '@' | '/' | '?' | '#' | ':'))
    {
        return Err(format!(
            "Invalid proxy URL '{safe_url}': invalid characters in host"
        ));
    }
    if let Some(port_digits) = port_opt {
        validate_port(port_digits, safe_url)?;
    }
    Ok(())
}

fn validate_port(port_digits: &str, safe_url: &str) -> Result<(), String> {
    if port_digits.is_empty() {
        return Err(format!("Invalid proxy URL '{safe_url}': empty port"));
    }
    match port_digits.parse::<u16>() {
        Ok(0) => Err(format!(
            "Invalid proxy URL '{safe_url}': port must be between 1 and 65535"
        )),
        Ok(_) => Ok(()),
        Err(_) => Err(format!(
            "Invalid proxy URL '{safe_url}': invalid port '{port_digits}'"
        )),
    }
}

/// Extracts any `--proxy <URL|direct|system>` / `--proxy=<URL|direct|system>` options occurring
/// before `--`, returning `(proxy_override, remaining_args)`.
///
/// Validates the value via [`ProxyPolicy::parse_cli_override`] and returns a credential-redacted
/// error message when missing or invalid.
pub fn strip_proxy_args<I, S>(args: I) -> Result<(Option<ProxyPolicy>, Vec<String>), String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    let mut proxy_override: Option<ProxyPolicy> = None;
    let mut rest = Vec::with_capacity(raw.len());
    let mut idx = 0;
    while idx < raw.len() {
        let arg = raw[idx].as_str();
        if arg == "--" {
            rest.extend_from_slice(&raw[idx..]);
            break;
        } else if arg == "--proxy" {
            let Some(val) = raw.get(idx + 1) else {
                return Err("Missing value for --proxy <url|direct|system>".to_string());
            };
            proxy_override = Some(ProxyPolicy::parse_cli_override(val)?);
            idx += 2;
            continue;
        } else if let Some(val) = arg.strip_prefix("--proxy=") {
            proxy_override = Some(ProxyPolicy::parse_cli_override(val)?);
            idx += 1;
            continue;
        }
        rest.push(raw[idx].clone());
        idx += 1;
    }
    Ok((proxy_override, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_proxy_policy_validation_accepts_supported_schemes_and_rejects_invalid() {
        for valid in [
            "http://127.0.0.1:8080",
            "https://proxy.example.com:8443",
            "socks5://127.0.0.1:1080",
            "socks5h://127.0.0.1:9050",
            "HTTP://alice:s3cr3t@proxy.local:8080",
            "socks5h://[::1]:9050",
            "http://proxy.internal",
        ] {
            let p = ProxyPolicy::manual(valid, "");
            assert!(
                p.validate().is_ok(),
                "expected valid proxy URL '{valid}', got: {:?}",
                p.validate()
            );
        }

        // System and Direct always validate even if url is empty or garbage.
        assert!(ProxyPolicy::system().validate().is_ok());
        assert!(ProxyPolicy::direct().validate().is_ok());

        for invalid in [
            "",
            "   ",
            "ftp://127.0.0.1:21",
            "socks4://127.0.0.1:1080",
            "127.0.0.1:8080",
            "http://",
            "http://:8080",
            "http://user:pass@",
            "http://proxy.local:0",
            "http://proxy.local:99999",
            "http://proxy.local:notaport",
            "http://[::1",
            "http://[not-ipv6]:8080",
            "http://proxy local:8080",
        ] {
            let p = ProxyPolicy::manual(invalid, "");
            assert!(
                p.validate().is_err(),
                "expected invalid proxy URL '{invalid}' to be rejected"
            );
        }
    }

    #[test]
    fn test_proxy_credential_redaction_in_display_and_errors() {
        assert_eq!(
            redact_proxy_url("http://alice:s3cr3t@proxy.local:8080"),
            "http://***@proxy.local:8080"
        );
        assert_eq!(
            redact_proxy_url("socks5h://user:p@ss:word@127.0.0.1:9050/"),
            "socks5h://***@127.0.0.1:9050/"
        );
        assert_eq!(
            redact_proxy_url("http://127.0.0.1:8080"),
            "http://127.0.0.1:8080"
        );

        let policy = ProxyPolicy::manual("http://alice:s3cr3t@proxy.local:8080", "");
        assert_eq!(policy.redacted_display(), "http://***@proxy.local:8080");
        assert!(!policy.redacted_display().contains("s3cr3t"));
        assert!(!policy.redacted_display().contains("alice"));

        let bad = ProxyPolicy::manual("ftp://alice:s3cr3t@proxy.local:8080", "");
        let err = bad.validate().expect_err("ftp must fail");
        assert!(
            !err.contains("s3cr3t") && !err.contains("alice"),
            "validation error must redact credentials, got: {err}"
        );
        assert!(err.contains("ftp://***@proxy.local:8080"));

        let redacted_err = redact_proxy_error(
            "connect error via http://alice:s3cr3t@proxy.local:8080 (auth s3cr3t failed)",
            "http://alice:s3cr3t@proxy.local:8080",
        );
        assert!(!redacted_err.contains("s3cr3t"));
        assert!(!redacted_err.contains("alice"));
        assert!(redacted_err.contains("http://***@proxy.local:8080"));
    }

    #[test]
    fn test_parse_cli_override_values() {
        assert_eq!(
            ProxyPolicy::parse_cli_override("direct").expect("direct"),
            ProxyPolicy::direct()
        );
        assert_eq!(
            ProxyPolicy::parse_cli_override("SYSTEM").expect("system"),
            ProxyPolicy::system()
        );
        assert_eq!(
            ProxyPolicy::parse_cli_override("socks5h://127.0.0.1:9050").expect("socks5h"),
            ProxyPolicy::manual("socks5h://127.0.0.1:9050", "")
        );
        assert!(ProxyPolicy::parse_cli_override("").is_err());
        assert!(ProxyPolicy::parse_cli_override("ftp://proxy.local:21").is_err());
        assert!(ProxyPolicy::parse_cli_override("not-a-proxy").is_err());
    }

    #[test]
    fn test_yt_dlp_proxy_arg_and_child_env_overrides() {
        // System: inherit environment untouched
        let sys = ProxyPolicy::system();
        assert_eq!(sys.yt_dlp_proxy_arg(), None);
        assert!(sys.child_env_overrides().is_empty());

        // Direct: pass empty string to yt-dlp and clear all proxy env vars
        let direct = ProxyPolicy::direct();
        assert_eq!(direct.yt_dlp_proxy_arg(), Some(String::new()));
        let direct_env = direct.child_env_overrides();
        assert!(direct_env.contains(&("HTTP_PROXY", None)));
        assert!(direct_env.contains(&("HTTPS_PROXY", None)));
        assert!(direct_env.contains(&("ALL_PROXY", None)));
        assert!(direct_env.contains(&("NO_PROXY", None)));
        assert!(direct_env.contains(&("http_proxy", None)));

        // Manual: pass explicit URL and set env vars + no_proxy
        let manual = ProxyPolicy::manual("socks5h://127.0.0.1:9050", "localhost,127.0.0.1");
        assert_eq!(
            manual.yt_dlp_proxy_arg(),
            Some("socks5h://127.0.0.1:9050".to_string())
        );
        let manual_env = manual.child_env_overrides();
        assert!(manual_env.contains(&(
            "HTTP_PROXY",
            Some("socks5h://127.0.0.1:9050".to_string())
        )));
        assert!(manual_env.contains(&(
            "HTTPS_PROXY",
            Some("socks5h://127.0.0.1:9050".to_string())
        )));
        assert!(manual_env.contains(&(
            "ALL_PROXY",
            Some("socks5h://127.0.0.1:9050".to_string())
        )));
        assert!(manual_env.contains(&("NO_PROXY", Some("localhost,127.0.0.1".to_string()))));

        // Manual with empty no_proxy clears inherited NO_PROXY
        let manual_no_bypass = ProxyPolicy::manual("http://127.0.0.1:8080", "");
        assert!(manual_no_bypass.child_env_overrides().contains(&("NO_PROXY", None)));
    }

    #[test]
    fn test_network_proxy_settings_resolution_and_cli_precedence() {
        let mut settings = NetworkProxySettings {
            global: ProxyPolicy::manual("http://127.0.0.1:8080", ""),
            plugin_overrides: BTreeMap::new(),
        };
        settings.set_plugin_override("rss", Some(ProxyPolicy::direct()));

        assert_eq!(
            settings.resolve_for_plugin("chan"),
            &ProxyPolicy::manual("http://127.0.0.1:8080", "")
        );
        assert_eq!(settings.resolve_for_plugin("rss"), &ProxyPolicy::direct());

        // CLI override takes precedence over global for plugins without explicit per-plugin overrides,
        // while preserving explicit per-plugin overrides.
        let cli = ProxyPolicy::manual("socks5h://127.0.0.1:9050", "");
        assert_eq!(settings.effective_for_plugin("chan", Some(&cli)), &cli);
        assert_eq!(
            settings.effective_for_plugin("rss", Some(&cli)),
            &ProxyPolicy::direct()
        );
        assert_eq!(
            settings.effective_for_plugin("chan", None),
            &ProxyPolicy::manual("http://127.0.0.1:8080", "")
        );

        // Removing per-plugin override falls back to CLI override or global.
        settings.set_plugin_override("rss", None);
        assert_eq!(settings.effective_for_plugin("rss", Some(&cli)), &cli);
        assert_eq!(
            settings.resolve_for_plugin("rss"),
            &ProxyPolicy::manual("http://127.0.0.1:8080", "")
        );
    }

    #[test]
    fn test_strip_proxy_args_parses_redacts_and_stops_at_double_dash() {
        let (policy, rest) = strip_proxy_args(["--proxy", "direct", "https://example.test"])
            .expect("strip --proxy direct");
        assert_eq!(policy, Some(ProxyPolicy::direct()));
        assert_eq!(rest, vec!["https://example.test"]);

        let (policy_eq, rest_eq) =
            strip_proxy_args(["--proxy=socks5h://127.0.0.1:9050", "download", "url"])
                .expect("strip --proxy=socks5h");
        assert_eq!(
            policy_eq,
            Some(ProxyPolicy::manual("socks5h://127.0.0.1:9050", ""))
        );
        assert_eq!(rest_eq, vec!["download", "url"]);

        let (policy_after_dd, rest_after_dd) =
            strip_proxy_args(["--", "--proxy", "direct"]).expect("stop at --");
        assert_eq!(policy_after_dd, None);
        assert_eq!(rest_after_dd, vec!["--", "--proxy", "direct"]);

        assert!(strip_proxy_args(["--proxy"]).is_err());

        let err = strip_proxy_args(["--proxy", "ftp://alice:topsecret42@proxy.test:21"])
            .expect_err("ftp proxy must fail");
        assert!(
            !err.contains("topsecret42"),
            "invalid --proxy error must redact password, got: {err}"
        );
        assert!(err.contains("***@"), "expected redacted marker in: {err}");
    }
}
