//! Selectable `egui::text::LayoutJob` comment builder and `Galley` cursor hit-testing for
//! `>>quote`s (in-thread, cross-thread, and `(You)`), `>greentext`, and URLs.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use bough_egui::{AppPalette, mark_card_pointer_consumed};
use egui::text::{CCursor, LayoutJob};
use egui::{Color32, CursorIcon, FontId, Id, Pos2, Rect, Stroke, TextFormat, Ui};

use crate::egui_view::state::{CachedRichComment, RichCommentCacheKey};
pub use crate::model::api::post::{
    CommentToken, QuoteTarget, RichCommentSpan, RichCommentStyle, annotate_you_quotes,
    clean_html_comment, tokenize_comment_spans, tokenize_rich_comment_line, tokenize_rich_line,
};

fn blend_color32(a: Color32, b: Color32, weight_a_pct: u16) -> Color32 {
    let wa = weight_a_pct.min(100);
    let wb = 100 - wa;
    let mix = |ca: u8, cb: u8| -> u8 {
        ((u32::from(ca) * u32::from(wa) + u32::from(cb) * u32::from(wb) + 50) / 100) as u8
    };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Derives the `8chan.moe` `<pinktext` color purely from [`AppPalette`] semantic tokens
/// (`danger`, `accent`, `text_primary`) across Light and Dark themes.
pub fn egui_pinktext_color(p: &AppPalette) -> Color32 {
    let rose = blend_color32(p.danger, p.accent, 58);
    blend_color32(rose, p.text_primary, 85)
}

/// Derives the `[code]` monospace color purely from [`AppPalette`] semantic tokens
/// (`accent`, `text_secondary`) across Light and Dark themes.
pub fn egui_code_text_color(p: &AppPalette) -> Color32 {
    blend_color32(p.accent, p.text_secondary, 65)
}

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

fn palette_comment_signature(p: &AppPalette) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.text_primary.to_array().hash(&mut h);
    p.text_secondary.to_array().hash(&mut h);
    p.text_muted.to_array().hash(&mut h);
    p.bg_input.to_array().hash(&mut h);
    p.bg_card.to_array().hash(&mut h);
    p.accent.to_array().hash(&mut h);
    p.accent_green.to_array().hash(&mut h);
    p.accent_orange.to_array().hash(&mut h);
    p.danger.to_array().hash(&mut h);
    h.finish()
}

/// Builds a highlighted [`LayoutJob`] and Unicode scalar (`CharIndex`) span table from an already
/// HTML-cleaned (and optionally `(You)`-annotated) comment string, styling `>greentext`,
/// `<pinktext`, `==redtext==`, `[spoiler]`/`**spoiler**`, `[code]` monospace, `/roll` dice rolls,
/// `>>quote`s, and URLs.
pub fn build_comment_layout_job(
    annotated_clean: &str,
    wrap_width: f32,
    font_size: f32,
    default_text_color: Color32,
    palette: &AppPalette,
) -> (LayoutJob, Vec<(Range<usize>, QuoteTarget)>) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width.max(40.0);

    let font_id = FontId::proportional(font_size.max(8.0));
    let mono_font_id = FontId::monospace((font_size * 0.92).round().max(8.0));
    let pink_col = egui_pinktext_color(palette);
    let code_col = egui_code_text_color(palette);
    let line_height = Some(bough_egui::body_line_height(font_size));
    let mut spans_by_char_range: Vec<(Range<usize>, QuoteTarget)> = Vec::new();
    let mut char_cursor: usize = 0;
    let mut in_multiline_code = false;

    for (line_idx, line) in annotated_clean.split('\n').enumerate() {
        if line_idx > 0 {
            job.append(
                "\n",
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    line_height,
                    color: default_text_color,
                    ..Default::default()
                },
            );
            char_cursor += 1;
        }
        if line.is_empty() {
            continue;
        }

        for rspan in tokenize_rich_comment_line(line, &mut in_multiline_code) {
            match rspan.token {
                CommentToken::Text(txt) => {
                    if !txt.is_empty() {
                        let len_chars = txt.chars().count();
                        let fmt = match rspan.style {
                            RichCommentStyle::Normal => TextFormat {
                                font_id: font_id.clone(),
                                line_height,
                                color: default_text_color,
                                ..Default::default()
                            },
                            RichCommentStyle::Greentext => TextFormat {
                                font_id: font_id.clone(),
                                line_height,
                                color: palette.accent_green,
                                ..Default::default()
                            },
                            RichCommentStyle::Pinktext => TextFormat {
                                font_id: font_id.clone(),
                                line_height,
                                color: pink_col,
                                ..Default::default()
                            },
                            RichCommentStyle::Redtext => TextFormat {
                                font_id: font_id.clone(),
                                line_height,
                                color: palette.danger,
                                ..Default::default()
                            },
                            RichCommentStyle::Spoiler => TextFormat {
                                font_id: font_id.clone(),
                                line_height,
                                color: palette.text_muted,
                                background: palette.bg_input,
                                ..Default::default()
                            },
                            RichCommentStyle::Code => TextFormat {
                                font_id: mono_font_id.clone(),
                                line_height,
                                color: code_col,
                                background: palette.bg_input,
                                ..Default::default()
                            },
                            RichCommentStyle::DiceRoll => TextFormat {
                                font_id: font_id.clone(),
                                line_height,
                                color: palette.accent_orange,
                                background: palette.bg_input,
                                ..Default::default()
                            },
                        };
                        job.append(txt, 0.0, fmt);
                        char_cursor += len_chars;
                    }
                }
                CommentToken::Quote { text, target } => {
                    if !text.is_empty() {
                        let len_chars = text.chars().count();
                        let is_you_quote = text.ends_with(" (You)");
                        let q_color = if is_you_quote {
                            palette.accent_orange
                        } else {
                            palette.accent
                        };
                        job.append(
                            text,
                            0.0,
                            TextFormat {
                                font_id: font_id.clone(),
                                line_height,
                                color: q_color,
                                underline: Stroke::new(1.0, q_color),
                                ..Default::default()
                            },
                        );
                        spans_by_char_range.push((char_cursor..(char_cursor + len_chars), target));
                        char_cursor += len_chars;
                    }
                }
                CommentToken::Url { text, url } => {
                    if !text.is_empty() {
                        let len_chars = text.chars().count();
                        job.append(
                            text,
                            0.0,
                            TextFormat {
                                font_id: font_id.clone(),
                                line_height,
                                color: palette.accent,
                                underline: Stroke::new(1.0, palette.accent),
                                ..Default::default()
                            },
                        );
                        spans_by_char_range
                            .push((char_cursor..(char_cursor + len_chars), QuoteTarget::Url(url)));
                        char_cursor += len_chars;
                    }
                }
            }
        }
    }

    (job, spans_by_char_range)
}

/// Hit-tests `pointer_pos` against `galley` inside `label_rect`, guarding against empty-space
/// clicks beyond the end of short lines.
pub fn hit_test_galley_span<'a>(
    galley: &egui::Galley,
    label_rect: Rect,
    pointer_pos: Pos2,
    spans_by_char_range: &'a [(Range<usize>, QuoteTarget)],
) -> Option<&'a QuoteTarget> {
    if spans_by_char_range.is_empty() || !label_rect.expand(2.0).contains(pointer_pos) {
        return None;
    }
    let local_pos = pointer_pos - label_rect.min;
    let ccursor = galley.cursor_from_pos(local_pos);
    let char_idx = ccursor.index.0;
    let cursor_rect = galley.pos_from_cursor(ccursor);
    if (local_pos.x - cursor_rect.min.x).abs() > 24.0
        || local_pos.y < cursor_rect.min.y - 6.0
        || local_pos.y > cursor_rect.max.y + 6.0
    {
        return None;
    }
    spans_by_char_range
        .iter()
        .find(|(range, _)| range.contains(&char_idx))
        .map(|(_, target)| target)
}

/// Computes the approximate screen-space bounding [`Rect`] of the first matching interactive span
/// inside a rendered comment (useful for deterministic headless UI click testing).
pub fn find_span_screen_rect(
    galley: &egui::Galley,
    label_rect: Rect,
    spans_by_char_range: &[(Range<usize>, QuoteTarget)],
    predicate: impl Fn(&QuoteTarget) -> bool,
) -> Option<Rect> {
    let (range, _) = spans_by_char_range.iter().find(|(_, t)| predicate(t))?;
    let r_start = galley.pos_from_cursor(CCursor::new(range.start));
    let r_end = galley.pos_from_cursor(CCursor::new(range.end));
    let min = label_rect.min + r_start.min.to_vec2();
    let max_x = if (r_end.min.y - r_start.min.y).abs() < 4.0 {
        label_rect.min.x + r_end.min.x.max(r_start.min.x + 8.0)
    } else {
        label_rect.max.x
    };
    let max = Pos2::new(max_x, label_rect.min.y + r_start.max.y.max(r_start.min.y + 8.0));
    Some(Rect::from_min_max(min, max))
}

/// Stored metadata for a rendered comment widget on the current frame, keyed by
/// `egui_post_comment_id(tab_id, path)`.
#[derive(Clone)]
pub struct RenderedCommentInspection {
    pub rect: Rect,
    pub galley: Arc<egui::Galley>,
    pub spans: Arc<Vec<(Range<usize>, QuoteTarget)>>,
}

/// Renders a selectable `egui::Label::new(Arc::clone(&galley)).selectable(true)` comment with
/// cached `Galley` reuse, drag-selection preservation, wheel-scroll pass-through, and
/// left/right-click quote & URL hit-testing.
#[allow(clippy::too_many_arguments)]
pub fn render_selectable_rich_comment(
    ui: &mut Ui,
    comment_id: Option<Id>,
    cache: Option<&RefCell<HashMap<RichCommentCacheKey, CachedRichComment>>>,
    raw_or_clean: &str,
    is_already_clean: bool,
    you_posts: &HashMap<u64, String>,
    clear_epoch: u64,
    current_path: &[u64],
    base_font_size: f32,
    font_scale: f32,
    palette: &AppPalette,
    interactive_quotes: bool,
) -> Option<CommentSpanInteraction> {
    let avail_w = ui.available_width().max(40.0);
    let scale = font_scale.clamp(0.5, 3.0);
    let font_size = (base_font_size * scale).round().max(9.0);
    let wrap_width_px = avail_w.round().max(40.0) as u32;
    let font_size_tenths = (font_size * 10.0).round() as u32;
    let you_posts_sig = you_posts.keys().fold(you_posts.len() as u64, |acc, &no| {
        acc ^ no.wrapping_mul(0x9E37_79B9_7F4A_7C15)
    });
    let cache_key = RichCommentCacheKey {
        path: current_path.to_vec(),
        wrap_width_px,
        font_size_tenths,
        palette_sig: palette_comment_signature(palette),
        you_posts_sig,
        clear_epoch,
    };

    let build_fresh = || -> CachedRichComment {
        let base_clean = if is_already_clean {
            raw_or_clean.to_string()
        } else {
            clean_html_comment(raw_or_clean)
        };
        let annotated = if you_posts.is_empty() {
            base_clean
        } else {
            annotate_you_quotes(&base_clean, you_posts)
        };
        let (job, spans) = build_comment_layout_job(
            &annotated,
            wrap_width_px as f32,
            font_size,
            palette.text_primary,
            palette,
        );
        CachedRichComment {
            job: Arc::new(job),
            interactive_spans: Arc::new(spans),
        }
    };

    let cached = if let Some(cell) = cache {
        let maybe_hit = cell
            .try_borrow()
            .ok()
            .and_then(|map| map.get(&cache_key).cloned());
        if let Some(hit) = maybe_hit {
            hit
        } else {
            let built = build_fresh();
            if let Ok(mut map) = cell.try_borrow_mut() {
                const MAX_CACHED_RICH_COMMENTS_PER_TAB: usize = 512;
                if map.len() >= MAX_CACHED_RICH_COMMENTS_PER_TAB {
                    map.clear();
                }
                map.insert(cache_key, built.clone());
            }
            built
        }
    } else {
        build_fresh()
    };

    // Resolve `Arc<egui::Galley>` through `epaint`'s built-in per-viewport `GalleyCache` every
    // frame: $O(1)$ `IntMap` lookup on normal frames, and automatic re-layout with fresh UV rects
    // whenever `epaint::Fonts::begin_pass` clears or resizes `GlyphAtlas` (e.g. >80% atlas fill
    // after stepping through text scales, or `TextOptions` transfer-function / texture-size updates).
    let galley = ui.fonts_mut(|f| f.layout_job((*cached.job).clone()));

    // IMPORTANT: Do NOT chain `.sense(Sense::click())` onto `.selectable(true)`!
    // `.selectable(true)` already enables click+drag selection + clicked()/secondary_clicked()
    // without flashing paragraph hover color or stealing mouse-wheel scroll!
    let stable_id =
        comment_id.unwrap_or_else(|| Id::unique(("chan_egui_rich_comment", current_path)));
    let response = ui
        .push_id(stable_id, |ui| {
            ui.add(egui::Label::new(Arc::clone(&galley)).selectable(true))
        })
        .inner;

    if let Some(cid) = comment_id {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                cid,
                RenderedCommentInspection {
                    rect: response.rect,
                    galley: Arc::clone(&galley),
                    spans: Arc::clone(&cached.interactive_spans),
                },
            );
        });
    }

    if !interactive_quotes || cached.interactive_spans.is_empty() {
        return None;
    }

    if response.hovered()
        && let Some(hover_pos) = ui.input(|i| i.pointer.hover_pos())
        && hit_test_galley_span(
            &galley,
            response.rect,
            hover_pos,
            &cached.interactive_spans,
        )
        .is_some()
    {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let was_dragged = ui.input(|i| {
        i.pointer
            .press_origin()
            .zip(i.pointer.interact_pos())
            .is_some_and(|(orig, cur)| orig.distance(cur) > 5.0)
    });

    if response.clicked()
        && !was_dragged
        && let Some(pos) = response.interact_pointer_pos()
        && let Some(target) = hit_test_galley_span(
            &galley,
            response.rect,
            pos,
            &cached.interactive_spans,
        )
    {
        ui.ctx()
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .clear_selection();
        mark_card_pointer_consumed(ui.ctx());
        return Some(CommentSpanInteraction::QuoteLeftClick {
            path: current_path.to_vec(),
            target: target.clone(),
        });
    }

    if response.secondary_clicked()
        && let Some(pos) = response.interact_pointer_pos()
        && let Some(target) = hit_test_galley_span(
            &galley,
            response.rect,
            pos,
            &cached.interactive_spans,
        )
    {
        mark_card_pointer_consumed(ui.ctx());
        return Some(CommentSpanInteraction::QuoteRightClick {
            path: current_path.to_vec(),
            target: target.clone(),
        });
    }

    None
}
