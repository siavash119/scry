#[cfg(test)]
mod suite {
use super::super::*;
use crate::plugin::PluginOutcome;
use scry_core::NavAction;
use crate::plugin::{PluginCore, PluginStateRef};
use crate::profile::PluginContext;
use crate::route::PluginRouteMeta;
use scry_core::ThemePreset;

struct QueryTestPlugin {
    id: &'static str,
}

impl PluginCore for QueryTestPlugin {
    type Route = String;
    type Settings = ();
    type Message = ();
    type TabState = ();

    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &'static str {
        self.id
    }

    fn supports_custom_container(&self) -> bool {
        self.id == "alpha"
    }

    fn init(
        &mut self,
        _ctx: &PluginContext,
        _settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        PluginTask::none()
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(format!("{}://{route}", self.id)),
            default_title: route.clone(),
            icon: "🔌".to_string(),
            display_type: self.id.to_string(),
        }
    }

    fn parse_url(
        &mut self,
        _input: &str,
        _active: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        None
    }

    fn update(
        &mut self,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
        _msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }
}

fn make_plugin_route(plugin_id: &str, slug: &str) -> PluginRoute {
    let route = slug.to_string();
    let meta = PluginRouteMeta {
        canonical_uri: Some(format!("{plugin_id}://{slug}")),
        default_title: slug.to_string(),
        icon: "🔌".to_string(),
        display_type: plugin_id.to_string(),
    };
    PluginRoute::from_typed(plugin_id, meta, &route).unwrap()
}

fn make_query_test_core(
    sandbox: &TestSandbox,
    initial_tree: Option<TabTree<PluginRoute>>,
    private_window: bool,
) -> ShellCore {
    let profile = ShellProfile::sandboxed("scry-test", "Scry Test", false, sandbox.root());
    let router = RuntimeRouter::new()
        .with_plugin(QueryTestPlugin { id: "alpha" })
        .with_plugin(QueryTestPlugin { id: "beta" });
    let mut custom_containers = HashSet::new();
    custom_containers.insert("alpha".to_string());
    let mut boot = ShellBoot::new(profile, router)
        .with_capabilities(HostCapabilities::headless())
        .with_custom_container_plugins(custom_containers)
        .private(private_window);
    if let Some(tree) = initial_tree {
        boot = boot.with_initial_tree(tree);
    }
    let (core, _fx) = ShellCore::boot(boot);
    core
}

#[test]
fn homogeneous_container_mode_controls_active_plugin_and_theme_colors() {
    let sandbox = TestSandbox::new("shell-core-container-theme");
    let mut tree = TabTree::<PluginRoute>::new();
    let container_id = tree.add_container(None, "Alpha Folder".to_string());
    let child_route = make_plugin_route("alpha", "item-1");
    let child_id = tree.add_tab(
        Some(container_id),
        "Alpha Item".to_string(),
        ShellTabKind::View(child_route),
    );
    tree.active_tab_id = Some(container_id);

    let mut core = make_query_test_core(&sandbox, Some(tree), false);
    let wid = core.workspace().focused_id().unwrap();

    let global_colors = core.settings().global_colors().clone();
    let light_colors = ThemePreset::Light.colors();
    assert_ne!(global_colors, light_colors);
    let _ = core
        .settings_mut()
        .set_plugin_theme_override("alpha", Some(ThemePreset::Light.id().to_string()));

    // Default ContainerViewMode::Auto on a homogeneous custom-container plugin resolves to
    // PluginMerged, activating the plugin's theme override.
    let win_tree = core.workspace().window(wid).unwrap().tab_tree();
    assert_eq!(
        core.resolved_container_view_mode(win_tree, container_id),
        Some(ContainerViewMode::PluginMerged)
    );
    assert_eq!(core.resolved_container_view_mode(win_tree, child_id), None);
    assert_eq!(core.active_plugin_for_window(wid), Some("alpha"));
    assert_eq!(core.content_colors_for_window(wid), light_colors);

    // Sidebar follows plugin override when keep_sidebar_global_theme is false.
    core.settings_mut().set_keep_sidebar_global(false);
    assert_eq!(core.sidebar_colors_for_window(wid), light_colors);

    // Sidebar stays on global theme when keep_sidebar_global_theme is true.
    core.settings_mut().set_keep_sidebar_global(true);
    assert_eq!(core.sidebar_colors_for_window(wid), global_colors);
    assert_eq!(core.content_colors_for_window(wid), light_colors);

    // Switching the container to FolderOverview drops active_plugin_for_window and reverts
    // content_colors_for_window to global colors.
    let _ = core.dispatch(ShellAction::SetContainerViewMode {
        container_id,
        mode: ContainerViewMode::FolderOverview,
    });
    let win_tree = core.workspace().window(wid).unwrap().tab_tree();
    assert_eq!(
        core.resolved_container_view_mode(win_tree, container_id),
        Some(ContainerViewMode::FolderOverview)
    );
    assert_eq!(core.active_plugin_for_window(wid), None);
    assert_eq!(core.content_colors_for_window(wid), global_colors);
    assert_eq!(core.sidebar_colors_for_window(wid), global_colors);

    // Switching to UnifiedFeed also keeps active_plugin_for_window None and uses global theme
    // even when keep_sidebar_global_theme is false.
    core.settings_mut().set_keep_sidebar_global(false);
    let _ = core.dispatch(ShellAction::SetContainerViewMode {
        container_id,
        mode: ContainerViewMode::UnifiedFeed,
    });
    let win_tree = core.workspace().window(wid).unwrap().tab_tree();
    assert_eq!(
        core.resolved_container_view_mode(win_tree, container_id),
        Some(ContainerViewMode::UnifiedFeed)
    );
    assert_eq!(core.active_plugin_for_window(wid), None);
    assert_eq!(core.content_colors_for_window(wid), global_colors);
    assert_eq!(core.sidebar_colors_for_window(wid), global_colors);

    // Switching explicitly back to PluginMerged re-enables the plugin theme override.
    let _ = core.dispatch(ShellAction::SetContainerViewMode {
        container_id,
        mode: ContainerViewMode::PluginMerged,
    });
    assert_eq!(core.active_plugin_for_window(wid), Some("alpha"));
    assert_eq!(core.content_colors_for_window(wid), light_colors);
    assert_eq!(core.sidebar_colors_for_window(wid), light_colors);
}

#[test]
fn window_title_formats_normal_private_blank_and_active_tabs() {
    let sandbox = TestSandbox::new("shell-core-window-title");

    // Normal window: blank tab with empty title, regular active tab, and private active tab.
    let mut normal_tree = TabTree::<PluginRoute>::new();
    let blank_id = normal_tree.add_tab(None, String::new(), ShellTabKind::Blank);
    let regular_id = normal_tree.add_tab(
        None,
        "Alpha Doc".to_string(),
        ShellTabKind::View(make_plugin_route("alpha", "doc")),
    );
    let priv_tab_id = normal_tree.add_private_tab(
        None,
        "Secret Doc".to_string(),
        ShellTabKind::View(make_plugin_route("alpha", "secret")),
    );
    normal_tree.active_tab_id = Some(blank_id);

    let mut normal_core = make_query_test_core(&sandbox, Some(normal_tree), false);
    let wid = normal_core.workspace().focused_id().unwrap();
    assert_eq!(normal_core.window_title(wid), "Scry Test");

    let _ = normal_core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: regular_id,
    });
    assert_eq!(normal_core.window_title(wid), "Scry Test - Alpha Doc");

    // Unknown window id falls back to focused window title.
    assert_eq!(
        normal_core.window_title(RuntimeWindowId(999_999)),
        "Scry Test - Alpha Doc"
    );

    let _ = normal_core.dispatch(ShellAction::SelectTab {
        window_id: Some(wid),
        tab_id: priv_tab_id,
    });
    assert_eq!(normal_core.window_title(wid), "Scry Test - 🕶️ Secret Doc");

    // Private window: blank tab and active tab (no duplicate glasses icon).
    let mut priv_tree = TabTree::<PluginRoute>::new();
    priv_tree.is_private_window = true;
    let priv_blank = priv_tree.add_private_tab(None, String::new(), ShellTabKind::Blank);
    let priv_doc = priv_tree.add_private_tab(
        None,
        "Private Doc".to_string(),
        ShellTabKind::View(make_plugin_route("alpha", "priv")),
    );
    priv_tree.active_tab_id = Some(priv_blank);

    let mut priv_core = make_query_test_core(&sandbox, Some(priv_tree), true);
    let pwid = priv_core.workspace().focused_id().unwrap();
    assert_eq!(priv_core.window_title(pwid), "Scry Test [Private]");

    let _ = priv_core.dispatch(ShellAction::SelectTab {
        window_id: Some(pwid),
        tab_id: priv_doc,
    });
    assert_eq!(
        priv_core.window_title(pwid),
        "Scry Test [Private] - Private Doc"
    );
}
}
