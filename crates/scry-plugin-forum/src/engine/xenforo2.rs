//! XenForo 2.x HTML5 DOM parser (`XenForo2Engine`) backed by `scraper` (`html5ever`).

use std::collections::HashSet;
use std::sync::LazyLock;

use scraper::{ElementRef, Html, Node, Selector};
use scry_core::{RichTextSpan, RichTextStyle};

use super::ForumEngine;
use crate::model::forum::{
    ForumCategory, ForumLinkTarget, ForumListingPage, ForumMemberProfile, ForumPost,
    ForumSiteIndexPage, ForumThreadPage, ForumThreadSummary, PostEmbed, PostMediaItem, PostQuote,
    PostSpoiler, SubforumSummary,
};
use crate::model::route::{ForumRoute, parse_slug_and_id};
use crate::model::site::{ForumEngineKind, ForumSite};

/// XenForo 2.x HTML5 DOM implementation of [`ForumEngine`].
pub struct XenForo2Engine;

impl ForumEngine for XenForo2Engine {
    fn kind(&self) -> ForumEngineKind {
        ForumEngineKind::XenForo2
    }

    fn detect(&self, html: &str) -> Option<(Option<String>, Option<String>)> {
        detect_xenforo2(html)
    }

    fn parse_site_index(&self, site: &ForumSite, html: &str, now: u64) -> ForumSiteIndexPage {
        parse_site_index(site, html, now)
    }

    fn parse_listing_page(
        &self,
        site: &ForumSite,
        html: &str,
        subforum_id: Option<u64>,
        fallback_title: &str,
        page: u32,
        now: u64,
    ) -> ForumListingPage {
        parse_listing_page(site, html, subforum_id, fallback_title, page, now)
    }

    fn parse_thread_page(
        &self,
        site: &ForumSite,
        html: &str,
        thread_id: u64,
        slug: &str,
        page: u32,
        now: u64,
    ) -> ForumThreadPage {
        parse_thread_page(site, html, thread_id, slug, page, now)
    }

    fn parse_member_page(
        &self,
        site: &ForumSite,
        html: &str,
        member_id: u64,
        slug: &str,
        now: u64,
    ) -> ForumMemberProfile {
        parse_member_page(site, html, member_id, slug, now)
    }
}

static SEL_HTML: LazyLock<Option<Selector>> = LazyLock::new(|| Selector::parse("html").ok());
static SEL_TITLE: LazyLock<Option<Selector>> = LazyLock::new(|| Selector::parse("title").ok());
static SEL_IMG: LazyLock<Option<Selector>> = LazyLock::new(|| Selector::parse("img").ok());
static SEL_IFRAME: LazyLock<Option<Selector>> = LazyLock::new(|| Selector::parse("iframe").ok());
static SEL_CODE: LazyLock<Option<Selector>> = LazyLock::new(|| Selector::parse("code").ok());
static SEL_QUOTE_BODY: LazyLock<Option<Selector>> =
    LazyLock::new(|| Selector::parse(".bbCodeBlock-expandContent").ok());
static SEL_SPOILER_TITLE: LazyLock<Option<Selector>> =
    LazyLock::new(|| Selector::parse(".bbCodeSpoiler-button-title").ok());
static SEL_SPOILER_BODY: LazyLock<Option<Selector>> =
    LazyLock::new(|| Selector::parse(".bbCodeSpoiler-content").ok());

fn sel(s: &str) -> Option<Selector> {
    Selector::parse(s).ok()
}

fn text_of(el: ElementRef<'_>) -> String {
    let mut out = String::new();
    for t in el.text() {
        out.push_str(t);
    }
    collapse_ws(&out)
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parses human-formatted XenForo counts like `"1,234"`, `"14.2K"`, `"2.1M"`.
pub fn parse_compact_count(raw: &str) -> Option<u64> {
    let cleaned = raw.trim().replace(',', "").to_ascii_uppercase();
    if cleaned.is_empty() {
        return None;
    }
    if let Some(num_str) = cleaned.strip_suffix('K') {
        let v: f64 = num_str.trim().parse().ok()?;
        return Some((v * 1_000.0).round().max(0.0) as u64);
    }
    if let Some(num_str) = cleaned.strip_suffix('M') {
        let v: f64 = num_str.trim().parse().ok()?;
        return Some((v * 1_000_000.0).round().max(0.0) as u64);
    }
    cleaned.parse::<u64>().ok()
}

fn parse_time_unix(el: ElementRef<'_>) -> Option<u64> {
    if let Some(ts) = el
        .value()
        .attr("data-time")
        .or_else(|| el.value().attr("data-timestamp"))
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        return Some(ts);
    }
    if let Some(dt) = el.value().attr("datetime")
        && let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(dt.trim())
    {
        return Some(parsed.timestamp().max(0) as u64);
    }
    None
}

/// Detects whether `html` is a XenForo 2.x page, returning `(title, cookie_prefix)`.
pub fn detect_xenforo2(html: &str) -> Option<(Option<String>, Option<String>)> {
    let doc = Html::parse_document(html);
    let html_sel = SEL_HTML.as_ref()?;
    let root = doc.select(html_sel).next()?;
    let is_xf = root.value().attr("id") == Some("XF")
        || root
            .value()
            .attr("data-xf")
            .is_some_and(|v| v.starts_with("2."));
    if !is_xf {
        return None;
    }
    let cookie_prefix = root.value().attr("data-cookie-prefix").map(str::to_string);
    let title = SEL_TITLE
        .as_ref()
        .and_then(|s| doc.select(s).next())
        .map(text_of)
        .filter(|t| !t.is_empty());
    Some((title, cookie_prefix))
}

fn parse_total_pages(doc: &Html, current_page: u32) -> u32 {
    let mut max_p = current_page.max(1);
    if let Some(s) = sel(".pageNav-page a, .pageNav-page") {
        for el in doc.select(&s) {
            if let Ok(n) = text_of(el).parse::<u32>() {
                max_p = max_p.max(n);
            }
        }
    }
    if let Some(s) = sel(".pageNavSimple-el--current") {
        for el in doc.select(&s) {
            let txt = text_of(el);
            if let Some((_, rhs)) = txt.rsplit_once(" of ")
                && let Ok(n) = rhs.trim().parse::<u32>()
            {
                max_p = max_p.max(n);
            }
        }
    }
    max_p
}

/// Parses a XenForo 2.x `forum_list` page into [`ForumSiteIndexPage`].
pub fn parse_site_index(site: &ForumSite, html: &str, now_unix: u64) -> ForumSiteIndexPage {
    let doc = Html::parse_document(html);
    let site_title = sel("title")
        .and_then(|s| doc.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| site.name.clone());

    let mut categories = Vec::new();
    let cat_sel = sel(".block--category");
    let header_sel = sel(".block-header a, .block-header");
    let node_sel = sel(".node--forum");

    if let (Some(cat_s), Some(node_s)) = (cat_sel.as_ref(), node_sel.as_ref()) {
        for (idx, cat_el) in doc.select(cat_s).enumerate() {
            let cat_title = header_sel
                .as_ref()
                .and_then(|hs| cat_el.select(hs).next())
                .map(text_of)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| format!("Category {}", idx + 1));

            let mut subforums = Vec::new();
            for node_el in cat_el.select(node_s) {
                if let Some(sf) = parse_subforum_node(site, node_el) {
                    subforums.push(sf);
                }
            }
            if !subforums.is_empty() {
                categories.push(ForumCategory {
                    id: (idx + 1) as u64,
                    title: cat_title,
                    subforums,
                });
            }
        }

        // Fallback if forum_list doesn't wrap nodes in `.block--category`
        if categories.is_empty() {
            let mut subforums = Vec::new();
            for node_el in doc.select(node_s) {
                if let Some(sf) = parse_subforum_node(site, node_el) {
                    subforums.push(sf);
                }
            }
            if !subforums.is_empty() {
                categories.push(ForumCategory {
                    id: 1,
                    title: "Forums".to_string(),
                    subforums,
                });
            }
        }
    }

    ForumSiteIndexPage {
        site_id: site.site_id.clone(),
        site_title,
        categories,
        fetched_at_unix: now_unix,
    }
}

fn parse_subforum_node(site: &ForumSite, node_el: ElementRef<'_>) -> Option<SubforumSummary> {
    let title_a = sel(".node-title a")
        .and_then(|s| node_el.select(&s).next())?;
    let title = text_of(title_a);
    let href = title_a.value().attr("href")?;
    let abs = site.resolve_href(href)?;
    let parsed_url = url::Url::parse(&abs).ok()?;
    let (slug, id) = match ForumRoute::parse_for_site(&parsed_url, site) {
        Some(ForumRoute::Subforum {
            subforum_id, slug, ..
        }) => (slug, subforum_id),
        _ => {
            // Fallback: parse last non-empty segment `<slug>.<id>` or bare `<slug>`
            let last = parsed_url
                .path_segments()
                .and_then(|mut s| s.rfind(|seg| !seg.is_empty()))?;
            match parse_slug_and_id(last) {
                Some((s, num)) => (s, Some(num)),
                None => (last.to_string(), None),
            }
        }
    };

    let description = sel(".node-description")
        .and_then(|s| node_el.select(&s).next())
        .map(text_of)
        .unwrap_or_default();

    let mut thread_count = None;
    let mut message_count = None;
    if let Some(pairs_s) = sel(".node-stats dl.pairs") {
        let dt_s = sel("dt");
        let dd_s = sel("dd");
        for dl in node_el.select(&pairs_s) {
            let label = dt_s
                .as_ref()
                .and_then(|s| dl.select(s).next())
                .map(text_of)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let val = dd_s
                .as_ref()
                .and_then(|s| dl.select(s).next())
                .map(text_of)
                .and_then(|v| parse_compact_count(&v));
            if label.contains("thread") {
                thread_count = val;
            } else if label.contains("message") || label.contains("post") {
                message_count = val;
            }
        }
    }

    let latest_thread_title = sel(".node-extra-title")
        .and_then(|s| node_el.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty());
    let latest_author = sel(".node-extra-user .username, .node-extra-user")
        .and_then(|s| node_el.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty());
    let latest_timestamp_unix = sel(".node-extra-date time, .node-extra time")
        .and_then(|s| node_el.select(&s).next())
        .and_then(parse_time_unix);

    Some(SubforumSummary {
        id,
        slug,
        title,
        description,
        thread_count,
        message_count,
        latest_thread_title,
        latest_author,
        latest_timestamp_unix,
    })
}

/// Parses a XenForo 2.x `forum_view` or `whats_new_posts` listing page into [`ForumListingPage`].
pub fn parse_listing_page(
    site: &ForumSite,
    html: &str,
    subforum_id: Option<u64>,
    fallback_title: &str,
    page: u32,
    now_unix: u64,
) -> ForumListingPage {
    let doc = Html::parse_document(html);
    let title = sel(".p-title-value")
        .and_then(|s| doc.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| fallback_title.to_string());

    let total_pages = parse_total_pages(&doc, page);
    let mut threads = Vec::new();
    let mut seen_ids = HashSet::new();

    if let Some(item_s) = sel(".structItem--thread") {
        let title_links_s = sel(".structItem-title a");
        let label_s = sel(".structItem-title .label");
        let author_s = sel(".structItem-minor .username");
        let start_time_s = sel(".structItem-startDate time");
        let latest_time_s = sel(".structItem-cell--latest time");
        let latest_user_s = sel(".structItem-cell--latest .username");
        let meta_pairs_s = sel(".structItem-cell--meta dl.pairs");
        let forum_link_s = sel(".structItem-parts a[href]");
        let dt_s = sel("dt");
        let dd_s = sel("dd");

        for row in doc.select(&item_s) {
            let classes = row.value().attr("class").unwrap_or("");
            let is_sticky = classes.contains("is-sticky")
                || sel(".structItem-status--sticky")
                    .is_some_and(|s| row.select(&s).next().is_some());
            let is_locked = classes.contains("is-locked")
                || sel(".structItem-status--locked")
                    .is_some_and(|s| row.select(&s).next().is_some());

            let prefix = label_s
                .as_ref()
                .and_then(|s| row.select(s).next())
                .map(text_of)
                .filter(|t| !t.is_empty());

            // Find the actual thread link (skipping prefix filter links `.labelLink`)
            let mut thread_link: Option<(String, u64, String)> = None;
            if let Some(ref ts) = title_links_s {
                for a in row.select(ts) {
                    let a_cls = a.value().attr("class").unwrap_or("");
                    if a_cls.contains("labelLink") {
                        continue;
                    }
                    let Some(href) = a.value().attr("href") else {
                        continue;
                    };
                    let Some(abs) = site.resolve_href(href) else {
                        continue;
                    };
                    let Ok(parsed_url) = url::Url::parse(&abs) else {
                        continue;
                    };
                    if let Some(ForumRoute::Thread {
                        thread_id, slug, ..
                    }) = ForumRoute::parse_for_site(&parsed_url, site)
                    {
                        let t_title = text_of(a);
                        if !t_title.is_empty() {
                            thread_link = Some((slug, thread_id, t_title));
                            break;
                        }
                    }
                }
            }
            let Some((slug, thread_id, t_title)) = thread_link else {
                continue;
            };
            if !seen_ids.insert(thread_id) {
                continue;
            }

            let author = row
                .value()
                .attr("data-author")
                .map(str::trim)
                .filter(|a| !a.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    author_s
                        .as_ref()
                        .and_then(|s| row.select(s).next())
                        .map(text_of)
                })
                .unwrap_or_default();

            let created_utc = start_time_s
                .as_ref()
                .and_then(|s| row.select(s).next())
                .and_then(parse_time_unix)
                .unwrap_or(0);
            let last_post_utc = latest_time_s
                .as_ref()
                .and_then(|s| row.select(s).next())
                .and_then(parse_time_unix)
                .unwrap_or(created_utc);
            let last_poster = latest_user_s
                .as_ref()
                .and_then(|s| row.select(s).next())
                .map(text_of)
                .filter(|t| !t.is_empty());

            let mut reply_count = 0u64;
            let mut view_count = 0u64;
            if let Some(ref mp) = meta_pairs_s {
                for dl in row.select(mp) {
                    let lbl = dt_s
                        .as_ref()
                        .and_then(|s| dl.select(s).next())
                        .map(text_of)
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let val = dd_s
                        .as_ref()
                        .and_then(|s| dl.select(s).next())
                        .map(text_of)
                        .and_then(|v| parse_compact_count(&v))
                        .unwrap_or(0);
                    if lbl.contains("repl") {
                        reply_count = val;
                    } else if lbl.contains("view") {
                        view_count = val;
                    }
                }
            }

            let mut row_subforum_id = subforum_id;
            let mut row_subforum_title = None;
            if subforum_id.is_none()
                && let Some(ref fl) = forum_link_s
            {
                for a in row.select(fl) {
                    if let Some(href) = a.value().attr("href")
                        && let Some(abs) = site.resolve_href(href)
                        && let Ok(parsed_url) = url::Url::parse(&abs)
                        && let Some(ForumRoute::Subforum { subforum_id: sid, .. }) =
                            ForumRoute::parse_for_site(&parsed_url, site)
                    {
                        row_subforum_id = sid;
                        let ft = text_of(a);
                        if !ft.is_empty() {
                            row_subforum_title = Some(ft);
                        }
                        break;
                    }
                }
            }

            threads.push(ForumThreadSummary {
                thread_id,
                slug,
                title: t_title,
                prefix,
                author,
                author_id: None,
                subforum_id: row_subforum_id,
                subforum_title: row_subforum_title,
                created_utc,
                last_post_utc,
                last_poster,
                reply_count,
                view_count,
                is_sticky,
                is_locked,
                snippet: None,
            });
        }
    }

    ForumListingPage {
        site_id: site.site_id.clone(),
        title,
        subforum_id,
        threads,
        current_page: page.max(1),
        total_pages,
        fetched_at_unix: now_unix,
    }
}

/// Parses a XenForo 2.x `thread_view` page into [`ForumThreadPage`].
pub fn parse_thread_page(
    site: &ForumSite,
    html: &str,
    thread_id: u64,
    slug: &str,
    page: u32,
    now_unix: u64,
) -> ForumThreadPage {
    let doc = Html::parse_document(html);

    let prefix = sel(".p-title-value .label")
        .and_then(|s| doc.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty());

    let raw_title = sel(".p-title-value")
        .and_then(|s| doc.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            if slug.is_empty() {
                format!("Thread #{thread_id}")
            } else {
                slug.replace('-', " ")
            }
        });
    let title = match prefix.as_deref() {
        Some(pfx) => raw_title
            .strip_prefix(pfx)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or(&raw_title)
            .to_string(),
        None => raw_title,
    };

    let mut subforum_id = None;
    let mut subforum_title = None;
    if let Some(bc_s) = sel(".p-breadcrumbs a[href]") {
        for a in doc.select(&bc_s) {
            if let Some(href) = a.value().attr("href")
                && let Some(abs) = site.resolve_href(href)
                && let Ok(parsed_url) = url::Url::parse(&abs)
                && let Some(ForumRoute::Subforum {
                    subforum_id: sid, ..
                }) = ForumRoute::parse_for_site(&parsed_url, site)
            {
                subforum_id = sid;
                let bt = text_of(a);
                if !bt.is_empty() {
                    subforum_title = Some(bt);
                }
            }
        }
    }

    let total_pages = parse_total_pages(&doc, page);
    let mut posts = Vec::new();
    let mut op_author: Option<String> = None;

    if let Some(msg_s) = sel("article.message[data-content^='post-']") {
        let name_a_s = sel(".message-name a");
        let name_s = sel(".message-name");
        let user_title_s = sel(".message-userTitle");
        let time_s = sel(".message-attribution-main time, header.message-attribution time");
        let post_num_s = sel(".message-attribution-opposite a");
        let body_s = sel(".message-body .bbWrapper");
        let attach_s = sel(".attachmentList a[href], .message-attachments a[href]");
        let reaction_s = sel(".reactionsBar-link");

        for article in doc.select(&msg_s) {
            let Some(post_id) = article
                .value()
                .attr("data-content")
                .and_then(|v| v.strip_prefix("post-"))
                .and_then(|n| n.parse::<u64>().ok())
            else {
                continue;
            };

            let author = article
                .value()
                .attr("data-author")
                .map(str::trim)
                .filter(|a| !a.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    name_s
                        .as_ref()
                        .and_then(|s| article.select(s).next())
                        .map(text_of)
                })
                .unwrap_or_else(|| "Guest".to_string());

            let (author_slug, author_id) = name_a_s
                .as_ref()
                .and_then(|s| article.select(s).next())
                .and_then(|a| a.value().attr("href"))
                .and_then(|h| site.resolve_href(h))
                .and_then(|abs| url::Url::parse(&abs).ok())
                .and_then(|u| match ForumRoute::parse_for_site(&u, site) {
                    Some(ForumRoute::Member { member_id, slug, .. }) => Some((slug, Some(member_id))),
                    _ => None,
                })
                .unwrap_or_default();

            let author_title = user_title_s
                .as_ref()
                .and_then(|s| article.select(s).next())
                .map(text_of)
                .filter(|t| !t.is_empty());

            let created_utc = time_s
                .as_ref()
                .and_then(|s| article.select(s).next())
                .and_then(parse_time_unix)
                .unwrap_or(0);

            let post_number = post_num_s.as_ref().and_then(|s| {
                article.select(s).find_map(|a| {
                    let t = text_of(a);
                    t.strip_prefix('#')
                        .and_then(|n| n.replace(',', "").parse::<u64>().ok())
                })
            });

            if post_number == Some(1) && op_author.is_none() {
                op_author = Some(author.clone());
            }
            let is_op = post_number == Some(1)
                || op_author
                    .as_deref()
                    .is_some_and(|op| !op.is_empty() && op == author);

            let reaction_summary = reaction_s
                .as_ref()
                .and_then(|s| article.select(s).next())
                .map(text_of)
                .filter(|t| !t.is_empty());

            let mut ctx = BodyWalkCtx {
                site,
                thread_id,
                post_id,
                spans: Vec::new(),
                quotes: Vec::new(),
                media: Vec::new(),
                embeds: Vec::new(),
                spoilers: Vec::new(),
                seen_media_urls: HashSet::new(),
                seen_embed_urls: HashSet::new(),
            };

            if let Some(body_el) = body_s
                .as_ref()
                .and_then(|s| article.select(s).next())
            {
                walk_bb_children(&mut ctx, body_el, false, false, false, false, 0);
            }

            // Also extract `.attachmentList` images attached below the post body
            if let Some(ref at_s) = attach_s {
                for a in article.select(at_s) {
                    if let Some(href) = a.value().attr("href")
                        && let Some(abs) = site.resolve_href(href)
                        && is_image_attachment_url(&abs, a)
                        && ctx.seen_media_urls.insert(abs.clone())
                    {
                        let thumb = sel("img")
                            .and_then(|s| a.select(&s).next())
                            .and_then(|img| {
                                img.value()
                                    .attr("data-src")
                                    .or_else(|| img.value().attr("src"))
                            })
                            .and_then(|src| site.resolve_href(src));
                        let filename = a
                            .value()
                            .attr("title")
                            .map(str::to_string)
                            .filter(|t| !t.is_empty())
                            .unwrap_or_else(|| filename_from_url(&abs));
                        ctx.media.push(PostMediaItem {
                            url: abs,
                            thumb_url: thumb,
                            filename,
                            width: None,
                            height: None,
                        });
                    }
                }
            }

            trim_trailing_newlines(&mut ctx.spans);
            let plain_text: String = ctx.spans.iter().map(|s| s.text.as_str()).collect();

            posts.push(ForumPost {
                post_id,
                post_number,
                page_number: page.max(1),
                author,
                author_id,
                author_slug,
                author_title,
                is_op,
                created_utc,
                body_spans: ctx.spans,
                plain_text,
                quotes: ctx.quotes,
                media: ctx.media,
                embeds: ctx.embeds,
                spoilers: ctx.spoilers,
                reaction_summary,
            });
        }
    }

    ForumThreadPage {
        site_id: site.site_id.clone(),
        thread_id,
        slug: slug.to_string(),
        title,
        prefix,
        subforum_id,
        subforum_title,
        current_page: page.max(1),
        total_pages,
        posts,
        fetched_at_unix: now_unix,
    }
}

struct BodyWalkCtx<'a> {
    site: &'a ForumSite,
    thread_id: u64,
    post_id: u64,
    spans: Vec<RichTextSpan<ForumLinkTarget>>,
    quotes: Vec<PostQuote>,
    media: Vec<PostMediaItem>,
    embeds: Vec<PostEmbed>,
    spoilers: Vec<PostSpoiler>,
    seen_media_urls: HashSet<String>,
    seen_embed_urls: HashSet<String>,
}

impl<'a> BodyWalkCtx<'a> {
    fn push_newline(&mut self) {
        if let Some(last) = self.spans.last()
            && last.text.ends_with("\n\n")
        {
            return;
        }
        if !self.spans.is_empty() {
            self.spans.push(RichTextSpan::plain("\n"));
        }
    }
}

const MAX_BB_WALK_DEPTH: usize = 64;

fn walk_bb_children(
    ctx: &mut BodyWalkCtx<'_>,
    parent: ElementRef<'_>,
    bold: bool,
    italic: bool,
    underline: bool,
    in_code: bool,
    depth: usize,
) {
    if depth >= MAX_BB_WALK_DEPTH {
        return;
    }
    for child in parent.children() {
        match child.value() {
            Node::Text(t) => {
                let raw = t.text.as_ref();
                let text = if in_code {
                    raw.to_string()
                } else {
                    normalize_inline_text(raw)
                };
                if text.is_empty() {
                    continue;
                }
                let mut span = if in_code {
                    RichTextSpan::styled(text, RichTextStyle::InlineCode)
                } else {
                    RichTextSpan::plain(text)
                };
                span.bold = bold;
                span.underline = underline;
                let _ = italic;
                ctx.spans.push(span);
            }
            Node::Element(el_data) => {
                let Some(el_ref) = ElementRef::wrap(child) else {
                    continue;
                };
                let tag = el_data.name();
                let cls = el_data.attr("class").unwrap_or("");

                // Structured XenForo quote block
                if tag == "blockquote" && (cls.contains("bbCodeBlock--quote") || el_data.attr("data-quote").is_some()) {
                    let quote_author = el_data
                        .attr("data-quote")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Quoted")
                        .to_string();
                    let source_post_id = el_data
                        .attr("data-source")
                        .and_then(|s| s.strip_prefix("post:"))
                        .and_then(|n| n.trim().parse::<u64>().ok());
                    let excerpt = SEL_QUOTE_BODY
                        .as_ref()
                        .and_then(|s| el_ref.select(s).next())
                        .map(text_of)
                        .unwrap_or_else(|| text_of(el_ref));
                    let short_excerpt = truncate_chars(&excerpt, 240);

                    ctx.quotes.push(PostQuote {
                        author: quote_author.clone(),
                        source_post_id,
                        excerpt: short_excerpt.clone(),
                    });

                    ctx.push_newline();
                    let header_lbl = match source_post_id {
                        Some(pid) => format!("> {quote_author} (#{pid}): "),
                        None => format!("> {quote_author}: "),
                    };
                    if let Some(pid) = source_post_id {
                        ctx.spans.push(
                            RichTextSpan::link(header_lbl, ForumLinkTarget::JumpToPost(pid))
                                .with_style(RichTextStyle::QuoteLink),
                        );
                    } else {
                        ctx.spans
                            .push(RichTextSpan::styled(header_lbl, RichTextStyle::Quote));
                    }
                    if !short_excerpt.is_empty() {
                        ctx.spans.push(RichTextSpan::styled(
                            short_excerpt,
                            RichTextStyle::Quote,
                        ));
                    }
                    ctx.push_newline();
                    continue;
                }

                // BBCode Spoiler block
                if cls.contains("bbCodeSpoiler") {
                    let title = SEL_SPOILER_TITLE
                        .as_ref()
                        .and_then(|s| el_ref.select(s).next())
                        .map(text_of)
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| "Spoiler".to_string());
                    let body = SEL_SPOILER_BODY
                        .as_ref()
                        .and_then(|s| el_ref.select(s).next())
                        .map(text_of)
                        .unwrap_or_else(|| text_of(el_ref));
                    let idx = ctx.spoilers.len();
                    ctx.spoilers.push(PostSpoiler {
                        title: title.clone(),
                        body_text: body,
                    });
                    ctx.push_newline();
                    ctx.spans.push(RichTextSpan::link(
                        format!("[Spoiler: {title}]"),
                        ForumLinkTarget::ToggleSpoiler {
                            post_id: ctx.post_id,
                            spoiler_idx: idx,
                        },
                    ));
                    ctx.push_newline();
                    continue;
                }

                // Code block
                if tag == "pre" || cls.contains("bbCodeBlock--code") {
                    let code_text = SEL_CODE
                        .as_ref()
                        .and_then(|s| el_ref.select(s).next())
                        .map(|c| c.text().collect::<String>())
                        .unwrap_or_else(|| el_ref.text().collect::<String>());
                    let trimmed = code_text.trim_matches('\n');
                    if !trimmed.is_empty() {
                        ctx.push_newline();
                        ctx.spans.push(RichTextSpan::styled(
                            trimmed.to_string(),
                            RichTextStyle::BlockCode,
                        ));
                        ctx.push_newline();
                    }
                    continue;
                }

                // Third-party media embeds (iframe / data-s9e-mediaembed)
                if tag == "iframe" || el_data.attr("data-s9e-mediaembed").is_some() {
                    if let Some(embed) = extract_media_embed(el_ref)
                        && ctx.seen_embed_urls.insert(embed.url.clone())
                    {
                        ctx.embeds.push(embed);
                    }
                    continue;
                }

                // Inline images
                if tag == "img" {
                    let cls_l = cls.to_ascii_lowercase();
                    if cls_l.contains("smilie") || cls_l.contains("emoji") {
                        if let Some(alt) = el_data.attr("alt")
                            && !alt.is_empty()
                        {
                            ctx.spans.push(RichTextSpan::plain(alt.to_string()));
                        }
                        continue;
                    }
                    let src = el_data
                        .attr("data-url")
                        .or_else(|| el_data.attr("data-src"))
                        .or_else(|| el_data.attr("src"));
                    if let Some(raw_src) = src
                        && !raw_src.starts_with("data:")
                        && !raw_src.contains("/smilies/")
                        && let Some(abs) = ctx.site.resolve_href(raw_src)
                        && ctx.seen_media_urls.insert(abs.clone())
                    {
                        let filename = el_data
                            .attr("alt")
                            .map(str::trim)
                            .filter(|a| !a.is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| filename_from_url(&abs));
                        ctx.media.push(PostMediaItem {
                            url: abs,
                            thumb_url: None,
                            filename,
                            width: el_data.attr("width").and_then(|w| w.parse().ok()),
                            height: el_data.attr("height").and_then(|h| h.parse().ok()),
                        });
                    }
                    continue;
                }

                match tag {
                    "br" => ctx.spans.push(RichTextSpan::plain("\n")),
                    "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" => {
                        if tag == "li" {
                            ctx.push_newline();
                            ctx.spans.push(RichTextSpan::plain("• "));
                        } else if !ctx.spans.is_empty() {
                            ctx.push_newline();
                        }
                        walk_bb_children(ctx, el_ref, bold, italic, underline, in_code, depth + 1);
                        ctx.push_newline();
                    }
                    "b" | "strong" => walk_bb_children(ctx, el_ref, true, italic, underline, in_code, depth + 1),
                    "i" | "em" => walk_bb_children(ctx, el_ref, bold, true, underline, in_code, depth + 1),
                    "u" => walk_bb_children(ctx, el_ref, bold, italic, true, in_code, depth + 1),
                    "code" => walk_bb_children(ctx, el_ref, bold, italic, underline, true, depth + 1),
                    "a" => {
                        let link_text = text_of(el_ref);
                        // Also collect nested images inside `<a href="full.jpg"><img src="thumb.jpg"></a>`
                        if let Some(href) = el_data.attr("href")
                            && let Some(abs) = ctx.site.resolve_href(href)
                        {
                            if let Some(img) = SEL_IMG.as_ref().and_then(|s| el_ref.select(s).next()) {
                                let thumb = img
                                    .value()
                                    .attr("data-src")
                                    .or_else(|| img.value().attr("src"))
                                    .and_then(|s| ctx.site.resolve_href(s));
                                if is_likely_image_url(&abs) && ctx.seen_media_urls.insert(abs.clone()) {
                                    ctx.media.push(PostMediaItem {
                                        url: abs,
                                        thumb_url: thumb,
                                        filename: filename_from_url(href),
                                        width: None,
                                        height: None,
                                    });
                                    continue;
                                }
                            }
                            if !link_text.is_empty() {
                                let target = classify_link(ctx.site, ctx.thread_id, &abs);
                                ctx.spans.push(RichTextSpan::link(link_text, target));
                            }
                        } else {
                            walk_bb_children(ctx, el_ref, bold, italic, underline, in_code, depth + 1);
                        }
                    }
                    "script" | "style" | "noscript" => {}
                    _ => walk_bb_children(ctx, el_ref, bold, italic, underline, in_code, depth + 1),
                }
            }
            _ => {}
        }
    }
}

fn classify_link(site: &ForumSite, current_thread_id: u64, abs_url: &str) -> ForumLinkTarget {
    if let Ok(parsed) = url::Url::parse(abs_url)
        && site.matches_url(&parsed)
        && let Some(route) = ForumRoute::parse_for_site(&parsed, site)
    {
        if let ForumRoute::Thread {
            thread_id,
            focus_post_id: Some(pid),
            ..
        } = &route
            && *thread_id == current_thread_id
        {
            return ForumLinkTarget::JumpToPost(*pid);
        }
        return ForumLinkTarget::Route(route);
    }
    ForumLinkTarget::ExternalUrl(abs_url.to_string())
}

fn extract_media_embed(el: ElementRef<'_>) -> Option<PostEmbed> {
    let provider = el
        .value()
        .attr("data-s9e-mediaembed")
        .map(str::to_string)
        .or_else(|| {
            let src = el.value().attr("src")?;
            if src.contains("youtube.com") || src.contains("youtu.be") {
                Some("YouTube".to_string())
            } else if src.contains("soundcloud.com") {
                Some("SoundCloud".to_string())
            } else if src.contains("bandcamp.com") {
                Some("Bandcamp".to_string())
            } else if src.contains("vimeo.com") {
                Some("Vimeo".to_string())
            } else if src.contains("spotify.com") {
                Some("Spotify".to_string())
            } else {
                None
            }
        })?;
    let url = el
        .value()
        .attr("src")
        .or_else(|| {
            SEL_IFRAME
                .as_ref()
                .and_then(|s| el.select(s).next())
                .and_then(|f| f.value().attr("src"))
        })
        .map(str::to_string)?;
    let label = format!("Media: {provider}");
    Some(PostEmbed {
        provider,
        url,
        label,
    })
}

fn is_likely_image_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let path = lower.split('?').next().unwrap_or(&lower);
    path.ends_with(".jpg")
        || path.ends_with(".jpeg")
        || path.ends_with(".png")
        || path.ends_with(".gif")
        || path.ends_with(".webp")
        || path.contains("/attachments/")
}

fn is_image_attachment_url(url: &str, a: ElementRef<'_>) -> bool {
    if is_likely_image_url(url) {
        return true;
    }
    sel("img").is_some_and(|s| a.select(&s).next().is_some())
}

fn filename_from_url(url: &str) -> String {
    url.split('?')
        .next()
        .unwrap_or(url)
        .rsplit('/')
        .find(|s| !s.is_empty())
        .unwrap_or("attachment")
        .to_string()
}

fn normalize_inline_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

fn trim_trailing_newlines(spans: &mut Vec<RichTextSpan<ForumLinkTarget>>) {
    while let Some(last) = spans.last_mut() {
        if last.link.is_none() && last.text.trim().is_empty() {
            spans.pop();
        } else {
            break;
        }
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}

/// Parses a XenForo 2.x `member_view` page into [`ForumMemberProfile`].
pub fn parse_member_page(
    site: &ForumSite,
    html: &str,
    member_id: u64,
    slug: &str,
    now_unix: u64,
) -> ForumMemberProfile {
    let doc = Html::parse_document(html);
    let username = sel(".memberHeader-name .username, .memberHeader-name")
        .and_then(|s| doc.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            if slug.is_empty() {
                format!("Member #{member_id}")
            } else {
                slug.to_string()
            }
        });
    let title = sel(".memberHeader-blurb .userTitle")
        .and_then(|s| doc.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty());

    let mut message_count = None;
    let mut reaction_score = None;
    if let Some(pairs_s) = sel(".memberHeader-stats dl.pairs") {
        let dt_s = sel("dt");
        let dd_s = sel("dd");
        for dl in doc.select(&pairs_s) {
            let lbl = dt_s
                .as_ref()
                .and_then(|s| dl.select(s).next())
                .map(text_of)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let val = dd_s
                .as_ref()
                .and_then(|s| dl.select(s).next())
                .map(text_of)
                .and_then(|v| parse_compact_count(&v));
            if lbl.contains("message") || lbl.contains("post") {
                message_count = val;
            } else if lbl.contains("reaction") || lbl.contains("like") {
                reaction_score = val;
            }
        }
    }

    let joined_text = sel(".memberHeader-blurb time, .memberHeader-blurb dd time")
        .and_then(|s| doc.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty());
    let about_text = sel(".memberProfileBanner + .block .bbWrapper, .block-body .bbWrapper")
        .and_then(|s| doc.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty());
    let restricted_notice = sel(".blockMessage--error, .blockMessage--important")
        .and_then(|s| doc.select(&s).next())
        .map(text_of)
        .filter(|t| !t.is_empty());

    ForumMemberProfile {
        site_id: site.site_id.clone(),
        member_id,
        username,
        title,
        joined_text,
        message_count,
        reaction_score,
        about_text,
        restricted_notice,
        fetched_at_unix: now_unix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::site::ForumSiteRegistry;

    #[test]
    fn parses_xenforo2_site_index_listing_and_thread_with_quotes_and_media() {
        let reg = ForumSiteRegistry::default();
        let site = reg.by_id("vi-control").expect("vi-control preset");

        let index_html = r#"
        <!DOCTYPE html>
        <html id="XF" data-xf="2.3" data-template="forum_list" data-cookie-prefix="xf_">
          <head><title>VI-CONTROL</title></head>
          <body>
            <div class="block block--category">
              <h2 class="block-header"><a href="/community/#general.1">General</a></h2>
              <div class="block-body">
                <div class="node node--forum">
                  <h3 class="node-title"><a href="/community/forums/sample-talk.32/">Sample Talk</a></h3>
                  <div class="node-description">Virtual instruments discussion</div>
                  <div class="node-stats">
                    <dl class="pairs"><dt>Threads</dt><dd>12.5K</dd></dl>
                    <dl class="pairs"><dt>Messages</dt><dd>250K</dd></dl>
                  </div>
                </div>
              </div>
            </div>
          </body>
        </html>"#;

        assert!(detect_xenforo2(index_html).is_some());
        let idx = parse_site_index(site, index_html, 1700000000);
        assert_eq!(idx.categories.len(), 1);
        assert_eq!(idx.categories[0].subforums[0].id, Some(32));
        assert_eq!(idx.categories[0].subforums[0].thread_count, Some(12500));

        let thread_html = r##"
        <!DOCTYPE html>
        <html id="XF" data-xf="2.3" data-template="thread_view">
          <body>
            <ul class="p-breadcrumbs">
              <li><a href="/community/forums/sample-talk.32/">Sample Talk</a></li>
            </ul>
            <h1 class="p-title-value"><span class="label">Review</span>Vienna Performer</h1>
            <nav class="pageNav">
              <li class="pageNav-page"><a href="?page=1">1</a></li>
              <li class="pageNav-page"><a href="?page=12">12</a></li>
            </nav>
            <article class="message" data-content="post-5001" data-author="Alice">
              <header class="message-attribution">
                <div class="message-attribution-main"><time data-time="1700000100"></time></div>
                <ul class="message-attribution-opposite"><li><a href="#post-5001">#1</a></li></ul>
              </header>
              <div class="message-body"><div class="bbWrapper">
                First post with <b>bold</b> and <img src="/community/attachments/demo.png" alt="demo.png" />
                <iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ"></iframe>
              </div></div>
            </article>
            <article class="message" data-content="post-5002" data-author="Bob">
              <header class="message-attribution">
                <div class="message-attribution-main"><time data-time="1700000200"></time></div>
                <ul class="message-attribution-opposite"><li><a href="#post-5002">#2</a></li></ul>
              </header>
              <div class="message-body"><div class="bbWrapper">
                <blockquote class="bbCodeBlock bbCodeBlock--quote" data-quote="Alice" data-source="post:5001">
                  <div class="bbCodeBlock-expandContent">First post</div>
                </blockquote>
                Great review!
              </div></div>
            </article>
          </body>
        </html>"##;

        let tp = parse_thread_page(site, thread_html, 177502, "vienna-performer", 1, 1700000300);
        assert_eq!(tp.title, "Vienna Performer");
        assert_eq!(tp.prefix.as_deref(), Some("Review"));
        assert_eq!(tp.total_pages, 12);
        assert_eq!(tp.posts.len(), 2);
        assert!(tp.posts[0].is_op);
        assert_eq!(tp.posts[0].media.len(), 1);
        assert_eq!(tp.posts[0].embeds.len(), 1);
        assert_eq!(tp.posts[1].quotes.len(), 1);
        assert_eq!(tp.posts[1].quotes[0].source_post_id, Some(5001));
    }
}
