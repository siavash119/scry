use crate::model::api::endpoint::{ChanSite, SiteId};
use crate::model::api::index::PageThread;
use crate::model::api::post::{MediaRef, Post, sanitize_media_stem_component};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};

fn is_none<T>(v: &Option<T>) -> bool {
    v.is_none()
}

fn is_false(v: &bool) -> bool {
    !*v
}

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
    #[serde(default, skip_serializing_if = "is_none")]
    pub site_id: Option<SiteId>,
    #[serde(default, skip_serializing_if = "is_none")]
    pub origin_board: Option<String>,
    #[serde(default, skip_serializing_if = "is_none")]
    pub thumb_stem_override: Option<String>,
    #[serde(default, skip_serializing_if = "is_none")]
    pub thumb_url_override: Option<String>,
    #[serde(default, skip_serializing_if = "is_none")]
    pub image_url_override: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_archive_url: bool,
    #[serde(default, skip_serializing_if = "is_none")]
    pub thumb: Option<MediaRef>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub time_is_bump_fallback: bool,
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
        (self.thumb_stem_override.is_some() || (self.tim.is_some() && self.ext.is_some()))
            && self.filedeleted.unwrap_or(0) == 0
    }

    pub fn is_spoiler(&self) -> bool {
        self.spoiler.unwrap_or(0) == 1
    }

    pub fn effective_board<'a>(&'a self, fallback_board: &'a str) -> &'a str {
        self.origin_board
            .as_deref()
            .filter(|b| !b.is_empty())
            .unwrap_or(fallback_board)
    }

    pub fn thumb_stem(&self) -> Option<String> {
        if let Some(ref stem) = self.thumb_stem_override
            && !stem.trim().is_empty()
        {
            return Some(sanitize_media_stem_component(stem, "thumb"));
        }
        self.tim.map(|t| format!("{t}s"))
    }

    pub fn thumb_ref(&self, fallback_board: &str) -> MediaRef {
        if let Some(ref existing) = self.thumb
            && !existing.is_empty()
        {
            return existing.clone();
        }
        let Some(stem) = self.thumb_stem() else {
            return MediaRef::Empty;
        };
        MediaRef::CatalogThumbnail {
            site: self.site_id.clone(),
            board: self.effective_board(fallback_board).trim_matches('/').to_lowercase(),
            thread_no: self.no,
            post_time: self.time,
            thumb_stem: stem,
        }
    }

    pub fn thumbnail_url(&self, site: &ChanSite, board: &str) -> Option<String> {
        if let Some(ref u) = self.thumb_url_override
            && !u.is_empty()
        {
            return if self.is_archive_url {
                site.resolve_external_archive_media_url(u)
            } else {
                site.resolve_media_or_static_url(u)
            };
        }
        let tim = self.tim?;
        let eff_b = self.effective_board(board);
        if self.is_spoiler() {
            Some(site.spoiler_url(self.custom_spoiler))
        } else {
            Some(site.thumbnail_url(eff_b, tim))
        }
    }

    pub fn image_url(&self, site: &ChanSite, board: &str) -> Option<String> {
        if let Some(ref u) = self.image_url_override
            && !u.is_empty()
        {
            return if self.is_archive_url {
                site.resolve_external_archive_media_url(u)
            } else {
                site.resolve_media_or_static_url(u)
            };
        }
        let tim = self.tim?;
        let ext = self.ext.as_deref()?;
        Some(site.image_url(self.effective_board(board), tim, ext))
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
                    return collapsed;
                }
            }
            format!("#{}", self.no)
        })
    }

    /// Collision-free `u64` item key across single-board and `MultiBoard` catalog grids.
    pub fn stream_item_key(&self, fallback_board: &str) -> u64 {
        let eff_b = self.effective_board(fallback_board);
        let clean_fb = fallback_board.trim_matches('/');
        if eff_b.eq_ignore_ascii_case(clean_fb) && !clean_fb.contains('+') {
            return scry_core::clamp_stream_item_key(self.no);
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        eff_b.to_ascii_lowercase().hash(&mut hasher);
        self.no.hash(&mut hasher);
        scry_core::clamp_stream_item_key(hasher.finish())
    }

    /// Synthesizes a Board Index [`PageThread`] (OP + `last_replies` preview posts) from this
    /// `CatalogThread`, allowing `4chan` `MultiBoard`s to share a single `catalog.json` pipeline
    /// across both Board Index and Catalog views.
    pub fn to_page_thread(&self, fallback_board: &str) -> PageThread {
        let eff_b = self
            .effective_board(fallback_board)
            .trim_matches('/')
            .to_ascii_lowercase();
        let preview_len = self.last_replies.len() as u32;
        let preview_imgs = self
            .last_replies
            .iter()
            .filter(|r| r.has_file())
            .count() as u32;
        let total_replies = self.replies.unwrap_or(preview_len);
        let total_images = self.images.unwrap_or(preview_imgs);
        let omitted_posts = self
            .omitted_posts
            .unwrap_or_else(|| total_replies.saturating_sub(preview_len));
        let omitted_images = self
            .omitted_images
            .unwrap_or_else(|| total_images.saturating_sub(preview_imgs));

        let mut op = Post {
            no: self.no,
            resto: 0,
            sticky: self.sticky,
            closed: self.closed,
            now: self.now.clone(),
            time: self.time,
            name: self.name.clone(),
            trip: self.trip.clone(),
            id: self.id.clone(),
            capcode: self.capcode.clone(),
            country: self.country.clone(),
            country_name: self.country_name.clone(),
            sub: self.sub.clone(),
            com: self.com.clone(),
            tim: self.tim,
            filename: self.filename.clone(),
            ext: self.ext.clone(),
            fsize: self.fsize,
            md5: self.md5.clone(),
            w: self.w,
            h: self.h,
            tn_w: self.tn_w,
            tn_h: self.tn_h,
            filedeleted: self.filedeleted,
            spoiler: self.spoiler,
            custom_spoiler: self.custom_spoiler,
            omitted_posts: (omitted_posts > 0).then_some(omitted_posts),
            omitted_images: (omitted_images > 0).then_some(omitted_images),
            replies: Some(total_replies),
            images: Some(total_images),
            bumplimit: self.bumplimit,
            imagelimit: self.imagelimit,
            tag: self.tag.clone(),
            semantic_url: self.semantic_url.clone(),
            site_id: self.site_id.clone(),
            origin_board: (!eff_b.is_empty()).then(|| eff_b.clone()),
            ..Default::default()
        };
        if let Some(ref sid) = self.site_id {
            op.stamp_context(sid, &eff_b, self.no);
        } else if op.attachments.is_empty() && op.has_file() {
            op.attachments = op.effective_attachments().into_owned();
        }

        let mut posts = Vec::with_capacity(1 + self.last_replies.len());
        posts.push(op);
        for mut reply in self.last_replies.clone() {
            if reply.resto == 0 {
                reply.resto = self.no;
            }
            if reply.origin_board.is_none() && !eff_b.is_empty() {
                reply.origin_board = Some(eff_b.clone());
            }
            if let Some(ref sid) = self.site_id {
                reply.stamp_context(sid, &eff_b, self.no);
            }
            posts.push(reply);
        }
        PageThread::new(posts)
    }

    /// Projects a Board Index [`PageThread`] into a [`CatalogThread`] (used when projecting
    /// LynxChan `/overboard/1.json` or `/sfw/1.json` into Catalog view).
    pub fn from_page_thread(pt: &PageThread, fallback_board: &str) -> Option<Self> {
        let op = pt.op()?;
        let eff_b = op
            .effective_board(fallback_board)
            .trim_matches('/')
            .to_ascii_lowercase();
        let last_bump = pt
            .posts
            .iter()
            .map(|p| p.time)
            .max()
            .unwrap_or(op.time);
        let first_att = op.attachments.first();
        let thumb_stem_override = first_att.map(|a| a.thumb_stem());
        let thumb_url_override = first_att
            .and_then(|a| a.remote_thumb_url.clone())
            .or_else(|| op.archive_thumb_url.clone());
        let image_url_override = first_att
            .and_then(|a| a.remote_url.clone())
            .or_else(|| op.archive_media_url.clone());
        let is_archive_url = first_att.is_some_and(|a| a.is_archive_url)
            || op.archive_media_url.is_some()
            || op.archive_thumb_url.is_some()
            || op.archive_source_domain.is_some();
        let thumb = thumb_stem_override.as_ref().map(|stem| MediaRef::CatalogThumbnail {
            site: op.site_id.clone(),
            board: eff_b.clone(),
            thread_no: op.no,
            post_time: op.time,
            thumb_stem: stem.clone(),
        });
        Some(Self {
            no: op.no,
            resto: 0,
            sticky: op.sticky,
            closed: op.closed,
            now: op.now.clone(),
            time: op.time,
            name: op.name.clone(),
            trip: op.trip.clone(),
            id: op.id.clone(),
            capcode: op.capcode.clone(),
            country: op.country.clone(),
            country_name: op.country_name.clone(),
            sub: op.sub.clone(),
            com: op.com.clone(),
            tim: op.tim,
            filename: op.filename.clone(),
            ext: op.ext.clone(),
            fsize: op.fsize,
            md5: op.md5.clone(),
            w: op.w,
            h: op.h,
            tn_w: op.tn_w,
            tn_h: op.tn_h,
            filedeleted: op.filedeleted,
            spoiler: op.spoiler,
            custom_spoiler: op.custom_spoiler,
            omitted_posts: op.omitted_posts,
            omitted_images: op.omitted_images,
            replies: op.replies,
            images: op.images,
            bumplimit: op.bumplimit,
            imagelimit: op.imagelimit,
            tag: op.tag.clone(),
            semantic_url: op.semantic_url.clone(),
            last_modified: Some(last_bump),
            last_replies: pt.replies().to_vec(),
            site_id: op.site_id.clone(),
            origin_board: (!eff_b.is_empty()).then_some(eff_b),
            thumb_stem_override,
            thumb_url_override,
            image_url_override,
            is_archive_url,
            thumb,
            time_is_bump_fallback: false,
            ..Default::default()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_thread_thumb_stem_sanitizes_traversal_override() {
        let ct = CatalogThread {
            thumb_stem_override: Some("../../etc/passwd".to_string()),
            ..Default::default()
        };
        let stem = ct.thumb_stem().expect("sanitized stem");
        assert!(
            !stem.contains('/') && !stem.contains('\\') && !stem.contains(".."),
            "thumb_stem must not allow path traversal: {stem:?}"
        );
    }
}
