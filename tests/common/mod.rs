use rschan::gui::app::IcedApp;
use rschan::model::settings::AppSettings;
use rschan::model::tab::{TabKind, TabTree};

pub fn create_test_app() -> IcedApp {
    let test_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_dir = std::env::temp_dir().join(format!("rschan_test_env_{}_{}", std::process::id(), test_id));
    let _ = std::fs::create_dir_all(&temp_dir);

    let test_config_path = temp_dir.join("settings.json");
    let test_session_path = temp_dir.join("session.json");
    let test_storage_dir = temp_dir.join("archives");
    let _ = std::fs::create_dir_all(&test_storage_dir);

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
        config_path: Some(test_config_path),
        session_path: Some(test_session_path),
        ..Default::default()
    };
    app.compiled_filters = app.settings.compile_filters();
    app
}
