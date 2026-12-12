use std::collections::HashSet;

use egui::{CentralPanel, Frame, Margin};
use scry_core::TabId;
use scry_runtime::{LogicalPanelUiAction, RuntimeWindowId, ShellAction};

use crate::dockable_panel::{
    DockablePanelId, DockablePanelState, DockablePanelUiAction, render_panel_chrome_bar,
    show_docked_panel_window,
};
use crate::plugin::EguiPanelMeta;
use crate::theme::{AppPalette, CustomColorsExt, palette_to_visuals};

use super::{
    BrowserShell, enter_shared_tokio_runtime, is_viewport_occluded, read_child_viewport_info,
};

impl BrowserShell {
    pub(super) fn find_detached_panel_by_viewport(&self, vp_id: egui::ViewportId) -> Option<DockablePanelId> {
        let can_detach =
            self.core.capabilities().multi_window && self.core.capabilities().detached_auxiliary_windows;
        if !can_detach {
            return None;
        }
        self.core.dockable_panels().iter().find_map(|(id, st)| {
            if st.is_open && st.is_detached {
                let did = DockablePanelId::from_logical(id);
                (did.viewport_id() == vp_id).then_some(did)
            } else {
                None
            }
        })
    }

    pub fn is_panel_open(&self, plugin_id: &str, panel_key: &str) -> bool {
        self.core
            .dockable_panels()
            .iter()
            .any(|(id, st)| id.plugin_id == plugin_id && id.panel_key == panel_key && st.is_open)
    }


    pub fn handle_dockable_panel_ui_action(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        panel_id: &DockablePanelId,
        action: DockablePanelUiAction,
    ) {
        if let Some(wid) = window_id
            && self.core.workspace().contains_window(wid)
            && self.core.workspace().focused_id() != Some(wid)
        {
            let _ = self.dispatch_shell(ShellAction::FocusWindow(wid));
        }
        let logical_action = match action {
            DockablePanelUiAction::TogglePin => LogicalPanelUiAction::TogglePin,
            DockablePanelUiAction::ToggleCollapse => LogicalPanelUiAction::ToggleCollapse,
            DockablePanelUiAction::ToggleAlwaysOnTop => LogicalPanelUiAction::ToggleAlwaysOnTop,
            DockablePanelUiAction::ToggleDetach => LogicalPanelUiAction::ToggleDetach,
            DockablePanelUiAction::Close => LogicalPanelUiAction::Close,
        };
        let _ = self.dispatch_shell(ShellAction::PanelUi {
            panel_id: panel_id.to_logical(),
            action: logical_action,
        });
    }


    pub(super) fn ui_docked_panels_for_window(
        &mut self,
        ctx: &egui::Context,
        wid: RuntimeWindowId,
        constrain_rect: egui::Rect,
        palette: &AppPalette,
    ) {
        let is_focused_win = self.core.workspace().focused_id() == Some(wid);
        let active_tab = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id());
        let can_detach =
            self.core.capabilities().multi_window && self.core.capabilities().detached_auxiliary_windows;
        let is_standalone = self.core.settings().profile().is_standalone;

        let visible_ids: Vec<(DockablePanelId, Option<TabId>)> = self
            .core
            .dockable_panels()
            .iter()
            .filter_map(|(id, st)| {
                if !st.is_open || (st.is_detached && can_detach) {
                    return None;
                }
                let visible_here = if let Some(tid) = id.tab_id {
                    active_tab == Some(tid)
                } else if let Some(ptid) = st.pinned_tab_id {
                    active_tab == Some(ptid)
                } else {
                    is_focused_win
                };
                if !visible_here {
                    return None;
                }
                let target_tab = id.tab_id.or(st.pinned_tab_id).or(active_tab);
                self.core
                    .router()
                    .is_plugin_panel_active(
                        self.core.workspace(),
                        &id.plugin_id,
                        &id.panel_key,
                        target_tab,
                        self.core.media_store(),
                        self.core.settings(),
                        is_standalone,
                    )
                    .then(|| (DockablePanelId::from_logical(id), target_tab))
            })
            .collect();

        for (panel_id, target_tab) in visible_ids {
            let logical_id = panel_id.to_logical();
            let meta = self
                .views
                .panel_meta(
                    self.core.router(),
                    self.core.workspace(),
                    self.core.media_store(),
                    &panel_id.plugin_id,
                    &panel_id.panel_key,
                    target_tab,
                )
                .unwrap_or_else(|| EguiPanelMeta::new(panel_id.panel_key.clone()));

            let Some(mut state_copy) = self
                .core
                .dockable_panels()
                .get(&logical_id)
                .map(DockablePanelState::from_logical)
            else {
                continue;
            };
            let prev_pos = state_copy.position;
            let prev_w = state_copy.width;
            let prev_h = state_copy.height;

            let mut out_msgs = Vec::new();
            let actions = {
                let core_ref = &self.core;
                let views_mut = &mut self.views;
                show_docked_panel_window(
                    ctx,
                    wid.0,
                    constrain_rect,
                    &panel_id,
                    &mut state_copy,
                    &meta,
                    palette,
                    |body_ui| {
                        let _ = views_mut.ui_plugin_panel(
                            body_ui,
                            core_ref.router(),
                            core_ref.workspace(),
                            core_ref.media_store(),
                            &panel_id.plugin_id,
                            &panel_id.panel_key,
                            target_tab,
                            palette,
                            false,
                            &mut out_msgs,
                        );
                    },
                )
            };

            if let Some(slot) = self.core.dockable_panels_mut().get_mut(&logical_id) {
                slot.min_width = state_copy.min_width;
                slot.min_height = state_copy.min_height;
            }
            if state_copy.position != prev_pos
                && let Some(pos) = state_copy.position
            {
                let _ = self.dispatch_shell(ShellAction::PanelUi {
                    panel_id: logical_id.clone(),
                    action: LogicalPanelUiAction::SetDockedPosition { x: pos.x, y: pos.y },
                });
            }
            if (state_copy.width - prev_w).abs() > 0.5 || (state_copy.height - prev_h).abs() > 0.5 {
                let _ = self.dispatch_shell(ShellAction::PanelUi {
                    panel_id: logical_id,
                    action: LogicalPanelUiAction::Resize {
                        width: state_copy.width,
                        height: state_copy.height,
                    },
                });
            }

            for rmsg in out_msgs {
                let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
            }
            for act in actions {
                self.handle_dockable_panel_ui_action(Some(wid), &panel_id, act);
            }
        }
    }

    pub(super) fn ui_detached_panels(
        &mut self,
        ctx: &egui::Context,
        active_viewports: &mut HashSet<egui::ViewportId>,
    ) {
        let can_detach =
            self.core.capabilities().multi_window && self.core.capabilities().detached_auxiliary_windows;
        if !can_detach {
            return;
        }
        let focused_active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
        let is_standalone = self.core.settings().profile().is_standalone;
        let detached_ids: Vec<(DockablePanelId, Option<TabId>)> = self
            .core
            .dockable_panels()
            .iter()
            .filter_map(|(id, st)| {
                if !st.is_open || !st.is_detached {
                    return None;
                }
                let target_tab = id.tab_id.or(st.pinned_tab_id).or(focused_active_tab);
                self.core
                    .router()
                    .is_plugin_panel_active(
                        self.core.workspace(),
                        &id.plugin_id,
                        &id.panel_key,
                        target_tab,
                        self.core.media_store(),
                        self.core.settings(),
                        is_standalone,
                    )
                    .then(|| (DockablePanelId::from_logical(id), target_tab))
            })
            .collect();

        for (panel_id, target_tab) in detached_ids {
            let logical_id = panel_id.to_logical();
            let meta = self
                .views
                .panel_meta(
                    self.core.router(),
                    self.core.workspace(),
                    self.core.media_store(),
                    &panel_id.plugin_id,
                    &panel_id.panel_key,
                    target_tab,
                )
                .unwrap_or_else(|| EguiPanelMeta::new(panel_id.panel_key.clone()));

            let min_w = meta.min_width.max(160.0);
            let min_h = meta.min_height.max(80.0);
            if let Some(slot) = self.core.dockable_panels_mut().get_mut(&logical_id) {
                slot.min_width = min_w;
                slot.min_height = min_h;
            }
            let Some(st) = self
                .core
                .dockable_panels()
                .get(&logical_id)
                .map(DockablePanelState::from_logical)
            else {
                continue;
            };
            let vp_id = panel_id.viewport_id();
            active_viewports.insert(vp_id);
            let is_initial = self.initialized_viewports.insert(vp_id);

            let p = self
                .core
                .settings()
                .content_colors(Some(&panel_id.plugin_id))
                .to_palette();
            let wm_class = self.core.settings().profile().app_id.clone();
            let wm_instance = meta
                .window_instance
                .clone()
                .unwrap_or_else(|| panel_id.panel_key.clone());
            if is_initial
                && let Some(before) = self
                    .x11_wm_class
                    .snapshot_before_child_viewport(true, ctx.embed_viewports())
            {
                self.pending_x11_wm_snapshots
                    .insert(vp_id, (before, wm_instance.clone(), wm_class.clone()));
            }
            let has_pending_x11 = self.pending_x11_wm_snapshots.contains_key(&vp_id);
            let mut builder = egui::ViewportBuilder::default()
                .with_title(format!(
                    "{} — {}",
                    self.core.settings().profile().app_name,
                    meta.title
                ))
                .with_app_id(&wm_class)
                .with_min_inner_size([min_w, min_h]);
            if is_initial {
                builder = builder.with_inner_size([st.effective_width(), st.effective_height()]);
                if let Some(pos) = st.detached_position {
                    builder = builder.with_position([pos.x, pos.y]);
                }
                if has_pending_x11 {
                    builder = builder.with_visible(false);
                }
            } else if self.x11_wm_class.is_active_x11()
                && !ctx.embed_viewports()
                && !has_pending_x11
            {
                builder = builder.with_visible(true);
            }
            if st.always_on_top {
                builder = builder.with_always_on_top();
            }

            if ctx.embed_viewports() {
                ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                    self.render_detached_panel_viewport_contents(
                        vp_ui, vp_class, &panel_id, vp_id, target_tab, &st, &meta, min_w, min_h,
                        &p,
                    );
                });
            } else if let Some(arc) = self.deferred_self.as_ref().and_then(std::sync::Weak::upgrade)
            {
                let pid_cl = panel_id.clone();
                let st_cl = st.clone();
                let meta_cl = meta.clone();
                ctx.show_viewport_deferred(vp_id, builder, move |vp_ui, vp_class| {
                    let _rt_guard = enter_shared_tokio_runtime();
                    if let Ok(mut sh) = arc.lock() {
                        sh.render_detached_panel_viewport_contents(
                            vp_ui, vp_class, &pid_cl, vp_id, target_tab, &st_cl, &meta_cl, min_w,
                            min_h, &p,
                        );
                    }
                });
            } else if is_viewport_occluded(ctx, vp_id) {
                ctx.show_viewport_deferred(vp_id, builder, |_, _| {});
            } else {
                ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                    self.render_detached_panel_viewport_contents(
                        vp_ui, vp_class, &panel_id, vp_id, target_tab, &st, &meta, min_w, min_h,
                        &p,
                    );
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_detached_panel_viewport_contents(
        &mut self,
        vp_ui: &mut egui::Ui,
        vp_class: egui::ViewportClass,
        panel_id: &DockablePanelId,
        vp_id: egui::ViewportId,
        target_tab: Option<TabId>,
        st: &DockablePanelState,
        meta: &EguiPanelMeta,
        min_w: f32,
        min_h: f32,
        p: &AppPalette,
    ) {
        let vp_ctx = vp_ui.ctx().clone();
        let logical_id = panel_id.to_logical();
        let is_still_detached = self
            .core
            .dockable_panels()
            .get(&logical_id)
            .is_some_and(|s| s.is_open && s.is_detached);
        if !is_still_detached {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            vp_ctx.request_repaint_of(egui::ViewportId::ROOT);
            return;
        }
        if let Some((before, inst, cls)) = self.pending_x11_wm_snapshots.remove(&vp_id) {
            self.x11_wm_class
                .apply_to_new_child_viewport(&before, &inst, &cls);
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            vp_ctx.request_repaint();
        }
        if vp_class == egui::ViewportClass::Immediate {
            self.intercept_child_viewport_input(&vp_ctx, vp_id, vp_class);
        } else {
            self.apply_pending_focus_ops(&vp_ctx);
        }
        let vp_info = read_child_viewport_info(&vp_ctx, vp_id, vp_class);
        let close_req = vp_info.close_requested();
        let synced_size = vp_info
            .inner_rect
            .map(|inner| (inner.width().max(min_w), inner.height().max(min_h)));
        let synced_pos = vp_info.outer_rect.or(vp_info.inner_rect).map(|r| r.min);

        let mut out_msgs = Vec::new();
        let mut actions = Vec::new();
        let mut style = (*vp_ctx.global_style()).clone();
        style.visuals = palette_to_visuals(p);
        CentralPanel::default()
            .frame(Frame::NONE.fill(p.bg_surface).inner_margin(Margin::ZERO))
            .show(vp_ui, |ui| {
                ui.set_style(style);
                ui.spacing_mut().item_spacing.y = 0.0;
                let hdr_resp = Frame::NONE
                    .fill(p.bg_card)
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        render_panel_chrome_bar(ui, panel_id, st, meta, p, &mut actions);
                    });
                let hr = hdr_resp.response.rect;
                ui.painter().line_segment(
                    [egui::pos2(hr.min.x, hr.max.y), egui::pos2(hr.max.x, hr.max.y)],
                    egui::Stroke::new(1.0, p.border_color),
                );
                Frame::NONE
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let core_ref = &self.core;
                        let views_mut = &mut self.views;
                        let _ = views_mut.ui_plugin_panel(
                            ui,
                            core_ref.router(),
                            core_ref.workspace(),
                            core_ref.media_store(),
                            &panel_id.plugin_id,
                            &panel_id.panel_key,
                            target_tab,
                            p,
                            true,
                            &mut out_msgs,
                        );
                    });
            });

        if let Some((nw, nh)) = synced_size
            && ((st.width - nw).abs() > 0.5 || (st.height - nh).abs() > 0.5)
        {
            let _ = self.dispatch_shell(ShellAction::PanelUi {
                panel_id: logical_id.clone(),
                action: LogicalPanelUiAction::Resize {
                    width: nw,
                    height: nh,
                },
            });
        }
        if let Some(npos) = synced_pos {
            let pos_diff = st
                .detached_position
                .is_none_or(|prev| (prev.x - npos.x).abs() > 0.5 || (prev.y - npos.y).abs() > 0.5);
            if pos_diff {
                let _ = self.dispatch_shell(ShellAction::PanelUi {
                    panel_id: logical_id.clone(),
                    action: LogicalPanelUiAction::SetDetachedPosition {
                        x: npos.x,
                        y: npos.y,
                    },
                });
            }
        }

        if close_req {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            actions.push(DockablePanelUiAction::Close);
        }
        for rmsg in out_msgs {
            let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
        }
        let owner_wid = target_tab.and_then(|tid| self.core.workspace().window_containing_tab(tid));
        for act in actions {
            self.handle_dockable_panel_ui_action(owner_wid, panel_id, act);
        }

        // If this detached panel was closed, re-docked, or auto-closed on submit during this
        // frame while the root viewport is in the background, explicitly close this deferred OS
        // viewport and wake the ROOT viewport so no empty zombie window lingers on screen.
        let still_detached_after = self
            .core
            .dockable_panels()
            .get(&logical_id)
            .is_some_and(|s| s.is_open && s.is_detached);
        if !still_detached_after {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            vp_ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    pub fn panel_meta(
        &self,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
    ) -> Option<EguiPanelMeta> {
        self.views.panel_meta(
            self.core.router(),
            self.core.workspace(),
            self.core.media_store(),
            plugin_id,
            panel_key,
            target_tab,
        )
    }
}
