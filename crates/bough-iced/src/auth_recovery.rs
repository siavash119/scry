//! Domain-neutral `AuthRecoveryBanner` widget for `bough-iced`.

use bough_core::AuthRecoveryState;
use iced::widget::text::Wrapping;
use iced::widget::{Id, button, column, container, row, text};
use iced::{Element, Length, Widget};

use crate::theme::AppPalette;

pub fn auth_recovery_banner_id(scope: &str) -> Id {
    Id::from(format!("bough_auth_recovery_banner_{scope}"))
}

pub fn auth_recovery_unmatched_ua_id(scope: &str) -> Id {
    Id::from(format!("bough_auth_recovery_unmatched_ua_{scope}"))
}

pub fn auth_recovery_open_browser_btn_id(scope: &str) -> Id {
    Id::from(format!("bough_auth_recovery_open_browser_{scope}"))
}

pub fn auth_recovery_import_cookies_btn_id(scope: &str) -> Id {
    Id::from(format!("bough_auth_recovery_import_cookies_{scope}"))
}

pub fn auth_recovery_paste_cookies_btn_id(scope: &str) -> Id {
    Id::from(format!("bough_auth_recovery_paste_cookies_{scope}"))
}

pub fn auth_recovery_retry_btn_id(scope: &str) -> Id {
    Id::from(format!("bough_auth_recovery_retry_{scope}"))
}

/// Reusable inline session/challenge recovery banner for `bough-iced` rendering an explanation,
/// external browser launch button, 1-click browser cookie import button, and optional clipboard
/// paste / retry actions.
pub struct AuthRecoveryBanner<'a, Message> {
    state: &'a AuthRecoveryState,
    palette: AppPalette,
    scope: String,
    font_scale: f32,
    on_open_browser: Option<Message>,
    on_import_cookies: Option<Message>,
    on_paste_clipboard: Option<Message>,
    on_retry: Option<Message>,
}

impl<'a, Message: Clone> AuthRecoveryBanner<'a, Message> {
    pub fn new(state: &'a AuthRecoveryState, palette: &AppPalette) -> Self {
        Self {
            state,
            palette: *palette,
            scope: "default".to_string(),
            font_scale: 1.0,
            on_open_browser: None,
            on_import_cookies: None,
            on_paste_clipboard: None,
            on_retry: None,
        }
    }

    pub fn scope(mut self, scope: impl Into<String>) -> Self {
        self.scope = scope.into();
        self
    }

    pub fn font_scale(mut self, scale: f32) -> Self {
        self.font_scale = scale.clamp(0.5, 3.0);
        self
    }

    pub fn on_open_browser(mut self, msg: Message) -> Self {
        self.on_open_browser = Some(msg);
        self
    }

    pub fn on_open_browser_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_open_browser = msg;
        self
    }

    pub fn on_import_cookies(mut self, msg: Message) -> Self {
        self.on_import_cookies = Some(msg);
        self
    }

    pub fn on_import_cookies_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_import_cookies = msg;
        self
    }

    pub fn on_paste_clipboard(mut self, msg: Message) -> Self {
        self.on_paste_clipboard = Some(msg);
        self
    }

    pub fn on_retry(mut self, msg: Message) -> Self {
        self.on_retry = Some(msg);
        self
    }

    pub fn into_element<'b>(self) -> Element<'b, Message>
    where
        Message: 'b,
    {
        let p = self.palette;
        let scale = self.font_scale;
        let s_title = (14.0 * scale).round();
        let s_body = (12.0 * scale).round();
        let s_btn = (12.0 * scale).round();
        let border_col = if self.state.is_warning_tone() {
            p.accent_orange
        } else {
            p.accent
        };

        let mut col = column![
            text(self.state.title())
                .size(s_title)
                .color(border_col)
                .boxed(),
            text(self.state.explanation())
                .size(s_body)
                .color(p.text_secondary)
                .boxed(),
        ]
        .spacing(8);

        if self.state.unmatched_user_agent {
            let ua_box = container(
                text(self.state.unmatched_user_agent_warning())
                    .size((11.5 * scale).round())
                    .color(p.accent_orange),
            )
            .id(auth_recovery_unmatched_ua_id(&self.scope))
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color: p.accent_orange,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            });
            col = col.push(ua_box.boxed());
        }

        let make_btn = |id: Id, label: &'static str, primary: bool, msg: Option<Message>| {
            let mut btn = button(text(label).size(s_btn).wrapping(Wrapping::None))
                .padding([5, 10])
                .style(move |_theme, status| {
                    let hovered = matches!(status, iced::widget::button::Status::Hovered);
                    let bg = if primary {
                        p.accent
                    } else if hovered {
                        p.bg_card_hover
                    } else {
                        p.bg_input
                    };
                    iced::widget::button::Style {
                        background: Some(bg.into()),
                        text_color: p.text_primary,
                        border: iced::Border {
                            color: if primary || hovered {
                                p.accent
                            } else {
                                p.border_subtle
                            },
                            width: 1.0,
                            radius: 5.0.into(),
                        },
                        ..Default::default()
                    }
                });
            if let Some(m) = msg {
                btn = btn.on_press(m);
            }
            container(btn).id(id).boxed()
        };

        let mut btn_items = vec![
            make_btn(
                auth_recovery_open_browser_btn_id(&self.scope),
                self.state.open_browser_label(),
                false,
                self.on_open_browser,
            ),
            make_btn(
                auth_recovery_import_cookies_btn_id(&self.scope),
                self.state.import_cookies_label(),
                true,
                self.on_import_cookies,
            ),
        ];

        if let Some(paste_msg) = self.on_paste_clipboard {
            btn_items.push(make_btn(
                auth_recovery_paste_cookies_btn_id(&self.scope),
                self.state.paste_clipboard_label(),
                true,
                Some(paste_msg),
            ));
        }
        if let Some(retry_msg) = self.on_retry {
            btn_items.push(make_btn(
                auth_recovery_retry_btn_id(&self.scope),
                self.state.retry_label(),
                false,
                Some(retry_msg),
            ));
        }

        col = col.push(row(btn_items).spacing(8).wrap().boxed());

        container(col)
            .id(auth_recovery_banner_id(&self.scope))
            .padding([14, 16])
            .width(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_card.into()),
                border: iced::Border {
                    color: border_col,
                    width: 1.5,
                    radius: 8.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    }
}

impl<'a, 'b, Message: Clone + 'b> From<AuthRecoveryBanner<'a, Message>> for Element<'b, Message> {
    fn from(banner: AuthRecoveryBanner<'a, Message>) -> Self {
        banner.into_element()
    }
}
