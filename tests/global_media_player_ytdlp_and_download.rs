use scry_core::TestSandbox;
use scry_runtime::{
    ExpectedMediaDigest, SniffedMediaFormat, md5_base64, md5_hex, sha256_hex,
    verify_media_payload, write_atomic_0600,
};

const VALID_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15c4\x00\x00\x00\rIDATx\x9cc`\x00\x00\x00\x02\x00\x01H\xaf\xa4q\x00\x00\x00\x00IEND\xaeB`\x82";
const VALID_JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01\x01\x01\x00H\x00H\x00\x00\xFF\xD9";
const VALID_GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
const VALID_WEBP: &[u8] = b"RIFF$\x00\x00\x00WEBPVP8 \x18\x00\x00\x000\x01\x00\x9d\x01*\x01\x00\x01\x00\x02\x004%\xa4\x00\x03p\x00\xfe\xfb\x94\x00\x00";
const VALID_BMP: &[u8] = b"BM\x36\x00\x00\x00\x00\x00\x00\x00\x36\x00\x00\x00\x28\x00";
const VALID_MP4: &[u8] = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom";
const VALID_WEBM: &[u8] = b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81\x01\x42\xF7\x81\x01";
const VALID_OGG: &[u8] = b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00";

#[test]
fn test_verified_atomic_0600_io_and_magic_byte_digest_rejection() {
    let sandbox = TestSandbox::new("verified_atomic_0600_io");
    let target = sandbox.join("nested/dir/media.png");

    write_atomic_0600(&target, VALID_PNG).expect("atomic 0600 write");
    assert_eq!(std::fs::read(&target).expect("read target"), VALID_PNG);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&target)
            .expect("stat target")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "write_atomic_0600 must set 0600 permissions");
    }

    // Overwrite atomically and verify zero leftover temporary sibling files
    write_atomic_0600(&target, VALID_JPEG).expect("atomic overwrite");
    assert_eq!(std::fs::read(&target).expect("read overwritten"), VALID_JPEG);
    let sibling_count = std::fs::read_dir(target.parent().expect("parent"))
        .expect("read dir")
        .count();
    assert_eq!(
        sibling_count, 1,
        "write_atomic_0600 must leave zero temporary sibling files"
    );

    // RFC 1321 MD5 known-good test vectors
    assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(
        md5_hex(b"message digest"),
        "f96b697d7cb7938d525a2f31aaf161d0"
    );
    assert_eq!(md5_base64(b"abc"), "kAFQmDzST7DWlj99KOF/cg==");

    // Magic-byte sniffing across all 8 required formats
    assert_eq!(
        verify_media_payload(VALID_JPEG, None),
        Ok(SniffedMediaFormat::Jpeg)
    );
    assert_eq!(
        verify_media_payload(VALID_PNG, None),
        Ok(SniffedMediaFormat::Png)
    );
    assert_eq!(
        verify_media_payload(VALID_GIF, None),
        Ok(SniffedMediaFormat::Gif)
    );
    assert_eq!(
        verify_media_payload(VALID_WEBP, None),
        Ok(SniffedMediaFormat::Webp)
    );
    assert_eq!(
        verify_media_payload(VALID_BMP, None),
        Ok(SniffedMediaFormat::Bmp)
    );
    assert_eq!(
        verify_media_payload(VALID_MP4, None),
        Ok(SniffedMediaFormat::Mp4)
    );
    assert_eq!(
        verify_media_payload(VALID_WEBM, None),
        Ok(SniffedMediaFormat::Webm)
    );
    assert_eq!(
        verify_media_payload(VALID_OGG, None),
        Ok(SniffedMediaFormat::Ogg)
    );

    // Expected MD5 (base64 & hex) and SHA-256 verification
    let png_md5_b64 = md5_base64(VALID_PNG);
    let png_md5_hex = md5_hex(VALID_PNG);
    let png_sha256 = sha256_hex(VALID_PNG);
    assert_eq!(
        verify_media_payload(
            VALID_PNG,
            Some(&ExpectedMediaDigest::Md5(png_md5_b64.clone()))
        ),
        Ok(SniffedMediaFormat::Png)
    );
    assert_eq!(
        verify_media_payload(VALID_PNG, Some(&ExpectedMediaDigest::Md5(png_md5_hex))),
        Ok(SniffedMediaFormat::Png)
    );
    assert_eq!(
        verify_media_payload(
            VALID_PNG,
            Some(&ExpectedMediaDigest::Sha256(png_sha256.clone()))
        ),
        Ok(SniffedMediaFormat::Png)
    );

    // Corrupted / mismatched digest must fail even when magic bytes are valid PNG/JPEG!
    assert!(
        verify_media_payload(VALID_JPEG, Some(&ExpectedMediaDigest::Md5(png_md5_b64))).is_err(),
        "Mismatched MD5 digest must be rejected"
    );
    assert!(
        verify_media_payload(VALID_JPEG, Some(&ExpectedMediaDigest::Sha256(png_sha256))).is_err(),
        "Mismatched SHA-256 digest must be rejected"
    );

    // HTML / Cloudflare challenge / JSON error / empty payloads must be rejected
    for bad in [
        &b""[..],
        b"<!DOCTYPE html><html><head><title>Just a moment...</title></head><body>cf_chl_opt</body></html>",
        b"  <html><body>403 Forbidden</body></html>",
        b"{\"errors\":[{\"message\":\"Forbidden\"}]}",
        b"corrupted_random_payload_without_magic_bytes",
    ] {
        assert!(
            verify_media_payload(bad, None).is_err(),
            "Corrupted or challenge payload must be rejected: {:?}",
            String::from_utf8_lossy(bad)
        );
    }
}

#[cfg(all(feature = "chan", feature = "x"))]
#[tokio::test]
async fn test_chan_and_x_stores_reject_html_challenge_and_hash_mismatched_media_and_persist_0600() {
    use scry_plugin_chan::model::api::post::{LynxChanAttachmentSpec, Post, PostAttachment};
    use scry_plugin_chan::model::api::{ChanDialect, ChanSite, SiteId, SiteRegistry};
    use scry_plugin_chan::model::cookie_store::ChanCookieStore;
    use scry_plugin_chan::model::repository::ChanRepository;
    use scry_plugin_chan::model::settings::AppSettings;
    use scry_plugin_x::client::graphql_ops::GraphQlOpsRegistry;
    use scry_plugin_x::client::{XClient, XEndpoints};
    use scry_plugin_x::model::cookie_store::XCookieStore;
    use scry_plugin_x::model::store::{XStore, fetch_verified_image_bytes, fetch_verified_mp4_bytes};
    use scry_runtime::{EndpointRateLimiter, RequestPriority};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let base_url = format!("http://{addr}");

    let png_bytes = VALID_PNG;
    let jpeg_bytes = VALID_JPEG;
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = [0u8; 2048];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (ctype, body): (&str, &[u8]) = match path {
                "/g/1001.png" => (
                    "text/html",
                    b"<!DOCTYPE html><html><title>Just a moment...</title><body>cf_chl_opt</body></html>",
                ),
                "/g/1002.png" => ("image/jpeg", jpeg_bytes), // valid JPEG magic, but wrong MD5!
                "/g/1003.png" => ("image/png", png_bytes),   // valid PNG + matching MD5!
                p if p.starts_with("/.media/") && p.ends_with(".png") => ("image/png", png_bytes),
                "/x_html.png" => ("text/html", b"<html><body>Challenge</body></html>"),
                "/x_good.png" => ("image/png", png_bytes),
                "/x_bad.mp4" => ("text/html", b"<!DOCTYPE html><html>Bad video</html>"),
                _ => ("text/plain", b"not found"),
            };
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(hdr.as_bytes()).await;
            let _ = sock.write_all(body).await;
        }
    });

    let sandbox = TestSandbox::new("chan_x_verified_media_stores");
    let chan_storage = sandbox.join("chan_storage");
    let mut reg = SiteRegistry::with_default_site(ChanSite::custom(
        "4chan",
        &base_url,
        &base_url,
        &base_url,
    ));
    let mut moe = ChanSite::eight_chan_moe();
    moe.api_base = base_url.clone();
    moe.image_base = base_url.clone();
    moe.static_base = base_url.clone();
    moe.sys_base = base_url.clone();
    reg.upsert_site(moe);

    let settings = AppSettings {
        storage_directory: chan_storage.clone(),
        site_registry: reg,
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 0,
        ..Default::default()
    };
    let chan_cookies = ChanCookieStore::in_memory();
    let repo = ChanRepository::from_settings(&settings, chan_cookies.shared().clone(), false);
    let pub_4chan = repo.scoped(false);

    // 1. HTML challenge body returned with HTTP 200 on `/g/1001.png` MUST be rejected and NOT saved to disk!
    let p_html = Post {
        no: 101,
        resto: 100,
        time: 1_710_000_000,
        tim: Some(1001),
        ext: Some(".png".to_string()),
        ..Default::default()
    };
    let (_, res_html) = pub_4chan
        .download_thread_post_original("g".to_string(), 100, 1_710_000_000, p_html)
        .await;
    assert!(
        res_html.is_err(),
        "HTTP 200 HTML challenge body must be rejected before writing to ArchiveStore"
    );

    // 2. Valid magic bytes (`VALID_JPEG`) whose MD5 mismatches `p_bad_md5.md5` (`md5_base64(VALID_PNG)`) MUST be rejected!
    let p_bad_md5 = Post {
        no: 102,
        resto: 100,
        time: 1_710_000_000,
        tim: Some(1002),
        ext: Some(".png".to_string()),
        md5: Some(md5_base64(VALID_PNG)),
        ..Default::default()
    };
    let (_, res_bad_md5) = pub_4chan
        .download_thread_post_original("g".to_string(), 100, 1_710_000_000, p_bad_md5)
        .await;
    assert!(
        res_bad_md5.is_err(),
        "Media payload whose MD5 mismatches 4chan post.md5 must be rejected"
    );

    // 3. Valid PNG with matching 4chan base64 MD5 succeeds and persists with 0600 permissions!
    let p_good_md5 = Post {
        no: 103,
        resto: 100,
        time: 1_710_000_000,
        tim: Some(1003),
        ext: Some(".png".to_string()),
        md5: Some(md5_base64(VALID_PNG)),
        ..Default::default()
    };
    let (_, res_good_md5) = pub_4chan
        .download_thread_post_original("g".to_string(), 100, 1_710_000_000, p_good_md5)
        .await;
    let good_key = res_good_md5.expect("valid PNG with matching MD5 must succeed");
    let good_disk = good_key.as_disk_path().expect("disk path");
    assert!(good_disk.is_file(), "ArchiveStore media file must exist on disk");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(good_disk)
                .expect("stat chan media")
                .permissions()
                .mode()
                & 0o777,
            0o600,
            "ArchiveStore media must be written atomically with 0600 permissions"
        );
    }

    // 4. 8chan.moe LynxChan post with mismatched 64-hex SHA-256 MUST be rejected!
    let pub_moe = repo.scoped_for_site(&SiteId::eight_chan_moe(), false);
    assert_eq!(pub_moe.site().dialect, ChanDialect::LynxChan);
    let wrong_sha = sha256_hex(VALID_JPEG);
    let bad_moe_att = PostAttachment::from_lynxchan_sha256(LynxChanAttachmentSpec {
        site_id: &SiteId::eight_chan_moe(),
        board: "v",
        thread_no: 500,
        post_time: 1_710_000_000,
        index: 0,
        sha256: &wrong_sha,
        filename: "panel",
        ext: ".png",
        mime: Some("image/png".to_string()),
        fsize: VALID_PNG.len() as u64,
        w: Some(1),
        h: Some(1),
        tn_w: Some(1),
        tn_h: Some(1),
        spoiler: false,
        remote_url: format!("/.media/{wrong_sha}.png"),
        remote_thumb_url: format!("/.media/t_{wrong_sha}"),
    });
    let mut p_bad_sha = Post {
        no: 501,
        resto: 500,
        time: 1_710_000_000,
        attachments: vec![bad_moe_att],
        ..Default::default()
    };
    p_bad_sha.sync_legacy_fields_from_primary_attachment();
    let (_, res_bad_sha) = pub_moe
        .download_thread_post_original("v".to_string(), 500, 1_710_000_000, p_bad_sha)
        .await;
    assert!(
        res_bad_sha.is_err(),
        "8chan.moe media whose SHA-256 mismatches attachment sha256 must be rejected"
    );

    // 5. XStore rejects HTML challenge pages, falls back to valid PNG, and writes 0600 media!
    let x_dir = sandbox.join("x_data");
    let x_store = XStore::new(&x_dir);
    let x_client = XClient::new(
        XEndpoints::with_loopback_base(&base_url),
        XCookieStore::in_memory(),
        GraphQlOpsRegistry::default(),
        EndpointRateLimiter::default(),
    );
    assert!(
        fetch_verified_mp4_bytes(
            &x_client,
            &format!("{base_url}/x_bad.mp4"),
            RequestPriority::Interactive
        )
        .await
        .is_none(),
        "HTML masquerading as MP4 must be rejected"
    );
    let (verified_x_img, ext) = fetch_verified_image_bytes(
        &x_client,
        &[
            format!("{base_url}/x_html.png"),
            format!("{base_url}/x_good.png"),
        ],
        RequestPriority::Interactive,
    )
    .await
    .expect("must skip HTML challenge URL and accept valid PNG fallback");
    assert_eq!(ext, "png");
    let x_disk = x_store
        .write_orig_bytes(200, "m1", "orig.png", &verified_x_img, true, 1_710_000_000)
        .expect("write XStore orig");
    assert!(x_disk.is_file(), "XStore media file must exist on disk");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&x_disk)
                .expect("stat x media")
                .permissions()
                .mode()
                & 0o777,
            0o600,
            "XStore media must be written atomically with 0600 permissions"
        );
    }
}

#[cfg(unix)]
#[test]
fn test_runtime_yt_dlp_staging_0700_dir_0600_cookie_injection_private_tmpfs_and_sandbox_guard() {
    use scry_runtime::{
        SniffedMediaFormat, download_with_yt_dlp_blocking, ephemeral_runtime_base_dir,
        verify_media_payload,
    };

    let sandbox = TestSandbox::new("runtime_yt_dlp_staging");
    let data_dir = sandbox.join("plugin_data");

    // 1. Hermetic TestSandbox guard: bare `yt-dlp` or host `/bin/sh` must NEVER spawn when `is_sandboxed = true`
    assert!(
        download_with_yt_dlp_blocking(
            "yt-dlp",
            "https://example.org/video/1",
            None,
            None,
            None,
            Some(&data_dir),
            false,
            true,
        )
        .is_none(),
        "Bare yt-dlp binary name must be blocked in sandboxed runs"
    );
    assert!(
        download_with_yt_dlp_blocking(
            "/bin/sh",
            "https://example.org/video/1",
            None,
            None,
            None,
            Some(&data_dir),
            false,
            true,
        )
        .is_none(),
        "Host OS binaries outside temp dir must be blocked in sandboxed runs"
    );

    // 2. Mock yt-dlp script inside TestSandbox inspects stage dir mode (0700), cookies.txt mode (0600) + content,
    //    playlist index (-I 2), and user-agent, and writes valid MP4 bytes (or HTML when URL asks for bad output).
    let inspect_log = sandbox.join("ytdlp_inspect.log");
    let mock_ytdlp = sandbox.join("mock_ytdlp.sh");
    let script = format!(
        r#"#!/bin/sh
OUT=""
COOKIES=""
ITEM=""
UA=""
URL=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        -o) shift; OUT="$1" ;;
        --cookies) shift; COOKIES="$1" ;;
        -I) shift; ITEM="$1" ;;
        --user-agent) shift; UA="$1" ;;
        --) shift; URL="$1"; break ;;
    esac
    shift
done
STAGE_DIR=$(dirname "$OUT")
DIR_MODE=$(stat -c '%a' "$STAGE_DIR" 2>/dev/null || stat -f '%Lp' "$STAGE_DIR")
COOKIE_MODE="none"
COOKIE_BODY="none"
if [ -n "$COOKIES" ] && [ -f "$COOKIES" ]; then
    COOKIE_MODE=$(stat -c '%a' "$COOKIES" 2>/dev/null || stat -f '%Lp' "$COOKIES")
    COOKIE_BODY=$(grep -v '^#' "$COOKIES" | tr '\n' '|')
fi
printf "dir=%s|dir_mode=%s|cookie_mode=%s|item=%s|ua=%s|cookies=%s\n" \
    "$STAGE_DIR" "$DIR_MODE" "$COOKIE_MODE" "$ITEM" "$UA" "$COOKIE_BODY" >> "{log}"
DEST=$(printf "%s" "$OUT" | sed 's/%(ext)s/mp4/g')
case "$URL" in
    *html_challenge*)
        printf '<!DOCTYPE html><html><body>Challenge</body></html>' > "$DEST"
        ;;
    *)
        printf '\000\000\000\030ftypmp42\000\000\000\000mp42isom' > "$DEST"
        ;;
esac
"#,
        log = inspect_log.display()
    );
    std::fs::write(&mock_ytdlp, script).expect("write mock_ytdlp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&mock_ytdlp, std::fs::Permissions::from_mode(0o755))
            .expect("chmod mock_ytdlp");
    }

    let netscape = "# Netscape HTTP Cookie File\n.example.org\tTRUE\t/\tTRUE\t0\tsession_id\tsec_tok_42\n";
    let cmd_str = format!("{} --no-check-certificates", mock_ytdlp.display());

    // Public tab run: stages under `data_dir/tmp` with 0700 dir + 0600 cookies.txt, then cleans up stage dir completely!
    let dl_pub = download_with_yt_dlp_blocking(
        &cmd_str,
        "https://example.org/watch/99",
        Some(1),
        Some(netscape),
        Some("scry-test-ua/1.0"),
        Some(&data_dir),
        false,
        true,
    )
    .expect("sandboxed mock yt-dlp must succeed");
    assert_eq!(dl_pub.extension, "mp4");
    assert_eq!(dl_pub.filename_suffix, "ytdlp.mp4");
    assert_eq!(
        verify_media_payload(&dl_pub.bytes, None),
        Ok(SniffedMediaFormat::Mp4)
    );

    // PrivateTab run: stages strictly under ephemeral_runtime_base_dir() (tmpfs) and NEVER creates `data_dir`!
    let priv_data_dir = sandbox.join("must_not_exist_for_private");
    let dl_priv = download_with_yt_dlp_blocking(
        &cmd_str,
        "https://example.org/watch/private",
        None,
        None,
        None,
        Some(&priv_data_dir),
        true,
        true,
    )
    .expect("private mock yt-dlp must succeed");
    assert_eq!(dl_priv.extension, "mp4");
    assert!(
        !priv_data_dir.exists(),
        "PrivateTab yt-dlp staging must use ephemeral tmpfs and never touch data_dir"
    );

    // HTML challenge output from yt-dlp must be rejected by shared magic-byte verifier!
    assert!(
        download_with_yt_dlp_blocking(
            &cmd_str,
            "https://example.org/html_challenge",
            None,
            None,
            None,
            Some(&data_dir),
            false,
            true,
        )
        .is_none(),
        "HTML output masquerading as .mp4 from yt-dlp must be rejected"
    );

    let log_text = std::fs::read_to_string(&inspect_log).expect("read inspect log");
    let lines: Vec<&str> = log_text.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].contains("dir_mode=700"), "Expected 0700 stage dir: {}", lines[0]);
    assert!(lines[0].contains("cookie_mode=600"), "Expected 0600 cookies.txt: {}", lines[0]);
    assert!(lines[0].contains("item=2"), "Expected -I 2 for tile_idx=Some(1): {}", lines[0]);
    assert!(lines[0].contains("ua=scry-test-ua/1.0"), "Expected --user-agent: {}", lines[0]);
    assert!(lines[0].contains("session_id\tsec_tok_42"), "Expected injected cookie: {}", lines[0]);

    let test_root = scry_core::test_temp_root();
    assert!(
        lines[0].contains(&format!("dir={}/", data_dir.join("tmp").display())),
        "Sandboxed public yt-dlp must stage under sandbox data_dir/tmp ({}), got: {}",
        data_dir.join("tmp").display(),
        lines[0]
    );
    assert!(
        lines[1].contains(&format!("dir={}/", test_root.display())),
        "Sandboxed PrivateTab yt-dlp must stage under scry_core::test_temp_root() ({}) rather than live ephemeral runtime dir ({}), got: {}",
        test_root.display(),
        ephemeral_runtime_base_dir().display(),
        lines[1]
    );
    assert!(lines[1].contains("cookie_mode=none"));

    // Sandboxed run without data_dir (or with non-sandbox data_dir) must also stage inside test_temp_root()
    let dl_no_dd = download_with_yt_dlp_blocking(
        &cmd_str,
        "https://example.org/watch/no_dd",
        None,
        None,
        None,
        None,
        false,
        true,
    )
    .expect("sandboxed mock yt-dlp without data_dir must succeed");
    assert_eq!(dl_no_dd.extension, "mp4");
    let log_text_after = std::fs::read_to_string(&inspect_log).expect("read inspect log after");
    let last_line = log_text_after.lines().last().expect("last line");
    assert!(
        last_line.contains(&format!("dir={}/", test_root.display())),
        "Sandboxed yt-dlp with data_dir=None must stage inside scry_core::test_temp_root(), got: {last_line}"
    );

    // Verify all temporary stage directories (and cookies.txt) were removed immediately on completion
    if data_dir.join("tmp").exists() {
        let remaining = std::fs::read_dir(data_dir.join("tmp"))
            .expect("read tmp")
            .count();
        assert_eq!(remaining, 0, "All yt-dlp temporary stage dirs must be cleaned up");
    }
}

#[cfg(all(unix, feature = "chan", feature = "x"))]
#[tokio::test]
async fn test_global_player_and_ytdlp_custom_invocation_across_chan_x_and_unified_feed()
 {
    use scry_core::{ContainerViewMode, DomainKeyCode, KeyPressInput, TabModifyOp};
    use scry_plugin_chan::ChanPlugin;
    use scry_plugin_chan::model::api::{ChanSite, SiteRegistry};
    use scry_plugin_chan::model::settings::AppSettings;
    use scry_plugin_x::client::XEndpoints;
    use scry_plugin_x::model::settings::XExternalPlaybackMode;
    use scry_plugin_x::{X_PLUGIN_ID, XPlugin};
    use scry_runtime::{
        RuntimeRouter, SettingsControlSpec, SettingsController, SettingsEvent, ShellAction,
        ShellBoot, ShellCore, ShellProfile, ShellSettingsMessage,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let sandbox = TestSandbox::new("global_player_and_invocation");

    // 1. Configure `shell.json` and `config/plugins/x.json` with custom external player / yt-dlp
    let cfg_dir = sandbox.join("config");
    let x_cfg_dir = cfg_dir.join("plugins");
    std::fs::create_dir_all(&x_cfg_dir).expect("mkdir config/plugins");
    std::fs::write(
        cfg_dir.join("shell.json"),
        r#"{
  "external_player_command": "mpv --keep-open=yes",
  "yt_dlp_command": "/opt/custom/yt-dlp-legacy"
}"#,
    )
    .expect("write shell.json");
    let x_cfg_path = x_cfg_dir.join("x.json");
    std::fs::write(
        &x_cfg_path,
        r#"{
  "default_conversation_mode": "threaded_tree",
  "card_width_mode": "fixed",
  "max_card_width": 680,
  "blur_sensitive_media": true,
  "enforce_rate_limits": false,
  "external_playback_mode": "open_link_in_player"
}"#,
    )
    .expect("write x.json");

    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let ctrl = SettingsController::load(profile.clone());
    assert_eq!(
        ctrl.shell_settings().external_player_command,
        "mpv --keep-open=yes",
    );
    assert_eq!(
        ctrl.shell_settings().yt_dlp_command,
        "/opt/custom/yt-dlp-legacy",
    );

    // Verify global SettingsController exposes External Media Playback controls while XPlugin settings UI
    // keeps External Video & Media Playback policy without duplicate binary text inputs!
    let empty_router = RuntimeRouter::new();
    let media_spec = ctrl.global_section_spec("media", &empty_router);
    assert!(
        media_spec
            .cards
            .iter()
            .any(|c| c.title.contains("External Media")),
        "Global Media & Playback settings must expose External Media Playback card"
    );
    let x_probe = XPlugin::new();
    let x_general_spec = scry_runtime::PluginCore::settings_section_spec(&x_probe, "general");
    let has_dup_x_text_input = x_general_spec.cards.iter().any(|card| {
        card.controls.iter().any(|ctrl| match ctrl {
            SettingsControlSpec::TextInput { label, .. } => {
                label.contains("yt-dlp") || label.contains("Media Player Override")
            }
            _ => false,
        })
    });
    assert!(
        !has_dup_x_text_input,
        "Duplicate yt-dlp and External Media Player text inputs must be removed from XPlugin settings UI"
    );

    // 2. Stage TestSandbox mock `yt-dlp` and mock `mpv` player scripts that log every invocation!
    let player_log = sandbox.join("player_invocations.log");
    let mock_player = sandbox.join("mock_player.sh");
    std::fs::write(
        &mock_player,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\n",
            player_log.display()
        ),
    )
    .expect("write mock_player");

    let mock_ytdlp = sandbox.join("mock_ytdlp.sh");
    std::fs::write(
        &mock_ytdlp,
        r#"#!/bin/sh
OUT=""
while [ "$#" -gt 0 ]; do
    if [ "$1" = "-o" ]; then shift; OUT="$1"; fi
    shift
done
DEST=$(printf "%s" "$OUT" | sed 's/%(ext)s/mp4/g')
printf '\000\000\000\030ftypmp42\000\000\000\000mp42isom' > "$DEST"
"#,
    )
    .expect("write mock_ytdlp");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&mock_player, std::fs::Permissions::from_mode(0o755))
            .expect("chmod mock_player");
        std::fs::set_permissions(&mock_ytdlp, std::fs::Permissions::from_mode(0o755))
            .expect("chmod mock_ytdlp");
    }

    // Start loopback server serving a 4chan thread with WebM video AND an X syndication post with video!
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (ctype, body): (&str, Vec<u8>) = if path == "/g/thread/700.json" {
                (
                    "application/json",
                    r#"{"posts":[{"no":700,"resto":0,"time":1710000700,"name":"Anonymous","sub":"Chan Clip","com":"WebM post","filename":"clip","ext":".webm","w":640,"h":360,"tn_w":125,"tn_h":70,"tim":1710000700999,"fsize":64}]}"#
                        .as_bytes()
                        .to_vec(),
                )
            } else if path.ends_with("s.jpg") {
                ("image/jpeg", VALID_JPEG.to_vec())
            } else if path.ends_with(".webm") {
                ("video/webm", VALID_WEBM.to_vec())
            } else if path.starts_with("/tweet-result") {
                (
                    "application/json",
                    r#"{
                      "__typename": "Tweet",
                      "id_str": "900",
                      "text": "X video post",
                      "created_at": "Mon Mar 10 12:00:00 +0000 2025",
                      "user": { "id_str": "1", "name": "Rust", "screen_name": "rustlang" },
                      "mediaDetails": [{
                        "media_key": "7_900",
                        "id_str": "m900",
                        "type": "video",
                        "media_url_https": "http://127.0.0.1:9/thumb.jpg",
                        "original_info": { "width": 640, "height": 360 },
                        "video_info": {
                          "variants": [{ "bitrate": 832000, "content_type": "video/mp4", "url": "https://video.twimg.com/ext/900.mp4" }]
                        }
                      }]
                    }"#
                        .as_bytes()
                        .to_vec(),
                )
            } else {
                ("text/plain", b"not found".to_vec())
            };
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(hdr.as_bytes()).await;
            let _ = sock.write_all(&body).await;
        }
    });

    // Configure x.json to DownloadArchiveThenPlay (`yt-dlp` -> archive -> external player) so XPlugin exercises BOTH global commands!
    std::fs::write(
        &x_cfg_path,
        r#"{"default_conversation_mode":"threaded_tree","card_width_mode":"fixed","max_card_width":680,"blur_sensitive_media":false,"enforce_rate_limits":false,"external_playback_mode":"download_archive_then_play"}"#,
    )
    .expect("write x.json download_archive_then_play");

    let chan_settings = AppSettings {
        storage_directory: sandbox.join("data/plugins/chan/storage"),
        site_registry: SiteRegistry::with_default_site(ChanSite::custom(
            "4chan",
            &origin,
            &origin,
            &origin,
        )),
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 0,
        ..Default::default()
    };
    std::fs::write(
        x_cfg_dir.join("chan.json"),
        serde_json::to_string_pretty(&chan_settings).expect("chan json"),
    )
    .expect("write chan.json");

    let router = RuntimeRouter::new()
        .with_plugin(ChanPlugin::with_settings(chan_settings))
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));

    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile.clone(), router));
    core.set_settle_capture(true);
    let _ = core.settle().await;
    let wid = core.workspace().primary_id().expect("primary window");

    // Configure global external_player_command + yt_dlp_command through SettingsController live message!
    let custom_player_cmd = format!("{} --keep-open=yes", mock_player.display());
    let custom_ytdlp_cmd = mock_ytdlp.to_string_lossy().into_owned();
    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetExternalPlayerCommand(custom_player_cmd),
        false,
    )));
    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetYtDlpCommand(custom_ytdlp_cmd),
        false,
    )));
    let _ = core.settle().await;
    assert_eq!(
        core.router()
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .map(|p| p.settings.external_playback_mode),
        Some(XExternalPlaybackMode::DownloadArchiveThenPlay)
    );

    let press_open_external_media = |core: &mut ShellCore| {
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("O", DomainKeyCode::KeyO).with_shift(),
            is_input_focused: false,
        });
    };

    let _ = core.dispatch(ShellAction::ModifyTab {
        window_id: wid,
        op: TabModifyOp::AddContainer {
            parent_id: None,
            title: "Feed".to_string(),
            select: false,
        },
    });
    let container_id = core
        .workspace()
        .window(wid)
        .expect("window")
        .tab_tree()
        .nodes
        .iter()
        .find_map(|(&id, n)| n.is_container().then_some(id))
        .expect("container id");
    let _ = core.dispatch(ShellAction::SetContainerViewMode {
        container_id,
        mode: ContainerViewMode::UnifiedFeed,
    });

    // 2a. Open ChanPlugin thread `/g/700` inside `container_id`, press `O` (`STREAM_ACTION_OPEN_EXTERNAL_MEDIA`) -> downloads WebM & invokes custom player!
    let _ = core.dispatch(ShellAction::ModifyTab {
        window_id: wid,
        op: TabModifyOp::AddBlankTab {
            parent_id: Some(container_id),
            force_private: false,
            select: true,
        },
    });
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(wid),
        url: Some(format!("{origin}/g/thread/700")),
    });
    let _ = core.settle().await;

    press_open_external_media(&mut core);
    let _ = core.settle().await;

    let log_after_chan = std::fs::read_to_string(&player_log).unwrap_or_default();
    assert!(
        log_after_chan.contains("--keep-open=yes") && log_after_chan.contains("1710000700999.webm"),
        "ChanPlugin must launch global external_player_command with --keep-open=yes and local WebM path, got:\n{log_after_chan}"
    );

    // 2b. Open XPlugin thread `https://x.com/rustlang/status/900` inside `container_id`, press `O` -> runs global mock_ytdlp, archives MP4, & invokes custom player!
    let _ = core.dispatch(ShellAction::ModifyTab {
        window_id: wid,
        op: TabModifyOp::AddBlankTab {
            parent_id: Some(container_id),
            force_private: false,
            select: true,
        },
    });
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(wid),
        url: Some("https://x.com/rustlang/status/900".to_string()),
    });
    let _ = core.settle().await;

    press_open_external_media(&mut core);
    let _ = core.settle().await;

    let log_after_x = std::fs::read_to_string(&player_log).unwrap_or_default();
    assert!(
        log_after_x.contains("m900_ytdlp.mp4"),
        "XPlugin must stage video with global yt_dlp_command and launch global external_player_command, got:\n{log_after_x}"
    );

    // 2c. Select UnifiedFeed Container `container_id`, press `O` AND call `play_unified_feed_external_media`!
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: container_id,
    });
    let _ = core.settle().await;

    press_open_external_media(&mut core);
    assert!(
        core.play_unified_feed_external_media("https://example.org/direct_feed_clip.mp4", false),
        "UnifiedFeed pointer external playback must succeed"
    );

    let log_after_uf = std::fs::read_to_string(&player_log).unwrap_or_default();
    assert!(
        log_after_uf.contains("--keep-open=yes -- https://example.org/direct_feed_clip.mp4"),
        "UnifiedFeed must launch global external_player_command with --keep-open=yes --, got:\n{log_after_uf}"
    );
    assert!(
        log_after_uf.lines().count() >= 4,
        "Expected custom player invocations from ChanPlugin, XPlugin, UnifiedFeed keybind, and UnifiedFeed click; got:\n{log_after_uf}"
    );
}

#[cfg(all(feature = "chan", feature = "x"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_top_level_scry_download_cli_routes_across_4chan_8chan_moe_and_x_com_loopback_fixtures()
 {
    use scry_core::ShellSettings;
    use scry_plugin_chan::ChanPlugin;
    use scry_plugin_chan::model::api::{ChanSite, SiteId, SiteRegistry};
    use scry_plugin_chan::model::settings::AppSettings;
    use scry_plugin_x::XPlugin;
    use scry_plugin_x::client::XEndpoints;
    use scry_plugin_x::model::store::XStore;
    use scry_runtime::{RuntimeRouter, ShellProfile};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let png_md5 = md5_base64(VALID_PNG);
    let png_sha = sha256_hex(VALID_PNG);

    // 1. 4chan loopback fixture
    let l4 = TcpListener::bind("127.0.0.1:0").await.expect("bind 4chan");
    let origin_4chan = format!("http://{}", l4.local_addr().expect("addr 4chan"));
    let md5_for_srv = png_md5.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = l4.accept().await {
            let mut buf = [0u8; 2048];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (ctype, body): (&str, Vec<u8>) = if path == "/g/thread/100.json" {
                (
                    "application/json",
                    format!(
                        r#"{{"posts":[{{"no":100,"resto":0,"time":1710000100,"name":"Anonymous","sub":"4chan CLI","com":"4chan body","filename":"shot","ext":".png","w":1,"h":1,"tn_w":1,"tn_h":1,"tim":1710000100555,"md5":"{md5_for_srv}","fsize":{}}}]}}"#,
                        VALID_PNG.len()
                    )
                    .into_bytes(),
                )
            } else if path.ends_with("s.jpg") {
                ("image/jpeg", VALID_JPEG.to_vec())
            } else if path.ends_with(".png") {
                ("image/png", VALID_PNG.to_vec())
            } else {
                ("text/plain", b"not found".to_vec())
            };
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(hdr.as_bytes()).await;
            let _ = sock.write_all(&body).await;
        }
    });

    // 2. 8chan.moe LynxChan loopback fixture
    let l8 = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind 8chan.moe");
    let origin_8chan = format!("http://{}", l8.local_addr().expect("addr 8chan"));
    let sha_for_srv = png_sha.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = l8.accept().await {
            let mut buf = [0u8; 2048];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (ctype, body): (&str, Vec<u8>) = if path == "/v/res/500.json" {
                (
                    "application/json",
                    format!(
                        r#"{{"threadId":500,"boardUri":"v","name":"Anon","subject":"8chan CLI","message":"LynxChan body","markdown":"LynxChan body","creation":"2024-03-09T16:00:00.000Z","files":[{{"originalName":"frame.png","path":"/.media/{sha_for_srv}.png","thumb":"/.media/t_{sha_for_srv}","mime":"image/png","size":{},"width":1,"height":1,"sha256":"{sha_for_srv}"}}],"posts":[]}}"#,
                        VALID_PNG.len()
                    )
                    .into_bytes(),
                )
            } else if path.starts_with("/.media/t_") {
                ("image/webp", VALID_WEBP.to_vec())
            } else if path.starts_with("/.media/") && path.ends_with(".png") {
                ("image/png", VALID_PNG.to_vec())
            } else {
                ("text/plain", b"not found".to_vec())
            };
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(hdr.as_bytes()).await;
            let _ = sock.write_all(&body).await;
        }
    });

    // 3. x.com syndication + CDN loopback fixture
    let lx = TcpListener::bind("127.0.0.1:0").await.expect("bind x.com");
    let origin_x = format!("http://{}", lx.local_addr().expect("addr x"));
    let origin_x_srv = origin_x.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = lx.accept().await {
            let mut buf = [0u8; 4096];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (ctype, body): (&str, Vec<u8>) = if path.starts_with("/tweet-result") {
                (
                    "application/json",
                    format!(
                        r#"{{
                          "__typename": "Tweet",
                          "id_str": "900",
                          "text": "X CLI download post",
                          "created_at": "Mon Mar 10 12:00:00 +0000 2025",
                          "user": {{ "id_str": "1", "name": "Rust", "screen_name": "rustlang" }},
                          "mediaDetails": [
                            {{
                              "media_key": "3_900",
                              "id_str": "img900",
                              "type": "photo",
                              "media_url_https": "{origin_x_srv}/media/img900.png",
                              "original_info": {{ "width": 1, "height": 1 }}
                            }},
                            {{
                              "media_key": "7_901",
                              "id_str": "vid901",
                              "type": "video",
                              "media_url_https": "{origin_x_srv}/media/vid901_thumb.jpg",
                              "original_info": {{ "width": 640, "height": 360 }},
                              "video_info": {{
                                "variants": [{{ "bitrate": 832000, "content_type": "video/mp4", "url": "{origin_x_srv}/media/vid901.mp4" }}]
                              }}
                            }}
                          ]
                        }}"#
                    )
                    .into_bytes(),
                )
            } else if path.contains("vid901_thumb") {
                ("image/jpeg", VALID_JPEG.to_vec())
            } else if path.contains("vid901.mp4") {
                ("video/mp4", VALID_MP4.to_vec())
            } else if path.contains("img900") {
                ("image/png", VALID_PNG.to_vec())
            } else {
                ("text/plain", b"not found".to_vec())
            };
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(hdr.as_bytes()).await;
            let _ = sock.write_all(&body).await;
        }
    });

    let sandbox = TestSandbox::new("top_level_scry_download_cli");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());

    let mut reg = SiteRegistry::with_default_site(ChanSite::custom(
        "4chan",
        &origin_4chan,
        &origin_4chan,
        &origin_4chan,
    ));
    let mut moe = ChanSite::eight_chan_moe();
    moe.api_base = origin_8chan.clone();
    moe.image_base = origin_8chan.clone();
    moe.static_base = origin_8chan.clone();
    moe.sys_base = origin_8chan.clone();
    reg.upsert_site(moe);
    let _ = SiteId::eight_chan_moe();

    let chan_settings = AppSettings {
        storage_directory: sandbox.join("data/plugins/chan/storage"),
        site_registry: reg,
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 0,
        ..Default::default()
    };
    let chan_cfg_path = sandbox.join("config/plugins/chan.json");
    std::fs::create_dir_all(chan_cfg_path.parent().expect("parent")).expect("mkdir");
    std::fs::write(
        &chan_cfg_path,
        serde_json::to_string_pretty(&chan_settings).expect("serialize chan.json"),
    )
    .expect("write chan.json");

    let router = RuntimeRouter::new()
        .with_plugin(ChanPlugin::with_settings(chan_settings))
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin_x)));

    // Help advertises top-level `scry download <URL>`
    let help = router.format_help(&profile);
    assert!(
        help.contains("scry download <URL>"),
        "Multi-plugin --help must advertise top-level `scry download <URL>`, got:\n{help}"
    );

    // 1. Top-level `scry download https://boards.4chan.org/g/thread/100` -> ChanPlugin (`4chan`)
    assert_eq!(
        router.dispatch_headless_cli_args(
            profile.clone(),
            &[
                "download".to_string(),
                "https://boards.4chan.org/g/thread/100".to_string(),
            ],
        ),
        Ok(None)
    );
    let chan_4c_orig = sandbox
        .join("data/plugins/chan/storage/4chan/g/2024-03/100/1710000100555.png");
    assert!(
        chan_4c_orig.is_file(),
        "scry download on 4chan URL must archive verified original PNG at {}",
        chan_4c_orig.display()
    );

    // 2. Top-level `scry download https://8chan.moe/v/res/500.html` -> ChanPlugin (`8chan.moe`)
    assert_eq!(
        router.dispatch_headless_cli_args(
            profile.clone(),
            &[
                "download".to_string(),
                "https://8chan.moe/v/res/500.html".to_string(),
            ],
        ),
        Ok(None)
    );
    let chan_moe_orig = sandbox
        .join("data/plugins/chan/storage/8chan.moe/v/2024-03/500")
        .join(format!("{png_sha}.png"));
    assert!(
        chan_moe_orig.is_file(),
        "scry download on 8chan.moe URL must archive verified SHA-256 original PNG at {}",
        chan_moe_orig.display()
    );

    // 3. Top-level `scry download https://x.com/rustlang/status/900` -> XPlugin (`x.com`)
    assert_eq!(
        router.dispatch_headless_cli_args(
            profile.clone(),
            &[
                "download".to_string(),
                "https://x.com/rustlang/status/900".to_string(),
            ],
        ),
        Ok(None)
    );
    let x_store = XStore::new(sandbox.join("data/plugins/x"));
    let x_rec = x_store
        .load_thread(900)
        .expect("load x_store")
        .expect("archived X thread 900");
    assert!(x_rec.pinned);
    assert!(x_rec.media_origs.contains_key("img900"));
    assert!(x_rec.media_origs.contains_key("vid901"));

    // 4. Unclaimed URL & disabled plugin return non-zero exit codes
    assert!(
        router
            .dispatch_headless_cli_args(
                profile.clone(),
                &[
                    "download".to_string(),
                    "https://unclaimed.example.org/foo".to_string(),
                ],
            )
            .is_err()
    );

    let mut disabled_x = ShellSettings::default();
    disabled_x.set_plugin_enabled("x", false);
    disabled_x
        .save_to(&profile.shell_settings_path())
        .expect("save shell.json");
    assert!(
        router
            .dispatch_headless_cli_args(
                profile,
                &[
                    "download".to_string(),
                    "https://x.com/rustlang/status/900".to_string(),
                ],
            )
            .is_err(),
        "Disabled plugin must not claim top-level `scry download <URL>`"
    );
}

#[cfg(unix)]
#[test]
fn test_yt_dlp_and_external_media_player_proxy_propagation() {
    use std::os::unix::fs::PermissionsExt;

    use scry_core::ProxyPolicy;
    use scry_runtime::{ExternalMediaPlayer, download_with_yt_dlp_blocking_with_proxy};

    let sandbox = TestSandbox::new("yt_dlp_and_media_player_proxy_propagation");
    let data_dir = sandbox.join("data");
    std::fs::create_dir_all(&data_dir).expect("mkdir data_dir");

    // 1. Mock `yt-dlp` script that logs all args and proxy env vars and writes a valid MP4 output file.
    let ytdlp_log = sandbox.join("ytdlp_args.log");
    let ytdlp_env_log = sandbox.join("ytdlp_env.log");
    let mock_ytdlp = sandbox.join("mock_yt_dlp_proxy.sh");
    let ytdlp_script = format!(
        "#!/bin/sh\nset -e\nprintf 'HTTP_PROXY=%s\\nHTTPS_PROXY=%s\\nALL_PROXY=%s\\nNO_PROXY=%s\\n' \"${{HTTP_PROXY:-<unset>}}\" \"${{HTTPS_PROXY:-<unset>}}\" \"${{ALL_PROXY:-<unset>}}\" \"${{NO_PROXY:-<unset>}}\" > \"{}\"\n: > \"{}\"\nOUT=\"\"\nwhile [ $# -gt 0 ]; do\n  printf '%s\\n' \"$1\" >> \"{}\"\n  if [ \"$1\" = \"-o\" ]; then\n    shift\n    printf '%s\\n' \"$1\" >> \"{}\"\n    OUT=\"$1\"\n  fi\n  shift\ndone\nDEST=$(printf '%s' \"$OUT\" | sed 's/%(ext)s/mp4/')\nprintf '\\000\\000\\000\\030ftypmp42\\000\\000\\000\\000mp42isom' > \"$DEST\"\n",
        ytdlp_env_log.display(),
        ytdlp_log.display(),
        ytdlp_log.display(),
        ytdlp_log.display(),
    );
    std::fs::write(&mock_ytdlp, ytdlp_script).expect("write mock yt-dlp");
    std::fs::set_permissions(&mock_ytdlp, std::fs::Permissions::from_mode(0o755))
        .expect("chmod mock yt-dlp");

    // 1a. Manual proxy -> env vars set, `--proxy` NEVER leaked on CLI, `--max-filesize 256M` present
    let manual = ProxyPolicy::manual("socks5h://127.0.0.1:9050", "localhost,127.0.0.1");
    let dl_manual = download_with_yt_dlp_blocking_with_proxy(
        &mock_ytdlp.to_string_lossy(),
        "https://x.com/rustlang/status/42",
        None,
        None,
        None,
        Some(&data_dir),
        false,
        true,
        &manual,
    )
    .expect("yt-dlp manual proxy download must succeed");
    assert_eq!(dl_manual.extension, "mp4");
    let args_manual: Vec<String> = std::fs::read_to_string(&ytdlp_log)
        .expect("read ytdlp log")
        .lines()
        .map(String::from)
        .collect();
    assert!(
        !args_manual.iter().any(|a| a == "--proxy"),
        "Manual mode must pass proxy via env vars rather than CLI --proxy: {args_manual:?}"
    );
    let max_idx = args_manual
        .iter()
        .position(|a| a == "--max-filesize")
        .expect("yt-dlp must pass --max-filesize");
    assert_eq!(args_manual.get(max_idx + 1).map(String::as_str), Some("256M"));
    let ytdlp_env_manual = std::fs::read_to_string(&ytdlp_env_log).expect("read ytdlp env log");
    assert!(ytdlp_env_manual.contains("HTTP_PROXY=socks5h://127.0.0.1:9050\n"));
    assert!(ytdlp_env_manual.contains("HTTPS_PROXY=socks5h://127.0.0.1:9050\n"));
    assert!(ytdlp_env_manual.contains("ALL_PROXY=socks5h://127.0.0.1:9050\n"));
    assert!(ytdlp_env_manual.contains("NO_PROXY=localhost,127.0.0.1\n"));

    // 1b. Direct proxy -> proxy env vars cleared and `--proxy` absent from CLI
    let dl_direct = download_with_yt_dlp_blocking_with_proxy(
        &mock_ytdlp.to_string_lossy(),
        "https://x.com/rustlang/status/42",
        None,
        None,
        None,
        Some(&data_dir),
        false,
        true,
        &ProxyPolicy::direct(),
    )
    .expect("yt-dlp direct proxy download must succeed");
    assert_eq!(dl_direct.extension, "mp4");
    let args_direct: Vec<String> = std::fs::read_to_string(&ytdlp_log)
        .expect("read ytdlp direct log")
        .lines()
        .map(String::from)
        .collect();
    assert!(
        !args_direct.iter().any(|a| a == "--proxy"),
        "Direct mode must not pass --proxy on CLI: {args_direct:?}"
    );
    let ytdlp_env_direct = std::fs::read_to_string(&ytdlp_env_log).expect("read ytdlp direct env");
    assert!(ytdlp_env_direct.contains("HTTP_PROXY=<unset>\n"));
    assert!(ytdlp_env_direct.contains("HTTPS_PROXY=<unset>\n"));
    assert!(ytdlp_env_direct.contains("ALL_PROXY=<unset>\n"));
    assert!(ytdlp_env_direct.contains("NO_PROXY=<unset>\n"));

    // 1c. System proxy -> omits `--proxy`
    let dl_sys = download_with_yt_dlp_blocking_with_proxy(
        &mock_ytdlp.to_string_lossy(),
        "https://x.com/rustlang/status/42",
        None,
        None,
        None,
        Some(&data_dir),
        false,
        true,
        &ProxyPolicy::system(),
    )
    .expect("yt-dlp system proxy download must succeed");
    assert_eq!(dl_sys.extension, "mp4");
    let args_sys: Vec<String> = std::fs::read_to_string(&ytdlp_log)
        .expect("read ytdlp system log")
        .lines()
        .map(String::from)
        .collect();
    assert!(
        !args_sys.iter().any(|a| a == "--proxy"),
        "System mode must omit --proxy from yt-dlp, got: {args_sys:?}"
    );

    // 2. Mock external media player script that records proxy env vars and `-- <target>` separator.
    let player_log = sandbox.join("player_env.log");
    let mock_player = sandbox.join("mock_player_proxy.sh");
    let player_script = format!(
        "#!/bin/sh\nprintf 'HTTP_PROXY=%s\\nHTTPS_PROXY=%s\\nALL_PROXY=%s\\nNO_PROXY=%s\\nARG1=%s\\nTARGET=%s\\n' \"${{HTTP_PROXY:-<unset>}}\" \"${{HTTPS_PROXY:-<unset>}}\" \"${{ALL_PROXY:-<unset>}}\" \"${{NO_PROXY:-<unset>}}\" \"$1\" \"$2\" > \"{}\"\n",
        player_log.display(),
    );
    std::fs::write(&mock_player, player_script).expect("write mock player");
    std::fs::set_permissions(&mock_player, std::fs::Permissions::from_mode(0o755))
        .expect("chmod mock player");

    // 2a. Manual proxy on remote URL sets HTTP_PROXY/HTTPS_PROXY/ALL_PROXY/NO_PROXY
    let player_manual = ExternalMediaPlayer::with_command(mock_player.to_string_lossy())
        .with_proxy_policy(ProxyPolicy::manual(
            "http://127.0.0.1:8080",
            "localhost,127.0.0.1",
        ));
    player_manual
        .play_url("https://example.test/video.mp4", true)
        .expect("play_url manual");
    let env_manual = std::fs::read_to_string(&player_log).expect("read player manual env");
    assert!(env_manual.contains("HTTP_PROXY=http://127.0.0.1:8080\n"));
    assert!(env_manual.contains("HTTPS_PROXY=http://127.0.0.1:8080\n"));
    assert!(env_manual.contains("ALL_PROXY=http://127.0.0.1:8080\n"));
    assert!(env_manual.contains("NO_PROXY=localhost,127.0.0.1\n"));
    assert!(env_manual.contains("ARG1=--\n"));
    assert!(env_manual.contains("TARGET=https://example.test/video.mp4\n"));

    // 2b. Direct proxy on remote URL clears HTTP_PROXY/HTTPS_PROXY/ALL_PROXY/NO_PROXY
    let player_direct = ExternalMediaPlayer::with_command(mock_player.to_string_lossy())
        .with_proxy_policy(ProxyPolicy::direct());
    player_direct
        .play_url("https://example.test/video.mp4", true)
        .expect("play_url direct");
    let env_direct = std::fs::read_to_string(&player_log).expect("read player direct env");
    assert!(env_direct.contains("HTTP_PROXY=<unset>\n"));
    assert!(env_direct.contains("HTTPS_PROXY=<unset>\n"));
    assert!(env_direct.contains("ALL_PROXY=<unset>\n"));
    assert!(env_direct.contains("NO_PROXY=<unset>\n"));
}
