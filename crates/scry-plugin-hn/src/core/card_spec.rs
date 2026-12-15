//! Toolkit-independent card and catalog-tile projections for `HnPlugin`.

use scry_core::{
    CardLayoutSettings, CardWidthMode, CatalogTileSpec, RichTextSpan, RichTextStyle,
    TimestampDisplayMode,
};

fn format_hn_timestamp(unix_secs: u64, mode: TimestampDisplayMode) -> String {
    if unix_secs == 0 {
        return String::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(unix_secs);
    match mode {
        TimestampDisplayMode::Relative => {
            let diff = now.saturating_sub(unix_secs);
            if diff < 60 {
                format!("{diff}s ago")
            } else if diff < 3600 {
                format!("{}m ago", diff / 60)
            } else if diff < 86400 {
                format!("{}h ago", diff / 3600)
            } else {
                format!("{}d ago", diff / 86400)
            }
        }
        TimestampDisplayMode::RelativeRecent => {
            let diff = now.saturating_sub(unix_secs);
            if diff < 86400 {
                if diff < 60 {
                    format!("{diff}s ago")
                } else if diff < 3600 {
                    format!("{}m ago", diff / 60)
                } else {
                    format!("{}h ago", diff / 3600)
                }
            } else {
                chrono::DateTime::<chrono::Utc>::from_timestamp(unix_secs as i64, 0)
                    .map(|dt| {
                        dt.with_timezone(&chrono::Local)
                            .format("%Y-%m-%d %H:%M")
                            .to_string()
                    })
                    .unwrap_or_else(|| unix_secs.to_string())
            }
        }
        TimestampDisplayMode::SystemTime => {
            chrono::DateTime::<chrono::Utc>::from_timestamp(unix_secs as i64, 0)
                .map(|dt| {
                    dt.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_else(|| unix_secs.to_string())
        }
    }
}

use crate::model::comment::HnFlatCommentRow;
use crate::model::html::{HnLinkTarget, hn_html_to_plain_text, parse_hn_html};
use crate::model::settings::HnSettings;
use crate::model::story::{HnStory, HnUserProfile};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HnCardTone {
    Primary,
    Secondary,
    Muted,
    Accent,
    Success,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HnHeaderChip {
    pub text: String,
    pub tone: HnCardTone,
    pub link: Option<HnLinkTarget>,
    pub bold: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HnFooterPill {
    pub label: String,
    pub tone: HnCardTone,
    pub link: Option<HnLinkTarget>,
}

/// Toolkit-independent card specification rendered identically by `HnIcedView` and `HnEguiView`.
#[derive(Debug, Clone)]
pub struct HnCardSpec {
    pub key: String,
    pub stream_key: u64,
    pub story_id: Option<u64>,
    pub comment_id: Option<u64>,
    pub title: Option<String>,
    pub header_chips: Vec<HnHeaderChip>,
    pub body_spans: Vec<RichTextSpan<HnLinkTarget>>,
    pub footer_pills: Vec<HnFooterPill>,
    pub nesting_depth: u16,
    pub is_collapsed: bool,
    pub is_filtered_stub: bool,
    pub is_op: bool,
    pub is_story_card: bool,
    pub width_mode: CardWidthMode,
    pub max_width_px: u32,
    pub external_url: Option<String>,
}

/// Projects an [`HnStory`] into a stream [`HnCardSpec`] for listings or thread root.
pub fn project_story_card(
    story: &HnStory,
    rank: Option<usize>,
    is_thread_root: bool,
    is_filtered_stub: bool,
    settings: &HnSettings,
    global_layout: CardLayoutSettings,
    ts_mode: TimestampDisplayMode,
) -> HnCardSpec {
    let layout = settings.effective_card_layout(global_layout);
    let key = format!("story:{}", story.id);
    let stream_key = crate::core::hn_card_stream_key(&key);

    if is_filtered_stub {
        return HnCardSpec {
            key,
            stream_key,
            story_id: Some(story.id),
            comment_id: None,
            title: None,
            header_chips: vec![HnHeaderChip {
                text: format!("[Filtered story #{} — click to reveal]", story.id),
                tone: HnCardTone::Muted,
                link: None,
                bold: false,
            }],
            body_spans: Vec::new(),
            footer_pills: Vec::new(),
            nesting_depth: 0,
            is_collapsed: false,
            is_filtered_stub: true,
            is_op: false,
            is_story_card: true,
            width_mode: layout.card_width_mode,
            max_width_px: layout.max_card_width,
            external_url: story.external_url().map(str::to_string),
        };
    }

    let mut header_chips = Vec::new();
    if let Some(r) = rank {
        header_chips.push(HnHeaderChip {
            text: format!("#{r}"),
            tone: HnCardTone::Muted,
            link: None,
            bold: true,
        });
    }
    if story.is_job() {
        header_chips.push(HnHeaderChip {
            text: "JOB".to_string(),
            tone: HnCardTone::Warning,
            link: None,
            bold: true,
        });
    }
    if !story.author.is_empty() {
        header_chips.push(HnHeaderChip {
            text: story.author.clone(),
            tone: HnCardTone::Accent,
            link: Some(HnLinkTarget::User(story.author.clone())),
            bold: true,
        });
    }
    if story.created_utc > 0 {
        header_chips.push(HnHeaderChip {
            text: format_hn_timestamp(story.created_utc, ts_mode),
            tone: HnCardTone::Muted,
            link: None,
            bold: false,
        });
    }
    if let Some(domain) = story.effective_domain() {
        header_chips.push(HnHeaderChip {
            text: format!("({domain})"),
            tone: HnCardTone::Secondary,
            link: story
                .external_url()
                .map(|u| HnLinkTarget::ExternalUrl(u.to_string())),
            bold: false,
        });
    }

    let mut body_spans = Vec::new();
    if is_thread_root {
        let mut title_span = RichTextSpan::plain(&story.title);
        title_span.bold = true;
        body_spans.push(title_span);
        if let Some(ext) = story.external_url() {
            body_spans.push(RichTextSpan::plain("\n"));
            body_spans.push(RichTextSpan::link(
                ext.to_string(),
                HnLinkTarget::ExternalUrl(ext.to_string()),
            ));
        }
        if let Some(ref html) = story.text_html {
            let parsed = parse_hn_html(html);
            if !parsed.is_empty() {
                body_spans.push(RichTextSpan::plain("\n\n"));
                body_spans.extend(parsed);
            }
        }
    } else {
        // Listing card: title opens discussion, external URL pill opens article.
        let mut title_span = RichTextSpan::link(&story.title, HnLinkTarget::Item(story.id));
        title_span.style = RichTextStyle::Plain;
        title_span.bold = false;
        body_spans.push(title_span);
        if let Some(ext) = story.external_url() {
            body_spans.push(RichTextSpan::plain("\n"));
            body_spans.push(RichTextSpan::link(
                ext.to_string(),
                HnLinkTarget::ExternalUrl(ext.to_string()),
            ));
        } else if let Some(ref html) = story.text_html {
            let snippet = crate::store::make_snippet(&hn_html_to_plain_text(html), 220);
            if !snippet.is_empty() {
                body_spans.push(RichTextSpan::plain("\n"));
                body_spans.push(RichTextSpan::styled(snippet, RichTextStyle::Muted));
            }
        }
    }

    let mut footer_pills = vec![HnFooterPill {
        label: format!("▲ {} pts", story.score),
        tone: HnCardTone::Warning,
        link: None,
    }];
    if !story.is_job() {
        footer_pills.push(HnFooterPill {
            label: format!("{} comments", story.descendants),
            tone: HnCardTone::Secondary,
            link: Some(HnLinkTarget::Item(story.id)),
        });
    }
    if let Some(ext) = story.external_url() {
        let domain_label = story
            .effective_domain()
            .unwrap_or_else(|| "link".to_string());
        footer_pills.push(HnFooterPill {
            label: domain_label,
            tone: HnCardTone::Accent,
            link: Some(HnLinkTarget::ExternalUrl(ext.to_string())),
        });
    }

    HnCardSpec {
        key,
        stream_key,
        story_id: Some(story.id),
        comment_id: None,
        title: Some(story.title.clone()),
        header_chips,
        body_spans,
        footer_pills,
        nesting_depth: 0,
        is_collapsed: false,
        is_filtered_stub: false,
        is_op: is_thread_root,
        is_story_card: true,
        width_mode: layout.card_width_mode,
        max_width_px: layout.max_card_width,
        external_url: story.external_url().map(str::to_string),
    }
}

/// Projects an [`HnUserProfile`] into a pinned header card at the top of a user listing.
pub fn project_user_profile_card(
    profile: &HnUserProfile,
    settings: &HnSettings,
    global_layout: CardLayoutSettings,
    ts_mode: TimestampDisplayMode,
) -> HnCardSpec {
    let layout = settings.effective_card_layout(global_layout);
    let key = format!("user:{}", profile.id);
    let stream_key = crate::core::hn_card_stream_key(&key);
    let mut header_chips = vec![
        HnHeaderChip {
            text: format!("u/{}", profile.id),
            tone: HnCardTone::Accent,
            link: None,
            bold: true,
        },
        HnHeaderChip {
            text: format!("{} karma", profile.karma),
            tone: HnCardTone::Warning,
            link: None,
            bold: false,
        },
    ];
    if profile.created_utc > 0 {
        header_chips.push(HnHeaderChip {
            text: format!(
                "joined {}",
                format_hn_timestamp(profile.created_utc, ts_mode)
            ),
            tone: HnCardTone::Muted,
            link: None,
            bold: false,
        });
    }
    let body_spans = profile
        .about_html
        .as_deref()
        .map(parse_hn_html)
        .unwrap_or_default();

    HnCardSpec {
        key,
        stream_key,
        story_id: None,
        comment_id: None,
        title: Some(profile.id.clone()),
        header_chips,
        body_spans,
        footer_pills: vec![HnFooterPill {
            label: format!("{} submissions", profile.submitted.len()),
            tone: HnCardTone::Muted,
            link: None,
        }],
        nesting_depth: 0,
        is_collapsed: false,
        is_filtered_stub: false,
        is_op: true,
        is_story_card: false,
        width_mode: layout.card_width_mode,
        max_width_px: layout.max_card_width,
        external_url: None,
    }
}

/// Projects an [`HnFlatCommentRow`] into a stream [`HnCardSpec`].
pub fn project_comment_card(
    row: &HnFlatCommentRow,
    story_author: &str,
    is_filtered_stub: bool,
    settings: &HnSettings,
    global_layout: CardLayoutSettings,
    ts_mode: TimestampDisplayMode,
) -> HnCardSpec {
    let layout = settings.effective_card_layout(global_layout);
    let key = format!("comment:{}", row.comment.id);
    let stream_key = crate::core::hn_card_stream_key(&key);
    let is_op = !story_author.is_empty() && row.comment.author == story_author;

    if is_filtered_stub {
        return HnCardSpec {
            key,
            stream_key,
            story_id: None,
            comment_id: Some(row.comment.id),
            title: None,
            header_chips: vec![HnHeaderChip {
                text: format!(
                    "[Filtered comment by {} — click to reveal]",
                    row.comment.author
                ),
                tone: HnCardTone::Muted,
                link: None,
                bold: false,
            }],
            body_spans: Vec::new(),
            footer_pills: Vec::new(),
            nesting_depth: row.visual_depth,
            is_collapsed: false,
            is_filtered_stub: true,
            is_op,
            is_story_card: false,
            width_mode: layout.card_width_mode,
            max_width_px: layout.max_card_width,
            external_url: None,
        };
    }

    let mut header_chips = vec![HnHeaderChip {
        text: row.comment.author.clone(),
        tone: if is_op {
            HnCardTone::Success
        } else {
            HnCardTone::Accent
        },
        link: (!row.comment.deleted && !row.comment.author.starts_with('['))
            .then(|| HnLinkTarget::User(row.comment.author.clone())),
        bold: true,
    }];
    if is_op {
        header_chips.push(HnHeaderChip {
            text: "OP".to_string(),
            tone: HnCardTone::Success,
            link: None,
            bold: true,
        });
    }
    if row.comment.created_utc > 0 {
        header_chips.push(HnHeaderChip {
            text: format_hn_timestamp(row.comment.created_utc, ts_mode),
            tone: HnCardTone::Muted,
            link: None,
            bold: false,
        });
    }
    if row.is_collapsed {
        header_chips.push(HnHeaderChip {
            text: format!("[+{} collapsed]", row.descendant_count + 1),
            tone: HnCardTone::Warning,
            link: None,
            bold: false,
        });
    }

    let mut body_spans = Vec::new();
    if !row.is_collapsed {
        if let Some(parent_id) = row.parent_comment_id {
            let parent_label = match row.parent_author.as_deref() {
                Some(a) => format!("^ {a}"),
                None => format!("^ #{parent_id}"),
            };
            body_spans.push(RichTextSpan::link(
                parent_label,
                HnLinkTarget::JumpToComment(parent_id),
            ));
            if let Some(root_id) = row.root_comment_id
                && root_id != parent_id
            {
                body_spans.push(RichTextSpan::plain("  "));
                body_spans.push(RichTextSpan::link(
                    "^^ root",
                    HnLinkTarget::JumpToComment(root_id),
                ));
            }
            body_spans.push(RichTextSpan::plain("\n"));
        }

        if row.comment.deleted {
            body_spans.push(RichTextSpan::styled("[deleted]", RichTextStyle::Muted));
        } else if row.comment.dead {
            body_spans.push(RichTextSpan::styled("[dead]", RichTextStyle::Muted));
        } else {
            body_spans.extend(parse_hn_html(&row.comment.text_html));
        }
    }

    let mut footer_pills = Vec::new();
    if !row.child_ids.is_empty() {
        footer_pills.push(HnFooterPill {
            label: if row.child_ids.len() == 1 {
                "1 reply".to_string()
            } else {
                format!("{} replies", row.child_ids.len())
            },
            tone: HnCardTone::Muted,
            link: None,
        });
    }

    HnCardSpec {
        key,
        stream_key,
        story_id: None,
        comment_id: Some(row.comment.id),
        title: None,
        header_chips,
        body_spans,
        footer_pills,
        nesting_depth: row.visual_depth,
        is_collapsed: row.is_collapsed,
        is_filtered_stub: false,
        is_op,
        is_story_card: false,
        width_mode: layout.card_width_mode,
        max_width_px: layout.max_card_width,
        external_url: None,
    }
}

/// Projects an [`HnStory`] into a shared [`CatalogTileSpec`] for the virtualized `CatalogGrid`.
pub fn project_story_catalog_tile(
    story: &HnStory,
    rank: Option<usize>,
    is_focused: bool,
    is_matched: bool,
    is_selected: bool,
    ts_mode: TimestampDisplayMode,
) -> CatalogTileSpec {
    let key = format!("story:{}", story.id);
    let item_key = crate::core::hn_card_stream_key(&key);
    let mut eyebrow_parts = Vec::new();
    if let Some(r) = rank {
        eyebrow_parts.push(format!("#{r}"));
    }
    if !story.author.is_empty() {
        eyebrow_parts.push(story.author.clone());
    }
    if story.created_utc > 0 {
        eyebrow_parts.push(format_hn_timestamp(story.created_utc, ts_mode));
    }

    let domain = story.effective_domain();
    let (teaser, teaser_is_link) = if let Some(ref html) = story.text_html {
        (crate::store::make_snippet(&hn_html_to_plain_text(html), 220), false)
    } else if let Some(ref dom) = domain {
        (dom.clone(), true)
    } else {
        (String::new(), false)
    };

    let stats_line = if story.is_job() {
        format!("▲ {} pts · JOB", story.score)
    } else {
        format!("▲ {} pts · {} comments", story.score, story.descendants)
    };

    CatalogTileSpec {
        item_key,
        thumbnail: None,
        thumbnail_dims: None,
        media_badge: None,
        sensitive_blurred: false,
        header_eyebrow: (!eyebrow_parts.is_empty()).then(|| eyebrow_parts.join(" · ")),
        title: Some(story.title.clone()),
        title_normal_weight: true,
        flair: story.is_job().then(|| "JOB".to_string()),
        teaser,
        teaser_is_link,
        stats_line,
        is_focused,
        is_matched,
        is_selected,
        is_sticky: false,
        hint_id: Some(format!("cat:{item_key}")),
    }
}
