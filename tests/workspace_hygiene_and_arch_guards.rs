use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Yields `(1_based_line_number, line)` for all non-comment production lines before any
/// `#[cfg(test)]` / `#![cfg(test)]` / `#[cfg(all(test...))]` module boundary.
fn prod_code_lines(source: &str) -> impl Iterator<Item = (usize, &str)> {
    let before_test = source
        .split("#![cfg(test)]")
        .next()
        .unwrap_or(source)
        .split("#[cfg(test)]")
        .next()
        .unwrap_or(source)
        .split("#[cfg(all(test")
        .next()
        .unwrap_or(source);
    before_test
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .map(|(idx, line)| (idx + 1, line))
}

fn strip_cfg_test_module(source: &str) -> String {
    prod_code_lines(source)
        .map(|(_, line)| line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn strip_launch_standalone_macro(source: &str) -> String {
    let Some(start) = source.find("macro_rules! launch_standalone") else {
        return source.to_string();
    };
    let mut depth = 0usize;
    let mut saw_open = false;
    let mut end = source.len();
    for (offset, ch) in source[start..].char_indices() {
        if ch == '{' {
            depth += 1;
            saw_open = true;
        } else if ch == '}' && depth > 0 {
            depth -= 1;
            if saw_open && depth == 0 {
                end = start + offset + ch.len_utf8();
                break;
            }
        }
    }
    format!("{}{}", &source[..start], &source[end..])
}

fn parse_toml_section_lines(toml_src: &str, section_header: &str) -> Vec<String> {
    let mut in_section = false;
    let mut out = Vec::new();
    for raw_line in toml_src.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line == section_header;
            continue;
        }
        if in_section {
            out.push(line.to_string());
        }
    }
    out
}

fn parse_toml_section_raw(toml_src: &str, section_header: &str) -> String {
    parse_toml_section_lines(toml_src, section_header).join("\n")
}

fn strip_case_insensitive(haystack: &str, needle_lower: &str) -> String {
    let lower = haystack.to_ascii_lowercase();
    let mut out = String::with_capacity(haystack.len());
    let mut cursor = 0;
    while let Some(pos) = lower[cursor..].find(needle_lower) {
        let abs = cursor + pos;
        out.push_str(&haystack[cursor..abs]);
        cursor = abs + needle_lower.len();
    }
    out.push_str(&haystack[cursor..]);
    out
}

fn parse_toml_section_keys(toml_src: &str, section_header: &str) -> BTreeSet<String> {
    let mut in_section = false;
    let mut keys = BTreeSet::new();
    for raw_line in toml_src.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line == section_header;
            continue;
        }
        if in_section
            && let Some((lhs, _rhs)) = line.split_once('=')
        {
            let dep_key = lhs.trim().split('.').next().unwrap_or("").trim();
            if !dep_key.is_empty() {
                keys.insert(dep_key.to_string());
            }
        }
    }
    keys
}

#[test]
fn workspace_zero_legacy_names_across_all_paths_and_files() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let legacy_one = ["bou", "gh"].concat();
    let legacy_two = ["rsc", "han"].concat();
    let iced_modifiers_ident = ["Modifiers", "Changed"].concat();
    let english_past_tense = ["bou", "ght"].concat();

    let required_entries = [
        "Cargo.toml",
        "src",
        "crates",
        "tests",
        "docs",
        "scripts",
        "AGENTS.md",
        "CODING_STANDARDS.md",
        "GLOSSARY-MAP.md",
        "GLOSSARY.md",
        "README.md",
        "LICENSE",
        ".gitignore",
    ];
    for entry in required_entries {
        assert!(
            ws_root.join(entry).exists(),
            "Expected workspace entry `{entry}` to exist"
        );
    }

    let git_ls = std::process::Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(ws_root)
        .output()
        .expect("execute git ls-files -z");
    assert!(
        git_ls.status.success(),
        "`git ls-files -z` must exit 0, stderr: {}",
        String::from_utf8_lossy(&git_ls.stderr)
    );
    let rel_paths: Vec<PathBuf> = git_ls
        .stdout
        .split(|&b| b == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let s = std::str::from_utf8(entry).expect("tracked git path must be valid UTF-8");
            PathBuf::from(s)
        })
        .collect();
    assert!(
        rel_paths.len() > 100,
        "Expected > 100 tracked files from `git ls-files -z`, got {}",
        rel_paths.len()
    );

    let mut path_violations = Vec::new();
    let mut content_violations = Vec::new();
    for rel in &rel_paths {
        let lower_path = rel.to_string_lossy().to_ascii_lowercase();
        if lower_path.contains(&legacy_one) || lower_path.contains(&legacy_two) {
            path_violations.push(rel.display().to_string());
        }

        let full_path = ws_root.join(rel);
        if !full_path.is_file() {
            continue;
        }
        let bytes = std::fs::read(&full_path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", rel.display()));
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        for (line_idx, line) in text.lines().enumerate() {
            let without_modifiers = line.replace(&iced_modifiers_ident, "");
            let scrubbed = strip_case_insensitive(&without_modifiers, &english_past_tense);
            let lower = scrubbed.to_ascii_lowercase();
            if lower.contains(&legacy_one) || lower.contains(&legacy_two) {
                content_violations.push(format!("{}:{}: {}", rel.display(), line_idx + 1, line));
            }
        }
    }

    assert!(
        path_violations.is_empty() && content_violations.is_empty(),
        "Legacy naming violations detected!\nPath violations ({}):\n  {}\nContent violations ({}):\n  {}",
        path_violations.len(),
        path_violations.join("\n  "),
        content_violations.len(),
        content_violations.join("\n  "),
    );
}

#[test]
fn twelve_package_workspace_architecture_and_zero_panic_invariants() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"));

    // 1. Verify all 15 workspace packages are present and non-empty with zero production `.unwrap(` / `.expect(`
    let package_src_dirs = [
        "src",
        "crates/scry-core/src",
        "crates/scry-plugin-sdk/src",
        "crates/scry-runtime/src",
        "crates/scry-iced/src",
        "crates/scry-egui/src",
        "crates/scry-plugin-notes/src",
        "crates/scry-plugin-chan/src",
        "crates/scry-plugin-x/src",
        "crates/scry-plugin-reddit/src",
        "crates/scry-plugin-rss/src",
        "crates/scry-plugin-hn/src",
        "crates/scry-plugin-forum/src",
        "crates/scry-chan/src",
        "crates/scry-x/src",
    ];
    assert_eq!(package_src_dirs.len(), 15);

    let root_toml =
        std::fs::read_to_string(ws_root.join("Cargo.toml")).expect("read root Cargo.toml");
    for expected_member in [
        "\".\"",
        "\"crates/scry-core\"",
        "\"crates/scry-plugin-sdk\"",
        "\"crates/scry-runtime\"",
        "\"crates/scry-iced\"",
        "\"crates/scry-egui\"",
        "\"crates/scry-plugin-notes\"",
        "\"crates/scry-plugin-chan\"",
        "\"crates/scry-plugin-x\"",
        "\"crates/scry-plugin-reddit\"",
        "\"crates/scry-plugin-rss\"",
        "\"crates/scry-plugin-hn\"",
        "\"crates/scry-plugin-forum\"",
        "\"crates/scry-chan\"",
        "\"crates/scry-x\"",
    ] {
        assert!(
            root_toml.contains(expected_member),
            "Root Cargo.toml [workspace].members missing {expected_member}"
        );
    }

    let mut all_prod_rs = Vec::new();
    for rel_dir in package_src_dirs {
        let dir = ws_root.join(rel_dir);
        assert!(dir.is_dir(), "Missing package source directory {}", dir.display());
        let before = all_prod_rs.len();
        collect_rs_files(&dir, &mut all_prod_rs);
        assert!(
            all_prod_rs.len() > before,
            "Package source directory {} must contain .rs files",
            dir.display()
        );
    }

    for file in &all_prod_rs {
        let rel = file.strip_prefix(ws_root).unwrap_or(file);
        let raw = std::fs::read_to_string(file).expect("read production .rs file");
        let prod = strip_cfg_test_module(&raw);
        assert!(
            !prod.contains(".unwrap("),
            "Production .unwrap() found in {}",
            rel.display()
        );
        assert!(
            !prod.contains(".expect("),
            "Production .expect() found in {}",
            rel.display()
        );
    }

    // 2. `crates/scry-core/Cargo.toml` [dependencies] contains ONLY `serde` and `serde_json`
    let core_toml = std::fs::read_to_string(ws_root.join("crates/scry-core/Cargo.toml"))
        .expect("read scry-core Cargo.toml");
    let core_deps = parse_toml_section_keys(&core_toml, "[dependencies]");
    let expected_core_deps: BTreeSet<String> =
        ["serde".to_string(), "serde_json".to_string()].into_iter().collect();
    assert_eq!(
        core_deps, expected_core_deps,
        "scry-core [dependencies] must contain strictly serde and serde_json"
    );

    // 3. `scry-core`, `scry-plugin-sdk`, and `scry-runtime` have zero `iced` or `egui` imports/dependencies
    let sdk_toml = std::fs::read_to_string(ws_root.join("crates/scry-plugin-sdk/Cargo.toml"))
        .expect("read scry-plugin-sdk Cargo.toml");
    let runtime_toml = std::fs::read_to_string(ws_root.join("crates/scry-runtime/Cargo.toml"))
        .expect("read scry-runtime Cargo.toml");
    for (label, manifest) in [
        ("crates/scry-core/Cargo.toml", &core_toml),
        ("crates/scry-plugin-sdk/Cargo.toml", &sdk_toml),
        ("crates/scry-runtime/Cargo.toml", &runtime_toml),
    ] {
        for banned in [
            "iced",
            "scry-iced",
            "egui",
            "eframe",
            "scry-egui",
            "wgpu",
            "tiny-skia",
            "rfd",
        ] {
            assert!(
                !manifest.contains(banned),
                "{label} must not depend on GUI toolkit crate `{banned}`"
            );
        }
    }

    // 3b. Site plugins depend on `scry-plugin-sdk` (never `scry-runtime` in `[dependencies]`)
    // so editing `ShellCore` / `RuntimeRouter` / `SettingsController` never triggers plugin rebuilds.
    for plugin_crate in [
        "scry-plugin-notes",
        "scry-plugin-chan",
        "scry-plugin-x",
        "scry-plugin-reddit",
        "scry-plugin-rss",
        "scry-plugin-hn",
        "scry-plugin-forum",
    ] {
        let manifest_path = ws_root.join(format!("crates/{plugin_crate}/Cargo.toml"));
        let manifest = std::fs::read_to_string(&manifest_path).expect("read plugin Cargo.toml");
        let deps = parse_toml_section_keys(&manifest, "[dependencies]");
        assert!(
            deps.contains("scry-plugin-sdk"),
            "crates/{plugin_crate}/Cargo.toml [dependencies] must depend on `scry-plugin-sdk`"
        );
        assert!(
            !deps.contains("scry-runtime"),
            "crates/{plugin_crate}/Cargo.toml [dependencies] must not depend on `scry-runtime` (use `scry-plugin-sdk`; `scry-runtime` is allowed in `[dev-dependencies]` only)"
        );
    }

    let mut toolkit_free_rs = Vec::new();
    collect_rs_files(&ws_root.join("crates/scry-core/src"), &mut toolkit_free_rs);
    collect_rs_files(&ws_root.join("crates/scry-plugin-sdk/src"), &mut toolkit_free_rs);
    collect_rs_files(&ws_root.join("crates/scry-runtime/src"), &mut toolkit_free_rs);
    for file in &toolkit_free_rs {
        let rel = file.strip_prefix(ws_root).unwrap_or(file);
        let raw_prod = strip_cfg_test_module(&std::fs::read_to_string(file).expect("read rs"));
        // Even inside declarative launcher macros, direct toolkit `use` imports & GPU crates are forbidden:
        for always_banned in [
            "use iced",
            "use egui",
            "eframe",
            "egui_extras",
            "egui_virtual_list",
            "egui_wgpu",
            "wgpu",
            "tiny_skia",
            "tiny-skia",
        ] {
            assert!(
                !raw_prod.contains(always_banned),
                "{} must remain toolkit-free (found `{always_banned}`)",
                rel.display()
            );
        }
        let prod = if rel == Path::new("crates/scry-runtime/src/lib.rs") {
            strip_launch_standalone_macro(&raw_prod)
        } else {
            raw_prod
        };
        for banned in ["scry_iced", "iced::", "scry_egui", "egui::"] {
            assert!(
                !prod.contains(banned),
                "{} must remain toolkit-free outside caller-expanded launch_standalone! (found `{banned}`)",
                rel.display()
            );
        }
    }

    // 4. `scry-iced` has zero `egui`/`eframe`/`scry-egui` imports/dependencies
    let iced_toml = std::fs::read_to_string(ws_root.join("crates/scry-iced/Cargo.toml"))
        .expect("read scry-iced Cargo.toml");
    for banned in [
        "egui",
        "eframe",
        "scry-egui",
        "egui_virtual_list",
        "egui_extras",
        "egui-wgpu",
    ] {
        assert!(
            !iced_toml.contains(banned),
            "crates/scry-iced/Cargo.toml must not reference `{banned}`"
        );
    }
    let mut iced_rs = Vec::new();
    collect_rs_files(&ws_root.join("crates/scry-iced/src"), &mut iced_rs);
    for file in &iced_rs {
        let rel = file.strip_prefix(ws_root).unwrap_or(file);
        let prod = strip_cfg_test_module(&std::fs::read_to_string(file).expect("read iced rs"));
        for banned in [
            "scry_egui",
            "egui::",
            "use egui",
            "eframe",
            "egui_extras",
            "egui_virtual_list",
            "egui_wgpu",
        ] {
            assert!(
                !prod.contains(banned),
                "{} must not import egui (`{banned}`)",
                rel.display()
            );
        }
    }

    // 5. `scry-egui` has zero `iced`/`scry-iced` imports/dependencies, and `egui_extras` never enables `http` or `all_loaders`
    let egui_toml = std::fs::read_to_string(ws_root.join("crates/scry-egui/Cargo.toml"))
        .expect("read scry-egui Cargo.toml");
    for banned in ["iced", "scry-iced", "tiny-skia", "tiny_skia"] {
        assert!(
            !egui_toml.contains(banned),
            "crates/scry-egui/Cargo.toml must not reference `{banned}`"
        );
    }
    let ws_deps_raw = parse_toml_section_raw(&root_toml, "[workspace.dependencies]");
    let egui_extras_line = ws_deps_raw
        .lines()
        .find(|l| l.starts_with("egui_extras"))
        .expect("workspace egui_extras dependency line");
    assert!(
        egui_extras_line.contains("default-features = false"),
        "workspace egui_extras must disable default features: {egui_extras_line}"
    );
    for banned_http in ["\"http\"", "\"all_loaders\"", "ehttp"] {
        assert!(
            !egui_extras_line.contains(banned_http) && !egui_toml.contains(banned_http),
            "egui_extras / scry-egui must never enable `{banned_http}`"
        );
    }
    let mut egui_rs = Vec::new();
    collect_rs_files(&ws_root.join("crates/scry-egui/src"), &mut egui_rs);
    for file in &egui_rs {
        let rel = file.strip_prefix(ws_root).unwrap_or(file);
        let prod = strip_cfg_test_module(&std::fs::read_to_string(file).expect("read egui rs"));
        for banned in ["scry_iced", "iced::", "use iced", "tiny_skia", "tiny-skia"] {
            assert!(
                !prod.contains(banned),
                "{} must not import Iced (`{banned}`)",
                rel.display()
            );
        }
    }

    // 6. Plugins (`scry-plugin-notes`, `scry-plugin-chan`, `scry-plugin-x`):
    //    - `scry-iced`/`iced` and `scry-egui`/`egui` are strictly `optional = true` in `[dependencies]`
    //    - `scry-egui` sets `default-features = false`
    //    - `[dev-dependencies]` does NOT unconditionally pull `scry-egui`, `scry-iced`, `wgpu`, `iced`, or `egui`
    //    - Iced view modules never reference `egui`; `egui_view` modules never reference `iced`
    let plugin_specs: &[(&str, &[&str], &[&str])] = &[
        (
            "crates/scry-plugin-notes",
            &["crates/scry-plugin-notes/src/iced_view.rs"],
            &["crates/scry-plugin-notes/src/egui_view.rs"],
        ),
        (
            "crates/scry-plugin-chan",
            &["crates/scry-plugin-chan/src/gui"],
            &["crates/scry-plugin-chan/src/egui_view"],
        ),
        (
            "crates/scry-plugin-x",
            &["crates/scry-plugin-x/src/iced_view"],
            &["crates/scry-plugin-x/src/egui_view"],
        ),
        (
            "crates/scry-plugin-reddit",
            &["crates/scry-plugin-reddit/src/iced_view"],
            &["crates/scry-plugin-reddit/src/egui_view"],
        ),
        (
            "crates/scry-plugin-rss",
            &["crates/scry-plugin-rss/src/iced_view"],
            &["crates/scry-plugin-rss/src/egui_view"],
        ),
        (
            "crates/scry-plugin-hn",
            &["crates/scry-plugin-hn/src/iced_view"],
            &["crates/scry-plugin-hn/src/egui_view"],
        ),
        (
            "crates/scry-plugin-forum",
            &["crates/scry-plugin-forum/src/iced_view"],
            &["crates/scry-plugin-forum/src/egui_view"],
        ),
    ];
    for &(pkg_dir, iced_views, egui_views) in plugin_specs {
        let manifest_path = format!("{pkg_dir}/Cargo.toml");
        let manifest = std::fs::read_to_string(ws_root.join(&manifest_path))
            .unwrap_or_else(|e| panic!("read {manifest_path}: {e}"));
        let deps_lines = parse_toml_section_lines(&manifest, "[dependencies]");
        for required_opt in ["scry-iced", "iced", "scry-egui", "egui"] {
            let line = deps_lines
                .iter()
                .find(|l| {
                    l.split(['=', '.'])
                        .next()
                        .unwrap_or("")
                        .trim()
                        == required_opt
                })
                .unwrap_or_else(|| {
                    panic!("{manifest_path} [dependencies] expected optional `{required_opt}`")
                });
            assert!(
                line.contains("optional = true"),
                "{manifest_path} [dependencies] `{required_opt}` must be `optional = true`, got: {line}"
            );
            if required_opt == "scry-egui" {
                assert!(
                    line.contains("default-features = false"),
                    "{manifest_path} [dependencies] `scry-egui` must set `default-features = false`, got: {line}"
                );
            }
        }

        let dev_deps_raw = parse_toml_section_raw(&manifest, "[dev-dependencies]");
        for banned_dev in ["scry-egui", "scry-iced", "wgpu", "eframe", "iced", "egui"] {
            assert!(
                !dev_deps_raw.contains(banned_dev),
                "{manifest_path} [dev-dependencies] must not unconditionally pull `{banned_dev}`:\n{dev_deps_raw}"
            );
        }

        let features_lines = parse_toml_section_lines(&manifest, "[features]");
        let egui_feat = features_lines
            .iter()
            .find(|l| l.starts_with("egui ") || l.starts_with("egui="))
            .unwrap_or_else(|| panic!("{manifest_path} missing `egui` feature"));
        assert!(
            !egui_feat.contains("wgpu") && !egui_feat.contains("iced"),
            "{manifest_path} `egui` feature must stay free of `wgpu` and `iced`, got: {egui_feat}"
        );

        let mut iced_view_files = Vec::new();
        for rel in iced_views {
            let p = ws_root.join(rel);
            if p.is_dir() {
                collect_rs_files(&p, &mut iced_view_files);
            } else {
                iced_view_files.push(p);
            }
        }
        assert!(!iced_view_files.is_empty());
        for file in &iced_view_files {
            let rel = file.strip_prefix(ws_root).unwrap_or(file);
            let prod = strip_cfg_test_module(&std::fs::read_to_string(file).expect("read rs"));
            for banned in [
                "scry_egui",
                "egui::",
                "use egui",
                "eframe",
                "egui_extras",
                "egui_virtual_list",
                "egui_wgpu",
                "crate::egui_view",
            ] {
                assert!(
                    !prod.contains(banned),
                    "{} Iced view module must never reference egui (`{banned}`)",
                    rel.display()
                );
            }
        }

        let mut egui_view_files = Vec::new();
        for rel in egui_views {
            let p = ws_root.join(rel);
            if p.is_dir() {
                collect_rs_files(&p, &mut egui_view_files);
            } else {
                egui_view_files.push(p);
            }
        }
        assert!(!egui_view_files.is_empty());
        for file in &egui_view_files {
            let rel = file.strip_prefix(ws_root).unwrap_or(file);
            let prod = strip_cfg_test_module(&std::fs::read_to_string(file).expect("read rs"));
            for banned in [
                "scry_iced",
                "iced::",
                "use iced",
                "tiny_skia",
                "tiny-skia",
                "crate::gui",
                "crate::iced_view",
            ] {
                assert!(
                    !prod.contains(banned),
                    "{} egui_view module must never reference Iced (`{banned}`)",
                    rel.display()
                );
            }
        }
    }

    // 7. Binary launchers (`Cargo.toml` root `scry`, `crates/scry-chan`, `crates/scry-x`):
    //    - `scry-iced` and `scry-egui` (`default-features = false`) are `optional = true`
    //    - `egui-glow` feature activates `scry-egui/glow` without `wgpu` or `iced`
    for manifest_rel in [
        "Cargo.toml",
        "crates/scry-chan/Cargo.toml",
        "crates/scry-x/Cargo.toml",
    ] {
        let raw = std::fs::read_to_string(ws_root.join(manifest_rel))
            .unwrap_or_else(|e| panic!("read {manifest_rel}: {e}"));
        let pkg_part = if manifest_rel == "Cargo.toml" {
            raw.split("[package]").nth(1).unwrap_or(&raw)
        } else {
            raw.as_str()
        };
        let deps_lines = parse_toml_section_lines(pkg_part, "[dependencies]");
        for required_tk in ["scry-iced", "scry-egui"] {
            let line = deps_lines
                .iter()
                .find(|l| {
                    l.split(['=', '.'])
                        .next()
                        .unwrap_or("")
                        .trim()
                        == required_tk
                })
                .unwrap_or_else(|| {
                    panic!("{manifest_rel} [dependencies] missing `{required_tk}`")
                });
            assert!(
                line.contains("optional = true"),
                "{manifest_rel} `{required_tk}` must be `optional = true`, got: {line}"
            );
            if required_tk == "scry-egui" {
                assert!(
                    line.contains("default-features = false"),
                    "{manifest_rel} `scry-egui` must set `default-features = false`, got: {line}"
                );
            }
        }
        for opt_gui in ["iced", "egui"] {
            if let Some(line) = deps_lines.iter().find(|l| {
                l.split(['=', '.'])
                    .next()
                    .unwrap_or("")
                    .trim()
                    == opt_gui
            }) {
                assert!(
                    line.contains("optional = true"),
                    "{manifest_rel} `{opt_gui}` in [dependencies] must be `optional = true`, got: {line}"
                );
            }
        }

        let dev_deps_raw = parse_toml_section_raw(pkg_part, "[dev-dependencies]");
        for banned_dev in ["scry-egui", "scry-iced", "wgpu", "eframe"] {
            assert!(
                !dev_deps_raw.contains(banned_dev),
                "{manifest_rel} [dev-dependencies] must not pull `{banned_dev}`:\n{dev_deps_raw}"
            );
        }

        // Handle both single-line and multi-line `egui-glow = [...]` feature arrays
        let features_part = pkg_part
            .split("[features]")
            .nth(1)
            .and_then(|s| s.split("\n[").next())
            .unwrap_or("");
        let egui_glow_start = features_part
            .find("egui-glow")
            .unwrap_or_else(|| panic!("{manifest_rel} [features] missing `egui-glow`"));
        let after_start = &features_part[egui_glow_start..];
        let close_bracket = after_start
            .find(']')
            .unwrap_or_else(|| panic!("{manifest_rel} malformed `egui-glow` feature array"));
        let egui_glow_def = &after_start[..=close_bracket];
        assert!(
            egui_glow_def.contains("scry-egui/glow"),
            "{manifest_rel} `egui-glow` must activate `scry-egui/glow`, got:\n{egui_glow_def}"
        );
        assert!(
            !egui_glow_def.contains("wgpu") && !egui_glow_def.contains("iced"),
            "{manifest_rel} `egui-glow` must never pull `wgpu` or `iced`, got:\n{egui_glow_def}"
        );
    }
}

#[cfg(unix)]
#[test]
fn build_script_cli_help_and_unknown_target_behavior() {
    use std::process::Command;

    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = ws_root.join("scripts/build.sh");
    assert!(script.is_file(), "scripts/build.sh must exist");

    let help_out = Command::new("bash")
        .arg(&script)
        .arg("--help")
        .current_dir(ws_root)
        .output()
        .expect("execute bash scripts/build.sh --help");
    assert!(
        help_out.status.success(),
        "`bash scripts/build.sh --help` must exit 0, stderr: {}",
        String::from_utf8_lossy(&help_out.stderr)
    );
    let help_stdout = String::from_utf8_lossy(&help_out.stdout);
    for expected_token in [
        "scry",
        "scry-chan",
        "scry-x",
        "all",
        "host",
        "linux-x86_64",
        "linux-aarch64",
        "windows-x86_64",
        "macos-aarch64",
    ] {
        assert!(
            help_stdout.contains(expected_token),
            "`scripts/build.sh --help` must advertise `{expected_token}`, got:\n{help_stdout}"
        );
    }

    let short_help_out = Command::new("bash")
        .arg(&script)
        .arg("-h")
        .current_dir(ws_root)
        .output()
        .expect("execute bash scripts/build.sh -h");
    assert!(
        short_help_out.status.success(),
        "`bash scripts/build.sh -h` must exit 0"
    );

    let unknown_out = Command::new("bash")
        .arg(&script)
        .arg("unknown-target")
        .current_dir(ws_root)
        .output()
        .expect("execute bash scripts/build.sh unknown-target");
    assert!(
        !unknown_out.status.success(),
        "`bash scripts/build.sh unknown-target` must exit non-zero"
    );
    let unknown_stderr = String::from_utf8_lossy(&unknown_out.stderr);
    assert!(
        unknown_stderr.to_ascii_lowercase().contains("usage"),
        "`bash scripts/build.sh unknown-target` must print usage to stderr, got:\n{unknown_stderr}"
    );

    let unknown_os_out = Command::new("bash")
        .arg(&script)
        .args(["scry", "iced", "plan9-mips"])
        .current_dir(ws_root)
        .output()
        .expect("execute bash scripts/build.sh scry iced plan9-mips");
    assert!(
        !unknown_os_out.status.success(),
        "`bash scripts/build.sh scry iced plan9-mips` must exit non-zero"
    );
    let unknown_os_stderr = String::from_utf8_lossy(&unknown_os_out.stderr);
    assert!(
        unknown_os_stderr.to_ascii_lowercase().contains("usage"),
        "`scripts/build.sh` with unknown OS target must print usage to stderr, got:\n{unknown_os_stderr}"
    );
}

#[test]
fn docs_spec_suite_completeness_and_anti_drift_guard() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let spec_dir = ws_root.join("docs/spec");
    let readme_path = spec_dir.join("README.md");
    assert!(
        readme_path.is_file(),
        "clean-room spec index must exist at docs/spec/README.md"
    );

    let readme_src = std::fs::read_to_string(&readme_path).expect("read docs/spec/README.md");
    let mut spec_files = Vec::new();
    for entry in std::fs::read_dir(&spec_dir)
        .expect("read docs/spec directory")
        .flatten()
    {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("md") {
            spec_files.push(path);
        }
    }
    spec_files.sort();
    assert!(
        spec_files.len() >= 14,
        "docs/spec/ must contain README.md + 13 numbered spec documents, found {}",
        spec_files.len()
    );

    let mut keybinds_spec_text = String::new();
    let forbidden_impl_substrings = [
        "crates/scry-",
        "scry_core::",
        "scry_runtime::",
        "scry_iced",
        "scry_egui",
        "eframe",
        "tiny-skia",
        "vello-cpu",
        "vello_cpu",
        "HashMap<",
        "Vec<",
        "Arc<",
        "#[serde",
    ];
    let forbidden_impl_words = ["iced", "egui", "wgpu", "tokio", "serde", "Cargo", "Rust"];

    for path in &spec_files {
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("utf-8 filename in docs/spec");
        if filename != "README.md" {
            assert!(
                readme_src.contains(filename),
                "docs/spec/README.md must index `{filename}`"
            );
        }
        let body = std::fs::read_to_string(path).expect("read docs/spec/*.md");
        for forbidden in forbidden_impl_substrings {
            assert!(
                !body.contains(forbidden),
                "docs/spec/{filename} must stay language/framework-agnostic (found `{forbidden}`)"
            );
        }
        for word in forbidden_impl_words {
            let found_word = body
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|token| token == word);
            assert!(
                !found_word,
                "docs/spec/{filename} must stay language/framework-agnostic (found identifier `{word}`)"
            );
        }
        if filename == "04-keybindings-count-prefix-and-filters.md" {
            keybinds_spec_text = body;
        }
    }

    // Verify every relative markdown link target in docs/spec/README.md exists on disk.
    let mut cursor = 0usize;
    while let Some(rel_start) = readme_src[cursor..].find("](") {
        let link_start = cursor + rel_start + 2;
        let Some(rel_end) = readme_src[link_start..].find(')') else {
            break;
        };
        let target = &readme_src[link_start..link_start + rel_end];
        cursor = link_start + rel_end + 1;
        if target.starts_with("http://") || target.starts_with("https://") || target.starts_with('#')
        {
            continue;
        }
        let path_part = target.split('#').next().unwrap_or(target);
        if path_part.ends_with(".md") {
            let resolved = spec_dir.join(path_part);
            assert!(
                resolved.is_file(),
                "docs/spec/README.md links to missing markdown file `{target}`"
            );
        }
    }

    let user_keybinds_doc_path = ws_root.join("docs/KEYBINDS.md");
    assert!(
        user_keybinds_doc_path.is_file(),
        "User-facing searchable keybind reference must exist at docs/KEYBINDS.md"
    );
    let user_keybinds_doc_text =
        std::fs::read_to_string(&user_keybinds_doc_path).expect("read docs/KEYBINDS.md");

    // Verify all canonical ShellCommands are documented in docs/spec/04-*.md and docs/KEYBINDS.md.
    for cmd in scry_core::ShellCommand::ALL {
        let action_id = cmd.action_name();
        assert!(
            keybinds_spec_text.contains(action_id),
            "ShellCommand `{action_id}` is missing from docs/spec/04-keybindings-count-prefix-and-filters.md"
        );
        assert!(
            user_keybinds_doc_text.contains(action_id),
            "ShellCommand `{action_id}` is missing from docs/KEYBINDS.md"
        );
    }

    // Verify all canonical SharedKeybinds are documented in docs/spec/04-*.md and docs/KEYBINDS.md.
    for spec in scry_core::default_stream_keybind_specs() {
        assert!(
            keybinds_spec_text.contains(&spec.action_id),
            "SharedKeybind `{}` is missing from docs/spec/04-keybindings-count-prefix-and-filters.md",
            spec.action_id
        );
        assert!(
            user_keybinds_doc_text.contains(&spec.action_id),
            "SharedKeybind `{}` is missing from docs/KEYBINDS.md",
            spec.action_id
        );
    }

    // Verify all 7 built-in plugins have dedicated spec files indexed in README.md.
    for plugin_id in ["chan", "x", "reddit", "rss", "hn", "forum", "notes"] {
        let has_plugin_doc = spec_files.iter().any(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains(&format!("plugin-{plugin_id}.md")))
        });
        assert!(
            has_plugin_doc,
            "missing dedicated plugin spec docs/spec/*-plugin-{plugin_id}.md"
        );
    }

    // Verify all 50 plugin-specific keybind action IDs are documented in docs/spec/04-*.md.
    let plugin_specific_action_ids = [
        // Chan (23)
        "jump_to_new_posts",
        "next_page",
        "prev_page",
        "navigate_next_you_reply",
        "navigate_prev_you_reply",
        "cycle_catalog_sort",
        "toggle_gallery",
        "toggle_video_playback",
        "toggle_video_mute",
        "toggle_quick_reply",
        "toggle_post_you",
        "toggle_post_preview",
        "load_captcha",
        "toggle_captcha_focus",
        "qr_toggle_sage",
        "qr_toggle_spoiler",
        "qr_toggle_randomize_filename",
        "qr_toggle_pin",
        "qr_toggle_detach",
        "refresh_all_threads",
        "scroll_post_body_bottom",
        // X (20)
        "activate_quoted_post",
        "toggle_hide_reposts",
        "toggle_hide_before_op",
        "toggle_thread_mode",
        "load_more_focal",
        "load_more_selected",
        "prev_subtab",
        "next_subtab",
        "toggle_location_picker",
        "open_focused_author",
        "open_focused_author_background",
        "focus_x_search",
        "view_post_quotes",
        "quote_focused_post",
        "like_focused_post",
        "bookmark_focused_post",
        "repost_focused_post",
        "toggle_pin_post",
        "toggle_composer_long_form",
        "reset_composer_to_new_post",
        // Reddit (6 — shares toggle_thread_mode, prev_subtab, next_subtab)
        "cycle_sort",
        "cycle_time_range",
        "load_more_listing",
        // RSS (4)
        "toggle_entry_read",
        "toggle_unread_only",
        "mark_all_read",
        "toggle_subscribe",
        // Notes (1)
        "toggle_scratchpad",
        // Hacker News (1 — shares toggle_thread_mode, cycle_sort, load_more_listing)
        "open_external_url",
        // Forums (3)
        "forum_next_page",
        "forum_prev_page",
        "forum_archive_all_pages",
    ];
    for action_id in plugin_specific_action_ids {
        assert!(
            keybinds_spec_text.contains(action_id),
            "Plugin-specific keybind `{action_id}` is missing from docs/spec/04-keybindings-count-prefix-and-filters.md"
        );
        assert!(
            user_keybinds_doc_text.contains(action_id),
            "Plugin-specific keybind `{action_id}` is missing from docs/KEYBINDS.md"
        );
    }

    // Verify docs/impl/ suite completeness and bidirectional README link integrity.
    let impl_dir = ws_root.join("docs/impl");
    let impl_readme_path = impl_dir.join("README.md");
    assert!(
        impl_readme_path.is_file(),
        "Rust implementation guide index must exist at docs/impl/README.md"
    );
    let impl_readme_src =
        std::fs::read_to_string(&impl_readme_path).expect("read docs/impl/README.md");
    let mut impl_files = Vec::new();
    for entry in std::fs::read_dir(&impl_dir)
        .expect("read docs/impl directory")
        .flatten()
    {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("md") {
            impl_files.push(path);
        }
    }
    impl_files.sort();
    assert!(
        impl_files.len() >= 5,
        "docs/impl/ must contain README.md + 4 adapter guides, found {}",
        impl_files.len()
    );
    // Verify every relative markdown link across all docs/impl/*.md files (including ../spec/*.md) exists.
    for path in &impl_files {
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("utf-8 filename in docs/impl");
        if filename != "README.md" {
            assert!(
                impl_readme_src.contains(filename),
                "docs/impl/README.md must index `{filename}`"
            );
        }
        let body = std::fs::read_to_string(path).expect("read docs/impl/*.md");
        let mut impl_cursor = 0usize;
        while let Some(rel_start) = body[impl_cursor..].find("](") {
            let link_start = impl_cursor + rel_start + 2;
            let Some(rel_end) = body[link_start..].find(')') else {
                break;
            };
            let target = &body[link_start..link_start + rel_end];
            impl_cursor = link_start + rel_end + 1;
            if target.starts_with("http://")
                || target.starts_with("https://")
                || target.starts_with('#')
            {
                continue;
            }
            let path_part = target.split('#').next().unwrap_or(target);
            if path_part.ends_with(".md") {
                let resolved = impl_dir.join(path_part);
                assert!(
                    resolved.is_file(),
                    "docs/impl/{filename} links to missing markdown file `{target}`"
                );
            }
        }
    }

    // Verify no stale references to the 5 deleted legacy docs remain in root or spec/impl docs.
    let deleted_legacy_docs = [
        "ARCHITECTURE_AND_DATA_MODELS.md",
        "UI_AND_VIEW_SPECIFICATIONS.md",
        "KEYBINDINGS_AND_FILTERS.md",
        "REBUILD_PLAN_AND_MILESTONES.md",
        "scry-agent-bridge.md",
    ];
    let mut checked_paths: Vec<PathBuf> = ["AGENTS.md", "CODING_STANDARDS.md", "README.md"]
        .into_iter()
        .map(|p| ws_root.join(p))
        .filter(|p| p.is_file())
        .collect();
    checked_paths.extend(spec_files.iter().cloned());
    checked_paths.extend(impl_files.iter().cloned());
    for doc_path in checked_paths {
        let content = std::fs::read_to_string(&doc_path).expect("read doc for stale-link check");
        for deleted in deleted_legacy_docs {
            assert!(
                !content.contains(deleted),
                "{} still references deleted legacy doc `{deleted}`",
                doc_path.display()
            );
        }
    }
}

#[test]
fn iced_overlays_wrap_draw_in_with_layer() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut rs_files = Vec::new();
    collect_rs_files(&ws_root.join("crates/scry-iced/src"), &mut rs_files);
    for entry in std::fs::read_dir(ws_root.join("crates")).expect("read crates dir") {
        let path = entry.expect("dir entry").path();
        for sub in ["src/iced_view", "src/gui"] {
            let sub_dir = path.join(sub);
            if sub_dir.is_dir() {
                collect_rs_files(&sub_dir, &mut rs_files);
            }
        }
    }

    let mut checked_overlays = 0usize;
    for path in rs_files {
        let src = strip_cfg_test_module(&std::fs::read_to_string(&path).expect("read rs file"));
        let mut cursor = 0usize;
        while let Some(rel) = src[cursor..].find("iced::advanced::Overlay<") {
            let pos = cursor + rel;
            cursor = pos + "iced::advanced::Overlay<".len();
            // Only match `impl ... iced::advanced::Overlay<` blocks (not type annotations).
            let line_start = src[..pos].rfind('\n').map_or(0, |i| i + 1);
            let prefix = &src[line_start..pos];
            if !prefix.contains("impl") {
                continue;
            }
            // Locate the impl block's opening `{` and balanced closing `}`.
            let Some(open_rel) = src[pos..].find('{') else {
                continue;
            };
            let body_start = pos + open_rel;
            let mut depth = 0i32;
            let mut body_end = src.len();
            for (idx, ch) in src[body_start..].char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            body_end = body_start + idx + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let impl_block = &src[body_start..body_end];
            if impl_block.contains("fn draw(") {
                checked_overlays += 1;
                assert!(
                    impl_block.contains("with_layer("),
                    "{} implements `iced::advanced::Overlay::draw` without `renderer.with_layer(...)`; \
                     without `with_layer`, overlays paint on layer 0 behind Scrollable/clipped post containers",
                    path.display()
                );
            }
        }
    }
    assert!(
        checked_overlays >= 2,
        "expected to guard at least 2 `iced::advanced::Overlay::draw` impls, found {checked_overlays}"
    );
}

fn collect_workspace_prod_rs_files(ws_root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_rs_files(&ws_root.join("src"), &mut files);
    for entry in std::fs::read_dir(ws_root.join("crates")).expect("read crates dir") {
        let src_dir = entry.expect("dir entry").path().join("src");
        if src_dir.is_dir() {
            collect_rs_files(&src_dir, &mut files);
        }
    }
    files
}

fn rel_posix_path(ws_root: &Path, path: &Path) -> String {
    path.strip_prefix(ws_root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Returns `true` if `line` invokes `ident` as a standalone function call (`ident(` or turbofish
/// `ident::<`), respecting left-hand identifier boundaries so e.g. `wrap_snapped_rich_text(` does
/// not match `rich_text(`.
fn contains_ident_call(line: &str, ident: &str) -> bool {
    let mut search_from = 0;
    while let Some(pos) = line[search_from..].find(ident) {
        let abs = search_from + pos;
        let prev = abs.checked_sub(1).and_then(|i| line.as_bytes().get(i)).copied();
        let left_ok = !matches!(prev, Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_'));
        let after = &line[abs + ident.len()..];
        let right_ok = after.starts_with('(') || after.starts_with("::<");
        if left_ok && right_ok {
            return true;
        }
        search_from = abs + ident.len();
    }
    false
}

fn scan_emoji_violations(rel: &str, source: &str, banned: &[char], violations: &mut Vec<String>) {
    for (line_no, line) in prod_code_lines(source) {
        for &ch in banned {
            if line.contains(ch) {
                violations.push(format!(
                    "{rel}:{line_no} contains banned UI-chrome emoji '{ch}' (use IconId SVG instead)"
                ));
            }
        }
    }
}

#[test]
fn shell_chrome_zero_raw_ui_emojis_guard() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"));

    // 1. Private-tab sunglasses emoji (`🕶` U+1F576) is strictly banned in all production code.
    let all_prod_files = collect_workspace_prod_rs_files(ws_root);

    let mut violations = Vec::new();
    for path in &all_prod_files {
        let rel = rel_posix_path(ws_root, path);
        let src = std::fs::read_to_string(path).expect("read rs file");
        for (line_no, line) in prod_code_lines(&src) {
            if line.contains('\u{1F576}') {
                violations.push(format!(
                    "{rel}:{line_no} contains banned private-tab sunglasses emoji (use IconId::Mask)"
                ));
            }
        }
    }

    // 2. Shell chrome, sidebar, toolbar, settings, lightbox, archive-explorer, and plugin view
    //    production files must use `IconId` vector SVGs rather than raw UI-chrome emojis.
    const BANNED_CHROME_EMOJIS: &[char] = &[
        '\u{1F576}', // 🕶
        '\u{2699}',  // ⚙
        '\u{1F50D}', // 🔍
        '\u{1F4CC}', // 📌
        '\u{1F512}', // 🔒
        '\u{1F4C1}', // 📁
        '\u{1F4C2}', // 📂
        '\u{1F5D1}', // 🗑
        '\u{1F504}', // 🔄
        '\u{1F4CB}', // 📋
        '\u{1F4E5}', // 📥
        '\u{1F310}', // 🌐
        '\u{1F4F7}', // 📷
    ];
    let chrome_files = [
        "crates/scry-core/src/workspace.rs",
        "crates/scry-core/src/icons.rs",
        "crates/scry-core/src/toolbar.rs",
        "crates/scry-plugin-sdk/src/settings_spec.rs",
        "crates/scry-runtime/src/chrome_models.rs",
        "crates/scry-runtime/src/shell_core/workspace.rs",
        "crates/scry-iced/src/sidebar.rs",
        "crates/scry-iced/src/toolbar.rs",
        "crates/scry-iced/src/archive_explorer.rs",
        "crates/scry-iced/src/archive_toolbar.rs",
        "crates/scry-iced/src/default_views.rs",
        "crates/scry-iced/src/media_lightbox.rs",
        "crates/scry-iced/src/settings_form.rs",
        "crates/scry-iced/src/dockable_panel.rs",
        "crates/scry-iced/src/shell/chrome_view.rs",
        "crates/scry-egui/src/sidebar.rs",
        "crates/scry-egui/src/toolbar.rs",
        "crates/scry-egui/src/archive_explorer.rs",
        "crates/scry-egui/src/archive_toolbar.rs",
        "crates/scry-egui/src/default_views.rs",
        "crates/scry-egui/src/media_lightbox.rs",
        "crates/scry-egui/src/settings_view.rs",
        "crates/scry-egui/src/dockable_panel.rs",
        "crates/scry-egui/src/shell/chrome_view.rs",
    ];

    for rel in chrome_files {
        let path = ws_root.join(rel);
        assert!(
            path.is_file(),
            "shell_chrome_zero_raw_ui_emojis_guard: chrome_files entry does not exist: {rel}"
        );
        let src = std::fs::read_to_string(&path).expect("read chrome file");
        scan_emoji_violations(rel, &src, BANNED_CHROME_EMOJIS, &mut violations);
    }

    // Also scan plugin view directories (`crates/scry-plugin-*/src/{gui,iced_view,egui_view}`
    // and single-file `iced_view.rs` / `egui_view.rs`) so raw UI-chrome emojis cannot leak
    // into plugin frontends either.
    let mut plugin_view_files = Vec::new();
    for entry in std::fs::read_dir(ws_root.join("crates")).expect("read crates dir") {
        let crate_dir = entry.expect("dir entry").path();
        let Some(name) = crate_dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with("scry-plugin-") || name == "scry-plugin-sdk" {
            continue;
        }
        let src_dir = crate_dir.join("src");
        for sub in ["gui", "iced_view", "egui_view"] {
            let sub_dir = src_dir.join(sub);
            if sub_dir.is_dir() {
                collect_rs_files(&sub_dir, &mut plugin_view_files);
            }
            let single = src_dir.join(format!("{sub}.rs"));
            if single.is_file() {
                plugin_view_files.push(single);
            }
        }
    }
    for path in plugin_view_files {
        let rel = rel_posix_path(ws_root, &path);
        let src = std::fs::read_to_string(&path).expect("read plugin view");
        scan_emoji_violations(&rel, &src, BANNED_CHROME_EMOJIS, &mut violations);
    }

    assert!(
        violations.is_empty(),
        "Raw UI-chrome emojis found in production code:\n{}",
        violations.join("\n")
    );
}

#[test]
fn iced_underlined_rich_text_uses_snapped_wrapper_guard() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut violations = Vec::new();

    for path in collect_workspace_prod_rs_files(ws_root) {
        let rel = rel_posix_path(ws_root, &path);
        if rel == "crates/scry-iced/src/rich_text.rs" {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("read rs file");
        let has_underline = prod_code_lines(&src).any(|(_, line)| line.contains(".underline(true)"));
        if !has_underline {
            continue;
        }
        // Any production file calling raw `rich_text(` / `rich_text::<...>(...)` alongside
        // `.underline(true)` risks fractional-Y underline thickness oscillation in `iced`.
        for (line_no, line) in prod_code_lines(&src) {
            if contains_ident_call(line, "rich_text") {
                violations.push(format!(
                    "{rel}:{line_no} calls raw `rich_text` in a file using `.underline(true)` (use `scry_iced::wrap_snapped_rich_text` instead)"
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Raw `rich_text` with `.underline(true)` found in production code:\n{}",
        violations.join("\n")
    );
}

#[test]
fn iced_production_toolbars_use_scaled_helpers_guard() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"));

    const BANNED_UNSCALED: &[(&str, &str)] = &[
        ("view_toolbar_spec", "view_toolbar_spec_scaled"),
        (
            "view_archive_toolbar_controls",
            "view_archive_toolbar_controls_scaled",
        ),
    ];

    let mut violations = Vec::new();
    for path in collect_workspace_prod_rs_files(ws_root) {
        let rel = rel_posix_path(ws_root, &path);
        if matches!(
            rel.as_str(),
            "crates/scry-iced/src/toolbar.rs"
                | "crates/scry-iced/src/archive_toolbar.rs"
                | "crates/scry-iced/src/tests.rs"
        ) {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("read rs file");
        for (line_no, line) in prod_code_lines(&src) {
            for &(banned, replacement) in BANNED_UNSCALED {
                if contains_ident_call(line, banned) {
                    violations.push(format!(
                        "{rel}:{line_no} calls unscaled `{banned}` in production code (use `{replacement}`)"
                    ));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Unscaled toolbar helpers found in production code:\n{}",
        violations.join("\n")
    );
}

