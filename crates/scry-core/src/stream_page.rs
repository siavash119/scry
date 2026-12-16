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
    HeaderItemSpec, MediaExpansionMode, MediaKey, NestedCardNode, RichTextSpan, RichTextStyle,
    ToolbarSpec, UniversalCardSpec,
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
    pub thumbnail: Option<MediaKey>,
    pub full_media: Option<MediaKey>,
    pub natural_dims: Option<(u32, u32)>,
    pub kind: CardMediaTileKind,
    pub badge_label: Option<String>,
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
}

impl<M> StreamCardSpec<M> {
    /// Builds a declarative [`UniversalCardSpec`] matching the rendered header, body, code blocks,
    /// media/embed pills, and footer pills so frontend font measurers compute exact `Tight` widths.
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

        UniversalCardSpec {
            font_scale: scale,
            is_compact: false,
            padding,
            header_items,
            heading_text,
            body_text,
            footer_min_width,
            min_inner_width: 240.0,
            ..UniversalCardSpec::default()
        }
    }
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

/// Complete declarative page projection for any standard site plugin tab.
pub struct StreamPageSpec<M> {
    pub plugin_prefix: &'static str,
    pub toolbar: ToolbarSpec<M>,
    pub auth_recovery: Option<AuthRecoveryState>,
    pub error: Option<String>,
    pub is_loading: bool,
    pub loading_message: String,
    pub state_hash: u64,
    pub focus_item_key: Option<u64>,
    pub body: StreamPageBody<M>,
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
        };
        let u = card.to_universal_card_spec(1.0, STANDARD_ROOT_CARD_PADDING, false);
        assert_eq!(u.header_items.len(), 1);
        assert_eq!(u.body_text.as_deref(), Some("let x = 42;"));
        assert!(u.footer_min_width > 0.0);
    }
}
