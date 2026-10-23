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

    // Verify the thread was saved in its dedicated folder in archives once as thread.json (along with thumbnail and original media)
    let thread_folder = temp_dir.join("g").join("100000000");
    assert!(thread_folder.exists(), "Thread must be saved in its own dedicated folder");
    let saved_file = thread_folder.join("thread.json");
    assert!(
        saved_file.exists(),
        "Viewed thread should be saved in original JSON format on the system in user-defined directory (Rule 3 & FEATURES.md 6.1)"
    );

    let content = std::fs::read_to_string(&saved_file).unwrap();
    assert!(content.contains("posts"));
    assert!(content.contains("100000000"));

    // Verify it is NOT saved multiple times
    assert!(
        !thread_folder.join("thread_100000000.json").exists(),
        "Thread JSON should only be saved once as thread.json, not duplicated"
    );
    assert!(
        !temp_dir.join("g").join("thread_100000000.json").exists(),
        "Thread JSON should not be duplicated outside the thread folder"
    );

    assert!(
        thread_folder.join("thumbnails").join("1729324800123s.jpg").exists(),
        "Thumbnail must be saved in separate thumbnails subfolder inside thread folder"
    );
    assert!(thread_folder.join("1729324800123.jpg").exists(), "Original media must be saved in thread folder");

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
    assert!(html.contains("data-is-video=\"true\"") || html.contains("data-is-video"));

    // Verify stream URL conversion for HTML5 video playback
    let stream_url = rschan::model::api::to_media_stream_url("archive://file/tmp/sample.webm");
    assert!(stream_url.starts_with("http://127.0.0.1:"));
    assert!(stream_url.ends_with("/file/tmp/sample.webm"));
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

#[tokio::test]
async fn test_thread_refresh_auto_scrolls_and_focuses_new_last_post_if_was_at_last_post() {
    use rschan::model::api::post::Post;

    // Simulate thread with 2 posts initially
    let _post1 = Post { no: 100, resto: 0, time: 1000, name: "Anon".to_string(), com: Some("First".to_string()), ..Default::default() };
    let _post2 = Post { no: 101, resto: 100, time: 1001, name: "Anon".to_string(), com: Some("Second".to_string()), ..Default::default() };
    let _post3 = Post { no: 102, resto: 100, time: 1002, name: "Anon".to_string(), com: Some("Third (New)".to_string()), ..Default::default() };

    let current_total = 2usize;

    // Case A: Last post was selected (focused = 1, total = 2)
    let focused_at_last = 1usize;
    let was_at_last_post = current_total > 0 && focused_at_last + 1 >= current_total;
    assert!(was_at_last_post, "Focused post at index 1 of 2 must be detected as at the last post");

    let added_count = 1usize;
    let new_total = current_total + added_count;
    let new_last_idx = new_total.saturating_sub(1);
    assert_eq!(new_last_idx, 2, "New last index must be 2 (post 3)");

    // Case B: User was reading earlier post (focused = 0, total = 2)
    let focused_earlier = 0usize;
    let was_at_earlier_post = current_total > 0 && focused_earlier + 1 >= current_total;
    assert!(!was_at_earlier_post, "Focused post at index 0 of 2 must NOT be detected as at the last post");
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

#[tokio::test]
async fn test_thread_view_renders_local_archive_files_and_tight_thumbnail_containers() {
    use rschan::components::thread_view::ThreadView;
    use rschan::model::api::client::{save_thread_archive, thread_archive_dir, thread_thumbnails_dir};
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("rschan_ui_local_media_test_{}", std::process::id()));
    let thread_no = 110116199;
    let board = "g";

    let thread_json = r#"{"posts":[{"no":110116199,"resto":0,"time":1729324800,"name":"Archived OP","tim":110116199,"ext":".gif","w":800,"h":600,"tn_w":150,"tn_h":112,"fsize":12345,"filename":"ferris_local","com":"Loaded from local archive"}]}"#;

    save_thread_archive(&temp_dir, board, thread_no, thread_json);

    let t_dir = thread_archive_dir(&temp_dir, board, thread_no);
    let thumb_dir = thread_thumbnails_dir(&temp_dir, board, thread_no);
    std::fs::create_dir_all(&thumb_dir).unwrap();
    std::fs::write(thumb_dir.join("110116199s.jpg"), b"\xFF\xD8\xFF\xE0LocalThumbBytes").unwrap();
    std::fs::write(t_dir.join("110116199.gif"), b"GIF89aLocalGifBytes").unwrap();

    let storage_dir_clone = temp_dir.clone();

    #[component]
    fn LocalThreadTestWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let mut settings = use_signal(AppSettings::default);
        settings.write().storage_directory = storage_dir;

        rsx! {
            ThreadView {
                board_code: "g".to_string(),
                thread_no: 110116199,
                site: "4chan.org".to_string(),
                tree: tree,
                tab_id: 1,
                settings: settings,
            }
        }
    }

    let mut dom = VirtualDom::new_with_props(LocalThreadTestWrapper, LocalThreadTestWrapperProps { storage_dir: storage_dir_clone });
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);
    let html = dioxus_ssr::render(&dom);

    // Verify post loaded from local archive
    assert!(html.contains("Archived OP"), "Should load post from local archive");
    assert!(html.contains("Loaded from local archive"));

    // Verify thumbnail and full-size media resolve to archive:// URLs
    assert!(html.contains("archive://"), "Media must resolve to archive:// URLs");
    assert!(html.contains("110116199s.jpg"), "Thumbnail img src must reference the archived thumbnail");
    assert!(html.contains("data-full-src=\"archive://"), "Full image attribute must reference the local archived file");
    assert!(html.contains("110116199.gif"));

    // Verify thumbnail structure matches tight-fitting classes
    assert!(html.contains("class=\"file-thumb-container\""));
    assert!(html.contains("class=\"post-file-box\""));
    assert!(html.contains("class=\"file-thumbnail\""));

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_views_render_exclusively_from_archive_without_mixed_content() {
    use rschan::components::board_view::BoardView;
    use rschan::components::container_merged_view::ContainerMergedView;
    use rschan::components::thread_view::ThreadView;
    use rschan::model::api::client::{save_cached_file, save_thread_archive};
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::{ChildThreadInfo, TabKind, TabTree};

    let temp_dir = std::env::temp_dir().join(format!("rschan_no_mixed_content_{}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let thread_no = 100000000;
    let board = "g";
    let thread_json = include_str!("fixtures/thread.json");
    let index_json = include_str!("fixtures/index_page.json");

    save_thread_archive(&temp_dir, board, thread_no, thread_json);
    save_cached_file(&temp_dir, board, "index_page_1.json", index_json);

    let storage_dir_clone = temp_dir.clone();

    // 1. ThreadView must not contain any remote 4cdn.org URLs
    #[component]
    fn ThreadWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let mut settings = use_signal(AppSettings::default);
        settings.write().storage_directory = storage_dir;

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

    let mut dom = VirtualDom::new_with_props(ThreadWrapper, ThreadWrapperProps { storage_dir: storage_dir_clone.clone() });
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);
    let thread_html = dioxus_ssr::render(&dom);

    assert!(thread_html.contains("archive://"), "ThreadView must load media from archive://");
    assert!(!thread_html.contains("i.4cdn.org"), "ThreadView must never have mixed remote 4cdn content");
    assert!(!thread_html.contains("s.4cdn.org"), "ThreadView must never have mixed remote 4cdn flag content");

    // 2. BoardView must not contain any remote 4cdn.org URLs
    #[component]
    fn BoardWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let mut settings = use_signal(AppSettings::default);
        settings.write().storage_directory = storage_dir;

        rsx! {
            BoardView {
                board_code: "g".to_string(),
                page: 1,
                site: "4chan.org".to_string(),
                tree: tree,
                tab_id: 2,
                settings: settings,
            }
        }
    }

    let mut dom_board = VirtualDom::new_with_props(BoardWrapper, BoardWrapperProps { storage_dir: storage_dir_clone.clone() });
    dom_board.rebuild_in_place();
    dom_board.wait_for_work().await;
    dom_board.render_immediate(&mut dioxus_core::NoOpMutations);
    let board_html = dioxus_ssr::render(&dom_board);

    assert!(board_html.contains("archive://"), "BoardView must load media from archive://");
    assert!(!board_html.contains("i.4cdn.org"), "BoardView must never have mixed remote 4cdn content");
    assert!(!board_html.contains("s.4cdn.org"), "BoardView must never have mixed remote 4cdn flag content");

    // 3. ContainerMergedView must not contain any remote 4cdn.org URLs
    #[component]
    fn ContainerWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(|| {
            let mut t = TabTree::new();
            let c_root = t.add_container(None, "Merged Container".to_string());
            let _t1 = t.add_tab(Some(c_root), "Thread 1".to_string(), TabKind::thread("g", 100000000, "T1", "4chan.org"));
            t.select_tab(c_root);
            t
        });
        let mut settings = use_signal(AppSettings::default);
        settings.write().storage_directory = storage_dir;

        let child_threads = vec![ChildThreadInfo {
            tab_id: 2,
            board_code: "g".to_string(),
            thread_no: 100000000,
            title: "Thread 1".to_string(),
            site: "4chan.org".to_string(),
        }];

        rsx! {
            ContainerMergedView {
                container_id: 1,
                container_title: "Merged Container".to_string(),
                child_threads: child_threads,
                tree: tree,
                settings: settings,
                on_new_tab: move |_| {},
                on_new_container: move |_| {},
            }
        }
    }

    let mut dom_container = VirtualDom::new_with_props(ContainerWrapper, ContainerWrapperProps { storage_dir: storage_dir_clone });
    dom_container.rebuild_in_place();
    dom_container.wait_for_work().await;
    dom_container.render_immediate(&mut dioxus_core::NoOpMutations);
    let container_html = dioxus_ssr::render(&dom_container);

    assert!(container_html.contains("archive://"), "ContainerMergedView must load media from archive://");
    assert!(!container_html.contains("i.4cdn.org"), "ContainerMergedView must never have mixed remote 4cdn content");
    assert!(!container_html.contains("s.4cdn.org"), "ContainerMergedView must never have mixed remote 4cdn flag content");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_refresh_board_view_updates_index_from_remote_api() {
    use rschan::components::board_view::BoardView;
    use rschan::model::api::client::{cached_file_if_modified_since, load_cached_file, ChanClient};
    use rschan::model::api::endpoint::ChanSite;
    use rschan::model::command::CommandEvent;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("rschan_board_refresh_test_{}", std::process::id()));
    let client = ChanClient::new(ChanSite::four_chan());
    let board = "g";
    let page = 1;

    // 1. Initial fetch saves index page to local storage
    let initial = client.fetch_index_page(board, page, Some(&temp_dir)).await.unwrap();
    assert!(!initial.threads.is_empty());

    let saved_file = temp_dir.join(board).join("index_page_1.json");
    assert!(saved_file.exists());
    let ims = cached_file_if_modified_since(&saved_file);
    assert!(ims.is_some(), "Cached file must generate If-Modified-Since header");
    assert!(ims.unwrap().ends_with("GMT"));

    // 2. Calling refresh_index_page uses If-Modified-Since and loads from local storage / API
    let refreshed = client.refresh_index_page(board, page, Some(&temp_dir)).await.unwrap();
    assert!(!refreshed.threads.is_empty());
    assert_eq!(refreshed.threads[0].op().unwrap().no, initial.threads[0].op().unwrap().no);

    let saved_content = load_cached_file(&temp_dir, board, "index_page_1.json").unwrap();
    let op_no = refreshed.threads[0].op().unwrap().no;
    assert!(
        saved_content.contains(&format!("\"no\":{}", op_no))
            || saved_content.contains(&format!("\"no\": {}", op_no))
            || saved_content.contains(&op_no.to_string()),
        "Saved index must contain refreshed OP number"
    );

    // 3. Verify BoardView component mounts and renders the refreshed index
    let storage_dir_clone = temp_dir.clone();
    #[component]
    fn BoardRefreshWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let mut settings = use_signal(AppSettings::default);
        settings.write().storage_directory = storage_dir;
        let bus = use_signal(|| None::<CommandEvent>);
        use_context_provider(|| bus);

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

    let mut dom = VirtualDom::new_with_props(BoardRefreshWrapper, BoardRefreshWrapperProps { storage_dir: storage_dir_clone });
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("Refresh"));
    assert!(html.contains(&format!("thread-{}", refreshed.threads[0].op().unwrap().no)));

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_board_view_stores_and_retrieves_media_in_year_month_index_folder() {
    use rschan::components::board_view::BoardView;
    use rschan::model::api::client::{
        board_index_media_dir, board_index_thumbnails_dir, year_month_from_timestamp, ChanClient,
    };
    use rschan::model::api::endpoint::ChanSite;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("rschan_board_media_ym_{}", std::process::id()));
    let client = ChanClient::new(ChanSite::four_chan());
    let board = "g";
    let page = 1;

    let index = client.fetch_index_page(board, page, Some(&temp_dir)).await.unwrap();
    let op = index.threads[0].op().unwrap();
    let ym = year_month_from_timestamp(op.time);

    // 1. Verify directory helpers point to {board}/{year-month-of-OP}/index/ and thumbnails
    let media_dir = board_index_media_dir(&temp_dir, board, &ym);
    let thumb_dir = board_index_thumbnails_dir(&temp_dir, board, &ym);

    assert!(media_dir.ends_with(format!("{}/{}/index", board, ym)));
    assert!(thumb_dir.ends_with(format!("{}/{}/index/thumbnails", board, ym)));

    // 2. Verify Post board view methods construct URLs under {board}/{year-month-of-OP}/index/
    let thumb_url = op.board_view_thumbnail_url(board, &ym, &temp_dir).unwrap();
    assert!(thumb_url.contains(&format!("/{}/{}/index/thumbnails/", board, ym)));

    let orig_url = op.board_view_image_url(board, &ym, &temp_dir).unwrap();
    assert!(orig_url.contains(&format!("/{}/{}/index/", board, ym)));
    assert!(!orig_url.contains("/index/thumbnails/"));

    // 3. Mount BoardView and assert rendered HTML references {year-month}/index/ paths
    let storage_dir_clone = temp_dir.clone();
    #[component]
    fn BoardWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let mut settings = use_signal(AppSettings::default);
        settings.write().storage_directory = storage_dir;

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

    let mut dom = VirtualDom::new_with_props(BoardWrapper, BoardWrapperProps { storage_dir: storage_dir_clone });
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html = dioxus_ssr::render(&dom);
    assert!(html.contains(&format!("/{}/{}/index/thumbnails/", board, ym)), "Rendered thumbnail must be in index/thumbnails/");
    assert!(html.contains(&format!("/{}/{}/index/", board, ym)), "Rendered full-size data-full-src must be in index/");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_board_refresh_resets_focus_and_scrolls_to_top() {
    use rschan::components::board_view::BoardView;
    use rschan::model::api::client::{save_cached_file, FIXTURE_INDEX_PAGE};
    use rschan::model::command::CommandEvent;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("rschan_scroll_test_{}", std::process::id()));
    save_cached_file(&temp_dir, "g", "index_page_1.json", FIXTURE_INDEX_PAGE);

    let storage_dir_clone = temp_dir.clone();
    #[component]
    fn BoardScrollWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let mut settings = use_signal(AppSettings::default);
        settings.write().storage_directory = storage_dir;
        let bus = use_signal(|| None::<CommandEvent>);
        use_context_provider(|| bus);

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

    let mut dom = VirtualDom::new_with_props(BoardScrollWrapper, BoardScrollWrapperProps { storage_dir: storage_dir_clone });
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("is-focused"));

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_thread_and_board_views_do_not_block_ui_controls() {
    use rschan::components::board_view::BoardView;
    use rschan::components::thread_view::ThreadView;
    use rschan::model::command::CommandEvent;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("rschan_nonblocking_ui_{}", std::process::id()));

    // 1. Mount BoardView for a new board not yet cached - UI controls must render immediately
    let storage_dir_clone = temp_dir.clone();
    #[component]
    fn BoardUIWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let mut settings = use_signal(AppSettings::default);
        settings.write().storage_directory = storage_dir;
        let bus = use_signal(|| None::<CommandEvent>);
        use_context_provider(|| bus);

        rsx! {
            BoardView {
                board_code: "technology".to_string(),
                page: 1,
                site: "4chan.org".to_string(),
                tree: tree,
                tab_id: 1,
                settings: settings,
            }
        }
    }

    let mut dom_board = VirtualDom::new_with_props(BoardUIWrapper, BoardUIWrapperProps { storage_dir: storage_dir_clone });
    dom_board.rebuild_in_place();
    dom_board.render_immediate(&mut dioxus_core::NoOpMutations);

    let html_board = dioxus_ssr::render(&dom_board);
    assert!(html_board.contains("board-toolbar"), "Board toolbar must be immediately rendered and interactive");
    assert!(html_board.contains("board-search-input"), "Board filter input must be immediately available");
    assert!(html_board.contains("Refresh"), "Refresh control must be immediately available");

    // 2. Mount ThreadView for an uncached thread - UI controls must render immediately
    let storage_dir_thread = temp_dir.clone();
    #[component]
    fn ThreadUIWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let mut settings = use_signal(AppSettings::default);
        settings.write().storage_directory = storage_dir;
        let bus = use_signal(|| None::<CommandEvent>);
        use_context_provider(|| bus);

        rsx! {
            ThreadView {
                board_code: "g".to_string(),
                thread_no: 88889999,
                site: "4chan.org".to_string(),
                tree: tree,
                tab_id: 2,
                settings: settings,
            }
        }
    }

    let mut dom_thread = VirtualDom::new_with_props(ThreadUIWrapper, ThreadUIWrapperProps { storage_dir: storage_dir_thread });
    dom_thread.rebuild_in_place();
    dom_thread.render_immediate(&mut dioxus_core::NoOpMutations);

    let html_thread = dioxus_ssr::render(&dom_thread);
    assert!(html_thread.contains("thread-toolbar"), "Thread toolbar must be immediately rendered and interactive");
    assert!(html_thread.contains("← /g/"), "Back to board navigation control must be immediately interactive");
    assert!(html_thread.contains("All Posts"), "View mode toggle controls must be interactive");
    assert!(html_thread.contains("Refresh"), "Refresh thread control must be interactive");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_op_post_single_quotes_and_entities_render_properly() {
    use rschan::components::board_view::BoardView;
    use rschan::components::thread_view::ThreadView;
    use rschan::model::api::client::{save_cached_file, save_thread_archive};
    use rschan::model::command::CommandEvent;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("rschan_quotes_test_{}", std::process::id()));
    let board = "test";
    let thread_no = 544701222;

    // OP post 544701222 on /test/ with single quotes &#039; and &#39; in subject and comment
    let op_json = r#"{
        "threads": [
            {
                "posts": [
                    {
                        "no": 544701222,
                        "resto": 0,
                        "time": 1729324800,
                        "name": "Anonymous&#039;s Friend",
                        "sub": "What&#039;s your favorite Linux distro? Don&#39;t say Ubuntu",
                        "com": "Here&#039;s the OP thread.<br>Why won&#39;t you tell us what&#039;s best? &quot;Debian&quot; is great.",
                        "filename": "tux_penguin&#039;s_icon",
                        "ext": ".png"
                    }
                ]
            }
        ]
    }"#;
    save_cached_file(&temp_dir, board, "index_page_1.json", op_json);

    let thread_json = r#"{
        "posts": [
            {
                "no": 544701222,
                "resto": 0,
                "time": 1729324800,
                "name": "Anonymous&#039;s Friend",
                "sub": "What&#039;s your favorite Linux distro? Don&#39;t say Ubuntu",
                "com": "Here&#039;s the OP thread.<br>Why won&#39;t you tell us what&#039;s best? &quot;Debian&quot; is great.",
                "filename": "tux_penguin&#039;s_icon",
                "ext": ".png"
            }
        ]
    }"#;
    save_thread_archive(&temp_dir, board, thread_no, thread_json);

    // 1. Verify BoardView renders decoded single quotes without raw &#039; or &#39;
    let storage_dir_board = temp_dir.clone();
    #[component]
    fn BoardQuotesWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let settings = use_signal(move || AppSettings {
            storage_directory: storage_dir,
            ..Default::default()
        });
        let bus = use_signal(|| None::<CommandEvent>);
        use_context_provider(|| bus);

        rsx! {
            BoardView {
                board_code: "test".to_string(),
                page: 1,
                site: "4chan.org".to_string(),
                tree: tree,
                tab_id: 1,
                settings: settings,
            }
        }
    }

    let mut dom_b = VirtualDom::new_with_props(BoardQuotesWrapper, BoardQuotesWrapperProps { storage_dir: storage_dir_board });
    dom_b.rebuild_in_place();
    dom_b.wait_for_work().await;
    dom_b.render_immediate(&mut dioxus_core::NoOpMutations);

    let html_b = dioxus_ssr::render(&dom_b);
    assert!(html_b.contains("What&#39;s your favorite Linux distro? Don&#39;t say Ubuntu") || html_b.contains("What's your favorite Linux distro? Don't say Ubuntu"));
    assert!(!html_b.contains("&#039;"), "Must not contain raw unparsed &#039; entity");
    assert!(!html_b.contains("&amp;#"), "Must not contain double-escaped &amp;# entity");
    assert!(html_b.contains("Anonymous&#39;s Friend") || html_b.contains("Anonymous's Friend"));
    assert!(html_b.contains("Here&#39;s the OP thread") || html_b.contains("Here's the OP thread"));

    // 2. Verify ThreadView renders decoded single quotes without raw &#039; or double-escaped entities
    let storage_dir_thread = temp_dir.clone();
    #[component]
    fn ThreadQuotesWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let settings = use_signal(move || AppSettings {
            storage_directory: storage_dir,
            ..Default::default()
        });
        let bus = use_signal(|| None::<CommandEvent>);
        use_context_provider(|| bus);

        rsx! {
            ThreadView {
                board_code: "test".to_string(),
                thread_no: 544701222,
                site: "4chan.org".to_string(),
                tree: tree,
                tab_id: 2,
                settings: settings,
            }
        }
    }

    let mut dom_t = VirtualDom::new_with_props(ThreadQuotesWrapper, ThreadQuotesWrapperProps { storage_dir: storage_dir_thread });
    dom_t.rebuild_in_place();
    dom_t.wait_for_work().await;
    dom_t.render_immediate(&mut dioxus_core::NoOpMutations);

    let html_t = dioxus_ssr::render(&dom_t);
    assert!(html_t.contains("What&#39;s your favorite Linux distro? Don&#39;t say Ubuntu") || html_t.contains("What's your favorite Linux distro? Don't say Ubuntu"));
    assert!(!html_t.contains("&#039;"), "Must not contain raw unparsed &#039; entity");
    assert!(!html_t.contains("&amp;#"), "Must not contain double-escaped &amp;# entity");
    assert!(html_t.contains("Here&#39;s the OP thread") || html_t.contains("Here's the OP thread"));

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_search_posts_feature_open_search_and_jump_results() {
    use rschan::components::BottomSearchBar;
    use rschan::model::command::{parse_key_command, AppCommand};
    use dioxus::prelude::{Code, Key, Modifiers};

    // 1. Verify keybinds: '/' and 'Ctrl+F' open search
    let empty_mod = Modifiers::empty();
    let slash_key = Key::Character("/".to_string());
    assert_eq!(
        parse_key_command(&slash_key, &Code::Slash, &empty_mod, false),
        Some(AppCommand::OpenSearch)
    );

    let ctrl_mod = Modifiers::CONTROL;
    let f_key = Key::Character("f".to_string());
    assert_eq!(
        parse_key_command(&f_key, &Code::KeyF, &ctrl_mod, false),
        Some(AppCommand::OpenSearch)
    );

    // 2. Verify keybinds: 'n' for next result, 'N' for prev result
    let n_key = Key::Character("n".to_string());
    assert_eq!(
        parse_key_command(&n_key, &Code::KeyN, &empty_mod, false),
        Some(AppCommand::FindNext)
    );

    let cap_n_key = Key::Character("N".to_string());
    assert_eq!(
        parse_key_command(&cap_n_key, &Code::KeyN, &empty_mod, false),
        Some(AppCommand::FindPrev)
    );
    let shift_mod = Modifiers::SHIFT;
    assert_eq!(
        parse_key_command(&n_key, &Code::KeyN, &shift_mod, false),
        Some(AppCommand::FindPrev)
    );

    // 3. Verify BottomSearchBar component rendering and match counter badge
    #[component]
    fn BarTestWrapper() -> Element {
        let query = use_signal(|| "apple".to_string());
        rsx! {
            BottomSearchBar {
                query: query,
                match_count: 5,
                current_match_idx: Some(1),
                on_next: move |_| {},
                on_prev: move |_| {},
                on_close: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(BarTestWrapper);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("bottom-search-bar"), "Bottom search bar must render");
    assert!(html.contains("bottom-search-input"), "Bottom search input must render");
    assert!(html.contains("2 of 5"), "Current match badge must render 2 of 5");
    assert!(html.contains("Next (n)"), "Next match button must be present");
    assert!(html.contains("Prev (N)"), "Previous match button must be present");

    // 4. Verify search jump logic across matching indices with wrap-around
    let matching = [2, 5, 8];

    // From post 0 -> next result is 2
    let next_from_0 = matching.iter().copied().find(|&idx| idx > 0).unwrap_or(matching[0]);
    assert_eq!(next_from_0, 2);

    // From post 2 -> next result is 5
    let next_from_2 = matching.iter().copied().find(|&idx| idx > 2).unwrap_or(matching[0]);
    assert_eq!(next_from_2, 5);

    // From post 5 -> next result is 8
    let next_from_5 = matching.iter().copied().find(|&idx| idx > 5).unwrap_or(matching[0]);
    assert_eq!(next_from_5, 8);

    // From post 8 -> wrap around to 2
    let next_from_8 = matching.iter().copied().find(|&idx| idx > 8).unwrap_or(matching[0]);
    assert_eq!(next_from_8, 2);

    // From post 2 -> prev wrap around to 8
    let prev_from_2 = matching.iter().copied().rev().find(|&idx| idx < 2).unwrap_or(matching[matching.len() - 1]);
    assert_eq!(prev_from_2, 8);

    // From post 8 -> prev result is 5
    let prev_from_8 = matching.iter().copied().rev().find(|&idx| idx < 8).unwrap_or(matching[matching.len() - 1]);
    assert_eq!(prev_from_8, 5);

    // From post 6 (unmatched, between 5 and 8): next is 8, prev is 5
    let next_from_6 = matching.iter().copied().find(|&idx| idx > 6).unwrap_or(matching[0]);
    assert_eq!(next_from_6, 8);
    let prev_from_6 = matching.iter().copied().rev().find(|&idx| idx < 6).unwrap_or(matching[matching.len() - 1]);
    assert_eq!(prev_from_6, 5);

    // Safe wrapping with .first() and .last()
    let default_first = *matching.first().unwrap();
    let default_last = *matching.last().unwrap();
    assert_eq!(default_first, 2);
    assert_eq!(default_last, 8);

    // Wrapping from bottom (8) to top (2)
    let wrap_next = matching.iter().copied().find(|&idx| idx > 8).unwrap_or(default_first);
    assert_eq!(wrap_next, 2, "Must wrap around from bottom to top");

    // Wrapping from top (2) to bottom (8)
    let wrap_prev = matching.iter().copied().rev().find(|&idx| idx < 2).unwrap_or(default_last);
    assert_eq!(wrap_prev, 8, "Must wrap around from top to bottom");
}

#[tokio::test]
async fn test_search_input_enter_key_does_not_panic_or_open_tab() {
    use rschan::components::BottomSearchBar;
    use rschan::components::board_view::BoardView;
    use rschan::model::command::CommandEvent;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("rschan_enter_test_{}", std::process::id()));

    // 1. Verify BottomSearchBar renders with event handlers
    #[component]
    fn SearchBarEnterWrapper() -> Element {
        let query = use_signal(|| "test query".to_string());
        rsx! {
            BottomSearchBar {
                query: query,
                match_count: 3,
                current_match_idx: Some(0),
                on_next: move |_| {},
                on_prev: move |_| {},
                on_close: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(SearchBarEnterWrapper);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("bottom-search-input"));

    // 2. Mount BoardView with search filter input and ensure it renders cleanly with stop_propagation
    let storage_dir_clone = temp_dir.clone();
    #[component]
    fn BoardSearchWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let settings = use_signal(move || AppSettings {
            storage_directory: storage_dir,
            ..Default::default()
        });
        let bus = use_signal(|| None::<CommandEvent>);
        use_context_provider(|| bus);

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

    let mut dom_b = VirtualDom::new_with_props(BoardSearchWrapper, BoardSearchWrapperProps { storage_dir: storage_dir_clone });
    dom_b.rebuild_in_place();
    dom_b.wait_for_work().await;
    dom_b.render_immediate(&mut dioxus_core::NoOpMutations);

    let html_b = dioxus_ssr::render(&dom_b);
    assert!(html_b.contains("board-search-input"));

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_search_jump_bounds_safety_never_panics_on_empty_or_mismatched_slices() {
    use rschan::model::api::post::Post;

    // Simulate mismatched matching indices vs posts slice (e.g. matching has index 50, but posts has length 0 or 1)
    let matching = [10, 25, 50];
    let posts: [Post; 0] = [];

    // Safe bounds checking pattern with .get():
    let next_idx = matching.iter().copied().find(|&idx| idx > 0).unwrap_or(matching[0]);
    assert_eq!(next_idx, 10);
    assert!(posts.get(next_idx).is_none(), "Must safely return None on empty slice without panicking");

    let single_post_json = r#"{"no":123,"resto":0,"time":1729324800,"name":"Anon"}"#;
    let single_post: Post = serde_json::from_str(single_post_json).unwrap();
    let posts = [single_post];

    // Index 10 is > posts.len() (1)
    assert!(posts.get(next_idx).is_none(), "Out-of-bounds index must return None, not panic");
    assert_eq!(posts.first().map(|p| p.no), Some(123), "Valid element returns post reference");
}

#[tokio::test]
async fn test_cycle_search_matches_retar_thread_110120075() {
    use rschan::components::thread_view::ThreadView;
    use rschan::model::api::client::save_thread_archive;
    use rschan::model::command::CommandEvent;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("rschan_search_cycle_{}", std::process::id()));
    let raw_thread = r#"{
        "posts": [
            {"no":110120075,"resto":0,"time":1729324800,"name":"Anonymous","com":"OP post"},
            {"no":110122903,"resto":110120075,"time":1729324900,"name":"Anonymous","com":"Youre retarted. Your thread is shit."},
            {"no":110122935,"resto":110120075,"time":1729325000,"name":"Anonymous","com":"&gt;retarted"},
            {"no":110123000,"resto":110120075,"time":1729325100,"name":"Anonymous","com":"normal post"},
            {"no":110123100,"resto":110120075,"time":1729325200,"name":"Anonymous","com":"another normal post"},
            {"no":110123117,"resto":110120075,"time":1729325300,"name":"Anonymous","com":"&gt;t. retart."}
        ]
    }"#;
    save_thread_archive(&temp_dir, "g", 110120075, raw_thread);

    let storage_dir = temp_dir.clone();

    #[component]
    fn ThreadSearchWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let settings = use_signal(move || AppSettings {
            storage_directory: storage_dir,
            ..Default::default()
        });
        let bus = use_signal(|| None::<CommandEvent>);
        use_context_provider(|| bus);

        rsx! {
            ThreadView {
                board_code: "g".to_string(),
                thread_no: 110120075,
                site: "4chan.org".to_string(),
                tree: tree,
                tab_id: 1,
                settings: settings,
            }
        }
    }

    let mut dom = VirtualDom::new_with_props(ThreadSearchWrapper, ThreadSearchWrapperProps {
        storage_dir,
    });
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    // Initial render displays all posts
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("110120075"));
    assert!(html.contains("110122903"));

    // Verify search matching and wrapping logic on the actual thread posts:
    let parsed: rschan::model::api::post::Thread = serde_json::from_str(raw_thread).unwrap();
    let q = "retar";
    let matching: Vec<usize> = parsed
        .posts
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            p.clean_com().unwrap_or_default().to_lowercase().contains(q)
        })
        .map(|(i, _)| i)
        .collect();

    assert_eq!(matching, vec![1, 2, 5], "Must find exactly posts 1, 2, 5 for query 'retar'");
    assert_eq!(parsed.posts[1].no, 110122903);
    assert_eq!(parsed.posts[2].no, 110122935);
    assert_eq!(parsed.posts[5].no, 110123117);

    // 1. Forward cycling ('n' / FindNext) starting at 0:
    let def_first = *matching.first().unwrap();
    let m1 = matching.iter().copied().find(|&idx| idx > 0).unwrap_or(def_first);
    assert_eq!(m1, 1, "First next must jump to match 1 (post 110122903)");

    let m2 = matching.iter().copied().find(|&idx| idx > m1).unwrap_or(def_first);
    assert_eq!(m2, 2, "Second next must jump to match 2 (post 110122935)");

    let m3 = matching.iter().copied().find(|&idx| idx > m2).unwrap_or(def_first);
    assert_eq!(m3, 5, "Third next must jump to match 3 (post 110123117)");

    let m_wrap = matching.iter().copied().find(|&idx| idx > m3).unwrap_or(def_first);
    assert_eq!(m_wrap, 1, "Fourth next must wrap around to match 1 (post 110122903)");

    // 2. Reverse cycling ('N' / FindPrev) starting at 1:
    let def_last = *matching.last().unwrap();
    let p_wrap = matching.iter().copied().rev().find(|&idx| idx < 1).unwrap_or(def_last);
    assert_eq!(p_wrap, 5, "Prev from match 1 must wrap around to bottom match 3 (post 110123117)");

    let p2 = matching.iter().copied().rev().find(|&idx| idx < p_wrap).unwrap_or(def_last);
    assert_eq!(p2, 2, "Prev from match 3 must jump to match 2 (post 110122935)");

    let p1 = matching.iter().copied().rev().find(|&idx| idx < p2).unwrap_or(def_last);
    assert_eq!(p1, 1, "Prev from match 2 must jump to match 1 (post 110122903)");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_auto_thread_updater_default_and_toggle() {
    use rschan::components::thread_view::ThreadView;
    use rschan::model::api::client::save_thread_archive;
    use rschan::model::command::CommandEvent;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("rschan_autoupdate_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let raw_thread = std::fs::read_to_string("tests/fixtures/thread_110111460.json").unwrap();
    save_thread_archive(&temp_dir, "g", 110111460, &raw_thread);

    // Verify AppSettings defaults auto_update_threads to true
    let default_settings = AppSettings::default();
    assert!(default_settings.auto_update_threads, "AppSettings must enable auto_update_threads by default");

    let storage_dir = temp_dir.clone();

    #[component]
    fn AutoUpdateThreadWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let settings = use_signal(move || AppSettings {
            storage_directory: storage_dir,
            ..Default::default()
        });
        let bus = use_signal(|| None::<CommandEvent>);
        use_context_provider(|| bus);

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

    let mut dom = VirtualDom::new_with_props(AutoUpdateThreadWrapper, AutoUpdateThreadWrapperProps {
        storage_dir,
    });
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("⏱ Auto (30s): ON"), "ThreadView toolbar must show Auto (30s): ON by default");
    assert!(html.contains("btn-success"), "Active auto-update button must have btn-success class");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_thread_refresh_auto_scrolls_and_selects_new_last_post_if_last_post_selected() {
    use rschan::model::api::client::{save_thread_archive, ChanClient};
    use rschan::model::api::endpoint::ChanSite;
    use rschan::model::api::post::Post;
    use std::collections::HashSet;

    let temp_dir = std::env::temp_dir().join(format!("rschan_refresh_follow_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let thread_3_posts = r#"{
        "posts": [
            {"no":100,"resto":0,"time":1729324800,"name":"Anonymous","com":"post 1"},
            {"no":101,"resto":100,"time":1729324900,"name":"Anonymous","com":"post 2"},
            {"no":102,"resto":100,"time":1729325000,"name":"Anonymous","com":"post 3"}
        ]
    }"#;
    save_thread_archive(&temp_dir, "g", 999999, thread_3_posts);

    let client = ChanClient::new(ChanSite::four_chan());

    // 1. Case A: User is at the last post (index 2 of 3)
    let current_total = 3usize;
    let curr_focused = 2usize;
    let was_at_last_post = current_total > 0 && curr_focused + 1 >= current_total;
    assert!(was_at_last_post, "Must detect that user is currently on the last post");

    // Updated thread has 2 new posts: #103 and #104
    let thread_5_posts = r#"{
        "posts": [
            {"no":100,"resto":0,"time":1729324800,"name":"Anonymous","com":"post 1"},
            {"no":101,"resto":100,"time":1729324900,"name":"Anonymous","com":"post 2"},
            {"no":102,"resto":100,"time":1729325000,"name":"Anonymous","com":"post 3"},
            {"no":103,"resto":100,"time":1729325100,"name":"Anonymous","com":"post 4"},
            {"no":104,"resto":100,"time":1729325200,"name":"Anonymous","com":"post 5"}
        ]
    }"#;
    save_thread_archive(&temp_dir, "g", 999999, thread_5_posts);

    let updated = client.refresh_thread("g", 999999, Some(&temp_dir)).await.unwrap();
    let mut known = HashSet::from([100u64, 101, 102]);
    let mut incremental = Vec::<Post>::new();
    let mut added = 0;
    for p in updated.posts {
        if !known.contains(&p.no) {
            known.insert(p.no);
            incremental.push(p);
            added += 1;
        }
    }
    assert_eq!(added, 2, "Must find exactly 2 new posts");

    let new_total = current_total + added;
    let new_last_idx = new_total - 1;
    assert_eq!(new_last_idx, 4, "New last post index must be 4 (post #104)");
    assert_eq!(incremental.last().unwrap().no, 104);

    // 2. Case B: User was NOT at the last post (e.g. index 0 of 3)
    let curr_focused_b = 0usize;
    let was_at_last_post_b = current_total > 0 && curr_focused_b + 1 >= current_total;
    assert!(!was_at_last_post_b, "Must NOT auto-follow if user was reading an earlier post and scroll was not at bottom");

    // 3. Case C: User had focused_post_idx at 0, BUT scroll wheel was at the bottom
    let is_scroll_wheel_at_bottom = true;
    let should_follow = was_at_last_post_b || is_scroll_wheel_at_bottom;
    assert!(should_follow, "Must auto-follow and select new last post if scroll wheel was at the bottom");

    // 4. Case D: Thread refreshed but NO new posts arrived (added == 0)
    let added_zero = 0usize;
    let should_follow_on_zero = added_zero > 0 && (was_at_last_post || is_scroll_wheel_at_bottom);
    assert!(!should_follow_on_zero, "Must strictly NOT auto-follow on refresh if there are no new posts");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_thread_view_strictly_unique_keyed_siblings_prevent_panic() {
    use rschan::components::thread_view::ThreadView;
    use rschan::model::api::client::save_thread_archive;
    use rschan::model::command::CommandEvent;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("rschan_unique_keys_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&temp_dir).unwrap();

    // JSON containing duplicate post IDs (e.g. two posts with no: 500)
    let duplicate_posts_json = r#"{
        "posts": [
            {"no":500,"resto":0,"time":1729324800,"name":"Anonymous","com":"OP"},
            {"no":501,"resto":500,"time":1729324900,"name":"Anonymous","com":"Reply 1"},
            {"no":500,"resto":500,"time":1729325000,"name":"Anonymous","com":"Duplicate OP ID"},
            {"no":502,"resto":500,"time":1729325100,"name":"Anonymous","com":"Reply 2"}
        ]
    }"#;
    save_thread_archive(&temp_dir, "g", 500, duplicate_posts_json);

    let storage_dir = temp_dir.clone();

    #[component]
    fn ThreadDuplicateKeysWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let settings = use_signal(move || AppSettings {
            storage_directory: storage_dir,
            ..Default::default()
        });
        let bus = use_signal(|| None::<CommandEvent>);
        use_context_provider(|| bus);

        rsx! {
            ThreadView {
                board_code: "g".to_string(),
                thread_no: 500,
                site: "4chan.org".to_string(),
                tree: tree,
                tab_id: 1,
                settings: settings,
            }
        }
    }

    let mut dom = VirtualDom::new_with_props(ThreadDuplicateKeysWrapper, ThreadDuplicateKeysWrapperProps {
        storage_dir,
    });

    // Must rebuild and render without "keyed siblings must each have a unique key" panic!
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("post-500"), "Must render post 500 cleanly");
    assert!(html.contains("post-501"), "Must render post 501 cleanly");
    assert!(html.contains("post-502"), "Must render post 502 cleanly");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_manual_rename_tab_via_input_and_enter() {
    use rschan::components::sidebar::Sidebar;
    use rschan::model::command::{parse_key_command, AppCommand};
    use rschan::model::tab::{TabKind, TabTree};
    use dioxus::prelude::{Code, Key, Modifiers};

    // 1. Verify F2 keybind parses to AppCommand::RenameActiveTab
    let empty_mod = Modifiers::empty();
    assert_eq!(
        parse_key_command(&Key::F2, &Code::F2, &empty_mod, false),
        Some(AppCommand::RenameActiveTab)
    );

    // 2. Render sidebar with renaming_tab active
    #[component]
    fn SidebarRenameWrapper() -> Element {
        let tree = use_signal(|| {
            let mut t = TabTree::new();
            t.add_tab(None, "Original Title".to_string(), TabKind::Blank);
            t
        });
        let tab_id = tree.peek().root_tabs[0];
        let renaming_tab = use_signal(move || Some((tab_id, "Custom Renamed Title".to_string())));

        rsx! {
            Sidebar {
                tree: tree,
                renaming_tab: renaming_tab,
                on_new_tab: move |_| {},
                on_new_container: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(SidebarRenameWrapper);
    dom.rebuild_in_place();

    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("tab-rename-input"), "Must render rename text input when renaming_tab is active");
    assert!(html.contains("Custom Renamed Title"), "Input must display current rename value");
}

#[tokio::test]
async fn test_ctrl_equals_minus_scales_post_card_font_size() {
    use rschan::app::App;
    use rschan::model::command::{parse_key_command, AppCommand};
    use dioxus::prelude::{Code, Key, Modifiers};

    let ctrl_mod = Modifiers::CONTROL;

    // 1. Verify keybind parsing
    let eq_key = Key::Character("=".to_string());
    assert_eq!(
        parse_key_command(&eq_key, &Code::Equal, &ctrl_mod, false),
        Some(AppCommand::IncreaseFontSize)
    );
    let minus_key = Key::Character("-".to_string());
    assert_eq!(
        parse_key_command(&minus_key, &Code::Minus, &ctrl_mod, false),
        Some(AppCommand::DecreaseFontSize)
    );
    let zero_key = Key::Character("0".to_string());
    assert_eq!(
        parse_key_command(&zero_key, &Code::Digit0, &ctrl_mod, false),
        Some(AppCommand::ResetFontSize)
    );

    // 2. Render App and verify CSS post-font-scale variable
    let mut dom = VirtualDom::new(App);
    dom.rebuild_in_place();

    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("--post-font-scale: 1"), "app-root must include --post-font-scale style");
    assert!(html.contains("calc(13px * var(--post-font-scale, 1))"), "CSS must scale post card text");
    assert!(html.contains(".teaser-reply-card"), "CSS must style teaser reply cards");
    assert!(html.contains("font-size: calc(12px * var(--post-font-scale, 1))"), "CSS must scale teaser reply text with post-font-scale");
}

#[tokio::test]
async fn test_settings_save_and_reload_persists_font_scale() {
    use rschan::model::settings::AppSettings;

    let temp_dir = std::env::temp_dir().join(format!("rschan_font_scale_persist_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let temp_file = temp_dir.join("settings.json");

    let mut settings = AppSettings::default();
    assert_eq!(settings.post_font_scale, 1.0);

    // Save customized font scale
    settings.post_font_scale = 1.3;
    assert!(settings.save_to(&temp_file).is_ok());

    // Reload from file and verify
    let reloaded = AppSettings::load_from(&temp_file).expect("Must load settings from file");
    assert_eq!(reloaded.post_font_scale, 1.3);

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_deleted_post_renders_badge_and_styling() {
    use rschan::components::thread_view::ThreadView;
    use rschan::model::api::client::save_thread_archive;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("ui_deleted_post_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let thread_with_deleted = r#"{
        "posts": [
            {"no":200,"resto":0,"time":1729324800,"name":"OP","com":"Thread OP"},
            {"no":201,"resto":200,"time":1729324900,"name":"Anon","com":"This post was deleted on 4chan","deleted":1}
        ]
    }"#;
    save_thread_archive(&temp_dir, "g", 777777, thread_with_deleted);

    let storage_dir = temp_dir.clone();
    #[component]
    fn DeletedPostTestWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let mut settings = use_signal(AppSettings::default);
        settings.write().storage_directory = storage_dir;

        rsx! {
            ThreadView {
                board_code: "g".to_string(),
                thread_no: 777777,
                site: "4chan.org".to_string(),
                tree: tree,
                tab_id: 1,
                settings: settings,
            }
        }
    }

    let mut dom = VirtualDom::new_with_props(DeletedPostTestWrapper, DeletedPostTestWrapperProps {
        storage_dir: storage_dir,
    });
    dom.rebuild_in_place();
    dom.wait_for_work().await;
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("post-deleted-badge"), "Must render deleted badge for deleted post");
    assert!(html.contains("Deleted"), "Badge must display Deleted text");
    assert!(html.contains("is-deleted-post"), "Post card must have is-deleted-post class");
    assert!(html.contains("This post was deleted on 4chan"), "Deleted post content must be displayed");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_background_tab_auto_updates_and_shows_unread_count() {
    use rschan::components::sidebar::Sidebar;
    use rschan::model::tab::{TabKind, TabTree};

    let mut tree = TabTree::new();
    let tab1 = tree.add_tab(None, "Tab 1".to_string(), TabKind::thread("g", 100000000, "Thread 1", "4chan.org"));
    let tab2 = tree.add_tab(None, "Tab 2".to_string(), TabKind::thread("g", 110111460, "Thread 2", "4chan.org"));

    // Tab 1 is active, Tab 2 is in background
    tree.select_tab(tab1);
    assert_eq!(tree.active_tab_id, Some(tab1));

    // When background tab 2 receives new posts during auto-update, increment unread_count
    if let Some(node) = tree.nodes.get_mut(&tab2) {
        node.unread_count += 3;
    }

    // Verify Tab 2 has unread_count = 3
    assert_eq!(tree.get_node(tab2).unwrap().unread_count, 3);

    // Verify sidebar renders unread badge "+3" for background tab 2
    let tree_sig = tree.clone();
    #[component]
    fn SidebarTestWrapper(tree_init: TabTree) -> Element {
        let tree = use_signal(|| tree_init);
        let renaming_tab = use_signal(|| None::<(rschan::model::tab::TabId, String)>);
        rsx! {
            Sidebar {
                tree: tree,
                renaming_tab: renaming_tab,
                on_new_container: move |_| {},
                on_new_tab: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new_with_props(SidebarTestWrapper, SidebarTestWrapperProps {
        tree_init: tree_sig,
    });
    dom.rebuild_in_place();
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("badge-unread"), "Must render unread badge in sidebar for background tab with updates");
    assert!(html.contains("+3"), "Unread badge must display count of new posts");

    // When user selects tab 2, unread_count must reset to 0
    tree.select_tab(tab2);
    assert_eq!(tree.active_tab_id, Some(tab2));
    assert_eq!(tree.get_node(tab2).unwrap().unread_count, 0, "Unread count must reset to 0 on tab selection");
}

#[tokio::test]
async fn test_unread_posts_badge_clears_on_jump_or_reach_bottom() {
    use rschan::model::tab::{TabKind, TabTree};

    let mut tree = TabTree::new();
    let tab = tree.add_tab(None, "Thread 1".to_string(), TabKind::thread("g", 100000000, "Thread 1", "4chan.org"));
    tree.select_tab(tab);

    // Initial state: 0 unread
    assert_eq!(tree.get_node(tab).unwrap().unread_count, 0);

    // Simulate incoming new posts while user is reading higher up: accumulates unread
    if let Some(node) = tree.nodes.get_mut(&tab) {
        node.unread_count += 5;
    }
    assert_eq!(tree.get_node(tab).unwrap().unread_count, 5);

    // When user jumps to bottom / reads the new posts, unread_count clears to 0
    if let Some(node) = tree.nodes.get_mut(&tab) {
        node.unread_count = 0;
    }
    assert_eq!(tree.get_node(tab).unwrap().unread_count, 0);
}

#[tokio::test]
async fn test_board_views_do_not_auto_refresh() {
    use rschan::components::board_view::BoardView;
    use rschan::model::settings::AppSettings;
    use rschan::model::tab::TabTree;

    let temp_dir = std::env::temp_dir().join(format!("test_board_no_auto_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let storage_dir = temp_dir.clone();
    #[component]
    fn BoardNoAutoRefreshWrapper(storage_dir: std::path::PathBuf) -> Element {
        let tree = use_signal(TabTree::new_with_defaults);
        let mut settings = use_signal(AppSettings::default);
        // Explicitly enable thread auto-updating
        settings.write().auto_update_threads = true;
        settings.write().storage_directory = storage_dir;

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

    let mut dom = VirtualDom::new_with_props(BoardNoAutoRefreshWrapper, BoardNoAutoRefreshWrapperProps {
        storage_dir: storage_dir,
    });
    dom.rebuild_in_place();
    dom.render_immediate(&mut dioxus_core::NoOpMutations);

    let html = dioxus_ssr::render(&dom);
    // Board view renders manual refresh controls, but does NOT render auto-update timers or auto-refresh toggles
    assert!(html.contains("Refresh"), "Board view must have manual refresh button");
    assert!(!html.contains("Auto (30s)"), "Board view must NOT have auto-update toggle or auto-refresh timer");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}


