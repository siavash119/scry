#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use scry_core::{
    CardWidthMode, DomainKeyCode, KeyPressInput, ShellCommand, TestSandbox,
    compute_universal_card_width,
};
use scry_plugin_x::client::XEndpoints;
use scry_plugin_x::core::card_spec::build_stream_item_card_spec_with_index;
use scry_plugin_x::core::nested_replies::build_tab_reply_index;
use scry_plugin_x::model::post::{XNestedPath, XSubKey};
#[cfg(unix)]
use scry_plugin_x::{XDraftTarget, XExternalPlaybackMode};
use scry_plugin_x::{
    XAuthor, XMediaAttachment, XMediaKind, XMessage, XPlugin, XPost, XSettings, XStreamItem,
    XTabSession, X_PLUGIN_ID,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn make_tiny_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(32, 24, image::Rgba([40, 130, 210, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode png");
    buf.into_inner()
}

async fn spawn_nested_and_timeline_mock_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let signing_html = Arc::new(format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    ));
    let png = Arc::new(make_tiny_png());

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = Arc::clone(&signing_html);
            let spng = Arc::clone(&png);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32_768];
                let mut total = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut buf[total..]).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    total += n;
                    if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") || total == buf.len() {
                        break;
                    }
                }
                let raw = String::from_utf8_lossy(&buf[..total]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let full_path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let path_only = full_path.split('?').next().unwrap_or(full_path);

                let (status, ct, body): (u16, &str, Vec<u8>) = match path_only {
                    "/" | "/i/embed" => (200, "text/html", html.as_bytes().to_vec()),
                    "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    _ if path_only.starts_with("/media/") || path_only.contains("_thumb/") => {
                        (200, "image/png", (*spng).clone())
                    }
                    _ if path_only.ends_with("/HomeLatestTimeline") => {
                        let j = serde_json::json!({
                            "data": {
                                "home": {
                                    "home_timeline_urt": {
                                        "instructions": [{
                                            "type": "TimelineAddEntries",
                                            "entries": [{
                                                "entryId": "tweet-500",
                                                "sortIndex": "500",
                                                "content": {
                                                    "entryType": "TimelineTimelineItem",
                                                    "itemContent": {
                                                        "itemType": "TimelineTweet",
                                                        "tweet_results": {
                                                            "result": {
                                                                "__typename": "Tweet",
                                                                "rest_id": "500",
                                                                "core": {"user_results": {"result": {"rest_id": "u5", "legacy": {"name": "Timeline Author", "screen_name": "tl_author"}}}},
                                                                "legacy": {
                                                                    "id_str": "500",
                                                                    "full_text": "Timeline root post 500 with unloaded replies",
                                                                    "created_at": "Sat Nov 28 06:00:00 +0000 2026",
                                                                    "reply_count": 2
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }]
                                        }]
                                    }
                                }
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if path_only.ends_with("/TweetDetail") => {
                        if full_path.contains("500") {
                            let j = serde_json::json!({
                                "data": {
                                    "threaded_conversation_with_injections_v2": {
                                        "instructions": [{
                                            "type": "TimelineAddEntries",
                                            "entries": [
                                                {
                                                    "entryId": "tweet-500",
                                                    "content": {
                                                        "entryType": "TimelineTimelineItem",
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "500",
                                                                    "core": {"user_results": {"result": {"rest_id": "u5", "legacy": {"name": "Timeline Author", "screen_name": "tl_author"}}}},
                                                                    "legacy": {"id_str": "500", "full_text": "Timeline root post 500 with unloaded replies", "created_at": "Sat Nov 28 06:00:00 +0000 2026", "reply_count": 1}
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "entryId": "conversationthread-501",
                                                    "content": {
                                                        "entryType": "TimelineTimelineModule",
                                                        "items": [{
                                                            "entryId": "conversationthread-501-tweet-501",
                                                            "item": {
                                                                "itemContent": {
                                                                    "itemType": "TimelineTweet",
                                                                    "tweet_results": {
                                                                        "result": {
                                                                            "__typename": "Tweet",
                                                                            "rest_id": "501",
                                                                            "core": {"user_results": {"result": {"rest_id": "u51", "legacy": {"name": "Fetched Replier", "screen_name": "fetched_reply"}}}},
                                                                            "legacy": {
                                                                                "id_str": "501",
                                                                                "full_text": "On-demand inline reply 501!",
                                                                                "created_at": "Sat Nov 28 06:01:00 +0000 2026",
                                                                                "in_reply_to_status_id_str": "500",
                                                                                "in_reply_to_screen_name": "tl_author"
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }]
                                                    }
                                                }
                                            ]
                                        }]
                                    }
                                }
                            });
                            (200, "application/json", j.to_string().into_bytes())
                        } else {
                            let j = serde_json::json!({
                                "data": {
                                    "threaded_conversation_with_injections_v2": {
                                        "instructions": [{
                                            "type": "TimelineAddEntries",
                                            "entries": [
                                                {
                                                    "entryId": "tweet-100",
                                                    "content": {
                                                        "entryType": "TimelineTimelineItem",
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "100",
                                                                    "core": {"user_results": {"result": {"rest_id": "u1", "legacy": {"name": "Alice Ancestor", "screen_name": "alice_anc"}}}},
                                                                    "legacy": {"id_str": "100", "full_text": "Ancestor post 100", "created_at": "Sat Nov 28 05:00:00 +0000 2026"}
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "entryId": "tweet-200",
                                                    "content": {
                                                        "entryType": "TimelineTimelineItem",
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "200",
                                                                    "core": {"user_results": {"result": {"rest_id": "u2", "legacy": {"name": "Focal Rust", "screen_name": "focal_rust"}}}},
                                                                    "legacy": {
                                                                        "id_str": "200",
                                                                        "full_text": "Focal video post 200 with nested replies",
                                                                        "created_at": "Sat Nov 28 05:02:00 +0000 2026",
                                                                        "in_reply_to_status_id_str": "100",
                                                                        "in_reply_to_screen_name": "alice_anc",
                                                                        "extended_entities": {
                                                                            "media": [{
                                                                                "id_str": "mv200",
                                                                                "type": "video",
                                                                                "media_url_https": format!("http://{addr}/media/v200.png"),
                                                                                "original_info": {"width": 1280, "height": 720},
                                                                                "video_info": {"variants": [{"bitrate": 2000000, "content_type": "video/mp4", "url": "https://video.twimg.com/ext_tw_video/v200.mp4"}]}
                                                                            }]
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "entryId": "conversationthread-300",
                                                    "content": {
                                                        "entryType": "TimelineTimelineModule",
                                                        "items": [
                                                            {
                                                                "entryId": "conversationthread-300-tweet-300",
                                                                "item": {
                                                                    "itemContent": {
                                                                        "itemType": "TimelineTweet",
                                                                        "tweet_results": {
                                                                            "result": {
                                                                                "__typename": "Tweet",
                                                                                "rest_id": "300",
                                                                                "core": {"user_results": {"result": {"rest_id": "u3", "legacy": {"name": "Bob Reply", "screen_name": "bob_reply"}}}},
                                                                                "legacy": {
                                                                                    "id_str": "300",
                                                                                    "full_text": "Direct reply 300 to 200",
                                                                                    "created_at": "Sat Nov 28 05:05:00 +0000 2026",
                                                                                    "in_reply_to_status_id_str": "200",
                                                                                    "in_reply_to_screen_name": "focal_rust"
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            },
                                                            {
                                                                "entryId": "conversationthread-300-tweet-400",
                                                                "item": {
                                                                    "itemContent": {
                                                                        "itemType": "TimelineTweet",
                                                                        "tweet_results": {
                                                                            "result": {
                                                                                "__typename": "Tweet",
                                                                                "rest_id": "400",
                                                                                "core": {"user_results": {"result": {"rest_id": "u4", "legacy": {"name": "Carol Subreply", "screen_name": "carol_sub"}}}},
                                                                                "legacy": {
                                                                                    "id_str": "400",
                                                                                    "full_text": "Nested sub-reply 400 to 300",
                                                                                    "created_at": "Sat Nov 28 05:08:00 +0000 2026",
                                                                                    "in_reply_to_status_id_str": "300",
                                                                                    "in_reply_to_screen_name": "bob_reply"
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        ]
                                                    }
                                                }
                                            ]
                                        }]
                                    }
                                }
                            });
                            (200, "application/json", j.to_string().into_bytes())
                        }
                    }
                    _ => (404, "text/plain", b"not found".to_vec()),
                };

                let hdr = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(hdr.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    format!("http://{addr}")
}

#[cfg(unix)]
fn press_iced_char(shell: &mut scry_iced::BrowserShell, ch: char, shift: bool) {
    let code = match ch.to_ascii_lowercase() {
        'c' => DomainKeyCode::KeyC,
        'd' => DomainKeyCode::KeyD,
        'j' => DomainKeyCode::KeyJ,
        'k' => DomainKeyCode::KeyK,
        'o' => DomainKeyCode::KeyO,
        'q' => DomainKeyCode::KeyQ,
        'w' => DomainKeyCode::KeyW,
        _ => DomainKeyCode::Other,
    };
    let mut input = KeyPressInput::char(ch.to_string(), code);
    if shift {
        input = input.with_shift();
    }
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input,
        is_input_focused: false,
    });
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inline_nested_replies_mpv_player_and_web_keybinds_round_trip() {
    let origin = spawn_nested_and_timeline_mock_server().await;
    let sandbox = TestSandbox::new("x_nested_and_mpv");
    let profile = scry_iced::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());

    // Default settings must pre-configure `DownloadArchiveThenPlay` (`yt-dlp` -> archive -> native OS player)
    let defaults = XSettings::default();
    let shell_defaults = scry_core::ShellSettings::default();
    assert_eq!(
        defaults.external_playback_mode,
        XExternalPlaybackMode::DownloadArchiveThenPlay
    );
    assert_eq!(shell_defaults.yt_dlp_command, "yt-dlp");
    assert_eq!(shell_defaults.external_player_command, "");
    assert!(defaults.prefer_status_url_for_player);

    // Create a sandbox-local mock `yt-dlp` executable script that verifies `.x.com` cookies were
    // passed and writes a valid MP4 file to the `-o` template path!
    let mock_ytdlp = sandbox.path().join("mock_yt_dlp.sh");
    {
        let script = r#"#!/bin/sh
OUT=""
while [ "$#" -gt 0 ]; do
    if [ "$1" = "-o" ]; then
        shift
        OUT="$1"
    fi
    shift
done
DEST=$(printf "%s" "$OUT" | sed 's/%(ext)s/mp4/g')
printf '\000\000\000\030ftypmp42\000\000\000\000mp42isomMOCKVIDEO' > "$DEST"
"#;
        std::fs::write(&mock_ytdlp, script).expect("write mock yt-dlp");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&mock_ytdlp, std::fs::Permissions::from_mode(0o755))
                .expect("chmod mock yt-dlp");
        }
    }

    let router = scry_iced::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();

    if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_nest; ct0=csrf_nest; twid=u%3D999", false);
    }
    let _ = shell.apply_settings(|s, r| {
        s.handle(
            scry_runtime::SettingsEvent::ui(
                scry_runtime::ShellSettingsMessage::SetYtDlpCommand(
                    mock_ytdlp.to_string_lossy().into_owned(),
                ),
                false,
            ),
            r,
        )
    });

    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged(
            "https://x.com/focal_rust/status/200".to_string(),
        ),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;

    let tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("tid");
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.focused_idx),
        Some(1),
        "Focal post 200 should be focused initially"
    );

    // 1a. Default `DownloadArchiveThenPlay`: pressing `O` runs `yt-dlp`, archives the MP4 into `XStore` (`orig/`),
    //     populates `tab.media_origs`, and opens the local archived disk file in the native media player!
    press_iced_char(&mut shell, 'O', true);
    shell.settle_plugin_tasks_async().await;
    let archived_played = shell
        .plugin::<XPlugin>(X_PLUGIN_ID)
        .and_then(|c| c.last_external_media_played.clone())
        .expect("archived path played");
    assert!(
        std::path::Path::new(&archived_played).is_file()
            && archived_played.ends_with("mv200_ytdlp.mp4"),
        "DownloadArchiveThenPlay must archive yt-dlp output into XStore and pass local disk path to native player, got {archived_played}"
    );
    assert!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .is_some_and(|s| s.media_origs.contains_key("mv200")),
        "Archived video must be registered in tab.media_origs for instant offline replay"
    );

    // 1b. Switch to `OpenLinkInPlayer` mode: on an unarchived post (100), `O` opens the link directly in native player!
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SetExternalPlaybackMode(XExternalPlaybackMode::OpenLinkInPlayer),
    );
    press_iced_char(&mut shell, 'k', false);
    press_iced_char(&mut shell, 'O', true);
    assert_eq!(
        shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .and_then(|c| c.last_external_media_played.clone()),
        Some(format!("{origin}/alice_anc/status/100")),
        "OpenLinkInPlayer must pass post URL directly to native media player"
    );
    // Refocus focal post 200
    press_iced_char(&mut shell, 'j', false);

    // 2. Press `w` (`open_in_browser`) -> opens canonical URL in external browser
    press_iced_char(&mut shell, 'w', false);
    assert!(
        shell
            .shell_core()
            .recorded_external_urls()
            .iter()
            .any(|u| u == &format!("{origin}/focal_rust/status/200")),
        "w (`open_in_browser`) must emit ForceExternal URL, got {:?}",
        shell.shell_core().recorded_external_urls()
    );

    // 3. Inline recursive reply nesting (`c`, `J`, `C`, `K`, `q`, `d`):
    // Press `c` on post 200 -> expands direct reply 300 and parent 100 inline!
    press_iced_char(&mut shell, 'c', false);
    {
        let tstate = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .expect("tab");
        let root_200 = XNestedPath::root(200);
        assert!(
            tstate.is_nested_open(root_200, 300) && tstate.is_nested_open(root_200, 100),
            "c must expand direct reply 300 and parent 100 under root 200, got {:?}",
            tstate.stream.reply_tree
        );
    }

    // Press `J` -> steps into first nested card (`[200, 100]`), `J` again -> `[200, 300]`
    press_iced_char(&mut shell, 'J', true);
    press_iced_char(&mut shell, 'J', true);
    let path_200_300 = XNestedPath::from_slice(&[200, 300]).expect("path");
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.stream.sub_focus),
        Some(XSubKey::NestedPost {
            path: path_200_300,
            media_tile: None,
        }),
        "Second J must focus nested card [200, 300]"
    );

    // Press `c` on focused `[200, 300]` -> expands sub-reply 400 at depth 2 (`[200, 300, 400]`)!
    press_iced_char(&mut shell, 'c', false);
    // Press `J` -> steps into depth-2 `[200, 300, 400]`
    press_iced_char(&mut shell, 'J', true);
    let path_200_300_400 = XNestedPath::from_slice(&[200, 300, 400]).expect("path3");
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.stream.sub_focus),
        Some(XSubKey::NestedPost {
            path: path_200_300_400,
            media_tile: None,
        }),
        "J after c must focus depth-2 nested sub-reply [200, 300, 400]"
    );

    // Press `C` (`Shift+c`) while depth-2 `[200, 300, 400]` is focused -> collapses root post 200's
    // entire inline reply tree and clears sub_focus; re-expand root + depth-2 to continue test!
    press_iced_char(&mut shell, 'C', true);
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.stream.sub_focus),
        None,
        "Shift+c while focused on nested [200, 300, 400] must collapse root 200 and clear sub_focus"
    );
    press_iced_char(&mut shell, 'C', true);
    press_iced_char(&mut shell, 'J', true);
    press_iced_char(&mut shell, 'J', true);
    press_iced_char(&mut shell, 'c', false);
    press_iced_char(&mut shell, 'J', true);
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.stream.sub_focus),
        Some(XSubKey::NestedPost {
            path: path_200_300_400,
            media_tile: None,
        }),
        "Re-expanding root (C) and sub-reply (c) must restore depth-2 focus [200, 300, 400]"
    );

    // Press `q` while `[200, 300, 400]` is focused -> composer targets post 400 (@carol_sub), NOT root 200!
    press_iced_char(&mut shell, 'q', false);
    assert_eq!(
        shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .map(|c| c.composer.normal.draft.target.clone()),
        Some(XDraftTarget::Reply {
            status_id: 400,
            author_handle: "carol_sub".to_string(),
        }),
        "Post actions (like `q` reply) must target the focused nested post"
    );

    // Close composer overlay/focus so stream keybinds run again:
    let _ = shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::ToggleComposerPanel);

    // Press `d` on `[200, 300, 400]` -> closes depth-2 nested card and steps focus back to `[200, 300]`!
    press_iced_char(&mut shell, 'd', false);
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.stream.sub_focus),
        Some(XSubKey::NestedPost {
            path: path_200_300,
            media_tile: None,
        }),
        "d must close [200, 300, 400] and return focus to parent nested card [200, 300]"
    );

    // Press `K` twice -> steps `[200, 300]` -> `[200, 100]` -> clears `sub_focus` back to root 200!
    press_iced_char(&mut shell, 'K', true);
    press_iced_char(&mut shell, 'K', true);
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.stream.sub_focus),
        None
    );

    // 4. On HomeTimeline, pressing `c` on post 500 (unloaded replies) fetches thread 500 in background & expands 501 inline!
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;

    let home_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("home_tid");
    press_iced_char(&mut shell, 'c', false);
    shell.settle_plugin_tasks_async().await;
    {
        let tstate = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(home_tid))
            .expect("home tab");
        assert!(
            tstate.inline_resolved_posts().contains_key(&501)
                && tstate.is_nested_open(XNestedPath::root(500), 501),
            "Pressing `c` on timeline card 500 must fetch reply 501 and expand it inline, got resolved={:?} expansions={:?}",
            tstate.inline_resolved_posts().keys().collect::<Vec<_>>(),
            tstate.stream.reply_tree
        );
    }
}

#[test]
fn tight_mode_x_post_expands_width_to_fit_all_footer_and_reply_pills() {
    let post = XPost {
        status_id: 777,
        author: XAuthor {
            rest_id: "u777".to_string(),
            name: "Short".to_string(),
            handle: "short".to_string(),
            avatar_url: None,
            bio: String::new(),
            verified: false,
            protected: false,
        },
        text: "ok".to_string(),
        is_note_tweet: false,
        created_at_unix: 1_700_000_000,
        created_at_display: "2026-11-28".to_string(),
        in_reply_to_status_id: None,
        in_reply_to_handle: None,
        in_reply_to_user_id: None,
        reposted_by: None,
        media: vec![XMediaAttachment {
            media_id: "vid1".to_string(),
            kind: XMediaKind::Video,
            thumb_url: "https://pbs.twimg.com/thumb.jpg".to_string(),
            full_urls: vec![],
            video_mp4_url: Some("https://video.twimg.com/v.mp4".to_string()),
            alt_text: None,
            width: Some(1280),
            height: Some(720),
            thumb_key: None,
            full_key: None,
        }],
        quoted_post: None,
        poll: None,
        community_note: None,
        reply_count: 12,
        repost_count: 34,
        like_count: 567,
        bookmark_count: 8,
        view_count: Some(98_700),
        liked: false,
        reposted: false,
        bookmarked: false,
        possibly_sensitive: false,
        is_tombstone: false,
        deleted: false,
    };

    let tab = XTabSession::default();
    let settings = XSettings {
        card_width_mode: CardWidthMode::Tight,
        ..Default::default()
    };

    let (by_id, backlinks_map) = build_tab_reply_index(&tab);
    let mut own_ids = HashSet::new();
    own_ids.insert("u777".to_string());

    let item = XStreamItem::Post {
        post: Box::new(post),
        depth: 0,
        is_focal: false,
        is_ancestor: false,
    };
    let spec = build_stream_item_card_spec_with_index(
        &item,
        &tab,
        &settings,
        1.0,
        false,
        scry_core::TimestampDisplayMode::SystemTime,
        &by_id,
        &backlinks_map,
        &own_ids,
        false,
        &|_| false,
    );

    assert!(
        spec.footer_min_width > 420.0,
        "Footer natural width with Reply/Repost/Like/Bookmark/Play/Archive/Web/Delete/Views pills must exceed 420px (not hardcoded 260px), got {}",
        spec.footer_min_width
    );

    let tight_outer_w = compute_universal_card_width(&spec, 1200.0, 720.0, None);
    let expected_min_outer = spec.footer_min_width + spec.padding.left + spec.padding.right;
    assert!(
        tight_outer_w + 0.5 >= expected_min_outer,
        "CardWidthMode::Tight outer width ({tight_outer_w}) must fit all pills ({expected_min_outer}) on a single row"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn narrow_egui_x_view_header_wraps_without_overlapping_text_or_stream_cards() {
    let origin = spawn_nested_and_timeline_mock_server().await;
    let sandbox = TestSandbox::new("x_narrow_toolbar_wrap");
    let profile = scry_egui::ShellProfile::sandboxed("scry", "scry", false, sandbox.path())
        .with_toolkit_id("egui");
    let router = scry_egui::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
    let mut shell = scry_egui::BrowserShell::new(profile, router);
    if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_nw; ct0=csrf_nw; twid=u%3D999", false);
    }

    // Hide left sidebar so the entire 380px narrow window belongs to the X view
    let wid = shell.workspace().focused_id().expect("wid");
    shell.execute_shell_command(Some(wid), ShellCommand::ToggleSidebar);
    shell.submit_url("https://x.com/focal_rust/status/200");

    let ctx = egui::Context::default();
    let narrow_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(380.0, 640.0));
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(narrow_screen),
                ..Default::default()
            },
        );
    }
    let out = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(narrow_screen),
            ..Default::default()
        },
    );

    fn collect_text_boxes(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let s = t.galley.text().trim().to_string();
                if !s.is_empty() {
                    out.push((
                        s,
                        egui::Rect::from_min_size(t.pos, t.galley.rect.size()),
                    ));
                }
            }
            egui::epaint::Shape::Vec(v) => {
                for sub in v {
                    collect_text_boxes(sub, out);
                }
            }
            _ => {}
        }
    }

    let mut boxes = Vec::new();
    for clipped in &out.shapes {
        collect_text_boxes(&clipped.shape, &mut boxes);
    }

    let title_box = boxes
        .iter()
        .find(|(s, _)| s.starts_with("𝕏 "))
        .map(|(_, r)| *r)
        .expect("toolbar title must render");
    let refresh_box = boxes
        .iter()
        .find(|(s, _)| s.trim() == "Refresh" || s.contains("Refreshing"))
        .map(|(_, r)| *r)
        .expect("Refresh button must render");
    let first_card_box = boxes
        .iter()
        .find(|(s, _)| s.contains("Ancestor post 100") || s.contains("Focal video post 200"))
        .map(|(_, r)| *r)
        .expect("Stream cards must render below wrapped toolbar");

    assert!(
        refresh_box.top() >= title_box.bottom() - 2.0,
        "At 380px width, trailing toolbar buttons ({refresh_box:?}) must wrap onto a lower row beneath title ({title_box:?}) instead of colliding"
    );
    assert!(
        first_card_box.top() >= refresh_box.bottom(),
        "First stream card ({first_card_box:?}) must start below the wrapped multi-row toolbar ({refresh_box:?})"
    );

    // Pairwise check all toolbar text boxes (above `first_card_box.top()`) have zero interior overlap!
    let toolbar_boxes: Vec<&(String, egui::Rect)> = boxes
        .iter()
        .filter(|(_, r)| r.bottom() <= first_card_box.top())
        .collect();
    assert!(toolbar_boxes.len() >= 6);
    for i in 0..toolbar_boxes.len() {
        for j in (i + 1)..toolbar_boxes.len() {
            let (s_a, r_a) = toolbar_boxes[i];
            let (s_b, r_b) = toolbar_boxes[j];
            let inter = r_a.shrink(1.5).intersect(r_b.shrink(1.5));
            assert!(
                inter.width() <= 0.0 || inter.height() <= 0.0,
                "Toolbar items '{s_a}' ({r_a:?}) and '{s_b}' ({r_b:?}) must never overlap!"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unindented_nested_vs_flat_load_more_keybinds_pre_op_ad_filter_and_iced_jk_scroll() {
    use scry_plugin_x::core::card_spec::card_padding_for_depth;
    use scry_plugin_x::iced_view::XIcedViewMsg;
    use scry_plugin_x::ConversationDisplayMode;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::{Operation as _, Tree};
    use iced::advanced::{Layout, Widget as _, layout};

    // 1. Verify `card_padding_for_depth` never horizontally indents root cards at any depth
    for d in 0..=8 {
        let pad = card_padding_for_depth(d);
        assert_eq!(
            (pad.left, pad.right),
            (14.0, 14.0),
            "Root cards must never be horizontally indented at depth {d}"
        );
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let signing_html = Arc::new(format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    ));

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = Arc::clone(&signing_html);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32_768];
                let mut total = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut buf[total..]).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    total += n;
                    if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") || total == buf.len() {
                        break;
                    }
                }
                let raw = String::from_utf8_lossy(&buf[..total]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let full_path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let path_only = full_path.split('?').next().unwrap_or(full_path);

                let (status, ct, body): (u16, &str, Vec<u8>) = match path_only {
                    "/" | "/i/embed" => (200, "text/html", html.as_bytes().to_vec()),
                    "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    _ if path_only.ends_with("/TweetDetail") => {
                        if full_path.contains("cursor_bottom_200") {
                            let j = serde_json::json!({
                                "data": {
                                    "threaded_conversation_with_injections_v2": {
                                        "instructions": [{
                                            "type": "TimelineAddEntries",
                                            "entries": [{
                                                "entryId": "tweet-350",
                                                "content": {
                                                    "entryType": "TimelineTimelineItem",
                                                    "itemContent": {
                                                        "itemType": "TimelineTweet",
                                                        "tweet_results": {
                                                            "result": {
                                                                "__typename": "Tweet",
                                                                "rest_id": "350",
                                                                "core": {"user_results": {"result": {"rest_id": "u35", "legacy": {"name": "More Focal Reply", "screen_name": "more_focal"}}}},
                                                                "legacy": {
                                                                    "id_str": "350",
                                                                    "full_text": "Loaded via focal m keybind from bottom_cursor!",
                                                                    "created_at": "Sat Nov 28 05:20:00 +0000 2026",
                                                                    "in_reply_to_status_id_str": "200",
                                                                    "in_reply_to_screen_name": "focal_rust"
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }]
                                        }]
                                    }
                                }
                            });
                            (200, "application/json", j.to_string().into_bytes())
                        } else if full_path.contains("300") {
                            let j = serde_json::json!({
                                "data": {
                                    "threaded_conversation_with_injections_v2": {
                                        "instructions": [{
                                            "type": "TimelineAddEntries",
                                            "entries": [
                                                {
                                                    "entryId": "tweet-300",
                                                    "content": {
                                                        "entryType": "TimelineTimelineItem",
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "300",
                                                                    "core": {"user_results": {"result": {"rest_id": "u3", "legacy": {"name": "Bob Reply", "screen_name": "bob_reply"}}}},
                                                                    "legacy": {"id_str": "300", "full_text": "Direct reply 300", "created_at": "Sat Nov 28 05:05:00 +0000 2026", "reply_count": 2}
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "entryId": "conversationthread-450",
                                                    "content": {
                                                        "entryType": "TimelineTimelineModule",
                                                        "items": [{
                                                            "entryId": "conversationthread-450-tweet-450",
                                                            "item": {
                                                                "itemContent": {
                                                                    "itemType": "TimelineTweet",
                                                                    "tweet_results": {
                                                                        "result": {
                                                                            "__typename": "Tweet",
                                                                            "rest_id": "450",
                                                                            "core": {"user_results": {"result": {"rest_id": "u45", "legacy": {"name": "Selected Extra Subreply", "screen_name": "extra_sub"}}}},
                                                                            "legacy": {
                                                                                "id_str": "450",
                                                                                "full_text": "Loaded via M keybind for selected post 300!",
                                                                                "created_at": "Sat Nov 28 05:12:00 +0000 2026",
                                                                                "in_reply_to_status_id_str": "300",
                                                                                "in_reply_to_screen_name": "bob_reply"
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }]
                                                    }
                                                }
                                            ]
                                        }]
                                    }
                                }
                            });
                            (200, "application/json", j.to_string().into_bytes())
                        } else {
                            let tall = "Line 1\nLine 2\nLine 3\nLine 4\nLine 5\nLine 6";
                            let j = serde_json::json!({
                                "data": {
                                    "threaded_conversation_with_injections_v2": {
                                        "instructions": [{
                                            "type": "TimelineAddEntries",
                                            "entries": [
                                                {
                                                    "entryId": "tweet-100",
                                                    "content": {
                                                        "entryType": "TimelineTimelineItem",
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "100",
                                                                    "core": {"user_results": {"result": {"rest_id": "u1", "legacy": {"name": "Alice OP", "screen_name": "alice_op"}}}},
                                                                    "legacy": {"id_str": "100", "full_text": format!("Root OP 100\n{tall}"), "created_at": "Sat Nov 28 05:00:00 +0000 2026"}
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "entryId": "tweet-200",
                                                    "content": {
                                                        "entryType": "TimelineTimelineItem",
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "200",
                                                                    "core": {"user_results": {"result": {"rest_id": "u2", "legacy": {"name": "Focal Rust", "screen_name": "focal_rust"}}}},
                                                                    "legacy": {
                                                                        "id_str": "200",
                                                                        "full_text": format!("Focal post 200\n{tall}"),
                                                                        "created_at": "Sat Nov 28 05:02:00 +0000 2026",
                                                                        "in_reply_to_status_id_str": "100",
                                                                        "in_reply_to_screen_name": "alice_op",
                                                                        "reply_count": 5
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "entryId": "promoted-tweet-55",
                                                    "content": {
                                                        "entryType": "TimelineTimelineItem",
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "55",
                                                                    "core": {"user_results": {"result": {"rest_id": "uad", "legacy": {"name": "Promo Brand", "screen_name": "promo_ad"}}}},
                                                                    "legacy": {
                                                                        "id_str": "55",
                                                                        "full_text": "Platform ad written days before OP!",
                                                                        "created_at": "Fri Nov 27 01:00:00 +0000 2026"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "entryId": "conversationthread-300",
                                                    "content": {
                                                        "entryType": "TimelineTimelineModule",
                                                        "items": [
                                                            {
                                                                "entryId": "conversationthread-300-tweet-300",
                                                                "item": {
                                                                    "itemContent": {
                                                                        "itemType": "TimelineTweet",
                                                                        "tweet_results": {
                                                                            "result": {
                                                                                "__typename": "Tweet",
                                                                                "rest_id": "300",
                                                                                "core": {"user_results": {"result": {"rest_id": "u3", "legacy": {"name": "Bob Reply", "screen_name": "bob_reply"}}}},
                                                                                "legacy": {
                                                                                    "id_str": "300",
                                                                                    "full_text": format!("Direct reply 300\n{tall}"),
                                                                                    "created_at": "Sat Nov 28 05:05:00 +0000 2026",
                                                                                    "in_reply_to_status_id_str": "200",
                                                                                    "in_reply_to_screen_name": "focal_rust",
                                                                                    "reply_count": 2
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            },
                                                            {
                                                                "entryId": "conversationthread-300-tweet-400",
                                                                "item": {
                                                                    "itemContent": {
                                                                        "itemType": "TimelineTweet",
                                                                        "tweet_results": {
                                                                            "result": {
                                                                                "__typename": "Tweet",
                                                                                "rest_id": "400",
                                                                                "core": {"user_results": {"result": {"rest_id": "u4", "legacy": {"name": "Carol Subreply", "screen_name": "carol_sub"}}}},
                                                                                "legacy": {
                                                                                    "id_str": "400",
                                                                                    "full_text": "Auto-nested sub-reply 400",
                                                                                    "created_at": "Sat Nov 28 05:06:00 +0000 2026",
                                                                                    "in_reply_to_status_id_str": "300",
                                                                                    "in_reply_to_screen_name": "bob_reply"
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        ]
                                                    }
                                                },
                                                {
                                                    "entryId": "tweet-301",
                                                    "content": {
                                                        "entryType": "TimelineTimelineItem",
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "301",
                                                                    "core": {"user_results": {"result": {"rest_id": "u31", "legacy": {"name": "Dave Reply", "screen_name": "dave_reply"}}}},
                                                                    "legacy": {
                                                                        "id_str": "301",
                                                                        "full_text": format!("Direct reply 301\n{tall}"),
                                                                        "created_at": "Sat Nov 28 05:07:00 +0000 2026",
                                                                        "in_reply_to_status_id_str": "200",
                                                                        "in_reply_to_screen_name": "focal_rust"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "entryId": "cursor-bottom-200",
                                                    "content": {
                                                        "entryType": "TimelineTimelineItem",
                                                        "itemContent": {
                                                            "itemType": "TimelineTimelineCursor",
                                                            "cursorType": "Bottom",
                                                            "value": "cursor_bottom_200"
                                                        }
                                                    }
                                                }
                                            ]
                                        }]
                                    }
                                }
                            });
                            (200, "application/json", j.to_string().into_bytes())
                        }
                    }
                    _ => (404, "text/plain", b"not found".to_vec()),
                };
                let hdr = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(hdr.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    let origin = format!("http://{addr}");
    let sandbox = TestSandbox::new("x_nested_flat_loadmore_ads_scroll");
    let profile = scry_iced::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let router = scry_iced::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();
    if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_s; ct0=csrf_s; twid=u%3D999", false);
    }

    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged(
            "https://x.com/focal_rust/status/200".to_string(),
        ),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;
    let tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("tid");

    // 2. Verify Nested (`ThreadedTree`) vs Flat (`FlatChronological`):
    //    Default is FlatChronological; toggle to ThreadedTree (`v`) so sub-reply 400 (depth 2 under 300) is auto-nested inside 300!
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ToggleConversationMode(tid),
    );
    {
        let core = shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("core");
        let tab = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .expect("tab");
        assert_eq!(tab.display_mode(), ConversationDisplayMode::ThreadedTree);
        let root_ids: Vec<u64> = core
            .projected_items_for_tab(tab)
            .iter()
            .filter_map(|it| match it {
                XStreamItem::Post { post, .. } => Some(post.status_id),
                _ => None,
            })
            .collect();
        assert!(
            !root_ids.contains(&400) && root_ids.contains(&300),
            "In Nested mode, sub-reply 400 must be nested inside 300 rather than repeated at root: {root_ids:?}"
        );
        assert!(
            tab.is_nested_open(XNestedPath::root(300), 400),
            "Sub-reply 400 must be auto-expanded inside reply 300 in Nested mode"
        );
        assert!(
            root_ids.contains(&55),
            "Pre-OP ad 55 is present before enabling hide_posts_before_op"
        );
    }

    // 3. Toggle `B` (`toggle_hide_before_op`) -> hides pre-OP platform ad 55 while preserving ancestor OP 100 & replies!
    let press_key = |shell: &mut scry_iced::BrowserShell, ch: char, code: DomainKeyCode, shift: bool| {
        let mut input = KeyPressInput::char(ch.to_string(), code);
        if shift {
            input = input.with_shift();
        }
        shell.update(scry_iced::ShellMessage::KeyPressed {
            window_id: None,
            input,
            is_input_focused: false,
        })
    };

    let _ = press_key(&mut shell, 'B', DomainKeyCode::KeyB, true);
    {
        let core = shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("core");
        assert!(core.settings.hide_posts_before_op);
        let tab = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .expect("tab");
        let root_ids: Vec<u64> = core
            .projected_items_for_tab(tab)
            .iter()
            .filter_map(|it| match it {
                XStreamItem::Post { post, .. } => Some(post.status_id),
                _ => None,
            })
            .collect();
        assert!(
            !root_ids.contains(&55) && root_ids.contains(&100) && root_ids.contains(&200) && root_ids.contains(&300),
            "hide_posts_before_op must hide pre-OP ad 55 while preserving ancestor OP 100, focal 200, and reply 300: {root_ids:?}"
        );
    }

    // 4. Verify Iced `j` / `k` navigation emits real scroll Tasks & scrolls `VirtualStreamController` in a short viewport!
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("tiny-skia renderer");
    let win_size = iced::Size::new(820.0, 220.0);
    let limits = layout::Limits::new(iced::Size::ZERO, win_size);
    let vp = iced::Rectangle::with_size(win_size);
    let mut ui_tree = Tree::empty();
    {
        let mut elem = shell.view();
        ui_tree.diff(&mut elem);
        elem.layout(&mut ui_tree, &renderer, &limits);
    }

    // Press `j` -> MUST return a non-empty Iced scroll Task (`units() > 0`) and advance focus!
    let j_task_1 = press_key(&mut shell, 'j', DomainKeyCode::KeyJ, false);
    assert!(
        j_task_1.units() > 0,
        "Pressing `j` on Iced X thread MUST emit a non-empty scroll Task (on_core_event must forward scroll_intents!)"
    );
    let j_task_2 = press_key(&mut shell, 'j', DomainKeyCode::KeyJ, false);
    assert!(j_task_2.units() > 0);
    {
        let focused_idx = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.focused_idx)
            .expect("live x tab");
        assert_eq!(focused_idx, 3, "Pressing `j` twice must focus reply 301");
    }

    // Resolve real card bounds for focused item 301 from the laid-out Iced widget tree and verify scroll alignment delta
    {
        let mut elem = shell.view();
        ui_tree.diff(&mut elem);
        elem.layout(&mut ui_tree, &renderer, &limits);
        let sz = ui_tree.size;
        let card_id = iced::widget::Id::from(format!("x_card_{tid}_301"));
        let mut op = scry_iced::find_bounds(card_id);
        elem.operate(
            &mut ui_tree,
            Layout::new(sz),
            &vp,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        let placement = match op.finish() {
            iced::advanced::widget::operation::Outcome::Some(res) => res,
            _ => None,
        }
        .expect("Focused X card 301 must be locatable in Iced widget tree");
        drop(elem);

        let delta = scry_iced::scroll_ops::compute_placement_scroll_delta_with_inset(
            &placement,
            scry_iced::ScrollAlignmentMode::FocusStep { is_down: true },
            scry_iced::DEFAULT_SCROLL_INSET,
        )
        .expect("Off-bottom card 301 must produce a non-zero scroll delta");
        assert!(
            delta > 40.0,
            "Iced `j` navigation must compute downward scroll delta for card 301, got {delta}"
        );
        let _ = shell.update(scry_iced::ShellMessage::Plugin(
            scry_iced::RouterMessage::new(
                X_PLUGIN_ID,
                scry_iced::ViewEvent::<XMessage, XIcedViewMsg>::View(XIcedViewMsg::SyncViewport {
                    tab_id: tid,
                    scroll_y: delta,
                    viewport_width: placement.viewport_screen_bounds.width,
                    viewport_height: placement.viewport_screen_bounds.height,
                    content_height: 2000.0,
                }),
            ),
        ));
        let scrolled_y = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.scroll_y)
            .unwrap_or(0.0);
        assert!(
            scrolled_y > 40.0,
            "Iced `j` navigation must advance stream scroll_y downward, got {scrolled_y}"
        );
    }

    // 5. Press `m` (`load_more_focal`) -> expands `cursor_bottom_200` and appends reply 350!
    let _ = press_key(&mut shell, 'm', DomainKeyCode::KeyM, false);
    shell.settle_plugin_tasks_async().await;
    assert!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.thread())
            .is_some_and(|th| th.contains_status(350)),
        "Pressing `m` (`load_more_focal`) must expand bottom_cursor and append reply 350"
    );

    // 6. Focus reply 300 (`k`) and press `M` (`load_more_selected`) -> fetches reply 300's extra sub-reply 450 inline!
    let _ = press_key(&mut shell, 'k', DomainKeyCode::KeyK, false);
    let _ = press_key(&mut shell, 'M', DomainKeyCode::KeyM, true);
    shell.settle_plugin_tasks_async().await;
    {
        let tab = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .expect("tab");
        assert!(
            tab.inline_resolved_posts().contains_key(&450)
                && tab.is_nested_open(XNestedPath::root(300), 450),
            "Pressing `M` (`load_more_selected`) on reply 300 must fetch & expand sub-reply 450 inline"
        );
    }

    // 7. Toggle `v` -> Flat mode displays all posts (100, 200, 300, 400, 301, 350) flat in chronological order!
    let _ = press_key(&mut shell, 'v', DomainKeyCode::KeyV, false);
    {
        let core = shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("core");
        let tab = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .expect("tab");
        assert_eq!(tab.display_mode(), ConversationDisplayMode::FlatChronological);
        let flat_ids: Vec<u64> = core
            .projected_items_for_tab(tab)
            .iter()
            .filter_map(|it| match it {
                XStreamItem::Post { post, .. } => Some(post.status_id),
                _ => None,
            })
            .collect();
        assert_eq!(
            flat_ids,
            vec![100, 200, 300, 400, 301, 350],
            "Flat mode must include all non-ad posts unindented at root in chronological order"
        );
    }
}

#[test]
fn x_mentions_render_in_accent_quote_color_across_iced_and_egui_and_ignore_emails() {
    use scry_plugin_x::egui_view::{XBodyLinkTarget, build_x_body_layout_job};
    use scry_plugin_x::iced_view::{XRichBodyLink, build_x_highlighted_spans};
    use scry_plugin_x::{XTextToken, tokenize_x_text_spans};

    let sample = "Hey @rustlang and (@iced_rs), email dev@example.com or visit https://x.com/rustlang!";
    let tokens = tokenize_x_text_spans(sample);
    assert_eq!(
        tokens,
        vec![
            XTextToken::Text("Hey "),
            XTextToken::Mention {
                text: "@rustlang",
                handle: "rustlang",
            },
            XTextToken::Text(" and ("),
            XTextToken::Mention {
                text: "@iced_rs",
                handle: "iced_rs",
            },
            XTextToken::Text("), email dev@example.com or visit "),
            XTextToken::Url {
                text: "https://x.com/rustlang",
                url: "https://x.com/rustlang",
            },
            XTextToken::Text("!"),
        ]
    );

    // Verify XIcedView colors @mentions in palette.accent (!= palette.text_primary) and links Mention(handle)
    let iced_palette = scry_iced::AppPalette::default();
    assert_ne!(iced_palette.accent, iced_palette.text_primary);
    let iced_spans = build_x_highlighted_spans(sample, &iced_palette, true);
    let rustlang_span = iced_spans
        .iter()
        .find(|s| s.text.as_ref() == "@rustlang")
        .expect("@rustlang span in Iced");
    assert_eq!(
        rustlang_span.color,
        Some(iced_palette.accent),
        "Iced @mention span must use palette.accent color like chan quoted posts"
    );
    assert_eq!(
        rustlang_span.link,
        Some(XRichBodyLink::Mention("rustlang".to_string()))
    );
    let prose_span = iced_spans
        .iter()
        .find(|s| s.text.contains("dev@example.com"))
        .expect("email prose span in Iced");
    assert_eq!(
        prose_span.color,
        Some(iced_palette.text_primary),
        "Email addresses must remain normal text_primary, not @mention colored"
    );

    // Verify XEguiView LayoutJob colors @mentions in palette.accent (!= palette.text_primary)
    let egui_palette = scry_egui::AppPalette::default();
    assert_ne!(egui_palette.accent, egui_palette.text_primary);
    let (job, interactive) = build_x_body_layout_job(sample, 480.0, 13.5, &egui_palette);
    let mention_sections: Vec<_> = job
        .sections
        .iter()
        .filter(|sec| {
            let txt = &job.text[sec.byte_range.start.0..sec.byte_range.end.0];
            txt == "@rustlang" || txt == "@iced_rs"
        })
        .collect();
    assert_eq!(mention_sections.len(), 2);
    for sec in mention_sections {
        assert_eq!(
            sec.format.color, egui_palette.accent,
            "egui @mention section must use palette.accent color like chan quoted posts"
        );
    }
    let email_sec = job
        .sections
        .iter()
        .find(|sec| {
            job.text[sec.byte_range.start.0..sec.byte_range.end.0].contains("dev@example.com")
        })
        .expect("email section in egui LayoutJob");
    assert_eq!(email_sec.format.color, egui_palette.text_primary);
    assert!(
        interactive
            .iter()
            .any(|(_, t)| *t == XBodyLinkTarget::Mention("rustlang".to_string())),
        "egui span table must expose Mention(\"rustlang\") click target"
    );
}

#[tokio::test]
async fn x_jk_nested_post_navigation_brings_selected_nested_post_into_view_in_iced_and_egui() {
    use scry_plugin_x::iced_view::XIcedViewMsg;
    use iced::advanced::widget::{Operation as _, Tree};
    use iced::advanced::{Layout, Widget as _, layout, renderer, renderer::Headless};

    // Minimal deterministic thread fixture: root OP 100 -> focal 200 -> reply 300 with 10 nested sub-replies 401..=410
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let signing_html = Arc::new(format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    ));

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = Arc::clone(&signing_html);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32_768];
                let mut total = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut buf[total..]).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    total += n;
                    if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") || total == buf.len() {
                        break;
                    }
                }
                let raw = String::from_utf8_lossy(&buf[..total]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let full_path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let path_only = full_path.split('?').next().unwrap_or(full_path);

                let (status, ct, body): (u16, &str, Vec<u8>) = match path_only {
                    "/" | "/i/embed" => (200, "text/html", html.as_bytes().to_vec()),
                    "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    _ if path_only.ends_with("/TweetDetail") => {
                        let mut module_items = vec![serde_json::json!({
                            "entryId": "conversationthread-300-tweet-300",
                            "item": {
                                "itemContent": {
                                    "itemType": "TimelineTweet",
                                    "tweet_results": {
                                        "result": {
                                            "__typename": "Tweet",
                                            "rest_id": "300",
                                            "core": {"user_results": {"result": {"rest_id": "u3", "legacy": {"name": "Parent Reply", "screen_name": "parent_300"}}}},
                                            "legacy": {
                                                "id_str": "300",
                                                "full_text": "Parent reply 300 line 1\nParent reply 300 line 2\nParent reply 300 line 3",
                                                "created_at": "Sat Nov 28 05:05:00 +0000 2026",
                                                "in_reply_to_status_id_str": "200",
                                                "in_reply_to_screen_name": "focal_200"
                                            }
                                        }
                                    }
                                }
                            }
                        })];
                        for idx in 1..=7_u64 {
                            let sid = 400 + idx;
                            let parent_sid = if idx == 1 { 300 } else { 400 + idx - 1 };
                            module_items.push(serde_json::json!({
                                "entryId": format!("conversationthread-300-tweet-{sid}"),
                                "item": {
                                    "itemContent": {
                                        "itemType": "TimelineTweet",
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": sid.to_string(),
                                                "core": {"user_results": {"result": {"rest_id": format!("u{sid}"), "legacy": {"name": format!("Sub {sid}"), "screen_name": format!("sub_{sid}")}}}},
                                                "legacy": {
                                                    "id_str": sid.to_string(),
                                                    "full_text": format!("Nested reply {sid} line 1\nNested reply {sid} line 2\nNested reply {sid} line 3\nNested reply {sid} line 4"),
                                                    "created_at": format!("Sat Nov 28 05:{:02}:00 +0000 2026", 6 + idx),
                                                    "in_reply_to_status_id_str": parent_sid.to_string(),
                                                    "in_reply_to_screen_name": format!("sub_{parent_sid}")
                                                }
                                            }
                                        }
                                    }
                                }
                            }));
                        }
                        let j = serde_json::json!({
                            "data": {
                                "threaded_conversation_with_injections_v2": {
                                    "instructions": [{
                                        "type": "TimelineAddEntries",
                                        "entries": [
                                            {
                                                "entryId": "tweet-200",
                                                "content": {
                                                    "entryType": "TimelineTimelineItem",
                                                    "itemContent": {
                                                        "itemType": "TimelineTweet",
                                                        "tweet_results": {
                                                            "result": {
                                                                "__typename": "Tweet",
                                                                "rest_id": "200",
                                                                "core": {"user_results": {"result": {"rest_id": "u2", "legacy": {"name": "Focal 200", "screen_name": "focal_200"}}}},
                                                                "legacy": {"id_str": "200", "full_text": "Focal OP 200", "created_at": "Sat Nov 28 05:00:00 +0000 2026"}
                                                            }
                                                        }
                                                    }
                                                }
                                            },
                                            {
                                                "entryId": "conversationthread-300",
                                                "content": {
                                                    "entryType": "TimelineTimelineModule",
                                                    "items": module_items
                                                }
                                            }
                                        ]
                                    }]
                                }
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ => (404, "text/plain", b"not found".to_vec()),
                };
                let hdr = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(hdr.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    let origin = format!("http://{addr}");
    let egui_results: (f32, f32, f32);

    // =========================================================================
    // 1. Headless egui BrowserShell: press `j` to focus 300, then `J` x 8 -> must scroll down!
    // =========================================================================
    {
        let egui_sandbox = TestSandbox::new("x_egui_nested_jk_scroll");
        let egui_profile =
            scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
                .with_toolkit_id("egui");
        let egui_router = scry_egui::ViewRouter::new()
            .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
        let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
        if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
            core.cookie_store
                .import_from_raw_str("auth_token=tok_jk; ct0=csrf_jk; twid=u%3D999", false);
        }
        let ctx = egui::Context::default();
        let short_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(860.0, 240.0));
        egui_shell.submit_url("https://x.com/focal_200/status/200");
        let mut sim_time = 1.0_f64;
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            sim_time += 0.05;
            egui_shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(short_screen),
                    time: Some(sim_time),
                    ..Default::default()
                },
            );
        }
        let egui_tid = egui_shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("egui_tid");

        let mut send_egui_key = |egui_shell: &mut scry_egui::BrowserShell, key: egui::Key, shift: bool| {
            sim_time += 0.05;
            egui_shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(short_screen),
                    time: Some(sim_time),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers {
                            shift,
                            ..Default::default()
                        },
                    }],
                    ..Default::default()
                },
            );
            for _ in 0..4 {
                sim_time += 0.05;
                egui_shell.run_headless_frame(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(short_screen),
                        time: Some(sim_time),
                        ..Default::default()
                    },
                );
            }
        };

        // Focus reply 300 (`j`) in Nested (ThreadedTree) mode
        send_egui_key(&mut egui_shell, egui::Key::V, false);
        send_egui_key(&mut egui_shell, egui::Key::J, false);
        let y_at_root_300 = egui_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(egui_tid))
            .map(|s| s.stream.scroll_y)
            .unwrap_or(0.0);

        // Press `J` (`Shift+J`) 7 times to reach deepest chained nested sub-reply `[300, 401, 402, 403, 404, 405, 406, 407]`
        for _ in 0..7 {
            send_egui_key(&mut egui_shell, egui::Key::J, true);
        }
        let expected_deep_path =
            XNestedPath::from_slice(&[300, 401, 402, 403, 404, 405, 406, 407]).expect("deep path");
        let (focused_sub_407, y_at_nested_407) = egui_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(egui_tid))
            .map(|s| (s.stream.sub_focus, s.stream.scroll_y))
            .expect("tab state at 407");
        assert_eq!(
            focused_sub_407,
            Some(XSubKey::NestedPost {
                path: expected_deep_path,
                media_tile: None,
            }),
            "egui `J` x 7 must select deepest chained nested reply [300..407]"
        );

        // Press `J` once more at end of DFS -> wraps back to root 300 (`None`) and scrolls back up to 300's body!
        send_egui_key(&mut egui_shell, egui::Key::J, true);
        let (focused_wrap_root, y_wrap_root_300) = egui_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(egui_tid))
            .map(|s| (s.stream.sub_focus, s.stream.scroll_y))
            .expect("tab state after J wrap to root");
        assert_eq!(
            focused_wrap_root, None,
            "egui `J` past last nested reply must wrap back to root post (`sub_focus == None`) like ChanPlugin"
        );
        assert!(
            y_wrap_root_300 + 400.0 < y_at_nested_407,
            "egui `J` wrap-around to root 300 must scroll back up to 300's body: y_at_nested_407={y_at_nested_407}, y_wrap_root_300={y_wrap_root_300}"
        );

        // Press `K` (`Shift+K`) from root 300 -> wraps to last nested `[300..407]` and scrolls down,
        // then `K` x 6 back up to `[300, 401]` -> scrolls back up so 401's body is visible!
        send_egui_key(&mut egui_shell, egui::Key::K, true);
        for _ in 0..6 {
            send_egui_key(&mut egui_shell, egui::Key::K, true);
        }
        let y_back_at_401 = egui_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(egui_tid))
            .map(|s| s.stream.scroll_y)
            .unwrap_or(0.0);
        egui_results = (y_at_root_300, y_at_nested_407, y_back_at_401);
    }

    // =========================================================================
    // 2. Headless Iced BrowserShell: press `j` to focus 300, then `J` x 8 -> must locate nested card & scroll!
    // =========================================================================
    {
        let iced_sandbox = TestSandbox::new("x_iced_nested_jk_scroll");
        let iced_profile =
            scry_iced::ShellProfile::sandboxed("scry", "scry", false, iced_sandbox.path());
        let iced_router = scry_iced::ViewRouter::new()
            .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
        let (mut shell, _) = scry_iced::BrowserShell::new(iced_profile, iced_router);
        shell.enable_headless_task_capture();
        if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
            core.cookie_store
                .import_from_raw_str("auth_token=tok_ijk; ct0=csrf_ijk; twid=u%3D999", false);
        }
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged(
                "https://x.com/focal_200/status/200".to_string(),
            ),
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        shell.settle_plugin_tasks_async().await;
        let tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("iced tid");

        let renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia renderer");
        let win_size = iced::Size::new(860.0, 240.0);
        let limits = layout::Limits::new(iced::Size::ZERO, win_size);
        let vp = iced::Rectangle::with_size(win_size);
        let mut ui_tree = Tree::empty();
        {
            let mut elem = shell.view();
            ui_tree.diff(&mut elem);
            elem.layout(&mut ui_tree, &renderer, &limits);
        }

        let press_key = |shell: &mut scry_iced::BrowserShell, ch: char, code: DomainKeyCode, shift: bool| {
            let mut input = KeyPressInput::char(ch.to_string(), code);
            if shift {
                input = input.with_shift();
            }
            shell.update(scry_iced::ShellMessage::KeyPressed {
                window_id: None,
                input,
                is_input_focused: false,
            })
        };

        // Focus reply 300 (`j`)
        let _ = press_key(&mut shell, 'j', DomainKeyCode::KeyJ, false);

        // Helper that resolves the currently focused nested/root body widget ID in Iced and
        // applies the resulting alignment delta to `tab.stream.scroll_y`.
        let resolve_focused_body_in_iced =
            |shell: &mut scry_iced::BrowserShell, ui_tree: &mut Tree, is_down: bool| -> Option<f32> {
                let sub_focus = shell
                    .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
                    .and_then(|t| t.get(tid))
                    .and_then(|s| s.stream.sub_focus);
                let target_id = match sub_focus {
                    Some(XSubKey::NestedPost { path, .. }) if path.len >= 2 => {
                        let mut s = format!("x_nested_body_{tid}");
                        for &pid in path.as_slice() {
                            s.push('_');
                            s.push_str(&pid.to_string());
                        }
                        iced::widget::Id::from(s)
                    }
                    _ => iced::widget::Id::from(format!("x_card_body_{tid}_300")),
                };

                let mut elem = shell.view();
                ui_tree.diff(&mut elem);
                elem.layout(ui_tree, &renderer, &limits);
                let sz = ui_tree.size;
                let mut op = scry_iced::find_bounds(target_id);
                elem.operate(
                    ui_tree,
                    Layout::new(sz),
                    &vp,
                    &renderer,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                let placement = match op.finish() {
                    iced::advanced::widget::operation::Outcome::Some(res) => res,
                    _ => None,
                };
                drop(elem);

                // Account for scrollable's current scroll_y offset on card_screen_bounds in headless layout
                let cur_scroll_y = shell
                    .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
                    .and_then(|t| t.get(tid))
                    .map(|s| s.stream.scroll_y)
                    .unwrap_or(0.0);
                if let Some(mut pl) = placement {
                    pl.card_screen_bounds.y -= cur_scroll_y;
                    let delta = scry_iced::scroll_ops::compute_placement_scroll_delta_with_inset(
                        &pl,
                        scry_iced::ScrollAlignmentMode::FocusStep { is_down },
                        scry_iced::DEFAULT_SCROLL_INSET,
                    )
                    .unwrap_or(0.0);
                    let _ = shell.update(scry_iced::ShellMessage::Plugin(
                        scry_iced::RouterMessage::new(
                            X_PLUGIN_ID,
                            scry_iced::ViewEvent::<XMessage, XIcedViewMsg>::View(
                                XIcedViewMsg::SyncViewport {
                                    tab_id: tid,
                                    scroll_y: (cur_scroll_y + delta).max(0.0),
                                    viewport_width: pl.viewport_screen_bounds.width,
                                    viewport_height: pl.viewport_screen_bounds.height,
                                    content_height: 3000.0,
                                },
                            ),
                        ),
                    ));
                }
                shell
                    .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
                    .and_then(|t| t.get(tid))
                    .map(|s| s.stream.scroll_y)
            };

        // Switch to Nested (ThreadedTree) mode (`v`) and step `J` x 7 down the chained thread `[300 -> 401 -> ... -> 407]`
        let _ = press_key(&mut shell, 'v', DomainKeyCode::KeyV, false);
        let mut iced_y_at_407 = 0.0;
        for _ in 0..7 {
            let t = press_key(&mut shell, 'J', DomainKeyCode::KeyJ, true);
            assert!(t.units() > 0);
            iced_y_at_407 =
                resolve_focused_body_in_iced(&mut shell, &mut ui_tree, true).unwrap_or(0.0);
        }
        // Now step `K` x 6 back UP the chained thread `[407 -> ... -> 401]`!
        let mut iced_y_back_at_401 = iced_y_at_407;
        for _ in 0..6 {
            let t = press_key(&mut shell, 'K', DomainKeyCode::KeyK, true);
            assert!(t.units() > 0);
            iced_y_back_at_401 = resolve_focused_body_in_iced(&mut shell, &mut ui_tree, false)
                .unwrap_or(iced_y_back_at_401);
        }
        // And `K` once more at `[300, 401]` -> returns to root 300 (`None`) and scrolls up to 300's body!
        let t_root = press_key(&mut shell, 'K', DomainKeyCode::KeyK, true);
        assert!(t_root.units() > 0);
        let iced_y_at_root_300 = resolve_focused_body_in_iced(&mut shell, &mut ui_tree, false)
            .unwrap_or(iced_y_back_at_401);
        assert!(
            iced_y_at_407 > 250.0,
            "Iced `J` nested post navigation MUST scroll stream downward to [300..407], got {iced_y_at_407}"
        );
        assert!(
            iced_y_back_at_401 + 150.0 < iced_y_at_407,
            "Iced `K` nested post navigation on chained replies MUST scroll stream back upward to [300, 401]'s body instead of staying stuck at outer card_bottom! iced_y_at_407={iced_y_at_407}, iced_y_back_at_401={iced_y_back_at_401}"
        );
        assert!(
            iced_y_at_root_300 < iced_y_back_at_401,
            "Iced `K` returning from [300, 401] to root 300 must scroll up to 300's own body: iced_y_back_at_401={iced_y_back_at_401}, iced_y_at_root_300={iced_y_at_root_300}"
        );
    }

    let (y_at_root_300, y_at_nested_408, y_back_at_401) = egui_results;
    assert!(
        y_at_nested_408 > y_at_root_300 + 250.0,
        "egui `J` nested post navigation MUST scroll viewport down to bring [300, 408] into view: y_at_root_300={y_at_root_300}, y_at_nested_408={y_at_nested_408}"
    );
    assert!(
        y_back_at_401 + 150.0 < y_at_nested_408,
        "egui `K` nested post navigation MUST scroll viewport back up to bring [300, 401] into view: y_at_nested_408={y_at_nested_408}, y_back_at_401={y_back_at_401}"
    );
}

#[tokio::test]
async fn dual_frontend_nested_x_card_attachment_cycling_expand_zoom_alt_e_and_scroll_alignment() {
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::{Operation as _, Tree};
    use iced::advanced::{Layout, Widget as _};
    use scry_core::MediaExpansionMode;
    use scry_plugin_x::XIcedViewMsg;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let signing_html = Arc::new(format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    ));
    let ondemand_js = Arc::new(
        r#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#
            .to_string(),
    );
    let png_bytes = Arc::new({
        let img = image::RgbaImage::from_pixel(120, 100, image::Rgba([60, 140, 220, 255]));
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png)
            .expect("encode png");
        buf.into_inner()
    });

    tokio::spawn(async move {
        let base = format!("http://{addr}");
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = Arc::clone(&signing_html);
            let js = Arc::clone(&ondemand_js);
            let png = Arc::clone(&png_bytes);
            let b_url = base.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 16384];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let raw_path = first_line.split_whitespace().nth(1).unwrap_or("/");
                let path = raw_path.split('?').next().unwrap_or("/");

                let make_media = |prefix: &str, count: usize| {
                    (0..count)
                        .map(|i| {
                            serde_json::json!({
                                "id_str": format!("{prefix}_{i}"),
                                "type": "photo",
                                "media_url_https": format!("{b_url}/media/{prefix}_{i}.png"),
                                "original_info": { "width": 800, "height": 700 }
                            })
                        })
                        .collect::<Vec<_>>()
                };

                let (status, ct, body): (u16, &str, Vec<u8>) = match path {
                    "/" | "/i/embed" => (200, "text/html", html.as_bytes().to_vec()),
                    p if p.contains("ondemand.s.") => (200, "application/javascript", js.as_bytes().to_vec()),
                    p if p.starts_with("/media/") => (200, "image/png", (*png).clone()),
                    p if p.ends_with("/TweetDetail") => {
                        let m200 = make_media("m200", 3);
                        let m401 = make_media("m401", 3);
                        let j = serde_json::json!({
                            "data": {
                                "threaded_conversation_with_injections_v2": {
                                    "instructions": [{
                                        "type": "TimelineAddEntries",
                                        "entries": [
                                            {
                                                "entryId": "tweet-200",
                                                "content": {
                                                    "entryType": "TimelineTimelineItem",
                                                    "itemContent": {
                                                        "itemType": "TimelineTweet",
                                                        "tweet_results": {
                                                            "result": {
                                                                "__typename": "Tweet",
                                                                "rest_id": "200",
                                                                "core": {"user_results": {"result": {"rest_id": "u2", "legacy": {"name": "Focal 200", "screen_name": "focal_200"}}}},
                                                                "legacy": {
                                                                    "id_str": "200",
                                                                    "full_text": "Root OP 200 with 3 images\nLine 2\nLine 3\nLine 4",
                                                                    "created_at": "Sat Nov 28 05:00:00 +0000 2026",
                                                                    "extended_entities": { "media": m200 }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            },
                                            {
                                                "entryId": "conversationthread-300",
                                                "content": {
                                                    "entryType": "TimelineTimelineModule",
                                                    "items": [
                                                        {
                                                            "entryId": "conversationthread-300-tweet-300",
                                                            "item": {
                                                                "itemContent": {
                                                                    "itemType": "TimelineTweet",
                                                                    "tweet_results": {
                                                                        "result": {
                                                                            "__typename": "Tweet",
                                                                            "rest_id": "300",
                                                                            "core": {"user_results": {"result": {"rest_id": "u3", "legacy": {"name": "Reply 300", "screen_name": "reply_300"}}}},
                                                                            "legacy": {
                                                                                "id_str": "300",
                                                                                "full_text": "Reply 300 parent of 401\nLine 2\nLine 3",
                                                                                "created_at": "Sat Nov 28 05:05:00 +0000 2026",
                                                                                "in_reply_to_status_id_str": "200",
                                                                                "in_reply_to_screen_name": "focal_200"
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        },
                                                        {
                                                            "entryId": "conversationthread-300-tweet-401",
                                                            "item": {
                                                                "itemContent": {
                                                                    "itemType": "TimelineTweet",
                                                                    "tweet_results": {
                                                                        "result": {
                                                                            "__typename": "Tweet",
                                                                            "rest_id": "401",
                                                                            "core": {"user_results": {"result": {"rest_id": "u4", "legacy": {"name": "Nested 401", "screen_name": "nested_401"}}}},
                                                                            "legacy": {
                                                                                "id_str": "401",
                                                                                "full_text": "Nested 401 with 3 media tiles",
                                                                                "created_at": "Sat Nov 28 05:06:00 +0000 2026",
                                                                                "in_reply_to_status_id_str": "300",
                                                                                "in_reply_to_screen_name": "reply_300",
                                                                                "extended_entities": { "media": m401 }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    ]
                                                }
                                            }
                                        ]
                                    }]
                                }
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ => (404, "text/plain", b"not found".to_vec()),
                };
                let hdr = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(hdr.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    let origin = format!("http://{addr}");

    // =========================================================================
    // 1. Headless egui BrowserShell: `{`/`}`, persistence across `K`/`J`, `e`, `z`, `Alt+e`
    // =========================================================================
    {
        let egui_sandbox = TestSandbox::new("x_egui_nested_att_cycle");
        let egui_profile =
            scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
                .with_toolkit_id("egui");
        let egui_router = scry_egui::ViewRouter::new()
            .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
        let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
        if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
            core.cookie_store
                .import_from_raw_str("auth_token=tok_att; ct0=csrf_att; twid=u%3D999", false);
        }
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(860.0, 320.0));
        egui_shell.submit_url("https://x.com/focal_200/status/200");
        let mut sim_time = 1.0_f64;
        for _ in 0..25 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            sim_time += 0.05;
            egui_shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(sim_time),
                    ..Default::default()
                },
            );
        }
        let tid = egui_shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("egui tid");

        let sim_time_cell = std::cell::Cell::new(sim_time);
        let send_egui = |egui_shell: &mut scry_egui::BrowserShell, key: egui::Key, mods: egui::Modifiers| {
            let t0 = sim_time_cell.get() + 0.05;
            sim_time_cell.set(t0);
            egui_shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(t0),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers: mods,
                    }],
                    ..Default::default()
                },
            );
            for _ in 0..4 {
                let tn = sim_time_cell.get() + 0.05;
                sim_time_cell.set(tn);
                egui_shell.run_headless_frame(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(tn),
                        ..Default::default()
                    },
                );
            }
        };

        // Switch to Nested (ThreadedTree) mode (`v`), focus reply 300 (`j`), then step `J` into auto-nested `[300, 401]`
        send_egui(&mut egui_shell, egui::Key::V, egui::Modifiers::NONE);
        send_egui(&mut egui_shell, egui::Key::J, egui::Modifiers::NONE);
        send_egui(
            &mut egui_shell,
            egui::Key::J,
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );

        let path_300_401 = XNestedPath::from_slice(&[300, 401]).expect("path");
        assert_eq!(
            egui_shell
                .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
                .and_then(|t| t.get(tid))
                .map(|s| s.stream.active_attachment_at_path(&[300, 401], 3)),
            Some(0)
        );

        // Press `}` (`Shift+]`) -> active attachment at `[300, 401]` becomes `1`
        send_egui(
            &mut egui_shell,
            egui::Key::CloseBracket,
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        assert_eq!(
            egui_shell
                .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
                .and_then(|t| t.get(tid))
                .map(|s| s.stream.active_attachment_at_path(&[300, 401], 3)),
            Some(1),
            "Pressing `}}` inside nested XCard [300, 401] must advance VirtualStream::active_attachments to 1"
        );

        // Step `K` out to root 300 and `J` back into `[300, 401]`, then press `e` -> MUST expand tile 1 (remembered at path!), NOT tile 0!
        send_egui(
            &mut egui_shell,
            egui::Key::K,
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        send_egui(
            &mut egui_shell,
            egui::Key::J,
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        send_egui(&mut egui_shell, egui::Key::E, egui::Modifiers::NONE);
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let tn = sim_time_cell.get() + 0.05;
            sim_time_cell.set(tn);
            egui_shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(tn),
                    ..Default::default()
                },
            );
        }
        {
            let tab = egui_shell
                .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
                .and_then(|t| t.get(tid))
                .expect("tab");
            assert_eq!(
                tab.stream.media_expansion_mode(
                    300,
                    Some(&XSubKey::NestedPost {
                        path: path_300_401,
                        media_tile: Some(1),
                    }),
                ),
                MediaExpansionMode::Fit,
                "`e` after returning to nested [300, 401] must expand remembered active tile 1"
            );
            assert_eq!(
                tab.stream.media_expansion_mode(
                    300,
                    Some(&XSubKey::NestedPost {
                        path: path_300_401,
                        media_tile: Some(0),
                    }),
                ),
                MediaExpansionMode::Thumbnail
            );
        }

        // Press `}` while tile 1 is expanded -> cycles to tile 2 (Fit), collapses tile 1, and scrolls tile 2 into view!
        send_egui(
            &mut egui_shell,
            egui::Key::CloseBracket,
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let tn = sim_time_cell.get() + 0.05;
            sim_time_cell.set(tn);
            egui_shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(tn),
                    ..Default::default()
                },
            );
        }
        // Press `{` (`Shift+[`) -> cycles back to tile 1, then `z` -> FullResolution (`1:1`), then `Alt+e` -> expands all 3 tiles!
        send_egui(
            &mut egui_shell,
            egui::Key::OpenBracket,
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        send_egui(&mut egui_shell, egui::Key::Z, egui::Modifiers::NONE);
        {
            let tab = egui_shell
                .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
                .and_then(|t| t.get(tid))
                .expect("tab");
            assert_eq!(
                tab.stream.media_expansion_mode(
                    300,
                    Some(&XSubKey::NestedPost {
                        path: path_300_401,
                        media_tile: Some(1),
                    }),
                ),
                MediaExpansionMode::FullResolution,
                "`z` must toggle FullResolution (`1:1`) on active nested tile 1"
            );
        }
        send_egui(
            &mut egui_shell,
            egui::Key::E,
            egui::Modifiers {
                alt: true,
                ..Default::default()
            },
        );
        {
            let tab = egui_shell
                .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
                .and_then(|t| t.get(tid))
                .expect("tab");
            for ti in 0..3u8 {
                assert!(
                    tab.stream
                        .media_expansion_mode(
                            300,
                            Some(&XSubKey::NestedPost {
                                path: path_300_401,
                                media_tile: Some(ti),
                            }),
                        )
                        .is_expanded(),
                    "`Alt+e` on nested [300, 401] must expand tile {ti}"
                );
            }
        }
    }

    // =========================================================================
    // 2. Headless Iced BrowserShell: `{`/`}` emits non-empty scroll Task & unique nested tile IDs
    // =========================================================================
    {
        let iced_sandbox = TestSandbox::new("x_iced_nested_att_cycle");
        let iced_profile =
            scry_iced::ShellProfile::sandboxed("scry", "scry", false, iced_sandbox.path())
                .with_toolkit_id("iced");
        let iced_router = scry_iced::ViewRouter::new().with_plugin(scry_iced::ViewPlugin::new(
            XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)),
            scry_plugin_x::XIcedView::new(),
        ));
        let (mut shell, _) = scry_iced::BrowserShell::new(iced_profile, iced_router);
        shell.enable_headless_task_capture();
        if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
            core.cookie_store
                .import_from_raw_str("auth_token=tok_att; ct0=csrf_att; twid=u%3D999", false);
        }
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged(
                "https://x.com/focal_200/status/200".to_string(),
            ),
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        shell.settle_plugin_tasks_async().await;
        let tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("iced tid");

        let press_input = |shell: &mut scry_iced::BrowserShell, input: KeyPressInput| {
            shell.update(scry_iced::ShellMessage::KeyPressed {
                window_id: None,
                input,
                is_input_focused: false,
            })
        };

        // Switch to Nested (ThreadedTree) mode (`v`), focus reply 300 (`j`); `[300, 401]` is auto-open, so first `c` collapses `[300]` and
        // second `c` expands all direct targets (`[300, 200]` AND `[300, 401]`)!
        // Note: post `200` is now rendered BOTH at root AND nested at `[300, 200]`!
        let _ = press_input(&mut shell, KeyPressInput::char("v", DomainKeyCode::KeyV));
        let _ = press_input(&mut shell, KeyPressInput::char("j", DomainKeyCode::KeyJ));
        let _ = press_input(&mut shell, KeyPressInput::char("c", DomainKeyCode::KeyC));
        let _ = press_input(&mut shell, KeyPressInput::char("c", DomainKeyCode::KeyC));
        let _ = press_input(
            &mut shell,
            KeyPressInput::char("J", DomainKeyCode::KeyJ).with_shift(),
        );
        // Step `J` into `[300, 200]` (first child is `in_reply_to` 200!) and press `}` while tiles
        // are still collapsed -> must NOT jump the viewport until a tile is expanded!
        let next_att_task = press_input(
            &mut shell,
            KeyPressInput::char("}", DomainKeyCode::BracketRight).with_shift(),
        );
        assert_eq!(
            next_att_task.units(),
            0,
            "Iced `}}` on collapsed thumbnails inside nested XCard [300, 200] must not emit an unwanted viewport scroll Task"
        );
        let expand_task = press_input(&mut shell, KeyPressInput::char("e", DomainKeyCode::KeyE));
        assert!(expand_task.units() > 0);
        shell.settle_plugin_tasks_async().await;

        // Lay out Iced widget tree and verify nested `[300, 200]` tile 1 has its own distinct Y below root `200`'s tile 1!
        let renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia");
        let win_size = iced::Size::new(900.0, 2000.0);
        let limits = layout::Limits::new(iced::Size::ZERO, win_size);
        let vp = iced::Rectangle::with_size(win_size);
        let mut ui_tree = Tree::empty();
        let mut elem = shell.view();
        ui_tree.diff(&mut elem);
        elem.layout(&mut ui_tree, &renderer, &limits);
        let sz = ui_tree.size;

        let root_tile_id = scry_iced::stream_media_tile_id(200, 1);
        let nested_tile_id = scry_plugin_x::x_nested_media_tile_id(tid, &[300, 200], 1);
        let mut op_root = scry_iced::find_bounds(root_tile_id);
        elem.operate(
            &mut ui_tree,
            Layout::new(sz),
            &vp,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op_root),
        );
        let mut op_nested = scry_iced::find_bounds(nested_tile_id);
        elem.operate(
            &mut ui_tree,
            Layout::new(sz),
            &vp,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op_nested),
        );
        let root_pl = match op_root.finish() {
            iced::advanced::widget::operation::Outcome::Some(r) => r,
            _ => None,
        }
        .expect("root 200 tile 1 placement");
        let nested_pl = match op_nested.finish() {
            iced::advanced::widget::operation::Outcome::Some(r) => r,
            _ => None,
        }
        .expect("nested [300, 200] tile 1 placement");
        assert!(
            nested_pl.card_screen_bounds.y > root_pl.card_screen_bounds.y + 150.0,
            "Nested [300, 200] media tile 1 must have a unique Iced widget ID below root 200 (root_y={}, nested_y={})",
            root_pl.card_screen_bounds.y,
            nested_pl.card_screen_bounds.y
        );
        let _ = XIcedViewMsg::FocusItem {
            tab_id: tid,
            index: 0,
        };
    }
}

