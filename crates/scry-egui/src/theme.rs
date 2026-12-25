use scry_core::{CustomColors, Size2D, TextMeasurer, ThemePreset};
use egui::{Color32, CornerRadius, FontId, Stroke};

/// Semantic color palette resolved from [`ThemePreset`] or [`CustomColors`] for `scry-egui`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppPalette {
    pub bg_base: Color32,
    pub bg_surface: Color32,
    pub bg_card: Color32,
    pub bg_card_alt: Color32,
    pub bg_card_hover: Color32,
    pub bg_input: Color32,
    pub bg_input_alt: Color32,
    pub border_color: Color32,
    pub border_subtle: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_green: Color32,
    pub accent_orange: Color32,
    pub danger: Color32,
    pub danger_hover: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub match_highlight: Color32,
}

/// Alias for [`AppPalette`] used by `egui` plugin view helpers.
pub type EguiPalette = AppPalette;

pub const DARK_PALETTE: AppPalette = AppPalette {
    bg_base: Color32::from_rgb(0x10, 0x12, 0x16),
    bg_surface: Color32::from_rgb(0x17, 0x19, 0x22),
    bg_card: Color32::from_rgb(0x1f, 0x22, 0x2e),
    bg_card_alt: Color32::from_rgb(0x1a, 0x1c, 0x27),
    bg_card_hover: Color32::from_rgb(0x27, 0x2a, 0x39),
    bg_input: Color32::from_rgb(0x13, 0x14, 0x1c),
    bg_input_alt: Color32::from_rgb(0x17, 0x19, 0x23),
    border_color: Color32::from_rgb(0x2b, 0x2f, 0x40),
    border_subtle: Color32::from_rgb(0x21, 0x25, 0x34),
    accent: Color32::from_rgb(0x4c, 0x72, 0xd6),
    accent_hover: Color32::from_rgb(0x5d, 0x83, 0xe7),
    accent_green: Color32::from_rgb(0x5e, 0xa8, 0x32),
    accent_orange: Color32::from_rgb(0xdf, 0x7b, 0x28),
    danger: Color32::from_rgb(0xcf, 0x43, 0x43),
    danger_hover: Color32::from_rgb(0xe0, 0x53, 0x53),
    text_primary: Color32::from_rgb(0xf0, 0xf2, 0xf5),
    text_secondary: Color32::from_rgb(0x9a, 0xa1, 0xb5),
    text_muted: Color32::from_rgb(0x67, 0x6d, 0x82),
    match_highlight: Color32::from_rgb(0xea, 0xa5, 0x26),
};

pub const LIGHT_PALETTE: AppPalette = AppPalette {
    bg_base: Color32::from_rgb(0xf5, 0xf6, 0xfa),
    bg_surface: Color32::from_rgb(0xff, 0xff, 0xff),
    bg_card: Color32::from_rgb(0xee, 0xf0, 0xf6),
    bg_card_alt: Color32::from_rgb(0xe4, 0xe7, 0xf0),
    bg_card_hover: Color32::from_rgb(0xdc, 0xe0, 0xeb),
    bg_input: Color32::from_rgb(0xe6, 0xe9, 0xf2),
    bg_input_alt: Color32::from_rgb(0xdc, 0xe0, 0xeb),
    border_color: Color32::from_rgb(0xc8, 0xce, 0xde),
    border_subtle: Color32::from_rgb(0xd8, 0xdd, 0xeb),
    accent: Color32::from_rgb(0x2f, 0x56, 0xb8),
    accent_hover: Color32::from_rgb(0x24, 0x44, 0x96),
    accent_green: Color32::from_rgb(0x38, 0x82, 0x18),
    accent_orange: Color32::from_rgb(0xc9, 0x66, 0x18),
    danger: Color32::from_rgb(0xc2, 0x32, 0x32),
    danger_hover: Color32::from_rgb(0xa8, 0x25, 0x25),
    text_primary: Color32::from_rgb(0x1a, 0x1c, 0x24),
    text_secondary: Color32::from_rgb(0x55, 0x5b, 0x6e),
    text_muted: Color32::from_rgb(0x80, 0x87, 0x9c),
    match_highlight: Color32::from_rgb(0xf0, 0xb0, 0x30),
};

impl Default for AppPalette {
    fn default() -> Self {
        DARK_PALETTE
    }
}

/// Parses a `#rrggbb` or `#rrggbbaa` hex string into an [`egui::Color32`].
pub fn hex_to_color32(hex: &str) -> Option<Color32> {
    let [r, g, b, a] = scry_core::parse_hex_rgba(hex)?;
    if a == 255 {
        Some(Color32::from_rgb(r, g, b))
    } else {
        Some(Color32::from_rgba_unmultiplied(r, g, b, a))
    }
}

/// Formats an [`egui::Color32`] into `#rrggbb`.
pub fn color32_to_hex(color: Color32) -> String {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Extension trait converting [`CustomColors`] to and from [`AppPalette`].
pub trait CustomColorsExt {
    fn from_palette(palette: &AppPalette) -> CustomColors;
    fn to_palette(&self) -> AppPalette;
}

impl CustomColorsExt for CustomColors {
    fn from_palette(p: &AppPalette) -> CustomColors {
        CustomColors {
            bg_base: color32_to_hex(p.bg_base),
            bg_surface: color32_to_hex(p.bg_surface),
            bg_card: color32_to_hex(p.bg_card),
            bg_card_alt: color32_to_hex(p.bg_card_alt),
            bg_card_hover: color32_to_hex(p.bg_card_hover),
            bg_input: color32_to_hex(p.bg_input),
            bg_input_alt: color32_to_hex(p.bg_input_alt),
            border_color: color32_to_hex(p.border_color),
            border_subtle: color32_to_hex(p.border_subtle),
            accent: color32_to_hex(p.accent),
            accent_hover: color32_to_hex(p.accent_hover),
            accent_green: color32_to_hex(p.accent_green),
            accent_orange: color32_to_hex(p.accent_orange),
            danger: color32_to_hex(p.danger),
            danger_hover: color32_to_hex(p.danger_hover),
            text_primary: color32_to_hex(p.text_primary),
            text_secondary: color32_to_hex(p.text_secondary),
            text_muted: color32_to_hex(p.text_muted),
            match_highlight: color32_to_hex(p.match_highlight),
        }
    }

    fn to_palette(&self) -> AppPalette {
        let def = DARK_PALETTE;
        AppPalette {
            bg_base: hex_to_color32(&self.bg_base).unwrap_or(def.bg_base),
            bg_surface: hex_to_color32(&self.bg_surface).unwrap_or(def.bg_surface),
            bg_card: hex_to_color32(&self.bg_card).unwrap_or(def.bg_card),
            bg_card_alt: hex_to_color32(&self.bg_card_alt).unwrap_or(def.bg_card_alt),
            bg_card_hover: hex_to_color32(&self.bg_card_hover).unwrap_or(def.bg_card_hover),
            bg_input: hex_to_color32(&self.bg_input).unwrap_or(def.bg_input),
            bg_input_alt: hex_to_color32(&self.bg_input_alt).unwrap_or(def.bg_input_alt),
            border_color: hex_to_color32(&self.border_color).unwrap_or(def.border_color),
            border_subtle: hex_to_color32(&self.border_subtle).unwrap_or(def.border_subtle),
            accent: hex_to_color32(&self.accent).unwrap_or(def.accent),
            accent_hover: hex_to_color32(&self.accent_hover).unwrap_or(def.accent_hover),
            accent_green: hex_to_color32(&self.accent_green).unwrap_or(def.accent_green),
            accent_orange: hex_to_color32(&self.accent_orange).unwrap_or(def.accent_orange),
            danger: hex_to_color32(&self.danger).unwrap_or(def.danger),
            danger_hover: hex_to_color32(&self.danger_hover).unwrap_or(def.danger_hover),
            text_primary: hex_to_color32(&self.text_primary).unwrap_or(def.text_primary),
            text_secondary: hex_to_color32(&self.text_secondary).unwrap_or(def.text_secondary),
            text_muted: hex_to_color32(&self.text_muted).unwrap_or(def.text_muted),
            match_highlight: hex_to_color32(&self.match_highlight).unwrap_or(def.match_highlight),
        }
    }
}

/// Resolves a theme preset name or `"custom"` + [`CustomColors`] into an [`AppPalette`].
pub fn resolve_palette(theme: &str, custom_colors: Option<&CustomColors>) -> AppPalette {
    match theme.trim().to_ascii_lowercase().as_str() {
        "dark" => DARK_PALETTE,
        "light" => LIGHT_PALETTE,
        "custom" => custom_colors
            .map(CustomColorsExt::to_palette)
            .unwrap_or(DARK_PALETTE),
        other => ThemePreset::from_id(other)
            .map(|p| p.colors().to_palette())
            .unwrap_or(DARK_PALETTE),
    }
}

fn srgb_luminance(color: Color32) -> f32 {
    fn linearize(ch: u8) -> f32 {
        let v = f32::from(ch) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    0.2126 * linearize(r) + 0.7152 * linearize(g) + 0.0722 * linearize(b)
}

/// Selects the highest-contrast foreground token (`bg_base` vs `text_primary`) for text atop `bg`.
pub fn contrast_text_on_color(palette: &AppPalette, bg: Color32) -> Color32 {
    let bg_lum = srgb_luminance(bg);
    let cand_a = palette.bg_base;
    let cand_b = palette.text_primary;
    let lum_a = srgb_luminance(cand_a);
    let lum_b = srgb_luminance(cand_b);
    let ratio_a = (bg_lum.max(lum_a) + 0.05) / (bg_lum.min(lum_a) + 0.05);
    let ratio_b = (bg_lum.max(lum_b) + 0.05) / (bg_lum.min(lum_b) + 0.05);
    if ratio_a >= ratio_b { cand_a } else { cand_b }
}

/// Highest-contrast foreground token for text atop `palette.match_highlight`.
pub fn contrast_text_on_highlight(palette: &AppPalette) -> Color32 {
    contrast_text_on_color(palette, palette.match_highlight)
}

/// Semi-transparent neutral selection highlight color so selected text remains legible.
pub fn text_selection_color(palette: &AppPalette) -> Color32 {
    let [r, g, b, _] = palette.text_secondary.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, 72)
}

/// Maps semantic [`AppPalette`] tokens onto native [`egui::Visuals`].
pub fn palette_to_visuals(palette: &AppPalette) -> egui::Visuals {
    let is_dark = srgb_luminance(palette.bg_base) < 0.5;
    let mut v = if is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    v.text_options.font_hinting = true;
    v.text_options.subpixel_binning = true;
    v.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Off;

    v.override_text_color = None;
    v.panel_fill = palette.bg_base;
    v.window_fill = palette.bg_surface;
    v.extreme_bg_color = palette.bg_input;
    v.faint_bg_color = palette.bg_card_alt;
    v.code.bg_color = palette.bg_input_alt;
    v.hyperlink_color = palette.accent;
    v.warn_fg_color = palette.accent_orange;
    v.error_fg_color = palette.danger;
    v.window_stroke = Stroke::new(1.0, palette.border_color);
    v.window_corner_radius = CornerRadius::same(6);
    v.selection = egui::style::Selection {
        bg_fill: text_selection_color(palette),
        stroke: Stroke::new(1.0, palette.accent),
    };
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);

    v.widgets.noninteractive.bg_fill = palette.bg_surface;
    v.widgets.noninteractive.weak_bg_fill = palette.bg_surface;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.border_subtle);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.text_primary);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    v.widgets.inactive.bg_fill = palette.bg_input;
    v.widgets.inactive.weak_bg_fill = palette.bg_card;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border_color);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text_primary);
    v.widgets.inactive.corner_radius = CornerRadius::same(4);

    v.widgets.hovered.bg_fill = palette.bg_card_hover;
    v.widgets.hovered.weak_bg_fill = palette.bg_card_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent_hover);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, palette.text_primary);
    v.widgets.hovered.corner_radius = CornerRadius::same(4);

    v.widgets.active.bg_fill = palette.accent;
    v.widgets.active.weak_bg_fill = palette.accent;
    v.widgets.active.bg_stroke = Stroke::new(1.0, palette.accent_hover);
    v.widgets.active.fg_stroke =
        Stroke::new(1.0, contrast_text_on_color(palette, palette.accent));
    v.widgets.active.corner_radius = CornerRadius::same(4);

    v.widgets.open.bg_fill = palette.bg_card_hover;
    v.widgets.open.weak_bg_fill = palette.bg_card_hover;
    v.widgets.open.bg_stroke = Stroke::new(1.0, palette.accent);
    v.widgets.open.fg_stroke = Stroke::new(1.0, palette.text_primary);
    v.widgets.open.corner_radius = CornerRadius::same(4);

    v
}

/// Applies crisp integer-point [`egui::TextStyle`] defaults (`Small = 11`, `Monospace = 12`,
/// `Body = 13`, `Button = 13`, `Heading = 18`) onto `style` so glyphs never default to `egui`'s
/// fractional `12.5pt` size at `1.0x` DPI.
pub fn apply_typography_to_style(style: &mut egui::Style) {
    apply_typography_with_size_to_style(style, scry_core::DEFAULT_UI_FONT_SIZE_PT);
}

/// Applies crisp integer-point [`egui::TextStyle`] sizes derived from `ui_font_size_pt`
/// (`Body = Button = pt`, `Monospace = max(8, pt - 1)`, `Small = max(8, pt - 2)`, `Heading = pt + 5`).
pub fn apply_typography_with_size_to_style(style: &mut egui::Style, ui_font_size_pt: u16) {
    use egui::{FontFamily, FontId, TextStyle};
    let body = f32::from(scry_core::normalize_ui_font_size(ui_font_size_pt));
    let small = (body - 2.0).max(8.0);
    let mono = (body - 1.0).max(8.0);
    let heading = body + 5.0;
    style
        .text_styles
        .insert(TextStyle::Small, FontId::new(small, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(mono, FontFamily::Monospace),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(body, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(body, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(heading, FontFamily::Proportional),
    );
}

/// Named UI chrome font point sizes derived from `ui`'s active [`egui::TextStyle::Body`]
/// (`body = 13.0, control = 12.0, small = 11.0, title = 14.0` at the default `13pt` UI Chrome Font Size).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiChromeFontSizes {
    /// Standard chrome body text (`body`, default `13.0`).
    pub body: f32,
    /// Toolbar/modal button and control label text (`(body - 1.0).max(8.0)`, default `12.0`).
    pub control: f32,
    /// Secondary captions, pills, and compact badges (`(body - 2.0).max(8.0)`, default `11.0`).
    pub small: f32,
    /// Modal/section title headers (`body + 1.0`, default `14.0`).
    pub title: f32,
}

/// Returns named UI chrome font sizes derived from `ui`'s active [`egui::TextStyle::Body`]
/// (`body = 13.0, control = 12.0, small = 11.0, title = 14.0` at the default `13pt` UI Chrome Font Size).
pub fn ui_chrome_font_sizes(ui: &egui::Ui) -> UiChromeFontSizes {
    let body = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .map_or(f32::from(scry_core::DEFAULT_UI_FONT_SIZE_PT), |f| f.size)
        .round()
        .max(8.0);
    UiChromeFontSizes {
        body,
        control: (body - 1.0).max(8.0),
        small: (body - 2.0).max(8.0),
        title: body + 1.0,
    }
}

/// Applies an [`AppPalette`] onto an [`egui::Style`] in place, initializing default integer-point
/// typography only when `style` still holds `egui`'s fractional `12.5pt` default (preserving any
/// custom `ui_font_size` already applied via [`apply_typography_with_size_to_style`]).
pub fn apply_palette_to_style(style: &mut egui::Style, palette: &AppPalette) {
    let cur_body = style
        .text_styles
        .get(&egui::TextStyle::Body)
        .map_or(12.5, |f| f.size);
    if (cur_body - cur_body.round()).abs() > 0.05 {
        apply_typography_to_style(style);
    }
    style.animation_time = 0.0;
    style.visuals = palette_to_visuals(palette);
    // Match `scry-iced`'s low-contrast slim scrollbar aesthetic instead of egui's bright
    // `fg_stroke` (`text_primary`) handle color.
    style.spacing.scroll.foreground_color = false;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.bar_inner_margin = 4.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
}

/// Applies [`scry_core::ScrollPrefs`] onto an [`egui::Style`] in place.
pub fn apply_scroll_prefs_to_style(style: &mut egui::Style, prefs: scry_core::ScrollPrefs) {
    apply_scroll_settings_to_style(style, prefs.smooth_wheel, prefs.smooth_keyboard);
}

/// Applies smooth-scrolling preferences onto an [`egui::Style`] in place.
///
/// When `smooth_wheel_scrolling` is `false` (default), kinetic coasting and edge rubber-banding
/// are disabled for crisp 1:1 edge stops. When `smooth_keyboard_scrolling` is `false` (default),
/// `style.scroll_animation` is set to [`egui::style::ScrollAnimation::none()`] so programmatic
/// `scroll_to_*` and `scroll_with_delta` calls snap instantaneously.
pub fn apply_scroll_settings_to_style(
    style: &mut egui::Style,
    smooth_wheel_scrolling: bool,
    smooth_keyboard_scrolling: bool,
) {
    if smooth_wheel_scrolling {
        style.spacing.scroll.kinetic = egui::style::KineticScrollStyle::default();
    } else {
        style.spacing.scroll.kinetic.decay_time = 0.0;
        style.spacing.scroll.kinetic.rubber_band = false;
    }
    style.scroll_animation = if smooth_keyboard_scrolling {
        egui::style::ScrollAnimation::default()
    } else {
        egui::style::ScrollAnimation::none()
    };
}

/// Relative line-height multiplier (`1.375`) for multi-line body and comment paragraphs,
/// matching the `1.375x` paragraph rhythm (`18px` at `13pt`) of the desktop shell.
pub const BODY_LINE_HEIGHT_FACTOR: f32 = 1.375;

/// Computes the pixel-rounded logical line height for body or comment text at `font_size`.
#[inline]
pub fn body_line_height(font_size: f32) -> f32 {
    (font_size.max(8.0) * BODY_LINE_HEIGHT_FACTOR).round()
}

/// [`scry_core::TextMeasurer`] backed by [`egui::Context::fonts_mut`] for `Tight` card width math.
pub struct EguiTextMeasurer<'a>(pub &'a egui::Context);

impl TextMeasurer for EguiTextMeasurer<'_> {
    fn measure_text(&self, text: &str, font_size: f32, max_width: f32) -> Size2D {
        if text.is_empty() {
            return Size2D::new(0.0, 0.0);
        }
        let wrap_w = if max_width.is_finite() {
            max_width.max(1.0)
        } else {
            f32::INFINITY
        };
        let eff_size = font_size.max(1.0);
        let mut job = egui::text::LayoutJob::single_section(
            text.to_string(),
            egui::TextFormat {
                font_id: FontId::proportional(eff_size),
                line_height: Some(body_line_height(eff_size)),
                color: Color32::WHITE,
                ..Default::default()
            },
        );
        job.wrap.max_width = wrap_w;
        let sz = self.0.fonts_mut(|f| f.layout_job(job).size());
        Size2D::new(sz.x, sz.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_to_visuals_sets_pointing_hand_interact_cursor_for_clickable_controls() {
        let dark_v = palette_to_visuals(&DARK_PALETTE);
        let light_v = palette_to_visuals(&LIGHT_PALETTE);
        assert_eq!(
            dark_v.interact_cursor,
            Some(egui::CursorIcon::PointingHand)
        );
        assert_eq!(
            light_v.interact_cursor,
            Some(egui::CursorIcon::PointingHand)
        );
    }

    #[test]
    fn ui_chrome_font_sizes_returns_named_scaled_fields() {
        let ctx = egui::Context::default();
        let raw_input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            predicted_dt: 1.0 / 60.0,
            ..Default::default()
        };
        let mut default_sizes = None;
        let mut out = ctx.run_ui(raw_input(), |ui| {
            apply_typography_to_style(ui.style_mut());
            default_sizes = Some(ui_chrome_font_sizes(ui));
        });
        out.textures_delta.clear();
        assert_eq!(
            default_sizes,
            Some(UiChromeFontSizes {
                body: 13.0,
                control: 12.0,
                small: 11.0,
                title: 14.0,
            })
        );

        let mut large_sizes = None;
        let mut out = ctx.run_ui(raw_input(), |ui| {
            apply_typography_with_size_to_style(ui.style_mut(), 18);
            large_sizes = Some(ui_chrome_font_sizes(ui));
        });
        out.textures_delta.clear();
        assert_eq!(
            large_sizes,
            Some(UiChromeFontSizes {
                body: 18.0,
                control: 17.0,
                small: 16.0,
                title: 19.0,
            })
        );
    }
}
