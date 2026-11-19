use iced::widget::text::Wrapping;
use iced::widget::{Space, button, checkbox, column, container, row, text, text_input};
use iced::{Alignment, Border, Element, Length, Widget};

use crate::theme::{AppPalette, checkbox_style, text_input_style};
use crate::toolbar::{
    toolbar_button, toolbar_disabled_button_style, toolbar_pill, toolbar_toggle_button,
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
/// with a header row (`title` + optional right-aligned `reset_action` chip), optional `subtitle`, and `body`.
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
        .align_y(Alignment::Center)
        .boxed()
    } else {
        title_el.boxed()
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
/// otherwise aligns `label` + `description` (`Length::Fill`) on the left and `control` (`Length::Shrink`) on the right.
pub fn settings_row<'a, M: Clone + 'a>(
    label: impl Into<String>,
    description: Option<&str>,
    control: Element<'a, M>,
    detail_width: f32,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let mut label_col = column![text(label.into()).size(13).color(p.text_primary)].spacing(2);
    if let Some(desc) = description
        && !desc.is_empty()
    {
        label_col = label_col.push(text(desc.to_string()).size(11).color(p.text_muted).boxed());
    }

    if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
        column![label_col.width(Length::Fill), control]
            .spacing(6)
            .width(Length::Fill)
            .boxed()
    } else {
        row![
            label_col.width(Length::Fill),
            container(control).width(Length::Shrink),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .boxed()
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
    let p = *palette;
    let state_label = if is_checked { "Enabled" } else { "Disabled" };
    let control = checkbox(is_checked)
        .label(state_label)
        .size(15)
        .text_size(12)
        .style(move |_theme, status| checkbox_style(&p, status))
        .on_toggle(on_toggle)
        .boxed();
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

    if let Some(rst) = on_reset {
        r = r.push(Space::new().width(Length::Fixed(2.0)).boxed());
        r = r.push(settings_reset_chip("Reset", &p, rst));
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
    let p = *palette;
    button(
        text(label.into())
            .size(12)
            .wrapping(Wrapping::None)
            .color(p.text_primary),
    )
    .padding([6, 12])
    .style(move |_theme, status| iced::widget::button::Style {
        background: Some(
            if matches!(status, iced::widget::button::Status::Hovered) {
                p.danger_hover
            } else {
                p.danger
            }
            .into(),
        ),
        border: Border {
            color: p.danger,
            width: 1.0,
            radius: 4.0.into(),
        },
        text_color: p.text_primary,
        ..Default::default()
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

/// Internal UI event produced when rendering a [`bough_runtime::SettingsSectionSpec<M>`] in Iced.
#[derive(Clone)]
pub enum DeclarativeSettingsEvent<M> {
    Plugin(M),
    TextAreaAction {
        id: String,
        action: iced::widget::text_editor::Action,
        on_change: std::sync::Arc<dyn Fn(String) -> M + Send + Sync>,
    },
    BrowseDialog(bough_runtime::FileDialogRequest<M>),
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

fn render_settings_button_spec<'a, M: Clone + 'static>(
    btn: bough_runtime::SettingsButtonSpec<M>,
    p: &AppPalette,
) -> Element<'a, DeclarativeSettingsEvent<M>> {
    use bough_runtime::SettingsButtonKind;
    let palette = *p;
    match (btn.kind, btn.on_press) {
        (_, None) => button(text(btn.label).size(12).wrapping(Wrapping::None))
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&palette))
            .boxed(),
        (SettingsButtonKind::Danger, Some(msg)) => {
            settings_danger_button(btn.label, p, DeclarativeSettingsEvent::Plugin(msg))
        }
        (SettingsButtonKind::Chip, Some(msg)) => {
            settings_reset_chip(btn.label, p, DeclarativeSettingsEvent::Plugin(msg))
        }
        (SettingsButtonKind::Primary, Some(msg)) => toolbar_toggle_button(
            btn.label,
            btn.is_active,
            p,
            DeclarativeSettingsEvent::Plugin(msg),
        ),
        (SettingsButtonKind::Secondary, Some(msg)) => {
            if btn.is_active {
                toolbar_toggle_button(btn.label, true, p, DeclarativeSettingsEvent::Plugin(msg))
            } else {
                toolbar_button(btn.label, p, DeclarativeSettingsEvent::Plugin(msg))
            }
        }
    }
}

fn render_settings_badge_spec<'a, M: 'a>(
    badge: &bough_runtime::SettingsBadgeSpec,
    p: &AppPalette,
) -> Element<'a, M> {
    use bough_runtime::SettingsTone;
    let palette = *p;
    if badge.tone == SettingsTone::Muted {
        return toolbar_pill(badge.label.clone(), p);
    }
    let color = match badge.tone {
        SettingsTone::Success => palette.accent_green,
        SettingsTone::Warning => palette.accent_orange,
        SettingsTone::Danger => palette.danger,
        SettingsTone::Info => palette.accent,
        SettingsTone::Muted => palette.text_muted,
    };
    container(text(badge.label.clone()).size(11).color(color))
        .padding([3, 8])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(palette.bg_input.into()),
            border: Border {
                color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

/// Renders a declarative [`bough_runtime::SettingsSectionSpec<M>`] using shared `settings_form`
/// styling, synchronized [`iced::widget::text_editor::Content`] buffers for `TextArea` controls,
/// and responsive row stacking below [`SETTINGS_ROW_STACK_BREAKPOINT`].
pub fn render_settings_section_spec<'a, M: Clone + 'static>(
    spec: bough_runtime::SettingsSectionSpec<M>,
    text_areas: &'a std::collections::HashMap<String, (String, iced::widget::text_editor::Content)>,
    fallback_editor: &'a iced::widget::text_editor::Content,
    viewport_size: iced::Size,
    palette: &AppPalette,
) -> Element<'a, DeclarativeSettingsEvent<M>> {
    use bough_runtime::{SettingsControlSpec, SettingsTone};
    use crate::theme::text_editor_style;

    let p = *palette;
    let detail_width = viewport_size.width;
    let mut cards_col: iced::widget::Column<Element<'a, DeclarativeSettingsEvent<M>>> =
        column![].spacing(12).width(Length::Fill);

    for card in spec.cards {
        let mut body_col: iced::widget::Column<Element<'a, DeclarativeSettingsEvent<M>>> =
            column![].spacing(12).width(Length::Fill);

        for ctrl in card.controls {
            let elem: Element<'a, DeclarativeSettingsEvent<M>> = match ctrl {
                SettingsControlSpec::Toggle {
                    label,
                    description,
                    value,
                    on_toggle,
                } => settings_toggle_row(
                    label,
                    description.as_deref(),
                    value,
                    move |v| DeclarativeSettingsEvent::Plugin(on_toggle(v)),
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
                    let dec_el: Element<'a, DeclarativeSettingsEvent<M>> =
                        if let Some(msg) = on_decrement {
                            toolbar_button(
                                decrement_label,
                                &p,
                                DeclarativeSettingsEvent::Plugin(msg),
                            )
                        } else {
                            button(text(decrement_label).size(12).wrapping(Wrapping::None))
                                .padding([4, 8])
                                .style(move |_theme, _status| toolbar_disabled_button_style(&p))
                                .boxed()
                        };
                    let inc_el: Element<'a, DeclarativeSettingsEvent<M>> =
                        if let Some(msg) = on_increment {
                            toolbar_button(
                                increment_label,
                                &p,
                                DeclarativeSettingsEvent::Plugin(msg),
                            )
                        } else {
                            button(text(increment_label).size(12).wrapping(Wrapping::None))
                                .padding([4, 8])
                                .style(move |_theme, _status| toolbar_disabled_button_style(&p))
                                .boxed()
                        };

                    let mut r = row![toolbar_pill(value_display, &p)]
                        .spacing(6)
                        .align_y(Alignment::Center);
                    if let Some(inp) = inline_input {
                        let on_in = inp.on_input;
                        let mut ti = text_input(inp.placeholder, inp.value)
                            .padding([4, 6])
                            .size(11)
                            .width(Length::Fixed(inp.width_px.max(40.0)))
                            .style(move |_theme, status| text_input_style(&p, status))
                            .on_input(move |s| DeclarativeSettingsEvent::Plugin(on_in(s)));
                        if let Some(sub) = inp.on_submit {
                            ti = ti.on_submit(DeclarativeSettingsEvent::Plugin(sub));
                        }
                        r = r.push(ti.boxed());
                    }
                    r = r.push(dec_el).push(inc_el);
                    for chip in extra_chips {
                        r = r.push(render_settings_button_spec(chip, &p));
                    }
                    if let Some(rst) = reset {
                        r = r.push(render_settings_button_spec(rst, &p));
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
                    let w = if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
                        Length::Fill
                    } else {
                        Length::Fixed(input_width.unwrap_or(240.0))
                    };
                    let mut ti = text_input(placeholder, value)
                        .size(12)
                        .padding([6, 10])
                        .width(w)
                        .secure(is_password)
                        .style(move |_theme, status| text_input_style(&p, status))
                        .on_input(move |s| DeclarativeSettingsEvent::Plugin(on_input(s)));
                    if let Some(sub) = on_submit {
                        ti = ti.on_submit(DeclarativeSettingsEvent::Plugin(sub));
                    }
                    let control: Element<'a, DeclarativeSettingsEvent<M>> =
                        if trailing_button.is_some() || reset.is_some() {
                            let mut r = row![ti.boxed()].spacing(6).align_y(Alignment::Center);
                            if let Some(tb) = trailing_button {
                                r = r.push(render_settings_button_spec(tb, &p));
                            }
                            if let Some(rst) = reset {
                                r = r.push(render_settings_button_spec(rst, &p));
                            }
                            r.wrap().boxed()
                        } else {
                            ti.boxed()
                        };
                    settings_row(label, description.as_deref(), control, detail_width, &p)
                }
                SettingsControlSpec::InputRow {
                    fields,
                    trailing_buttons,
                } => {
                    let stack = detail_width < SETTINGS_ROW_STACK_BREAKPOINT;
                    let mut field_elems: Vec<(u16, Option<f32>, Element<'a, DeclarativeSettingsEvent<M>>)> =
                        Vec::with_capacity(fields.len());
                    for fld in fields {
                        let on_in = fld.on_input;
                        let mut ti = text_input(fld.placeholder, fld.value)
                            .size(12)
                            .padding([6, 10])
                            .width(Length::Fill)
                            .secure(fld.is_password)
                            .style(move |_theme, status| text_input_style(&p, status))
                            .on_input(move |s| DeclarativeSettingsEvent::Plugin(on_in(s)));
                        if let Some(sub) = fld.on_submit {
                            ti = ti.on_submit(DeclarativeSettingsEvent::Plugin(sub));
                        }
                        let wrapped: Element<'a, DeclarativeSettingsEvent<M>> =
                            if let Some(lbl) = fld.label {
                                column![
                                    text(lbl).size(11).color(p.text_secondary),
                                    ti,
                                ]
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
                                brow = brow.push(render_settings_button_spec(b, &p));
                            }
                            col = col.push(brow.wrap().boxed());
                        }
                        col.boxed()
                    } else {
                        let mut r: iced::widget::Row<Element<'a, DeclarativeSettingsEvent<M>>> =
                            row![].spacing(8).align_y(Alignment::End).width(Length::Fill);
                        for (portion, fixed_w, el) in field_elems {
                            let w = fixed_w
                                .map(Length::Fixed)
                                .unwrap_or(Length::FillPortion(portion));
                            r = r.push(container(el).width(w).boxed());
                        }
                        for b in trailing_buttons {
                            r = r.push(render_settings_button_spec(b, &p));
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
                    let choices: Vec<(String, bool, DeclarativeSettingsEvent<M>)> = options
                        .into_iter()
                        .map(|opt| {
                            let disp = opt.display_label();
                            (
                                disp,
                                opt.is_active,
                                DeclarativeSettingsEvent::Plugin(opt.on_select),
                            )
                        })
                        .collect();
                    let mut r = row![settings_segmented_buttons(choices, &p)]
                        .spacing(6)
                        .align_y(Alignment::Center);
                    if let Some(rst) = reset {
                        r = r.push(render_settings_button_spec(rst, &p));
                    }
                    for b in &trailing_badges {
                        r = r.push(render_settings_badge_spec(b, &p));
                    }
                    let ctrl_el = r.wrap().boxed();
                    if let Some(lbl) = label {
                        settings_row(lbl, description.as_deref(), ctrl_el, detail_width, &p)
                    } else {
                        ctrl_el
                    }
                }
                SettingsControlSpec::PathRow(data) => {
                    let browse_ev = if let Some(dlg) = data.browse_dialog {
                        Some(DeclarativeSettingsEvent::BrowseDialog(dlg))
                    } else {
                        data.on_browse.map(DeclarativeSettingsEvent::Plugin)
                    };
                    if let Some(on_browse) = browse_ev {
                        let on_in = data.on_input;
                        let mut row_spec = SettingsPathRowSpec::new(
                            data.label,
                            data.placeholder,
                            data.draft_value,
                            data.active_value,
                            move |s| DeclarativeSettingsEvent::Plugin(on_in(s)),
                            on_browse,
                        )
                        .show_active_caption(data.show_active_caption)
                        .always_enable_save(data.always_enable_save)
                        .on_reset(data.on_reset.map(DeclarativeSettingsEvent::Plugin));
                        if let Some(desc) = data.description {
                            row_spec = row_spec.description(desc);
                        }
                        if let Some(sv) = data.on_save {
                            row_spec = row_spec.on_save(DeclarativeSettingsEvent::Plugin(sv));
                        }
                        if let Some(op) = data.on_open_folder {
                            row_spec = row_spec.on_open_folder(DeclarativeSettingsEvent::Plugin(op));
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
                    value: _,
                    placeholder,
                    min_height,
                    on_change,
                    header_reset,
                    footer_caption,
                } => {
                    let mut col = column![].spacing(6).width(Length::Fill);
                    if label.is_some() || summary_badge.is_some() || header_reset.is_some() {
                        let mut hdr: iced::widget::Row<Element<'a, DeclarativeSettingsEvent<M>>> =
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
                            hdr = hdr.push(render_settings_button_spec(rst, &p));
                        }
                        col = col.push(hdr.wrap().boxed());
                    }
                    if let Some(desc) = description
                        && !desc.is_empty()
                    {
                        col = col.push(text(desc).size(11).color(p.text_muted).boxed());
                    }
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
                        .on_action(move |action| DeclarativeSettingsEvent::TextAreaAction {
                            id: id_owned.clone(),
                            action,
                            on_change: std::sync::Arc::clone(&on_ch),
                        });
                    if !placeholder.is_empty() {
                        ed = ed.placeholder(placeholder);
                    }
                    col = col.push(ed.boxed());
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
                    if let Some(btn) = trailing_button {
                        row![
                            text(msg).size(11).color(txt_color),
                            Space::new().width(Length::Fill),
                            render_settings_button_spec(btn, &p),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .wrap()
                        .boxed()
                    } else {
                        text(msg).size(11).color(txt_color).boxed()
                    }
                }
                SettingsControlSpec::ButtonRow {
                    label,
                    description,
                    buttons,
                } => {
                    let mut r = row![].spacing(6).align_y(Alignment::Center);
                    for b in buttons {
                        r = r.push(render_settings_button_spec(b, &p));
                    }
                    let btns_el = r.wrap().boxed();
                    if let Some(lbl) = label {
                        settings_row(lbl, description.as_deref(), btns_el, detail_width, &p)
                    } else {
                        btns_el
                    }
                }
            };
            body_col = body_col.push(elem);
        }

        let card_reset = card
            .reset_action
            .map(|(lbl, m)| (lbl, DeclarativeSettingsEvent::Plugin(m)));
        cards_col = cards_col.push(settings_card(
            card.title,
            card.subtitle.as_deref(),
            card_reset,
            body_col.boxed(),
            &p,
        ));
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
            Some("tiny-skia"),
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
}
