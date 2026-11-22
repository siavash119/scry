use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::sync::RwLock;

use bough_core::MediaExpansionMode;
use bough_iced::media::{CardMedia, CardMediaKind};
pub use bough_iced::media::{
    MIN_SIDE_BY_SIDE_TEXT_WIDTH, compute_fitted_expanded_image_dims, min_side_by_side_text_width,
    should_push_down_expanded_media,
};
use bough_iced::theme::{AppPalette, contrast_text_on_color};
use bough_iced::{
    CardMediaSpec, UniversalCard, UniversalCardSpec, WrappedPillsSpec,
    compute_universal_card_geometry, compute_universal_card_width, measure_exact_text_size,
};
use iced::Widget;
use iced::widget::text::Wrapping;
use iced::widget::{Id, button, container, text};
use iced::{Element, Length, Padding};

use crate::gui::components::ViewContext;
use crate::model::api::post::Post;
use crate::model::session::{StreamIndexData, StreamPostRef, TabSession as ModelTabSession};
use crate::model::settings::PostCardWidthMode;

/// Unique widget ID for a post's media element to allow accurate viewport targeting and auto-scrolling.
pub fn post_media_id(path: &[u64]) -> Id {
    let path_str = path
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("_");
    Id::from(format!("post_media_{}", path_str))
}

/// Unique widget ID for a post's `[1:1]` / `[Fit]` media zoom button.
pub fn post_media_zoom_id(path: &[u64]) -> Id {
    let path_str = path
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("_");
    Id::from(format!("post_media_zoom_{}", path_str))
}

/// Unique widget ID for a post's media-scoped horizontal `Scrollable` in `1:1` full-resolution mode.
pub fn post_media_hscroll_id(path: &[u64]) -> Id {
    let path_str = path
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("_");
    Id::from(format!("post_media_hscroll_{}", path_str))
}

/// Unique widget ID for a `(You)` post's `🗑` delete button container.
pub fn post_delete_button_id(post_no: u64) -> Id {
    Id::from(format!("post_delete_btn_{}", post_no))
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

/// Return tuple `(file_info, media_widget, should_push_down, resolved_dims)` for [`build_thread_post_media_configured`].
pub type PostMediaConfiguredOutput<'a, Message> = (
    Option<Element<'a, Message>>,
    Option<Element<'a, Message>>,
    bool,
    Option<(u32, u32)>,
);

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
        PostMediaRequest {
            board_code,
            thread_no,
            post,
            current_path,
            expansion_mode: ctx.tab_state.media_expansion_mode_at_path(current_path),
            on_toggle_media: Some(on_toggle_media),
            on_toggle_zoom: None,
            on_open_external,
            layout: PostMediaLayoutConfig {
                max_inner_width,
                max_expanded_height,
                col_gap: 12.0,
                extra_min_text_width: 0.0,
            },
        },
    );
    (file_info, media, should_push_down)
}

/// Request parameters for [`configure_post_card_media`], [`build_thread_post_media_configured`],
/// and [`build_thread_post_media_with_zoom`].
pub struct PostMediaRequest<'p, Message> {
    pub board_code: &'p str,
    pub thread_no: u64,
    pub post: &'p Post,
    pub current_path: &'p [u64],
    pub expansion_mode: MediaExpansionMode,
    pub on_toggle_media: Option<Message>,
    pub on_toggle_zoom: Option<Message>,
    pub on_open_external: Option<Message>,
    pub layout: PostMediaLayoutConfig,
}

/// Builds media display widgets (thumbnail, expanded image/gif/video, file info line)
/// with explicit card layout constraints, delegating to [`bough_iced::media::CardMedia`].
pub fn build_thread_post_media_configured<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    mut req: PostMediaRequest<'_, Message>,
) -> PostMediaConfiguredOutput<'a, Message> {
    req.on_toggle_zoom = None;
    build_thread_post_media_with_zoom(ctx, req)
}

/// Builds media display widgets backed by [`bough_iced::media::CardMedia`], supporting explicit
/// [`MediaExpansionMode`] (`Thumbnail`, `Fit`, `FullResolution`), optional `[1:1]` / `[Fit]` +
/// `Shift+Click` zoom callbacks, and crisp [`bough_core::ImageScalingMode`] rendering.
pub fn build_thread_post_media_with_zoom<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    req: PostMediaRequest<'_, Message>,
) -> PostMediaConfiguredOutput<'a, Message> {
    if !req.post.has_file() {
        return (None, None, false, None);
    }

    let scale = ctx.font_scale.clamp(0.5, 3.0);
    let file_info = text(post_file_info_text(req.post))
        .size((11.0 * scale).round())
        .color(ctx.palette.text_muted)
        .boxed();

    let card_media = configure_post_card_media(ctx, req);
    let built = card_media.build(ctx.media, ctx.palette);
    (
        Some(file_info),
        Some(built.element),
        built.should_push_down,
        built.resolved_dims,
    )
}

/// Configures a [`bough_iced::media::CardMedia`] builder for `req.post` so callers can either render
/// via [`CardMedia::build`] or obtain pixel-exact [`CardMediaSpec`] via [`CardMedia::resolve_spec`].
pub fn configure_post_card_media<Message>(
    ctx: ViewContext<'_, '_>,
    req: PostMediaRequest<'_, Message>,
) -> CardMedia<Message> {
    let post = req.post;
    let board_code = req.board_code;
    let thread_no = req.thread_no;
    let current_path = req.current_path;
    let expansion_mode = req.expansion_mode;
    let layout_cfg = req.layout;
    let is_video = post.is_video();
    let is_gif = post
        .ext
        .as_deref()
        .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
    let kind = if is_video {
        let badge_label = if post
            .ext
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case(".mp4"))
        {
            "▶ MP4".to_string()
        } else {
            "▶ WEBM".to_string()
        };
        CardMediaKind::Video { badge_label }
    } else if is_gif {
        CardMediaKind::AnimatedGif
    } else {
        CardMediaKind::StaticImage
    };

    let thumb_key = ctx
        .client
        .resolve_thread_thumbnail(ctx.archive, board_code, thread_no, post)
        .or_else(|| ctx.client.resolve_board_thumbnail(ctx.archive, board_code, post));
    let full_key = if expansion_mode.is_expanded() && !is_video {
        ctx.client
            .resolve_thread_media(ctx.archive, board_code, thread_no, post)
    } else {
        None
    };

    let tn_dims = post.tn_w.zip(post.tn_h).filter(|&(w, h)| w > 0 && h > 0);
    let natural_dims = post.w.zip(post.h).filter(|&(w, h)| w > 0 && h > 0);

    CardMedia::new()
        .id(post_media_id(current_path))
        .zoom_button_id(post_media_zoom_id(current_path))
        .hscroll_id(post_media_hscroll_id(current_path))
        .thumbnail_maybe(thumb_key)
        .full_media_maybe(full_key)
        .thumbnail_dims(tn_dims)
        .natural_dims(natural_dims)
        .kind(kind)
        .expansion_mode(expansion_mode)
        .max_thumbnail_box(ctx.max_thumbnail_size)
        .layout_bounds(
            layout_cfg.max_inner_width.max(160.0),
            layout_cfg.max_expanded_height.max(200.0),
        )
        .col_gap(layout_cfg.col_gap)
        .font_scale(ctx.font_scale)
        .extra_min_text_width(layout_cfg.extra_min_text_width)
        .image_scaling_mode(ctx.image_scaling_mode)
        .scale_factor(ctx.scale_factor)
        .modifiers(ctx.modifiers)
        .on_toggle_maybe(req.on_toggle_media)
        .on_toggle_zoom_maybe(req.on_toggle_zoom)
        .on_secondary_press_maybe(req.on_open_external)
}

/// Imageboard post card specialization delegating structural card layout, alternating backgrounds,
/// `body_id` split-padding, semantic borders, and mouse interaction to [`bough_iced::UniversalCard`].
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
    number_prefix: Cow<'a, str>,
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
    padding: Padding,
    card_width: Length,
    on_press: Option<Message>,
    on_middle_press: Option<Message>,
    show_op_badge: bool,
    show_sticky_badge: bool,
    show_deleted_badge: bool,
    is_you: bool,
    quotes_you: bool,
    is_selected: bool,
    for_screenshot: bool,
    show_subject_when_compact: bool,
    on_toggle_select: Option<Message>,
    on_number_click: Option<Message>,
    on_number_right_click: Option<Message>,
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
            number_prefix: Cow::Borrowed("#"),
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
            for_screenshot: false,
            show_subject_when_compact: false,
            on_toggle_select: None,
            on_number_click: None,
            on_number_right_click: None,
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

    pub fn number_prefix(mut self, prefix: impl Into<Cow<'a, str>>) -> Self {
        self.number_prefix = prefix.into();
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

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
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

    pub fn on_number_right_click(mut self, msg: Message) -> Self {
        self.on_number_right_click = Some(msg);
        self
    }

    pub fn for_screenshot(mut self, for_screenshot: bool) -> Self {
        self.for_screenshot = for_screenshot;
        self
    }

    pub fn show_subject_when_compact(mut self, show: bool) -> Self {
        self.show_subject_when_compact = show;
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
        let s_meta = ((if is_compact { 10.0 } else { 12.0 }) * scale).round();
        let p = self.palette;

        let semantic_border = if self.is_you {
            Some((p.accent_green, 2.0))
        } else if self.quotes_you {
            Some((p.accent_orange, 2.0))
        } else {
            None
        };

        let is_focused = !self.for_screenshot && self.is_focused;
        let is_matched = !self.for_screenshot && self.is_matched;
        let mut card = UniversalCard::new(self.idx, &p)
            .compact(is_compact)
            .padding(self.padding)
            .width(self.card_width)
            .font_scale(scale)
            .focused(is_focused)
            .matched(is_matched)
            .semantic_border(semantic_border)
            .background_override(self.background_override)
            .on_press_maybe((!self.for_screenshot).then_some(self.on_press).flatten())
            .on_middle_press_maybe((!self.for_screenshot).then_some(self.on_middle_press).flatten());

        if let Some(cid) = self.card_id {
            card = card.id(cid);
        }
        if let Some(bid) = self.body_id {
            card = card.body_id(bid);
        }

        if !self.for_screenshot
            && let Some(select_msg) = self.on_toggle_select
        {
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
            .on_press(select_msg)
            .boxed();
            card = card.push_header_item(sel_btn);
        }

        for item in self.leading_header_items {
            card = card.push_header_item(item);
        }

        let num_color = self.number_color_override.unwrap_or(if is_focused {
            p.accent
        } else {
            p.text_primary
        });
        let post_num_text = text(format!("{}{}", self.number_prefix, self.post.display_no()))
            .size(s_body)
            .wrapping(Wrapping::None)
            .color(num_color);
        let post_num_widget: Element<'a, Message> = if !self.for_screenshot
            && (self.on_number_click.is_some() || self.on_number_right_click.is_some())
        {
            let inner: Element<'a, Message> = if let Some(quote_msg) = self.on_number_click {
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
            if let Some(right_msg) = self.on_number_right_click {
                iced::widget::mouse_area(inner)
                    .on_right_press(right_msg)
                    .interaction(iced::mouse::Interaction::Pointer)
                    .boxed()
            } else {
                inner
            }
        } else {
            post_num_text.boxed()
        };
        card = card.push_header_item(post_num_widget);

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
            if let Some(toggle_msg) = self.on_toggle_you {
                card = card.push_header_item(
                    button(you_pill)
                        .padding(0)
                        .style(|_t, _s| button::Style::default())
                        .on_press(toggle_msg)
                        .boxed(),
                );
            } else {
                card = card.push_header_item(you_pill.boxed());
            }
        } else if self.quotes_you {
            card = card.push_header_item(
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

        if self.show_op_badge && self.post.is_op() {
            card = card.push_header_item(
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
            card = card.push_header_item(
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

        if self.post.is_archive_subpost() {
            card = card.push_header_item(
                container(
                    text("Archive")
                        .size(11)
                        .wrapping(Wrapping::None)
                        .color(p.accent),
                )
                .padding([2, 6])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_card_hover.into()),
                    border: iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
            );
        }

        if self.show_deleted_badge && self.post.is_deleted() {
            card = card.push_header_item(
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
            card = card.push_header_item(flag);
        }

        card = card.push_header_item(
            text(self.post.clean_name().to_string())
                .size(s_body)
                .color(p.text_secondary)
                .boxed(),
        );

        if let Some(trip) = &self.post.trip {
            card = card.push_header_item(
                text(trip.clone())
                    .size(s_body)
                    .wrapping(Wrapping::None)
                    .color(p.accent_green)
                    .boxed(),
            );
        }

        if let Some(now) = &self.post.now {
            card = card.push_header_item(
                text(now.clone())
                    .size(s_meta)
                    .wrapping(Wrapping::None)
                    .color(p.text_muted)
                    .boxed(),
            );
        }

        for item in self.trailing_header_items {
            card = card.push_header_item(item);
        }

        for item in self.right_header_items {
            card = card.push_right_header_item(item);
        }

        if !self.for_screenshot
            && let Some(del_msg) = self.on_delete_request
            && !self.post.is_deleted()
            && self.is_you
        {
            card = card.push_right_header_item(
                container(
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
                    .on_press(del_msg),
                )
                .id(post_delete_button_id(self.post.no))
                .boxed(),
            );
        }

        if let Some(del_bar) = self.delete_bar {
            card = card.push_sub_header(del_bar);
        }
        if let Some(f_info) = self.file_info {
            card = card.push_sub_header(f_info);
        }

        if let Some(media_el) = self.media {
            card = card.media(media_el, self.should_push_down);
        }

        if (!is_compact || self.show_subject_when_compact)
            && let Some(sub) = self.post.clean_sub()
            && !sub.is_empty()
        {
            card = card.heading(sub, self.subject_color_override);
        }

        if let Some(r_row) = self.replies_row {
            card = card.pills_row(r_row);
        }

        if let Some(com) = self.comment {
            card = card.body(com);
        }

        if let Some(footer) = self.body_footer {
            card = card.footer(footer);
        }

        for child in self.extra_children {
            card = card.push_extra_child(child);
        }

        card.into_element()
    }
}

/// Describes an extra pill, badge, or button item in a post card header for exact single-row width measurement.
#[derive(Debug, Clone, Copy)]
pub struct HeaderItemSpec<'a> {
    pub label: &'a str,
    pub font_size: f32,
    pub horizontal_padding: f32,
}

impl<'a> HeaderItemSpec<'a> {
    pub fn to_universal(self) -> bough_iced::HeaderItemSpec<'a> {
        bough_iced::HeaderItemSpec {
            label: Cow::Borrowed(self.label),
            font_size: self.font_size,
            horizontal_padding: self.horizontal_padding,
        }
    }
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

struct PostHeaderSpecsParams<'a> {
    post: &'a Post,
    font_scale: f32,
    is_compact: bool,
    number_prefix: &'a str,
    has_number_button: bool,
    has_select_button: bool,
    has_delete_button: bool,
    is_you: bool,
    quotes_you: bool,
    show_op_badge: bool,
    show_sticky_badge: bool,
    show_deleted_badge: bool,
    leading_items: &'a [HeaderItemSpec<'a>],
    trailing_items: &'a [HeaderItemSpec<'a>],
    right_items: &'a [HeaderItemSpec<'a>],
}

fn build_post_header_specs<'a>(
    params: PostHeaderSpecsParams<'a>,
) -> (
    Vec<bough_iced::HeaderItemSpec<'a>>,
    Vec<bough_iced::HeaderItemSpec<'a>>,
) {
    let PostHeaderSpecsParams {
        post,
        font_scale,
        is_compact,
        number_prefix,
        has_number_button,
        has_select_button,
        has_delete_button,
        is_you,
        quotes_you,
        show_op_badge,
        show_sticky_badge,
        show_deleted_badge,
        leading_items,
        trailing_items,
        right_items,
    } = params;
    let scale = font_scale.clamp(0.5, 3.0);
    let s_body = ((if is_compact { 11.0 } else { 13.0 }) * scale).round();
    let s_meta = ((if is_compact { 10.0 } else { 12.0 }) * scale).round();
    let s_you_badge = 10.0_f32.max((9.0 * scale).round());

    let mut header = Vec::with_capacity(leading_items.len() + trailing_items.len() + 10);

    if has_select_button {
        header.push(bough_iced::HeaderItemSpec {
            label: Cow::Borrowed("✓"),
            font_size: 11.0,
            horizontal_padding: 8.0,
        });
    }

    for item in leading_items {
        header.push(item.to_universal());
    }

    let num_label = if post.subnum > 0 {
        format!("{}{},{}", number_prefix, post.no, post.subnum)
    } else {
        format!("{}{}", number_prefix, post.no)
    };
    header.push(bough_iced::HeaderItemSpec {
        label: Cow::Owned(num_label),
        font_size: s_body,
        horizontal_padding: if has_number_button { 4.0 } else { 0.0 },
    });

    if is_you {
        header.push(bough_iced::HeaderItemSpec {
            label: Cow::Borrowed("(You)"),
            font_size: s_you_badge,
            horizontal_padding: 10.0,
        });
    } else if quotes_you {
        header.push(bough_iced::HeaderItemSpec {
            label: Cow::Borrowed("↩ (You)"),
            font_size: s_you_badge,
            horizontal_padding: 10.0,
        });
    }

    if show_op_badge && post.is_op() {
        header.push(bough_iced::HeaderItemSpec {
            label: Cow::Borrowed("OP"),
            font_size: 11.0,
            horizontal_padding: 12.0,
        });
    }

    if show_sticky_badge && post.is_sticky() {
        header.push(bough_iced::HeaderItemSpec {
            label: Cow::Borrowed("📌 Sticky"),
            font_size: 11.0,
            horizontal_padding: 12.0,
        });
    }

    if post.is_archive_subpost() {
        header.push(bough_iced::HeaderItemSpec {
            label: Cow::Borrowed("Archive"),
            font_size: 11.0,
            horizontal_padding: 12.0,
        });
    }

    if show_deleted_badge && post.is_deleted() {
        header.push(bough_iced::HeaderItemSpec {
            label: Cow::Borrowed("🗑 Deleted"),
            font_size: 11.0,
            horizontal_padding: 12.0,
        });
    }

    if let Some(code) = &post.country {
        let emoji = crate::gui::components::country_code_to_emoji(code);
        header.push(bough_iced::HeaderItemSpec {
            label: Cow::Owned(emoji),
            font_size: 13.0,
            horizontal_padding: 2.0,
        });
    }

    header.push(bough_iced::HeaderItemSpec {
        label: Cow::Owned(post.clean_name()),
        font_size: s_body,
        horizontal_padding: 0.0,
    });

    if let Some(trip) = &post.trip {
        header.push(bough_iced::HeaderItemSpec {
            label: Cow::Borrowed(trip.as_str()),
            font_size: s_body,
            horizontal_padding: 0.0,
        });
    }

    if let Some(now) = &post.now {
        header.push(bough_iced::HeaderItemSpec {
            label: Cow::Borrowed(now.as_str()),
            font_size: s_meta,
            horizontal_padding: 0.0,
        });
    }

    for item in trailing_items {
        header.push(item.to_universal());
    }

    let mut right = Vec::with_capacity(right_items.len() + 1);
    for item in right_items {
        right.push(item.to_universal());
    }
    if has_delete_button && !post.is_deleted() && is_you {
        right.push(bough_iced::HeaderItemSpec {
            label: Cow::Borrowed("🗑"),
            font_size: 11.0,
            horizontal_padding: 8.0,
        });
    }

    (header, right)
}

fn post_media_spec_from_metadata(
    post: &Post,
    max_thumb_box: f32,
    max_expanded_height: f32,
    expansion_mode: MediaExpansionMode,
) -> CardMediaSpec {
    if !post.has_file() {
        return CardMediaSpec::None;
    }
    let resolve_orig = || match (post.w, post.h, post.tn_w, post.tn_h) {
        (Some(w), Some(h), _, _) if w > 0 && h > 0 => (w, h),
        (_, _, Some(tw), Some(th)) if tw > 0 && th > 0 => (tw, th),
        _ => (
            max_thumb_box.round().max(1.0) as u32,
            (max_thumb_box * 0.75).round().max(1.0) as u32,
        ),
    };
    let is_gif = post
        .ext
        .as_deref()
        .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
    if post.is_video() {
        CardMediaSpec::Thumbnail {
            tn_w: post.tn_w,
            tn_h: post.tn_h,
            orig_w: post.w,
            orig_h: post.h,
            max_box: max_thumb_box,
            extra_height: 24.0,
        }
    } else if expansion_mode.is_full_resolution() && !is_gif {
        let (ow, oh) = resolve_orig();
        CardMediaSpec::FullResImage {
            orig_w: ow,
            orig_h: oh,
            scrollbar_allowance: bough_iced::HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
        }
    } else if expansion_mode.is_expanded() {
        let (ow, oh) = resolve_orig();
        let max_exp_h = if max_expanded_height > 0.0 {
            max_expanded_height.max(200.0)
        } else {
            800.0
        };
        CardMediaSpec::ExpandedImage {
            orig_w: ow,
            orig_h: oh,
            max_expanded_height: max_exp_h,
        }
    } else {
        CardMediaSpec::Thumbnail {
            tn_w: post.tn_w,
            tn_h: post.tn_h,
            orig_w: post.w,
            orig_h: post.h,
            max_box: max_thumb_box,
            extra_height: 0.0,
        }
    }
}

fn post_file_info_text(post: &Post) -> String {
    let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
    let ext = post.ext.as_deref().unwrap_or("");
    let unavail = if post.archive_media_unavailable {
        " [File unavailable on archive]"
    } else {
        ""
    };
    format!(
        "📁 {}{} ({}x{}){}",
        fname,
        ext,
        post.w.unwrap_or(0),
        post.h.unwrap_or(0),
        unavail
    )
}

impl<'a> PostCardWidthSpec<'a> {
    /// Converts this imageboard [`PostCardWidthSpec`] into Bough's declarative [`UniversalCardSpec`].
    pub fn to_universal_card_spec(&self) -> UniversalCardSpec<'a> {
        let post = self.post;
        let half_h_pad = (self.horizontal_padding * 0.5).max(0.0);
        let v_pad = if self.is_compact { 6.0 } else { 8.0 };
        let (header_items, right_header_items) = build_post_header_specs(PostHeaderSpecsParams {
            post,
            font_scale: self.font_scale,
            is_compact: self.is_compact,
            number_prefix: self.number_prefix,
            has_number_button: self.has_number_button,
            has_select_button: self.has_select_button,
            has_delete_button: self.has_delete_button,
            is_you: self.is_you,
            quotes_you: self.quotes_you,
            show_op_badge: self.show_op_badge,
            show_sticky_badge: self.show_sticky_badge,
            show_deleted_badge: self.show_deleted_badge,
            leading_items: self.leading_header_items,
            trailing_items: self.trailing_header_items,
            right_items: self.right_header_items,
        });

        let mut sub_header_texts = Vec::new();
        if self.show_file_info && post.has_file() {
            sub_header_texts.push(Cow::Owned(post_file_info_text(post)));
        }

        let media = post_media_spec_from_metadata(
            post,
            self.max_thumb_box,
            self.max_expanded_height,
            if self.is_expanded_media {
                MediaExpansionMode::Fit
            } else {
                MediaExpansionMode::Thumbnail
            },
        );

        let heading_text = if !self.is_compact {
            post.clean_sub()
                .filter(|s| !s.is_empty())
                .map(Cow::Owned)
        } else {
            None
        };

        let wrapped_pills = (self.replies_count > 0).then(|| WrappedPillsSpec {
            prefix_label: Some(Cow::Borrowed("Replies:")),
            sample_label: Cow::Owned(format!(">>{}", post.no)),
            pill_count: self.replies_count,
            font_size: if self.is_compact { 10.0 } else { 11.0 },
            pill_horizontal_padding: 8.0,
        });

        let body_text = if post.com.is_some() {
            match self.clean_comment {
                Some(c) if !c.is_empty() => Some(Cow::Borrowed(c)),
                Some(_) => None,
                None => post
                    .clean_com()
                    .filter(|c| !c.is_empty())
                    .map(Cow::Owned),
            }
        } else {
            None
        };

        UniversalCardSpec {
            font_scale: self.font_scale,
            is_compact: self.is_compact,
            padding: bough_iced::CardPadding {
                top: v_pad,
                right: half_h_pad,
                bottom: v_pad,
                left: half_h_pad,
            },
            header_items,
            right_header_items,
            is_matched: self.is_matched,
            sub_header_texts,
            extra_header_height: 0.0,
            media,
            heading_text,
            wrapped_pills,
            body_text,
            body_max_collapsed_height: None,
            is_body_expanded: false,
            footer_min_width: self.body_footer_min_width,
            footer_height: 0.0,
            extra_children_height: 0.0,
            min_inner_width: self.min_inner_width,
        }
    }
}

/// Computes the exact single-row inner pixel width required to keep all header elements
/// of `spec` on a single horizontal row without wrapping.
pub fn compute_single_row_header_width(spec: &PostCardWidthSpec<'_>) -> f32 {
    let u_spec = spec.to_universal_card_spec();
    let mut header_w = 0.0f32;
    let mut header_count = 0usize;
    for item in &u_spec.header_items {
        header_w += measure_exact_text_size(&item.label, item.font_size, f32::INFINITY)
            .width
            .ceil()
            + item.horizontal_padding;
        header_count += 1;
    }
    if u_spec.is_matched {
        header_w += measure_exact_text_size("MATCH", 10.0, f32::INFINITY)
            .width
            .ceil()
            + 10.0;
        header_count += 1;
    }
    if header_count > 1 {
        header_w += ((header_count - 1) as f32) * 8.0;
    }
    let mut right_w = 0.0f32;
    for (i, item) in u_spec.right_header_items.iter().enumerate() {
        if i > 0 {
            right_w += 8.0;
        }
        right_w += measure_exact_text_size(&item.label, item.font_size, f32::INFINITY)
            .width
            .ceil()
            + item.horizontal_padding;
    }
    if right_w > 0.0 {
        header_w = if header_w > 0.0 {
            header_w + 8.0 + right_w
        } else {
            right_w
        };
    }
    header_w + 4.0
}

/// Computes the exact natural outer width in pixels of a post card in `CardWidthMode::Tight`
/// by delegating to [`bough_iced::compute_universal_card_width`].
pub fn compute_natural_post_card_width(spec: &PostCardWidthSpec<'_>) -> f32 {
    let max_body_outer = spec.max_outer_width.max(200.0);
    let avail_stream_w = if spec.max_stream_width > 0.0 {
        spec.max_stream_width.max(max_body_outer)
    } else {
        max_body_outer
    };
    let u_spec = spec.to_universal_card_spec();
    compute_universal_card_width(&u_spec, avail_stream_w, max_body_outer)
}

/// Resolves the `Length` and effective outer pixel width for a `PostCard` according to
/// `ctx.post_card_width_mode` and `ctx.post_card_max_width` via [`UniversalCardSpec`].
pub fn resolve_post_card_width(
    ctx: ViewContext<'_, '_>,
    available_stream_width: f32,
    spec: &PostCardWidthSpec<'_>,
) -> (Length, f32) {
    let media_mode = if spec.is_expanded_media {
        MediaExpansionMode::Fit
    } else {
        MediaExpansionMode::Thumbnail
    };
    resolve_post_card_width_with_mode(ctx, available_stream_width, spec, media_mode)
}

/// Resolves the `Length` and effective outer pixel width for a `PostCard` with an explicit
/// [`MediaExpansionMode`] (`Thumbnail`, `Fit`, or `FullResolution`).
pub fn resolve_post_card_width_with_mode(
    ctx: ViewContext<'_, '_>,
    available_stream_width: f32,
    spec: &PostCardWidthSpec<'_>,
    media_mode: MediaExpansionMode,
) -> (Length, f32) {
    let avail = available_stream_width.max(200.0);
    let max_outer = if spec.max_outer_width > 0.0 {
        ctx.effective_max_card_width(avail)
            .min(spec.max_outer_width.max(200.0))
    } else {
        ctx.effective_max_card_width(avail)
    };
    let effective_max_cap = match ctx.post_card_width_mode {
        PostCardWidthMode::Expand => 0.0,
        PostCardWidthMode::Fixed => {
            if ctx.post_card_max_width > 0.0 {
                max_outer
            } else {
                0.0
            }
        }
        PostCardWidthMode::Tight => max_outer,
    };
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
    let normalized = PostCardWidthSpec {
        max_outer_width: max_outer,
        max_stream_width: max_stream_w,
        max_expanded_height: max_exp_h,
        ..*spec
    };
    let mut u_spec = normalized.to_universal_card_spec();
    u_spec.media = post_media_spec_from_metadata(
        normalized.post,
        normalized.max_thumb_box,
        max_exp_h,
        media_mode,
    );
    let (width_len, outer_w, _) = compute_universal_card_geometry(
        &u_spec,
        ctx.post_card_width_mode,
        effective_max_cap,
        max_stream_w,
        ctx.viewport_height,
        0.0,
        true,
    );
    (width_len, outer_w)
}

/// Scalar viewport and width-mode parameters for stream `PostCard` geometry estimation.
#[derive(Debug, Clone, Copy)]
pub struct StreamPostGeometryParams {
    pub is_container: bool,
    pub font_scale: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub width_mode: PostCardWidthMode,
    pub max_card_width: f32,
}

/// Builds a declarative [`UniversalCardSpec`] for a stream `PostCard` (`ThreadView` or `ContainerMergedView`).
pub fn build_stream_post_universal_card_spec<'a>(
    session: &'a ModelTabSession,
    item: &'a StreamPostRef<'a>,
    stream_index: &'a StreamIndexData,
    params: StreamPostGeometryParams,
    is_matched: bool,
) -> UniversalCardSpec<'a> {
    build_stream_post_universal_card_spec_inner(
        session,
        item,
        stream_index,
        params,
        is_matched,
        true,
    )
}

fn build_stream_post_universal_card_spec_inner<'a>(
    session: &'a ModelTabSession,
    item: &'a StreamPostRef<'a>,
    stream_index: &'a StreamIndexData,
    params: StreamPostGeometryParams,
    is_matched: bool,
    exact_shaping: bool,
) -> UniversalCardSpec<'a> {
    let is_container = params.is_container;
    let font_scale = params.font_scale;
    let viewport_height = params.viewport_height;
    let post = item.post;
    let post_key = post.stream_key();
    let media_mode = if post.has_file() && !session.is_media_expansion_empty() {
        session.media_expansion_mode_at_path(&[post_key])
    } else {
        MediaExpansionMode::Thumbnail
    };
    let max_thumb_box = if is_container { 175.0 } else { 200.0 };
    let max_exp_h = (viewport_height - 140.0).max(200.0);

    let (header_items, right_header_items, sub_header_texts) = if exact_shaping {
        let is_you = session.is_you_post(post.no);
        let quotes_you = session.quotes_you_post(post);
        let (mut hdr, right_hdr) = build_post_header_specs(PostHeaderSpecsParams {
            post,
            font_scale,
            is_compact: false,
            number_prefix: "#",
            has_number_button: true,
            has_select_button: true,
            has_delete_button: true,
            is_you,
            quotes_you,
            show_op_badge: true,
            show_sticky_badge: true,
            show_deleted_badge: true,
            leading_items: &[],
            trailing_items: &[],
            right_items: &[],
        });
        if is_container {
            let insert_pos = usize::from(!hdr.is_empty());
            hdr.insert(
                insert_pos,
                bough_iced::HeaderItemSpec {
                    label: Cow::Owned(format!("/{}/#{}", item.board_code, item.thread_no)),
                    font_size: 11.0,
                    horizontal_padding: 8.0,
                },
            );
        }
        let mut subs = Vec::new();
        if post.has_file() {
            subs.push(Cow::Owned(post_file_info_text(post)));
        }
        (hdr, right_hdr, subs)
    } else {
        let hdr = vec![bough_iced::HeaderItemSpec {
            label: Cow::Borrowed("☐"),
            font_size: 11.0,
            horizontal_padding: 4.0,
        }];
        let subs = if post.has_file() {
            vec![Cow::Borrowed("file")]
        } else {
            Vec::new()
        };
        (hdr, Vec::new(), subs)
    };

    let extra_header_height = if session
        .delete_confirm
        .as_ref()
        .is_some_and(|dc| dc.post_no == post.no)
    {
        44.0
    } else {
        0.0
    };

    let media = post_media_spec_from_metadata(post, max_thumb_box, max_exp_h, media_mode);

    let heading_text = if exact_shaping {
        post.clean_sub().filter(|s| !s.is_empty()).map(Cow::Owned)
    } else {
        post.sub.as_deref().filter(|s| !s.is_empty()).map(Cow::Borrowed)
    };

    let wrapped_pills = stream_index
        .replies_map
        .get(&post_key)
        .filter(|r| !r.is_empty())
        .map(|replies| {
            let sample = if exact_shaping {
                let has_you_reply =
                    replies.iter().any(|r_no| session.you_posts.contains_key(r_no));
                let disp = crate::model::api::post::format_post_key_display(replies[0]);
                if has_you_reply {
                    Cow::Owned(format!(">>{} (You)", disp))
                } else {
                    Cow::Owned(format!(">>{}", disp))
                }
            } else {
                Cow::Borrowed(">>100000")
            };
            WrappedPillsSpec {
                prefix_label: Some(Cow::Borrowed("Replies:")),
                sample_label: sample,
                pill_count: replies.len(),
                font_size: 11.0,
                pill_horizontal_padding: 8.0,
            }
        });

    let body_text = if post.com.is_some() {
        match stream_index.clean_comments.get(&post_key) {
            Some(c) if !c.is_empty() => Some(Cow::Borrowed(c.as_str())),
            Some(_) => Some(Cow::Borrowed(" ")),
            None => post
                .clean_com()
                .filter(|c| !c.is_empty())
                .map(Cow::Owned),
        }
    } else {
        None
    };

    let nested_children_count = if session.nested_quotes.is_empty() {
        0
    } else {
        session
            .nested_quotes
            .iter()
            .filter(|(path, _)| path.first().copied() == Some(post_key))
            .count()
    };
    let extra_children_height = if nested_children_count > 0 {
        (nested_children_count as f32) * 165.0
    } else {
        0.0
    };

    UniversalCardSpec {
        font_scale,
        is_compact: false,
        padding: 8.0.into(),
        header_items,
        right_header_items,
        is_matched,
        sub_header_texts,
        extra_header_height,
        media,
        heading_text,
        wrapped_pills,
        body_text,
        body_max_collapsed_height: None,
        is_body_expanded: false,
        footer_min_width: 0.0,
        footer_height: 0.0,
        extra_children_height,
        min_inner_width: 0.0,
    }
}

/// Computes the `u64` geometry cache key via [`bough_iced::compute_stream_geometry_key`]
/// covering every state field that changes `PostCard` geometry.
pub fn layout_geometry_key_with_card_width(
    session: &ModelTabSession,
    viewport_width: f32,
    viewport_height: f32,
    is_container: bool,
    font_scale: f32,
    width_mode: PostCardWidthMode,
    max_card_width: f32,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    is_container.hash(&mut hasher);
    session.show_archive_subposts.hash(&mut hasher);
    session.stream_fingerprint().hash(&mut hasher);
    session.stream.expansion_state_hash().hash(&mut hasher);
    session.nested_quotes.hash(&mut hasher);
    session.cross_quote_generation.hash(&mut hasher);
    session.you_posts.len().hash(&mut hasher);
    session.in_page_search_highlight.hash(&mut hasher);
    if session.in_page_search_highlight {
        session.in_page_search_query.trim().hash(&mut hasher);
    }
    if let Some(ref dc) = session.delete_confirm {
        dc.post_no.hash(&mut hasher);
        dc.error.hash(&mut hasher);
    }
    bough_iced::compute_stream_geometry_key(
        viewport_width,
        viewport_height,
        font_scale,
        width_mode,
        max_card_width,
        hasher.finish(),
        !session.is_media_expansion_empty(),
    )
}

/// Computes a collision-free cache/tree key (`< u64::MAX - 16`, reserving sentinel spacer keys)
/// for a post card in a Thread (`post_no`) or Merged Container (`(board_code, post_no)`).
pub fn stream_item_cache_key(is_container: bool, board_code: &str, post_no: u64) -> u64 {
    if !is_container {
        return bough_core::clamp_stream_item_key(post_no);
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    board_code.hash(&mut hasher);
    post_no.hash(&mut hasher);
    bough_core::clamp_stream_item_key(hasher.finish())
}

/// Computes `(outer_width, outer_height)` for a stream `PostCard` by delegating directly to
/// [`bough_iced::compute_universal_card_geometry`].
pub fn compute_stream_post_card_geometry(
    session: &ModelTabSession,
    item: &StreamPostRef<'_>,
    stream_index: &StreamIndexData,
    params: StreamPostGeometryParams,
    is_matched: bool,
    exact_shaping: bool,
) -> (f32, f32) {
    let spec = build_stream_post_universal_card_spec_inner(
        session,
        item,
        stream_index,
        params,
        is_matched,
        exact_shaping,
    );
    let (_, outer_w, outer_h) = compute_universal_card_geometry(
        &spec,
        params.width_mode,
        params.max_card_width,
        params.viewport_width,
        params.viewport_height,
        24.0,
        exact_shaping,
    );
    (outer_w, outer_h)
}

/// Estimates (or reads from `cache` when `guard.geometry_key == expected_key`) the outer height
/// of a `PostCard` in the stream, honoring `params.width_mode` and `params.max_card_width`.
pub fn estimate_post_card_height(
    session: &ModelTabSession,
    cache: &RwLock<bough_iced::MeasuredLayoutCache>,
    item: &StreamPostRef<'_>,
    stream_index: &StreamIndexData,
    params: StreamPostGeometryParams,
) -> f32 {
    let vw = if params.viewport_width > 120.0 {
        params.viewport_width
    } else if session.viewport_width > 120.0 {
        session.viewport_width
    } else {
        900.0
    };
    let vh = if params.viewport_height > 120.0 {
        params.viewport_height
    } else if session.viewport_height > 120.0 {
        session.viewport_height
    } else {
        700.0
    };
    let expected_key = layout_geometry_key_with_card_width(
        session,
        vw,
        vh,
        params.is_container,
        params.font_scale,
        params.width_mode,
        params.max_card_width,
    );
    let cache_key =
        stream_item_cache_key(params.is_container, item.board_code, item.post.stream_key());
    if let Ok(guard) = cache.read()
        && guard.geometry_key == expected_key
        && let Some(&measured_h) = guard.card_heights.get(&cache_key)
    {
        return measured_h;
    }

    let total_stream_len = stream_index.post_index_by_no.len();
    let exact_shaping = bough_core::is_within_geometry_lookahead(
        item.index,
        total_stream_len,
        Some(session.focused_idx),
        session.scroll_y,
        session.content_height,
    );

    let (w, h) = compute_stream_post_card_geometry(
        session,
        item,
        stream_index,
        StreamPostGeometryParams {
            viewport_width: vw,
            viewport_height: vh,
            ..params
        },
        false,
        exact_shaping,
    );

    if exact_shaping && let Ok(mut guard) = cache.write() {
        guard.ensure_key(expected_key);
        guard.card_heights.insert(cache_key, h);
        guard.card_widths.insert(cache_key, w);
    }

    h
}
