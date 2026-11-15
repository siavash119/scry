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
        Self {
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
        }
    }
}

impl CustomColors {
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
