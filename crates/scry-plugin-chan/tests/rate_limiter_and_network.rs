use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use scry_plugin_chan::model::api::endpoint::ChanSite;
use scry_plugin_chan::model::api::{RateLimitConfig, RateLimitOrigin, RequestPriority};
use scry_plugin_chan::model::archive_store::VALID_1X1_JPEG;
use scry_plugin_chan::model::repository::ChanRepository;
use scry_plugin_chan::model::settings::TestSandbox;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn read_http_request_head(stream: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 512];
    loop {
        match stream.read(&mut chunk).await {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 8192 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn parse_request_path(req: &str) -> String {
    req.lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string()
}

fn minimal_thread_json(thread_no: u64) -> String {
    format!(
        r#"{{"posts":[{{"no":{thread_no},"resto":0,"time":1710000000,"name":"Anonymous","com":"Thread {thread_no}"}}]}}"#
    )
}

#[tokio::test]
async fn test_api_spacing_bucket_paces_json_while_media_downloads_run_concurrently() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://{}", addr);

    let active_media = Arc::new(AtomicUsize::new(0));
    let peak_media = Arc::new(AtomicUsize::new(0));
    let active_media_srv = Arc::clone(&active_media);
    let peak_media_srv = Arc::clone(&peak_media);

    let server_task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let active_m = Arc::clone(&active_media_srv);
            let peak_m = Arc::clone(&peak_media_srv);
            tokio::spawn(async move {
                let req = read_http_request_head(&mut socket).await;
                let path = parse_request_path(&req);
                if path.ends_with(".json") {
                    let t_no = path
                        .trim_end_matches(".json")
                        .rsplit('/')
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(100);
                    let body = minimal_thread_json(t_no);
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                } else {
                    let cur = active_m.fetch_add(1, Ordering::SeqCst) + 1;
                    peak_m.fetch_max(cur, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(90)).await;
                    active_m.fetch_sub(1, Ordering::SeqCst);
                    let body = VALID_1X1_JPEG;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(body).await;
                }
            });
        }
    });

    let sandbox = TestSandbox::new("rate_limit_api_vs_media");
    let site = ChanSite::custom("loopback", &base_url, &base_url, &base_url);
    let repo = ChanRepository::with_rate_limits(
        site,
        RateLimitConfig {
            enforce_rate_limits: true,
            chan_api_min_interval_ms: 160,
            chan_media_max_concurrent: 3,
            archive_api_min_interval_ms: 200,
            archive_media_max_concurrent: 2,
            ..RateLimitConfig::default()
        },
        &sandbox,
    );
    let priv_repo = repo.scoped(true);
    let pub_repo = repo.scoped(false);

    // 1. Three distinct API JSON thread fetches must be spaced by >= 160ms each (>= 300ms total for 3 requests)
    let api_start = tokio::time::Instant::now();
    let (r1, r2, r3) = tokio::join!(
        priv_repo.fetch_thread_raw("g", 500_001),
        priv_repo.fetch_thread_raw("g", 500_002),
        priv_repo.fetch_thread_raw("g", 500_003),
    );
    assert!(r1.is_ok() && r2.is_ok() && r3.is_ok());
    let api_elapsed = api_start.elapsed();
    assert!(
        api_elapsed >= Duration::from_millis(300),
        "3 ChanSite JSON requests with 160ms min interval must take >= 300ms, got {:?}",
        api_elapsed
    );

    // 2. Six concurrent media downloads must NOT serialize at 160ms*6, AND must cap concurrency at chan_media_max_concurrent (3)
    let media_start = tokio::time::Instant::now();
    let mut media_handles = Vec::new();
    for i in 0..6_u64 {
        let c = pub_repo.clone();
        let fname = format!("{}s.jpg", 900_000 + i);
        let url = c.site().thumbnail_url("g", 900_000 + i);
        media_handles.push(tokio::spawn(async move {
            c.download_and_save_thumbnail("g", 500_001, 1_710_000_000, &url, &fname)
                .await
        }));
    }
    for h in media_handles {
        h.await
            .expect("join media task")
            .expect("media download ok");
    }
    let media_elapsed = media_start.elapsed();
    let observed_peak = peak_media.load(Ordering::SeqCst);

    // 2 batches of 3 * 90ms ~= 180-260ms, well below 6 * 160ms = 960ms serial API spacing!
    assert!(
        (2..=3).contains(&observed_peak),
        "Expected concurrent media downloads capped at 3 (peak in [2, 3]), observed peak={observed_peak}"
    );
    assert!(
        media_elapsed < Duration::from_millis(600),
        "6 media downloads (90ms each, concurrency 3) must not serialize behind API spacing, took {:?}",
        media_elapsed
    );

    // Verify ChanRepository delegates directly to scry_runtime::EndpointRateLimiter,
    // shares scry_runtime::RequestPriority, and deletes the legacy shadow rate_limiter.rs
    let shared_limiter: &scry_runtime::EndpointRateLimiter = repo.rate_limiter();
    let prio: scry_runtime::RequestPriority = RequestPriority::Interactive;
    assert_eq!(prio, scry_runtime::RequestPriority::Interactive);
    assert_eq!(
        shared_limiter
            .config()
            .bucket_for(&RateLimitOrigin::ChanSite.bucket_key())
            .min_interval,
        Duration::from_millis(160)
    );
    assert!(
        !std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/model/api/rate_limiter.rs")
            .exists(),
        "ChanPlugin shadow rate_limiter.rs must be deleted outright"
    );

    server_task.abort();
}

#[tokio::test]
async fn test_interactive_lane_preempts_queued_background_requests_and_archive_buckets_isolate_domains() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://{}", addr);

    let arrival_order: Arc<std::sync::Mutex<Vec<String>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let arrival_srv = Arc::clone(&arrival_order);

    let server_task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let order = Arc::clone(&arrival_srv);
            tokio::spawn(async move {
                let req = read_http_request_head(&mut socket).await;
                let path = parse_request_path(&req);
                order.lock().expect("lock order").push(path.clone());
                let t_no = path
                    .trim_end_matches(".json")
                    .rsplit('/')
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(100);
                let body = minimal_thread_json(t_no);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });

    let sandbox = TestSandbox::new("interactive_lane_preempts");
    let site = ChanSite::custom("loopback", &base_url, &base_url, &base_url);
    let repo = ChanRepository::with_rate_limits(
        site,
        RateLimitConfig {
            enforce_rate_limits: true,
            chan_api_min_interval_ms: 180,
            chan_media_max_concurrent: 6,
            archive_api_min_interval_ms: 220,
            archive_media_max_concurrent: 3,
            ..RateLimitConfig::default()
        },
        &sandbox,
    );
    let client = repo.scoped(true);

    // 1. Consume initial ChanSite token
    client
        .fetch_thread_raw("g", 600_000)
        .await
        .expect("initial thread");

    // 2. Queue two Background fetches first, then an Interactive fetch while bucket is cooling down
    let c_bg1 = client.clone();
    let bg1 = tokio::spawn(async move {
        c_bg1
            .fetch_thread_with_priority_raw("g", 600_001, RequestPriority::Background)
            .await
    });
    let c_bg2 = client.clone();
    let bg2 = tokio::spawn(async move {
        c_bg2
            .fetch_thread_with_priority_raw("g", 600_002, RequestPriority::Background)
            .await
    });
    tokio::time::sleep(Duration::from_millis(30)).await;

    let c_fg = client.clone();
    let fg = tokio::spawn(async move { c_fg.fetch_thread_raw("g", 600_009).await });

    fg.await.expect("join fg").expect("fg ok");
    bg1.await.expect("join bg1").expect("bg1 ok");
    bg2.await.expect("join bg2").expect("bg2 ok");

    let recorded = arrival_order.lock().expect("lock order").clone();
    assert_eq!(
        recorded,
        vec![
            "/g/thread/600000.json",
            "/g/thread/600009.json",
            "/g/thread/600001.json",
            "/g/thread/600002.json",
        ],
        "Interactive request 600009 must jump ahead of queued Background requests 600001 and 600002"
    );

    // 3. ExternalArchive domain buckets allow burst of 2 and isolate distinct archive domains
    let arch_a = RateLimitOrigin::external_archive("desuarchive.test");
    let arch_b = RateLimitOrigin::external_archive("fourplebs.test");

    let burst_start = tokio::time::Instant::now();
    let _ = client
        .send_conditional_get_with_origin(
            &arch_a,
            &format!("{base_url}/arch_a/1.json"),
            None,
            RequestPriority::Interactive,
        )
        .await;
    let _ = client
        .send_conditional_get_with_origin(
            &arch_a,
            &format!("{base_url}/arch_a/2.json"),
            None,
            RequestPriority::Interactive,
        )
        .await;
    assert!(
        burst_start.elapsed() < Duration::from_millis(100),
        "ExternalArchive burst=2 must allow 2 immediate requests without spacing delay"
    );

    // While arch_a's 3rd request must wait ~220ms, arch_b's 1st request is completely unblocked
    let third_a_client = client.clone();
    let url_a3 = format!("{base_url}/arch_a/3.json");
    let arch_a_cloned = arch_a.clone();
    let t_third = tokio::time::Instant::now();
    let third_a = tokio::spawn(async move {
        third_a_client
            .send_conditional_get_with_origin(
                &arch_a_cloned,
                &url_a3,
                None,
                RequestPriority::Interactive,
            )
            .await
    });

    let b_start = tokio::time::Instant::now();
    let _ = client
        .send_conditional_get_with_origin(
            &arch_b,
            &format!("{base_url}/arch_b/1.json"),
            None,
            RequestPriority::Interactive,
        )
        .await;
    assert!(
        b_start.elapsed() < Duration::from_millis(100),
        "Distinct ExternalArchive domain must not wait on another archive domain's exhausted bucket"
    );

    let _ = third_a.await.expect("join third_a");
    assert!(
        t_third.elapsed() >= Duration::from_millis(180),
        "3rd request on exhausted burst-2 ExternalArchive bucket must wait for archive_api_min_interval_ms"
    );

    server_task.abort();
}

#[tokio::test]
async fn test_concurrent_inflight_thread_requests_coalesce_into_single_http_call() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://{}", addr);

    let hits_777001 = Arc::new(AtomicUsize::new(0));
    let hits_777003 = Arc::new(AtomicUsize::new(0));
    let order: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));

    let h1 = Arc::clone(&hits_777001);
    let h3 = Arc::clone(&hits_777003);
    let ord_srv = Arc::clone(&order);

    let server_task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let h1 = Arc::clone(&h1);
            let h3 = Arc::clone(&h3);
            let ord = Arc::clone(&ord_srv);
            tokio::spawn(async move {
                let req = read_http_request_head(&mut socket).await;
                let path = parse_request_path(&req);
                ord.lock().expect("lock ord").push(path.clone());
                if path == "/g/thread/777001.json" {
                    h1.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(60)).await;
                } else if path == "/g/thread/777003.json" {
                    h3.fetch_add(1, Ordering::SeqCst);
                }
                let t_no = path
                    .trim_end_matches(".json")
                    .rsplit('/')
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(100);
                let body = minimal_thread_json(t_no);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });

    let sandbox = TestSandbox::new("coalesce_inflight_threads");
    let site = ChanSite::custom("loopback", &base_url, &base_url, &base_url);
    let repo = ChanRepository::with_rate_limits(
        site,
        RateLimitConfig {
            enforce_rate_limits: true,
            chan_api_min_interval_ms: 280,
            chan_media_max_concurrent: 6,
            archive_api_min_interval_ms: 200,
            archive_media_max_concurrent: 3,
            ..RateLimitConfig::default()
        },
        &sandbox,
    );
    let priv_repo = repo.scoped(true);

    // 1. Five concurrent callers for ("g", 777001) across cloned handles must hit server ONCE
    let mut handles = Vec::new();
    for _ in 0..5 {
        let c = priv_repo.clone();
        handles.push(tokio::spawn(async move {
            c.fetch_thread_raw("g", 777_001).await
        }));
    }
    for h in handles {
        let t = h.await.expect("join").expect("thread ok");
        assert_eq!(t.posts[0].no, 777_001);
    }
    assert_eq!(
        hits_777001.load(Ordering::SeqCst),
        1,
        "5 concurrent in-flight fetches for /g/777001 must coalesce into 1 HTTP request"
    );

    // 2. An Interactive caller joining a queued Background fetch promotes it ahead of other Background fetches while still coalescing
    order.lock().expect("lock ord").clear();
    let c_bg_other = priv_repo.clone();
    let bg_other = tokio::spawn(async move {
        c_bg_other
            .fetch_thread_with_priority_raw("g", 777_002, RequestPriority::Background)
            .await
    });
    tokio::time::sleep(Duration::from_millis(15)).await;
    let c_bg_target = priv_repo.clone();
    let bg_target = tokio::spawn(async move {
        c_bg_target
            .fetch_thread_with_priority_raw("g", 777_003, RequestPriority::Background)
            .await
    });
    tokio::time::sleep(Duration::from_millis(15)).await;

    let c_fg_join = priv_repo.clone();
    let fg_join = tokio::spawn(async move { c_fg_join.fetch_thread_raw("g", 777_003).await });

    fg_join.await.expect("join fg").expect("fg ok");
    bg_target.await.expect("join bg_target").expect("bg_target ok");
    bg_other.await.expect("join bg_other").expect("bg_other ok");

    assert_eq!(
        hits_777003.load(Ordering::SeqCst),
        1,
        "Interactive caller joining queued Background fetch must still coalesce into 1 HTTP call"
    );
    let seq = order.lock().expect("lock ord").clone();
    assert_eq!(
        seq,
        vec!["/g/thread/777003.json", "/g/thread/777002.json"],
        "Coalesced request 777003 promoted by Interactive caller must fire ahead of Background 777002"
    );

    server_task.abort();
}

#[tokio::test]
async fn test_http_429_and_503_honor_retry_after_and_exponential_backoff_with_single_retry() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://{}", addr);

    let hits: Arc<std::sync::Mutex< std::collections::HashMap<String, usize>>> =
        Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let hits_srv = Arc::clone(&hits);

    let server_task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let hits_map = Arc::clone(&hits_srv);
            tokio::spawn(async move {
                let req = read_http_request_head(&mut socket).await;
                let path = parse_request_path(&req);
                let attempt = {
                    let mut g = hits_map.lock().expect("lock hits");
                    let e = g.entry(path.clone()).or_insert(0);
                    *e += 1;
                    *e
                };

                match (path.as_str(), attempt) {
                    ("/g/thread/888001.json", 1) => {
                        let resp = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                    }
                    ("/g/thread/888002.json", 1) => {
                        let resp = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                    }
                    ("/g/thread/888003.json", _) => {
                        let resp = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                    }
                    ("/g/910001s.jpg", 1) => {
                        let resp = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                    }
                    ("/g/910001s.jpg", _) => {
                        let body = VALID_1X1_JPEG;
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = socket.write_all(header.as_bytes()).await;
                        let _ = socket.write_all(body).await;
                    }
                    _ => {
                        let t_no = path
                            .trim_end_matches(".json")
                            .rsplit('/')
                            .next()
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(100);
                        let body = minimal_thread_json(t_no);
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    }
                }
            });
        }
    });

    let sandbox = TestSandbox::new("http_429_503_backoff");
    let site = ChanSite::custom("loopback", &base_url, &base_url, &base_url);
    let repo = ChanRepository::with_rate_limits(
        site,
        RateLimitConfig {
            enforce_rate_limits: true,
            chan_api_min_interval_ms: 50,
            chan_media_max_concurrent: 6,
            archive_api_min_interval_ms: 50,
            archive_media_max_concurrent: 3,
            ..RateLimitConfig::default()
        },
        &sandbox,
    );
    let priv_repo = repo.scoped(true);
    let pub_repo = repo.scoped(false);

    // 1. JSON 429 with Retry-After: 1 -> waits ~1s and succeeds on single retry
    let t0 = tokio::time::Instant::now();
    let t_888001 = priv_repo
        .fetch_thread_raw("g", 888_001)
        .await
        .expect("429 single retry must recover");
    assert_eq!(t_888001.posts[0].no, 888_001);
    assert!(
        t0.elapsed() >= Duration::from_millis(900),
        "Retry-After: 1 must pause origin for ~1s before retry, elapsed={:?}",
        t0.elapsed()
    );
    assert_eq!(
        hits.lock().expect("hits").get("/g/thread/888001.json"),
        Some(&2)
    );

    // 2. JSON 503 without Retry-After -> bounded exponential backoff + single retry succeeds
    let t1 = tokio::time::Instant::now();
    let t_888002 = priv_repo
        .fetch_thread_raw("g", 888_002)
        .await
        .expect("503 single retry must recover");
    assert_eq!(t_888002.posts[0].no, 888_002);
    assert!(
        t1.elapsed() >= Duration::from_millis(400),
        "503 without Retry-After must apply exponential backoff (>= 400ms), elapsed={:?}",
        t1.elapsed()
    );
    assert_eq!(
        hits.lock().expect("hits").get("/g/thread/888002.json"),
        Some(&2)
    );

    // 3. Persistent 429 on both initial attempt and single retry surfaces an error after 2 total hits
    let persistent_err = priv_repo.fetch_thread_raw("g", 888_003).await;
    assert!(
        persistent_err.is_err(),
        "Persistent 429 after 1 retry must surface Err instead of fabricating fixture thread"
    );
    assert_eq!(
        hits.lock().expect("hits").get("/g/thread/888003.json"),
        Some(&2),
        "Persistent 429 must make exactly 1 initial attempt + 1 retry (2 total hits)"
    );

    // 4. Media CDN 429 with Retry-After: 1 -> waits ~1s, retries once, and saves valid thumbnail
    let m0 = tokio::time::Instant::now();
    let thumb_url = repo.site().thumbnail_url("g", 910_001);
    let media_key = pub_repo
        .download_and_save_thumbnail("g", 888_001, 1_710_000_000, &thumb_url, "910001s.jpg")
        .await
        .expect("thumbnail 429 single retry must recover");
    assert!(pub_repo.is_valid_media(&media_key));
    assert!(
        m0.elapsed() >= Duration::from_millis(900),
        "Media 429 Retry-After: 1 must pause >= 900ms, elapsed={:?}",
        m0.elapsed()
    );
    assert_eq!(hits.lock().expect("hits").get("/g/910001s.jpg"), Some(&2));

    server_task.abort();
}

#[tokio::test]
async fn test_same_thread_10s_poll_guard_bypass_toggle_and_app_settings_persistence() {
    use scry_plugin_chan::ChanCore;
    use scry_plugin_chan::model::settings::AppSettings;

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://{}", addr);

    let hits: Arc<std::sync::Mutex<std::collections::HashMap<String, usize>>> =
        Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let hits_srv = Arc::clone(&hits);

    let server_task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let hits_map = Arc::clone(&hits_srv);
            tokio::spawn(async move {
                let req = read_http_request_head(&mut socket).await;
                let path = parse_request_path(&req);
                let attempt = {
                    let mut g = hits_map.lock().expect("lock hits");
                    let e = g.entry(path.clone()).or_insert(0);
                    *e += 1;
                    *e
                };
                if path == "/g/thread/999009.json" && attempt == 1 {
                    let resp = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = socket.write_all(resp.as_bytes()).await;
                    return;
                }
                let t_no = path
                    .trim_end_matches(".json")
                    .rsplit('/')
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(100);
                let body = minimal_thread_json(t_no);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });

    // 1. Verify AppSettings defaults & JSON wire round-trip for all 5 rate-limiter settings
    let sandbox = TestSandbox::new("poll_guard_and_bypass");
    let default_settings = AppSettings::default();
    assert!(default_settings.enforce_rate_limits);
    assert_eq!(default_settings.chan_api_min_interval_ms, 1050);
    assert_eq!(default_settings.chan_media_max_concurrent, 6);
    assert_eq!(default_settings.archive_api_min_interval_ms, 1500);
    assert_eq!(default_settings.archive_media_max_concurrent, 3);

    let mut custom_settings = AppSettings {
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(
            ChanSite::custom("loopback", &base_url, &base_url, &base_url),
        ),
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 850,
        chan_media_max_concurrent: 4,
        archive_api_min_interval_ms: 2100,
        archive_media_max_concurrent: 2,
        ..AppSettings::default()
    };
    let settings_file = sandbox.path().join("chan_settings.json");
    custom_settings.save_to(&settings_file).expect("save settings");
    let reloaded = AppSettings::load_from(&settings_file).expect("load settings");
    assert!(!reloaded.enforce_rate_limits);
    assert_eq!(reloaded.chan_api_min_interval_ms, 850);
    assert_eq!(reloaded.chan_media_max_concurrent, 4);
    assert_eq!(reloaded.archive_api_min_interval_ms, 2100);
    assert_eq!(reloaded.archive_media_max_concurrent, 2);

    // 2. Enforce mode: repeated Background poll of the SAME (board, thread_no) waits >= 10s,
    //    while fetching a DIFFERENT thread only waits chan_api_min_interval_ms (1050ms)
    custom_settings.enforce_rate_limits = true;
    custom_settings.chan_api_min_interval_ms = 1050;
    let repo = ChanRepository::with_rate_limits(
        custom_settings.default_site_config().clone(),
        custom_settings.rate_limit_config(),
        &sandbox,
    );
    let client = repo.scoped(true);

    let t_start = tokio::time::Instant::now();
    client
        .fetch_thread_raw("g", 999_001)
        .await
        .expect("initial load of 999001");

    // Start repeated Background poll of 999_001 alongside Background fetch of DIFFERENT thread 999_002
    let c_same = client.clone();
    let same_poll = tokio::spawn(async move {
        let _ = c_same
            .fetch_thread_with_priority_raw("g", 999_001, RequestPriority::Background)
            .await
            .expect("second poll 999001");
        tokio::time::Instant::now()
    });

    let c_other = client.clone();
    let other_poll = tokio::spawn(async move {
        let _ = c_other
            .fetch_thread_with_priority_raw("g", 999_002, RequestPriority::Background)
            .await
            .expect("poll 999002");
        tokio::time::Instant::now()
    });

    let other_done = other_poll.await.expect("join other");
    let same_done = same_poll.await.expect("join same");

    let other_elapsed = other_done.duration_since(t_start);
    let same_elapsed = same_done.duration_since(t_start);
    assert!(
        (Duration::from_millis(950)..Duration::from_secs(3)).contains(&other_elapsed),
        "Different thread 999002 must only wait ~1050ms API interval (not 10s), got {:?}",
        other_elapsed
    );
    assert!(
        same_elapsed >= Duration::from_millis(9_900),
        "Repeated Background poll of same thread /g/999001 must enforce >= 10s poll guard, got {:?}",
        same_elapsed
    );

    // 3. Disabling enforce_rate_limits via ChanCore / ChanRepository bypasses client-side 1050ms & 10s delays immediately,
    //    while STILL honoring server 429 Retry-After: 2!
    let mut core = ChanCore::with_settings(custom_settings.clone());
    assert!(core.repo.rate_limit_config().enforce_rate_limits);
    core.settings.enforce_rate_limits = false;
    repo.apply_rate_limits(core.settings.rate_limit_config());

    let bypass_start = tokio::time::Instant::now();
    client
        .fetch_thread_raw("g", 999_003)
        .await
        .expect("bypass 1");
    client
        .fetch_thread_with_priority_raw("g", 999_003, RequestPriority::Background)
        .await
        .expect("bypass same-thread poll");
    client
        .fetch_thread_raw("g", 999_004)
        .await
        .expect("bypass 3");
    assert!(
        bypass_start.elapsed() < Duration::from_millis(200),
        "enforce_rate_limits = false must bypass client-side spacing & 10s poll delays immediately, got {:?}",
        bypass_start.elapsed()
    );

    let retry_start = tokio::time::Instant::now();
    client
        .fetch_thread_raw("g", 999_009)
        .await
        .expect("429 retry under bypass");
    assert!(
        retry_start.elapsed() >= Duration::from_millis(1_900),
        "Server 429 Retry-After: 2 must STILL be honored even when enforce_rate_limits = false, got {:?}",
        retry_start.elapsed()
    );

    server_task.abort();
}
