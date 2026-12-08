//! Pure-Rust HTML `<link rel="alternate">` RSS / Atom / JSON Feed autodiscovery.

use std::collections::HashSet;

use crate::model::opml::unescape_xml;

const FEED_MIME_TYPES: &[&str] = &[
    "application/rss+xml",
    "application/atom+xml",
    "application/feed+json",
    "application/json",
    "text/xml",
    "application/xml",
];

fn parse_html_tag_attrs(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len || bytes[i] == b'/' || bytes[i] == b'>' {
            break;
        }
        let name_start = i;
        while i < len
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
            && bytes[i] != b'>'
        {
            i += 1;
        }
        if i == name_start || !raw.is_char_boundary(name_start) || !raw.is_char_boundary(i) {
            i = i.saturating_add(1);
            continue;
        }
        let name = raw[name_start..i].to_ascii_lowercase();

        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len || bytes[i] != b'=' {
            out.push((name, String::new()));
            continue;
        }
        i += 1;
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        let val = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let start = i;
            while i < len && bytes[i] != quote {
                i += 1;
            }
            let end = i;
            if i < len && bytes[i] == quote {
                i += 1;
            }
            if raw.is_char_boundary(start) && raw.is_char_boundary(end) {
                unescape_xml(&raw[start..end])
            } else {
                String::new()
            }
        } else {
            let start = i;
            while i < len
                && !bytes[i].is_ascii_whitespace()
                && bytes[i] != b'/'
                && bytes[i] != b'>'
            {
                i += 1;
            }
            if raw.is_char_boundary(start) && raw.is_char_boundary(i) {
                unescape_xml(&raw[start..i])
            } else {
                String::new()
            }
        };
        out.push((name, val));
    }

    out
}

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
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let bytes = html.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        let Some(rel_lt) = html[i..].find('<') else {
            break;
        };
        i += rel_lt;

        if html[i..].starts_with("<!--") {
            if let Some(end) = html[i + 4..].find("-->") {
                i += 4 + end + 3;
            } else {
                break;
            }
            continue;
        }

        let tag_start = i + 1;
        let mut j = tag_start;
        let mut in_quote: Option<u8> = None;
        while j < len {
            let b = bytes[j];
            if let Some(q) = in_quote {
                if b == q {
                    in_quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                in_quote = Some(b);
            } else if b == b'>' {
                break;
            }
            j += 1;
        }
        if j >= len {
            break;
        }
        let tag_end = j;
        i = j + 1;

        if !html.is_char_boundary(tag_start) || !html.is_char_boundary(tag_end) {
            continue;
        }
        let body = html[tag_start..tag_end].trim();
        let inner = body.strip_suffix('/').unwrap_or(body).trim();
        let mut split_idx = inner.len();
        for (idx, ch) in inner.char_indices() {
            if ch.is_whitespace() {
                split_idx = idx;
                break;
            }
        }
        let tag_name = &inner[..split_idx];
        if !tag_name.eq_ignore_ascii_case("link") {
            continue;
        }

        let attrs = parse_html_tag_attrs(&inner[split_idx..]);
        let rel = attrs
            .iter()
            .find(|(k, _)| k == "rel")
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        let mime = attrs
            .iter()
            .find(|(k, _)| k == "type")
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        let href = attrs
            .iter()
            .find(|(k, _)| k == "href")
            .map(|(_, v)| v.trim())
            .unwrap_or("");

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
