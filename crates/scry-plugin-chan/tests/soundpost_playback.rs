//! End-to-end Soundpost (`[sound=...]`) verification: audio magic-byte sniffing, cookie-less
//! loopback download, size-cap enforcement, redirect allowlist guards, `mpv --audio-file`
//! invocation for images & videos, non-`mpv` error handling, and ephemeral `0600` purge.

use scry_core::TestSandbox;
use scry_plugin_chan::model::repository::ScopedChanRepo;
use scry_runtime::{
    ExternalMediaPlayer, purge_ephemeral_player_files, stage_ephemeral_media_file,
    verify_audio_payload,
};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn valid_id3_mp3_bytes() -> Vec<u8> {
    let mut v = b"ID3\x03\x00\x00\x00\x00\x00\x00".to_vec();
    v.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00, 0x00, 0x00, 0x00, 0x00]);
    v
}

fn spawn_loopback_audio_server(
    handler: impl Fn(&str) -> (u16, Vec<(String, String)>, Vec<u8>) + Send + Sync + 'static,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local_addr");
    let seen_requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_clone = Arc::clone(&seen_requests);
    let handler = Arc::new(handler);

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req_text = String::from_utf8_lossy(&buf[..n]).to_string();
            if let Ok(mut g) = seen_clone.lock() {
                g.push(req_text.clone());
            }
            let path = req_text
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (status, headers, body) = handler(path);
            let reason = match status {
                200 => "OK",
                302 => "Found",
                404 => "Not Found",
                _ => "Error",
            };
            let mut resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                body.len()
            );
            for (k, v) in headers {
                resp.push_str(&format!("{k}: {v}\r\n"));
            }
            resp.push_str("\r\n");
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });

    (format!("127.0.0.1:{}", addr.port()), seen_requests)
}

#[test]
fn verify_audio_payload_accepts_real_audio_magic_and_rejects_html_and_garbage() {
    assert_eq!(verify_audio_payload(&valid_id3_mp3_bytes()), Ok("mp3"));
    assert_eq!(verify_audio_payload(&[0xFF, 0xFB, 0x90, 0x64]), Ok("mp3"));
    assert_eq!(verify_audio_payload(b"OggS\x00\x02\x00\x00"), Ok("ogg"));
    assert_eq!(verify_audio_payload(b"fLaC\x00\x00\x00\x22"), Ok("flac"));
    assert_eq!(
        verify_audio_payload(b"RIFF\x24\x00\x00\x00WAVEfmt "),
        Ok("wav")
    );
    assert_eq!(
        verify_audio_payload(b"\x00\x00\x00\x18ftypM4A \x00\x00\x00\x00"),
        Ok("m4a")
    );
    assert_eq!(
        verify_audio_payload(&[0x1A, 0x45, 0xDF, 0xA3, 0x01]),
        Ok("webm")
    );

    assert!(verify_audio_payload(b"").is_err());
    assert!(verify_audio_payload(b"<!DOCTYPE html><html>403</html>").is_err());
    assert!(verify_audio_payload(b"\x7fELF\x02\x01\x01\x00").is_err());
    assert!(verify_audio_payload(b"plain text not audio").is_err());
}

#[tokio::test]
async fn soundpost_loopback_fetch_enforces_size_cap_magic_bytes_redirects_and_cookie_isolation() {
    let mp3 = valid_id3_mp3_bytes();
    let mp3_for_srv = mp3.clone();
    let (authority, seen) = spawn_loopback_audio_server(move |path| match path {
        "/ok.mp3" => (200, vec![], mp3_for_srv.clone()),
        "/huge.mp3" => (200, vec![], vec![b'I'; 4096]),
        "/html.mp3" => (200, vec![], b"<html>blocked</html>".to_vec()),
        "/hop1.mp3" => (
            302,
            vec![("Location".to_string(), "/hop2.mp3".to_string())],
            vec![],
        ),
        "/hop2.mp3" => (
            302,
            vec![("Location".to_string(), "/ok.mp3".to_string())],
            vec![],
        ),
        "/loop.mp3" => (
            302,
            vec![("Location".to_string(), "/loop.mp3".to_string())],
            vec![],
        ),
        "/evil_redir.mp3" => (
            302,
            vec![(
                "Location".to_string(),
                "https://evil.untrusted.example/track.mp3".to_string(),
            )],
            vec![],
        ),
        _ => (404, vec![], b"not found".to_vec()),
    });

    let trusted = vec![authority.clone()];

    // 1. Valid MP3 downloads cleanly without Cookie header
    let (bytes, ext) = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/ok.mp3"),
        &trusted,
        1024 * 1024,
        true,
    )
    .await
    .expect("valid loopback mp3");
    assert_eq!(ext, "mp3");
    assert_eq!(bytes, mp3);
    {
        let reqs = seen.lock().expect("lock seen");
        assert!(
            reqs.iter()
                .all(|r| !r.to_ascii_lowercase().contains("\ncookie:")),
            "Soundpost fetcher must NEVER send Cookie headers"
        );
    }

    // 2. Oversized payload rejected before/during streaming
    let huge_err = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/huge.mp3"),
        &trusted,
        1024,
        true,
    )
    .await
    .expect_err("oversized payload must be rejected");
    assert!(huge_err.contains("safety limit"), "got: {huge_err}");

    // 3. HTML masquerading as MP3 rejected
    let html_err = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/html.mp3"),
        &trusted,
        1024 * 1024,
        true,
    )
    .await
    .expect_err("HTML payload must be rejected");
    assert!(html_err.contains("HTML"), "got: {html_err}");

    // 4. Valid 2-hop redirect on allowlisted host succeeds
    let (redir_bytes, redir_ext) = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/hop1.mp3"),
        &trusted,
        1024 * 1024,
        true,
    )
    .await
    .expect("2-hop allowlisted redirect should succeed");
    assert_eq!(redir_ext, "mp3");
    assert_eq!(redir_bytes, mp3);

    // 5. Redirect loop exceeding 3 hops rejected
    let loop_err = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/loop.mp3"),
        &trusted,
        1024 * 1024,
        true,
    )
    .await
    .expect_err("redirect loop must be rejected");
    assert!(loop_err.contains("redirects"), "got: {loop_err}");

    // 6. Redirect to untrusted host blocked
    let evil_err = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/evil_redir.mp3"),
        &trusted,
        1024 * 1024,
        true,
    )
    .await
    .expect_err("redirect to untrusted host must be blocked");
    assert!(
        evil_err.contains("evil.untrusted.example"),
        "got: {evil_err}"
    );
}

#[cfg(unix)]
#[test]
fn external_media_player_play_with_audio_passes_mpv_flags_and_rejects_non_mpv_and_purges() {
    use std::os::unix::fs::PermissionsExt;

    let sandbox = TestSandbox::new("soundpost_mpv_player");
    let log_path = sandbox.join("mock_mpv_args.txt");
    let mock_script = sandbox.join("mock_mpv.sh");
    std::fs::write(
        &mock_script,
        format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\n", log_path.display()),
    )
    .expect("write mock mpv");
    std::fs::set_permissions(&mock_script, std::fs::Permissions::from_mode(0o700))
        .expect("chmod 0700");

    let player = ExternalMediaPlayer::with_command(mock_script.to_string_lossy().to_string());
    let staged_audio: PathBuf =
        stage_ephemeral_media_file(&valid_id3_mp3_bytes(), Some("mp3"), true)
            .expect("stage audio");
    assert!(staged_audio.exists());
    let mode = std::fs::metadata(&staged_audio)
        .expect("stat staged audio")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "staged companion audio must be 0600");

    let img_path = sandbox.join("547685883.jpg");
    std::fs::write(&img_path, b"\xFF\xD8\xFF\xE0").expect("write dummy jpg");
    player
        .play_with_audio(
            &img_path.to_string_lossy(),
            &staged_audio.to_string_lossy(),
            true,
            true,
        )
        .expect("image soundpost launch");
    let img_args = std::fs::read_to_string(&log_path).expect("read image args");
    assert!(img_args.contains(&format!("--audio-file={}", staged_audio.display())));
    assert!(img_args.contains("--loop-file=inf"));
    assert!(img_args.contains("--image-display-duration=inf"));
    assert!(img_args.contains(&img_path.to_string_lossy().to_string()));

    let vid_path = sandbox.join("547686028.webm");
    std::fs::write(&vid_path, [0x1A, 0x45, 0xDF, 0xA3]).expect("write dummy webm");
    player
        .play_with_audio(
            &vid_path.to_string_lossy(),
            &staged_audio.to_string_lossy(),
            false,
            true,
        )
        .expect("video soundpost launch");
    let vid_args = std::fs::read_to_string(&log_path).expect("read video args");
    assert!(vid_args.contains(&format!("--audio-file={}", staged_audio.display())));
    assert!(vid_args.contains("--loop-file=inf"));
    assert!(
        !vid_args.contains("--image-display-duration=inf"),
        "video soundpost must not pass --image-display-duration=inf"
    );

    // Non-mpv configured player returns actionable error
    let vlc_player = ExternalMediaPlayer::with_command("vlc --fullscreen");
    let vlc_err = vlc_player
        .play_with_audio(
            &vid_path.to_string_lossy(),
            &staged_audio.to_string_lossy(),
            false,
            true,
        )
        .expect_err("non-mpv player must return error");
    assert!(vlc_err.contains("mpv"), "got: {vlc_err}");

    // Ephemeral purge removes staged companion audio cleanly
    purge_ephemeral_player_files();
    assert!(
        !staged_audio.exists(),
        "purge_ephemeral_player_files must delete staged companion audio"
    );
}
