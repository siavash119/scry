use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::sync::RwLock;

use scry_core::MediaExpansionMode;
use scry_iced::media::{CardMedia, CardMediaKind};
pub use scry_iced::media::{
    MIN_SIDE_BY_SIDE_TEXT_WIDTH, compute_fitted_expanded_image_dims, min_side_by_side_text_width,
    should_push_down_expanded_media,
};
use scry_iced::theme::{AppPalette, contrast_text_on_color};
use scry_iced::{
    IcedMediaItem, IcedTextMeasurer, UniversalCard, UniversalCardSpec,
    compute_universal_card_geometry, compute_universal_card_width, measure_exact_text_size,
};
use iced::Widget;
use iced::widget::text::Wrapping;
use iced::widget::{Id, button, container, text};
use iced::{Element, Length, Padding};

pub use crate::core::geometry::{
    POST_BADGE_BASE_FONT_PT, POST_BADGE_BASE_H_PADDING_PX, PostBadgeKind, PostCardSpecParams,
    PostHeaderBadge, PostHeaderSpecParams, StreamPostGeometryParams, build_post_header_specs,
    build_post_universal_card_spec, compute_stream_post_card_geometry_with_measurer,
    format_filesize, format_post_all_file_infos, format_post_file_info, format_post_file_infos,
    post_all_media_specs_from_session, post_badge_metrics, post_media_spec_from_metadata,
    project_post_status_badges, source_thread_badge, stream_item_cache_key,
};
use crate::gui::components::ViewContext;
use crate::model::api::post::Post;
use crate::model::session::{StreamIndexData, StreamPostRef, TabSession as ModelTabSession};
use crate::model::settings::PostCardWidthMode;

/// Unique widget ID for a post's media element to allow accurate viewport targeting and auto-scrolling.
pub fn post_media_id(path: &[u64]) -> Id {
    post_attachment_media_id(path, 0)
}

/// Unique widget ID for `attachment_idx` (`0..N`) on a post's media slot.
pub fn post_attachment_media_id(path: &[u64], attachment_idx: usize) -> Id {
    let path_str = path
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("_");
    if attachment_idx == 0 {
        Id::from(format!("post_media_{}", path_str))
    } else {
        Id::from(format!("post_media_{}_att_{}", path_str, attachment_idx))
    }
}

/// Unique widget ID for a post's `[1:1]` / `[Fit]` media zoom button.
pub fn post_media_zoom_id(path: &[u64]) -> Id {
    post_attachment_media_zoom_id(path, 0)
}

/// Unique widget ID for `attachment_idx`'s `[1:1]` / `[Fit]` media zoom button.
pub fn post_attachment_media_zoom_id(path: &[u64], attachment_idx: usize) -> Id {
    let path_str = path
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("_");
    if attachment_idx == 0 {
        Id::from(format!("post_media_zoom_{}", path_str))
    } else {
        Id::from(format!(
            "post_media_zoom_{}_att_{}",
            path_str, attachment_idx
        ))
    }
}

/// Unique widget ID for a post's media-scoped horizontal `Scrollable` in `1:1` full-resolution mode.
pub fn post_media_hscroll_id(path: &[u64]) -> Id {
    post_attachment_media_hscroll_id(path, 0)
}

/// Unique widget ID for `attachment_idx`'s horizontal `Scrollable` in `1:1` full-resolution mode.
pub fn post_attachment_media_hscroll_id(path: &[u64], attachment_idx: usize) -> Id {
    let path_str = path
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("_");
    if attachment_idx == 0 {
        Id::from(format!("post_media_hscroll_{}", path_str))
    } else {
        Id::from(format!(
            "post_media_hscroll_{}_att_{}",
            path_str, attachment_idx
        ))
    }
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
/// with explicit card layout constraints, delegating to [`scry_iced::media::CardMedia`].
pub fn build_thread_post_media_configured<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    mut req: PostMediaRequest<'_, Message>,
) -> PostMediaConfiguredOutput<'a, Message> {
    req.on_toggle_zoom = None;
    build_thread_post_media_with_zoom(ctx, req)
}

/// Builds media display widgets backed by [`scry_iced::media::CardMedia`], supporting explicit
/// [`MediaExpansionMode`] (`Thumbnail`, `Fit`, `FullResolution`), optional `[1:1]` / `[Fit]` +
/// `Shift+Click` zoom callbacks, and crisp [`scry_core::ImageScalingMode`] rendering.
pub fn build_thread_post_media_with_zoom<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    req: PostMediaRequest<'_, Message>,
) -> PostMediaConfiguredOutput<'a, Message> {
    let scale = ctx.font_scale.clamp(0.5, 3.0);
    let file_info = format_post_file_info(req.post).map(|info_str| {
        text(info_str)
            .size((11.0 * scale).round())
            .color(ctx.palette.text_muted)
            .boxed()
    });
    if !req.post.has_file() {
        return (file_info, None, false, None);
    }

    let card_media = configure_post_card_media(ctx, req);
    let built = card_media.build(ctx.media, ctx.palette);
    (
        file_info,
        Some(built.element),
        built.should_push_down,
        built.resolved_dims,
    )
}

/// Configures a [`scry_iced::media::CardMedia`] builder for `req.post` so callers can either render
/// via [`CardMedia::build`] or obtain pixel-exact [`CardMediaSpec`] via [`CardMedia::resolve_spec`].
pub fn configure_post_card_media<Message>(
    ctx: ViewContext<'_, '_>,
    req: PostMediaRequest<'_, Message>,
) -> CardMedia<Message> {
    configure_post_attachment_card_media(ctx, req, 0)
}

/// Configures a [`scry_iced::media::CardMedia`] builder for attachment `attachment_idx` on `req.post`.
pub fn configure_post_attachment_card_media<Message>(
    ctx: ViewContext<'_, '_>,
    req: PostMediaRequest<'_, Message>,
    attachment_idx: usize,
) -> CardMedia<Message> {
    let post = req.post;
    let board_code = req.board_code;
    let thread_no = req.thread_no;
    let current_path = req.current_path;
    let expansion_mode = req.expansion_mode;
    let layout_cfg = req.layout;

    let Some(att) = post.attachment_at(attachment_idx) else {
        return CardMedia::new();
    };
    let is_video = att.is_video();
    let is_gif = att.ext.eq_ignore_ascii_case(".gif") || att.ext.eq_ignore_ascii_case("gif");
    let kind = if is_video {
        let badge_label =
            if att.ext.eq_ignore_ascii_case(".mp4") || att.ext.eq_ignore_ascii_case("mp4") {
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

    let thumb_key = ctx.repo.peek_media(
        ctx.is_private,
        &post.thread_thumb_ref_at(board_code, thread_no, attachment_idx),
    );
    let full_key = if expansion_mode.is_expanded() && !is_video {
        ctx.repo.peek_media(
            ctx.is_private,
            &post.thread_original_ref_at(board_code, thread_no, attachment_idx),
        )
    } else {
        None
    };

    let tn_dims = att.tn_w.zip(att.tn_h).filter(|&(w, h)| w > 0 && h > 0);
    let natural_dims = att.w.zip(att.h).filter(|&(w, h)| w > 0 && h > 0);

    CardMedia::new()
        .id(post_attachment_media_id(current_path, attachment_idx))
        .zoom_button_id(post_attachment_media_zoom_id(current_path, attachment_idx))
        .hscroll_id(post_attachment_media_hscroll_id(current_path, attachment_idx))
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

/// Builds `0..N` file-info sub-header elements and [`IcedMediaItem`] slots across all attachments on `post`.
/// Per-attachment interaction callbacks for [`build_thread_post_media_items_with_zoom`].
pub struct PostAttachmentCallbacks<Message> {
    pub on_toggle_media: Option<Message>,
    pub on_toggle_zoom: Option<Message>,
    pub on_open_external: Option<Message>,
    pub on_select: Option<Message>,
    pub on_save_as: Option<Message>,
}

impl<Message> Default for PostAttachmentCallbacks<Message> {
    fn default() -> Self {
        Self {
            on_toggle_media: None,
            on_toggle_zoom: None,
            on_open_external: None,
            on_select: None,
            on_save_as: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_thread_post_media_items_with_zoom<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    board_code: &str,
    thread_no: u64,
    post: &Post,
    current_path: &[u64],
    layout: PostMediaLayoutConfig,
    is_card_focused: bool,
    for_screenshot: bool,
    mut make_callbacks: impl FnMut(usize) -> PostAttachmentCallbacks<Message>,
) -> (Vec<Element<'a, Message>>, Vec<IcedMediaItem<'a, Message>>) {
    let scale = ctx.font_scale.clamp(0.5, 3.0);
    let info_strings = format_post_all_file_infos(post);
    let att_count = post.attachment_count();
    let active_idx = if att_count > 0 {
        ctx.tab_state
            .active_attachment_at_path(current_path, att_count)
    } else {
        0
    };

    let mut save_callbacks: Vec<Option<Message>> = Vec::with_capacity(att_count);
    let mut media_items = Vec::with_capacity(att_count);
    for att_idx in 0..att_count {
        let mode = ctx
            .tab_state
            .attachment_expansion_mode_at_path(current_path, att_idx);
        let cbs = make_callbacks(att_idx);
        save_callbacks.push(if for_screenshot { None } else { cbs.on_save_as });
        let card_media = configure_post_attachment_card_media(
            ctx,
            PostMediaRequest {
                board_code,
                thread_no,
                post,
                current_path,
                expansion_mode: mode,
                on_toggle_media: cbs.on_toggle_media,
                on_toggle_zoom: cbs.on_toggle_zoom,
                on_open_external: cbs.on_open_external,
                layout,
            },
            att_idx,
        );
        let built = card_media.build(ctx.media, ctx.palette);
        let is_active =
            !for_screenshot && att_count >= 2 && is_card_focused && active_idx == att_idx;
        media_items.push(IcedMediaItem {
            element: built.element,
            should_push_down: built.should_push_down,
            is_active,
            on_select: if for_screenshot { None } else { cbs.on_select },
        });
    }

    let text_muted = ctx.palette.text_muted;
    let text_primary = ctx.palette.text_primary;
    let surface_hover = ctx.palette.bg_card_hover;
    let file_infos: Vec<Element<'a, Message>> = info_strings
        .into_iter()
        .enumerate()
        .map(|(idx, info_str)| {
            let label = text(info_str)
                .size((11.0 * scale).round())
                .color(text_muted);
            if let Some(save_msg) = save_callbacks.get_mut(idx).and_then(Option::take) {
                let save_btn = button(
                    text("💾")
                        .size((11.0 * scale).round())
                        .wrapping(Wrapping::None)
                        .color(text_muted),
                )
                .padding([1, 4])
                .style(move |_t, status| button::Style {
                    background: if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        Some(iced::Background::Color(surface_hover))
                    } else {
                        None
                    },
                    text_color: if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        text_primary
                    } else {
                        text_muted
                    },
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .on_press(save_msg);
                iced::widget::row![label, save_btn]
                    .spacing(6)
                    .align_y(iced::Alignment::Center)
                    .boxed()
            } else {
                label.boxed()
            }
        })
        .collect();

    (file_infos, media_items)
}

/// Builds all `0..N` file-info sub-header elements and [`scry_iced::IcedMediaItem`] slots for
/// `post` at `current_path`.
#[allow(clippy::too_many_arguments)]
pub fn build_post_all_media_items<'a, Message: 'a + Clone>(
    ctx: ViewContext<'a, '_>,
    board_code: &'a str,
    thread_no: u64,
    post: &Post,
    current_path: &[u64],
    layout_cfg: PostMediaLayoutConfig,
    is_card_focused: bool,
    for_screenshot: bool,
    show_file_info: bool,
    on_toggle_att: impl Fn(usize) -> Option<Message>,
    on_zoom_att: impl Fn(usize) -> Option<Message>,
    on_open_external_att: impl Fn(usize) -> Option<Message>,
    on_select_att: impl Fn(usize) -> Option<Message>,
) -> (
    Vec<Element<'a, Message>>,
    Vec<scry_iced::IcedMediaItem<'a, Message>>,
) {
    let scale = ctx.font_scale.clamp(0.5, 3.0);
    let file_info_els: Vec<Element<'a, Message>> = if show_file_info {
        format_post_file_infos(post)
            .into_iter()
            .map(|s| {
                text(s)
                    .size((11.0 * scale).round())
                    .color(ctx.palette.text_muted)
                    .boxed()
            })
            .collect()
    } else {
        Vec::new()
    };

    let atts = post.effective_attachments();
    let att_count = atts.len();
    if att_count == 0 {
        return (file_info_els, Vec::new());
    }

    let active_att = ctx
        .tab_state
        .active_attachment_at_path(current_path, att_count);
    let mut items = Vec::with_capacity(att_count);

    for (att_idx, att) in atts.iter().enumerate() {
        let expansion_mode = ctx
            .tab_state
            .attachment_expansion_mode_at_path(current_path, att_idx);
        let is_video = att.is_video();
        let is_gif = att.ext.eq_ignore_ascii_case(".gif");
        let kind = if is_video {
            let badge_label = if att.ext.eq_ignore_ascii_case(".mp4") {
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

        let thumb_key = ctx.repo.peek_media(
            ctx.is_private,
            &post.thread_thumb_ref_at(board_code, thread_no, att_idx),
        );
        let full_key = if expansion_mode.is_expanded() && !is_video {
            ctx.repo.peek_media(
                ctx.is_private,
                &post.thread_original_ref_at(board_code, thread_no, att_idx),
            )
        } else {
            None
        };
        let tn_dims = att.tn_w.zip(att.tn_h).filter(|&(w, h)| w > 0 && h > 0);
        let natural_dims = att.w.zip(att.h).filter(|&(w, h)| w > 0 && h > 0);

        let cm = CardMedia::new()
            .id(post_attachment_media_id(current_path, att_idx))
            .zoom_button_id(post_attachment_media_zoom_id(current_path, att_idx))
            .hscroll_id(post_attachment_media_hscroll_id(current_path, att_idx))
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
            .on_toggle_maybe((!for_screenshot).then(|| on_toggle_att(att_idx)).flatten())
            .on_toggle_zoom_maybe((!for_screenshot).then(|| on_zoom_att(att_idx)).flatten())
            .on_secondary_press_maybe(
                (!for_screenshot)
                    .then(|| on_open_external_att(att_idx))
                    .flatten(),
            );
        let built = cm.build(ctx.media, ctx.palette);
        items.push(scry_iced::IcedMediaItem {
            element: built.element,
            should_push_down: built.should_push_down,
            is_active: !for_screenshot
                && is_card_focused
                && att_count >= 2
                && att_idx == active_att,
            on_select: (!for_screenshot && att_count >= 2)
                .then(|| on_select_att(att_idx))
                .flatten(),
        });
    }

    (file_info_els, items)
}

/// Imageboard post card specialization delegating structural card layout, alternating backgrounds,
/// `body_id` split-padding, semantic borders, and mouse interaction to [`scry_iced::UniversalCard`].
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
    timestamp_display_mode: scry_core::TimestampDisplayMode,
    number_prefix: Cow<'a, str>,
    number_color_override: Option<iced::Color>,
    subject_color_override: Option<iced::Color>,
    leading_header_items: Vec<Element<'a, Message>>,
    trailing_header_items: Vec<Element<'a, Message>>,
    right_header_items: Vec<Element<'a, Message>>,
    file_info: Option<Element<'a, Message>>,
    sub_header_items: Vec<Element<'a, Message>>,
    media: Option<Element<'a, Message>>,
    media_items: Vec<scry_iced::IcedMediaItem<'a, Message>>,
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
    highlighted_by_filter: bool,
    is_selected: bool,
    for_screenshot: bool,
    show_subject_when_compact: bool,
    on_toggle_select: Option<Message>,
    expanded_stub_collapse: Option<Message>,
    on_number_click: Option<Message>,
    on_number_right_click: Option<Message>,
    on_toggle_you: Option<Message>,
    poster_id_count: Option<usize>,
    is_active_poster_id: bool,
    on_poster_id_click: Option<Message>,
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
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
            number_prefix: Cow::Borrowed("#"),
            number_color_override: None,
            subject_color_override: None,
            leading_header_items: Vec::new(),
            trailing_header_items: Vec::new(),
            right_header_items: Vec::new(),
            file_info: None,
            sub_header_items: Vec::new(),
            media: None,
            media_items: Vec::new(),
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
            highlighted_by_filter: false,
            is_selected: false,
            for_screenshot: false,
            show_subject_when_compact: false,
            on_toggle_select: None,
            expanded_stub_collapse: None,
            on_number_click: None,
            on_number_right_click: None,
            on_toggle_you: None,
            poster_id_count: None,
            is_active_poster_id: false,
            on_poster_id_click: None,
            on_delete_request: None,
            delete_bar: None,
        }
    }

    pub fn flag_from_ctx(mut self, ctx: ViewContext<'_, '_>) -> Self {
        self.flag_handle = ctx.resolve_post_flag_handle(self.post);
        self.timestamp_display_mode = ctx.timestamp_display_mode;
        self
    }

    pub fn timestamp_display_mode(mut self, mode: scry_core::TimestampDisplayMode) -> Self {
        self.timestamp_display_mode = mode;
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

    pub fn file_infos(mut self, items: Vec<Element<'a, Message>>) -> Self {
        self.sub_header_items = items;
        self
    }

    pub fn sub_headers(mut self, items: Vec<Element<'a, Message>>) -> Self {
        self.sub_header_items = items;
        self
    }

    pub fn media(mut self, element: Option<Element<'a, Message>>, push_down: bool) -> Self {
        self.media = element;
        self.should_push_down = push_down;
        self
    }

    pub fn media_items(mut self, items: Vec<scry_iced::IcedMediaItem<'a, Message>>) -> Self {
        self.media_items = items;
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

    pub fn poster_id_badge(
        mut self,
        count: Option<usize>,
        is_active: bool,
        on_click: Option<Message>,
    ) -> Self {
        self.poster_id_count = count;
        self.is_active_poster_id = is_active;
        self.on_poster_id_click = on_click;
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

    pub fn highlighted_by_filter(mut self, highlighted: bool) -> Self {
        self.highlighted_by_filter = highlighted;
        self
    }

    pub fn expanded_filter_stub_maybe(mut self, on_collapse: Option<Message>) -> Self {
        self.expanded_stub_collapse = on_collapse;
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
        } else if self.highlighted_by_filter {
            Some((p.match_highlight, 1.5))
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
            .for_screenshot(self.for_screenshot)
            .semantic_border(semantic_border)
            .background_override(self.background_override)
            .expanded_filter_stub_maybe(
                (!self.for_screenshot).then_some(self.expanded_stub_collapse).flatten(),
            )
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
                    .size((11.0 * scale).round())
                    .wrapping(Wrapping::None)
                    .color(if is_sel {
                        contrast_text_on_color(&p, p.accent)
                    } else {
                        p.text_muted
                    }),
            )
            .padding([1.0, (4.0 * scale).round()])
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

        let mut on_toggle_you = self.on_toggle_you;
        for badge in project_post_status_badges(
            self.post,
            scale,
            self.is_you,
            self.quotes_you,
            self.show_op_badge,
            self.show_sticky_badge,
            self.show_deleted_badge,
        ) {
            let side_pad = badge.horizontal_padding * 0.5;
            let (fg, bg, border_col, border_w) = match badge.kind {
                PostBadgeKind::You => (
                    contrast_text_on_color(&p, p.accent_green),
                    p.accent_green,
                    iced::Color::TRANSPARENT,
                    0.0,
                ),
                PostBadgeKind::QuotesYou => (
                    contrast_text_on_color(&p, p.accent_orange),
                    p.accent_orange,
                    iced::Color::TRANSPARENT,
                    0.0,
                ),
                PostBadgeKind::Op | PostBadgeKind::SourceThread => (
                    contrast_text_on_color(&p, p.accent),
                    p.accent,
                    iced::Color::TRANSPARENT,
                    0.0,
                ),
                PostBadgeKind::Sticky => (
                    contrast_text_on_color(&p, p.accent_green),
                    p.accent_green,
                    iced::Color::TRANSPARENT,
                    0.0,
                ),
                PostBadgeKind::Archive => (p.accent, p.bg_card_hover, p.accent, 1.0),
                PostBadgeKind::Deleted => (
                    contrast_text_on_color(&p, p.danger),
                    p.danger,
                    iced::Color::TRANSPARENT,
                    0.0,
                ),
            };
            let pill = container(
                text(badge.label.into_owned())
                    .size(badge.font_size)
                    .wrapping(Wrapping::None)
                    .color(fg),
            )
            .padding([2.0, side_pad])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(bg.into()),
                border: iced::Border {
                    color: border_col,
                    width: border_w,
                    radius: 3.0.into(),
                },
                ..Default::default()
            });
            if badge.kind == PostBadgeKind::You
                && !self.for_screenshot
                && let Some(toggle_msg) = on_toggle_you.take()
            {
                card = card.push_header_item(
                    button(pill)
                        .padding(0)
                        .style(|_t, _s| button::Style::default())
                        .on_press(toggle_msg)
                        .boxed(),
                );
            } else {
                card = card.push_header_item(pill.boxed());
            }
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

        if let Some(cap) = self
            .post
            .capcode
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let [r, g, b] = crate::model::api::post::capcode_badge_rgb(cap);
            let cap_color = iced::Color::from_rgb8(r, g, b);
            card = card.push_header_item(
                text(crate::model::api::post::format_capcode_label(cap))
                    .size(s_body)
                    .wrapping(Wrapping::None)
                    .color(cap_color)
                    .boxed(),
            );
        }

        if let Some(count) = self.poster_id_count
            && let Some(pid) = self.post.normalized_poster_id()
        {
            let [r, g, b] = crate::model::api::post::poster_id_badge_rgb(pid);
            let fill = iced::Color::from_rgb8(r, g, b);
            let fg = contrast_text_on_color(&p, fill);
            let is_active = self.is_active_poster_id;
            let is_special = crate::model::api::post::is_special_poster_id(pid);
            let (badge_font, badge_h_pad) = crate::core::geometry::post_badge_metrics(scale);
            let pill = container(
                text(format!("ID: {pid} ({count})"))
                    .size(badge_font)
                    .wrapping(Wrapping::None)
                    .color(fg),
            )
            .padding([1.0, badge_h_pad * 0.5])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(fill.into()),
                border: iced::Border {
                    color: if is_active {
                        p.match_highlight
                    } else if is_special {
                        fg
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    width: 1.5,
                    radius: 3.0.into(),
                },
                ..Default::default()
            });
            if !self.for_screenshot
                && let Some(click_msg) = self.on_poster_id_click
            {
                card = card.push_header_item(
                    iced::widget::mouse_area(pill)
                        .on_press(click_msg)
                        .interaction(iced::mouse::Interaction::Pointer)
                        .boxed(),
                );
            } else {
                card = card.push_header_item(pill.boxed());
            }
        }

        if let Some(now) = crate::core::geometry::format_chan_post_timestamp(
            self.post,
            self.timestamp_display_mode,
        ) {
            card = card.push_header_item(
                text(now)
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
        for sub_hdr in self.sub_header_items {
            card = card.push_sub_header(sub_hdr);
        }

        if !self.media_items.is_empty() {
            card = card.media_items(self.media_items);
        } else if let Some(media_el) = self.media {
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
    pub fn to_universal(self) -> scry_iced::HeaderItemSpec<'a> {
        scry_iced::HeaderItemSpec {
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
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub leading_header_items: &'a [HeaderItemSpec<'a>],
    pub trailing_header_items: &'a [HeaderItemSpec<'a>],
    pub right_header_items: &'a [HeaderItemSpec<'a>],
    pub min_inner_width: f32,
    pub body_footer_min_width: f32,
}

impl<'a> PostCardWidthSpec<'a> {
    /// Converts this imageboard [`PostCardWidthSpec`] into scry's declarative [`UniversalCardSpec`]
    /// via the shared `ChanCore` [`build_post_universal_card_spec`] projector.
    pub fn to_universal_card_spec(&self) -> UniversalCardSpec<'a> {
        let half_h_pad = (self.horizontal_padding * 0.5).max(0.0);
        let v_pad = if self.is_compact { 6.0 } else { 8.0 };
        let leading_items: Vec<scry_iced::HeaderItemSpec<'a>> = self
            .leading_header_items
            .iter()
            .copied()
            .map(HeaderItemSpec::to_universal)
            .collect();
        let trailing_items: Vec<scry_iced::HeaderItemSpec<'a>> = self
            .trailing_header_items
            .iter()
            .copied()
            .map(HeaderItemSpec::to_universal)
            .collect();
        let right_items: Vec<scry_iced::HeaderItemSpec<'a>> = self
            .right_header_items
            .iter()
            .copied()
            .map(HeaderItemSpec::to_universal)
            .collect();
        let media = post_media_spec_from_metadata(
            self.post,
            self.max_thumb_box,
            self.max_expanded_height,
            if self.is_expanded_media {
                MediaExpansionMode::Fit
            } else {
                MediaExpansionMode::Thumbnail
            },
        );
        build_post_universal_card_spec(PostCardSpecParams {
            post: self.post,
            font_scale: self.font_scale,
            is_compact: self.is_compact,
            padding: scry_iced::CardPadding {
                top: v_pad,
                right: half_h_pad,
                bottom: v_pad,
                left: half_h_pad,
            },
            number_prefix: self.number_prefix,
            has_number_button: self.has_number_button,
            has_select_button: self.has_select_button,
            has_delete_button: self.has_delete_button,
            is_you: self.is_you,
            quotes_you: self.quotes_you,
            is_matched: self.is_matched,
            show_op_badge: self.show_op_badge,
            show_sticky_badge: self.show_sticky_badge,
            show_deleted_badge: self.show_deleted_badge,
            timestamp_display_mode: self.timestamp_display_mode,
            leading_header_items: &leading_items,
            trailing_header_items: &trailing_items,
            right_header_items: &right_items,
            show_file_info: self.show_file_info && self.post.has_file(),
            file_info_override: None,
            has_delete_bar: false,
            media,
            show_subject_when_compact: false,
            replies_count: self.replies_count,
            sample_reply_label: None,
            clean_comment: self.clean_comment,
            body_max_collapsed_height: None,
            is_body_expanded: false,
            footer_min_width: self.body_footer_min_width,
            extra_children_height: 0.0,
            min_inner_width: self.min_inner_width,
        })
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
/// by delegating to [`scry_iced::compute_universal_card_width`].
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
    resolve_universal_post_card_width(ctx, available_stream_width, &{
        let max_exp_h = if spec.max_expanded_height > 0.0 {
            spec.max_expanded_height
        } else {
            (ctx.viewport_height - 140.0).max(200.0)
        };
        let mut u_spec = PostCardWidthSpec {
            max_expanded_height: max_exp_h,
            ..*spec
        }
        .to_universal_card_spec();
        u_spec.set_media(post_media_spec_from_metadata(
            spec.post,
            spec.max_thumb_box,
            max_exp_h,
            media_mode,
        ));
        u_spec
    }, spec.max_outer_width, spec.max_stream_width)
}

/// Resolves `(Length, outer_width)` for an arbitrary pre-built [`UniversalCardSpec`] under `ctx`.
pub fn resolve_universal_post_card_width(
    ctx: ViewContext<'_, '_>,
    available_stream_width: f32,
    u_spec: &UniversalCardSpec<'_>,
    max_outer_width_hint: f32,
    max_stream_width_hint: f32,
) -> (Length, f32) {
    let avail = available_stream_width.max(200.0);
    let max_outer = if max_outer_width_hint > 0.0 {
        ctx.effective_max_card_width(avail)
            .min(max_outer_width_hint.max(200.0))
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
    let max_stream_w = if max_stream_width_hint > 0.0 {
        max_stream_width_hint.min(avail).max(200.0)
    } else {
        avail
    };
    let (width_len, outer_w, _) = compute_universal_card_geometry(
        u_spec,
        ctx.post_card_width_mode,
        effective_max_cap,
        max_stream_w,
        ctx.viewport_height,
        0.0,
        true,
    );
    (width_len, outer_w)
}

/// Builds a declarative [`UniversalCardSpec`] for a stream `PostCard` (`ThreadView` or `ContainerMergedView`)
/// by delegating to `ChanCore`'s canonical [`crate::core::geometry::build_stream_post_universal_card_spec`].
pub fn build_stream_post_universal_card_spec<'a>(
    session: &'a ModelTabSession,
    item: &'a StreamPostRef<'a>,
    stream_index: &'a StreamIndexData,
    params: StreamPostGeometryParams,
    is_matched: bool,
) -> UniversalCardSpec<'a> {
    crate::core::geometry::build_stream_post_universal_card_spec(
        session,
        None,
        item,
        stream_index,
        params,
        is_matched,
    )
}

/// Computes the `u64` geometry cache key via [`scry_iced::compute_stream_geometry_key`]
/// covering global stream parameters (single-post mutations evict individual items via
/// [`ModelTabSession::dirty_posts_since`] without wiping unrelated cards' measured heights).
#[allow(clippy::too_many_arguments)]
pub fn layout_geometry_key_with_card_width(
    session: &ModelTabSession,
    viewport_width: f32,
    viewport_height: f32,
    is_container: bool,
    font_scale: f32,
    width_mode: PostCardWidthMode,
    max_card_width: f32,
    timestamp_display_mode: scry_core::TimestampDisplayMode,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    is_container.hash(&mut hasher);
    timestamp_display_mode.hash(&mut hasher);
    session.show_archive_subposts().hash(&mut hasher);
    session.dirty_all_epoch().hash(&mut hasher);
    session.in_page_search_highlight().hash(&mut hasher);
    if session.in_page_search_highlight() {
        session.in_page_search_query().trim().hash(&mut hasher);
    }
    scry_iced::compute_stream_geometry_key(
        viewport_width,
        viewport_height,
        font_scale,
        width_mode,
        max_card_width,
        hasher.finish(),
        true,
    )
}

/// Computes `(outer_width, outer_height)` for a stream `PostCard` by delegating to
/// [`compute_stream_post_card_geometry_with_measurer`] with [`IcedTextMeasurer`].
pub fn compute_stream_post_card_geometry(
    session: &ModelTabSession,
    item: &StreamPostRef<'_>,
    stream_index: &StreamIndexData,
    params: StreamPostGeometryParams,
    is_matched: bool,
    exact_shaping: bool,
) -> (f32, f32) {
    compute_stream_post_card_geometry_with_measurer(
        session,
        None,
        item,
        stream_index,
        params,
        is_matched,
        exact_shaping,
        Some(&IcedTextMeasurer),
    )
}

/// Estimates (or reads from `cache` when `guard.geometry_key == expected_key`) the outer height
/// of a `PostCard` in the stream, honoring `params.width_mode` and `params.max_card_width`.
pub fn estimate_post_card_height(
    session: &ModelTabSession,
    cache: &RwLock<scry_iced::MeasuredLayoutCache>,
    item: &StreamPostRef<'_>,
    stream_index: &StreamIndexData,
    params: StreamPostGeometryParams,
) -> f32 {
    let vw = if params.viewport_width > 120.0 {
        params.viewport_width
    } else if session.viewport_width() > 120.0 {
        session.viewport_width()
    } else {
        900.0
    };
    let vh = if params.viewport_height > 120.0 {
        params.viewport_height
    } else if session.viewport_height() > 120.0 {
        session.viewport_height()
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
        params.timestamp_display_mode,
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
    let exact_shaping = scry_core::is_within_geometry_lookahead(
        item.index,
        total_stream_len,
        Some(session.focused_idx()),
        session.scroll_y(),
        session.content_height(),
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
