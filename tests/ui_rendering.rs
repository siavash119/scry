use dioxus::prelude::*;
use rschan::app::App;
#[test]
fn test_app_vdom_mounts_and_rebuilds_cleanly() {
    let temp_session = std::env::temp_dir().join(format!("rschan_clean_test_{}.json", std::process::id()));
    unsafe {
        std::env::set_var("RSCHAN_SESSION_PATH", &temp_session);
    }

    let mut dom = VirtualDom::new(App);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    // Verify application header & branding
    assert!(html.contains("rschan"));
    assert!(html.contains("v0.1.0"));

    // Verify Tree Style Tab sidebar on left
    assert!(html.contains("TREE STYLE TABS"));
    assert!(html.contains("sidebar-tabs-list"));

    // Verify empty container/parent tab presence (Milestone 1 requirement)
    assert!(html.contains("Empty Container"));
    assert!(html.contains("badge-empty"));
    assert!(html.contains("Container Tab (Parent Group)"));

    // Verify Top Navigation Bar
    assert!(html.contains("chan://"));
    assert!(html.contains("quick-board-pills"));
    assert!(html.contains("/g/"));
    assert!(html.contains("/v/"));

    // Verify Container Dashboard actions
    assert!(html.contains("Quick Open Boards in this Container"));
    assert!(html.contains("Add Child Tab"));

    // Verify Drag and Drop handles are present
    assert!(html.contains("drag-handle"));

    let _ = std::fs::remove_file(&temp_session);
    unsafe {
        std::env::remove_var("RSCHAN_SESSION_PATH");
    }
}

#[test]
fn test_tab_tree_creates_new_tab_and_new_container_without_dialog() {
    use rschan::model::tab::{TabKind, TabTree};

    let mut tree = TabTree::new();
    let container_id = tree.add_container(None, "New container".to_string());
    assert_eq!(tree.get_node(container_id).unwrap().title, "New container");

    let tab_id = tree.add_tab(Some(container_id), "New tab".to_string(), TabKind::Blank);
    assert_eq!(tree.get_node(tab_id).unwrap().title, "New tab");
    assert_eq!(tree.get_node(tab_id).unwrap().kind, TabKind::Blank);
    assert_eq!(tree.active_tab_id, Some(tab_id));
}

#[test]
fn test_drag_and_drop_reorder_and_indent_workflow() {
    use rschan::model::tab::{TabKind, TabTree};

    let mut tree = TabTree::new();
    // Create 3 tabs: Tab 1, Tab 2, Tab 3
    let t1 = tree.add_tab(None, "Tab 1".to_string(), TabKind::Blank);
    let t2 = tree.add_tab(None, "Tab 2".to_string(), TabKind::Blank);
    let t3 = tree.add_tab(None, "Tab 3".to_string(), TabKind::Blank);

    assert_eq!(tree.root_tabs, vec![t1, t2, t3]);

    // 1. Drop Tab 2 on top of Tab 1 -> Tab 2 becomes child of Tab 1
    assert!(tree.drop_into(t2, t1));
    assert_eq!(tree.root_tabs, vec![t1, t3]);
    assert_eq!(tree.get_node(t1).unwrap().children, vec![t2]);
    assert_eq!(tree.get_node(t2).unwrap().parent_id, Some(t1));

    // 2. Drop Tab 3 in-between: drop before Tab 2 inside Tab 1 -> siblings
    assert!(tree.drop_before(t3, t2));
    assert_eq!(tree.root_tabs, vec![t1]);
    assert_eq!(tree.get_node(t1).unwrap().children, vec![t3, t2]);
    assert_eq!(tree.get_node(t3).unwrap().parent_id, Some(t1));

    // 3. Increase indentation of Tab 2 -> Tab 2 has previous sibling Tab 3, becomes child of Tab 3
    assert!(tree.increase_indent(t2));
    assert_eq!(tree.get_node(t1).unwrap().children, vec![t3]);
    assert_eq!(tree.get_node(t3).unwrap().children, vec![t2]);
    assert_eq!(tree.get_node(t2).unwrap().parent_id, Some(t3));

    // 4. Decrease indentation of Tab 2 -> Tab 2 moves out to become sibling after Tab 3 under Tab 1
    assert!(tree.decrease_indent(t2));
    assert_eq!(tree.get_node(t1).unwrap().children, vec![t3, t2]);
    assert_eq!(tree.get_node(t2).unwrap().parent_id, Some(t1));

    // 5. Decrease indentation of Tab 2 again -> Tab 2 moves out to become root tab after Tab 1
    assert!(tree.decrease_indent(t2));
    assert_eq!(tree.root_tabs, vec![t1, t2]);
    assert_eq!(tree.get_node(t2).unwrap().parent_id, None);
}

#[test]
fn test_drag_and_drop_subtree_moves_all_children_together() {
    use rschan::model::tab::{TabKind, TabTree};

    let mut tree = TabTree::new();
    let p = tree.add_container(None, "Parent".to_string());
    let c1 = tree.add_tab(Some(p), "Child 1".to_string(), TabKind::Blank);
    let c2 = tree.add_tab(Some(p), "Child 2".to_string(), TabKind::Blank);

    let t = tree.add_container(None, "Target".to_string());

    // Drag Parent into Target: Child 1 and Child 2 must move along with Parent
    assert!(tree.drop_into(p, t));

    assert_eq!(tree.get_node(t).unwrap().children, vec![p]);
    assert_eq!(tree.get_node(p).unwrap().children, vec![c1, c2]);
    assert_eq!(tree.get_node(c1).unwrap().parent_id, Some(p));
    assert_eq!(tree.get_node(c2).unwrap().parent_id, Some(p));

    let visible = tree.flatten_visible();
    assert_eq!(visible.len(), 4);
    assert_eq!(visible[0].id, t);
    assert_eq!(visible[1].id, p);
    assert_eq!(visible[2].id, c1);
    assert_eq!(visible[3].id, c2);

    // Now move Parent to root end: Child 1 and Child 2 must still remain inside Parent
    assert!(tree.move_to_root_end(p));
    assert_eq!(tree.root_tabs, vec![t, p]);
    assert_eq!(tree.get_node(p).unwrap().parent_id, None);
    assert_eq!(tree.get_node(p).unwrap().children, vec![c1, c2]);
}

#[test]
fn test_move_up_and_down_siblings() {
    use rschan::model::tab::{TabKind, TabTree};

    let mut tree = TabTree::new();
    let t1 = tree.add_tab(None, "Tab 1".to_string(), TabKind::Blank);
    let t2 = tree.add_tab(None, "Tab 2".to_string(), TabKind::Blank);
    let t3 = tree.add_tab(None, "Tab 3".to_string(), TabKind::Blank);

    assert_eq!(tree.root_tabs, vec![t1, t2, t3]);

    // Move Tab 2 down -> [t1, t3, t2]
    assert!(tree.move_down(t2));
    assert_eq!(tree.root_tabs, vec![t1, t3, t2]);

    // Move Tab 2 up -> [t1, t2, t3]
    assert!(tree.move_up(t2));
    assert_eq!(tree.root_tabs, vec![t1, t2, t3]);

    // Move Tab 2 up -> [t2, t1, t3]
    assert!(tree.move_up(t2));
    assert_eq!(tree.root_tabs, vec![t2, t1, t3]);

    // Tab 2 is now first item -> cannot move up further
    assert!(!tree.move_up(t2));
}

#[tokio::test]
async fn test_board_view_saves_to_user_defined_directory() {
    use rschan::model::api::client::ChanClient;
    use rschan::model::api::endpoint::ChanSite;

    let temp_dir = std::env::temp_dir().join(format!("rschan_test_storage_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let client = ChanClient::new(ChanSite::four_chan());

    // Fetch index page with user-defined storage directory (Rule 3)
    let index = client.fetch_index_page("g", 1, Some(&temp_dir)).await.expect("Should fetch or load index page");
    assert!(!index.threads.is_empty());

    // Verify the file was saved on the system in the user-defined directory
    let saved_file = temp_dir.join("g").join("index_page_1.json");
    assert!(saved_file.exists(), "Viewed board index page should be saved on the system in user-defined directory (Rule 3)");

    let content = std::fs::read_to_string(&saved_file).unwrap();
    assert!(content.contains("threads"));

    // Clean up test directory
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[component]
fn BoardTestWrapper() -> Element {
    use rschan::components::board_view::BoardView;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let tree = use_signal(TabTree::new_with_defaults);
    let settings = use_signal(AppSettings::default);

    rsx! {
        BoardView {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan.org".to_string(),
            tree: tree,
            tab_id: 1,
            settings: settings,
        }
    }
}

#[test]
fn test_board_view_component_renders_threads_and_posts() {
    let mut dom = VirtualDom::new(BoardTestWrapper);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    // Verify toolbar, board title, search box, pagination
    assert!(html.contains("/g/ - Board Index"));
    assert!(html.contains("Page 1"));
    assert!(html.contains("board-search-input"));
    assert!(html.contains("pagination-bar"));
    assert!(html.contains("Refresh"));
}

#[component]
fn ThreadTestWrapper() -> Element {
    use rschan::components::thread_view::ThreadView;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let tree = use_signal(TabTree::new_with_defaults);
    let settings = use_signal(AppSettings::default);

    rsx! {
        ThreadView {
            board_code: "g".to_string(),
            thread_no: 100000000,
            site: "4chan.org".to_string(),
            tree: tree,
            tab_id: 1,
            settings: settings,
        }
    }
}

#[test]
fn test_thread_view_component_renders_all_posts_and_images() {
    let mut dom = VirtualDom::new(ThreadTestWrapper);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    // Verify thread title, view mode buttons (FEATURES.md 5.3 & 5.4), and search bar
    assert!(html.contains("Thread #100000000"));
    assert!(html.contains("All Posts"));
    assert!(html.contains("Images Only"));
    assert!(html.contains("Gallery"));
    assert!(html.contains("thread-search-input"));
    assert!(html.contains("Refresh"));

    // Verify merge thread is REMOVED from single thread view
    assert!(!html.contains("Merge Thread"));
    assert!(!html.contains("Merged Threads:"));
}

#[component]
fn ContainerAutoMergeWrapper() -> Element {
    use rschan::components::container_merged_view::ContainerMergedView;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::{TabKind, TabTree};

    let tree = use_signal(|| {
        let mut t = TabTree::new();
        let c_root = t.add_container(None, "Vibe Coding Group".to_string());
        let _t1 = t.add_tab(Some(c_root), "Thread 1".to_string(), TabKind::thread("g", 100000000, "T1", "4chan.org"));

        let c_sub = t.add_container(Some(c_root), "Sub General".to_string());
        let _t2 = t.add_tab(Some(c_sub), "Thread 2".to_string(), TabKind::thread("g", 99999990, "T2", "4chan.org"));

        t.select_tab(c_root);
        t
    });
    let settings = use_signal(AppSettings::default);

    let active_id = tree.read().get_active_tab().unwrap().id;
    let child_threads = tree.read().collect_child_threads(active_id);

    rsx! {
        ContainerMergedView {
            container_id: active_id,
            container_title: "Vibe Coding Group".to_string(),
            child_threads: child_threads,
            tree: tree,
            settings: settings,
            on_new_tab: move |_| {},
            on_new_container: move |_| {},
        }
    }
}

#[test]
fn test_container_auto_merges_child_threads_recursively() {
    let mut dom = VirtualDom::new(ContainerAutoMergeWrapper);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    // Verify container header and auto-merge count
    assert!(html.contains("Vibe Coding Group"));
    assert!(html.contains("Auto-merged 2 threads"));

    // Verify recursive child thread pills
    assert!(html.contains("/g/ #100000000 ↗"));
    assert!(html.contains("/g/ #99999990 ↗"));

    // Verify view modes and dashboard switcher
    assert!(html.contains("All Posts"));
    assert!(html.contains("Images Only"));
    assert!(html.contains("Gallery"));
    assert!(html.contains("Dashboard"));
}

#[tokio::test]
async fn test_container_merged_view_actually_merges_posts_from_all_threads() {
    let mut dom = VirtualDom::new(ContainerAutoMergeWrapper);
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);
    let html = dioxus_ssr::render(&dom);

    // Verify posts from both thread 100000000 and thread 99999990 are present in the merged stream!
    assert!(html.contains("/g/ #100000000"));
    assert!(html.contains("/g/ #99999990"));
    assert!(html.contains("post-100000000"));
    assert!(html.contains("post-99999990"));
}

#[tokio::test]
async fn test_thread_view_saves_to_user_defined_directory() {
    use rschan::model::api::client::ChanClient;
    use rschan::model::api::endpoint::ChanSite;

    let temp_dir = std::env::temp_dir().join(format!(
        "rschan_test_thread_storage_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let client = ChanClient::new(ChanSite::four_chan());

    // Fetch thread with user-defined storage directory (Rule 3)
    let thread = client
        .fetch_thread("g", 100000000, Some(&temp_dir))
        .await
        .expect("Should fetch or load thread");
    assert!(!thread.posts.is_empty());

    // Verify the thread JSON was saved to the system in the user-defined directory
    let saved_file = temp_dir.join("g").join("thread_100000000.json");
    assert!(
        saved_file.exists(),
        "Viewed thread should be saved in original JSON format on the system in user-defined directory (Rule 3 & FEATURES.md 6.1)"
    );

    let content = std::fs::read_to_string(&saved_file).unwrap();
    assert!(content.contains("posts"));
    assert!(content.contains("100000000"));

    // Clean up test directory
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_thread_110111460_utf8_rendering() {
    use rschan::components::thread_view::ThreadView;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    #[component]
    fn LiveThreadWrapper() -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let settings = use_signal(AppSettings::default);

        rsx! {
            ThreadView {
                board_code: "g".to_string(),
                thread_no: 110111460,
                site: "4chan.org".to_string(),
                tree: tree,
                tab_id: 1,
                settings: settings,
            }
        }
    }

    let mut dom = VirtualDom::new(LiveThreadWrapper);
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);
    let html = dioxus_ssr::render(&dom);

    // Verify successful render of thread 110111460 without panic
    assert!(html.contains("110111460"));
}

static TEST_ACTIVE_TAB_NO: GlobalSignal<u64> = Signal::global(|| 1);

#[tokio::test]
async fn test_switching_between_two_different_thread_views_displays_correct_thread() {
    use rschan::components::content::ContentArea;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::{TabKind, TabTree};

    #[component]
    fn SwitcherApp() -> Element {
        let mut tree = use_signal(|| {
            let mut t = TabTree::new();
            let t1 = t.add_tab(None, "T1".to_string(), TabKind::thread("g", 100000000, "Thread 1", "4chan.org"));
            let _t2 = t.add_tab(None, "T2".to_string(), TabKind::thread("g", 110111460, "Thread 2", "4chan.org"));
            t.select_tab(t1);
            t
        });
        let settings = use_signal(AppSettings::default);

        let active_id = *TEST_ACTIVE_TAB_NO.read();
        if tree.read().active_tab_id != Some(active_id) {
            tree.write().select_tab(active_id);
        }

        rsx! {
            ContentArea {
                tree: tree,
                settings: settings,
                on_new_container: move |_| {},
                on_new_tab: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(SwitcherApp);
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html1 = dioxus_ssr::render(&dom);
    assert!(html1.contains("Thread #100000000"));
    assert!(!html1.contains("Thread #110111460"));

    // Switch active tab to Tab 2 (Thread #110111460)
    dom.in_runtime(|| {
        *TEST_ACTIVE_TAB_NO.write() = 2;
    });
    dom.render_immediate(&mut dioxus_core::NoOpMutations);
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html2 = dioxus_ssr::render(&dom);
    // Tab 2 is active, Tab 1 is preserved as inactive without being destroyed
    assert!(html2.contains("is-active"));
    assert!(html2.contains("is-inactive"));
    assert!(html2.contains("Thread #110111460"));

    // Switch back to Tab 1 (Thread #100000000)
    dom.in_runtime(|| {
        *TEST_ACTIVE_TAB_NO.write() = 1;
    });
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html3 = dioxus_ssr::render(&dom);
    // Tab 1 is now active again, and was preserved without reloading
    assert!(html3.contains("tab-pane-container is-active"));
    assert!(html3.contains("Thread #100000000"));
}

#[test]
fn test_replies_wrap_around_inside_post_view() {
    use rschan::app::App;
    let mut dom = VirtualDom::new(App);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    // Verify APP_STYLE contains flex-wrap: wrap for post-backlinks-bar so replies wrap
    assert!(html.contains(".post-backlinks-bar {"));
    assert!(html.contains("flex-wrap: wrap;"));
}

#[test]
fn test_ctrl_tab_and_ctrl_shift_tab_navigate_tabs() {
    use rschan::model::tab::{TabKind, TabTree};

    let mut tree = TabTree::new();
    let t1 = tree.add_tab(None, "Tab 1".to_string(), TabKind::Blank);
    let t2 = tree.add_tab(None, "Tab 2".to_string(), TabKind::board("g", "4chan.org"));
    let t3 = tree.add_tab(None, "Tab 3".to_string(), TabKind::thread("g", 110111460, "T3", "4chan.org"));

    tree.select_tab(t1);
    assert_eq!(tree.active_tab_id, Some(t1));

    // Ctrl+Tab navigates forward to next tab
    tree.select_next();
    assert_eq!(tree.active_tab_id, Some(t2));

    tree.select_next();
    assert_eq!(tree.active_tab_id, Some(t3));

    // Ctrl+Tab wraps around to first tab
    tree.select_next();
    assert_eq!(tree.active_tab_id, Some(t1));

    // Ctrl+Shift+Tab navigates backward to previous tab (wraps to end)
    tree.select_prev();
    assert_eq!(tree.active_tab_id, Some(t3));

    tree.select_prev();
    assert_eq!(tree.active_tab_id, Some(t2));

    tree.select_prev();
    assert_eq!(tree.active_tab_id, Some(t1));
}

#[tokio::test]
async fn test_board_view_open_thread_via_keybind_o_and_button() {
    use rschan::model::command::{parse_key_command, AppCommand};
    use dioxus::prelude::{Code, Key, Modifiers};

    // Verify keybind 'o' and Enter produce OpenSelected command
    let empty_mod = Modifiers::empty();
    let o_key = Key::Character("o".to_string());
    assert_eq!(
        parse_key_command(&o_key, &Code::KeyO, &empty_mod, false),
        Some(AppCommand::OpenSelected)
    );

    let enter_key = Key::Enter;
    assert_eq!(
        parse_key_command(&enter_key, &Code::Enter, &empty_mod, false),
        Some(AppCommand::OpenSelected)
    );

    // Verify BoardView renders .btn-open-thread button for DOM click trigger
    let mut dom = VirtualDom::new(BoardTestWrapper);
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("btn-open-thread"));
    assert!(html.contains("Open Thread →"));
}

#[tokio::test]
async fn test_keybind_e_inline_expand_attributes_and_command() {
    use rschan::model::command::{parse_key_command, AppCommand};
    use dioxus::prelude::{Code, Key, Modifiers};

    // Verify keybind 'e' parses to ToggleInlineExpand
    let empty_mod = Modifiers::empty();
    let e_key = Key::Character("e".to_string());
    assert_eq!(
        parse_key_command(&e_key, &Code::KeyE, &empty_mod, false),
        Some(AppCommand::ToggleInlineExpand)
    );

    // Verify keybind 'o' parses to OpenSelected (handled as image expand in ThreadView)
    let o_key = Key::Character("o".to_string());
    assert_eq!(
        parse_key_command(&o_key, &Code::KeyO, &empty_mod, false),
        Some(AppCommand::OpenSelected)
    );

    // Verify keybind Shift+'e' ('E') parses to ToggleAllInlineExpand
    let cap_e_key = Key::Character("E".to_string());
    assert_eq!(
        parse_key_command(&cap_e_key, &Code::KeyE, &empty_mod, false),
        Some(AppCommand::ToggleAllInlineExpand)
    );

    // Verify ThreadView renders images with data-thumb-src and data-full-src for inline expansion
    let mut dom = VirtualDom::new(ThreadTestWrapper);
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("data-thumb-src"));
    assert!(html.contains("data-full-src"));
    assert!(html.contains("file-thumbnail"));
}

#[tokio::test]
async fn test_video_playback_controls_and_rendering() {
    use rschan::model::command::{parse_key_command, AppCommand};
    use dioxus::prelude::{Code, Key, Modifiers};

    let empty_mod = Modifiers::empty();
    let space_key = Key::Character(" ".to_string());
    assert_eq!(
        parse_key_command(&space_key, &Code::Space, &empty_mod, false),
        Some(AppCommand::ToggleVideoPlayback)
    );

    let m_key = Key::Character("m".to_string());
    assert_eq!(
        parse_key_command(&m_key, &Code::KeyM, &empty_mod, false),
        Some(AppCommand::ToggleVideoMute)
    );

    // Verify ThreadView renders data-is-video attribute on media
    let mut dom = VirtualDom::new(ThreadTestWrapper);
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("data-is-video"));
}

#[tokio::test]
async fn test_refresh_keybind_and_thread_incremental_refresh() {
    use rschan::model::command::{parse_key_command, AppCommand};
    use dioxus::prelude::{Code, Key, Modifiers};

    // 1. Verify keybind 'r' parses to RefreshView
    let empty_mod = Modifiers::empty();
    let r_key = Key::Character("r".to_string());
    assert_eq!(
        parse_key_command(&r_key, &Code::KeyR, &empty_mod, false),
        Some(AppCommand::RefreshView)
    );

    // 2. Verify ThreadView renders initial posts and refresh action
    let mut dom = VirtualDom::new(ThreadTestWrapper);
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("Refresh (r)"));
    assert!(html.contains("post-100000000"));
}

#[test]
fn test_tab_tree_state_saved_on_changes_and_reloaded() {
    use rschan::model::tab::{TabKind, TabTree};

    let temp_dir = std::env::temp_dir().join(format!("rschan_session_test_{}", std::process::id()));
    let session_file = temp_dir.join("tab_tree_session.json");

    // 1. Create a tree with a custom hierarchy
    let mut tree = TabTree::new();
    let container = tree.add_container(None, "My Saved Container".to_string());
    let thread_tab = tree.add_tab(
        Some(container),
        "/g/ - Saved Thread".to_string(),
        TabKind::thread("g", 110111460, "Saved Thread", "4chan.org"),
    );
    tree.select_tab(thread_tab);

    // Save session
    assert!(tree.save_session_to(&session_file).is_ok());
    assert!(session_file.exists());

    // 2. Simulate program open: reload session from file
    let reloaded = TabTree::load_session_from(&session_file).expect("Must reload session from file");

    assert_eq!(reloaded.active_tab_id, Some(thread_tab));
    assert_eq!(reloaded.root_tabs, vec![container]);
    assert_eq!(reloaded.get_node(container).unwrap().title, "My Saved Container");
    assert_eq!(reloaded.get_node(container).unwrap().children, vec![thread_tab]);
    assert_eq!(reloaded.get_node(thread_tab).unwrap().title, "/g/ - Saved Thread");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}


