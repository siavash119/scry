//! Domain-neutral `AuthRecoveryBanner` widget for `bough-egui`.

use std::hash::{Hash, Hasher};

use bough_core::AuthRecoveryState;
use egui::{CornerRadius, Frame, Margin, Rect, RichText, Stroke, Ui};

use crate::theme::AppPalette;
use crate::universal_card::note_inner_response_consumption;

/// Immediate-mode interaction outcome returned by [`AuthRecoveryBanner::show`].
#[derive(Debug, Clone, Copy)]
pub struct AuthRecoveryBannerResponse {
    pub rect: Rect,
    pub open_browser_clicked: bool,
    pub import_cookies_clicked: bool,
    pub paste_clipboard_clicked: bool,
    pub retry_clicked: bool,
}

impl Default for AuthRecoveryBannerResponse {
    fn default() -> Self {
        Self {
            rect: Rect::NOTHING,
            open_browser_clicked: false,
            import_cookies_clicked: false,
            paste_clipboard_clicked: false,
            retry_clicked: false,
        }
    }
}

/// Reusable inline session/challenge recovery banner for `bough-egui` rendering an explanation,
/// external browser launch button, 1-click browser cookie import button, and optional clipboard
/// paste / retry actions.
pub struct AuthRecoveryBanner<'a> {
    state: &'a AuthRecoveryState,
    palette: AppPalette,
    id_hash: u64,
    font_scale: f32,
    show_paste_clipboard: bool,
    show_retry: bool,
}

impl<'a> AuthRecoveryBanner<'a> {
    pub fn new(state: &'a AuthRecoveryState, palette: &AppPalette) -> Self {
        Self {
            state,
            palette: *palette,
            id_hash: 0,
            font_scale: 1.0,
            show_paste_clipboard: false,
            show_retry: false,
        }
    }

    pub fn id_salt(mut self, salt: impl Hash) -> Self {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        salt.hash(&mut h);
        self.id_hash = h.finish();
        self
    }

    pub fn font_scale(mut self, scale: f32) -> Self {
        self.font_scale = scale.clamp(0.5, 3.0);
        self
    }

    pub fn show_paste_clipboard(mut self, show: bool) -> Self {
        self.show_paste_clipboard = show;
        self
    }

    pub fn show_retry(mut self, show: bool) -> Self {
        self.show_retry = show;
        self
    }

    pub fn show(self, ui: &mut Ui) -> AuthRecoveryBannerResponse {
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

        let mut out = AuthRecoveryBannerResponse::default();
        let frame_out = ui.push_id(("bough_egui_auth_recovery", self.id_hash), |ui| {
            Frame::NONE
                .fill(p.bg_card)
                .stroke(Stroke::new(1.5, border_col))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width().clamp(240.0, 760.0));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.label(
                            RichText::new(self.state.title())
                                .size(s_title)
                                .strong()
                                .color(border_col),
                        );
                        ui.label(
                            RichText::new(self.state.explanation())
                                .size(s_body)
                                .color(p.text_secondary),
                        );

                        if self.state.unmatched_user_agent {
                            Frame::NONE
                                .fill(p.bg_input)
                                .stroke(Stroke::new(1.0, p.accent_orange))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(self.state.unmatched_user_agent_warning())
                                            .size((11.5 * scale).round())
                                            .color(p.accent_orange),
                                    );
                                });
                        }

                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                            let make_btn = |label: &str, primary: bool| {
                                egui::Button::new(
                                    RichText::new(label).size(s_btn).color(p.text_primary),
                                )
                                .fill(if primary { p.accent } else { p.bg_input })
                                .stroke(Stroke::new(
                                    1.0,
                                    if primary { p.accent } else { p.border_subtle },
                                ))
                                .corner_radius(CornerRadius::same(5))
                            };

                            let open_resp =
                                ui.add(make_btn(self.state.open_browser_label(), false));
                            note_inner_response_consumption(ui.ctx(), &open_resp);
                            if open_resp.clicked() {
                                out.open_browser_clicked = true;
                            }

                            let import_resp =
                                ui.add(make_btn(self.state.import_cookies_label(), true));
                            note_inner_response_consumption(ui.ctx(), &import_resp);
                            if import_resp.clicked() {
                                out.import_cookies_clicked = true;
                            }

                            if self.show_paste_clipboard {
                                let paste_resp =
                                    ui.add(make_btn(self.state.paste_clipboard_label(), true));
                                note_inner_response_consumption(ui.ctx(), &paste_resp);
                                if paste_resp.clicked() {
                                    out.paste_clipboard_clicked = true;
                                }
                            }

                            if self.show_retry {
                                let retry_resp = ui.add(make_btn(self.state.retry_label(), false));
                                note_inner_response_consumption(ui.ctx(), &retry_resp);
                                if retry_resp.clicked() {
                                    out.retry_clicked = true;
                                }
                            }
                        });
                    });
                })
                .response
                .rect
        });
        out.rect = frame_out.inner;
        out
    }
}
