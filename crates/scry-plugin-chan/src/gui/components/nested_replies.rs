use std::collections::HashMap;
use iced::widget::text::Wrapping;
use iced::widget::{button, container, mouse_area, row, text};
use iced::{Element, Length, Widget};
use scry_iced::universal_card_nested_rail_with_indent;

use crate::core::geometry::{
    LocalNestedPost, NestedStatusKind, ProjectedNestedKind, ProjectedNestedReply,
    build_projected_nested_post_spec, post_badge_metrics, project_nested_replies,
};
use crate::gui::components::post_card::{
    PostCard, PostMediaLayoutConfig, build_thread_post_media_items_with_zoom,
    resolve_universal_post_card_width,
};
use crate::gui::components::rich_comment::{QuoteAction, render_selectable_comment_with_you};
use crate::gui::components::thread_view::{post_body_path_card_id, post_path_card_id};
use crate::gui::components::{PostStreamMessage, ViewContext};
use crate::gui::iced_view::{ChanIcedEvent, post_stream_event};
use crate::model::api::post::QuoteTarget;
use crate::model::settings::PostCardWidthMode;

pub type NestedPostInfo<'a> = LocalNestedPost<'a>;

pub fn render_nested_replies<'a>(
    current_path: &[u64],
    find_post: &impl Fn(u64) -> Option<NestedPostInfo<'a>>,
    replies_map: &HashMap<u64, Vec<u64>>,
    for_screenshot: bool,
    ctx: ViewContext<'a, '_>,
) -> Vec<Element<'a, ChanIcedEvent>> {
    render_nested_replies_with_width(current_path, find_post, replies_map, for_screenshot, ctx).0
}

pub fn render_nested_replies_with_width<'a>(
    current_path: &[u64],
    find_post: &impl Fn(u64) -> Option<NestedPostInfo<'a>>,
    replies_map: &HashMap<u64, Vec<u64>>,
    for_screenshot: bool,
    ctx: ViewContext<'a, '_>,
) -> (Vec<Element<'a, ChanIcedEvent>>, f32) {
    render_nested_replies_with_width_and_board(
        "",
        current_path,
        find_post,
        replies_map,
        for_screenshot,
        ctx,
    )
}

pub fn render_nested_replies_with_width_and_board<'a>(
    host_board: &str,
    current_path: &[u64],
    find_post: &impl Fn(u64) -> Option<NestedPostInfo<'a>>,
    replies_map: &HashMap<u64, Vec<u64>>,
    for_screenshot: bool,
    ctx: ViewContext<'a, '_>,
) -> (Vec<Element<'a, ChanIcedEvent>>, f32) {
    let projected = project_nested_replies(
        ctx.tab_state,
        host_board,
        current_path,
        replies_map,
        None,
        for_screenshot,
        find_post,
    );
    render_projected_nested_nodes(current_path, &projected, for_screenshot, ctx)
}

fn render_projected_nested_nodes<'a>(
    parent_path: &[u64],
    nodes: &[ProjectedNestedReply<'a>],
    for_screenshot: bool,
    ctx: ViewContext<'a, '_>,
) -> (Vec<Element<'a, ChanIcedEvent>>, f32) {
    let mut elements: Vec<Element<'a, ChanIcedEvent>> = Vec::with_capacity(nodes.len());
    let mut max_row_width = 0.0_f32;
    let palette = ctx.palette;
    let p = *palette;
    let scale = ctx.font_scale.clamp(0.5, 3.0);
    let (badge_font, badge_h_pad) = post_badge_metrics(scale);
    let empty_you_map: HashMap<u64, String> = HashMap::new();

    for node in nodes {
        let child_idx = node.child_idx;
        let quoted_no = node.quoted_no;
        let child_path = node.path.clone();
        let is_nested_focused = node.is_focused;

        let stream_avail_parent_w = (ctx.viewport_width - 24.0).max(200.0);
        let max_parent_outer_w = ctx.effective_max_card_width(stream_avail_parent_w);
        let depth_indent = (child_path.len().saturating_sub(1) as f32) * 40.0 + 16.0;
        let stream_avail_nested_w = (stream_avail_parent_w - depth_indent).max(200.0);
        let avail_nested_outer_w = (max_parent_outer_w - depth_indent).max(200.0);

        match &node.kind {
            ProjectedNestedKind::CloudflareChallenge {
                domain,
                url,
                quote_header,
                ..
            } => {
                let s_body = (11.0 * scale).round();
                let status_outer_w = avail_nested_outer_w.min(760.0);
                max_row_width = max_row_width.max(status_outer_w + 24.0);

                let mut hdr_row = row![
                    text(quote_header.clone())
                        .size(s_body)
                        .color(p.accent)
                        .width(Length::Fill)
                ]
                .spacing(8)
                .width(Length::Fill)
                .align_y(iced::Alignment::Center);
                if !for_screenshot {
                    let unnest_btn = chan_unnest_close_button(
                        parent_path.to_vec(),
                        quoted_no,
                        badge_font,
                        badge_h_pad,
                        p,
                    );
                    hdr_row = hdr_row.push(unnest_btn);
                }

                let body_el: Element<'a, ChanIcedEvent> = if !for_screenshot {
                    let rec = crate::model::session::chan_auth_recovery_for_challenge(
                        domain, url, None,
                    );
                    crate::gui::components::post_stream_view::build_chan_auth_recovery_banner_iced(
                        ctx.tab_id,
                        &rec,
                        ctx.repo.cookie_store(),
                        ctx.is_private,
                        Some(quoted_no),
                        ctx.font_scale,
                        palette,
                    )
                } else {
                    text(format!("Cloudflare Clearance Required ({domain})"))
                        .size(s_body)
                        .color(p.accent_orange)
                        .boxed()
                };

                let col = iced::widget::column![hdr_row, body_el]
                    .spacing(6)
                    .width(Length::Fixed(stream_avail_nested_w.min(760.0)));
                elements.push(universal_card_nested_rail_with_indent(
                    col.boxed(),
                    24.0,
                    Length::Fixed(stream_avail_nested_w.min(760.0) + 24.0),
                    is_nested_focused,
                    for_screenshot,
                    palette,
                ));
            }
            ProjectedNestedKind::Status {
                kind, status_label, ..
            } => {
                let nested_bg = scry_iced::nested_card_surface(&p, child_idx % 2 != 0);
                let border_color = if is_nested_focused {
                    p.accent
                } else {
                    p.border_subtle
                };
                let border_width = if is_nested_focused { 1.5 } else { 1.0 };
                let fg = if *kind == NestedStatusKind::NotFound {
                    p.text_muted
                } else {
                    p.accent
                };
                let s_body = (11.0 * scale).round();

                let (status_w_len, status_outer_w) = match ctx.post_card_width_mode {
                    PostCardWidthMode::Expand => (Length::Fill, stream_avail_nested_w),
                    PostCardWidthMode::Fixed => {
                        (Length::Fixed(avail_nested_outer_w), avail_nested_outer_w)
                    }
                    PostCardWidthMode::Tight => {
                        let w = 420.0_f32.min(stream_avail_nested_w);
                        (Length::Fixed(w), w)
                    }
                };
                max_row_width = max_row_width.max(status_outer_w + 24.0);

                let mut hdr_row = row![
                    text(status_label.clone())
                        .size(s_body)
                        .color(fg)
                        .width(Length::Fill)
                ]
                .spacing(8)
                .width(Length::Fill)
                .align_y(iced::Alignment::Center);
                if !for_screenshot {
                    let unnest_btn = chan_unnest_close_button(
                        parent_path.to_vec(),
                        quoted_no,
                        badge_font,
                        badge_h_pad,
                        p,
                    );
                    hdr_row = hdr_row.push(unnest_btn);
                }

                let inner_card = container(hdr_row)
                    .id(post_path_card_id(&child_path))
                    .padding(8)
                    .width(status_w_len)
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(nested_bg.into()),
                        border: iced::Border {
                            color: border_color,
                            width: border_width,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    });

                let card_el: Element<'a, ChanIcedEvent> = if for_screenshot {
                    inner_card.boxed()
                } else {
                    mouse_area(inner_card)
                        .on_press(post_stream_event(PostStreamMessage::NestedPostFocused(
                            child_path,
                        )))
                        .boxed()
                };
                let row_len = if matches!(status_w_len, Length::Fixed(_)) {
                    Length::Fixed(status_outer_w + 24.0)
                } else {
                    Length::Fill
                };
                elements.push(universal_card_nested_rail_with_indent(
                    card_el,
                    24.0,
                    row_len,
                    is_nested_focused,
                    for_screenshot,
                    palette,
                ));
            }
            ProjectedNestedKind::Post(info) => {
                let quoted_post = info.post;
                let child_you_map = info.you_posts.unwrap_or(&empty_you_map);
                let replies_row =
                    crate::gui::components::rich_comment::render_reply_backlinks_with_hints(
                        info.replies.clone(),
                        &child_path,
                        p.bg_card_alt,
                        (11.0 * ctx.font_scale.clamp(0.5, 3.0)).round(),
                        palette,
                        child_you_map,
                        (!for_screenshot).then_some(ctx.hint_mode).flatten(),
                        (!for_screenshot).then_some(ctx.hover_channel).flatten(),
                        |action| match action {
                            QuoteAction::LeftClicked { path, target } => {
                                post_stream_event(PostStreamMessage::QuoteLeftClicked {
                                    path,
                                    target,
                                })
                            }
                            QuoteAction::RightClicked { path, target } => {
                                post_stream_event(PostStreamMessage::QuoteRightClickedAt {
                                    path,
                                    target,
                                })
                            }
                        },
                    );

                let enable_math_tags = ctx.board_has_math_tags(info.board_code);
                let nested_op_no = Some(ctx.tab_state.op_no_for_post(quoted_post, info.is_cross));
                let comment_el = quoted_post.com.as_deref().map(|com| {
                    render_selectable_comment_with_you(
                        ctx,
                        com,
                        &child_path,
                        info.comment_cache_key,
                        13.0,
                        child_you_map,
                        nested_op_no,
                        enable_math_tags,
                    )
                });

                let (deeper_children, deeper_max_row_w) =
                    render_projected_nested_nodes(&child_path, &info.children, for_screenshot, ctx);

                let available_h = (ctx.viewport_height - 110.0).max(200.0);
                let (_, nested_media_items) = build_thread_post_media_items_with_zoom(
                    ctx.with_layout(stream_avail_nested_w + 24.0, available_h, 110.0),
                    info.board_code,
                    info.thread_no,
                    quoted_post,
                    &child_path,
                    PostMediaLayoutConfig {
                        max_inner_width: (avail_nested_outer_w - 16.0).max(160.0),
                        max_expanded_height: available_h,
                        col_gap: 10.0,
                        extra_min_text_width: 0.0,
                    },
                    is_nested_focused,
                    for_screenshot,
                    |att_idx| {
                        if for_screenshot {
                            crate::gui::components::post_card::PostAttachmentCallbacks::default()
                        } else {
                            crate::gui::components::post_card::PostAttachmentCallbacks {
                                on_toggle_media: Some(post_stream_event(
                                    PostStreamMessage::ToggleExpandAttachment {
                                        path: child_path.clone(),
                                        attachment_idx: att_idx,
                                    },
                                )),
                                on_toggle_zoom: Some(post_stream_event(
                                    PostStreamMessage::ToggleZoomAttachment {
                                        path: child_path.clone(),
                                        attachment_idx: att_idx,
                                    },
                                )),
                                on_open_external: Some(post_stream_event(
                                    PostStreamMessage::OpenAttachmentExternal {
                                        post_no: info.external_media_no,
                                        attachment_idx: att_idx,
                                    },
                                )),
                                on_select: Some(post_stream_event(
                                    PostStreamMessage::SelectAttachment {
                                        path: child_path.clone(),
                                        attachment_idx: att_idx,
                                    },
                                )),
                                on_save_as: Some(post_stream_event(
                                    PostStreamMessage::SaveAttachmentMedia {
                                        path: child_path.clone(),
                                        attachment_idx: att_idx,
                                        save_as: true,
                                    },
                                )),
                                on_play_soundpost: Some(post_stream_event(
                                    PostStreamMessage::PlayAttachmentSoundpost {
                                        post_no: info.external_media_no,
                                        attachment_idx: att_idx,
                                    },
                                )),
                            }
                        }
                    },
                );

                let nested_u_spec = build_projected_nested_post_spec(
                    info,
                    scale,
                    scry_iced::CardPadding {
                        top: 6.0,
                        right: 8.0,
                        bottom: 6.0,
                        left: 8.0,
                    },
                    for_screenshot,
                    None,
                    available_h,
                    deeper_max_row_w,
                    0.0,
                    ctx.timestamp_display_mode,
                );
                let (nested_card_len, nested_outer_w) = resolve_universal_post_card_width(
                    ctx,
                    stream_avail_nested_w,
                    &nested_u_spec,
                    avail_nested_outer_w,
                    stream_avail_nested_w,
                );
                max_row_width = max_row_width.max(nested_outer_w + 24.0);

                let nested_bg = scry_iced::nested_card_surface(&p, child_idx % 2 != 0);
                let nested_file_info_el = info.unavailable_file_info.as_ref().map(|f_str| {
                    text(f_str.clone())
                        .size((11.0 * scale).round())
                        .color(p.text_muted)
                        .boxed()
                });

                let matches_active_pid = quoted_post
                    .normalized_poster_id()
                    .is_some_and(|pid| ctx.tab_state.active_poster_id() == Some(pid));
                let nested_pid_count = quoted_post
                    .normalized_poster_id()
                    .map(|pid| ctx.tab_state.poster_id_count(pid).max(1));
                let nested_pid_click = (!for_screenshot)
                    .then(|| {
                        quoted_post.normalized_poster_id().map(|pid| {
                            post_stream_event(PostStreamMessage::TogglePosterIdHighlight(
                                pid.to_string(),
                            ))
                        })
                    })
                    .flatten();

                let mut card = PostCard::new(quoted_post, child_idx, palette)
                    .flag_from_ctx(ctx)
                    .id(post_path_card_id(&child_path))
                    .body_id(post_body_path_card_id(&child_path))
                    .for_screenshot(for_screenshot)
                    .padding(8)
                    .card_width(nested_card_len)
                    .font_scale(ctx.font_scale)
                    .number_prefix(info.number_prefix.clone())
                    .focused(is_nested_focused)
                    .is_you(info.is_you)
                    .quotes_you(info.quotes_you)
                    .highlighted_by_filter(matches_active_pid)
                    .poster_id_badge(nested_pid_count, matches_active_pid, nested_pid_click)
                    .background(nested_bg)
                    .file_info(nested_file_info_el)
                    .media_items(nested_media_items)
                    .replies_row(replies_row)
                    .comment(comment_el);

                if let Some(ref lbl) = info.source_pill_label {
                    let source_badge_inner = container(
                        text(lbl.clone())
                            .size(badge_font)
                            .wrapping(Wrapping::None)
                            .color(p.accent),
                    )
                    .padding([1.0, badge_h_pad * 0.5])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_input.into()),
                        border: iced::Border {
                            color: p.border_color,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    });
                    if for_screenshot {
                        card = card.push_leading_header(source_badge_inner);
                    } else {
                        let source_badge = mouse_area(source_badge_inner)
                            .on_press(post_stream_event(PostStreamMessage::OpenThread {
                                board_code: info.board_code.to_string(),
                                thread_no: info.thread_no,
                                post_no: info.post_key,
                            }))
                            .interaction(iced::mouse::Interaction::Pointer);
                        card = card.push_leading_header(source_badge);
                    }
                }

                if !for_screenshot {
                    let unnest_btn = chan_unnest_close_button(
                        parent_path.to_vec(),
                        quoted_no,
                        badge_font,
                        badge_h_pad,
                        p,
                    );
                    let num_right_msg = if info.is_cross {
                        post_stream_event(PostStreamMessage::OpenThread {
                            board_code: info.board_code.to_string(),
                            thread_no: info.thread_no,
                            post_no: info.post_key,
                        })
                    } else {
                        post_stream_event(PostStreamMessage::QuoteRightClicked {
                            target: QuoteTarget::Local(info.post_key),
                        })
                    };
                    card = card
                        .push_right_header(unnest_btn)
                        .on_number_click(post_stream_event(PostStreamMessage::QuotePostInThread {
                            board_code: info.board_code.to_string(),
                            thread_no: info.thread_no,
                            post_no: info.post_key,
                        }))
                        .on_number_right_click(num_right_msg)
                        .on_press(post_stream_event(PostStreamMessage::NestedPostFocused(
                            child_path,
                        )));
                }

                for child in deeper_children {
                    card = card.push_extra_child(child);
                }

                let row_len = if matches!(nested_card_len, Length::Fixed(_)) {
                    Length::Fixed(nested_outer_w + 24.0)
                } else {
                    Length::Fill
                };
                let mut nested_card_el = card.view();
                if !for_screenshot
                    && let Some(ch) = ctx.hover_channel
                {
                    let hover_keys = crate::core::quote_hover::chan_nested_hover_target_keys(
                        info.is_cross,
                        info.board_code,
                        info.thread_no,
                        info.post_key,
                    );
                    nested_card_el = scry_iced::quote_hover_target_any(
                        nested_card_el,
                        hover_keys,
                        ch.clone(),
                        palette,
                    );
                }
                elements.push(universal_card_nested_rail_with_indent(
                    nested_card_el,
                    24.0,
                    row_len,
                    is_nested_focused,
                    for_screenshot,
                    palette,
                ));
            }
        }
    }

    (elements, max_row_width)
}

fn chan_unnest_close_button<'a>(
    unnest_path: Vec<u64>,
    quoted_no: u64,
    badge_font: f32,
    badge_h_pad: f32,
    p: scry_iced::AppPalette,
) -> Element<'a, ChanIcedEvent> {
    let rest_fg = scry_iced::theme::contrast_text_on_color(&p, p.danger);
    let hover_fg = scry_iced::theme::contrast_text_on_color(&p, p.danger_hover);
    let btn = button(scry_iced::icons::hover_icon(
        scry_core::IconId::Xmark,
        badge_font,
        rest_fg,
        hover_fg,
    ))
    .on_press(post_stream_event(PostStreamMessage::QuoteLeftClicked {
        path: unnest_path,
        target: QuoteTarget::Local(quoted_no),
    }))
    .padding([2.0, badge_h_pad * 0.5])
    .style(move |_theme, status| {
        let hovered = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        let bg = if hovered { p.danger_hover } else { p.danger };
        iced::widget::button::Style {
            background: Some(bg.into()),
            text_color: scry_iced::theme::contrast_text_on_color(&p, bg),
            border: iced::Border {
                radius: 3.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    })
    .boxed();
    scry_iced::icons::with_tooltip(btn, "Close", &p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::app::state::{ChanTabViewCache, TabSession};
    use crate::model::api::ChanSite;
    use crate::model::repository::ChanRepository;
    use crate::model::settings::{GalleryLayoutMode, TestSandbox};
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::operation::Outcome;
    use iced::advanced::widget::{Operation, Tree};
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};

    struct HdrRowBounds {
        row: Rectangle,
        text: Rectangle,
        close_btn: Rectangle,
    }

    fn find_hdr_row_bounds(tree: &Tree, origin: iced::Point) -> Option<HdrRowBounds> {
        let abs_x = origin.x + tree.translation.x;
        let abs_y = origin.y + tree.translation.y;
        let rect = Rectangle {
            x: abs_x,
            y: abs_y,
            width: tree.size.width,
            height: tree.size.height,
        };
        if tree.children.len() == 2 {
            let c0 = &tree.children[0];
            let c1 = &tree.children[1];
            if c0.size.width > 100.0 && c1.size.width > 8.0 && c1.size.width < 60.0 {
                let r0 = Rectangle {
                    x: abs_x + c0.translation.x,
                    y: abs_y + c0.translation.y,
                    width: c0.size.width,
                    height: c0.size.height,
                };
                let r1 = Rectangle {
                    x: abs_x + c1.translation.x,
                    y: abs_y + c1.translation.y,
                    width: c1.size.width,
                    height: c1.size.height,
                };
                return Some(HdrRowBounds {
                    row: rect,
                    text: r0,
                    close_btn: r1,
                });
            }
        }
        let next_origin = iced::Point::new(abs_x, abs_y);
        for child in &tree.children {
            if let Some(found) = find_hdr_row_bounds(child, next_origin) {
                return Some(found);
            }
        }
        None
    }

    #[tokio::test]
    async fn test_nested_status_not_found_close_button_does_not_overlap_text() {
        let sandbox = TestSandbox::new("nested_status_close_overlap");
        let repo = ChanRepository::from_site(ChanSite::four_chan(), sandbox.path());
        let session = TabSession::with_default_viewport(false, 900.0, 700.0);
        let view_cache = ChanTabViewCache::new();
        let media = scry_iced::MediaCache::new();
        let palette = scry_iced::DARK_PALETTE;

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("headless renderer");

        let mut cases: Vec<(PostCardWidthMode, f32, f32)> = vec![
            (PostCardWidthMode::Tight, 900.0, 1.0),
            (PostCardWidthMode::Tight, 900.0, 1.3),
            (PostCardWidthMode::Fixed, 900.0, 1.3),
        ];
        // Sweep across the squeeze band where single-line text width is near the row width
        for w in (260..=480).step_by(10) {
            cases.push((PostCardWidthMode::Expand, w as f32, 1.0));
        }

        for (mode, viewport_width, font_scale) in cases {
            let ctx = ViewContext {
                tab_id: 1,
                tab_state: &session,
                view_cache: &view_cache,
                repo: &repo,
                is_private: false,
                media: &media,
                viewport_width,
                viewport_height: 700.0,
                max_thumbnail_size: 200.0,
                highlight_matches: None,
                ui_font_size: scry_core::DEFAULT_UI_FONT_SIZE_PT,
                font_scale,
                op_comment_max_height: 0.0,
                post_card_width_mode: mode,
                post_card_max_width: 440.0,
                gallery_layout_mode: GalleryLayoutMode::Tight,
                show_flag_names: false,
                palette: &palette,
                filters: &[],
                is_refreshing: false,
                image_scaling_mode: scry_core::ImageScalingMode::TiledCpu,
                timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
                smooth_wheel_scrolling: false,
                scale_factor: 1.0,
                modifiers: iced::keyboard::Modifiers::empty(),
                hint_mode: None,
                hover_channel: None,
                quote_hover_preview: false,
            };

            let status_str =
                "↳ /sci/#17122986 — Not found on remote site or external archives";
            let node = ProjectedNestedReply {
                child_idx: 0,
                quoted_no: 17122986,
                path: vec![17122988, 17122986],
                is_cross: false,
                is_focused: false,
                kind: ProjectedNestedKind::Status {
                    kind: NestedStatusKind::NotFound,
                    board_code: "sci",
                    post_key: 17122986,
                    quote_header: "↳ /sci/#17122986".to_string(),
                    status_label: status_str.to_string(),
                },
            };

            let (mut els, _max_w) =
                render_projected_nested_nodes(&[17122988], &[node], false, ctx);
            let mut root = els.pop().expect("status card element");
            let mut tree = Tree::empty();
            tree.diff(&mut root);
            root.layout(
                &mut tree,
                &renderer,
                &Limits::new(Size::ZERO, Size::new(viewport_width, 700.0)),
            );

            // Also confirm via Operation::text that the exact status text bounds don't overlap the close button
            struct TextBoundsOp {
                needle: &'static str,
                bounds: Option<Rectangle>,
            }
            impl Operation<Option<Rectangle>> for TextBoundsOp {
                fn traverse(
                    &mut self,
                    operate: &mut dyn FnMut(&mut dyn Operation<Option<Rectangle>>),
                ) {
                    operate(self);
                }
                fn text(
                    &mut self,
                    _id: Option<&iced::widget::Id>,
                    bounds: Rectangle,
                    text: &mut dyn iced::advanced::widget::operation::Text,
                ) {
                    if text.text().contains(self.needle) {
                        self.bounds = Some(bounds);
                    }
                }
                fn finish(&self) -> Outcome<Option<Rectangle>> {
                    Outcome::Some(self.bounds)
                }
            }
            let vp = Rectangle::with_size(Size::new(viewport_width, 700.0));
            let mut op = TextBoundsOp {
                needle: "Not found on remote site",
                bounds: None,
            };
            let tree_size = tree.size;
            root.operate(
                &mut tree,
                Layout::new(tree_size),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            let text_op_bounds = match op.finish() {
                Outcome::Some(Some(b)) => b,
                _ => panic!("status text must be present in layout"),
            };

            let hdr = find_hdr_row_bounds(&tree, iced::Point::ORIGIN)
                .expect("hdr_row with [text(Fill), close_btn] should exist");
            assert!(
                hdr.close_btn.width >= 14.0,
                "mode={mode:?} vp={viewport_width} font_scale={font_scale}: close button was starved ({:?})",
                hdr.close_btn
            );
            assert!(
                hdr.text.x + hdr.text.width <= hdr.close_btn.x + 0.5
                    && text_op_bounds.x + text_op_bounds.width <= hdr.close_btn.x + 0.5,
                "mode={mode:?} vp={viewport_width} font_scale={font_scale}: status text ({:?}, op={text_op_bounds:?}) overlaps close button ({:?}) inside row ({:?})",
                hdr.text,
                hdr.close_btn,
                hdr.row
            );
            assert!(
                hdr.close_btn.x + hdr.close_btn.width <= hdr.row.x + hdr.row.width + 0.5,
                "mode={mode:?} vp={viewport_width} font_scale={font_scale}: close button ({:?}) overflows row ({:?})",
                hdr.close_btn,
                hdr.row
            );
        }
    }
}
