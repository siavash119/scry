//! End-to-end integration tests for Milestone 5: Lightweight `MediaLightbox`
//! (shared overlay, `Z` keybind, prev/next stepping, `Fit <-> 1:1` zoom, `SavedMedia` export,
//! external video player delegation, and strict dismissal/cleanup).

#![cfg(feature = "notes")]

use scry_core::{
    CardMediaTileKind, DomainKeyCode, DomainNamedKey, KeyPressInput, MediaKey,
    STREAM_ACTION_SAVE_FOCUSED_MEDIA, TabModifyOp, TestSandbox, WindowGeometry,
};
use scry_plugin_notes::NotesPlugin;
use scry_runtime::{
    ActiveModal, MediaLightboxAction, MediaLightboxItem, MediaLightboxRequest, MediaLightboxZoom,
    RuntimeRouter, RuntimeWindowId, ShellAction, ShellBoot, ShellCore, ShellProfile,
};

const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

#[tokio::test]
async fn test_media_lightbox_navigation_zoom_saved_media_video_delegation_and_cleanup() {
    let sandbox = TestSandbox::new("media_lightbox_e2e");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    core.set_settle_capture(true);
    let win1 = core.workspace().focused_id().expect("initial window");

    // Stage a real disk image and an ephemeral (private) image in MediaStore.
    let disk_img = sandbox.path().join("sample_disk.png");
    std::fs::write(&disk_img, TINY_PNG).expect("write disk png");
    let ephem_key = MediaKey::Ephemeral("priv_lightbox_img".to_string());
    core.media_store_mut()
        .store_private_bytes(&ephem_key, TINY_PNG.to_vec());

    // 1. Single-video request delegates directly to external media player without opening overlay.
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![MediaLightboxItem {
                media_key: MediaKey::Ephemeral("missing_video".to_string()),
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Video,
                title: "Clip".to_string(),
                subtitle: "MP4".to_string(),
                suggested_filename: "clip.mp4".to_string(),
                external_url: Some("https://example.test/clip.mp4".to_string()),
                natural_dims: Some((1280, 720)),
                original_fetcher: None,
            }],
            initial_index: 0,
            is_private: false,
        },
    });
    assert!(
        !core.media_lightbox().is_open,
        "single-video request must delegate to external player instead of opening static overlay"
    );
    assert!(
        core.recorded_external_media()
            .iter()
            .any(|u| u == "https://example.test/clip.mp4"),
        "single-video request must invoke external media player"
    );

    // 2. Open multi-item lightbox (disk image, ephemeral private image, video slide).
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![
                MediaLightboxItem {
                    media_key: MediaKey::Disk(disk_img.clone()),
                    fallback_thumbnail: None,
                    kind: CardMediaTileKind::Image,
                    title: "Disk Image".to_string(),
                    subtitle: "1x1 PNG".to_string(),
                    suggested_filename: "disk_pic.png".to_string(),
                    external_url: None,
                    natural_dims: Some((1, 1)),
                    original_fetcher: None,
                },
                MediaLightboxItem {
                    media_key: ephem_key.clone(),
                    fallback_thumbnail: None,
                    kind: CardMediaTileKind::Image,
                    title: "Private Image".to_string(),
                    subtitle: "1x1 PNG".to_string(),
                    suggested_filename: "private_pic.png".to_string(),
                    external_url: None,
                    natural_dims: Some((1, 1)),
                    original_fetcher: None,
                },
                MediaLightboxItem {
                    media_key: MediaKey::Ephemeral("missing_video_2".to_string()),
                    fallback_thumbnail: None,
                    kind: CardMediaTileKind::Video,
                    title: "Stream Video".to_string(),
                    subtitle: "WEBM".to_string(),
                    suggested_filename: "stream.webm".to_string(),
                    external_url: Some("https://example.test/stream.webm".to_string()),
                    natural_dims: Some((1920, 1080)),
                    original_fetcher: None,
                },
            ],
            initial_index: 0,
            is_private: false,
        },
    });
    assert!(core.media_lightbox().is_open);
    assert_eq!(core.media_lightbox().index, 0);
    assert_eq!(core.media_lightbox().zoom, MediaLightboxZoom::Fit);

    // 3. Toggle Fit <-> 1:1 with `z`, zoom in `+`, zoom out `-`, reset `0`.
    let fx_z = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
        is_input_focused: false,
    });
    assert!(fx_z.key_consumed);
    assert_eq!(core.media_lightbox().zoom, MediaLightboxZoom::Actual);

    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("+", DomainKeyCode::Equal),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().zoom, MediaLightboxZoom::Custom(125));

    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("-", DomainKeyCode::Minus),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().zoom, MediaLightboxZoom::Actual);

    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("0", DomainKeyCode::Digit0),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().zoom, MediaLightboxZoom::Fit);

    // 4. Quick-Save disk image via `Alt+Shift+m` into saved_media_dir (off-thread via shell_tasks).
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("m", DomainKeyCode::KeyM)
            .with_alt()
            .with_shift(),
        is_input_focused: false,
    });
    let _ = core.settle().await;
    let saved_dir = core
        .settings()
        .profile()
        .effective_saved_media_dir(core.settings());
    let saved_disk = saved_dir.join("disk_pic.png");
    assert!(
        saved_disk.is_file(),
        "Alt+Shift+m must Quick-Save disk image to saved_media_dir"
    );
    assert_eq!(std::fs::read(&saved_disk).expect("read saved"), TINY_PNG);

    // 5. Step Next (`ArrowRight`) to ephemeral private image and Save As… to explicit destination.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::ArrowRight, DomainKeyCode::ArrowRight),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().index, 1);
    let explicit_dest = sandbox.path().join("custom_export.png");
    let _ = core.dispatch(ShellAction::MediaLightboxSaveAsPicked {
        path: Some(explicit_dest.clone()),
    });
    let _ = core.settle().await;
    assert!(
        explicit_dest.is_file(),
        "Save As must export ephemeral private image bytes to explicit destination"
    );
    assert_eq!(std::fs::read(&explicit_dest).expect("read export"), TINY_PNG);

    // 6. Step Next (`l`) to video slide -> Enter delegates playback to external media player.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("l", DomainKeyCode::KeyL),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().index, 2);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        is_input_focused: false,
    });
    assert!(
        core.recorded_external_media()
            .iter()
            .any(|u| u == "https://example.test/stream.webm"),
        "Enter on a Video slide in MediaLightbox must delegate to external media player"
    );

    // 7. Wrapping Next via Iced-style unmodified shifted `]` returns to index 0;
    //    Iced-style unmodified shifted `[` wraps back to index 2; Iced-style `o`+Shift launches video.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("]", DomainKeyCode::BracketRight).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().index, 0);
    // Ctrl+Alt+m Save As in sandbox mode writes directly to default saved_media_dir path off-thread.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("m", DomainKeyCode::KeyM)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    let _ = core.settle().await;
    assert!(
        core.media_lightbox()
            .status_message
            .as_deref()
            .is_some_and(|s| s.starts_with("Saved to ")),
        "Ctrl+Alt+m must complete Save As in sandbox mode"
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("[", DomainKeyCode::BracketLeft).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().index, 2);
    let before_ext = core.recorded_external_media().len();
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        core.recorded_external_media().len(),
        before_ext + 1,
        "Iced-style Shift+o must delegate Video slide to external media player"
    );

    // 8. Escape dismisses overlay and clears lightweight item list immediately.
    let fx_esc = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(fx_esc.key_consumed);
    assert!(!core.media_lightbox().is_open);
    assert!(core.media_lightbox().items.is_empty());

    // 9. Switching tabs also closes an open lightbox cleanly.
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![MediaLightboxItem {
                media_key: MediaKey::Disk(disk_img),
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Image,
                title: "Disk Image".to_string(),
                subtitle: "1x1 PNG".to_string(),
                suggested_filename: "disk_pic.png".to_string(),
                external_url: None,
                natural_dims: Some((1, 1)),
                original_fetcher: None,
            }],
            initial_index: 0,
            is_private: false,
        },
    });
    assert!(core.media_lightbox().is_open);
    let _ = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: false,
            select: false,
        },
    );
    let other_tid = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().root_tabs.last().copied())
        .expect("second tab");
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win1),
        tab_id: other_tid,
    });
    assert!(
        !core.media_lightbox().is_open,
        "SelectTab must dismiss an open MediaLightbox"
    );

    // 10. Closing the owning PrivateWindow dismisses the lightbox, clears private metadata,
    //     and stops intercepting keys in the remaining normal window.
    let priv_win = RuntimeWindowId::unique();
    let mut priv_tree = scry_core::TabTree::new_private_window();
    priv_tree.bump_next_id(core.workspace().next_tab_id());
    let _ = core.workspace_mut().open_window(
        priv_win,
        priv_tree,
        WindowGeometry::default(),
        false,
    );
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(priv_win),
        request: MediaLightboxRequest {
            items: vec![MediaLightboxItem {
                media_key: ephem_key,
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Image,
                title: "Secret Private".to_string(),
                subtitle: "1x1 PNG".to_string(),
                suggested_filename: "secret.png".to_string(),
                external_url: None,
                natural_dims: Some((1, 1)),
                original_fetcher: None,
            }],
            initial_index: 0,
            is_private: true,
        },
    });
    assert!(core.media_lightbox().is_open);
    assert_eq!(core.media_lightbox().window_id, Some(priv_win));

    // Keys sent to win1 while lightbox is open on priv_win are NOT hijacked.
    let fx_other = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
        is_input_focused: false,
    });
    assert_eq!(
        core.media_lightbox().zoom,
        MediaLightboxZoom::Fit,
        "keys in non-lightbox window must not mutate lightbox zoom"
    );
    let _ = fx_other;

    let _ = core.dispatch(ShellAction::CloseWindow(priv_win));
    assert!(
        !core.media_lightbox().is_open,
        "closing the lightbox's owning window must dismiss MediaLightbox"
    );
    assert!(
        core.media_lightbox().items.is_empty(),
        "closing the private window must clear private MediaLightbox metadata"
    );

    // 11. ActiveModal exclusivity: opening QuickSwitcher while MediaLightbox is open closes
    //     MediaLightbox, and rebound SavedMedia keybinds are honored inside MediaLightbox.
    core.settings_mut()
        .set_stream_keybind(STREAM_ACTION_SAVE_FOCUSED_MEDIA, "Ctrl+Shift+y");
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![MediaLightboxItem {
                media_key: MediaKey::Disk(sandbox.path().join("sample_disk.png")),
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Image,
                title: "Rebound Test".to_string(),
                subtitle: "1x1 PNG".to_string(),
                suggested_filename: "rebound_pic.png".to_string(),
                external_url: None,
                natural_dims: Some((1, 1)),
                original_fetcher: None,
            }],
            initial_index: 0,
            is_private: false,
        },
    });
    assert_eq!(core.active_modal(), ActiveModal::MediaLightbox(win1));
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("Y", DomainKeyCode::KeyY)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    let _ = core.settle().await;
    assert!(
        saved_dir.join("rebound_pic.png").is_file(),
        "MediaLightbox must honor user-rebound STREAM_ACTION_SAVE_FOCUSED_MEDIA keybind"
    );

    // Opening QuickSwitcher via QuickSwitcherAction::Open must automatically close MediaLightbox!
    let _ = core.dispatch(ShellAction::QuickSwitcher {
        window_id: Some(win1),
        action: scry_runtime::QuickSwitcherAction::Open,
    });
    assert_eq!(core.active_modal(), ActiveModal::QuickSwitcher(win1));
    assert!(!core.media_lightbox().is_open);
    assert!(core.quick_switcher().is_open);

    // 12. Opening MediaLightbox with an uncached original + LightboxOriginalFetcher automatically
    //     closes QuickSwitcher, fetches the full original off-thread via shell_tasks, and stores it!
    let fetched_key = MediaKey::Ephemeral("lightbox:fetched_orig".to_string());
    assert!(!core.media_store().is_media_available(fetched_key.clone()));
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![MediaLightboxItem {
                media_key: fetched_key.clone(),
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Image,
                title: "Remote Original".to_string(),
                subtitle: "1x1 PNG".to_string(),
                suggested_filename: "remote_orig.png".to_string(),
                external_url: Some("https://example.test/remote_orig.png".to_string()),
                natural_dims: Some((1, 1)),
                original_fetcher: Some(scry_runtime::LightboxOriginalFetcher::new(|| async {
                    Ok(TINY_PNG.to_vec())
                })),
            }],
            initial_index: 0,
            is_private: false,
        },
    });
    assert_eq!(core.active_modal(), ActiveModal::MediaLightbox(win1));
    assert!(!core.quick_switcher().is_open);
    assert!(core.media_lightbox().is_loading_original);
    let _ = core.settle().await;
    assert!(!core.media_lightbox().is_loading_original);
    assert_eq!(
        core.media_store().get_private_bytes(&fetched_key).as_deref(),
        Some(TINY_PNG),
        "MediaLightbox must auto-download full original bytes into MediaStore via shell_tasks"
    );

    // Close lightbox cleanly.
    let _ = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::Close,
    });
    assert!(!core.media_lightbox().is_open);
}
