use std::ops::Range;
use std::sync::{Arc, OnceLock};

use scry_iced::theme::AppPalette;
use scry_iced::{
    BodyClickedToken, BodyHighlight, BodyLineHighlighter, SelectableBodyEvent, SelectableBodyStyle,
    ViewEvent, build_iced_rich_text_spans, build_selectable_body, render_rich_text_spans,
};
use iced::Widget;
use iced::widget::{Space, column, container, mouse_area, row, text};
use iced::{Element, Length};

use crate::gui::components::{PostStreamMessage, ViewContext};
use crate::gui::iced_view::{ChanIcedEvent, ChanViewMessage, post_stream_event};
pub use crate::model::api::post::{
    CommentSpan, CommentToken, QuoteTarget, RichCommentSpan, RichCommentStyle,
    build_comment_rich_spans, build_comment_rich_spans_with_matcher,
    build_comment_rich_spans_with_math, contains_math_or_eqn_tag, contains_rich_inline_markup,
    parse_quote_target, tokenize_comment_line, tokenize_comment_spans, tokenize_rich_comment_line,
    tokenize_rich_comment_line_stripped, tokenize_rich_line,
};

/// Derives the `<pinktext` color from semantic [`AppPalette`] tokens (`danger`, `accent`, `text_primary`).
pub fn iced_pinktext_color(palette: &AppPalette) -> iced::Color {
    scry_iced::format_body_highlight(BodyHighlight::Pinktext, palette)
        .color
        .unwrap_or(palette.danger)
}

/// Derives the `[code]` monospace color from semantic [`AppPalette`] tokens (`accent`, `text_secondary`).
pub fn iced_code_text_color(palette: &AppPalette) -> iced::Color {
    scry_iced::format_body_highlight(BodyHighlight::Code, palette)
        .color
        .unwrap_or(palette.accent)
}

/// Re-export scry's shared read-only selectable body key-binding filter.
pub use scry_iced::read_only_body_key_binding as read_only_comment_key_binding;

/// Re-export scry's shared collapsible container metrics helper (`(overflows, visible_height, total_height)`).
pub use scry_iced::compute_collapsible_metrics as compute_collapsible_comment_metrics;

/// Imageboard [`BodyLineHighlighter`] plugging `ChanPlugin`'s local/cross-thread `>>quote`,
/// HTTP/HTTPS URL, `>greentext`, and `8chan.moe` rich comment rules (`<pinktext`, `==redtext==`,
/// `[spoiler]`/`**spoiler**`, `[code]`, `/roll`) into scry's shared selectable body widget
/// using typed [`QuoteTarget`] tokens.
#[derive(Debug, Default, Clone, Copy)]
pub struct ChanLineHighlighter;

fn interactive_token_highlight(token: &CommentToken) -> Option<BodyHighlight> {
    match token {
        CommentToken::Quote { text, .. } => Some(if crate::model::api::is_you_quote_text(text) {
            BodyHighlight::AccentOrange
        } else {
            BodyHighlight::QuoteLink
        }),
        CommentToken::Url { .. } => Some(BodyHighlight::Accent),
        CommentToken::Text(_) => None,
    }
}

impl BodyLineHighlighter<QuoteTarget> for ChanLineHighlighter {
    fn highlight_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)> {
        let mut ranges: Vec<(Range<usize>, BodyHighlight)> = Vec::new();

        for s in tokenize_rich_line(line) {
            let highlight = interactive_token_highlight(&s.token).or(match s.style {
                RichCommentStyle::Normal => None,
                RichCommentStyle::Greentext => Some(BodyHighlight::AccentGreen),
                RichCommentStyle::Pinktext => Some(BodyHighlight::Pinktext),
                RichCommentStyle::Redtext => Some(BodyHighlight::Danger),
                RichCommentStyle::Spoiler => Some(BodyHighlight::Muted),
                RichCommentStyle::Code => Some(BodyHighlight::Code),
                RichCommentStyle::DiceRoll => Some(BodyHighlight::AccentOrange),
            });
            if let Some(kind) = highlight
                && !s.range.is_empty()
            {
                if let Some((prev_range, prev_kind)) = ranges.last_mut()
                    && *prev_kind == kind
                    && prev_range.end == s.range.start
                {
                    prev_range.end = s.range.end;
                } else {
                    ranges.push((s.range, kind));
                }
            }
        }

        ranges
    }

    fn underline_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)> {
        tokenize_rich_line(line)
            .into_iter()
            .filter_map(|s| {
                (!s.range.is_empty())
                    .then(|| interactive_token_highlight(&s.token).map(|hl| (s.range, hl)))
                    .flatten()
            })
            .collect()
    }

    fn clickable_ranges(&self, line: &str) -> Vec<Range<usize>> {
        self.underline_line(line)
            .into_iter()
            .map(|(r, _)| r)
            .collect()
    }

    fn hover_preview_ranges(&self, line: &str) -> Vec<(Range<usize>, String)> {
        tokenize_rich_line(line)
            .into_iter()
            .filter_map(|s| {
                if s.range.is_empty() {
                    return None;
                }
                match &s.token {
                    CommentToken::Quote { target, .. } => {
                        crate::core::quote_hover::chan_quote_hover_key(target)
                            .map(|key| (s.range, key))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    fn token_at_col(&self, line: &str, char_col: usize) -> Option<BodyClickedToken<QuoteTarget>> {
        match crate::model::api::quote_target_at_col(line, char_col)? {
            QuoteTarget::Url(url) => Some(BodyClickedToken::Url(url)),
            other => Some(BodyClickedToken::Custom(other)),
        }
    }
}

/// Returns the shared zero-allocation [`ChanLineHighlighter`] instance.
pub fn chan_body_highlighter() -> Arc<dyn BodyLineHighlighter<QuoteTarget>> {
    static CHAN_HL: OnceLock<Arc<dyn BodyLineHighlighter<QuoteTarget>>> = OnceLock::new();
    Arc::clone(CHAN_HL.get_or_init(|| Arc::new(ChanLineHighlighter)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuoteAction {
    LeftClicked {
        path: Vec<u64>,
        target: QuoteTarget,
    },
    RightClicked {
        path: Vec<u64>,
        target: QuoteTarget,
    },
}

/// Bundled parameters for rendering a `ChanPlugin` post comment with optional `(You)` annotations,
/// math tags, interleaved `LinkEmbed`s, and `for_screenshot` chrome suppression.
#[derive(Clone, Copy)]
pub struct ChanCommentRenderParams<'a> {
    pub raw_com: &'a str,
    pub current_path: &'a [u64],
    pub post_no: u64,
    pub base_font_size: f32,
    pub you_posts: &'a std::collections::HashMap<u64, String>,
    pub op_no: Option<u64>,
    pub enable_math_tags: bool,
    pub for_screenshot: bool,
}

/// Renders a selectable comment widget backed by scry's [`build_selectable_body`] and
/// [`scry_iced::HydratedBodyPool`], with `>>quote` / `>greentext` / URL highlighting,
/// single-click quote/URL activation, and right-click quote jumping, falling back to interactive
/// clickable text when the buffer lies outside the hydrated window.
pub fn render_selectable_comment<'a>(
    ctx: ViewContext<'a, '_>,
    board_code: &str,
    raw_com: &str,
    current_path: &[u64],
    post_no: u64,
    base_font_size: f32,
) -> Element<'a, ChanIcedEvent> {
    let op_no = ctx.tab_state.thread_data().and_then(|t| t.op()).map(|op| op.no);
    render_selectable_comment_with_params(
        ctx,
        ChanCommentRenderParams {
            raw_com,
            current_path,
            post_no,
            base_font_size,
            you_posts: ctx.tab_state.you_posts(),
            op_no,
            enable_math_tags: ctx.board_has_math_tags(board_code),
            for_screenshot: false,
        },
    )
}

pub fn render_selectable_comment_with_params<'a>(
    ctx: ViewContext<'a, '_>,
    params: ChanCommentRenderParams<'_>,
) -> Element<'a, ChanIcedEvent> {
    let ChanCommentRenderParams {
        raw_com,
        current_path,
        post_no,
        base_font_size,
        you_posts,
        op_no,
        enable_math_tags,
        for_screenshot: _,
    } = params;
    let index = ctx.tab_state.stream_index();
    let resolve_clean = || {
        index
            .clean_comments
            .get(&post_no)
            .cloned()
            .unwrap_or_else(|| crate::model::api::clean_html_comment(raw_com))
    };
    let resolve_annotated = || {
        let clean = resolve_clean();
        crate::model::api::annotate_quote_references(&clean, you_posts, op_no)
    };

    let effective_embed_mode = ctx
        .tab_state
        .effective_link_embed_mode()
        .effective_for_privacy(ctx.is_private);
    if effective_embed_mode != scry_core::LinkEmbedMode::Off {
        let clean = resolve_clean();
        if !scry_core::extract_embed_keys_from_text(&clean).is_empty() {
            return render_interleaved_comment_blocks(ctx, &clean, params);
        }
    }

    if ctx.hint_mode.is_some_and(|h| h.active) {
        let annotated = resolve_annotated();
        let matcher = ctx.tab_state.active_highlight_matcher().map(|(_, m)| m);
        let s_body = scry_core::scaled_font_pt(base_font_size, ctx.font_scale);
        let path_key = crate::core::plugin::chan_hint_path_key(current_path);
        let mut span_idx = 0usize;
        let mut raw_spans =
            build_comment_rich_spans_with_matcher(&annotated, matcher, enable_math_tags);
        crate::core::quote_hover::chan_mark_parent_ref_spans(&mut raw_spans, current_path);
        let spans = scry_core::inject_hint_badges_in_spans(
            raw_spans,
            ctx.hint_mode,
            |_| {
                let id = format!("chan:span:{path_key}:{span_idx}");
                span_idx += 1;
                Some(id)
            },
        );
        let path_vec = current_path.to_vec();
        return render_rich_text_spans(
            &spans,
            s_body,
            ctx.palette.text_primary,
            ctx.palette,
            true,
            false,
            move |target| {
                post_stream_event(PostStreamMessage::QuoteLeftClicked {
                    path: path_vec.clone(),
                    target,
                })
            },
        );
    }

    let attach_hover_keys = |spans: Vec<scry_core::RichTextSpan<QuoteTarget>>| {
        spans
            .into_iter()
            .map(|mut sp| {
                if let Some(ref target) = sp.link {
                    sp.hover_preview_key = crate::core::quote_hover::chan_quote_hover_key(target);
                }
                sp
            })
            .collect::<Vec<_>>()
    };

    if let Some((_, matcher)) = ctx.tab_state.active_highlight_matcher() {
        let annotated = resolve_annotated();
        let mut spans = attach_hover_keys(build_comment_rich_spans_with_matcher(
            &annotated,
            Some(matcher),
            enable_math_tags,
        ));
        if ctx.tab_state.is_post_spoiler_revealed(post_no) {
            scry_core::RichTextSpan::reveal_spoilers_in_spans(&mut spans);
        }
        crate::core::quote_hover::chan_mark_parent_ref_spans(&mut spans, current_path);
        if spans.iter().any(|s| s.highlight) {
            let s_body = scry_core::scaled_font_pt(base_font_size, ctx.font_scale);
            let path_vec = current_path.to_vec();
            return scry_iced::render_rich_text_spans_with_hover(
                &spans,
                s_body,
                ctx.palette.text_primary,
                ctx.palette,
                true,
                false,
                ctx.hover_channel.cloned(),
                move |target| {
                    post_stream_event(PostStreamMessage::QuoteLeftClicked {
                        path: path_vec.clone(),
                        target,
                    })
                },
            );
        }
    }

    // Comments with rich inline markup (`[spoiler]`/`<s>`/`**spoiler**`, `[code]`/`<pre>`,
    // `==redtext==`/`redText`, or board-enabled `[math]`/`[eqn]`) route through
    // `render_rich_text_spans` so wrapper delimiters are stripped, spoilers reveal on hover,
    // code blocks render in monospace, and math renders formatted.
    let maybe_rich = contains_rich_inline_markup(raw_com)
        || (enable_math_tags && contains_math_or_eqn_tag(raw_com))
        || current_path.len() >= 2;
    if maybe_rich {
        let annotated = resolve_annotated();
        let mut spans = attach_hover_keys(build_comment_rich_spans_with_math(
            &annotated,
            &[],
            enable_math_tags,
        ));
        if ctx.tab_state.is_post_spoiler_revealed(post_no) {
            scry_core::RichTextSpan::reveal_spoilers_in_spans(&mut spans);
        }
        let has_parent_ref =
            crate::core::quote_hover::chan_mark_parent_ref_spans(&mut spans, current_path);
        let rendered_changed = spans.iter().map(|s| s.text.len()).sum::<usize>() != annotated.len();
        if has_parent_ref
            || rendered_changed
            || spans.iter().any(|s| {
                matches!(
                    s.style,
                    scry_core::RichTextStyle::Spoiler { .. }
                        | scry_core::RichTextStyle::InlineCode
                        | scry_core::RichTextStyle::BlockCode
                        | scry_core::RichTextStyle::Danger
                        | scry_core::RichTextStyle::MathInline
                        | scry_core::RichTextStyle::MathBlock { .. }
                )
            })
        {
            let s_body = scry_core::scaled_font_pt(base_font_size, ctx.font_scale);
            let path_vec = current_path.to_vec();
            return scry_iced::render_rich_text_spans_with_hover(
                &spans,
                s_body,
                ctx.palette.text_primary,
                ctx.palette,
                true,
                false,
                ctx.hover_channel.cloned(),
                move |target| {
                    post_stream_event(PostStreamMessage::QuoteLeftClicked {
                        path: path_vec.clone(),
                        target,
                    })
                },
            );
        }
    }

    if let Some(entry) = ctx.view_cache.comment_contents.entry(current_path) {
        let path_vec = current_path.to_vec();
        scry_iced::build_selectable_body_with_hover(
            &entry.content,
            Some(entry.generation.get()),
            chan_body_highlighter(),
            SelectableBodyStyle::new(ctx.palette, ctx.font_scale, base_font_size),
            ctx.hover_channel.cloned(),
            move |event| {
                ViewEvent::View(ChanViewMessage::PostStreamCommentBodyEvent {
                    path: path_vec.clone(),
                    post_no,
                    chunk_idx: 0,
                    event,
                })
            },
        )
    } else {
        let index = ctx.tab_state.stream_index();
        let clean = index
            .clean_comments
            .get(&post_no)
            .cloned()
            .unwrap_or_else(|| crate::model::api::clean_html_comment(raw_com));
        let annotated = crate::model::api::annotate_quote_references(&clean, you_posts, op_no);
        render_cleaned_comment_with_clickable_quotes_hover(
            &annotated,
            current_path,
            ctx.font_scale * (base_font_size / 13.0),
            ctx.palette,
            ctx.hover_channel,
            |action| match action {
                QuoteAction::LeftClicked { path, target } => {
                    post_stream_event(PostStreamMessage::QuoteLeftClicked { path, target })
                }
                QuoteAction::RightClicked { path, target } => {
                    post_stream_event(PostStreamMessage::QuoteRightClickedAt { path, target })
                }
            },
        )
    }
}

fn render_interleaved_comment_blocks<'a>(
    ctx: ViewContext<'a, '_>,
    clean: &str,
    params: ChanCommentRenderParams<'_>,
) -> Element<'a, ChanIcedEvent> {
    let ChanCommentRenderParams {
        raw_com,
        current_path,
        post_no,
        base_font_size,
        you_posts,
        op_no,
        enable_math_tags,
        for_screenshot,
    } = params;
    let annotated = crate::model::api::annotate_quote_references(clean, you_posts, op_no);
    let s_body = scry_core::scaled_font_pt(base_font_size, ctx.font_scale);
    let path_key = crate::core::plugin::chan_hint_path_key(current_path);
    let hint_active = !for_screenshot && ctx.hint_mode.is_some_and(|h| h.active);
    let matcher = if for_screenshot {
        None
    } else {
        ctx.tab_state.active_highlight_matcher().map(|(_, m)| m)
    };

    let mut raw_spans =
        build_comment_rich_spans_with_matcher(&annotated, matcher, enable_math_tags);
    if ctx.tab_state.is_post_spoiler_revealed(post_no) {
        scry_core::RichTextSpan::reveal_spoilers_in_spans(&mut raw_spans);
    }
    crate::core::quote_hover::chan_mark_parent_ref_spans(&mut raw_spans, current_path);
    for sp in &mut raw_spans {
        if let Some(ref target) = sp.link {
            sp.hover_preview_key = crate::core::quote_hover::chan_quote_hover_key(target);
        }
    }

    let spans: Vec<scry_core::RichTextSpan<ChanIcedEvent>> = {
        let base_spans = if hint_active {
            let mut span_idx = 0usize;
            scry_core::inject_hint_badges_in_spans(raw_spans, ctx.hint_mode, |_| {
                let id = format!("chan:span:{path_key}:{span_idx}");
                span_idx += 1;
                Some(id)
            })
        } else {
            raw_spans
        };
        let path_vec = current_path.to_vec();
        base_spans
            .into_iter()
            .map(|sp| scry_core::RichTextSpan {
                text: sp.text,
                style: sp.style,
                link: sp.link.map(|target| {
                    post_stream_event(PostStreamMessage::QuoteLeftClicked {
                        path: path_vec.clone(),
                        target,
                    })
                }),
                underline: sp.underline,
                bold: sp.bold,
                highlight: sp.highlight,
                is_parent_ref: sp.is_parent_ref,
                hover_preview_key: sp.hover_preview_key,
            })
            .collect()
    };

    let blocks = scry_core::split_text_into_body_blocks(spans, |key, raw_url, embed_idx| {
        crate::core::link_embed::build_chan_link_embed_spec(
            ctx.tab_state,
            key,
            raw_url,
            post_no,
            &path_key,
            embed_idx,
            post_stream_event,
        )
    });

    let use_plain_pool = !for_screenshot
        && !hint_active
        && matcher.is_none()
        && !contains_rich_inline_markup(raw_com)
        && !(enable_math_tags && contains_math_or_eqn_tag(raw_com))
        && current_path.len() < 2;

    let embed_opts = scry_iced::LinkEmbedRenderOptions::new(ctx.palette, ctx.font_scale)
        .for_screenshot(for_screenshot)
        .with_hint_mode((!for_screenshot).then_some(ctx.hint_mode).flatten())
        .with_media_cache(Some(ctx.media))
        .with_private_bytes(Some(ctx.repo.private_bytes()));

    let mut col: iced::widget::Column<Element<'a, ChanIcedEvent>> =
        iced::widget::Column::new().spacing(scry_core::LINK_EMBED_VERTICAL_GAP_PX);
    let mut chunk_idx = 0usize;

    for block in blocks {
        match block {
            scry_core::BodyBlock::Text(chunk_spans) => {
                if use_plain_pool
                    && let Some(entry) = ctx
                        .view_cache
                        .comment_contents
                        .entry_chunk(current_path, chunk_idx)
                {
                    let path_vec = current_path.to_vec();
                    let ci = chunk_idx;
                    col = col.push(scry_iced::build_selectable_body_with_hover(
                        &entry.content,
                        Some(entry.generation.get()),
                        chan_body_highlighter(),
                        SelectableBodyStyle::new(ctx.palette, ctx.font_scale, base_font_size),
                        ctx.hover_channel.cloned(),
                        move |event| {
                            ViewEvent::View(ChanViewMessage::PostStreamCommentBodyEvent {
                                path: path_vec.clone(),
                                post_no,
                                chunk_idx: ci,
                                event,
                            })
                        },
                    ));
                } else {
                    col = col.push(scry_iced::render_rich_text_spans_with_hover(
                        &chunk_spans,
                        s_body,
                        ctx.palette.text_primary,
                        ctx.palette,
                        !for_screenshot,
                        false,
                        (!for_screenshot)
                            .then_some(ctx.hover_channel)
                            .flatten()
                            .cloned(),
                        |ev| ev,
                    ));
                }
                chunk_idx += 1;
            }
            scry_core::BodyBlock::LinkEmbed(spec) => {
                if let Some(el) = scry_iced::view_link_embed(&spec, &embed_opts) {
                    col = col.push(el);
                }
            }
        }
    }

    col.boxed()
}

fn render_static_rich_spans<'a, Message: 'a>(
    spans: Vec<scry_core::RichTextSpan<QuoteTarget>>,
    base_font_size: f32,
    font_scale: f32,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let s_body = scry_core::scaled_font_pt(base_font_size, font_scale);
    let iced_spans = build_iced_rich_text_spans::<std::convert::Infallible>(
        &spans
            .into_iter()
            .map(|sp| scry_core::RichTextSpan {
                text: sp.text,
                style: sp.style,
                link: None,
                underline: sp.underline,
                bold: sp.bold,
                highlight: sp.highlight,
                is_parent_ref: sp.is_parent_ref,
                hover_preview_key: None,
            })
            .collect::<Vec<_>>(),
        palette.text_primary,
        palette,
        false,
    );
    scry_iced::wrap_snapped_rich_text(
        iced_spans,
        s_body,
        palette.text_primary,
        iced::widget::text::Wrapping::WordOrGlyph,
        |w| w.on_link_click(iced::never).selectable(true).boxed(),
    )
}

/// Renders a selectable comment widget for static/preview contexts (e.g. Board Index and Local Archive)
/// using scry's [`build_selectable_body`] and [`ChanLineHighlighter`].
#[allow(clippy::too_many_arguments)]
pub fn render_selectable_comment_static<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    board_code: &str,
    raw_com: &str,
    current_path: &[u64],
    post_no: u64,
    op_no: Option<u64>,
    base_font_size: f32,
    on_event: impl Fn(Vec<u64>, u64, SelectableBodyEvent) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let enable_math_tags = ctx.board_has_math_tags(board_code);
    let resolve_annotated = || {
        let clean = crate::model::api::clean_html_comment(raw_com);
        crate::model::api::annotate_quote_references(&clean, ctx.tab_state.you_posts(), op_no)
    };
    if let Some((_, matcher)) = ctx.tab_state.active_highlight_matcher() {
        let annotated = resolve_annotated();
        let mut spans =
            build_comment_rich_spans_with_matcher(&annotated, Some(matcher), enable_math_tags);
        if ctx.tab_state.is_post_spoiler_revealed(post_no) {
            scry_core::RichTextSpan::reveal_spoilers_in_spans(&mut spans);
        }
        crate::core::quote_hover::chan_mark_parent_ref_spans(&mut spans, current_path);
        if spans.iter().any(|s| s.highlight) {
            return render_static_rich_spans(spans, base_font_size, ctx.font_scale, ctx.palette);
        }
    }

    if contains_rich_inline_markup(raw_com)
        || (enable_math_tags && contains_math_or_eqn_tag(raw_com))
        || current_path.len() >= 2
    {
        let annotated = resolve_annotated();
        let mut spans = build_comment_rich_spans_with_math(&annotated, &[], enable_math_tags);
        if ctx.tab_state.is_post_spoiler_revealed(post_no) {
            scry_core::RichTextSpan::reveal_spoilers_in_spans(&mut spans);
        }
        let has_parent_ref =
            crate::core::quote_hover::chan_mark_parent_ref_spans(&mut spans, current_path);
        let rendered_changed = spans.iter().map(|s| s.text.len()).sum::<usize>() != annotated.len();
        if has_parent_ref
            || rendered_changed
            || spans.iter().any(|s| {
                matches!(
                    s.style,
                    scry_core::RichTextStyle::Spoiler { .. }
                        | scry_core::RichTextStyle::InlineCode
                        | scry_core::RichTextStyle::BlockCode
                        | scry_core::RichTextStyle::Danger
                        | scry_core::RichTextStyle::MathInline
                        | scry_core::RichTextStyle::MathBlock { .. }
                )
            })
        {
            return render_static_rich_spans(spans, base_font_size, ctx.font_scale, ctx.palette);
        }
    }

    if let Some(entry) = ctx.view_cache.comment_contents.entry(current_path) {
        let path_vec = current_path.to_vec();
        build_selectable_body(
            &entry.content,
            Some(entry.generation.get()),
            chan_body_highlighter(),
            SelectableBodyStyle::new(ctx.palette, ctx.font_scale, base_font_size),
            move |event| on_event(path_vec.clone(), post_no, event),
        )
    } else {
        let annotated = resolve_annotated();
        let spans = build_comment_rich_spans_with_math(&annotated, &[], enable_math_tags);
        render_static_rich_spans(spans, base_font_size, ctx.font_scale, ctx.palette)
    }
}

/// Deterministic widget ID for an OP comment container in Board Index or Archive views.
pub fn op_comment_container_id(post_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("op_comment_{}", post_no))
}

/// Renders a selectable static OP comment wrapped in [`scry_iced::CollapsibleContainer`] so comments
/// exceeding `ctx.op_comment_max_height * scale` are clipped with overflow hidden by default and can
/// be expanded/collapsed via a toggle button or keyboard command.
#[allow(clippy::too_many_arguments)]
pub fn render_collapsible_op_comment<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    board_code: &str,
    raw_com: &str,
    current_path: &[u64],
    post_no: u64,
    is_expanded: bool,
    on_toggle_expand: Message,
    on_event: impl Fn(Vec<u64>, u64, SelectableBodyEvent) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let comment_el = render_selectable_comment_static(
        ctx,
        board_code,
        raw_com,
        current_path,
        post_no,
        Some(post_no),
        13.0,
        on_event,
    );

    let scale = if ctx.font_scale.is_finite() {
        ctx.font_scale.clamp(0.5, 3.0)
    } else {
        1.0
    };
    let max_height = if ctx.op_comment_max_height > 0.0 && ctx.op_comment_max_height.is_finite() {
        (ctx.op_comment_max_height * scale).round()
    } else {
        f32::INFINITY
    };

    let toggle_btn = scry_iced::collapsible_toggle_button(
        is_expanded,
        "▼ Show Full Post",
        "▲ Collapse Post",
        on_toggle_expand,
        ctx.palette,
        scale,
    );

    scry_iced::CollapsibleContainer::new(comment_el, toggle_btn, max_height, is_expanded)
        .id(op_comment_container_id(post_no))
        .into_element()
}

/// Renders HTML-decoded comment text with syntax coloring (greentext in green, `>>quote` links
/// in the palette-derived `QuoteLink` color with underlines, `(You)` quotes in orange with
/// underlines, URLs in `palette.accent` with underlines) and interactive mouse areas for quote
/// backlinks (left click to expand, right click to jump).
pub fn render_comment_with_clickable_quotes<'a, Message: 'a + Clone>(
    raw_com: &str,
    current_path: &[u64],
    font_scale: f32,
    palette: &AppPalette,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let clean = crate::model::api::clean_html_comment(raw_com);
    render_cleaned_comment_with_clickable_quotes(
        &clean,
        current_path,
        font_scale,
        palette,
        map_action,
    )
}

/// Renders already HTML-cleaned comment text with syntax coloring (`>greentext`, `<pinktext`,
/// `==redtext==`, `[spoiler]`/`**spoiler**`, `[code]` monospace, `/roll` dice rolls, and `>>quote`s)
/// and interactive mouse areas for quote backlinks (left click to expand, right click to jump).
pub fn render_cleaned_comment_with_clickable_quotes<'a, Message: 'a + Clone>(
    clean: &str,
    current_path: &[u64],
    font_scale: f32,
    palette: &AppPalette,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    render_cleaned_comment_with_clickable_quotes_hover(
        clean,
        current_path,
        font_scale,
        palette,
        None,
        map_action,
    )
}

pub fn render_cleaned_comment_with_clickable_quotes_hover<'a, Message: 'a + Clone>(
    clean: &str,
    current_path: &[u64],
    font_scale: f32,
    palette: &AppPalette,
    hover_channel: Option<&scry_iced::QuoteHoverChannel>,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let s_body = scry_core::scaled_font_pt(13.0, font_scale);
    let line_height_px = (s_body * 1.3).round();
    let mut com_column = column![].spacing(0);
    let mut in_multiline_code = false;

    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() && !in_multiline_code {
            com_column = com_column.push(Space::new().height(Length::Fixed(line_height_px)).boxed());
            continue;
        }

        let mut line_row = row![].spacing(0);

        let pink_col = iced_pinktext_color(palette);
        let code_col = iced_code_text_color(palette);

        for rspan in tokenize_rich_comment_line_stripped(line, &mut in_multiline_code) {
            match rspan.token {
                CommentToken::Text(t) => {
                    let seg_color = match rspan.style {
                        RichCommentStyle::Normal => palette.text_primary,
                        RichCommentStyle::Greentext => palette.accent_green,
                        RichCommentStyle::Pinktext => pink_col,
                        RichCommentStyle::Redtext => palette.danger,
                        RichCommentStyle::Spoiler => palette.text_muted,
                        RichCommentStyle::Code => code_col,
                        RichCommentStyle::DiceRoll => palette.accent_orange,
                    };
                    let mut txt = text(t.to_string())
                        .size(s_body)
                        .color(seg_color)
                        .selectable(true);
                    if rspan.style == RichCommentStyle::Code {
                        txt = txt.font(iced::Font::MONOSPACE);
                    }
                    line_row = line_row.push(txt.boxed());
                }
                CommentToken::Quote { text: t, target } => {
                    let quote_col = if crate::model::api::is_you_quote_text(t) {
                        palette.accent_orange
                    } else {
                        scry_iced::rich_quote_link_color(palette)
                    };
                    let hover_key = crate::core::quote_hover::chan_quote_hover_key(&target);
                    let quote_link = mouse_area(scry_iced::wrap_snapped_rich_text(
                        vec![
                            iced::widget::span(t.to_string())
                                .color(quote_col)
                                .underline(true),
                        ],
                        s_body,
                        quote_col,
                        iced::widget::text::Wrapping::Word,
                        |w| w.on_link_click(iced::never).selectable(true).boxed(),
                    ))
                    .on_press(map_action(QuoteAction::LeftClicked {
                        path: current_path.to_vec(),
                        target: target.clone(),
                    }))
                    .on_right_press(map_action(QuoteAction::RightClicked {
                        path: current_path.to_vec(),
                        target,
                    }))
                    .interaction(iced::mouse::Interaction::Pointer)
                    .boxed();

                    let quote_el = if let (Some(ch), Some(key)) = (hover_channel, hover_key) {
                        scry_iced::quote_hover_trigger(quote_link, key, ch.clone())
                    } else {
                        quote_link
                    };

                    line_row = line_row.push(quote_el);
                }
                CommentToken::Url { text: t, url } => {
                    let url_link = mouse_area(scry_iced::wrap_snapped_rich_text(
                        vec![
                            iced::widget::span(t.to_string())
                                .color(palette.accent)
                                .underline(true),
                        ],
                        s_body,
                        palette.accent,
                        iced::widget::text::Wrapping::Word,
                        |w| w.on_link_click(iced::never).selectable(true).boxed(),
                    ))
                    .on_press(map_action(QuoteAction::LeftClicked {
                        path: current_path.to_vec(),
                        target: QuoteTarget::Url(url),
                    }))
                    .interaction(iced::mouse::Interaction::Pointer);

                    line_row = line_row.push(url_link.boxed());
                }
            }
        }

        com_column = com_column.push(line_row.wrap().boxed());
    }

    com_column.boxed()
}

/// Builds syntax-highlighted [`iced::widget::text::Span`] fragments for a cleaned post comment,
/// coloring underlined quote tokens (`>>123456`, `>>>/board/thread`) in `rich_quote_link_color`,
/// `(You)` quotes in `palette.accent_orange`, underlined URLs in `palette.accent`,
/// `>greentext` in `palette.accent_green`, `<pinktext` in [`iced_pinktext_color`], `==redtext==` in
/// `palette.danger`, `[spoiler]`/`**spoiler**` in `palette.text_muted` on `palette.bg_input`,
/// `[code]` in [`iced::Font::MONOSPACE`], and `/roll` dice rolls in `palette.accent_orange`.
pub fn build_highlighted_comment_spans<'a, Link: Clone>(
    clean: &str,
    default_text_color: iced::Color,
    palette: &AppPalette,
) -> Vec<iced::widget::text::Span<'a, Link>> {
    build_highlighted_comment_spans_with_matches(clean, &[], default_text_color, palette)
}

/// Builds syntax-highlighted [`iced::widget::text::Span`] fragments with inline search-match
/// byte ranges overlaid via [`build_comment_rich_spans_with_math`] and [`build_iced_rich_text_spans`].
pub fn build_highlighted_comment_spans_with_matches<'a, Link: Clone>(
    clean: &str,
    match_ranges: &[Range<usize>],
    default_text_color: iced::Color,
    palette: &AppPalette,
) -> Vec<iced::widget::text::Span<'a, Link>> {
    build_highlighted_comment_spans_with_math(
        clean,
        match_ranges,
        default_text_color,
        palette,
        false,
    )
}

/// Like [`build_highlighted_comment_spans_with_matches`], with optional `math_tags` formatting.
pub fn build_highlighted_comment_spans_with_math<'a, Link: Clone>(
    clean: &str,
    match_ranges: &[Range<usize>],
    default_text_color: iced::Color,
    palette: &AppPalette,
    enable_math_tags: bool,
) -> Vec<iced::widget::text::Span<'a, Link>> {
    let rich_spans: Vec<scry_core::RichTextSpan<Link>> =
        build_comment_rich_spans_with_math(clean, match_ranges, enable_math_tags)
            .into_iter()
            .map(|sp| scry_core::RichTextSpan {
                text: sp.text,
                style: sp.style,
                link: None,
                underline: sp.underline,
                bold: sp.bold,
                highlight: sp.highlight,
                is_parent_ref: sp.is_parent_ref,
                hover_preview_key: None,
            })
            .collect();
    build_iced_rich_text_spans(&rich_spans, default_text_color, palette, false)
}

/// Renders formatted comment text without interactive quote click actions.
/// Useful for board index previews or static contexts where quote nesting is not supported.
pub fn render_comment_static<'a, Message: 'a>(
    raw_com: &str,
    font_scale: f32,
    palette: &AppPalette,
) -> Element<'a, Message> {
    render_comment_static_with_math(raw_com, font_scale, palette, false)
}

/// Like [`render_comment_static`], with optional `math_tags` (`[math]`/`[eqn]`) TeX formatting.
pub fn render_comment_static_with_math<'a, Message: 'a>(
    raw_com: &str,
    font_scale: f32,
    palette: &AppPalette,
    enable_math_tags: bool,
) -> Element<'a, Message> {
    let s_body = scry_core::scaled_font_pt(13.0, font_scale);
    let clean = crate::model::api::clean_html_comment(raw_com);
    if clean.is_empty() {
        return Space::new().boxed();
    }
    let spans = build_highlighted_comment_spans_with_math::<std::convert::Infallible>(
        &clean,
        &[],
        palette.text_primary,
        palette,
        enable_math_tags,
    );
    scry_iced::wrap_snapped_rich_text(
        spans,
        s_body,
        palette.text_primary,
        iced::widget::text::Wrapping::WordOrGlyph,
        |w| w.on_link_click(iced::never).selectable(true).boxed(),
    )
}

/// Renders reply backlinks row with clickable mouse areas.
pub fn render_reply_backlinks<'a, Message: 'a + Clone>(
    replies: Vec<u64>,
    current_path: &[u64],
    bg_color: iced::Color,
    text_size: f32,
    palette: &AppPalette,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Option<Element<'a, Message>> {
    render_reply_backlinks_with_you(
        replies,
        current_path,
        bg_color,
        text_size,
        palette,
        &std::collections::HashMap::new(),
        map_action,
    )
}

/// Renders reply backlinks row with clickable mouse areas, annotating replies from `(You)` posts.
pub fn render_reply_backlinks_with_you<'a, Message: 'a + Clone>(
    replies: Vec<u64>,
    current_path: &[u64],
    bg_color: iced::Color,
    text_size: f32,
    palette: &AppPalette,
    you_posts: &std::collections::HashMap<u64, String>,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Option<Element<'a, Message>> {
    render_reply_backlinks_with_hints(
        replies,
        current_path,
        bg_color,
        text_size,
        palette,
        you_posts,
        None,
        None,
        map_action,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_reply_backlinks_with_hints<'a, Message: 'a + Clone>(
    replies: Vec<u64>,
    current_path: &[u64],
    bg_color: iced::Color,
    text_size: f32,
    palette: &AppPalette,
    you_posts: &std::collections::HashMap<u64, String>,
    hint_mode: Option<&scry_core::HintModeState>,
    hover_channel: Option<&scry_iced::QuoteHoverChannel>,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Option<Element<'a, Message>> {
    if replies.is_empty() {
        return None;
    }

    let p = *palette;
    let path_key = hint_mode
        .filter(|h| h.active)
        .map(|_| crate::core::plugin::chan_hint_path_key(current_path));
    let mut r_row = row![text("Replies:").size(text_size).color(p.text_muted)]
        .spacing(6)
        .align_y(iced::Alignment::Center);

    let immediate_parent_no = crate::core::quote_hover::chan_immediate_parent_no(current_path);
    for reply_no in replies {
        if let Some(ref pk) = path_key
            && let Some(badge) =
                hint_mode.and_then(|hm| hm.badge_for(&format!("chan:backlink:{pk}:{reply_no}")))
        {
            r_row = r_row.push(scry_iced::hint_mode::view_hint_badge(badge, palette));
        }
        let is_you = you_posts.contains_key(&reply_no);
        let is_parent_ref = immediate_parent_no == Some(reply_no);
        let disp = crate::model::api::post::format_post_key_display(reply_no);
        let label = if is_you {
            format!(">>{} (You)", disp)
        } else {
            format!(">>{}", disp)
        };
        let fg = if is_you { p.accent_orange } else { p.accent };
        let border_col = if is_you {
            p.accent_orange
        } else {
            p.border_subtle
        };
        let mut lbl = text(label).size(text_size).color(fg);
        if is_parent_ref {
            lbl = lbl.font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            });
        }
        let path = current_path.to_vec();
        let reply_btn = mouse_area(
            container(lbl)
                .padding([1, 4])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(bg_color.into()),
                    border: iced::Border {
                        color: border_col,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                }),
        )
        .on_press(map_action(QuoteAction::LeftClicked {
            path: path.clone(),
            target: crate::model::api::post::QuoteTarget::Local(reply_no),
        }))
        .on_right_press(map_action(QuoteAction::RightClicked {
            path,
            target: crate::model::api::post::QuoteTarget::Local(reply_no),
        }))
        .interaction(iced::mouse::Interaction::Pointer)
        .boxed();

        let reply_el = if let Some(ch) = hover_channel {
            scry_iced::quote_hover_trigger(
                reply_btn,
                crate::core::quote_hover::chan_local_quote_hover_key(reply_no),
                ch.clone(),
            )
        } else {
            reply_btn
        };

        r_row = r_row.push(reply_el);
    }

    Some(r_row.wrap().vertical_spacing(4).boxed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_iced::{BodyHighlighterSettings, BodyTextParser, compute_body_highlighter_fingerprint};
    use iced::advanced::text::parser::Parser;
    use iced::widget::text_editor;

    #[test]
    fn test_tokenize_comment_line() {
        let tokens =
            tokenize_comment_line("Check out >>123456 and (>>789012)! Also https://example.com");
        assert_eq!(tokens.len(), 6);
        assert_eq!(tokens[0], CommentToken::Text("Check out "));
        assert_eq!(
            tokens[1],
            CommentToken::Quote {
                text: ">>123456",
                target: QuoteTarget::Local(123456),
            }
        );
        assert_eq!(tokens[2], CommentToken::Text(" and ("));
        assert_eq!(
            tokens[3],
            CommentToken::Quote {
                text: ">>789012",
                target: QuoteTarget::Local(789012),
            }
        );
        assert_eq!(tokens[4], CommentToken::Text(")! Also "));
        assert_eq!(
            tokens[5],
            CommentToken::Url {
                text: "https://example.com",
                url: "https://example.com".to_string(),
            }
        );
    }

    #[test]
    fn test_tokenize_cross_thread_quote() {
        let tokens = tokenize_comment_line("See >>>/g/110111460 for details.");
        assert_eq!(tokens.len(), 3);
        assert_eq!(tokens[0], CommentToken::Text("See "));
        assert_eq!(
            tokens[1],
            CommentToken::Quote {
                text: ">>>/g/110111460",
                target: QuoteTarget::CrossThread {
                    board_code: "g".to_string(),
                    thread_no: 110111460,
                    post_no: None,
                },
            }
        );
        assert_eq!(tokens[2], CommentToken::Text(" for details."));
    }

    #[test]
    fn test_chan_line_highlighter_on_body_text_parser_resets_current_line_and_colors_greentext_quotes()
    {
        let palette = AppPalette::default();
        let hl = chan_body_highlighter();

        let prev_content = text_editor::Content::with_text(
            &(0..15)
                .map(|i| format!("line {i}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let prev_settings = BodyHighlighterSettings {
            fingerprint: compute_body_highlighter_fingerprint(&prev_content, Some(1), &palette, 0),
            highlighter: Arc::clone(&hl),
        };
        let mut parser = <BodyTextParser<QuoteTarget> as Parser>::new(&prev_settings);

        for line in prev_content.lines() {
            let _ = parser.parse_line(&line.text).count();
        }
        assert_eq!(parser.current_line(), 15);

        let raw_110307168 = "<a href=\"#p110304960\" class=\"quotelink\">&gt;&gt;110304960</a><br><span class=\"quote\">&gt;We can move data and processes cleanly.</span><br>Show us in detail how you do a vendor migrations for databases, queues, identities, etc. spanning 50 teams and hundreds of microservices without downtime.<br><br><span class=\"quote\">&gt;Just write a script to move the Petabytes of S3 bro!</span><br><br><a href=\"#p110305199\" class=\"quotelink\">&gt;&gt;110305199</a><br>You still have vendor specific glue even with Terraform.<br><br>You seem experienced enough where I don&#039;t think you are simple, so why be obtuse?";
        let clean_110307168 = crate::model::api::clean_html_comment(raw_110307168);
        let next_content = text_editor::Content::with_text(&clean_110307168);
        let next_settings = BodyHighlighterSettings {
            fingerprint: compute_body_highlighter_fingerprint(&next_content, Some(2), &palette, 0),
            highlighter: Arc::clone(&hl),
        };

        assert!(prev_settings != next_settings);
        parser.update(&next_settings);
        assert_eq!(parser.current_line(), 0);

        let lines: Vec<String> = next_content.lines().map(|l| l.text.into_owned()).collect();
        assert_eq!(lines.len(), 10);
        assert_eq!(
            parser.parse_line(&lines[1]).collect::<Vec<_>>(),
            vec![(0..lines[1].len(), BodyHighlight::AccentGreen)]
        );
        assert_eq!(
            parser.parse_line(&lines[4]).collect::<Vec<_>>(),
            vec![(0..lines[4].len(), BodyHighlight::AccentGreen)]
        );

        let mixed = ">implying >>123456 is https://example.com real";
        assert_eq!(
            hl.highlight_line(mixed),
            vec![
                (0..10, BodyHighlight::AccentGreen),
                (10..18, BodyHighlight::QuoteLink),
                (18..22, BodyHighlight::AccentGreen),
                (22..41, BodyHighlight::Accent),
                (41..46, BodyHighlight::AccentGreen),
            ]
        );
    }

    #[test]
    fn test_eight_chan_moe_rich_comment_markup_in_iced_highlighter_and_spans() {
        let palette = AppPalette::default();
        let hl = chan_body_highlighter();

        let raw_lynx_markdown = concat!(
            "<span class=\"pinkText\">&lt;implying implications</span>\n",
            "<span class=\"greenText\">&gt;classic greentext</span>\n",
            "Urgent: <span class=\"redText\">red alert</span> and <span class=\"spoiler\">hidden plot</span>!\n",
            "Inline <span class=\"inlineCode\"><code>let x = 42;</code></span> and <span class=\"diceRoll\" title=\"2, 4\">2d6+1 = 7</span>\n",
            "<span class=\"blockCode\"><code><span class=\"hljs-keyword\">fn</span> main() {\n    println!(&quot;ok&quot;);\n}</code></span>\n",
            "Raw **star spoiler** + /roll{1d20} + <a class=\"quoteLink\" href=\"/tech/res/100.html#105\">&gt;&gt;105</a> + https://example.com/a**b?x==y"
        );

        let clean = crate::model::api::clean_html_comment(raw_lynx_markdown);
        let lines: Vec<&str> = clean.lines().collect();
        assert_eq!(lines[0], "<implying implications");
        assert_eq!(lines[1], ">classic greentext");
        assert_eq!(
            lines[2],
            "Urgent: ==red alert== and [spoiler]hidden plot[/spoiler]!"
        );
        assert_eq!(
            lines[3],
            "Inline [code]let x = 42;[/code] and 🎲 [2d6+1 = 7 (2, 4)]"
        );
        assert_eq!(lines[4], "[code]fn main() {[/code]");
        assert_eq!(lines[5], "[code]    println!(\"ok\");[/code]");
        assert_eq!(lines[6], "[code]}[/code]");

        // 1. <pinktext & >greentext
        assert_eq!(
            hl.highlight_line(lines[0]),
            vec![(0..lines[0].len(), BodyHighlight::Pinktext)]
        );
        assert_eq!(
            hl.highlight_line(lines[1]),
            vec![(0..lines[1].len(), BodyHighlight::AccentGreen)]
        );

        // 2. ==redtext== & [spoiler]...[/spoiler]
        let hl_l2 = hl.highlight_line(lines[2]);
        assert!(
            hl_l2.contains(&(8..21, BodyHighlight::Danger)),
            "Expected ==red alert== highlighted in BodyHighlight::Danger, got {hl_l2:?}"
        );
        assert!(
            hl_l2.contains(&(26..56, BodyHighlight::Muted)),
            "Expected [spoiler]hidden plot[/spoiler] highlighted in Muted, got {hl_l2:?}"
        );

        // 3. [code] & diceRoll
        let hl_l3 = hl.highlight_line(lines[3]);
        assert!(
            hl_l3.contains(&(7..31, BodyHighlight::Code)),
            "Expected [code]let x = 42;[/code] highlighted in BodyHighlight::Code, got {hl_l3:?}"
        );
        let dice_start = lines[3].find("🎲").unwrap();
        assert!(
            hl_l3.contains(&(dice_start..lines[3].len(), BodyHighlight::AccentOrange)),
            "Expected diceRoll highlighted in AccentOrange, got {hl_l3:?}"
        );

        // 4. Raw **spoiler**, /roll{1d20}, >>105 quote, and URL containing `**` and `==` without false-positive splits!
        let last_line = lines[7];
        let hl_last = hl.highlight_line(last_line);
        let star_start = last_line.find("**star spoiler**").unwrap();
        let roll_start = last_line.find("/roll{1d20}").unwrap();
        let quote_start = last_line.find(">>105").unwrap();
        let url_start = last_line.find("https://").unwrap();
        assert!(hl_last.contains(&(star_start..(star_start + 16), BodyHighlight::Muted)));
        assert!(hl_last.contains(&(roll_start..(roll_start + 11), BodyHighlight::AccentOrange)));
        assert!(hl_last.contains(&(quote_start..(quote_start + 5), BodyHighlight::QuoteLink)));
        assert!(hl_last.contains(&(url_start..last_line.len(), BodyHighlight::Accent)));

        // Verify quote and URL hit-testing remain intact on the mixed rich line
        let quote_char_col = last_line[..quote_start].chars().count() + 2;
        assert_eq!(
            hl.token_at_col(last_line, quote_char_col),
            Some(BodyClickedToken::Custom(QuoteTarget::Local(105)))
        );
        let url_char_col = last_line[..url_start].chars().count() + 10;
        assert_eq!(
            hl.token_at_col(last_line, url_char_col),
            Some(BodyClickedToken::Url(
                "https://example.com/a**b?x==y".to_string()
            ))
        );

        // Verify static Iced spans apply MONOSPACE font on [code] segments
        let spans =
            build_highlighted_comment_spans::<std::convert::Infallible>(&clean, palette.text_primary, &palette);
        assert!(
            spans
                .iter()
                .any(|sp| sp.text.contains("let x = 42;") && sp.font == Some(iced::Font::MONOSPACE)),
            "Static Iced rich_text spans must render [code] in Font::MONOSPACE"
        );
    }

    #[test]
    fn iced_math_spans_render_inline_italic_and_boxed_block_on_math_enabled_boards() {
        let palette = AppPalette::default();
        let clean = "Let [math]x \\in \\mathbb{N}[/math] so [eqn]\\boxed{\\mathfrak{N}_{\\Omega} = B(M, M).}[/eqn]";

        let math_spans = build_highlighted_comment_spans_with_math::<std::convert::Infallible>(
            clean,
            &[],
            palette.text_primary,
            &palette,
            true,
        );
        assert!(
            math_spans.iter().any(|sp| {
                sp.text.contains("∈")
                    && sp.text.contains("ℕ")
                    && sp.font.is_some_and(|f| f.style == iced::font::Style::Italic)
            }),
            "MathInline span must render with italic style in Iced"
        );
        assert!(
            math_spans.iter().any(|sp| {
                sp.text.contains("𝔑")
                    && sp.highlight.is_some_and(|h| h.border.width > 0.0)
            }),
            "Boxed MathBlock span must render with background and visible border in Iced"
        );

        let literal_spans = build_highlighted_comment_spans_with_math::<std::convert::Infallible>(
            clean,
            &[],
            palette.text_primary,
            &palette,
            false,
        );
        let literal_text: String = literal_spans.iter().map(|s| s.text.as_ref()).collect();
        assert!(literal_text.contains("[math]x \\in \\mathbb{N}[/math]"));
    }

    #[test]
    fn chan_quote_you_and_url_styling_has_full_iced_and_egui_parity() {
        let line = ">>12345 >>99999 (You) >>>/g/777 https://example.org /roll{1d20}";
        let hl = chan_body_highlighter();
        let highlights = hl.highlight_line(line);
        let underlines = hl.underline_line(line);
        let clickables = hl.clickable_ranges(line);

        let q1 = line.find(">>12345").unwrap()..(line.find(">>12345").unwrap() + 7);
        let q_you = line.find(">>99999 (You)").unwrap()..(line.find(">>99999 (You)").unwrap() + 13);
        let q_cross = line.find(">>>/g/777").unwrap()..(line.find(">>>/g/777").unwrap() + 9);
        let url_r =
            line.find("https://example.org").unwrap()..(line.find("https://example.org").unwrap() + 19);
        let roll_r = line.find("/roll{1d20}").unwrap()..(line.find("/roll{1d20}").unwrap() + 11);

        assert!(highlights.contains(&(q1.clone(), BodyHighlight::QuoteLink)));
        assert!(highlights.contains(&(q_you.clone(), BodyHighlight::AccentOrange)));
        assert!(highlights.contains(&(q_cross.clone(), BodyHighlight::QuoteLink)));
        assert!(highlights.contains(&(url_r.clone(), BodyHighlight::Accent)));
        assert!(highlights.contains(&(roll_r.clone(), BodyHighlight::AccentOrange)));

        // Quotes, (You) quotes, and URLs are underlined; /roll dice callouts are NOT underlined.
        assert_eq!(
            underlines,
            vec![
                (q1.clone(), BodyHighlight::QuoteLink),
                (q_you.clone(), BodyHighlight::AccentOrange),
                (q_cross.clone(), BodyHighlight::QuoteLink),
                (url_r.clone(), BodyHighlight::Accent),
            ]
        );
        assert_eq!(clickables, vec![q1, q_you, q_cross, url_r]);

        // Rich spans (shared with egui + iced rich_text) match the exact same styles and underlines.
        let spans = build_comment_rich_spans(line, &[]);
        assert!(spans.iter().any(|s| {
            s.text == ">>12345" && s.style == scry_core::RichTextStyle::QuoteLink && s.underline
        }));
        assert!(spans.iter().any(|s| {
            s.text == ">>99999 (You)"
                && s.style == scry_core::RichTextStyle::AccentOrange
                && s.underline
        }));
        assert!(spans.iter().any(|s| {
            s.text == ">>>/g/777" && s.style == scry_core::RichTextStyle::QuoteLink && s.underline
        }));
        assert!(spans.iter().any(|s| {
            s.text == "https://example.org"
                && s.style == scry_core::RichTextStyle::Accent
                && s.underline
        }));
        assert!(spans.iter().any(|s| {
            s.text == "/roll{1d20}"
                && s.style == scry_core::RichTextStyle::Callout
                && !s.underline
        }));
    }
}
