use rschan::gui::app::IcedApp;
use rschan::model::settings::AppSettings;
use rschan::model::tab::{TabKind, TabTree};

pub fn create_test_app() -> IcedApp {
    let mut tree = TabTree::new();
    let default_id = tree.add_tab(
        None,
        "/g/ - Technology".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    tree.select_tab(default_id);
    let (mut app, _) = IcedApp::new_with_tree(tree);
    app.settings = AppSettings::default();
    app.compiled_filters = app.settings.compile_filters();
    app
}
