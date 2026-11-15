pub mod cli;
pub mod gui;
pub mod model;

#[cfg(test)]
mod architecture_tests {
    use std::path::{Path, PathBuf};

    fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_rs_files(&path, out);
                } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                    out.push(path);
                }
            }
        }
    }

    fn strip_cfg_test_module(source: &str) -> String {
        let before_test = source.split("#[cfg(test)]").next().unwrap_or(source);
        before_test
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn test_domain_and_cli_have_zero_gui_or_iced_dependencies() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        collect_rs_files(&manifest_dir.join("src/model"), &mut files);
        collect_rs_files(&manifest_dir.join("crates/bough-core/src"), &mut files);
        files.push(manifest_dir.join("src/cli.rs"));

        for file in files {
            let content = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let non_test = strip_cfg_test_module(&content);
            assert!(
                !non_test.contains("crate::gui"),
                "{} must not depend on crate::gui",
                file.display()
            );
            assert!(
                !non_test.contains("iced::") && !non_test.contains("use iced"),
                "{} must not depend on iced",
                file.display()
            );
        }
    }

    #[test]
    fn test_no_hardcoded_4cdn_urls_outside_endpoint() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let endpoint_file = manifest_dir.join("src/model/api/endpoint.rs");
        let mut files = Vec::new();
        collect_rs_files(&manifest_dir.join("src"), &mut files);

        for file in files {
            if file == endpoint_file {
                continue;
            }
            let content = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let non_test = strip_cfg_test_module(&content);
            assert!(
                !non_test.contains("https://i.4cdn.org")
                    && !non_test.contains("https://a.4cdn.org")
                    && !non_test.contains("https://s.4cdn.org"),
                "{} contains hardcoded 4cdn.org URL outside ChanSite endpoint builder",
                file.display()
            );
        }
    }

    #[test]
    fn test_gui_components_do_not_embed_hardcoded_keybind_reminders_in_labels() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        collect_rs_files(&manifest_dir.join("src/gui/components"), &mut files);
        collect_rs_files(&manifest_dir.join("crates/bough-iced/src"), &mut files);

        for file in files {
            let content = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let non_test = strip_cfg_test_module(&content);
            for banned in ["(Ctrl+", "(Alt+", "(Shift+", "[Ctrl+", "[Alt+"] {
                assert!(
                    !non_test.contains(banned),
                    "{} embeds hardcoded keybind reminder '{}' in UI text",
                    file.display(),
                    banned
                );
            }
        }
    }
}
