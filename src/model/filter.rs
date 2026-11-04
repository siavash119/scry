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

impl std::str::FromStr for FilterField {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "general" => Ok(Self::General),
            "postid" | "post" | "postnumber" | "no" => Ok(Self::PostID),
            "name" => Ok(Self::Name),
            "uniqueid" | "id" => Ok(Self::UniqueID),
            "tripcode" | "trip" => Ok(Self::Tripcode),
            "capcode" => Ok(Self::Capcode),
            "pass" => Ok(Self::Pass),
            "subject" | "sub" => Ok(Self::Subject),
            "comment" | "com" => Ok(Self::Comment),
            "flag" => Ok(Self::Flag),
            "filename" | "file" => Ok(Self::Filename),
            "dimensions" | "dim" => Ok(Self::Dimensions),
            "filesize" | "size" => Ok(Self::Filesize),
            "md5" => Ok(Self::MD5),
            _ => Err(()),
        }
    }
}

impl FilterField {
    pub fn parse(s: &str) -> Option<Self> {
        s.parse().ok()
    }
}

#[derive(Debug, Clone)]
pub struct FilterRule {
    pub is_string: bool,
    pub regexp: Option<Regex>,
    pub string_match: Option<String>,
    pub boards: Option<HashSet<String>>,
    pub excludes: Option<HashSet<String>>,
    pub mask: u8, // 1: skip OP, 2: skip replies, 4: skip with file, 8: skip without file
    pub hide: bool,
    pub highlight: Option<String>,
    pub fields: Vec<FilterField>,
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

        // 2. Check boards
        let clean_board = board.trim_matches('/').to_lowercase();
        if let Some(ref excludes) = self.excludes
            && excludes.contains(&clean_board) {
                return false;
            }
        if let Some(ref boards) = self.boards
            && !boards.contains(&clean_board) && !boards.contains("*") {
                return false;
            }

        // 3. Match fields
        for field in &self.fields {
            if self.match_field(field, post) {
                return true;
            }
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

        let val_opt: Option<String> = match field {
            FilterField::General => unreachable!(),
            FilterField::PostID => Some(post.no.to_string()),
            FilterField::Name => Some(post.clean_name()),
            FilterField::UniqueID => post.id.clone(),
            FilterField::Tripcode => post.trip.clone(),
            FilterField::Capcode => post.capcode.clone(),
            FilterField::Pass => post.since4pass.map(|p| p.to_string()),
            FilterField::Subject => post.clean_sub(),
            FilterField::Comment => post.clean_com(),
            FilterField::Flag => post.country.clone().or_else(|| post.country_name.clone()),
            FilterField::Filename => post.filename.clone(),
            FilterField::Dimensions => {
                if let (Some(w), Some(h)) = (post.w, post.h) {
                    Some(format!("{}x{}", w, h))
                } else {
                    None
                }
            }
            FilterField::Filesize => post.fsize.map(|s| s.to_string()),
            FilterField::MD5 => post.md5.clone(),
        };

        let val = match val_opt {
            Some(v) => v,
            None => return false,
        };

        if self.is_string {
            if let Some(ref target) = self.string_match {
                return val.trim() == target.trim();
            }
        } else if let Some(ref re) = self.regexp {
            return re.is_match(&val);
        }

        false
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
}
