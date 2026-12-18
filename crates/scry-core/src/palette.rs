use serde::{Deserialize, Serialize};

/// Serializable 19-token hex palette configuration shared by browser shells and host settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomColors {
    pub bg_base: String,
    pub bg_surface: String,
    pub bg_card: String,
    pub bg_card_alt: String,
    pub bg_card_hover: String,
    pub bg_input: String,
    pub bg_input_alt: String,
    pub border_color: String,
    pub border_subtle: String,
    pub accent: String,
    pub accent_hover: String,
    pub accent_green: String,
    pub accent_orange: String,
    pub danger: String,
    pub danger_hover: String,
    pub text_primary: String,
    pub text_secondary: String,
    pub text_muted: String,
    pub match_highlight: String,
}

impl Default for CustomColors {
    fn default() -> Self {
        ThemePreset::Dark.colors()
    }
}

impl CustomColors {
    pub const FIELD_NAMES: &'static [(&'static str, &'static str)] = &[
        ("bg_base", "Base Background"),
        ("bg_surface", "Surface Background"),
        ("bg_card", "Card Background"),
        ("bg_card_alt", "Card Alt Background"),
        ("bg_card_hover", "Card Hover Background"),
        ("bg_input", "Input Background"),
        ("bg_input_alt", "Input Alt Background"),
        ("border_color", "Border"),
        ("border_subtle", "Subtle Border"),
        ("accent", "Accent"),
        ("accent_hover", "Accent Hover"),
        ("accent_green", "Green / Quote"),
        ("accent_orange", "Orange / Alert"),
        ("danger", "Danger"),
        ("danger_hover", "Danger Hover"),
        ("text_primary", "Primary Text"),
        ("text_secondary", "Secondary Text"),
        ("text_muted", "Muted Text"),
        ("match_highlight", "Search Match Highlight"),
    ];

    /// Grouped semantic token metadata (`(group_title, &[(field_key, field_label)])`) for settings UIs.
    pub const GROUPS: &'static [(&'static str, &'static [(&'static str, &'static str)])] = &[
        (
            "Backgrounds",
            &[
                ("bg_base", "Base Canvas"),
                ("bg_surface", "Surface / Chrome"),
                ("bg_card", "Card (Even)"),
                ("bg_card_alt", "Card (Odd)"),
                ("bg_card_hover", "Card Hover"),
                ("bg_input", "Input Background"),
                ("bg_input_alt", "Input Alt"),
            ],
        ),
        (
            "Borders",
            &[
                ("border_color", "Primary Border"),
                ("border_subtle", "Subtle Border"),
            ],
        ),
        (
            "Text",
            &[
                ("text_primary", "Primary Text"),
                ("text_secondary", "Secondary Text"),
                ("text_muted", "Muted Text"),
            ],
        ),
        (
            "Accents & Status",
            &[
                ("accent", "Primary Accent"),
                ("accent_hover", "Accent Hover"),
                ("accent_green", "Green / Quote"),
                ("accent_orange", "Orange / Alert"),
                ("danger", "Danger"),
                ("danger_hover", "Danger Hover"),
                ("match_highlight", "Search Match"),
            ],
        ),
    ];

    /// Validates and normalizes a 6- or 8-digit hex color string (`"#rrggbb"`, `"rrggbb"`, `"#rrggbbaa"`).
    pub fn normalize_hex_color(raw: &str) -> Option<String> {
        let clean = raw.trim().trim_start_matches('#');
        if (clean.len() == 6 || clean.len() == 8) && clean.chars().all(|c| c.is_ascii_hexdigit()) {
            Some(format!("#{}", clean.to_ascii_lowercase()))
        } else {
            None
        }
    }

    pub fn is_valid_hex_color(raw: &str) -> bool {
        Self::normalize_hex_color(raw).is_some()
    }

    pub fn get_field(&self, field: &str) -> Option<&str> {
        match field {
            "bg_base" => Some(&self.bg_base),
            "bg_surface" => Some(&self.bg_surface),
            "bg_card" => Some(&self.bg_card),
            "bg_card_alt" => Some(&self.bg_card_alt),
            "bg_card_hover" => Some(&self.bg_card_hover),
            "bg_input" => Some(&self.bg_input),
            "bg_input_alt" => Some(&self.bg_input_alt),
            "border_color" => Some(&self.border_color),
            "border_subtle" => Some(&self.border_subtle),
            "accent" => Some(&self.accent),
            "accent_hover" => Some(&self.accent_hover),
            "accent_green" => Some(&self.accent_green),
            "accent_orange" => Some(&self.accent_orange),
            "danger" => Some(&self.danger),
            "danger_hover" => Some(&self.danger_hover),
            "text_primary" => Some(&self.text_primary),
            "text_secondary" => Some(&self.text_secondary),
            "text_muted" => Some(&self.text_muted),
            "match_highlight" => Some(&self.match_highlight),
            _ => None,
        }
    }

    /// Updates a named color token field on [`CustomColors`], returning `true` if `field` is valid.
    pub fn set_field(&mut self, field: &str, value: String) -> bool {
        match field {
            "bg_base" => self.bg_base = value,
            "bg_surface" => self.bg_surface = value,
            "bg_card" => self.bg_card = value,
            "bg_card_alt" => self.bg_card_alt = value,
            "bg_card_hover" => self.bg_card_hover = value,
            "bg_input" => self.bg_input = value,
            "bg_input_alt" => self.bg_input_alt = value,
            "border_color" => self.border_color = value,
            "border_subtle" => self.border_subtle = value,
            "accent" => self.accent = value,
            "accent_hover" => self.accent_hover = value,
            "accent_green" => self.accent_green = value,
            "accent_orange" => self.accent_orange = value,
            "danger" => self.danger = value,
            "danger_hover" => self.danger_hover = value,
            "text_primary" => self.text_primary = value,
            "text_secondary" => self.text_secondary = value,
            "text_muted" => self.text_muted = value,
            "match_highlight" => self.match_highlight = value,
            _ => return false,
        }
        true
    }
}

/// Built-in toolkit-independent named theme presets available globally or as per-plugin overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePreset {
    Dark,
    Light,
    CatppuccinMocha,
    TokyoNight,
    ArcDark,
    LightsOut,
    YotsubaB,
    Yotsuba,
    Tomorrow,
    Photon,
}

impl ThemePreset {
    pub const ALL: &'static [Self] = &[
        Self::Dark,
        Self::Light,
        Self::CatppuccinMocha,
        Self::TokyoNight,
        Self::ArcDark,
        Self::LightsOut,
        Self::YotsubaB,
        Self::Yotsuba,
        Self::Tomorrow,
        Self::Photon,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::CatppuccinMocha => "catppuccin_mocha",
            Self::TokyoNight => "tokyo_night",
            Self::ArcDark => "arc_dark",
            Self::LightsOut => "lights_out",
            Self::YotsubaB => "yotsuba_b",
            Self::Yotsuba => "yotsuba",
            Self::Tomorrow => "tomorrow",
            Self::Photon => "photon",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::TokyoNight => "Tokyo Night",
            Self::ArcDark => "Arc Dark",
            Self::LightsOut => "Lights Out (OLED)",
            Self::YotsubaB => "Classic Blue (Yotsuba B)",
            Self::Yotsuba => "Warm Cream (Yotsuba)",
            Self::Tomorrow => "Tomorrow Dark",
            Self::Photon => "Photon",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            "catppuccin_mocha" | "catppuccin" => Some(Self::CatppuccinMocha),
            "tokyo_night" | "tokyo-night" | "tokyonight" => Some(Self::TokyoNight),
            "arc_dark" | "arc-dark" | "arcdark" => Some(Self::ArcDark),
            "lights_out" | "oled" => Some(Self::LightsOut),
            "yotsuba_b" => Some(Self::YotsubaB),
            "yotsuba" => Some(Self::Yotsuba),
            "tomorrow" => Some(Self::Tomorrow),
            "photon" => Some(Self::Photon),
            _ => None,
        }
    }

    pub fn colors(self) -> CustomColors {
        match self {
            Self::Dark => CustomColors {
                bg_base: "#101216".to_string(),
                bg_surface: "#171922".to_string(),
                bg_card: "#1f222e".to_string(),
                bg_card_alt: "#1a1c27".to_string(),
                bg_card_hover: "#272a39".to_string(),
                bg_input: "#13141c".to_string(),
                bg_input_alt: "#171923".to_string(),
                border_color: "#2b2f40".to_string(),
                border_subtle: "#212534".to_string(),
                accent: "#4c72d6".to_string(),
                accent_hover: "#5d83e7".to_string(),
                accent_green: "#5ea832".to_string(),
                accent_orange: "#df7b28".to_string(),
                danger: "#cf4343".to_string(),
                danger_hover: "#e05353".to_string(),
                text_primary: "#f0f2f5".to_string(),
                text_secondary: "#9aa1b5".to_string(),
                text_muted: "#676d82".to_string(),
                match_highlight: "#eaa526".to_string(),
            },
            Self::Light => CustomColors {
                bg_base: "#f5f6fa".to_string(),
                bg_surface: "#ffffff".to_string(),
                bg_card: "#eef0f6".to_string(),
                bg_card_alt: "#e4e7f0".to_string(),
                bg_card_hover: "#dce0eb".to_string(),
                bg_input: "#e6e9f2".to_string(),
                bg_input_alt: "#dce0eb".to_string(),
                border_color: "#c8cede".to_string(),
                border_subtle: "#d8ddeb".to_string(),
                accent: "#2f56b8".to_string(),
                accent_hover: "#244496".to_string(),
                accent_green: "#388218".to_string(),
                accent_orange: "#c96618".to_string(),
                danger: "#c23232".to_string(),
                danger_hover: "#a82525".to_string(),
                text_primary: "#1a1c24".to_string(),
                text_secondary: "#555b6e".to_string(),
                text_muted: "#80879c".to_string(),
                match_highlight: "#f0b030".to_string(),
            },
            Self::CatppuccinMocha => CustomColors {
                bg_base: "#1e1e2e".to_string(),
                bg_surface: "#181825".to_string(),
                bg_card: "#313244".to_string(),
                bg_card_alt: "#282938".to_string(),
                bg_card_hover: "#45475a".to_string(),
                bg_input: "#11111b".to_string(),
                bg_input_alt: "#181825".to_string(),
                border_color: "#45475a".to_string(),
                border_subtle: "#313244".to_string(),
                accent: "#89b4fa".to_string(),
                accent_hover: "#b4befe".to_string(),
                accent_green: "#a6e3a1".to_string(),
                accent_orange: "#fab387".to_string(),
                danger: "#f38ba8".to_string(),
                danger_hover: "#eba0ac".to_string(),
                text_primary: "#cdd6f4".to_string(),
                text_secondary: "#a6adc8".to_string(),
                text_muted: "#6c7086".to_string(),
                match_highlight: "#f9e2af".to_string(),
            },
            Self::TokyoNight => CustomColors {
                bg_base: "#1a1b26".to_string(),
                bg_surface: "#16161e".to_string(),
                bg_card: "#24283b".to_string(),
                bg_card_alt: "#1f2335".to_string(),
                bg_card_hover: "#292e42".to_string(),
                bg_input: "#13141c".to_string(),
                bg_input_alt: "#1b1d2b".to_string(),
                border_color: "#3b4261".to_string(),
                border_subtle: "#292e42".to_string(),
                accent: "#7aa2f7".to_string(),
                accent_hover: "#89b4fa".to_string(),
                accent_green: "#9ece6a".to_string(),
                accent_orange: "#ff9e64".to_string(),
                danger: "#f7768e".to_string(),
                danger_hover: "#ff8fa3".to_string(),
                text_primary: "#c0caf5".to_string(),
                text_secondary: "#a9b1d6".to_string(),
                text_muted: "#565f89".to_string(),
                match_highlight: "#e0af68".to_string(),
            },
            Self::ArcDark => CustomColors {
                bg_base: "#2f343f".to_string(),
                bg_surface: "#2b2e39".to_string(),
                bg_card: "#383c4a".to_string(),
                bg_card_alt: "#353945".to_string(),
                bg_card_hover: "#404552".to_string(),
                bg_input: "#252932".to_string(),
                bg_input_alt: "#2c303a".to_string(),
                border_color: "#4b5162".to_string(),
                border_subtle: "#3e4350".to_string(),
                accent: "#5294e2".to_string(),
                accent_hover: "#6aa5eb".to_string(),
                accent_green: "#6cc070".to_string(),
                accent_orange: "#f29e4c".to_string(),
                danger: "#e05252".to_string(),
                danger_hover: "#eb6a6a".to_string(),
                text_primary: "#d3dae3".to_string(),
                text_secondary: "#a6aebc".to_string(),
                text_muted: "#7c818c".to_string(),
                match_highlight: "#f0c674".to_string(),
            },
            Self::LightsOut => CustomColors {
                bg_base: "#000000".to_string(),
                bg_surface: "#08080a".to_string(),
                bg_card: "#121316".to_string(),
                bg_card_alt: "#0c0d10".to_string(),
                bg_card_hover: "#1a1c21".to_string(),
                bg_input: "#08090c".to_string(),
                bg_input_alt: "#101217".to_string(),
                border_color: "#262930".to_string(),
                border_subtle: "#181a1f".to_string(),
                accent: "#1d9bf0".to_string(),
                accent_hover: "#3eaef7".to_string(),
                accent_green: "#00ba7c".to_string(),
                accent_orange: "#ff7a00".to_string(),
                danger: "#f4212e".to_string(),
                danger_hover: "#ff424e".to_string(),
                text_primary: "#e7e9ea".to_string(),
                text_secondary: "#8b98a5".to_string(),
                text_muted: "#536471".to_string(),
                match_highlight: "#ffd400".to_string(),
            },
            Self::YotsubaB => CustomColors {
                bg_base: "#eef2ff".to_string(),
                bg_surface: "#e0e5f6".to_string(),
                bg_card: "#d6daf0".to_string(),
                bg_card_alt: "#dfe3f5".to_string(),
                bg_card_hover: "#c9cfe9".to_string(),
                bg_input: "#ffffff".to_string(),
                bg_input_alt: "#f3f5fc".to_string(),
                border_color: "#b7c5d9".to_string(),
                border_subtle: "#c8d2e3".to_string(),
                accent: "#34345c".to_string(),
                accent_hover: "#dd0000".to_string(),
                accent_green: "#789922".to_string(),
                accent_orange: "#af0a0f".to_string(),
                danger: "#d00000".to_string(),
                danger_hover: "#a00000".to_string(),
                text_primary: "#000000".to_string(),
                text_secondary: "#34345c".to_string(),
                text_muted: "#5d647a".to_string(),
                match_highlight: "#f0d070".to_string(),
            },
            Self::Yotsuba => CustomColors {
                bg_base: "#ffffee".to_string(),
                bg_surface: "#f6e7d0".to_string(),
                bg_card: "#f0e0d6".to_string(),
                bg_card_alt: "#f7eae1".to_string(),
                bg_card_hover: "#e6d2c5".to_string(),
                bg_input: "#ffffff".to_string(),
                bg_input_alt: "#faf2ec".to_string(),
                border_color: "#d9bfb7".to_string(),
                border_subtle: "#e6cfc8".to_string(),
                accent: "#800000".to_string(),
                accent_hover: "#aa0000".to_string(),
                accent_green: "#789922".to_string(),
                accent_orange: "#cc5500".to_string(),
                danger: "#cc0000".to_string(),
                danger_hover: "#990000".to_string(),
                text_primary: "#800000".to_string(),
                text_secondary: "#5a2222".to_string(),
                text_muted: "#886060".to_string(),
                match_highlight: "#f2ca52".to_string(),
            },
            Self::Tomorrow => CustomColors {
                bg_base: "#1d1f21".to_string(),
                bg_surface: "#232629".to_string(),
                bg_card: "#282a2e".to_string(),
                bg_card_alt: "#24262a".to_string(),
                bg_card_hover: "#32353a".to_string(),
                bg_input: "#16181a".to_string(),
                bg_input_alt: "#1d1f21".to_string(),
                border_color: "#373b41".to_string(),
                border_subtle: "#2d3036".to_string(),
                accent: "#81a2be".to_string(),
                accent_hover: "#9ab8d1".to_string(),
                accent_green: "#b5bd68".to_string(),
                accent_orange: "#de935f".to_string(),
                danger: "#cc6666".to_string(),
                danger_hover: "#d97a7a".to_string(),
                text_primary: "#c5c8c6".to_string(),
                text_secondary: "#969896".to_string(),
                text_muted: "#707880".to_string(),
                match_highlight: "#f0c674".to_string(),
            },
            Self::Photon => CustomColors {
                bg_base: "#eeeeee".to_string(),
                bg_surface: "#e4e4e4".to_string(),
                bg_card: "#dddddd".to_string(),
                bg_card_alt: "#e3e3e3".to_string(),
                bg_card_hover: "#d2d2d2".to_string(),
                bg_input: "#ffffff".to_string(),
                bg_input_alt: "#f4f4f4".to_string(),
                border_color: "#cccccc".to_string(),
                border_subtle: "#d6d6d6".to_string(),
                accent: "#ff6600".to_string(),
                accent_hover: "#e05500".to_string(),
                accent_green: "#789922".to_string(),
                accent_orange: "#ff6600".to_string(),
                danger: "#cc0000".to_string(),
                danger_hover: "#990000".to_string(),
                text_primary: "#333333".to_string(),
                text_secondary: "#555555".to_string(),
                text_muted: "#777777".to_string(),
                match_highlight: "#ffaa33".to_string(),
            },
        }
    }
}

fn blend_srgba_pct(a: [u8; 4], b: [u8; 4], wa_pct: u16) -> [u8; 4] {
    let wa = wa_pct.min(100);
    let wb = 100 - wa;
    let mix = |ca: u8, cb: u8| -> u8 {
        ((u32::from(ca) * u32::from(wa) + u32::from(cb) * u32::from(wb) + 50) / 100) as u8
    };
    [
        mix(a[0], b[0]),
        mix(a[1], b[1]),
        mix(a[2], b[2]),
        mix(a[3], b[3]),
    ]
}

/// Computes a calm, theme-harmonized sRGBA (`[r, g, b, a]`, unmultiplied) color for inline
/// quote links (`>>12345`, `>>>/board/12345`) purely from semantic palette tokens, shifting
/// `accent` subtly (`35%`) toward `danger` and lifting `12%` toward `text_primary` for legibility.
///
/// Produces a calm lavender/violet on dark themes (avoiding harsh pastel pink from `danger_hover`
/// on Tokyo Night / Catppuccin) and a subtle crimson/plum shift from `accent` on light themes
/// such as Yotsuba, Yotsuba B, and Light.
pub fn quote_link_color_rgba(
    accent: [u8; 4],
    danger: [u8; 4],
    text_primary: [u8; 4],
) -> [u8; 4] {
    let shifted = blend_srgba_pct(accent, danger, 65);
    blend_srgba_pct(shifted, text_primary, 88)
}

/// Computes a theme-harmonized recessed sRGBA (`[r, g, b, a]`, unmultiplied) surface color for
/// an inline nested reply card or embedded quote sub-card purely from card/surface palette tokens
/// (never `bg_input`, which is pure white on light themes like Yotsuba, Yotsuba B, and Photon).
///
/// - Dark palettes (BT.601 sRGB luminance of `bg_card` `< 0.5`): blends `bg_card_alt` toward
///   `bg_base` (`55%` `bg_card_alt` for primary `is_alt = false`, `80%` for alternate `is_alt = true`).
/// - Light palettes (BT.601 sRGB luminance of `bg_card` `>= 0.5`): blends `bg_card_hover` toward
///   `bg_card` (`75%` `bg_card_hover` for primary `is_alt = false`, `25%` for alternate `is_alt = true`).
pub fn nested_card_surface_rgba(
    bg_base: [u8; 4],
    bg_card: [u8; 4],
    bg_card_alt: [u8; 4],
    bg_card_hover: [u8; 4],
    is_alt: bool,
) -> [u8; 4] {
    let card_luma_255 =
        0.299 * f32::from(bg_card[0]) + 0.587 * f32::from(bg_card[1]) + 0.114 * f32::from(bg_card[2]);
    if card_luma_255 < 127.5 {
        let wa = if is_alt { 80 } else { 55 };
        blend_srgba_pct(bg_card_alt, bg_base, wa)
    } else {
        let wa = if is_alt { 25 } else { 75 };
        blend_srgba_pct(bg_card_hover, bg_card, wa)
    }
}

/// Resolves a theme identifier (`"dark"`, `"light"`, `"yotsuba_b"`, `"lights_out"`, `"custom"`, etc.)
/// into its 19-token [`CustomColors`] representation.
pub fn resolve_theme_colors(theme: &str, custom: Option<&CustomColors>) -> CustomColors {
    if theme.trim().eq_ignore_ascii_case("custom") {
        return custom.cloned().unwrap_or_default();
    }
    if let Some(preset) = ThemePreset::from_id(theme) {
        return preset.colors();
    }
    ThemePreset::Dark.colors()
}

/// Parses a 6- or 8-digit hex color string (`"#rrggbb"`, `"rrggbb"`, `"#rrggbbaa"`) into `[r, g, b, a]`.
pub fn parse_hex_rgba(raw: &str) -> Option<[u8; 4]> {
    let clean = raw.trim().trim_start_matches('#');
    if !clean.is_ascii() {
        return None;
    }
    match clean.len() {
        6 => {
            let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
            let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
            let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
            Some([r, g, b, 255])
        }
        8 => {
            let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
            let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
            let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
            let a = u8::from_str_radix(&clean[6..8], 16).ok()?;
            Some([r, g, b, a])
        }
        _ => None,
    }
}

/// Optional per-plugin palette preference overriding the global shell theme when viewing a plugin's tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginThemeOverride {
    pub theme: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_colors: Option<CustomColors>,
}

impl PluginThemeOverride {
    pub fn preset(preset: ThemePreset) -> Self {
        Self {
            theme: preset.id().to_string(),
            custom_colors: None,
        }
    }

    pub fn resolve_colors(&self) -> CustomColors {
        resolve_theme_colors(&self.theme, self.custom_colors.as_ref())
    }
}
