use std::ops::Range;
use std::sync::{Arc, OnceLock};

use bough_iced::theme::AppPalette;
use bough_iced::{
    BodyClickedToken, BodyHighlight, BodyLineHighlighter, SelectableBodyEvent,
    build_selectable_body,
};
use iced::Widget;
use iced::widget::{Space, column, container, mouse_area, rich_text, row, span, text};
use iced::{Element, Length};

use crate::gui::components::{PostStreamMessage, ViewContext};
pub use crate::model::api::post::{
    CommentSpan, CommentToken, QuoteTarget, parse_quote_target, tokenize_comment_line,
    tokenize_comment_spans,
};

/// Re-export Bough's shared read-only selectable body key-binding filter.
pub use bough_iced::read_only_body_key_binding as read_only_comment_key_binding;

/// Re-export Bough's shared collapsible container metrics helper (`(overflows, visible_height, total_height)`).
pub use bough_iced::compute_collapsible_metrics as compute_collapsible_comment_metrics;

const QUOTE_LOCAL_KIND: &str = "chan_quote_local";
const QUOTE_BOARD_KIND: &str = "chan_quote_board";
const QUOTE_THREAD_KIND: &str = "chan_quote_thread";

/// Converts an imageboard [`QuoteTarget`] into a domain-neutral [`BodyClickedToken`].
pub fn chan_quote_target_to_token(target: QuoteTarget) -> BodyClickedToken {
    match target {
        QuoteTarget::Url(url) => BodyClickedToken::Url(url),
        QuoteTarget::Local(post_no) => BodyClickedToken::Custom {
            kind: QUOTE_LOCAL_KIND.to_string(),
            value: post_no.to_string(),
        },
        QuoteTarget::CrossBoard(board) => BodyClickedToken::Custom {
            kind: QUOTE_BOARD_KIND.to_string(),
            value: board,
        },
        QuoteTarget::CrossThread {
            board_code,
            thread_no,
            post_no,
        } => {
            let value = match post_no {
                Some(p_no) => format!("{board_code}:{thread_no}:{p_no}"),
                None => format!("{board_code}:{thread_no}"),
            };
            BodyClickedToken::Custom {
                kind: QUOTE_THREAD_KIND.to_string(),
                value,
            }
        }
    }
}

/// Decodes a [`BodyClickedToken`] emitted by [`ChanLineHighlighter`] back into an imageboard [`QuoteTarget`].
pub fn chan_token_to_quote_target(token: &BodyClickedToken) -> Option<QuoteTarget> {
    match token {
        BodyClickedToken::Url(url) => Some(QuoteTarget::Url(url.clone())),
        BodyClickedToken::Custom { kind, value } => match kind.as_str() {
            QUOTE_LOCAL_KIND => value.parse::<u64>().ok().map(QuoteTarget::Local),
            QUOTE_BOARD_KIND => Some(QuoteTarget::CrossBoard(value.clone())),
            QUOTE_THREAD_KIND => {
                let mut parts = value.split(':');
                let board_code = parts.next()?.to_string();
                let thread_no = parts.next()?.parse::<u64>().ok()?;
                let post_no = parts.next().and_then(|s| s.parse::<u64>().ok());
                Some(QuoteTarget::CrossThread {
                    board_code,
                    thread_no,
                    post_no,
                })
            }
            _ => None,
        },
    }
}

/// Imageboard [`BodyLineHighlighter`] plugging `ChanPlugin`'s local/cross-thread `>>quote`,
/// HTTP/HTTPS URL, and `>greentext` syntax rules into Bough's shared selectable body widget.
#[derive(Debug, Default, Clone, Copy)]
pub struct ChanLineHighlighter;

impl BodyLineHighlighter for ChanLineHighlighter {
    fn highlight_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)> {
        let trimmed = line.trim();
        let is_greentext = trimmed.starts_with('>') && !trimmed.starts_with(">>");
        let mut ranges: Vec<(Range<usize>, BodyHighlight)> = Vec::new();

        for s in tokenize_comment_spans(line) {
            let highlight = match s.token {
                CommentToken::Quote { .. } | CommentToken::Url { .. } => {
                    Some(BodyHighlight::Accent)
                }
                CommentToken::Text(_) if is_greentext => Some(BodyHighlight::AccentGreen),
                CommentToken::Text(_) => None,
            };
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

    fn token_at_col(&self, line: &str, char_col: usize) -> Option<BodyClickedToken> {
        crate::model::api::quote_target_at_col(line, char_col).map(chan_quote_target_to_token)
    }
}

/// Returns the shared zero-allocation [`ChanLineHighlighter`] instance.
pub fn chan_body_highlighter() -> Arc<dyn BodyLineHighlighter> {
    static CHAN_HL: OnceLock<Arc<dyn BodyLineHighlighter>> = OnceLock::new();
    Arc::clone(CHAN_HL.get_or_init(|| Arc::new(ChanLineHighlighter)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuoteAction {
    LeftClicked {
        path: Vec<u64>,
        target: QuoteTarget,
    },
    RightClicked {
        target: QuoteTarget,
    },
}

/// Renders a selectable comment widget backed by Bough's [`build_selectable_body`] and
/// [`bough_iced::HydratedBodyPool`], with `>>quote` / `>greentext` / URL highlighting,
/// single-click quote/URL activation, and right-click quote jumping, falling back to interactive
/// clickable text when the buffer lies outside the hydrated window.
pub fn render_selectable_comment<'a>(
    ctx: ViewContext<'a, '_>,
    raw_com: &str,
    current_path: &[u64],
    post_no: u64,
    base_font_size: f32,
) -> Element<'a, PostStreamMessage> {
    if let Some(entry) = ctx.tab_state.comment_contents.entry(current_path) {
        let path_vec = current_path.to_vec();
        build_selectable_body(
            &entry.content,
            Some(entry.generation.get()),
            chan_body_highlighter(),
            ctx.palette,
            ctx.font_scale,
            base_font_size,
            move |event| PostStreamMessage::CommentBodyEvent {
                path: path_vec.clone(),
                post_no,
                event,
            },
        )
    } else {
        let index = ctx.tab_state.stream_index();
        let clean = index
            .clean_comments
            .get(&post_no)
            .cloned()
            .unwrap_or_else(|| crate::model::api::clean_html_comment(raw_com));
        let annotated = if ctx.tab_state.you_posts.is_empty() {
            clean
        } else {
            crate::model::api::annotate_you_quotes(&clean, &ctx.tab_state.you_posts)
        };
        render_cleaned_comment_with_clickable_quotes(
            &annotated,
            current_path,
            ctx.font_scale * (base_font_size / 13.0),
            ctx.palette,
            |action| match action {
                QuoteAction::LeftClicked { path, target } => {
                    PostStreamMessage::QuoteLeftClicked { path, target }
                }
                QuoteAction::RightClicked { target } => {
                    PostStreamMessage::QuoteRightClicked { target }
                }
            },
        )
    }
}

/// Renders a selectable comment widget for static/preview contexts (e.g. Board Index and Local Archive)
/// using Bough's [`build_selectable_body`] and [`ChanLineHighlighter`].
pub fn render_selectable_comment_static<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    raw_com: &str,
    current_path: &[u64],
    post_no: u64,
    base_font_size: f32,
    on_event: impl Fn(Vec<u64>, u64, SelectableBodyEvent) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    if let Some(entry) = ctx.tab_state.comment_contents.entry(current_path) {
        let path_vec = current_path.to_vec();
        build_selectable_body(
            &entry.content,
            Some(entry.generation.get()),
            chan_body_highlighter(),
            ctx.palette,
            ctx.font_scale,
            base_font_size,
            move |event| on_event(path_vec.clone(), post_no, event),
        )
    } else {
        render_comment_static(
            raw_com,
            ctx.font_scale * (base_font_size / 13.0),
            ctx.palette,
        )
    }
}

/// Deterministic widget ID for an OP comment container in Board Index or Archive views.
pub fn op_comment_container_id(post_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("op_comment_{}", post_no))
}

/// Renders a selectable static OP comment wrapped in [`bough_iced::CollapsibleContainer`] so comments
/// exceeding `ctx.op_comment_max_height * scale` are clipped with overflow hidden by default and can
/// be expanded/collapsed via a toggle button or keyboard command.
#[allow(clippy::too_many_arguments)]
pub fn render_collapsible_op_comment<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    raw_com: &str,
    current_path: &[u64],
    post_no: u64,
    base_font_size: f32,
    is_expanded: bool,
    on_toggle_expand: Message,
    on_event: impl Fn(Vec<u64>, u64, SelectableBodyEvent) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let comment_el = render_selectable_comment_static(
        ctx,
        raw_com,
        current_path,
        post_no,
        base_font_size,
        on_event,
    );

    let scale = ctx.font_scale.clamp(0.5, 3.0);
    let max_height = if ctx.op_comment_max_height > 0.0 && ctx.op_comment_max_height.is_finite() {
        (ctx.op_comment_max_height * scale).round()
    } else {
        f32::INFINITY
    };

    let toggle_btn = bough_iced::collapsible_toggle_button(
        is_expanded,
        "▼ Show Full Post",
        "▲ Collapse Post",
        on_toggle_expand,
        ctx.palette,
        scale,
    );

    bough_iced::CollapsibleContainer::new(comment_el, toggle_btn, max_height, is_expanded)
        .id(op_comment_container_id(post_no))
        .into_element()
}

/// Renders HTML-decoded comment text with syntax coloring (greentext in green, quotes in blue)
/// and interactive mouse areas for quote backlinks (left click to expand, right click to jump).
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

/// Renders already HTML-cleaned comment text with syntax coloring (greentext in green, quotes in blue)
/// and interactive mouse areas for quote backlinks (left click to expand, right click to jump).
pub fn render_cleaned_comment_with_clickable_quotes<'a, Message: 'a + Clone>(
    clean: &str,
    current_path: &[u64],
    font_scale: f32,
    palette: &AppPalette,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let scale = font_scale.clamp(0.5, 3.0);
    let s_body = (13.0 * scale).round();
    let line_height_px = (s_body * 1.3).round();
    let mut com_column = column![].spacing(0);

    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            com_column = com_column.push(Space::new().height(Length::Fixed(line_height_px)).boxed());
            continue;
        }

        let is_greentext = trimmed.starts_with('>') && !trimmed.starts_with(">>");
        let default_color = if is_greentext {
            palette.accent_green
        } else {
            palette.text_primary
        };
        let mut line_row = row![].spacing(0);

        for token in tokenize_comment_line(line) {
            match token {
                CommentToken::Text(t) => {
                    line_row = line_row.push(
                        text(t.to_string())
                            .size(s_body)
                            .color(default_color)
                            .selectable(true)
                            .boxed(),
                    );
                }
                CommentToken::Quote { text: t, target } => {
                    let quote_link = mouse_area(
                        text(t.to_string())
                            .size(s_body)
                            .color(palette.accent)
                            .selectable(true),
                    )
                    .on_press(map_action(QuoteAction::LeftClicked {
                        path: current_path.to_vec(),
                        target: target.clone(),
                    }))
                    .on_right_press(map_action(QuoteAction::RightClicked { target }))
                    .interaction(iced::mouse::Interaction::Pointer);

                    line_row = line_row.push(quote_link.boxed());
                }
                CommentToken::Url { text: t, url } => {
                    let url_link = mouse_area(
                        text(t.to_string())
                            .size(s_body)
                            .color(palette.accent)
                            .selectable(true),
                    )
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
/// coloring quote tokens (`>>123456`, `>>>/board/thread`) and URLs in `palette.accent`,
/// greentext text segments in `palette.accent_green`, and normal text in `default_text_color`.
pub fn build_highlighted_comment_spans<'a, Link>(
    clean: &str,
    default_text_color: iced::Color,
    palette: &AppPalette,
) -> Vec<iced::widget::text::Span<'a, Link>> {
    let mut spans = Vec::new();
    for (idx, line) in clean.split('\n').enumerate() {
        if idx > 0 {
            spans.push(span("\n").color(default_text_color));
        }
        if line.is_empty() {
            continue;
        }
        let trimmed = line.trim();
        let is_greentext = trimmed.starts_with('>') && !trimmed.starts_with(">>");
        let line_default_color = if is_greentext {
            palette.accent_green
        } else {
            default_text_color
        };
        for tok in tokenize_comment_line(line) {
            match tok {
                CommentToken::Text(t) => {
                    if !t.is_empty() {
                        spans.push(span(t.to_string()).color(line_default_color));
                    }
                }
                CommentToken::Quote { text: qt, .. } | CommentToken::Url { text: qt, .. } => {
                    if !qt.is_empty() {
                        spans.push(span(qt.to_string()).color(palette.accent));
                    }
                }
            }
        }
    }
    spans
}

/// Renders formatted comment text without interactive quote click actions.
/// Useful for board index previews or static contexts where quote nesting is not supported.
pub fn render_comment_static<'a, Message: 'a>(
    raw_com: &str,
    font_scale: f32,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let scale = font_scale.clamp(0.5, 3.0);
    let s_body = (13.0 * scale).round();
    let clean = crate::model::api::clean_html_comment(raw_com);
    if clean.is_empty() {
        return Space::new().boxed();
    }
    let spans = build_highlighted_comment_spans::<std::convert::Infallible>(
        &clean,
        palette.text_primary,
        palette,
    );
    rich_text(spans)
        .on_link_click(iced::never)
        .size(s_body)
        .color(palette.text_primary)
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        .selectable(true)
        .boxed()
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
    if replies.is_empty() {
        return None;
    }

    let p = *palette;
    let mut r_row = row![text("Replies:").size(text_size).color(p.text_muted)]
        .spacing(6)
        .align_y(iced::Alignment::Center);

    for reply_no in replies {
        let is_you = you_posts.contains_key(&reply_no);
        let label = if is_you {
            format!(">>{} (You)", reply_no)
        } else {
            format!(">>{}", reply_no)
        };
        let border_col = if is_you {
            p.accent_green
        } else {
            p.border_color
        };
        let path = current_path.to_vec();
        let reply_btn = mouse_area(
            container(text(label).size(text_size).color(p.accent))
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
            path,
            target: crate::model::api::post::QuoteTarget::Local(reply_no),
        }))
        .on_right_press(map_action(QuoteAction::RightClicked {
            target: crate::model::api::post::QuoteTarget::Local(reply_no),
        }))
        .interaction(iced::mouse::Interaction::Pointer);

        r_row = r_row.push(reply_btn.boxed());
    }

    Some(r_row.wrap().vertical_spacing(4).boxed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bough_iced::{BodyHighlighterSettings, BodyTextParser, compute_body_highlighter_fingerprint};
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
        let mut parser = <BodyTextParser as Parser>::new(&prev_settings);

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
                (10..18, BodyHighlight::Accent),
                (18..22, BodyHighlight::AccentGreen),
                (22..41, BodyHighlight::Accent),
                (41..46, BodyHighlight::AccentGreen),
            ]
        );
    }
}
