use iced::Widget;
use iced::widget::{container, mouse_area, row, Space};
use iced::{Element, Length};

use crate::gui::app::message::Message;
use crate::gui::app::IcedApp;
use crate::gui::components::content::ContentArea;
use crate::gui::components::quick_reply::{capture_focused_keyboard, QuickReplyPanel};
use crate::gui::components::settings_modal::SettingsModal;
use crate::gui::components::sidebar::Sidebar;

impl IcedApp {
    pub fn view_window(&self, window_id: iced::window::Id) -> Element<'_, Message> {
        if Some(window_id) == self.settings_window_id {
            return capture_focused_keyboard(
                SettingsModal::view_for_viewport(
                    &self.settings_modal,
                    &self.settings,
                    &self.active_palette,
                    self.settings_window_width,
                    self.settings_window_height,
                    true,
                )
                .map(Message::Settings)
                .boxed(),
            );
        }
        if Some(window_id) == self.quick_reply_window.detached_window_id {
            let target_id = self.quick_reply_target_tab_id();
            let target_state = target_id
                .and_then(|id| self.tab_states.get(&id))
                .unwrap_or(&self.default_state);
            let tab_kind = target_id
                .and_then(|id| self.tab_tree.nodes.get(&id))
                .map(|n| &n.kind)
                .unwrap_or(&crate::model::tab::TabKind::Container);
            return QuickReplyPanel::view(
                &target_state.draft,
                target_state.draft_comment_content.as_ref(),
                &target_state.you_posts,
                tab_kind,
                &self.quick_reply_window,
                self.cookie_store.has_active_pass(),
                true,
                self.quick_reply_window.width,
                self.quick_reply_window.height,
                &self.active_palette,
            )
            .map(Message::QuickReply)
            .boxed();
        }
        if let Some(win) = self.app_windows.get(&window_id) {
            return self.view_secondary_window(window_id, win);
        }
        if self.main_window_id.is_some() && Some(window_id) != self.main_window_id {
            return Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed();
        }
        self.view()
    }

    fn view_secondary_window<'a>(
        &'a self,
        window_id: iced::window::Id,
        win: &'a crate::gui::app::AppWindowState,
    ) -> Element<'a, Message> {
        let palette = &self.active_palette;
        let p = *palette;
        let sidebar = if win.sidebar_visible {
            let width = if self.settings.sidebar_width < 100.0 {
                250.0
            } else {
                self.settings.sidebar_width
            };
            let drop_target = if self.drop_target_window == Some(window_id) {
                self.drop_target
            } else {
                None
            };
            let params = crate::gui::components::sidebar::SidebarViewParams {
                tab_tree: &win.tab_tree,
                url_input: &win.sidebar_url_input,
                is_history_open: win.is_history_open,
                context_menu_tab: win.context_menu_tab,
                renaming_tab: win.renaming_tab,
                renaming_title: &win.renaming_title,
                drop_target,
            };
            Some(
                capture_focused_keyboard(
                    Sidebar::view_for_window(self, params, width)
                        .map(Message::Sidebar)
                        .boxed(),
                )
                .map(move |msg| Message::WindowScoped(window_id, Box::new(msg)))
                .boxed(),
            )
        } else {
            None
        };

        let active_state = win
            .tab_tree
            .active_tab_id
            .and_then(|id| self.tab_states.get(&id))
            .unwrap_or(&self.default_state);

        let content_area =
            ContentArea::view_for_tree(self, &win.tab_tree, win.is_search_open, active_state)
                .map(move |msg| Message::WindowScoped(window_id, Box::new(msg)))
                .boxed();

        let mut main_body = row![].width(Length::Fill).height(Length::Fill);
        if let Some(s) = sidebar {
            main_body = main_body.push(s);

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
            .on_press(Message::WindowScoped(
                window_id,
                Box::new(Message::SidebarResizeStarted),
            ))
            .on_release(Message::WindowScoped(
                window_id,
                Box::new(Message::SidebarResizeEnded),
            ))
            .on_double_click(Message::WindowScoped(
                window_id,
                Box::new(Message::SidebarResizeReset),
            ));

            main_body = main_body.push(resizer.boxed());
        }
        main_body = main_body.push(content_area);

        let base_layout = container(main_body)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                ..Default::default()
            });

        iced::widget::Stack::with_children(vec![base_layout.boxed()])
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    }

    pub fn view(&self) -> Element<'_, Message> {
        let palette = &self.active_palette;
        let p = *palette;
        let sidebar = if self.sidebar_visible {
            let width = if self.settings.sidebar_width < 100.0 {
                250.0
            } else {
                self.settings.sidebar_width
            };
            Some(capture_focused_keyboard(
                Sidebar::view(self, width).map(Message::Sidebar).boxed(),
            ))
        } else {
            None
        };

        let active_state = self
            .tab_tree
            .active_tab_id
            .and_then(|id| self.tab_states.get(&id))
            .unwrap_or(&self.default_state);

        let content_area = ContentArea::view(self, active_state);

        let mut main_body = row![].width(Length::Fill).height(Length::Fill);
        if let Some(s) = sidebar {
            main_body = main_body.push(s);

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
            .on_press(Message::SidebarResizeStarted)
            .on_release(Message::SidebarResizeEnded)
            .on_double_click(Message::SidebarResizeReset);

            main_body = main_body.push(resizer.boxed());
        }
        main_body = main_body.push(content_area);

        let base_layout = container(main_body)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                ..Default::default()
            });

        let mut layers: Vec<Element<'_, Message>> = vec![base_layout.boxed()];

        if self.quick_reply_window.detached_window_id.is_none()
            && let Some(target_id) = self.quick_reply_target_tab_id()
            && let Some(state) = self.tab_states.get(&target_id)
            && state.draft.is_open
            && let Some(node) = self.tab_tree.nodes.get(&target_id)
        {
            layers.push(
                QuickReplyPanel::view(
                    &state.draft,
                    state.draft_comment_content.as_ref(),
                    &state.you_posts,
                    &node.kind,
                    &self.quick_reply_window,
                    self.cookie_store.has_active_pass(),
                    false,
                    self.window_width,
                    self.window_height,
                    &self.active_palette,
                )
                .map(Message::QuickReply)
                .boxed(),
            );
        }

        if self.settings_modal.is_open && self.settings_window_id.is_none() {
            layers.push(capture_focused_keyboard(
                SettingsModal::view_for_viewport(
                    &self.settings_modal,
                    &self.settings,
                    &self.active_palette,
                    self.window_width,
                    self.window_height,
                    false,
                )
                .map(Message::Settings)
                .boxed(),
            ));
        }

        // Always wrap in `Stack` even when `layers.len() == 1` so opening/closing Quick Reply (`q`/`Q`)
        // or the Settings modal never changes the root widget type from `Container` to `Stack`
        // (which would cause Iced's widget tree diff to recreate child `Scrollable` states and reset scroll to top).
        iced::widget::Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    }
}
