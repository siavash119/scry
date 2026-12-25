//! Bottom in-page search bar (`egui::Panel::bottom`, opened via `Ctrl+f` or `/`).

use scry_runtime::{RuntimeWindowId, SearchStatus, ShellAction};
use egui::{Align, Id, Layout, RichText, TextEdit};

use crate::input::focus_and_select_all_text_edit;
use crate::shell::BrowserShell;
use crate::theme::{AppPalette, contrast_text_on_highlight};

pub fn bottom_search_input_id(wid: RuntimeWindowId) -> Id {
    Id::unique(("scry_bottom_search_input", wid))
}

pub fn ui_search_bar_for_window(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    palette: &AppPalette,
) {
    let p = *palette;
    let Some(active_id) = shell
        .core
        .workspace()
        .window(wid)
        .and_then(|w| w.active_tab_id())
    else {
        return;
    };

    let request_focus = std::mem::take(&mut shell.core.window_chrome_mut(wid).pending_focus_search);

    let entry = shell.core.search_states_mut().entry(active_id).or_default();
    let prev_query = entry.query.clone();
    let mut query_draft = prev_query.clone();
    let highlight_on = entry.highlight_enabled;

    let search_status = compute_window_search_status(shell, wid, active_id, &prev_query);

    let mut do_next = false;
    let mut do_prev = false;
    let mut do_toggle_highlight = false;
    let mut do_close = false;
    let mut submitted_enter = false;

    let input_id = bottom_search_input_id(wid);
    let sz = crate::theme::ui_chrome_font_sizes(ui);
    let (body_pt, ctrl_pt) = (sz.body, sz.control);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        crate::icons::egui_icon(ui, scry_core::IconId::MagnifyingGlass, body_pt, p.text_muted);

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
        let ind_w = crate::toolbar::scaled_egui_toolbar_width(82.0, ctrl_pt);
        let ind_h = (ctrl_pt + 8.0).max(20.0);
        let icon_pt = (ctrl_pt - 1.0).max(8.0);
        let hl_w = crate::toolbar::scaled_egui_toolbar_width(98.0, ctrl_pt);
        ui.allocate_ui_with_layout(
            egui::vec2(ind_w, ind_h),
            Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                ui.label(RichText::new(indicator_str).size(ctrl_pt).color(ind_color));
            },
        );

        if crate::icons::egui_toolbar_icon_button(
            ui,
            scry_core::IconId::ChevronUp,
            icon_pt,
            &p,
            None,
            "Previous match",
        )
        .clicked()
        {
            do_prev = true;
        }
        if crate::icons::egui_toolbar_icon_button(
            ui,
            scry_core::IconId::ChevronDown,
            icon_pt,
            &p,
            None,
            "Next match",
        )
        .clicked()
        {
            do_next = true;
        }

        let hl_label = if highlight_on {
            "Highlight [ON]"
        } else {
            "Highlight [OFF]"
        };
        let hl_clicked = if highlight_on {
            let hl_btn = egui::Button::new(
                RichText::new(hl_label)
                    .size(ctrl_pt)
                    .color(contrast_text_on_highlight(&p)),
            )
            .wrap_mode(egui::TextWrapMode::Extend)
            .fill(p.match_highlight)
            .stroke(egui::Stroke::new(1.0, p.match_highlight))
            .corner_radius(egui::CornerRadius::same(4));
            crate::toolbar::add_styled_control_button(ui, hl_btn, true, hl_w, ctrl_pt).clicked()
        } else {
            crate::toolbar::ui_toolbar_toggle_button_sized(ui, hl_label, false, hl_w, &p).clicked()
        };
        if hl_clicked {
            do_toggle_highlight = true;
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if crate::icons::egui_ghost_icon_button(
                ui,
                scry_core::IconId::Xmark,
                ctrl_pt,
                &p,
                None,
                "Close search bar",
            )
            .clicked()
            {
                do_close = true;
            }
        });
    });

    if query_draft != prev_query {
        let _ = shell.dispatch_shell(ShellAction::SearchQueryChanged {
            window_id: wid,
            query: query_draft,
        });
    }

    if do_toggle_highlight {
        let _ = shell.dispatch_shell(ShellAction::SearchToggleHighlight { window_id: wid });
    }

    if do_next {
        let _ = shell.dispatch_shell(ShellAction::SearchStep {
            window_id: Some(wid),
            forward: true,
        });
        if submitted_enter {
            shell.pending_unfocus = true;
        }
    } else if do_prev {
        let _ = shell.dispatch_shell(ShellAction::SearchStep {
            window_id: Some(wid),
            forward: false,
        });
    }

    if do_close {
        let _ = shell.dispatch_shell(ShellAction::SearchClose { window_id: wid });
    }
}

fn compute_window_search_status(
    shell: &BrowserShell,
    wid: RuntimeWindowId,
    active_id: scry_core::TabId,
    query: &str,
) -> SearchStatus {
    if query.trim().is_empty() {
        return SearchStatus::default();
    }
    let Some(win) = shell.core.workspace().window(wid) else {
        return SearchStatus::default();
    };
    if let Some(pid) = shell.active_plugin_for_tree(win.tab_tree()) {
        return shell.core.router().search_status(
            shell.core.workspace(),
            pid,
            active_id,
            query,
            shell.core.media_store(),
        );
    }
    if win
        .tab_tree()
        .nodes
        .get(&active_id)
        .is_some_and(|n| n.is_container())
    {
        let hits = shell
            .core
            .unified_feed_search_matches(Some(wid), active_id, query);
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
