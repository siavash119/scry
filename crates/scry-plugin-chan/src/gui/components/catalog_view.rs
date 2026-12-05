use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::{LineHeight, Wrapping};
use iced::Widget;
use iced::widget::{column, container, image, mouse_area, rich_text, row, scrollable, text};
use iced::{Alignment, ContentFit, Element, Length, Pixels};

use crate::core::geometry::{
    CATALOG_CARD_INNER_WIDTH as CATALOG_CARD_INNER_W,
    CATALOG_CARD_OUTER_WIDTH as CATALOG_CARD_OUTER_W,
    CATALOG_MAX_SUBJECT_ROWS as MAX_SUBJECT_ROWS,
    CATALOG_MAX_TEASER_ROWS as MAX_TEASER_ROWS,
    GRID_CARD_GAP, GRID_VIEWPORT_PADDING, compute_catalog_thread_card_metrics,
};
use crate::gui::app::state::CatalogSort;
use crate::gui::components::rich_comment::build_highlighted_comment_spans;
use crate::gui::components::ViewContext;
use crate::gui::iced_view::{ChanIcedEvent, ChanViewMessage};
use crate::model::api::catalog::CatalogThread;
use crate::model::settings::GalleryLayoutMode;
use scry_iced::{
    KeyedVirtualColumn, PageLayout, StreamScrollFilter, Toolbar, ViewEvent,
    VirtualSliceMountSpec, compute_stream_geometry_key, mount_virtual_stream_slice,
    should_emit_stream_scroll, toolbar_button, toolbar_toggle_button,
};

pub const CATALOG_SCROLLABLE_ID: &str = "catalog_scrollable";

pub fn catalog_thread_card_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("catalog_thread_{}", thread_no))
}

pub fn catalog_thread_subject_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("catalog_thread_subject_{}", thread_no))
}

pub fn catalog_thread_comment_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("catalog_thread_comment_{}", thread_no))
}

pub use crate::core::CatalogMessage;

fn build_subject_paragraph(
    content: &str,
    font_size: f32,
    row_h: f32,
    max_width: f32,
) -> <iced::Renderer as iced::advanced::text::Renderer>::Paragraph {
    use iced::advanced::text::Paragraph as _;
    <iced::Renderer as iced::advanced::text::Renderer>::Paragraph::with_text(
        iced::advanced::Text {
            content,
            bounds: iced::Size::new(max_width.max(1.0), f32::INFINITY),
            size: Pixels(font_size),
            line_height: LineHeight::Absolute(Pixels(row_h)),
            font: iced::Font::DEFAULT,
            align_x: iced::widget::text::Alignment::Center,
            align_y: iced::alignment::Vertical::Top,
            shaping: iced::widget::text::Shaping::Auto,
            wrapping: Wrapping::WordOrGlyph,
            ellipsis: Ellipsis::None,
            hint_factor: None,
        },
    )
}

fn count_shaped_visual_lines(
    paragraph: &<iced::Renderer as iced::advanced::text::Renderer>::Paragraph,
) -> usize {
    paragraph
        .buffer()
        .lines
        .iter()
        .map(|l| l.layout_opt().map_or(0, Vec::len))
        .sum::<usize>()
        .max(1)
}

type ShapedSubjectKey = (String, u32, u32, u32);
type ShapedSubjectVal = Option<(String, usize, f32)>;

const MAX_SHAPED_SUBJECT_CACHE_ENTRIES: usize = 4096;

fn shaped_subject_cache() -> &'static RwLock<HashMap<ShapedSubjectKey, ShapedSubjectVal>> {
    static CACHE: OnceLock<RwLock<HashMap<ShapedSubjectKey, ShapedSubjectVal>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Shapes and, when exceeding `MAX_SUBJECT_ROWS`, explicitly truncates the catalog subject with `'…'`
/// so `cosmic-text` never shapes a 4th visual line past `sub_h` (`EllipsizeHeightLimit::Height`
/// divides by `font_size` rather than `line_height` on plain paragraphs). Returns `(display_text, used_rows, sub_h)`.
fn shape_catalog_subject(
    raw_sub: &str,
    font_size: f32,
    row_h: f32,
    max_width: f32,
) -> Option<(String, usize, f32)> {
    let normalized = raw_sub.replace("\r\n", " ").replace(['\r', '\n'], " ");
    let clean = normalized.trim();
    if clean.is_empty() {
        return None;
    }

    let row_h = row_h.max(1.0);
    let cache_key: ShapedSubjectKey = (
        clean.to_string(),
        font_size.to_bits(),
        row_h.to_bits(),
        max_width.to_bits(),
    );
    if let Ok(guard) = shaped_subject_cache().read()
        && let Some(cached) = guard.get(&cache_key)
    {
        return cached.clone();
    }

    use iced::advanced::text::Paragraph as _;
    let p_full = build_subject_paragraph(clean, font_size, row_h, max_width);
    let full_lines = count_shaped_visual_lines(&p_full);

    let result = if full_lines <= MAX_SUBJECT_ROWS {
        let h = p_full.min_bounds().height.max(row_h);
        let used_rows = ((h / row_h).ceil() as usize)
            .max(full_lines)
            .clamp(1, MAX_TEASER_ROWS);
        Some((clean.to_string(), used_rows, (used_rows as f32) * row_h))
    } else {
        let char_ends: Vec<usize> = clean
            .char_indices()
            .map(|(i, c)| i + c.len_utf8())
            .collect();
        let max_sub_h = (MAX_SUBJECT_ROWS as f32) * row_h;
        let make_candidate = |idx: usize| -> String {
            let prefix = clean[..char_ends[idx]].trim_end();
            format!("{prefix}…")
        };

        let mut lo = 0_usize;
        let mut hi = char_ends.len().saturating_sub(1);
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            let cand = make_candidate(mid);
            let p_cand = build_subject_paragraph(&cand, font_size, row_h, max_width);
            let c_lines = count_shaped_visual_lines(&p_cand);
            let c_h = p_cand.min_bounds().height;
            if c_lines <= MAX_SUBJECT_ROWS && c_h <= max_sub_h + 0.5 {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }

        let truncated = make_candidate(lo);
        let p_final = build_subject_paragraph(&truncated, font_size, row_h, max_width);
        let final_lines = count_shaped_visual_lines(&p_final);
        let final_h = p_final.min_bounds().height.max(row_h);
        let used_rows = ((final_h / row_h).ceil() as usize)
            .max(final_lines)
            .clamp(1, MAX_TEASER_ROWS);
        Some((truncated, used_rows, (used_rows as f32) * row_h))
    };

    if let Ok(mut guard) = shaped_subject_cache().write() {
        if guard.len() >= MAX_SHAPED_SUBJECT_CACHE_ENTRIES {
            guard.clear();
        }
        guard.insert(cache_key, result.clone());
    }
    result
}

pub struct CatalogView;

impl CatalogView {
    pub fn card<'a>(
        board_code: &str,
        thread: &'a CatalogThread,
        is_focused: bool,
        is_matched: bool,
        ctx: &ViewContext<'a, '_>,
    ) -> Element<'a, CatalogMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let layout_mode = ctx.gallery_layout_mode;
        let metrics = compute_catalog_thread_card_metrics(thread, ctx.font_scale, layout_mode, None);
        let s_title = metrics.s_title;
        let s_com = metrics.s_com;
        let s_stats = metrics.s_stats;
        let stats_h = metrics.stats_h;
        let teaser_row_h = metrics.teaser_row_h;
        let max_text_h = metrics.max_text_h;

        let thumb_key = ctx
            .repo
            .peek_media(ctx.is_private, &thread.thumb_ref(board_code));

        let (tw, th, slot_h) = (metrics.thumb_w, metrics.thumb_h, metrics.slot_h);

        let media_inner: Element<'a, CatalogMessage> = if let Some(ref key) = thumb_key {
            image(ctx.media.resolve_handle(key))
                .width(Length::Fixed(tw))
                .height(Length::Fixed(th))
                .content_fit(ContentFit::Contain)
                .boxed()
        } else {
            let ph_h = if thread.has_file() {
                th.max(28.0)
            } else {
                64.0
            };
            container(text("🖼").size(22).color(p.text_muted).wrapping(Wrapping::None))
                .width(Length::Fixed(tw))
                .height(Length::Fixed(ph_h))
                .center_x(Length::Fixed(tw))
                .center_y(Length::Fixed(ph_h))
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_input.into()),
                    border: iced::Border {
                        color: p.border_subtle,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .boxed()
        };

        let media_element: Element<'a, CatalogMessage> = container(media_inner)
            .width(Length::Fill)
            .height(Length::Fixed(slot_h))
            .center_x(Length::Fill)
            .center_y(Length::Fixed(slot_h))
            .boxed();

        // 2. Fixed single-line stats row: optional `/board/` pill + R: 123 / I: 45 + inline 📌 / 🔒 / MATCH
        let eff_board = thread.effective_board(board_code);
        let is_multiboard = crate::model::api::BoardSpec::is_multiboard_code(board_code);
        let replies_count = thread.replies.unwrap_or(0);
        let images_count = thread.images.unwrap_or(0);
        let stats_text = format!("R: {} / I: {}", replies_count, images_count);

        let mut stats_row = row![].spacing(4).align_y(Alignment::Center);
        if is_multiboard {
            stats_row = stats_row.push(
                container(
                    text(format!("/{eff_board}/"))
                        .size((s_stats - 1.0).max(8.0))
                        .color(p.accent)
                        .wrapping(Wrapping::None),
                )
                .padding([1, 4])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_input.into()),
                    border: iced::Border {
                        color: p.border_subtle,
                        width: 1.0,
                        radius: 2.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
            );
        }
        stats_row = stats_row.push(
            text(stats_text)
                .size(s_stats)
                .color(p.text_muted)
                .wrapping(Wrapping::None)
                .ellipsis(Ellipsis::End)
                .boxed(),
        );

        if thread.is_sticky() {
            stats_row = stats_row.push(text("📌").size(10).wrapping(Wrapping::None).boxed());
        }
        if thread.is_closed() {
            stats_row = stats_row.push(text("🔒").size(10).wrapping(Wrapping::None).boxed());
        }
        if is_matched {
            stats_row = stats_row.push(
                container(
                    text("MATCH")
                        .size(9)
                        .color(p.bg_base)
                        .wrapping(Wrapping::None),
                )
                .padding([1, 4])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.match_highlight.into()),
                    border: iced::Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .boxed(),
            );
        }

        let stats_slot = container(stats_row)
            .width(Length::Fill)
            .height(Length::Fixed(stats_h))
            .center_x(Length::Fill)
            .center_y(Length::Fixed(stats_h))
            .clip(true)
            .boxed();

        // 3. Unified teaser text slot (Subject + Comment share `MAX_TEASER_ROWS * teaser_row_h`)
        let clean_sub = thread.clean_sub();
        let clean_com = thread.clean_com();
        let shaped_sub =
            shape_catalog_subject(clean_sub, s_title, teaser_row_h, CATALOG_CARD_INNER_W);
        let sub_rows = shaped_sub.as_ref().map_or(0, |(_, rows, _)| *rows);
        let rem_com_rows = MAX_TEASER_ROWS.saturating_sub(sub_rows);
        let rem_com_h = (rem_com_rows as f32) * teaser_row_h;

        let mut teaser_children: Vec<Element<'a, CatalogMessage>> = Vec::with_capacity(2);
        if let Some((sub_display, _, sub_h)) = shaped_sub {
            teaser_children.push(
                container(
                    text(sub_display)
                        .size(s_title)
                        .line_height(LineHeight::Absolute(Pixels(teaser_row_h)))
                        .color(p.accent)
                        .width(Length::Fill)
                        .align_x(iced::alignment::Horizontal::Center)
                        .wrapping(Wrapping::WordOrGlyph),
                )
                .id(catalog_thread_subject_id(thread.no))
                .width(Length::Fill)
                .height(Length::Fixed(sub_h))
                .clip(true)
                .boxed(),
            );
        }
        if !clean_com.is_empty() && rem_com_h > 0.0 {
            let spans = build_highlighted_comment_spans::<std::convert::Infallible>(
                clean_com,
                p.text_secondary,
                palette,
            );
            teaser_children.push(
                container(
                    rich_text(spans)
                        .on_link_click(iced::never)
                        .size(s_com)
                        .line_height(LineHeight::Absolute(Pixels(teaser_row_h)))
                        .color(p.text_secondary)
                        .width(Length::Fill)
                        .height(Length::Shrink.max(rem_com_h))
                        .align_x(iced::alignment::Horizontal::Center)
                        .wrapping(Wrapping::WordOrGlyph)
                        .ellipsis(Ellipsis::End),
                )
                .id(catalog_thread_comment_id(thread.no))
                .width(Length::Fill)
                .height(Length::Shrink.max(rem_com_h))
                .clip(true)
                .boxed(),
            );
        }

        let mut card_children: Vec<Element<'a, CatalogMessage>> =
            vec![media_element, stats_slot];

        match layout_mode {
            GalleryLayoutMode::Tight => {
                if !teaser_children.is_empty() {
                    card_children.push(
                        container(
                            column(teaser_children)
                                .spacing(0)
                                .align_x(Alignment::Center)
                                .width(Length::Fill),
                        )
                        .width(Length::Fill)
                        .height(Length::Shrink.max(max_text_h))
                        .clip(true)
                        .boxed(),
                    );
                }
            }
            GalleryLayoutMode::Fixed => {
                let teaser_body: Element<'a, CatalogMessage> = if teaser_children.is_empty() {
                    iced::widget::Space::new()
                        .width(Length::Fill)
                        .height(Length::Fixed(max_text_h))
                        .boxed()
                } else {
                    column(teaser_children)
                        .spacing(0)
                        .align_x(Alignment::Center)
                        .width(Length::Fill)
                        .boxed()
                };
                card_children.push(
                    container(teaser_body)
                        .width(Length::Fill)
                        .height(Length::Fixed(max_text_h))
                        .clip(true)
                        .boxed(),
                );
            }
        }

        let card_content = column(card_children)
            .spacing(4)
            .align_x(Alignment::Center)
            .width(Length::Fixed(CATALOG_CARD_INNER_W))
            .clip(true);

        let thread_no = thread.no;
        let card_item_key = thread.stream_item_key(board_code);
        let b_code = eff_board.to_string();
        let open_title = format!("/{}/ - {}", eff_board, thread.display_title());

        let card_container = container(card_content)
            .id(catalog_thread_card_id(card_item_key))
            .padding(8)
            .width(Length::Fixed(CATALOG_CARD_OUTER_W))
            .clip(true)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_card.into()),
                border: iced::Border {
                    color: if is_matched {
                        p.match_highlight
                    } else if is_focused {
                        p.accent
                    } else {
                        p.border_color
                    },
                    width: if is_matched || is_focused { 2.0 } else { 1.0 },
                    radius: 6.0.into(),
                },
                ..Default::default()
            });

        mouse_area(card_container)
            .on_press(CatalogMessage::OpenThread {
                board_code: b_code.clone(),
                thread_no,
                title: open_title.clone(),
            })
            .on_middle_press(CatalogMessage::OpenThreadBackground {
                board_code: b_code,
                thread_no,
                title: open_title,
            })
            .interaction(iced::mouse::Interaction::Pointer)
            .boxed()
    }

    pub fn view<'a>(
        board_code: &str,
        threads: Vec<&'a CatalogThread>,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, CatalogMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let search_filter = ctx.tab_state.search_filter();
        let active_sort = ctx.tab_state.catalog_sort();
        let is_refreshing = ctx.is_refreshing;
        let focused_idx = ctx.tab_state.focused_idx();
        let highlight_matches = ctx.highlight_matches;

        // 1. Sort buttons in toolbar
        let sort_btn = |sort_type: CatalogSort, label: &'static str| {
            toolbar_toggle_button(
                label,
                active_sort == sort_type,
                palette,
                CatalogMessage::SortChanged(sort_type),
            )
        };

        let total_count = threads.len();

        let new_thread_btn = toolbar_toggle_button(
            "✏ New Thread",
            ctx.tab_state.draft().is_open,
            palette,
            CatalogMessage::ToggleQuickReply,
        );

        let mut toolbar_builder = Toolbar::new(palette)
            .title(format!("/{}/ - Catalog", board_code))
            .push_pill(format!("{} threads", total_count));
        if let Some(refreshed_lbl) = crate::model::session::format_last_refreshed_pill(
            ctx.tab_state.last_refreshed_unix(),
            ctx.timestamp_display_mode,
        ) {
            toolbar_builder = toolbar_builder.push_pill(refreshed_lbl);
        }
        let toolbar = toolbar_builder
            .push_left(toolbar_button("📌 Index", palette, CatalogMessage::BackToBoard))
            .push_left(new_thread_btn)
            .push_right(sort_btn(CatalogSort::BumpOrder, "Bump Order"))
            .push_right(sort_btn(CatalogSort::Date, "Creation Date"))
            .push_right(sort_btn(CatalogSort::Replies, "Reply Count"))
            .push_right(sort_btn(CatalogSort::Images, "Image Count"))
            .search_for_tab(ctx.tab_id, "Filter", search_filter, CatalogMessage::FilterChanged)
            .refresh(is_refreshing, CatalogMessage::Refresh)
            .view();

        // 3. Build Card Grid
        let mut cards: Vec<Element<'a, CatalogMessage>> = Vec::with_capacity(threads.len());

        for (idx, thread) in threads.iter().enumerate() {
            let is_focused = idx == focused_idx;
            let is_matched = highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);
            cards.push(Self::card(board_code, thread, is_focused, is_matched, &ctx));
        }

        let body_content: Element<'a, CatalogMessage> = if cards.is_empty() {
            container(
                column![
                    text("No catalog threads found matching filter.").size(14).color(p.text_muted)
                ]
                .align_x(Alignment::Center)
            )
            .padding(40)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .boxed()
        } else {
            let grid = row(cards)
                .spacing(GRID_CARD_GAP)
                .wrap()
                .vertical_spacing(GRID_CARD_GAP);
            scry_iced::autoscroll_scrollable(
                scrollable(container(grid).padding(GRID_VIEWPORT_PADDING).center_x(Length::Fill))
                    .id(iced::widget::Id::new(CATALOG_SCROLLABLE_ID))
                    .smooth_scroll(ctx.smooth_wheel_scrolling)
                    .height(Length::Fill),
            )
        };

        PageLayout::view(
            toolbar,
            body_content,
            palette,
        )
    }

    pub fn view_iced<'a>(
        board_code: &str,
        threads: Vec<&'a CatalogThread>,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, crate::gui::iced_view::ChanIcedEvent> {
        let palette = ctx.palette;
        let p = *palette;
        let search_filter = ctx.tab_state.search_filter();
        let active_sort = ctx.tab_state.catalog_sort();
        let is_refreshing = ctx.is_refreshing;
        let focused_idx = ctx.tab_state.focused_idx();
        let highlight_matches = ctx.highlight_matches;
        let cat_ev = |m: CatalogMessage| -> crate::gui::iced_view::ChanIcedEvent {
            scry_iced::ViewEvent::Core(crate::core::Message::Catalog(m))
        };

        let sort_btn = |sort_type: CatalogSort, label: &'static str| {
            toolbar_toggle_button(
                label,
                active_sort == sort_type,
                palette,
                cat_ev(CatalogMessage::SortChanged(sort_type)),
            )
        };

        let total_count = threads.len();
        let new_thread_btn = toolbar_toggle_button(
            "✏ New Thread",
            ctx.tab_state.draft().is_open,
            palette,
            cat_ev(CatalogMessage::ToggleQuickReply),
        );

        let mut toolbar_builder = Toolbar::new(palette)
            .title(format!("/{}/ - Catalog", board_code))
            .push_pill(format!("{} threads", total_count));
        if let Some(refreshed_lbl) = crate::model::session::format_last_refreshed_pill(
            ctx.tab_state.last_refreshed_unix(),
            ctx.timestamp_display_mode,
        ) {
            toolbar_builder = toolbar_builder.push_pill(refreshed_lbl);
        }
        let toolbar = toolbar_builder
            .push_left(toolbar_button(
                "📌 Index",
                palette,
                cat_ev(CatalogMessage::BackToBoard),
            ))
            .push_left(new_thread_btn)
            .push_right(sort_btn(CatalogSort::BumpOrder, "Bump Order"))
            .push_right(sort_btn(CatalogSort::Date, "Creation Date"))
            .push_right(sort_btn(CatalogSort::Replies, "Reply Count"))
            .push_right(sort_btn(CatalogSort::Images, "Image Count"))
            .search_for_tab(ctx.tab_id, "Filter", search_filter, move |q| {
                cat_ev(CatalogMessage::FilterChanged(q))
            })
            .refresh(is_refreshing, cat_ev(CatalogMessage::Refresh))
            .view();

        let banner_opt: Option<Element<'a, crate::gui::iced_view::ChanIcedEvent>> =
            if let Some(rec) = ctx.tab_state.auth_recovery() {
                Some(
                    crate::gui::components::post_stream_view::build_chan_auth_recovery_banner_iced(
                        ctx.tab_id,
                        rec,
                        ctx.repo.cookie_store(),
                        ctx.is_private,
                        None,
                        ctx.font_scale,
                        palette,
                    ),
                )
            } else if let Some(err) = ctx.tab_state.load_error() {
                let retry_btn =
                    toolbar_button("↻ Retry", palette, cat_ev(CatalogMessage::Refresh));
                Some(
                    container(
                        column![
                            text("⚠ Unable to load catalog").size(14).color(p.danger),
                            text(err.to_string()).size(12).color(p.text_secondary),
                            retry_btn,
                        ]
                        .spacing(8),
                    )
                    .padding([14, 16])
                    .width(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_card.into()),
                        border: iced::Border {
                            color: p.danger,
                            width: 1.0,
                            radius: 8.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed(),
                )
            } else {
                None
            };

        let body_content: Element<'a, ChanIcedEvent> = if threads.is_empty() {
            if let Some(banner) = banner_opt {
                scry_iced::autoscroll_scrollable(
                    scrollable(container(banner).padding(24).center_x(Length::Fill))
                        .id(iced::widget::Id::new(CATALOG_SCROLLABLE_ID))
                        .smooth_scroll(ctx.smooth_wheel_scrolling)
                        .height(Length::Fill),
                )
            } else {
                container(
                    column![
                        text("No catalog threads found matching filter.")
                            .size(14)
                            .color(p.text_muted)
                    ]
                    .align_x(Alignment::Center),
                )
                .padding(40)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .boxed()
            }
        } else {
            let vstream = ctx.tab_state.stream();
            let avail_w = (ctx.viewport_width - 2.0 * GRID_VIEWPORT_PADDING).max(CATALOG_CARD_OUTER_W);
            let cols = (((avail_w + GRID_CARD_GAP) / (CATALOG_CARD_OUTER_W + GRID_CARD_GAP)).floor()
                as usize)
                .max(1);
            let row_count = threads.len().div_ceil(cols);
            let focused_row_idx = (focused_idx < threads.len()).then_some(focused_idx / cols);

            let cat_state_hash = ((cols as u64) << 16)
                ^ ((threads.len() as u64) << 4)
                ^ ((ctx.gallery_layout_mode as u64) << 1)
                ^ u64::from(banner_opt.is_some());
            let cat_geom_key = compute_stream_geometry_key(
                ctx.viewport_width,
                ctx.viewport_height,
                ctx.font_scale,
                ctx.post_card_width_mode,
                0.0,
                cat_state_hash,
                false,
            );
            if let Ok(mut guard) = ctx.view_cache.measured_layout_cache.write() {
                guard.ensure_key(cat_geom_key);
            }
            let mut cat_list = KeyedVirtualColumn::new(
                Arc::clone(&ctx.view_cache.measured_layout_cache),
                cat_geom_key,
            )
            .spacing(GRID_CARD_GAP)
            .padding(if banner_opt.is_some() {
                0.0
            } else {
                GRID_VIEWPORT_PADDING
            })
            .cache_item_layouts(true);

            mount_virtual_stream_slice(
                &mut cat_list,
                VirtualSliceMountSpec {
                    stream: vstream,
                    cache: &ctx.view_cache.measured_layout_cache,
                    geometry_key: cat_geom_key,
                    len: row_count,
                    focused_vis_idx: focused_row_idx,
                    spacing: GRID_CARD_GAP,
                    unvirtualized: row_count <= 8,
                    skip_premeasure_below_threshold: false,
                    viewport_height_override: Some(ctx.viewport_height),
                },
                |row_i| {
                    let start = row_i * cols;
                    let end = (start + cols).min(threads.len());
                    let first = threads[start];
                    let mut state_bits: u64 = 0;
                    for offset in 0..(end - start).min(16) {
                        let idx = start + offset;
                        if idx == focused_idx {
                            state_bits |= 1u64 << (offset * 2);
                        }
                        if highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false) {
                            state_bits |= 1u64 << (offset * 2 + 1);
                        }
                    }
                    first.stream_item_key(board_code)
                        ^ ((cols as u64) << 48)
                        ^ ((row_i as u64) << 32)
                        ^ state_bits.rotate_left(17)
                },
                |row_i, _| {
                    let start = row_i * cols;
                    let end = (start + cols).min(threads.len());
                    let row_w = (end - start) as f32 * CATALOG_CARD_OUTER_W
                        + ((end - start).saturating_sub(1) as f32) * GRID_CARD_GAP;
                    let row_h = threads[start..end]
                        .iter()
                        .map(|t| {
                            compute_catalog_thread_card_metrics(
                                t,
                                ctx.font_scale,
                                ctx.gallery_layout_mode,
                                None,
                            )
                            .iced_outer_height
                        })
                        .fold(80.0_f32, f32::max);
                    (row_w, row_h)
                },
                |row_i, _| {
                    let start = row_i * cols;
                    let end = (start + cols).min(threads.len());
                    let mut row_cards: Vec<Element<'a, ChanIcedEvent>> =
                        Vec::with_capacity(end - start);
                    for (offset, thread) in threads[start..end].iter().enumerate() {
                        let idx = start + offset;
                        let is_focused = idx == focused_idx;
                        let is_matched = highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);
                        row_cards.push(
                            Self::card(board_code, thread, is_focused, is_matched, &ctx)
                                .map(cat_ev)
                                .boxed(),
                        );
                    }
                    container(
                        row(row_cards)
                            .spacing(GRID_CARD_GAP)
                            .align_y(Alignment::Start),
                    )
                    .width(Length::Fill)
                    .center_x(Length::Fill)
                    .boxed()
                },
            );

            let scroll_content: Element<'a, ChanIcedEvent> = if let Some(banner) = banner_opt {
                container(
                    column![banner, cat_list.into_element()]
                        .spacing(12)
                        .width(Length::Fill),
                )
                .padding(GRID_VIEWPORT_PADDING)
                .width(Length::Fill)
                .boxed()
            } else {
                cat_list.into_element()
            };

            let scroll_filter = StreamScrollFilter::from_stream(vstream);
            scry_iced::autoscroll_scrollable(
                scrollable(scroll_content)
                    .id(iced::widget::Id::new(CATALOG_SCROLLABLE_ID))
                    .smooth_scroll(ctx.smooth_wheel_scrolling)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .on_scroll(move |scroll| {
                        should_emit_stream_scroll(scroll_filter, scroll)
                            .then_some(ViewEvent::View(ChanViewMessage::CatalogScrolled(
                                scroll.viewport,
                            )))
                    }),
            )
        };

        PageLayout::view(toolbar, body_content, palette)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::TestSandbox;
    use scry_iced::theme::DARK_PALETTE;
    use iced::Size;
    use iced::advanced::Widget as _;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Tree;

    #[tokio::test]
    async fn test_iced_catalog_tight_vs_fixed_title_and_ratio_invariance() {
        let sandbox = TestSandbox::new("iced_catalog_card_sizing");
        let store = crate::model::archive_store::ArchiveStore::new(sandbox.join("archives"));
        let repo = crate::model::repository::ChanRepository::new(
            crate::model::api::client::ChanClient::new(crate::model::api::ChanSite::four_chan()),
            store,
        );
        let media = scry_iced::MediaCache::new();
        let session = crate::model::session::TabSession::default();
        let view_cache = crate::gui::app::state::ChanTabViewCache::new();

        let long_body = "Line one of catalog teaser comment with plenty of text. \
            Line two continues across the card width cleanly. \
            Line three keeps going with >greentext and details. \
            Line four adds even more commentary beyond six rows. \
            Line five overflows any normal catalog preview box. \
            Line six and seven ensure ellipsis truncation kicks in.";

        let t_landscape_no_title = CatalogThread {
            no: 1001,
            time: 1_715_000_000,
            tim: Some(1_715_000_001_000),
            ext: Some(".jpg".to_string()),
            tn_w: Some(150),
            tn_h: Some(84),
            w: Some(1920),
            h: Some(1080),
            sub: None,
            com: Some(long_body.to_string()),
            replies: Some(12),
            images: Some(3),
            ..Default::default()
        };
        let t_landscape_with_title = CatalogThread {
            no: 1002,
            sub: Some("Multi-word Catalog Thread Subject Line".to_string()),
            sticky: Some(1),
            closed: Some(1),
            ..t_landscape_no_title.clone()
        };
        let t_landscape_short = CatalogThread {
            no: 1003,
            sub: None,
            com: Some("Short".to_string()),
            ..t_landscape_no_title.clone()
        };
        let t_portrait_heavy = CatalogThread {
            no: 1004,
            time: 1_715_000_100,
            tim: Some(1_715_000_004_000),
            ext: Some(".png".to_string()),
            tn_w: Some(84),
            tn_h: Some(150),
            w: Some(1080),
            h: Some(1920),
            sub: Some(
                "Very Verbose Three Line Catalog Subject Header With Many Words For Testing"
                    .to_string(),
            ),
            com: Some(long_body.to_string()),
            sticky: Some(1),
            closed: Some(1),
            replies: Some(999),
            images: Some(450),
            ..Default::default()
        };
        let t_text_only_empty = CatalogThread {
            no: 1005,
            time: 1_715_000_200,
            sub: None,
            com: None,
            replies: Some(0),
            images: Some(0),
            ..Default::default()
        };

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("tiny-skia");

        let measure_card =
            |thread: &CatalogThread, mode: GalleryLayoutMode, matched: bool| -> Size {
                let ctx = ViewContext {
                    tab_id: 1,
                    tab_state: &session,
                    view_cache: &view_cache,
                    repo: &repo,
                    is_private: false,
                    media: &media,
                    viewport_width: 960.0,
                    viewport_height: 800.0,
                    max_thumbnail_size: 200.0,
                    highlight_matches: None,
                    font_scale: 1.0,
                    op_comment_max_height: 0.0,
                    post_card_width_mode: crate::model::settings::PostCardWidthMode::Tight,
                    post_card_max_width: 0.0,
                    gallery_layout_mode: mode,
                    palette: &DARK_PALETTE,
                    filters: &[],
                    is_refreshing: false,
                    image_scaling_mode: scry_core::ImageScalingMode::TiledCpu,
                    timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
                    smooth_wheel_scrolling: false,
                    scale_factor: 1.0,
                    modifiers: iced::keyboard::Modifiers::empty(),
                };
                let mut el = CatalogView::card("g", thread, false, matched, &ctx);
                let mut tree = Tree::empty();
                tree.diff(&mut el);
                el.layout(
                    &mut tree,
                    &renderer,
                    &Limits::new(Size::ZERO, Size::new(960.0, 960.0)),
                );
                tree.size
            };

        // 1. Tight mode:
        //    - Landscape cards hug their 84px thumbnail height (shorter than 150px portrait cards).
        //    - Having a title + sticky/closed/MATCH badges does NOT inflate full-teaser cards past titleless cards!
        let sz_land_notitle_tight = measure_card(&t_landscape_no_title, GalleryLayoutMode::Tight, false);
        let sz_land_title_tight = measure_card(&t_landscape_with_title, GalleryLayoutMode::Tight, true);
        let sz_land_short_tight = measure_card(&t_landscape_short, GalleryLayoutMode::Tight, false);
        let sz_port_tight = measure_card(&t_portrait_heavy, GalleryLayoutMode::Tight, true);

        assert_eq!(sz_land_notitle_tight.width, CATALOG_CARD_OUTER_W);
        assert_eq!(
            sz_land_notitle_tight, sz_land_title_tight,
            "Title + sticky/closed/MATCH must not inflate full-teaser card size in Tight mode"
        );
        assert!(
            sz_land_short_tight.height < sz_land_notitle_tight.height - 30.0,
            "Tight mode must shrink around 1-line comments ({:?} vs {:?})",
            sz_land_short_tight,
            sz_land_notitle_tight
        );
        assert!(
            sz_land_notitle_tight.height < sz_port_tight.height - 40.0,
            "Tight mode must hug 16:9 thumbnail height vs 9:16 portrait ({:?} vs {:?})",
            sz_land_notitle_tight,
            sz_port_tight
        );

        // 2. Fixed mode: ALL cards (16:9, 9:16, no-file, title/no-title, empty/short/long comment, MATCH)
        //    have 100% identical outer width and outer height!
        let sz_f1 = measure_card(&t_landscape_no_title, GalleryLayoutMode::Fixed, false);
        let sz_f2 = measure_card(&t_landscape_with_title, GalleryLayoutMode::Fixed, true);
        let sz_f3 = measure_card(&t_landscape_short, GalleryLayoutMode::Fixed, false);
        let sz_f4 = measure_card(&t_portrait_heavy, GalleryLayoutMode::Fixed, true);
        let sz_f5 = measure_card(&t_text_only_empty, GalleryLayoutMode::Fixed, false);

        assert_eq!(sz_f1.width, CATALOG_CARD_OUTER_W);
        assert_eq!(sz_f1, sz_f2);
        assert_eq!(sz_f1, sz_f3);
        assert_eq!(sz_f1, sz_f4);
        assert_eq!(sz_f1, sz_f5);
    }

    #[tokio::test]
    async fn test_iced_catalog_long_subject_never_overlaps_body_content_in_layout_or_pixels() {
        struct CollectContainerBounds {
            sub_id: iced::widget::Id,
            com_id: iced::widget::Id,
            sub_bounds: Option<iced::Rectangle>,
            com_bounds: Option<iced::Rectangle>,
        }
        impl iced::advanced::widget::Operation for CollectContainerBounds {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
                operate(self);
            }
            fn container(
                &mut self,
                id: Option<&iced::widget::Id>,
                bounds: iced::Rectangle,
                _viewport: &iced::Rectangle,
            ) {
                if id == Some(&self.sub_id) {
                    self.sub_bounds = Some(bounds);
                } else if id == Some(&self.com_id) {
                    self.com_bounds = Some(bounds);
                }
            }
        }

        fn count_color_pixels(
            rgba: &[u8],
            stride_w: u32,
            rect: iced::Rectangle,
            target: iced::Color,
            tol: i16,
        ) -> usize {
            let [tr, tg, tb, _] = target.into_rgba8();
            let x0 = rect.x.floor().max(0.0) as u32;
            let y0 = rect.y.floor().max(0.0) as u32;
            let x1 = (rect.x + rect.width).ceil().max(0.0) as u32;
            let y1 = (rect.y + rect.height).ceil().max(0.0) as u32;
            let mut n = 0usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    let idx = ((y * stride_w + x) * 4) as usize;
                    if idx + 3 < rgba.len() {
                        let dr = (i16::from(rgba[idx]) - i16::from(tr)).abs();
                        let dg = (i16::from(rgba[idx + 1]) - i16::from(tg)).abs();
                        let db = (i16::from(rgba[idx + 2]) - i16::from(tb)).abs();
                        if dr <= tol && dg <= tol && db <= tol {
                            n += 1;
                        }
                    }
                }
            }
            n
        }

        let sandbox = TestSandbox::new("iced_catalog_long_subject_no_overlap");
        let store = crate::model::archive_store::ArchiveStore::new(sandbox.join("archives"));
        let repo = crate::model::repository::ChanRepository::new(
            crate::model::api::client::ChanClient::new(crate::model::api::ChanSite::four_chan()),
            store,
        );
        let media = scry_iced::MediaCache::new();
        let session = crate::model::session::TabSession::default();
        let view_cache = crate::gui::app::state::ChanTabViewCache::new();

        let mut renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("tiny-skia");

        let greentext_body = "&gt;greentext body line one right below subject<br>\
            &gt;greentext body line two continues cleanly<br>\
            &gt;greentext body line three stays distinct<br>\
            &gt;greentext body line four overflows teaser";

        let long_multiword = "/g/ - Official Daily Programming, Linux Desktop & Self-Hosted \
            Homelab General Thread #14289 — Extra Long Five Row Subject Edition";
        let long_unbroken = "https://example.org/super_long_unbroken_catalog_subject_identifier_\
            without_any_spaces_at_all_that_wraps_across_many_glyph_rows_12345";

        for (no, subject) in [(2001_u64, long_multiword), (2002_u64, long_unbroken)] {
            for mode in [GalleryLayoutMode::Tight, GalleryLayoutMode::Fixed] {
                for scale in [1.0_f32, 1.25_f32] {
                    let thread = CatalogThread {
                        no,
                        time: 1_715_000_000,
                        tim: Some(1_715_000_001_000),
                        ext: Some(".jpg".to_string()),
                        tn_w: Some(150),
                        tn_h: Some(84),
                        w: Some(1920),
                        h: Some(1080),
                        sub: Some(subject.to_string()),
                        com: Some(greentext_body.to_string()),
                        replies: Some(42),
                        images: Some(11),
                        ..Default::default()
                    };

                    let ctx = ViewContext {
                        tab_id: 1,
                        tab_state: &session,
                        view_cache: &view_cache,
                        repo: &repo,
                        is_private: false,
                        media: &media,
                        viewport_width: 400.0,
                        viewport_height: 500.0,
                        max_thumbnail_size: 200.0,
                        highlight_matches: None,
                        font_scale: scale,
                        op_comment_max_height: 0.0,
                        post_card_width_mode: crate::model::settings::PostCardWidthMode::Tight,
                        post_card_max_width: 0.0,
                        gallery_layout_mode: mode,
                        palette: &DARK_PALETTE,
                        filters: &[],
                        is_refreshing: false,
                        image_scaling_mode: scry_core::ImageScalingMode::TiledCpu,
                        timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
                        smooth_wheel_scrolling: false,
                        scale_factor: 1.0,
                        modifiers: iced::keyboard::Modifiers::empty(),
                    };

                    let vp = iced::Rectangle::with_size(Size::new(300.0, 480.0));
                    let mut el = CatalogView::card("g", &thread, false, false, &ctx);
                    let mut tree = Tree::empty();
                    tree.diff(&mut el);
                    el.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, vp.size()));
                    let sz = tree.size;

                    let (shaped_txt, shaped_rows, _) = shape_catalog_subject(
                        subject,
                        (12.0 * scale).round(),
                        (16.0 * scale).round().max(11.0),
                        CATALOG_CARD_INNER_W,
                    )
                    .expect("shaped subject");
                    assert_eq!(shaped_rows, MAX_SUBJECT_ROWS);
                    assert!(
                        shaped_txt.ends_with('…'),
                        "Truncated >3-row subject must end with '…', got {shaped_txt:?}"
                    );

                    let mut op = CollectContainerBounds {
                        sub_id: catalog_thread_subject_id(no),
                        com_id: catalog_thread_comment_id(no),
                        sub_bounds: None,
                        com_bounds: None,
                    };
                    el.operate(
                        &mut tree,
                        iced::advanced::Layout::new(sz),
                        &vp,
                        &renderer,
                        &mut op,
                    );
                    let sub_b = op.sub_bounds.expect("subject slot container bounds");
                    let com_b = op.com_bounds.expect("comment slot container bounds");

                    assert!(
                        sub_b.y + sub_b.height <= com_b.y + 0.01,
                        "Subject slot ({sub_b:?}) must never overlap comment slot ({com_b:?}) (no={no}, mode={mode:?}, scale={scale})"
                    );

                    el.draw(
                        &tree,
                        &mut renderer,
                        &iced::Theme::Dark,
                        &iced::advanced::renderer::Style {
                            text_color: DARK_PALETTE.text_primary,
                        },
                        iced::advanced::Layout::new(sz),
                        iced::mouse::Cursor::Unavailable,
                        &vp,
                    );
                    let rgba = renderer.screenshot(Size::new(300, 480), 1.0, DARK_PALETTE.bg_base);

                    let accent_in_sub =
                        count_color_pixels(&rgba, 300, sub_b, DARK_PALETTE.accent, 45);
                    let green_in_sub =
                        count_color_pixels(&rgba, 300, sub_b, DARK_PALETTE.accent_green, 45);
                    let accent_in_com =
                        count_color_pixels(&rgba, 300, com_b, DARK_PALETTE.accent, 45);
                    let green_in_com =
                        count_color_pixels(&rgba, 300, com_b, DARK_PALETTE.accent_green, 45);

                    assert!(
                        accent_in_sub >= 15,
                        "Subject slot must render accent title glyphs, got {accent_in_sub} px (no={no}, mode={mode:?}, scale={scale})"
                    );
                    assert!(
                        green_in_com >= 15,
                        "Comment slot must render greentext body glyphs, got {green_in_com} px (no={no}, mode={mode:?}, scale={scale})"
                    );
                    assert_eq!(
                        accent_in_com, 0,
                        "Long title accent glyphs bled into body comment slot! accent_in_com={accent_in_com} (sub={sub_b:?}, com={com_b:?}, no={no}, mode={mode:?}, scale={scale})"
                    );
                    assert_eq!(
                        green_in_sub, 0,
                        "Body comment glyphs bled into subject slot! green_in_sub={green_in_sub} (sub={sub_b:?}, com={com_b:?}, no={no}, mode={mode:?}, scale={scale})"
                    );
                }
            }
        }
    }
}
