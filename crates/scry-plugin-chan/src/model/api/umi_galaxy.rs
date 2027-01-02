use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use scraper::{ElementRef, Html, Selector};

use super::ApiError;
use super::board::{Board, BoardsResponse};
use super::catalog::{CatalogPage, CatalogResponse, CatalogThread};
use super::endpoint::{BoardCode, SiteId};
use super::index::{IndexPage, PageThread};
use super::lynxchan::parse_iso8601_unix_secs;
use super::post::{
    MediaRef, Post, PostAttachment, Thread, decode_html_entities, extract_html_quote_targets,
    fnv1a_64,
};

fn compile_selector(css: &str) -> Option<Selector> {
    Selector::parse(css).ok()
}

static SEL_META_ROBOTS: LazyLock<Option<Selector>> =
    LazyLock::new(|| compile_selector(r#"meta[name="robots"]"#));
static SEL_BOARDROW: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-boardrow"));
static SEL_BOARDLIST_LINKS: LazyLock<Option<Selector>> =
    LazyLock::new(|| compile_selector("nav.lp-boardlist a[href]"));
static SEL_LINK: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector("a[href]"));
static SEL_MUTED: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-muted"));
static SEL_POST: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-post"));
static SEL_THREAD: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-thread"));
static SEL_OMITTED: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-omitted"));
static SEL_PAGES: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-pages"));
static SEL_PMBTN: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-pmbtn"));
static SEL_QNO: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-qno"));
static SEL_NO_LINK: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-no a[href]"));
static SEL_PBOARD: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-pboard"));
static SEL_INFO: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-info"));
static SEL_SUBJECT: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-subject"));
static SEL_NAME: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-name"));
static SEL_DATE: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector("time.lp-date"));
static SEL_TAG: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-tag"));
static SEL_PID: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-pid"));
static SEL_STICKY: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-sticky"));
static SEL_LOCKED: LazyLock<Option<Selector>> =
    LazyLock::new(|| compile_selector(".lp-locked, .lp-closed"));
static SEL_FILE: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-file"));
static SEL_FILETEXT: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-filetext"));
static SEL_THUMB: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector("a.lp-thumb"));
static SEL_EMBED_THUMB: LazyLock<Option<Selector>> =
    LazyLock::new(|| compile_selector("a.lp-embed-thumb"));
static SEL_SPOILER_THUMB: LazyLock<Option<Selector>> =
    LazyLock::new(|| compile_selector(".lp-spoiler-thumb"));
static SEL_IMG: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector("img"));
static SEL_MSG: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector("blockquote.lp-msg"));
static SEL_CATALOG: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-catalog"));
static SEL_CTHREAD: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-cthread"));
static SEL_CTHUMB: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector("a.lp-cthumb"));
static SEL_CBOARD: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-cboard"));
static SEL_CMETA: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-cmeta"));
static SEL_CMORE: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-cmore"));
static SEL_NOFILE: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector(".lp-nofile"));
static SEL_TEMPLATE: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector("template"));
static SEL_BOLD: LazyLock<Option<Selector>> = LazyLock::new(|| compile_selector("b"));

/// Returns `true` when `html` represents a Next.js PPR soft-404 response from Umi Galaxy
/// (`HTTP 200` containing `NEXT_HTTP_ERROR_FALLBACK;404`, or `<meta name="robots" content="noindex">`
/// with no valid `.lp-post`, `.lp-thread`, `.lp-cthread`, or `.lp-boardrow` content).
pub(crate) fn is_soft_404(html: &str) -> bool {
    let has_fallback_marker = html.contains("NEXT_HTTP_ERROR_FALLBACK;404");
    let lower_has_noindex = html.contains("noindex") || html.contains("NOINDEX");
    if !has_fallback_marker && !lower_has_noindex {
        return false;
    }
    let doc = Html::parse_document(html);
    let has_content = SEL_POST
        .as_ref()
        .is_some_and(|sel| doc.select(sel).any(|el| !is_inside_template(el)))
        || SEL_THREAD
            .as_ref()
            .is_some_and(|sel| doc.select(sel).any(|el| !is_inside_template(el)))
        || SEL_CTHREAD
            .as_ref()
            .is_some_and(|sel| doc.select(sel).next().is_some())
        || SEL_BOARDROW
            .as_ref()
            .is_some_and(|sel| doc.select(sel).next().is_some());
    if has_content {
        return false;
    }
    if has_fallback_marker {
        return true;
    }
    SEL_META_ROBOTS.as_ref().is_some_and(|sel| {
        doc.select(sel).any(|el| {
            el.value()
                .attr("content")
                .is_some_and(|c| c.to_ascii_lowercase().contains("noindex"))
        })
    })
}

/// Validates and sanitizes an untrusted Umi Galaxy media/thumbnail URL from HTML attributes.
///
/// Accepts ONLY:
/// - `https://media.umigalaxy.com/...` or `https://umigalaxy.com/...` (case-insensitive scheme/host,
///   no userinfo, no non-default port, rejecting suffix-spoofed hosts like `umigalaxy.com.evil.com`), OR
/// - single-leading-slash relative paths (`/path/...`, rejecting protocol-relative `//...`).
///
/// Rejects all third-party hosts, `http://`, `//...`, `data:`, `javascript:`, etc.
pub(crate) fn sanitize_umi_media_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('/') {
        return (!trimmed.starts_with("//")).then(|| trimmed.to_string());
    }
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
    {
        return None;
    }
    let host = parsed.host_str()?;
    if host.eq_ignore_ascii_case("media.umigalaxy.com")
        || host.eq_ignore_ascii_case("umigalaxy.com")
    {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn is_inside_template(el: ElementRef<'_>) -> bool {
    let mut cur = el.parent();
    while let Some(node) = cur {
        if let Some(parent_el) = node.value().as_element()
            && parent_el.name().eq_ignore_ascii_case("template")
        {
            return true;
        }
        cur = node.parent();
    }
    false
}

fn collect_text(el: ElementRef<'_>) -> String {
    let mut out = String::new();
    for t in el.text() {
        out.push_str(t);
    }
    out
}

fn collapse_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_explore_board_slug_from_href(href: &str) -> Option<String> {
    let path = href.trim().split(['?', '#']).next().unwrap_or("");
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match segs.as_slice() {
        [explore, slug] | [explore, slug, "catalog"]
            if explore.eq_ignore_ascii_case("explore") =>
        {
            let lower = slug.to_ascii_lowercase();
            if lower == "overboard" {
                Some(lower)
            } else {
                BoardCode::parse(&lower).map(|b| b.as_str().to_string())
            }
        }
        _ => None,
    }
}

fn parse_explore_thread_href(href: &str) -> Option<(String, u64, Option<String>)> {
    let path = href.trim().split(['?', '#']).next().unwrap_or("");
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let [explore, board_raw, thread_str, rest @ ..] = segs.as_slice() else {
        return None;
    };
    if !explore.eq_ignore_ascii_case("explore") {
        return None;
    }
    let board = BoardCode::parse(board_raw)?.as_str().to_string();
    let thread_no = thread_str.parse::<u64>().ok().filter(|&n| n > 0)?;
    let slug = rest.first().map(|s| (*s).to_string()).filter(|s| !s.is_empty());
    Some((board, thread_no, slug))
}

fn strip_board_slash_label(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('/').trim();
    if trimmed.is_empty() {
        return None;
    }
    BoardCode::parse(trimmed).map(|b| b.as_str().to_string())
}

fn default_umi_board(board: String, title: String, meta_description: Option<String>) -> Board {
    Board {
        board,
        title,
        ws_board: 1,
        per_page: 10,
        pages: 10,
        max_filesize: 0,
        max_webm_filesize: None,
        max_comment_chars: 0,
        max_webm_duration: None,
        bump_limit: 0,
        image_limit: 0,
        cooldowns: None,
        meta_description,
        spoilers: Some(1),
        custom_spoilers: None,
        is_archived: Some(0),
        board_flags: None,
        country_flags: None,
        user_ids: None,
        oekaki: None,
        sjis_tags: None,
        code_tags: Some(1),
        math_tags: None,
        text_only: None,
        forced_anon: None,
        webm_audio: Some(1),
        require_subject: None,
        min_image_width: None,
        min_image_height: None,
    }
}

/// Parses Umi Galaxy's `/explore` boards directory HTML into a [`BoardsResponse`].
pub(crate) fn parse_umi_galaxy_boards(html: &str) -> Result<BoardsResponse, ApiError> {
    if is_soft_404(html) {
        return Err(ApiError::NotFound(
            "Umi Galaxy boards directory returned soft-404".to_string(),
        ));
    }
    let doc = Html::parse_document(html);
    let mut boards = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if let (Some(sel_row), Some(sel_link)) = (SEL_BOARDROW.as_ref(), SEL_LINK.as_ref()) {
        for row in doc.select(sel_row) {
            let Some(link) = row.select(sel_link).next() else {
                continue;
            };
            let Some(href) = link.value().attr("href") else {
                continue;
            };
            let Some(slug) = parse_explore_board_slug_from_href(href) else {
                continue;
            };
            if !seen.insert(slug.clone()) {
                continue;
            }
            let link_text = collapse_whitespace(&collect_text(link));
            let prefix_dash = format!("/{slug}/ - ");
            let prefix_slash = format!("/{slug}/");
            let title_raw = link_text
                .strip_prefix(&prefix_dash)
                .or_else(|| link_text.strip_prefix(&prefix_slash))
                .unwrap_or(&link_text)
                .trim_start_matches('-')
                .trim();
            let title = if title_raw.is_empty() {
                slug.clone()
            } else {
                title_raw.to_string()
            };
            let meta_description = SEL_MUTED
                .as_ref()
                .and_then(|sel_m| row.select(sel_m).next())
                .map(|m| collapse_whitespace(&collect_text(m)))
                .filter(|s| !s.is_empty());
            boards.push(default_umi_board(slug, title, meta_description));
        }
    }

    if boards.is_empty()
        && let Some(sel_nav) = SEL_BOARDLIST_LINKS.as_ref()
    {
        for link in doc.select(sel_nav) {
            let Some(href) = link.value().attr("href") else {
                continue;
            };
            let Some(slug) = parse_explore_board_slug_from_href(href) else {
                continue;
            };
            if !seen.insert(slug.clone()) {
                continue;
            }
            let title = link
                .value()
                .attr("title")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| slug.clone());
            boards.push(default_umi_board(slug, title, None));
        }
    }

    if boards.is_empty() {
        return Err(ApiError::InvalidFormat(
            "No Umi Galaxy boards found in /explore HTML".to_string(),
        ));
    }
    Ok(BoardsResponse {
        boards,
        troll_flags: None,
    })
}

/// Extracts the maximum page count from `.lp-pages` on a Umi Galaxy board index page.
pub(crate) fn extract_total_pages(doc: &Html) -> Option<u32> {
    let sel_pages = SEL_PAGES.as_ref()?;
    let pages_el = doc.select(sel_pages).next()?;
    let mut max_page: Option<u32> = None;

    for text_chunk in pages_el.text() {
        for token in text_chunk.split(|c: char| !c.is_ascii_digit()) {
            if let Ok(n) = token.parse::<u32>()
                && n >= 1
            {
                max_page = Some(max_page.map_or(n, |prev| prev.max(n)));
            }
        }
    }
    if let Some(sel_link) = SEL_LINK.as_ref() {
        for link in pages_el.select(sel_link) {
            if let Some(href) = link.value().attr("href")
                && let Some((_, query)) = href.split_once('?')
            {
                for pair in query.split('&') {
                    if let Some(val) = pair.strip_prefix("page=")
                        && let Ok(n) = val.split('#').next().unwrap_or("").parse::<u32>()
                        && n >= 1
                    {
                        max_page = Some(max_page.map_or(n, |prev| prev.max(n)));
                    }
                }
            }
        }
    }
    max_page
}

fn parse_omitted_counts(raw: &str) -> (Option<u32>, Option<u32>) {
    let cleaned = collapse_whitespace(raw).to_ascii_lowercase();
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    let mut omitted_posts = None;
    let mut omitted_images = None;
    for window in tokens.windows(2) {
        let Ok(n) = window[0].parse::<u32>() else {
            continue;
        };
        let unit = window[1].trim_matches(|c: char| !c.is_ascii_alphabetic());
        if unit == "reply" || unit == "replies" || unit == "post" || unit == "posts" {
            omitted_posts = Some(n);
        } else if unit == "image" || unit == "images" || unit == "file" || unit == "files" {
            omitted_images = Some(n);
        }
    }
    (omitted_posts, omitted_images)
}

fn parse_human_fsize(raw: &str) -> Option<u64> {
    let cleaned = raw.trim();
    let mut num_end = 0usize;
    for (idx, ch) in cleaned.char_indices() {
        if ch.is_ascii_digit() || ch == '.' {
            num_end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if num_end == 0 {
        return None;
    }
    let val = cleaned.get(..num_end)?.parse::<f64>().ok()?;
    let unit = cleaned.get(num_end..)?.trim().to_ascii_uppercase();
    let mult = match unit.as_str() {
        "B" | "" => 1.0,
        "KB" | "KIB" | "K" => 1024.0,
        "MB" | "MIB" | "M" => 1024.0 * 1024.0,
        "GB" | "GIB" | "G" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((val * mult).round().max(0.0) as u64)
}

fn parse_filetext_meta(raw: &str) -> (Option<u64>, Option<u32>, Option<u32>) {
    let Some(open_idx) = raw.rfind('(') else {
        return (None, None, None);
    };
    let Some(inside) = raw
        .get(open_idx + 1..)
        .and_then(|s| s.split(')').next())
    else {
        return (None, None, None);
    };
    let mut fsize = None;
    let mut w = None;
    let mut h = None;
    for part in inside.split(',') {
        let trimmed = part.trim();
        if let Some((ws, hs)) = trimmed.split_once('x').or_else(|| trimmed.split_once('×'))
            && let (Ok(pw), Ok(ph)) = (ws.trim().parse::<u32>(), hs.trim().parse::<u32>())
            && pw > 0
            && ph > 0
        {
            w = Some(pw);
            h = Some(ph);
        } else if fsize.is_none() {
            fsize = parse_human_fsize(trimmed);
        }
    }
    (fsize, w, h)
}

fn infer_mime_for_ext(dot_ext: &str) -> Option<String> {
    let mime = match dot_ext.to_ascii_lowercase().as_str() {
        ".webp" => "image/webp",
        ".gif" => "image/gif",
        ".png" => "image/png",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".mp4" => "video/mp4",
        ".webm" => "video/webm",
        ".ogg" => "audio/ogg",
        ".mp3" => "audio/mpeg",
        _ => return None,
    };
    Some(mime.to_string())
}

fn extract_media_stem_and_ext(url: &str, fallback_name: &str) -> (String, String) {
    let clean = url.trim().split(['?', '#']).next().unwrap_or("");
    let basename = clean.rsplit('/').next().unwrap_or(clean);
    let is_valid_ext =
        |ex: &str| (1..=10).contains(&ex.len()) && ex.chars().all(|c| c.is_ascii_alphanumeric());
    let (stem_raw, url_ext) = match basename.rsplit_once('.') {
        Some((st, ex)) if !st.is_empty() && is_valid_ext(ex) => {
            (st, Some(format!(".{}", ex.to_ascii_lowercase())))
        }
        _ => (basename, None),
    };
    let name_ext = fallback_name
        .rsplit_once('.')
        .and_then(|(_, ex)| is_valid_ext(ex).then(|| format!(".{}", ex.to_ascii_lowercase())));
    let dot_ext = url_ext.or(name_ext).unwrap_or_else(|| ".webp".to_string());

    let numeric_stem = stem_raw.strip_suffix('s').unwrap_or(stem_raw);
    if !numeric_stem.is_empty()
        && numeric_stem.chars().all(|c| c.is_ascii_digit())
        && numeric_stem.parse::<u64>().is_ok()
    {
        return (numeric_stem.to_string(), dot_ext);
    }
    let hashed = fnv1a_64(clean.as_bytes());
    (format!("{hashed:016x}"), dot_ext)
}

fn strip_ext_from_filename<'a>(name: &'a str, dot_ext: &str) -> &'a str {
    let trimmed = name.trim();
    let stem_len = trimmed.len().saturating_sub(dot_ext.len());
    if trimmed.len() > dot_ext.len()
        && trimmed.is_char_boundary(stem_len)
        && let Some(suffix) = trimmed.get(stem_len..)
        && suffix.eq_ignore_ascii_case(dot_ext)
        && let Some(stem) = trimmed.get(..stem_len)
    {
        stem
    } else {
        trimmed
    }
}

fn derive_unix_secs_from_tim(tim: u64) -> Option<u64> {
    if tim >= 1_000_000_000_000 {
        // 13-digit millisecond Unix timestamp (e.g. 1798773153148 -> 1798773153)
        Some(tim / 1000)
    } else if tim >= 1_000_000_000 {
        // 10-digit second Unix timestamp
        Some(tim)
    } else {
        None
    }
}

fn extract_tim_from_media_url(url: &str) -> Option<u64> {
    let clean = url.trim().split(['?', '#']).next().unwrap_or("");
    let basename = clean.rsplit('/').next().unwrap_or(clean);
    let stem = basename.rsplit_once('.').map(|(st, _)| st).unwrap_or(basename);
    let digits = stem.strip_suffix('s').unwrap_or(stem);
    if digits.len() >= 10 && digits.chars().all(|c| c.is_ascii_digit()) {
        digits.parse::<u64>().ok()
    } else {
        None
    }
}

/// Precomputes a map from `<span ...>` start byte index to the byte index just after its matching
/// closing `</span>` in a single `O(n)` pass.
fn build_span_match_map(html: &str) -> std::collections::HashMap<usize, usize> {
    let mut matches = std::collections::HashMap::new();
    let mut stack: Vec<usize> = Vec::new();
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let rem = html.get(i..).unwrap_or("");
            if rem
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("<span"))
                && rem
                    .as_bytes()
                    .get(5)
                    .is_some_and(|b| matches!(b, b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/'))
            {
                stack.push(i);
                i += 5;
                continue;
            }
            if rem
                .get(..7)
                .is_some_and(|s| s.eq_ignore_ascii_case("</span>"))
            {
                let end = i + 7;
                if let Some(open_pos) = stack.pop() {
                    matches.insert(open_pos, end);
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    matches
}

#[cfg(test)]
fn find_matching_span_end(html: &str, span_start: usize) -> Option<usize> {
    build_span_match_map(html).get(&span_start).copied()
}

fn span_open_tag_has_class(open_tag: &str, target_class: &str) -> bool {
    for quote in ['"', '\''] {
        let needle = format!("class={quote}");
        if let Some(pos) = open_tag.find(&needle)
            && let Some(after) = open_tag.get(pos + needle.len()..)
            && let Some(end) = after.find(quote)
            && let Some(classes) = after.get(..end)
            && classes.split_whitespace().any(|c| c == target_class)
        {
            return true;
        }
    }
    false
}

fn rewrite_span_class<F>(html: &str, target_class: &str, replacer: F) -> String
where
    F: Fn(&str) -> String,
{
    if !html.contains(target_class) || (!html.contains("</span>") && !html.contains("</SPAN>")) {
        return html.to_string();
    }
    let span_ends = build_span_match_map(html);
    if span_ends.is_empty() {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0usize;
    while let Some(rem) = html.get(cursor..) {
        let Some(rel_open) = rem.find("<span") else {
            out.push_str(rem);
            break;
        };
        let span_start = cursor + rel_open;
        let span_rem = html.get(span_start..).unwrap_or("");
        let Some(gt_rel) = span_rem.find('>') else {
            out.push_str(rem);
            break;
        };
        let open_tag = span_rem.get(..=gt_rel).unwrap_or("");
        if span_open_tag_has_class(open_tag, target_class)
            && let Some(&span_end) = span_ends.get(&span_start)
            && let Some(inner) = html.get(span_start + gt_rel + 1..span_end.saturating_sub(7))
        {
            if let Some(prefix) = rem.get(..rel_open) {
                out.push_str(prefix);
            }
            out.push_str(&replacer(inner));
            cursor = span_end;
            continue;
        }
        let advance = rel_open + gt_rel + 1;
        if let Some(prefix) = rem.get(..advance) {
            out.push_str(prefix);
        }
        cursor += advance;
    }
    out
}

fn rewrite_strikethrough_s_tags<F>(html: &str, transform: F) -> String
where
    F: Fn(&str) -> String,
{
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0usize;
    while let Some(rem) = html.get(cursor..) {
        let Some(rel_lt) = rem.find('<') else {
            out.push_str(rem);
            break;
        };
        let tag_start = cursor + rel_lt;
        let after_lt = rem.get(rel_lt + 1..).unwrap_or("");
        let is_open_s = after_lt.starts_with("s>")
            || after_lt.starts_with("S>")
            || after_lt.starts_with("s ")
            || after_lt.starts_with("S ");
        if !is_open_s {
            if let Some(prefix) = rem.get(..rel_lt + 1) {
                out.push_str(prefix);
            }
            cursor = tag_start + 1;
            continue;
        }
        let Some(gt_rel) = after_lt.find('>') else {
            out.push_str(rem);
            break;
        };
        let inner_start = tag_start + 1 + gt_rel + 1;
        let after_open = html.get(inner_start..).unwrap_or("");
        let close_rel = after_open
            .find("</s>")
            .or_else(|| after_open.find("</S>"));
        let Some(close_rel) = close_rel else {
            // No closing `</s>` or `</S>` exists anywhere in the remainder of the string.
            out.push_str(rem);
            break;
        };
        if let Some(prefix) = rem.get(..rel_lt) {
            out.push_str(prefix);
        }
        let inner = after_open.get(..close_rel).unwrap_or("");
        out.push_str(&transform(inner));
        cursor = inner_start + close_rel + 4;
    }
    out
}

fn strip_op_suffix_in_quote_links(html: &str) -> String {
    if !html.contains(" (OP)</a>") {
        return html.to_string();
    }
    html.replace(" (OP)</a>", "</a>")
}

/// Normalizes Umi Galaxy `.lp-msg` inner HTML before storing in `Post.com`:
/// - Unwraps `<span class="lp-ql-dead"><s>&gt;&gt;2052</s> (deleted)</span>` so dead quotes
///   render cleanly as `>>2052 (deleted)` without triggering 4chan `<s>` -> `[spoiler]`.
/// - Rewrites remaining Umi Galaxy `<s>...</s>` strikethrough tags into `~~...~~` so
///   `clean_html_comment`'s 4chan spoiler pass never turns strikethrough into `[spoiler]`.
/// - Converts `<span class="spoiler">...</span>` into `[spoiler]...[/spoiler]`.
/// - Strips server-baked ` (OP)` inside `.lp-ql` anchors to avoid double `(OP)` annotation.
/// - Preserves greentext (`text-green-400`), `.lp-ql`/`.lp-ql-x` quote anchors, `<strong>`,
///   `<em>`, `<code>`, `<pre>`, and surfaces `.lp-embed-thumb` YouTube/X URLs cleanly in the body.
pub(crate) fn normalize_umi_galaxy_comment_html(raw_html: &str, embed_urls: &[String]) -> String {
    let mut current = raw_html.trim().to_string();

    // 1. Unwrap dead quotes (`<span class="lp-ql-dead"><s>&gt;&gt;2052</s> (deleted)</span>`)
    //    before general `<s>` strikethrough rewriting so dead quotes stay clean & readable.
    current = rewrite_span_class(&current, "lp-ql-dead", |inner| {
        rewrite_strikethrough_s_tags(inner, |s_inner| s_inner.to_string())
    });

    // 2. Rewrite remaining `<s>...</s>` strikethrough tags into `~~...~~` so
    //    `rewrite_4chan_spoiler_and_code_tags` never converts them to `[spoiler]`.
    if current.contains("<s") || current.contains("<S") {
        current = rewrite_strikethrough_s_tags(&current, |inner| format!("~~{inner}~~"));
    }

    // 3. Convert `<span class="spoiler">...</span>` into canonical `[spoiler]...[/spoiler]`.
    current = rewrite_span_class(&current, "spoiler", |inner| {
        if inner.trim().is_empty() {
            String::new()
        } else {
            format!("[spoiler]{inner}[/spoiler]")
        }
    });

    // 4. Strip server-baked ` (OP)` inside quote anchors (`annotate_quote_references` adds it).
    current = strip_op_suffix_in_quote_links(&current);

    // 5. Make `<li>` list items break onto separate bulleted lines.
    if current.contains("<li") {
        current = current
            .replace("<li>", "<br>• ")
            .replace("</li>", "");
    }

    // 6. Surface `.lp-embed-thumb` YouTube/X URLs cleanly in the comment body if not already present.
    let decoded_check = decode_html_entities(&current);
    for url in embed_urls {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !current.contains(trimmed) && !decoded_check.contains(trimmed) {
            if !current.is_empty() {
                current.push_str("<br>");
            }
            current.push_str(trimmed);
        }
    }

    current
}

fn parse_lp_file_blocks(
    post_el: ElementRef<'_>,
    site_id: &SiteId,
    eff_board: &str,
    thread_no: u64,
    post_time: u64,
) -> (Vec<PostAttachment>, Vec<String>) {
    let mut attachments = Vec::new();
    let mut embed_urls = Vec::new();

    let Some(sel_file) = SEL_FILE.as_ref() else {
        return (attachments, embed_urls);
    };

    for file_el in post_el.select(sel_file) {
        // Check for external embed (YouTube / X) first: surface its URL in comment text
        // instead of treating it as a downloadable media.umigalaxy.com attachment.
        if let Some(sel_embed) = SEL_EMBED_THUMB.as_ref()
            && let Some(embed_a) = file_el.select(sel_embed).next()
        {
            if let Some(href) = embed_a.value().attr("href") {
                let trimmed = href.trim();
                if !trimmed.is_empty() && !embed_urls.iter().any(|u| u == trimmed) {
                    embed_urls.push(trimmed.to_string());
                }
            }
            continue;
        }

        let thumb_a = SEL_THUMB
            .as_ref()
            .and_then(|sel| file_el.select(sel).next());
        let filetext_el = SEL_FILETEXT
            .as_ref()
            .and_then(|sel| file_el.select(sel).next());

        let full_url = file_el
            .value()
            .attr("data-gallery-full")
            .and_then(sanitize_umi_media_url)
            .or_else(|| {
                thumb_a
                    .and_then(|a| a.value().attr("href"))
                    .and_then(sanitize_umi_media_url)
            })
            .or_else(|| {
                filetext_el
                    .and_then(|ft| SEL_LINK.as_ref().and_then(|s| ft.select(s).next()))
                    .and_then(|a| a.value().attr("href"))
                    .and_then(sanitize_umi_media_url)
            });
        let Some(full_url) = full_url else {
            continue;
        };

        let img_el = thumb_a.and_then(|a| SEL_IMG.as_ref().and_then(|s| a.select(s).next()));
        let thumb_url = file_el
            .value()
            .attr("data-gallery-thumb")
            .and_then(sanitize_umi_media_url)
            .or_else(|| {
                img_el
                    .and_then(|img| img.value().attr("src"))
                    .and_then(sanitize_umi_media_url)
            });

        let spoiler = file_el.value().attr("data-gallery-spoiler").is_some()
            || SEL_SPOILER_THUMB
                .as_ref()
                .is_some_and(|sel| file_el.select(sel).next().is_some());

        let raw_name = file_el
            .value()
            .attr("data-gallery-name")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                filetext_el
                    .and_then(|ft| SEL_LINK.as_ref().and_then(|s| ft.select(s).next()))
                    .map(|a| collapse_whitespace(&collect_text(a)))
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| {
                full_url
                    .split(['?', '#'])
                    .next()
                    .unwrap_or(&full_url)
                    .rsplit('/')
                    .next()
                    .unwrap_or("file")
                    .to_string()
            });

        let (file_id, dot_ext) = extract_media_stem_and_ext(&full_url, &raw_name);
        let clean_stem = strip_ext_from_filename(&raw_name, &dot_ext);
        let filename = if clean_stem.is_empty() {
            "file".to_string()
        } else {
            clean_stem.to_string()
        };

        let (parsed_fsize, parsed_w, parsed_h) = filetext_el
            .map(|ft| parse_filetext_meta(&collect_text(ft)))
            .unwrap_or((None, None, None));
        let hover_w = thumb_a
            .and_then(|a| a.value().attr("data-hover-w"))
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&n| n > 0);
        let hover_h = thumb_a
            .and_then(|a| a.value().attr("data-hover-h"))
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&n| n > 0);
        let w = hover_w.or(parsed_w);
        let h = hover_h.or(parsed_h);

        let tn_w = img_el
            .and_then(|img| img.value().attr("width"))
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&n| n > 0);
        let tn_h = img_el
            .and_then(|img| img.value().attr("height"))
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&n| n > 0);

        let is_raster = matches!(
            dot_ext.as_str(),
            ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" | ".bmp"
        );
        let orig_fname = format!("{file_id}{dot_ext}");
        let thumb_stem = format!("{file_id}s");
        let clean_board = eff_board.trim_matches('/').to_ascii_lowercase();

        let att = PostAttachment {
            index: attachments.len(),
            file_id,
            filename,
            ext: dot_ext.clone(),
            mime: infer_mime_for_ext(&dot_ext),
            fsize: parsed_fsize.unwrap_or(0),
            w,
            h,
            tn_w,
            tn_h,
            md5: None,
            sha256: None,
            spoiler,
            remote_url: Some(full_url),
            remote_thumb_url: thumb_url,
            is_archive_url: false,
            thumb: MediaRef::ThreadThumbnail {
                site: Some(site_id.clone()),
                board: clean_board.clone(),
                thread_no,
                post_time,
                thumb_stem,
                fallback_orig_filename: is_raster.then(|| orig_fname.clone()),
            },
            original: MediaRef::ThreadOriginal {
                site: Some(site_id.clone()),
                board: clean_board,
                thread_no,
                post_time,
                filename: orig_fname,
            },
        };
        attachments.push(att);
    }

    (attachments, embed_urls)
}

fn extract_capcode(info_el: ElementRef<'_>) -> Option<String> {
    for desc in info_el.descendants() {
        let Some(el) = desc.value().as_element() else {
            continue;
        };
        for cls in el.classes() {
            if let Some(suffix) = cls.strip_prefix("lp-cap-")
                && !suffix.is_empty()
            {
                return Some(suffix.to_ascii_lowercase());
            }
        }
    }
    None
}

struct ParsedUmiPost {
    post: Post,
    thread_no: u64,
    is_op: bool,
}

fn parse_lp_post(
    post_el: ElementRef<'_>,
    site_id: &SiteId,
    fallback_board: &str,
    fallback_thread_no: Option<u64>,
) -> Option<ParsedUmiPost> {
    let pmbtn = SEL_PMBTN
        .as_ref()
        .and_then(|sel| post_el.select(sel).next());

    let no = pmbtn
        .and_then(|b| b.value().attr("data-pm"))
        .and_then(|v| v.trim().parse::<u64>().ok())
        .or_else(|| {
            post_el
                .value()
                .attr("id")
                .and_then(|id| id.strip_prefix('p'))
                .and_then(|v| v.parse::<u64>().ok())
        })
        .or_else(|| {
            SEL_QNO
                .as_ref()
                .and_then(|sel| post_el.select(sel).next())
                .and_then(|el| el.value().attr("data-q"))
                .and_then(|v| v.trim().parse::<u64>().ok())
        })
        .filter(|&n| n > 0)?;

    let no_href_parsed = SEL_NO_LINK
        .as_ref()
        .and_then(|sel| post_el.select(sel).next())
        .and_then(|a| a.value().attr("href"))
        .and_then(parse_explore_thread_href);

    let data_t = pmbtn
        .and_then(|b| b.value().attr("data-t"))
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&n| n > 0)
        .or_else(|| no_href_parsed.as_ref().map(|(_, t, _)| *t))
        .or(fallback_thread_no);

    let has_op_class = post_el.value().classes().any(|c| c == "lp-op");
    let has_op_attr = pmbtn
        .and_then(|b| b.value().attr("data-op"))
        .is_some_and(|v| v.trim() == "1" || v.eq_ignore_ascii_case("true"));
    let is_op = has_op_class || has_op_attr || data_t == Some(no);
    let thread_no = data_t.unwrap_or(no);

    let eff_board = pmbtn
        .and_then(|b| b.value().attr("data-b"))
        .and_then(|v| BoardCode::parse(v).map(|bc| bc.as_str().to_string()))
        .or_else(|| {
            SEL_PBOARD
                .as_ref()
                .and_then(|sel| post_el.select(sel).next())
                .and_then(|pb| strip_board_slash_label(&collect_text(pb)))
        })
        .or_else(|| no_href_parsed.as_ref().map(|(b, _, _)| b.clone()))
        .unwrap_or_else(|| fallback_board.trim_matches('/').to_ascii_lowercase());

    let info_el = SEL_INFO
        .as_ref()
        .and_then(|sel| post_el.select(sel).next())
        .unwrap_or(post_el);

    let sub = SEL_SUBJECT
        .as_ref()
        .and_then(|sel| info_el.select(sel).next())
        .map(|s| collapse_whitespace(&collect_text(s)))
        .filter(|s| !s.is_empty());

    let name = SEL_NAME
        .as_ref()
        .and_then(|sel| info_el.select(sel).next())
        .map(|n| collapse_whitespace(&collect_text(n)))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Anonymous".to_string());

    let capcode = extract_capcode(info_el);

    let tags: Vec<String> = SEL_TAG
        .as_ref()
        .map(|sel| {
            info_el
                .select(sel)
                .map(|t| collapse_whitespace(&collect_text(t)))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let trip = (!tags.is_empty()).then(|| tags.join(" "));

    let poster_id = SEL_PID
        .as_ref()
        .and_then(|sel| info_el.select(sel).next())
        .map(|p| collapse_whitespace(&collect_text(p)))
        .filter(|s| !s.is_empty());

    let date_el = SEL_DATE.as_ref().and_then(|sel| info_el.select(sel).next());
    let time = date_el
        .and_then(|d| d.value().attr("datetime"))
        .and_then(parse_iso8601_unix_secs)
        .unwrap_or(0);
    let now = date_el
        .map(|d| collapse_whitespace(&collect_text(d)))
        .filter(|s| !s.is_empty());

    let sticky = SEL_STICKY
        .as_ref()
        .is_some_and(|sel| info_el.select(sel).next().is_some())
        .then_some(1);
    let closed = SEL_LOCKED
        .as_ref()
        .is_some_and(|sel| info_el.select(sel).next().is_some())
        .then_some(1);

    let (attachments, embed_urls) =
        parse_lp_file_blocks(post_el, site_id, &eff_board, thread_no, time);

    let raw_com = SEL_MSG
        .as_ref()
        .and_then(|sel| post_el.select(sel).next())
        .map(|m| m.inner_html())
        .unwrap_or_default();
    let normalized_com = normalize_umi_galaxy_comment_html(&raw_com, &embed_urls);
    let com = (!normalized_com.trim().is_empty()).then_some(normalized_com);
    let quote_targets = com
        .as_deref()
        .map(extract_html_quote_targets)
        .unwrap_or_default();

    let first_att = attachments.first();
    let tim = first_att.map(|a| {
        a.file_id.parse::<u64>().unwrap_or_else(|_| {
            let h = fnv1a_64(a.file_id.as_bytes());
            (h & 0x001F_FFFF_FFFF_FFFF).max(1)
        })
    });

    let post = Post {
        no,
        resto: if is_op { 0 } else { thread_no },
        sticky,
        closed,
        now,
        time,
        name,
        trip,
        id: poster_id,
        capcode,
        sub,
        com,
        tim,
        filename: first_att.map(|a| a.filename.clone()),
        ext: first_att.map(|a| a.ext.clone()),
        fsize: first_att.map(|a| a.fsize),
        w: first_att.and_then(|a| a.w),
        h: first_att.and_then(|a| a.h),
        tn_w: first_att.and_then(|a| a.tn_w),
        tn_h: first_att.and_then(|a| a.tn_h),
        spoiler: first_att.and_then(|a| a.spoiler.then_some(1)),
        semantic_url: no_href_parsed.and_then(|(_, _, slug)| slug),
        site_id: Some(site_id.clone()),
        origin_board: (!eff_board.is_empty()).then_some(eff_board),
        attachments,
        quote_targets,
        ..Default::default()
    };

    Some(ParsedUmiPost {
        post,
        thread_no,
        is_op,
    })
}

/// Parses a Umi Galaxy `/explore/{board}/{thread_no}` SSR HTML page into a [`Thread`],
/// collecting document-level `.lp-post` elements including Next.js React Suspense
/// `<div hidden id="S:...">` streamed blocks outside `.lp-thread`.
pub(crate) fn parse_umi_galaxy_thread(
    html: &str,
    site_id: &SiteId,
    board: &str,
    thread_no: u64,
) -> Result<Thread, ApiError> {
    if is_soft_404(html) {
        return Err(ApiError::NotFound(format!(
            "Umi Galaxy thread /{board}/{thread_no} returned soft-404"
        )));
    }
    let doc = Html::parse_document(html);
    let clean_board = board.trim_matches('/').to_ascii_lowercase();
    let Some(sel_post) = SEL_POST.as_ref() else {
        return Err(ApiError::InvalidFormat(
            "Umi Galaxy post selector unavailable".to_string(),
        ));
    };

    let mut posts = Vec::new();
    let mut seen_nos: HashSet<u64> = HashSet::new();
    let mut op_idx: Option<usize> = None;

    for post_el in doc.select(sel_post) {
        if is_inside_template(post_el) {
            continue;
        }
        let Some(parsed) = parse_lp_post(post_el, site_id, &clean_board, Some(thread_no)) else {
            continue;
        };
        if !seen_nos.insert(parsed.post.no) {
            continue;
        }
        if parsed.is_op && op_idx.is_none() {
            op_idx = Some(posts.len());
        }
        posts.push(parsed.post);
    }

    if posts.is_empty() {
        return Err(ApiError::InvalidFormat(format!(
            "No posts found in Umi Galaxy thread /{clean_board}/{thread_no}"
        )));
    }

    if let Some(idx) = op_idx
        && idx > 0
    {
        let op = posts.remove(idx);
        posts.insert(0, op);
    }
    let reply_count = posts.len().saturating_sub(1) as u32;
    let image_count = posts.iter().filter(|p| p.has_file()).count() as u32;
    if let Some(first) = posts.first_mut() {
        first.resto = 0;
        first.replies = Some(reply_count);
        first.images = Some(image_count);
    }

    let mut thread = Thread::new(posts);
    thread.stamp_context(site_id, &clean_board, thread_no);
    Ok(thread)
}

/// Parses a Umi Galaxy board index page (`/explore/{board}[?page={n}]` or `/explore/overboard`)
/// along with the maximum page count from `.lp-pages`.
pub(crate) fn parse_umi_galaxy_index_page_with_pagination(
    html: &str,
    site_id: &SiteId,
    board: &str,
) -> Result<(IndexPage, Option<u32>), ApiError> {
    if is_soft_404(html) {
        return Err(ApiError::NotFound(format!(
            "Umi Galaxy board /{board}/ returned soft-404"
        )));
    }
    let doc = Html::parse_document(html);
    let clean_board = board.trim_matches('/').to_ascii_lowercase();
    let total_pages = extract_total_pages(&doc);

    struct ThreadShell {
        thread_no: u64,
        omitted_posts: Option<u32>,
        omitted_images: Option<u32>,
        posts: Vec<Post>,
        seen_nos: HashSet<u64>,
    }

    let mut shells: Vec<ThreadShell> = Vec::new();
    let mut shell_index_by_tno: HashMap<u64, usize> = HashMap::new();

    if let Some(sel_thread) = SEL_THREAD.as_ref() {
        for thread_el in doc.select(sel_thread) {
            if is_inside_template(thread_el) {
                continue;
            }
            let tno_from_id = thread_el
                .value()
                .attr("id")
                .and_then(|id| id.strip_prefix('t'))
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|&n| n > 0);
            let tno = tno_from_id.or_else(|| {
                SEL_PMBTN
                    .as_ref()
                    .and_then(|sel| thread_el.select(sel).next())
                    .and_then(|b| b.value().attr("data-t"))
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .filter(|&n| n > 0)
            });
            let Some(tno) = tno else {
                continue;
            };
            let (omitted_posts, omitted_images) = SEL_OMITTED
                .as_ref()
                .and_then(|sel| thread_el.select(sel).next())
                .map(|om| parse_omitted_counts(&collect_text(om)))
                .unwrap_or((None, None));
            if let Some(&idx) = shell_index_by_tno.get(&tno) {
                if shells[idx].omitted_posts.is_none() {
                    shells[idx].omitted_posts = omitted_posts;
                }
                if shells[idx].omitted_images.is_none() {
                    shells[idx].omitted_images = omitted_images;
                }
            } else {
                let idx = shells.len();
                shell_index_by_tno.insert(tno, idx);
                shells.push(ThreadShell {
                    thread_no: tno,
                    omitted_posts,
                    omitted_images,
                    posts: Vec::new(),
                    seen_nos: HashSet::new(),
                });
            }
        }
    }

    let Some(sel_post) = SEL_POST.as_ref() else {
        return Err(ApiError::InvalidFormat(
            "Umi Galaxy post selector unavailable".to_string(),
        ));
    };

    for post_el in doc.select(sel_post) {
        if is_inside_template(post_el) {
            continue;
        }
        let Some(parsed) = parse_lp_post(post_el, site_id, &clean_board, None) else {
            continue;
        };
        let tno = parsed.thread_no;
        let idx = if let Some(&existing_idx) = shell_index_by_tno.get(&tno) {
            existing_idx
        } else {
            let new_idx = shells.len();
            shell_index_by_tno.insert(tno, new_idx);
            shells.push(ThreadShell {
                thread_no: tno,
                omitted_posts: None,
                omitted_images: None,
                posts: Vec::new(),
                seen_nos: HashSet::new(),
            });
            new_idx
        };
        if shells[idx].seen_nos.insert(parsed.post.no) {
            shells[idx].posts.push(parsed.post);
        }
    }

    let mut threads = Vec::with_capacity(shells.len());
    for mut shell in shells {
        if shell.posts.is_empty() {
            continue;
        }
        if let Some(op_pos) = shell
            .posts
            .iter()
            .position(|p| p.resto == 0 || p.no == shell.thread_no)
            && op_pos > 0
        {
            let op = shell.posts.remove(op_pos);
            shell.posts.insert(0, op);
        }
        if let Some(op) = shell.posts.first_mut() {
            op.resto = 0;
            op.omitted_posts = shell.omitted_posts;
            op.omitted_images = shell.omitted_images;
        }
        let eff_b = shell
            .posts
            .first()
            .and_then(|op| op.origin_board.clone())
            .filter(|b| !b.is_empty() && b != "overboard")
            .unwrap_or_else(|| clean_board.clone());
        let tno = shell.thread_no;
        for p in &mut shell.posts {
            p.stamp_context(site_id, &eff_b, tno);
        }
        threads.push(PageThread::new(shell.posts));
    }

    if threads.is_empty() {
        return Err(ApiError::InvalidFormat(format!(
            "No threads found in Umi Galaxy board index /{clean_board}/"
        )));
    }

    Ok((IndexPage { threads }, total_pages))
}

/// Parses a Umi Galaxy board index page (`/explore/{board}[?page={n}]` or `/explore/overboard`).
pub(crate) fn parse_umi_galaxy_index_page(
    html: &str,
    site_id: &SiteId,
    board: &str,
) -> Result<IndexPage, ApiError> {
    parse_umi_galaxy_index_page_with_pagination(html, site_id, board).map(|(page, _)| page)
}

fn parse_cmeta_counts(cmeta_el: ElementRef<'_>) -> (Option<u32>, Option<u32>) {
    if let Some(sel_b) = SEL_BOLD.as_ref() {
        let nums: Vec<u32> = cmeta_el
            .select(sel_b)
            .filter_map(|b| collapse_whitespace(&collect_text(b)).parse::<u32>().ok())
            .collect();
        if nums.len() >= 2 {
            return (Some(nums[0]), Some(nums[1]));
        } else if nums.len() == 1 {
            return (Some(nums[0]), None);
        }
    }
    let text = collapse_whitespace(&collect_text(cmeta_el));
    let mut replies = None;
    let mut images = None;
    for part in text.split('/') {
        let trimmed = part.trim();
        if let Some(rest) = trimmed
            .strip_prefix("R:")
            .or_else(|| trimmed.strip_prefix("r:"))
        {
            replies = rest.trim().parse::<u32>().ok();
        } else if let Some(rest) = trimmed
            .strip_prefix("I:")
            .or_else(|| trimmed.strip_prefix("i:"))
        {
            images = rest.trim().parse::<u32>().ok();
        }
    }
    (replies, images)
}

fn parse_cmore_subject_and_com(cmore_el: ElementRef<'_>) -> (Option<String>, Option<String>) {
    // Prefer untruncated OP content inside `<template>` when present.
    if let Some(sel_tpl) = SEL_TEMPLATE.as_ref()
        && let Some(tpl) = cmore_el.select(sel_tpl).next()
    {
        let tpl_html = tpl.inner_html();
        if !tpl_html.trim().is_empty() {
            let frag = Html::parse_fragment(&tpl_html);
            let sub = SEL_SUBJECT
                .as_ref()
                .and_then(|sel| frag.select(sel).next())
                .map(|s| collapse_whitespace(&collect_text(s)))
                .filter(|s| !s.is_empty());
            let com = SEL_MSG
                .as_ref()
                .and_then(|sel| frag.select(sel).next())
                .map(|m| normalize_umi_galaxy_comment_html(&m.inner_html(), &[]))
                .filter(|s| !s.trim().is_empty());
            if sub.is_some() || com.is_some() {
                return (sub, com);
            }
        }
    }

    let raw_sub = SEL_SUBJECT
        .as_ref()
        .and_then(|sel| cmore_el.select(sel).next())
        .map(|s| collapse_whitespace(&collect_text(s)))
        .map(|s| s.trim_end_matches(':').trim().to_string())
        .filter(|s| !s.is_empty());

    // Collect direct/non-template teaser text, stripping leading subject prefix if repeated.
    let mut teaser = String::new();
    for child in cmore_el.children() {
        if let Some(el) = child.value().as_element()
            && (el.name().eq_ignore_ascii_case("template")
                || el.classes().any(|c| c == "lp-subject"))
        {
            continue;
        }
        if let Some(text) = child.value().as_text() {
            teaser.push_str(text);
        } else if let Some(child_el) = ElementRef::wrap(child) {
            teaser.push_str(&collect_text(child_el));
        }
    }
    let trimmed_teaser = teaser.trim().to_string();
    let com = (!trimmed_teaser.is_empty()).then_some(trimmed_teaser);
    (raw_sub, com)
}

/// Parses a Umi Galaxy catalog page (`/explore/{board}/catalog` or `/explore/overboard/catalog`)
/// into a [`CatalogResponse`].
pub(crate) fn parse_umi_galaxy_catalog(
    html: &str,
    site_id: &SiteId,
    board: &str,
) -> Result<CatalogResponse, ApiError> {
    if is_soft_404(html) {
        return Err(ApiError::NotFound(format!(
            "Umi Galaxy catalog /{board}/ returned soft-404"
        )));
    }
    let doc = Html::parse_document(html);
    let clean_board = board.trim_matches('/').to_ascii_lowercase();
    let Some(sel_cthread) = SEL_CTHREAD.as_ref() else {
        return Err(ApiError::InvalidFormat(
            "Umi Galaxy catalog selector unavailable".to_string(),
        ));
    };

    let mut threads = Vec::new();
    for tile in doc.select(sel_cthread) {
        let Some(cthumb) = SEL_CTHUMB.as_ref().and_then(|sel| tile.select(sel).next()) else {
            continue;
        };
        let Some(href) = cthumb.value().attr("href") else {
            continue;
        };
        let Some((href_board, thread_no, semantic_url)) = parse_explore_thread_href(href) else {
            continue;
        };

        let cboard = SEL_CBOARD
            .as_ref()
            .and_then(|sel| tile.select(sel).next())
            .and_then(|cb| strip_board_slash_label(&collect_text(cb)));
        let eff_board = cboard
            .unwrap_or(href_board);

        let is_embed = cthumb.value().classes().any(|c| c == "lp-embed-thumb");
        let is_nofile = SEL_NOFILE
            .as_ref()
            .is_some_and(|sel| cthumb.select(sel).next().is_some());

        let img_el = (!is_embed && !is_nofile)
            .then(|| SEL_IMG.as_ref().and_then(|sel| cthumb.select(sel).next()))
            .flatten();

        let hover_url = (!is_embed && !is_nofile)
            .then(|| {
                cthumb
                    .value()
                    .attr("data-hover")
                    .and_then(sanitize_umi_media_url)
            })
            .flatten();
        let thumb_src = img_el
            .and_then(|img| img.value().attr("src"))
            .and_then(sanitize_umi_media_url);

        let w = cthumb
            .value()
            .attr("data-hover-w")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&n| n > 0);
        let h = cthumb
            .value()
            .attr("data-hover-h")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&n| n > 0);
        let tn_w = img_el
            .and_then(|img| img.value().attr("width"))
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&n| n > 0);
        let tn_h = img_el
            .and_then(|img| img.value().attr("height"))
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&n| n > 0);

        let derived_tim = thumb_src
            .as_deref()
            .and_then(extract_tim_from_media_url)
            .or_else(|| hover_url.as_deref().and_then(extract_tim_from_media_url));
        let (time, time_is_bump_fallback) = match derived_tim.and_then(derive_unix_secs_from_tim) {
            Some(secs) => (secs, false),
            None => (0, true),
        };

        let ext = hover_url
            .as_deref()
            .or(thumb_src.as_deref())
            .and_then(|u| {
                let clean = u.split(['?', '#']).next().unwrap_or("");
                clean
                    .rsplit('/')
                    .next()
                    .and_then(|b| b.rsplit_once('.'))
                    .map(|(_, e)| format!(".{}", e.to_ascii_lowercase()))
            });

        let thumb_stem_override = derived_tim
            .map(|t| format!("{t}s"))
            .or_else(|| {
                thumb_src
                    .as_deref()
                    .map(|u| format!("{:016x}s", fnv1a_64(u.as_bytes())))
            });

        let thumb_ref = thumb_stem_override.as_ref().map(|stem| MediaRef::CatalogThumbnail {
            site: Some(site_id.clone()),
            board: eff_board.clone(),
            thread_no,
            post_time: time,
            thumb_stem: stem.clone(),
        });

        let (replies, images) = SEL_CMETA
            .as_ref()
            .and_then(|sel| tile.select(sel).next())
            .map(parse_cmeta_counts)
            .unwrap_or((None, None));

        let (sub, com) = SEL_CMORE
            .as_ref()
            .and_then(|sel| tile.select(sel).next())
            .map(parse_cmore_subject_and_com)
            .unwrap_or((None, None));

        let sticky = SEL_STICKY
            .as_ref()
            .is_some_and(|sel| tile.select(sel).next().is_some())
            .then_some(1);
        let closed = SEL_LOCKED
            .as_ref()
            .is_some_and(|sel| tile.select(sel).next().is_some())
            .then_some(1);

        threads.push(CatalogThread {
            no: thread_no,
            resto: 0,
            sticky,
            closed,
            now: None,
            time,
            name: "Anonymous".to_string(),
            trip: None,
            id: None,
            capcode: None,
            country: None,
            country_name: None,
            sub,
            com,
            tim: derived_tim,
            filename: None,
            ext,
            fsize: None,
            md5: None,
            w,
            h,
            tn_w,
            tn_h,
            filedeleted: None,
            spoiler: None,
            custom_spoiler: None,
            omitted_posts: None,
            omitted_images: None,
            replies,
            images,
            bumplimit: None,
            imagelimit: None,
            tag: None,
            semantic_url,
            last_modified: None,
            last_replies: Vec::new(),
            site_id: Some(site_id.clone()),
            origin_board: Some(eff_board),
            thumb_stem_override,
            thumb_url_override: thumb_src,
            image_url_override: hover_url,
            is_archive_url: false,
            thumb: thumb_ref,
            time_is_bump_fallback,
            cached_clean_sub: std::sync::OnceLock::new(),
            cached_clean_com: std::sync::OnceLock::new(),
            cached_display_title: std::sync::OnceLock::new(),
        });
    }

    if threads.is_empty()
        && SEL_CATALOG
            .as_ref()
            .is_none_or(|sel| doc.select(sel).next().is_none())
    {
        return Err(ApiError::InvalidFormat(format!(
            "No catalog tiles found in Umi Galaxy /{clean_board}/catalog"
        )));
    }

    Ok(vec![CatalogPage { page: 1, threads }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::api::endpoint::ChanSite;

    #[test]
    fn test_soft_404_detection() {
        let ppr_404 = r#"<!DOCTYPE html><html><head><meta name="robots" content="noindex"/></head><body><script>$RX("B:1","NEXT_HTTP_ERROR_FALLBACK;404")</script></body></html>"#;
        assert!(is_soft_404(ppr_404));

        let noindex_empty = r#"<!DOCTYPE html><html><head><meta name="robots" content="noindex"/></head><body><main>Not Found</main></body></html>"#;
        assert!(is_soft_404(noindex_empty));

        let noindex_with_valid_post = r#"<!DOCTYPE html><html><head><meta name="robots" content="noindex"/></head><body><div class="lp-post lp-op" id="p10"><button class="lp-pmbtn" data-pm="10" data-t="10" data-b="general" data-op="1"></button></div></body></html>"#;
        assert!(!is_soft_404(noindex_with_valid_post));

        let post_mentioning_fallback_marker = r#"<!DOCTYPE html><html><body><div class="lp-post lp-op" id="p42"><div class="lp-info"><span class="lp-name">Anonymous</span><button class="lp-pmbtn" data-pm="42" data-t="42" data-b="technology" data-op="1"></button></div><blockquote class="lp-msg">Debug log: NEXT_HTTP_ERROR_FALLBACK;404 appeared in Next.js</blockquote></div></body></html>"#;
        assert!(
            !is_soft_404(post_mentioning_fallback_marker),
            "valid thread post mentioning NEXT_HTTP_ERROR_FALLBACK;404 must not trigger soft-404"
        );
        let parsed = parse_umi_galaxy_thread(
            post_mentioning_fallback_marker,
            &SiteId::umi_galaxy(),
            "technology",
            42,
        )
        .expect("thread mentioning fallback marker should parse cleanly");
        assert_eq!(parsed.posts.len(), 1);

        let err = parse_umi_galaxy_thread(ppr_404, &SiteId::umi_galaxy(), "technology", 999999)
            .expect_err("soft-404 must return ApiError::NotFound");
        assert!(err.is_not_found(), "expected NotFound, got: {err}");
    }

    #[test]
    fn test_sanitize_umi_media_url_rejects_third_party_and_dangerous_schemes() {
        // Legitimate Umi Galaxy CDN, origin, and single-slash relative paths are accepted.
        assert_eq!(
            sanitize_umi_media_url("  https://media.umigalaxy.com/tech/abc/1798773153148.webp  ")
                .as_deref(),
            Some("https://media.umigalaxy.com/tech/abc/1798773153148.webp")
        );
        assert_eq!(
            sanitize_umi_media_url("HTTPS://MEDIA.UMIGALAXY.COM/tech/1.png").as_deref(),
            Some("HTTPS://MEDIA.UMIGALAXY.COM/tech/1.png")
        );
        assert_eq!(
            sanitize_umi_media_url("https://umigalaxy.com/uploads/1.jpg").as_deref(),
            Some("https://umigalaxy.com/uploads/1.jpg")
        );
        assert_eq!(
            sanitize_umi_media_url("/media/1798773153148s.webp").as_deref(),
            Some("/media/1798773153148s.webp")
        );

        // Untrusted third-party hosts, suffix spoofing, insecure schemes, and protocol-relative URLs are rejected.
        for bad in [
            "",
            "   ",
            "https://evil.example/track.jpg",
            "https://umigalaxy.com.evil.com/track.jpg",
            "https://media.umigalaxy.com.evil.com/track.jpg",
            "http://media.umigalaxy.com/tech/1.webp",
            "//media.umigalaxy.com/tech/1.webp",
            "data:image/png;base64,iVBORw0KGgo=",
            "javascript:alert(1)",
            "https://user:pass@media.umigalaxy.com/tech/1.webp",
            "https://media.umigalaxy.com:8443/tech/1.webp",
        ] {
            assert_eq!(
                sanitize_umi_media_url(bad),
                None,
                "untrusted media URL must be rejected: {bad}"
            );
        }

        // End-to-end thread + catalog parsing rejects malicious media attributes.
        let thread_html = r#"<!DOCTYPE html><html><body>
          <div class="lp-post lp-op" id="p700">
            <div class="lp-file"
                 data-gallery-full="https://evil.example/track.jpg"
                 data-gallery-thumb="data:image/png;base64,AAAA">
              <a class="lp-thumb" href="https://evil.example/track.jpg">
                <img src="https://evil.example/thumb.jpg" width="120" height="120"/>
              </a>
            </div>
            <div class="lp-info">
              <span class="lp-name">Anonymous</span>
              <button class="lp-pmbtn" data-pm="700" data-t="700" data-b="general" data-op="1"></button>
            </div>
            <blockquote class="lp-msg">Malicious media test</blockquote>
          </div>
        </body></html>"#;
        let thread = parse_umi_galaxy_thread(thread_html, &SiteId::umi_galaxy(), "general", 700)
            .expect("parse thread");
        assert!(
            thread.posts[0].attachments.is_empty(),
            "third-party data-gallery-full / a.lp-thumb[href] must be rejected"
        );

        let catalog_html = r#"<div class="lp-catalog">
          <div class="lp-cthread">
            <a class="lp-cthumb" href="/explore/general/700"
               data-hover="https://evil.example/full.jpg">
              <img src="data:image/png;base64,AAAA" width="150" height="150"/>
            </a>
            <div class="lp-cmeta">R: <b>1</b> / I: <b>1</b></div>
            <div class="lp-cmore"><b class="lp-subject">Tracker test</b></div>
          </div>
        </div>"#;
        let cat = parse_umi_galaxy_catalog(catalog_html, &SiteId::umi_galaxy(), "general")
            .expect("parse catalog");
        assert_eq!(cat[0].threads[0].image_url_override, None);
        assert_eq!(cat[0].threads[0].thumb_url_override, None);
    }

    #[test]
    fn test_find_matching_span_end_mixed_case() {
        let html = r#"<span class="spoiler">outer <SPAN>inner</SPAN> tail</span> after"#;
        let end = find_matching_span_end(html, 0).expect("matching span end");
        assert_eq!(&html[..end], r#"<span class="spoiler">outer <SPAN>inner</SPAN> tail</span>"#);
    }

    #[test]
    fn test_parse_boards_directory() {
        let html = r#"<!DOCTYPE html><html><body>
          <div class="lp-boardrow">
            <a href="/explore/overboard/catalog">/<!-- -->overboard<!-- -->/ - <!-- -->Overboard</a>
            <div class="lp-muted">Threads from every board in one list.</div>
          </div>
          <div class="lp-boardrow">
            <a href="/explore/anime-manga/catalog">/<!-- -->anime-manga<!-- -->/ - <!-- -->Anime &amp; Manga</a>
            <div class="lp-muted">Discussion centered around Japanese animation and comics.</div>
          </div>
          <div class="lp-boardrow">
            <a href="/explore/technology/catalog">/<!-- -->technology<!-- -->/ - <!-- -->Technology</a>
            <div class="lp-muted">For technology, for AI discussion check out the AI board</div>
          </div>
        </body></html>"#;

        let resp = parse_umi_galaxy_boards(html).expect("parse boards");
        assert_eq!(resp.boards.len(), 3);
        assert_eq!(resp.boards[0].board, "overboard");
        assert_eq!(resp.boards[0].title, "Overboard");
        assert_eq!(
            resp.boards[0].meta_description.as_deref(),
            Some("Threads from every board in one list.")
        );
        assert_eq!(resp.boards[1].board, "anime-manga");
        assert_eq!(resp.boards[1].title, "Anime & Manga");
        assert_eq!(resp.boards[2].board, "technology");
        assert_eq!(resp.boards[2].ws_board, 1);
    }

    #[test]
    fn test_parse_thread_with_suspense_blocks_markup_and_verbatim_media() {
        let html = r##"<!DOCTYPE html><html><body>
          <div hidden id="S:1">
            <div class="lp-thread" id="t3721">
              <div class="lp-post lp-op" id="p3721">
                <div class="lp-file" data-gallery-post="3721"
                     data-gallery-full="https://media.umigalaxy.com/general/60da0b0ae7b38ac1/1798773153148.webp"
                     data-gallery-thumb="https://media.umigalaxy.com/general/60da0b0ae7b38ac1/1798773153148s.webp"
                     data-gallery-name="av1.webp">
                  <div class="lp-filetext">File:<!-- --> <a href="https://media.umigalaxy.com/general/60da0b0ae7b38ac1/1798773153148.webp">av1.webp</a> (104 KB, 600x323)</div>
                  <a class="lp-thumb" href="https://media.umigalaxy.com/general/60da0b0ae7b38ac1/1798773153148.webp" data-hover-w="600" data-hover-h="323">
                    <img src="https://media.umigalaxy.com/general/60da0b0ae7b38ac1/1798773153148s.webp" width="250" height="135"/>
                  </a>
                </div>
                <div class="lp-info">
                  <span class="lp-subject">/av1g/ - AV1 General</span>
                  <span class="lp-name"><a href="/profile/void">void</a></span>
                  <span class="lp-cap-admin"> ## Admin</span>
                  <span class="lp-tag"> <!-- -->[<a href="/community/clans/founders-clan">CFND</a>]</span>
                  <span class="lp-tag"> <!-- -->[<a href="/community/alliances/founders-alliance">AFND</a>]</span>
                  <time class="lp-date" dateTime="2027-01-01T03:12:35.377Z">01/01/27(Fri)03:12:35</time>
                  <span class="lp-no">
                    <a href="/explore/technology/3721/av1g-av1-general#p3721">No.</a>
                    <a href="/explore/technology/3721/av1g-av1-general#q3721" class="lp-qno" data-q="3721">3721</a>
                  </span>
                  <span class="lp-sticky" title="Pinned to the top of the board"></span>
                  <button type="button" class="lp-pmbtn" data-pm="3721" data-t="3721" data-b="technology" data-op="1"></button>
                </div>
                <blockquote class="lp-msg">
                  <span class="text-green-400">&gt;be me</span><br>
                  <s>not a spoiler</s> and <span class="spoiler">real spoiler</span><br>
                  <span class="lp-ql-dead"><s>&gt;&gt;2052</s> (deleted)</span>
                </blockquote>
              </div>
            </div>
          </div>
          <div hidden id="S:d">
            <div class="lp-postc lp-replyc" id="pc3725">
              <div class="lp-post lp-reply" id="p3725">
                <div class="lp-file">
                  <div class="lp-filetext">Embed: YouTube video</div>
                  <a class="lp-thumb lp-embed-thumb" href="https://www.youtube.com/watch?v=dQw4w9WgXcQ">
                    <img src="https://img.youtube.com/vi/dQw4w9WgXcQ/mqdefault.jpg"/>
                  </a>
                </div>
                <div class="lp-info">
                  <span class="lp-name">Anonymous</span>
                  <time class="lp-date" dateTime="2027-01-01T03:20:00.000Z">01/01/27(Fri)03:20:00</time>
                  <button type="button" class="lp-pmbtn" data-pm="3725" data-t="3721" data-b="technology"></button>
                </div>
                <blockquote class="lp-msg">
                  <a href="#p3721" class="lp-ql" data-q="3721">&gt;&gt;3721 (OP)</a><br>
                  <a href="/explore/anime-manga/133/classic-anime#p200" class="lp-ql lp-ql-x" data-q="200">&gt;&gt;200 &#8594;</a><br>
                  Watch this clip
                </blockquote>
              </div>
            </div>
          </div>
        </body></html>"##;

        let site = ChanSite::umi_galaxy();
        let thread = parse_umi_galaxy_thread(html, &site.id, "technology", 3721).expect("parse");
        assert_eq!(thread.posts.len(), 2, "Suspense-streamed reply must be captured");

        let op = &thread.posts[0];
        assert_eq!(op.no, 3721);
        assert_eq!(op.resto, 0);
        assert_eq!(op.sub.as_deref(), Some("/av1g/ - AV1 General"));
        assert_eq!(op.name, "void");
        assert_eq!(op.capcode.as_deref(), Some("admin"));
        assert_eq!(op.trip.as_deref(), Some("[CFND] [AFND]"));
        assert_eq!(op.sticky, Some(1));
        assert_eq!(op.time, 1_798_773_155);
        assert_eq!(op.origin_board.as_deref(), Some("technology"));

        // Moved-thread CDN URL preserved verbatim (general/... even though thread is on technology)
        assert_eq!(op.attachments.len(), 1);
        assert_eq!(
            op.image_url(&site, "technology").as_deref(),
            Some("https://media.umigalaxy.com/general/60da0b0ae7b38ac1/1798773153148.webp")
        );
        assert_eq!(
            op.thumbnail_url(&site, "technology").as_deref(),
            Some("https://media.umigalaxy.com/general/60da0b0ae7b38ac1/1798773153148s.webp")
        );
        assert_eq!(op.attachments[0].fsize, 104 * 1024);
        assert_eq!(op.attachments[0].w, Some(600));
        assert_eq!(op.attachments[0].h, Some(323));

        // Markup normalization: <s> -> ~~...~~, dead quote preserved without [spoiler], <span class="spoiler"> -> [spoiler]
        let clean_op = op.clean_comment();
        assert!(clean_op.contains(">be me"), "greentext: {clean_op}");
        assert!(clean_op.contains("~~not a spoiler~~"), "strikethrough: {clean_op}");
        assert!(clean_op.contains("[spoiler]real spoiler[/spoiler]"), "spoiler: {clean_op}");
        assert!(clean_op.contains(">>2052 (deleted)"), "dead quote: {clean_op}");
        assert!(!clean_op.contains("[spoiler]not a spoiler[/spoiler]"));
        assert!(!clean_op.contains("[spoiler]>>2052[/spoiler]"));

        // Suspense-streamed reply + embed URL surfaced in comment (not as uploaded attachment)
        let reply = &thread.posts[1];
        assert_eq!(reply.no, 3725);
        assert_eq!(reply.resto, 3721);
        assert!(reply.attachments.is_empty(), "external YouTube embed is not an uploaded attachment");
        let clean_reply = reply.clean_comment();
        assert!(clean_reply.contains(">>3721"), "quote: {clean_reply}");
        assert!(!clean_reply.contains(">>3721 (OP)"), "server-baked (OP) stripped: {clean_reply}");
        assert!(
            clean_reply.contains("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
            "embed URL surfaced: {clean_reply}"
        );
        assert_eq!(reply.quote_targets.len(), 1);
        assert_eq!(reply.quote_targets[0].board_code, "anime-manga");
        assert_eq!(reply.quote_targets[0].thread_no, 133);
        assert_eq!(reply.quote_targets[0].post_no, 200);
    }

    #[test]
    fn test_parse_board_index_suspense_grouping_overboard_and_pagination() {
        let html = r#"<!DOCTYPE html><html><body>
          <div hidden id="S:1">
            <div class="lp-thread" id="t100">
              <div class="lp-post lp-op" id="p100">
                <div class="lp-info">
                  <a class="lp-pboard" href="/explore/anime-manga/catalog">/<!-- -->anime-manga<!-- -->/</a>
                  <span class="lp-subject">Classic Anime</span>
                  <span class="lp-name">Anonymous</span>
                  <time class="lp-date" dateTime="2027-01-01T01:00:00Z">01/01/27(Fri)01:00:00</time>
                  <button class="lp-pmbtn" data-pm="100" data-t="100" data-b="anime-manga" data-op="1"></button>
                </div>
                <blockquote class="lp-msg">OP body</blockquote>
              </div>
              <div class="lp-omitted">5 replies and 2 images not shown.</div>
            </div>
            <div class="lp-thread" id="t200">
              <div class="lp-post lp-op" id="p200">
                <div class="lp-info">
                  <a class="lp-pboard" href="/explore/technology/catalog">/<!-- -->technology<!-- -->/</a>
                  <span class="lp-name">Anonymous</span>
                  <time class="lp-date" dateTime="2027-01-01T02:00:00Z">01/01/27(Fri)02:00:00</time>
                  <button class="lp-pmbtn" data-pm="200" data-t="200" data-b="technology" data-op="1"></button>
                </div>
                <blockquote class="lp-msg">Tech OP</blockquote>
              </div>
            </div>
            <div class="lp-pages">
              <span class="lp-current lp-bracket">1</span>
              <span class="lp-bracket"><a href="/explore/overboard?page=2">2</a></span>
              <span class="lp-bracket"><a href="/explore/overboard?page=5">5</a></span>
            </div>
          </div>
          <div hidden id="S:4">
            <div class="lp-post lp-reply" id="p105">
              <div class="lp-info">
                <span class="lp-name">Anonymous</span>
                <time class="lp-date" dateTime="2027-01-01T01:10:00Z">01/01/27(Fri)01:10:00</time>
                <button class="lp-pmbtn" data-pm="105" data-t="100" data-b="anime-manga"></button>
              </div>
              <blockquote class="lp-msg">Streamed preview reply for 100</blockquote>
            </div>
          </div>
        </body></html>"#;

        let (page, total_pages) =
            parse_umi_galaxy_index_page_with_pagination(html, &SiteId::umi_galaxy(), "overboard")
                .expect("parse overboard index");
        assert_eq!(total_pages, Some(5));
        assert_eq!(page.threads.len(), 2);

        let t100 = &page.threads[0];
        assert_eq!(t100.posts.len(), 2, "Suspense preview reply grouped into t100");
        assert_eq!(t100.posts[0].no, 100);
        assert_eq!(t100.posts[0].origin_board.as_deref(), Some("anime-manga"));
        assert_eq!(t100.posts[0].omitted_posts, Some(5));
        assert_eq!(t100.posts[0].omitted_images, Some(2));
        assert_eq!(t100.posts[1].no, 105);
        assert_eq!(t100.posts[1].resto, 100);
        assert_eq!(t100.posts[1].origin_board.as_deref(), Some("anime-manga"));

        let t200 = &page.threads[1];
        assert_eq!(t200.posts.len(), 1);
        assert_eq!(t200.posts[0].origin_board.as_deref(), Some("technology"));
    }

    #[test]
    fn test_parse_catalog_template_tim_timestamp_and_fallback() {
        let html = r#"<!DOCTYPE html><html><body>
          <div class="lp-catalog">
            <div class="lp-cthread">
              <a class="lp-cthumb" href="/explore/technology/3721/av1g-av1-general"
                 data-hover="https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148.webp"
                 data-hover-w="600" data-hover-h="323">
                <img src="https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148s.webp" width="150" height="81"/>
              </a>
              <a class="lp-cboard" href="/explore/technology/catalog">/<!-- -->technology<!-- -->/</a>
              <div class="lp-cmeta">R: <b>7</b> / I: <b>6</b></div>
              <div class="lp-cmore">
                <b class="lp-subject">/av1g/ - AV1 General: </b>truncated...
                <template>
                  <div class="lp-subject">/av1g/ - AV1 General</div>
                  <blockquote class="lp-msg">Full untruncated <s>strike</s> body</blockquote>
                </template>
              </div>
            </div>
            <div class="lp-cthread">
              <a class="lp-cthumb" href="/explore/meta/266/feedback">
                <span class="lp-nofile">No file</span>
              </a>
              <a class="lp-cboard" href="/explore/meta/catalog">/<!-- -->meta<!-- -->/</a>
              <div class="lp-cmeta">R: <b>131</b> / I: <b>0</b></div>
              <div class="lp-cmore">
                <b class="lp-subject">Feedback: </b>Please post suggestions
              </div>
            </div>
          </div>
        </body></html>"#;

        let site = ChanSite::umi_galaxy();
        let pages = parse_umi_galaxy_catalog(html, &site.id, "overboard").expect("parse catalog");
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].threads.len(), 2);

        let ct0 = &pages[0].threads[0];
        assert_eq!(ct0.no, 3721);
        assert_eq!(ct0.origin_board.as_deref(), Some("technology"));
        assert_eq!(ct0.replies, Some(7));
        assert_eq!(ct0.images, Some(6));
        assert_eq!(ct0.time, 1_798_773_153);
        assert!(!ct0.time_is_bump_fallback);
        assert_eq!(ct0.w, Some(600));
        assert_eq!(ct0.h, Some(323));
        assert_eq!(
            ct0.thumbnail_url(&site, "overboard").as_deref(),
            Some("https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148s.webp")
        );
        assert_eq!(
            ct0.image_url(&site, "overboard").as_deref(),
            Some("https://media.umigalaxy.com/technology/60da0b0ae7b38ac1/1798773153148.webp")
        );
        assert_eq!(ct0.sub.as_deref(), Some("/av1g/ - AV1 General"));
        assert!(
            ct0.clean_com().contains("Full untruncated ~~strike~~ body"),
            "template OP body should be used: {:?}",
            ct0.clean_com()
        );

        let ct1 = &pages[0].threads[1];
        assert_eq!(ct1.no, 266);
        assert_eq!(ct1.origin_board.as_deref(), Some("meta"));
        assert_eq!(ct1.time, 0);
        assert!(ct1.time_is_bump_fallback);
        assert!(!ct1.has_file());
        assert_eq!(ct1.sub.as_deref(), Some("Feedback"));
        assert!(ct1.clean_com().contains("Please post suggestions"));
    }

    #[test]
    fn test_video_legacy_cdn_spoiler_and_x_embed_and_catalog_embed_privacy() {
        let html = r##"<!DOCTYPE html><html><body>
          <div class="lp-post lp-op" id="p621">
            <div class="lp-file" data-gallery-post="621"
                 data-gallery-full="https://media.umigalaxy.com/television/1780111292253.mp4"
                 data-gallery-name="clip.mp4" data-gallery-video="">
              <div class="lp-filetext">File: <a href="https://media.umigalaxy.com/television/1780111292253.mp4">clip.mp4</a> (2.5 MB, 1280x720)</div>
              <a class="lp-thumb" href="https://media.umigalaxy.com/television/1780111292253.mp4">
                <img src="https://media.umigalaxy.com/television/1780111292253s.webp" width="250" height="140"/>
              </a>
            </div>
            <div class="lp-info">
              <span class="lp-name">moduser</span>
              <span class="lp-cap-mod"> ## Mod</span>
              <span class="lp-locked"></span>
              <time class="lp-date" dateTime="2027-01-01T04:00:00Z">01/01/27(Fri)04:00:00</time>
              <button class="lp-pmbtn" data-pm="621" data-t="621" data-b="television" data-op="1"></button>
            </div>
            <blockquote class="lp-msg">
              <strong>Bold</strong> and <em>italic</em><br>
              <pre><code>fn main() {}</code></pre>
            </blockquote>
          </div>
          <div class="lp-post lp-reply" id="p622">
            <div class="lp-file" data-gallery-post="622"
                 data-gallery-full="https://media.umigalaxy.com/television/abcdef0123456789/1780111300000.gif"
                 data-gallery-name="spoiler.gif" data-gallery-spoiler="">
              <div class="lp-filetext">File: <a href="https://media.umigalaxy.com/television/abcdef0123456789/1780111300000.gif">spoiler.gif</a> (512 KB, 400x400)</div>
              <a class="lp-thumb" href="https://media.umigalaxy.com/television/abcdef0123456789/1780111300000.gif">
                <span class="lp-spoiler-thumb">Spoiler</span>
              </a>
            </div>
            <div class="lp-info">
              <span class="lp-name">Anonymous</span>
              <time class="lp-date" dateTime="2027-01-01T04:05:00Z">01/01/27(Fri)04:05:00</time>
              <button class="lp-pmbtn" data-pm="622" data-t="621" data-b="television"></button>
            </div>
            <blockquote class="lp-msg">Spoilered gif</blockquote>
          </div>
          <div class="lp-post lp-reply" id="p623">
            <div class="lp-file">
              <a class="lp-thumb lp-embed-thumb" href="https://x.com/rustlang/status/1234567890" title="Show X post">
                <img src="/api/x-thumb/1234567890" class="lp-xthumb"/>
              </a>
            </div>
            <div class="lp-info">
              <span class="lp-name">Anonymous</span>
              <time class="lp-date" dateTime="2027-01-01T04:10:00Z">01/01/27(Fri)04:10:00</time>
              <button class="lp-pmbtn" data-pm="623" data-t="621" data-b="television"></button>
            </div>
            <blockquote class="lp-msg">Check this tweet: https://x.com/rustlang/status/1234567890</blockquote>
          </div>
        </body></html>"##;

        let site = ChanSite::umi_galaxy();
        let thread = parse_umi_galaxy_thread(html, &site.id, "television", 621).expect("parse");
        assert_eq!(thread.posts.len(), 3);

        // Video with legacy /{board}/{tim}.mp4 + img[src] thumb fallback
        let p0 = &thread.posts[0];
        assert_eq!(p0.capcode.as_deref(), Some("mod"));
        assert_eq!(p0.closed, Some(1));
        assert!(p0.is_video());
        assert_eq!(
            p0.image_url(&site, "television").as_deref(),
            Some("https://media.umigalaxy.com/television/1780111292253.mp4")
        );
        assert_eq!(
            p0.thumbnail_url(&site, "television").as_deref(),
            Some("https://media.umigalaxy.com/television/1780111292253s.webp")
        );
        assert_eq!(p0.attachments[0].w, Some(1280));
        assert_eq!(p0.attachments[0].h, Some(720));
        assert!(p0.clean_comment().contains("[code]fn main() {}[/code]"));

        // Spoilered .gif with 16hex CDN path
        let p1 = &thread.posts[1];
        assert!(p1.is_spoiler());
        assert_eq!(
            p1.image_url(&site, "television").as_deref(),
            Some("https://media.umigalaxy.com/television/abcdef0123456789/1780111300000.gif")
        );
        assert_eq!(p1.attachments[0].remote_thumb_url, None);

        // X embed URL already present in comment is not duplicated
        let p2 = &thread.posts[2];
        assert!(p2.attachments.is_empty());
        let clean2 = p2.clean_comment();
        assert_eq!(
            clean2.matches("https://x.com/rustlang/status/1234567890").count(),
            1,
            "embed URL already in comment must not be duplicated: {clean2}"
        );

        // Catalog embed tile must not leak IP via external thumb_url_override
        let cat_html = r#"<div class="lp-catalog">
          <div class="lp-cthread">
            <a class="lp-cthumb lp-embed-thumb" href="/explore/general/3351">
              <img src="https://img.youtube.com/vi/abc123/mqdefault.jpg"/>
            </a>
            <div class="lp-cmeta">R: <b>14</b> / I: <b>1</b></div>
            <div class="lp-cmore"><b class="lp-subject">Video thread</b></div>
          </div>
        </div>"#;
        let cat = parse_umi_galaxy_catalog(cat_html, &site.id, "general").expect("cat");
        let ct = &cat[0].threads[0];
        assert_eq!(ct.thumb_url_override, None);
        assert_eq!(ct.time, 0);
        assert!(ct.time_is_bump_fallback);
    }

    #[test]
    fn umi_galaxy_comment_normalizer_handles_50kb_unclosed_tags_in_linear_time() {
        let unclosed_s = "<s>".repeat(17_000);
        let unclosed_span = "<span class=\"spoiler\">".repeat(2_400);
        let open_spam_then_close = format!("{}</span>", "<span ".repeat(10_000));

        let start = std::time::Instant::now();
        let _ = normalize_umi_galaxy_comment_html(&unclosed_s, &[]);
        let _ = normalize_umi_galaxy_comment_html(&unclosed_span, &[]);
        let map = build_span_match_map(&open_spam_then_close);
        assert_eq!(map.len(), 1);
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(500),
            "Umi Galaxy HTML normalizer took too long ({elapsed:?}), possible O(n^2) regression"
        );
    }

    #[test]
    fn extract_media_stem_and_ext_enforces_strict_ascii_alphanumeric_extension() {
        let (_, ext_ok) = extract_media_stem_and_ext(
            "https://media.umigalaxy.com/g/1780111292253.WEBM",
            "fallback.jpg",
        );
        assert_eq!(ext_ok, ".webm");

        let (_, ext_bad_chars) = extract_media_stem_and_ext(
            "https://media.umigalaxy.com/g/1780111292253.jp-g",
            "fallback.p;ng",
        );
        assert_eq!(ext_bad_chars, ".webp");

        let (_, ext_too_long) = extract_media_stem_and_ext(
            "https://media.umigalaxy.com/g/1780111292253.abcdefghijk",
            "fallback.12345678901",
        );
        assert_eq!(ext_too_long, ".webp");

        let (_, ext_fallback_ok) = extract_media_stem_and_ext(
            "https://media.umigalaxy.com/g/1780111292253.mp4;evil",
            "clip.mp4",
        );
        assert_eq!(ext_fallback_ok, ".mp4");
    }
}
