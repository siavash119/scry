use iced::widget::text::Wrapping;
use iced::widget::{
    Space, button, checkbox, column, container, pick_list, row, text, text_input, tooltip,
};
use iced::{Alignment, Border, Element, Font, Length, Widget};

use crate::theme::{AppPalette, checkbox_style, text_input_style, validated_text_input_style};
use crate::toolbar::{
    toolbar_button, toolbar_button_style, toolbar_disabled_button_style, toolbar_pill,
    toolbar_toggle_button, toolbar_toggle_button_style,
};

pub use scry_core::{
    KEYBIND_CONTROL_HEIGHT, KEYBIND_ROW_HEIGHT, KEYBIND_TRACK_GAP, KEYBIND_TRACK2_WIDTH,
    KEYBIND_TRACK3_GAP, KEYBIND_TRACK3_RECORD_WIDTH, KEYBIND_TRACK3_RESET_WIDTH,
    KEYBIND_TRACK3_WIDTH, SETTINGS_CARD_HEADER_HEIGHT,
};

/// Single responsive detail-pane width threshold below which settings rows stack vertically.
pub const SETTINGS_ROW_STACK_BREAKPOINT: f32 = 500.0;

/// Specification for [`settings_path_row`], pairing an editable path `text_input` with a
/// mandatory native file/folder picker (`Browse…`) button and optional `Save`, `Open Folder`,
/// and `Reset` actions.
pub struct SettingsPathRowSpec<'a, M> {
    pub label: String,
    pub description: Option<String>,
    pub placeholder: String,
    pub draft_value: String,
    pub active_value: String,
    pub show_active_caption: bool,
    pub on_input: Box<dyn Fn(String) -> M + 'a>,
    pub on_save: Option<M>,
    pub always_enable_save: bool,
    pub on_browse: M,
    pub on_open_folder: Option<M>,
    pub on_reset: Option<M>,
}

impl<'a, M> SettingsPathRowSpec<'a, M> {
    pub fn new(
        label: impl Into<String>,
        placeholder: impl Into<String>,
        draft_value: impl Into<String>,
        active_value: impl Into<String>,
        on_input: impl Fn(String) -> M + 'a,
        on_browse: M,
    ) -> Self {
        Self {
            label: label.into(),
            description: None,
            placeholder: placeholder.into(),
            draft_value: draft_value.into(),
            active_value: active_value.into(),
            show_active_caption: false,
            on_input: Box::new(on_input),
            on_save: None,
            always_enable_save: false,
            on_browse,
            on_open_folder: None,
            on_reset: None,
        }
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn show_active_caption(mut self, show: bool) -> Self {
        self.show_active_caption = show;
        self
    }

    pub fn on_save(mut self, msg: M) -> Self {
        self.on_save = Some(msg);
        self
    }

    pub fn always_enable_save(mut self, always: bool) -> Self {
        self.always_enable_save = always;
        self
    }

    pub fn on_open_folder(mut self, msg: M) -> Self {
        self.on_open_folder = Some(msg);
        self
    }

    pub fn on_reset(mut self, msg: Option<M>) -> Self {
        self.on_reset = msg;
        self
    }
}

/// Renders a themed settings section card (`bg_card`, `1px` `border_color`, `6px` radius, `16px` padding)
/// with a locked [`SETTINGS_CARD_HEADER_HEIGHT`] header row (`title` + optional right-aligned `reset_action` chip),
/// optional `subtitle`, and `body`.
pub fn settings_card<'a, M: Clone + 'a>(
    title: impl Into<String>,
    subtitle: Option<&str>,
    reset_action: Option<(String, M)>,
    body: Element<'a, M>,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let title_el = text(title.into()).size(14).color(p.text_primary);

    let header_row: Element<'a, M> = if let Some((reset_label, reset_msg)) = reset_action {
        row![
            title_el.width(Length::Fill),
            settings_reset_chip(reset_label, &p, reset_msg),
        ]
        .spacing(8)
        .height(Length::Fixed(SETTINGS_CARD_HEADER_HEIGHT))
        .align_y(Alignment::Center)
        .boxed()
    } else {
        row![title_el.width(Length::Fill)]
            .height(Length::Fixed(SETTINGS_CARD_HEADER_HEIGHT))
            .align_y(Alignment::Center)
            .boxed()
    };

    let mut header_col = column![header_row].spacing(4).width(Length::Fill);
    if let Some(sub) = subtitle
        && !sub.is_empty()
    {
        header_col = header_col.push(text(sub.to_string()).size(11).color(p.text_muted).boxed());
    }

    container(column![header_col, body].spacing(12).width(Length::Fill))
        .width(Length::Fill)
        .padding(16)
        .style(move |_theme| container::Style {
            background: Some(p.bg_card.into()),
            border: Border {
                color: p.border_color,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

/// Renders a responsive label + control row using [`SETTINGS_ROW_STACK_BREAKPOINT`]:
/// stacks `label` + `description` vertically above `control` when `detail_width < 500.0`,
/// otherwise aligns `label` + `description` (`Length::Fill`) on the left and `control` (`Length::Shrink`,
/// capped so the label column always retains `>= 48%` width) on the right.
pub fn settings_row<'a, M: Clone + 'a>(
    label: impl Into<String>,
    description: Option<&str>,
    control: Element<'a, M>,
    detail_width: f32,
    palette: &AppPalette,
) -> Element<'a, M> {
    settings_row_inner(label, description, control, detail_width, false, palette)
}

fn settings_row_inner<'a, M: Clone + 'a>(
    label: impl Into<String>,
    description: Option<&str>,
    control: Element<'a, M>,
    detail_width: f32,
    force_stack: bool,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let mut label_col = column![text(label.into()).size(13).color(p.text_primary)].spacing(2);
    if let Some(desc) = description
        && !desc.is_empty()
    {
        label_col = label_col.push(text(desc.to_string()).size(11).color(p.text_muted).boxed());
    }

    if force_stack || detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
        column![label_col.width(Length::Fill), control]
            .spacing(6)
            .width(Length::Fill)
            .boxed()
    } else {
        let eff_row_w = (detail_width - 72.0).max(360.0);
        let max_ctrl_w = (eff_row_w * 0.52).max(180.0);
        row![
            label_col.width(Length::Fill),
            CappedShrinkBox {
                content: container(control).width(Length::Shrink).boxed(),
                max_width: max_ctrl_w,
            }
            .boxed(),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .boxed()
    }
}

/// Shrink-to-fit wrapper that caps the maximum horizontal width offered to its child.
pub(crate) struct CappedShrinkBox<'a, Message> {
    pub(crate) content: Element<'a, Message>,
    pub(crate) max_width: f32,
}

impl<Message> iced::advanced::widget::Meta for CappedShrinkBox<'_, Message> {}

impl<Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for CappedShrinkBox<'_, Message>
{
    fn size(&self) -> iced::Size<Length> {
        iced::Size::new(Length::Shrink, Length::Shrink)
    }

    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        self.content.tag()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        self.content.state()
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        self.content.diff(tree);
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        let max_w = if limits.infinite.width {
            self.max_width
        } else {
            self.max_width.min(limits.max.width)
        }
        .max(limits.min.width);
        let capped = iced::advanced::layout::Limits::with_flags(
            limits.min,
            iced::Size::new(max_w, limits.max.height),
            limits.compression,
            iced::Size::new(false, limits.infinite.height),
        );
        self.content.layout(tree, renderer, &capped);
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .operate(tree, layout, viewport, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        self.content
            .update(tree, event, layout, cursor, renderer, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.content
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        self.content
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
        window: iced::Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .overlay(tree, layout, renderer, viewport, translation, window)
    }
}

/// Renders the universal filesystem path editor row, always pairing an editable `text_input`
/// with a `"Browse…"` native picker button plus optional `"Save"`, `"Open Folder"`, and `"Reset"` buttons.
pub fn settings_path_row<'a, M: Clone + 'a>(
    spec: SettingsPathRowSpec<'a, M>,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let trimmed_draft = spec.draft_value.trim().to_string();
    let is_dirty = trimmed_draft != spec.active_value;
    let can_save = (!trimmed_draft.is_empty() && is_dirty) || spec.always_enable_save;

    let header_label = if is_dirty {
        format!("{} •", spec.label)
    } else {
        spec.label.clone()
    };
    let header_color = if is_dirty { p.accent } else { p.text_primary };

    let mut col = column![text(header_label).size(13).color(header_color).boxed()]
        .spacing(5)
        .width(Length::Fill);

    if let Some(desc) = spec.description
        && !desc.is_empty()
    {
        col = col.push(text(desc).size(11).color(p.text_muted).boxed());
    }

    let mut input = text_input(spec.placeholder, spec.draft_value)
        .size(12)
        .padding([6, 10])
        .width(Length::Fill)
        .style(move |_theme, status| text_input_style(&p, status))
        .on_input(spec.on_input);

    let mut actions = row![].spacing(6).align_y(Alignment::Center);

    if let Some(save_msg) = spec.on_save {
        if can_save {
            input = input.on_submit(save_msg.clone());
            actions = actions.push(toolbar_toggle_button("Save", is_dirty, &p, save_msg));
        } else {
            let disabled_save = button(text("Save").size(12).wrapping(Wrapping::None))
                .padding([4, 8])
                .style(move |_theme, _status| toolbar_disabled_button_style(&p))
                .boxed();
            actions = actions.push(disabled_save);
        }
    }

    actions = actions.push(toolbar_button("Browse…", &p, spec.on_browse));

    if let Some(open_msg) = spec.on_open_folder {
        actions = actions.push(toolbar_button("Open Folder", &p, open_msg));
    }

    if let Some(reset_msg) = spec.on_reset {
        actions = actions.push(toolbar_button("Reset", &p, reset_msg));
    }

    col = col.push(input.boxed());
    col = col.push(actions.wrap().boxed());

    if is_dirty || spec.show_active_caption {
        col = col.push(
            text(format!("Active: {}", spec.active_value))
                .size(11)
                .color(p.text_muted)
                .boxed(),
        );
    }

    col.boxed()
}

/// Renders a boolean checkbox setting row using [`settings_row`] and [`checkbox_style`].
pub fn settings_toggle_row<'a, M: Clone + 'a>(
    label: impl Into<String>,
    description: Option<&str>,
    is_checked: bool,
    on_toggle: impl Fn(bool) -> M + 'a,
    detail_width: f32,
    palette: &AppPalette,
) -> Element<'a, M> {
    settings_toggle_row_with_id(
        None,
        label,
        description,
        is_checked,
        Some(on_toggle),
        detail_width,
        palette,
    )
}

fn settings_toggle_row_with_id<'a, M: Clone + 'a>(
    widget_id: Option<String>,
    label: impl Into<String>,
    description: Option<&str>,
    is_checked: bool,
    on_toggle: Option<impl Fn(bool) -> M + 'a>,
    detail_width: f32,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let state_label = if is_checked { "Enabled" } else { "Disabled" };
    let mut cb = checkbox(is_checked)
        .label(state_label)
        .size(15)
        .text_size(12)
        .style(move |_theme, status| checkbox_style(&p, status));
    if let Some(handler) = on_toggle {
        cb = cb.on_toggle(handler);
    }
    let control: Element<'a, M> = if let Some(id) = widget_id {
        container(cb)
            .id(iced::widget::Id::from(id))
            .width(Length::Fixed(88.0))
            .boxed()
    } else {
        container(cb).width(Length::Fixed(88.0)).boxed()
    };
    settings_row(label, description, control, detail_width, palette)
}

/// Renders a compact `− [value] +` stepper control with optional reset chip.
pub fn settings_stepper<'a, M: Clone + 'a>(
    value_label: impl Into<String>,
    on_dec: Option<M>,
    on_inc: Option<M>,
    on_reset: Option<M>,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;

    let dec_btn: Element<'a, M> = if let Some(msg) = on_dec {
        toolbar_button("−", &p, msg)
    } else {
        button(text("−").size(12).wrapping(Wrapping::None))
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
            .boxed()
    };

    let inc_btn: Element<'a, M> = if let Some(msg) = on_inc {
        toolbar_button("+", &p, msg)
    } else {
        button(text("+").size(12).wrapping(Wrapping::None))
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
            .boxed()
    };

    let mut r = row![dec_btn, toolbar_pill(value_label, &p), inc_btn]
        .spacing(6)
        .align_y(Alignment::Center);

    r = r.push(Space::new().width(Length::Fixed(2.0)).boxed());
    if let Some(rst) = on_reset {
        r = r.push(settings_reset_chip("Reset", &p, rst));
    } else {
        r = r.push(settings_disabled_reset_chip("Reset", &p));
    }

    r.wrap().boxed()
}

/// Renders a wrapping row of mutually exclusive segmented toggle buttons `(label, is_selected, on_press)`.
pub fn settings_segmented_buttons<'a, M: Clone + 'a>(
    choices: Vec<(String, bool, M)>,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let mut r = row![].spacing(6).align_y(Alignment::Center);
    for (label, is_selected, msg) in choices {
        r = r.push(toolbar_toggle_button(label, is_selected, &p, msg));
    }
    r.wrap().boxed()
}

/// Renders a destructive/danger action button styled with `palette.danger` / `palette.danger_hover`.
pub fn settings_danger_button<'a, M: Clone + 'a>(
    label: impl Into<String>,
    palette: &AppPalette,
    on_press: M,
) -> Element<'a, M> {
    settings_danger_button_scaled(label, palette, scry_core::DEFAULT_UI_FONT_SIZE_PT, on_press)
}

/// Renders a destructive/danger action button scaled to `ui_font_size`.
pub fn settings_danger_button_scaled<'a, M: Clone + 'a>(
    label: impl Into<String>,
    palette: &AppPalette,
    ui_font_size: u16,
    on_press: M,
) -> Element<'a, M> {
    let p = *palette;
    let sz = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    button(text(label.into()).size(sz).wrapping(Wrapping::None))
        .padding([4, 10])
        .style(move |_theme, status| {
            let bg = if matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            ) {
                p.danger_hover
            } else {
                p.danger
            };
            iced::widget::button::Style {
                background: Some(bg.into()),
                border: Border {
                    color: bg,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                text_color: crate::theme::contrast_text_on_color(&p, bg),
                ..Default::default()
            }
        })
        .on_press(on_press)
        .boxed()
}

/// Renders a subtle reset chip button styled with `palette.bg_input` / `palette.text_muted`.
pub fn settings_reset_chip<'a, M: Clone + 'a>(
    label: impl Into<String>,
    palette: &AppPalette,
    on_press: M,
) -> Element<'a, M> {
    let p = *palette;
    button(text(label.into()).size(11).wrapping(Wrapping::None))
        .padding([4, 8])
        .style(move |_theme, status| {
            let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
            iced::widget::button::Style {
                background: Some(
                    if is_hovered {
                        p.bg_card_hover
                    } else {
                        p.bg_input
                    }
                    .into(),
                ),
                text_color: if is_hovered {
                    p.text_primary
                } else {
                    p.text_muted
                },
                border: Border {
                    color: if is_hovered {
                        p.border_color
                    } else {
                        p.border_subtle
                    },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .on_press(on_press)
        .boxed()
}

/// Renders a disabled reset chip matching the exact `11px` font size and `[4, 8]` padding of [`settings_reset_chip`].
pub fn settings_disabled_reset_chip<'a, M: Clone + 'a>(
    label: impl Into<String>,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    button(text(label.into()).size(11).wrapping(Wrapping::None))
        .padding([4, 8])
        .style(move |_theme, _status| toolbar_disabled_button_style(&p))
        .boxed()
}

/// Internal UI event produced when rendering a [`scry_runtime::SettingsSectionSpec<M>`] in Iced.
#[derive(Clone)]
pub enum DeclarativeSettingsEvent<M> {
    Plugin(M),
    TextAreaAction {
        id: String,
        action: iced::widget::text_editor::Action,
        on_change: std::sync::Arc<dyn Fn(String) -> M + Send + Sync>,
    },
    BrowseDialog(scry_runtime::FileDialogRequest<M>),
}

impl<M: std::fmt::Debug> std::fmt::Debug for DeclarativeSettingsEvent<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Plugin(m) => f.debug_tuple("Plugin").field(m).finish(),
            Self::TextAreaAction { id, action, .. } => f
                .debug_struct("TextAreaAction")
                .field("id", id)
                .field("action", action)
                .finish(),
            Self::BrowseDialog(req) => f.debug_tuple("BrowseDialog").field(req).finish(),
        }
    }
}

fn render_settings_button_spec<'a, M: Clone + 'static, E: Clone + 'static>(
    btn: scry_runtime::SettingsButtonSpec<M>,
    wrap_plugin: fn(M) -> E,
    p: &AppPalette,
) -> Element<'a, E> {
    use scry_runtime::SettingsButtonKind;
    let palette = *p;
    let btn_id = btn.id;
    let icon = btn.icon;
    let tip = btn.tooltip;
    let icon_or_label = |icon_id: scry_core::IconId,
                         icon_sz: f32,
                         text_sz: f32,
                         fg: iced::Color,
                         label: String|
     -> Element<'a, E> {
        if label.is_empty() {
            crate::icons::icon(icon_id, icon_sz, fg)
        } else {
            crate::icons::icon_label(icon_id, icon_sz, fg, label, text_sz, fg)
        }
    };
    let el: Element<'a, E> = match (btn.kind, btn.on_press) {
        (SettingsButtonKind::Chip, None) => {
            if let Some(icon_id) = icon {
                button(icon_or_label(icon_id, 10.5, 11.0, palette.text_muted, btn.label))
                    .padding([3, 7])
                    .style(move |_theme, _status| toolbar_disabled_button_style(&palette))
                    .boxed()
            } else {
                settings_disabled_reset_chip(btn.label, p)
            }
        }
        (_, None) => {
            let content: Element<'a, E> = if let Some(icon_id) = icon {
                icon_or_label(icon_id, 11.5, 12.0, palette.text_muted, btn.label)
            } else {
                text(btn.label).size(12).wrapping(Wrapping::None).boxed()
            };
            button(content)
                .padding([4, 8])
                .style(move |_theme, _status| toolbar_disabled_button_style(&palette))
                .boxed()
        }
        (SettingsButtonKind::Danger, Some(msg)) => {
            if let Some(icon_id) = icon {
                let fg = crate::theme::contrast_text_on_color(&palette, palette.danger);
                button(icon_or_label(icon_id, 11.5, 12.0, fg, btn.label))
                    .padding([4, 10])
                    .style(move |_theme, status| {
                        let hovered = matches!(
                            status,
                            iced::widget::button::Status::Hovered
                                | iced::widget::button::Status::Pressed
                        );
                        let bg = if hovered {
                            palette.danger_hover
                        } else {
                            palette.danger
                        };
                        iced::widget::button::Style {
                            background: Some(bg.into()),
                            text_color: crate::theme::contrast_text_on_color(&palette, bg),
                            border: Border {
                                color: bg,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        }
                    })
                    .on_press(wrap_plugin(msg))
                    .boxed()
            } else {
                settings_danger_button(btn.label, p, wrap_plugin(msg))
            }
        }
        (SettingsButtonKind::Chip, Some(msg)) => {
            if let Some(icon_id) = icon {
                button(icon_or_label(
                    icon_id,
                    10.5,
                    11.0,
                    palette.text_secondary,
                    btn.label,
                ))
                .padding([3, 7])
                .style(move |_theme, status| toolbar_button_style(&palette, status))
                .on_press(wrap_plugin(msg))
                .boxed()
            } else {
                settings_reset_chip(btn.label, p, wrap_plugin(msg))
            }
        }
        (SettingsButtonKind::Primary, Some(msg)) => {
            if let Some(icon_id) = icon {
                crate::icons::toolbar_icon_toggle_button(
                    icon_id,
                    11.5,
                    btn.label,
                    12.0,
                    btn.is_active,
                    p,
                    wrap_plugin(msg),
                )
            } else {
                toolbar_toggle_button(btn.label, btn.is_active, p, wrap_plugin(msg))
            }
        }
        (SettingsButtonKind::Secondary, Some(msg)) => {
            if let Some(icon_id) = icon {
                if btn.is_active {
                    crate::icons::toolbar_icon_toggle_button(
                        icon_id,
                        11.5,
                        btn.label,
                        12.0,
                        true,
                        p,
                        wrap_plugin(msg),
                    )
                } else {
                    crate::icons::toolbar_icon_label_button(
                        icon_id,
                        11.5,
                        btn.label,
                        12.0,
                        p,
                        None,
                        wrap_plugin(msg),
                    )
                }
            } else if btn.is_active {
                toolbar_toggle_button(btn.label, true, p, wrap_plugin(msg))
            } else {
                toolbar_button(btn.label, p, wrap_plugin(msg))
            }
        }
    };
    let el = if let Some(ref tip_str) = tip {
        wrap_with_tooltip(el, tip_str, p)
    } else {
        el
    };
    if let Some(id) = btn_id {
        container(el).id(iced::widget::Id::from(id)).boxed()
    } else {
        el
    }
}

fn wrap_with_tooltip<'a, M: 'a>(
    content: Element<'a, M>,
    tip_text: &str,
    p: &AppPalette,
) -> Element<'a, M> {
    if tip_text.is_empty() {
        return content;
    }
    let palette = *p;
    let tip_box = container(
        text(tip_text.to_string())
            .size(11)
            .color(palette.text_primary),
    )
    .padding([4, 8])
    .style(move |_theme| container::Style {
        background: Some(palette.bg_card.into()),
        border: Border {
            color: palette.border_color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    });
    tooltip(content, tip_box).position(tooltip::Position::Top)
        .gap(4.0)
        .boxed()
}

fn render_settings_badge_spec<'a, M: 'a>(
    badge: &scry_runtime::SettingsBadgeSpec,
    p: &AppPalette,
) -> Element<'a, M> {
    use scry_runtime::SettingsTone;
    let palette = *p;
    let pill: Element<'a, M> = if badge.tone == SettingsTone::Muted && badge.icon.is_none() {
        toolbar_pill(badge.label.clone(), p)
    } else {
        let color = match badge.tone {
            SettingsTone::Success => palette.accent_green,
            SettingsTone::Warning => palette.accent_orange,
            SettingsTone::Danger => palette.danger,
            SettingsTone::Info => palette.accent,
            SettingsTone::Muted => palette.text_muted,
        };
        let border_color = if badge.tone == SettingsTone::Muted {
            palette.border_subtle
        } else {
            color
        };
        let content: Element<'a, M> = if let Some(icon_id) = badge.icon {
            crate::icons::icon_label(icon_id, 10.5, color, badge.label.clone(), 11.0, color)
        } else {
            text(badge.label.clone())
                .size(11)
                .wrapping(Wrapping::None)
                .color(color)
                .boxed()
        };
        container(content)
            .padding([3, 8])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(palette.bg_input.into()),
                border: Border {
                    color: border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    };
    if let Some(ref tip) = badge.tooltip {
        wrap_with_tooltip(pill, tip, p)
    } else {
        pill
    }
}

fn render_compact_collision_pill<'a, M: 'a>(
    badge: &scry_runtime::SettingsBadgeSpec,
    p: &AppPalette,
) -> Element<'a, M> {
    let palette = *p;
    let color = palette.accent_orange;
    let content: Element<'a, M> = if let Some(icon_id) = badge.icon {
        crate::icons::icon_label(icon_id, 10.0, color, badge.label.clone(), 11.0, color)
    } else {
        text(badge.label.clone())
            .size(11)
            .wrapping(Wrapping::None)
            .color(color)
            .boxed()
    };
    let pill = container(content)
        .height(Length::Fixed(22.0))
        .padding([0, 6])
        .align_y(Alignment::Center)
        .style(move |_theme| container::Style {
            background: Some(palette.bg_input.into()),
            border: Border {
                color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .boxed();
    let tip = badge.tooltip.as_deref().unwrap_or(&badge.label);
    wrap_with_tooltip(pill, tip, p)
}

fn render_fixed_keybind_slot_button<'a, E: Clone + 'a>(
    label: &'static str,
    width: f32,
    is_primary_active: bool,
    on_press: Option<E>,
    p: &AppPalette,
) -> Element<'a, E> {
    let palette = *p;
    let centered_label = container(text(label).size(12).wrapping(Wrapping::None))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);

    let btn = button(centered_label)
        .width(Length::Fixed(width))
        .height(Length::Fixed(KEYBIND_CONTROL_HEIGHT))
        .padding(0);

    if let Some(msg) = on_press {
        btn.style(move |_theme, status| {
            if is_primary_active {
                toolbar_toggle_button_style(&palette, true, status)
            } else {
                toolbar_button_style(&palette, status)
            }
        })
        .on_press(msg)
        .boxed()
    } else {
        btn.style(move |_theme, _status| toolbar_disabled_button_style(&palette))
            .boxed()
    }
}

struct RowHasFocusedInput {
    is_focused: bool,
}

impl iced::advanced::widget::Operation for RowHasFocusedInput {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        if !self.is_focused {
            operate(self);
        }
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        _bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        if state.is_focused() {
            self.is_focused = true;
        }
    }
}

struct RowUnfocusAll;

impl iced::advanced::widget::Operation for RowUnfocusAll {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        _bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        if state.is_focused() {
            state.unfocus();
        }
    }
}

/// Transparent layout wrapper around a [`scry_runtime::SettingsControlSpec::KeybindCaptureRow`]
/// that detects Track 2 `TextInput` blur (`on_blur`) and `Escape` cancellation (`on_escape`)
/// without altering child widget tree indices or layout coordinates.
struct KeybindRowFocusGuard<'a, Message> {
    content: Element<'a, Message>,
    has_dirty_draft: bool,
    on_blur: Option<Message>,
    on_escape: Option<Message>,
}

impl<Message> iced::advanced::widget::Meta for KeybindRowFocusGuard<'_, Message> {}

impl<Message: Clone> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for KeybindRowFocusGuard<'_, Message>
{
    fn size(&self) -> iced::Size<Length> {
        self.content.size()
    }

    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        self.content.tag()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        self.content.state()
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        self.content.diff(tree);
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        self.content.layout(tree, renderer, limits);
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .operate(tree, layout, viewport, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        let mut before = RowHasFocusedInput { is_focused: false };
        self.content
            .operate(tree, layout, viewport, renderer, &mut before);
        let was_focused = before.is_focused;

        if was_focused
            && let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key, modifiers, ..
            }) = event
            && !modifiers.control()
            && !modifiers.alt()
            && !modifiers.shift()
            && !modifiers.command()
            && matches!(
                key.as_ref(),
                iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)
            )
        {
            let mut unfocus = RowUnfocusAll;
            self.content
                .operate(tree, layout, viewport, renderer, &mut unfocus);
            if let Some(ref esc_msg) = self.on_escape {
                shell.publish(esc_msg.clone());
            }
            shell.capture_event();
            return;
        }

        self.content
            .update(tree, event, layout, cursor, renderer, shell, viewport);

        let mut after = RowHasFocusedInput { is_focused: false };
        self.content
            .operate(tree, layout, viewport, renderer, &mut after);
        let is_now_focused = after.is_focused;

        let bounds = layout.bounds();
        let slot_b_rect = iced::Rectangle {
            x: (bounds.x + bounds.width - KEYBIND_TRACK3_RESET_WIDTH).max(bounds.x),
            y: bounds.y,
            width: KEYBIND_TRACK3_RESET_WIDTH.min(bounds.width),
            height: bounds.height,
        };

        if was_focused && !is_now_focused {
            let pressed_slot_b = matches!(
                event,
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
            ) && cursor.is_over(slot_b_rect);
            if !pressed_slot_b
                && let Some(ref blur_msg) = self.on_blur
            {
                shell.publish(blur_msg.clone());
            }
        } else if matches!(
            event,
            iced::Event::Window(iced::window::Event::Unfocused)
        ) && (was_focused || self.has_dirty_draft)
        {
            let mut unfocus = RowUnfocusAll;
            self.content
                .operate(tree, layout, viewport, renderer, &mut unfocus);
            if let Some(ref blur_msg) = self.on_blur {
                shell.publish(blur_msg.clone());
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.content
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        self.content
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
        window: iced::Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .overlay(tree, layout, renderer, viewport, translation, window)
    }
}

type TextAreaActionWrap<M, E> = fn(
    String,
    iced::widget::text_editor::Action,
    std::sync::Arc<dyn Fn(String) -> M + Send + Sync>,
) -> E;

type TextAreaEditors<'a, M, E> = (
    &'a std::collections::HashMap<String, (String, iced::widget::text_editor::Content)>,
    &'a iced::widget::text_editor::Content,
    TextAreaActionWrap<M, E>,
);

/// Renders a stateless declarative [`scry_runtime::SettingsSectionSpec<M>`] (without `TextArea`
/// editor buffers, such as global shell settings sections) directly into `Element<'a, M>`.
pub fn render_stateless_settings_section_spec<'a, M: Clone + 'static>(
    spec: scry_runtime::SettingsSectionSpec<M>,
    viewport_size: iced::Size,
    palette: &AppPalette,
) -> Element<'a, M> {
    render_settings_section_spec_inner(
        spec,
        std::convert::identity,
        None,
        None,
        viewport_size,
        palette,
    )
}

/// Minimum width for stepper value pills (`"Unlimited"`, `"1200 ms"`, `"100 MiB"`, `"16 levels"`).
const SETTINGS_STEPPER_VALUE_MIN_WIDTH: f32 = 88.0;
/// Fixed slot width reserved for standard `"Reset"` chips so toggling default ↔ custom never shifts controls.
const SETTINGS_RESET_SLOT_WIDTH: f32 = 56.0;

fn render_settings_reset_slot<'a, M: Clone + 'static, E: Clone + 'static>(
    reset: Option<scry_runtime::SettingsButtonSpec<M>>,
    reserve_when_none: bool,
    wrap_plugin: fn(M) -> E,
    p: &AppPalette,
) -> Option<Element<'a, E>> {
    match reset {
        Some(rst) => {
            let is_standard_reset = rst.label == "Reset";
            let btn = render_settings_button_spec(rst, wrap_plugin, p);
            if is_standard_reset {
                Some(
                    container(btn)
                        .width(Length::Fixed(SETTINGS_RESET_SLOT_WIDTH))
                        .align_x(iced::alignment::Horizontal::Center)
                        .boxed(),
                )
            } else {
                Some(btn)
            }
        }
        None if reserve_when_none => {
            Some(Space::new().width(Length::Fixed(SETTINGS_RESET_SLOT_WIDTH)).boxed())
        }
        None => None,
    }
}

/// Renders a declarative [`scry_runtime::SettingsSectionSpec<M>`] using shared `settings_form`
/// styling, synchronized [`iced::widget::text_editor::Content`] buffers for `TextArea` controls,
/// and responsive row stacking below [`SETTINGS_ROW_STACK_BREAKPOINT`].
pub fn render_settings_section_spec<'a, M: Clone + 'static>(
    spec: scry_runtime::SettingsSectionSpec<M>,
    text_areas: &'a std::collections::HashMap<String, (String, iced::widget::text_editor::Content)>,
    fallback_editor: &'a iced::widget::text_editor::Content,
    viewport_size: iced::Size,
    palette: &AppPalette,
) -> Element<'a, DeclarativeSettingsEvent<M>> {
    render_settings_section_spec_inner(
        spec,
        DeclarativeSettingsEvent::Plugin,
        Some((
            text_areas,
            fallback_editor,
            |id, action, on_change| DeclarativeSettingsEvent::TextAreaAction {
                id,
                action,
                on_change,
            },
        )),
        Some(DeclarativeSettingsEvent::BrowseDialog),
        viewport_size,
        palette,
    )
}

fn render_settings_section_spec_inner<'a, M: Clone + 'static, E: Clone + 'static>(
    spec: scry_runtime::SettingsSectionSpec<M>,
    wrap_plugin: fn(M) -> E,
    editors: Option<TextAreaEditors<'a, M, E>>,
    wrap_dialog: Option<fn(scry_runtime::FileDialogRequest<M>) -> E>,
    viewport_size: iced::Size,
    palette: &AppPalette,
) -> Element<'a, E> {
    use crate::theme::text_editor_style;
    use scry_runtime::{SettingsBadgeSpec, SettingsControlSpec, SettingsTone};

    let p = *palette;
    let detail_width = viewport_size.width;
    let mut cards_col: iced::widget::Column<Element<'a, E>> =
        column![].spacing(12).width(Length::Fill);

    for card in spec.cards {
        let mut body_col: iced::widget::Column<Element<'a, E>> =
            column![].spacing(0).width(Length::Fill);
        let mut prev_is_kb_or_hdr = false;

        for (c_idx, ctrl) in card.controls.into_iter().enumerate() {
            let cur_is_kb = matches!(ctrl, SettingsControlSpec::KeybindCaptureRow { .. });
            let cur_is_kb_or_hdr = cur_is_kb
                || matches!(ctrl, SettingsControlSpec::SectionHeader { .. });
            if c_idx > 0 {
                let gap = if prev_is_kb_or_hdr && cur_is_kb {
                    3.0
                } else {
                    12.0
                };
                body_col = body_col.push(Space::new().height(Length::Fixed(gap)).boxed());
            }
            prev_is_kb_or_hdr = cur_is_kb_or_hdr;
            let elem: Element<'a, E> = match ctrl {
                SettingsControlSpec::Toggle {
                    id,
                    label,
                    description,
                    value,
                    enabled,
                    on_toggle,
                } => settings_toggle_row_with_id(
                    id,
                    label,
                    description.as_deref(),
                    value,
                    enabled.then_some(move |v| wrap_plugin(on_toggle(v))),
                    detail_width,
                    &p,
                ),
                SettingsControlSpec::Stepper {
                    label,
                    description,
                    value_display,
                    inline_input,
                    decrement_label,
                    on_decrement,
                    increment_label,
                    on_increment,
                    extra_chips,
                    reset,
                } => {
                    let dec_el: Element<'a, E> = if let Some(msg) = on_decrement {
                        toolbar_button(decrement_label, &p, wrap_plugin(msg))
                    } else {
                        button(text(decrement_label).size(12).wrapping(Wrapping::None))
                            .padding([4, 8])
                            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
                            .boxed()
                    };
                    let inc_el: Element<'a, E> = if let Some(msg) = on_increment {
                        toolbar_button(increment_label, &p, wrap_plugin(msg))
                    } else {
                        button(text(increment_label).size(12).wrapping(Wrapping::None))
                            .padding([4, 8])
                            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
                            .boxed()
                    };

                    let val_w = ((value_display.chars().count() as f32) * 7.2 + 22.0)
                        .max(SETTINGS_STEPPER_VALUE_MIN_WIDTH);
                    let val_pill = container(toolbar_pill(value_display, &p))
                        .width(Length::Fixed(val_w))
                        .align_x(iced::alignment::Horizontal::Center)
                        .boxed();
                    let mut r = row![val_pill]
                        .spacing(6)
                        .align_y(Alignment::Center);
                    if let Some(inp) = inline_input {
                        let on_in = inp.on_input;
                        let mut ti = text_input(inp.placeholder, inp.value)
                            .padding([4, 6])
                            .size(11)
                            .width(Length::Fixed(inp.width_px.max(40.0)))
                            .style(move |_theme, status| text_input_style(&p, status))
                            .on_input(move |s| wrap_plugin(on_in(s)));
                        if let Some(sub) = inp.on_submit {
                            ti = ti.on_submit(wrap_plugin(sub));
                        }
                        r = r.push(ti.boxed());
                    }
                    r = r.push(dec_el).push(inc_el);
                    for chip in extra_chips {
                        r = r.push(render_settings_button_spec(chip, wrap_plugin, &p));
                    }
                    if let Some(rst_el) = render_settings_reset_slot(
                        reset,
                        detail_width >= SETTINGS_ROW_STACK_BREAKPOINT,
                        wrap_plugin,
                        &p,
                    ) {
                        r = r.push(rst_el);
                    }
                    settings_row(label, description.as_deref(), r.wrap().boxed(), detail_width, &p)
                }
                SettingsControlSpec::TextInput {
                    label,
                    description,
                    value,
                    placeholder,
                    is_password,
                    input_width,
                    on_input,
                    on_submit,
                    trailing_button,
                    reset,
                } => {
                    let stack = detail_width < SETTINGS_ROW_STACK_BREAKPOINT;
                    let extra_btn_count = usize::from(trailing_button.is_some()) + 1;
                    let w = if stack {
                        Length::Fill
                    } else {
                        let eff_row_w = (detail_width - 72.0).max(360.0);
                        let max_ctrl_w = (eff_row_w * 0.52).max(180.0);
                        let btn_allowance = (extra_btn_count as f32) * 62.0;
                        let max_ti_w = (max_ctrl_w - btn_allowance).max(110.0);
                        Length::Fixed(input_width.unwrap_or(240.0).min(max_ti_w))
                    };
                    let mut ti = text_input(placeholder, value)
                        .size(12)
                        .padding([6, 10])
                        .width(w)
                        .secure(is_password)
                        .style(move |_theme, status| text_input_style(&p, status))
                        .on_input(move |s| wrap_plugin(on_input(s)));
                    if let Some(sub) = on_submit {
                        ti = ti.on_submit(wrap_plugin(sub));
                    }
                    let mut r = row![ti.boxed()].spacing(6).align_y(Alignment::Center);
                    if stack {
                        r = r.width(Length::Fill);
                    }
                    if let Some(tb) = trailing_button {
                        r = r.push(render_settings_button_spec(tb, wrap_plugin, &p));
                    }
                    if let Some(rst_el) = render_settings_reset_slot(
                        reset,
                        detail_width >= SETTINGS_ROW_STACK_BREAKPOINT,
                        wrap_plugin,
                        &p,
                    ) {
                        r = r.push(rst_el);
                    }
                    let control: Element<'a, E> = r.boxed();
                    settings_row(label, description.as_deref(), control, detail_width, &p)
                }
                SettingsControlSpec::InputRow {
                    fields,
                    trailing_buttons,
                } => {
                    let stack = detail_width < SETTINGS_ROW_STACK_BREAKPOINT;
                    let mut field_elems: Vec<(u16, Option<f32>, Element<'a, E>)> =
                        Vec::with_capacity(fields.len());
                    for fld in fields {
                        let on_in = fld.on_input;
                        let mut ti = text_input(fld.placeholder, fld.value)
                            .size(12)
                            .padding([6, 10])
                            .width(Length::Fill)
                            .secure(fld.is_password)
                            .style(move |_theme, status| text_input_style(&p, status))
                            .on_input(move |s| wrap_plugin(on_in(s)));
                        if let Some(sub) = fld.on_submit {
                            ti = ti.on_submit(wrap_plugin(sub));
                        }
                        let wrapped: Element<'a, E> = if let Some(lbl) = fld.label {
                            column![text(lbl).size(11).color(p.text_secondary), ti,]
                                .spacing(4)
                                .width(Length::Fill)
                                .boxed()
                        } else {
                            ti.boxed()
                        };
                        field_elems.push((fld.portion.max(1), fld.fixed_width, wrapped));
                    }

                    if stack {
                        let mut col = column![].spacing(8).width(Length::Fill);
                        for (_, _, el) in field_elems {
                            col = col.push(el);
                        }
                        if !trailing_buttons.is_empty() {
                            let mut brow = row![].spacing(6).align_y(Alignment::Center);
                            for b in trailing_buttons {
                                brow = brow.push(render_settings_button_spec(b, wrap_plugin, &p));
                            }
                            col = col.push(brow.wrap().boxed());
                        }
                        col.boxed()
                    } else {
                        let mut r: iced::widget::Row<Element<'a, E>> =
                            row![].spacing(8).align_y(Alignment::End).width(Length::Fill);
                        for (portion, fixed_w, el) in field_elems {
                            let w = fixed_w
                                .map(Length::Fixed)
                                .unwrap_or(Length::FillPortion(portion));
                            r = r.push(container(el).width(w).boxed());
                        }
                        for b in trailing_buttons {
                            r = r.push(render_settings_button_spec(b, wrap_plugin, &p));
                        }
                        r.boxed()
                    }
                }
                SettingsControlSpec::SegmentedChoices {
                    label,
                    description,
                    options,
                    trailing_badges,
                    reset,
                } => {
                    let item_count = options.len() + trailing_badges.len();
                    let total_label_chars: usize = options
                        .iter()
                        .map(|o| o.display_label().chars().count())
                        .sum::<usize>()
                        + trailing_badges
                            .iter()
                            .map(|b| b.label.chars().count())
                            .sum::<usize>();
                    let force_stack = scry_runtime::should_stack_choice_or_button_row(
                        item_count,
                        total_label_chars,
                        detail_width,
                    );
                    let mut r: iced::widget::Row<Element<'a, E>> =
                        row![].spacing(6).align_y(Alignment::Center);
                    for opt in options {
                        let disp = opt.display_label();
                        let btn = toolbar_toggle_button(
                            disp,
                            opt.is_active,
                            &p,
                            wrap_plugin(opt.on_select),
                        );
                        if !opt.id.is_empty() {
                            r = r.push(container(btn).id(iced::widget::Id::from(opt.id)).boxed());
                        } else {
                            r = r.push(btn);
                        }
                    }
                    if let Some(rst_el) = render_settings_reset_slot(
                        reset,
                        detail_width >= SETTINGS_ROW_STACK_BREAKPOINT,
                        wrap_plugin,
                        &p,
                    ) {
                        r = r.push(rst_el);
                    }
                    for b in &trailing_badges {
                        r = r.push(render_settings_badge_spec(b, &p));
                    }
                    let ctrl_el = r.wrap().vertical_spacing(6).boxed();
                    if let Some(lbl) = label {
                        settings_row_inner(
                            lbl,
                            description.as_deref(),
                            ctrl_el,
                            detail_width,
                            force_stack,
                            &p,
                        )
                    } else {
                        ctrl_el
                    }
                }
                SettingsControlSpec::Dropdown {
                    id: _id,
                    label,
                    description,
                    options,
                    selected,
                    placeholder,
                    on_select,
                } => {
                    let picker = pick_list(selected, options, |s| s.clone())
                        .on_select(move |val| wrap_plugin(on_select(val)))
                        .placeholder(placeholder)
                        .text_size(12.0)
                        .width(Length::Fixed(240.0))
                        .style(move |_theme, _status| iced::widget::pick_list::Style {
                            text_color: p.text_primary,
                            placeholder_color: p.text_muted,
                            handle_color: p.accent,
                            background: p.bg_input.into(),
                            border: Border {
                                color: p.border_color,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                        });
                    settings_row_inner(
                        label,
                        description.as_deref(),
                        picker.boxed(),
                        detail_width,
                        false,
                        &p,
                    )
                }
                SettingsControlSpec::ImagePreviewRow {
                    label,
                    description,
                    images,
                } => {
                    let mut preview_row: iced::widget::Row<Element<'a, E>> =
                        row![].spacing(6).align_y(Alignment::Center);
                    for (path, tip_label) in images {
                        if path.is_file() {
                            let img_el: Element<'a, E> = iced::widget::image(
                                iced::widget::image::Handle::from_path(path),
                            )
                            .width(Length::Fixed(16.0))
                            .height(Length::Fixed(11.0))
                            .boxed();
                            let tip_el = container(
                                text(tip_label).size(11).color(p.text_primary),
                            )
                            .padding([3, 6])
                            .style(move |_t| container::Style {
                                background: Some(p.bg_card.into()),
                                border: Border {
                                    color: p.accent,
                                    width: 1.0,
                                    radius: 4.0.into(),
                                },
                                ..Default::default()
                            });
                            preview_row = preview_row.push(
                                tooltip(img_el, tip_el)
                                    .position(tooltip::Position::Top)
                                    .gap(4.0)
                                    .boxed(),
                            );
                        }
                    }
                    settings_row_inner(
                        label,
                        description.as_deref(),
                        preview_row.wrap().vertical_spacing(4).boxed(),
                        detail_width,
                        false,
                        &p,
                    )
                }
                SettingsControlSpec::PathRow(data) => {
                    let browse_ev = match (data.browse_dialog, wrap_dialog) {
                        (Some(dlg), Some(wd)) => Some(wd(dlg)),
                        _ => data.on_browse.map(wrap_plugin),
                    };
                    if let Some(on_browse) = browse_ev {
                        let on_in = data.on_input;
                        let mut row_spec = SettingsPathRowSpec::new(
                            data.label,
                            data.placeholder,
                            data.draft_value,
                            data.active_value,
                            move |s| wrap_plugin(on_in(s)),
                            on_browse,
                        )
                        .show_active_caption(data.show_active_caption)
                        .always_enable_save(data.always_enable_save)
                        .on_reset(data.on_reset.map(wrap_plugin));
                        if let Some(desc) = data.description {
                            row_spec = row_spec.description(desc);
                        }
                        if let Some(sv) = data.on_save {
                            row_spec = row_spec.on_save(wrap_plugin(sv));
                        }
                        if let Some(op) = data.on_open_folder {
                            row_spec = row_spec.on_open_folder(wrap_plugin(op));
                        }
                        settings_path_row(row_spec, &p)
                    } else {
                        Space::new().boxed()
                    }
                }
                SettingsControlSpec::TextArea {
                    id,
                    label,
                    description,
                    summary_badge,
                    value,
                    placeholder,
                    min_height,
                    on_change,
                    header_reset,
                    footer_caption,
                } => {
                    let mut col = column![].spacing(6).width(Length::Fill);
                    if label.is_some() || summary_badge.is_some() || header_reset.is_some() {
                        let mut hdr: iced::widget::Row<Element<'a, E>> =
                            row![].spacing(8).align_y(Alignment::Center);
                        if let Some(lbl) = label {
                            hdr = hdr.push(
                                text(lbl)
                                    .size(13)
                                    .color(p.text_primary)
                                    .width(Length::Fill)
                                    .boxed(),
                            );
                        } else {
                            hdr = hdr.push(Space::new().width(Length::Fill).boxed());
                        }
                        if let Some(badge_txt) = summary_badge {
                            hdr = hdr.push(toolbar_pill(badge_txt, &p));
                        }
                        if let Some(rst) = header_reset {
                            hdr = hdr.push(render_settings_button_spec(rst, wrap_plugin, &p));
                        }
                        col = col.push(hdr.wrap().boxed());
                    }
                    if let Some(desc) = description
                        && !desc.is_empty()
                    {
                        col = col.push(text(desc).size(11).color(p.text_muted).boxed());
                    }
                    if let Some((text_areas, fallback_editor, wrap_ta)) = editors {
                        let content_ref = text_areas
                            .get(&id)
                            .map(|(_, c)| c)
                            .unwrap_or(fallback_editor);
                        let eff_h = min_height.max(80.0);
                        let id_owned = id;
                        let on_ch = on_change;
                        let mut ed = iced::widget::text_editor(content_ref)
                            .height(Length::Fixed(eff_h))
                            .padding(10)
                            .style(move |_theme, status| text_editor_style(&p, status))
                            .on_action(move |action| {
                                wrap_ta(id_owned.clone(), action, std::sync::Arc::clone(&on_ch))
                            });
                        if !placeholder.is_empty() {
                            ed = ed.placeholder(placeholder);
                        }
                        col = col.push(ed.boxed());
                    } else {
                        let ti = text_input(placeholder, value)
                            .size(12)
                            .padding([6, 10])
                            .width(Length::Fill)
                            .style(move |_theme, status| text_input_style(&p, status))
                            .on_input(move |s| wrap_plugin(on_change(s)));
                        col = col.push(ti.boxed());
                    }
                    if let Some(foot) = footer_caption
                        && !foot.is_empty()
                    {
                        col = col.push(text(foot).size(11).color(p.text_muted).boxed());
                    }
                    col.boxed()
                }
                SettingsControlSpec::StatusBadges { badges } => {
                    let mut r = row![].spacing(6).align_y(Alignment::Center);
                    for b in &badges {
                        r = r.push(render_settings_badge_spec(b, &p));
                    }
                    r.wrap().boxed()
                }
                SettingsControlSpec::InfoCallout {
                    id,
                    text: msg,
                    tone,
                    trailing_button,
                } => {
                    let txt_color = match tone {
                        SettingsTone::Danger => p.danger,
                        SettingsTone::Warning => p.accent_orange,
                        SettingsTone::Success => p.accent_green,
                        SettingsTone::Info => p.text_secondary,
                        SettingsTone::Muted => p.text_muted,
                    };
                    let inner: Element<'a, E> = if let Some(btn) = trailing_button {
                        row![
                            text(msg).size(11).color(txt_color),
                            Space::new().width(Length::Fill),
                            render_settings_button_spec(btn, wrap_plugin, &p),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .wrap()
                        .boxed()
                    } else {
                        text(msg).size(11).color(txt_color).boxed()
                    };
                    if matches!(tone, SettingsTone::Warning | SettingsTone::Danger) {
                        let mut box_c = container(inner)
                            .width(Length::Fill)
                            .padding([8, 10])
                            .style(move |_theme| container::Style {
                                background: Some(p.bg_input.into()),
                                border: Border {
                                    color: txt_color,
                                    width: 1.0,
                                    radius: 4.0.into(),
                                },
                                ..Default::default()
                            });
                        if let Some(callout_id) = id {
                            box_c = box_c.id(iced::widget::Id::from(callout_id));
                        }
                        box_c.boxed()
                    } else if let Some(callout_id) = id {
                        container(inner)
                            .width(Length::Fill)
                            .id(iced::widget::Id::from(callout_id))
                            .boxed()
                    } else {
                        inner
                    }
                }
                SettingsControlSpec::ButtonRow {
                    label,
                    description,
                    buttons,
                } => {
                    let item_count = buttons.len();
                    let total_label_chars: usize =
                        buttons.iter().map(|b| b.label.chars().count()).sum();
                    let force_stack = scry_runtime::should_stack_choice_or_button_row(
                        item_count,
                        total_label_chars,
                        detail_width,
                    );
                    let mut r = row![].spacing(6).align_y(Alignment::Center);
                    for b in buttons {
                        r = r.push(render_settings_button_spec(b, wrap_plugin, &p));
                    }
                    let btns_el = r.wrap().vertical_spacing(6).boxed();
                    if let Some(lbl) = label {
                        settings_row_inner(
                            lbl,
                            description.as_deref(),
                            btns_el,
                            detail_width,
                            force_stack,
                            &p,
                        )
                    } else {
                        btns_el
                    }
                }
                SettingsControlSpec::ColorHexRow {
                    label,
                    description,
                    value,
                    preview_rgba,
                    fallback_rgba,
                    on_change,
                    reset,
                } => {
                    let is_invalid = preview_rgba.is_none();
                    let rgba_to_iced = |[r, g, b, a]: [u8; 4]| {
                        iced::Color::from_rgba8(r, g, b, f32::from(a) / 255.0)
                    };
                    let swatch_color = preview_rgba
                        .map(rgba_to_iced)
                        .or_else(|| fallback_rgba.map(rgba_to_iced))
                        .unwrap_or(p.bg_card);
                    let swatch_border = if is_invalid { p.danger } else { p.border_color };

                    let swatch = container(
                        Space::new()
                            .width(Length::Fixed(18.0))
                            .height(Length::Fixed(18.0)),
                    )
                    .style(move |_theme| container::Style {
                        background: Some(swatch_color.into()),
                        border: Border {
                            color: swatch_border,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    });

                    let input = text_input("#rrggbb", value)
                        .size(12)
                        .padding([5, 8])
                        .width(Length::Fixed(110.0))
                        .style(move |_theme, status| {
                            validated_text_input_style(&p, status, is_invalid)
                        })
                        .on_input(move |s| wrap_plugin(on_change(s)));

                    let mut r: iced::widget::Row<Element<'a, E>> =
                        row![swatch.boxed(), input.boxed()]
                            .spacing(8)
                            .align_y(Alignment::Center);
                    if is_invalid {
                        let inv_badge =
                            SettingsBadgeSpec::new("Invalid hex", SettingsTone::Danger);
                        r = r.push(render_settings_badge_spec(&inv_badge, &p));
                    }
                    if let Some(rst_el) = render_settings_reset_slot(
                        reset,
                        detail_width >= SETTINGS_ROW_STACK_BREAKPOINT,
                        wrap_plugin,
                        &p,
                    ) {
                        r = r.push(rst_el);
                    }
                    settings_row(label, description.as_deref(), r.wrap().boxed(), detail_width, &p)
                }
                SettingsControlSpec::SectionHeader { title } => {
                    let rule = container(
                        Space::new()
                            .width(Length::Fill)
                            .height(Length::Fixed(1.0)),
                    )
                    .style(move |_theme| container::Style {
                        background: Some(p.border_subtle.into()),
                        ..Default::default()
                    });
                    column![
                        text(title)
                            .size(12)
                            .font(Font {
                                weight: iced::font::Weight::Semibold,
                                ..Font::DEFAULT
                            })
                            .color(p.text_primary),
                        rule,
                    ]
                    .spacing(4)
                    .padding(iced::Padding {
                        top: 4.0,
                        right: 0.0,
                        bottom: 0.0,
                        left: 0.0,
                    })
                    .width(Length::Fill)
                    .boxed()
                }
                SettingsControlSpec::KeybindCaptureRow {
                    label,
                    description,
                    sequences: _,
                    is_modified,
                    is_recording,
                    recording_prompt,
                    collision_badge,
                    csv_value,
                    has_dirty_draft,
                    is_invalid,
                    on_csv_change,
                    on_csv_submit,
                    on_csv_blur,
                    on_csv_cancel,
                    on_start_record,
                    on_commit_record,
                    on_cancel_record,
                    on_reset,
                } => {
                    let stack_rows = detail_width < SETTINGS_ROW_STACK_BREAKPOINT;
                    let label_str = if is_modified {
                        format!("{label} •")
                    } else {
                        label
                    };
                    let label_color = if is_modified { p.accent } else { p.text_primary };
                    let raw_label_el = text(label_str)
                        .size(13)
                        .color(label_color)
                        .wrapping(Wrapping::None)
                        .boxed();
                    let label_el = if let Some(ref desc) = description
                        && !desc.is_empty()
                    {
                        wrap_with_tooltip(raw_label_el, desc, &p)
                    } else {
                        raw_label_el
                    };

                    let track1_inner: Element<'a, E> = if let Some(ref badge) = collision_badge {
                        row![
                            container(label_el).clip(true),
                            render_compact_collision_pill(badge, &p),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center)
                        .boxed()
                    } else {
                        container(label_el).clip(true).boxed()
                    };

                    let track2_width = if stack_rows {
                        Length::Fill
                    } else {
                        Length::Fixed(KEYBIND_TRACK2_WIDTH)
                    };
                    let track2: Element<'a, E> = if is_recording {
                        container(
                            text(format!("● {recording_prompt}"))
                                .size(12)
                                .color(p.accent)
                                .wrapping(Wrapping::None),
                        )
                        .width(track2_width)
                        .height(Length::Fixed(KEYBIND_CONTROL_HEIGHT))
                        .padding([0, 8])
                        .align_y(Alignment::Center)
                        .clip(true)
                        .style(move |_theme| container::Style {
                            background: Some(p.bg_input.into()),
                            border: Border {
                                color: p.accent,
                                width: 1.5,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        })
                        .boxed()
                    } else {
                        let mut ti = text_input("Unbound", csv_value)
                            .size(12)
                            .padding([4, 8])
                            .width(Length::Fill)
                            .style(move |_theme, status| {
                                validated_text_input_style(&p, status, is_invalid)
                            });
                        if let Some(on_csv) = on_csv_change {
                            ti = ti.on_input(move |s| wrap_plugin(on_csv(s)));
                        }
                        if let Some(ref sub_msg) = on_csv_submit {
                            ti = ti.on_submit(wrap_plugin(sub_msg.clone()));
                        }
                        container(ti)
                            .width(track2_width)
                            .height(Length::Fixed(KEYBIND_CONTROL_HEIGHT))
                            .align_y(Alignment::Center)
                            .clip(true)
                            .boxed()
                    };

                    let slot_a: Element<'a, E> = if is_recording {
                        let can_save = on_commit_record.is_some();
                        render_fixed_keybind_slot_button(
                            "Save",
                            KEYBIND_TRACK3_RECORD_WIDTH,
                            can_save,
                            on_commit_record.map(wrap_plugin),
                            &p,
                        )
                    } else if has_dirty_draft {
                        let save_msg = (!is_invalid)
                            .then_some(on_csv_submit)
                            .flatten()
                            .map(wrap_plugin);
                        render_fixed_keybind_slot_button(
                            "Save",
                            KEYBIND_TRACK3_RECORD_WIDTH,
                            !is_invalid,
                            save_msg,
                            &p,
                        )
                    } else {
                        render_fixed_keybind_slot_button(
                            "Record",
                            KEYBIND_TRACK3_RECORD_WIDTH,
                            false,
                            Some(wrap_plugin(on_start_record)),
                            &p,
                        )
                    };

                    let cancel_draft_ev = on_csv_cancel
                        .map(wrap_plugin)
                        .or_else(|| Some(wrap_plugin(on_cancel_record.clone())));
                    let slot_b: Element<'a, E> = if is_recording {
                        render_fixed_keybind_slot_button(
                            "Cancel",
                            KEYBIND_TRACK3_RESET_WIDTH,
                            false,
                            Some(wrap_plugin(on_cancel_record)),
                            &p,
                        )
                    } else if has_dirty_draft {
                        render_fixed_keybind_slot_button(
                            "Cancel",
                            KEYBIND_TRACK3_RESET_WIDTH,
                            false,
                            cancel_draft_ev.clone(),
                            &p,
                        )
                    } else if let Some(rst_msg) = on_reset {
                        render_fixed_keybind_slot_button(
                            "Reset",
                            KEYBIND_TRACK3_RESET_WIDTH,
                            false,
                            Some(wrap_plugin(rst_msg)),
                            &p,
                        )
                    } else {
                        render_fixed_keybind_slot_button(
                            "Reset",
                            KEYBIND_TRACK3_RESET_WIDTH,
                            false,
                            None,
                            &p,
                        )
                    };

                    let track3 = row![slot_a, slot_b]
                        .spacing(KEYBIND_TRACK3_GAP)
                        .width(Length::Fixed(KEYBIND_TRACK3_WIDTH))
                        .height(Length::Fixed(KEYBIND_CONTROL_HEIGHT))
                        .align_y(Alignment::Center)
                        .boxed();

                    let row_content: Element<'a, E> = if stack_rows {
                        column![
                            container(track1_inner)
                                .width(Length::Fill)
                                .height(Length::Fixed(24.0))
                                .align_y(Alignment::Center)
                                .clip(true),
                            row![track2, track3]
                                .spacing(KEYBIND_TRACK_GAP)
                                .width(Length::Fill)
                                .height(Length::Fixed(KEYBIND_CONTROL_HEIGHT))
                                .align_y(Alignment::Center),
                        ]
                        .spacing(4)
                        .width(Length::Fill)
                        .boxed()
                    } else {
                        let track1 = container(track1_inner)
                            .width(Length::Fill)
                            .height(Length::Fixed(KEYBIND_ROW_HEIGHT))
                            .align_y(Alignment::Center)
                            .clip(true)
                            .boxed();
                        row![track1, track2, track3]
                            .spacing(KEYBIND_TRACK_GAP)
                            .width(Length::Fill)
                            .height(Length::Fixed(KEYBIND_ROW_HEIGHT))
                            .align_y(Alignment::Center)
                            .boxed()
                    };

                    KeybindRowFocusGuard {
                        content: row_content,
                        has_dirty_draft,
                        on_blur: on_csv_blur.map(wrap_plugin),
                        on_escape: cancel_draft_ev,
                    }
                    .boxed()
                }
            };
            body_col = body_col.push(elem);
        }

        let card_reset = card
            .reset_action
            .map(|(lbl, m)| (lbl, wrap_plugin(m)));
        let card_el = settings_card(
            card.title,
            card.subtitle.as_deref(),
            card_reset,
            body_col.boxed(),
            &p,
        );
        if let Some(card_id) = card.id {
            cards_col = cards_col.push(
                container(card_el)
                    .id(iced::widget::Id::from(card_id))
                    .width(Length::Fill)
                    .boxed(),
            );
        } else {
            cards_col = cards_col.push(card_el);
        }
    }

    cards_col.boxed()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;
    use iced::Size;
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;
    use iced::widget::column;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum TestFormMsg {
        Input(String),
        Save,
        Browse,
        OpenFolder,
        Reset,
        Toggle(bool),
        StepDec,
        StepInc,
        Choice(&'static str),
        Danger,
    }

    #[tokio::test]
    async fn test_settings_form_widgets_layout_responsively_without_clipping() {
        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        let build = |detail_w: f32| -> Element<'static, TestFormMsg> {
            let path_row = settings_path_row(
                SettingsPathRowSpec::new(
                    "Archive Directory",
                    "/path/to/archive",
                    "/tmp/new-archive",
                    "/tmp/old-archive",
                    TestFormMsg::Input,
                    TestFormMsg::Browse,
                )
                .description("Local folder storing downloaded media and SQLite database.")
                .show_active_caption(true)
                .on_save(TestFormMsg::Save)
                .on_open_folder(TestFormMsg::OpenFolder)
                .on_reset(Some(TestFormMsg::Reset)),
                &DARK_PALETTE,
            );
            let toggle = settings_toggle_row(
                "Auto Refresh",
                Some("Poll open threads periodically in the background."),
                true,
                TestFormMsg::Toggle,
                detail_w,
                &DARK_PALETTE,
            );
            let stepper = settings_row(
                "Font Scale",
                Some("Adjust post body font size."),
                settings_stepper(
                    "14 px",
                    Some(TestFormMsg::StepDec),
                    Some(TestFormMsg::StepInc),
                    Some(TestFormMsg::Reset),
                    &DARK_PALETTE,
                ),
                detail_w,
                &DARK_PALETTE,
            );
            let seg = settings_row(
                "Layout Mode",
                None,
                settings_segmented_buttons(
                    vec![
                        ("Compact".to_string(), true, TestFormMsg::Choice("compact")),
                        (
                            "Comfortable".to_string(),
                            false,
                            TestFormMsg::Choice("comfortable"),
                        ),
                        (
                            "Spacious".to_string(),
                            false,
                            TestFormMsg::Choice("spacious"),
                        ),
                    ],
                    &DARK_PALETTE,
                ),
                detail_w,
                &DARK_PALETTE,
            );
            let danger = settings_danger_button("Reset All", &DARK_PALETTE, TestFormMsg::Danger);
            settings_card(
                "Storage & Display",
                Some("Shared form controls across shell and plugins."),
                Some(("Reset Section".to_string(), TestFormMsg::Reset)),
                column![path_row, toggle, stepper, seg, danger]
                    .spacing(12)
                    .boxed(),
                &DARK_PALETTE,
            )
        };

        let mut wide_el = build(720.0);
        let mut wide_tree = Tree::empty();
        wide_tree.diff(&mut wide_el);
        wide_el.layout(
            &mut wide_tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(720.0, 2000.0)),
        );

        let mut narrow_el = build(340.0);
        let mut narrow_tree = Tree::empty();
        narrow_tree.diff(&mut narrow_el);
        narrow_el.layout(
            &mut narrow_tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(340.0, 2000.0)),
        );

        assert!(narrow_tree.size.height > wide_tree.size.height);
    }

    #[tokio::test]
    async fn test_render_color_hex_row_and_keybind_capture_row_in_iced() {
        use scry_runtime::{
            SettingsBadgeSpec, SettingsCardSpec, SettingsControlSpec, SettingsSectionSpec,
            SettingsTone,
        };
        use std::sync::Arc;

        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        let make_spec = || {
            SettingsSectionSpec::new(vec![SettingsCardSpec::new(
                "Palette & Shortcuts",
                vec![
                    SettingsControlSpec::color_hex_row(
                        "Primary Accent",
                        Some("accent".to_string()),
                        "#ff3366",
                        Some("#4c72d6"),
                        TestFormMsg::Input,
                        None,
                    ),
                    SettingsControlSpec::color_hex_row(
                        "Base Canvas",
                        Some("bg_base".to_string()),
                        "#invalid",
                        Some("#101216"),
                        TestFormMsg::Input,
                        None,
                    ),
                    SettingsControlSpec::KeybindCaptureRow {
                        label: "New Tab".to_string(),
                        description: Some("new_tab".to_string()),
                        sequences: vec!["Ctrl+t".to_string()],
                        is_modified: true,
                        is_recording: true,
                        recording_prompt: "Press keys… (Esc to cancel)".to_string(),
                        collision_badge: Some(
                            SettingsBadgeSpec::new("⚠ Shell", SettingsTone::Warning)
                                .with_tooltip("Overlaps Browser Shell 'Close Active Tab'"),
                        ),
                        csv_value: "Ctrl+t".to_string(),
                        has_dirty_draft: false,
                        is_invalid: false,
                        on_csv_change: Some(Arc::new(TestFormMsg::Input)),
                        on_csv_submit: Some(TestFormMsg::Save),
                        on_csv_blur: Some(TestFormMsg::Save),
                        on_csv_cancel: Some(TestFormMsg::Reset),
                        on_start_record: TestFormMsg::Save,
                        on_commit_record: Some(TestFormMsg::Save),
                        on_cancel_record: TestFormMsg::Reset,
                        on_reset: Some(TestFormMsg::Reset),
                    },
                ],
            )])
        };

        for width in [720.0_f32, 360.0_f32] {
            let mut el =
                render_stateless_settings_section_spec(make_spec(), Size::new(width, 900.0), &DARK_PALETTE);
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(width, 2000.0)),
            );
            assert!(tree.size.height > 100.0);
        }
    }

    #[tokio::test]
    async fn test_iced_keybind_3track_pixel_geometry_zero_shift_transitions_and_focus_choreography()
    {
        use scry_runtime::{
            KeybindDraftKey, RuntimeRouter, SettingsController, ShellSettingsMessage,
        };
        use iced::{Point, Rectangle, Vector};

        let Some(renderer) =
            <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
                .await
        else {
            panic!("headless renderer unavailable");
        };

        #[derive(Debug, Clone, Copy)]
        struct MeasuredKeybindRow {
            row_rect: Rectangle,
            track2_rect: Rectangle,
            slot_a_rect: Rectangle,
            slot_b_rect: Rectangle,
        }

        fn rect_of(node: &Tree, origin: Vector) -> Rectangle {
            Rectangle {
                x: origin.x + node.translation.x,
                y: origin.y + node.translation.y,
                width: node.size.width,
                height: node.size.height,
            }
        }

        fn measure_card_rows(
            ctrl: &SettingsController,
            router: &RuntimeRouter,
            renderer: &iced::Renderer,
            card_index: usize,
        ) -> (Rectangle, Vec<MeasuredKeybindRow>) {
            let spec = ctrl.global_section_spec("keybindings", router);
            let width = 760.0_f32;
            let mut el = render_stateless_settings_section_spec(
                spec,
                Size::new(width, 1600.0),
                &DARK_PALETTE,
            );
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                renderer,
                &layout::Limits::new(Size::ZERO, Size::new(width, 10_000.0)),
            );

            let card_tree = &tree.children[card_index];
            let card_origin = card_tree.translation;
            let card_rect = rect_of(card_tree, Vector::ZERO);
            let card_col = &card_tree.children[0];
            let card_col_origin = card_origin + card_col.translation;
            let body_col = &card_col.children[1];
            let body_origin = card_col_origin + body_col.translation;

            let mut rows = Vec::new();
            for item in &body_col.children {
                // KeybindCaptureRow has 3 direct children `[track1, track2, track3]`;
                // SectionHeader has 2 children `[text, rule]`.
                if item.children.len() == 3 {
                    let row_rect = rect_of(item, body_origin);
                    let row_origin = Vector::new(row_rect.x, row_rect.y);
                    let track2_rect = rect_of(&item.children[1], row_origin);
                    let track3_tree = &item.children[2];
                    let track3_origin = row_origin + track3_tree.translation;
                    let slot_a_rect = rect_of(&track3_tree.children[0], track3_origin);
                    let slot_b_rect = rect_of(&track3_tree.children[1], track3_origin);
                    rows.push(MeasuredKeybindRow {
                        row_rect,
                        track2_rect,
                        slot_a_rect,
                        slot_b_rect,
                    });
                }
            }
            (card_rect, rows)
        }

        let mut ctrl = SettingsController::in_memory();
        let mut router = RuntimeRouter::new();

        // Browser Shell is card_index = 2 (`0 = Keyboard Shortcuts`, `1 = Shared Stream & Composer`, `2 = Browser Shell`)
        // Contains short bindings (`"n"`, `"/"`), long multi-chord bindings (`"Ctrl+Shift+Tab, Ctrl+PageUp"`),
        // and Unbound (`""`, e.g. `clear_closed_history`).
        let (baseline_card, baseline_rows) = measure_card_rows(&ctrl, &router, &renderer, 2);
        assert_eq!(baseline_rows.len(), scry_core::ShellCommand::ALL.len());

        let ref_row = baseline_rows[0];
        assert_eq!(KEYBIND_ROW_HEIGHT, 30.0);
        assert_eq!(KEYBIND_CONTROL_HEIGHT, 26.0);
        assert!((ref_row.row_rect.height - KEYBIND_ROW_HEIGHT).abs() <= 0.5);
        assert!(
            (baseline_rows[1].row_rect.y - (ref_row.row_rect.y + ref_row.row_rect.height) - 3.0)
                .abs()
                <= 0.5,
            "Consecutive KeybindCaptureRows in Iced must use compact 3.0px vertical gap, got {}",
            baseline_rows[1].row_rect.y - (ref_row.row_rect.y + ref_row.row_rect.height)
        );
        assert!((ref_row.track2_rect.width - KEYBIND_TRACK2_WIDTH).abs() <= 0.5);
        assert!((ref_row.slot_a_rect.width - KEYBIND_TRACK3_RECORD_WIDTH).abs() <= 0.5);
        assert!((ref_row.slot_b_rect.width - KEYBIND_TRACK3_RESET_WIDTH).abs() <= 0.5);
        assert!(
            ref_row.slot_a_rect.x < ref_row.slot_b_rect.x,
            "Slot A (Record/Save) must precede Slot B (Reset/Cancel) left-to-right"
        );

        for (idx, r) in baseline_rows.iter().enumerate() {
            assert!(
                (r.row_rect.height - KEYBIND_ROW_HEIGHT).abs() <= 0.5,
                "row {idx} height={} != 36px",
                r.row_rect.height
            );
            assert!(
                (r.track2_rect.x - ref_row.track2_rect.x).abs() <= 0.5
                    && (r.track2_rect.width - KEYBIND_TRACK2_WIDTH).abs() <= 0.5,
                "row {idx} Track 2 rect {:?} diverged from {:?}",
                r.track2_rect,
                ref_row.track2_rect
            );
            assert!(
                (r.slot_a_rect.x - ref_row.slot_a_rect.x).abs() <= 0.5
                    && (r.slot_b_rect.x - ref_row.slot_b_rect.x).abs() <= 0.5,
                "row {idx} Track 3 slots ({:?}, {:?}) diverged from ({:?}, {:?})",
                r.slot_a_rect,
                r.slot_b_rect,
                ref_row.slot_a_rect,
                ref_row.slot_b_rect
            );
        }

        // State transitions on row 0 (`select_next_tab`, first row in "Navigation & History"):
        // Idle -> Typing Draft -> Recording (0 steps) -> Recording (1+ steps) -> Modified + Cross-Scope Collision Warning!
        let target = KeybindDraftKey::Shell("select_next_tab".to_string());

        // 1. Typing Draft (invalid partial `"Ctrl+"`, then valid `"Ctrl+k"`)
        ctrl.update_keybind_draft(target.clone(), "Ctrl+");
        let (draft_card, draft_rows) = measure_card_rows(&ctrl, &router, &renderer, 2);
        // 2. Recording (0 steps)
        ctrl.begin_keybind_recording(target.clone(), false);
        let (rec0_card, rec0_rows) = measure_card_rows(&ctrl, &router, &renderer, 2);
        // 3. Recording (1+ steps)
        let _ = ctrl.handle_recording_key_input(
            scry_core::KeyPressInput::char("j", scry_core::DomainKeyCode::KeyJ),
            &mut router,
        );
        let (rec1_card, rec1_rows) = measure_card_rows(&ctrl, &router, &renderer, 2);
        // 4. Commit `"j"` -> `is_modified: true` + `collision_badge: Some("⚠ Shared")` + card header `"Reset Section"` enabled!
        let _ = ctrl.finish_keybind_recording(&mut router);
        let (mod_card, mod_rows) = measure_card_rows(&ctrl, &router, &renderer, 2);

        for (state_name, card_r, state_rows) in [
            ("TypingDraft", draft_card, &draft_rows),
            ("Recording0", rec0_card, &rec0_rows),
            ("Recording1", rec1_card, &rec1_rows),
            ("ModifiedCollision", mod_card, &mod_rows),
        ] {
            assert!(
                (card_r.height - baseline_card.height).abs() <= 0.01,
                "{state_name}: card height shifted from {} to {}",
                baseline_card.height,
                card_r.height
            );
            for (idx, (base_r, cur_r)) in baseline_rows.iter().zip(state_rows.iter()).enumerate() {
                assert!(
                    (cur_r.row_rect.y - base_r.row_rect.y).abs() <= 0.01
                        && (cur_r.row_rect.height - base_r.row_rect.height).abs() <= 0.01,
                    "{state_name} row {idx}: Y/height shifted from {:?} to {:?}",
                    base_r.row_rect,
                    cur_r.row_rect
                );
                assert!(
                    (cur_r.track2_rect.x - base_r.track2_rect.x).abs() <= 0.5
                        && (cur_r.slot_a_rect.x - base_r.slot_a_rect.x).abs() <= 0.5
                        && (cur_r.slot_b_rect.x - base_r.slot_b_rect.x).abs() <= 0.5,
                    "{state_name} row {idx}: X-tracks shifted!"
                );
            }
        }

        // Verify KeybindRowFocusGuard interactive event choreography (focus, Escape, blur, and Cancel click)
        ctrl.reset_all_shell_keybinds();
        ctrl.update_keybind_draft(target.clone(), "Alt+m");

        let viewport = Rectangle::with_size(Size::new(760.0, 10_000.0));
        let mut spec_el = render_stateless_settings_section_spec(
            ctrl.global_section_spec("keybindings", &router),
            Size::new(760.0, 1600.0),
            &DARK_PALETTE,
        );
        let mut tree = Tree::empty();
        tree.diff(&mut spec_el);
        spec_el.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(760.0, 10_000.0)),
        );

        let track2_center = Point::new(
            baseline_rows[0].track2_rect.center_x(),
            baseline_rows[0].track2_rect.center_y(),
        );
        let slot_b_center = Point::new(
            baseline_rows[0].slot_b_rect.center_x(),
            baseline_rows[0].slot_b_rect.center_y(),
        );

        let mut dispatch_ev = |ev: iced::Event, cursor_pt: Point| -> Vec<ShellSettingsMessage> {
            let sz = tree.size;
            let mut bus = iced::advanced::shell::Bus::new();
            let mut shell = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            spec_el.update(
                &mut tree,
                &ev,
                layout::Layout::new(sz),
                iced::mouse::Cursor::Available(cursor_pt),
                &renderer,
                &mut shell,
                &viewport,
            );
            drop(shell);
            bus.into_iter().collect()
        };

        // Click Track 2 to focus input
        let _ = dispatch_ev(
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            track2_center,
        );
        let _ = dispatch_ev(
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
            track2_center,
        );

        // Click Slot B ("Cancel"): mouse-down must NOT emit BlurKeybindDraft; mouse-up MUST emit CancelKeybindDraft!
        let down_msgs = dispatch_ev(
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            slot_b_center,
        );
        assert!(
            !down_msgs
                .iter()
                .any(|m| matches!(m, ShellSettingsMessage::BlurKeybindDraft(_))),
            "Pressing mouse down on Cancel button must NOT prematurely fire BlurKeybindDraft: {down_msgs:?}"
        );
        let up_msgs = dispatch_ev(
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
            slot_b_center,
        );
        assert!(
            up_msgs
                .iter()
                .any(|m| matches!(m, ShellSettingsMessage::CancelKeybindDraft(k) if k == &target)),
            "Releasing click on Cancel button must emit CancelKeybindDraft: {up_msgs:?}"
        );

        // Re-focus Track 2, then press Escape -> emits CancelKeybindDraft!
        let _ = dispatch_ev(
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            track2_center,
        );
        let _ = dispatch_ev(
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
            track2_center,
        );
        let esc_msgs = dispatch_ev(
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                modified_key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                physical_key: iced::keyboard::key::Physical::Code(
                    iced::keyboard::key::Code::Escape,
                ),
                location: iced::keyboard::Location::Standard,
                modifiers: iced::keyboard::Modifiers::empty(),
                text: None,
                repeat: false,
            }),
            track2_center,
        );
        assert!(
            esc_msgs
                .iter()
                .any(|m| matches!(m, ShellSettingsMessage::CancelKeybindDraft(k) if k == &target)),
            "Pressing Escape in focused Track 2 must emit CancelKeybindDraft: {esc_msgs:?}"
        );

        // Re-focus Track 2, then click outside row (e.g. Point(10, 10)) -> emits BlurKeybindDraft!
        let _ = dispatch_ev(
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            track2_center,
        );
        let _ = dispatch_ev(
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
            track2_center,
        );
        let blur_msgs = dispatch_ev(
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            Point::new(10.0, 10.0),
        );
        assert!(
            blur_msgs
                .iter()
                .any(|m| matches!(m, ShellSettingsMessage::BlurKeybindDraft(k) if k == &target)),
            "Clicking outside focused Track 2 must emit BlurKeybindDraft: {blur_msgs:?}"
        );

        // Verify RequestResetAllKeybindings at standard desktop width (`920.0px`, `KeybindScopeFilter::All`)
        // shifts Card #1 ("Shared Stream & Composer") and all keybind rows below by 0.0px while
        // exposing "Confirm Reset All Keybindings" exactly once in Card #0!
        ctrl.reset_all_shell_keybinds();
        let measure_at_920 = |ctrl: &SettingsController,
                              router: &RuntimeRouter,
                              card_index: usize|
         -> (Rectangle, Vec<MeasuredKeybindRow>) {
            let width = 920.0;
            let spec = ctrl.global_section_spec("keybindings", router);
            let mut el = render_stateless_settings_section_spec(
                spec,
                Size::new(width, 2000.0),
                &DARK_PALETTE,
            );
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(width, 10_000.0)),
            );
            let card_tree = &tree.children[card_index];
            let card_origin = card_tree.translation;
            let card_rect = rect_of(card_tree, Vector::ZERO);
            let card_col = &card_tree.children[0];
            let card_col_origin = card_origin + card_col.translation;
            let body_col = &card_col.children[1];
            let body_origin = card_col_origin + body_col.translation;
            let mut rows = Vec::new();
            for item in &body_col.children {
                if item.children.len() == 3 {
                    let row_rect = rect_of(item, body_origin);
                    let row_origin = Vector::new(row_rect.x, row_rect.y);
                    let track2_rect = rect_of(&item.children[1], row_origin);
                    let track3_tree = &item.children[2];
                    let track3_origin = row_origin + track3_tree.translation;
                    rows.push(MeasuredKeybindRow {
                        row_rect,
                        track2_rect,
                        slot_a_rect: rect_of(&track3_tree.children[0], track3_origin),
                        slot_b_rect: rect_of(&track3_tree.children[1], track3_origin),
                    });
                }
            }
            (card_rect, rows)
        };

        let (shared_card_before, shared_rows_before) = measure_at_920(&ctrl, &router, 1);
        let (shell_card_before, shell_rows_before) = measure_at_920(&ctrl, &router, 2);

        let _ = ctrl.handle(
            scry_runtime::SettingsEvent::ui(
                ShellSettingsMessage::RequestResetAllKeybindings,
                false,
            ),
            &mut router,
        );
        let confirm_spec = ctrl.global_section_spec("keybindings", &router);
        let confirm_button_count: usize = confirm_spec
            .iter_controls()
            .filter_map(|c| match c {
                scry_runtime::SettingsControlSpec::ButtonRow { buttons, .. } => Some(
                    buttons
                        .iter()
                        .filter(|b| b.label == "Confirm Reset All Keybindings")
                        .count(),
                ),
                _ => None,
            })
            .sum();
        assert_eq!(
            confirm_button_count, 1,
            "Expected 'Confirm Reset All Keybindings' button rendered exactly once"
        );

        let (shared_card_during, shared_rows_during) = measure_at_920(&ctrl, &router, 1);
        let (shell_card_during, shell_rows_during) = measure_at_920(&ctrl, &router, 2);
        assert!(
            (shared_card_during.y - shared_card_before.y).abs() <= 0.01
                && (shared_card_during.height - shared_card_before.height).abs() <= 0.01,
            "RequestResetAllKeybindings shifted Card #1 ('Shared Stream & Composer') from {shared_card_before:?} to {shared_card_during:?}"
        );
        assert!(
            (shell_card_during.y - shell_card_before.y).abs() <= 0.01,
            "RequestResetAllKeybindings shifted Card #2 ('Browser Shell') Y from {} to {}",
            shell_card_before.y,
            shell_card_during.y
        );
        for (idx, (b, d)) in shared_rows_before
            .iter()
            .chain(shell_rows_before.iter())
            .zip(shared_rows_during.iter().chain(shell_rows_during.iter()))
            .enumerate()
        {
            assert!(
                (d.row_rect.y - b.row_rect.y).abs() <= 0.01,
                "RequestResetAllKeybindings shifted keybind row {idx} Y from {} to {}",
                b.row_rect.y,
                d.row_rect.y
            );
        }
    }

    #[tokio::test]
    async fn test_segmented_choices_and_button_row_stack_above_multi_item_pills_without_squashing_descriptions()
    {
        use scry_runtime::{
            SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec,
            SettingsSectionSpec,
        };

        let Some(renderer) =
            <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
                .await
        else {
            panic!("headless renderer unavailable");
        };

        let spec = SettingsSectionSpec::new(vec![SettingsCardSpec::new(
            "Responsive Wrapping Controls",
            vec![
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Prioritized Providers (queried in order on 404)".to_string()),
                    description: Some(
                        "Click a provider pill to inspect or reorder third-party archives queried automatically on 404."
                            .to_string(),
                    ),
                    options: [
                        "arch.b4k.dev",
                        "desuarchive.org",
                        "warosu.org",
                        "archived.moe",
                        "thebarchive.com",
                        "4plebs.org",
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| {
                        SettingsChoiceOption::new(format!("prov_{i}"), name, i == 0, TestFormMsg::Toggle(true))
                    })
                    .collect(),
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::ButtonRow {
                    label: Some("Cloudflare Clearance & Origin Cookies".to_string()),
                    description: Some(
                        "Import browser clearance cookies or launch your external browser to refresh expired tokens."
                            .to_string(),
                    ),
                    buttons: vec![
                        SettingsButtonSpec::primary("Import from Browser", TestFormMsg::Save),
                        SettingsButtonSpec::secondary("Paste Clipboard", TestFormMsg::Browse),
                        SettingsButtonSpec::secondary("Open in Browser", TestFormMsg::OpenFolder),
                    ],
                },
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Card Width Mode".to_string()),
                    description: Some(
                        "Choose Tight content hugging, Fixed width, or full-stream Expand."
                            .to_string(),
                    ),
                    options: ["Tight", "Fixed", "Expand"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, name)| {
                            SettingsChoiceOption::new(
                                format!("cw_{i}"),
                                name,
                                i == 0,
                                TestFormMsg::Toggle(false),
                            )
                        })
                        .collect(),
                    trailing_badges: Vec::new(),
                    reset: None,
                },
            ],
        )]);

        let width = 760.0_f32;
        let mut el = render_stateless_settings_section_spec(
            spec,
            Size::new(width, 900.0),
            &DARK_PALETTE,
        );
        let mut tree = Tree::empty();
        tree.diff(&mut el);
        el.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(width, 2000.0)),
        );

        let card_col = &tree.children[0].children[0];
        let body_col = &card_col.children[1];
        // body_col children with 0-spacing + Space separators: [ctrl0, space, ctrl1, space, ctrl2]
        let ctrl0 = &body_col.children[0];
        let ctrl1 = &body_col.children[2];
        let ctrl2 = &body_col.children[4];

        // 1. Multi-pill SegmentedChoices (> 3 options) MUST stack label+description full-width above pills!
        assert!(
            ctrl0.children[0].size.width >= 680.0,
            "6-pill SegmentedChoices label+description must span full card width (>=680px), got {}",
            ctrl0.children[0].size.width
        );
        assert!(
            ctrl0.children[1].translation.y >= ctrl0.children[0].size.height,
            "6-pill SegmentedChoices pills must sit vertically below label+description"
        );

        // 2. Long-label ButtonRow (> 34 total label chars) MUST stack label+description full-width above buttons!
        assert!(
            ctrl1.children[0].size.width >= 680.0,
            "Long ButtonRow label+description must span full card width (>=680px), got {}",
            ctrl1.children[0].size.width
        );
        assert!(
            ctrl1.children[1].translation.y >= ctrl1.children[0].size.height,
            "Long ButtonRow buttons must sit vertically below label+description"
        );

        // 3. Compact 3-pill SegmentedChoices (<= 3 items && <= 34 chars) stays side-by-side AND retains >= 45% label width!
        assert!(
            ctrl2.children[1].translation.x > ctrl2.children[0].translation.x + 200.0,
            "Compact 3-pill SegmentedChoices must stay side-by-side at 760px width"
        );
        assert!(
            ctrl2.children[0].size.width >= (width - 32.0) * 0.45,
            "Side-by-side settings_row label column must retain >= 45% width, got {}",
            ctrl2.children[0].size.width
        );
    }

    #[tokio::test]
    async fn test_stepper_always_renders_reset_chip_with_zero_horizontal_shift_between_default_and_modified()
    {
        use scry_runtime::{SettingsCardSpec, SettingsControlSpec, SettingsSectionSpec};

        let Some(renderer) =
            <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
                .await
        else {
            panic!("headless renderer unavailable");
        };

        let measure_stepper = |is_modified: bool| -> Vec<iced::Rectangle> {
            let val_lbl = if is_modified { "14pt" } else { "13pt" };
            let spec = SettingsSectionSpec::new(vec![SettingsCardSpec::new(
                "Typography",
                vec![SettingsControlSpec::simple_stepper(
                    "Post Font Size",
                    Some("Base point size for post cards.".to_string()),
                    val_lbl,
                    Some(TestFormMsg::StepDec),
                    Some(TestFormMsg::StepInc),
                    is_modified.then_some(TestFormMsg::Reset),
                )],
            )]);
            let mut el = render_stateless_settings_section_spec(
                spec,
                Size::new(760.0, 400.0),
                &DARK_PALETTE,
            );
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(760.0, 800.0)),
            );
            let body_col = &tree.children[0].children[0].children[1];
            let row_node = &body_col.children[0];
            // row_node = [label_col, CappedShrinkBox(container([Wrapping(row![pill, dec, inc, reset])]))]
            let ctrl_row = &row_node.children[1].children[0];
            ctrl_row
                .children
                .iter()
                .map(|c| iced::Rectangle {
                    x: c.translation.x,
                    y: c.translation.y,
                    width: c.size.width,
                    height: c.size.height,
                })
                .collect()
        };

        let default_items = measure_stepper(false);
        let modified_items = measure_stepper(true);
        assert_eq!(
            default_items.len(),
            4,
            "Unmodified Stepper must ALWAYS render [pill, dec, inc, disabled Reset] (4 children), got {}",
            default_items.len()
        );
        assert_eq!(modified_items.len(), 4);

        // Disabled Reset chip and enabled Reset chip must have identical width & height (11px font, [4, 8] padding)
        let def_reset = default_items[3];
        let mod_reset = modified_items[3];
        assert!(
            (def_reset.width - mod_reset.width).abs() <= 0.1
                && (def_reset.height - mod_reset.height).abs() <= 0.1,
            "Disabled vs enabled Reset chip size diverged: {def_reset:?} vs {mod_reset:?}"
        );
        for idx in 1..4 {
            assert!(
                (default_items[idx].x - modified_items[idx].x).abs() <= 1.0,
                "Stepper child {idx} shifted horizontally from {} to {}",
                default_items[idx].x,
                modified_items[idx].x
            );
        }
    }

    #[tokio::test]
    async fn test_text_input_and_keybind_filter_retain_focus_across_dynamic_reset_and_consecutive_keystrokes()
    {
        use iced::keyboard::{self, Key, Modifiers};
        use iced::{Point, Rectangle};
        use scry_runtime::{
            SettingsButtonSpec, SettingsCardSpec, SettingsControlSpec, SettingsSectionSpec,
        };

        let Some(renderer) =
            <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
                .await
        else {
            panic!("headless renderer unavailable");
        };

        let viewport = Rectangle::with_size(Size::new(760.0, 1600.0));
        let mut val = String::new();
        let make_dynamic_reset_spec = |cur: &str| {
            SettingsSectionSpec::new(vec![SettingsCardSpec::new(
                "Filter",
                vec![SettingsControlSpec::TextInput {
                    label: "Filter Shortcuts".to_string(),
                    description: Some("Filter actions by name or chord.".to_string()),
                    value: cur.to_string(),
                    placeholder: "Filter…".to_string(),
                    is_password: false,
                    input_width: Some(260.0),
                    on_input: std::sync::Arc::new(TestFormMsg::Input),
                    on_submit: None,
                    trailing_button: None,
                    reset: (!cur.is_empty())
                        .then(|| SettingsButtonSpec::chip("Clear", TestFormMsg::Reset)),
                }],
            )])
        };

        let mut tree = Tree::empty();
        let mut el = render_stateless_settings_section_spec(
            make_dynamic_reset_spec(&val),
            Size::new(760.0, 600.0),
            &DARK_PALETTE,
        );
        tree.diff(&mut el);
        el.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(760.0, 1600.0)),
        );

        // Locate the TextInput inside Card 0 -> body_col -> row_node -> CappedShrinkBox -> Wrap -> TextInput
        let card_node = &tree.children[0];
        let body_col = &card_node.children[0].children[1];
        let row_node = &body_col.children[0];
        let capped_node = &row_node.children[1];
        let wrap_node = &capped_node.children[0];
        let ti_node = &wrap_node.children[0];
        let click_pt = Point::new(
            card_node.translation.x
                + card_node.children[0].translation.x
                + body_col.translation.x
                + row_node.translation.x
                + capped_node.translation.x
                + wrap_node.translation.x
                + ti_node.translation.x
                + ti_node.size.width * 0.5,
            card_node.translation.y
                + card_node.children[0].translation.y
                + body_col.translation.y
                + row_node.translation.y
                + capped_node.translation.y
                + wrap_node.translation.y
                + ti_node.translation.y
                + ti_node.size.height * 0.5,
        );

        let send_ev = |el: &mut Element<'_, TestFormMsg>,
                       tree: &mut Tree,
                       ev: iced::Event,
                       pt: Point|
         -> Vec<TestFormMsg> {
            let sz = tree.size;
            let mut bus = iced::advanced::shell::Bus::new();
            let mut shell = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            el.update(
                tree,
                &ev,
                layout::Layout::new(sz),
                iced::mouse::Cursor::Available(pt),
                &renderer,
                &mut shell,
                &viewport,
            );
            drop(shell);
            bus.into_iter().collect()
        };

        // Click ONCE to focus the input
        let _ = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            click_pt,
        );
        let _ = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
            click_pt,
        );

        // Type 'j', 'u', 'm', 'p' sequentially WITHOUT re-clicking, rebuilding and diffing the view after every char!
        for ch in ["j", "u", "m", "p"] {
            let msgs = send_ev(
                &mut el,
                &mut tree,
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Character(ch.into()),
                    modified_key: Key::Character(ch.into()),
                    physical_key: keyboard::key::Physical::Unidentified(
                        keyboard::key::NativeCode::Unidentified,
                    ),
                    location: keyboard::Location::Standard,
                    modifiers: Modifiers::empty(),
                    text: Some(ch.into()),
                    repeat: false,
                }),
                click_pt,
            );
            assert!(
                !msgs.is_empty(),
                "Typing '{ch}' must emit TestFormMsg::Input without losing focus (current val: '{val}')"
            );
            for m in msgs {
                if let TestFormMsg::Input(next) = m {
                    val = next;
                }
            }
            el = render_stateless_settings_section_spec(
                make_dynamic_reset_spec(&val),
                Size::new(760.0, 600.0),
                &DARK_PALETTE,
            );
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(760.0, 1600.0)),
            );
        }

        assert_eq!(
            val, "jump",
            "TextInput must retain focus across first character ('None -> Some(reset)') and all subsequent characters"
        );
    }

    #[tokio::test]
    async fn test_media_and_playback_section_renders_visible_player_and_ytdlp_inputs_across_widths() {
        use scry_core::TestSandbox;
        use scry_runtime::{RuntimeRouter, SettingsController, ShellProfile};

        let Some(renderer) =
            <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
                .await
        else {
            panic!("headless renderer unavailable");
        };

        let sandbox = TestSandbox::new("media_spec_inputs_visibility");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let router = RuntimeRouter::new();
        let ctrl = SettingsController::load(profile);

        for width in [420.0_f32, 480.0, 670.0, 920.0] {
            let spec = ctrl.global_section_spec("media", &router);
            assert_eq!(
                spec.cards.first().map(|c| c.title.as_str()),
                Some("External Media Playback"),
                "External Media Playback must be the top card in Media & Playback"
            );
            let mut el = render_stateless_settings_section_spec(
                spec,
                Size::new(width, 900.0),
                &DARK_PALETTE,
            );
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::new(width, 0.0), Size::new(width, 10_000.0)),
            );

            // Card 0 ("External Media Playback") -> body_col -> [player_row, Space(12px), ytdlp_row]
            let card0 = &tree.children[0];
            assert!(
                card0.translation.y + card0.size.height < 360.0,
                "External Media Playback card must fit cleanly above the 520px initial viewport fold at width {width}: height={}",
                card0.size.height
            );
            let body_col = &card0.children[0].children[1];
            assert_eq!(body_col.children.len(), 3);

            for (row_idx, row_node) in [&body_col.children[0], &body_col.children[2]]
                .into_iter()
                .enumerate()
            {
                let row_ctrl = if width < SETTINGS_ROW_STACK_BREAKPOINT {
                    &row_node.children[1]
                } else {
                    &row_node.children[1].children[0]
                };
                assert_eq!(
                    row_ctrl.children.len(),
                    2,
                    "Row {row_idx} at width {width} must have [TextInput, Reset]"
                );
                let ti_node = &row_ctrl.children[0];
                let rst_node = &row_ctrl.children[1];
                assert!(
                    ti_node.size.width >= 130.0 && ti_node.size.height >= 24.0,
                    "Row {row_idx} TextInput at width {width} must be visibly wide: {:?}",
                    ti_node.size
                );
                assert!(
                    (ti_node.translation.y - rst_node.translation.y).abs() <= 6.0,
                    "Row {row_idx} Reset chip at width {width} must stay side-by-side on the same row as TextInput: ti_y={}, rst_y={}",
                    ti_node.translation.y,
                    rst_node.translation.y
                );
            }

            // Also verify all 5 "Filename Templates" TextInputs in Screenshots render visibly across all widths!
            let shots_spec = ctrl.global_section_spec("screenshots", &router);
            let mut shots_el = render_stateless_settings_section_spec(
                shots_spec,
                Size::new(width, 900.0),
                &DARK_PALETTE,
            );
            let mut shots_tree = Tree::empty();
            shots_tree.diff(&mut shots_el);
            shots_el.layout(
                &mut shots_tree,
                &renderer,
                &layout::Limits::new(Size::new(width, 0.0), Size::new(width, 10_000.0)),
            );
            let tpl_card = &shots_tree.children[2];
            let tpl_body = &tpl_card.children[0].children[1];
            // tpl_body children: [InfoCallout, Space, tpl0, Space, tpl1, Space, tpl2, Space, tpl3, Space, tpl4, Space, ButtonRow]
            for child_idx in [2usize, 4, 6, 8, 10] {
                let tpl_row = &tpl_body.children[child_idx];
                let tpl_ctrl = if width < SETTINGS_ROW_STACK_BREAKPOINT {
                    &tpl_row.children[1]
                } else {
                    &tpl_row.children[1].children[0]
                };
                let tpl_ti = &tpl_ctrl.children[0];
                assert!(
                    tpl_ti.size.width >= 130.0 && tpl_ti.size.height >= 24.0,
                    "Filename template TextInput at child {child_idx} (width {width}) collapsed: {:?}",
                    tpl_ti.size
                );
            }
        }
    }

    #[tokio::test]
    async fn test_settings_row_below_scrollable_fold_preserves_infinite_height_limits() {
        use iced::advanced::Widget as _;
        use iced::advanced::layout;
        use iced::advanced::renderer::{self, Headless};
        use iced::advanced::widget::tree::Tree;
        use iced::widget::{Space, column, scrollable, text_input};
        use iced::{Length, Size};

        let renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("headless renderer");

        // Push a wide settings_row (using CappedShrinkBox) well below the 300px viewport fold
        // inside a Scrollable so outer Column decrements limits.max.height to 0.0 while keeping
        // limits.infinite.height = true.
        let ti: Element<'_, ()> = text_input("placeholder", "value")
            .size(12)
            .padding([6, 10])
            .width(Length::Fixed(240.0))
            .boxed();
        let row_below_fold = settings_row(
            "Below-fold input",
            Some("Must keep full height even when y > viewport.height"),
            ti,
            760.0,
            &DARK_PALETTE,
        );
        let mut el: Element<'_, ()> = scrollable(
            column![Space::new().height(Length::Fixed(600.0)), row_below_fold]
                .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed();

        let mut tree = Tree::empty();
        tree.diff(&mut el);
        el.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(760.0, 300.0)),
        );

        // scrollable -> column -> [Space(600), row_below_fold] -> [label_col, CappedShrinkBox] -> container -> text_input
        let col_node = &tree.children[0];
        let row_node = &col_node.children[1];
        let capped_box = &row_node.children[1];
        let ti_node = &capped_box.children[0];
        assert!(
            ti_node.size.width >= 200.0 && ti_node.size.height >= 24.0,
            "Below-fold TextInput inside CappedShrinkBox must not collapse vertically: {:?}",
            ti_node.size
        );
    }
}
