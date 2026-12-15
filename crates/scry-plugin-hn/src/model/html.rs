//! Hacker News HTML parser into [`scry_core::RichTextSpan`] and plain text.
//!
//! Hacker News comments and text posts use a minimal HTML subset:
//! - `<p>` paragraph breaks
//! - `<i>...</i>` / `<em>...</em>` italic emphasis
//! - `<code>...</code>` and `<pre><code>...</code></pre>` monospace code
//! - `<a href="..." ...>...</a>` hyperlinks
//! - HTML entities (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&#x27;`, `&#x2F;`, numeric `&#...;`)
//! - Lines starting with `>` (quote lines) rendered with `RichTextStyle::Quote`.

use scry_core::{RichTextSpan, RichTextStyle};

/// Interactive link target embedded inside Hacker News [`RichTextSpan`]s.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HnLinkTarget {
    /// Open an HN discussion item in Scry (`https://news.ycombinator.com/item?id=<id>`).
    Item(u64),
    /// Open an HN user profile in Scry (`https://news.ycombinator.com/user?id=<handle>`).
    User(String),
    /// Jump to an in-thread comment by numeric ID (`^ parent` / `^^ root`).
    JumpToComment(u64),
    /// Toggle inline nested replies for a comment path in `Flat` mode (`N replies` pill).
    ToggleFlatReplies(Vec<u64>),
    /// Open an external or cross-plugin URL (Scry-routed first, else external browser).
    ExternalUrl(String),
}

/// Decodes common named and numeric HTML entities used by Hacker News.
pub fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx + 1..];
        if let Some(semi_idx) = after_amp.find(';').filter(|&i| i <= 12) {
            let entity = &after_amp[..semi_idx];
            if let Some(decoded) = decode_single_entity(entity) {
                out.push_str(&decoded);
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

fn decode_single_entity(entity: &str) -> Option<String> {
    match entity {
        "amp" => Some("&".to_string()),
        "lt" => Some("<".to_string()),
        "gt" => Some(">".to_string()),
        "quot" => Some("\"".to_string()),
        "apos" => Some("'".to_string()),
        "nbsp" => Some(" ".to_string()),
        "mdash" => Some("\u{2014}".to_string()),
        "ndash" => Some("\u{2013}".to_string()),
        "hellip" => Some("\u{2026}".to_string()),
        s if s.starts_with("#x") || s.starts_with("#X") => {
            let cp = u32::from_str_radix(&s[2..], 16).ok()?;
            char::from_u32(cp).map(|c| c.to_string())
        }
        s if s.starts_with('#') => {
            let cp = s[1..].parse::<u32>().ok()?;
            char::from_u32(cp).map(|c| c.to_string())
        }
        _ => None,
    }
}

/// Parses Hacker News HTML into [`RichTextSpan<HnLinkTarget>`] spans.
pub fn parse_hn_html(raw_html: &str) -> Vec<RichTextSpan<HnLinkTarget>> {
    let mut spans: Vec<RichTextSpan<HnLinkTarget>> = Vec::new();
    let mut in_italic = false;
    let mut in_pre = false;
    let mut in_code = false;
    let mut current_href: Option<String> = None;
    let mut at_line_start = true;
    let mut current_line_is_quote = false;

    let bytes = raw_html.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(close_rel) = raw_html[i + 1..].find('>') {
                let tag_raw = &raw_html[i + 1..i + 1 + close_rel];
                let tag_trimmed = tag_raw.trim();
                let tag_lower = tag_trimmed.to_ascii_lowercase();

                if tag_lower == "p" || tag_lower.starts_with("p ") {
                    if !spans.is_empty() {
                        push_plain_newline(&mut spans, "\n\n");
                    }
                    at_line_start = true;
                    current_line_is_quote = false;
                } else if tag_lower == "/p" {
                    // Paragraph boundary handled by next `<p>`
                } else if tag_lower == "br" || tag_lower == "br/" || tag_lower == "br /" {
                    push_plain_newline(&mut spans, "\n");
                    at_line_start = true;
                    current_line_is_quote = false;
                } else if tag_lower == "i" || tag_lower == "em" {
                    in_italic = true;
                } else if tag_lower == "/i" || tag_lower == "/em" {
                    in_italic = false;
                } else if tag_lower == "pre" {
                    if !spans.is_empty() && !at_line_start {
                        push_plain_newline(&mut spans, "\n");
                    }
                    in_pre = true;
                    at_line_start = true;
                    current_line_is_quote = false;
                } else if tag_lower == "/pre" {
                    in_pre = false;
                    push_plain_newline(&mut spans, "\n");
                    at_line_start = true;
                    current_line_is_quote = false;
                } else if tag_lower == "code" {
                    in_code = true;
                } else if tag_lower == "/code" {
                    in_code = false;
                } else if tag_lower.starts_with("a ") || tag_lower == "a" {
                    current_href = extract_href_attr(tag_trimmed).map(|u| decode_html_entities(&u));
                } else if tag_lower == "/a" {
                    current_href = None;
                }

                i = i + 1 + close_rel + 1;
                continue;
            }
            // Unclosed `<` without a matching `>`: emit literal `<` and advance to prevent infinite loop.
            spans.push(RichTextSpan::plain("<"));
            at_line_start = false;
            i += 1;
            continue;
        }

        // Collect text chunk until next `<`
        let next_tag = raw_html[i..].find('<').map_or(bytes.len(), |rel| i + rel);
        let text_slice = &raw_html[i..next_tag];
        i = next_tag;

        let decoded = decode_html_entities(text_slice);
        if decoded.is_empty() {
            continue;
        }

        if let Some(ref href) = current_href {
            let link_target = classify_hn_href(href);
            let label = if decoded.trim().is_empty() {
                href.clone()
            } else {
                decoded.clone()
            };
            let mut span = RichTextSpan::link(label, link_target);
            if in_italic {
                span.underline = true;
            }
            spans.push(span);
            at_line_start = decoded.ends_with('\n');
            if at_line_start {
                current_line_is_quote = false;
            }
            continue;
        }

        if in_pre || in_code {
            let style = if in_pre {
                RichTextStyle::BlockCode
            } else {
                RichTextStyle::InlineCode
            };
            spans.push(RichTextSpan::styled(decoded.clone(), style));
            at_line_start = decoded.ends_with('\n');
            if at_line_start {
                current_line_is_quote = false;
            }
            continue;
        }

        // Split by newline to detect `>`-prefixed quote lines cleanly.
        let parts: Vec<&str> = decoded.split('\n').collect();
        for (part_idx, part) in parts.iter().enumerate() {
            if part_idx > 0 {
                push_plain_newline(&mut spans, "\n");
                at_line_start = true;
                current_line_is_quote = false;
            }
            if part.is_empty() {
                continue;
            }
            if at_line_start && part.trim_start().starts_with('>') {
                current_line_is_quote = true;
            }
            let style = if current_line_is_quote {
                RichTextStyle::Quote
            } else if in_italic {
                RichTextStyle::Muted
            } else {
                RichTextStyle::Plain
            };
            let span = RichTextSpan::styled((*part).to_string(), style);
            spans.push(span);
            at_line_start = false;
        }
    }

    // Trim trailing whitespace-only newline spans.
    while spans
        .last()
        .is_some_and(|s| s.link.is_none() && s.text.chars().all(|c| c == '\n' || c == ' '))
    {
        spans.pop();
    }
    spans
}

fn push_plain_newline(spans: &mut Vec<RichTextSpan<HnLinkTarget>>, nl: &str) {
    if let Some(last) = spans.last_mut()
        && last.link.is_none()
        && last.style == RichTextStyle::Plain
    {
        if !last.text.ends_with("\n\n") {
            last.text.push_str(nl);
        }
        return;
    }
    spans.push(RichTextSpan::plain(nl));
}

fn extract_href_attr(tag_body: &str) -> Option<String> {
    let lower = tag_body.to_ascii_lowercase();
    let idx = lower.find("href=")?;
    let rest = &tag_body[idx + 5..].trim_start();
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        Some(quoted[..end].to_string())
    } else if let Some(quoted) = rest.strip_prefix('\'') {
        let end = quoted.find('\'')?;
        Some(quoted[..end].to_string())
    } else {
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '>')
            .unwrap_or(rest.len());
        Some(rest[..end].to_string())
    }
}

fn classify_hn_href(href: &str) -> HnLinkTarget {
    if let Some(route) = super::route::HnRoute::parse(href) {
        match route {
            super::route::HnRoute::Item { id } => return HnLinkTarget::Item(id),
            super::route::HnRoute::User { handle } => return HnLinkTarget::User(handle),
            _ => {}
        }
    }
    HnLinkTarget::ExternalUrl(href.to_string())
}

/// Converts HN HTML into clean plain text (for search indexing, Markdown export, and snippets).
pub fn hn_html_to_plain_text(raw_html: &str) -> String {
    let spans = parse_hn_html(raw_html);
    let mut out = String::new();
    for span in spans {
        out.push_str(&span.text);
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hn_paragraphs_links_code_italics_and_quotes() {
        let html = "First &amp; second.<p>&gt; quoted line<p>See <a href=\"https://news.ycombinator.com/item?id=12345\" rel=\"nofollow\">HN thread</a> and <pre><code>fn main() {}</code></pre> <i>note</i>";
        let spans = parse_hn_html(html);
        assert!(spans.iter().any(|s| s.text.contains("First & second.")));
        assert!(
            spans
                .iter()
                .any(|s| s.style == RichTextStyle::Quote && s.text.contains("> quoted line"))
        );
        assert!(spans.iter().any(|s| {
            s.link == Some(HnLinkTarget::Item(12345)) && s.text == "HN thread"
        }));
        assert!(
            spans
                .iter()
                .any(|s| s.style == RichTextStyle::BlockCode && s.text.contains("fn main() {}"))
        );
        assert!(
            spans
                .iter()
                .any(|s| s.style == RichTextStyle::Muted && s.text == "note")
        );
    }

    #[test]
    fn unclosed_angle_bracket_never_loops() {
        let spans = parse_hn_html("a < b and c < d");
        let combined: String = spans.into_iter().map(|s| s.text).collect();
        assert_eq!(combined, "a < b and c < d");
    }
}
