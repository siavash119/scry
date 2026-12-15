//! Toolkit-independent card, recursive nested tree, and catalog-tile projections for `ForumPlugin`.

use std::borrow::Cow;
use std::collections::HashSet;

use scry_core::{
    CardLayoutSettings, CardPadding, CardWidthMode, CatalogTileSpec, HeaderItemSpec,
    NestedCardWidthTree, RichTextSpan, RichTextStyle, TimestampDisplayMode, UniversalCardSpec,
};

use crate::model::forum::{
    ForumLinkTarget, ForumMemberProfile, ForumPost, ForumSiteIndexPage, ForumThreadSummary,
    PostEmbed, PostMediaItem, SubforumSummary,
};
use crate::model::route::ForumRoute;
use crate::model::settings::ForumSettings;
use crate::model::site::ForumSite;

pub const ROOT_CARD_PADDING: CardPadding = CardPadding {
    top: 10.0,
    right: 12.0,
    bottom: 10.0,
    left: 12.0,
};

pub const NESTED_CARD_PADDING: CardPadding = CardPadding {
    top: 8.0,
    right: 10.0,
    bottom: 8.0,
    left: 10.0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForumCardTone {
    Primary,
    Secondary,
    Muted,
    Accent,
    Success,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForumHeaderChip {
    pub text: String,
    pub tone: ForumCardTone,
    pub link: Option<ForumLinkTarget>,
    pub bold: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForumFooterPill {
    pub label: String,
    pub tone: ForumCardTone,
    pub link: Option<ForumLinkTarget>,
}

/// Toolkit-independent card specification rendered identically by `ForumIcedView` and `ForumEguiView`.
#[derive(Debug, Clone)]
pub struct ForumCardSpec {
    pub key: String,
    pub stream_key: u64,
    pub post_id: Option<u64>,
    pub thread_route: Option<ForumRoute>,
    pub subforum_route: Option<ForumRoute>,
    pub flat_path: Vec<u64>,
    pub is_inline_nested: bool,
    pub header_chips: Vec<ForumHeaderChip>,
    pub body_spans: Vec<RichTextSpan<ForumLinkTarget>>,
    pub media: Vec<PostMediaItem>,
    pub embeds: Vec<PostEmbed>,
    pub footer_pills: Vec<ForumFooterPill>,
    pub raw_depth: u16,
    pub is_filtered_stub: bool,
    pub is_op: bool,
    pub is_sticky: bool,
    pub is_category_header: bool,
    pub width_mode: CardWidthMode,
    pub max_width_px: u32,
}

impl ForumCardSpec {
    /// Builds a declarative [`UniversalCardSpec`] matching rendered header, body, code blocks,
    /// and footer pills so `scry_iced::compute_universal_card_width` and
    /// `scry_egui::compute_egui_card_width` measure exact rendered font metrics for `Tight` mode.
    pub fn to_universal_card_spec(
        &self,
        font_scale: f32,
        padding: CardPadding,
        for_screenshot: bool,
    ) -> UniversalCardSpec<'static> {
        let scale = font_scale.clamp(0.5, 3.0);
        let header_pt = (12.0 * scale).round().max(8.0);
        let footer_pt = (11.5 * scale).round().max(8.0);
        let body_pt = (13.0 * scale).round();

        let header_items: Vec<HeaderItemSpec<'static>> = self
            .header_chips
            .iter()
            .map(|chip| HeaderItemSpec {
                label: Cow::Owned(chip.text.clone()),
                font_size: header_pt,
                horizontal_padding: if chip.link.is_some() && !for_screenshot {
                    8.0
                } else {
                    0.0
                },
            })
            .collect();

        let mut mono_max_line_w = 0.0_f32;
        let body_text = if self.is_filtered_stub {
            Some(Cow::Borrowed("Click to reveal filtered item"))
        } else if !self.body_spans.is_empty() {
            let mut plain = String::new();
            let mut cur_line_w = 0.0_f32;
            let mut line_has_mono = false;
            for span in &self.body_spans {
                plain.push_str(&span.text);
                let is_mono = matches!(
                    span.style,
                    RichTextStyle::InlineCode | RichTextStyle::BlockCode
                );
                let cw = if is_mono {
                    body_pt * 0.64
                } else if span.bold {
                    body_pt * 0.58
                } else {
                    body_pt * 0.54
                };
                for (i, seg) in span.text.split('\n').enumerate() {
                    if i > 0 {
                        if line_has_mono {
                            mono_max_line_w = mono_max_line_w.max(cur_line_w);
                        }
                        cur_line_w = 0.0;
                        line_has_mono = false;
                    }
                    if is_mono {
                        line_has_mono = true;
                    }
                    cur_line_w += (seg.chars().count() as f32) * cw;
                }
            }
            if line_has_mono {
                mono_max_line_w = mono_max_line_w.max(cur_line_w);
            }
            if mono_max_line_w > 0.0 {
                mono_max_line_w = (mono_max_line_w + 14.0).ceil();
            }
            if plain.is_empty() {
                None
            } else {
                Some(Cow::Owned(plain))
            }
        } else {
            None
        };

        let mut footer_min_width = 0.0_f32;
        if !self.footer_pills.is_empty() {
            for (i, pill) in self.footer_pills.iter().enumerate() {
                if i > 0 {
                    footer_min_width += 10.0;
                }
                let pad = if pill.link.is_some() && !for_screenshot {
                    8.0
                } else {
                    0.0
                };
                footer_min_width += (pill.label.chars().count() as f32) * (footer_pt * 0.56) + pad;
            }
            footer_min_width = footer_min_width.ceil();
        }
        if !self.embeds.is_empty() {
            let embed_w = self
                .embeds
                .iter()
                .map(|e| (e.label.chars().count() as f32) * (footer_pt * 0.58) + 16.0)
                .sum::<f32>();
            footer_min_width = footer_min_width.max(embed_w.ceil());
        }
        if !self.media.is_empty() {
            footer_min_width = footer_min_width.max(240.0);
        }
        footer_min_width = footer_min_width.max(mono_max_line_w);

        UniversalCardSpec {
            font_scale: scale,
            is_compact: false,
            padding,
            header_items,
            body_text,
            footer_min_width,
            ..UniversalCardSpec::default()
        }
    }

    pub fn tight_width_px(&self, avail_w: f32, font_scale: f32) -> f32 {
        let u_spec = self.to_universal_card_spec(font_scale, ROOT_CARD_PADDING, false);
        scry_core::compute_universal_card_width(
            &u_spec,
            avail_w.max(160.0),
            self.max_width_px as f32,
            None,
        )
    }
}

/// Recursive nested post card node for `ForumIcedView` and `ForumEguiView`.
#[derive(Debug, Clone)]
pub struct ForumNestedCardNode {
    pub item_key: u64,
    pub card_idx: usize,
    pub spec: ForumCardSpec,
    pub raw_depth: u16,
    pub children: Vec<ForumNestedCardNode>,
}

/// Folds pre-order `(item_key, ForumCardSpec)` cards into a recursive forest of
/// [`ForumNestedCardNode`]s preserving every card's exact `card_idx` 1-to-1.
pub fn build_forum_nested_tree(cards: Vec<(u64, ForumCardSpec)>) -> Vec<ForumNestedCardNode> {
    let mut roots: Vec<ForumNestedCardNode> = Vec::new();
    let mut stack: Vec<ForumNestedCardNode> = Vec::new();

    for (card_idx, (item_key, spec)) in cards.into_iter().enumerate() {
        let raw_depth = spec.raw_depth;
        let node = ForumNestedCardNode {
            item_key,
            card_idx,
            spec,
            raw_depth,
            children: Vec::new(),
        };
        while let Some(top) = stack.last() {
            if top.raw_depth >= node.raw_depth {
                if let Some(finished) = stack.pop() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(finished);
                    } else {
                        roots.push(finished);
                    }
                }
            } else {
                break;
            }
        }
        stack.push(node);
    }

    while let Some(finished) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }
    roots
}

/// Resolves outer card widths bottom-up for a recursive [`ForumNestedCardNode`] subtree.
#[allow(clippy::too_many_arguments)]
pub fn resolve_forum_nested_tree_widths(
    root: &ForumNestedCardNode,
    stream_avail_w: f32,
    max_visual_depth: u16,
    root_rail_overhead: f32,
    nested_rail_overhead: f32,
    measure_tight: &impl Fn(&ForumCardSpec, CardPadding, f32) -> f32,
) -> NestedCardWidthTree {
    fn resolve_rec(
        node: &ForumNestedCardNode,
        visual_depth: u16,
        max_visual_depth: u16,
        avail_w: f32,
        root_rail_overhead: f32,
        nested_rail_overhead: f32,
        measure_tight: &impl Fn(&ForumCardSpec, CardPadding, f32) -> f32,
    ) -> NestedCardWidthTree {
        let is_nested = visual_depth > 0;
        let padding = if is_nested {
            NESTED_CARD_PADDING
        } else {
            ROOT_CARD_PADDING
        };
        let rail_overhead = if is_nested {
            nested_rail_overhead
        } else {
            root_rail_overhead
        };
        let can_indent = visual_depth < max_visual_depth;
        let child_avail = if can_indent {
            scry_core::child_nested_avail_width(avail_w, rail_overhead)
        } else {
            avail_w
        };
        let children: Vec<NestedCardWidthTree> = if can_indent {
            node.children
                .iter()
                .map(|c| {
                    resolve_rec(
                        c,
                        visual_depth.saturating_add(1),
                        max_visual_depth,
                        child_avail,
                        root_rail_overhead,
                        nested_rail_overhead,
                        measure_tight,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let max_child_outer = children
            .iter()
            .map(|c| c.outer_width)
            .fold(0.0_f32, f32::max);
        let own_tight_w = if node.spec.width_mode == CardWidthMode::Tight {
            measure_tight(&node.spec, padding, avail_w)
        } else {
            0.0
        };
        let outer_width = scry_core::compute_nested_card_outer_width(
            node.spec.width_mode,
            node.spec.max_width_px as f32,
            avail_w,
            own_tight_w,
            max_child_outer,
            if children.is_empty() {
                0.0
            } else {
                rail_overhead
            },
        );
        NestedCardWidthTree {
            outer_width,
            children,
        }
    }

    resolve_rec(
        root,
        0,
        max_visual_depth,
        stream_avail_w.max(200.0),
        root_rail_overhead,
        nested_rail_overhead,
        measure_tight,
    )
}

pub fn format_forum_timestamp(unix_secs: u64, mode: TimestampDisplayMode) -> String {
    if unix_secs == 0 {
        return String::new();
    }
    let now = crate::engine::now_unix();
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

/// Projects a [`ForumSiteIndexPage`] into categorized subforum cards.
pub fn project_site_index_cards(
    page: &ForumSiteIndexPage,
    filter_lower: &str,
    settings: &ForumSettings,
    global_layout: CardLayoutSettings,
    ts_mode: TimestampDisplayMode,
) -> Vec<(u64, ForumCardSpec)> {
    let layout = settings.effective_card_layout(global_layout);
    let mut out = Vec::new();
    for cat in &page.categories {
        let mut cat_subforums: Vec<&SubforumSummary> = Vec::new();
        for sf in &cat.subforums {
            if !filter_lower.is_empty()
                && !sf.title.to_ascii_lowercase().contains(filter_lower)
                && !sf.description.to_ascii_lowercase().contains(filter_lower)
                && !cat.title.to_ascii_lowercase().contains(filter_lower)
            {
                continue;
            }
            cat_subforums.push(sf);
        }
        if cat_subforums.is_empty() {
            continue;
        }
        let cat_key = format!("cat:{}:{}", page.site_id, cat.id);
        let cat_stream_key = crate::core::forum_card_stream_key(&cat_key);
        out.push((
            cat_stream_key,
            ForumCardSpec {
                key: cat_key,
                stream_key: cat_stream_key,
                post_id: None,
                thread_route: None,
                subforum_route: None,
                flat_path: Vec::new(),
                is_inline_nested: false,
                header_chips: vec![ForumHeaderChip {
                    text: cat.title.clone(),
                    tone: ForumCardTone::Accent,
                    link: None,
                    bold: true,
                }],
                body_spans: Vec::new(),
                media: Vec::new(),
                embeds: Vec::new(),
                footer_pills: Vec::new(),
                raw_depth: 0,
                is_filtered_stub: false,
                is_op: false,
                is_sticky: false,
                is_category_header: true,
                width_mode: layout.card_width_mode,
                max_width_px: layout.max_card_width,
            },
        ));

        for sf in cat_subforums {
            let route = ForumRoute::Subforum {
                site_id: page.site_id.clone(),
                subforum_id: sf.id,
                slug: sf.slug.clone(),
                page: 1,
            };
            let id_seg = sf
                .id
                .map_or_else(|| sf.slug.clone(), |id| id.to_string());
            let key = format!("subforum:{}:{id_seg}", page.site_id);
            let stream_key = crate::core::forum_card_stream_key(&key);
            let mut body_spans = vec![RichTextSpan::plain(&sf.title)];
            if !sf.description.is_empty() {
                body_spans.push(RichTextSpan::plain("\n"));
                body_spans.push(RichTextSpan::styled(&sf.description, RichTextStyle::Muted));
            }
            if let Some(ref latest) = sf.latest_thread_title {
                body_spans.push(RichTextSpan::plain("\n"));
                body_spans.push(RichTextSpan::styled(
                    format!("Latest: {latest}"),
                    RichTextStyle::Muted,
                ));
            }
            let mut footer_pills = Vec::new();
            if let Some(tc) = sf.thread_count {
                footer_pills.push(ForumFooterPill {
                    label: format!("{tc} threads"),
                    tone: ForumCardTone::Secondary,
                    link: None,
                });
            }
            if let Some(mc) = sf.message_count {
                footer_pills.push(ForumFooterPill {
                    label: format!("{mc} messages"),
                    tone: ForumCardTone::Muted,
                    link: None,
                });
            }
            if let Some(ts) = sf.latest_timestamp_unix {
                let ts_str = format_forum_timestamp(ts, ts_mode);
                if !ts_str.is_empty() {
                    footer_pills.push(ForumFooterPill {
                        label: ts_str,
                        tone: ForumCardTone::Muted,
                        link: None,
                    });
                }
            }

            out.push((
                stream_key,
                ForumCardSpec {
                    key,
                    stream_key,
                    post_id: None,
                    thread_route: None,
                    subforum_route: Some(route),
                    flat_path: Vec::new(),
                    is_inline_nested: false,
                    header_chips: vec![ForumHeaderChip {
                        text: sf.title.clone(),
                        tone: ForumCardTone::Primary,
                        link: None,
                        bold: true,
                    }],
                    body_spans,
                    media: Vec::new(),
                    embeds: Vec::new(),
                    footer_pills,
                    raw_depth: 0,
                    is_filtered_stub: false,
                    is_op: false,
                    is_sticky: false,
                    is_category_header: false,
                    width_mode: layout.card_width_mode,
                    max_width_px: layout.max_card_width,
                },
            ));
        }
    }
    out
}

/// Projects a [`ForumThreadSummary`] into a listing stream card.
pub fn project_thread_summary_card(
    site_id: &str,
    summary: &ForumThreadSummary,
    is_filtered_stub: bool,
    settings: &ForumSettings,
    global_layout: CardLayoutSettings,
    ts_mode: TimestampDisplayMode,
) -> ForumCardSpec {
    let layout = settings.effective_card_layout(global_layout);
    let key = format!("thread:{site_id}:{}", summary.thread_id);
    let stream_key = crate::core::forum_card_stream_key(&key);
    let route = ForumRoute::Thread {
        site_id: site_id.to_string(),
        thread_id: summary.thread_id,
        slug: summary.slug.clone(),
        page: 1,
        focus_post_id: None,
    };

    if is_filtered_stub {
        return ForumCardSpec {
            key,
            stream_key,
            post_id: None,
            thread_route: Some(route),
            subforum_route: None,
            flat_path: Vec::new(),
            is_inline_nested: false,
            header_chips: vec![ForumHeaderChip {
                text: format!("[Filtered thread #{} — click to reveal]", summary.thread_id),
                tone: ForumCardTone::Muted,
                link: None,
                bold: false,
            }],
            body_spans: Vec::new(),
            media: Vec::new(),
            embeds: Vec::new(),
            footer_pills: Vec::new(),
            raw_depth: 0,
            is_filtered_stub: true,
            is_op: false,
            is_sticky: summary.is_sticky,
            is_category_header: false,
            width_mode: layout.card_width_mode,
            max_width_px: layout.max_card_width,
        };
    }

    let mut header_chips = Vec::new();
    if summary.is_sticky {
        header_chips.push(ForumHeaderChip {
            text: "STICKY".to_string(),
            tone: ForumCardTone::Warning,
            link: None,
            bold: true,
        });
    }
    if summary.is_locked {
        header_chips.push(ForumHeaderChip {
            text: "LOCKED".to_string(),
            tone: ForumCardTone::Muted,
            link: None,
            bold: true,
        });
    }
    if let Some(ref pfx) = summary.prefix {
        header_chips.push(ForumHeaderChip {
            text: format!("[{pfx}]"),
            tone: ForumCardTone::Accent,
            link: None,
            bold: true,
        });
    }
    if !summary.author.is_empty() {
        header_chips.push(ForumHeaderChip {
            text: summary.author.clone(),
            tone: ForumCardTone::Accent,
            link: None,
            bold: true,
        });
    }
    if let Some(ref sf_title) = summary.subforum_title {
        let sf_link = summary.subforum_id.map(|sid| {
            ForumLinkTarget::Route(ForumRoute::Subforum {
                site_id: site_id.to_string(),
                subforum_id: Some(sid),
                slug: String::new(),
                page: 1,
            })
        });
        header_chips.push(ForumHeaderChip {
            text: sf_title.clone(),
            tone: ForumCardTone::Secondary,
            link: sf_link,
            bold: false,
        });
    }
    let ts = if summary.last_post_utc > 0 {
        summary.last_post_utc
    } else {
        summary.created_utc
    };
    if ts > 0 {
        header_chips.push(ForumHeaderChip {
            text: format_forum_timestamp(ts, ts_mode),
            tone: ForumCardTone::Muted,
            link: None,
            bold: false,
        });
    }

    // Topic text uses normal primary color (distinct from clickable accent URLs)
    let mut body_spans = vec![RichTextSpan::plain(&summary.title)];
    if let Some(ref snip) = summary.snippet
        && !snip.is_empty()
    {
        body_spans.push(RichTextSpan::plain("\n"));
        body_spans.push(RichTextSpan::styled(snip, RichTextStyle::Muted));
    }

    let mut footer_pills = vec![ForumFooterPill {
        label: format!("{} replies", summary.reply_count),
        tone: ForumCardTone::Secondary,
        link: Some(ForumLinkTarget::Route(route.clone())),
    }];
    if summary.view_count > 0 {
        footer_pills.push(ForumFooterPill {
            label: format!("{} views", summary.view_count),
            tone: ForumCardTone::Muted,
            link: None,
        });
    }
    if let Some(ref lp) = summary.last_poster {
        footer_pills.push(ForumFooterPill {
            label: format!("last: {lp}"),
            tone: ForumCardTone::Muted,
            link: None,
        });
    }

    ForumCardSpec {
        key,
        stream_key,
        post_id: None,
        thread_route: Some(route),
        subforum_route: None,
        flat_path: Vec::new(),
        is_inline_nested: false,
        header_chips,
        body_spans,
        media: Vec::new(),
        embeds: Vec::new(),
        footer_pills,
        raw_depth: 0,
        is_filtered_stub: false,
        is_op: false,
        is_sticky: summary.is_sticky,
        is_category_header: false,
        width_mode: layout.card_width_mode,
        max_width_px: layout.max_card_width,
    }
}

/// Projects a [`ForumPost`] into a thread stream card (either top-level or inline-nested reply).
#[allow(clippy::too_many_arguments)]
pub fn project_post_card(
    site: &ForumSite,
    post: &ForumPost,
    flat_path: Vec<u64>,
    reply_count: usize,
    replies_expanded: bool,
    revealed_spoilers: &HashSet<(u64, usize)>,
    is_filtered_stub: bool,
    settings: &ForumSettings,
    global_layout: CardLayoutSettings,
    ts_mode: TimestampDisplayMode,
) -> ForumCardSpec {
    let layout = settings.effective_card_layout(global_layout);
    let is_inline_nested = flat_path.len() > 1;
    let raw_depth = flat_path.len().saturating_sub(1) as u16;
    let key = if is_inline_nested {
        crate::core::ForumTabSession::flat_card_key_for_path(&flat_path)
    } else {
        format!("post:{}", post.post_id)
    };
    let stream_key = crate::core::forum_card_stream_key(&key);

    if is_filtered_stub {
        return ForumCardSpec {
            key,
            stream_key,
            post_id: Some(post.post_id),
            thread_route: None,
            subforum_route: None,
            flat_path,
            is_inline_nested,
            header_chips: vec![ForumHeaderChip {
                text: format!("[Filtered post by {} — click to reveal]", post.author),
                tone: ForumCardTone::Muted,
                link: None,
                bold: false,
            }],
            body_spans: Vec::new(),
            media: Vec::new(),
            embeds: Vec::new(),
            footer_pills: Vec::new(),
            raw_depth,
            is_filtered_stub: true,
            is_op: post.is_op,
            is_sticky: false,
            is_category_header: false,
            width_mode: layout.card_width_mode,
            max_width_px: layout.max_card_width,
        };
    }

    let author_link = post.author_id.map(|mid| {
        ForumLinkTarget::Route(ForumRoute::Member {
            site_id: site.site_id.clone(),
            member_id: mid,
            slug: post.author_slug.clone(),
        })
    });
    let mut header_chips = vec![ForumHeaderChip {
        text: post.author.clone(),
        tone: if post.is_op {
            ForumCardTone::Success
        } else {
            ForumCardTone::Accent
        },
        link: author_link,
        bold: true,
    }];
    if post.is_op {
        header_chips.push(ForumHeaderChip {
            text: "OP".to_string(),
            tone: ForumCardTone::Success,
            link: None,
            bold: true,
        });
    }
    if let Some(ref title) = post.author_title {
        header_chips.push(ForumHeaderChip {
            text: title.clone(),
            tone: ForumCardTone::Muted,
            link: None,
            bold: false,
        });
    }
    if post.created_utc > 0 {
        header_chips.push(ForumHeaderChip {
            text: format_forum_timestamp(post.created_utc, ts_mode),
            tone: ForumCardTone::Muted,
            link: None,
            bold: false,
        });
    }
    if let Some(num) = post.post_number {
        header_chips.push(ForumHeaderChip {
            text: format!("#{num}"),
            tone: ForumCardTone::Muted,
            link: Some(ForumLinkTarget::JumpToPost(post.post_id)),
            bold: false,
        });
    }

    // Expand any revealed spoilers inline in body_spans
    let mut body_spans = Vec::with_capacity(post.body_spans.len() + 2);
    for span in &post.body_spans {
        if let Some(ForumLinkTarget::ToggleSpoiler {
            post_id,
            spoiler_idx,
        }) = span.link
            && revealed_spoilers.contains(&(post_id, spoiler_idx))
            && let Some(sp) = post.spoilers.get(spoiler_idx)
        {
            body_spans.push(RichTextSpan::link(
                format!("[Hide Spoiler: {}]", sp.title),
                ForumLinkTarget::ToggleSpoiler {
                    post_id,
                    spoiler_idx,
                },
            ));
            body_spans.push(RichTextSpan::plain("\n"));
            body_spans.push(RichTextSpan::styled(
                sp.body_text.clone(),
                RichTextStyle::Muted,
            ));
        } else {
            body_spans.push(span.clone());
        }
    }

    let mut footer_pills = Vec::new();
    if reply_count > 0 {
        let count_str = if reply_count == 1 {
            "1 reply".to_string()
        } else {
            format!("{reply_count} replies")
        };
        let label = if replies_expanded {
            format!("▼ {count_str}")
        } else {
            format!("▸ {count_str}")
        };
        footer_pills.push(ForumFooterPill {
            label,
            tone: if replies_expanded {
                ForumCardTone::Accent
            } else {
                ForumCardTone::Secondary
            },
            link: Some(ForumLinkTarget::ToggleInlineReplies(flat_path.clone())),
        });
    }
    if let Some(ref rx) = post.reaction_summary {
        footer_pills.push(ForumFooterPill {
            label: rx.clone(),
            tone: ForumCardTone::Muted,
            link: None,
        });
    }

    ForumCardSpec {
        key,
        stream_key,
        post_id: Some(post.post_id),
        thread_route: None,
        subforum_route: None,
        flat_path,
        is_inline_nested,
        header_chips,
        body_spans,
        media: post.media.clone(),
        embeds: post.embeds.clone(),
        footer_pills,
        raw_depth,
        is_filtered_stub: false,
        is_op: post.is_op,
        is_sticky: false,
        is_category_header: false,
        width_mode: layout.card_width_mode,
        max_width_px: layout.max_card_width,
    }
}

/// Projects a [`ForumMemberProfile`] into a stream card.
pub fn project_member_card(
    profile: &ForumMemberProfile,
    settings: &ForumSettings,
    global_layout: CardLayoutSettings,
) -> ForumCardSpec {
    let layout = settings.effective_card_layout(global_layout);
    let key = format!("member:{}:{}", profile.site_id, profile.member_id);
    let stream_key = crate::core::forum_card_stream_key(&key);
    let mut header_chips = vec![ForumHeaderChip {
        text: profile.username.clone(),
        tone: ForumCardTone::Accent,
        link: None,
        bold: true,
    }];
    if let Some(ref title) = profile.title {
        header_chips.push(ForumHeaderChip {
            text: title.clone(),
            tone: ForumCardTone::Secondary,
            link: None,
            bold: false,
        });
    }
    let mut body_spans = Vec::new();
    if let Some(ref notice) = profile.restricted_notice {
        body_spans.push(RichTextSpan::styled(notice, RichTextStyle::Muted));
    } else if let Some(ref about) = profile.about_text {
        body_spans.push(RichTextSpan::plain(about));
    }
    let mut footer_pills = Vec::new();
    if let Some(mc) = profile.message_count {
        footer_pills.push(ForumFooterPill {
            label: format!("{mc} messages"),
            tone: ForumCardTone::Secondary,
            link: None,
        });
    }
    if let Some(rx) = profile.reaction_score {
        footer_pills.push(ForumFooterPill {
            label: format!("{rx} reaction score"),
            tone: ForumCardTone::Muted,
            link: None,
        });
    }
    ForumCardSpec {
        key,
        stream_key,
        post_id: None,
        thread_route: None,
        subforum_route: None,
        flat_path: Vec::new(),
        is_inline_nested: false,
        header_chips,
        body_spans,
        media: Vec::new(),
        embeds: Vec::new(),
        footer_pills,
        raw_depth: 0,
        is_filtered_stub: false,
        is_op: true,
        is_sticky: false,
        is_category_header: false,
        width_mode: layout.card_width_mode,
        max_width_px: layout.max_card_width,
    }
}

/// Projects a [`ForumThreadSummary`] into a shared [`CatalogTileSpec`] for virtualized `CatalogGrid`.
pub fn project_thread_catalog_tile(
    site_id: &str,
    summary: &ForumThreadSummary,
    is_focused: bool,
    is_matched: bool,
    is_selected: bool,
    ts_mode: TimestampDisplayMode,
) -> CatalogTileSpec {
    let key = format!("thread:{site_id}:{}", summary.thread_id);
    let item_key = crate::core::forum_card_stream_key(&key);
    let mut eyebrow = Vec::new();
    if summary.is_sticky {
        eyebrow.push("STICKY".to_string());
    }
    if let Some(ref pfx) = summary.prefix {
        eyebrow.push(format!("[{pfx}]"));
    }
    if !summary.author.is_empty() {
        eyebrow.push(summary.author.clone());
    }
    let ts = if summary.last_post_utc > 0 {
        summary.last_post_utc
    } else {
        summary.created_utc
    };
    if ts > 0 {
        eyebrow.push(format_forum_timestamp(ts, ts_mode));
    }

    let mut stats = vec![format!("{}R", summary.reply_count)];
    if summary.view_count > 0 {
        stats.push(format!("{}V", summary.view_count));
    }

    let teaser = summary
        .subforum_title
        .clone()
        .or_else(|| summary.last_poster.as_ref().map(|lp| format!("last: {lp}")))
        .unwrap_or_default();

    CatalogTileSpec {
        item_key,
        thumbnail: None,
        thumbnail_dims: None,
        media_badge: None,
        sensitive_blurred: false,
        header_eyebrow: (!eyebrow.is_empty()).then(|| eyebrow.join(" · ")),
        title: Some(summary.title.clone()),
        title_normal_weight: true,
        teaser,
        teaser_is_link: false,
        stats_line: stats.join(" / "),
        is_focused,
        is_matched,
        is_selected,
        flair: summary.prefix.clone(),
        is_sticky: summary.is_sticky,
        hint_id: Some(format!("cat:{item_key}")),
    }
}
