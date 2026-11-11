use iced::Widget;
use iced::widget::{container, mouse_area, row, stack, Space};
use iced::{Element, Length};

use crate::gui::app::message::Message;
use crate::gui::app::IcedApp;
use crate::gui::components::content::ContentArea;
use crate::gui::components::settings_modal::SettingsModal;
use crate::gui::components::sidebar::Sidebar;

impl IcedApp {
    pub fn view(&self) -> Element<'_, Message> {
        let palette = &self.active_palette;
        let p = *palette;
        let sidebar = if self.sidebar_visible {
            let width = if self.settings.sidebar_width < 100.0 {
                250.0
            } else {
                self.settings.sidebar_width
            };
            Some(Sidebar::view(self, width).map(Message::Sidebar).boxed())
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

        if self.settings_modal.is_open {
            stack![
                base_layout,
                SettingsModal::view(&self.settings_modal, &self.settings, &self.active_palette)
                    .map(Message::Settings)
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
        } else {
            base_layout.boxed()
        }
    }
}
