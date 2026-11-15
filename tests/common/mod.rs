use rschan::gui::app::IcedApp;
use rschan::model::settings::{AppSettings, TestSandbox};
use rschan::model::tab::{ChanTabKindExt, TabKind, TabTree};

pub fn create_test_app() -> IcedApp {
    let sandbox = TestSandbox::lazy("env");
    let temp_dir = sandbox.path().to_path_buf();
    std::mem::forget(sandbox);

    let test_config_path = temp_dir.join("settings.json");
    let test_session_path = temp_dir.join("session.json");
    let test_storage_dir = temp_dir.join("archives");
    let test_screenshots_dir = temp_dir.join("screenshots");
    let test_cookie_path = temp_dir.join("cookies.json");

    let mut tree = TabTree::new();
    tree.session_path = Some(test_session_path.clone());
    let default_id = tree.add_tab(
        None,
        "/g/ - Technology".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    tree.select_tab(default_id);

    let (mut app, _) = IcedApp::new_with_tree(tree);
    app.settings = AppSettings {
        storage_directory: test_storage_dir,
        screenshots_directory: test_screenshots_dir,
        config_path: Some(test_config_path),
        session_path: Some(test_session_path),
        ..Default::default()
    };
    app.cookie_store.cookie_path = Some(test_cookie_path);
    app.compiled_filters = app.settings.compile_filters();
    app
}
