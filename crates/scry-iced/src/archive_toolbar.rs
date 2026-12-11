//! Shared Iced thread-toolbar controls for 1-click `ThreadArchive` and `FullMediaArchive`
//! across `ChanPlugin`, `XPlugin`, and `RedditPlugin`.

use iced::widget::text::Wrapping;
use iced::widget::{button, row, text};
use iced::{Alignment, Element, Length, Widget};
use scry_core::{FullMediaButtonState, ThreadArchiveState};

use crate::theme::AppPalette;

/// Fixed width for `💾 Archive` / `💾 Archived` so toggling never shifts adjacent toolbar controls.
pub const ARCHIVE_BUTTON_WIDTH: f32 = 92.0;
/// Fixed width for `⬇ Archive Full` / `⬇ Archiving…` / `✓ Full Media` so state changes never shift siblings.
pub const ARCHIVE_FULL_BUTTON_WIDTH: f32 = 112.0;

/// Renders the canonical `💾 Archive` / `💾 Archived` + `⬇ Archive Full` / `⬇ Archiving…` /
/// `✓ Full Media` toolbar button pair from a [`ThreadArchiveState`].
///
/// Returns `None` in `PrivateTab`s (strict zero-disk-write invariant).
pub fn view_archive_toolbar_controls<'a, M: Clone + 'a>(
    state: ThreadArchiveState,
    is_private: bool,
    has_missing_media: bool,
    p: AppPalette,
    on_toggle_archive: M,
    on_archive_full: M,
) -> Option<Element<'a, M>> {
    if is_private {
        return None;
    }

    let is_archived = state.is_archived;
    let archive_btn = button(
        text(state.archive_button_label())
            .size(12)
            .width(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .wrapping(Wrapping::None),
    )
    .width(Length::Fixed(ARCHIVE_BUTTON_WIDTH))
    .on_press(on_toggle_archive)
    .padding([4, 8])
    .style(move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(
                if is_archived {
                    p.accent
                } else if hovered {
                    p.bg_card_hover
                } else {
                    p.bg_card
                }
                .into(),
            ),
            text_color: if is_archived {
                crate::theme::contrast_text_on_color(&p, p.accent)
            } else {
                p.text_secondary
            },
            border: iced::Border {
                color: if is_archived {
                    p.accent
                } else {
                    p.border_color
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    });

    let full_state = state.full_media_button_state(has_missing_media);
    let is_complete = matches!(full_state, FullMediaButtonState::Complete);
    let mut full_btn = button(
        text(full_state.label())
            .size(12)
            .width(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .wrapping(Wrapping::None),
    )
    .width(Length::Fixed(ARCHIVE_FULL_BUTTON_WIDTH))
    .padding([4, 8])
    .style(move |_theme, status| {
        let hovered = full_state.is_enabled()
            && matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(
                if hovered {
                    p.bg_card_hover
                } else {
                    p.bg_card
                }
                .into(),
            ),
            text_color: if is_complete {
                p.accent
            } else if full_state.is_enabled() {
                p.text_secondary
            } else {
                p.text_muted
            },
            border: iced::Border {
                color: if is_complete {
                    p.accent
                } else {
                    p.border_color
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    });
    if full_state.is_enabled() {
        full_btn = full_btn.on_press(on_archive_full);
    }

    Some(
        row![archive_btn.boxed(), full_btn.boxed()]
            .spacing(4)
            .align_y(Alignment::Center)
            .boxed(),
    )
}
