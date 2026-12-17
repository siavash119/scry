use std::time::Duration;

use scry_core::AuthRecoveryKind;
use scry_plugin_sdk::RequestPriority;
use serde_json::Value;

use crate::client::conversation::parse_graphql_tweet_node;
use crate::client::transaction_id::is_cloudflare_challenge_html;
use crate::client::{
    PUBLIC_WEB_BEARER_TOKEN, SignerError, XClient, XClientError, log_x_network_error,
    log_x_request, log_x_response,
};
use crate::model::draft::{
    XDraft, XDraftAttachment, XDraftTarget, validate_draft_attachments,
    validate_draft_for_submission,
};
use crate::model::post::{XAuthor, XPost};

/// Maximum segment size (`4 MiB`) sent per `APPEND` call to `upload.x.com/i/media/upload.json`.
pub const CHUNK_UPLOAD_SEGMENT_BYTES: usize = 4 * 1024 * 1024;
const MAX_MEDIA_STATUS_POLLS: usize = 60;

fn load_attachment_bytes(att: &XDraftAttachment) -> Result<Vec<u8>, XClientError> {
    if let Some(ref mem_bytes) = att.ephemeral_bytes {
        return Ok(mem_bytes.clone());
    }
    std::fs::read(&att.path).map_err(|e| {
        XClientError::Validation(format!("Failed to read {}: {e}", att.path.display()))
    })
}

fn check_upload_http_response(
    client: &XClient,
    req_url: &str,
    status: u16,
    header_pairs: &[(String, String)],
    body_text: &str,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<(), XClientError> {
    if is_cloudflare_challenge_html(status, body_text) {
        client.trip_breaker_internal(AuthRecoveryKind::CloudflareChallenge);
        return Err(XClientError::CloudflareChallenge {
            url: req_url.to_string(),
        });
    }

    let set_cookies: Vec<String> = header_pairs
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
        .map(|(_, v)| v.clone())
        .collect();
    if !set_cookies.is_empty() {
        client.cookies.ingest_response_set_cookies(
            req_url,
            &set_cookies,
            (200..300).contains(&status),
            is_private,
            is_sandboxed,
        );
    }

    if matches!(status, 429 | 503) {
        let retry_after = header_pairs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
            .map(|(_, v)| v.as_str());
        client.limiter.record_backoff("MediaUpload", retry_after);
        return Err(XClientError::RateLimited);
    }

    if status == 401 {
        client.trip_breaker_internal(AuthRecoveryKind::MissingSession);
        return Err(XClientError::MissingSession);
    }

    if !body_text.trim().is_empty()
        && let Ok(json) = serde_json::from_str::<Value>(body_text)
        && let Some(err) = client.check_graphql_or_rest_errors(&json)
    {
        return Err(err);
    }

    if status >= 400 {
        return Err(XClientError::Http {
            status,
            body: body_text.to_string(),
        });
    }

    Ok(())
}

/// Uploads a single media attachment via X's v1.1 chunked upload protocol (`INIT` -> `APPEND`
/// `<=4 MiB` multipart segments -> `FINALIZE` -> `STATUS` transcode polling) and sets optional
/// alt-text via `/i/api/1.1/media/metadata/create.json`.
pub async fn upload_media_chunked(
    client: &XClient,
    att: &XDraftAttachment,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<String, XClientError> {
    if let Some(kind) = client.tripped_recovery_kind() {
        return Err(XClientError::CircuitBreakerHalted { kind });
    }
    validate_draft_attachments(std::slice::from_ref(att))
        .map_err(|e| XClientError::Validation(e.to_string()))?;

    let raw_bytes = load_attachment_bytes(att)?;
    if raw_bytes.is_empty() {
        return Err(XClientError::Validation(format!(
            "Attachment '{}' is empty",
            att.display_name()
        )));
    }

    let upload_base = client.endpoints.media_upload_url();
    let session = client
        .cookies
        .session_headers_for_url(&upload_base, &client.endpoints, is_private)
        .ok_or(XClientError::MissingSession)?;

    // 1. INIT
    let mut init_url = url::Url::parse(&upload_base)
        .map_err(|e| XClientError::Parse(format!("Invalid upload URL {upload_base}: {e}")))?;
    init_url
        .query_pairs_mut()
        .append_pair("command", "INIT")
        .append_pair("total_bytes", &raw_bytes.len().to_string())
        .append_pair("media_type", &att.mime_type)
        .append_pair("media_category", att.media_category());

    client
        .limiter
        .acquire("MediaUpload", RequestPriority::Interactive)
        .await;

    let mut init_req = client
        .http
        .post(init_url.clone())
        .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
        .header("Cookie", &session.cookie_header)
        .header("x-twitter-auth-type", "OAuth2Session")
        .header("x-twitter-active-user", "yes")
        .header("Referer", client.endpoints.web_referer())
        .header("User-Agent", &session.user_agent)
        .header("Content-Length", "0");
    if let Some(ref csrf) = session.csrf_token {
        init_req = init_req.header("x-csrf-token", csrf);
    }

    client.check_sandbox_url(init_url.as_str())?;
    log_x_request("POST", &upload_base);
    let init_resp = init_req
        .send()
        .await
        .map_err(|e| {
            log_x_network_error("POST", &upload_base, &e);
            XClientError::Network(e.to_string())
        })?;
    log_x_response("POST", &upload_base, init_resp.status());
    let init_status = init_resp.status().as_u16();
    let init_headers: Vec<(String, String)> = init_resp
        .headers()
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.as_str().to_string(), s.to_string())))
        .collect();
    let init_body = crate::client::read_x_text_capped(
        init_resp,
        crate::client::X_MAX_TEXT_RESPONSE_BYTES,
        &upload_base,
    )
    .await?;

    check_upload_http_response(
        client,
        init_url.as_str(),
        init_status,
        &init_headers,
        &init_body,
        is_private,
        is_sandboxed,
    )?;

    let init_json: Value = serde_json::from_str(&init_body)
        .map_err(|e| XClientError::Parse(format!("Invalid INIT upload JSON: {e}")))?;
    let media_id = init_json
        .get("media_id_string")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            init_json
                .get("media_id")
                .and_then(Value::as_u64)
                .map(|n| n.to_string())
        })
        .ok_or_else(|| XClientError::Parse("Missing media_id_string in INIT response".into()))?;

    // 2. APPEND (<=4 MiB multipart/form-data segments; omit Content-Type: application/json)
    for (seg_idx, chunk) in raw_bytes.chunks(CHUNK_UPLOAD_SEGMENT_BYTES).enumerate() {
        let cur_session = client
            .cookies
            .session_headers_for_url(&upload_base, &client.endpoints, is_private)
            .ok_or(XClientError::MissingSession)?;
        let mut append_url = url::Url::parse(&upload_base)
            .map_err(|e| XClientError::Parse(format!("Invalid upload URL: {e}")))?;
        append_url
            .query_pairs_mut()
            .append_pair("command", "APPEND")
            .append_pair("media_id", &media_id)
            .append_pair("segment_index", &seg_idx.to_string());

        let part = reqwest::multipart::Part::bytes(chunk.to_vec())
            .file_name("blob")
            .mime_str("application/octet-stream")
            .map_err(|e| XClientError::Parse(format!("Invalid upload MIME: {e}")))?;
        let form = reqwest::multipart::Form::new().part("media", part);
        let mut append_req = client
            .http
            .post(append_url.clone())
            .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
            .header("Cookie", &cur_session.cookie_header)
            .header("x-twitter-auth-type", "OAuth2Session")
            .header("x-twitter-active-user", "yes")
            .header("Referer", client.endpoints.web_referer())
            .header("User-Agent", &cur_session.user_agent)
            .multipart(form);
        if let Some(ref csrf) = cur_session.csrf_token {
            append_req = append_req.header("x-csrf-token", csrf);
        }

        client.check_sandbox_url(append_url.as_str())?;
        log_x_request("POST", &upload_base);
        let append_resp = append_req.send().await.map_err(|e| {
            log_x_network_error("POST", &upload_base, &e);
            XClientError::Network(e.to_string())
        })?;
        log_x_response("POST", &upload_base, append_resp.status());
        let append_status = append_resp.status().as_u16();
        let append_headers: Vec<(String, String)> = append_resp
            .headers()
            .iter()
            .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.as_str().to_string(), s.to_string())))
            .collect();
        let append_body = crate::client::read_x_text_capped(
            append_resp,
            crate::client::X_MAX_TEXT_RESPONSE_BYTES,
            &upload_base,
        )
        .await?;

        check_upload_http_response(
            client,
            append_url.as_str(),
            append_status,
            &append_headers,
            &append_body,
            is_private,
            is_sandboxed,
        )?;
    }

    // 3. FINALIZE
    let fin_session = client
        .cookies
        .session_headers_for_url(&upload_base, &client.endpoints, is_private)
        .ok_or(XClientError::MissingSession)?;
    let mut fin_url = url::Url::parse(&upload_base)
        .map_err(|e| XClientError::Parse(format!("Invalid upload URL: {e}")))?;
    fin_url
        .query_pairs_mut()
        .append_pair("command", "FINALIZE")
        .append_pair("media_id", &media_id);

    let mut fin_req = client
        .http
        .post(fin_url.clone())
        .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
        .header("Cookie", &fin_session.cookie_header)
        .header("x-twitter-auth-type", "OAuth2Session")
        .header("x-twitter-active-user", "yes")
        .header("Referer", client.endpoints.web_referer())
        .header("User-Agent", &fin_session.user_agent)
        .header("Content-Length", "0");
    if let Some(ref csrf) = fin_session.csrf_token {
        fin_req = fin_req.header("x-csrf-token", csrf);
    }

    client.check_sandbox_url(fin_url.as_str())?;
    log_x_request("POST", &upload_base);
    let fin_resp = fin_req
        .send()
        .await
        .map_err(|e| {
            log_x_network_error("POST", &upload_base, &e);
            XClientError::Network(e.to_string())
        })?;
    log_x_response("POST", &upload_base, fin_resp.status());
    let fin_status = fin_resp.status().as_u16();
    let fin_headers: Vec<(String, String)> = fin_resp
        .headers()
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.as_str().to_string(), s.to_string())))
        .collect();
    let fin_body = crate::client::read_x_text_capped(
        fin_resp,
        crate::client::X_MAX_TEXT_RESPONSE_BYTES,
        &upload_base,
    )
    .await?;

    check_upload_http_response(
        client,
        fin_url.as_str(),
        fin_status,
        &fin_headers,
        &fin_body,
        is_private,
        is_sandboxed,
    )?;

    let mut proc_json: Value = serde_json::from_str(&fin_body).unwrap_or(Value::Null);

    // 4. STATUS polling when `processing_info.state` is `"pending"` or `"in_progress"`
    let mut polls = 0usize;
    while let Some(proc_info) = proc_json.get("processing_info") {
        let state = proc_info
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("succeeded");
        match state {
            "succeeded" => break,
            "failed" => {
                let err_msg = proc_info
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("Server media transcode failed");
                return Err(XClientError::Http {
                    status: 200,
                    body: err_msg.to_string(),
                });
            }
            "pending" | "in_progress" => {
                if polls >= MAX_MEDIA_STATUS_POLLS {
                    return Err(XClientError::Network(
                        "Timed out waiting for X media processing STATUS".to_string(),
                    ));
                }
                polls += 1;
                let wait_secs = proc_info
                    .get("check_after_secs")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .min(10);
                if wait_secs > 0 {
                    tokio::time::sleep(Duration::from_secs(wait_secs)).await;
                }

                let st_session = client
                    .cookies
                    .session_headers_for_url(&upload_base, &client.endpoints, is_private)
                    .ok_or(XClientError::MissingSession)?;
                let mut st_url = url::Url::parse(&upload_base)
                    .map_err(|e| XClientError::Parse(format!("Invalid upload URL: {e}")))?;
                st_url
                    .query_pairs_mut()
                    .append_pair("command", "STATUS")
                    .append_pair("media_id", &media_id);

                let mut st_req = client
                    .http
                    .get(st_url.clone())
                    .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
                    .header("Cookie", &st_session.cookie_header)
                    .header("x-twitter-auth-type", "OAuth2Session")
                    .header("x-twitter-active-user", "yes")
                    .header("Referer", client.endpoints.web_referer())
                    .header("User-Agent", &st_session.user_agent);
                if let Some(ref csrf) = st_session.csrf_token {
                    st_req = st_req.header("x-csrf-token", csrf);
                }

                client.check_sandbox_url(st_url.as_str())?;
                log_x_request("GET", &upload_base);
                let st_resp = st_req.send().await.map_err(|e| {
                    log_x_network_error("GET", &upload_base, &e);
                    XClientError::Network(e.to_string())
                })?;
                log_x_response("GET", &upload_base, st_resp.status());
                let st_status = st_resp.status().as_u16();
                let st_headers: Vec<(String, String)> = st_resp
                    .headers()
                    .iter()
                    .filter_map(|(k, v)| {
                        v.to_str().ok().map(|s| (k.as_str().to_string(), s.to_string()))
                    })
                    .collect();
                let st_body = crate::client::read_x_text_capped(
                    st_resp,
                    crate::client::X_MAX_TEXT_RESPONSE_BYTES,
                    &upload_base,
                )
                .await?;

                check_upload_http_response(
                    client,
                    st_url.as_str(),
                    st_status,
                    &st_headers,
                    &st_body,
                    is_private,
                    is_sandboxed,
                )?;
                proc_json = serde_json::from_str(&st_body)
                    .map_err(|e| XClientError::Parse(format!("Invalid STATUS JSON: {e}")))?;
            }
            _ => break,
        }
    }

    // 5. Optional Alt-Text metadata creation
    let alt_trimmed = att.alt_text.trim();
    if !alt_trimmed.is_empty() {
        set_media_alt_text(client, &media_id, alt_trimmed, is_private, is_sandboxed).await?;
    }

    Ok(media_id)
}

pub async fn set_media_alt_text(
    client: &XClient,
    media_id: &str,
    alt_text: &str,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<(), XClientError> {
    if let Some(kind) = client.tripped_recovery_kind() {
        return Err(XClientError::CircuitBreakerHalted { kind });
    }
    let meta_url = client.endpoints.media_metadata_create_url();
    let session = client
        .cookies
        .session_headers_for_url(&meta_url, &client.endpoints, is_private)
        .ok_or(XClientError::MissingSession)?;

    let tx_id = match client
        .signer
        .sign_request(
            &client.http,
            &client.endpoints,
            "POST",
            "/i/api/1.1/media/metadata/create.json",
            client.is_sandboxed(),
        )
        .await
    {
        Ok(t) => t,
        Err(SignerError::CloudflareChallenge(u)) => {
            client.trip_breaker_internal(AuthRecoveryKind::CloudflareChallenge);
            return Err(XClientError::CloudflareChallenge { url: u });
        }
        Err(SignerError::BootstrapFailed(msg)) => {
            return Err(XClientError::Network(msg));
        }
    };

    let body_json = serde_json::json!({
        "media_id": media_id,
        "alt_text": { "text": alt_text }
    });
    let body_bytes =
        serde_json::to_vec(&body_json).map_err(|e| XClientError::Parse(e.to_string()))?;

    let mut req = client
        .http
        .post(&meta_url)
        .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
        .header("Cookie", &session.cookie_header)
        .header("Content-Type", "application/json")
        .header("x-twitter-auth-type", "OAuth2Session")
        .header("x-twitter-active-user", "yes")
        .header("x-client-transaction-id", &tx_id)
        .header("Referer", client.endpoints.web_referer())
        .header("User-Agent", &session.user_agent)
        .body(body_bytes);
    if let Some(ref csrf) = session.csrf_token {
        req = req.header("x-csrf-token", csrf);
    }

    client.check_sandbox_url(&meta_url)?;
    log_x_request("POST", &meta_url);
    let resp = req
        .send()
        .await
        .map_err(|e| {
            log_x_network_error("POST", &meta_url, &e);
            XClientError::Network(e.to_string())
        })?;
    log_x_response("POST", &meta_url, resp.status());
    let status = resp.status().as_u16();
    let headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.as_str().to_string(), s.to_string())))
        .collect();
    let body_text = crate::client::read_x_text_capped(
        resp,
        crate::client::X_MAX_TEXT_RESPONSE_BYTES,
        &meta_url,
    )
    .await?;

    check_upload_http_response(
        client,
        &meta_url,
        status,
        &headers,
        &body_text,
        is_private,
        is_sandboxed,
    )
}

/// Validates `draft` locally, uploads any attachments via chunked `upload.x.com` + optional
/// alt-text metadata, and publishes the post via `CreateNoteTweet` (`draft.long_form == true`)
/// or `CreateTweet` (`draft.long_form == false`).
pub async fn publish_draft(
    client: &XClient,
    draft: &XDraft,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<XPost, XClientError> {
    if let Some(kind) = client.tripped_recovery_kind() {
        return Err(XClientError::CircuitBreakerHalted { kind });
    }
    validate_draft_for_submission(draft)
        .map_err(|e| XClientError::Validation(e.to_string()))?;

    let mut media_entities = Vec::with_capacity(draft.attachments.len());
    for att in &draft.attachments {
        let mid = upload_media_chunked(client, att, is_private, is_sandboxed).await?;
        media_entities.push(serde_json::json!({
            "media_id": mid,
            "tagged_users": []
        }));
    }

    let mut vars = serde_json::Map::new();
    vars.insert("tweet_text".to_string(), Value::String(draft.text.clone()));
    vars.insert("dark_request".to_string(), Value::Bool(false));
    vars.insert(
        "media".to_string(),
        serde_json::json!({
            "media_entities": media_entities,
            "possibly_sensitive": false
        }),
    );
    vars.insert(
        "semantic_annotation_ids".to_string(),
        Value::Array(Vec::new()),
    );

    match &draft.target {
        XDraftTarget::NewPost => {}
        XDraftTarget::Reply { status_id, .. } => {
            vars.insert(
                "reply".to_string(),
                serde_json::json!({
                    "in_reply_to_tweet_id": status_id.to_string(),
                    "exclude_reply_user_ids": []
                }),
            );
        }
        XDraftTarget::QuotePost { status_id, .. } => {
            vars.insert(
                "attachment_url".to_string(),
                Value::String(client.endpoints.status_url(*status_id)),
            );
        }
    }

    let op_name = if draft.long_form {
        "CreateNoteTweet"
    } else {
        "CreateTweet"
    };

    let json = client
        .graphql_post(op_name, Value::Object(vars), is_private, is_sandboxed)
        .await?;

    let result_node = json
        .pointer("/data/create_tweet/tweet_results/result")
        .or_else(|| json.pointer("/data/notetweet_create/tweet_results/result"));

    if let Some(node) = result_node {
        let typename = node
            .get("__typename")
            .and_then(Value::as_str)
            .unwrap_or("Tweet");
        if typename != "TweetTombstone" && typename != "TweetUnavailable" {
            if let Some(parsed) = parse_graphql_tweet_node(node, &client.endpoints, 0)
                && parsed.status_id > 0
                && !parsed.is_tombstone
            {
                return Ok(parsed);
            }
            if let Some(rest_id) = node
                .get("rest_id")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&id| id > 0)
            {
                let twid = client.cookies.logged_in_twid(is_private).unwrap_or_default();
                return Ok(synthesize_fallback_post(rest_id, twid, draft));
            }
        }
    }

    Err(XClientError::Parse(format!(
        "{op_name} response did not contain a valid created post rest_id"
    )))
}

fn synthesize_fallback_post(status_id: u64, twid: String, draft: &XDraft) -> XPost {
    let (reply_sid, reply_handle) = match &draft.target {
        XDraftTarget::Reply {
            status_id: sid,
            author_handle,
        } => (Some(*sid), Some(author_handle.clone())),
        _ => (None, None),
    };
    XPost {
        status_id,
        author: XAuthor {
            rest_id: twid,
            name: "You".to_string(),
            handle: "me".to_string(),
            ..Default::default()
        },
        text: draft.text.clone(),
        is_note_tweet: draft.long_form,
        created_at_unix: chrono::Utc::now().timestamp(),
        created_at_display: "Just now".to_string(),
        in_reply_to_status_id: reply_sid,
        in_reply_to_handle: reply_handle,
        in_reply_to_user_id: None,
        reposted_by: None,
        media: Vec::new(),
        quoted_post: None,
        poll: None,
        reply_count: 0,
        repost_count: 0,
        like_count: 0,
        bookmark_count: 0,
        view_count: None,
        liked: false,
        reposted: false,
        bookmarked: false,
        possibly_sensitive: false,
        is_tombstone: false,
        deleted: false,
    }
}

pub async fn like_post(
    client: &XClient,
    status_id: u64,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<(), XClientError> {
    let vars = serde_json::json!({ "tweet_id": status_id.to_string() });
    let _ = client
        .graphql_post("FavoriteTweet", vars, is_private, is_sandboxed)
        .await?;
    Ok(())
}

pub async fn unlike_post(
    client: &XClient,
    status_id: u64,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<(), XClientError> {
    let vars = serde_json::json!({ "tweet_id": status_id.to_string() });
    let _ = client
        .graphql_post("UnfavoriteTweet", vars, is_private, is_sandboxed)
        .await?;
    Ok(())
}

pub async fn bookmark_post(
    client: &XClient,
    status_id: u64,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<(), XClientError> {
    let vars = serde_json::json!({ "tweet_id": status_id.to_string() });
    let _ = client
        .graphql_post("CreateBookmark", vars, is_private, is_sandboxed)
        .await?;
    Ok(())
}

pub async fn unbookmark_post(
    client: &XClient,
    status_id: u64,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<(), XClientError> {
    let vars = serde_json::json!({ "tweet_id": status_id.to_string() });
    let _ = client
        .graphql_post("DeleteBookmark", vars, is_private, is_sandboxed)
        .await?;
    Ok(())
}

pub async fn repost_post(
    client: &XClient,
    status_id: u64,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<(), XClientError> {
    let vars = serde_json::json!({
        "tweet_id": status_id.to_string(),
        "dark_request": false
    });
    let _ = client
        .graphql_post("CreateRetweet", vars, is_private, is_sandboxed)
        .await?;
    Ok(())
}

pub async fn unrepost_post(
    client: &XClient,
    status_id: u64,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<(), XClientError> {
    let vars = serde_json::json!({
        "source_tweet_id": status_id.to_string(),
        "dark_request": false
    });
    let _ = client
        .graphql_post("DeleteRetweet", vars, is_private, is_sandboxed)
        .await?;
    Ok(())
}

pub async fn delete_post(
    client: &XClient,
    status_id: u64,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<(), XClientError> {
    let vars = serde_json::json!({
        "tweet_id": status_id.to_string(),
        "dark_request": false
    });
    let _ = client
        .graphql_post("DeleteTweet", vars, is_private, is_sandboxed)
        .await?;
    Ok(())
}
