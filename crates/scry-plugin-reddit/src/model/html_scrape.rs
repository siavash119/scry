//! Pure-Rust, zero-webview HTML scraper for Reddit subreddit listing pages.
//!
//! Supports both:
//! 1. Modern Shreddit SSR HTML (`www.reddit.com/r/<sub>/{sort}/` and
//!    `www.reddit.com/svc/shreddit/community-more-posts/{sort}/`) via `<shreddit-post ...>` elements
//!    and `more-posts-cursor` / `faceplate-partial` pagination cursors.
//! 2. Classic Old Reddit HTML (`old.reddit.com/r/<sub>/{sort}/`) via `<div class="... thing ..."
//!    data-fullname="t3_...">` elements and `next-button` `after=` pagination links.

use scry_core::decode_html_entities;

use crate::model::submission::{RedditListingPage, RedditMediaKind, RedditSubmission};

/// Parses a Reddit subreddit HTML document (either Shreddit `<shreddit-post>` or Old Reddit
/// `<div class="thing" data-fullname="t3_...">`) into a [`RedditListingPage`].
///
/// Returns `None` if neither format yields any submissions (e.g. login wall or JS interstitial).
pub fn parse_subreddit_html(html: &str, fallback_subreddit: &str) -> Option<RedditListingPage> {
    if html.contains("<shreddit-post") {
        let page = parse_shreddit_html(html, fallback_subreddit);
        if !page.submissions.is_empty() {
            return Some(page);
        }
    }
    if html.contains("data-fullname=\"t3_") {
        let page = parse_old_reddit_html(html, fallback_subreddit);
        if !page.submissions.is_empty() {
            return Some(page);
        }
    }
    None
}

fn parse_shreddit_html(html: &str, fallback_subreddit: &str) -> RedditListingPage {
    let mut submissions = Vec::new();
    let mut cursor = 0usize;

    while let Some(rel_start) = html[cursor..].find("<shreddit-post") {
        let tag_start = cursor + rel_start;
        let Some(rel_tag_end) = find_tag_end(&html[tag_start..]) else {
            break;
        };
        let open_tag = &html[tag_start..tag_start + rel_tag_end + 1];
        let body_start = tag_start + rel_tag_end + 1;

        let (inner_html, next_cursor) = if let Some(rel_close) = html[body_start..].find("</shreddit-post>") {
            (&html[body_start..body_start + rel_close], body_start + rel_close + "</shreddit-post>".len())
        } else {
            ("", body_start)
        };
        cursor = next_cursor;

        if has_truthy_attr(open_tag, "is-promoted") || has_truthy_attr(open_tag, "promoted") {
            continue;
        }

        let raw_id = get_attr(open_tag, "id").unwrap_or_default();
        let id = raw_id.strip_prefix("t3_").unwrap_or(&raw_id).trim().to_string();
        if id.is_empty() {
            continue;
        }
        let fullname = if raw_id.starts_with("t3_") {
            raw_id
        } else {
            format!("t3_{id}")
        };

        let title = get_attr(open_tag, "post-title")
            .map(|s| decode_html_entities(&s))
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }

        let author = get_attr(open_tag, "author")
            .map(|s| decode_html_entities(s.trim().trim_start_matches("u/")))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "[deleted]".to_string());

        let subreddit = get_attr(open_tag, "subreddit-prefixed-name")
            .or_else(|| get_attr(open_tag, "subreddit-name"))
            .map(|s| decode_html_entities(s.trim().trim_start_matches("r/")))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_subreddit.to_string());

        let permalink = get_attr(open_tag, "permalink")
            .map(|s| decode_html_entities(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("/r/{subreddit}/comments/{id}/"));

        let content_href = get_attr(open_tag, "content-href")
            .map(|s| decode_html_entities(&s))
            .unwrap_or_default();
        let url = if content_href.is_empty() {
            format!("https://www.reddit.com{permalink}")
        } else if content_href.starts_with('/') {
            format!("https://www.reddit.com{content_href}")
        } else {
            content_href
        };

        let domain = get_attr(open_tag, "domain")
            .map(|s| decode_html_entities(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| extract_domain(&url, &subreddit));

        let score = get_attr(open_tag, "score")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0);
        let num_comments = get_attr(open_tag, "comment-count")
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);

        let created_utc = get_attr(open_tag, "created-timestamp")
            .and_then(|ts| parse_iso_or_unix_timestamp(&ts))
            .unwrap_or(0);

        let over_18 = has_truthy_attr(open_tag, "nsfw") || has_truthy_attr(open_tag, "is-nsfw");
        let spoiler = has_truthy_attr(open_tag, "spoiler") || has_truthy_attr(open_tag, "is-spoiler");
        let stickied = has_truthy_attr(open_tag, "stickied") || has_truthy_attr(open_tag, "is-stickied");
        let locked = has_truthy_attr(open_tag, "locked") || has_truthy_attr(open_tag, "is-locked");
        let archived = has_truthy_attr(open_tag, "archived") || has_truthy_attr(open_tag, "is-archived");

        let post_type = get_attr(open_tag, "post-type")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let selftext = extract_shreddit_selftext(inner_html);

        let media = infer_shreddit_media(&post_type, &url, &domain, inner_html, &selftext);

        submissions.push(RedditSubmission {
            id,
            fullname,
            subreddit,
            author,
            title,
            selftext,
            permalink,
            url,
            domain,
            score,
            num_comments,
            created_utc,
            over_18,
            spoiler,
            stickied,
            locked,
            archived,
            flair_text: None,
            media,
            crosspost: None,
        });
    }

    let after = extract_shreddit_after_cursor(html)
        .or_else(|| submissions.last().map(|s| s.fullname.clone()));

    RedditListingPage {
        submissions,
        after,
        before: None,
    }
}

fn parse_old_reddit_html(html: &str, fallback_subreddit: &str) -> RedditListingPage {
    let mut submissions = Vec::new();
    let mut cursor = 0usize;

    while let Some(rel_pos) = html[cursor..].find("data-fullname=\"t3_") {
        let attr_pos = cursor + rel_pos;
        // Walk backwards to find the opening `<div` tag
        let tag_start = html[..attr_pos].rfind('<').unwrap_or(attr_pos);
        let Some(rel_tag_end) = find_tag_end(&html[tag_start..]) else {
            break;
        };
        let open_tag = &html[tag_start..tag_start + rel_tag_end + 1];
        let body_start = tag_start + rel_tag_end + 1;
        cursor = body_start;

        if has_truthy_attr(open_tag, "data-promoted")
            || has_css_class(open_tag, "promotedlink")
            || has_css_class(open_tag, "promoted")
        {
            continue;
        }

        let fullname = get_attr(open_tag, "data-fullname").unwrap_or_default();
        let id = fullname
            .strip_prefix("t3_")
            .unwrap_or(&fullname)
            .trim()
            .to_string();
        if id.is_empty() {
            continue;
        }

        // Bound lookahead to this submission's `<div class="thing">` (before the next `data-fullname="t3_`)
        let next_thing_rel = html[body_start..]
            .find("data-fullname=\"t3_")
            .unwrap_or(6144)
            .min(6144);
        let lookahead_end = html.floor_char_boundary((body_start + next_thing_rel).min(html.len()));
        let snippet = &html[body_start..lookahead_end];
        let title = extract_old_reddit_title(snippet).unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let flair_text = extract_old_reddit_flair(snippet);

        let author = get_attr(open_tag, "data-author")
            .map(|s| decode_html_entities(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "[deleted]".to_string());
        let subreddit = get_attr(open_tag, "data-subreddit")
            .map(|s| decode_html_entities(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_subreddit.to_string());
        let permalink = get_attr(open_tag, "data-permalink")
            .map(|s| decode_html_entities(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("/r/{subreddit}/comments/{id}/"));
        let raw_url = get_attr(open_tag, "data-url")
            .map(|s| decode_html_entities(&s))
            .unwrap_or_default();
        let url = if raw_url.is_empty() {
            format!("https://www.reddit.com{permalink}")
        } else if raw_url.starts_with('/') {
            format!("https://www.reddit.com{raw_url}")
        } else {
            raw_url
        };
        let domain = get_attr(open_tag, "data-domain")
            .map(|s| decode_html_entities(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| extract_domain(&url, &subreddit));
        let score = get_attr(open_tag, "data-score")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0);
        let num_comments = get_attr(open_tag, "data-comments-count")
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let created_utc = get_attr(open_tag, "data-timestamp")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .map(|ms| if ms > 10_000_000_000 { ms / 1000 } else { ms })
            .unwrap_or(0);
        let over_18 = has_truthy_attr(open_tag, "data-nsfw") || has_css_class(open_tag, "over18");
        let spoiler =
            has_truthy_attr(open_tag, "data-spoiler") || has_css_class(open_tag, "spoiler");
        let stickied = has_css_class(open_tag, "stickied");

        let media = infer_shreddit_media("", &url, &domain, snippet, "");

        submissions.push(RedditSubmission {
            id,
            fullname,
            subreddit,
            author,
            title,
            selftext: String::new(),
            permalink,
            url,
            domain,
            score,
            num_comments,
            created_utc,
            over_18,
            spoiler,
            stickied,
            locked: false,
            archived: false,
            flair_text,
            media,
            crosspost: None,
        });
    }

    let after = extract_old_reddit_after_cursor(html)
        .or_else(|| submissions.last().map(|s| s.fullname.clone()));

    RedditListingPage {
        submissions,
        after,
        before: None,
    }
}

fn infer_shreddit_media(
    post_type: &str,
    url: &str,
    domain: &str,
    inner_html: &str,
    selftext: &str,
) -> RedditMediaKind {
    let lower_url = url.to_ascii_lowercase();
    if post_type == "video" || domain == "v.redd.it" || lower_url.contains("v.redd.it") {
        let poster = extract_first_img_src(inner_html);
        return RedditMediaKind::Video {
            fallback_url: url.to_string(),
            dash_url: None,
            poster_url: poster,
            width: None,
            height: None,
            duration_secs: None,
        };
    }
    if let Some((full_gif, giphy_thumb)) = crate::model::submission::resolve_giphy_urls(url) {
        return RedditMediaKind::Image {
            url: full_gif,
            thumb_url: extract_first_img_src(inner_html).or(Some(giphy_thumb)),
            width: None,
            height: None,
        };
    }
    if post_type == "image"
        || domain == "i.redd.it"
        || lower_url.ends_with(".jpg")
        || lower_url.ends_with(".jpeg")
        || lower_url.ends_with(".png")
        || lower_url.ends_with(".webp")
        || lower_url.ends_with(".gif")
    {
        return RedditMediaKind::Image {
            url: url.to_string(),
            thumb_url: extract_first_img_src(inner_html),
            width: None,
            height: None,
        };
    }
    if post_type == "text"
        || domain.starts_with("self.")
        || lower_url.contains("/comments/")
        || !selftext.is_empty()
    {
        return RedditMediaKind::SelfText;
    }
    RedditMediaKind::ExternalLink {
        url: url.to_string(),
        domain: domain.to_string(),
        thumb_url: extract_first_img_src(inner_html),
    }
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut in_quote: Option<u8> = None;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        match in_quote {
            Some(q) if b == q => in_quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => in_quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
    }
    None
}

fn get_attr(tag: &str, name: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let needle = name.as_bytes();
    let mut i = 0usize;
    while i + needle.len() < bytes.len() {
        let is_boundary = i == 0 || bytes[i - 1].is_ascii_whitespace();
        if is_boundary
            && bytes[i..].starts_with(needle)
            && bytes.get(i + needle.len()) == Some(&b'=')
        {
            let val_start = i + needle.len() + 1;
            let quote = *bytes.get(val_start)?;
            if quote == b'"' || quote == b'\'' {
                let rest = tag.get(val_start + 1..)?;
                let end = rest.find(quote as char)?;
                return Some(rest[..end].to_string());
            }
        }
        i += 1;
    }
    None
}

fn has_css_class(tag: &str, class_name: &str) -> bool {
    get_attr(tag, "class")
        .is_some_and(|cls| cls.split_whitespace().any(|tok| tok == class_name))
}

fn has_truthy_attr(tag: &str, name: &str) -> bool {
    if let Some(val) = get_attr(tag, name) {
        let v = val.trim().to_ascii_lowercase();
        return !v.is_empty() && v != "false" && v != "0";
    }
    // Check boolean attribute without `=` (e.g. `<shreddit-post nsfw ...>`)
    for token in tag.split_whitespace() {
        let clean = token.trim_end_matches(['>', '/']);
        if clean.eq_ignore_ascii_case(name) {
            return true;
        }
    }
    false
}

fn parse_iso_or_unix_timestamp(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp());
    }
    if let Ok(num) = trimmed.parse::<i64>() {
        return Some(if num > 10_000_000_000 {
            num / 1000
        } else {
            num
        });
    }
    None
}

fn extract_shreddit_selftext(inner_html: &str) -> String {
    let marker = "slot=\"text-body\"";
    let Some(pos) = inner_html.find(marker) else {
        return String::new();
    };
    let Some(rel_end) = find_tag_end(&inner_html[pos..]) else {
        return String::new();
    };
    let content_start = pos + rel_end + 1;
    let slice = &inner_html[content_start..];
    let end = slice.find("</div>").unwrap_or(slice.len().min(2048));
    strip_html_tags(&slice[..end])
}

fn extract_old_reddit_title(snippet: &str) -> Option<String> {
    // Specifically match `<a ... class="... title ...">` so we skip `<p class="title">`
    // (which wraps `<span class="linkflairlabel">` before the `<a class="title">`).
    let mut cursor = 0usize;
    while let Some(rel) = snippet[cursor..].find("<a") {
        let tag_start = cursor + rel;
        let next_byte = snippet.as_bytes().get(tag_start + 2).copied().unwrap_or(0);
        if !next_byte.is_ascii_whitespace() {
            cursor = tag_start + 2;
            continue;
        }
        let rel_end = find_tag_end(&snippet[tag_start..])?;
        let open_tag = &snippet[tag_start..tag_start + rel_end + 1];
        let content_start = tag_start + rel_end + 1;
        cursor = content_start;

        let is_title_link = get_attr(open_tag, "class")
            .is_some_and(|cls| cls.split_whitespace().any(|tok| tok == "title"));
        if is_title_link {
            let end = snippet[content_start..].find("</a>")?;
            let text = strip_html_tags(&snippet[content_start..content_start + end]);
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn extract_old_reddit_flair(snippet: &str) -> Option<String> {
    let pos = snippet.find("linkflairlabel")?;
    let tag_start = snippet[..pos].rfind('<')?;
    let rel_end = find_tag_end(&snippet[tag_start..])?;
    let content_start = tag_start + rel_end + 1;
    let end = snippet[content_start..].find("</span>")?;
    let text = strip_html_tags(&snippet[content_start..content_start + end]);
    (!text.is_empty()).then_some(text)
}

fn extract_first_img_src(inner_html: &str) -> Option<String> {
    let mut cursor = 0usize;
    while let Some(rel) = inner_html[cursor..].find("<img") {
        let start = cursor + rel;
        let end = find_tag_end(&inner_html[start..])?;
        let tag = &inner_html[start..start + end + 1];
        cursor = start + end + 1;
        if let Some(src) = get_attr(tag, "src") {
            let decoded = decode_html_entities(&src);
            if decoded.starts_with("https://") || decoded.starts_with("http://") {
                return Some(decoded);
            }
            if decoded.starts_with("//") {
                return Some(format!("https:{decoded}"));
            }
        }
    }
    None
}

fn extract_shreddit_after_cursor(html: &str) -> Option<String> {
    if let Some(pos) = html.find("more-posts-cursor=\"") {
        let rest = &html[pos + "more-posts-cursor=\"".len()..];
        if let Some(end) = rest.find('"') {
            let cur = decode_html_entities(&rest[..end]);
            if !cur.is_empty() {
                return Some(cur);
            }
        }
    }
    if let Some(pos) = html.find("community-more-posts/") {
        let rest = &html[pos..html.floor_char_boundary((pos + 512).min(html.len()))];
        if let Some(after_pos) = rest.find("after=") {
            let after_rest = &rest[after_pos + "after=".len()..];
            let end = after_rest
                .find(['&', '"', '\'', ' '])
                .unwrap_or(after_rest.len());
            let cur = decode_html_entities(&after_rest[..end]);
            if !cur.is_empty() {
                return Some(cur);
            }
        }
    }
    None
}

fn extract_old_reddit_after_cursor(html: &str) -> Option<String> {
    let pos = html.find("class=\"next-button\"")?;
    let rest = &html[pos..html.floor_char_boundary((pos + 512).min(html.len()))];
    let after_pos = rest.find("after=")?;
    let after_rest = &rest[after_pos + "after=".len()..];
    let end = after_rest
        .find(['&', '"', '\'', ' '])
        .unwrap_or(after_rest.len());
    let cur = decode_html_entities(&after_rest[..end]);
    (!cur.is_empty()).then_some(cur)
}

fn extract_domain(url: &str, subreddit: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| format!("self.{subreddit}"))
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_html_entities(out.trim())
}
