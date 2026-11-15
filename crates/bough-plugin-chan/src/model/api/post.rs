use crate::model::api::endpoint::ChanSite;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Post {
    pub no: u64,
    #[serde(default)]
    pub resto: u64,
    #[serde(default)]
    pub sticky: Option<u8>,
    #[serde(default)]
    pub closed: Option<u8>,
    #[serde(default)]
    pub now: Option<String>,
    pub time: u64,
    #[serde(default = "default_name")]
    pub name: String,
    #[serde(default)]
    pub trip: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub capcode: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub country_name: Option<String>,
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub com: Option<String>,
    #[serde(default)]
    pub tim: Option<u64>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub ext: Option<String>,
    #[serde(default)]
    pub fsize: Option<u64>,
    #[serde(default)]
    pub md5: Option<String>,
    #[serde(default)]
    pub w: Option<u32>,
    #[serde(default)]
    pub h: Option<u32>,
    #[serde(default)]
    pub tn_w: Option<u32>,
    #[serde(default)]
    pub tn_h: Option<u32>,
    #[serde(default)]
    pub filedeleted: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_optional_u8_or_bool")]
    pub deleted: Option<u8>,
    #[serde(default)]
    pub spoiler: Option<u8>,
    #[serde(default)]
    pub custom_spoiler: Option<u8>,
    #[serde(default)]
    pub omitted_posts: Option<u32>,
    #[serde(default)]
    pub omitted_images: Option<u32>,
    #[serde(default)]
    pub replies: Option<u32>,
    #[serde(default)]
    pub images: Option<u32>,
    #[serde(default)]
    pub bumplimit: Option<u8>,
    #[serde(default)]
    pub imagelimit: Option<u8>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub semantic_url: Option<String>,
    #[serde(default)]
    pub since4pass: Option<u32>,
    #[serde(default)]
    pub unique_ips: Option<u32>,
    #[serde(default)]
    pub archived: Option<u8>,
    #[serde(default)]
    pub archived_on: Option<u64>,
}

fn default_name() -> String {
    "Anonymous".to_string()
}

fn deserialize_optional_u8_or_bool<'de, D>(deserializer: D) -> Result<Option<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{self, Visitor};
    use std::fmt;

    struct OptU8OrBoolVisitor;

    impl<'de> Visitor<'de> for OptU8OrBoolVisitor {
        type Value = Option<u8>;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("an integer 0/1, a boolean, or null")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(None)
        }

        fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            deserializer.deserialize_any(self)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(None)
        }

        fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(if v { Some(1) } else { Some(0) })
        }

        fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(Some(v as u8))
        }

        fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(Some(v as u8))
        }
    }

    deserializer.deserialize_option(OptU8OrBoolVisitor)
}

impl Post {
    /// Returns a suitable title for a tab representing this post (typically an OP post):
    /// - If subject is present and non-empty, returns the clean subject.
    /// - If no subject, returns the clean post comment body, truncated with ellipsis if it overflows `max_body_len`.
    /// - If neither subject nor comment is present, falls back to `"#<no>"`.
    pub fn tab_title(&self, max_body_len: usize) -> String {
        if let Some(sub) = self.clean_sub() {
            let single_line = sub.replace("\r\n", " ").replace(['\n', '\r'], " ");
            let trimmed = single_line.split_whitespace().collect::<Vec<_>>().join(" ");
            if !trimmed.is_empty() {
                return trimmed;
            }
        }

        if let Some(com) = self.clean_com() {
            let single_line = com.replace("\r\n", " ").replace(['\n', '\r'], " ");
            let trimmed = single_line.split_whitespace().collect::<Vec<_>>().join(" ");
            if !trimmed.is_empty() {
                let char_count = trimmed.chars().count();
                return if char_count > max_body_len {
                    let truncated: String = trimmed.chars().take(max_body_len).collect();
                    format!("{}…", truncated.trim_end())
                } else {
                    trimmed
                };
            }
        }

        format!("#{}", self.no)
    }

    /// Returns the decoded subject with all HTML entities resolved (e.g. &#039; -> ').
    pub fn clean_sub(&self) -> Option<String> {
        self.sub.as_ref().map(|s| decode_html_entities(s))
    }

    /// Returns the decoded comment with all HTML entities resolved.
    pub fn clean_com(&self) -> Option<String> {
        self.com.as_ref().map(|c| clean_html_comment(c))
    }

    /// Extracts all unique quote targets referenced in this post's comment.
    pub fn extract_quote_targets(&self) -> Vec<QuoteTarget> {
        let mut targets = Vec::new();
        if let Some(clean) = self.clean_com() {
            for word in clean.split_whitespace() {
                if let Some(target) = parse_quote_target(word)
                    && !targets.contains(&target) {
                        targets.push(target);
                    }
            }
        }
        targets
    }

    /// Returns the decoded poster name with all HTML entities resolved.
    pub fn clean_name(&self) -> String {
        decode_html_entities(&self.name)
    }

    /// Returns the decoded filename with all HTML entities resolved.
    pub fn clean_filename(&self) -> Option<String> {
        self.filename.as_ref().map(|f| decode_html_entities(f))
    }

    /// True if post is the Original Post (resto == 0).
    pub fn is_op(&self) -> bool {
        self.resto == 0
    }

    /// True if post is sticky.
    pub fn is_sticky(&self) -> bool {
        self.sticky.unwrap_or(0) == 1
    }

    /// True if thread is closed.
    pub fn is_closed(&self) -> bool {
        self.closed.unwrap_or(0) == 1
    }

    /// True if post has been deleted from the remote board but preserved in the local archive.
    pub fn is_deleted(&self) -> bool {
        self.deleted.map(|d| d != 0).unwrap_or(false)
    }

    /// True if post contains an uploaded image/file.
    pub fn has_file(&self) -> bool {
        self.tim.is_some() && self.ext.is_some() && self.filedeleted.unwrap_or(0) == 0
    }

    /// True if the post file is a video format (e.g. .webm or .mp4).
    pub fn is_video(&self) -> bool {
        self.ext
            .as_deref()
            .map(|e| e.eq_ignore_ascii_case(".webm") || e.eq_ignore_ascii_case(".mp4"))
            .unwrap_or(false)
    }

    /// True if the post file is specifically a WebM.
    pub fn is_webm(&self) -> bool {
        self.ext
            .as_deref()
            .map(|e| e.eq_ignore_ascii_case(".webm"))
            .unwrap_or(false)
    }

    /// True if post file is flagged as a spoiler.
    pub fn is_spoiler(&self) -> bool {
        self.spoiler.unwrap_or(0) == 1
    }

    /// True if post or thread is archived.
    pub fn is_archived(&self) -> bool {
        self.archived == Some(1)
    }

    /// Full-size file URL on the specified site.
    pub fn image_url(&self, site: &ChanSite, board: &str) -> Option<String> {
        let tim = self.tim?;
        let ext = self.ext.as_deref()?;
        Some(site.image_url(board, tim, ext))
    }

    /// Thumbnail image URL on the specified site.
    pub fn thumbnail_url(&self, site: &ChanSite, board: &str) -> Option<String> {
        let tim = self.tim?;
        if self.is_spoiler() {
            Some(site.spoiler_url(self.custom_spoiler))
        } else {
            Some(site.thumbnail_url(board, tim))
        }
    }

    /// Country flag icon URL if present.
    pub fn flag_url(&self, site: &ChanSite) -> Option<String> {
        self.country.as_deref().map(|code| site.country_flag_url(code))
    }

    /// Extracts referenced reply post IDs from HTML comment (e.g. `>>100000000` or `&gt;&gt;100000000`).
    pub fn extract_reply_quotes(&self) -> Vec<u64> {
        let Some(comment) = &self.com else { return Vec::new(); };
        let mut quotes = Vec::new();

        // 1. Scan for &gt;&gt;12345678
        let mut remainder = comment.as_str();
        while let Some(pos) = remainder.find("&gt;&gt;") {
            let after = &remainder[pos + 8..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(num) = digits.parse::<u64>()
                && !quotes.contains(&num)
            {
                quotes.push(num);
            }
            remainder = after;
        }

        // 2. Scan for >>12345678
        let mut remainder = comment.as_str();
        while let Some(pos) = remainder.find(">>") {
            let after = &remainder[pos + 2..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty()
                && let Ok(num) = digits.parse::<u64>()
                && !quotes.contains(&num)
            {
                quotes.push(num);
            }
            remainder = after;
        }

        quotes
    }

    /// Strips HTML tags, converts `<br>` into `\n`, and unescapes HTML entities for plaintext rendering.
    pub fn clean_comment(&self) -> String {
        self.clean_com().unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Thread {
    pub posts: Vec<Post>,
}

impl Thread {
    pub fn new(posts: Vec<Post>) -> Self {
        Self { posts }
    }

    /// True if the thread OP is archived or closed.
    pub fn is_dead(&self) -> bool {
        self.is_archived() || self.is_closed()
    }

    /// True if the OP is archived.
    pub fn is_archived(&self) -> bool {
        self.op().map(|op| op.is_archived()).unwrap_or(false)
    }

    /// True if the OP is closed.
    pub fn is_closed(&self) -> bool {
        self.op().map(|op| op.is_closed()).unwrap_or(false)
    }

    /// Returns the OP (Original Post) of the thread.
    pub fn op(&self) -> Option<&Post> {
        self.posts.first().filter(|p| p.is_op())
    }

    /// Returns all reply posts (excluding OP).
    pub fn replies(&self) -> &[Post] {
        if self.posts.is_empty() {
            &[]
        } else {
            &self.posts[1..]
        }
    }

    /// Total number of replies.
    pub fn total_replies(&self) -> usize {
        self.posts.len().saturating_sub(1)
    }

    /// Total number of images in thread.
    pub fn total_images(&self) -> usize {
        self.posts.iter().filter(|p| p.has_file()).count()
    }

    /// Finds a specific post by post number.
    pub fn find_post(&self, no: u64) -> Option<&Post> {
        self.posts.iter().find(|p| p.no == no)
    }

    /// Returns the post numbers of all posts in this thread that quote/reply to `post_no`.
    pub fn replies_to(&self, post_no: u64) -> Vec<u64> {
        self.posts
            .iter()
            .filter(|p| p.no != post_no && p.extract_reply_quotes().contains(&post_no))
            .map(|p| p.no)
            .collect()
    }

    /// Merges this existing archived thread with an update from the remote API:
    /// - Detects posts that existed locally but are missing from remote (deleted on remote) and keeps them, marking `deleted: Some(1)`.
    /// - Updates posts that still exist on remote.
    /// - Appends new posts from remote.
    /// - Keeps posts strictly ordered chronologically by post number.
    pub fn merge_with_remote(&self, remote: &Thread) -> Thread {
        merge_thread_posts(self, remote)
    }

    /// Returns all posts that have been marked as deleted.
    pub fn deleted_posts(&self) -> Vec<&Post> {
        self.posts.iter().filter(|p| p.is_deleted()).collect()
    }
}

/// Merges an existing (locally archived) thread with an updated thread from the remote API:
/// 1. Identifies any posts present in `existing` that are absent from `remote` (deleted on remote).
/// 2. Retains these deleted posts without removing them, setting `deleted: Some(1)`.
/// 3. Updates existing posts that are still present on remote with the latest remote data.
/// 4. Adds any new posts from `remote`.
/// 5. Ensures all posts are ordered chronologically by `no`.
pub fn merge_thread_posts(existing: &Thread, remote: &Thread) -> Thread {
    use std::collections::{HashMap, HashSet};

    if existing.posts.is_empty() {
        return remote.clone();
    }
    if remote.posts.is_empty() {
        let mut cloned = existing.clone();
        for p in &mut cloned.posts {
            p.deleted = Some(1);
        }
        return cloned;
    }

    let remote_post_map: HashMap<u64, &Post> = remote.posts.iter().map(|p| (p.no, p)).collect();
    let mut merged_posts: Vec<Post> = Vec::new();
    let mut seen_ids: HashSet<u64> = HashSet::new();

    // 1. Process all posts from existing thread
    for existing_post in &existing.posts {
        if seen_ids.insert(existing_post.no) {
            if let Some(remote_post) = remote_post_map.get(&existing_post.no) {
                // Post still exists on remote: use remote post
                merged_posts.push((*remote_post).clone());
            } else {
                // Post is in existing archive but missing from remote update: it was deleted!
                // Do not remove it; mark as deleted.
                let mut deleted_post = existing_post.clone();
                deleted_post.deleted = Some(1);
                merged_posts.push(deleted_post);
            }
        }
    }

    // 2. Add all new posts from remote that weren't in existing
    for remote_post in &remote.posts {
        if seen_ids.insert(remote_post.no) {
            merged_posts.push(remote_post.clone());
        }
    }

    // 3. Keep posts strictly ordered by post number (OP always first at index 0)
    merged_posts.sort_by_key(|p| p.no);

    Thread {
        posts: merged_posts,
    }
}

/// Cleans raw 4chan HTML comment into formatted text with newlines and all HTML entities decoded.
pub fn clean_html_comment(raw: &str) -> String {
    let formatted = raw
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<p>", "")
        .replace("</p>", "\n");

    let mut out = String::with_capacity(formatted.len());
    let mut in_tag = false;

    for ch in formatted.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' && in_tag {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
    }

    decode_html_entities(&out)
}

/// Decodes all HTML entities (named, decimal &#...;, and hex &#x...;) into proper Unicode characters.
pub fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }

    let mut result = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '&' {
            let mut entity = String::with_capacity(12);
            let mut matched = false;
            let mut entity_chars = Vec::with_capacity(12);

            for _ in 0..12 {
                if let Some(&next_ch) = chars.peek() {
                    chars.next();
                    if next_ch == ';' {
                        matched = true;
                        break;
                    } else if next_ch.is_alphanumeric() || next_ch == '#' {
                        entity.push(next_ch);
                        entity_chars.push(next_ch);
                    } else {
                        entity_chars.push(next_ch);
                        break;
                    }
                } else {
                    break;
                }
            }

            if matched {
                if let Some(decoded) = decode_single_entity(&entity) {
                    result.push_str(&decoded);
                } else {
                    result.push('&');
                    result.push_str(&entity);
                    result.push(';');
                }
            } else {
                result.push('&');
                for c in entity_chars {
                    result.push(c);
                }
            }
        } else {
            result.push(ch);
        }
    }

    result
}

fn decode_single_entity(entity: &str) -> Option<String> {
    if let Some(dec) = entity.strip_prefix('#') {
        if let Some(hex) = dec.strip_prefix('x').or_else(|| dec.strip_prefix('X')) {
            if let Ok(code) = u32::from_str_radix(hex, 16)
                && let Some(ch) = char::from_u32(code)
            {
                return Some(ch.to_string());
            }
        } else if let Ok(code) = dec.parse::<u32>()
            && let Some(ch) = char::from_u32(code)
        {
            return Some(ch.to_string());
        }
    } else {
        match entity {
            "quot" => return Some("\"".to_string()),
            "apos" => return Some("'".to_string()),
            "amp" => return Some("&".to_string()),
            "lt" => return Some("<".to_string()),
            "gt" => return Some(">".to_string()),
            "nbsp" => return Some(" ".to_string()),
            "iexcl" => return Some("¡".to_string()),
            "cent" => return Some("¢".to_string()),
            "pound" => return Some("£".to_string()),
            "curren" => return Some("¤".to_string()),
            "yen" => return Some("¥".to_string()),
            "brvbar" => return Some("¦".to_string()),
            "sect" => return Some("§".to_string()),
            "uml" => return Some("¨".to_string()),
            "copy" => return Some("©".to_string()),
            "ordf" => return Some("ª".to_string()),
            "laquo" => return Some("«".to_string()),
            "not" => return Some("¬".to_string()),
            "shy" => return Some("\u{ad}".to_string()),
            "reg" => return Some("®".to_string()),
            "macr" => return Some("¯".to_string()),
            "deg" => return Some("°".to_string()),
            "plusmn" => return Some("±".to_string()),
            "sup2" => return Some("²".to_string()),
            "sup3" => return Some("³".to_string()),
            "acute" => return Some("´".to_string()),
            "micro" => return Some("µ".to_string()),
            "para" => return Some("¶".to_string()),
            "middot" => return Some("·".to_string()),
            "cedil" => return Some("¸".to_string()),
            "sup1" => return Some("¹".to_string()),
            "ordm" => return Some("º".to_string()),
            "raquo" => return Some("»".to_string()),
            "frac14" => return Some("¼".to_string()),
            "frac12" => return Some("½".to_string()),
            "frac34" => return Some("¾".to_string()),
            "iquest" => return Some("¿".to_string()),
            "times" => return Some("×".to_string()),
            "divide" => return Some("÷".to_string()),
            "ndash" => return Some("–".to_string()),
            "mdash" => return Some("—".to_string()),
            "lsquo" => return Some("‘".to_string()),
            "rsquo" => return Some("’".to_string()),
            "sbquo" => return Some("‚".to_string()),
            "ldquo" => return Some("“".to_string()),
            "rdquo" => return Some("”".to_string()),
            "bdquo" => return Some("„".to_string()),
            "dagger" => return Some("†".to_string()),
            "Dagger" => return Some("‡".to_string()),
            "bull" => return Some("•".to_string()),
            "hellip" => return Some("…".to_string()),
            "permil" => return Some("‰".to_string()),
            "prime" => return Some("′".to_string()),
            "Prime" => return Some("″".to_string()),
            "lsaquo" => return Some("‹".to_string()),
            "rsaquo" => return Some("›".to_string()),
            "oline" => return Some("‾".to_string()),
            "frasl" => return Some("⁄".to_string()),
            "euro" => return Some("€".to_string()),
            "trade" => return Some("™".to_string()),
            _ => {}
        }
    }
    None
}

/// Target of a quote reply reference or web link in a comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuoteTarget {
    /// Local post within the same thread: `>>123456`
    Local(u64),
    /// Cross-thread post reference: `>>>/board/thread_no` or `>>>/board/thread_no#p12345`
    CrossThread {
        board_code: String,
        thread_no: u64,
        post_no: Option<u64>,
    },
    /// Cross-board reference: `>>>/board/`
    CrossBoard(String),
    /// Web link URL: `http://...` or `https://...`
    Url(String),
}

/// Annotates local `>>123456` quote references in a cleaned comment string as `>>123456 (You)`
/// whenever the referenced post number is present in `you_posts`.
pub fn annotate_you_quotes(
    clean: &str,
    you_posts: &std::collections::HashMap<u64, String>,
) -> String {
    if you_posts.is_empty() || !clean.contains(">>") {
        return clean.to_string();
    }

    let mut out = String::with_capacity(clean.len() + 16);
    let mut remainder = clean;

    while let Some(pos) = remainder.find(">>") {
        out.push_str(&remainder[..pos]);
        let after_match_str = &remainder[pos..];
        if after_match_str.starts_with(">>>") {
            let prefix_len: usize = after_match_str
                .chars()
                .take_while(|c| *c == '>')
                .map(|c| c.len_utf8())
                .sum();
            out.push_str(&after_match_str[..prefix_len]);
            remainder = &after_match_str[prefix_len..];
            continue;
        }

        let after_prefix = &after_match_str[2..];
        let digit_len: usize = after_prefix
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .map(|c| c.len_utf8())
            .sum();

        if digit_len > 0 {
            let token_len = 2 + digit_len;
            let token_str = &after_match_str[..token_len];
            out.push_str(token_str);
            let rest = &after_match_str[token_len..];
            if let Ok(post_no) = after_prefix[..digit_len].parse::<u64>()
                && you_posts.contains_key(&post_no)
                && !rest.starts_with(" (You)")
            {
                out.push_str(" (You)");
            }
            remainder = rest;
        } else {
            out.push_str(">>");
            remainder = after_prefix;
        }
    }

    out.push_str(remainder);
    out
}

/// A parsed token inside a single cleaned comment line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentToken<'a> {
    Text(&'a str),
    Quote {
        text: &'a str,
        target: QuoteTarget,
    },
    Url {
        text: &'a str,
        url: String,
    },
}

/// A parsed token inside a comment line paired with its byte range (`start..end`) in `line`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentSpan<'a> {
    pub range: std::ops::Range<usize>,
    pub token: CommentToken<'a>,
}

/// Tokenizes a single cleaned comment line into byte-indexed [`CommentSpan`]s for
/// plain text segments, quote targets (`>>123456`, `>>123456 (You)`, `>>>/board/thread`), and URLs.
pub fn tokenize_comment_spans<'a>(line: &'a str) -> Vec<CommentSpan<'a>> {
    let mut spans = Vec::new();
    let mut offset = 0usize;

    while offset < line.len() {
        let remainder = &line[offset..];
        let quote3_idx = remainder.find(">>>/");
        let quote2_idx = remainder.find(">>");
        let http_idx = remainder.find("http://");
        let https_idx = remainder.find("https://");

        let mut next_match: Option<(usize, &str)> = None;

        if let Some(idx) = quote3_idx {
            next_match = Some((idx, ">>>/"));
        }
        if let Some(idx) = quote2_idx
            && next_match.is_none_or(|(cur, _)| idx < cur)
        {
            next_match = Some((idx, ">>"));
        }
        if let Some(idx) = http_idx
            && next_match.is_none_or(|(cur, _)| idx < cur)
        {
            next_match = Some((idx, "http://"));
        }
        if let Some(idx) = https_idx
            && next_match.is_none_or(|(cur, _)| idx < cur)
        {
            next_match = Some((idx, "https://"));
        }

        let Some((rel_idx, kind)) = next_match else {
            spans.push(CommentSpan {
                range: offset..line.len(),
                token: CommentToken::Text(remainder),
            });
            break;
        };

        if rel_idx > 0 {
            spans.push(CommentSpan {
                range: offset..(offset + rel_idx),
                token: CommentToken::Text(&remainder[..rel_idx]),
            });
        }

        let token_start = offset + rel_idx;
        let match_str = &line[token_start..];

        if kind == ">>" && !match_str.starts_with(">>>") {
            let after_prefix = &match_str[2..];
            let digit_len: usize = after_prefix
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .map(|c| c.len_utf8())
                .sum();
            if digit_len > 0
                && let Ok(post_no) = after_prefix[..digit_len].parse::<u64>()
            {
                let mut token_len = 2 + digit_len;
                if match_str[token_len..].starts_with(" (You)") {
                    token_len += " (You)".len();
                }
                let token_end = token_start + token_len;
                spans.push(CommentSpan {
                    range: token_start..token_end,
                    token: CommentToken::Quote {
                        text: &line[token_start..token_end],
                        target: QuoteTarget::Local(post_no),
                    },
                });
                offset = token_end;
                continue;
            }
        } else if kind == ">>>/" || match_str.starts_with(">>>/") {
            let end_len: usize = match_str
                .chars()
                .take_while(|c| {
                    !c.is_whitespace() && *c != ')' && *c != ']' && *c != '"' && *c != '\''
                })
                .map(|c| c.len_utf8())
                .sum();
            let token_text = &match_str[..end_len];
            if let Some(target) = parse_quote_target(token_text) {
                let token_end = token_start + end_len;
                spans.push(CommentSpan {
                    range: token_start..token_end,
                    token: CommentToken::Quote {
                        text: token_text,
                        target,
                    },
                });
                offset = token_end;
                continue;
            }
        } else if kind == "http://" || kind == "https://" {
            let end_len: usize = match_str
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'')
                .map(|c| c.len_utf8())
                .sum();
            let raw_url = &match_str[..end_len];
            let clean_url = raw_url.trim_end_matches(['.', ',', ')', ']', ';', '"', '\'']);
            let clean_len = clean_url.len();
            if clean_len > 0 {
                let token_end = token_start + clean_len;
                spans.push(CommentSpan {
                    range: token_start..token_end,
                    token: CommentToken::Url {
                        text: &match_str[..clean_len],
                        url: clean_url.to_string(),
                    },
                });
                offset = token_end;
                continue;
            }
        }

        let advance = kind.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        let token_end = token_start + advance;
        spans.push(CommentSpan {
            range: token_start..token_end,
            token: CommentToken::Text(&match_str[..advance]),
        });
        offset = token_end;
    }

    spans
}

/// Tokenizes a single comment line into [`CommentToken`] segments.
pub fn tokenize_comment_line<'a>(line: &'a str) -> Vec<CommentToken<'a>> {
    tokenize_comment_spans(line)
        .into_iter()
        .map(|s| s.token)
        .collect()
}

/// Extracts the link or quote target at a given character column in a line of text.
pub fn quote_target_at_col(line: &str, col: usize) -> Option<QuoteTarget> {
    if line.is_empty() {
        return None;
    }

    // Check character boundary
    let mut char_indices = line.char_indices();
    let (byte_idx, target_char) = match char_indices.nth(col) {
        Some((b, ch)) => (b, ch),
        None => return None,
    };

    if target_char.is_whitespace() {
        return None;
    }

    for span in tokenize_comment_spans(line) {
        if span.range.contains(&byte_idx) {
            match span.token {
                CommentToken::Quote { target, .. } => return Some(target),
                CommentToken::Url { url, .. } => return Some(QuoteTarget::Url(url)),
                CommentToken::Text(_) => break,
            }
        }
    }

    // Fallback to word-boundary check (e.g. clicking outer punctuation around a quote token)
    let before = &line[..byte_idx];
    let start_byte = before
        .rfind(char::is_whitespace)
        .and_then(|idx| before[idx..].chars().next().map(|c| idx + c.len_utf8()))
        .unwrap_or(0);

    let after = &line[byte_idx..];
    let end_byte = after
        .find(char::is_whitespace)
        .map(|idx| byte_idx + idx)
        .unwrap_or(line.len());

    let word = &line[start_byte..end_byte];
    parse_quote_target(word)
}

/// Parses a potential quote token or URL link (e.g. `>>123456`, `>>>/g/110111460`, or `https://example.com`).
pub fn parse_quote_target(text: &str) -> Option<QuoteTarget> {
    let s = text.trim().trim_start_matches(['(', '[', '"', '\'']);
    if let Some(remainder) = s.strip_prefix(">>>/") {
        let clean_rem = remainder.trim_end_matches([')', ']', '.', ',', '!', '?', ';', ':', '"', '\'']);
        let trimmed_remainder = clean_rem.trim_end_matches('/');
        let parts: Vec<&str> = trimmed_remainder.split('/').collect();
        if parts.is_empty() || parts[0].is_empty() {
            return None;
        }
        let board = parts[0].to_string();
        if parts.len() > 1 && !parts[1].is_empty() {
            let thread_part = parts[1];
            if let Some((t_str, p_str)) = thread_part.split_once("#p") {
                if let Ok(t_no) = t_str.parse::<u64>() {
                    let p_no = p_str.parse::<u64>().ok();
                    return Some(QuoteTarget::CrossThread {
                        board_code: board,
                        thread_no: t_no,
                        post_no: p_no,
                    });
                }
            } else if let Ok(t_no) = thread_part.parse::<u64>() {
                return Some(QuoteTarget::CrossThread {
                    board_code: board,
                    thread_no: t_no,
                    post_no: None,
                });
            }
        }
        return Some(QuoteTarget::CrossBoard(board));
    } else if let Some(remainder) = s.strip_prefix(">>") {
        let digits: String = remainder.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(no) = digits.parse::<u64>() {
            return Some(QuoteTarget::Local(no));
        }
    } else if s.starts_with("http://") || s.starts_with("https://") {
        // Strip common trailing punctuation (e.g., periods, commas, closing parens/brackets)
        let clean_url = s.trim_end_matches(['.', ',', ')', ']', ';', '"', '\'']);
        if !clean_url.is_empty() {
            return Some(QuoteTarget::Url(clean_url.to_string()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_comment_preserves_br_newlines() {
        let post = Post {
            com: Some("Line 1<br>Line 2<br/>Line 3<br />Line 4 &gt;&gt;123456".to_string()),
            ..Default::default()
        };
        let cleaned = post.clean_comment();
        assert_eq!(cleaned, "Line 1\nLine 2\nLine 3\nLine 4 >>123456");
    }

    #[test]
    fn test_tokenize_comment_spans_and_hit_test() {
        let line = "Check >>123456 (You) and >>>/g/999#p1000 or https://4chan.org/test!";
        let spans = tokenize_comment_spans(line);
        assert!(spans.iter().any(|s| {
            s.token
                == CommentToken::Quote {
                    text: ">>123456 (You)",
                    target: QuoteTarget::Local(123456),
                }
                && &line[s.range.clone()] == ">>123456 (You)"
        }));
        assert!(spans.iter().any(|s| {
            s.token
                == CommentToken::Quote {
                    text: ">>>/g/999#p1000",
                    target: QuoteTarget::CrossThread {
                        board_code: "g".to_string(),
                        thread_no: 999,
                        post_no: Some(1000),
                    },
                }
                && &line[s.range.clone()] == ">>>/g/999#p1000"
        }));
        assert!(spans.iter().any(|s| {
            s.token
                == CommentToken::Url {
                    text: "https://4chan.org/test!",
                    url: "https://4chan.org/test!".to_string(),
                }
                || (matches!(&s.token, CommentToken::Url { url, .. } if url == "https://4chan.org/test!")
                    && &line[s.range.clone()] == "https://4chan.org/test!")
        }));

        assert_eq!(quote_target_at_col(line, 8), Some(QuoteTarget::Local(123456)));
        assert_eq!(
            quote_target_at_col(line, 28),
            Some(QuoteTarget::CrossThread {
                board_code: "g".to_string(),
                thread_no: 999,
                post_no: Some(1000),
            })
        );
        assert_eq!(
            quote_target_at_col(line, 48),
            Some(QuoteTarget::Url("https://4chan.org/test!".to_string()))
        );
    }
}
