//! Domain-neutral 4-action `AuthRecoveryBanner` widget for `scry-egui`.

use std::hash::{Hash, Hasher};

use egui::{CornerRadius, Frame, Margin, Rect, RichText, Stroke, Ui};
use scry_core::{
    AuthRecoveryAction, AuthRecoveryState, CookieImportSource, CookieImportSourceOption,
};

use crate::theme::AppPalette;
use crate::universal_card::note_inner_response_consumption;

/// Immediate-mode interaction outcome returned by [`AuthRecoveryBanner::show`].
#[derive(Debug, Clone, PartialEq)]
pub struct AuthRecoveryBannerResponse {
    pub rect: Rect,
    pub action: Option<AuthRecoveryAction>,
    pub open_browser_clicked: bool,
    pub import_cookies_clicked: bool,
    pub paste_cookies_clicked: bool,
    pub retry_clicked: bool,
    pub selected_source: Option<CookieImportSource>,
}

impl Default for AuthRecoveryBannerResponse {
    fn default() -> Self {
        Self {
            rect: Rect::NOTHING,
            action: None,
            open_browser_clicked: false,
            import_cookies_clicked: false,
            paste_cookies_clicked: false,
            retry_clicked: false,
            selected_source: None,
        }
    }
}

/// Reusable inline session/challenge recovery banner for `scry-egui` rendering an explanation,
/// inline `CookieImportSource` selector, optional `User-Agent` / status feedback callouts, and
/// all 4 recovery actions (**Open in Browser**, **Import from Browser**, **Paste from Clipboard**, **Retry**).
pub struct AuthRecoveryBanner<'a> {
    state: &'a AuthRecoveryState,
    palette: AppPalette,
    id_hash: u64,
    font_scale: f32,
    import_source: Option<&'a CookieImportSource>,
    source_options: &'a [CookieImportSourceOption],
}

impl<'a> AuthRecoveryBanner<'a> {
    pub fn new(state: &'a AuthRecoveryState, palette: &AppPalette) -> Self {
        Self {
            state,
            palette: *palette,
            id_hash: 0,
            font_scale: 1.0,
            import_source: None,
            source_options: &[],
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

    pub fn import_source(
        mut self,
        active: &'a CookieImportSource,
        options: &'a [CookieImportSourceOption],
    ) -> Self {
        self.import_source = Some(active);
        self.source_options = options;
        self
    }

    pub fn show(self, ui: &mut Ui) -> AuthRecoveryBannerResponse {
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

        let mut out = AuthRecoveryBannerResponse::default();
        let frame_out = ui.push_id(("scry_egui_auth_recovery", self.id_hash), |ui| {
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

                        if let Some(ref feedback) = self.state.status_feedback {
                            Frame::NONE
                                .fill(p.bg_input)
                                .stroke(Stroke::new(1.0, p.border_subtle))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(feedback)
                                            .size((11.5 * scale).round())
                                            .color(p.accent_orange),
                                    );
                                });
                        }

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
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                ui.label(
                                    RichText::new("Source:")
                                        .size(s_chip)
                                        .color(p.text_muted),
                                );
                                for opt in opts {
                                    let selected = active_src == &opt.source;
                                    let chip = egui::Button::new(
                                        RichText::new(&opt.label).size(s_chip).color(if selected {
                                            crate::theme::contrast_text_on_color(&p, p.accent)
                                        } else {
                                            p.text_secondary
                                        }),
                                    )
                                    .fill(if selected { p.accent } else { p.bg_input })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if selected { p.accent } else { p.border_subtle },
                                    ))
                                    .corner_radius(CornerRadius::same(4));
                                    let chip_resp = ui.add(chip);
                                    note_inner_response_consumption(ui.ctx(), &chip_resp);
                                    if chip_resp.clicked() {
                                        out.selected_source = Some(opt.source.clone());
                                        out.action = Some(AuthRecoveryAction::SelectSource(
                                            opt.source.clone(),
                                        ));
                                    }
                                }
                                let custom_chip = egui::Button::new(
                                    RichText::new("Custom Dir…")
                                        .size(s_chip)
                                        .color(p.text_secondary),
                                )
                                .fill(p.bg_input)
                                .stroke(Stroke::new(1.0, p.border_subtle))
                                .corner_radius(CornerRadius::same(4));
                                let custom_resp = ui.add(custom_chip);
                                note_inner_response_consumption(ui.ctx(), &custom_resp);
                                if custom_resp.clicked() {
                                    out.action = Some(AuthRecoveryAction::BrowseCustomSourceDir);
                                }
                            });
                        }

                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                            let make_btn = |label: &str, primary: bool| {
                                egui::Button::new(RichText::new(label).size(s_btn).color(
                                    if primary {
                                        crate::theme::contrast_text_on_color(&p, p.accent)
                                    } else {
                                        p.text_primary
                                    },
                                ))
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
                                out.action = Some(AuthRecoveryAction::OpenBrowser);
                            }

                            let import_resp =
                                ui.add(make_btn(self.state.import_cookies_label(), true));
                            note_inner_response_consumption(ui.ctx(), &import_resp);
                            if import_resp.clicked() {
                                out.import_cookies_clicked = true;
                                out.action = Some(AuthRecoveryAction::ImportFromBrowser);
                            }

                            let paste_resp =
                                ui.add(make_btn(self.state.paste_cookies_label(), true));
                            note_inner_response_consumption(ui.ctx(), &paste_resp);
                            if paste_resp.clicked() {
                                out.paste_cookies_clicked = true;
                                out.action = Some(AuthRecoveryAction::PasteCookies);
                            }

                            let retry_resp = ui.add(make_btn(self.state.retry_label(), false));
                            note_inner_response_consumption(ui.ctx(), &retry_resp);
                            if retry_resp.clicked() {
                                out.retry_clicked = true;
                                out.action = Some(AuthRecoveryAction::Retry);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;
    use scry_core::AuthRecoveryKind;
    use std::path::PathBuf;

    fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(ts) => out.push(ts.galley.text().to_string()),
            egui::epaint::Shape::Vec(v) => {
                for s in v {
                    collect_texts(s, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn custom_dir_button_remains_visible_when_custom_dir_source_is_selected() {
        let state = AuthRecoveryState::new(
            AuthRecoveryKind::CloudflareChallenge,
            "example.org",
            "https://example.org/g/",
        );
        let active = CookieImportSource::CustomDir(PathBuf::from("/tmp/custom-prof"));
        let opts = vec![
            CookieImportSourceOption {
                source: CookieImportSource::Auto,
                label: "Auto".to_string(),
            },
            CookieImportSourceOption {
                source: active.clone(),
                label: active.display_label(),
            },
        ];
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = AuthRecoveryBanner::new(&state, &DARK_PALETTE)
                .import_source(&active, &opts)
                .show(ui);
        });
        out.textures_delta.clear();
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect_texts(&c.shape, &mut texts);
        }
        assert!(
            texts.iter().any(|t| t.contains("Custom Dir…")),
            "AuthRecoveryBanner must keep 'Custom Dir…' visible even when CustomDir is selected, got: {texts:?}"
        );
    }
}
