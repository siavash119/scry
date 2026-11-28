use std::path::{Path, PathBuf};

use bough_core::{CompiledKeybinds, CompiledPluginKeybinds, ShellCommand};
use bough_plugin_x::{XPlugin, X_PLUGIN_ID};
use bough_runtime::PluginCore;

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_rs_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

fn strip_cfg_test_module(src: &str) -> &str {
    for marker in ["#[cfg(test)]", "#[cfg(all(test"] {
        if let Some(idx) = src.find(marker) {
            return &src[..idx];
        }
    }
    src
}

#[test]
fn x_plugin_zero_unwrap_zero_cross_toolkit_contamination_and_zero_keybind_collisions() {
    let crate_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src_dir = crate_root.join("src");

    // 1. Zero `.unwrap(` or `.expect(` in all production code of `bough-plugin-x`
    let mut all_rs = Vec::new();
    collect_rs_files(&src_dir, &mut all_rs);
    assert!(!all_rs.is_empty());
    for file in &all_rs {
        let raw = std::fs::read_to_string(file).expect("read rs");
        let prod = strip_cfg_test_module(&raw);
        assert!(
            !prod.contains(".unwrap("),
            "Production .unwrap() found in {}",
            file.display()
        );
        assert!(
            !prod.contains(".expect("),
            "Production .expect() found in {}",
            file.display()
        );
    }

    // 2. Zero `iced` tokens in toolkit-free modules (`model`, `client`, `core`, `cli.rs`) and `egui_view`
    let mut non_iced = Vec::new();
    for rel in ["model", "client", "core", "egui_view"] {
        collect_rs_files(&src_dir.join(rel), &mut non_iced);
    }
    non_iced.push(src_dir.join("cli.rs"));
    for file in &non_iced {
        let raw = std::fs::read_to_string(file).expect("read non-iced rs");
        let prod = strip_cfg_test_module(&raw);
        for banned in [
            "bough_iced",
            "iced::",
            "use iced",
            "crate::iced_view",
            "tiny_skia",
            "tiny-skia",
        ] {
            assert!(
                !prod.contains(banned),
                "{} must not import or reference Iced ('{banned}')",
                file.display()
            );
        }
    }

    // 3. Zero `egui` tokens in toolkit-free modules (`model`, `client`, `core`, `cli.rs`) and `iced_view`
    let mut non_egui = Vec::new();
    for rel in ["model", "client", "core", "iced_view"] {
        collect_rs_files(&src_dir.join(rel), &mut non_egui);
    }
    non_egui.push(src_dir.join("cli.rs"));
    for file in &non_egui {
        let raw = std::fs::read_to_string(file).expect("read non-egui rs");
        let prod = strip_cfg_test_module(&raw);
        for banned in [
            "bough_egui",
            "egui::",
            "use egui",
            "eframe::",
            "use eframe",
            "egui_virtual_list",
            "crate::egui_view",
        ] {
            assert!(
                !prod.contains(banned),
                "{} must not import or reference egui ('{banned}')",
                file.display()
            );
        }
    }

    // 4. Zero keybind collisions with ShellCommand defaults
    let plugin = XPlugin::new();
    let specs = plugin.keybind_specs();
    let compiled = CompiledPluginKeybinds::compile(&specs, &Default::default());
    let shell_kb = CompiledKeybinds::<ShellCommand>::default();
    let collisions = compiled.detect_shell_collisions(X_PLUGIN_ID, &shell_kb);
    assert!(
        collisions.is_empty(),
        "XPlugin keybind specs must not collide with ShellCommand defaults: {collisions:?}"
    );

    // 5. Standalone `rschan` root Cargo.toml must remain completely untouched by `bough-plugin-x`
    let ws_cargo = std::fs::read_to_string(crate_root.join("../../Cargo.toml")).expect("root toml");
    let rschan_section = ws_cargo
        .split("[package]")
        .nth(1)
        .unwrap_or("");
    assert!(
        !rschan_section.contains("bough-plugin-x"),
        "Standalone rschan must remain locked exclusively to ChanPlugin"
    );
}
