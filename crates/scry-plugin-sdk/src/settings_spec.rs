//! Strongly-typed, toolkit-independent declarative plugin settings schema (`SettingsSectionSpec<M>`).
//!
//! Covers every control surface needed by scry plugins (cards, toggles, numeric/text steppers,
//! text and password inputs, multi-column input rows, segmented choices/category pills with
//! optional active rule-count badges, sandbox-safe filesystem path rows, multi-line text areas,
//! status badge rows, info callouts, and primary/secondary/danger action buttons) so UI frontends
//! render 100% of plugin settings automatically.

use std::path::PathBuf;
use std::sync::Arc;

/// Semantic tone for status badges and callouts inside a [`SettingsSectionSpec`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsTone {
    #[default]
    Muted,
    Info,
    Success,
    Warning,
    Danger,
}

/// Visual role of an action button inside a [`SettingsSectionSpec`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsButtonKind {
    Primary,
    #[default]
    Secondary,
    Danger,
    Chip,
}

/// Parses a 6-digit (`#rrggbb` / `rrggbb`) or 8-digit (`#rrggbbaa` / `rrggbbaa`) ASCII hex color
/// string into `[R, G, B, A]`. Returns `None` for malformed or incomplete drafts.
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
            Some([r, g, b, 0xff])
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

/// Detail-pane width threshold (`500.0`px) below which label + control settings rows stack vertically.
pub const SETTINGS_ROW_STACK_BREAKPOINT: f32 = 500.0;

/// Returns `true` when a `SegmentedChoices` or `ButtonRow` control should stack its `label` +
/// `description` full-width above the wrapping pills/buttons so multi-button rows never squash
/// description text horizontally.
pub fn should_stack_choice_or_button_row(
    item_count: usize,
    total_label_chars: usize,
    detail_width: f32,
) -> bool {
    detail_width < SETTINGS_ROW_STACK_BREAKPOINT || item_count > 3 || total_label_chars > 34
}

/// Declarative action button specification parameterized over plugin message `M`.
pub struct SettingsButtonSpec<M> {
    pub id: Option<String>,
    pub label: String,
    pub icon: Option<scry_core::IconId>,
    pub tooltip: Option<String>,
    pub kind: SettingsButtonKind,
    /// When `None`, renders as a non-interactive disabled button.
    pub on_press: Option<M>,
    /// Highlights the button as active/dirty when `true` (for `Primary`/`Secondary` buttons).
    pub is_active: bool,
}

impl<M: Clone> Clone for SettingsButtonSpec<M> {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            label: self.label.clone(),
            icon: self.icon,
            tooltip: self.tooltip.clone(),
            kind: self.kind,
            on_press: self.on_press.clone(),
            is_active: self.is_active,
        }
    }
}

impl<M: std::fmt::Debug> std::fmt::Debug for SettingsButtonSpec<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsButtonSpec")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("icon", &self.icon)
            .field("tooltip", &self.tooltip)
            .field("kind", &self.kind)
            .field("on_press", &self.on_press)
            .field("is_active", &self.is_active)
            .finish()
    }
}

impl<M> SettingsButtonSpec<M> {
    pub fn primary(label: impl Into<String>, on_press: M) -> Self {
        Self {
            id: None,
            label: label.into(),
            icon: None,
            tooltip: None,
            kind: SettingsButtonKind::Primary,
            on_press: Some(on_press),
            is_active: true,
        }
    }

    pub fn primary_active(label: impl Into<String>, is_active: bool, on_press: M) -> Self {
        Self {
            id: None,
            label: label.into(),
            icon: None,
            tooltip: None,
            kind: SettingsButtonKind::Primary,
            on_press: Some(on_press),
            is_active,
        }
    }

    pub fn secondary(label: impl Into<String>, on_press: M) -> Self {
        Self {
            id: None,
            label: label.into(),
            icon: None,
            tooltip: None,
            kind: SettingsButtonKind::Secondary,
            on_press: Some(on_press),
            is_active: false,
        }
    }

    pub fn danger(label: impl Into<String>, on_press: M) -> Self {
        Self {
            id: None,
            label: label.into(),
            icon: None,
            tooltip: None,
            kind: SettingsButtonKind::Danger,
            on_press: Some(on_press),
            is_active: false,
        }
    }

    pub fn chip(label: impl Into<String>, on_press: M) -> Self {
        Self {
            id: None,
            label: label.into(),
            icon: None,
            tooltip: None,
            kind: SettingsButtonKind::Chip,
            on_press: Some(on_press),
            is_active: false,
        }
    }

    pub fn disabled_chip(label: impl Into<String>) -> Self {
        Self {
            id: None,
            label: label.into(),
            icon: None,
            tooltip: None,
            kind: SettingsButtonKind::Chip,
            on_press: None,
            is_active: false,
        }
    }

    pub fn chip_if(label: impl Into<String>, is_enabled: bool, on_press: M) -> Self {
        if is_enabled {
            Self::chip(label, on_press)
        } else {
            Self::disabled_chip(label)
        }
    }

    pub fn reset_chip_if(is_modified: bool, on_press: M) -> Self {
        Self::chip_if("Reset", is_modified, on_press)
    }

    pub fn disabled(label: impl Into<String>) -> Self {
        Self {
            id: None,
            label: label.into(),
            icon: None,
            tooltip: None,
            kind: SettingsButtonKind::Secondary,
            on_press: None,
            is_active: false,
        }
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn with_icon(mut self, icon: scry_core::IconId) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn with_tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn map<N>(self, f: impl FnOnce(M) -> N) -> SettingsButtonSpec<N> {
        SettingsButtonSpec {
            id: self.id,
            label: self.label,
            icon: self.icon,
            tooltip: self.tooltip,
            kind: self.kind,
            on_press: self.on_press.map(f),
            is_active: self.is_active,
        }
    }
}

/// Read-only status pill/badge inside a [`SettingsSectionSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsBadgeSpec {
    pub label: String,
    pub icon: Option<scry_core::IconId>,
    pub tone: SettingsTone,
    pub tooltip: Option<String>,
}

impl SettingsBadgeSpec {
    pub fn new(label: impl Into<String>, tone: SettingsTone) -> Self {
        Self {
            label: label.into(),
            icon: None,
            tone,
            tooltip: None,
        }
    }

    pub fn muted(label: impl Into<String>) -> Self {
        Self::new(label, SettingsTone::Muted)
    }

    pub fn with_icon(mut self, icon: scry_core::IconId) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn with_tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
}

/// Compact inline text input attached to a [`SettingsControlSpec::Stepper`] row.
pub struct SettingsInlineInput<M> {
    pub value: String,
    pub placeholder: String,
    pub width_px: f32,
    pub on_input: Arc<dyn Fn(String) -> M + Send + Sync>,
    pub on_submit: Option<M>,
}

impl<M: Clone> Clone for SettingsInlineInput<M> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            placeholder: self.placeholder.clone(),
            width_px: self.width_px,
            on_input: Arc::clone(&self.on_input),
            on_submit: self.on_submit.clone(),
        }
    }
}

impl<M: std::fmt::Debug> std::fmt::Debug for SettingsInlineInput<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsInlineInput")
            .field("value", &self.value)
            .field("placeholder", &self.placeholder)
            .field("width_px", &self.width_px)
            .field("on_submit", &self.on_submit)
            .finish()
    }
}

impl<M: 'static> SettingsInlineInput<M> {
    pub fn new(
        value: impl Into<String>,
        placeholder: impl Into<String>,
        width_px: f32,
        on_input: impl Fn(String) -> M + Send + Sync + 'static,
    ) -> Self {
        Self {
            value: value.into(),
            placeholder: placeholder.into(),
            width_px,
            on_input: Arc::new(on_input),
            on_submit: None,
        }
    }

    pub fn with_submit(mut self, msg: M) -> Self {
        self.on_submit = Some(msg);
        self
    }

    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> SettingsInlineInput<N> {
        let on_in = self.on_input;
        let f_in = f.clone();
        SettingsInlineInput {
            value: self.value,
            placeholder: self.placeholder,
            width_px: self.width_px,
            on_input: Arc::new(move |s| f_in(on_in(s))),
            on_submit: self.on_submit.map(f),
        }
    }
}

/// Single option inside [`SettingsControlSpec::SegmentedChoices`], with optional badge text (e.g. active filter rule count).
#[derive(Debug, Clone)]
pub struct SettingsChoiceOption<M> {
    pub id: String,
    pub label: String,
    pub badge: Option<String>,
    pub is_active: bool,
    pub on_select: M,
}

impl<M> SettingsChoiceOption<M> {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        is_active: bool,
        on_select: M,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            badge: None,
            is_active,
            on_select,
        }
    }

    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    pub fn display_label(&self) -> String {
        match &self.badge {
            Some(b) if !b.is_empty() => format!("{} ({b})", self.label),
            _ => self.label.clone(),
        }
    }

    pub fn map<N>(self, f: impl FnOnce(M) -> N) -> SettingsChoiceOption<N> {
        SettingsChoiceOption {
            id: self.id,
            label: self.label,
            badge: self.badge,
            is_active: self.is_active,
            on_select: f(self.on_select),
        }
    }
}

/// Single text or password input field inside [`SettingsControlSpec::InputRow`].
pub struct SettingsInputField<M> {
    pub label: Option<String>,
    pub value: String,
    pub placeholder: String,
    pub is_password: bool,
    pub portion: u16,
    pub fixed_width: Option<f32>,
    pub on_input: Arc<dyn Fn(String) -> M + Send + Sync>,
    pub on_submit: Option<M>,
}

impl<M: Clone> Clone for SettingsInputField<M> {
    fn clone(&self) -> Self {
        Self {
            label: self.label.clone(),
            value: self.value.clone(),
            placeholder: self.placeholder.clone(),
            is_password: self.is_password,
            portion: self.portion,
            fixed_width: self.fixed_width,
            on_input: Arc::clone(&self.on_input),
            on_submit: self.on_submit.clone(),
        }
    }
}

impl<M: std::fmt::Debug> std::fmt::Debug for SettingsInputField<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsInputField")
            .field("label", &self.label)
            .field("value", &if self.is_password { "***" } else { &self.value })
            .field("placeholder", &self.placeholder)
            .field("is_password", &self.is_password)
            .field("portion", &self.portion)
            .field("fixed_width", &self.fixed_width)
            .finish()
    }
}

impl<M: 'static> SettingsInputField<M> {
    pub fn new(
        value: impl Into<String>,
        placeholder: impl Into<String>,
        on_input: impl Fn(String) -> M + Send + Sync + 'static,
    ) -> Self {
        Self {
            label: None,
            value: value.into(),
            placeholder: placeholder.into(),
            is_password: false,
            portion: 1,
            fixed_width: None,
            on_input: Arc::new(on_input),
            on_submit: None,
        }
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn password(mut self, is_password: bool) -> Self {
        self.is_password = is_password;
        self
    }

    pub fn with_portion(mut self, portion: u16) -> Self {
        self.portion = portion.max(1);
        self
    }

    pub fn with_fixed_width(mut self, width: f32) -> Self {
        self.fixed_width = Some(width);
        self
    }

    pub fn with_submit(mut self, msg: M) -> Self {
        self.on_submit = Some(msg);
        self
    }

    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> SettingsInputField<N> {
        let on_in = self.on_input;
        let f_in = f.clone();
        SettingsInputField {
            label: self.label,
            value: self.value,
            placeholder: self.placeholder,
            is_password: self.is_password,
            portion: self.portion,
            fixed_width: self.fixed_width,
            on_input: Arc::new(move |s| f_in(on_in(s))),
            on_submit: self.on_submit.map(f),
        }
    }
}

/// Native file or directory picker mode used by [`FileDialogSpec`] and [`SettingsPathRowData`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDialogKind {
    PickFile {
        filter_name: String,
        extensions: Vec<String>,
    },
    PickSaveFile {
        filter_name: String,
        extensions: Vec<String>,
    },
    PickDirectory,
}

/// Pure specification of a native file/directory dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogSpec {
    pub title: String,
    pub initial_path: Option<PathBuf>,
    pub kind: FileDialogKind,
}

impl FileDialogSpec {
    pub fn directory(title: impl Into<String>, initial_path: Option<PathBuf>) -> Self {
        Self {
            title: title.into(),
            initial_path,
            kind: FileDialogKind::PickDirectory,
        }
    }

    pub fn open_file(
        title: impl Into<String>,
        initial_path: Option<PathBuf>,
        filter_name: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            title: title.into(),
            initial_path,
            kind: FileDialogKind::PickFile {
                filter_name: filter_name.into(),
                extensions: extensions.into_iter().map(Into::into).collect(),
            },
        }
    }

    pub fn save_file(
        title: impl Into<String>,
        initial_path: Option<PathBuf>,
        filter_name: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            title: title.into(),
            initial_path,
            kind: FileDialogKind::PickSaveFile {
                filter_name: filter_name.into(),
                extensions: extensions.into_iter().map(Into::into).collect(),
            },
        }
    }

    /// Formats a clean, ASCII-friendly OS window title prefixed with `app_name`
    /// (for example `"scry - Save Media As"`), stripping trailing Unicode/ASCII ellipses
    /// so tiling window managers like Sway can match all `scry` dialogs with a single rule
    /// such as `for_window [title="^scry - "] floating enable`.
    pub fn formatted_window_title(&self, app_name: &str) -> String {
        let app = app_name.trim();
        let cleaned = self
            .title
            .trim()
            .trim_end_matches('…')
            .trim_end_matches("...")
            .trim();
        if app.is_empty() {
            return cleaned.to_string();
        }
        if cleaned.is_empty() {
            return app.to_string();
        }
        let prefix = format!("{app} - ");
        if cleaned
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(&prefix))
        {
            cleaned.to_string()
        } else {
            format!("{prefix}{cleaned}")
        }
    }
}

/// Sandbox-safe native file or directory picker request.
/// Resolves immediately to `None` when `ShellProfile::is_sandboxed` is `true`.
pub struct FileDialogRequest<M> {
    pub spec: FileDialogSpec,
    pub on_picked: Arc<dyn Fn(Option<PathBuf>) -> M + Send + Sync>,
}

impl<M> Clone for FileDialogRequest<M> {
    fn clone(&self) -> Self {
        Self {
            spec: self.spec.clone(),
            on_picked: Arc::clone(&self.on_picked),
        }
    }
}

impl<M> std::fmt::Debug for FileDialogRequest<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileDialogRequest")
            .field("spec", &self.spec)
            .finish()
    }
}

impl<M: 'static> FileDialogRequest<M> {
    pub fn new(
        spec: FileDialogSpec,
        on_picked: impl Fn(Option<PathBuf>) -> M + Send + Sync + 'static,
    ) -> Self {
        Self {
            spec,
            on_picked: Arc::new(on_picked),
        }
    }

    pub fn pick_directory(
        title: impl Into<String>,
        initial_path: Option<PathBuf>,
        on_picked: impl Fn(Option<PathBuf>) -> M + Send + Sync + 'static,
    ) -> Self {
        Self::new(FileDialogSpec::directory(title, initial_path), on_picked)
    }

    pub fn open_file(
        title: impl Into<String>,
        initial_path: Option<PathBuf>,
        filter_name: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
        on_picked: impl Fn(Option<PathBuf>) -> M + Send + Sync + 'static,
    ) -> Self {
        Self::new(
            FileDialogSpec::open_file(title, initial_path, filter_name, extensions),
            on_picked,
        )
    }

    pub fn save_file(
        title: impl Into<String>,
        initial_path: Option<PathBuf>,
        filter_name: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
        on_picked: impl Fn(Option<PathBuf>) -> M + Send + Sync + 'static,
    ) -> Self {
        Self::new(
            FileDialogSpec::save_file(title, initial_path, filter_name, extensions),
            on_picked,
        )
    }

    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> FileDialogRequest<N> {
        let cb = self.on_picked;
        FileDialogRequest {
            spec: self.spec,
            on_picked: Arc::new(move |p| f(cb(p))),
        }
    }
}

/// Declarative filesystem path editor row (`Browse…`, optional `Save`, `Open Folder`, and `Reset`).
pub struct SettingsPathRowData<M> {
    pub label: String,
    pub description: Option<String>,
    pub placeholder: String,
    pub draft_value: String,
    pub active_value: String,
    pub show_active_caption: bool,
    pub always_enable_save: bool,
    pub on_input: Arc<dyn Fn(String) -> M + Send + Sync>,
    pub on_save: Option<M>,
    /// Native file/directory picker dialog executed directly by the shell frontend (sandbox-safe).
    pub browse_dialog: Option<FileDialogRequest<M>>,
    /// Alternative message emitted when `browse_dialog` is `None`.
    pub on_browse: Option<M>,
    pub on_open_folder: Option<M>,
    pub on_reset: Option<M>,
}

impl<M: Clone> Clone for SettingsPathRowData<M> {
    fn clone(&self) -> Self {
        Self {
            label: self.label.clone(),
            description: self.description.clone(),
            placeholder: self.placeholder.clone(),
            draft_value: self.draft_value.clone(),
            active_value: self.active_value.clone(),
            show_active_caption: self.show_active_caption,
            always_enable_save: self.always_enable_save,
            on_input: Arc::clone(&self.on_input),
            on_save: self.on_save.clone(),
            browse_dialog: self.browse_dialog.clone(),
            on_browse: self.on_browse.clone(),
            on_open_folder: self.on_open_folder.clone(),
            on_reset: self.on_reset.clone(),
        }
    }
}

impl<M: std::fmt::Debug> std::fmt::Debug for SettingsPathRowData<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsPathRowData")
            .field("label", &self.label)
            .field("draft_value", &self.draft_value)
            .field("active_value", &self.active_value)
            .finish()
    }
}

impl<M: 'static> SettingsPathRowData<M> {
    pub fn new(
        label: impl Into<String>,
        placeholder: impl Into<String>,
        draft_value: impl Into<String>,
        active_value: impl Into<String>,
        on_input: impl Fn(String) -> M + Send + Sync + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            description: None,
            placeholder: placeholder.into(),
            draft_value: draft_value.into(),
            active_value: active_value.into(),
            show_active_caption: true,
            always_enable_save: false,
            on_input: Arc::new(on_input),
            on_save: None,
            browse_dialog: None,
            on_browse: None,
            on_open_folder: None,
            on_reset: None,
        }
    }

    pub fn with_description(mut self, desc: impl Into<String>) -> Self {
        self.description = Some(desc.into());
        self
    }

    pub fn with_browse_dialog(mut self, dialog: FileDialogRequest<M>) -> Self {
        self.browse_dialog = Some(dialog);
        self
    }

    pub fn with_on_browse(mut self, msg: M) -> Self {
        self.on_browse = Some(msg);
        self
    }

    pub fn with_save(mut self, msg: M) -> Self {
        self.on_save = Some(msg);
        self
    }

    pub fn with_open_folder(mut self, msg: M) -> Self {
        self.on_open_folder = Some(msg);
        self
    }

    pub fn with_reset(mut self, msg: Option<M>) -> Self {
        self.on_reset = msg;
        self
    }

    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> SettingsPathRowData<N> {
        let on_in = self.on_input;
        let f_in = f.clone();
        SettingsPathRowData {
            label: self.label,
            description: self.description,
            placeholder: self.placeholder,
            draft_value: self.draft_value,
            active_value: self.active_value,
            show_active_caption: self.show_active_caption,
            always_enable_save: self.always_enable_save,
            on_input: Arc::new(move |s| f_in(on_in(s))),
            on_save: self.on_save.map(&f),
            browse_dialog: self.browse_dialog.map(|d| d.map(f.clone())),
            on_browse: self.on_browse.map(&f),
            on_open_folder: self.on_open_folder.map(&f),
            on_reset: self.on_reset.map(f),
        }
    }
}

/// Declarative settings control inside a [`SettingsCardSpec`].
pub enum SettingsControlSpec<M> {
    Toggle {
        id: Option<String>,
        label: String,
        description: Option<String>,
        value: bool,
        enabled: bool,
        on_toggle: Arc<dyn Fn(bool) -> M + Send + Sync>,
    },
    Stepper {
        label: String,
        description: Option<String>,
        value_display: String,
        inline_input: Option<SettingsInlineInput<M>>,
        decrement_label: String,
        on_decrement: Option<M>,
        increment_label: String,
        on_increment: Option<M>,
        extra_chips: Vec<SettingsButtonSpec<M>>,
        reset: Option<SettingsButtonSpec<M>>,
    },
    TextInput {
        label: String,
        description: Option<String>,
        value: String,
        placeholder: String,
        is_password: bool,
        input_width: Option<f32>,
        on_input: Arc<dyn Fn(String) -> M + Send + Sync>,
        on_submit: Option<M>,
        trailing_button: Option<SettingsButtonSpec<M>>,
        reset: Option<SettingsButtonSpec<M>>,
    },
    InputRow {
        fields: Vec<SettingsInputField<M>>,
        trailing_buttons: Vec<SettingsButtonSpec<M>>,
    },
    SegmentedChoices {
        label: Option<String>,
        description: Option<String>,
        options: Vec<SettingsChoiceOption<M>>,
        trailing_badges: Vec<SettingsBadgeSpec>,
        reset: Option<SettingsButtonSpec<M>>,
    },
    Dropdown {
        id: String,
        label: String,
        description: Option<String>,
        options: Vec<String>,
        selected: Option<String>,
        placeholder: String,
        on_select: Arc<dyn Fn(String) -> M + Send + Sync>,
    },
    ImagePreviewRow {
        label: String,
        description: Option<String>,
        images: Vec<(PathBuf, String)>,
    },
    PathRow(SettingsPathRowData<M>),
    TextArea {
        id: String,
        label: Option<String>,
        description: Option<String>,
        summary_badge: Option<String>,
        value: String,
        placeholder: String,
        min_height: f32,
        on_change: Arc<dyn Fn(String) -> M + Send + Sync>,
        header_reset: Option<SettingsButtonSpec<M>>,
        footer_caption: Option<String>,
    },
    StatusBadges {
        badges: Vec<SettingsBadgeSpec>,
    },
    InfoCallout {
        id: Option<String>,
        text: String,
        tone: SettingsTone,
        trailing_button: Option<SettingsButtonSpec<M>>,
    },
    ButtonRow {
        label: Option<String>,
        description: Option<String>,
        buttons: Vec<SettingsButtonSpec<M>>,
    },
    ColorHexRow {
        label: String,
        description: Option<String>,
        value: String,
        preview_rgba: Option<[u8; 4]>,
        fallback_rgba: Option<[u8; 4]>,
        on_change: Arc<dyn Fn(String) -> M + Send + Sync>,
        reset: Option<SettingsButtonSpec<M>>,
    },
    SectionHeader {
        title: String,
    },
    KeybindCaptureRow {
        label: String,
        description: Option<String>,
        sequences: Vec<String>,
        is_modified: bool,
        is_recording: bool,
        recording_prompt: String,
        collision_badge: Option<SettingsBadgeSpec>,
        csv_value: String,
        has_dirty_draft: bool,
        is_invalid: bool,
        on_csv_change: Option<Arc<dyn Fn(String) -> M + Send + Sync>>,
        on_csv_submit: Option<M>,
        on_csv_blur: Option<M>,
        on_csv_cancel: Option<M>,
        on_start_record: M,
        on_commit_record: Option<M>,
        on_cancel_record: M,
        on_reset: Option<M>,
    },
}

impl<M: std::fmt::Debug> std::fmt::Debug for SettingsControlSpec<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Toggle { label, value, .. } => f
                .debug_struct("Toggle")
                .field("label", label)
                .field("value", value)
                .finish(),
            Self::Stepper {
                label,
                value_display,
                ..
            } => f
                .debug_struct("Stepper")
                .field("label", label)
                .field("value_display", value_display)
                .finish(),
            Self::TextInput {
                label,
                value,
                is_password,
                ..
            } => f
                .debug_struct("TextInput")
                .field("label", label)
                .field("value", if *is_password { &"***" } else { value })
                .finish(),
            Self::InputRow { fields, .. } => f
                .debug_struct("InputRow")
                .field("field_count", &fields.len())
                .finish(),
            Self::SegmentedChoices { label, options, .. } => f
                .debug_struct("SegmentedChoices")
                .field("label", label)
                .field("option_count", &options.len())
                .finish(),
            Self::Dropdown {
                id,
                label,
                options,
                selected,
                ..
            } => f
                .debug_struct("Dropdown")
                .field("id", id)
                .field("label", label)
                .field("option_count", &options.len())
                .field("selected", selected)
                .finish(),
            Self::ImagePreviewRow { label, images, .. } => f
                .debug_struct("ImagePreviewRow")
                .field("label", label)
                .field("image_count", &images.len())
                .finish(),
            Self::PathRow(data) => f.debug_tuple("PathRow").field(data).finish(),
            Self::TextArea {
                id, label, value, ..
            } => f
                .debug_struct("TextArea")
                .field("id", id)
                .field("label", label)
                .field("len", &value.len())
                .finish(),
            Self::StatusBadges { badges } => f
                .debug_struct("StatusBadges")
                .field("badges", badges)
                .finish(),
            Self::InfoCallout {
                id, text, tone, ..
            } => f
                .debug_struct("InfoCallout")
                .field("id", id)
                .field("text", text)
                .field("tone", tone)
                .finish(),
            Self::ButtonRow { label, buttons, .. } => f
                .debug_struct("ButtonRow")
                .field("label", label)
                .field("button_count", &buttons.len())
                .finish(),
            Self::ColorHexRow {
                label,
                value,
                preview_rgba,
                ..
            } => f
                .debug_struct("ColorHexRow")
                .field("label", label)
                .field("value", value)
                .field("preview_rgba", preview_rgba)
                .finish(),
            Self::SectionHeader { title } => f
                .debug_struct("SectionHeader")
                .field("title", title)
                .finish(),
            Self::KeybindCaptureRow {
                label,
                sequences,
                is_recording,
                has_dirty_draft,
                ..
            } => f
                .debug_struct("KeybindCaptureRow")
                .field("label", label)
                .field("sequences", sequences)
                .field("is_recording", is_recording)
                .field("has_dirty_draft", has_dirty_draft)
                .finish(),
        }
    }
}

impl<M: 'static> SettingsControlSpec<M> {
    pub fn toggle(
        label: impl Into<String>,
        description: Option<String>,
        value: bool,
        on_toggle: impl Fn(bool) -> M + Send + Sync + 'static,
    ) -> Self {
        Self::Toggle {
            id: None,
            label: label.into(),
            description,
            value,
            enabled: true,
            on_toggle: Arc::new(on_toggle),
        }
    }

    pub fn toggle_with_id(
        id: impl Into<String>,
        label: impl Into<String>,
        description: Option<String>,
        value: bool,
        on_toggle: impl Fn(bool) -> M + Send + Sync + 'static,
    ) -> Self {
        Self::Toggle {
            id: Some(id.into()),
            label: label.into(),
            description,
            value,
            enabled: true,
            on_toggle: Arc::new(on_toggle),
        }
    }

    pub fn with_enabled(mut self, is_enabled: bool) -> Self {
        if let Self::Toggle { enabled, .. } = &mut self {
            *enabled = is_enabled;
        }
        self
    }

    pub fn color_hex_row(
        label: impl Into<String>,
        description: Option<String>,
        value: impl Into<String>,
        fallback_hex: Option<&str>,
        on_change: impl Fn(String) -> M + Send + Sync + 'static,
        reset: Option<SettingsButtonSpec<M>>,
    ) -> Self {
        let val = value.into();
        let preview_rgba = parse_hex_rgba(&val);
        let fallback_rgba = fallback_hex.and_then(parse_hex_rgba);
        Self::ColorHexRow {
            label: label.into(),
            description,
            value: val,
            preview_rgba,
            fallback_rgba,
            on_change: Arc::new(on_change),
            reset,
        }
    }

    pub fn text_input(
        label: impl Into<String>,
        description: Option<String>,
        value: impl Into<String>,
        placeholder: impl Into<String>,
        on_input: impl Fn(String) -> M + Send + Sync + 'static,
    ) -> Self {
        Self::TextInput {
            label: label.into(),
            description,
            value: value.into(),
            placeholder: placeholder.into(),
            is_password: false,
            input_width: None,
            on_input: Arc::new(on_input),
            on_submit: None,
            trailing_button: None,
            reset: None,
        }
    }

    pub fn simple_stepper(
        label: impl Into<String>,
        description: Option<String>,
        value_display: impl Into<String>,
        on_decrement: Option<M>,
        on_increment: Option<M>,
        on_reset: Option<M>,
    ) -> Self {
        Self::Stepper {
            label: label.into(),
            description,
            value_display: value_display.into(),
            inline_input: None,
            decrement_label: "−".to_string(),
            on_decrement,
            increment_label: "+".to_string(),
            on_increment,
            extra_chips: Vec::new(),
            reset: Some(match on_reset {
                Some(m) => SettingsButtonSpec::chip("Reset", m),
                None => SettingsButtonSpec::disabled_chip("Reset"),
            }),
        }
    }

    pub fn section_header(title: impl Into<String>) -> Self {
        Self::SectionHeader {
            title: title.into(),
        }
    }

    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> SettingsControlSpec<N> {
        match self {
            Self::Toggle {
                id,
                label,
                description,
                value,
                enabled,
                on_toggle,
            } => {
                let f_tog = f.clone();
                SettingsControlSpec::Toggle {
                    id,
                    label,
                    description,
                    value,
                    enabled,
                    on_toggle: Arc::new(move |b| f_tog(on_toggle(b))),
                }
            }
            Self::Stepper {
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
            } => SettingsControlSpec::Stepper {
                label,
                description,
                value_display,
                inline_input: inline_input.map(|inp| inp.map(f.clone())),
                decrement_label,
                on_decrement: on_decrement.map(&f),
                increment_label,
                on_increment: on_increment.map(&f),
                extra_chips: extra_chips.into_iter().map(|c| c.map(&f)).collect(),
                reset: reset.map(|r| r.map(f)),
            },
            Self::TextInput {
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
                let f_in = f.clone();
                SettingsControlSpec::TextInput {
                    label,
                    description,
                    value,
                    placeholder,
                    is_password,
                    input_width,
                    on_input: Arc::new(move |s| f_in(on_input(s))),
                    on_submit: on_submit.map(&f),
                    trailing_button: trailing_button.map(|b| b.map(&f)),
                    reset: reset.map(|r| r.map(f)),
                }
            }
            Self::InputRow {
                fields,
                trailing_buttons,
            } => SettingsControlSpec::InputRow {
                fields: fields.into_iter().map(|fld| fld.map(f.clone())).collect(),
                trailing_buttons: trailing_buttons.into_iter().map(|b| b.map(&f)).collect(),
            },
            Self::SegmentedChoices {
                label,
                description,
                options,
                trailing_badges,
                reset,
            } => SettingsControlSpec::SegmentedChoices {
                label,
                description,
                options: options.into_iter().map(|o| o.map(&f)).collect(),
                trailing_badges,
                reset: reset.map(|r| r.map(f)),
            },
            Self::Dropdown {
                id,
                label,
                description,
                options,
                selected,
                placeholder,
                on_select,
            } => SettingsControlSpec::Dropdown {
                id,
                label,
                description,
                options,
                selected,
                placeholder,
                on_select: Arc::new(move |s| f(on_select(s))),
            },
            Self::ImagePreviewRow {
                label,
                description,
                images,
            } => SettingsControlSpec::ImagePreviewRow {
                label,
                description,
                images,
            },
            Self::PathRow(data) => SettingsControlSpec::PathRow(data.map(f)),
            Self::TextArea {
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
                let f_ch = f.clone();
                SettingsControlSpec::TextArea {
                    id,
                    label,
                    description,
                    summary_badge,
                    value,
                    placeholder,
                    min_height,
                    on_change: Arc::new(move |s| f_ch(on_change(s))),
                    header_reset: header_reset.map(|r| r.map(f)),
                    footer_caption,
                }
            }
            Self::StatusBadges { badges } => SettingsControlSpec::StatusBadges { badges },
            Self::InfoCallout {
                id,
                text,
                tone,
                trailing_button,
            } => SettingsControlSpec::InfoCallout {
                id,
                text,
                tone,
                trailing_button: trailing_button.map(|b| b.map(f)),
            },
            Self::ButtonRow {
                label,
                description,
                buttons,
            } => SettingsControlSpec::ButtonRow {
                label,
                description,
                buttons: buttons.into_iter().map(|b| b.map(&f)).collect(),
            },
            Self::ColorHexRow {
                label,
                description,
                value,
                preview_rgba,
                fallback_rgba,
                on_change,
                reset,
            } => {
                let f_ch = f.clone();
                SettingsControlSpec::ColorHexRow {
                    label,
                    description,
                    value,
                    preview_rgba,
                    fallback_rgba,
                    on_change: Arc::new(move |s| f_ch(on_change(s))),
                    reset: reset.map(|r| r.map(f)),
                }
            }
            Self::SectionHeader { title } => SettingsControlSpec::SectionHeader { title },
            Self::KeybindCaptureRow {
                label,
                description,
                sequences,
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
                let mapped_csv = on_csv_change.map(|cb| {
                    let f_csv = f.clone();
                    Arc::new(move |s| f_csv(cb(s))) as Arc<dyn Fn(String) -> N + Send + Sync>
                });
                SettingsControlSpec::KeybindCaptureRow {
                    label,
                    description,
                    sequences,
                    is_modified,
                    is_recording,
                    recording_prompt,
                    collision_badge,
                    csv_value,
                    has_dirty_draft,
                    is_invalid,
                    on_csv_change: mapped_csv,
                    on_csv_submit: on_csv_submit.map(&f),
                    on_csv_blur: on_csv_blur.map(&f),
                    on_csv_cancel: on_csv_cancel.map(&f),
                    on_start_record: f(on_start_record),
                    on_commit_record: on_commit_record.map(&f),
                    on_cancel_record: f(on_cancel_record),
                    on_reset: on_reset.map(f),
                }
            }
        }
    }
}

/// Themed card container grouping related [`SettingsControlSpec`] items inside a [`SettingsSectionSpec`].
#[derive(Debug)]
pub struct SettingsCardSpec<M> {
    pub id: Option<String>,
    pub title: String,
    pub subtitle: Option<String>,
    pub reset_action: Option<(String, M)>,
    pub controls: Vec<SettingsControlSpec<M>>,
}

impl<M: 'static> SettingsCardSpec<M> {
    pub fn new(title: impl Into<String>, controls: Vec<SettingsControlSpec<M>>) -> Self {
        Self {
            id: None,
            title: title.into(),
            subtitle: None,
            reset_action: None,
            controls,
        }
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn with_reset(mut self, label: impl Into<String>, msg: M) -> Self {
        self.reset_action = Some((label.into(), msg));
        self
    }

    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> SettingsCardSpec<N> {
        let reset_action = self.reset_action.map(|(lbl, m)| (lbl, f(m)));
        let controls = self
            .controls
            .into_iter()
            .map(|c| c.map(f.clone()))
            .collect();
        SettingsCardSpec {
            id: self.id,
            title: self.title,
            subtitle: self.subtitle,
            reset_action,
            controls,
        }
    }
}

/// Top-level declarative schema returned by `PluginCore::settings_section_spec`.
#[derive(Debug)]
pub struct SettingsSectionSpec<M> {
    pub cards: Vec<SettingsCardSpec<M>>,
}

impl<M> Default for SettingsSectionSpec<M> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<M> SettingsSectionSpec<M> {
    pub fn empty() -> Self {
        Self { cards: Vec::new() }
    }

    pub fn new(cards: Vec<SettingsCardSpec<M>>) -> Self {
        Self { cards }
    }

    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    pub fn card(&self, index: usize) -> Option<&SettingsCardSpec<M>> {
        self.cards.get(index)
    }

    pub fn iter_controls(&self) -> impl Iterator<Item = &SettingsControlSpec<M>> {
        self.cards.iter().flat_map(|c| c.controls.iter())
    }

    pub fn find_text_area(&self, area_id: &str) -> Option<&SettingsControlSpec<M>> {
        self.iter_controls().find(|ctrl| {
            matches!(ctrl, SettingsControlSpec::TextArea { id, .. } if id == area_id)
        })
    }
}

impl<M: 'static> SettingsSectionSpec<M> {
    pub fn map<N: 'static>(
        self,
        f: impl Fn(M) -> N + Clone + Send + Sync + 'static,
    ) -> SettingsSectionSpec<N> {
        SettingsSectionSpec {
            cards: self.cards.into_iter().map(|c| c.map(f.clone())).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_dialog_spec_formatted_window_title_normalizes_ellipsis_and_prefixes_app_name() {
        let spec = FileDialogSpec::save_file("Save Media As…", None, "Media", ["png"]);
        assert_eq!(spec.formatted_window_title("scry"), "scry - Save Media As");
        assert_eq!(
            spec.formatted_window_title("scry-chan"),
            "scry-chan - Save Media As"
        );
        assert_eq!(spec.formatted_window_title(""), "Save Media As");

        let ascii_dots = FileDialogSpec::open_file("Attach File...", None, "All", ["*"]);
        assert_eq!(
            ascii_dots.formatted_window_title("scry"),
            "scry - Attach File"
        );

        let already_prefixed =
            FileDialogSpec::directory("scry - Select Storage Directory", None);
        assert_eq!(
            already_prefixed.formatted_window_title("scry"),
            "scry - Select Storage Directory"
        );
    }
}
