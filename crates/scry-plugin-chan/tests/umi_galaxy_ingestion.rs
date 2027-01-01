use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use scry_core::TestSandbox;
use scry_plugin_chan::model::api::endpoint::{ChanDialect, ChanSite, SiteId};
use scry_plugin_chan::model::api::external_archive::{
    ExternalArchiveKind, ExternalArchiveProvider,
};
use scry_plugin_chan::model::api::{RateLimitConfig, RequestPriority};
use scry_plugin_chan::model::archive_store::{ArchiveStore, VALID_1X1_WEBP};
use scry_plugin_chan::model::db::ArchiveDatabase;
use scry_plugin_chan::model::repository::ChanRepository;
use scry_plugin_chan::model::settings::AppSettings;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Default)]
struct UmiServerState {
    requests: Vec<(String, Option<String>)>,
    not_modified_hits: usize,
    thread_3721_soft_404: bool,
}

fn minimal_valid_mp4_bytes() -> Vec<u8> {
    // Valid ISO-BMFF ftyp header recognized by sniff_media_format / ArchiveStore::check_magic_bytes_slice
    let mut bytes = Vec::with_capacity(32);
    bytes.extend_from_slice(&24u32.to_be_bytes());
    bytes.extend_from_slice(b"ftypisom");
    bytes.extend_from_slice(&[0, 0, 2, 0]);
    bytes.extend_from_slice(b"isomiso2");
    bytes
}

#[tokio::test]
async fn test_umi_galaxy_loopback_boards_index_catalog_overboard_thread_304_soft404_media_and_private() {
    let exact_lm = "Fri, 01 Jan 2027 18:22:14 GMT";
    let state = Arc::new(Mutex::new(UmiServerState::default()));
    let foolfuuka_hits = Arc::new(AtomicBool::new(false));

    // Loopback FoolFuuka archive server: MUST receive ZERO hits for UmiGalaxy!
    let ff_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ff_addr = ff_listener.local_addr().unwrap();
    let ff_hits_bg = Arc::clone(&foolfuuka_hits);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = ff_listener.accept().await {
            ff_hits_bg.store(true, Ordering::SeqCst);
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf).await;
            let _ = stream
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                .await;
        }
    });

    // Loopback Umi Galaxy Lite SSR + Media server
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://127.0.0.1:{}", addr.port());
    let base_for_server = base_url.clone();
    let state_bg = Arc::clone(&state);
    let mp4_bytes = minimal_valid_mp4_bytes();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let state_req = Arc::clone(&state_bg);
            let media_base = base_for_server.clone();
            let mp4_data = mp4_bytes.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let first_line = req_str.lines().next().unwrap_or("");
                let path_query = first_line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let ims = req_str.lines().find_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    k.trim()
                        .eq_ignore_ascii_case("if-modified-since")
                        .then(|| v.trim().to_string())
                });

                let soft_404_3721 = {
                    let mut guard = state_req.lock().unwrap();
                    guard.requests.push((path_query.clone(), ims.clone()));
                    guard.thread_3721_soft_404
                };

                // Honor conditional If-Modified-Since -> 304 Not Modified on /explore and live /explore/technology/3721
                let is_304_candidate = path_query == "/explore"
                    || (path_query == "/explore/technology/3721" && !soft_404_3721);
                if is_304_candidate && ims.as_deref() == Some(exact_lm) {
                    state_req.lock().unwrap().not_modified_hits += 1;
                    let resp = format!(
                        "HTTP/1.1 304 Not Modified\r\nLast-Modified: {exact_lm}\r\nContent-Length: 0\r\n\r\n"
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    return;
                }

                // Media files (moved-thread /general/{16hex}/{tim}.webp + legacy /technology/{tim}.mp4 + thumbs)
                if path_query == "/general/60da0b0ae7b38ac1/1798773153148.webp"
                    || path_query == "/general/60da0b0ae7b38ac1/1798773153148s.webp"
                    || path_query == "/technology/1780111292253s.webp"
                {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/webp\r\nContent-Length: {}\r\n\r\n",
                        VALID_1X1_WEBP.len()
                    );
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(VALID_1X1_WEBP).await;
                    return;
                }
                if path_query == "/technology/1780111292253.mp4" {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\n\r\n",
                        mp4_data.len()
                    );
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(&mp4_data).await;
                    return;
                }

                let (status_line, body) = match path_query.as_str() {
                    "/explore" => (
                        "HTTP/1.1 200 OK",
                        r#"<!DOCTYPE html><html><body>
                          <div class="lp-boardrow">
                            <a href="/explore/overboard/catalog">/<!-- -->overboard<!-- -->/ - Overboard</a>
                            <div class="lp-muted">Threads from every board in one list.</div>
                          </div>
                          <div class="lp-boardrow">
                            <a href="/explore/anime-manga/catalog">/<!-- -->anime-manga<!-- -->/ - Anime &amp; Manga</a>
                            <div class="lp-muted">Discussion centered around Japanese animation and comics.</div>
                          </div>
                          <div class="lp-boardrow">
                            <a href="/explore/technology/catalog">/<!-- -->technology<!-- -->/ - Technology</a>
                            <div class="lp-muted">For technology</div>
                          </div>
                        </body></html>"#
                            .to_string(),
                    ),
                    "/explore/anime-manga" | "/explore/anime-manga?page=2" => (
                        "HTTP/1.1 200 OK",
                        format!(
                            r#"<!DOCTYPE html><html><body>
                              <div hidden id="S:1">
                                <div class="lp-thread" id="t133">
                                  <div class="lp-post lp-op" id="p133">
                                    <div class="lp-info">
                                      <span class="lp-subject">Classic Anime ({pq})</span>
                                      <span class="lp-name">Anonymous</span>
                                      <time class="lp-date" dateTime="2027-01-01T01:00:00Z">01/01/27(Fri)01:00:00</time>
                                      <button class="lp-pmbtn" data-pm="133" data-t="133" data-b="anime-manga" data-op="1"></button>
                                    </div>
                                    <blockquote class="lp-msg">Classic anime OP</blockquote>
                                  </div>
                                  <div class="lp-omitted">3 replies and 1 image not shown.</div>
                                </div>
                                <div class="lp-pages">
                                  <span class="lp-current lp-bracket">1</span>
                                  <span class="lp-bracket"><a href="/explore/anime-manga?page=2">2</a></span>
                                </div>
                              </div>
                              <div hidden id="S:7">
                                <div class="lp-post lp-reply" id="p139">
                                  <div class="lp-info">
                                    <span class="lp-name">Anonymous</span>
                                    <time class="lp-date" dateTime="2027-01-01T01:15:00Z">01/01/27(Fri)01:15:00</time>
                                    <button class="lp-pmbtn" data-pm="139" data-t="133" data-b="anime-manga"></button>
                                  </div>
                                  <blockquote class="lp-msg">Suspense preview reply</blockquote>
                                </div>
                              </div>
                            </body></html>"#,
                            pq = path_query
                        ),
                    ),
                    "/explore/overboard" => (
                        "HTTP/1.1 200 OK",
                        r#"<!DOCTYPE html><html><body>
                          <div hidden id="S:1">
                            <div class="lp-thread" id="t133">
                              <div class="lp-post lp-op" id="p133">
                                <div class="lp-info">
                                  <a class="lp-pboard" href="/explore/anime-manga/catalog">/anime-manga/</a>
                                  <span class="lp-subject">Classic Anime</span>
                                  <span class="lp-name">Anonymous</span>
                                  <time class="lp-date" dateTime="2027-01-01T01:00:00Z">01/01/27(Fri)01:00:00</time>
                                  <button class="lp-pmbtn" data-pm="133" data-t="133" data-b="anime-manga" data-op="1"></button>
                                </div>
                                <blockquote class="lp-msg">Overboard anime OP</blockquote>
                              </div>
                            </div>
                            <div class="lp-thread" id="t3721">
                              <div class="lp-post lp-op" id="p3721">
                                <div class="lp-info">
                                  <a class="lp-pboard" href="/explore/technology/catalog">/technology/</a>
                                  <span class="lp-subject">AV1 General</span>
                                  <span class="lp-name">Anonymous</span>
                                  <time class="lp-date" dateTime="2027-01-01T02:00:00Z">01/01/27(Fri)02:00:00</time>
                                  <button class="lp-pmbtn" data-pm="3721" data-t="3721" data-b="technology" data-op="1"></button>
                                </div>
                                <blockquote class="lp-msg">Overboard tech OP</blockquote>
                              </div>
                            </div>
                          </div>
                        </body></html>"#
                            .to_string(),
                    ),
                    "/explore/overboard/catalog" => (
                        "HTTP/1.1 200 OK",
                        format!(
                            r#"<!DOCTYPE html><html><body>
                              <div class="lp-catalog">
                                <div class="lp-cthread">
                                  <a class="lp-cthumb" href="/explore/technology/3721/av1g"
                                     data-hover="{media_base}/general/60da0b0ae7b38ac1/1798773153148.webp"
                                     data-hover-w="600" data-hover-h="323">
                                    <img src="{media_base}/general/60da0b0ae7b38ac1/1798773153148s.webp" width="150" height="81"/>
                                  </a>
                                  <a class="lp-cboard" href="/explore/technology/catalog">/technology/</a>
                                  <div class="lp-cmeta">R: <b>7</b> / I: <b>2</b></div>
                                  <div class="lp-cmore">
                                    <template>
                                      <div class="lp-subject">AV1 General</div>
                                      <blockquote class="lp-msg">Full catalog OP</blockquote>
                                    </template>
                                  </div>
                                </div>
                                <div class="lp-cthread">
                                  <a class="lp-cthumb" href="/explore/meta/266">
                                    <span class="lp-nofile">No file</span>
                                  </a>
                                  <a class="lp-cboard" href="/explore/meta/catalog">/meta/</a>
                                  <div class="lp-cmeta">R: <b>12</b> / I: <b>0</b></div>
                                  <div class="lp-cmore"><b class="lp-subject">Feedback: </b>Text-only thread</div>
                                </div>
                              </div>
                            </body></html>"#
                        ),
                    ),
                    "/explore/technology/3721" if !soft_404_3721 => (
                        "HTTP/1.1 200 OK",
                        format!(
                            r##"<!DOCTYPE html><html><body>
                              <div hidden id="S:1">
                                <div class="lp-thread" id="t3721">
                                  <div class="lp-post lp-op" id="p3721">
                                    <div class="lp-file" data-gallery-post="3721"
                                         data-gallery-full="{media_base}/general/60da0b0ae7b38ac1/1798773153148.webp"
                                         data-gallery-thumb="{media_base}/general/60da0b0ae7b38ac1/1798773153148s.webp"
                                         data-gallery-name="moved.webp">
                                      <div class="lp-filetext">File: <a href="{media_base}/general/60da0b0ae7b38ac1/1798773153148.webp">moved.webp</a> (104 KB, 600x323)</div>
                                      <a class="lp-thumb" href="{media_base}/general/60da0b0ae7b38ac1/1798773153148.webp" data-hover-w="600" data-hover-h="323">
                                        <img src="{media_base}/general/60da0b0ae7b38ac1/1798773153148s.webp" width="250" height="135"/>
                                      </a>
                                    </div>
                                    <div class="lp-info">
                                      <span class="lp-subject">AV1 General</span>
                                      <span class="lp-name">void</span>
                                      <span class="lp-cap-admin"> ## Admin</span>
                                      <span class="lp-tag">[CFND]</span>
                                      <time class="lp-date" dateTime="2027-01-01T03:12:35.377Z">01/01/27(Fri)03:12:35</time>
                                      <button class="lp-pmbtn" data-pm="3721" data-t="3721" data-b="technology" data-op="1"></button>
                                    </div>
                                    <blockquote class="lp-msg">
                                      <s>strikethrough</s> and <span class="spoiler">hidden</span><br>
                                      <span class="lp-ql-dead"><s>&gt;&gt;2052</s> (deleted)</span>
                                    </blockquote>
                                  </div>
                                </div>
                              </div>
                              <div hidden id="S:d">
                                <div class="lp-post lp-reply" id="p3722">
                                  <div class="lp-file" data-gallery-post="3722"
                                       data-gallery-full="{media_base}/technology/1780111292253.mp4"
                                       data-gallery-name="clip.mp4" data-gallery-video="">
                                    <div class="lp-filetext">File: <a href="{media_base}/technology/1780111292253.mp4">clip.mp4</a> (24 B, 640x360)</div>
                                    <a class="lp-thumb" href="{media_base}/technology/1780111292253.mp4">
                                      <img src="{media_base}/technology/1780111292253s.webp" width="250" height="140"/>
                                    </a>
                                  </div>
                                  <div class="lp-info">
                                    <span class="lp-name">Anonymous</span>
                                    <time class="lp-date" dateTime="2027-01-01T03:15:00.000Z">01/01/27(Fri)03:15:00</time>
                                    <button class="lp-pmbtn" data-pm="3722" data-t="3721" data-b="technology"></button>
                                  </div>
                                  <blockquote class="lp-msg"><a href="#p3721" class="lp-ql">&gt;&gt;3721 (OP)</a><br>Suspense video reply</blockquote>
                                </div>
                              </div>
                            </body></html>"##
                        ),
                    ),
                    // Next.js PPR soft-404 (HTTP 200 with NEXT_HTTP_ERROR_FALLBACK;404)
                    "/explore/technology/999999" | "/explore/technology/3721" => (
                        "HTTP/1.1 200 OK",
                        r#"<!DOCTYPE html><html><head><meta name="robots" content="noindex"/></head><body><script>$RX("B:1","NEXT_HTTP_ERROR_FALLBACK;404")</script></body></html>"#
                            .to_string(),
                    ),
                    _ => ("HTTP/1.1 404 Not Found", "Not Found".to_string()),
                };

                let resp = format!(
                    "{status_line}\r\nContent-Type: text/html; charset=utf-8\r\nLast-Modified: {exact_lm}\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    // Configure sandboxed AppSettings pointing built-in `umigalaxy.com` to our loopback server
    let sandbox = TestSandbox::new("umi_galaxy_ingestion");
    let storage_dir = sandbox.join("archive");
    let mut settings = AppSettings {
        storage_directory: storage_dir.clone(),
        ..Default::default()
    };
    let ff_provider = ExternalArchiveProvider {
        id: "loopback-ff".to_string(),
        name: "Loopback FF".to_string(),
        domain: format!("127.0.0.1:{}", ff_addr.port()),
        base_url: format!("http://127.0.0.1:{}", ff_addr.port()),
        kind: ExternalArchiveKind::FoolFuuka,
        boards: vec!["technology".to_string()],
        files: vec!["technology".to_string()],
        enabled: true,
        min_interval_ms_override: Some(1),
    };
    settings.external_archives = vec![ff_provider.clone()];
    settings.site_registry.upsert_site(ChanSite {
        id: SiteId::umi_galaxy(),
        name: "Umi Galaxy".to_string(),
        dialect: ChanDialect::UmiGalaxy,
        api_base: base_url.clone(),
        image_base: base_url.clone(),
        static_base: base_url.clone(),
        sys_base: base_url.clone(),
    });
    settings.site_registry.set_default_site(&SiteId::umi_galaxy());

    let repo = ChanRepository::from_settings(
        &settings,
        scry_runtime::SharedCookieStore::default(),
        false,
    );
    repo.set_external_archives(vec![ff_provider]);
    repo.apply_rate_limits(RateLimitConfig {
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 1,
        chan_media_max_concurrent: 4,
        archive_api_min_interval_ms: 1,
        archive_media_max_concurrent: 4,
        archive_interval_overrides_ms: std::collections::HashMap::new(),
    });
    let umi_public = repo.scoped_for_site(&SiteId::umi_galaxy(), false);

    // 1. Boards directory + If-Modified-Since -> 304 Not Modified
    let boards = umi_public.fetch_boards().await.expect("fetch boards");
    assert_eq!(boards.boards.len(), 3);
    assert_eq!(boards.boards[1].board, "anime-manga");
    let boards_again = umi_public.fetch_boards().await.expect("fetch boards 304");
    assert_eq!(boards_again.boards.len(), 3);
    assert!(
        state.lock().unwrap().not_modified_hits >= 1,
        "second /explore fetch must honor If-Modified-Since -> 304"
    );

    // 2. Hyphenated board index (/explore/anime-manga & ?page=2) with Suspense preview reply
    let page1 = umi_public
        .fetch_board_prepared("anime-manga", 1)
        .await
        .expect("fetch anime-manga page 1");
    assert_eq!(page1.page.threads.len(), 1);
    assert_eq!(page1.page.threads[0].posts.len(), 2);
    assert_eq!(page1.page.threads[0].posts[0].omitted_posts, Some(3));
    assert_eq!(page1.page.threads[0].posts[0].omitted_images, Some(1));
    assert_eq!(page1.page.threads[0].posts[1].no, 139);

    let page2 = umi_public
        .fetch_board_prepared("anime-manga", 2)
        .await
        .expect("fetch anime-manga page 2");
    assert!(
        page2.page.threads[0].posts[0]
            .sub
            .as_deref()
            .unwrap_or("")
            .contains("?page=2")
    );

    // 3. Overboard board index & catalog
    let ob_index = umi_public
        .fetch_board_prepared("overboard", 1)
        .await
        .expect("fetch overboard");
    assert_eq!(ob_index.page.threads.len(), 2);
    assert_eq!(
        ob_index.page.threads[0].posts[0].origin_board.as_deref(),
        Some("anime-manga")
    );
    assert_eq!(
        ob_index.page.threads[1].posts[0].origin_board.as_deref(),
        Some("technology")
    );

    let ob_cat = umi_public
        .fetch_catalog_prepared("overboard")
        .await
        .expect("fetch overboard catalog");
    assert_eq!(ob_cat.threads.len(), 2);
    assert_eq!(ob_cat.threads[0].origin_board.as_deref(), Some("technology"));
    assert_eq!(ob_cat.threads[0].time, 1_798_773_153);
    assert!(!ob_cat.threads[0].time_is_bump_fallback);
    assert_eq!(ob_cat.threads[1].origin_board.as_deref(), Some("meta"));
    assert_eq!(ob_cat.threads[1].time, 0);
    assert!(ob_cat.threads[1].time_is_bump_fallback);

    // 4. Thread fetch + Suspense reply + If-Modified-Since 304 + verbatim media archiving
    let prepared_t = umi_public
        .fetch_thread_prepared("technology", 3721, None, RequestPriority::Interactive)
        .await
        .expect("fetch thread 3721");
    assert_eq!(prepared_t.thread.posts.len(), 2);
    assert_eq!(prepared_t.thread.posts[0].capcode.as_deref(), Some("admin"));
    assert_eq!(prepared_t.thread.posts[0].trip.as_deref(), Some("[CFND]"));

    let hits_before_304 = state.lock().unwrap().not_modified_hits;
    let refreshed_t = umi_public
        .fetch_thread_prepared(
            "technology",
            3721,
            Some(prepared_t.thread.clone()),
            RequestPriority::Interactive,
        )
        .await
        .expect("refresh thread 3721 via 304");
    assert_eq!(refreshed_t.thread.posts.len(), 2);
    assert!(
        state.lock().unwrap().not_modified_hits > hits_before_304,
        "thread refresh must send If-Modified-Since and receive 304 Not Modified"
    );

    // Full media archive: downloads BOTH moved-thread /general/{16hex}/{tim}.webp AND legacy /technology/{tim}.mp4
    let full_outcome = umi_public
        .archive_thread_full_media("technology", 3721, prepared_t.thread.clone())
        .await
        .expect("full media archive");
    assert_eq!(full_outcome.failed_count, 0);
    assert!(full_outcome.is_fully_archived);

    let ym = ArchiveStore::year_month_from_timestamp(prepared_t.thread.posts[0].time);
    let thread_dir = storage_dir
        .join("umigalaxy.com")
        .join("technology")
        .join(&ym)
        .join("3721");
    assert!(thread_dir.join("thread.json").exists());
    assert!(thread_dir.join("1798773153148.webp").exists());
    assert!(thread_dir.join("1780111292253.mp4").exists());

    let db = ArchiveDatabase::open_or_create(&storage_dir).expect("open archive.db");
    let rec = db
        .get_thread_for_site("umigalaxy.com", "technology", 3721)
        .expect("query")
        .expect("thread record under umigalaxy.com");
    assert!(rec.is_fully_archived);

    // 5. Cold soft-404 (HTTP 200 + NEXT_HTTP_ERROR_FALLBACK;404) -> ApiError::NotFound & ZERO FoolFuuka calls
    let cold_err = umi_public
        .fetch_thread_prepared("technology", 999999, None, RequestPriority::Interactive)
        .await
        .expect_err("cold soft-404 must fail with NotFound");
    assert!(
        cold_err.error.is_not_found(),
        "expected NotFound, got: {:?}",
        cold_err.error
    );
    assert!(
        !foolfuuka_hits.load(Ordering::SeqCst),
        "UmiGalaxy soft-404 must NEVER query 4chan FoolFuuka ExternalArchives"
    );

    // Warm soft-404: previously cached thread 3721 now returns soft-404 -> marked dead (archived = Some(1))
    state.lock().unwrap().thread_3721_soft_404 = true;
    let dead_t = umi_public
        .fetch_thread_prepared(
            "technology",
            3721,
            Some(prepared_t.thread.clone()),
            RequestPriority::Interactive,
        )
        .await
        .expect("warm soft-404 should preserve archived thread as dead");
    assert!(dead_t.thread.is_dead(), "warm soft-404 must mark OP archived=1");
    assert_eq!(dead_t.thread.posts.len(), 2);

    // 6. PrivateTab zero-disk isolation (separate clean sandbox)
    state.lock().unwrap().thread_3721_soft_404 = false;
    let priv_sandbox = TestSandbox::new("umi_galaxy_private_isolation");
    let priv_storage = priv_sandbox.join("archive");
    let mut priv_settings = settings.clone();
    priv_settings.storage_directory = priv_storage.clone();
    let priv_repo = ChanRepository::from_settings(
        &priv_settings,
        scry_runtime::SharedCookieStore::default(),
        false,
    );
    priv_repo.apply_rate_limits(RateLimitConfig {
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 1,
        chan_media_max_concurrent: 4,
        archive_api_min_interval_ms: 1,
        archive_media_max_concurrent: 4,
        archive_interval_overrides_ms: std::collections::HashMap::new(),
    });
    let umi_private = priv_repo.scoped_for_site(&SiteId::umi_galaxy(), true);
    let priv_t = umi_private
        .fetch_thread_prepared("technology", 3721, None, RequestPriority::Interactive)
        .await
        .expect("private tab fetch thread");
    assert_eq!(priv_t.thread.posts.len(), 2);
    assert!(
        !priv_storage.join("umigalaxy.com").exists(),
        "PrivateTab must write ZERO files under umigalaxy.com/ on disk"
    );
}
