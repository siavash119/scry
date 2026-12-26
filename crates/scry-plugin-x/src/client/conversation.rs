use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

use scry_core::AuthRecoveryState;
use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::Value;

use crate::model::post::{
    ConversationReplyCursor, ConversationThreadData, XAuthor, XMediaAttachment, XMediaKind, XPoll,
    XPollOption, XPost, parse_entity_urls, unescape_x_html_entities, unwrap_tco_urls,
};
use crate::model::route::XRoute;

use super::transaction_id::is_cloudflare_challenge_html;
use super::{XClient, XClientError, XEndpoints, log_x_request, log_x_response};

#[derive(Debug, Clone)]
pub struct ConversationFetchOutcome {
    pub thread: ConversationThreadData,
    pub auth_recovery: Option<AuthRecoveryState>,
}

/// Computes X's Syndication base-36 `Math.PI` token:
/// `((Number(status_id) / 1e15) * Math.PI).toString(36).replace(/(0+|\.)/g, '')`.
pub fn compute_syndication_token(status_id: u64) -> String {
    let val = ((status_id as f64) / 1e15) * PI;
    if !val.is_finite() || val <= 0.0 {
        return "1".to_string();
    }
    let mut int_part = val.trunc() as u64;
    let mut frac = val - (int_part as f64);

    let mut raw = String::with_capacity(24);
    if int_part > 0 {
        let mut digits = Vec::new();
        while int_part > 0 {
            let rem = (int_part % 36) as u32;
            digits.push(char::from_digit(rem, 36).unwrap_or('1'));
            int_part /= 36;
        }
        for ch in digits.into_iter().rev() {
            if ch != '0' {
                raw.push(ch);
            }
        }
    }

    for _ in 0..12 {
        if frac <= 0.0 {
            break;
        }
        frac *= 36.0;
        let digit = (frac.trunc() as u32).min(35);
        frac -= f64::from(digit);
        let ch = char::from_digit(digit, 36).unwrap_or('0');
        if ch != '0' {
            raw.push(ch);
        }
    }

    if raw.is_empty() {
        "1".to_string()
    } else {
        raw
    }
}

pub fn parse_x_timestamp(raw: &str) -> (i64, String) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (0, String::new());
    }
    if let Ok(dt) = DateTime::parse_from_str(trimmed, "%a %b %d %H:%M:%S %z %Y") {
        let utc = dt.with_timezone(&Utc);
        return (
            utc.timestamp(),
            utc.format("%Y-%m-%d %H:%M UTC").to_string(),
        );
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        let utc = dt.with_timezone(&Utc);
        return (
            utc.timestamp(),
            utc.format("%Y-%m-%d %H:%M UTC").to_string(),
        );
    }
    (0, trimmed.to_string())
}

fn build_photo_urls(raw_media_url: &str, endpoints: &XEndpoints) -> (String, Vec<String>) {
    let rewritten = endpoints.rewrite_cdn_url(raw_media_url);
    let without_query = rewritten.split('?').next().unwrap_or(&rewritten);
    if let Some((stem, ext)) = without_query.rsplit_once('.')
        && matches!(
            ext.to_ascii_lowercase().as_str(),
            "jpg" | "jpeg" | "png" | "webp"
        )
    {
        let fmt = ext.to_ascii_lowercase();
        let thumb = format!("{stem}?format={fmt}&name=small");
        let full = ["orig", "4096x4096", "large", "medium", "small"]
            .into_iter()
            .map(|tier| format!("{stem}?format={fmt}&name={tier}"))
            .collect();
        return (thumb, full);
    }
    (rewritten.clone(), vec![rewritten])
}

fn parse_media_entities(media_arr: Option<&Value>, endpoints: &XEndpoints) -> Vec<XMediaAttachment> {
    let Some(arr) = media_arr.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, m) in arr.iter().take(4).enumerate() {
        let media_id = m
            .get("id_str")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| m.get("media_key").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| format!("media_{idx}"));
        let mtype = m
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("photo")
            .to_ascii_lowercase();
        let raw_media_url = m
            .get("media_url_https")
            .or_else(|| m.get("media_url"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if raw_media_url.is_empty() {
            continue;
        }

        let width = m
            .pointer("/original_info/width")
            .and_then(Value::as_u64)
            .or_else(|| m.pointer("/sizes/large/w").and_then(Value::as_u64))
            .map(|v| v as u32);
        let height = m
            .pointer("/original_info/height")
            .and_then(Value::as_u64)
            .or_else(|| m.pointer("/sizes/large/h").and_then(Value::as_u64))
            .map(|v| v as u32);
        let alt_text = m
            .get("ext_alt_text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let best_mp4 = m
            .pointer("/video_info/variants")
            .and_then(Value::as_array)
            .and_then(|vars| {
                vars.iter()
                    .filter(|v| {
                        v.get("content_type")
                            .and_then(Value::as_str)
                            .is_some_and(|ct| ct.eq_ignore_ascii_case("video/mp4"))
                    })
                    .max_by_key(|v| v.get("bitrate").and_then(Value::as_u64).unwrap_or(0))
                    .and_then(|v| v.get("url").and_then(Value::as_str))
                    .map(|u| endpoints.rewrite_cdn_url(u))
            });

        match mtype.as_str() {
            "animated_gif" => {
                let (thumb_url, _) = build_photo_urls(raw_media_url, endpoints);
                out.push(XMediaAttachment {
                    media_id,
                    kind: XMediaKind::Gif,
                    thumb_url,
                    full_urls: Vec::new(),
                    video_mp4_url: best_mp4,
                    alt_text,
                    width,
                    height,
                    thumb_key: None,
                    full_key: None,
                });
            }
            "video" => {
                let (thumb_url, _) = build_photo_urls(raw_media_url, endpoints);
                out.push(XMediaAttachment {
                    media_id,
                    kind: XMediaKind::Video,
                    thumb_url,
                    full_urls: Vec::new(),
                    video_mp4_url: best_mp4,
                    alt_text,
                    width,
                    height,
                    thumb_key: None,
                    full_key: None,
                });
            }
            _ => {
                let (thumb_url, full_urls) = build_photo_urls(raw_media_url, endpoints);
                out.push(XMediaAttachment {
                    media_id,
                    kind: XMediaKind::Image,
                    thumb_url,
                    full_urls,
                    video_mp4_url: None,
                    alt_text,
                    width,
                    height,
                    thumb_key: None,
                    full_key: None,
                });
            }
        }
    }
    out
}

fn parse_poll_card(card: Option<&Value>) -> Option<XPoll> {
    let legacy = card?.get("legacy").or(card)?;
    let name = legacy.get("name").and_then(Value::as_str).unwrap_or("");
    if !name.contains("poll") {
        return None;
    }
    let bv = legacy.get("binding_values")?.as_array()?;
    let mut strings: HashMap<String, String> = HashMap::new();
    let mut bools: HashMap<String, bool> = HashMap::new();
    for entry in bv {
        let Some(k) = entry.get("key").and_then(Value::as_str) else {
            continue;
        };
        if let Some(sv) = entry.pointer("/value/string_value").and_then(Value::as_str) {
            strings.insert(k.to_string(), sv.to_string());
        } else if let Some(bv_bool) = entry.pointer("/value/boolean_value").and_then(Value::as_bool)
        {
            bools.insert(k.to_string(), bv_bool);
        }
    }

    let mut options = Vec::new();
    for idx in 1..=4 {
        let lbl_key = format!("choice{idx}_label");
        let cnt_key = format!("choice{idx}_count");
        if let Some(label) = strings.get(&lbl_key) {
            let votes = strings
                .get(&cnt_key)
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            options.push(XPollOption {
                label: unescape_x_html_entities(label),
                votes,
            });
        }
    }
    if options.is_empty() {
        return None;
    }

    Some(XPoll {
        options,
        end_datetime_utc: strings.get("end_datetime_utc").cloned(),
        counts_are_final: bools.get("counts_are_final").copied().unwrap_or(false),
    })
}

fn parse_graphql_author(user_res: Option<&Value>, endpoints: &XEndpoints) -> XAuthor {
    let Some(mut u) = user_res else {
        return XAuthor::default();
    };
    if u.get("__typename").and_then(Value::as_str) == Some("UserUnavailable") {
        return XAuthor {
            name: "Unavailable User".to_string(),
            handle: "unavailable".to_string(),
            ..Default::default()
        };
    }
    if let Some(inner) = u.get("user") {
        u = inner;
    }
    let rest_id = u
        .get("rest_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let legacy = u.get("legacy");
    let core = u.get("core");
    let name = core
        .and_then(|c| c.get("name"))
        .or_else(|| legacy.and_then(|l| l.get("name")))
        .and_then(Value::as_str)
        .unwrap_or("Unknown")
        .to_string();
    let handle = core
        .and_then(|c| c.get("screen_name"))
        .or_else(|| legacy.and_then(|l| l.get("screen_name")))
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let raw_bio = legacy
        .and_then(|l| l.get("description"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let bio_urls = parse_entity_urls(legacy.and_then(|l| l.pointer("/entities/description/urls")));
    let bio = unwrap_tco_urls(raw_bio, &bio_urls);
    let avatar_url = u
        .pointer("/avatar/image_url")
        .or_else(|| legacy.and_then(|l| l.get("profile_image_url_https")))
        .and_then(Value::as_str)
        .map(|url| endpoints.rewrite_cdn_url(url));
    let verified = u
        .get("is_blue_verified")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || legacy
            .and_then(|l| l.get("verified"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let protected = u
        .pointer("/privacy/protected")
        .or_else(|| legacy.and_then(|l| l.get("protected")))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    XAuthor {
        rest_id,
        name: unescape_x_html_entities(&name),
        handle,
        avatar_url,
        bio,
        verified,
        protected,
    }
}

fn expand_utf16_entity_urls(raw: &str, entities: &[Value]) -> String {
    // Map each UTF-16 code-unit offset to its UTF-8 byte offset in `raw`.
    let mut utf16_to_byte: Vec<(usize, usize)> = Vec::new();
    let mut u16_pos = 0usize;
    for (byte_pos, ch) in raw.char_indices() {
        utf16_to_byte.push((u16_pos, byte_pos));
        u16_pos += ch.len_utf16();
    }
    utf16_to_byte.push((u16_pos, raw.len()));

    let lookup_byte = |target_u16: usize| -> Option<usize> {
        utf16_to_byte
            .binary_search_by_key(&target_u16, |&(u, _)| u)
            .ok()
            .map(|idx| utf16_to_byte[idx].1)
    };

    let mut replacements: Vec<(usize, usize, String)> = entities
        .iter()
        .filter_map(|ent| {
            let from_u16 = ent.get("fromIndex").and_then(Value::as_u64)? as usize;
            let to_u16 = ent.get("toIndex").and_then(Value::as_u64)? as usize;
            if from_u16 >= to_u16 {
                return None;
            }
            let url = ent
                .pointer("/ref/url")
                .and_then(Value::as_str)
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"))?;
            let from_b = lookup_byte(from_u16)?;
            let to_b = lookup_byte(to_u16)?;
            (from_b < to_b).then(|| (from_b, to_b, url.to_string()))
        })
        .collect();
    // Sort descending by start offset and skip overlapping ranges.
    replacements.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut out = raw.to_string();
    let mut last_start = usize::MAX;
    for (from_b, to_b, url) in replacements {
        if to_b <= last_start && out.is_char_boundary(from_b) && out.is_char_boundary(to_b) {
            out.replace_range(from_b..to_b, &url);
            last_start = from_b;
        }
    }
    out
}

fn parse_birdwatch_pivot(pivot: Option<&Value>) -> Option<crate::model::post::XCommunityNote> {
    let pivot = pivot?;
    let subtitle_obj = pivot.get("subtitle");
    let expanded = if let Some(sub_raw) = subtitle_obj.and_then(|s| s.get("text")).and_then(Value::as_str) {
        if let Some(entities) = subtitle_obj
            .and_then(|s| s.get("entities"))
            .and_then(Value::as_array)
            && !entities.is_empty()
        {
            expand_utf16_entity_urls(sub_raw, entities)
        } else {
            sub_raw.to_string()
        }
    } else {
        pivot
            .pointer("/note/data_v1/summary/text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };

    let trimmed_text = expanded.trim();
    if trimmed_text.is_empty() {
        return None;
    }

    let heading = pivot
        .get("shorttitle")
        .or_else(|| pivot.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Readers added context");

    Some(crate::model::post::XCommunityNote {
        subtitle: unescape_x_html_entities(heading),
        text: unescape_x_html_entities(trimmed_text),
    })
}

pub fn parse_graphql_tweet_node(
    raw_node: &Value,
    endpoints: &XEndpoints,
    quote_depth: u8,
) -> Option<XPost> {
    let mut node = raw_node;
    let typename = node
        .get("__typename")
        .and_then(Value::as_str)
        .unwrap_or("Tweet");

    if typename == "TweetWithVisibilityResults" {
        node = node.get("tweet")?;
    } else if typename == "TweetTombstone" || typename == "TweetUnavailable" {
        let tomb_text = node
            .pointer("/tombstone/text/text")
            .and_then(Value::as_str)
            .unwrap_or("This Post is unavailable.");
        let rest_id = node
            .get("rest_id")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u64>().ok())?;
        return Some(XPost {
            status_id: rest_id,
            author: XAuthor {
                name: "Unavailable".to_string(),
                handle: "unavailable".to_string(),
                ..Default::default()
            },
            text: tomb_text.to_string(),
            is_note_tweet: false,
            created_at_unix: 0,
            created_at_display: String::new(),
            in_reply_to_status_id: None,
            in_reply_to_handle: None,
            in_reply_to_user_id: None,
            reposted_by: None,
            media: Vec::new(),
            quoted_post: None,
            poll: None,
            community_note: None,
            reply_count: 0,
            repost_count: 0,
            like_count: 0,
            bookmark_count: 0,
            view_count: None,
            liked: false,
            reposted: false,
            bookmarked: false,
            possibly_sensitive: false,
            is_tombstone: true,
            deleted: false,
        });
    }

    let outer_legacy = node.get("legacy")?;
    let outer_author = parse_graphql_author(node.pointer("/core/user_results/result"), endpoints);

    // Unwrap Repost (`retweeted_status_result.result`) while preserving `reposted_by` attribution!
    if let Some(rt_node) = outer_legacy.pointer("/retweeted_status_result/result")
        && let Some(mut inner_post) = parse_graphql_tweet_node(rt_node, endpoints, quote_depth)
    {
        inner_post.reposted_by = Some(outer_author);
        return Some(inner_post);
    }

    let status_id = node
        .get("rest_id")
        .or_else(|| outer_legacy.get("id_str"))
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u64>().ok())?;

    let mut entity_urls = parse_entity_urls(outer_legacy.pointer("/entities/urls"));
    let (raw_text, is_note_tweet) = if let Some(note_res) =
        node.pointer("/note_tweet/note_tweet_results/result")
        && let Some(note_text) = note_res.get("text").and_then(Value::as_str)
    {
        for u in parse_entity_urls(note_res.pointer("/entity_set/urls")) {
            entity_urls.push(u);
        }
        (note_text, true)
    } else {
        (
            outer_legacy
                .get("full_text")
                .or_else(|| outer_legacy.get("text"))
                .and_then(Value::as_str)
                .unwrap_or(""),
            false,
        )
    };

    let mut text = unwrap_tco_urls(raw_text, &entity_urls);
    // Strip trailing self-referential media shortlinks (`https://t.co/...`) attached by X for photos/videos
    if let Some(media_arr) = outer_legacy
        .pointer("/extended_entities/media")
        .or_else(|| outer_legacy.pointer("/entities/media"))
        .and_then(Value::as_array)
    {
        for m in media_arr {
            if let Some(m_short) = m.get("url").and_then(Value::as_str) {
                text = text.replace(m_short, "");
            }
        }
        text = text.trim_end().to_string();
    }

    let (created_at_unix, created_at_display) = parse_x_timestamp(
        outer_legacy
            .get("created_at")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );

    let in_reply_to_status_id = outer_legacy
        .get("in_reply_to_status_id_str")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u64>().ok());
    let in_reply_to_handle = outer_legacy
        .get("in_reply_to_screen_name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let in_reply_to_user_id = outer_legacy
        .get("in_reply_to_user_id_str")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let media = parse_media_entities(
        outer_legacy
            .pointer("/extended_entities/media")
            .or_else(|| outer_legacy.pointer("/entities/media")),
        endpoints,
    );

    let quoted_post = if quote_depth == 0 {
        node.pointer("/quoted_status_result/result")
            .and_then(|qn| parse_graphql_tweet_node(qn, endpoints, quote_depth + 1))
            .map(Box::new)
    } else {
        None
    };

    let poll = parse_poll_card(node.get("card"));
    let community_note = parse_birdwatch_pivot(
        node.get("birdwatch_pivot")
            .or_else(|| raw_node.get("birdwatch_pivot")),
    );

    let view_count = node
        .pointer("/views/count")
        .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse::<u64>().ok()));

    Some(XPost {
        status_id,
        author: outer_author,
        text,
        is_note_tweet,
        created_at_unix,
        created_at_display,
        in_reply_to_status_id,
        in_reply_to_handle,
        in_reply_to_user_id,
        reposted_by: None,
        media,
        quoted_post,
        poll,
        community_note,
        reply_count: outer_legacy
            .get("reply_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        repost_count: outer_legacy
            .get("retweet_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        like_count: outer_legacy
            .get("favorite_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        bookmark_count: outer_legacy
            .get("bookmark_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        view_count,
        liked: outer_legacy
            .get("favorited")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        reposted: outer_legacy
            .get("retweeted")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        bookmarked: outer_legacy
            .get("bookmarked")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        possibly_sensitive: outer_legacy
            .get("possibly_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        is_tombstone: false,
        deleted: false,
    })
}

fn parse_cursor_from_item_content(
    entry_id: &str,
    item_content: &Value,
    depth: u8,
    parent_status_id: Option<u64>,
    insert_after_reply_idx: usize,
) -> Option<(bool, ConversationReplyCursor)> {
    let item_type = item_content
        .get("itemType")
        .or_else(|| item_content.get("__typename"))
        .and_then(Value::as_str)?;
    if !item_type.contains("Cursor") {
        return None;
    }
    let cursor_type = item_content
        .get("cursorType")
        .and_then(Value::as_str)
        .unwrap_or("");
    let value = item_content.get("value").and_then(Value::as_str)?.trim();
    if value.is_empty() {
        return None;
    }
    if cursor_type.eq_ignore_ascii_case("Bottom") {
        return Some((
            true,
            ConversationReplyCursor {
                entry_id: entry_id.to_string(),
                cursor: value.to_string(),
                label: "Show more replies".to_string(),
                depth: 1,
                parent_status_id: None,
                insert_after_reply_idx,
            },
        ));
    }
    if cursor_type.contains("ShowMore") || entry_id.contains("showmore") {
        let label = item_content
            .pointer("/displayTreatment/actionText")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Show more replies")
            .to_string();
        return Some((
            false,
            ConversationReplyCursor {
                entry_id: entry_id.to_string(),
                cursor: value.to_string(),
                label,
                depth,
                parent_status_id,
                insert_after_reply_idx,
            },
        ));
    }
    None
}

pub fn parse_tweet_detail_response(
    focal_status_id: u64,
    json: &Value,
    endpoints: &XEndpoints,
) -> ConversationThreadData {
    let mut ancestors: Vec<XPost> = Vec::new();
    let mut focal_post: Option<XPost> = None;
    let mut replies: Vec<(XPost, u8)> = Vec::new();
    let mut reply_cursors: Vec<ConversationReplyCursor> = Vec::new();
    let mut bottom_cursor: Option<String> = None;
    let mut seen_ids: HashSet<u64> = HashSet::new();
    let mut depth_map: HashMap<u64, u8> = HashMap::new();
    depth_map.insert(focal_status_id, 0);

    let instructions = json
        .pointer("/data/threaded_conversation_with_injections_v2/instructions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut seen_focal = false;

    for inst in &instructions {
        let inst_type = inst.get("type").and_then(Value::as_str).unwrap_or("");
        if inst_type == "TimelineAddEntries"
            && let Some(entries) = inst.get("entries").and_then(Value::as_array)
        {
            for entry in entries {
                let entry_id = entry
                    .get("entryId")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let Some(content) = entry.get("content") else {
                    continue;
                };
                let entry_type = content
                    .get("entryType")
                    .or_else(|| content.get("__typename"))
                    .and_then(Value::as_str)
                    .unwrap_or("");

                if entry_type.contains("Item") {
                    if let Some(ic) = content.get("itemContent") {
                        if let Some((is_bottom, cur)) = parse_cursor_from_item_content(
                            entry_id,
                            ic,
                            1,
                            Some(focal_status_id),
                            replies.len(),
                        ) {
                            if is_bottom {
                                bottom_cursor = Some(cur.cursor);
                            } else {
                                reply_cursors.push(cur);
                            }
                            continue;
                        }
                        if let Some(res) = ic.pointer("/tweet_results/result")
                            && let Some(post) = parse_graphql_tweet_node(res, endpoints, 0)
                            && seen_ids.insert(post.status_id)
                        {
                            if post.status_id == focal_status_id {
                                seen_focal = true;
                                depth_map.insert(post.status_id, 0);
                                focal_post = Some(post);
                            } else if !seen_focal {
                                depth_map.insert(post.status_id, 0);
                                ancestors.push(post);
                            } else {
                                let d = post
                                    .in_reply_to_status_id
                                    .and_then(|pid| depth_map.get(&pid).copied())
                                    .map(|pd| (pd + 1).min(6))
                                    .unwrap_or(1);
                                depth_map.insert(post.status_id, d);
                                replies.push((post, d));
                            }
                        }
                    }
                } else if entry_type.contains("Module")
                    && let Some(items) = content.get("items").and_then(Value::as_array)
                {
                    let mut last_module_post_id: Option<u64> = None;
                    let mut last_module_depth: u8 = 1;
                    for m_item in items {
                        let m_entry_id = m_item
                            .get("entryId")
                            .and_then(Value::as_str)
                            .unwrap_or(entry_id);
                        let Some(ic) = m_item.pointer("/item/itemContent") else {
                            continue;
                        };
                        if let Some((is_bottom, cur)) = parse_cursor_from_item_content(
                            m_entry_id,
                            ic,
                            (last_module_depth + 1).min(6),
                            last_module_post_id.or(Some(focal_status_id)),
                            replies.len(),
                        ) {
                            if is_bottom {
                                bottom_cursor = Some(cur.cursor);
                            } else {
                                reply_cursors.push(cur);
                            }
                            continue;
                        }
                        if let Some(res) = ic.pointer("/tweet_results/result")
                            && let Some(post) = parse_graphql_tweet_node(res, endpoints, 0)
                            && seen_ids.insert(post.status_id)
                        {
                            if post.status_id == focal_status_id {
                                seen_focal = true;
                                depth_map.insert(post.status_id, 0);
                                focal_post = Some(post);
                            } else if !seen_focal {
                                depth_map.insert(post.status_id, 0);
                                ancestors.push(post);
                            } else {
                                let d = post
                                    .in_reply_to_status_id
                                    .and_then(|pid| depth_map.get(&pid).copied())
                                    .map(|pd| (pd + 1).min(6))
                                    .unwrap_or_else(|| {
                                        if last_module_post_id.is_some() {
                                            (last_module_depth + 1).min(6)
                                        } else {
                                            1
                                        }
                                    });
                                depth_map.insert(post.status_id, d);
                                last_module_post_id = Some(post.status_id);
                                last_module_depth = d;
                                replies.push((post, d));
                            }
                        }
                    }
                }
            }
        }
    }

    ConversationThreadData {
        focal_status_id,
        ancestors,
        focal_post,
        replies,
        reply_cursors,
        bottom_cursor,
    }
}

pub fn merge_cursor_expansion_into_thread(
    thread: &mut ConversationThreadData,
    cursor_value: &str,
    json: &Value,
    endpoints: &XEndpoints,
) {
    let mut insert_pos = thread.replies.len();
    let mut base_depth: u8 = 1;
    let mut removed_idx = None;
    for (i, c) in thread.reply_cursors.iter().enumerate() {
        if c.cursor == cursor_value {
            insert_pos = c.insert_after_reply_idx.min(thread.replies.len());
            base_depth = c.depth.max(1);
            removed_idx = Some(i);
            break;
        }
    }
    if let Some(ri) = removed_idx {
        thread.reply_cursors.remove(ri);
    }
    if thread.bottom_cursor.as_deref() == Some(cursor_value) {
        thread.bottom_cursor = None;
    }

    let mut depth_map: HashMap<u64, u8> = HashMap::new();
    depth_map.insert(thread.focal_status_id, 0);
    for (p, d) in &thread.replies {
        depth_map.insert(p.status_id, *d);
    }

    let mut new_replies: Vec<(XPost, u8)> = Vec::new();
    let mut new_cursors: Vec<ConversationReplyCursor> = Vec::new();

    let instructions = json
        .pointer("/data/threaded_conversation_with_injections_v2/instructions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    for inst in &instructions {
        let inst_type = inst.get("type").and_then(Value::as_str).unwrap_or("");
        if inst_type == "TimelineAddToModule"
            && let Some(items) = inst.get("moduleItems").and_then(Value::as_array)
        {
            for m_item in items {
                let m_entry_id = m_item
                    .get("entryId")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let Some(ic) = m_item.pointer("/item/itemContent") else {
                    continue;
                };
                if let Some((is_bottom, cur)) = parse_cursor_from_item_content(
                    m_entry_id,
                    ic,
                    base_depth,
                    None,
                    insert_pos + new_replies.len(),
                ) {
                    if is_bottom {
                        thread.bottom_cursor = Some(cur.cursor);
                    } else {
                        new_cursors.push(cur);
                    }
                    continue;
                }
                if let Some(res) = ic.pointer("/tweet_results/result")
                    && let Some(post) = parse_graphql_tweet_node(res, endpoints, 0)
                    && !thread.contains_status(post.status_id)
                    && !new_replies.iter().any(|(p, _)| p.status_id == post.status_id)
                {
                    let d = post
                        .in_reply_to_status_id
                        .and_then(|pid| depth_map.get(&pid).copied())
                        .map(|pd| (pd + 1).min(6))
                        .unwrap_or(base_depth);
                    depth_map.insert(post.status_id, d);
                    new_replies.push((post, d));
                }
            }
        } else if inst_type == "TimelineAddEntries"
            && let Some(entries) = inst.get("entries").and_then(Value::as_array)
        {
            for entry in entries {
                let entry_id = entry.get("entryId").and_then(Value::as_str).unwrap_or("");
                let Some(content) = entry.get("content") else {
                    continue;
                };
                if let Some(ic) = content.get("itemContent") {
                    if let Some((is_bottom, cur)) = parse_cursor_from_item_content(
                        entry_id,
                        ic,
                        1,
                        None,
                        insert_pos + new_replies.len(),
                    ) {
                        if is_bottom {
                            thread.bottom_cursor = Some(cur.cursor);
                        } else {
                            new_cursors.push(cur);
                        }
                    } else if let Some(res) = ic.pointer("/tweet_results/result")
                        && let Some(post) = parse_graphql_tweet_node(res, endpoints, 0)
                        && !thread.contains_status(post.status_id)
                        && !new_replies.iter().any(|(p, _)| p.status_id == post.status_id)
                    {
                        let d = post
                            .in_reply_to_status_id
                            .and_then(|pid| depth_map.get(&pid).copied())
                            .map(|pd| (pd + 1).min(6))
                            .unwrap_or(1);
                        depth_map.insert(post.status_id, d);
                        new_replies.push((post, d));
                    }
                } else if let Some(items) = content.get("items").and_then(Value::as_array) {
                    for m_item in items {
                        let Some(ic) = m_item.pointer("/item/itemContent") else {
                            continue;
                        };
                        if let Some(res) = ic.pointer("/tweet_results/result")
                            && let Some(post) = parse_graphql_tweet_node(res, endpoints, 0)
                            && !thread.contains_status(post.status_id)
                            && !new_replies.iter().any(|(p, _)| p.status_id == post.status_id)
                        {
                            let d = post
                                .in_reply_to_status_id
                                .and_then(|pid| depth_map.get(&pid).copied())
                                .map(|pd| (pd + 1).min(6))
                                .unwrap_or(1);
                            depth_map.insert(post.status_id, d);
                            new_replies.push((post, d));
                        }
                    }
                }
            }
        }
    }

    let added = new_replies.len();
    if added > 0 {
        for c in &mut thread.reply_cursors {
            if c.insert_after_reply_idx >= insert_pos {
                c.insert_after_reply_idx += added;
            }
        }
        thread.replies.splice(insert_pos..insert_pos, new_replies);
    }
    thread.reply_cursors.extend(new_cursors);
}

fn parse_syndication_tweet(val: &Value, endpoints: &XEndpoints, quote_depth: u8) -> Option<XPost> {
    let status_id = val
        .get("id_str")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u64>().ok())?;
    let u = val.get("user");
    let author = XAuthor {
        rest_id: u
            .and_then(|x| x.get("id_str"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        name: unescape_x_html_entities(
            u.and_then(|x| x.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("Unknown"),
        ),
        handle: u
            .and_then(|x| x.get("screen_name"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        avatar_url: u
            .and_then(|x| x.get("profile_image_url_https"))
            .and_then(Value::as_str)
            .map(|a| endpoints.rewrite_cdn_url(a)),
        bio: String::new(),
        verified: u
            .and_then(|x| x.get("is_blue_verified").or_else(|| x.get("verified")))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        protected: false,
    };

    let entity_urls = parse_entity_urls(val.pointer("/entities/urls"));
    let raw_text = val.get("text").and_then(Value::as_str).unwrap_or("");
    let mut text = unwrap_tco_urls(raw_text, &entity_urls);
    if let Some(media_arr) = val
        .get("mediaDetails")
        .or_else(|| val.pointer("/entities/media"))
        .and_then(Value::as_array)
    {
        for m in media_arr {
            if let Some(ms) = m.get("url").and_then(Value::as_str) {
                text = text.replace(ms, "");
            }
        }
        text = text.trim_end().to_string();
    }

    let (created_at_unix, created_at_display) = parse_x_timestamp(
        val.get("created_at")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    let media = parse_media_entities(
        val.get("mediaDetails")
            .or_else(|| val.pointer("/entities/media")),
        endpoints,
    );
    let quoted_post = if quote_depth == 0 {
        val.get("quoted_tweet")
            .and_then(|qt| parse_syndication_tweet(qt, endpoints, quote_depth + 1))
            .map(Box::new)
    } else {
        None
    };

    Some(XPost {
        status_id,
        author,
        text,
        is_note_tweet: false,
        created_at_unix,
        created_at_display,
        in_reply_to_status_id: val
            .get("in_reply_to_status_id_str")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u64>().ok()),
        in_reply_to_handle: val
            .get("in_reply_to_screen_name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        in_reply_to_user_id: val
            .get("in_reply_to_user_id_str")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        reposted_by: None,
        media,
        quoted_post,
        poll: None,
        community_note: None,
        reply_count: val
            .get("conversation_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        repost_count: val
            .get("retweet_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        like_count: val
            .get("favorite_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        bookmark_count: 0,
        view_count: None,
        liked: false,
        reposted: false,
        bookmarked: false,
        possibly_sensitive: val
            .get("possibly_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        is_tombstone: false,
        deleted: false,
    })
}

fn parse_schema_org_posting(obj: &Value) -> Option<XPost> {
    let id_str = obj
        .get("identifier")
        .and_then(Value::as_str)
        .or_else(|| {
            obj.get("@id")
                .or_else(|| obj.get("url"))
                .and_then(Value::as_str)
                .and_then(|u| u.rsplit('/').next())
        })?;
    let status_id = id_str.parse::<u64>().ok()?;
    let author_obj = obj.get("author");
    let handle = author_obj
        .and_then(|a| a.get("additionalName"))
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .trim_start_matches('@')
        .to_string();
    let name = author_obj
        .and_then(|a| a.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(&handle)
        .to_string();
    let raw_body = obj
        .get("articleBody")
        .or_else(|| obj.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let (created_at_unix, created_at_display) = parse_x_timestamp(
        obj.get("datePublished")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );

    let mut like_count = 0u64;
    let mut repost_count = 0u64;
    let mut reply_count = 0u64;
    let mut bookmark_count = 0u64;
    let mut view_count = None;
    if let Some(stats) = obj.get("interactionStatistic").and_then(Value::as_array) {
        for st in stats {
            let itype = st
                .pointer("/interactionType")
                .and_then(Value::as_str)
                .unwrap_or("");
            let cnt = st
                .get("userInteractionCount")
                .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse::<u64>().ok()))
                .unwrap_or(0);
            if itype.contains("LikeAction") {
                like_count = cnt;
            } else if itype.contains("ShareAction") {
                repost_count = cnt;
            } else if itype.contains("CommentAction") {
                reply_count = cnt;
            } else if itype.contains("BookmarkAction") {
                bookmark_count = cnt;
            } else if itype.contains("ViewAction") || itype.contains("WatchAction") {
                view_count = Some(cnt);
            }
        }
    }

    Some(XPost {
        status_id,
        author: XAuthor {
            name: unescape_x_html_entities(&name),
            handle,
            ..Default::default()
        },
        text: unescape_x_html_entities(raw_body),
        is_note_tweet: false,
        created_at_unix,
        created_at_display,
        in_reply_to_status_id: None,
        in_reply_to_handle: None,
        in_reply_to_user_id: None,
        reposted_by: None,
        media: Vec::new(),
        quoted_post: None,
        poll: None,
        community_note: None,
        reply_count,
        repost_count,
        like_count,
        bookmark_count,
        view_count,
        liked: false,
        reposted: false,
        bookmarked: false,
        possibly_sensitive: false,
        is_tombstone: false,
        deleted: false,
    })
}

fn parse_ssr_status_html(
    focal_status_id: u64,
    html: &str,
    endpoints: &XEndpoints,
) -> (Option<XPost>, Vec<XPost>) {
    let mut focal_ssr: Option<XPost> = None;
    let mut replies: Vec<XPost> = Vec::new();
    let mut seen: HashSet<u64> = HashSet::from([focal_status_id]);

    // 1. Parse `<script type="application/ld+json">` (`schema.org/SocialMediaPosting` + `comment` array)
    if let Ok(ld_re) =
        Regex::new(r#"(?s)<script[^>]*type=["']application/ld\+json["'][^>]*>(.*?)</script>"#)
    {
        for cap in ld_re.captures_iter(html) {
            let Some(m) = cap.get(1) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(m.as_str().trim()) else {
                continue;
            };
            let candidates: Vec<&Value> = if let Some(arr) = val.as_array() {
                arr.iter().collect()
            } else {
                vec![&val]
            };
            for obj in candidates {
                if let Some(p) = parse_schema_org_posting(obj)
                    && p.status_id == focal_status_id
                {
                    focal_ssr = Some(p);
                }
                if let Some(comments) = obj.get("comment").and_then(Value::as_array) {
                    for c_obj in comments {
                        if let Some(mut reply) = parse_schema_org_posting(c_obj)
                            && seen.insert(reply.status_id)
                        {
                            reply.in_reply_to_status_id = Some(focal_status_id);
                            replies.push(reply);
                        }
                    }
                }
            }
        }
    }

    // 2. Also check any embedded JSON script blocks carrying `threaded_conversation_with_injections_v2`
    if replies.is_empty()
        && html.contains("threaded_conversation_with_injections_v2")
        && let Ok(json_re) = Regex::new(r#"(?s)<script[^>]*>(\{.*?"threaded_conversation_with_injections_v2".*?\})</script>"#)
    {
        for cap in json_re.captures_iter(html) {
            if let Some(m) = cap.get(1)
                && let Ok(val) = serde_json::from_str::<Value>(m.as_str())
            {
                let parsed = parse_tweet_detail_response(focal_status_id, &val, endpoints);
                if focal_ssr.is_none() {
                    focal_ssr = parsed.focal_post;
                }
                for (r, _) in parsed.replies {
                    if seen.insert(r.status_id) {
                        replies.push(r);
                    }
                }
            }
        }
    }

    (focal_ssr, replies)
}

fn json_indicates_guest_session_required(val: &Value) -> bool {
    match val {
        Value::Object(map) => {
            if let Some(typename) = map.get("__typename").and_then(Value::as_str)
                && matches!(
                    typename,
                    "TweetUnavailable" | "TweetTombstone" | "UserUnavailable"
                )
            {
                if let Some(reason) = map.get("reason").and_then(Value::as_str) {
                    let r = reason.to_ascii_lowercase();
                    if r.contains("nsfw") || r.contains("age") || r.contains("protected") {
                        return true;
                    }
                }
                if let Some(tomb_txt) = val
                    .pointer("/tombstone/text/text")
                    .and_then(Value::as_str)
                {
                    let t = tomb_txt.to_ascii_lowercase();
                    if t.contains("age-restricted")
                        || t.contains("log in")
                        || t.contains("protected")
                        || t.contains("approved followers")
                    {
                        return true;
                    }
                }
            }
            if val
                .pointer("/user/protected")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                return true;
            }
            map.values().any(json_indicates_guest_session_required)
        }
        Value::Array(arr) => arr.iter().any(json_indicates_guest_session_required),
        _ => false,
    }
}

fn html_indicates_guest_session_required(html: &str) -> bool {
    if let Ok(script_re) = Regex::new(r#"(?s)<script[^>]*>(.*?)</script>"#) {
        for cap in script_re.captures_iter(html) {
            if let Some(m) = cap.get(1) {
                let raw = m.as_str().trim();
                if (raw.contains("TweetUnavailable")
                    || raw.contains("TweetTombstone")
                    || raw.contains("UserUnavailable")
                    || raw.contains("NsfwLoggedOut")
                    || raw.contains("NsfwViewerHasNoStatedAge"))
                    && let Ok(val) = serde_json::from_str::<Value>(raw)
                    && json_indicates_guest_session_required(&val)
                {
                    return true;
                }
            }
        }
    }
    false
}

async fn fetch_guest_conversation_thread(
    client: &XClient,
    focal_status_id: u64,
    priority: scry_plugin_sdk::RequestPriority,
) -> Result<ConversationFetchOutcome, XClientError> {
    let canonical_url = XRoute::ConversationThread {
        status_id: focal_status_id,
        author_hint: None,
    }
    .canonical_url();

    // Step 1: Upward parent-ancestor walk via `cdn.syndication.twimg.com/tweet-result`
    // Sends ZERO cookies and ZERO Authorization headers.
    let mut chain_desc: Vec<XPost> = Vec::new();
    let mut visited: HashSet<u64> = HashSet::new();
    let mut cursor_id = Some(focal_status_id);
    let mut guest_session_required = false;

    for _hop in 0..32 {
        let Some(target_id) = cursor_id else {
            break;
        };
        if !visited.insert(target_id) {
            break;
        }
        let token = compute_syndication_token(target_id);
        let url = client.endpoints.syndication_tweet_url(target_id, &token);
        if client.check_sandbox_url(&url).is_err() {
            break;
        }
        client
            .limiter
            .acquire("SyndicationTweetResult", priority)
            .await;
        log_x_request("GET", &url);

        let http = client.checked_http()?;
        let resp = match http.get(&url).send().await {
            Ok(r) => r,
            Err(e) => {
                client.log_network_error("GET", &url, &e);
                break;
            }
        };
        log_x_response("GET", &url, resp.status());
        let status_code = resp.status().as_u16();
        if !resp.status().is_success() {
            if target_id == focal_status_id && matches!(status_code, 401 | 403) {
                guest_session_required = true;
            }
            break;
        }
        let Ok(body) = crate::client::read_x_text_capped(
            resp,
            crate::client::X_MAX_TEXT_RESPONSE_BYTES,
            &url,
        )
        .await
        else {
            break;
        };
        let Ok(val) = serde_json::from_str::<Value>(&body) else {
            break;
        };
        if target_id == focal_status_id && json_indicates_guest_session_required(&val) {
            guest_session_required = true;
        }

        let Some(post) = parse_syndication_tweet(&val, &client.endpoints, 0) else {
            break;
        };
        let next_from_post = post.in_reply_to_status_id;
        chain_desc.push(post);

        if let Some(parent_val) = val.get("parent")
            && let Some(parent_post) = parse_syndication_tweet(parent_val, &client.endpoints, 0)
            && visited.insert(parent_post.status_id)
        {
            cursor_id = parent_post.in_reply_to_status_id;
            chain_desc.push(parent_post);
        } else {
            cursor_id = next_from_post;
        }
    }

    let mut focal_post: Option<XPost> = None;
    let mut ancestors: Vec<XPost> = Vec::new();
    for item in chain_desc.into_iter().rev() {
        if item.status_id == focal_status_id {
            focal_post = Some(item);
        } else {
            ancestors.push(item);
        }
    }

    // Step 2: Anonymous SSR status page (`GET /i/status/<id>`) with zero cookies & zero x-guest-token
    let ssr_url = client.endpoints.status_ssr_url(focal_status_id);
    let mut replies: Vec<(XPost, u8)> = Vec::new();
    let mut auth_recovery = AuthRecoveryState::guest_partial_replies("x.com", &canonical_url);

    if client.check_sandbox_url(&ssr_url).is_ok() {
        client
            .limiter
            .acquire("AnonymousStatusSsr", priority)
            .await;
        log_x_request("GET", &ssr_url);
        let http = client.checked_http()?;
        match http
            .get(&ssr_url)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("Sec-Fetch-Dest", "document")
            .header("Sec-Fetch-Mode", "navigate")
            .send()
            .await
        {
            Ok(resp) => {
                log_x_response("GET", &ssr_url, resp.status());
                let status = resp.status().as_u16();
                if let Ok(html) = crate::client::read_x_text_capped(
                    resp,
                    crate::client::X_MAX_TEXT_RESPONSE_BYTES,
                    &ssr_url,
                )
                .await
                {
                    if is_cloudflare_challenge_html(status, &html) {
                        // Never attempt to solve or retry a challenge; degrade cleanly to Syndication data.
                        auth_recovery = AuthRecoveryState::guest_partial_replies(
                            "x.com",
                            &canonical_url,
                        )
                        .with_detail(
                            "Status page security verification prevented loading preview replies; showing public Syndication post chain only. Open in your browser or import cookies to load the full conversation.",
                        );
                    } else {
                        if matches!(status, 401 | 403)
                            || html_indicates_guest_session_required(&html)
                        {
                            guest_session_required = true;
                        }
                        if (200..300).contains(&status) {
                            let (focal_ssr, ssr_replies) =
                                parse_ssr_status_html(focal_status_id, &html, &client.endpoints);
                            if let Some(ssr_fp) = focal_ssr {
                                if let Some(ref mut fp) = focal_post {
                                    if ssr_fp.bookmark_count > 0 {
                                        fp.bookmark_count = ssr_fp.bookmark_count;
                                    }
                                    if ssr_fp.view_count.is_some() {
                                        fp.view_count = ssr_fp.view_count;
                                    }
                                    if ssr_fp.repost_count > fp.repost_count {
                                        fp.repost_count = ssr_fp.repost_count;
                                    }
                                    if ssr_fp.like_count > fp.like_count {
                                        fp.like_count = ssr_fp.like_count;
                                    }
                                    if ssr_fp.text.len() > fp.text.len() {
                                        fp.text = ssr_fp.text;
                                    }
                                } else {
                                    focal_post = Some(ssr_fp);
                                }
                            }
                            for r in ssr_replies {
                                if r.status_id != focal_status_id
                                    && !ancestors.iter().any(|a| a.status_id == r.status_id)
                                {
                                    replies.push((r, 1));
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => {
                client.log_network_error("GET", &ssr_url, &e);
            }
        }
    }

    if focal_post.is_none() && ancestors.is_empty() && replies.is_empty() {
        if guest_session_required {
            return Err(XClientError::MissingSession);
        }
        return Err(XClientError::NotFound);
    }

    if focal_post.is_none() && guest_session_required {
        auth_recovery = AuthRecoveryState::missing_session("x.com", &canonical_url);
    }

    Ok(ConversationFetchOutcome {
        thread: ConversationThreadData {
            focal_status_id,
            ancestors,
            focal_post,
            replies,
            reply_cursors: Vec::new(),
            bottom_cursor: None,
        },
        auth_recovery: Some(auth_recovery),
    })
}

pub async fn fetch_conversation_thread(
    client: &XClient,
    focal_status_id: u64,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<ConversationFetchOutcome, XClientError> {
    fetch_conversation_thread_with_priority(
        client,
        focal_status_id,
        scry_plugin_sdk::RequestPriority::Interactive,
        is_private,
        is_sandboxed,
    )
    .await
}

pub async fn fetch_conversation_thread_with_priority(
    client: &XClient,
    focal_status_id: u64,
    priority: scry_plugin_sdk::RequestPriority,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<ConversationFetchOutcome, XClientError> {
    if !client.cookies.has_authenticated_session(is_private) {
        return fetch_guest_conversation_thread(client, focal_status_id, priority).await;
    }

    let variables = serde_json::json!({
        "focalTweetId": focal_status_id.to_string(),
        "with_rux_injections": false,
        "rankingMode": "Relevance",
        "includePromotedContent": false,
        "withCommunity": true,
        "withQuickPromoteEligibilityTweetFields": true,
        "withBirdwatchNotes": true,
        "withVoice": true
    });

    let json = client
        .graphql_get_with_priority(
            "TweetDetail",
            variables,
            priority,
            is_private,
            is_sandboxed,
        )
        .await?;
    let thread = parse_tweet_detail_response(focal_status_id, &json, &client.endpoints);
    Ok(ConversationFetchOutcome {
        thread,
        auth_recovery: None,
    })
}

pub async fn fetch_expand_reply_cursor(
    client: &XClient,
    thread: &mut ConversationThreadData,
    cursor_value: &str,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<(), XClientError> {
    let variables = serde_json::json!({
        "focalTweetId": thread.focal_status_id.to_string(),
        "cursor": cursor_value,
        "referrer": "tweet",
        "with_rux_injections": false,
        "rankingMode": "Relevance",
        "includePromotedContent": false,
        "withCommunity": true,
        "withQuickPromoteEligibilityTweetFields": true,
        "withBirdwatchNotes": true,
        "withVoice": true
    });

    let json = client
        .graphql_get("TweetDetail", variables, is_private, is_sandboxed)
        .await?;
    merge_cursor_expansion_into_thread(thread, cursor_value, &json, &client.endpoints);
    Ok(())
}

pub async fn fetch_reply_cursor_json(
    client: &XClient,
    focal_status_id: u64,
    cursor_value: &str,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<Value, XClientError> {
    let variables = serde_json::json!({
        "focalTweetId": focal_status_id.to_string(),
        "cursor": cursor_value,
        "referrer": "tweet",
        "with_rux_injections": false,
        "rankingMode": "Relevance",
        "includePromotedContent": false,
        "withCommunity": true,
        "withQuickPromoteEligibilityTweetFields": true,
        "withBirdwatchNotes": true,
        "withVoice": true
    });
    client
        .graphql_get("TweetDetail", variables, is_private, is_sandboxed)
        .await
}
