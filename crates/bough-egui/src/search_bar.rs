//! Bottom in-page search bar (`egui::Panel::bottom`, opened via `Ctrl+f` or `/`).

use bough_core::{matching_feed_item_indices, sort_feed_items_chronologically};
use bough_runtime::{PluginEvent, RuntimeWindowId, SearchStatus};
use egui::{Align, Id, Layout, RichText, TextEdit};

use crate::input::focus_and_select_all_text_edit;
use crate::shell::BrowserShell;
use crate::theme::{AppPalette, contrast_text_on_highlight};

pub fn bottom_search_input_id(wid: RuntimeWindowId) -> Id {
    Id::unique(("bough_bottom_search_input", wid))
}

pub fn ui_search_bar_for_window(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    palette: &AppPalette,
) {
    let p = *palette;
    let Some(active_id) = shell.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
        return;
    };

    let request_focus = shell
        .chrome
        .get_mut(&wid)
        .map(|c| std::mem::take(&mut c.pending_focus_search))
        .unwrap_or(false);

    let entry = shell.search_states.entry(active_id).or_default();
    let prev_query = entry.query.clone();
    let mut query_draft = prev_query.clone();
    let mut highlight_on = entry.highlight_enabled;

    let search_status = compute_window_search_status(shell, wid, active_id, &prev_query);

    let mut do_next = false;
    let mut do_prev = false;
    let mut do_toggle_highlight = false;
    let mut do_close = false;
    let mut submitted_enter = false;

    let input_id = bottom_search_input_id(wid);
    let (body_pt, ctrl_pt, _, _) = crate::theme::ui_chrome_font_sizes(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(RichText::new("🔍").size(body_pt).color(p.text_muted));

        let edit_resp = ui.add(
            TextEdit::singleline(&mut query_draft)
                .id(input_id)
                .font(egui::FontId::proportional(ctrl_pt))
                .hint_text("Search")
                .desired_width(260.0),
        );
        if request_focus {
            let len = query_draft.chars().count();
            focus_and_select_all_text_edit(ui.ctx(), input_id, len);
        }
        if edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            if ui.input(|i| i.modifiers.shift) {
                do_prev = true;
            } else {
                do_next = true;
                submitted_enter = true;
            }
        }

        let indicator_str = if query_draft.trim().is_empty() {
            String::new()
        } else if search_status.match_count == 0 {
            "No matches".to_string()
        } else if let Some(idx) = search_status.current_match_idx {
            format!("{}/{}", idx + 1, search_status.match_count)
        } else {
            format!("0/{}", search_status.match_count)
        };
        let ind_color = if search_status.match_count == 0 && !query_draft.trim().is_empty() {
            p.danger
        } else {
            p.text_secondary
        };
        ui.label(RichText::new(indicator_str).size(ctrl_pt).color(ind_color));

        if ui.small_button("▲").on_hover_text("Previous match").clicked() {
            do_prev = true;
        }
        if ui.small_button("▼").on_hover_text("Next match").clicked() {
            do_next = true;
        }

        let hl_label = if highlight_on {
            "Highlight [ON]"
        } else {
            "Highlight [OFF]"
        };
        let hl_btn = if highlight_on {
            egui::Button::new(
                RichText::new(hl_label)
                    .size(ctrl_pt)
                    .color(contrast_text_on_highlight(&p)),
            )
            .fill(p.match_highlight)
        } else {
            egui::Button::new(RichText::new(hl_label).size(ctrl_pt).color(p.text_primary))
        };
        if ui.add(hl_btn).clicked() {
            do_toggle_highlight = true;
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .small_button(RichText::new("✕").color(p.text_muted))
                .on_hover_text("Close search bar")
                .clicked()
            {
                do_close = true;
            }
        });
    });

    if query_draft != prev_query {
        shell.search_states.entry(active_id).or_default().query = query_draft.clone();
        if let Some(pid) = shell
            .workspace
            .window(wid)
            .and_then(|w| shell.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string)
        {
            let ctx = shell.make_plugin_update_ctx(Some(wid));
            let out = shell.router.dispatch_event(
                &shell.workspace,
                &pid,
                ctx,
                &mut shell.media,
                PluginEvent::SearchQueryChanged {
                    tab_id: active_id,
                    query: query_draft,
                },
            );
            shell.apply_plugin_outcome(Some(&pid), out);
        }
    }

    if do_toggle_highlight {
        highlight_on = !highlight_on;
        shell
            .search_states
            .entry(active_id)
            .or_default()
            .highlight_enabled = highlight_on;
        if let Some(pid) = shell
            .workspace
            .window(wid)
            .and_then(|w| shell.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string)
        {
            let ctx = shell.make_plugin_update_ctx(Some(wid));
            let out = shell.router.dispatch_event(
                &shell.workspace,
                &pid,
                ctx,
                &mut shell.media,
                PluginEvent::SearchToggleHighlight {
                    tab_id: active_id,
                    enabled: highlight_on,
                },
            );
            shell.apply_plugin_outcome(Some(&pid), out);
        }
    }

    if do_next {
        shell.step_search(true);
        if submitted_enter {
            shell.pending_unfocus = true;
        }
    } else if do_prev {
        shell.step_search(false);
    }

    if do_close {
        shell.close_search(wid);
    }
}

fn compute_window_search_status(
    shell: &BrowserShell,
    wid: RuntimeWindowId,
    active_id: bough_core::TabId,
    query: &str,
) -> SearchStatus {
    if query.trim().is_empty() {
        return SearchStatus::default();
    }
    let Some(win) = shell.workspace.window(wid) else {
        return SearchStatus::default();
    };
    if let Some(pid) = shell.active_plugin_for_tree(win.tab_tree()) {
        return shell
            .router
            .search_status(&shell.workspace, pid, active_id, query, &shell.media);
    }
    if win
        .tab_tree()
        .nodes
        .get(&active_id)
        .is_some_and(|n| n.is_container())
    {
        let (mut items, _) = shell.router.collect_feed_items(
            &shell.workspace,
            win.tab_tree(),
            active_id,
            &shell.media,
            &shell.settings,
            shell.settings.profile().is_standalone,
        );
        sort_feed_items_chronologically(&mut items, shell.settings.unified_feed_newest_first);
        let hits = matching_feed_item_indices(&items, query);
        let cur_idx = shell
            .unified_feed_focused_idx(active_id)
            .and_then(|f| hits.iter().position(|&i| i == f))
            .or((!hits.is_empty()).then_some(0));
        return SearchStatus {
            match_count: hits.len(),
            current_match_idx: cur_idx,
        };
    }
    SearchStatus::default()
}
