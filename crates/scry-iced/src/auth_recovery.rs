//! Domain-neutral 4-action `AuthRecoveryBanner` widget for `scry-iced`.

use iced::widget::text::Wrapping;
use iced::widget::{Id, button, column, container, row, text};
use iced::{Alignment, Element, Length, Widget};
use scry_core::{
    AuthRecoveryAction, AuthRecoveryState, CookieImportSource, CookieImportSourceOption,
};

use crate::theme::AppPalette;

pub fn auth_recovery_banner_id(scope: &str) -> Id {
    Id::from(format!("scry_auth_recovery_banner_{scope}"))
}

pub fn auth_recovery_unmatched_ua_id(scope: &str) -> Id {
    Id::from(format!("scry_auth_recovery_unmatched_ua_{scope}"))
}

pub fn auth_recovery_status_id(scope: &str) -> Id {
    Id::from(format!("scry_auth_recovery_status_{scope}"))
}

pub fn auth_recovery_source_chip_id(scope: &str, idx: usize) -> Id {
    Id::from(format!("scry_auth_recovery_source_{scope}_{idx}"))
}

pub fn auth_recovery_custom_dir_btn_id(scope: &str) -> Id {
    Id::from(format!("scry_auth_recovery_custom_dir_{scope}"))
}

pub fn auth_recovery_open_browser_btn_id(scope: &str) -> Id {
    Id::from(format!("scry_auth_recovery_open_browser_{scope}"))
}

pub fn auth_recovery_import_cookies_btn_id(scope: &str) -> Id {
    Id::from(format!("scry_auth_recovery_import_cookies_{scope}"))
}

pub fn auth_recovery_paste_cookies_btn_id(scope: &str) -> Id {
    Id::from(format!("scry_auth_recovery_paste_cookies_{scope}"))
}

pub fn auth_recovery_retry_btn_id(scope: &str) -> Id {
    Id::from(format!("scry_auth_recovery_retry_{scope}"))
}

/// Reusable inline session/challenge recovery banner for `scry-iced` rendering an explanation,
/// inline `CookieImportSource` selector, optional `User-Agent` / status feedback callouts, and
/// all 4 recovery actions (**Open in Browser**, **Import from Browser**, **Paste from Clipboard**, **Retry**).
pub struct AuthRecoveryBanner<'a, Message> {
    state: &'a AuthRecoveryState,
    palette: AppPalette,
    scope: String,
    font_scale: f32,
    import_source: Option<&'a CookieImportSource>,
    source_options: &'a [CookieImportSourceOption],
    on_action: Option<Box<dyn Fn(AuthRecoveryAction) -> Message + 'a>>,
    on_open_browser: Option<Message>,
    on_import_cookies: Option<Message>,
    on_paste_cookies: Option<Message>,
    on_retry: Option<Message>,
}

impl<'a, Message: Clone> AuthRecoveryBanner<'a, Message> {
    pub fn new(state: &'a AuthRecoveryState, palette: &AppPalette) -> Self {
        Self {
            state,
            palette: *palette,
            scope: "default".to_string(),
            font_scale: 1.0,
            import_source: None,
            source_options: &[],
            on_action: None,
            on_open_browser: None,
            on_import_cookies: None,
            on_paste_cookies: None,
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

    pub fn import_source(
        mut self,
        active: &'a CookieImportSource,
        options: &'a [CookieImportSourceOption],
    ) -> Self {
        self.import_source = Some(active);
        self.source_options = options;
        self
    }

    pub fn on_action(mut self, f: impl Fn(AuthRecoveryAction) -> Message + 'a) -> Self {
        self.on_action = Some(Box::new(f));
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

    pub fn on_paste_cookies(mut self, msg: Message) -> Self {
        self.on_paste_cookies = Some(msg);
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
        let s_chip = (11.0 * scale).round();
        let s_btn = (12.0 * scale).round();
        let border_col = if self.state.is_warning_tone() {
            p.accent_orange
        } else {
            p.accent
        };

        let mut col = column![
            row![
                crate::icons::icon(self.state.title_icon(), s_title, border_col),
                text(self.state.title())
                    .size(s_title)
                    .font(iced::Font {
                        weight: iced::font::Weight::Bold,
                        ..iced::Font::DEFAULT
                    })
                    .color(border_col),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .boxed(),
            text(self.state.explanation())
                .size(s_body)
                .color(p.text_secondary)
                .boxed(),
        ]
        .spacing(8);

        if self.state.unmatched_user_agent {
            let ua_box = container(
                row![
                    crate::icons::icon(
                        scry_core::IconId::TriangleExclamation,
                        (12.0 * scale).round(),
                        p.accent_orange
                    ),
                    text(self.state.unmatched_user_agent_warning())
                        .size((11.5 * scale).round())
                        .color(p.accent_orange),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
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

        if let Some(ref feedback) = self.state.status_feedback {
            let fb_box = container(
                text(feedback.clone())
                    .size((11.5 * scale).round())
                    .color(p.accent_orange),
            )
            .id(auth_recovery_status_id(&self.scope))
            .padding([6, 10])
            .width(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color: p.border_subtle,
                    width: 1.0,
                    radius: 5.0.into(),
                },
                ..Default::default()
            });
            col = col.push(fb_box.boxed());
        }

        let resolve_msg =
            |explicit: Option<Message>, act: AuthRecoveryAction| -> Option<Message> {
                explicit.or_else(|| self.on_action.as_ref().map(|cb| cb(act)))
            };

        if let Some(active_src) = self.import_source {
            let fallback_auto = [CookieImportSourceOption::new(
                CookieImportSource::Auto,
                CookieImportSource::Auto.display_label(),
            )];
            let opts = if self.source_options.is_empty() {
                fallback_auto.as_slice()
            } else {
                self.source_options
            };
            let mut src_items: Vec<Element<'b, Message>> = Vec::with_capacity(opts.len() + 2);
            src_items.push(
                text("Source:")
                    .size(s_chip)
                    .color(p.text_muted)
                    .wrapping(Wrapping::None)
                    .boxed(),
            );
            for (idx, opt) in opts.iter().enumerate() {
                let selected = active_src == &opt.source;
                let msg = self
                    .on_action
                    .as_ref()
                    .map(|cb| cb(AuthRecoveryAction::SelectSource(opt.source.clone())));
                let mut chip = button(
                    text(opt.label.clone())
                        .size(s_chip)
                        .wrapping(Wrapping::None),
                )
                .padding([3, 8])
                .style(move |_theme, status| {
                    let hovered = matches!(
                        status,
                        iced::widget::button::Status::Hovered
                            | iced::widget::button::Status::Pressed
                    );
                    let bg = if selected {
                        if hovered { p.accent_hover } else { p.accent }
                    } else if hovered {
                        p.bg_card_hover
                    } else {
                        p.bg_input
                    };
                    iced::widget::button::Style {
                        background: Some(bg.into()),
                        text_color: if selected {
                            crate::theme::contrast_text_on_color(&p, bg)
                        } else if hovered {
                            p.text_primary
                        } else {
                            p.text_secondary
                        },
                        border: iced::Border {
                            color: if selected && hovered {
                                p.accent_hover
                            } else if selected || hovered {
                                p.accent
                            } else {
                                p.border_subtle
                            },
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    }
                });
                if let Some(m) = msg {
                    chip = chip.on_press(m);
                }
                src_items.push(
                    container(chip)
                        .id(auth_recovery_source_chip_id(&self.scope, idx))
                        .boxed(),
                );
            }
            if let Some(cb) = self.on_action.as_ref() {
                let custom_chip = button(
                    text("Custom Dir…")
                        .size(s_chip)
                        .wrapping(Wrapping::None),
                )
                .padding([3, 8])
                .on_press(cb(AuthRecoveryAction::BrowseCustomSourceDir))
                .style(move |_theme, status| {
                    let hovered = matches!(
                        status,
                        iced::widget::button::Status::Hovered
                            | iced::widget::button::Status::Pressed
                    );
                    iced::widget::button::Style {
                        background: Some(
                            (if hovered { p.bg_card_hover } else { p.bg_input }).into(),
                        ),
                        text_color: if hovered {
                            p.text_primary
                        } else {
                            p.text_secondary
                        },
                        border: iced::Border {
                            color: if hovered { p.accent } else { p.border_subtle },
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    }
                });
                src_items.push(
                    container(custom_chip)
                        .id(auth_recovery_custom_dir_btn_id(&self.scope))
                        .boxed(),
                );
            }
            col = col.push(
                row(src_items)
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .wrap()
                    .boxed(),
            );
        }

        let make_btn = |id: Id,
                        icon_id: scry_core::IconId,
                        label: &'static str,
                        primary: bool,
                        msg: Option<Message>| {
            let icon_fg = if primary {
                crate::theme::contrast_text_on_color(&p, p.accent)
            } else {
                p.text_primary
            };
            let mut btn = button(crate::icons::icon_label(
                icon_id,
                (11.5 * scale).round(),
                icon_fg,
                label,
                s_btn,
                icon_fg,
            ))
            .padding([5, 10])
            .style(move |_theme, status| {
                let hovered = matches!(
                    status,
                    iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
                );
                let bg = if primary {
                    if hovered { p.accent_hover } else { p.accent }
                } else if hovered {
                    p.bg_card_hover
                } else {
                    p.bg_input
                };
                iced::widget::button::Style {
                    background: Some(bg.into()),
                    text_color: if primary {
                        crate::theme::contrast_text_on_color(&p, bg)
                    } else {
                        p.text_primary
                    },
                    border: iced::Border {
                        color: if primary && hovered {
                            p.accent_hover
                        } else if primary || hovered {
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

        let open_msg = resolve_msg(self.on_open_browser, AuthRecoveryAction::OpenBrowser);
        let import_msg = resolve_msg(
            self.on_import_cookies,
            AuthRecoveryAction::ImportFromBrowser,
        );
        let paste_msg = resolve_msg(self.on_paste_cookies, AuthRecoveryAction::PasteCookies);
        let retry_msg = resolve_msg(self.on_retry, AuthRecoveryAction::Retry);

        let btn_items = vec![
            make_btn(
                auth_recovery_open_browser_btn_id(&self.scope),
                scry_core::IconId::Globe,
                self.state.open_browser_label(),
                false,
                open_msg,
            ),
            make_btn(
                auth_recovery_import_cookies_btn_id(&self.scope),
                scry_core::IconId::Inbox,
                self.state.import_cookies_label(),
                true,
                import_msg,
            ),
            make_btn(
                auth_recovery_paste_cookies_btn_id(&self.scope),
                scry_core::IconId::Copy,
                self.state.paste_cookies_label(),
                true,
                paste_msg,
            ),
            make_btn(
                auth_recovery_retry_btn_id(&self.scope),
                scry_core::IconId::RotateRight,
                self.state.retry_label(),
                false,
                retry_msg,
            ),
        ];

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
