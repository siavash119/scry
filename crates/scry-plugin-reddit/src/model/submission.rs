//! [`RedditSubmission`], media shapes (direct image, multi-image gallery, `v.redd.it` video,
//! crosspost, external link), and Reddit JSON `Listing` parsing.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditGalleryItem {
    pub media_id: String,
    pub url: String,
    pub thumb_url: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub caption: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditCrosspost {
    pub id: String,
    pub subreddit: String,
    pub author: String,
    pub title: String,
    pub permalink: String,
    pub score: i64,
    pub num_comments: u64,
    pub created_utc: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RedditMediaKind {
    SelfText,
    Image {
        url: String,
        thumb_url: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
    },
    Gallery {
        items: Vec<RedditGalleryItem>,
    },
    Video {
        fallback_url: String,
        dash_url: Option<String>,
        #[serde(default)]
        hls_url: Option<String>,
        poster_url: Option<String>,
        duration_secs: Option<u32>,
        width: Option<u32>,
        height: Option<u32>,
    },
    ExternalLink {
        url: String,
        domain: String,
        thumb_url: Option<String>,
    },
}

/// A top-level Reddit submission (thread starter) appearing in listings, profiles, search results,
/// and at the root of a comment thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditSubmission {
    pub id: String,
    pub fullname: String,
    pub subreddit: String,
    pub author: String,
    pub title: String,
    pub selftext: String,
    pub permalink: String,
    pub url: String,
    pub domain: String,
    pub score: i64,
    pub num_comments: u64,
    pub created_utc: i64,
    pub flair_text: Option<String>,
    pub over_18: bool,
    pub spoiler: bool,
    pub stickied: bool,
    pub locked: bool,
    pub archived: bool,
    pub media: RedditMediaKind,
    pub crosspost: Option<RedditCrosspost>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditListingPage {
    pub submissions: Vec<RedditSubmission>,
    pub after: Option<String>,
    pub before: Option<String>,
}

fn clean_opt_url(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.starts_with("http://") || s.starts_with("https://") {
        Some(scry_core::decode_html_entities(s))
    } else {
        None
    }
}

fn extract_preview_image(d: &Value) -> (Option<String>, Option<u32>, Option<u32>) {
    let img = d
        .get("preview")
        .and_then(|p| p.get("images"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|first| first.get("source"));
    let url = clean_opt_url(img.and_then(|s| s.get("url")).and_then(Value::as_str));
    let w = img
        .and_then(|s| s.get("width"))
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let h = img
        .and_then(|s| s.get("height"))
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    (url, w, h)
}

fn extract_gallery_items(d: &Value) -> Vec<RedditGalleryItem> {
    let Some(order) = d
        .get("gallery_data")
        .and_then(|g| g.get("items"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let Some(meta_map) = d.get("media_metadata").and_then(Value::as_object) else {
        return Vec::new();
    };

    let mut items = Vec::new();
    for entry in order {
        let Some(media_id) = entry.get("media_id").and_then(Value::as_str) else {
            continue;
        };
        let caption = entry
            .get("caption")
            .and_then(Value::as_str)
            .map(scry_core::decode_html_entities)
            .filter(|s| !s.trim().is_empty());
        let Some(meta) = meta_map.get(media_id) else {
            continue;
        };
        let s_obj = meta.get("s");
        let is_animated = meta
            .get("e")
            .and_then(Value::as_str)
            .is_some_and(|e| e.eq_ignore_ascii_case("AnimatedImage"));
        let full_url = clean_opt_url(
            s_obj
                .and_then(|s| {
                    if is_animated {
                        s.get("gif").or_else(|| s.get("u"))
                    } else {
                        s.get("u").or_else(|| s.get("gif"))
                    }
                })
                .and_then(Value::as_str),
        );
        let Some(url) = full_url else {
            continue;
        };
        let thumb_url = meta
            .get("p")
            .and_then(Value::as_array)
            .and_then(|arr| arr.last())
            .and_then(|p| clean_opt_url(p.get("u").and_then(Value::as_str)))
            .or_else(|| Some(url.clone()));
        let width = s_obj
            .and_then(|s| s.get("x"))
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        let height = s_obj
            .and_then(|s| s.get("y"))
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        items.push(RedditGalleryItem {
            media_id: media_id.to_string(),
            url,
            thumb_url,
            width,
            height,
            caption,
        });
    }
    items
}

fn is_direct_image_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let without_query = lower.split('?').next().unwrap_or(&lower);
    without_query.ends_with(".jpg")
        || without_query.ends_with(".jpeg")
        || without_query.ends_with(".png")
        || without_query.ends_with(".gif")
        || without_query.ends_with(".webp")
}

/// Returns `true` when `url` points to an animated GIF or Giphy media asset.
pub fn is_gif_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let without_query = lower.split('?').next().unwrap_or(&lower);
    without_query.ends_with(".gif") || resolve_giphy_urls(url).is_some()
}

/// Returns `true` when `url` points to an adaptive streaming manifest (`.mpd` DASH or `.m3u8` HLS)
/// whose video and audio tracks must be muxed by an external player (`mpv`) or `yt-dlp` rather
/// than downloaded as a raw single-file HTTP asset.
pub fn is_streaming_video_manifest_url(url: &str) -> bool {
    let path_only = url
        .split('?')
        .next()
        .unwrap_or(url)
        .split('#')
        .next()
        .unwrap_or(url);
    let lower = path_only.to_ascii_lowercase();
    lower.ends_with(".mpd") || lower.ends_with(".m3u8")
}

/// Resolves the best audio-bearing playback URL for a [`RedditMediaKind::Video`] attachment.
///
/// Reddit's `fallback_url` (`https://v.redd.it/<id>/DASH_720.mp4?source=fallback`) is a
/// video-only DASH track; audio is carried in a separate stream referenced by `dash_url`
/// (`DASHPlaylist.mpd`) or `hls_url` (`HLSPlaylist.m3u8`). Prefer `dash_url`, then `hls_url`,
/// then a derived `https://v.redd.it/<id>/DASHPlaylist.mpd` when `fallback_url` is a bare
/// `v.redd.it/<id>/DASH_*` or `CMAF_*` video-only track (e.g. from older SQLite cache rows or
/// HTML scrapes), and finally `fallback_url`.
pub fn preferred_reddit_video_playback_url(
    fallback_url: &str,
    dash_url: Option<&str>,
    hls_url: Option<&str>,
) -> String {
    if let Some(u) = dash_url.map(str::trim).filter(|s| !s.is_empty()) {
        return u.to_string();
    }
    if let Some(u) = hls_url.map(str::trim).filter(|s| !s.is_empty()) {
        return u.to_string();
    }
    if let Ok(parsed) = url::Url::parse(fallback_url.trim())
        && parsed
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case("v.redd.it"))
    {
        let mut segments = parsed.path_segments().into_iter().flatten();
        if let (Some(video_id), Some(file_seg)) = (segments.next(), segments.next()) {
            let lower_seg = file_seg.to_ascii_lowercase();
            if !video_id.is_empty()
                && (lower_seg.starts_with("dash_") || lower_seg.starts_with("cmaf_"))
            {
                return format!("https://v.redd.it/{video_id}/DASHPlaylist.mpd");
            }
        }
    }
    fallback_url.to_string()
}

/// Resolves Imgur `.gifv` page URLs (`i.imgur.com/<id>.gifv`, `imgur.com/<id>.gifv`,
/// `m.imgur.com/<id>.gifv`) into their direct playable `.mp4` stream URL
/// (`https://i.imgur.com/<id>.mp4`).
pub fn resolve_imgur_gifv_mp4(raw_url: &str) -> Option<String> {
    let parsed = url::Url::parse(raw_url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "i.imgur.com"
        && host != "imgur.com"
        && host != "www.imgur.com"
        && host != "m.imgur.com"
    {
        return None;
    }
    let path = parsed.path().trim_matches('/');
    if path.contains('/') {
        return None;
    }
    let (stem, ext) = path.rsplit_once('.')?;
    if !ext.eq_ignore_ascii_case("gifv")
        || stem.is_empty()
        || !stem.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(format!("https://i.imgur.com/{stem}.mp4"))
}

/// Returns `true` when `raw_url` points to a RedGIFs watch/iframe video page (`redgifs.com/watch/...`).
pub fn is_redgifs_video_url(raw_url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw_url.trim()) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host_lower = host.to_ascii_lowercase();
    let is_redgifs = host_lower == "redgifs.com" || host_lower.ends_with(".redgifs.com");
    if !is_redgifs {
        return false;
    }
    let path = parsed.path().trim_matches('/');
    path.starts_with("watch/") || path.starts_with("ifr/")
}

/// Resolves Giphy page/embed/CDN URLs (`giphy.com/gifs/...-<id>`, `giphy.com/embed/<id>`,
/// `media*.giphy.com/media/<id>/...`, `i.giphy.com/<id>.gif`) into `(full_gif_url, thumb_gif_url)`.
pub fn resolve_giphy_urls(raw_url: &str) -> Option<(String, String)> {
    let parsed = url::Url::parse(raw_url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let is_giphy = host == "giphy.com"
        || host == "www.giphy.com"
        || host == "i.giphy.com"
        || host == "media.giphy.com"
        || (host.starts_with("media") && host.ends_with(".giphy.com"));
    if !is_giphy {
        return None;
    }
    let segs: Vec<&str> = parsed
        .path_segments()?
        .filter(|s| !s.is_empty())
        .collect();
    let raw_id = match segs.as_slice() {
        ["gifs", slug_and_id, ..] | ["clips", slug_and_id, ..] => {
            slug_and_id.rsplit('-').next().unwrap_or(slug_and_id)
        }
        ["embed", id, ..] => id,
        ["media", maybe_v, id, ..] if maybe_v.starts_with('v') && maybe_v.len() <= 4 => id,
        ["media", id, ..] => id,
        [file] if host == "i.giphy.com" => file.strip_suffix(".gif").unwrap_or(file),
        _ => return None,
    };
    let id = raw_id.trim().trim_end_matches(".gif");
    if id.len() < 4 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    Some((
        format!("https://media.giphy.com/media/{id}/giphy.gif"),
        format!("https://media.giphy.com/media/{id}/200w.gif"),
    ))
}

impl RedditSubmission {
    /// Parses a Reddit `t3` submission JSON `data` object cleanly without panicking.
    pub fn from_json_data(d: &Value) -> Option<Self> {
        let id = d.get("id").and_then(Value::as_str)?.trim().to_string();
        if id.is_empty() {
            return None;
        }
        let fullname = d
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("t3_{id}"));
        let subreddit = d
            .get("subreddit")
            .and_then(Value::as_str)
            .unwrap_or("all")
            .to_string();
        let author = d
            .get("author")
            .and_then(Value::as_str)
            .unwrap_or("[deleted]")
            .to_string();
        let title = scry_core::decode_html_entities(
            d.get("title").and_then(Value::as_str).unwrap_or(""),
        );
        let selftext = scry_core::decode_html_entities(
            d.get("selftext").and_then(Value::as_str).unwrap_or(""),
        );
        let permalink = d
            .get("permalink")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("/r/{subreddit}/comments/{id}/"));
        let url = clean_opt_url(d.get("url").and_then(Value::as_str))
            .unwrap_or_else(|| format!("https://www.reddit.com{permalink}"));
        let domain = d
            .get("domain")
            .and_then(Value::as_str)
            .unwrap_or("reddit.com")
            .to_string();
        let score = d.get("score").and_then(Value::as_i64).unwrap_or(0);
        let num_comments = d.get("num_comments").and_then(Value::as_u64).unwrap_or(0);
        let created_utc = d
            .get("created_utc")
            .and_then(Value::as_f64)
            .map(|v| v as i64)
            .or_else(|| d.get("created_utc").and_then(Value::as_i64))
            .unwrap_or(0);
        let flair_text = d
            .get("link_flair_text")
            .and_then(Value::as_str)
            .map(scry_core::decode_html_entities)
            .filter(|s| !s.trim().is_empty());
        let over_18 = d.get("over_18").and_then(Value::as_bool).unwrap_or(false);
        let spoiler = d.get("spoiler").and_then(Value::as_bool).unwrap_or(false);
        let stickied = d.get("stickied").and_then(Value::as_bool).unwrap_or(false);
        let locked = d.get("locked").and_then(Value::as_bool).unwrap_or(false);
        let archived = d.get("archived").and_then(Value::as_bool).unwrap_or(false);
        let is_self = d.get("is_self").and_then(Value::as_bool).unwrap_or(false);
        let is_video = d.get("is_video").and_then(Value::as_bool).unwrap_or(false);
        let is_gallery = d.get("is_gallery").and_then(Value::as_bool).unwrap_or(false);

        let (preview_url, preview_w, preview_h) = extract_preview_image(d);
        let thumb_url = clean_opt_url(d.get("thumbnail").and_then(Value::as_str))
            .or_else(|| preview_url.clone());

        // Crosspost extraction
        let crosspost = d
            .get("crosspost_parent_list")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|cp| {
                let cp_id = cp.get("id").and_then(Value::as_str)?.to_string();
                let cp_sub = cp
                    .get("subreddit")
                    .and_then(Value::as_str)
                    .unwrap_or("all")
                    .to_string();
                Some(RedditCrosspost {
                    id: cp_id.clone(),
                    subreddit: cp_sub.clone(),
                    author: cp
                        .get("author")
                        .and_then(Value::as_str)
                        .unwrap_or("[deleted]")
                        .to_string(),
                    title: scry_core::decode_html_entities(
                        cp.get("title").and_then(Value::as_str).unwrap_or(""),
                    ),
                    permalink: cp
                        .get("permalink")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("/r/{cp_sub}/comments/{cp_id}/")),
                    score: cp.get("score").and_then(Value::as_i64).unwrap_or(0),
                    num_comments: cp.get("num_comments").and_then(Value::as_u64).unwrap_or(0),
                    created_utc: cp
                        .get("created_utc")
                        .and_then(Value::as_f64)
                        .map(|v| v as i64)
                        .unwrap_or(0),
                })
            });

        // Media classification (Video, Gallery, SelfText, Image, ExternalLink)
        let crosspost_parent = d
            .get("crosspost_parent_list")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first());
        let reddit_video = d
            .get("secure_media")
            .or_else(|| d.get("media"))
            .and_then(|m| m.get("reddit_video"))
            .or_else(|| {
                crosspost_parent
                    .and_then(|cp| cp.get("secure_media").or_else(|| cp.get("media")))
                    .and_then(|m| m.get("reddit_video"))
            });
        let reddit_video_preview = d
            .get("preview")
            .and_then(|p| p.get("reddit_video_preview"))
            .or_else(|| {
                crosspost_parent
                    .and_then(|cp| cp.get("preview"))
                    .and_then(|p| p.get("reddit_video_preview"))
            });
        let video_from_obj = |rv: Option<&Value>, fallback_default: String, poster: Option<String>| {
            let fallback_url = clean_opt_url(
                rv.and_then(|v| v.get("fallback_url"))
                    .and_then(Value::as_str),
            )
            .unwrap_or(fallback_default);
            let dash_url = clean_opt_url(
                rv.and_then(|v| v.get("dash_url")).and_then(Value::as_str),
            );
            let hls_url = clean_opt_url(
                rv.and_then(|v| v.get("hls_url")).and_then(Value::as_str),
            );
            let duration_secs = rv
                .and_then(|v| v.get("duration"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let width = rv
                .and_then(|v| v.get("width"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .or(preview_w);
            let height = rv
                .and_then(|v| v.get("height"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .or(preview_h);
            RedditMediaKind::Video {
                fallback_url,
                dash_url,
                hls_url,
                poster_url: poster,
                duration_secs,
                width,
                height,
            }
        };
        let media = if is_video || reddit_video.is_some() {
            video_from_obj(reddit_video, url.clone(), preview_url.or(thumb_url))
        } else if is_gallery {
            let items = extract_gallery_items(d);
            if !items.is_empty() {
                RedditMediaKind::Gallery { items }
            } else {
                RedditMediaKind::ExternalLink {
                    url: url.clone(),
                    domain: domain.clone(),
                    thumb_url,
                }
            }
        } else if is_self {
            RedditMediaKind::SelfText
        } else if let Some((full_gif, giphy_thumb)) = resolve_giphy_urls(&url) {
            RedditMediaKind::Image {
                url: full_gif,
                thumb_url: thumb_url.or(preview_url).or(Some(giphy_thumb)),
                width: preview_w,
                height: preview_h,
            }
        } else if is_direct_image_url(&url) || domain == "i.redd.it" {
            RedditMediaKind::Image {
                url: url.clone(),
                thumb_url: thumb_url.or(preview_url),
                width: preview_w,
                height: preview_h,
            }
        } else if reddit_video_preview.is_some() {
            video_from_obj(reddit_video_preview, url.clone(), preview_url.or(thumb_url))
        } else if let Some(video_url) = resolve_imgur_gifv_mp4(&url)
            .or_else(|| is_redgifs_video_url(&url).then(|| url.clone()))
        {
            RedditMediaKind::Video {
                fallback_url: video_url,
                dash_url: None,
                hls_url: None,
                poster_url: preview_url.or(thumb_url),
                duration_secs: None,
                width: preview_w,
                height: preview_h,
            }
        } else {
            RedditMediaKind::ExternalLink {
                url: url.clone(),
                domain: domain.clone(),
                thumb_url,
            }
        };

        Some(Self {
            id,
            fullname,
            subreddit,
            author,
            title,
            selftext,
            permalink,
            url,
            domain,
            score,
            num_comments,
            created_utc,
            flair_text,
            over_18,
            spoiler,
            stickied,
            locked,
            archived,
            media,
            crosspost,
        })
    }

    pub fn full_permalink_url(&self) -> String {
        if self.permalink.starts_with("http://") || self.permalink.starts_with("https://") {
            self.permalink.clone()
        } else {
            format!("https://www.reddit.com{}", self.permalink)
        }
    }
}

/// Parses a Reddit JSON `Listing` response containing `t3` submissions.
pub fn parse_submission_listing(root: &Value) -> RedditListingPage {
    let data = root.get("data").unwrap_or(root);
    let after = data
        .get("after")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let before = data
        .get("before")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut submissions = Vec::new();
    if let Some(children) = data.get("children").and_then(Value::as_array) {
        for child in children {
            let kind = child.get("kind").and_then(Value::as_str).unwrap_or("");
            if kind == "t3"
                && let Some(cd) = child.get("data")
                && let Some(sub) = RedditSubmission::from_json_data(cd)
            {
                submissions.push(sub);
            }
        }
    }
    RedditListingPage {
        submissions,
        after,
        before,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn gallery_animated_image_prefers_gif_over_static_u() {
        let data = json!({
            "id": "abc123",
            "subreddit": "test",
            "title": "Gallery GIF",
            "author": "tester",
            "permalink": "/r/test/comments/abc123/gallery_gif/",
            "is_gallery": true,
            "gallery_data": {
                "items": [{ "media_id": "m1" }]
            },
            "media_metadata": {
                "m1": {
                    "e": "AnimatedImage",
                    "s": {
                        "u": "https://preview.redd.it/static.jpg",
                        "gif": "https://i.redd.it/animated.gif",
                        "x": 320,
                        "y": 240
                    }
                }
            }
        });
        let sub = RedditSubmission::from_json_data(&data).expect("parse submission");
        match sub.media {
            RedditMediaKind::Gallery { items } => {
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].url, "https://i.redd.it/animated.gif");
            }
            other => panic!("expected Gallery, got {other:?}"),
        }
    }
}
