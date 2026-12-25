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
    view_open_tabs_search_with_scroll(
        window_id,
        state,
        palette,
        0.0,
        std::convert::identity,
        |_| None,
    )
}

/// Renders the centered `OpenTabsSearch` modal overlay with virtualized hit slicing driven
/// by `scroll_y` (keeping `state.selected_idx` mounted for keyboard scroll-into-view).
pub fn view_open_tabs_search_with_scroll<'a, M: Clone + 'static>(
    window_id: impl Into<Option<iced::window::Id>>,
    state: &'a OpenTabsSearchState,
    palette: AppPalette,
    scroll_y: f32,
    map_action: impl Fn(OpenTabsSearchAction) -> M + Copy + 'static,
    on_scroll: impl Fn(f32) -> Option<M> + 'a,
) -> Element<'a, M> {
    view_open_tabs_search_with_scroll_scaled(
        window_id,
        state,
        crate::UiChromeContext::default_for(palette),
        scroll_y,
        map_action,
        on_scroll,
    )
}

pub fn view_open_tabs_search_with_scroll_scaled<'a, M: Clone + 'static>(
    window_id: impl Into<Option<iced::window::Id>>,
    state: &'a OpenTabsSearchState,
    chrome: crate::UiChromeContext,
    scroll_y: f32,
    map_action: impl Fn(OpenTabsSearchAction) -> M + Copy + 'static,
    on_scroll: impl Fn(f32) -> Option<M> + 'a,
) -> Element<'a, M> {
    let p = chrome.palette;
    let ui_font_size = chrome.ui_font_size;
    let wid = window_id.into();
    let input_pt = crate::toolbar::scaled_toolbar_pt(14.0, ui_font_size);
    let body_pt = crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size);

    let input = text_input(
        "Search text across open tabs (substring or /regex/i)...",
        &state.query,
    )
    .id(open_tabs_search_input_id(wid))
    .size(input_pt)
    .on_input(move |q| map_action(OpenTabsSearchAction::SetQuery(q)))
    .on_submit(map_action(OpenTabsSearchAction::Activate(None)))
    .padding([10, 12])
    .width(Length::Fill)
    .style(move |_theme, status| text_input_style(&p, status));

    let mut header_row = row![input].spacing(8).align_y(Alignment::Center);
    if !state.is_private_window {
        header_row = header_row.push(crate::toolbar::toolbar_toggle_button_scaled(
            "All Windows",
            state.all_windows,
            &p,
            ui_font_size,
            map_action(OpenTabsSearchAction::ToggleAllWindows),
        ));
    }
    if !state.query.trim().is_empty() {
        header_row = header_row.push(crate::toolbar::toolbar_pill_scaled(
            format!("{} hits", state.hits.len()),
            &p,
            ui_font_size,
        ));
    }

    let body: Element<'a, M> = if state.query.trim().is_empty() {
        container(
            text("Type to search post and comment bodies across open tabs.")
                .size(body_pt)
                .color(p.text_secondary),
        )
        .width(Length::Fill)
        .padding([20, 12])
        .center_x(Length::Fill)
        .boxed()
    } else if state.hits.is_empty() {
        container(
            text("No matching posts in open tabs.")
                .size(body_pt)
                .color(p.text_secondary),
        )
        .width(Length::Fill)
        .padding([20, 12])
        .center_x(Length::Fill)
        .boxed()
    } else {
        let est_row_h = (64.0 * scry_core::ui_font_scale(ui_font_size).max(1.0)).round();
        let est_heights = vec![est_row_h; state.hits.len()];
        let plan = scry_core::compute_virtual_stream_plan_with_params(
            &est_heights,
            scroll_y,
            MODAL_MAX_HEIGHT - 64.0,
            (state.selected_idx < state.hits.len()).then_some(state.selected_idx),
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
            let hit = &state.hits[idx];
            container(
                build_hit_row(idx, hit, idx == state.selected_idx, &p, ui_font_size)
                    .map(map_action)
                    .boxed(),
            )
            .id(open_tabs_search_row_id(wid, idx))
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
                .id(open_tabs_search_scroll_id(wid))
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
    .on_press(map_action(OpenTabsSearchAction::Close))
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
    ui_font_size: u16,
) -> Element<'a, OpenTabsSearchAction> {
    let p = *palette;
    let badge = crate::toolbar::toolbar_pill_scaled(
        hit.plugin_id.to_ascii_uppercase(),
        &p,
        ui_font_size,
    );
    let header_text = if hit.author.trim().is_empty() {
        hit.tab_title.clone()
    } else {
        format!("{} · {}", hit.tab_title, hit.author)
    };
    let text_col = column![
        text(header_text)
            .size(crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size))
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_muted),
        text(hit.snippet.as_str())
            .size(crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size))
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
