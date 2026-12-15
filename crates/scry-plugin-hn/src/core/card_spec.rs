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
    pub root_comment_id: Option<u64>,
    pub flat_path: Vec<u64>,
    pub is_inline_nested: bool,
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

impl HnCardSpec {
    /// Computes the outer card width for this card in `Expand`, `Fixed`, or `Tight` mode,
    /// accounting for its visual nesting indentation.
    pub fn outer_width_px(&self, stream_avail_w: f32, font_scale: f32) -> f32 {
        let indent_px =
            (f32::from(self.nesting_depth) * scry_core::NESTED_CARD_RAIL_INDENT_PX).min(160.0);
        let avail_w = scry_core::child_nested_avail_width(stream_avail_w, indent_px);
        let own_tight_w = if self.width_mode == CardWidthMode::Tight {
            self.tight_width_px(avail_w, font_scale)
        } else {
            0.0
        };
        scry_core::compute_nested_card_outer_width(
            self.width_mode,
            self.max_width_px as f32,
            avail_w,
            own_tight_w,
            0.0,
            0.0,
        )
    }

    /// Estimates a tight outer card width in logical pixels from header chips, longest body line,
    /// and footer pills, capped at `max_width_px` (when non-zero) and `avail_w`.
    pub fn tight_width_px(&self, avail_w: f32, font_scale: f32) -> f32 {
        let scale = font_scale.max(0.5);
        let max_w = self.max_width_px as f32;
        let cap = if max_w > 0.0 {
            max_w.max(260.0).min(avail_w.max(260.0))
        } else {
            avail_w.max(260.0)
        };

        let mut natural_w: f32 = 260.0;

        if !self.header_chips.is_empty() {
            let hdr_w: f32 = self
                .header_chips
                .iter()
                .map(|c| {
                    let cw = (if c.bold { 7.8 } else { 7.2 }) * scale;
                    c.text.chars().count() as f32 * cw + 12.0
                })
                .sum::<f32>()
                + 36.0;
            natural_w = natural_w.max(hdr_w);
        }

        if !self.body_spans.is_empty() {
            let mut cur_line_w = 0.0_f32;
            let mut max_line_w = 0.0_f32;
            for span in &self.body_spans {
                let cw = match span.style {
                    RichTextStyle::InlineCode | RichTextStyle::BlockCode => 8.2 * scale,
                    _ if span.bold => 8.0 * scale,
                    _ => 7.4 * scale,
                };
                for (i, seg) in span.text.split('\n').enumerate() {
                    if i > 0 {
                        max_line_w = max_line_w.max(cur_line_w);
                        cur_line_w = 0.0;
                    }
                    cur_line_w += seg.chars().count() as f32 * cw;
                }
            }
            max_line_w = max_line_w.max(cur_line_w);
            natural_w = natural_w.max(max_line_w + 36.0);
        }

        if !self.footer_pills.is_empty() && !self.is_collapsed {
            let ftr_w: f32 = self
                .footer_pills
                .iter()
                .map(|p| p.label.chars().count() as f32 * (7.0 * scale) + 14.0)
                .sum::<f32>()
                + 32.0;
            natural_w = natural_w.max(ftr_w);
        }

        natural_w.min(cap).max(260.0_f32.min(avail_w.max(120.0)))
    }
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
            root_comment_id: None,
            flat_path: Vec::new(),
            is_inline_nested: false,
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
        // Listing card: topic text renders in normal primary color (card click opens discussion);
        // external URL renders below in link accent color.
        body_spans.push(RichTextSpan::plain(&story.title));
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
        root_comment_id: None,
        flat_path: Vec::new(),
        is_inline_nested: false,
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
        root_comment_id: None,
        flat_path: Vec::new(),
        is_inline_nested: false,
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
#[allow(clippy::too_many_arguments)]
pub fn project_comment_card(
    row: &HnFlatCommentRow,
    story_author: &str,
    is_filtered_stub: bool,
    flat_path: Vec<u64>,
    flat_replies_expanded: bool,
    settings: &HnSettings,
    global_layout: CardLayoutSettings,
    ts_mode: TimestampDisplayMode,
) -> HnCardSpec {
    let layout = settings.effective_card_layout(global_layout);
    let is_inline_nested = flat_path.len() > 1;
    let key = if flat_path.len() > 1 {
        crate::core::HnTabSession::flat_card_key_for_path(&flat_path)
    } else {
        format!("comment:{}", row.comment.id)
    };
    let stream_key = crate::core::hn_card_stream_key(&key);
    let is_op = !story_author.is_empty() && row.comment.author == story_author;
    let root_comment_id = row.root_comment_id.or(Some(row.comment.id));

    if is_filtered_stub {
        return HnCardSpec {
            key,
            stream_key,
            story_id: None,
            comment_id: Some(row.comment.id),
            root_comment_id,
            flat_path,
            is_inline_nested,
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
        let count_str = if row.child_ids.len() == 1 {
            "1 reply".to_string()
        } else {
            format!("{} replies", row.child_ids.len())
        };
        if !flat_path.is_empty() {
            let label = if flat_replies_expanded {
                format!("▼ {count_str}")
            } else {
                format!("▸ {count_str}")
            };
            footer_pills.push(HnFooterPill {
                label,
                tone: if flat_replies_expanded {
                    HnCardTone::Accent
                } else {
                    HnCardTone::Secondary
                },
                link: Some(HnLinkTarget::ToggleFlatReplies(flat_path.clone())),
            });
        } else {
            footer_pills.push(HnFooterPill {
                label: count_str,
                tone: HnCardTone::Muted,
                link: None,
            });
        }
    }

    HnCardSpec {
        key,
        stream_key,
        story_id: None,
        comment_id: Some(row.comment.id),
        root_comment_id,
        flat_path,
        is_inline_nested,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::comment::{HnComment, HnFlatCommentRow};

    #[test]
    fn tight_width_shrinks_short_comments_and_topic_uses_plain_color() {
        let mut settings = HnSettings::default();
        let layout = CardLayoutSettings {
            card_width_mode: CardWidthMode::Tight,
            max_card_width: 820,
            ..Default::default()
        };

        let story = HnStory {
            id: 101,
            title: "Show HN: Scry".to_string(),
            author: "op".to_string(),
            score: 42,
            descendants: 5,
            created_utc: 1700000000,
            url: Some("https://example.com/scry".to_string()),
            domain: Some("example.com".to_string()),
            text_html: None,
            item_type: "story".to_string(),
            dead: false,
            deleted: false,
            kids: Vec::new(),
        };
        let story_card = project_story_card(
            &story,
            Some(1),
            false,
            false,
            &settings,
            layout,
            TimestampDisplayMode::Relative,
        );
        assert_eq!(story_card.body_spans[0].style, RichTextStyle::Plain);
        assert!(story_card.body_spans[0].link.is_none());
        assert!(
            story_card
                .body_spans
                .iter()
                .any(|s| s.style == RichTextStyle::Accent && s.link.is_some())
        );

        let short_row = HnFlatCommentRow {
            comment: HnComment {
                id: 201,
                parent_id: 101,
                author: "a".to_string(),
                created_utc: 1700000100,
                text_html: "Nice!".to_string(),
                dead: false,
                deleted: false,
                depth: 0,
            },
            visual_depth: 0,
            parent_comment_id: None,
            parent_author: None,
            root_comment_id: None,
            descendant_count: 0,
            is_collapsed: false,
            child_ids: Vec::new(),
        };
        let short_card = project_comment_card(
            &short_row,
            "op",
            false,
            vec![201],
            false,
            &settings,
            layout,
            TimestampDisplayMode::Relative,
        );
        let short_w = short_card.tight_width_px(1200.0, 1.0);
        assert!(
            short_w < 500.0,
            "Short comment in Tight mode should shrink-wrap, got {short_w}"
        );

        let mut long_row = short_row;
        long_row.comment.text_html = "word ".repeat(80);
        let long_card = project_comment_card(
            &long_row,
            "op",
            false,
            vec![201],
            false,
            &settings,
            layout,
            TimestampDisplayMode::Relative,
        );
        let long_w = long_card.tight_width_px(1200.0, 1.0);
        assert!((long_w - 820.0).abs() < 1.0, "Long comment should cap at max_width_px");

        settings.hide_dead_comments = true;
    }
}
