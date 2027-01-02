//! Core domain models for inline YouTube and X `LinkEmbed` cards (`BodyBlock<M>`,
//! `LinkEmbedSpec<M>`, `LinkEmbedData`, `LinkEmbedState`, `LinkEmbedKey`, `LinkEmbedProvider`),
//! canonical URL extraction/normalization, and line-based interleaved body splitting.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::feed::MediaKey;
use crate::rich_text::{RichTextSpan, scan_url_ranges, trim_url_candidate};

/// Deterministic compact height (in logical pixels, before font scaling) for `Unloaded`,
/// `Loading`, and `Failed` `LinkEmbed` stub bars.
pub const LINK_EMBED_STUB_HEIGHT_PX: f32 = 32.0;

/// Deterministic compact card height (in logical pixels) for a resolved YouTube `LinkEmbed`.
pub const LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX: f32 = 76.0;

/// Fixed 16:9 thumbnail box width (in logical pixels) for a resolved YouTube `LinkEmbed`.
pub const LINK_EMBED_YOUTUBE_THUMB_WIDTH_PX: f32 = 120.0;

/// Fixed 16:9 thumbnail box height (in logical pixels) for a resolved YouTube `LinkEmbed`.
pub const LINK_EMBED_YOUTUBE_THUMB_HEIGHT_PX: f32 = 68.0;

/// Minimum card height (in logical pixels) for a resolved X quote `LinkEmbed`.
pub const LINK_EMBED_X_CARD_MIN_HEIGHT_PX: f32 = 72.0;

/// Maximum card height (in logical pixels) for a resolved X quote `LinkEmbed` (2–4 line cap).
pub const LINK_EMBED_X_CARD_MAX_HEIGHT_PX: f32 = 120.0;

/// Vertical spacing (in logical pixels) between interleaved `BodyBlock` elements.
pub const LINK_EMBED_VERTICAL_GAP_PX: f32 = 6.0;

/// Minimum logical width (in pixels) reserved for an inline `LinkEmbed` card.
pub const LINK_EMBED_MIN_CARD_WIDTH_PX: f32 = 280.0;

/// Deterministic logical height estimate for a single [`LinkEmbedState`] card at `font_scale`.
///
/// When `for_screenshot` is `true`, non-`Loaded` states return `0.0` because unloaded/loading/
/// failed stubs are suppressed from offscreen screenshots.
pub fn estimate_link_embed_height(
    state: &LinkEmbedState,
    font_scale: f32,
    for_screenshot: bool,
) -> f32 {
    let scale = if font_scale.is_finite() {
        font_scale.clamp(0.5, 3.0)
    } else {
        1.0
    };
    match state {
        LinkEmbedState::Unloaded | LinkEmbedState::Loading | LinkEmbedState::Failed(_) => {
            if for_screenshot {
                0.0
            } else {
                (LINK_EMBED_STUB_HEIGHT_PX * scale).round()
            }
        }
        LinkEmbedState::Loaded(data) => match data.provider {
            LinkEmbedProvider::YouTube => {
                (LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX * scale)
                    .max(LINK_EMBED_YOUTUBE_THUMB_HEIGHT_PX + 8.0)
                    .round()
            }
            LinkEmbedProvider::X => {
                let min_h = (LINK_EMBED_X_CARD_MIN_HEIGHT_PX * scale).round();
                let max_h = (LINK_EMBED_X_CARD_MAX_HEIGHT_PX * scale).round();
                let body = data.body_text.as_deref().unwrap_or("");
                let clamped = clamp_x_embed_body_lines(body, 4, 240);
                let line_count = clamped
                    .lines()
                    .map(|l| l.chars().count().max(1).div_ceil(60))
                    .sum::<usize>()
                    .clamp(1, 4);
                let header_and_pad = 36.0 * scale;
                let line_h = 17.0 * scale;
                (header_and_pad + line_h * line_count as f32)
                    .clamp(min_h, max_h)
                    .round()
            }
        },
    }
}

/// Clamps an X embed quote body to at most `max_lines` lines and `max_chars` characters,
/// appending `…` when truncated. Always preserves UTF-8 char boundaries.
pub fn clamp_x_embed_body_lines(text: &str, max_lines: usize, max_chars: usize) -> String {
    let max_lines = max_lines.max(1);
    let max_chars = max_chars.max(16);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let mut char_count = 0usize;
    let mut truncated = false;
    for (idx, line) in trimmed.lines().enumerate() {
        if idx >= max_lines {
            truncated = true;
            break;
        }
        if idx > 0 {
            if char_count + 1 >= max_chars {
                truncated = true;
                break;
            }
            out.push('\n');
            char_count += 1;
        }
        for ch in line.chars() {
            if char_count + 1 >= max_chars {
                truncated = true;
                break;
            }
            out.push(ch);
            char_count += 1;
        }
        if truncated {
            break;
        }
    }
    if truncated {
        let trimmed_end = out.trim_end();
        format!("{trimmed_end}…")
    } else {
        out
    }
}

/// Truncates a display URL or title snippet safely on UTF-8 char boundaries for compact bars.
pub fn truncate_link_embed_snippet(raw: &str, max_chars: usize) -> String {
    let max_chars = max_chars.max(8);
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Supported third-party providers for inline [`LinkEmbedSpec`] preview cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkEmbedProvider {
    YouTube,
    X,
}

impl LinkEmbedProvider {
    pub fn label(self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::X => "X",
        }
    }

    pub fn cache_prefix(self) -> &'static str {
        match self {
            Self::YouTube => "yt",
            Self::X => "x",
        }
    }
}

/// Canonical identifier for an embeddable YouTube video or X status URL.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LinkEmbedKey {
    pub provider: LinkEmbedProvider,
    /// Provider item identifier (11-char YouTube video ID or numeric X status ID).
    pub item_id: String,
    /// Canonical normalized URL used as the oEmbed query target:
    /// - YouTube: `https://www.youtube.com/watch?v={id}`
    /// - X: `https://x.com/{handle}/status/{id}` or `https://x.com/i/status/{id}`
    pub canonical_url: String,
}

impl LinkEmbedKey {
    /// Parses and canonicalizes a raw URL into a [`LinkEmbedKey`] if it targets a supported
    /// YouTube video or X status.
    pub fn parse(raw_url: &str) -> Option<Self> {
        parse_link_embed_url(raw_url).map(|parsed| parsed.key)
    }

    /// Stable provider-scoped cache key (`"yt:{video_id}"` or `"x:{status_id}"`) that deduplicates
    /// all URL variants pointing to the same item.
    pub fn cache_key(&self) -> String {
        format!("{}:{}", self.provider.cache_prefix(), self.item_id)
    }

    /// Returns the playback URL for this embed, preserving an optional YouTube start timestamp
    /// (`&t={secs}s`) when present.
    pub fn playback_url(&self, start_seconds: Option<u64>) -> String {
        match (self.provider, start_seconds.filter(|&s| s > 0)) {
            (LinkEmbedProvider::YouTube, Some(secs)) => {
                format!("{}&t={secs}s", self.canonical_url)
            }
            _ => self.canonical_url.clone(),
        }
    }
}

/// Result of parsing a raw embeddable URL, pairing the canonical [`LinkEmbedKey`] with any
/// optional YouTube playback start timestamp (`&t=` / `?start=` / `#t=`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ParsedLinkEmbedUrl {
    pub key: LinkEmbedKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_seconds: Option<u64>,
}

/// Resolved metadata and optional cached thumbnail key for a [`LinkEmbedSpec`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LinkEmbedData {
    pub provider: LinkEmbedProvider,
    pub canonical_url: String,
    pub display_url: String,
    pub title: String,
    pub author_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_media_key: Option<MediaKey>,
}

/// Lifecycle state of an inline [`LinkEmbedSpec`] card.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LinkEmbedState {
    #[default]
    Unloaded,
    Loading,
    Loaded(Box<LinkEmbedData>),
    Failed(String),
}

impl LinkEmbedState {
    pub fn loaded(data: LinkEmbedData) -> Self {
        Self::Loaded(Box::new(data))
    }

    pub fn as_loaded(&self) -> Option<&LinkEmbedData> {
        match self {
            Self::Loaded(data) => Some(data.as_ref()),
            _ => None,
        }
    }

    pub fn is_loaded(&self) -> bool {
        matches!(self, Self::Loaded(_))
    }
}

/// Toolkit-free specification for a single inline `LinkEmbed` card inside a [`BodyBlock`].
#[derive(Debug, Clone)]
pub struct LinkEmbedSpec<M> {
    pub key: LinkEmbedKey,
    pub raw_url: String,
    pub state: LinkEmbedState,
    pub on_load: Option<M>,
    pub on_primary: Option<M>,
    pub on_open_browser: Option<M>,
    pub hint_id: Option<String>,
}

impl<M> LinkEmbedSpec<M> {
    /// Strips interactive messages and hint badges for pure offscreen screenshot rendering.
    pub fn into_unit(&self) -> LinkEmbedSpec<()> {
        LinkEmbedSpec {
            key: self.key.clone(),
            raw_url: self.raw_url.clone(),
            state: self.state.clone(),
            on_load: None,
            on_primary: None,
            on_open_browser: None,
            hint_id: None,
        }
    }

    /// Maps every attached interactive message using `f`.
    pub fn map_message<N>(self, mut f: impl FnMut(M) -> N) -> LinkEmbedSpec<N> {
        LinkEmbedSpec {
            key: self.key,
            raw_url: self.raw_url,
            state: self.state,
            on_load: self.on_load.map(&mut f),
            on_primary: self.on_primary.map(&mut f),
            on_open_browser: self.on_open_browser.map(&mut f),
            hint_id: self.hint_id,
        }
    }
}

/// Typed interleaved post body block (`Text` spans or an inline `LinkEmbed` card).
#[derive(Debug, Clone)]
pub enum BodyBlock<M> {
    Text(Vec<RichTextSpan<M>>),
    LinkEmbed(LinkEmbedSpec<M>),
}

impl<M> BodyBlock<M> {
    /// Strips interactive links, actions, and hint badges for pure offscreen screenshot rendering.
    pub fn into_unit(&self) -> BodyBlock<()> {
        match self {
            Self::Text(spans) => {
                BodyBlock::Text(spans.iter().map(RichTextSpan::without_link).collect())
            }
            Self::LinkEmbed(spec) => BodyBlock::LinkEmbed(spec.into_unit()),
        }
    }
}

// ---------------------------------------------------------------------------
// Canonical YouTube & X URL parsing
// ---------------------------------------------------------------------------

/// Parses a raw `http://` or `https://` URL into a canonical [`ParsedLinkEmbedUrl`] when it
/// matches a supported YouTube video or X status pattern.
pub fn parse_link_embed_url(raw_url: &str) -> Option<ParsedLinkEmbedUrl> {
    let trimmed = raw_url.trim();
    let (scheme, _) = trimmed.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let scheme_len = scheme.len() + "://".len();
    let cleaned = trim_url_candidate(trimmed, scheme_len)?;
    let rest = cleaned.get(scheme_len..)?;

    let (without_frag, fragment) = match rest.split_once('#') {
        Some((before, frag)) => (before, Some(frag)),
        None => (rest, None),
    };
    let (authority_and_path, query) = match without_frag.split_once('?') {
        Some((before, q)) => (before, Some(q)),
        None => (without_frag, None),
    };
    let (authority, path) = match authority_and_path.find('/') {
        Some(idx) => (&authority_and_path[..idx], &authority_and_path[idx..]),
        None => (authority_and_path, ""),
    };

    if authority.is_empty() || authority.contains('@') {
        return None;
    }

    let host = strip_standard_port(authority)?;
    let host_lower = host.to_ascii_lowercase();

    if is_youtube_short_host(&host_lower) {
        return parse_youtube_short_url(path, query, fragment);
    }
    if is_youtube_host(&host_lower) {
        return parse_youtube_url(path, query, fragment);
    }
    if is_x_host(&host_lower) {
        return parse_x_status_url(path);
    }

    None
}

fn strip_standard_port(authority: &str) -> Option<&str> {
    if authority.starts_with('[') {
        return None;
    }
    match authority.split_once(':') {
        Some((host, port)) => {
            if port == "80" || port == "443" {
                Some(host)
            } else {
                None
            }
        }
        None => Some(authority),
    }
}

fn is_youtube_short_host(host_lower: &str) -> bool {
    matches!(host_lower, "youtu.be" | "www.youtu.be")
}

fn is_youtube_host(host_lower: &str) -> bool {
    matches!(
        host_lower,
        "youtube.com"
            | "www.youtube.com"
            | "m.youtube.com"
            | "music.youtube.com"
            | "youtube-nocookie.com"
            | "www.youtube-nocookie.com"
    )
}

fn is_x_host(host_lower: &str) -> bool {
    matches!(
        host_lower,
        "x.com"
            | "www.x.com"
            | "mobile.x.com"
            | "twitter.com"
            | "www.twitter.com"
            | "mobile.twitter.com"
    )
}

fn is_valid_youtube_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k.eq_ignore_ascii_case(key)
            && !v.is_empty()
        {
            return Some(v);
        }
    }
    None
}

fn parse_youtube_timestamp_value(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(secs) = trimmed.parse::<u64>() {
        return (secs > 0).then_some(secs);
    }
    let mut total: u64 = 0;
    let mut current: u64 = 0;
    let mut saw_digit = false;
    let mut saw_unit = false;
    for b in trimmed.bytes() {
        if b.is_ascii_digit() {
            saw_digit = true;
            current = current.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
        } else {
            if !saw_digit {
                return None;
            }
            let mult = match b.to_ascii_lowercase() {
                b'h' => 3600,
                b'm' => 60,
                b's' => 1,
                _ => return None,
            };
            total = total.checked_add(current.checked_mul(mult)?)?;
            current = 0;
            saw_digit = false;
            saw_unit = true;
        }
    }
    if saw_digit {
        total = total.checked_add(current)?;
    }
    (saw_unit && total > 0).then_some(total)
}

fn extract_youtube_start_seconds(query: Option<&str>, fragment: Option<&str>) -> Option<u64> {
    if let Some(q) = query
        && let Some(val) = query_param(q, "t").or_else(|| query_param(q, "start"))
        && let Some(secs) = parse_youtube_timestamp_value(val)
    {
        return Some(secs);
    }
    if let Some(frag) = fragment
        && let Some(val) = query_param(frag, "t").or_else(|| query_param(frag, "start"))
        && let Some(secs) = parse_youtube_timestamp_value(val)
    {
        return Some(secs);
    }
    None
}

fn build_youtube_parsed(
    id: &str,
    query: Option<&str>,
    fragment: Option<&str>,
) -> Option<ParsedLinkEmbedUrl> {
    if !is_valid_youtube_video_id(id) {
        return None;
    }
    let start_seconds = extract_youtube_start_seconds(query, fragment);
    Some(ParsedLinkEmbedUrl {
        key: LinkEmbedKey {
            provider: LinkEmbedProvider::YouTube,
            item_id: id.to_string(),
            canonical_url: format!("https://www.youtube.com/watch?v={id}"),
        },
        start_seconds,
    })
}

fn parse_youtube_short_url(
    path: &str,
    query: Option<&str>,
    fragment: Option<&str>,
) -> Option<ParsedLinkEmbedUrl> {
    let first = path.split('/').find(|seg| !seg.is_empty())?;
    build_youtube_parsed(first, query, fragment)
}

fn parse_youtube_url(
    path: &str,
    query: Option<&str>,
    fragment: Option<&str>,
) -> Option<ParsedLinkEmbedUrl> {
    let segments: Vec<&str> = path.split('/').filter(|seg| !seg.is_empty()).collect();
    match segments.as_slice() {
        ["watch"] => {
            let id = query.and_then(|q| query_param(q, "v"))?;
            build_youtube_parsed(id, query, fragment)
        }
        ["shorts", id, ..] | ["live", id, ..] | ["embed", id, ..] | ["v", id, ..] => {
            build_youtube_parsed(id, query, fragment)
        }
        _ => None,
    }
}

fn is_valid_x_status_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 20
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.parse::<u64>().is_ok_and(|v| v > 0)
}

fn is_valid_x_handle(handle: &str) -> bool {
    !handle.is_empty()
        && handle.len() <= 32
        && handle
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn build_x_status_parsed(handle: Option<&str>, id: &str) -> Option<ParsedLinkEmbedUrl> {
    if !is_valid_x_status_id(id) {
        return None;
    }
    let canonical_url = match handle {
        Some(h) => format!("https://x.com/{h}/status/{id}"),
        None => format!("https://x.com/i/status/{id}"),
    };
    Some(ParsedLinkEmbedUrl {
        key: LinkEmbedKey {
            provider: LinkEmbedProvider::X,
            item_id: id.to_string(),
            canonical_url,
        },
        start_seconds: None,
    })
}

fn parse_x_status_url(path: &str) -> Option<ParsedLinkEmbedUrl> {
    let segments: Vec<&str> = path.split('/').filter(|seg| !seg.is_empty()).collect();
    match segments.as_slice() {
        // `/i/web/status/{id}` MUST normalize to `/i/status/{id}` for `publish.x.com/oembed`.
        [i_seg, web_seg, kind, id, ..]
            if i_seg.eq_ignore_ascii_case("i")
                && web_seg.eq_ignore_ascii_case("web")
                && (kind.eq_ignore_ascii_case("status")
                    || kind.eq_ignore_ascii_case("statuses")) =>
        {
            build_x_status_parsed(None, id)
        }
        [i_seg, kind, id, ..]
            if i_seg.eq_ignore_ascii_case("i")
                && (kind.eq_ignore_ascii_case("status")
                    || kind.eq_ignore_ascii_case("statuses")) =>
        {
            build_x_status_parsed(None, id)
        }
        [handle, kind, id, ..]
            if (kind.eq_ignore_ascii_case("status") || kind.eq_ignore_ascii_case("statuses"))
                && !handle.eq_ignore_ascii_case("i")
                && is_valid_x_handle(handle) =>
        {
            build_x_status_parsed(Some(handle), id)
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Line-based interleaved body splitting (no per-post embed cap)
// ---------------------------------------------------------------------------

fn collect_line_embeds(
    text: &str,
    seen_on_line: &mut HashSet<String>,
    out: &mut Vec<(LinkEmbedKey, String)>,
) {
    for (_range, raw) in scan_url_ranges(text) {
        if let Some(parsed) = parse_link_embed_url(raw) {
            let cache_key = parsed.key.cache_key();
            if seen_on_line.insert(cache_key) {
                out.push((parsed.key, raw.to_string()));
            }
        }
    }
}

/// Extracts all embeddable `(LinkEmbedKey, raw_url)` pairs from plain text in reading order
/// (deduplicating identical keys within the same line, with no per-post cap).
pub fn extract_embed_keys_from_text(text: &str) -> Vec<(LinkEmbedKey, String)> {
    let mut out = Vec::new();
    for line in text.split('\n') {
        let mut seen_on_line: HashSet<String> = HashSet::new();
        collect_line_embeds(line, &mut seen_on_line, &mut out);
    }
    out
}

/// Extracts all embeddable `(LinkEmbedKey, raw_url)` pairs from a slice of [`RichTextSpan`]s in
/// reading order (deduplicating identical keys within the same line, with no per-post cap).
///
/// Concatenates adjacent spans within each logical line before scanning so URLs split across
/// multiple spans (e.g. by in-page search highlighting) are still detected.
pub fn extract_embed_keys_in_order<M>(spans: &[RichTextSpan<M>]) -> Vec<(LinkEmbedKey, String)> {
    let mut out = Vec::new();
    let mut line_buf = String::new();
    let mut seen_on_line: HashSet<String> = HashSet::new();

    for span in spans {
        for (part_idx, part) in span.text.split('\n').enumerate() {
            if part_idx > 0 && !line_buf.is_empty() {
                seen_on_line.clear();
                collect_line_embeds(&line_buf, &mut seen_on_line, &mut out);
                line_buf.clear();
            }
            line_buf.push_str(part);
        }
    }
    if !line_buf.is_empty() {
        seen_on_line.clear();
        collect_line_embeds(&line_buf, &mut seen_on_line, &mut out);
    }

    out
}

/// Splits a stream of [`RichTextSpan`]s into interleaved [`BodyBlock::Text`] and
/// [`BodyBlock::LinkEmbed`] blocks on line boundaries.
///
/// - When no embeddable URLs appear in `spans`, returns a single `BodyBlock::Text(spans)` (or an
///   empty `Vec` if `spans` is empty) without allocating per-line chunks.
/// - Whenever a line contains one or more YouTube or X URLs, the line's original clickable spans
///   remain in the preceding `BodyBlock::Text`, followed immediately by one `BodyBlock::LinkEmbed`
///   per unique embed key on that line in reading order (with **no** per-post embed cap).
pub fn split_text_into_body_blocks<M: Clone>(
    spans: Vec<RichTextSpan<M>>,
    mut make_embed: impl FnMut(LinkEmbedKey, String, usize) -> LinkEmbedSpec<M>,
) -> Vec<BodyBlock<M>> {
    if spans.is_empty() {
        return Vec::new();
    }

    // Fast path: 0 embeddable URLs in the post -> preserve the original spans untouched.
    if extract_embed_keys_in_order(&spans).is_empty() {
        return vec![BodyBlock::Text(spans)];
    }

    let lines = split_spans_into_lines(spans);
    let mut blocks: Vec<BodyBlock<M>> = Vec::new();
    let mut current_text: Vec<RichTextSpan<M>> = Vec::new();
    let mut embed_idx: usize = 0;
    let mut line_buf = String::new();

    for line_spans in lines {
        line_buf.clear();
        for span in &line_spans {
            line_buf.push_str(&span.text);
        }
        let mut line_embeds: Vec<(LinkEmbedKey, String)> = Vec::new();
        let mut seen_on_line: HashSet<String> = HashSet::new();
        collect_line_embeds(&line_buf, &mut seen_on_line, &mut line_embeds);

        if !current_text.is_empty() {
            current_text.push(RichTextSpan::plain("\n"));
        }
        current_text.extend(line_spans);

        if !line_embeds.is_empty() {
            if !current_text.is_empty() {
                blocks.push(BodyBlock::Text(std::mem::take(&mut current_text)));
            }
            for (key, raw_url) in line_embeds {
                blocks.push(BodyBlock::LinkEmbed(make_embed(key, raw_url, embed_idx)));
                embed_idx += 1;
            }
        }
    }

    if !current_text.is_empty() {
        blocks.push(BodyBlock::Text(current_text));
    }

    blocks
}

fn split_spans_into_lines<M: Clone>(spans: Vec<RichTextSpan<M>>) -> Vec<Vec<RichTextSpan<M>>> {
    let mut lines: Vec<Vec<RichTextSpan<M>>> = vec![Vec::new()];

    for span in spans {
        if !span.text.contains('\n') {
            if !span.text.is_empty()
                && let Some(line) = lines.last_mut()
            {
                line.push(span);
            }
            continue;
        }
        let mut parts = span.text.split('\n');
        if let Some(first) = parts.next()
            && !first.is_empty()
            && let Some(line) = lines.last_mut()
        {
            line.push(clone_span_with_text(&span, first));
        }
        for part in parts {
            let mut next_line = Vec::new();
            if !part.is_empty() {
                next_line.push(clone_span_with_text(&span, part));
            }
            lines.push(next_line);
        }
    }

    lines
}

fn clone_span_with_text<M: Clone>(span: &RichTextSpan<M>, text: &str) -> RichTextSpan<M> {
    RichTextSpan {
        text: text.to_string(),
        style: span.style,
        link: span.link.clone(),
        underline: span.underline,
        bold: span.bold,
        highlight: span.highlight,
        is_parent_ref: span.is_parent_ref,
        hover_preview_key: span.hover_preview_key.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_spec(key: LinkEmbedKey, raw_url: String, idx: usize) -> LinkEmbedSpec<usize> {
        LinkEmbedSpec {
            key,
            raw_url,
            state: LinkEmbedState::Unloaded,
            on_load: Some(idx),
            on_primary: None,
            on_open_browser: None,
            hint_id: Some(format!("embed:{idx}")),
        }
    }

    #[test]
    fn test_youtube_url_canonicalization_variants_and_timestamps() {
        let variants = [
            ("https://www.youtube.com/watch?v=dQw4w9WgXcQ", None),
            ("http://youtube.com/watch?v=dQw4w9WgXcQ&si=tracking123", None),
            ("https://youtu.be/dQw4w9WgXcQ?si=abc", None),
            ("https://www.youtube.com/shorts/dQw4w9WgXcQ", None),
            ("https://www.youtube.com/live/dQw4w9WgXcQ?feature=share", None),
            ("https://m.youtube.com/watch?v=dQw4w9WgXcQ", None),
            ("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RD123", None),
            ("https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ", None),
            ("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s", Some(42)),
            ("https://youtu.be/dQw4w9WgXcQ?t=1h2m3s", Some(3723)),
            ("https://www.youtube.com/watch?v=dQw4w9WgXcQ&start=90", Some(90)),
            ("https://www.youtube.com/watch?v=dQw4w9WgXcQ#t=2m30s", Some(150)),
        ];

        for (raw, expected_start) in variants {
            let parsed = parse_link_embed_url(raw)
                .unwrap_or_else(|| panic!("expected valid YouTube URL: {raw}"));
            assert_eq!(parsed.key.provider, LinkEmbedProvider::YouTube);
            assert_eq!(parsed.key.item_id, "dQw4w9WgXcQ");
            assert_eq!(
                parsed.key.canonical_url,
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
            );
            assert_eq!(parsed.key.cache_key(), "yt:dQw4w9WgXcQ");
            assert_eq!(parsed.start_seconds, expected_start, "url={raw}");
        }

        let key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ?t=42s").expect("key");
        assert_eq!(
            key.playback_url(Some(42)),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s"
        );
        assert_eq!(
            key.playback_url(None),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
    }

    #[test]
    fn test_x_url_canonicalization_and_i_web_status_normalization() {
        let cases = [
            (
                "https://x.com/jack/status/20",
                "20",
                "https://x.com/jack/status/20",
            ),
            (
                "https://twitter.com/jack/status/20?s=20&t=tracking",
                "20",
                "https://x.com/jack/status/20",
            ),
            (
                "https://mobile.twitter.com/jack/statuses/20",
                "20",
                "https://x.com/jack/status/20",
            ),
            (
                "https://x.com/i/web/status/1546590290049642496",
                "1546590290049642496",
                "https://x.com/i/status/1546590290049642496",
            ),
            (
                "https://twitter.com/i/web/status/20?ref_src=twsrc",
                "20",
                "https://x.com/i/status/20",
            ),
            (
                "https://x.com/i/status/20",
                "20",
                "https://x.com/i/status/20",
            ),
            (
                "https://x.com/I/status/20",
                "20",
                "https://x.com/i/status/20",
            ),
            (
                "https://x.com/I/web/status/20",
                "20",
                "https://x.com/i/status/20",
            ),
            (
                "https://x.com/I/WEB/STATUS/20",
                "20",
                "https://x.com/i/status/20",
            ),
        ];

        for (raw, expected_id, expected_canonical) in cases {
            let parsed = parse_link_embed_url(raw)
                .unwrap_or_else(|| panic!("expected valid X URL: {raw}"));
            assert_eq!(parsed.key.provider, LinkEmbedProvider::X);
            assert_eq!(parsed.key.item_id, expected_id);
            assert_eq!(parsed.key.canonical_url, expected_canonical);
            assert_eq!(parsed.key.cache_key(), format!("x:{expected_id}"));
        }
    }

    #[test]
    fn test_direct_parse_trims_trailing_sentence_punctuation() {
        let yt_dot = parse_link_embed_url("https://youtu.be/dQw4w9WgXcQ.")
            .expect("trailing period trimmed");
        assert_eq!(yt_dot.key.provider, LinkEmbedProvider::YouTube);
        assert_eq!(yt_dot.key.item_id, "dQw4w9WgXcQ");
        assert_eq!(yt_dot.start_seconds, None);

        let x_paren = parse_link_embed_url("https://x.com/jack/status/20)")
            .expect("trailing paren trimmed");
        assert_eq!(x_paren.key.provider, LinkEmbedProvider::X);
        assert_eq!(x_paren.key.item_id, "20");
        assert_eq!(x_paren.key.canonical_url, "https://x.com/jack/status/20");

        let yt_ts_dot = parse_link_embed_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s.")
            .expect("trailing period after timestamp trimmed");
        assert_eq!(yt_ts_dot.key.provider, LinkEmbedProvider::YouTube);
        assert_eq!(yt_ts_dot.key.item_id, "dQw4w9WgXcQ");
        assert_eq!(yt_ts_dot.start_seconds, Some(42));
    }

    #[test]
    fn test_invalid_urls_rejected() {
        let invalid = [
            "",
            "ftp://youtube.com/watch?v=dQw4w9WgXcQ",
            "https://user:pass@youtube.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/",
            "https://www.youtube.com/watch?v=too_short",
            "https://www.youtube.com/watch?v=way_too_long_video_id",
            "https://www.youtube.com/watch?v=bad!chars!!",
            "https://notyoutube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com:8080/watch?v=dQw4w9WgXcQ",
            "https://x.com/jack",
            "https://x.com/home",
            "https://x.com/jack/status/notanumber",
            "https://x.com/jack/status/0",
            "https://notx.com/jack/status/20",
            "https://example.com/foo/bar",
        ];

        for raw in invalid {
            assert!(
                parse_link_embed_url(raw).is_none(),
                "expected invalid URL to be rejected: {raw}"
            );
        }
    }

    #[test]
    fn test_split_text_into_body_blocks_interleaved_and_uncapped() {
        // Plain post with no embeddable URLs takes the single-block fast path.
        let plain_spans = vec![RichTextSpan::plain("Just a normal post\nwith two lines")];
        let plain_blocks = split_text_into_body_blocks(plain_spans.clone(), stub_spec);
        assert_eq!(plain_blocks.len(), 1);
        match &plain_blocks[0] {
            BodyBlock::Text(spans) => assert_eq!(spans, &plain_spans),
            BodyBlock::LinkEmbed(_) => panic!("expected Text block"),
        }

        // Multi-line post with 2 distinct links on line 2, a duplicate on line 2, and 4 more links
        // on subsequent lines -> all 6 unique embeds emitted right beneath their respective lines
        // with NO per-post cap!
        let spans = vec![
            RichTextSpan::plain("Intro line\nCompare "),
            RichTextSpan::link("https://youtu.be/dQw4w9WgXcQ", 1usize),
            RichTextSpan::plain(" and "),
            RichTextSpan::link("https://x.com/i/web/status/20", 2usize),
            RichTextSpan::plain(" (dup "),
            RichTextSpan::link("https://www.youtube.com/watch?v=dQw4w9WgXcQ", 3usize),
            RichTextSpan::plain(")\nMiddle commentary\n"),
            RichTextSpan::link("https://youtu.be/AAAAAAAAAAA", 4usize),
            RichTextSpan::plain("\n"),
            RichTextSpan::link("https://youtu.be/BBBBBBBBBBB", 5usize),
            RichTextSpan::plain("\n"),
            RichTextSpan::link("https://x.com/alice/status/101", 6usize),
            RichTextSpan::plain("\n"),
            RichTextSpan::link("https://twitter.com/bob/status/202", 7usize),
            RichTextSpan::plain("\nClosing line"),
        ];

        let blocks = split_text_into_body_blocks(spans, stub_spec);

        // Expected sequence:
        // 0: Text("Intro line\nCompare https://youtu.be/dQw4w9WgXcQ and https://x.com/i/web/status/20 (dup ...)")
        // 1: LinkEmbed(yt:dQw4w9WgXcQ)
        // 2: LinkEmbed(x:20)
        // 3: Text("Middle commentary\nhttps://youtu.be/AAAAAAAAAAA")
        // 4: LinkEmbed(yt:AAAAAAAAAAA)
        // 5: Text("https://youtu.be/BBBBBBBBBBB")
        // 6: LinkEmbed(yt:BBBBBBBBBBB)
        // 7: Text("https://x.com/alice/status/101")
        // 8: LinkEmbed(x:101)
        // 9: Text("https://twitter.com/bob/status/202")
        // 10: LinkEmbed(x:202)
        // 11: Text("Closing line")
        assert_eq!(blocks.len(), 12);

        let embed_keys: Vec<String> = blocks
            .iter()
            .filter_map(|b| match b {
                BodyBlock::LinkEmbed(spec) => Some(spec.key.cache_key()),
                BodyBlock::Text(_) => None,
            })
            .collect();
        assert_eq!(
            embed_keys,
            vec![
                "yt:dQw4w9WgXcQ",
                "x:20",
                "yt:AAAAAAAAAAA",
                "yt:BBBBBBBBBBB",
                "x:101",
                "x:202",
            ]
        );

        // Verify original URL text is preserved in block 0 for drag-selection/copying.
        match &blocks[0] {
            BodyBlock::Text(text_spans) => {
                let joined: String = text_spans.iter().map(|s| s.text.as_str()).collect();
                assert!(joined.starts_with("Intro line\nCompare "));
                assert!(joined.contains("https://youtu.be/dQw4w9WgXcQ"));
                assert!(joined.contains("https://x.com/i/web/status/20"));
            }
            _ => panic!("expected Text block at index 0"),
        }

        // Verify closing line is intact at the end.
        match blocks.last() {
            Some(BodyBlock::Text(text_spans)) => {
                let joined: String = text_spans.iter().map(|s| s.text.as_str()).collect();
                assert_eq!(joined, "Closing line");
            }
            _ => panic!("expected closing Text block"),
        }
    }

    #[test]
    fn test_estimate_link_embed_height_and_screenshot_suppression() {
        assert_eq!(
            estimate_link_embed_height(&LinkEmbedState::Unloaded, 1.0, false),
            LINK_EMBED_STUB_HEIGHT_PX
        );
        assert_eq!(
            estimate_link_embed_height(&LinkEmbedState::Unloaded, 1.0, true),
            0.0
        );
        assert_eq!(
            estimate_link_embed_height(&LinkEmbedState::Loading, 1.0, true),
            0.0
        );
        assert_eq!(
            estimate_link_embed_height(&LinkEmbedState::Failed("err".into()), 1.0, true),
            0.0
        );

        let yt = LinkEmbedState::loaded(LinkEmbedData {
            provider: LinkEmbedProvider::YouTube,
            canonical_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
            display_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
            title: "Video Title".into(),
            author_name: "Channel".into(),
            author_handle: None,
            body_text: None,
            timestamp_label: None,
            thumbnail_url: None,
            thumbnail_media_key: None,
        });
        assert_eq!(
            estimate_link_embed_height(&yt, 1.0, false),
            LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX
        );
        assert_eq!(
            estimate_link_embed_height(&yt, 1.0, true),
            LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX
        );

        let x = LinkEmbedState::loaded(LinkEmbedData {
            provider: LinkEmbedProvider::X,
            canonical_url: "https://x.com/jack/status/20".into(),
            display_url: "https://x.com/jack/status/20".into(),
            title: "jack (@jack)".into(),
            author_name: "jack".into(),
            author_handle: Some("@jack".into()),
            body_text: Some("just setting up my twttr".into()),
            timestamp_label: Some("March 21, 2006".into()),
            thumbnail_url: None,
            thumbnail_media_key: None,
        });
        let x_h = estimate_link_embed_height(&x, 1.0, false);
        assert!((LINK_EMBED_X_CARD_MIN_HEIGHT_PX..=LINK_EMBED_X_CARD_MAX_HEIGHT_PX).contains(&x_h));
        assert_eq!(estimate_link_embed_height(&x, 1.0, true), x_h);

        let clamped = clamp_x_embed_body_lines("a\nb\nc\nd\ne\nf", 4, 240);
        assert_eq!(clamped, "a\nb\nc\nd…");
    }

    #[test]
    fn test_split_and_extract_detects_url_split_across_highlighted_spans() {
        let mut hl_span = RichTextSpan::<usize>::plain("tube");
        hl_span.highlight = true;
        let spans = vec![
            RichTextSpan::plain("Watch https://www.you"),
            hl_span,
            RichTextSpan::plain(".com/watch?v=dQw4w9WgXcQ now\nTrailing line"),
        ];

        let extracted = extract_embed_keys_in_order(&spans);
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].0.cache_key(), "yt:dQw4w9WgXcQ");
        assert_eq!(extracted[0].1, "https://www.youtube.com/watch?v=dQw4w9WgXcQ");

        let blocks = split_text_into_body_blocks(spans, stub_spec);
        assert_eq!(blocks.len(), 3, "expected [Text, LinkEmbed, Text]");
        match &blocks[0] {
            BodyBlock::Text(line_spans) => {
                let joined: String = line_spans.iter().map(|s| s.text.as_str()).collect();
                assert_eq!(joined, "Watch https://www.youtube.com/watch?v=dQw4w9WgXcQ now");
                assert!(
                    line_spans.iter().any(|s| s.highlight && s.text == "tube"),
                    "highlight span must be preserved in preceding Text block"
                );
            }
            _ => panic!("expected Text block at index 0"),
        }
        match &blocks[1] {
            BodyBlock::LinkEmbed(spec) => {
                assert_eq!(spec.key.cache_key(), "yt:dQw4w9WgXcQ");
                assert_eq!(spec.raw_url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
            }
            _ => panic!("expected LinkEmbed block at index 1"),
        }
        match &blocks[2] {
            BodyBlock::Text(trailing) => {
                let joined: String = trailing.iter().map(|s| s.text.as_str()).collect();
                assert_eq!(joined, "Trailing line");
            }
            _ => panic!("expected trailing Text block at index 2"),
        }
    }
}
