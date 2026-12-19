//! Toolkit-agnostic semantic icon registry (`IconId`) backed by compile-time embedded
//! Font Awesome Free 6 Classic Solid SVG assets (`crates/scry-core/assets/icons/*.svg`).

/// Semantic UI chrome and action icon identifier rendered by all native frontends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(usize)]
pub enum IconId {
    Download = 0,
    BoxArchive = 1,
    HardDrive = 2,
    RotateRight = 3,
    Gear = 4,
    MagnifyingGlass = 5,
    Folder = 6,
    FolderOpen = 7,
    Thumbtack = 8,
    Trash = 9,
    Pen = 10,
    Camera = 11,
    Copy = 12,
    VolumeHigh = 13,
    VolumeXmark = 14,
    UserSecret = 15,
    Bookmark = 16,
    Inbox = 17,
    NoteSticky = 18,
    Newspaper = 19,
    Globe = 20,
    FileLines = 21,
    Clock = 22,
    Lock = 23,
    ShieldHalved = 24,
    Eye = 25,
    EyeSlash = 26,
    Comment = 27,
    Reply = 28,
    Retweet = 29,
    QuoteRight = 30,
    Heart = 31,
    Play = 32,
    Image = 33,
    ChartColumn = 34,
    Cookie = 35,
    Plug = 36,
    Flask = 37,
    Sitemap = 38,
    Plus = 39,
    Xmark = 40,
    Check = 41,
    TriangleExclamation = 42,
    Spinner = 43,
    ArrowLeft = 44,
    ArrowRight = 45,
    ArrowUpRightFromSquare = 46,
    WindowRestore = 47,
    ChevronRight = 48,
    ChevronDown = 49,
    ChevronUp = 50,
    ChevronLeft = 51,
    AnglesLeft = 52,
    AnglesRight = 53,
    Clover = 54,
    Bell = 55,
}

impl IconId {
    /// Total number of registered `IconId` variants.
    pub const COUNT: usize = 56;

    /// Exhaustive list of every registered `IconId` in discriminant order.
    pub const ALL: [IconId; Self::COUNT] = [
        IconId::Download,
        IconId::BoxArchive,
        IconId::HardDrive,
        IconId::RotateRight,
        IconId::Gear,
        IconId::MagnifyingGlass,
        IconId::Folder,
        IconId::FolderOpen,
        IconId::Thumbtack,
        IconId::Trash,
        IconId::Pen,
        IconId::Camera,
        IconId::Copy,
        IconId::VolumeHigh,
        IconId::VolumeXmark,
        IconId::UserSecret,
        IconId::Bookmark,
        IconId::Inbox,
        IconId::NoteSticky,
        IconId::Newspaper,
        IconId::Globe,
        IconId::FileLines,
        IconId::Clock,
        IconId::Lock,
        IconId::ShieldHalved,
        IconId::Eye,
        IconId::EyeSlash,
        IconId::Comment,
        IconId::Reply,
        IconId::Retweet,
        IconId::QuoteRight,
        IconId::Heart,
        IconId::Play,
        IconId::Image,
        IconId::ChartColumn,
        IconId::Cookie,
        IconId::Plug,
        IconId::Flask,
        IconId::Sitemap,
        IconId::Plus,
        IconId::Xmark,
        IconId::Check,
        IconId::TriangleExclamation,
        IconId::Spinner,
        IconId::ArrowLeft,
        IconId::ArrowRight,
        IconId::ArrowUpRightFromSquare,
        IconId::WindowRestore,
        IconId::ChevronRight,
        IconId::ChevronDown,
        IconId::ChevronUp,
        IconId::ChevronLeft,
        IconId::AnglesLeft,
        IconId::AnglesRight,
        IconId::Clover,
        IconId::Bell,
    ];

    /// Zero-based dense index suitable for fixed-size cache tables.
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Canonical Font Awesome solid icon slug (matches `assets/icons/<slug>.svg`).
    pub const fn slug(self) -> &'static str {
        match self {
            IconId::Download => "download",
            IconId::BoxArchive => "box-archive",
            IconId::HardDrive => "hard-drive",
            IconId::RotateRight => "rotate-right",
            IconId::Gear => "gear",
            IconId::MagnifyingGlass => "magnifying-glass",
            IconId::Folder => "folder",
            IconId::FolderOpen => "folder-open",
            IconId::Thumbtack => "thumbtack",
            IconId::Trash => "trash",
            IconId::Pen => "pen",
            IconId::Camera => "camera",
            IconId::Copy => "copy",
            IconId::VolumeHigh => "volume-high",
            IconId::VolumeXmark => "volume-xmark",
            IconId::UserSecret => "user-secret",
            IconId::Bookmark => "bookmark",
            IconId::Inbox => "inbox",
            IconId::NoteSticky => "note-sticky",
            IconId::Newspaper => "newspaper",
            IconId::Globe => "globe",
            IconId::FileLines => "file-lines",
            IconId::Clock => "clock",
            IconId::Lock => "lock",
            IconId::ShieldHalved => "shield-halved",
            IconId::Eye => "eye",
            IconId::EyeSlash => "eye-slash",
            IconId::Comment => "comment",
            IconId::Reply => "reply",
            IconId::Retweet => "retweet",
            IconId::QuoteRight => "quote-right",
            IconId::Heart => "heart",
            IconId::Play => "play",
            IconId::Image => "image",
            IconId::ChartColumn => "chart-column",
            IconId::Cookie => "cookie",
            IconId::Plug => "plug",
            IconId::Flask => "flask",
            IconId::Sitemap => "sitemap",
            IconId::Plus => "plus",
            IconId::Xmark => "xmark",
            IconId::Check => "check",
            IconId::TriangleExclamation => "triangle-exclamation",
            IconId::Spinner => "spinner",
            IconId::ArrowLeft => "arrow-left",
            IconId::ArrowRight => "arrow-right",
            IconId::ArrowUpRightFromSquare => "arrow-up-right-from-square",
            IconId::WindowRestore => "window-restore",
            IconId::ChevronRight => "chevron-right",
            IconId::ChevronDown => "chevron-down",
            IconId::ChevronUp => "chevron-up",
            IconId::ChevronLeft => "chevron-left",
            IconId::AnglesLeft => "angles-left",
            IconId::AnglesRight => "angles-right",
            IconId::Clover => "clover",
            IconId::Bell => "bell",
        }
    }

    /// Embedded Font Awesome Free 6 Classic Solid SVG document bytes (`fill="#ffffff"`).
    pub const fn svg_bytes(self) -> &'static [u8] {
        match self {
            IconId::Download => include_bytes!("../assets/icons/download.svg"),
            IconId::BoxArchive => include_bytes!("../assets/icons/box-archive.svg"),
            IconId::HardDrive => include_bytes!("../assets/icons/hard-drive.svg"),
            IconId::RotateRight => include_bytes!("../assets/icons/rotate-right.svg"),
            IconId::Gear => include_bytes!("../assets/icons/gear.svg"),
            IconId::MagnifyingGlass => include_bytes!("../assets/icons/magnifying-glass.svg"),
            IconId::Folder => include_bytes!("../assets/icons/folder.svg"),
            IconId::FolderOpen => include_bytes!("../assets/icons/folder-open.svg"),
            IconId::Thumbtack => include_bytes!("../assets/icons/thumbtack.svg"),
            IconId::Trash => include_bytes!("../assets/icons/trash.svg"),
            IconId::Pen => include_bytes!("../assets/icons/pen.svg"),
            IconId::Camera => include_bytes!("../assets/icons/camera.svg"),
            IconId::Copy => include_bytes!("../assets/icons/copy.svg"),
            IconId::VolumeHigh => include_bytes!("../assets/icons/volume-high.svg"),
            IconId::VolumeXmark => include_bytes!("../assets/icons/volume-xmark.svg"),
            IconId::UserSecret => include_bytes!("../assets/icons/user-secret.svg"),
            IconId::Bookmark => include_bytes!("../assets/icons/bookmark.svg"),
            IconId::Inbox => include_bytes!("../assets/icons/inbox.svg"),
            IconId::NoteSticky => include_bytes!("../assets/icons/note-sticky.svg"),
            IconId::Newspaper => include_bytes!("../assets/icons/newspaper.svg"),
            IconId::Globe => include_bytes!("../assets/icons/globe.svg"),
            IconId::FileLines => include_bytes!("../assets/icons/file-lines.svg"),
            IconId::Clock => include_bytes!("../assets/icons/clock.svg"),
            IconId::Lock => include_bytes!("../assets/icons/lock.svg"),
            IconId::ShieldHalved => include_bytes!("../assets/icons/shield-halved.svg"),
            IconId::Eye => include_bytes!("../assets/icons/eye.svg"),
            IconId::EyeSlash => include_bytes!("../assets/icons/eye-slash.svg"),
            IconId::Comment => include_bytes!("../assets/icons/comment.svg"),
            IconId::Reply => include_bytes!("../assets/icons/reply.svg"),
            IconId::Retweet => include_bytes!("../assets/icons/retweet.svg"),
            IconId::QuoteRight => include_bytes!("../assets/icons/quote-right.svg"),
            IconId::Heart => include_bytes!("../assets/icons/heart.svg"),
            IconId::Play => include_bytes!("../assets/icons/play.svg"),
            IconId::Image => include_bytes!("../assets/icons/image.svg"),
            IconId::ChartColumn => include_bytes!("../assets/icons/chart-column.svg"),
            IconId::Cookie => include_bytes!("../assets/icons/cookie.svg"),
            IconId::Plug => include_bytes!("../assets/icons/plug.svg"),
            IconId::Flask => include_bytes!("../assets/icons/flask.svg"),
            IconId::Sitemap => include_bytes!("../assets/icons/sitemap.svg"),
            IconId::Plus => include_bytes!("../assets/icons/plus.svg"),
            IconId::Xmark => include_bytes!("../assets/icons/xmark.svg"),
            IconId::Check => include_bytes!("../assets/icons/check.svg"),
            IconId::TriangleExclamation => include_bytes!("../assets/icons/triangle-exclamation.svg"),
            IconId::Spinner => include_bytes!("../assets/icons/spinner.svg"),
            IconId::ArrowLeft => include_bytes!("../assets/icons/arrow-left.svg"),
            IconId::ArrowRight => include_bytes!("../assets/icons/arrow-right.svg"),
            IconId::ArrowUpRightFromSquare => include_bytes!("../assets/icons/arrow-up-right-from-square.svg"),
            IconId::WindowRestore => include_bytes!("../assets/icons/window-restore.svg"),
            IconId::ChevronRight => include_bytes!("../assets/icons/chevron-right.svg"),
            IconId::ChevronDown => include_bytes!("../assets/icons/chevron-down.svg"),
            IconId::ChevronUp => include_bytes!("../assets/icons/chevron-up.svg"),
            IconId::ChevronLeft => include_bytes!("../assets/icons/chevron-left.svg"),
            IconId::AnglesLeft => include_bytes!("../assets/icons/angles-left.svg"),
            IconId::AnglesRight => include_bytes!("../assets/icons/angles-right.svg"),
            IconId::Clover => include_bytes!("../assets/icons/clover.svg"),
            IconId::Bell => include_bytes!("../assets/icons/bell.svg"),
        }
    }

    /// Plain-text accessible fallback label for headless, CLI, or text-only contexts.
    pub const fn fallback_label(self) -> &'static str {
        match self {
            IconId::BoxArchive => "Archive",
            IconId::Download => "Download",
            IconId::HardDrive => "Full Media",
            IconId::RotateRight => "Refresh",
            IconId::Gear => "Settings",
            IconId::MagnifyingGlass => "Search",
            IconId::Folder => "Folder",
            IconId::FolderOpen => "Open Folder",
            IconId::Thumbtack => "Pin",
            IconId::Trash => "Delete",
            IconId::Pen => "Edit",
            IconId::Camera => "Screenshot",
            IconId::Copy => "Copy",
            IconId::VolumeHigh => "Audio",
            IconId::VolumeXmark => "Muted",
            IconId::UserSecret => "Private",
            IconId::Bookmark => "Bookmark",
            IconId::Inbox => "Inbox",
            IconId::NoteSticky => "Notes",
            IconId::Newspaper => "Feed",
            IconId::Globe => "Web",
            IconId::FileLines => "Document",
            IconId::Clock => "Auto",
            IconId::Lock => "Locked",
            IconId::ShieldHalved => "Security",
            IconId::Eye => "Show",
            IconId::EyeSlash => "Hide",
            IconId::Comment => "Replies",
            IconId::Reply => "Reply",
            IconId::Retweet => "Repost",
            IconId::QuoteRight => "Quote",
            IconId::Heart => "Like",
            IconId::Play => "Play",
            IconId::Image => "Media",
            IconId::ChartColumn => "Poll",
            IconId::Cookie => "Cookies",
            IconId::Plug => "Plugin",
            IconId::Flask => "Diagnostics",
            IconId::Sitemap => "Tree",
            IconId::Plus => "Add",
            IconId::Xmark => "Close",
            IconId::Check => "Selected",
            IconId::TriangleExclamation => "Warning",
            IconId::Spinner => "Loading",
            IconId::ArrowLeft => "Back",
            IconId::ArrowRight => "Forward",
            IconId::ArrowUpRightFromSquare => "Open External",
            IconId::WindowRestore => "Detach",
            IconId::ChevronRight => "Expand",
            IconId::ChevronDown => "Collapse",
            IconId::ChevronUp => "Previous",
            IconId::ChevronLeft => "Previous",
            IconId::AnglesLeft => "First",
            IconId::AnglesRight => "Last",
            IconId::Clover => "Chan",
            IconId::Bell => "Watch",
        }
    }
}

/// Light or dark visual variant for the embedded `scry` application icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppIconVariant {
    Dark,
    Light,
}

impl AppIconVariant {
    /// Selects `Dark` or `Light` from a resolved theme's `bg_base` hex color.
    /// Defaults to `Dark` if the hex color cannot be parsed.
    pub fn from_bg_hex(bg_base: &str) -> Self {
        let Some([r, g, b, _]) = crate::parse_hex_rgba(bg_base) else {
            return Self::Dark;
        };
        let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
        if luma < 128.0 {
            Self::Dark
        } else {
            Self::Light
        }
    }

    /// Selects `Dark` or `Light` from a theme preset id and optional custom colors.
    pub fn from_theme(theme: &str, custom: Option<&crate::CustomColors>) -> Self {
        let colors = crate::resolve_theme_colors(theme, custom);
        Self::from_bg_hex(&colors.bg_base)
    }

    /// Embedded 64×64 PNG bytes (used for OS desktop notification fallback icons).
    pub const fn png_64_bytes(self) -> &'static [u8] {
        match self {
            Self::Dark => include_bytes!("../../../assets/icons/dark/scry-64.png"),
            Self::Light => include_bytes!("../../../assets/icons/light/scry-64.png"),
        }
    }

    /// Embedded 256×256 PNG bytes (used for native window/taskbar icons).
    pub const fn png_256_bytes(self) -> &'static [u8] {
        match self {
            Self::Dark => include_bytes!("../../../assets/icons/dark/scry-256.png"),
            Self::Light => include_bytes!("../../../assets/icons/light/scry-256.png"),
        }
    }

    /// Embedded 64×64 full-bleed bold PNG bytes optimized for OS system tray panels.
    pub const fn tray_png_64_bytes(self) -> &'static [u8] {
        match self {
            Self::Dark => include_bytes!("../../../assets/icons/dark/scry-tray-64.png"),
            Self::Light => include_bytes!("../../../assets/icons/light/scry-tray-64.png"),
        }
    }

    /// Embedded 32×32 full-bleed bold PNG bytes optimized for compact OS system tray panels.
    pub const fn tray_png_32_bytes(self) -> &'static [u8] {
        match self {
            Self::Dark => include_bytes!("../../../assets/icons/dark/scry-tray-32.png"),
            Self::Light => include_bytes!("../../../assets/icons/light/scry-tray-32.png"),
        }
    }

    /// Short lowercase variant identifier (`"dark"` or `"light"`).
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_icons_have_unique_indices_and_valid_white_svg_markup() {
        for (i, &id) in IconId::ALL.iter().enumerate() {
            assert_eq!(id.index(), i, "IconId::{id:?} index mismatch");
            let svg = std::str::from_utf8(id.svg_bytes()).expect("valid utf-8 svg");
            assert!(
                svg.contains("<svg ") && svg.contains("viewBox=") && svg.contains("<path "),
                "IconId::{id:?} ({}) missing required SVG elements",
                id.slug()
            );
            assert!(
                svg.contains(r##"fill="#ffffff""##),
                "IconId::{id:?} ({}) must use white fill for palette tinting",
                id.slug()
            );
        }
    }

    #[test]
    fn test_app_icon_variants_embed_valid_png_and_svg_and_select_by_theme() {
        assert_eq!(
            AppIconVariant::from_theme("dark", None),
            AppIconVariant::Dark
        );
        assert_eq!(
            AppIconVariant::from_theme("tokyo_night", None),
            AppIconVariant::Dark
        );
        assert_eq!(
            AppIconVariant::from_theme("light", None),
            AppIconVariant::Light
        );
        assert_eq!(
            AppIconVariant::from_theme("yotsuba_b", None),
            AppIconVariant::Light
        );
        for variant in [AppIconVariant::Dark, AppIconVariant::Light] {
            assert!(variant.png_64_bytes().starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(variant.png_256_bytes().starts_with(b"\x89PNG\r\n\x1a\n"));
        }
    }
}
