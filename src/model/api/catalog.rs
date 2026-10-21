use crate::model::api::endpoint::ChanSite;
use crate::model::api::post::Post;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

    /// Loads thumbnail from local archive folder without mixed remote content.
    pub fn local_or_remote_thumbnail_url(
        &self,
        _site: &ChanSite,
        board: &str,
        storage_dir: &std::path::Path,
    ) -> Option<String> {
        if !self.has_file() {
            return None;
        }
        let tim = self.tim.unwrap_or(self.no);
        let clean_board = board.trim_matches('/').to_lowercase();
        let thumb_dir = crate::model::api::client::thread_thumbnails_dir(storage_dir, &clean_board, self.no);
        let jpg_thumb = thumb_dir.join(format!("{}s.jpg", tim));
        let png_thumb = thumb_dir.join(format!("{}s.png", tim));
        let legacy_thumb = crate::model::api::client::thread_archive_dir(storage_dir, &clean_board, self.no)
            .join(format!("{}s.jpg", tim));

        let local_file = if jpg_thumb.exists() && jpg_thumb.metadata().map(|m| m.len() > 0).unwrap_or(false) {
            jpg_thumb
        } else if png_thumb.exists() && png_thumb.metadata().map(|m| m.len() > 0).unwrap_or(false) {
            png_thumb
        } else if legacy_thumb.exists() && legacy_thumb.metadata().map(|m| m.len() > 0).unwrap_or(false) {
            legacy_thumb
        } else {
            let _ = std::fs::create_dir_all(&thumb_dir);
            jpg_thumb
        };

        Some(crate::model::api::post::path_to_archive_url(&local_file))
    }

    /// Loads full-size image from local archive folder without mixed remote content.
    pub fn local_or_remote_image_url(
        &self,
        _site: &ChanSite,
        board: &str,
        storage_dir: &std::path::Path,
    ) -> Option<String> {
        if !self.has_file() {
            return None;
        }
        let tim = self.tim.unwrap_or(self.no);
        let clean_board = board.trim_matches('/').to_lowercase();
        let thread_dir = crate::model::api::client::thread_archive_dir(storage_dir, &clean_board, self.no);

        let ext = self.ext.as_deref().unwrap_or(".jpg");
        let clean_ext = if ext.starts_with('.') { ext.to_string() } else { format!(".{}", ext) };
        let candidate = thread_dir.join(format!("{}{}", tim, clean_ext));
        let _ = std::fs::create_dir_all(&thread_dir);

        Some(crate::model::api::post::path_to_archive_url(&candidate))
    }

    pub fn display_title(&self) -> String {
        if let Some(sub) = &self.sub && !sub.trim().is_empty() {
            sub.clone()
        } else if let Some(com) = &self.com && !com.trim().is_empty() {
            let clean = Post {
                no: self.no,
                resto: 0,
                sticky: None,
                closed: None,
                now: None,
                time: self.time,
                name: self.name.clone(),
                trip: None,
                id: None,
                capcode: None,
                country: None,
                country_name: None,
                sub: None,
                com: Some(com.clone()),
                tim: None,
                filename: None,
                ext: None,
                fsize: None,
                md5: None,
                w: None,
                h: None,
                tn_w: None,
                tn_h: None,
                filedeleted: None,
                spoiler: None,
                custom_spoiler: None,
                omitted_posts: None,
                omitted_images: None,
                replies: None,
                images: None,
                bumplimit: None,
                imagelimit: None,
                tag: None,
                semantic_url: None,
                since4pass: None,
                unique_ips: None,
            }.clean_comment();
            let truncated: String = clean.chars().take(60).collect();
            if clean.chars().count() > 60 {
                format!("{}...", truncated)
            } else {
                truncated
            }
        } else {
            format!("Thread #{}", self.no)
        }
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
