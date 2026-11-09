use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::Widget;
use std::path::Path;
use iced::widget::{button, column, container, image, mouse_area, row, scrollable, text, text_input};
use iced::{Alignment, ContentFit, Element, Length};

use crate::iced_ui::app::state::CatalogSort;
use crate::iced_ui::components::toolbar::Toolbar;
use crate::iced_ui::theme::AppPalette;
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
    SortChanged(CatalogSort),
    FilterChanged(String),
    ThreadFocused(usize),
    Refresh,
    BackToBoard,
}

pub struct CatalogView;

impl CatalogView {
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        board_code: &'a str,
        threads: Vec<&'a CatalogThread>,
        storage_dir: &'a Path,
        search_filter: &'a str,
        active_sort: CatalogSort,
        is_refreshing: bool,
        focused_idx: usize,
        font_scale: f32,
        palette: &'a AppPalette,
    ) -> Element<'a, CatalogMessage> {
        let p = *palette;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_title = (12.0 * scale).round();
        let s_com = (11.0 * scale).round();
        let s_stats = (10.0 * scale).round();

        // 1. Sort buttons in toolbar
        let sort_btn = |sort_type: CatalogSort, label: &'static str| {
            let is_active = active_sort == sort_type;
            button(text(label).size(11))
                .padding([4, 8])
                .style(move |_theme, _status| iced::widget::button::Style {
                    background: if is_active {
                        Some(p.accent.into())
                    } else {
                        Some(p.bg_card.into())
                    },
                    text_color: if is_active {
                        p.text_primary
                    } else {
                        p.text_muted
                    },
                    border: iced::Border {
                        color: if is_active { p.accent } else { p.border_color },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(CatalogMessage::SortChanged(sort_type))
        };

        let total_count = threads.len();

        let toolbar = Toolbar::new(palette)
            .title(format!("/{}/ - Catalog", board_code))
            .push_pill(format!("{} threads", total_count))
            .push_left(
                button(text("📌 Index").size(11))
                    .padding([4, 8])
                    .on_press(CatalogMessage::BackToBoard),
            )
            .push_right(sort_btn(CatalogSort::BumpOrder, "Bump Order"))
            .push_right(sort_btn(CatalogSort::Date, "Creation Date"))
            .push_right(sort_btn(CatalogSort::Replies, "Reply Count"))
            .push_right(sort_btn(CatalogSort::Images, "Image Count"))
            .refresh(is_refreshing, CatalogMessage::Refresh)
            .view();

        let search_input = text_input("Search catalog (subject, comment, #number)...", search_filter)
            .on_input(CatalogMessage::FilterChanged)
            .padding([4, 10])
            .size(12)
            .style(move |_theme, _status| iced::widget::text_input::Style {
                background: p.bg_input.into(),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                placeholder: p.text_muted,
                value: p.text_primary,
                selection: p.accent,
            });

        let search_bar_container = container(search_input)
            .padding([4, 12])
            .width(Length::Fill);

        // 3. Build Card Grid
        let mut cards: Vec<Element<'a, CatalogMessage>> = Vec::new();

        for (idx, thread) in threads.iter().enumerate() {
            let is_focused = idx == focused_idx;

            // Thumbnail resolution: {storage}/{board}/{year-month}/index/thumbnails/{tim}s.jpg (primary)
            // with fallback to {storage}/{board}/{thread_no}/thumbnails/{tim}s.jpg
            let clean_board = board_code.trim_matches('/').to_lowercase();
            let ym = crate::model::api::client::year_month_from_timestamp(thread.time);
            let board_thumb_dir = crate::model::api::client::board_index_thumbnails_dir(storage_dir, &clean_board, &ym);
            let thread_thumb_dir = crate::model::api::client::thread_thumbnails_dir(storage_dir, &clean_board, thread.time, thread.no);

            let thumb_path = thread.tim.and_then(|tim| {
                let fname = format!("{}s.jpg", tim);
                let p1 = board_thumb_dir.join(&fname);
                if crate::model::api::client::is_real_media_file(&p1) {
                    Some(p1)
                } else {
                    let p2 = thread_thumb_dir.join(&fname);
                    if crate::model::api::client::is_real_media_file(&p2) {
                        Some(p2)
                    } else {
                        None
                    }
                }
            });

            let media_element: Element<'a, CatalogMessage> = if let Some(ref path) = thumb_path {
                    let (tw, th) = crate::iced_ui::media::calculate_thumbnail_size(
                        thread.tn_w,
                        thread.tn_h,
                        thread.w,
                        thread.h,
                        150.0,
                    );
                    container(
                        image(path.to_string_lossy().to_string())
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

            // Subject / Title
            let sub_text = thread.sub.as_deref().unwrap_or("");
            let subject_element = if !sub_text.is_empty() {
                let clean_sub = crate::model::api::clean_html_comment(sub_text);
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
            let com_text = thread.com.as_deref().unwrap_or("");
            let clean_com = crate::model::api::clean_html_comment(com_text);
            let com_element = text(clean_com)
                .size(s_com)
                .color(p.text_secondary)
                .width(Length::Fill)
                .height(Length::Shrink.max(72.0 * scale))
                .align_x(iced::alignment::Horizontal::Center)
                .wrapping(Wrapping::WordOrGlyph)
                .ellipsis(Ellipsis::End);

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
                        color: if is_focused { p.accent } else { p.border_color },
                        width: if is_focused { 2.0 } else { 1.0 },
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                });

            let clickable_card = mouse_area(card_container)
                .on_press(CatalogMessage::OpenThread {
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
                .height(Length::Fill)
                .boxed()
        };

        column![
            toolbar,
            search_bar_container,
            body_content,
        ]
        .spacing(4)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
    }
}
