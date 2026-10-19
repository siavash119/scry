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


