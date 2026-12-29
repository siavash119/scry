use iced::widget::{Space, column, container, mouse_area, row};
use iced::{Element, Length, Widget};
use scry_core::{ContainerViewMode, ShellTabKind, TabId, TabTree, WorkspaceWindow};

use crate::default_views::{
    UnifiedFeedViewContext, view_blank_tab_from_model, view_container_unified_feed,
    view_dormant_plugin_tab_from_model, view_unclaimed_url_tab_from_model,
};
use crate::dockable_panel::{DockablePanelId, view_detached_panel, view_docked_panel};
use crate::input_capture::capture_focused_keyboard;
use crate::plugin::{PluginRoute, PluginViewContext};
use crate::search_bar::SearchBar;
use crate::settings_controller::SettingsSurface;
use crate::sidebar::Sidebar;
use crate::theme::{AppPalette, CustomColorsExt, palette_to_iced_theme};
use crate::workspace::RuntimeWindowId;

use super::{BrowserShell, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH, ShellMessage};

impl BrowserShell {
    // --- Theme & Window Titles ---

    pub fn global_palette(&self) -> AppPalette {
        self.core.settings().global_colors().to_palette()
    }

    pub fn content_palette_for_plugin(&self, plugin_id: Option<&str>) -> AppPalette {
        self.core.settings().content_colors(plugin_id).to_palette()
    }

    pub fn content_palette_for_tree(&self, tab_tree: &TabTree<PluginRoute>) -> AppPalette {
        self.core.content_colors_for_tree(tab_tree).to_palette()
    }

    pub fn sidebar_palette_for_tree(&self, tab_tree: &TabTree<PluginRoute>) -> AppPalette {
        self.core.sidebar_colors_for_tree(tab_tree).to_palette()
    }

    pub fn theme(&self, window_id: iced::window::Id) -> iced::Theme {
        let app_name = &self.core.settings().profile().app_name;
        if self.settings_chrome.is_window(window_id) {
            let pal = self.global_palette();
            return palette_to_iced_theme(app_name, &pal);
        }
        if let Some((panel_id, _)) = self.find_detached_panel_by_window(window_id) {
            let pal = self.content_palette_for_plugin(Some(&panel_id.plugin_id));
            return palette_to_iced_theme(app_name, &pal);
        }
        let pal = if let Some(win) = self
            .window(window_id)
            .or_else(|| self.core.workspace().focused_window())
        {
            self.content_palette_for_tree(win.tab_tree())
        } else {
            self.global_palette()
        };
        palette_to_iced_theme(app_name, &pal)
    }

    pub fn window_title(&self, window_id: iced::window::Id) -> String {
        let app_name = &self.core.settings().profile().app_name;
        if self.settings_chrome.is_window(window_id) {
            return format!("{app_name} — Settings");
        }
        if let Some((panel_id, panel_state)) = self.find_detached_panel_by_window(window_id) {
            let target_tab = panel_id
                .tab_id
                .or(panel_state.pinned_tab_id)
                .or_else(|| self.focused_tree().and_then(|t| t.active_tab_id));
            let pal = self.content_palette_for_plugin(Some(&panel_id.plugin_id));
            if let Some(content) = self.views.view_plugin_panel(
                self.core.router(),
                self.core.workspace(),
                &panel_id.plugin_id,
                &panel_id.panel_key,
                target_tab,
                &self.media_cache,
                iced::Size::new(panel_state.width, panel_state.height),
                true,
                pal,
                self.core.settings(),
                self.core.settings().profile().is_standalone,
            ) {
                return format!("{app_name} — {}", content.title);
            }
            return format!("{app_name} — {}", panel_id.panel_key);
        }
        self.to_runtime_wid(window_id)
            .or_else(|| self.core.workspace().focused_id())
            .map(|rid| self.core.window_title(rid))
            .unwrap_or_else(|| app_name.clone())
    }

    pub fn title(&self) -> String {
        if let Some(id) = self.focused_window_id() {
            self.window_title(id)
        } else {
            self.core.settings().profile().app_name.clone()
        }
    }

    // --- Rendering (`view`, `view_window`, `view_settings_window`, `subscription`) ---

    pub fn view(&self) -> Element<'_, ShellMessage> {
        let wid = self.focused_window_id();
        let Some(win) = self.core.workspace().focused_window() else {
            return Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed();
        };
        let content_pal = self.content_palette_for_tree(win.tab_tree());
        let sidebar_pal = self.sidebar_palette_for_tree(win.tab_tree());
        self.render_window_chrome(wid, win, sidebar_pal, content_pal)
    }

    pub fn view_settings_window(&self) -> Element<'_, ShellMessage> {
        let settings_el = self.settings_chrome.view_settings(
            self.core.settings(),
            SettingsSurface::Window,
            self.router(),
            ShellMessage::Settings,
            |event, is_standalone_window| ShellMessage::ShellSettingsDeclarative {
                event,
                is_standalone_window,
            },
            |event, is_standalone_window| ShellMessage::SettingsSearchDeclarative {
                event,
                is_standalone_window,
            },
            ShellMessage::Plugin,
        );
        crate::media::wrap_iced_autoscroll_root(settings_el)
    }

    pub fn view_window(&self, window_id: iced::window::Id) -> Element<'_, ShellMessage> {
        if self.settings_chrome.is_window(window_id) {
            return self.view_settings_window();
        }
        if let Some((panel_id, panel_state)) = self.find_detached_panel_by_window(window_id) {
            let pal = self.content_palette_for_plugin(Some(&panel_id.plugin_id));
            let target_tab = panel_id
                .tab_id
                .or(panel_state.pinned_tab_id)
                .or_else(|| self.focused_tree().and_then(|t| t.active_tab_id));
            if let Some(content) = self.views.view_plugin_panel(
                self.core.router(),
                self.core.workspace(),
                &panel_id.plugin_id,
                &panel_id.panel_key,
                target_tab,
                &self.media_cache,
                iced::Size::new(panel_state.width, panel_state.height),
                true,
                pal,
                self.core.settings(),
                self.core.settings().profile().is_standalone,
            ) {
                let mapped_content = content
                    .smooth_wheel_scrolling(self.core.settings().smooth_wheel_scrolling)
                    .map(ShellMessage::Plugin);
                let pid_owned = panel_id.clone();
                let allow_pin = !panel_id.is_tab_scoped()
                    && (target_tab.is_some() || panel_state.pinned_tab_id.is_some());
                let rendered = view_detached_panel(
                    panel_state,
                    mapped_content,
                    allow_pin,
                    move |action| ShellMessage::DockablePanel {
                        window_id: Some(window_id),
                        panel_id: pid_owned.clone(),
                        action,
                    },
                    &pal,
                );
                return crate::media::wrap_iced_autoscroll_root(capture_focused_keyboard(rendered));
            }
            return Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed();
        }
        if let Some(win) = self.window(window_id) {
            let content_pal = self.content_palette_for_tree(win.tab_tree());
            let sidebar_pal = self.sidebar_palette_for_tree(win.tab_tree());
            let el = self.render_window_chrome(Some(window_id), win, sidebar_pal, content_pal);
            if self.focused_window_id() == Some(window_id) {
                return el;
            }
            return el
                .map(move |msg| ShellMessage::WindowScoped(window_id, Box::new(msg)))
                .boxed();
        }
        if self.primary_os_window_opened {
            return Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed();
        }
        self.view()
    }

    fn render_window_chrome<'a>(
        &'a self,
        window_id: Option<iced::window::Id>,
        win: &'a WorkspaceWindow<PluginRoute>,
        sidebar_palette: AppPalette,
        content_palette: AppPalette,
    ) -> Element<'a, ShellMessage> {
        let tab_tree = win.tab_tree();
        let window_size = iced::Size::new(win.geometry.width, win.geometry.height);
        let sidebar_visible = win.geometry.sidebar_visible;
        let runtime_wid = window_id
            .and_then(|wid| self.to_runtime_wid(wid))
            .or_else(|| self.core.workspace().focused_id());
        let surf_id = runtime_wid.map_or(0, |rid| rid.as_u64());
        self.media_cache.store().begin_surface_pass(surf_id);
        let chrome = runtime_wid.map(|rid| self.core.window_chrome(rid));
        let is_search_open = chrome.is_some_and(|c| c.is_search_open);

        let p = content_palette;
        let sb_p = sidebar_palette;
        let sidebar_width = self
            .core
            .settings()
            .sidebar_width
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);

        let sidebar_elem = if sidebar_visible
            && let Some(rid) = runtime_wid
            && let Some(sb_model) = self.core.sidebar_view_model(rid)
        {
            let drop_target = if self.drop_target_window == window_id
                || (window_id == self.focused_window_id() && self.drop_target_window.is_none())
            {
                self.drop_target
            } else {
                None
            };
            let sb_scroll = self
                .sidebar_scroll_viewports
                .get(&rid)
                .copied()
                .unwrap_or_default();
            let sb_view = Sidebar::view_from_model(
                &sb_model,
                tab_tree,
                window_id,
                self.dragged_tab,
                drop_target,
                sb_p,
                self.tab_blink.as_ref(),
                sidebar_width,
                sb_scroll,
            )
            .map(ShellMessage::Sidebar)
            .boxed();
            Some(
                container(capture_focused_keyboard(sb_view))
                    .width(Length::Fixed(sidebar_width))
                    .height(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(sb_p.bg_surface.into()),
                        ..Default::default()
                    })
                    .boxed(),
            )
        } else {
            None
        };

        let active_pane_inner: Element<'a, ShellMessage> =
            if let Some(active_tab) = tab_tree.get_active_tab() {
                let is_priv = tab_tree.is_private_window || active_tab.is_private;
                let search_state = self.core.search_state(active_tab.id);
                let eff_scale_factor = window_id
                    .or_else(|| self.focused_window_id())
                    .map(|wid| self.window_scale_factor(wid))
                    .unwrap_or(1.0)
                    * self.ui_scale();
                let hint_mode = runtime_wid.and_then(|wid| self.core.hint_mode_for_window(wid));
                let view_ctx = PluginViewContext {
                    is_private: is_priv,
                    search: search_state,
                    hint_mode,
                    palette: p,
                    window_size,
                    sidebar_width: if sidebar_visible { sidebar_width } else { 0.0 },
                    scale_factor: eff_scale_factor,
                    ui_font_size: self
                        .core
                        .settings()
                        .shell_settings()
                        .ui_font_size,
                    post_font_size: self
                        .core
                        .settings()
                        .shell_settings()
                        .effective_post_font_size(),
                    image_scaling_mode: self.core.settings().image_scaling_mode,
                    timestamp_display_mode: self
                        .core
                        .settings()
                        .shell_settings()
                        .timestamp_display_mode,
                    scroll: self.core.settings().shell_settings().scroll_prefs(),
                    smooth_wheel_scrolling: self.core.settings().smooth_wheel_scrolling,
                    smooth_keyboard_scrolling: self.core.settings().smooth_keyboard_scrolling,
                    quote_hover_preview: self
                        .core
                        .quote_hover_preview_enabled_for_window(runtime_wid),
                    modifiers: self.current_modifiers,
                };
                match &active_tab.kind {
                    ShellTabKind::Blank => {
                        let model = self.core.blank_tab_view_model(is_priv);
                        view_blank_tab_from_model(&model, &p)
                            .map(ShellMessage::DefaultView)
                            .boxed()
                    }
                    ShellTabKind::Container => {
                        self.render_container_pane(runtime_wid, active_tab.id, tab_tree, view_ctx, &p)
                    }
                    ShellTabKind::View(route) => {
                        if route.is_settings() {
                            let sec = route.settings_section().unwrap_or("appearance");
                            let vis_sb = if sidebar_visible {
                                sidebar_width + 5.0
                            } else {
                                0.0
                            };
                            let surface_size = iced::Size::new(
                                (window_size.width - vis_sb).max(320.0),
                                window_size.height.max(320.0),
                            );
                            self.settings_chrome.view_settings(
                                self.core.settings(),
                                SettingsSurface::Tab {
                                    section: sec,
                                    surface_size,
                                },
                                self.router(),
                                ShellMessage::Settings,
                                |event, is_standalone_window| {
                                    ShellMessage::ShellSettingsDeclarative {
                                        event,
                                        is_standalone_window,
                                    }
                                },
                                |event, is_standalone_window| {
                                    ShellMessage::SettingsSearchDeclarative {
                                        event,
                                        is_standalone_window,
                                    }
                                },
                                ShellMessage::Plugin,
                            )
                        } else if route.is_archive() {
                            crate::archive_explorer::view_archive_explorer_scaled(
                                self.core.archive_explorer(),
                                &self.archive_stream,
                                &self.media_cache,
                                crate::UiChromeContext::new(content_palette, view_ctx.ui_font_size),
                                view_ctx.window_size.height,
                                self.core.settings().smooth_wheel_scrolling,
                                move |a| ShellMessage::ArchiveExplorer(window_id, a),
                                ShellMessage::ArchiveExplorerStream,
                            )
                        } else if let Some(unclaimed_url) = route.unclaimed_url() {
                            let model = self.core.unclaimed_url_view_model(unclaimed_url);
                            view_unclaimed_url_tab_from_model(&model, &p)
                                .map(ShellMessage::DefaultView)
                                .boxed()
                        } else if !self.core.router().is_plugin_enabled(
                            &route.plugin_id,
                            self.core.settings(),
                            self.core.settings().profile().is_standalone,
                        ) {
                            let model = self
                                .core
                                .dormant_plugin_view_model(&route.plugin_id, &active_tab.title);
                            view_dormant_plugin_tab_from_model(&model, &p)
                                .map(ShellMessage::DefaultView)
                                .boxed()
                        } else {
                            self.views
                                .view_route(
                                    self.core.router(),
                                    self.core.workspace(),
                                    active_tab.id,
                                    route,
                                    &self.media_cache,
                                    view_ctx,
                                )
                                .map(ShellMessage::Plugin)
                                .boxed()
                        }
                    }
                }
            } else {
                let model = self.core.blank_tab_view_model(tab_tree.is_private_window);
                view_blank_tab_from_model(&model, &p)
                    .map(ShellMessage::DefaultView)
                    .boxed()
            };

        let active_pane = capture_focused_keyboard(active_pane_inner);
        let mut content_col = column![active_pane]
            .width(Length::Fill)
            .height(Length::Fill);

        if is_search_open {
            let (query, highlight_enabled, status) =
                if let Some(active_id) = tab_tree.active_tab_id {
                    let st = self.core.search_state(active_id);
                    let q = st.map(|s| s.query.as_str()).unwrap_or("");
                    let hl = st.is_some_and(|s| s.highlight_enabled);
                    let status = if self.resolved_container_view_mode(tab_tree, active_id)
                        == Some(ContainerViewMode::UnifiedFeed)
                    {
                        self.unified_feed_search_status_for_tree(tab_tree, active_id, q)
                    } else if let Some(pid) = self.active_plugin_for_tree(tab_tree) {
                        self.core.router().search_status(
                            self.core.workspace(),
                            pid,
                            active_id,
                            q,
                            self.core.media_store(),
                        )
                    } else {
                        Default::default()
                    };
                    (q, hl, status)
                } else {
                    ("", false, Default::default())
                };
            let bar = capture_focused_keyboard(
                SearchBar::view_for_window_scaled(
                    window_id,
                    query,
                    status.match_count,
                    status.current_match_idx,
                    highlight_enabled,
                    self.core.settings().shell_settings().ui_font_size,
                    &p,
                )
                .map(ShellMessage::SearchBar)
                .boxed(),
            );
            content_col = content_col.push(bar);
        }

        // Always keep `content_col` at child index 1 inside `main_body` so toggling the sidebar
        // (`Ctrl+b`) never shifts the active tab's `scrollable` widget path in Iced's `Tree::diff`.
        let mut sidebar_children: Vec<Element<'_, ShellMessage>> = Vec::with_capacity(2);
        if let Some(s) = sidebar_elem {
            sidebar_children.push(s);

            let is_resizing = self.is_resizing_sidebar;
            let resizer = mouse_area(
                container(Space::new())
                    .width(Length::Fixed(5.0))
                    .height(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: if is_resizing {
                            Some(p.accent.into())
                        } else {
                            Some(p.border_color.into())
                        },
                        ..Default::default()
                    }),
            )
            .interaction(iced::mouse::Interaction::ResizingHorizontally)
            .on_press(ShellMessage::SidebarResizeStarted)
            .on_release(ShellMessage::SidebarResizeEnded)
            .on_double_click(ShellMessage::SidebarWidthReset);

            sidebar_children.push(resizer.boxed());
        }
        let sidebar_slot = iced::widget::Row::with_children(sidebar_children)
            .width(Length::Shrink)
            .height(Length::Fill)
            .boxed();

        // Docked right-edge ContextSidebar at child index 2 (after `content_col` at index 1)
        // so toggling either sidebar never shifts the active tab's scrollable widget path.
        let mut ctx_children: Vec<Element<'_, ShellMessage>> = Vec::with_capacity(1);
        if let Some(wid) = runtime_wid {
            let ctx_vm = self.core.project_context_sidebar(wid);
            let ui_font_size = self.core.settings().shell_settings().ui_font_size;
            if let Some(ctx_elem) = crate::context_sidebar::view_context_sidebar(
                ctx_vm,
                p,
                ui_font_size,
                self.is_resizing_context_sidebar,
                self.is_resizing_context_sidebar_split,
                crate::context_sidebar::ContextSidebarCallbacks {
                    on_action: std::sync::Arc::new(move |action| {
                        ShellMessage::ContextSidebar(window_id, action)
                    }),
                    on_width_resize_started: ShellMessage::ContextSidebarWidthResizeStarted,
                    on_width_resize_ended: ShellMessage::ContextSidebarWidthResizeEnded,
                    on_width_reset: ShellMessage::ContextSidebarWidthReset,
                    on_split_resize_started: ShellMessage::ContextSidebarSplitResizeStarted,
                    on_split_resize_ended: ShellMessage::ContextSidebarSplitResizeEnded,
                },
            ) {
                ctx_children.push(ctx_elem);
            }
        }
        let context_sidebar_slot = iced::widget::Row::with_children(ctx_children)
            .width(Length::Shrink)
            .height(Length::Fill)
            .boxed();

        let main_body = row![sidebar_slot, content_col.boxed(), context_sidebar_slot]
            .width(Length::Fill)
            .height(Length::Fill);

        let base = container(main_body)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                ..Default::default()
            })
            .boxed();

        let mut layers = vec![base];
        let is_focused_win = window_id == self.focused_window_id();
        let active_tab_id = tab_tree.active_tab_id;
        let can_detach = self.can_detach_panels();
        let mut candidate_panels: Vec<&DockablePanelId> = self
            .panel_ui
            .iter()
            .filter(|(id, st)| {
                if !st.is_open || (st.is_detached && can_detach) {
                    return false;
                }
                if let Some(tid) = id.tab_id {
                    active_tab_id == Some(tid)
                } else if let Some(ptid) = st.pinned_tab_id {
                    tab_tree.nodes.contains_key(&ptid)
                } else {
                    is_focused_win
                }
            })
            .map(|(id, _)| id)
            .collect();
        candidate_panels.sort_by(|a, b| {
            (&a.plugin_id, &a.panel_key, a.tab_id).cmp(&(&b.plugin_id, &b.panel_key, b.tab_id))
        });

        for panel_id in candidate_panels {
            if let Some(panel_state) = self.panel_ui.get(panel_id) {
                let target_tab = panel_id
                    .tab_id
                    .or(panel_state.pinned_tab_id)
                    .or(active_tab_id);
                let panel_pal = self.content_palette_for_plugin(Some(&panel_id.plugin_id));
                if let Some(content) = self.views.view_plugin_panel(
                    self.core.router(),
                    self.core.workspace(),
                    &panel_id.plugin_id,
                    &panel_id.panel_key,
                    target_tab,
                    &self.media_cache,
                    window_size,
                    false,
                    panel_pal,
                    self.core.settings(),
                    self.core.settings().profile().is_standalone,
                ) {
                    let mapped_content = content
                        .smooth_wheel_scrolling(self.core.settings().smooth_wheel_scrolling)
                        .map(ShellMessage::Plugin);
                    let pid_owned = panel_id.clone();
                    let allow_pin = !panel_id.is_tab_scoped()
                        && (target_tab.is_some() || panel_state.pinned_tab_id.is_some());
                    layers.push(view_docked_panel(
                        panel_state,
                        mapped_content,
                        allow_pin,
                        move |action| ShellMessage::DockablePanel {
                            window_id,
                            panel_id: pid_owned.clone(),
                            action,
                        },
                        &panel_pal,
                    ));
                }
            }
        }

        let shell_ui_pt = self.core.settings().shell_settings().ui_font_size;
        let shell_chrome = crate::UiChromeContext::new(content_palette, shell_ui_pt);
        if self.core.quick_switcher().is_open
            && self.core.quick_switcher().window_id == runtime_wid
        {
            layers.push(
                crate::quick_switcher::view_quick_switcher_with_scroll_scaled(
                    window_id,
                    self.core.quick_switcher(),
                    shell_chrome,
                    self.quick_switcher_scroll_y,
                    move |a| ShellMessage::QuickSwitcher(window_id, a),
                    |y| Some(ShellMessage::QuickSwitcherScrolled(y)),
                ),
            );
        }

        if self.core.open_tabs_search().is_open
            && self.core.open_tabs_search().window_id == runtime_wid
        {
            layers.push(
                crate::open_tabs_search::view_open_tabs_search_with_scroll_scaled(
                    window_id,
                    self.core.open_tabs_search(),
                    shell_chrome,
                    self.open_tabs_search_scroll_y,
                    move |a| ShellMessage::OpenTabsSearch(window_id, a),
                    |y| Some(ShellMessage::OpenTabsSearchScrolled(y)),
                ),
            );
        }

        if self.core.keybind_help().is_open && self.core.keybind_help().window_id == runtime_wid {
            layers.push(
                crate::keybind_help::view_keybind_help_scaled(
                    window_id,
                    self.core.keybind_help(),
                    shell_ui_pt,
                    content_palette,
                )
                .map(move |a| ShellMessage::KeybindHelp(window_id, a))
                .boxed(),
            );
        }

        if let Some(wid) = runtime_wid
            && self.core.media_lightbox().is_open
            && self.core.media_lightbox().window_id == Some(wid)
        {
            let lightbox_sf = window_id
                .or_else(|| self.focused_window_id())
                .map(|w| self.window_scale_factor(w))
                .unwrap_or(1.0)
                * self.ui_scale();
            layers.push(crate::media_lightbox::view_media_lightbox_with_options(
                self.core.media_lightbox(),
                &self.media_cache,
                crate::media_lightbox::LightboxViewOptions {
                    chrome: shell_chrome,
                    modifiers: self.current_modifiers,
                    image_scaling_mode: self.core.settings().shell_settings().image_scaling_mode,
                    scale_factor: lightbox_sf,
                    filmstrip_viewport: self.lightbox_filmstrip_viewport,
                },
                ShellMessage::MediaLightbox,
            ));
        }

        if let Some(wid) = runtime_wid
            && let Some(hm) = self.core.hint_mode_for_window(wid)
        {
            layers.push(crate::hint_mode::view_hint_mode_status_pill_scaled(
                hm,
                shell_ui_pt,
                &content_palette,
            ));
        }

        if let Some(active_id) = tab_tree.active_tab_id
            && let Some(toast) = self.core.tab_toast(active_id)
        {
            let toast_bg = content_palette.bg_card;
            let toast_border = content_palette.border_color;
            let fg = match toast.tone {
                scry_core::TabToastTone::Progress | scry_core::TabToastTone::Info => {
                    content_palette.accent
                }
                scry_core::TabToastTone::Success => content_palette.accent_green,
                scry_core::TabToastTone::Warning => content_palette.accent_orange,
                scry_core::TabToastTone::Error => content_palette.danger,
            };
            let toast_pt = crate::toolbar::scaled_toolbar_pt(12.0, shell_ui_pt);
            let dismiss_btn = crate::icons::ghost_icon_button(
                scry_core::IconId::Xmark,
                crate::toolbar::scaled_toolbar_pt(11.0, shell_ui_pt),
                &content_palette,
                None,
                "Dismiss",
                ShellMessage::DismissTabScreenshotStatus(active_id),
            );
            let toast_text_w = (crate::universal_card::measure_exact_text_size(
                &toast.message,
                toast_pt,
                520.0,
            )
            .width
            .ceil()
                + 4.0)
                .clamp(24.0, 524.0);
            let toast_pill = container(
                row![
                    crate::icons::icon(toast.icon, toast_pt, fg),
                    iced::widget::text(toast.message.clone())
                        .size(toast_pt)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                        .color(fg)
                        .width(Length::Fixed(toast_text_w)),
                    dismiss_btn,
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center),
            )
            .padding([6, 12])
            .style(move |_theme| container::Style {
                background: Some(toast_bg.into()),
                border: iced::Border {
                    color: toast_border,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                shadow: iced::Shadow {
                    color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.28),
                    offset: iced::Vector::new(0.0, 2.0),
                    blur_radius: 8.0,
                },
                ..Default::default()
            });
            layers.push(
                container(toast_pill)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Center)
                    .align_y(iced::alignment::Vertical::Bottom)
                    .padding(14)
                    .boxed(),
            );
        }

        if let Some(count) = self.core.pending_count_prefix() {
            let hud_bg = content_palette.bg_card;
            let hud_border = content_palette.border_color;
            let hud_fg = content_palette.accent;
            let pill = container(
                iced::widget::text(count.to_string())
                    .size(crate::toolbar::scaled_toolbar_pt(13.0, shell_ui_pt))
                    .font(iced::Font::MONOSPACE)
                    .style(move |_| iced::widget::text::Style {
                        color: Some(hud_fg),
                        selection: None,
                    }),
            )
            .padding([4, 10])
            .style(move |_| container::Style {
                background: Some(hud_bg.into()),
                border: iced::Border {
                    color: hud_border,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            });
            layers.push(
                container(pill)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Right)
                    .align_y(iced::alignment::Vertical::Bottom)
                    .padding(14)
                    .boxed(),
            );
        }

        self.media_cache.store().finish_surface_pass(surf_id);
        self.media_cache.sync_evictions();
        crate::media::wrap_iced_autoscroll_root(
            iced::widget::Stack::with_children(layers)
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed(),
        )
    }

    pub fn effective_container_view_mode(&self, container_id: TabId) -> Option<ContainerViewMode> {
        let tab_tree = self
            .core
            .workspace()
            .window_containing_tab(container_id)
            .and_then(|wid| self.core.workspace().window(wid))
            .map(|w| w.tab_tree())?;
        self.resolved_container_view_mode(tab_tree, container_id)
    }

    fn render_container_pane<'a>(
        &'a self,
        runtime_wid: Option<RuntimeWindowId>,
        container_id: TabId,
        tab_tree: &'a TabTree<PluginRoute>,
        view_ctx: PluginViewContext<'a>,
        palette: &AppPalette,
    ) -> Element<'a, ShellMessage> {
        let p = *palette;
        let resolved_wid = runtime_wid.or_else(|| self.core.workspace().window_containing_tab(container_id));
        let Some(wid) = resolved_wid else {
            let rows = scry_runtime::project_folder_overview_rows(tab_tree, container_id);
            let folder_title = tab_tree
                .nodes
                .get(&container_id)
                .map(|n| n.title.as_str())
                .unwrap_or("Container");
            return crate::default_views::view_container_overview_from_rows_scaled(
                container_id,
                folder_title,
                &rows,
                None,
                view_ctx.smooth_wheel_scrolling,
                view_ctx.ui_font_size,
                &p,
            )
            .map(ShellMessage::DefaultView)
            .boxed();
        };
        let Some(surface) = self.core.container_surface_view_model(wid, container_id) else {
            let rows = self.core.folder_overview_rows(wid, container_id);
            return crate::default_views::view_container_overview_from_rows_scaled(
                container_id,
                "Container",
                &rows,
                None,
                view_ctx.smooth_wheel_scrolling,
                view_ctx.ui_font_size,
                &p,
            )
            .map(ShellMessage::DefaultView)
            .boxed();
        };

        let mode_bar = crate::default_views::build_container_mode_bar_from_model_scaled(
            &surface.mode_bar,
            &p,
            view_ctx.ui_font_size,
        );

        match surface.mode_bar.resolved_mode {
            ContainerViewMode::PluginMerged => {
                if let Some((pid, descendants)) =
                    self.core.homogeneous_container_plugin(tab_tree, container_id)
                    && let Some(custom_el) = self.views.view_custom_container(
                        self.core.router(),
                        self.core.workspace(),
                        pid,
                        container_id,
                        &descendants,
                        &self.media_cache,
                        view_ctx,
                    )
                {
                    return column![
                        mode_bar.map(ShellMessage::DefaultView).boxed(),
                        custom_el.map(ShellMessage::Plugin).boxed(),
                    ]
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .boxed();
                }
                let rows = self.core.folder_overview_rows(wid, container_id);
                crate::default_views::view_container_overview_from_rows_scaled(
                    container_id,
                    &surface.folder_title,
                    &rows,
                    Some(mode_bar),
                    view_ctx.smooth_wheel_scrolling,
                    view_ctx.ui_font_size,
                    &p,
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            }
            ContainerViewMode::UnifiedFeed => {
                let stream_ctrl = self
                    .feed_ui
                    .get(container_id)
                    .unwrap_or(&self.empty_unified_feed);
                view_container_unified_feed(
                    container_id,
                    &surface.folder_title,
                    &surface.feed_items,
                    surface.newest_first,
                    stream_ctrl,
                    UnifiedFeedViewContext {
                        search: view_ctx.search,
                        mode_bar: Some(mode_bar),
                        media_cache: &self.media_cache,
                        image_scaling_mode: view_ctx.image_scaling_mode,
                        timestamp_display_mode: view_ctx.timestamp_display_mode,
                        scale_factor: view_ctx.scale_factor,
                        ui_font_size: view_ctx.ui_font_size,
                        post_font_size: view_ctx.post_font_size,
                        smooth_wheel_scrolling: view_ctx.smooth_wheel_scrolling,
                        card_width_mode: surface.card_width_mode,
                        max_card_width: surface.max_card_width,
                        media_only: surface.media_only,
                        selected_count: surface.selected_count,
                        selected_only: surface.selected_only,
                        filter_query: self.core.unified_feed_filter_query(container_id),
                        collapsed_stub_reasons: surface.collapsed_stub_reasons,
                        child_tab_count: surface.child_tab_count,
                        refresh_wave: self.core.unified_feed_refresh_wave(container_id),
                        modifiers: view_ctx.modifiers,
                        is_private: view_ctx.is_private,
                        hint_mode: view_ctx.hint_mode,
                        palette: p,
                    },
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            }
            ContainerViewMode::FolderOverview | ContainerViewMode::Auto => {
                let rows = self.core.folder_overview_rows(wid, container_id);
                crate::default_views::view_container_overview_from_rows_scaled(
                    container_id,
                    &surface.folder_title,
                    &rows,
                    Some(mode_bar),
                    view_ctx.smooth_wheel_scrolling,
                    view_ctx.ui_font_size,
                    &p,
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            }
        }
    }
}
