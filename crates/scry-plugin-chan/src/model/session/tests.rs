#![cfg(test)]

use super::*;
use crate::model::api::Thread;
use crate::model::tab::ChanTabKindExt;

fn sample_thread() -> Thread {
    Thread {
        posts: vec![
            Post {
                no: 100,
                resto: 0,
                sub: Some("OP Subject".to_string()),
                com: Some("OP Comment".to_string()),
                tim: Some(1001),
                ext: Some(".jpg".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                com: Some(">>100 Text-only reply".to_string()),
                ..Default::default()
            },
            Post {
                no: 102,
                resto: 100,
                com: Some(">>101 Image reply".to_string()),
                tim: Some(1002),
                ext: Some(".png".to_string()),
                ..Default::default()
            },
            Post {
                no: 103,
                resto: 100,
                com: Some("Video reply".to_string()),
                tim: Some(1003),
                ext: Some(".webm".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

#[test]
fn test_tab_session_quote_nesting_and_pruning() {
    let mut session = TabSession::default();
    session.set_media_expanded_at_path(&[100, 101, 102], true);

    assert!(session.toggle_quote_at_path(vec![100], 101));
    assert!(session.toggle_quote_at_path(vec![100, 101], 102));
    assert_eq!(session.nested_quotes().len(), 2);

    // Unnesting [100] -> 101 must prune descendant nested_quotes and expanded_media
    assert!(!session.toggle_quote_at_path(vec![100], 101));
    assert!(session.nested_quotes().is_empty());
    assert!(session.is_media_expansion_empty());
}

#[test]
fn test_tab_session_media_toggle_and_all_inline_expand() {
    let mut session = TabSession::with_thread(sample_thread());
    let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

    // Image post expands then collapses
    match session.toggle_media_at_path(&kind, vec![100], &[], true) {
        MediaToggleOutcome::ExpandedImage {
            post,
            thread_no,
            board_code,
        } => {
            assert_eq!(post.no, 100);
            assert_eq!(thread_no, 100);
            assert_eq!(board_code, "g");
        }
        other => panic!("Expected ExpandedImage, got {:?}", other),
    }
    assert!(session.is_media_path_expanded(&[100]));

    assert!(matches!(
        session.toggle_media_at_path(&kind, vec![100], &[], true),
        MediaToggleOutcome::Collapsed
    ));
    assert!(!session.is_media_path_expanded(&[100]));

    // Video post returns OpenVideo without entering expanded_media
    match session.toggle_media_at_path(&kind, vec![103], &[], true) {
        MediaToggleOutcome::OpenVideo { post, .. } => assert_eq!(post.no, 103),
        other => panic!("Expected OpenVideo, got {:?}", other),
    }
    assert!(!session.is_media_path_expanded(&[103]));

    // Toggle all inline media expands non-video images (100, 102) without queuing video downloads
    let downloads = session.toggle_all_inline_media(&kind);
    assert_eq!(downloads.len(), 2);
    assert_eq!(session.expanded_media_paths(), vec![vec![100], vec![102]]);

    // Toggling again collapses all
    let downloads_after = session.toggle_all_inline_media(&kind);
    assert!(downloads_after.is_empty());
    assert!(session.is_media_expansion_empty());
}

#[test]
fn test_toggle_media_zoom_scoped_to_thread_container_and_archive() {
    let board_kind = TabKind::board("g", "4chan");
    let mut board_session = TabSession::with_board(IndexPage {
        threads: vec![PageThread {
            posts: sample_thread().posts,
            ..Default::default()
        }],
    });
    assert!(matches!(
        board_session.toggle_media_zoom_at_path(&board_kind, vec![100], &[], false),
        MediaToggleOutcome::None
    ));
    assert!(board_session.is_media_expansion_empty());

    let thread_kind = TabKind::thread("g", 100, "OP", "4chan");
    let mut thread_session = TabSession::with_thread(sample_thread());
    assert!(matches!(
        thread_session.toggle_media_zoom_at_path(&thread_kind, vec![100], &[], true),
        MediaToggleOutcome::ExpandedImage { .. }
    ));
    assert_eq!(
        thread_session.media_expansion_mode_at_path(&[100]),
        scry_core::MediaExpansionMode::FullResolution
    );
}

#[test]
fn test_tab_session_view_mode_jump_and_copy_resolution() {
    let mut session = TabSession::with_thread(sample_thread());
    session.focus_item(1); // Text-only post 101
    let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

    assert_eq!(
        session.focused_text_for_copy(&kind, &[]).as_deref(),
        Some(">>100 Text-only reply")
    );

    // Switching to ImagesOnly advances focus from text-only post 101 (idx 1) to image post 102 (idx 2)
    session.apply_view_mode(ThreadViewMode::ImagesOnly, "g", &[]);
    assert_eq!(session.focused_idx(), 2);
    assert_eq!(session.pending_scroll_target(), Some(102));

    // Jump to OP post 100 records jump history from post 102
    session.set_scroll_y(285.0);
    assert_eq!(session.jump_to_local_post(100), Some(0));
    assert_eq!(session.focused_idx(), 0);
    assert_eq!(session.jump_list().len(), 1);
    assert_eq!(session.jump_list().entries()[0].item_key, 102);
    assert_eq!(session.jump_list().entries()[0].scroll_y, 285.0);
}

#[test]
fn test_tab_session_navigation_nesting_and_search_stepping() {
    use scry_plugin_sdk::{ScrollAlignMode, ScrollOp, ScrollSlot};

    let mut session = TabSession::with_thread(sample_thread());
    session.set_unread_counts(3, 0);
    let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

    // NavigateNext advances focus and decrements unread_count
    let nav1 = session.navigate_next(&kind, &[]);
    assert_eq!(
        nav1.scroll,
        Some(ScrollOp::AlignItem {
            item_key: 101,
            sub_path: None,
            slot: ScrollSlot::Body,
            mode: ScrollAlignMode::FocusStep { is_down: true },
        })
    );
    assert_eq!(session.focused_idx(), 1);
    assert_eq!(session.unread_count(), 2);

    // NavigateBottom selects last visible post and clears unread_count
    let nav_bot = session.navigate_bottom(&kind, &[]);
    assert_eq!(nav_bot.scroll, Some(ScrollOp::SnapBottom));
    assert_eq!(session.focused_idx(), 3);
    assert_eq!(session.unread_count(), 0);

    // NavigateTop selects first visible post (respecting ImagesOnly)
    session.set_view_mode_raw(ThreadViewMode::ImagesOnly);
    session.set_search_filter("102".to_string());
    let nav_top = session.navigate_top(&kind, &[]);
    assert_eq!(nav_top.scroll, Some(ScrollOp::SnapTop));
    assert_eq!(session.focused_idx(), 2);
    session.set_view_mode_raw(ThreadViewMode::All);
    session.set_search_filter(String::new());

    // Root post nesting ('c') on post 101 (quotes 100, replied to by 102)
    session.focus_item(1);
    assert!(session.toggle_root_post_nesting(&kind));
    assert_eq!(
        session.nested_quotes(),
        &[(vec![101], 100), (vec![101], 102)]
    );

    // NavigateNested ('J' / 'K') cycles through nested paths and back to root
    assert_eq!(
        session.navigate_nested(&kind, true).scroll,
        Some(ScrollOp::AlignItem {
            item_key: 101,
            sub_path: Some(vec![101, 100]),
            slot: ScrollSlot::Body,
            mode: ScrollAlignMode::FocusStep { is_down: true },
        })
    );
    assert_eq!(
        session.navigate_nested(&kind, true).scroll,
        Some(ScrollOp::AlignItem {
            item_key: 101,
            sub_path: Some(vec![101, 102]),
            slot: ScrollSlot::Body,
            mode: ScrollAlignMode::FocusStep { is_down: true },
        })
    );
    assert_eq!(
        session.navigate_nested(&kind, true).scroll,
        Some(ScrollOp::AlignItem {
            item_key: 101,
            sub_path: None,
            slot: ScrollSlot::Body,
            mode: ScrollAlignMode::FocusStep { is_down: true },
        })
    );

    // In-page search match stepping ('n' / 'N')
    session.set_in_page_search_query("reply".to_string());
    let step1 = session.step_search_match(&kind, &[], true);
    assert_eq!(
        step1.scroll,
        Some(ScrollOp::AlignItem {
            item_key: 102,
            sub_path: None,
            slot: ScrollSlot::Body,
            mode: ScrollAlignMode::FocusStep { is_down: true },
        })
    );
    assert_eq!(session.focused_idx(), 2);
}

#[test]
fn test_container_unread_progress_and_child_reconciliation() {
    let merged = TabSession::build_merged_posts(vec![(
        "g".to_string(),
        100,
        sample_thread(),
    )]);
    assert_eq!(merged.len(), 4);

    let mut container_session = TabSession::with_merged(merged);
    container_session.focus_item(1); // Reached up to post 101 (index 1), leaving 102 and 103 unread in container
    let progress = container_session
        .compute_container_unread_progress()
        .expect("progress should exist");
    assert!(!progress.is_at_bottom);
    assert_eq!(
        progress.max_seen_per_thread.get(&(
            crate::model::api::SiteId::four_chan(),
            "g".to_string(),
            100,
        )),
        Some(&101)
    );
    assert_eq!(
        progress
            .remaining_in_container
            .get(&(crate::model::api::SiteId::four_chan(), "g".to_string(), 100)),
        Some(&2)
    );

    let mut child_session = TabSession::with_thread(sample_thread());
    child_session.set_unread_counts(3, 0);
    let new_unread = child_session.reconcile_child_unread(3, Some(101), 2, false);
    assert_eq!(new_unread, 2);
    assert_eq!(child_session.unread_count(), 2);
}

#[test]
fn test_activate_selected_and_nested_video_toggle() {
    let mut thread = sample_thread();
    // Make post 102 a .webm video
    thread.posts[2].ext = Some(".webm".to_string());
    let mut session = TabSession::with_thread(thread);
    session.focus_reply_item(1, vec![101, 102]);
    let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

    // Activating Enter/o on a nested video post returns OpenVideo without polluting expanded_media
    match session.activate_selected(&kind, &[]) {
        SelectionAction::MediaToggled(MediaToggleOutcome::OpenVideo { post, .. }) => {
            assert_eq!(post.no, 102);
        }
        other => panic!("Expected OpenVideo on nested video post, got {:?}", other),
    }
    assert!(session.is_media_expansion_empty());
}

#[test]
fn test_pending_frame_request_and_comment_hydration_windows() {
    let mut session = TabSession::with_thread(sample_thread());
    session.set_pending_scroll_target(100);
    session.set_pending_media_check(vec![102]);
    assert!(session.has_pending_frame_request());
    assert_eq!(
        session.take_pending_frame_request(),
        Some(PendingFrameRequest::ScrollToPost(100))
    );
    assert_eq!(
        session.take_pending_frame_request(),
        Some(PendingFrameRequest::CheckExpandedMedia {
            path: vec![102],
            attachment_idx: 0,
        })
    );
    session.set_pending_collapse_check(vec![101]);
    assert_eq!(
        session.take_pending_frame_request(),
        Some(PendingFrameRequest::CheckCollapsedCard(vec![101]))
    );
    assert!(!session.has_pending_frame_request());
}

#[test]
fn test_post_selection_and_screenshot_request_resolution() {
    let mut session = TabSession::with_thread(sample_thread());
    session.focus_item(1); // Post #101
    let thread_kind =
        TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

    // 1. Focused post fallback when selected_posts is empty
    let plan_focused = session
        .resolve_screenshot_request(
            &thread_kind,
            "/g/ - OP",
            &[],
            ScreenshotScope::SelectedOrFocused,
        )
        .expect("should resolve focused post screenshot plan");
    assert_eq!(plan_focused.post_nos, vec![101]);
    assert_eq!(plan_focused.single_thread, Some(("g".to_string(), 100)));
    assert!(
        plan_focused.filename.ends_with("-g-100-p101.png"),
        "Expected default single-post filename to end with '-g-100-p101.png', got '{}'",
        plan_focused.filename
    );
    assert_eq!(plan_focused.filename.len(), 14 + "-g-100-p101.png".len());
    assert!(plan_focused.filename[..14].chars().all(|c| c.is_ascii_digit()));

    // 2. Multi-post selection preserves visible stream order even if marked out-of-order
    assert!(session.toggle_post_selection(103));
    assert_eq!(
        session.toggle_focused_post_selection(&thread_kind, &[]),
        Some((101, true))
    );
    assert!(session.is_post_selected(101));
    assert!(session.is_post_selected(103));

    let plan_selected = session
        .resolve_screenshot_request(
            &thread_kind,
            "/g/ - OP",
            &[],
            ScreenshotScope::SelectedOrFocused,
        )
        .expect("should resolve multi-post screenshot plan");
    assert_eq!(plan_selected.post_nos, vec![101, 103]);
    assert_eq!(plan_selected.single_thread, Some(("g".to_string(), 100)));
    assert!(
        plan_selected.filename.ends_with("-g-100-selected-101-103.png"),
        "Got '{}'",
        plan_selected.filename
    );
    // Selection remains intact after resolving screenshot
    assert_eq!(session.selected_posts().len(), 2);

    // 3. Entire thread in All mode and ImagesOnly mode
    let plan_all_thread = session
        .resolve_screenshot_request(
            &thread_kind,
            "/g/ - OP",
            &[],
            ScreenshotScope::EntireThread,
        )
        .expect("should resolve entire thread screenshot plan in All mode");
    assert!(plan_all_thread.filename.ends_with("-g-100-all.png"));

    session.set_view_mode_raw(ThreadViewMode::ImagesOnly);
    let plan_images_thread = session
        .resolve_screenshot_request(
            &thread_kind,
            "/g/ - OP",
            &[],
            ScreenshotScope::EntireThread,
        )
        .expect("should resolve entire thread screenshot plan");
    assert_eq!(plan_images_thread.post_nos, vec![100, 102, 103]);
    assert!(plan_images_thread.filename.ends_with("-g-100-images.png"));

    // 4. Multi-thread Container resolves single_thread = None when posts span multiple threads
    let mut t2 = sample_thread();
    for p in &mut t2.posts {
        p.no += 1000;
        if p.resto != 0 {
            p.resto = 1100;
        }
    }
    let merged = TabSession::build_merged_posts(vec![
        ("g".to_string(), 100, sample_thread()),
        ("v".to_string(), 1100, t2),
    ]);
    let mut container_session = TabSession::with_merged(merged);
    container_session.set_view_mode_raw(ThreadViewMode::Gallery);
    let container_plan = container_session
        .resolve_screenshot_request(
            &TabKind::Container,
            "Tech & Vidya",
            &[],
            ScreenshotScope::EntireThread,
        )
        .expect("should resolve container screenshot plan");
    assert_eq!(container_plan.single_thread, None);
    assert!(
        container_plan
            .filename
            .ends_with("-container-tech-vidya-gallery.png"),
        "Got '{}'",
        container_plan.filename
    );

    // 4b. Custom ScreenshotFilenameConfig templates and deterministic timestamp formatting
    let custom_cfg = ScreenshotFilenameConfig {
        thread_template: "{board}-{thread}-{target}-{%Y-%m-%d}".to_string(),
        container_template: "group-{title}-{target}".to_string(),
        target_single_post: "post-{post}".to_string(),
        target_selected_posts: "range-{first}-to-{last}-({count})".to_string(),
        target_full_stream: "full-{mode}".to_string(),
    };
    let custom_single_plan = session
        .resolve_screenshot_request_with_config(
            &thread_kind,
            "/g/ - OP",
            &[],
            ScreenshotScope::SelectedOrFocused,
            &custom_cfg,
        )
        .unwrap();
    assert!(
        custom_single_plan.filename.starts_with("g-100-post-103-"),
        "Got '{}'",
        custom_single_plan.filename
    );
    session.set_view_mode_raw(ThreadViewMode::All);
    let custom_sel_plan = session
        .resolve_screenshot_request_with_config(
            &thread_kind,
            "/g/ - OP",
            &[],
            ScreenshotScope::SelectedOrFocused,
            &custom_cfg,
        )
        .unwrap();
    assert!(
        custom_sel_plan
            .filename
            .starts_with("g-100-range-101-to-103-(2)-"),
        "Got '{}'",
        custom_sel_plan.filename
    );
    let custom_cont_plan = container_session
        .resolve_screenshot_request_with_config(
            &TabKind::Container,
            "Tech & Vidya",
            &[],
            ScreenshotScope::EntireThread,
            &custom_cfg,
        )
        .unwrap();
    assert_eq!(
        custom_cont_plan.filename,
        "group-tech-vidya-full-gallery.png"
    );
    let fn_ctx = build_chan_screenshot_filename_context(
        "4chan",
        Some(&("g".to_string(), 100)),
        "/g/ - OP",
        "",
        ScreenshotScope::SelectedOrFocused,
        &[101],
        ThreadViewMode::All,
    );
    assert_eq!(
        ScreenshotFilenameConfig::default().format_filename_utc(&fn_ctx, 1_700_000_000),
        "20231114221320-g-100-p101.png"
    );

    // 5. Escape (clear_active_overlays) clears selected_posts before expanded_media
    session.set_media_expanded_at_path(&[100], true);
    session.clear_active_overlays(&thread_kind, &[], false);
    assert!(session.selected_posts().is_empty());
    assert_eq!(session.stream().expanded_media.len(), 1);

    // 6. Screenshot status pill auto-expires only after max_age
    session.set_screenshot_status(Some("📸 Saved screenshot_100_all.png".to_string()));
    let set_at = session
        .screenshot_status_set_at()
        .expect("timestamp recorded");
    assert!(!session.expire_screenshot_status_if_older_than(
        set_at + std::time::Duration::from_secs(1),
        std::time::Duration::from_millis(2800),
    ));
    assert!(session.screenshot_status().is_some());
    assert!(session.expire_screenshot_status_if_older_than(
        set_at + std::time::Duration::from_secs(3),
        std::time::Duration::from_millis(2800),
    ));
    assert!(session.screenshot_status().is_none());
    assert!(session.screenshot_status_set_at().is_none());
}

#[test]
fn test_selected_only_view_mode_visibility_and_navigation() {
    let mut session = TabSession::with_thread(Thread {
        posts: vec![
            Post {
                no: 100,
                com: Some("First".into()),
                ..Default::default()
            },
            Post {
                no: 101,
                com: Some("Second".into()),
                ..Default::default()
            },
            Post {
                no: 102,
                com: Some("Third".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    session.focus_item(1); // #101 is not selected
    session.toggle_post_selection(100);
    session.toggle_post_selection(102);

    session.apply_view_mode(ThreadViewMode::SelectedOnly, "g", &[]);
    assert_eq!(session.view_mode(), ThreadViewMode::SelectedOnly);
    assert_eq!(session.focused_idx(), 2); // advanced from #101 to #102

    let tab_kind = TabKind::thread("g", 100, "", "4chan");
    session.navigate_prev(&tab_kind, &[]);
    assert_eq!(session.focused_idx(), 0); // skipped #101 to #100
    session.navigate_next(&tab_kind, &[]);
    assert_eq!(session.focused_idx(), 2); // skipped #101 to #102

    session.clear_post_selection();
    assert_eq!(
        session.view_mode(),
        ThreadViewMode::All,
        "Clearing post selection while in SelectedOnly mode should return to All mode"
    );
}

#[test]
fn test_cli_screenshot_request_and_required_media_posts() {
    let (cli_session, cli_kind, plan) = TabSession::from_cli_screenshot_request(
        "g",
        100,
        sample_thread(),
        &[100, 101],
        ThreadViewMode::All,
        true,
        800.0,
    )
    .expect("CLI screenshot request should resolve");
    assert_eq!(plan.post_nos, vec![100, 101]);
    let media_posts = cli_session.required_media_posts(&cli_kind, &plan);
    assert_eq!(media_posts.len(), 1);
    assert_eq!(media_posts[0].no, 100);
}

#[test]
fn test_post_draft_and_deletion_domain_workflows() {
    let mut session = TabSession::with_thread(sample_thread());

    // 1. Draft submission validation & preparation
    assert!(
        session
            .update_draft(|d| d.prepare_submission("g", None, "pwd123"))
            .is_none()
    );
    assert_eq!(
        session.draft().status_error.as_deref(),
        Some("Please enter a comment or attach a file.")
    );

    session.update_draft(|d| d.comment = "Hello thread".to_string());
    assert!(
        session
            .update_draft(|d| d.prepare_submission("g", None, "pwd123"))
            .is_none()
    );
    assert_eq!(
        session.draft().status_error.as_deref(),
        Some("New threads require a file attachment.")
    );

    let (req, sub, com) = session
        .update_draft(|d| d.prepare_submission("/g/", Some(100), "pwd123"))
        .expect("reply submission should prepare");
    assert_eq!(req.board, "g");
    assert_eq!(req.resto, 100);
    assert_eq!(sub, "");
    assert_eq!(com, "Hello thread");
    assert!(session.draft().is_submitting);

    // 2. Submission outcome records (You) post and clears draft
    let outcome = PostSubmissionOutcome {
        board: "g".to_string(),
        thread_no: 100,
        post_no: 100,
        set_cookies: Vec::new(),
    };
    session.apply_submission_outcome(Ok(&outcome), "pwd123", false);
    assert!(session.is_you_post(100));
    assert!(!session.draft().is_submitting);
    assert_eq!(
        session.draft().status_info.as_deref(),
        Some("✓ Posted #100!")
    );

    // 3. Delete request preparation & completion marks post deleted
    session.open_delete_confirmation(100, "g", true, "fallback");
    let del_req = session
        .prepare_delete_request(true)
        .expect("delete request should prepare");
    assert_eq!(del_req.post_no, 100);
    assert!(del_req.image_only);
    assert!(session.apply_delete_outcome(100, true, Ok(())));
    assert!(session.delete_confirm().is_none());
    assert_eq!(
        session.thread_data().unwrap().posts[0].filedeleted,
        Some(1)
    );
}

#[test]
fn test_clamp_focus_to_viewport_with_estimator_symmetrical_edge_clamping() {
    let mut posts = Vec::new();
    for i in 0..20u64 {
        let no = 1000 + i;
        posts.push(Post {
            no,
            resto: if i == 0 { 0 } else { 1000 },
            com: Some("Line 1\nLine 2\nLine 3\nLine 4".to_string()),
            ..Default::default()
        });
    }
    let kind = TabKind::thread("g", 1000, "Viewport Clamp", "4chan");
    let mut session = TabSession::with_thread(Thread::new(posts));
    session.set_viewport_size(900.0, 600.0);
    session.focus_reply_item(0, vec![1000, 1001]);
    let fixed_estimator =
        |_s: &TabSession, _item: &StreamPostRef<'_>, _is_cont: bool, _idx: &StreamIndexData| {
            200.0_f32
        };

    session.set_scroll_y(60.0);
    assert!(
        !session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator),
        "focused_idx must remain unchanged while post 0 is still substantially visible"
    );
    assert_eq!(session.focused_idx(), 0);
    assert_eq!(session.focused_nested_path(), Some(&[1000, 1001][..]));

    session.set_scroll_y(540.0);
    assert!(session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator));
    assert!(
        (2..=4).contains(&session.focused_idx()),
        "Expected topmost visible post around index 2..=4 at scroll_y=540, got {}",
        session.focused_idx()
    );
    assert!(session.focused_nested_path().is_none());

    session.set_scroll_y(2200.0);
    session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator);
    assert!(session.focused_idx() >= 7);

    session.set_scroll_y(0.0);
    assert!(session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator));
    assert!(
        (1..=3).contains(&session.focused_idx()),
        "Scrolling up to [0, 600] must clamp to the bottommost substantially visible post in [0, 600], got {}",
        session.focused_idx()
    );
}

#[test]
fn test_quote_post_with_context_auto_sets_or_locks_destination_and_cross_board_syntax() {
    let mut session = TabSession::default();

    // 1. Closed draft -> auto-sets Reply destination and inserts >>post_no
    session.quote_post_with_context_into_draft(1005, "g", 1000, None, "Anon");
    assert!(session.draft().is_open);
    assert_eq!(session.draft().name, "Anon");
    assert_eq!(
        session.draft().destination,
        Some(PostDestination::Reply {
            board_code: "g".to_string(),
            thread_no: 1000,
        })
    );
    assert_eq!(session.draft().comment, ">>1005\n");

    // 2. Open with empty content -> still auto-retargets Reply destination
    session.update_draft(|d| d.comment.clear());
    session.quote_post_with_context_into_draft(2009, "a", 2000, None, "Anon");
    assert_eq!(
        session.draft().destination,
        Some(PostDestination::Reply {
            board_code: "a".to_string(),
            thread_no: 2000,
        })
    );
    assert_eq!(session.draft().comment, ">>2009\n");

    // 3. Open with non-empty content -> locks PostDestination!
    // Same-board quote uses >>no; cross-board quote uses >>>/board/no
    session.quote_post_with_context_into_draft(2015, "A", 2099, None, "Anon");
    assert_eq!(
        session.draft().destination,
        Some(PostDestination::Reply {
            board_code: "a".to_string(),
            thread_no: 2000,
        }),
        "Non-empty draft must keep destination locked to #2000"
    );
    assert_eq!(session.draft().comment, ">>2009\n>>2015\n");

    session.quote_post_with_context_into_draft(3050, "g", 3000, Some("cross quote"), "Anon");
    assert_eq!(
        session.draft().destination,
        Some(PostDestination::Reply {
            board_code: "a".to_string(),
            thread_no: 2000,
        }),
        "Non-empty draft must keep destination locked across boards"
    );
    assert_eq!(
        session.draft().comment,
        ">>2009\n>>2015\n>>>/g/3050\n> cross quote\n"
    );

    // 4. Cursor-positioned quoting: moving cursor to start (0) or middle inserts at cursor, not end!
    session.update_draft(|d| d.set_comment_cursor_bytes(0, 0));
    session.quote_post_with_context_into_draft(2001, "a", 2000, None, "Anon");
    assert_eq!(
        session.draft().comment,
        ">>2001\n>>2009\n>>2015\n>>>/g/3050\n> cross quote\n"
    );
    assert_eq!(
        session.draft().comment_cursor,
        Some((7, 7)),
        "Cursor must advance immediately after inserted quote at index 7"
    );

    // Consecutive quote without moving cursor inserts right after `>>2001\n` (still before `>>2009`)!
    session.quote_post_with_context_into_draft(2002, "a", 2000, None, "Anon");
    assert_eq!(
        session.draft().comment,
        ">>2001\n>>2002\n>>2009\n>>2015\n>>>/g/3050\n> cross quote\n"
    );
    assert_eq!(session.draft().comment_cursor, Some((14, 14)));
}

#[test]
fn test_merge_background_you_posts_preserves_live_toggle_marks_unmarks_submissions_and_ghost_posts() {
    let mut initial_thread = sample_thread();
    initial_thread.posts.push(Post {
        no: 104,
        resto: 100,
        deleted: Some(1),
        com: Some("Local GhostPost".to_string()),
        ..Default::default()
    });
    let mut session = TabSession::with_thread(initial_thread);

    // 1. Initial background SQLite load brings {100, 101}
    let mut initial_db = HashMap::new();
    initial_db.insert(100, "pw_db".to_string());
    initial_db.insert(101, "pw_db".to_string());
    assert!(session.merge_single_board_you_posts("g", initial_db.clone()));
    assert!(session.you_posts_loaded());
    assert!(session.is_you_post(100));
    assert!(session.is_you_post(101));

    // 2. While a background auto-update is in flight (carrying stale `initial_db = {100, 101}`):
    //    - User unmarks #101 via ToggleYou
    //    - User marks #102 via ToggleYou
    //    - User submits new post #105 via QuickReply
    //    - GhostPost #104 has in-memory (You)
    session.apply_you_post_toggle(101, false, "");
    session.apply_you_post_toggle(102, true, "pw_manual");
    let sub_outcome = PostSubmissionOutcome {
        board: "g".to_string(),
        thread_no: 100,
        post_no: 105,
        set_cookies: Vec::new(),
    };
    session.apply_submission_outcome(Ok(&sub_outcome), "pw_sub", false);
    session.record_live_you_post_for_site(
        &crate::model::api::SiteId::four_chan(),
        Some("g"),
        104,
        "pw_ghost",
    );

    // Remote update arrives without GhostPost #104 and with new reply #106 quoting >>102 (manual You)
    let mut remote_update = sample_thread();
    remote_update.posts.push(Post {
        no: 106,
        resto: 100,
        com: Some(">>102 replying to manual (You)".to_string()),
        ..Default::default()
    });
    remote_update.warm_index();

    let reconciled_thread = session.merge_in_flight_ghost_posts(remote_update);
    session.merge_single_board_you_posts("g", initial_db.clone());
    let (_dead, unread, _target, _init) = session.apply_loaded_thread(reconciled_thread, false, 0);
    assert_eq!(unread, 1);

    assert!(session.is_you_post(100), "DB (You) #100 must remain");
    assert!(
        !session.is_you_post(101),
        "Manually unmarked #101 must NOT be resurrected by stale background SQLite map"
    );
    assert_eq!(
        session.you_posts().get(&102).map(String::as_str),
        Some("pw_manual"),
        "Manually marked #102 must survive background SQLite merge"
    );
    assert_eq!(
        session.you_posts().get(&105).map(String::as_str),
        Some("pw_sub"),
        "In-flight submitted post #105 must survive background SQLite merge"
    );
    assert_eq!(
        session.you_posts().get(&104).map(String::as_str),
        Some("pw_ghost"),
        "In-memory GhostPost #104 (You) must survive background SQLite merge"
    );
    assert!(
        session
            .thread_data()
            .and_then(|t| t.find_post(104))
            .is_some_and(|p| p.is_deleted()),
        "In-memory GhostPost #104 must survive incoming thread update"
    );
    assert_eq!(
        session.unread_you_count(), 1,
        "New post #106 quoting manual (You) #102 must count toward unread_you_count"
    );

    // 3. Re-marking #101 clears tombstone and persists across subsequent merges
    session.apply_you_post_toggle(101, true, "pw_remark");
    session.merge_single_board_you_posts("g", HashMap::new());
    assert_eq!(
        session.you_posts().get(&101).map(String::as_str),
        Some("pw_remark")
    );
}

#[test]
fn test_session_revisions_dirty_posts_ring_buffer_and_session_transitions() {
    use scry_plugin_sdk::{ScrollAlignMode, ScrollOp, ScrollSlot};

    let mut session = TabSession::default();
    assert_eq!(session.revisions(), SessionRevisions::default());
    assert_eq!(session.dirty_posts_since(0), DirtyPosts::None);

    // 1. Loading a thread bumps route_epoch, stream_items_epoch, comments_epoch, layout_epoch -> DirtyPosts::All
    session.set_thread_data(Some(sample_thread()));
    let r1 = session.revisions();
    assert!(r1.route_epoch >= 1);
    assert!(r1.stream_items_epoch >= 1);
    assert!(r1.comments_epoch >= 1);
    assert!(r1.layout_epoch >= 1);
    assert_eq!(session.dirty_posts_since(0), DirtyPosts::All);
    assert_eq!(session.dirty_posts_since(r1.layout_epoch), DirtyPosts::None);

    // 2. Toggling (You) on OP #100 (quoted by #101) bumps comments_epoch + layout_epoch
    //    and records ONLY [100, 101] in DirtyPosts::Posts!
    session.apply_you_post_toggle(100, true, "pw");
    let r2 = session.revisions();
    assert!(r2.comments_epoch > r1.comments_epoch);
    assert!(r2.layout_epoch > r1.layout_epoch);
    match session.dirty_posts_since(r1.layout_epoch) {
        DirtyPosts::Posts(posts) => {
            assert!(posts.contains(&100));
            assert!(posts.contains(&101));
            assert!(!posts.contains(&102));
            assert!(!posts.contains(&103));
        }
        other => panic!("Expected DirtyPosts::Posts([100, 101]), got {:?}", other),
    }
    assert_eq!(session.dirty_posts_since(r2.layout_epoch), DirtyPosts::None);

    // 3. Toggling media on #102 bumps layout_epoch (without bumping comments_epoch) and records [102]
    let kind = TabKind::thread("g", 100, "OP", "4chan");
    let _ = session.toggle_media_at_path(&kind, vec![102], &[], true);
    let r3 = session.revisions();
    assert_eq!(r3.comments_epoch, r2.comments_epoch);
    assert!(r3.layout_epoch > r2.layout_epoch);
    assert_eq!(
        session.dirty_posts_since(r2.layout_epoch),
        DirtyPosts::Posts(&[102])
    );

    // 4. Draft mutation bumps draft_epoch
    session.quote_post_into_draft(101, None, "Anon");
    let r4 = session.revisions();
    assert!(r4.draft_epoch > r3.draft_epoch);

    // 5. Navigation returns SessionTransition with direct ScrollOp + TabBadge and bumps focus_epoch
    session.set_unread_counts(3, 1);
    let tr = session.navigate_next(&kind, &[]);
    let r5 = session.revisions();
    assert!(r5.focus_epoch > r4.focus_epoch);
    assert_eq!(
        tr.scroll,
        Some(ScrollOp::AlignItem {
            item_key: 101,
            sub_path: None,
            slot: ScrollSlot::Body,
            mode: ScrollAlignMode::FocusStep { is_down: true },
        })
    );
    assert_eq!(tr.badge.as_ref().map(|b| b.primary_count), Some(2));

    // 6. Ring buffer overflow (> DIRTY_POST_RING_CAPACITY = 64) degrades old seen_epoch to DirtyPosts::All
    //    while recent seen_epoch still receives exact DirtyPosts::Posts slice!
    let before_burst = session.revisions().layout_epoch;
    let mut mid_epoch = 0;
    for i in 0..70u64 {
        session.invalidate_post_layout(5000 + i);
        if i == 64 {
            mid_epoch = session.revisions().layout_epoch;
        }
    }
    assert_eq!(
        session.dirty_posts_since(before_burst),
        DirtyPosts::All,
        "seen_epoch behind 64-entry ring capacity must degrade to DirtyPosts::All"
    );
    assert_eq!(
        session.dirty_posts_since(mid_epoch),
        DirtyPosts::Posts(&[5065, 5066, 5067, 5068, 5069]),
        "recent seen_epoch within ring capacity must return exact dirty post slice"
    );
}

#[test]
fn test_format_last_refreshed_pill_at_same_day_same_year_and_prior_year() {
    use chrono::TimeZone as _;

    let now_local = chrono::Local
        .with_ymd_and_hms(2026, 6, 15, 14, 30, 0)
        .single()
        .unwrap();

    assert_eq!(
        scry_plugin_sdk::format_last_refreshed_pill_at(None, scry_core::TimestampDisplayMode::SystemTime, now_local),
        None
    );

    // Same local date -> "Refreshed HH:MM" in SystemTime, relative in Relative / RelativeRecent
    let same_day = chrono::Local
        .with_ymd_and_hms(2026, 6, 15, 9, 5, 0)
        .single()
        .unwrap();
    assert_eq!(
        scry_plugin_sdk::format_last_refreshed_pill_at(
            Some(same_day.timestamp()),
            scry_core::TimestampDisplayMode::SystemTime,
            now_local,
        )
        .as_deref(),
        Some("Refreshed 09:05")
    );
    assert_eq!(
        scry_plugin_sdk::format_last_refreshed_pill_at(
            Some(same_day.timestamp()),
            scry_core::TimestampDisplayMode::Relative,
            now_local,
        )
        .as_deref(),
        Some("Refreshed 5h ago")
    );
    assert_eq!(
        scry_plugin_sdk::format_last_refreshed_pill_at(
            Some(same_day.timestamp()),
            scry_core::TimestampDisplayMode::RelativeRecent,
            now_local,
        )
        .as_deref(),
        Some("Refreshed 5h ago")
    );

    // Same local year, different date -> "Refreshed %b %d %H:%M" in SystemTime & RelativeRecent
    let same_year = chrono::Local
        .with_ymd_and_hms(2026, 3, 4, 18, 42, 0)
        .single()
        .unwrap();
    assert_eq!(
        scry_plugin_sdk::format_last_refreshed_pill_at(
            Some(same_year.timestamp()),
            scry_core::TimestampDisplayMode::SystemTime,
            now_local,
        )
        .as_deref(),
        Some("Refreshed Mar 04 18:42")
    );
    assert_eq!(
        scry_plugin_sdk::format_last_refreshed_pill_at(
            Some(same_year.timestamp()),
            scry_core::TimestampDisplayMode::RelativeRecent,
            now_local,
        )
        .as_deref(),
        Some("Refreshed Mar 04 18:42")
    );

    // Earlier year -> "Refreshed %Y-%m-%d %H:%M"
    let earlier_year = chrono::Local
        .with_ymd_and_hms(2025, 12, 31, 23, 59, 0)
        .single()
        .unwrap();
    assert_eq!(
        scry_plugin_sdk::format_last_refreshed_pill_at(
            Some(earlier_year.timestamp()),
            scry_core::TimestampDisplayMode::SystemTime,
            now_local,
        )
        .as_deref(),
        Some("Refreshed 2025-12-31 23:59")
    );
}

#[test]
fn test_nest_child_parent_and_sibling_level_navigation() {
    let thread = Thread::new(vec![
        Post {
            no: 100,
            resto: 0,
            time: 1000,
            com: Some("OP".to_string()),
            ..Default::default()
        },
        Post {
            no: 101,
            resto: 100,
            time: 1001,
            com: Some("&gt;&gt;100 first child".to_string()),
            ..Default::default()
        },
        Post {
            no: 102,
            resto: 100,
            time: 1002,
            com: Some("&gt;&gt;100 second child".to_string()),
            ..Default::default()
        },
        Post {
            no: 103,
            resto: 100,
            time: 1003,
            com: Some("&gt;&gt;101 first grandchild".to_string()),
            ..Default::default()
        },
        Post {
            no: 104,
            resto: 100,
            time: 1004,
            com: Some("&gt;&gt;101 second grandchild".to_string()),
            ..Default::default()
        },
        Post {
            no: 105,
            resto: 100,
            time: 1005,
            com: Some("standalone root reply".to_string()),
            ..Default::default()
        },
    ]);

    let thread_kind = TabKind::thread("g", 100, "Test", "4chan");
    let mut session = TabSession::with_thread(thread);
    let rev0 = session.revisions();

    // 1. `l` on root #100 auto-expands direct replies [101, 102] and focuses first child [100, 101]
    let (tr, cross) = session.navigate_nest_child(&thread_kind);
    assert!(cross.is_empty());
    assert_eq!(session.focused_idx(), 0);
    assert_eq!(session.focused_nested_path(), Some(&[100, 101][..]));
    assert!(tr.scroll.is_some(), "l must emit ScrollIntent");
    let rev1 = session.revisions();
    assert!(rev1.comments_epoch > rev0.comments_epoch);
    assert!(rev1.layout_epoch > rev0.layout_epoch);

    // 2. Repeated `l` on [100, 101] auto-expands direct replies [103, 104] and enters grandchild [100, 101, 103]
    let (tr, cross) = session.navigate_nest_child(&thread_kind);
    assert!(cross.is_empty());
    assert_eq!(session.focused_nested_path(), Some(&[100, 101, 103][..]));
    assert!(tr.scroll.is_some());

    // 3. `l` on leaf grandchild [100, 101, 103] (which has no children) is a safe no-op
    let (tr_leaf, _) = session.navigate_nest_child(&thread_kind);
    assert_eq!(session.focused_nested_path(), Some(&[100, 101, 103][..]));
    assert!(tr_leaf.scroll.is_none());

    // 4. `j`/`k` at depth 2 moves between siblings and clamps at first/last sibling without jumping to root
    let tr = session.navigate_next(&thread_kind, &[]);
    assert_eq!(session.focused_idx(), 0);
    assert_eq!(session.focused_nested_path(), Some(&[100, 101, 104][..]));
    assert!(tr.scroll.is_some());

    let tr_clamp_end = session.navigate_next(&thread_kind, &[]);
    assert_eq!(session.focused_idx(), 0, "j at last sibling must clamp and not jump root");
    assert_eq!(session.focused_nested_path(), Some(&[100, 101, 104][..]));
    assert!(tr_clamp_end.scroll.is_none());

    let tr = session.navigate_prev(&thread_kind, &[]);
    assert_eq!(session.focused_idx(), 0);
    assert_eq!(session.focused_nested_path(), Some(&[100, 101, 103][..]));
    assert!(tr.scroll.is_some());

    let tr_clamp_start = session.navigate_prev(&thread_kind, &[]);
    assert_eq!(session.focused_idx(), 0, "k at first sibling must clamp and not jump root");
    assert_eq!(session.focused_nested_path(), Some(&[100, 101, 103][..]));
    assert!(tr_clamp_start.scroll.is_none());

    // 5. `h` steps up depth 2 -> depth 1, and `j` at depth 1 moves to sibling [100, 102] and clamps
    let tr = session.navigate_nest_parent(&thread_kind);
    assert_eq!(session.focused_nested_path(), Some(&[100, 101][..]));
    assert!(tr.scroll.is_some());

    let tr = session.navigate_next(&thread_kind, &[]);
    assert_eq!(session.focused_idx(), 0);
    assert_eq!(session.focused_nested_path(), Some(&[100, 102][..]));
    assert!(tr.scroll.is_some());

    let tr_clamp_d1 = session.navigate_next(&thread_kind, &[]);
    assert_eq!(session.focused_idx(), 0);
    assert_eq!(session.focused_nested_path(), Some(&[100, 102][..]));
    assert!(tr_clamp_d1.scroll.is_none());

    // 6. `h` steps up depth 1 -> root -> no-op at root without collapsing open replies
    let open_edges_before = session.nested_quotes().to_vec();
    assert!(!open_edges_before.is_empty());

    let tr = session.navigate_nest_parent(&thread_kind);
    assert_eq!(session.focused_nested_path(), None);
    assert!(tr.scroll.is_some());
    assert_eq!(
        session.nested_quotes(),
        open_edges_before.as_slice(),
        "h returning to root must NOT collapse open replies"
    );

    let tr_root_noop = session.navigate_nest_parent(&thread_kind);
    assert_eq!(session.focused_nested_path(), None);
    assert!(tr_root_noop.scroll.is_none());
    assert_eq!(
        session.nested_quotes(),
        open_edges_before.as_slice(),
        "h at root must be a safe no-op and keep open replies intact"
    );

    // 7. Root-level `j`/`k` when sub_focus == None preserves normal root stepping
    let tr = session.navigate_next(&thread_kind, &[]);
    assert_eq!(session.focused_idx(), 1);
    assert_eq!(session.focused_nested_path(), None);
    assert!(tr.scroll.is_some());

    let tr = session.navigate_prev(&thread_kind, &[]);
    assert_eq!(session.focused_idx(), 0);
    assert_eq!(session.focused_nested_path(), None);
    assert!(tr.scroll.is_some());

    // 8. Board tab: `h` and `l` are safe no-ops and never toggle OP comment expansion
    let board_kind = TabKind::board("g", "4chan");
    let mut board_session = TabSession::default();
    board_session.set_board_data(Some(IndexPage {
        threads: vec![PageThread {
            posts: vec![
                Post {
                    no: 500,
                    resto: 0,
                    time: 2000,
                    com: Some("Board OP text".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 501,
                    resto: 500,
                    time: 2001,
                    com: Some("&gt;&gt;500 preview reply".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
    }));
    assert!(!board_session.is_comment_expanded(500));
    let (tr_l, cross_l) = board_session.navigate_nest_child(&board_kind);
    assert!(tr_l.scroll.is_none());
    assert!(cross_l.is_empty());
    assert_eq!(board_session.focused_nested_path(), None);
    assert!(board_session.nested_quotes().is_empty());
    assert!(!board_session.is_comment_expanded(500));

    let tr_h = board_session.navigate_nest_parent(&board_kind);
    assert!(tr_h.scroll.is_none());
    assert_eq!(board_session.focused_nested_path(), None);
    assert!(!board_session.is_comment_expanded(500));
}

#[test]
fn poster_id_counts_unique_ips_highlight_filter_jump_and_escape_clearing() {
    use crate::model::api::post::{
        capcode_badge_rgb, format_capcode_label, is_special_poster_id, poster_id_badge_rgb,
    };

    // 1. Pure color & capcode helpers
    assert_eq!(poster_id_badge_rgb("a1b2c3"), [0xa1, 0xb2, 0xc3]); // 8chan.moe 6-hex direct RGB
    assert_eq!(poster_id_badge_rgb("AbCd1234"), poster_id_badge_rgb("AbCd1234"));
    assert!(is_special_poster_id("Heaven"));
    assert!(is_special_poster_id("Mod"));
    assert!(!is_special_poster_id("AbCd1234"));
    assert_eq!(format_capcode_label("mod"), "## Mod");
    assert_eq!(format_capcode_label("admin_highlight"), "## Admin");
    assert_ne!(capcode_badge_rgb("mod"), capcode_badge_rgb("admin"));

    // 2. Thread with OP unique_ips + multiple posts per PosterId
    let kind = TabKind::View(ChanRoute::Thread {
        site: "4chan".to_string(),
        board_code: "pol".to_string(),
        thread_no: 100,
        title: String::new(),
    });
    let mut session = TabSession::default();
    session.set_thread_data(Some(Thread::new(vec![
        Post {
            no: 100,
            resto: 0,
            time: 1000,
            id: Some("AbCd1234".to_string()),
            unique_ips: Some(42),
            com: Some("OP".to_string()),
            ..Default::default()
        },
        Post {
            no: 101,
            resto: 100,
            time: 1001,
            id: Some("XyZ98765".to_string()),
            capcode: Some("mod".to_string()),
            com: Some("Reply 1".to_string()),
            ..Default::default()
        },
        Post {
            no: 102,
            resto: 100,
            time: 1002,
            id: Some("AbCd1234".to_string()),
            com: Some("OP follow-up".to_string()),
            ..Default::default()
        },
    ])));

    assert_eq!(session.poster_id_count("AbCd1234"), 2);
    assert_eq!(session.poster_id_count("XyZ98765"), 1);
    assert_eq!(session.stream_index().unique_poster_ids, 2);
    assert_eq!(
        session.thread_unique_posters_pill().as_deref(),
        Some("42 IPs")
    );

    // Fallback to "{N} IDs" when unique_ips is None (e.g. FoolFuuka archive)
    let mut archive_session = session.clone();
    if let Some(t) = archive_session.thread_data_mut() {
        t.posts[0].unique_ips = None;
    }
    assert_eq!(
        archive_session.thread_unique_posters_pill().as_deref(),
        Some("2 IDs")
    );

    // 3. Highlight in place populates highlighted_post_keys without hiding other posts
    //    and MUST NOT invalidate_all_layouts() (zero virtual-list reset / zero scroll shift).
    let layout_epoch_before = session.dirty_all_epoch();
    session.toggle_poster_id_highlight("AbCd1234");
    assert_eq!(
        session.dirty_all_epoch(),
        layout_epoch_before,
        "highlight-only PosterId toggle must not wipe cached card layouts"
    );
    assert_eq!(session.active_poster_id(), Some("AbCd1234"));
    assert!(!session.poster_id_filter_only());
    assert!(session.has_active_overlay());
    let vis = session.stream_visibility("pol", &[]);
    assert_eq!(vis.visible_indices, vec![0, 1, 2]);
    assert!(vis.highlighted_post_keys.contains(&100));
    assert!(!vis.highlighted_post_keys.contains(&101));
    assert!(vis.highlighted_post_keys.contains(&102));

    // 4. Next / prev jump wraps across matching posts only
    session.stream.focused_idx = 0;
    let _ = session.jump_to_poster_id(&kind, &[], true);
    assert_eq!(session.focused_idx(), 2);
    let _ = session.jump_to_poster_id(&kind, &[], true);
    assert_eq!(session.focused_idx(), 0);
    let _ = session.jump_to_poster_id(&kind, &[], false);
    assert_eq!(session.focused_idx(), 2);

    // 5. Filter-only narrows visible_indices strictly to matching PosterId
    session.toggle_poster_id_filter_only(None);
    assert!(session.poster_id_filter_only());
    let vis_only = session.stream_visibility("pol", &[]);
    assert_eq!(vis_only.visible_indices, vec![0, 2]);

    // 6. Escape (clear_active_overlays) clears highlight & filter
    session.clear_active_overlays(&kind, &[], false);
    assert_eq!(session.active_poster_id(), None);
    assert!(!session.poster_id_filter_only());
    assert_eq!(
        session.stream_visibility("pol", &[]).visible_indices,
        vec![0, 1, 2]
    );
}

#[test]
fn test_catalog_vim_grid_navigation_hjkl_and_ragged_last_row() {
    use crate::model::api::catalog::CatalogThread;
    let kind = TabKind::View(ChanRoute::Catalog {
        board_code: "g".to_string(),
        site: "4chan".to_string(),
    });
    let mut session = TabSession::default();
    // Width 640px -> avail_w = 608px -> 3 columns of 186px + 12px gap (3*186 + 2*12 = 582 <= 608 < 780)
    session.stream.viewport_width = 640.0;
    assert_eq!(session.catalog_grid_columns(), 3);

    // 7 threads -> rows: [0, 1, 2], [3, 4, 5], [6]
    let threads: Vec<CatalogThread> = (1..=7)
        .map(|i| CatalogThread {
            no: i * 100,
            sub: Some(format!("Thread {i}")),
            ..Default::default()
        })
        .collect();
    session.set_catalog_data(Some(threads));
    session.stream.focused_idx = 0;

    // `l` moves right within row 0 and emits thread stream_item_key (200, 300), NOT 0-based index
    let tr_r1 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Right);
    assert_eq!(session.focused_idx(), 1);
    assert!(matches!(
        tr_r1.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem {
            item_key: 200,
            mode: scry_plugin_sdk::ScrollAlignMode::FocusStep { is_down: true },
            ..
        })
    ));
    let tr_r2 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Right);
    assert_eq!(session.focused_idx(), 2);
    assert!(matches!(
        tr_r2.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem { item_key: 300, .. })
    ));
    let tr_r3 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Right);
    assert_eq!(session.focused_idx(), 2);
    assert!(tr_r3.scroll.is_none());

    // `j` moves down one row (2 -> 5, item_key=600), then onto ragged last row (5 -> 6, item_key=700), then SnapEnd
    let tr_d1 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Down);
    assert_eq!(session.focused_idx(), 5);
    assert!(matches!(
        tr_d1.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem {
            item_key: 600,
            mode: scry_plugin_sdk::ScrollAlignMode::FocusStep { is_down: true },
            ..
        })
    ));
    let tr_d2 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Down);
    assert_eq!(session.focused_idx(), 6);
    assert!(matches!(
        tr_d2.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem {
            item_key: 700,
            mode: scry_plugin_sdk::ScrollAlignMode::FocusStep { is_down: true },
            ..
        })
    ));
    let tr_d3 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Down);
    assert_eq!(session.focused_idx(), 6);
    assert!(matches!(
        tr_d3.scroll,
        Some(scry_plugin_sdk::ScrollOp::SnapBottom)
    ));

    // `k` moves up one row (6 -> 3, item_key=400 -> 0, item_key=100) and SnapStart at row 0
    let tr_u1 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Up);
    assert_eq!(session.focused_idx(), 3);
    assert!(matches!(
        tr_u1.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem {
            item_key: 400,
            mode: scry_plugin_sdk::ScrollAlignMode::FocusStep { is_down: false },
            ..
        })
    ));
    let tr_u2 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Up);
    assert_eq!(session.focused_idx(), 0);
    assert!(matches!(
        tr_u2.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem {
            item_key: 100,
            mode: scry_plugin_sdk::ScrollAlignMode::FocusStep { is_down: false },
            ..
        })
    ));
    let tr_u3 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Up);
    assert_eq!(session.focused_idx(), 0);
    assert!(matches!(
        tr_u3.scroll,
        Some(scry_plugin_sdk::ScrollOp::SnapTop)
    ));

    // `h` at col 0 stays at col 0; from col 1 (idx 4, key 500) moves left to col 0 (idx 3, key 400)
    let tr_l0 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Left);
    assert_eq!(session.focused_idx(), 0);
    assert!(tr_l0.scroll.is_none());
    session.stream.focused_idx = 4;
    let tr_l1 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Left);
    assert_eq!(session.focused_idx(), 3);
    assert!(matches!(
        tr_l1.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem {
            item_key: 400,
            mode: scry_plugin_sdk::ScrollAlignMode::FocusStep { is_down: false },
            ..
        })
    ));
}

#[test]
fn test_gallery_vim_grid_navigation_hjkl_multi_attachment_and_ragged_last_row() {
    use crate::model::api::post::{Post, PostAttachment};
    let kind = TabKind::View(ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 100,
        site: "4chan".to_string(),
        title: String::new(),
    });
    let mut session = TabSession::default();
    session.set_view_mode_raw(ThreadViewMode::Gallery);
    // Width 640px -> avail_w = 608px -> 3 columns of 190px + 12px gap (3*190 + 2*12 = 594 <= 608 < 796)
    session.stream.viewport_width = 640.0;
    assert_eq!(session.gallery_grid_columns(), 3);
    assert!(session.is_grid_view(&kind));

    // Build 4 posts yielding 7 gallery tiles:
    // - Post 0 (no=100): 2 attachments -> tiles 0, 1
    // - Post 1 (no=200): text-only (0 attachments) -> skipped in gallery
    // - Post 2 (no=300): 3 attachments -> tiles 2, 3, 4
    // - Post 3 (no=400): 2 attachments -> tiles 5, 6
    // Grid rows (cols=3):
    //   Row 0: [ (p0,a0), (p0,a1), (p2,a0) ]
    //   Row 1: [ (p2,a1), (p2,a2), (p3,a0) ]
    //   Row 2: [ (p3,a1) ]
    let make_att = |idx: usize, tim: u64| PostAttachment {
        index: idx,
        file_id: tim.to_string(),
        filename: format!("img_{tim}"),
        ext: ".jpg".to_string(),
        mime: None,
        fsize: 1024,
        w: Some(800),
        h: Some(600),
        tn_w: Some(150),
        tn_h: Some(112),
        md5: None,
        sha256: None,
        spoiler: false,
        remote_url: None,
        remote_thumb_url: None,
        is_archive_url: false,
        thumb: Default::default(),
        original: Default::default(),
    };
    let posts = vec![
        Post {
            no: 100,
            tim: Some(1000),
            filename: Some("img_1000".to_string()),
            ext: Some(".jpg".to_string()),
            attachments: vec![make_att(0, 1000), make_att(1, 1001)],
            ..Default::default()
        },
        Post {
            no: 200,
            com: Some("text only".to_string()),
            ..Default::default()
        },
        Post {
            no: 300,
            tim: Some(3000),
            filename: Some("img_3000".to_string()),
            ext: Some(".jpg".to_string()),
            attachments: vec![make_att(0, 3000), make_att(1, 3001), make_att(2, 3002)],
            ..Default::default()
        },
        Post {
            no: 400,
            tim: Some(4000),
            filename: Some("img_4000".to_string()),
            ext: Some(".jpg".to_string()),
            attachments: vec![make_att(0, 4000), make_att(1, 4001)],
            ..Default::default()
        },
    ];
    session.set_thread_data(Some(Thread::new(posts)));
    session.stream.focused_idx = 0;

    // `l` moves right within Row 0: (p0,a0) -> (p0,a1) -> (p2,a0), then clamps at row edge
    let tr_r1 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Right);
    assert_eq!(session.focused_idx(), 0);
    assert_eq!(session.active_attachment_at_path(&[100], 2), 1);
    assert!(matches!(
        tr_r1.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem {
            item_key,
            mode: scry_plugin_sdk::ScrollAlignMode::FocusStep { is_down: true },
            ..
        }) if item_key == TabSession::gallery_tile_item_key(100, 1)
    ));

    let tr_r2 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Right);
    assert_eq!(session.focused_idx(), 2);
    assert_eq!(session.active_attachment_at_path(&[300], 3), 0);
    assert!(matches!(
        tr_r2.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem { item_key, .. })
            if item_key == TabSession::gallery_tile_item_key(300, 0)
    ));

    let tr_r3 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Right);
    assert_eq!(session.focused_idx(), 2);
    assert!(tr_r3.scroll.is_none());

    // `j` moves down one row: (p2,a0) [tile 2] -> (p3,a0) [tile 5] -> ragged last row (p3,a1) [tile 6] -> SnapBottom
    let tr_d1 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Down);
    assert_eq!(session.focused_idx(), 3);
    assert_eq!(session.active_attachment_at_path(&[400], 2), 0);
    assert!(matches!(
        tr_d1.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem { item_key, .. })
            if item_key == TabSession::gallery_tile_item_key(400, 0)
    ));

    let tr_d2 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Down);
    assert_eq!(session.focused_idx(), 3);
    assert_eq!(session.active_attachment_at_path(&[400], 2), 1);
    assert!(matches!(
        tr_d2.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem { item_key, .. })
            if item_key == TabSession::gallery_tile_item_key(400, 1)
    ));

    let tr_d3 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Down);
    assert!(matches!(
        tr_d3.scroll,
        Some(scry_plugin_sdk::ScrollOp::SnapBottom)
    ));

    // `2k` jumps up two rows: tile 6 -> tile 0 (p0,a0), then `k` at row 0 emits SnapTop
    let tr_u = session.navigate_catalog_grid_with_count(&kind, &[], CatalogGridDirection::Up, 2);
    assert_eq!(session.focused_idx(), 0);
    assert_eq!(session.active_attachment_at_path(&[100], 2), 0);
    assert!(matches!(
        tr_u.scroll,
        Some(scry_plugin_sdk::ScrollOp::AlignItem {
            item_key,
            mode: scry_plugin_sdk::ScrollAlignMode::FocusStep { is_down: false },
            ..
        }) if item_key == TabSession::gallery_tile_item_key(100, 0)
    ));
    let tr_u_top = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Up);
    assert!(matches!(
        tr_u_top.scroll,
        Some(scry_plugin_sdk::ScrollOp::SnapTop)
    ));
}
