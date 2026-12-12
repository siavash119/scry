use scry_core::TabId;
use scry_egui::{
    AppPalette, AuthRecoveryBanner, EguiPanelMeta, PluginSnapshot,
    focus_and_select_all_text_edit, note_inner_response_consumption,
};
use scry_runtime::{FocusTarget, MediaStore, PluginInputRole};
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
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        Frame::NONE
            .fill(p.bg_input)
            .stroke(Stroke::new(1.0, p.accent))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("🎯 {chip_label}"))
                        .size(12.0)
                        .color(p.text_primary),
                );
            });
        if let Some(priv_badge) = spec.private_badge {
            Frame::NONE
                .fill(p.bg_input)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(priv_badge)
                            .size(11.0)
                            .color(p.text_secondary),
                    );
                });
        }
        if spec.can_reset_target && ui.small_button("↺ New Post").clicked() {
            emit(XMessage::ResetComposerTargetToNew {
                is_private: is_priv,
            });
        }
        if ui
            .selectable_label(draft.long_form, "Long-Form (>280)")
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
        Frame::NONE
            .fill(p.bg_input)
            .stroke(Stroke::new(1.0, p.danger))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.label(RichText::new(err_msg).size(12.0).color(p.danger));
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
        if ui.button("Attach Media").clicked() {
            emit(XMessage::RequestDraftFilePicker {
                is_private: is_priv,
            });
        }
        if ui.button("Paste Media").clicked() {
            emit(XMessage::PasteDraftFromClipboard {
                is_private: is_priv,
            });
        }
        ui.label(RichText::new(counter_str).size(12.0).color(counter_fg));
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
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{kind_badge} {} ({})",
                            att.display_name(),
                            format_byte_size(att.size_bytes)
                        ))
                        .size(11.5)
                        .color(p.text_primary),
                    );
                    if ui.small_button("✕ Remove").clicked() {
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
        "⏳ Publishing…"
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
        ui.spacing_mut().item_spacing.x = 8.0;
        let is_disabled = over_limit || draft.is_empty();
        let clicked = if is_disabled {
            let border = if over_limit { p.danger } else { p.border_subtle };
            let btn = egui::Button::new(RichText::new(submit_lbl).size(12.5).color(p.text_muted))
                .wrap_mode(egui::TextWrapMode::Extend)
                .fill(p.bg_input)
                .stroke(Stroke::new(1.0, border))
                .corner_radius(CornerRadius::same(5));
            ui.add(btn).clicked()
        } else {
            scry_egui::ui_primary_button(ui, submit_lbl, 12.5, 5, &p).clicked()
        };
        if clicked {
            emit(XMessage::SubmitComposerDraft {
                is_private: is_priv,
                active_tab,
            });
        }
        if ui.button("Clear").clicked() {
            emit(XMessage::ClearComposerDraft {
                is_private: is_priv,
            });
        }
    });

    Some(meta)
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
    is_downloading_player: bool,
    scale: f32,
    p: &AppPalette,
    out_msgs: &mut Vec<XMessage>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;

        let reply_btn = ui.small_button(
            RichText::new(format!("💬 {}", format_compact_count(post.reply_count)))
                .size((11.5 * scale).round())
                .color(p.text_secondary),
        );
        note_inner_response_consumption(ui.ctx(), &reply_btn);
        if reply_btn.clicked() {
            out_msgs.push(XMessage::OpenComposerReply {
                tab_id: Some(tab_id),
                status_id: post.status_id,
                author_handle: post.author.handle.clone(),
            });
        }

        let rt_fg = if post.reposted {
            p.accent_green
        } else {
            p.text_secondary
        };
        let rt_btn = ui.small_button(
            RichText::new(format!("🔁 {}", format_compact_count(post.repost_count)))
                .size((11.5 * scale).round())
                .color(rt_fg),
        );
        note_inner_response_consumption(ui.ctx(), &rt_btn);
        if rt_btn.clicked() {
            out_msgs.push(XMessage::PromptRepostChoice {
                tab_id,
                status_id: post.status_id,
            });
        }

        let like_fg = if post.liked {
            p.danger
        } else {
            p.text_secondary
        };
        let like_btn = ui.small_button(
            RichText::new(format!("♥ {}", format_compact_count(post.like_count)))
                .size((11.5 * scale).round())
                .color(like_fg),
        );
        note_inner_response_consumption(ui.ctx(), &like_btn);
        if like_btn.clicked() {
            out_msgs.push(XMessage::ToggleLikePost {
                tab_id,
                status_id: post.status_id,
            });
        }

        let bm_fg = if post.bookmarked {
            p.accent
        } else {
            p.text_secondary
        };
        let bm_btn = ui.small_button(
            RichText::new(format!("🔖 {}", format_compact_count(post.bookmark_count)))
                .size((11.5 * scale).round())
                .color(bm_fg),
        );
        note_inner_response_consumption(ui.ctx(), &bm_btn);
        if bm_btn.clicked() {
            out_msgs.push(XMessage::ToggleBookmarkPost {
                tab_id,
                status_id: post.status_id,
            });
        }

        if post_has_playable_video_or_gif(post) {
            let play_lbl = if is_downloading_player {
                "⏳ Play"
            } else {
                "▶ Play"
            };
            let play_btn = ui.small_button(
                RichText::new(play_lbl)
                    .size((11.5 * scale).round())
                    .color(p.accent),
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
            let save_btn = ui
                .small_button(
                    RichText::new("💾")
                        .size((11.5 * scale).round())
                        .color(p.text_secondary),
                )
                .on_hover_text("Save Media As…");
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
            let (pin_lbl, pin_fg) = if is_post_pinned {
                ("💾 Archived", p.accent_green)
            } else {
                ("💾 Archive", p.text_secondary)
            };
            let pin_btn = ui.add(
                egui::Button::new(
                    RichText::new(pin_lbl)
                        .size((11.5 * scale).round())
                        .color(pin_fg),
                )
                .small()
                .min_size(egui::vec2((86.0 * scale).round(), 0.0)),
            );
            note_inner_response_consumption(ui.ctx(), &pin_btn);
            if pin_btn.clicked() {
                out_msgs.push(XMessage::TogglePinPost {
                    tab_id,
                    status_id: post.status_id,
                });
            }
        }

        let web_btn = ui.small_button(
            RichText::new("↗ Web")
                .size((11.5 * scale).round())
                .color(p.text_secondary),
        );
        note_inner_response_consumption(ui.ctx(), &web_btn);
        if web_btn.clicked() {
            out_msgs.push(XMessage::OpenPostInBrowser {
                tab_id,
                status_id: post.status_id,
            });
        }

        if is_own {
            let del_btn = ui.small_button(
                RichText::new("🗑 Delete")
                    .size((11.5 * scale).round())
                    .color(p.danger),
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
            ui.label(
                RichText::new(format!("👁 {}", format_compact_count(views)))
                    .size((11.5 * scale).round())
                    .color(p.text_muted),
            );
        }
    });
}

pub fn render_egui_inline_confirmations(
    ui: &mut egui::Ui,
    tab_id: TabId,
    post: &XPost,
    tab: &XTabSession,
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
                            .size(12.0)
                            .color(p.text_primary),
                    );
                    let rt_lbl = if post.reposted {
                        "↩ Undo Repost"
                    } else {
                        "🔁 Confirm Repost"
                    };
                    let b1 = ui.small_button(RichText::new(rt_lbl).color(p.accent_green));
                    note_inner_response_consumption(ui.ctx(), &b1);
                    if b1.clicked() {
                        out_msgs.push(XMessage::ConfirmRepost {
                            tab_id,
                            status_id: post.status_id,
                        });
                    }
                    let b2 = ui.small_button(RichText::new("✍ Quote Post").color(p.accent));
                    note_inner_response_consumption(ui.ctx(), &b2);
                    if b2.clicked() {
                        out_msgs.push(XMessage::OpenComposerQuote {
                            tab_id: Some(tab_id),
                            status_id: post.status_id,
                            author_handle: post.author.handle.clone(),
                        });
                    }
                    let b3 = ui.small_button("Cancel");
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
                            .size(12.0)
                            .color(p.danger),
                    );
                    let b1 =
                        ui.small_button(RichText::new("🗑 Confirm Delete").color(p.danger));
                    note_inner_response_consumption(ui.ctx(), &b1);
                    if b1.clicked() {
                        out_msgs.push(XMessage::ConfirmDeletePost {
                            tab_id,
                            status_id: post.status_id,
                        });
                    }
                    let b2 = ui.small_button("Cancel");
                    note_inner_response_consumption(ui.ctx(), &b2);
                    if b2.clicked() {
                        out_msgs.push(XMessage::CancelDeletePrompt { tab_id });
                    }
                });
            });
    }
}
