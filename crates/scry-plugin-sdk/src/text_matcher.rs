//! Pre-compiled regular-expression, Unicode case-folded literal, and `@handle` / `#hashtag`
//! boundary text matcher shared across stream filters and in-page search.

use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};

use regex::{Regex, RegexBuilder};
use scry_core::FeedItem;

/// Default compiled DFA/NFA size limit (`1 MiB`) enforced on user-supplied regular expressions.
pub const DEFAULT_REGEX_SIZE_LIMIT: usize = 1 << 20;

static REGEX_COMPILE_COUNT: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone)]
enum MatcherRepr {
    Empty,
    ExactTrimmed {
        target: String,
    },
    AsciiLiteralCi {
        needle_lower: Vec<u8>,
    },
    UnicodeLiteralCi {
        folded_chars: Vec<char>,
    },
    PrefixedTokenCi {
        prefix: char,
        token_folded: Vec<char>,
        token_ascii_lower: Option<Vec<u8>>,
    },
    Regex {
        regex: Regex,
        flags_sig: u8,
    },
}

/// Toolkit-independent pre-compiled text matcher supporting `/pattern/flags` regular expressions,
/// fast ASCII and full Unicode case-insensitive literal substrings, exact trimmed tokens, and
/// word-bounded `#hashtag` / `@handle` tokens.
#[derive(Debug, Clone)]
pub struct CompiledTextMatcher {
    repr: MatcherRepr,
}

impl Default for CompiledTextMatcher {
    fn default() -> Self {
        Self::empty()
    }
}

fn has_regex_metachar(s: &str) -> bool {
    s.bytes().any(|b| {
        matches!(
            b,
            b'.' | b'*'
                | b'+'
                | b'?'
                | b'^'
                | b'$'
                | b'('
                | b')'
                | b'['
                | b']'
                | b'{'
                | b'}'
                | b'|'
                | b'\\'
        )
    })
}

fn is_valid_slash_flag(ch: char) -> bool {
    matches!(ch, 'i' | 'm' | 's' | 'u' | 'c' | 'x')
}

fn is_unquoted_unescaped_slash(prefix_without_open_slash: &str) -> bool {
    let mut backslashes = 0usize;
    for ch in prefix_without_open_slash.chars().rev() {
        if ch == '\\' {
            backslashes += 1;
        } else {
            break;
        }
    }
    backslashes.is_multiple_of(2)
}

fn is_tag_word_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn fold_to_lower_chars(s: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.extend(ch.to_lowercase());
        }
    }
    out
}

fn ascii_ci_is_match(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let m = needle_lower.len();
    if m == 0 || m > haystack.len() {
        return false;
    }
    let first = needle_lower[0];
    let limit = haystack.len() - m;
    let mut i = 0usize;
    while i <= limit {
        if haystack[i].to_ascii_lowercase() == first
            && haystack[i..i + m].eq_ignore_ascii_case(needle_lower)
        {
            return true;
        }
        i += 1;
    }
    false
}

fn ascii_ci_find_ranges(haystack_str: &str, needle_lower: &[u8]) -> Vec<Range<usize>> {
    let h = haystack_str.as_bytes();
    let m = needle_lower.len();
    if m == 0 || m > h.len() {
        return Vec::new();
    }
    let first = needle_lower[0];
    let limit = h.len() - m;
    let mut ranges = Vec::new();
    let mut i = 0usize;
    while i <= limit {
        if h[i].to_ascii_lowercase() == first
            && h[i..i + m].eq_ignore_ascii_case(needle_lower)
            && haystack_str.is_char_boundary(i)
            && haystack_str.is_char_boundary(i + m)
        {
            ranges.push(i..(i + m));
            i += m;
        } else {
            i += 1;
        }
    }
    ranges
}

struct FoldedHaystackEntry {
    ch: char,
    start_byte: usize,
    end_byte: usize,
}

fn fold_haystack_with_byte_bounds(haystack: &str) -> Vec<FoldedHaystackEntry> {
    let mut out = Vec::with_capacity(haystack.len());
    for (start_byte, ch) in haystack.char_indices() {
        let end_byte = start_byte + ch.len_utf8();
        if ch.is_ascii() {
            out.push(FoldedHaystackEntry {
                ch: ch.to_ascii_lowercase(),
                start_byte,
                end_byte,
            });
        } else {
            for lc in ch.to_lowercase() {
                out.push(FoldedHaystackEntry {
                    ch: lc,
                    start_byte,
                    end_byte,
                });
            }
        }
    }
    out
}

fn unicode_ci_find_ranges(
    haystack: &str,
    needle_folded: &[char],
    stop_after_first: bool,
) -> Vec<Range<usize>> {
    let m = needle_folded.len();
    if m == 0 || haystack.is_empty() {
        return Vec::new();
    }
    let folded = fold_haystack_with_byte_bounds(haystack);
    if m > folded.len() {
        return Vec::new();
    }
    let first = needle_folded[0];
    let limit = folded.len() - m;
    let mut ranges = Vec::new();
    let mut i = 0usize;
    while i <= limit {
        // Ensure match begins and ends on full source scalar boundaries even when a single
        // uppercase character expands into multiple lowercase scalars (e.g. U+0130).
        let starts_on_char = i == 0 || folded[i - 1].start_byte != folded[i].start_byte;
        let ends_on_char =
            i + m == folded.len() || folded[i + m - 1].end_byte != folded[i + m].end_byte;
        if starts_on_char
            && ends_on_char
            && folded[i].ch == first
            && folded[i..i + m]
                .iter()
                .zip(needle_folded.iter())
                .all(|(entry, &n)| entry.ch == n)
        {
            let start_b = folded[i].start_byte;
            let end_b = folded[i + m - 1].end_byte;
            if start_b < end_b
                && haystack.is_char_boundary(start_b)
                && haystack.is_char_boundary(end_b)
            {
                ranges.push(start_b..end_b);
                if stop_after_first {
                    return ranges;
                }
                i += m;
                continue;
            }
        }
        i += 1;
    }
    ranges
}

fn prefixed_token_find_ranges(
    haystack: &str,
    prefix: char,
    token_folded: &[char],
    stop_after_first: bool,
) -> Vec<Range<usize>> {
    if token_folded.is_empty() || !haystack.contains(prefix) {
        return Vec::new();
    }
    let folded = fold_haystack_with_byte_bounds(haystack);
    let m = token_folded.len();
    if folded.len() < 1 + m {
        return Vec::new();
    }
    let limit = folded.len() - (1 + m);
    let mut ranges = Vec::new();
    let mut i = 0usize;
    while i <= limit {
        let starts_on_char = i == 0 || folded[i - 1].start_byte != folded[i].start_byte;
        if starts_on_char && folded[i].ch == prefix {
            let prev_is_word = i > 0 && is_tag_word_char(folded[i - 1].ch);
            let tok_start = i + 1;
            let tok_end = tok_start + m;
            let ends_on_char =
                tok_end == folded.len() || folded[tok_end - 1].end_byte != folded[tok_end].end_byte;
            if !prev_is_word
                && ends_on_char
                && folded[tok_start..tok_end]
                    .iter()
                    .zip(token_folded.iter())
                    .all(|(entry, &t)| entry.ch == t)
            {
                let next_is_word = tok_end < folded.len() && is_tag_word_char(folded[tok_end].ch);
                if !next_is_word {
                    let start_b = folded[i].start_byte;
                    let end_b = folded[tok_end - 1].end_byte;
                    if start_b < end_b
                        && haystack.is_char_boundary(start_b)
                        && haystack.is_char_boundary(end_b)
                    {
                        ranges.push(start_b..end_b);
                        if stop_after_first {
                            return ranges;
                        }
                        i = tok_end;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    ranges
}

impl CompiledTextMatcher {
    pub fn empty() -> Self {
        Self {
            repr: MatcherRepr::Empty,
        }
    }

    /// Monotonic count of `RegexBuilder::build()` invocations performed by `CompiledTextMatcher`.
    pub fn regex_compile_count() -> usize {
        REGEX_COMPILE_COUNT.load(Ordering::Relaxed)
    }

    /// Extracts `(pattern, flags)` when `raw` has `/pattern/flags` syntax with valid regex flags
    /// (`i`, `m`, `s`, `u`, `c`, `x`) and an unescaped closing `/`.
    pub fn parse_slash_regex(raw: &str) -> Option<(&str, &str)> {
        let trimmed = raw.trim();
        if !trimmed.starts_with('/') || trimmed.len() < 2 {
            return None;
        }
        let last_slash = trimmed.rfind('/')?;
        if last_slash == 0 {
            return None;
        }
        let pattern = &trimmed[1..last_slash];
        if pattern.is_empty() || !is_unquoted_unescaped_slash(pattern) {
            return None;
        }
        let flags = &trimmed[last_slash + 1..];
        if !flags.chars().all(is_valid_slash_flag) {
            return None;
        }
        Some((pattern, flags))
    }

    /// Pre-compiles an exact trimmed-string matcher (used for exact IDs, post numbers, and hashes).
    pub fn exact_trimmed(target: &str) -> Self {
        let clean = target.trim();
        if clean.is_empty() {
            return Self::empty();
        }
        Self {
            repr: MatcherRepr::ExactTrimmed {
                target: clean.to_string(),
            },
        }
    }

    /// Pre-compiles a case-insensitive literal substring matcher using an ASCII byte-window fast
    /// path when `pattern` is pure ASCII and full Unicode case-folding otherwise.
    pub fn literal_case_insensitive(pattern: &str) -> Self {
        let trimmed = pattern.trim();
        if trimmed.is_empty() {
            return Self::empty();
        }
        if trimmed.is_ascii() {
            Self {
                repr: MatcherRepr::AsciiLiteralCi {
                    needle_lower: trimmed.as_bytes().to_ascii_lowercase(),
                },
            }
        } else {
            let folded_chars = fold_to_lower_chars(trimmed);
            if folded_chars.is_empty() {
                Self::empty()
            } else {
                Self {
                    repr: MatcherRepr::UnicodeLiteralCi { folded_chars },
                }
            }
        }
    }

    /// Pre-compiles a word-bounded `#hashtag` case-insensitive matcher.
    pub fn hashtag(raw_tag: &str) -> Self {
        Self::prefixed_token('#', raw_tag)
    }

    /// Pre-compiles a word-bounded `@handle` case-insensitive matcher.
    pub fn handle(raw_handle: &str) -> Self {
        Self::prefixed_token('@', raw_handle)
    }

    fn prefixed_token(prefix: char, raw_token: &str) -> Self {
        let clean = raw_token.trim().trim_start_matches(prefix).trim();
        if clean.is_empty() {
            return Self::empty();
        }
        let token_folded = fold_to_lower_chars(clean);
        if token_folded.is_empty() {
            return Self::empty();
        }
        let token_ascii_lower = clean.is_ascii().then(|| clean.as_bytes().to_ascii_lowercase());
        Self {
            repr: MatcherRepr::PrefixedTokenCi {
                prefix,
                token_folded,
                token_ascii_lower,
            },
        }
    }

    fn build_regex(
        pattern: &str,
        case_insensitive: bool,
        multi_line: bool,
        dot_matches_new_line: bool,
        unicode: bool,
        ignore_whitespace: bool,
    ) -> Result<Self, String> {
        REGEX_COMPILE_COUNT.fetch_add(1, Ordering::Relaxed);
        let mut builder = RegexBuilder::new(pattern);
        builder
            .case_insensitive(case_insensitive)
            .multi_line(multi_line)
            .dot_matches_new_line(dot_matches_new_line)
            .unicode(unicode)
            .ignore_whitespace(ignore_whitespace)
            .size_limit(DEFAULT_REGEX_SIZE_LIMIT);
        let regex = builder
            .build()
            .map_err(|e| format!("Invalid regular expression: {e}"))?;
        let flags_sig = u8::from(case_insensitive)
            | (u8::from(multi_line) << 1)
            | (u8::from(dot_matches_new_line) << 2)
            | (u8::from(unicode) << 3)
            | (u8::from(ignore_whitespace) << 4);
        Ok(Self {
            repr: MatcherRepr::Regex { regex, flags_sig },
        })
    }

    /// Compiles a `/pattern/flags` expression (`i`, `m`, `s`, `u`, `c`, `x`), returning a
    /// descriptive syntax error rather than panicking when invalid.
    pub fn try_compile_slash_regex(
        pattern: &str,
        flags: &str,
        default_case_insensitive: bool,
    ) -> Result<Self, String> {
        if pattern.is_empty() {
            return Err("Regular expression pattern cannot be empty.".to_string());
        }
        for ch in flags.chars() {
            if !is_valid_slash_flag(ch) {
                return Err(format!("Unsupported regular expression flag '{ch}'."));
            }
        }
        let case_insensitive = if flags.contains('c') {
            false
        } else if flags.contains('i') {
            true
        } else {
            default_case_insensitive
        };
        let multi_line = flags.contains('m');
        let dot_matches_new_line = flags.contains('s');
        let ignore_whitespace = flags.contains('x');
        Self::build_regex(
            pattern,
            case_insensitive,
            multi_line,
            dot_matches_new_line,
            true,
            ignore_whitespace,
        )
    }

    /// Validates and pre-compiles either `/pattern/flags` or a raw regular expression `pattern`.
    pub fn try_compile_regex_or_slash(
        raw: &str,
        default_case_insensitive: bool,
    ) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Filter pattern cannot be empty.".to_string());
        }
        if let Some((pat, flags)) = Self::parse_slash_regex(trimmed) {
            return Self::try_compile_slash_regex(pat, flags, default_case_insensitive);
        }
        Self::build_regex(trimmed, default_case_insensitive, false, false, true, false)
    }

    /// Pre-compiles an interactive in-page search or quick-filter query:
    /// - `/pattern/flags` when flags are present or `pattern` contains regex metacharacters
    ///   (preserving bare board paths like `/g/` as literals),
    /// - case-insensitive Unicode regex when `query` contains regex metacharacters,
    /// - fast ASCII / Unicode case-insensitive literal substring otherwise (and as a graceful
    ///   fallback if a user is mid-typing an unclosed regex).
    pub fn compile_search(query: &str) -> Self {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Self::empty();
        }
        if let Some((pat, flags)) = Self::parse_slash_regex(trimmed)
            && (!flags.is_empty() || has_regex_metachar(pat))
        {
            return Self::try_compile_slash_regex(pat, flags, true)
                .unwrap_or_else(|_| Self::literal_case_insensitive(pat));
        }
        if !has_regex_metachar(trimmed) {
            return Self::literal_case_insensitive(trimmed);
        }
        Self::build_regex(trimmed, true, false, false, true, false)
            .unwrap_or_else(|_| Self::literal_case_insensitive(trimmed))
    }

    /// Pre-compiles a stream filter rule pattern (`#hashtag` boundary, `@handle` boundary,
    /// `/pattern/flags` regex, or Unicode case-insensitive substring/regex).
    pub fn compile_filter_pattern(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::empty();
        }
        if let Some((pat, flags)) = Self::parse_slash_regex(trimmed) {
            return Self::try_compile_slash_regex(pat, flags, true)
                .unwrap_or_else(|_| Self::literal_case_insensitive(pat));
        }
        if let Some(tag) = trimmed.strip_prefix('#')
            && !tag.is_empty()
            && tag.chars().all(is_tag_word_char)
        {
            return Self::hashtag(trimmed);
        }
        if let Some(handle) = trimmed.strip_prefix('@')
            && !handle.is_empty()
            && handle.chars().all(is_tag_word_char)
        {
            return Self::handle(trimmed);
        }
        Self::literal_case_insensitive(trimmed)
    }

    pub fn is_empty(&self) -> bool {
        matches!(self.repr, MatcherRepr::Empty)
    }

    /// Deterministic `u64` fingerprint of this compiled matcher for visibility/layout cache keys.
    pub fn signature_hash(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        match &self.repr {
            MatcherRepr::Empty => 0u8.hash(&mut h),
            MatcherRepr::ExactTrimmed { target } => {
                1u8.hash(&mut h);
                target.hash(&mut h);
            }
            MatcherRepr::AsciiLiteralCi { needle_lower } => {
                2u8.hash(&mut h);
                needle_lower.hash(&mut h);
            }
            MatcherRepr::UnicodeLiteralCi { folded_chars } => {
                3u8.hash(&mut h);
                folded_chars.hash(&mut h);
            }
            MatcherRepr::PrefixedTokenCi {
                prefix,
                token_folded,
                ..
            } => {
                4u8.hash(&mut h);
                prefix.hash(&mut h);
                token_folded.hash(&mut h);
            }
            MatcherRepr::Regex { regex, flags_sig } => {
                5u8.hash(&mut h);
                regex.as_str().hash(&mut h);
                flags_sig.hash(&mut h);
            }
        }
        h.finish()
    }

    /// Returns `true` when `haystack` matches this pre-compiled matcher.
    pub fn is_match(&self, haystack: &str) -> bool {
        match &self.repr {
            MatcherRepr::Empty => false,
            MatcherRepr::Regex { regex, .. } => regex.is_match(haystack),
            MatcherRepr::ExactTrimmed { target } => {
                !haystack.is_empty() && haystack.trim() == target.as_str()
            }
            MatcherRepr::AsciiLiteralCi { needle_lower } => {
                !haystack.is_empty() && ascii_ci_is_match(haystack.as_bytes(), needle_lower)
            }
            MatcherRepr::UnicodeLiteralCi { folded_chars } => {
                !haystack.is_empty()
                    && !unicode_ci_find_ranges(haystack, folded_chars, true).is_empty()
            }
            MatcherRepr::PrefixedTokenCi {
                prefix,
                token_folded,
                ..
            } => {
                !haystack.is_empty()
                    && !prefixed_token_find_ranges(haystack, *prefix, token_folded, true).is_empty()
            }
        }
    }

    /// Returns `true` if any non-empty string in `fields` matches.
    pub fn matches_any(&self, fields: &[&str]) -> bool {
        if self.is_empty() {
            return false;
        }
        fields.iter().any(|f| !f.is_empty() && self.is_match(f))
    }

    /// Returns the first UTF-8 byte range `(start, end)` matching `haystack`, if any.
    pub fn first_match_range(&self, haystack: &str) -> Option<(usize, usize)> {
        if haystack.is_empty() {
            return None;
        }
        match &self.repr {
            MatcherRepr::Empty => None,
            MatcherRepr::Regex { regex, .. } => regex.find(haystack).map(|m| (m.start(), m.end())),
            MatcherRepr::ExactTrimmed { target } => {
                let trimmed = haystack.trim();
                if trimmed == target.as_str() {
                    let start = haystack.find(trimmed).unwrap_or(0);
                    Some((start, start + trimmed.len()))
                } else {
                    None
                }
            }
            MatcherRepr::AsciiLiteralCi { needle_lower } => {
                let nlen = needle_lower.len();
                if nlen == 0 || haystack.len() < nlen {
                    return None;
                }
                let bytes = haystack.as_bytes();
                for i in 0..=(bytes.len() - nlen) {
                    if bytes[i..i + nlen]
                        .iter()
                        .zip(needle_lower.iter())
                        .all(|(&h, &n)| h.to_ascii_lowercase() == n)
                    {
                        return Some((i, i + nlen));
                    }
                }
                None
            }
            MatcherRepr::UnicodeLiteralCi { folded_chars } => {
                unicode_ci_find_ranges(haystack, folded_chars, true)
                    .into_iter()
                    .next()
                    .map(|r| (r.start, r.end))
            }
            MatcherRepr::PrefixedTokenCi {
                prefix,
                token_folded,
                ..
            } => prefixed_token_find_ranges(haystack, *prefix, token_folded, true)
                .into_iter()
                .next()
                .map(|r| (r.start, r.end)),
        }
    }

    /// Matches `candidate` as a bare unprefixed token (e.g. matching author `handle` against an
    /// `@handle` matcher without allocating an intermediate `@`-prefixed string).
    pub fn matches_bare_token(&self, candidate: &str) -> bool {
        match &self.repr {
            MatcherRepr::PrefixedTokenCi {
                prefix,
                token_folded,
                token_ascii_lower,
            } => {
                let clean = candidate.trim().trim_start_matches(*prefix).trim();
                if clean.is_empty() {
                    return false;
                }
                if let Some(ascii_lower) = token_ascii_lower
                    && clean.is_ascii()
                {
                    return clean.as_bytes().eq_ignore_ascii_case(ascii_lower);
                }
                fold_to_lower_chars(clean) == *token_folded
            }
            _ => self.is_match(candidate),
        }
    }

    /// Returns sorted, non-overlapping, non-empty valid UTF-8 char-boundary byte ranges in
    /// `haystack` for inline search or filter highlighting.
    pub fn find_ranges(&self, haystack: &str) -> Vec<Range<usize>> {
        if haystack.is_empty() {
            return Vec::new();
        }
        match &self.repr {
            MatcherRepr::Empty => Vec::new(),
            MatcherRepr::ExactTrimmed { target } => {
                let trimmed = haystack.trim();
                if trimmed != target.as_str() {
                    return Vec::new();
                }
                let start = trimmed.as_ptr() as usize - haystack.as_ptr() as usize;
                let end = start + trimmed.len();
                if start < end
                    && end <= haystack.len()
                    && haystack.is_char_boundary(start)
                    && haystack.is_char_boundary(end)
                {
                    std::iter::once(start..end).collect()
                } else {
                    Vec::new()
                }
            }
            MatcherRepr::AsciiLiteralCi { needle_lower } => {
                ascii_ci_find_ranges(haystack, needle_lower)
            }
            MatcherRepr::UnicodeLiteralCi { folded_chars } => {
                unicode_ci_find_ranges(haystack, folded_chars, false)
            }
            MatcherRepr::PrefixedTokenCi {
                prefix,
                token_folded,
                ..
            } => prefixed_token_find_ranges(haystack, *prefix, token_folded, false),
            MatcherRepr::Regex { regex, .. } => regex
                .find_iter(haystack)
                .map(|m| m.start()..m.end())
                .filter(|r| {
                    r.start < r.end
                        && r.end <= haystack.len()
                        && haystack.is_char_boundary(r.start)
                        && haystack.is_char_boundary(r.end)
                })
                .collect(),
        }
    }
}

/// Returns `true` if `item` matches `matcher` across `title`, `author`, `handle_or_subtitle`,
/// `body_summary`, or `source_label`.
pub fn feed_item_matches_matcher(item: &FeedItem, matcher: &CompiledTextMatcher) -> bool {
    if matcher.is_empty() {
        return false;
    }
    item.title.as_deref().is_some_and(|t| matcher.is_match(t))
        || item.author.as_deref().is_some_and(|a| matcher.is_match(a))
        || item
            .handle_or_subtitle
            .as_deref()
            .is_some_and(|h| matcher.is_match(h))
        || matcher.is_match(&item.body_summary)
        || matcher.is_match(&item.source_label)
}

/// Returns ascending indices of all [`FeedItem`]s matching `query` using a single pre-compiled
/// [`CompiledTextMatcher`].
pub fn matching_feed_item_indices(items: &[FeedItem], query: &str) -> Vec<usize> {
    let matcher = CompiledTextMatcher::compile_search(query);
    if matcher.is_empty() {
        return Vec::new();
    }
    items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| feed_item_matches_matcher(item, &matcher).then_some(idx))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_text_matcher_slash_regex_unicode_folding_boundaries_and_utf8_ranges() {
        // 1. /pattern/flags regular expressions (i, m, s, u, c) + UTF-8 byte ranges
        let before_compiles = CompiledTextMatcher::regex_compile_count();
        let slash_ci = CompiledTextMatcher::compile_search("/rust|tokio/i");
        assert!(!slash_ci.is_empty());
        assert_eq!(
            CompiledTextMatcher::regex_compile_count(),
            before_compiles + 1,
            "Compiling one /pattern/flags matcher must invoke RegexBuilder exactly once"
        );
        let sample = "🦀 Rust async on TOKIO runtime!";
        assert!(slash_ci.is_match(sample));
        let ranges = slash_ci.find_ranges(sample);
        assert_eq!(ranges.len(), 2);
        for r in &ranges {
            assert!(sample.is_char_boundary(r.start));
            assert!(sample.is_char_boundary(r.end));
        }
        assert_eq!(&sample[ranges[0].clone()], "Rust");
        assert_eq!(&sample[ranges[1].clone()], "TOKIO");

        // Evaluating across 500 haystacks must NEVER recompile regexes!
        let compiles_after_init = CompiledTextMatcher::regex_compile_count();
        for i in 0..500 {
            let line = format!("Post #{i} mentions Tokio and Rust");
            assert!(slash_ci.is_match(&line));
        }
        assert_eq!(
            CompiledTextMatcher::regex_compile_count(),
            compiles_after_init,
            "Matching posts with a pre-compiled matcher must perform zero regex recompilations"
        );

        // /pattern/c forces case-sensitivity
        let slash_cs = CompiledTextMatcher::compile_search("/Rust/c");
        assert!(slash_cs.is_match("Hello Rust"));
        assert!(!slash_cs.is_match("hello rust"));

        // Invalid regex syntax never panics: returns Err on strict validation and literal fallback on search
        assert!(CompiledTextMatcher::try_compile_regex_or_slash("[unclosed", true).is_err());
        let fallback = CompiledTextMatcher::compile_search("[unclosed");
        assert!(fallback.is_match("literal [UNCLOSED bracket"));
        assert!(!fallback.is_match("no bracket here"));

        // Board path literal `/g/` must match `/g/` literally rather than every `'g'`
        let board_lit = CompiledTextMatcher::compile_search("/g/");
        assert!(board_lit.is_match("/g/ - Technology"));
        assert!(!board_lit.is_match("dog and cat"));

        // 2. Non-ASCII Unicode case-folding (Latin, Cyrillic, Greek) + valid UTF-8 byte ranges
        let uni_lit = CompiledTextMatcher::literal_case_insensitive("über");
        let uni_text = "Café ÜBER alles — über cool";
        assert!(uni_lit.is_match(uni_text));
        let uni_ranges = uni_lit.find_ranges(uni_text);
        assert_eq!(uni_ranges.len(), 2);
        assert_eq!(&uni_text[uni_ranges[0].clone()], "ÜBER");
        assert_eq!(&uni_text[uni_ranges[1].clone()], "über");

        let cyr_search = CompiledTextMatcher::compile_search("москва");
        let cyr_text = "Привет МОСКВА и Санкт-Петербург";
        assert!(cyr_search.is_match(cyr_text));
        let cyr_ranges = cyr_search.find_ranges(cyr_text);
        assert_eq!(cyr_ranges.len(), 1);
        assert_eq!(&cyr_text[cyr_ranges[0].clone()], "МОСКВА");

        let greek_re = CompiledTextMatcher::compile_search("/ωμέγα|άλφα/i");
        let greek_text = "Το ΆΛΦΑ και το ΩΜΈΓΑ";
        let greek_ranges = greek_re.find_ranges(greek_text);
        assert_eq!(greek_ranges.len(), 2);
        assert_eq!(&greek_text[greek_ranges[0].clone()], "ΆΛΦΑ");
        assert_eq!(&greek_text[greek_ranges[1].clone()], "ΩΜΈΓΑ");

        // 3. #hashtag and @handle token-boundary matchers
        let tag_m = CompiledTextMatcher::hashtag("#RustLang");
        assert!(tag_m.is_match("Loving #rustlang today!"));
        assert!(!tag_m.is_match("Not #rustlang_extra or foo#rustlang"));
        let tag_ranges = tag_m.find_ranges("Check (#RUSTLANG) now");
        assert_eq!(tag_ranges.len(), 1);
        assert_eq!(&"Check (#RUSTLANG) now"[tag_ranges[0].clone()], "#RUSTLANG");

        let handle_m = CompiledTextMatcher::handle("@Rust_Lang");
        assert!(handle_m.is_match("cc @rust_lang for details"));
        assert!(!handle_m.is_match("email user@rust_lang or @rust_lang2"));
        assert!(handle_m.matches_bare_token("RUST_LANG"));
        assert!(handle_m.matches_bare_token("@rust_lang"));
        assert!(!handle_m.matches_bare_token("rust_lang2"));
    }
}
