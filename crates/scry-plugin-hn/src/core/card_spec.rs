//! Toolkit-independent card and catalog-tile projections for `HnPlugin`.

use std::borrow::Cow;

use scry_core::{
    CardLayoutSettings, CardPadding, CardWidthMode, CatalogTileSpec, HeaderItemSpec,
    NestedCardWidthTree, RichTextSpan, RichTextStyle, TimestampDisplayMode, UniversalCardSpec,
};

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
    pub raw_depth: u16,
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

    /// Builds a declarative [`UniversalCardSpec`] matching the rendered header, body, and footer
    /// so `scry_iced::compute_universal_card_width` and `scry_egui::compute_egui_card_width` can
    /// measure exact rendered font metrics for [`CardWidthMode::Tight`], identical to `ChanPlugin`.
    pub fn to_universal_card_spec(
        &self,
        font_scale: f32,
        padding: CardPadding,
        for_screenshot: bool,
    ) -> UniversalCardSpec<'static> {
        let scale = font_scale.clamp(0.5, 3.0);
        let header_pt = (12.0 * scale).round().max(8.0);
        let toggle_pt = (11.0 * scale).round().max(8.0);
        let footer_pt = (11.5 * scale).round().max(8.0);

        let mut header_items: Vec<HeaderItemSpec<'static>> = self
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
        if self.comment_id.is_some() && !for_screenshot {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed(if self.is_collapsed { "[+]" } else { "[-]" }),
                font_size: toggle_pt,
                horizontal_padding: 8.0,
            });
        }

        let mut mono_max_line_w = 0.0_f32;
        let body_text = if self.is_filtered_stub {
            Some(Cow::Borrowed("Click to reveal filtered item"))
        } else if !self.body_spans.is_empty() {
            let body_pt = (13.0 * scale).round();
            let mut plain = String::new();
            let mut cur_line_mono_w = 0.0_f32;
            let mut line_has_mono = false;
            for span in &self.body_spans {
                plain.push_str(&span.text);
                let is_mono = matches!(
                    span.style,
                    RichTextStyle::InlineCode | RichTextStyle::BlockCode
                );
                let char_w = if is_mono {
                    body_pt * 0.64
                } else if span.bold {
                    body_pt * 0.58
                } else {
                    body_pt * 0.54
                };
                for (i, seg) in span.text.split('\n').enumerate() {
                    if i > 0 {
                        if line_has_mono {
                            mono_max_line_w = mono_max_line_w.max(cur_line_mono_w);
                        }
                        cur_line_mono_w = 0.0;
                        line_has_mono = false;
                    }
                    if is_mono {
                        line_has_mono = true;
                    }
                    cur_line_mono_w += (seg.chars().count() as f32) * char_w;
                }
            }
            if line_has_mono {
                mono_max_line_w = mono_max_line_w.max(cur_line_mono_w);
            }
            if mono_max_line_w > 0.0 {
                // Account for monospace glyph advance + code block padding.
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

        let mut footer_min_width = if !self.footer_pills.is_empty() && !self.is_collapsed {
            let mut w = 0.0_f32;
            for (i, pill) in self.footer_pills.iter().enumerate() {
                if i > 0 {
                    w += 10.0;
                }
                let pad = if pill.link.is_some() && !for_screenshot {
                    8.0
                } else {
                    0.0
                };
                w += (pill.label.chars().count() as f32) * (footer_pt * 0.56) + pad;
            }
            w.ceil()
        } else {
            0.0
        };
        if mono_max_line_w > footer_min_width {
            footer_min_width = mono_max_line_w;
        }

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

    /// Computes a tight outer card width in logical pixels using [`UniversalCardSpec`] and
    /// `scry_core::compute_universal_card_width` (headless fallback; GUI views pass their toolkit
    /// `TextMeasurer` via `scry_iced::compute_universal_card_width` / `scry_egui::compute_egui_card_width`).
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

/// Recursive nested comment card node for `HnIcedView` and `HnEguiView`.
///
/// Used in both `Threaded` mode and `Flat` mode (when inline replies are expanded via `c`/`C`/`L`)
/// so child comments render **inside** their parent `UniversalCard` via `universal_card_nested_rail`
/// / `show_nested_card_rail` rather than as flat `Space`-indented sibling cards.
#[derive(Debug, Clone)]
pub struct HnNestedCardNode {
    pub item_key: u64,
    pub card_idx: usize,
    pub spec: HnCardSpec,
    pub raw_depth: u16,
    pub children: Vec<HnNestedCardNode>,
}

/// Folds a pre-order list of `(item_key, HnCardSpec)` cards into an optional root story card
/// (when `cards[0]` is a thread-OP story card) plus a recursive forest of [`HnNestedCardNode`]s.
///
/// Every node preserves its exact `card_idx` from the flat `cards` slice so focus (`j`/`k`),
/// click-to-focus, and nested reply commands remain 1-to-1 with `HnTabSession::project_cards`.
pub fn build_hn_nested_tree(
    cards: Vec<(u64, HnCardSpec)>,
) -> (Option<(usize, HnCardSpec)>, Vec<HnNestedCardNode>) {
    let mut iter = cards.into_iter().enumerate().peekable();
    let root_story = match iter.peek() {
        Some((_, (_, spec))) if spec.is_story_card && spec.is_op => {
            iter.next().map(|(idx, (_, spec))| (idx, spec))
        }
        _ => None,
    };

    let mut roots: Vec<HnNestedCardNode> = Vec::new();
    let mut stack: Vec<HnNestedCardNode> = Vec::new();

    for (card_idx, (item_key, spec)) in iter {
        let raw_depth = spec.raw_depth;
        let node = HnNestedCardNode {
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

    (root_story, roots)
}

/// Resolves outer card widths bottom-up for a recursive [`HnNestedCardNode`] subtree using
/// `scry_core::resolve_nested_tree_outer_widths`, calling `measure_tight` for each node in
/// [`CardWidthMode::Tight`].
#[allow(clippy::too_many_arguments)]
pub fn resolve_hn_nested_tree_widths(
    root: &HnNestedCardNode,
    stream_avail_w: f32,
    max_visual_depth: u16,
    root_rail_overhead: f32,
    nested_rail_overhead: f32,
    measure_tight: &impl Fn(&HnCardSpec, CardPadding, f32) -> f32,
) -> NestedCardWidthTree {
    fn resolve_rec(
        node: &HnNestedCardNode,
        visual_depth: u16,
        max_visual_depth: u16,
        avail_w: f32,
        root_rail_overhead: f32,
        nested_rail_overhead: f32,
        measure_tight: &impl Fn(&HnCardSpec, CardPadding, f32) -> f32,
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
            raw_depth: 0,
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
        raw_depth: 0,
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
        raw_depth: 0,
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

    let raw_depth = if !flat_path.is_empty() {
        (flat_path.len().saturating_sub(1)) as u16
    } else {
        row.comment.depth
    };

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
            raw_depth,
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
        raw_depth,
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

    #[test]
    fn nested_tree_groups_children_inside_parents_and_resolves_bottom_up_tight_widths() {
        let settings = HnSettings::default();
        let layout = CardLayoutSettings {
            card_width_mode: CardWidthMode::Tight,
            max_card_width: 820,
            ..CardLayoutSettings::default()
        };
        let story = HnStory {
            id: 100,
            title: "Nested Tree Story".to_string(),
            url: None,
            domain: None,
            author: "op".to_string(),
            score: 10,
            descendants: 3,
            created_utc: 1700000000,
            text_html: None,
            item_type: "story".to_string(),
            dead: false,
            deleted: false,
            kids: vec![200],
        };
        let root_story = project_story_card(
            &story,
            None,
            true,
            false,
            &settings,
            layout,
            TimestampDisplayMode::Relative,
        );
        let mk_comment = |id: u64, parent_id: u64, depth: u16, text: &str, flat_path: Vec<u64>| {
            let row = HnFlatCommentRow {
                comment: HnComment {
                    id,
                    parent_id,
                    author: "u".to_string(),
                    created_utc: 1700000100,
                    text_html: text.to_string(),
                    dead: false,
                    deleted: false,
                    depth,
                },
                visual_depth: depth,
                parent_comment_id: (parent_id != 100).then_some(parent_id),
                parent_author: (parent_id != 100).then(|| "u".to_string()),
                root_comment_id: Some(200),
                descendant_count: 0,
                is_collapsed: false,
                child_ids: Vec::new(),
            };
            project_comment_card(
                &row,
                "op",
                false,
                flat_path,
                false,
                &settings,
                layout,
                TimestampDisplayMode::Relative,
            )
        };

        // Flat mode with inline nested replies: root [200] -> child [200, 201] -> grandchild [200, 201, 202]
        let c_root = mk_comment(200, 100, 0, "ok", vec![200]);
        let c_child = mk_comment(
            201,
            200,
            1,
            "This nested child reply is much wider than its short parent comment.",
            vec![200, 201],
        );
        let c_grand = mk_comment(202, 201, 2, "deep", vec![200, 201, 202]);
        let cards = vec![
            (root_story.stream_key, root_story),
            (c_root.stream_key, c_root),
            (c_child.stream_key, c_child),
            (c_grand.stream_key, c_grand),
        ];

        let (story_opt, roots) = build_hn_nested_tree(cards);
        assert!(story_opt.is_some());
        assert_eq!(story_opt.as_ref().map(|(i, _)| *i), Some(0));
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].card_idx, 1);
        assert_eq!(roots[0].children.len(), 1);
        assert_eq!(roots[0].children[0].card_idx, 2);
        assert_eq!(roots[0].children[0].children.len(), 1);
        assert_eq!(roots[0].children[0].children[0].card_idx, 3);

        let root_oh = scry_core::nested_card_rail_overhead(
            ROOT_CARD_PADDING,
            scry_core::NESTED_CARD_RAIL_INDENT_PX,
        );
        let nested_oh = scry_core::nested_card_rail_overhead(
            NESTED_CARD_PADDING,
            scry_core::NESTED_CARD_RAIL_INDENT_PX,
        );
        let own_root_w = roots[0].spec.tight_width_px(1200.0, 1.0);
        let wt = resolve_hn_nested_tree_widths(
            &roots[0],
            1200.0,
            6,
            root_oh,
            nested_oh,
            &|spec, pad, avail| {
                let u_spec = spec.to_universal_card_spec(1.0, pad, false);
                scry_core::compute_universal_card_width(
                    &u_spec,
                    avail,
                    spec.max_width_px as f32,
                    None,
                )
            },
        );
        assert!(
            wt.outer_width > own_root_w,
            "Parent card ({}) must expand bottom-up to wrap wider nested child (own={own_root_w})",
            wt.outer_width
        );
        assert!(
            wt.outer_width >= wt.children[0].outer_width + root_oh - 1.0,
            "Parent outer width ({}) must cover child outer width ({}) + rail overhead ({root_oh})",
            wt.outer_width,
            wt.children[0].outer_width
        );
    }
}
