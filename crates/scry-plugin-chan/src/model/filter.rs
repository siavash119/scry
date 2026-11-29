use std::collections::HashSet;
use regex::{Regex, RegexBuilder};
use crate::model::api::post::Post;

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
    pub regexp: Option<Regex>,
    pub string_match: Option<String>,
    pub boards: Option<HashSet<String>>,
    pub excludes: Option<HashSet<String>>,
    pub sites: Option<HashSet<String>>,
    pub mask: u8, // 1: skip OP, 2: skip replies, 4: skip with file, 8: skip without file
    pub hide: bool,
    pub highlight: Option<String>,
    pub fields: Vec<FilterField>,
}

fn normalize_filter_site_token(raw: &str) -> String {
    let lower = raw.trim().trim_matches('/').to_ascii_lowercase();
    match lower.as_str() {
        "4chan.org" | "4channel" | "4channel.org" | "4cdn.org" => "4chan".to_string(),
        "8chan" | "8chan.se" | "8chan.cc" => "8chan.moe".to_string(),
        _ => lower,
    }
}

impl FilterRule {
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
        if self.is_string {
            if let Some(ref target) = self.string_match {
                return val.trim() == target.trim();
            }
        } else if let Some(ref re) = self.regexp {
            return re.is_match(val);
        }
        false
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
            FilterField::Flag => post.country.clone().or_else(|| post.country_name.clone()),
        };

        val_opt
            .as_deref()
            .is_some_and(|val| self.matches_candidate_str(val))
    }
}

pub fn parse_filter_line(line: &str, default_field: FilterField) -> Option<FilterRule> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }

    let is_string_field = matches!(default_field, FilterField::UniqueID | FilterField::MD5 | FilterField::PostID);

    let (pattern, flags, options_part) = if is_string_field && !trimmed.starts_with('/') {
        // Simple string match up to first semicolon
        let parts: Vec<&str> = trimmed.splitn(2, ';').collect();
        let target = parts[0].trim().to_string();
        let opts = if parts.len() > 1 { parts[1] } else { "" };
        (target, "".to_string(), opts)
    } else {
        // Regex parsing: find first /.../[flags]
        let re_extract = Regex::new(r"^/(.*)/([a-zA-Z]*)(.*)$").ok()?;
        let caps = re_extract.captures(trimmed)?;
        let p = caps.get(1)?.as_str().to_string();
        let f = caps.get(2).map(|m| m.as_str().to_string()).unwrap_or_default();
        let opts = caps.get(3).map(|m| m.as_str()).unwrap_or("");
        (p, f, opts)
    };

    let mut boards = None;
    let mut excludes = None;
    let mut sites = None;
    let mut mask = 0;
    let mut hide = true;
    let mut highlight = None;
    let mut fields = vec![default_field];

    for part in options_part.split(';') {
        let opt = part.trim();
        if opt.is_empty() {
            continue;
        }

        if let Some(val) = opt.strip_prefix("boards:") {
            let b_set: HashSet<String> = val.split(',').map(|s| s.trim().trim_matches('/').to_lowercase()).collect();
            boards = Some(b_set);
        } else if let Some(val) = opt.strip_prefix("exclude:") {
            let e_set: HashSet<String> = val.split(',').map(|s| s.trim().trim_matches('/').to_lowercase()).collect();
            excludes = Some(e_set);
        } else if let Some(val) = opt.strip_prefix("sites:").or_else(|| opt.strip_prefix("site:")) {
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
        } else if opt == "notify" {
            hide = false;
        } else if opt == "highlight" {
            hide = false;
            highlight = Some("highlight".to_string());
        } else if let Some(val) = opt.strip_prefix("highlight:") {
            hide = false;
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

    if is_string_field && !trimmed.starts_with('/') {
        Some(FilterRule {
            is_string: true,
            regexp: None,
            string_match: Some(pattern),
            boards,
            excludes,
            sites,
            mask,
            hide,
            highlight,
            fields,
        })
    } else {
        let mut builder = RegexBuilder::new(&pattern);
        if flags.contains('i') {
            builder.case_insensitive(true);
        }
        if flags.contains('m') {
            builder.multi_line(true);
        }
        if flags.contains('s') {
            builder.dot_matches_new_line(true);
        }

        let compiled_re = builder.build().ok()?;
        Some(FilterRule {
            is_string: false,
            regexp: Some(compiled_re),
            string_match: None,
            boards,
            excludes,
            sites,
            mask,
            hide,
            highlight,
            fields,
        })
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
}
