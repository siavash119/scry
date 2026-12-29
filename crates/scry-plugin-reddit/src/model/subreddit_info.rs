//! Subreddit metadata (`/r/<sub>/about.json` + `/r/<sub>/about/rules.json`) models,
//! rich-text link parsing, and declarative `ContextSidebar` `InfoCard` projection.

use scry_core::{
    ContextInfoAccordion, ContextInfoBadge, ContextInfoPanelSpec, ContextInfoSection,
    ContextInfoStat, ContextInfoTone, ContextSidebarBody, ContextSidebarPanelSpec,
    ContextSidebarSlot, IconId, RichTextSpan, RichTextStyle,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Canonical `ContextSidebar` panel ID for Reddit Subreddit Info.
pub const REDDIT_SUBREDDIT_INFO_PANEL_ID: &str = "reddit_subreddit_info";
/// Action ID emitted by the manual refresh icon button on the Subreddit Info card.
pub const REDDIT_SUBREDDIT_INFO_REFRESH_ACTION: &str = "refresh_subreddit_info";

/// Single subreddit rule parsed from `/r/<sub>/about/rules.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditSubredditRule {
    pub short_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub priority: i64,
}

/// Persisted subreddit sidebar metadata combined from `/about.json` and `/about/rules.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditSubredditInfo {
    pub subreddit: String,
    pub display_name_prefixed: String,
    pub title: String,
    #[serde(default)]
    pub public_description: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub subscribers: Option<u64>,
    #[serde(default)]
    pub active_users: Option<u64>,
    #[serde(default)]
    pub created_utc: Option<i64>,
    #[serde(default)]
    pub over18: bool,
    #[serde(default)]
    pub subreddit_type: String,
    #[serde(default)]
    pub rules: Vec<RedditSubredditRule>,
    #[serde(default)]
    pub fetched_at_unix: i64,
}

/// In-memory cache entry for one subreddit's `ContextSidebar` Info panel.
#[derive(Debug, Clone, Default)]
pub struct SubredditInfoCacheEntry {
    pub info: Option<RedditSubredditInfo>,
    pub is_loading: bool,
    pub error: Option<String>,
}

/// Returns `true` when `subreddit` refers to a valid single subreddit that supports `/about.json`
/// (excluding synthetic feeds like `all`, `popular`, `friends`, or multi-subreddits with `+`).
pub fn is_fetchable_subreddit(subreddit: &str) -> bool {
    let trimmed = subreddit.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    !matches!(lower.as_str(), "all" | "popular" | "friends" | "mod" | "random")
}

/// Parses `/r/<sub>/about.json?raw_json=1` into [`RedditSubredditInfo`].
pub fn parse_subreddit_about_json(
    subreddit: &str,
    raw_json: &str,
    fetched_at_unix: i64,
) -> Result<RedditSubredditInfo, String> {
    let root: Value =
        serde_json::from_str(raw_json).map_err(|e| format!("Invalid subreddit about JSON: {e}"))?;
    let data = root.get("data").unwrap_or(&root);
    let display_name = data
        .get("display_name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(subreddit)
        .to_string();
    let display_name_prefixed = data
        .get("display_name_prefixed")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("r/{display_name}"));
    let title = data
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let public_description = data
        .get("public_description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let description = data
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let subscribers = data.get("subscribers").and_then(Value::as_u64);
    let active_users = data
        .get("accounts_active")
        .or_else(|| data.get("active_user_count"))
        .and_then(Value::as_u64);
    let created_utc = data
        .get("created_utc")
        .and_then(|v| v.as_f64().map(|f| f as i64).or_else(|| v.as_i64()));
    let over18 = data
        .get("over18")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let subreddit_type = data
        .get("subreddit_type")
        .and_then(Value::as_str)
        .unwrap_or("public")
        .to_string();

    Ok(RedditSubredditInfo {
        subreddit: display_name,
        display_name_prefixed,
        title,
        public_description,
        description,
        subscribers,
        active_users,
        created_utc,
        over18,
        subreddit_type,
        rules: Vec::new(),
        fetched_at_unix,
    })
}

/// Parses `/r/<sub>/about/rules.json?raw_json=1` into sorted [`RedditSubredditRule`] items.
/// Gracefully returns an empty `Vec` on missing/malformed arrays.
pub fn parse_subreddit_rules_json(raw_json: &str) -> Vec<RedditSubredditRule> {
    let Ok(root) = serde_json::from_str::<Value>(raw_json) else {
        return Vec::new();
    };
    let Some(arr) = root.get("rules").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut rules: Vec<RedditSubredditRule> = arr
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let short_name = item
                .get("short_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?
                .to_string();
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let kind = item
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("all")
                .to_string();
            let priority = item
                .get("priority")
                .and_then(Value::as_i64)
                .unwrap_or(idx as i64);
            Some(RedditSubredditRule {
                short_name,
                description,
                kind,
                priority,
            })
        })
        .collect();
    rules.sort_by_key(|r| r.priority);
    rules
}

/// Formats a large count compactly (`1.4M`, `325.2k`, `842`).
pub fn format_compact_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}k", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

/// Formats a UTC unix timestamp as `YYYY-MM-DD` without external date crate dependencies.
pub fn format_utc_date(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    // Civil-from-days algorithm (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

/// Tokenizes Reddit sidebar Markdown/plain text into [`RichTextSpan<String>`] with clickable
/// `[label](url)`, bare `https://...`, `r/<subname>`, and `u/<username>` links.
pub fn parse_reddit_info_rich_text(raw: &str) -> Vec<RichTextSpan<String>> {
    let mut spans: Vec<RichTextSpan<String>> = Vec::new();
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut plain_start = 0usize;

    let flush_plain = |start: usize, end: usize, spans: &mut Vec<RichTextSpan<String>>| {
        if end > start {
            spans.push(RichTextSpan::plain(&raw[start..end]));
        }
    };

    while i < len {
        // 1. Markdown link: [label](target ["optional title"]) with balanced parentheses in URLs
        if bytes[i] == b'['
            && let Some(close_bracket) = raw[i + 1..].find(']')
        {
            let after_bracket = i + 1 + close_bracket + 1;
            if after_bracket < len && bytes[after_bracket] == b'(' {
                let mut depth = 1usize;
                let mut j = after_bracket + 1;
                let mut close_paren = None;
                while j < len {
                    match bytes[j] {
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                close_paren = Some(j);
                                break;
                            }
                        }
                        b'\n' => break,
                        _ => {}
                    }
                    j += 1;
                }
                if let Some(cp) = close_paren {
                    let label = &raw[i + 1..i + 1 + close_bracket];
                    let raw_target = raw[after_bracket + 1..cp].trim();
                    // Strip optional Markdown link title: `https://example.com "Title"`
                    let target = raw_target
                        .split_once(|c: char| c.is_ascii_whitespace())
                        .map_or(raw_target, |(u, _)| u)
                        .trim_matches(|c| c == '<' || c == '>');
                    if !label.is_empty() && !target.is_empty() {
                        flush_plain(plain_start, i, &mut spans);
                        spans.push(RichTextSpan::link(label, target.to_string()));
                        i = cp + 1;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }

        // 2. Bare URL: https://... or http://...
        if raw[i..].starts_with("https://") || raw[i..].starts_with("http://") {
            let mut end = i;
            while end < len && !bytes[end].is_ascii_whitespace() {
                end += 1;
            }
            while end > i && matches!(bytes[end - 1], b'.' | b',' | b')' | b']' | b';' | b':') {
                end -= 1;
            }
            if end > i + 8 {
                flush_plain(plain_start, i, &mut spans);
                let url = &raw[i..end];
                spans.push(RichTextSpan::link(url, url.to_string()));
                i = end;
                plain_start = i;
                continue;
            }
        }

        // 3. Subreddit or user mention: r/<name>, /r/<name>, u/<name>, /u/<name>
        let prev_ok = i == 0
            || bytes[i - 1].is_ascii_whitespace()
            || matches!(bytes[i - 1], b'(' | b'[' | b',' | b';' | b':');
        if prev_ok {
            let prefix_len = if raw[i..].starts_with("/r/") || raw[i..].starts_with("/u/") {
                Some((3usize, &raw[i + 1..i + 3]))
            } else if raw[i..].starts_with("r/") || raw[i..].starts_with("u/") {
                Some((2usize, &raw[i..i + 2]))
            } else {
                None
            };
            if let Some((plen, kind_prefix)) = prefix_len {
                let mut end = i + plen;
                while end < len
                    && (bytes[end].is_ascii_alphanumeric()
                        || bytes[end] == b'_'
                        || bytes[end] == b'-')
                {
                    end += 1;
                }
                if end > i + plen {
                    flush_plain(plain_start, i, &mut spans);
                    let token = &raw[i..end];
                    let normalized_target = format!("{kind_prefix}{}", &raw[i + plen..end]);
                    spans.push(RichTextSpan::link(token, normalized_target));
                    i = end;
                    plain_start = i;
                    continue;
                }
            }
        }

        // Advance by one UTF-8 char
        let ch_len = raw[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }

    flush_plain(plain_start, len, &mut spans);
    spans
}

/// Projects cached/loading [`SubredditInfoCacheEntry`] into a declarative [`ContextSidebarPanelSpec`].
pub fn build_subreddit_info_panel_spec(
    subreddit: &str,
    entry: Option<&SubredditInfoCacheEntry>,
) -> ContextSidebarPanelSpec {
    let default_title = format!("r/{subreddit}");
    let spec = match entry {
        Some(e) if let Some(ref info) = e.info => {
            let mut stats = Vec::new();
            if let Some(subs) = info.subscribers {
                stats.push(ContextInfoStat {
                    label: "Members".to_string(),
                    value: format_compact_count(subs),
                });
            }
            if let Some(active) = info.active_users {
                stats.push(ContextInfoStat {
                    label: "Online".to_string(),
                    value: format_compact_count(active),
                });
            }
            if let Some(created) = info.created_utc {
                stats.push(ContextInfoStat {
                    label: "Created".to_string(),
                    value: format_utc_date(created),
                });
            }

            let mut sections = Vec::new();
            if !info.public_description.trim().is_empty() {
                sections.push(ContextInfoSection {
                    heading: Some("About".to_string()),
                    spans: parse_reddit_info_rich_text(&info.public_description),
                });
            }
            if !info.description.trim().is_empty()
                && info.description.trim() != info.public_description.trim()
            {
                let truncated: String = info.description.chars().take(2400).collect();
                sections.push(ContextInfoSection {
                    heading: Some("Sidebar".to_string()),
                    spans: parse_reddit_info_rich_text(&truncated),
                });
            }

            let accordions: Vec<ContextInfoAccordion> = info
                .rules
                .iter()
                .enumerate()
                .map(|(idx, rule)| ContextInfoAccordion {
                    id: format!("rule_{idx}"),
                    title: format!("{}. {}", idx + 1, rule.short_name),
                    body: if rule.description.trim().is_empty() {
                        vec![RichTextSpan::styled(
                            "No additional details.",
                            RichTextStyle::Muted,
                        )]
                    } else {
                        parse_reddit_info_rich_text(&rule.description)
                    },
                })
                .collect();

            ContextInfoPanelSpec {
                title: info.display_name_prefixed.clone(),
                subtitle: (!info.title.is_empty()).then(|| info.title.clone()),
                badge: info.over18.then(|| ContextInfoBadge {
                    label: "NSFW".to_string(),
                    tone: ContextInfoTone::Danger,
                }),
                stats,
                sections,
                accordions,
                is_loading: e.is_loading,
                error: e.error.clone(),
                refresh_action_id: Some(REDDIT_SUBREDDIT_INFO_REFRESH_ACTION.to_string()),
            }
        }
        Some(e) => ContextInfoPanelSpec {
            title: default_title,
            is_loading: e.is_loading,
            error: e.error.clone(),
            refresh_action_id: Some(REDDIT_SUBREDDIT_INFO_REFRESH_ACTION.to_string()),
            ..Default::default()
        },
        None => ContextInfoPanelSpec {
            title: default_title,
            is_loading: true,
            refresh_action_id: Some(REDDIT_SUBREDDIT_INFO_REFRESH_ACTION.to_string()),
            ..Default::default()
        },
    };

    ContextSidebarPanelSpec {
        id: REDDIT_SUBREDDIT_INFO_PANEL_ID.to_string(),
        title: "Subreddit".to_string(),
        icon: IconId::Globe,
        slot: ContextSidebarSlot::Content,
        body: ContextSidebarBody::InfoCard(spec),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_about_and_rules_json_and_build_info_card_spec() {
        let about = r#"{
            "kind": "t5",
            "data": {
                "display_name": "rust",
                "display_name_prefixed": "r/rust",
                "title": "The Rust Programming Language",
                "public_description": "See r/learnrust and u/rustbot or [Docs](https://doc.rust-lang.org).",
                "subscribers": 312500,
                "accounts_active": 420,
                "created_utc": 1277424000.0,
                "over18": true,
                "subreddit_type": "public"
            }
        }"#;
        let rules = r#"{
            "rules": [
                {"short_name": "Be respectful", "description": "Follow [CoC](https://rust-lang.org/policies/code-of-conduct)", "kind": "all", "priority": 1},
                {"short_name": "Stay on topic", "description": "Rust topics only.", "kind": "link", "priority": 0}
            ]
        }"#;

        let mut info = parse_subreddit_about_json("rust", about, 1_700_000_000).unwrap();
        info.rules = parse_subreddit_rules_json(rules);
        assert_eq!(info.display_name_prefixed, "r/rust");
        assert_eq!(info.subscribers, Some(312_500));
        assert!(info.over18);
        assert_eq!(info.rules.len(), 2);
        assert_eq!(info.rules[0].short_name, "Stay on topic");

        let entry = SubredditInfoCacheEntry {
            info: Some(info),
            is_loading: false,
            error: None,
        };
        let panel = build_subreddit_info_panel_spec("rust", Some(&entry));
        let ContextSidebarBody::InfoCard(card) = panel.body else {
            panic!("expected InfoCard");
        };
        assert_eq!(card.title, "r/rust");
        assert_eq!(card.badge.as_ref().map(|b| b.label.as_str()), Some("NSFW"));
        assert_eq!(card.stats.len(), 3);
        assert_eq!(card.stats[0].value, "312.5k");
        assert_eq!(card.stats[2].value, "2010-06-25");
        assert_eq!(card.accordions.len(), 2);

        let links: Vec<&str> = card.sections[0]
            .spans
            .iter()
            .filter_map(|s| s.link.as_deref())
            .collect();
        assert_eq!(
            links,
            vec!["r/learnrust", "u/rustbot", "https://doc.rust-lang.org"]
        );
    }

    #[test]
    fn subreddit_validation_and_markdown_balanced_parens_with_title() {
        assert!(is_fetchable_subreddit("rust"));
        assert!(is_fetchable_subreddit("rust_lang-2"));
        assert!(!is_fetchable_subreddit("all"));
        assert!(!is_fetchable_subreddit("popular"));
        assert!(!is_fetchable_subreddit("rust+programming"));
        assert!(!is_fetchable_subreddit("rust?foo=1"));
        assert!(!is_fetchable_subreddit("../secret"));

        let spans = parse_reddit_info_rich_text(
            r#"Read [Wiki](https://en.wikipedia.org/wiki/Rust_(programming_language) "Rust Wiki") now."#,
        );
        let links: Vec<&str> = spans.iter().filter_map(|s| s.link.as_deref()).collect();
        assert_eq!(
            links,
            vec!["https://en.wikipedia.org/wiki/Rust_(programming_language)"]
        );
    }
}
