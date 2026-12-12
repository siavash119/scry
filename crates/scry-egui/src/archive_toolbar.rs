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

    let archive_fill = if state.is_archived {
        p.accent
    } else {
        p.bg_card
    };
    let archive_fg = if state.is_archived {
        crate::theme::contrast_text_on_color(p, p.accent)
    } else {
        p.text_secondary
    };
    let archive_stroke = Stroke::new(
        1.0,
        if state.is_archived {
            p.accent
        } else {
            p.border_color
        },
    );
    let archive_btn = egui::Button::new(
        RichText::new(state.archive_button_label())
            .size(12.0)
            .color(archive_fg),
    )
    .min_size(egui::vec2(ARCHIVE_BUTTON_WIDTH, 0.0))
    .fill(archive_fill)
    .stroke(archive_stroke)
    .corner_radius(CornerRadius::same(4));
    let archive_resp = ui.add(archive_btn);
    crate::toolbar::record_toolbar_item_width(ui, archive_resp.rect.width());
    if archive_resp.clicked() {
        action = Some(ArchiveToolbarAction::ToggleArchive);
    }

    let full_state = state.full_media_button_state(has_missing_media);
    let is_complete = matches!(full_state, FullMediaButtonState::Complete);
    let full_fg = if is_complete {
        p.accent
    } else if full_state.is_enabled() {
        p.text_secondary
    } else {
        p.text_muted
    };
    let full_stroke = Stroke::new(1.0, if is_complete { p.accent } else { p.border_color });
    let full_btn = egui::Button::new(RichText::new(full_state.label()).size(12.0).color(full_fg))
        .min_size(egui::vec2(ARCHIVE_FULL_BUTTON_WIDTH, 0.0))
        .fill(p.bg_card)
        .stroke(full_stroke)
        .corner_radius(CornerRadius::same(4));
    let full_resp = ui.add_enabled(full_state.is_enabled(), full_btn);
    crate::toolbar::record_toolbar_item_width(ui, full_resp.rect.width());
    if full_resp.clicked() {
        action = Some(ArchiveToolbarAction::ArchiveFullMedia);
    }

    action
}
