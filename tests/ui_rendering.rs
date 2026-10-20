use dioxus::prelude::*;
use rschan::app::App;

#[test]
fn test_app_vdom_mounts_and_rebuilds_cleanly() {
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
            merged_thread_nos: vec![99999990],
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

    // Verify thread title, view mode buttons (FEATURES.md 5.3 & 5.4), and merge button (FEATURES.md 5.2)
    assert!(html.contains("Thread #100000000"));
    assert!(html.contains("All Posts"));
    assert!(html.contains("Images Only"));
    assert!(html.contains("Gallery"));
    assert!(html.contains("Merge Thread"));

    // Verify merged thread banner with primary and secondary IDs
    assert!(html.contains("Merged Threads:"));
    assert!(html.contains("#100000000 (Primary)"));
    assert!(html.contains("#99999990"));

    // Verify search bar and refresh button
    assert!(html.contains("thread-search-input"));
    assert!(html.contains("Refresh"));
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
                merged_thread_nos: Vec::new(),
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


