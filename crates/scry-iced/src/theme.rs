use scry_core::CustomColors;
use iced::color;
use iced::Color;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppPalette {
    pub bg_base: Color,
    pub bg_surface: Color,
    pub bg_card: Color,
    pub bg_card_alt: Color,
    pub bg_card_hover: Color,
    pub bg_input: Color,
    pub bg_input_alt: Color,
    pub border_color: Color,
    pub border_subtle: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_green: Color,
    pub accent_orange: Color,
    pub danger: Color,
    pub danger_hover: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub match_highlight: Color,
}

pub const DARK_PALETTE: AppPalette = AppPalette {
    bg_base: color!(0x10, 0x12, 0x16),
    bg_surface: color!(0x17, 0x19, 0x22),
    bg_card: color!(0x1f, 0x22, 0x2e),
    bg_card_alt: color!(0x1a, 0x1c, 0x27),
    bg_card_hover: color!(0x27, 0x2a, 0x39),
    bg_input: color!(0x13, 0x14, 0x1c),
    bg_input_alt: color!(0x17, 0x19, 0x23),
    border_color: color!(0x2b, 0x2f, 0x40),
    border_subtle: color!(0x21, 0x25, 0x34),
    accent: color!(0x4c, 0x72, 0xd6),
    accent_hover: color!(0x5d, 0x83, 0xe7),
    accent_green: color!(0x5e, 0xa8, 0x32),
    accent_orange: color!(0xdf, 0x7b, 0x28),
    danger: color!(0xcf, 0x43, 0x43),
    danger_hover: color!(0xe0, 0x53, 0x53),
    text_primary: color!(0xf0, 0xf2, 0xf5),
    text_secondary: color!(0x9a, 0xa1, 0xb5),
    text_muted: color!(0x67, 0x6d, 0x82),
    match_highlight: color!(0xea, 0xa5, 0x26),
};

pub const LIGHT_PALETTE: AppPalette = AppPalette {
    bg_base: color!(0xf5, 0xf6, 0xfa),
    bg_surface: color!(0xff, 0xff, 0xff),
    bg_card: color!(0xee, 0xf0, 0xf6),
    bg_card_alt: color!(0xe4, 0xe7, 0xf0),
    bg_card_hover: color!(0xdc, 0xe0, 0xeb),
    bg_input: color!(0xe6, 0xe9, 0xf2),
    bg_input_alt: color!(0xdc, 0xe0, 0xeb),
    border_color: color!(0xc8, 0xce, 0xde),
    border_subtle: color!(0xd8, 0xdd, 0xeb),
    accent: color!(0x2f, 0x56, 0xb8),
    accent_hover: color!(0x24, 0x44, 0x96),
    accent_green: color!(0x38, 0x82, 0x18),
    accent_orange: color!(0xc9, 0x66, 0x18),
    danger: color!(0xc2, 0x32, 0x32),
    danger_hover: color!(0xa8, 0x25, 0x25),
    text_primary: color!(0x1a, 0x1c, 0x24),
    text_secondary: color!(0x55, 0x5b, 0x6e),
    text_muted: color!(0x80, 0x87, 0x9c),
    match_highlight: color!(0xf0, 0xb0, 0x30),
};

impl Default for AppPalette {
    fn default() -> Self {
        DARK_PALETTE
    }
}

/// Shared shell/modal chrome styling context pairing [`AppPalette`] with the active
/// `ui_font_size` (normalized to `[MIN_UI_FONT_SIZE_PT, MAX_UI_FONT_SIZE_PT]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiChromeContext {
    pub palette: AppPalette,
    pub ui_font_size: u16,
}

impl UiChromeContext {
    /// Creates a chrome styling context with the given `palette` and `ui_font_size`.
    pub fn new(palette: AppPalette, ui_font_size: u16) -> Self {
        Self {
            palette,
            ui_font_size: scry_core::normalize_ui_font_size(ui_font_size),
        }
    }

    /// Creates a chrome styling context using [`scry_core::DEFAULT_UI_FONT_SIZE_PT`].
    pub fn default_for(palette: AppPalette) -> Self {
        Self {
            palette,
            ui_font_size: scry_core::DEFAULT_UI_FONT_SIZE_PT,
        }
    }
}

/// Parses a hex color string like `"#ffffff"` or `"ffffff"` into an `iced::Color`.
pub fn hex_to_color(hex: &str) -> Option<Color> {
    let [r, g, b, a] = scry_core::parse_hex_rgba(hex)?;
    if a == 255 {
        Some(Color::from_rgb8(r, g, b))
    } else {
        Some(Color::from_rgba8(r, g, b, a as f32 / 255.0))
    }
}

/// Converts an `iced::Color` into a hex string like `"#101216"`.
pub fn color_to_hex(color: Color) -> String {
    let r = (color.r * 255.0).round() as u8;
    let g = (color.g * 255.0).round() as u8;
    let b = (color.b * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

/// Extension trait converting [`CustomColors`] to and from [`AppPalette`].
pub trait CustomColorsExt {
    fn from_palette(palette: &AppPalette) -> CustomColors;
    fn to_palette(&self) -> AppPalette;
}

impl CustomColorsExt for CustomColors {
    fn from_palette(p: &AppPalette) -> CustomColors {
        CustomColors {
            bg_base: color_to_hex(p.bg_base),
            bg_surface: color_to_hex(p.bg_surface),
            bg_card: color_to_hex(p.bg_card),
            bg_card_alt: color_to_hex(p.bg_card_alt),
            bg_card_hover: color_to_hex(p.bg_card_hover),
            bg_input: color_to_hex(p.bg_input),
            bg_input_alt: color_to_hex(p.bg_input_alt),
            border_color: color_to_hex(p.border_color),
            border_subtle: color_to_hex(p.border_subtle),
            accent: color_to_hex(p.accent),
            accent_hover: color_to_hex(p.accent_hover),
            accent_green: color_to_hex(p.accent_green),
            accent_orange: color_to_hex(p.accent_orange),
            danger: color_to_hex(p.danger),
            danger_hover: color_to_hex(p.danger_hover),
            text_primary: color_to_hex(p.text_primary),
            text_secondary: color_to_hex(p.text_secondary),
            text_muted: color_to_hex(p.text_muted),
            match_highlight: color_to_hex(p.match_highlight),
        }
    }

    fn to_palette(&self) -> AppPalette {
        let def = DARK_PALETTE;
        AppPalette {
            bg_base: hex_to_color(&self.bg_base).unwrap_or(def.bg_base),
            bg_surface: hex_to_color(&self.bg_surface).unwrap_or(def.bg_surface),
            bg_card: hex_to_color(&self.bg_card).unwrap_or(def.bg_card),
            bg_card_alt: hex_to_color(&self.bg_card_alt).unwrap_or(def.bg_card_alt),
            bg_card_hover: hex_to_color(&self.bg_card_hover).unwrap_or(def.bg_card_hover),
            bg_input: hex_to_color(&self.bg_input).unwrap_or(def.bg_input),
            bg_input_alt: hex_to_color(&self.bg_input_alt).unwrap_or(def.bg_input_alt),
            border_color: hex_to_color(&self.border_color).unwrap_or(def.border_color),
            border_subtle: hex_to_color(&self.border_subtle).unwrap_or(def.border_subtle),
            accent: hex_to_color(&self.accent).unwrap_or(def.accent),
            accent_hover: hex_to_color(&self.accent_hover).unwrap_or(def.accent_hover),
            accent_green: hex_to_color(&self.accent_green).unwrap_or(def.accent_green),
            accent_orange: hex_to_color(&self.accent_orange).unwrap_or(def.accent_orange),
            danger: hex_to_color(&self.danger).unwrap_or(def.danger),
            danger_hover: hex_to_color(&self.danger_hover).unwrap_or(def.danger_hover),
            text_primary: hex_to_color(&self.text_primary).unwrap_or(def.text_primary),
            text_secondary: hex_to_color(&self.text_secondary).unwrap_or(def.text_secondary),
            text_muted: hex_to_color(&self.text_muted).unwrap_or(def.text_muted),
            match_highlight: hex_to_color(&self.match_highlight).unwrap_or(def.match_highlight),
        }
    }
}

/// Resolves a theme name (`"dark"`, `"light"`, `"catppuccin_mocha"`, `"lights_out"`,
/// `"yotsuba_b"`, `"yotsuba"`, `"tomorrow"`, `"custom"`) and optional custom colors into an [`AppPalette`].
pub fn resolve_palette(theme: &str, custom_colors: Option<&CustomColors>) -> AppPalette {
    match theme.trim().to_lowercase().as_str() {
        "dark" => DARK_PALETTE,
        "light" => LIGHT_PALETTE,
        "custom" => custom_colors
            .map(CustomColorsExt::to_palette)
            .unwrap_or(DARK_PALETTE),
        other => {
            if let Some(preset) = scry_core::ThemePreset::from_id(other) {
                preset.colors().to_palette()
            } else {
                DARK_PALETTE
            }
        }
    }
}

/// Converts an [`AppPalette`] into a native [`iced::Theme`] for `iced::daemon::theme`.
pub fn palette_to_iced_theme(name: &str, palette: &AppPalette) -> iced::Theme {
    iced::Theme::custom(
        name.to_string(),
        iced::theme::palette::Seed {
            background: palette.bg_base,
            text: palette.text_primary,
            primary: palette.accent,
            success: palette.accent_green,
            warning: palette.accent_orange,
            danger: palette.danger,
        },
    )
}

pub const BG_BASE: Color = DARK_PALETTE.bg_base;
pub const BG_SURFACE: Color = DARK_PALETTE.bg_surface;
pub const BG_CARD: Color = DARK_PALETTE.bg_card;
pub const BG_CARD_ALT: Color = DARK_PALETTE.bg_card_alt;
pub const BG_CARD_HOVER: Color = DARK_PALETTE.bg_card_hover;
pub const BG_INPUT: Color = DARK_PALETTE.bg_input;
pub const BG_INPUT_ALT: Color = DARK_PALETTE.bg_input_alt;
pub const BORDER_COLOR: Color = DARK_PALETTE.border_color;
pub const BORDER_SUBTLE: Color = DARK_PALETTE.border_subtle;
pub const ACCENT: Color = DARK_PALETTE.accent;
pub const ACCENT_HOVER: Color = DARK_PALETTE.accent_hover;
pub const ACCENT_GREEN: Color = DARK_PALETTE.accent_green;
pub const ACCENT_ORANGE: Color = DARK_PALETTE.accent_orange;
pub const DANGER: Color = DARK_PALETTE.danger;
pub const DANGER_HOVER: Color = DARK_PALETTE.danger_hover;
pub const TEXT_PRIMARY: Color = DARK_PALETTE.text_primary;
pub const TEXT_SECONDARY: Color = DARK_PALETTE.text_secondary;
pub const TEXT_MUTED: Color = DARK_PALETTE.text_muted;
pub const MATCH_HIGHLIGHT: Color = DARK_PALETTE.match_highlight;

/// Semi-transparent neutral selection highlight color so selected text remains legible.
pub fn text_selection_color(palette: &AppPalette) -> Color {
    Color {
        a: 0.28,
        ..palette.text_secondary
    }
}

/// Standard theme-aware styling for all text input widgets.
pub fn text_input_style(
    palette: &AppPalette,
    status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    let p = *palette;
    iced::widget::text_input::Style {
        background: p.bg_input.into(),
        border: iced::Border {
            color: match status {
                iced::widget::text_input::Status::Focused { .. } => p.accent,
                iced::widget::text_input::Status::Hovered => p.border_color,
                _ => p.border_subtle,
            },
            width: 1.0,
            radius: 4.0.into(),
        },
        placeholder: p.text_muted,
        value: p.text_primary,
        selection: text_selection_color(&p),
    }
}

/// Standard theme-aware styling for all text input widgets, highlighting invalid drafts in `palette.danger`.
pub fn validated_text_input_style(
    palette: &AppPalette,
    status: iced::widget::text_input::Status,
    is_invalid: bool,
) -> iced::widget::text_input::Style {
    let mut style = text_input_style(palette, status);
    if is_invalid {
        style.border.color = palette.danger;
        style.border.width = 1.5;
    }
    style
}

/// Standard theme-aware styling for editable multi-line text editor widgets.
pub fn text_editor_style(
    palette: &AppPalette,
    status: iced::widget::text_editor::Status,
) -> iced::widget::text_editor::Style {
    let p = *palette;
    iced::widget::text_editor::Style {
        background: p.bg_input.into(),
        border: iced::Border {
            color: match status {
                iced::widget::text_editor::Status::Focused { .. } => p.accent,
                iced::widget::text_editor::Status::Hovered => p.border_color,
                _ => p.border_subtle,
            },
            width: 1.0,
            radius: 4.0.into(),
        },
        placeholder: p.text_muted,
        value: p.text_primary,
        selection: text_selection_color(&p),
    }
}

/// Standard theme-aware styling for checkbox widgets across Dark, Light, and Custom palettes.
pub fn checkbox_style(
    palette: &AppPalette,
    status: iced::widget::checkbox::Status,
) -> iced::widget::checkbox::Style {
    use iced::widget::checkbox::Status;
    let p = *palette;
    match status {
        Status::Active { is_checked } => iced::widget::checkbox::Style {
            background: (if is_checked { p.accent } else { p.bg_input }).into(),
            icon_color: contrast_text_on_color(&p, p.accent),
            border: iced::Border {
                color: if is_checked { p.accent } else { p.border_color },
                width: 1.0,
                radius: 3.0.into(),
            },
            text_color: Some(p.text_primary),
        },
        Status::Hovered { is_checked } => iced::widget::checkbox::Style {
            background: (if is_checked { p.accent_hover } else { p.bg_card_hover }).into(),
            icon_color: contrast_text_on_color(&p, p.accent_hover),
            border: iced::Border {
                color: if is_checked { p.accent_hover } else { p.accent },
                width: 1.0,
                radius: 3.0.into(),
            },
            text_color: Some(p.text_primary),
        },
        Status::Disabled { is_checked } => iced::widget::checkbox::Style {
            background: (if is_checked { p.border_color } else { p.bg_input }).into(),
            icon_color: p.text_muted,
            border: iced::Border {
                color: p.border_subtle,
                width: 1.0,
                radius: 3.0.into(),
            },
            text_color: Some(p.text_muted),
        },
    }
}

fn srgb_luminance(color: Color) -> f32 {
    fn linearize(ch: f32) -> f32 {
        if ch <= 0.04045 {
            ch / 12.92
        } else {
            ((ch + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linearize(color.r) + 0.7152 * linearize(color.g) + 0.0722 * linearize(color.b)
}

/// Selects the highest-contrast foreground token (`bg_base` vs `text_primary`) from `palette`
/// for text rendered atop `bg` without hardcoding `Color::BLACK`.
pub fn contrast_text_on_color(palette: &AppPalette, bg: Color) -> Color {
    let bg_lum = srgb_luminance(bg);
    let cand_a = palette.bg_base;
    let cand_b = palette.text_primary;
    let lum_a = srgb_luminance(cand_a);
    let lum_b = srgb_luminance(cand_b);
    let ratio_a = (bg_lum.max(lum_a) + 0.05) / (bg_lum.min(lum_a) + 0.05);
    let ratio_b = (bg_lum.max(lum_b) + 0.05) / (bg_lum.min(lum_b) + 0.05);
    if ratio_a >= ratio_b { cand_a } else { cand_b }
}

/// Selects the highest-contrast foreground token (`bg_base` vs `text_primary`) from `palette`
/// for text rendered atop `palette.match_highlight` without hardcoding `Color::BLACK`.
pub fn contrast_text_on_highlight(palette: &AppPalette) -> Color {
    contrast_text_on_color(palette, palette.match_highlight)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::ThemePreset;
    use iced::widget::checkbox::Status;

    #[test]
    fn test_light_and_dark_palettes_match_scry_core_theme_presets() {
        assert_eq!(
            CustomColors::from_palette(&DARK_PALETTE),
            ThemePreset::Dark.colors()
        );
        assert_eq!(
            CustomColors::from_palette(&LIGHT_PALETTE),
            ThemePreset::Light.colors()
        );
    }

    #[test]
    fn test_checkbox_style_uses_palette_text_primary_on_dark_and_light() {
        let dark_unchecked = checkbox_style(&DARK_PALETTE, Status::Active { is_checked: false });
        assert_eq!(dark_unchecked.text_color, Some(DARK_PALETTE.text_primary));
        assert_eq!(dark_unchecked.background, DARK_PALETTE.bg_input.into());

        let dark_checked = checkbox_style(&DARK_PALETTE, Status::Active { is_checked: true });
        assert_eq!(dark_checked.text_color, Some(DARK_PALETTE.text_primary));
        assert_eq!(dark_checked.background, DARK_PALETTE.accent.into());

        let light_unchecked = checkbox_style(&LIGHT_PALETTE, Status::Active { is_checked: false });
        assert_eq!(light_unchecked.text_color, Some(LIGHT_PALETTE.text_primary));
        assert_eq!(light_unchecked.background, LIGHT_PALETTE.bg_input.into());
    }
}
