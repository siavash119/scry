//! Native Iced centered `QuickSwitcher` modal overlay for searching open tabs,
//! bookmarks, visit history, local archives, and shell commands.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::text::Wrapping;
use iced::widget::{
    Id, Space, Stack, button, column, container, mouse_area, opaque, row, scrollable, text,
    text_input,
};
use iced::{Alignment, Border, Color, Element, Length, Padding, Shadow, Vector, Widget};
use scry_core::QuickSwitcherItem;
use scry_runtime::{QuickSwitcherAction, QuickSwitcherState};

use crate::input_capture::capture_focused_keyboard;
use crate::theme::{AppPalette, text_input_style};

const QUICK_SWITCHER_INPUT_ID_PREFIX: &str = "quick_switcher_input";
const QUICK_SWITCHER_SCROLL_ID_PREFIX: &str = "quick_switcher_scroll";
const QUICK_SWITCHER_ROW_ID_PREFIX: &str = "quick_switcher_row";
const MODAL_MAX_WIDTH: f32 = 640.0;
const MODAL_MAX_HEIGHT: f32 = 460.0;

/// Returns the deterministic widget [`Id`] for the `QuickSwitcher` search input
/// associated with `window_id`.
pub fn quick_switcher_input_id(window_id: impl Into<Option<iced::window::Id>>) -> Id {
    match window_id.into() {
        Some(wid) => Id::from(format!("{QUICK_SWITCHER_INPUT_ID_PREFIX}_{wid}")),
        None => Id::new(QUICK_SWITCHER_INPUT_ID_PREFIX),
    }
}

/// Returns the deterministic [`Id`] for the `QuickSwitcher` results `Scrollable`.
pub fn quick_switcher_scroll_id(window_id: impl Into<Option<iced::window::Id>>) -> Id {
    match window_id.into() {
        Some(wid) => Id::from(format!("{QUICK_SWITCHER_SCROLL_ID_PREFIX}_{wid}")),
        None => Id::new(QUICK_SWITCHER_SCROLL_ID_PREFIX),
    }
}

/// Returns the deterministic [`Id`] for result row `idx` inside `QuickSwitcher`.
pub fn quick_switcher_row_id(window_id: impl Into<Option<iced::window::Id>>, idx: usize) -> Id {
    match window_id.into() {
        Some(wid) => Id::from(format!("{QUICK_SWITCHER_ROW_ID_PREFIX}_{wid}_{idx}")),
        None => Id::from(format!("{QUICK_SWITCHER_ROW_ID_PREFIX}_{idx}")),
    }
}

/// Renders the centered `QuickSwitcher` modal overlay over a full-window dimmed backdrop.
pub fn view_quick_switcher<'a>(
    window_id: impl Into<Option<iced::window::Id>>,
    state: &'a QuickSwitcherState,
    palette: AppPalette,
) -> Element<'a, QuickSwitcherAction> {
    view_quick_switcher_with_scroll(window_id, state, palette, 0.0, std::convert::identity, |_| None)
}

/// Renders the centered `QuickSwitcher` modal overlay with virtualized result slicing driven
/// by `scroll_y` (keeping `state.selected_idx` mounted for keyboard scroll-into-view).
pub fn view_quick_switcher_with_scroll<'a, M: Clone + 'static>(
    window_id: impl Into<Option<iced::window::Id>>,
    state: &'a QuickSwitcherState,
    palette: AppPalette,
    scroll_y: f32,
    map_action: impl Fn(QuickSwitcherAction) -> M + Copy + 'static,
    on_scroll: impl Fn(f32) -> Option<M> + 'a,
) -> Element<'a, M> {
    view_quick_switcher_with_scroll_scaled(
        window_id,
        state,
        crate::UiChromeContext::default_for(palette),
        scroll_y,
        map_action,
        on_scroll,
    )
}

pub fn view_quick_switcher_with_scroll_scaled<'a, M: Clone + 'static>(
    window_id: impl Into<Option<iced::window::Id>>,
    state: &'a QuickSwitcherState,
    chrome: crate::UiChromeContext,
    scroll_y: f32,
    map_action: impl Fn(QuickSwitcherAction) -> M + Copy + 'static,
    on_scroll: impl Fn(f32) -> Option<M> + 'a,
) -> Element<'a, M> {
    let p = chrome.palette;
    let ui_font_size = chrome.ui_font_size;
    let wid = window_id.into();
    let input = text_input(
        "Search tabs, bookmarks, history, archives, commands...",
        &state.query,
    )
    .id(quick_switcher_input_id(wid))
    .size(crate::toolbar::scaled_toolbar_pt(14.0, ui_font_size))
    .on_input(move |q| map_action(QuickSwitcherAction::SetQuery(q)))
    .on_submit(map_action(QuickSwitcherAction::Activate(None)))
    .padding([10, 12])
    .width(Length::Fill)
    .style(move |_theme, status| text_input_style(&p, status));

    let body: Element<'a, M> = if state.items.is_empty() {
        build_empty_state(state, &p, ui_font_size)
            .map(map_action)
            .boxed()
    } else {
        build_results_list(
            wid,
            &state.items,
            state.selected_idx,
            scroll_y,
            &p,
            ui_font_size,
            map_action,
            on_scroll,
        )
    };

    let modal_card = container(
        column![input, body]
            .spacing(10)
            .width(Length::Fill)
            .height(Length::Shrink),
    )
    .width(Length::Fill.max(MODAL_MAX_WIDTH))
    .height(Length::Shrink.max(MODAL_MAX_HEIGHT))
    .padding(14)
    .style(move |_theme| container::Style {
        background: Some(p.bg_surface.into()),
        border: Border {
            color: p.accent,
            width: 1.5,
            radius: 10.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
            offset: Vector::new(0.0, 10.0),
            blur_radius: 28.0,
        },
        ..Default::default()
    });

    let backdrop = mouse_area(
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| container::Style {
                background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.55).into()),
                ..Default::default()
            }),
    )
    .on_press(map_action(QuickSwitcherAction::Close))
    .boxed();

    let centered_modal = container(opaque(capture_focused_keyboard(modal_card.boxed())))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Top)
        .padding(Padding {
            top: 64.0,
            right: 16.0,
            bottom: 16.0,
            left: 16.0,
        })
        .boxed();

    Stack::with_children(vec![backdrop, centered_modal])
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn build_empty_state<'a>(
    state: &'a QuickSwitcherState,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, QuickSwitcherAction> {
    let p = *palette;
    let message = if state.query.trim().is_empty() {
        "No items available."
    } else {
        "No matching tabs, bookmarks, history, archives, or commands."
    };

    container(
        text(message)
            .size(crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size))
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_secondary),
    )
    .width(Length::Fill)
    .padding([20, 12])
    .center_x(Length::Fill)
    .boxed()
}

#[allow(clippy::too_many_arguments)]
fn build_results_list<'a, M: Clone + 'static>(
    window_id: Option<iced::window::Id>,
    items: &'a [QuickSwitcherItem],
    selected_idx: usize,
    scroll_y: f32,
    palette: &AppPalette,
    ui_font_size: u16,
    map_action: impl Fn(QuickSwitcherAction) -> M + Copy + 'static,
    on_scroll: impl Fn(f32) -> Option<M> + 'a,
) -> Element<'a, M> {
    let ui_scale = scry_core::ui_font_scale(ui_font_size).max(1.0);
    let est_heights: Vec<f32> = items
        .iter()
        .map(|it| {
            if it.subtitle.trim().is_empty() {
                (38.0 * ui_scale).round()
            } else {
                (52.0 * ui_scale).round()
            }
        })
        .collect();
    let plan = scry_core::compute_virtual_stream_plan_with_params(
        &est_heights,
        scroll_y,
        MODAL_MAX_HEIGHT - 64.0,
        (selected_idx < items.len()).then_some(selected_idx),
        scry_core::VirtualStreamPlanParams {
            card_spacing: 4.0,
            threshold: 24,
            overscan_px: 300.0,
            min_viewport_height: 240.0,
            min_mounted_items: 10,
            chunk_size: 4,
        },
    );

    let make_row = |idx: usize| -> Element<'a, M> {
        let item = &items[idx];
        container(
            build_result_row(idx, item, idx == selected_idx, palette, ui_font_size)
                .map(map_action)
                .boxed(),
        )
        .id(quick_switcher_row_id(window_id, idx))
        .width(Length::Fill)
        .boxed()
    };

    let mut list = column![].spacing(4).width(Length::Fill);
    if plan.top_spacer_px > 0.5 {
        list = list.push(Space::new().height(Length::Fixed(plan.top_spacer_px)).boxed());
    }
    for idx in plan.first_range {
        list = list.push(make_row(idx));
    }
    if let Some(second) = plan.second_range {
        if plan.middle_spacer_px > 0.5 {
            list = list.push(
                Space::new()
                    .height(Length::Fixed(plan.middle_spacer_px))
                    .boxed(),
            );
        }
        for idx in second {
            list = list.push(make_row(idx));
        }
    }
    if plan.bottom_spacer_px > 0.5 {
        list = list.push(
            Space::new()
                .height(Length::Fixed(plan.bottom_spacer_px))
                .boxed(),
        );
    }

    crate::scroll_ops::autoscroll_scrollable(
        scrollable(list)
            .id(quick_switcher_scroll_id(window_id))
            .direction(crate::scroll_ops::slim_vertical_scrollbar())
            .on_scroll(move |ev| {
                let y = ev.viewport.absolute_offset().y;
                if (y - scroll_y).abs() > 8.0 || (y == 0.0 && scroll_y > 0.0) {
                    on_scroll(y)
                } else {
                    None
                }
            })
            .width(Length::Fill)
            .height(Length::Shrink),
    )
}

fn build_result_row<'a>(
    idx: usize,
    item: &'a QuickSwitcherItem,
    is_selected: bool,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, QuickSwitcherAction> {
    let p = *palette;
    let badge = crate::toolbar::toolbar_pill_scaled(item.kind.badge_label(), &p, ui_font_size);

    let mut text_col = column![
        text(item.title.as_str())
            .size(crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size))
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary)
    ]
    .spacing(2)
    .width(Length::Fill);

    if !item.subtitle.trim().is_empty() {
        text_col = text_col.push(
            text(item.subtitle.as_str())
                .size(crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size))
                .wrapping(Wrapping::WordOrGlyph)
                .color(p.text_secondary)
                .boxed(),
        );
    }

    let content = row![badge, text_col]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill);

    button(content)
        .on_press(QuickSwitcherAction::Activate(Some(idx)))
        .width(Length::Fill)
        .padding([8, 10])
        .style(move |_theme, status| {
            let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let bg = if is_selected || is_hovered {
                p.bg_card_hover
            } else {
                p.bg_card
            };
            let border_color = if is_selected {
                p.accent
            } else if is_hovered {
                p.border_color
            } else {
                Color::TRANSPARENT
            };
            button::Style {
                background: Some(bg.into()),
                text_color: p.text_primary,
                border: Border {
                    color: border_color,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            }
        })
        .boxed()
}

#[cfg(test)]
mod tests {
    use scry_core::QuickSwitcherKind;

    use super::*;
    use crate::theme::DARK_PALETTE;

    #[test]
    fn quick_switcher_input_id_is_deterministic_per_window() {
        let wid = iced::window::Id::unique();
        assert_eq!(quick_switcher_input_id(wid), quick_switcher_input_id(Some(wid)));
        assert_ne!(quick_switcher_input_id(wid), quick_switcher_input_id(None));
    }

    #[test]
    fn view_quick_switcher_builds_for_empty_and_populated_states() {
        let wid = iced::window::Id::unique();

        let empty = QuickSwitcherState {
            is_open: true,
            ..Default::default()
        };
        let _ = view_quick_switcher(wid, &empty, DARK_PALETTE);

        let empty_with_query = QuickSwitcherState {
            is_open: true,
            query: "nonexistent".to_string(),
            ..Default::default()
        };
        let _ = view_quick_switcher(wid, &empty_with_query, DARK_PALETTE);

        let populated = QuickSwitcherState {
            is_open: true,
            window_id: None,
            query: "rust".to_string(),
            selected_idx: 1,
            items: vec![
                QuickSwitcherItem {
                    kind: QuickSwitcherKind::OpenTab {
                        window_id: 1,
                        tab_id: 2,
                    },
                    title: "/g/ — Rust Desktop GUI".to_string(),
                    subtitle: "https://boards.4chan.org/g/thread/12345".to_string(),
                    url: Some("https://boards.4chan.org/g/thread/12345".to_string()),
                    score: 140,
                },
                QuickSwitcherItem {
                    kind: QuickSwitcherKind::Bookmark,
                    title: "Rust Bookmarks".to_string(),
                    subtitle: "https://www.rust-lang.org".to_string(),
                    url: Some("https://www.rust-lang.org".to_string()),
                    score: 120,
                },
                QuickSwitcherItem {
                    kind: QuickSwitcherKind::History,
                    title: "Recent History Entry".to_string(),
                    subtitle: String::new(),
                    url: Some("https://example.com".to_string()),
                    score: 90,
                },
                QuickSwitcherItem {
                    kind: QuickSwitcherKind::Archive,
                    title: "Archived Thread".to_string(),
                    subtitle: "4chan / g".to_string(),
                    url: Some("https://boards.4chan.org/g/thread/99999".to_string()),
                    score: 80,
                },
                QuickSwitcherItem {
                    kind: QuickSwitcherKind::Command {
                        command: scry_core::ShellCommand::OpenSettings,
                    },
                    title: "Open Settings".to_string(),
                    subtitle: "Shell command".to_string(),
                    url: None,
                    score: 70,
                },
            ],
            cached_archives: Vec::new(),
            ..Default::default()
        };
        let _ = view_quick_switcher(wid, &populated, DARK_PALETTE);
    }
}
