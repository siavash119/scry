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
    AuthRecoveryState, BodyBlock, CardMediaTileKind, CardPadding, CardWidthMode, CatalogTileSpec,
    CustomColors, HeaderItemSpec, HintCandidate, LINK_EMBED_MIN_CARD_WIDTH_PX,
    LINK_EMBED_VERTICAL_GAP_PX, LinkEmbedState, MediaExpansionMode, MediaKey, NestedCardNode,
    RichTextSpan, RichTextStyle, TabId, ToolbarSpec, UniversalCardSpec, VirtualStream,
    estimate_link_embed_height, visible_catalog_grid_range, visible_stream_hint_range,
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

/// Canonical `HintMode` target ID for an interleaved [`BodyBlock::LinkEmbed`] card inside a
/// [`StreamCardSpec`] (`"{prefix}:link_embed:{item_key}:{embed_idx}"`).
pub fn stream_link_embed_hint_id(prefix: &str, item_key: u64, embed_idx: usize) -> String {
    format!("{prefix}:link_embed:{item_key}:{embed_idx}")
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
    /// Optional leading vector icon (e.g. verified check, protected lock, spinner).
    pub icon: Option<crate::IconId>,
    /// When `true`, renders with pill chrome (surface fill + border) instead of bare inline text.
    pub is_pill: bool,
    /// Optional semantic accent color for pill chrome (border + foreground).
    pub pill_tone: Option<StreamTone>,
    /// Optional byte ranges within `text` to highlight as active search matches.
    pub highlight_ranges: Vec<std::ops::Range<usize>>,
    pub on_click: Option<M>,
}

impl<M> Default for StreamChipSpec<M> {
    fn default() -> Self {
        Self {
            text: String::new(),
            tone: StreamTone::Primary,
            bold: false,
            icon: None,
            is_pill: false,
            pill_tone: None,
            highlight_ranges: Vec::new(),
            on_click: None,
        }
    }
}

/// Interactive or static action/metadata pill inside a [`StreamCardSpec`] (footer, right header,
/// `pills_row`, or inline confirmation banner).
#[derive(Debug, Clone)]
pub struct StreamFooterPillSpec<M> {
    pub label: String,
    pub tone: StreamTone,
    /// Optional leading vector icon (or icon-only when `label` is empty).
    pub icon: Option<crate::IconId>,
    /// Optional hover tooltip text.
    pub tooltip: Option<String>,
    /// Optional active highlight tone (e.g. liked, reposted, bookmarked, archived, expanded).
    pub active_tone: Option<StreamTone>,
    /// When `true`, renders as a compact borderless ghost icon/action button.
    pub ghost: bool,
    /// Optional `QuoteHoverPreview` key triggered while hovering this pill (e.g. `"x:12345"`).
    pub hover_preview_key: Option<String>,
    /// When `true`, this pill is a `ParentQuoteReference` pointing back to the immediate parent
    /// card of an `InlineReplyTree` node (rendered with bold emphasis).
    pub is_parent_ref: bool,
    /// When `true`, `into_unit()` retains this pill as read-only static metadata in screenshots.
    pub show_in_screenshot: bool,
    pub on_click: Option<M>,
    pub on_middle_click: Option<M>,
    pub hint_id: Option<String>,
}

impl<M> Default for StreamFooterPillSpec<M> {
    fn default() -> Self {
        Self {
            label: String::new(),
            tone: StreamTone::Secondary,
            icon: None,
            tooltip: None,
            active_tone: None,
            ghost: false,
            hover_preview_key: None,
            is_parent_ref: false,
            show_in_screenshot: false,
            on_click: None,
            on_middle_click: None,
            hint_id: None,
        }
    }
}

/// Secondary metadata or interactive toggle line rendered directly below a [`StreamCardSpec`]
/// header (e.g. `"Reposted by ..."`, `"↩ Replying to @handle"`, or UnifiedFeed source subtitle).
#[derive(Debug, Clone)]
pub struct StreamSubHeaderSpec<M> {
    pub icon: Option<crate::IconId>,
    pub text: String,
    pub tone: StreamTone,
    pub is_active: bool,
    pub on_click: Option<M>,
}

impl<M> Default for StreamSubHeaderSpec<M> {
    fn default() -> Self {
        Self {
            icon: None,
            text: String::new(),
            tone: StreamTone::Secondary,
            is_active: false,
            on_click: None,
        }
    }
}

impl<M> StreamSubHeaderSpec<M> {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Default::default()
        }
    }
}

/// Declarative poll results block rendered inside a [`StreamCardSpec`] body.
#[derive(Debug, Clone, Default)]
pub struct StreamPollSpec {
    pub options: Vec<String>,
    pub summary: String,
}

/// Declarative inline confirmation or callout bar inside a [`StreamCardSpec`] (e.g. repost/quote
/// confirmation or permanent delete confirmation).
#[derive(Debug, Clone)]
pub struct StreamInlineBannerSpec<M> {
    pub prompt: String,
    pub tone: StreamTone,
    pub actions: Vec<StreamFooterPillSpec<M>>,
}

/// Layout policy for a [`StreamMediaGridSpec`] inside a [`StreamCardSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum StreamMediaLayout {
    /// Post-body 1-to-4 tile [`CardMediaGrid`](crate) block (default for standard plugins).
    #[default]
    PostBodyGrid,
    /// Side-by-side thumbnail rail (`CardMedia` items) with per-tile push-down expansion.
    SideBySideThumbs { max_thumbnail_box: f32 },
}

/// Single media tile inside a [`StreamMediaGridSpec`].
#[derive(Debug, Clone)]
pub struct StreamMediaTileSpec<M> {
    /// Logical attachment index within the parent post (used for stable widget/scroll IDs when
    /// paged galleries render a slice starting at `page_start > 0`).
    pub attachment_idx: usize,
    pub thumbnail: Option<MediaKey>,
    pub full_media: Option<MediaKey>,
    /// Optional explicit thumbnail dimensions for pre-load aspect ratio sizing.
    pub thumbnail_dims: Option<(u32, u32)>,
    pub natural_dims: Option<(u32, u32)>,
    pub kind: CardMediaTileKind,
    pub badge_label: Option<String>,
    /// Optional per-tile expansion override. When `None`, falls back to the parent
    /// [`StreamMediaGridSpec::expansion_mode`].
    pub expansion_mode: Option<MediaExpansionMode>,
    /// Draws a subtle accent sub-focus ring around this tile when `{`/`}` selects it.
    pub is_sub_focused: bool,
    /// Optional per-tile sensitive-media blur flag (OR'd with [`StreamMediaGridSpec::sensitive_blurred`]).
    pub sensitive_blurred: bool,
    /// Optional click-to-sub-focus action for multi-attachment side-by-side media slots.
    pub on_select: Option<M>,
    pub on_press: Option<M>,
    pub on_toggle_zoom: Option<M>,
    pub on_reveal_sensitive: Option<M>,
}

impl<M> Default for StreamMediaTileSpec<M> {
    fn default() -> Self {
        Self {
            attachment_idx: 0,
            thumbnail: None,
            full_media: None,
            thumbnail_dims: None,
            natural_dims: None,
            kind: CardMediaTileKind::Image,
            badge_label: None,
            expansion_mode: None,
            is_sub_focused: false,
            sensitive_blurred: false,
            on_select: None,
            on_press: None,
            on_toggle_zoom: None,
            on_reveal_sensitive: None,
        }
    }
}

/// Declarative 1-to-4 tile [`CardMediaGrid`](crate) or side-by-side attachment block inside a
/// [`StreamCardSpec`].
#[derive(Debug, Clone)]
pub struct StreamMediaGridSpec<M> {
    pub tiles: Vec<StreamMediaTileSpec<M>>,
    pub expansion_mode: MediaExpansionMode,
    pub sensitive_blurred: bool,
    pub max_expanded_height: f32,
    pub layout: StreamMediaLayout,
}

impl<M> Default for StreamMediaGridSpec<M> {
    fn default() -> Self {
        Self {
            tiles: Vec::new(),
            expansion_mode: MediaExpansionMode::Thumbnail,
            sensitive_blurred: false,
            max_expanded_height: crate::DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
            layout: StreamMediaLayout::PostBodyGrid,
        }
    }
}

impl<M> StreamMediaGridSpec<M> {
    /// Resolves the effective [`MediaExpansionMode`] for `tile`, preferring per-tile overrides
    /// over the grid-level fallback.
    pub fn tile_expansion_mode(&self, tile: &StreamMediaTileSpec<M>) -> MediaExpansionMode {
        tile.expansion_mode.unwrap_or(self.expansion_mode)
    }

    /// Resolves whether `tile` should render with a sensitive-media blur veil.
    pub fn tile_sensitive_blurred(&self, tile: &StreamMediaTileSpec<M>) -> bool {
        self.sensitive_blurred || tile.sensitive_blurred
    }
}

/// Compact read-only media thumbnail tile inside a [`StreamQuotedCardSpec`].
#[derive(Debug, Clone)]
pub struct StreamQuotedMediaTileSpec {
    pub thumbnail: Option<MediaKey>,
    pub is_video: bool,
    pub sensitive_blurred: bool,
}

/// Embedded quoted post or crosspost preview card inside a [`StreamCardSpec`].
#[derive(Debug, Clone)]
pub struct StreamQuotedCardSpec<M> {
    pub author_label: String,
    pub timestamp_label: String,
    pub body_spans: Vec<RichTextSpan<M>>,
    pub media_tiles: Vec<StreamQuotedMediaTileSpec>,
    pub meta_label: Option<String>,
    pub on_click: Option<M>,
}

/// Bordered supplemental context callout (e.g., X `CommunityNote`) inside a [`StreamCardSpec`].
#[derive(Debug, Clone)]
pub struct StreamCalloutSpec {
    pub icon: Option<crate::IconId>,
    pub title: String,
    pub body_spans: Vec<RichTextSpan<()>>,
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
    /// Right-aligned interactive header action pills (e.g. `"Open →"`, nested close button). Omitted in screenshots.
    pub right_header_pills: Vec<StreamFooterPillSpec<M>>,
    /// Optional secondary metadata or interactive toggle lines rendered directly below the card header.
    pub sub_headers: Vec<StreamSubHeaderSpec<M>>,
    /// Optional leading label for [`Self::pills_row`] (e.g. `"Replies:"`).
    pub pills_row_label: Option<String>,
    /// Optional interactive pill strip rendered above the body (e.g. reply backlinks and reply-tree expansion).
    pub pills_row: Vec<StreamFooterPillSpec<M>>,
    pub body_spans: Vec<RichTextSpan<M>>,
    /// Optional interleaved body blocks (`BodyBlock::Text` + `BodyBlock::LinkEmbed`). When
    /// non-empty, `StandardPluginView` renders `body_blocks` in order instead of `body_spans`.
    pub body_blocks: Vec<BodyBlock<M>>,
    /// Optional bordered context callout (e.g., X `CommunityNote`).
    pub callout: Option<StreamCalloutSpec>,
    /// Optional poll results block rendered below body text.
    pub poll: Option<StreamPollSpec>,
    pub media_grid: Option<StreamMediaGridSpec<M>>,
    pub quoted_card: Option<Box<StreamQuotedCardSpec<M>>>,
    pub media_pills: Vec<StreamMediaPillSpec<M>>,
    pub embeds: Vec<StreamEmbedSpec<M>>,
    /// Optional inline confirmation / callout bar rendered above the footer (omitted in screenshots).
    pub inline_banner: Option<StreamInlineBannerSpec<M>>,
    pub footer_pills: Vec<StreamFooterPillSpec<M>>,
    pub raw_depth: u16,
    /// Optional explicit card padding override (e.g. flat-indented root thread posts).
    pub padding_override: Option<CardPadding>,
    /// Optional nested-reply path for path-addressed scroll/widget IDs in `StandardPluginView`.
    pub nested_path: Vec<u64>,
    pub is_focused: bool,
    pub is_selected: bool,
    pub is_matched: bool,
    pub is_op: bool,
    pub is_sticky: bool,
    pub is_category_header: bool,
    pub dimmed: bool,
    /// Optional semantic border override `(tone, width_px)` (e.g. highlight/unread accent).
    pub border_tone: Option<(StreamTone, f32)>,
    pub is_filtered_stub: bool,
    pub filtered_stub_label: Option<String>,
    /// Optional filter reason badge displayed alongside [`Self::filtered_stub_label`].
    pub filtered_stub_reason: Option<String>,
    pub on_reveal_stub: Option<M>,
    /// Optional action to re-collapse an expanded filter stub (when `is_filtered_stub == false`).
    pub on_collapse_stub: Option<M>,
    /// Optional selection checkbox toggle in the card header.
    pub on_toggle_select: Option<M>,
    pub on_click: Option<M>,
    pub on_middle_click: Option<M>,
    pub width_mode: CardWidthMode,
    pub max_width_px: u32,
    /// Optional `QuoteHoverPreview` key identifying this card (e.g. `"reddit:c1"`, `"hn:200"`,
    /// `"forum:42"`). When an active quote/reply hover matches this key and the card is visible
    /// in the viewport, frontends draw a highlight border around the card.
    pub hover_target_key: Option<String>,
}

impl<M> Default for StreamCardSpec<M> {
    fn default() -> Self {
        Self {
            key: String::new(),
            item_key: 0,
            title: None,
            header_chips: Vec::new(),
            right_header_pills: Vec::new(),
            sub_headers: Vec::new(),
            pills_row_label: None,
            pills_row: Vec::new(),
            body_spans: Vec::new(),
            body_blocks: Vec::new(),
            callout: None,
            poll: None,
            media_grid: None,
            quoted_card: None,
            media_pills: Vec::new(),
            embeds: Vec::new(),
            inline_banner: None,
            footer_pills: Vec::new(),
            raw_depth: 0,
            padding_override: None,
            nested_path: Vec::new(),
            is_focused: false,
            is_selected: false,
            is_matched: false,
            is_op: false,
            is_sticky: false,
            is_category_header: false,
            dimmed: false,
            border_tone: None,
            is_filtered_stub: false,
            filtered_stub_label: None,
            filtered_stub_reason: None,
            on_reveal_stub: None,
            on_collapse_stub: None,
            on_toggle_select: None,
            on_click: None,
            on_middle_click: None,
            width_mode: CardWidthMode::Tight,
            max_width_px: 0,
            hover_target_key: None,
        }
    }
}

fn accumulate_spans_plain_and_mono_width<M>(
    spans: &[RichTextSpan<M>],
    body_pt: f32,
    plain: &mut String,
    cur_line_w: &mut f32,
    line_has_mono: &mut bool,
    mono_max_line_w: &mut f32,
) {
    for span in spans {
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
                if *line_has_mono {
                    *mono_max_line_w = mono_max_line_w.max(*cur_line_w);
                }
                *cur_line_w = 0.0;
                *line_has_mono = false;
            }
            if is_mono {
                *line_has_mono = true;
            }
            *cur_line_w += (seg.chars().count() as f32) * cw;
        }
    }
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
        let mut thumbnail_url = None;
        if let Some(ref grid) = self.media_grid
            && let Some(tile) = grid.tiles.first()
            && !grid.tile_sensitive_blurred(tile)
        {
            match tile.thumbnail {
                Some(crate::MediaKey::Disk(ref p)) => thumbnail_path = Some(p.clone()),
                Some(crate::MediaKey::Ephemeral(ref u)) => thumbnail_url = Some(u.clone()),
                None => {}
            }
        }
        let body_spans = if !self.body_blocks.is_empty() {
            let mut out = Vec::new();
            for block in &self.body_blocks {
                if let BodyBlock::Text(spans) = block {
                    if !out.is_empty() && !spans.is_empty() {
                        out.push(RichTextSpan::plain("\n"));
                    }
                    out.extend(spans.iter().map(RichTextSpan::without_link_keeping_hover_key));
                }
            }
            out
        } else {
            self.body_spans
                .iter()
                .map(RichTextSpan::without_link_keeping_hover_key)
                .collect()
        };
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
            thumbnail_url,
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
        if self.is_filtered_stub && self.filtered_stub_reason.is_some() {
            let stub = crate::CollapsedCardStubSpec::new(
                self.filtered_stub_label
                    .as_deref()
                    .unwrap_or("Filtered item"),
                self.filtered_stub_reason.as_deref().map(Cow::Borrowed),
            );
            return UniversalCardSpec::from_collapsed_stub(
                &stub,
                scale,
                padding,
                self.is_matched && !for_screenshot,
            );
        }

        let header_pt = (12.0 * scale).round().max(8.0);
        let footer_pt = (11.5 * scale).round().max(8.0);
        let body_pt = (13.0 * scale).round();

        let mut header_items: Vec<HeaderItemSpec<'static>> =
            Vec::with_capacity(self.header_chips.len() + usize::from(!for_screenshot && self.on_toggle_select.is_some()));
        if !for_screenshot && self.on_toggle_select.is_some() {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed("☐"),
                font_size: header_pt,
                horizontal_padding: 8.0,
            });
        }
        header_items.extend(self.header_chips.iter().map(|chip| HeaderItemSpec {
            label: Cow::Owned(chip.text.clone()),
            font_size: header_pt,
            horizontal_padding: (if chip.is_pill {
                16.0
            } else if chip.on_click.is_some() && !for_screenshot {
                8.0
            } else {
                0.0
            }) + if chip.icon.is_some() {
                header_pt + 4.0
            } else {
                0.0
            },
        }));

        let right_header_items: Vec<HeaderItemSpec<'static>> = if for_screenshot {
            Vec::new()
        } else {
            self.right_header_pills
                .iter()
                .map(|pill| HeaderItemSpec {
                    label: Cow::Owned(pill.label.clone()),
                    font_size: header_pt,
                    horizontal_padding: 16.0,
                })
                .collect()
        };

        let sub_header_texts: Vec<Cow<'static, str>> = self
            .sub_headers
            .iter()
            .map(|line| Cow::Owned(line.text.clone()))
            .collect();

        let mut mono_max_line_w = 0.0_f32;
        let mut has_visible_link_embed = false;
        let body_text = if self.is_filtered_stub {
            Some(Cow::Owned(
                self.filtered_stub_label
                    .clone()
                    .unwrap_or_else(|| "Click to reveal filtered item".to_string()),
            ))
        } else if !self.body_blocks.is_empty() {
            let mut plain = String::new();
            let mut cur_line_w = 0.0_f32;
            let mut line_has_mono = false;
            for block in &self.body_blocks {
                match block {
                    BodyBlock::Text(spans) => {
                        if !plain.is_empty() && !spans.is_empty() {
                            if line_has_mono {
                                mono_max_line_w = mono_max_line_w.max(cur_line_w);
                            }
                            plain.push('\n');
                            cur_line_w = 0.0;
                            line_has_mono = false;
                        }
                        accumulate_spans_plain_and_mono_width(
                            spans,
                            body_pt,
                            &mut plain,
                            &mut cur_line_w,
                            &mut line_has_mono,
                            &mut mono_max_line_w,
                        );
                    }
                    BodyBlock::LinkEmbed(spec) => {
                        if !for_screenshot || spec.state.is_loaded() {
                            has_visible_link_embed = true;
                        }
                    }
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
        } else if !self.body_spans.is_empty() {
            let mut plain = String::new();
            let mut cur_line_w = 0.0_f32;
            let mut line_has_mono = false;
            accumulate_spans_plain_and_mono_width(
                &self.body_spans,
                body_pt,
                &mut plain,
                &mut cur_line_w,
                &mut line_has_mono,
                &mut mono_max_line_w,
            );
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
        let visible_footer_pills: Vec<&StreamFooterPillSpec<M>> = self
            .footer_pills
            .iter()
            .filter(|pill| !for_screenshot || pill.on_click.is_none() || pill.show_in_screenshot)
            .collect();
        if !visible_footer_pills.is_empty() {
            let mut w = 0.0_f32;
            for (i, pill) in visible_footer_pills.iter().enumerate() {
                if i > 0 {
                    w += 6.0;
                }
                let icon_w = if pill.icon.is_some() { 16.0 } else { 0.0 };
                let pad_w = if pill.ghost { 8.0 } else { 18.0 };
                w += (pill.label.chars().count() as f32) * (footer_pt * 0.60) + icon_w + pad_w;
            }
            footer_min_width = w;
        }
        if !self.pills_row.is_empty() {
            footer_min_width = footer_min_width.max(260.0);
        }
        if let Some(ref callout) = self.callout {
            let title_w = (callout.title.chars().count() as f32) * (header_pt * 0.60) + 44.0;
            let body_w = callout
                .body_spans
                .iter()
                .map(|s| s.text.chars().count() as f32)
                .sum::<f32>()
                * (body_pt * 0.56)
                + 24.0;
            footer_min_width = footer_min_width.max(title_w.max(body_w.min(480.0)).max(280.0));
        }
        if let Some(ref poll) = self.poll
            && !poll.options.is_empty()
        {
            footer_min_width = footer_min_width.max(280.0);
        }
        if !self.media_pills.is_empty() || !self.embeds.is_empty() {
            footer_min_width = footer_min_width.max(240.0);
        }
        if has_visible_link_embed {
            footer_min_width = footer_min_width.max(LINK_EMBED_MIN_CARD_WIDTH_PX);
        }
        if let Some(ref grid) = self.media_grid
            && !grid.tiles.is_empty()
            && matches!(grid.layout, StreamMediaLayout::PostBodyGrid)
        {
            let media_floor = if grid.tiles.len() >= 2 { 340.0 } else { 260.0 };
            footer_min_width = footer_min_width.max(media_floor);
        }
        if let Some(ref q) = self.quoted_card {
            let q_media_floor = match q.media_tiles.len().min(4) {
                0 => 0.0,
                1 => 216.0,
                2 => 314.0,
                3 => 348.0,
                _ => 454.0,
            };
            footer_min_width = footer_min_width.max(300.0_f32.max(q_media_floor));
        }
        if mono_max_line_w > footer_min_width {
            footer_min_width = mono_max_line_w;
        }

        let heading_text = self
            .title
            .as_ref()
            .filter(|(t, _)| !t.is_empty())
            .map(|(t, _)| Cow::Owned(t.clone()));

        let media_items = if let Some(ref grid) = self.media_grid
            && !grid.tiles.is_empty()
        {
            let eff_max_exp_h = self.effective_max_expanded_height(viewport_height, for_screenshot);
            match grid.layout {
                StreamMediaLayout::PostBodyGrid => {
                    let tile_specs: Vec<crate::CardMediaTileSpec> = grid
                        .tiles
                        .iter()
                        .take(crate::MAX_CARD_MEDIA_GRID_TILES)
                        .map(|tile| {
                            let dims = resolve_dims(tile);
                            crate::CardMediaTileSpec {
                                kind: tile.kind,
                                thumb_dims: tile.thumbnail_dims.or(dims),
                                natural_dims: dims,
                                expansion_mode: grid.tile_expansion_mode(tile),
                                full_ready: tile.full_media.is_some(),
                                sensitive_blurred: grid.tile_sensitive_blurred(tile),
                            }
                        })
                        .collect();
                    UniversalCardSpec::media_items_from_single(crate::CardMediaSpec::Grid(
                        crate::CardMediaGridSpec::from_slice(&tile_specs)
                            .with_max_expanded_height(eff_max_exp_h)
                            .with_after_body(true),
                    ))
                }
                StreamMediaLayout::SideBySideThumbs { max_thumbnail_box } => grid
                    .tiles
                    .iter()
                    .map(|tile| {
                        let dims = resolve_dims(tile);
                        let (tn_w, tn_h) = tile
                            .thumbnail_dims
                            .or(dims)
                            .map_or((None, None), |(w, h)| (Some(w), Some(h)));
                        let (orig_w, orig_h) =
                            dims.map_or((None, None), |(w, h)| (Some(w), Some(h)));
                        let mode = if tile.kind == CardMediaTileKind::Video {
                            MediaExpansionMode::Thumbnail
                        } else {
                            grid.tile_expansion_mode(tile)
                        };
                        match mode {
                            MediaExpansionMode::Thumbnail => crate::CardMediaSpec::Thumbnail {
                                tn_w,
                                tn_h,
                                orig_w,
                                orig_h,
                                max_box: max_thumbnail_box,
                                extra_height: 0.0,
                            },
                            MediaExpansionMode::Fit => {
                                let (w, h) = dims.unwrap_or((800, 600));
                                crate::CardMediaSpec::ExpandedImage {
                                    orig_w: w,
                                    orig_h: h,
                                    max_expanded_height: eff_max_exp_h,
                                }
                            }
                            MediaExpansionMode::FullResolution => {
                                let (w, h) = dims.unwrap_or((800, 600));
                                crate::CardMediaSpec::FullResImage {
                                    orig_w: w,
                                    orig_h: h,
                                    scrollbar_allowance:
                                        crate::HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
                                }
                            }
                        }
                    })
                    .collect(),
            }
        } else {
            Vec::new()
        };

        UniversalCardSpec {
            font_scale: scale,
            is_compact: false,
            is_matched: self.is_matched && !for_screenshot,
            padding,
            header_items,
            right_header_items,
            sub_header_texts,
            heading_text,
            body_text,
            media_items,
            footer_min_width,
            min_inner_width: 240.0,
            ..UniversalCardSpec::default()
        }
    }

    /// Returns `true` when this card carries any image/media tiles (in `media_grid`,
    /// `quoted_card.media_tiles`, or loaded `BodyBlock::LinkEmbed` thumbnails) that require a
    /// `MediaCache`/`MediaStore` during rendering or offscreen screenshot capture.
    pub fn has_any_media(&self) -> bool {
        self.media_grid.is_some()
            || self
                .quoted_card
                .as_ref()
                .is_some_and(|q| !q.media_tiles.is_empty())
            || self.body_blocks.iter().any(|block| {
                matches!(
                    block,
                    BodyBlock::LinkEmbed(spec)
                        if spec
                            .state
                            .as_loaded()
                            .is_some_and(|d| d.thumbnail_media_key.is_some())
                )
            })
    }

    /// Estimates the additional vertical height (in logical pixels) contributed by interleaved
    /// [`BodyBlock::LinkEmbed`] cards at `font_scale`.
    pub fn estimate_body_blocks_embed_height(&self, font_scale: f32, for_screenshot: bool) -> f32 {
        self.body_blocks
            .iter()
            .filter_map(|block| match block {
                BodyBlock::LinkEmbed(spec) => {
                    let h = estimate_link_embed_height(&spec.state, font_scale, for_screenshot);
                    (h > 0.0).then_some(h + LINK_EMBED_VERTICAL_GAP_PX)
                }
                BodyBlock::Text(_) => None,
            })
            .sum()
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
                    icon: c.icon,
                    is_pill: c.is_pill,
                    pill_tone: c.pill_tone,
                    highlight_ranges: Vec::new(),
                    on_click: None,
                })
                .collect(),
            right_header_pills: Vec::new(),
            sub_headers: self
                .sub_headers
                .into_iter()
                .map(|s| StreamSubHeaderSpec {
                    icon: s.icon,
                    text: s.text,
                    tone: s.tone,
                    is_active: false,
                    on_click: None,
                })
                .collect(),
            pills_row_label: self.pills_row_label,
            pills_row: self
                .pills_row
                .into_iter()
                .map(|p| StreamFooterPillSpec {
                    icon: p.icon,
                    label: p.label,
                    tone: p.tone,
                    active_tone: p.active_tone,
                    ghost: p.ghost,
                    show_in_screenshot: p.show_in_screenshot,
                    is_parent_ref: p.is_parent_ref,
                    tooltip: None,
                    on_click: None,
                    on_middle_click: None,
                    hint_id: None,
                    hover_preview_key: None,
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
                    is_parent_ref: s.is_parent_ref,
                    link: None,
                    hover_preview_key: None,
                })
                .collect(),
            body_blocks: self
                .body_blocks
                .into_iter()
                .map(|b| b.into_unit())
                .collect(),
            callout: self.callout,
            poll: self.poll,
            media_grid: self.media_grid.map(|g| StreamMediaGridSpec {
                tiles: g
                    .tiles
                    .into_iter()
                    .map(|t| StreamMediaTileSpec {
                        attachment_idx: t.attachment_idx,
                        thumbnail: t.thumbnail,
                        full_media: t.full_media,
                        thumbnail_dims: t.thumbnail_dims,
                        natural_dims: t.natural_dims,
                        kind: t.kind,
                        badge_label: t.badge_label,
                        expansion_mode: t.expansion_mode,
                        is_sub_focused: false,
                        sensitive_blurred: t.sensitive_blurred,
                        on_select: None,
                        on_press: None,
                        on_toggle_zoom: None,
                        on_reveal_sensitive: None,
                    })
                    .collect(),
                expansion_mode: g.expansion_mode,
                sensitive_blurred: g.sensitive_blurred,
                max_expanded_height: g.max_expanded_height,
                layout: g.layout,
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
                            is_parent_ref: s.is_parent_ref,
                            link: None,
                            hover_preview_key: None,
                        })
                        .collect(),
                    media_tiles: q.media_tiles,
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
            inline_banner: None,
            footer_pills: self
                .footer_pills
                .into_iter()
                .filter(|p| p.on_click.is_none() || p.show_in_screenshot)
                .map(|p| StreamFooterPillSpec {
                    label: p.label,
                    tone: p.tone,
                    icon: p.icon,
                    tooltip: None,
                    active_tone: None,
                    ghost: p.ghost,
                    hover_preview_key: None,
                    is_parent_ref: p.is_parent_ref,
                    show_in_screenshot: p.show_in_screenshot,
                    on_click: None,
                    on_middle_click: None,
                    hint_id: None,
                })
                .collect(),
            raw_depth: self.raw_depth,
            padding_override: self.padding_override,
            nested_path: Vec::new(),
            is_focused: false,
            is_selected: false,
            is_matched: false,
            is_op: self.is_op,
            is_sticky: self.is_sticky,
            is_category_header: self.is_category_header,
            dimmed: self.dimmed,
            border_tone: self.border_tone,
            is_filtered_stub: self.is_filtered_stub,
            filtered_stub_label: self.filtered_stub_label,
            filtered_stub_reason: self.filtered_stub_reason,
            on_reveal_stub: None,
            on_collapse_stub: None,
            on_toggle_select: None,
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
fn expand_hover_target_keys(
    hover_target_key: Option<&str>,
    aliases: &[(&str, &str)],
) -> Vec<String> {
    let Some(pk) = hover_target_key.filter(|k| !k.is_empty()) else {
        return Vec::new();
    };
    let mut keys = vec![pk.to_string()];
    for &(a, b) in aliases {
        if a == pk && !keys.iter().any(|k| k == b) {
            keys.push(b.to_string());
        } else if b == pk && !keys.iter().any(|k| k == a) {
            keys.push(a.to_string());
        }
    }
    keys
}

fn mark_card_parent_quote_references<M>(card: &mut StreamCardSpec<M>, parent_keys: &[String]) {
    if parent_keys.is_empty() {
        return;
    }
    for span in &mut card.body_spans {
        if let Some(ref hk) = span.hover_preview_key
            && parent_keys.iter().any(|pk| pk == hk)
        {
            span.is_parent_ref = true;
        }
    }
    for block in &mut card.body_blocks {
        if let BodyBlock::Text(spans) = block {
            for span in spans {
                if let Some(ref hk) = span.hover_preview_key
                    && parent_keys.iter().any(|pk| pk == hk)
                {
                    span.is_parent_ref = true;
                }
            }
        }
    }
    for pill in card
        .footer_pills
        .iter_mut()
        .chain(card.pills_row.iter_mut())
    {
        if let Some(ref hk) = pill.hover_preview_key
            && parent_keys.iter().any(|pk| pk == hk)
        {
            pill.is_parent_ref = true;
        }
    }
}

/// Marks every `ParentQuoteReference` inside a flat pre-order slice of [`StreamCardSpec<M>`]
/// (such as offscreen `StreamScreenshot` captures where nesting is encoded via `raw_depth`).
/// For each card with `raw_depth > 0`, only the **immediate** enclosing parent (`raw_depth` strictly
/// less than the child's) is matched against `body_spans`, `footer_pills`, and `pills_row`
/// `hover_preview_key`s (honoring `aliases`).
pub fn mark_flat_nested_parent_quote_references<M>(
    cards: &mut [StreamCardSpec<M>],
    aliases: &[(&str, &str)],
) {
    let mut stack: Vec<(u16, Vec<String>)> = Vec::new();
    for card in cards.iter_mut() {
        let depth = card.raw_depth;
        while stack.last().is_some_and(|(d, _)| *d >= depth) {
            stack.pop();
        }
        if depth > 0
            && let Some((_, parent_keys)) = stack.last()
        {
            mark_card_parent_quote_references(card, parent_keys);
        }
        let own_keys = expand_hover_target_keys(card.hover_target_key.as_deref(), aliases);
        stack.push((depth, own_keys));
    }
}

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
            for block in &node.spec.body_blocks {
                if let BodyBlock::Text(spans) = block {
                    for sp in spans {
                        if let Some(ref k) = sp.hover_preview_key {
                            out.insert(k.clone());
                        }
                    }
                }
            }
            for pill in node.spec.pills_row.iter().chain(&node.spec.footer_pills) {
                if let Some(ref k) = pill.hover_preview_key {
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

    /// Marks every `ParentQuoteReference` inside nested `InlineReplyTree` cards (`Self::Stream`):
    /// for each parent–child edge, any body span or footer/reply pill on the immediate child whose
    /// `hover_preview_key` matches the parent card's `hover_target_key` (or an equivalent alias in
    /// `aliases`) receives `is_parent_ref = true`. Only the **immediate** parent is matched at each
    /// nesting level (higher ancestors are not marked).
    pub fn mark_nested_parent_quote_references(&mut self, aliases: &[(&str, &str)]) {
        fn mark_node<M>(node: &mut NestedCardNode<StreamCardSpec<M>>, aliases: &[(&str, &str)]) {
            let parent_keys =
                expand_hover_target_keys(node.spec.hover_target_key.as_deref(), aliases);
            for child in &mut node.children {
                mark_card_parent_quote_references(&mut child.spec, &parent_keys);
                mark_node(child, aliases);
            }
        }

        if let Self::Stream { roots, .. } = self {
            for r in roots {
                mark_node(r, aliases);
            }
        }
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
                    || !node.spec.body_blocks.is_empty()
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
    if !node.spec.body_blocks.is_empty() {
        let mut link_embed_idx = 0usize;
        for block in &node.spec.body_blocks {
            match block {
                BodyBlock::Text(spans) => {
                    for span in spans {
                        if let Some(ref msg) = span.link {
                            let hid = stream_span_hint_id(prefix, item_key, link_idx);
                            if let Some(cand) = map_message(msg, hid, item_key) {
                                out.push(cand);
                            }
                            link_idx += 1;
                        }
                    }
                }
                BodyBlock::LinkEmbed(spec) => {
                    let action_msg = match &spec.state {
                        LinkEmbedState::Unloaded | LinkEmbedState::Failed(_) => {
                            spec.on_load.as_ref()
                        }
                        LinkEmbedState::Loaded(_) => spec.on_primary.as_ref(),
                        LinkEmbedState::Loading => None,
                    };
                    if let Some(msg) = action_msg {
                        let hid = spec.hint_id.clone().unwrap_or_else(|| {
                            stream_link_embed_hint_id(prefix, item_key, link_embed_idx)
                        });
                        if let Some(cand) = map_message(msg, hid, item_key) {
                            out.push(cand);
                        }
                    }
                    link_embed_idx += 1;
                }
            }
        }
    } else {
        for span in &node.spec.body_spans {
            if let Some(ref msg) = span.link {
                let hid = stream_span_hint_id(prefix, item_key, link_idx);
                if let Some(cand) = map_message(msg, hid, item_key) {
                    out.push(cand);
                }
                link_idx += 1;
            }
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
    for pill in &node.spec.right_header_pills {
        if let (Some(hid), Some(msg)) = (&pill.hint_id, &pill.on_click)
            && let Some(cand) = map_message(msg, hid.clone(), item_key)
        {
            out.push(cand);
        }
    }
    for pill in &node.spec.pills_row {
        if let (Some(hid), Some(msg)) = (&pill.hint_id, &pill.on_click)
            && let Some(cand) = map_message(msg, hid.clone(), item_key)
        {
            out.push(cand);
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

/// Selects item indices for `ScreenshotCaptureScope::SelectedOrFocused` on flat streams that
/// interleave expanded inline reply children (`is_inline_nested == true`) immediately after their
/// root card. When any item is selected, collects each selected item plus any immediately following
/// inline children (deduplicated in stream order); otherwise falls back to `focused_idx` (clamped)
/// plus its inline children.
pub fn collect_selected_or_focused_with_inline_children<T, FSel, FInline>(
    items: &[T],
    focused_idx: usize,
    mut is_selected: FSel,
    mut is_inline_nested: FInline,
) -> Vec<usize>
where
    FSel: FnMut(&T) -> bool,
    FInline: FnMut(&T) -> bool,
{
    if items.is_empty() {
        return Vec::new();
    }
    let mut picked = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push_with_inline = |start_idx: usize| {
        if seen.insert(start_idx) {
            picked.push(start_idx);
        }
        if !is_inline_nested(&items[start_idx]) {
            let mut j = start_idx + 1;
            while j < items.len() && is_inline_nested(&items[j]) {
                if seen.insert(j) {
                    picked.push(j);
                }
                j += 1;
            }
        }
    };

    let mut any_selected = false;
    for (idx, item) in items.iter().enumerate() {
        if is_selected(item) {
            any_selected = true;
            push_with_inline(idx);
        }
    }
    if !any_selected {
        let idx = focused_idx.min(items.len().saturating_sub(1));
        push_with_inline(idx);
    }
    picked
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
                ..Default::default()
            }],
            body_spans: vec![RichTextSpan {
                text: "let x = 42;".to_string(),
                style: RichTextStyle::InlineCode,
                bold: false,
                underline: false,
                highlight: false,
                is_parent_ref: false,
                link: None,
                hover_preview_key: None,
            }],
            footer_pills: vec![StreamFooterPillSpec {
                label: "Reply".to_string(),
                tone: StreamTone::Muted,
                on_click: Some(()),
                ..Default::default()
            }],
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            ..Default::default()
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
                is_parent_ref: false,
                link: Some("https://example.com/nested".to_string()),
                hover_preview_key: None,
            }],
            raw_depth: 1,
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            ..Default::default()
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
                is_parent_ref: false,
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
                media_tiles: Vec::new(),
                on_click: Some("https://www.reddit.com/r/rust/comments/orig1/card".to_string()),
            })),
            media_pills: Vec::new(),
            embeds: Vec::new(),
            footer_pills: vec![StreamFooterPillSpec {
                label: "Read".to_string(),
                tone: StreamTone::Primary,
                on_click: Some("https://example.com/read".to_string()),
                hint_id: Some("demo:read:1".to_string()),
                ..Default::default()
            }],
            is_focused: true,
            on_click: Some("https://example.com/root-card".to_string()),
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            ..Default::default()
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
                    ..Default::default()
                },
                StreamChipSpec {
                    text: "OP".to_string(),
                    tone: StreamTone::Accent,
                    bold: true,
                    ..Default::default()
                },
                StreamChipSpec {
                    text: "#1".to_string(),
                    tone: StreamTone::Muted,
                    ..Default::default()
                },
            ],
            body_spans: vec![RichTextSpan::plain("Opening body text")],
            is_op: true,
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            hover_target_key: Some("demo:op".to_string()),
            ..Default::default()
        };
        let child_card = StreamCardSpec::<()> {
            key: "c1".to_string(),
            item_key: 2,
            header_chips: vec![
                StreamChipSpec {
                    text: "Bob".to_string(),
                    tone: StreamTone::Primary,
                    bold: true,
                    ..Default::default()
                },
                StreamChipSpec {
                    text: "OP".to_string(),
                    tone: StreamTone::Accent,
                    bold: true,
                    ..Default::default()
                },
            ],
            body_spans: vec![
                RichTextSpan::plain(">>OP").with_hover_preview_key("demo:op_alias"),
                RichTextSpan::plain(">>missing").with_hover_preview_key("demo:999"),
                RichTextSpan::plain(">>stub").with_hover_preview_key("demo:stub"),
            ],
            raw_depth: 1,
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            hover_target_key: Some("demo:c1".to_string()),
            ..Default::default()
        };
        let stub_card = StreamCardSpec::<()> {
            key: "stub".to_string(),
            item_key: 3,
            header_chips: vec![StreamChipSpec {
                text: "[Filtered]".to_string(),
                tone: StreamTone::Muted,
                ..Default::default()
            }],
            body_spans: vec![RichTextSpan::plain(">>c1").with_hover_preview_key("demo:c1")],
            raw_depth: 1,
            is_filtered_stub: true,
            filtered_stub_label: Some("Filtered".to_string()),
            width_mode: CardWidthMode::Tight,
            max_width_px: 800,
            hover_target_key: Some("demo:stub".to_string()),
            ..Default::default()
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

    #[test]
    fn mark_nested_parent_quote_references_marks_only_immediate_parent_spans_and_pills() {
        let card_a = StreamCardSpec::<()> {
            item_key: 1,
            hover_target_key: Some("demo:op".to_string()),
            body_spans: vec![RichTextSpan::plain("OP")],
            ..Default::default()
        };
        let card_b = StreamCardSpec::<()> {
            item_key: 2,
            hover_target_key: Some("demo:b".to_string()),
            body_spans: vec![
                RichTextSpan::styled(">>OP", RichTextStyle::QuoteLink)
                    .with_hover_preview_key("demo:op_alias"),
                RichTextSpan::plain(" reply B"),
            ],
            ..Default::default()
        };
        let card_c = StreamCardSpec::<()> {
            item_key: 3,
            hover_target_key: Some("demo:c".to_string()),
            body_spans: vec![
                RichTextSpan::styled(">>OP", RichTextStyle::QuoteLink)
                    .with_hover_preview_key("demo:op_alias"),
                RichTextSpan::plain(" and "),
                RichTextSpan::styled(">>B", RichTextStyle::QuoteLink)
                    .with_hover_preview_key("demo:b"),
            ],
            footer_pills: vec![
                StreamFooterPillSpec {
                    label: "Replies: B".to_string(),
                    hover_preview_key: Some("demo:b".to_string()),
                    show_in_screenshot: true,
                    ..Default::default()
                },
                StreamFooterPillSpec {
                    label: "Replies: OP".to_string(),
                    hover_preview_key: Some("demo:op".to_string()),
                    show_in_screenshot: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let mut body = StreamPageBody::Stream {
            roots: vec![NestedCardNode {
                card_idx: 0,
                item_key: 1,
                raw_depth: 0,
                spec: card_a,
                children: vec![NestedCardNode {
                    card_idx: 1,
                    item_key: 2,
                    raw_depth: 1,
                    spec: card_b,
                    children: vec![NestedCardNode {
                        card_idx: 2,
                        item_key: 3,
                        raw_depth: 2,
                        spec: card_c,
                        children: Vec::new(),
                    }],
                }],
            }],
            max_visual_depth: 4,
            load_more: None,
            empty_message: String::new(),
        };

        body.mark_nested_parent_quote_references(&[("demo:op_alias", "demo:op")]);

        let StreamPageBody::Stream { roots, .. } = &body else {
            unreachable!();
        };
        let node_b = &roots[0].children[0];
        assert!(
            node_b.spec.body_spans[0].is_parent_ref,
            "depth-1 child B must mark >>OP (via alias) as ParentQuoteReference"
        );
        let node_c = &node_b.children[0];
        assert!(
            !node_c.spec.body_spans[0].is_parent_ref,
            "depth-2 child C must NOT mark higher ancestor OP"
        );
        assert!(
            node_c.spec.body_spans[2].is_parent_ref,
            "depth-2 child C must mark immediate parent B"
        );
        assert!(node_c.spec.footer_pills[0].is_parent_ref);
        assert!(!node_c.spec.footer_pills[1].is_parent_ref);

        // Screenshot conversion (`into_unit`) preserves `is_parent_ref` on both spans & pills.
        let unit_c = node_c.spec.clone().into_unit();
        assert!(unit_c.body_spans[2].is_parent_ref);
        assert!(unit_c.footer_pills[0].is_parent_ref);

        // QuoteHoverPreview dynamically highlights the hovered card's origin key.
        let preview_c = node_c
            .spec
            .to_quote_hover_preview_card()
            .with_parent_origin_key(Some("demo:b"));
        assert!(!preview_c.body_spans[0].is_parent_ref);
        assert!(preview_c.body_spans[2].is_parent_ref);

        // Flat pre-order screenshot cards (`mark_flat_nested_parent_quote_references`) match the
        // exact same immediate-parent-only invariant before `.into_unit()`.
        let mut flat = vec![
            StreamCardSpec::<()> {
                item_key: 1,
                raw_depth: 0,
                hover_target_key: Some("demo:op".to_string()),
                ..Default::default()
            },
            StreamCardSpec::<()> {
                item_key: 2,
                raw_depth: 1,
                hover_target_key: Some("demo:b".to_string()),
                body_spans: vec![
                    RichTextSpan::styled(">>OP", RichTextStyle::QuoteLink)
                        .with_hover_preview_key("demo:op_alias"),
                ],
                ..Default::default()
            },
            StreamCardSpec::<()> {
                item_key: 3,
                raw_depth: 2,
                hover_target_key: Some("demo:c".to_string()),
                body_spans: vec![
                    RichTextSpan::styled(">>OP", RichTextStyle::QuoteLink)
                        .with_hover_preview_key("demo:op_alias"),
                    RichTextSpan::styled(">>B", RichTextStyle::QuoteLink)
                        .with_hover_preview_key("demo:b"),
                ],
                ..Default::default()
            },
        ];
        mark_flat_nested_parent_quote_references(&mut flat, &[("demo:op_alias", "demo:op")]);
        assert!(flat[1].body_spans[0].is_parent_ref);
        assert!(!flat[2].body_spans[0].is_parent_ref);
        assert!(flat[2].body_spans[1].is_parent_ref);
    }

    #[test]
    fn test_into_unit_preserves_pills_row_callout_and_has_any_media() {
        let card: StreamCardSpec<String> = StreamCardSpec {
            pills_row_label: Some("Replies:".to_string()),
            pills_row: vec![StreamFooterPillSpec {
                label: "↪ @alice".to_string(),
                is_parent_ref: true,
                show_in_screenshot: true,
                on_click: Some("click".to_string()),
                ..Default::default()
            }],
            callout: Some(StreamCalloutSpec {
                icon: Some(crate::IconId::NoteSticky),
                title: "Context".to_string(),
                body_spans: vec![RichTextSpan::plain("Note body")],
            }),
            quoted_card: Some(Box::new(StreamQuotedCardSpec {
                author_label: "Dave".to_string(),
                timestamp_label: String::new(),
                body_spans: Vec::new(),
                media_tiles: vec![StreamQuotedMediaTileSpec {
                    thumbnail: Some(MediaKey::ephemeral("q1")),
                    is_video: false,
                    sensitive_blurred: false,
                }],
                meta_label: None,
                on_click: Some("open".to_string()),
            })),
            ..Default::default()
        };
        assert!(card.has_any_media());
        let unit = card.into_unit();
        assert_eq!(unit.pills_row_label.as_deref(), Some("Replies:"));
        assert_eq!(unit.pills_row.len(), 1);
        assert!(unit.pills_row[0].is_parent_ref);
        assert!(unit.callout.is_some());
        assert!(unit.has_any_media());
    }

    #[test]
    fn stream_card_body_blocks_has_any_media_heights_and_hints() {
        let yt_key = crate::LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ?t=42s").expect("yt");
        let x_key = crate::LinkEmbedKey::parse("https://x.com/jack/status/20").expect("x");

        let loaded_yt = crate::LinkEmbedData {
            provider: crate::LinkEmbedProvider::YouTube,
            canonical_url: yt_key.canonical_url.clone(),
            display_url: yt_key.canonical_url.clone(),
            title: "Demo Video".into(),
            author_name: "Demo Channel".into(),
            author_handle: None,
            body_text: None,
            timestamp_label: None,
            thumbnail_url: Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg".into()),
            thumbnail_media_key: Some(MediaKey::ephemeral("embed:thumb:yt:dQw4w9WgXcQ")),
        };

        let card_unloaded = StreamCardSpec::<String> {
            key: "p1".into(),
            item_key: 10,
            body_blocks: vec![
                BodyBlock::Text(vec![RichTextSpan::link(
                    "https://youtu.be/dQw4w9WgXcQ?t=42s",
                    "open:yt".to_string(),
                )]),
                BodyBlock::LinkEmbed(crate::LinkEmbedSpec {
                    key: yt_key.clone(),
                    raw_url: "https://youtu.be/dQw4w9WgXcQ?t=42s".into(),
                    state: LinkEmbedState::Unloaded,
                    on_load: Some("load:yt".to_string()),
                    on_primary: Some("primary:yt".to_string()),
                    on_open_browser: Some("browser:yt".to_string()),
                    hint_id: Some(stream_link_embed_hint_id("demo", 10, 0)),
                }),
                BodyBlock::Text(vec![RichTextSpan::link(
                    "https://x.com/jack/status/20",
                    "open:x".to_string(),
                )]),
                BodyBlock::LinkEmbed(crate::LinkEmbedSpec {
                    key: x_key.clone(),
                    raw_url: "https://x.com/jack/status/20".into(),
                    state: LinkEmbedState::Loading,
                    on_load: Some("load:x".to_string()),
                    on_primary: Some("primary:x".to_string()),
                    on_open_browser: Some("browser:x".to_string()),
                    hint_id: Some(stream_link_embed_hint_id("demo", 10, 1)),
                }),
            ],
            ..Default::default()
        };

        assert!(!card_unloaded.has_any_media());
        assert!(card_unloaded.estimate_body_blocks_embed_height(1.0, false) > 0.0);
        assert_eq!(card_unloaded.estimate_body_blocks_embed_height(1.0, true), 0.0);

        let card_loaded = StreamCardSpec::<String> {
            key: "p2".into(),
            item_key: 20,
            body_blocks: vec![
                BodyBlock::Text(vec![RichTextSpan::plain("Check this out:")]),
                BodyBlock::LinkEmbed(crate::LinkEmbedSpec {
                    key: yt_key,
                    raw_url: "https://youtu.be/dQw4w9WgXcQ?t=42s".into(),
                    state: LinkEmbedState::loaded(loaded_yt),
                    on_load: Some("load:yt".to_string()),
                    on_primary: Some("primary:yt".to_string()),
                    on_open_browser: Some("browser:yt".to_string()),
                    hint_id: Some(stream_link_embed_hint_id("demo", 20, 0)),
                }),
            ],
            ..Default::default()
        };
        assert!(card_loaded.has_any_media());
        assert!(card_loaded.estimate_body_blocks_embed_height(1.0, true) > 0.0);
        let unit = card_loaded.clone().into_unit();
        assert!(unit.has_any_media());
        assert_eq!(unit.body_blocks.len(), 2);

        let page = StreamPageSpec {
            plugin_prefix: "demo",
            toolbar: ToolbarSpec::new(),
            auth_recovery: None,
            error: None,
            is_loading: false,
            loading_message: String::new(),
            empty_action: None,
            state_hash: 0,
            focus_item_key: None,
            hover_previews: std::collections::HashMap::new(),
            body: StreamPageBody::Stream {
                roots: vec![
                    NestedCardNode {
                        card_idx: 0,
                        item_key: 10,
                        raw_depth: 0,
                        spec: card_unloaded,
                        children: Vec::new(),
                    },
                    NestedCardNode {
                        card_idx: 1,
                        item_key: 20,
                        raw_depth: 0,
                        spec: card_loaded,
                        children: Vec::new(),
                    },
                ],
                max_visual_depth: 4,
                load_more: None,
                empty_message: String::new(),
            },
        };
        let stream: VirtualStream<u64> = VirtualStream::new();
        let hints = page.collect_visible_hints(&stream, "demo", 1, 1000.0, 800.0, |m, hid, _| {
            Some(HintCandidate::open_url(hid, m.clone()))
        });
        let pairs: Vec<(&str, &str)> = hints
            .iter()
            .map(|h| (h.id.as_str(), h.action.copyable_url().unwrap_or("")))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("demo:span:10:0", "open:yt"),
                ("demo:link_embed:10:0", "load:yt"),
                ("demo:span:10:1", "open:x"),
                // Loading embed has no hint target
                ("demo:link_embed:20:0", "primary:yt"),
            ]
        );
    }
}
