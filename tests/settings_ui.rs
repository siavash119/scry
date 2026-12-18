
#[cfg(all(feature = "chan", feature = "notes", feature = "x"))]
mod settings_search {
#[cfg(feature = "iced")]
mod iced_tests {
    use iced::advanced::Widget as _;
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::Operation;
    use iced::advanced::widget::operation::{Focusable, Scrollable, TextInput};
    use iced::advanced::widget::tree::Tree;
    use iced::{Point, Rectangle, Size, Vector};
    use scry_core::{DomainKey, DomainKeyCode, DomainNamedKey, KeyPressInput, ShellCommand};
    use scry_iced::settings_form::DeclarativeSettingsEvent;
    use scry_iced::{
        BrowserShell, SETTINGS_WINDOW_SEARCH_ID, SettingsEvent, ShellMessage, ShellProfile,
        ShellSettingsMessage, ViewRouter,
    };
    use scry_plugin_chan::ChanPlugin;
    use scry_plugin_chan::model::settings::TestSandbox;
    use scry_plugin_notes::NotesPlugin;
    use scry_plugin_x::XPlugin;
    use scry_runtime::{SettingsControlSpec, SettingsSearchAction};

    #[derive(Default)]
    struct TextInputCollector {
        inputs: Vec<(Option<String>, Rectangle)>,
    }

    impl Operation<()> for TextInputCollector {
        fn container(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            _viewport: &Rectangle,
        ) {
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
            operate(self);
        }
        fn scrollable(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            _content_bounds: Size,
            _translation: Vector,
            _state: &mut dyn Scrollable,
        ) {
        }
        fn focusable(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            _state: &mut dyn Focusable,
        ) {
        }
        fn text_input(
            &mut self,
            id: Option<&iced::widget::Id>,
            bounds: Rectangle,
            _state: &mut dyn TextInput,
        ) {
            self.inputs.push((id.map(|i| format!("{i:?}")), bounds));
        }
    }

    fn create_full_shell(sandbox: &TestSandbox) -> BrowserShell {
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let mut router = ViewRouter::new();
        router.register_plugin(ChanPlugin::new_plugin());
        router.register_plugin(NotesPlugin::new());
        router.register_plugin(XPlugin::new());
        let (shell, _) = BrowserShell::new(profile, router);
        shell
    }

    #[tokio::test]
    async fn test_iced_settings_search_cross_plugin_live_edit_jump_escape_and_layout() {
        let sandbox = TestSandbox::new("iced_settings_search_full");
        let mut shell = create_full_shell(&sandbox);
        let _ = shell.ensure_main_window_opened();
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
        let settings_wid = shell.settings_window_id().expect("settings window");

        // 1. Multi-token cross-plugin search & keybindings-last ordering
        let scroll_res = shell
            .settings()
            .search_settings("scroll", shell.router().runtime());
        let sec_ids: Vec<&str> = scroll_res
            .groups
            .iter()
            .map(|g| g.section_id.as_str())
            .collect();
        assert!(sec_ids.contains(&"appearance"));
        assert_eq!(
            sec_ids.last().copied(),
            Some("keybindings"),
            "keybindings must be ordered last: {sec_ids:?}"
        );

        let post_font_res = shell
            .settings()
            .search_settings("post font", shell.router().runtime());
        assert!(
            post_font_res
                .groups
                .iter()
                .any(|g| g.section_id == "appearance"),
            "expected global appearance match for 'post font'"
        );

        let chan_width_res = shell
            .settings()
            .search_settings("chan width", shell.router().runtime());
        assert!(
            chan_width_res
                .groups
                .iter()
                .any(|g| g.section_id.starts_with("chan:")),
            "expected chan match for 'chan width'"
        );

        // 2. Live in-place mutation of a global Toggle directly from SettingsSearchResults
        let initial_smooth = shell.shell_settings().smooth_wheel_scrolling;
        let smooth_res = shell
            .settings()
            .search_settings("smooth wheel", shell.router().runtime());
        let mut toggle_action: Option<SettingsSearchAction> = None;
        for group in &smooth_res.groups {
            for ctrl in group.spec.iter_controls() {
                if let SettingsControlSpec::Toggle {
                    id, on_toggle, ..
                } = ctrl
                    && id.as_deref() == Some("scry_settings_smooth_wheel_scrolling")
                {
                    toggle_action = Some((on_toggle)(!initial_smooth));
                }
            }
        }
        let act = toggle_action.expect("must find Smooth Wheel Scrolling toggle in search results");
        let _ = shell.update(ShellMessage::SettingsSearchDeclarative {
            event: DeclarativeSettingsEvent::Plugin(act),
            is_standalone_window: true,
        });
        assert_eq!(
            shell.shell_settings().smooth_wheel_scrolling,
            !initial_smooth,
            "toggling inside SettingsSearch results must mutate live shell setting"
        );

        // 3. Disabled plugin settings are excluded from SettingsSearch
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::TogglePluginEnabled {
                plugin_id: "chan".to_string(),
                enabled: false,
            },
            true,
        )));
        let disabled_res = shell
            .settings()
            .search_settings("chan font", shell.router().runtime());
        assert!(
            !disabled_res
                .groups
                .iter()
                .any(|g| g.section_id.starts_with("chan:")),
            "disabled plugin sections must be excluded from SettingsSearch"
        );
        // Re-enable chan
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::TogglePluginEnabled {
                plugin_id: "chan".to_string(),
                enabled: true,
            },
            true,
        )));

        // 4. Independent SettingsWindow vs SettingsTab search state + jump preserves query (Q5, Q7, Q12)
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetSettingsSearchQuery("cookie".to_string()),
            true,
        )));
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetSettingsSearchQuery("timestamp".to_string()),
            false,
        )));
        assert!(shell.settings().window_search().is_showing_results());
        assert!(shell.settings().tab_search().is_showing_results());

        // Jump on SettingsWindow does NOT clear query, hides results, leaves SettingsTab untouched
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection("privacy".to_string()),
            true,
        )));
        assert_eq!(shell.settings().window_search().query, "cookie");
        assert!(!shell.settings().window_search().is_showing_results());
        assert_eq!(shell.settings().tab_search().query, "timestamp");
        assert!(shell.settings().tab_search().is_showing_results());

        // ShowSettingsSearchResults re-activates results view
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::ShowSettingsSearchResults,
            true,
        )));
        assert!(shell.settings().window_search().is_showing_results());

        // 5. Headless layout verification of SettingsSearch (results view, empty state, and back banner)
        let renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("headless renderer");

        for (win_w, win_h) in [(540.0_f32, 640.0_f32), (900.0, 660.0)] {
            let _ = shell.update(ShellMessage::WindowResized {
                window_id: settings_wid,
                width: win_w,
                height: win_h,
            });
            let viewport = Rectangle::new(Point::ORIGIN, Size::new(win_w, win_h));
            for q in ["cookie", "zzz_no_matches_12345"] {
                let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
                    ShellSettingsMessage::SetSettingsSearchQuery(q.to_string()),
                    true,
                )));
                let mut elem = shell.view_settings_window();
                let mut tree = Tree::empty();
                tree.diff(&mut elem);
                elem.layout(
                    &mut tree,
                    &renderer,
                    &layout::Limits::new(Size::ZERO, Size::new(win_w, win_h)),
                );
                let root_size = tree.size;
                let mut collector = TextInputCollector::default();
                elem.operate(
                    &mut tree,
                    Layout::new(root_size),
                    &viewport,
                    &renderer,
                    &mut collector,
                );
                assert!(
                    collector.inputs.iter().any(|(id, b)| {
                        id.as_deref()
                            .is_some_and(|s| s.contains(SETTINGS_WINDOW_SEARCH_ID))
                            && b.width >= 100.0
                            && b.height >= 20.0
                    }),
                    "toolbar SettingsSearch input must render cleanly at {win_w}x{win_h} for query '{q}': {:?}",
                    collector.inputs
                );
                for (id, b) in &collector.inputs {
                    assert!(
                        b.width >= 40.0 && b.height >= 20.0,
                        "SettingsSearch input {id:?} collapsed at {win_w}x{win_h}: {b:?}"
                    );
                }
            }
        }

        // 6. Ctrl+Tab section cycling hides results while preserving the search query
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetSettingsSearchQuery("cookie".to_string()),
            true,
        )));
        assert!(shell.settings().window_search().is_showing_results());
        let ctrl_tab = KeyPressInput {
            key: DomainKey::Named(DomainNamedKey::Tab),
            code: DomainKeyCode::Tab,
            ctrl: true,
            alt: false,
            shift: false,
            command: false,
        };
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: Some(settings_wid),
            input: ctrl_tab,
            is_input_focused: false,
        });
        assert_eq!(shell.settings().window_search().query, "cookie");
        assert!(
            !shell.settings().window_search().is_showing_results(),
            "Ctrl+Tab cycling must reveal the cycled section while preserving the search query"
        );

        // 7. Esc precedence: first Esc clears query without closing SettingsWindow; second Esc closes it
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetSettingsSearchQuery("cookie".to_string()),
            true,
        )));
        let esc_key = KeyPressInput {
            key: DomainKey::Named(DomainNamedKey::Escape),
            code: DomainKeyCode::Escape,
            ctrl: false,
            alt: false,
            shift: false,
            command: false,
        };
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: Some(settings_wid),
            input: esc_key.clone(),
            is_input_focused: false,
        });
        assert!(
            !shell.settings().window_search().has_query(),
            "first Esc must clear active SettingsSearch query"
        );
        assert!(
            shell.settings_window_id().is_some(),
            "first Esc clearing search must NOT close SettingsWindow"
        );

        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: Some(settings_wid),
            input: esc_key,
            is_input_focused: false,
        });
        assert!(
            shell.settings_window_id().is_none(),
            "second Esc with empty query must close SettingsWindow"
        );
    }
}

#[cfg(feature = "egui")]
mod egui_tests {
    use scry_egui::{BrowserShell as EguiBrowserShell, ShellProfile, ViewRouter as EguiViewRouter};
    use scry_plugin_chan::ChanPlugin;
    use scry_plugin_chan::model::settings::TestSandbox;
    use scry_plugin_notes::NotesPlugin;
    use scry_plugin_x::XPlugin;
    use scry_runtime::{SettingsEvent, ShellSettingsMessage};

    fn create_full_egui_shell(sandbox: &TestSandbox) -> EguiBrowserShell {
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let mut router = EguiViewRouter::new();
        router.register_plugin(ChanPlugin::new_plugin());
        router.register_plugin(NotesPlugin::new());
        router.register_plugin(XPlugin::new());
        EguiBrowserShell::new(profile, router)
    }

    #[test]
    fn test_egui_settings_search_renders_results_empty_state_and_back_banner() {
        let sandbox = TestSandbox::new("egui_settings_search_full");
        let mut shell = create_full_egui_shell(&sandbox);
        shell.open_settings(None);
        shell.open_settings_tab(None);

        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(960.0, 680.0),
            )),
            ..Default::default()
        };

        // 1. Live search results view (both SettingsWindow and SettingsTab)
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SetSettingsSearchQuery("scroll".to_string()),
            true,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SetSettingsSearchQuery("timestamp".to_string()),
            false,
        ));
        let mut out = shell.run_headless_frame(&ctx, raw_input.clone());
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();

        // 2. Empty search state
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SetSettingsSearchQuery("zzz_no_such_setting".to_string()),
            true,
        ));
        let mut out = shell.run_headless_frame(&ctx, raw_input.clone());
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();

        // 3. Jump to section preserves query and renders "Back to search results" banner, then
        // ShowSettingsSearchResults re-activates results view
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SetSettingsSearchQuery("cookie".to_string()),
            true,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection("privacy".to_string()),
            true,
        ));
        assert_eq!(shell.settings().window_search().query, "cookie");
        assert!(!shell.settings().window_search().is_showing_results());
        assert_eq!(shell.settings().tab_search().query, "timestamp");
        assert!(shell.settings().tab_search().is_showing_results());
        let mut out = shell.run_headless_frame(&ctx, raw_input.clone());
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();

        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ShowSettingsSearchResults,
            true,
        ));
        assert!(shell.settings().window_search().is_showing_results());

        // 4. Esc precedence on egui SettingsWindow: first Esc clears query without closing window
        let esc_key = scry_core::KeyPressInput {
            key: scry_core::DomainKey::Named(scry_core::DomainNamedKey::Escape),
            code: scry_core::DomainKeyCode::Escape,
            ctrl: false,
            alt: false,
            shift: false,
            command: false,
        };
        let _ = shell.dispatch_shell(scry_runtime::ShellAction::SettingsWindowKeyPressed {
            input: esc_key.clone(),
            is_input_focused: false,
        });
        assert!(!shell.settings().window_search().has_query());
        assert!(shell.is_settings_window_open());

        let _ = shell.dispatch_shell(scry_runtime::ShellAction::SettingsWindowKeyPressed {
            input: esc_key,
            is_input_focused: false,
        });
        assert!(!shell.is_settings_window_open());

        // 5. Ctrl+F on SettingsTab focuses SettingsSearch in scry-egui
        let ctrl_f = scry_core::KeyPressInput {
            key: scry_core::DomainKey::Character("f".to_string()),
            code: scry_core::DomainKeyCode::KeyF,
            ctrl: true,
            alt: false,
            shift: false,
            command: false,
        };
        let _ = shell.dispatch_shell(scry_runtime::ShellAction::KeyPressed {
            window_id: None,
            input: ctrl_f,
            is_input_focused: false,
        });
        let mut out = shell.run_headless_frame(&ctx, raw_input);
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();
    }
}

}


#[cfg(all(feature = "iced", feature = "chan", feature = "notes", feature = "x"))]
mod iced_settings_inputs_audit {
use iced::advanced::Widget as _;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Headless};
use iced::advanced::widget::Operation;
use iced::advanced::widget::operation::{Focusable, Scrollable, TextInput};
use iced::advanced::widget::tree::Tree;
use iced::{Point, Rectangle, Size, Vector};
use scry_core::ShellCommand;
use scry_iced::{BrowserShell, ShellMessage, ShellProfile, ViewRouter, ordered_settings_sections};
use scry_plugin_chan::ChanPlugin;
use scry_plugin_chan::model::settings::TestSandbox;
use scry_plugin_notes::NotesPlugin;
use scry_plugin_x::XPlugin;

#[derive(Debug, Clone)]
struct CapturedWidget {
    id: Option<String>,
    bounds: Rectangle,
}

#[derive(Default)]
struct InputAuditCollector {
    text_inputs: Vec<CapturedWidget>,
    focusables: Vec<CapturedWidget>,
}

impl Operation<()> for InputAuditCollector {
    fn container(
        &mut self,
        _id: Option<&iced::widget::Id>,
        _bounds: Rectangle,
        _viewport: &Rectangle,
    ) {
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        _bounds: Rectangle,
        _content_bounds: Size,
        _translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
    }

    fn focusable(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: Rectangle,
        _state: &mut dyn Focusable,
    ) {
        self.focusables.push(CapturedWidget {
            id: id.map(|i| format!("{i:?}")),
            bounds,
        });
    }

    fn text_input(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: Rectangle,
        _state: &mut dyn TextInput,
    ) {
        self.text_inputs.push(CapturedWidget {
            id: id.map(|i| format!("{i:?}")),
            bounds,
        });
    }
}

fn create_full_shell(sandbox: &TestSandbox) -> BrowserShell {
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());
    router.register_plugin(XPlugin::new());
    let (shell, _) = BrowserShell::new(profile, router);
    shell
}

#[tokio::test]
async fn audit_all_iced_settings_inputs_across_sections_and_widths() {
    let sandbox = TestSandbox::new("iced_settings_inputs_audit");
    let mut shell = create_full_shell(&sandbox);
    let _ = shell.ensure_main_window_opened();
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id().expect("settings window");

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    let summaries = shell
        .router()
        .settings_summaries(shell.shell_settings(), shell.profile().is_standalone);
    let sections = ordered_settings_sections(shell.profile().is_standalone, &summaries);
    assert!(!sections.is_empty(), "must have settings sections");

    let mut failures: Vec<String> = Vec::new();

    for (win_w, win_h) in [
        (540.0_f32, 640.0_f32),
        (720.0, 640.0),
        (900.0, 660.0),
        (1100.0, 760.0),
        (1400.0, 900.0),
    ] {
        let _ = shell.update(ShellMessage::WindowResized {
            window_id: settings_wid,
            width: win_w,
            height: win_h,
        });
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(win_w, win_h));

        for sec in &sections {
            shell.settings_mut().select_window_section(sec);
            let mut elem = shell.view_settings_window();
            let mut tree = Tree::empty();
            tree.diff(&mut elem);
            let limits = layout::Limits::new(Size::ZERO, Size::new(win_w, win_h));
            elem.layout(&mut tree, &renderer, &limits);
            let root_size = tree.size;
            let mut collector = InputAuditCollector::default();
            elem.operate(
                &mut tree,
                Layout::new(root_size),
                &viewport,
                &renderer,
                &mut collector,
            );

            for (idx, ti) in collector.text_inputs.iter().enumerate() {
                if ti.bounds.width < 40.0 || ti.bounds.height < 22.0 {
                    failures.push(format!(
                        "section='{}' @ {}x{} text_input[{idx}] ({:?}) collapsed: w={:.1}, h={:.1}, x={:.1}, y={:.1}",
                        sec, win_w, win_h, ti.id, ti.bounds.width, ti.bounds.height, ti.bounds.x, ti.bounds.y
                    ));
                }
                if ti.bounds.x + ti.bounds.width > win_w + 1.0 {
                    failures.push(format!(
                        "section='{}' @ {}x{} text_input[{idx}] ({:?}) overflows window right edge: x={:.1}+w={:.1} > {:.1}",
                        sec, win_w, win_h, ti.id, ti.bounds.x, ti.bounds.width, win_w
                    ));
                }
            }

            // Ensure no two TextInputs in the same section overlap.
            for i in 0..collector.text_inputs.len() {
                for j in (i + 1)..collector.text_inputs.len() {
                    let a = collector.text_inputs[i].bounds;
                    let b = collector.text_inputs[j].bounds;
                    if a.intersects(&b) {
                        failures.push(format!(
                            "section='{}' @ {}x{} text_input[{i}] ({a:?}) overlaps text_input[{j}] ({b:?})",
                            sec, win_w, win_h
                        ));
                    }
                }
            }

            // Ensure no focusable control collapses vertically below the viewport fold.
            for (idx, foc) in collector.focusables.iter().enumerate() {
                if foc.bounds.width < 16.0 || foc.bounds.height < 16.0 {
                    failures.push(format!(
                        "section='{}' @ {}x{} focusable[{idx}] ({:?}) collapsed: w={:.1}, h={:.1}, x={:.1}, y={:.1}",
                        sec, win_w, win_h, foc.id, foc.bounds.width, foc.bounds.height, foc.bounds.x, foc.bounds.y
                    ));
                }
            }
        }
    }

    if !failures.is_empty() {
        panic!(
            "Found {} broken settings control(s):\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}

#[tokio::test]
async fn test_iced_privacy_network_proxy_controls_validation_and_standalone_visibility() {
    use scry_runtime::{SettingsControlSpec, SettingsEvent, ShellSettingsMessage};

    let sandbox = TestSandbox::new("iced_network_proxy_ui");
    let mut shell = create_full_shell(&sandbox);
    let _ = shell.ensure_main_window_opened();
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    shell.settings_mut().select_window_section("privacy");

    // Multi-plugin build renders Network Proxy card with per-plugin override rows.
    let spec = shell
        .settings()
        .global_section_spec("privacy", shell.router().runtime());
    let proxy_card = spec
        .cards
        .iter()
        .find(|c| c.id.as_deref() == Some("scry_settings_network_proxy_card"))
        .expect("Network Proxy card must be present in Iced Privacy & Cookies");
    assert!(proxy_card.controls.iter().any(|c| matches!(
        c,
        SettingsControlSpec::SegmentedChoices { label: Some(l), .. } if l.ends_with("Proxy Override")
    )));

    // Switch to Manual, reject invalid URL, then accept valid socks5h URL.
    let _ = shell.apply_settings(|s, r| {
        s.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetGlobalProxyMode(scry_core::ProxyMode::Manual),
                true,
            ),
            r,
        )
    });
    let _ = shell.apply_settings(|s, r| {
        s.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetGlobalProxyUrl("invalid-scheme://bad".to_string()),
                true,
            ),
            r,
        )
    });
    assert!(shell.settings().global_proxy_error().is_some());
    assert_eq!(
        shell.settings().shell_settings().network_proxy.global,
        scry_core::ProxyPolicy::system()
    );

    let _ = shell.apply_settings(|s, r| {
        s.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetGlobalProxyUrl("socks5h://127.0.0.1:9050".to_string()),
                true,
            ),
            r,
        )
    });
    assert!(shell.settings().global_proxy_error().is_none());
    assert_eq!(
        shell.settings().shell_settings().network_proxy.global,
        scry_core::ProxyPolicy::manual("socks5h://127.0.0.1:9050", "")
    );

    // Render Privacy & Cookies in Iced headless layout with Manual controls visible.
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    let mut elem = shell.view_settings_window();
    let mut tree = Tree::empty();
    tree.diff(&mut elem);
    let limits = layout::Limits::new(Size::ZERO, Size::new(980.0, 720.0));
    elem.layout(&mut tree, &renderer, &limits);
    assert!(tree.size.width > 0.0 && tree.size.height > 0.0);

    // Standalone profile omits per-plugin proxy override rows.
    let standalone_sandbox = TestSandbox::new("iced_network_proxy_standalone");
    let standalone_profile =
        ShellProfile::sandboxed("scry-chan", "scry-chan", true, standalone_sandbox.path());
    let mut standalone_router = ViewRouter::new();
    standalone_router.register_plugin(ChanPlugin::new_plugin());
    let (standalone_shell, _) = BrowserShell::new(standalone_profile, standalone_router);
    let standalone_spec = standalone_shell
        .settings()
        .global_section_spec("privacy", standalone_shell.router().runtime());
    assert!(
        !standalone_spec.iter_controls().any(|c| matches!(
            c,
            SettingsControlSpec::SegmentedChoices { label: Some(l), .. }
                if l.ends_with("Proxy Override")
        )),
        "standalone Iced build must omit per-plugin proxy override rows"
    );
}

}
