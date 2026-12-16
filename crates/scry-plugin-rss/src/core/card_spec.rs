//! Toolkit-free card layout, typography, snippet, and height estimation for `scry-plugin-rss`.
//!
//! Shared by both `iced_view` and `egui_view` so RSS entry cards, article views, and
//! virtualized scroll height estimates stay pixel-consistent and testable under
//! `--no-default-features`.

use scry_core::{CardPadding, CardWidthMode, TimestampDisplayMode};
use scry_plugin_sdk::format_post_timestamp;

use crate::model::RssEntry;

/// Standard inner padding for RSS entry and article cards across toolkits.
pub const RSS_CARD_PADDING: CardPadding = CardPadding {
    top: 10.0,
    right: 12.0,
    bottom: 10.0,
    left: 12.0,
};

/// Scales a base font size in logical points and clamps it to readable bounds.
pub fn rss_scaled_pt(base: f32, font_scale: f32) -> f32 {
    (base * font_scale).round().clamp(8.0, 48.0)
}

/// Resolves the outer card width in logical pixels for the active `CardWidthMode`.
pub fn rss_card_outer_width(mode: CardWidthMode, max_card_width: f32, stream_avail_w: f32) -> f32 {
    let avail = stream_avail_w.max(240.0);
    match mode {
        CardWidthMode::Expand => avail,
        CardWidthMode::Fixed | CardWidthMode::Tight => {
            if max_card_width > 0.0 {
                avail.min(max_card_width.max(280.0))
            } else {
                avail
            }
        }
    }
}

/// Extracts a bounded character-safe snippet from an entry's summary (falling back to content).
pub fn entry_snippet(entry: &RssEntry, max_chars: usize) -> String {
    let raw = if !entry.summary.trim().is_empty() {
        entry.summary.trim()
    } else {
        entry.content_text.trim()
    };
    if raw.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (idx, ch) in raw.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// Estimates an RSS entry card's vertical height in logical pixels for virtualized streams.
pub fn estimate_entry_height_px(entry: &RssEntry, outer_w: f32, font_scale: f32) -> f32 {
    let inner_w = (outer_w - RSS_CARD_PADDING.left - RSS_CARD_PADDING.right).max(180.0);
    let chars_per_line = (inner_w / (7.5 * font_scale)).max(24.0);
    let title_lines = ((entry.title.chars().count() as f32) / chars_per_line)
        .ceil()
        .clamp(1.0, 4.0);
    let snippet = entry_snippet(entry, 320);
    let body_lines = if snippet.is_empty() {
        0.0
    } else {
        ((snippet.chars().count() as f32) / chars_per_line)
            .ceil()
            .clamp(1.0, 6.0)
    };
    let media_h = if entry.media_url.is_some() { 180.0 } else { 0.0 };
    (68.0 + title_lines * 20.0 * font_scale + body_lines * 18.0 * font_scale + media_h).max(88.0)
}

/// Pre-resolved toolkit-agnostic presentation model for an RSS entry or article card.
#[derive(Debug, Clone, PartialEq)]
pub struct RssEntryCardModel {
    pub read_badge_label: &'static str,
    pub is_unread_accent: bool,
    pub read_badge_width: f32,
    pub is_dimmed: bool,
    pub author: Option<String>,
    pub timestamp_label: Option<String>,
    pub body_text: String,
    pub badge_pt: f32,
    pub header_pt: f32,
    pub title_pt: f32,
    pub body_pt: f32,
}

/// Projects an [`RssEntry`] into a toolkit-agnostic [`RssEntryCardModel`].
pub fn build_rss_entry_card_model(
    entry: &RssEntry,
    font_scale: f32,
    timestamp_mode: TimestampDisplayMode,
    full_article: bool,
) -> RssEntryCardModel {
    let author = entry
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let timestamp_label = entry
        .published_ts
        .filter(|&ts| ts > 0)
        .map(|ts| format_post_timestamp(ts, timestamp_mode, None));
    let body_text = if full_article {
        entry.body_text().to_string()
    } else {
        entry_snippet(entry, 320)
    };
    RssEntryCardModel {
        read_badge_label: if entry.is_read { "Read" } else { "Unread" },
        is_unread_accent: !entry.is_read,
        read_badge_width: (58.0 * font_scale).round(),
        is_dimmed: entry.is_read && !full_article,
        author,
        timestamp_label,
        body_text,
        badge_pt: rss_scaled_pt(11.0, font_scale),
        header_pt: rss_scaled_pt(12.0, font_scale),
        title_pt: rss_scaled_pt(if full_article { 17.0 } else { 14.0 }, font_scale),
        body_pt: rss_scaled_pt(13.0, font_scale),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry() -> RssEntry {
        RssEntry {
            key: 1,
            feed_url: "https://example.com/feed.xml".to_string(),
            entry_id: "e1".to_string(),
            title: "Rust 1.99 Released".to_string(),
            link: Some("https://example.com/post/1".to_string()),
            author: Some("  Rust Team  ".to_string()),
            published_ts: Some(1_700_000_000),
            summary: "Short summary text".to_string(),
            content_text: "Full article body text".to_string(),
            media_url: None,
            is_read: false,
        }
    }

    #[test]
    fn rss_card_spec_width_snippet_and_model_invariants() {
        assert_eq!(rss_scaled_pt(12.0, 1.0), 12.0);
        assert_eq!(rss_scaled_pt(4.0, 1.0), 8.0);
        assert_eq!(rss_scaled_pt(40.0, 2.0), 48.0);

        assert_eq!(rss_card_outer_width(CardWidthMode::Expand, 720.0, 1200.0), 1200.0);
        assert_eq!(rss_card_outer_width(CardWidthMode::Fixed, 720.0, 1200.0), 720.0);
        assert_eq!(rss_card_outer_width(CardWidthMode::Fixed, 720.0, 500.0), 500.0);

        let mut e = sample_entry();
        assert_eq!(entry_snippet(&e, 5), "Short…");
        let h_no_media = estimate_entry_height_px(&e, 720.0, 1.0);
        e.media_url = Some("https://example.com/img.png".to_string());
        let h_with_media = estimate_entry_height_px(&e, 720.0, 1.0);
        assert!((h_with_media - h_no_media - 180.0).abs() < 0.01);

        let model = build_rss_entry_card_model(&e, 1.0, TimestampDisplayMode::default(), false);
        assert_eq!(model.read_badge_label, "Unread");
        assert!(model.is_unread_accent);
        assert!(!model.is_dimmed);
        assert_eq!(model.author.as_deref(), Some("Rust Team"));
        assert!(model.timestamp_label.is_some());
        assert_eq!(model.body_text, "Short summary text");

        e.is_read = true;
        let read_full = build_rss_entry_card_model(&e, 1.0, TimestampDisplayMode::default(), true);
        assert_eq!(read_full.read_badge_label, "Read");
        assert!(!read_full.is_dimmed);
        assert_eq!(read_full.title_pt, 17.0);
    }
}
