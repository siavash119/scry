use scry_core::TabId;
use scry_egui::{
    AppPalette, AuthRecoveryBanner, EguiPanelMeta, PluginSnapshot,
    focus_and_select_all_text_edit, note_inner_response_consumption,
};
use scry_plugin_sdk::{FocusTarget, MediaStore, PluginInputRole};
use egui::{CornerRadius, Frame, Id, Margin, RichText, Stroke, TextEdit};

use crate::core::card_spec::{format_compact_count, post_has_playable_video_or_gif};
use crate::core::{X_COMPOSER_PANEL_KEY, XCore, XMessage, XTabSession};
use crate::model::draft::{XDraftTarget, format_byte_size};
use crate::model::post::{XMediaKind, XPost};
use crate::model::route::XRoute;

pub const X_EGUI_COMPOSER_BODY_ID: &str = "x_egui_composer_body_input";

pub fn is_egui_panel_private(
    target_tab: Option<TabId>,
    snap: PluginSnapshot<'_, XRoute, XTabSession, MediaStore>,
) -> bool {
    crate::core::view_models::is_x_panel_private(target_tab, &snap)
}

pub fn apply_egui_composer_focus(target: &FocusTarget, ctx: &egui::Context) {
    if let FocusTarget::PluginInput {
        role: PluginInputRole::ComposerBody,
        select_all,
    } = target
    {
        let id = Id::unique(X_EGUI_COMPOSER_BODY_ID);
        if *select_all {
            focus_and_select_all_text_edit(ctx, id, usize::MAX);
        } else {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }
}

pub fn composer_panel_meta(
    core: &XCore,
    panel_key: &str,
    target_tab: Option<TabId>,
    snap: PluginSnapshot<'_, XRoute, XTabSession, MediaStore>,
) -> Option<EguiPanelMeta> {
    if panel_key != X_COMPOSER_PANEL_KEY {
        return None;
    }
    let is_priv = is_egui_panel_private(target_tab, snap);
    let spec = crate::core::view_models::build_x_composer_view_spec(core, is_priv);
    Some(
        EguiPanelMeta::new(spec.panel_title)
            .with_badge(spec.chip_label)
            .with_min_size(spec.min_size.0, spec.min_size.1),
    )
}

pub fn ui_composer_panel(
    ui: &mut egui::Ui,
    core: &XCore,
    panel_key: &str,
    target_tab: Option<TabId>,
    snap: PluginSnapshot<'_, XRoute, XTabSession, MediaStore>,
    palette: &AppPalette,
    emit: &mut dyn FnMut(XMessage),
) -> Option<EguiPanelMeta> {
    let meta = composer_panel_meta(core, panel_key, target_tab, snap)?;
    let p = *palette;
    let is_priv = is_egui_panel_private(target_tab, snap);
    let active_tab = target_tab.or(snap.active_tab);
    let lane = core.composer_lane(is_priv);
    let draft = &lane.draft;
    let spec = crate::core::view_models::build_x_composer_view_spec(core, is_priv);
    let chip_label = spec.chip_label;

    // 1. Target chip + Long-Form toggle
    let target_bg = scry_egui::nested_card_surface(&p, false);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        Frame::NONE
            .fill(target_bg)
            .stroke(Stroke::new(1.0, p.accent))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(8, 3))
            .show(ui, |ui| {
                scry_egui::icons::egui_icon_label(
                    ui,
                    scry_core::IconId::Pen,
                    12.0,
                    p.accent,
                    &chip_label,
                    12.0,
                    p.text_primary,
                );
            });
        if let Some(priv_badge) = spec.private_badge {
            let small_pt = scry_egui::ui_chrome_font_sizes(ui).small;
            Frame::NONE
                .fill(target_bg)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(priv_badge)
                            .size(small_pt)
                            .color(p.text_secondary),
                    );
                });
        }
        if spec.can_reset_target
            && scry_egui::icons::egui_toolbar_icon_label_button(
                ui,
                scry_core::IconId::RotateRight,
                "New Post",
                &p,
            )
            .clicked()
        {
            emit(XMessage::ResetComposerTargetToNew {
                is_private: is_priv,
            });
        }
        if scry_egui::ui_toolbar_toggle_button(ui, "Long-Form (>280)", draft.long_form, &p)
            .clicked()
        {
            emit(XMessage::ComposerToggleLongForm {
                is_private: is_priv,
                enabled: !draft.long_form,
            });
        }
    });

    // 2. Inline AuthRecoveryBanner or validation error
    if let Some(ref rec) = lane.auth_recovery {
        let active_src = core.cookie_store.shared().cookie_import_source();
        let src_opts = core.cookie_store.shared().available_import_sources();
        let resp = AuthRecoveryBanner::new(rec, &p)
            .id_salt("x_egui_composer_recovery")
            .import_source(&active_src, &src_opts)
            .show(ui);
        if let Some(action) = resp.action {
            emit(XMessage::AuthRecovery {
                tab_id: None,
                is_private: is_priv,
                action,
            });
        }
    } else if let Some(ref err_msg) = lane.status_error {
        let ctrl_pt = scry_egui::ui_chrome_font_sizes(ui).control;
        Frame::NONE
            .fill(p.bg_input)
            .stroke(Stroke::new(1.0, p.danger))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.label(RichText::new(err_msg).size(ctrl_pt).color(p.danger));
            });
    }

    // 3. Multi-line body TextEdit
    let mut text_buf = draft.text.clone();
    ui.add(
        TextEdit::multiline(&mut text_buf)
            .id(Id::unique(X_EGUI_COMPOSER_BODY_ID))
            .hint_text("Write an X post, reply, or quote…")
            .desired_rows(5)
            .desired_width(ui.available_width().max(140.0)),
    );
    if text_buf != draft.text {
        emit(XMessage::ComposerTextChanged {
            is_private: is_priv,
            text: text_buf,
        });
    }

    // 4. Weighted counter + media attachment buttons
    let metrics = draft.weighted_metrics();
    let limit = draft.char_limit();
    let over_limit = metrics.weighted_len > limit;
    let counter_str = if metrics.url_count > 0 {
        format!(
            "{} / {} ({} URL × 23)",
            metrics.weighted_len, limit, metrics.url_count
        )
    } else {
        format!("{} / {}", metrics.weighted_len, limit)
    };
    let counter_fg = if over_limit {
        p.danger
    } else {
        p.text_secondary
    };

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if scry_egui::ui_toolbar_button(ui, "Attach Media", &p).clicked() {
            emit(XMessage::RequestDraftFilePicker {
                is_private: is_priv,
            });
        }
        if scry_egui::ui_toolbar_button(ui, "Paste Media", &p).clicked() {
            emit(XMessage::PasteDraftFromClipboard {
                is_private: is_priv,
            });
        }
        let ctrl_pt = scry_egui::ui_chrome_font_sizes(ui).control;
        ui.label(RichText::new(counter_str).size(ctrl_pt).color(counter_fg));
    });

    // 5. Attachment strip + editable alt-text
    for (idx, att) in draft.attachments.iter().enumerate() {
        let kind_badge = match att.kind {
            XMediaKind::Image => "IMG",
            XMediaKind::Gif => "GIF",
            XMediaKind::Video => "VID",
        };
        Frame::NONE
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                let small_pt = scry_egui::ui_chrome_font_sizes(ui).small;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{kind_badge} {} ({})",
                            att.display_name(),
                            format_byte_size(att.size_bytes)
                        ))
                        .size(small_pt)
                        .color(p.text_primary),
                    );
                    if scry_egui::icons::egui_toolbar_icon_label_button(
                        ui,
                        scry_core::IconId::Xmark,
                        "Remove",
                        &p,
                    )
                    .clicked()
                    {
                        emit(XMessage::RemoveDraftAttachment {
                            is_private: is_priv,
                            index: idx,
                        });
                    }
                });
                let mut alt_val = att.alt_text.clone();
                ui.add(
                    TextEdit::singleline(&mut alt_val)
                        .id(Id::unique(("x_egui_att_alt", is_priv, idx)))
                        .hint_text("Alt text (optional)")
                        .desired_width(ui.available_width().max(100.0)),
                );
                if alt_val != att.alt_text {
                    emit(XMessage::SetDraftAttachmentAltText {
                        is_private: is_priv,
                        index: idx,
                        alt_text: alt_val,
                    });
                }
            });
    }

    // 6. Submit & Clear buttons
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

    ui.horizontal_wrapped(|ui| {
        let ctrl_pt = scry_egui::ui_chrome_font_sizes(ui).control;
        let submit_pt = (ctrl_pt + 0.5).clamp(8.0, 36.0);
        ui.spacing_mut().item_spacing.x = 8.0;
        let is_disabled = over_limit || draft.is_empty();
        let clicked = if lane.submitting {
            let style = if is_disabled {
                let border = if over_limit { p.danger } else { p.border_subtle };
                scry_egui::icons::IconButtonStyle {
                    fill: p.bg_input,
                    hover_fill: p.bg_input,
                    stroke: Stroke::new(1.0, border),
                    hover_stroke: Stroke::new(1.0, border),
                    fg: p.text_muted,
                    hover_fg: p.text_muted,
                    pad: egui::vec2(14.0, 6.0),
                    corner_radius: 5,
                }
            } else {
                let idle_fg = scry_egui::theme::contrast_text_on_color(&p, p.accent);
                let hover_fg = scry_egui::theme::contrast_text_on_color(&p, p.accent_hover);
                scry_egui::icons::IconButtonStyle {
                    fill: p.accent,
                    hover_fill: p.accent_hover,
                    stroke: Stroke::NONE,
                    hover_stroke: Stroke::NONE,
                    fg: idle_fg,
                    hover_fg,
                    pad: egui::vec2(14.0, 6.0),
                    corner_radius: 5,
                }
            };
            scry_egui::icons::egui_compact_icon_label_pill(
                ui,
                scry_core::IconId::Spinner,
                submit_lbl,
                submit_pt,
                &style,
            )
            .clicked()
        } else if is_disabled {
            let border = if over_limit { p.danger } else { p.border_subtle };
            let btn =
                egui::Button::new(RichText::new(submit_lbl).size(submit_pt).color(p.text_muted))
                    .wrap_mode(egui::TextWrapMode::Extend)
                    .fill(p.bg_input)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(5));
            ui.add(btn).clicked()
        } else {
            scry_egui::ui_primary_button(ui, submit_lbl, submit_pt, 5, &p).clicked()
        };
        if clicked {
            emit(XMessage::SubmitComposerDraft {
                is_private: is_priv,
                active_tab,
            });
        }
        if scry_egui::ui_toolbar_button(ui, "Clear", &p).clicked() {
            emit(XMessage::ClearComposerDraft {
                is_private: is_priv,
            });
        }
    });

    Some(meta)
}

fn egui_compact_icon_action_chip(
    ui: &mut egui::Ui,
    icon_id: scry_core::IconId,
    label: &str,
    accent: egui::Color32,
    scale: f32,
    p: &AppPalette,
) -> egui::Response {
    let style = scry_egui::icons::IconButtonStyle {
        fill: p.bg_input,
        hover_fill: p.bg_card_hover,
        stroke: Stroke::new(1.0, accent),
        hover_stroke: Stroke::new(1.0, accent),
        fg: accent,
        hover_fg: accent,
        pad: egui::vec2(7.0, 2.0),
        corner_radius: 4,
    };
    scry_egui::icons::egui_compact_icon_label_pill(
        ui,
        icon_id,
        label,
        (11.5 * scale).round(),
        &style,
    )
}

fn egui_compact_action_chip(
    ui: &mut egui::Ui,
    label: &str,
    active_color: Option<egui::Color32>,
    min_width: Option<f32>,
    scale: f32,
    p: &AppPalette,
) -> egui::Response {
    let fg = active_color.unwrap_or(p.text_secondary);
    let idle_border = active_color.unwrap_or(p.border_subtle);
    let hover_border = active_color.unwrap_or(p.border_color);
    let prev_widgets = ui.visuals().widgets.clone();
    let prev_pad = ui.spacing().button_padding;
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = p.bg_input;
        w.inactive.bg_fill = p.bg_input;
        w.inactive.bg_stroke = Stroke::new(1.0, idle_border);
        w.inactive.fg_stroke.color = fg;
        w.hovered.weak_bg_fill = p.bg_card_hover;
        w.hovered.bg_fill = p.bg_card_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, hover_border);
        w.hovered.fg_stroke.color = fg;
        w.hovered.expansion = 0.0;
        w.active.weak_bg_fill = p.bg_card_hover;
        w.active.bg_fill = p.bg_card_hover;
        w.active.bg_stroke = Stroke::new(1.0, hover_border);
        w.active.fg_stroke.color = fg;
        w.active.expansion = 0.0;
    }
    ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
    let mut btn = egui::Button::new(RichText::new(label).size((11.5 * scale).round()))
        .corner_radius(CornerRadius::same(4));
    if let Some(mw) = min_width {
        btn = btn.min_size(egui::vec2(mw, 0.0));
    }
    let resp = ui.add(btn);
    ui.visuals_mut().widgets = prev_widgets;
    ui.spacing_mut().button_padding = prev_pad;
    resp
}

#[allow(clippy::too_many_arguments)]
pub fn render_egui_post_footer(
    ui: &mut egui::Ui,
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
    out_msgs: &mut Vec<XMessage>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let icon_px = (11.5 * scale).round();
        let count_pt = (11.5 * scale).round();

        let metric_btn = |ui: &mut egui::Ui,
                          id: scry_core::IconId,
                          count: String,
                          active_color: Option<egui::Color32>,
                          tip: &str| {
            let fg = active_color.unwrap_or(p.text_secondary);
            let border = active_color.unwrap_or(p.border_subtle);
            let style = scry_egui::icons::IconButtonStyle {
                fill: p.bg_input,
                hover_fill: p.bg_card_hover,
                stroke: egui::Stroke::new(1.0, border),
                hover_stroke: egui::Stroke::new(1.0, active_color.unwrap_or(p.border_color)),
                fg,
                hover_fg: active_color.unwrap_or(p.text_primary),
                pad: egui::vec2(8.0, 4.0),
                corner_radius: 4,
            };
            scry_egui::icons::egui_toolbar_icon_label_button_sized(
                ui,
                id,
                &count,
                0.0,
                count_pt,
                true,
                &style,
            )
            .on_hover_text(tip)
        };

        let reply_btn = metric_btn(
            ui,
            scry_core::IconId::Comment,
            format_compact_count(post.reply_count),
            None,
            "Reply",
        );
        note_inner_response_consumption(ui.ctx(), &reply_btn);
        if reply_btn.clicked() {
            out_msgs.push(XMessage::OpenComposerReply {
                tab_id: Some(tab_id),
                status_id: post.status_id,
                author_handle: post.author.handle.clone(),
            });
        }

        let rt_btn = metric_btn(
            ui,
            scry_core::IconId::Retweet,
            format_compact_count(post.repost_count),
            post.reposted.then_some(p.accent_green),
            "Repost / Quote",
        );
        note_inner_response_consumption(ui.ctx(), &rt_btn);
        if rt_btn.clicked() {
            out_msgs.push(XMessage::PromptRepostChoice {
                tab_id,
                status_id: post.status_id,
            });
        }

        let like_btn = metric_btn(
            ui,
            scry_core::IconId::Heart,
            format_compact_count(post.like_count),
            post.liked.then_some(p.danger),
            "Like",
        );
        note_inner_response_consumption(ui.ctx(), &like_btn);
        if like_btn.clicked() {
            out_msgs.push(XMessage::ToggleLikePost {
                tab_id,
                status_id: post.status_id,
            });
        }

        let bm_btn = metric_btn(
            ui,
            scry_core::IconId::Bookmark,
            format_compact_count(post.bookmark_count),
            post.bookmarked.then_some(p.accent),
            "Bookmark",
        );
        note_inner_response_consumption(ui.ctx(), &bm_btn);
        if bm_btn.clicked() {
            out_msgs.push(XMessage::ToggleBookmarkPost {
                tab_id,
                status_id: post.status_id,
            });
        }

        if post_has_playable_video_or_gif(post) {
            let play_icon = if is_downloading_player {
                scry_core::IconId::Spinner
            } else {
                scry_core::IconId::Play
            };
            let play_btn = scry_egui::icons::egui_ghost_icon_button(
                ui,
                play_icon,
                icon_px,
                p,
                Some(p.accent),
                "Open in External Player",
            );
            note_inner_response_consumption(ui.ctx(), &play_btn);
            if play_btn.clicked() {
                out_msgs.push(XMessage::OpenPostInPlayer {
                    tab_id,
                    status_id: post.status_id,
                });
            }
        }

        if !post.media.is_empty() {
            let save_btn = scry_egui::icons::egui_ghost_icon_button(
                ui,
                scry_core::IconId::Download,
                icon_px,
                p,
                None,
                "Save Media As…",
            );
            note_inner_response_consumption(ui.ctx(), &save_btn);
            if save_btn.clicked() {
                out_msgs.push(XMessage::SavePostMedia {
                    tab_id,
                    status_id: post.status_id,
                    attachment_idx: active_media_tile,
                    save_as: true,
                });
            }
        }

        if !is_private {
            let pin_btn = scry_egui::icons::egui_ghost_icon_button(
                ui,
                scry_core::IconId::BoxArchive,
                icon_px,
                p,
                is_post_pinned.then_some(p.accent_green),
                if is_post_pinned {
                    "Archived (click to unarchive)"
                } else {
                    "Archive Post"
                },
            );
            note_inner_response_consumption(ui.ctx(), &pin_btn);
            if pin_btn.clicked() {
                out_msgs.push(XMessage::TogglePinPost {
                    tab_id,
                    status_id: post.status_id,
                });
            }
        }

        let web_btn = scry_egui::icons::egui_ghost_icon_button(
            ui,
            scry_core::IconId::ArrowUpRightFromSquare,
            icon_px,
            p,
            None,
            "Open on X",
        );
        note_inner_response_consumption(ui.ctx(), &web_btn);
        if web_btn.clicked() {
            out_msgs.push(XMessage::OpenPostInBrowser {
                tab_id,
                status_id: post.status_id,
            });
        }

        if !for_screenshot && post.status_id > 0 {
            let quotes_btn = scry_egui::icons::egui_ghost_icon_button(
                ui,
                scry_core::IconId::QuoteRight,
                icon_px,
                p,
                None,
                "View Quotes",
            );
            note_inner_response_consumption(ui.ctx(), &quotes_btn);
            if quotes_btn.clicked() {
                out_msgs.push(XMessage::ViewPostQuotes {
                    tab_id,
                    status_id: post.status_id,
                });
            }
        }

        if !for_screenshot
            && let Some(clean_handle) = crate::core::normalize_x_handle(&post.author.handle)
        {
            let tip = if is_author_filtered {
                format!("Remove local filter for @{clean_handle}")
            } else {
                format!("Filter @{clean_handle} (local)")
            };
            let filter_btn = scry_egui::icons::egui_ghost_icon_button(
                ui,
                scry_core::IconId::EyeSlash,
                icon_px,
                p,
                is_author_filtered.then_some(p.accent_orange),
                &tip,
            );
            note_inner_response_consumption(ui.ctx(), &filter_btn);
            if filter_btn.clicked() {
                out_msgs.push(XMessage::ToggleFilterAuthor {
                    tab_id,
                    handle: clean_handle.to_string(),
                });
            }
        }

        if is_own {
            let del_btn = scry_egui::icons::egui_ghost_icon_button(
                ui,
                scry_core::IconId::Trash,
                icon_px,
                p,
                Some(p.danger),
                "Delete Post",
            );
            note_inner_response_consumption(ui.ctx(), &del_btn);
            if del_btn.clicked() {
                out_msgs.push(XMessage::PromptDeletePost {
                    tab_id,
                    status_id: post.status_id,
                });
            }
        }

        if let Some(views) = post.view_count {
            scry_egui::icons::egui_icon_label(
                ui,
                scry_core::IconId::ChartColumn,
                icon_px,
                p.text_muted,
                &format_compact_count(views),
                count_pt,
                p.text_muted,
            );
        }
    });
}

pub fn render_egui_inline_confirmations(
    ui: &mut egui::Ui,
    tab_id: TabId,
    post: &XPost,
    tab: &XTabSession,
    scale: f32,
    p: &AppPalette,
    out_msgs: &mut Vec<XMessage>,
) {
    if tab.pending_repost_confirm == Some(post.status_id) {
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.accent_green))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new("Repost or Quote?")
                            .size((12.0 * scale).round())
                            .color(p.text_primary),
                    );
                    let (rt_icon, rt_lbl) = if post.reposted {
                        (scry_core::IconId::Reply, "Undo Repost")
                    } else {
                        (scry_core::IconId::Retweet, "Confirm Repost")
                    };
                    let b1 = egui_compact_icon_action_chip(
                        ui,
                        rt_icon,
                        rt_lbl,
                        p.accent_green,
                        scale,
                        p,
                    );
                    note_inner_response_consumption(ui.ctx(), &b1);
                    if b1.clicked() {
                        out_msgs.push(XMessage::ConfirmRepost {
                            tab_id,
                            status_id: post.status_id,
                        });
                    }
                    let b2 = egui_compact_icon_action_chip(
                        ui,
                        scry_core::IconId::Pen,
                        "Quote Post",
                        p.accent,
                        scale,
                        p,
                    );
                    note_inner_response_consumption(ui.ctx(), &b2);
                    if b2.clicked() {
                        out_msgs.push(XMessage::OpenComposerQuote {
                            tab_id: Some(tab_id),
                            status_id: post.status_id,
                            author_handle: post.author.handle.clone(),
                        });
                    }
                    let b3 = egui_compact_action_chip(ui, "Cancel", None, None, scale, p);
                    note_inner_response_consumption(ui.ctx(), &b3);
                    if b3.clicked() {
                        out_msgs.push(XMessage::CancelRepostPrompt { tab_id });
                    }
                });
            });
    } else if tab.pending_delete_confirm == Some(post.status_id) {
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.danger))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new("Delete your post permanently?")
                            .size((12.0 * scale).round())
                            .color(p.danger),
                    );
                    let b1 = egui_compact_icon_action_chip(
                        ui,
                        scry_core::IconId::Trash,
                        "Confirm Delete",
                        p.danger,
                        scale,
                        p,
                    );
                    note_inner_response_consumption(ui.ctx(), &b1);
                    if b1.clicked() {
                        out_msgs.push(XMessage::ConfirmDeletePost {
                            tab_id,
                            status_id: post.status_id,
                        });
                    }
                    let b2 = egui_compact_action_chip(ui, "Cancel", None, None, scale, p);
                    note_inner_response_consumption(ui.ctx(), &b2);
                    if b2.clicked() {
                        out_msgs.push(XMessage::CancelDeletePrompt { tab_id });
                    }
                });
            });
    }
}
