use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use scry_core::{CardPadding, HeaderItemSpec};
use scry_iced::{
    KeyedVirtualColumn, PLACEHOLDER_KEY, PageLayout, StreamScrollFilter, Toolbar, ViewEvent,
    VirtualSliceMountSpec, mount_virtual_stream_slice, should_emit_stream_scroll, toolbar_button,
    toolbar_disabled_button_style, toolbar_toggle_button,
};
use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, Id};
use iced::{Alignment, Element, Length, Widget};

use crate::gui::components::container_merged_view::{
    container_gallery_post_card_id, container_post_body_card_id, container_post_card_id,
    CONTAINER_SCROLLABLE_ID,
};
use crate::core::geometry::{
    GalleryTileRef, project_gallery_tiles, project_stream_gallery_tiles_for_posts,
};
use crate::gui::components::post_card::{
    PostCard, PostCardSpecParams, PostMediaLayoutConfig, StreamPostGeometryParams,
    build_post_universal_card_spec, build_stream_post_universal_card_spec,
    build_thread_post_media_items_with_zoom, compute_stream_post_card_geometry,
    post_media_spec_from_metadata, resolve_universal_post_card_width, stream_item_cache_key,
};
use crate::gui::components::rich_comment::{render_selectable_comment_with_you, QuoteAction};
use crate::gui::components::thread_view::{
    gallery_post_card_id, post_body_card_id, post_card_id, ThreadViewMode, THREAD_SCROLLABLE_ID,
};
use crate::gui::components::{PostStreamMessage, ViewContext};
use crate::gui::iced_view::{ChanIcedEvent, ChanViewMessage, post_stream_event};
use crate::model::session::{PostStream, StreamIndexData, StreamPostRef};
use crate::model::settings::PostCardWidthMode;
use crate::model::tab::{ChanRoute, TabKind};

const THREAD_PLACEHOLDER_KEY: u64 = PLACEHOLDER_KEY - 1;
const CONTAINER_PLACEHOLDER_KEY: u64 = PLACEHOLDER_KEY - 2;
const CF_BANNER_KEY: u64 = PLACEHOLDER_KEY - 3;

pub(crate) fn build_chan_auth_recovery_banner_iced<'a>(
    tab_id: crate::model::tab::TabId,
    base_state: &scry_core::AuthRecoveryState,
    cookie_store: &scry_plugin_sdk::SharedCookieStore,
    is_private: bool,
    cross_child_key: Option<u64>,
    font_scale: f32,
    palette: &scry_iced::AppPalette,
) -> Element<'a, ChanIcedEvent> {
    let unmatched =
        cookie_store.has_unverified_clearance_ua_in_context(&base_state.domain, is_private);
    let state = base_state.clone().with_unmatched_user_agent(unmatched);
    let active_src = cookie_store.cookie_import_source();
    let src_opts = cookie_store.available_import_sources();
    let domain = state.domain.clone();
    let browser_url = state.browser_url.clone();
    let scope = crate::core::chan_auth_recovery_scope(tab_id, cross_child_key);

    scry_iced::AuthRecoveryBanner::new(&state, palette)
        .scope(scope)
        .font_scale(font_scale)
        .import_source(&active_src, &src_opts)
        .on_action(move |action| {
            post_stream_event(PostStreamMessage::AuthRecovery {
                cross_child_key,
                domain: domain.clone(),
                browser_url: browser_url.clone(),
                action,
            })
        })
        .into_element()
}

/// Identifies whether `PostStreamView` is rendering a single thread or a merged container stream.
#[derive(Clone, Copy)]
pub enum PostStreamVariant<'a> {
    Thread {
        board_code: &'a str,
        thread_no: u64,
        auto_update: bool,
        auto_update_secs: u64,
        unread_count: usize,
        is_dead: bool,
    },
    Container {
        container_title: &'a str,
        child_thread_count: usize,
    },
}

impl<'a> PostStreamVariant<'a> {
    fn is_container(&self) -> bool {
        matches!(self, Self::Container { .. })
    }

    fn default_board(&self) -> &'a str {
        match self {
            Self::Thread { board_code, .. } => board_code,
            Self::Container { .. } => "",
        }
    }

    fn scroller_id(&self) -> Id {
        if self.is_container() {
            Id::new(CONTAINER_SCROLLABLE_ID)
        } else {
            Id::new(THREAD_SCROLLABLE_ID)
        }
    }

    fn card_id(&self, post_no: u64) -> Id {
        if self.is_container() {
            container_post_card_id(post_no)
        } else {
            post_card_id(post_no)
        }
    }

    fn body_id(&self, post_no: u64) -> Id {
        if self.is_container() {
            container_post_body_card_id(post_no)
        } else {
            post_body_card_id(post_no)
        }
    }

    fn gallery_card_id(&self, post_no: u64) -> Id {
        if self.is_container() {
            container_gallery_post_card_id(post_no)
        } else {
            gallery_post_card_id(post_no)
        }
    }

    fn tab_kind(&self) -> TabKind {
        match self {
            Self::Thread {
                board_code,
                thread_no,
                ..
            } => TabKind::View(ChanRoute::Thread {
                board_code: (*board_code).to_string(),
                thread_no: *thread_no,
                title: String::new(),
                site: "4chan".to_string(),
            }),
            Self::Container { .. } => TabKind::Container,
        }
    }
}

/// Unified GUI renderer for both single-thread (`ThreadView`) and merged-container (`ContainerMergedView`) post streams.
pub struct PostStreamView;

impl PostStreamView {
    pub fn view<'a>(
        variant: PostStreamVariant<'a>,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, ChanIcedEvent> {
        let palette = ctx.palette;
        let p = *palette;
        let view_mode = ctx.tab_state.view_mode();
        let search_filter = ctx.tab_state.search_filter();
        let stream = ctx
            .tab_state
            .post_stream_with_board(variant.default_board());

        let stream_index = ctx.tab_state.stream_index();
        let total_posts = stream.as_ref().map(|s| s.len()).unwrap_or(0);
        let total_images = stream_index.total_images;

        let all_btn = toolbar_toggle_button(
            "All Posts",
            view_mode == ThreadViewMode::All,
            palette,
            post_stream_event(PostStreamMessage::ViewModeChanged(ThreadViewMode::All)),
        );

        let images_btn = scry_iced::icons::toolbar_icon_toggle_button(
            scry_core::IconId::Camera,
            11.5,
            "Images",
            12.0,
            view_mode == ThreadViewMode::ImagesOnly,
            palette,
            post_stream_event(PostStreamMessage::ViewModeChanged(
                ThreadViewMode::ImagesOnly,
            )),
        );

        let gallery_btn = scry_iced::icons::toolbar_icon_toggle_button(
            scry_core::IconId::Image,
            11.5,
            "Gallery",
            12.0,
            view_mode == ThreadViewMode::Gallery,
            palette,
            post_stream_event(PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery)),
        );

        let mut toolbar = Toolbar::new(palette);
        let mut auto_btn_opt: Option<Element<'a, ChanIcedEvent>> = None;

        match variant {
            PostStreamVariant::Thread {
                board_code,
                thread_no,
                auto_update,
                auto_update_secs,
                unread_count,
                is_dead,
            } => {
                let back_btn = toolbar_button(
                    format!("← /{}/", board_code),
                    palette,
                    post_stream_event(PostStreamMessage::BackToBoard),
                );
                toolbar = toolbar
                    .push_left(back_btn)
                    .title(format!("Thread #{}", thread_no))
                    .push_pill(format!("{} posts", total_posts))
                    .push_pill(format!("{} images", total_images));

                if let Some(unique_pill) = ctx.tab_state.thread_unique_posters_pill() {
                    toolbar = toolbar.push_pill(unique_pill);
                }

                if is_dead {
                    let dead_fg = scry_iced::theme::contrast_text_on_color(&p, p.danger);
                    let dead_badge = container(
                        text("404")
                            .size(11)
                            .wrapping(Wrapping::None)
                            .color(dead_fg),
                    )
                    .padding([3, 7])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.danger.into()),
                        border: iced::Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                    toolbar = toolbar.push_left(dead_badge);
                }

                if let Some(domain) = ctx
                    .tab_state
                    .thread_data()
                    .and_then(|t| t.external_archive_source.as_deref())
                {
                    toolbar = toolbar.push_left(
                        container(scry_iced::icons::icon_label(
                            scry_core::IconId::BoxArchive,
                            10.5,
                            p.text_muted,
                            domain.to_string(),
                            11.0,
                            p.text_muted,
                        ))
                        .padding([3, 7])
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(p.bg_card.into()),
                            border: iced::Border {
                                color: p.border_color,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        })
                        .boxed(),
                    );
                }

                if let Some(archive_controls) = scry_iced::view_archive_toolbar_controls(
                    ctx.tab_state.archive_state(),
                    ctx.is_private,
                    !ctx.tab_state.is_fully_archived(),
                    p,
                    post_stream_event(PostStreamMessage::ToggleArchiveThread),
                    post_stream_event(PostStreamMessage::ArchiveThreadFullMedia),
                ) {
                    toolbar = toolbar.push_left(archive_controls);
                }

                if unread_count > 0 {
                    let unread_you = ctx.tab_state.unread_you_count();
                    let badge_label = if unread_you > 0 {
                        format!("▼ +{} new ({} You)", unread_count, unread_you)
                    } else {
                        format!("▼ +{} new", unread_count)
                    };
                    let badge_bg = if unread_you > 0 {
                        p.accent_orange
                    } else {
                        p.accent_green
                    };
                    let badge_fg = scry_iced::theme::contrast_text_on_color(&p, badge_bg);
                    let unread_badge = button(
                        text(badge_label)
                            .size(12)
                            .wrapping(Wrapping::None)
                            .color(badge_fg),
                    )
                    .padding([4, 8])
                    .style(move |_theme, _status| iced::widget::button::Style {
                        background: Some(badge_bg.into()),
                        border: iced::Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        text_color: badge_fg,
                        ..Default::default()
                    })
                    .on_press(post_stream_event(PostStreamMessage::JumpToNewPosts));
                    toolbar = toolbar.push_left(unread_badge);
                }

                let auto_btn = if is_dead {
                    button(scry_iced::icons::icon_label(
                        scry_core::IconId::Clock,
                        11.5,
                        p.text_muted,
                        "Auto: OFF (Dead)",
                        12.0,
                        p.text_muted,
                    ))
                    .padding([4, 8])
                    .style(move |_theme, _status| toolbar_disabled_button_style(&p))
                    .boxed()
                } else {
                    let label = if auto_update {
                        format!("Auto ({}s): ON", auto_update_secs)
                    } else {
                        format!("Auto ({}s): OFF", auto_update_secs)
                    };
                    scry_iced::icons::toolbar_icon_toggle_button(
                        scry_core::IconId::Clock,
                        11.5,
                        label,
                        12.0,
                        auto_update,
                        palette,
                        post_stream_event(PostStreamMessage::ToggleAutoUpdate),
                    )
                };
                auto_btn_opt = Some(auto_btn);
            }
            PostStreamVariant::Container {
                container_title,
                child_thread_count,
            } => {
                toolbar = toolbar
                    .push_left(scry_iced::icons::icon_label(
                        scry_core::IconId::Folder,
                        13.5,
                        p.text_primary,
                        container_title.to_string(),
                        14.0,
                        p.text_primary,
                    ))
                    .push_pill(format!("{} threads", child_thread_count))
                    .push_pill(format!("{} posts", total_posts))
                    .push_pill(format!("{} images", total_images));
                let bg_wave = ctx.tab_state.background_refresh_wave();
                if bg_wave.is_active() {
                    auto_btn_opt = Some(
                        container(scry_iced::icons::icon_label(
                            scry_core::IconId::Clock,
                            11.0,
                            p.text_muted,
                            bg_wave.auto_button_label("Auto"),
                            11.0,
                            p.text_muted,
                        ))
                        .padding([3, 7])
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(p.bg_card.into()),
                            border: iced::Border {
                                color: p.border_color,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        })
                        .boxed(),
                    );
                }
            }
        }

        toolbar = toolbar.refresh(
            ctx.is_refreshing,
            post_stream_event(PostStreamMessage::Refresh),
        );

        let you_reply_count = ctx
            .tab_state
            .visible_you_reply_indices(&variant.tab_kind(), ctx.filters)
            .len();
        if you_reply_count > 0 {
            let you_replies_btn = scry_iced::icons::toolbar_icon_label_button(
                scry_core::IconId::Reply,
                11.0,
                format!("{} (You)", you_reply_count),
                12.0,
                palette,
                None,
                post_stream_event(PostStreamMessage::JumpToNextYouReply),
            );
            toolbar = toolbar.push_left(you_replies_btn);
        }

        let reply_btn = scry_iced::icons::toolbar_icon_toggle_button(
            scry_core::IconId::Pen,
            11.5,
            "Reply",
            12.0,
            ctx.tab_state.draft().is_open,
            palette,
            post_stream_event(PostStreamMessage::ToggleQuickReply),
        );

        let selected_count = ctx.tab_state.selected_posts().len();
        let selected_mode_label = if selected_count > 0 {
            format!("Selected ({})", selected_count)
        } else {
            "Selected".to_string()
        };
        let selected_mode_target = if view_mode == ThreadViewMode::SelectedOnly {
            ThreadViewMode::All
        } else {
            ThreadViewMode::SelectedOnly
        };
        let selected_btn = scry_iced::icons::toolbar_icon_toggle_button(
            scry_core::IconId::Check,
            11.5,
            selected_mode_label,
            12.0,
            view_mode == ThreadViewMode::SelectedOnly,
            palette,
            post_stream_event(PostStreamMessage::ViewModeChanged(selected_mode_target)),
        );
        let shot_post_label = if selected_count > 0 {
            format!("Selected ({})", selected_count)
        } else {
            "Post".to_string()
        };
        let shot_post_btn = scry_iced::icons::toolbar_icon_label_button(
            scry_core::IconId::Camera,
            11.5,
            shot_post_label,
            12.0,
            palette,
            None,
            post_stream_event(PostStreamMessage::ScreenshotSelectedPosts),
        );
        let shot_thread_btn = scry_iced::icons::toolbar_icon_label_button(
            scry_core::IconId::Camera,
            11.5,
            "Thread",
            12.0,
            palette,
            None,
            post_stream_event(PostStreamMessage::ScreenshotThread),
        );

        toolbar = toolbar
            .push_left(reply_btn)
            .push_left(shot_post_btn)
            .push_left(shot_thread_btn);

        if selected_count > 0 {
            let clear_sel_btn = scry_iced::icons::toolbar_icon_label_button(
                scry_core::IconId::Xmark,
                11.0,
                format!("Clear ({})", selected_count),
                12.0,
                palette,
                None,
                post_stream_event(PostStreamMessage::ClearSelectedPosts),
            );
            toolbar = toolbar.push_left(clear_sel_btn);
        }

        toolbar = toolbar
            .push_right(all_btn)
            .push_right(images_btn)
            .push_right(gallery_btn)
            .push_right(selected_btn)
            .search_for_tab(ctx.tab_id, "Filter", search_filter, |q| {
                post_stream_event(PostStreamMessage::FilterChanged(q))
            });

        if let Some(auto_btn) = auto_btn_opt {
            toolbar = toolbar.push_right(auto_btn);
        }

        let toolbar_container = toolbar.view();
        let owned_palette = *palette;
        let owned_matches: Option<Arc<[usize]>> = ctx.highlight_matches.map(Arc::from);
        let tab_id = ctx.tab_id;
        let tab_state = ctx.tab_state;
        let view_cache = ctx.view_cache;
        let repo = ctx.repo;
        let is_private = ctx.is_private;
        let media = ctx.media;
        let max_thumbnail_size = ctx.max_thumbnail_size;
        let font_scale = ctx.font_scale;
        let op_comment_max_height = ctx.op_comment_max_height;
        let post_card_width_mode = ctx.post_card_width_mode;
        let post_card_max_width = ctx.post_card_max_width;
        let gallery_layout_mode = ctx.gallery_layout_mode;
        let show_flag_names = ctx.show_flag_names;
        let filters = ctx.filters;
        let is_refreshing = ctx.is_refreshing;
        let image_scaling_mode = ctx.image_scaling_mode;
        let timestamp_display_mode = ctx.timestamp_display_mode;
        let smooth_wheel_scrolling = ctx.smooth_wheel_scrolling;
        let scale_factor = ctx.scale_factor;
        let modifiers = ctx.modifiers;
        let hint_mode_owned = ctx.hint_mode.cloned();
        let hover_channel_owned = ctx.hover_channel.cloned();
        let quote_hover_preview = ctx.quote_hover_preview;

        let body_content: Element<'a, ChanIcedEvent> =
            iced::widget::responsive(move |body_size| {
                let ctx = ViewContext {
                    tab_id,
                    tab_state,
                    view_cache,
                    repo,
                    is_private,
                    media,
                    viewport_width: body_size.width,
                    viewport_height: body_size.height,
                    max_thumbnail_size,
                    highlight_matches: owned_matches.as_deref(),
                    font_scale,
                    op_comment_max_height,
                    post_card_width_mode,
                    post_card_max_width,
                    gallery_layout_mode,
                    show_flag_names,
                    palette: &owned_palette,
                    filters,
                    is_refreshing,
                    image_scaling_mode,
                    timestamp_display_mode,
                    smooth_wheel_scrolling,
                    scale_factor,
                    modifiers,
                    hint_mode: hint_mode_owned.as_ref(),
                    hover_channel: hover_channel_owned.as_ref(),
                    quote_hover_preview,
                };
                let palette = ctx.palette;
                let stream = ctx
                    .tab_state
                    .post_stream_with_board(variant.default_board());
                let stream_index = ctx.tab_state.stream_index();

                if view_mode == ThreadViewMode::Gallery {
                    let vis = ctx
                        .tab_state
                        .stream_visibility(variant.default_board(), ctx.filters);
                    let gallery_tiles: Vec<GalleryTileRef<'a>> = stream
                        .as_ref()
                        .map(|s| project_gallery_tiles(s, &vis.visible_indices))
                        .unwrap_or_default();

                    let avail_w = (ctx.viewport_width - 2.0 * crate::core::geometry::GRID_VIEWPORT_PADDING)
                        .max(crate::core::geometry::GALLERY_CARD_OUTER_WIDTH);
                    let grid_layout = scry_core::UniformGridLayout::from_item_heights(
                        gallery_tiles.len(),
                        avail_w,
                        crate::core::geometry::GALLERY_CARD_OUTER_WIDTH,
                        crate::core::geometry::GRID_CARD_GAP,
                        crate::core::geometry::GRID_CARD_GAP,
                        |idx| {
                            let tile = &gallery_tiles[idx];
                            crate::gui::components::gallery_card::GalleryCard::<ChanIcedEvent>::exact_attachment_card_height(
                                tile.item.post,
                                tile.attachment_idx,
                                ctx.font_scale,
                                ctx.gallery_layout_mode,
                            )
                        },
                    );
                    let vstream = ctx.tab_state.stream();
                    let focused_tile_idx = gallery_tiles.iter().position(|tile| {
                        let pk = tile.item.post.stream_key();
                        let active_att = ctx
                            .tab_state
                            .active_attachment_at_path(&[pk], tile.attachment_count);
                        tile.item.index == vstream.focused_idx
                            && tile.attachment_idx == active_att
                    });

                    let gal_state_hash = ((grid_layout.cols as u64) << 8)
                        | ((ctx.gallery_layout_mode as u64) << 1)
                        | u64::from(variant.is_container());
                    let gal_geom_key = scry_iced::compute_stream_geometry_key(
                        ctx.viewport_width,
                        ctx.viewport_height,
                        ctx.font_scale,
                        ctx.post_card_width_mode,
                        0.0,
                        gal_state_hash,
                        false,
                    );
                    scry_iced::view_virtual_grid(
                        scry_iced::VirtualGridSpec {
                            layout: &grid_layout,
                            stream: vstream,
                            cache: &ctx.view_cache.gallery_layout_cache,
                            geometry_key: gal_geom_key,
                            scroller_id: variant.scroller_id(),
                            autoscroll_scope_key: ctx.tab_id,
                            viewport_height: ctx.viewport_height,
                            overscan_px: 600.0,
                            padding: crate::core::geometry::GRID_VIEWPORT_PADDING,
                            focused_item_idx: focused_tile_idx,
                            unvirtualized_row_threshold: 12,
                            cache_row_layouts: false,
                            center_rows: false,
                            smooth_wheel_scrolling: ctx.smooth_wheel_scrolling,
                            header: None,
                            footer: None,
                        },
                        |idx| {
                            let tile = &gallery_tiles[idx];
                            stream_item_cache_key(
                                variant.is_container(),
                                tile.item.board_code,
                                tile.tile_key,
                            )
                        },
                        |_| 0,
                        |idx| Self::view_gallery_tile(variant, &gallery_tiles[idx], false, ctx),
                        |vp| ViewEvent::View(ChanViewMessage::PostStreamScrolled(vp)),
                    )
                } else {
                    let vstream = ctx.tab_state.stream();
                    let geometry_key =
                        crate::gui::components::post_card::layout_geometry_key_with_card_width(
                            ctx.tab_state,
                            ctx.viewport_width,
                            ctx.viewport_height,
                            variant.is_container(),
                            ctx.font_scale,
                            ctx.post_card_width_mode,
                            ctx.post_card_max_width,
                            ctx.timestamp_display_mode,
                        );
                    if let Ok(mut guard) = ctx.view_cache.measured_layout_cache.write() {
                        guard.ensure_key(geometry_key);
                    }
                    let hint_active = ctx.hint_mode.is_some_and(|hm| hm.active);
                    let mut post_list = KeyedVirtualColumn::new(
                        Arc::clone(&ctx.view_cache.measured_layout_cache),
                        geometry_key,
                    )
                    .spacing(12.0)
                    .padding(12.0)
                    .cache_item_layouts(!hint_active);

                    if let Some(rec) = ctx.tab_state.auth_recovery() {
                        let banner = build_chan_auth_recovery_banner_iced(
                            ctx.tab_id,
                            rec,
                            ctx.repo.cookie_store(),
                            ctx.is_private,
                            None,
                            ctx.font_scale,
                            palette,
                        );
                        post_list.push(
                            CF_BANNER_KEY,
                            container(banner)
                                .padding(if stream.is_some() { 4 } else { 20 })
                                .center_x(Length::Fill)
                                .boxed(),
                        );
                    }

                    if let Some(ref stream) = stream {
                        let replies_map = &stream_index.replies_map;
                        let vis = ctx
                            .tab_state
                            .stream_visibility(variant.default_board(), ctx.filters);
                        let visible_items: Vec<StreamPostRef<'a>> = vis
                            .visible_indices
                            .iter()
                            .filter_map(|&idx| stream.get(idx))
                            .collect();
                        let focused_vis_idx = vis
                            .visible_indices
                            .binary_search(&vstream.focused_idx)
                            .ok();
                        let rendered_count = visible_items.len();

                        mount_virtual_stream_slice(
                            &mut post_list,
                            VirtualSliceMountSpec {
                                stream: vstream,
                                cache: &ctx.view_cache.measured_layout_cache,
                                geometry_key,
                                len: rendered_count,
                                focused_vis_idx,
                                spacing: 12.0,
                                unvirtualized: false,
                                skip_premeasure_below_threshold: true,
                                viewport_height_override: Some(ctx.viewport_height),
                            },
                            |vis_i| {
                                let item = &visible_items[vis_i];
                                stream_item_cache_key(
                                    variant.is_container(),
                                    item.board_code,
                                    item.post.stream_key(),
                                )
                            },
                            |vis_i, exact| {
                                let item = &visible_items[vis_i];
                                let is_matched = ctx
                                    .highlight_matches
                                    .is_some_and(|m| m.contains(&item.index));
                                compute_stream_post_card_geometry(
                                    ctx.tab_state,
                                    item,
                                    &stream_index,
                                    StreamPostGeometryParams {
                                        is_container: variant.is_container(),
                                        font_scale: ctx.font_scale,
                                        viewport_width: ctx.viewport_width,
                                        viewport_height: ctx.viewport_height,
                                        width_mode: ctx.post_card_width_mode,
                                        max_card_width: ctx.post_card_max_width,
                                        timestamp_display_mode: ctx.timestamp_display_mode,
                                    },
                                    is_matched,
                                    exact,
                                )
                            },
                            |vis_i, _| {
                                Self::view_single_post(
                                    variant,
                                    stream,
                                    visible_items[vis_i],
                                    replies_map,
                                    &stream_index,
                                    Some(geometry_key),
                                    false,
                                    ctx,
                                )
                                .0
                            },
                        );

                        if rendered_count == 0 && view_mode == ThreadViewMode::SelectedOnly {
                            post_list.push(
                                PLACEHOLDER_KEY,
                                container(
                                    text("No selected posts to display. Click ☐ on a post header or press 'Alt+s' to select posts.")
                                        .size(14)
                                        .color(p.text_muted),
                                )
                                .padding(24)
                                .center_x(Length::Fill)
                                .boxed(),
                            );
                        }
                    } else if ctx.tab_state.auth_recovery().is_none() {
                        match variant {
                            PostStreamVariant::Thread { is_dead, .. } => {
                                let empty_msg = if is_dead {
                                    column![
                                        text("404 Not Found").size(22).color(p.danger),
                                        text("This thread does not exist or has been pruned from the server.")
                                            .size(13)
                                            .color(p.text_secondary),
                                    ]
                                    .spacing(6)
                                    .align_x(Alignment::Center)
                                } else {
                                    column![text("Loading thread posts...").size(14).color(p.text_muted)]
                                        .align_x(Alignment::Center)
                                };
                                post_list.push(
                                    THREAD_PLACEHOLDER_KEY,
                                    container(empty_msg)
                                        .padding(32)
                                        .center_x(Length::Fill)
                                        .boxed(),
                                );
                            }
                            PostStreamVariant::Container {
                                child_thread_count, ..
                            } => {
                                post_list.push(
                                    CONTAINER_PLACEHOLDER_KEY,
                                    container(
                                        text(if child_thread_count == 0 {
                                            "No child threads inside this container. Add threads to view merged posts!"
                                        } else {
                                            "Loading merged child thread posts..."
                                        })
                                        .size(14)
                                        .color(p.text_muted),
                                    )
                                    .padding(24)
                                    .center_x(Length::Fill)
                                    .boxed(),
                                );
                            }
                        }
                    }

                    let scroll_filter = StreamScrollFilter::from_stream(vstream);
                    scry_iced::autoscroll_scrollable_keyed(
                        ctx.tab_id,
                        scrollable(post_list.into_element())
                            .id(variant.scroller_id())
                            .smooth_scroll(ctx.smooth_wheel_scrolling)
                            .on_scroll(move |scroll| {
                                should_emit_stream_scroll(scroll_filter, scroll)
                                    .then_some(ViewEvent::View(
                                        ChanViewMessage::PostStreamScrolled(scroll.viewport),
                                    ))
                            })
                            .height(Length::Fill),
                    )
                }
            })
            .boxed();

        // Always wrap `body_content` inside a `Stack` at child index 0 so toggling the
        // floating Poster ID overlay chip never changes `body_content`'s widget path in
        // Iced's `Tree::diff` (which would otherwise wipe `scrollable` state and jump to top).
        let mut layers: Vec<Element<'a, ChanIcedEvent>> = Vec::with_capacity(2);
        layers.push(body_content);
        if let Some(chip) = build_poster_id_overlay_chip(ctx.tab_state, palette) {
            layers.push(chip);
        }
        let body_with_overlay: Element<'a, ChanIcedEvent> = iced::widget::Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed();

        let page_el = PageLayout::view(toolbar_container, body_with_overlay, palette);
        let overlay_enabled =
            ctx.quote_hover_preview && ctx.hint_mode.is_none() && ctx.hover_channel.is_some() && stream.is_some();
        let channel = ctx.hover_channel.cloned().unwrap_or_default();
        let default_board = variant.default_board().to_string();
        let tab_id = ctx.tab_id;
        let tab_state = ctx.tab_state;
        let repo = ctx.repo;
        let is_private = ctx.is_private;
        let ts_mode = ctx.timestamp_display_mode;
        // Always keep `QuoteHoverPreviewOverlay` mounted at the root so toggling modals,
        // `HintMode`, or `quote_hover_preview` never flips the root widget tag in `Tree::diff`.
        scry_iced::QuoteHoverPreviewOverlay::new(
            page_el,
            channel,
            tab_id,
            overlay_enabled,
            *palette,
            ctx.font_scale,
            Some(ctx.media),
            move |key| {
                let scoped_repo = repo.for_site(tab_state.active_site_id());
                crate::core::quote_hover::resolve_chan_quote_hover_preview_card(
                    key,
                    &default_board,
                    tab_state,
                    Some(&scoped_repo),
                    is_private,
                    ts_mode,
                )
            },
        )
        .on_hover_change(move |key| {
            post_stream_event(PostStreamMessage::QuoteHoverChanged { tab_id, key })
        })
        .boxed()
    }

    pub fn render_screenshot_element<'a>(
        variant: PostStreamVariant<'a>,
        post_nos: &[u64],
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, ChanIcedEvent> {
        let p = *ctx.palette;
        let view_mode = ctx.tab_state.view_mode();
        let stream = ctx
            .tab_state
            .post_stream_with_board(variant.default_board());

        if view_mode == ThreadViewMode::Gallery {
            let mut cards = Vec::new();
            if let Some(ref stream) = stream {
                for tile in project_stream_gallery_tiles_for_posts(stream, post_nos) {
                    cards.push(Self::view_gallery_tile(variant, &tile, true, ctx));
                }
            }
            let gallery_grid = row(cards).spacing(12).wrap().vertical_spacing(12);
            container(gallery_grid)
                .padding(16)
                .width(Length::Fixed(ctx.viewport_width))
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_base.into()),
                    ..Default::default()
                })
                .boxed()
        } else {
            let mut max_card_outer_w = 0.0_f32;
            let mut post_cards = Vec::new();
            if let Some(ref stream) = stream {
                let stream_index = ctx.tab_state.stream_index();
                let replies_map = &stream_index.replies_map;
                for item in stream.iter() {
                    if !post_nos.contains(&item.post.stream_key())
                        && !post_nos.contains(&item.post.no)
                    {
                        continue;
                    }
                    let (card_el, card_w) = Self::view_single_post(
                        variant,
                        stream,
                        item,
                        replies_map,
                        &stream_index,
                        None,
                        true,
                        ctx,
                    );
                    max_card_outer_w = max_card_outer_w.max(card_w);
                    post_cards.push(card_el);
                }
            }
            let root_w = if ctx.post_card_width_mode == PostCardWidthMode::Expand
                || max_card_outer_w <= 0.0
            {
                Length::Fixed(ctx.viewport_width)
            } else {
                Length::Fixed((max_card_outer_w + 24.0).min(ctx.viewport_width).max(224.0))
            };
            let post_list = column(post_cards)
                .spacing(12)
                .padding(12)
                .width(root_w);
            container(post_list)
                .width(root_w)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_base.into()),
                    ..Default::default()
                })
                .boxed()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn view_single_post<'a>(
        variant: PostStreamVariant<'a>,
        stream: &PostStream<'a>,
        item: StreamPostRef<'a>,
        replies_map: &HashMap<u64, Vec<u64>>,
        stream_index: &StreamIndexData,
        geometry_key: Option<u64>,
        for_screenshot: bool,
        ctx: ViewContext<'a, '_>,
    ) -> (Element<'a, ChanIcedEvent>, f32) {
        let palette = ctx.palette;
        let p = *palette;
        let post = item.post;
        let post_key = post.stream_key();
        let idx = item.index;
        let board_code = item.board_code;
        let thread_no = item.thread_no;
        let current_path = vec![post_key];
        let is_focused = !for_screenshot && idx == ctx.tab_state.focused_idx();
        let is_matched = !for_screenshot
            && ctx
                .highlight_matches
                .map(|m| m.contains(&idx))
                .unwrap_or(false);

        let thumb_size = if variant.is_container() { 175.0 } else { 200.0 };
        let avail_stream_w = (ctx.viewport_width - 24.0).max(200.0);
        let max_card_outer_w = ctx.effective_max_card_width(avail_stream_w);
        let max_card_inner_w = (max_card_outer_w - 16.0)
            .min(ctx.viewport_width - 40.0)
            .max(160.0);
        let max_exp_h = (ctx.viewport_height - 140.0).max(120.0);
        let media_mode = ctx.tab_state.media_expansion_mode_at_path(&current_path);
        let is_root_focused = is_focused && ctx.tab_state.focused_nested_path().is_none();
        let vis = ctx.tab_state.cached_or_default_stream_visibility();
        let stub_reason = vis.collapsed_stub_reasons.get(&post_key);
        let is_highlighted_by_filter = vis.highlighted_post_keys.contains(&post_key);
        if !for_screenshot
            && let Some(reason) = stub_reason
            && !ctx.tab_state.is_filter_stub_expanded(post_key)
        {
            let stub_spec = scry_core::CollapsedCardStubSpec::new(
                crate::model::filter::format_post_stub_subject(post),
                Some(std::borrow::Cow::Borrowed(reason.as_str())),
            );
            let stub_u_spec = scry_core::UniversalCardSpec::from_collapsed_stub(
                &stub_spec,
                ctx.font_scale,
                8.0.into(),
                is_matched,
            );
            let (stub_len, stub_w) = match ctx.post_card_width_mode {
                PostCardWidthMode::Expand => (Length::Fill, avail_stream_w),
                PostCardWidthMode::Fixed => {
                    if ctx.post_card_max_width > 0.0 {
                        let w = ctx.effective_max_card_width(avail_stream_w);
                        (Length::Fixed(w), w)
                    } else {
                        (Length::Fill, avail_stream_w)
                    }
                }
                PostCardWidthMode::Tight => resolve_universal_post_card_width(
                    ctx,
                    avail_stream_w,
                    &stub_u_spec,
                    ctx.effective_max_card_width(avail_stream_w),
                    avail_stream_w,
                ),
            };
            let stub_el = scry_iced::UniversalCard::new(idx, palette)
                .id(variant.card_id(post_key))
                .width(stub_len)
                .font_scale(ctx.font_scale)
                .focused(is_root_focused)
                .matched(is_matched)
                .collapsed_stub(
                    stub_spec,
                    post_stream_event(PostStreamMessage::ToggleFilterStub(post_key)),
                )
                .into_element();
            return (stub_el, stub_w);
        }
        let (file_info_elements, media_items) = build_thread_post_media_items_with_zoom(
            ctx.with_thumbnail_size(thumb_size),
            board_code,
            thread_no,
            post,
            &current_path,
            PostMediaLayoutConfig {
                max_inner_width: max_card_inner_w,
                max_expanded_height: max_exp_h,
                col_gap: 12.0,
                extra_min_text_width: 0.0,
            },
            is_root_focused,
            for_screenshot,
            |att_idx| {
                if for_screenshot {
                    crate::gui::components::post_card::PostAttachmentCallbacks::default()
                } else {
                    crate::gui::components::post_card::PostAttachmentCallbacks {
                        on_toggle_media: Some(post_stream_event(
                            PostStreamMessage::ToggleExpandAttachment {
                                path: current_path.clone(),
                                attachment_idx: att_idx,
                            },
                        )),
                        on_toggle_zoom: Some(post_stream_event(
                            PostStreamMessage::ToggleZoomAttachment {
                                path: current_path.clone(),
                                attachment_idx: att_idx,
                            },
                        )),
                        on_open_external: Some(post_stream_event(
                            PostStreamMessage::OpenAttachmentExternal {
                                post_no: post.no,
                                attachment_idx: att_idx,
                            },
                        )),
                        on_select: Some(post_stream_event(PostStreamMessage::SelectAttachment {
                            path: current_path.clone(),
                            attachment_idx: att_idx,
                        })),
                        on_save_as: Some(post_stream_event(
                            PostStreamMessage::SaveAttachmentMedia {
                                path: current_path.clone(),
                                attachment_idx: att_idx,
                                save_as: true,
                            },
                        )),
                        on_play_soundpost: Some(post_stream_event(
                            PostStreamMessage::PlayAttachmentSoundpost {
                                post_no: post.no,
                                attachment_idx: att_idx,
                            },
                        )),
                    }
                }
            },
        );

        let empty_replies = Vec::new();
        let replies_to_this = replies_map.get(&post_key).unwrap_or(&empty_replies);
        let reply_pill_bg = if idx % 2 == 1 {
            p.bg_card
        } else {
            p.bg_card_alt
        };
        let reply_buttons = crate::gui::components::rich_comment::render_reply_backlinks_with_hints(
            replies_to_this.clone(),
            &current_path,
            reply_pill_bg,
            11.0,
            palette,
            ctx.tab_state.you_posts(),
            (!for_screenshot).then_some(ctx.hint_mode).flatten(),
            (!for_screenshot).then_some(ctx.hover_channel).flatten(),
            |action| match action {
                QuoteAction::LeftClicked { path, target } => {
                    post_stream_event(PostStreamMessage::QuoteLeftClicked { path, target })
                }
                QuoteAction::RightClicked { path, target } => {
                    post_stream_event(PostStreamMessage::QuoteRightClickedAt { path, target })
                }
            },
        );

        let enable_math_tags = ctx.board_has_math_tags(board_code);
        let op_no = Some(ctx.tab_state.op_no_for_post(post, false));
        let com_element: Option<Element<'a, ChanIcedEvent>> = post.com.as_ref().map(|com| {
            render_selectable_comment_with_you(
                ctx,
                com,
                &current_path,
                post_key,
                13.0,
                ctx.tab_state.you_posts(),
                op_no,
                enable_math_tags,
            )
        });

        let (nested_elements, nested_max_row_w) = Self::render_nested_replies(
            variant.is_container(),
            stream,
            &current_path,
            replies_map,
            stream_index,
            for_screenshot,
            ctx,
        );

        let is_you = ctx.tab_state.is_post_you(board_code, post);
        let quotes_you = ctx.tab_state.post_quotes_you(board_code, post);
        let is_selected = !for_screenshot && ctx.tab_state.is_post_selected(post_key);
        let avail_stream_w = (ctx.viewport_width - 24.0).max(200.0);
        let (card_width_len, card_outer_w) = match ctx.post_card_width_mode {
            PostCardWidthMode::Expand => (Length::Fill, avail_stream_w),
            PostCardWidthMode::Fixed => {
                if ctx.post_card_max_width > 0.0 {
                    let w = ctx.effective_max_card_width(avail_stream_w);
                    (Length::Fixed(w), w)
                } else {
                    (Length::Fill, avail_stream_w)
                }
            }
            PostCardWidthMode::Tight => {
                let cache_key =
                    stream_item_cache_key(variant.is_container(), board_code, post_key);
                let cached_w = if !for_screenshot
                    && nested_max_row_w <= 0.0
                    && let Some(expected_geom) = geometry_key
                    && let Ok(guard) = ctx.view_cache.measured_layout_cache.read()
                    && guard.geometry_key == expected_geom
                {
                    guard.card_widths.get(&cache_key).copied()
                } else {
                    None
                };
                let tight_w = if let Some(w) = cached_w {
                    w
                } else if post.attachment_count() >= 2 {
                    let mut u_spec = build_stream_post_universal_card_spec(
                        ctx.tab_state,
                        &item,
                        stream_index,
                        StreamPostGeometryParams {
                            is_container: variant.is_container(),
                            font_scale: ctx.font_scale,
                            viewport_width: ctx.viewport_width,
                            viewport_height: ctx.viewport_height,
                            width_mode: ctx.post_card_width_mode,
                            max_card_width: ctx.post_card_max_width,
                            timestamp_display_mode: ctx.timestamp_display_mode,
                        },
                        is_matched,
                    );
                    u_spec.min_inner_width = nested_max_row_w;
                    let (_, w) = resolve_universal_post_card_width(
                        ctx,
                        avail_stream_w,
                        &u_spec,
                        ctx.effective_max_card_width(avail_stream_w),
                        avail_stream_w,
                    );
                    if !for_screenshot
                        && nested_max_row_w <= 0.0
                        && let Some(expected_geom) = geometry_key
                        && let Ok(mut guard) = ctx.view_cache.measured_layout_cache.write()
                    {
                        guard.ensure_key(expected_geom);
                        guard.card_widths.insert(cache_key, w);
                    }
                    w
                } else {
                    let source_badge_desc = variant.is_container().then(|| {
                        crate::core::geometry::source_thread_badge_for_site(
                            post.site_id.as_ref(),
                            &ctx.repo.site().id,
                            board_code,
                            thread_no,
                            ctx.font_scale,
                        )
                    });
                    let mut leading_items = Vec::new();
                    if let Some(ref b) = source_badge_desc {
                        leading_items.push(HeaderItemSpec {
                            label: Cow::Borrowed(b.label.as_ref()),
                            font_size: b.font_size,
                            horizontal_padding: b.horizontal_padding,
                        });
                    }
                    let eff_exp_h = if max_exp_h > 0.0 {
                        max_exp_h
                    } else {
                        (ctx.viewport_height - 140.0).max(200.0)
                    };
                    let u_spec = build_post_universal_card_spec(PostCardSpecParams {
                        post,
                        font_scale: ctx.font_scale,
                        is_compact: false,
                        padding: CardPadding {
                            top: 8.0,
                            right: 8.0,
                            bottom: 8.0,
                            left: 8.0,
                        },
                        number_prefix: "#",
                        has_number_button: true,
                        has_select_button: !for_screenshot,
                        has_delete_button: !for_screenshot,
                        is_you,
                        quotes_you,
                        is_matched,
                        show_op_badge: true,
                        show_sticky_badge: true,
                        show_deleted_badge: true,
                        timestamp_display_mode: ctx.timestamp_display_mode,
                        leading_header_items: &leading_items,
                        trailing_header_items: &[],
                        right_header_items: &[],
                        show_file_info: post.has_file(),
                        file_info_override: None,
                        has_delete_bar: false,
                        media: post_media_spec_from_metadata(
                            post,
                            thumb_size,
                            eff_exp_h,
                            media_mode,
                        ),
                        show_subject_when_compact: false,
                        replies_count: replies_to_this.len(),
                        sample_reply_label: None,
                        clean_comment: stream_index
                            .clean_comments
                            .get(&post_key)
                            .map(String::as_str),
                        you_posts: Some(ctx.tab_state.you_posts()),
                        body_max_collapsed_height: None,
                        is_body_expanded: false,
                        footer_min_width: 0.0,
                        extra_children_height: 0.0,
                        min_inner_width: nested_max_row_w,
                    });
                    let (_, w) = resolve_universal_post_card_width(
                        ctx,
                        avail_stream_w,
                        &u_spec,
                        ctx.effective_max_card_width(avail_stream_w),
                        avail_stream_w,
                    );
                    if !for_screenshot
                        && nested_max_row_w <= 0.0
                        && let Some(expected_geom) = geometry_key
                        && let Ok(mut guard) = ctx.view_cache.measured_layout_cache.write()
                    {
                        guard.ensure_key(expected_geom);
                        guard.card_widths.insert(cache_key, w);
                    }
                    w
                };
                (Length::Fixed(tight_w), tight_w)
            }
        };
        let delete_bar = if for_screenshot {
            None
        } else {
            ctx.tab_state
                .delete_confirm()
                .filter(|d| d.post_no == post.no)
                .map(|d| {
                    crate::gui::components::quick_reply::QuickReplyPanel::view_delete_confirmation(
                        d, palette,
                    )
                })
        };

        let mut post_card = PostCard::new(post, idx, palette)
            .flag_from_ctx(ctx)
            .id(variant.card_id(post_key))
            .body_id(variant.body_id(post_key))
            .card_width(card_width_len)
            .for_screenshot(for_screenshot)
            .focused(is_root_focused)
            .matched(is_matched)
            .selected(is_selected)
            .is_you(is_you)
            .quotes_you(quotes_you)
            .highlighted_by_filter(is_highlighted_by_filter)
            .poster_id_badge(
                post.normalized_poster_id()
                    .map(|pid| ctx.tab_state.poster_id_count(pid).max(1)),
                post.normalized_poster_id()
                    .is_some_and(|pid| ctx.tab_state.active_poster_id() == Some(pid)),
                (!for_screenshot)
                    .then(|| {
                        post.normalized_poster_id().map(|pid| {
                            post_stream_event(PostStreamMessage::TogglePosterIdHighlight(
                                pid.to_string(),
                            ))
                        })
                    })
                    .flatten(),
            )
            .expanded_filter_stub_maybe(
                (!for_screenshot && stub_reason.is_some())
                    .then(|| post_stream_event(PostStreamMessage::ToggleFilterStub(post_key))),
            )
            .font_scale(ctx.font_scale)
            .show_badges(true, true, true)
            .file_infos(file_info_elements)
            .media_items(media_items)
            .replies_row(reply_buttons)
            .comment(com_element)
            .delete_bar(delete_bar);

        if !for_screenshot {
            post_card = post_card
                .on_number_click(post_stream_event(PostStreamMessage::QuotePostInThread {
                    board_code: board_code.to_string(),
                    thread_no,
                    post_no: post_key,
                }))
                .on_toggle_you(post_stream_event(PostStreamMessage::TogglePostYou(post.no)))
                .on_delete_request(post_stream_event(PostStreamMessage::OpenDeletePost(
                    post.no,
                )))
                .on_toggle_select(post_stream_event(PostStreamMessage::ToggleSelectPost(
                    post_key,
                )))
                .on_press(post_stream_event(PostStreamMessage::PostFocused(idx)));
        }

        if variant.is_container() {
            let src_b = crate::core::geometry::source_thread_badge_for_site(
                post.site_id.as_ref(),
                &ctx.repo.site().id,
                board_code,
                thread_no,
                ctx.font_scale,
            );
            let source_badge_inner = container(
                text(src_b.label.into_owned())
                    .size(src_b.font_size)
                    .wrapping(Wrapping::None)
                    .color(p.accent),
            )
            .padding([1.0, src_b.horizontal_padding * 0.5])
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
                post_card = post_card.push_leading_header(source_badge_inner);
            } else {
                let source_badge = mouse_area(source_badge_inner)
                    .on_press(post_stream_event(PostStreamMessage::OpenThreadOnSite {
                        site: post.site_id.as_ref().map(|s| s.as_str().to_string()),
                        board_code: board_code.to_string(),
                        thread_no,
                        post_no: post_key,
                    }))
                    .interaction(iced::mouse::Interaction::Pointer);
                post_card = post_card.push_leading_header(source_badge);
            }
        }

        for nested_el in nested_elements {
            post_card = post_card.push_extra_child(nested_el);
        }

        let mut card_el = post_card.view();
        if !for_screenshot
            && let Some(ch) = ctx.hover_channel
            && let Some(hover_key) = crate::core::quote_hover::chan_quote_hover_key(
                &crate::model::api::post::QuoteTarget::Local(post_key),
            )
        {
            card_el = scry_iced::quote_hover_target(card_el, hover_key, ch.clone(), ctx.palette);
        }

        (card_el, card_outer_w)
    }

    fn render_nested_replies<'a>(
        is_container: bool,
        stream: &PostStream<'a>,
        current_path: &[u64],
        replies_map: &HashMap<u64, Vec<u64>>,
        stream_index: &StreamIndexData,
        for_screenshot: bool,
        ctx: ViewContext<'a, '_>,
    ) -> (Vec<Element<'a, ChanIcedEvent>>, f32) {
        let stream_copy = *stream;
        let find_post = move |no| {
            stream_index
                .post_index_by_no
                .get(&no)
                .and_then(|&idx| stream_copy.get(idx))
                .or_else(|| stream_copy.find_by_no(no))
                .map(|item| crate::gui::components::nested_replies::NestedPostInfo {
                    post: item.post,
                    board_code: item.board_code,
                    thread_no: item.thread_no,
                    show_board_code: is_container,
                })
        };

        let host_board = if is_container {
            ""
        } else {
            stream.get(0).map(|i| i.board_code).unwrap_or("")
        };
        crate::gui::components::nested_replies::render_nested_replies_with_width_and_board(
            host_board,
            current_path,
            &find_post,
            replies_map,
            for_screenshot,
            ctx,
        )
    }

    fn view_gallery_tile<'a>(
        variant: PostStreamVariant<'a>,
        tile: &GalleryTileRef<'a>,
        for_screenshot: bool,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, ChanIcedEvent> {
        let p = *ctx.palette;
        let item = tile.item;
        let post = item.post;
        let p_no = post.no;
        let p_key = post.stream_key();
        let orig_idx = item.index;
        let att_idx = tile.attachment_idx;
        let board_code = item.board_code;
        let thread_no = item.thread_no;
        let active_att = ctx
            .tab_state
            .active_attachment_at_path(&[p_key], tile.attachment_count);
        let is_focused =
            !for_screenshot && orig_idx == ctx.tab_state.focused_idx() && att_idx == active_att;
        let is_selected = !for_screenshot && ctx.tab_state.is_post_selected(p_no);

        let right_click_msg = if variant.is_container() {
            post_stream_event(PostStreamMessage::OpenThreadOnSite {
                site: item.site_id.map(|s| s.as_str().to_string()),
                board_code: board_code.to_string(),
                thread_no,
                post_no: p_no,
            })
        } else {
            post_stream_event(PostStreamMessage::SelectPostAndSwitchView {
                post_no: p_no,
                mode: ThreadViewMode::All,
            })
        };

        let mut card = crate::gui::components::gallery_card::GalleryCard::new(
            post,
            board_code,
            thread_no,
            ctx,
            variant.gallery_card_id(tile.tile_key),
        )
        .attachment(att_idx, tile.attachment_count)
        .font_scale(ctx.font_scale)
        .layout_mode(ctx.gallery_layout_mode)
        .focused(is_focused)
        .selected(is_selected)
        .on_focus(post_stream_event(
            PostStreamMessage::FocusGalleryAttachment {
                post_idx: orig_idx,
                post_key: p_key,
                attachment_idx: att_idx,
            },
        ))
        .on_open_media(post_stream_event(
            PostStreamMessage::OpenAttachmentExternal {
                post_no: p_no,
                attachment_idx: att_idx,
            },
        ))
        .on_right_click(right_click_msg);

        if variant.is_container() {
            let src_b = crate::core::geometry::source_thread_badge_for_site(
                item.site_id,
                &ctx.repo.site().id,
                board_code,
                thread_no,
                ctx.font_scale,
            );
            let source_badge = container(
                text(src_b.label.into_owned())
                    .size(10)
                    .color(p.accent)
                    .wrapping(Wrapping::None)
                    .ellipsis(Ellipsis::End),
            )
            .padding([1, 4])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            });
            card = card.source_badge(Some(source_badge.boxed()));
        }

        if !for_screenshot {
            card = card.on_toggle_select(post_stream_event(
                PostStreamMessage::ToggleSelectPost(p_no),
            ));
        }

        card.view()
    }
}

fn build_poster_id_overlay_chip<'a>(
    tab_state: &'a crate::TabSession,
    palette: &scry_iced::AppPalette,
) -> Option<Element<'a, ChanIcedEvent>> {
    let active_pid = tab_state.active_poster_id()?;
    let p = *palette;
    let pid_count = tab_state.poster_id_count(active_pid);
    let [r, g, b] = crate::model::api::post::poster_id_badge_rgb(active_pid);
    let fill = iced::Color::from_rgb8(r, g, b);
    let fg = scry_iced::theme::contrast_text_on_color(&p, fill);
    let id_badge = container(
        text(format!("ID: {active_pid} ({pid_count})"))
            .size(11.5)
            .wrapping(Wrapping::None)
            .color(fg),
    )
    .padding([3, 7])
    .style(move |_theme| iced::widget::container::Style {
        background: Some(fill.into()),
        border: iced::Border {
            color: p.match_highlight,
            width: 1.5,
            radius: 4.0.into(),
        },
        ..Default::default()
    });
    let chip = container(
        row![
            id_badge,
            toolbar_button(
                "▲",
                palette,
                post_stream_event(PostStreamMessage::NavigatePosterId(false)),
            ),
            toolbar_button(
                "▼",
                palette,
                post_stream_event(PostStreamMessage::NavigatePosterId(true)),
            ),
            toolbar_toggle_button(
                "Only",
                tab_state.poster_id_filter_only(),
                palette,
                post_stream_event(PostStreamMessage::TogglePosterIdFilterOnly),
            ),
            toolbar_button(
                "×",
                palette,
                post_stream_event(PostStreamMessage::ClearPosterId),
            ),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding([5, 8])
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_surface.into()),
        border: iced::Border {
            color: p.border_color,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    });
    Some(
        container(chip)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Top)
            .padding(iced::Padding {
                top: 8.0,
                right: 20.0,
                bottom: 0.0,
                left: 0.0,
            })
            .boxed(),
    )
}
