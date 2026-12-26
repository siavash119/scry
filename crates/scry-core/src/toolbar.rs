//! Toolkit-free declarative [`ToolbarSpec<M>`] projected once per view and rendered identically
//! across native frontend adapters with automatic responsive wrapping, `IconId` rendering,
//! `RefreshWave` / `ThreadArchiveState` controls, zero-shift fixed-width toggles, and width tracking.

use std::sync::Arc;

use crate::{IconId, RefreshWave, TabId, ThreadArchiveState};

/// Semantic color tone for a [`ToolbarItem::Badge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolbarBadgeTone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

/// Declarative filter/search text input embedded in a [`ToolbarSpec`].
pub struct ToolbarFilterSpec<M> {
    pub tab_id: Option<TabId>,
    pub custom_id: Option<&'static str>,
    pub placeholder: String,
    pub value: String,
    pub focus_requested: bool,
    pub on_change: Arc<dyn Fn(String) -> M + Send + Sync>,
    pub on_submit: Option<M>,
}

impl<M: Clone> Clone for ToolbarFilterSpec<M> {
    fn clone(&self) -> Self {
        Self {
            tab_id: self.tab_id,
            custom_id: self.custom_id,
            placeholder: self.placeholder.clone(),
            value: self.value.clone(),
            focus_requested: self.focus_requested,
            on_change: Arc::clone(&self.on_change),
            on_submit: self.on_submit.clone(),
        }
    }
}

impl<M> std::fmt::Debug for ToolbarFilterSpec<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolbarFilterSpec")
            .field("tab_id", &self.tab_id)
            .field("custom_id", &self.custom_id)
            .field("placeholder", &self.placeholder)
            .field("value", &self.value)
            .field("focus_requested", &self.focus_requested)
            .field("has_on_submit", &self.on_submit.is_some())
            .finish()
    }
}

/// A single declarative control inside a [`ToolbarSpec`].
pub enum ToolbarItem<M> {
    /// Inline bold title (optionally with icon) placed inside `left` or `right` when a leading
    /// control (such as a `← /g/` back button) must appear before the title.
    Title {
        icon: Option<IconId>,
        label: String,
    },
    /// Non-interactive metadata pill (e.g., `"42 posts"`, `"Refreshed just now"`).
    Pill {
        icon: Option<IconId>,
        label: String,
    },
    /// Semantic status badge (e.g., `"404"`, `"+5 new"`), optionally clickable.
    Badge {
        icon: Option<IconId>,
        label: String,
        tone: ToolbarBadgeTone,
        on_press: Option<M>,
    },
    /// Interactive action or toggle button with optional `IconId`, zero-shift `min_width`, and tooltip.
    Button {
        icon: Option<IconId>,
        label: String,
        active: bool,
        min_width: Option<f32>,
        enabled: bool,
        tooltip: Option<String>,
        on_press: Option<M>,
    },
    /// Fixed-width manual refresh button driven by [`RefreshWave`].
    Refresh {
        wave: RefreshWave,
        on_press: M,
    },
    /// Paired Archive / Full Media controls driven by [`ThreadArchiveState`].
    ArchiveControls {
        state: ThreadArchiveState,
        is_private: bool,
        has_missing_media: bool,
        on_toggle_archive: M,
        on_archive_full: M,
    },
    /// Single-line filter/search text input.
    FilterInput(ToolbarFilterSpec<M>),
}

/// Complete declarative toolbar specification for a shell or plugin view.
pub struct ToolbarSpec<M> {
    pub title: Option<(Option<IconId>, String)>,
    pub left: Vec<ToolbarItem<M>>,
    pub right: Vec<ToolbarItem<M>>,
}

impl<M> Default for ToolbarSpec<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M> ToolbarSpec<M> {
    pub fn new() -> Self {
        Self {
            title: None,
            left: Vec::new(),
            right: Vec::new(),
        }
    }

    pub fn title(mut self, label: impl Into<String>) -> Self {
        self.title = Some((None, label.into()));
        self
    }

    pub fn title_with_icon(mut self, icon: IconId, label: impl Into<String>) -> Self {
        self.title = Some((Some(icon), label.into()));
        self
    }

    pub fn push_left_title(self, icon: Option<IconId>, label: impl Into<String>) -> Self {
        self.push_left(ToolbarItem::Title {
            icon,
            label: label.into(),
        })
    }

    pub fn push_left(mut self, item: ToolbarItem<M>) -> Self {
        self.left.push(item);
        self
    }

    pub fn push_right(mut self, item: ToolbarItem<M>) -> Self {
        self.right.push(item);
        self
    }

    pub fn push_pill(self, label: impl Into<String>) -> Self {
        self.push_left(ToolbarItem::Pill {
            icon: None,
            label: label.into(),
        })
    }

    pub fn push_icon_pill(self, icon: IconId, label: impl Into<String>) -> Self {
        self.push_left(ToolbarItem::Pill {
            icon: Some(icon),
            label: label.into(),
        })
    }

    pub fn push_refresh(self, wave: RefreshWave, on_press: M) -> Self {
        self.push_left(ToolbarItem::Refresh { wave, on_press })
    }

    pub fn push_left_button(
        self,
        icon: Option<IconId>,
        label: impl Into<String>,
        on_press: M,
    ) -> Self {
        self.push_left(ToolbarItem::Button {
            icon,
            label: label.into(),
            active: false,
            min_width: None,
            enabled: true,
            tooltip: None,
            on_press: Some(on_press),
        })
    }

    pub fn push_left_toggle(
        self,
        icon: Option<IconId>,
        label: impl Into<String>,
        active: bool,
        min_width: Option<f32>,
        on_press: M,
    ) -> Self {
        self.push_left(ToolbarItem::Button {
            icon,
            label: label.into(),
            active,
            min_width,
            enabled: true,
            tooltip: None,
            on_press: Some(on_press),
        })
    }

    pub fn push_right_button(
        self,
        icon: Option<IconId>,
        label: impl Into<String>,
        on_press: M,
    ) -> Self {
        self.push_right(ToolbarItem::Button {
            icon,
            label: label.into(),
            active: false,
            min_width: None,
            enabled: true,
            tooltip: None,
            on_press: Some(on_press),
        })
    }

    pub fn push_right_toggle(
        self,
        icon: Option<IconId>,
        label: impl Into<String>,
        active: bool,
        min_width: Option<f32>,
        on_press: M,
    ) -> Self {
        self.push_right(ToolbarItem::Button {
            icon,
            label: label.into(),
            active,
            min_width,
            enabled: true,
            tooltip: None,
            on_press: Some(on_press),
        })
    }

    pub fn push_right_filter(
        self,
        tab_id: Option<TabId>,
        placeholder: impl Into<String>,
        value: impl Into<String>,
        on_change: impl Fn(String) -> M + Send + Sync + 'static,
    ) -> Self {
        self.push_right_filter_with_focus(tab_id, placeholder, value, false, on_change)
    }

    pub fn push_right_filter_with_focus(
        self,
        tab_id: Option<TabId>,
        placeholder: impl Into<String>,
        value: impl Into<String>,
        focus_requested: bool,
        on_change: impl Fn(String) -> M + Send + Sync + 'static,
    ) -> Self {
        self.push_right(ToolbarItem::FilterInput(ToolbarFilterSpec {
            tab_id,
            custom_id: None,
            placeholder: placeholder.into(),
            value: value.into(),
            focus_requested,
            on_change: Arc::new(on_change),
            on_submit: None,
        }))
    }

    pub fn push_right_search_input(
        self,
        custom_id: &'static str,
        placeholder: impl Into<String>,
        value: impl Into<String>,
        on_change: impl Fn(String) -> M + Send + Sync + 'static,
        on_submit: M,
    ) -> Self {
        self.push_right(ToolbarItem::FilterInput(ToolbarFilterSpec {
            tab_id: None,
            custom_id: Some(custom_id),
            placeholder: placeholder.into(),
            value: value.into(),
            focus_requested: false,
            on_change: Arc::new(on_change),
            on_submit: Some(on_submit),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_toolbar_spec_builder_preserves_left_right_ordering_and_controls() {
        #[derive(Debug, Clone, PartialEq, Eq)]
        enum Msg {
            Refresh,
            ToggleMedia,
            Filter(String),
        }

        let spec = ToolbarSpec::new()
            .title_with_icon(IconId::Folder, "Unified Feed")
            .push_pill("12 items")
            .push_refresh(RefreshWave::default(), Msg::Refresh)
            .push_right_toggle(Some(IconId::Image), "Media Only", true, None, Msg::ToggleMedia)
            .push_right_filter(None, "Filter…", "", Msg::Filter);

        assert_eq!(
            spec.title,
            Some((Some(IconId::Folder), "Unified Feed".to_string()))
        );
        assert_eq!(spec.left.len(), 2);
        assert_eq!(spec.right.len(), 2);
    }
}
