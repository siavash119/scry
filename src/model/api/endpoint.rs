use serde::{Deserialize, Serialize};

/// Configurable endpoint and URL resolver for imageboards.
/// Default implementation provides 4chan (https://github.com/4chan/4chan-API),
/// but custom URLs can be configured to support other boards (Rule 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChanSite {
    pub name: String,
    pub api_base: String,
    pub image_base: String,
    pub static_base: String,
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
        }
    }

    /// Flexible site constructor for alternative imageboards (e.g. 8chan/vichan/lynxchan).
    pub fn custom(name: impl Into<String>, api_base: impl Into<String>, image_base: impl Into<String>, static_base: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            api_base: api_base.into().trim_end_matches('/').to_string(),
            image_base: image_base.into().trim_end_matches('/').to_string(),
            static_base: static_base.into().trim_end_matches('/').to_string(),
        }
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
}

/// A target destination parsed from user input (URL or shorthand format).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParsedTarget {
    Board { board_code: String },
    Catalog { board_code: String },
    Thread { board_code: String, thread_no: u64 },
    Archive { board_code: Option<String> },
}

/// Parses an input string (full URL, shorthand `board`, or `board/thread_no`) into a board or thread target.
pub fn parse_target_url(input: &str) -> Option<ParsedTarget> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Strip common schemes if present
    let without_scheme = if let Some(rest) = trimmed.strip_prefix("https://") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("chan://") {
        rest
    } else {
        trimmed
    };

    // Strip common domain names
    let path = if let Some(rest) = without_scheme.strip_prefix("boards.4channel.org/") {
        rest
    } else if let Some(rest) = without_scheme.strip_prefix("boards.4chan.org/") {
        rest
    } else if let Some(rest) = without_scheme.strip_prefix("4channel.org/") {
        rest
    } else if let Some(rest) = without_scheme.strip_prefix("4chan.org/") {
        rest
    } else {
        without_scheme
    };

    // Split path into clean segments
    let segments: Vec<&str> = path
        .split('/')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();

    match segments.as_slice() {
        // e.g. "archive" or "archives" or "local" -> Archive all boards
        [cmd] if cmd.eq_ignore_ascii_case("archive") || cmd.eq_ignore_ascii_case("archives") || cmd.eq_ignore_ascii_case("local") => {
            Some(ParsedTarget::Archive { board_code: None })
        }
        // e.g. "g" -> Board
        [board] => Some(ParsedTarget::Board {
            board_code: board.to_lowercase(),
        }),
        // e.g. "g", "catalog" -> Catalog, or "g", "archive" -> Archive, or "g", "12345" -> Thread
        [board, second] => {
            if second.eq_ignore_ascii_case("archive") || second.eq_ignore_ascii_case("archives") {
                Some(ParsedTarget::Archive {
                    board_code: Some(board.to_lowercase()),
                })
            } else if second.eq_ignore_ascii_case("catalog") {
                Some(ParsedTarget::Catalog {
                    board_code: board.to_lowercase(),
                })
            } else if board.eq_ignore_ascii_case("catalog") {
                Some(ParsedTarget::Catalog {
                    board_code: second.to_lowercase(),
                })
            } else if let Ok(thread_no) = second.parse::<u64>() {
                Some(ParsedTarget::Thread {
                    board_code: board.to_lowercase(),
                    thread_no,
                })
            } else {
                None
            }
        }
        // e.g. "g", "thread", "12345" or "g", "thread", "12345", "slug"
        [board, "thread", thread_no_str, ..] => {
            if let Ok(thread_no) = thread_no_str.parse::<u64>() {
                Some(ParsedTarget::Thread {
                    board_code: board.to_lowercase(),
                    thread_no,
                })
            } else {
                None
            }
        }
        _ => None,
    }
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
    }
}
