//! Native Iced centered `OpenTabsSearch` modal overlay (`Ctrl+Alt+f`) for full-text searching
//! across loaded post/comment bodies of all open tabs.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::text::Wrapping;
use iced::widget::{
    Id, Space, Stack, button, column, container, mouse_area, opaque, row, scrollable, text,
    text_input,
};
use iced::{Alignment, Border, Color, Element, Length, Padding, Shadow, Vector, Widget};
use scry_core::OpenTabSearchHit;
use scry_runtime::{OpenTabsSearchAction, OpenTabsSearchState};

use crate::input_capture::capture_focused_keyboard;
use crate::theme::{AppPalette, text_input_style};
use crate::toolbar::{toolbar_pill, toolbar_toggle_button};

const INPUT_ID_PREFIX: &str = "open_tabs_search_input";
const SCROLL_ID_PREFIX: &str = "open_tabs_search_scroll";
const ROW_ID_PREFIX: &str = "open_tabs_search_row";
const MODAL_MAX_WIDTH: f32 = 700.0;
const MODAL_MAX_HEIGHT: f32 = 500.0;

pub fn open_tabs_search_input_id(window_id: impl Into<Option<iced::window::Id>>) -> Id {
    match window_id.into() {
        Some(wid) => Id::from(format!("{INPUT_ID_PREFIX}_{wid}")),
        None => Id::new(INPUT_ID_PREFIX),
    }
}

pub fn open_tabs_search_scroll_id(window_id: impl Into<Option<iced::window::Id>>) -> Id {
    match window_id.into() {
        Some(wid) => Id::from(format!("{SCROLL_ID_PREFIX}_{wid}")),
        None => Id::new(SCROLL_ID_PREFIX),
    }
}

pub fn open_tabs_search_row_id(window_id: impl Into<Option<iced::window::Id>>, idx: usize) -> Id {
    match window_id.into() {
        Some(wid) => Id::from(format!("{ROW_ID_PREFIX}_{wid}_{idx}")),
        None => Id::from(format!("{ROW_ID_PREFIX}_{idx}")),
    }
}

pub fn view_open_tabs_search<'a>(
    window_id: impl Into<Option<iced::window::Id>>,
    state: &'a OpenTabsSearchState,
    palette: AppPalette,
) -> Element<'a, OpenTabsSearchAction> {
    let p = palette;
    let wid = window_id.into();

    let input = text_input(
        "Search text across open tabs (substring or /regex/i)...",
        &state.query,
    )
    .id(open_tabs_search_input_id(wid))
    .on_input(OpenTabsSearchAction::SetQuery)
    .on_submit(OpenTabsSearchAction::Activate(None))
    .padding([10, 12])
    .width(Length::Fill)
    .style(move |_theme, status| text_input_style(&p, status));

    let mut header_row = row![input].spacing(8).align_y(Alignment::Center);
    if !state.is_private_window {
        header_row = header_row.push(toolbar_toggle_button(
            "All Windows",
            state.all_windows,
            &p,
            OpenTabsSearchAction::ToggleAllWindows,
        ));
    }
    if !state.query.trim().is_empty() {
        header_row = header_row.push(toolbar_pill(format!("{} hits", state.hits.len()), &p));
    }

    let body: Element<'a, OpenTabsSearchAction> = if state.query.trim().is_empty() {
        container(
            text("Type to search post and comment bodies across open tabs.")
                .size(13)
                .color(p.text_secondary),
        )
        .width(Length::Fill)
        .padding([20, 12])
        .center_x(Length::Fill)
        .boxed()
    } else if state.hits.is_empty() {
        container(
            text("No matching posts in open tabs.")
                .size(13)
                .color(p.text_secondary),
        )
        .width(Length::Fill)
        .padding([20, 12])
        .center_x(Length::Fill)
        .boxed()
    } else {
        let mut list = column![].spacing(4).width(Length::Fill);
        for (idx, hit) in state.hits.iter().enumerate() {
            list = list.push(
                container(build_hit_row(idx, hit, idx == state.selected_idx, &p))
                    .id(open_tabs_search_row_id(wid, idx))
                    .width(Length::Fill)
                    .boxed(),
            );
        }
        scrollable(list)
            .id(open_tabs_search_scroll_id(wid))
            .direction(crate::scroll_ops::slim_vertical_scrollbar())
            .auto_scroll(true)
            .width(Length::Fill)
            .height(Length::Shrink)
            .boxed()
    };

    let modal_card = container(
        column![header_row, body]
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
    .on_press(OpenTabsSearchAction::Close)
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

fn build_hit_row<'a>(
    idx: usize,
    hit: &'a OpenTabSearchHit,
    is_selected: bool,
    palette: &AppPalette,
) -> Element<'a, OpenTabsSearchAction> {
    let p = *palette;
    let badge = toolbar_pill(hit.plugin_id.to_ascii_uppercase(), &p);
    let header_text = if hit.author.trim().is_empty() {
        hit.tab_title.clone()
    } else {
        format!("{} · {}", hit.tab_title, hit.author)
    };
    let text_col = column![
        text(header_text)
            .size(12)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_muted),
        text(hit.snippet.as_str())
            .size(13)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary),
    ]
    .spacing(2)
    .width(Length::Fill);

    let content = row![badge, text_col]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill);

    button(content)
        .on_press(OpenTabsSearchAction::Activate(Some(idx)))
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
