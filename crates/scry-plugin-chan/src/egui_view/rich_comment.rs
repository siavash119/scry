//! Imageboard rich-comment adapter delegating `LayoutJob` construction, `Galley` caching, inline
//! search-match span highlighting, and `CharIndex` quote/URL hit-testing to [`scry_egui`].

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;

use egui::text::LayoutJob;
use egui::{Color32, Id, Pos2, Rect, Ui};
use scry_egui::{
    AppPalette, RenderedRichTextInspection, RichTextInteraction, build_rich_text_layout_job,
};
use scry_plugin_sdk::CompiledTextMatcher;

use crate::egui_view::state::RichCommentCache;
pub use crate::model::api::post::{
    CommentToken, QuoteTarget, RichCommentSpan, RichCommentStyle, annotate_quote_references,
    build_comment_rich_spans, build_comment_rich_spans_with_matcher,
    build_comment_rich_spans_with_math, clean_html_comment, tokenize_comment_spans,
    tokenize_rich_comment_line, tokenize_rich_line,
};

/// Re-exports [`scry_egui::rich_pinktext_color`] for `8chan.moe` `<pinktext` spans.
pub use scry_egui::rich_pinktext_color as egui_pinktext_color;

/// Re-exports [`scry_egui::rich_code_text_color`] for `[code]` monospace spans.
pub use scry_egui::rich_code_text_color as egui_code_text_color;

/// Stored metadata for a rendered comment widget on the current frame, keyed by
/// `egui_post_comment_id(tab_id, path)`.
pub type RenderedCommentInspection = RenderedRichTextInspection<QuoteTarget>;

/// Click interaction dispatched from a selectable `LayoutJob` post comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentSpanInteraction {
    QuoteLeftClick {
        path: Vec<u64>,
        target: QuoteTarget,
    },
    QuoteRightClick {
        path: Vec<u64>,
        target: QuoteTarget,
    },
}

/// Builds a highlighted [`LayoutJob`] and Unicode scalar (`CharIndex`) span table from an already
/// HTML-cleaned (and optionally `(You)`-annotated) comment string via [`build_comment_rich_spans`]
/// and [`build_rich_text_layout_job`].
pub fn build_comment_layout_job(
    annotated_clean: &str,
    wrap_width: f32,
    font_size: f32,
    default_text_color: Color32,
    palette: &AppPalette,
) -> (LayoutJob, Vec<(Range<usize>, QuoteTarget)>) {
    build_comment_layout_job_with_matches(
        annotated_clean,
        &[],
        wrap_width,
        font_size,
        default_text_color,
        palette,
    )
}

/// Builds a highlighted [`LayoutJob`] and Unicode scalar (`CharIndex`) span table with inline
/// search-match highlight ranges applied across `annotated_clean`.
pub fn build_comment_layout_job_with_matches(
    annotated_clean: &str,
    match_ranges: &[Range<usize>],
    wrap_width: f32,
    font_size: f32,
    default_text_color: Color32,
    palette: &AppPalette,
) -> (LayoutJob, Vec<(Range<usize>, QuoteTarget)>) {
    build_comment_layout_job_with_math(
        annotated_clean,
        match_ranges,
        wrap_width,
        font_size,
        default_text_color,
        palette,
        false,
    )
}

/// Like [`build_comment_layout_job_with_matches`], with optional `math_tags` (`[math]`/`[eqn]`)
/// TeX formatting enabled.
pub fn build_comment_layout_job_with_math(
    annotated_clean: &str,
    match_ranges: &[Range<usize>],
    wrap_width: f32,
    font_size: f32,
    default_text_color: Color32,
    palette: &AppPalette,
    enable_math_tags: bool,
) -> (LayoutJob, Vec<(Range<usize>, QuoteTarget)>) {
    let spans = build_comment_rich_spans_with_math(annotated_clean, match_ranges, enable_math_tags);
    build_rich_text_layout_job(&spans, wrap_width, font_size, default_text_color, palette)
}

/// Hit-tests `pointer_pos` against `galley` inside `label_rect`, guarding against empty-space
/// clicks beyond the end of short lines.
pub fn hit_test_galley_span<'a>(
    galley: &egui::Galley,
    label_rect: Rect,
    pointer_pos: Pos2,
    spans_by_char_range: &'a [(Range<usize>, QuoteTarget)],
) -> Option<&'a QuoteTarget> {
    scry_egui::hit_test_galley_span(galley, label_rect, pointer_pos, spans_by_char_range)
}

/// Computes the approximate screen-space bounding [`Rect`] of the first matching interactive span
/// inside a rendered comment (useful for deterministic headless UI click testing).
pub fn find_span_screen_rect(
    galley: &egui::Galley,
    label_rect: Rect,
    spans_by_char_range: &[(Range<usize>, QuoteTarget)],
    predicate: impl Fn(&QuoteTarget) -> bool,
) -> Option<Rect> {
    scry_egui::find_span_screen_rect(galley, label_rect, spans_by_char_range, predicate)
}

/// Parameters for [`render_selectable_rich_comment`].
pub struct SelectableRichCommentParams<'a> {
    pub tab_id: Option<scry_core::TabId>,
    pub comment_id: Option<Id>,
    pub cache: Option<&'a RichCommentCache>,
    pub raw_or_clean: &'a str,
    pub is_already_clean: bool,
    pub you_posts: &'a HashMap<u64, String>,
    pub op_no: Option<u64>,
    pub clear_epoch: u64,
    pub search_highlight: Option<(&'a str, &'a CompiledTextMatcher)>,
    pub current_path: &'a [u64],
    pub base_font_size: f32,
    pub font_scale: f32,
    pub palette: &'a AppPalette,
    pub interactive_quotes: bool,
    pub hint_mode: Option<&'a scry_core::HintModeState>,
    pub enable_math_tags: bool,
    pub reveal_spoilers: bool,
    pub hint_span_offset: usize,
}

/// Counts the number of distinct interactive link spans (matching `inject_hint_badges_in_spans`
/// deduplication of contiguous spans sharing the same `link`) in an annotated comment chunk.
pub fn count_interactive_comment_spans(annotated: &str, enable_math_tags: bool) -> usize {
    let spans = build_comment_rich_spans_with_math(annotated, &[], enable_math_tags);
    let mut count = 0usize;
    let mut prev_link: Option<QuoteTarget> = None;
    for span in spans {
        let is_same_as_prev = span.link.is_some() && span.link == prev_link;
        if span.link.is_some() && !is_same_as_prev {
            count += 1;
        }
        prev_link = span.link;
    }
    count
}

/// Renders a selectable `egui::Label::new(Arc::clone(&galley)).selectable(true)` comment via
/// [`scry_egui::show_selectable_rich_text`] with cached `Galley` reuse, inline search-match
/// span highlighting, drag-selection preservation, wheel-scroll pass-through, optional `HintMode`
/// badge injection (with `hint_span_offset` for multi-chunk interleaved embed comments), and
/// left/right-click quote & URL hit-testing.
pub fn render_selectable_rich_comment(
    ui: &mut Ui,
    params: SelectableRichCommentParams<'_>,
) -> Option<CommentSpanInteraction> {
    let SelectableRichCommentParams {
        tab_id,
        comment_id,
        cache,
        raw_or_clean,
        is_already_clean,
        you_posts,
        op_no,
        clear_epoch,
        search_highlight,
        current_path,
        base_font_size,
        font_scale,
        palette,
        interactive_quotes,
        hint_mode,
        enable_math_tags,
        reveal_spoilers,
        hint_span_offset,
    } = params;
    let font_size = scry_core::scaled_font_pt(base_font_size, font_scale).max(9.0);
    let you_posts_sig = you_posts.keys().fold(you_posts.len() as u64, |acc, &no| {
        acc ^ no.wrapping_mul(0x9E37_79B9_7F4A_7C15)
    });
    let immediate_parent_no = crate::core::quote_hover::chan_immediate_parent_no(current_path);
    let mut sig_h = std::collections::hash_map::DefaultHasher::new();
    you_posts_sig.hash(&mut sig_h);
    op_no.hash(&mut sig_h);
    clear_epoch.hash(&mut sig_h);
    enable_math_tags.hash(&mut sig_h);
    reveal_spoilers.hash(&mut sig_h);
    immediate_parent_no.hash(&mut sig_h);
    if let Some((q, _)) = search_highlight {
        1u8.hash(&mut sig_h);
        q.hash(&mut sig_h);
    } else {
        0u8.hash(&mut sig_h);
    }
    if let Some(hm) = interactive_quotes
        .then_some(hint_mode)
        .flatten()
        .filter(|h| h.active)
    {
        1u8.hash(&mut sig_h);
        hm.state_hash().hash(&mut sig_h);
        hint_span_offset.hash(&mut sig_h);
    }
    if current_path.is_empty() {
        raw_or_clean.hash(&mut sig_h);
    }
    let content_sig = sig_h.finish();

    let stable_id =
        comment_id.unwrap_or_else(|| Id::unique(("chan_egui_rich_comment", current_path)));

    let (interaction, hovered_link) = scry_egui::rich_text::show_selectable_rich_text_with_hover(
        ui,
        stable_id,
        comment_id,
        cache,
        current_path.to_vec(),
        content_sig,
        font_size,
        palette,
        interactive_quotes,
        false,
        !interactive_quotes,
        |wrap_w, eff_font_size| {
            let base_clean = if is_already_clean {
                raw_or_clean.to_string()
            } else {
                clean_html_comment(raw_or_clean)
            };
            let annotated = annotate_quote_references(&base_clean, you_posts, op_no);
            let matcher = search_highlight.map(|(_, m)| m);
            let mut spans =
                build_comment_rich_spans_with_matcher(&annotated, matcher, enable_math_tags);
            if reveal_spoilers {
                scry_core::RichTextSpan::reveal_spoilers_in_spans(&mut spans);
            }
            crate::core::quote_hover::chan_mark_parent_ref_spans(&mut spans, current_path);
            if interactive_quotes && hint_mode.is_some_and(|h| h.active) {
                let path_key = crate::core::plugin::chan_hint_path_key(current_path);
                let mut span_idx = hint_span_offset;
                let spans = scry_core::inject_hint_badges_in_spans(
                    spans,
                    hint_mode,
                    |_| {
                        let id = format!("chan:span:{path_key}:{span_idx}");
                        span_idx += 1;
                        Some(id)
                    },
                );
                scry_egui::build_rich_text_layout_job(
                    &spans,
                    wrap_w,
                    eff_font_size,
                    palette.text_primary,
                    palette,
                )
            } else {
                scry_egui::build_rich_text_layout_job(
                    &spans,
                    wrap_w,
                    eff_font_size,
                    palette.text_primary,
                    palette,
                )
            }
        },
    );

    if interactive_quotes
        && let Some((target, pos)) = hovered_link
        && let Some(key) = crate::core::quote_hover::chan_quote_hover_key(&target)
        && let Some(tid) = tab_id
    {
        let origin_keys = crate::egui_view::egui_chan_hover_origin_keys(current_path);
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                crate::egui_view::egui_chan_hover_preview_slot_id(tid),
                scry_egui::EguiQuoteHoverHit {
                    target_key: key,
                    origin_keys,
                    pointer_pos: pos,
                },
            );
        });
    }

    let interaction = interaction?;

    match interaction {
        RichTextInteraction::PrimaryClick(target) | RichTextInteraction::MiddleClick(target) => {
            Some(CommentSpanInteraction::QuoteLeftClick {
                path: current_path.to_vec(),
                target,
            })
        }
        RichTextInteraction::SecondaryClick(target) => {
            Some(CommentSpanInteraction::QuoteRightClick {
                path: current_path.to_vec(),
                target,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egui_math_layout_job_renders_inline_italic_and_block_surface() {
        let palette = AppPalette::default();
        let clean = "Let [math]x \\in \\mathbb{N}[/math] so [eqn]\\boxed{\\mathfrak{N}_{\\Omega} = B(M, M).}[/eqn]";

        let (job, _) = build_comment_layout_job_with_math(
            clean,
            &[],
            600.0,
            13.0,
            palette.text_primary,
            &palette,
            true,
        );
        assert!(job.text.contains("∈") && job.text.contains("ℕ"));
        assert!(job.text.contains("𝔑") && job.text.contains("B(M, M)."));
        assert!(!job.text.contains("[math]") && !job.text.contains("[eqn]"));
        assert!(
            job.sections.iter().any(|s| s.format.italics),
            "MathInline section must set italics in egui LayoutJob"
        );
        assert!(
            job.sections.iter().any(|s| s.format.background != Color32::TRANSPARENT),
            "MathBlock section must set a tinted background in egui LayoutJob"
        );

        let (literal_job, _) = build_comment_layout_job_with_math(
            clean,
            &[],
            600.0,
            13.0,
            palette.text_primary,
            &palette,
            false,
        );
        assert!(literal_job.text.contains("[math]x \\in \\mathbb{N}[/math]"));
    }
}
