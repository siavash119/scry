use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::RwLock;

use iced::Widget;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, image, mouse_area, row, text, Id};
use iced::{Alignment, ContentFit, Element, Length};

use bough_iced::theme::{AppPalette, contrast_text_on_color, contrast_text_on_highlight};
use crate::gui::components::rich_comment::{measure_exact_text_height, measure_exact_text_size};
use crate::gui::components::ViewContext;
use crate::gui::media::{calculate_thumbnail_size, compute_thumbnail_pixel_dims};
use crate::model::api::post::Post;
use crate::model::session::{StreamIndexData, StreamPostRef, TabSession as ModelTabSession};
use crate::model::settings::PostCardWidthMode;

/// Base minimum horizontal width (in logical pixels at `1.0x` font scale) required to keep
/// post body text side-by-side to the right of an inline-expanded image.
pub const MIN_SIDE_BY_SIDE_TEXT_WIDTH: f32 = 300.0;

/// Effective minimum horizontal width required to keep post body text side-by-side next to an
/// expanded image, scaled upward when `font_scale > 1.0`.
pub fn min_side_by_side_text_width(font_scale: f32) -> f32 {
    MIN_SIDE_BY_SIDE_TEXT_WIDTH * font_scale.clamp(0.5, 3.0).max(1.0)
}

/// Computes the exact `(width, height)` bounding box for an inline-expanded image
/// fitted with `scale <= 1.0` inside `(available_w, available_h)`.
pub fn compute_fitted_expanded_image_dims(
    w: u32,
    h: u32,
    available_w: f32,
    available_h: f32,
) -> (f32, f32) {
    let wf = (w as f32).max(1.0);
    let hf = (h as f32).max(1.0);
    let scale = (available_w / wf).min(available_h / hf).min(1.0);
    ((wf * scale).round().max(1.0), (hf * scale).round().max(1.0))
}

/// Returns `true` when an inline-expanded image leaves less horizontal width than the
/// readable text threshold, meaning the post body should stack vertically below the image.
pub fn should_push_down_expanded_media(
    available_inner_width: f32,
    expanded_media_width: f32,
    col_gap: f32,
    font_scale: f32,
    extra_min_text_width: f32,
) -> bool {
    let remaining_text_w = available_inner_width - expanded_media_width - col_gap;
    let required_w = min_side_by_side_text_width(font_scale).max(extra_min_text_width);
    remaining_text_w < required_w
}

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

/// Layout bounds used to size an expanded image and decide whether post body text
/// stays side-by-side on the right or pushes underneath the expanded image.
#[derive(Debug, Clone, Copy)]
pub struct PostMediaLayoutConfig {
    pub max_inner_width: f32,
    pub max_expanded_height: f32,
    pub col_gap: f32,
    pub extra_min_text_width: f32,
}

/// Builds media display widgets (thumbnail, expanded image/gif/video, file info line)
/// for a post in a thread, merged container, or board view using default root-card bounds.
pub fn build_thread_post_media<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    board_code: &'a str,
    thread_no: u64,
    post: &Post,
    current_path: &[u64],
    on_toggle_media: Message,
    on_open_external: Option<Message>,
) -> (Option<Element<'a, Message>>, Option<Element<'a, Message>>, bool) {
    let avail_stream_w = (ctx.viewport_width - 24.0).max(200.0);
    let max_card_outer_w = ctx.effective_max_card_width(avail_stream_w);
    let max_inner_width = (max_card_outer_w - 16.0)
        .min(ctx.viewport_width - 40.0)
        .max(160.0);
    let max_expanded_height = (ctx.viewport_height - 140.0).max(200.0);
    let (file_info, media, should_push_down, _) = build_thread_post_media_configured(
        ctx,
        board_code,
        thread_no,
        post,
        current_path,
        on_toggle_media,
        on_open_external,
        PostMediaLayoutConfig {
            max_inner_width,
            max_expanded_height,
            col_gap: 8.0,
            extra_min_text_width: 0.0,
        },
    );
    (file_info, media, should_push_down)
}

/// Return tuple `(file_info, media_widget, should_push_down, resolved_dims)` for [`build_thread_post_media_configured`].
pub type PostMediaConfiguredOutput<'a, Message> = (
    Option<Element<'a, Message>>,
    Option<Element<'a, Message>>,
    bool,
    Option<(u32, u32)>,
);

/// Builds media display widgets (thumbnail, expanded image/gif/video, file info line)
/// with explicit card layout constraints, returning `(file_info, media_widget, should_push_down, resolved_dims)`.
#[allow(clippy::too_many_arguments)]
pub fn build_thread_post_media_configured<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    board_code: &'a str,
    thread_no: u64,
    post: &Post,
    current_path: &[u64],
    on_toggle_media: Message,
    on_open_external: Option<Message>,
    layout_cfg: PostMediaLayoutConfig,
) -> PostMediaConfiguredOutput<'a, Message> {
    if !post.has_file() {
        return (None, None, false, None);
    }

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
    let is_gif = post
        .ext
        .as_deref()
        .map(|e| e.eq_ignore_ascii_case(".gif"))
        .unwrap_or(false);

    let file_info = text(format!("📁 {}{} ({})", fname, ext, dim))
        .size(11)
        .color(palette.text_muted);

    let available_w = layout_cfg.max_inner_width.max(160.0);
    let available_h = layout_cfg.max_expanded_height.max(200.0);
    let natural_dims = post.w.zip(post.h).filter(|&(w, h)| w > 0 && h > 0);
    let mut resolved_dims = natural_dims;

    let p = *palette;
    let resolve_thumb = || {
        ctx.client
            .resolve_thread_thumbnail(ctx.archive, board_code, thread_no, post)
            .or_else(|| ctx.client.resolve_board_thumbnail(ctx.archive, board_code, post))
    };

    let media_widget: Element<'a, Message> = if is_video {
        let (t_w, t_h) =
            calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, max_thumbnail_size);
        let thumb_content: Element<'a, Message> = if let Some(thumb_path) = resolve_thumb() {
            image(ctx.media.resolve_handle(&thumb_path))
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
            text(
                if post
                    .ext
                    .as_deref()
                    .map(|e| e.eq_ignore_ascii_case(".mp4"))
                    .unwrap_or(false)
                {
                    "▶ MP4"
                } else {
                    "▶ WEBM"
                },
            )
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
        let local_path = ctx
            .client
            .resolve_thread_media(ctx.archive, board_code, thread_no, post);

        if is_gif {
            if let Some(handle) = local_path
                .as_ref()
                .and_then(|path| ctx.media.gif_frame_handle(path))
            {
                if resolved_dims.is_none() {
                    resolved_dims = crate::gui::media::handle_pixel_dimensions(&handle);
                }
                let gif_img = bough_iced::media::AspectFittedImage::new(
                    handle,
                    available_w,
                    Some(available_h),
                )
                .natural_size(natural_dims)
                .thumbnail_fallback(false);

                let btn = button(gif_img)
                    .on_press(on_toggle_media)
                    .padding(0)
                    .style(|_theme, _status| iced::widget::button::Style::default());
                wrap_media_interactive(btn, on_open_external.clone())
            } else if let Some(thumb_path) = resolve_thumb() {
                let handle = ctx.media.resolve_handle(&thumb_path);
                if resolved_dims.is_none() {
                    resolved_dims = crate::gui::media::handle_pixel_dimensions(&handle);
                }
                let img_widget = bough_iced::media::AspectFittedImage::new(
                    handle,
                    available_w,
                    Some(available_h),
                )
                .natural_size(natural_dims)
                .thumbnail_fallback(true);

                let btn = button(img_widget)
                    .on_press(on_toggle_media)
                    .padding(0)
                    .style(|_theme, _status| iced::widget::button::Style::default());
                wrap_media_interactive(btn, on_open_external.clone())
            } else {
                let placeholder = bough_iced::media::AspectFittedImage::new(
                    crate::gui::media::fallback_transparent_handle(),
                    available_w,
                    Some(available_h),
                )
                .natural_size(natural_dims)
                .thumbnail_fallback(true);
                let btn = button(placeholder)
                    .on_press(on_toggle_media)
                    .padding(0)
                    .style(|_theme, _status| iced::widget::button::Style::default());
                wrap_media_interactive(btn, on_open_external.clone())
            }
        } else if let Some(path) = local_path {
            let handle = ctx.media.resolve_handle(&path);
            if resolved_dims.is_none() {
                resolved_dims = ctx
                    .media
                    .resolve_full_dimensions(&path)
                    .or_else(|| crate::gui::media::handle_pixel_dimensions(&handle));
            }
            let full_img = bough_iced::media::AspectFittedImage::new(
                handle,
                available_w,
                Some(available_h),
            )
            .natural_size(natural_dims)
            .thumbnail_fallback(false)
            .media_source(ctx.media, path, ctx.image_scaling_mode, ctx.scale_factor);

            let btn = button(full_img)
                .on_press(on_toggle_media)
                .padding(0)
                .style(|_theme, _status| iced::widget::button::Style::default());
            wrap_media_interactive(btn, on_open_external.clone())
        } else if let Some(thumb_path) = resolve_thumb() {
            let handle = ctx.media.resolve_handle(&thumb_path);
            if resolved_dims.is_none() {
                resolved_dims = crate::gui::media::handle_pixel_dimensions(&handle);
            }
            let img_widget = bough_iced::media::AspectFittedImage::new(
                handle,
                available_w,
                Some(available_h),
            )
            .natural_size(natural_dims)
            .thumbnail_fallback(true);

            let btn = button(img_widget)
                .on_press(on_toggle_media)
                .padding(0)
                .style(|_theme, _status| iced::widget::button::Style::default());
            wrap_media_interactive(btn, on_open_external.clone())
        } else {
            let placeholder = bough_iced::media::AspectFittedImage::new(
                crate::gui::media::fallback_transparent_handle(),
                available_w,
                Some(available_h),
            )
            .natural_size(natural_dims)
            .thumbnail_fallback(true);
            let btn = button(placeholder)
                .on_press(on_toggle_media)
                .padding(0)
                .style(|_theme, _status| iced::widget::button::Style::default());
            wrap_media_interactive(btn, on_open_external.clone())
        }
    } else if let Some(thumb_path) = resolve_thumb() {
        let (t_w, t_h) =
            calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, max_thumbnail_size);
        let img_widget = image(ctx.media.resolve_handle(&thumb_path))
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
        let (t_w, t_h) =
            calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, max_thumbnail_size);
        container(text("📷 Loading...").size(11).color(p.text_muted))
            .width(t_w)
            .height(t_h)
            .center_x(t_w)
            .center_y(t_h)
            .boxed()
    };

    let should_push_down = if is_expanded && !is_video {
        let expanded_media_w = if let Some((w, h)) = resolved_dims {
            compute_fitted_expanded_image_dims(w, h, available_w, available_h).0
        } else {
            available_w
        };
        should_push_down_expanded_media(
            available_w,
            expanded_media_w,
            layout_cfg.col_gap,
            ctx.font_scale,
            layout_cfg.extra_min_text_width,
        )
    } else {
        false
    };

    let media_with_id = container(media_widget)
        .id(post_media_id(current_path))
        .boxed();

    (
        Some(file_info.boxed()),
        Some(media_with_id),
        should_push_down,
        resolved_dims,
    )
}

/// A flexible, reusable PostCard builder that unifies post presentation across
/// board index cards, thread posts, reply posts, archive cards, and container merged streams.
pub struct PostCard<'p, 'a, Message> {
    post: &'p Post,
    flag_handle: Option<iced::widget::image::Handle>,
    idx: usize,
    palette: AppPalette,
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
    pub fn new(post: &'p Post, idx: usize, palette: &AppPalette) -> Self {
        Self {
            post,
            flag_handle: None,
            idx,
            palette: *palette,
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

    pub fn flag_from_ctx(mut self, ctx: ViewContext<'_, '_>) -> Self {
        if let Some(code) = &self.post.country {
            self.flag_handle = ctx.resolve_flag_handle(code);
        }
        self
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
        let p = self.palette;

        let mut header_row: iced::widget::Row<Element<'a, Message>> =
            row![].spacing(if is_compact { 6 } else { 8 }).align_y(Alignment::Center);

        if let Some(select_msg) = self.on_toggle_select {
            let is_sel = self.is_selected;
            let sel_btn = button(
                text(if is_sel { "✓" } else { "☐" })
                    .size(11)
                    .wrapping(Wrapping::None)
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
                    color: p.accent,
                    width: if is_sel { 1.0 } else { 0.0 },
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
            .wrapping(Wrapping::None)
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
            let you_pill = container(
                text("(You)")
                    .size(10)
                    .wrapping(Wrapping::None)
                    .color(p.text_primary),
            )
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
                container(
                    text("↩ (You)")
                        .size(10)
                        .wrapping(Wrapping::None)
                        .color(contrast_text_on_color(&p, p.accent_orange)),
                )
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
                container(
                    text("MATCH")
                        .size(10)
                        .wrapping(Wrapping::None)
                        .color(contrast_text_on_highlight(&p)),
                )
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
                container(
                    text("OP")
                        .size(11)
                        .wrapping(Wrapping::None)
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
                })
                .boxed(),
            );
        }

        if self.show_sticky_badge && self.post.is_sticky() {
            header_row = header_row.push(
                container(
                    text("📌 Sticky")
                        .size(11)
                        .wrapping(Wrapping::None)
                        .color(p.text_primary),
                )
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
                container(
                    text("🗑 Deleted")
                        .size(11)
                        .wrapping(Wrapping::None)
                        .color(p.text_primary),
                )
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
                self.flag_handle,
                code,
                self.post.country_name.as_deref(),
                &self.palette,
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
            header_row = header_row.push(
                text(trip.clone())
                    .size(s_body)
                    .wrapping(Wrapping::None)
                    .color(p.accent_green)
                    .boxed(),
            );
        }

        if let Some(now) = &self.post.now {
            header_row = header_row.push(
                text(now.clone())
                    .size(s_meta)
                    .wrapping(Wrapping::None)
                    .color(p.text_muted)
                    .boxed(),
            );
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
                button(
                    text("🗑")
                        .size(11)
                        .wrapping(Wrapping::None)
                        .color(p.text_muted),
                )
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
        let mut has_right_col_items = false;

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
            has_right_col_items = true;
        }

        if let Some(r_row) = self.replies_row {
            right_col = right_col.push(r_row);
            has_right_col_items = true;
        }

        if let Some(com) = self.comment {
            right_col = right_col.push(com);
            has_right_col_items = true;
        }

        if let Some(footer) = self.body_footer {
            right_col = right_col.push(footer);
            has_right_col_items = true;
        }

        if let Some(media) = self.media {
            if self.should_push_down {
                body_col = body_col.push(media);
                if has_right_col_items {
                    body_col = body_col.push(right_col.boxed());
                }
            } else if has_right_col_items {
                let body_row = row![media, right_col.boxed()]
                    .spacing(if is_compact { 6 } else { 8 })
                    .align_y(Alignment::Start);
                body_col = body_col.push(body_row.boxed());
            } else {
                body_col = body_col.push(media);
            }
        } else if has_right_col_items {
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

/// Describes an extra pill, badge, or button item in a post card header for exact single-row width measurement.
#[derive(Debug, Clone, Copy)]
pub struct HeaderItemSpec<'a> {
    pub label: &'a str,
    pub font_size: f32,
    pub horizontal_padding: f32,
}

/// Parameters describing a post card's content and chrome for exact horizontal width computation.
#[derive(Clone, Copy)]
pub struct PostCardWidthSpec<'a> {
    pub post: &'a Post,
    pub font_scale: f32,
    pub is_compact: bool,
    pub horizontal_padding: f32,
    pub max_outer_width: f32,
    pub max_stream_width: f32,
    pub max_expanded_height: f32,
    pub max_thumb_box: f32,
    pub is_expanded_media: bool,
    pub show_file_info: bool,
    pub replies_count: usize,
    pub clean_comment: Option<&'a str>,
    pub number_prefix: &'a str,
    pub has_number_button: bool,
    pub has_select_button: bool,
    pub has_delete_button: bool,
    pub is_you: bool,
    pub quotes_you: bool,
    pub is_matched: bool,
    pub show_op_badge: bool,
    pub show_sticky_badge: bool,
    pub show_deleted_badge: bool,
    pub leading_header_items: &'a [HeaderItemSpec<'a>],
    pub trailing_header_items: &'a [HeaderItemSpec<'a>],
    pub right_header_items: &'a [HeaderItemSpec<'a>],
    pub min_inner_width: f32,
    pub body_footer_min_width: f32,
}

/// Computes the exact single-row inner pixel width required to keep all header elements
/// of `spec` on a single horizontal row without wrapping.
pub fn compute_single_row_header_width(spec: &PostCardWidthSpec<'_>) -> f32 {
    let post = spec.post;
    let scale = spec.font_scale.clamp(0.5, 3.0);
    let s_body = ((if spec.is_compact { 11.0 } else { 13.0 }) * scale).round();
    let s_meta = ((if spec.is_compact { 10.0 } else { 12.0 }) * scale).round();
    let row_gap = if spec.is_compact { 6.0 } else { 8.0 };

    let mut left_count = 0usize;
    let mut left_sum = 0.0_f32;
    let mut push_left = |w: f32| {
        left_sum += w;
        left_count += 1;
    };

    if spec.has_select_button {
        let box_w = measure_exact_text_size("☐", 11.0, f32::INFINITY)
            .width
            .max(measure_exact_text_size("✓", 11.0, f32::INFINITY).width)
            .ceil();
        push_left(box_w + 8.0);
    }

    for item in spec.leading_header_items {
        let w = measure_exact_text_size(item.label, item.font_size, f32::INFINITY)
            .width
            .ceil()
            + item.horizontal_padding;
        push_left(w);
    }

    let num_str = format!("{}{}", spec.number_prefix, post.no);
    let num_w = measure_exact_text_size(&num_str, s_body, f32::INFINITY)
        .width
        .ceil()
        + if spec.has_number_button { 4.0 } else { 0.0 };
    push_left(num_w);

    let s_you_badge = 10.0_f32.max((9.0 * scale).round());
    if spec.is_you {
        let w = measure_exact_text_size("(You)", s_you_badge, f32::INFINITY)
            .width
            .ceil()
            + 10.0;
        push_left(w);
    } else if spec.quotes_you {
        let w = measure_exact_text_size("↩ (You)", s_you_badge, f32::INFINITY)
            .width
            .ceil()
            + 10.0;
        push_left(w);
    }

    if spec.is_matched {
        let w = measure_exact_text_size("MATCH", 10.0, f32::INFINITY)
            .width
            .ceil()
            + 10.0;
        push_left(w);
    }

    if spec.show_op_badge && post.is_op() {
        let w = measure_exact_text_size("OP", 11.0, f32::INFINITY)
            .width
            .ceil()
            + 12.0;
        push_left(w);
    }

    if spec.show_sticky_badge && post.is_sticky() {
        let w = measure_exact_text_size("📌 Sticky", 11.0, f32::INFINITY)
            .width
            .ceil()
            + 12.0;
        push_left(w);
    }

    if spec.show_deleted_badge && post.is_deleted() {
        let w = measure_exact_text_size("🗑 Deleted", 11.0, f32::INFINITY)
            .width
            .ceil()
            + 12.0;
        push_left(w);
    }

    if let Some(code) = &post.country {
        let emoji = crate::gui::components::country_code_to_emoji(code);
        let flag_w = measure_exact_text_size(&emoji, 13.0, f32::INFINITY)
            .width
            .ceil()
            .max(16.0);
        push_left(flag_w);
    }

    let name_w = measure_exact_text_size(&post.clean_name(), s_body, f32::INFINITY)
        .width
        .ceil();
    push_left(name_w);

    if let Some(trip) = &post.trip {
        let trip_w = measure_exact_text_size(trip, s_body, f32::INFINITY)
            .width
            .ceil();
        push_left(trip_w);
    }

    if let Some(now) = &post.now {
        let now_w = measure_exact_text_size(now, s_meta, f32::INFINITY)
            .width
            .ceil();
        push_left(now_w);
    }

    for item in spec.trailing_header_items {
        let w = measure_exact_text_size(item.label, item.font_size, f32::INFINITY)
            .width
            .ceil()
            + item.horizontal_padding;
        push_left(w);
    }

    let left_total = left_sum + (left_count.saturating_sub(1) as f32) * row_gap;

    let mut right_count = 0usize;
    let mut right_sum = 0.0_f32;
    let mut push_right = |w: f32| {
        right_sum += w;
        right_count += 1;
    };

    for item in spec.right_header_items {
        let w = measure_exact_text_size(item.label, item.font_size, f32::INFINITY)
            .width
            .ceil()
            + item.horizontal_padding;
        push_right(w);
    }

    if spec.has_delete_button && !post.is_deleted() && spec.is_you {
        let del_w = measure_exact_text_size("🗑", 11.0, f32::INFINITY)
            .width
            .ceil()
            + 8.0;
        push_right(del_w);
    }

    if right_count > 0 {
        let right_total = right_sum + ((right_count - 1) as f32) * 8.0;
        left_total + 8.0 + right_total + 4.0
    } else {
        left_total + 4.0
    }
}

/// Computes the exact natural outer width in pixels of a post card in `PostCardWidthMode::Tight`,
/// measuring the single-row header, file info line, media + `cosmic_text` wrapped subject/backlinks/comment,
/// and any extra children / footer minimum inner width. Body content is capped at `max_outer_width`,
/// while the card expands up to `max_stream_width` when needed to keep the post header on one row.
pub fn compute_natural_post_card_width(spec: &PostCardWidthSpec<'_>) -> f32 {
    let post = spec.post;
    let scale = spec.font_scale.clamp(0.5, 3.0);
    let s_body = ((if spec.is_compact { 11.0 } else { 13.0 }) * scale).round();
    let s_sub = (15.0 * scale).round();
    let max_body_outer = spec.max_outer_width.max(200.0);
    let max_stream_outer = if spec.max_stream_width > 0.0 {
        spec.max_stream_width.max(max_body_outer)
    } else {
        max_body_outer
    };
    let max_inner = (max_body_outer - spec.horizontal_padding).max(140.0);

    // 1. Single-row header natural width
    let header_w = compute_single_row_header_width(spec);

    // 2. File info natural width
    let file_info_w = if spec.show_file_info && post.has_file() {
        let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
        let ext = post.ext.as_deref().unwrap_or("");
        let file_label = format!(
            "📁 {}{} ({}x{})",
            fname,
            ext,
            post.w.unwrap_or(0),
            post.h.unwrap_or(0)
        );
        measure_exact_text_size(&file_label, 11.0, max_inner)
            .width
            .ceil()
            + 4.0
    } else {
        0.0
    };

    // 3. Media width and push-down status
    let col_gap = if spec.is_compact { 6.0 } else { 8.0 };
    let (media_w, should_push_down) = if post.has_file() {
        let is_exp_image = spec.is_expanded_media && !post.is_video();
        if is_exp_image {
            let (tw, th) = match (post.w, post.h, post.tn_w, post.tn_h) {
                (Some(w), Some(h), _, _) if w > 0 && h > 0 => (w, h),
                (_, _, Some(tw), Some(th)) if tw > 0 && th > 0 => (tw, th),
                _ => (
                    spec.max_thumb_box.round().max(1.0) as u32,
                    (spec.max_thumb_box * 0.75).round().max(1.0) as u32,
                ),
            };
            let max_exp_w = max_inner.max(160.0);
            let max_exp_h = if spec.max_expanded_height > 0.0 {
                spec.max_expanded_height.max(200.0)
            } else {
                800.0_f32
            };
            let (mw, _) = compute_fitted_expanded_image_dims(tw, th, max_exp_w, max_exp_h);
            let media_w = mw.max(48.0);
            let push_down = should_push_down_expanded_media(
                max_exp_w,
                media_w,
                col_gap,
                scale,
                spec.body_footer_min_width,
            );
            (media_w, push_down)
        } else {
            let (tw, _) = compute_thumbnail_pixel_dims(
                post.tn_w,
                post.tn_h,
                post.w,
                post.h,
                spec.max_thumb_box,
            );
            (tw.max(48.0), false)
        }
    } else {
        (0.0, false)
    };

    // 4. Right column natural width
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
        (46.0 + spec.replies_count as f32 * 68.0).min(avail_right_w)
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

    let footer_w = spec.body_footer_min_width.min(avail_right_w);
    let right_col_w = sub_w.max(replies_w).max(com_w).max(footer_w);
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

    let body_outer = (spec.horizontal_padding + file_info_w.max(body_w))
        .ceil()
        .clamp(200.0, max_body_outer);
    let header_and_children_outer = (spec.horizontal_padding + header_w.max(spec.min_inner_width))
        .ceil()
        .clamp(200.0, max_stream_outer);
    body_outer.max(header_and_children_outer)
}

/// Resolves the `Length` and effective outer pixel width for a `PostCard` according to `ctx.post_card_width_mode`
/// and `ctx.post_card_max_width`.
pub fn resolve_post_card_width(
    ctx: ViewContext<'_, '_>,
    available_stream_width: f32,
    spec: &PostCardWidthSpec<'_>,
) -> (Length, f32) {
    let avail = available_stream_width.max(200.0);
    let max_outer = if spec.max_outer_width > 0.0 {
        ctx.effective_max_card_width(avail)
            .min(spec.max_outer_width.max(200.0))
    } else {
        ctx.effective_max_card_width(avail)
    };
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
            let max_exp_h = if spec.max_expanded_height > 0.0 {
                spec.max_expanded_height
            } else {
                (ctx.viewport_height - 140.0).max(200.0)
            };
            let max_stream_w = if spec.max_stream_width > 0.0 {
                spec.max_stream_width.min(avail).max(200.0)
            } else {
                avail
            };
            let tight_w = compute_natural_post_card_width(&PostCardWidthSpec {
                max_outer_width: max_outer,
                max_stream_width: max_stream_w,
                max_expanded_height: max_exp_h,
                ..*spec
            });
            (Length::Fixed(tight_w), tight_w)
        }
    }
}

/// Measured widget heights and cumulative Y offsets populated directly by Iced's layout pass.
#[derive(Debug, Default, Clone)]
pub struct MeasuredPostLayoutCache {
    /// `(viewport_width_px, font_scale_pct, is_container, state_hash)` key; cleared when geometry or card-height-affecting state changes.
    pub geometry_key: (u32, u32, bool, u64),
    /// Exact layout-measured outer height for each root post `no`.
    pub card_heights: HashMap<u64, f32>,
    /// Exact layout-measured outer width for each root post `no`.
    pub card_widths: HashMap<u64, f32>,
    /// Exact layout-measured top Y coordinate within the scrollable content for each root post `no`.
    pub card_y_offsets: HashMap<u64, f32>,
    /// Total scrollable content height measured during the most recent layout pass.
    pub total_content_height: f32,
}

/// Computes the 4-tuple cache key `(viewport_width_px, font_scale_pct, is_container, state_hash)`
/// covering every state field that changes `PostCard` geometry.
pub fn layout_geometry_key_with_card_width(
    session: &ModelTabSession,
    viewport_width: f32,
    viewport_height: f32,
    is_container: bool,
    font_scale: f32,
    width_mode: PostCardWidthMode,
    max_card_width: f32,
) -> (u32, u32, bool, u64) {
    let vw = viewport_width.max(1.0).round() as u32;
    let fs = (font_scale.clamp(0.5, 3.0) * 100.0).round() as u32;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    session.expanded_media.hash(&mut hasher);
    session.nested_quotes.hash(&mut hasher);
    session.expanded_comments.hash(&mut hasher);
    session.you_posts.len().hash(&mut hasher);
    session.in_page_search_highlight.hash(&mut hasher);
    width_mode.hash(&mut hasher);
    (max_card_width.max(0.0).round() as u32).hash(&mut hasher);
    if !session.expanded_media.is_empty() {
        (viewport_height.max(1.0).round() as u32).hash(&mut hasher);
    }
    if let Some(ref dc) = session.delete_confirm {
        dc.post_no.hash(&mut hasher);
        dc.error.hash(&mut hasher);
    }
    (vw, fs, is_container, hasher.finish())
}

/// Computes a collision-free cache/tree key (`< u64::MAX - 16`, reserving sentinel spacer keys)
/// for a post card in a Thread (`post_no`) or Merged Container (`(board_code, post_no)`).
pub fn stream_item_cache_key(is_container: bool, board_code: &str, post_no: u64) -> u64 {
    if !is_container {
        return post_no.min(u64::MAX - 17);
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    board_code.hash(&mut hasher);
    post_no.hash(&mut hasher);
    hasher.finish().min(u64::MAX - 17)
}

/// Computes the exact `(outer_width, outer_height)` (when `exact_shaping == true`) or fast
/// zero-allocation arithmetic approximation (when `exact_shaping == false` for distant offscreen
/// posts in massive streams) for a stream `PostCard`.
#[allow(clippy::too_many_arguments)]
pub fn compute_stream_post_card_geometry(
    session: &ModelTabSession,
    item: &StreamPostRef<'_>,
    is_container: bool,
    stream_index: &StreamIndexData,
    font_scale: f32,
    viewport_width: f32,
    viewport_height: f32,
    width_mode: PostCardWidthMode,
    max_card_width: f32,
    is_matched: bool,
    exact_shaping: bool,
) -> (f32, f32) {
    let post = item.post;
    let scale = font_scale.clamp(0.5, 3.0);
    let s_body = (13.0 * scale).round();
    let s_sub = (15.0 * scale).round();
    let line_h = s_body * 1.3;
    let sub_line_h = s_sub * 1.3;

    let avail_stream_w = (viewport_width - 24.0).max(200.0);
    let max_outer_w = if matches!(width_mode, PostCardWidthMode::Expand) || max_card_width <= 0.0 {
        avail_stream_w
    } else {
        avail_stream_w.min(max_card_width.max(240.0))
    };

    let is_you = session.is_you_post(post.no);
    let quotes_you = session.quotes_you_post(post);
    let is_expanded_media = post.has_file()
        && session
            .expanded_media
            .iter()
            .any(|p| p.len() == 1 && p[0] == post.no);
    let max_thumb_box = if is_container { 175.0 } else { 200.0 };
    let max_exp_h = (viewport_height - 140.0).max(200.0);
    let replies_count = stream_index
        .replies_map
        .get(&post.no)
        .map_or(0, Vec::len);
    let clean_com = stream_index.clean_comments.get(&post.no).map(String::as_str);

    let card_outer_w = match width_mode {
        PostCardWidthMode::Expand => avail_stream_w,
        PostCardWidthMode::Fixed => max_outer_w,
        PostCardWidthMode::Tight => {
            if exact_shaping {
                let source_label = if is_container {
                    Some(format!("/{}/#{}", item.board_code, item.thread_no))
                } else {
                    None
                };
                let mut leading_items = Vec::new();
                if let Some(ref lbl) = source_label {
                    leading_items.push(HeaderItemSpec {
                        label: lbl,
                        font_size: 11.0,
                        horizontal_padding: 8.0,
                    });
                }
                compute_natural_post_card_width(&PostCardWidthSpec {
                    post,
                    font_scale,
                    is_compact: false,
                    horizontal_padding: 16.0,
                    max_outer_width: max_outer_w,
                    max_stream_width: avail_stream_w,
                    max_expanded_height: max_exp_h,
                    max_thumb_box,
                    is_expanded_media,
                    show_file_info: true,
                    replies_count,
                    clean_comment: clean_com,
                    number_prefix: "#",
                    has_number_button: true,
                    has_select_button: true,
                    has_delete_button: true,
                    is_you,
                    quotes_you,
                    is_matched,
                    show_op_badge: true,
                    show_sticky_badge: true,
                    show_deleted_badge: true,
                    leading_header_items: &leading_items,
                    trailing_header_items: &[],
                    right_header_items: &[],
                    min_inner_width: 0.0,
                    body_footer_min_width: 0.0,
                })
            } else {
                max_outer_w
            }
        }
    };

    let max_card_inner_w = (max_outer_w - 16.0).min(viewport_width - 40.0).max(160.0);
    let inner_width = (card_outer_w - 16.0).max(160.0);

    let has_tall_badge = post.is_op() || post.is_sticky() || post.is_deleted();
    let has_you_badge = is_you || quotes_you || is_matched;
    let mut header_row_h = line_h.max(17.0);
    if has_tall_badge {
        header_row_h = header_row_h.max(18.5);
    }
    if has_you_badge || is_container {
        header_row_h = header_row_h.max(17.5);
    }
    let mut top_header_col_h = header_row_h;
    if post.has_file() {
        let file_info_h = if exact_shaping {
            let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
            let ext = post.ext.as_deref().unwrap_or("");
            let file_label = format!(
                "📁 {}{} ({}x{})",
                fname,
                ext,
                post.w.unwrap_or(0),
                post.h.unwrap_or(0)
            );
            measure_exact_text_height(&file_label, 11.0, inner_width).max(16.0)
        } else {
            16.0
        };
        top_header_col_h += 2.0 + file_info_h;
    }

    let is_exp_image = is_expanded_media && !post.is_video();
    let (media_w, media_h) = if post.has_file() {
        if is_exp_image {
            let (tw, th) = match (post.w, post.h, post.tn_w, post.tn_h) {
                (Some(w), Some(h), _, _) if w > 0 && h > 0 => (w, h),
                (_, _, Some(tw), Some(th)) if tw > 0 && th > 0 => (tw, th),
                _ => (
                    max_thumb_box.round().max(1.0) as u32,
                    (max_thumb_box * 0.75).round().max(1.0) as u32,
                ),
            };
            compute_fitted_expanded_image_dims(tw, th, max_card_inner_w, max_exp_h)
        } else {
            let (tw, th) =
                compute_thumbnail_pixel_dims(post.tn_w, post.tn_h, post.w, post.h, max_thumb_box);
            let h = th + if post.is_video() { 22.3 } else { 0.0 };
            (tw, h)
        }
    } else {
        (0.0, 0.0)
    };

    let should_push_down = is_exp_image
        && should_push_down_expanded_media(max_card_inner_w, media_w, 8.0, scale, 0.0);
    let right_col_width = if post.has_file() && !should_push_down {
        (inner_width - media_w - 8.0).max(40.0)
    } else {
        inner_width
    };

    let mut right_col_items = 0usize;
    let mut right_col_h = 0.0f32;

    if let Some(sub) = post.clean_sub()
        && !sub.is_empty()
    {
        let h = if exact_shaping {
            measure_exact_text_height(&sub, s_sub, right_col_width).max(sub_line_h)
        } else {
            let approx_chars = (right_col_width / (s_sub * 0.55)).max(12.0);
            let lines = ((sub.chars().count() as f32) / approx_chars).ceil().max(1.0);
            lines * sub_line_h
        };
        right_col_h += h;
        right_col_items += 1;
    }

    if let Some(replies) = stream_index.replies_map.get(&post.no)
        && !replies.is_empty()
    {
        let (label_size, sample_pill_size, you_extra_w) = if exact_shaping {
            let lbl = measure_exact_text_size("Replies:", 11.0, right_col_width);
            let sample =
                measure_exact_text_size(&format!(">>{}", replies[0]), 11.0, right_col_width);
            let you_w = if session.you_posts.is_empty() {
                0.0
            } else {
                measure_exact_text_size(" (You)", 11.0, right_col_width).width
            };
            (lbl, sample, you_w)
        } else {
            (
                iced::Size::new(45.0, 14.3),
                iced::Size::new(54.0, 14.3),
                34.0,
            )
        };
        let pill_h = (sample_pill_size.height + 2.0).max(label_size.height);
        let base_pill_w = sample_pill_size.width + 8.0;
        let mut row_x = label_size.width;
        let mut rows = 1usize;
        for &r_no in replies {
            let pw = base_pill_w
                + if session.you_posts.contains_key(&r_no) {
                    you_extra_w
                } else {
                    0.0
                };
            if row_x > 0.0 && row_x + 6.0 + pw > right_col_width {
                rows += 1;
                row_x = pw;
            } else {
                row_x = if row_x > 0.0 { row_x + 6.0 + pw } else { pw };
            }
        }
        let rows_f = rows as f32;
        right_col_h += rows_f * pill_h + (rows_f - 1.0).max(0.0) * 4.0;
        right_col_items += 1;
    }

    if post.com.is_some() {
        let clean = clean_com.unwrap_or("");
        let text_h = if clean.is_empty() {
            line_h
        } else if exact_shaping {
            measure_exact_text_height(clean, s_body, right_col_width).max(line_h)
        } else {
            let approx_chars = (right_col_width / (s_body * 0.54)).max(12.0) as usize;
            let mut total_lines = 0usize;
            for line in clean.split('\n') {
                let len = line.len();
                total_lines += if len == 0 {
                    1
                } else {
                    len.div_ceil(approx_chars)
                };
            }
            (total_lines.max(1) as f32) * line_h
        };
        right_col_h += text_h + 2.0;
        right_col_items += 1;
    }

    if right_col_items > 1 {
        right_col_h += ((right_col_items - 1) as f32) * 4.0;
    }

    let body_h = if post.has_file() {
        if should_push_down {
            if right_col_items > 0 {
                media_h + 6.0 + right_col_h
            } else {
                media_h
            }
        } else {
            media_h.max(right_col_h)
        }
    } else {
        right_col_h
    };

    let mut card_col_h = top_header_col_h;
    let mut card_col_items = 1usize;
    if post.has_file() || right_col_items > 0 {
        card_col_h += body_h;
        card_col_items += 1;
    }

    let nested_children_count = session
        .nested_quotes
        .iter()
        .filter(|(path, _)| path.first().copied() == Some(post.no))
        .count();
    if nested_children_count > 0 {
        card_col_h += (nested_children_count as f32) * 165.0;
        card_col_items += 1;
    }

    if session
        .delete_confirm
        .as_ref()
        .is_some_and(|dc| dc.post_no == post.no)
    {
        card_col_h += 44.0;
        card_col_items += 1;
    }

    if card_col_items > 1 {
        card_col_h += ((card_col_items - 1) as f32) * 6.0;
    }
    (card_outer_w, 16.0 + card_col_h)
}

/// Estimates (or reads from `cache` when `guard.geometry_key == expected_key`) the outer height
/// of a `PostCard` in the stream, honoring `width_mode` and `max_card_width`.
#[allow(clippy::too_many_arguments)]
pub fn estimate_post_card_height(
    session: &ModelTabSession,
    cache: &RwLock<MeasuredPostLayoutCache>,
    item: &StreamPostRef<'_>,
    is_container: bool,
    stream_index: &StreamIndexData,
    font_scale: f32,
    viewport_width: f32,
    viewport_height: f32,
    width_mode: PostCardWidthMode,
    max_card_width: f32,
) -> f32 {
    let vw = if viewport_width > 120.0 {
        viewport_width
    } else if session.viewport_width > 120.0 {
        session.viewport_width
    } else {
        900.0
    };
    let vh = if viewport_height > 120.0 {
        viewport_height
    } else if session.viewport_height > 120.0 {
        session.viewport_height
    } else {
        700.0
    };
    let expected_key = layout_geometry_key_with_card_width(
        session,
        vw,
        vh,
        is_container,
        font_scale,
        width_mode,
        max_card_width,
    );
    let cache_key = stream_item_cache_key(is_container, item.board_code, item.post.no);
    if let Ok(guard) = cache.read()
        && guard.geometry_key == expected_key
        && let Some(&measured_h) = guard.card_heights.get(&cache_key)
    {
        return measured_h;
    }

    let total_stream_len = stream_index.post_index_by_no.len();
    let near_focus = item.index.abs_diff(session.focused_idx) <= 64;
    let exact_shaping = total_stream_len <= 220 || near_focus;

    let (w, h) = compute_stream_post_card_geometry(
        session,
        item,
        is_container,
        stream_index,
        font_scale,
        vw,
        vh,
        width_mode,
        max_card_width,
        false,
        exact_shaping,
    );

    if exact_shaping && let Ok(mut guard) = cache.write() {
        if guard.geometry_key != expected_key {
            guard.geometry_key = expected_key;
            guard.card_heights.clear();
            guard.card_widths.clear();
            guard.card_y_offsets.clear();
            guard.total_content_height = 0.0;
        }
        guard.card_heights.insert(cache_key, h);
        guard.card_widths.insert(cache_key, w);
    }

    h
}
