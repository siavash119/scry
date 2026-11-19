//! Idiomatic `egui` / `eframe` `0.37` `BrowserShell`, `ViewRouter`, and `PluginView` frontend for Bough.

pub mod default_views;
pub mod dockable_panel;
pub mod input;
pub mod media;
pub mod plugin;
pub mod router;
pub mod screenshot;
pub mod scroll_ops;
pub mod search_bar;
pub mod settings_view;
pub mod shell;
pub mod sidebar;
pub mod theme;

pub use bough_core::{
    DomainKey, DomainKeyCode, DomainNamedKey, KeyModifiers, KeyPressInput, ShellCommand, TabId,
    TestSandbox,
};
pub use bough_runtime::{
    PluginContext, PluginCore, PluginEvent, PluginOutcome, PluginRoute, PluginRouteMeta,
    PluginSnapshot, PluginStateRef, PluginTask, PluginUpdateContext, RenderedScreenshot,
    RouterHeaderAction, RouterMessage, RuntimeWindowId, ScrollIntent, ShellProfile, ShellWorkspace,
    TabSearchState,
};

pub use dockable_panel::{DockablePanelId, DockablePanelState, DockablePanelUiAction};
pub use input::{focus_and_select_all_text_edit, key_press_input_from_egui, modifiers_from_egui, unfocus_all};
pub use media::{
    PrivateMediaBytesLoader, forget_private_media_keys, install_bough_image_loaders,
    media_key_to_uri, trilinear_mipmap_texture_options,
};
pub use plugin::{
    EguiPanelMeta, EguiViewContext, PlaceholderPluginView, PluginView, ViewPlugin,
    unimplemented_route_placeholder,
};
pub use router::{IntoRegisteredPlugin, RegisteredPluginBundle, ViewRouter};
pub use screenshot::render_egui_offscreen_to_png;
pub use scroll_ops::{
    DEFAULT_SCROLL_INSET, ExpandedMediaPlacement, ScrollAlignmentMode, WidgetPlacement,
    compute_expanded_media_scroll_delta, compute_expanded_media_scroll_delta_with_inset,
    compute_placement_scroll_delta, compute_placement_scroll_delta_with_inset,
};
pub use shell::{BrowserShell, EguiWindowChrome, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH};
pub use sidebar::{sidebar_rename_input_id, sidebar_tab_row_rect, sidebar_url_input_id};
pub use theme::{
    AppPalette, CustomColorsExt, DARK_PALETTE, EguiPalette, EguiTextMeasurer, LIGHT_PALETTE,
    apply_palette_to_style, color32_to_hex, contrast_text_on_color, contrast_text_on_highlight,
    hex_to_color32, palette_to_visuals, resolve_palette, text_selection_color,
};

#[cfg(test)]
mod tests {
    use super::*;
    use bough_core::{NavAction, PluginTabStore, ThemePreset};
    use bough_runtime::{
        ClipboardPayload, ClipboardReadKind, ClipboardReadRequest, FileDialogRequest,
        SettingsEvent, ShellSettingsMessage,
    };
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct DemoRoute {
        slug: String,
    }

    #[derive(Debug, Clone)]
    enum DemoMsg {
        AsyncDone(String),
        ReplaceSlug(String),
        SetTabBadge(TabId, bough_core::TabBadge),
        WriteClip(String),
        ReadClip,
        ClipRead(Option<String>),
        PickFile,
        FilePicked(Option<std::path::PathBuf>),
    }

    #[derive(Default)]
    struct DemoCore {
        async_value: Option<String>,
        clip_read_value: Option<String>,
        picked_files: Vec<Option<std::path::PathBuf>>,
    }

    impl PluginCore for DemoCore {
        type Route = DemoRoute;
        type Settings = ();
        type Message = DemoMsg;
        type TabState = ();

        fn id(&self) -> &'static str {
            "demo"
        }

        fn name(&self) -> &'static str {
            "Demo Plugin"
        }

        fn settings(&self) -> Self::Settings {}

        fn apply_settings(&mut self, _: Self::Settings, _: &mut PluginTabStore<Self::TabState>) {}

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("demo://{}", route.slug)),
                default_title: format!("Demo: {}", route.slug),
                icon: "🧪".to_string(),
                display_type: "Demo".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active_route: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
            let slug = input.strip_prefix("demo://")?;
            let s = slug.to_string();
            let task = PluginTask::perform(async move { format!("loaded:{s}") }, DemoMsg::AsyncDone);
            Some((
                NavAction::FocusOrOpen {
                    route: DemoRoute {
                        slug: slug.to_string(),
                    },
                    title: format!("Demo: {slug}"),
                    focus: true,
                },
                task,
            ))
        }

        fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
            vec![(
                "Demo Home".to_string(),
                DemoRoute {
                    slug: "home".to_string(),
                },
            )]
        }

        fn update(
            &mut self,
            ctx: PluginUpdateContext,
            _state: PluginStateRef<'_, Self::Route, Self::TabState>,
            msg: Self::Message,
        ) -> PluginOutcome<Self::Route, Self::Message> {
            match msg {
                DemoMsg::AsyncDone(v) => {
                    self.async_value = Some(v);
                    PluginOutcome::none()
                }
                DemoMsg::ReplaceSlug(slug) => PluginOutcome::none().with_nav(
                    ctx.active_tab,
                    NavAction::ReplaceActive {
                        title: format!("Demo: {slug}"),
                        route: DemoRoute { slug },
                    },
                ),
                DemoMsg::SetTabBadge(tid, badge) => PluginOutcome::none().with_badge(tid, badge),
                DemoMsg::WriteClip(s) => {
                    PluginOutcome::none().with_clipboard(ClipboardPayload::Text(s))
                }
                DemoMsg::ReadClip => PluginOutcome::none().with_clipboard_read(
                    ClipboardReadRequest::new(ClipboardReadKind::Text, |d| DemoMsg::ClipRead(d.text)),
                ),
                DemoMsg::ClipRead(v) => {
                    self.clip_read_value = v;
                    PluginOutcome::none()
                }
                DemoMsg::PickFile => PluginOutcome::none().with_file_dialog(
                    FileDialogRequest::open_file("Pick", None, "All", ["*"], DemoMsg::FilePicked),
                ),
                DemoMsg::FilePicked(p) => {
                    self.picked_files.push(p);
                    PluginOutcome::none()
                }
            }
        }

        fn init(
            &mut self,
            _ctx: &PluginContext,
            _settings: Self::Settings,
            _tabs: &mut PluginTabStore<Self::TabState>,
        ) -> PluginTask<Self::Message> {
            PluginTask::none()
        }
    }

    #[test]
    fn test_shell_boot_visuals_theme_override_sidebar_lock_and_async_effects() {
        let sandbox = TestSandbox::new("egui_shell_boot_visuals");
        let profile = ShellProfile::sandboxed("demo-app", "Demo App", true, &sandbox);
        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(profile, router);

        assert_eq!(shell.profile().toolkit_id, "egui");
        assert!(
            shell
                .profile()
                .runtime_socket_path
                .to_string_lossy()
                .ends_with("demo-app-egui.sock")
        );

        // Configure global Dark theme + Light plugin override for "demo", with sidebar lock ON
        let _ = shell.settings_mut().set_global_theme("dark");
        let _ = shell.settings_mut().set_plugin_theme_override(
            "demo",
            Some(ThemePreset::Light.id().to_string()),
        );
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ToggleKeepSidebarGlobal(true),
            false,
        ));

        let ctx = egui::Context::default();
        shell.install_loaders(&ctx);
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        assert_eq!(
            shell.sidebar_palette().bg_base,
            DARK_PALETTE.bg_base,
            "sidebar must stay locked to global Dark theme when keep_sidebar_global_theme = true"
        );
        assert_eq!(
            shell.content_palette().bg_base,
            LIGHT_PALETTE.bg_base,
            "content pane must use active plugin's Light PluginThemeOverride"
        );

        // Unlock sidebar global theme -> sidebar adopts active plugin's Light override too
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ToggleKeepSidebarGlobal(false),
            false,
        ));
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(shell.sidebar_palette().bg_base, LIGHT_PALETTE.bg_base);

        // Navigate to demo://alpha -> triggers async PluginTask; drain on next frame!
        shell.submit_url("demo://alpha");
        std::thread::sleep(std::time::Duration::from_millis(20));
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(
            shell
                .plugin::<DemoCore>("demo")
                .and_then(|c| c.async_value.as_deref()),
            Some("loaded:alpha")
        );

        // Sandboxed clipboard write + read + sandboxed file dialog (returns None without OS dialog)
        shell.send_plugin_message::<DemoCore>("demo", DemoMsg::WriteClip("hello-egui".to_string()));
        shell.send_plugin_message::<DemoCore>("demo", DemoMsg::ReadClip);
        shell.send_plugin_message::<DemoCore>("demo", DemoMsg::PickFile);
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        let demo = shell.plugin::<DemoCore>("demo").expect("demo core");
        assert_eq!(demo.clip_read_value.as_deref(), Some("hello-egui"));
        assert_eq!(demo.picked_files, vec![None]);
    }

    #[test]
    fn test_sidebar_tst_drag_and_drop_route_history_rolled_up_badges_and_closed_undo() {
        use bough_core::TabBadge;

        let sandbox = TestSandbox::new("egui_tst_dnd_history_badges");
        let profile = ShellProfile::sandboxed("demo-tst", "Demo TST", true, &sandbox);
        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
        let base_input = || egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };

        shell.run_headless_frame(&ctx, base_input());
        let wid = shell.workspace().focused_id().expect("primary window");
        let home_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("home tid");

        // 1. In-place route replacement records RouteHistory (`◀` Back / `▶` Forward)
        shell.send_plugin_message::<DemoCore>("demo", DemoMsg::ReplaceSlug("step2".to_string()));
        shell.run_headless_frame(&ctx, base_input());
        assert_eq!(shell.active_url_input(), "demo://step2");
        assert!(shell.focused_tree().expect("tree").can_go_back(home_tid));

        shell.navigate_back();
        shell.run_headless_frame(&ctx, base_input());
        assert_eq!(shell.active_url_input(), "demo://home");
        assert!(shell.focused_tree().expect("tree").can_go_forward(home_tid));

        shell.navigate_forward();
        shell.run_headless_frame(&ctx, base_input());
        assert_eq!(shell.active_url_input(), "demo://step2");

        // 2. Open two sibling root tabs via ExternalOpen and reparent via pointer drag-and-drop!
        shell.handle_external_open(bough_core::ExternalOpenRequest {
            urls: vec!["demo://alpha".to_string(), "demo://beta".to_string()],
            ..Default::default()
        });
        shell.run_headless_frame(&ctx, base_input());

        let flat_before = shell.focused_tree().expect("tree").flatten_visible();
        let alpha_tid = flat_before
            .iter()
            .find(|i| i.title.contains("alpha"))
            .expect("alpha tab")
            .id;
        let beta_tid = flat_before
            .iter()
            .find(|i| i.title.contains("beta"))
            .expect("beta tab")
            .id;

        let alpha_rect = sidebar_tab_row_rect(&ctx, wid, alpha_tid).expect("alpha row rect");
        let beta_rect = sidebar_tab_row_rect(&ctx, wid, beta_tid).expect("beta row rect");
        let drag_start = egui::pos2(beta_rect.center().x, beta_rect.center().y);
        let drop_into_alpha = egui::pos2(alpha_rect.center().x, alpha_rect.center().y);

        // Press on beta row -> drag onto center of alpha row -> release (`SubtreeDropPos::Into(alpha_tid)`)
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(drag_start),
                    egui::Event::PointerButton {
                        pos: drag_start,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerMoved(drop_into_alpha)],
                ..Default::default()
            },
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerButton {
                    pos: drop_into_alpha,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );

        assert_eq!(
            shell
                .focused_tree()
                .and_then(|t| t.get_node(beta_tid))
                .and_then(|n| n.parent_id),
            Some(alpha_tid),
            "dragging beta row onto center of alpha row must reparent beta under alpha"
        );

        // 3. Rolled-up TabBadge across collapsed parent branch
        shell.send_plugin_message::<DemoCore>(
            "demo",
            DemoMsg::SetTabBadge(
                beta_tid,
                TabBadge {
                    primary_count: 5,
                    highlight_count: 2,
                    highlight_label: Some("(You)".to_string()),
                    alert_label: None,
                },
            ),
        );
        shell.execute_shell_command(Some(wid), ShellCommand::SelectPrevTab);
        // Collapse alpha_tid so beta_tid's badge rolls up onto alpha_tid!
        let fx = shell
            .workspace
            .modify_tab(wid, bough_core::TabModifyOp::ToggleCollapse(alpha_tid));
        shell.commit(fx);
        shell.run_headless_frame(&ctx, base_input());

        let flat_collapsed = shell.focused_tree().expect("tree").flatten_visible();
        let alpha_flat = flat_collapsed
            .iter()
            .find(|i| i.id == alpha_tid)
            .expect("collapsed alpha");
        assert!(alpha_flat.is_collapsed);
        assert_eq!(alpha_flat.total_primary_count, 5);
        assert_eq!(alpha_flat.total_highlight_count, 2);

        // 4. Close alpha subtree -> stashes ClosedTabEntry -> ReopenClosedTab restores subtree!
        shell.close_tab_by_id(alpha_tid);
        shell.run_headless_frame(&ctx, base_input());
        assert!(shell.focused_tree().expect("tree").get_node(alpha_tid).is_none());
        assert_eq!(shell.workspace().closed_history(Some(wid)).tabs.len(), 1);

        shell.execute_shell_command(Some(wid), ShellCommand::ReopenClosedTab);
        shell.run_headless_frame(&ctx, base_input());
        assert!(shell.focused_tree().expect("tree").get_node(alpha_tid).is_some());
        assert!(shell.focused_tree().expect("tree").get_node(beta_tid).is_some());
    }

    #[test]
    fn test_private_tab_private_window_media_eviction_and_tearoff_multi_viewport() {
        use bough_core::MediaKey;
        use image::{ImageFormat, Rgba, RgbaImage};
        use std::io::Cursor;

        let sandbox = TestSandbox::new("egui_private_isolation_and_viewports");
        let profile = ShellProfile::sandboxed("demo-priv", "Demo Priv", true, &sandbox);
        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        shell.install_loaders(&ctx);

        // Open a normal second tab and tear it off into a secondary window (`show_viewport_immediate`)
        shell.handle_external_open(bough_core::ExternalOpenRequest {
            urls: vec!["demo://torn-off".to_string()],
            ..Default::default()
        });
        let torn_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("torn tid");
        shell.move_tab_subtree_to_new_window(torn_tid);
        assert_eq!(shell.workspace().len(), 2);

        // Open a PrivateWindow and store ephemeral private bytes in MediaStore
        shell.execute_shell_command(None, ShellCommand::NewPrivateWindow);
        assert_eq!(shell.workspace().len(), 3);
        let priv_wid = shell.workspace().focused_id().expect("priv wid");
        assert!(
            shell
                .workspace()
                .window(priv_wid)
                .expect("priv win")
                .is_private_window()
        );
        shell.submit_url("demo://secret-topic");

        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 8, Rgba([250, 40, 90, 255])))
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .expect("encode png");
        let ephem_key = MediaKey::ephemeral("priv_thread/999.png");
        shell
            .media_store_mut()
            .store_private_bytes(&ephem_key, png_bytes.clone());

        // Verify `PrivateMediaBytesLoader` serves `private://priv_thread/999.png` from RAM
        let loaded = ctx
            .try_load_bytes("private://priv_thread/999.png")
            .expect("load private:// bytes");
        match loaded {
            egui::load::BytesPoll::Ready { bytes, .. } => {
                assert_eq!(&*bytes, png_bytes.as_slice());
            }
            egui::load::BytesPoll::Pending { .. } => panic!("expected immediate Ready bytes"),
        }

        // Render full multi-viewport frame (primary + torn-off secondary + PrivateWindow)
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        // Persisted session JSON on disk must exclude PrivateWindow & PrivateTabs!
        let session_raw = std::fs::read_to_string(shell.profile().session_file_path())
            .expect("persisted session file");
        assert!(
            !session_raw.contains("secret-topic"),
            "PrivateWindow route must never leak into tab_tree_session.json"
        );
        assert!(session_raw.contains("torn-off"));

        // Close the PrivateWindow -> triggers `all_private_closed` -> clears MediaStore AND `ctx.forget_image`!
        let close_fx = shell.workspace.close_window(priv_wid);
        assert!(close_fx.all_private_closed);
        shell.commit(close_fx);
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        assert!(!shell.media_store().has_private_bytes(&ephem_key));
        assert!(
            ctx.try_load_bytes("private://priv_thread/999.png").is_err(),
            "ctx.forget_image must purge cached private:// bytes upon PrivateWindow close!"
        );
    }

    #[tokio::test]
    async fn test_egui_vs_iced_socket_ipc_isolation_into_live_browser_shell() {
        use bough_core::ExternalOpenRequest;
        use bough_runtime::{bind_ipc_listener, try_forward_for_profile};

        let sandbox = TestSandbox::new("egui_shell_live_ipc_isolation");
        let iced_prof = ShellProfile::multi_plugin("bough", "Bough")
            .with_toolkit_id("iced")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(true);
        let egui_prof = ShellProfile::multi_plugin("bough", "Bough")
            .with_toolkit_id("egui")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(true);

        // Bind an iced listener on `bough-iced.sock` alongside a live `bough_egui::BrowserShell` on `bough-egui.sock`
        let iced_listener = bind_ipc_listener(&iced_prof.runtime_socket_path)
            .await
            .expect("bind iced socket");

        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(egui_prof.clone(), router);
        shell.start_ipc_listener();

        // Wait briefly for background listener task to bind `bough-egui.sock`
        for _ in 0..50 {
            if egui_prof.runtime_socket_path.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(egui_prof.runtime_socket_path.exists());

        // Forward URL to `egui` instance -> accepted by `bough-egui.sock`, opens tab on headless frame!
        let egui_prof_send = egui_prof.clone();
        let forwarded_egui = tokio::task::spawn_blocking(move || {
            try_forward_for_profile(
                &egui_prof_send,
                &ExternalOpenRequest {
                    urls: vec!["demo://via-egui-ipc".to_string()],
                    ..Default::default()
                },
            )
        })
        .await
        .expect("join egui ipc sender");
        assert!(forwarded_egui);

        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let ctx = egui::Context::default();
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(shell.active_url_input(), "demo://via-egui-ipc");

        // Forward URL to `iced` instance -> goes strictly to `bough-iced.sock`, leaving `bough-egui` untouched!
        let iced_prof_send = iced_prof.clone();
        let send_iced = tokio::task::spawn_blocking(move || {
            try_forward_for_profile(
                &iced_prof_send,
                &ExternalOpenRequest {
                    urls: vec!["demo://via-iced-ipc".to_string()],
                    ..Default::default()
                },
            )
        });
        let got_iced = iced_listener.next_request().await.expect("iced recv");
        assert!(send_iced.await.expect("join iced sender"));
        assert_eq!(got_iced.urls, vec!["demo://via-iced-ipc".to_string()]);

        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(
            shell.active_url_input(),
            "demo://via-egui-ipc",
            "iced IPC traffic must never cross into bough-egui"
        );
    }
}
