//! Toolkit-free declarative page projection ([`StreamPageSpec<M>`]) for standard site plugins.
//!
//! A standard plugin (`Forum`, `HN`, `Reddit`, `RSS`, and any new site plugin) projects its tab
//! session into a [`StreamPageSpec<M>`] containing:
//! - a declarative [`ToolbarSpec<M>`],
//! - optional [`AuthRecoveryState`] banner and error callout,
//! - either a `Catalog` grid (`CatalogTileSpec` + exclusive `LoadMore` tile) or a virtualized
//!   `Stream` of flat or recursively nested [`NestedCardNode<StreamCardSpec<M>>`] cards.
//!
//! Each GUI frontend crate implements a single generic `StandardPluginView` adapter that renders
//! any [`StreamPageSpec<M>`] with identical layout, virtualization, privacy cache eviction,
//! `Tight`/`Fixed`/`Expand` width measurement, and offscreen `StreamScreenshot` support.

use std::borrow::Cow;

use crate::{
    AuthRecoveryState, CardMediaTileKind, CardPadding, CardWidthMode, CatalogTileSpec,
    CustomColors, HeaderItemSpec, HintCandidate, MediaExpansionMode, MediaKey, NestedCardNode,
    RichTextSpan, RichTextStyle, TabId, ToolbarSpec, UniversalCardSpec, VirtualStream,
    visible_catalog_grid_range, visible_stream_hint_range,
};

/// Default padding for top-level cards in standard plugin streams.
pub const STANDARD_ROOT_CARD_PADDING: CardPadding = CardPadding {
    top: 10.0,
    right: 12.0,
    bottom: 10.0,
    left: 12.0,
};

/// Default padding for nested reply cards inside a parent card's nested rail.
pub const STANDARD_NESTED_CARD_PADDING: CardPadding = CardPadding {
    top: 8.0,
    right: 10.0,
    bottom: 8.0,
    left: 10.0,
};

/// Canonical `HintMode` target ID for the `cat:load_more` tile in a `CatalogGrid`.
pub const STREAM_CATALOG_LOAD_MORE_HINT_ID: &str = "cat:load_more";

/// Canonical `HintMode` target ID for a card-level click target (`"{prefix}:card:{item_key}"`).
pub fn stream_card_hint_id(prefix: &str, item_key: u64) -> String {
    format!("{prefix}:card:{item_key}")
}

/// Canonical `HintMode` target ID for an embed link inside a [`StreamCardSpec`]
/// (`"{prefix}:embed:{item_key}:{embed_idx}"`).
pub fn stream_embed_hint_id(prefix: &str, item_key: u64, embed_idx: usize) -> String {
    format!("{prefix}:embed:{item_key}:{embed_idx}")
}

/// Canonical `HintMode` target ID for a rich-text span link inside a [`StreamCardSpec`], shared by
/// [`StreamPageSpec::collect_visible_hints`] and `StandardPluginView` badge lookup so IDs cannot drift.
pub fn stream_span_hint_id(prefix: &str, item_key: u64, link_idx: usize) -> String {
    format!("{prefix}:span:{item_key}:{link_idx}")
}

/// Canonical `HintMode` target ID for a clickable [`StreamQuotedCardSpec`] (e.g. quote/crosspost
/// card) (`"{prefix}:quote:{item_key}"`).
pub fn stream_quoted_card_hint_id(prefix: &str, item_key: u64) -> String {
    format!("{prefix}:quote:{item_key}")
}

/// Canonical `HintMode` target ID for a rich-text span link inside a [`StreamQuotedCardSpec`]'s body
/// (e.g. a Reddit OP crosspost link) (`"{prefix}:quote_span:{item_key}:{link_idx}"`).
pub fn stream_quoted_span_hint_id(prefix: &str, item_key: u64, link_idx: usize) -> String {
    format!("{prefix}:quote_span:{item_key}:{link_idx}")
}

/// Canonical `HintMode` target ID for a catalog tile in a [`StreamPageBody::Catalog`].
pub fn stream_catalog_tile_hint_id(item_key: u64) -> String {
    format!("cat:{item_key}")
}

/// Semantic color tone for chips, pills, and card metadata across standard plugins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamTone {
    Primary,
    Secondary,
    Muted,
    Accent,
    Success,
    Warning,
    Danger,
}

/// Interactive or static header chip inside a [`StreamCardSpec`].
#[derive(Debug, Clone)]
pub struct StreamChipSpec<M> {
    pub text: String,
    pub tone: StreamTone,
    pub bold: bool,
    pub on_click: Option<M>,
}

/// Interactive or static footer action pill inside a [`StreamCardSpec`].
#[derive(Debug, Clone)]
pub struct StreamFooterPillSpec<M> {
    pub label: String,
    pub tone: StreamTone,
    pub on_click: Option<M>,
    pub hint_id: Option<String>,
}

/// Single media tile inside a [`StreamMediaGridSpec`].
#[derive(Debug, Clone)]
pub struct StreamMediaTileSpec<M> {
    /// Logical attachment index within the parent post (used for stable widget/scroll IDs when
    /// paged galleries render a slice starting at `page_start > 0`).
    pub attachment_idx: usize,
    pub thumbnail: Option<MediaKey>,
    pub full_media: Option<MediaKey>,
    pub natural_dims: Option<(u32, u32)>,
    pub kind: CardMediaTileKind,
    pub badge_label: Option<String>,
    /// Optional per-tile expansion override. When `None`, falls back to the parent
    /// [`StreamMediaGridSpec::expansion_mode`].
    pub expansion_mode: Option<MediaExpansionMode>,
    /// Draws a subtle accent sub-focus ring around this tile when `{`/`}` selects it.
    pub is_sub_focused: bool,
    pub on_press: Option<M>,
    pub on_toggle_zoom: Option<M>,
    pub on_reveal_sensitive: Option<M>,
}

/// Declarative 1-to-4 tile [`CardMediaGrid`](crate) attachment block inside a [`StreamCardSpec`].
#[derive(Debug, Clone)]
pub struct StreamMediaGridSpec<M> {
    pub tiles: Vec<StreamMediaTileSpec<M>>,
    pub expansion_mode: MediaExpansionMode,
    pub sensitive_blurred: bool,
    pub max_expanded_height: f32,
}

impl<M> StreamMediaGridSpec<M> {
    /// Resolves the effective [`MediaExpansionMode`] for `tile`, preferring per-tile overrides
    /// over the grid-level fallback.
    pub fn tile_expansion_mode(&self, tile: &StreamMediaTileSpec<M>) -> MediaExpansionMode {
        tile.expansion_mode.unwrap_or(self.expansion_mode)
    }
}

/// Embedded quoted post or crosspost preview card inside a [`StreamCardSpec`].
#[derive(Debug, Clone)]
pub struct StreamQuotedCardSpec<M> {
    pub author_label: String,
    pub timestamp_label: String,
    pub body_spans: Vec<RichTextSpan<M>>,
    pub meta_label: Option<String>,
    pub on_click: Option<M>,
}

/// Compact inline media toggle pill inside a [`StreamCardSpec`].
#[derive(Debug, Clone)]
pub struct StreamMediaPillSpec<M> {
    pub label: String,
    pub is_expanded: bool,
    pub on_click: Option<M>,
}

/// External embed link badge (e.g. YouTube/SoundCloud/Vimeo) inside a [`StreamCardSpec`].
#[derive(Debug, Clone)]
pub struct StreamEmbedSpec<M> {
    pub label: String,
    pub url: String,
    pub on_click: Option<M>,
}

/// Toolkit-free card specification rendered by the generic `StandardPluginView` adapters.
#[derive(Debug, Clone)]
pub struct StreamCardSpec<M> {
    pub key: String,
    pub item_key: u64,
    pub title: Option<(String, Option<M>)>,
    pub header_chips: Vec<StreamChipSpec<M>>,
    pub body_spans: Vec<RichTextSpan<M>>,
    pub media_grid: Option<StreamMediaGridSpec<M>>,
    pub quoted_card: Option<Box<StreamQuotedCardSpec<M>>>,
    pub media_pills: Vec<StreamMediaPillSpec<M>>,
    pub embeds: Vec<StreamEmbedSpec<M>>,
    pub footer_pills: Vec<StreamFooterPillSpec<M>>,
    pub raw_depth: u16,
    pub is_focused: bool,
    pub is_selected: bool,
    pub is_matched: bool,
    pub is_op: bool,
    pub is_sticky: bool,
    pub is_category_header: bool,
    pub dimmed: bool,
    pub is_filtered_stub: bool,
    pub filtered_stub_label: Option<String>,
    pub on_reveal_stub: Option<M>,
    pub on_click: Option<M>,
    pub on_middle_click: Option<M>,
    pub width_mode: CardWidthMode,
    pub max_width_px: u32,
    /// Optional `QuoteHoverPreview` key identifying this card (e.g. `"reddit:c1"`, `"hn:200"`,
    /// `"forum:42"`). When an active quote/reply hover matches this key and the card is visible
    /// in the viewport, frontends draw a highlight border around the card.
    pub hover_target_key: Option<String>,
}

impl<M> StreamCardSpec<M> {
    /// Returns `true` when this card has a non-empty media grid expanded beyond `Thumbnail` mode
    /// (`Fit` or `FullResolution`).
    pub fn has_expanded_media(&self) -> bool {
        self.media_grid.as_ref().is_some_and(|g| {
            g.tiles
                .iter()
                .any(|t| g.tile_expansion_mode(t) != MediaExpansionMode::Thumbnail)
        })
    }

    /// Projects this card into a read-only [`crate::QuoteHoverPreviewCard`] for `QuoteHoverPreview`.
    ///
    /// Convention: the first non-empty, non-`"OP"` entry in `header_chips` is used as `author`,
    /// remaining entries populate `header_meta`, and an `"OP"` chip (or `self.is_op`) sets `is_op`.
    pub fn to_quote_hover_preview_card(&self) -> crate::QuoteHoverPreviewCard {
        let mut author = String::new();
        let mut header_meta = Vec::new();
        let mut saw_op_chip = false;
        for chip in &self.header_chips {
            let trimmed = chip.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed == "OP" {
                saw_op_chip = true;
                continue;
            }
            if author.is_empty() {
                author = trimmed.to_string();
            } else {
                header_meta.push(trimmed.to_string());
            }
        }
        let mut thumbnail_path = None;
        if let Some(ref grid) = self.media_grid
            && !grid.sensitive_blurred
            && let Some(tile) = grid.tiles.first()
            && let Some(crate::MediaKey::Disk(ref p)) = tile.thumbnail
        {
            thumbnail_path = Some(p.clone());
        }
        let body_spans = self
            .body_spans
            .iter()
            .map(RichTextSpan::without_link)
            .collect();
        crate::QuoteHoverPreviewCard {
            author,
            header_meta,
            is_you: false,
            is_op: self.is_op || saw_op_chip,
            title: self
                .title
                .as_ref()
                .map(|(t, _)| t.clone())
                .filter(|t| !t.is_empty()),
            thumbnail_path,
            thumbnail_url: None,
            body_spans,
            status: crate::QuoteHoverPreviewStatus::Ready,
        }
    }

    /// Resolves the effective outer max width cap (`0.0` = full available viewport width).
    /// In interactive [`CardWidthMode::Tight`], when media is expanded (`Fit` / `FullResolution`),
    /// relaxes `max_width_px` so the expanded image can stretch cleanly to fit the viewport while
    /// [`CardWidthMode::Fixed`] and offscreen screenshots continue to honor explicit column caps.
    pub fn effective_max_width_px(&self, for_screenshot: bool) -> f32 {
        if !for_screenshot
            && self.width_mode == CardWidthMode::Tight
            && self.has_expanded_media()
        {
            0.0
        } else {
            self.max_width_px as f32
        }
    }

    /// Resolves the effective maximum expanded image height in logical pixels, scaling with the
    /// interactive viewport height (`viewport_height - 140.0`) while preserving deterministic
    /// per-plugin bounds for offscreen screenshots.
    pub fn effective_max_expanded_height(
        &self,
        viewport_height: f32,
        for_screenshot: bool,
    ) -> f32 {
        let base = self
            .media_grid
            .as_ref()
            .map_or(240.0, |g| g.max_expanded_height)
            .max(240.0);
        if for_screenshot || !viewport_height.is_finite() || viewport_height <= 0.0 {
            base
        } else {
            (viewport_height - 140.0).max(base)
        }
    }

    /// Builds a declarative [`UniversalCardSpec`] matching the rendered header, body, code blocks,
    /// media/embed pills, media grid, and footer pills so frontend font measurers compute exact
    /// `Tight` widths.
    pub fn to_universal_card_spec(
        &self,
        font_scale: f32,
        padding: CardPadding,
        for_screenshot: bool,
    ) -> UniversalCardSpec<'static> {
        self.to_universal_card_spec_with_media(
            font_scale,
            padding,
            for_screenshot,
            0.0,
            |tile| tile.natural_dims,
        )
    }

    /// Like [`Self::to_universal_card_spec`], but accepts interactive `viewport_height` and a
    /// `resolve_dims` callback so expanded media grids resolve real decoded image dimensions and
    /// viewport-fitted heights when computing card widths.
    pub fn to_universal_card_spec_with_media(
        &self,
        font_scale: f32,
        padding: CardPadding,
        for_screenshot: bool,
        viewport_height: f32,
        resolve_dims: impl Fn(&StreamMediaTileSpec<M>) -> Option<(u32, u32)>,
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
                horizontal_padding: if chip.on_click.is_some() && !for_screenshot {
                    8.0
                } else {
                    0.0
                },
            })
            .collect();

        let mut mono_max_line_w = 0.0_f32;
        let body_text = if self.is_filtered_stub {
            Some(Cow::Owned(
                self.filtered_stub_label
                    .clone()
                    .unwrap_or_else(|| "Click to reveal filtered item".to_string()),
            ))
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
        if !self.footer_pills.is_empty() && !for_screenshot {
            let mut w = 0.0_f32;
            for (i, pill) in self.footer_pills.iter().enumerate() {
                if i > 0 {
                    w += 6.0;
                }
                w += (pill.label.chars().count() as f32) * (footer_pt * 0.60) + 18.0;
            }
            footer_min_width = w;
        }
        if !self.media_pills.is_empty() || !self.embeds.is_empty() {
            footer_min_width = footer_min_width.max(240.0);
        }
        if let Some(ref grid) = self.media_grid
            && !grid.tiles.is_empty()
        {
            let media_floor = if grid.tiles.len() >= 2 { 340.0 } else { 260.0 };
            footer_min_width = footer_min_width.max(media_floor);
        }
        if self.quoted_card.is_some() {
            footer_min_width = footer_min_width.max(300.0);
        }
        if mono_max_line_w > footer_min_width {
            footer_min_width = mono_max_line_w;
        }

        let heading_text = self
            .title
            .as_ref()
            .filter(|(t, _)| !t.is_empty())
            .map(|(t, _)| Cow::Owned(t.clone()));

        let media = if let Some(ref grid) = self.media_grid
            && !grid.tiles.is_empty()
        {
            let tile_specs: Vec<crate::CardMediaTileSpec> = grid
                .tiles
                .iter()
                .take(crate::MAX_CARD_MEDIA_GRID_TILES)
                .map(|tile| {
                    let dims = resolve_dims(tile);
                    crate::CardMediaTileSpec {
                        kind: tile.kind,
                        thumb_dims: dims,
                        natural_dims: dims,
                        expansion_mode: grid.tile_expansion_mode(tile),
                        full_ready: tile.full_media.is_some(),
                        sensitive_blurred: grid.sensitive_blurred,
                    }
                })
                .collect();
            let eff_max_exp_h = self.effective_max_expanded_height(viewport_height, for_screenshot);
            crate::CardMediaSpec::Grid(
                crate::CardMediaGridSpec::from_slice(&tile_specs)
                    .with_max_expanded_height(eff_max_exp_h)
                    .with_after_body(true),
            )
        } else {
            crate::CardMediaSpec::None
        };

        UniversalCardSpec {
            font_scale: scale,
            is_compact: false,
            padding,
            header_items,
            heading_text,
            body_text,
            media_items: UniversalCardSpec::media_items_from_single(media),
            footer_min_width,
            min_inner_width: 240.0,
            ..UniversalCardSpec::default()
        }
    }

    /// Strips interactive message payloads (`M` → `()`) for chrome-free offscreen screenshots.
    pub fn into_unit(self) -> StreamCardSpec<()> {
        StreamCardSpec {
            key: self.key,
            item_key: self.item_key,
            title: self.title.map(|(t, _)| (t, None)),
            header_chips: self
                .header_chips
                .into_iter()
                .map(|c| StreamChipSpec {
                    text: c.text,
                    tone: c.tone,
                    bold: c.bold,
                    on_click: None,
                })
                .collect(),
            body_spans: self
                .body_spans
                .into_iter()
                .map(|s| RichTextSpan {
                    text: s.text,
                    style: s.style,
                    bold: s.bold,
                    underline: s.underline,
                    highlight: s.highlight,
                    link: None,
                    hover_preview_key: None,
                })
                .collect(),
            media_grid: self.media_grid.map(|g| StreamMediaGridSpec {
                tiles: g
                    .tiles
                    .into_iter()
                    .map(|t| StreamMediaTileSpec {
                        attachment_idx: t.attachment_idx,
                        thumbnail: t.thumbnail,
                        full_media: t.full_media,
                        natural_dims: t.natural_dims,
                        kind: t.kind,
                        badge_label: t.badge_label,
                        expansion_mode: t.expansion_mode,
                        is_sub_focused: false,
                        on_press: None,
                        on_toggle_zoom: None,
                        on_reveal_sensitive: None,
                    })
                    .collect(),
                expansion_mode: g.expansion_mode,
                sensitive_blurred: g.sensitive_blurred,
                max_expanded_height: g.max_expanded_height,
            }),
            quoted_card: self.quoted_card.map(|q| {
                Box::new(StreamQuotedCardSpec {
                    author_label: q.author_label,
                    timestamp_label: q.timestamp_label,
                    body_spans: q
                        .body_spans
                        .into_iter()
                        .map(|s| RichTextSpan {
                            text: s.text,
                            style: s.style,
                            bold: s.bold,
                            underline: s.underline,
                            highlight: s.highlight,
                            link: None,
                            hover_preview_key: None,
                        })
                        .collect(),
                    meta_label: q.meta_label,
                    on_click: None,
                })
            }),
            media_pills: self
                .media_pills
                .into_iter()
                .map(|p| StreamMediaPillSpec {
                    label: p.label,
                    is_expanded: p.is_expanded,
                    on_click: None,
                })
                .collect(),
            embeds: self
                .embeds
                .into_iter()
                .map(|e| StreamEmbedSpec {
                    label: e.label,
                    url: e.url,
                    on_click: None,
                })
                .collect(),
            footer_pills: Vec::new(),
            raw_depth: self.raw_depth,
            is_focused: false,
            is_selected: false,
            is_matched: false,
            is_op: self.is_op,
            is_sticky: self.is_sticky,
            is_category_header: self.is_category_header,
            dimmed: self.dimmed,
            is_filtered_stub: self.is_filtered_stub,
            filtered_stub_label: self.filtered_stub_label,
            on_reveal_stub: None,
            on_click: None,
            on_middle_click: None,
            width_mode: self.width_mode,
            max_width_px: self.max_width_px,
            hover_target_key: None,
        }
    }
}

/// Typed, toolkit-free offscreen screenshot job rendered directly by each frontend's
/// standard view renderer without per-plugin screenshot job structs or `Any` downcasts.
#[derive(Debug, Clone)]
pub struct StandardScreenshotJob {
    pub plugin_prefix: &'static str,
    pub cards: Vec<StreamCardSpec<()>>,
    pub max_visual_depth: u16,
    pub width_mode: CardWidthMode,
    pub max_card_width: f32,
    pub render_width: f32,
    pub font_scale: f32,
    pub crop_to_content_width: bool,
    pub effective_theme: CustomColors,
}

/// Optional "Load More" footer button or final catalog tile.
#[derive(Debug, Clone)]
pub struct StreamLoadMoreSpec<M> {
    pub label: String,
    pub is_loading: bool,
    pub is_focused: bool,
    pub on_click: M,
}

/// Catalog tile paired with its click and middle-click messages.
#[derive(Debug, Clone)]
pub struct StreamCatalogTileItem<M> {
    pub spec: CatalogTileSpec,
    pub on_click: M,
    pub on_middle_click: Option<M>,
}

/// Main body of a [`StreamPageSpec`]: either a `Catalog` grid or a virtualized `Stream`.
#[derive(Debug, Clone)]
pub enum StreamPageBody<M> {
    Catalog {
        tiles: Vec<StreamCatalogTileItem<M>>,
        load_more: Option<StreamLoadMoreSpec<M>>,
        empty_message: String,
    },
    Stream {
        roots: Vec<NestedCardNode<StreamCardSpec<M>>>,
        max_visual_depth: u16,
        load_more: Option<StreamLoadMoreSpec<M>>,
        empty_message: String,
    },
}

impl<M> StreamPageBody<M> {
    /// Collects all unique `RichTextSpan::hover_preview_key` values referenced by cards (including
    /// quoted cards and nested `InlineReplyTree` children) in this page body.
    pub fn referenced_hover_preview_keys(&self) -> std::collections::HashSet<String> {
        fn walk<M>(
            node: &NestedCardNode<StreamCardSpec<M>>,
            out: &mut std::collections::HashSet<String>,
        ) {
            for sp in &node.spec.body_spans {
                if let Some(ref k) = sp.hover_preview_key {
                    out.insert(k.clone());
                }
            }
            if let Some(ref q) = node.spec.quoted_card {
                for sp in &q.body_spans {
                    if let Some(ref k) = sp.hover_preview_key {
                        out.insert(k.clone());
                    }
                }
            }
            for c in &node.children {
                walk(c, out);
            }
        }
        let mut out = std::collections::HashSet::new();
        if let Self::Stream { roots, .. } = self {
            for n in roots {
                walk(n, &mut out);
            }
        }
        out
    }

    /// Derives a `QuoteHoverPreview` map for every referenced `hover_preview_key` in this page
    /// body by indexing already-projected [`StreamCardSpec`]s (root cards and nested children) by
    /// `hover_target_key`.
    ///
    /// - `aliases` maps secondary keys to a primary `hover_target_key` (for example,
    ///   `("reddit:<submission_id>", "reddit:op")`).
    /// - `fallback` resolves any referenced key not present among projected cards (such as
    ///   collapsed comments, off-page posts, or `"Post #<id> — not loaded"` unavailable cards).
    pub fn derive_quote_hover_previews<F>(
        &self,
        aliases: &[(&str, &str)],
        mut fallback: F,
    ) -> std::collections::HashMap<String, crate::QuoteHoverPreviewCard>
    where
        F: FnMut(&str) -> Option<crate::QuoteHoverPreviewCard>,
    {
        let referenced = self.referenced_hover_preview_keys();
        if referenced.is_empty() {
            return std::collections::HashMap::new();
        }
        fn index_cards<'a, M>(
            node: &'a NestedCardNode<StreamCardSpec<M>>,
            out: &mut std::collections::HashMap<&'a str, &'a StreamCardSpec<M>>,
        ) {
            let has_preview_content = !node.spec.is_filtered_stub
                && (!node.spec.body_spans.is_empty()
                    || node.spec.title.is_some()
                    || node.spec.media_grid.is_some());
            if has_preview_content && let Some(ref k) = node.spec.hover_target_key {
                out.entry(k.as_str()).or_insert(&node.spec);
            }
            for c in &node.children {
                index_cards(c, out);
            }
        }
        let mut by_key: std::collections::HashMap<&str, &StreamCardSpec<M>> =
            std::collections::HashMap::new();
        if let Self::Stream { roots, .. } = self {
            for r in roots {
                index_cards(r, &mut by_key);
            }
        }
        let mut previews = std::collections::HashMap::with_capacity(referenced.len());
        for key in referenced {
            if let Some(card) = by_key.get(key.as_str()) {
                previews.insert(key, card.to_quote_hover_preview_card());
                continue;
            }
            if let Some((_, target)) = aliases.iter().find(|(alias, _)| *alias == key.as_str())
                && let Some(card) = by_key.get(*target)
            {
                previews.insert(key, card.to_quote_hover_preview_card());
                continue;
            }
            if let Some(card) = fallback(key.as_str()) {
                previews.insert(key, card);
            }
        }
        previews
    }
}

/// Single primary action button rendered directly inside an empty state (e.g.
/// `Refresh` or `Import OPML`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamEmptyActionSpec<M> {
    pub label: String,
    pub on_click: M,
}

/// Complete declarative page projection for any standard site plugin tab.
pub struct StreamPageSpec<M> {
    pub plugin_prefix: &'static str,
    pub toolbar: ToolbarSpec<M>,
    pub auth_recovery: Option<AuthRecoveryState>,
    pub error: Option<String>,
    pub is_loading: bool,
    pub loading_message: String,
    /// Optional single primary action button rendered directly inside an empty state.
    pub empty_action: Option<StreamEmptyActionSpec<M>>,
    pub state_hash: u64,
    pub focus_item_key: Option<u64>,
    pub body: StreamPageBody<M>,
    /// Lookup table mapping `RichTextSpan::hover_preview_key` to a [`crate::QuoteHoverPreviewCard`]
    /// for `StandardIcedView` / `StandardEguiView` floating quote hover previews.
    pub hover_previews: std::collections::HashMap<String, crate::QuoteHoverPreviewCard>,
}

impl<M> StreamPageSpec<M> {
    /// Collects visible [`HintCandidate`]s directly from this projected page using the exact same
    /// target IDs (`stream_card_hint_id`, `stream_span_hint_id`, `stream_quoted_card_hint_id`,
    /// `stream_quoted_span_hint_id`, `stream_embed_hint_id`, `stream_catalog_tile_hint_id`,
    /// `footer_pills[i].hint_id`) that `StandardPluginView` uses to place `HintLabel` badges.
    pub fn collect_visible_hints<K>(
        &self,
        stream: &VirtualStream<K>,
        plugin_id: &str,
        tab_id: TabId,
        viewport_width: f32,
        viewport_height: f32,
        mut map_message: impl FnMut(&M, String, u64) -> Option<HintCandidate>,
    ) -> Vec<HintCandidate> {
        let scroll_y = stream.scroll_y.max(0.0);
        let vp_h = if stream.viewport_height > 120.0 {
            stream.viewport_height
        } else {
            viewport_height.max(240.0)
        };
        let mut out = Vec::new();
        match &self.body {
            StreamPageBody::Catalog {
                tiles, load_more, ..
            } => {
                let range = visible_catalog_grid_range(
                    tiles.len(),
                    viewport_width,
                    vp_h,
                    scroll_y,
                    1.0,
                );
                let end = range.end;
                for tile in &tiles[range] {
                    let hid = tile
                        .spec
                        .hint_id
                        .clone()
                        .unwrap_or_else(|| stream_catalog_tile_hint_id(tile.spec.item_key));
                    if let Some(cand) = map_message(&tile.on_click, hid, tile.spec.item_key) {
                        out.push(cand);
                    }
                }
                if end >= tiles.len() && load_more.is_some() {
                    out.push(HintCandidate::plugin_action(
                        STREAM_CATALOG_LOAD_MORE_HINT_ID,
                        plugin_id,
                        tab_id,
                        STREAM_CATALOG_LOAD_MORE_HINT_ID,
                        None,
                    ));
                }
            }
            StreamPageBody::Stream { roots, .. } => {
                if roots.is_empty() {
                    return out;
                }
                let range = visible_stream_hint_range(stream, roots.len(), vp_h, 140.0);
                for root in &roots[range] {
                    collect_node_hints(self.plugin_prefix, root, &mut map_message, &mut out);
                }
            }
        }
        out
    }
}

fn collect_node_hints<M>(
    prefix: &str,
    node: &NestedCardNode<StreamCardSpec<M>>,
    map_message: &mut impl FnMut(&M, String, u64) -> Option<HintCandidate>,
    out: &mut Vec<HintCandidate>,
) {
    if node.spec.is_filtered_stub {
        return;
    }
    let item_key = node.spec.item_key;
    let mut emitted_card_hint = false;
    if let Some(ref msg) = node.spec.on_click {
        let hid = stream_card_hint_id(prefix, item_key);
        if let Some(cand) = map_message(msg, hid, item_key) {
            out.push(cand);
            emitted_card_hint = true;
        }
    }
    if !emitted_card_hint
        && let Some((_, Some(ref msg))) = node.spec.title
    {
        let hid = stream_card_hint_id(prefix, item_key);
        if let Some(cand) = map_message(msg, hid, item_key) {
            out.push(cand);
        }
    }
    let mut link_idx = 0usize;
    for span in &node.spec.body_spans {
        if let Some(ref msg) = span.link {
            let hid = stream_span_hint_id(prefix, item_key, link_idx);
            if let Some(cand) = map_message(msg, hid, item_key) {
                out.push(cand);
            }
            link_idx += 1;
        }
    }
    if let Some(ref q) = node.spec.quoted_card {
        if let Some(ref msg) = q.on_click {
            let hid = stream_quoted_card_hint_id(prefix, item_key);
            if let Some(cand) = map_message(msg, hid, item_key) {
                out.push(cand);
            }
        }
        let mut q_link_idx = 0usize;
        for span in &q.body_spans {
            if let Some(ref msg) = span.link {
                let hid = stream_quoted_span_hint_id(prefix, item_key, q_link_idx);
                if let Some(cand) = map_message(msg, hid, item_key) {
                    out.push(cand);
                }
                q_link_idx += 1;
            }
        }
    }
    for (embed_idx, emb) in node.spec.embeds.iter().enumerate() {
        if let Some(ref msg) = emb.on_click {
            let hid = stream_embed_hint_id(prefix, item_key, embed_idx);
            if let Some(cand) = map_message(msg, hid, item_key) {
                out.push(cand);
            }
        }
    }
    for pill in &node.spec.footer_pills {
        if let (Some(hid), Some(msg)) = (&pill.hint_id, &pill.on_click)
            && let Some(cand) = map_message(msg, hid.clone(), item_key)
        {
            out.push(cand);
        }
    }
    for child in &node.children {
        collect_node_hints(prefix, child, map_message, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_card_spec_builds_universal_card_spec_with_code_floor() {
        let card: StreamCardSpec<()> = StreamCardSpec {
            key: "c:1".to_string(),
            item_key: 1,
            title: None,
            header_chips: vec![StreamChipSpec {
                text: "alice".to_string(),
                tone: StreamTone::Accent,
                bold: true,
                on_click: Some(()),
            }],
            body_spans: vec![RichTextSpan {
                text: "let x = 42;".to_string(),
                style: RichTextStyle::InlineCode,
                bold: false,
                underline: false,
                highlight: false,
                link: None,
                hover_preview_key: None,
            }],
            media_grid: None,
            quoted_card: None,
            media_pills: Vec::new(),
            embeds: Vec::new(),
            footer_pills: vec![StreamFooterPillSpec {
                label: "Reply".to_string(),
                tone: StreamTone::Muted,
                on_click: Some(()),
                hint_id: None,
            }],
            raw_depth: 0,
            is_focused: false,
            is_selected: false,
            is_matched: false,
            is_op: false,
            is_sticky: false,
            is_category_header: false,
            dimmed: false,
            is_filtered_stub: false,
            filtered_stub_label: None,
            on_reveal_stub: None,
            on_click: None,
            on_middle_click: None,
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            hover_target_key: None,
        };
        let u = card.to_universal_card_spec(1.0, STANDARD_ROOT_CARD_PADDING, false);
        assert_eq!(u.header_items.len(), 1);
        assert_eq!(u.body_text.as_deref(), Some("let x = 42;"));
        assert!(u.footer_min_width > 0.0);
        let unit = card.into_unit();
        assert!(unit.footer_pills.is_empty());
        assert_eq!(unit.item_key, 1);
    }

    #[test]
    fn stream_page_spec_collect_visible_hints_walks_nested_children_and_footer_pills() {
        let child_card = StreamCardSpec {
            key: "c:2".to_string(),
            item_key: 2,
            title: Some((
                "Clickable Child Title".to_string(),
                Some("https://example.com/child-title".to_string()),
            )),
            header_chips: Vec::new(),
            body_spans: vec![RichTextSpan {
                text: "https://example.com/nested".to_string(),
                style: RichTextStyle::Accent,
                bold: false,
                underline: true,
                highlight: false,
                link: Some("https://example.com/nested".to_string()),
                hover_preview_key: None,
            }],
            media_grid: None,
            quoted_card: None,
            media_pills: Vec::new(),
            embeds: Vec::new(),
            footer_pills: Vec::new(),
            raw_depth: 1,
            is_focused: false,
            is_selected: false,
            is_matched: false,
            is_op: false,
            is_sticky: false,
            is_category_header: false,
            dimmed: false,
            is_filtered_stub: false,
            filtered_stub_label: None,
            on_reveal_stub: None,
            on_click: None,
            on_middle_click: None,
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            hover_target_key: None,
        };
        let root_card = StreamCardSpec {
            key: "c:1".to_string(),
            item_key: 1,
            title: Some((
                "Root Title".to_string(),
                Some("https://example.com/root-title".to_string()),
            )),
            header_chips: Vec::new(),
            body_spans: vec![RichTextSpan {
                text: "https://example.com/root".to_string(),
                style: RichTextStyle::Accent,
                bold: false,
                underline: true,
                highlight: false,
                link: Some("https://example.com/root".to_string()),
                hover_preview_key: None,
            }],
            media_grid: None,
            quoted_card: Some(Box::new(StreamQuotedCardSpec {
                author_label: "r/rust · u/ferris".to_string(),
                timestamp_label: "1h ago".to_string(),
                body_spans: vec![RichTextSpan::link(
                    "Original Crosspost".to_string(),
                    "https://www.reddit.com/r/rust/comments/orig1/".to_string(),
                )],
                meta_label: None,
                on_click: Some("https://www.reddit.com/r/rust/comments/orig1/card".to_string()),
            })),
            media_pills: Vec::new(),
            embeds: Vec::new(),
            footer_pills: vec![StreamFooterPillSpec {
                label: "Read".to_string(),
                tone: StreamTone::Primary,
                on_click: Some("https://example.com/read".to_string()),
                hint_id: Some("demo:read:1".to_string()),
            }],
            raw_depth: 0,
            is_focused: true,
            is_selected: false,
            is_matched: false,
            is_op: false,
            is_sticky: false,
            is_category_header: false,
            dimmed: false,
            is_filtered_stub: false,
            filtered_stub_label: None,
            on_reveal_stub: None,
            on_click: Some("https://example.com/root-card".to_string()),
            on_middle_click: None,
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            hover_target_key: None,
        };
        let page = StreamPageSpec {
            plugin_prefix: "demo",
            toolbar: ToolbarSpec::new(),
            auth_recovery: None,
            error: None,
            is_loading: false,
            loading_message: String::new(),
            empty_action: None,
            state_hash: 0,
            focus_item_key: Some(1),
            hover_previews: std::collections::HashMap::new(),
            body: StreamPageBody::Stream {
                roots: vec![NestedCardNode {
                    card_idx: 0,
                    item_key: 1,
                    raw_depth: 0,
                    spec: root_card,
                    children: vec![NestedCardNode {
                        card_idx: 1,
                        item_key: 2,
                        raw_depth: 1,
                        spec: child_card,
                        children: Vec::new(),
                    }],
                }],
                max_visual_depth: 4,
                load_more: None,
                empty_message: String::new(),
            },
        };
        let stream: VirtualStream<u64> = VirtualStream::new();
        let hints = page.collect_visible_hints(&stream, "demo", 1, 1000.0, 800.0, |u, hid, _| {
            Some(HintCandidate::open_url(hid, u.clone()))
        });
        let ids: Vec<&str> = hints.iter().map(|h| h.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "demo:card:1",
                "demo:span:1:0",
                "demo:quote:1",
                "demo:quote_span:1:0",
                "demo:read:1",
                "demo:card:2",
                "demo:span:2:0",
            ]
        );
    }

    #[test]
    fn derive_quote_hover_previews_indexes_nested_cards_aliases_and_fallbacks() {
        let root_card = StreamCardSpec::<()> {
            key: "op".to_string(),
            item_key: 1,
            title: Some(("Opening Title".to_string(), None)),
            header_chips: vec![
                StreamChipSpec {
                    text: "Alice".to_string(),
                    tone: StreamTone::Primary,
                    bold: true,
                    on_click: None,
                },
                StreamChipSpec {
                    text: "OP".to_string(),
                    tone: StreamTone::Accent,
                    bold: true,
                    on_click: None,
                },
                StreamChipSpec {
                    text: "#1".to_string(),
                    tone: StreamTone::Muted,
                    bold: false,
                    on_click: None,
                },
            ],
            body_spans: vec![RichTextSpan::plain("Opening body text")],
            media_grid: None,
            quoted_card: None,
            media_pills: Vec::new(),
            embeds: Vec::new(),
            footer_pills: Vec::new(),
            raw_depth: 0,
            is_focused: false,
            is_selected: false,
            is_matched: false,
            is_op: true,
            is_sticky: false,
            is_category_header: false,
            dimmed: false,
            is_filtered_stub: false,
            filtered_stub_label: None,
            on_reveal_stub: None,
            on_click: None,
            on_middle_click: None,
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            hover_target_key: Some("demo:op".to_string()),
        };
        let child_card = StreamCardSpec::<()> {
            key: "c1".to_string(),
            item_key: 2,
            title: None,
            header_chips: vec![
                StreamChipSpec {
                    text: "Bob".to_string(),
                    tone: StreamTone::Primary,
                    bold: true,
                    on_click: None,
                },
                StreamChipSpec {
                    text: "OP".to_string(),
                    tone: StreamTone::Accent,
                    bold: true,
                    on_click: None,
                },
            ],
            body_spans: vec![
                RichTextSpan::plain(">>OP").with_hover_preview_key("demo:op_alias"),
                RichTextSpan::plain(">>missing").with_hover_preview_key("demo:999"),
                RichTextSpan::plain(">>stub").with_hover_preview_key("demo:stub"),
            ],
            media_grid: None,
            quoted_card: None,
            media_pills: Vec::new(),
            embeds: Vec::new(),
            footer_pills: Vec::new(),
            raw_depth: 1,
            is_focused: false,
            is_selected: false,
            is_matched: false,
            is_op: false,
            is_sticky: false,
            is_category_header: false,
            dimmed: false,
            is_filtered_stub: false,
            filtered_stub_label: None,
            on_reveal_stub: None,
            on_click: None,
            on_middle_click: None,
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            hover_target_key: Some("demo:c1".to_string()),
        };
        let stub_card = StreamCardSpec::<()> {
            key: "stub".to_string(),
            item_key: 3,
            title: None,
            header_chips: vec![StreamChipSpec {
                text: "[Filtered]".to_string(),
                tone: StreamTone::Muted,
                bold: false,
                on_click: None,
            }],
            body_spans: vec![RichTextSpan::plain(">>c1").with_hover_preview_key("demo:c1")],
            media_grid: None,
            quoted_card: None,
            media_pills: Vec::new(),
            embeds: Vec::new(),
            footer_pills: Vec::new(),
            raw_depth: 1,
            is_focused: false,
            is_selected: false,
            is_matched: false,
            is_op: false,
            is_sticky: false,
            is_category_header: false,
            dimmed: false,
            is_filtered_stub: true,
            filtered_stub_label: Some("Filtered".to_string()),
            on_reveal_stub: None,
            on_click: None,
            on_middle_click: None,
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            hover_target_key: Some("demo:stub".to_string()),
        };
        let body = StreamPageBody::Stream {
            roots: vec![NestedCardNode {
                card_idx: 0,
                item_key: 1,
                raw_depth: 0,
                spec: root_card,
                children: vec![
                    NestedCardNode {
                        card_idx: 1,
                        item_key: 2,
                        raw_depth: 1,
                        spec: child_card,
                        children: Vec::new(),
                    },
                    NestedCardNode {
                        card_idx: 2,
                        item_key: 3,
                        raw_depth: 1,
                        spec: stub_card,
                        children: Vec::new(),
                    },
                ],
            }],
            max_visual_depth: 4,
            load_more: None,
            empty_message: String::new(),
        };

        let map = body.derive_quote_hover_previews(&[("demo:op_alias", "demo:op")], |key| {
            Some(crate::QuoteHoverPreviewCard::unavailable(format!(
                "Fallback {key}"
            )))
        });
        let op = map.get("demo:op_alias").expect("resolved via alias");
        assert_eq!(op.author, "Alice");
        assert_eq!(op.header_meta, vec!["#1".to_string()]);
        assert_eq!(op.title.as_deref(), Some("Opening Title"));
        assert!(op.is_op);
        assert_eq!(op.status, crate::QuoteHoverPreviewStatus::Ready);
        let child = map.get("demo:c1").expect("resolved nested child directly");
        assert_eq!(child.author, "Bob");
        assert!(child.is_op, "OP chip must set is_op on hover preview");
        let stub = map
            .get("demo:stub")
            .expect("filtered stub must delegate to fallback");
        assert_eq!(
            stub.status,
            crate::QuoteHoverPreviewStatus::Unavailable("Fallback demo:stub".to_string())
        );
        let missing = map.get("demo:999").expect("resolved via fallback");
        assert_eq!(
            missing.status,
            crate::QuoteHoverPreviewStatus::Unavailable("Fallback demo:999".to_string())
        );
    }
}
