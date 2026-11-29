use regex::Regex;
use serde::{Deserialize, Serialize};

use super::post::XPost;

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XFilterKind {
    #[default]
    Keyword,
    Regex,
    Hashtag,
    Handle,
}

impl XFilterKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Keyword => "Keyword",
            Self::Regex => "Regex",
            Self::Hashtag => "#Hashtag",
            Self::Handle => "@Handle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XFilterAction {
    #[default]
    Hide,
    CollapseStub,
}

impl XFilterAction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hide => "Hide",
            Self::CollapseStub => "Collapse Stub",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct XFilterRule {
    pub kind: XFilterKind,
    pub pattern: String,
    pub action: XFilterAction,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn contains_ascii_or_unicode_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return false;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        if n.len() > h.len() {
            return false;
        }
        return h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n));
    }
    haystack.to_lowercase().contains(needle_lower)
}

fn is_tag_word_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn text_contains_prefixed_token_ci(text: &str, prefix: char, raw_token: &str) -> bool {
    let token = raw_token.trim().trim_start_matches(prefix);
    if token.is_empty() {
        return false;
    }
    let token_chars: Vec<char> = token.chars().collect();
    let chars: Vec<char> = text.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if ch != prefix {
            continue;
        }
        if idx > 0 && chars.get(idx - 1).is_some_and(|&prev| is_tag_word_char(prev)) {
            continue;
        }
        let start = idx + 1;
        let end = start + token_chars.len();
        if end > chars.len() {
            continue;
        }
        let slice_matches = chars[start..end]
            .iter()
            .zip(token_chars.iter())
            .all(|(&a, &b)| {
                if a.is_ascii() && b.is_ascii() {
                    a.eq_ignore_ascii_case(&b)
                } else {
                    a.to_lowercase().eq(b.to_lowercase())
                }
            });
        if !slice_matches {
            continue;
        }
        if chars.get(end).is_some_and(|&next| is_tag_word_char(next)) {
            continue;
        }
        return true;
    }
    false
}

impl XFilterRule {
    pub fn new(kind: XFilterKind, pattern: impl Into<String>, action: XFilterAction) -> Self {
        Self {
            kind,
            pattern: pattern.into().trim().to_string(),
            action,
            enabled: true,
        }
    }

    pub fn keyword(pattern: impl Into<String>, action: XFilterAction) -> Self {
        Self::new(XFilterKind::Keyword, pattern, action)
    }

    pub fn regex(pattern: impl Into<String>, action: XFilterAction) -> Self {
        Self::new(XFilterKind::Regex, pattern, action)
    }

    pub fn hashtag(pattern: impl Into<String>, action: XFilterAction) -> Self {
        Self::new(XFilterKind::Hashtag, pattern, action)
    }

    pub fn handle(pattern: impl Into<String>, action: XFilterAction) -> Self {
        Self::new(XFilterKind::Handle, pattern, action)
    }

    pub fn validate(&self) -> Result<(), String> {
        let trimmed = self.pattern.trim();
        if trimmed.is_empty() {
            return Err("Filter pattern cannot be empty.".to_string());
        }
        match self.kind {
            XFilterKind::Hashtag => {
                if trimmed.trim_start_matches('#').trim().is_empty() {
                    return Err("Hashtag filter cannot be empty.".to_string());
                }
                Ok(())
            }
            XFilterKind::Handle => {
                if trimmed.trim_start_matches('@').trim().is_empty() {
                    return Err("Handle filter cannot be empty.".to_string());
                }
                Ok(())
            }
            XFilterKind::Regex => Regex::new(trimmed)
                .map(|_| ())
                .map_err(|e| format!("Invalid regular expression: {e}")),
            XFilterKind::Keyword => Ok(()),
        }
    }

    pub fn summary_label(&self) -> String {
        let pat = self.pattern.trim();
        match self.kind {
            XFilterKind::Keyword => format!("Keyword \"{pat}\""),
            XFilterKind::Regex => format!("Regex /{pat}/"),
            XFilterKind::Hashtag => {
                let clean = pat.trim_start_matches('#');
                format!("#{clean}")
            }
            XFilterKind::Handle => {
                let clean = pat.trim_start_matches('@');
                format!("@{clean}")
            }
        }
    }

    pub fn matches_post(&self, post: &XPost) -> bool {
        if !self.enabled {
            return false;
        }
        let pat = self.pattern.trim();
        if pat.is_empty() {
            return false;
        }
        match self.kind {
            XFilterKind::Keyword => {
                let needle = pat.to_lowercase();
                contains_ascii_or_unicode_ci(&post.text, &needle)
                    || contains_ascii_or_unicode_ci(&post.author.name, &needle)
                    || contains_ascii_or_unicode_ci(&post.author.handle, &needle)
                    || post
                        .quoted_post
                        .as_ref()
                        .is_some_and(|qp| {
                            contains_ascii_or_unicode_ci(&qp.text, &needle)
                                || contains_ascii_or_unicode_ci(&qp.author.name, &needle)
                                || contains_ascii_or_unicode_ci(&qp.author.handle, &needle)
                        })
            }
            XFilterKind::Regex => {
                let Ok(re) = Regex::new(pat) else {
                    return false;
                };
                re.is_match(&post.text)
                    || re.is_match(&post.author.name)
                    || re.is_match(&post.author.handle)
                    || post.quoted_post.as_ref().is_some_and(|qp| {
                        re.is_match(&qp.text)
                            || re.is_match(&qp.author.name)
                            || re.is_match(&qp.author.handle)
                    })
            }
            XFilterKind::Hashtag => {
                text_contains_prefixed_token_ci(&post.text, '#', pat)
                    || post
                        .quoted_post
                        .as_ref()
                        .is_some_and(|qp| text_contains_prefixed_token_ci(&qp.text, '#', pat))
            }
            XFilterKind::Handle => {
                let clean = pat.trim_start_matches('@').trim();
                if clean.is_empty() {
                    return false;
                }
                post.author.handle.eq_ignore_ascii_case(clean)
                    || post
                        .reposted_by
                        .as_ref()
                        .is_some_and(|r| r.handle.eq_ignore_ascii_case(clean))
                    || post
                        .in_reply_to_handle
                        .as_ref()
                        .is_some_and(|h| h.trim_start_matches('@').eq_ignore_ascii_case(clean))
                    || post
                        .quoted_post
                        .as_ref()
                        .is_some_and(|qp| qp.author.handle.eq_ignore_ascii_case(clean))
                    || text_contains_prefixed_token_ci(&post.text, '@', clean)
            }
        }
    }
}

pub fn evaluate_filter_rules(
    rules: &[XFilterRule],
    post: &XPost,
) -> Option<(XFilterAction, String)> {
    let mut first_stub: Option<String> = None;
    for rule in rules {
        if !rule.enabled {
            continue;
        }
        if rule.matches_post(post) {
            match rule.action {
                XFilterAction::Hide => return Some((XFilterAction::Hide, rule.summary_label())),
                XFilterAction::CollapseStub => {
                    if first_stub.is_none() {
                        first_stub = Some(rule.summary_label());
                    }
                }
            }
        }
    }
    first_stub.map(|lbl| (XFilterAction::CollapseStub, lbl))
}
