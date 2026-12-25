use std::collections::HashSet;

use scry_core::{TabId, TabViewCache};
use scry_egui::{
    AppPalette, EguiPanelMeta, EguiScrollSurface, EguiViewContext, IntoRegisteredPlugin,
    PluginSnapshot, PluginView, RegisteredPluginBundle, ScrollIntent, contrast_text_on_highlight,
};
use scry_plugin_sdk::MediaStore;
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke, TextEdit};

use crate::{NoteTabState, NotesCore, NotesMessage, NotesRoute, QUICK_NOTE_PANEL_KEY};

use scry_core::scaled_font_pt;

#[derive(Debug, Default)]
struct NotesEguiTabCache {
    scroll: EguiScrollSurface,
}

/// Idiomatic `egui` [`PluginView`] implementation for [`NotesCore`], compiled under feature `"egui"`.
#[derive(Debug, Default)]
pub struct NotesEguiView {
    tabs: TabViewCache<NotesEguiTabCache>,
}

impl NotesEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the vertical scroll offset (`scroll_y`) of `tab_id`'s note scroll area, if rendered.
    pub fn scroll_y(&self, tab_id: TabId) -> Option<f32> {
        self.tabs.get(tab_id).map(|t| t.scroll.scroll_y)
    }

    /// Returns the active middle-click auto-scroll origin for `tab_id`, if active.
    pub fn autoscroll_origin(&self, tab_id: TabId) -> Option<egui::Pos2> {
        self.tabs.get(tab_id).and_then(|t| t.scroll.autoscroll.origin())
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
        let para_pt = scaled_font_pt(14.0, font_scale);
        let link_label_pt = scaled_font_pt(13.0, font_scale);
        let link_btn_pt = scaled_font_pt(12.0, font_scale);
        let input_pt = scaled_font_pt(13.0, font_scale);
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
                let tb_sz = scry_egui::ui_chrome_font_sizes(ui);
                let (tb_title_pt, tb_pill_pt) = (tb_sz.body, tb_sz.small);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("📝 {title_str}"))
                            .size(tb_title_pt)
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
                                    RichText::new(pill).size(tb_pill_pt).color(p.text_secondary),
                                );
                            });
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let scratch_open = snap.is_panel_open(QUICK_NOTE_PANEL_KEY);
                        if scry_egui::icons::egui_toolbar_icon_toggle_button(
                            ui,
                            scry_core::IconId::NoteSticky,
                            "Scratchpad",
                            scratch_open,
                            &p,
                        )
                        .clicked()
                        {
                            emit(NotesMessage::ToggleScratchpad);
                        }
                    });
                });
            });

        let query = ctx.search.map(|s| s.query.as_str()).unwrap_or("");
        let highlight_on = ctx.search.map(|s| s.highlight_enabled).unwrap_or(true);
        let search_matcher = if highlight_on {
            scry_plugin_sdk::CompiledTextMatcher::compile_search(query)
        } else {
            scry_plugin_sdk::CompiledTextMatcher::empty()
        };
        let matches = core.matching_indices_for_slug(&route.slug, ctx.is_private, query);
        let current_match = snap
            .tab(tab_id)
            .map(|t| t.search_cursor)
            .and_then(|idx| matches.get(idx).copied());

        let tab_cache = self.tabs.get_or_default(tab_id, ctx.is_private);
        let _ = tab_cache.scroll.show(
            ui,
            ("notes_plugin_scroll", tab_id),
            ctx.smooth_keyboard_scrolling,
            ctx.scroll.focus_alignment,
            &p,
            |ui, scroll_plan| {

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
                                    for (idx, (label, url)) in d.cross_links.iter().enumerate() {
                                        if let Some(badge) = ctx
                                            .hint_mode
                                            .and_then(|hm| hm.badge_for(&format!("notes:link:{idx}")))
                                        {
                                            scry_egui::hint_mode::ui_inline_hint_badge(
                                                ui, badge, &p,
                                            );
                                        }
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
            },
        );
        let new_y = tab_cache.scroll.scroll_y;
        let saved_y = snap.tabs.get(tab_id).map(|t| t.scroll_y).unwrap_or(0.0);
        if (new_y - saved_y).abs() > 2.0 || (new_y == 0.0 && saved_y > 0.0) {
            emit(NotesMessage::Scrolled(tab_id, new_y));
        }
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

        let ctrl_pt = scry_egui::ui_chrome_font_sizes(ui).control;
        ui.label(
            RichText::new("Scratchpad persists across tab switches until committed or cleared.")
                .size(ctrl_pt)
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
        let is_priv = self.tabs.is_private(intent.tab_id);
        let tab = self.tabs.get_or_default(intent.tab_id, is_priv);
        tab.scroll.push_op(intent.op.clone());
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        if let Some(tab) = self.tabs.get_mut(tab_id) {
            tab.scroll.cancel_autoscroll();
            tab.scroll.clear_pending_ops();
        }
        self.tabs.stash(tab_id, is_private);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.tabs.remove(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.tabs.reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.tabs.prune_closed(retained_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.tabs.purge_all_private();
    }
}
