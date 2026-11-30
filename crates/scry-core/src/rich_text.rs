//! Domain-neutral rich text spans (`RichTextSpan<Link>`, `RichTextStyle`), search-match byte-range
//! span splitting (`split_spans_with_match_ranges`), and pure-`std` URL, `@handle`, and `#hashtag`
//! tokenization (`tokenize_entities`, `scan_url_ranges`).

use std::ops::Range;

use serde::{Deserialize, Serialize};

/// Semantic visual style for a [`RichTextSpan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RichTextStyle {
    /// Standard primary body prose.
    #[default]
    Plain,
    /// Secondary or muted prose.
    Muted,
    /// Standard accent token (e.g. quote link, URL, `@handle`, `#hashtag`).
    Accent,
    /// Secondary orange accent (e.g. `(You)` quote reference).
    AccentOrange,
    /// Quoted line or greentext (`>quote`).
    Quote,
    /// Secondary colored quote line (e.g. `<pinktext`).
    PinkQuote,
    /// Emphasized danger / red header text (`==redtext==`).
    Danger,
    /// Callout chip text on subtle input surface (e.g. dice roll result).
    Callout,
    /// Inline monospace code fragment.
    InlineCode,
    /// Multi-line or block monospace code fragment.
    BlockCode,
    /// Spoiler text span (`revealed: false` conceals or dims text; `revealed: true` shows revealed text).
    Spoiler { revealed: bool },
}

/// Domain-neutral rich text span carrying styled text, an optional typed interactive `Link` target,
/// typography flags (`underline`, `bold`), and an inline search-match highlight flag (`highlight`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RichTextSpan<Link> {
    pub text: String,
    #[serde(default)]
    pub style: RichTextStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Link>,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub highlight: bool,
}

impl<Link> RichTextSpan<Link> {
    /// Creates a plain unlinked text span.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: RichTextStyle::Plain,
            link: None,
            underline: false,
            bold: false,
            highlight: false,
        }
    }

    /// Creates a styled unlinked text span.
    pub fn styled(text: impl Into<String>, style: RichTextStyle) -> Self {
        Self {
            text: text.into(),
            style,
            link: None,
            underline: false,
            bold: false,
            highlight: false,
        }
    }

    /// Creates an accent-colored interactive link span.
    pub fn link(text: impl Into<String>, target: Link) -> Self {
        Self {
            text: text.into(),
            style: RichTextStyle::Accent,
            link: Some(target),
            underline: false,
            bold: false,
            highlight: false,
        }
    }

    /// Creates an inline or block monospace code span.
    pub fn code(text: impl Into<String>, is_block: bool) -> Self {
        Self::styled(
            text,
            if is_block {
                RichTextStyle::BlockCode
            } else {
                RichTextStyle::InlineCode
            },
        )
    }

    /// Creates a spoiler span (`revealed: false` when concealed, `true` when revealed).
    pub fn spoiler(text: impl Into<String>, revealed: bool) -> Self {
        Self::styled(text, RichTextStyle::Spoiler { revealed })
    }

    pub fn with_style(mut self, style: RichTextStyle) -> Self {
        self.style = style;
        self
    }

    pub fn with_underline(mut self, underline: bool) -> Self {
        self.underline = underline;
        self
    }

    pub fn with_bold(mut self, bold: bool) -> Self {
        self.bold = bold;
        self
    }

    pub fn with_highlight(mut self, highlight: bool) -> Self {
        self.highlight = highlight;
        self
    }

    pub fn is_code(&self) -> bool {
        matches!(
            self.style,
            RichTextStyle::InlineCode | RichTextStyle::BlockCode
        )
    }

    fn sub_span(&self, sub_text: &str, highlight: bool) -> Self
    where
        Link: Clone,
    {
        Self {
            text: sub_text.to_string(),
            style: self.style,
            link: self.link.clone(),
            underline: self.underline,
            bold: self.bold,
            highlight: self.highlight || highlight,
        }
    }
}

/// Snaps `byte_idx` downward to a valid UTF-8 character boundary within `s`.
fn snap_char_floor(s: &str, byte_idx: usize) -> usize {
    let mut idx = byte_idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

/// Snaps `byte_idx` upward to a valid UTF-8 character boundary within `s`.
fn snap_char_ceil(s: &str, byte_idx: usize) -> usize {
    let mut idx = byte_idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

/// Normalizes arbitrary byte ranges into sorted, non-empty, coalesced non-overlapping ranges.
pub fn normalize_match_ranges(match_ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut valid: Vec<Range<usize>> = match_ranges
        .iter()
        .filter(|r| r.start < r.end)
        .cloned()
        .collect();
    if valid.len() <= 1 {
        return valid;
    }
    valid.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.end.cmp(&b.end)));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(valid.len());
    for r in valid {
        if let Some(last) = merged.last_mut()
            && r.start <= last.end
        {
            last.end = last.end.max(r.end);
        } else {
            merged.push(r);
        }
    }
    merged
}

/// Overlays UTF-8 byte `match_ranges` (indexed against the concatenated `text` of `spans`) onto
/// `spans`, splitting spans cleanly at character boundaries and setting `highlight = true` on
/// matched sub-spans without losing `link`, `style`, `underline`, or `bold` metadata.
pub fn split_spans_with_match_ranges<Link: Clone>(
    spans: Vec<RichTextSpan<Link>>,
    match_ranges: &[Range<usize>],
) -> Vec<RichTextSpan<Link>> {
    if spans.is_empty() || match_ranges.is_empty() {
        return spans;
    }
    let normalized = normalize_match_ranges(match_ranges);
    if normalized.is_empty() {
        return spans;
    }

    let mut out = Vec::with_capacity(spans.len() + normalized.len() * 2);
    let mut abs_cursor = 0usize;
    let mut range_idx = 0usize;

    for sp in spans {
        let span_len = sp.text.len();
        if span_len == 0 {
            continue;
        }
        let span_start = abs_cursor;
        let span_end = span_start.saturating_add(span_len);
        abs_cursor = span_end;

        while range_idx < normalized.len() && normalized[range_idx].end <= span_start {
            range_idx += 1;
        }

        if range_idx >= normalized.len() || normalized[range_idx].start >= span_end {
            out.push(sp);
            continue;
        }

        let mut local_cursor = 0usize;
        let mut r_i = range_idx;
        while r_i < normalized.len() && normalized[r_i].start < span_end {
            let r = &normalized[r_i];
            let raw_rel_start = r.start.saturating_sub(span_start).min(span_len);
            let raw_rel_end = r.end.saturating_sub(span_start).min(span_len);
            let rel_start = snap_char_floor(&sp.text, raw_rel_start).max(local_cursor);
            let rel_end = snap_char_ceil(&sp.text, raw_rel_end);

            if rel_start > local_cursor
                && let Some(prefix) = sp.text.get(local_cursor..rel_start)
                && !prefix.is_empty()
            {
                out.push(sp.sub_span(prefix, false));
            }
            if rel_end > rel_start
                && let Some(matched) = sp.text.get(rel_start..rel_end)
                && !matched.is_empty()
            {
                out.push(sp.sub_span(matched, true));
                local_cursor = rel_end;
            }
            if r.end <= span_end {
                r_i += 1;
            } else {
                break;
            }
        }

        if local_cursor < span_len
            && let Some(tail) = sp.text.get(local_cursor..span_len)
            && !tail.is_empty()
        {
            out.push(sp.sub_span(tail, false));
        }
    }

    out
}

/// Controls which entity classes [`tokenize_entities`] extracts from plain text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntityTokenizeOptions {
    pub urls: bool,
    pub mentions: bool,
    pub hashtags: bool,
}

impl Default for EntityTokenizeOptions {
    fn default() -> Self {
        Self::all()
    }
}

impl EntityTokenizeOptions {
    pub const fn all() -> Self {
        Self {
            urls: true,
            mentions: true,
            hashtags: true,
        }
    }

    pub const fn urls_only() -> Self {
        Self {
            urls: true,
            mentions: false,
            hashtags: false,
        }
    }
}

/// Borrowed token recognized by [`tokenize_entities`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RawEntityToken<'a> {
    Text(&'a str),
    /// `http://` or `https://` URL with trailing sentence punctuation safely stripped.
    Url {
        text: &'a str,
        url: &'a str,
    },
    /// `@handle` mention (`text` includes leading `@`, `handle` is `[A-Za-z0-9_]{1,20}`).
    Mention {
        text: &'a str,
        handle: &'a str,
    },
    /// `#hashtag` token (`text` includes leading `#`, `tag` contains at least one alphabetic char).
    Hashtag {
        text: &'a str,
        tag: &'a str,
    },
}

/// Byte-ranged [`RawEntityToken`] produced by [`tokenize_entity_spans`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RawEntitySpan<'a> {
    pub range: Range<usize>,
    pub token: RawEntityToken<'a>,
}

/// Trims trailing sentence punctuation from a raw `http(s)://...` slice while preserving balanced
/// `(...)` and `[...]` pairs inside the URL (such as Wikipedia disambiguation links).
pub fn trim_url_candidate(raw_candidate: &str, scheme_len: usize) -> Option<&str> {
    let mut clean = raw_candidate;
    loop {
        if let Some(stripped) = clean.strip_suffix(['.', ',', ';', ':', '!', '?', '"', '\'']) {
            clean = stripped;
            continue;
        }
        if let Some(stripped) = clean.strip_suffix(')') {
            let opens = stripped.chars().filter(|&c| c == '(').count();
            let closes = stripped.chars().filter(|&c| c == ')').count();
            if closes >= opens {
                clean = stripped;
                continue;
            }
        }
        if let Some(stripped) = clean.strip_suffix(']') {
            let opens = stripped.chars().filter(|&c| c == '[').count();
            let closes = stripped.chars().filter(|&c| c == ']').count();
            if closes >= opens {
                clean = stripped;
                continue;
            }
        }
        break;
    }
    (clean.len() > scheme_len).then_some(clean)
}

/// Scans `input` for `http://` and `https://` URLs without regular expressions, returning
/// `(byte_range, url_str)` pairs.
pub fn scan_url_ranges(input: &str) -> Vec<(Range<usize>, &str)> {
    let mut out = Vec::new();
    let mut offset = 0usize;

    while let Some(rem) = input.get(offset..) {
        if rem.is_empty() {
            break;
        }
        let http_pos = rem.find("http://");
        let https_pos = rem.find("https://");
        let next = match (http_pos, https_pos) {
            (Some(a), Some(b)) => {
                if a <= b {
                    Some((a, 7usize))
                } else {
                    Some((b, 8usize))
                }
            }
            (Some(a), None) => Some((a, 7usize)),
            (None, Some(b)) => Some((b, 8usize)),
            (None, None) => None,
        };
        let Some((rel, scheme_len)) = next else {
            break;
        };
        let start = offset + rel;
        let Some(match_str) = input.get(start..) else {
            break;
        };
        let raw_len: usize = match_str
            .chars()
            .take_while(|c| !c.is_whitespace() && !matches!(*c, '"' | '\'' | '<' | '>'))
            .map(char::len_utf8)
            .sum();
        if let Some(raw_slice) = match_str.get(..raw_len)
            && let Some(clean) = trim_url_candidate(raw_slice, scheme_len)
        {
            let end = start + clean.len();
            out.push((start..end, clean));
            offset = end;
        } else {
            offset = start + scheme_len;
        }
    }

    out
}

fn is_hashtag_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// Tokenizes `input` into byte-ranged [`RawEntitySpan`]s for plain text, `http(s)://` URLs,
/// `@handle` mentions, and `#hashtag`s in a single zero-panic UTF-8-safe pass.
pub fn tokenize_entity_spans(
    input: &str,
    options: EntityTokenizeOptions,
) -> Vec<RawEntitySpan<'_>> {
    if input.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut text_start = 0usize;
    let mut idx = 0usize;
    let mut prev_ch: Option<char> = None;

    while let Some(rem) = input.get(idx..) {
        if rem.is_empty() {
            break;
        }

        if options.urls {
            let url_scheme_len = if rem.starts_with("https://") {
                Some(8usize)
            } else if rem.starts_with("http://") {
                Some(7usize)
            } else {
                None
            };
            if let Some(scheme_len) = url_scheme_len {
                let raw_len: usize = rem
                    .chars()
                    .take_while(|c| !c.is_whitespace() && !matches!(*c, '"' | '\'' | '<' | '>'))
                    .map(char::len_utf8)
                    .sum();
                if let Some(raw_slice) = rem.get(..raw_len)
                    && let Some(clean) = trim_url_candidate(raw_slice, scheme_len)
                {
                    if text_start < idx
                        && let Some(prefix) = input.get(text_start..idx)
                    {
                        out.push(RawEntitySpan {
                            range: text_start..idx,
                            token: RawEntityToken::Text(prefix),
                        });
                    }
                    let end = idx + clean.len();
                    out.push(RawEntitySpan {
                        range: idx..end,
                        token: RawEntityToken::Url {
                            text: clean,
                            url: clean,
                        },
                    });
                    idx = end;
                    text_start = idx;
                    prev_ch = clean.chars().next_back();
                    continue;
                }
            }
        }

        let Some(ch) = rem.chars().next() else {
            break;
        };

        if options.mentions && ch == '@' {
            let valid_prev = !prev_ch.is_some_and(|p| {
                p.is_alphanumeric() || matches!(p, '_' | '@' | '/')
            });
            if valid_prev && let Some(after_at) = rem.get(1..) {
                let handle_bytes: usize = after_at
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .map(char::len_utf8)
                    .sum();
                let next_after = after_at.get(handle_bytes..).and_then(|s| s.chars().next());
                if (1..=20).contains(&handle_bytes)
                    && next_after != Some('@')
                    && let Some(handle) = after_at.get(..handle_bytes)
                    && let Some(full) = rem.get(..1 + handle_bytes)
                {
                    if text_start < idx
                        && let Some(prefix) = input.get(text_start..idx)
                    {
                        out.push(RawEntitySpan {
                            range: text_start..idx,
                            token: RawEntityToken::Text(prefix),
                        });
                    }
                    let end = idx + 1 + handle_bytes;
                    out.push(RawEntitySpan {
                        range: idx..end,
                        token: RawEntityToken::Mention { text: full, handle },
                    });
                    idx = end;
                    text_start = idx;
                    prev_ch = handle.chars().next_back();
                    continue;
                }
            }
        }

        if options.hashtags && (ch == '#' || ch == '＃') {
            let hash_len = ch.len_utf8();
            let valid_prev = !prev_ch.is_some_and(|p| {
                p.is_alphanumeric() || matches!(p, '_' | '#' | '＃' | '&' | '/')
            });
            if valid_prev && let Some(after_hash) = rem.get(hash_len..) {
                let tag_bytes: usize = after_hash
                    .chars()
                    .take_while(|&c| is_hashtag_char(c))
                    .map(char::len_utf8)
                    .sum();
                let next_after = after_hash.get(tag_bytes..).and_then(|s| s.chars().next());
                if tag_bytes > 0
                    && next_after != Some('#')
                    && next_after != Some('＃')
                    && let Some(tag) = after_hash.get(..tag_bytes)
                    && tag.chars().any(char::is_alphabetic)
                    && let Some(full) = rem.get(..hash_len + tag_bytes)
                {
                    if text_start < idx
                        && let Some(prefix) = input.get(text_start..idx)
                    {
                        out.push(RawEntitySpan {
                            range: text_start..idx,
                            token: RawEntityToken::Text(prefix),
                        });
                    }
                    let end = idx + hash_len + tag_bytes;
                    out.push(RawEntitySpan {
                        range: idx..end,
                        token: RawEntityToken::Hashtag { text: full, tag },
                    });
                    idx = end;
                    text_start = idx;
                    prev_ch = tag.chars().next_back();
                    continue;
                }
            }
        }

        prev_ch = Some(ch);
        idx += ch.len_utf8();
    }

    if text_start < input.len()
        && let Some(tail) = input.get(text_start..)
    {
        out.push(RawEntitySpan {
            range: text_start..input.len(),
            token: RawEntityToken::Text(tail),
        });
    }

    out
}

/// Tokenizes `input` into [`RawEntityToken`]s according to `options`.
pub fn tokenize_entities(input: &str, options: EntityTokenizeOptions) -> Vec<RawEntityToken<'_>> {
    tokenize_entity_spans(input, options)
        .into_iter()
        .map(|s| s.token)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum SampleLink {
        Url(String),
        Mention(String),
        Hashtag(String),
    }

    #[test]
    fn tokenize_entities_handles_urls_mentions_hashtags_and_boundary_rejections() {
        let sample = concat!(
            "Follow @rustlang and (@tokio_rs) on #RustLang, #async_2026, and #東京! ",
            "Ignore email dev@example.com, rank #1, post #100, ##heading, C#sharp, &#39;quote, ",
            "and keep balanced URL (https://en.wikipedia.org/wiki/Rust_(programming_language)#History)."
        );

        let tokens = tokenize_entities(sample, EntityTokenizeOptions::all());
        assert_eq!(
            tokens,
            vec![
                RawEntityToken::Text("Follow "),
                RawEntityToken::Mention {
                    text: "@rustlang",
                    handle: "rustlang",
                },
                RawEntityToken::Text(" and ("),
                RawEntityToken::Mention {
                    text: "@tokio_rs",
                    handle: "tokio_rs",
                },
                RawEntityToken::Text(") on "),
                RawEntityToken::Hashtag {
                    text: "#RustLang",
                    tag: "RustLang",
                },
                RawEntityToken::Text(", "),
                RawEntityToken::Hashtag {
                    text: "#async_2026",
                    tag: "async_2026",
                },
                RawEntityToken::Text(", and "),
                RawEntityToken::Hashtag {
                    text: "#東京",
                    tag: "東京",
                },
                RawEntityToken::Text(
                    "! Ignore email dev@example.com, rank #1, post #100, ##heading, C#sharp, &#39;quote, and keep balanced URL ("
                ),
                RawEntityToken::Url {
                    text: "https://en.wikipedia.org/wiki/Rust_(programming_language)#History",
                    url: "https://en.wikipedia.org/wiki/Rust_(programming_language)#History",
                },
                RawEntityToken::Text(")."),
            ]
        );
    }

    #[test]
    fn split_spans_with_match_ranges_preserves_links_styles_and_multibyte_char_boundaries() {
        let spans = vec![
            RichTextSpan::styled(">ÜBER quote ", RichTextStyle::Quote),
            RichTextSpan::link(
                "@rustlang",
                SampleLink::Mention("rustlang".to_string()),
            ),
            RichTextSpan::plain(" "),
            RichTextSpan::link(
                "#RustLang",
                SampleLink::Hashtag("RustLang".to_string()),
            ),
            RichTextSpan::plain(" — "),
            RichTextSpan::code("cargo test", false),
            RichTextSpan::plain(" "),
            RichTextSpan::spoiler("secret ending", false),
            RichTextSpan::plain(" "),
            RichTextSpan::link(
                "https://rust-lang.org",
                SampleLink::Url("https://rust-lang.org".to_string()),
            )
            .with_underline(true),
        ];

        let full: String = spans.iter().map(|s| s.text.as_str()).collect();
        let uber_pos = full.find("ÜBER").expect("find ÜBER");
        let rust_in_tag = full.find("Rust").expect("find Rust in hashtag");
        let test_in_code = full.find("test").expect("find test in code");
        let secret_in_spoiler = full.find("secret").expect("find secret in spoiler");
        let rust_in_url = full.rfind("rust").expect("find rust in url");

        let ranges = vec![
            uber_pos..(uber_pos + "ÜBER".len()),
            rust_in_tag..(rust_in_tag + "Rust".len()),
            test_in_code..(test_in_code + "test".len()),
            secret_in_spoiler..(secret_in_spoiler + "secret".len()),
            rust_in_url..(rust_in_url + "rust".len()),
        ];

        let split = split_spans_with_match_ranges(spans, &ranges);
        let reassembled: String = split.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(reassembled, full);

        // 1. ÜBER inside Quote line keeps Quote style and gets highlight = true
        let uber_span = split.iter().find(|s| s.text == "ÜBER").expect("ÜBER span");
        assert_eq!(uber_span.style, RichTextStyle::Quote);
        assert!(uber_span.highlight);

        // 2. All 3 fragments of `#RustLang` keep `SampleLink::Hashtag("RustLang")`; only `Rust` is highlighted!
        let tag_parts: Vec<_> = split
            .iter()
            .filter(|s| s.link == Some(SampleLink::Hashtag("RustLang".to_string())))
            .collect();
        assert_eq!(
            tag_parts
                .iter()
                .map(|s| (s.text.as_str(), s.highlight))
                .collect::<Vec<_>>(),
            vec![("#", false), ("Rust", true), ("Lang", false)]
        );

        // 3. `test` inside `cargo test` keeps InlineCode style + highlight = true
        let code_hit = split.iter().find(|s| s.text == "test").expect("code hit");
        assert_eq!(code_hit.style, RichTextStyle::InlineCode);
        assert!(code_hit.highlight);

        // 4. `secret` inside spoiler keeps Spoiler { revealed: false } + highlight = true
        let spoiler_hit = split
            .iter()
            .find(|s| s.text == "secret")
            .expect("spoiler hit");
        assert_eq!(
            spoiler_hit.style,
            RichTextStyle::Spoiler { revealed: false }
        );
        assert!(spoiler_hit.highlight);

        // 5. `rust` inside URL keeps underline = true and SampleLink::Url
        let url_hit = split.iter().find(|s| s.text == "rust").expect("url hit");
        assert!(url_hit.highlight);
        assert!(url_hit.underline);
        assert_eq!(
            url_hit.link,
            Some(SampleLink::Url("https://rust-lang.org".to_string()))
        );
    }
}
