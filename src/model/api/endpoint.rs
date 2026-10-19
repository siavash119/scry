use serde::{Deserialize, Serialize};

/// Configurable endpoint and URL resolver for imageboards.
/// Default implementation provides 4chan (https://github.com/4chan/4chan-API),
/// but custom URLs can be configured to support other boards (Rule 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChanSite {
    pub name: String,
    pub api_base: String,
    pub image_base: String,
    pub static_base: String,
}

impl Default for ChanSite {
    fn default() -> Self {
        Self::four_chan()
    }
}

impl ChanSite {
    /// Standard 4chan endpoint configuration.
    pub fn four_chan() -> Self {
        Self {
            name: "4chan".to_string(),
            api_base: "https://a.4cdn.org".to_string(),
            image_base: "https://i.4cdn.org".to_string(),
            static_base: "https://s.4cdn.org".to_string(),
        }
    }

    /// Flexible site constructor for alternative imageboards (e.g. 8chan/vichan/lynxchan).
    pub fn custom(name: impl Into<String>, api_base: impl Into<String>, image_base: impl Into<String>, static_base: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            api_base: api_base.into().trim_end_matches('/').to_string(),
            image_base: image_base.into().trim_end_matches('/').to_string(),
            static_base: static_base.into().trim_end_matches('/').to_string(),
        }
    }

    /// URL for boards list endpoint: `/boards.json`
    pub fn boards_url(&self) -> String {
        format!("{}/boards.json", self.api_base)
    }

    /// URL for catalog endpoint: `/{board}/catalog.json`
    pub fn catalog_url(&self, board: &str) -> String {
        format!("{}/{}/catalog.json", self.api_base, board.trim_matches('/'))
    }

    /// URL for threads index endpoint: `/{board}/threads.json`
    pub fn threads_url(&self, board: &str) -> String {
        format!("{}/{}/threads.json", self.api_base, board.trim_matches('/'))
    }

    /// URL for a single index page: `/{board}/{page}.json` (e.g. page 1 is `1.json`)
    pub fn index_page_url(&self, board: &str, page: u32) -> String {
        format!("{}/{}/{}.json", self.api_base, board.trim_matches('/'), page)
    }

    /// URL for a full thread endpoint: `/{board}/thread/{thread_no}.json`
    pub fn thread_url(&self, board: &str, thread_no: u64) -> String {
        format!("{}/{}/thread/{}.json", self.api_base, board.trim_matches('/'), thread_no)
    }

    /// URL for the archive endpoint: `/{board}/archive.json`
    pub fn archive_url(&self, board: &str) -> String {
        format!("{}/{}/archive.json", self.api_base, board.trim_matches('/'))
    }

    /// URL for full-size uploaded image: `/{board}/{tim}{ext}`
    pub fn image_url(&self, board: &str, tim: u64, ext: &str) -> String {
        let clean_ext = if ext.starts_with('.') { ext.to_string() } else { format!(".{}", ext) };
        format!("{}/{}/{}{}", self.image_base, board.trim_matches('/'), tim, clean_ext)
    }

    /// URL for thumbnail image: `/{board}/{tim}s.jpg`
    pub fn thumbnail_url(&self, board: &str, tim: u64) -> String {
        format!("{}/{}/{}s.jpg", self.image_base, board.trim_matches('/'), tim)
    }

    /// URL for spoiler placeholder image.
    pub fn spoiler_url(&self, custom_spoiler: Option<u8>) -> String {
        if let Some(cs) = custom_spoiler && cs > 0 {
            format!("{}/image/spoiler-{}.png", self.static_base, cs)
        } else {
            format!("{}/image/spoiler.png", self.static_base)
        }
    }

    /// URL for country flag icon.
    pub fn country_flag_url(&self, country_code: &str) -> String {
        format!("{}/image/country/{}.gif", self.static_base, country_code.to_lowercase())
    }
}
