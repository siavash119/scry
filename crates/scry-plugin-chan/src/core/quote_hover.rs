//! Toolkit-free `QuoteHoverPreview` key encoding, parsing, and card projection for `ChanPlugin`.

use scry_core::{
    MediaKey, QuoteHoverPreviewCard, QuoteHoverPreviewStatus, RichTextSpan, TimestampDisplayMode,
};

use crate::model::api::post::{
    Post, QuoteTarget, annotate_quote_references, build_comment_rich_spans, clean_html_comment,
    decode_html_entities, format_post_key_display,
};
use crate::model::repository::ChanRepository;
use crate::model::session::TabSession;

/// Returns the immediate parent post key for a nested reply `path` (`path[path.len() - 2]`),
/// or `None` for root-level posts (`path.len() < 2`).
pub fn chan_immediate_parent_no(path: &[u64]) -> Option<u64> {
    (path.len() >= 2).then(|| path[path.len() - 2])
}

/// Marks any inline quote span in `spans` whose target points back to the immediate parent post
/// of `current_path` (`chan_immediate_parent_no(current_path)`) as a `ParentQuoteReference`
/// (`is_parent_ref = true`), matching both local (`>>parent`) and cross-thread (`>>>/board/parent`)
/// quote targets. Returns `true` if at least one span was marked.
pub fn chan_mark_parent_ref_spans(
    spans: &mut [RichTextSpan<QuoteTarget>],
    current_path: &[u64],
) -> bool {
    let Some(parent_no) = chan_immediate_parent_no(current_path) else {
        return false;
    };
    let mut marked = false;
    for sp in spans {
        let is_parent = match sp.link {
            Some(QuoteTarget::Local(n)) => n == parent_no,
            Some(QuoteTarget::CrossThread {
                thread_no,
                post_no,
                ..
            }) => post_no.unwrap_or(thread_no) == parent_no,
            _ => false,
        };
        if is_parent {
            sp.is_parent_ref = true;
            marked = true;
        }
    }
    marked
}

/// Encodes a local Chan post/subpost key into a `QuoteHoverPreview` lookup key.
pub fn chan_local_quote_hover_key(post_no: u64) -> String {
    format!("chan:local:{post_no}")
}

/// Encodes a [`QuoteTarget`] into a stable `QuoteHoverPreview` lookup key, or `None` for
/// targets that do not preview an individual post (`CrossBoard`, `Url`).
pub fn chan_quote_hover_key(target: &QuoteTarget) -> Option<String> {
    match target {
        QuoteTarget::Local(no) => Some(chan_local_quote_hover_key(*no)),
        QuoteTarget::CrossThread {
            board_code,
            thread_no,
            post_no,
        } => {
            // Encode `known_thread_no` as `0` when `post_no` is `None` (e.g. `>>>/g/12345`),
            // matching ChanCore's `resolve_quote_for_tab_path` so non-OP cross-thread replies
            // resolve their owning thread via catalog/archive instead of 404ing on `/thread/12345.json`.
            let (known_tid, target_post) = match post_no {
                Some(p) => (*thread_no, *p),
                None => (0, *thread_no),
            };
            Some(format!("chan:cross:{board_code}:{known_tid}:{target_post}"))
        }
        QuoteTarget::CrossBoard(_) | QuoteTarget::Url(_) => None,
    }
}

/// Returns all `QuoteHoverPreview` target keys that refer to an inline nested Chan card.
/// For cross-thread posts, includes both the threadless (`>>>/board/post` → `known_tid = 0`)
/// and thread-qualified (`>>>/board/thread#ppost` → `known_tid = thread_no`) encodings so
/// hovering either syntax highlights the visible inline card.
pub fn chan_nested_hover_target_keys(
    is_cross: bool,
    board_code: &str,
    thread_no: u64,
    post_key: u64,
) -> Vec<String> {
    if !is_cross {
        return vec![chan_local_quote_hover_key(post_key)];
    }
    let clean_board = board_code.trim_matches('/');
    let threadless = format!("chan:cross:{clean_board}:0:{post_key}");
    if thread_no != 0 {
        vec![
            threadless,
            format!("chan:cross:{clean_board}:{thread_no}:{post_key}"),
        ]
    } else {
        vec![threadless]
    }
}

/// Parses a `QuoteHoverPreview` key previously created by [`chan_quote_hover_key`].
pub fn parse_chan_quote_hover_key(key: &str) -> Option<QuoteTarget> {
    if let Some(rest) = key.strip_prefix("chan:local:") {
        let no: u64 = rest.parse().ok()?;
        return Some(QuoteTarget::Local(no));
    }
    if let Some(rest) = key.strip_prefix("chan:cross:") {
        let mut parts = rest.splitn(3, ':');
        let board_code = parts.next()?.to_string();
        let known_tid: u64 = parts.next()?.parse().ok()?;
        let target_post: u64 = parts.next()?.parse().ok()?;
        return Some(if known_tid == 0 {
            QuoteTarget::CrossThread {
                board_code,
                thread_no: target_post,
                post_no: None,
            }
        } else {
            QuoteTarget::CrossThread {
                board_code,
                thread_no: known_tid,
                post_no: Some(target_post),
            }
        });
    }
    None
}

/// Builds a [`QuoteHoverPreviewCard`] from a resolved Chan [`Post`].
#[allow(clippy::too_many_arguments)]
pub fn build_chan_post_preview_card(
    post: &Post,
    board_code: &str,
    thread_no: u64,
    is_you: bool,
    you_posts: &std::collections::HashMap<u64, String>,
    repo: Option<&ChanRepository>,
    is_private: bool,
    ts_mode: TimestampDisplayMode,
) -> QuoteHoverPreviewCard {
    let decoded_name = decode_html_entities(&post.name);
    let base_name = if decoded_name.trim().is_empty() {
        "Anonymous".to_string()
    } else {
        decoded_name
    };
    let author = if let Some(ref trip) = post.trip
        && !trip.is_empty()
    {
        format!("{base_name} {trip}")
    } else {
        base_name
    };

    let mut header_meta = Vec::new();
    header_meta.push(format!("No.{}", post.display_no()));
    if post.time > 0 {
        let ts = scry_plugin_sdk::format_post_timestamp(post.time as i64, ts_mode, None);
        if !ts.is_empty() {
            header_meta.push(ts);
        }
    }
    if let Some(ref id) = post.id
        && !id.is_empty()
    {
        header_meta.push(format!("ID: {id}"));
    }

    let title = post
        .sub
        .as_deref()
        .map(decode_html_entities)
        .filter(|s| !s.trim().is_empty());

    let has_media = post.tim.is_some() || !post.attachments.is_empty();
    let (thumbnail_path, thumbnail_url) = if has_media
        && let Some(r) = repo
        && let Some(mk) = r.peek_media(is_private, &post.thread_thumb_ref_at(board_code, thread_no, 0))
    {
        match mk {
            MediaKey::Disk(p) => (Some(p), None),
            MediaKey::Ephemeral(u) => (None, Some(u)),
        }
    } else {
        (None, None)
    };

    let body_spans = build_chan_preview_body_spans(post, you_posts);

    QuoteHoverPreviewCard {
        author,
        header_meta,
        is_you,
        is_op: post.resto == 0,
        title,
        thumbnail_path,
        thumbnail_url,
        body_spans,
        status: QuoteHoverPreviewStatus::Ready,
    }
}

enum CrossThreadCacheLookup<'a> {
    Found {
        post: &'a Post,
        board: String,
        thread_no: u64,
    },
    FoundOwned {
        post: Box<Post>,
        board: String,
        thread_no: u64,
    },
    NotFound,
    Unloaded,
}

/// Single-source-of-truth 3-tier in-memory cross-thread lookup (per-tab `cross_threads`,
/// `!is_private` public repo cross-thread cache, and private/public negative caches) with zero
/// GUI-thread disk or SQLite I/O.
fn lookup_cross_thread_cache<'a>(
    state: Option<&'a TabSession>,
    repo: Option<&ChanRepository>,
    is_private: bool,
    clean_board: &str,
    known_thread_no: Option<u64>,
    target_no: u64,
    need_post_data: bool,
) -> CrossThreadCacheLookup<'a> {
    if let Some(st) = state {
        for ((ct_board, ct_tid), ct) in st.cross_threads() {
            if ct_board.eq_ignore_ascii_case(clean_board)
                && let Some(post) = ct.find_post(target_no)
            {
                return CrossThreadCacheLookup::Found {
                    post,
                    board: ct_board.clone(),
                    thread_no: *ct_tid,
                };
            }
        }
    }

    if !is_private && let Some(r) = repo {
        let resolved_tid = known_thread_no
            .or_else(|| r.lookup_public_post_thread_no(clean_board, target_no))
            .or(Some(target_no));
        if let Some(tid) = resolved_tid
            && let Some(ct) = r.get_public_cross_thread(clean_board, tid)
            && let Some(post) = ct.find_post(target_no)
        {
            return if need_post_data {
                CrossThreadCacheLookup::FoundOwned {
                    post: Box::new(post.clone()),
                    board: clean_board.to_string(),
                    thread_no: tid,
                }
            } else {
                CrossThreadCacheLookup::FoundOwned {
                    post: Box::new(Post::default()),
                    board: String::new(),
                    thread_no: tid,
                }
            };
        }
    }

    let child_key = crate::model::api::post::encode_cross_thread_child_key(clean_board, target_no);
    let is_not_found = state.is_some_and(|st| {
        st.negative_cross_posts()
            .contains(&(clean_board.to_string(), target_no))
            || matches!(
                st.cross_quote_states().get(&child_key),
                Some(crate::model::session::CrossQuoteState::NotFound { .. })
            )
    }) || (!is_private
        && repo.is_some_and(|r| r.is_public_negative_cross_post(clean_board, target_no)));
    if is_not_found {
        CrossThreadCacheLookup::NotFound
    } else {
        CrossThreadCacheLookup::Unloaded
    }
}

/// Returns `true` when a cross-thread quote target is already resolved in memory (per-tab or
/// `!is_private` public repo cache) or already recorded in a negative cache, so no debounced
/// network/archive fetch needs to be scheduled.
pub(crate) fn is_cross_thread_quote_resolved_or_negative(
    state: Option<&TabSession>,
    repo: &ChanRepository,
    is_private: bool,
    clean_board: &str,
    known_thread_no: Option<u64>,
    target_no: u64,
) -> bool {
    !matches!(
        lookup_cross_thread_cache(
            state,
            Some(repo),
            is_private,
            clean_board,
            known_thread_no,
            target_no,
            false,
        ),
        CrossThreadCacheLookup::Unloaded
    )
}

/// Resolves a Chan `QuoteHoverPreview` key strictly against in-memory state (`state`'s active
/// stream, per-tab `cross_threads`, `!is_private` public in-memory cross-thread cache, and
/// negative caches) without cloning any `Post`s on the local path or doing synchronous
/// disk/SQLite I/O on the GUI thread, returning a ready, loading, or unavailable card.
#[allow(clippy::too_many_arguments)]
pub fn resolve_chan_quote_hover_preview_card(
    key: &str,
    default_board: &str,
    state: &TabSession,
    repo: Option<&ChanRepository>,
    is_private: bool,
    ts_mode: TimestampDisplayMode,
) -> Option<QuoteHoverPreviewCard> {
    let target = parse_chan_quote_hover_key(key)?;
    match target {
        QuoteTarget::Local(no) => {
            if let Some(stream) = state.post_stream_with_board(default_board)
                && let Some(item) = stream
                    .iter()
                    .find(|it| it.post.stream_key() == no || it.post.no == no)
            {
                let is_you = state.you_posts().contains_key(&item.post.no);
                return Some(build_chan_post_preview_card(
                    item.post,
                    item.board_code,
                    item.thread_no,
                    is_you,
                    state.you_posts(),
                    repo,
                    is_private,
                    ts_mode,
                ));
            }
            for ((ct_board, ct_thread), ct) in state.cross_threads() {
                if let Some(post) = ct.find_post(no) {
                    let is_you = state.you_posts().contains_key(&post.no);
                    return Some(build_chan_post_preview_card(
                        post,
                        ct_board,
                        *ct_thread,
                        is_you,
                        state.you_posts(),
                        repo,
                        is_private,
                        ts_mode,
                    ));
                }
            }
            Some(QuoteHoverPreviewCard::unavailable(format!(
                "Post >>{} not found",
                format_post_key_display(no)
            )))
        }
        QuoteTarget::CrossThread {
            board_code: board,
            thread_no: ct_thread_no,
            post_no,
        } => {
            let target_no = post_no.unwrap_or(ct_thread_no);
            let known_tid = post_no.map(|_| ct_thread_no);
            let clean_board = board.trim_matches('/');

            match lookup_cross_thread_cache(
                Some(state),
                repo,
                is_private,
                clean_board,
                known_tid,
                target_no,
                true,
            ) {
                CrossThreadCacheLookup::Found {
                    post,
                    board,
                    thread_no,
                } => {
                    let is_you = state.you_posts().contains_key(&post.no);
                    Some(build_chan_post_preview_card(
                        post,
                        &board,
                        thread_no,
                        is_you,
                        state.you_posts(),
                        repo,
                        is_private,
                        ts_mode,
                    ))
                }
                CrossThreadCacheLookup::FoundOwned {
                    post,
                    board,
                    thread_no,
                } => {
                    let is_you = state.you_posts().contains_key(&post.no);
                    Some(build_chan_post_preview_card(
                        &post,
                        &board,
                        thread_no,
                        is_you,
                        state.you_posts(),
                        repo,
                        is_private,
                        ts_mode,
                    ))
                }
                CrossThreadCacheLookup::NotFound => Some(QuoteHoverPreviewCard::unavailable(
                    format!(">>>/{clean_board}/{target_no} — not found"),
                )),
                CrossThreadCacheLookup::Unloaded => Some(QuoteHoverPreviewCard::loading(format!(
                    "Loading >>>/{clean_board}/{target_no}…"
                ))),
            }
        }
        QuoteTarget::CrossBoard(_) | QuoteTarget::Url(_) => None,
    }
}

fn build_chan_preview_body_spans(
    post: &Post,
    you_posts: &std::collections::HashMap<u64, String>,
) -> Vec<RichTextSpan<()>> {
    let raw = post.com.as_deref().unwrap_or("");
    let clean = clean_html_comment(raw);
    let cleaned = annotate_quote_references(&clean, you_posts, Some(post.op_no()));
    if cleaned.trim().is_empty() {
        return Vec::new();
    }
    build_comment_rich_spans(&cleaned, &[])
        .into_iter()
        .map(|s| {
            let hover_preview_key = s.link.as_ref().and_then(chan_quote_hover_key);
            RichTextSpan {
                text: s.text,
                style: s.style,
                link: None,
                underline: s.underline,
                bold: s.bold,
                highlight: false,
                is_parent_ref: false,
                hover_preview_key,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::RichTextStyle;

    #[test]
    fn chan_quote_hover_key_roundtrips_local_and_cross_thread_targets() {
        let local = QuoteTarget::Local(12345);
        let k_local = chan_quote_hover_key(&local).expect("local key");
        assert_eq!(parse_chan_quote_hover_key(&k_local), Some(local));

        let cross_op = QuoteTarget::CrossThread {
            board_code: "g".to_string(),
            thread_no: 999,
            post_no: None,
        };
        let k_op = chan_quote_hover_key(&cross_op).expect("cross op key");
        assert_eq!(parse_chan_quote_hover_key(&k_op), Some(cross_op));

        let cross_reply = QuoteTarget::CrossThread {
            board_code: "v".to_string(),
            thread_no: 999,
            post_no: Some(1005),
        };
        let k_rep = chan_quote_hover_key(&cross_reply).expect("cross reply key");
        assert_eq!(parse_chan_quote_hover_key(&k_rep), Some(cross_reply));

        assert!(chan_quote_hover_key(&QuoteTarget::CrossBoard("a".to_string())).is_none());
        assert!(chan_quote_hover_key(&QuoteTarget::Url("https://example.com".to_string())).is_none());

        // Cross-thread inline target keys match both `>>>/g/999` (known_tid=0) and `>>>/g/500#p999` (known_tid=500).
        let nested_keys = chan_nested_hover_target_keys(true, "g", 500, 999);
        let k_short = chan_quote_hover_key(&QuoteTarget::CrossThread {
            board_code: "g".to_string(),
            thread_no: 999,
            post_no: None,
        })
        .expect("short cross key");
        let k_full = chan_quote_hover_key(&QuoteTarget::CrossThread {
            board_code: "g".to_string(),
            thread_no: 500,
            post_no: Some(999),
        })
        .expect("full cross key");
        assert!(nested_keys.contains(&k_short));
        assert!(nested_keys.contains(&k_full));
    }

    #[test]
    fn resolve_chan_quote_hover_preview_handles_local_loading_and_unavailable() {
        let post = Post {
            no: 42,
            resto: 0,
            name: "Alice".to_string(),
            com: Some("&gt;greentext line<br>hello world".to_string()),
            ..Post::default()
        };
        let mut state = TabSession::default();
        state.set_thread_data(Some(crate::model::api::Thread {
            posts: vec![post],
            ..Default::default()
        }));

        let local_card = resolve_chan_quote_hover_preview_card(
            "chan:local:42",
            "g",
            &state,
            None,
            false,
            TimestampDisplayMode::SystemTime,
        )
        .expect("local card");
        assert_eq!(local_card.status, QuoteHoverPreviewStatus::Ready);
        assert_eq!(local_card.author, "Alice");
        assert!(local_card.is_op);
        assert!(local_card
            .body_spans
            .iter()
            .any(|s| s.style == RichTextStyle::Quote));

        let missing = resolve_chan_quote_hover_preview_card(
            "chan:local:9999",
            "g",
            &state,
            None,
            false,
            TimestampDisplayMode::SystemTime,
        )
        .expect("missing card");
        assert!(matches!(missing.status, QuoteHoverPreviewStatus::Unavailable(_)));

        let loading = resolve_chan_quote_hover_preview_card(
            "chan:cross:v:500:501",
            "g",
            &state,
            None,
            false,
            TimestampDisplayMode::SystemTime,
        )
        .expect("loading card");
        assert!(matches!(loading.status, QuoteHoverPreviewStatus::Loading(_)));
    }

    #[test]
    fn resolve_chan_quote_hover_preview_resolves_archive_subpost_stream_key() {
        let subpost = Post {
            no: 12345,
            subnum: 1,
            resto: 42,
            name: "Ghost".to_string(),
            com: Some("ghost post body".to_string()),
            ..Post::default()
        };
        let encoded_key = subpost.stream_key();
        let mut state = TabSession::default();
        state.set_thread_data(Some(crate::model::api::Thread {
            posts: vec![subpost],
            ..Default::default()
        }));

        let card = resolve_chan_quote_hover_preview_card(
            &format!("chan:local:{encoded_key}"),
            "g",
            &state,
            None,
            false,
            TimestampDisplayMode::SystemTime,
        )
        .expect("subpost card");
        assert_eq!(card.status, QuoteHoverPreviewStatus::Ready);
        assert_eq!(card.author, "Ghost");
        assert!(card.header_meta.iter().any(|m| m == "No.12345,1"));
    }

    #[test]
    fn quote_hover_preview_body_strips_code_spoiler_and_redtext_delimiters() {
        let post = Post {
            no: 110688145,
            resto: 110687970,
            name: "Anonymous".to_string(),
            com: Some(
                concat!(
                    "<pre class=\"prettyprint\">{<br>  &quot;id&quot;: 1<br>}</pre><br>",
                    "<s>secret</s> **stars** ==red=="
                )
                .to_string(),
            ),
            ..Post::default()
        };
        let spans = build_chan_preview_body_spans(&post, &std::collections::HashMap::new());
        let rendered: String = spans.iter().map(|s| s.text.as_str()).collect();
        for tag in ["[code]", "[/code]", "[spoiler]", "[/spoiler]", "**", "=="] {
            assert!(
                !rendered.contains(tag),
                "Quote hover preview must not leak {tag:?}; got:\n{rendered}"
            );
        }
        assert!(spans.iter().any(|s| {
            s.style == scry_core::RichTextStyle::InlineCode && s.text.contains("\"id\": 1")
        }));
        assert!(spans.iter().any(|s| {
            s.style == scry_core::RichTextStyle::Spoiler { revealed: false } && s.text == "secret"
        }));
        assert!(spans.iter().any(|s| {
            s.style == scry_core::RichTextStyle::Danger && s.text == "red"
        }));
    }

    #[test]
    fn chan_parent_quote_reference_marks_immediate_parent_and_hover_preview_origin() {
        let mut spans = build_comment_rich_spans(">>100 and >>200 and >>999", &[]);
        assert!(chan_mark_parent_ref_spans(&mut spans, &[100, 200, 300]));
        let s100 = spans.iter().find(|s| s.text == ">>100").expect(">>100");
        let s200 = spans.iter().find(|s| s.text == ">>200").expect(">>200");
        let s999 = spans.iter().find(|s| s.text == ">>999").expect(">>999");
        assert!(!s100.is_parent_ref, "higher ancestor >>100 must not be marked");
        assert!(s200.is_parent_ref, "immediate parent >>200 must be marked");
        assert!(!s999.is_parent_ref, "unrelated >>999 must not be marked");

        let post = Post {
            no: 200,
            resto: 100,
            name: "Anonymous".to_string(),
            com: Some("&gt;&gt;100 reply to OP and &gt;&gt;999".to_string()),
            ..Post::default()
        };
        let preview = build_chan_post_preview_card(
            &post,
            "g",
            100,
            false,
            &std::collections::HashMap::new(),
            None,
            false,
            TimestampDisplayMode::SystemTime,
        )
        .with_parent_origin_key(Some(&chan_local_quote_hover_key(100)));
        assert!(
            preview
                .body_spans
                .iter()
                .any(|s| s.text.starts_with(">>100") && s.is_parent_ref),
            "QuoteHoverPreview must mark >>100 when opened from #100: {:?}",
            preview.body_spans
        );
        assert!(
            preview
                .body_spans
                .iter()
                .any(|s| s.text == ">>999" && !s.is_parent_ref),
            "QuoteHoverPreview must not mark unrelated >>999"
        );
    }
}
