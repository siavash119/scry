//! HTML scraper for Reddit subreddit listing pages backed by `scraper` (`html5ever`).
//!
//! Supports both:
//! 1. Modern Shreddit SSR HTML (`www.reddit.com/r/<sub>/{sort}/` and
//!    `www.reddit.com/svc/shreddit/community-more-posts/{sort}/`) via `<shreddit-post ...>` elements
//!    and `more-posts-cursor` / `faceplate-partial` pagination cursors.
//! 2. Classic Old Reddit HTML (`old.reddit.com/r/<sub>/{sort}/`) via `<div class="... thing ..."
//!    data-fullname="t3_...">` elements and `next-button` `after=` pagination links.

use scraper::{ElementRef, Html, Selector};

use crate::model::submission::{RedditListingPage, RedditMediaKind, RedditSubmission};

/// Parses a Reddit subreddit HTML document (either Shreddit `<shreddit-post>` or Old Reddit
/// `<div class="thing" data-fullname="t3_...">`) into a [`RedditListingPage`].
///
/// Returns `None` if neither format yields any submissions (e.g. login wall or JS interstitial).
pub fn parse_subreddit_html(html: &str, fallback_subreddit: &str) -> Option<RedditListingPage> {
    let doc = Html::parse_document(html);
    if html.contains("<shreddit-post") {
        let page = parse_shreddit_html(&doc, html, fallback_subreddit);
        if !page.submissions.is_empty() {
            return Some(page);
        }
    }
    if html.contains("data-fullname=\"t3_") || html.contains("data-fullname='t3_") {
        let page = parse_old_reddit_html(&doc, fallback_subreddit);
        if !page.submissions.is_empty() {
            return Some(page);
        }
    }
    None
}

fn has_truthy_attr(el: ElementRef<'_>, name: &str) -> bool {
    let Some(val) = el.value().attr(name) else {
        return false;
    };
    let v = val.trim().to_ascii_lowercase();
    // HTML boolean attributes (e.g. `<shreddit-post nsfw>`) parse as `Some("")` in html5ever.
    v != "false" && v != "0"
}

fn has_css_class(el: ElementRef<'_>, class_name: &str) -> bool {
    el.value()
        .attr("class")
        .is_some_and(|cls| cls.split_whitespace().any(|tok| tok == class_name))
}

fn element_text_trimmed(el: ElementRef<'_>) -> String {
    el.text().collect::<String>().trim().to_string()
}

fn extract_first_img_src(el: ElementRef<'_>) -> Option<String> {
    let sel = Selector::parse("img[src]").ok()?;
    for img in el.select(&sel) {
        if let Some(src) = img.value().attr("src").map(str::trim) {
            if src.starts_with("https://") || src.starts_with("http://") {
                return Some(src.to_string());
            }
            if src.starts_with("//") {
                return Some(format!("https:{src}"));
            }
        }
    }
    None
}

fn parse_shreddit_html(doc: &Html, html: &str, fallback_subreddit: &str) -> RedditListingPage {
    let Ok(post_sel) = Selector::parse("shreddit-post") else {
        return RedditListingPage {
            submissions: Vec::new(),
            after: None,
            before: None,
        };
    };
    let selftext_sel = Selector::parse(r#"[slot="text-body"]"#).ok();
    let mut submissions = Vec::new();

    for el in doc.select(&post_sel) {
        if has_truthy_attr(el, "is-promoted") || has_truthy_attr(el, "promoted") {
            continue;
        }

        let raw_id = el.value().attr("id").unwrap_or("").trim().to_string();
        let id = raw_id
            .strip_prefix("t3_")
            .unwrap_or(&raw_id)
            .trim()
            .to_string();
        if id.is_empty() {
            continue;
        }
        let fullname = if raw_id.starts_with("t3_") {
            raw_id
        } else {
            format!("t3_{id}")
        };

        let title = el
            .value()
            .attr("post-title")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }

        let author = el
            .value()
            .attr("author")
            .map(|s| s.trim().trim_start_matches("u/").to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "[deleted]".to_string());

        let subreddit = el
            .value()
            .attr("subreddit-prefixed-name")
            .or_else(|| el.value().attr("subreddit-name"))
            .map(|s| s.trim().trim_start_matches("r/").to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_subreddit.to_string());

        let permalink = el
            .value()
            .attr("permalink")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("/r/{subreddit}/comments/{id}/"));

        let content_href = el
            .value()
            .attr("content-href")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let url = if content_href.is_empty() {
            format!("https://www.reddit.com{permalink}")
        } else if content_href.starts_with('/') {
            format!("https://www.reddit.com{content_href}")
        } else {
            content_href
        };

        let domain = el
            .value()
            .attr("domain")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| extract_domain(&url, &subreddit));

        let score = el
            .value()
            .attr("score")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0);
        let num_comments = el
            .value()
            .attr("comment-count")
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);

        let created_utc = el
            .value()
            .attr("created-timestamp")
            .and_then(parse_iso_or_unix_timestamp)
            .unwrap_or(0);

        let over_18 = has_truthy_attr(el, "nsfw") || has_truthy_attr(el, "is-nsfw");
        let spoiler = has_truthy_attr(el, "spoiler") || has_truthy_attr(el, "is-spoiler");
        let stickied = has_truthy_attr(el, "stickied") || has_truthy_attr(el, "is-stickied");
        let locked = has_truthy_attr(el, "locked") || has_truthy_attr(el, "is-locked");
        let archived = has_truthy_attr(el, "archived") || has_truthy_attr(el, "is-archived");

        let post_type = el
            .value()
            .attr("post-type")
            .unwrap_or("")
            .to_ascii_lowercase();
        let selftext = selftext_sel
            .as_ref()
            .and_then(|sel| el.select(sel).next())
            .map(element_text_trimmed)
            .unwrap_or_default();

        let media = infer_shreddit_media(&post_type, &url, &domain, el, &selftext);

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

    let after = extract_shreddit_after_cursor(doc, html)
        .or_else(|| submissions.last().map(|s| s.fullname.clone()));

    RedditListingPage {
        submissions,
        after,
        before: None,
    }
}

fn parse_old_reddit_html(doc: &Html, fallback_subreddit: &str) -> RedditListingPage {
    let Ok(thing_sel) = Selector::parse(r#"[data-fullname^="t3_"]"#) else {
        return RedditListingPage {
            submissions: Vec::new(),
            after: None,
            before: None,
        };
    };
    let title_sel = Selector::parse("a.title").ok();
    let flair_sel = Selector::parse("span.linkflairlabel").ok();
    let mut submissions = Vec::new();

    for el in doc.select(&thing_sel) {
        if has_truthy_attr(el, "data-promoted")
            || has_css_class(el, "promotedlink")
            || has_css_class(el, "promoted")
        {
            continue;
        }

        let fullname = el.value().attr("data-fullname").unwrap_or("").trim().to_string();
        let id = fullname
            .strip_prefix("t3_")
            .unwrap_or(&fullname)
            .trim()
            .to_string();
        if id.is_empty() {
            continue;
        }

        let title = title_sel
            .as_ref()
            .and_then(|sel| el.select(sel).next())
            .map(element_text_trimmed)
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let flair_text = flair_sel
            .as_ref()
            .and_then(|sel| el.select(sel).next())
            .map(element_text_trimmed)
            .filter(|s| !s.is_empty());

        let author = el
            .value()
            .attr("data-author")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "[deleted]".to_string());
        let subreddit = el
            .value()
            .attr("data-subreddit")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_subreddit.to_string());
        let permalink = el
            .value()
            .attr("data-permalink")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("/r/{subreddit}/comments/{id}/"));
        let raw_url = el
            .value()
            .attr("data-url")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let url = if raw_url.is_empty() {
            format!("https://www.reddit.com{permalink}")
        } else if raw_url.starts_with('/') {
            format!("https://www.reddit.com{raw_url}")
        } else {
            raw_url
        };
        let domain = el
            .value()
            .attr("data-domain")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| extract_domain(&url, &subreddit));
        let score = el
            .value()
            .attr("data-score")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0);
        let num_comments = el
            .value()
            .attr("data-comments-count")
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let created_utc = el
            .value()
            .attr("data-timestamp")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .map(|ms| if ms > 10_000_000_000 { ms / 1000 } else { ms })
            .unwrap_or(0);
        let over_18 = has_truthy_attr(el, "data-nsfw") || has_css_class(el, "over18");
        let spoiler = has_truthy_attr(el, "data-spoiler") || has_css_class(el, "spoiler");
        let stickied = has_css_class(el, "stickied");

        let media = infer_shreddit_media("", &url, &domain, el, "");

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

    let after = extract_old_reddit_after_cursor(doc)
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
    el: ElementRef<'_>,
    selftext: &str,
) -> RedditMediaKind {
    let lower_url = url.to_ascii_lowercase();
    if post_type == "video" || domain == "v.redd.it" || lower_url.contains("v.redd.it") {
        let poster = extract_first_img_src(el);
        return RedditMediaKind::Video {
            fallback_url: url.to_string(),
            dash_url: None,
            hls_url: None,
            poster_url: poster,
            width: None,
            height: None,
            duration_secs: None,
        };
    }
    if let Some((full_gif, giphy_thumb)) = crate::model::submission::resolve_giphy_urls(url) {
        return RedditMediaKind::Image {
            url: full_gif,
            thumb_url: extract_first_img_src(el).or(Some(giphy_thumb)),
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
            thumb_url: extract_first_img_src(el),
            width: None,
            height: None,
        };
    }
    if let Some(video_url) = crate::model::submission::resolve_imgur_gifv_mp4(url)
        .or_else(|| crate::model::submission::is_redgifs_video_url(url).then(|| url.to_string()))
    {
        return RedditMediaKind::Video {
            fallback_url: video_url,
            dash_url: None,
            hls_url: None,
            poster_url: extract_first_img_src(el),
            width: None,
            height: None,
            duration_secs: None,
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
        thumb_url: extract_first_img_src(el),
    }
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

fn extract_after_query_param(raw_url: &str) -> Option<String> {
    let parsed = url::Url::parse(raw_url)
        .or_else(|_| url::Url::parse(&format!("https://www.reddit.com/{}", raw_url.trim_start_matches('/'))))
        .ok()?;
    parsed
        .query_pairs()
        .find(|(k, _)| k == "after")
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.is_empty())
}

fn extract_shreddit_after_cursor(doc: &Html, html: &str) -> Option<String> {
    if let Ok(sel) = Selector::parse("[more-posts-cursor]")
        && let Some(cur) = doc
            .select(&sel)
            .find_map(|el| el.value().attr("more-posts-cursor"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        return Some(cur.to_string());
    }
    if let Ok(sel) = Selector::parse("faceplate-partial[src]")
        && let Some(cur) = doc
            .select(&sel)
            .filter_map(|el| el.value().attr("src"))
            .filter(|src| src.contains("community-more-posts/"))
            .find_map(extract_after_query_param)
    {
        return Some(cur);
    }
    if let Some(pos) = html.find("community-more-posts/") {
        let rest = &html[pos..html.floor_char_boundary((pos + 512).min(html.len()))];
        if let Some(after_pos) = rest.find("after=") {
            let after_rest = &rest[after_pos + "after=".len()..];
            let end = after_rest
                .find(['&', '"', '\'', ' '])
                .unwrap_or(after_rest.len());
            let cur = scry_core::decode_html_entities(&after_rest[..end]);
            if !cur.is_empty() {
                return Some(cur);
            }
        }
    }
    None
}

fn extract_old_reddit_after_cursor(doc: &Html) -> Option<String> {
    let sel = Selector::parse(".next-button a[href]").ok()?;
    doc.select(&sel)
        .filter_map(|el| el.value().attr("href"))
        .find_map(extract_after_query_param)
}

fn extract_domain(url: &str, subreddit: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| format!("self.{subreddit}"))
}
