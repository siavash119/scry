#![cfg(all(
    feature = "chan",
    feature = "notes",
    feature = "x",
    feature = "reddit",
    feature = "rss"
))]

use std::collections::{HashMap, HashSet};

use scry_core::{
    CompiledKeybinds, ContainerViewMode, DomainKeyCode, DomainNamedKey, KeyPressInput,
    KeybindScope, KeybindSequence, MediaExpansionMode, NavAction, PluginKeybindSpec,
    STREAM_ACTION_BOTTOM, STREAM_ACTION_NEXT, STREAM_ACTION_OPEN_COMPOSER,
    STREAM_ACTION_SUBMIT_COMPOSER, STREAM_ACTION_TOGGLE_INLINE_EXPAND,
    STREAM_ACTION_TOGGLE_POST_NESTING, STREAM_ACTION_TOP, ShellCommand, ShellTabKind, TabId,
    TabModifyOp, deduplicate_keybind_sequences, default_shell_keybinds,
    default_stream_keybind_specs,
};
use scry_plugin_chan::model::api::Thread;
use scry_plugin_chan::model::api::post::Post;
use scry_plugin_chan::model::session::ThreadViewMode;
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanCore, Message as ChanMessage};
use scry_plugin_notes::{NOTES_PLUGIN_ID, NotesPlugin, QUICK_NOTE_PANEL_KEY};
use scry_plugin_reddit::{
    REDDIT_PLUGIN_ID, RedditComment, RedditCommentNode, RedditCommentSort, RedditCommentTree,
    RedditMediaKind, RedditMessage, RedditPlugin, RedditRoute, RedditSubmission,
    RedditThreadViewMode,
};
use scry_plugin_rss::{
    RSS_PLUGIN_ID, RssEntry, RssFeed, RssMessage, RssPlugin, RssRoute, compute_entry_key,
};
use scry_plugin_x::client::XEndpoints;
use scry_plugin_x::client::conversation::ConversationFetchOutcome;
use scry_plugin_x::{
    ConversationDisplayMode, ConversationThreadData, X_COMPOSER_PANEL_KEY, X_PLUGIN_ID, XAuthor,
    XMediaAttachment, XMediaKind, XMessage, XPlugin, XPost, XSubKey,
};
use scry_runtime::{
    KeybindDraftKey, LogicalPanelId, PluginCore, PluginRoute, RouterMessage, RuntimeRouter,
    RuntimeWindowId, ScrollOp, SettingsControlSpec, SettingsController, SettingsEvent, ShellAction,
    ShellCore, ShellSettingsMessage,
};

fn build_all_plugins_router() -> RuntimeRouter {
    let x_plugin =
        XPlugin::new().with_endpoints(XEndpoints::with_loopback_base("http://127.0.0.1:9"));
    RuntimeRouter::new()
        .with_plugin(ChanCore::new_plugin())
        .with_plugin(x_plugin)
        .with_plugin(RedditPlugin::new())
        .with_plugin(RssPlugin::new())
        .with_plugin(NotesPlugin::new())
}

fn parse_plugin_route(core: &mut ShellCore, url: &str) -> PluginRoute {
    let settings = core.settings().shell_settings().clone();
    let (nav, _task) = core
        .router_mut()
        .parse_url(url, None, false, &settings, false)
        .unwrap_or_else(|| panic!("expected URL '{url}' to be claimed by a registered plugin"));
    match nav {
        NavAction::OpenNew { route, .. }
        | NavAction::OpenBackground { route, .. }
        | NavAction::FocusOrOpen { route, .. }
        | NavAction::ReplaceActive { route, .. } => route,
    }
}

fn add_plugin_tab(
    core: &mut ShellCore,
    wid: RuntimeWindowId,
    parent_id: Option<TabId>,
    title: &str,
    route: PluginRoute,
    select: bool,
) -> TabId {
    let before: HashSet<TabId> = core
        .workspace()
        .window(wid)
        .expect("window")
        .tab_tree()
        .nodes
        .keys()
        .copied()
        .collect();
    let _ = core.dispatch(ShellAction::ModifyTab {
        window_id: wid,
        op: TabModifyOp::AddTab {
            parent_id,
            title: title.to_string(),
            kind: ShellTabKind::View(route),
            force_private: false,
            select,
        },
    });
    core.workspace()
        .window(wid)
        .expect("window")
        .tab_tree()
        .nodes
        .keys()
        .copied()
        .find(|id| !before.contains(id))
        .expect("newly added tab id")
}

fn make_x_post(
    status_id: u64,
    handle: &str,
    body: &str,
    created_at_unix: i64,
    reply_to: Option<u64>,
    media_count: usize,
) -> XPost {
    let media = (0..media_count)
        .map(|idx| XMediaAttachment {
            media_id: format!("m_{status_id}_{idx}"),
            kind: XMediaKind::Image,
            thumb_url: format!("http://127.0.0.1:9/media/m_{status_id}_{idx}_thumb.png"),
            full_urls: vec![format!(
                "http://127.0.0.1:9/media/m_{status_id}_{idx}_orig.png"
            )],
            video_mp4_url: None,
            alt_text: None,
            width: Some(800),
            height: Some(600),
            thumb_key: None,
            full_key: None,
        })
        .collect();
    XPost {
        status_id,
        author: XAuthor {
            rest_id: format!("u_{status_id}"),
            name: format!("User {handle}"),
            handle: handle.to_string(),
            avatar_url: None,
            bio: String::new(),
            verified: false,
            protected: false,
        },
        text: body.to_string(),
        is_note_tweet: false,
        created_at_unix,
        created_at_display: format!("t={created_at_unix}"),
        in_reply_to_status_id: reply_to,
        in_reply_to_handle: reply_to.map(|_| "alice".to_string()),
        in_reply_to_user_id: None,
        reposted_by: None,
        media,
        quoted_post: None,
        poll: None,
        community_note: None,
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

fn assert_no_internal_sequence_conflicts(
    scope_label: &str,
    items: &[(String, Vec<String>)],
) -> Vec<(String, KeybindSequence)> {
    let mut parsed_all: Vec<(String, KeybindSequence)> = Vec::new();
    for (action_id, raw_seqs) in items {
        assert_eq!(
            *raw_seqs,
            deduplicate_keybind_sequences(raw_seqs),
            "{scope_label} action '{action_id}' must store canonical deduplicated sequences"
        );
        for raw in raw_seqs {
            let seq = KeybindSequence::parse(raw).unwrap_or_else(|| {
                panic!("{scope_label} action '{action_id}' has invalid default sequence '{raw}'")
            });
            for (prev_action, prev_seq) in &parsed_all {
                assert!(
                    !seq.conflicts_with(prev_seq),
                    "Intra-scope factory default collision in {scope_label}: '{action_id}' ('{raw}') conflicts with '{prev_action}' ('{}')",
                    prev_seq.format_display()
                );
            }
            parsed_all.push((action_id.clone(), seq));
        }
    }
    parsed_all
}

fn assert_no_cross_scope_conflicts(
    left_label: &str,
    left: &[(String, KeybindSequence)],
    right_label: &str,
    right: &[(String, KeybindSequence)],
) {
    for (l_act, l_seq) in left {
        for (r_act, r_seq) in right {
            assert!(
                !l_seq.conflicts_with(r_seq),
                "Cross-scope factory default collision between {left_label} '{l_act}' ('{}') and {right_label} '{r_act}' ('{}')",
                l_seq.format_display(),
                r_seq.format_display()
            );
        }
    }
}

#[test]
fn test_zero_factory_default_collisions_across_browser_shell_shared_stream_and_all_plugins() {
    // 1. Browser Shell (`ShellCommand` - 56 actions): zero internal sequence/prefix conflicts
    assert_eq!(ShellCommand::ALL.len(), 56);
    let shell_defaults = default_shell_keybinds();
    let shell_items: Vec<(String, Vec<String>)> = ShellCommand::ALL
        .iter()
        .map(|cmd| {
            let name = cmd.action_name().to_string();
            let seqs = shell_defaults.get(&name).cloned().unwrap_or_default();
            (name, seqs)
        })
        .collect();
    let shell_seqs = assert_no_internal_sequence_conflicts("Browser Shell", &shell_items);
    let shell_compiled = CompiledKeybinds::<ShellCommand>::default();

    // 2. SharedKeybind (`default_stream_keybind_specs()` - 61 actions: 58 Tab + 3 AnyOpenPanel)
    let shared_specs = default_stream_keybind_specs();
    assert_eq!(
        shared_specs.len(),
        61,
        "SharedKeybind registry must contain all 61 universal stream, composer, archiving, saved-media & lightbox actions"
    );

    let shared_tab_items: Vec<(String, Vec<String>)> = shared_specs
        .iter()
        .filter(|s| matches!(s.scope, KeybindScope::Tab))
        .map(|s| (s.action_id.clone(), s.default_sequences.clone()))
        .collect();
    let shared_any_panel_items: Vec<(String, Vec<String>)> = shared_specs
        .iter()
        .filter(|s| matches!(s.scope, KeybindScope::AnyOpenPanel))
        .map(|s| (s.action_id.clone(), s.default_sequences.clone()))
        .collect();
    assert_eq!(shared_tab_items.len(), 58);
    assert_eq!(shared_any_panel_items.len(), 3);

    let shared_tab_seqs =
        assert_no_internal_sequence_conflicts("SharedKeybind(Tab)", &shared_tab_items);
    let shared_any_panel_seqs = assert_no_internal_sequence_conflicts(
        "SharedKeybind(AnyOpenPanel)",
        &shared_any_panel_items,
    );

    // Zero conflict between SharedKeybind Tab and SharedKeybind AnyOpenPanel, and zero conflict with ShellCommand!
    assert_no_cross_scope_conflicts(
        "SharedKeybind(Tab)",
        &shared_tab_seqs,
        "SharedKeybind(AnyOpenPanel)",
        &shared_any_panel_seqs,
    );
    assert_no_cross_scope_conflicts("SharedKeybind(Tab)", &shared_tab_seqs, "Shell", &shell_seqs);
    assert_no_cross_scope_conflicts(
        "SharedKeybind(AnyOpenPanel)",
        &shared_any_panel_seqs,
        "Shell",
        &shell_seqs,
    );

    let shared_ids: HashSet<&str> = shared_specs.iter().map(|s| s.action_id.as_str()).collect();

    // 3. Every first-party plugin (`ChanCore`, `XPlugin`, `RedditPlugin`, `RssPlugin`, `NotesPlugin`):
    //    - opts into `supports_shared_stream_keybinds() == true`
    //    - duplicates 0 `SharedKeybind` action IDs
    //    - has 0 internal conflicts in `Tab` and in each `Panel(panel_key)`
    //    - has 0 conflicts between its `Panel(panel_key)` and its own `Tab` / `SharedKeybind(Tab)` / `SharedKeybind(AnyOpenPanel)`
    //    - has 0 conflicts with `ShellCommand`
    //    - has 0 `Tab`-scope conflicts with `SharedKeybind(Tab)`
    let chan = ChanCore::new_plugin();
    let x = XPlugin::new();
    let reddit = RedditPlugin::new();
    let rss = RssPlugin::new();
    let notes = NotesPlugin::new();
    assert!(PluginCore::supports_shared_stream_keybinds(&chan));
    assert!(PluginCore::supports_shared_stream_keybinds(&x));
    assert!(PluginCore::supports_shared_stream_keybinds(&reddit));
    assert!(PluginCore::supports_shared_stream_keybinds(&rss));
    assert!(PluginCore::supports_shared_stream_keybinds(&notes));

    let plugin_sets: [(&str, Vec<PluginKeybindSpec>); 5] = [
        (CHAN_PLUGIN_ID, PluginCore::keybind_specs(&chan)),
        (X_PLUGIN_ID, PluginCore::keybind_specs(&x)),
        (REDDIT_PLUGIN_ID, PluginCore::keybind_specs(&reddit)),
        (RSS_PLUGIN_ID, PluginCore::keybind_specs(&rss)),
        (NOTES_PLUGIN_ID, PluginCore::keybind_specs(&notes)),
    ];

    for (pid, specs) in &plugin_sets {
        let mut seen_ids = HashSet::new();
        for spec in specs {
            assert!(
                seen_ids.insert(spec.action_id.as_str()),
                "Plugin '{pid}' declares duplicate action_id '{}'",
                spec.action_id
            );
            assert!(
                !shared_ids.contains(spec.action_id.as_str()),
                "Plugin '{pid}' must not duplicate SharedKeybind action_id '{}'",
                spec.action_id
            );
            assert!(
                !matches!(spec.scope, KeybindScope::AnyOpenPanel),
                "Plugin '{pid}' action '{}' must use Tab or Panel(key), never AnyOpenPanel",
                spec.action_id
            );
        }

        let tab_items: Vec<(String, Vec<String>)> = specs
            .iter()
            .filter(|s| matches!(s.scope, KeybindScope::Tab))
            .map(|s| (s.action_id.clone(), s.default_sequences.clone()))
            .collect();
        let tab_seqs =
            assert_no_internal_sequence_conflicts(&format!("Plugin({pid}::Tab)"), &tab_items);
        assert_no_cross_scope_conflicts(
            &format!("Plugin({pid}::Tab)"),
            &tab_seqs,
            "Shell",
            &shell_seqs,
        );
        assert_no_cross_scope_conflicts(
            &format!("Plugin({pid}::Tab)"),
            &tab_seqs,
            "SharedKeybind(Tab)",
            &shared_tab_seqs,
        );
        assert_no_cross_scope_conflicts(
            &format!("Plugin({pid}::Tab)"),
            &tab_seqs,
            "SharedKeybind(AnyOpenPanel)",
            &shared_any_panel_seqs,
        );

        let mut by_panel: HashMap<String, Vec<(String, Vec<String>)>> = HashMap::new();
        for spec in specs {
            if let KeybindScope::Panel(ref pk) = spec.scope {
                by_panel
                    .entry(pk.clone())
                    .or_default()
                    .push((spec.action_id.clone(), spec.default_sequences.clone()));
            }
        }
        for (pk, panel_items) in &by_panel {
            let panel_seqs = assert_no_internal_sequence_conflicts(
                &format!("Plugin({pid}::Panel({pk}))"),
                panel_items,
            );
            assert_no_cross_scope_conflicts(
                &format!("Plugin({pid}::Panel({pk}))"),
                &panel_seqs,
                "Shell",
                &shell_seqs,
            );
            assert_no_cross_scope_conflicts(
                &format!("Plugin({pid}::Panel({pk}))"),
                &panel_seqs,
                "SharedKeybind(AnyOpenPanel)",
                &shared_any_panel_seqs,
            );
            assert_no_cross_scope_conflicts(
                &format!("Plugin({pid}::Panel({pk}))"),
                &panel_seqs,
                &format!("Plugin({pid}::Tab)"),
                &tab_seqs,
            );
            assert_no_cross_scope_conflicts(
                &format!("Plugin({pid}::Panel({pk}))"),
                &panel_seqs,
                "SharedKeybind(Tab)",
                &shared_tab_seqs,
            );
        }
    }

    // 4. Live multi-plugin SettingsController + RuntimeRouter reports 0 shell collisions and only the
    //    documented cross-plugin Panel("quick_note") <-> Chan::Tab("jump_to_new_posts") Alt+n overlap badge
    let router = build_all_plugins_router();
    let ctrl = SettingsController::in_memory();
    assert!(
        router
            .keybind_collisions(&shell_compiled, ctrl.shell_settings(), false)
            .is_empty(),
        "All factory default plugin shortcuts must have 0 ShellCommand leading-chord collisions"
    );
    let section_spec = ctrl.global_section_spec("keybindings", &router);
    let overlap_badges: Vec<(String, String)> = section_spec
        .iter_controls()
        .filter_map(|c| match c {
            SettingsControlSpec::KeybindCaptureRow {
                label,
                collision_badge: Some(badge),
                ..
            } => Some((label.clone(), badge.label.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        overlap_badges,
        vec![
            ("Jump to First New Post".to_string(), "Notes".to_string()),
            ("Toggle Spoiler Attachment".to_string(), "X".to_string()),
            (
                "Open Focused Post Author Profile".to_string(),
                "Chan".to_string()
            ),
            (
                "Toggle Quick Note Scratchpad".to_string(),
                "Chan".to_string()
            ),
        ],
        "Factory defaults across Shell + Shared + Chan + X + Notes must have zero Shell/Shared/X overlaps and surface only the documented cross-plugin Panel<->Tab badges (Alt+n and Alt+u)"
    );
}

#[tokio::test]
async fn test_single_rebind_propagates_across_unified_feed_chan_x_and_notes_via_direct_type_and_record()
 {
    let (_sandbox, mut core) =
        ShellCore::sandboxed("cross_plugin_single_rebind", build_all_plugins_router());
    let _ = core.settle().await;
    let wid = core.workspace().focused_id().expect("primary window");

    // 1. Create a UnifiedFeed container holding live Chan, X, and Notes tabs in one workspace
    let container_id = {
        let before: HashSet<TabId> = core
            .workspace()
            .window(wid)
            .expect("win")
            .tab_tree()
            .nodes
            .keys()
            .copied()
            .collect();
        let _ = core.dispatch(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::AddContainer {
                parent_id: None,
                title: "All Streams".to_string(),
                select: false,
            },
        });
        core.workspace()
            .window(wid)
            .expect("win")
            .tab_tree()
            .nodes
            .keys()
            .copied()
            .find(|id| !before.contains(id))
            .expect("container id")
    };
    let _ = core.dispatch(ShellAction::SetContainerViewMode {
        container_id,
        mode: ContainerViewMode::UnifiedFeed,
    });

    let chan_route = parse_plugin_route(&mut core, "https://boards.4chan.org/g/thread/77001");
    let x_route = parse_plugin_route(&mut core, "https://x.com/alice/status/88001");
    let notes_route = parse_plugin_route(&mut core, "notes://welcome");

    let chan_tid = add_plugin_tab(
        &mut core,
        wid,
        Some(container_id),
        "/g/ #77001",
        chan_route,
        false,
    );
    let x_tid = add_plugin_tab(
        &mut core,
        wid,
        Some(container_id),
        "@alice #88001",
        x_route,
        false,
    );
    let notes_tid = add_plugin_tab(
        &mut core,
        wid,
        Some(container_id),
        "Welcome Note",
        notes_route,
        false,
    );

    // Hydrate Chan thread (#77001 OP with image, #77002 reply quoting >>77001, #77003 reply)
    let repo = core
        .router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let chan_thread = Thread::new(vec![
        Post {
            no: 77001,
            resto: 0,
            time: 1_750_000_100,
            sub: Some("Chan OP".to_string()),
            com: Some("Root imageboard post".to_string()),
            tim: Some(1_750_000_100_001),
            filename: Some("op_diagram".to_string()),
            ext: Some(".png".to_string()),
            w: Some(640),
            h: Some(480),
            tn_w: Some(125),
            tn_h: Some(94),
            ..Default::default()
        },
        Post {
            no: 77002,
            resto: 77001,
            time: 1_750_000_200,
            com: Some(
                "<a href=\"#p77001\" class=\"quotelink\">&gt;&gt;77001</a><br>Chan reply two"
                    .to_string(),
            ),
            ..Default::default()
        },
        Post {
            no: 77003,
            resto: 77001,
            time: 1_750_000_300,
            com: Some("Chan reply three".to_string()),
            ..Default::default()
        },
    ]);
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        CHAN_PLUGIN_ID,
        ChanMessage::prepared_thread(&repo, false, chan_tid, "g", 77001, false, Ok(chan_thread)),
    )));

    // Hydrate X ConversationThread (#88001 focal with 2 media tiles, #88002 reply to #88001, #88003 reply)
    let x_focal = make_x_post(
        88001,
        "alice",
        "Focal X post with media",
        1_750_000_400,
        None,
        2,
    );
    let x_reply_1 = make_x_post(
        88002,
        "bob",
        "Direct X reply to focal",
        1_750_000_500,
        Some(88001),
        1,
    );
    let x_reply_2 = make_x_post(
        88003,
        "carol",
        "Second X reply",
        1_750_000_600,
        Some(88001),
        0,
    );
    let x_thread = ConversationThreadData {
        focal_status_id: 88001,
        ancestors: Vec::new(),
        focal_post: Some(x_focal),
        replies: vec![(x_reply_1, 0), (x_reply_2, 0)],
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    };
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: x_tid,
            status_id: 88001,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: x_thread,
                auth_recovery: None,
            })),
        },
    )));

    // =========================================================================
    // Part A: Staged Direct-Type Rebind (`UpdateKeybindDraft` + `CommitKeybindDraft`)
    // =========================================================================
    let stage_and_commit_stream = |core: &mut ShellCore, action_id: &str, raw_csv: &str| {
        let target = KeybindDraftKey::Stream(action_id.to_string());
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::UpdateKeybindDraft {
                target: target.clone(),
                raw_csv: raw_csv.to_string(),
            },
            false,
        )));
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitKeybindDraft(target),
            false,
        )));
    };

    stage_and_commit_stream(&mut core, STREAM_ACTION_NEXT, "Ctrl+j");
    stage_and_commit_stream(&mut core, STREAM_ACTION_TOP, "g g");
    stage_and_commit_stream(&mut core, STREAM_ACTION_TOGGLE_POST_NESTING, "Alt+y");
    stage_and_commit_stream(&mut core, STREAM_ACTION_TOGGLE_INLINE_EXPAND, "Alt+z");
    stage_and_commit_stream(&mut core, STREAM_ACTION_OPEN_COMPOSER, "Ctrl+Shift+m");

    // 1) UnifiedFeed surface obeys all rebound SharedKeybinds immediately
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: container_id,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(
        core.unified_feed_stream(container_id).map(|s| s.focused_idx),
        Some(0),
        "Replaced default 'j' must no longer advance UnifiedFeed after rebinding stream_next to Ctrl+j"
    );
    for expected in [1usize, 2usize] {
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ).with_ctrl(),
            is_input_focused: false,
        });
        assert_eq!(
            core.unified_feed_stream(container_id).map(|s| s.focused_idx),
            Some(expected)
        );
    }
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        core.unified_feed_stream(container_id).map(|s| s.focused_idx),
        Some(2),
        "First 'g' of rebound 'g g' must wait for second stroke on UnifiedFeed"
    );
    let uf_top_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        core.unified_feed_stream(container_id).map(|s| s.focused_idx),
        Some(0)
    );
    assert!(
        uf_top_fx
            .unified_feed_scroll_ops
            .iter()
            .any(|(_, op)| matches!(op, ScrollOp::SnapTop))
    );

    // 2) ChanPlugin tab obeys the exact same rebound SharedKeybinds
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: chan_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("z", DomainKeyCode::KeyZ).with_alt(),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("y", DomainKeyCode::KeyY).with_alt(),
        is_input_focused: false,
    });
    {
        let chan_state = core
            .router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .expect("chan tab state");
        assert!(
            !chan_state.stream().expanded_media.is_empty(),
            "Rebound Alt+z must expand focused Chan post attachment"
        );
        assert!(
            !chan_state.nested_quotes().is_empty(),
            "Rebound Alt+y must toggle inline reply nesting on Chan OP #77001"
        );
    }
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .map(|s| s.focused_idx()),
        Some(1)
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .map(|s| s.focused_idx()),
        Some(0)
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("M", DomainKeyCode::KeyM)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert!(
        core.dockable_panels()
            .iter()
            .any(|(id, st)| id.plugin_id == CHAN_PLUGIN_ID
                && id.panel_key == "quick_reply"
                && st.is_open),
        "Rebound Ctrl+Shift+m must open ChanPlugin QuickReply panel"
    );
    let _ = core.dispatch(ShellAction::Command {
        window_id: Some(wid),
        command: ShellCommand::CloseOverlay,
    });

    // 3) XPlugin tab obeys the exact same rebound SharedKeybinds (plus X-unique 'v')
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: x_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("v", DomainKeyCode::KeyV),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| s.display_mode()),
        Some(ConversationDisplayMode::ThreadedTree),
        "X-unique 'v' must toggle ConversationDisplayMode from default FlatChronological to ThreadedTree"
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("z", DomainKeyCode::KeyZ).with_alt(),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("y", DomainKeyCode::KeyY).with_alt(),
        is_input_focused: false,
    });
    {
        let x_state = core
            .router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .expect("x tab state");
        assert_eq!(
            x_state
                .stream
                .media_expansion_mode(88001, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::Fit,
            "Rebound Alt+z must expand X focal post media tile 0"
        );
        assert!(
            !x_state.stream.reply_tree.is_empty(),
            "Rebound Alt+y must expand inline nested replies under X focal post #88001"
        );
    }
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| s.stream.focused_idx),
        Some(1)
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| s.stream.focused_idx),
        Some(0)
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("M", DomainKeyCode::KeyM)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert!(
        core.dockable_panels()
            .iter()
            .any(|(id, st)| id.plugin_id == X_PLUGIN_ID
                && id.panel_key == X_COMPOSER_PANEL_KEY
                && st.is_open),
        "Rebound Ctrl+Shift+m must open XPlugin x_composer panel"
    );
    let _ = core.dispatch(ShellAction::Command {
        window_id: Some(wid),
        command: ShellCommand::CloseOverlay,
    });

    // 4) NotesPlugin tab obeys the exact same rebound SharedKeybinds
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: notes_tid,
    });
    if let Some(n) = core.router_mut().plugin_mut::<NotesPlugin>(NOTES_PLUGIN_ID) {
        n.last_action_log = None;
    }
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert!(
        core.router()
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|n| n.last_action_log.as_deref())
            .is_none()
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|n| n.last_action_log.as_deref()),
        Some(STREAM_ACTION_TOP)
    );
    let tab_count_before = core
        .workspace()
        .window(wid)
        .expect("win")
        .tab_tree()
        .nodes
        .len();
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("M", DomainKeyCode::KeyM)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        core.workspace()
            .window(wid)
            .expect("win")
            .tab_tree()
            .nodes
            .len(),
        tab_count_before + 1,
        "Rebound Ctrl+Shift+m must trigger open_composer (new note tab) in NotesPlugin"
    );
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: notes_tid,
    });

    // =========================================================================
    // Part B: Live `Record` Capture (`StartRecordingKeybind` + KeyPressed + `CommitRecordingKeybind`)
    // =========================================================================
    let record_and_commit_stream = |core: &mut ShellCore, action_id: &str, key: KeyPressInput| {
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::StartRecordingKeybind(KeybindDraftKey::Stream(
                action_id.to_string(),
            )),
            false,
        )));
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: key,
            is_input_focused: false,
        });
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitRecordingKeybind,
            false,
        )));
    };

    record_and_commit_stream(
        &mut core,
        STREAM_ACTION_BOTTOM,
        KeyPressInput::char("b", DomainKeyCode::KeyB).with_alt(),
    );
    record_and_commit_stream(
        &mut core,
        STREAM_ACTION_SUBMIT_COMPOSER,
        KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter)
            .with_ctrl()
            .with_shift(),
    );

    // Recorded `Alt+b` (`stream_bottom`) drives UnifiedFeed, ChanPlugin, XPlugin, and NotesPlugin!
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: container_id,
    });
    let uf_total = core
        .router()
        .collect_feed_items(
            core.workspace(),
            core.workspace().window(wid).expect("win").tab_tree(),
            container_id,
            &scry_runtime::MediaStore::new(),
            core.settings().shell_settings(),
            false,
        )
        .0
        .len();
    assert!(uf_total >= 3);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("b", DomainKeyCode::KeyB).with_alt(),
        is_input_focused: false,
    });
    assert_eq!(
        core.unified_feed_stream(container_id).map(|s| s.focused_idx),
        Some(uf_total - 1)
    );

    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: chan_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("b", DomainKeyCode::KeyB).with_alt(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .map(|s| s.focused_idx()),
        Some(2)
    );

    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: x_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("b", DomainKeyCode::KeyB).with_alt(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| s.stream.focused_idx),
        Some(2)
    );

    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: notes_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("b", DomainKeyCode::KeyB).with_alt(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|n| n.last_action_log.as_deref()),
        Some(STREAM_ACTION_BOTTOM)
    );

    // Recorded `Ctrl+Shift+Enter` (`submit_composer` on `AnyOpenPanel`) commits Notes scratchpad while input is focused!
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("q", DomainKeyCode::KeyQ),
        is_input_focused: false,
    });
    if let Some(n) = core.router_mut().plugin_mut::<NotesPlugin>(NOTES_PLUGIN_ID) {
        n.scratchpad_draft = "Recorded submit_composer paragraph".to_string();
    }
    let para_before = core
        .router()
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .and_then(|n| n.get_note("welcome", false))
        .map(|d| d.paragraphs.len())
        .unwrap_or(0);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter)
            .with_ctrl()
            .with_shift(),
        is_input_focused: true,
    });
    let para_after = core
        .router()
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .and_then(|n| n.get_note("welcome", false))
        .map(|d| d.paragraphs.len())
        .unwrap_or(0);
    assert_eq!(
        para_after,
        para_before + 1,
        "Recorded Ctrl+Shift+Enter on AnyOpenPanel submit_composer must commit Notes scratchpad even while input is focused"
    );
}

#[tokio::test]
async fn test_strict_panel_keybind_isolation_across_quick_reply_x_composer_and_quick_note_panels() {
    let (_sandbox, mut core) = ShellCore::sandboxed(
        "strict_panel_isolation_all_plugins",
        build_all_plugins_router(),
    );
    let _ = core.settle().await;
    let wid = core.workspace().focused_id().expect("primary window");

    let blank_tid = core
        .workspace()
        .window(wid)
        .and_then(|w| w.active_tab_id())
        .expect("blank tab");

    let container_id = {
        let before: HashSet<TabId> = core
            .workspace()
            .window(wid)
            .expect("win")
            .tab_tree()
            .nodes
            .keys()
            .copied()
            .collect();
        let _ = core.dispatch(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::AddContainer {
                parent_id: None,
                title: "Feed".to_string(),
                select: false,
            },
        });
        core.workspace()
            .window(wid)
            .expect("win")
            .tab_tree()
            .nodes
            .keys()
            .copied()
            .find(|id| !before.contains(id))
            .expect("container")
    };
    let _ = core.dispatch(ShellAction::SetContainerViewMode {
        container_id,
        mode: ContainerViewMode::UnifiedFeed,
    });

    let chan_route = parse_plugin_route(&mut core, "https://boards.4chan.org/g/thread/91001");
    let x_route = parse_plugin_route(&mut core, "https://x.com/alice/status/88001");
    let notes_route = parse_plugin_route(&mut core, "notes://welcome");

    let chan_tid = add_plugin_tab(
        &mut core,
        wid,
        Some(container_id),
        "/g/ #91001",
        chan_route,
        false,
    );
    let x_tid = add_plugin_tab(
        &mut core,
        wid,
        Some(container_id),
        "@alice #88001",
        x_route,
        false,
    );
    let notes_tid = add_plugin_tab(
        &mut core,
        wid,
        Some(container_id),
        "Welcome Note",
        notes_route,
        false,
    );

    let repo = core
        .router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let chan_thread = Thread::new(vec![
        Post {
            no: 91001,
            resto: 0,
            time: 1_750_010_100,
            sub: Some("OP".to_string()),
            com: Some("Chan OP".to_string()),
            ..Default::default()
        },
        Post {
            no: 91002,
            resto: 91001,
            time: 1_750_010_200,
            com: Some("Chan Reply".to_string()),
            ..Default::default()
        },
    ]);
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        CHAN_PLUGIN_ID,
        ChanMessage::prepared_thread(&repo, false, chan_tid, "g", 91001, false, Ok(chan_thread)),
    )));

    let x_thread = ConversationThreadData {
        focal_status_id: 88001,
        ancestors: Vec::new(),
        focal_post: Some(make_x_post(88001, "alice", "X OP", 1_750_010_300, None, 2)),
        replies: vec![(
            make_x_post(88002, "bob", "X Reply", 1_750_010_400, Some(88001), 0),
            0,
        )],
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    };
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: x_tid,
            status_id: 88001,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: x_thread,
                auth_recovery: None,
            })),
        },
    )));

    // =========================================================================
    // 1. Open XComposer (`"x_composer"`), then switch to Notes, UnifiedFeed, and Blank:
    //    Tab-scoped X keys (`f`, `s`, `v`, `1`, `R`, `D`, `c`) NEVER leak to XPlugin,
    //    while `Panel("x_composer")` `Alt+m` DOES route to XComposer!
    // =========================================================================
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: x_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    assert!(
        core.dockable_panels()
            .iter()
            .any(|(id, st)| id.plugin_id == X_PLUGIN_ID
                && id.panel_key == X_COMPOSER_PANEL_KEY
                && st.is_open)
    );

    for unrelated_tid in [notes_tid, container_id, blank_tid] {
        let _ = core.dispatch(ShellAction::SelectTab {
            window_id: Some(wid),
            tab_id: unrelated_tid,
        });
        for leaked_key in [
            KeyPressInput::char("f", DomainKeyCode::KeyF),
            KeyPressInput::char("s", DomainKeyCode::KeyS),
            KeyPressInput::char("v", DomainKeyCode::KeyV),
            KeyPressInput::char("1", DomainKeyCode::Digit1),
            KeyPressInput::char("R", DomainKeyCode::KeyR).with_shift(),
            KeyPressInput::char("D", DomainKeyCode::KeyD).with_shift(),
            KeyPressInput::char("c", DomainKeyCode::KeyC),
        ] {
            let _ = core.dispatch(ShellAction::KeyPressed {
                window_id: Some(wid),
                input: leaked_key,
                is_input_focused: false,
            });
        }
        let x_state = core
            .router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .expect("x state");
        assert_eq!(
            x_state.display_mode(),
            ConversationDisplayMode::FlatChronological,
            "X Tab key 'v' must never leak through open XComposer over unrelated tab {unrelated_tid:?}"
        );
        assert!(
            x_state.pending_repost_confirm.is_none(),
            "X Tab key 'R' must never leak through open XComposer over unrelated tab {unrelated_tid:?}"
        );
        assert_eq!(
            x_state
                .stream
                .media_expansion_mode(88001, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::Thumbnail,
            "X Tab key '1' must never leak through open XComposer over unrelated tab {unrelated_tid:?}"
        );
        assert_eq!(
            x_state.stream.focused_idx, 0,
            "X Tab stream focus must remain untouched while viewing unrelated tab {unrelated_tid:?}"
        );

        let before_lf = core
            .router()
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .expect("x")
            .composer
            .normal
            .draft
            .long_form;
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("m", DomainKeyCode::KeyM).with_alt(),
            is_input_focused: true,
        });
        let after_lf = core
            .router()
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .expect("x")
            .composer
            .normal
            .draft
            .long_form;
        assert_eq!(
            after_lf, !before_lf,
            "Panel('x_composer') Alt+m must route to open XComposer over tab {unrelated_tid:?}"
        );
    }

    let _ = core.dispatch(ShellAction::Command {
        window_id: Some(wid),
        command: ShellCommand::CloseOverlay,
    });

    // =========================================================================
    // 2. Open Chan QuickReply (`"quick_reply"`):
    //    - On `chan_tid`: `Panel("quick_reply")` (`Alt+g`, `Alt+u`, `Alt+f`, `Alt+i`) toggles draft flags,
    //      `Alt+s` (`TogglePostSelection`) marks post #91001 for screenshot, and `Alt+p` (`SwitchParentTab`)
    //      is NEVER hijacked!
    //    - Over unrelated tabs (`notes_tid`, `container_id`, `blank_tid`): hidden tab-scoped `quick_reply`
    //      leaks ZERO `Tab` or `Panel` keys in the main window, while detaching `quick_reply` (`Alt+d`)
    //      accepts `Panel("quick_reply")` (`Alt+g`, `Alt+u`) via `DetachedPanelKeyPressed` and rejects `Tab` keys (`v`, `Alt+s`)!
    // =========================================================================
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: chan_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG).with_alt(),
        is_input_focused: true,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("u", DomainKeyCode::KeyU).with_alt(),
        is_input_focused: true,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("f", DomainKeyCode::KeyF).with_alt(),
        is_input_focused: true,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("i", DomainKeyCode::KeyI).with_alt(),
        is_input_focused: true,
    });
    // `Alt+s` marks post #91001 for screenshot instead of toggling Sage!
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("s", DomainKeyCode::KeyS).with_alt(),
        is_input_focused: true,
    });
    {
        let chan_state = core
            .router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .expect("chan state");
        assert_eq!(chan_state.draft().options, "sage");
        assert!(chan_state.draft().spoiler);
        assert!(chan_state.draft().randomize_filename);
        assert!(chan_state.draft().keep_open);
        assert!(
            chan_state.selected_posts().contains(&91001),
            "Alt+s must mark post #91001 for screenshot without being hijacked by QuickReply"
        );
    }
    // Unmark #91001 so `selected_posts` starts clean for leak assertions
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("s", DomainKeyCode::KeyS).with_alt(),
        is_input_focused: true,
    });

    // `Alt+p` (`SwitchParentTab`) switches from child `chan_tid` to parent `container_id` without hijack!
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("p", DomainKeyCode::KeyP).with_alt(),
        is_input_focused: true,
    });
    assert_eq!(
        core.workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id()),
        Some(container_id),
        "ShellCommand SwitchParentTab (Alt+p) must NEVER be hijacked by open QuickReply"
    );

    // While `quick_reply` is docked on background `chan_tid`, switching to unrelated tabs isolates BOTH Tab & Panel keys in main window
    for unrelated_tid in [notes_tid, container_id, blank_tid] {
        let _ = core.dispatch(ShellAction::SelectTab {
            window_id: Some(wid),
            tab_id: unrelated_tid,
        });
        for key in [
            KeyPressInput::char("v", DomainKeyCode::KeyV),
            KeyPressInput::char("s", DomainKeyCode::KeyS).with_alt(),
            KeyPressInput::char("g", DomainKeyCode::KeyG).with_alt(),
            KeyPressInput::char("u", DomainKeyCode::KeyU).with_alt(),
        ] {
            let _ = core.dispatch(ShellAction::KeyPressed {
                window_id: Some(wid),
                input: key,
                is_input_focused: false,
            });
        }
        let chan_state = core
            .router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .expect("chan state");
        assert_eq!(chan_state.view_mode(), ThreadViewMode::All);
        assert!(chan_state.selected_posts().is_empty());
        assert_eq!(
            chan_state.draft().options, "sage",
            "Hidden tab-scoped QuickReply must not receive Alt+g from unrelated tab {unrelated_tid:?}"
        );
        assert!(chan_state.draft().spoiler);
    }

    // Now detach `quick_reply` (`Alt+d` on `chan_tid`) and view unrelated tabs in the main window:
    // `DetachedPanelKeyPressed` routes `Panel("quick_reply")` (`Alt+g`, `Alt+u`) cleanly while rejecting `Tab` keys (`v`, `Alt+s`)!
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: chan_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("d", DomainKeyCode::KeyD).with_alt(),
        is_input_focused: true,
    });
    let qr_panel_id = LogicalPanelId::tab(CHAN_PLUGIN_ID, "quick_reply", chan_tid);

    for unrelated_tid in [notes_tid, container_id, blank_tid] {
        let _ = core.dispatch(ShellAction::SelectTab {
            window_id: Some(wid),
            tab_id: unrelated_tid,
        });
        // Pressing Chan Tab keys inside the detached QuickReply window must NOT trigger Gallery ('v') or Post Selection ('Alt+s')
        let _ = core.dispatch(ShellAction::DetachedPanelKeyPressed {
            panel_id: qr_panel_id.clone(),
            input: KeyPressInput::char("v", DomainKeyCode::KeyV),
            is_input_focused: false,
        });
        let _ = core.dispatch(ShellAction::DetachedPanelKeyPressed {
            panel_id: qr_panel_id.clone(),
            input: KeyPressInput::char("s", DomainKeyCode::KeyS).with_alt(),
            is_input_focused: false,
        });
        let chan_state = core
            .router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .expect("chan state");
        assert_eq!(
            chan_state.view_mode(),
            ThreadViewMode::All,
            "Chan Tab key 'v' must never fire inside detached QuickReply over {unrelated_tid:?}"
        );
        assert!(
            chan_state.selected_posts().is_empty(),
            "Chan Tab key 'Alt+s' must never fire inside detached QuickReply over {unrelated_tid:?}"
        );

        let sage_before = chan_state.draft().options == "sage";
        let spoiler_before = chan_state.draft().spoiler;
        let _ = core.dispatch(ShellAction::DetachedPanelKeyPressed {
            panel_id: qr_panel_id.clone(),
            input: KeyPressInput::char("g", DomainKeyCode::KeyG).with_alt(),
            is_input_focused: true,
        });
        let _ = core.dispatch(ShellAction::DetachedPanelKeyPressed {
            panel_id: qr_panel_id.clone(),
            input: KeyPressInput::char("u", DomainKeyCode::KeyU).with_alt(),
            is_input_focused: true,
        });
        let chan_state_after = core
            .router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .expect("chan state after");
        assert_eq!(
            chan_state_after.draft().options == "sage",
            !sage_before,
            "Panel('quick_reply') Alt+g must toggle Sage inside detached QuickReply over {unrelated_tid:?}"
        );
        assert_eq!(
            chan_state_after.draft().spoiler,
            !spoiler_before,
            "Panel('quick_reply') Alt+u must toggle Spoiler inside detached QuickReply over {unrelated_tid:?}"
        );
    }

    // 3. Open Notes `quick_note` panel, switch to Chan tab:
    //    Panel("quick_note") `Alt+n` takes Stage 2 priority over Chan's Tab-scoped `Alt+n` (`jump_to_new_posts`)!
    let _ = core.dispatch(ShellAction::Command {
        window_id: Some(wid),
        command: ShellCommand::CloseOverlay,
    });
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: notes_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("q", DomainKeyCode::KeyQ),
        is_input_focused: false,
    });
    assert!(
        core.dockable_panels()
            .iter()
            .any(|(id, st)| id.plugin_id == NOTES_PLUGIN_ID
                && id.panel_key == QUICK_NOTE_PANEL_KEY
                && st.is_open)
    );
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: chan_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("n", DomainKeyCode::KeyN).with_alt(),
        is_input_focused: false,
    });
    assert!(
        !core
            .dockable_panels()
            .iter()
            .any(|(id, st)| id.plugin_id == NOTES_PLUGIN_ID
                && id.panel_key == QUICK_NOTE_PANEL_KEY
                && st.is_open),
        "Open Panel('quick_note') Alt+n must execute at Stage 2 ahead of Chan Tab-scoped Alt+n"
    );
}

#[tokio::test]
async fn test_shell_command_stage1_precedes_quick_reply_raw_key_press_while_preserving_modal_and_captcha_keys()
 {
    let (_sandbox, mut core) =
        ShellCore::sandboxed("shell_cmd_before_raw_keypress", build_all_plugins_router());
    let _ = core.settle().await;
    let wid = core.workspace().focused_id().expect("window");

    let chan_route = parse_plugin_route(&mut core, "https://boards.4chan.org/g/thread/95001");
    let chan_tid = add_plugin_tab(&mut core, wid, None, "/g/ #95001", chan_route, true);
    let repo = core
        .router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let chan_thread = Thread::new(vec![Post {
        no: 95001,
        resto: 0,
        time: 1_750_020_100,
        sub: Some("OP".to_string()),
        com: Some("Stage 1 vs RawKeyPress".to_string()),
        ..Default::default()
    }]);
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        CHAN_PLUGIN_ID,
        ChanMessage::prepared_thread(&repo, false, chan_tid, "g", 95001, false, Ok(chan_thread)),
    )));

    // Disable settle_capture so `dispatch` returns immediate `HostEffects` (`focus_requests` / `clipboard_reads`) directly
    core.set_settle_capture(false);

    // Open QuickReply ('a')
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });

    // 1. Default Tab / Shift+Tab still cycles focus when unbound to any ShellCommand
    let tab_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab),
        is_input_focused: false,
    });
    assert!(
        tab_fx
            .focus_requests
            .contains(&scry_runtime::ShellFocusRequest::Cycle { reverse: false }),
        "Default Tab with QuickReply open must emit forward Cycle focus request"
    );
    let shift_tab_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab).with_shift(),
        is_input_focused: false,
    });
    assert!(
        shift_tab_fx
            .focus_requests
            .contains(&scry_runtime::ShellFocusRequest::Cycle { reverse: true })
    );

    // 2. Load fixture CAPTCHA challenge -> auto-focuses CAPTCHA control -> unmodified 'l' steps CAPTCHA tile instead of expanding sidebar tree!
    let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let html = format!(
        r#"<html><body><script>window.parent.postMessage({{"twister":{{"challenge":"tw_wiz_1","ttl":120,"ticket":"tkt_wiz","tasks":[{{"str":"Task 1","items":["{0}","{0}","{0}"]}}]}}}}, '*');</script></body></html>"#,
        png_b64
    );
    let challenge = scry_plugin_chan::model::api::posting::parse_captcha_json(&html)
        .expect("fixture captcha json");
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        CHAN_PLUGIN_ID,
        ChanMessage::QuickReply(scry_plugin_chan::core::QuickReplyMessage::CaptchaLoaded {
            tab_id: chan_tid,
            result: Ok(challenge),
        }),
    )));
    assert!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .is_some_and(|s| s.draft().captcha_focused)
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("l", DomainKeyCode::KeyL),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .map(|s| s.draft().focused_captcha_item_idx),
        Some(1),
        "Unmodified 'l' while CAPTCHA is focused must step CAPTCHA tile focus instead of firing ShellCommand::ExpandActiveTab"
    );
    // Escape ('CloseOverlay') unfocuses CAPTCHA first while keeping QuickReply open!
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .is_some_and(|s| s.draft().is_open && !s.draft().captcha_focused),
        "First Escape while CAPTCHA is focused must unfocus CAPTCHA without closing QuickReply"
    );

    // 3. Bind ShellCommand::ToggleSidebar to "Ctrl+v" -> Stage 1 ShellCommand fires BEFORE QuickReply RawKeyPress Ctrl+v paste!
    let rebind_toggle_sidebar = |core: &mut ShellCore, raw_csv: &str| {
        let target = KeybindDraftKey::Shell("toggle_sidebar".to_string());
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::UpdateKeybindDraft {
                target: target.clone(),
                raw_csv: raw_csv.to_string(),
            },
            false,
        )));
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitKeybindDraft(target),
            false,
        )));
    };

    let sidebar_before = core
        .workspace()
        .window(wid)
        .expect("win")
        .geometry
        .sidebar_visible;
    rebind_toggle_sidebar(&mut core, "Ctrl+v");
    let ctrl_v_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("v", DomainKeyCode::KeyV).with_ctrl(),
        is_input_focused: false,
    });
    assert!(
        ctrl_v_fx.clipboard_reads.is_empty(),
        "QuickReply RawKeyPress Ctrl+v must NOT hijack ShellCommand::ToggleSidebar bound to Ctrl+v"
    );
    assert_eq!(
        core.workspace()
            .window(wid)
            .expect("win")
            .geometry
            .sidebar_visible,
        !sidebar_before,
        "ShellCommand::ToggleSidebar bound to Ctrl+v must toggle sidebar at Stage 1"
    );

    // 4. Bind ShellCommand::ToggleSidebar to "Tab" -> Stage 1 ShellCommand fires BEFORE QuickReply RawKeyPress Tab focus cycle!
    rebind_toggle_sidebar(&mut core, "Tab");
    let sidebar_mid = core
        .workspace()
        .window(wid)
        .expect("win")
        .geometry
        .sidebar_visible;
    let tab_shell_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab),
        is_input_focused: false,
    });
    assert!(
        !tab_shell_fx
            .focus_requests
            .iter()
            .any(|r| matches!(r, scry_runtime::ShellFocusRequest::Cycle { .. })),
        "QuickReply RawKeyPress Tab must NOT hijack ShellCommand::ToggleSidebar bound to Tab"
    );
    assert_eq!(
        core.workspace()
            .window(wid)
            .expect("win")
            .geometry
            .sidebar_visible,
        !sidebar_mid,
        "ShellCommand::ToggleSidebar bound to Tab must toggle sidebar at Stage 1"
    );
}

#[tokio::test]
async fn test_unified_feed_open_external_media_launches_local_file_or_remote_url_in_sandbox() {
    let (sandbox, mut core) =
        ShellCore::sandboxed("uf_open_external_media", build_all_plugins_router());
    let _ = core.settle().await;
    let wid = core.workspace().focused_id().expect("window");

    let container_id = {
        let before: HashSet<TabId> = core
            .workspace()
            .window(wid)
            .expect("win")
            .tab_tree()
            .nodes
            .keys()
            .copied()
            .collect();
        let _ = core.dispatch(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::AddContainer {
                parent_id: None,
                title: "Media Feed".to_string(),
                select: false,
            },
        });
        core.workspace()
            .window(wid)
            .expect("win")
            .tab_tree()
            .nodes
            .keys()
            .copied()
            .find(|id| !before.contains(id))
            .expect("container")
    };
    let _ = core.dispatch(ShellAction::SetContainerViewMode {
        container_id,
        mode: ContainerViewMode::UnifiedFeed,
    });

    let chan_route = parse_plugin_route(&mut core, "https://boards.4chan.org/g/thread/99001");
    let x_route = parse_plugin_route(&mut core, "https://x.com/alice/status/99002");
    let chan_tid = add_plugin_tab(
        &mut core,
        wid,
        Some(container_id),
        "/g/ #99001",
        chan_route,
        false,
    );
    let x_tid = add_plugin_tab(
        &mut core,
        wid,
        Some(container_id),
        "@alice #99002",
        x_route,
        false,
    );

    // Hydrate X post #99002 (newer timestamp 1_750_030_300, 1 media tile backed by local disk file)
    // and Chan post #99001 (timestamp 1_750_030_100, no local thumbnail -> falls back to target_url)!
    let repo = core
        .router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let chan_post = Post {
        no: 99001,
        resto: 0,
        time: 1_750_030_100,
        sub: Some("Remote Fallback Item".to_string()),
        com: Some("No local file cached".to_string()),
        ..Default::default()
    };
    let chan_thread = Thread::new(vec![chan_post]);
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        CHAN_PLUGIN_ID,
        ChanMessage::prepared_thread(&repo, false, chan_tid, "g", 99001, false, Ok(chan_thread)),
    )));

    let local_thumb_path = sandbox.path().join("cached_x_99002_thumb.png");
    std::fs::write(&local_thumb_path, b"fake-png-bytes").expect("write local thumb");
    let x_thread = ConversationThreadData {
        focal_status_id: 99002,
        ancestors: Vec::new(),
        focal_post: Some(make_x_post(
            99002,
            "alice",
            "Local cached X media post",
            1_750_030_300,
            None,
            1,
        )),
        replies: Vec::new(),
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    };
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: x_tid,
            status_id: 99002,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: x_thread,
                auth_recovery: None,
            })),
        },
    )));
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::MediaFetched {
            tab_id: x_tid,
            media_id: "m_99002_0".to_string(),
            is_orig: false,
            is_private: false,
            disk_path: Some(local_thumb_path.clone()),
            bytes: None,
        },
    )));

    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: container_id,
    });
    assert!(core.recorded_external_media().is_empty());

    // Item 0 (newest timestamp 1_750_030_300 = X #99002 with existing local thumbnail file): press 'O' (Shift+o)
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("O", DomainKeyCode::KeyO).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(core.recorded_external_media().len(), 1);
    assert_eq!(
        core.recorded_external_media()[0],
        local_thumb_path.to_string_lossy().to_string(),
        "Pressing 'O' on UnifiedFeed item with cached local thumbnail must pass local path to ExternalMediaPlayer"
    );

    // Advance to Item 1 ('j' -> Chan #99001 without local file) and press 'O' -> falls back to target_url!
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("O", DomainKeyCode::KeyO).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(core.recorded_external_media().len(), 2);
    assert!(
        core.recorded_external_media()[1].contains("99001"),
        "Pressing 'O' on UnifiedFeed item without local file must fall back to target_url, got: {}",
        core.recorded_external_media()[1]
    );
}

#[test]
fn test_open_background_private_and_private_background_keybinds_across_chan_x_and_unified_feed() {
    use scry_plugin_chan::model::api::IndexPage;

    let sandbox = scry_core::TestSandbox::new("open_bg_and_private_keybinds");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let router = build_all_plugins_router();
    let (mut core, _) = ShellCore::boot(scry_runtime::ShellBoot::new(profile, router));
    let wid = core.workspace().focused_id().expect("wid");

    // 1. ChanPlugin Board Index: Alt+o (background), Ctrl+Alt+o (private foreground), Alt+Shift+o (private background)
    let chan_board_route = parse_plugin_route(&mut core, "https://boards.4chan.org/g/");
    let board_tid = add_plugin_tab(&mut core, wid, None, "/g/ - Board", chan_board_route, true);
    let repo = core
        .router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let board_idx: IndexPage = serde_json::from_value(serde_json::json!({
        "threads": [
            { "posts": [{ "no": 5001, "resto": 0, "sub": "First Thread", "com": "Body 5001", "time": 1_750_000_001 }] },
            { "posts": [{ "no": 5002, "resto": 0, "sub": "Second Thread", "com": "Body 5002", "time": 1_750_000_002 }] },
            { "posts": [{ "no": 5003, "resto": 0, "sub": "Third Thread", "com": "Body 5003", "time": 1_750_000_003 }] }
        ]
    }))
    .expect("deserialize IndexPage");
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        CHAN_PLUGIN_ID,
        ChanMessage::prepared_board(&repo, false, board_tid, "g", 1, Ok(board_idx)),
    )));

    // Alt+o -> opens #5001 as non-private background child tab, keeping `board_tid` active
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_alt(),
        is_input_focused: false,
    });
    let tree = core.workspace().window(wid).unwrap().tab_tree();
    assert_eq!(tree.active_tab_id, Some(board_tid));
    let bg_chan_tid = *tree.get_node(board_tid).unwrap().children.last().unwrap();
    assert!(!tree.get_node(bg_chan_tid).unwrap().is_private);

    // Step to #5002 (`j`), press Ctrl+Alt+o -> opens #5002 as PRIVATE foreground child tab!
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    let tree = core.workspace().window(wid).unwrap().tab_tree();
    let priv_fg_chan_tid = tree.active_tab_id.expect("active tab");
    assert_ne!(priv_fg_chan_tid, board_tid);
    assert!(
        tree.get_node(priv_fg_chan_tid).unwrap().is_private,
        "Ctrl+Alt+o must open Chan thread in a PrivateTab"
    );

    // Return to `board_tid`, step to #5003 (`j`), press Alt+Shift+o -> opens #5003 as PRIVATE background child tab!
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: board_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("O", DomainKeyCode::KeyO)
            .with_alt()
            .with_shift(),
        is_input_focused: false,
    });
    let tree = core.workspace().window(wid).unwrap().tab_tree();
    assert_eq!(
        tree.active_tab_id,
        Some(board_tid),
        "Alt+Shift+o must keep board_tid active while opening private tab in background"
    );
    let priv_bg_chan_tid = *tree.get_node(board_tid).unwrap().children.last().unwrap();
    assert!(
        tree.get_node(priv_bg_chan_tid).unwrap().is_private,
        "Alt+Shift+o must open Chan thread as a PrivateTab in background"
    );

    // 3. XPlugin ConversationThread: Alt+o, Ctrl+Alt+Shift+o, and Ctrl+Alt+o
    let x_thread_route = parse_plugin_route(&mut core, "https://x.com/alice/status/8100");
    let x_tid = add_plugin_tab(&mut core, wid, None, "@alice #8100", x_thread_route, true);
    let conv_data = ConversationThreadData {
        focal_status_id: 8100,
        ancestors: Vec::new(),
        focal_post: Some(make_x_post(8100, "alice", "Focal 8100", 1_750_010_000, None, 0)),
        replies: vec![
            (make_x_post(8101, "bob", "Reply 8101", 1_750_010_001, Some(8100), 0), 0),
            (make_x_post(8102, "carol", "Reply 8102", 1_750_010_002, Some(8100), 0), 0),
            (make_x_post(8103, "dave", "Reply 8103", 1_750_010_003, Some(8100), 0), 0),
        ],
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    };
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: x_tid,
            status_id: 8100,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: conv_data,
                auth_recovery: None,
            })),
        },
    )));

    // Step from focal #8100 to non-focal reply #8101 (`j`), press Alt+o -> non-private background child tab
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_alt(),
        is_input_focused: false,
    });
    let tree = core.workspace().window(wid).unwrap().tab_tree();
    assert_eq!(tree.active_tab_id, Some(x_tid));
    let x_bg_tid = *tree.get_node(x_tid).unwrap().children.last().unwrap();
    assert!(!tree.get_node(x_bg_tid).unwrap().is_private);

    // Step to reply #8102 (`j`), press Ctrl+Alt+Shift+o -> private background child tab
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("O", DomainKeyCode::KeyO)
            .with_ctrl()
            .with_alt()
            .with_shift(),
        is_input_focused: false,
    });
    let tree = core.workspace().window(wid).unwrap().tab_tree();
    assert_eq!(tree.active_tab_id, Some(x_tid));
    let x_priv_bg_tid = *tree.get_node(x_tid).unwrap().children.last().unwrap();
    assert!(
        tree.get_node(x_priv_bg_tid).unwrap().is_private,
        "Ctrl+Alt+Shift+o on XPlugin stream must open ConversationThread in private background tab"
    );

    // Step to reply #8103 (`j`), press Ctrl+Alt+o -> private foreground child tab
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    let tree = core.workspace().window(wid).unwrap().tab_tree();
    let x_priv_fg_tid = tree.active_tab_id.unwrap();
    assert_ne!(x_priv_fg_tid, x_tid);
    assert!(
        tree.get_node(x_priv_fg_tid).unwrap().is_private,
        "Ctrl+Alt+o on XPlugin stream must focus newly opened private ConversationThread tab"
    );

    // 4. UnifiedFeed Container: Alt+Shift+o (private background) and Ctrl+Alt+o (private foreground)
    let cid = {
        let fx = core.workspace_mut().modify_tab(
            wid,
            TabModifyOp::AddContainer {
                parent_id: None,
                title: "UF Folder".to_string(),
                select: true,
            },
        );
        let id = fx.affected_tab.expect("container id");
        let _ = core.commit_workspace(fx);
        id
    };
    let _ = core.dispatch(ShellAction::SetContainerViewMode {
        container_id: cid,
        mode: ContainerViewMode::UnifiedFeed,
    });
    let uf_x_route = parse_plugin_route(&mut core, "https://x.com/dana/status/9201");
    let uf_x_tid = add_plugin_tab(&mut core, wid, Some(cid), "@dana #9201", uf_x_route, false);
    let uf_note_route = parse_plugin_route(&mut core, "note:uf-alpha");
    let _uf_note_tid = add_plugin_tab(&mut core, wid, Some(cid), "UF Note", uf_note_route, false);
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: uf_x_tid,
            status_id: 9201,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: ConversationThreadData {
                    focal_status_id: 9201,
                    ancestors: Vec::new(),
                    focal_post: Some(make_x_post(
                        9201,
                        "dana",
                        "UF Post 9201",
                        2_000_000_000,
                        None,
                        0,
                    )),
                    replies: Vec::new(),
                    reply_cursors: Vec::new(),
                    bottom_cursor: None,
                },
                auth_recovery: None,
            })),
        },
    )));
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: cid,
    });

    // Alt+Shift+o -> opens UF Post 9201 as private background child under `uf_x_tid`, keeping `cid` active
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("O", DomainKeyCode::KeyO)
            .with_alt()
            .with_shift(),
        is_input_focused: false,
    });
    let tree = core.workspace().window(wid).unwrap().tab_tree();
    assert_eq!(tree.active_tab_id, Some(cid));
    let uf_priv_bg_child = *tree.get_node(uf_x_tid).unwrap().children.last().unwrap();
    assert!(tree.get_node(uf_priv_bg_child).unwrap().is_private);

    // Ctrl+Alt+o -> focuses UF Post 9201 private child tab!
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    let tree = core.workspace().window(wid).unwrap().tab_tree();
    let uf_priv_fg_child = tree.active_tab_id.unwrap();
    assert_ne!(uf_priv_fg_child, cid);
    assert!(tree.get_node(uf_priv_fg_child).unwrap().is_private);
}

#[tokio::test]
async fn test_chan_jump_to_focused_nested_post_and_jump_back_restores_nested_path_and_scroll_y() {
    use scry_plugin_chan::model::api::IndexPage;
    use scry_plugin_chan::model::api::post::encode_cross_thread_child_key;
    use scry_plugin_chan::model::session::CrossQuoteState;
    use scry_plugin_chan::model::tab::ChanRoute;
    use std::sync::Arc;

    let (_sandbox, mut core) =
        ShellCore::sandboxed("chan_jump_to_focused_nested_post", build_all_plugins_router());
    let _ = core.settle().await;
    let wid = core.workspace().focused_id().expect("window");

    let chan_route = parse_plugin_route(&mut core, "https://boards.4chan.org/g/thread/71001");
    let chan_tid = add_plugin_tab(&mut core, wid, None, "/g/ - #71001", chan_route, true);
    let repo = core
        .router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();

    let chan_thread = Thread::new(vec![
        Post {
            no: 71001,
            resto: 0,
            sub: Some("Nested Jump Thread".to_string()),
            com: Some("OP body".to_string()),
            time: 1_750_010_100,
            ..Default::default()
        },
        Post {
            no: 71002,
            resto: 71001,
            com: Some("<a href=\"#p71001\" class=\"quotelink\">&gt;&gt;71001</a><br>First reply".to_string()),
            time: 1_750_010_200,
            ..Default::default()
        },
        Post {
            no: 71003,
            resto: 71001,
            com: Some("<a href=\"#p71001\" class=\"quotelink\">&gt;&gt;71001</a><br>Second reply".to_string()),
            time: 1_750_010_300,
            ..Default::default()
        },
    ]);
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        CHAN_PLUGIN_ID,
        ChanMessage::prepared_thread(&repo, false, chan_tid, "g", 71001, false, Ok(chan_thread)),
    )));

    // 1. Pressing `T` when `focused_nested_path()` is `None` is a clean no-op
    let noop_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("T", DomainKeyCode::KeyT).with_shift(),
        is_input_focused: false,
    });
    assert!(noop_fx.scroll_intents.is_empty());
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .map(|s| (s.focused_idx(), s.focused_nested_path().map(|p| p.to_vec()))),
        Some((0, None))
    );

    // 2. Open inline nested replies (`c`), step into nested reply `#71003` (`J` twice), set `scroll_y = 215.5`, press `T`
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("c", DomainKeyCode::KeyC),
        is_input_focused: false,
    });
    for _ in 0..2 {
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("J", DomainKeyCode::KeyJ).with_shift(),
            is_input_focused: false,
        });
    }
    if let Some(tabs) = core.router_mut().plugin_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
        && let Some(s) = tabs.get_mut(chan_tid)
    {
        s.set_scroll_y(215.5);
    }
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .and_then(|s| s.focused_nested_path().map(|p| p.to_vec())),
        Some(vec![71001, 71003])
    );

    let jump_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("T", DomainKeyCode::KeyT).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .map(|s| (s.focused_idx(), s.focused_nested_path().map(|p| p.to_vec()))),
        Some((2, None)),
        "Pressing T must jump root focus to #71003 (idx 2) and clear focused_nested_path"
    );
    assert!(
        jump_fx
            .scroll_intents
            .iter()
            .flat_map(|(_, list)| list.iter())
            .any(|si| matches!(
                si.op,
                ScrollOp::AlignItem {
                    item_key: 71003,
                    sub_path: None,
                    ..
                }
            )),
        "Pressing T must emit ScrollOp::AlignItem for root card #71003, got {:?}",
        jump_fx.scroll_intents
    );

    // 3. Simulate viewport scroll at #71003 (`scroll_y = 640.0`), then press `Ctrl+o` (`JumpBack`)
    if let Some(tabs) = core.router_mut().plugin_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
        && let Some(s) = tabs.get_mut(chan_tid)
    {
        s.set_scroll_y(640.0);
    }
    let back_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tid))
            .map(|s| (
                s.focused_idx(),
                s.focused_nested_path().map(|p| p.to_vec()),
                s.scroll_y()
            )),
        Some((0, Some(vec![71001, 71003]), 215.5)),
        "Ctrl+o after T must restore root idx 0, nested path [71001, 71003], and scroll_y 215.5"
    );
    assert!(
        back_fx
            .scroll_intents
            .iter()
            .flat_map(|(_, list)| list.iter())
            .any(|si| matches!(si.op, ScrollOp::ScrollToY(y) if (y - 215.5).abs() < 0.01)),
        "Ctrl+o must emit ScrollOp::ScrollToY(215.5), got {:?}",
        back_fx.scroll_intents
    );

    // 4. Inline cross-thread quote child in `cross_threads`: pressing `T` opens/focuses that cross-thread tab!
    let cross_ck = encode_cross_thread_child_key("v", 99002);
    if let Some(tabs) = core.router_mut().plugin_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
        && let Some(s) = tabs.get_mut(chan_tid)
    {
        let cross_th = Thread::new(vec![
            Post {
                no: 99000,
                resto: 0,
                sub: Some("Cross V Thread".to_string()),
                com: Some("Cross OP".to_string()),
                time: 1_750_020_000,
                ..Default::default()
            },
            Post {
                no: 99002,
                resto: 99000,
                com: Some("Cross target reply".to_string()),
                time: 1_750_020_100,
                ..Default::default()
            },
        ]);
        s.insert_cross_thread("v", 99000, Arc::new(cross_th));
        s.set_cross_quote_state(
            cross_ck,
            CrossQuoteState::Resolved {
                board_code: "v".to_string(),
                thread_no: 99000,
                post_key: 99002,
            },
        );
        s.set_focused_nested_path(Some(vec![71001, cross_ck]));
    }
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("T", DomainKeyCode::KeyT).with_shift(),
        is_input_focused: false,
    });
    let active_after_cross = core
        .workspace()
        .window(wid)
        .and_then(|w| w.active_tab_id())
        .expect("active tab after cross T");
    assert_ne!(active_after_cross, chan_tid);
    let opened_chan_route = core
        .workspace()
        .window(wid)
        .and_then(|w| w.tab_tree().get_node(active_after_cross))
        .and_then(|n| match &n.kind {
            ShellTabKind::View(pr) => pr.typed::<ChanRoute>(),
            _ => None,
        })
        .expect("opened cross-thread ChanRoute");
    assert!(
        matches!(
            opened_chan_route,
            ChanRoute::Thread {
                board_code,
                thread_no: 99000,
                ..
            } if board_code == "v"
        ),
        "Pressing T on a cross-thread inline nested post must navigate to /v/99000, got {opened_chan_route:?}"
    );

    // 5. Board tab with OP preview replies: stepping into preview reply (`J`) and pressing `T` opens the thread tab!
    let board_route = parse_plugin_route(&mut core, "https://boards.4chan.org/g/");
    let board_tid = add_plugin_tab(&mut core, wid, None, "/g/ - Board", board_route, true);
    let board_idx: IndexPage = serde_json::from_value(serde_json::json!({
        "threads": [
            {
                "posts": [
                    { "no": 75001, "resto": 0, "sub": "Board Thread", "com": "OP 75001", "time": 1_750_030_001 },
                    { "no": 75009, "resto": 75001, "com": "Preview reply 75009", "time": 1_750_030_009 }
                ]
            }
        ]
    }))
    .expect("deserialize IndexPage");
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        CHAN_PLUGIN_ID,
        ChanMessage::prepared_board(&repo, false, board_tid, "g", 1, Ok(board_idx)),
    )));
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("J", DomainKeyCode::KeyJ).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(board_tid))
            .and_then(|s| s.focused_nested_path().map(|p| p.to_vec())),
        Some(vec![75001, 75009])
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("T", DomainKeyCode::KeyT).with_shift(),
        is_input_focused: false,
    });
    let active_after_board = core
        .workspace()
        .window(wid)
        .and_then(|w| w.active_tab_id())
        .expect("active tab after board preview T");
    assert_ne!(active_after_board, board_tid);
    let opened_board_thread = core
        .workspace()
        .window(wid)
        .and_then(|w| w.tab_tree().get_node(active_after_board))
        .and_then(|n| match &n.kind {
            ShellTabKind::View(pr) => pr.typed::<ChanRoute>(),
            _ => None,
        })
        .expect("opened thread from board preview");
    assert!(
        matches!(
            opened_board_thread,
            ChanRoute::Thread {
                board_code,
                thread_no: 75001,
                ..
            } if board_code == "g"
        ),
        "Pressing T on a Board preview reply must open /g/75001, got {opened_board_thread:?}"
    );
}

#[tokio::test]
async fn test_x_jump_to_focused_nested_post_and_jump_back_restores_nested_path_and_scroll_y() {
    use scry_plugin_x::model::post::XNestedPath;
    use scry_plugin_x::{TimelineData, XRoute};

    let (_sandbox, mut core) =
        ShellCore::sandboxed("x_jump_to_focused_nested_post", build_all_plugins_router());
    let _ = core.settle().await;
    let wid = core.workspace().focused_id().expect("window");

    let x_route = parse_plugin_route(&mut core, "https://x.com/alice/status/82000");
    let x_tid = add_plugin_tab(&mut core, wid, None, "@alice #82000", x_route, true);

    let conv = ConversationThreadData {
        focal_status_id: 82000,
        ancestors: Vec::new(),
        focal_post: Some(make_x_post(
            82000,
            "alice",
            "Focal post 82000",
            1_750_050_000,
            None,
            0,
        )),
        replies: vec![
            (
                make_x_post(82001, "bob", "Reply 82001", 1_750_050_100, Some(82000), 0),
                0,
            ),
            (
                make_x_post(
                    82002,
                    "carol",
                    "Reply 82002",
                    1_750_050_200,
                    Some(82000),
                    0,
                ),
                0,
            ),
        ],
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    };
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: x_tid,
            status_id: 82000,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: conv,
                auth_recovery: None,
            })),
        },
    )));

    // 1. Pressing `T` when `sub_focus` is `None` is a clean no-op
    let noop_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("T", DomainKeyCode::KeyT).with_shift(),
        is_input_focused: false,
    });
    assert!(noop_fx.scroll_intents.is_empty());
    assert_eq!(
        core.router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| (s.stream.focused_idx, s.stream.sub_focus)),
        Some((0, None))
    );

    // 2. Open inline nested replies (`c`), step into `#82002` (`J` twice), set `scroll_y = 264.25`, press `T`
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("c", DomainKeyCode::KeyC),
        is_input_focused: false,
    });
    for _ in 0..2 {
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("J", DomainKeyCode::KeyJ).with_shift(),
            is_input_focused: false,
        });
    }
    if let Some(tabs) = core.router_mut().plugin_tabs_mut::<XPlugin>(X_PLUGIN_ID)
        && let Some(t) = tabs.get_mut(x_tid)
    {
        t.stream.scroll_y = 264.25;
    }
    let expected_nested_sub = XSubKey::NestedPost {
        path: XNestedPath::from_slice(&[82000, 82002]).expect("path"),
        media_tile: None,
    };
    assert_eq!(
        core.router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .and_then(|s| s.stream.sub_focus),
        Some(expected_nested_sub)
    );

    let jump_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("T", DomainKeyCode::KeyT).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        core.workspace().window(wid).and_then(|w| w.active_tab_id()),
        Some(x_tid),
        "Pressing T when target nested post exists in current X stream must jump in-place without opening a new tab"
    );
    assert_eq!(
        core.router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| (s.stream.focused_idx, s.stream.sub_focus)),
        Some((2, None)),
        "Pressing T must move root focus to #82002 (idx 2) and clear sub_focus"
    );
    assert!(
        jump_fx
            .scroll_intents
            .iter()
            .flat_map(|(_, list)| list.iter())
            .any(|si| matches!(
                si.op,
                ScrollOp::AlignItem {
                    item_key: 82002,
                    sub_path: None,
                    ..
                }
            )),
        "Pressing T must emit ScrollOp::AlignItem for root card #82002, got {:?}",
        jump_fx.scroll_intents
    );

    // 3. Simulate viewport scroll at #82002 (`scroll_y = 780.0`), then press `Ctrl+o` (`JumpBack`)
    if let Some(tabs) = core.router_mut().plugin_tabs_mut::<XPlugin>(X_PLUGIN_ID)
        && let Some(t) = tabs.get_mut(x_tid)
    {
        t.stream.scroll_y = 780.0;
    }
    let back_fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| (s.stream.focused_idx, s.stream.sub_focus, s.stream.scroll_y)),
        Some((0, Some(expected_nested_sub), 264.25)),
        "Ctrl+o after T must restore root idx 0, exact XSubKey::NestedPost, and scroll_y 264.25"
    );
    assert!(
        back_fx
            .scroll_intents
            .iter()
            .flat_map(|(_, list)| list.iter())
            .any(|si| matches!(si.op, ScrollOp::ScrollToY(y) if (y - 264.25).abs() < 0.01)),
        "Ctrl+o must emit ScrollOp::ScrollToY(264.25), got {:?}",
        back_fx.scroll_intents
    );

    // 4. Keep `o` / `Enter` (`STREAM_ACTION_ACTIVATE`) behavior completely unchanged (opens child ConversationThread)
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO),
        is_input_focused: false,
    });
    let active_after_o = core
        .workspace()
        .window(wid)
        .and_then(|w| w.active_tab_id())
        .expect("active tab after o");
    assert_ne!(
        active_after_o, x_tid,
        "STREAM_ACTION_ACTIVATE ('o' / Enter) on nested reply must still open child ConversationThread tab"
    );

    // 5. Timeline tab where inline-fetched reply `#89555` is NOT a root card in the stream: `T` opens child ConversationThread
    let tl_route = parse_plugin_route(&mut core, "https://x.com/home");
    let tl_tid = add_plugin_tab(&mut core, wid, None, "X Home", tl_route, true);
    if let Some(tabs) = core.router_mut().plugin_tabs_mut::<XPlugin>(X_PLUGIN_ID)
        && let Some(t) = tabs.get_mut(tl_tid)
    {
        t.set_timeline(Some(TimelineData {
            posts: vec![make_x_post(
                89000,
                "dana",
                "Timeline root 89000",
                1_750_060_000,
                None,
                0,
            )],
            trends: Vec::new(),
            top_cursor: None,
            bottom_cursor: None,
            resolved_location_name: None,
        }));
        t.insert_inline_resolved_post(
            89555,
            make_x_post(
                89555,
                "erin",
                "Inline fetched reply 89555",
                1_750_060_100,
                Some(89000),
                0,
            ),
        );
        let _ = t.stream.reply_tree.expand_targets(vec![89000], [89555]);
        t.stream.sub_focus = Some(XSubKey::NestedPost {
            path: XNestedPath::from_slice(&[89000, 89555]).expect("path"),
            media_tile: None,
        });
    }
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("T", DomainKeyCode::KeyT).with_shift(),
        is_input_focused: false,
    });
    let active_after_tl_t = core
        .workspace()
        .window(wid)
        .and_then(|w| w.active_tab_id())
        .expect("active tab after timeline T");
    assert_ne!(active_after_tl_t, tl_tid);
    let opened_x_route = core
        .workspace()
        .window(wid)
        .and_then(|w| w.tab_tree().get_node(active_after_tl_t))
        .and_then(|n| match &n.kind {
            ShellTabKind::View(pr) => pr.typed::<XRoute>(),
            _ => None,
        })
        .expect("opened XRoute");
    assert!(
        matches!(
            opened_x_route,
            XRoute::ConversationThread {
                status_id: 89555,
                author_hint: Some(h),
            } if h == "erin"
        ),
        "Pressing T when target_status_id is not a root card in the stream must open child ConversationThread, got {opened_x_route:?}"
    );

    // 6. `XSubKey::QuotedPost(82001)` on `x_tid`: pressing `T` jumps inline to root card `#82001` and `Ctrl+o` restores `QuotedPost(82001)`!
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: x_tid,
    });
    if let Some(tabs) = core.router_mut().plugin_tabs_mut::<XPlugin>(X_PLUGIN_ID)
        && let Some(t) = tabs.get_mut(x_tid)
    {
        let _ = t.stream.set_focus(0, Some(XSubKey::QuotedPost(82001)));
        t.stream.scroll_y = 112.0;
    }
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("T", DomainKeyCode::KeyT).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| (s.stream.focused_idx, s.stream.sub_focus)),
        Some((1, None)),
        "Pressing T on QuotedPost(82001) must focus root card #82001 (idx 1) and clear sub_focus"
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| (s.stream.focused_idx, s.stream.sub_focus, s.stream.scroll_y)),
        Some((0, Some(XSubKey::QuotedPost(82001)), 112.0)),
        "Ctrl+o after QuotedPost jump must restore idx 0, QuotedPost(82001), and scroll_y 112.0"
    );
}

#[tokio::test]
async fn test_shared_keybind_rebind_and_dispatch_across_reddit_rss_and_five_plugin_unified_feed() {
    use scry_core::STREAM_ACTION_TOGGLE_SELECTION;

    let (_sandbox, mut core) =
        ShellCore::sandboxed("cross_plugin_reddit_rss_keybinds", build_all_plugins_router());
    let _ = core.settle().await;
    let wid = core.workspace().focused_id().expect("primary window");

    // 1. Create a UnifiedFeed container holding Chan, X, Reddit, RSS, and Notes child tabs
    let container_id = {
        let before: HashSet<TabId> = core
            .workspace()
            .window(wid)
            .expect("win")
            .tab_tree()
            .nodes
            .keys()
            .copied()
            .collect();
        let _ = core.dispatch(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::AddContainer {
                parent_id: None,
                title: "Five-Plugin Stream".to_string(),
                select: false,
            },
        });
        core.workspace()
            .window(wid)
            .expect("win")
            .tab_tree()
            .nodes
            .keys()
            .copied()
            .find(|id| !before.contains(id))
            .expect("container id")
    };
    let _ = core.dispatch(ShellAction::SetContainerViewMode {
        container_id,
        mode: ContainerViewMode::UnifiedFeed,
    });

    let reddit_route =
        parse_plugin_route(&mut core, "https://www.reddit.com/r/rust/comments/rk1/slug/");
    let rss_url = "https://feeds.example.test/keybinds.xml";
    let rss_route = parse_plugin_route(&mut core, &format!("rss:{rss_url}"));

    let reddit_tid = add_plugin_tab(
        &mut core,
        wid,
        Some(container_id),
        "r/rust #rk1",
        reddit_route,
        false,
    );
    let rss_tid = add_plugin_tab(
        &mut core,
        wid,
        Some(container_id),
        "RSS Feed",
        rss_route,
        false,
    );

    // Hydrate Reddit thread (OP + 2 comments)
    let reddit_tree = RedditCommentTree {
        submission: RedditSubmission {
            id: "rk1".to_string(),
            fullname: "t3_rk1".to_string(),
            subreddit: "rust".to_string(),
            author: "ferris".to_string(),
            title: "Reddit SharedKeybind Thread".to_string(),
            selftext: "OP body".to_string(),
            permalink: "/r/rust/comments/rk1/slug/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/rk1/slug/".to_string(),
            domain: "self.rust".to_string(),
            score: 50,
            num_comments: 2,
            created_utc: 1_750_001_000,
            flair_text: None,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: RedditMediaKind::SelfText,
            crosspost: None,
        },
        roots: vec![
            RedditCommentNode::Comment {
                comment: RedditComment {
                    id: "rc1".to_string(),
                    fullname: "t1_rc1".to_string(),
                    parent_id: "t3_rk1".to_string(),
                    author: "alice".to_string(),
                    body: "First comment".to_string(),
                    score: 12,
                    created_utc: 1_750_001_100,
                    depth: 0,
                    is_submitter: false,
                    stickied: false,
                    distinguished: None,
                    author_flair: None,
                    permalink: "/r/rust/comments/rk1/slug/rc1/".to_string(),
                    inline_media: Vec::new(),
                },
                replies: Vec::new(),
            },
            RedditCommentNode::Comment {
                comment: RedditComment {
                    id: "rc2".to_string(),
                    fullname: "t1_rc2".to_string(),
                    parent_id: "t3_rk1".to_string(),
                    author: "bob".to_string(),
                    body: "Second comment".to_string(),
                    score: 7,
                    created_utc: 1_750_001_200,
                    depth: 0,
                    is_submitter: false,
                    stickied: false,
                    distinguished: None,
                    author_flair: None,
                    permalink: "/r/rust/comments/rk1/slug/rc2/".to_string(),
                    inline_media: Vec::new(),
                },
                replies: Vec::new(),
            },
        ],
    };
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        REDDIT_PLUGIN_ID,
        RedditMessage::ThreadFetched {
            tab_id: reddit_tid,
            route: RedditRoute::Thread {
                subreddit: "rust".to_string(),
                submission_id: "rk1".to_string(),
                slug: Some("slug".to_string()),
                comment_id: None,
                sort: Some(RedditCommentSort::Best),
            },
            result: Ok(Box::new(reddit_tree)),
        },
    )));

    // Hydrate RSS feed (3 entries)
    let rss_feed = RssFeed {
        url: rss_url.to_string(),
        title: "Keybind Feed".to_string(),
        site_url: None,
        description: None,
        icon_url: None,
        last_fetched_ts: Some(1_750_001_300),
        is_archived: false,
        is_full_media: false,
        etag: None,
        last_modified: None,
    };
    let rss_entries = vec![
        RssEntry {
            key: compute_entry_key(rss_url, "e1"),
            feed_url: rss_url.to_string(),
            entry_id: "e1".to_string(),
            title: "Entry 1".to_string(),
            author: Some("Author".to_string()),
            link: None,
            published_ts: Some(1_750_001_310),
            summary: "Summary 1".to_string(),
            content_text: "Body 1".to_string(),
            media_url: None,
            is_read: false,
        },
        RssEntry {
            key: compute_entry_key(rss_url, "e2"),
            feed_url: rss_url.to_string(),
            entry_id: "e2".to_string(),
            title: "Entry 2".to_string(),
            author: Some("Author".to_string()),
            link: None,
            published_ts: Some(1_750_001_320),
            summary: "Summary 2".to_string(),
            content_text: "Body 2".to_string(),
            media_url: None,
            is_read: false,
        },
        RssEntry {
            key: compute_entry_key(rss_url, "e3"),
            feed_url: rss_url.to_string(),
            entry_id: "e3".to_string(),
            title: "Entry 3".to_string(),
            author: Some("Author".to_string()),
            link: None,
            published_ts: Some(1_750_001_330),
            summary: "Summary 3".to_string(),
            content_text: "Body 3".to_string(),
            media_url: None,
            is_read: false,
        },
    ];
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        RSS_PLUGIN_ID,
        RssMessage::FeedFetched {
            tab_id: rss_tid,
            route: RssRoute::Feed {
                url: rss_url.to_string(),
            },
            result: Box::new(Ok((rss_feed, rss_entries))),
        },
    )));

    // 2. Rebind SharedKeybinds (`stream_next` -> `Ctrl+j`, `stream_top` -> `g g`, `toggle_stream_selection` -> `Alt+m`)
    for (action_id, raw_csv) in [
        (STREAM_ACTION_NEXT, "Ctrl+j"),
        (STREAM_ACTION_TOP, "g g"),
        (STREAM_ACTION_TOGGLE_SELECTION, "Alt+m"),
    ] {
        let target = KeybindDraftKey::Stream(action_id.to_string());
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::UpdateKeybindDraft {
                target: target.clone(),
                raw_csv: raw_csv.to_string(),
            },
            false,
        )));
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitKeybindDraft(target),
            false,
        )));
    }

    // 3. RedditPlugin obeys rebound `Ctrl+j`, `Alt+m`, `g g`, plus Reddit-unique `v`
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: reddit_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("v", DomainKeyCode::KeyV),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<RedditPlugin>(REDDIT_PLUGIN_ID)
            .and_then(|t| t.get(reddit_tid))
            .and_then(|s| s.thread_view_mode),
        Some(RedditThreadViewMode::Threaded),
        "Reddit-unique 'v' must toggle thread view mode from default Flat to Threaded"
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ).with_ctrl(),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("m", DomainKeyCode::KeyM).with_alt(),
        is_input_focused: false,
    });
    {
        let st = core
            .router()
            .plugin_tabs::<RedditPlugin>(REDDIT_PLUGIN_ID)
            .and_then(|t| t.get(reddit_tid))
            .expect("reddit state");
        assert_eq!(st.stream.focused_idx, 1);
        assert_eq!(st.stream.selected_count(), 1);
    }
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<RedditPlugin>(REDDIT_PLUGIN_ID)
            .and_then(|t| t.get(reddit_tid))
            .map(|s| s.stream.focused_idx),
        Some(0)
    );

    // 4. RssPlugin obeys rebound `Ctrl+j`, `Alt+m`, `g g`, plus RSS-unique `m` and `u`
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: rss_tid,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ).with_ctrl(),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("m", DomainKeyCode::KeyM).with_alt(),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("U", DomainKeyCode::KeyU).with_shift(),
        is_input_focused: false,
    });
    {
        let st = core
            .router()
            .plugin_tabs::<RssPlugin>(RSS_PLUGIN_ID)
            .and_then(|t| t.get(rss_tid))
            .expect("rss state");
        assert_eq!(st.stream.focused_idx, 1);
        assert_eq!(st.stream.selected_count(), 1);
        assert!(st.unread_only, "RSS-unique 'U' must toggle unread_only");
    }
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<RssPlugin>(RSS_PLUGIN_ID)
            .and_then(|t| t.get(rss_tid))
            .map(|s| s.stream.focused_idx),
        Some(0)
    );

    // 5. UnifiedFeed container containing Reddit + RSS items obeys rebound `Ctrl+j` and `g g`
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: container_id,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(
        core.unified_feed_stream(container_id).map(|s| s.focused_idx),
        Some(1)
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        core.unified_feed_stream(container_id).map(|s| s.focused_idx),
        Some(0)
    );
}

#[tokio::test]
async fn test_count_prefix_end_to_end_groups_1_to_3_escape_cancel_and_design_b2_copy_url() {
    let (_sandbox, mut core) =
        ShellCore::sandboxed("count_prefix_e2e", build_all_plugins_router());
    let _ = core.settle().await;
    let wid = core.workspace().focused_id().expect("primary window");

    // Open an RSS feed tab with 10 entries
    let feed_url = "https://example.test/count_prefix_feed.xml";
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(wid),
        url: Some(format!("rss:{feed_url}")),
    });
    let rss_tid = core
        .workspace()
        .window(wid)
        .and_then(|w| w.active_tab_id())
        .expect("rss tab");
    let feed = RssFeed {
        url: feed_url.to_string(),
        title: "Count Prefix Feed".to_string(),
        site_url: None,
        description: None,
        icon_url: None,
        last_fetched_ts: Some(1_750_002_000),
        is_archived: false,
        is_full_media: false,
        etag: None,
        last_modified: None,
    };
    let entries: Vec<RssEntry> = (0..10i64)
        .map(|i| RssEntry {
            key: compute_entry_key(feed_url, &format!("e{i}")),
            feed_url: feed_url.to_string(),
            entry_id: format!("e{i}"),
            title: format!("Entry #{i}"),
            author: Some("Author".to_string()),
            link: Some(format!("https://example.test/post/{i}")),
            published_ts: Some(1_750_002_000 + i),
            summary: format!("Summary #{i}"),
            content_text: format!("Body #{i}"),
            media_url: None,
            is_read: false,
        })
        .collect();
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        RSS_PLUGIN_ID,
        RssMessage::FeedFetched {
            tab_id: rss_tid,
            route: RssRoute::Feed {
                url: feed_url.to_string(),
            },
            result: Box::new(Ok((feed, entries))),
        },
    )));

    // Pending count prefix HUD + Escape cancel
    let fx_digit = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("4", DomainKeyCode::Digit4),
        is_input_focused: false,
    });
    assert!(fx_digit.key_consumed);
    assert_eq!(core.pending_count_prefix(), Some(4));
    assert!(core.has_pending_key_sequence());

    let fx_esc = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(fx_esc.key_consumed);
    assert_eq!(core.pending_count_prefix(), None);

    // Group 1: `7G` jumps to 1-based item #7 (index 6)
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("7", DomainKeyCode::Digit7),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("G", DomainKeyCode::KeyG).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(core.pending_count_prefix(), None);
    assert_eq!(
        core.router()
            .plugin_tabs::<RssPlugin>(RSS_PLUGIN_ID)
            .and_then(|t| t.get(rss_tid))
            .map(|s| s.stream.focused_idx),
        Some(6)
    );

    // Group 2: `3k` steps back 3 entries (6 -> 3), `2j` steps forward 2 entries (3 -> 5)
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("3", DomainKeyCode::Digit3),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("k", DomainKeyCode::KeyK),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<RssPlugin>(RSS_PLUGIN_ID)
            .and_then(|t| t.get(rss_tid))
            .map(|s| s.stream.focused_idx),
        Some(3)
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("2", DomainKeyCode::Digit2),
        is_input_focused: false,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<RssPlugin>(RSS_PLUGIN_ID)
            .and_then(|t| t.get(rss_tid))
            .map(|s| s.stream.focused_idx),
        Some(5)
    );

    // Design B2: `Alt+y` copies canonical entry URL (`https://example.test/post/5`)
    let fx_url = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("y", DomainKeyCode::KeyY).with_alt(),
        is_input_focused: false,
    });
    assert_eq!(
        fx_url.clipboard_writes.first(),
        Some(&scry_runtime::ClipboardPayload::Text(
            "https://example.test/post/5".to_string()
        ))
    );
}

#[test]
fn test_tab_jump_list_ctrl_shift_o_i_count_prefix_and_ctrl_6_ping_pong_in_shell_core() {
    let (_sandbox, mut core) =
        ShellCore::sandboxed("tab_jump_list_shell_core", build_all_plugins_router());
    let wid = core.workspace().focused_id().expect("focused window");

    let t1 = core
        .workspace()
        .window(wid)
        .and_then(|w| w.active_tab_id())
        .expect("initial tab");
    let r2 = parse_plugin_route(&mut core, "https://x.com/home");
    let t2 = add_plugin_tab(&mut core, wid, Some(t1), "Tab 2", r2, true);
    let r3 = parse_plugin_route(&mut core, "rss://subscriptions");
    let t3 = add_plugin_tab(&mut core, wid, Some(t1), "Tab 3", r3, true);
    assert_eq!(core.workspace().window(wid).and_then(|w| w.active_tab_id()), Some(t3));

    // Collapse t1 so t2 and t3 are inside a collapsed branch, then test `2 Ctrl+Shift+o` -> t1
    let _ = core.dispatch(ShellAction::ModifyTab {
        window_id: wid,
        op: TabModifyOp::SetCollapsed {
            tab_id: t1,
            collapsed: true,
        },
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("2", DomainKeyCode::Digit2),
        is_input_focused: false,
    });
    let fx_back = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("O", DomainKeyCode::KeyO)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert!(fx_back.key_consumed);
    assert_eq!(core.workspace().window(wid).and_then(|w| w.active_tab_id()), Some(t1));

    // `Ctrl+Shift+i` even while text input is focused -> steps forward to t2 & auto-expands t1!
    let fx_fwd = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("I", DomainKeyCode::KeyI)
            .with_ctrl()
            .with_shift(),
        is_input_focused: true,
    });
    assert!(fx_fwd.key_consumed);
    assert_eq!(core.workspace().window(wid).and_then(|w| w.active_tab_id()), Some(t2));
    assert!(
        !core
            .workspace()
            .get_tab(t1)
            .expect("t1")
            .is_collapsed,
        "Ctrl+Shift+i into collapsed child t2 must expand ancestor t1"
    );

    // `Ctrl+6` even while text input is focused -> ping-pongs t2 <-> t1
    let fx_last = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("6", DomainKeyCode::Digit6).with_ctrl(),
        is_input_focused: true,
    });
    assert!(fx_last.key_consumed);
    assert_eq!(core.workspace().window(wid).and_then(|w| w.active_tab_id()), Some(t1));
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("6", DomainKeyCode::Digit6).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(core.workspace().window(wid).and_then(|w| w.active_tab_id()), Some(t2));
}

#[tokio::test]
async fn test_chan_hint_mode_second_activation_after_quote_jump() {
    let (_sandbox, mut core) =
        ShellCore::sandboxed("chan_hint_second_activation", build_all_plugins_router());
    let _ = core.settle().await;
    let wid = core.workspace().focused_id().expect("window");

    let chan_route = parse_plugin_route(&mut core, "https://boards.4chan.org/g/thread/72001");
    let chan_tid = add_plugin_tab(&mut core, wid, None, "/g/ - #72001", chan_route, true);
    let repo = core
        .router()
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();

    let chan_thread = Thread::new(vec![
        Post {
            no: 72001,
            resto: 0,
            sub: Some("Hint Repro Thread".to_string()),
            com: Some("OP body https://example.com/op".to_string()),
            time: 1_750_020_100,
            ..Default::default()
        },
        Post {
            no: 72002,
            resto: 72001,
            com: Some("<a href=\"#p72001\" class=\"quotelink\">&gt;&gt;72001</a><br>First reply".to_string()),
            time: 1_750_020_200,
            ..Default::default()
        },
        Post {
            no: 72003,
            resto: 72001,
            com: Some("<a href=\"#p72002\" class=\"quotelink\">&gt;&gt;72002</a><br>Second reply".to_string()),
            time: 1_750_020_300,
            ..Default::default()
        },
    ]);
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        CHAN_PLUGIN_ID,
        ChanMessage::prepared_thread(&repo, false, chan_tid, "g", 72001, false, Ok(chan_thread)),
    )));

    // 1st activation via ';'
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char(";", DomainKeyCode::Other),
        is_input_focused: false,
    });
    assert!(core.hint_mode().active, "1st HintMode activation should succeed");
    let quote_target = core
        .hint_mode()
        .targets
        .iter()
        .find(|t| t.id.starts_with("chan:span:72002:"))
        .expect("quote target on #72002")
        .clone();

    // Jump to quote (plain activation -> inline nest)
    for ch in quote_target.label.chars() {
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char(ch.to_string(), DomainKeyCode::Other),
            is_input_focused: false,
        });
    }
    assert!(!core.hint_mode().active, "HintMode should close after activation");

    // 2nd activation via ';'
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char(";", DomainKeyCode::Other),
        is_input_focused: false,
    });
    assert!(
        core.hint_mode().active,
        "2nd HintMode activation after quote nest should succeed (active_modal={:?})",
        core.active_modal()
    );
    assert!(
        !core.hint_mode().targets.is_empty(),
        "2nd HintMode activation should have visible targets"
    );

    // Jump to quote with Shift (secondary -> jump to post)
    let quote_target_2 = core
        .hint_mode()
        .targets
        .iter()
        .find(|t| t.id.starts_with("chan:span:72003:"))
        .expect("quote target on #72003")
        .clone();
    let chars: Vec<char> = quote_target_2.label.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        let mut inp = KeyPressInput::char(ch.to_string(), DomainKeyCode::Other);
        if i + 1 == chars.len() {
            inp = inp.with_shift();
        }
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: inp,
            is_input_focused: false,
        });
    }
    assert!(!core.hint_mode().active, "HintMode should close after Shift jump");

    // Simulate viewport scrolling down after Shift quote jump to a lower post (tall posts ~350px each)
    if let Some(s) = core
        .router_mut()
        .plugin_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get_mut(chan_tid))
    {
        s.set_scroll_y(900.0);
    }

    // 3rd activation via ';'
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char(";", DomainKeyCode::Other),
        is_input_focused: false,
    });
    assert!(
        core.hint_mode().active,
        "3rd HintMode activation after Shift quote jump should succeed (active_modal={:?})",
        core.active_modal()
    );
}

#[test]
fn test_tab_selection_and_promote_children_keybinds_and_sidebar_models_in_shell_core() {
    let (_sandbox, mut core) =
        ShellCore::sandboxed("tab_selection_shell_core", build_all_plugins_router());
    let wid = core.workspace().focused_id().expect("focused window");

    let t1 = core
        .workspace()
        .window(wid)
        .and_then(|w| w.active_tab_id())
        .expect("initial tab");
    let r2 = parse_plugin_route(&mut core, "https://x.com/home");
    let t2 = add_plugin_tab(&mut core, wid, None, "Tab 2", r2, false);
    let r3 = parse_plugin_route(&mut core, "rss://subscriptions");
    let t3 = add_plugin_tab(&mut core, wid, Some(t2), "Tab 3", r3, false);
    let r4 = parse_plugin_route(&mut core, "https://www.reddit.com/r/rust");
    let t4 = add_plugin_tab(&mut core, wid, Some(t2), "Tab 4", r4, false);

    // 1. Ctrl+Alt+j steps active tab from t1 -> t2 without clearing selection
    let fx_next = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    assert!(fx_next.key_consumed);
    assert_eq!(core.workspace().window(wid).and_then(|w| w.active_tab_id()), Some(t2));

    // 2. Ctrl+Alt+[ promotes t2's direct children [t3, t4] to root after t2
    let fx_promote = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::char("[", DomainKeyCode::BracketLeft)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    assert!(fx_promote.key_consumed);
    {
        let tree = core.workspace().window(wid).expect("win").tab_tree();
        assert!(tree.nodes[&t2].children.is_empty());
        assert_eq!(tree.root_tabs, vec![t1, t2, t3, t4]);
    }

    // 3. Non-contiguous keyboard toggle: Ctrl+Alt+Shift+Space selects t2; Ctrl+Alt+j twice steps
    //    to t4 preserving t2 in selection; Ctrl+Alt+Shift+Space toggles t4 -> {t2, t4}.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::named(DomainNamedKey::Space, DomainKeyCode::Space)
            .with_ctrl()
            .with_alt()
            .with_shift(),
        is_input_focused: false,
    });
    for _ in 0..2 {
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ)
                .with_ctrl()
                .with_alt(),
            is_input_focused: false,
        });
    }
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::named(DomainNamedKey::Space, DomainKeyCode::Space)
            .with_ctrl()
            .with_alt()
            .with_shift(),
        is_input_focused: false,
    });
    {
        let tree = core.workspace().window(wid).expect("win").tab_tree();
        assert_eq!(tree.active_tab_id, Some(t4));
        assert_eq!(tree.selected_tab_count(), 2);
        assert!(tree.is_tab_selected(t2) && tree.is_tab_selected(t4));
        assert!(!tree.is_tab_selected(t3));
    }

    // 4. Contiguous keyboard extend: Escape clears, step up to t2, then Ctrl+Alt+Shift+j twice -> {t2, t3, t4}
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    for _ in 0..2 {
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("k", DomainKeyCode::KeyK)
                .with_ctrl()
                .with_alt(),
            is_input_focused: false,
        });
    }
    for _ in 0..2 {
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("J", DomainKeyCode::KeyJ)
                .with_ctrl()
                .with_alt()
                .with_shift(),
            is_input_focused: false,
        });
    }
    {
        let tree = core.workspace().window(wid).expect("win").tab_tree();
        assert_eq!(tree.active_tab_id, Some(t4));
        assert!(tree.is_tab_selected(t2) && tree.is_tab_selected(t3) && tree.is_tab_selected(t4));
    }

    // 5. SidebarViewModel and SidebarContextMenuModel reflect multi-selection
    let sb = core.sidebar_view_model(wid).expect("sidebar model");
    assert_eq!(sb.selected_tab_count, 3);
    assert!(sb.rows.iter().any(|r| r.id == t2 && r.is_selected));
    assert!(sb.rows.iter().any(|r| r.id == t1 && !r.is_selected));
    let ctx_batch = core.tab_context_menu_model(wid, t2).expect("batch ctx");
    assert_eq!(ctx_batch.selected_count, 3);
    let ctx_single = core.tab_context_menu_model(wid, t1).expect("single ctx");
    assert_eq!(ctx_single.selected_count, 0);

    // 6. Escape clears TabSelection
    let fx_esc = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(fx_esc.key_consumed);
    assert!(!core.workspace().window(wid).expect("win").tab_tree().has_tab_selection());
}
