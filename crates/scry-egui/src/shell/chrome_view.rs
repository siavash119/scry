use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use egui::{CentralPanel, CornerRadius, Frame, Margin, Stroke, Vec2};
use scry_core::{ShellTabKind, WindowGeometry};
use scry_runtime::{RuntimeWindowId, ShellAction};

use crate::media::{forget_private_media_keys, set_active_private_rendering_tab};
use crate::plugin::EguiViewContext;
use crate::theme::{AppPalette, palette_to_visuals};

use super::{
    BrowserShell, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH, enter_shared_tokio_runtime,
    is_viewport_occluded, read_child_viewport_info,
};

impl BrowserShell {
    pub(super) fn sync_browser_window_size(&mut self, wid: RuntimeWindowId, width: f32, height: f32) {
        if width < 480.0 || height < 360.0 {
            return;
        }
        let Some((cur_geom, is_priv)) = self
            .core
            .workspace()
            .window(wid)
            .map(|w| (w.geometry, w.is_private_window()))
        else {
            return;
        };
        if (cur_geom.width - width).abs() > 0.5 || (cur_geom.height - height).abs() > 0.5 {
            let new_geom = WindowGeometry {
                width,
                height,
                sidebar_visible: cur_geom.sidebar_visible,
            };
            let fx = self.core.workspace_mut().set_window_geometry(wid, new_geom);
            if fx.session_dirty
                && let Some(json) = self.core.workspace().to_session_json()
            {
                self.core.settings_mut().persist_session_json(&json);
            }
            if !is_priv {
                self.core.settings_mut().save_window_size(width, height);
            }
        }
    }

    pub(super) fn sync_window_content_pane_size(
        &mut self,
        wid: RuntimeWindowId,
        content_width: f32,
        content_height: f32,
    ) {
        if content_width < 80.0 || content_height < 80.0 {
            return;
        }
        let changed = self
            .last_content_sizes
            .get(&wid)
            .is_none_or(|&(pw, ph)| {
                (pw - content_width).abs() > 0.5 || (ph - content_height).abs() > 0.5
            });
        if !changed {
            return;
        }
        self.last_content_sizes
            .insert(wid, (content_width, content_height));
        let Some(geom) = self.core.workspace().window(wid).map(|w| w.geometry) else {
            return;
        };
        let _ = self.dispatch_shell(ShellAction::ResizeWindow {
            window_id: wid,
            width: geom.width,
            height: geom.height,
            content_width,
            content_height,
        });
    }

    pub(crate) fn apply_child_viewport_tray_visibility(
        &self,
        ctx: &egui::Context,
        vp_id: egui::ViewportId,
        mut builder: egui::ViewportBuilder,
        is_initial: bool,
        has_pending_x11: bool,
        restoring_from_tray: bool,
    ) -> egui::ViewportBuilder {
        let hide_in_tray =
            self.core.is_hidden_in_tray() && self.core.is_system_tray_available();
        if is_initial {
            if has_pending_x11 || hide_in_tray {
                builder = builder.with_visible(false);
            }
        } else if hide_in_tray {
            builder = builder.with_visible(false);
        } else if !has_pending_x11
            && (restoring_from_tray
                || (self.x11_wm_class.is_active_x11() && !ctx.embed_viewports()))
        {
            builder = builder.with_visible(true);
        }
        if restoring_from_tray && !has_pending_x11 {
            ctx.send_viewport_cmd_to(vp_id, egui::ViewportCommand::Visible(true));
        }
        builder
    }

    // --- Immediate-Mode Rendering ---

    pub fn ui_root(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        if ctx.input(|i| i.viewport().close_requested())
            && self.core.should_intercept_window_close_to_tray()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            let _ = self.dispatch_shell(ShellAction::HideToTray);
        }

        if self.core.should_intercept_minimize_to_tray()
            && ctx.input(|i| i.viewport().minimized) == Some(true)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            let _ = self.dispatch_shell(ShellAction::HideToTray);
        }

        let mut restoring_from_tray = false;
        if self.core.is_quitting_application() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if std::mem::take(&mut self.pending_tray_hide) {
            let hide_unsupported =
                self.core.tray_hide_strategy() == scry_runtime::TrayHideStrategy::Unsupported;
            if self.core.is_system_tray_available() && !hide_unsupported {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else {
                if hide_unsupported {
                    tracing::warn!(
                        "egui/eframe cannot hide root viewport on Wayland (set_visible(false) is a no-op); use the iced frontend or WINIT_UNIX_BACKEND=x11 for hide-to-tray"
                    );
                    self.core.set_hidden_in_tray(false);
                } else {
                    tracing::warn!("cannot hide to system tray: no host tray service available");
                    let _ = self.core.report_tray_spawn_result(false);
                }
            }
        } else if std::mem::take(&mut self.pending_tray_restore) {
            restoring_from_tray = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }

        if let Some(target_rwid) = self.pending_user_attention.take() {
            let vp_id = self.viewport_id_for_window(target_rwid);
            ctx.send_viewport_cmd_to(
                vp_id,
                egui::ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Informational,
                ),
            );
        }

        let mut upfront_evicted = std::mem::take(&mut self.pending_purged_private_keys);
        upfront_evicted.extend(self.core.media_store().drain_evicted_keys());
        if !upfront_evicted.is_empty() {
            forget_private_media_keys(&ctx, &upfront_evicted);
        }

        self.apply_pending_focus_ops(&ctx);

        let global_p = self.global_palette();
        let ui_font_pt = self.core.settings().shell_settings().ui_font_size;
        let scroll_prefs = self.core.settings().shell_settings().scroll_prefs();
        let mut global_style = (*ctx.global_style()).clone();
        global_style.animation_time = 0.0;
        crate::theme::apply_typography_with_size_to_style(&mut global_style, ui_font_pt);
        global_style.visuals = palette_to_visuals(&global_p);
        crate::theme::apply_scroll_prefs_to_style(&mut global_style, scroll_prefs);
        if *ctx.global_style() != global_style {
            ctx.set_global_style(global_style);
        }

        let mut active_viewports: HashSet<egui::ViewportId> = HashSet::new();

        let all_wids = self.core.workspace().window_ids().to_vec();
        if let Some(&primary_wid) = all_wids.first() {
            let primary_rect = ctx
                .input(|i| i.viewport().inner_rect)
                .unwrap_or_else(|| ctx.content_rect());
            self.sync_browser_window_size(
                primary_wid,
                primary_rect.width(),
                primary_rect.height(),
            );
            self.ui_browser_window(ui, primary_wid);
            let primary_title = self.window_title(primary_wid);
            if self.last_window_titles.get(&primary_wid).map(String::as_str)
                != Some(primary_title.as_str())
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(primary_title.clone()));
                self.last_window_titles.insert(primary_wid, primary_title);
            }
            let cur_icon_variant = self.core.settings().shell_settings().app_icon_variant();
            if self.last_applied_icon_variant != Some(cur_icon_variant) {
                if let Some(icon) = crate::icons::app_window_icon(cur_icon_variant) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(icon)));
                }
                self.last_applied_icon_variant = Some(cur_icon_variant);
            }
        }

        for &sec_wid in all_wids.iter().skip(1) {
            let Some(geom) = self.core.workspace().window(sec_wid).map(|win| win.geometry) else {
                continue;
            };
            let win_title = self.window_title(sec_wid);
            let vp_id = Self::secondary_viewport_id(sec_wid);
            active_viewports.insert(vp_id);
            let is_initial = self.initialized_viewports.insert(vp_id);
            if is_initial {
                self.last_window_titles
                    .insert(sec_wid, win_title.clone());
            }
            let app_id = self.core.settings().profile().app_id.clone();
            if is_initial
                && let Some(before) = self
                    .x11_wm_class
                    .snapshot_before_child_viewport(true, ctx.embed_viewports())
            {
                self.pending_x11_wm_snapshots
                    .insert(vp_id, (before, app_id.clone(), app_id.clone()));
            }
            let has_pending_x11 = self.pending_x11_wm_snapshots.contains_key(&vp_id);
            let mut builder = crate::icons::with_app_icon(
                egui::ViewportBuilder::default()
                    .with_title(win_title)
                    .with_app_id(&app_id)
                    .with_min_inner_size([480.0, 360.0]),
                self.core.settings().shell_settings().app_icon_variant(),
            );
            if is_initial {
                builder = builder.with_inner_size([geom.width.max(480.0), geom.height.max(360.0)]);
            }
            builder = self.apply_child_viewport_tray_visibility(
                &ctx,
                vp_id,
                builder,
                is_initial,
                has_pending_x11,
                restoring_from_tray,
            );

            if ctx.embed_viewports() {
                ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                    self.render_secondary_viewport_contents(vp_ui, vp_class, sec_wid, vp_id);
                });
            } else if let Some(arc) = self.deferred_self.as_ref().and_then(std::sync::Weak::upgrade)
            {
                ctx.show_viewport_deferred(vp_id, builder, move |vp_ui, vp_class| {
                    let _rt_guard = enter_shared_tokio_runtime();
                    if let Ok(mut sh) = arc.lock() {
                        sh.render_secondary_viewport_contents(vp_ui, vp_class, sec_wid, vp_id);
                    }
                });
            } else if is_viewport_occluded(&ctx, vp_id) {
                ctx.show_viewport_deferred(vp_id, builder, |_, _| {});
            } else {
                ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                    self.render_secondary_viewport_contents(vp_ui, vp_class, sec_wid, vp_id);
                });
            }
        }

        self.ui_detached_panels(&ctx, &mut active_viewports, restoring_from_tray);

        if self.is_settings_window_open() {
            self.ui_settings_viewport(&ctx, &mut active_viewports, restoring_from_tray);
        }

        self.initialized_viewports
            .retain(|vp_id| active_viewports.contains(vp_id));
        self.pending_x11_wm_snapshots
            .retain(|vp_id, _| active_viewports.contains(vp_id));
        self.last_window_titles
            .retain(|wid, _| self.core.workspace().contains_window(*wid));
        self.sync_visible_viewports_from_input(&ctx);
    }

    pub(super) fn render_secondary_viewport_contents(
        &mut self,
        vp_ui: &mut egui::Ui,
        vp_class: egui::ViewportClass,
        sec_wid: RuntimeWindowId,
        vp_id: egui::ViewportId,
    ) {
        let vp_ctx = vp_ui.ctx().clone();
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
        if vp_info.close_requested() {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            let _ = self.dispatch_shell(ShellAction::CloseWindow(sec_wid));
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            vp_ctx.request_repaint_of(egui::ViewportId::ROOT);
            return;
        }
        if !self.core.workspace().contains_window(sec_wid) {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            vp_ctx.request_repaint_of(egui::ViewportId::ROOT);
            return;
        }
        if let Some(rect) = vp_info.inner_rect.or_else(|| {
            matches!(
                vp_class,
                egui::ViewportClass::Immediate | egui::ViewportClass::Deferred
            )
            .then(|| vp_ctx.content_rect())
        }) {
            self.sync_browser_window_size(sec_wid, rect.width(), rect.height());
        }
        self.ui_browser_window(vp_ui, sec_wid);
        if !self.core.workspace().contains_window(sec_wid) {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            vp_ctx.request_repaint_of(egui::ViewportId::ROOT);
            return;
        }
        let cur_title = self.window_title(sec_wid);
        if self.last_window_titles.get(&sec_wid).map(String::as_str) != Some(cur_title.as_str()) {
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Title(cur_title.clone()));
            self.last_window_titles.insert(sec_wid, cur_title);
        }
    }

    pub(super) fn ui_browser_window(&mut self, ui: &mut egui::Ui, wid: RuntimeWindowId) {
        let ctx = ui.ctx().clone();
        self.core.media_store().begin_surface_pass(wid.as_u64());
        let sidebar_p = self.sidebar_palette_for_window(wid);
        let content_p = self.content_palette_for_window(wid);

        let dropped_paths: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| {
                    let p = f.path();
                    (!p.as_os_str().is_empty()).then(|| p.to_path_buf())
                })
                .collect()
        });
        for path in dropped_paths {
            let _ = self.dispatch_shell(ShellAction::FileDropped {
                window_id: wid,
                path,
            });
        }

        let sidebar_visible = self
            .core
            .workspace()
            .window(wid)
            .map(|w| w.geometry.sidebar_visible)
            .unwrap_or(true);

        let mut actual_sidebar_w = 0.0;
        if sidebar_visible {
            let mut sb_style = (*ctx.global_style()).clone();
            sb_style.visuals = palette_to_visuals(&sidebar_p);

            let sb_frame = Frame::NONE
                .fill(sidebar_p.bg_surface)
                .stroke(Stroke::new(1.0, sidebar_p.border_subtle))
                .inner_margin(Margin::same(8));

            let sb_id = egui::Id::unique(("scry_sidebar", wid));
            let configured_sb_w = self
                .core
                .settings()
                .sidebar_width
                .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
            let primary_down = ui.input(|i| i.pointer.primary_down());
            let panel_id = ui.make_persistent_id(sb_id);
            if !primary_down
                && !self.sidebar_width_dirty
                && let Some(mut st) = egui::containers::panel::PanelState::load(&ctx, panel_id)
                && (st.outer_rect.width() - configured_sb_w).abs() > 1.0
            {
                st.outer_rect.max.x = st.outer_rect.min.x + configured_sb_w;
                ctx.data_mut(|d| d.insert_persisted(panel_id, st));
            }
            let resp = egui::Panel::left(sb_id)
                .resizable(true)
                .default_size(configured_sb_w)
                .size_range(MIN_SIDEBAR_WIDTH..=MAX_SIDEBAR_WIDTH)
                .frame(sb_frame)
                .show(ui, |sb_ui| {
                    sb_ui.set_style(sb_style);
                    let inner_rect = sb_ui.max_rect();
                    sb_ui.shrink_clip_rect(inner_rect);
                    sb_ui.set_min_size(inner_rect.size());
                    let mut content_ui = sb_ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(inner_rect)
                            .layout(*sb_ui.layout()),
                    );
                    content_ui.set_min_size(inner_rect.size());
                    crate::sidebar::ui_sidebar_for_window(self, &mut content_ui, wid, &sidebar_p);
                });
            actual_sidebar_w = resp.response.rect.width();
            let clamped = actual_sidebar_w.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
            let reset_inside_sidebar =
                (self.core.settings().sidebar_width - configured_sb_w).abs() > 1.0;
            if reset_inside_sidebar {
                self.sidebar_width_dirty = false;
            } else if (clamped - configured_sb_w).abs() > 1.0 {
                if primary_down {
                    let fx = self.core.set_sidebar_width_live(wid, clamped);
                    self.apply_host_effects(fx);
                    self.sidebar_width_dirty = true;
                } else {
                    let _ = self.dispatch_shell(ShellAction::SetSidebarWidth {
                        window_id: wid,
                        width: clamped,
                    });
                    self.sidebar_width_dirty = false;
                }
            } else if self.sidebar_width_dirty && !primary_down {
                let current_w = self.core.settings().sidebar_width;
                let _ = self.dispatch_shell(ShellAction::SetSidebarWidth {
                    window_id: wid,
                    width: current_w,
                });
                self.sidebar_width_dirty = false;
            }
        }

        let is_search_open = self.core.window_chrome(wid).is_search_open;
        if is_search_open {
            let mut search_style = (*ctx.global_style()).clone();
            search_style.visuals = palette_to_visuals(&content_p);
            let bar_frame = Frame::NONE
                .fill(content_p.bg_surface)
                .stroke(Stroke::new(1.0, content_p.border_color))
                .inner_margin(Margin::symmetric(12, 6));
            egui::Panel::bottom(egui::Id::unique(("scry_search_bar", wid)))
                .frame(bar_frame)
                .show(ui, |bar_ui| {
                    bar_ui.set_style(search_style);
                    crate::search_bar::ui_search_bar_for_window(self, bar_ui, wid, &content_p);
                });
        }

        let ctx_vm = self.core.project_context_sidebar(wid);
        let ui_font_size = self.core.settings().shell_settings().ui_font_size;
        let ctx_actions = crate::context_sidebar::show_context_sidebar(
            ui,
            wid,
            &ctx_vm,
            &content_p,
            ui_font_size,
        );
        for action in ctx_actions {
            let _ = self.dispatch_shell(ShellAction::ContextSidebar {
                window_id: Some(wid),
                action,
            });
        }

        let mut content_style = (*ctx.global_style()).clone();
        content_style.visuals = palette_to_visuals(&content_p);
        let content_frame = Frame::NONE
            .fill(content_p.bg_base)
            .corner_radius(CornerRadius::ZERO)
            .inner_margin(Margin::ZERO);

        let central_resp = CentralPanel::default().frame(content_frame).show(ui, |c_ui| {
            c_ui.set_style(content_style);
            let content_rect = c_ui.max_rect();
            self.sync_window_content_pane_size(wid, content_rect.width(), content_rect.height());
            self.ui_window_active_content(c_ui, wid, actual_sidebar_w, &content_p);
        });

        self.ui_docked_panels_for_window(&ctx, wid, central_resp.response.rect);
        if self.core.quick_switcher().is_open && self.core.quick_switcher().window_id == Some(wid) {
            let should_focus = if self.pending_focus_quick_switcher == Some(wid) {
                self.pending_focus_quick_switcher = None;
                true
            } else {
                false
            };
            if let Some(action) = crate::quick_switcher::show_quick_switcher(
                &ctx,
                self.core.quick_switcher(),
                &content_p,
                should_focus,
            ) {
                let _ = self.dispatch_shell(ShellAction::QuickSwitcher {
                    window_id: Some(wid),
                    action,
                });
            }
        }
        if let Some(hm) = self.core.hint_mode_for_window(wid) {
            crate::hint_mode::show_hint_mode_status_pill(&ctx, hm, &content_p);
        }

        if self.core.open_tabs_search().is_open
            && self.core.open_tabs_search().window_id == Some(wid)
        {
            let should_focus = if self.pending_focus_open_tabs_search == Some(wid) {
                self.pending_focus_open_tabs_search = None;
                true
            } else {
                false
            };
            if let Some(action) = crate::open_tabs_search::show_open_tabs_search(
                &ctx,
                self.core.open_tabs_search(),
                &content_p,
                should_focus,
            ) {
                let _ = self.dispatch_shell(ShellAction::OpenTabsSearch {
                    window_id: Some(wid),
                    action,
                });
            }
        }
        if self.core.keybind_help().is_open && self.core.keybind_help().window_id == Some(wid) {
            let should_focus = if self.pending_focus_keybind_help == Some(wid) {
                self.pending_focus_keybind_help = None;
                true
            } else {
                false
            };
            if let Some(action) = crate::keybind_help::show_keybind_help(
                &ctx,
                self.core.keybind_help(),
                &content_p,
                should_focus,
            ) {
                let _ = self.dispatch_shell(ShellAction::KeybindHelp {
                    window_id: Some(wid),
                    action,
                });
            }
        }
        if self.core.media_lightbox().is_open
            && self.core.media_lightbox().window_id == Some(wid)
            && let Some(action) = crate::media_lightbox::show_media_lightbox_with_scaling(
                &ctx,
                self.core.media_lightbox(),
                self.core.media_store(),
                &content_p,
                self.core.settings().shell_settings().image_scaling_mode,
            )
        {
            let _ = self.dispatch_shell(ShellAction::MediaLightbox {
                window_id: Some(wid),
                action,
            });
        }
        if let Some(active_id) = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
            && let Some(toast) = self.core.tab_toast(active_id).cloned()
        {
            let fg = match toast.tone {
                scry_core::TabToastTone::Progress | scry_core::TabToastTone::Info => {
                    content_p.accent
                }
                scry_core::TabToastTone::Success => content_p.accent_green,
                scry_core::TabToastTone::Warning => content_p.accent_orange,
                scry_core::TabToastTone::Error => content_p.danger,
            };
            let mut dismiss_toast = false;
            egui::Area::new(egui::Id::unique(("scry_tab_toast_hud", wid)))
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -14.0))
                .order(egui::Order::Foreground)
                .show(&ctx, |toast_ui| {
                    egui::Frame::new()
                        .fill(content_p.bg_card)
                        .stroke(Stroke::new(1.0, content_p.border_color))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(toast_ui, |ui| {
                            ui.set_max_width(560.0);
                            let sz = crate::theme::ui_chrome_font_sizes(ui);
                            let (ctrl_pt, small_pt) = (sz.control, sz.small);
                            ui.horizontal(|row_ui| {
                                row_ui.spacing_mut().item_spacing.x = 8.0;
                                crate::icons::egui_icon(row_ui, toast.icon, ctrl_pt, fg);
                                row_ui.scope(|text_ui| {
                                    text_ui.set_max_width(500.0);
                                    text_ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(toast.message)
                                                .size(ctrl_pt)
                                                .color(fg),
                                        )
                                        .wrap(),
                                    );
                                });
                                if crate::icons::egui_ghost_icon_button(
                                    row_ui,
                                    scry_core::IconId::Xmark,
                                    small_pt,
                                    &content_p,
                                    None,
                                    "Dismiss",
                                )
                                .clicked()
                                {
                                    dismiss_toast = true;
                                }
                            });
                        });
                });
            if dismiss_toast {
                let _ = self.dispatch_shell(ShellAction::DismissTabScreenshotStatus(active_id));
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        if let Some(count) = self.core.pending_count_prefix() {
            egui::Area::new(egui::Id::unique(("scry_count_prefix_hud", wid)))
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-14.0, -14.0))
                .interactable(false)
                .order(egui::Order::Foreground)
                .show(&ctx, |ui| {
                    egui::Frame::new()
                        .fill(content_p.bg_card)
                        .stroke(egui::Stroke::new(1.0, content_p.border_color))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            let body_pt = crate::ui_chrome_font_sizes(ui).body;
                            ui.label(
                                egui::RichText::new(count.to_string())
                                    .monospace()
                                    .size(body_pt)
                                    .color(content_p.accent),
                            );
                        });
                });
        }

        self.core.media_store().finish_surface_pass(wid.as_u64());
        let evicted = self.core.media_store().drain_evicted_keys();
        if !evicted.is_empty() {
            forget_private_media_keys(&ctx, &evicted);
        }
    }

    pub(super) fn ui_window_active_content(
        &mut self,
        ui: &mut egui::Ui,
        wid: RuntimeWindowId,
        sidebar_width: f32,
        palette: &AppPalette,
    ) {
        let Some((active_id, kind, tab_title, is_private)) =
            self.core.workspace().window(wid).and_then(|win| {
                let tid = win.active_tab_id()?;
                let node = win.tab_tree().nodes.get(&tid)?;
                let is_priv = win.tab_tree().is_private_context(Some(tid));
                Some((tid, node.kind.clone(), node.title.clone(), is_priv))
            })
        else {
            return;
        };

        let window_size = self
            .core
            .workspace()
            .window(wid)
            .map(|w| Vec2::new(w.geometry.width.max(480.0), w.geometry.height.max(360.0)))
            .unwrap_or_else(|| {
                let win_rect = ui.ctx().content_rect();
                Vec2::new(win_rect.width().max(480.0), win_rect.height().max(360.0))
            });
        let search_clone = self.core.search_state(active_id).cloned();
        let hint_mode_clone = self.core.hint_mode_for_window(wid).cloned();
        let view_ctx = EguiViewContext {
            is_private,
            search: search_clone.as_ref(),
            hint_mode: hint_mode_clone.as_ref(),
            palette: *palette,
            window_size,
            sidebar_width,
            scale_factor: ui.ctx().pixels_per_point(),
            post_font_size: self
                .core
                .settings()
                .shell_settings()
                .effective_post_font_size(),
            image_scaling_mode: self.core.settings().image_scaling_mode,
            timestamp_display_mode: self
                .core
                .settings()
                .shell_settings()
                .timestamp_display_mode,
            scroll: self.core.settings().shell_settings().scroll_prefs(),
            smooth_wheel_scrolling: self.core.settings().smooth_wheel_scrolling,
            smooth_keyboard_scrolling: self.core.settings().smooth_keyboard_scrolling,
            quote_hover_preview: self.core.quote_hover_preview_enabled_for_window(Some(wid)),
            modifiers: self.core.current_modifiers(),
        };

        match kind {
            ShellTabKind::Blank => {
                crate::default_views::ui_blank_tab(self, ui, wid, is_private, palette);
            }
            ShellTabKind::View(route) => {
                if route.is_settings() {
                    let sec = route.settings_section().unwrap_or("appearance").to_string();
                    crate::settings_view::ui_settings_surface(self, ui, &sec, false, palette);
                    return;
                } else if route.is_archive() {
                    let fx = self.core.ensure_archive_explorer_loaded();
                    self.apply_host_effects(fx);
                    let focus_search = std::mem::take(&mut self.pending_focus_archive_search);
                    self.archive_stream
                        .set_scroll_prefs(self.core.settings().scroll_prefs());
                    let action = crate::archive_explorer::show_archive_explorer_with_stream(
                        ui,
                        self.core.archive_explorer(),
                        &mut self.archive_stream,
                        palette,
                        focus_search,
                    );
                    self.core.archive_explorer_mut().sync_viewport_from_toolkit(
                        self.archive_stream.focused_idx(),
                        self.archive_stream.stream.scroll_y,
                        self.archive_stream.stream.viewport_height,
                    );
                    if let Some(action) = action {
                        let _ = self.dispatch_shell(ShellAction::ArchiveExplorer {
                            window_id: Some(wid),
                            action,
                        });
                        ui.ctx().request_repaint();
                    }
                    return;
                }
                if let Some(unclaimed_url) = route.unclaimed_url() {
                    let url_owned = unclaimed_url.to_string();
                    crate::default_views::ui_unclaimed_url_tab(self, ui, &url_owned, palette);
                    return;
                }
                if !self.core.router().is_plugin_enabled(
                    &route.plugin_id,
                    self.core.settings(),
                    self.core.settings().profile().is_standalone,
                ) {
                    crate::default_views::ui_dormant_plugin_tab(
                        self,
                        ui,
                        &route.plugin_id,
                        &tab_title,
                        palette,
                    );
                    return;
                }

                let ctx_for_priv = ui.ctx().clone();
                set_active_private_rendering_tab(&ctx_for_priv, is_private.then_some(active_id));
                let mut out_msgs = Vec::new();
                {
                    // Disjoint borrow: `&self.core` + `&mut self.views` simultaneously!
                    let core_ref = &self.core;
                    let views_mut = &mut self.views;
                    views_mut.ui_plugin_tab(
                        ui,
                        core_ref.router(),
                        core_ref.workspace(),
                        core_ref.media_store(),
                        active_id,
                        &route,
                        &view_ctx,
                        &mut out_msgs,
                    );
                }
                set_active_private_rendering_tab(&ctx_for_priv, None);
                let had_out_msgs = !out_msgs.is_empty();
                for rmsg in out_msgs {
                    let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
                }
                if had_out_msgs {
                    ui.ctx().request_repaint();
                }
            }
            ShellTabKind::Container => {
                crate::default_views::ui_container_tab(self, ui, wid, active_id, &view_ctx);
            }
        }
    }

    pub(super) fn ui_settings_viewport(
        &mut self,
        ctx: &egui::Context,
        active_viewports: &mut HashSet<egui::ViewportId>,
        restoring_from_tray: bool,
    ) {
        let global_p = self.global_palette();
        let vp_id = Self::settings_viewport_id();
        active_viewports.insert(vp_id);
        let is_initial = self.initialized_viewports.insert(vp_id);
        let w = self.core.settings().settings_window_width.max(560.0);
        let h = self.core.settings().settings_window_height.max(420.0);
        let app_id = self.core.settings().profile().app_id.clone();
        if is_initial
            && let Some(before) = self
                .x11_wm_class
                .snapshot_before_child_viewport(true, ctx.embed_viewports())
        {
            self.pending_x11_wm_snapshots
                .insert(vp_id, (before, "settings".to_string(), app_id.clone()));
        }
        let has_pending_x11 = self.pending_x11_wm_snapshots.contains_key(&vp_id);
        let mut builder = crate::icons::with_app_icon(
            egui::ViewportBuilder::default()
                .with_title(format!(
                    "{} — Settings",
                    self.core.settings().profile().app_name
                ))
                .with_app_id(&app_id)
                .with_min_inner_size([560.0, 420.0]),
            self.core.settings().shell_settings().app_icon_variant(),
        );
        if is_initial {
            builder = builder.with_inner_size([w, h]);
        }
        builder = self.apply_child_viewport_tray_visibility(
            ctx,
            vp_id,
            builder,
            is_initial,
            has_pending_x11,
            restoring_from_tray,
        );

        if ctx.embed_viewports() {
            ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                self.render_settings_viewport_contents(vp_ui, vp_class, vp_id, w, h, &global_p);
            });
        } else if let Some(arc) = self.deferred_self.as_ref().and_then(std::sync::Weak::upgrade) {
            ctx.show_viewport_deferred(vp_id, builder, move |vp_ui, vp_class| {
                let _rt_guard = enter_shared_tokio_runtime();
                if let Ok(mut sh) = arc.lock() {
                    sh.render_settings_viewport_contents(vp_ui, vp_class, vp_id, w, h, &global_p);
                }
            });
        } else if is_viewport_occluded(ctx, vp_id) {
            ctx.show_viewport_deferred(vp_id, builder, |_, _| {});
        } else {
            ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                self.render_settings_viewport_contents(vp_ui, vp_class, vp_id, w, h, &global_p);
            });
        }
    }

    pub(super) fn render_settings_viewport_contents(
        &mut self,
        vp_ui: &mut egui::Ui,
        vp_class: egui::ViewportClass,
        vp_id: egui::ViewportId,
        w: f32,
        h: f32,
        global_p: &AppPalette,
    ) {
        let vp_ctx = vp_ui.ctx().clone();
        if !self.core.settings().is_window_open() {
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
        let resized_to = vp_info.inner_rect.and_then(|inner_rect| {
            let iw = inner_rect.width();
            let ih = inner_rect.height();
            (iw >= 560.0 && ih >= 420.0 && ((iw - w).abs() > 1.0 || (ih - h).abs() > 1.0))
                .then_some((iw, ih))
        });

        let mut style = (*vp_ctx.global_style()).clone();
        crate::theme::apply_typography_with_size_to_style(
            &mut style,
            self.core.settings().shell_settings().ui_font_size,
        );
        style.visuals = palette_to_visuals(global_p);
        CentralPanel::default()
            .frame(Frame::NONE.fill(global_p.bg_base).inner_margin(Margin::ZERO))
            .show(vp_ui, |ui| {
                ui.set_style(style);
                let sec = self.core.settings().window_section().to_string();
                crate::settings_view::ui_settings_surface(self, ui, &sec, true, global_p);
            });

        if let Some((nw, nh)) = resized_to {
            let _ = self.dispatch_shell(ShellAction::SettingsWindowResized {
                width: nw,
                height: nh,
            });
        }
        if close_req {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            let _ = self.dispatch_shell(ShellAction::CloseSettingsWindow);
        }
        if !self.core.settings().is_window_open() {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            vp_ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}
