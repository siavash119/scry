use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::Widget;
use iced::widget::{column, container, image, mouse_area, rich_text, row, scrollable, text};
use iced::{Alignment, ContentFit, Element, Length};

use crate::gui::app::state::CatalogSort;
use bough_iced::{PageLayout, Toolbar, toolbar_button, toolbar_toggle_button};
use crate::gui::components::rich_comment::build_highlighted_comment_spans;
use crate::gui::components::ViewContext;
use crate::model::api::catalog::CatalogThread;

pub const CATALOG_SCROLLABLE_ID: &str = "catalog_scrollable";

pub fn catalog_thread_card_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("catalog_thread_{}", thread_no))
}

#[derive(Debug, Clone)]
pub enum CatalogMessage {
    OpenThread {
        board_code: String,
        thread_no: u64,
        title: String,
    },
    OpenThreadBackground {
        board_code: String,
        thread_no: u64,
        title: String,
    },
    SortChanged(CatalogSort),
    FilterChanged(String),
    ThreadFocused(usize),
    Refresh,
    BackToBoard,
    ToggleQuickReply,
}

pub struct CatalogView;

impl CatalogView {
    pub fn view<'a>(
        board_code: &str,
        threads: Vec<&'a CatalogThread>,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, CatalogMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let font_scale = ctx.font_scale;
        let search_filter = &ctx.tab_state.search_filter;
        let active_sort = ctx.tab_state.catalog_sort();
        let is_refreshing = ctx.is_refreshing;
        let focused_idx = ctx.tab_state.focused_idx;
        let highlight_matches = ctx.highlight_matches;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_title = (12.0 * scale).round();
        let s_com = (11.0 * scale).round();
        let s_stats = (10.0 * scale).round();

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
            ctx.tab_state.draft.is_open,
            palette,
            CatalogMessage::ToggleQuickReply,
        );

        let toolbar = Toolbar::new(palette)
            .title(format!("/{}/ - Catalog", board_code))
            .push_pill(format!("{} threads", total_count))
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
        let clean_board = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        let mut cards: Vec<Element<'a, CatalogMessage>> = Vec::with_capacity(threads.len());

        for (idx, thread) in threads.iter().enumerate() {
            let is_focused = idx == focused_idx;
            let is_matched = highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);

            // Thumbnail resolution: {storage}/{board}/{year-month}/index/thumbnails/{tim}s.jpg (primary)
            // with fallback to {storage}/{board}/{year-month}/{thread_no}/thumbnails/{tim}s.jpg
            let ym = crate::model::archive_store::ArchiveStore::year_month_from_timestamp(thread.time);
            let thumb_key = thread.tim.and_then(|tim| {
                let fname = format!("{}s.jpg", tim);
                if let Some(store) = ctx.archive {
                    let p1 = store.board_index_thumbnails_dir(&clean_board, &ym).join(&fname);
                    if store.is_valid_media(&p1) {
                        Some(bough_core::MediaKey::Disk(p1))
                    } else {
                        let p2 = store
                            .thread_thumbnails_dir(&clean_board, thread.time, thread.no)
                            .join(&fname);
                        store
                            .is_valid_media(&p2)
                            .then_some(bough_core::MediaKey::Disk(p2))
                    }
                } else {
                    let k1 = crate::model::api::ChanClient::private_board_thumbnail_filename_key(
                        &clean_board,
                        &ym,
                        &fname,
                    );
                    if ctx.client.has_valid_private_media(&k1) {
                        Some(k1)
                    } else {
                        let k2 =
                            crate::model::api::ChanClient::private_thread_thumbnail_filename_key(
                                &clean_board,
                                thread.no,
                                &fname,
                            );
                        ctx.client.has_valid_private_media(&k2).then_some(k2)
                    }
                }
            });

            let media_element: Element<'a, CatalogMessage> = if let Some(ref key) = thumb_key {
                    let (tw, th) = crate::gui::media::calculate_thumbnail_size(
                        thread.tn_w,
                        thread.tn_h,
                        thread.w,
                        thread.h,
                        150.0,
                    );
                    container(
                        image(ctx.media.resolve_handle(key))
                            .width(tw)
                            .height(th)
                            .content_fit(ContentFit::Contain),
                    )
                    .width(Length::Fixed(150.0))
                    .height(Length::Fixed(150.0))
                    .center_x(Length::Fixed(150.0))
                    .center_y(Length::Fixed(150.0))
                    .boxed()
                } else {
                    container(
                        text("🖼").size(24).color(p.text_muted)
                    )
                    .width(Length::Fixed(150.0))
                    .height(Length::Fixed(150.0))
                    .center_x(Length::Fixed(150.0))
                    .center_y(Length::Fixed(150.0))
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_input.into()),
                        border: iced::Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .boxed()
                };

            // Stats line: R: 123 / I: 45
            let replies_count = thread.replies.unwrap_or(0);
            let images_count = thread.images.unwrap_or(0);
            let stats_text = format!("R: {} / I: {}", replies_count, images_count);

            let mut stats_row = row![
                text(stats_text).size(s_stats).color(p.text_muted)
            ]
            .spacing(4)
            .align_y(Alignment::Center);

            if thread.is_sticky() {
                stats_row = stats_row.push(text("📌").size(10).boxed());
            }
            if thread.is_closed() {
                stats_row = stats_row.push(text("🔒").size(10).boxed());
            }
            if is_matched {
                stats_row = stats_row.push(
                    container(text("MATCH").size(9).color(p.bg_base))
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

            // Subject / Title
            let clean_sub = thread.clean_sub();
            let subject_element = if !clean_sub.is_empty() {
                text(clean_sub)
                    .size(s_title)
                    .color(p.accent)
                    .width(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Center)
                    .wrapping(Wrapping::WordOrGlyph)
                    .ellipsis(Ellipsis::End)
            } else {
                text("")
            };

            // Teaser Comment
            let clean_com = thread.clean_com();
            let com_element: Element<'a, CatalogMessage> = if clean_com.is_empty() {
                text("")
                    .size(s_com)
                    .width(Length::Fill)
                    .boxed()
            } else {
                let spans = build_highlighted_comment_spans::<std::convert::Infallible>(
                    clean_com,
                    p.text_secondary,
                    palette,
                );
                rich_text(spans)
                    .on_link_click(iced::never)
                    .size(s_com)
                    .color(p.text_secondary)
                    .width(Length::Fill)
                    .height(Length::Shrink.max(72.0 * scale))
                    .align_x(iced::alignment::Horizontal::Center)
                    .wrapping(Wrapping::WordOrGlyph)
                    .ellipsis(Ellipsis::End)
                    .boxed()
            };

            let card_content = column![
                media_element,
                stats_row,
                subject_element,
                com_element,
            ]
            .spacing(4)
            .align_x(Alignment::Center)
            .width(Length::Fixed(170.0))
            .clip(true);

            let thread_no = thread.no;
            let b_code = board_code.to_string();
            let open_title = format!("/{}/ - {}", board_code, thread.display_title());

            let card_container = container(card_content)
                .id(catalog_thread_card_id(thread_no))
                .padding(8)
                .width(Length::Fixed(186.0))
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

            let clickable_card = mouse_area(card_container)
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
                .interaction(iced::mouse::Interaction::Pointer);

            cards.push(clickable_card.boxed());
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
            let grid = row(cards).spacing(12).wrap();
            scrollable(container(grid).padding(16).center_x(Length::Fill))
                .id(iced::widget::Id::new(CATALOG_SCROLLABLE_ID))
                .auto_scroll(true)
                .height(Length::Fill)
                .boxed()
        };

        PageLayout::view(
            toolbar,
            body_content,
            palette,
        )
    }
}
