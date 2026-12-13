//! Pure `Soundpost` (`[sound=<percent-encoded-url>]`) parsing, URL normalization, and trusted-host
//! / SSRF validation for `ChanPlugin` attachments.

use std::net::IpAddr;

/// Default allowlisted third-party audio hosts matching standard imageboard Soundpost players.
pub const DEFAULT_SOUNDPOST_TRUSTED_HOSTS: &[&str] = &[
    "files.catbox.moe",
    "a.pomf.cat",
    "zz.ht",
    "0x0.st",
];

/// Default maximum companion audio size accepted by `scry` (25 MiB).
pub const DEFAULT_SOUNDPOST_MAX_BYTES: u64 = 25 * 1024 * 1024;

/// Maximum number of HTTP redirects followed when downloading Soundpost companion audio.
pub const MAX_SOUNDPOST_REDIRECT_HOPS: usize = 3;

/// Returns the default trusted host list as owned `String`s.
pub fn default_soundpost_trusted_hosts() -> Vec<String> {
    DEFAULT_SOUNDPOST_TRUSTED_HOSTS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

/// Normalizes a user-edited comma/newline-separated host list into deduplicated lowercase hosts.
pub fn parse_soundpost_trusted_hosts(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for token in raw.split([',', '\n', '\r', ' ', '\t']) {
        let lower = token.trim().to_ascii_lowercase();
        let host = lower
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        if host.is_empty() || host.contains('/') || host.contains('@') || host.contains(':') {
            continue;
        }
        if !out.iter().any(|existing: &String| existing == &host) {
            out.push(host);
        }
    }
    out
}

/// Formats a trusted-host list for editable settings inputs.
pub fn format_soundpost_trusted_hosts(hosts: &[String]) -> String {
    hosts.join(", ")
}

/// A validated, normalized Soundpost companion audio target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundpostTag {
    pub raw_value: String,
    pub normalized_url: String,
    pub host: String,
}

/// Outcome of resolving `[sound=...]` tags from an attachment filename against a trusted-host list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundpostResolution {
    /// No `[sound=...]` tag present in the filename.
    None,
    /// First valid, allowlisted HTTPS Soundpost tag.
    Allowed(SoundpostTag),
    /// One or more `[sound=...]` tags were present, but all were blocked or invalid.
    Blocked { host: String, reason: String },
}

/// Extracts raw values inside `[sound=...]` tags (case-insensitive prefix) from `filename`.
pub fn extract_raw_soundpost_tags(filename: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = filename.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            let rest = &filename[i..];
            if rest.len() > 7
                && rest
                    .as_bytes()
                    .get(1..7)
                    .is_some_and(|b| b.eq_ignore_ascii_case(b"sound="))
                && let Some(close_rel) = rest[7..].find(']')
            {
                let raw = rest[7..7 + close_rel].trim();
                if !raw.is_empty() {
                    out.push(raw.to_string());
                }
                i += 7 + close_rel + 1;
                continue;
            }
        }
        // Advance to next UTF-8 char boundary safely.
        let step = filename[i..]
            .chars()
            .next()
            .map(char::len_utf8)
            .unwrap_or(1);
        i = i.saturating_add(step);
    }
    out
}

/// Returns `true` if `filename` contains at least one non-empty `[sound=...]` tag.
pub fn filename_has_soundpost_tag(filename: &str) -> bool {
    !extract_raw_soundpost_tags(filename).is_empty()
}

/// Percent-decodes UTF-8 sequences safely (invalid `%XX` sequences are preserved literally).
pub fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Returns `true` if `ip` is loopback, link-local, private, unspecified, or non-global.
pub fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                // CGNAT 100.64.0.0/10
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                // Unique local fc00::/7
                || (v6.segments()[0] & 0xFE00) == 0xFC00
                // Link-local fe80::/10
                || (v6.segments()[0] & 0xFFC0) == 0xFE80
                // IPv4-mapped ::ffff:a.b.c.d
                || v6.to_ipv4_mapped().is_some_and(|v4| is_non_public_ip(IpAddr::V4(v4)))
        }
    }
}

fn is_forbidden_hostname(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
    {
        return true;
    }
    // Reject raw IPv4/IPv6 literals in production Soundpost URLs (only named HTTPS hosts allowed).
    let stripped = lower.trim_start_matches('[').trim_end_matches(']');
    stripped.parse::<IpAddr>().is_ok()
}

/// Validates and normalizes a single Soundpost URL against `trusted_hosts` (HTTPS-only,
/// non-private/loopback host, exact case-insensitive allowlist match).
///
/// When `allow_loopback_http` is `true` (used strictly in sandboxed loopback tests), `http://127.0.0.1:...`
/// or `http://localhost:...` URLs whose host/authority appears in `trusted_hosts` are accepted.
pub fn validate_soundpost_url(
    raw_value: &str,
    trusted_hosts: &[String],
    allow_loopback_http: bool,
) -> Result<SoundpostTag, (String, String)> {
    let decoded = percent_decode_lossy(raw_value).trim().to_string();
    validate_normalized_soundpost_url(raw_value, &decoded, trusted_hosts, allow_loopback_http)
}

/// Validates an already-decoded HTTP URL (such as an HTTP `Location` redirect target) without
/// double-decoding `%XX` sequences.
pub fn validate_redirect_soundpost_url(
    url_str: &str,
    trusted_hosts: &[String],
    allow_loopback_http: bool,
) -> Result<SoundpostTag, (String, String)> {
    validate_normalized_soundpost_url(url_str, url_str.trim(), trusted_hosts, allow_loopback_http)
}

fn validate_normalized_soundpost_url(
    raw_value: &str,
    decoded: &str,
    trusted_hosts: &[String],
    allow_loopback_http: bool,
) -> Result<SoundpostTag, (String, String)> {
    if decoded.is_empty() {
        return Err((String::new(), "Empty soundpost URL".to_string()));
    }

    let normalized = if decoded.contains("://") {
        if decoded
            .as_bytes()
            .get(..8)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"https://"))
        {
            format!("https://{}", &decoded[8..])
        } else if allow_loopback_http
            && decoded
                .as_bytes()
                .get(..7)
                .is_some_and(|b| b.eq_ignore_ascii_case(b"http://"))
        {
            format!("http://{}", &decoded[7..])
        } else {
            let scheme = decoded.split("://").next().unwrap_or("unknown");
            return Err((
                scheme.to_string(),
                format!("Unsupported soundpost scheme '{scheme}://' (HTTPS only)"),
            ));
        }
    } else if decoded.contains(':')
        && decoded
            .split(':')
            .next()
            .is_some_and(|prefix| !prefix.contains('/') && !prefix.contains('.'))
    {
        let scheme = decoded.split(':').next().unwrap_or("unknown");
        return Err((
            scheme.to_string(),
            format!("Unsupported soundpost scheme '{scheme}:' (HTTPS only)"),
        ));
    } else {
        format!("https://{}", decoded.trim_start_matches('/'))
    };

    let after_scheme = normalized
        .strip_prefix("https://")
        .or_else(|| allow_loopback_http.then(|| normalized.strip_prefix("http://")).flatten())
        .ok_or_else(|| (String::new(), "Soundpost URL must use HTTPS".to_string()))?;

    let (authority, path_rest) = match after_scheme.find('/') {
        Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
        None => (after_scheme, ""),
    };
    if authority.is_empty() || path_rest.is_empty() || path_rest == "/" {
        return Err((
            authority.to_string(),
            "Soundpost URL is missing host or audio path".to_string(),
        ));
    }
    if authority.contains('@') {
        return Err((
            authority.to_string(),
            "Soundpost URL must not contain userinfo credentials".to_string(),
        ));
    }
    if authority.chars().any(char::is_whitespace)
        || path_rest.chars().any(|c| c.is_control() || matches!(c, '\r' | '\n' | '\t'))
    {
        return Err((
            authority.to_string(),
            "Soundpost URL contains invalid whitespace".to_string(),
        ));
    }

    let host_only = if let Some(idx) = authority.rfind(':') {
        if !allow_loopback_http {
            let port_str = &authority[idx + 1..];
            if port_str != "443" {
                return Err((
                    authority.to_string(),
                    "Soundpost URL must use standard HTTPS port 443".to_string(),
                ));
            }
        }
        &authority[..idx]
    } else {
        authority
    };
    let host_lower = host_only.to_ascii_lowercase();
    let authority_lower = authority.to_ascii_lowercase();

    if !allow_loopback_http && is_forbidden_hostname(&host_lower) {
        return Err((
            host_lower.clone(),
            format!(
                "Soundpost host '{host_lower}' is blocked (loopback, private, or raw IP address)"
            ),
        ));
    }

    let is_trusted = trusted_hosts.iter().any(|allowed| {
        let a = allowed.trim().to_ascii_lowercase();
        !a.is_empty() && (a == host_lower || (allow_loopback_http && a == authority_lower))
    });
    if !is_trusted {
        return Err((
            host_lower.clone(),
            format!(
                "Soundpost host '{host_lower}' is not in Trusted Soundpost Hosts (Chan Settings)"
            ),
        ));
    }

    let final_url = if path_rest.contains(' ') {
        let encoded_path = path_rest.replace(' ', "%20");
        let scheme = if normalized.starts_with("http://") {
            "http://"
        } else {
            "https://"
        };
        format!("{scheme}{authority}{encoded_path}")
    } else {
        normalized
    };

    Ok(SoundpostTag {
        raw_value: raw_value.to_string(),
        normalized_url: final_url,
        host: host_lower,
    })
}

/// Resolves all `[sound=...]` tags in `filename` against `trusted_hosts`, returning the first
/// allowlisted valid HTTPS tag, or `Blocked` if tags exist but none are allowlisted/valid.
pub fn resolve_soundpost_from_filename(
    filename: &str,
    trusted_hosts: &[String],
) -> SoundpostResolution {
    resolve_soundpost_from_filename_with_policy(filename, trusted_hosts, false)
}

/// Policy-parameterized variant of [`resolve_soundpost_from_filename`] (with `allow_loopback_http`
/// for sandboxed loopback integration tests).
pub fn resolve_soundpost_from_filename_with_policy(
    filename: &str,
    trusted_hosts: &[String],
    allow_loopback_http: bool,
) -> SoundpostResolution {
    let tags = extract_raw_soundpost_tags(filename);
    if tags.is_empty() {
        return SoundpostResolution::None;
    }
    let mut first_err: Option<(String, String)> = None;
    for raw in tags {
        match validate_soundpost_url(&raw, trusted_hosts, allow_loopback_http) {
            Ok(tag) => return SoundpostResolution::Allowed(tag),
            Err(err) => {
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
    }
    let (host, reason) = first_err.unwrap_or_else(|| {
        (
            String::new(),
            "No valid allowlisted soundpost URL found".to_string(),
        )
    });
    SoundpostResolution::Blocked { host, reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_pol_image_and_video_soundpost_filenames() {
        let hosts = default_soundpost_trusted_hosts();

        let img_res = resolve_soundpost_from_filename(
            "🤍GA🤍 🤍(01)🤍 [sound=files.catbox.moe%2F0ley1p.mp3].jpg",
            &hosts,
        );
        assert_eq!(
            img_res,
            SoundpostResolution::Allowed(SoundpostTag {
                raw_value: "files.catbox.moe%2F0ley1p.mp3".to_string(),
                normalized_url: "https://files.catbox.moe/0ley1p.mp3".to_string(),
                host: "files.catbox.moe".to_string(),
            })
        );

        let vid_res = resolve_soundpost_from_filename(
            "Jubilance Beam[sound=files.catbox.moe%2F7xrj8w.mp3].webm",
            &hosts,
        );
        assert_eq!(
            vid_res,
            SoundpostResolution::Allowed(SoundpostTag {
                raw_value: "files.catbox.moe%2F7xrj8w.mp3".to_string(),
                normalized_url: "https://files.catbox.moe/7xrj8w.mp3".to_string(),
                host: "files.catbox.moe".to_string(),
            })
        );
    }

    #[test]
    fn rejects_non_https_private_ips_and_untrusted_hosts_and_picks_first_allowed_multi_tag() {
        let hosts = default_soundpost_trusted_hosts();

        // Explicit http:// rejected
        assert!(matches!(
            resolve_soundpost_from_filename(
                "clip[sound=http%3A%2F%2Ffiles.catbox.moe%2Ffoo.mp3].webm",
                &hosts
            ),
            SoundpostResolution::Blocked { .. }
        ));
        // file:// rejected
        assert!(matches!(
            resolve_soundpost_from_filename("clip[sound=file%3A%2F%2F%2Fetc%2Fpasswd].jpg", &hosts),
            SoundpostResolution::Blocked { .. }
        ));
        // Loopback IP rejected even if added to trusted list
        let bad_hosts = vec!["127.0.0.1".to_string(), "localhost".to_string()];
        assert!(matches!(
            resolve_soundpost_from_filename("clip[sound=127.0.0.1%2Ffoo.mp3].jpg", &bad_hosts),
            SoundpostResolution::Blocked { .. }
        ));
        assert!(matches!(
            resolve_soundpost_from_filename("clip[sound=localhost%2Ffoo.mp3].jpg", &bad_hosts),
            SoundpostResolution::Blocked { .. }
        ));
        // Untrusted host names the blocked host
        match resolve_soundpost_from_filename("clip[sound=evil.grabber.example%2Ftrack.mp3].jpg", &hosts) {
            SoundpostResolution::Blocked { host, reason } => {
                assert_eq!(host, "evil.grabber.example");
                assert!(reason.contains("evil.grabber.example"));
            }
            other => panic!("expected Blocked for untrusted host, got {other:?}"),
        }
        // Multiple tags: skips untrusted first tag and picks allowlisted second tag
        let multi = resolve_soundpost_from_filename(
            "mix[sound=evil.example%2F1.mp3][sound=https%3A%2F%2Fa.pomf.cat%2Fok.ogg].webm",
            &hosts,
        );
        assert_eq!(
            multi,
            SoundpostResolution::Allowed(SoundpostTag {
                raw_value: "https%3A%2F%2Fa.pomf.cat%2Fok.ogg".to_string(),
                normalized_url: "https://a.pomf.cat/ok.ogg".to_string(),
                host: "a.pomf.cat".to_string(),
            })
        );

        // Multi-byte UTF-8 near '[' and '://' must never panic on char boundaries
        assert_eq!(resolve_soundpost_from_filename("[a🤍🤍].jpg", &hosts), SoundpostResolution::None);
        assert!(matches!(
            resolve_soundpost_from_filename("[sound=🤍://evil.example/a.mp3].jpg", &hosts),
            SoundpostResolution::Blocked { .. }
        ));
    }
}
