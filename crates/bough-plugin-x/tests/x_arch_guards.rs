use std::collections::HashSet;
use std::path::{Path, PathBuf};

use bough_core::{CompiledKeybinds, CompiledPluginKeybinds, KeybindSequence, ShellCommand};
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

    // 4. Zero hardcoded keybinding reminder strings in UI & core copy files
    let mut copy_files = Vec::new();
    for rel in ["core", "iced_view", "egui_view"] {
        collect_rs_files(&src_dir.join(rel), &mut copy_files);
    }
    for file in &copy_files {
        let raw = std::fs::read_to_string(file).expect("read copy rs");
        let prod = strip_cfg_test_module(&raw);
        for banned_hint in [
            "(Ctrl+",
            "(Alt+",
            "(Shift+",
            "[Ctrl+",
            "[Alt+",
            "press Enter",
            "or Enter",
        ] {
            assert!(
                !prod.contains(banned_hint),
                "{} must not hardcode keybind reminder '{banned_hint}' in UI labels",
                file.display()
            );
        }
    }

    // 4b. Zero hardcoded `https://x.com` URLs outside `endpoints.rs` and `route.rs`
    for file in &all_rs {
        let fname = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if matches!(fname, "endpoints.rs" | "route.rs") {
            continue;
        }
        let raw = std::fs::read_to_string(file).expect("read rs");
        let prod = strip_cfg_test_module(&raw);
        assert!(
            !prod.contains("https://x.com"),
            "{} must route all X URLs/Referers through XEndpoints instead of hardcoding 'https://x.com'",
            file.display()
        );
    }

    // 5. Complete mouseless keybind registry + zero ShellCommand collisions + zero intra-plugin conflicts
    let plugin = XPlugin::new();
    let specs = plugin.keybind_specs();
    let action_ids: HashSet<&str> = specs.iter().map(|s| s.action_id.as_str()).collect();
    for required_action in [
        "stream_next",
        "stream_prev",
        "stream_top",
        "stream_bottom",
        "stream_activate",
        "stream_zoom_media",
        "stream_jump_back",
        "stream_jump_forward",
        "media_tile_1",
        "media_tile_2",
        "media_tile_3",
        "media_tile_4",
        "media_tile_prev",
        "media_tile_next",
        "toggle_inline_expand",
        "activate_quoted_post",
        "toggle_hide_reposts",
        "toggle_media_only",
        "toggle_thread_mode",
        "toggle_auto_refresh",
        "prev_subtab",
        "next_subtab",
        "toggle_location_picker",
        "refresh_stream",
        "toggle_pin_thread",
        "open_composer",
        "reply_focused_post",
        "quote_focused_post",
        "like_focused_post",
        "bookmark_focused_post",
        "repost_focused_post",
        "delete_focused_post",
        "submit_composer",
        "toggle_composer_long_form",
        "paste_composer_clipboard",
        "attach_composer_file",
    ] {
        assert!(
            action_ids.contains(required_action),
            "XPlugin::keybind_specs() is missing mouseless action '{required_action}'"
        );
    }

    let mut seen_seqs: Vec<(String, KeybindSequence)> = Vec::new();
    for spec in &specs {
        assert!(
            !spec.default_sequences.is_empty(),
            "Action '{}' must declare at least one default key sequence",
            spec.action_id
        );
        for raw in &spec.default_sequences {
            let parsed = KeybindSequence::parse(raw)
                .unwrap_or_else(|| panic!("Invalid sequence '{raw}' on '{}'", spec.action_id));
            for (prev_action, prev_seq) in &seen_seqs {
                if prev_action != &spec.action_id {
                    assert!(
                        !prev_seq.conflicts_with(&parsed),
                        "Intra-plugin keybind conflict between '{}' ({:?}) and '{}' ({:?})",
                        prev_action,
                        prev_seq,
                        spec.action_id,
                        parsed
                    );
                }
            }
            seen_seqs.push((spec.action_id.clone(), parsed));
        }
    }

    let compiled = CompiledPluginKeybinds::compile(&specs, &Default::default());
    let shell_kb = CompiledKeybinds::<ShellCommand>::default();
    let collisions = compiled.detect_shell_collisions(X_PLUGIN_ID, &shell_kb);
    assert!(
        collisions.is_empty(),
        "XPlugin keybind specs must not collide with ShellCommand defaults: {collisions:?}"
    );

    // 6. Standalone `rschan` root Cargo.toml must remain completely untouched by `bough-plugin-x`
    let ws_cargo = std::fs::read_to_string(crate_root.join("../../Cargo.toml")).expect("root toml");
    let rschan_section = ws_cargo.split("[package]").nth(1).unwrap_or("");
    assert!(
        !rschan_section.contains("bough-plugin-x"),
        "Standalone rschan must remain locked exclusively to ChanPlugin"
    );
}
