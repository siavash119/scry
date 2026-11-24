use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, image, mouse_area, row, text, Id, Space};
use iced::{Alignment, Element, Length, Widget};

use bough_iced::AppPalette;
use crate::gui::components::thread_view::format_filesize;
use crate::gui::components::ViewContext;
use crate::gui::media::calculate_thumbnail_size;
use crate::model::api::post::Post;
use crate::model::repository::{ChanRepository, MediaQuery};

pub struct GalleryCard<'a, Message> {
    post: &'a Post,
    board_code: &'a str,
    thread_no: u64,
    repo: &'a ChanRepository,
    is_private: bool,
    media: &'a bough_iced::MediaCache,
    palette: AppPalette,
    font_scale: f32,
    is_focused: bool,
    is_selected: bool,
    card_id: Id,
    source_badge: Option<Element<'a, Message>>,
    on_focus: Option<Message>,
    on_toggle_select: Option<Message>,
    on_open_media: Option<Message>,
    on_right_click: Option<Message>,
}

impl<'a, Message: 'a + Clone> GalleryCard<'a, Message> {
    pub fn new(
        post: &'a Post,
        board_code: &'a str,
        thread_no: u64,
        ctx: ViewContext<'a, '_>,
        card_id: Id,
    ) -> Self {
        Self {
            post,
            board_code,
            thread_no,
            repo: ctx.repo,
            is_private: ctx.is_private,
            media: ctx.media,
            palette: *ctx.palette,
            font_scale: 1.0,
            is_focused: false,
            is_selected: false,
            card_id,
            source_badge: None,
            on_focus: None,
            on_toggle_select: None,
            on_open_media: None,
            on_right_click: None,
        }
    }

    pub fn font_scale(mut self, scale: f32) -> Self {
        self.font_scale = scale;
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.is_focused = focused;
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

    pub fn source_badge(mut self, badge: impl Into<Option<Element<'a, Message>>>) -> Self {
        self.source_badge = badge.into();
        self
    }

    pub fn on_focus(mut self, msg: Message) -> Self {
        self.on_focus = Some(msg);
        self
    }

    pub fn on_open_media(mut self, msg: Message) -> Self {
        self.on_open_media = Some(msg);
        self
    }

    pub fn on_right_click(mut self, msg: Message) -> Self {
        self.on_right_click = Some(msg);
        self
    }

    pub fn view(self) -> Element<'a, Message> {
        let p = self.palette;
        let scale = self.font_scale.clamp(0.5, 3.0);
        let post = self.post;
        let p_no = post.no;

        // 1. Header Row
        let post_num_label = text(format!("#{}", p_no))
            .size((11.0 * scale).round())
            .color(if self.is_focused { p.accent } else { p.text_secondary });

        let select_btn_opt: Option<Element<'a, Message>> = self.on_toggle_select.map(|msg| {
            let is_sel = self.is_selected;
            button(
                text(if is_sel { "✓" } else { "☐" })
                    .size(10)
                    .color(if is_sel { p.text_primary } else { p.text_muted }),
            )
            .padding([0, 3])
            .style(move |_t, _s| button::Style {
                background: if is_sel { Some(p.accent.into()) } else { None },
                border: iced::Border {
                    color: if is_sel { p.accent } else { iced::Color::TRANSPARENT },
                    width: 1.0,
                    radius: 2.0.into(),
                },
                ..Default::default()
            })
            .on_press(msg)
            .boxed()
        });

        let header_row = if let Some(badge) = self.source_badge {
            let post_no_widget: Element<'a, Message> = if let Some(date) = post.now.as_deref().filter(|d| !d.is_empty()) {
                iced::widget::tooltip(
                    post_num_label,
                    container(text(date).size(10).color(p.text_primary))
                        .padding([2, 6])
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(p.bg_surface.into()),
                            border: iced::Border {
                                color: p.border_color,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        }),
                    iced::widget::tooltip::Position::Top,
                )
                .boxed()
            } else {
                post_num_label.boxed()
            };

            let mut r = row![].spacing(4).align_y(Alignment::Center).width(Length::Fill);
            if let Some(sel) = select_btn_opt {
                r = r.push(sel);
            }
            r.push(badge)
                .push(Space::new().width(Length::Fill).boxed())
                .push(post_no_widget)
        } else {
            let author_str = post.clean_name();
            let author_label = text(author_str)
                .size((10.0 * scale).round())
                .color(p.text_muted)
                .wrapping(Wrapping::None)
                .ellipsis(Ellipsis::End);

            let mut r = row![].spacing(4).align_y(Alignment::Center).width(Length::Fill);
            if let Some(sel) = select_btn_opt {
                r = r.push(sel);
            }
            r.push(post_num_label.boxed())
                .push(Space::new().width(Length::Fill).boxed())
                .push(author_label.boxed())
        };

        // 2. Thumbnail
        let (t_w, t_h) = calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, 150.0);
        let thumb_element: Element<'a, Message> = if let Some(thumb_path) = self.repo.peek_media(
            self.is_private,
            MediaQuery::ThreadThumbnail {
                board: self.board_code,
                thread_no: self.thread_no,
                post,
            },
        ) {
            let img = image(self.media.resolve_handle(&thumb_path))
                .width(t_w)
                .height(t_h)
                .content_fit(iced::ContentFit::Contain);

            let mut thumb_btn = button(img)
                .padding(0)
                .style(|_theme, _status| iced::widget::button::Style {
                    background: None,
                    border: iced::Border::default(),
                    ..Default::default()
                });

            if let Some(on_open) = self.on_open_media.clone() {
                thumb_btn = thumb_btn.on_press(on_open);
            }

            let mut thumb_interactive = mouse_area(thumb_btn);
            if let Some(on_right) = self.on_right_click.clone() {
                thumb_interactive = thumb_interactive.on_right_press(on_right);
            }

            thumb_interactive.boxed()
        } else {
            container(text("📷 Loading...").size(11).color(p.text_muted))
                .width(t_w)
                .height(t_h)
                .center_x(t_w)
                .center_y(t_h)
                .boxed()
        };

        // 3. Badges Row
        let is_video = post.is_video();
        let is_gif = post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false);
        let is_spoiler = post.is_spoiler();

        let mut has_badges = false;
        let mut badges_row: iced::widget::Row<Element<'a, Message>> = row![].spacing(4).align_y(Alignment::Center);

        if is_video {
            has_badges = true;
            let tag = if post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".mp4")).unwrap_or(false) {
                "▶ MP4"
            } else {
                "▶ WEBM"
            };
            badges_row = badges_row.push(
                container(text(tag).size(10).color(p.text_primary))
                    .padding([1, 4])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.accent.into()),
                        border: iced::Border { radius: 3.0.into(), ..Default::default() },
                        ..Default::default()
                    })
                    .boxed(),
            );
        } else if is_gif {
            has_badges = true;
            badges_row = badges_row.push(
                container(text("▶ GIF").size(10).color(p.text_primary))
                    .padding([1, 4])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.accent_green.into()),
                        border: iced::Border { radius: 3.0.into(), ..Default::default() },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        if is_spoiler {
            has_badges = true;
            badges_row = badges_row.push(
                container(text("⚠️ SPOILER").size(10).color(p.text_primary))
                    .padding([1, 4])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.danger.into()),
                        border: iced::Border { radius: 3.0.into(), ..Default::default() },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        let has_local_orig = self
            .repo
            .peek_media(
                self.is_private,
                MediaQuery::ThreadOriginal {
                    board: self.board_code,
                    thread_no: self.thread_no,
                    post,
                },
            )
            .is_some();
        if has_local_orig {
            has_badges = true;
            badges_row = badges_row.push(
                container(text("💾 Local").size(9).color(p.accent_green))
                    .padding([1, 3])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_input.into()),
                        border: iced::Border { radius: 2.0.into(), ..Default::default() },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        // 4. File info
        let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
        let ext = post.ext.clone().unwrap_or_default();
        let fullname = format!("{}{}", fname, ext);

        let filename_label = text(fullname)
            .size((11.0 * scale).round())
            .color(p.text_primary)
            .width(Length::Fill)
            .wrapping(Wrapping::None)
            .ellipsis(Ellipsis::End);

        let dim_str = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
        let size_str = post.fsize.map(format_filesize).unwrap_or_default();
        let meta_str = if size_str.is_empty() {
            dim_str
        } else {
            format!("{} • {}", dim_str, size_str)
        };
        let meta_label = text(meta_str)
            .size((10.0 * scale).round())
            .color(p.text_muted)
            .width(Length::Fill)
            .wrapping(Wrapping::None)
            .ellipsis(Ellipsis::End);

        // 5. Structure Card Column
        let mut card_col: iced::widget::Column<Element<'a, Message>> = column![
            header_row.boxed(),
            container(thumb_element)
                .width(Length::Fill)
                .center_x(Length::Fill)
                .boxed(),
        ]
        .spacing(4)
        .align_x(Alignment::Center)
        .width(Length::Fixed(174.0));

        if has_badges {
            card_col = card_col.push(badges_row.boxed());
        }

        card_col = card_col
            .push(filename_label.boxed())
            .push(meta_label.boxed());

        let card_container = container(card_col)
            .id(self.card_id)
            .padding(8)
            .width(Length::Fixed(190.0))
            .clip(true)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_card.into()),
                border: iced::Border {
                    color: if self.is_focused { p.accent } else { p.border_color },
                    width: if self.is_focused { 2.0 } else { 1.0 },
                    radius: 6.0.into(),
                },
                ..Default::default()
            });

        let mut interactive_card = mouse_area(card_container)
            .interaction(iced::mouse::Interaction::Pointer);

        if let Some(on_focus) = self.on_focus {
            interactive_card = interactive_card.on_press(on_focus);
        }

        if let Some(on_right) = self.on_right_click {
            interactive_card = interactive_card.on_right_press(on_right);
        }

        interactive_card.boxed()
    }
}
