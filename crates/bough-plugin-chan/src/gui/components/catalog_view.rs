use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::{LineHeight, Wrapping};
use iced::Widget;
use iced::widget::{column, container, image, mouse_area, rich_text, row, scrollable, text};
use iced::{Alignment, ContentFit, Element, Length, Pixels};

use crate::gui::app::state::CatalogSort;
use bough_iced::{PageLayout, Toolbar, toolbar_button, toolbar_toggle_button};
use crate::gui::components::rich_comment::build_highlighted_comment_spans;
use crate::gui::components::ViewContext;
use crate::model::api::catalog::CatalogThread;
use crate::model::settings::GalleryLayoutMode;

pub const CATALOG_SCROLLABLE_ID: &str = "catalog_scrollable";

const CATALOG_CARD_OUTER_W: f32 = 186.0;
const CATALOG_CARD_INNER_W: f32 = 170.0;
const MAX_SUBJECT_ROWS: usize = 3;
const MAX_TEASER_ROWS: usize = 6;

pub fn catalog_thread_card_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("catalog_thread_{}", thread_no))
}

pub use crate::core::CatalogMessage;

fn measure_wrapped_subject_rows(text_str: &str, font_size: f32, row_h: f32, max_width: f32) -> usize {
    if text_str.is_empty() {
        return 0;
    }
    use iced::advanced::text::Paragraph as _;
    let paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph::with_text(
        iced::advanced::Text {
            content: text_str,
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
    );
    let h = paragraph.min_bounds().height.max(row_h);
    ((h / row_h.max(1.0)).round() as usize).clamp(1, MAX_SUBJECT_ROWS)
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
        let scale = ctx.font_scale.clamp(0.5, 3.0);
        let s_title = (12.0 * scale).round();
        let s_com = (11.0 * scale).round();
        let s_stats = (10.0 * scale).round();
        let stats_h = (16.0 * scale).round().max(14.0);
        let teaser_row_h = (16.0 * scale).round().max(11.0);
        let max_text_h = (MAX_TEASER_ROWS as f32) * teaser_row_h;
        let layout_mode = ctx.gallery_layout_mode;

        let thumb_key = ctx.repo.peek_media(
            ctx.is_private,
            crate::model::repository::MediaQuery::CatalogThumbnail {
                board: board_code,
                thread,
            },
        );

        let (tw, th) = if thread.has_file() {
            crate::gui::media::compute_thumbnail_pixel_dims(
                thread.tn_w,
                thread.tn_h,
                thread.w,
                thread.h,
                150.0,
            )
        } else {
            match layout_mode {
                GalleryLayoutMode::Tight => (150.0, 64.0),
                GalleryLayoutMode::Fixed => (150.0, 150.0),
            }
        };
        let slot_h = match layout_mode {
            GalleryLayoutMode::Tight => {
                if thread.has_file() {
                    th.max(28.0)
                } else {
                    64.0
                }
            }
            GalleryLayoutMode::Fixed => 150.0,
        };

        let media_inner: Element<'a, CatalogMessage> = if let Some(ref key) = thumb_key {
            let img = image(ctx.media.resolve_handle(key))
                .width(Length::Fixed(tw))
                .height(Length::Fixed(th))
                .content_fit(ContentFit::Contain);
            match layout_mode {
                GalleryLayoutMode::Tight => container(img)
                    .width(Length::Fixed(tw))
                    .height(Length::Fixed(slot_h))
                    .center_x(Length::Fixed(tw))
                    .center_y(Length::Fixed(slot_h))
                    .boxed(),
                GalleryLayoutMode::Fixed => container(img)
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
                    .boxed(),
            }
        } else {
            let box_w = match layout_mode {
                GalleryLayoutMode::Tight => tw,
                GalleryLayoutMode::Fixed => 150.0,
            };
            container(text("🖼").size(22).color(p.text_muted).wrapping(Wrapping::None))
                .width(Length::Fixed(box_w))
                .height(Length::Fixed(slot_h))
                .center_x(Length::Fixed(box_w))
                .center_y(Length::Fixed(slot_h))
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

        // 2. Fixed single-line stats row: R: 123 / I: 45 + inline 📌 / 🔒 / MATCH
        let replies_count = thread.replies.unwrap_or(0);
        let images_count = thread.images.unwrap_or(0);
        let stats_text = format!("R: {} / I: {}", replies_count, images_count);

        let mut stats_row = row![
            text(stats_text)
                .size(s_stats)
                .color(p.text_muted)
                .wrapping(Wrapping::None)
                .ellipsis(Ellipsis::End)
        ]
        .spacing(4)
        .align_y(Alignment::Center);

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
        let sub_rows = measure_wrapped_subject_rows(
            clean_sub,
            s_title,
            teaser_row_h,
            CATALOG_CARD_INNER_W,
        );
        let sub_h = (sub_rows as f32) * teaser_row_h;
        let rem_com_rows = MAX_TEASER_ROWS.saturating_sub(sub_rows);
        let rem_com_h = (rem_com_rows as f32) * teaser_row_h;

        let mut teaser_children: Vec<Element<'a, CatalogMessage>> = Vec::with_capacity(2);
        if !clean_sub.is_empty() && sub_h > 0.0 {
            teaser_children.push(
                text(clean_sub)
                    .size(s_title)
                    .line_height(LineHeight::Absolute(Pixels(teaser_row_h)))
                    .color(p.accent)
                    .width(Length::Fill)
                    .height(Length::Fixed(sub_h))
                    .align_x(iced::alignment::Horizontal::Center)
                    .wrapping(Wrapping::WordOrGlyph)
                    .ellipsis(Ellipsis::End)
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
                rich_text(spans)
                    .on_link_click(iced::never)
                    .size(s_com)
                    .line_height(LineHeight::Absolute(Pixels(teaser_row_h)))
                    .color(p.text_secondary)
                    .width(Length::Fill)
                    .height(Length::Shrink.max(rem_com_h))
                    .align_x(iced::alignment::Horizontal::Center)
                    .wrapping(Wrapping::WordOrGlyph)
                    .ellipsis(Ellipsis::End)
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
        let b_code = board_code.to_string();
        let open_title = format!("/{}/ - {}", board_code, thread.display_title());

        let card_container = container(card_content)
            .id(catalog_thread_card_id(thread_no))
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
            let grid = row(cards).spacing(12).wrap().vertical_spacing(12);
            scrollable(container(grid).padding(16).center_x(Length::Fill))
                .id(iced::widget::Id::new(CATALOG_SCROLLABLE_ID))
                .auto_scroll(true)
                .smooth_scroll(ctx.smooth_wheel_scrolling)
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

#[cfg(test)]
mod tests {
    use super::*;
    use bough_core::TestSandbox;
    use bough_iced::theme::DARK_PALETTE;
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
        let media = bough_iced::MediaCache::new();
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
                    image_scaling_mode: bough_core::ImageScalingMode::TiledCpu,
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
}
