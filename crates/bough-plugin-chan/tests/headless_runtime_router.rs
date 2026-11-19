use bough_core::{
    DomainKeyCode, DomainNamedKey, KeyModifiers, KeyPressInput, NavAction, ShellSettings,
    ShellTabKind, Size2D, TabModifyOp, WindowGeometry,
};
use bough_plugin_chan::model::api::Thread;
use bough_plugin_chan::model::api::post::Post;
use bough_plugin_chan::model::archive_store::ArchiveStore;
use bough_plugin_chan::model::settings::TestSandbox;
use bough_plugin_chan::model::tab::{ChanRoute, ChanTabKindExt};
use bough_plugin_chan::{CHAN_PLUGIN_ID, ChanCore, Message};
use bough_runtime::{
    MediaStore, PluginEvent, PluginUpdateContext, RuntimeRouter, RuntimeWindowId, ShellProfile,
    ShellWorkspace,
};

struct HeadlessChanHarness {
    pub sandbox: TestSandbox,
    pub profile: ShellProfile,
    pub shell_settings: ShellSettings,
    pub workspace: ShellWorkspace,
    pub win_id: RuntimeWindowId,
    pub media: MediaStore,
    pub router: RuntimeRouter,
}

impl HeadlessChanHarness {
    fn new(name: &str) -> Self {
        let sandbox = TestSandbox::new(name);
        let profile = ShellProfile::sandboxed("bough", "Bough", false, &sandbox);
        let shell_settings = ShellSettings::default();
        let mut router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
        let _ = router.init_all(&profile, &shell_settings);

        let win_id = RuntimeWindowId::unique();
        let mut workspace = ShellWorkspace::new();
        let tree = router.default_tree(true);
        let fx = workspace.open_window(
            win_id,
            tree,
            WindowGeometry {
                width: 1280.0,
                height: 840.0,
                sidebar_visible: true,
            },
            false,
        );
        let mut media = MediaStore::new();
        let _ = router.reconcile(
            &workspace,
            &fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        );

        Self {
            sandbox,
            profile,
            shell_settings,
            workspace,
            win_id,
            media,
            router,
        }
    }

    fn ctx(&self) -> PluginUpdateContext {
        let active_tab = self
            .workspace
            .window(self.win_id)
            .and_then(|w| w.active_tab_id());
        let is_private = self
            .workspace
            .window(self.win_id)
            .is_some_and(|w| w.tab_tree().is_private_context(active_tab));
        PluginUpdateContext {
            active_tab,
            is_private,
            current_window: Some(self.win_id),
            window_size: Size2D::new(1280.0, 840.0),
            modifiers: KeyModifiers::EMPTY,
        }
    }

    async fn pump_outcome(
        &mut self,
        outcome: bough_runtime::PluginOutcome<
            bough_runtime::PluginRoute,
            bough_runtime::RouterMessage,
        >,
    ) {
        let mut queue = vec![outcome];
        while let Some(out) = queue.pop() {
            for (tid, badge) in &out.badge_updates {
                let _ = self
                    .workspace
                    .modify_tab_by_id(*tid, TabModifyOp::SetBadge {
                        tab_id: *tid,
                        badge: badge.clone(),
                    });
            }
            for (tid, title) in &out.title_updates {
                let _ = self
                    .workspace
                    .modify_tab_by_id(*tid, TabModifyOp::Rename {
                        tab_id: *tid,
                        title: title.clone(),
                    });
            }
            let tasks_msgs = out.tasks.collect_all().await;
            for rmsg in tasks_msgs {
                let ctx = self.ctx();
                let next_out =
                    self.router
                        .update_plugin(&self.workspace, ctx, &mut self.media, rmsg);
                queue.push(next_out);
            }
        }
    }
}

#[tokio::test]
async fn test_headless_chan_core_url_routing_async_loads_badges_container_and_feed_items() {
    let mut h = HeadlessChanHarness::new("chan_core_routing_and_loads");

    // 1. URL claiming across Board, Catalog, Thread with #p fragment, and Archive
    let (board_nav, _) = h
        .router
        .parse_url(
            "https://boards.4chan.org/g/",
            None,
            false,
            &h.shell_settings,
            false,
        )
        .expect("ChanCore should claim /g/ board URL");
    match &board_nav {
        NavAction::OpenNew { route, .. } => {
            assert_eq!(route.plugin_id, CHAN_PLUGIN_ID);
            assert!(matches!(
                route.typed::<ChanRoute>(),
                Some(ChanRoute::Board { board_code, page: 1, .. }) if board_code == "g"
            ));
        }
        other => panic!("unexpected board nav: {other:?}"),
    }

    let (cat_nav, _) = h
        .router
        .parse_url("/g/catalog", None, false, &h.shell_settings, false)
        .expect("ChanCore should claim /g/catalog");
    let cat_route = match cat_nav {
        NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected catalog nav: {other:?}"),
    };

    let (arch_nav, _) = h
        .router
        .parse_url("chan://g/archive", None, false, &h.shell_settings, false)
        .expect("ChanCore should claim chan://g/archive");
    let arch_route = match arch_nav {
        NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected archive nav: {other:?}"),
    };

    let (thread_nav, _) = h
        .router
        .parse_url(
            "https://boards.4chan.org/g/thread/110203754#p110203755",
            None,
            false,
            &h.shell_settings,
            false,
        )
        .expect("ChanCore should claim thread URL with fragment");
    let thread_route = match thread_nav {
        NavAction::FocusOrOpen { route, .. } => route,
        other => panic!("unexpected thread nav: {other:?}"),
    };

    // 2. Seed an archived thread so ArchiveStore + Thread + Container load deterministically offline
    let storage_dir = h
        .router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan registered")
        .settings
        .storage_directory
        .clone();
    let store = ArchiveStore::new(&storage_dir);
    let seeded_thread = Thread {
        posts: vec![
            Post {
                no: 110203754,
                resto: 0,
                time: 1_700_000_000,
                name: "Anonymous".to_string(),
                sub: Some("Headless Core Thread".to_string()),
                com: Some("OP body from headless ChanCore".to_string()),
                ..Default::default()
            },
            Post {
                no: 110203755,
                resto: 110203754,
                time: 1_700_000_020,
                name: "Anonymous".to_string(),
                com: Some("&gt;&gt;110203754 Reply targeting (You)".to_string()),
                ..Default::default()
            },
        ],
    };
    store
        .save_thread("g", 110203754, &seeded_thread)
        .expect("save seeded thread");
    store.record_user_post("g", 110203754, 110203754, "pw");
    let _ = store.rescan_and_list_indexed_threads(None, false);

    // 3. Activate Board, Catalog, Archive, and Thread tabs and pump async tasks
    let board_tid = h
        .workspace
        .window(h.win_id)
        .and_then(|w| w.active_tab_id())
        .expect("initial board tab");
    let ctx = h.ctx();
    let board_route = h
        .workspace
        .get_tab(board_tid)
        .and_then(|n| n.kind.as_view().cloned())
        .expect("board route");
    let board_out = h.router.dispatch_event(
        &h.workspace,
        CHAN_PLUGIN_ID,
        ctx,
        &mut h.media,
        PluginEvent::TabActivated {
            tab_id: board_tid,
            route: board_route.clone(),
            is_private: false,
        },
    );
    h.pump_outcome(board_out).await;
    assert!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(board_tid))
            .and_then(|s| s.board_data())
            .is_some(),
        "Board data must load via PluginTask without Iced"
    );

    // Catalog tab
    let cat_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - Catalog".to_string(),
            kind: ShellTabKind::View(cat_route),
            force_private: false,
            select: true,
        },
    );
    let cat_tid = cat_fx.affected_tab.expect("cat tab");
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &cat_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }
    assert!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(cat_tid))
            .and_then(|s| s.catalog_data())
            .is_some(),
        "Catalog data must load via PluginTask without Iced"
    );

    // Archive tab
    let arch_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - Archive".to_string(),
            kind: ShellTabKind::View(arch_route),
            force_private: false,
            select: true,
        },
    );
    let arch_tid = arch_fx.affected_tab.expect("archive tab");
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &arch_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }
    assert_eq!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(arch_tid))
            .and_then(|s| s.archive_threads())
            .map(|v| v.len()),
        Some(1),
        "Archive SQLite index must load via PluginTask without Iced"
    );

    // Container + child Thread tab -> Container merged stream + FeedItem projection + unread/(You)/404 badges
    let cont_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddContainer {
            parent_id: None,
            title: "Tech Folder".to_string(),
            select: false,
        },
    );
    let cont_tid = cont_fx.affected_tab.expect("container tab");
    let thread_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: Some(cont_tid),
            title: "/g/ - #110203754".to_string(),
            kind: ShellTabKind::View(thread_route.clone()),
            force_private: false,
            select: true,
        },
    );
    let thread_tid = thread_fx.affected_tab.expect("thread tab");
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &thread_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }

    // Fragment #p110203755 focused post index 1
    assert_eq!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(thread_tid))
            .map(|s| s.focused_idx),
        Some(1),
        "#p110203755 URL fragment must focus reply #110203755"
    );

    // Activate container -> loads merged posts from child thread
    let cont_sel_fx = h
        .workspace
        .modify_tab(h.win_id, TabModifyOp::Select(cont_tid));
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &cont_sel_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }
    assert_eq!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(cont_tid))
            .map(|s| s.merged_posts().len()),
        Some(2),
        "Container activation must populate chronological MergedPostItem stream without Iced"
    );

    // Background auto-update on thread_tid while container is active -> increments unread + (You) highlight badge
    let mut updated_thread = seeded_thread.clone();
    updated_thread.posts.push(Post {
        no: 110203756,
        resto: 110203754,
        time: 1_700_000_050,
        name: "Anonymous".to_string(),
        com: Some("&gt;&gt;110203754 Second reply to OP".to_string()),
        ..Default::default()
    });
    let ctx = h.ctx();
    let auto_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::ThreadAutoUpdated {
            tab_id: thread_tid,
            board_code: "g".to_string(),
            thread_no: 110203754,
            result: Ok(updated_thread),
        },
    );
    h.pump_outcome(auto_out).await;
    let badge = h
        .workspace
        .get_tab(thread_tid)
        .map(|n| n.badge.clone())
        .expect("thread badge");
    assert_eq!(badge.primary_count, 1);
    assert_eq!(badge.highlight_count, 1);
    assert_eq!(badge.highlight_label.as_deref(), Some("(You)"));

    // 404 error marks thread dead with "404" alert_label
    let ctx = h.ctx();
    let dead_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::ThreadAutoUpdated {
            tab_id: thread_tid,
            board_code: "g".to_string(),
            thread_no: 110203754,
            result: Err("HTTP 404 Not Found".to_string()),
        },
    );
    h.pump_outcome(dead_out).await;
    assert_eq!(
        h.workspace
            .get_tab(thread_tid)
            .and_then(|n| n.badge.alert_label.as_deref()),
        Some("404")
    );

    // FeedItem projection works toolkit-freely
    let tree = h
        .workspace
        .window(h.win_id)
        .expect("window")
        .tab_tree();
    let (feed, unprojected) = h.router.collect_feed_items(
        &h.workspace,
        tree,
        cont_tid,
        &h.media,
        &h.shell_settings,
        true,
    );
    assert_eq!(unprojected, 0);
    assert_eq!(feed.len(), 3);
    assert!(feed.iter().any(|item| item.is_highlighted));
}

#[tokio::test]
async fn test_headless_chan_core_scroll_intents_focus_cycle_and_pending_frame_scroll() {
    use bough_plugin_chan::core::{QUICK_REPLY_COMMENT_INPUT_ID, QuickReplyMessage};
    use bough_plugin_chan::model::command::AppCommand;
    use bough_runtime::{
        FocusCycleIntent, FocusTarget, PluginInputEvent, ScrollAlignMode, ScrollOp,
        StreamScrollerKind,
    };

    let mut h = HeadlessChanHarness::new("chan_core_scroll_and_focus");

    let thread = Thread {
        posts: vec![
            Post {
                no: 110203754,
                resto: 0,
                sub: Some("OP Subject".to_string()),
                com: Some("OP body".to_string()),
                tim: Some(1_700_000_000_001),
                ext: Some(".png".to_string()),
                filename: Some("diagram".to_string()),
                w: Some(400),
                h: Some(300),
                tn_w: Some(200),
                tn_h: Some(150),
                time: 1_700_000_000,
                name: "Anonymous".to_string(),
                ..Default::default()
            },
            Post {
                no: 110203755,
                resto: 110203754,
                com: Some("&gt;&gt;110203754 First reply".to_string()),
                time: 1_700_000_010,
                name: "Anonymous".to_string(),
                ..Default::default()
            },
            Post {
                no: 110203756,
                resto: 110203754,
                com: Some("&gt;&gt;110203755 Nested reply".to_string()),
                time: 1_700_000_020,
                name: "Anonymous".to_string(),
                ..Default::default()
            },
        ],
    };

    let (nav, _) = h
        .router
        .parse_url(
            "https://boards.4chan.org/g/thread/110203754",
            None,
            false,
            &h.shell_settings,
            false,
        )
        .expect("thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };
    let fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #110203754".to_string(),
            kind: ShellTabKind::View(route),
            force_private: false,
            select: true,
        },
    );
    let tid = fx.affected_tab.expect("tid");
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }

    let ctx = h.ctx();
    let loaded_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::ThreadLoaded {
            tab_id: tid,
            result: Ok(thread),
        },
    );
    h.pump_outcome(loaded_out).await;

    // 1. NavigateNext ('j') -> AlignItem(FocusStep { is_down: true }) on Thread scroller
    let ctx = h.ctx();
    let down_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::NavigateNext),
    );
    assert_eq!(down_out.scroll_intents.len(), 1);
    assert_eq!(down_out.scroll_intents[0].scroller, StreamScrollerKind::Thread);
    assert!(matches!(
        &down_out.scroll_intents[0].op,
        ScrollOp::AlignItem {
            mode: ScrollAlignMode::FocusStep { is_down: true },
            ..
        }
    ));

    // 2. NavigateBottom ('G') -> SnapBottom; JumpToPost records JumpList entry, then JumpBackward restores previous post
    let ctx = h.ctx();
    let bot_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::NavigateBottom),
    );
    assert!(
        bot_out
            .scroll_intents
            .iter()
            .any(|i| matches!(i.op, ScrollOp::SnapBottom))
    );

    let ctx = h.ctx();
    let jump_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::PostStream(
            bough_plugin_chan::core::PostStreamMessage::QuoteRightClicked {
                target: bough_plugin_chan::model::api::post::QuoteTarget::Local(110203754),
            },
        ),
    );
    assert_eq!(jump_out.scroll_intents.len(), 1);

    let ctx = h.ctx();
    let back_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::JumpBackward),
    );
    assert_eq!(back_out.scroll_intents.len(), 1);

    // 3. NavigateTop ('g g'), TogglePostNesting ('c'), NavigateNextNested ('J')
    let ctx = h.ctx();
    let top_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::NavigateTop),
    );
    assert!(
        top_out
            .scroll_intents
            .iter()
            .any(|i| matches!(i.op, ScrollOp::SnapTop))
    );

    let ctx = h.ctx();
    let _ = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::TogglePostNesting),
    );
    let ctx = h.ctx();
    let nested_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::NavigateNextNested),
    );
    assert_eq!(nested_out.scroll_intents.len(), 1);

    // 4. ToggleInlineExpand on OP queues PendingFrameRequest -> take_pending_frame_scroll_intent resolves it
    let ctx = h.ctx();
    let _ = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::NavigateTop),
    );
    let ctx = h.ctx();
    let _ = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::ToggleInlineExpand),
    );
    let pending_intent = {
        let (core, tabs) = h
            .router
            .plugin_with_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("core+tabs");
        core.take_pending_frame_scroll_intent(
            tabs,
            tid,
            &bough_plugin_chan::model::tab::TabKind::thread(
                "g",
                110203754,
                "/g/ - #110203754",
                "4chan",
            ),
        )
    };
    assert!(
        matches!(
            pending_intent.map(|i| i.op),
            Some(ScrollOp::AlignItem {
                mode: ScrollAlignMode::ExpandedMedia { .. }
                    | ScrollAlignMode::ExpandedCard
                    | ScrollAlignMode::CollapsedCard,
                ..
            })
        ),
        "PendingFrameRequest must convert cleanly to toolkit-free ScrollIntent"
    );

    // 5. Quick Reply FocusTarget + Tab / Shift+Tab FocusCycleIntent
    let ctx = h.ctx();
    let qr_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::Open),
    );
    assert_eq!(
        qr_out.focus_target,
        Some(FocusTarget::NamedInput {
            id: QUICK_REPLY_COMMENT_INPUT_ID.to_string(),
            select_all: false,
        })
    );

    let ctx = h.ctx();
    let tab_out = h
        .router
        .dispatch_input(
            &h.workspace,
            CHAN_PLUGIN_ID,
            ctx,
            &mut h.media,
            PluginInputEvent::RawKeyPress {
                input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab),
                is_input_focused: true,
            },
        )
        .expect("captured Tab in Quick Reply");
    assert_eq!(tab_out.focus_cycle, Some(FocusCycleIntent { reverse: false }));

    let shift_ctx = PluginUpdateContext {
        modifiers: KeyModifiers {
            shift: true,
            ..KeyModifiers::EMPTY
        },
        ..h.ctx()
    };
    let shift_tab_out = h
        .router
        .dispatch_input(
            &h.workspace,
            CHAN_PLUGIN_ID,
            shift_ctx,
            &mut h.media,
            PluginInputEvent::RawKeyPress {
                input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab).with_shift(),
                is_input_focused: true,
            },
        )
        .expect("captured Shift+Tab in Quick Reply");
    assert_eq!(
        shift_tab_out.focus_cycle,
        Some(FocusCycleIntent { reverse: true })
    );
}

#[tokio::test]
async fn test_headless_chan_core_clipboard_file_dialogs_and_subscriptions() {
    use bough_plugin_chan::core::{QuickReplyMessage, SettingsMessage};
    use bough_plugin_chan::model::command::AppCommand;
    use bough_runtime::{ClipboardPayload, ClipboardReadData, ClipboardReadKind, FileDialogKind};

    let mut h = HeadlessChanHarness::new("chan_core_clipboard_dialogs_subs");

    // Seed a tiny valid 2x2 PNG into the local archive so CopyPostMedia can decode it
    let mut png_bytes = Vec::new();
    {
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        let mut cursor = std::io::Cursor::new(&mut png_bytes);
        img.write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
    }
    let seeded = Thread {
        posts: vec![Post {
            no: 110203754,
            resto: 0,
            com: Some("Hello clipboard text".to_string()),
            tim: Some(1_700_000_000_001),
            ext: Some(".png".to_string()),
            filename: Some("tiny".to_string()),
            w: Some(2),
            h: Some(2),
            tn_w: Some(2),
            tn_h: Some(2),
            time: 1_700_000_000,
            name: "Anonymous".to_string(),
            ..Default::default()
        }],
    };
    {
        let storage_dir = h
            .router
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .settings
            .storage_directory
            .clone();
        let store = ArchiveStore::new(storage_dir);
        store
            .save_thread("g", 110203754, &seeded)
            .expect("save thread");
        let orig_path = store
            .thread_dir("g", 1_700_000_000, 110203754)
            .join("1700000000001.png");
        store
            .write_media_file(&orig_path, &png_bytes)
            .expect("write png");
    }

    let (nav, _) = h
        .router
        .parse_url(
            "https://boards.4chan.org/g/thread/110203754",
            None,
            false,
            &h.shell_settings,
            false,
        )
        .expect("thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };
    let fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #110203754".to_string(),
            kind: ShellTabKind::View(route),
            force_private: false,
            select: true,
        },
    );
    let tid = fx.affected_tab.expect("tid");
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }

    // 1. CopyPostText -> ClipboardPayload::Text
    let ctx = h.ctx();
    let text_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::CopyPostText),
    );
    assert!(matches!(
        &text_out.clipboard_write,
        Some(ClipboardPayload::Text(s)) if s.contains("Hello clipboard text")
    ));

    // 2. CopyPostMedia -> decodes locally cached PNG into ClipboardPayload::RgbaImage
    let ctx = h.ctx();
    let media_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::CopyPostMedia),
    );
    assert!(matches!(
        &media_out.clipboard_write,
        Some(ClipboardPayload::RgbaImage { width: 2, height: 2, .. })
    ));

    // 3. Clear internal last_clipboard_payload to exercise external OS ClipboardReadRequest (Text -> Image -> attaches PNG bytes in memory)
    h.router
        .plugin_mut::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .last_clipboard_payload = None;
    let ctx = h.ctx();
    let _ = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::Open),
    );
    let ctx = h.ctx();
    let paste_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::PasteOrAttachClipboard),
    );
    assert_eq!(paste_out.clipboard_reads.len(), 1);
    let read_req = paste_out.clipboard_reads.into_iter().next().expect("read req");
    assert_eq!(read_req.kind, ClipboardReadKind::Text);
    let next_msg = (read_req.on_read)(ClipboardReadData {
        text: None,
        image_png: None,
    });
    let ctx = h.ctx();
    let img_read_out = h
        .router
        .update_plugin(&h.workspace, ctx, &mut h.media, next_msg);
    assert_eq!(img_read_out.clipboard_reads.len(), 1);
    let img_req = img_read_out
        .clipboard_reads
        .into_iter()
        .next()
        .expect("image read req");
    assert_eq!(img_req.kind, ClipboardReadKind::Image);
    let attach_msg = (img_req.on_read)(ClipboardReadData {
        text: None,
        image_png: Some(png_bytes),
    });
    let ctx = h.ctx();
    let attach_out = h
        .router
        .update_plugin(&h.workspace, ctx, &mut h.media, attach_msg);
    h.pump_outcome(attach_out).await;
    assert!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .is_some_and(|s| s.draft.clipboard_image_png.is_some()),
        "Clipboard PNG bytes must attach in memory to PostDraft"
    );

    // 4. FileDialogRequests (BrowseFile & BrowseStorageDirectory)
    let ctx = h.ctx();
    let browse_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::BrowseFile),
    );
    assert_eq!(browse_out.file_dialogs.len(), 1);
    assert!(matches!(
        browse_out.file_dialogs[0].spec.kind,
        FileDialogKind::PickFile { .. }
    ));

    let ctx = h.ctx();
    let folder_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::BrowseStorageDirectory),
    );
    assert_eq!(folder_out.file_dialogs.len(), 1);
    assert!(matches!(
        folder_out.file_dialogs[0].spec.kind,
        FileDialogKind::PickDirectory
    ));
    let custom_storage = h.sandbox.join("custom_storage");
    let folder_msg = (folder_out
        .file_dialogs
        .into_iter()
        .next()
        .expect("folder dialog")
        .on_picked)(Some(custom_storage.clone()));
    let ctx = h.ctx();
    let _ = h
        .router
        .update_plugin(&h.workspace, ctx, &mut h.media, folder_msg);
    assert_eq!(
        h.router
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .map(|c| c.settings.storage_directory.clone()),
        Some(custom_storage)
    );

    // 5. Subscriptions: AutoUpdateTick timer only when idle (zero GIF AnimationTick!)
    let idle_subs = h.router.plugin_subscriptions(
        &h.workspace,
        Some(tid),
        &h.media,
        &h.shell_settings,
        true,
    );
    assert_eq!(
        idle_subs.timers.len(),
        1,
        "Idle ChanCore should emit only the AutoUpdateTick background timer (no GIF AnimationTick)"
    );
    assert_eq!(idle_subs.wakeups.len(), 0);
}

#[tokio::test]
async fn test_headless_chan_core_private_tab_isolation_and_purge() {
    let mut h = HeadlessChanHarness::new("chan_core_private_isolation");

    let priv_win = RuntimeWindowId::unique();
    let (nav, _) = h
        .router
        .parse_url(
            "https://boards.4chan.org/g/thread/110203754",
            None,
            true,
            &h.shell_settings,
            false,
        )
        .expect("thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };
    let open_fx = h.workspace.open_window(
        priv_win,
        bough_core::TabTree::new_private_window(),
        WindowGeometry::default(),
        true,
    );
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &open_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }
    let add_priv_fx = h.workspace.modify_tab(
        priv_win,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #110203754".to_string(),
            kind: ShellTabKind::View(route),
            force_private: true,
            select: true,
        },
    );
    let priv_tid = add_priv_fx.affected_tab.expect("priv_tid");
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &add_priv_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }

    let priv_ctx = PluginUpdateContext {
        active_tab: Some(priv_tid),
        is_private: true,
        current_window: Some(priv_win),
        window_size: Size2D::new(1280.0, 840.0),
        modifiers: KeyModifiers::EMPTY,
    };
    let load_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        priv_ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::ThreadLoaded {
            tab_id: priv_tid,
            result: Ok(Thread {
                posts: vec![Post {
                    no: 110203754,
                    resto: 0,
                    com: Some("Secret private thread".to_string()),
                    time: 1_700_000_000,
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
            }),
        },
    );
    h.pump_outcome(load_out).await;

    // Seed private bytes into ChanClient to verify AllPrivateClosed purges them
    h.router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .client
        .private_bytes()
        .write()
        .expect("lock")
        .insert(
            "https://example.invalid/secret.png".to_string(),
            std::sync::Arc::new(vec![1, 2, 3]),
        );

    // Verify zero SQLite/JSON archive files were written under storage
    let storage_dir = h
        .router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .settings
        .storage_directory
        .clone();
    let thread_json = storage_dir.join("g/2023-11/110203754/thread.json");
    assert!(
        !thread_json.exists(),
        "PrivateTab must never persist thread.json to ArchiveStore"
    );

    // Close private window -> triggers AllPrivateClosed -> purges private TabSession + private media bytes
    let close_fx = h.workspace.close_window(priv_win);
    assert!(close_fx.all_private_closed);
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &close_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }

    assert!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(priv_tid))
            .is_none(),
        "Private tab state must be purged on AllPrivateClosed"
    );
    assert!(
        !h.router
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .client
            .private_bytes()
            .read()
            .expect("lock")
            .contains_key("https://example.invalid/secret.png"),
        "Private in-memory media bytes must be purged on AllPrivateClosed"
    );
}

#[tokio::test]
async fn test_headless_chan_core_declarative_settings_and_screenshot_pipeline() {
    use std::sync::Arc;

    use bough_plugin_chan::core::{ChanScreenshotJob, SettingsMessage};
    use bough_plugin_chan::model::command::AppCommand;
    use bough_runtime::{ClipboardPayload, RenderedScreenshot};

    let mut h = HeadlessChanHarness::new("chan_core_settings_and_screenshot");

    // 1. Inspect declarative SettingsSectionSpec across all 5 Chan sections without Iced
    let summaries = h.router.settings_summaries(&h.shell_settings, true);
    let chan_summary = summaries
        .iter()
        .find(|s| s.plugin_id == CHAN_PLUGIN_ID)
        .expect("chan settings summary");
    let section_ids: Vec<&str> = chan_summary
        .sections
        .iter()
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(
        section_ids,
        vec!["general", "auth", "storage", "screenshots", "filters"]
    );
    for sec in &section_ids {
        let spec = h
            .router
            .plugin_settings_section_spec(
                &format!("{CHAN_PLUGIN_ID}:{sec}"),
                &h.shell_settings,
                true,
            )
            .expect("section spec");
        assert!(
            !spec.is_empty(),
            "Chan settings section '{sec}' must expose non-empty declarative cards"
        );
    }

    // Dispatch a declarative settings update (IncreaseFontSize) and verify config.json persists
    let config_file = h
        .router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|c| c.plugin_ctx.as_ref().map(|p| p.config_file.clone()))
        .expect("plugin config file");
    let ctx = h.ctx();
    let font_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::IncreaseFontSize),
    );
    assert!(font_out.save_settings);
    h.router
        .save_plugin_settings(CHAN_PLUGIN_ID, &h.profile, &h.shell_settings);
    assert!(config_file.exists());

    // 2. Open a thread and trigger ScreenshotThread -> PluginScreenshotRequest -> mock rasterizer -> archive PNG + ClipboardPayload::RgbaImage
    let (nav, _) = h
        .router
        .parse_url(
            "https://boards.4chan.org/g/thread/110203754",
            None,
            false,
            &h.shell_settings,
            false,
        )
        .expect("thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };
    let fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #110203754".to_string(),
            kind: ShellTabKind::View(route),
            force_private: false,
            select: true,
        },
    );
    let tid = fx.affected_tab.expect("tid");
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }

    let ctx = h.ctx();
    let load_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::ThreadLoaded {
            tab_id: tid,
            result: Ok(Thread {
                posts: vec![Post {
                    no: 110203754,
                    resto: 0,
                    sub: Some("Screenshot Thread".to_string()),
                    com: Some("Body for screenshot".to_string()),
                    time: 1_700_000_000,
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
            }),
        },
    );
    h.pump_outcome(load_out).await;

    // Turn 1: ScreenshotThread sets screenshot_status "⏳ Capturing screenshot..." and yields
    let ctx = h.ctx();
    let turn1_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::ScreenshotThread),
    );
    assert_eq!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.screenshot_status.as_deref()),
        Some("⏳ Capturing screenshot...")
    );
    let yield_msgs = turn1_out.tasks.collect_all().await;
    assert_eq!(yield_msgs.len(), 1);

    // Turn 2: ExecuteScreenshotCapture emits PluginScreenshotRequest containing ChanScreenshotJob
    let ctx = h.ctx();
    let turn2_out = h.router.update_plugin(
        &h.workspace,
        ctx,
        &mut h.media,
        yield_msgs.into_iter().next().expect("yield msg"),
    );
    assert_eq!(turn2_out.screenshot_requests.len(), 1);
    let req = turn2_out
        .screenshot_requests
        .into_iter()
        .next()
        .expect("screenshot req");
    let job = req
        .payload
        .downcast_ref::<ChanScreenshotJob>()
        .expect("payload must be ChanScreenshotJob");
    assert_eq!(job.plan.post_nos, vec![110203754]);

    // Simulate frontend rasterizer delivering a 4x4 PNG
    let mut png_bytes = Vec::new();
    {
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([40, 80, 120, 255]));
        let mut cursor = std::io::Cursor::new(&mut png_bytes);
        img.write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
    }
    let complete_msg = (req.on_complete)(Ok(RenderedScreenshot {
        width: 4,
        height: 4,
        rgba: Arc::new(vec![40u8; 64]),
        png_bytes,
    }));
    let ctx = h.ctx();
    let turn3_out = h
        .router
        .update_plugin(&h.workspace, ctx, &mut h.media, complete_msg);
    assert!(matches!(
        &turn3_out.clipboard_write,
        Some(ClipboardPayload::RgbaImage { width: 4, height: 4, .. })
    ));
    let status = h
        .router
        .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tid))
        .and_then(|s| s.screenshot_status.clone())
        .unwrap_or_default();
    assert!(
        status.contains("Saved & Copied"),
        "unexpected final screenshot status: {status}"
    );
}

#[test]
fn test_headless_cli_subcommands_and_zero_gui_screenshot_diagnostic() {
    let h = HeadlessChanHarness::new("chan_core_headless_cli");

    // Seed an archived thread on disk so rescan & rebuild-db index 1 thread cleanly
    let storage_dir = h
        .router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .settings
        .storage_directory
        .clone();
    let store = ArchiveStore::new(storage_dir);
    store
        .save_thread(
            "g",
            110203754,
            &Thread {
                posts: vec![Post {
                    no: 110203754,
                    resto: 0,
                    sub: Some("CLI Rescan Subject".to_string()),
                    com: Some("CLI Rescan Body".to_string()),
                    time: 1_700_000_000,
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
            },
        )
        .expect("save thread");

    assert_eq!(
        bough_plugin_chan::execute_plugin_cli(&h.profile, "rescan", &[]),
        Ok(())
    );
    assert_eq!(
        bough_plugin_chan::execute_plugin_cli(&h.profile, "rebuild-db", &[]),
        Ok(())
    );

    // Verify sandbox root was used rather than live OS directories
    assert!(h.sandbox.join("data").exists() || h.profile.is_sandboxed);

    #[cfg(not(feature = "iced"))]
    {
        assert!(
            bough_plugin_chan::NO_UI_RENDERER_SCREENSHOT_ERROR
                .contains("enable Cargo feature `iced`")
        );
        let res = bough_plugin_chan::execute_plugin_cli(
            &h.profile,
            "screenshot",
            &["/g/110203754".to_string()],
        );
        assert_eq!(
            res,
            Err(1),
            "CLI screenshot under --no-default-features must exit cleanly with Err(1) diagnostic"
        );
    }
}
