//! Typed per-tab transient status notification ([`TabToast`]) owned by `ShellCore` and
//! rendered uniformly by every `BrowserShell` frontend adapter without string-prefix heuristics.

use crate::IconId;

/// Semantic tone of a [`TabToast`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TabToastTone {
    /// Ongoing background work (e.g., offscreen screenshot capture); typically has no expiry TTL.
    Progress,
    /// Neutral informational notice.
    Info,
    /// Completed user action (e.g., saved screenshot or exported `SavedMedia`).
    Success,
    /// Recoverable warning or disabled capability notice.
    Warning,
    /// Failed operation.
    Error,
}

impl TabToastTone {
    /// Default canonical [`IconId`] associated with this toast tone.
    pub const fn default_icon(self) -> IconId {
        match self {
            Self::Progress => IconId::Spinner,
            Self::Info => IconId::Globe,
            Self::Success => IconId::Check,
            Self::Warning | Self::Error => IconId::TriangleExclamation,
        }
    }
}

/// Typed per-tab status toast carrying semantic tone, icon, and message text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabToast {
    pub tone: TabToastTone,
    pub icon: IconId,
    pub message: String,
}

impl TabToast {
    pub fn new(tone: TabToastTone, message: impl Into<String>) -> Self {
        Self {
            tone,
            icon: tone.default_icon(),
            message: message.into(),
        }
    }

    pub fn progress(message: impl Into<String>) -> Self {
        Self::new(TabToastTone::Progress, message)
    }

    pub fn info(message: impl Into<String>) -> Self {
        Self::new(TabToastTone::Info, message)
    }

    pub fn success(message: impl Into<String>) -> Self {
        Self::new(TabToastTone::Success, message)
    }

    pub fn warning(message: impl Into<String>) -> Self {
        Self::new(TabToastTone::Warning, message)
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self::new(TabToastTone::Error, message)
    }

    pub fn with_icon(mut self, icon: IconId) -> Self {
        self.icon = icon;
        self
    }

    pub const fn is_error(&self) -> bool {
        matches!(self.tone, TabToastTone::Error)
    }

    pub const fn is_progress(&self) -> bool {
        matches!(self.tone, TabToastTone::Progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tab_toast_tone_default_icons() {
        assert_eq!(TabToast::progress("Working...").icon, IconId::Spinner);
        assert_eq!(TabToast::success("Saved").icon, IconId::Check);
        assert_eq!(TabToast::warning("Disabled").icon, IconId::TriangleExclamation);
        assert_eq!(TabToast::error("Failed").icon, IconId::TriangleExclamation);
        assert!(TabToast::error("Failed").is_error());
        assert!(TabToast::progress("Working...").is_progress());
    }
}
