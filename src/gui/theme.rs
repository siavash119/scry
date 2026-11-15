pub use bough_iced::theme::{
    ACCENT, ACCENT_GREEN, ACCENT_HOVER, ACCENT_ORANGE, AppPalette, BG_BASE, BG_CARD, BG_CARD_ALT,
    BG_CARD_HOVER, BG_INPUT, BG_INPUT_ALT, BG_SURFACE, BORDER_COLOR, BORDER_SUBTLE,
    CustomColorsExt, DANGER, DANGER_HOVER, DARK_PALETTE, LIGHT_PALETTE, MATCH_HIGHLIGHT,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, checkbox_style, color_to_hex, hex_to_color,
    resolve_palette, text_editor_style, text_input_style, text_selection_color,
};

use crate::model::settings::AppSettings;

impl AppSettings {
    /// Resolves the current theme name and custom colors into an active [`AppPalette`].
    pub fn resolve_palette(&self) -> AppPalette {
        resolve_palette(&self.theme, self.custom_colors.as_ref())
    }
}
