//! Shared egui thread-toolbar controls for 1-click `ThreadArchive` and `FullMediaArchive`
//! across `ChanPlugin`, `XPlugin`, and `RedditPlugin`.

use egui::{Stroke, Ui};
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
    let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;

    let arch_fg = if state.is_archived {
        p.accent
    } else {
        p.text_secondary
    };
    let arch_stroke = Stroke::new(
        1.0,
        if state.is_archived {
            p.accent
        } else {
            p.border_color
        },
    );
    let arch_style = crate::icons::IconButtonStyle {
        fill: p.bg_card,
        hover_fill: p.bg_card_hover,
        stroke: arch_stroke,
        hover_stroke: Stroke::new(1.0, p.accent),
        fg: arch_fg,
        hover_fg: if state.is_archived {
            p.accent
        } else {
            p.text_primary
        },
        pad: crate::toolbar::TOOLBAR_BUTTON_PAD,
        corner_radius: 4,
    };
    let arch_resp = crate::icons::egui_toolbar_icon_label_button_sized(
        ui,
        state.archive_button_icon(),
        state.archive_button_text(),
        crate::toolbar::scaled_egui_toolbar_width(ARCHIVE_BUTTON_WIDTH, ctrl_pt),
        ctrl_pt,
        true,
        &arch_style,
    );
    crate::toolbar::record_toolbar_item_width(ui, arch_resp.rect.width());
    if arch_resp.clicked() {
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
    let full_fill = if !full_state.is_enabled() && !is_complete {
        p.bg_input
    } else {
        p.bg_card
    };
    let full_stroke = Stroke::new(
        1.0,
        if is_complete {
            p.accent
        } else if !full_state.is_enabled() {
            p.border_subtle
        } else {
            p.border_color
        },
    );
    let full_style = crate::icons::IconButtonStyle {
        fill: full_fill,
        hover_fill: p.bg_card_hover,
        stroke: full_stroke,
        hover_stroke: Stroke::new(1.0, p.accent),
        fg: full_fg,
        hover_fg: p.text_primary,
        pad: crate::toolbar::TOOLBAR_BUTTON_PAD,
        corner_radius: 4,
    };
    let full_resp = crate::icons::egui_toolbar_icon_label_button_sized(
        ui,
        full_state.icon(),
        full_state.text_label(),
        crate::toolbar::scaled_egui_toolbar_width(ARCHIVE_FULL_BUTTON_WIDTH, ctrl_pt),
        ctrl_pt,
        full_state.is_enabled(),
        &full_style,
    );
    crate::toolbar::record_toolbar_item_width(ui, full_resp.rect.width());
    if full_resp.clicked() {
        action = Some(ArchiveToolbarAction::ArchiveFullMedia);
    }

    action
}
