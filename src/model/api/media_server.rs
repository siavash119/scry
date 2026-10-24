use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static MEDIA_SERVER_PORT: OnceLock<u16> = OnceLock::new();

/// Starts the in-process local HTTP streaming server on 127.0.0.1 (random available port)
/// if it is not already running, and returns the assigned port.
pub fn ensure_media_server_started() -> u16 {
    *MEDIA_SERVER_PORT.get_or_init(|| {
        let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
            .expect("Failed to bind local media server to 127.0.0.1");
        let port = std_listener.local_addr().unwrap().port();

        std::thread::Builder::new()
            .name("rschan-media-server".to_string())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .expect("Failed to build media server runtime");

                rt.block_on(async move {
                    std_listener.set_nonblocking(true).expect("Failed to set nonblocking");
                    let listener = TcpListener::from_std(std_listener)
                        .expect("Failed to convert TcpListener to Tokio");

                    while let Ok((socket, _remote_addr)) = listener.accept().await {
                        let _ = socket.set_nodelay(true);
                        tokio::spawn(async move {
                            let _ = handle_connection(socket).await;
                        });
                    }
                });
            })
            .expect("Failed to spawn media server thread");

        port
    })
}

/// Returns the port of the local media server, starting it if necessary.
pub fn get_media_server_port() -> u16 {
    ensure_media_server_started()
}

/// Converts a local archive:// URL or local filesystem path to an HTTP streaming URL
/// served by the in-process media server (e.g. `http://127.0.0.1:{port}/file/...`).
pub fn to_media_stream_url(url_or_path: &str) -> String {
    let port = get_media_server_port();
    if let Some(rest) = url_or_path.strip_prefix("archive://file") {
        format!("http://127.0.0.1:{}/file{}", port, rest)
    } else if let Some(rest) = url_or_path.strip_prefix("archive://localhost") {
        format!("http://127.0.0.1:{}/file{}", port, rest)
    } else if let Some(rest) = url_or_path.strip_prefix("archive://") {
        format!("http://127.0.0.1:{}/file/{}", port, rest.trim_start_matches('/'))
    } else if url_or_path.starts_with('/') {
        format!("http://127.0.0.1:{}/file{}", port, url_or_path)
    } else {
        url_or_path.to_string()
    }
}

/// Decodes standard percent-encoded URL string.
fn url_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len()
            && let Ok(val) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(val);
                i += 3;
                continue;
            }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn get_media_mime_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

fn parse_range(range_header: &str, total_len: u64) -> Option<(u64, u64)> {
    let spec = range_header.strip_prefix("bytes=")?;
    if let Some(suffix) = spec.strip_prefix('-') {
        let suffix_len: u64 = suffix.parse::<u64>().ok()?;
        let start = total_len.saturating_sub(suffix_len);
        let end = total_len.saturating_sub(1);
        Some((start, end))
    } else {
        let mut parts = spec.split('-');
        let start_str = parts.next()?;
        let end_str = parts.next().unwrap_or("");
        let start: u64 = start_str.parse::<u64>().ok()?;
        let end: u64 = if end_str.is_empty() {
            total_len.saturating_sub(1)
        } else {
            let parsed_end = end_str.parse::<u64>().ok()?;
            parsed_end.min(total_len.saturating_sub(1))
        };
        if start <= end && start < total_len {
            Some((start, end))
        } else {
            None
        }
    }
}

async fn handle_connection(mut socket: TcpStream) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut buf = vec![0u8; 8192];

    loop {
        // Read with 60s idle keep-alive timeout
        let read_res = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            socket.read(&mut buf),
        ).await;

        let n = match read_res {
            Ok(Ok(0)) => break, // Client closed connection cleanly
            Ok(Ok(n)) => n,
            _ => break, // Socket error or timeout
        };

        let req_str = String::from_utf8_lossy(&buf[..n]);
        let mut lines = req_str.lines();
        let req_line = match lines.next() {
            Some(l) => l,
            None => break,
        };

        let mut parts = req_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let raw_uri = parts.next().unwrap_or("");

        if method == "OPTIONS" {
            println!("[MEDIA SERVER REQ] OPTIONS {}", raw_uri);
            let resp = "HTTP/1.1 204 No Content\r\n\
                        Access-Control-Allow-Origin: *\r\n\
                        Access-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
                        Access-Control-Allow-Headers: *\r\n\
                        Connection: keep-alive\r\n\r\n";
            if socket.write_all(resp.as_bytes()).await.is_err() {
                break;
            }
            println!("[MEDIA SERVER RES] OPTIONS {} -> 204 No Content", raw_uri);
            continue;
        }

        if method != "GET" && method != "HEAD" {
            println!("[MEDIA SERVER REQ] {} {}", method, raw_uri);
            let resp = "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = socket.write_all(resp.as_bytes()).await;
            println!("[MEDIA SERVER RES] {} {} -> 405 Method Not Allowed", method, raw_uri);
            break;
        }

        // Extract path without query parameters
        let path_part = raw_uri.split('?').next().unwrap_or(raw_uri);
        let decoded_path = url_decode(path_part);

        // Strip /file or /file/ prefix if present
        let file_path_str = decoded_path
            .strip_prefix("/file")
            .unwrap_or(&decoded_path);
        let file_path = PathBuf::from(file_path_str);

        // Check Range header
        let mut range_val: Option<String> = None;
        for line in lines {
            if line.is_empty() {
                break;
            }
            if let Some(idx) = line.find(':') {
                let key = line[..idx].trim();
                if key.eq_ignore_ascii_case("range") {
                    range_val = Some(line[idx + 1..].trim().to_string());
                    break;
                }
            }
        }

        let range_info = range_val.as_ref().map(|r| format!(" (Range: {})", r)).unwrap_or_default();
        println!("[MEDIA SERVER REQ] {} {}{}", method, raw_uri, range_info);

        // Check if the file exists on disk and is a real media file
        if file_path.exists() && crate::model::api::client::is_real_media_file(&file_path) {
            let Ok(metadata) = tokio::fs::metadata(&file_path).await else {
                break;
            };
            let total_len = metadata.len();
            let mime = get_media_mime_type(&file_path);
            let modified = metadata.modified().ok();
            let last_modified_str = modified
                .map(httpdate::fmt_http_date)
                .unwrap_or_else(|| "Thu, 01 Jan 1970 00:00:00 GMT".to_string());
            let mod_secs = modified
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let etag = format!("\"{:x}-{:x}\"", total_len, mod_secs);

            if let Some(ref r_header) = range_val
                && let Some((start, end)) = parse_range(r_header, total_len)
            {
                let content_len = end - start + 1;
                let headers = format!(
                    "HTTP/1.1 206 Partial Content\r\n\
                     Content-Type: {}\r\n\
                     Content-Length: {}\r\n\
                     Content-Range: bytes {}-{}/{}\r\n\
                     Accept-Ranges: bytes\r\n\
                     Cache-Control: public, max-age=31536000, immutable\r\n\
                     ETag: {}\r\n\
                     Last-Modified: {}\r\n\
                     Access-Control-Allow-Origin: *\r\n\
                     Access-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
                     Access-Control-Allow-Headers: *\r\n\
                     Connection: keep-alive\r\n\
                     Keep-Alive: timeout=60, max=1000\r\n\r\n",
                    mime, content_len, start, end, total_len, etag, last_modified_str
                );
                if socket.write_all(headers.as_bytes()).await.is_err() {
                    break;
                }

                if method == "GET"
                    && let Ok(mut file) = tokio::fs::File::open(&file_path).await
                        && file.seek(std::io::SeekFrom::Start(start)).await.is_ok()
                    {
                        use tokio::io::AsyncReadExt;
                        let mut reader = file.take(content_len);
                        let mut chunk_buf = vec![0u8; 524288];
                        loop {
                            match reader.read(&mut chunk_buf).await {
                                Ok(0) => break,
                                Ok(n) => {
                                    if socket.write_all(&chunk_buf[..n]).await.is_err() {
                                        break;
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                    }
                let _ = socket.flush().await;
                println!("[MEDIA SERVER RES] {} {} -> 206 Partial Content (bytes {}-{}/{})", method, raw_uri, start, end, total_len);
                continue;
            }

            let headers = format!(
                "HTTP/1.1 200 OK\r\n\
                 Content-Type: {}\r\n\
                 Content-Length: {}\r\n\
                 Accept-Ranges: bytes\r\n\
                 Cache-Control: public, max-age=31536000, immutable\r\n\
                 ETag: {}\r\n\
                 Last-Modified: {}\r\n\
                 Access-Control-Allow-Origin: *\r\n\
                 Access-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
                 Access-Control-Allow-Headers: *\r\n\
                 Connection: keep-alive\r\n\
                 Keep-Alive: timeout=60, max=1000\r\n\r\n",
                mime, total_len, etag, last_modified_str
            );
            if socket.write_all(headers.as_bytes()).await.is_err() {
                break;
            }

            if method == "GET"
                && let Ok(mut file) = tokio::fs::File::open(&file_path).await
            {
                use tokio::io::AsyncReadExt;
                let mut chunk_buf = vec![0u8; 65536];
                loop {
                    match file.read(&mut chunk_buf).await {
                        Ok(0) => break,
                        Ok(n) => {
                            if socket.write_all(&chunk_buf[..n]).await.is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
            let _ = socket.flush().await;
            println!("[MEDIA SERVER RES] {} {} -> 200 OK ({} bytes)", method, raw_uri, total_len);
            continue;
        }

        // File not on disk yet: If it's a 4chan media file, redirect to remote CDN while initiating background download
        if let Some((board, fname)) = crate::model::api::client::extract_board_and_media_name(&file_path) {
            crate::model::api::client::spawn_background_media_download(&board, &fname, &file_path);
            let redirect_url = format!("https://i.4cdn.org/{}/{}", board, fname);
            let headers = format!(
                "HTTP/1.1 302 Found\r\n\
                 Location: {}\r\n\
                 Access-Control-Allow-Origin: *\r\n\
                 Content-Length: 0\r\n\
                 Connection: close\r\n\r\n",
                redirect_url
            );
            let _ = socket.write_all(headers.as_bytes()).await;
            println!("[MEDIA SERVER RES] {} {} -> 302 Found -> {}", method, raw_uri, redirect_url);
            break;
        }

        // Otherwise 404
        let not_found = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = socket.write_all(not_found.as_bytes()).await;
        println!("[MEDIA SERVER RES] {} {} -> 404 Not Found", method, raw_uri);
        break;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_media_server_lifecycle_and_port() {
        let port = ensure_media_server_started();
        assert!(port > 0, "Media server port must be valid non-zero port");
        assert_eq!(get_media_server_port(), port);
    }

    #[tokio::test]
    async fn test_to_media_stream_url_formatting() {
        let port = ensure_media_server_started();
        let archive_url = "archive://file/tmp/test.mp4";
        let stream_url = to_media_stream_url(archive_url);
        assert_eq!(stream_url, format!("http://127.0.0.1:{}/file/tmp/test.mp4", port));

        let local_path = "/tmp/test.webm";
        let stream_url2 = to_media_stream_url(local_path);
        assert_eq!(stream_url2, format!("http://127.0.0.1:{}/file/tmp/test.webm", port));

        let remote_url = "https://i.4cdn.org/g/123.mp4";
        assert_eq!(to_media_stream_url(remote_url), remote_url);
    }

    #[tokio::test]
    async fn test_media_server_http_streaming_and_range_requests() {
        let port = ensure_media_server_started();
        let temp_dir = std::env::temp_dir().join(format!("media_srv_test_{}", std::process::id()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        // Write a mock MP4 file (at least 1KB with ftyp header so is_real_media_file passes)
        let mp4_file = temp_dir.join("sample.mp4");
        let mut sample_bytes = vec![0u8; 1024];
        sample_bytes[0..12].copy_from_slice(b"\x00\x00\x00\x18ftypmp42");
        for i in 12..1024 {
            sample_bytes[i] = (i % 256) as u8;
        }
        std::fs::write(&mp4_file, &sample_bytes).unwrap();

        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{}/file{}", port, mp4_file.to_string_lossy());

        // 1. Full GET request (200 OK)
        let resp = client.get(&url).send().await.unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        assert_eq!(resp.headers().get("content-type").unwrap(), "video/mp4");
        assert_eq!(resp.headers().get("accept-ranges").unwrap(), "bytes");
        assert!(resp.headers().contains_key("etag"));
        assert!(resp.headers().contains_key("cache-control"));
        let bytes = resp.bytes().await.unwrap();
        assert_eq!(bytes.len(), 1024);
        assert_eq!(&bytes[..], &sample_bytes[..]);

        // 2. Closed Range request: bytes=0-99
        let resp_range = client.get(&url).header("Range", "bytes=0-99").send().await.unwrap();
        assert_eq!(resp_range.status(), reqwest::StatusCode::PARTIAL_CONTENT);
        assert_eq!(resp_range.headers().get("content-range").unwrap(), "bytes 0-99/1024");
        let range_bytes = resp_range.bytes().await.unwrap();
        assert_eq!(range_bytes.len(), 100);
        assert_eq!(&range_bytes[..], &sample_bytes[0..100]);

        // 3. Open Range request: bytes=500-
        let resp_open = client.get(&url).header("Range", "bytes=500-").send().await.unwrap();
        assert_eq!(resp_open.status(), reqwest::StatusCode::PARTIAL_CONTENT);
        assert_eq!(resp_open.headers().get("content-range").unwrap(), "bytes 500-1023/1024");
        let open_bytes = resp_open.bytes().await.unwrap();
        assert_eq!(open_bytes.len(), 524);
        assert_eq!(&open_bytes[..], &sample_bytes[500..1024]);

        // 4. Suffix Range request: bytes=-50 (last 50 bytes)
        let resp_suffix = client.get(&url).header("Range", "bytes=-50").send().await.unwrap();
        assert_eq!(resp_suffix.status(), reqwest::StatusCode::PARTIAL_CONTENT);
        assert_eq!(resp_suffix.headers().get("content-range").unwrap(), "bytes 974-1023/1024");
        let suffix_bytes = resp_suffix.bytes().await.unwrap();
        assert_eq!(suffix_bytes.len(), 50);
        assert_eq!(&suffix_bytes[..], &sample_bytes[974..1024]);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn test_media_server_404_on_missing_file() {
        let port = ensure_media_server_started();
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{}/file/non_existent_folder_abc/test.mp4", port);
        let resp = client.get(&url).send().await.unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::NOT_FOUND);
    }
}
