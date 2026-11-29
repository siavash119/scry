use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use scry_core::{NavAction, PluginTabStore, ShellCommand, TabId, TestSandbox};
use scry_egui::{
    AppPalette, BrowserShell, EguiPanelMeta, EguiViewContext, PluginContext, PluginCore,
    PluginOutcome, PluginRouteMeta, PluginSnapshot, PluginStateRef, PluginTask,
    PluginUpdateContext, PluginView, ShellProfile, ViewRouter,
};
use scry_runtime::{MediaStore, PluginPanelAction};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MiniRoute(String);

struct MiniCore;

impl PluginCore for MiniCore {
    type Route = MiniRoute;
    type TabState = ();
    type Settings = ();
    type Message = bool;

    fn id(&self) -> &'static str {
        "mini"
    }

    fn name(&self) -> &'static str {
        "Mini"
    }

    fn init(
        &mut self,
        _ctx: &PluginContext,
        _settings: (),
        _tabs: &mut PluginTabStore<()>,
    ) -> PluginTask<Self::Message> {
        PluginTask::none()
    }

    fn apply_settings(&mut self, _: (), _: &mut PluginTabStore<()>) {}

    fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
        vec![("Alpha".to_string(), MiniRoute("alpha".to_string()))]
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(format!("mini://{}", route.0)),
            default_title: format!("Mini: {}", route.0),
            icon: "📄".to_string(),
            display_type: "Mini".to_string(),
        }
    }

    fn parse_url(
        &mut self,
        url: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        let slug = url.strip_prefix("mini://")?;
        Some((
            NavAction::FocusOrOpen {
                route: MiniRoute(slug.to_string()),
                title: format!("Mini: {slug}"),
                focus: true,
            },
            PluginTask::none(),
        ))
    }

    fn update(
        &mut self,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
        open_composer: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut out = PluginOutcome::none();
        if open_composer {
            out.panel_actions.push(PluginPanelAction::Open {
                panel_key: "composer".to_string(),
                pin_to_tab: None,
            });
        }
        out
    }

    fn is_panel_active(
        &self,
        panel_key: &str,
        _target_tab: Option<TabId>,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        panel_key == "composer"
    }
}

struct MiniView {
    tab_rendered_in_viewports: Arc<Mutex<Vec<egui::ViewportId>>>,
    panel_rendered_in_viewports: Arc<Mutex<Vec<egui::ViewportId>>>,
}

impl PluginView<MiniCore> for MiniView {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        _core: &MiniCore,
        _tab_id: TabId,
        route: &MiniRoute,
        _snap: PluginSnapshot<'_, MiniRoute, (), MediaStore>,
        _ctx: &EguiViewContext<'_>,
        _emit: &mut dyn FnMut(bool),
    ) {
        if let Ok(mut guard) = self.tab_rendered_in_viewports.lock() {
            guard.push(ui.ctx().viewport_id());
        }
        ui.label(format!("Body: {}", route.0));
    }

    fn panel_meta(
        &self,
        _core: &MiniCore,
        panel_key: &str,
        _target_tab: Option<TabId>,
        _snap: PluginSnapshot<'_, MiniRoute, (), MediaStore>,
    ) -> Option<EguiPanelMeta> {
        (panel_key == "composer").then(|| EguiPanelMeta::new("Composer"))
    }

    fn ui_panel(
        &mut self,
        ui: &mut egui::Ui,
        core: &MiniCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'_, MiniRoute, (), MediaStore>,
        _palette: &AppPalette,
        _is_detached: bool,
        _emit: &mut dyn FnMut(bool),
    ) -> Option<EguiPanelMeta> {
        let meta = self.panel_meta(core, panel_key, target_tab, snap)?;
        if let Ok(mut guard) = self.panel_rendered_in_viewports.lock() {
            guard.push(ui.ctx().viewport_id());
        }
        ui.label("Workspace Composer Active Here");
        Some(meta)
    }
}

#[cfg(feature = "wgpu")]
#[test]
fn test_wgpu_surface_config_uses_nonblocking_present_mode_for_multi_window_wm_unmap() {
    let cfg = BrowserShell::default_wgpu_surface_config();
    assert_eq!(
        cfg.present_mode,
        wgpu::PresentMode::AutoNoVsync,
        "Multi-window wgpu surfaces must use AutoNoVsync (Mailbox) to prevent 1000ms FIFO vkAcquireNextImageKHR stalls on unmapped/occluded X11 windows"
    );
    assert_eq!(cfg.desired_maximum_frame_latency, Some(2));
}

#[test]
fn test_symptom1_occluded_second_window_does_not_force_synchronous_present_and_shared_shell_uses_deferred_viewports()
 {
    let occluded_child_presents = Arc::new(AtomicUsize::new(0));
    let occluded_presents_cb = Arc::clone(&occluded_child_presents);
    let child_occluded_flag = Arc::new(AtomicBool::new(false));
    let child_occluded_cb = Arc::clone(&child_occluded_flag);

    std::thread::spawn(move || {
        egui::Context::set_immediate_viewport_renderer(move |egui_ctx, mut immediate_viewport| {
            let is_occ = child_occluded_cb.load(Ordering::SeqCst);
            if is_occ {
                occluded_presents_cb.fetch_add(1, Ordering::SeqCst);
            }
            let vp_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 640.0));
            let mut raw = egui::RawInput {
                viewport_id: immediate_viewport.ids.this,
                screen_rect: Some(vp_rect),
                ..Default::default()
            };
            raw.viewports.insert(
                immediate_viewport.ids.this,
                egui::ViewportInfo {
                    parent: Some(immediate_viewport.ids.parent),
                    inner_rect: Some(vp_rect),
                    occluded: Some(is_occ),
                    ..Default::default()
                },
            );
            let mut out = egui_ctx.run_ui(raw, |ui| {
                (immediate_viewport.viewport_ui_cb)(ui);
            });
            out.textures_delta.clear();
        });

        // Part A: Non-shared headless mode skips ImmediateViewport presents when child is occluded
        let sandbox = TestSandbox::new("symptom1_occluded_second_window");
        let profile = ShellProfile::sandboxed("scry-chan", "Scry Chan", true, &sandbox);
        let tab_renders = Arc::new(Mutex::new(Vec::new()));
        let router = ViewRouter::new().with_core_and_view(
            MiniCore,
            MiniView {
                tab_rendered_in_viewports: Arc::clone(&tab_renders),
                panel_rendered_in_viewports: Arc::new(Mutex::new(Vec::new())),
            },
        );
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        shell.install_loaders(&ctx);

        let w1 = shell.workspace().focused_id().expect("w1");
        shell.execute_shell_command(Some(w1), ShellCommand::NewWindow);
        let w2 = shell.workspace().focused_id().expect("w2");
        let w2_vp = shell.viewport_id_for_window(w2);

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
        let make_viewports = |w2_occluded: bool| {
            let mut vps = HashMap::new();
            vps.insert(
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    inner_rect: Some(screen),
                    focused: Some(true),
                    occluded: Some(false),
                    ..Default::default()
                },
            );
            vps.insert(
                w2_vp,
                egui::ViewportInfo {
                    parent: Some(egui::ViewportId::ROOT),
                    inner_rect: Some(screen),
                    focused: Some(false),
                    occluded: Some(w2_occluded),
                    ..Default::default()
                },
            );
            vps
        };

        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                viewport_id: egui::ViewportId::ROOT,
                screen_rect: Some(screen),
                viewports: make_viewports(false).into_iter().collect(),
                events: vec![egui::Event::WindowFocused(true)],
                ..Default::default()
            },
        );

        child_occluded_flag.store(true, Ordering::SeqCst);
        occluded_child_presents.store(0, Ordering::SeqCst);
        for step in 0..5 {
            let out = shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    viewport_id: egui::ViewportId::ROOT,
                    screen_rect: Some(screen),
                    viewports: make_viewports(true).into_iter().collect(),
                    events: vec![egui::Event::PointerMoved(egui::pos2(
                        300.0 + step as f32 * 10.0,
                        300.0,
                    ))],
                    ..Default::default()
                },
            );
            assert!(
                out.viewport_output.contains_key(&w2_vp),
                "Occluded secondary viewport must remain registered so eframe does not destroy the OS window"
            );
        }
        assert_eq!(
            occluded_child_presents.load(Ordering::SeqCst),
            0,
            "Occluded/unmapped 2nd window must not synchronously run ImmediateViewport GPU present on Window 1 frames"
        );

        // Part B: Native eframe `into_shared()` mode registers `ViewportClass::Deferred` (`viewport_ui_cb.is_some()`)
        // so Window 2 renders independently on its own `RedrawRequested` without bouncing through `ViewportId::ROOT`!
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                viewport_id: w2_vp,
                screen_rect: Some(screen),
                viewports: make_viewports(false).into_iter().collect(),
                events: vec![egui::Event::WindowFocused(true)],
                ..Default::default()
            },
        );
        // Focus w2 via WindowFocused(true) in raw_input_hook and navigate w2 to `mini://beta`
        {
            let mut w2_focus = egui::RawInput {
                viewport_id: w2_vp,
                screen_rect: Some(screen),
                viewports: make_viewports(false).into_iter().collect(),
                events: vec![egui::Event::WindowFocused(true)],
                ..Default::default()
            };
            eframe::App::raw_input_hook(&mut shell, &ctx, &mut w2_focus);
        }
        assert_eq!(shell.workspace().focused_id(), Some(w2));
        shell.submit_url("mini://beta");
        let shared = shell.into_shared();
        let out_deferred_root = {
            let mut sh = shared.lock().expect("lock shared shell");
            sh.run_headless_frame(
                &ctx,
                egui::RawInput {
                    viewport_id: egui::ViewportId::ROOT,
                    screen_rect: Some(screen),
                    viewports: make_viewports(false).into_iter().collect(),
                    ..Default::default()
                },
            )
        };
        let w2_out = out_deferred_root
            .viewport_output
            .get(&w2_vp)
            .expect("w2 viewport output");
        assert!(w2_out.class == egui::ViewportClass::Deferred);
        let deferred_cb = w2_out
            .viewport_ui_cb
            .clone()
            .expect("Deferred viewport callback must be populated");

        // Running `deferred_cb` directly (with `shared` unlocked, matching `eframe` when Window 1 is unmapped!)
        // renders Window 2 independently without touching `ViewportId::ROOT`.
        tab_renders.lock().expect("lock").clear();
        let mut child_raw = egui::RawInput {
            viewport_id: w2_vp,
            screen_rect: Some(screen),
            viewports: make_viewports(false).into_iter().collect(),
            ..Default::default()
        };
        if let Ok(mut sh) = shared.lock() {
            eframe::App::raw_input_hook(&mut *sh, &ctx, &mut child_raw);
        }
        let mut child_out = ctx.run_ui(child_raw, |ui| {
            deferred_cb(ui);
        });
        child_out.textures_delta.clear();
        assert_eq!(
            *tab_renders.lock().expect("lock"),
            vec![w2_vp],
            "Deferred Window 2 callback must render Window 2 directly without invoking ViewportId::ROOT"
        );

        // Switching tabs via keybind inside Deferred Window 2 while Window 1 is unmapped
        // must emit `ViewportCommand::Title` directly from Window 2's Deferred pass without `ui_root`!
        {
            let mut sh = shared.lock().expect("lock");
            sh.execute_shell_command(Some(w2), ShellCommand::NewTab);
        }
        let mut child_title_raw = egui::RawInput {
            viewport_id: w2_vp,
            screen_rect: Some(screen),
            viewports: make_viewports(false).into_iter().collect(),
            ..Default::default()
        };
        if let Ok(mut sh) = shared.lock() {
            eframe::App::raw_input_hook(&mut *sh, &ctx, &mut child_title_raw);
        }
        let mut child_title_out = ctx.run_ui(child_title_raw, |ui| {
            deferred_cb(ui);
        });
        child_title_out.textures_delta.clear();
        let w2_title_cmd = child_title_out
            .viewport_output
            .get(&w2_vp)
            .and_then(|vo| {
                vo.commands.iter().find_map(|c| match c {
                    egui::ViewportCommand::Title(t) => Some(t.clone()),
                    _ => None,
                })
            });
        assert_eq!(
            w2_title_cmd.as_deref(),
            Some("Scry Chan - New Tab"),
            "Deferred Window 2 must emit ViewportCommand::Title directly on its own pass when Window 1 is hidden"
        );
    })
    .join()
    .expect("join symptom1 thread");
}

#[test]
fn test_symptom2_switching_between_windows_and_shared_commands_schedule_immediate_refresh_of_visible_viewports()
 {
    let panel_renders: Arc<Mutex<Vec<egui::ViewportId>>> = Arc::new(Mutex::new(Vec::new()));
    let panel_renders_cb = Arc::clone(&panel_renders);

    std::thread::spawn(move || {
        let sandbox = TestSandbox::new("symptom2_focus_switch_refresh");
        let profile = ShellProfile::sandboxed("scry-chan", "Scry Chan", true, &sandbox);
        let router = ViewRouter::new().with_core_and_view(
            MiniCore,
            MiniView {
                tab_rendered_in_viewports: Arc::new(Mutex::new(Vec::new())),
                panel_rendered_in_viewports: Arc::clone(&panel_renders_cb),
            },
        );
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        shell.install_loaders(&ctx);

        let w1 = shell.workspace().focused_id().expect("w1");
        shell.send_plugin_message::<MiniCore>("mini", true);
        shell.execute_shell_command(Some(w1), ShellCommand::NewWindow);
        let w2 = shell.workspace().focused_id().expect("w2");
        let w2_vp = shell.viewport_id_for_window(w2);
        let shared = shell.into_shared();

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
        let make_vps = |w1_focused: bool, w2_occluded: bool| {
            let mut m = HashMap::new();
            m.insert(
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    inner_rect: Some(screen),
                    focused: Some(w1_focused),
                    occluded: Some(false),
                    ..Default::default()
                },
            );
            m.insert(
                w2_vp,
                egui::ViewportInfo {
                    parent: Some(egui::ViewportId::ROOT),
                    inner_rect: Some(screen),
                    focused: Some(!w1_focused),
                    occluded: Some(w2_occluded),
                    ..Default::default()
                },
            );
            m
        };

        // Initial passes settle `outstanding` repaint counters on both `ROOT` and `w2_vp`
        let settle_both_viewports = |shared: &Arc<Mutex<BrowserShell>>, w1_focused: bool, w2_occ: bool| {
            for _ in 0..3 {
                let out_root = {
                    let mut sh = shared.lock().expect("lock");
                    sh.run_headless_frame(
                        &ctx,
                        egui::RawInput {
                            viewport_id: egui::ViewportId::ROOT,
                            screen_rect: Some(screen),
                            viewports: make_vps(w1_focused, w2_occ).into_iter().collect(),
                            ..Default::default()
                        },
                    )
                };
                if !w2_occ
                    && let Some(cb) = out_root
                        .viewport_output
                        .get(&w2_vp)
                        .and_then(|vo| vo.viewport_ui_cb.clone())
                {
                    let mut out_w2 = ctx.run_ui(
                        egui::RawInput {
                            viewport_id: w2_vp,
                            screen_rect: Some(screen),
                            viewports: make_vps(w1_focused, w2_occ).into_iter().collect(),
                            ..Default::default()
                        },
                        |ui| cb(ui),
                    );
                    out_w2.textures_delta.clear();
                }
            }
        };

        {
            let mut sh = shared.lock().expect("lock");
            sh.run_headless_frame(
                &ctx,
                egui::RawInput {
                    viewport_id: egui::ViewportId::ROOT,
                    screen_rect: Some(screen),
                    viewports: make_vps(true, false).into_iter().collect(),
                    events: vec![egui::Event::WindowFocused(true)],
                    ..Default::default()
                },
            );
            assert_eq!(sh.workspace().focused_id(), Some(w1));
        }
        settle_both_viewports(&shared, true, false);

        let repaints_requested: Arc<Mutex<Vec<(egui::ViewportId, Duration)>>> =
            Arc::new(Mutex::new(Vec::new()));
        let repaints_cb = Arc::clone(&repaints_requested);
        ctx.set_request_repaint_callback(move |info| {
            if let Ok(mut g) = repaints_cb.lock() {
                g.push((info.viewport_id, info.delay));
            }
        });

        // 1. User switches focus from Window 1 -> Window 2 (`WindowFocused(true)` on `w2_vp` via `raw_input_hook`):
        // BOTH `ViewportId::ROOT` (to clear the docked composer panel) AND `w2_vp` (to show it) must get a 0ms repaint!
        repaints_requested.lock().expect("lock").clear();
        {
            let mut sh = shared.lock().expect("lock");
            let mut w2_focus_raw = egui::RawInput {
                viewport_id: w2_vp,
                screen_rect: Some(screen),
                viewports: make_vps(false, false).into_iter().collect(),
                events: vec![egui::Event::WindowFocused(true)],
                ..Default::default()
            };
            eframe::App::raw_input_hook(&mut *sh, &ctx, &mut w2_focus_raw);
            assert_eq!(sh.workspace().focused_id(), Some(w2));
        }
        {
            let reps = repaints_requested.lock().expect("lock");
            assert!(
                reps.iter()
                    .any(|&(vp, d)| vp == egui::ViewportId::ROOT && d == Duration::ZERO),
                "Switching focus to w2 must immediately schedule 0ms repaint of w1 (ROOT), got {reps:?}"
            );
            assert!(
                reps.iter()
                    .any(|&(vp, d)| vp == w2_vp && d == Duration::ZERO),
                "Switching focus to w2 must immediately schedule 0ms repaint of w2, got {reps:?}"
            );
        }

        // 2. Shared command (`IncreaseUiScale`) broadcasts 0ms repaint to BOTH visible windows
        settle_both_viewports(&shared, false, false);
        repaints_requested.lock().expect("lock").clear();
        {
            let mut sh = shared.lock().expect("lock");
            sh.execute_shell_command(Some(w1), ShellCommand::IncreaseUiScale);
        }
        {
            let reps = repaints_requested.lock().expect("lock");
            assert!(
                reps.iter()
                    .any(|&(vp, d)| vp == egui::ViewportId::ROOT && d == Duration::ZERO)
                    && reps
                        .iter()
                        .any(|&(vp, d)| vp == w2_vp && d == Duration::ZERO),
                "Shared UI scale change must schedule 0ms repaint on all visible windows, got {reps:?}"
            );
        }

        // 3. When `w2_vp` is occluded (`occluded: Some(true)`), background/w1 updates do NOT wake occluded `w2_vp`!
        settle_both_viewports(&shared, true, false);
        {
            let mut sh = shared.lock().expect("lock");
            sh.run_headless_frame(
                &ctx,
                egui::RawInput {
                    viewport_id: egui::ViewportId::ROOT,
                    screen_rect: Some(screen),
                    viewports: make_vps(true, true).into_iter().collect(),
                    events: vec![egui::Event::WindowFocused(true)],
                    ..Default::default()
                },
            );
        }
        settle_both_viewports(&shared, true, true);
        repaints_requested.lock().expect("lock").clear();
        {
            let mut sh = shared.lock().expect("lock");
            sh.execute_shell_command(Some(w1), ShellCommand::DecreaseUiScale);
        }
        {
            let reps = repaints_requested.lock().expect("lock");
            assert!(
                reps.iter()
                    .any(|&(vp, d)| vp == egui::ViewportId::ROOT && d == Duration::ZERO),
                "Visible w1 must receive repaint"
            );
            assert!(
                !reps.iter().any(|&(vp, _)| vp == w2_vp),
                "Occluded w2 must not receive background repaint wakeups while hidden, got {reps:?}"
            );
        }
    })
    .join()
    .expect("join symptom2 thread");
}
