use iced::Widget;
use iced::advanced::text::highlighter;
use iced::widget::{column, container, mouse_area, row, text, Space};
use iced::{Element, Length};
use crate::iced_ui::theme::{AppPalette, ACCENT, ACCENT_GREEN};
use crate::model::api::post::{parse_quote_target, QuoteTarget};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChanHighlight {
    Greentext,
    Quote,
    Url,
}

pub struct ChanHighlighter {
    current_line: usize,
}

impl ChanHighlighter {
    pub fn new(settings: &()) -> Self {
        <Self as iced::advanced::text::parser::Parser>::new(settings)
    }

    pub fn highlight_line<'a>(&'a mut self, line: &'a str) -> std::vec::IntoIter<(std::ops::Range<usize>, ChanHighlight)> {
        <Self as iced::advanced::text::parser::Parser>::parse_line(self, line)
    }
}

impl iced::advanced::text::parser::Parser for ChanHighlighter {
    type Settings = ();
    type Output = ChanHighlight;
    type Iterator<'a> = std::vec::IntoIter<(std::ops::Range<usize>, Self::Output)>;

    fn new(_settings: &Self::Settings) -> Self {
        Self { current_line: 0 }
    }

    fn update(&mut self, _new_settings: &Self::Settings) {}

    fn change_line(&mut self, line: usize) {
        self.current_line = line;
    }

    fn parse_line(&mut self, line: &str) -> Self::Iterator<'_> {
        self.current_line += 1;
        let trimmed = line.trim();
        let mut ranges = Vec::new();

        if trimmed.starts_with('>') && !trimmed.starts_with(">>") {
            ranges.push((0..line.len(), ChanHighlight::Greentext));
        } else {
            let mut start_idx = 0;
            while start_idx < line.len() {
                let quote_idx = line[start_idx..].find(">>");
                let http_idx = line[start_idx..].find("http://");
                let https_idx = line[start_idx..].find("https://");

                let mut next_match = None;
                if let Some(idx) = quote_idx {
                    next_match = Some((idx, ChanHighlight::Quote));
                }
                if let Some(idx) = http_idx
                    && next_match.is_none_or(|(n_idx, _)| idx < n_idx) {
                        next_match = Some((idx, ChanHighlight::Url));
                    }
                if let Some(idx) = https_idx
                    && next_match.is_none_or(|(n_idx, _)| idx < n_idx) {
                        next_match = Some((idx, ChanHighlight::Url));
                    }

                if let Some((rel_idx, hl)) = next_match {
                    let start = start_idx + rel_idx;
                    let rest = &line[start..];
                    let len: usize = if hl == ChanHighlight::Quote {
                        rest.chars()
                            .take_while(|c| *c == '>' || *c == '/' || c.is_ascii_alphanumeric() || *c == '#')
                            .map(|c| c.len_utf8())
                            .sum()
                    } else {
                        rest.chars()
                            .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'')
                            .map(|c| c.len_utf8())
                            .sum()
                    };
                    ranges.push((start..start + len, hl));
                    start_idx = start + len.max(2);
                } else {
                    break;
                }
            }
        }

        ranges.into_iter()
    }

    fn current_line(&self) -> usize {
        self.current_line
    }
}

pub fn chan_highlighter_format(
    highlight: ChanHighlight,
    _theme: &iced::Theme,
) -> highlighter::Style {
    match highlight {
        ChanHighlight::Greentext => highlighter::Style {
            color: Some(ACCENT_GREEN),
            style: None,
        },
        ChanHighlight::Quote | ChanHighlight::Url => highlighter::Style {
            color: Some(ACCENT),
            style: None,
        },
    }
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

/// Renders HTML-decoded comment text with syntax coloring (greentext in green, quotes in blue)
/// and interactive mouse areas for quote backlinks (left click to expand, right click to jump).
pub fn render_comment_with_clickable_quotes<'a, Message: 'a + Clone>(
    raw_com: &str,
    current_path: &[u64],
    font_scale: f32,
    palette: &AppPalette,
    map_action: impl Fn(QuoteAction) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let scale = font_scale.clamp(0.5, 3.0);
    let s_body = (13.0 * scale).round();
    let clean = crate::model::api::clean_html_comment(raw_com);
    let mut com_column = column![].spacing(2);

    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            com_column = com_column.push(Space::new().height(Length::Fixed(6.0)).boxed());
            continue;
        }

        let is_greentext = trimmed.starts_with('>') && !trimmed.starts_with(">>");
        let mut line_row = row![].spacing(4);
        let mut text_buffer = String::new();

        let flush_buffer = |buf: &mut String, is_green: bool, p: &AppPalette| -> Option<Element<'a, Message>> {
            if buf.is_empty() {
                return None;
            }
            let color = if is_green { p.accent_green } else { p.text_primary };
            let el = text(buf.clone()).size(s_body).color(color).boxed();
            buf.clear();
            Some(el)
        };

        for word in line.split_whitespace() {
            if let Some(target) = parse_quote_target(word) {
                if let Some(text_el) = flush_buffer(&mut text_buffer, is_greentext, palette) {
                    line_row = line_row.push(text_el);
                }

                let quote_link = mouse_area(
                    text(word.to_string())
                        .size(s_body)
                        .color(palette.accent),
                )
                .on_press(map_action(QuoteAction::LeftClicked {
                    path: current_path.to_vec(),
                    target: target.clone(),
                }))
                .on_right_press(map_action(QuoteAction::RightClicked {
                    target,
                }))
                .interaction(iced::mouse::Interaction::Pointer);

                line_row = line_row.push(quote_link.boxed());
            } else {
                if !text_buffer.is_empty() {
                    text_buffer.push(' ');
                }
                text_buffer.push_str(word);
            }
        }

        if let Some(text_el) = flush_buffer(&mut text_buffer, is_greentext, palette) {
            line_row = line_row.push(text_el);
        }

        com_column = com_column.push(line_row.wrap().boxed());
    }

    com_column.boxed()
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
    let mut com_column = column![].spacing(2);

    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            com_column = com_column.push(Space::new().height(Length::Fixed(4.0)).boxed());
            continue;
        }

        if trimmed.starts_with('>') && !trimmed.starts_with(">>") {
            com_column = com_column.push(
                text(line.to_string())
                    .size(s_body)
                    .color(palette.accent_green)
                    .boxed(),
            );
        } else if trimmed.starts_with(">>") {
            com_column = com_column.push(
                text(line.to_string())
                    .size(s_body)
                    .color(palette.accent)
                    .boxed(),
            );
        } else {
            com_column = com_column.push(
                text(line.to_string())
                    .size(s_body)
                    .color(palette.text_primary)
                    .boxed(),
            );
        }
    }

    com_column.boxed()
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
    if replies.is_empty() {
        return None;
    }

    let p = *palette;
    let mut r_row = row![
        text("Replies:").size(text_size).color(p.text_muted)
    ].spacing(6).align_y(iced::Alignment::Center);

    for reply_no in replies {
        let label = format!(">>{}", reply_no);
        let path = current_path.to_vec();
        let reply_btn = mouse_area(
            container(text(label).size(text_size).color(p.accent))
                .padding([1, 4])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(bg_color.into()),
                    border: iced::Border {
                        color: p.border_color,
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
