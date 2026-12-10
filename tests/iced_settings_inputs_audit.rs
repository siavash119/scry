#![cfg(all(feature = "iced", feature = "chan", feature = "notes", feature = "x"))]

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
