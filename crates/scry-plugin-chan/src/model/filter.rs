use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use scry_plugin_sdk::CompiledTextMatcher;
use serde::{Deserialize, Serialize};

use crate::model::api::post::Post;

/// Filter rule action applied when a [`FilterRule`] matches a post or thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FilterAction {
    #[default]
    Hide,
    CollapseStub,
    Highlight,
    Notify,
}

impl FilterAction {
    pub fn as_key(&self) -> &'static str {
        match self {
            Self::Hide => "hide",
            Self::CollapseStub => "stub",
            Self::Highlight => "highlight",
            Self::Notify => "notify",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Hide => "Hide",
            Self::CollapseStub => "Collapse Stub",
            Self::Highlight => "Highlight",
            Self::Notify => "Notify",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterField {
    General,
    PostID,
    Name,
    UniqueID,
    Tripcode,
    Capcode,
    Pass,
    Subject,
    Comment,
    Flag,
    Filename,
    Dimensions,
    Filesize,
    MD5,
}

/// Metadata specification for a 4chan X filter category in the domain and settings UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterCategorySpec {
    pub field: FilterField,
    pub key: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub placeholder: &'static str,
}

/// Option item pairing a [`FilterField`] category with its active rule count for UI pickers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterCategoryOption {
    pub category: FilterField,
    pub rule_count: usize,
}

impl std::fmt::Display for FilterCategoryOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.rule_count > 0 {
            write!(f, "{} ({} active)", self.category.label(), self.rule_count)
        } else {
            write!(f, "{}", self.category.label())
        }
    }
}

/// Counts non-empty, non-comment (`#`) filter rule lines in a filter text block.
pub fn count_active_filter_rules(text: &str) -> usize {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .count()
}

impl std::str::FromStr for FilterField {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "general" => Ok(Self::General),
            "postid" | "post_number" | "post" | "postnumber" | "no" => Ok(Self::PostID),
            "name" => Ok(Self::Name),
            "uniqueid" | "unique_id" | "id" => Ok(Self::UniqueID),
            "tripcode" | "trip" => Ok(Self::Tripcode),
            "capcode" => Ok(Self::Capcode),
            "pass" | "email" => Ok(Self::Pass),
            "subject" | "sub" => Ok(Self::Subject),
            "comment" | "com" => Ok(Self::Comment),
            "flag" => Ok(Self::Flag),
            "filename" | "file" => Ok(Self::Filename),
            "dimensions" | "dim" => Ok(Self::Dimensions),
            "filesize" | "size" => Ok(Self::Filesize),
            "md5" | "sha256" | "hash" => Ok(Self::MD5),
            _ => Err(()),
        }
    }
}

impl FilterField {
    pub const ALL: [Self; 14] = [
        Self::General,
        Self::Comment,
        Self::Subject,
        Self::Name,
        Self::Tripcode,
        Self::UniqueID,
        Self::PostID,
        Self::Pass,
        Self::Capcode,
        Self::Flag,
        Self::Filename,
        Self::Dimensions,
        Self::Filesize,
        Self::MD5,
    ];

    pub const SPECS: &'static [FilterCategorySpec] = &[
        FilterCategorySpec {
            field: Self::General,
            key: "general",
            label: "General (Subject, Name, Comment, Filename)",
            description: "Match across subject, author name, comment text, or filename.",
            placeholder: "/pattern/i; boards:g,v; op:only;",
        },
        FilterCategorySpec {
            field: Self::Comment,
            key: "comment",
            label: "Comment",
            description: "Match post comment body text.",
            placeholder: "/spam|raid/i; boards:g;",
        },
        FilterCategorySpec {
            field: Self::Subject,
            key: "subject",
            label: "Subject",
            description: "Match thread subject / title.",
            placeholder: "/general/i; boards:v,vg; op:only;",
        },
        FilterCategorySpec {
            field: Self::Name,
            key: "name",
            label: "Name",
            description: "Match poster name.",
            placeholder: "/^Anonymous$/;",
        },
        FilterCategorySpec {
            field: Self::Tripcode,
            key: "tripcode",
            label: "Tripcode",
            description: "Match poster tripcode.",
            placeholder: "/!tripcode/;",
        },
        FilterCategorySpec {
            field: Self::UniqueID,
            key: "id",
            label: "Unique ID",
            description: "Match poster Unique ID string or regex.",
            placeholder: "AbCdEfGh; boards:pol;",
        },
        FilterCategorySpec {
            field: Self::PostID,
            key: "postid",
            label: "Post Number",
            description: "Match exact post number or regex.",
            placeholder: "110203754; boards:g;",
        },
        FilterCategorySpec {
            field: Self::Pass,
            key: "pass",
            label: "Pass Date",
            description: "Match 4chan Pass year (`since4pass`).",
            placeholder: "/^202[0-6]$/;",
        },
        FilterCategorySpec {
            field: Self::Capcode,
            key: "capcode",
            label: "Capcode",
            description: "Match moderator / admin capcode.",
            placeholder: "/^(mod|admin)$/; highlight;",
        },
        FilterCategorySpec {
            field: Self::Flag,
            key: "flag",
            label: "Country Flag",
            description: "Match ISO country code or flag name.",
            placeholder: "/^(US|GB)$/i; boards:int;",
        },
        FilterCategorySpec {
            field: Self::Filename,
            key: "filename",
            label: "Filename",
            description: "Match original uploaded attachment filename.",
            placeholder: "/^(image|screenshot)/i;",
        },
        FilterCategorySpec {
            field: Self::Dimensions,
            key: "dimensions",
            label: "Image Dimensions",
            description: "Match attachment pixel dimensions (`WxH`).",
            placeholder: "/^1920x1080$/;",
        },
        FilterCategorySpec {
            field: Self::Filesize,
            key: "filesize",
            label: "Filesize",
            description: "Match attachment size in bytes.",
            placeholder: "/^[0-9]{7,}$/;",
        },
        FilterCategorySpec {
            field: Self::MD5,
            key: "md5",
            label: "Image MD5",
            description: "Match exact 24-character base64 MD5 hash.",
            placeholder: "u3Y8w9abc123def456==;",
        },
    ];

    pub fn parse(s: &str) -> Option<Self> {
        s.parse().ok()
    }

    pub fn from_key(key: &str) -> Self {
        Self::parse(key).unwrap_or(Self::Comment)
    }

    pub fn as_key(&self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Comment => "comment",
            Self::Subject => "subject",
            Self::Name => "name",
            Self::Tripcode => "tripcode",
            Self::UniqueID => "id",
            Self::PostID => "postid",
            Self::Pass => "pass",
            Self::Capcode => "capcode",
            Self::Flag => "flag",
            Self::Filename => "filename",
            Self::Dimensions => "dimensions",
            Self::Filesize => "filesize",
            Self::MD5 => "md5",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::General => "General (Subject, Name, Comment, Filename)",
            Self::Comment => "Comment",
            Self::Subject => "Subject",
            Self::Name => "Name",
            Self::Tripcode => "Tripcode",
            Self::UniqueID => "Unique ID",
            Self::PostID => "Post Number",
            Self::Pass => "Pass Date",
            Self::Capcode => "Capcode",
            Self::Flag => "Country Flag",
            Self::Filename => "Filename",
            Self::Dimensions => "Image Dimensions",
            Self::Filesize => "Filesize",
            Self::MD5 => "Image MD5",
        }
    }

    pub fn spec(&self) -> &'static FilterCategorySpec {
        Self::SPECS
            .iter()
            .find(|s| s.field == *self)
            .unwrap_or(&Self::SPECS[1])
    }

    pub fn description(&self) -> &'static str {
        self.spec().description
    }

    pub fn placeholder(&self) -> &'static str {
        self.spec().placeholder
    }
}

impl std::fmt::Display for FilterField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label())
    }
}

#[derive(Debug, Clone)]
pub struct FilterRule {
    pub is_string: bool,
    pub matcher: CompiledTextMatcher,
    pub string_match: Option<String>,
    pub pattern_label: String,
    pub boards: Option<HashSet<String>>,
    pub excludes: Option<HashSet<String>>,
    pub sites: Option<HashSet<String>>,
    pub mask: u8, // 1: skip OP, 2: skip replies, 4: skip with file, 8: skip without file
    pub action: FilterAction,
    pub hide: bool,
    pub collapse_stub: bool,
    pub highlight: Option<String>,
    pub fields: Vec<FilterField>,
}

fn hash_optional_string_set(set_opt: &Option<HashSet<String>>, hasher: &mut impl Hasher) {
    match set_opt {
        None => 0usize.hash(hasher),
        Some(set) => {
            set.len().hash(hasher);
            let mut xor_acc = 0u64;
            for item in set {
                let mut ih = std::collections::hash_map::DefaultHasher::new();
                item.hash(&mut ih);
                xor_acc ^= ih.finish();
            }
            xor_acc.hash(hasher);
        }
    }
}

fn normalize_filter_site_token(raw: &str) -> String {
    let lower = raw.trim().trim_matches('/').to_ascii_lowercase();
    if let Some(builtin) = crate::model::api::endpoint::SiteId::resolve_builtin_alias(&lower) {
        builtin.as_str().to_string()
    } else {
        lower
    }
}

impl FilterRule {
    pub fn signature_hash(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.is_string.hash(&mut h);
        self.matcher.signature_hash().hash(&mut h);
        self.pattern_label.hash(&mut h);
        hash_optional_string_set(&self.boards, &mut h);
        hash_optional_string_set(&self.excludes, &mut h);
        hash_optional_string_set(&self.sites, &mut h);
        self.mask.hash(&mut h);
        self.action.hash(&mut h);
        self.highlight.hash(&mut h);
        self.fields.hash(&mut h);
        h.finish()
    }

    pub fn stub_reason(&self, _post: &Post) -> String {
        let field_name = self.fields.first().map_or("Filter", FilterField::label);
        format!("{field_name}: {}", self.pattern_label)
    }

    pub fn matches(&self, post: &Post, board: &str) -> bool {
        let is_op = post.is_op();
        let has_file = post.has_file();

        // 1. Check mask
        if is_op && (self.mask & 1 != 0) {
            return false;
        }
        if !is_op && (self.mask & 2 != 0) {
            return false;
        }
        if has_file && (self.mask & 4 != 0) {
            return false;
        }
        if !has_file && (self.mask & 8 != 0) {
            return false;
        }

        // 2. Check optional sites: scoping
        if let Some(ref sites) = self.sites {
            let post_site = post
                .site_id
                .as_ref()
                .map(|s| normalize_filter_site_token(s.as_str()))
                .unwrap_or_else(|| "4chan".to_string());
            if !sites.contains(&post_site) && !sites.contains("*") {
                return false;
            }
        }

        // 3. Check boards (using concrete origin_board on MultiBoard / Overboard views!)
        let clean_board = post.effective_board(board).trim_matches('/').to_lowercase();
        if let Some(ref excludes) = self.excludes
            && excludes.contains(&clean_board) {
                return false;
            }
        if let Some(ref boards) = self.boards
            && !boards.contains(&clean_board) && !boards.contains("*") {
                return false;
            }

        // 4. Match fields
        for field in &self.fields {
            if self.match_field(field, post) {
                return true;
            }
        }

        false
    }

    fn matches_candidate_str(&self, val: &str) -> bool {
        self.matcher.is_match(val)
    }

    fn match_field(&self, field: &FilterField, post: &Post) -> bool {
        if field == &FilterField::General {
            return self.match_field(&FilterField::Subject, post)
                || self.match_field(&FilterField::Name, post)
                || self.match_field(&FilterField::Filename, post)
                || self.match_field(&FilterField::Comment, post);
        }

        match field {
            FilterField::Filename => {
                let atts = post.effective_attachments();
                if !atts.is_empty() {
                    return atts.iter().any(|att| {
                        self.matches_candidate_str(&att.filename)
                            || (!att.ext.is_empty()
                                && self
                                    .matches_candidate_str(&format!("{}{}", att.filename, att.ext)))
                    });
                }
                return post
                    .filename
                    .as_deref()
                    .is_some_and(|f| self.matches_candidate_str(f));
            }
            FilterField::Dimensions => {
                let atts = post.effective_attachments();
                if !atts.is_empty() {
                    return atts.iter().any(|att| {
                        att.w
                            .zip(att.h)
                            .is_some_and(|(w, h)| self.matches_candidate_str(&format!("{w}x{h}")))
                    });
                }
                return post
                    .w
                    .zip(post.h)
                    .is_some_and(|(w, h)| self.matches_candidate_str(&format!("{w}x{h}")));
            }
            FilterField::Filesize => {
                let atts = post.effective_attachments();
                if !atts.is_empty() {
                    return atts
                        .iter()
                        .any(|att| self.matches_candidate_str(&att.fsize.to_string()));
                }
                return post
                    .fsize
                    .is_some_and(|s| self.matches_candidate_str(&s.to_string()));
            }
            FilterField::MD5 => {
                let atts = post.effective_attachments();
                if !atts.is_empty() {
                    return atts.iter().any(|att| {
                        att.md5
                            .as_deref()
                            .is_some_and(|m| self.matches_candidate_str(m))
                            || att
                                .sha256
                                .as_deref()
                                .is_some_and(|s| self.matches_candidate_str(s))
                    });
                }
                return post
                    .md5
                    .as_deref()
                    .is_some_and(|m| self.matches_candidate_str(m));
            }
            _ => {}
        }

        let val_opt: Option<String> = match field {
            FilterField::General
            | FilterField::Filename
            | FilterField::Dimensions
            | FilterField::Filesize
            | FilterField::MD5 => unreachable!(),
            FilterField::PostID => Some(post.no.to_string()),
            FilterField::Name => Some(post.clean_name()),
            FilterField::UniqueID => post.id.clone(),
            FilterField::Tripcode => post.trip.clone(),
            FilterField::Capcode => post.capcode.clone(),
            FilterField::Pass => post.since4pass.map(|p| p.to_string()),
            FilterField::Subject => post.clean_sub(),
            FilterField::Comment => post.clean_com(),
            FilterField::Flag => {
                return post
                    .country
                    .as_deref()
                    .is_some_and(|v| self.matches_candidate_str(v))
                    || post
                        .country_name
                        .as_deref()
                        .is_some_and(|v| self.matches_candidate_str(v))
                    || post
                        .extra_flag_regions
                        .iter()
                        .any(|r| self.matches_candidate_str(r));
            }
        };

        val_opt
            .as_deref()
            .is_some_and(|val| self.matches_candidate_str(val))
    }
}

/// Formats the compact subject label (`"#123 · Author"`) for a collapsed filter stub card.
pub fn format_post_stub_subject(post: &Post) -> String {
    let clean_name = post.clean_name();
    if clean_name.is_empty() || clean_name == "Anonymous" {
        format!("#{}", post.display_no())
    } else {
        format!("#{} · {clean_name}", post.display_no())
    }
}

/// Evaluates `filters` against `post` on `board_code` with deterministic precedence
/// (`Hide` > `CollapseStub` > `Highlight`).
pub fn evaluate_post_filter_rules(
    post: &Post,
    board_code: &str,
    filters: &[FilterRule],
) -> Option<(FilterAction, String)> {
    let mut stub_match: Option<String> = None;
    let mut highlight_match: Option<String> = None;

    for rule in filters {
        if !rule.matches(post, board_code) {
            continue;
        }
        match rule.action {
            FilterAction::Hide => return Some((FilterAction::Hide, String::new())),
            FilterAction::CollapseStub => {
                if stub_match.is_none() {
                    stub_match = Some(rule.stub_reason(post));
                }
            }
            FilterAction::Highlight => {
                if highlight_match.is_none() {
                    highlight_match = Some(
                        rule.highlight
                            .clone()
                            .unwrap_or_else(|| "highlight".to_string()),
                    );
                }
            }
            FilterAction::Notify => {}
        }
    }

    if let Some(reason) = stub_match {
        Some((FilterAction::CollapseStub, reason))
    } else {
        highlight_match.map(|hl| (FilterAction::Highlight, hl))
    }
}

fn split_slash_regex_and_options(trimmed: &str) -> Option<(&str, &str, &str)> {
    if !trimmed.starts_with('/') || trimmed.len() < 2 {
        return None;
    }
    let body = &trimmed[1..];
    let mut escaped = false;
    let mut best_unescaped: Option<(usize, usize)> = None;
    let mut fallback_any: Option<(usize, usize)> = None;

    for (byte_idx, ch) in body.char_indices() {
        if ch == '/' {
            let after_slash = &body[byte_idx + 1..];
            let flags_len = after_slash
                .bytes()
                .take_while(|b| b.is_ascii_alphabetic())
                .count();
            let rest = &after_slash[flags_len..];
            let rest_trimmed = rest.trim_start();
            let valid_boundary = rest_trimmed.is_empty() || rest_trimmed.starts_with(';');
            if valid_boundary {
                if !escaped && best_unescaped.is_none() {
                    best_unescaped = Some((byte_idx, flags_len));
                }
                fallback_any = Some((byte_idx, flags_len));
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = !escaped;
        } else {
            escaped = false;
        }
    }

    let (close_idx, flags_len) = best_unescaped.or(fallback_any)?;
    let pattern = &body[..close_idx];
    let after_slash = &body[close_idx + 1..];
    let flags = &after_slash[..flags_len];
    let opts = &after_slash[flags_len..];
    Some((pattern, flags, opts))
}

pub fn parse_filter_line(line: &str, default_field: FilterField) -> Option<FilterRule> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }

    let is_string_field = matches!(
        default_field,
        FilterField::UniqueID | FilterField::MD5 | FilterField::PostID
    );

    let (pattern, flags, options_part) = if is_string_field && !trimmed.starts_with('/') {
        // Simple string match up to first semicolon
        let parts: Vec<&str> = trimmed.splitn(2, ';').collect();
        let target = parts[0].trim().to_string();
        let opts = if parts.len() > 1 { parts[1] } else { "" };
        (target, String::new(), opts)
    } else {
        let (p, f, opts) = split_slash_regex_and_options(trimmed)?;
        (p.to_string(), f.to_string(), opts)
    };

    let mut boards = None;
    let mut excludes = None;
    let mut sites = None;
    let mut mask = 0;
    let mut action = FilterAction::Hide;
    let mut highlight = None;
    let mut fields = vec![default_field];

    for part in options_part.split(';') {
        let opt = part.trim();
        if opt.is_empty() {
            continue;
        }

        if let Some(val) = opt.strip_prefix("boards:") {
            let b_set: HashSet<String> = val
                .split(',')
                .map(|s| s.trim().trim_matches('/').to_lowercase())
                .collect();
            boards = Some(b_set);
        } else if let Some(val) = opt.strip_prefix("exclude:") {
            let e_set: HashSet<String> = val
                .split(',')
                .map(|s| s.trim().trim_matches('/').to_lowercase())
                .collect();
            excludes = Some(e_set);
        } else if let Some(val) = opt
            .strip_prefix("sites:")
            .or_else(|| opt.strip_prefix("site:"))
        {
            let s_set: HashSet<String> = val
                .split(',')
                .map(normalize_filter_site_token)
                .filter(|s| !s.is_empty())
                .collect();
            if !s_set.is_empty() {
                sites = Some(s_set);
            }
        } else if let Some(val) = opt.strip_prefix("op:") {
            match val.trim() {
                "only" => mask |= 2, // skip replies
                "no" => mask |= 1,   // skip OP
                _ => {}
            }
        } else if let Some(val) = opt.strip_prefix("file:") {
            match val.trim() {
                "only" => mask |= 8, // skip no file
                "no" => mask |= 4,   // skip file
                _ => {}
            }
        } else if matches!(
            opt,
            "stub"
                | "collapse"
                | "collapse_stub"
                | "stub:yes"
                | "stub:true"
                | "action:stub"
                | "action:collapse_stub"
        ) {
            action = FilterAction::CollapseStub;
            highlight = None;
        } else if matches!(opt, "stub:no" | "stub:false" | "hide" | "action:hide") {
            action = FilterAction::Hide;
            highlight = None;
        } else if matches!(opt, "notify" | "action:notify") {
            action = FilterAction::Notify;
        } else if matches!(opt, "highlight" | "action:highlight") {
            action = FilterAction::Highlight;
            highlight = Some("highlight".to_string());
        } else if let Some(val) = opt.strip_prefix("highlight:") {
            action = FilterAction::Highlight;
            highlight = Some(val.trim().to_string());
        } else if let Some(val) = opt.strip_prefix("type:") {
            let mut custom_fields = Vec::new();
            for f_str in val.split(',') {
                if let Some(f) = FilterField::parse(f_str.trim()) {
                    custom_fields.push(f);
                }
            }
            if !custom_fields.is_empty() {
                fields = custom_fields;
            }
        }
    }

    let hide = action == FilterAction::Hide;
    let collapse_stub = action == FilterAction::CollapseStub;

    if is_string_field && !trimmed.starts_with('/') {
        if pattern.trim().is_empty() {
            return None;
        }
        let matcher = CompiledTextMatcher::exact_trimmed(&pattern);
        Some(FilterRule {
            is_string: true,
            matcher,
            string_match: Some(pattern.clone()),
            pattern_label: pattern,
            boards,
            excludes,
            sites,
            mask,
            action,
            hide,
            collapse_stub,
            highlight,
            fields,
        })
    } else {
        let matcher = try_compile_4chan_x_regex(&pattern, &flags).ok()?;
        let pattern_label = format!("/{pattern}/{flags}");
        Some(FilterRule {
            is_string: false,
            matcher,
            string_match: None,
            pattern_label,
            boards,
            excludes,
            sites,
            mask,
            action,
            hide,
            collapse_stub,
            highlight,
            fields,
        })
    }
}

fn unescape_slash_in_regex(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut chars = pattern.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek().copied() {
                Some('\\') => {
                    out.push('\\');
                    out.push('\\');
                    let _ = chars.next();
                }
                Some('/') => {
                    out.push('/');
                    let _ = chars.next();
                }
                _ => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn try_compile_4chan_x_regex(pattern: &str, flags: &str) -> Result<CompiledTextMatcher, String> {
    let unescaped = unescape_slash_in_regex(pattern);
    CompiledTextMatcher::try_compile_slash_regex(&unescaped, flags, false)
}

pub fn escape_literal_for_slash_regex(literal: &str) -> String {
    let mut out = String::with_capacity(literal.len() + 8);
    for ch in literal.chars() {
        match ch {
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$' => {
                out.push('\\');
                out.push(ch);
            }
            '/' => out.push_str("\\/"),
            _ => out.push(ch),
        }
    }
    out
}

/// Formats and validates a Quick-Add draft into a canonical 4chan X filter rule line.
pub fn format_4chan_x_rule_line(
    default_field: FilterField,
    raw_pattern: &str,
    raw_boards: &str,
    action: FilterAction,
) -> Result<String, String> {
    let trimmed = raw_pattern.trim();
    if trimmed.is_empty() {
        return Err("Filter pattern cannot be empty.".to_string());
    }

    let is_string_field = matches!(
        default_field,
        FilterField::UniqueID | FilterField::MD5 | FilterField::PostID
    );

    let mut rule_line = if trimmed.starts_with('/') {
        let Some((pat, flags, extra_opts)) = split_slash_regex_and_options(trimmed) else {
            return Err(
                "Invalid /regex/flags syntax: expected closing '/' followed by optional flags (i, m, s, u, c, x)."
                    .to_string(),
            );
        };
        try_compile_4chan_x_regex(pat, flags)?;
        let extra_trimmed = extra_opts.trim();
        if extra_trimmed.is_empty() {
            format!("/{pat}/{flags};")
        } else if extra_trimmed.ends_with(';') {
            format!("/{pat}/{flags}{extra_trimmed}")
        } else {
            format!("/{pat}/{flags}{extra_trimmed};")
        }
    } else if is_string_field && !trimmed.contains(';') {
        format!("{trimmed};")
    } else {
        let escaped = escape_literal_for_slash_regex(trimmed);
        try_compile_4chan_x_regex(&escaped, "i")?;
        format!("/{escaped}/i;")
    };

    let mut boards_dedup: Vec<String> = Vec::new();
    for token in raw_boards.split([',', ' ']) {
        let clean = token.trim().trim_matches('/').to_ascii_lowercase();
        if !clean.is_empty() && !boards_dedup.contains(&clean) {
            boards_dedup.push(clean);
        }
    }
    if !boards_dedup.is_empty() {
        rule_line.push_str(&format!(" boards:{};", boards_dedup.join(",")));
    }

    match action {
        FilterAction::Hide => {}
        FilterAction::CollapseStub => rule_line.push_str(" stub;"),
        FilterAction::Highlight => rule_line.push_str(" highlight;"),
        FilterAction::Notify => rule_line.push_str(" notify;"),
    }

    if parse_filter_line(&rule_line, default_field).is_none() {
        return Err("Filter rule could not be compiled.".to_string());
    }
    Ok(rule_line)
}

/// Interactive representation of a single active or commented-out 4chan X rule line inside a category's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractiveFilterLine {
    pub line_index: usize,
    pub enabled: bool,
    pub summary: String,
    pub raw_rule: String,
}

fn format_rule_summary(rule: &FilterRule) -> String {
    let boards_summary = match &rule.boards {
        Some(set) if !set.is_empty() => {
            let mut sorted: Vec<&str> = set.iter().map(String::as_str).collect();
            sorted.sort_unstable();
            format!("boards:{}", sorted.join(","))
        }
        _ => "all boards".to_string(),
    };
    format!("{} · {} · {}", rule.pattern_label, rule.action.label(), boards_summary)
}

fn strip_disabled_comment_prefix(trimmed_comment: &str) -> Option<&str> {
    let after_hashes = trimmed_comment.trim_start_matches('#').trim_start();
    if after_hashes.is_empty() {
        return None;
    }
    if let Some(rest) = after_hashes
        .strip_prefix("disabled:")
        .or_else(|| after_hashes.strip_prefix("DISABLED:"))
        .or_else(|| after_hashes.strip_prefix("Disabled:"))
    {
        let clean = rest.trim_start();
        return (!clean.is_empty()).then_some(clean);
    }
    Some(after_hashes)
}

fn looks_like_commented_rule_candidate(raw_comment_line: &str, default_field: FilterField) -> Option<&str> {
    let after_hashes = raw_comment_line.trim_start_matches('#').trim_start();
    if after_hashes.is_empty() {
        return None;
    }
    if let Some(rest) = after_hashes
        .strip_prefix("disabled:")
        .or_else(|| after_hashes.strip_prefix("DISABLED:"))
        .or_else(|| after_hashes.strip_prefix("Disabled:"))
    {
        let clean = rest.trim_start();
        return (!clean.is_empty()).then_some(clean);
    }
    if after_hashes.starts_with('/') {
        return Some(after_hashes);
    }
    let is_string_field = matches!(
        default_field,
        FilterField::UniqueID | FilterField::MD5 | FilterField::PostID
    );
    if is_string_field {
        let head = after_hashes.split(';').next().unwrap_or("").trim();
        if !head.is_empty() && !head.chars().any(char::is_whitespace) && after_hashes.contains(';') {
            return Some(after_hashes);
        }
    }
    None
}

/// Parses non-empty active and commented-out rule lines (excluding pure prose `#` comments)
/// from a 4chan X filter category block while preserving exact 0-based line indices.
pub fn parse_interactive_filter_lines(
    text: &str,
    default_field: FilterField,
) -> Vec<InteractiveFilterLine> {
    let mut out = Vec::new();
    for (line_index, raw_line) in text.split('\n').enumerate() {
        let trimmed = raw_line.trim_end_matches('\r').trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            if let Some(candidate) = looks_like_commented_rule_candidate(trimmed, default_field)
                && let Some(rule) = parse_filter_line(candidate, default_field)
            {
                out.push(InteractiveFilterLine {
                    line_index,
                    enabled: false,
                    summary: format_rule_summary(&rule),
                    raw_rule: candidate.to_string(),
                });
            }
        } else if let Some(rule) = parse_filter_line(trimmed, default_field) {
            out.push(InteractiveFilterLine {
                line_index,
                enabled: true,
                summary: format_rule_summary(&rule),
                raw_rule: trimmed.to_string(),
            });
        }
    }
    out
}

/// Comments (`enabled == false`) or uncomments (`enabled == true`) `line_index` inside a 4chan X filter block.
pub fn toggle_filter_line_in_text(text: &str, line_index: usize, enabled: bool) -> String {
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();
    if let Some(target) = lines.get_mut(line_index) {
        let trimmed = target.trim();
        if enabled {
            if trimmed.starts_with('#')
                && let Some(uncommented) = strip_disabled_comment_prefix(trimmed)
            {
                *target = uncommented.to_string();
            }
        } else if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if trimmed.starts_with('/') {
                *target = format!("# {trimmed}");
            } else {
                *target = format!("# disabled: {trimmed}");
            }
        }
    }
    lines.join("\n")
}

/// Removes `line_index` from a 4chan X filter block, returning an empty string if only whitespace remains.
pub fn remove_filter_line_in_text(text: &str, line_index: usize) -> String {
    let mut lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    if line_index < lines.len() {
        lines.remove(line_index);
    }
    let joined = lines.join("\n");
    if joined.trim().is_empty() {
        String::new()
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_4chan_x_filter_options() {
        let rule = parse_filter_line(
            "/weeaboo/i; boards:a,jp; op:only; file:no;",
            FilterField::Comment,
        )
        .unwrap();

        assert!(!rule.is_string);
        assert_eq!(rule.mask, 2 | 4); // skip replies (2) + skip with file (4)
        assert!(rule.boards.as_ref().unwrap().contains("a"));
        assert!(rule.boards.as_ref().unwrap().contains("jp"));
        assert!(!rule.boards.as_ref().unwrap().contains("v"));
        assert!(rule.hide);

        let mut post = Post {
            no: 100,
            resto: 0,
            com: Some("Hello weeaboo world".to_string()),
            ..Default::default()
        };

        // OP without file on /a/ -> Matches!
        assert!(rule.matches(&post, "a"));
        // OP without file on /v/ -> Board doesn't match!
        assert!(!rule.matches(&post, "v"));

        // Add file -> Should not match (file:no means skip files)
        post.tim = Some(12345);
        post.ext = Some(".jpg".to_string());
        assert!(!rule.matches(&post, "a"));
    }

    #[test]
    fn test_string_matching_unique_id() {
        let rule = parse_filter_line("AbCdEf; boards:pol;", FilterField::UniqueID).unwrap();
        assert!(rule.is_string);
        assert_eq!(rule.string_match.as_deref(), Some("AbCdEf"));

        let post = Post {
            id: Some("AbCdEf".to_string()),
            ..Default::default()
        };
        assert!(rule.matches(&post, "pol"));

        let post2 = Post {
            id: Some("OtherId".to_string()),
            ..Default::default()
        };
        assert!(!rule.matches(&post2, "pol"));
    }

    #[test]
    fn test_filter_field_metadata_and_roundtrip() {
        assert_eq!(FilterField::ALL.len(), FilterField::SPECS.len());
        for &field in &FilterField::ALL {
            let key = field.as_key();
            assert_eq!(FilterField::from_key(key), field);
            assert!(!field.label().is_empty());
            assert!(!field.description().is_empty());
            assert!(!field.placeholder().is_empty());
        }
    }

    #[test]
    fn test_filter_sites_umigalaxy_alias_normalization() {
        use crate::model::api::endpoint::SiteId;

        let rule = parse_filter_line("/slop/i; sites:umigalaxy;", FilterField::Comment).unwrap();
        assert!(rule.sites.as_ref().unwrap().contains("umigalaxy.com"));

        let umi_post = Post {
            no: 42,
            com: Some("hello slop world".to_string()),
            site_id: Some(SiteId::umi_galaxy()),
            ..Default::default()
        };
        let four_post = Post {
            no: 43,
            com: Some("hello slop world".to_string()),
            site_id: Some(SiteId::four_chan()),
            ..Default::default()
        };

        assert!(rule.matches(&umi_post, "technology"));
        assert!(!rule.matches(&four_post, "g"));
    }
}
