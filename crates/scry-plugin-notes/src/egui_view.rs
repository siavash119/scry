use std::collections::{HashMap, HashSet};

use scry_core::TabId;
use scry_egui::{
    AppPalette, EguiPanelMeta, EguiViewContext, IntoRegisteredPlugin, MiddleClickAutoScroll,
    PluginSnapshot, PluginView, RegisteredPluginBundle, ScrollIntent, contrast_text_on_highlight,
};
use scry_runtime::{MediaStore, ScrollOp};
use egui::{
    Align, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Stroke, TextEdit,
};

use crate::{NoteTabState, NotesCore, NotesMessage, NotesRoute, QUICK_NOTE_PANEL_KEY};

fn scaled_pt(base: f32, font_scale: f32) -> f32 {
    (base * font_scale).clamp(8.0, 48.0)
}

/// Idiomatic `egui` [`PluginView`] implementation for [`NotesCore`], compiled under feature `"egui"`.
#[derive(Debug, Default)]
pub struct NotesEguiView {
    pending_scrolls: HashMap<TabId, ScrollOp>,
    scroll_states: HashMap<TabId, (f32, MiddleClickAutoScroll)>,
}

impl NotesEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the vertical scroll offset (`scroll_y`) of `tab_id`'s note scroll area, if rendered.
    pub fn scroll_y(&self, tab_id: TabId) -> Option<f32> {
        self.scroll_states.get(&tab_id).map(|(y, _)| *y)
    }

    /// Returns the active middle-click auto-scroll origin for `tab_id`, if active.
    pub fn autoscroll_origin(&self, tab_id: TabId) -> Option<egui::Pos2> {
        self.scroll_states
            .get(&tab_id)
            .and_then(|(_, auto)| auto.origin())
    }
}

impl IntoRegisteredPlugin for NotesCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, NotesEguiView::new())
    }
}

impl PluginView<NotesCore> for NotesEguiView {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &NotesCore,
        tab_id: TabId,
        route: &NotesRoute,
        snap: PluginSnapshot<'_, NotesRoute, NoteTabState, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(NotesMessage),
    ) {
        let p = ctx.palette;
        let font_scale = scry_core::post_font_scale(ctx.post_font_size);
        let title_pt = scaled_pt(15.0, font_scale);
        let meta_pt = scaled_pt(11.0, font_scale);
        let para_pt = scaled_pt(14.0, font_scale);
        let link_label_pt = scaled_pt(13.0, font_scale);
        let link_btn_pt = scaled_pt(12.0, font_scale);
        let input_pt = scaled_pt(13.0, font_scale);
        let doc = core.get_note(&route.slug, ctx.is_private);
        let title_str = doc
            .map(|d| d.title.clone())
            .unwrap_or_else(|| format!("Note: {}", route.slug));

        // Top Note Toolbar
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("📝 {title_str}"))
                            .size(title_pt)
                            .strong()
                            .color(p.text_primary),
                    );
                    for pill in core.note_toolbar_pills(doc) {
                        Frame::NONE
                            .fill(p.bg_input)
                            .stroke(Stroke::new(1.0, p.border_subtle))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(7, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(pill).size(meta_pt).color(p.text_secondary),
                                );
                            });
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let scratch_open = snap.is_panel_open(QUICK_NOTE_PANEL_KEY);
                        let lbl = if scratch_open {
                            RichText::new("📝 Scratchpad").color(p.accent).strong()
                        } else {
                            RichText::new("📝 Scratchpad").color(p.text_primary)
                        };
                        if ui.button(lbl).clicked() {
                            emit(NotesMessage::ToggleScratchpad);
                        }
                    });
                });
            });

        let query = ctx.search.map(|s| s.query.as_str()).unwrap_or("");
        let highlight_on = ctx.search.map(|s| s.highlight_enabled).unwrap_or(true);
        let search_matcher = if highlight_on {
            scry_runtime::CompiledTextMatcher::compile_search(query)
        } else {
            scry_runtime::CompiledTextMatcher::empty()
        };
        let matches = core.matching_indices_for_slug(&route.slug, ctx.is_private, query);
        let current_match = snap
            .tab(tab_id)
            .map(|t| t.search_cursor)
            .and_then(|idx| matches.get(idx).copied());

        let pending_op = self.pending_scrolls.remove(&tab_id);
        let smooth_kb = ctx.smooth_keyboard_scrolling;
        let scroll_id_salt = ("notes_plugin_scroll", tab_id);
        let scroll_id = ui.make_persistent_id(scroll_id_salt);
        let known_max_y = scry_egui::load_known_max_scroll_y(ui.ctx(), scroll_id);
        let mut scroll_area = ScrollArea::vertical()
            .id_salt(scroll_id_salt)
            .animated(smooth_kb)
            .auto_shrink([false, false]);
        let cur_y = self
            .scroll_states
            .get(&tab_id)
            .map_or(0.0, |(y, _)| *y);
        let mut scroll_plan = scry_egui::NonVirtualScrollPlan::new(cur_y, known_max_y, None);
        if let Some(ref op) = pending_op {
            scroll_plan.apply_op(op, smooth_kb);
        }
        if let Some(y) = scroll_plan.override_y {
            scroll_area = scroll_area.vertical_scroll_offset(y);
        }

        let (scroll_y, autoscroll) = self.scroll_states.entry(tab_id).or_default();
        let sa_out = autoscroll.show_scroll_area(
            ui,
            scroll_area,
            pending_op.is_some(),
            scroll_y,
            &p,
            |ui| {
                scroll_plan.begin_content(ui);

                Frame::NONE
                    .inner_margin(Margin::symmetric(20, 16))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;

                        if let Some(d) = doc {
                            for (idx, para) in d.paragraphs.iter().enumerate() {
                                let is_curr = highlight_on && current_match == Some(idx);
                                let is_hit = highlight_on && matches.contains(&idx);
                                let fill = if is_hit { p.bg_card_hover } else { p.bg_card };
                                let border_stroke = if is_curr {
                                    Stroke::new(2.0, p.match_highlight)
                                } else {
                                    Stroke::new(1.0, p.border_color)
                                };
                                let fg = p.text_primary;

                                let resp = Frame::NONE
                                    .fill(fill)
                                    .stroke(border_stroke)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(14, 10))
                                    .show(ui, |ui| {
                                        ui.set_min_width((ui.available_width() - 2.0).max(80.0));
                                        let ranges = if is_hit {
                                            search_matcher.find_ranges(para)
                                        } else {
                                            Vec::new()
                                        };
                                        if !ranges.is_empty() {
                                            let mut job = egui::text::LayoutJob::default();
                                            let font_id = egui::FontId::proportional(para_pt);
                                            let line_height =
                                                Some(scry_egui::body_line_height(para_pt));
                                            let base_fmt = egui::TextFormat {
                                                font_id: font_id.clone(),
                                                color: fg,
                                                line_height,
                                                ..Default::default()
                                            };
                                            let hl_fmt = egui::TextFormat {
                                                font_id,
                                                color: contrast_text_on_highlight(&p),
                                                background: p.match_highlight,
                                                line_height,
                                                ..Default::default()
                                            };
                                            let mut cursor = 0usize;
                                            for r in ranges {
                                                if r.start > cursor {
                                                    job.append(&para[cursor..r.start], 0.0, base_fmt.clone());
                                                }
                                                job.append(&para[r.start..r.end], 0.0, hl_fmt.clone());
                                                cursor = r.end;
                                            }
                                            if cursor < para.len() {
                                                job.append(&para[cursor..], 0.0, base_fmt);
                                            }
                                            ui.add(egui::Label::new(job).selectable(true));
                                        } else {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(para)
                                                        .size(para_pt)
                                                        .line_height(Some(
                                                            scry_egui::body_line_height(para_pt),
                                                        ))
                                                        .color(fg),
                                                )
                                                .selectable(true),
                                            );
                                        }
                                    });

                                if scroll_plan.target_sub_path(idx as u64).is_some() {
                                    scroll_plan.record_aligned_rect(resp.response.rect);
                                }
                            }

                            if !d.cross_links.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(
                                        RichText::new("Links:")
                                            .size(link_label_pt)
                                            .color(p.text_secondary),
                                    );
                                    for (label, url) in &d.cross_links {
                                        if ui
                                            .button(RichText::new(label).size(link_btn_pt))
                                            .clicked()
                                        {
                                            emit(NotesMessage::OpenCrossLink(url.clone()));
                                        }
                                    }
                                });
                            }
                        }

                        ui.add_space(6.0);

                        let prev_draft = snap
                            .tab(tab_id)
                            .map(|t| t.draft.clone())
                            .unwrap_or_default();
                        let mut draft_val = prev_draft.clone();
                        let mut do_append = false;

                        ui.horizontal(|ui| {
                            let avail = (ui.available_width() - 80.0).max(120.0);
                            let resp = ui.add(
                                TextEdit::singleline(&mut draft_val)
                                    .id(egui::Id::unique(("notes_draft_input", tab_id)))
                                    .font(egui::FontId::proportional(input_pt))
                                    .hint_text("Add paragraph to note...")
                                    .desired_width(avail),
                            );
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                do_append = true;
                            }
                            if ui
                                .button(RichText::new("Append").size(link_btn_pt))
                                .clicked()
                            {
                                do_append = true;
                            }
                        });

                        if draft_val != prev_draft {
                            emit(NotesMessage::DraftChanged(tab_id, draft_val));
                        }
                        if do_append {
                            emit(NotesMessage::AppendParagraph(tab_id));
                        }
                    });
                scroll_plan.end_content(ui, smooth_kb);
            },
        );
        scry_egui::store_known_max_scroll_y(
            ui.ctx(),
            sa_out.id,
            sa_out.content_size.y,
            sa_out.inner_rect.height(),
        );
    }

    fn panel_meta(
        &self,
        _core: &NotesCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'_, NotesRoute, NoteTabState, MediaStore>,
    ) -> Option<EguiPanelMeta> {
        if panel_key != QUICK_NOTE_PANEL_KEY {
            return None;
        }
        let target_label = match target_tab.and_then(|tid| snap.route(tid).map(|r| r.slug.as_str()))
        {
            Some(slug) => format!("Target: notes://{slug}"),
            None => "No active note tab".to_string(),
        };
        Some(
            EguiPanelMeta::new("📝 Quick Note Scratchpad")
                .with_badge(target_label)
                .with_min_size(300.0, 170.0),
        )
    }

    fn ui_panel(
        &mut self,
        ui: &mut egui::Ui,
        core: &NotesCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'_, NotesRoute, NoteTabState, MediaStore>,
        palette: &AppPalette,
        _is_detached: bool,
        emit: &mut dyn FnMut(NotesMessage),
    ) -> Option<EguiPanelMeta> {
        let meta = self.panel_meta(core, panel_key, target_tab, snap)?;
        let p = *palette;

        ui.label(
            RichText::new("Scratchpad persists across tab switches until committed or cleared.")
                .size(12.0)
                .color(p.text_muted),
        );
        ui.add_space(6.0);

        let mut draft = core.scratchpad_draft.clone();
        let mut do_commit = false;
        let resp = ui.add(
            TextEdit::singleline(&mut draft)
                .id(egui::Id::unique("notes_scratchpad_input"))
                .hint_text("Jot down a quick thought...")
                .desired_width(ui.available_width().max(120.0)),
        );
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            do_commit = true;
        }
        if draft != core.scratchpad_draft {
            emit(NotesMessage::ScratchpadChanged(draft));
        }

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Append to Note").clicked() {
                do_commit = true;
            }
            if ui.button("Clear").clicked() {
                emit(NotesMessage::ClearScratchpad);
            }
        });

        if do_commit {
            emit(NotesMessage::CommitScratchpadToActiveNote(target_tab));
        }

        Some(meta)
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        if let Some((_, auto)) = self.scroll_states.get_mut(&intent.tab_id) {
            auto.cancel();
        }
        self.pending_scrolls
            .insert(intent.tab_id, intent.op.clone());
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        if is_private {
            self.pending_scrolls.remove(&tab_id);
            self.scroll_states.remove(&tab_id);
        } else if let Some((_, auto)) = self.scroll_states.get_mut(&tab_id) {
            auto.cancel();
        }
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.pending_scrolls.remove(&tab_id);
        self.scroll_states.remove(&tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.pending_scrolls.remove(&tab_id);
        self.scroll_states.remove(&tab_id);
    }

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.pending_scrolls.retain(|tid, _| retained_ids.contains(tid));
        self.scroll_states.retain(|tid, _| retained_ids.contains(tid));
    }

    fn on_all_private_closed(&mut self) {
        self.pending_scrolls.clear();
        self.scroll_states.clear();
    }
}
