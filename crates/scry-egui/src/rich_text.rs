//! Shared cached selectable `Arc<egui::Galley>` + `CharIndex` link hit-tester and
//! [`RichTextSpan<Link>`] renderer for `scry-egui` stream cards.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::{Arc, Mutex};

use egui::text::{CCursor, LayoutJob};
use egui::{Color32, CursorIcon, FontId, Id, PointerButton, Pos2, Rect, Stroke, TextFormat, Ui};
use scry_core::{RichTextSpan, RichTextStyle};

use crate::theme::{AppPalette, body_line_height, contrast_text_on_highlight};
use crate::universal_card::{
    mark_card_pointer_consumed, mark_middle_press_consumed, note_inner_response_consumption,
    was_middle_reserved_for_autoscroll,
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

/// Derives the secondary quote (`<pinktext`) color purely from [`AppPalette`] semantic tokens.
pub fn rich_pinktext_color(p: &AppPalette) -> Color32 {
    let rose = blend_color32(p.danger, p.accent, 58);
    blend_color32(rose, p.text_primary, 85)
}

/// Derives the inline/block code monospace text color purely from [`AppPalette`] semantic tokens.
pub fn rich_code_text_color(p: &AppPalette) -> Color32 {
    blend_color32(p.accent, p.text_secondary, 65)
}

/// Derives the inline quote-link (`>>12345`, `>>>/board/12345`) color via
/// [`scry_core::quote_link_color_rgba`], unpacking unmultiplied sRGBA bytes for exact parity
/// with `scry-iced`.
pub fn rich_quote_link_color(p: &AppPalette) -> Color32 {
    let [r, g, b, a] = scry_core::quote_link_color_rgba(
        p.accent.to_srgba_unmultiplied(),
        p.danger.to_srgba_unmultiplied(),
        p.text_primary.to_srgba_unmultiplied(),
    );
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Computes a deterministic `u64` signature of all [`AppPalette`] tokens used by [`build_rich_text_layout_job`].
pub fn palette_rich_text_signature(p: &AppPalette) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.text_primary.to_array().hash(&mut h);
    p.text_secondary.to_array().hash(&mut h);
    p.text_muted.to_array().hash(&mut h);
    p.bg_input.to_array().hash(&mut h);
    p.bg_card.to_array().hash(&mut h);
    p.bg_card_hover.to_array().hash(&mut h);
    p.border_color.to_array().hash(&mut h);
    p.accent.to_array().hash(&mut h);
    p.accent_green.to_array().hash(&mut h);
    p.accent_orange.to_array().hash(&mut h);
    p.danger.to_array().hash(&mut h);
    p.match_highlight.to_array().hash(&mut h);
    h.finish()
}

/// Cache key for a pre-tokenized [`LayoutJob`] + `CharIndex` interactive link table.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RichTextCacheKey<K> {
    pub item_key: K,
    pub wrap_width_px: u32,
    pub font_size_tenths: u32,
    pub palette_sig: u64,
    pub content_sig: u64,
}

/// Cached [`LayoutJob`] and Unicode scalar (`CharIndex`) interactive link table.
#[derive(Clone)]
pub struct CachedRichText<Link> {
    pub job: Arc<LayoutJob>,
    pub interactive_spans: Arc<Vec<(Range<usize>, Link)>>,
}

struct RichTextCacheInner<K, Link> {
    entries: HashMap<RichTextCacheKey<K>, CachedRichText<Link>>,
    max_entries: usize,
    cache_hits: u64,
    job_builds: u64,
}

/// Thread-safe, cheaply cloneable per-tab cache of tokenized [`LayoutJob`]s and `CharIndex` link
/// span tables.
///
/// Resolving each cached `LayoutJob` via `ui.fonts_mut(|f| f.layout_job((*cached.job).clone()))`
/// hits `epaint`'s built-in `GalleyCache` in $O(1)$ across scroll frames while automatically
/// refreshing glyph UV coordinates if `GlyphAtlas` resizes.
#[derive(Clone)]
pub struct RichTextCache<K, Link> {
    inner: Arc<Mutex<RichTextCacheInner<K, Link>>>,
}

impl<K, Link> Default for RichTextCache<K, Link> {
    fn default() -> Self {
        Self::with_capacity(512)
    }
}

impl<K, Link> RichTextCache<K, Link> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(max_entries: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(RichTextCacheInner {
                entries: HashMap::new(),
                max_entries: max_entries.max(16),
                cache_hits: 0,
                job_builds: 0,
            })),
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.entries.clear();
        }
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|g| g.entries.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn cache_hits(&self) -> u64 {
        self.inner.lock().map(|g| g.cache_hits).unwrap_or(0)
    }

    pub fn job_builds(&self) -> u64 {
        self.inner.lock().map(|g| g.job_builds).unwrap_or(0)
    }

    pub fn retain_items(&self, mut predicate: impl FnMut(&K) -> bool) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.entries.retain(|k, _| predicate(&k.item_key));
        }
    }
}

impl<K: Eq + Hash, Link: Clone> RichTextCache<K, Link> {
    pub fn get_or_build(
        &self,
        key: RichTextCacheKey<K>,
        build: impl FnOnce() -> CachedRichText<Link>,
    ) -> CachedRichText<Link> {
        if let Ok(mut guard) = self.inner.lock()
            && let Some(hit) = guard.entries.get(&key).cloned()
        {
            guard.cache_hits = guard.cache_hits.saturating_add(1);
            return hit;
        }
        let built = build();
        if let Ok(mut guard) = self.inner.lock() {
            guard.job_builds = guard.job_builds.saturating_add(1);
            if guard.entries.len() >= guard.max_entries {
                guard.entries.clear();
            }
            guard.entries.insert(key, built.clone());
        }
        built
    }
}

/// Stored metadata for a rendered rich-text widget on the current frame, keyed by an explicit
/// inspection [`Id`] in `egui::Context::data`.
#[derive(Clone)]
pub struct RenderedRichTextInspection<Link> {
    pub rect: Rect,
    pub galley: Arc<egui::Galley>,
    pub spans: Arc<Vec<(Range<usize>, Link)>>,
}

/// Click interaction dispatched from a selectable rich-text `Galley`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RichTextInteraction<Link> {
    PrimaryClick(Link),
    SecondaryClick(Link),
    MiddleClick(Link),
}

/// Builds a styled [`LayoutJob`] and Unicode scalar (`CharIndex`) interactive link table from
/// domain-neutral [`RichTextSpan<Link>`]s.
pub fn build_rich_text_layout_job<Link: Clone + PartialEq>(
    spans: &[RichTextSpan<Link>],
    wrap_width: f32,
    font_size: f32,
    default_text_color: Color32,
    palette: &AppPalette,
) -> (LayoutJob, Vec<(Range<usize>, Link)>) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width.max(40.0);

    let font_id = FontId::proportional(font_size.max(8.0));
    let mono_font_id = FontId::monospace((font_size * 0.92).round().max(8.0));
    let pink_col = rich_pinktext_color(palette);
    let code_col = rich_code_text_color(palette);
    let line_height = Some(body_line_height(font_size));

    let mut spans_by_char_range: Vec<(Range<usize>, Link)> = Vec::new();
    let mut char_cursor = 0usize;

    for span in spans {
        if span.text.is_empty() {
            continue;
        }
        let len_chars = span.text.chars().count();

        let (this_font, mut fg, mut bg) = match span.style {
            RichTextStyle::Plain => (
                font_id.clone(),
                if span.link.is_some() {
                    palette.accent
                } else {
                    default_text_color
                },
                Color32::TRANSPARENT,
            ),
            RichTextStyle::Muted => (font_id.clone(), palette.text_muted, Color32::TRANSPARENT),
            RichTextStyle::Accent => (font_id.clone(), palette.accent, Color32::TRANSPARENT),
            RichTextStyle::QuoteLink => {
                (font_id.clone(), rich_quote_link_color(palette), Color32::TRANSPARENT)
            }
            RichTextStyle::AccentOrange => {
                (font_id.clone(), palette.accent_orange, Color32::TRANSPARENT)
            }
            RichTextStyle::Quote => (font_id.clone(), palette.accent_green, Color32::TRANSPARENT),
            RichTextStyle::PinkQuote => (font_id.clone(), pink_col, Color32::TRANSPARENT),
            RichTextStyle::Danger => (font_id.clone(), palette.danger, Color32::TRANSPARENT),
            RichTextStyle::Callout => (font_id.clone(), palette.accent_orange, palette.bg_input),
            RichTextStyle::Spoiler { revealed: false } => {
                (font_id.clone(), palette.border_color, palette.border_color)
            }
            RichTextStyle::Spoiler { revealed: true } => {
                (font_id.clone(), palette.text_primary, palette.bg_card_hover)
            }
            RichTextStyle::InlineCode | RichTextStyle::BlockCode => {
                (mono_font_id.clone(), code_col, palette.bg_input)
            }
            RichTextStyle::MathInline => (font_id.clone(), default_text_color, Color32::TRANSPARENT),
            RichTextStyle::MathBlock { boxed } => (
                font_id.clone(),
                palette.text_primary,
                if boxed {
                    palette.bg_card_hover
                } else {
                    palette.bg_input
                },
            ),
        };

        let is_italic = matches!(span.style, RichTextStyle::MathInline);

        if span.highlight {
            bg = palette.match_highlight;
            fg = contrast_text_on_highlight(palette);
        }

        let underline = if span.underline {
            Stroke::new(if span.is_parent_ref { 1.5 } else { 1.0 }, fg)
        } else {
            Stroke::NONE
        };

        job.append(
            &span.text,
            0.0,
            TextFormat {
                font_id: this_font,
                line_height,
                color: fg,
                background: bg,
                italics: is_italic,
                underline,
                extra_letter_spacing: if span.is_parent_ref { 0.25 } else { 0.0 },
                ..Default::default()
            },
        );

        if let Some(ref link) = span.link {
            let new_end = char_cursor + len_chars;
            if let Some((prev_range, prev_link)) = spans_by_char_range.last_mut()
                && prev_range.end == char_cursor
                && prev_link == link
            {
                prev_range.end = new_end;
            } else {
                spans_by_char_range.push((char_cursor..new_end, link.clone()));
            }
        }

        char_cursor += len_chars;
    }

    (job, spans_by_char_range)
}

/// Hit-tests `pointer_pos` against `galley` inside `label_rect`, guarding against empty-space
/// clicks beyond the end of short lines.
pub fn hit_test_galley_span<'a, Link>(
    galley: &egui::Galley,
    label_rect: Rect,
    pointer_pos: Pos2,
    spans_by_char_range: &'a [(Range<usize>, Link)],
) -> Option<&'a Link> {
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
/// inside a rendered rich-text `Galley` (useful for deterministic headless UI click testing).
pub fn find_span_screen_rect<Link>(
    galley: &egui::Galley,
    label_rect: Rect,
    spans_by_char_range: &[(Range<usize>, Link)],
    predicate: impl Fn(&Link) -> bool,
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
    let max = Pos2::new(
        max_x,
        label_rect.min.y + r_start.max.y.max(r_start.min.y + 8.0),
    );
    Some(Rect::from_min_max(min, max))
}

/// Renders a cached selectable `Arc<egui::Galley>` with `CharIndex` link hit-testing,
/// `CursorIcon::PointingHand` hover feedback, drag-selection preservation, primary/secondary/middle
/// link click dispatch, and non-interactive `for_screenshot` mode.
/// Default pointer-movement deadzone (in logical points) tolerated during a click on selectable
/// rich text or enclosing clickable cards before drag-selection overrides the click.
pub const EGUI_RICH_CLICK_SLOP_PX: f32 = 9.0;

#[derive(Debug, Default, Clone, Copy)]
struct RichPressState {
    origin: Pos2,
    max_dist: f32,
    max_char_span: usize,
    shift_or_multi: bool,
}

/// Paints a subtle 1px border around `MathBlock { boxed: true }` sections (`\boxed{...}`)
/// so boxed equations have a visible frame in egui matching iced (both live and in screenshots).
fn paint_boxed_math_borders(
    ui: &Ui,
    galley: &egui::Galley,
    label_rect: Rect,
    palette: &AppPalette,
    spoiler_hovered: bool,
) {
    if spoiler_hovered {
        return;
    }
    let text = galley.text();
    for sec in &galley.job.sections {
        if sec.format.background != palette.bg_card_hover
            || sec.format.color != palette.text_primary
            || sec.byte_range.is_empty()
        {
            continue;
        }
        let start_b = sec.byte_range.start.0;
        let end_b = sec.byte_range.end.0;
        let Some(prefix) = text.get(..start_b) else {
            continue;
        };
        let Some(slice) = text.get(start_b..end_b) else {
            continue;
        };
        let start_char = prefix.chars().count();
        let len_chars = slice.chars().count();
        if len_chars == 0 {
            continue;
        }
        let end_char = start_char + len_chars;
        let r_start = galley.pos_from_cursor(egui::text::CCursor::new(start_char));
        let r_end = galley.pos_from_cursor(egui::text::CCursor::new(end_char.saturating_sub(1)));
        let rect = Rect::from_min_max(
            Pos2::new(
                label_rect.min.x + r_start.min.x.min(r_end.min.x),
                label_rect.min.y + r_start.min.y.min(r_end.min.y),
            ),
            Pos2::new(
                label_rect.min.x + r_start.max.x.max(r_end.max.x) + 6.0,
                label_rect.min.y + r_start.max.y.max(r_end.max.y),
            ),
        )
        .expand2(egui::vec2(2.0, 1.0));
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(3),
            egui::Stroke::new(1.0, palette.border_color),
            egui::StrokeKind::Inside,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show_selectable_rich_text<K, Link>(
    ui: &mut Ui,
    widget_id: Id,
    inspection_id: Option<Id>,
    cache: Option<&RichTextCache<K, Link>>,
    item_key: K,
    content_sig: u64,
    font_size: f32,
    palette: &AppPalette,
    interactive_links: bool,
    enable_middle_click: bool,
    for_screenshot: bool,
    build_spans: impl FnOnce(f32, f32) -> (LayoutJob, Vec<(Range<usize>, Link)>),
) -> Option<RichTextInteraction<Link>>
where
    K: Eq + Hash,
    Link: Clone + Send + Sync + 'static,
{
    show_selectable_rich_text_with_hover(
        ui,
        widget_id,
        inspection_id,
        cache,
        item_key,
        content_sig,
        font_size,
        palette,
        interactive_links,
        enable_middle_click,
        for_screenshot,
        build_spans,
    )
    .0
}

/// Same as [`show_selectable_rich_text`], but also returns `Option<(Link, Pos2)>` when the pointer
/// is currently hovering over an interactive link span (for `QuoteHoverPreview`).
#[allow(clippy::too_many_arguments)]
pub fn show_selectable_rich_text_with_hover<K, Link>(
    ui: &mut Ui,
    widget_id: Id,
    inspection_id: Option<Id>,
    cache: Option<&RichTextCache<K, Link>>,
    item_key: K,
    content_sig: u64,
    font_size: f32,
    palette: &AppPalette,
    interactive_links: bool,
    enable_middle_click: bool,
    for_screenshot: bool,
    build_spans: impl FnOnce(f32, f32) -> (LayoutJob, Vec<(Range<usize>, Link)>),
) -> (Option<RichTextInteraction<Link>>, Option<(Link, egui::Pos2)>)
where
    K: Eq + Hash,
    Link: Clone + Send + Sync + 'static,
{
    let avail_w = ui.available_width().max(40.0);
    let wrap_width_px = avail_w.round().max(40.0) as u32;
    let eff_font_size = font_size.max(8.0);
    let font_size_tenths = (eff_font_size * 10.0).round() as u32;
    let cache_key = RichTextCacheKey {
        item_key,
        wrap_width_px,
        font_size_tenths,
        palette_sig: palette_rich_text_signature(palette),
        content_sig,
    };

    let build_fresh = || {
        let (job, spans) = build_spans(wrap_width_px as f32, eff_font_size);
        CachedRichText {
            job: Arc::new(job),
            interactive_spans: Arc::new(spans),
        }
    };

    let cached = if let Some(rich_cache) = cache {
        rich_cache.get_or_build(cache_key, build_fresh)
    } else {
        build_fresh()
    };

    let has_hidden_spoiler = !for_screenshot
        && cached.job.sections.iter().any(|s| {
            s.format.background != Color32::TRANSPARENT && s.format.color == s.format.background
        });
    let prev_rect_id = widget_id.with("scry_spoiler_rect");
    let spoiler_hovered = has_hidden_spoiler
        && ui.ctx().pointer_hover_pos().is_some_and(|pos| {
            ui.ctx()
                .data(|d| d.get_temp::<Rect>(prev_rect_id))
                .is_some_and(|r| r.expand(2.0).contains(pos))
        });

    let effective_job = if spoiler_hovered {
        let mut revealed = (*cached.job).clone();
        for sec in &mut revealed.sections {
            if sec.format.background != Color32::TRANSPARENT
                && sec.format.color == sec.format.background
            {
                sec.format.color = palette.text_primary;
                sec.format.background = palette.bg_card_hover;
            }
        }
        revealed
    } else {
        (*cached.job).clone()
    };

    let galley = ui.fonts_mut(|f| f.layout_job(effective_job));

    if for_screenshot {
        let response = ui.add(egui::Label::new(Arc::clone(&galley)).selectable(false));
        paint_boxed_math_borders(ui, &galley, response.rect, palette, spoiler_hovered);
        if let Some(cid) = inspection_id {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    cid,
                    RenderedRichTextInspection {
                        rect: response.rect,
                        galley: Arc::clone(&galley),
                        spans: Arc::clone(&cached.interactive_spans),
                    },
                );
            });
        }
        return (None, None);
    }

    // Do NOT chain `.sense(Sense::click())` onto `.selectable(true)`: `.selectable(true)` already
    // enables click+drag selection + clicked()/secondary_clicked() without stealing wheel scroll.
    let response = ui
        .push_id(widget_id, |ui| {
            ui.add(egui::Label::new(Arc::clone(&galley)).selectable(true))
        })
        .inner;
    paint_boxed_math_borders(ui, &galley, response.rect, palette, spoiler_hovered);
    if has_hidden_spoiler {
        ui.ctx()
            .data_mut(|d| d.insert_temp(prev_rect_id, response.rect));
    }

    if let Some(cid) = inspection_id {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                cid,
                RenderedRichTextInspection {
                    rect: response.rect,
                    galley: Arc::clone(&galley),
                    spans: Arc::clone(&cached.interactive_spans),
                },
            );
        });
    }

    let slop_px = (eff_font_size * 0.6).clamp(8.0, 11.0);
    let press_state_id = response.id.with("scry_rich_press");
    let prev_press = ui
        .ctx()
        .data_mut(|d| d.get_temp::<RichPressState>(press_state_id));
    let (next_press, released_gesture) = ui.input(|i| {
        let mut st = prev_press;
        let mut released: Option<(RichPressState, Pos2)> = None;
        let is_multi_click = i.pointer.button_double_clicked(PointerButton::Primary)
            || i.pointer.button_triple_clicked(PointerButton::Primary);
        for ev in &i.events {
            match ev {
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers,
                } => {
                    if response.rect.contains(*pos) {
                        st = Some(RichPressState {
                            origin: *pos,
                            max_dist: 0.0,
                            max_char_span: 0,
                            shift_or_multi: modifiers.shift || is_multi_click,
                        });
                    } else {
                        st = None;
                    }
                }
                egui::Event::PointerMoved(p) => {
                    if let Some(ref mut cur_st) = st {
                        cur_st.max_dist = cur_st.max_dist.max(cur_st.origin.distance(*p));
                        let c0 = galley.cursor_from_pos(cur_st.origin - response.rect.min).index.0;
                        let c1 = galley.cursor_from_pos(*p - response.rect.min).index.0;
                        cur_st.max_char_span = cur_st.max_char_span.max(c0.abs_diff(c1));
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some(mut cur_st) = st.take() {
                        cur_st.max_dist = cur_st.max_dist.max(cur_st.origin.distance(*pos));
                        let c0 = galley.cursor_from_pos(cur_st.origin - response.rect.min).index.0;
                        let c1 = galley.cursor_from_pos(*pos - response.rect.min).index.0;
                        cur_st.max_char_span = cur_st.max_char_span.max(c0.abs_diff(c1));
                        released = Some((cur_st, *pos));
                    }
                }
                _ => {}
            }
        }
        if !i.pointer.primary_down() && released.is_none() {
            st = None;
        }
        (st, released)
    });
    ui.ctx().data_mut(|d| {
        if let Some(st) = next_press {
            d.insert_temp(press_state_id, st);
        } else {
            d.remove_temp::<RichPressState>(press_state_id);
        }
    });

    if let Some((st, rel_pos)) = released_gesture
        && !st.shift_or_multi
        && st.max_dist <= slop_px
        && st.max_char_span > 0
        && response.rect.expand(4.0).contains(rel_pos)
    {
        // Sub-slop click jitter crossed a character boundary without a genuine drag: clear the
        // accidental 1-character highlight immediately.
        ui.ctx()
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .clear_selection();
        ui.ctx().request_repaint();
    }

    if !interactive_links || cached.interactive_spans.is_empty() {
        return (None, None);
    }

    let hovered_link: Option<(Link, egui::Pos2)> = if response.hovered()
        && let Some(hover_pos) = ui.input(|i| i.pointer.hover_pos())
        && let Some(link) = hit_test_galley_span(
            &galley,
            response.rect,
            hover_pos,
            &cached.interactive_spans,
        )
    {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        Some((link.clone(), hover_pos))
    } else {
        None
    };

    let was_dragged = ui.input(|i| {
        i.pointer
            .press_origin()
            .zip(i.pointer.interact_pos())
            .is_some_and(|(orig, cur)| orig.distance(cur) > EGUI_RICH_CLICK_SLOP_PX)
    });

    // Reserve middle-press over an interactive link span when `enable_middle_click` is active so
    // enclosing MiddleClickAutoScroll yields on link middle-clicks while remaining active on prose.
    if enable_middle_click
        && !was_middle_reserved_for_autoscroll(ui.ctx())
        && let Some(ptr) = ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()))
        && hit_test_galley_span(&galley, response.rect, ptr, &cached.interactive_spans).is_some()
    {
        if ui.input(|i| {
            i.pointer.button_pressed(PointerButton::Middle)
                || i.pointer.button_down(PointerButton::Middle)
        }) {
            mark_middle_press_consumed(ui.ctx());
        }
        if !was_dragged
            && ui.input(|i| i.pointer.button_clicked(PointerButton::Middle))
            && let Some(target) =
                hit_test_galley_span(&galley, response.rect, ptr, &cached.interactive_spans)
        {
            mark_card_pointer_consumed(ui.ctx());
            mark_middle_press_consumed(ui.ctx());
            note_inner_response_consumption(ui.ctx(), &response);
            return (Some(RichTextInteraction::MiddleClick(target.clone())), None);
        }
    }

    let primary_link_target = if let Some((st, rel_pos)) = released_gesture {
        let within_click_tolerance =
            !st.shift_or_multi && (st.max_dist <= slop_px || st.max_char_span == 0);
        if within_click_tolerance && response.rect.expand(4.0).contains(rel_pos) {
            hit_test_galley_span(&galley, response.rect, rel_pos, &cached.interactive_spans)
                .or_else(|| {
                    (st.max_dist <= slop_px)
                        .then(|| {
                            hit_test_galley_span(
                                &galley,
                                response.rect,
                                st.origin,
                                &cached.interactive_spans,
                            )
                        })
                        .flatten()
                })
        } else {
            None
        }
    } else if response.clicked()
        && !was_dragged
        && let Some(pos) = response.interact_pointer_pos()
    {
        hit_test_galley_span(&galley, response.rect, pos, &cached.interactive_spans)
    } else {
        None
    };

    if let Some(target) = primary_link_target {
        ui.ctx()
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .clear_selection();
        ui.ctx().request_repaint();
        mark_card_pointer_consumed(ui.ctx());
        note_inner_response_consumption(ui.ctx(), &response);
        let mod_bg =
            enable_middle_click && ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
        return (
            Some(if mod_bg {
                RichTextInteraction::MiddleClick(target.clone())
            } else {
                RichTextInteraction::PrimaryClick(target.clone())
            }),
            None,
        );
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
        note_inner_response_consumption(ui.ctx(), &response);
        return (Some(RichTextInteraction::SecondaryClick(target.clone())), None);
    }

    (None, hovered_link)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;
    use scry_core::split_spans_with_match_ranges;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum TestLink {
        Mention(String),
        Hashtag(String),
        Url(String),
    }

    #[test]
    fn cached_rich_text_reuses_job_and_galley_and_preserves_drag_selection_vs_link_clicks() {
        let ctx = egui::Context::default();
        let cache: RichTextCache<u64, TestLink> = RichTextCache::new();
        let base_spans = vec![
            RichTextSpan::plain("Follow "),
            RichTextSpan::link("@rustlang", TestLink::Mention("rustlang".to_string())),
            RichTextSpan::plain(" on "),
            RichTextSpan::link("#rust", TestLink::Hashtag("rust".to_string())),
            RichTextSpan::plain(" via "),
            RichTextSpan::link(
                "https://www.rust-lang.org",
                TestLink::Url("https://www.rust-lang.org".to_string()),
            )
            .with_underline(true),
        ];
        let highlighted =
            split_spans_with_match_ranges(base_spans, std::slice::from_ref(&(7..16)));
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 320.0));
        let inspect_id = Id::unique("test_rich_inspect");

        let run_frame = |events: Vec<egui::Event>, for_screenshot: bool| {
            let mut interaction = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        interaction = show_selectable_rich_text(
                            ui,
                            Id::unique("rich_1"),
                            Some(inspect_id),
                            Some(&cache),
                            1u64,
                            42u64,
                            14.0,
                            &DARK_PALETTE,
                            true,
                            true,
                            for_screenshot,
                            |wrap_w, fs| {
                                build_rich_text_layout_job(
                                    &highlighted,
                                    wrap_w,
                                    fs,
                                    DARK_PALETTE.text_primary,
                                    &DARK_PALETTE,
                                )
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            (interaction, out.platform_output.cursor_icon)
        };

        // Frame 1: builds LayoutJob once
        let (act1, _) = run_frame(Vec::new(), false);
        assert!(act1.is_none());
        assert_eq!(cache.job_builds(), 1);
        assert_eq!(cache.cache_hits(), 0);

        let inspected1: RenderedRichTextInspection<TestLink> = ctx
            .data(|d| d.get_temp(inspect_id))
            .expect("inspection stored");
        assert_eq!(inspected1.spans.len(), 3);
        // Match highlight applied to @rustlang section
        assert!(
            inspected1
                .galley
                .job
                .sections
                .iter()
                .any(|s| s.format.background == DARK_PALETTE.match_highlight)
        );

        // Frame 2: hits cache without rebuilding LayoutJob and reuses Arc<Galley> pointer!
        let _ = run_frame(Vec::new(), false);
        assert_eq!(cache.job_builds(), 1);
        assert_eq!(cache.cache_hits(), 1);
        let inspected2: RenderedRichTextInspection<TestLink> = ctx
            .data(|d| d.get_temp(inspect_id))
            .expect("inspection 2");
        assert!(
            Arc::ptr_eq(&inspected1.galley, &inspected2.galley),
            "epaint GalleyCache must reuse identical Arc<Galley> across scroll frames"
        );

        let tag_rect = find_span_screen_rect(
            &inspected2.galley,
            inspected2.rect,
            &inspected2.spans,
            |l| *l == TestLink::Hashtag("rust".to_string()),
        )
        .expect("hashtag rect");
        let tag_center = tag_rect.center();

        // Hover over #rust -> PointingHand cursor
        let (_, hover_cursor) = run_frame(vec![egui::Event::PointerMoved(tag_center)], false);
        assert_eq!(hover_cursor, CursorIcon::PointingHand);

        // Drag selection across >5px starting on #rust -> must NOT fire link click!
        let _ = run_frame(
            vec![
                egui::Event::PointerMoved(tag_center),
                egui::Event::PointerButton {
                    pos: tag_center,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            false,
        );
        let drag_end = Pos2::new(tag_center.x + 28.0, tag_center.y);
        let (drag_act, _) = run_frame(
            vec![
                egui::Event::PointerMoved(drag_end),
                egui::Event::PointerButton {
                    pos: drag_end,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            false,
        );
        assert!(
            drag_act.is_none(),
            "Dragging across text must preserve selection instead of firing link click"
        );

        // Clean click on #rust -> fires PrimaryClick(Hashtag("rust"))
        let _ = run_frame(
            vec![
                egui::Event::PointerMoved(tag_center),
                egui::Event::PointerButton {
                    pos: tag_center,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            false,
        );
        let (click_act, _) = run_frame(
            vec![egui::Event::PointerButton {
                pos: tag_center,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        assert_eq!(
            click_act,
            Some(RichTextInteraction::PrimaryClick(TestLink::Hashtag(
                "rust".to_string()
            )))
        );

        // Jittered click (~7.0px drift — larger than egui's default 6.0px max_click_dist!) on #rust
        // -> must still fire PrimaryClick(Hashtag("rust")) and leave zero active text selection!
        let jitter_end = Pos2::new(tag_center.x + 7.0, tag_center.y + 1.0);
        let _ = run_frame(
            vec![
                egui::Event::PointerMoved(tag_center),
                egui::Event::PointerButton {
                    pos: tag_center,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            false,
        );
        let _ = run_frame(vec![egui::Event::PointerMoved(jitter_end)], false);
        let (jitter_click_act, _) = run_frame(
            vec![egui::Event::PointerButton {
                pos: jitter_end,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        assert_eq!(
            jitter_click_act,
            Some(RichTextInteraction::PrimaryClick(TestLink::Hashtag(
                "rust".to_string()
            ))),
            "Sub-slop (~7px) pointer drift during a click must still trigger the link"
        );
        assert!(
            !ctx.plugin::<egui::text_selection::LabelSelectionState>()
                .lock()
                .has_selection(),
            "Jittered link click must clear any transient 1-char highlight"
        );

        // Vertical drift (>9px within the same glyph so 0 characters are crossed) -> still clicks!
        let vert_origin = Pos2::new(tag_center.x, tag_rect.min.y + 1.0);
        let vert_end = Pos2::new(tag_center.x, (tag_rect.max.y - 1.0).max(vert_origin.y + 9.5));
        if inspected2.rect.expand(3.5).contains(vert_end) {
            let _ = run_frame(
                vec![
                    egui::Event::PointerMoved(vert_origin),
                    egui::Event::PointerButton {
                        pos: vert_origin,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                false,
            );
            let (vert_act, _) = run_frame(
                vec![
                    egui::Event::PointerMoved(vert_end),
                    egui::Event::PointerButton {
                        pos: vert_end,
                        button: PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                false,
            );
            assert_eq!(
                vert_act,
                Some(RichTextInteraction::PrimaryClick(TestLink::Hashtag(
                    "rust".to_string()
                ))),
                "Drift that crosses 0 character boundaries must still register as a click"
            );
        }

        // Screenshot mode: non-interactive (click produces None)
        let _ = run_frame(
            vec![
                egui::Event::PointerMoved(tag_center),
                egui::Event::PointerButton {
                    pos: tag_center,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            true,
        );
        let (shot_act, _) = run_frame(
            vec![egui::Event::PointerButton {
                pos: tag_center,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
        );
        assert!(shot_act.is_none());
    }

    #[test]
    fn quote_link_style_is_underlined_and_visually_distinct_from_url_and_you_on_dark_and_light() {
        use crate::theme::{DARK_PALETTE, LIGHT_PALETTE};

        for palette in [&DARK_PALETTE, &LIGHT_PALETTE] {
            let spans = vec![
                RichTextSpan::link(">>12345", "quote")
                    .with_style(RichTextStyle::QuoteLink)
                    .with_underline(true),
                RichTextSpan::plain(" "),
                RichTextSpan::link(">>99999 (You)", "you")
                    .with_style(RichTextStyle::AccentOrange)
                    .with_underline(true),
                RichTextSpan::plain(" "),
                RichTextSpan::link("https://example.org", "url")
                    .with_style(RichTextStyle::Accent)
                    .with_underline(true),
            ];
            let (job, _) = build_rich_text_layout_job(
                &spans,
                14.0,
                480.0,
                palette.text_primary,
                palette,
            );
            let quote_fmt = &job.sections[0].format;
            let you_fmt = &job.sections[2].format;
            let url_fmt = &job.sections[4].format;

            assert_eq!(quote_fmt.color, rich_quote_link_color(palette));
            assert_eq!(you_fmt.color, palette.accent_orange);
            assert_eq!(url_fmt.color, palette.accent);

            assert_ne!(quote_fmt.color, url_fmt.color);
            assert_ne!(quote_fmt.color, you_fmt.color);
            assert_ne!(url_fmt.color, you_fmt.color);

            assert_eq!(quote_fmt.underline, Stroke::new(1.0, quote_fmt.color));
            assert_eq!(you_fmt.underline, Stroke::new(1.0, you_fmt.color));
            assert_eq!(url_fmt.underline, Stroke::new(1.0, url_fmt.color));
        }
    }

    #[test]
    fn parent_quote_reference_renders_stronger_underline_without_bg_while_match_wins() {
        use crate::theme::{DARK_PALETTE, LIGHT_PALETTE};

        for palette in [&DARK_PALETTE, &LIGHT_PALETTE] {
            let spans = vec![
                RichTextSpan::link(">>100", "parent")
                    .with_style(RichTextStyle::QuoteLink)
                    .with_underline(true)
                    .with_parent_ref(true),
                RichTextSpan::plain(" "),
                RichTextSpan::link(">>200", "sibling")
                    .with_style(RichTextStyle::QuoteLink)
                    .with_underline(true),
                RichTextSpan::plain(" "),
                RichTextSpan::link(">>100", "matched_parent")
                    .with_style(RichTextStyle::QuoteLink)
                    .with_underline(true)
                    .with_parent_ref(true)
                    .with_highlight(true),
            ];
            let (job, _) = build_rich_text_layout_job(
                &spans,
                480.0,
                14.0,
                palette.text_primary,
                palette,
            );
            let parent_fmt = &job.sections[0].format;
            let sibling_fmt = &job.sections[2].format;
            let matched_fmt = &job.sections[4].format;

            assert_eq!(parent_fmt.background, Color32::TRANSPARENT);
            assert_eq!(parent_fmt.color, rich_quote_link_color(palette));
            assert_eq!(parent_fmt.underline, Stroke::new(1.5, parent_fmt.color));
            assert!(parent_fmt.extra_letter_spacing > 0.0);

            assert_eq!(sibling_fmt.background, Color32::TRANSPARENT);
            assert_eq!(sibling_fmt.underline, Stroke::new(1.0, sibling_fmt.color));

            assert_eq!(matched_fmt.background, palette.match_highlight);
        }
    }
}
