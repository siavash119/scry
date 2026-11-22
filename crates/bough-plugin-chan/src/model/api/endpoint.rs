use serde::{Deserialize, Serialize};

use super::external_archive::{
    ExternalArchiveProvider, default_external_archive_providers, extract_domain_from_url,
};
use super::post::encode_archive_subpost_key;

/// Configurable endpoint and URL resolver for imageboards.
/// Default implementation provides 4chan (https://github.com/4chan/4chan-API),
/// but custom URLs can be configured to support other boards (Rule 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChanSite {
    pub name: String,
    pub api_base: String,
    pub image_base: String,
    pub static_base: String,
    #[serde(default = "default_sys_base")]
    pub sys_base: String,
}

/// Default primary cookie domain key for 4chan (`4chan.org`).
pub const DEFAULT_CHAN_COOKIE_DOMAIN: &str = "4chan.org";

fn default_sys_base() -> String {
    "https://sys.4chan.org".to_string()
}

impl Default for ChanSite {
    fn default() -> Self {
        Self::four_chan()
    }
}

impl ChanSite {
    /// Standard 4chan endpoint configuration.
    pub fn four_chan() -> Self {
        Self {
            name: "4chan".to_string(),
            api_base: "https://a.4cdn.org".to_string(),
            image_base: "https://i.4cdn.org".to_string(),
            static_base: "https://s.4cdn.org".to_string(),
            sys_base: "https://sys.4chan.org".to_string(),
        }
    }

    /// Flexible site constructor for alternative imageboards (e.g. 8chan/vichan/lynxchan).
    pub fn custom(name: impl Into<String>, api_base: impl Into<String>, image_base: impl Into<String>, static_base: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            api_base: api_base.into().trim_end_matches('/').to_string(),
            image_base: image_base.into().trim_end_matches('/').to_string(),
            static_base: static_base.into().trim_end_matches('/').to_string(),
            sys_base: default_sys_base(),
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
        }
        if !api_dom.is_empty() {
            api_dom
        } else if !sys_dom.is_empty() {
            sys_dom
        } else {
            DEFAULT_CHAN_COOKIE_DOMAIN.to_string()
        }
    }

    /// Builds the [`bough_core::CookieDomainSpec`] grouping this [`ChanSite`]'s API, media, static,
    /// and posting domains (`4chan.org` + `4channel.org` + `4cdn.org` for standard 4chan).
    pub fn cookie_domain_spec(&self) -> bough_core::CookieDomainSpec {
        let primary = self.primary_cookie_domain();
        if primary == DEFAULT_CHAN_COOKIE_DOMAIN {
            return bough_core::CookieDomainSpec::new(DEFAULT_CHAN_COOKIE_DOMAIN)
                .with_aliases(["4channel.org", "4cdn.org"]);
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
        bough_core::CookieDomainSpec::new(primary).with_aliases(aliases)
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

    /// 4chan blocked IP FAQ URL.
    pub const fn blocked_faq_url() -> &'static str {
        "https://www.4chan.org/faq#blocked"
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

    /// Normalizes trimmed URL fields, falling back any empty field to [`ChanSite::four_chan`].
    pub fn normalize(&mut self) {
        let def = Self::four_chan();
        let norm_name = self.name.trim();
        self.name = if norm_name.is_empty() {
            def.name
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
        self.image_base = norm_url(&self.image_base, def.image_base);
        self.static_base = norm_url(&self.static_base, def.static_base);
        self.sys_base = norm_url(&self.sys_base, def.sys_base);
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
}
