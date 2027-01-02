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
    /// Standard accent token (e.g. URL, `@handle`, `#hashtag`).
    Accent,
    /// Inline quote-link reference (e.g. `>>12345`, `>>>/board/12345`), visually distinct from
    /// standard `Accent` hyperlinks.
    QuoteLink,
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
    /// Inline formatted mathematical expression (`[math]...[/math]`).
    MathInline,
    /// Display/block formatted mathematical equation (`[eqn]...[/eqn]`, optionally `\boxed{...}`).
    MathBlock { boxed: bool },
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
    /// When `true`, this span is a `ParentQuoteReference` pointing back to the immediate parent
    /// or originating card of an `InlineReplyTree` node or `QuoteHoverPreview`.
    #[serde(default)]
    pub is_parent_ref: bool,
    /// Optional lookup key into `StreamPageSpec::hover_previews` for `QuoteHoverPreview`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover_preview_key: Option<String>,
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
            is_parent_ref: false,
            hover_preview_key: None,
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
            is_parent_ref: false,
            hover_preview_key: None,
        }
    }

    /// Creates an accent-colored, underlined interactive link span.
    pub fn link(text: impl Into<String>, target: Link) -> Self {
        Self {
            text: text.into(),
            style: RichTextStyle::Accent,
            link: Some(target),
            underline: true,
            bold: false,
            highlight: false,
            is_parent_ref: false,
            hover_preview_key: None,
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

    /// Creates a math span (`MathInline` or `MathBlock { boxed }`).
    pub fn math(text: impl Into<String>, is_block: bool, boxed: bool) -> Self {
        Self::styled(
            text,
            if is_block {
                RichTextStyle::MathBlock { boxed }
            } else {
                RichTextStyle::MathInline
            },
        )
    }

    /// Creates a spoiler span (`revealed: false` when concealed, `true` when revealed).
    pub fn spoiler(text: impl Into<String>, revealed: bool) -> Self {
        Self::styled(text, RichTextStyle::Spoiler { revealed })
    }

    /// Marks every concealed [`RichTextStyle::Spoiler`] span in `spans` as `revealed: true`.
    pub fn reveal_spoilers_in_spans(spans: &mut [Self]) {
        for span in spans {
            if matches!(span.style, RichTextStyle::Spoiler { revealed: false }) {
                span.style = RichTextStyle::Spoiler { revealed: true };
            }
        }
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

    pub fn with_parent_ref(mut self, is_parent_ref: bool) -> Self {
        self.is_parent_ref = is_parent_ref;
        self
    }

    pub fn with_hover_preview_key(mut self, key: impl Into<String>) -> Self {
        self.hover_preview_key = Some(key.into());
        self
    }

    /// Returns a read-only copy of this span with its interactive link and hover preview key
    /// stripped (for rendering inside catalog tiles or non-interactive snapshots).
    pub fn without_link(&self) -> RichTextSpan<()> {
        RichTextSpan {
            text: self.text.clone(),
            style: self.style,
            link: None,
            underline: self.underline,
            bold: self.bold,
            highlight: self.highlight,
            is_parent_ref: self.is_parent_ref,
            hover_preview_key: None,
        }
    }

    /// Returns a read-only copy of this span with its interactive link stripped while preserving
    /// `hover_preview_key` (and resetting `is_parent_ref`) so `QuoteHoverPreview` can dynamically
    /// highlight any `ParentQuoteReference` matching the hovered card's origin key.
    pub fn without_link_keeping_hover_key(&self) -> RichTextSpan<()> {
        RichTextSpan {
            text: self.text.clone(),
            style: self.style,
            link: None,
            underline: self.underline,
            bold: self.bold,
            highlight: self.highlight,
            is_parent_ref: false,
            hover_preview_key: self.hover_preview_key.clone(),
        }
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
            is_parent_ref: self.is_parent_ref,
            hover_preview_key: self.hover_preview_key.clone(),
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

/// Truncates a slice of [`RichTextSpan`]s to at most `max_chars` Unicode scalar values, preserving
/// each kept span's style and appending a plain `'…'` span when truncation occurs.
pub fn truncate_rich_spans_chars<Link: Clone>(
    spans: &[RichTextSpan<Link>],
    max_chars: usize,
) -> Vec<RichTextSpan<Link>> {
    if max_chars == 0 || spans.is_empty() {
        return Vec::new();
    }
    let total_chars: usize = spans.iter().map(|s| s.text.chars().count()).sum();
    if total_chars <= max_chars {
        return spans.to_vec();
    }
    let mut remaining = max_chars.saturating_sub(1);
    let mut out = Vec::with_capacity(spans.len().min(8) + 1);
    for span in spans {
        if remaining == 0 {
            break;
        }
        if span.text.is_empty() {
            continue;
        }
        let span_chars = span.text.chars().count();
        if span_chars <= remaining {
            out.push(span.clone());
            remaining -= span_chars;
        } else {
            let truncated: String = span.text.chars().take(remaining).collect();
            if !truncated.is_empty() {
                out.push(span.sub_span(&truncated, false));
            }
            break;
        }
    }
    out.push(RichTextSpan::plain("…"));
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

/// Decodes all common HTML entities (named, decimal `&#...;`, and hex `&#x...;`) into Unicode
/// characters.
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
                    if next_ch == '&' {
                        // Do not consume a subsequent `&` so the outer loop can decode
                        // a valid entity immediately following a stray `&` (e.g. `&&amp;`).
                        break;
                    }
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
                if let Some(decoded) = decode_single_html_entity(&entity) {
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

fn decode_single_html_entity(entity: &str) -> Option<String> {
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
        let s = match entity {
            "quot" => "\"",
            "apos" => "'",
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "nbsp" => " ",
            "iexcl" => "¡",
            "cent" => "¢",
            "pound" => "£",
            "curren" => "¤",
            "yen" => "¥",
            "brvbar" => "¦",
            "sect" => "§",
            "uml" => "¨",
            "copy" => "©",
            "ordf" => "ª",
            "laquo" => "«",
            "not" => "¬",
            "shy" => "\u{ad}",
            "reg" => "®",
            "macr" => "¯",
            "deg" => "°",
            "plusmn" => "±",
            "sup2" => "²",
            "sup3" => "³",
            "acute" => "´",
            "micro" => "µ",
            "para" => "¶",
            "middot" => "·",
            "cedil" => "¸",
            "sup1" => "¹",
            "ordm" => "º",
            "raquo" => "»",
            "frac14" => "¼",
            "frac12" => "½",
            "frac34" => "¾",
            "iquest" => "¿",
            "times" => "×",
            "divide" => "÷",
            "ndash" => "–",
            "mdash" => "—",
            "lsquo" => "‘",
            "rsquo" => "’",
            "sbquo" => "‚",
            "ldquo" => "“",
            "rdquo" => "”",
            "bdquo" => "„",
            "dagger" => "†",
            "Dagger" => "‡",
            "bull" => "•",
            "hellip" => "…",
            "permil" => "‰",
            "prime" => "′",
            "Prime" => "″",
            "lsaquo" => "‹",
            "rsaquo" => "›",
            "oline" => "‾",
            "frasl" => "⁄",
            "euro" => "€",
            "trade" => "™",
            _ => return None,
        };
        return Some(s.to_string());
    }
    None
}

/// Link target discovered by [`parse_markdown_spans`], allowing each plugin to map URLs and
/// shorthand community/user mentions (`r/<sub>`, `u/<user>`) onto its own typed link enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownLinkTarget<'a> {
    Url(&'a str),
    Subreddit(&'a str),
    User(&'a str),
}

/// Parses Reddit/CommonMark-style Markdown (`**bold**`, `*italic*`, `` `code` ``, fenced
/// `` ``` `` code blocks, `> quote` lines, `# Heading` lines, `>!spoilers!<`, `[label](url)`,
/// bare `http(s)://` URLs, and `r/sub` / `u/user` mentions) into [`RichTextSpan<Link>`]s.
pub fn parse_markdown_spans<Link, F>(
    raw: &str,
    mut resolve_link: F,
) -> Vec<RichTextSpan<Link>>
where
    F: FnMut(MarkdownLinkTarget<'_>) -> Option<Link>,
{
    let normalized = raw.replace("\r\n", "\n").replace('\u{FFFC}', "");
    let mut out: Vec<RichTextSpan<Link>> = Vec::new();
    let mut in_code_fence = false;
    let mut code_buf = String::new();
    let lines: Vec<&str> = normalized.split('\n').collect();

    for (line_idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            if in_code_fence {
                if !code_buf.is_empty() {
                    out.push(RichTextSpan::styled(
                        std::mem::take(&mut code_buf),
                        RichTextStyle::BlockCode,
                    ));
                }
                in_code_fence = false;
            } else {
                if !out.is_empty() && !out.last().is_some_and(|s| s.text.ends_with('\n')) {
                    out.push(RichTextSpan::plain("\n"));
                }
                in_code_fence = true;
            }
            continue;
        }

        if in_code_fence {
            if !code_buf.is_empty() {
                code_buf.push('\n');
            }
            code_buf.push_str(line);
            continue;
        }

        if line_idx > 0 {
            out.push(RichTextSpan::plain("\n"));
        }

        if let Some(rest) = trimmed.strip_prefix('>') {
            let quote_body = rest.strip_prefix(' ').unwrap_or(rest);
            parse_markdown_inline(
                &format!(">{quote_body}"),
                RichTextStyle::Quote,
                false,
                &mut resolve_link,
                &mut out,
            );
        } else if let Some(heading) = strip_markdown_heading(trimmed) {
            parse_markdown_inline(heading, RichTextStyle::Plain, true, &mut resolve_link, &mut out);
        } else {
            parse_markdown_inline(line, RichTextStyle::Plain, false, &mut resolve_link, &mut out);
        }
    }

    if in_code_fence && !code_buf.is_empty() {
        out.push(RichTextSpan::styled(code_buf, RichTextStyle::BlockCode));
    }

    out
}

fn strip_markdown_heading(line: &str) -> Option<&str> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        line.get(hashes..)?.strip_prefix(' ')
    } else {
        None
    }
}

fn is_md_boundary(prev: Option<char>) -> bool {
    prev.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_' && c != '/')
}

fn push_md_text<Link>(
    out: &mut Vec<RichTextSpan<Link>>,
    text: &str,
    style: RichTextStyle,
    bold: bool,
) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.style == style
        && last.bold == bold
        && !last.underline
        && !last.highlight
        && last.link.is_none()
        && !last.text.ends_with('\n')
    {
        last.text.push_str(text);
        return;
    }
    let mut span = RichTextSpan::styled(text, style);
    span.bold = bold;
    out.push(span);
}

fn find_markdown_link_label_end(after_bracket: &str) -> Option<usize> {
    let mut chars = after_bracket.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        match ch {
            '\\' => {
                // Skip escaped punctuation inside label (e.g. `\[` or `\]`).
                if chars.peek().is_some_and(|(_, next)| next.is_ascii_punctuation()) {
                    let _ = chars.next();
                }
            }
            '[' => return None,
            ']' => {
                if after_bracket.get(idx + 1..)?.starts_with('(') {
                    return Some(idx);
                }
                return None;
            }
            '\n' => return None,
            _ => {}
        }
    }
    None
}

const MAX_MARKDOWN_LINK_PAREN_DEPTH: usize = 32;

enum MarkdownLinkUrlEnd {
    Found(usize),
    /// No closing `)` was seen before `stop_offset` (relative to `after_mid`, either `\n` or EOF).
    NoCloseParenUntil(usize),
    Unbalanced,
}

fn find_markdown_link_url_end(after_mid: &str) -> MarkdownLinkUrlEnd {
    let mut paren_depth = 0usize;
    let mut saw_close_paren = false;
    let mut chars = after_mid.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        match ch {
            '\\' => {
                if chars.peek().is_some_and(|(_, next)| next.is_ascii_punctuation()) {
                    let _ = chars.next();
                }
            }
            '(' => {
                paren_depth += 1;
                if paren_depth > MAX_MARKDOWN_LINK_PAREN_DEPTH {
                    return MarkdownLinkUrlEnd::Unbalanced;
                }
            }
            ')' => {
                saw_close_paren = true;
                if paren_depth == 0 {
                    return MarkdownLinkUrlEnd::Found(idx);
                }
                paren_depth -= 1;
            }
            '\n' => {
                return if saw_close_paren {
                    MarkdownLinkUrlEnd::Unbalanced
                } else {
                    MarkdownLinkUrlEnd::NoCloseParenUntil(idx)
                };
            }
            _ => {}
        }
    }
    if saw_close_paren {
        MarkdownLinkUrlEnd::Unbalanced
    } else {
        MarkdownLinkUrlEnd::NoCloseParenUntil(after_mid.len())
    }
}

fn unescape_markdown_punctuation(input: &str) -> std::borrow::Cow<'_, str> {
    if !input.contains('\\') {
        return std::borrow::Cow::Borrowed(input);
    }
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && let Some(&next) = chars.peek()
            && next.is_ascii_punctuation()
        {
            out.push(next);
            let _ = chars.next();
        } else {
            out.push(ch);
        }
    }
    std::borrow::Cow::Owned(out)
}

fn parse_markdown_inline<Link, F>(
    input: &str,
    base_style: RichTextStyle,
    base_bold: bool,
    resolve_link: &mut F,
    out: &mut Vec<RichTextSpan<Link>>,
) where
    F: FnMut(MarkdownLinkTarget<'_>) -> Option<Link>,
{
    let mut idx = 0usize;
    let mut text_start = 0usize;
    let mut prev_ch: Option<char> = None;
    let mut no_spoiler_close = false;
    let mut no_code_close = false;
    let mut no_bold_close = false;
    let mut no_strike_close = false;
    let mut no_italic_close = false;
    let mut no_link_close_paren_until = 0usize;

    while let Some(rem) = input.get(idx..) {
        if rem.is_empty() {
            break;
        }

        // 0. CommonMark backslash escape: `\p` where `p` is ASCII punctuation renders as
        // literal `p` without triggering Markdown syntax (inline/fenced code is unaffected).
        if let Some(after_slash) = rem.strip_prefix('\\')
            && let Some(escaped) = after_slash.chars().next()
            && escaped.is_ascii_punctuation()
        {
            if let Some(prefix) = input.get(text_start..idx) {
                push_md_text(out, prefix, base_style, base_bold);
            }
            let escaped_len = escaped.len_utf8();
            if let Some(lit) = after_slash.get(..escaped_len) {
                push_md_text(out, lit, base_style, base_bold);
            }
            idx += 1 + escaped_len;
            text_start = idx;
            prev_ch = Some(escaped);
            continue;
        }

        // 1. Spoiler: >!hidden text!<
        if !no_spoiler_close
            && let Some(after_open) = rem.strip_prefix(">!")
        {
            if let Some(close_rel) = after_open.find("!<") {
                if let Some(prefix) = input.get(text_start..idx) {
                    push_md_text(out, prefix, base_style, base_bold);
                }
                if let Some(inner) = after_open.get(..close_rel)
                    && !inner.is_empty()
                {
                    out.push(RichTextSpan::styled(
                        inner,
                        RichTextStyle::Spoiler { revealed: false },
                    ));
                }
                idx += 2 + close_rel + 2;
                text_start = idx;
                prev_ch = Some('<');
                continue;
            }
            no_spoiler_close = true;
        }

        // 2. Inline code: `code`
        if !no_code_close
            && let Some(after_tick) = rem.strip_prefix('`')
        {
            match after_tick.find('`') {
                Some(close_rel) if close_rel > 0 => {
                    if let Some(prefix) = input.get(text_start..idx) {
                        push_md_text(out, prefix, base_style, base_bold);
                    }
                    if let Some(code_inner) = after_tick.get(..close_rel) {
                        out.push(RichTextSpan::styled(code_inner, RichTextStyle::InlineCode));
                    }
                    idx += 1 + close_rel + 1;
                    text_start = idx;
                    prev_ch = Some('`');
                    continue;
                }
                None => {
                    no_code_close = true;
                }
                Some(_) => {}
            }
        }

        // 3. Bold: **text**
        if !no_bold_close
            && let Some(after_stars) = rem.strip_prefix("**")
        {
            match after_stars.find("**") {
                Some(close_rel) if close_rel > 0 => {
                    if let Some(prefix) = input.get(text_start..idx) {
                        push_md_text(out, prefix, base_style, base_bold);
                    }
                    if let Some(inner) = after_stars.get(..close_rel) {
                        let unescaped = unescape_markdown_punctuation(inner);
                        push_md_text(out, &unescaped, base_style, true);
                    }
                    idx += 2 + close_rel + 2;
                    text_start = idx;
                    prev_ch = Some('*');
                    continue;
                }
                None => {
                    no_bold_close = true;
                }
                Some(_) => {}
            }
        }

        // 3b. Strikethrough: ~~text~~
        if !no_strike_close
            && let Some(after_tildes) = rem.strip_prefix("~~")
        {
            match after_tildes.find("~~") {
                Some(close_rel) if close_rel > 0 => {
                    if let Some(prefix) = input.get(text_start..idx) {
                        push_md_text(out, prefix, base_style, base_bold);
                    }
                    if let Some(inner) = after_tildes.get(..close_rel) {
                        let unescaped = unescape_markdown_punctuation(inner);
                        push_md_text(out, &unescaped, RichTextStyle::Muted, base_bold);
                    }
                    idx += 2 + close_rel + 2;
                    text_start = idx;
                    prev_ch = Some('~');
                    continue;
                }
                None => {
                    no_strike_close = true;
                }
                Some(_) => {}
            }
        }

        // 3c. Italic: *text* (avoiding ** and leading whitespace inside `* `)
        if !no_italic_close
            && let Some(after_star) = rem.strip_prefix('*')
            && !after_star.starts_with('*')
            && !after_star.starts_with(char::is_whitespace)
        {
            match after_star.find('*') {
                Some(close_rel) if close_rel > 0 => {
                    if let Some(prefix) = input.get(text_start..idx) {
                        push_md_text(out, prefix, base_style, base_bold);
                    }
                    if let Some(inner) = after_star.get(..close_rel) {
                        let unescaped = unescape_markdown_punctuation(inner);
                        push_md_text(out, &unescaped, base_style, base_bold);
                    }
                    idx += 1 + close_rel + 1;
                    text_start = idx;
                    prev_ch = Some('*');
                    continue;
                }
                None => {
                    no_italic_close = true;
                }
                Some(_) => {}
            }
        }

        // 4. Markdown link: [label](url) (rejecting nested/stray brackets and balancing parens in URL)
        if idx >= no_link_close_paren_until
            && let Some(after_bracket) = rem.strip_prefix('[')
            && let Some(mid_rel) = find_markdown_link_label_end(after_bracket)
            && let Some(after_mid) = after_bracket.get(mid_rel + 2..)
        {
            match find_markdown_link_url_end(after_mid) {
                MarkdownLinkUrlEnd::Found(close_rel) => {
                    let label = after_bracket.get(..mid_rel).unwrap_or("");
                    let url = after_mid.get(..close_rel).unwrap_or("").trim();
                    if !label.is_empty() && !url.is_empty() {
                        let label_unescaped = unescape_markdown_punctuation(label);
                        if let Some(prefix) = input.get(text_start..idx) {
                            push_md_text(out, prefix, base_style, base_bold);
                        }
                        if let Some(target) = resolve_link(MarkdownLinkTarget::Url(url)) {
                            let mut span = RichTextSpan::link(label_unescaped.into_owned(), target);
                            span.bold = base_bold;
                            out.push(span);
                        } else {
                            push_md_text(out, &label_unescaped, base_style, base_bold);
                        }
                        idx += 1 + mid_rel + 2 + close_rel + 1;
                        text_start = idx;
                        prev_ch = Some(')');
                        continue;
                    }
                }
                MarkdownLinkUrlEnd::NoCloseParenUntil(stop_rel) => {
                    no_link_close_paren_until = idx + 1 + mid_rel + 2 + stop_rel;
                }
                MarkdownLinkUrlEnd::Unbalanced => {}
            }
        }

        // 5. Bare URL: http(s)://...
        let scheme_len = if rem.starts_with("https://") {
            Some(8usize)
        } else if rem.starts_with("http://") {
            Some(7usize)
        } else {
            None
        };
        if let Some(slen) = scheme_len {
            let raw_len: usize = rem
                .chars()
                .take_while(|c| !c.is_whitespace() && !matches!(*c, '"' | '\'' | '<' | '>'))
                .map(char::len_utf8)
                .sum();
            if let Some(raw_slice) = rem.get(..raw_len)
                && let Some(clean) = trim_url_candidate(raw_slice, slen)
            {
                if let Some(prefix) = input.get(text_start..idx) {
                    push_md_text(out, prefix, base_style, base_bold);
                }
                if let Some(target) = resolve_link(MarkdownLinkTarget::Url(clean)) {
                    let mut span = RichTextSpan::link(clean, target);
                    span.bold = base_bold;
                    out.push(span);
                } else {
                    push_md_text(out, clean, base_style, base_bold);
                }
                idx += clean.len();
                text_start = idx;
                prev_ch = clean.chars().next_back();
                continue;
            }
        }

        // 6. Reddit shorthand mentions: /r/<sub>, r/<sub>, /u/<user>, u/<user>
        if is_md_boundary(prev_ch) {
            let mention = if let Some(rest) = rem.strip_prefix("/r/").or_else(|| rem.strip_prefix("r/")) {
                let prefix_len = if rem.starts_with('/') { 3 } else { 2 };
                let name_len: usize = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '+')
                    .map(char::len_utf8)
                    .sum();
                if name_len >= 2 {
                    rest.get(..name_len)
                        .map(|name| (prefix_len + name_len, MarkdownLinkTarget::Subreddit(name)))
                } else {
                    None
                }
            } else if let Some(rest) = rem.strip_prefix("/u/").or_else(|| rem.strip_prefix("u/")) {
                let prefix_len = if rem.starts_with('/') { 3 } else { 2 };
                let name_len: usize = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                    .map(char::len_utf8)
                    .sum();
                if name_len >= 2 {
                    rest.get(..name_len)
                        .map(|name| (prefix_len + name_len, MarkdownLinkTarget::User(name)))
                } else {
                    None
                }
            } else {
                None
            };

            if let Some((tok_len, target_kind)) = mention
                && let Some(tok_str) = rem.get(..tok_len)
                && let Some(target) = resolve_link(target_kind)
            {
                if let Some(prefix) = input.get(text_start..idx) {
                    push_md_text(out, prefix, base_style, base_bold);
                }
                let mut span = RichTextSpan::link(tok_str, target);
                span.bold = base_bold;
                out.push(span);
                idx += tok_len;
                text_start = idx;
                prev_ch = tok_str.chars().next_back();
                continue;
            }
        }

        let Some(ch) = rem.chars().next() else {
            break;
        };
        prev_ch = Some(ch);
        idx += ch.len_utf8();
    }

    if text_start < input.len()
        && let Some(tail) = input.get(text_start..)
    {
        push_md_text(out, tail, base_style, base_bold);
    }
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

    #[test]
    fn decode_html_entities_and_parse_markdown_spans_cover_reddit_formatting() {
        assert_eq!(
            decode_html_entities("a &amp; b &lt;c&gt; &#39;d&#39; &#x2014; &hellip;"),
            "a & b <c> 'd' — …"
        );

        let md = concat!(
            "# Heading\n",
            "> quoted line with **bold** and `code`\n",
            "Check [docs](https://rust-lang.org), r/rust, /u/alice, and >!secret!<.\n",
            "```\nfn main() {}\n```"
        );
        let spans = parse_markdown_spans(md, |t| match t {
            MarkdownLinkTarget::Url(u) => Some(SampleLink::Url(u.to_string())),
            MarkdownLinkTarget::Subreddit(s) => Some(SampleLink::Hashtag(s.to_string())),
            MarkdownLinkTarget::User(u) => Some(SampleLink::Mention(u.to_string())),
        });

        assert!(spans.iter().any(|s| s.text == "Heading" && s.bold));
        assert!(spans.iter().any(|s| s.style == RichTextStyle::Quote && s.text.contains("quoted")));
        assert!(spans.iter().any(|s| s.text == "bold" && s.bold));
        assert!(spans.iter().any(|s| s.text == "code" && s.style == RichTextStyle::InlineCode));
        assert!(spans.iter().any(|s| {
            s.text == "docs" && s.link == Some(SampleLink::Url("https://rust-lang.org".to_string()))
        }));
        assert!(spans.iter().any(|s| {
            s.text == "r/rust" && s.link == Some(SampleLink::Hashtag("rust".to_string()))
        }));
        assert!(spans.iter().any(|s| {
            s.text == "/u/alice" && s.link == Some(SampleLink::Mention("alice".to_string()))
        }));
        assert!(spans.iter().any(|s| {
            s.text == "secret" && s.style == RichTextStyle::Spoiler { revealed: false }
        }));
        assert!(spans.iter().any(|s| {
            s.text == "fn main() {}" && s.style == RichTextStyle::BlockCode
        }));
    }

    #[test]
    fn parse_markdown_spans_unescapes_commonmark_backslashes_and_strips_object_replacement_char() {
        let md = concat!(
            "\\> quoted lookalike from Fancy Pants editor\n",
            "\\*not italic\\*, \\*\\*not bold\\*\\*, \\`not code\\`, \\\\literal backslash\n",
            "Windows path C:\\Users\\demo stays intact and `a\\>b` code keeps backslash\n",
            "Copy-pasted text with \u{FFFC} object replacement char"
        );
        let spans = parse_markdown_spans(md, |_| Option::<SampleLink>::None);
        let joined: String = spans.iter().map(|s| s.text.as_str()).collect();

        assert!(
            joined.starts_with("> quoted lookalike"),
            "escaped \\> at line start must render literal '>' without backslash, got: {joined:?}"
        );
        assert!(
            !spans.iter().any(|s| s.style == RichTextStyle::Quote),
            "escaped \\> at line start must not be styled as a blockquote"
        );
        assert!(
            joined.contains("*not italic*, **not bold**, `not code`, \\literal backslash"),
            "CommonMark ASCII punctuation backslash escapes must unescape cleanly, got: {joined:?}"
        );
        assert!(
            joined.contains("C:\\Users\\demo"),
            "non-punctuation backslashes must be preserved, got: {joined:?}"
        );
        assert!(
            spans
                .iter()
                .any(|s| s.style == RichTextStyle::InlineCode && s.text == "a\\>b"),
            "inline code must preserve backslashes verbatim, got: {spans:?}"
        );
        assert!(
            !joined.contains('\u{FFFC}'),
            "U+FFFC Object Replacement Character must be stripped, got: {joined:?}"
        );
    }

    #[test]
    fn decode_html_entities_preserves_valid_entity_after_stray_ampersand_and_md_links_balance_parens() {
        assert_eq!(decode_html_entities("&&amp; a&b&lt;c"), "&& a&b<c");

        let md = "See [Rust](https://en.wikipedia.org/wiki/Rust_(programming_language)) and [note] then [docs](https://rust-lang.org).";
        let spans = parse_markdown_spans(md, |t| match t {
            MarkdownLinkTarget::Url(u) => Some(SampleLink::Url(u.to_string())),
            _ => None,
        });
        assert!(
            spans.iter().any(|s| {
                s.text == "Rust"
                    && s.link
                        == Some(SampleLink::Url(
                            "https://en.wikipedia.org/wiki/Rust_(programming_language)".to_string(),
                        ))
            }),
            "balanced parens in Markdown link URL must not truncate: {spans:?}"
        );
        assert!(
            spans.iter().any(|s| {
                s.text == "docs"
                    && s.link == Some(SampleLink::Url("https://rust-lang.org".to_string()))
            }),
            "preceding stray [note] must not be swallowed into later [docs](url) label: {spans:?}"
        );
        let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(joined, "See Rust and [note] then docs.");
    }

    #[test]
    fn truncate_rich_spans_chars_preserves_styles_and_unicode_boundaries() {
        let spans = vec![
            RichTextSpan::<()>::plain("Check "),
            RichTextSpan::styled(">>999999", RichTextStyle::QuoteLink),
            RichTextSpan::plain(" café teaser"),
        ];

        assert!(truncate_rich_spans_chars(&spans, 0).is_empty());
        assert_eq!(truncate_rich_spans_chars(&spans, 100), spans);

        let cut = truncate_rich_spans_chars(&spans, 12);
        let text: String = cut.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(text, "Check >>999…");
        assert_eq!(cut[1].style, RichTextStyle::QuoteLink);
        assert_eq!(cut[1].text, ">>999");

        let single = truncate_rich_spans_chars(&spans, 1);
        assert_eq!(single, vec![RichTextSpan::plain("…")]);
    }

    #[test]
    fn parse_markdown_inline_handles_50kb_unclosed_spoilers_and_links_in_linear_time() {
        let unclosed_spoilers = ">!".repeat(25_000);
        let unclosed_links = "[a]((".repeat(10_000);

        let start = std::time::Instant::now();
        let _ = parse_markdown_spans(&unclosed_spoilers, |_| Option::<SampleLink>::None);
        let _ = parse_markdown_spans(&unclosed_links, |_| Option::<SampleLink>::None);
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(500),
            "Markdown inline parser took too long ({elapsed:?}), possible O(n^2) regression"
        );
    }
}
