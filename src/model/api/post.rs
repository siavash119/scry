use crate::model::api::endpoint::ChanSite;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Post {
    pub no: u64,
    #[serde(default)]
    pub resto: u64,
    #[serde(default)]
    pub sticky: Option<u8>,
    #[serde(default)]
    pub closed: Option<u8>,
    #[serde(default)]
    pub now: Option<String>,
    pub time: u64,
    #[serde(default = "default_name")]
    pub name: String,
    #[serde(default)]
    pub trip: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub capcode: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub country_name: Option<String>,
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub com: Option<String>,
    #[serde(default)]
    pub tim: Option<u64>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub ext: Option<String>,
    #[serde(default)]
    pub fsize: Option<u64>,
    #[serde(default)]
    pub md5: Option<String>,
    #[serde(default)]
    pub w: Option<u32>,
    #[serde(default)]
    pub h: Option<u32>,
    #[serde(default)]
    pub tn_w: Option<u32>,
    #[serde(default)]
    pub tn_h: Option<u32>,
    #[serde(default)]
    pub filedeleted: Option<u8>,
    #[serde(default)]
    pub spoiler: Option<u8>,
    #[serde(default)]
    pub custom_spoiler: Option<u8>,
    #[serde(default)]
    pub omitted_posts: Option<u32>,
    #[serde(default)]
    pub omitted_images: Option<u32>,
    #[serde(default)]
    pub replies: Option<u32>,
    #[serde(default)]
    pub images: Option<u32>,
    #[serde(default)]
    pub bumplimit: Option<u8>,
    #[serde(default)]
    pub imagelimit: Option<u8>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub semantic_url: Option<String>,
    #[serde(default)]
    pub since4pass: Option<u32>,
    #[serde(default)]
    pub unique_ips: Option<u32>,
}

fn default_name() -> String {
    "Anonymous".to_string()
}

impl Post {
    /// True if post is the Original Post (resto == 0).
    pub fn is_op(&self) -> bool {
        self.resto == 0
    }

    /// True if post is sticky.
    pub fn is_sticky(&self) -> bool {
        self.sticky.unwrap_or(0) == 1
    }

    /// True if thread is closed.
    pub fn is_closed(&self) -> bool {
        self.closed.unwrap_or(0) == 1
    }

    /// True if post contains an uploaded image/file.
    pub fn has_file(&self) -> bool {
        self.tim.is_some() && self.ext.is_some() && self.filedeleted.unwrap_or(0) == 0
    }

    /// True if the post file is a video format (e.g. .webm or .mp4).
    pub fn is_video(&self) -> bool {
        self.ext
            .as_deref()
            .map(|e| e.eq_ignore_ascii_case(".webm") || e.eq_ignore_ascii_case(".mp4"))
            .unwrap_or(false)
    }

    /// True if the post file is specifically a WebM.
    pub fn is_webm(&self) -> bool {
        self.ext
            .as_deref()
            .map(|e| e.eq_ignore_ascii_case(".webm"))
            .unwrap_or(false)
    }

    /// True if post file is flagged as a spoiler.
    pub fn is_spoiler(&self) -> bool {
        self.spoiler.unwrap_or(0) == 1
    }

    /// Full-size file URL on the specified site.
    pub fn image_url(&self, site: &ChanSite, board: &str) -> Option<String> {
        let tim = self.tim?;
        let ext = self.ext.as_deref()?;
        Some(site.image_url(board, tim, ext))
    }

    /// Thumbnail image URL on the specified site.
    pub fn thumbnail_url(&self, site: &ChanSite, board: &str) -> Option<String> {
        let tim = self.tim?;
        if self.is_spoiler() {
            Some(site.spoiler_url(self.custom_spoiler))
        } else {
            Some(site.thumbnail_url(board, tim))
        }
    }

    /// Country flag icon URL if present.
    pub fn flag_url(&self, site: &ChanSite) -> Option<String> {
        self.country.as_deref().map(|code| site.country_flag_url(code))
    }

    /// Extracts referenced reply post IDs from HTML comment (e.g. `>>100000000` or `&gt;&gt;100000000`).
    pub fn extract_reply_quotes(&self) -> Vec<u64> {
        let Some(comment) = &self.com else { return Vec::new(); };
        let mut quotes = Vec::new();

        // 1. Scan for &gt;&gt;12345678
        let mut remainder = comment.as_str();
        while let Some(pos) = remainder.find("&gt;&gt;") {
            let after = &remainder[pos + 8..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(num) = digits.parse::<u64>()
                && !quotes.contains(&num)
            {
                quotes.push(num);
            }
            remainder = after;
        }

        // 2. Scan for >>12345678
        let mut remainder = comment.as_str();
        while let Some(pos) = remainder.find(">>") {
            let after = &remainder[pos + 2..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty()
                && let Ok(num) = digits.parse::<u64>()
                && !quotes.contains(&num)
            {
                quotes.push(num);
            }
            remainder = after;
        }

        quotes
    }

    /// Strips HTML tags and unescapes basic HTML entities for plaintext rendering.
    pub fn clean_comment(&self) -> String {
        let Some(raw) = &self.com else { return String::new(); };

        let mut out = String::with_capacity(raw.len());
        let mut in_tag = false;

        for ch in raw.chars() {
            if ch == '<' {
                in_tag = true;
            } else if ch == '>' {
                in_tag = false;
            } else if !in_tag {
                out.push(ch);
            }
        }

        // Replace basic HTML entities
        out.replace("&gt;", ">")
            .replace("&lt;", "<")
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&#039;", "'")
            .replace("<br>", "\n")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub posts: Vec<Post>,
}

impl Thread {
    /// Returns the OP (Original Post) of the thread.
    pub fn op(&self) -> Option<&Post> {
        self.posts.first().filter(|p| p.is_op())
    }

    /// Returns all reply posts (excluding OP).
    pub fn replies(&self) -> &[Post] {
        if self.posts.is_empty() {
            &[]
        } else {
            &self.posts[1..]
        }
    }

    /// Total number of replies.
    pub fn total_replies(&self) -> usize {
        self.posts.len().saturating_sub(1)
    }

    /// Total number of images in thread.
    pub fn total_images(&self) -> usize {
        self.posts.iter().filter(|p| p.has_file()).count()
    }

    /// Finds a specific post by post number.
    pub fn find_post(&self, no: u64) -> Option<&Post> {
        self.posts.iter().find(|p| p.no == no)
    }
}
