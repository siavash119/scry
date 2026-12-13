//! Pure domain logic for `ExtraFlag` (`Extra-Flags-for-4chan` API v2): board scope, segment
//! sanitization, HTTPS URL validation, percent-encoded asset URLs, local cache paths, and
//! exponential backoff state.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::model::soundpost::is_non_public_ip;

/// Default Extra Flags API v2 base URL.
pub const DEFAULT_EXTRA_FLAGS_API_BASE: &str = "https://api.flagtism.com";

/// Default Extra Flags PNG and `flag_list.txt` asset base URL.
pub const DEFAULT_EXTRA_FLAGS_ASSETS_BASE: &str =
    "https://raw.githubusercontent.com/flaghunters/Extra-Flags-for-4chan/master/flags/";

/// 4chan boards supported by Extra-Flags-for-4chan.
pub const EXTRA_FLAGS_SUPPORTED_BOARDS: &[&str] = &["int", "sp", "pol", "bant"];

/// Region divider used by `get_flags_api2.php` and `post_flag_api2.php`.
pub const EXTRA_FLAGS_REGION_DIVIDER: &str = "||";

/// Maximum region hierarchy depth accepted from untrusted server responses.
pub const EXTRA_FLAGS_MAX_DEPTH: usize = 8;

/// Maximum UTF-8 byte length of a single region segment.
pub const EXTRA_FLAGS_MAX_SEGMENT_LEN: usize = 128;

/// Unanswered posts younger than this window (in seconds) stay eligible for one re-query on the
/// next refresh to absorb the poster's `post_flag_api2.php` race.
pub const EXTRA_FLAGS_REQUERY_WINDOW_SECS: u64 = 60;

/// HTTP request timeout for Extra Flags API and asset fetches.
pub const EXTRA_FLAGS_REQUEST_TIMEOUT_SECS: u64 = 15;

/// Base backoff duration on Extra Flags API errors (5 seconds).
pub const EXTRA_FLAGS_BACKOFF_BASE_SECS: u64 = 5;

/// Maximum backoff duration on Extra Flags API errors (300 seconds / 5 minutes).
pub const EXTRA_FLAGS_BACKOFF_MAX_SECS: u64 = 300;

/// Placeholder sentinel written by `post_flag_api2.php` when a submitted segment is unknown.
const EMPTY_REGION_SENTINEL: &str = "Region empty, no flag yet or you did not set.";

/// Returns `true` when `(site_id, board_code)` is a supported 4chan Extra Flags board.
pub fn is_extra_flags_supported_board(site_id: &str, board_code: &str) -> bool {
    let site = site_id.trim();
    let is_fourchan = site.is_empty() || site.eq_ignore_ascii_case("4chan");
    if !is_fourchan {
        return false;
    }
    let board = board_code.trim().trim_matches('/');
    EXTRA_FLAGS_SUPPORTED_BOARDS
        .iter()
        .any(|b| b.eq_ignore_ascii_case(board))
}

/// Validates a single Extra Flag path segment (country or region level), rejecting empty values,
/// path traversal (`.`, `..`, `/`, `\`), control/NUL chars, and oversized strings.
pub fn is_valid_flag_segment(seg: &str) -> bool {
    let trimmed = seg.trim();
    if trimmed.is_empty()
        || trimmed.len() > EXTRA_FLAGS_MAX_SEGMENT_LEN
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_control)
    {
        return false;
    }
    true
}

/// Splits and sanitizes a `||`-delimited region string returned by `get_flags_api2.php`.
/// Returns an empty `Vec` if the string is empty, equals the server's sentinel, or contains any
/// unsafe segment.
pub fn sanitize_region_chain(raw_region: &str) -> Vec<String> {
    let trimmed = raw_region.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(EMPTY_REGION_SENTINEL) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for part in trimmed.split(EXTRA_FLAGS_REGION_DIVIDER) {
        let seg = part.trim();
        if !is_valid_flag_segment(seg) {
            return Vec::new();
        }
        out.push(seg.to_string());
        if out.len() >= EXTRA_FLAGS_MAX_DEPTH {
            break;
        }
    }
    out
}

/// Joins a sanitized region chain for storage or `post_flag_api2.php` submission.
pub fn join_region_chain(chain: &[String]) -> String {
    chain.join(EXTRA_FLAGS_REGION_DIVIDER)
}

/// Formats `regions[1..]` (excluding index 0 country) for `post_flag_api2.php`, returning `None`
/// if no Level 1 region is selected or any segment is invalid.
pub fn format_submit_regions(full_chain: &[String]) -> Option<String> {
    if full_chain.len() < 2 {
        return None;
    }
    let sub = &full_chain[1..];
    if sub.iter().any(|s| !is_valid_flag_segment(s)) {
        return None;
    }
    Some(sub.join(EXTRA_FLAGS_REGION_DIVIDER))
}

/// Percent-encodes a single URL path segment (preserving RFC 3986 unreserved characters only).
pub fn percent_encode_path_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for &b in segment.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Validates and normalizes an Extra Flags API or Assets base URL (HTTPS-only in production;
/// loopback `http://127.0.0.1:...` allowed when `allow_loopback_http` is `true` for tests).
pub fn validate_extra_flags_base_url(
    raw: &str,
    allow_loopback_http: bool,
) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Base URL must not be empty".to_string());
    }
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|e| format!("Invalid Extra Flags URL '{trimmed}': {e}"))?;
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err("Extra Flags base URL must not include query or fragment".to_string());
    }
    let scheme = parsed.scheme();
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Extra Flags URL must not contain credentials".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "Extra Flags URL is missing a host".to_string())?;
    let lower = host.to_ascii_lowercase();
    let stripped = lower.trim_start_matches('[').trim_end_matches(']');
    let is_loopback = lower == "localhost"
        || stripped
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if scheme == "http" {
        if !(allow_loopback_http && is_loopback) {
            return Err(format!(
                "Extra Flags URL must use HTTPS (got '{scheme}://{host}')"
            ));
        }
    } else if scheme != "https" {
        return Err(format!(
            "Extra Flags URL must use HTTPS (got '{scheme}://')"
        ));
    }
    if !allow_loopback_http {
        if lower == "localhost"
            || lower.ends_with(".localhost")
            || lower.ends_with(".local")
            || lower.ends_with(".internal")
        {
            return Err(format!("Extra Flags host '{host}' is blocked"));
        }
        if let Ok(ip) = stripped.parse::<std::net::IpAddr>()
            && is_non_public_ip(ip)
        {
            return Err(format!("Extra Flags IP '{host}' is blocked"));
        }
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

/// Builds the remote `.png` URL for `chain[level_idx]` under `assets_base` and `country_name`.
/// For `country_name = "United States"`, `chain = ["California", "Los Angeles"]`:
/// - `level_idx = 0` -> `<assets_base>/United%20States/California.png`
/// - `level_idx = 1` -> `<assets_base>/United%20States/California/Los%20Angeles.png`
pub fn build_flag_png_url(
    assets_base: &str,
    country_name: &str,
    chain: &[String],
    level_idx: usize,
) -> Option<String> {
    if !is_valid_flag_segment(country_name) || level_idx >= chain.len() {
        return None;
    }
    if chain[..=level_idx].iter().any(|s| !is_valid_flag_segment(s)) {
        return None;
    }
    let base = assets_base.trim().trim_end_matches('/');
    if base.is_empty() {
        return None;
    }
    let mut url = format!("{base}/{}", percent_encode_path_segment(country_name.trim()));
    for (idx, seg) in chain[..=level_idx].iter().enumerate() {
        url.push('/');
        url.push_str(&percent_encode_path_segment(seg.trim()));
        if idx == level_idx {
            url.push_str(".png");
        }
    }
    Some(url)
}

/// Builds the remote `flag_list.txt` URL for `path_segments` (empty = root countries list).
pub fn build_flag_list_url(assets_base: &str, path_segments: &[String]) -> Option<String> {
    if path_segments.iter().any(|s| !is_valid_flag_segment(s)) {
        return None;
    }
    let base = assets_base.trim().trim_end_matches('/');
    if base.is_empty() {
        return None;
    }
    let mut url = base.to_string();
    for seg in path_segments {
        url.push('/');
        url.push_str(&percent_encode_path_segment(seg.trim()));
    }
    url.push_str("/flag_list.txt");
    Some(url)
}

/// Builds a deterministic, path-traversal-safe local cache path for a flag PNG under `cache_root`.
pub fn local_flag_png_path(
    cache_root: &Path,
    country_name: &str,
    chain: &[String],
    level_idx: usize,
) -> Option<PathBuf> {
    if !is_valid_flag_segment(country_name) || level_idx >= chain.len() {
        return None;
    }
    if chain[..=level_idx].iter().any(|s| !is_valid_flag_segment(s)) {
        return None;
    }
    let mut rel = cache_root.join("flags");
    rel.push(percent_encode_path_segment(country_name.trim()));
    for (idx, seg) in chain[..=level_idx].iter().enumerate() {
        let enc = percent_encode_path_segment(seg.trim());
        if idx == level_idx {
            rel.push(format!("{enc}.png"));
        } else {
            rel.push(enc);
        }
    }
    Some(rel)
}

/// Builds a deterministic local cache path for a `flag_list.txt` file under `cache_root`.
pub fn local_flag_list_path(cache_root: &Path, path_segments: &[String]) -> Option<PathBuf> {
    if path_segments.iter().any(|s| !is_valid_flag_segment(s)) {
        return None;
    }
    let mut rel = cache_root.join("lists");
    for seg in path_segments {
        rel.push(percent_encode_path_segment(seg.trim()));
    }
    rel.push("flag_list.txt");
    Some(rel)
}

/// Parses a newline-delimited `flag_list.txt` body into deduplicated, sanitized non-empty entries.
pub fn parse_flag_list_txt(body: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in body.lines().map(str::trim) {
        if is_valid_flag_segment(line) && seen.insert(line) {
            out.push(line.to_string());
        }
    }
    out
}

/// Flexible `get_flags_api2.php` JSON row (handles `post_nr` as either string or integer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraFlagApiRow {
    pub post_no: u64,
    pub region_chain: Vec<String>,
}

/// Parses the JSON array returned by `get_flags_api2.php`.
pub fn parse_get_flags_api2_response(body: &str) -> Result<Vec<ExtraFlagApiRow>, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Invalid Extra Flags JSON: {e}"))?;
    let arr = val
        .as_array()
        .ok_or_else(|| "Extra Flags API response is not a JSON array".to_string())?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let post_no = match obj.get("post_nr") {
            Some(serde_json::Value::Number(n)) => n.as_u64(),
            Some(serde_json::Value::String(s)) => s.trim().parse::<u64>().ok(),
            _ => None,
        };
        let Some(post_no) = post_no else {
            continue;
        };
        let Some(raw_region) = obj.get("region").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let chain = sanitize_region_chain(raw_region);
        if !chain.is_empty() {
            out.push(ExtraFlagApiRow {
                post_no,
                region_chain: chain,
            });
        }
    }
    Ok(out)
}

/// Exponential backoff tracker (`5s` → `300s`) for `get_flags_api2.php` failures.
#[derive(Debug, Clone)]
pub struct ExtraFlagsBackoff {
    current_delay_secs: u64,
    next_allowed_at: Option<Instant>,
}

impl Default for ExtraFlagsBackoff {
    fn default() -> Self {
        Self {
            current_delay_secs: EXTRA_FLAGS_BACKOFF_BASE_SECS,
            next_allowed_at: None,
        }
    }
}

impl ExtraFlagsBackoff {
    pub fn can_request(&self, now: Instant) -> bool {
        self.next_allowed_at.is_none_or(|until| now >= until)
    }

    pub fn record_success(&mut self) {
        self.current_delay_secs = EXTRA_FLAGS_BACKOFF_BASE_SECS;
        self.next_allowed_at = None;
    }

    pub fn record_failure(&mut self, now: Instant) {
        let delay = self.current_delay_secs.clamp(
            EXTRA_FLAGS_BACKOFF_BASE_SECS,
            EXTRA_FLAGS_BACKOFF_MAX_SECS,
        );
        self.next_allowed_at = Some(now + Duration::from_secs(delay));
        self.current_delay_secs = (delay.saturating_mul(2)).min(EXTRA_FLAGS_BACKOFF_MAX_SECS);
    }

    pub fn current_delay_secs(&self) -> u64 {
        self.current_delay_secs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_scope_and_segment_sanitization_are_strict() {
        assert!(is_extra_flags_supported_board("4chan", "pol"));
        assert!(is_extra_flags_supported_board("4chan", "int"));
        assert!(is_extra_flags_supported_board("4chan", "sp"));
        assert!(is_extra_flags_supported_board("4chan", "bant"));
        assert!(!is_extra_flags_supported_board("4chan", "g"));
        assert!(!is_extra_flags_supported_board("8chan.moe", "pol"));

        assert_eq!(
            sanitize_region_chain("California||Los Angeles"),
            vec!["California", "Los Angeles"]
        );
        assert!(sanitize_region_chain("Region empty, no flag yet or you did not set.").is_empty());
        assert!(sanitize_region_chain("../etc||passwd").is_empty());
        assert!(sanitize_region_chain("California||a/b").is_empty());
        assert!(sanitize_region_chain("California||a\\b").is_empty());
    }

    #[test]
    fn url_and_cache_path_builders_percent_encode_unicode_and_spaces() {
        let chain = vec!["Republika Srpska".to_string(), "Istočno Sarajevo".to_string()];
        let u0 = build_flag_png_url(
            DEFAULT_EXTRA_FLAGS_ASSETS_BASE,
            "Bosnia and Herzegovina",
            &chain,
            0,
        )
        .expect("level 0 url");
        assert_eq!(
            u0,
            "https://raw.githubusercontent.com/flaghunters/Extra-Flags-for-4chan/master/flags/Bosnia%20and%20Herzegovina/Republika%20Srpska.png"
        );
        let u1 = build_flag_png_url(
            DEFAULT_EXTRA_FLAGS_ASSETS_BASE,
            "Bosnia and Herzegovina",
            &chain,
            1,
        )
        .expect("level 1 url");
        assert!(u1.ends_with("/Republika%20Srpska/Isto%C4%8Dno%20Sarajevo.png"));
    }

    #[test]
    fn parses_flexible_post_nr_and_backoff_doubles_to_300s() {
        let json = r#"[
            {"post_nr": "12345", "region": "California||Los Angeles"},
            {"post_nr": 67890, "region": "Bavaria"},
            {"post_nr": "99999", "region": "../evil"}
        ]"#;
        let rows = parse_get_flags_api2_response(json).expect("parse rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].post_no, 12345);
        assert_eq!(rows[0].region_chain, vec!["California", "Los Angeles"]);
        assert_eq!(rows[1].post_no, 67890);
        assert_eq!(rows[1].region_chain, vec!["Bavaria"]);

        let now = Instant::now();
        let mut bo = ExtraFlagsBackoff::default();
        assert!(bo.can_request(now));
        bo.record_failure(now);
        assert!(!bo.can_request(now + Duration::from_secs(4)));
        assert!(bo.can_request(now + Duration::from_secs(5)));
        assert_eq!(bo.current_delay_secs(), 10);
        bo.record_success();
        assert_eq!(bo.current_delay_secs(), 5);
    }
}
