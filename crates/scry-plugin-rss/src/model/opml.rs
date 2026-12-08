//! Pure-Rust OPML 1.0 / 2.0 parser and serializer with XML escaping/unescaping.

use std::collections::BTreeMap;

use crate::model::FeedSubscription;

/// Single feed outline parsed from an OPML 1.0/2.0 document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpmlOutline {
    pub title: String,
    pub xml_url: String,
    pub html_url: Option<String>,
    pub category: Option<String>,
}

/// Escapes XML special characters for safe attribute/text emission.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Unescapes standard XML named entities and numeric character references (`&#NNN;`, `&#xHHH;`).
pub fn unescape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx + 1..];
        if let Some(semi_idx) = after_amp.find(';') {
            let entity = &after_amp[..semi_idx];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => entity[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after_amp[semi_idx + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after_amp;
    }
    out.push_str(rest);
    out
}

/// Parses XML attributes from inside an opening tag body (after the tag name).
fn parse_xml_attributes(attrs_raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = attrs_raw.as_bytes();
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
        if i == name_start || !attrs_raw.is_char_boundary(name_start) || !attrs_raw.is_char_boundary(i)
        {
            i = i.saturating_add(1);
            continue;
        }
        let name = attrs_raw[name_start..i].to_ascii_lowercase();

        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len || bytes[i] != b'=' {
            continue;
        }
        i += 1; // skip '='
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }

        let value = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let val_start = i;
            while i < len && bytes[i] != quote {
                i += 1;
            }
            let val_end = i;
            if i < len && bytes[i] == quote {
                i += 1;
            }
            if attrs_raw.is_char_boundary(val_start) && attrs_raw.is_char_boundary(val_end) {
                unescape_xml(&attrs_raw[val_start..val_end])
            } else {
                String::new()
            }
        } else {
            let val_start = i;
            while i < len
                && !bytes[i].is_ascii_whitespace()
                && bytes[i] != b'/'
                && bytes[i] != b'>'
            {
                i += 1;
            }
            if attrs_raw.is_char_boundary(val_start) && attrs_raw.is_char_boundary(i) {
                unescape_xml(&attrs_raw[val_start..i])
            } else {
                String::new()
            }
        };

        out.push((name, value));
    }

    out
}

fn find_attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty())
}

/// Parses an OPML 1.0 or 2.0 XML document into a flat list of [`OpmlOutline`] feeds,
/// preserving enclosing `<outline text="Category">` folder names as `category`.
pub fn parse_opml(xml: &str) -> Vec<OpmlOutline> {
    let mut out = Vec::new();
    let mut category_stack: Vec<Option<String>> = Vec::new();
    let bytes = xml.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Find next '<'
        let Some(rel_lt) = xml[i..].find('<') else {
            break;
        };
        i += rel_lt;

        // Skip XML comments `<!-- ... -->`
        if xml[i..].starts_with("<!--") {
            if let Some(end) = xml[i + 4..].find("-->") {
                i += 4 + end + 3;
            } else {
                break;
            }
            continue;
        }
        // Skip CDATA `<![CDATA[ ... ]]>`
        if xml[i..].starts_with("<![CDATA[") {
            if let Some(end) = xml[i + 9..].find("]]>") {
                i += 9 + end + 3;
            } else {
                break;
            }
            continue;
        }

        // Find matching '>' outside quotes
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

        if !xml.is_char_boundary(tag_start) || !xml.is_char_boundary(tag_end) {
            continue;
        }
        let tag_body = xml[tag_start..tag_end].trim();
        if tag_body.is_empty() || tag_body.starts_with('?') || tag_body.starts_with('!') {
            continue;
        }

        if let Some(closing) = tag_body.strip_prefix('/') {
            let tag_name = closing
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if tag_name == "outline" {
                category_stack.pop();
            }
            continue;
        }

        let self_closing = tag_body.ends_with('/');
        let inner = tag_body.strip_suffix('/').unwrap_or(tag_body).trim();
        let mut split_idx = inner.len();
        for (idx, ch) in inner.char_indices() {
            if ch.is_whitespace() {
                split_idx = idx;
                break;
            }
        }
        let tag_name = inner[..split_idx].to_ascii_lowercase();
        if tag_name != "outline" {
            continue;
        }

        let attrs_str = if split_idx < inner.len() {
            &inner[split_idx..]
        } else {
            ""
        };
        let attrs = parse_xml_attributes(attrs_str);
        let xml_url = find_attr(&attrs, "xmlurl").map(str::to_string);
        let html_url = find_attr(&attrs, "htmlurl").map(str::to_string);
        let title_or_text = find_attr(&attrs, "title")
            .or_else(|| find_attr(&attrs, "text"))
            .map(str::to_string);

        if let Some(xml_url) = xml_url {
            let current_category = category_stack
                .iter()
                .rev()
                .find_map(|c| c.clone())
                .or_else(|| find_attr(&attrs, "category").map(str::to_string));
            let title = title_or_text.unwrap_or_else(|| xml_url.clone());
            out.push(OpmlOutline {
                title,
                xml_url,
                html_url,
                category: current_category,
            });
            if !self_closing {
                category_stack.push(None);
            }
        } else if !self_closing {
            category_stack.push(title_or_text);
        }
    }

    out
}

/// Serializes a slice of [`FeedSubscription`]s into a valid OPML 2.0 XML document.
pub fn export_opml(subscriptions: &[FeedSubscription]) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<opml version=\"2.0\">\n");
    out.push_str("  <head>\n");
    out.push_str("    <title>scry RSS Subscriptions</title>\n");
    out.push_str("  </head>\n");
    out.push_str("  <body>\n");

    let mut uncategorized: Vec<&FeedSubscription> = Vec::new();
    let mut by_category: BTreeMap<&str, Vec<&FeedSubscription>> = BTreeMap::new();

    for sub in subscriptions {
        if let Some(cat) = sub.category.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            by_category.entry(cat).or_default().push(sub);
        } else {
            uncategorized.push(sub);
        }
    }

    for sub in uncategorized {
        write_outline_line(&mut out, "    ", sub);
    }

    for (cat, subs) in by_category {
        let escaped_cat = escape_xml(cat);
        out.push_str(&format!(
            "    <outline text=\"{escaped_cat}\" title=\"{escaped_cat}\">\n"
        ));
        for sub in subs {
            write_outline_line(&mut out, "      ", sub);
        }
        out.push_str("    </outline>\n");
    }

    out.push_str("  </body>\n");
    out.push_str("</opml>\n");
    out
}

fn write_outline_line(out: &mut String, indent: &str, sub: &FeedSubscription) {
    let title = if sub.title.trim().is_empty() {
        sub.feed_url.as_str()
    } else {
        sub.title.as_str()
    };
    let esc_title = escape_xml(title);
    let esc_xml = escape_xml(&sub.feed_url);
    out.push_str(&format!(
        "{indent}<outline type=\"rss\" text=\"{esc_title}\" title=\"{esc_title}\" xmlUrl=\"{esc_xml}\""
    ));
    if let Some(html) = sub.site_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str(&format!(" htmlUrl=\"{}\"", escape_xml(html)));
    }
    out.push_str(" />\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_opml_nested_categories_and_entities() {
        let opml = r#"<?xml version="1.0" encoding="UTF-8"?>
<opml version="2.0">
  <head><title>Feeds</title></head>
  <body>
    <!-- comment should be ignored -->
    <outline text="Tech &amp; Rust" title="Tech &amp; Rust">
      <outline type="rss" text="Rust Blog" title="Rust &quot;Official&quot; Blog" xmlUrl="https://blog.rust-lang.org/feed.xml" htmlUrl="https://blog.rust-lang.org/"/>
      <outline type="rss" text="This Week in Rust" xmlUrl='https://this-week-in-rust.org/rss.xml'></outline>
    </outline>
    <outline type="rss" text="Standalone" xmlUrl="https://example.com/rss.xml" />
  </body>
</opml>"#;

        let outlines = parse_opml(opml);
        assert_eq!(outlines.len(), 3);

        assert_eq!(outlines[0].title, "Rust \"Official\" Blog");
        assert_eq!(outlines[0].xml_url, "https://blog.rust-lang.org/feed.xml");
        assert_eq!(
            outlines[0].html_url.as_deref(),
            Some("https://blog.rust-lang.org/")
        );
        assert_eq!(outlines[0].category.as_deref(), Some("Tech & Rust"));

        assert_eq!(outlines[1].title, "This Week in Rust");
        assert_eq!(
            outlines[1].xml_url,
            "https://this-week-in-rust.org/rss.xml"
        );
        assert_eq!(outlines[1].category.as_deref(), Some("Tech & Rust"));

        assert_eq!(outlines[2].title, "Standalone");
        assert_eq!(outlines[2].xml_url, "https://example.com/rss.xml");
        assert_eq!(outlines[2].category, None);
    }

    #[test]
    fn test_export_and_parse_opml_round_trip() {
        let subs = vec![
            FeedSubscription {
                feed_url: "https://blog.rust-lang.org/feed.xml?a=1&b=2".to_string(),
                title: "Rust <Blog> & News".to_string(),
                site_url: Some("https://blog.rust-lang.org/".to_string()),
                category: Some("Programming".to_string()),
                last_fetched_ts: None,
                etag: None,
                last_modified: None,
            },
            FeedSubscription {
                feed_url: "https://example.com/feed".to_string(),
                title: "General Feed".to_string(),
                site_url: None,
                category: None,
                last_fetched_ts: None,
                etag: None,
                last_modified: None,
            },
        ];

        let xml = export_opml(&subs);
        assert!(xml.contains("<opml version=\"2.0\">"));
        assert!(xml.contains("Rust &lt;Blog&gt; &amp; News"));

        let parsed = parse_opml(&xml);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].xml_url, "https://example.com/feed");
        assert_eq!(parsed[0].category, None);
        assert_eq!(
            parsed[1].xml_url,
            "https://blog.rust-lang.org/feed.xml?a=1&b=2"
        );
        assert_eq!(parsed[1].title, "Rust <Blog> & News");
        assert_eq!(parsed[1].category.as_deref(), Some("Programming"));
    }

    #[test]
    fn test_unescape_numeric_xml_entities() {
        assert_eq!(unescape_xml("A &#38; B &#x26; C"), "A & B & C");
    }
}
