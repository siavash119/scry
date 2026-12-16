//! OPML 1.0 / 2.0 parser and serializer backed by `quick-xml`.

use std::collections::BTreeMap;

use quick_xml::events::Event;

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
    quick_xml::escape::escape(input).into_owned()
}

/// Unescapes standard XML named entities and numeric character references (`&#NNN;`, `&#xHHH;`).
pub fn unescape_xml(input: &str) -> String {
    quick_xml::escape::unescape(input)
        .map(std::borrow::Cow::into_owned)
        .unwrap_or_else(|_| input.to_string())
}

fn read_outline_attrs(e: &quick_xml::events::BytesStart<'_>) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    for attr in e.attributes().flatten() {
        let key = String::from_utf8_lossy(attr.key.as_ref()).to_ascii_lowercase();
        let raw = String::from_utf8_lossy(&attr.value);
        let val = unescape_xml(&raw);
        attrs.push((key, val));
    }
    attrs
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
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().check_end_names = false;

    let mut push_outline = |attrs: &[(String, String)], is_empty: bool, stack: &mut Vec<Option<String>>| {
        let xml_url = find_attr(attrs, "xmlurl").map(str::to_string);
        let html_url = find_attr(attrs, "htmlurl").map(str::to_string);
        let title_or_text = find_attr(attrs, "title")
            .or_else(|| find_attr(attrs, "text"))
            .map(str::to_string);

        if let Some(xml_url) = xml_url {
            let current_category = stack
                .iter()
                .rev()
                .find_map(|c| c.clone())
                .or_else(|| find_attr(attrs, "category").map(str::to_string));
            let title = title_or_text.unwrap_or_else(|| xml_url.clone());
            out.push(OpmlOutline {
                title,
                xml_url,
                html_url,
                category: current_category,
            });
            if !is_empty {
                stack.push(None);
            }
        } else if !is_empty {
            stack.push(title_or_text);
        }
    };

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if e.name().as_ref().eq_ignore_ascii_case(b"outline") {
                    let attrs = read_outline_attrs(&e);
                    push_outline(&attrs, false, &mut category_stack);
                }
            }
            Ok(Event::Empty(e)) => {
                if e.name().as_ref().eq_ignore_ascii_case(b"outline") {
                    let attrs = read_outline_attrs(&e);
                    push_outline(&attrs, true, &mut category_stack);
                }
            }
            Ok(Event::End(e)) => {
                if e.name().as_ref().eq_ignore_ascii_case(b"outline") {
                    category_stack.pop();
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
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
