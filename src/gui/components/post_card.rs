use iced::Widget;
use std::path::Path;
use iced::widget::{button, column, container, image, mouse_area, row, text, Id, Space};
use iced::{Alignment, ContentFit, Element, Length};

use crate::gui::components::rich_comment::measure_exact_text_size;
use crate::gui::components::ViewContext;
use crate::gui::media::{
    calculate_expanded_image_size, calculate_thumbnail_size, get_existing_thread_media,
    resolve_board_thumbnail, resolve_thread_thumbnail,
};
use crate::gui::theme::AppPalette;
use crate::model::api::post::Post;
use crate::model::settings::PostCardWidthMode;

/// Unique widget ID for a post's media element to allow accurate viewport targeting and auto-scrolling.
pub fn post_media_id(path: &[u64]) -> Id {
    let path_str = path.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("_");
    Id::from(format!("post_media_{}", path_str))
}

fn wrap_media_interactive<'a, Message: 'a + Clone>(
    btn: impl Widget<Message> + 'a,
    on_open_external: Option<Message>,
) -> Element<'a, Message> {
    if let Some(open_msg) = on_open_external {
        mouse_area(btn)
            .on_right_press(open_msg)
            .interaction(iced::mouse::Interaction::Pointer)
            .boxed()
    } else {
        btn.boxed()
    }
}

/// Builds media display widgets (thumbnail, expanded image/gif/video, file info line)
/// for a post in a thread, merged container, or board view.
pub fn build_thread_post_media<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    board_code: &'a str,
    thread_no: u64,
    post: &Post,
    current_path: &[u64],
    on_toggle_media: Message,
    on_open_external: Option<Message>,
) -> (Option<Element<'a, Message>>, Option<Element<'a, Message>>, bool) {
    if !post.has_file() {
        return (None, None, false);
    }

    let storage_dir = ctx.storage_dir;
    let gif_cache = ctx.gif_cache;
    let elapsed = ctx.elapsed;
    let viewport_width = ctx.viewport_width;
    let viewport_height = ctx.viewport_height;
    let max_thumbnail_size = ctx.max_thumbnail_size;
    let palette = ctx.palette;
    let is_expanded = ctx
        .tab_state
        .expanded_media
        .iter()
        .any(|p| p.as_slice() == current_path);

    let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
    let ext = post.ext.clone().unwrap_or_default();
    let dim = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
    let is_video = post.is_video();
    let is_gif = post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false);

    let file_info = text(format!("📁 {}{} ({})", fname, ext, dim))
        .size(11)
        .color(palette.text_muted);

    let available_w = (viewport_width - 48.0).max(200.0);
    let available_h = (viewport_height - 140.0).max(200.0);
    let (img_w, img_h) = calculate_expanded_image_size(post.w, post.h, available_w, available_h);
    let expanded_pixel_w = match img_w {
        Length::Fixed(w) => w,
        _ => 0.0,
    };
    let should_push_down = is_expanded && (expanded_pixel_w > available_w * 0.55 || (available_w - expanded_pixel_w - 8.0) < 300.0);

    let p = *palette;
    let resolve_thumb = || {
        resolve_thread_thumbnail(storage_dir, board_code, thread_no, post)
            .or_else(|| resolve_board_thumbnail(storage_dir, board_code, post))
    };

    let media_widget: Element<'a, Message> = if is_video {
        let (t_w, t_h) = calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, max_thumbnail_size);
        let thumb_content: Element<'a, Message> = if let Some(thumb_path) = resolve_thumb() {
            image(crate::gui::media::cached_image_handle(&thumb_path))
                .width(t_w)
                .height(t_h)
                .content_fit(ContentFit::Contain)
                .boxed()
        } else {
            container(text("▶ Video").size(12).color(p.text_muted))
                .width(t_w)
                .height(t_h)
                .center_x(t_w)
                .center_y(t_h)
                .boxed()
        };

        let thumb_btn = button(thumb_content)
            .on_press(on_toggle_media)
            .padding(0)
            .style(|_theme, _status| iced::widget::button::Style {
                background: None,
                border: iced::Border::default(),
                ..Default::default()
            });

        let interactive_thumb = wrap_media_interactive(thumb_btn, on_open_external.clone());

        let video_tag = container(
            text(if post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".mp4")).unwrap_or(false) {
                "▶ MP4"
            } else {
                "▶ WEBM"
            })
            .size(11)
            .color(p.text_primary),
        )
        .padding([2, 6])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.accent.into()),
            border: iced::Border {
                radius: 3.0.into(),
                ..Default::default()
            },
            ..Default::default()
        });

        column![interactive_thumb, video_tag].spacing(4).boxed()
    } else if is_expanded {
        let (local_path, _remote_url) = get_existing_thread_media(storage_dir, board_code, thread_no, post);

        if is_gif {
            if let Some(anim) = local_path.as_ref().and_then(|path| gif_cache.get(path)) {
                let handle = anim.frame_at(elapsed);
                let gif_img = image(handle.clone())
                    .width(img_w)
                    .height(img_h)
                    .content_fit(ContentFit::Contain);

                let btn = button(gif_img)
                    .on_press(on_toggle_media)
                    .padding(0)
                    .style(|_theme, _status| iced::widget::button::Style::default());
                wrap_media_interactive(btn, on_open_external.clone())
            } else if let Some(thumb_path) = resolve_thumb() {
                let img_widget = image(crate::gui::media::cached_image_handle(&thumb_path))
                    .width(img_w)
                    .height(img_h)
                    .content_fit(ContentFit::Contain);

                let btn = button(img_widget)
                    .on_press(on_toggle_media)
                    .padding(0)
                    .style(|_theme, _status| iced::widget::button::Style::default());
                wrap_media_interactive(btn, on_open_external.clone())
            } else {
                Space::new().boxed()
            }
        } else if let Some(path) = local_path {
            let full_img = image(crate::gui::media::cached_image_handle(&path))
                .width(img_w)
                .height(img_h)
                .content_fit(ContentFit::Contain);

            let btn = button(full_img)
                .on_press(on_toggle_media)
                .padding(0)
                .style(|_theme, _status| iced::widget::button::Style::default());
            wrap_media_interactive(btn, on_open_external.clone())
        } else if let Some(thumb_path) = resolve_thumb() {
            let img_widget = image(crate::gui::media::cached_image_handle(&thumb_path))
                .width(img_w)
                .height(img_h)
                .content_fit(ContentFit::Contain);

            let btn = button(img_widget)
                .on_press(on_toggle_media)
                .padding(0)
                .style(|_theme, _status| iced::widget::button::Style::default());
            wrap_media_interactive(btn, on_open_external.clone())
        } else {
            Space::new().boxed()
        }
    } else if let Some(thumb_path) = resolve_thumb() {
        let (t_w, t_h) = calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, max_thumbnail_size);
        let img_widget = image(crate::gui::media::cached_image_handle(&thumb_path))
            .width(t_w)
            .height(t_h)
            .content_fit(ContentFit::Contain);

        let thumb_btn = button(img_widget)
            .on_press(on_toggle_media)
            .padding(0)
            .style(|_theme, _status| iced::widget::button::Style {
                background: None,
                border: iced::Border::default(),
                ..Default::default()
            });

        wrap_media_interactive(thumb_btn, on_open_external.clone())
    } else {
        let (t_w, t_h) = calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, max_thumbnail_size);
        container(text("📷 Loading...").size(11).color(p.text_muted))
            .width(t_w)
            .height(t_h)
            .center_x(t_w)
            .center_y(t_h)
            .boxed()
    };

    let media_with_id = container(media_widget)
        .id(post_media_id(current_path))
        .boxed();

    (Some(file_info.boxed()), Some(media_with_id), should_push_down)
}

/// A flexible, reusable PostCard builder that unifies post presentation across
/// board index cards, thread posts, reply posts, archive cards, and container merged streams.
pub struct PostCard<'p, 'a, Message> {
    post: &'p Post,
    storage_dir: &'a Path,
    idx: usize,
    palette: &'a AppPalette,
    card_id: Option<iced::widget::Id>,
    body_id: Option<iced::widget::Id>,
    is_focused: bool,
    is_matched: bool,
    is_compact: bool,
    font_scale: f32,
    number_prefix: &'a str,
    number_color_override: Option<iced::Color>,
    subject_color_override: Option<iced::Color>,
    leading_header_items: Vec<Element<'a, Message>>,
    trailing_header_items: Vec<Element<'a, Message>>,
    right_header_items: Vec<Element<'a, Message>>,
    file_info: Option<Element<'a, Message>>,
    media: Option<Element<'a, Message>>,
    should_push_down: bool,
    replies_row: Option<Element<'a, Message>>,
    comment: Option<Element<'a, Message>>,
    body_footer: Option<Element<'a, Message>>,
    extra_children: Vec<Element<'a, Message>>,
    background_override: Option<iced::Color>,
    padding: iced::Padding,
    card_width: Length,
    on_press: Option<Message>,
    on_middle_press: Option<Message>,
    show_op_badge: bool,
    show_sticky_badge: bool,
    show_deleted_badge: bool,
    is_you: bool,
    quotes_you: bool,
    is_selected: bool,
    on_toggle_select: Option<Message>,
    on_number_click: Option<Message>,
    on_toggle_you: Option<Message>,
    on_delete_request: Option<Message>,
    delete_bar: Option<Element<'a, Message>>,
}

impl<'p, 'a, Message: 'a> PostCard<'p, 'a, Message> {
    pub fn new(post: &'p Post, storage_dir: &'a Path, idx: usize, palette: &'a AppPalette) -> Self {
        Self {
            post,
            storage_dir,
            idx,
            palette,
            card_id: None,
            body_id: None,
            is_focused: false,
            is_matched: false,
            is_compact: false,
            font_scale: 1.0,
            number_prefix: "#",
            number_color_override: None,
            subject_color_override: None,
            leading_header_items: Vec::new(),
            trailing_header_items: Vec::new(),
            right_header_items: Vec::new(),
            file_info: None,
            media: None,
            should_push_down: false,
            replies_row: None,
            comment: None,
            body_footer: None,
            extra_children: Vec::new(),
            background_override: None,
            padding: 8.0.into(),
            card_width: Length::Fill,
            on_press: None,
            on_middle_press: None,
            show_op_badge: false,
            show_sticky_badge: false,
            show_deleted_badge: false,
            is_you: false,
            quotes_you: false,
            is_selected: false,
            on_toggle_select: None,
            on_number_click: None,
            on_toggle_you: None,
            on_delete_request: None,
            delete_bar: None,
        }
    }

    pub fn id(mut self, id: iced::widget::Id) -> Self {
        self.card_id = Some(id);
        self
    }

    pub fn body_id(mut self, id: iced::widget::Id) -> Self {
        self.body_id = Some(id);
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.is_focused = focused;
        self
    }

    pub fn matched(mut self, matched: bool) -> Self {
        self.is_matched = matched;
        self
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.is_compact = compact;
        self
    }

    pub fn font_scale(mut self, scale: f32) -> Self {
        self.font_scale = scale;
        self
    }

    pub fn number_prefix(mut self, prefix: &'a str) -> Self {
        self.number_prefix = prefix;
        self
    }

    pub fn number_color(mut self, color: iced::Color) -> Self {
        self.number_color_override = Some(color);
        self
    }

    pub fn subject_color(mut self, color: iced::Color) -> Self {
        self.subject_color_override = Some(color);
        self
    }

    pub fn push_leading_header(mut self, item: impl Widget<Message> + 'a) -> Self {
        self.leading_header_items.push(item.boxed());
        self
    }

    pub fn push_trailing_header(mut self, item: impl Widget<Message> + 'a) -> Self {
        self.trailing_header_items.push(item.boxed());
        self
    }

    pub fn push_right_header(mut self, item: impl Widget<Message> + 'a) -> Self {
        self.right_header_items.push(item.boxed());
        self
    }

    pub fn file_info(mut self, element: Option<Element<'a, Message>>) -> Self {
        self.file_info = element;
        self
    }

    pub fn media(mut self, element: Option<Element<'a, Message>>, push_down: bool) -> Self {
        self.media = element;
        self.should_push_down = push_down;
        self
    }

    pub fn replies_row(mut self, element: Option<Element<'a, Message>>) -> Self {
        self.replies_row = element;
        self
    }

    pub fn comment(mut self, element: Option<Element<'a, Message>>) -> Self {
        self.comment = element;
        self
    }

    pub fn body_footer(mut self, element: impl Widget<Message> + 'a) -> Self {
        self.body_footer = Some(element.boxed());
        self
    }

    pub fn push_extra_child(mut self, child: impl Widget<Message> + 'a) -> Self {
        self.extra_children.push(child.boxed());
        self
    }

    pub fn background(mut self, bg: iced::Color) -> Self {
        self.background_override = Some(bg);
        self
    }

    pub fn padding(mut self, padding: impl Into<iced::Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    pub fn card_width(mut self, width: Length) -> Self {
        self.card_width = width;
        self
    }

    pub fn on_press(mut self, msg: Message) -> Self {
        self.on_press = Some(msg);
        self
    }

    pub fn on_middle_press(mut self, msg: Message) -> Self {
        self.on_middle_press = Some(msg);
        self
    }

    pub fn show_badges(mut self, op: bool, sticky: bool, deleted: bool) -> Self {
        self.show_op_badge = op;
        self.show_sticky_badge = sticky;
        self.show_deleted_badge = deleted;
        self
    }

    pub fn is_you(mut self, is_you: bool) -> Self {
        self.is_you = is_you;
        self
    }

    pub fn quotes_you(mut self, quotes_you: bool) -> Self {
        self.quotes_you = quotes_you;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.is_selected = selected;
        self
    }

    pub fn on_toggle_select(mut self, msg: Message) -> Self {
        self.on_toggle_select = Some(msg);
        self
    }

    pub fn on_number_click(mut self, msg: Message) -> Self {
        self.on_number_click = Some(msg);
        self
    }

    pub fn on_toggle_you(mut self, msg: Message) -> Self {
        self.on_toggle_you = Some(msg);
        self
    }

    pub fn on_delete_request(mut self, msg: Message) -> Self {
        self.on_delete_request = Some(msg);
        self
    }

    pub fn delete_bar(mut self, element: Option<Element<'a, Message>>) -> Self {
        self.delete_bar = element;
        self
    }

    pub fn view(self) -> Element<'a, Message>
    where
        Message: Clone,
    {
        let scale = self.font_scale.clamp(0.5, 3.0);
        let is_compact = self.is_compact;
        let s_body = ((if is_compact { 11.0 } else { 13.0 }) * scale).round();
        let s_sub = (15.0 * scale).round();
        let s_meta = ((if is_compact { 10.0 } else { 12.0 }) * scale).round();
        let p = *self.palette;

        let mut header_row: iced::widget::Row<Element<'a, Message>> =
            row![].spacing(if is_compact { 6 } else { 8 }).align_y(Alignment::Center);

        if let Some(select_msg) = self.on_toggle_select {
            let is_sel = self.is_selected;
            let sel_btn = button(
                text(if is_sel { "✓" } else { "☐" })
                    .size(11)
                    .color(if is_sel { p.text_primary } else { p.text_muted }),
            )
            .padding([1, 4])
            .style(move |_t, _s| button::Style {
                background: if is_sel {
                    Some(p.accent.into())
                } else {
                    None
                },
                border: iced::Border {
                    color: if is_sel { p.accent } else { iced::Color::TRANSPARENT },
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(select_msg);
            header_row = header_row.push(sel_btn.boxed());
        }

        for item in self.leading_header_items {
            header_row = header_row.push(item);
        }

        let num_color = self.number_color_override.unwrap_or(if self.is_focused {
            p.accent
        } else {
            p.text_primary
        });

        let post_num_text = text(format!("{}{}", self.number_prefix, self.post.no))
            .size(s_body)
            .color(num_color);
        let post_num_widget: Element<'a, Message> = if let Some(quote_msg) = self.on_number_click {
            button(post_num_text)
                .padding([0, 2])
                .style(|_t, _s| button::Style {
                    background: None,
                    border: iced::Border::default(),
                    ..Default::default()
                })
                .on_press(quote_msg)
                .boxed()
        } else {
            post_num_text.boxed()
        };
        header_row = header_row.push(post_num_widget);

        if self.is_you {
            let you_pill = container(text("(You)").size(10).color(p.text_primary))
                .padding([2, 5])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.accent_green.into()),
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            if let Some(toggle_msg) = self.on_toggle_you.clone() {
                header_row = header_row.push(
                    button(you_pill)
                        .padding(0)
                        .style(|_t, _s| button::Style::default())
                        .on_press(toggle_msg)
                        .boxed(),
                );
            } else {
                header_row = header_row.push(you_pill.boxed());
            }
        }

        if self.quotes_you && !self.is_you {
            header_row = header_row.push(
                container(text("↩ (You)").size(10).color(iced::Color::BLACK))
                    .padding([2, 5])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.accent_orange.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        if self.is_matched {
            header_row = header_row.push(
                container(text("MATCH").size(10).color(iced::Color::BLACK))
                    .padding([2, 5])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.match_highlight.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        if self.show_op_badge && self.post.is_op() {
            header_row = header_row.push(
                container(text("OP").size(11).color(p.text_primary))
                    .padding([2, 6])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.accent.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        if self.show_sticky_badge && self.post.is_sticky() {
            header_row = header_row.push(
                container(text("📌 Sticky").size(11).color(p.text_primary))
                    .padding([2, 6])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.accent_green.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        if self.show_deleted_badge && self.post.is_deleted() {
            header_row = header_row.push(
                container(text("🗑 Deleted").size(11).color(p.text_primary))
                    .padding([2, 6])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.danger.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        if let Some(code) = &self.post.country {
            let flag = crate::gui::components::render_flag_badge(
                self.storage_dir,
                code,
                self.post.country_name.as_deref(),
                self.palette,
            );
            header_row = header_row.push(flag);
        }

        header_row = header_row.push(
            text(self.post.clean_name().to_string())
                .size(s_body)
                .color(p.text_secondary)
                .boxed(),
        );

        if let Some(trip) = &self.post.trip {
            header_row = header_row.push(text(trip.clone()).size(s_body).color(p.accent_green).boxed());
        }

        if let Some(now) = &self.post.now {
            header_row = header_row.push(text(now.clone()).size(s_meta).color(p.text_muted).boxed());
        }

        for item in self.trailing_header_items {
            header_row = header_row.push(item);
        }

        let mut right_header_items = self.right_header_items;
        if let Some(del_msg) = self.on_delete_request
            && !self.post.is_deleted()
            && self.is_you
        {
            right_header_items.push(
                button(text("🗑").size(11).color(p.text_muted))
                    .padding([1, 4])
                    .style(move |_t, status| iced::widget::button::Style {
                        background: if matches!(status, iced::widget::button::Status::Hovered) {
                            Some(p.bg_card_hover.into())
                        } else {
                            None
                        },
                        text_color: if matches!(status, iced::widget::button::Status::Hovered) {
                            p.danger
                        } else {
                            p.text_muted
                        },
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .on_press(del_msg)
                    .boxed(),
            );
        }

        let top_header_row: Element<'a, Message> = if right_header_items.is_empty() {
            header_row.wrap().boxed()
        } else {
            let right_row = row(right_header_items)
                .spacing(8)
                .align_y(Alignment::Center);
            row![
                container(header_row.wrap()).width(Length::Fill),
                right_row
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .boxed()
        };

        let mut top_header_col = column![top_header_row].spacing(2);

        if let Some(del_bar) = self.delete_bar {
            top_header_col = top_header_col.push(del_bar);
        }

        if let Some(f_info) = self.file_info {
            top_header_col = top_header_col.push(f_info);
        }

        let mut body_col = column![top_header_col].spacing(6);

        let mut right_col: iced::widget::Column<Element<'a, Message>> = column![].spacing(4).width(Length::Fill);

        if !is_compact
            && let Some(sub) = self.post.clean_sub()
            && !sub.is_empty()
        {
            let sub_color = self.subject_color_override.unwrap_or(p.text_primary);
            right_col = right_col.push(
                text(sub)
                    .size(s_sub)
                    .color(sub_color)
                    .boxed(),
            );
        }

        if let Some(r_row) = self.replies_row {
            right_col = right_col.push(r_row);
        }

        if let Some(com) = self.comment {
            right_col = right_col.push(com);
        }

        if let Some(footer) = self.body_footer {
            right_col = right_col.push(footer);
        }

        if let Some(media) = self.media {
            if self.should_push_down {
                body_col = body_col.push(media);
                body_col = body_col.push(right_col.boxed());
            } else {
                let body_row = row![media, right_col.boxed()]
                    .spacing(if is_compact { 6 } else { 8 })
                    .align_y(Alignment::Start);
                body_col = body_col.push(body_row.boxed());
            }
        } else {
            body_col = body_col.push(right_col.boxed());
        }

        let (card_content, outer_padding): (Element<'a, Message>, iced::Padding) =
            if let Some(b_id) = self.body_id {
                if self.extra_children.is_empty() {
                    let body_container = container(body_col)
                        .id(b_id)
                        .padding(self.padding)
                        .width(Length::Fill)
                        .boxed();
                    (body_container, 0.0.into())
                } else {
                    let body_container = container(body_col)
                        .id(b_id)
                        .padding(iced::Padding {
                            top: self.padding.top,
                            right: 0.0,
                            bottom: 0.0,
                            left: 0.0,
                        })
                        .width(Length::Fill)
                        .boxed();
                    let mut extra_col = column![].spacing(6).width(Length::Fill);
                    for child in self.extra_children {
                        extra_col = extra_col.push(child);
                    }
                    let extra_container = container(extra_col)
                        .padding(iced::Padding {
                            top: 0.0,
                            right: 0.0,
                            bottom: self.padding.bottom,
                            left: 0.0,
                        })
                        .width(Length::Fill)
                        .boxed();
                    (
                        column![body_container, extra_container]
                            .spacing(12)
                            .width(Length::Fill)
                            .boxed(),
                        iced::Padding {
                            top: 0.0,
                            right: self.padding.right,
                            bottom: 0.0,
                            left: self.padding.left,
                        },
                    )
                }
            } else {
                let mut col = body_col;
                for child in self.extra_children {
                    col = col.push(child);
                }
                (col.boxed(), self.padding)
            };

        let bg = self.background_override.unwrap_or(if self.idx.is_multiple_of(2) {
            p.bg_card
        } else {
            p.bg_card_alt
        });

        let is_focused = self.is_focused;
        let is_matched = self.is_matched;
        let is_you = self.is_you;
        let quotes_you = self.quotes_you;

        let card_radius = if is_compact { 4.0 } else { 6.0 };

        let mut container_widget = container(card_content)
            .padding(outer_padding)
            .width(self.card_width)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(bg.into()),
                border: iced::Border {
                    color: if is_focused {
                        p.accent
                    } else if is_matched {
                        p.match_highlight
                    } else if is_you {
                        p.accent_green
                    } else if quotes_you {
                        p.accent_orange
                    } else {
                        p.border_color
                    },
                    width: if is_focused || is_matched || is_you || quotes_you {
                        2.0
                    } else {
                        1.0
                    },
                    radius: card_radius.into(),
                },
                ..Default::default()
            });

        if let Some(id) = self.card_id {
            container_widget = container_widget.id(id);
        }

        if self.on_press.is_some() || self.on_middle_press.is_some() {
            let mut area = mouse_area(container_widget);
            if let Some(msg) = self.on_press {
                area = area.on_press(msg);
            }
            if let Some(mid) = self.on_middle_press {
                area = area.on_middle_press(mid);
            }
            if is_compact {
                area = area.interaction(iced::mouse::Interaction::Pointer);
            }
            area.boxed()
        } else {
            container_widget.boxed()
        }
    }
}

/// Parameters describing a post card's content and chrome for exact horizontal width computation.
pub struct PostCardWidthSpec<'a> {
    pub post: &'a Post,
    pub font_scale: f32,
    pub is_compact: bool,
    pub horizontal_padding: f32,
    pub max_outer_width: f32,
    pub max_thumb_box: f32,
    pub is_expanded_media: bool,
    pub show_file_info: bool,
    pub replies_count: usize,
    pub clean_comment: Option<&'a str>,
    pub extra_header_width: f32,
    pub min_inner_width: f32,
}

/// Computes the exact natural outer width in pixels of a post card in `PostCardWidthMode::Tight`,
/// measuring the header row, file info line, media + `cosmic_text` wrapped subject/backlinks/comment,
/// and any extra children / footer minimum inner width, clamped to `[200.0, max_outer_width]`.
pub fn compute_natural_post_card_width(spec: &PostCardWidthSpec<'_>) -> f32 {
    let post = spec.post;
    let scale = spec.font_scale.clamp(0.5, 3.0);
    let s_body = ((if spec.is_compact { 11.0 } else { 13.0 }) * scale).round();
    let s_sub = (15.0 * scale).round();
    let s_meta = ((if spec.is_compact { 10.0 } else { 12.0 }) * scale).round();
    let max_outer = spec.max_outer_width.max(200.0);
    let max_inner = (max_outer - spec.horizontal_padding).max(140.0);

    // 1. Header natural width
    let mut header_w = spec.extra_header_width;
    let num_name = format!(
        "#{} {}",
        post.no,
        post.clean_name()
    );
    header_w += measure_exact_text_size(&num_name, s_body, f32::INFINITY).width + 12.0;
    if let Some(trip) = &post.trip {
        header_w += measure_exact_text_size(trip, s_body, f32::INFINITY).width + 8.0;
    }
    if let Some(now) = &post.now {
        header_w += measure_exact_text_size(now, s_meta, f32::INFINITY).width + 8.0;
    }
    if post.country.is_some() {
        header_w += 26.0;
    }
    if post.is_op() {
        header_w += 36.0;
    }
    if post.is_sticky() {
        header_w += 68.0;
    }
    if post.is_deleted() {
        header_w += 76.0;
    }

    // 2. File info natural width
    let file_info_w = if spec.show_file_info && post.has_file() {
        let raw_name = post.clean_filename().unwrap_or_default();
        let truncated_name = if raw_name.chars().count() > 35 {
            format!("{}...", raw_name.chars().take(32).collect::<String>())
        } else {
            raw_name
        };
        let ext = post.ext.as_deref().unwrap_or("");
        let size_kb = post.fsize.unwrap_or(0) / 1024;
        let dims = match (post.w, post.h) {
            (Some(w), Some(h)) => format!(", {}x{}", w, h),
            _ => String::new(),
        };
        let file_label = format!("{}{} ({} KB{})", truncated_name, ext, size_kb, dims);
        let s_file = (11.0 * scale).round();
        measure_exact_text_size(&file_label, s_file, max_inner).width + 32.0
    } else {
        0.0
    };

    // 3. Media width and push-down status
    let (media_w, should_push_down) = if post.has_file() {
        let (tw, th) = match (post.tn_w, post.tn_h, post.w, post.h) {
            (_, _, Some(w), Some(h)) if spec.is_expanded_media && w > 0 && h > 0 => {
                (w as f32, h as f32)
            }
            (Some(tw), Some(th), _, _) if tw > 0 && th > 0 => (tw as f32, th as f32),
            (_, _, Some(w), Some(h)) if w > 0 && h > 0 => (w as f32, h as f32),
            _ => (spec.max_thumb_box, spec.max_thumb_box * 0.75),
        };
        if spec.is_expanded_media {
            let max_exp_w = (max_inner - 20.0).max(200.0);
            let scale_f = (max_exp_w / tw.max(1.0)).min(700.0 / th.max(1.0)).min(1.0);
            ((tw * scale_f).max(48.0), true)
        } else {
            let scale_f = (spec.max_thumb_box / tw.max(1.0))
                .min(spec.max_thumb_box / th.max(1.0))
                .min(1.0);
            let w = (tw * scale_f).max(48.0);
            (w, w > max_inner * 0.45)
        }
    } else {
        (0.0, false)
    };

    // 4. Right column natural width
    let col_gap = if spec.is_compact { 6.0 } else { 8.0 };
    let avail_right_w = if post.has_file() && !should_push_down {
        (max_inner - media_w - col_gap).max(120.0)
    } else {
        max_inner
    };

    let sub_w = if !spec.is_compact
        && let Some(sub) = post.clean_sub()
        && !sub.is_empty()
    {
        measure_exact_text_size(&sub, s_sub, avail_right_w).width
    } else {
        0.0
    };

    let replies_w = if spec.replies_count > 0 {
        (spec.replies_count as f32 * 86.0).min(avail_right_w)
    } else {
        0.0
    };

    let com_w = if post.com.is_some() {
        let owned_clean;
        let clean_str = if let Some(c) = spec.clean_comment {
            c
        } else {
            owned_clean = post.clean_com().unwrap_or_default();
            &owned_clean
        };
        if clean_str.is_empty() {
            0.0
        } else {
            measure_exact_text_size(clean_str, s_body, avail_right_w).width + 6.0
        }
    } else {
        0.0
    };

    let right_col_w = sub_w.max(replies_w).max(com_w);
    let body_w = if post.has_file() {
        if should_push_down {
            media_w.max(right_col_w)
        } else if right_col_w > 0.0 {
            media_w + col_gap + right_col_w
        } else {
            media_w
        }
    } else {
        right_col_w
    };

    let inner_w = header_w
        .max(file_info_w)
        .max(body_w)
        .max(spec.min_inner_width);
    (spec.horizontal_padding + inner_w)
        .ceil()
        .clamp(200.0, max_outer)
}

/// Resolves the `Length` and effective outer pixel width for a `PostCard` according to `ctx.post_card_width_mode`
/// and `ctx.post_card_max_width`.
pub fn resolve_post_card_width(
    ctx: ViewContext<'_, '_>,
    available_stream_width: f32,
    spec: &PostCardWidthSpec<'_>,
) -> (Length, f32) {
    let avail = available_stream_width.max(200.0);
    let max_outer = ctx.effective_max_card_width(avail);
    match ctx.post_card_width_mode {
        PostCardWidthMode::Expand => (Length::Fill, avail),
        PostCardWidthMode::Fixed => {
            if ctx.post_card_max_width > 0.0 {
                (Length::Fixed(max_outer), max_outer)
            } else {
                (Length::Fill, avail)
            }
        }
        PostCardWidthMode::Tight => {
            let tight_w = compute_natural_post_card_width(&PostCardWidthSpec {
                max_outer_width: max_outer,
                ..*spec
            });
            (Length::Fixed(tight_w), tight_w)
        }
    }
}
