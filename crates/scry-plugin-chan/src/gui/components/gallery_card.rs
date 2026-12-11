use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::widget::{Id, Space, Stack, button, column, container, image, mouse_area, row, text};
use iced::{Alignment, Element, Length, Widget};

use scry_iced::{AppPalette, contrast_text_on_color};
use crate::core::geometry::{
    GalleryMediaKindPill, compute_post_attachment_gallery_card_metrics,
    compute_post_gallery_card_metrics, project_post_attachment_overlay_pills,
};
use crate::gui::components::ViewContext;
use crate::gui::components::thread_view::format_filesize;
use crate::model::api::post::Post;
use crate::model::repository::ChanRepository;
use crate::model::settings::GalleryLayoutMode;

pub struct GalleryCard<'a, Message> {
    post: &'a Post,
    attachment_idx: usize,
    attachment_count: usize,
    board_code: &'a str,
    thread_no: u64,
    repo: &'a ChanRepository,
    is_private: bool,
    media: &'a scry_iced::MediaCache,
    palette: AppPalette,
    font_scale: f32,
    layout_mode: GalleryLayoutMode,
    timestamp_display_mode: scry_core::TimestampDisplayMode,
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
            attachment_idx: 0,
            attachment_count: post.attachment_count().max(1),
            board_code,
            thread_no,
            repo: ctx.repo,
            is_private: ctx.is_private,
            media: ctx.media,
            palette: *ctx.palette,
            font_scale: 1.0,
            layout_mode: ctx.gallery_layout_mode,
            timestamp_display_mode: ctx.timestamp_display_mode,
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

    pub fn layout_mode(mut self, mode: GalleryLayoutMode) -> Self {
        self.layout_mode = mode;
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

    pub fn attachment(mut self, attachment_idx: usize, attachment_count: usize) -> Self {
        self.attachment_idx = attachment_idx;
        self.attachment_count = attachment_count.max(1);
        self
    }

    /// Computes the exact outer pixel height of a [`GalleryCard`] without widget construction.
    pub fn exact_card_height(
        post: &Post,
        font_scale: f32,
        layout_mode: GalleryLayoutMode,
    ) -> f32 {
        compute_post_gallery_card_metrics(post, font_scale, layout_mode).iced_outer_height
    }

    /// Computes the exact outer pixel height of `attachment_idx`'s [`GalleryCard`].
    pub fn exact_attachment_card_height(
        post: &Post,
        attachment_idx: usize,
        font_scale: f32,
        layout_mode: GalleryLayoutMode,
    ) -> f32 {
        compute_post_attachment_gallery_card_metrics(post, attachment_idx, font_scale, layout_mode)
            .iced_outer_height
    }

    pub fn view(self) -> Element<'a, Message> {
        let p = self.palette;
        let scale = self.font_scale.clamp(0.5, 3.0);
        let post = self.post;
        let p_no = post.no;
        let att_idx = self.attachment_idx;
        let att_count = self.attachment_count;
        let metrics =
            compute_post_attachment_gallery_card_metrics(post, att_idx, scale, self.layout_mode);

        // 1. Header Row
        let num_display = if att_count >= 2 {
            format!("#{} [{}/{}]", p_no, att_idx + 1, att_count)
        } else {
            format!("#{}", p_no)
        };
        let post_num_label = text(num_display)
            .size((11.0 * scale).round())
            .color(if self.is_focused { p.accent } else { p.text_secondary });

        let select_btn_opt: Option<Element<'a, Message>> = self.on_toggle_select.map(|msg| {
            let is_sel = self.is_selected;
            button(
                text(if is_sel { "✓" } else { "☐" })
                    .size(10)
                    .color(if is_sel {
                        scry_iced::theme::contrast_text_on_color(&p, p.accent)
                    } else {
                        p.text_muted
                    }),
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

        let header_h = metrics.header_h;
        let fname_h = metrics.fname_h;
        let meta_h = metrics.meta_h;

        let header_row = if let Some(badge) = self.source_badge {
            let post_no_widget: Element<'a, Message> =
                if let Some(date) = crate::core::geometry::format_chan_post_timestamp(
                    post,
                    self.timestamp_display_mode,
                ) {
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
                    )
                    .position(iced::widget::tooltip::Position::Top)
                    .boxed()
                } else {
                    post_num_label.boxed()
                };

            let mut r = row![]
                .spacing(4)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .height(Length::Fixed(header_h));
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

            let mut r = row![]
                .spacing(4)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .height(Length::Fixed(header_h));
            if let Some(sel) = select_btn_opt {
                r = r.push(sel);
            }
            r.push(post_num_label.boxed())
                .push(Space::new().width(Length::Fill).boxed())
                .push(author_label.boxed())
        };

        // 2. Thumbnail Slot + Overlaid Corner Pills (card size never changes when pills are present)
        let (t_w, t_h, slot_h) = (metrics.thumb_w, metrics.thumb_h, metrics.slot_h);
        let thumb_element: Element<'a, Message> = if let Some(thumb_path) = self.repo.peek_media(
            self.is_private,
            &post.thread_thumb_ref_at(self.board_code, self.thread_no, att_idx),
        ) {
            let img = image(self.media.resolve_handle_nonblocking(&thumb_path))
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

        let thumb_base = container(thumb_element)
            .width(Length::Fill)
            .height(Length::Fixed(slot_h))
            .center_x(Length::Fill)
            .center_y(Length::Fixed(slot_h))
            .boxed();

        let has_local_orig = self
            .repo
            .peek_media(
                self.is_private,
                &post.thread_original_ref_at(self.board_code, self.thread_no, att_idx),
            )
            .is_some();
        let pills = project_post_attachment_overlay_pills(post, att_idx, has_local_orig);

        let thumb_box: Element<'a, Message> = if pills.has_any() {
            let mut top_overlay = row![].width(Length::Fill).align_y(Alignment::Center);
            if let Some(spoiler_lbl) = pills.spoiler_top_left {
                let fg = contrast_text_on_color(&p, p.danger);
                top_overlay = top_overlay.push(
                    container(text(spoiler_lbl).size(9).color(fg).wrapping(Wrapping::None))
                        .padding([1, 4])
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(iced::Color { a: 0.92, ..p.danger }.into()),
                            border: iced::Border {
                                radius: 3.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .boxed(),
                );
            }
            top_overlay = top_overlay.push(Space::new().width(Length::Fill).boxed());

            let mut bottom_overlay = row![].width(Length::Fill).align_y(Alignment::Center);
            if let Some(kind_pill) = pills.media_kind_bottom_left {
                let bg_col = match kind_pill {
                    GalleryMediaKindPill::Mp4 | GalleryMediaKindPill::Webm => p.accent,
                    GalleryMediaKindPill::Gif => p.accent_green,
                };
                let fg = contrast_text_on_color(&p, bg_col);
                bottom_overlay = bottom_overlay.push(
                    container(
                        text(kind_pill.label())
                            .size(9)
                            .color(fg)
                            .wrapping(Wrapping::None),
                    )
                    .padding([1, 4])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(iced::Color { a: 0.92, ..bg_col }.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .boxed(),
                );
            }

            bottom_overlay = bottom_overlay.push(Space::new().width(Length::Fill).boxed());

            if let Some(local_lbl) = pills.local_bottom_right {
                bottom_overlay = bottom_overlay.push(
                    container(
                        text(local_lbl)
                            .size(9)
                            .color(p.accent_green)
                            .wrapping(Wrapping::None),
                    )
                    .padding([1, 4])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(iced::Color { a: 0.88, ..p.bg_base }.into()),
                        border: iced::Border {
                            color: p.accent_green,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed(),
                );
            }

            let pills_overlay = container(
                column![
                    top_overlay.boxed(),
                    Space::new().height(Length::Fill).boxed(),
                    bottom_overlay.boxed(),
                ]
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .padding(3)
            .width(Length::Fill)
            .height(Length::Fixed(slot_h))
            .boxed();

            Stack::with_children(vec![thumb_base, pills_overlay])
                .width(Length::Fill)
                .height(Length::Fixed(slot_h))
                .boxed()
        } else {
            thumb_base
        };

        // 3. File info (strictly fixed single-line heights)
        let att_opt = post.attachment_at(att_idx);
        let (fullname, meta_str) = if let Some(ref att) = att_opt {
            let fname = if att.filename.trim().is_empty() {
                "file".to_string()
            } else {
                crate::model::api::post::decode_html_entities(&att.filename)
            };
            let fullname = format!("{}{}", fname, att.ext);
            let dim_str = format!("{}x{}", att.w.unwrap_or(0), att.h.unwrap_or(0));
            let meta_str = if att.fsize > 0 {
                format!("{} • {}", dim_str, format_filesize(att.fsize))
            } else {
                dim_str
            };
            (fullname, meta_str)
        } else {
            let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
            let ext = post.ext.clone().unwrap_or_default();
            let fullname = format!("{}{}", fname, ext);
            let dim_str = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
            let size_str = post.fsize.map(format_filesize).unwrap_or_default();
            let meta_str = if size_str.is_empty() {
                dim_str
            } else {
                format!("{} • {}", dim_str, size_str)
            };
            (fullname, meta_str)
        };

        let filename_row = container(
            text(fullname)
                .size((11.0 * scale).round())
                .color(p.text_primary)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .wrapping(Wrapping::None)
                .ellipsis(Ellipsis::End),
        )
        .width(Length::Fill)
        .height(Length::Fixed(fname_h))
        .align_y(Alignment::Center);

        let meta_row = container(
            text(meta_str)
                .size((10.0 * scale).round())
                .color(p.text_muted)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .wrapping(Wrapping::None)
                .ellipsis(Ellipsis::End),
        )
        .width(Length::Fill)
        .height(Length::Fixed(meta_h))
        .align_y(Alignment::Center);

        // 4. Structure Card Column (always 4 fixed-role elements)
        let card_col: iced::widget::Column<Element<'a, Message>> = column![
            header_row.boxed(),
            thumb_box,
            filename_row.boxed(),
            meta_row.boxed(),
        ]
        .spacing(4)
        .align_x(Alignment::Center)
        .width(Length::Fixed(174.0));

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
    async fn test_iced_gallery_card_tight_vs_fixed_and_pill_size_invariance() {
        let sandbox = TestSandbox::new("iced_gallery_card_sizing");
        let store = crate::model::archive_store::ArchiveStore::new(sandbox.join("archives"));
        let repo = ChanRepository::new(
            crate::model::api::client::ChanClient::new(crate::model::api::ChanSite::four_chan()),
            store.clone(),
        );
        let media = scry_iced::MediaCache::new();
        let session = crate::model::session::TabSession::default();
        let view_cache = crate::gui::app::state::ChanTabViewCache::new();

        let make_post = |no: u64, tim: u64, ext: &str, tn_w: u32, tn_h: u32, spoiler: bool| Post {
            no,
            resto: if no == 1000 { 0 } else { 1000 },
            time: 1_715_000_000,
            name: "Anonymous".to_string(),
            tim: Some(tim),
            filename: Some(format!("media_{no}")),
            ext: Some(ext.to_string()),
            w: Some(tn_w * 8),
            h: Some(tn_h * 8),
            tn_w: Some(tn_w),
            tn_h: Some(tn_h),
            fsize: Some(2_097_152),
            spoiler: spoiler.then_some(1),
            ..Default::default()
        };

        let p_jpg = make_post(1000, 1_715_000_001_000, ".jpg", 125, 70, false);
        let p_gif = make_post(1001, 1_715_000_002_000, ".gif", 125, 70, false);
        let p_webm = make_post(1002, 1_715_000_003_000, ".webm", 125, 70, false);
        let p_mp4_all_pills = make_post(1003, 1_715_000_004_000, ".mp4", 125, 70, true);
        let p_portrait = make_post(1004, 1_715_000_005_000, ".png", 70, 125, false);

        let thread = crate::model::api::Thread::new(vec![
            p_jpg.clone(),
            p_gif.clone(),
            p_webm.clone(),
            p_mp4_all_pills.clone(),
            p_portrait.clone(),
        ]);
        store.save_thread("g", 1000, &thread).expect("save thread");
        let tdir = store.resolve_thread_dir("g", 1_715_000_000, 1000);
        // Write valid MP4 magic bytes (`ftyp`) via `write_media_file` so `peek_media(ThreadOriginal)` resolves `💾 Local` on #1003!
        store
            .write_media_file(
                &tdir.join("1715000004000.mp4"),
                b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom",
            )
            .expect("write local mp4");
        assert!(
            repo.peek_media(false, &p_mp4_all_pills.thread_original_ref("g", 1000))
                .is_some(),
            "Expected #1003 to resolve local original media for 💾 Local pill"
        );

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia");

        let measure_card = |post: &Post, mode: GalleryLayoutMode| -> Size {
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
            let mut el: Element<'_, ()> = GalleryCard::new(
                post,
                "g",
                1000,
                ctx,
                Id::from(format!("gal_{}", post.no)),
            )
            .layout_mode(mode)
            .on_toggle_select(())
            .view();
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                &renderer,
                &Limits::new(Size::ZERO, Size::new(960.0, 960.0)),
            );
            tree.size
        };

        // 1. Tight mode: all 16:9 cards have identical size despite GIF / WEBM / MP4 / SPOILER / Local pills,
        //    and 16:9 cards are tighter vertically than 9:16 portrait cards!
        let sz_jpg_tight = measure_card(&p_jpg, GalleryLayoutMode::Tight);
        let sz_gif_tight = measure_card(&p_gif, GalleryLayoutMode::Tight);
        let sz_webm_tight = measure_card(&p_webm, GalleryLayoutMode::Tight);
        let sz_mp4_tight = measure_card(&p_mp4_all_pills, GalleryLayoutMode::Tight);
        let sz_portrait_tight = measure_card(&p_portrait, GalleryLayoutMode::Tight);

        assert_eq!(sz_jpg_tight, sz_gif_tight, "GIF pill must not alter card size");
        assert_eq!(sz_jpg_tight, sz_webm_tight, "WEBM pill must not alter card size");
        assert_eq!(
            sz_jpg_tight, sz_mp4_tight,
            "MP4 + SPOILER + Local pills must not alter card size"
        );
        assert!(
            sz_jpg_tight.height < sz_portrait_tight.height - 40.0,
            "Tight gallery mode must hug landscape thumbnail height ({:?} vs portrait {:?})",
            sz_jpg_tight,
            sz_portrait_tight
        );

        // 2. Fixed mode: ALL cards (landscape, portrait, 0 pills, 3 pills) have identical outer dimensions!
        let sz_jpg_fixed = measure_card(&p_jpg, GalleryLayoutMode::Fixed);
        let sz_mp4_fixed = measure_card(&p_mp4_all_pills, GalleryLayoutMode::Fixed);
        let sz_portrait_fixed = measure_card(&p_portrait, GalleryLayoutMode::Fixed);
        assert_eq!(sz_jpg_fixed, sz_mp4_fixed);
        assert_eq!(
            sz_jpg_fixed, sz_portrait_fixed,
            "Fixed gallery mode must produce identical size across all aspect ratios ({:?} vs {:?})",
            sz_jpg_fixed, sz_portrait_fixed
        );
    }
}
