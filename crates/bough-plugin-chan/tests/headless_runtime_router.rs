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

    fn repo(&self) -> bough_plugin_chan::model::repository::ChanRepository {
        self.router
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .repo
            .clone()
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
        ..Default::default()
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
            .map(|s| s.focused_idx()),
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
    let repo = h.repo();
    let auto_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(&repo, false, thread_tid, "g", 110203754, true, Ok(updated_thread)),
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
        Message::prepared_thread(
            &repo,
            false,
            thread_tid,
            "g",
            110203754,
            true,
            Err("HTTP 404 Not Found".into()),
        ),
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
    use bough_plugin_chan::core::QuickReplyMessage;
    use bough_plugin_chan::model::command::AppCommand;
    use bough_runtime::{
        FocusCycleIntent, FocusTarget, PluginInputEvent, PluginInputRole, ScrollAlignMode,
        ScrollOp, StreamScrollerKind,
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
        ..Default::default()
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
    let repo = h.repo();
    let loaded_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(&repo, false, tid, "g", 110203754, false, Ok(thread)),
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
        Some(FocusTarget::PluginInput {
            role: PluginInputRole::ComposerBody,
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
        ..Default::default()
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
            .is_some_and(|s| s.draft().clipboard_image_png.is_some()),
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
    let repo = h.repo();
    let load_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        priv_ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo,
            true,
            priv_tid,
            "g",
            110203754,
            false,
            Ok(Thread {
                posts: vec![Post {
                    no: 110203754,
                    resto: 0,
                    com: Some("Secret private thread".to_string()),
                    time: 1_700_000_000,
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        ),
    );
    h.pump_outcome(load_out).await;

    // Seed private bytes into ChanRepository to verify AllPrivateClosed purges them
    h.router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .private_bytes()
        .write()
        .expect("lock")
        .insert(
            "https://example.invalid/secret.png".to_string(),
            std::sync::Arc::new(vec![1, 2, 3]),
        );

    // Open a second private tab in the private window, copy private text on priv_tid,
    // and verify closing priv_tid purges ChanCore & RuntimeRouter clipboard caches immediately!
    let add_priv2_fx = h.workspace.modify_tab(
        priv_win,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #110203755".to_string(),
            kind: h
                .workspace
                .get_tab(priv_tid)
                .map(|n| n.kind.clone())
                .expect("priv kind"),
            force_private: true,
            select: false,
        },
    );
    let priv_tid2 = add_priv2_fx.affected_tab.expect("priv_tid2");
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &add_priv2_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }

    let copy_priv_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        priv_ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(bough_plugin_chan::model::command::AppCommand::CopyPostText),
    );
    h.router.apply_headless_effects(
        &h.workspace,
        priv_ctx,
        &mut h.media,
        &h.profile,
        copy_priv_out,
    );
    assert!(
        h.router
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload
            .is_some()
    );
    assert!(h.router.last_clipboard_payload().is_some());

    let close_single_priv_fx = h.workspace.close_tab(priv_tid);
    assert!(!close_single_priv_fx.all_private_closed);
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &close_single_priv_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }
    assert!(
        h.router
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload
            .is_none(),
        "Closing a PrivateTab must clear ChanCore::last_clipboard_payload"
    );
    assert!(
        h.router.last_clipboard_payload().is_none(),
        "Closing a PrivateTab must clear RuntimeRouter::last_clipboard_payload"
    );

    // Copy private text again on priv_tid2, then verify AllPrivateClosed purges clipboard caches too
    let priv_ctx2 = PluginUpdateContext {
        active_tab: Some(priv_tid2),
        is_private: true,
        current_window: Some(priv_win),
        window_size: Size2D::new(1280.0, 840.0),
        modifiers: KeyModifiers::EMPTY,
    };
    let load_out2 = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        priv_ctx2,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo,
            true,
            priv_tid2,
            "g",
            110203755,
            false,
            Ok(Thread {
                posts: vec![Post {
                    no: 110203755,
                    resto: 0,
                    com: Some("Second secret private thread".to_string()),
                    time: 1_700_000_000,
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        ),
    );
    h.pump_outcome(load_out2).await;
    let copy_priv2_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        priv_ctx2,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(bough_plugin_chan::model::command::AppCommand::CopyPostText),
    );
    h.router.apply_headless_effects(
        &h.workspace,
        priv_ctx2,
        &mut h.media,
        &h.profile,
        copy_priv2_out,
    );
    assert!(h.router.last_clipboard_payload().is_some());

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
            .repo
            .private_bytes()
            .read()
            .expect("lock")
            .contains_key("https://example.invalid/secret.png"),
        "Private in-memory media bytes must be purged on AllPrivateClosed"
    );
    assert!(
        h.router
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload
            .is_none(),
        "ChanCore::last_clipboard_payload must be purged on AllPrivateClosed"
    );
    assert!(
        h.router.last_clipboard_payload().is_none(),
        "RuntimeRouter::last_clipboard_payload must be purged on AllPrivateClosed"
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
        vec![
            "general",
            "auth",
            "storage",
            "external_archives",
            "screenshots",
            "filters"
        ]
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

    // Dispatch a declarative settings update (IncreaseAutoUpdateInterval) and verify config.json persists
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
        Message::Settings(SettingsMessage::IncreaseAutoUpdateInterval),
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
    let repo = h.repo();
    let load_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo,
            false,
            tid,
            "g",
            110203754,
            false,
            Ok(Thread {
                posts: vec![Post {
                    no: 110203754,
                    resto: 0,
                    sub: Some("Screenshot Thread".to_string()),
                    com: Some("Body for screenshot".to_string()),
                    time: 1_700_000_000,
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        ),
    );
    h.pump_outcome(load_out).await;

    // Turn 1: ScreenshotThread immediately sets screenshot_status "⏳ Capturing screenshot..." and emits PluginScreenshotRequest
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
            .and_then(|s| s.screenshot_status()),
        Some("⏳ Capturing screenshot...")
    );
    assert_eq!(turn1_out.screenshot_requests.len(), 1);
    let req = turn1_out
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
        .and_then(|s| s.screenshot_status().map(str::to_string))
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
                ..Default::default()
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

    #[cfg(not(any(feature = "iced", feature = "egui")))]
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

#[tokio::test]
async fn test_zero_gui_non_iced_plugin_view_harness_with_chan_and_notes_cores() {
    use std::any::Any;
    use std::collections::HashMap;

    use bough_core::{ContainerViewMode, FeedItem, TabId, sort_feed_items_chronologically};
    use bough_plugin_chan::core::QuickReplyMessage;
    use bough_plugin_chan::model::command::AppCommand;
    use bough_plugin_notes::{NOTES_PLUGIN_ID, NoteTabState, NotesCore, NotesMessage, NotesRoute};
    use bough_runtime::{
        PluginCore, PluginRouteMeta, PluginSnapshot, PluginTopology, RenderedScreenshot,
        collect_view_descendants,
    };

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum MockViewNode {
        ThreadStream {
            board: String,
            thread_no: u64,
            post_nos: Vec<u64>,
        },
        NoteStream {
            slug: String,
            paragraphs: Vec<String>,
        },
        Placeholder {
            title: String,
            display_type: String,
            canonical_uri: Option<String>,
        },
        UnifiedFeed(Vec<FeedItem>),
        FolderOverview(usize),
    }

    fn mock_unimplemented_route_placeholder(meta: &PluginRouteMeta) -> MockViewNode {
        MockViewNode::Placeholder {
            title: meta.default_title.clone(),
            display_type: meta.display_type.clone(),
            canonical_uri: meta.canonical_uri.clone(),
        }
    }

    /// Toolkit-free non-Iced frontend `PluginView` surface proving an alternative UI shell (such
    /// as a future immediate-mode frontend) can host `ChanCore` and `NotesCore` incrementally.
    trait NonIcedPluginView<C: PluginCore>: Send + 'static {
        fn view(
            &self,
            core: &C,
            tab_id: TabId,
            route: &C::Route,
            snap: PluginSnapshot<'_, C::Route, C::TabState>,
        ) -> MockViewNode;

        fn supports_custom_container_view(&self, _core: &C) -> bool {
            false
        }

        fn view_container(
            &self,
            _core: &C,
            _container_id: TabId,
            _descendants: &[(TabId, C::Route)],
            _snap: PluginSnapshot<'_, C::Route, C::TabState>,
        ) -> Option<MockViewNode> {
            None
        }

        fn view_panel(
            &self,
            _core: &C,
            _panel_key: &str,
            _target_tab: Option<TabId>,
            _snap: PluginSnapshot<'_, C::Route, C::TabState>,
        ) -> Option<MockViewNode> {
            None
        }

        fn render_screenshot(
            &mut self,
            _core: &C,
            _tab_id: Option<TabId>,
            _payload: &(dyn Any + Send + Sync),
            _snap: PluginSnapshot<'_, C::Route, C::TabState>,
        ) -> Result<RenderedScreenshot, String> {
            Err("Screenshot rasterizer not implemented for this view".to_string())
        }
    }

    trait ErasedNonIcedView: Send {
        fn supports_custom_container_view(&self, router: &RuntimeRouter) -> bool;
        fn view_tab(
            &self,
            router: &RuntimeRouter,
            workspace: &ShellWorkspace,
            media: &MediaStore,
            tab_id: TabId,
            route: &bough_runtime::PluginRoute,
        ) -> MockViewNode;
        fn view_container(
            &self,
            router: &RuntimeRouter,
            workspace: &ShellWorkspace,
            media: &MediaStore,
            container_id: TabId,
            descendants: &[(TabId, &bough_runtime::PluginRoute)],
        ) -> Option<MockViewNode>;
        fn view_panel(
            &self,
            router: &RuntimeRouter,
            workspace: &ShellWorkspace,
            media: &MediaStore,
            panel_key: &str,
            target_tab: Option<TabId>,
        ) -> Option<MockViewNode>;
        fn render_screenshot(
            &mut self,
            router: &RuntimeRouter,
            workspace: &ShellWorkspace,
            media: &MediaStore,
            tab_id: Option<TabId>,
            payload: &(dyn Any + Send + Sync),
        ) -> Result<RenderedScreenshot, String>;
    }

    struct PairedNonIcedView<C: PluginCore, V: NonIcedPluginView<C>> {
        plugin_id: &'static str,
        view: V,
        _marker: std::marker::PhantomData<fn() -> C>,
    }

    impl<C: PluginCore, V: NonIcedPluginView<C>> ErasedNonIcedView for PairedNonIcedView<C, V> {
        fn supports_custom_container_view(&self, router: &RuntimeRouter) -> bool {
            router
                .plugin::<C>(self.plugin_id)
                .is_some_and(|core| self.view.supports_custom_container_view(core))
        }

        fn view_tab(
            &self,
            router: &RuntimeRouter,
            workspace: &ShellWorkspace,
            media: &MediaStore,
            tab_id: TabId,
            route: &bough_runtime::PluginRoute,
        ) -> MockViewNode {
            let (core, tabs) = router
                .plugin_with_tabs::<C>(self.plugin_id)
                .expect("registered core");
            let typed = route.typed::<C::Route>().expect("typed route");
            let snap = PluginSnapshot {
                tabs,
                topology: PluginTopology::new(
                    workspace,
                    self.plugin_id,
                    Some(tab_id),
                    router.open_panels_for(self.plugin_id),
                ),
                media,
            };
            self.view.view(core, tab_id, typed, snap)
        }

        fn view_container(
            &self,
            router: &RuntimeRouter,
            workspace: &ShellWorkspace,
            media: &MediaStore,
            container_id: TabId,
            descendants: &[(TabId, &bough_runtime::PluginRoute)],
        ) -> Option<MockViewNode> {
            let (core, tabs) = router.plugin_with_tabs::<C>(self.plugin_id)?;
            let decoded: Vec<(TabId, C::Route)> = descendants
                .iter()
                .filter_map(|(tid, r)| Some((*tid, r.decode_payload::<C::Route>()?)))
                .collect();
            let snap = PluginSnapshot {
                tabs,
                topology: PluginTopology::new(
                    workspace,
                    self.plugin_id,
                    Some(container_id),
                    router.open_panels_for(self.plugin_id),
                ),
                media,
            };
            self.view.view_container(core, container_id, &decoded, snap)
        }

        fn view_panel(
            &self,
            router: &RuntimeRouter,
            workspace: &ShellWorkspace,
            media: &MediaStore,
            panel_key: &str,
            target_tab: Option<TabId>,
        ) -> Option<MockViewNode> {
            let (core, tabs) = router.plugin_with_tabs::<C>(self.plugin_id)?;
            let snap = PluginSnapshot {
                tabs,
                topology: PluginTopology::new(
                    workspace,
                    self.plugin_id,
                    target_tab,
                    router.open_panels_for(self.plugin_id),
                ),
                media,
            };
            self.view.view_panel(core, panel_key, target_tab, snap)
        }

        fn render_screenshot(
            &mut self,
            router: &RuntimeRouter,
            workspace: &ShellWorkspace,
            media: &MediaStore,
            tab_id: Option<TabId>,
            payload: &(dyn Any + Send + Sync),
        ) -> Result<RenderedScreenshot, String> {
            let (core, tabs) = router
                .plugin_with_tabs::<C>(self.plugin_id)
                .ok_or_else(|| "plugin not found".to_string())?;
            let snap = PluginSnapshot {
                tabs,
                topology: PluginTopology::new(
                    workspace,
                    self.plugin_id,
                    tab_id,
                    router.open_panels_for(self.plugin_id),
                ),
                media,
            };
            self.view.render_screenshot(core, tab_id, payload, snap)
        }
    }

    struct MinimalMockChanView;

    impl NonIcedPluginView<ChanCore> for MinimalMockChanView {
        fn view(
            &self,
            core: &ChanCore,
            tab_id: TabId,
            route: &ChanRoute,
            snap: PluginSnapshot<'_, ChanRoute, bough_plugin_chan::TabSession>,
        ) -> MockViewNode {
            match route {
                ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                } => {
                    let post_nos = snap
                        .tab(tab_id)
                        .and_then(|s| s.thread_data())
                        .map(|t| t.posts.iter().map(|p| p.no).collect())
                        .unwrap_or_default();
                    MockViewNode::ThreadStream {
                        board: board_code.clone(),
                        thread_no: *thread_no,
                        post_nos,
                    }
                }
                other => mock_unimplemented_route_placeholder(&core.route_meta(other)),
            }
        }
    }

    struct MinimalMockNotesView;

    impl NonIcedPluginView<NotesCore> for MinimalMockNotesView {
        fn view(
            &self,
            core: &NotesCore,
            tab_id: TabId,
            route: &NotesRoute,
            snap: PluginSnapshot<'_, NotesRoute, NoteTabState>,
        ) -> MockViewNode {
            let is_priv = snap.is_tab_private(tab_id);
            let paragraphs = core
                .get_note(&route.slug, is_priv)
                .map(|d| d.paragraphs.clone())
                .unwrap_or_default();
            MockViewNode::NoteStream {
                slug: route.slug.clone(),
                paragraphs,
            }
        }
    }

    struct MockNonIcedShell {
        sandbox: TestSandbox,
        profile: ShellProfile,
        settings: ShellSettings,
        workspace: ShellWorkspace,
        win_id: RuntimeWindowId,
        media: MediaStore,
        router: RuntimeRouter,
        views: HashMap<&'static str, Box<dyn ErasedNonIcedView>>,
    }

    impl MockNonIcedShell {
        fn new() -> Self {
            let sandbox = TestSandbox::new("zero_gui_mock_view_shell");
            let profile = ShellProfile::sandboxed("bough-mock", "Bough Mock", false, &sandbox);
            let settings = ShellSettings::default();
            let mut router = RuntimeRouter::new()
                .with_plugin(ChanCore::new_plugin())
                .with_plugin(NotesCore::new());
            let _ = router.init_all(&profile, &settings);

            let mut views: HashMap<&'static str, Box<dyn ErasedNonIcedView>> = HashMap::new();
            views.insert(
                CHAN_PLUGIN_ID,
                Box::new(PairedNonIcedView::<ChanCore, _> {
                    plugin_id: CHAN_PLUGIN_ID,
                    view: MinimalMockChanView,
                    _marker: std::marker::PhantomData,
                }),
            );
            views.insert(
                NOTES_PLUGIN_ID,
                Box::new(PairedNonIcedView::<NotesCore, _> {
                    plugin_id: NOTES_PLUGIN_ID,
                    view: MinimalMockNotesView,
                    _marker: std::marker::PhantomData,
                }),
            );

            let win_id = RuntimeWindowId::unique();
            let mut workspace = ShellWorkspace::new();
            let tree = router.default_tree(false);
            let fx = workspace.open_window(win_id, tree, WindowGeometry::default(), true);
            let mut media = MediaStore::new();
            let _ = router.reconcile(
                &workspace,
                &fx,
                KeyModifiers::EMPTY,
                &mut media,
                &settings,
                false,
            );

            Self {
                sandbox,
                profile,
                settings,
                workspace,
                win_id,
                media,
                router,
                views,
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

        async fn pump(
            &mut self,
            plugin_id: &str,
            outcome: bough_runtime::PluginOutcome<
                bough_runtime::PluginRoute,
                bough_runtime::RouterMessage,
            >,
        ) {
            let mut queue = vec![(plugin_id.to_string(), outcome)];
            while let Some((pid, out)) = queue.pop() {
                for shot_req in out.screenshot_requests {
                    let res = if let Some(v) = self.views.get_mut(pid.as_str()) {
                        v.render_screenshot(
                            &self.router,
                            &self.workspace,
                            &self.media,
                            shot_req.tab_id,
                            shot_req.payload.as_ref(),
                        )
                    } else {
                        Err("no view".to_string())
                    };
                    let reply = (shot_req.on_complete)(res);
                    let ctx = self.ctx();
                    let reply_pid = reply.plugin_id.clone();
                    let next =
                        self.router
                            .update_plugin(&self.workspace, ctx, &mut self.media, reply);
                    queue.push((reply_pid, next));
                }
                let msgs = out.tasks.collect_all().await;
                for rmsg in msgs {
                    let next_pid = rmsg.plugin_id.clone();
                    let ctx = self.ctx();
                    let next =
                        self.router
                            .update_plugin(&self.workspace, ctx, &mut self.media, rmsg);
                    queue.push((next_pid, next));
                }
            }
        }

        fn render_active_tab(&self) -> MockViewNode {
            let win = self.workspace.window(self.win_id).expect("window");
            let tree = win.tab_tree();
            let active = tree.get_active_tab().expect("active tab");
            match &active.kind {
                ShellTabKind::View(route) => self
                    .views
                    .get(route.plugin_id.as_str())
                    .expect("registered view")
                    .view_tab(&self.router, &self.workspace, &self.media, active.id, route),
                ShellTabKind::Container => {
                    let mut descendants = Vec::new();
                    collect_view_descendants(tree, active.id, &mut descendants);
                    let hom_pid = descendants
                        .first()
                        .map(|(_, r)| r.plugin_id.as_str())
                        .filter(|first| descendants.iter().all(|(_, r)| r.plugin_id == *first))
                        .filter(|pid| {
                            self.views
                                .get(pid)
                                .is_some_and(|v| v.supports_custom_container_view(&self.router))
                        });
                    let (mut feed_items, _) = self.router.collect_feed_items(
                        &self.workspace,
                        tree,
                        active.id,
                        &self.media,
                        &self.settings,
                        false,
                    );
                    let mode = match tree.container_view_mode(active.id) {
                        ContainerViewMode::PluginMerged if hom_pid.is_some() => {
                            ContainerViewMode::PluginMerged
                        }
                        ContainerViewMode::UnifiedFeed => ContainerViewMode::UnifiedFeed,
                        ContainerViewMode::FolderOverview => ContainerViewMode::FolderOverview,
                        _ => {
                            if hom_pid.is_some() {
                                ContainerViewMode::PluginMerged
                            } else if !feed_items.is_empty() {
                                ContainerViewMode::UnifiedFeed
                            } else {
                                ContainerViewMode::FolderOverview
                            }
                        }
                    };
                    match mode {
                        ContainerViewMode::PluginMerged => {
                            if let Some(pid) = hom_pid
                                && let Some(v) = self.views.get(pid)
                                && let Some(node) = v.view_container(
                                    &self.router,
                                    &self.workspace,
                                    &self.media,
                                    active.id,
                                    &descendants,
                                )
                            {
                                return node;
                            }
                            MockViewNode::FolderOverview(descendants.len())
                        }
                        ContainerViewMode::UnifiedFeed => {
                            sort_feed_items_chronologically(&mut feed_items, true);
                            MockViewNode::UnifiedFeed(feed_items)
                        }
                        _ => MockViewNode::FolderOverview(descendants.len()),
                    }
                }
                ShellTabKind::Blank => MockViewNode::FolderOverview(0),
            }
        }
    }

    let mut shell = MockNonIcedShell::new();
    let _ = (&shell.sandbox, &shell.profile);

    // 1. Homogeneous ChanCore Container with a loaded Thread child:
    //    `MinimalMockChanView` only ports `ChanRoute::Thread` and omits `view_container`,
    //    so `Auto` mode falls back cleanly to `UnifiedFeed`!
    let cont_fx = shell.workspace.modify_tab(
        shell.win_id,
        TabModifyOp::AddContainer {
            parent_id: None,
            title: "Chan Folder".to_string(),
            select: false,
        },
    );
    let cont_id = cont_fx.affected_tab.expect("container");
    let (NavAction::FocusOrOpen {
        route: thread_route,
        ..
    }, _) = shell
        .router
        .parse_url(
            "https://boards.4chan.org/g/thread/110203754",
            None,
            false,
            &shell.settings,
            false,
        )
        .expect("thread url")
    else {
        panic!("expected FocusOrOpen");
    };
    let th_fx = shell.workspace.modify_tab(
        shell.win_id,
        TabModifyOp::AddTab {
            parent_id: Some(cont_id),
            title: "/g/ - #110203754".to_string(),
            kind: ShellTabKind::View(thread_route),
            force_private: false,
            select: true,
        },
    );
    let th_tid = th_fx.affected_tab.expect("thread tab");
    for (pid, out) in shell.router.reconcile(
        &shell.workspace,
        &th_fx,
        KeyModifiers::EMPTY,
        &mut shell.media,
        &shell.settings,
        false,
    ) {
        shell.pump(&pid, out).await;
    }

    let ctx = shell.ctx();
    let repo = shell
        .router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let load_out = shell.router.send_plugin_message::<ChanCore>(
        &shell.workspace,
        ctx,
        &mut shell.media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo,
            false,
            th_tid,
            "g",
            110203754,
            false,
            Ok(Thread {
                posts: vec![
                    Post {
                        no: 110203754,
                        resto: 0,
                        sub: Some("Non-Iced Thread".to_string()),
                        com: Some("OP rendered without Iced".to_string()),
                        time: 1_700_000_100,
                        name: "Anonymous".to_string(),
                        ..Default::default()
                    },
                    Post {
                        no: 110203755,
                        resto: 110203754,
                        com: Some("Reply rendered without Iced".to_string()),
                        time: 1_700_000_200,
                        name: "Anonymous".to_string(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
        ),
    );
    shell.pump(CHAN_PLUGIN_ID, load_out).await;

    assert_eq!(
        shell.render_active_tab(),
        MockViewNode::ThreadStream {
            board: "g".to_string(),
            thread_no: 110203754,
            post_nos: vec![110203754, 110203755],
        }
    );

    // 2. Default `view_panel` -> `None` and `render_screenshot` -> `Err` handled cleanly by `ChanCore`
    let ctx = shell.ctx();
    let qr_out = shell.router.send_plugin_message::<ChanCore>(
        &shell.workspace,
        ctx,
        &mut shell.media,
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::Open),
    );
    shell.pump(CHAN_PLUGIN_ID, qr_out).await;
    assert_eq!(
        shell
            .views
            .get(CHAN_PLUGIN_ID)
            .expect("chan view")
            .view_panel(
                &shell.router,
                &shell.workspace,
                &shell.media,
                bough_plugin_chan::QUICK_REPLY_PANEL_KEY,
                Some(th_tid),
            ),
        None
    );

    let ctx = shell.ctx();
    let shot_turn1 = shell.router.send_plugin_message::<ChanCore>(
        &shell.workspace,
        ctx,
        &mut shell.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::ScreenshotThread),
    );
    let shot_req = shot_turn1
        .screenshot_requests
        .into_iter()
        .next()
        .expect("screenshot request");
    let shot_res = shell
        .views
        .get_mut(CHAN_PLUGIN_ID)
        .expect("chan view")
        .render_screenshot(
            &shell.router,
            &shell.workspace,
            &shell.media,
            shot_req.tab_id,
            shot_req.payload.as_ref(),
        );
    assert!(shot_res.is_err());
    let ctx = shell.ctx();
    let _ = shell.router.update_plugin(
        &shell.workspace,
        ctx,
        &mut shell.media,
        (shot_req.on_complete)(shot_res),
    );
    let shot_status = shell
        .router
        .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(th_tid))
        .and_then(|s| s.screenshot_status().map(str::to_string))
        .unwrap_or_default();
    assert!(
        shot_status.contains("Screenshot rasterizer not implemented"),
        "ChanCore must record clean screenshot error from default render_screenshot fallback, got: {shot_status}"
    );

    // 3. Activate homogeneous ChanCore container -> renders UnifiedFeed with 2 FeedItems
    let sel_cont = shell
        .workspace
        .modify_tab(shell.win_id, TabModifyOp::Select(cont_id));
    for (pid, out) in shell.router.reconcile(
        &shell.workspace,
        &sel_cont,
        KeyModifiers::EMPTY,
        &mut shell.media,
        &shell.settings,
        false,
    ) {
        shell.pump(&pid, out).await;
    }
    match shell.render_active_tab() {
        MockViewNode::UnifiedFeed(items) => {
            assert_eq!(items.len(), 2);
            assert_eq!(items[0].plugin_id, CHAN_PLUGIN_ID);
        }
        other => panic!("Expected UnifiedFeed fallback for homogeneous Chan container, got {other:?}"),
    }

    // 4. Add NotesCore tab under the same container -> renders NotesCore + interleaves FeedItems
    let (NavAction::FocusOrOpen {
        route: note_route, ..
    }, _) = shell
        .router
        .parse_url("note:welcome", None, false, &shell.settings, false)
        .expect("notes url")
    else {
        panic!("expected FocusOrOpen for note:welcome");
    };
    let note_fx = shell.workspace.modify_tab(
        shell.win_id,
        TabModifyOp::AddTab {
            parent_id: Some(cont_id),
            title: "Welcome".to_string(),
            kind: ShellTabKind::View(note_route),
            force_private: false,
            select: true,
        },
    );
    let note_tid = note_fx.affected_tab.expect("note tab");
    for (pid, out) in shell.router.reconcile(
        &shell.workspace,
        &note_fx,
        KeyModifiers::EMPTY,
        &mut shell.media,
        &shell.settings,
        false,
    ) {
        shell.pump(&pid, out).await;
    }
    let ctx = shell.ctx();
    let _ = shell.router.send_plugin_message::<NotesCore>(
        &shell.workspace,
        ctx,
        &mut shell.media,
        NOTES_PLUGIN_ID,
        NotesMessage::DraftChanged(note_tid, "Headless note paragraph".to_string()),
    );
    let ctx = shell.ctx();
    let _ = shell.router.send_plugin_message::<NotesCore>(
        &shell.workspace,
        ctx,
        &mut shell.media,
        NOTES_PLUGIN_ID,
        NotesMessage::AppendParagraph(note_tid),
    );
    match shell.render_active_tab() {
        MockViewNode::NoteStream { slug, paragraphs } => {
            assert_eq!(slug, "welcome");
            assert!(paragraphs.iter().any(|p| p == "Headless note paragraph"));
        }
        other => panic!("Expected NoteStream, got {other:?}"),
    }

    let sel_cont2 = shell
        .workspace
        .modify_tab(shell.win_id, TabModifyOp::Select(cont_id));
    let _ = shell.router.reconcile(
        &shell.workspace,
        &sel_cont2,
        KeyModifiers::EMPTY,
        &mut shell.media,
        &shell.settings,
        false,
    );
    match shell.render_active_tab() {
        MockViewNode::UnifiedFeed(items) => {
            assert!(items.iter().any(|i| i.plugin_id == CHAN_PLUGIN_ID));
            assert!(items.iter().any(|i| i.plugin_id == NOTES_PLUGIN_ID));
        }
        other => panic!("Expected mixed Chan+Notes UnifiedFeed, got {other:?}"),
    }

    // 5. Unported Board, Catalog, and Archive routes render mock_unimplemented_route_placeholder
    for url in ["https://boards.4chan.org/g/", "/g/catalog", "chan://g/archive"] {
        let (nav, _) = shell
            .router
            .parse_url(url, None, false, &shell.settings, false)
            .unwrap_or_else(|| panic!("claim {url}"));
        let route = match nav {
            NavAction::OpenNew { route, .. } | NavAction::FocusOrOpen { route, .. } => route,
            other => panic!("unexpected nav: {other:?}"),
        };
        let ufx = shell.workspace.modify_tab(
            shell.win_id,
            TabModifyOp::AddTab {
                parent_id: None,
                title: url.to_string(),
                kind: ShellTabKind::View(route),
                force_private: false,
                select: true,
            },
        );
        for (pid, out) in shell.router.reconcile(
            &shell.workspace,
            &ufx,
            KeyModifiers::EMPTY,
            &mut shell.media,
            &shell.settings,
            false,
        ) {
            shell.pump(&pid, out).await;
        }
        assert!(
            matches!(shell.render_active_tab(), MockViewNode::Placeholder { .. }),
            "Unported route {url} must render Placeholder"
        );
    }
}

#[tokio::test]
async fn test_out_of_order_screenshot_completions_save_both_files_while_newer_wins_clipboard_and_status() {
    use bough_plugin_chan::core::screenshot::ChanScreenshotJob;
    use bough_plugin_chan::model::command::AppCommand;
    use bough_plugin_chan::model::settings::SettingsMessage;
    use bough_runtime::{ClipboardPayload, RenderedScreenshot};
    use std::sync::Arc;

    let mut h = HeadlessChanHarness::new("chan_out_of_order_screenshots");
    let shots_dir = h.sandbox.join("out_of_order_shots");
    std::fs::create_dir_all(&shots_dir).expect("create shots_dir");

    for msg in [
        SettingsMessage::ScreenshotsInputChanged(shots_dir.to_string_lossy().to_string()),
        SettingsMessage::SaveScreenshotsDirectory,
    ] {
        let ctx = h.ctx();
        let out = h.router.send_plugin_message::<ChanCore>(
            &h.workspace,
            ctx,
            &mut h.media,
            CHAN_PLUGIN_ID,
            Message::Settings(msg),
        );
        h.pump_outcome(out).await;
    }

    let (nav, _) = h
        .router
        .parse_url(
            "https://boards.4chan.org/g/thread/777000",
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
            title: "/g/ - #777000".to_string(),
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
    let repo = h.repo();
    let load_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo,
            false,
            tid,
            "g",
            777_000,
            false,
            Ok(Thread::new(vec![
                Post {
                    no: 777_000,
                    resto: 0,
                    time: 1_710_777_000,
                    name: "Anonymous".to_string(),
                    sub: Some("Sequence Ordering Thread".to_string()),
                    com: Some("OP post".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 777_001,
                    resto: 777_000,
                    time: 1_710_777_010,
                    name: "Anonymous".to_string(),
                    com: Some("Reply 1".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 777_002,
                    resto: 777_000,
                    time: 1_710_777_020,
                    name: "Anonymous".to_string(),
                    com: Some("Reply 2".to_string()),
                    ..Default::default()
                },
            ])),
        ),
    );
    h.pump_outcome(load_out).await;

    // 1. Trigger seq 1 (slower full-thread ScreenshotThread -> `-all.png`)
    let ctx = h.ctx();
    let req1_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::ScreenshotThread),
    );
    let req1 = req1_out
        .screenshot_requests
        .into_iter()
        .next()
        .expect("seq 1 screenshot request");
    let job1_filename = req1
        .payload
        .downcast_ref::<ChanScreenshotJob>()
        .expect("ChanScreenshotJob 1")
        .plan
        .filename
        .clone();

    // 2. Immediately trigger seq 2 (faster single-post ScreenshotSelectedPosts -> `-p777000.png`)
    let ctx = h.ctx();
    let req2_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::ScreenshotSelectedPosts),
    );
    let req2 = req2_out
        .screenshot_requests
        .into_iter()
        .next()
        .expect("seq 2 screenshot request");
    let job2_filename = req2
        .payload
        .downcast_ref::<ChanScreenshotJob>()
        .expect("ChanScreenshotJob 2")
        .plan
        .filename
        .clone();
    assert_ne!(job1_filename, job2_filename);

    let encode_solid = |w: u32, h: u32, px: [u8; 4]| -> RenderedScreenshot {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(px));
        let mut png_bytes = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .expect("encode solid png");
        RenderedScreenshot {
            width: w,
            height: h,
            rgba: Arc::new(img.into_raw()),
            png_bytes,
        }
    };

    // 3. Newer seq 2 finishes FIRST (8x6 green)
    let msg2 = (req2.on_complete)(Ok(encode_solid(8, 6, [10, 220, 40, 255])));
    let ctx = h.ctx();
    let complete2_out = h
        .router
        .update_plugin(&h.workspace, ctx, &mut h.media, msg2);
    assert!(matches!(
        &complete2_out.clipboard_write,
        Some(ClipboardPayload::RgbaImage { width: 8, height: 6, .. })
    ));

    // 4. Older seq 1 finishes SECOND (12x24 red)
    let msg1 = (req1.on_complete)(Ok(encode_solid(12, 24, [220, 20, 30, 255])));
    let ctx = h.ctx();
    let complete1_out = h
        .router
        .update_plugin(&h.workspace, ctx, &mut h.media, msg1);

    // Both archive PNGs MUST be saved on disk:
    assert!(
        shots_dir.join(&job1_filename).is_file(),
        "Older non-private screenshot seq 1 must still persist its archive PNG"
    );
    assert!(
        shots_dir.join(&job2_filename).is_file(),
        "Newer non-private screenshot seq 2 must persist its archive PNG"
    );

    // Older seq 1 MUST NOT overwrite clipboard or tab status banner!
    assert!(
        complete1_out.clipboard_write.is_none(),
        "Older screenshot seq 1 completing second must NOT emit clipboard_write"
    );
    assert!(matches!(
        &h.router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan").last_clipboard_payload,
        Some(ClipboardPayload::RgbaImage { width: 8, height: 6, .. })
    ));
    assert_eq!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.screenshot_status()),
        Some(format!("📸 Saved & Copied ({job2_filename})").as_str()),
        "Older screenshot seq 1 completing second must NOT clobber newer seq 2 status banner"
    );
}

#[tokio::test]
async fn test_private_tab_in_flight_screenshot_discarded_after_all_private_closed() {
    use bough_plugin_chan::model::command::AppCommand;
    use bough_plugin_chan::model::settings::SettingsMessage;
    use bough_runtime::RenderedScreenshot;
    use std::sync::Arc;

    let mut h = HeadlessChanHarness::new("chan_private_epoch_screenshot_cancel");
    let shots_dir = h.sandbox.join("priv_cancel_shots");
    std::fs::create_dir_all(&shots_dir).expect("create shots_dir");

    for msg in [
        SettingsMessage::ScreenshotsInputChanged(shots_dir.to_string_lossy().to_string()),
        SettingsMessage::SaveScreenshotsDirectory,
    ] {
        let ctx = h.ctx();
        let out = h.router.send_plugin_message::<ChanCore>(
            &h.workspace,
            ctx,
            &mut h.media,
            CHAN_PLUGIN_ID,
            Message::Settings(msg),
        );
        h.pump_outcome(out).await;
    }

    let (nav, _) = h
        .router
        .parse_url(
            "https://boards.4chan.org/g/thread/888111",
            None,
            true,
            &h.shell_settings,
            false,
        )
        .expect("private thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };
    let fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "Private /g/ - #888111".to_string(),
            kind: ShellTabKind::View(route),
            force_private: true,
            select: true,
        },
    );
    let priv_tid = fx.affected_tab.expect("priv_tid");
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
    let repo = h.repo();
    let load_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo,
            true,
            priv_tid,
            "g",
            888_111,
            false,
            Ok(Thread::new(vec![Post {
                no: 888_111,
                resto: 0,
                time: 1_710_888_111,
                name: "Anonymous".to_string(),
                com: Some("Confidential private post".to_string()),
                ..Default::default()
            }])),
        ),
    );
    h.pump_outcome(load_out).await;

    // Trigger screenshot in PrivateTab
    let ctx = h.ctx();
    let shot_out = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(AppCommand::ScreenshotSelectedPosts),
    );
    let req = shot_out
        .screenshot_requests
        .into_iter()
        .next()
        .expect("private screenshot request");

    // Close & purge all private state (`AllPrivateClosed`) BEFORE the background screenshot worker completes!
    let _ = h.workspace.close_tab(priv_tid);
    let close_fx = h.workspace.purge_all_private_state();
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

    // Now the in-flight background worker finishes and delivers completion
    let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 10, 200, 255]));
    let mut png_bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut png_bytes),
        image::ImageFormat::Png,
    )
    .expect("encode png");
    let msg = (req.on_complete)(Ok(RenderedScreenshot {
        width: 8,
        height: 8,
        rgba: Arc::new(img.into_raw()),
        png_bytes,
    }));
    let ctx = h.ctx();
    let complete_out = h
        .router
        .update_plugin(&h.workspace, ctx, &mut h.media, msg);

    let saved_files: Vec<_> = std::fs::read_dir(&shots_dir)
        .expect("read shots_dir")
        .flatten()
        .collect();
    assert!(
        saved_files.is_empty(),
        "Cancelled PrivateTab screenshot must write zero files to disk"
    );
    assert!(
        complete_out.clipboard_write.is_none(),
        "PrivateTab screenshot completing after AllPrivateClosed must NOT emit clipboard_write"
    );
    assert!(
        h.router
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload
            .is_none(),
        "PrivateTab screenshot completing after AllPrivateClosed must NOT populate last_clipboard_payload"
    );
}

#[tokio::test]
async fn test_open_private_tab_screenshot_seq_blocks_older_public_screenshot_from_clobbering_clipboard_on_ok_and_err()
 {
    use bough_plugin_chan::model::command::AppCommand;
    use bough_plugin_chan::model::settings::SettingsMessage;
    use bough_runtime::{ClipboardPayload, RenderedScreenshot};
    use std::sync::Arc;

    let mut h = HeadlessChanHarness::new("chan_private_vs_public_clipboard_seq_guard");
    let shots_dir = h.sandbox.join("priv_pub_seq_shots");
    std::fs::create_dir_all(&shots_dir).expect("create shots_dir");

    for msg in [
        SettingsMessage::ScreenshotsInputChanged(shots_dir.to_string_lossy().to_string()),
        SettingsMessage::SaveScreenshotsDirectory,
    ] {
        let ctx = h.ctx();
        let out = h.router.send_plugin_message::<ChanCore>(
            &h.workspace,
            ctx,
            &mut h.media,
            CHAN_PLUGIN_ID,
            Message::Settings(msg),
        );
        h.pump_outcome(out).await;
    }

    // Open public thread tab `pub_tid`
    let (pub_nav, _) = h
        .router
        .parse_url(
            "https://boards.4chan.org/g/thread/910000",
            None,
            false,
            &h.shell_settings,
            false,
        )
        .expect("public url");
    let (NavAction::FocusOrOpen { route: pub_route, .. }
    | NavAction::OpenNew { route: pub_route, .. }) = pub_nav
    else {
        panic!("unexpected nav");
    };
    let pub_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #910000".to_string(),
            kind: ShellTabKind::View(pub_route),
            force_private: false,
            select: true,
        },
    );
    let pub_tid = pub_fx.affected_tab.expect("pub_tid");
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &pub_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }
    let ctx = h.ctx();
    let repo = h.repo();
    let pub_load = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo,
            false,
            pub_tid,
            "g",
            910_000,
            false,
            Ok(Thread::new(vec![Post {
                no: 910_000,
                resto: 0,
                time: 1_710_910_000,
                name: "Anonymous".to_string(),
                com: Some("Public OP".to_string()),
                ..Default::default()
            }])),
        ),
    );
    h.pump_outcome(pub_load).await;

    // Open private thread tab `priv_tid`
    let (priv_nav, _) = h
        .router
        .parse_url(
            "https://boards.4chan.org/g/thread/920000",
            None,
            true,
            &h.shell_settings,
            false,
        )
        .expect("private url");
    let (NavAction::FocusOrOpen { route: priv_route, .. }
    | NavAction::OpenNew { route: priv_route, .. }) = priv_nav
    else {
        panic!("unexpected nav");
    };
    let priv_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "Private /g/ - #920000".to_string(),
            kind: ShellTabKind::View(priv_route),
            force_private: true,
            select: false,
        },
    );
    let priv_tid = priv_fx.affected_tab.expect("priv_tid");
    for (_, out) in h.router.reconcile(
        &h.workspace,
        &priv_fx,
        KeyModifiers::EMPTY,
        &mut h.media,
        &h.shell_settings,
        true,
    ) {
        h.pump_outcome(out).await;
    }
    let ctx = h.ctx();
    let priv_load = h.router.send_plugin_message::<ChanCore>(
        &h.workspace,
        ctx,
        &mut h.media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo,
            true,
            priv_tid,
            "g",
            920_000,
            false,
            Ok(Thread::new(vec![Post {
                no: 920_000,
                resto: 0,
                time: 1_710_920_000,
                name: "Anonymous".to_string(),
                com: Some("Private OP".to_string()),
                ..Default::default()
            }])),
        ),
    );
    h.pump_outcome(priv_load).await;

    let encode_solid = |w: u32, h: u32, px: [u8; 4]| -> RenderedScreenshot {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(px));
        let mut png_bytes = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .expect("encode solid png");
        RenderedScreenshot {
            width: w,
            height: h,
            rgba: Arc::new(img.into_raw()),
            png_bytes,
        }
    };

    // Case 1 (Success on open PrivateTab seq = 2 vs slower public seq = 1):
    // Enqueue public seq = 1 on `pub_tid`
    let _ = h.workspace.modify_tab(h.win_id, TabModifyOp::Select(pub_tid));
    let ctx = h.ctx();
    let req1 = h
        .router
        .send_plugin_message::<ChanCore>(
            &h.workspace,
            ctx,
            &mut h.media,
            CHAN_PLUGIN_ID,
            Message::CommandTriggered(AppCommand::ScreenshotThread),
        )
        .screenshot_requests
        .into_iter()
        .next()
        .expect("public seq 1");

    // Switch to open PrivateTab `priv_tid` and enqueue seq = 2
    let _ = h.workspace.modify_tab(h.win_id, TabModifyOp::Select(priv_tid));
    let ctx = h.ctx();
    let req2 = h
        .router
        .send_plugin_message::<ChanCore>(
            &h.workspace,
            ctx,
            &mut h.media,
            CHAN_PLUGIN_ID,
            Message::CommandTriggered(AppCommand::ScreenshotSelectedPosts),
        )
        .screenshot_requests
        .into_iter()
        .next()
        .expect("private seq 2");

    // Private seq = 2 completes FIRST with 6x6 cyan
    let msg2 = (req2.on_complete)(Ok(encode_solid(6, 6, [20, 220, 220, 255])));
    let ctx = h.ctx();
    let out2 = h.router.update_plugin(&h.workspace, ctx, &mut h.media, msg2);
    assert!(matches!(
        &out2.clipboard_write,
        Some(ClipboardPayload::RgbaImage { width: 6, height: 6, .. })
    ));

    // Older public seq = 1 completes SECOND with 16x16 red: MUST NOT overwrite seq = 2's clipboard!
    let msg1 = (req1.on_complete)(Ok(encode_solid(16, 16, [220, 20, 20, 255])));
    let ctx = h.ctx();
    let out1 = h.router.update_plugin(&h.workspace, ctx, &mut h.media, msg1);
    assert!(
        out1.clipboard_write.is_none(),
        "Older public screenshot seq 1 completing after newer open PrivateTab seq 2 (Ok) must NOT overwrite clipboard"
    );
    assert!(matches!(
        &h.router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan").last_clipboard_payload,
        Some(ClipboardPayload::RgbaImage { width: 6, height: 6, .. })
    ));

    // Case 2 (Error on open PrivateTab seq = 4 vs slower public seq = 3):
    // Enqueue public seq = 3 on `pub_tid`
    let _ = h.workspace.modify_tab(h.win_id, TabModifyOp::Select(pub_tid));
    let ctx = h.ctx();
    let req3 = h
        .router
        .send_plugin_message::<ChanCore>(
            &h.workspace,
            ctx,
            &mut h.media,
            CHAN_PLUGIN_ID,
            Message::CommandTriggered(AppCommand::ScreenshotThread),
        )
        .screenshot_requests
        .into_iter()
        .next()
        .expect("public seq 3");

    // Switch to open PrivateTab `priv_tid` and enqueue seq = 4
    let _ = h.workspace.modify_tab(h.win_id, TabModifyOp::Select(priv_tid));
    let ctx = h.ctx();
    let req4 = h
        .router
        .send_plugin_message::<ChanCore>(
            &h.workspace,
            ctx,
            &mut h.media,
            CHAN_PLUGIN_ID,
            Message::CommandTriggered(AppCommand::ScreenshotSelectedPosts),
        )
        .screenshot_requests
        .into_iter()
        .next()
        .expect("private seq 4");

    // Private seq = 4 fails FIRST with Err(...)
    let msg4 = (req4.on_complete)(Err("Simulated offscreen adapter failure".to_string()));
    let ctx = h.ctx();
    let _ = h.router.update_plugin(&h.workspace, ctx, &mut h.media, msg4);

    // Older public seq = 3 completes SECOND with 20x20 yellow: MUST NOT overwrite clipboard either!
    let msg3 = (req3.on_complete)(Ok(encode_solid(20, 20, [240, 220, 10, 255])));
    let ctx = h.ctx();
    let out3 = h.router.update_plugin(&h.workspace, ctx, &mut h.media, msg3);
    assert!(
        out3.clipboard_write.is_none(),
        "Older public screenshot seq 3 completing after newer open PrivateTab seq 4 (Err) must NOT overwrite clipboard"
    );
    assert!(matches!(
        &h.router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan").last_clipboard_payload,
        Some(ClipboardPayload::RgbaImage { width: 6, height: 6, .. })
    ));
}


