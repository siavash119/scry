//! Toolkit-independent runtime services for Bough browser shells.

pub mod ipc;
pub mod media;
pub mod player;
pub mod profile;
pub mod route;
pub mod settings_controller;
pub mod workspace;

pub use ipc::{
    IpcListener, bind_ipc_listener, bind_ipc_listener_for_profile, send_external_open_if_running,
    try_forward_for_profile, try_send_urls_to_running_instance,
};
pub use media::{
    DecodedRgbaBuffer, GifAnimation, GifFrameRgba, MAX_ATLAS_TILE_WIDTH, MAX_SYNC_RGBA_PIXELS,
    MediaCacheEpoch, MediaStore, RgbaTile, SharedPrivateBytes, TiledRgbaImage, cap_rgba_buffer,
    load_capped_rgba_from_bytes, slice_rgba_into_sync_tiles, try_load_capped_rgba_from_path,
};
pub use player::{ExternalMediaPlayer, open_native_media_player};
pub use profile::{
    DEFAULT_TOOLKIT_ID, PluginContext, ShellProfile, launch_external_url, open_local_folder,
    persist_file_nonblocking,
};
pub use route::{
    PluginHeaderAction, PluginRoute, PluginRouteMeta, PluginSettingsSection, SYSTEM_PLUGIN_ID,
    SettingsStatus,
};
pub use settings_controller::{
    ColorDraftKey, KeybindDraftKey, PendingSettingsReset, PluginSettingsSummary, ProfilePathKind,
    SettingsAsyncFuture, SettingsBackupStatus, SettingsController, SettingsEvent, SettingsOutcome,
    SettingsPickerKind, SettingsPluginHost, ShellSettingsMessage, UNIFIED_FEED_KEYBIND_SCOPE,
    ordered_settings_sections,
};
pub use workspace::{RuntimeWindowId, ShellWorkspace};

#[cfg(test)]
mod tests {
    use super::*;
    use bough_core::{ShellTabKind, TabTree, TestSandbox, WindowGeometry};
    use serde::{Deserialize, Serialize};
    use std::path::Path;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct SampleRoute {
        board: String,
        thread_id: u64,
    }

    #[test]
    fn test_bough_runtime_zero_gui_dependencies_and_profile_route_workspace_player() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest = std::fs::read_to_string(manifest_dir.join("Cargo.toml")).expect("read manifest");
        for banned in ["iced", "bough-iced", "wgpu", "tiny-skia", "egui", "rfd"] {
            assert!(
                !manifest.contains(banned),
                "bough-runtime Cargo.toml must not depend on GUI crate '{banned}'"
            );
        }

        fn check_src_dir(dir: &Path) {
            for entry in std::fs::read_dir(dir).expect("read src dir").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    check_src_dir(&path);
                } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                    let src = std::fs::read_to_string(&path).expect("read rs");
                    let prod = src.split("#[cfg(test)]").next().unwrap_or(&src);
                    for banned in [
                        "iced::",
                        "use iced",
                        "bough_iced",
                        "wgpu",
                        "tiny_skia",
                        "egui",
                        "rfd::",
                    ] {
                        assert!(
                            !prod.contains(banned),
                            "bough-runtime source {:?} must not reference '{banned}'",
                            path
                        );
                    }
                }
            }
        }
        check_src_dir(&manifest_dir.join("src"));

        // ShellProfile + toolkit_id socket scoping + PluginContext
        let sandbox = TestSandbox::new("bough_runtime_profile");
        let iced_prof = ShellProfile::multi_plugin("bough", "Bough")
            .with_toolkit_id("iced")
            .with_profile_dir(sandbox.path());
        let egui_prof = ShellProfile::multi_plugin("bough", "Bough")
            .with_toolkit_id("egui")
            .with_profile_dir(sandbox.path());
        assert_eq!(iced_prof.config_dir, egui_prof.config_dir);
        assert_eq!(iced_prof.data_dir, egui_prof.data_dir);
        assert_eq!(
            iced_prof.runtime_socket_path,
            sandbox.path().join("run").join("bough").join("bough-iced.sock")
        );
        assert_eq!(
            egui_prof.runtime_socket_path,
            sandbox.path().join("run").join("bough").join("bough-egui.sock")
        );

        let ctx = iced_prof.plugin_context("chan");
        assert_eq!(
            ctx.config_file,
            sandbox.path().join("config").join("plugins").join("chan.json")
        );
        assert_eq!(
            ctx.default_data_subdir("storage"),
            sandbox
                .path()
                .join("data")
                .join("plugins")
                .join("chan")
                .join("storage")
        );

        // PluginRoute + OnceLock cache + RuntimeWindowId + ShellWorkspace
        let typed_route = SampleRoute {
            board: "g".to_string(),
            thread_id: 110203754,
        };
        let env = PluginRoute::from_typed(
            "chan",
            PluginRouteMeta {
                canonical_uri: Some("https://boards.4chan.org/g/thread/110203754".to_string()),
                default_title: "/g/110203754".to_string(),
                icon: "🍀".to_string(),
                display_type: "Thread".to_string(),
            },
            &typed_route,
        )
        .expect("encode PluginRoute");
        let first_ptr = env.typed::<SampleRoute>().expect("decode typed") as *const SampleRoute;
        let second_ptr = env.typed::<SampleRoute>().expect("decode cached") as *const SampleRoute;
        assert_eq!(first_ptr, second_ptr, "PluginRoute::typed must return cached pointer");

        let mut tree = TabTree::new();
        tree.add_tab(None, "/g/110203754".to_string(), ShellTabKind::View(env));
        let wid1 = RuntimeWindowId::unique();
        let wid2 = RuntimeWindowId::unique();
        assert_ne!(wid1, wid2);
        let (ws, _) = ShellWorkspace::from_single_tree(wid1, tree, WindowGeometry::default());
        let json = ws.to_session_json().expect("serialize session");
        let (restored, _) =
            ShellWorkspace::from_session_json(&json, RuntimeWindowId::unique).expect("restore session");
        assert_eq!(restored.len(), 1);

        // ExternalMediaPlayer sandbox safety
        let player = ExternalMediaPlayer::with_command("mpv --no-terminal");
        assert!(player.play("https://example.org/clip.webm", true).is_ok());
        assert!(player.play("   ", true).is_err());
        assert!(open_native_media_player("/tmp/video.mp4", true).is_ok());
    }

    #[tokio::test]
    async fn test_toolkit_namespaced_ipc_isolation_stale_cleanup_and_no_ipc_bypass() {
        use bough_core::ExternalOpenRequest;

        let sandbox = TestSandbox::new("bough_runtime_ipc");
        let iced_prof = ShellProfile::multi_plugin("bough", "Bough")
            .with_toolkit_id("iced")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(true);
        let egui_prof = ShellProfile::multi_plugin("bough", "Bough")
            .with_toolkit_id("egui")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(true);

        // Stale socket file without listener returns false and cleans up stale file
        if let Some(parent) = iced_prof.runtime_socket_path.parent() {
            std::fs::create_dir_all(parent).expect("create sock parent");
        }
        {
            let stale_listener =
                std::os::unix::net::UnixListener::bind(&iced_prof.runtime_socket_path)
                    .expect("bind stale socket");
            drop(stale_listener);
        }
        assert!(iced_prof.runtime_socket_path.exists());
        assert!(!try_send_urls_to_running_instance(
            &iced_prof.runtime_socket_path,
            &ExternalOpenRequest::default()
        ));

        // Bind both toolkits concurrently in the same profile directory
        let iced_listener = bind_ipc_listener(&iced_prof.runtime_socket_path)
            .await
            .expect("bind iced listener");
        let egui_listener = bind_ipc_listener(&egui_prof.runtime_socket_path)
            .await
            .expect("bind egui listener");

        // --no-ipc bypasses forwarding even when listener is active, and skips listener binding
        let no_ipc_req = ExternalOpenRequest {
            urls: vec!["note:side_by_side".to_string()],
            no_ipc: true,
            ..ExternalOpenRequest::default()
        };
        assert!(!try_forward_for_profile(&iced_prof, &no_ipc_req));
        let mut disabled_prof = iced_prof.clone();
        disabled_prof.apply_cli_open_request(&no_ipc_req);
        assert!(!disabled_prof.ipc_enabled);
        assert!(
            bind_ipc_listener_for_profile(&disabled_prof)
                .await
                .expect("disabled listener check")
                .is_none()
        );

        // Forwarding to iced vs egui routes strictly to the matching toolkit's listener
        let iced_prof_clone = iced_prof.clone();
        let send_iced = tokio::task::spawn_blocking(move || {
            let req = ExternalOpenRequest {
                urls: vec!["note:for_iced".to_string()],
                ..ExternalOpenRequest::default()
            };
            try_forward_for_profile(&iced_prof_clone, &req)
        });
        let got_iced = iced_listener.next_request().await.expect("iced request");
        assert!(send_iced.await.expect("join iced sender"));
        assert_eq!(got_iced.urls, vec!["note:for_iced".to_string()]);

        let egui_prof_clone = egui_prof.clone();
        let send_egui = tokio::task::spawn_blocking(move || {
            let req = ExternalOpenRequest {
                urls: vec!["note:for_egui".to_string()],
                background: true,
                ..ExternalOpenRequest::default()
            };
            try_forward_for_profile(&egui_prof_clone, &req)
        });
        let got_egui = egui_listener.next_request().await.expect("egui request");
        assert!(send_egui.await.expect("join egui sender"));
        assert_eq!(got_egui.urls, vec!["note:for_egui".to_string()]);
        assert!(got_egui.background);
    }

    #[test]
    fn test_settings_controller_relocation_plugin_persistence_bundle_roundtrip_and_factory_reset() {
        use bough_core::{PluginKeybindSpec, ShellCommand, ThemePreset};
        use std::collections::HashMap;

        #[derive(Default)]
        struct MockHost {
            notes_font_size: u32,
            recompiled_count: usize,
        }

        impl SettingsPluginHost for MockHost {
            fn registered_ids(&self) -> Vec<&str> {
                vec!["notes"]
            }

            fn settings_summaries(
                &self,
                settings: & bough_core::ShellSettings,
                _is_standalone: bool,
            ) -> Vec<PluginSettingsSummary> {
                vec![PluginSettingsSummary {
                    plugin_id: "notes".to_string(),
                    plugin_name: "Notes".to_string(),
                    description: "Reference notes".to_string(),
                    enabled: settings.is_plugin_enabled("notes"),
                    sections: vec![("general".to_string(), "General".to_string())],
                    keybind_specs: self.plugin_keybind_specs("notes"),
                }]
            }

            fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<PluginKeybindSpec> {
                if plugin_id == "notes" {
                    vec![PluginKeybindSpec {
                        action_id: "new_note".to_string(),
                        label: "New Note".to_string(),
                        default_sequences: vec!["n".to_string()],
                        allow_while_input_focused: false,
                        category: None,
                    }]
                } else {
                    Vec::new()
                }
            }

            fn recompile_plugin_keybinds(&mut self, _settings: &bough_core::ShellSettings) {
                self.recompiled_count += 1;
            }

            fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
                let mut m = HashMap::new();
                m.insert(
                    "notes".to_string(),
                    serde_json::json!({ "font_size": self.notes_font_size }),
                );
                m
            }

            fn import_all_plugin_settings_with_writer(
                &mut self,
                plugins: &HashMap<String, serde_json::Value>,
                profile: &ShellProfile,
                settings: &bough_core::ShellSettings,
                write_fn: &mut dyn FnMut(&Path, &str),
            ) -> Result<usize, String> {
                let mut applied = 0usize;
                if let Some(val) = plugins.get("notes") {
                    self.notes_font_size = val
                        .get("font_size")
                        .and_then(|v| v.as_u64())
                        .ok_or_else(|| "invalid notes font_size".to_string())?
                        as u32;
                    let ctx = profile.plugin_context_for("notes", settings);
                    let json = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
                    write_fn(&ctx.config_file, &json);
                    applied += 1;
                }
                Ok(applied)
            }

            fn save_plugin_settings_with_writer(
                &self,
                plugin_id: &str,
                profile: &ShellProfile,
                settings: &bough_core::ShellSettings,
                write_fn: &mut dyn FnMut(&Path, &str),
            ) {
                if plugin_id == "notes" {
                    let ctx = profile.plugin_context_for("notes", settings);
                    let val = serde_json::json!({ "font_size": self.notes_font_size });
                    if let Ok(json) = serde_json::to_string_pretty(&val) {
                        write_fn(&ctx.config_file, &json);
                    }
                }
            }

            fn reset_plugin_settings_with_writer(
                &mut self,
                plugin_id: &str,
                profile: &ShellProfile,
                settings: &bough_core::ShellSettings,
                write_fn: &mut dyn FnMut(&Path, &str),
            ) -> bool {
                if plugin_id == "notes" {
                    self.notes_font_size = 14;
                    self.save_plugin_settings_with_writer("notes", profile, settings, write_fn);
                    true
                } else {
                    false
                }
            }

            fn reset_all_plugin_settings_with_writer(
                &mut self,
                profile: &ShellProfile,
                settings: &bough_core::ShellSettings,
                write_fn: &mut dyn FnMut(&Path, &str),
            ) {
                let _ = self.reset_plugin_settings_with_writer("notes", profile, settings, write_fn);
            }
        }

        let sandbox = TestSandbox::new("bough_runtime_settings_ctrl");
        let mut ctrl = SettingsController::sandboxed(sandbox.path());
        let mut host = MockHost {
            notes_font_size: 18,
            recompiled_count: 0,
        };

        // Theme + custom color + keybind conflict stripping
        let _ = ctrl.set_global_theme("tomorrow");
        assert_eq!(ctrl.global_colors(), &ThemePreset::Tomorrow.colors());
        ctrl.set_shell_keybind("toggle_sidebar", "Ctrl+l");
        assert_eq!(
            ctrl.compiled_keybinds()
                .get(&bough_core::KeybindChord::parse("Ctrl+l").expect("chord")),
            Some(ShellCommand::ToggleSidebar)
        );
        ctrl.set_plugin_keybind("notes", "new_note", "c", &mut host);
        assert_eq!(host.recompiled_count, 1);

        // Relocate config directory and verify two-stage bootstrap recovery + plugin JSON save
        let relocated_cfg = sandbox.path().join("relocated_cfg");
        let _ = ctrl.relocate_profile_path(ProfilePathKind::ConfigDir, Some(relocated_cfg.clone()));
        assert_eq!(ctrl.profile().config_dir, relocated_cfg);
        ctrl.save_plugin_settings("notes", &host);
        assert_eq!(
            ctrl.read_plugin_settings_json("notes"),
            Some(serde_json::json!({ "font_size": 18 }))
        );

        let reloaded = ctrl.reload_from_io();
        assert_eq!(reloaded.theme, "tomorrow");
        assert_eq!(reloaded.profile().config_dir, relocated_cfg);

        // Export SettingsBundle (portable: custom_config_dir stripped) -> reset -> import back
        let bundle_path = sandbox.path().join("portable_bundle.json");
        let _ = ctrl.export_to_path(&bundle_path, &host);
        assert!(bundle_path.is_file());

        ctrl.request_reset(PendingSettingsReset::AllSettings);
        let _ = ctrl.confirm_pending_reset(&mut host);
        assert_eq!(ctrl.theme, "dark");
        assert_eq!(host.notes_font_size, 14);
        assert_eq!(ctrl.profile().config_dir, sandbox.path().join("config"));

        // Re-apply custom_config_dir on target machine and ensure import preserves machine-local dir
        let _ = ctrl.relocate_profile_path(ProfilePathKind::ConfigDir, Some(relocated_cfg.clone()));
        let _ = ctrl.import_from_path(&bundle_path, &mut host);
        assert_eq!(ctrl.theme, "tomorrow");
        assert_eq!(host.notes_font_size, 18);
        assert_eq!(ctrl.profile().config_dir, relocated_cfg);
    }

    #[tokio::test]
    async fn test_media_store_header_probe_capped_preview_gif_tiled_worker_coalescing_and_private_epoch_purge()
     {
        use bough_core::MediaKey;
        use image::codecs::gif::{GifEncoder, Repeat};
        use image::{Delay, Frame, ImageFormat, Rgba, RgbaImage};
        use std::io::Cursor;
        use std::time::Duration;

        fn encode_png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
            let img = RgbaImage::from_pixel(w, h, Rgba(color));
            let mut buf = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
                .expect("encode png");
            buf
        }

        fn encode_gif() -> Vec<u8> {
            let mut buf = Vec::new();
            {
                let mut enc = GifEncoder::new(&mut buf);
                enc.set_repeat(Repeat::Infinite).expect("repeat");
                let f1 = Frame::from_parts(
                    RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255])),
                    0,
                    0,
                    Delay::from_numer_denom_ms(70, 1),
                );
                let f2 = Frame::from_parts(
                    RgbaImage::from_pixel(4, 4, Rgba([0, 255, 0, 255])),
                    0,
                    0,
                    Delay::from_numer_denom_ms(130, 1),
                );
                enc.encode_frames([f1, f2]).expect("encode frames");
            }
            buf
        }

        let sandbox = TestSandbox::new("bough_runtime_media_store");
        let pub_sub = sandbox.join("__private__");
        std::fs::create_dir_all(&pub_sub).expect("create __private__ folder");
        let pub_path = pub_sub.join("hd_wall.png");
        std::fs::write(&pub_path, encode_png(2400, 1600, [20, 90, 180, 255]))
            .expect("write pub png");
        let pub_key = MediaKey::from(pub_path.as_path());

        let mut store = MediaStore::new();
        store.set_progressive_async(true);

        // 1. Header-only dimension probing does not decode full RGBA pixels
        assert_eq!(store.resolve_full_dimensions(&pub_key), Some((2400, 1600)));
        assert!(!store.has_cached_full_media(&pub_key));

        // 2. Preview buffer is capped strictly <= MAX_SYNC_RGBA_PIXELS (512_000)
        let preview = store
            .resolve_preview_buffer(&pub_key)
            .expect("capped preview");
        assert!(preview.width * preview.height <= MAX_SYNC_RGBA_PIXELS);
        assert_eq!(
            preview.rgba.len(),
            (preview.width as usize) * (preview.height as usize) * 4
        );

        // 3. GIF animation RGBA frame decoding & timing
        let priv_gif_key = MediaKey::ephemeral("secret.gif");
        store.store_private_bytes(&priv_gif_key, encode_gif());
        let gif = store.ensure_gif(&priv_gif_key).expect("decode gif");
        assert_eq!(gif.frame_count(), 2);
        assert_eq!(gif.total_duration, Duration::from_millis(200));
        assert_eq!(
            gif.frame_at(Duration::from_millis(10)).expect("f0").rgba[0..4],
            [255, 0, 0, 255]
        );
        assert_eq!(
            gif.frame_at(Duration::from_millis(90)).expect("f1").rgba[0..4],
            [0, 255, 0, 255]
        );

        // 4. Background worker CatmullRom sub-512k <=2048px tile slicing, Notify wakeup & 35ms resize coalescing
        let notify = store.completion_notify();
        let notified = notify.notified();
        assert!(store.peek_or_enqueue_tiled_rgba(&pub_key, 2400, 1600).is_none());
        tokio::time::timeout(Duration::from_secs(5), notified)
            .await
            .expect("worker completion notify");
        assert!(store.wait_for_background_idle(Duration::from_secs(5)));
        let tiled = store
            .peek_or_enqueue_tiled_rgba(&pub_key, 2400, 1600)
            .expect("cached 2400x1600 tiles");
        assert!(tiled.tiles.len() > 1);
        for tile in &tiled.tiles {
            assert!(tile.width <= MAX_ATLAS_TILE_WIDTH);
            assert!(tile.width * tile.height <= MAX_SYNC_RGBA_PIXELS);
        }
        assert_eq!(store.cached_tiled_render_count_for(&pub_key), 1);

        for w in [700u32, 720, 740, 760, 780, 800, 820, 840, 860, 900] {
            let h = (w * 2) / 3;
            assert!(store.peek_or_enqueue_tiled_rgba(&pub_key, w, h).is_none());
        }
        assert!(store.wait_for_background_idle(Duration::from_secs(5)));
        assert!(store.has_cached_tiled_render(&pub_key, 900, 600));
        assert_eq!(store.cached_tiled_render_count_for(&pub_key), 2);

        // 5. PrivateTab epoch invalidation rejects in-flight worker decode and purges all private caches
        let secret_img_key = MediaKey::ephemeral("in_flight_secret.png");
        store.store_private_bytes(&secret_img_key, encode_png(2200, 1500, [200, 30, 120, 255]));
        let pre_epoch = store.current_epoch_for(&secret_img_key).expect("secret epoch");
        assert!(store.peek_or_enqueue_tiled_rgba(&secret_img_key, 1600, 1100).is_none());
        std::thread::sleep(Duration::from_millis(15));

        store.clear_private();
        assert!(store.wait_for_background_idle(Duration::from_secs(5)));

        assert!(!store.is_epoch_valid(&secret_img_key, pre_epoch));
        assert!(!store.has_private_bytes(&secret_img_key));
        assert!(!store.has_cached_full_media(&secret_img_key));
        assert_eq!(store.resolve_full_dimensions(&secret_img_key), None);
        assert!(store.resolve_preview_buffer(&secret_img_key).is_none());
        assert!(store.get_gif(&priv_gif_key).is_none());
        // Public disk image inside "__private__" folder remains cached & valid!
        assert!(store.has_cached_tiled_render(&pub_key, 900, 600));
    }
}
