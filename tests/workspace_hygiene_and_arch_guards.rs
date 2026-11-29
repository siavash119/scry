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

fn strip_cfg_test_module(source: &str) -> String {
    let before_test = source
        .split("#[cfg(test)]")
        .next()
        .unwrap_or(source)
        .split("#[cfg(all(test")
        .next()
        .unwrap_or(source);
    before_test
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn walk_workspace_entries(
    root: &Path,
    dir: &Path,
    skipped_top_dirs: &[&str],
    rel_paths: &mut Vec<PathBuf>,
    files: &mut Vec<PathBuf>,
) {
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("failed to read directory {}: {err}", dir.display()));
    let mut sorted: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    sorted.sort();

    for path in sorted {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_path_buf();
        if dir == root
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
            && skipped_top_dirs.contains(&name)
        {
            continue;
        }
        rel_paths.push(rel);
        if path.is_dir() {
            walk_workspace_entries(root, &path, skipped_top_dirs, rel_paths, files);
        } else if path.is_file() {
            files.push(path);
        }
    }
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
        ".vscode",
        "AGENTS.md",
        "CODING_STANDARDS.md",
        "GLOSSARY-MAP.md",
        "GLOSSARY.md",
        "README.md",
        "LICENSE",
        ".gitignore",
        ".geminiignore",
    ];
    for entry in required_entries {
        assert!(
            ws_root.join(entry).exists(),
            "Expected workspace entry `{entry}` to exist"
        );
    }

    let skipped_top_dirs = [".git", "target", ".scratch", "release"];
    let mut rel_paths = Vec::new();
    let mut files = Vec::new();
    walk_workspace_entries(ws_root, ws_root, &skipped_top_dirs, &mut rel_paths, &mut files);
    assert!(!files.is_empty(), "Workspace walk must visit repository files");

    let mut path_violations = Vec::new();
    for rel in &rel_paths {
        let lower = rel.to_string_lossy().to_ascii_lowercase();
        if lower.contains(&legacy_one) || lower.contains(&legacy_two) {
            path_violations.push(rel.display().to_string());
        }
    }

    let mut content_violations = Vec::new();
    for file in &files {
        let rel = file.strip_prefix(ws_root).unwrap_or(file);
        let bytes = std::fs::read(file)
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
fn ten_package_workspace_architecture_and_zero_panic_invariants() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"));

    // 1. Verify all 10 workspace packages are present and non-empty with zero production `.unwrap(` / `.expect(`
    let package_src_dirs = [
        "src",
        "crates/scry-core/src",
        "crates/scry-runtime/src",
        "crates/scry-iced/src",
        "crates/scry-egui/src",
        "crates/scry-plugin-notes/src",
        "crates/scry-plugin-chan/src",
        "crates/scry-plugin-x/src",
        "crates/scry-chan/src",
        "crates/scry-x/src",
    ];
    assert_eq!(package_src_dirs.len(), 10);

    let root_toml =
        std::fs::read_to_string(ws_root.join("Cargo.toml")).expect("read root Cargo.toml");
    for expected_member in [
        "\".\"",
        "\"crates/scry-core\"",
        "\"crates/scry-runtime\"",
        "\"crates/scry-iced\"",
        "\"crates/scry-egui\"",
        "\"crates/scry-plugin-notes\"",
        "\"crates/scry-plugin-chan\"",
        "\"crates/scry-plugin-x\"",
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

    // 3. `scry-core` and `scry-runtime` have zero `iced` or `egui` imports/dependencies
    let runtime_toml = std::fs::read_to_string(ws_root.join("crates/scry-runtime/Cargo.toml"))
        .expect("read scry-runtime Cargo.toml");
    for (label, manifest) in [
        ("crates/scry-core/Cargo.toml", &core_toml),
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
        ] {
            assert!(
                !manifest.contains(banned),
                "{label} must not depend on GUI toolkit crate `{banned}`"
            );
        }
    }

    let mut toolkit_free_rs = Vec::new();
    collect_rs_files(&ws_root.join("crates/scry-core/src"), &mut toolkit_free_rs);
    collect_rs_files(&ws_root.join("crates/scry-runtime/src"), &mut toolkit_free_rs);
    for file in &toolkit_free_rs {
        let rel = file.strip_prefix(ws_root).unwrap_or(file);
        let prod = strip_cfg_test_module(&std::fs::read_to_string(file).expect("read rs"));
        for banned in [
            "scry_iced",
            "iced::",
            "use iced",
            "scry_egui",
            "egui::",
            "use egui",
            "eframe::",
            "use eframe",
            "egui_extras",
            "egui_virtual_list",
            "egui_wgpu",
            "tiny_skia",
        ] {
            assert!(
                !prod.contains(banned),
                "{} must remain toolkit-free (found `{banned}`)",
                rel.display()
            );
        }
    }

    // 4. `scry-iced` has zero `egui` imports/dependencies
    let iced_toml = std::fs::read_to_string(ws_root.join("crates/scry-iced/Cargo.toml"))
        .expect("read scry-iced Cargo.toml");
    for banned in ["egui", "eframe", "scry-egui", "egui_virtual_list", "egui_extras"] {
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
            "eframe::",
            "use eframe",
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

    // 5. `scry-egui` has zero `iced` imports/dependencies
    let egui_toml = std::fs::read_to_string(ws_root.join("crates/scry-egui/Cargo.toml"))
        .expect("read scry-egui Cargo.toml");
    for banned in ["iced", "scry-iced", "tiny-skia", "tiny_skia"] {
        assert!(
            !egui_toml.contains(banned),
            "crates/scry-egui/Cargo.toml must not reference `{banned}`"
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
}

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
    for expected_target in ["scry", "scry-chan", "scry-x", "all"] {
        assert!(
            help_stdout.contains(expected_target),
            "`scripts/build.sh --help` must advertise `{expected_target}`, got:\n{help_stdout}"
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
}

