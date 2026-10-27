use iced::color;
use iced::Color;

pub struct CustomTheme;

// Palette definitions matching the original CSS:
// --bg-base: #101216;
// --bg-surface: #171922;
// --bg-card: #1f222e;
// --bg-card-hover: #272a39;
// --bg-input: #13141c;
// --border-color: #2b2f40;
// --border-subtle: #212534;
// --accent: #4c72d6;
// --accent-hover: #5d83e7;
// --accent-green: #5ea832;
// --accent-orange: #df7b28;
// --danger: #cf4343;
// --danger-hover: #e05353;
// --text-primary: #f0f2f5;
// --text-secondary: #9aa1b5;
// --text-muted: #676d82;

pub const BG_BASE: Color = color!(0x10, 0x12, 0x16);
pub const BG_SURFACE: Color = color!(0x17, 0x19, 0x22);
pub const BG_CARD: Color = color!(0x1f, 0x22, 0x2e);
pub const BG_CARD_ALT: Color = color!(0x1a, 0x1c, 0x27);
pub const BG_CARD_HOVER: Color = color!(0x27, 0x2a, 0x39);
pub const BG_INPUT: Color = color!(0x13, 0x14, 0x1c);
pub const BG_INPUT_ALT: Color = color!(0x17, 0x19, 0x23);

pub const BORDER_COLOR: Color = color!(0x2b, 0x2f, 0x40);
pub const BORDER_SUBTLE: Color = color!(0x21, 0x25, 0x34);

pub const ACCENT: Color = color!(0x4c, 0x72, 0xd6);
pub const ACCENT_HOVER: Color = color!(0x5d, 0x83, 0xe7);
pub const ACCENT_GREEN: Color = color!(0x5e, 0xa8, 0x32);
pub const ACCENT_ORANGE: Color = color!(0xdf, 0x7b, 0x28);

pub const DANGER: Color = color!(0xcf, 0x43, 0x43);
pub const DANGER_HOVER: Color = color!(0xe0, 0x53, 0x53);

pub const TEXT_PRIMARY: Color = color!(0xf0, 0xf2, 0xf5);
pub const TEXT_SECONDARY: Color = color!(0x9a, 0xa1, 0xb5);
pub const TEXT_MUTED: Color = color!(0x67, 0x6d, 0x82);

pub const MATCH_HIGHLIGHT: Color = color!(0xea, 0xa5, 0x26);
