//! Shared egui thread-toolbar controls for 1-click `ThreadArchive` and `FullMediaArchive`
//! across `ChanPlugin`, `XPlugin`, and `RedditPlugin`.

use egui::{CornerRadius, RichText, Stroke, Ui};
use scry_core::{FullMediaButtonState, ThreadArchiveState};

use crate::theme::AppPalette;

/// Fixed width for `💾 Archive` / `💾 Archived` so toggling never shifts adjacent toolbar controls.
pub const ARCHIVE_BUTTON_WIDTH: f32 = 92.0;
/// Fixed width for `⬇ Archive Full` / `⬇ Archiving…` / `✓ Full Media` so state changes never shift siblings.
pub const ARCHIVE_FULL_BUTTON_WIDTH: f32 = 112.0;

/// Action emitted by [`ui_archive_toolbar_controls`] when clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveToolbarAction {
    ToggleArchive,
    ArchiveFullMedia,
}

/// Renders the canonical `💾 Archive` / `💾 Archived` + `⬇ Archive Full` / `⬇ Archiving…` /
/// `✓ Full Media` toolbar buttons from a [`ThreadArchiveState`].
///
/// Renders nothing and returns `None` in `PrivateTab`s (strict zero-disk-write invariant).
pub fn ui_archive_toolbar_controls(
    ui: &mut Ui,
    state: ThreadArchiveState,
    is_private: bool,
    has_missing_media: bool,
    p: &AppPalette,
) -> Option<ArchiveToolbarAction> {
    if is_private {
        return None;
    }

    let mut action = None;

    if crate::toolbar::ui_toolbar_toggle_button_sized(
        ui,
        state.archive_button_label(),
        state.is_archived,
        ARCHIVE_BUTTON_WIDTH,
        p,
    )
    .clicked()
    {
        action = Some(ArchiveToolbarAction::ToggleArchive);
    }

    let full_state = state.full_media_button_state(has_missing_media);
    let is_complete = matches!(full_state, FullMediaButtonState::Complete);
    let (_, ctrl_pt, _, _) = crate::theme::ui_chrome_font_sizes(ui);
    let full_resp = if full_state.is_enabled() {
        let prev_widgets = ui.visuals().widgets.clone();
        {
            let w = &mut ui.visuals_mut().widgets;
            w.inactive.weak_bg_fill = p.bg_card;
            w.inactive.bg_fill = p.bg_card;
            w.inactive.bg_stroke = Stroke::new(1.0, p.border_color);
            w.inactive.fg_stroke.color = p.text_secondary;
            w.hovered.weak_bg_fill = p.bg_card_hover;
            w.hovered.bg_fill = p.bg_card_hover;
            w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
            w.hovered.fg_stroke.color = p.text_primary;
            w.active.weak_bg_fill = p.bg_card_hover;
            w.active.bg_fill = p.bg_card_hover;
            w.active.bg_stroke = Stroke::new(1.0, p.accent);
            w.active.fg_stroke.color = p.text_primary;
        }
        let full_btn = egui::Button::new(RichText::new(full_state.label()).size(ctrl_pt))
            .min_size(egui::vec2(ARCHIVE_FULL_BUTTON_WIDTH, 0.0))
            .wrap_mode(egui::TextWrapMode::Extend)
            .corner_radius(CornerRadius::same(4));
        let r = ui.add(full_btn);
        ui.visuals_mut().widgets = prev_widgets;
        r
    } else {
        let full_fg = if is_complete { p.accent } else { p.text_muted };
        let full_fill = if is_complete { p.bg_card } else { p.bg_input };
        let full_stroke = Stroke::new(
            1.0,
            if is_complete {
                p.accent
            } else {
                p.border_subtle
            },
        );
        let full_btn =
            egui::Button::new(RichText::new(full_state.label()).size(ctrl_pt).color(full_fg))
                .min_size(egui::vec2(ARCHIVE_FULL_BUTTON_WIDTH, 0.0))
                .wrap_mode(egui::TextWrapMode::Extend)
                .fill(full_fill)
                .stroke(full_stroke)
                .corner_radius(CornerRadius::same(4));
        ui.add_enabled(false, full_btn)
    };
    crate::toolbar::record_toolbar_item_width(ui, full_resp.rect.width());
    if full_resp.clicked() {
        action = Some(ArchiveToolbarAction::ArchiveFullMedia);
    }

    action
}
