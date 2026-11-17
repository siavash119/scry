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
