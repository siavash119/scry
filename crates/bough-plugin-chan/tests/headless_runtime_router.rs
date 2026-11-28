use bough_core::{
    DomainKeyCode, DomainNamedKey, HistoryPruneOp, KeyModifiers, KeyPressInput, NavAction,
    ShellCommand, ShellTabKind, TabId, TabModifyOp,
};
use bough_plugin_chan::model::api::post::Post;
use bough_plugin_chan::model::api::{PostSubmissionOutcome, Thread};
use bough_plugin_chan::model::archive_store::ArchiveStore;
use bough_plugin_chan::model::repository::ChanRepository;
use bough_plugin_chan::model::tab::{ChanRoute, ChanTabKindExt};
use bough_plugin_chan::{CHAN_PLUGIN_ID, ChanCore, Message};
use bough_runtime::{
    ActiveSurface, MediaStore, PluginRoute, RouterMessage, RuntimeRouter, RuntimeWindowId,
    ShellAction, ShellBoot, ShellCore, ShellFocusRequest, ShellProfile, ShellWorkspace,
};

fn chan_msg(msg: Message) -> RouterMessage {
    RouterMessage::new(CHAN_PLUGIN_ID, msg)
}

fn chan_repo(core: &ShellCore) -> ChanRepository {
    core.router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan registered")
        .repo
        .clone()
}

fn primary_window(core: &ShellCore) -> RuntimeWindowId {
    core.workspace().focused_id().expect("primary window")
}

fn parse_url_in_core(
    core: &mut ShellCore,
    url: &str,
    is_private: bool,
) -> Option<(NavAction<PluginRoute>, bough_runtime::PluginTask<RouterMessage>)> {
    let settings = core.settings().shell_settings().clone();
    core.router_mut()
        .parse_url(url, None, is_private, &settings, false)
}

fn add_tab_and_get_id(
    core: &mut ShellCore,
    window_id: RuntimeWindowId,
    parent_id: Option<TabId>,
    title: impl Into<String>,
    route: PluginRoute,
    force_private: bool,
    select: bool,
) -> TabId {
    let before: std::collections::HashSet<TabId> = core
        .workspace()
        .window(window_id)
        .expect("window")
        .tab_tree()
        .nodes
        .keys()
        .copied()
        .collect();
    core.dispatch(ShellAction::ModifyTab {
        window_id,
        op: TabModifyOp::AddTab {
            parent_id,
            title: title.into(),
            kind: ShellTabKind::View(route),
            force_private,
            select,
        },
    });
    core.workspace()
        .window(window_id)
        .expect("window")
        .tab_tree()
        .nodes
        .keys()
        .copied()
        .find(|id| !before.contains(id))
        .expect("added tab id")
}

fn add_container_and_get_id(
    core: &mut ShellCore,
    window_id: RuntimeWindowId,
    parent_id: Option<TabId>,
    title: impl Into<String>,
    select: bool,
) -> TabId {
    let before: std::collections::HashSet<TabId> = core
        .workspace()
        .window(window_id)
        .expect("window")
        .tab_tree()
        .nodes
        .keys()
        .copied()
        .collect();
    core.dispatch(ShellAction::ModifyTab {
        window_id,
        op: TabModifyOp::AddContainer {
            parent_id,
            title: title.into(),
            select,
        },
    });
    core.workspace()
        .window(window_id)
        .expect("window")
        .tab_tree()
        .nodes
        .keys()
        .copied()
        .find(|id| !before.contains(id))
        .expect("added container id")
}

#[tokio::test]
async fn test_headless_chan_core_url_routing_async_loads_badges_container_and_feed_items() {
    let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let (_sandbox, mut core) = ShellCore::sandboxed("chan_core_routing_and_loads", router);
    core.settle().await;
    let win_id = primary_window(&core);

    // 1. URL claiming across Board, Catalog, Thread with #p fragment, and Archive
    let (board_nav, _) = parse_url_in_core(&mut core, "https://boards.4chan.org/g/", false)
        .expect("ChanCore should claim /g/ board URL");
    let board_route = match board_nav {
        NavAction::OpenNew { route, .. } => {
            assert_eq!(route.plugin_id, CHAN_PLUGIN_ID);
            assert!(matches!(
                route.typed::<ChanRoute>(),
                Some(ChanRoute::Board { board_code, page: 1, .. }) if board_code == "g"
            ));
            route
        }
        other => panic!("unexpected board nav: {other:?}"),
    };

    let (cat_nav, _) = parse_url_in_core(&mut core, "/g/catalog", false)
        .expect("ChanCore should claim /g/catalog");
    let cat_route = match cat_nav {
        NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected catalog nav: {other:?}"),
    };

    let (arch_nav, _) = parse_url_in_core(&mut core, "chan://g/archive", false)
        .expect("ChanCore should claim chan://g/archive");
    let arch_route = match arch_nav {
        NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected archive nav: {other:?}"),
    };

    let (thread_nav, _) = parse_url_in_core(
        &mut core,
        "https://boards.4chan.org/g/thread/110203754#p110203755",
        false,
    )
    .expect("ChanCore should claim thread URL with fragment");
    let thread_route = match thread_nav {
        NavAction::FocusOrOpen { route, .. } => route,
        other => panic!("unexpected thread nav: {other:?}"),
    };

    // 2. Seed an archived thread so ArchiveStore + Thread + Container load deterministically offline
    let storage_dir = core
        .router()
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

    // 3. Activate Board, Catalog, Archive, and Thread tabs via ShellCore and settle async tasks
    let board_tid =
        add_tab_and_get_id(&mut core, win_id, None, "/g/ - Board", board_route, false, true);
    core.settle().await;
    assert!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(board_tid))
            .and_then(|s| s.board_data())
            .is_some(),
        "Board data must load via ShellCore::settle without GUI"
    );

    // Catalog tab
    let cat_tid = add_tab_and_get_id(&mut core, win_id, None, "/g/ - Catalog", cat_route, false, true);
    core.settle().await;
    assert!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(cat_tid))
            .and_then(|s| s.catalog_data())
            .is_some(),
        "Catalog data must load via ShellCore::settle without GUI"
    );

    // Archive tab
    let arch_tid =
        add_tab_and_get_id(&mut core, win_id, None, "/g/ - Archive", arch_route, false, true);
    core.settle().await;
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(arch_tid))
            .and_then(|s| s.archive_threads())
            .map(|v| v.len()),
        Some(1),
        "Archive SQLite index must load via ShellCore::settle without GUI"
    );

    // Container + child Thread tab -> Container merged stream + FeedItem projection + unread/(You)/404 badges
    let cont_tid = add_container_and_get_id(&mut core, win_id, None, "Tech Folder", false);
    let thread_tid = add_tab_and_get_id(
        &mut core,
        win_id,
        Some(cont_tid),
        "/g/ - #110203754",
        thread_route,
        false,
        true,
    );
    core.settle().await;

    // Fragment #p110203755 focused post index 1
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(thread_tid))
            .map(|s| s.focused_idx()),
        Some(1),
        "#p110203755 URL fragment must focus reply #110203755"
    );

    // Activate container -> loads merged posts from child thread
    core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: cont_tid,
    });
    core.settle().await;
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(cont_tid))
            .map(|s| s.merged_posts().len()),
        Some(2),
        "Container activation must populate chronological MergedPostItem stream without GUI"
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
    let repo = chan_repo(&core);
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
        &repo,
        false,
        thread_tid,
        "g",
        110203754,
        true,
        Ok(updated_thread),
    ))));
    core.settle().await;
    let badge = core
        .workspace()
        .get_tab(thread_tid)
        .map(|n| n.badge.clone())
        .expect("thread badge");
    assert_eq!(badge.primary_count, 1);
    assert_eq!(badge.highlight_count, 1);
    assert_eq!(badge.highlight_label.as_deref(), Some("(You)"));

    // 404 error marks thread dead with "404" alert_label
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
        &repo,
        false,
        thread_tid,
        "g",
        110203754,
        true,
        Err("HTTP 404 Not Found".into()),
    ))));
    core.settle().await;
    assert_eq!(
        core.workspace()
            .get_tab(thread_tid)
            .and_then(|n| n.badge.alert_label.as_deref()),
        Some("404")
    );

    // FeedItem projection works toolkit-freely through ShellCore::frame
    let frame = core.frame();
    let win_frame = frame.windows.iter().find(|w| w.id == win_id).expect("win");
    match &win_frame.active_surface {
        ActiveSurface::Container {
            feed_items,
            unprojected_tabs,
            ..
        } => {
            assert_eq!(*unprojected_tabs, 0);
            assert_eq!(feed_items.len(), 3);
            assert!(feed_items.iter().any(|item| item.is_highlighted));
        }
        other => panic!("expected ActiveSurface::Container, got {other:?}"),
    }
}

#[tokio::test]
async fn test_headless_chan_core_scroll_intents_focus_cycle_and_pending_frame_scroll() {
    use bough_plugin_chan::core::QuickReplyMessage;
    use bough_plugin_chan::model::command::AppCommand;
    use bough_runtime::{PluginInputRole, ScrollAlignMode, ScrollOp, StreamScrollerKind};

    let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let (_sandbox, mut core) = ShellCore::sandboxed("chan_core_scroll_and_focus", router);
    core.settle().await;
    let win_id = primary_window(&core);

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

    let (nav, _) = parse_url_in_core(&mut core, "https://boards.4chan.org/g/thread/110203754", false)
        .expect("thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };
    let tid = add_tab_and_get_id(&mut core, win_id, None, "/g/ - #110203754", route, false, true);
    core.settle().await;

    let repo = chan_repo(&core);
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
        &repo,
        false,
        tid,
        "g",
        110203754,
        false,
        Ok(thread),
    ))));
    core.settle().await;

    // Inspect synchronous HostEffects directly from ShellCore::dispatch
    core.set_settle_capture(false);

    // 1. NavigateNext ('j') -> AlignItem(FocusStep { is_down: true }) on Thread scroller
    let down_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::NavigateNext),
    )));
    assert_eq!(down_fx.scroll_intents.len(), 1);
    assert_eq!(down_fx.scroll_intents[0].0, CHAN_PLUGIN_ID);
    assert_eq!(down_fx.scroll_intents[0].1.len(), 1);
    assert_eq!(
        down_fx.scroll_intents[0].1[0].scroller,
        StreamScrollerKind::Thread
    );
    assert!(matches!(
        &down_fx.scroll_intents[0].1[0].op,
        ScrollOp::AlignItem {
            mode: ScrollAlignMode::FocusStep { is_down: true },
            ..
        }
    ));

    // 2. NavigateBottom ('G') -> SnapBottom; JumpToPost records JumpList entry, then JumpBackward restores previous post
    let bot_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::NavigateBottom),
    )));
    assert!(
        bot_fx
            .scroll_intents
            .iter()
            .flat_map(|(_, v)| v.iter())
            .any(|i| matches!(i.op, ScrollOp::SnapBottom))
    );

    let jump_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(Message::PostStream(
        bough_plugin_chan::core::PostStreamMessage::QuoteRightClicked {
            target: bough_plugin_chan::model::api::post::QuoteTarget::Local(110203754),
        },
    ))));
    assert_eq!(jump_fx.scroll_intents.len(), 1);

    let back_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::JumpBackward),
    )));
    assert_eq!(back_fx.scroll_intents.len(), 1);

    // 3. NavigateTop ('g g'), TogglePostNesting ('c'), NavigateNextNested ('J')
    let top_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::NavigateTop),
    )));
    assert!(
        top_fx
            .scroll_intents
            .iter()
            .flat_map(|(_, v)| v.iter())
            .any(|i| matches!(i.op, ScrollOp::SnapTop))
    );

    let _ = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::TogglePostNesting),
    )));
    let nested_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::NavigateNextNested),
    )));
    assert_eq!(nested_fx.scroll_intents.len(), 1);

    // 4. ToggleInlineExpand on OP queues PendingFrameRequest -> take_pending_frame_scroll_intent resolves it
    let _ = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::NavigateTop),
    )));
    let _ = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::ToggleInlineExpand),
    )));
    let pending_intent = {
        let (chan, tabs) = core
            .router_mut()
            .plugin_with_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("core+tabs");
        chan.take_pending_frame_scroll_intent(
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

    // 5. Quick Reply ShellFocusRequest::PluginInput + Tab / Shift+Tab ShellFocusRequest::Cycle
    let qr_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(Message::QuickReply(
        QuickReplyMessage::Open,
    ))));
    assert!(qr_fx.focus_requests.contains(&ShellFocusRequest::PluginInput {
        plugin_id: CHAN_PLUGIN_ID.to_string(),
        role: PluginInputRole::ComposerBody,
        select_all: false,
    }));

    let tab_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win_id),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab),
        is_input_focused: true,
    });
    assert!(
        tab_fx
            .focus_requests
            .contains(&ShellFocusRequest::Cycle { reverse: false })
    );

    let _ = core.dispatch(ShellAction::ModifiersChanged(KeyModifiers {
        shift: true,
        ..KeyModifiers::EMPTY
    }));
    let shift_tab_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win_id),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab).with_shift(),
        is_input_focused: true,
    });
    assert!(
        shift_tab_fx
            .focus_requests
            .contains(&ShellFocusRequest::Cycle { reverse: true })
    );
}

#[tokio::test]
async fn test_headless_chan_core_clipboard_file_dialogs_and_subscriptions() {
    use bough_plugin_chan::core::{QuickReplyMessage, SettingsMessage};
    use bough_plugin_chan::model::command::AppCommand;
    use bough_runtime::{ClipboardPayload, ClipboardReadData, ClipboardReadKind, FileDialogKind};

    let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let (sandbox, mut core) = ShellCore::sandboxed("chan_core_clipboard_dialogs_subs", router);
    core.settle().await;
    let win_id = primary_window(&core);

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
        let storage_dir = core
            .router()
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

    let (nav, _) = parse_url_in_core(&mut core, "https://boards.4chan.org/g/thread/110203754", false)
        .expect("thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };
    let tid = add_tab_and_get_id(&mut core, win_id, None, "/g/ - #110203754", route, false, true);
    core.settle().await;

    core.set_settle_capture(false);

    // 1. CopyPostText -> ClipboardPayload::Text
    let text_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::CopyPostText),
    )));
    assert!(
        text_fx
            .clipboard_writes
            .iter()
            .any(|p| matches!(p, ClipboardPayload::Text(s) if s.contains("Hello clipboard text")))
    );

    // 2. CopyPostMedia -> decodes locally cached PNG into ClipboardPayload::RgbaImage
    let media_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::CopyPostMedia),
    )));
    assert!(
        media_fx
            .clipboard_writes
            .iter()
            .any(|p| matches!(p, ClipboardPayload::RgbaImage { width: 2, height: 2, .. }))
    );

    // 3. Clear internal clipboard caches to exercise external OS ClipboardReadRequest (Text -> Image -> attaches PNG bytes in memory)
    core.router_mut()
        .plugin_mut::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .last_clipboard_payload = None;
    core.set_sandbox_clipboard(None);
    let _ = core.dispatch(ShellAction::PluginMessage(chan_msg(Message::QuickReply(
        QuickReplyMessage::Open,
    ))));
    let paste_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(Message::QuickReply(
        QuickReplyMessage::PasteOrAttachClipboard,
    ))));
    assert_eq!(paste_fx.clipboard_reads.len(), 1);
    let read_req = paste_fx.clipboard_reads.into_iter().next().expect("read req");
    assert_eq!(read_req.kind, ClipboardReadKind::Text);
    let next_msg = (read_req.on_read)(ClipboardReadData {
        text: None,
        image_png: None,
    });
    let img_read_fx = core.dispatch(ShellAction::PluginMessage(next_msg));
    assert_eq!(img_read_fx.clipboard_reads.len(), 1);
    let img_req = img_read_fx
        .clipboard_reads
        .into_iter()
        .next()
        .expect("image read req");
    assert_eq!(img_req.kind, ClipboardReadKind::Image);
    let attach_msg = (img_req.on_read)(ClipboardReadData {
        text: None,
        image_png: Some(png_bytes),
    });
    core.set_settle_capture(true);
    core.dispatch(ShellAction::PluginMessage(attach_msg));
    core.settle().await;
    assert!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .is_some_and(|s| s.draft().clipboard_image_png.is_some()),
        "Clipboard PNG bytes must attach in memory to PostDraft"
    );

    // 4. FileDialogRequests (BrowseFile & BrowseStorageDirectory)
    core.set_settle_capture(false);
    let browse_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(Message::QuickReply(
        QuickReplyMessage::BrowseFile,
    ))));
    assert_eq!(browse_fx.file_dialogs.len(), 1);
    assert!(matches!(
        browse_fx.file_dialogs[0].spec.kind,
        FileDialogKind::PickFile { .. }
    ));

    let folder_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(Message::Settings(
        SettingsMessage::BrowseStorageDirectory,
    ))));
    assert_eq!(folder_fx.file_dialogs.len(), 1);
    assert!(matches!(
        folder_fx.file_dialogs[0].spec.kind,
        FileDialogKind::PickDirectory
    ));
    let custom_storage = sandbox.path().join("custom_storage");
    let folder_msg = (folder_fx
        .file_dialogs
        .into_iter()
        .next()
        .expect("folder dialog")
        .on_picked)(Some(custom_storage.clone()));
    let _ = core.dispatch(ShellAction::PluginMessage(folder_msg));
    assert_eq!(
        core.router()
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .map(|c| c.settings.storage_directory.clone()),
        Some(custom_storage)
    );

    // 5. Subscriptions: AutoUpdateTick timer only when idle (zero GIF AnimationTick!)
    let idle_subs = core.router().plugin_subscriptions(
        core.workspace(),
        Some(tid),
        core.media_store(),
        core.settings(),
        false,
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
    let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let (_sandbox, mut core) = ShellCore::sandboxed("chan_core_private_isolation", router);
    core.settle().await;
    let main_win = primary_window(&core);

    let (nav, _) = parse_url_in_core(&mut core, "https://boards.4chan.org/g/thread/110203754", true)
        .expect("thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };

    let open_fx = core.dispatch(ShellAction::Command {
        window_id: Some(main_win),
        command: ShellCommand::NewPrivateWindow,
    });
    core.settle().await;
    let priv_win = open_fx
        .opened_windows
        .first()
        .map(|(wid, _)| *wid)
        .expect("opened private window");

    let priv_tid = add_tab_and_get_id(
        &mut core,
        priv_win,
        None,
        "/g/ - #110203754",
        route.clone(),
        true,
        true,
    );
    core.settle().await;

    let repo = chan_repo(&core);
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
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
    ))));
    core.settle().await;

    // Seed private bytes into ChanRepository to verify AllPrivateClosed purges them
    core.router()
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
    // and verify closing priv_tid purges ChanCore & ShellCore clipboard caches immediately!
    let priv_tid2 = add_tab_and_get_id(
        &mut core,
        priv_win,
        None,
        "/g/ - #110203755",
        route,
        true,
        false,
    );
    core.settle().await;

    core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(bough_plugin_chan::model::command::AppCommand::CopyPostText),
    )));
    core.settle().await;
    assert!(
        core.router()
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload
            .is_some()
    );
    assert!(core.sandbox_clipboard().is_some());

    core.dispatch(ShellAction::CloseTab(priv_tid));
    core.settle().await;
    assert!(core.workspace().has_any_private_context());
    assert!(
        core.router()
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload
            .is_none(),
        "Closing a PrivateTab must clear ChanCore::last_clipboard_payload"
    );
    assert!(
        core.sandbox_clipboard().is_none(),
        "Closing a PrivateTab must clear ShellCore::sandbox_clipboard"
    );

    // Copy private text again on priv_tid2, then verify AllPrivateClosed purges clipboard caches too
    core.dispatch(ShellAction::SelectTab {
        window_id: Some(priv_win),
        tab_id: priv_tid2,
    });
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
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
    ))));
    core.settle().await;
    core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(bough_plugin_chan::model::command::AppCommand::CopyPostText),
    )));
    core.settle().await;
    assert!(core.sandbox_clipboard().is_some());

    // Verify zero SQLite/JSON archive files were written under storage
    let storage_dir = core
        .router()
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

    // Close private window + clear private closed-window history -> triggers AllPrivateClosed -> purges private TabSession + private media bytes
    core.dispatch(ShellAction::CloseWindow(priv_win));
    core.dispatch(ShellAction::PruneClosedHistory {
        window_id: Some(main_win),
        op: HistoryPruneOp::ClearAll,
    });
    core.settle().await;
    assert!(!core.workspace().has_any_private_context());

    assert!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(priv_tid))
            .is_none(),
        "Private tab state must be purged on AllPrivateClosed"
    );
    assert!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(priv_tid2))
            .is_none(),
        "Second private tab state must be purged on AllPrivateClosed"
    );
    assert!(
        !core
            .router()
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
        core.router()
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload
            .is_none(),
        "ChanCore::last_clipboard_payload must be purged on AllPrivateClosed"
    );
    assert!(
        core.sandbox_clipboard().is_none(),
        "ShellCore::sandbox_clipboard must be purged on AllPrivateClosed"
    );
}

#[tokio::test]
async fn test_headless_chan_core_declarative_settings_and_screenshot_pipeline() {
    use std::sync::Arc;

    use bough_plugin_chan::core::{ChanScreenshotJob, SettingsMessage, SettingsNumericField};
    use bough_plugin_chan::model::command::AppCommand;
    use bough_runtime::{ClipboardPayload, RenderedScreenshot};

    let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let (_sandbox, mut core) =
        ShellCore::sandboxed("chan_core_settings_and_screenshot", router);
    core.settle().await;
    let win_id = primary_window(&core);

    // 1. Inspect declarative SettingsSectionSpec across all 6 Chan sections without GUI
    let summaries = core.router().settings_summaries(core.settings(), true);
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
        let spec = core
            .router()
            .plugin_settings_section_spec(
                &format!("{CHAN_PLUGIN_ID}:{sec}"),
                core.settings(),
                true,
            )
            .expect("section spec");
        assert!(
            !spec.is_empty(),
            "Chan settings section '{sec}' must expose non-empty declarative cards"
        );
    }

    // Dispatch a declarative settings update (IncreaseAutoUpdateInterval) via ShellCore and verify config.json persists automatically
    let config_file = core
        .router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|c| c.plugin_ctx.as_ref().map(|p| p.config_file.clone()))
        .expect("plugin config file");
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::Settings(
        SettingsMessage::StepNumeric {
            field: SettingsNumericField::AutoUpdateIntervalSecs,
            steps: 1,
        },
    ))));
    core.settle().await;
    assert!(config_file.exists());

    // 2. Open a thread and trigger ScreenshotThread -> PluginScreenshotRequest -> mock rasterizer -> archive PNG + ClipboardPayload::RgbaImage
    let (nav, _) = parse_url_in_core(&mut core, "https://boards.4chan.org/g/thread/110203754", false)
        .expect("thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };
    let tid = add_tab_and_get_id(&mut core, win_id, None, "/g/ - #110203754", route, false, true);
    core.settle().await;

    let repo = chan_repo(&core);
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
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
    ))));
    core.settle().await;

    // Turn 1: ScreenshotThread immediately sets screenshot_status "⏳ Capturing screenshot..." and emits PluginScreenshotRequest
    core.set_settle_capture(false);
    let turn1_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::ScreenshotThread),
    )));
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.screenshot_status()),
        Some("⏳ Capturing screenshot...")
    );
    assert_eq!(turn1_fx.screenshot_requests.len(), 1);
    let (_, req) = turn1_fx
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
    let turn3_fx = core.dispatch(ShellAction::PluginMessage(complete_msg));
    assert!(
        turn3_fx
            .clipboard_writes
            .iter()
            .any(|p| matches!(p, ClipboardPayload::RgbaImage { width: 4, height: 4, .. }))
    );
    let status = core
        .router()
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
    let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let (sandbox, core) = ShellCore::sandboxed("chan_core_headless_cli", router);

    // Seed an archived thread on disk so rescan & rebuild-db index 1 thread cleanly
    let storage_dir = core
        .router()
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

    let profile = core.settings().profile();
    assert_eq!(
        bough_plugin_chan::execute_plugin_cli(profile, "rescan", &[]),
        Ok(())
    );
    assert_eq!(
        bough_plugin_chan::execute_plugin_cli(profile, "rebuild-db", &[]),
        Ok(())
    );

    // Verify sandbox root was used rather than live OS directories
    assert!(sandbox.path().join("data").exists() || profile.is_sandboxed);

    #[cfg(not(any(feature = "iced", feature = "egui")))]
    {
        assert!(
            bough_plugin_chan::NO_UI_RENDERER_SCREENSHOT_ERROR
                .contains("enable Cargo feature `iced`")
        );
        let res = bough_plugin_chan::execute_plugin_cli(
            profile,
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
    use std::collections::{HashMap, HashSet};

    use bough_core::{ContainerViewMode, FeedItem};
    use bough_plugin_chan::core::QuickReplyMessage;
    use bough_plugin_chan::model::command::AppCommand;
    use bough_plugin_chan::model::settings::TestSandbox;
    use bough_plugin_notes::{NOTES_PLUGIN_ID, NoteTabState, NotesCore, NotesMessage, NotesRoute};
    use bough_runtime::{PluginCore, PluginRouteMeta, PluginSnapshot, PluginTopology, RenderedScreenshot};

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

    /// Toolkit-free non-Iced frontend `PluginView` surface proving an alternative UI shell
    /// embeds `ShellCore` + disjoint `views` cleanly.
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
            route: &PluginRoute,
        ) -> MockViewNode;
        fn view_container(
            &self,
            router: &RuntimeRouter,
            workspace: &ShellWorkspace,
            media: &MediaStore,
            container_id: TabId,
            descendants: &[(TabId, &PluginRoute)],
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
            route: &PluginRoute,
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
            descendants: &[(TabId, &PluginRoute)],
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
        _sandbox: TestSandbox,
        core: ShellCore<RuntimeRouter>,
        views: HashMap<&'static str, Box<dyn ErasedNonIcedView>>,
    }

    impl MockNonIcedShell {
        async fn new() -> Self {
            let sandbox = TestSandbox::new("zero_gui_mock_view_shell");
            let profile = ShellProfile::sandboxed("bough-mock", "Bough Mock", false, &sandbox);
            let router = RuntimeRouter::new()
                .with_plugin(ChanCore::new_plugin())
                .with_plugin(NotesCore::new());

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

            let custom_container_plugins: HashSet<String> = views
                .iter()
                .filter_map(|(pid, v)| {
                    v.supports_custom_container_view(&router)
                        .then_some((*pid).to_string())
                })
                .collect();

            let (mut core, boot_fx) = ShellCore::boot(
                ShellBoot::new(profile, router)
                    .with_custom_container_plugins(custom_container_plugins),
            );
            core.set_settle_capture(true);
            for msg in boot_fx.plugin_tasks.collect_all().await {
                core.dispatch(ShellAction::PluginMessage(msg));
            }
            core.settle().await;

            Self {
                _sandbox: sandbox,
                core,
                views,
            }
        }

        fn render_active_tab(&self) -> MockViewNode {
            let frame = self.core.frame();
            let win = frame.windows.first().expect("window frame");
            match &win.active_surface {
                ActiveSurface::PluginTab { tab_id, route, .. } => self
                    .views
                    .get(route.plugin_id.as_str())
                    .expect("registered view")
                    .view_tab(
                        self.core.router(),
                        self.core.workspace(),
                        self.core.media_store(),
                        *tab_id,
                        route,
                    ),
                ActiveSurface::Container {
                    container_id,
                    resolved_mode,
                    custom_plugin_id,
                    descendants,
                    feed_items,
                    ..
                } => match resolved_mode {
                    ContainerViewMode::PluginMerged => {
                        if let Some(pid) = custom_plugin_id
                            && let Some(v) = self.views.get(pid)
                            && let Some(node) = v.view_container(
                                self.core.router(),
                                self.core.workspace(),
                                self.core.media_store(),
                                *container_id,
                                descendants,
                            )
                        {
                            return node;
                        }
                        MockViewNode::FolderOverview(descendants.len())
                    }
                    ContainerViewMode::UnifiedFeed => MockViewNode::UnifiedFeed(feed_items.clone()),
                    _ => MockViewNode::FolderOverview(descendants.len()),
                },
                _ => MockViewNode::FolderOverview(0),
            }
        }
    }

    let mut shell = MockNonIcedShell::new().await;
    let win_id = primary_window(&shell.core);

    // 1. Homogeneous ChanCore Container with a loaded Thread child:
    //    `MinimalMockChanView` only ports `ChanRoute::Thread` and omits `view_container`,
    //    so `Auto` mode falls back cleanly to `UnifiedFeed`!
    let cont_id = add_container_and_get_id(&mut shell.core, win_id, None, "Chan Folder", false);
    let (NavAction::FocusOrOpen {
        route: thread_route,
        ..
    }, _) = parse_url_in_core(
        &mut shell.core,
        "https://boards.4chan.org/g/thread/110203754",
        false,
    )
    .expect("thread url")
    else {
        panic!("expected FocusOrOpen");
    };
    let th_tid = add_tab_and_get_id(
        &mut shell.core,
        win_id,
        Some(cont_id),
        "/g/ - #110203754",
        thread_route,
        false,
        true,
    );
    shell.core.settle().await;

    let repo = chan_repo(&shell.core);
    shell
        .core
        .dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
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
        ))));
    shell.core.settle().await;

    assert_eq!(
        shell.render_active_tab(),
        MockViewNode::ThreadStream {
            board: "g".to_string(),
            thread_no: 110203754,
            post_nos: vec![110203754, 110203755],
        }
    );

    // 2. Default `view_panel` -> `None` and `render_screenshot` -> `Err` handled cleanly by `ChanCore`
    shell
        .core
        .dispatch(ShellAction::PluginMessage(chan_msg(Message::QuickReply(
            QuickReplyMessage::Open,
        ))));
    shell.core.settle().await;
    assert_eq!(
        shell
            .views
            .get(CHAN_PLUGIN_ID)
            .expect("chan view")
            .view_panel(
                shell.core.router(),
                shell.core.workspace(),
                shell.core.media_store(),
                bough_plugin_chan::QUICK_REPLY_PANEL_KEY,
                Some(th_tid),
            ),
        None
    );

    shell.core.set_settle_capture(false);
    let shot_turn1 = shell
        .core
        .dispatch(ShellAction::PluginMessage(chan_msg(Message::CommandTriggered(
            AppCommand::ScreenshotThread,
        ))));
    let (_, shot_req) = shot_turn1
        .screenshot_requests
        .into_iter()
        .next()
        .expect("screenshot request");
    let shot_res = shell
        .views
        .get_mut(CHAN_PLUGIN_ID)
        .expect("chan view")
        .render_screenshot(
            shell.core.router(),
            shell.core.workspace(),
            shell.core.media_store(),
            shot_req.tab_id,
            shot_req.payload.as_ref(),
        );
    assert!(shot_res.is_err());
    let _ = shell
        .core
        .dispatch(ShellAction::PluginMessage((shot_req.on_complete)(shot_res)));
    shell.core.set_settle_capture(true);
    let shot_status = shell
        .core
        .router()
        .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(th_tid))
        .and_then(|s| s.screenshot_status().map(str::to_string))
        .unwrap_or_default();
    assert!(
        shot_status.contains("Screenshot rasterizer not implemented"),
        "ChanCore must record clean screenshot error from default render_screenshot fallback, got: {shot_status}"
    );

    // 3. Activate homogeneous ChanCore container -> renders UnifiedFeed with 2 FeedItems
    shell.core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: cont_id,
    });
    shell.core.settle().await;
    match shell.render_active_tab() {
        MockViewNode::UnifiedFeed(items) => {
            assert_eq!(items.len(), 2);
            assert_eq!(items[0].plugin_id, CHAN_PLUGIN_ID);
        }
        other => {
            panic!("Expected UnifiedFeed fallback for homogeneous Chan container, got {other:?}")
        }
    }

    // 4. Add NotesCore tab under the same container -> renders NotesCore + interleaves FeedItems
    let (NavAction::FocusOrOpen {
        route: note_route, ..
    }, _) = parse_url_in_core(&mut shell.core, "note:welcome", false).expect("notes url")
    else {
        panic!("expected FocusOrOpen for note:welcome");
    };
    let note_tid = add_tab_and_get_id(
        &mut shell.core,
        win_id,
        Some(cont_id),
        "Welcome",
        note_route,
        false,
        true,
    );
    shell.core.settle().await;

    shell.core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        NOTES_PLUGIN_ID,
        NotesMessage::DraftChanged(note_tid, "Headless note paragraph".to_string()),
    )));
    shell.core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        NOTES_PLUGIN_ID,
        NotesMessage::AppendParagraph(note_tid),
    )));
    shell.core.settle().await;
    match shell.render_active_tab() {
        MockViewNode::NoteStream { slug, paragraphs } => {
            assert_eq!(slug, "welcome");
            assert!(paragraphs.iter().any(|p| p == "Headless note paragraph"));
        }
        other => panic!("Expected NoteStream, got {other:?}"),
    }

    shell.core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: cont_id,
    });
    shell.core.settle().await;
    match shell.render_active_tab() {
        MockViewNode::UnifiedFeed(items) => {
            assert!(items.iter().any(|i| i.plugin_id == CHAN_PLUGIN_ID));
            assert!(items.iter().any(|i| i.plugin_id == NOTES_PLUGIN_ID));
        }
        other => panic!("Expected mixed Chan+Notes UnifiedFeed, got {other:?}"),
    }

    // 5. Unported Board, Catalog, and Archive routes render mock_unimplemented_route_placeholder
    for url in ["https://boards.4chan.org/g/", "/g/catalog", "chan://g/archive"] {
        let (nav, _) = parse_url_in_core(&mut shell.core, url, false)
            .unwrap_or_else(|| panic!("claim {url}"));
        let route = match nav {
            NavAction::OpenNew { route, .. } | NavAction::FocusOrOpen { route, .. } => route,
            other => panic!("unexpected nav: {other:?}"),
        };
        let _ = add_tab_and_get_id(&mut shell.core, win_id, None, url, route, false, true);
        shell.core.settle().await;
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

    let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let (sandbox, mut core) = ShellCore::sandboxed("chan_out_of_order_screenshots", router);
    core.settle().await;
    let win_id = primary_window(&core);

    let shots_dir = sandbox.path().join("out_of_order_shots");
    std::fs::create_dir_all(&shots_dir).expect("create shots_dir");

    for msg in [
        SettingsMessage::ScreenshotsInputChanged(shots_dir.to_string_lossy().to_string()),
        SettingsMessage::SaveScreenshotsDirectory,
    ] {
        core.dispatch(ShellAction::PluginMessage(chan_msg(Message::Settings(msg))));
    }
    core.settle().await;

    let (nav, _) = parse_url_in_core(&mut core, "https://boards.4chan.org/g/thread/777000", false)
        .expect("thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };
    let tid = add_tab_and_get_id(&mut core, win_id, None, "/g/ - #777000", route, false, true);
    core.settle().await;

    let repo = chan_repo(&core);
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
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
    ))));
    core.settle().await;

    core.set_settle_capture(false);

    // 1. Trigger seq 1 (slower full-thread ScreenshotThread -> `-all.png`)
    let req1_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::ScreenshotThread),
    )));
    let (_, req1) = req1_fx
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
    let req2_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::ScreenshotSelectedPosts),
    )));
    let (_, req2) = req2_fx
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
    let complete2_fx = core.dispatch(ShellAction::PluginMessage(msg2));
    assert!(
        complete2_fx
            .clipboard_writes
            .iter()
            .any(|p| matches!(p, ClipboardPayload::RgbaImage { width: 8, height: 6, .. }))
    );

    // 4. Older seq 1 finishes SECOND (12x24 red)
    let msg1 = (req1.on_complete)(Ok(encode_solid(12, 24, [220, 20, 30, 255])));
    let complete1_fx = core.dispatch(ShellAction::PluginMessage(msg1));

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
        complete1_fx.clipboard_writes.is_empty(),
        "Older screenshot seq 1 completing second must NOT emit clipboard_write"
    );
    assert!(matches!(
        &core
            .router()
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload,
        Some(ClipboardPayload::RgbaImage { width: 8, height: 6, .. })
    ));
    assert_eq!(
        core.router()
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

    let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let (sandbox, mut core) =
        ShellCore::sandboxed("chan_private_epoch_screenshot_cancel", router);
    core.settle().await;
    let win_id = primary_window(&core);

    let shots_dir = sandbox.path().join("priv_cancel_shots");
    std::fs::create_dir_all(&shots_dir).expect("create shots_dir");

    for msg in [
        SettingsMessage::ScreenshotsInputChanged(shots_dir.to_string_lossy().to_string()),
        SettingsMessage::SaveScreenshotsDirectory,
    ] {
        core.dispatch(ShellAction::PluginMessage(chan_msg(Message::Settings(msg))));
    }
    core.settle().await;

    let (nav, _) = parse_url_in_core(&mut core, "https://boards.4chan.org/g/thread/888111", true)
        .expect("private thread url");
    let route = match nav {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected: {other:?}"),
    };
    let priv_tid = add_tab_and_get_id(
        &mut core,
        win_id,
        None,
        "Private /g/ - #888111",
        route,
        true,
        true,
    );
    core.settle().await;

    let repo = chan_repo(&core);
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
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
    ))));
    core.settle().await;

    // Trigger screenshot in PrivateTab
    core.set_settle_capture(false);
    let shot_fx = core.dispatch(ShellAction::PluginMessage(chan_msg(
        Message::CommandTriggered(AppCommand::ScreenshotSelectedPosts),
    )));
    let (_, req) = shot_fx
        .screenshot_requests
        .into_iter()
        .next()
        .expect("private screenshot request");

    // Close the sole PrivateTab via ShellCore BEFORE the background screenshot worker completes!
    core.set_settle_capture(true);
    core.dispatch(ShellAction::CloseTab(priv_tid));
    core.settle().await;
    assert!(!core.workspace().has_any_private_context());

    // Now the in-flight background worker finishes and delivers completion
    core.set_settle_capture(false);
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
    let complete_fx = core.dispatch(ShellAction::PluginMessage(msg));

    let saved_files: Vec<_> = std::fs::read_dir(&shots_dir)
        .expect("read shots_dir")
        .flatten()
        .collect();
    assert!(
        saved_files.is_empty(),
        "Cancelled PrivateTab screenshot must write zero files to disk"
    );
    assert!(
        complete_fx.clipboard_writes.is_empty(),
        "PrivateTab screenshot completing after AllPrivateClosed must NOT emit clipboard_write"
    );
    assert!(
        core.router()
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload
            .is_none(),
        "PrivateTab screenshot completing after AllPrivateClosed must NOT populate last_clipboard_payload"
    );
}

#[tokio::test]
async fn test_open_private_tab_screenshot_seq_blocks_older_public_screenshot_from_clobbering_clipboard_on_ok_and_err() {
    use bough_plugin_chan::model::command::AppCommand;
    use bough_plugin_chan::model::settings::SettingsMessage;
    use bough_runtime::{ClipboardPayload, RenderedScreenshot};
    use std::sync::Arc;

    let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let (sandbox, mut core) =
        ShellCore::sandboxed("chan_private_vs_public_clipboard_seq_guard", router);
    core.settle().await;
    let win_id = primary_window(&core);

    let shots_dir = sandbox.path().join("priv_pub_seq_shots");
    std::fs::create_dir_all(&shots_dir).expect("create shots_dir");

    for msg in [
        SettingsMessage::ScreenshotsInputChanged(shots_dir.to_string_lossy().to_string()),
        SettingsMessage::SaveScreenshotsDirectory,
    ] {
        core.dispatch(ShellAction::PluginMessage(chan_msg(Message::Settings(msg))));
    }
    core.settle().await;

    // Open public thread tab `pub_tid`
    let (pub_nav, _) =
        parse_url_in_core(&mut core, "https://boards.4chan.org/g/thread/910000", false)
            .expect("public url");
    let (NavAction::FocusOrOpen {
        route: pub_route, ..
    }
    | NavAction::OpenNew {
        route: pub_route, ..
    }) = pub_nav
    else {
        panic!("unexpected nav");
    };
    let pub_tid =
        add_tab_and_get_id(&mut core, win_id, None, "/g/ - #910000", pub_route, false, true);
    core.settle().await;

    let repo = chan_repo(&core);
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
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
    ))));
    core.settle().await;

    // Open private thread tab `priv_tid`
    let (priv_nav, _) =
        parse_url_in_core(&mut core, "https://boards.4chan.org/g/thread/920000", true)
            .expect("private url");
    let (NavAction::FocusOrOpen {
        route: priv_route, ..
    }
    | NavAction::OpenNew {
        route: priv_route, ..
    }) = priv_nav
    else {
        panic!("unexpected nav");
    };
    let priv_tid = add_tab_and_get_id(
        &mut core,
        win_id,
        None,
        "Private /g/ - #920000",
        priv_route,
        true,
        false,
    );
    core.settle().await;

    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::prepared_thread(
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
    ))));
    core.settle().await;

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

    core.set_settle_capture(false);

    // Case 1 (Success on open PrivateTab seq = 2 vs slower public seq = 1):
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: pub_tid,
    });
    let (_, req1) = core
        .dispatch(ShellAction::PluginMessage(chan_msg(Message::CommandTriggered(
            AppCommand::ScreenshotThread,
        ))))
        .screenshot_requests
        .into_iter()
        .next()
        .expect("public seq 1");

    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: priv_tid,
    });
    let (_, req2) = core
        .dispatch(ShellAction::PluginMessage(chan_msg(Message::CommandTriggered(
            AppCommand::ScreenshotSelectedPosts,
        ))))
        .screenshot_requests
        .into_iter()
        .next()
        .expect("private seq 2");

    // Private seq = 2 completes FIRST with 6x6 cyan
    let msg2 = (req2.on_complete)(Ok(encode_solid(6, 6, [20, 220, 220, 255])));
    let fx2 = core.dispatch(ShellAction::PluginMessage(msg2));
    assert!(
        fx2.clipboard_writes
            .iter()
            .any(|p| matches!(p, ClipboardPayload::RgbaImage { width: 6, height: 6, .. }))
    );

    // Older public seq = 1 completes SECOND with 16x16 red: MUST NOT overwrite seq = 2's clipboard!
    let msg1 = (req1.on_complete)(Ok(encode_solid(16, 16, [220, 20, 20, 255])));
    let fx1 = core.dispatch(ShellAction::PluginMessage(msg1));
    assert!(
        fx1.clipboard_writes.is_empty(),
        "Older public screenshot seq 1 completing after newer open PrivateTab seq 2 (Ok) must NOT overwrite clipboard"
    );
    assert!(matches!(
        &core
            .router()
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload,
        Some(ClipboardPayload::RgbaImage { width: 6, height: 6, .. })
    ));

    // Case 2 (Error on open PrivateTab seq = 4 vs slower public seq = 3):
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: pub_tid,
    });
    let (_, req3) = core
        .dispatch(ShellAction::PluginMessage(chan_msg(Message::CommandTriggered(
            AppCommand::ScreenshotThread,
        ))))
        .screenshot_requests
        .into_iter()
        .next()
        .expect("public seq 3");

    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: priv_tid,
    });
    let (_, req4) = core
        .dispatch(ShellAction::PluginMessage(chan_msg(Message::CommandTriggered(
            AppCommand::ScreenshotSelectedPosts,
        ))))
        .screenshot_requests
        .into_iter()
        .next()
        .expect("private seq 4");

    // Private seq = 4 fails FIRST with Err(...)
    let msg4 = (req4.on_complete)(Err("Simulated offscreen adapter failure".to_string()));
    let _ = core.dispatch(ShellAction::PluginMessage(msg4));

    // Older public seq = 3 completes SECOND with 20x20 yellow: MUST NOT overwrite clipboard either!
    let msg3 = (req3.on_complete)(Ok(encode_solid(20, 20, [240, 220, 10, 255])));
    let fx3 = core.dispatch(ShellAction::PluginMessage(msg3));
    assert!(
        fx3.clipboard_writes.is_empty(),
        "Older public screenshot seq 3 completing after newer open PrivateTab seq 4 (Err) must NOT overwrite clipboard"
    );
    assert!(matches!(
        &core
            .router()
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload,
        Some(ClipboardPayload::RgbaImage { width: 6, height: 6, .. })
    ));
}

#[tokio::test]
async fn test_headless_chan_core_off_thread_you_toggle_post_submitted_and_delete_archived_thread() {
    use bough_plugin_chan::core::{ArchiveMessage, QuickReplyMessage};

    let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let (_sandbox, mut core) =
        ShellCore::sandboxed("chan_off_thread_you_and_archive_delete", router);
    core.settle().await;
    let win_id = primary_window(&core);

    let storage_dir = core
        .router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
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
                sub: Some("Async Persistence Thread".to_string()),
                com: Some("OP body".to_string()),
                ..Default::default()
            },
            Post {
                no: 110203755,
                resto: 110203754,
                time: 1_700_000_020,
                name: "Anonymous".to_string(),
                com: Some("Reply body".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    store
        .save_thread("g", 110203754, &seeded_thread)
        .expect("save thread");
    let _ = store.rescan_and_list_indexed_threads(None, false);
    let thread_dir = store.thread_dir("g", 1_700_000_000, 110203754);
    assert!(thread_dir.exists());

    // Open thread tab
    let (nav, _) = parse_url_in_core(&mut core, "https://boards.4chan.org/g/thread/110203754", false)
        .expect("thread url");
    let (NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. }) = nav else {
        panic!("unexpected nav");
    };
    let thread_tid =
        add_tab_and_get_id(&mut core, win_id, None, "/g/ - #110203754", route, false, true);
    core.settle().await;

    // 1. ToggleYouPost updates TabSession & PublicRepoCaches synchronously in RAM, then persists to SQLite off-thread
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::QuickReply(
        QuickReplyMessage::ToggleYouPost {
            post_no: 110203755,
            board_code: "g".to_string(),
            thread_no: 110203754,
        },
    ))));
    assert!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(thread_tid))
            .is_some_and(|s| s.is_you_post(110203755)),
        "ToggleYouPost must mark (You) synchronously in TabSession before settle()"
    );
    core.settle().await;
    assert!(
        store
            .get_user_posts_for_thread("g", 110203754)
            .contains_key(&110203755),
        "ToggleYouPost must persist (You) marker to SQLite off-thread"
    );

    // Toggle again removes from RAM immediately and from SQLite after settle()
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::QuickReply(
        QuickReplyMessage::ToggleYouPost {
            post_no: 110203755,
            board_code: "g".to_string(),
            thread_no: 110203754,
        },
    ))));
    assert!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(thread_tid))
            .is_some_and(|s| !s.is_you_post(110203755)),
        "ToggleYouPost off must remove (You) synchronously in TabSession before settle()"
    );
    core.settle().await;
    assert!(
        !store
            .get_user_posts_for_thread("g", 110203754)
            .contains_key(&110203755),
        "ToggleYouPost off must delete (You) marker from SQLite off-thread"
    );

    // 2. PostSubmitted records (You) synchronously in RAM and persists to SQLite off-thread
    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::QuickReply(
        QuickReplyMessage::PostSubmitted {
            tab_id: thread_tid,
            is_new_thread: false,
            password: "mypw".to_string(),
            subject: String::new(),
            comment: "Hello async".to_string(),
            result: Ok(PostSubmissionOutcome {
                board: "g".to_string(),
                thread_no: 110203754,
                post_no: 110203799,
                set_cookies: Vec::new(),
            }),
        },
    ))));
    assert!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(thread_tid))
            .is_some_and(|s| s.is_you_post(110203799)),
        "PostSubmitted must record (You) synchronously in TabSession before settle()"
    );
    core.settle().await;
    assert_eq!(
        store
            .get_user_posts_for_thread("g", 110203754)
            .get(&110203799)
            .map(String::as_str),
        Some("mypw"),
        "PostSubmitted must persist (You) password to SQLite off-thread"
    );

    // 3. Open Archive tab and verify DeleteThread removes optimistically in RAM and deletes SQLite + disk directory off-thread
    let (arch_nav, _) = parse_url_in_core(&mut core, "chan://g/archive", false)
        .expect("archive url");
    let (NavAction::OpenNew {
        route: arch_route, ..
    }
    | NavAction::FocusOrOpen {
        route: arch_route, ..
    }) = arch_nav
    else {
        panic!("unexpected archive nav");
    };
    let arch_tid =
        add_tab_and_get_id(&mut core, win_id, None, "/g/ - Archive", arch_route, false, true);
    core.settle().await;
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(arch_tid))
            .and_then(|s| s.archive_threads())
            .map(|v| v.len()),
        Some(1)
    );

    core.dispatch(ShellAction::PluginMessage(chan_msg(Message::Archive(
        ArchiveMessage::DeleteThread {
            board_code: "g".to_string(),
            thread_no: 110203754,
        },
    ))));
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(arch_tid))
            .and_then(|s| s.archive_threads())
            .map(|v| v.len()),
        Some(0),
        "ArchiveMessage::DeleteThread must remove record optimistically in RAM before settle()"
    );
    core.settle().await;
    assert!(
        !thread_dir.exists(),
        "ArchiveMessage::DeleteThread must remove local thread directory off-thread"
    );
    let (remaining, _) = store
        .list_indexed_threads(Some("g"), None, None)
        .expect("list indexed");
    assert!(
        remaining.is_empty(),
        "ArchiveMessage::DeleteThread must delete SQLite index record off-thread"
    );
}

#[tokio::test]
async fn test_seam_2_reconcile_settings_across_ui_profile_rebind_and_settings_bundle() {
    use bough_core::{SettingsBundle, TestSandbox};
    use bough_plugin_chan::core::{SettingsMessage, SettingsNumericField};
    use bough_plugin_chan::model::api::{ChanDialect, SiteId};
    use bough_runtime::{SettingsEvent, ShellSettingsMessage};

    let sandbox = TestSandbox::new("seam2_reconcile_ui_profile_bundle");
    let boot_chan = |root: &std::path::Path| {
        let profile = ShellProfile::sandboxed("rschan", "rschan", true, root);
        let router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
        let (mut core, _fx) = ShellCore::boot(ShellBoot::new(profile, router));
        core.set_settle_capture(true);
        core
    };

    let mut core = boot_chan(&sandbox.join("profile_a"));
    core.settle().await;

    // 1. Live UI edits: add custom LynxChan site, switch default_site to 8chan.moe, update rate limits & filters
    for msg in [
        SettingsMessage::NewSiteIdChanged("lain-lynx".to_string()),
        SettingsMessage::NewSiteNameChanged("Lain Lynx".to_string()),
        SettingsMessage::NewSiteDialectSelected(ChanDialect::LynxChan),
        SettingsMessage::NewSiteApiBaseChanged("https://lain.example.org/".to_string()),
        SettingsMessage::AddCustomSite,
        SettingsMessage::SetDefaultSite(SiteId::eight_chan_moe()),
        SettingsMessage::NumericInputChanged {
            field: SettingsNumericField::ChanApiMinIntervalMs,
            value: "620".to_string(),
        },
        SettingsMessage::UpdatePostFilter {
            category: "comment".to_string(),
            filter_text: "/spam-bot/i;".to_string(),
        },
    ] {
        core.dispatch(ShellAction::PluginMessage(chan_msg(Message::Settings(msg))));
    }
    core.settle().await;

    {
        let chan = core.router().plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan");
        assert_eq!(
            chan.settings.site_registry.default_site,
            SiteId::eight_chan_moe()
        );
        assert_eq!(chan.repo.site().id, SiteId::eight_chan_moe());
        assert_eq!(chan.repo.site().dialect, ChanDialect::LynxChan);
        assert_eq!(chan.repo.rate_limit_config().chan_api_min_interval_ms, 620);
        assert_eq!(chan.compiled_filters.len(), 1);
        let domains: Vec<String> = chan
            .cookie_store
            .shared()
            .domain_specs()
            .into_iter()
            .map(|s| s.primary_domain)
            .collect();
        assert_eq!(domains[0], "8chan.moe");
        assert!(domains.contains(&"4chan.org".to_string()));
        assert!(domains.contains(&"lain.example.org".to_string()));
    }

    // 2. Profile data-dir rebind (`ProfilePathsChanged`): default-bound storage directory rebinds & reconciles ArchiveStore
    let new_data_root = sandbox.join("rebound_data");
    core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::ProfileDataDirChanged(new_data_root.to_string_lossy().to_string()),
        false,
    )));
    core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SaveProfileDataDir,
        false,
    )));
    core.settle().await;

    {
        let chan = core.router().plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan");
        assert!(
            chan.settings.storage_directory.starts_with(&new_data_root),
            "default-bound storage_directory must rebind under new profile data_dir: {:?}",
            chan.settings.storage_directory
        );
        assert_eq!(
            chan.repo.maintenance().storage_dir(),
            chan.settings.storage_directory,
            "reconcile_settings_change must rebind ArchiveStore on profile path change"
        );
    }

    // 3. SettingsBundle export & import into a fresh ShellCore instance reconciles SiteRegistry, repo, filters & cookies!
    let bundle_path = sandbox.join("exported_bundle.json");
    core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::BackupPathChanged(bundle_path.to_string_lossy().to_string()),
        false,
    )));
    core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::ExportAllSettings,
        false,
    )));
    core.settle().await;

    let raw_bundle = std::fs::read_to_string(&bundle_path).expect("bundle written");
    let parsed_bundle = SettingsBundle::from_json_str(&raw_bundle).expect("valid bundle");
    assert_eq!(
        parsed_bundle.plugins[CHAN_PLUGIN_ID]["site_registry"]["default_site"].as_str(),
        Some("8chan.moe")
    );

    let mut target_core = boot_chan(&sandbox.join("profile_b"));
    target_core.settle().await;
    target_core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::BackupPathChanged(bundle_path.to_string_lossy().to_string()),
        false,
    )));
    target_core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::ImportAllSettings,
        false,
    )));
    target_core.settle().await;

    let target_chan = target_core
        .router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("target chan");
    assert_eq!(
        target_chan.settings.site_registry.default_site,
        SiteId::eight_chan_moe()
    );
    assert_eq!(target_chan.repo.site().id, SiteId::eight_chan_moe());
    assert!(target_chan.settings.site_registry.get("lain-lynx").is_some());
    assert_eq!(
        target_chan.repo.rate_limit_config().chan_api_min_interval_ms,
        620
    );
    assert_eq!(target_chan.compiled_filters.len(), 1);
}
