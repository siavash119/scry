use crate::model::api::endpoint::ChanSite;
use crate::model::api::post::Post;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CatalogThread {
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
    pub last_modified: Option<u64>,
    #[serde(default)]
    pub last_replies: Vec<Post>,
    #[serde(skip)]
    pub cached_clean_sub: std::sync::OnceLock<String>,
    #[serde(skip)]
    pub cached_clean_com: std::sync::OnceLock<String>,
    #[serde(skip)]
    pub cached_display_title: std::sync::OnceLock<String>,
}

fn default_name() -> String {
    "Anonymous".to_string()
}

impl CatalogThread {
    pub fn is_sticky(&self) -> bool {
        self.sticky.unwrap_or(0) == 1
    }

    pub fn is_closed(&self) -> bool {
        self.closed.unwrap_or(0) == 1
    }

    pub fn has_file(&self) -> bool {
        self.tim.is_some() && self.ext.is_some() && self.filedeleted.unwrap_or(0) == 0
    }

    pub fn is_spoiler(&self) -> bool {
        self.spoiler.unwrap_or(0) == 1
    }

    pub fn thumbnail_url(&self, site: &ChanSite, board: &str) -> Option<String> {
        let tim = self.tim?;
        if self.is_spoiler() {
            Some(site.spoiler_url(self.custom_spoiler))
        } else {
            Some(site.thumbnail_url(board, tim))
        }
    }

    pub fn image_url(&self, site: &ChanSite, board: &str) -> Option<String> {
        let tim = self.tim?;
        let ext = self.ext.as_deref()?;
        Some(site.image_url(board, tim, ext))
    }

    pub fn clean_sub(&self) -> &str {
        self.cached_clean_sub.get_or_init(|| {
            self.sub.as_deref().map(crate::model::api::clean_html_comment).unwrap_or_default()
        })
    }

    pub fn clean_com(&self) -> &str {
        self.cached_clean_com.get_or_init(|| {
            self.com.as_deref().map(crate::model::api::clean_html_comment).unwrap_or_default()
        })
    }

    pub fn display_title(&self) -> &str {
        self.cached_display_title.get_or_init(|| {
            if let Some(sub) = &self.sub {
                let decoded = crate::model::api::post::decode_html_entities(sub);
                let single_line = decoded.replace("\r\n", " ").replace(['\n', '\r'], " ");
                let collapsed = single_line.split_whitespace().collect::<Vec<_>>().join(" ");
                if !collapsed.is_empty() {
                    return collapsed;
                }
            }
            if let Some(com) = &self.com
                && !com.trim().is_empty()
            {
                let clean = self.clean_com();
                let single_line = clean.replace("\r\n", " ").replace(['\n', '\r'], " ");
                let collapsed = single_line.split_whitespace().collect::<Vec<_>>().join(" ");
                if !collapsed.is_empty() {
                    let char_count = collapsed.chars().count();
                    return if char_count > 36 {
                        let truncated: String = collapsed.chars().take(36).collect();
                        format!("{}…", truncated.trim_end())
                    } else {
                        collapsed
                    };
                }
            }
            format!("#{}", self.no)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogPage {
    pub page: u32,
    pub threads: Vec<CatalogThread>,
}

pub type CatalogResponse = Vec<CatalogPage>;

pub trait CatalogExt {
    fn all_threads(&self) -> Vec<&CatalogThread>;
    fn find_thread(&self, thread_no: u64) -> Option<&CatalogThread>;
}

impl CatalogExt for [CatalogPage] {
    fn all_threads(&self) -> Vec<&CatalogThread> {
        self.iter().flat_map(|page| &page.threads).collect()
    }

    fn find_thread(&self, thread_no: u64) -> Option<&CatalogThread> {
        self.iter()
            .flat_map(|page| &page.threads)
            .find(|t| t.no == thread_no)
    }
}
