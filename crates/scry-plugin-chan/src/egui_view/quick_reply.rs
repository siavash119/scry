//! Quick Reply `DockablePanel` composer, multi-layer CAPTCHA solver, and inline post-deletion
//! confirmation bar (`egui` implementation owned by Ticket `04`).

use std::hash::{Hash, Hasher};

use scry_core::TabId;
use scry_egui::{
    AppPalette, EguiPanelMeta, PluginSnapshot, focus_and_select_all_text_edit,
    mark_card_pointer_consumed, trilinear_mipmap_texture_options,
};
use scry_plugin_sdk::{ClipboardPayload, MediaStore, PluginInputRole};
use egui::{
    Align, Color32, ColorImage, ComboBox, CornerRadius, CursorIcon, Frame, Id, Image, Layout,
    Margin, Pos2, Rect, RichText, ScrollArea, Sense, Slider, Stroke, StrokeKind, TextEdit,
    TextureHandle, Ui, Vec2,
};

use crate::core::message::QuickReplyMessage;
use crate::core::update::quick_reply::{QUICK_REPLY_MIN_HEIGHT, QUICK_REPLY_MIN_WIDTH};
use crate::core::{ChanCore, Message, TabSession};
use crate::egui_view::rich_comment::build_comment_layout_job_with_math;
use crate::egui_view::state::{
    CachedEguiCaptchaTaskTextures, CachedEguiCaptchaTextures, ChanEguiTabCache,
};
use crate::egui_view::{
    egui_plugin_input_id, ui_toolbar_button, ui_toolbar_disabled_button, ui_toolbar_toggle_button,
};
use crate::model::api::post::annotate_quote_references;
use crate::model::api::{CaptchaChallenge, ImageTextCaptcha};
use crate::model::draft::{
    CaptchaPrompt, CaptchaTtlUrgency, DeleteConfirmationState, PostDestination,
    QuickReplyAttachmentSpec, QuickReplyRecoveryAction, QuickReplyViewSpec,
    format_quick_reply_header_title,
};
use crate::model::tab::{ChanRoute, TabKind};

pub const QUICK_REPLY_COMMENT_MIN_HEIGHT: f32 = 110.0;

pub fn quick_reply_header_title(destination: Option<&PostDestination>, tab_kind: &TabKind) -> String {
    format_quick_reply_header_title(destination, None, None, tab_kind)
}

/// Computes window metadata for the Quick Reply `DockablePanel` when `panel_key == QUICK_REPLY_PANEL_KEY`.
pub(crate) fn quick_reply_panel_meta(
    core: &ChanCore,
    snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
    target_tab: Option<TabId>,
) -> Option<EguiPanelMeta> {
    let tid = target_tab?;
    let spec = core.project_quick_reply_view_spec(snap.tabs, snap.topology(), tid)?;
    Some(
        EguiPanelMeta::new(spec.header_title)
            .with_min_size(QUICK_REPLY_MIN_WIDTH, QUICK_REPLY_MIN_HEIGHT)
            .with_preferred_docked_height(spec.preferred_docked_height)
            .with_window_instance("post"),
    )
}

fn emit_qr(out: &mut Vec<Message>, tab_id: TabId, msg: QuickReplyMessage) {
    out.push(Message::QuickReplyForTab(tab_id, msg));
}

fn qr_role_id(role: PluginInputRole, tab_id: TabId, is_active_tab: bool) -> Id {
    if is_active_tab {
        egui_plugin_input_id(&role)
    } else {
        Id::unique(("chan_egui_qr_bg_role", tab_id, format!("{role:?}")))
    }
}

/// Renders the Quick Reply / New Thread composer inside a docked (`egui::Window`) or detached
/// (`AuxiliaryWindow` viewport) `DockablePanel`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_quick_reply_panel(
    ui: &mut Ui,
    tab_cache: &mut ChanEguiTabCache,
    core: &ChanCore,
    snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
    tid: TabId,
    is_detached: bool,
    palette: &AppPalette,
    out_messages: &mut Vec<Message>,
) -> Option<EguiPanelMeta> {
    let session = snap.tab(tid)?;
    if !session.draft().is_open {
        return None;
    }

    let spec = core.project_quick_reply_view_spec(snap.tabs, snap.topology(), tid)?;

    let p = *palette;
    let draft = session.draft();
    if !spec.attachments.iter().any(|a| a.is_clipboard_png) {
        tab_cache.qr_clipboard_preview_tex = None;
    }
    if draft.captcha_challenge.is_none() {
        tab_cache.qr_captcha_textures = None;
    }
    if draft.image_text_captcha.is_none() {
        tab_cache.qr_image_captcha_tex = None;
    }

    let (pasted_texts, ctrl_v_key) = ui.input(|i| {
        let mut texts = Vec::new();
        let mut ctrl_v = false;
        for ev in &i.events {
            match ev {
                egui::Event::Paste(s) => texts.push(s.clone()),
                egui::Event::Key {
                    key: egui::Key::V,
                    pressed: true,
                    modifiers,
                    ..
                } if (modifiers.ctrl || modifiers.command)
                    && !modifiers.alt
                    && !modifiers.shift =>
                {
                    ctrl_v = true;
                }
                _ => {}
            }
        }
        (texts, ctrl_v)
    });

    if !ui.ctx().text_edit_focused() && !pasted_texts.is_empty() {
        let non_empty: String = pasted_texts.iter().map(String::as_str).collect();
        if !non_empty.is_empty() {
            let mut next_draft = draft.clone();
            next_draft.insert_at_comment_cursor(&non_empty);
            emit_qr(
                out_messages,
                tid,
                QuickReplyMessage::CommentChanged(next_draft.comment),
            );
            if let Some((start_byte, end_byte)) = next_draft.comment_cursor {
                emit_qr(
                    out_messages,
                    tid,
                    QuickReplyMessage::CommentCursorChanged {
                        start_byte,
                        end_byte,
                    },
                );
            }
        } else {
            emit_qr(out_messages, tid, QuickReplyMessage::PasteOrAttachClipboard);
        }
    }
    let is_active_tab = snap
        .topology()
        .active_tab
        .is_none_or(|active| active == tid);

    let is_new_thread = spec.is_new_thread;
    let is_dead_target = spec.is_dead_target;
    let pref_h = spec.preferred_docked_height;
    if !is_detached && (tab_cache.qr_last_docked_pref_h - pref_h).abs() > 1.0 {
        tab_cache.qr_last_docked_pref_h = pref_h;
        ui.ctx().request_discard("quick_reply_docked_pref_height_changed");
    }
    let meta = EguiPanelMeta::new(spec.header_title.clone())
        .with_min_size(QUICK_REPLY_MIN_WIDTH, QUICK_REPLY_MIN_HEIGHT)
        .with_preferred_docked_height(pref_h)
        .with_window_instance("post");

    let panel_avail_h = ui.available_height().max(240.0);
    let panel_avail_w = ui.available_width().max(240.0);

    let mut render_form = |ui: &mut Ui| {
        let inner_w = ui.available_width().min(panel_avail_w).max(200.0);
        ui.set_max_width(inner_w);
        ui.vertical(|ui| {
                ui.set_max_width(inner_w);
                ui.spacing_mut().item_spacing.y = 6.0;
                let top_start_y = ui.cursor().min.y;

                // Row 1: PostDestination ComboBox + Keep Open toggle (wraps cleanly when narrow)
                let sel_label = spec
                    .selected_destination
                    .as_ref()
                    .map(|o| o.label.as_str())
                    .unwrap_or("Select post destination...");
                let sel_color = if is_dead_target {
                    p.danger
                } else {
                    p.text_primary
                };

                if inner_w >= 340.0 {
                    ui.allocate_ui_with_layout(
                        Vec2::new(inner_w, 24.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.set_max_width(inner_w);
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if ui_toolbar_toggle_button(ui, "Keep Open", draft.keep_open, &p)
                                .clicked()
                            {
                                emit_qr(out_messages, tid, QuickReplyMessage::ToggleKeepOpen);
                            }
                            let combo_w = ui.available_width().max(120.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(combo_w, 24.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ComboBox::from_id_salt(("chan_egui_qr_dest_combo", tid))
                                        .width(combo_w)
                                        .truncate()
                                        .selected_text(
                                            RichText::new(sel_label).size(12.0).color(sel_color),
                                        )
                                        .show_ui(ui, |ui| {
                                            for opt in &spec.destination_options {
                                                let is_sel = spec
                                                    .selected_destination
                                                    .as_ref()
                                                    .is_some_and(|cur| {
                                                        cur.site == opt.site
                                                            && cur
                                                                .destination
                                                                .same_target(&opt.destination)
                                                    });
                                                let fg = if opt.is_dead {
                                                    p.danger
                                                } else {
                                                    p.text_primary
                                                };
                                                if ui
                                                    .selectable_label(
                                                        is_sel,
                                                        RichText::new(&opt.label)
                                                            .size(12.0)
                                                            .color(fg),
                                                    )
                                                    .clicked()
                                                    && !is_sel
                                                {
                                                    emit_qr(
                                                        out_messages,
                                                        tid,
                                                        QuickReplyMessage::DestinationOptionSelected {
                                                            site: opt.site.clone(),
                                                            destination: opt.destination.clone(),
                                                        },
                                                    );
                                                }
                                            }
                                        });
                                },
                            );
                        },
                    );
                } else {
                    ComboBox::from_id_salt(("chan_egui_qr_dest_combo", tid))
                        .width(inner_w)
                        .truncate()
                        .selected_text(RichText::new(sel_label).size(12.0).color(sel_color))
                        .show_ui(ui, |ui| {
                            for opt in &spec.destination_options {
                                let is_sel = spec.selected_destination.as_ref().is_some_and(|cur| {
                                    cur.site == opt.site
                                        && cur.destination.same_target(&opt.destination)
                                });
                                let fg = if opt.is_dead { p.danger } else { p.text_primary };
                                if ui
                                    .selectable_label(
                                        is_sel,
                                        RichText::new(&opt.label).size(12.0).color(fg),
                                    )
                                    .clicked()
                                    && !is_sel
                                {
                                    emit_qr(
                                        out_messages,
                                        tid,
                                        QuickReplyMessage::DestinationOptionSelected {
                                            site: opt.site.clone(),
                                            destination: opt.destination.clone(),
                                        },
                                    );
                                }
                            }
                        });
                    ui.horizontal_wrapped(|ui| {
                        if ui_toolbar_toggle_button(ui, "Keep Open", draft.keep_open, &p)
                            .clicked()
                        {
                            emit_qr(out_messages, tid, QuickReplyMessage::ToggleKeepOpen);
                        }
                    });
                }

                // Row 2: Roomy 50%/50% Name + Options inputs
                let is_sage = spec.is_sage;

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let half_w = ((ui.available_width() - 6.0) * 0.5).max(60.0);

                    let mut name_val = draft.name.clone();
                    ui.add(
                        TextEdit::singleline(&mut name_val)
                            .id(Id::unique(("chan_egui_qr_name_input", tid)))
                            .hint_text("Name (Anonymous)")
                            .clip_text(true)
                            .desired_width(half_w)
                            .text_color(p.text_primary),
                    );
                    if name_val != draft.name {
                        emit_qr(out_messages, tid, QuickReplyMessage::NameChanged(name_val));
                    }

                    let mut opts_val = draft.options.clone();
                    let rem_opts_w = ui.available_width().max(60.0);
                    ui.add(
                        TextEdit::singleline(&mut opts_val)
                            .id(Id::unique(("chan_egui_qr_options_input", tid)))
                            .hint_text("Options")
                            .clip_text(true)
                            .desired_width(rem_opts_w)
                            .text_color(p.text_primary),
                    );
                    if opts_val != draft.options {
                        emit_qr(
                            out_messages,
                            tid,
                            QuickReplyMessage::OptionsChanged(opts_val),
                        );
                    }
                });

                // Row 3: Optional Subject input
                if spec.show_subject_row {
                    let mut subj_val = draft.subject.clone();
                    ui.add(
                        TextEdit::singleline(&mut subj_val)
                            .id(Id::unique(("chan_egui_qr_subject_input", tid)))
                            .hint_text("Subject")
                            .clip_text(true)
                            .desired_width(ui.available_width().max(120.0))
                            .text_color(p.text_primary),
                    );
                    if subj_val != draft.subject {
                        emit_qr(
                            out_messages,
                            tid,
                            QuickReplyMessage::SubjectChanged(subj_val),
                        );
                    }
                }

                // Row 3b: Native 4chan board_flags selector
                if !spec.board_flag_options.is_empty() {
                    let sel_flag_label = spec
                        .board_flag_options
                        .iter()
                        .find(|(code, _)| code == &spec.selected_board_flag)
                        .or_else(|| spec.board_flag_options.first())
                        .map(|(_, lbl)| lbl.as_str())
                        .unwrap_or("Select flag...");
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new("Flag").size(11.0).color(p.text_secondary));
                        let combo_w = ui.available_width().max(120.0);
                        ComboBox::from_id_salt(("chan_egui_qr_board_flag", tid))
                            .width(combo_w)
                            .truncate()
                            .selected_text(
                                RichText::new(sel_flag_label)
                                    .size(12.0)
                                    .color(p.text_primary),
                            )
                            .show_ui(ui, |ui| {
                                for (code, label) in &spec.board_flag_options {
                                    let is_sel = code == &spec.selected_board_flag
                                        || (spec.selected_board_flag.is_empty()
                                            && spec
                                                .board_flag_options
                                                .first()
                                                .is_some_and(|(first_code, _)| code == first_code));
                                    if ui
                                        .selectable_label(
                                            is_sel,
                                            RichText::new(label).size(12.0).color(p.text_primary),
                                        )
                                        .clicked()
                                        && !is_sel
                                    {
                                        emit_qr(
                                            out_messages,
                                            tid,
                                            QuickReplyMessage::BoardFlagChanged(code.clone()),
                                        );
                                    }
                                }
                            });
                    });
                }

                // Row 3c: Extra Flag per-post override checkbox
                if let Some(ref ef_label) = spec.extra_flag_label {
                    let mut checked = spec.extra_flag_checked;
                    let cb_text = if spec.extra_flag_geo_required {
                        format!("Extra Flag: {ef_label} (Geo flag required)")
                    } else {
                        format!("Extra Flag: {ef_label}")
                    };
                    let fg = if spec.extra_flag_geo_required {
                        p.text_muted
                    } else {
                        p.text_secondary
                    };
                    ui.add_enabled_ui(!spec.extra_flag_geo_required, |ui| {
                        if ui
                            .checkbox(&mut checked, RichText::new(cb_text).size(11.0).color(fg))
                            .changed()
                        {
                            emit_qr(out_messages, tid, QuickReplyMessage::ToggleSendExtraFlag);
                        }
                    });
                }

                // Row 4: Comment header + Sage / Subj on the left, right-aligned Edit / Preview toggles
                let line_count = spec.comment_line_count;
                let char_count = spec.comment_char_count;
                let ctrl_pt = scry_egui::ui_chrome_font_sizes(ui).control;
                let btn_pad_x = ui.spacing().button_padding.x * 2.0;
                let edit_w = ui.fonts_mut(|f| {
                    f.layout_no_wrap(
                        "Edit".to_string(),
                        egui::FontId::proportional(ctrl_pt),
                        p.text_primary,
                    )
                    .size()
                    .x
                }) + ctrl_pt
                    + 4.0
                    + btn_pad_x;
                let prev_w = ui.fonts_mut(|f| {
                    f.layout_no_wrap(
                        "Preview".to_string(),
                        egui::FontId::proportional(ctrl_pt),
                        p.text_primary,
                    )
                    .size()
                    .x
                }) + btn_pad_x;
                let right_group_w = edit_w + 5.0 + prev_w + 4.0;

                if inner_w >= right_group_w + 140.0 {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let left_w = (inner_w - right_group_w - 6.0).max(80.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(left_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_width(left_w);
                                ui.set_max_width(left_w);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "Comment ({char_count} chars, {line_count} lines)"
                                        ))
                                        .size(11.0)
                                        .color(p.text_secondary),
                                    );
                                    if ui_toolbar_toggle_button(ui, "Sage", is_sage, &p).clicked() {
                                        emit_qr(out_messages, tid, QuickReplyMessage::ToggleSage);
                                    }
                                    if !is_new_thread {
                                        let subj_active =
                                            draft.show_subject || !draft.subject.is_empty();
                                        if ui_toolbar_toggle_button(ui, "Subj", subj_active, &p)
                                            .clicked()
                                        {
                                            emit_qr(
                                                out_messages,
                                                tid,
                                                QuickReplyMessage::ToggleShowSubject,
                                            );
                                        }
                                    }
                                });
                            },
                        );
                        let rem_w = ui.available_width().max(right_group_w - 4.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(rem_w, 22.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                if ui_toolbar_toggle_button(ui, "Preview", draft.preview_mode, &p)
                                    .clicked()
                                {
                                    emit_qr(
                                        out_messages,
                                        tid,
                                        QuickReplyMessage::SetPreviewMode(true),
                                    );
                                }
                                if scry_egui::icons::egui_toolbar_icon_toggle_button(
                                    ui,
                                    scry_core::IconId::Pen,
                                    "Edit",
                                    !draft.preview_mode,
                                    &p,
                                )
                                .clicked()
                                {
                                    emit_qr(
                                        out_messages,
                                        tid,
                                        QuickReplyMessage::SetPreviewMode(false),
                                    );
                                }
                            },
                        );
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                        ui.label(
                            RichText::new(format!(
                                "Comment ({char_count} chars, {line_count} lines)"
                            ))
                            .size(11.0)
                            .color(p.text_secondary),
                        );
                        if ui_toolbar_toggle_button(ui, "Sage", is_sage, &p).clicked() {
                            emit_qr(out_messages, tid, QuickReplyMessage::ToggleSage);
                        }
                        if !is_new_thread {
                            let subj_active = draft.show_subject || !draft.subject.is_empty();
                            if ui_toolbar_toggle_button(ui, "Subj", subj_active, &p).clicked() {
                                emit_qr(out_messages, tid, QuickReplyMessage::ToggleShowSubject);
                            }
                        }
                    });
                    ui.allocate_ui_with_layout(
                        Vec2::new(inner_w, 22.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if ui_toolbar_toggle_button(ui, "Preview", draft.preview_mode, &p)
                                .clicked()
                            {
                                emit_qr(out_messages, tid, QuickReplyMessage::SetPreviewMode(true));
                            }
                            if scry_egui::icons::egui_toolbar_icon_toggle_button(
                                ui,
                                scry_core::IconId::Pen,
                                "Edit",
                                !draft.preview_mode,
                                &p,
                            )
                            .clicked()
                            {
                                emit_qr(
                                    out_messages,
                                    tid,
                                    QuickReplyMessage::SetPreviewMode(false),
                                );
                            }
                        },
                    );
                }

            let top_h = (ui.cursor().min.y - top_start_y).max(0.0);
            let bottom_est = if tab_cache.qr_last_bottom_height > 0.0 {
                tab_cache.qr_last_bottom_height
            } else {
                spec.estimated_bottom_height
            };
            // Reserve 2px of extra breathing room (`- 10.0` vs 8px spacing) so subpixel rounding
            // or wrap-threshold settling cannot re-overflow `panel_avail_h` and toggle the outer
            // `ScrollArea` scrollbar back on.
            let target_comment_h =
                (panel_avail_h - top_h - bottom_est - 10.0).max(QUICK_REPLY_COMMENT_MIN_HEIGHT);

            // Row 5: Comment Multi-line Editor OR Formatted Preview Card
            if draft.preview_mode {
                let frame_resp = Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(2.0, p.accent_green))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_min_width((ui.available_width() - 2.0).max(120.0));
                        ui.set_min_height((target_comment_h - 16.0).max(94.0));
                        scry_egui::with_solid_vertical_scrollbar(ui, |ui| {
                            ScrollArea::vertical()
                                .id_salt(("chan_egui_qr_preview_scroll", tid))
                                .max_height((target_comment_h - 16.0).max(94.0))
                                .show(ui, |ui| {
                                    render_formatted_preview(
                                        ui,
                                        tab_cache,
                                        tid,
                                        draft,
                                        &spec.attachments,
                                        is_new_thread,
                                        is_sage,
                                        spec.enable_math_tags,
                                        session.you_posts(),
                                        &p,
                                    );
                                });
                        });
                    });
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        Id::unique(("chan_egui_qr_comment_rect", tid)),
                        frame_resp.response.rect,
                    );
                });
            } else {
                let comment_id = qr_role_id(PluginInputRole::ComposerBody, tid, is_active_tab);
                let sync_cursor = std::mem::take(&mut tab_cache.qr_sync_cursor_to_end);
                if sync_cursor && draft.comment != tab_cache.qr_last_seen_comment {
                    let mut st = TextEdit::load_state(ui.ctx(), comment_id).unwrap_or_default();
                    let (start_b, end_b) = draft.resolved_comment_byte_range();
                    let start_c = draft.comment[..start_b].chars().count();
                    let end_c = draft.comment[..end_b].chars().count();
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(start_c),
                        egui::text::CCursor::new(end_c),
                    )));
                    st.store(ui.ctx(), comment_id);
                }

                let mut comment_val = draft.comment.clone();
                let mut editor_resp: Option<egui::Response> = None;
                let frame_resp = Frame::NONE
                    .fill(p.bg_input)
                    .stroke(Stroke::new(1.0, p.border_color))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        let inner_h =
                            (target_comment_h - 8.0).max(QUICK_REPLY_COMMENT_MIN_HEIGHT - 8.0);
                        ui.set_min_height(inner_h);
                        scry_egui::with_solid_vertical_scrollbar(ui, |ui| {
                            ScrollArea::vertical()
                                .id_salt(("chan_egui_qr_editor_scroll", tid))
                                .max_height(inner_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let mut layouter = |ui: &egui::Ui,
                                                        buf: &dyn egui::TextBuffer,
                                                        wrap_width: f32| {
                                        let font_id = ui
                                            .style()
                                            .text_styles
                                            .get(&egui::TextStyle::Body)
                                            .cloned()
                                            .unwrap_or_else(|| egui::FontId::proportional(13.0));
                                        let job = build_egui_quick_reply_editor_layout_job(
                                            buf.as_str(),
                                            wrap_width,
                                            &p,
                                            &font_id,
                                        );
                                        ui.fonts_mut(|f| f.layout_job(job))
                                    };
                                    let r = ui.add_sized(
                                        egui::vec2(ui.available_width().max(120.0), inner_h),
                                        TextEdit::multiline(&mut comment_val)
                                            .id(comment_id)
                                            .hint_text("Write comment or >>quote...")
                                            .frame(Frame::NONE)
                                            .lock_focus(false)
                                            .layouter(&mut layouter),
                                    );
                                    editor_resp = Some(r);
                                });
                        });
                    });

                let focus_slot_id = Id::unique((
                    "chan_egui_pending_focus",
                    egui_plugin_input_id(&PluginInputRole::ComposerBody),
                ));
                if is_active_tab
                    && let Some(select_all) =
                        ui.ctx().data_mut(|d| d.remove_temp::<bool>(focus_slot_id))
                    && let Some(ref r) = editor_resp
                {
                    r.request_focus();
                    if select_all {
                        focus_and_select_all_text_edit(
                            ui.ctx(),
                            comment_id,
                            comment_val.chars().count(),
                        );
                    }
                }

                let editor_focused = editor_resp.as_ref().is_some_and(egui::Response::has_focus);
                if editor_focused {
                    let has_non_empty_paste = pasted_texts.iter().any(|s| !s.is_empty());
                    let has_empty_paste = pasted_texts.iter().any(String::is_empty);
                    if !has_non_empty_paste && (ctrl_v_key || has_empty_paste) {
                        if core.plugin_ctx.as_ref().is_some_and(|c| c.is_sandboxed)
                            && let Some(ClipboardPayload::Text(ref clip_txt)) =
                                core.last_clipboard_payload
                            && !clip_txt.is_empty()
                        {
                            insert_text_into_comment(
                                ui.ctx(),
                                comment_id,
                                &mut comment_val,
                                clip_txt,
                            );
                        } else {
                            emit_qr(
                                out_messages,
                                tid,
                                QuickReplyMessage::PasteOrAttachClipboard,
                            );
                        }
                    }
                }

                let laid_out_rect = frame_resp.response.rect;
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        Id::unique(("chan_egui_qr_comment_rect", tid)),
                        laid_out_rect,
                    );
                });

                let text_changed = comment_val != draft.comment;
                tab_cache.qr_last_seen_comment = comment_val.clone();
                if text_changed {
                    emit_qr(
                        out_messages,
                        tid,
                        QuickReplyMessage::CommentChanged(comment_val.clone()),
                    );
                }
                if (editor_focused || text_changed)
                    && let Some(st) = TextEdit::load_state(ui.ctx(), comment_id)
                    && let Some(range) = st.cursor.char_range()
                {
                    let total_chars = comment_val.chars().count();
                    let start_c = range
                        .primary
                        .index
                        .0
                        .min(range.secondary.index.0)
                        .min(total_chars);
                    let end_c = range
                        .primary
                        .index
                        .0
                        .max(range.secondary.index.0)
                        .min(total_chars);
                    let start_byte = comment_val
                        .char_indices()
                        .nth(start_c)
                        .map_or(comment_val.len(), |(b, _)| b);
                    let end_byte = comment_val
                        .char_indices()
                        .nth(end_c)
                        .map_or(comment_val.len(), |(b, _)| b);
                    if draft.comment_cursor != Some((start_byte, end_byte)) {
                        emit_qr(
                            out_messages,
                            tid,
                            QuickReplyMessage::CommentCursorChanged {
                                start_byte,
                                end_byte,
                            },
                        );
                    }
                }
            }

            // Bottom Section: File Attachments, Checkboxes, Auth/CAPTCHA, Structured Notifications, Submit
            let bottom_start_y = ui.cursor().min.y;

            let mut file_val = spec.file_input_display.clone();
            let has_attachment = !spec.attachments.is_empty();
            let multi_files = spec.capabilities.max_attachments_per_post > 1;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let add_btn_w = if multi_files && !file_val.trim().is_empty() {
                    58.0
                } else {
                    0.0
                };
                let input_w = (ui.available_width() - add_btn_w).max(80.0);
                let file_resp = ui.add(
                    TextEdit::singleline(&mut file_val)
                        .id(Id::unique(("chan_egui_qr_file_input", tid)))
                        .hint_text(&spec.file_input_placeholder)
                        .clip_text(true)
                        .desired_width(input_w)
                        .text_color(p.text_primary),
                );
                if file_val != spec.file_input_display {
                    emit_qr(
                        out_messages,
                        tid,
                        QuickReplyMessage::FilePathChanged(file_val.clone()),
                    );
                }
                let enter_in_file = file_resp.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if multi_files && !file_val.trim().is_empty() {
                    let clicked_add = ui_toolbar_button(ui, "Add", &p).clicked();
                    if clicked_add || enter_in_file {
                        emit_qr(
                            out_messages,
                            tid,
                            QuickReplyMessage::AddAttachmentPath(file_val),
                        );
                    }
                }
            });

            if multi_files && !spec.attachments.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    let total_atts = spec.attachments.len();
                    for att in &spec.attachments {
                        Frame::NONE
                            .fill(scry_egui::nested_card_surface(&p, false))
                            .stroke(Stroke::new(1.0, p.border_subtle))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.label(
                                    RichText::new(format!(
                                        "{}. {}",
                                        att.index + 1,
                                        att.display_name
                                    ))
                                    .size(11.0)
                                    .color(p.text_primary),
                                );
                                if att.index > 0
                                    && ui
                                        .small_button(RichText::new("◀").size(10.0).color(p.text_secondary))
                                        .on_hover_text("Move attachment earlier")
                                        .clicked()
                                {
                                    emit_qr(
                                        out_messages,
                                        tid,
                                        QuickReplyMessage::MoveAttachment {
                                            from: att.index,
                                            to: att.index - 1,
                                        },
                                    );
                                }
                                if att.index + 1 < total_atts
                                    && ui
                                        .small_button(RichText::new("▶").size(10.0).color(p.text_secondary))
                                        .on_hover_text("Move attachment later")
                                        .clicked()
                                {
                                    emit_qr(
                                        out_messages,
                                        tid,
                                        QuickReplyMessage::MoveAttachment {
                                            from: att.index,
                                            to: att.index + 1,
                                        },
                                    );
                                }
                                if ui
                                    .small_button(RichText::new("✕").size(10.0).color(p.danger))
                                    .on_hover_text("Remove attachment")
                                    .clicked()
                                {
                                    emit_qr(
                                        out_messages,
                                        tid,
                                        QuickReplyMessage::RemoveAttachment(att.index),
                                    );
                                }
                            });
                    }
                });
            }

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                if multi_files && !spec.can_add_more_attachments {
                    let dis = scry_egui::icons::IconButtonStyle::toolbar_disabled(&p);
                    scry_egui::icons::egui_toolbar_icon_label_button_sized(
                        ui,
                        scry_core::IconId::FolderOpen,
                        "Browse",
                        0.0,
                        12.0,
                        false,
                        &dis,
                    );
                    scry_egui::icons::egui_toolbar_icon_label_button_sized(
                        ui,
                        scry_core::IconId::Image,
                        "Paste Img",
                        0.0,
                        12.0,
                        false,
                        &dis,
                    );
                } else {
                    if scry_egui::icons::egui_toolbar_icon_label_button(
                        ui,
                        scry_core::IconId::FolderOpen,
                        "Browse",
                        &p,
                    )
                    .clicked()
                    {
                        emit_qr(out_messages, tid, QuickReplyMessage::BrowseFile);
                    }
                    if scry_egui::icons::egui_toolbar_icon_label_button(
                        ui,
                        scry_core::IconId::Image,
                        "Paste Img",
                        &p,
                    )
                    .clicked()
                    {
                        emit_qr(out_messages, tid, QuickReplyMessage::PasteClipboardImage);
                    }
                }
                if has_attachment
                    && scry_egui::icons::egui_toolbar_icon_label_button(
                        ui,
                        scry_core::IconId::Xmark,
                        "Clear",
                        &p,
                    )
                    .clicked()
                {
                    emit_qr(out_messages, tid, QuickReplyMessage::ClearAttachment);
                }
                let mut spoiler = draft.spoiler;
                if ui.checkbox(&mut spoiler, "Spoiler").changed() {
                    emit_qr(out_messages, tid, QuickReplyMessage::ToggleSpoiler(spoiler));
                }
                let mut rand_fn = draft.randomize_filename;
                if ui.checkbox(&mut rand_fn, "Randomize Filename").changed() {
                    emit_qr(
                        out_messages,
                        tid,
                        QuickReplyMessage::ToggleRandomizeFilename(rand_fn),
                    );
                }
            });

            render_auth_and_captcha_section(
                ui,
                tab_cache,
                tid,
                is_active_tab,
                draft,
                &spec,
                &p,
                out_messages,
            );

            if let Some(ref banner) = spec.error_banner {
                Frame::NONE
                    .fill(scry_egui::nested_card_surface(&p, false))
                    .stroke(Stroke::new(1.0, p.danger))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        let card_inner_w = (inner_w - 18.0).max(80.0);
                        ui.set_max_width(card_inner_w);
                        ui.spacing_mut().item_spacing.y = 4.0;

                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let txt_w = (card_inner_w - 28.0).max(60.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(txt_w, 0.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_max_width(txt_w);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("⚠ {}", banner.message))
                                                .size(11.0)
                                                .color(p.danger),
                                        )
                                        .wrap(),
                                    );
                                },
                            );
                            if ui
                                .small_button(RichText::new("✕").color(p.text_secondary))
                                .on_hover_text("Dismiss notification")
                                .clicked()
                            {
                                emit_qr(out_messages, tid, QuickReplyMessage::DismissStatusError);
                            }
                        });

                        if let Some(ref helper) = banner.helper_text {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(helper).size(11.0).color(p.text_secondary),
                                )
                                .wrap(),
                            );
                        }
                        if !banner.actions.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                                for action in &banner.actions {
                                    render_recovery_action_button(
                                        ui,
                                        tid,
                                        action,
                                        &p,
                                        out_messages,
                                    );
                                }
                            });
                        }
                    });
            }

            if let Some(ref info) = spec.info_banner {
                Frame::NONE
                    .fill(scry_egui::nested_card_surface(&p, false))
                    .stroke(Stroke::new(1.0, p.accent_green))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        let card_inner_w = (inner_w - 18.0).max(80.0);
                        ui.set_max_width(card_inner_w);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let txt_w = (card_inner_w - 28.0).max(60.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(txt_w, 0.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_max_width(txt_w);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(info).size(11.0).color(p.accent_green),
                                        )
                                        .wrap(),
                                    );
                                },
                            );
                            if ui
                                .small_button(RichText::new("✕").color(p.text_secondary))
                                .on_hover_text("Dismiss notification")
                                .clicked()
                            {
                                emit_qr(out_messages, tid, QuickReplyMessage::DismissStatusInfo);
                            }
                        });
                    });
            }

            let submit_row_resp = ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 4.0);
                if !spec.submit_enabled {
                    ui_toolbar_disabled_button(ui, &spec.submit_button_label, &p);
                } else if scry_egui::ui_primary_button(ui, &spec.submit_button_label, 12.0, 4, &p)
                    .clicked()
                {
                    emit_qr(out_messages, tid, QuickReplyMessage::Submit);
                }
                ui.label(
                    RichText::new("Ctrl+Enter to submit")
                        .size(10.0)
                        .color(p.text_muted),
                );
            });

            let measured_bottom_h =
                (submit_row_resp.response.rect.max.y - bottom_start_y).max(60.0);
            if (bottom_est - measured_bottom_h).abs() > 1.5 {
                tab_cache.qr_last_bottom_height = measured_bottom_h;
                ui.ctx().request_discard("quick_reply_bottom_height_settled");
            }
        });
    };

    if is_detached {
        scry_egui::with_solid_vertical_scrollbar(ui, |ui| {
            ScrollArea::vertical()
                .id_salt(("chan_egui_qr_panel_scroll", tid))
                .max_height(panel_avail_h)
                .auto_shrink([false, false])
                .show(ui, &mut render_form);
        });
    } else {
        render_form(ui);
    }

    Some(meta)
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

fn load_png_bytes_to_texture(
    ctx: &egui::Context,
    name: String,
    bytes: &[u8],
) -> Option<TextureHandle> {
    let dyn_img = scry_plugin_sdk::media::decode_image_with_limits(
        bytes,
        scry_plugin_sdk::media::MAX_CAPTCHA_IMAGE_DIM,
        scry_plugin_sdk::media::MAX_CAPTCHA_ALLOC_BYTES,
    )
    .ok()?;
    let rgba = dyn_img.into_rgba8();
    let capped =
        scry_plugin_sdk::media::cap_rgba_buffer(rgba.width(), rgba.height(), rgba.into_raw())?;
    let size = [capped.width.max(1) as usize, capped.height.max(1) as usize];
    let color_img = ColorImage::from_rgba_unmultiplied(size, &capped.rgba);
    Some(ctx.load_texture(name, color_img, trilinear_mipmap_texture_options()))
}

fn insert_text_into_comment(
    ctx: &egui::Context,
    comment_id: Id,
    comment_val: &mut String,
    insert_str: &str,
) {
    let total_chars = comment_val.chars().count();
    if let Some(mut st) = TextEdit::load_state(ctx, comment_id)
        && let Some(range) = st.cursor.char_range()
    {
        let start_c = range.primary.index.0.min(range.secondary.index.0).min(total_chars);
        let end_c = range.primary.index.0.max(range.secondary.index.0).min(total_chars);
        let start_b = comment_val
            .char_indices()
            .nth(start_c)
            .map_or(comment_val.len(), |(b, _)| b);
        let end_b = comment_val
            .char_indices()
            .nth(end_c)
            .map_or(comment_val.len(), |(b, _)| b);
        if comment_val.is_char_boundary(start_b) && comment_val.is_char_boundary(end_b) {
            comment_val.replace_range(start_b..end_b, insert_str);
            let next_c = start_c + insert_str.chars().count();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(next_c),
            )));
            st.store(ctx, comment_id);
            return;
        }
    }
    comment_val.push_str(insert_str);
}

fn render_recovery_action_button(
    ui: &mut Ui,
    tid: TabId,
    action: &QuickReplyRecoveryAction,
    p: &AppPalette,
    out_messages: &mut Vec<Message>,
) {
    match action {
        QuickReplyRecoveryAction::OpenAuthSettings { label } => {
            if ui_toolbar_button(ui, label, p).clicked() {
                emit_qr(out_messages, tid, QuickReplyMessage::OpenAuthSettings);
            }
        }
        QuickReplyRecoveryAction::OpenBlockedFaq { label } => {
            if ui_toolbar_button(ui, label, p).clicked() {
                emit_qr(out_messages, tid, QuickReplyMessage::OpenBlockedFaq);
            }
        }
        QuickReplyRecoveryAction::OpenInBrowser { label, url } => {
            if ui_toolbar_button(ui, label, p).clicked() {
                emit_qr(
                    out_messages,
                    tid,
                    QuickReplyMessage::BypassOpenInBrowser { url: url.clone() },
                );
            }
        }
        QuickReplyRecoveryAction::ImportBrowserCookies { label, domain } => {
            if ui_toolbar_button(ui, label, p).clicked() {
                emit_qr(
                    out_messages,
                    tid,
                    QuickReplyMessage::BypassImportFromBrowser {
                        domain: domain.clone(),
                    },
                );
            }
        }
        QuickReplyRecoveryAction::PasteClipboardCookies { label, domain } => {
            if ui_toolbar_button(ui, label, p).clicked() {
                emit_qr(
                    out_messages,
                    tid,
                    QuickReplyMessage::BypassPasteFromClipboard {
                        domain: domain.clone(),
                    },
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_formatted_preview(
    ui: &mut Ui,
    tab_cache: &mut ChanEguiTabCache,
    tid: TabId,
    draft: &crate::model::draft::PostDraft,
    attachments: &[QuickReplyAttachmentSpec],
    is_new_thread: bool,
    is_sage: bool,
    enable_math_tags: bool,
    you_posts: &std::collections::HashMap<u64, String>,
    p: &AppPalette,
) {
    let display_name = if draft.name.trim().is_empty() {
        "Anonymous"
    } else {
        draft.name.trim()
    };

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if is_new_thread {
            Frame::NONE
                .fill(p.bg_base)
                .stroke(Stroke::new(1.0, p.accent))
                .corner_radius(CornerRadius::same(3))
                .inner_margin(Margin::symmetric(5, 1))
                .show(ui, |ui| {
                    ui.label(RichText::new("OP").size(10.0).color(p.accent));
                });
        }
        if !draft.subject.trim().is_empty() {
            ui.label(RichText::new(draft.subject.trim()).size(12.0).color(p.accent));
        }
        ui.label(RichText::new(display_name).size(12.0).color(p.accent_green));
        Frame::NONE
            .fill(p.bg_base)
            .stroke(Stroke::new(1.0, p.accent_green))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::symmetric(5, 1))
            .show(ui, |ui| {
                ui.label(RichText::new("(You)").size(10.0).color(p.accent_green));
            });
        if is_sage {
            ui.label(RichText::new("[sage]").size(11.0).color(p.danger));
        }
        ui.label(RichText::new("No. preview").size(11.0).color(p.text_muted));
    });

    ui.add_space(4.0);

    let spoiler_tag = if draft.spoiler { " (Spoiler)" } else { "" };
    for att in attachments {
        ui.label(
            RichText::new(format!("{}{spoiler_tag}", att.display_name))
                .size(11.0)
                .color(p.text_muted),
        );
    }

    let first_clip = attachments
        .iter()
        .find_map(|a| a.clipboard_png.as_deref());
    let first_disk = attachments.iter().find_map(|a| a.disk_path.as_ref());

    let clipboard_tex: Option<TextureHandle> = if let Some(png_bytes) = first_clip {
        let sig = hash_bytes(png_bytes);
        let existing = tab_cache
            .qr_clipboard_preview_tex
            .as_ref()
            .filter(|(s, _)| *s == sig)
            .map(|(_, h)| h.clone());
        if let Some(h) = existing {
            Some(h)
        } else if let Some(loaded) = load_png_bytes_to_texture(
            ui.ctx(),
            format!("chan_qr_clip_preview_{tid}_{sig}"),
            png_bytes,
        ) {
            tab_cache.qr_clipboard_preview_tex = Some((sig, loaded.clone()));
            Some(loaded)
        } else {
            None
        }
    } else {
        None
    };

    let disk_img_uri: Option<String> = if clipboard_tex.is_none()
        && !tab_cache.is_private
        && let Some(path) = first_disk
    {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp")
            .then(|| format!("file://{}", path.to_string_lossy()))
    } else {
        None
    };

    let render_comment_text = |ui: &mut Ui| {
        let annotated = annotate_quote_references(
            &draft.comment,
            you_posts,
            draft.destination.as_ref().and_then(|d| d.thread_no()),
        );
        if annotated.trim().is_empty() {
            ui.label(RichText::new("(Empty comment)").size(12.0).color(p.text_muted));
        } else {
            let wrap_w = ui.available_width().max(80.0);
            let (job, _spans) = build_comment_layout_job_with_math(
                &annotated,
                &[],
                wrap_w,
                12.0,
                p.text_primary,
                p,
                enable_math_tags,
            );
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            ui.add(egui::Label::new(galley).selectable(true));
        }
    };

    if clipboard_tex.is_some() || disk_img_uri.is_some() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let thumb_frame = Frame::NONE
                .fill(p.bg_base)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::same(2))
                .show(ui, |ui| {
                    if let Some(ref tex) = clipboard_tex {
                        ui.add(
                            Image::from_texture((tex.id(), Vec2::splat(72.0)))
                                .fit_to_exact_size(Vec2::splat(72.0)),
                        );
                    } else if let Some(ref uri) = disk_img_uri {
                        ui.add(
                            Image::from_uri(uri)
                                .texture_options(trilinear_mipmap_texture_options())
                                .fit_to_exact_size(Vec2::splat(72.0)),
                        );
                    }
                });
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    Id::unique(("chan_egui_qr_preview_thumb_rect", tid)),
                    thumb_frame.response.rect,
                );
            });
            ui.vertical(render_comment_text);
        });
    } else {
        render_comment_text(ui);
    }
}

fn get_or_build_captcha_textures(
    ctx: &egui::Context,
    tab_cache: &mut ChanEguiTabCache,
    tid: TabId,
    challenge: &CaptchaChallenge,
) -> CachedEguiCaptchaTextures {
    if let Some(ref existing) = tab_cache.qr_captcha_textures
        && existing.challenge_id == challenge.challenge
        && existing.tasks.len() == challenge.tasks.len()
    {
        return existing.clone();
    }

    let cid = &challenge.challenge;
    let tasks = challenge
        .tasks
        .iter()
        .enumerate()
        .map(|(t_idx, task)| {
            let prompt_images = task
                .prompt_images_png
                .iter()
                .enumerate()
                .filter_map(|(p_idx, bytes)| {
                    load_png_bytes_to_texture(
                        ctx,
                        format!("chan_qr_captcha_{tid}_{cid}_t{t_idx}_p{p_idx}"),
                        bytes,
                    )
                })
                .collect();
            let title_image = task.title_image_png.as_ref().and_then(|bytes| {
                load_png_bytes_to_texture(
                    ctx,
                    format!("chan_qr_captcha_{tid}_{cid}_t{t_idx}_title"),
                    bytes,
                )
            });
            let item_images = task
                .items_png
                .iter()
                .enumerate()
                .filter_map(|(i_idx, bytes)| {
                    load_png_bytes_to_texture(
                        ctx,
                        format!("chan_qr_captcha_{tid}_{cid}_t{t_idx}_i{i_idx}"),
                        bytes,
                    )
                })
                .collect();
            CachedEguiCaptchaTaskTextures {
                prompt_images,
                title_image,
                item_images,
            }
        })
        .collect();

    let fg_image = (!challenge.img_png_bytes.is_empty()).then(|| {
        load_png_bytes_to_texture(
            ctx,
            format!("chan_qr_captcha_{tid}_{cid}_fg"),
            &challenge.img_png_bytes,
        )
    }).flatten();

    let bg_image = challenge
        .bg_png_bytes
        .as_ref()
        .filter(|b| !b.is_empty())
        .and_then(|bytes| {
            load_png_bytes_to_texture(ctx, format!("chan_qr_captcha_{tid}_{cid}_bg"), bytes)
        });

    let built = CachedEguiCaptchaTextures {
        challenge_id: challenge.challenge.clone(),
        tasks,
        fg_image,
        bg_image,
    };
    tab_cache.qr_captcha_textures = Some(built.clone());
    built
}

fn get_or_build_image_captcha_texture(
    ctx: &egui::Context,
    tab_cache: &mut ChanEguiTabCache,
    tid: TabId,
    challenge: &ImageTextCaptcha,
) -> Option<TextureHandle> {
    if let Some((ref cid, ref handle)) = tab_cache.qr_image_captcha_tex
        && cid == &challenge.captcha_id
    {
        return Some(handle.clone());
    }
    let loaded = load_png_bytes_to_texture(
        ctx,
        format!("chan_qr_lynx_captcha_{tid}_{}", challenge.captcha_id),
        &challenge.image_bytes,
    )?;
    tab_cache.qr_image_captcha_tex = Some((challenge.captcha_id.clone(), loaded.clone()));
    Some(loaded)
}

fn ttl_urgency_color(urgency: CaptchaTtlUrgency, p: &AppPalette) -> Color32 {
    match urgency {
        CaptchaTtlUrgency::Normal => p.text_secondary,
        CaptchaTtlUrgency::ExpiringSoon => p.accent_orange,
        CaptchaTtlUrgency::Expired => p.danger,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_lynxchan_image_captcha_body(
    ui: &mut Ui,
    tab_cache: &mut ChanEguiTabCache,
    tid: TabId,
    is_active_tab: bool,
    draft: &crate::model::draft::PostDraft,
    challenge: &ImageTextCaptcha,
    submit_for_bypass: bool,
    p: &AppPalette,
    out_messages: &mut Vec<Message>,
) {
    let (img_w, img_h) = crate::model::draft::clamp_captcha_display_size(
        challenge.width,
        challenge.height,
        Some(ui.available_width()),
        crate::model::draft::CaptchaDisplayBounds::IMAGE_TEXT,
    );

    if let Some(tex) = get_or_build_image_captcha_texture(ui.ctx(), tab_cache, tid, challenge) {
        Frame::NONE
            .fill(Color32::WHITE)
            .stroke(Stroke::new(1.0, p.border_color))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(4))
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width() - 2.0).max(img_w));
                ui.vertical_centered(|ui| {
                    ui.add(
                        Image::from_texture((tex.id(), Vec2::new(img_w, img_h)))
                            .fit_to_exact_size(Vec2::new(img_w, img_h)),
                    );
                });
            });
    }

    let answer_id = qr_role_id(PluginInputRole::CaptchaAnswer, tid, is_active_tab);
    let pending_ans_focus_slot = Id::unique((
        "chan_egui_pending_focus",
        egui_plugin_input_id(&PluginInputRole::CaptchaAnswer),
    ));
    let mut resp_val = draft.captcha_response.clone();
    let ans_resp = ui.add(
        TextEdit::singleline(&mut resp_val)
            .id(answer_id)
            .hint_text("Type 6-char CAPTCHA...")
            .desired_width(ui.available_width().max(100.0))
            .text_color(p.text_primary),
    );
    if is_active_tab
        && let Some(select_all) = ui
            .ctx()
            .data_mut(|d| d.remove_temp::<bool>(pending_ans_focus_slot))
    {
        ans_resp.request_focus();
        if select_all {
            focus_and_select_all_text_edit(ui.ctx(), answer_id, resp_val.chars().count());
        }
    }
    if resp_val != draft.captcha_response {
        emit_qr(
            out_messages,
            tid,
            QuickReplyMessage::CaptchaResponseChanged(resp_val),
        );
    }
    let enter_pressed = ui.input(|i| {
        i.events.iter().any(|ev| {
            matches!(
                ev,
                egui::Event::Key {
                    key: egui::Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.alt && !modifiers.shift
            )
        })
    });
    if ans_resp.lost_focus() && enter_pressed {
        emit_qr(
            out_messages,
            tid,
            if submit_for_bypass {
                QuickReplyMessage::RenewBypass
            } else {
                QuickReplyMessage::Submit
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_auth_and_captcha_section(
    ui: &mut Ui,
    tab_cache: &mut ChanEguiTabCache,
    tid: TabId,
    is_active_tab: bool,
    draft: &crate::model::draft::PostDraft,
    spec: &QuickReplyViewSpec,
    p: &AppPalette,
    out_messages: &mut Vec<Message>,
) {
    match &spec.captcha_prompt {
        CaptchaPrompt::NotRequired { reason } => {
            Frame::NONE
                .fill(scry_egui::nested_card_surface(p, false))
                .stroke(Stroke::new(1.0, p.accent_green))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(80.0));
                    ui.add(
                        egui::Label::new(RichText::new(reason).size(11.0).color(p.accent_green))
                            .wrap(),
                    );
                });
        }
        CaptchaPrompt::ImageText { challenge } => {
            Frame::NONE
                .fill(scry_egui::nested_card_surface(p, false))
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(120.0));
                    ui.spacing_mut().item_spacing.y = 6.0;

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                        if ui_toolbar_button(ui, &spec.captcha_load_button_label, p).clicked() {
                            emit_qr(out_messages, tid, QuickReplyMessage::LoadCaptcha);
                        }
                        if let Some((ref ttl_text, urgency)) = spec.captcha_ttl_badge {
                            ui.label(
                                RichText::new(ttl_text)
                                    .size(11.0)
                                    .color(ttl_urgency_color(urgency, p)),
                            );
                        }
                        if let Some(ref focus_lbl) = spec.captcha_focus_button_label
                            && ui_toolbar_toggle_button(ui, focus_lbl, draft.captcha_focused, p)
                                .clicked()
                        {
                            emit_qr(out_messages, tid, QuickReplyMessage::ToggleCaptchaFocus);
                        }
                        if let Some(ch) = challenge {
                            if ch.pre_solved {
                                ui.label(
                                    RichText::new("✓ Pre-verified")
                                        .size(11.0)
                                        .color(p.accent_green),
                                );
                            } else if ui_toolbar_button(ui, "✓ Verify", p).clicked() {
                                emit_qr(out_messages, tid, QuickReplyMessage::SolveImageCaptcha);
                            }
                        }
                    });

                    if let Some(ch) = challenge {
                        render_lynxchan_image_captcha_body(
                            ui,
                            tab_cache,
                            tid,
                            is_active_tab,
                            draft,
                            ch,
                            false,
                            p,
                            out_messages,
                        );
                    }
                });
        }
        CaptchaPrompt::BlockBypassRequired {
            can_renew_via_captcha,
            domain,
            challenge,
        } => {
            let stroke_col = if *can_renew_via_captcha {
                p.accent_orange
            } else {
                p.danger
            };
            Frame::NONE
                .fill(scry_egui::nested_card_surface(p, false))
                .stroke(Stroke::new(1.0, stroke_col))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(120.0));
                    ui.spacing_mut().item_spacing.y = 6.0;

                    let header_note = if *can_renew_via_captcha {
                        format!(
                            "🛡 Block bypass required on {domain} — solve CAPTCHA to renew bypass cookie."
                        )
                    } else {
                        format!(
                            "🛡 Attack-mode PoW bypass required on {domain} — validate in browser and import cookies."
                        )
                    };
                    ui.add(
                        egui::Label::new(RichText::new(header_note).size(11.0).color(stroke_col))
                            .wrap(),
                    );

                    if *can_renew_via_captcha {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            if ui_toolbar_button(ui, &spec.captcha_load_button_label, p).clicked() {
                                emit_qr(out_messages, tid, QuickReplyMessage::LoadCaptcha);
                            }
                            if let Some((ref ttl_text, urgency)) = spec.captcha_ttl_badge {
                                ui.label(
                                    RichText::new(ttl_text)
                                        .size(11.0)
                                        .color(ttl_urgency_color(urgency, p)),
                                );
                            }
                            if challenge.is_some()
                                && ui_toolbar_button(ui, "✓ Renew Bypass", p).clicked()
                            {
                                emit_qr(out_messages, tid, QuickReplyMessage::RenewBypass);
                            }
                        });
                        if let Some(ch) = challenge {
                            render_lynxchan_image_captcha_body(
                                ui,
                                tab_cache,
                                tid,
                                is_active_tab,
                                draft,
                                ch,
                                true,
                                p,
                                out_messages,
                            );
                        }
                    } else if spec.error_banner.is_none() {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            if ui_toolbar_button(ui, "Import Cookies", p).clicked() {
                                emit_qr(
                                    out_messages,
                                    tid,
                                    QuickReplyMessage::BypassImportFromBrowser {
                                        domain: domain.clone(),
                                    },
                                );
                            }
                            if ui_toolbar_button(ui, "Paste Cookies", p).clicked() {
                                emit_qr(
                                    out_messages,
                                    tid,
                                    QuickReplyMessage::BypassPasteFromClipboard {
                                        domain: domain.clone(),
                                    },
                                );
                            }
                        });
                    }
                });
        }
        CaptchaPrompt::FourChanTwister { challenge } => {
            Frame::NONE
                .fill(scry_egui::nested_card_surface(p, false))
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(120.0));
                    ui.spacing_mut().item_spacing.y = 6.0;

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                        if ui_toolbar_button(ui, &spec.captcha_load_button_label, p).clicked() {
                            emit_qr(out_messages, tid, QuickReplyMessage::LoadCaptcha);
                        }
                        if let Some((ref ttl_text, urgency)) = spec.captcha_ttl_badge {
                            ui.label(
                                RichText::new(ttl_text)
                                    .size(11.0)
                                    .color(ttl_urgency_color(urgency, p)),
                            );
                        }
                        if let Some(ref focus_lbl) = spec.captcha_focus_button_label
                            && ui_toolbar_toggle_button(ui, focus_lbl, draft.captcha_focused, p)
                                .clicked()
                        {
                            emit_qr(out_messages, tid, QuickReplyMessage::ToggleCaptchaFocus);
                        }
                    });

                    let Some(challenge) = challenge.as_ref() else {
                        return;
                    };

                    let cached = get_or_build_captcha_textures(ui.ctx(), tab_cache, tid, challenge);
                    let solver_id =
                        qr_role_id(PluginInputRole::CaptchaChallenge, tid, is_active_tab);
                    let pending_solver_focus_slot = Id::unique((
                        "chan_egui_pending_focus",
                        egui_plugin_input_id(&PluginInputRole::CaptchaChallenge),
                    ));

            if !challenge.tasks.is_empty() {
                let total_tasks = challenge.tasks.len();
                let task_idx = draft
                    .active_captcha_task_idx
                    .min(total_tasks.saturating_sub(1));

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    ui.label(
                        RichText::new(format!("Step {}/{total_tasks}", task_idx + 1))
                            .size(11.0)
                            .color(p.accent),
                    );
                    let mut dots = String::with_capacity(total_tasks * 2);
                    for i in 0..total_tasks {
                        let answered = draft
                            .captcha_task_selections
                            .get(i)
                            .copied()
                            .flatten()
                            .is_some();
                        if !dots.is_empty() {
                            dots.push(' ');
                        }
                        dots.push(if answered { '●' } else { '○' });
                    }
                    ui.label(
                        RichText::new(dots).size(11.0).color(if draft.is_captcha_complete() {
                            p.accent_green
                        } else {
                            p.text_secondary
                        }),
                    );

                    if task_idx > 0 && ui_toolbar_button(ui, "← Prev", p).clicked() {
                        emit_qr(out_messages, tid, QuickReplyMessage::CaptchaPrevTask);
                    }
                    if task_idx + 1 < total_tasks
                        && ui_toolbar_button(ui, "Next →", p).clicked()
                    {
                        emit_qr(out_messages, tid, QuickReplyMessage::CaptchaNextTask);
                    }
                });

                if let Some(task) = challenge.tasks.get(task_idx) {
                    let task_tex = cached.tasks.get(task_idx);
                    let selected_item = draft
                        .captcha_task_selections
                        .get(task_idx)
                        .copied()
                        .flatten();

                    let border_col = if draft.captcha_focused {
                        p.accent
                    } else {
                        p.border_subtle
                    };
                    let border_w = if draft.captcha_focused { 1.5 } else { 1.0 };

                    let box_resp = Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(border_w, border_col))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(
                                    RichText::new(format!("#{}", task_idx + 1))
                                        .size(11.0)
                                        .color(p.accent),
                                );
                                if !task.prompt_text.is_empty() {
                                    ui.label(
                                        RichText::new(&task.prompt_text)
                                            .size(11.0)
                                            .color(p.text_primary),
                                    );
                                }
                                if let Some(tt) = task_tex {
                                    for ptex in &tt.prompt_images {
                                        Frame::NONE
                                            .fill(Color32::WHITE)
                                            .stroke(Stroke::new(1.5, p.accent))
                                            .corner_radius(CornerRadius::same(3))
                                            .inner_margin(Margin::same(2))
                                            .show(ui, |ui| {
                                                ui.add(
                                                    Image::from_texture((
                                                        ptex.id(),
                                                        Vec2::new(52.0, 36.0),
                                                    ))
                                                    .fit_to_exact_size(Vec2::new(52.0, 36.0)),
                                                );
                                            });
                                    }
                                }
                            });

                            if let Some(title_tex) =
                                task_tex.and_then(|tt| tt.title_image.as_ref())
                            {
                                Frame::NONE
                                    .fill(Color32::WHITE)
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(Margin::same(2))
                                    .show(ui, |ui| {
                                        let ratio = title_tex.resolution_vec2().x
                                            / title_tex.resolution_vec2().y.max(1.0);
                                        let tw = (48.0 * ratio).clamp(80.0, 260.0);
                                        ui.add(
                                            Image::from_texture((
                                                title_tex.id(),
                                                Vec2::new(tw, 48.0),
                                            ))
                                            .fit_to_exact_size(Vec2::new(tw, 48.0)),
                                        );
                                    });
                            }

                            let per_row: usize = if task.items_png.len() <= 4 { 2 } else { 3 };
                            let items_len =
                                task_tex.map_or(task.items_png.len(), |tt| tt.item_images.len());
                            let avail_grid_w = ui.available_width().max(140.0);
                            let tile_w = ((avail_grid_w - ((per_row.saturating_sub(1)) as f32 * 4.0))
                                / (per_row as f32))
                                .max(56.0);
                            let tile_h = 62.0;

                            let mut idx = 0;
                            while idx < items_len {
                                let row_end = (idx + per_row).min(items_len);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for item_idx in idx..row_end {
                                        let is_sel = selected_item == Some(item_idx);
                                        let is_kbd = draft.captcha_focused
                                            && item_idx == draft.focused_captcha_item_idx;
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(tile_w, tile_h),
                                            Sense::click(),
                                        );
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if resp.clicked() {
                                            emit_qr(
                                                out_messages,
                                                tid,
                                                QuickReplyMessage::CaptchaTaskItemClicked {
                                                    task_idx,
                                                    item_idx,
                                                },
                                            );
                                        }

                                        let tile_painter = ui.painter_at(rect);
                                        tile_painter.rect_filled(
                                            rect,
                                            CornerRadius::same(4),
                                            Color32::WHITE,
                                        );
                                        if let Some(itex) =
                                            task_tex.and_then(|tt| tt.item_images.get(item_idx))
                                        {
                                            let img_rect = rect.shrink(2.0);
                                            tile_painter.image(
                                                itex.id(),
                                                img_rect,
                                                Rect::from_min_max(
                                                    Pos2::new(0.0, 0.0),
                                                    Pos2::new(1.0, 1.0),
                                                ),
                                                Color32::WHITE,
                                            );
                                        }
                                        let stroke_col = if is_kbd {
                                            p.match_highlight
                                        } else if is_sel {
                                            p.accent
                                        } else {
                                            p.border_subtle
                                        };
                                        let stroke_w = if is_kbd || is_sel { 3.0 } else { 1.0 };
                                        tile_painter.rect_stroke(
                                            rect,
                                            CornerRadius::same(4),
                                            Stroke::new(stroke_w, stroke_col),
                                            StrokeKind::Inside,
                                        );

                                        let badge_bg = if is_sel {
                                            p.accent
                                        } else if is_kbd {
                                            p.match_highlight
                                        } else {
                                            p.bg_card
                                        };
                                        let badge_rect = Rect::from_min_size(
                                            rect.min + Vec2::new(3.0, 3.0),
                                            Vec2::new(16.0, 15.0),
                                        );
                                        tile_painter.rect(
                                            badge_rect,
                                            CornerRadius::same(3),
                                            badge_bg,
                                            Stroke::new(1.0, p.border_color),
                                            StrokeKind::Inside,
                                        );
                                        tile_painter.text(
                                            badge_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            format!("{}", item_idx + 1),
                                            egui::FontId::proportional(10.0),
                                            scry_egui::contrast_text_on_color(p, badge_bg),
                                        );
                                    }
                                });
                                idx = row_end;
                            }
                        });

                    let focus_anchor = ui.interact(box_resp.response.rect, solver_id, Sense::hover());
                    if is_active_tab
                        && ui
                            .ctx()
                            .data_mut(|d| d.remove_temp::<bool>(pending_solver_focus_slot))
                            .is_some()
                    {
                        focus_anchor.request_focus();
                    }
                }
            } else {
                // Two-layer (`bg + fg`) interactive CAPTCHA puzzle slider + answer input
                let (img_w, img_h) = crate::model::draft::clamp_captcha_display_size(
                    challenge.img_width,
                    challenge.img_height,
                    Some(ui.available_width()),
                    crate::model::draft::CaptchaDisplayBounds::SLIDER,
                );
                let max_slide =
                    (challenge.bg_width.saturating_sub(challenge.img_width) as f32).max(50.0);
                let uv_full = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));

                let mut puzzle_resp_opt: Option<egui::Response> = None;
                Frame::NONE
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0, p.border_color))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.set_min_width((ui.available_width() - 2.0).max(img_w));
                        ui.vertical_centered(|ui| {
                            let (puzzle_rect, _) =
                                ui.allocate_exact_size(Vec2::new(img_w, img_h), Sense::hover());
                            let puzzle_resp =
                                ui.interact(puzzle_rect, solver_id, Sense::click_and_drag());
                            if is_active_tab
                                && ui
                                    .ctx()
                                    .data_mut(|d| d.remove_temp::<bool>(pending_solver_focus_slot))
                                    .is_some()
                            {
                                puzzle_resp.request_focus();
                            }

                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    Id::unique(("chan_egui_qr_captcha_puzzle_rect", tid)),
                                    puzzle_rect,
                                );
                            });

                            let clipped = ui.painter_at(puzzle_rect);
                            clipped.rect_filled(puzzle_rect, CornerRadius::same(2), Color32::WHITE);

                            if let Some(ref bg_tex) = cached.bg_image {
                                let bg_draw_w = if challenge.bg_width > 0 {
                                    (challenge.bg_width as f32)
                                        * (img_h / (challenge.img_height.max(1) as f32))
                                } else {
                                    bg_tex.resolution_vec2().x
                                };
                                let bg_rect = Rect::from_min_size(
                                    puzzle_rect.min + Vec2::new(draft.captcha_slider_offset, 0.0),
                                    Vec2::new(bg_draw_w, img_h),
                                );
                                clipped.image(bg_tex.id(), bg_rect, uv_full, Color32::WHITE);
                            }

                            if let Some(ref fg_tex) = cached.fg_image {
                                clipped.image(fg_tex.id(), puzzle_rect, uv_full, Color32::WHITE);
                            }

                            let focus_border = if puzzle_resp.has_focus() {
                                Stroke::new(2.0, p.accent)
                            } else {
                                Stroke::new(1.0, p.border_subtle)
                            };
                            clipped.rect_stroke(
                                puzzle_rect,
                                CornerRadius::same(2),
                                focus_border,
                                StrokeKind::Inside,
                            );

                            if puzzle_resp.hovered() || puzzle_resp.dragged() {
                                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                            }
                            if puzzle_resp.clicked() {
                                puzzle_resp.request_focus();
                                if !draft.captcha_focused {
                                    emit_qr(
                                        out_messages,
                                        tid,
                                        QuickReplyMessage::SetCaptchaFocus(true),
                                    );
                                }
                            }
                            if puzzle_resp.dragged() {
                                let dx = puzzle_resp.drag_delta().x;
                                let next_offset =
                                    (draft.captcha_slider_offset + dx).clamp(0.0, max_slide);
                                if (next_offset - draft.captcha_slider_offset).abs() > f32::EPSILON {
                                    emit_qr(
                                        out_messages,
                                        tid,
                                        QuickReplyMessage::CaptchaSliderChanged(next_offset),
                                    );
                                }
                            }

                            puzzle_resp_opt = Some(puzzle_resp);
                        });
                    });

                let mut slider_val = draft.captcha_slider_offset.clamp(0.0, max_slide);
                let mut slider_resp_opt: Option<egui::Response> = None;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new("Slide:").size(11.0).color(p.text_secondary));
                    ui.spacing_mut().slider_width = (ui.available_width() - 8.0).max(80.0);
                    let s_resp = ui.add(Slider::new(&mut slider_val, 0.0..=max_slide).show_value(false));
                    slider_resp_opt = Some(s_resp);
                });
                if (slider_val - draft.captcha_slider_offset).abs() > f32::EPSILON {
                    emit_qr(
                        out_messages,
                        tid,
                        QuickReplyMessage::CaptchaSliderChanged(slider_val),
                    );
                }

                // Direct widget keyboard arrow / Shift+arrow nudging when puzzle or slider is focused
                let puzzle_focused = puzzle_resp_opt
                    .as_ref()
                    .is_some_and(egui::Response::has_focus);
                let slider_focused = slider_resp_opt
                    .as_ref()
                    .is_some_and(egui::Response::has_focus);
                if puzzle_focused || slider_focused {
                    let nudge_delta: f32 = ui.input(|i| {
                        let mut delta = 0.0;
                        for ev in &i.events {
                            if let egui::Event::Key {
                                key,
                                pressed: true,
                                modifiers,
                                ..
                            } = ev
                                && !modifiers.ctrl
                                && !modifiers.alt
                                && !modifiers.command
                            {
                                // Plain Arrow on `egui::Slider` is already handled natively by Slider;
                                // handle Shift+Arrow on both and plain Arrow on the Painter puzzle canvas.
                                if slider_focused && !modifiers.shift {
                                    continue;
                                }
                                let step = if modifiers.shift { 15.0 } else { 5.0 };
                                match key {
                                    egui::Key::ArrowLeft => delta -= step,
                                    egui::Key::ArrowRight => delta += step,
                                    _ => {}
                                }
                            }
                        }
                        delta
                    });
                    if nudge_delta.abs() > f32::EPSILON {
                        let next = (draft.captcha_slider_offset + nudge_delta).clamp(0.0, max_slide);
                        emit_qr(
                            out_messages,
                            tid,
                            QuickReplyMessage::CaptchaSliderChanged(next),
                        );
                    }
                }

                let answer_id = qr_role_id(PluginInputRole::CaptchaAnswer, tid, is_active_tab);
                let pending_ans_focus_slot = Id::unique((
                    "chan_egui_pending_focus",
                    egui_plugin_input_id(&PluginInputRole::CaptchaAnswer),
                ));
                let mut resp_val = draft.captcha_response.clone();
                let ans_resp = ui.add(
                    TextEdit::singleline(&mut resp_val)
                        .id(answer_id)
                        .hint_text("Type CAPTCHA characters...")
                        .desired_width(ui.available_width().max(100.0))
                        .text_color(p.text_primary),
                );
                if is_active_tab
                    && let Some(select_all) = ui
                        .ctx()
                        .data_mut(|d| d.remove_temp::<bool>(pending_ans_focus_slot))
                {
                    ans_resp.request_focus();
                    if select_all {
                        focus_and_select_all_text_edit(
                            ui.ctx(),
                            answer_id,
                            resp_val.chars().count(),
                        );
                    }
                }
                if resp_val != draft.captcha_response {
                    emit_qr(
                        out_messages,
                        tid,
                        QuickReplyMessage::CaptchaResponseChanged(resp_val),
                    );
                }
                let enter_pressed = ui.input(|i| {
                    i.events.iter().any(|ev| {
                        matches!(
                            ev,
                            egui::Event::Key {
                                key: egui::Key::Enter,
                                pressed: true,
                                modifiers,
                                ..
                            } if !modifiers.alt && !modifiers.shift
                        )
                    })
                });
                if ans_resp.lost_focus() && enter_pressed {
                    emit_qr(out_messages, tid, QuickReplyMessage::Submit);
                }
            }
        });
        }
    }
}

/// Called by `post_card.rs` and `board_view.rs` when `!for_screenshot` and
/// `session.delete_confirm` targets `post.no`.
pub(crate) fn render_delete_confirmation_bar(
    ui: &mut egui::Ui,
    confirm: &DeleteConfirmationState,
    palette: &AppPalette,
    out_messages: &mut Vec<Message>,
) {
    let p = *palette;
    let secret_id = egui_plugin_input_id(&PluginInputRole::ConfirmationSecret);
    let pending_focus_slot = Id::unique(("chan_egui_pending_focus", secret_id));
    let toggle_slot = Id::unique(("chan_egui_delete_img_only_toggle", confirm.post_no));

    let fresh_focus = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<bool>(pending_focus_slot));
    if fresh_focus.is_some() {
        ui.ctx().data_mut(|d| d.insert_temp(toggle_slot, false));
    }

    let mut image_only_checked = if confirm.has_file {
        ui.ctx()
            .data(|d| d.get_temp::<bool>(toggle_slot))
            .unwrap_or(false)
    } else {
        false
    };

    let bar_resp = Frame::NONE
        .fill(scry_egui::nested_card_surface(&p, false))
        .stroke(Stroke::new(1.0, p.danger))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                ui.label(
                    RichText::new(format!("Delete #{}?", confirm.post_no))
                        .size(11.0)
                        .color(p.danger),
                );
                ui.label(RichText::new("Pwd:").size(11.0).color(p.text_secondary));

                let mut pwd_val = confirm.password.clone();
                let pwd_resp = ui.add(
                    TextEdit::singleline(&mut pwd_val)
                        .id(secret_id)
                        .hint_text("Deletion password")
                        .desired_width(120.0)
                        .text_color(p.text_primary),
                );
                if let Some(select_all) = fresh_focus {
                    pwd_resp.request_focus();
                    if select_all {
                        focus_and_select_all_text_edit(
                            ui.ctx(),
                            secret_id,
                            pwd_val.chars().count(),
                        );
                    }
                }
                if pwd_val != confirm.password {
                    out_messages.push(Message::QuickReply(
                        QuickReplyMessage::DeletePasswordChanged(pwd_val),
                    ));
                }

                if confirm.has_file {
                    let chk_resp = ui.checkbox(
                        &mut image_only_checked,
                        RichText::new("Image only").size(11.0).color(p.text_primary),
                    );
                    if chk_resp.changed() {
                        mark_card_pointer_consumed(ui.ctx());
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(toggle_slot, image_only_checked));
                    }
                }

                if confirm.is_deleting {
                    ui_toolbar_disabled_button(ui, "⏳ Deleting...", &p);
                } else {
                    let confirm_lbl = if confirm.has_file && image_only_checked {
                        "Delete File"
                    } else {
                        "Delete Post"
                    };
                    let prev_widgets = ui.visuals().widgets.clone();
                    {
                        let w = &mut ui.visuals_mut().widgets;
                        let idle_fg = scry_egui::contrast_text_on_color(&p, p.danger);
                        let hover_fg = scry_egui::contrast_text_on_color(&p, p.danger_hover);
                        w.inactive.weak_bg_fill = p.danger;
                        w.inactive.bg_fill = p.danger;
                        w.inactive.bg_stroke = Stroke::new(1.0, p.danger);
                        w.inactive.fg_stroke.color = idle_fg;
                        w.hovered.weak_bg_fill = p.danger_hover;
                        w.hovered.bg_fill = p.danger_hover;
                        w.hovered.bg_stroke = Stroke::new(1.0, p.danger_hover);
                        w.hovered.fg_stroke.color = hover_fg;
                        w.active.weak_bg_fill = p.danger_hover;
                        w.active.bg_fill = p.danger_hover;
                        w.active.bg_stroke = Stroke::new(1.0, p.danger_hover);
                        w.active.fg_stroke.color = hover_fg;
                    }
                    let del_btn = egui::Button::new(RichText::new(confirm_lbl).size(11.0))
                        .wrap_mode(egui::TextWrapMode::Extend)
                        .corner_radius(CornerRadius::same(4));
                    let del_clicked = ui.add(del_btn).clicked();
                    ui.visuals_mut().widgets = prev_widgets;
                    if del_clicked {
                        mark_card_pointer_consumed(ui.ctx());
                        out_messages.push(Message::QuickReply(QuickReplyMessage::ConfirmDelete {
                            image_only: confirm.has_file && image_only_checked,
                        }));
                    }

                    if confirm.has_file && ui_toolbar_button(ui, "File Only", &p).clicked() {
                        mark_card_pointer_consumed(ui.ctx());
                        out_messages.push(Message::QuickReply(QuickReplyMessage::ConfirmDelete {
                            image_only: true,
                        }));
                    }
                }

                if ui_toolbar_button(ui, "Cancel", &p).clicked() {
                    mark_card_pointer_consumed(ui.ctx());
                    ui.ctx().data_mut(|d| d.remove_temp::<bool>(toggle_slot));
                    out_messages.push(Message::QuickReply(QuickReplyMessage::CancelDelete));
                }

                if let Some(ref err) = confirm.error {
                    ui.label(RichText::new(format!("⚠ {err}")).size(11.0).color(p.danger));
                }
            });
        });

    if bar_resp.response.hovered()
        && ui
            .ctx()
            .input(|i| i.pointer.button_pressed(egui::PointerButton::Primary))
    {
        mark_card_pointer_consumed(ui.ctx());
    }
}

/// Builds a syntax-highlighted [`egui::text::LayoutJob`] for the Quick Reply Edit-mode
/// `TextEdit::multiline`, preserving every byte of `text` verbatim so cursor/selection indices
/// remain exact while coloring `>>quote` (`QuoteLink`), `>>quote (You)` (`accent_orange`), URLs
/// (`accent`), `>greentext` (`accent_green`), `<pinktext`, `==redtext==`, `[spoiler]`, `[code]`,
/// and `/roll` identically to the `iced` Quick Reply editor.
fn build_egui_quick_reply_editor_layout_job(
    text: &str,
    wrap_width: f32,
    p: &AppPalette,
    font_id: &egui::FontId,
) -> egui::text::LayoutJob {
    use crate::model::api::post::{CommentToken, RichCommentStyle, tokenize_rich_line};

    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;
    job.keep_trailing_whitespace = true;
    let quote_col = scry_egui::rich_quote_link_color(p);
    let pink_col = scry_egui::rich_pinktext_color(p);
    let code_col = scry_egui::rich_code_text_color(p);

    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        let mut cursor = 0usize;
        for span in tokenize_rich_line(line) {
            if span.range.end <= cursor {
                continue;
            }
            let seg_start = span.range.start.max(cursor);
            if seg_start > cursor
                && let Some(gap) = line.get(cursor..seg_start)
            {
                job.append(
                    gap,
                    0.0,
                    egui::TextFormat::simple(font_id.clone(), p.text_primary),
                );
            }
            if let Some(seg) = line.get(seg_start..span.range.end) {
                let color = match &span.token {
                    CommentToken::Quote { text: q, .. } => {
                        if crate::model::api::is_you_quote_text(q) {
                            p.accent_orange
                        } else {
                            quote_col
                        }
                    }
                    CommentToken::Url { .. } => p.accent,
                    CommentToken::Text(_) => match span.style {
                        RichCommentStyle::Normal => p.text_primary,
                        RichCommentStyle::Greentext => p.accent_green,
                        RichCommentStyle::Pinktext => pink_col,
                        RichCommentStyle::Redtext => p.danger,
                        RichCommentStyle::Spoiler => p.text_muted,
                        RichCommentStyle::Code => code_col,
                        RichCommentStyle::DiceRoll => p.accent_orange,
                    },
                };
                job.append(seg, 0.0, egui::TextFormat::simple(font_id.clone(), color));
                cursor = span.range.end;
            }
        }
        if cursor < line.len()
            && let Some(tail) = line.get(cursor..)
        {
            job.append(
                tail,
                0.0,
                egui::TextFormat::simple(font_id.clone(), p.text_primary),
            );
        }
        if lines.peek().is_some() {
            job.append(
                "\n",
                0.0,
                egui::TextFormat::simple(font_id.clone(), p.text_primary),
            );
        }
    }
    if job.sections.is_empty() {
        job.append(
            "",
            0.0,
            egui::TextFormat::simple(font_id.clone(), p.text_primary),
        );
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egui_quick_reply_editor_layouter_preserves_text_and_highlights_quotes_and_urls() {
        let p = scry_egui::theme::resolve_palette("tokyo_night", None);
        let font = egui::FontId::proportional(13.0);

        // Empty text still emits a 0..0 section carrying font_id and keeps trailing whitespace.
        let empty_job = build_egui_quick_reply_editor_layout_job("", 400.0, &p, &font);
        assert_eq!(empty_job.text, "");
        assert_eq!(empty_job.sections.len(), 1);
        assert!(empty_job.keep_trailing_whitespace);

        // Multi-line + CRLF + multi-byte UTF-8 + (You) + rich markup preserves every byte verbatim.
        let input = ">greentext 日本語\r\n<pinktext\nSee >>12345 and >>99999 (You) at https://example.org ==red== [code]x[/code]\n";
        let job = build_egui_quick_reply_editor_layout_job(input, 400.0, &p, &font);
        assert_eq!(job.text, input);
        assert!(job.keep_trailing_whitespace);

        let quote_col = scry_egui::rich_quote_link_color(&p);
        assert_ne!(quote_col, p.accent);
        let slice_of = |r: &std::ops::Range<egui::text::ByteIndex>| {
            job.text.get(r.start.0..r.end.0)
        };
        assert!(
            job.sections.iter().any(|s| {
                slice_of(&s.byte_range).is_some_and(|t| t.starts_with(">greentext 日本語"))
                    && s.format.color == p.accent_green
            }),
            "Expected greentext colored in accent_green"
        );
        assert!(
            job.sections.iter().any(|s| {
                slice_of(&s.byte_range) == Some("<pinktext")
                    && s.format.color == scry_egui::rich_pinktext_color(&p)
            }),
            "Expected pinktext colored in rich_pinktext_color"
        );
        assert!(
            job.sections.iter().any(|s| {
                slice_of(&s.byte_range) == Some(">>12345")
                    && s.format.color == quote_col
            }),
            "Expected >>12345 colored in rich_quote_link_color"
        );
        assert!(
            job.sections.iter().any(|s| {
                slice_of(&s.byte_range) == Some(">>99999 (You)")
                    && s.format.color == p.accent_orange
            }),
            "Expected >>99999 (You) colored in accent_orange"
        );
        assert!(
            job.sections.iter().any(|s| {
                slice_of(&s.byte_range) == Some("https://example.org")
                    && s.format.color == p.accent
            }),
            "Expected URL colored in accent"
        );
        assert!(
            job.sections.iter().any(|s| {
                slice_of(&s.byte_range) == Some("==red==") && s.format.color == p.danger
            }),
            "Expected ==red== colored in danger"
        );
        assert!(
            job.sections.iter().any(|s| {
                slice_of(&s.byte_range) == Some("[code]x[/code]")
                    && s.format.color == scry_egui::rich_code_text_color(&p)
            }),
            "Expected [code]x[/code] colored in rich_code_text_color"
        );
    }
}
