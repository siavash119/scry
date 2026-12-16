use std::hash::{Hash, Hasher};
use std::sync::OnceLock;

use scry_plugin_sdk::CompiledTextMatcher;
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XFilterRule {
    pub kind: XFilterKind,
    pub pattern: String,
    pub action: XFilterAction,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(skip)]
    compiled: OnceLock<(XFilterKind, String, CompiledTextMatcher)>,
}

impl PartialEq for XFilterRule {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.pattern == other.pattern
            && self.action == other.action
            && self.enabled == other.enabled
    }
}

impl Eq for XFilterRule {}

impl Hash for XFilterRule {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.pattern.hash(state);
        self.action.hash(state);
        self.enabled.hash(state);
    }
}

fn compile_rule_matcher(kind: XFilterKind, trimmed: &str) -> Result<CompiledTextMatcher, String> {
    if trimmed.is_empty() {
        return Err("Filter pattern cannot be empty.".to_string());
    }
    match kind {
        XFilterKind::Hashtag => {
            if trimmed.trim_start_matches('#').trim().is_empty() {
                return Err("Hashtag filter cannot be empty.".to_string());
            }
            Ok(CompiledTextMatcher::hashtag(trimmed))
        }
        XFilterKind::Handle => {
            if trimmed.trim_start_matches('@').trim().is_empty() {
                return Err("Handle filter cannot be empty.".to_string());
            }
            Ok(CompiledTextMatcher::handle(trimmed))
        }
        XFilterKind::Regex => CompiledTextMatcher::try_compile_regex_or_slash(trimmed, false),
        XFilterKind::Keyword => Ok(CompiledTextMatcher::literal_case_insensitive(trimmed)),
    }
}

impl XFilterRule {
    pub fn new(kind: XFilterKind, pattern: impl Into<String>, action: XFilterAction) -> Self {
        let clean = pattern.into().trim().to_string();
        let compiled = OnceLock::new();
        if let Ok(matcher) = compile_rule_matcher(kind, &clean) {
            let _ = compiled.set((kind, clean.clone(), matcher));
        }
        Self {
            kind,
            pattern: clean,
            action,
            enabled: true,
            compiled,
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

    /// Pre-compiles and caches this rule's [`CompiledTextMatcher`] if not already cached.
    pub fn precompile(&self) {
        if !self.enabled {
            return;
        }
        let pat = self.pattern.trim();
        if pat.is_empty() {
            return;
        }
        let _ = self.compiled.get_or_init(|| {
            let matcher = compile_rule_matcher(self.kind, pat)
                .unwrap_or_else(|_| CompiledTextMatcher::empty());
            (self.kind, pat.to_string(), matcher)
        });
    }

    pub fn validate(&self) -> Result<(), String> {
        let trimmed = self.pattern.trim();
        if let Some((cached_kind, cached_pat, cached_matcher)) = self.compiled.get()
            && *cached_kind == self.kind
            && cached_pat == trimmed
            && !cached_matcher.is_empty()
        {
            return Ok(());
        }
        let matcher = compile_rule_matcher(self.kind, trimmed)?;
        let _ = self
            .compiled
            .set((self.kind, trimmed.to_string(), matcher));
        Ok(())
    }

    pub fn summary_label(&self) -> String {
        let pat = self.pattern.trim();
        match self.kind {
            XFilterKind::Keyword => format!("Keyword \"{pat}\""),
            XFilterKind::Regex => {
                if CompiledTextMatcher::parse_slash_regex(pat).is_some() {
                    format!("Regex {pat}")
                } else {
                    format!("Regex /{pat}/")
                }
            }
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

    pub fn to_rule_line(&self) -> String {
        let pat = self.pattern.trim();
        let pattern_repr = match self.kind {
            XFilterKind::Keyword => {
                if pat.starts_with('#')
                    || pat.starts_with('@')
                    || pat.starts_with('/')
                    || pat
                        .get(..8)
                        .is_some_and(|p| p.eq_ignore_ascii_case("keyword:"))
                    || pat
                        .get(..6)
                        .is_some_and(|p| p.eq_ignore_ascii_case("regex:"))
                {
                    format!("keyword:{pat}")
                } else {
                    pat.to_string()
                }
            }
            XFilterKind::Regex => {
                if CompiledTextMatcher::parse_slash_regex(pat).is_some() {
                    pat.to_string()
                } else {
                    let escaped = pat.replace('/', "\\/");
                    format!("/{escaped}/")
                }
            }
            XFilterKind::Hashtag => format!("#{}", pat.trim_start_matches('#')),
            XFilterKind::Handle => format!("@{}", pat.trim_start_matches('@')),
        };
        let action_tok = match self.action {
            XFilterAction::Hide => "hide",
            XFilterAction::CollapseStub => "stub",
        };
        if self.enabled {
            format!("{pattern_repr}; {action_tok}")
        } else {
            format!("# disabled: {pattern_repr}; {action_tok}")
        }
    }

    fn with_matcher<R>(&self, f: impl FnOnce(&CompiledTextMatcher) -> R) -> R {
        let pat = self.pattern.trim();
        let (cached_kind, cached_pat, cached_matcher) = self.compiled.get_or_init(|| {
            let matcher = compile_rule_matcher(self.kind, pat)
                .unwrap_or_else(|_| CompiledTextMatcher::empty());
            (self.kind, pat.to_string(), matcher)
        });
        if *cached_kind == self.kind && cached_pat == pat {
            f(cached_matcher)
        } else {
            let fresh = compile_rule_matcher(self.kind, pat)
                .unwrap_or_else(|_| CompiledTextMatcher::empty());
            f(&fresh)
        }
    }

    pub fn matches_post(&self, post: &XPost) -> bool {
        if !self.enabled || self.pattern.trim().is_empty() {
            return false;
        }
        self.with_matcher(|matcher| {
            if matcher.is_empty() {
                return false;
            }
            match self.kind {
                XFilterKind::Keyword | XFilterKind::Regex => {
                    matcher.is_match(&post.text)
                        || matcher.is_match(&post.author.name)
                        || matcher.is_match(&post.author.handle)
                        || post.quoted_post.as_ref().is_some_and(|qp| {
                            matcher.is_match(&qp.text)
                                || matcher.is_match(&qp.author.name)
                                || matcher.is_match(&qp.author.handle)
                        })
                }
                XFilterKind::Hashtag => {
                    matcher.is_match(&post.text)
                        || post
                            .quoted_post
                            .as_ref()
                            .is_some_and(|qp| matcher.is_match(&qp.text))
                }
                XFilterKind::Handle => {
                    matcher.matches_bare_token(&post.author.handle)
                        || post
                            .reposted_by
                            .as_ref()
                            .is_some_and(|r| matcher.matches_bare_token(&r.handle))
                        || post
                            .in_reply_to_handle
                            .as_ref()
                            .is_some_and(|h| matcher.matches_bare_token(h))
                        || post
                            .quoted_post
                            .as_ref()
                            .is_some_and(|qp| matcher.matches_bare_token(&qp.author.handle))
                        || matcher.is_match(&post.text)
                }
            }
        })
    }
}

/// Pre-compiles all enabled [`XFilterRule`]s up front when settings load or mutate.
pub fn precompile_filter_rules(rules: &[XFilterRule]) {
    for rule in rules {
        rule.precompile();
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

fn parse_x_action_token(raw: &str) -> Option<XFilterAction> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "hide" => Some(XFilterAction::Hide),
        "stub" | "collapse" | "collapse_stub" | "collapse stub" => {
            Some(XFilterAction::CollapseStub)
        }
        _ => None,
    }
}

fn split_x_rule_body(body: &str) -> (&str, XFilterAction) {
    if let Some((left, right)) = body.rsplit_once(';')
        && let Some(act) = parse_x_action_token(right)
    {
        return (left.trim(), act);
    }
    if let Some((left, right)) = body.split_once(';')
        && let Some(act) = parse_x_action_token(left)
        && !right.trim().is_empty()
    {
        return (right.trim(), act);
    }
    (body.trim(), XFilterAction::Hide)
}

/// Formats [`XFilterRule`]s into bulk-editable hybrid filter syntax (`/pattern/flags; stub`,
/// `#hashtag; hide`, `@handle; stub`, `keyword; hide`, and `# disabled: ...`).
pub fn format_x_filter_rules_text(rules: &[XFilterRule]) -> String {
    rules
        .iter()
        .filter(|r| !r.pattern.trim().is_empty())
        .map(XFilterRule::to_rule_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parses bulk-editable hybrid filter lines (`# comments`, `# disabled: ...`, `/pattern/flags; stub`,
/// `#hashtag; hide`, `@handle; stub`, or `keyword; hide`) into validated [`XFilterRule`]s.
pub fn parse_x_filter_rules_text(raw: &str) -> Result<Vec<XFilterRule>, String> {
    let mut out = Vec::new();
    for (idx, raw_line) in raw.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (enabled, body) = if let Some(after_hash) = trimmed.strip_prefix('#') {
            let after_ws = after_hash.trim_start();
            if let Some(rest) = after_ws
                .get(..9)
                .filter(|p| p.eq_ignore_ascii_case("disabled:"))
                .and_then(|_| after_ws.get(9..))
            {
                (false, rest.trim())
            } else if after_hash.is_empty() || after_hash.starts_with(char::is_whitespace) {
                continue;
            } else {
                (true, trimmed)
            }
        } else {
            (true, trimmed)
        };

        let (pattern_part, action) = split_x_rule_body(body);
        if pattern_part.is_empty() {
            return Err(format!("Line {line_no}: filter pattern cannot be empty."));
        }

        let (kind, clean_pat) = if let Some(rest) = pattern_part
            .get(..8)
            .filter(|p| p.eq_ignore_ascii_case("keyword:"))
            .and_then(|_| pattern_part.get(8..))
            .map(str::trim)
            .filter(|r| !r.is_empty())
        {
            (XFilterKind::Keyword, rest)
        } else if let Some(rest) = pattern_part
            .get(..6)
            .filter(|p| p.eq_ignore_ascii_case("regex:"))
            .and_then(|_| pattern_part.get(6..))
            .map(str::trim)
            .filter(|r| !r.is_empty())
        {
            (XFilterKind::Regex, rest)
        } else if pattern_part.starts_with('#') {
            (XFilterKind::Hashtag, pattern_part)
        } else if pattern_part.starts_with('@') {
            (XFilterKind::Handle, pattern_part)
        } else if CompiledTextMatcher::parse_slash_regex(pattern_part).is_some() {
            (XFilterKind::Regex, pattern_part)
        } else if pattern_part.starts_with('/') {
            return Err(format!(
                "Line {line_no}: invalid or unclosed /regex/flags syntax in '{pattern_part}'."
            ));
        } else {
            (XFilterKind::Keyword, pattern_part)
        };

        let mut rule = XFilterRule::new(kind, clean_pat, action);
        rule.enabled = enabled;
        rule.validate()
            .map_err(|err| format!("Line {line_no}: {err}"))?;
        out.push(rule);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x_filter_rules_text_roundtrips_all_kinds_disabled_lines_comments_and_rejects_bad_regex() {
        let mut disabled_handle = XFilterRule::handle("@noisy_bot", XFilterAction::Hide);
        disabled_handle.enabled = false;
        let rules = vec![
            XFilterRule::keyword("free airdrop", XFilterAction::Hide),
            XFilterRule::regex(r"/episode\s+\d+\s+spoiler/i", XFilterAction::CollapseStub),
            XFilterRule::hashtag("#ad", XFilterAction::CollapseStub),
            disabled_handle,
        ];

        let text = format_x_filter_rules_text(&rules);
        assert_eq!(
            text,
            "free airdrop; hide\n/episode\\s+\\d+\\s+spoiler/i; stub\n#ad; stub\n# disabled: @noisy_bot; hide"
        );

        let edited = format!(
            "# X hybrid filter syntax\n{text}\n# comment line ignored\n@fresh_spammer; stub\n"
        );
        let parsed = parse_x_filter_rules_text(&edited).expect("parse valid X filter rules");
        assert_eq!(parsed.len(), 5);
        assert_eq!(parsed[0], rules[0]);
        assert_eq!(parsed[1], rules[1]);
        assert_eq!(parsed[2], rules[2]);
        assert_eq!(parsed[3], rules[3]);
        assert_eq!(
            parsed[4],
            XFilterRule::handle("@fresh_spammer", XFilterAction::CollapseStub)
        );

        assert!(parse_x_filter_rules_text("/[unclosed(/i; hide").is_err());
        assert!(parse_x_filter_rules_text("/missing_end_slash").is_err());
    }
}

