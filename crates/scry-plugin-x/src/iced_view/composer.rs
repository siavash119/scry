use scry_core::TabId;
use scry_iced::{
    AppPalette, AuthRecoveryBanner, DockablePanelContent, PluginSnapshot, ViewEvent,
    text_editor_style, text_input_style, toolbar_button, toolbar_pill, toolbar_toggle_button,
};
use iced::widget::{Id, button, column, container, row, text, text_editor, text_input};
use iced::{Alignment, Element, Length, Widget};

use crate::core::card_spec::{format_compact_count, post_has_playable_video_or_gif};
use crate::core::{X_COMPOSER_PANEL_KEY, XCore, XMessage, XTabSession};
use crate::model::draft::{XDraftTarget, format_byte_size};
use crate::model::post::{XMediaKind, XPost};
use crate::model::route::XRoute;

use super::XIcedViewMsg;

pub const X_COMPOSER_BODY_INPUT_ID: &str = "x_composer_body_editor";

#[derive(Debug, Default)]
pub struct XIcedComposerBuffers {
    pub normal_content: text_editor::Content,
    pub normal_synced: String,
    pub private_content: text_editor::Content,
    pub private_synced: String,
}

impl XIcedComposerBuffers {
    pub fn sync_from_core(&mut self, core: &XCore) {
        let normal_txt = &core.composer_lane(false).draft.text;
        if normal_txt != &self.normal_synced {
            self.normal_content = text_editor::Content::with_text(normal_txt);
            self.normal_synced = normal_txt.clone();
        }
        let priv_txt = &core.composer_lane(true).draft.text;
        if priv_txt != &self.private_synced {
            self.private_content = text_editor::Content::with_text(priv_txt);
            self.private_synced = priv_txt.clone();
        }
    }

    pub fn apply_action(&mut self, is_private: bool, action: text_editor::Action) -> Option<String> {
        let is_edit = action.is_edit();
        if is_private {
            scry_iced::perform_text_editor_action(&mut self.private_content, action);
            if is_edit {
                let s = self.private_content.text();
                self.private_synced = s.clone();
                return Some(s);
            }
        } else {
            scry_iced::perform_text_editor_action(&mut self.normal_content, action);
            if is_edit {
                let s = self.normal_content.text();
                self.normal_synced = s.clone();
                return Some(s);
            }
        }
        None
    }

    pub fn content_for(&self, is_private: bool) -> &text_editor::Content {
        if is_private {
            &self.private_content
        } else {
            &self.normal_content
        }
    }
}

pub fn is_iced_panel_private(
    target_tab: Option<TabId>,
    snap: PluginSnapshot<'_, XRoute, XTabSession>,
) -> bool {
    crate::core::view_models::is_x_panel_private(target_tab, &snap)
}

pub fn view_composer_panel<'a>(
    buffers: &'a XIcedComposerBuffers,
    core: &'a XCore,
    panel_key: &str,
    target_tab: Option<TabId>,
    snap: PluginSnapshot<'a, XRoute, XTabSession>,
    palette: AppPalette,
) -> Option<DockablePanelContent<'a, ViewEvent<XMessage, XIcedViewMsg>>> {
    if panel_key != X_COMPOSER_PANEL_KEY {
        return None;
    }
    let p = palette;
    let is_priv = is_iced_panel_private(target_tab, snap);
    let active_tab = target_tab.or(snap.active_tab);
    let lane = core.composer_lane(is_priv);
    let draft = &lane.draft;

    let spec = crate::core::view_models::build_x_composer_view_spec(core, is_priv);
    let chip_label = spec.chip_label;
    let mut panel = DockablePanelContent::new(spec.panel_title, iced::widget::Space::new().boxed())
        .with_badge(toolbar_pill(chip_label.clone(), &p))
        .with_min_size(spec.min_size.0, spec.min_size.1);
    if let Some(priv_badge) = spec.private_badge {
        panel = panel.with_badge(toolbar_pill(priv_badge, &p));
    }

    let mut col_items: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = Vec::new();

    // Target chip row + optional reset to New Post
    let target_bg = scry_iced::nested_card_surface(&p, false);
    let mut target_row = row![
        container(scry_iced::icons::icon_label(
            scry_core::IconId::Pen,
            12.0,
            p.accent,
            chip_label,
            12.0,
            p.text_primary,
        ))
        .padding([4, 8])
        .style(move |_t| iced::widget::container::Style {
            background: Some(target_bg.into()),
            border: iced::Border {
                color: p.accent,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .boxed(),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if spec.can_reset_target {
        target_row = target_row.push(scry_iced::icons::toolbar_icon_label_button(
            scry_core::IconId::RotateRight,
            12.0,
            "New Post",
            12.0,
            &p,
            None,
            ViewEvent::Core(XMessage::ResetComposerTargetToNew { is_private: is_priv }),
        ));
    }
    target_row = target_row.push(toolbar_toggle_button(
        "Long-Form (>280)",
        draft.long_form,
        &p,
        ViewEvent::Core(XMessage::ComposerToggleLongForm {
            is_private: is_priv,
            enabled: !draft.long_form,
        }),
    ));
    col_items.push(target_row.wrap().boxed());

    // Inline AuthRecoveryBanner on 226 / 326 / 32 / 401 / Cloudflare challenge
    if let Some(ref rec) = lane.auth_recovery {
        let active_src = core.cookie_store.shared().cookie_import_source();
        let src_opts = core.cookie_store.shared().available_import_sources();
        let banner = AuthRecoveryBanner::new(rec, &p)
            .scope("x_composer_recovery")
            .import_source(&active_src, &src_opts)
            .on_action(move |action| {
                ViewEvent::Core(XMessage::AuthRecovery {
                    tab_id: None,
                    is_private: is_priv,
                    action,
                })
            })
            .into_element();
        col_items.push(banner);
    } else if let Some(ref err_msg) = lane.status_error {
        col_items.push(
            container(text(err_msg.clone()).size(12).color(p.danger))
                .padding([6, 10])
                .width(Length::Fill)
                .style(move |_t| iced::widget::container::Style {
                    background: Some(p.bg_input.into()),
                    border: iced::Border {
                        color: p.danger,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
        );
    }

    // Multi-line body editor
    let editor = text_editor(buffers.content_for(is_priv))
        .id(Id::new(X_COMPOSER_BODY_INPUT_ID))
        .placeholder("Write an X post, reply, or quote…")
        .height(Length::Fixed(110.0))
        .padding(10)
        .style(move |_theme, status| text_editor_style(&p, status))
        .on_action(move |action| {
            ViewEvent::View(XIcedViewMsg::ComposerEditorAction {
                is_private: is_priv,
                action,
            })
        })
        .boxed();
    col_items.push(editor);

    // Live Twitter-text weighted character counter + media controls
    let metrics = draft.weighted_metrics();
    let limit = draft.char_limit();
    let over_limit = metrics.weighted_len > limit;
    let counter_txt = if metrics.url_count > 0 {
        format!(
            "{} / {} ({} URL × 23)",
            metrics.weighted_len, limit, metrics.url_count
        )
    } else {
        format!("{} / {}", metrics.weighted_len, limit)
    };
    let counter_color = if over_limit {
        p.danger
    } else {
        p.text_secondary
    };

    let media_bar = row![
        toolbar_button(
            "Attach Media",
            &p,
            ViewEvent::Core(XMessage::RequestDraftFilePicker { is_private: is_priv }),
        ),
        toolbar_button(
            "Paste Media",
            &p,
            ViewEvent::Core(XMessage::PasteDraftFromClipboard { is_private: is_priv }),
        ),
        text(counter_txt).size(12).color(counter_color).boxed(),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .wrap()
    .boxed();
    col_items.push(media_bar);

    // Attachment strip with per-media alt-text
    for (idx, att) in draft.attachments.iter().enumerate() {
        let kind_badge = match att.kind {
            XMediaKind::Image => "IMG",
            XMediaKind::Gif => "GIF",
            XMediaKind::Video => "VID",
        };
        let hdr = row![
            text(format!(
                "{kind_badge} {} ({})",
                att.display_name(),
                format_byte_size(att.size_bytes)
            ))
            .size(11.5)
            .color(p.text_primary)
            .boxed(),
            scry_iced::icons::toolbar_icon_label_button(
                scry_core::IconId::Xmark,
                11.0,
                "Remove",
                12.0,
                &p,
                None,
                ViewEvent::Core(XMessage::RemoveDraftAttachment {
                    is_private: is_priv,
                    index: idx,
                }),
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap()
        .boxed();

        let alt_input = text_input("Alt text (optional)", &att.alt_text)
            .size(12)
            .padding([5, 8])
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status))
            .on_input(move |v| {
                ViewEvent::Core(XMessage::SetDraftAttachmentAltText {
                    is_private: is_priv,
                    index: idx,
                    alt_text: v,
                })
            })
            .boxed();

        col_items.push(
            container(column![hdr, alt_input].spacing(5))
                .padding([6, 8])
                .width(Length::Fill)
                .style(move |_t| iced::widget::container::Style {
                    background: Some(p.bg_card.into()),
                    border: iced::Border {
                        color: p.border_subtle,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
        );
    }

    // Submit & Clear row
    let submit_lbl = if lane.submitting {
        "Publishing…"
    } else if draft.long_form {
        "Publish Long-Form"
    } else {
        match draft.target {
            XDraftTarget::NewPost => "Post",
            XDraftTarget::Reply { .. } => "Reply",
            XDraftTarget::QuotePost { .. } => "Post Quote",
        }
    };

    let is_disabled = over_limit || draft.is_empty();
    let submit_content: Element<'a, ViewEvent<XMessage, XIcedViewMsg>> = if lane.submitting {
        let fg = if is_disabled {
            p.text_muted
        } else {
            scry_iced::theme::contrast_text_on_color(&p, p.accent)
        };
        row![
            scry_iced::icons::icon(scry_core::IconId::Spinner, 12.5, fg),
            text(submit_lbl).size(12.5),
        ]
        .spacing(5)
        .align_y(Alignment::Center)
        .boxed()
    } else {
        text(submit_lbl).size(12.5).boxed()
    };
    let submit_btn = button(submit_content)
        .padding([6, 14])
        .style(move |_t, status| {
            let hov = matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            );
            let bg = if is_disabled {
                p.bg_input
            } else if hov {
                p.accent_hover
            } else {
                p.accent
            };
            iced::widget::button::Style {
                background: Some(bg.into()),
                text_color: if is_disabled {
                    p.text_muted
                } else {
                    scry_iced::contrast_text_on_color(&p, bg)
                },
                border: iced::Border {
                    color: if over_limit {
                        p.danger
                    } else if is_disabled {
                        p.border_subtle
                    } else {
                        bg
                    },
                    width: 1.0,
                    radius: 5.0.into(),
                },
                ..Default::default()
            }
        })
        .on_press(ViewEvent::Core(XMessage::SubmitComposerDraft {
            is_private: is_priv,
            active_tab,
        }))
        .boxed();

    let action_row = row![
        submit_btn,
        toolbar_button(
            "Clear",
            &p,
            ViewEvent::Core(XMessage::ClearComposerDraft { is_private: is_priv }),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .wrap()
    .boxed();
    col_items.push(action_row);

    panel.body = column(col_items).spacing(8).width(Length::Fill).boxed();
    Some(panel)
}

fn compact_action_chip<'a>(
    label: String,
    active_color: Option<iced::Color>,
    scale: f32,
    p: &AppPalette,
    msg: XMessage,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let fg = active_color.unwrap_or(p.text_secondary);
    compact_action_chip_content(
        text(label).size((11.5 * scale).round()).color(fg).boxed(),
        active_color,
        p,
        msg,
    )
}

fn compact_action_chip_content<'a>(
    content: Element<'a, ViewEvent<XMessage, XIcedViewMsg>>,
    active_color: Option<iced::Color>,
    p: &AppPalette,
    msg: XMessage,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let fg = active_color.unwrap_or(p.text_secondary);
    button(content)
        .padding([2, 7])
        .style(move |_theme, status| {
            let hov = matches!(status, iced::widget::button::Status::Hovered);
            iced::widget::button::Style {
                background: Some(
                    if hov {
                        p_copy.bg_card_hover
                    } else {
                        p_copy.bg_input
                    }
                    .into(),
                ),
                text_color: fg,
                border: iced::Border {
                    color: if let Some(ac) = active_color {
                        ac
                    } else if hov {
                        p_copy.border_color
                    } else {
                        p_copy.border_subtle
                    },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .on_press(ViewEvent::Core(msg))
        .boxed()
}

#[allow(clippy::too_many_arguments)]
pub fn render_iced_post_footer<'a>(
    tab_id: TabId,
    post: &XPost,
    active_media_tile: usize,
    is_own: bool,
    is_private: bool,
    is_post_pinned: bool,
    is_author_filtered: bool,
    is_downloading_player: bool,
    for_screenshot: bool,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let icon_px = (11.5 * scale).round();
    let count_pt = (11.5 * scale).round();
    let make_metric_chip = |id: scry_core::IconId,
                            count: String,
                            active_color: Option<iced::Color>,
                            tip: &'static str,
                            msg: XMessage| {
        let fg = active_color.unwrap_or(p.text_secondary);
        scry_iced::icons::with_tooltip(
            compact_action_chip_content(
                scry_iced::icons::icon_label(id, icon_px, fg, count, count_pt, fg),
                active_color,
                p,
                msg,
            ),
            tip,
            p,
        )
    };
    let mut items: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = vec![
        make_metric_chip(
            scry_core::IconId::Comment,
            format_compact_count(post.reply_count),
            None,
            "Reply",
            XMessage::OpenComposerReply {
                tab_id: Some(tab_id),
                status_id: post.status_id,
                author_handle: post.author.handle.clone(),
            },
        ),
        make_metric_chip(
            scry_core::IconId::Retweet,
            format_compact_count(post.repost_count),
            post.reposted.then_some(p.accent_green),
            "Repost / Quote",
            XMessage::PromptRepostChoice {
                tab_id,
                status_id: post.status_id,
            },
        ),
        make_metric_chip(
            scry_core::IconId::Heart,
            format_compact_count(post.like_count),
            post.liked.then_some(p.danger),
            "Like",
            XMessage::ToggleLikePost {
                tab_id,
                status_id: post.status_id,
            },
        ),
        make_metric_chip(
            scry_core::IconId::Bookmark,
            format_compact_count(post.bookmark_count),
            post.bookmarked.then_some(p.accent),
            "Bookmark",
            XMessage::ToggleBookmarkPost {
                tab_id,
                status_id: post.status_id,
            },
        ),
    ];
    if post_has_playable_video_or_gif(post) {
        let play_icon = if is_downloading_player {
            scry_core::IconId::Spinner
        } else {
            scry_core::IconId::Play
        };
        items.push(scry_iced::icons::ghost_icon_button(
            play_icon,
            icon_px,
            p,
            Some(p.accent),
            "Open in External Player",
            ViewEvent::Core(XMessage::OpenPostInPlayer {
                tab_id,
                status_id: post.status_id,
            }),
        ));
    }
    if !post.media.is_empty() {
        items.push(scry_iced::icons::ghost_icon_button(
            scry_core::IconId::Download,
            icon_px,
            p,
            None,
            "Save Media As…",
            ViewEvent::Core(XMessage::SavePostMedia {
                tab_id,
                status_id: post.status_id,
                attachment_idx: active_media_tile,
                save_as: true,
            }),
        ));
    }
    if !is_private {
        items.push(scry_iced::icons::ghost_icon_button(
            scry_core::IconId::BoxArchive,
            icon_px,
            p,
            is_post_pinned.then_some(p.accent_green),
            if is_post_pinned {
                "Archived (click to unarchive)"
            } else {
                "Archive Post"
            },
            ViewEvent::Core(XMessage::TogglePinPost {
                tab_id,
                status_id: post.status_id,
            }),
        ));
    }
    items.push(scry_iced::icons::ghost_icon_button(
        scry_core::IconId::ArrowUpRightFromSquare,
        icon_px,
        p,
        None,
        "Open on X",
        ViewEvent::Core(XMessage::OpenPostInBrowser {
            tab_id,
            status_id: post.status_id,
        }),
    ));
    if !for_screenshot && post.status_id > 0 {
        items.push(scry_iced::icons::ghost_icon_button(
            scry_core::IconId::QuoteRight,
            icon_px,
            p,
            None,
            "View Quotes",
            ViewEvent::Core(XMessage::ViewPostQuotes {
                tab_id,
                status_id: post.status_id,
            }),
        ));
    }
    if !for_screenshot
        && let Some(clean_handle) = crate::core::normalize_x_handle(&post.author.handle)
    {
        let tip = if is_author_filtered {
            format!("Remove local filter for @{clean_handle}")
        } else {
            format!("Filter @{clean_handle} (local)")
        };
        items.push(scry_iced::icons::ghost_icon_button(
            scry_core::IconId::EyeSlash,
            icon_px,
            p,
            is_author_filtered.then_some(p.accent_orange),
            tip,
            ViewEvent::Core(XMessage::ToggleFilterAuthor {
                tab_id,
                handle: clean_handle.to_string(),
            }),
        ));
    }
    if is_own {
        items.push(scry_iced::icons::ghost_icon_button(
            scry_core::IconId::Trash,
            icon_px,
            p,
            Some(p.danger),
            "Delete Post",
            ViewEvent::Core(XMessage::PromptDeletePost {
                tab_id,
                status_id: post.status_id,
            }),
        ));
    }
    if let Some(views) = post.view_count {
        items.push(scry_iced::icons::icon_label(
            scry_core::IconId::ChartColumn,
            icon_px,
            p.text_muted,
            format_compact_count(views),
            count_pt,
            p.text_muted,
        ));
    }
    row(items)
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap()
        .boxed()
}

pub fn render_iced_inline_confirmations<'a>(
    tab_id: TabId,
    post: &XPost,
    tab: &XTabSession,
    scale: f32,
    p: &AppPalette,
) -> Option<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> {
    let p_copy = *p;
    if tab.pending_repost_confirm == Some(post.status_id) {
        let (rt_icon, rt_lbl) = if post.reposted {
            (scry_core::IconId::Reply, "Undo Repost")
        } else {
            (scry_core::IconId::Retweet, "Confirm Repost")
        };
        let chip_sz = (11.5 * scale).round();
        let bar = row![
            text("Repost or Quote?")
                .size((12.0 * scale).round())
                .color(p.text_primary)
                .boxed(),
            compact_action_chip_content(
                scry_iced::icons::icon_label(
                    rt_icon,
                    chip_sz,
                    p.accent_green,
                    rt_lbl,
                    chip_sz,
                    p.accent_green,
                ),
                Some(p.accent_green),
                p,
                XMessage::ConfirmRepost {
                    tab_id,
                    status_id: post.status_id,
                },
            ),
            compact_action_chip_content(
                scry_iced::icons::icon_label(
                    scry_core::IconId::Pen,
                    chip_sz,
                    p.accent,
                    "Quote Post",
                    chip_sz,
                    p.accent,
                ),
                Some(p.accent),
                p,
                XMessage::OpenComposerQuote {
                    tab_id: Some(tab_id),
                    status_id: post.status_id,
                    author_handle: post.author.handle.clone(),
                },
            ),
            compact_action_chip(
                "Cancel".to_string(),
                None,
                scale,
                p,
                XMessage::CancelRepostPrompt { tab_id },
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap();
        return Some(
            container(bar)
                .padding([5, 8])
                .width(Length::Fill)
                .style(move |_t| iced::widget::container::Style {
                    background: Some(p_copy.bg_surface.into()),
                    border: iced::Border {
                        color: p_copy.accent_green,
                        width: 1.0,
                        radius: 5.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
        );
    }

    if tab.pending_delete_confirm == Some(post.status_id) {
        let chip_sz = (11.5 * scale).round();
        let bar = row![
            text("Delete your post permanently?")
                .size((12.0 * scale).round())
                .color(p.danger)
                .boxed(),
            compact_action_chip_content(
                scry_iced::icons::icon_label(
                    scry_core::IconId::Trash,
                    chip_sz,
                    p.danger,
                    "Confirm Delete",
                    chip_sz,
                    p.danger,
                ),
                Some(p.danger),
                p,
                XMessage::ConfirmDeletePost {
                    tab_id,
                    status_id: post.status_id,
                },
            ),
            compact_action_chip(
                "Cancel".to_string(),
                None,
                scale,
                p,
                XMessage::CancelDeletePrompt { tab_id },
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap();
        return Some(
            container(bar)
                .padding([5, 8])
                .width(Length::Fill)
                .style(move |_t| iced::widget::container::Style {
                    background: Some(p_copy.bg_surface.into()),
                    border: iced::Border {
                        color: p_copy.danger,
                        width: 1.0,
                        radius: 5.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
        );
    }

    None
}
