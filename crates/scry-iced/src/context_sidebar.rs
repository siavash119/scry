//! Iced renderer for the docked right-edge `ContextSidebar`, `ThreadMinimap` slim rail,
//! and declarative `ContextInfoPanelSpec` cards.

use std::collections::HashSet;
use std::sync::Arc;

use iced::Widget as _;
use iced::advanced::layout::{self, Layout};
use iced::advanced::overlay;
use iced::advanced::renderer::{self, Quad};
use iced::advanced::text::{self as adv_text, Renderer as _};
use iced::advanced::widget::{self, Tree};
use iced::advanced::{Renderer as _, Shell, Widget as AdvancedWidget};
use iced::mouse;
use iced::widget::{
    Column, Row, Space, button, column, container, mouse_area, row, scrollable, span, text,
    tooltip,
};
use iced::{Alignment, Border, Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};

use scry_core::{
    CONTEXT_SIDEBAR_SLIM_RAIL_WIDTH, ContextInfoAccordion, ContextInfoPanelSpec, ContextInfoTone,
    ContextSidebarAction, ContextSidebarBody, ContextSidebarPanelSpec, IconId,
    MAX_CONTEXT_SIDEBAR_SPLIT_RATIO, MIN_CONTEXT_SIDEBAR_SPLIT_RATIO, MinimapSpec, RichTextSpan,
    RichTextStyle, ui_font_scale,
};
use scry_runtime::ContextSidebarViewModel;

use crate::icons::icon as svg_icon;
use crate::theme::AppPalette;

/// Width of the vertical resize divider on the left edge of the `ContextSidebar` content pane.
pub const CONTEXT_SIDEBAR_RESIZER_WIDTH: f32 = 5.0;
/// Height of the horizontal split divider between stacked `ContextSidebar` content panes.
pub const CONTEXT_SIDEBAR_SPLIT_HANDLE_HEIGHT: f32 = 5.0;

fn with_alpha(c: Color, alpha: f32) -> Color {
    Color {
        a: (c.a * alpha).clamp(0.0, 1.0),
        ..c
    }
}

/// Callbacks mapping `ContextSidebar` UI events to the host's `ShellMessage`.
pub struct ContextSidebarCallbacks<'a, M> {
    pub on_action: Arc<dyn Fn(ContextSidebarAction) -> M + 'a>,
    pub on_width_resize_started: M,
    pub on_width_resize_ended: M,
    pub on_width_reset: M,
    pub on_split_resize_started: M,
    pub on_split_resize_ended: M,
}

/// Renders the docked right-edge `ContextSidebar` (optional content pane + optional slim rail).
/// Returns `None` when `vm.is_visible()` is `false` (closed or active tab offers no panels).
pub fn view_context_sidebar<'a, M: Clone + 'a>(
    vm: ContextSidebarViewModel,
    p: AppPalette,
    ui_font_size: u16,
    is_resizing_width: bool,
    is_resizing_split: bool,
    cb: ContextSidebarCallbacks<'a, M>,
) -> Option<Element<'a, M>> {
    if !vm.is_visible() {
        return None;
    }

    let font_scale = ui_font_scale(ui_font_size);
    let show_content = vm.show_content_pane();
    let show_slim = vm.show_slim_rail();
    let mut root_children: Vec<Element<'a, M>> = Vec::with_capacity(3);

    if show_content {
        let resizer = mouse_area(
            container(Space::new())
                .width(Length::Fixed(CONTEXT_SIDEBAR_RESIZER_WIDTH))
                .height(Length::Fill)
                .style(move |_theme| container::Style {
                    background: Some(
                        if is_resizing_width {
                            p.accent
                        } else {
                            p.border_color
                        }
                        .into(),
                    ),
                    ..Default::default()
                }),
        )
        .interaction(mouse::Interaction::ResizingHorizontally)
        .on_press(cb.on_width_resize_started)
        .on_release(cb.on_width_resize_ended)
        .on_double_click(cb.on_width_reset);
        root_children.push(resizer.boxed());

        let content_pane = view_content_pane(
            &vm,
            p,
            font_scale,
            is_resizing_split,
            cb.on_action.clone(),
            cb.on_split_resize_started,
            cb.on_split_resize_ended,
        );
        root_children.push(content_pane);
    }

    if show_slim
        && let Some(slim_panel) = vm.slim_rail_panel
    {
        let rail = view_slim_rail(slim_panel, p, font_scale, cb.on_action);
        root_children.push(rail);
    }

    Some(
        Row::with_children(root_children)
            .width(Length::Shrink)
            .height(Length::Fill)
            .boxed(),
    )
}

fn view_content_pane<'a, M: Clone + 'a>(
    vm: &ContextSidebarViewModel,
    p: AppPalette,
    font_scale: f32,
    is_resizing_split: bool,
    on_action: Arc<dyn Fn(ContextSidebarAction) -> M + 'a>,
    on_split_resize_started: M,
    on_split_resize_ended: M,
) -> Element<'a, M> {
    let header = view_content_header(vm, p, font_scale, on_action.clone());

    let body: Element<'a, M> = match (&vm.active_content_panel, &vm.split_content_panel) {
        (Some(top), Some(bottom)) => {
            let clamped = vm.split_ratio.clamp(
                MIN_CONTEXT_SIDEBAR_SPLIT_RATIO,
                MAX_CONTEXT_SIDEBAR_SPLIT_RATIO,
            );
            let top_portion = ((clamped * 1000.0).round() as u16).max(1);
            let bot_portion = 1000u16.saturating_sub(top_portion).max(1);
            let top_elem = container(view_panel_body(
                top,
                &vm.expanded_accordions,
                p,
                font_scale,
                on_action.clone(),
            ))
            .width(Length::Fill)
            .height(Length::FillPortion(top_portion));
            let split_handle = mouse_area(
                container(Space::new())
                    .width(Length::Fill)
                    .height(Length::Fixed(CONTEXT_SIDEBAR_SPLIT_HANDLE_HEIGHT))
                    .style(move |_theme| container::Style {
                        background: Some(
                            if is_resizing_split {
                                p.accent
                            } else {
                                p.border_color
                            }
                            .into(),
                        ),
                        ..Default::default()
                    }),
            )
            .interaction(mouse::Interaction::ResizingVertically)
            .on_press(on_split_resize_started)
            .on_release(on_split_resize_ended);
            let bot_elem = container(view_panel_body(
                bottom,
                &vm.expanded_accordions,
                p,
                font_scale,
                on_action,
            ))
            .width(Length::Fill)
            .height(Length::FillPortion(bot_portion));
            column![top_elem, split_handle, bot_elem]
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed()
        }
        (Some(active), None) => {
            view_panel_body(active, &vm.expanded_accordions, p, font_scale, on_action)
        }
        (None, _) => Space::new().width(Length::Fill).height(Length::Fill).boxed(),
    };

    container(
        column![header, body]
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fixed(
        (vm.content_width - CONTEXT_SIDEBAR_RESIZER_WIDTH).max(1.0),
    ))
    .height(Length::Fill)
    .style(move |_theme| container::Style {
        background: Some(p.bg_surface.into()),
        border: Border {
            color: p.border_color,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

fn view_content_header<'a, M: Clone + 'a>(
    vm: &ContextSidebarViewModel,
    p: AppPalette,
    font_scale: f32,
    on_action: Arc<dyn Fn(ContextSidebarAction) -> M + 'a>,
) -> Element<'a, M> {
    let mut tabs_row = Row::new().spacing(4).align_y(Alignment::Center);
    let active_id = vm.active_content_panel.as_ref().map(|x| x.id.as_str());

    for panel in &vm.available_content_panels {
        let is_active = active_id == Some(panel.id.as_str());
        let label = text(panel.title.clone())
            .size(11.5 * font_scale)
            .color(if is_active {
                p.text_primary
            } else {
                p.text_secondary
            });
        let tab_btn = button(label)
            .padding([3, 7])
            .style(move |_theme, status| {
                let bg = if is_active {
                    p.bg_card
                } else if matches!(status, button::Status::Hovered) {
                    with_alpha(p.bg_card, 0.6)
                } else {
                    Color::TRANSPARENT
                };
                button::Style {
                    background: Some(bg.into()),
                    text_color: if is_active {
                        p.text_primary
                    } else {
                        p.text_secondary
                    },
                    border: Border {
                        color: if is_active {
                            p.accent
                        } else {
                            Color::TRANSPARENT
                        },
                        width: if is_active { 1.0 } else { 0.0 },
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press((on_action)(ContextSidebarAction::SelectContentPanel(
                panel.id.clone(),
            )));
        tabs_row = tabs_row.push(tab_btn);
    }

    let mut controls = Row::new().spacing(3).align_y(Alignment::Center);

    if vm.available_content_panels.len() > 1 {
        let split_active = vm.split_content_panel.is_some();
        let next_split_id = vm
            .available_content_panels
            .iter()
            .find(|panel| Some(panel.id.as_str()) != active_id)
            .map(|panel| panel.id.clone());
        if let Some(target_id) = next_split_id {
            let split_btn = icon_btn(
                IconId::Sitemap,
                if split_active {
                    p.accent
                } else {
                    p.text_secondary
                },
                "Split Pane Vertically",
                p,
                font_scale,
                (on_action)(ContextSidebarAction::ToggleSplitPanel(target_id)),
            );
            controls = controls.push(split_btn);
        }
    }

    if vm.slim_rail_panel.is_some() {
        let rail_btn = icon_btn(
            IconId::ChartColumn,
            if vm.slim_rail_open {
                p.accent
            } else {
                p.text_secondary
            },
            "Toggle Minimap Rail",
            p,
            font_scale,
            (on_action)(ContextSidebarAction::ToggleSlimRail),
        );
        controls = controls.push(rail_btn);
    }

    controls = controls.push(icon_btn(
        IconId::Xmark,
        p.text_secondary,
        "Close Info Sidebar",
        p,
        font_scale,
        (on_action)(ContextSidebarAction::ToggleOpen),
    ));

    container(
        row![tabs_row, Space::new().width(Length::Fill), controls]
            .align_y(Alignment::Center)
            .spacing(4),
    )
    .width(Length::Fill)
    .padding([6, 8])
    .style(move |_theme| container::Style {
        background: Some(p.bg_card.into()),
        border: Border {
            color: p.border_color,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

fn view_panel_body<'a, M: Clone + 'a>(
    panel: &ContextSidebarPanelSpec,
    expanded_accordions: &HashSet<(String, String)>,
    p: AppPalette,
    font_scale: f32,
    on_action: Arc<dyn Fn(ContextSidebarAction) -> M + 'a>,
) -> Element<'a, M> {
    match &panel.body {
        ContextSidebarBody::InfoCard(spec) => {
            view_info_card(&panel.id, spec, expanded_accordions, p, font_scale, on_action)
        }
        ContextSidebarBody::Minimap(spec) => {
            view_minimap_widget(spec.clone(), p, font_scale, on_action)
        }
    }
}

fn view_rich_spans<'a, M: Clone + 'a>(
    panel_id: &str,
    spans: &[RichTextSpan<String>],
    font_size: f32,
    base_color: Color,
    p: AppPalette,
    on_action: Arc<dyn Fn(ContextSidebarAction) -> M + 'a>,
) -> Element<'a, M> {
    let rendered: Vec<iced::widget::text::Span<'a, String>> = spans
        .iter()
        .map(|sp| {
            let color = if sp.link.is_some() {
                p.accent
            } else {
                match sp.style {
                    RichTextStyle::Muted => p.text_muted,
                    RichTextStyle::Accent | RichTextStyle::QuoteLink => p.accent,
                    RichTextStyle::AccentOrange => p.accent_orange,
                    RichTextStyle::Quote => p.accent_green,
                    RichTextStyle::Danger => p.danger,
                    _ => base_color,
                }
            };
            let mut s = span(sp.text.clone()).color(color).size(font_size);
            if sp.link.is_some() {
                s = s.underline(true);
            }
            if let Some(ref target) = sp.link {
                s = s.link(target.clone());
            }
            s
        })
        .collect();
    let pid = panel_id.to_string();
    crate::rich_text::wrap_snapped_rich_text(
        rendered,
        font_size,
        base_color,
        iced::widget::text::Wrapping::WordOrGlyph,
        move |rt| {
            let pid = pid.clone();
            let on_action = on_action.clone();
            rt.on_link_click(move |target| {
                (on_action)(ContextSidebarAction::OpenLink {
                    panel_id: pid.clone(),
                    target,
                    background: false,
                })
            })
            .boxed()
        },
    )
}

fn view_info_card<'a, M: Clone + 'a>(
    panel_id: &str,
    spec: &ContextInfoPanelSpec,
    expanded_accordions: &HashSet<(String, String)>,
    p: AppPalette,
    font_scale: f32,
    on_action: Arc<dyn Fn(ContextSidebarAction) -> M + 'a>,
) -> Element<'a, M> {
    let mut col: Column<Element<'a, M>> = Column::new().spacing(10).padding([10, 10]);

    let mut title_row: Row<Element<'a, M>> = Row::new().spacing(6).align_y(Alignment::Center);
    title_row = title_row.push(
        text(spec.title.clone())
            .size(14.0 * font_scale)
            .color(p.text_primary)
            .boxed(),
    );
    if let Some(ref badge) = spec.badge {
        let tone_color = match badge.tone {
            ContextInfoTone::Muted => p.text_secondary,
            ContextInfoTone::Accent => p.accent,
            ContextInfoTone::Success => p.accent_green,
            ContextInfoTone::Danger => p.danger,
        };
        title_row = title_row.push(
            container(
                text(badge.label.clone())
                    .size(10.5 * font_scale)
                    .color(tone_color),
            )
            .padding([2, 6])
            .style(move |_theme| container::Style {
                background: Some(with_alpha(tone_color, 0.16).into()),
                border: Border {
                    color: with_alpha(tone_color, 0.5),
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed(),
        );
    }
    title_row = title_row.push(Space::new().width(Length::Fill).boxed());
    if let Some(ref action_id) = spec.refresh_action_id {
        title_row = title_row.push(icon_btn(
            IconId::RotateRight,
            p.text_secondary,
            "Refresh",
            p,
            font_scale,
            (on_action)(ContextSidebarAction::RefreshPanel {
                panel_id: panel_id.to_string(),
                action_id: action_id.clone(),
            }),
        ));
    }
    col = col.push(title_row.boxed());

    if let Some(ref subtitle) = spec.subtitle
        && !subtitle.trim().is_empty()
    {
        col = col.push(
            text(subtitle.clone())
                .size(11.5 * font_scale)
                .color(p.text_secondary)
                .boxed(),
        );
    }

    if spec.is_loading {
        col = col.push(
            row![
                svg_icon(IconId::Spinner, 12.0 * font_scale, p.accent),
                text("Loading...")
                    .size(11.5 * font_scale)
                    .color(p.text_secondary),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .boxed(),
        );
    }

    if let Some(ref err) = spec.error {
        col = col.push(
            container(text(err.clone()).size(11.5 * font_scale).color(p.danger))
                .width(Length::Fill)
                .padding([6, 8])
                .style(move |_theme| container::Style {
                    background: Some(with_alpha(p.danger, 0.12).into()),
                    border: Border {
                        color: with_alpha(p.danger, 0.45),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
        );
    }

    if !spec.stats.is_empty() {
        let mut stats_row: Row<Element<'a, M>> = Row::new().spacing(6);
        for st in &spec.stats {
            let pill = container(
                column![
                    text(st.value.clone())
                        .size(12.5 * font_scale)
                        .color(p.text_primary),
                    text(st.label.clone())
                        .size(10.0 * font_scale)
                        .color(p.text_muted),
                ]
                .spacing(1),
            )
            .padding([5, 8])
            .style(move |_theme| container::Style {
                background: Some(p.bg_card.into()),
                border: Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed();
            stats_row = stats_row.push(pill);
        }
        col = col.push(stats_row.boxed());
    }

    for sec in &spec.sections {
        let mut sec_col: Column<Element<'a, M>> = Column::new().spacing(4);
        if let Some(ref heading) = sec.heading
            && !heading.trim().is_empty()
        {
            sec_col = sec_col.push(
                text(heading.clone())
                    .size(11.5 * font_scale)
                    .color(p.text_muted)
                    .boxed(),
            );
        }
        if !sec.spans.is_empty() {
            sec_col = sec_col.push(view_rich_spans(
                panel_id,
                &sec.spans,
                12.0 * font_scale,
                p.text_primary,
                p,
                on_action.clone(),
            ));
        }
        col = col.push(sec_col.boxed());
    }

    for acc in &spec.accordions {
        let is_expanded = expanded_accordions.contains(&(panel_id.to_string(), acc.id.clone()));
        col = col.push(view_accordion(
            panel_id,
            acc,
            is_expanded,
            p,
            font_scale,
            on_action.clone(),
        ));
    }

    scrollable(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .auto_scroll(true)
        .boxed()
}

fn view_accordion<'a, M: Clone + 'a>(
    panel_id: &str,
    acc: &ContextInfoAccordion,
    is_expanded: bool,
    p: AppPalette,
    font_scale: f32,
    on_action: Arc<dyn Fn(ContextSidebarAction) -> M + 'a>,
) -> Element<'a, M> {
    let chevron = if is_expanded {
        IconId::ChevronDown
    } else {
        IconId::ChevronRight
    };
    let header_btn = button(
        row![
            svg_icon(chevron, 10.0 * font_scale, p.text_muted),
            text(acc.title.clone())
                .size(12.0 * font_scale)
                .color(p.text_primary),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([5, 7])
    .style(move |_theme, status| button::Style {
        background: Some(
            if matches!(status, button::Status::Hovered) {
                with_alpha(p.bg_card_hover, 0.9)
            } else {
                p.bg_card
            }
            .into(),
        ),
        text_color: p.text_primary,
        border: Border {
            color: p.border_color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .on_press((on_action)(ContextSidebarAction::ToggleAccordion {
        panel_id: panel_id.to_string(),
        accordion_id: acc.id.clone(),
    }));

    let mut box_col: Column<Element<'a, M>> = Column::new().spacing(4).push(header_btn.boxed());
    if is_expanded && !acc.body.is_empty() {
        box_col = box_col.push(
            container(view_rich_spans(
                panel_id,
                &acc.body,
                11.5 * font_scale,
                p.text_secondary,
                p,
                on_action,
            ))
            .width(Length::Fill)
            .padding([6, 8])
            .style(move |_theme| container::Style {
                background: Some(p.bg_base.into()),
                border: Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed(),
        );
    }
    box_col.boxed()
}

fn view_slim_rail<'a, M: Clone + 'a>(
    panel: ContextSidebarPanelSpec,
    p: AppPalette,
    font_scale: f32,
    on_action: Arc<dyn Fn(ContextSidebarAction) -> M + 'a>,
) -> Element<'a, M> {
    let count_label = match &panel.body {
        ContextSidebarBody::Minimap(m) => format!("{}", m.total_items),
        _ => String::new(),
    };

    let top_row: Row<Element<'a, M>> = Row::new()
        .spacing(2)
        .align_y(Alignment::Center)
        .push(
            text(count_label)
                .size(10.0 * font_scale)
                .color(p.text_muted)
                .boxed(),
        )
        .push(Space::new().width(Length::Fill).boxed())
        .push(icon_btn(
            IconId::Xmark,
            p.text_muted,
            "Close Minimap",
            p,
            font_scale,
            (on_action)(ContextSidebarAction::ToggleSlimRail),
        ));

    let body: Element<'a, M> = match panel.body {
        ContextSidebarBody::Minimap(spec) => view_minimap_widget(spec, p, font_scale, on_action),
        ContextSidebarBody::InfoCard(_) => {
            Space::new().width(Length::Fill).height(Length::Fill).boxed()
        }
    };

    container(
        column![
            container(top_row).padding([4, 4]).width(Length::Fill),
            body,
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fixed(CONTEXT_SIDEBAR_SLIM_RAIL_WIDTH))
    .height(Length::Fill)
    .style(move |_theme| container::Style {
        background: Some(p.bg_surface.into()),
        border: Border {
            color: p.border_color,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

fn view_minimap_widget<'a, M: Clone + 'a>(
    spec: MinimapSpec,
    p: AppPalette,
    font_scale: f32,
    on_action: Arc<dyn Fn(ContextSidebarAction) -> M + 'a>,
) -> Element<'a, M> {
    MinimapWidget {
        spec,
        palette: p,
        font_scale,
        on_action,
    }
    .boxed()
}

const MINIMAP_TRACK_INSET_Y: f32 = 2.0;

#[inline]
fn minimap_track_height(bounds_h: f32) -> f32 {
    (bounds_h - 2.0 * MINIMAP_TRACK_INSET_Y).max(1.0)
}

#[inline]
fn minimap_pointer_ratio(rel_y: f32, bounds_h: f32) -> f32 {
    let track_h = minimap_track_height(bounds_h);
    ((rel_y - MINIMAP_TRACK_INSET_Y) / track_h).clamp(0.0, 1.0)
}

#[derive(Default)]
struct MinimapWidgetState {
    is_dragging: bool,
    hover_y: Option<f32>,
    last_scrub_ratio: Option<f32>,
}

struct MinimapWidget<'a, M> {
    spec: MinimapSpec,
    palette: AppPalette,
    font_scale: f32,
    on_action: Arc<dyn Fn(ContextSidebarAction) -> M + 'a>,
}

impl<M> widget::Meta for MinimapWidget<'_, M> {}

impl<'a, M: Clone + 'a> AdvancedWidget<M, Theme, Renderer> for MinimapWidget<'a, M> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<MinimapWidgetState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(MinimapWidgetState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) {
        tree.size = limits.bounds();
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if self.spec.items.is_empty() || bounds.height <= 1.0 {
            return;
        }
        let state = tree.state.downcast_mut::<MinimapWidgetState>();
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_in(bounds) {
                    state.is_dragging = true;
                    state.hover_y = Some(pos.y);
                    let ratio = minimap_pointer_ratio(pos.y, bounds.height);
                    state.last_scrub_ratio = Some(ratio);
                    shell.publish((self.on_action)(
                        ContextSidebarAction::MinimapScrubRatio(ratio),
                    ));
                    shell.capture_event();
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.is_dragging {
                    state.is_dragging = false;
                    state.last_scrub_ratio = None;
                    shell.request_redraw();
                }
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if state.is_dragging {
                    // Track vertical scrub continuously even if pointer drifts outside the 52px rail,
                    // skipping redundant emissions when the pointer hasn't moved vertically.
                    if let Some(abs_pos) = cursor.position() {
                        let rel_y = (abs_pos.y - bounds.y).clamp(0.0, bounds.height);
                        let track_h = minimap_track_height(bounds.height);
                        let ratio = minimap_pointer_ratio(rel_y, bounds.height);
                        let min_delta = (0.5 / track_h).max(1e-5);
                        if state.last_scrub_ratio.is_none_or(|prev| {
                            (prev - ratio).abs() >= min_delta
                                || (ratio == 0.0 && prev > 0.0)
                                || (ratio == 1.0 && prev < 1.0)
                        }) {
                            state.hover_y = Some(rel_y);
                            state.last_scrub_ratio = Some(ratio);
                            shell.publish((self.on_action)(
                                ContextSidebarAction::MinimapScrubRatio(ratio),
                            ));
                        }
                        shell.capture_event();
                    }
                } else if let Some(pos) = cursor.position_in(bounds) {
                    state.hover_y = Some(pos.y);
                    shell.request_redraw();
                } else if state.hover_y.is_some() {
                    state.hover_y = None;
                    shell.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let w = bounds.width;
        let h = bounds.height;
        if w <= 2.0 || h <= 2.0 {
            return;
        }
        let state = tree.state.downcast_ref::<MinimapWidgetState>();
        let p = self.palette;
        let pad_x = 5.0;
        let track_x = bounds.x + pad_x;
        let track_y = bounds.y + MINIMAP_TRACK_INSET_Y;
        let track_w = (w - pad_x * 2.0).max(4.0);
        let track_h = (h - 2.0 * MINIMAP_TRACK_INSET_Y).max(1.0);

        let fill_rect =
            |renderer: &mut Renderer, x: f32, y: f32, rw: f32, rh: f32, color: Color| {
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(Point::new(x, y), Size::new(rw, rh)),
                        border: Border::default(),
                        ..Quad::default()
                    },
                    color,
                );
            };

        fill_rect(
            renderer,
            track_x,
            track_y,
            track_w,
            track_h,
            with_alpha(p.bg_base, 0.75),
        );

        let total = self.spec.items.len();
        if total > 0 {
            let (vp_off, vp_h) = self.spec.viewport_band_px(track_h, 8.0);
            let vp_y0 = track_y + vp_off;
            fill_rect(
                renderer,
                track_x,
                vp_y0,
                track_w,
                vp_h,
                with_alpha(p.accent, 0.18),
            );
            fill_rect(renderer, track_x, vp_y0, 2.0, vp_h, p.accent);

            if let Some(unread_idx) = self.spec.unread_start_index
                && unread_idx < total
            {
                let uy = track_y
                    + MinimapSpec::centered_bar_y(
                        (unread_idx as f32 / total as f32) * track_h,
                        1.5,
                        track_h,
                    );
                fill_rect(
                    renderer,
                    bounds.x + 2.0,
                    uy,
                    (w - 4.0).max(2.0),
                    1.5,
                    p.accent_orange,
                );
            }

            for (idx, item) in self.spec.items.iter().enumerate() {
                let (slot_off, slot_h) = MinimapSpec::item_slot_px(idx, total, track_h);
                let y = track_y + slot_off;
                if item.density > 0.05 {
                    let dw = (track_w * (0.25 + 0.65 * item.density)).min(track_w);
                    fill_rect(
                        renderer,
                        track_x + (track_w - dw),
                        y,
                        dw,
                        slot_h.min(2.5),
                        with_alpha(p.text_muted, 0.45),
                    );
                }
                if item.has_media {
                    fill_rect(
                        renderer,
                        track_x + 2.0,
                        y,
                        4.0,
                        slot_h.max(2.0),
                        with_alpha(p.accent, 0.85),
                    );
                }
                if item.is_highlight {
                    fill_rect(
                        renderer,
                        track_x + 7.0,
                        y,
                        (track_w - 9.0).max(4.0),
                        slot_h.max(2.0),
                        with_alpha(p.accent_orange, 0.85),
                    );
                }
                if item.is_search_match {
                    fill_rect(
                        renderer,
                        track_x,
                        y,
                        track_w,
                        slot_h.max(2.5),
                        p.match_highlight,
                    );
                }
            }

            if let Some(fidx) = self.spec.focused_index
                && fidx < total
            {
                let fy = track_y
                    + MinimapSpec::centered_bar_y(
                        MinimapSpec::item_center_y(fidx, total, track_h),
                        3.0,
                        track_h,
                    );
                fill_rect(
                    renderer,
                    bounds.x + 2.0,
                    fy,
                    (w - 4.0).max(2.0),
                    3.0,
                    p.accent,
                );
            }

            if let Some(hy) = state.hover_y {
                let crosshair_y =
                    (bounds.y + hy).clamp(track_y, track_y + (track_h - 1.0).max(0.0));
                fill_rect(
                    renderer,
                    bounds.x + 2.0,
                    crosshair_y,
                    (w - 4.0).max(2.0),
                    1.0,
                    with_alpha(p.text_primary, 0.6),
                );
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout,
        _renderer: &Renderer,
        viewport: &Rectangle,
        _translation: iced::Vector,
        window: Size,
    ) -> Vec<overlay::Element<'b, M, Theme, Renderer>> {
        let state = tree.state.downcast_ref::<MinimapWidgetState>();
        let Some(hy) = state.hover_y else {
            return Vec::new();
        };
        let bounds = layout.bounds();
        if bounds.height <= 1.0 || self.spec.items.is_empty() {
            return Vec::new();
        }
        let ratio = minimap_pointer_ratio(hy, bounds.height);
        let Some((_, item)) = self.spec.item_for_ratio(ratio) else {
            return Vec::new();
        };
        if item.tooltip.trim().is_empty() {
            return Vec::new();
        }
        let font_size = 11.0 * self.font_scale;
        let est_w = (item.tooltip.chars().count() as f32 * font_size * 0.58 + 16.0)
            .clamp(60.0, 260.0);
        let h = (font_size + 10.0).max(20.0);
        let anchor_right_x = (bounds.x - 6.0).max(viewport.x + 8.0);
        let min_x = viewport.x + 4.0;
        let max_x = (window.width - est_w - 4.0).max(min_x);
        let x = (anchor_right_x - est_w).clamp(min_x, max_x);
        let min_y = viewport.y + 4.0;
        let max_y = (window.height - h - 4.0).max(min_y);
        let y = (bounds.y + hy - h * 0.5).clamp(min_y, max_y);
        vec![overlay::Element::new(Box::new(MinimapTooltipOverlay {
            label: item.tooltip.clone(),
            bounds: Rectangle::new(Point::new(x, y), Size::new(est_w, h)),
            palette: self.palette,
            font_size,
        }))]
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<MinimapWidgetState>();
        if state.is_dragging {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) && !self.spec.items.is_empty() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

struct MinimapTooltipOverlay {
    label: String,
    bounds: Rectangle,
    palette: AppPalette,
    font_size: f32,
}

impl<M> overlay::Overlay<M, Theme, Renderer> for MinimapTooltipOverlay {
    fn draw(
        &self,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        _cursor: mouse::Cursor,
    ) {
        let p = self.palette;
        let bounds = self.bounds;
        renderer.with_layer(bounds, |renderer| {
            renderer.fill_quad(
                Quad {
                    bounds,
                    border: Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Quad::default()
                },
                p.bg_card,
            );
            renderer.fill_text(
                adv_text::Text {
                    content: self.label.clone(),
                    bounds: Size::new((bounds.width - 12.0).max(1.0), bounds.height),
                    size: iced::Pixels(self.font_size),
                    line_height: iced::widget::text::LineHeight::default(),
                    font: iced::Font::DEFAULT,
                    align_x: iced::alignment::Horizontal::Left.into(),
                    align_y: iced::alignment::Vertical::Center,
                    shaping: iced::widget::text::Shaping::Advanced,
                    wrapping: iced::widget::text::Wrapping::None,
                    ellipsis: iced::widget::text::Ellipsis::End,
                    hint_factor: None,
                },
                Point::new(bounds.x + 6.0, bounds.y + bounds.height * 0.5),
                p.text_primary,
                bounds,
            );
        });
    }
}

fn icon_btn<'a, M: Clone + 'a>(
    icon: IconId,
    tint: Color,
    tip: &'a str,
    p: AppPalette,
    font_scale: f32,
    msg: M,
) -> Element<'a, M> {
    let btn = button(svg_icon(icon, 12.0 * font_scale, tint))
        .padding([3, 5])
        .style(move |_theme, status| button::Style {
            background: if matches!(status, button::Status::Hovered) {
                Some(with_alpha(p.bg_base, 0.7).into())
            } else {
                None
            },
            text_color: tint,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(msg);
    tooltip(
        btn,
        container(text(tip).size(11.0 * font_scale).color(p.text_primary))
            .padding([3, 6])
            .style(move |_theme| container::Style {
                background: Some(p.bg_card.into()),
                border: Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }),
    )
    .position(tooltip::Position::Bottom)
    .gap(4)
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::{
        ContextInfoBadge, ContextInfoSection, ContextInfoStat, ContextSidebarSlot, MinimapItem,
    };

    #[test]
    fn iced_context_sidebar_returns_none_when_closed_or_empty() {
        let vm = ContextSidebarViewModel::default();
        let res = view_context_sidebar::<()>(
            vm,
            crate::theme::DARK_PALETTE,
            13,
            false,
            false,
            ContextSidebarCallbacks {
                on_action: Arc::new(|_| ()),
                on_width_resize_started: (),
                on_width_resize_ended: (),
                on_width_reset: (),
                on_split_resize_started: (),
                on_split_resize_ended: (),
            },
        );
        assert!(res.is_none());
    }

    #[test]
    fn iced_context_sidebar_builds_split_info_card_and_minimap() {
        let info_a = ContextSidebarPanelSpec {
            id: "sub_info".to_string(),
            title: "Subreddit".to_string(),
            icon: IconId::Globe,
            slot: ContextSidebarSlot::Content,
            body: ContextSidebarBody::InfoCard(ContextInfoPanelSpec {
                title: "r/rust".to_string(),
                subtitle: Some("Rust lang".to_string()),
                badge: Some(ContextInfoBadge {
                    label: "NSFW".to_string(),
                    tone: ContextInfoTone::Danger,
                }),
                stats: vec![ContextInfoStat {
                    label: "Members".to_string(),
                    value: "300k".to_string(),
                }],
                sections: vec![ContextInfoSection {
                    heading: Some("About".to_string()),
                    spans: vec![RichTextSpan::plain("Welcome")],
                }],
                accordions: vec![ContextInfoAccordion {
                    id: "rule_1".to_string(),
                    title: "1. Be kind".to_string(),
                    body: vec![RichTextSpan::plain("Code of conduct")],
                }],
                is_loading: false,
                error: None,
                refresh_action_id: Some("refresh".to_string()),
            }),
        };
        let info_b = ContextSidebarPanelSpec {
            id: "extra".to_string(),
            title: "Extra".to_string(),
            icon: IconId::FileLines,
            slot: ContextSidebarSlot::Content,
            body: ContextSidebarBody::InfoCard(ContextInfoPanelSpec::default()),
        };
        let minimap = ContextSidebarPanelSpec::minimap(MinimapSpec::from_stream_items(
            vec![MinimapItem {
                item_key: 1,
                has_media: true,
                is_search_match: true,
                is_highlight: true,
                density: 0.7,
                tooltip: "#1/1 · No.1".to_string(),
            }],
            Some(0),
            0.0,
            600.0,
            600.0,
            140.0,
            None,
        ));
        let mut expanded = HashSet::new();
        expanded.insert(("sub_info".to_string(), "rule_1".to_string()));
        let vm = ContextSidebarViewModel {
            is_open: true,
            available_content_panels: vec![info_a.clone(), info_b.clone()],
            active_content_panel: Some(info_a),
            split_content_panel: Some(info_b),
            slim_rail_panel: Some(minimap),
            slim_rail_open: true,
            content_width: 280.0,
            split_ratio: 0.5,
            expanded_accordions: expanded,
        };
        let elem = view_context_sidebar::<()>(
            vm,
            crate::theme::DARK_PALETTE,
            13,
            false,
            false,
            ContextSidebarCallbacks {
                on_action: Arc::new(|_| ()),
                on_width_resize_started: (),
                on_width_resize_ended: (),
                on_width_reset: (),
                on_split_resize_started: (),
                on_split_resize_ended: (),
            },
        );
        assert!(elem.is_some());
    }
}
