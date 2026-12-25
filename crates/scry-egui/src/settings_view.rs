//! Shell & plugin settings surface (`SettingsWindow` and `scry://settings` `SettingsTab`).

use scry_runtime::{
    PendingSettingsReset, PluginSettingsSummary, SettingsBadgeSpec, SettingsControlSpec,
    SettingsEvent, SettingsStatus, SettingsTone, ShellSettingsMessage, ordered_settings_sections,
};
use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Stroke, Vec2};

use crate::shell::BrowserShell;
use crate::theme::{AppPalette, contrast_text_on_color};

/// Settings surface width threshold below which the `210px` left rail collapses into a wrapping top bar.
pub const SETTINGS_TOP_NAV_BREAKPOINT: f32 = 680.0;

/// Single responsive detail-pane width threshold below which settings rows stack vertically.
pub const SETTINGS_ROW_STACK_BREAKPOINT: f32 = 500.0;

/// Fixed height reserved at the bottom of `SettingsWindow` / `SettingsTab` for non-shifting status notifications.
pub const SETTINGS_STATUS_FOOTER_HEIGHT: f32 = 28.0;

pub use scry_core::{
    KEYBIND_CONTROL_HEIGHT, KEYBIND_ROW_HEIGHT, KEYBIND_TRACK_GAP, KEYBIND_TRACK2_WIDTH,
    KEYBIND_TRACK3_GAP, KEYBIND_TRACK3_RECORD_WIDTH, KEYBIND_TRACK3_RESET_WIDTH,
    KEYBIND_TRACK3_WIDTH, SETTINGS_CARD_HEADER_HEIGHT,
};

/// Measured bounding rectangles for a rendered 3-track [`SettingsControlSpec::KeybindCaptureRow`].
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct EguiKeybindRowGeometry {
    pub label: String,
    pub row_rect: egui::Rect,
    pub track1_rect: egui::Rect,
    pub track2_rect: egui::Rect,
    pub slot_a_rect: egui::Rect,
    pub slot_b_rect: egui::Rect,
}

#[cfg(test)]
#[derive(Default)]
struct ActiveGeometryRecording {
    cards: Vec<(String, egui::Rect)>,
    rows: Vec<EguiKeybindRowGeometry>,
}

#[cfg(test)]
std::thread_local! {
    static KEYBIND_GEOMETRY_RECORDER: std::cell::RefCell<Option<ActiveGeometryRecording>> =
        const { std::cell::RefCell::new(None) };
}

/// Scoped test-only recorder capturing laid-out card and [`SettingsControlSpec::KeybindCaptureRow`]
/// pixel bounding rectangles during headless `egui` layout verification.
#[cfg(test)]
pub(crate) struct EguiKeybindGeometryRecorder;

#[cfg(test)]
impl Default for EguiKeybindGeometryRecorder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
impl EguiKeybindGeometryRecorder {
    pub fn new() -> Self {
        KEYBIND_GEOMETRY_RECORDER.with(|cell| {
            *cell.borrow_mut() = Some(ActiveGeometryRecording::default());
        });
        Self
    }

    pub fn take_rows(&self) -> Vec<EguiKeybindRowGeometry> {
        KEYBIND_GEOMETRY_RECORDER.with(|cell| {
            cell.borrow_mut()
                .as_mut()
                .map(|r| std::mem::take(&mut r.rows))
                .unwrap_or_default()
        })
    }

    pub fn take_cards(&self) -> Vec<(String, egui::Rect)> {
        KEYBIND_GEOMETRY_RECORDER.with(|cell| {
            cell.borrow_mut()
                .as_mut()
                .map(|r| std::mem::take(&mut r.cards))
                .unwrap_or_default()
        })
    }
}

#[cfg(test)]
impl Drop for EguiKeybindGeometryRecorder {
    fn drop(&mut self) {
        KEYBIND_GEOMETRY_RECORDER.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

fn ui_settings_colored_pill(
    ui: &mut egui::Ui,
    label: &str,
    font_size: f32,
    fill: Color32,
    stroke: Stroke,
    fg: Color32,
) -> egui::Response {
    let pad = egui::vec2(9.0, 4.0);
    let max_text_w = (ui.max_rect().width() - pad.x * 2.0).max(40.0);
    let font_id = egui::FontId::proportional(font_size.max(8.0));
    let galley = ui.fonts_mut(|f| f.layout(label.to_string(), font_id, fg, max_text_w));
    let mut desired_size = (galley.size() + pad * 2.0).ceil();
    desired_size.y = desired_size.y.max(ui.spacing().interact_size.y);
    let (pill_rect, resp) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    if ui.is_rect_visible(pill_rect) {
        ui.painter().rect(
            pill_rect,
            CornerRadius::same(4),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        let text_pos = egui::pos2(
            pill_rect.min.x + pad.x,
            pill_rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, fg);
    }
    resp
}

/// Renders a subtle themed pill badge that participates natively in `horizontal_wrapped` layouts.
pub fn ui_settings_pill(ui: &mut egui::Ui, label: &str, palette: &AppPalette) -> egui::Response {
    let small_pt = crate::theme::ui_chrome_font_sizes(ui).small;
    ui_settings_colored_pill(
        ui,
        label,
        small_pt,
        palette.bg_input,
        Stroke::new(1.0, palette.border_subtle),
        palette.text_secondary,
    )
}

/// Renders a standard secondary toolbar/settings action button.
pub fn ui_settings_button(ui: &mut egui::Ui, label: &str, palette: &AppPalette) -> egui::Response {
    let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
    let prev_widgets = ui.visuals().widgets.clone();
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = palette.bg_input;
        w.inactive.bg_fill = palette.bg_input;
        w.inactive.bg_stroke = Stroke::new(1.0, palette.border_color);
        w.inactive.fg_stroke.color = palette.text_primary;
        w.hovered.weak_bg_fill = palette.bg_card_hover;
        w.hovered.bg_fill = palette.bg_card_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, palette.accent);
        w.hovered.fg_stroke.color = palette.text_primary;
        w.hovered.expansion = 0.0;
        w.active.weak_bg_fill = palette.bg_card_hover;
        w.active.bg_fill = palette.bg_card_hover;
        w.active.bg_stroke = Stroke::new(1.0, palette.accent);
        w.active.fg_stroke.color = palette.text_primary;
        w.active.expansion = 0.0;
    }
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt))
        .wrap_mode(egui::TextWrapMode::Extend)
        .corner_radius(CornerRadius::same(4));
    let resp = crate::toolbar::add_styled_control_button(ui, btn, true, 0.0, ctrl_pt);
    ui.visuals_mut().widgets = prev_widgets;
    resp
}

/// Renders a toggleable primary/segmented action button.
pub fn ui_settings_toggle_button(
    ui: &mut egui::Ui,
    label: &str,
    is_active: bool,
    palette: &AppPalette,
) -> egui::Response {
    let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
    let prev_widgets = ui.visuals().widgets.clone();
    {
        let w = &mut ui.visuals_mut().widgets;
        if is_active {
            let idle_fg = contrast_text_on_color(palette, palette.accent);
            let hov_fg = contrast_text_on_color(palette, palette.accent_hover);
            w.inactive.weak_bg_fill = palette.accent;
            w.inactive.bg_fill = palette.accent;
            w.inactive.bg_stroke = Stroke::new(1.0, palette.accent);
            w.inactive.fg_stroke.color = idle_fg;
            w.hovered.weak_bg_fill = palette.accent_hover;
            w.hovered.bg_fill = palette.accent_hover;
            w.hovered.bg_stroke = Stroke::new(1.0, palette.accent_hover);
            w.hovered.fg_stroke.color = hov_fg;
            w.hovered.expansion = 0.0;
            w.active.weak_bg_fill = palette.accent_hover;
            w.active.bg_fill = palette.accent_hover;
            w.active.bg_stroke = Stroke::new(1.0, palette.accent_hover);
            w.active.fg_stroke.color = hov_fg;
            w.active.expansion = 0.0;
        } else {
            w.inactive.weak_bg_fill = palette.bg_input;
            w.inactive.bg_fill = palette.bg_input;
            w.inactive.bg_stroke = Stroke::new(1.0, palette.border_color);
            w.inactive.fg_stroke.color = palette.text_secondary;
            w.hovered.weak_bg_fill = palette.bg_card_hover;
            w.hovered.bg_fill = palette.bg_card_hover;
            w.hovered.bg_stroke = Stroke::new(1.0, palette.accent);
            w.hovered.fg_stroke.color = palette.text_primary;
            w.hovered.expansion = 0.0;
            w.active.weak_bg_fill = palette.bg_card_hover;
            w.active.bg_fill = palette.bg_card_hover;
            w.active.bg_stroke = Stroke::new(1.0, palette.accent);
            w.active.fg_stroke.color = palette.text_primary;
            w.active.expansion = 0.0;
        }
    }
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt))
        .wrap_mode(egui::TextWrapMode::Extend)
        .corner_radius(CornerRadius::same(4));
    let resp = crate::toolbar::add_styled_control_button(ui, btn, true, 0.0, ctrl_pt);
    ui.visuals_mut().widgets = prev_widgets;
    resp
}

/// Renders a destructive/danger action button styled with `palette.danger` / `palette.danger_hover`.
pub fn ui_settings_danger_button(
    ui: &mut egui::Ui,
    label: &str,
    palette: &AppPalette,
) -> egui::Response {
    let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
    let prev_widgets = ui.visuals().widgets.clone();
    {
        let w = &mut ui.visuals_mut().widgets;
        let idle_fg = contrast_text_on_color(palette, palette.danger);
        let hover_fg = contrast_text_on_color(palette, palette.danger_hover);
        w.inactive.weak_bg_fill = palette.danger;
        w.inactive.bg_fill = palette.danger;
        w.inactive.bg_stroke = Stroke::new(1.0, palette.danger);
        w.inactive.fg_stroke.color = idle_fg;
        w.hovered.weak_bg_fill = palette.danger_hover;
        w.hovered.bg_fill = palette.danger_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, palette.danger_hover);
        w.hovered.fg_stroke.color = hover_fg;
        w.hovered.expansion = 0.0;
        w.active.weak_bg_fill = palette.danger_hover;
        w.active.bg_fill = palette.danger_hover;
        w.active.bg_stroke = Stroke::new(1.0, palette.danger_hover);
        w.active.fg_stroke.color = hover_fg;
        w.active.expansion = 0.0;
    }
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt))
        .wrap_mode(egui::TextWrapMode::Extend)
        .corner_radius(CornerRadius::same(4));
    let resp = crate::toolbar::add_styled_control_button(ui, btn, true, 0.0, ctrl_pt);
    ui.visuals_mut().widgets = prev_widgets;
    resp
}

/// Canonical compact padding for `SettingsButtonKind::Chip` reset/status chips.
const SETTINGS_CHIP_PAD: egui::Vec2 = egui::vec2(6.0, 3.0);

/// Renders a compact subtle reset chip button.
pub fn ui_settings_reset_chip(
    ui: &mut egui::Ui,
    label: &str,
    palette: &AppPalette,
) -> egui::Response {
    let small_pt = crate::theme::ui_chrome_font_sizes(ui).small;
    let prev_widgets = ui.visuals().widgets.clone();
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = palette.bg_input;
        w.inactive.bg_fill = palette.bg_input;
        w.inactive.bg_stroke = Stroke::new(1.0, palette.border_subtle);
        w.inactive.fg_stroke.color = palette.text_muted;
        w.hovered.weak_bg_fill = palette.bg_card_hover;
        w.hovered.bg_fill = palette.bg_card_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, palette.accent);
        w.hovered.fg_stroke.color = palette.text_primary;
        w.hovered.expansion = 0.0;
        w.active.weak_bg_fill = palette.bg_card_hover;
        w.active.bg_fill = palette.bg_card_hover;
        w.active.bg_stroke = Stroke::new(1.0, palette.accent);
        w.active.fg_stroke.color = palette.text_primary;
        w.active.expansion = 0.0;
    }
    let prev_pad = ui.spacing().button_padding;
    ui.spacing_mut().button_padding = SETTINGS_CHIP_PAD;
    let resp = ui.add(
        egui::Button::new(RichText::new(label).size(small_pt))
            .wrap_mode(egui::TextWrapMode::Extend)
            .corner_radius(CornerRadius::same(4)),
    );
    ui.spacing_mut().button_padding = prev_pad;
    ui.visuals_mut().widgets = prev_widgets;
    resp
}

/// Renders a disabled non-interactive chip matching [`ui_settings_reset_chip`] geometry.
pub fn ui_settings_disabled_chip(ui: &mut egui::Ui, label: &str, palette: &AppPalette) {
    let small_pt = crate::theme::ui_chrome_font_sizes(ui).small;
    let prev_pad = ui.spacing().button_padding;
    ui.spacing_mut().button_padding = SETTINGS_CHIP_PAD;
    let btn = egui::Button::new(RichText::new(label).size(small_pt).color(palette.text_muted))
        .wrap_mode(egui::TextWrapMode::Extend)
        .fill(palette.bg_input)
        .stroke(Stroke::new(1.0, palette.border_subtle))
        .corner_radius(CornerRadius::same(4));
    ui.add_enabled(false, btn);
    ui.spacing_mut().button_padding = prev_pad;
}

/// Renders a disabled non-interactive button.
pub fn ui_settings_disabled_button(ui: &mut egui::Ui, label: &str, palette: &AppPalette) {
    let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(palette.text_muted))
        .wrap_mode(egui::TextWrapMode::Extend)
        .fill(palette.bg_input)
        .stroke(Stroke::new(1.0, palette.border_subtle))
        .corner_radius(CornerRadius::same(4));
    let _ = crate::toolbar::add_styled_control_button(ui, btn, false, 0.0, ctrl_pt);
}

/// Renders a themed settings card (`bg_card`, `1px` `border_color`, `6px` radius, `16px` padding)
/// with a locked [`SETTINGS_CARD_HEADER_HEIGHT`] header row so cards with and without `"Reset Section"`
/// never shift vertically.
pub fn ui_settings_card<R>(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: Option<&str>,
    reset_label: Option<&str>,
    palette: &AppPalette,
    add_body: impl FnOnce(&mut egui::Ui) -> R,
) -> (bool, R) {
    let p = *palette;
    let sz = crate::theme::ui_chrome_font_sizes(ui);
    let (small_pt, title_pt) = (sz.small, sz.title);
    let mut reset_clicked = false;
    let frame_out = Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border_color))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let (hdr_rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), SETTINGS_CARD_HEADER_HEIGHT),
                egui::Sense::hover(),
            );
            let mut hdr_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(hdr_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            hdr_ui.label(
                RichText::new(title)
                    .size(title_pt)
                    .strong()
                    .color(p.text_primary),
            );
            if let Some(rst_lbl) = reset_label {
                hdr_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui_settings_reset_chip(ui, rst_lbl, &p).clicked() {
                        reset_clicked = true;
                    }
                });
            }
            if let Some(sub) = subtitle
                && !sub.is_empty()
            {
                ui.add_space(2.0);
                ui.label(RichText::new(sub).size(small_pt).color(p.text_muted));
            }
            ui.add_space(10.0);
            add_body(ui)
        });
    #[cfg(test)]
    KEYBIND_GEOMETRY_RECORDER.with(|cell| {
        if let Some(ref mut rec) = *cell.borrow_mut() {
            rec.cards.push((title.to_string(), frame_out.response.rect));
        }
    });
    (reset_clicked, frame_out.inner)
}

/// Renders a responsive label + control row using [`SETTINGS_ROW_STACK_BREAKPOINT`].
pub fn ui_settings_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    description: Option<&str>,
    detail_width: f32,
    palette: &AppPalette,
    add_control: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui_settings_row_inner(ui, label, description, detail_width, false, palette, add_control)
}

fn ui_settings_row_inner<R>(
    ui: &mut egui::Ui,
    label: &str,
    description: Option<&str>,
    detail_width: f32,
    force_stack: bool,
    palette: &AppPalette,
    add_control: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let p = *palette;
    let sz = crate::theme::ui_chrome_font_sizes(ui);
    let (body_pt, small_pt) = (sz.body, sz.small);
    if force_stack || detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
        ui.vertical(|ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(label).size(body_pt).color(p.text_primary));
            if let Some(desc) = description
                && !desc.is_empty()
            {
                ui.label(RichText::new(desc).size(small_pt).color(p.text_muted));
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                add_control(ui)
            })
            .inner
        })
        .inner
    } else {
        ui.horizontal(|ui| {
            let avail = ui.available_width();
            let min_left = (avail * 0.45).max(140.0);
            let max_left = (avail - 220.0).max(min_left);
            ui.vertical(|ui| {
                ui.set_min_width(min_left);
                ui.set_max_width(max_left);
                ui.label(RichText::new(label).size(body_pt).color(p.text_primary));
                if let Some(desc) = description
                    && !desc.is_empty()
                {
                    ui.label(RichText::new(desc).size(small_pt).color(p.text_muted));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    add_control(ui)
                })
                .inner
            })
            .inner
        })
        .inner
    }
}

/// Renders a boolean checkbox setting row.
pub fn ui_settings_toggle_row(
    ui: &mut egui::Ui,
    label: &str,
    description: Option<&str>,
    is_checked: bool,
    detail_width: f32,
    palette: &AppPalette,
) -> Option<bool> {
    ui_settings_toggle_row_enabled(
        ui,
        label,
        description,
        is_checked,
        true,
        detail_width,
        palette,
    )
}

/// Renders a boolean checkbox setting row with explicit `enabled` interactivity state.
pub fn ui_settings_toggle_row_enabled(
    ui: &mut egui::Ui,
    label: &str,
    description: Option<&str>,
    is_checked: bool,
    enabled: bool,
    detail_width: f32,
    palette: &AppPalette,
) -> Option<bool> {
    let mut val = is_checked;
    let state_label = if val { "Enabled" } else { "Disabled" };
    let changed = ui_settings_row(ui, label, description, detail_width, palette, |ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(88.0, 20.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add_enabled(
                    enabled,
                    egui::Checkbox::new(&mut val, RichText::new(state_label).size(12.0)),
                )
                .changed()
            },
        )
        .inner
    });
    (enabled && changed).then_some(val)
}

/// Outcome of rendering [`ui_settings_path_row_controls`].
#[derive(Debug, Default)]
pub struct PathRowInteraction {
    pub edited_draft: Option<String>,
    pub save_clicked: bool,
    pub browse_clicked: bool,
    pub open_folder_clicked: bool,
    pub reset_clicked: bool,
}

/// Shared filesystem path editor row (`Browse…`, optional `Save`, `Open Folder`, and `Reset`).
#[allow(clippy::too_many_arguments)]
pub fn ui_settings_path_row_controls(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    description: Option<&str>,
    placeholder: &str,
    draft_value: &str,
    active_value: &str,
    show_active_caption: bool,
    has_save: bool,
    always_enable_save: bool,
    has_browse: bool,
    has_open_folder: bool,
    has_reset: bool,
    palette: &AppPalette,
) -> PathRowInteraction {
    let p = *palette;
    let mut out = PathRowInteraction::default();
    let trimmed_draft = draft_value.trim();
    let is_dirty = trimmed_draft != active_value;
    let can_save = (!trimmed_draft.is_empty() && is_dirty) || always_enable_save;

    let header_label = if is_dirty {
        format!("{label} •")
    } else {
        label.to_string()
    };
    let header_color = if is_dirty { p.accent } else { p.text_primary };

    ui.vertical(|ui| {
        ui.label(RichText::new(header_label).size(13.0).color(header_color));
        if let Some(desc) = description
            && !desc.is_empty()
        {
            ui.label(RichText::new(desc).size(11.0).color(p.text_muted));
        }
        ui.add_space(3.0);

        let mut buf = draft_value.to_string();
        let te_resp = ui.add(
            egui::TextEdit::singleline(&mut buf)
                .id_salt(("scry_path_input", id_salt))
                .hint_text(placeholder)
                .desired_width(f32::INFINITY),
        );
        if te_resp.changed() {
            out.edited_draft = Some(buf);
        }
        if has_save
            && can_save
            && te_resp.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
        {
            out.save_clicked = true;
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if has_save {
                if can_save {
                    if ui_settings_toggle_button(ui, "Save", is_dirty, &p).clicked() {
                        out.save_clicked = true;
                    }
                } else {
                    ui_settings_disabled_button(ui, "Save", &p);
                }
            }
            if has_browse && ui_settings_button(ui, "Browse…", &p).clicked() {
                out.browse_clicked = true;
            }
            if has_open_folder && ui_settings_button(ui, "Open Folder", &p).clicked() {
                out.open_folder_clicked = true;
            }
            if has_reset && ui_settings_button(ui, "Reset", &p).clicked() {
                out.reset_clicked = true;
            }
        });

        if is_dirty || show_active_caption {
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!("Active: {active_value}"))
                    .size(11.0)
                    .color(p.text_muted),
            );
        }
    });

    out
}

/// Renders either standalone `SettingsWindow` (`from_window == true`) or `scry://settings` (`SettingsTab`).
pub fn ui_settings_surface(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    active_section: &str,
    from_window: bool,
    palette: &AppPalette,
) {
    let p = *palette;
    let is_standalone = shell.core.settings().profile().is_standalone;
    let summaries = shell
        .core
        .router()
        .settings_summaries(shell.core.settings(), is_standalone);

    let resolved_section = resolve_effective_section(active_section, is_standalone, &summaries);
    let active_plugin: Option<(String, String)> = resolved_section
        .split_once(':')
        .and_then(|(pid, _)| summaries.iter().find(|s| s.plugin_id == pid))
        .map(|s| (s.plugin_id.clone(), s.plugin_name.clone()));

    let surface_w = ui.available_width().max(260.0);
    let use_top_nav = surface_w < SETTINGS_TOP_NAV_BREAKPOINT;

    let mut shell_msgs: Vec<ShellSettingsMessage> = Vec::new();
    let mut shell_dialogs: Vec<scry_runtime::FileDialogRequest<ShellSettingsMessage>> = Vec::new();
    let mut plugin_msgs = Vec::new();
    let mut plugin_dialogs = Vec::new();
    let mut search_msgs: Vec<scry_runtime::SettingsSearchAction> = Vec::new();
    let mut search_dialogs: Vec<
        scry_runtime::FileDialogRequest<scry_runtime::SettingsSearchAction>,
    > = Vec::new();

    let search_state = shell.core.settings().search_state(from_window).clone();
    let search_results_active = search_state.is_showing_results();

    // 1. Top Toolbar
    egui::Panel::top(egui::Id::unique(("scry_settings_toolbar", from_window)))
        .frame(
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .inner_margin(Margin::symmetric(12, 8)),
        )
        .show(ui, |tb_ui| {
            tb_ui.horizontal(|ui| {
                crate::icons::egui_icon(ui, scry_core::IconId::Gear, 14.0, p.text_primary);
                ui.label(
                    RichText::new("Settings")
                        .size(14.0)
                        .strong()
                        .color(p.text_primary),
                );
                let header_pill = if search_results_active {
                    "Search".to_string()
                } else {
                    active_section_title(&resolved_section, &summaries)
                };
                ui_settings_pill(ui, &header_pill, &p);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if from_window
                        && crate::icons::egui_toolbar_icon_label_button(
                            ui,
                            scry_core::IconId::Xmark,
                            "Close",
                            &p,
                        )
                        .clicked()
                    {
                        shell_msgs.push(ShellSettingsMessage::CloseSettingsWindow);
                    }
                    if ui_settings_button(ui, "Reset All…", &p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::RequestResetAllSettings);
                    }
                    if let Some((ref pid, ref pname)) = active_plugin
                        && ui_settings_button(ui, &format!("Reset {pname}…"), &p).clicked()
                    {
                        shell_msgs.push(ShellSettingsMessage::RequestResetPluginSettings {
                            plugin_id: pid.clone(),
                            plugin_name: pname.clone(),
                        });
                    }
                    let clear_ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
                    let clear_slot_h = crate::toolbar::toolbar_button_min_height(clear_ctrl_pt);
                    let clear_slot_w = (clear_ctrl_pt + 16.0).max(28.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(clear_slot_w, clear_slot_h),
                        Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            if !search_state.query.is_empty()
                                && crate::icons::egui_toolbar_icon_button(
                                    ui,
                                    scry_core::IconId::Xmark,
                                    (clear_ctrl_pt * 0.95).max(10.0),
                                    &p,
                                    None,
                                    "Clear Search",
                                )
                                .clicked()
                            {
                                shell_msgs.push(ShellSettingsMessage::ClearSettingsSearch);
                            }
                        },
                    );
                    let mut search_draft = search_state.query.clone();
                    let search_w = if use_top_nav { 140.0 } else { 190.0 };
                    let search_id = egui::Id::unique(("scry_settings_search_input", from_window));
                    let search_resp = ui.add(
                        egui::TextEdit::singleline(&mut search_draft)
                            .id(search_id)
                            .hint_text("Search settings…")
                            .desired_width(search_w),
                    );
                    if shell.pending_focus_settings_search == Some(from_window) {
                        shell.pending_focus_settings_search = None;
                        search_resp.request_focus();
                        if let Some(mut state) =
                            egui::TextEdit::load_state(ui.ctx(), search_resp.id)
                        {
                            let end = egui::text::CCursor::new(search_draft.chars().count());
                            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                end,
                            )));
                            state.store(ui.ctx(), search_resp.id);
                        }
                    }
                    if search_resp.changed() {
                        shell_msgs.push(ShellSettingsMessage::SetSettingsSearchQuery(search_draft));
                    } else if search_resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        shell_msgs.push(ShellSettingsMessage::ShowSettingsSearchResults);
                    }
                });
            });
        });

    // 2. Persistent Fixed-Height Bottom Status Footer
    egui::Panel::bottom(egui::Id::unique(("scry_settings_status_footer", from_window)))
        .exact_size(SETTINGS_STATUS_FOOTER_HEIGHT)
        .frame(
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .inner_margin(Margin::symmetric(14, 4)),
        )
        .show(ui, |foot_ui| {
            if let Some(st) = shell.core.settings().status() {
                let (icon_id, col) = match st {
                    SettingsStatus::Success(_) => (scry_core::IconId::Check, p.accent_green),
                    SettingsStatus::Error(_) => (scry_core::IconId::TriangleExclamation, p.danger),
                };
                foot_ui.horizontal(|ui| {
                    crate::icons::egui_icon_label(ui, icon_id, 12.0, col, st.message(), 12.0, col);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if crate::icons::egui_ghost_icon_button(
                            ui,
                            scry_core::IconId::Xmark,
                            11.0,
                            &p,
                            None,
                            "Dismiss",
                        )
                        .clicked()
                        {
                            shell_msgs.push(ShellSettingsMessage::DismissSettingsStatus);
                        }
                    });
                });
            } else {
                foot_ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("Changes are saved automatically.")
                            .size(11.0)
                            .color(p.text_muted),
                    );
                });
            }
        });

    // 3. Optional Inline Two-Step Reset Confirmation Banner (`AllSettings` / `PluginSettings` / `AllKeybindings`)
    match shell.core.settings().pending_reset().cloned() {
        Some(PendingSettingsReset::AllSettings) => {
            egui::Panel::top(egui::Id::unique(("scry_settings_reset_banner", from_window)))
                .frame(
                    Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0, p.danger))
                        .inner_margin(Margin::symmetric(14, 8)),
                )
                .show(ui, |b_ui| {
                    ui_inline_confirm_banner(
                        b_ui,
                        "Reset all Browser Shell and plugin settings to factory defaults? Cookies, open tabs, and local archives are preserved.",
                        "Confirm Reset All",
                        &p,
                        &mut shell_msgs,
                    );
                });
        }
        Some(PendingSettingsReset::PluginSettings { plugin_name, .. }) => {
            egui::Panel::top(egui::Id::unique(("scry_settings_reset_banner", from_window)))
                .frame(
                    Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0, p.danger))
                        .inner_margin(Margin::symmetric(14, 8)),
                )
                .show(ui, |b_ui| {
                    ui_inline_confirm_banner(
                        b_ui,
                        &format!(
                            "Reset {plugin_name} settings, keybindings, and theme override to factory defaults? Cookies, open tabs, and local archives are preserved."
                        ),
                        "Confirm Plugin Reset",
                        &p,
                        &mut shell_msgs,
                    );
                });
        }
        // Note: `PendingSettingsReset::AllKeybindings` renders inline inside Card #0 of Keybindings
        // so that only a single confirmation banner ever appears (matching `scry-iced`).
        Some(PendingSettingsReset::AllKeybindings) | None => {}
    }

    // 4. Responsive Navigation (`< 680px` top wrapping bar vs `>= 680px` `210px` left rail)
    if use_top_nav {
        egui::Panel::top(egui::Id::unique(("scry_settings_top_nav", from_window)))
            .frame(
                Frame::NONE
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .inner_margin(Margin::symmetric(12, 8)),
            )
            .show(ui, |nav_ui| {
                ui_top_nav_bar(
                    nav_ui,
                    &resolved_section,
                    is_standalone,
                    &summaries,
                    &p,
                    &mut shell_msgs,
                );
            });
    } else {
        egui::Panel::left(egui::Id::unique(("scry_settings_left_nav", from_window)))
            .resizable(false)
            .exact_size(210.0)
            .frame(
                Frame::NONE
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .inner_margin(Margin::same(12)),
            )
            .show(ui, |nav_ui| {
                crate::scroll_ops::with_solid_vertical_scrollbar(nav_ui, |nav_ui| {
                    ScrollArea::vertical()
                        .id_salt(("scry_settings_nav_scroll", from_window))
                        .auto_shrink([false, false])
                        .show(nav_ui, |nav_ui| {
                            ui_left_rail_nav(
                                nav_ui,
                                &resolved_section,
                                is_standalone,
                                &summaries,
                                &p,
                                &mut shell_msgs,
                            );
                        });
                });
            });
    }

    // 5. Detail Content Pane
    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(p.bg_base).inner_margin(Margin::ZERO))
        .show(ui, |body_ui| {
            let detail_width = (body_ui.available_width() - 40.0).max(220.0);
            ScrollArea::vertical()
                .id_salt((
                    "scry_settings_body",
                    from_window,
                    search_results_active,
                    &resolved_section,
                ))
                .auto_shrink([false, false])
                .show(body_ui, |ui| {
                    Frame::NONE
                        .inner_margin(Margin::same(20))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if search_results_active {
                                let results = shell.core.settings().search_settings(
                                    &search_state.query,
                                    shell.core.router(),
                                );
                                render_egui_search_results(
                                    ui,
                                    &results,
                                    detail_width,
                                    &p,
                                    &mut shell_msgs,
                                    &mut search_msgs,
                                    &mut search_dialogs,
                                );
                            } else {
                                if search_state.has_query() {
                                    Frame::NONE
                                        .fill(p.bg_card)
                                        .stroke(Stroke::new(1.0, p.accent))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::symmetric(12, 8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                if crate::icons::egui_toolbar_icon_label_button(
                                                    ui,
                                                    scry_core::IconId::ArrowLeft,
                                                    "Back to search results",
                                                    &p,
                                                )
                                                .clicked()
                                                {
                                                    shell_msgs.push(
                                                        ShellSettingsMessage::ShowSettingsSearchResults,
                                                    );
                                                }
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Query: \"{}\"",
                                                        search_state.query.trim()
                                                    ))
                                                    .size(12.0)
                                                    .color(p.text_muted),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if ui_settings_button(ui, "Clear", &p)
                                                            .clicked()
                                                        {
                                                            shell_msgs.push(
                                                                ShellSettingsMessage::ClearSettingsSearch,
                                                            );
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                    ui.add_space(12.0);
                                }
                                if let Some(spec) = shell.core.router().plugin_settings_section_spec(
                                    &resolved_section,
                                    shell.core.settings(),
                                    is_standalone,
                                ) {
                                    render_settings_section_spec(
                                        ui,
                                        &spec,
                                        detail_width,
                                        &p,
                                        &mut plugin_msgs,
                                        &mut plugin_dialogs,
                                    );
                                } else {
                                    let global_spec = shell
                                        .core
                                        .settings()
                                        .global_section_spec(&resolved_section, shell.core.router());
                                    render_settings_section_spec(
                                        ui,
                                        &global_spec,
                                        detail_width,
                                        &p,
                                        &mut shell_msgs,
                                        &mut shell_dialogs,
                                    );
                                }
                            }
                        });
                });
        });

    for act in search_msgs {
        match act {
            scry_runtime::SettingsSearchAction::Shell(smsg) => shell_msgs.push(smsg),
            scry_runtime::SettingsSearchAction::Plugin(rmsg) => plugin_msgs.push(rmsg),
        }
    }
    for msg in shell_msgs {
        shell.apply_settings_event(SettingsEvent::ui(msg, from_window));
    }
    for dlg in shell_dialogs {
        shell.trigger_shell_settings_file_dialog(dlg, from_window);
    }
    for dlg in search_dialogs {
        shell.trigger_search_settings_file_dialog(dlg, from_window);
    }
    for rmsg in plugin_msgs {
        let _ = shell.dispatch_shell(scry_runtime::ShellAction::PluginMessage(rmsg));
    }
    for dlg in plugin_dialogs {
        shell.trigger_plugin_file_dialog(dlg);
    }
}

fn render_egui_search_results(
    ui: &mut egui::Ui,
    results: &scry_runtime::SettingsSearchResults,
    detail_width: f32,
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
    search_msgs: &mut Vec<scry_runtime::SettingsSearchAction>,
    search_dialogs: &mut Vec<scry_runtime::FileDialogRequest<scry_runtime::SettingsSearchAction>>,
) {
    let query_trimmed = results.query.trim();
    if results.is_empty() {
        Frame::NONE
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(format!("No settings match \"{query_trimmed}\"."))
                        .size(14.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Try a shorter or different keyword, or clear the search to browse sections.",
                    )
                    .size(12.0)
                    .color(p.text_muted),
                );
                ui.add_space(8.0);
                if ui_settings_button(ui, "Clear search", p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::ClearSettingsSearch);
                }
            });
        return;
    }

    Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(results.summary_label())
                        .size(12.0)
                        .color(p.text_secondary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui_settings_button(ui, "Clear", p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::ClearSettingsSearch);
                    }
                });
            });
        });

    for group in &results.groups {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&group.section_title)
                    .size(14.0)
                    .strong()
                    .color(p.text_primary),
            );
            ui_settings_pill(ui, &group.match_count_label(), p);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui_settings_button(ui, &format!("Open {} →", group.section_title), p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::SelectSection(
                        group.section_id.clone(),
                    ));
                }
            });
        });
        ui.add_space(6.0);
        ui.push_id(&group.section_id, |ui| {
            render_settings_section_spec(
                ui,
                &group.spec,
                detail_width,
                p,
                search_msgs,
                search_dialogs,
            );
        });
    }
}

/// Renders a [`scry_runtime::SettingsBadgeSpec`] pill styled according to [`scry_runtime::SettingsTone`].
pub fn ui_settings_badge_spec(
    ui: &mut egui::Ui,
    badge: &scry_runtime::SettingsBadgeSpec,
    palette: &AppPalette,
) {
    let resp = if badge.tone == SettingsTone::Muted && badge.icon.is_none() {
        ui_settings_pill(ui, &badge.label, palette)
    } else {
        let small_pt = crate::theme::ui_chrome_font_sizes(ui).small;
        let color = match badge.tone {
            SettingsTone::Success => palette.accent_green,
            SettingsTone::Warning => palette.accent_orange,
            SettingsTone::Danger => palette.danger,
            SettingsTone::Info => palette.accent,
            SettingsTone::Muted => palette.text_muted,
        };
        let border_col = if badge.tone == SettingsTone::Muted {
            palette.border_subtle
        } else {
            color
        };
        if let Some(icon_id) = badge.icon {
            Frame::NONE
                .fill(palette.bg_input)
                .stroke(Stroke::new(1.0, border_col))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        crate::icons::egui_icon(ui, icon_id, 10.5, color);
                        ui.label(RichText::new(&badge.label).size(small_pt).color(color));
                    });
                })
                .response
        } else {
            ui_settings_colored_pill(
                ui,
                &badge.label,
                small_pt,
                palette.bg_input,
                Stroke::new(1.0, border_col),
                color,
            )
        }
    };
    if let Some(ref tip) = badge.tooltip
        && !tip.is_empty()
    {
        resp.on_hover_text(tip);
    }
}

fn ui_compact_collision_pill(
    ui: &mut egui::Ui,
    badge: &scry_runtime::SettingsBadgeSpec,
    p: &AppPalette,
) {
    let color = p.accent_orange;
    let pad = egui::vec2(6.0, 2.0);
    let font_id = egui::FontId::proportional(11.0);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(badge.label.clone(), font_id, color));
    let icon_w = if badge.icon.is_some() { 14.0 } else { 0.0 };
    let desired = egui::vec2(
        (icon_w + galley.size().x + pad.x * 2.0).ceil(),
        22.0_f32.max((galley.size().y + pad.y * 2.0).ceil()),
    );
    let (pill_rect, resp) = ui.allocate_exact_size(desired, egui::Sense::hover());
    if ui.is_rect_visible(pill_rect) {
        ui.painter().rect(
            pill_rect,
            CornerRadius::same(4),
            p.bg_input,
            Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );
        let mut cursor_x = pill_rect.min.x + pad.x;
        if let Some(icon_id) = badge.icon {
            let icon_rect = egui::Rect::from_center_size(
                egui::pos2(cursor_x + 5.0, pill_rect.center().y),
                egui::vec2(10.0, 10.0),
            );
            crate::icons::paint_icon(ui, icon_rect, icon_id, color);
            cursor_x += 14.0;
        }
        let text_pos = egui::pos2(cursor_x, pill_rect.center().y - galley.size().y * 0.5);
        ui.painter().galley(text_pos, galley, color);
    }
    let tip = badge.tooltip.as_deref().unwrap_or(&badge.label);
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
}

fn ui_put_fixed_keybind_button(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    label: &str,
    is_primary_active: bool,
    enabled: bool,
    p: &AppPalette,
) -> (egui::Response, bool) {
    let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
    let mut btn_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
    );
    if !enabled {
        btn_ui.disable();
    }
    let prev_widgets = btn_ui.visuals().widgets.clone();
    {
        let w = &mut btn_ui.visuals_mut().widgets;
        if !enabled {
            w.noninteractive.weak_bg_fill = p.bg_surface;
            w.noninteractive.bg_fill = p.bg_surface;
            w.noninteractive.bg_stroke = Stroke::new(1.0, p.border_subtle);
            w.noninteractive.fg_stroke.color = p.text_muted;
            w.inactive.weak_bg_fill = p.bg_surface;
            w.inactive.bg_fill = p.bg_surface;
            w.inactive.bg_stroke = Stroke::new(1.0, p.border_subtle);
            w.inactive.fg_stroke.color = p.text_muted;
        } else if is_primary_active {
            let idle_fg = contrast_text_on_color(p, p.accent);
            let hov_fg = contrast_text_on_color(p, p.accent_hover);
            w.inactive.weak_bg_fill = p.accent;
            w.inactive.bg_fill = p.accent;
            w.inactive.bg_stroke = Stroke::new(1.0, p.accent);
            w.inactive.fg_stroke.color = idle_fg;
            w.hovered.weak_bg_fill = p.accent_hover;
            w.hovered.bg_fill = p.accent_hover;
            w.hovered.bg_stroke = Stroke::new(1.0, p.accent_hover);
            w.hovered.fg_stroke.color = hov_fg;
            w.hovered.expansion = 0.0;
            w.active.weak_bg_fill = p.accent_hover;
            w.active.bg_fill = p.accent_hover;
            w.active.bg_stroke = Stroke::new(1.0, p.accent_hover);
            w.active.fg_stroke.color = hov_fg;
            w.active.expansion = 0.0;
        } else {
            w.inactive.weak_bg_fill = p.bg_input;
            w.inactive.bg_fill = p.bg_input;
            w.inactive.bg_stroke = Stroke::new(1.0, p.border_color);
            w.inactive.fg_stroke.color = p.text_primary;
            w.hovered.weak_bg_fill = p.bg_card_hover;
            w.hovered.bg_fill = p.bg_card_hover;
            w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
            w.hovered.fg_stroke.color = p.text_primary;
            w.hovered.expansion = 0.0;
            w.active.weak_bg_fill = p.bg_card_hover;
            w.active.bg_fill = p.bg_card_hover;
            w.active.bg_stroke = Stroke::new(1.0, p.accent);
            w.active.fg_stroke.color = p.text_primary;
            w.active.expansion = 0.0;
        }
    }
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt))
        .corner_radius(CornerRadius::same(4))
        .min_size(rect.size());
    let resp = btn_ui.add_sized(rect.size(), btn);
    btn_ui.visuals_mut().widgets = prev_widgets;
    let clicked = enabled && resp.clicked();
    (resp, clicked)
}

/// Renders a [`scry_runtime::SettingsButtonSpec<M>`] and pushes its message onto `out_msgs` when clicked.
pub fn ui_settings_button_spec<M: Clone>(
    ui: &mut egui::Ui,
    btn: &scry_runtime::SettingsButtonSpec<M>,
    palette: &AppPalette,
    out_msgs: &mut Vec<M>,
) {
    use scry_runtime::SettingsButtonKind;
    let sz = crate::theme::ui_chrome_font_sizes(ui);
    let (ctrl_pt, small_pt) = (sz.control, sz.small);
    let Some(ref msg) = btn.on_press else {
        if let Some(icon_id) = btn.icon {
            if btn.label.is_empty() {
                let mut style = crate::icons::IconButtonStyle::toolbar_disabled(palette);
                let (icon_px, min_h) = if btn.kind == SettingsButtonKind::Chip {
                    style.pad = SETTINGS_CHIP_PAD;
                    (small_pt.max(8.0), 0.0)
                } else {
                    (
                        (ctrl_pt * 0.95).max(10.0),
                        crate::toolbar::toolbar_button_min_height(ctrl_pt),
                    )
                };
                crate::icons::egui_icon_button_sized(ui, icon_id, icon_px, min_h, false, &style);
            } else if btn.kind == SettingsButtonKind::Chip {
                let mut chip_style = crate::icons::IconButtonStyle::toolbar_disabled(palette);
                chip_style.pad = SETTINGS_CHIP_PAD;
                crate::icons::egui_compact_icon_label_pill_enabled(
                    ui,
                    icon_id,
                    &btn.label,
                    small_pt,
                    false,
                    &chip_style,
                );
            } else {
                crate::icons::egui_toolbar_icon_label_button_sized(
                    ui,
                    icon_id,
                    &btn.label,
                    0.0,
                    ctrl_pt,
                    false,
                    &crate::icons::IconButtonStyle::toolbar_disabled(palette),
                );
            }
        } else if btn.kind == SettingsButtonKind::Chip {
            ui_settings_disabled_chip(ui, &btn.label, palette);
        } else {
            ui_settings_disabled_button(ui, &btn.label, palette);
        }
        return;
    };
    let resp = if let Some(icon_id) = btn.icon {
        if btn.label.is_empty() {
            match btn.kind {
                SettingsButtonKind::Chip => {
                    let mut chip_style = crate::icons::IconButtonStyle::toolbar(palette, false);
                    chip_style.pad = SETTINGS_CHIP_PAD;
                    crate::icons::egui_icon_button_sized(
                        ui,
                        icon_id,
                        small_pt.max(8.0),
                        0.0,
                        true,
                        &chip_style,
                    )
                }
                SettingsButtonKind::Danger => {
                    let style = crate::icons::IconButtonStyle::danger(palette);
                    crate::icons::egui_icon_button_sized(
                        ui,
                        icon_id,
                        (ctrl_pt * 0.95).max(10.0),
                        crate::toolbar::toolbar_button_min_height(ctrl_pt),
                        true,
                        &style,
                    )
                }
                SettingsButtonKind::Primary | SettingsButtonKind::Secondary => {
                    let style = crate::icons::IconButtonStyle::toolbar(palette, btn.is_active);
                    crate::icons::egui_icon_button_sized(
                        ui,
                        icon_id,
                        (ctrl_pt * 0.95).max(10.0),
                        crate::toolbar::toolbar_button_min_height(ctrl_pt),
                        true,
                        &style,
                    )
                }
            }
        } else {
            match btn.kind {
                SettingsButtonKind::Chip => {
                    let mut chip_style = crate::icons::IconButtonStyle::toolbar(palette, false);
                    chip_style.pad = SETTINGS_CHIP_PAD;
                    crate::icons::egui_compact_icon_label_pill(
                        ui,
                        icon_id,
                        &btn.label,
                        small_pt,
                        &chip_style,
                    )
                }
                SettingsButtonKind::Danger => crate::icons::egui_toolbar_icon_label_button_sized(
                    ui,
                    icon_id,
                    &btn.label,
                    0.0,
                    ctrl_pt,
                    true,
                    &crate::icons::IconButtonStyle::danger(palette),
                ),
                SettingsButtonKind::Primary | SettingsButtonKind::Secondary => {
                    crate::icons::egui_toolbar_icon_label_button_sized(
                        ui,
                        icon_id,
                        &btn.label,
                        0.0,
                        ctrl_pt,
                        true,
                        &crate::icons::IconButtonStyle::toolbar(palette, btn.is_active),
                    )
                }
            }
        }
    } else {
        match btn.kind {
            SettingsButtonKind::Danger => ui_settings_danger_button(ui, &btn.label, palette),
            SettingsButtonKind::Chip => ui_settings_reset_chip(ui, &btn.label, palette),
            SettingsButtonKind::Primary => {
                ui_settings_toggle_button(ui, &btn.label, btn.is_active, palette)
            }
            SettingsButtonKind::Secondary => {
                if btn.is_active {
                    ui_settings_toggle_button(ui, &btn.label, true, palette)
                } else {
                    ui_settings_button(ui, &btn.label, palette)
                }
            }
        }
    };
    let resp = if let Some(ref tip) = btn.tooltip {
        resp.on_hover_text(tip)
    } else {
        resp
    };
    if resp.clicked() {
        out_msgs.push(msg.clone());
    }
}

/// Renders a complete declarative [`scry_runtime::SettingsSectionSpec<M>`] covering all 13
/// [`SettingsControlSpec<M>`] variants (`Toggle`, `Stepper`, `TextInput`, `InputRow`,
/// `SegmentedChoices`, `PathRow`, `TextArea`, `StatusBadges`, `InfoCallout`, `ButtonRow`,
/// `ColorHexRow`, `SectionHeader`, and `KeybindCaptureRow`).
/// Minimum width for stepper value pills (`"Unlimited"`, `"1200 ms"`, `"100 MiB"`, `"16 levels"`).
const SETTINGS_STEPPER_VALUE_MIN_WIDTH: f32 = 88.0;
/// Fixed slot width reserved for standard `"Reset"` chips so toggling default ↔ custom never shifts controls.
const SETTINGS_RESET_SLOT_WIDTH: f32 = 56.0;

fn ui_settings_reset_slot<M: Clone>(
    ui: &mut egui::Ui,
    reset: &Option<scry_runtime::SettingsButtonSpec<M>>,
    reserve_when_none: bool,
    p: &AppPalette,
    out_msgs: &mut Vec<M>,
) {
    match reset {
        Some(rst) if rst.label == "Reset" => {
            ui.allocate_ui_with_layout(
                egui::vec2(SETTINGS_RESET_SLOT_WIDTH, 22.0),
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    ui_settings_button_spec(ui, rst, p, out_msgs);
                },
            );
        }
        Some(rst) => {
            ui_settings_button_spec(ui, rst, p, out_msgs);
        }
        None if reserve_when_none => {
            ui.add_space(SETTINGS_RESET_SLOT_WIDTH);
        }
        None => {}
    }
}

pub fn render_settings_section_spec<M: Clone>(
    ui: &mut egui::Ui,
    spec: &scry_runtime::SettingsSectionSpec<M>,
    detail_width: f32,
    p: &AppPalette,
    out_msgs: &mut Vec<M>,
    out_dialogs: &mut Vec<scry_runtime::FileDialogRequest<M>>,
) {
    for (card_idx, card) in spec.cards.iter().enumerate() {
        let (rst_clicked, ()) = ui_settings_card(
            ui,
            &card.title,
            card.subtitle.as_deref(),
            card.reset_action.as_ref().map(|(l, _)| l.as_str()),
            p,
            |ui| {
                for (c_idx, ctrl) in card.controls.iter().enumerate() {
                    if c_idx > 0 {
                        let prev_is_kb = matches!(
                            card.controls.get(c_idx - 1),
                            Some(
                                SettingsControlSpec::KeybindCaptureRow { .. }
                                    | SettingsControlSpec::SectionHeader { .. }
                            )
                        );
                        let cur_is_kb =
                            matches!(ctrl, SettingsControlSpec::KeybindCaptureRow { .. });
                        if !(prev_is_kb && cur_is_kb) {
                            ui.add_space(12.0);
                        }
                    }
                    let ctrl_id_salt = (card_idx, c_idx, card.title.as_str());
                    match ctrl {
                        SettingsControlSpec::Toggle {
                            id: _,
                            label,
                            description,
                            value,
                            enabled,
                            on_toggle,
                        } => {
                            if let Some(next_val) = ui_settings_toggle_row_enabled(
                                ui,
                                label,
                                description.as_deref(),
                                *value,
                                *enabled,
                                detail_width,
                                p,
                            ) {
                                out_msgs.push(on_toggle(next_val));
                            }
                        }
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
                            let render_stepper =
                                |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                    let val_w = ((value_display.chars().count() as f32) * 7.2
                                        + 22.0)
                                        .max(SETTINGS_STEPPER_VALUE_MIN_WIDTH);
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(val_w, 22.0),
                                        egui::Layout::centered_and_justified(
                                            egui::Direction::LeftToRight,
                                        ),
                                        |ui| {
                                            ui_settings_pill(ui, value_display, p);
                                        },
                                    );
                                    if let Some(inp) = inline_input {
                                        let mut draft = inp.value.clone();
                                        let resp = ui.add(
                                            egui::TextEdit::singleline(&mut draft)
                                                .id_salt(("scry_stepper_inline", ctrl_id_salt))
                                                .hint_text(&inp.placeholder)
                                                .desired_width(inp.width_px.max(40.0)),
                                        );
                                        if resp.changed() {
                                            out_msgs.push((inp.on_input)(draft));
                                        }
                                        if let Some(ref sub_msg) = inp.on_submit
                                            && resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                        {
                                            out_msgs.push(sub_msg.clone());
                                        }
                                    }
                                    if let Some(dec_msg) = on_decrement {
                                        if ui_settings_button(ui, decrement_label, p).clicked() {
                                            out_msgs.push(dec_msg.clone());
                                        }
                                    } else {
                                        ui_settings_disabled_button(ui, decrement_label, p);
                                    }
                                    if let Some(inc_msg) = on_increment {
                                        if ui_settings_button(ui, increment_label, p).clicked() {
                                            out_msgs.push(inc_msg.clone());
                                        }
                                    } else {
                                        ui_settings_disabled_button(ui, increment_label, p);
                                    }
                                    for chip in extra_chips {
                                        ui_settings_button_spec(ui, chip, p, out_msgs);
                                    }
                                    ui_settings_reset_slot(
                                        ui,
                                        reset,
                                        detail_width >= SETTINGS_ROW_STACK_BREAKPOINT,
                                        p,
                                        out_msgs,
                                    );
                                };

                            if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(label).size(13.0).color(p.text_primary),
                                    );
                                    if let Some(desc) = description.as_deref()
                                        && !desc.is_empty()
                                    {
                                        ui.label(
                                            RichText::new(desc).size(11.0).color(p.text_muted),
                                        );
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| render_stepper(ui, out_msgs));
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    let avail = ui.available_width();
                                    let min_left = (avail * 0.45).max(120.0);
                                    let max_left = (avail - 280.0).max(min_left);
                                    ui.vertical(|ui| {
                                        ui.set_min_width(min_left);
                                        ui.set_max_width(max_left);
                                        ui.label(
                                            RichText::new(label).size(13.0).color(p.text_primary),
                                        );
                                        if let Some(desc) = description.as_deref()
                                            && !desc.is_empty()
                                        {
                                            ui.label(
                                                RichText::new(desc)
                                                    .size(11.0)
                                                    .color(p.text_muted),
                                            );
                                        }
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.horizontal_wrapped(|ui| render_stepper(ui, out_msgs));
                                    });
                                });
                            }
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
                            let render_input = |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                let mut draft = value.clone();
                                let w = if stack {
                                    (ui.available_width() - 120.0).max(140.0)
                                } else {
                                    input_width.unwrap_or(240.0)
                                };
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut draft)
                                        .id_salt(("scry_spec_text_input", ctrl_id_salt, label))
                                        .hint_text(placeholder)
                                        .password(*is_password)
                                        .desired_width(w),
                                );
                                if resp.changed() {
                                    out_msgs.push(on_input(draft));
                                }
                                if let Some(sub_msg) = on_submit
                                    && resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    out_msgs.push(sub_msg.clone());
                                }
                                if let Some(tb) = trailing_button {
                                    ui_settings_button_spec(ui, tb, p, out_msgs);
                                }
                                ui_settings_reset_slot(
                                    ui,
                                    reset,
                                    detail_width >= SETTINGS_ROW_STACK_BREAKPOINT,
                                    p,
                                    out_msgs,
                                );
                            };

                            if stack {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(label).size(13.0).color(p.text_primary),
                                    );
                                    if let Some(desc) = description.as_deref()
                                        && !desc.is_empty()
                                    {
                                        ui.label(
                                            RichText::new(desc).size(11.0).color(p.text_muted),
                                        );
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| render_input(ui, out_msgs));
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    let max_left = (ui.available_width()
                                        - input_width.unwrap_or(240.0)
                                        - 32.0)
                                        .max(120.0);
                                    ui.vertical(|ui| {
                                        ui.set_max_width(max_left);
                                        ui.label(
                                            RichText::new(label).size(13.0).color(p.text_primary),
                                        );
                                        if let Some(desc) = description.as_deref()
                                            && !desc.is_empty()
                                        {
                                            ui.label(
                                                RichText::new(desc)
                                                    .size(11.0)
                                                    .color(p.text_muted),
                                            );
                                        }
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.horizontal(|ui| render_input(ui, out_msgs));
                                    });
                                });
                            }
                        }
                        SettingsControlSpec::InputRow {
                            fields,
                            trailing_buttons,
                        } => {
                            let stack = detail_width < SETTINGS_ROW_STACK_BREAKPOINT;
                            if stack {
                                ui.vertical(|ui| {
                                    for (f_idx, fld) in fields.iter().enumerate() {
                                        if f_idx > 0 {
                                            ui.add_space(6.0);
                                        }
                                        if let Some(ref lbl) = fld.label {
                                            ui.label(
                                                RichText::new(lbl)
                                                    .size(11.0)
                                                    .color(p.text_secondary),
                                            );
                                        }
                                        let mut draft = fld.value.clone();
                                        let resp = ui.add(
                                            egui::TextEdit::singleline(&mut draft)
                                                .id_salt(("scry_input_row", ctrl_id_salt, f_idx))
                                                .hint_text(&fld.placeholder)
                                                .password(fld.is_password)
                                                .desired_width(f32::INFINITY),
                                        );
                                        if resp.changed() {
                                            out_msgs.push((fld.on_input)(draft));
                                        }
                                        if let Some(ref sub_msg) = fld.on_submit
                                            && resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                        {
                                            out_msgs.push(sub_msg.clone());
                                        }
                                    }
                                    if !trailing_buttons.is_empty() {
                                        ui.add_space(6.0);
                                        ui.horizontal_wrapped(|ui| {
                                            for btn in trailing_buttons {
                                                ui_settings_button_spec(ui, btn, p, out_msgs);
                                            }
                                        });
                                    }
                                });
                            } else {
                                let has_any_label = fields.iter().any(|f| f.label.is_some());
                                let total_portions: f32 = fields
                                    .iter()
                                    .filter(|f| f.fixed_width.is_none())
                                    .map(|f| f32::from(f.portion.max(1)))
                                    .sum::<f32>()
                                    .max(1.0);
                                let fixed_sum: f32 =
                                    fields.iter().filter_map(|f| f.fixed_width).sum::<f32>()
                                        + (trailing_buttons.len() as f32 * 130.0);
                                let flex_pool = (ui.available_width()
                                    - fixed_sum
                                    - ((fields.len() + trailing_buttons.len()) as f32 * 8.0))
                                    .max(120.0);

                                ui.horizontal(|ui| {
                                    for (f_idx, fld) in fields.iter().enumerate() {
                                        let fw = fld.fixed_width.unwrap_or_else(|| {
                                            flex_pool
                                                * (f32::from(fld.portion.max(1)) / total_portions)
                                        });
                                        ui.vertical(|ui| {
                                            ui.set_width(fw.max(60.0));
                                            if let Some(ref lbl) = fld.label {
                                                ui.label(
                                                    RichText::new(lbl)
                                                        .size(11.0)
                                                        .color(p.text_secondary),
                                                );
                                            } else if has_any_label {
                                                ui.add_space(16.0);
                                            }
                                            let mut draft = fld.value.clone();
                                            let resp = ui.add(
                                                egui::TextEdit::singleline(&mut draft)
                                                    .id_salt((
                                                        "scry_input_row",
                                                        ctrl_id_salt,
                                                        f_idx,
                                                    ))
                                                    .hint_text(&fld.placeholder)
                                                    .password(fld.is_password)
                                                    .desired_width(f32::INFINITY),
                                            );
                                            if resp.changed() {
                                                out_msgs.push((fld.on_input)(draft));
                                            }
                                            if let Some(ref sub_msg) = fld.on_submit
                                                && resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                            {
                                                out_msgs.push(sub_msg.clone());
                                            }
                                        });
                                    }
                                    if !trailing_buttons.is_empty() {
                                        ui.vertical(|ui| {
                                            if has_any_label {
                                                ui.add_space(16.0);
                                            }
                                            ui.horizontal(|ui| {
                                                for btn in trailing_buttons {
                                                    ui_settings_button_spec(ui, btn, p, out_msgs);
                                                }
                                            });
                                        });
                                    }
                                });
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
                            let render_choices = |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                for opt in options {
                                    let disp = opt.display_label();
                                    if ui_settings_toggle_button(ui, &disp, opt.is_active, p)
                                        .clicked()
                                    {
                                        out_msgs.push(opt.on_select.clone());
                                    }
                                }
                                ui_settings_reset_slot(
                                    ui,
                                    reset,
                                    detail_width >= SETTINGS_ROW_STACK_BREAKPOINT,
                                    p,
                                    out_msgs,
                                );
                                for b in trailing_badges {
                                    ui_settings_badge_spec(ui, b, p);
                                }
                            };

                            if let Some(lbl) = label {
                                ui_settings_row_inner(
                                    ui,
                                    lbl,
                                    description.as_deref(),
                                    detail_width,
                                    force_stack,
                                    p,
                                    |ui| {
                                        render_choices(ui, out_msgs);
                                    },
                                );
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.y = 6.0;
                                    render_choices(ui, out_msgs);
                                });
                            }
                        }
                        SettingsControlSpec::Dropdown {
                            id,
                            label,
                            description,
                            options,
                            selected,
                            placeholder,
                            on_select,
                        } => {
                            let selected_label = selected.as_deref().unwrap_or(placeholder.as_str());
                            ui_settings_row_inner(
                                ui,
                                label,
                                description.as_deref(),
                                detail_width,
                                false,
                                p,
                                |ui| {
                                    egui::ComboBox::from_id_salt(("settings_dropdown", id.as_str()))
                                        .width(240.0)
                                        .selected_text(
                                            egui::RichText::new(selected_label)
                                                .size(12.0)
                                                .color(p.text_primary),
                                        )
                                        .show_ui(ui, |ui| {
                                            for opt in options {
                                                let is_sel = selected.as_deref() == Some(opt.as_str());
                                                if ui
                                                    .selectable_label(
                                                        is_sel,
                                                        egui::RichText::new(opt)
                                                            .size(12.0)
                                                            .color(p.text_primary),
                                                    )
                                                    .clicked()
                                                    && !is_sel
                                                {
                                                    out_msgs.push(on_select(opt.clone()));
                                                }
                                            }
                                        });
                                },
                            );
                        }
                        SettingsControlSpec::ImagePreviewRow {
                            label,
                            description,
                            images,
                        } => {
                            ui_settings_row_inner(
                                ui,
                                label,
                                description.as_deref(),
                                detail_width,
                                false,
                                p,
                                |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                        for (path, tip_label) in images {
                                            if path.is_file() {
                                                let key = scry_core::MediaKey::Disk(path.clone());
                                                let uri = crate::media_key_to_uri(&key);
                                                ui.add(
                                                    egui::Image::from_uri(uri)
                                                        .fit_to_exact_size(egui::vec2(16.0, 11.0))
                                                        .corner_radius(egui::CornerRadius::same(1))
                                                        .sense(egui::Sense::hover()),
                                                )
                                                .on_hover_text(tip_label.as_str());
                                            }
                                        }
                                    });
                                },
                            );
                        }
                        SettingsControlSpec::PathRow(data) => {
                            let has_browse =
                                data.browse_dialog.is_some() || data.on_browse.is_some();
                            let ix = ui_settings_path_row_controls(
                                ui,
                                ("scry_spec_path_row", ctrl_id_salt, data.label.as_str()),
                                &data.label,
                                data.description.as_deref(),
                                &data.placeholder,
                                &data.draft_value,
                                &data.active_value,
                                data.show_active_caption,
                                data.on_save.is_some(),
                                data.always_enable_save,
                                has_browse,
                                data.on_open_folder.is_some(),
                                data.on_reset.is_some(),
                                p,
                            );
                            if let Some(d) = ix.edited_draft {
                                out_msgs.push((data.on_input)(d));
                            }
                            if ix.save_clicked
                                && let Some(ref sv) = data.on_save
                            {
                                out_msgs.push(sv.clone());
                            }
                            if ix.browse_clicked {
                                if let Some(ref dlg) = data.browse_dialog {
                                    out_dialogs.push(dlg.clone());
                                } else if let Some(ref br) = data.on_browse {
                                    out_msgs.push(br.clone());
                                }
                            }
                            if ix.open_folder_clicked
                                && let Some(ref op) = data.on_open_folder
                            {
                                out_msgs.push(op.clone());
                            }
                            if ix.reset_clicked
                                && let Some(ref rst) = data.on_reset
                            {
                                out_msgs.push(rst.clone());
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
                            ui.vertical(|ui| {
                                if label.is_some()
                                    || summary_badge.is_some()
                                    || header_reset.is_some()
                                {
                                    ui.horizontal_wrapped(|ui| {
                                        if let Some(lbl) = label {
                                            ui.label(
                                                RichText::new(lbl)
                                                    .size(13.0)
                                                    .color(p.text_primary),
                                            );
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if let Some(rst) = header_reset {
                                                ui_settings_button_spec(ui, rst, p, out_msgs);
                                            }
                                            if let Some(badge_txt) = summary_badge {
                                                ui_settings_pill(ui, badge_txt, p);
                                            }
                                        });
                                    });
                                }
                                if let Some(desc) = description.as_deref()
                                    && !desc.is_empty()
                                {
                                    ui.label(RichText::new(desc).size(11.0).color(p.text_muted));
                                }
                                ui.add_space(4.0);

                                let eff_h = min_height.max(80.0);
                                let rows = ((eff_h / 18.0).ceil() as usize).max(4);
                                let mut draft = value.clone();
                                crate::scroll_ops::with_solid_vertical_scrollbar(ui, |ui| {
                                    ScrollArea::vertical()
                                        .id_salt(("scry_spec_textarea_scroll", id))
                                        .max_height((eff_h + 180.0).max(200.0))
                                        .show(ui, |ui| {
                                            let resp = ui.add(
                                                egui::TextEdit::multiline(&mut draft)
                                                    .id_salt(("scry_spec_textarea", id))
                                                    .hint_text(placeholder)
                                                    .desired_rows(rows)
                                                    .desired_width(f32::INFINITY),
                                            );
                                            if resp.changed() {
                                                out_msgs.push(on_change(draft));
                                            }
                                        });
                                });

                                if let Some(foot) = footer_caption.as_deref()
                                    && !foot.is_empty()
                                {
                                    ui.add_space(3.0);
                                    ui.label(RichText::new(foot).size(11.0).color(p.text_muted));
                                }
                            });
                        }
                        SettingsControlSpec::StatusBadges { badges } => {
                            ui.horizontal_wrapped(|ui| {
                                for b in badges {
                                    ui_settings_badge_spec(ui, b, p);
                                }
                            });
                        }
                        SettingsControlSpec::InfoCallout {
                            id,
                            text,
                            tone,
                            trailing_button,
                        } => {
                            let render_callout = |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                let txt_color = match tone {
                                    SettingsTone::Danger => p.danger,
                                    SettingsTone::Warning => p.accent_orange,
                                    SettingsTone::Success => p.accent_green,
                                    SettingsTone::Info => p.text_secondary,
                                    SettingsTone::Muted => p.text_muted,
                                };
                                if matches!(tone, SettingsTone::Warning | SettingsTone::Danger) {
                                    Frame::NONE
                                        .fill(p.bg_input)
                                        .stroke(Stroke::new(1.0, txt_color))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            if let Some(btn) = trailing_button {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(
                                                        RichText::new(text)
                                                            .size(11.0)
                                                            .color(txt_color),
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui_settings_button_spec(
                                                                ui, btn, p, out_msgs,
                                                            );
                                                        },
                                                    );
                                                });
                                            } else {
                                                ui.label(
                                                    RichText::new(text).size(11.0).color(txt_color),
                                                );
                                            }
                                        });
                                } else if let Some(btn) = trailing_button {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new(text).size(11.0).color(txt_color));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui_settings_button_spec(ui, btn, p, out_msgs);
                                        });
                                    });
                                } else {
                                    ui.label(RichText::new(text).size(11.0).color(txt_color));
                                }
                            };
                            if let Some(callout_id) = id {
                                ui.push_id(callout_id, |ui| render_callout(ui, out_msgs));
                            } else {
                                render_callout(ui, out_msgs);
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
                            if let Some(lbl) = label {
                                ui_settings_row_inner(
                                    ui,
                                    lbl,
                                    description.as_deref(),
                                    detail_width,
                                    force_stack,
                                    p,
                                    |ui| {
                                        for b in buttons {
                                            ui_settings_button_spec(ui, b, p, out_msgs);
                                        }
                                    },
                                );
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.y = 6.0;
                                    for b in buttons {
                                        ui_settings_button_spec(ui, b, p, out_msgs);
                                    }
                                });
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
                            let rgba_to_c32 = |[r, g, b, a]: [u8; 4]| {
                                Color32::from_rgba_unmultiplied(r, g, b, a)
                            };
                            let swatch_color = preview_rgba
                                .map(rgba_to_c32)
                                .or_else(|| fallback_rgba.map(rgba_to_c32))
                                .unwrap_or(p.bg_card);
                            let swatch_border = if is_invalid { p.danger } else { p.border_color };

                            let render_hex = |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                let (swatch_rect, _) = ui
                                    .allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                                if ui.is_rect_visible(swatch_rect) {
                                    ui.painter().rect(
                                        swatch_rect,
                                        CornerRadius::same(3),
                                        swatch_color,
                                        Stroke::new(1.0, swatch_border),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                let mut draft = value.clone();
                                ui.scope(|ui| {
                                    if is_invalid {
                                        ui.style_mut().visuals.widgets.inactive.bg_stroke =
                                            Stroke::new(1.5, p.danger);
                                        ui.style_mut().visuals.widgets.active.bg_stroke =
                                            Stroke::new(1.5, p.danger);
                                        ui.style_mut().visuals.widgets.hovered.bg_stroke =
                                            Stroke::new(1.5, p.danger);
                                    }
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut draft)
                                            .id_salt(("scry_spec_color_hex", ctrl_id_salt, label))
                                            .hint_text("#rrggbb")
                                            .desired_width(110.0),
                                    );
                                    if resp.changed() {
                                        out_msgs.push(on_change(draft));
                                    }
                                });
                                if is_invalid {
                                    let inv =
                                        SettingsBadgeSpec::new("Invalid hex", SettingsTone::Danger);
                                    ui_settings_badge_spec(ui, &inv, p);
                                }
                                ui_settings_reset_slot(
                                    ui,
                                    reset,
                                    detail_width >= SETTINGS_ROW_STACK_BREAKPOINT,
                                    p,
                                    out_msgs,
                                );
                            };

                            ui_settings_row(
                                ui,
                                label,
                                description.as_deref(),
                                detail_width,
                                p,
                                |ui| {
                                    render_hex(ui, out_msgs);
                                },
                            );
                        }
                        SettingsControlSpec::SectionHeader { title } => {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(title)
                                        .size(12.0)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                let (rule_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 1.0),
                                    egui::Sense::hover(),
                                );
                                if ui.is_rect_visible(rule_rect) {
                                    ui.painter().rect_filled(rule_rect, 0.0, p.border_subtle);
                                }
                            });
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
                            let label_text = if *is_modified {
                                format!("{label} •")
                            } else {
                                label.clone()
                            };
                            let label_color = if *is_modified { p.accent } else { p.text_primary };

                            let render_track2_at = |ui: &mut egui::Ui,
                                                    t2_rect: egui::Rect,
                                                    slot_b_rect: egui::Rect,
                                                    out_msgs: &mut Vec<M>|
                             -> egui::Rect {
                                if *is_recording {
                                    if ui.is_rect_visible(t2_rect) {
                                        ui.painter().rect(
                                            t2_rect,
                                            CornerRadius::same(4),
                                            p.bg_input,
                                            Stroke::new(1.5, p.accent),
                                            egui::StrokeKind::Inside,
                                        );
                                        let prompt_txt = format!("● {recording_prompt}");
                                        let galley = ui.fonts_mut(|f| {
                                            f.layout_no_wrap(
                                                prompt_txt,
                                                egui::FontId::proportional(12.0),
                                                p.accent,
                                            )
                                        });
                                        let text_pos = egui::pos2(
                                            t2_rect.min.x + 8.0,
                                            t2_rect.center().y - galley.size().y * 0.5,
                                        );
                                        ui.painter()
                                            .with_clip_rect(
                                                ui.clip_rect()
                                                    .intersect(t2_rect.shrink2(egui::vec2(6.0, 2.0))),
                                            )
                                            .galley(text_pos, galley, p.accent);
                                    }
                                    t2_rect
                                } else {
                                    let mut buf = csv_value.clone();
                                    let mut t2_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(t2_rect)
                                            .layout(Layout::left_to_right(Align::Center)),
                                    );
                                    let te_resp = t2_ui
                                        .scope(|ui| {
                                            if *is_invalid {
                                                let red = Stroke::new(1.5, p.danger);
                                                ui.style_mut().visuals.widgets.inactive.bg_stroke =
                                                    red;
                                                ui.style_mut().visuals.widgets.active.bg_stroke =
                                                    red;
                                                ui.style_mut().visuals.widgets.hovered.bg_stroke =
                                                    red;
                                                ui.style_mut().visuals.widgets.open.bg_stroke = red;
                                                ui.style_mut().visuals.selection.stroke = red;
                                            }
                                            ui.put(
                                                t2_rect,
                                                egui::TextEdit::singleline(&mut buf)
                                                    .id_salt((
                                                        "scry_spec_keybind_csv",
                                                        ctrl_id_salt,
                                                        label,
                                                    ))
                                                    .font(egui::FontId::proportional(12.0))
                                                    .hint_text("Unbound")
                                                    .desired_width(t2_rect.width())
                                                    .min_size(t2_rect.size())
                                                    .align(egui::Align2::LEFT_CENTER),
                                            )
                                        })
                                        .inner;

                                    if te_resp.changed()
                                        && let Some(on_csv) = on_csv_change
                                    {
                                        out_msgs.push(on_csv(buf));
                                    }

                                    if te_resp.lost_focus() {
                                        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                        let pointer_on_cancel = ui.input(|i| {
                                            i.pointer
                                                .interact_pos()
                                                .is_some_and(|pos| slot_b_rect.contains(pos))
                                        });
                                        if esc {
                                            if let Some(cancel_msg) = on_csv_cancel {
                                                out_msgs.push(cancel_msg.clone());
                                            }
                                        } else if enter {
                                            if let Some(sub_msg) = on_csv_submit {
                                                out_msgs.push(sub_msg.clone());
                                            }
                                        } else if !pointer_on_cancel
                                            && let Some(blur_msg) = on_csv_blur
                                        {
                                            out_msgs.push(blur_msg.clone());
                                        }
                                    }

                                    te_resp.rect
                                }
                            };

                            let render_track3_at = |ui: &mut egui::Ui,
                                                    slot_a_rect: egui::Rect,
                                                    slot_b_rect: egui::Rect,
                                                    out_msgs: &mut Vec<M>|
                             -> (egui::Rect, egui::Rect) {
                                let slot_a_resp = if *is_recording {
                                    let can_save = on_commit_record.is_some();
                                    let (resp, clicked) = ui_put_fixed_keybind_button(
                                        ui,
                                        slot_a_rect,
                                        "Save",
                                        can_save,
                                        can_save,
                                        p,
                                    );
                                    if clicked
                                        && let Some(m) = on_commit_record
                                    {
                                        out_msgs.push(m.clone());
                                    }
                                    resp
                                } else if *has_dirty_draft {
                                    let can_save = !*is_invalid && on_csv_submit.is_some();
                                    let (resp, clicked) = ui_put_fixed_keybind_button(
                                        ui,
                                        slot_a_rect,
                                        "Save",
                                        can_save,
                                        can_save,
                                        p,
                                    );
                                    if clicked
                                        && let Some(m) = on_csv_submit
                                    {
                                        out_msgs.push(m.clone());
                                    }
                                    resp
                                } else {
                                    let (resp, clicked) = ui_put_fixed_keybind_button(
                                        ui,
                                        slot_a_rect,
                                        "Record",
                                        false,
                                        true,
                                        p,
                                    );
                                    if clicked {
                                        out_msgs.push(on_start_record.clone());
                                    }
                                    resp
                                };

                                let slot_b_resp = if *is_recording {
                                    let (resp, clicked) = ui_put_fixed_keybind_button(
                                        ui,
                                        slot_b_rect,
                                        "Cancel",
                                        false,
                                        true,
                                        p,
                                    );
                                    if clicked {
                                        out_msgs.push(on_cancel_record.clone());
                                    }
                                    resp
                                } else if *has_dirty_draft {
                                    let (resp, clicked) = ui_put_fixed_keybind_button(
                                        ui,
                                        slot_b_rect,
                                        "Cancel",
                                        false,
                                        true,
                                        p,
                                    );
                                    if clicked {
                                        out_msgs.push(
                                            on_csv_cancel
                                                .clone()
                                                .unwrap_or_else(|| on_cancel_record.clone()),
                                        );
                                    }
                                    resp
                                } else if let Some(rst_msg) = on_reset {
                                    let (resp, clicked) = ui_put_fixed_keybind_button(
                                        ui,
                                        slot_b_rect,
                                        "Reset",
                                        false,
                                        true,
                                        p,
                                    );
                                    if clicked {
                                        out_msgs.push(rst_msg.clone());
                                    }
                                    resp
                                } else {
                                    let (resp, _) = ui_put_fixed_keybind_button(
                                        ui,
                                        slot_b_rect,
                                        "Reset",
                                        false,
                                        false,
                                        p,
                                    );
                                    resp
                                };

                                (slot_a_resp.rect, slot_b_resp.rect)
                            };

                            if stack_rows {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let lbl_resp = ui.add(
                                            egui::Label::new(
                                                RichText::new(&label_text)
                                                    .size(13.0)
                                                    .color(label_color),
                                            )
                                            .wrap_mode(egui::TextWrapMode::Truncate),
                                        );
                                        if let Some(desc) = description.as_deref()
                                            && !desc.is_empty()
                                        {
                                            lbl_resp.on_hover_text(desc);
                                        }
                                        if let Some(badge) = collision_badge {
                                            ui_compact_collision_pill(ui, badge, p);
                                        }
                                    });

                                    let line_w = ui.available_width().max(240.0);
                                    let (ctrl_line_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(line_w, KEYBIND_CONTROL_HEIGHT),
                                        egui::Sense::hover(),
                                    );
                                    let t2_w = (ctrl_line_rect.width()
                                        - KEYBIND_TRACK3_WIDTH
                                        - KEYBIND_TRACK_GAP)
                                        .max(100.0);
                                    let t2_rect = egui::Rect::from_min_size(
                                        ctrl_line_rect.min,
                                        Vec2::new(t2_w, KEYBIND_CONTROL_HEIGHT),
                                    );
                                    let slot_a_rect = egui::Rect::from_min_size(
                                        egui::pos2(
                                            t2_rect.max.x + KEYBIND_TRACK_GAP,
                                            ctrl_line_rect.min.y,
                                        ),
                                        Vec2::new(KEYBIND_TRACK3_RECORD_WIDTH, KEYBIND_CONTROL_HEIGHT),
                                    );
                                    let slot_b_rect = egui::Rect::from_min_size(
                                        egui::pos2(
                                            slot_a_rect.max.x + KEYBIND_TRACK3_GAP,
                                            ctrl_line_rect.min.y,
                                        ),
                                        Vec2::new(KEYBIND_TRACK3_RESET_WIDTH, KEYBIND_CONTROL_HEIGHT),
                                    );
                                    let _ =
                                        render_track2_at(ui, t2_rect, slot_b_rect, out_msgs);
                                    let _ = render_track3_at(
                                        ui,
                                        slot_a_rect,
                                        slot_b_rect,
                                        out_msgs,
                                    );
                                });
                            } else {
                                let avail_w = ui.available_width().max(380.0);
                                let (row_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(avail_w, KEYBIND_ROW_HEIGHT),
                                    egui::Sense::hover(),
                                );
                                let track1_w = (row_rect.width()
                                    - KEYBIND_TRACK2_WIDTH
                                    - KEYBIND_TRACK3_WIDTH
                                    - KEYBIND_TRACK_GAP * 2.0)
                                    .max(40.0);
                                let ctrl_y = row_rect.min.y
                                    + (KEYBIND_ROW_HEIGHT - KEYBIND_CONTROL_HEIGHT) * 0.5;
                                let track1_rect = egui::Rect::from_min_size(
                                    row_rect.min,
                                    Vec2::new(track1_w, KEYBIND_ROW_HEIGHT),
                                );
                                let track2_rect = egui::Rect::from_min_size(
                                    egui::pos2(track1_rect.max.x + KEYBIND_TRACK_GAP, ctrl_y),
                                    Vec2::new(KEYBIND_TRACK2_WIDTH, KEYBIND_CONTROL_HEIGHT),
                                );
                                let slot_a_rect = egui::Rect::from_min_size(
                                    egui::pos2(track2_rect.max.x + KEYBIND_TRACK_GAP, ctrl_y),
                                    Vec2::new(KEYBIND_TRACK3_RECORD_WIDTH, KEYBIND_CONTROL_HEIGHT),
                                );
                                let slot_b_rect = egui::Rect::from_min_size(
                                    egui::pos2(slot_a_rect.max.x + KEYBIND_TRACK3_GAP, ctrl_y),
                                    Vec2::new(KEYBIND_TRACK3_RESET_WIDTH, KEYBIND_CONTROL_HEIGHT),
                                );

                                let mut t1_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(track1_rect)
                                        .layout(Layout::left_to_right(Align::Center)),
                                );
                                t1_ui.set_clip_rect(ui.clip_rect().intersect(track1_rect));
                                t1_ui.spacing_mut().item_spacing.x = 6.0;
                                let lbl_resp = t1_ui.add(
                                    egui::Label::new(
                                        RichText::new(&label_text).size(13.0).color(label_color),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Truncate),
                                );
                                if let Some(desc) = description.as_deref()
                                    && !desc.is_empty()
                                {
                                    lbl_resp.on_hover_text(desc);
                                }
                                if let Some(badge) = collision_badge {
                                    ui_compact_collision_pill(&mut t1_ui, badge, p);
                                }

                                let _actual_t2 =
                                    render_track2_at(ui, track2_rect, slot_b_rect, out_msgs);
                                let (_actual_sa, _actual_sb) =
                                    render_track3_at(ui, slot_a_rect, slot_b_rect, out_msgs);

                                #[cfg(test)]
                                KEYBIND_GEOMETRY_RECORDER.with(|cell| {
                                    if let Some(ref mut rec) = *cell.borrow_mut() {
                                        rec.rows.push(EguiKeybindRowGeometry {
                                            label: label.clone(),
                                            row_rect,
                                            track1_rect,
                                            track2_rect: _actual_t2,
                                            slot_a_rect: _actual_sa,
                                            slot_b_rect: _actual_sb,
                                        });
                                    }
                                });
                            }
                        }
                    }
                }
            },
        );
        if rst_clicked
            && let Some((_, ref rst_msg)) = card.reset_action
        {
            out_msgs.push(rst_msg.clone());
        }
        ui.add_space(12.0);
    }
}

fn resolve_effective_section(
    active_section: &str,
    is_standalone: bool,
    summaries: &[PluginSettingsSummary],
) -> String {
    let trimmed = active_section.trim();
    if trimmed.is_empty() {
        return "appearance".to_string();
    }
    let ordered = ordered_settings_sections(is_standalone, summaries);
    if ordered.iter().any(|s| s == trimmed) {
        return trimmed.to_string();
    }
    if let Some(plug) = summaries.iter().find(|p| p.plugin_id == trimmed && p.enabled)
        && let Some((first_sub, _)) = plug.sections.first()
    {
        return format!("{}:{}", plug.plugin_id, first_sub);
    }
    "appearance".to_string()
}

fn active_section_title(active_section: &str, plugins: &[PluginSettingsSummary]) -> String {
    let norm = scry_runtime::normalize_settings_section_id(active_section);
    match norm.as_str() {
        "appearance" => "Appearance".to_string(),
        "media" => "Media & Playback".to_string(),
        "screenshots" => "Screenshots".to_string(),
        "keybindings" => "Keybindings".to_string(),
        "privacy" => "Session & Privacy".to_string(),
        "plugins" => "Plugins".to_string(),
        "backup" => "Backup & Reset".to_string(),
        other => {
            for plug in plugins {
                for (idx, (sid, slabel)) in plug.sections.iter().enumerate() {
                    let full = format!("{}:{}", plug.plugin_id, sid);
                    if other == full || (idx == 0 && other == plug.plugin_id) {
                        return format!("{} — {}", plug.plugin_name, slabel);
                    }
                }
            }
            "Appearance".to_string()
        }
    }
}

fn ui_inline_confirm_banner(
    ui: &mut egui::Ui,
    prompt: &str,
    confirm_label: &str,
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(prompt).size(12.0).color(p.text_primary));
        if ui_settings_danger_button(ui, confirm_label, p).clicked() {
            shell_msgs.push(ShellSettingsMessage::ConfirmPendingReset);
        }
        if ui_settings_button(ui, "Cancel", p).clicked() {
            shell_msgs.push(ShellSettingsMessage::CancelPendingReset);
        }
    });
}

fn ui_section_nav_btn(
    ui: &mut egui::Ui,
    label: &str,
    is_active: bool,
    p: &AppPalette,
) -> egui::Response {
    let body_pt = crate::theme::ui_chrome_font_sizes(ui).body;
    let prev_widgets = ui.visuals().widgets.clone();
    {
        let w = &mut ui.visuals_mut().widgets;
        w.hovered.expansion = 0.0;
        w.active.expansion = 0.0;
        if is_active {
            let idle_fg = contrast_text_on_color(p, p.accent);
            let hover_fg = contrast_text_on_color(p, p.accent_hover);
            w.inactive.weak_bg_fill = p.accent;
            w.inactive.bg_fill = p.accent;
            w.inactive.bg_stroke = Stroke::new(1.0, p.accent);
            w.inactive.fg_stroke.color = idle_fg;
            w.hovered.weak_bg_fill = p.accent_hover;
            w.hovered.bg_fill = p.accent_hover;
            w.hovered.bg_stroke = Stroke::new(1.0, p.accent_hover);
            w.hovered.fg_stroke.color = hover_fg;
            w.active.weak_bg_fill = p.accent_hover;
            w.active.bg_fill = p.accent_hover;
            w.active.bg_stroke = Stroke::new(1.0, p.accent_hover);
            w.active.fg_stroke.color = hover_fg;
        } else {
            w.inactive.weak_bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_stroke = Stroke::NONE;
            w.inactive.fg_stroke.color = p.text_primary;
            w.hovered.weak_bg_fill = p.bg_card_hover;
            w.hovered.bg_fill = p.bg_card_hover;
            w.hovered.bg_stroke = Stroke::NONE;
            w.hovered.fg_stroke.color = p.text_primary;
            w.active.weak_bg_fill = p.bg_card_hover;
            w.active.bg_fill = p.bg_card_hover;
            w.active.bg_stroke = Stroke::NONE;
            w.active.fg_stroke.color = p.text_primary;
        }
    }
    let resp = ui.add(
        egui::Button::new(RichText::new(label).size(body_pt))
            .corner_radius(CornerRadius::same(5))
            .min_size(Vec2::new(ui.available_width(), (body_pt + 15.0).max(26.0))),
    );
    ui.visuals_mut().widgets = prev_widgets;
    resp
}

fn ui_left_rail_nav(
    ui: &mut egui::Ui,
    active_section: &str,
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    ui.label(RichText::new("Shell").size(11.0).color(p.text_muted));
    ui.add_space(4.0);

    let shell_items: &[(&str, &str, bool)] = &[
        ("appearance", "Appearance", true),
        ("media", "Media & Playback", true),
        ("screenshots", "Screenshots", true),
        ("keybindings", "Keybindings", true),
        ("privacy", "Session & Privacy", true),
        ("plugins", "Plugins", !is_standalone),
        ("backup", "Backup & Reset", true),
    ];
    for &(sec_id, label, show) in shell_items {
        if !show {
            continue;
        }
        if ui_section_nav_btn(ui, label, active_section == sec_id, p).clicked() {
            shell_msgs.push(ShellSettingsMessage::SelectSection(sec_id.to_string()));
        }
    }

    for plug in plugins {
        if !plug.enabled || plug.sections.is_empty() {
            continue;
        }
        ui.add_space(10.0);
        ui.label(RichText::new(&plug.plugin_name).size(11.0).color(p.text_muted));
        ui.add_space(2.0);
        for (idx, (sec_id, sec_label)) in plug.sections.iter().enumerate() {
            let full_key = format!("{}:{}", plug.plugin_id, sec_id);
            let is_sel =
                active_section == full_key || (idx == 0 && active_section == plug.plugin_id);
            if ui_section_nav_btn(ui, sec_label, is_sel, p).clicked() {
                shell_msgs.push(ShellSettingsMessage::SelectSection(full_key));
            }
        }
    }
}

fn ui_top_nav_bar(
    ui: &mut egui::Ui,
    active_section: &str,
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    ui.horizontal_wrapped(|ui| {
        let shell_items: &[(&str, &str, bool)] = &[
            ("appearance", "Appearance", true),
            ("media", "Media & Playback", true),
            ("screenshots", "Screenshots", true),
            ("keybindings", "Keybindings", true),
            ("privacy", "Session & Privacy", true),
            ("plugins", "Plugins", !is_standalone),
            ("backup", "Backup & Reset", true),
        ];
        for &(id, label, show) in shell_items {
            if !show {
                continue;
            }
            if ui_settings_toggle_button(ui, label, active_section == id, p).clicked() {
                shell_msgs.push(ShellSettingsMessage::SelectSection(id.to_string()));
            }
        }

        for plug in plugins {
            if !plug.enabled || plug.sections.is_empty() {
                continue;
            }
            for (idx, (sec_id, sec_label)) in plug.sections.iter().enumerate() {
                let full_key = format!("{}:{}", plug.plugin_id, sec_id);
                let is_sel =
                    active_section == full_key || (idx == 0 && active_section == plug.plugin_id);
                let chip_label = if is_standalone {
                    sec_label.clone()
                } else {
                    format!("{}: {}", plug.plugin_name, sec_label)
                };
                if ui_settings_toggle_button(ui, &chip_label, is_sel, p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::SelectSection(full_key));
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;
    use scry_runtime::{
        KeybindDraftKey, KeybindScopeFilter, RuntimeRouter, SettingsController, SettingsEvent,
        ShellSettingsMessage,
    };

    fn collect_galley_positions(
        shapes: &[egui::epaint::ClippedShape],
        out: &mut Vec<(egui::Pos2, String)>,
    ) {
        for clipped in shapes {
            match &clipped.shape {
                egui::epaint::Shape::Text(ts) => {
                    out.push((ts.pos, ts.galley.text().to_string()));
                }
                egui::epaint::Shape::Vec(inner) => {
                    for s in inner {
                        if let egui::epaint::Shape::Text(ts) = s {
                            out.push((ts.pos, ts.galley.text().to_string()));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    #[test]
    fn test_egui_keybind_3track_left_to_right_pixel_geometry_and_zero_shift_transitions() {
        let ctx = egui::Context::default();
        let mut ctrl = SettingsController::in_memory();
        let mut router = RuntimeRouter::new();

        // Scope to Browser Shell so we measure all 38 ShellCommand rows across:
        // (a) short binding ("n", "/"), long multi-chord ("Ctrl+Shift+Tab, Ctrl+PageUp"), Unbound (""),
        // (b) unmodified vs modified,
        // (c) Idle -> Typing Draft -> Recording (0 steps) -> Recording (1+ steps) -> Collision Warning.
        ctrl.set_keybind_scope_filter(KeybindScopeFilter::Shell);

        struct MeasurePass {
            cards: Vec<(String, egui::Rect)>,
            rows: Vec<EguiKeybindRowGeometry>,
            msgs: Vec<ShellSettingsMessage>,
            galleys: Vec<(egui::Pos2, String)>,
        }

        let measure = |ctrl: &SettingsController,
                       router: &RuntimeRouter,
                       events: Vec<egui::Event>|
         -> MeasurePass {
            let recorder = EguiKeybindGeometryRecorder::new();
            let spec = ctrl.global_section_spec("keybindings", router);
            let mut msgs = Vec::new();
            let mut dialogs = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(820.0, 4000.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        render_settings_section_spec(
                            ui,
                            &spec,
                            780.0,
                            &DARK_PALETTE,
                            &mut msgs,
                            &mut dialogs,
                        );
                    });
                },
            );
            out.textures_delta.clear();
            let mut galleys = Vec::new();
            collect_galley_positions(&out.shapes, &mut galleys);
            MeasurePass {
                cards: recorder.take_cards(),
                rows: recorder.take_rows(),
                msgs,
                galleys,
            }
        };

        let base = measure(&ctrl, &router, Vec::new());
        let (base_cards, base_rows, base_galleys) = (base.cards, base.rows, base.galleys);
        assert_eq!(base_rows.len(), scry_core::ShellCommand::ALL.len());
        let base_shell_card = base_cards
            .iter()
            .find(|(t, _)| t == "Shell")
            .expect("Shell card")
            .1;

        let ref_row = &base_rows[0];
        assert_eq!(KEYBIND_ROW_HEIGHT, 30.0);
        assert_eq!(KEYBIND_CONTROL_HEIGHT, 26.0);
        assert!((ref_row.row_rect.height() - KEYBIND_ROW_HEIGHT).abs() <= 0.5);
        let egui_kb_gap = base_rows[1].row_rect.min.y - ref_row.row_rect.max.y;
        assert!(
            (0.0..=4.0).contains(&egui_kb_gap),
            "Consecutive KeybindCaptureRows in egui must use compact ~3.0px vertical gap, got {egui_kb_gap}"
        );
        assert!((ref_row.track2_rect.width() - KEYBIND_TRACK2_WIDTH).abs() <= 0.5);
        assert!((ref_row.slot_a_rect.width() - KEYBIND_TRACK3_RECORD_WIDTH).abs() <= 0.5);
        assert!((ref_row.slot_b_rect.width() - KEYBIND_TRACK3_RESET_WIDTH).abs() <= 0.5);
        assert!(
            ref_row.track1_rect.min.x < ref_row.track2_rect.min.x
                && ref_row.track2_rect.min.x < ref_row.slot_a_rect.min.x
                && ref_row.slot_a_rect.min.x < ref_row.slot_b_rect.min.x,
            "Tracks and buttons must be strictly ordered left-to-right in egui: {ref_row:?}"
        );

        // Also cross-check painted epaint galley coordinates on row 0 ("Record" vs "Reset")!
        let row0_y = ref_row.row_rect.center().y;
        let record_galley_x = base_galleys
            .iter()
            .find(|(pos, txt)| txt == "Record" && (pos.y - row0_y).abs() < 18.0)
            .expect("painted Record galley on row 0")
            .0
            .x;
        let reset_galley_x = base_galleys
            .iter()
            .find(|(pos, txt)| txt == "Reset" && (pos.y - row0_y).abs() < 18.0)
            .expect("painted Reset galley on row 0")
            .0
            .x;
        assert!(
            record_galley_x < reset_galley_x,
            "Painted 'Record' galley ({record_galley_x}) must sit left of 'Reset' ({reset_galley_x})"
        );

        for (idx, r) in base_rows.iter().enumerate() {
            assert!(
                (r.row_rect.height() - KEYBIND_ROW_HEIGHT).abs() <= 0.5,
                "row {idx} ({}) height={} != 36px",
                r.label,
                r.row_rect.height()
            );
            assert!(
                (r.track2_rect.min.x - ref_row.track2_rect.min.x).abs() <= 0.5
                    && (r.track2_rect.width() - KEYBIND_TRACK2_WIDTH).abs() <= 0.5,
                "row {idx} ({}) Track 2 {:?} diverged from {:?}",
                r.label,
                r.track2_rect,
                ref_row.track2_rect
            );
            assert!(
                (r.slot_a_rect.min.x - ref_row.slot_a_rect.min.x).abs() <= 0.5
                    && (r.slot_b_rect.min.x - ref_row.slot_b_rect.min.x).abs() <= 0.5
                    && r.slot_a_rect.min.x < r.slot_b_rect.min.x,
                "row {idx} ({}) Track 3 slots {:?} / {:?} diverged",
                r.label,
                r.slot_a_rect,
                r.slot_b_rect
            );
        }

        // State transitions on row 0 (`select_next_tab`, first row in "Navigation & History"):
        let target = KeybindDraftKey::Shell("select_next_tab".to_string());

        // 1. Typing Draft (invalid syntax `"Ctrl+"`)
        ctrl.update_keybind_draft(target.clone(), "Ctrl+");
        let draft = measure(&ctrl, &router, Vec::new());

        // 2. Recording (0 steps -> muted/disabled "✓ Save" in Slot A, "Cancel" in Slot B)
        ctrl.begin_keybind_recording(target.clone(), false);
        let rec0 = measure(&ctrl, &router, Vec::new());
        assert!(
            rec0.galleys.iter().any(|(_, t)| t == "Save"),
            "Slot A must never be omitted even when 0 keys are recorded yet!"
        );

        // 3. Recording (1+ steps -> active "✓ Save" in Slot A, "Cancel" in Slot B)
        let _ = ctrl.handle_recording_key_input(
            scry_core::KeyPressInput::char("j", scry_core::DomainKeyCode::KeyJ),
            &mut router,
        );
        let rec1 = measure(&ctrl, &router, Vec::new());

        // 4. Commit `"j"` -> `is_modified: true` + cross-scope collision pill `"⚠ Shared"` + active card `"Reset Section"`!
        let _ = ctrl.finish_keybind_recording(&mut router);
        let modif = measure(&ctrl, &router, Vec::new());
        assert!(
            modif.galleys.iter().any(|(_, t)| t == "Shared"),
            "Expected inline '⚠ Shared' collision pill in Track 1"
        );

        for (state_name, cards, rows) in [
            ("TypingDraft", &draft.cards, &draft.rows),
            ("Recording0", &rec0.cards, &rec0.rows),
            ("Recording1", &rec1.cards, &rec1.rows),
            ("ModifiedCollision", &modif.cards, &modif.rows),
        ] {
            let cur_shell_card = cards
                .iter()
                .find(|(t, _)| t == "Shell")
                .expect("Shell card")
                .1;
            assert!(
                (cur_shell_card.height() - base_shell_card.height()).abs() <= 0.01
                    && (cur_shell_card.min.y - base_shell_card.min.y).abs() <= 0.01,
                "{state_name}: card rect shifted from {base_shell_card:?} to {cur_shell_card:?}"
            );
            for (idx, (b, c)) in base_rows.iter().zip(rows.iter()).enumerate() {
                assert!(
                    (c.row_rect.min.y - b.row_rect.min.y).abs() <= 0.01
                        && (c.row_rect.height() - b.row_rect.height()).abs() <= 0.01,
                    "{state_name} row {idx}: Y/height shifted from {:?} to {:?}",
                    b.row_rect,
                    c.row_rect
                );
                assert!(
                    (c.track2_rect.min.x - b.track2_rect.min.x).abs() <= 0.5
                        && (c.slot_a_rect.min.x - b.slot_a_rect.min.x).abs() <= 0.5
                        && (c.slot_b_rect.min.x - b.slot_b_rect.min.x).abs() <= 0.5,
                    "{state_name} row {idx}: X-coordinates shifted!"
                );
            }
        }

        // Verify direct typing + blur commit & Cancel click choreography in egui!
        ctrl.reset_all_shell_keybinds();
        let fresh = measure(&ctrl, &router, Vec::new());
        let t2_center = fresh.rows[0].track2_rect.center();
        let outside_pt = egui::pos2(20.0, 10.0);

        // Click into Track 2 and type "Alt+m"
        let focus_pass = measure(
            &ctrl,
            &router,
            vec![
                egui::Event::PointerMoved(t2_center),
                egui::Event::PointerButton {
                    pos: t2_center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: t2_center,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        for m in focus_pass.msgs {
            let _ = ctrl.handle(SettingsEvent::ui(m, false), &mut router);
        }

        // Select all & replace with "Alt+m"
        let type_pass = measure(
            &ctrl,
            &router,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Text("Alt+m".to_string()),
            ],
        );
        for m in type_pass.msgs {
            let _ = ctrl.handle(SettingsEvent::ui(m, false), &mut router);
        }
        assert!(
            ctrl.shell_settings().shell_keybinds.is_empty(),
            "Typing in Track 2 must stage locally without mutating ShellSettings mid-keystroke"
        );

        // Click outside to blur -> commits "Alt+m"!
        let blur_pass = measure(
            &ctrl,
            &router,
            vec![
                egui::Event::PointerMoved(outside_pt),
                egui::Event::PointerButton {
                    pos: outside_pt,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: outside_pt,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        for m in blur_pass.msgs {
            let _ = ctrl.handle(SettingsEvent::ui(m, false), &mut router);
        }
        assert_eq!(
            ctrl.shell_settings().shell_keybinds.get("select_next_tab"),
            Some(&vec!["Alt+m".to_string()])
        );

        // Verify RequestResetAllKeybindings at standard desktop width (`920.0px`, `KeybindScopeFilter::All`)
        // shifts Card #1 ("Shared Stream & Composer") and all keybind rows below by 0.0px while
        // painting "Confirm Reset All Keybindings" exactly once!
        ctrl.set_keybind_scope_filter(KeybindScopeFilter::All);
        let measure_desktop = |ctrl: &SettingsController, router: &RuntimeRouter| -> MeasurePass {
            let recorder = EguiKeybindGeometryRecorder::new();
            let spec = ctrl.global_section_spec("keybindings", router);
            let mut msgs = Vec::new();
            let mut dialogs = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960.0, 8000.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        render_settings_section_spec(
                            ui,
                            &spec,
                            920.0,
                            &DARK_PALETTE,
                            &mut msgs,
                            &mut dialogs,
                        );
                    });
                },
            );
            out.textures_delta.clear();
            let mut galleys = Vec::new();
            collect_galley_positions(&out.shapes, &mut galleys);
            MeasurePass {
                cards: recorder.take_cards(),
                rows: recorder.take_rows(),
                msgs,
                galleys,
            }
        };

        let before_all_reset = measure_desktop(&ctrl, &router);
        assert_eq!(
            before_all_reset
                .galleys
                .iter()
                .filter(|(_, t)| t == "Reset All Keybindings")
                .count(),
            1
        );
        assert_eq!(
            before_all_reset
                .galleys
                .iter()
                .filter(|(_, t)| t == "Confirm Reset All Keybindings")
                .count(),
            0
        );
        let shared_before = before_all_reset
            .cards
            .iter()
            .find(|(t, _)| t == "Shared Stream & Composer")
            .expect("Shared Stream & Composer card")
            .1;

        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::RequestResetAllKeybindings, false),
            &mut router,
        );
        let during_all_reset = measure_desktop(&ctrl, &router);
        assert_eq!(
            during_all_reset
                .galleys
                .iter()
                .filter(|(_, t)| t == "Confirm Reset All Keybindings")
                .count(),
            1,
            "Expected 'Confirm Reset All Keybindings' painted exactly once"
        );
        let shared_during = during_all_reset
            .cards
            .iter()
            .find(|(t, _)| t == "Shared Stream & Composer")
            .expect("Shared Stream & Composer card")
            .1;
        assert!(
            (shared_during.min.y - shared_before.min.y).abs() <= 0.01
                && (shared_during.height() - shared_before.height()).abs() <= 0.01,
            "RequestResetAllKeybindings shifted Card #1 ('Shared Stream & Composer') from {shared_before:?} to {shared_during:?}"
        );
        assert_eq!(before_all_reset.rows.len(), during_all_reset.rows.len());
        for (idx, (b, d)) in before_all_reset
            .rows
            .iter()
            .zip(during_all_reset.rows.iter())
            .enumerate()
        {
            assert!(
                (d.row_rect.min.y - b.row_rect.min.y).abs() <= 0.01,
                "RequestResetAllKeybindings shifted row {idx} ({}) Y from {} to {}",
                b.label,
                b.row_rect.min.y,
                d.row_rect.min.y
            );
        }
    }

    #[test]
    fn test_egui_segmented_choices_and_button_row_stack_without_squashing_descriptions() {
        use scry_runtime::{
            SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec,
            SettingsSectionSpec,
        };

        let ctx = egui::Context::default();
        let spec = SettingsSectionSpec::new(vec![SettingsCardSpec::new(
            "Responsive Wrapping Controls",
            vec![
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Prioritized Providers".to_string()),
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
                    .map(|(i, name)| SettingsChoiceOption::new(format!("p_{i}"), name, i == 0, i))
                    .collect(),
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::ButtonRow {
                    label: Some("Cloudflare Clearance".to_string()),
                    description: Some(
                        "Import browser clearance cookies or launch your external browser to refresh expired tokens."
                            .to_string(),
                    ),
                    buttons: vec![
                        SettingsButtonSpec::primary("Import from Browser", 10usize),
                        SettingsButtonSpec::secondary("Paste Clipboard", 11usize),
                        SettingsButtonSpec::secondary("Open in Browser", 12usize),
                    ],
                },
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Card Width Mode".to_string()),
                    description: Some("Choose Tight, Fixed, or Expand.".to_string()),
                    options: ["Tight", "Fixed", "Expand"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, name)| SettingsChoiceOption::new(format!("c_{i}"), name, i == 0, 20 + i))
                        .collect(),
                    trailing_badges: Vec::new(),
                    reset: None,
                },
            ],
        )]);

        let mut msgs = Vec::new();
        let mut dialogs = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(820.0, 1200.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    render_settings_section_spec(
                        ui,
                        &spec,
                        760.0,
                        &DARK_PALETTE,
                        &mut msgs,
                        &mut dialogs,
                    );
                });
            },
        );
        out.textures_delta.clear();
        let mut galleys = Vec::new();
        collect_galley_positions(&out.shapes, &mut galleys);

        let prov_desc_y = galleys
            .iter()
            .find(|(_, t)| t.starts_with("Click a provider pill"))
            .expect("provider description")
            .0
            .y;
        let prov_pill_y = galleys
            .iter()
            .find(|(_, t)| t == "arch.b4k.dev")
            .expect("first provider pill")
            .0
            .y;
        assert!(
            prov_pill_y > prov_desc_y + 10.0,
            "6-pill SegmentedChoices must stack pills below description in egui: desc_y={prov_desc_y}, pill_y={prov_pill_y}"
        );

        let cf_desc_y = galleys
            .iter()
            .find(|(_, t)| t.starts_with("Import browser clearance"))
            .expect("cloudflare description")
            .0
            .y;
        let cf_btn_y = galleys
            .iter()
            .find(|(_, t)| t == "Import from Browser")
            .expect("first cloudflare button")
            .0
            .y;
        assert!(
            cf_btn_y > cf_desc_y + 10.0,
            "Long ButtonRow must stack buttons below description in egui: desc_y={cf_desc_y}, btn_y={cf_btn_y}"
        );

        let cw_lbl_pos = galleys
            .iter()
            .find(|(_, t)| t == "Card Width Mode")
            .expect("Card Width Mode label")
            .0;
        let cw_pill_pos = galleys
            .iter()
            .find(|(_, t)| t == "Tight")
            .expect("Tight pill")
            .0;
        assert!(
            cw_pill_pos.x > cw_lbl_pos.x + 200.0 && (cw_pill_pos.y - cw_lbl_pos.y).abs() < 28.0,
            "Compact 3-pill SegmentedChoices must remain side-by-side at 760px: lbl={cw_lbl_pos:?}, pill={cw_pill_pos:?}"
        );
    }

    #[test]
    fn test_egui_stepper_always_renders_reset_chip_with_zero_shift_between_default_and_modified() {
        use scry_runtime::{SettingsCardSpec, SettingsControlSpec, SettingsSectionSpec};

        let ctx = egui::Context::default();
        let run_stepper = |is_modified: bool, events: Vec<egui::Event>| -> (Vec<(egui::Pos2, String)>, Vec<usize>) {
            let val_lbl = if is_modified { "14pt" } else { "13pt" };
            let spec = SettingsSectionSpec::new(vec![SettingsCardSpec::new(
                "Typography",
                vec![SettingsControlSpec::simple_stepper(
                    "Post Font Size",
                    Some("Base point size for post cards.".to_string()),
                    val_lbl,
                    Some(10usize),
                    Some(20usize),
                    is_modified.then_some(99usize),
                )],
            )]);
            let mut msgs = Vec::new();
            let mut dialogs = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(820.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        render_settings_section_spec(
                            ui,
                            &spec,
                            760.0,
                            &DARK_PALETTE,
                            &mut msgs,
                            &mut dialogs,
                        );
                    });
                },
            );
            out.textures_delta.clear();
            let mut galleys = Vec::new();
            collect_galley_positions(&out.shapes, &mut galleys);
            (galleys, msgs)
        };

        let (def_galleys, _) = run_stepper(false, Vec::new());
        let (mod_galleys, _) = run_stepper(true, Vec::new());

        let def_reset_pos = def_galleys
            .iter()
            .find(|(_, t)| t == "Reset")
            .expect("Unmodified Stepper must ALWAYS render disabled 'Reset' chip in egui")
            .0;
        let mod_reset_pos = mod_galleys
            .iter()
            .find(|(_, t)| t == "Reset")
            .expect("Modified Stepper must render enabled 'Reset' chip in egui")
            .0;
        assert!(
            (def_reset_pos.x - mod_reset_pos.x).abs() <= 1.0
                && (def_reset_pos.y - mod_reset_pos.y).abs() <= 0.5,
            "Disabled vs enabled Reset chip shifted from {def_reset_pos:?} to {mod_reset_pos:?}"
        );

        // Clicking disabled Reset emits 0 messages; clicking enabled Reset emits [99]!
        let click_pt = egui::pos2(def_reset_pos.x + 8.0, def_reset_pos.y + 4.0);
        let down_ev = vec![
            egui::Event::PointerMoved(click_pt),
            egui::Event::PointerButton {
                pos: click_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let up_ev = vec![
            egui::Event::PointerMoved(click_pt),
            egui::Event::PointerButton {
                pos: click_pt,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let _ = run_stepper(false, Vec::new());
        let _ = run_stepper(false, down_ev.clone());
        let (_, def_msgs) = run_stepper(false, up_ev.clone());
        assert!(def_msgs.is_empty(), "Disabled Reset chip must not emit messages");
        let _ = run_stepper(true, Vec::new());
        let _ = run_stepper(true, down_ev);
        let (_, mod_msgs) = run_stepper(true, up_ev);
        assert_eq!(mod_msgs, vec![99usize]);
    }
}
