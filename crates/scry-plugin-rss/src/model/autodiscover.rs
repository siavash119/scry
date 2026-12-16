//! HTML `<link rel="alternate">` RSS / Atom / JSON Feed autodiscovery via `scraper`.

use std::collections::HashSet;

const FEED_MIME_TYPES: &[&str] = &[
    "application/rss+xml",
    "application/atom+xml",
    "application/feed+json",
    "application/json",
    "text/xml",
    "application/xml",
];

fn is_alternate_rel(rel: &str) -> bool {
    rel.split_whitespace()
        .any(|tok| tok.eq_ignore_ascii_case("alternate"))
}

fn is_feed_mime_type(mime: &str) -> bool {
    let base = mime.split(';').next().unwrap_or("").trim();
    FEED_MIME_TYPES
        .iter()
        .any(|cand| base.eq_ignore_ascii_case(cand))
}

/// Scans an HTML document for `<link rel="alternate" type="application/rss+xml|application/atom+xml|application/feed+json" href="...">`
/// tags and resolves relative `href`s against `base_url` via [`url::Url::join`].
pub fn discover_feed_urls(base_url: &str, html: &str) -> Vec<String> {
    let base = url::Url::parse(base_url).ok();
    let doc = scraper::Html::parse_document(html);
    let Ok(sel) = scraper::Selector::parse("link[rel][href]") else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for el in doc.select(&sel) {
        let rel = el.value().attr("rel").unwrap_or("");
        let mime = el.value().attr("type").unwrap_or("");
        let href = el.value().attr("href").map(str::trim).unwrap_or("");
        if !is_alternate_rel(rel) || !is_feed_mime_type(mime) || href.is_empty() {
            continue;
        }
        let resolved = if let Some(ref b) = base {
            b.join(href).ok().map(|u| u.to_string())
        } else if href.starts_with("http://") || href.starts_with("https://") {
            Some(href.to_string())
        } else {
            None
        };
        if let Some(url) = resolved
            && (url.starts_with("http://") || url.starts_with("https://"))
            && seen.insert(url.clone())
        {
            out.push(url);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_discover_feed_urls_rss_atom_json_and_relative() {
        let html = r#"<!doctype html>
<html>
  <head>
    <link rel="stylesheet" href="/style.css">
    <link rel="alternate" type="application/rss+xml" title="RSS" href="/feed.xml">
    <link rel="alternate" type="application/atom+xml; charset=utf-8" href="blog/atom.xml" />
    <link REL='alternate' TYPE='application/feed+json' HREF='https://cdn.example.com/feed.json'>
    <link rel="alternate" type="application/rss+xml" href="/feed.xml">
    <link rel="alternate" type="text/html" href="/mobile">
  </head>
  <body>Hello</body>
</html>"#;

        let urls = discover_feed_urls("https://example.com/articles/post-1", html);
        assert_eq!(
            urls,
            vec![
                "https://example.com/feed.xml".to_string(),
                "https://example.com/articles/blog/atom.xml".to_string(),
                "https://cdn.example.com/feed.json".to_string(),
            ]
        );
    }

    #[test]
    fn test_discover_feed_urls_ignores_comments_and_non_alternate() {
        let html = r#"
        <!-- <link rel="alternate" type="application/rss+xml" href="/commented.xml"> -->
        <link rel="canonical" type="application/rss+xml" href="/not-alt.xml">
        <link rel="alternate" type="application/atom+xml" href="/real.atom">
        "#;
        let urls = discover_feed_urls("https://site.test/", html);
        assert_eq!(urls, vec!["https://site.test/real.atom".to_string()]);
    }
}
