use std::sync::{Arc, Mutex};

use base64::Engine as _;
use bough_core::TestSandbox;
use bough_plugin_x::XCookieStore;
use bough_plugin_x::client::endpoints::XEndpoints;
use bough_plugin_x::client::graphql_ops::GraphQlOpsRegistry;
use bough_plugin_x::client::transaction_id::{TransactionBootstrap, XTransactionSigner};
use bough_plugin_x::client::XClient;
use bough_runtime::EndpointRateLimiter;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_loopback_http<F>(handler: F) -> String
where
    F: Fn(&str, &str, &[(String, String)]) -> (u16, Vec<(String, String)>, String)
        + Send
        + Sync
        + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
    let addr = listener.local_addr().expect("local_addr");
    let handler = Arc::new(handler);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let h = Arc::clone(&handler);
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
                let mut lines = raw.split("\r\n");
                let req_line = lines.next().unwrap_or("");
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("GET");
                let path = parts.next().unwrap_or("/");
                let mut headers = Vec::new();
                for line in lines {
                    if line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                    }
                }
                let (status, extra_headers, body) = h(method, path, &headers);
                let reason = match status {
                    200 => "OK",
                    400 => "Bad Request",
                    401 => "Unauthorized",
                    403 => "Forbidden",
                    404 => "Not Found",
                    429 => "Too Many Requests",
                    503 => "Service Unavailable",
                    _ => "OK",
                };
                let mut resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    body.len()
                );
                for (hk, hv) in extra_headers {
                    resp.push_str(&format!("{hk}: {hv}\r\n"));
                }
                resp.push_str("\r\n");
                resp.push_str(&body);
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });
    format!("http://{addr}")
}

#[test]
fn x_transaction_id_matches_independent_hand_computed_bezier_sha256_vector() {
    // Independent known-good test vector derived from first principles:
    // - 48-byte verification key:
    //   key_bytes[5] = 1 -> selects #loading-x-anim-1
    //   row_index = 2, key_bytes[2] = 0 -> selects row 0
    //   key_bytes_indices = [3, 4, 6] with values [8, 8, 10]:
    //     product = 8 * 8 * 10 = 640 -> frame_time = 640.0 -> target_time = 640 / 4096 = 5 / 32 = 0.15625
    // - SVG row 0 integers: [0, 100, 200, 100, 200, 100, 141, 85, 255, 170, 255]
    //   Cubic Bezier: x1 = 85/255 = 1/3, y1 = 1.0, x2 = 170/255 = 2/3, y2 = 1.0
    //   => x(m) === m => m = 5/32 = 0.15625
    //   => y(5/32) = 1 - (27/32)^3 = 13085 / 32768 = 0.399322509765625
    //   => RGB = round([0 + 100*y, 100 + 100*y, 200 - 100*y]) = [40, 140, 160] = "288ca0"
    //   => max_deg = floor(141 * 300 / 255 + 60) = 225.0, deg = 225 * y = 89.8475647 deg
    //   => rounded matrix [cos, -sin, sin, cos] = [0.0, -1.0, 1.0, 0.0] -> "0110" + "00"
    //   => animation_key = "288ca0011000"
    let mut key_bytes = [0x22u8; 48];
    key_bytes[2] = 0; // row_index = 2 -> row 0
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1; // anim frame 1
    key_bytes[6] = 10;

    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let make_svg = |idx: usize, row_str: &str| {
        format!(
            r#"<svg id="loading-x-anim-{idx}"><path d="M 0 0 L 1 1"/><path d="M 10 20 C {row_str}"/></svg>"#
        )
    };
    let html = format!(
        r#"<!doctype html><html><head><meta name="twitter-site-verification" content="{key_b64}"></head><body>{}{}{}{}</body></html>"#,
        make_svg(0, "10 10 10 20 20 20 60 0 0 255 255"),
        make_svg(1, "0 100 200 100 200 100 141 85 255 170 255"),
        make_svg(2, "10 10 10 20 20 20 60 0 0 255 255"),
        make_svg(3, "10 10 10 20 20 20 60 0 0 255 255"),
    );
    let js_bundle = r#"function sign(n){return parseInt(n[2], 16) + parseInt(n[3], 16) + parseInt(n[4], 16) + parseInt(n[6], 16);}"#;

    let bootstrap = TransactionBootstrap::from_html_and_script(&html, js_bundle)
        .expect("parse bootstrap from HTML + JS");
    assert_eq!(bootstrap.animation_key, "288ca0011000");

    let epoch_secs: u64 = 1_682_924_400 + 123_456;
    let mask: u8 = 0x5A;
    let method = "GET";
    let path = "/i/api/graphql/abc123/TweetDetail";
    let token = bootstrap.generate_token_at(method, path, epoch_secs, mask);

    // Independently compute expected token from the specification:
    let now_u32: u32 = 123_456;
    let digest = Sha256::digest(
        format!("{method}!{path}!{now_u32}obfiowerehiring288ca0011000").as_bytes(),
    );
    let mut raw = Vec::with_capacity(70);
    raw.push(mask);
    for b in key_bytes
        .iter()
        .copied()
        .chain(now_u32.to_le_bytes())
        .chain(digest[..16].iter().copied())
        .chain(std::iter::once(3u8))
    {
        raw.push(b ^ mask);
    }
    assert_eq!(raw.len(), 70);
    let expected_token = base64::engine::general_purpose::STANDARD_NO_PAD.encode(&raw);
    assert_eq!(token, expected_token);
}

#[tokio::test]
async fn x_signer_extracts_both_ondemand_16hex_and_x_web_vite_sign_o_bundles_and_self_heals_graphql_ops() {
    let sandbox = TestSandbox::new("x_txid_and_gql_self_heal");

    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let svgs = r#"<svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>"#
        .to_string();

    // 1. Server A: October 2026 `x-web` Vite 2-hop bundle (`entry.js` -> `chunk-mid.js` -> `sign.o-99f.js`)
    let vite_base = spawn_loopback_http({
        let key_b64 = key_b64.clone();
        let svgs = svgs.clone();
        move |_method, path, _headers| match path {
            "/" => (
                200,
                vec![("Content-Type".into(), "text/html".into())],
                format!(
                    r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
                       <script type="module" src="/x-web/client/entry-main.js"></script></head>
                       <body>{svgs}</body></html>"#
                ),
            ),
            "/x-web/client/entry-main.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                r#"import "./chunk-loader.js"; export default function(){}"#.to_string(),
            ),
            "/x-web/client/chunk-loader.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                r#"const load = () => import("/x-web/client/sign.o-99f12a.js");"#.to_string(),
            ),
            "/x-web/client/sign.o-99f12a.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                r#"const f = (k) => [parseInt(k[2], 16), parseInt(k[3], 16), parseInt(k[4], 16), parseInt(k[6], 16)];"#.to_string(),
            ),
            _ => (404, vec![], "not found".to_string()),
        }
    })
    .await;

    let vite_endpoints = XEndpoints::with_loopback_base(&vite_base);
    let vite_signer = XTransactionSigner::new();
    let http = reqwest::Client::new();
    let vite_tok = vite_signer
        .sign_request(&http, &vite_endpoints, "GET", "/i/api/graphql/xyz/TweetDetail")
        .await
        .expect("sign via 2-hop x-web sign.o bundle");
    let decoded_vite = base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(&vite_tok)
        .expect("valid base64 txid");
    assert_eq!(decoded_vite.len(), 70);

    // 2. Server B: Legacy `ondemand.s.<16hex>a.js` + stale GraphQL `queryId` 404 -> bundle refresh -> `graphql_ops_cache.json` + retry 200!
    type RecordedGqlCallList = Vec<(String, Option<String>)>;
    let recorded_gql_calls: Arc<Mutex<RecordedGqlCallList>> = Arc::new(Mutex::new(Vec::new()));
    let recorded_clone = Arc::clone(&recorded_gql_calls);

    let gql_base = spawn_loopback_http(move |_method, path, headers| {
        let path_only = path.split('?').next().unwrap_or(path);
        match path_only {
            "/" | "/i/embed" => (
                200,
                vec![("Content-Type".into(), "text/html".into())],
                format!(
                    r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
                    <script>"ondemand.s":"0123456789abcdef"</script>
                    <script src="/responsive-web/client-web/main.deadbeef.js"></script>
                    <script>window.__INITIAL_STATE__={{"featureSwitch":{{"defaultConfig":{{"fresh_feature_2026":{{"value":true}}}}}}}};</script>
                    </head><body>{svgs}</body></html>"#
                ),
            ),
            "/responsive-web/client-web/ondemand.s.0123456789abcdefa.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                r#"function s(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_string(),
            ),
            "/responsive-web/client-web/main.deadbeef.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                r#"e.exports={queryId:"HealedTweetDetail999",operationName:"TweetDetail",operationType:"query",metadata:{featureSwitches:["fresh_feature_2026"],fieldToggles:["withArticleRichContentState"]}}"#.to_string(),
            ),
            p if p.starts_with("/i/api/graphql/") => {
                let txid = headers
                    .iter()
                    .find(|(k, _)| k == "x-client-transaction-id")
                    .map(|(_, v)| v.clone());
                recorded_clone
                    .lock()
                    .expect("lock")
                    .push((path.to_string(), txid));
                if p.contains("/HealedTweetDetail999/TweetDetail") && path.contains("fresh_feature_2026") {
                    (
                        200,
                        vec![
                            ("Content-Type".into(), "application/json".into()),
                            ("x-rate-limit-limit".into(), "150".into()),
                            ("x-rate-limit-remaining".into(), "149".into()),
                            ("x-rate-limit-reset".into(), "2000000000".into()),
                        ],
                        r#"{"data":{"threaded_conversation_with_injections_v2":{"instructions":[]}}}"#.to_string(),
                    )
                } else {
                    (
                        400,
                        vec![("Content-Type".into(), "application/json".into())],
                        r#"{"errors":[{"message":"The following features cannot be null: fresh_feature_2026"}]}"#.to_string(),
                    )
                }
            }
            _ => (404, vec![], "not found".to_string()),
        }
    })
    .await;

    let cookie_store = XCookieStore::in_memory();
    cookie_store.import_from_raw_str(
        "Cookie: auth_token=tok_abc123; ct0=csrf_xyz789",
        false,
    );

    let cache_path = sandbox.join("plugins/x/graphql_ops_cache.json");
    let ops_registry = GraphQlOpsRegistry::load_or_default(Some(cache_path.clone()));
    let client = XClient::new(
        XEndpoints::with_loopback_base(&gql_base),
        cookie_store,
        ops_registry,
        EndpointRateLimiter::default(),
    );

    let json = client
        .graphql_get(
            "TweetDetail",
            serde_json::json!({"focalTweetId": "123"}),
            false,
            true,
        )
        .await
        .expect("TweetDetail should self-heal queryId + features on 400 and succeed");

    assert!(json.get("data").is_some());
    assert!(
        cache_path.is_file(),
        "graphql_ops_cache.json must be written into plugin_data_dir on refresh"
    );

    let calls = recorded_gql_calls.lock().expect("lock");
    assert_eq!(calls.len(), 2, "expected initial stale call + 1 healed retry");
    assert!(calls[0].1.as_deref().is_some_and(|t| !t.is_empty()), "first call must carry x-client-transaction-id");
    assert!(calls[1].0.starts_with("/i/api/graphql/HealedTweetDetail999/TweetDetail"));
    assert!(calls[1].1.as_deref().is_some_and(|t| !t.is_empty()), "retry call must carry x-client-transaction-id");
}

#[tokio::test]
async fn graphql_get_400_with_error_226_326_32_trips_circuit_breaker_without_bundle_refresh_and_trends_cloudflare_trips_breaker() {
    use bough_core::AuthRecoveryKind;
    use bough_plugin_x::client::XClientError;
    use bough_plugin_x::client::trends::{fetch_available_trend_locations, fetch_place_trends};

    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let svgs = r#"<svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>"#
        .to_string();

    for (code, expected_kind) in [
        (226_i64, AuthRecoveryKind::AccountLocked),
        (326_i64, AuthRecoveryKind::AccountLocked),
        (32_i64, AuthRecoveryKind::MissingSession),
    ] {
        let bundle_refresh_hits = Arc::new(Mutex::new(0usize));
        let gql_hits = Arc::new(Mutex::new(0usize));
        let bundle_c = Arc::clone(&bundle_refresh_hits);
        let gql_c = Arc::clone(&gql_hits);
        let key_c = key_b64.clone();
        let svgs_c = svgs.clone();

        let base = spawn_loopback_http(move |_method, path, _headers| {
            let p = path.split('?').next().unwrap_or(path);
            match p {
                "/" | "/i/embed" => (
                    200,
                    vec![("Content-Type".into(), "text/html".into())],
                    format!(
                        r#"<html><head><meta name="twitter-site-verification" content="{key_c}">
                        <script>"ondemand.s":"0123456789abcdef"</script>
                        <script src="/responsive-web/client-web/main.deadbeef.js"></script>
                        </head><body>{svgs_c}</body></html>"#
                    ),
                ),
                "/responsive-web/client-web/ondemand.s.0123456789abcdefa.js" => (
                    200,
                    vec![("Content-Type".into(), "application/javascript".into())],
                    r#"function s(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_string(),
                ),
                "/responsive-web/client-web/main.deadbeef.js" => {
                    *bundle_c.lock().expect("lock") += 1;
                    (
                        200,
                        vec![("Content-Type".into(), "application/javascript".into())],
                        r#"e.exports={queryId:"ShouldNotFetch",operationName:"HomeLatestTimeline",operationType:"query",metadata:{featureSwitches:[],fieldToggles:[]}}"#.to_string(),
                    )
                }
                _ if p.starts_with("/i/api/graphql/") => {
                    *gql_c.lock().expect("lock") += 1;
                    (
                        400,
                        vec![("Content-Type".into(), "application/json".into())],
                        serde_json::json!({"errors":[{"code": code, "message": "Auth/Automated block"}]}).to_string(),
                    )
                }
                _ => (404, vec![], "not found".to_string()),
            }
        })
        .await;

        let cookies = XCookieStore::in_memory();
        cookies.import_from_raw_str("Cookie: auth_token=tok_get; ct0=csrf_get", false);
        let client = XClient::new(
            XEndpoints::with_loopback_base(&base),
            cookies,
            GraphQlOpsRegistry::default(),
            EndpointRateLimiter::default(),
        );

        let err = client
            .graphql_get("HomeLatestTimeline", serde_json::json!({"count": 20}), false, true)
            .await
            .expect_err("HTTP 400 with error code must fail");
        assert_eq!(
            client.tripped_recovery_kind(),
            Some(expected_kind),
            "graphql_get HTTP 400 with code {code} must trip circuit breaker, got err={err:?}"
        );
        assert_eq!(
            *bundle_refresh_hits.lock().expect("lock"),
            0,
            "graphql_get HTTP 400 with code {code} must NOT trigger web bundle refresh"
        );
        assert_eq!(
            *gql_hits.lock().expect("lock"),
            1,
            "graphql_get HTTP 400 with code {code} must NOT retry"
        );
    }

    // Trends Cloudflare challenge must also trip the circuit breaker and halt subsequent trends calls!
    let trends_hits = Arc::new(Mutex::new(0usize));
    let trends_c = Arc::clone(&trends_hits);
    let cf_base = spawn_loopback_http(move |_method, path, _headers| {
        let p = path.split('?').next().unwrap_or(path);
        if p.starts_with("/1.1/trends/") {
            *trends_c.lock().expect("lock") += 1;
            return (
                403,
                vec![("Content-Type".into(), "text/html".into())],
                r#"<html><head><title>Just a moment...</title></head><body>/cdn-cgi/challenge-platform/</body></html>"#.to_string(),
            );
        }
        (404, vec![], "not found".to_string())
    })
    .await;

    let cf_client = XClient::new(
        XEndpoints::with_loopback_base(&cf_base),
        XCookieStore::in_memory(),
        GraphQlOpsRegistry::default(),
        EndpointRateLimiter::default(),
    );
    let place_err = fetch_place_trends(&cf_client, 1)
        .await
        .expect_err("Cloudflare challenge on trends/place.json must error");
    assert!(matches!(place_err, XClientError::CloudflareChallenge { .. }));
    assert_eq!(
        cf_client.tripped_recovery_kind(),
        Some(AuthRecoveryKind::CloudflareChallenge),
        "Cloudflare challenge in trends.rs must trip circuit breaker"
    );
    let second_err = fetch_available_trend_locations(&cf_client, None, true)
        .await
        .expect_err("subsequent trends call must halt on tripped circuit breaker");
    assert!(
        matches!(
            second_err,
            XClientError::CircuitBreakerHalted {
                kind: AuthRecoveryKind::CloudflareChallenge
            }
        ),
        "expected CircuitBreakerHalted, got {second_err:?}"
    );
    assert_eq!(
        *trends_hits.lock().expect("lock"),
        1,
        "tripped circuit breaker must prevent subsequent trends HTTP requests"
    );
}
