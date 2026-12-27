//! Toolkit-free [`RedditCardSpec`] projection for [`RedditSubmission`], [`RedditComment`],
//! and [`RedditMoreStub`], shared identically by `RedditIcedView` and `RedditEguiView`.

use std::collections::HashSet;

use scry_core::{
    CardWidthMode, MarkdownLinkTarget, MediaExpansionMode, RichTextSpan, RichTextStyle,
    TimestampDisplayMode, parse_markdown_spans,
};
use scry_plugin_sdk::format_post_timestamp;

use crate::model::comment::{RedditComment, RedditMoreStub};
use crate::model::route::RedditRoute;
use crate::model::settings::RedditSettings;
use crate::model::submission::{RedditMediaKind, RedditSubmission, is_gif_url};

/// Projects a [`RedditSubmission`] into a toolkit-agnostic [`scry_core::CatalogTileSpec`] for the
/// shared `CatalogGrid` renderer.
#[allow(clippy::too_many_arguments)]
pub fn build_reddit_catalog_tile_spec(
    sub: &RedditSubmission,
    item_key: u64,
    media_key: Option<scry_core::MediaKey>,
    settings: &RedditSettings,
    timestamp_mode: TimestampDisplayMode,
    revealed_sensitive: &HashSet<String>,
    is_focused: bool,
    is_matched: bool,
    is_selected: bool,
) -> scry_core::CatalogTileSpec {
    let ts = format_post_timestamp(sub.created_utc, timestamp_mode, None);
    let eyebrow = if ts.is_empty() {
        format!("r/{}", sub.subreddit)
    } else {
        format!("r/{} · {}", sub.subreddit, ts)
    };
    let media_badge = match &sub.media {
        RedditMediaKind::SelfText => None,
        RedditMediaKind::Image { url, .. } => is_gif_url(url).then(|| "GIF".to_string()),
        RedditMediaKind::Gallery { items } => {
            (items.len() > 1).then(|| format!("1/{}", items.len()))
        }
        RedditMediaKind::Video { .. } => Some("Video".to_string()),
        RedditMediaKind::ExternalLink { domain, .. } => {
            (!domain.trim().is_empty()).then(|| domain.clone())
        }
    };
    let is_sensitive =
        (sub.over_18 && settings.blur_nsfw_media) || (sub.spoiler && settings.blur_spoiler_media);
    let sensitive_blurred = is_sensitive && !revealed_sensitive.contains(&sub.id);

    let (teaser, teaser_is_link) = if !sub.selftext.trim().is_empty() {
        (sub.selftext.clone(), false)
    } else if !sub.domain.trim().is_empty() && !sub.domain.starts_with("self.") {
        (sub.domain.clone(), true)
    } else {
        (format!("u/{}", sub.author), false)
    };
    let stats_line = format!("▲ {} · {} comments", sub.score, sub.num_comments);

    let thumbnail_dims = match &sub.media {
        RedditMediaKind::Image {
            width: Some(w),
            height: Some(h),
            ..
        }
        | RedditMediaKind::Video {
            width: Some(w),
            height: Some(h),
            ..
        } if *w > 0 && *h > 0 => Some((*w, *h)),
        RedditMediaKind::Gallery { items } => items.first().and_then(|it| match (it.width, it.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
            _ => None,
        }),
        _ => None,
    };

    scry_core::CatalogTileSpec {
        item_key,
        thumbnail: media_key,
        thumbnail_dims,
        media_badge,
        sensitive_blurred,
        header_eyebrow: Some(eyebrow),
        title: Some(sub.title.clone()),
        title_normal_weight: true,
        flair: sub.flair_text.clone(),
        teaser,
        teaser_is_link,
        stats_line,
        is_focused,
        is_matched,
        is_selected,
        is_sticky: sub.stickied,
        hint_id: Some(format!("cat:{item_key}")),
        ..Default::default()
    }
}

/// Returns the preferred thumbnail URL (if any) for a [`RedditSubmission`].
pub fn submission_catalog_thumb_url(sub: &RedditSubmission) -> Option<&str> {
    match &sub.media {
        RedditMediaKind::SelfText => None,
        RedditMediaKind::Image { thumb_url, url, .. } => {
            thumb_url.as_deref().or(Some(url.as_str()))
        }
        RedditMediaKind::Gallery { items } => items
            .first()
            .and_then(|it| it.thumb_url.as_deref().or(Some(it.url.as_str()))),
        RedditMediaKind::Video { poster_url, .. } => poster_url.as_deref(),
        RedditMediaKind::ExternalLink { thumb_url, .. } => thumb_url.as_deref(),
    }
}

/// Interactive link target emitted from Reddit rich-text spans and card actions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RedditLinkTarget {
    Route(RedditRoute),
    ExternalUrl(String),
    ExternalVideo(String),
    ToggleCollapse(String),
    /// Toggle inline nested replies beneath a comment path (`[root_id, ...nested_ids]`) in Flat mode.
    ToggleFlatReplies(Vec<String>),
    LoadMore {
        stub_id: String,
        parent_id: String,
        children_ids: Vec<String>,
        depth: u16,
    },
    ToggleArchiveThread(String),
    RevealSensitive(String),
    RevealStub(String),
    JumpToComment(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedditCardTone {
    Primary,
    Secondary,
    Muted,
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

#[derive(Debug, Clone)]
pub enum RedditHeaderItem {
    Badge {
        label: String,
        tone: RedditCardTone,
    },
    Text {
        text: String,
        tone: RedditCardTone,
        bold: bool,
    },
}

#[derive(Debug, Clone)]
pub struct RedditMediaTile {
    pub thumb_key: String,
    pub full_key: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub badge: Option<String>,
    pub is_video: bool,
    pub is_gif: bool,
    pub is_external_link: bool,
    pub alt_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RedditMediaGrid {
    pub subreddit: String,
    pub submission_id: String,
    pub tiles: Vec<RedditMediaTile>,
    pub expansion_mode: MediaExpansionMode,
    /// Per-tile expansion modes populated from `VirtualStream` at projection time so screenshot
    /// captures (including re-indexed subsets and CLI `--expand-images`) preserve exact per-tile
    /// expansion without re-querying stream state by a mismatched key.
    pub tile_expansion_modes: Vec<MediaExpansionMode>,
    /// Active gallery attachment index (`0..tiles.len()`) populated from `VirtualStream`.
    pub active_attachment: usize,
    pub sensitive_blurred: bool,
    pub sensitive_label: Option<String>,
}

impl RedditMediaGrid {
    /// Resolves the expansion mode for `tile_idx`, falling back to `self.expansion_mode`.
    pub fn tile_expansion_mode(&self, tile_idx: usize) -> MediaExpansionMode {
        self.tile_expansion_modes
            .get(tile_idx)
            .copied()
            .unwrap_or(self.expansion_mode)
    }

    /// Returns `true` when any tile in this grid is expanded beyond `Thumbnail`.
    pub fn has_expanded_tile(&self) -> bool {
        if self.tile_expansion_modes.is_empty() {
            self.expansion_mode != MediaExpansionMode::Thumbnail
        } else {
            self.tile_expansion_modes
                .iter()
                .any(|m| *m != MediaExpansionMode::Thumbnail)
        }
    }
}

#[derive(Debug, Clone)]
pub struct RedditQuoteCard {
    pub author_label: String,
    pub timestamp_label: String,
    pub body_spans: Vec<RichTextSpan<RedditLinkTarget>>,
    pub meta_label: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RedditFooterPill {
    pub label: String,
    pub tone: RedditCardTone,
    pub action: Option<RedditLinkTarget>,
}

/// Owned, toolkit-independent nested comment card node (matching X and Chan's inline reply tree)
/// carrying a pre-order `item_key` (`1..=N`) for 1-to-1 keyboard navigation and scroll targeting.
#[derive(Debug, Clone)]
pub struct RedditNestedCardNode {
    pub item_key: u64,
    pub card_key: String,
    pub raw_depth: u16,
    pub spec: RedditCardSpec,
    pub children: Vec<RedditNestedCardNode>,
}

/// Minimum comfortable outer width (px at `1.0x` font scale) for an indented Reddit reply card
/// before deeper replies flatten vertically at the same width instead of squeezing narrower.
pub const MIN_REDDIT_NESTED_COMMENT_WIDTH_PX: f32 = 360.0;

/// Computes the scaled minimum comfortable outer width (px) for an indented Reddit reply card.
pub fn min_readable_nested_comment_width_px(font_scale: f32) -> f32 {
    (MIN_REDDIT_NESTED_COMMENT_WIDTH_PX * font_scale.max(0.5)).clamp(260.0, 520.0)
}

impl RedditNestedCardNode {
    /// Maximum descendant nesting depth below this node (`0` for a leaf comment).
    pub fn max_descendant_depth(&self) -> u16 {
        self.children
            .iter()
            .map(|c| 1u16.saturating_add(c.max_descendant_depth()))
            .max()
            .unwrap_or(0)
    }
}

/// Computes the effective max outer width for a root Reddit comment card so deeply nested reply
/// subtrees can widen their parent container into unused viewport space (up to `stream_avail_w`)
/// rather than squeezing nested replies inside a narrow root card.
pub fn effective_reddit_nested_root_max_width(
    root: &RedditNestedCardNode,
    max_visual_depth: u16,
    rail_overhead_px: f32,
    stream_avail_w: f32,
) -> f32 {
    if root.spec.max_width_px <= 0.0 {
        return 0.0;
    }
    let indent_levels = root.max_descendant_depth().min(max_visual_depth);
    if indent_levels == 0 {
        return root.spec.max_width_px;
    }
    let expanded = root.spec.max_width_px + f32::from(indent_levels) * rail_overhead_px.max(0.0);
    expanded.min(stream_avail_w.max(root.spec.max_width_px))
}

/// Owned, toolkit-independent card projection rendered by both `RedditIcedView` and
/// `RedditEguiView`.
#[derive(Debug, Clone)]
pub struct RedditCardSpec {
    pub header_items: Vec<RedditHeaderItem>,
    pub body_spans: Vec<RichTextSpan<RedditLinkTarget>>,
    pub media_grid: Option<RedditMediaGrid>,
    pub embedded_quote: Option<RedditQuoteCard>,
    pub footer_pills: Vec<RedditFooterPill>,
    pub nesting_depth: u16,
    pub is_focused: bool,
    pub is_selected: bool,
    pub is_stub: bool,
    pub width_mode: CardWidthMode,
    pub max_width_px: f32,
}

impl RedditCardSpec {
    /// Estimates a content-hugging outer card width in logical pixels for [`CardWidthMode::Tight`],
    /// clamped to `[260.0, cap]` so short posts/comments hug tightly while longer prose wraps cleanly
    /// up to `max_width_px` (or `avail_w` when `max_width_px == 0.0`). Character width estimates
    /// scale proportionally with `font_scale` so larger global `post_font_size` values don't wrap
    /// prematurely.
    pub fn tight_width_px(&self, avail_w: f32, font_scale: f32) -> f32 {
        let scale = font_scale.max(0.5);
        let cap = if self.max_width_px > 0.0 {
            self.max_width_px.max(260.0).min(avail_w.max(260.0))
        } else {
            avail_w.max(260.0)
        };

        let mut natural_w: f32 = 260.0;

        // Header row estimate
        if !self.header_items.is_empty() {
            let hdr_w: f32 = self
                .header_items
                .iter()
                .map(|it| match it {
                    RedditHeaderItem::Badge { label, .. } => {
                        label.chars().count() as f32 * (7.2 * scale) + 22.0
                    }
                    RedditHeaderItem::Text { text, bold, .. } => {
                        let cw = (if *bold { 7.8 } else { 7.2 }) * scale;
                        text.chars().count() as f32 * cw + 10.0
                    }
                })
                .sum::<f32>()
                + 28.0;
            natural_w = natural_w.max(hdr_w);
        }

        // Longest single line in body prose
        if !self.body_spans.is_empty() {
            let mut cur_line_chars = 0usize;
            let mut max_line_chars = 0usize;
            for span in &self.body_spans {
                for ch in span.text.chars() {
                    if ch == '\n' {
                        max_line_chars = max_line_chars.max(cur_line_chars);
                        cur_line_chars = 0;
                    } else {
                        cur_line_chars += 1;
                    }
                }
            }
            max_line_chars = max_line_chars.max(cur_line_chars);
            let body_w = (max_line_chars as f32 * (7.8 * scale)) + 36.0;
            natural_w = natural_w.max(body_w);
        }

        // Footer pills row estimate
        if !self.footer_pills.is_empty() {
            let ftr_w: f32 = self
                .footer_pills
                .iter()
                .map(|p| p.label.chars().count() as f32 * (7.2 * scale) + 24.0)
                .sum::<f32>()
                + 28.0;
            natural_w = natural_w.max(ftr_w);
        }

        if self.media_grid.is_some() {
            natural_w = natural_w.max(360.0);
        }
        if self.embedded_quote.is_some() {
            natural_w = natural_w.max(460.0);
        }

        natural_w.clamp(260.0, cap)
    }

    /// Pure domain height estimate in logical pixels for virtual stream planning before exact
    /// widget layout has measured this card.
    pub fn estimate_height_px(&self, avail_w: f32, font_scale: f32) -> f32 {
        let indent_px = (f32::from(self.nesting_depth) * 16.0).min(120.0);
        self.estimate_height_px_at_avail((avail_w - indent_px).max(260.0), font_scale)
    }

    fn estimate_height_px_at_avail(&self, effective_avail_w: f32, font_scale: f32) -> f32 {
        let scale = font_scale.max(0.5);
        let card_w = match self.width_mode {
            CardWidthMode::Expand => effective_avail_w.max(260.0),
            CardWidthMode::Fixed => {
                if self.max_width_px > 0.0 {
                    self.max_width_px.max(260.0).min(effective_avail_w.max(260.0))
                } else {
                    effective_avail_w.max(260.0)
                }
            }
            CardWidthMode::Tight => self.tight_width_px(effective_avail_w.max(260.0), scale),
        };
        let inner_w = (card_w - 24.0).max(200.0);

        let mut h = 22.0; // top/bottom padding + border
        if !self.header_items.is_empty() {
            h += 20.0 * scale + 6.0;
        }
        if !self.body_spans.is_empty() {
            let chars_per_line = (inner_w / (7.5 * scale)).max(20.0);
            let mut total_lines: usize = 0;
            let mut cur_line_chars: usize = 0;
            for span in &self.body_spans {
                for ch in span.text.chars() {
                    if ch == '\n' {
                        total_lines = total_lines.saturating_add(
                            ((cur_line_chars as f32 / chars_per_line).ceil() as usize).max(1),
                        );
                        cur_line_chars = 0;
                    } else {
                        cur_line_chars = cur_line_chars.saturating_add(1);
                    }
                }
            }
            if cur_line_chars > 0 || total_lines == 0 {
                total_lines = total_lines.saturating_add(
                    ((cur_line_chars as f32 / chars_per_line).ceil() as usize).max(1),
                );
            }
            h += (total_lines as f32) * (18.0 * scale) + 6.0;
        }
        if let Some(grid) = &self.media_grid {
            let media_h = if grid.has_expanded_tile() {
                360.0
            } else {
                220.0
            };
            h += media_h + 6.0;
        }
        if self.embedded_quote.is_some() {
            h += 84.0 * scale + 6.0;
        }
        if !self.footer_pills.is_empty() {
            h += 24.0 * scale + 6.0;
        }
        h.max(44.0)
    }
}

impl RedditNestedCardNode {
    /// Content-hugging outer width for a root comment card including its visually nested replies.
    pub fn tight_width_px(&self, avail_w: f32, max_visual_depth: u16, font_scale: f32) -> f32 {
        let cap = if self.spec.max_width_px > 0.0 {
            self.spec.max_width_px.max(260.0).min(avail_w.max(260.0))
        } else {
            avail_w.max(260.0)
        };
        let mut w = self.spec.tight_width_px(cap, font_scale);
        fn max_child_w(
            nodes: &[RedditNestedCardNode],
            depth: u16,
            max_depth: u16,
            cap: f32,
            font_scale: f32,
            acc: &mut f32,
        ) {
            for n in nodes {
                let indent = f32::from(depth.min(max_depth)) * 22.0;
                *acc = acc.max((n.spec.tight_width_px(cap, font_scale) + indent).min(cap));
                if *acc >= cap {
                    return;
                }
                max_child_w(
                    &n.children,
                    depth.saturating_add(1),
                    max_depth,
                    cap,
                    font_scale,
                    acc,
                );
            }
        }
        max_child_w(&self.children, 1, max_visual_depth, cap, font_scale, &mut w);
        w.clamp(260.0, cap)
    }

    /// Pure domain height estimate in logical pixels for a root comment card and its nested
    /// descendants, mirroring the live `can_indent_children` flattening rule without double-subtracting
    /// `nesting_depth * 16.0`.
    pub fn estimate_subtree_height_px(
        &self,
        avail_w: f32,
        max_visual_depth: u16,
        font_scale: f32,
    ) -> f32 {
        const ROOT_RAIL_OVERHEAD_PX: f32 = 44.0;
        const NESTED_RAIL_OVERHEAD_PX: f32 = 40.0;
        let min_readable_w = min_readable_nested_comment_width_px(font_scale);
        fn recurse(
            node: &RedditNestedCardNode,
            visual_depth: u16,
            max_visual_depth: u16,
            avail_w: f32,
            min_readable_w: f32,
            font_scale: f32,
        ) -> f32 {
            let mut h = node.spec.estimate_height_px_at_avail(avail_w, font_scale);
            let rail_overhead = if visual_depth == 0 {
                ROOT_RAIL_OVERHEAD_PX
            } else {
                NESTED_RAIL_OVERHEAD_PX
            };
            let can_indent =
                visual_depth < max_visual_depth && (avail_w - rail_overhead) >= min_readable_w;
            let (child_avail, next_depth) = if can_indent {
                (
                    (avail_w - rail_overhead).max(260.0),
                    visual_depth.saturating_add(1),
                )
            } else {
                (avail_w, visual_depth)
            };
            for child in &node.children {
                h += 6.0
                    + recurse(
                        child,
                        next_depth,
                        max_visual_depth,
                        child_avail,
                        min_readable_w,
                        font_scale,
                    );
            }
            h.max(44.0)
        }
        recurse(
            self,
            0,
            max_visual_depth,
            avail_w.max(260.0),
            min_readable_w,
            font_scale,
        )
    }
}

/// Resolves outer card widths for a [`RedditNestedCardNode`] tree without inflating ancestors for
/// descendants that will flatten outside their parent (`visual_depth >= max_visual_depth` or
/// `avail_w - rail_overhead < min_readable_nested_comment_width_px(font_scale)`).
pub fn resolve_reddit_nested_tree_widths(
    root: &RedditNestedCardNode,
    stream_avail_w: f32,
    max_visual_depth: u16,
    root_rail_overhead: f32,
    nested_rail_overhead: f32,
    font_scale: f32,
) -> scry_core::NestedCardWidthTree {
    let effective_max_w = effective_reddit_nested_root_max_width(
        root,
        max_visual_depth,
        nested_rail_overhead,
        stream_avail_w,
    );
    let min_readable_w = min_readable_nested_comment_width_px(font_scale);
    struct ResolveCtx {
        width_mode: CardWidthMode,
        root_rail_overhead: f32,
        nested_rail_overhead: f32,
        max_visual_depth: u16,
        min_readable_w: f32,
        font_scale: f32,
    }
    fn resolve_node(
        node: &RedditNestedCardNode,
        max_w: f32,
        avail_w: f32,
        visual_depth: u16,
        ctx: &ResolveCtx,
    ) -> scry_core::NestedCardWidthTree {
        let rail_overhead = if visual_depth == 0 {
            ctx.root_rail_overhead
        } else {
            ctx.nested_rail_overhead
        };
        let can_indent = visual_depth < ctx.max_visual_depth
            && (avail_w - rail_overhead) >= ctx.min_readable_w;
        let mut child_trees = Vec::new();
        let mut max_child_outer = 0.0_f32;
        if can_indent && !node.children.is_empty() {
            let child_avail = scry_core::child_nested_avail_width(avail_w, rail_overhead);
            let child_max = if max_w > 0.0 {
                (max_w - rail_overhead).max(scry_core::MIN_NESTED_CARD_WIDTH_PX)
            } else {
                0.0
            };
            child_trees.reserve(node.children.len());
            for child in &node.children {
                let ct = resolve_node(
                    child,
                    child_max,
                    child_avail,
                    visual_depth.saturating_add(1),
                    ctx,
                );
                max_child_outer = max_child_outer.max(ct.outer_width);
                child_trees.push(ct);
            }
        }
        let own_tight_w = if ctx.width_mode == CardWidthMode::Tight {
            node.spec.tight_width_px(avail_w, ctx.font_scale)
        } else {
            0.0
        };
        let outer_width = scry_core::compute_nested_card_outer_width(
            ctx.width_mode,
            max_w,
            avail_w,
            own_tight_w,
            max_child_outer,
            if max_child_outer > 0.0 {
                rail_overhead
            } else {
                0.0
            },
        );
        scry_core::NestedCardWidthTree {
            outer_width,
            children: child_trees,
        }
    }
    let ctx = ResolveCtx {
        width_mode: root.spec.width_mode,
        root_rail_overhead,
        nested_rail_overhead,
        max_visual_depth,
        min_readable_w,
        font_scale,
    };
    resolve_node(root, effective_max_w, stream_avail_w, 0, &ctx)
}

/// Reconstructs a [`RedditNestedCardNode`] forest from a flat `(card_key, RedditCardSpec)` list
/// (such as `RedditScreenshotJob::captured_cards`) using each card's `nesting_depth` so offscreen
/// screenshots render the same nested reply rails and `Tight` parent widening as live views.
pub fn build_nested_nodes_from_captured_cards(
    captured: &[(String, RedditCardSpec)],
) -> Vec<RedditNestedCardNode> {
    let mut roots: Vec<RedditNestedCardNode> = Vec::new();
    let mut stack: Vec<(u16, RedditNestedCardNode)> = Vec::new();
    for (idx, (card_key, spec)) in captured.iter().enumerate() {
        let depth = spec.nesting_depth;
        let node = RedditNestedCardNode {
            item_key: idx as u64,
            card_key: card_key.clone(),
            raw_depth: depth,
            spec: spec.clone(),
            children: Vec::new(),
        };
        // Submission OP cards (`sub:*`) are always standalone root cards — never parent comments
        // underneath an OP card even if the next captured comment has `nesting_depth >= 1`.
        if card_key.starts_with("sub:") {
            while let Some((_, finished)) = stack.pop() {
                if let Some((_, parent)) = stack.last_mut() {
                    parent.children.push(finished);
                } else {
                    roots.push(finished);
                }
            }
            roots.push(node);
            continue;
        }
        while let Some(&(top_depth, _)) = stack.last() {
            if top_depth >= depth {
                if let Some((_, finished)) = stack.pop() {
                    if let Some((_, parent)) = stack.last_mut() {
                        parent.children.push(finished);
                    } else {
                        roots.push(finished);
                    }
                }
            } else {
                break;
            }
        }
        stack.push((depth, node));
    }
    while let Some((_, finished)) = stack.pop() {
        if let Some((_, parent)) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }
    roots
}

/// Resolves Markdown link targets (`[text](url)`, bare URLs, `r/sub`, `u/user`) into
/// [`RedditLinkTarget`], routing Reddit URLs internally when recognized by [`RedditRoute::parse`].
pub fn parse_reddit_markdown(raw: &str) -> Vec<RichTextSpan<RedditLinkTarget>> {
    parse_markdown_spans(raw, |target| match target {
        MarkdownLinkTarget::Subreddit(sub) => Some(RedditLinkTarget::Route(RedditRoute::Subreddit {
            subreddit: sub.to_string(),
            sort: Default::default(),
            time: None,
        })),
        MarkdownLinkTarget::User(user) => Some(RedditLinkTarget::Route(RedditRoute::User {
            username: user.to_string(),
            tab: Default::default(),
            sort: Default::default(),
            time: None,
        })),
        MarkdownLinkTarget::Url(u) => {
            if let Some(route) = RedditRoute::parse(u) {
                Some(RedditLinkTarget::Route(route))
            } else {
                Some(RedditLinkTarget::ExternalUrl(u.to_string()))
            }
        }
    })
}

fn build_submission_media_grid(
    sub: &RedditSubmission,
    settings: &RedditSettings,
    revealed_sensitive: &HashSet<String>,
    expanded_mode: MediaExpansionMode,
) -> Option<RedditMediaGrid> {
    let is_sensitive =
        (sub.over_18 && settings.blur_nsfw_media) || (sub.spoiler && settings.blur_spoiler_media);
    let sensitive_blurred = is_sensitive && !revealed_sensitive.contains(&sub.id);
    let sensitive_label = if sub.over_18 {
        Some("NSFW — Click to reveal".to_string())
    } else if sub.spoiler {
        Some("Spoiler — Click to reveal".to_string())
    } else {
        None
    };

    match &sub.media {
        RedditMediaKind::SelfText => None,
        RedditMediaKind::Image {
            url,
            thumb_url,
            width,
            height,
        } => {
            let gif = is_gif_url(url);
            Some(RedditMediaGrid {
                subreddit: sub.subreddit.clone(),
                submission_id: sub.id.clone(),
                tiles: vec![RedditMediaTile {
                    thumb_key: thumb_url.clone().unwrap_or_else(|| url.clone()),
                    full_key: Some(url.clone()),
                    width: *width,
                    height: *height,
                    badge: if gif {
                        Some("▶ GIF".to_string())
                    } else {
                        None
                    },
                    is_video: false,
                    is_gif: gif,
                    is_external_link: false,
                    alt_text: None,
                }],
                expansion_mode: expanded_mode,
                tile_expansion_modes: Vec::new(),
                active_attachment: 0,
                sensitive_blurred,
                sensitive_label,
            })
        }
        RedditMediaKind::Gallery { items } => {
            let tiles: Vec<RedditMediaTile> = items
                .iter()
                .enumerate()
                .map(|(i, item)| RedditMediaTile {
                    thumb_key: item
                        .thumb_url
                        .clone()
                        .unwrap_or_else(|| item.url.clone()),
                    full_key: Some(item.url.clone()),
                    width: item.width,
                    height: item.height,
                    badge: Some(format!("{}/{}", i + 1, items.len())),
                    is_video: false,
                    is_gif: is_gif_url(&item.url),
                    is_external_link: false,
                    alt_text: item.caption.clone(),
                })
                .collect();
            if tiles.is_empty() {
                None
            } else {
                Some(RedditMediaGrid {
                    subreddit: sub.subreddit.clone(),
                    submission_id: sub.id.clone(),
                    tiles,
                    expansion_mode: expanded_mode,
                    tile_expansion_modes: Vec::new(),
                    active_attachment: 0,
                    sensitive_blurred,
                    sensitive_label,
                })
            }
        }
        RedditMediaKind::Video {
            fallback_url,
            dash_url,
            hls_url,
            poster_url,
            duration_secs,
            width,
            height,
        } => {
            let playback_url = crate::model::submission::preferred_reddit_video_playback_url(
                fallback_url,
                dash_url.as_deref(),
                hls_url.as_deref(),
            );
            let dur_badge = duration_secs.map(|d| format!("▶ {}:{:02}", d / 60, d % 60));
            Some(RedditMediaGrid {
                subreddit: sub.subreddit.clone(),
                submission_id: sub.id.clone(),
                tiles: vec![RedditMediaTile {
                    thumb_key: poster_url
                        .clone()
                        .unwrap_or_else(|| fallback_url.clone()),
                    full_key: Some(playback_url),
                    width: *width,
                    height: *height,
                    badge: Some(dur_badge.unwrap_or_else(|| "▶ Video".to_string())),
                    is_video: true,
                    is_gif: false,
                    is_external_link: false,
                    alt_text: Some("Play in external player".to_string()),
                }],
                expansion_mode: expanded_mode,
                tile_expansion_modes: Vec::new(),
                active_attachment: 0,
                sensitive_blurred,
                sensitive_label,
            })
        }
        RedditMediaKind::ExternalLink {
            url,
            domain,
            thumb_url,
        } => {
            let thumb = thumb_url.as_ref()?;
            Some(RedditMediaGrid {
                subreddit: sub.subreddit.clone(),
                submission_id: sub.id.clone(),
                tiles: vec![RedditMediaTile {
                    thumb_key: thumb.clone(),
                    full_key: Some(url.clone()),
                    width: None,
                    height: None,
                    badge: Some(domain.clone()),
                    is_video: false,
                    is_gif: false,
                    is_external_link: true,
                    alt_text: Some(url.clone()),
                }],
                expansion_mode: MediaExpansionMode::Thumbnail,
                tile_expansion_modes: Vec::new(),
                active_attachment: 0,
                sensitive_blurred,
                sensitive_label,
            })
        }
    }
}

/// Projects a [`RedditSubmission`] into a [`RedditCardSpec`].
#[allow(clippy::too_many_arguments)]
pub fn project_submission_card(
    sub: &RedditSubmission,
    settings: &RedditSettings,
    timestamp_mode: TimestampDisplayMode,
    revealed_sensitive: &HashSet<String>,
    expanded_mode: MediaExpansionMode,
    is_focused: bool,
    is_selected: bool,
    in_thread_view: bool,
) -> RedditCardSpec {
    let ts_label = format_post_timestamp(sub.created_utc, timestamp_mode, None);

    let mut header_items = vec![
        RedditHeaderItem::Badge {
            label: format!("r/{}", sub.subreddit),
            tone: RedditCardTone::Accent,
        },
        RedditHeaderItem::Text {
            text: format!("u/{}", sub.author),
            tone: RedditCardTone::Secondary,
            bold: true,
        },
        RedditHeaderItem::Text {
            text: ts_label,
            tone: RedditCardTone::Muted,
            bold: false,
        },
    ];
    if let Some(flair) = &sub.flair_text {
        header_items.push(RedditHeaderItem::Badge {
            label: flair.clone(),
            tone: RedditCardTone::Neutral,
        });
    }
    if sub.over_18 {
        header_items.push(RedditHeaderItem::Badge {
            label: "NSFW".to_string(),
            tone: RedditCardTone::Danger,
        });
    }
    if sub.spoiler {
        header_items.push(RedditHeaderItem::Badge {
            label: "Spoiler".to_string(),
            tone: RedditCardTone::Warning,
        });
    }
    if sub.stickied {
        header_items.push(RedditHeaderItem::Badge {
            label: "Stickied".to_string(),
            tone: RedditCardTone::Success,
        });
    }
    if sub.locked {
        header_items.push(RedditHeaderItem::Badge {
            label: "Locked".to_string(),
            tone: RedditCardTone::Muted,
        });
    }

    let mut body_spans = Vec::new();
    let mut title_span = RichTextSpan::plain(&sub.title);
    title_span.bold = true;
    if !in_thread_view {
        title_span.link = Some(RedditLinkTarget::Route(RedditRoute::Thread {
            subreddit: sub.subreddit.clone(),
            submission_id: sub.id.clone(),
            slug: None,
            comment_id: None,
            sort: None,
        }));
    }
    body_spans.push(title_span);

    if !sub.selftext.trim().is_empty() {
        let preview = if !in_thread_view && sub.selftext.chars().count() > 280 {
            let truncated: String = sub.selftext.chars().take(280).collect();
            format!("{truncated}…")
        } else {
            sub.selftext.clone()
        };
        body_spans.push(RichTextSpan::plain("\n\n"));
        body_spans.extend(parse_reddit_markdown(&preview));
    }

    if let RedditMediaKind::ExternalLink { url, domain, .. } = &sub.media {
        body_spans.push(RichTextSpan::plain("\n"));
        body_spans.push(RichTextSpan::link(
            format!("🔗 {domain} — {url}"),
            RedditLinkTarget::ExternalUrl(url.clone()),
        ));
    }

    let media_grid =
        build_submission_media_grid(sub, settings, revealed_sensitive, expanded_mode);

    let embedded_quote = sub.crosspost.as_ref().map(|cp| RedditQuoteCard {
        author_label: format!("r/{} · u/{}", cp.subreddit, cp.author),
        timestamp_label: format_post_timestamp(cp.created_utc, timestamp_mode, None),
        body_spans: vec![RichTextSpan::link(
            cp.title.clone(),
            RedditLinkTarget::Route(RedditRoute::Thread {
                subreddit: cp.subreddit.clone(),
                submission_id: cp.id.clone(),
                slug: None,
                comment_id: None,
                sort: None,
            }),
        )],
        meta_label: Some(format!("▲ {} · {} comments", cp.score, cp.num_comments)),
    });

    let mut footer_pills = vec![
        RedditFooterPill {
            label: format!("▲ {}", sub.score),
            tone: RedditCardTone::Neutral,
            action: None,
        },
        RedditFooterPill {
            label: format!("💬 {} comments", sub.num_comments),
            tone: RedditCardTone::Accent,
            action: Some(RedditLinkTarget::Route(RedditRoute::Thread {
                subreddit: sub.subreddit.clone(),
                submission_id: sub.id.clone(),
                slug: None,
                comment_id: None,
                sort: None,
            })),
        },
    ];
    if let RedditMediaKind::Video {
        fallback_url,
        dash_url,
        hls_url,
        ..
    } = &sub.media
    {
        let playback_url = crate::model::submission::preferred_reddit_video_playback_url(
            fallback_url,
            dash_url.as_deref(),
            hls_url.as_deref(),
        );
        footer_pills.push(RedditFooterPill {
            label: "▶ External Player".to_string(),
            tone: RedditCardTone::Accent,
            action: Some(RedditLinkTarget::ExternalVideo(playback_url)),
        });
    }
    if !matches!(sub.media, RedditMediaKind::SelfText) {
        footer_pills.push(RedditFooterPill {
            label: format!("🌐 {}", sub.domain),
            tone: RedditCardTone::Muted,
            action: Some(RedditLinkTarget::ExternalUrl(sub.url.clone())),
        });
    }

    RedditCardSpec {
        header_items,
        body_spans,
        media_grid,
        embedded_quote,
        footer_pills,
        nesting_depth: 0,
        is_focused,
        is_selected,
        is_stub: false,
        width_mode: settings.card_width_mode,
        max_width_px: settings.max_card_width_px as f32,
    }
}

/// Projects a [`RedditComment`] into a [`RedditCardSpec`] with depth-capped vertical nesting rail
/// and collapsed-subtree stub support.
#[allow(clippy::too_many_arguments)]
pub fn project_comment_card(
    comment: &RedditComment,
    collapsed: bool,
    hidden_descendants: usize,
    has_replies: bool,
    settings: &RedditSettings,
    timestamp_mode: TimestampDisplayMode,
    is_focused: bool,
    is_selected: bool,
) -> RedditCardSpec {
    let ts_label = format_post_timestamp(comment.created_utc, timestamp_mode, None);
    let max_visual = settings.max_comment_indent_depth.clamp(1, 5);
    let capped_depth = comment.depth.min(max_visual);

    let mut header_items = vec![
        RedditHeaderItem::Text {
            text: format!("u/{}", comment.author),
            tone: if comment.is_submitter {
                RedditCardTone::Accent
            } else {
                RedditCardTone::Primary
            },
            bold: true,
        },
        RedditHeaderItem::Text {
            text: format!("▲ {}", comment.score),
            tone: RedditCardTone::Secondary,
            bold: false,
        },
        RedditHeaderItem::Text {
            text: ts_label.clone(),
            tone: RedditCardTone::Muted,
            bold: false,
        },
    ];
    if comment.depth > max_visual {
        header_items.push(RedditHeaderItem::Badge {
            label: format!("↳ L{}", comment.depth),
            tone: RedditCardTone::Muted,
        });
    }
    if comment.is_submitter {
        header_items.push(RedditHeaderItem::Badge {
            label: "OP".to_string(),
            tone: RedditCardTone::Accent,
        });
    }
    if comment.distinguished.as_deref() == Some("moderator") {
        header_items.push(RedditHeaderItem::Badge {
            label: "MOD".to_string(),
            tone: RedditCardTone::Success,
        });
    } else if comment.distinguished.as_deref() == Some("admin") {
        header_items.push(RedditHeaderItem::Badge {
            label: "ADMIN".to_string(),
            tone: RedditCardTone::Danger,
        });
    }
    if let Some(flair) = &comment.author_flair {
        header_items.push(RedditHeaderItem::Badge {
            label: flair.clone(),
            tone: RedditCardTone::Neutral,
        });
    }

    let body_spans = parse_reddit_markdown(&comment.body);
    let media_grid = if comment.inline_media.is_empty() {
        None
    } else {
        Some(RedditMediaGrid {
            subreddit: String::new(),
            submission_id: format!("c:{}", comment.id),
            tiles: comment
                .inline_media
                .iter()
                .map(|m| RedditMediaTile {
                    thumb_key: m.thumb_url.clone().unwrap_or_else(|| m.url.clone()),
                    full_key: Some(m.url.clone()),
                    width: m.width,
                    height: m.height,
                    badge: if m.is_gif {
                        Some("▶ GIF".to_string())
                    } else {
                        None
                    },
                    is_video: false,
                    is_gif: m.is_gif,
                    is_external_link: false,
                    alt_text: None,
                })
                .collect(),
            expansion_mode: MediaExpansionMode::Thumbnail,
            tile_expansion_modes: Vec::new(),
            active_attachment: 0,
            sensitive_blurred: false,
            sensitive_label: None,
        })
    };
    let footer_pills = if collapsed {
        if hidden_descendants > 0 {
            let reply_word = if hidden_descendants == 1 {
                "reply"
            } else {
                "replies"
            };
            vec![RedditFooterPill {
                label: format!("+ {hidden_descendants} {reply_word} hidden"),
                tone: RedditCardTone::Accent,
                action: Some(RedditLinkTarget::ToggleCollapse(comment.id.clone())),
            }]
        } else {
            Vec::new()
        }
    } else if has_replies {
        vec![RedditFooterPill {
            label: "− Collapse".to_string(),
            tone: RedditCardTone::Muted,
            action: Some(RedditLinkTarget::ToggleCollapse(comment.id.clone())),
        }]
    } else {
        Vec::new()
    };

    RedditCardSpec {
        header_items,
        body_spans,
        media_grid,
        embedded_quote: None,
        footer_pills,
        nesting_depth: capped_depth,
        is_focused,
        is_selected,
        is_stub: false,
        width_mode: settings.card_width_mode,
        max_width_px: settings.max_card_width_px as f32,
    }
}

/// Projects a 1-line collapsed filter stub card (`;stub` rule match) with click-to-reveal.
pub fn project_stub_card(
    item_key: &str,
    summary_label: String,
    depth: u16,
    settings: &RedditSettings,
    is_focused: bool,
) -> RedditCardSpec {
    RedditCardSpec {
        header_items: vec![
            RedditHeaderItem::Badge {
                label: "Filtered".to_string(),
                tone: RedditCardTone::Muted,
            },
            RedditHeaderItem::Text {
                text: summary_label,
                tone: RedditCardTone::Muted,
                bold: false,
            },
        ],
        body_spans: Vec::new(),
        media_grid: None,
        embedded_quote: None,
        footer_pills: vec![RedditFooterPill {
            label: "Expand".to_string(),
            tone: RedditCardTone::Accent,
            action: Some(RedditLinkTarget::RevealStub(item_key.to_string())),
        }],
        nesting_depth: depth.min(settings.max_comment_indent_depth.max(1)),
        is_focused,
        is_selected: false,
        is_stub: true,
        width_mode: settings.card_width_mode,
        max_width_px: settings.max_card_width_px as f32,
    }
}

/// Projects a [`RedditMoreStub`] into an interactive `"Load N more replies"` card.
pub fn project_more_stub_card(
    stub: &RedditMoreStub,
    settings: &RedditSettings,
    is_focused: bool,
) -> RedditCardSpec {
    let capped_depth = stub.depth.min(settings.max_comment_indent_depth.max(1));
    let label = if stub.count == 1 {
        "Load 1 more reply…".to_string()
    } else {
        format!("Load {} more replies…", stub.count)
    };
    RedditCardSpec {
        header_items: Vec::new(),
        body_spans: vec![RichTextSpan::styled(label.clone(), RichTextStyle::Accent)],
        media_grid: None,
        embedded_quote: None,
        footer_pills: vec![RedditFooterPill {
            label,
            tone: RedditCardTone::Accent,
            action: Some(RedditLinkTarget::LoadMore {
                stub_id: stub.id.clone(),
                parent_id: stub.parent_id.clone(),
                children_ids: stub.children_ids.clone(),
                depth: stub.depth,
            }),
        }],
        nesting_depth: capped_depth,
        is_focused,
        is_selected: false,
        is_stub: true,
        width_mode: settings.card_width_mode,
        max_width_px: settings.max_card_width_px as f32,
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::*;
    use crate::model::route::RedditListingSort;

    #[test]
    fn reddit_catalog_tile_spec_projects_text_only_sensitive_and_sticky_and_route_gating() {
        let sub = RedditSubmission {
            id: "abc123".to_string(),
            fullname: "t3_abc123".to_string(),
            subreddit: "rust".to_string(),
            author: "ferris".to_string(),
            title: "Rust 2026 Roadmap".to_string(),
            selftext: "Let us discuss upcoming features.".to_string(),
            permalink: "/r/rust/comments/abc123/rust_2026_roadmap/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/abc123/".to_string(),
            domain: "self.rust".to_string(),
            score: 1420,
            num_comments: 94,
            created_utc: 1_700_000_000,
            flair_text: Some("Announcement".to_string()),
            over_18: true,
            spoiler: false,
            stickied: true,
            locked: false,
            archived: false,
            media: RedditMediaKind::SelfText,
            crosspost: None,
        };
        let settings = RedditSettings::default();
        let mut revealed = HashSet::new();
        let tile = build_reddit_catalog_tile_spec(
            &sub,
            99,
            None,
            &settings,
            TimestampDisplayMode::SystemTime,
            &revealed,
            true,
            false,
            false,
        );
        assert!(tile.thumbnail.is_none());
        assert!(tile.sensitive_blurred);
        assert!(tile.is_sticky);
        assert!(tile.title_normal_weight);
        assert!(!tile.teaser_is_link);
        assert_eq!(tile.flair.as_deref(), Some("Announcement"));
        assert!(tile.stats_line.contains("1420"));

        // External link submissions without selftext color their domain teaser as a link.
        let mut link_sub = sub.clone();
        link_sub.selftext.clear();
        link_sub.domain = "arstechnica.com".to_string();
        let link_tile = build_reddit_catalog_tile_spec(
            &link_sub,
            100,
            None,
            &settings,
            TimestampDisplayMode::SystemTime,
            &revealed,
            false,
            false,
            false,
        );
        assert!(link_tile.title_normal_weight);
        assert!(link_tile.teaser_is_link);
        assert_eq!(link_tile.teaser, "arstechnica.com");

        // Revealing by raw `sub.id` (as `e` / `RevealSensitive` stores it) unblurs the tile.
        revealed.insert(sub.id.clone());
        let unblurred = build_reddit_catalog_tile_spec(
            &sub,
            99,
            None,
            &settings,
            TimestampDisplayMode::SystemTime,
            &revealed,
            true,
            false,
            false,
        );
        assert!(!unblurred.sensitive_blurred);

        let sub_route = RedditRoute::Subreddit {
            subreddit: "rust".to_string(),
            sort: RedditListingSort::Hot,
            time: None,
        };
        let thread_route = RedditRoute::Thread {
            subreddit: "rust".to_string(),
            submission_id: "abc123".to_string(),
            slug: None,
            comment_id: None,
            sort: None,
        };
        assert!(sub_route.supports_catalog_view());
        assert!(!thread_route.supports_catalog_view());

        let cat_settings = RedditSettings {
            default_listing_view_mode: scry_core::ListingViewMode::Catalog,
            ..Default::default()
        };
        let json = serde_json::to_string(&cat_settings).expect("serialize RedditSettings");
        let parsed: RedditSettings =
            serde_json::from_str(&json).expect("deserialize RedditSettings");
        assert_eq!(
            parsed.default_listing_view_mode,
            scry_core::ListingViewMode::Catalog
        );
    }

    #[test]
    fn reddit_video_prefers_dash_or_hls_over_video_only_fallback_url() {
        let sub_with_dash = RedditSubmission {
            id: "vid1".to_string(),
            fullname: "t3_vid1".to_string(),
            subreddit: "rust".to_string(),
            author: "ferris".to_string(),
            title: "Audio test".to_string(),
            selftext: String::new(),
            url: "https://v.redd.it/abc123".to_string(),
            permalink: "/r/rust/comments/vid1/audio_test/".to_string(),
            domain: "v.redd.it".to_string(),
            created_utc: 1_700_000_000,
            score: 42,
            num_comments: 3,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            flair_text: None,
            media: RedditMediaKind::Video {
                fallback_url: "https://v.redd.it/abc123/DASH_720.mp4?source=fallback".to_string(),
                dash_url: Some("https://v.redd.it/abc123/DASHPlaylist.mpd?a=1".to_string()),
                hls_url: Some("https://v.redd.it/abc123/HLSPlaylist.m3u8?a=1".to_string()),
                poster_url: Some("https://preview.redd.it/thumb.jpg".to_string()),
                duration_secs: Some(15),
                width: Some(1280),
                height: Some(720),
            },
            crosspost: None,
        };
        let settings = RedditSettings::default();
        let revealed = HashSet::new();
        let spec = project_submission_card(
            &sub_with_dash,
            &settings,
            TimestampDisplayMode::SystemTime,
            &revealed,
            MediaExpansionMode::Thumbnail,
            false,
            false,
            false,
        );
        let grid = spec.media_grid.as_ref().expect("video grid");
        assert_eq!(
            grid.tiles[0].full_key.as_deref(),
            Some("https://v.redd.it/abc123/DASHPlaylist.mpd?a=1"),
            "video tile must use audio-bearing DASH manifest instead of video-only fallback_url"
        );
        let play_pill = spec
            .footer_pills
            .iter()
            .find_map(|p| match &p.action {
                Some(RedditLinkTarget::ExternalVideo(u)) => Some(u.as_str()),
                _ => None,
            })
            .expect("ExternalVideo footer pill");
        assert_eq!(
            play_pill, "https://v.redd.it/abc123/DASHPlaylist.mpd?a=1",
            "ExternalVideo pill must use audio-bearing DASH manifest"
        );

        // When dash_url is absent, prefer hls_url over video-only fallback_url.
        let mut sub_with_hls = sub_with_dash.clone();
        sub_with_hls.media = RedditMediaKind::Video {
            fallback_url: "https://v.redd.it/abc123/DASH_720.mp4?source=fallback".to_string(),
            dash_url: None,
            hls_url: Some("https://v.redd.it/abc123/HLSPlaylist.m3u8?a=1".to_string()),
            poster_url: Some("https://preview.redd.it/thumb.jpg".to_string()),
            duration_secs: Some(15),
            width: Some(1280),
            height: Some(720),
        };
        let spec_hls = project_submission_card(
            &sub_with_hls,
            &settings,
            TimestampDisplayMode::SystemTime,
            &revealed,
            MediaExpansionMode::Thumbnail,
            false,
            false,
            false,
        );
        assert_eq!(
            spec_hls
                .media_grid
                .as_ref()
                .and_then(|g| g.tiles[0].full_key.as_deref()),
            Some("https://v.redd.it/abc123/HLSPlaylist.m3u8?a=1"),
            "video tile must fall back to audio-bearing HLS manifest when dash_url is None"
        );

        // When both dash_url and hls_url are absent (e.g., cached row or HTML scrape),
        // derive v.redd.it/<id>/DASHPlaylist.mpd from a video-only DASH_*.mp4 fallback_url.
        let mut sub_bare_dash = sub_with_dash;
        sub_bare_dash.media = RedditMediaKind::Video {
            fallback_url: "https://v.redd.it/abc123/DASH_720.mp4?source=fallback".to_string(),
            dash_url: None,
            hls_url: None,
            poster_url: Some("https://preview.redd.it/thumb.jpg".to_string()),
            duration_secs: Some(15),
            width: Some(1280),
            height: Some(720),
        };
        let spec_derived = project_submission_card(
            &sub_bare_dash,
            &settings,
            TimestampDisplayMode::SystemTime,
            &revealed,
            MediaExpansionMode::Thumbnail,
            false,
            false,
            false,
        );
        assert_eq!(
            spec_derived
                .media_grid
                .as_ref()
                .and_then(|g| g.tiles[0].full_key.as_deref()),
            Some("https://v.redd.it/abc123/DASHPlaylist.mpd"),
            "bare v.redd.it DASH_*.mp4 must derive audio-bearing DASHPlaylist.mpd"
        );
    }
}
