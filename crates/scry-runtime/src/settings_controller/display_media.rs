use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use scry_core::{
    CustomColors, ImageScalingMode, PluginThemeOverride, SidebarTabStyle, ThemePreset,
    resolve_theme_colors,
};

use crate::route::SettingsStatus;
use crate::settings_spec::{
    SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
    SettingsControlSpec, SettingsInlineInput, SettingsPathRowData, SettingsSectionSpec,
    SettingsTone, parse_hex_rgba,
};

use super::{
    PickerAction, PluginSettingsSummary, SettingsController, SettingsOutcome, SettingsPluginHost,
    ShellSettingsMessage,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum ColorDraftKey {
    Global(String),
    Plugin { plugin_id: String, field: String },
}

const DISPLAY_TYPOGRAPHY_CARD_TITLE: &str = "Display & Typography";
const DISPLAY_TYPOGRAPHY_CARD_SUBTITLE: &str =
    "Configure application-wide DPI zoom alongside specific base point sizes for UI chrome, sidebar tabs, and posts.";
const UI_SCALE_ROW_LABEL: &str = "UI & Font Scale";
const UI_SCALE_ROW_DESC: &str = "Scales the entire application in 0.1x steps (0.5x – 2.5x).";
const UI_FONT_ROW_LABEL: &str = "UI Chrome Font Size";
const UI_FONT_ROW_DESC: &str =
    "Base point size (9pt – 24pt, default 13pt) for general shell UI text, buttons, and menus.";
const TAB_FONT_ROW_LABEL: &str = "Sidebar Tab Font Size";
const TAB_FONT_ROW_DESC: &str =
    "Base point size (9pt – 22pt, default 12pt) for Tree Style Tab titles and sidebar chrome.";
const POST_FONT_ROW_LABEL: &str = "Post Font Size";
const POST_FONT_ROW_DESC: &str =
    "Base point size (9pt – 28pt, default 13pt) for posts, comments, notes, and unified feed cards.";

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
struct DisplayTypographyViewModel {
    ui_scale: f32,
    can_dec_scale: bool,
    can_inc_scale: bool,
    is_scale_modified: bool,
    scale_pill_label: String,
    ui_font_pt: u16,
    can_dec_ui_pt: bool,
    can_inc_ui_pt: bool,
    is_ui_pt_modified: bool,
    ui_font_pill_label: String,
    tab_font_pt: u16,
    can_dec_tab_pt: bool,
    can_inc_tab_pt: bool,
    is_tab_pt_modified: bool,
    tab_font_pill_label: String,
    post_font_pt: u16,
    can_dec_post_pt: bool,
    can_inc_post_pt: bool,
    is_post_pt_modified: bool,
    post_font_pill_label: String,
    any_modified: bool,
}

impl DisplayTypographyViewModel {
    fn from_settings(shell_settings: &scry_core::ShellSettings) -> Self {
        let ui_scale = scry_core::normalize_ui_scale(shell_settings.ui_scale);
        let can_dec_scale = ui_scale > scry_core::MIN_UI_SCALE + 0.01;
        let can_inc_scale = ui_scale < scry_core::MAX_UI_SCALE - 0.01;
        let is_scale_modified = (ui_scale - scry_core::DEFAULT_UI_SCALE).abs() > 0.01;

        let ui_font_pt = scry_core::normalize_ui_font_size(shell_settings.ui_font_size);
        let can_dec_ui_pt = ui_font_pt > scry_core::MIN_UI_FONT_SIZE_PT;
        let can_inc_ui_pt = ui_font_pt < scry_core::MAX_UI_FONT_SIZE_PT;
        let is_ui_pt_modified = ui_font_pt != scry_core::DEFAULT_UI_FONT_SIZE_PT;

        let tab_font_pt = scry_core::normalize_tab_font_size(shell_settings.tab_font_size);
        let can_dec_tab_pt = tab_font_pt > scry_core::MIN_TAB_FONT_SIZE_PT;
        let can_inc_tab_pt = tab_font_pt < scry_core::MAX_TAB_FONT_SIZE_PT;
        let is_tab_pt_modified = tab_font_pt != scry_core::DEFAULT_TAB_FONT_SIZE_PT;

        let post_font_pt = scry_core::normalize_post_font_size(shell_settings.post_font_size);
        let can_dec_post_pt = post_font_pt > scry_core::MIN_POST_FONT_SIZE_PT;
        let can_inc_post_pt = post_font_pt < scry_core::MAX_POST_FONT_SIZE_PT;
        let is_post_pt_modified = post_font_pt != scry_core::DEFAULT_POST_FONT_SIZE_PT;

        Self {
            ui_scale,
            can_dec_scale,
            can_inc_scale,
            is_scale_modified,
            scale_pill_label: format!("{ui_scale:.1}x ({:.0}%)", ui_scale * 100.0),
            ui_font_pt,
            can_dec_ui_pt,
            can_inc_ui_pt,
            is_ui_pt_modified,
            ui_font_pill_label: format!("{ui_font_pt}pt"),
            tab_font_pt,
            can_dec_tab_pt,
            can_inc_tab_pt,
            is_tab_pt_modified,
            tab_font_pill_label: format!("{tab_font_pt}pt"),
            post_font_pt,
            can_dec_post_pt,
            can_inc_post_pt,
            is_post_pt_modified,
            post_font_pill_label: format!("{post_font_pt}pt"),
            any_modified: is_scale_modified
                || is_ui_pt_modified
                || is_tab_pt_modified
                || is_post_pt_modified,
        }
    }
}

impl SettingsController {
    pub(super) fn refresh_cached_colors(&mut self) {
        self.cached_global_colors = resolve_theme_colors(
            &self.settings.theme,
            self.settings.custom_colors.as_ref(),
        );
        self.cached_plugin_colors.clear();
        for (pid, ov) in &self.settings.plugin_themes {
            self.cached_plugin_colors.insert(
                pid.clone(),
                resolve_theme_colors(&ov.theme, ov.custom_colors.as_ref()),
            );
        }
        self.color_revision = self.color_revision.wrapping_add(1);
    }

    pub fn effective_screenshots_directory(&self) -> PathBuf {
        self.profile.effective_screenshots_dir(&self.settings)
    }


    pub fn color_revision(&self) -> u64 {
        self.color_revision
    }

    pub fn global_colors(&self) -> &CustomColors {
        &self.cached_global_colors
    }

    pub fn plugin_colors_map(&self) -> &HashMap<String, CustomColors> {
        &self.cached_plugin_colors
    }


    pub fn content_colors(&self, plugin_id: Option<&str>) -> &CustomColors {
        plugin_id
            .and_then(|pid| self.cached_plugin_colors.get(pid))
            .unwrap_or(&self.cached_global_colors)
    }

    pub fn sidebar_colors(&self, plugin_id: Option<&str>) -> &CustomColors {
        if self.settings.keep_sidebar_global_theme {
            &self.cached_global_colors
        } else {
            self.content_colors(plugin_id)
        }
    }


    pub fn global_color_draft(&self, field: &str) -> Option<&str> {
        self.custom_color_drafts
            .get(&ColorDraftKey::Global(field.to_string()))
            .map(String::as_str)
    }


    pub fn fallback_browser_draft(&self) -> &str {
        &self.fallback_browser_draft
    }

    // --- Live Keybind Chord & Sequence Recording ---


    pub fn toggle_feed_sort_order(&mut self) -> bool {
        self.settings.unified_feed_newest_first = !self.settings.unified_feed_newest_first;
        self.persist_shell_settings();
        self.settings.unified_feed_newest_first
    }

    pub fn toggle_feed_media_only(&mut self) -> bool {
        self.settings.unified_feed_media_only = !self.settings.unified_feed_media_only;
        self.persist_shell_settings();
        self.settings.unified_feed_media_only
    }

    pub fn set_unified_feed_card_width_mode(&mut self, mode: Option<scry_core::CardWidthMode>) {
        self.settings.unified_feed_card_width_mode = mode;
        self.persist_shell_settings();
    }

    pub fn set_context_sidebar_open(&mut self, open: bool) {
        self.settings.context_sidebar_open = open;
        self.persist_shell_settings();
    }

    pub fn set_context_sidebar_width(&mut self, width: f32) {
        self.settings.context_sidebar_width = scry_core::clamp_context_sidebar_width(width);
        self.persist_shell_settings();
    }

    pub fn set_context_sidebar_split_ratio(&mut self, ratio: f32) {
        self.settings.context_sidebar_split_ratio =
            scry_core::clamp_context_sidebar_split_ratio(ratio);
        self.persist_shell_settings();
    }

    pub fn set_context_sidebar_slim_rail_open(&mut self, open: bool) {
        self.settings.context_sidebar_slim_rail_open = open;
        self.persist_shell_settings();
    }

    pub fn set_context_sidebar_panel_pref(&mut self, route_kind: String, panel_id: String) {
        self.settings
            .context_sidebar_panel_prefs
            .insert(route_kind, panel_id);
        self.persist_shell_settings();
    }

    pub fn compiled_unified_feed_filter_rules(
        &self,
    ) -> &[(
        scry_core::FeedFilterRule,
        crate::text_matcher::CompiledTextMatcher,
    )] {
        &self.compiled_uf_filter_rules
    }

    pub(super) fn recompile_unified_feed_filter_rules(&mut self) {
        self.compiled_uf_filter_rules = self
            .settings
            .unified_feed_filter_rules
            .iter()
            .map(|r| {
                let matcher =
                    crate::text_matcher::CompiledTextMatcher::compile_filter_pattern(&r.pattern);
                (r.clone(), matcher)
            })
            .collect();
    }


    pub fn unified_feed_filter_rules_text(&self) -> &str {
        &self.uf_filter_rules_text_draft
    }

    pub(super) fn sync_unified_feed_filter_rules_text(&mut self) {
        self.uf_filter_rules_text_draft =
            scry_core::format_feed_filter_rules_text(&self.settings.unified_feed_filter_rules);
        self.uf_filter_rules_text_error = None;
    }


    pub fn set_global_theme(&mut self, theme_id: impl Into<String>) -> SettingsOutcome {
        let theme_id = theme_id.into();
        if theme_id.eq_ignore_ascii_case("custom") && self.settings.custom_colors.is_none() {
            let cur = self.cached_global_colors.clone();
            self.settings.custom_colors = Some(cur);
        }
        self.custom_color_drafts
            .retain(|k, _| !matches!(k, ColorDraftKey::Global(_)));
        self.settings.theme = theme_id;
        self.refresh_cached_colors();
        self.persist_shell_settings();
        SettingsOutcome::none().with_rebind(false)
    }

    pub fn load_preset_into_global_custom(&mut self, preset_id: &str) -> SettingsOutcome {
        let Some(preset) = ThemePreset::from_id(preset_id) else {
            return SettingsOutcome::none();
        };
        self.settings.custom_colors = Some(preset.colors());
        self.settings.theme = "custom".to_string();
        self.custom_color_drafts
            .retain(|k, _| !matches!(k, ColorDraftKey::Global(_)));
        self.refresh_cached_colors();
        self.persist_shell_settings();
        SettingsOutcome::none().with_rebind(false)
    }

    pub fn set_custom_color(
        &mut self,
        field: impl Into<String>,
        value: impl Into<String>,
    ) -> SettingsOutcome {
        let field = field.into();
        let value = value.into();
        self.custom_color_drafts
            .insert(ColorDraftKey::Global(field.clone()), value.clone());
        if let Some(norm) = CustomColors::normalize_hex_color(&value) {
            let mut colors = self
                .settings
                .custom_colors
                .clone()
                .unwrap_or_else(|| self.settings.global_colors());
            if colors.set_field(&field, norm) {
                self.settings.custom_colors = Some(colors);
                self.settings.theme = "custom".to_string();
                self.refresh_cached_colors();
                self.persist_shell_settings();
                return SettingsOutcome::none().with_rebind(false);
            }
        }
        SettingsOutcome::none()
    }

    pub fn set_keep_sidebar_global(&mut self, keep: bool) {
        self.settings.keep_sidebar_global_theme = keep;
        self.persist_shell_settings();
    }

    pub fn set_sidebar_tab_style(&mut self, style: SidebarTabStyle) {
        self.settings.sidebar_tab_style = style;
        self.persist_shell_settings();
    }

    pub fn set_lightbox_filmstrip_open(&mut self, open: bool) {
        self.settings.lightbox_filmstrip_open = open;
        self.persist_shell_settings();
    }

    pub fn set_image_scaling_mode(&mut self, mode: ImageScalingMode) {
        self.settings.image_scaling_mode = mode;
        self.persist_shell_settings();
    }

    pub fn set_link_embed_mode(&mut self, mode: scry_core::LinkEmbedMode) {
        self.settings.link_embed_mode = mode;
        self.persist_shell_settings();
    }

    pub fn set_smooth_keyboard_scrolling(&mut self, enabled: bool) {
        self.settings.smooth_keyboard_scrolling = enabled;
        self.persist_shell_settings();
    }

    pub fn set_focus_scroll_alignment(&mut self, alignment: scry_core::FocusScrollAlignment) {
        self.settings.focus_scroll_alignment = alignment;
        self.persist_shell_settings();
    }


    pub fn step_ui_scale(&mut self, delta: f32) -> f32 {
        let next = self.settings.step_ui_scale(delta);
        self.persist_shell_settings();
        next
    }

    pub fn reset_ui_scale(&mut self) {
        self.settings.reset_ui_scale();
        self.persist_shell_settings();
    }


    pub fn set_plugin_theme_override(
        &mut self,
        plugin_id: impl Into<String>,
        theme: Option<String>,
    ) -> SettingsOutcome {
        let plugin_id = plugin_id.into();
        self.custom_color_drafts.retain(|k, _| {
            !matches!(k, ColorDraftKey::Plugin { plugin_id: pid, .. } if pid == &plugin_id)
        });
        if let Some(t) = theme {
            let existing_custom = self
                .settings
                .plugin_themes
                .get(&plugin_id)
                .and_then(|o| o.custom_colors.clone());
            let custom_colors = if t.eq_ignore_ascii_case("custom") {
                Some(
                    existing_custom
                        .unwrap_or_else(|| self.content_colors(Some(&plugin_id)).clone()),
                )
            } else {
                existing_custom
            };
            self.settings.plugin_themes.insert(
                plugin_id,
                PluginThemeOverride {
                    theme: t,
                    custom_colors,
                },
            );
        } else {
            self.settings.plugin_themes.remove(&plugin_id);
        }
        self.refresh_cached_colors();
        self.persist_shell_settings();
        SettingsOutcome::none().with_rebind(false)
    }

    pub fn load_preset_into_plugin_custom(
        &mut self,
        plugin_id: impl Into<String>,
        preset_id: &str,
    ) -> SettingsOutcome {
        let Some(preset) = ThemePreset::from_id(preset_id) else {
            return SettingsOutcome::none();
        };
        let plugin_id = plugin_id.into();
        self.custom_color_drafts.retain(|k, _| {
            !matches!(k, ColorDraftKey::Plugin { plugin_id: pid, .. } if pid == &plugin_id)
        });
        self.settings.plugin_themes.insert(
            plugin_id,
            PluginThemeOverride {
                theme: "custom".to_string(),
                custom_colors: Some(preset.colors()),
            },
        );
        self.refresh_cached_colors();
        self.persist_shell_settings();
        SettingsOutcome::none().with_rebind(false)
    }

    pub fn set_plugin_custom_color(
        &mut self,
        plugin_id: impl Into<String>,
        field: impl Into<String>,
        value: impl Into<String>,
    ) -> SettingsOutcome {
        let plugin_id = plugin_id.into();
        let field = field.into();
        let value = value.into();
        self.custom_color_drafts.insert(
            ColorDraftKey::Plugin {
                plugin_id: plugin_id.clone(),
                field: field.clone(),
            },
            value.clone(),
        );
        if let Some(norm) = CustomColors::normalize_hex_color(&value) {
            let mut colors = self
                .settings
                .plugin_themes
                .get(&plugin_id)
                .and_then(|o| o.custom_colors.clone())
                .unwrap_or_else(|| self.content_colors(Some(&plugin_id)).clone());
            if colors.set_field(&field, norm) {
                self.settings.plugin_themes.insert(
                    plugin_id,
                    PluginThemeOverride {
                        theme: "custom".to_string(),
                        custom_colors: Some(colors),
                    },
                );
                self.refresh_cached_colors();
                self.persist_shell_settings();
                return SettingsOutcome::none().with_rebind(false);
            }
        }
        SettingsOutcome::none()
    }


    pub fn set_fallback_browser(&mut self, command: impl Into<String>) {
        let val = command.into();
        self.fallback_browser_draft = val.clone();
        let trimmed = val.trim();
        self.settings.fallback_browser_command = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        self.persist_shell_settings();
    }

    fn save_screenshots_dir_draft(
        &mut self,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let raw = self.screenshots_dir_draft.trim().to_string();
        if raw.is_empty() {
            self.status = Some(SettingsStatus::Error(
                "Screenshots Directory cannot be empty (use Reset to restore default).".to_string(),
            ));
            return SettingsOutcome::none();
        }
        self.relocate_screenshots_dir(Some(PathBuf::from(raw)), host)
    }

    pub(super) fn relocate_screenshots_dir(
        &mut self,
        new_path: Option<PathBuf>,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let default_dir = self.profile.default_screenshots_dir();
        self.settings.screenshots_directory_override =
            new_path.filter(|p| !p.as_os_str().is_empty() && p != &default_dir);
        let eff = self.effective_screenshots_directory();
        self.screenshots_dir_draft = eff.to_string_lossy().into_owned();
        host.sync_shell_settings(&self.settings);
        self.persist_shell_settings();
        self.status = Some(SettingsStatus::Success(format!(
            "Saved Screenshots Directory: {}",
            eff.display()
        )));
        SettingsOutcome::none().with_rebind(false)
    }

    fn browse_screenshots_dir(&mut self, host: &mut impl SettingsPluginHost) -> SettingsOutcome {
        let raw = self.screenshots_dir_draft.trim();
        let start = if raw.is_empty() {
            self.effective_screenshots_directory()
        } else {
            PathBuf::from(raw)
        };
        match self.io.pick_screenshots_dir(start) {
            PickerAction::Immediate(Some(path)) => self.relocate_screenshots_dir(Some(path), host),
            PickerAction::Immediate(None) => SettingsOutcome::none(),
            PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
        }
    }

    pub(super) fn handle_display_media_message(
        &mut self,
        msg: ShellSettingsMessage,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        match msg {
            ShellSettingsMessage::IncreaseUiScale => {
                self.step_ui_scale(scry_core::UI_SCALE_STEP);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::DecreaseUiScale => {
                self.step_ui_scale(-scry_core::UI_SCALE_STEP);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetUiScale => {
                self.reset_ui_scale();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::IncreaseUiFontSize => {
                self.settings.step_ui_font_size(1);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::DecreaseUiFontSize => {
                self.settings.step_ui_font_size(-1);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetUiFontSize => {
                self.settings.reset_ui_font_size();
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::IncreaseTabFontSize => {
                self.settings.step_tab_font_size(1);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::DecreaseTabFontSize => {
                self.settings.step_tab_font_size(-1);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetTabFontSize => {
                self.settings.reset_tab_font_size();
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::IncreasePostFontSize => {
                self.settings.step_post_font_size(1);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::DecreasePostFontSize => {
                self.settings.step_post_font_size(-1);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetPostFontSize => {
                self.settings.reset_post_font_size();
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetDisplayAndTypography => {
                self.settings.reset_display_and_typography();
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetGlobalTheme(theme_id) => self.set_global_theme(theme_id),
            ShellSettingsMessage::LoadPresetIntoGlobalCustom(preset_id) => {
                self.load_preset_into_global_custom(&preset_id)
            }
            ShellSettingsMessage::SetCustomColorField { field, value } => {
                self.set_custom_color(field, value)
            }
            ShellSettingsMessage::ToggleKeepSidebarGlobal(val) => {
                self.set_keep_sidebar_global(val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetSidebarTabStyle(style) => {
                self.set_sidebar_tab_style(style);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetTimestampDisplayMode(mode) => {
                if self.settings.timestamp_display_mode != mode {
                    self.settings.timestamp_display_mode = mode;
                    self.persist_shell_settings();
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetImageScalingMode(mode) => {
                self.set_image_scaling_mode(mode);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetLinkEmbedMode(mode) => {
                self.set_link_embed_mode(mode);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetMediaResidencyPolicy(policy) => {
                self.settings.media_residency_policy = policy;
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetMediaPinScope(scope) => {
                self.settings.media_pin_scope = scope;
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::StepMediaWarmBudgetMib(delta) => {
                let next = self.settings.step_media_warm_budget_mib(delta);
                self.media_warm_budget_draft = next.to_string();
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetMediaWarmBudgetInput(raw) => {
                if let Ok(parsed) = raw.trim().parse::<u32>()
                    && (scry_core::MIN_MEDIA_WARM_BUDGET_MIB..=scry_core::MAX_MEDIA_WARM_BUDGET_MIB)
                        .contains(&parsed)
                {
                    self.settings.media_warm_budget_mib = parsed;
                    self.persist_shell_settings();
                }
                self.media_warm_budget_draft = raw;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CommitMediaWarmBudgetInput => {
                if let Ok(parsed) = self.media_warm_budget_draft.trim().parse::<i64>() {
                    let raw_u32 = parsed.clamp(0, i64::from(u32::MAX)) as u32;
                    let clamped = scry_core::normalize_media_warm_budget_mib(raw_u32);
                    self.settings.media_warm_budget_mib = clamped;
                    self.media_warm_budget_draft = clamped.to_string();
                    self.persist_shell_settings();
                } else {
                    self.media_warm_budget_draft = scry_core::normalize_media_warm_budget_mib(
                        self.settings.media_warm_budget_mib,
                    )
                    .to_string();
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetMediaResidency => {
                self.settings.reset_media_residency();
                self.media_warm_budget_draft = scry_core::normalize_media_warm_budget_mib(
                    self.settings.media_warm_budget_mib,
                )
                .to_string();
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::PurgeMediaCaches => {
                let mut out = SettingsOutcome::none();
                out.purge_media_caches = true;
                out
            }
            ShellSettingsMessage::SetUnifiedFeedCardWidthMode(mode) => {
                self.set_unified_feed_card_width_mode(mode);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::StepUnifiedFeedMaxCardWidth(delta) => {
                let cur = self.settings.unified_feed_max_card_width.clamp(320, 2400) as i32;
                let next = (cur + delta).clamp(320, 2400) as u32;
                self.settings.unified_feed_max_card_width = next;
                self.unified_feed_max_card_width_draft = next.to_string();
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetUnifiedFeedMaxCardWidthInput(raw) => {
                if let Ok(parsed) = raw.trim().parse::<u32>()
                    && (320..=2400).contains(&parsed)
                {
                    self.settings.unified_feed_max_card_width = parsed;
                    self.persist_shell_settings();
                }
                self.unified_feed_max_card_width_draft = raw;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CommitUnifiedFeedMaxCardWidthInput => {
                if let Ok(parsed) = self.unified_feed_max_card_width_draft.trim().parse::<i64>() {
                    let clamped = parsed.clamp(320, 2400) as u32;
                    self.settings.unified_feed_max_card_width = clamped;
                    self.unified_feed_max_card_width_draft = clamped.to_string();
                    self.persist_shell_settings();
                } else {
                    self.unified_feed_max_card_width_draft = self
                        .settings
                        .unified_feed_max_card_width
                        .clamp(320, 2400)
                        .to_string();
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetUnifiedFeedCardWidth => {
                self.settings.unified_feed_card_width_mode = None;
                self.settings.unified_feed_max_card_width = 860;
                self.unified_feed_max_card_width_draft = "860".to_string();
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleUnifiedFeedMediaOnly => {
                self.toggle_feed_media_only();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(action) => {
                self.uf_filter_draft_action = action;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern(pattern) => {
                self.uf_filter_draft_pattern = pattern;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::AddUnifiedFeedFilterRule => {
                let trimmed = self.uf_filter_draft_pattern.trim();
                if trimmed.is_empty() {
                    self.status = Some(SettingsStatus::Error(
                        "Unified Feed filter pattern cannot be empty.".to_string(),
                    ));
                    return SettingsOutcome::none();
                }
                if let Some((pat, flags)) =
                    crate::text_matcher::CompiledTextMatcher::parse_slash_regex(trimmed)
                    && let Err(err) =
                        crate::text_matcher::CompiledTextMatcher::try_compile_slash_regex(
                            pat, flags, true,
                        )
                {
                    self.status = Some(SettingsStatus::Error(err));
                    return SettingsOutcome::none();
                }
                let rule = scry_core::FeedFilterRule::new(
                    trimmed.to_string(),
                    self.uf_filter_draft_action,
                );
                self.uf_filter_draft_pattern.clear();
                self.settings.unified_feed_filter_rules.push(rule);
                self.recompile_unified_feed_filter_rules();
                self.sync_unified_feed_filter_rules_text();
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(
                    "Added Unified Feed filter rule.".to_string(),
                ));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleUnifiedFeedFilterRule(index) => {
                if let Some(rule) = self.settings.unified_feed_filter_rules.get_mut(index) {
                    rule.enabled = !rule.enabled;
                    self.recompile_unified_feed_filter_rules();
                    self.sync_unified_feed_filter_rules_text();
                    self.persist_shell_settings();
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::RemoveUnifiedFeedFilterRule(index) => {
                if index < self.settings.unified_feed_filter_rules.len() {
                    self.settings.unified_feed_filter_rules.remove(index);
                    self.recompile_unified_feed_filter_rules();
                    self.sync_unified_feed_filter_rules_text();
                    self.persist_shell_settings();
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearUnifiedFeedFilterRules => {
                self.settings.unified_feed_filter_rules.clear();
                self.recompile_unified_feed_filter_rules();
                self.sync_unified_feed_filter_rules_text();
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(
                    "Cleared Unified Feed filter rules.".to_string(),
                ));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetUnifiedFeedFilterRulesText(raw) => {
                self.uf_filter_rules_text_draft = raw.clone();
                match scry_core::parse_feed_filter_rules_text(&raw) {
                    Ok(rules) => {
                        for rule in &rules {
                            if let Some((pat, flags)) =
                                crate::text_matcher::CompiledTextMatcher::parse_slash_regex(
                                    &rule.pattern,
                                )
                                && let Err(err) =
                                    crate::text_matcher::CompiledTextMatcher::try_compile_slash_regex(
                                        pat, flags, true,
                                    )
                            {
                                self.uf_filter_rules_text_error = Some(err.clone());
                                self.status = Some(SettingsStatus::Error(err));
                                return SettingsOutcome::none();
                            }
                        }
                        self.uf_filter_rules_text_error = None;
                        self.settings.unified_feed_filter_rules = rules;
                        self.recompile_unified_feed_filter_rules();
                        self.persist_shell_settings();
                        SettingsOutcome::none()
                    }
                    Err(err) => {
                        self.uf_filter_rules_text_error = Some(err.clone());
                        self.status = Some(SettingsStatus::Error(err));
                        SettingsOutcome::none()
                    }
                }
            }
            ShellSettingsMessage::ToggleSmoothWheelScrolling(enabled) => {
                self.settings.smooth_wheel_scrolling = enabled;
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleSmoothKeyboardScrolling(enabled) => {
                self.set_smooth_keyboard_scrolling(enabled);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleQuoteHoverPreview(enabled) => {
                self.settings.quote_hover_preview = enabled;
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetFocusScrollAlignment(alignment) => {
                self.set_focus_scroll_alignment(alignment);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetHintLabelAlphabet(raw) => {
                self.settings.hint_label_alphabet =
                    scry_core::clean_hint_label_alphabet_draft(&raw);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetHintLabelAlphabet => {
                self.settings.hint_label_alphabet =
                    scry_core::DEFAULT_HINT_LABEL_ALPHABET.to_string();
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetSmoothScrolling => {
                self.settings.smooth_wheel_scrolling = false;
                self.settings.smooth_keyboard_scrolling = false;
                self.settings.focus_scroll_alignment = scry_core::FocusScrollAlignment::default();
                self.settings.quote_hover_preview = true;
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetPluginThemeOverride { plugin_id, theme } => {
                self.set_plugin_theme_override(plugin_id, theme)
            }
            ShellSettingsMessage::LoadPresetIntoPluginCustom {
                plugin_id,
                preset_id,
            } => self.load_preset_into_plugin_custom(plugin_id, &preset_id),
            ShellSettingsMessage::SetPluginCustomColorField {
                plugin_id,
                field,
                value,
            } => self.set_plugin_custom_color(plugin_id, field, value),
            ShellSettingsMessage::SetFallbackBrowser(val) => {
                self.set_fallback_browser(val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetShortProtocolsText(text) => {
                self.short_protocols_draft = text.clone();
                match scry_core::parse_short_protocols_text(&text) {
                    Ok(parsed) => {
                        self.short_protocols_error = None;
                        self.settings.short_protocols = parsed;
                        self.persist_shell_settings();
                        host.sync_shell_settings(&self.settings);
                    }
                    Err(err) => {
                        self.short_protocols_error = Some(err);
                    }
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetShortProtocols => {
                self.settings.short_protocols = scry_core::default_short_protocols();
                self.short_protocols_draft =
                    scry_core::format_short_protocols_text(&self.settings.short_protocols);
                self.short_protocols_error = None;
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CardLayout(action) => {
                if crate::card_layout_settings_ui::apply_global_card_layout_action(
                    &mut self.settings.card_layout,
                    &mut self.card_layout_max_width_draft,
                    action,
                ) {
                    self.persist_shell_settings();
                    host.sync_shell_settings(&self.settings);
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ArchiveSettings(action) => {
                if crate::archive_settings_ui::apply_global_archive_settings_action(
                    &mut self.settings.archive,
                    &mut self.archive_drafts,
                    action,
                ) {
                    self.persist_shell_settings();
                    host.sync_shell_settings(&self.settings);
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetGlobalRollingCacheDirInput(val) => {
                self.rolling_cache_dir_draft = val;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveGlobalRollingCacheDir => {
                let trimmed = self.rolling_cache_dir_draft.trim();
                let default_root = self.profile.default_rolling_cache_root();
                if trimmed.is_empty() || std::path::Path::new(trimmed) == default_root.as_path() {
                    self.settings.rolling_cache_dir_override = None;
                } else {
                    self.settings.rolling_cache_dir_override = Some(PathBuf::from(trimmed));
                }
                let eff = self.profile.effective_rolling_cache_root(&self.settings);
                self.rolling_cache_dir_draft = eff.to_string_lossy().into_owned();
                self.cached_rolling_cache_stats =
                    crate::rolling_cache::inspect_app_rolling_cache(&eff);
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetGlobalRollingCacheDir => {
                self.settings.rolling_cache_dir_override = None;
                let eff = self.profile.effective_rolling_cache_root(&self.settings);
                self.rolling_cache_dir_draft = eff.to_string_lossy().into_owned();
                self.cached_rolling_cache_stats =
                    crate::rolling_cache::inspect_app_rolling_cache(&eff);
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetGlobalSavedMediaDirInput(val) => {
                self.saved_media_dir_draft = val;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveGlobalSavedMediaDir => {
                let trimmed = self.saved_media_dir_draft.trim();
                let default_dir = self.profile.default_saved_media_dir();
                if trimmed.is_empty() || std::path::Path::new(trimmed) == default_dir.as_path() {
                    self.settings.saved_media_dir_override = None;
                } else {
                    self.settings.saved_media_dir_override = Some(PathBuf::from(trimmed));
                }
                let eff = self.profile.effective_saved_media_dir(&self.settings);
                self.saved_media_dir_draft = eff.to_string_lossy().into_owned();
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetGlobalSavedMediaDir => {
                self.settings.saved_media_dir_override = None;
                let eff = self.profile.effective_saved_media_dir(&self.settings);
                self.saved_media_dir_draft = eff.to_string_lossy().into_owned();
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearAppRollingCache => {
                let root = self.profile.effective_rolling_cache_root(&self.settings);
                match crate::rolling_cache::clear_app_rolling_cache(&root) {
                    Ok(freed) => {
                        self.cached_rolling_cache_stats =
                            crate::rolling_cache::inspect_app_rolling_cache(&root);
                        self.status = Some(SettingsStatus::Success(format!(
                            "Cleared rolling cache ({} reclaimed)",
                            crate::rolling_cache::format_bytes_human(freed)
                        )));
                    }
                    Err(err) => {
                        self.status = Some(SettingsStatus::Error(err));
                    }
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetGlobalArchiveSettings => {
                self.settings.archive = scry_core::ArchiveSettings::default();
                self.settings.rolling_cache_dir_override = None;
                self.settings.saved_media_dir_override = None;
                self.archive_drafts.sync_from(self.settings.archive);
                let eff = self.profile.effective_rolling_cache_root(&self.settings);
                self.rolling_cache_dir_draft = eff.to_string_lossy().into_owned();
                self.saved_media_dir_draft = self
                    .profile
                    .effective_saved_media_dir(&self.settings)
                    .to_string_lossy()
                    .into_owned();
                self.cached_rolling_cache_stats =
                    crate::rolling_cache::inspect_app_rolling_cache(&eff);
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetExternalPlayerCommand(cmd) => {
                let sanitized: String = cmd.chars().filter(|&c| c != '\r' && c != '\n').collect();
                self.external_player_draft = sanitized.clone();
                self.settings.external_player_command = sanitized.trim().to_string();
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetExternalPlayerCommand => {
                self.settings.external_player_command =
                    scry_core::DEFAULT_EXTERNAL_PLAYER_COMMAND.to_string();
                self.external_player_draft = self.settings.external_player_command.clone();
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetYtDlpCommand(cmd) => {
                let sanitized: String = cmd.chars().filter(|&c| c != '\r' && c != '\n').collect();
                self.yt_dlp_draft = sanitized.clone();
                let trimmed = sanitized.trim();
                self.settings.yt_dlp_command = if trimmed.is_empty() {
                    scry_core::DEFAULT_YT_DLP_COMMAND.to_string()
                } else {
                    trimmed.to_string()
                };
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetYtDlpCommand => {
                self.settings.yt_dlp_command = scry_core::DEFAULT_YT_DLP_COMMAND.to_string();
                self.yt_dlp_draft.clear();
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetExternalPlaybackCommands => {
                self.settings.reset_external_playback_commands();
                self.external_player_draft = self.settings.external_player_command.clone();
                self.yt_dlp_draft =
                    if self.settings.yt_dlp_command == scry_core::DEFAULT_YT_DLP_COMMAND {
                        String::new()
                    } else {
                        self.settings.yt_dlp_command.clone()
                    };
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleScreenshotSaveToDisk(enabled) => {
                self.settings.screenshot_save_to_disk = enabled;
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleScreenshotCopyToClipboard(enabled) => {
                self.settings.screenshot_copy_to_clipboard = enabled;
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetScreenshotStorageMode(mode) => {
                self.settings.screenshot_storage_mode = mode;
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ScreenshotsDirChanged(val) => {
                self.screenshots_dir_draft = val;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveScreenshotsDir => self.save_screenshots_dir_draft(host),
            ShellSettingsMessage::BrowseScreenshotsDir => self.browse_screenshots_dir(host),
            ShellSettingsMessage::OpenScreenshotsFolder => {
                let dir = self.effective_screenshots_directory();
                self.open_folder(dir);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetScreenshotsDir => self.relocate_screenshots_dir(None, host),
            ShellSettingsMessage::ToggleScreenshotCustomRenderWidth(custom) => {
                self.settings.screenshot_render_width = if custom {
                    let w = scry_core::normalize_screenshot_render_width(
                        self.settings.screenshot_render_width,
                    )
                    .unwrap_or(scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET);
                    self.screenshot_render_width_draft = w.to_string();
                    Some(w)
                } else {
                    None
                };
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::StepScreenshotRenderWidth(delta) => {
                let cur = scry_core::normalize_screenshot_render_width(
                    self.settings.screenshot_render_width,
                )
                .unwrap_or(scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET);
                let next_raw =
                    (cur as i32 + delta).max(scry_core::MIN_SCREENSHOT_RENDER_WIDTH as i32) as u32;
                let norm = scry_core::normalize_screenshot_render_width(Some(next_raw));
                if let Some(w) = norm {
                    self.screenshot_render_width_draft = w.to_string();
                }
                self.settings.screenshot_render_width = norm;
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetScreenshotRenderWidthInput(raw) => {
                if let Ok(parsed) = raw.trim().parse::<u32>()
                    && (scry_core::MIN_SCREENSHOT_RENDER_WIDTH
                        ..=scry_core::MAX_SCREENSHOT_RENDER_WIDTH)
                        .contains(&parsed)
                {
                    self.settings.screenshot_render_width = Some(parsed);
                    host.sync_shell_settings(&self.settings);
                    self.persist_shell_settings();
                }
                self.screenshot_render_width_draft = raw;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CommitScreenshotRenderWidthInput => {
                if let Ok(parsed) = self.screenshot_render_width_draft.trim().parse::<i64>() {
                    let raw_u32 = parsed.clamp(0, i64::from(u32::MAX)) as u32;
                    if let Some(clamped) =
                        scry_core::normalize_screenshot_render_width(Some(raw_u32))
                    {
                        self.settings.screenshot_render_width = Some(clamped);
                        self.screenshot_render_width_draft = clamped.to_string();
                        host.sync_shell_settings(&self.settings);
                        self.persist_shell_settings();
                    }
                } else if let Some(cur) = scry_core::normalize_screenshot_render_width(
                    self.settings.screenshot_render_width,
                ) {
                    self.screenshot_render_width_draft = cur.to_string();
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetScreenshotRenderWidth => {
                self.settings.screenshot_render_width = None;
                self.screenshot_render_width_draft =
                    scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET.to_string();
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ScreenshotFilenameTemplateChanged { field, value } => {
                match field.as_str() {
                    "thread_template" => self.screenshot_filename_drafts.thread_template = value,
                    "container_template" => {
                        self.screenshot_filename_drafts.container_template = value
                    }
                    "target_single_post" => {
                        self.screenshot_filename_drafts.target_single_post = value
                    }
                    "target_selected_posts" => {
                        self.screenshot_filename_drafts.target_selected_posts = value
                    }
                    "target_full_stream" => {
                        self.screenshot_filename_drafts.target_full_stream = value
                    }
                    _ => {}
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveScreenshotFilenameConfig => {
                self.settings.screenshot_filename_config =
                    self.screenshot_filename_drafts.clone().normalized();
                self.screenshot_filename_drafts = self.settings.screenshot_filename_config.clone();
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(
                    "Saved screenshot filename templates.".to_string(),
                ));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetScreenshotFilenameConfig => {
                self.settings.screenshot_filename_config =
                    scry_core::ScreenshotFilenameConfig::default();
                self.screenshot_filename_drafts = self.settings.screenshot_filename_config.clone();
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(
                    "Reset screenshot filename templates to default.".to_string(),
                ));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetScreenshotSettings => {
                self.settings.screenshot_save_to_disk = true;
                self.settings.screenshot_copy_to_clipboard = true;
                self.settings.screenshots_directory_override = None;
                self.settings.screenshot_storage_mode = scry_core::ScreenshotStorageMode::default();
                self.settings.screenshot_render_width = None;
                self.settings.screenshot_filename_config =
                    scry_core::ScreenshotFilenameConfig::default();
                self.screenshots_dir_draft = self
                    .effective_screenshots_directory()
                    .to_string_lossy()
                    .into_owned();
                self.screenshot_render_width_draft =
                    scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET.to_string();
                self.screenshot_filename_drafts = self.settings.screenshot_filename_config.clone();
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(
                    "Reset screenshot settings to factory defaults.".to_string(),
                ));
                SettingsOutcome::none().with_rebind(false)
            }
            _ => SettingsOutcome::none(),
        }
    }

    pub(super) fn build_screenshots_spec(&self) -> SettingsSectionSpec<ShellSettingsMessage> {
        let default_shots_str = self
            .profile
            .default_screenshots_dir()
            .to_string_lossy()
            .into_owned();
        let active_shots_str = self
            .effective_screenshots_directory()
            .to_string_lossy()
            .into_owned();
        let is_shots_custom = self.settings.screenshots_directory_override.is_some();
        let show_shots_reset =
            is_shots_custom || self.screenshots_dir_draft.trim() != default_shots_str;

        let mut shots_path_row = SettingsPathRowData::new(
            "Screenshots Directory",
            &default_shots_str,
            &self.screenshots_dir_draft,
            &active_shots_str,
            ShellSettingsMessage::ScreenshotsDirChanged,
        )
        .with_description(
            "Defaults to your OS Pictures folder, or <data_dir>/screenshots/ when a custom Data Directory or --profile-dir (portable mode) is active.",
        )
        .with_save(ShellSettingsMessage::SaveScreenshotsDir)
        .with_on_browse(ShellSettingsMessage::BrowseScreenshotsDir)
        .with_open_folder(ShellSettingsMessage::OpenScreenshotsFolder)
        .with_reset(show_shots_reset.then_some(ShellSettingsMessage::ResetScreenshotsDir));
        shots_path_row.show_active_caption = is_shots_custom;

        let storage_mode = self.settings.screenshot_storage_mode;
        let storage_opts = vec![
            SettingsChoiceOption::new(
                "scry_settings_screenshot_storage_hard_path",
                "Global Screenshots Folder",
                storage_mode == scry_core::ScreenshotStorageMode::HardPath,
                ShellSettingsMessage::SetScreenshotStorageMode(
                    scry_core::ScreenshotStorageMode::HardPath,
                ),
            ),
            SettingsChoiceOption::new(
                "scry_settings_screenshot_storage_relative_archive",
                "Relative to Archive",
                storage_mode == scry_core::ScreenshotStorageMode::RelativeToArchive,
                ShellSettingsMessage::SetScreenshotStorageMode(
                    scry_core::ScreenshotStorageMode::RelativeToArchive,
                ),
            ),
        ];

        let outputs_card = SettingsCardSpec::new(
            "Outputs & Destination",
            vec![
                SettingsControlSpec::toggle_with_id(
                    "scry_settings_screenshot_save_to_disk",
                    "Save screenshots to disk",
                    Some(
                        "Automatically write captured PNGs to disk on public tabs. Private tabs never auto-write to disk unless saved explicitly via Save Screenshot As…."
                            .to_string(),
                    ),
                    self.settings.screenshot_save_to_disk,
                    ShellSettingsMessage::ToggleScreenshotSaveToDisk,
                ),
                SettingsControlSpec::toggle_with_id(
                    "scry_settings_screenshot_copy_to_clipboard",
                    "Copy screenshots to clipboard",
                    Some(
                        "Copy captured RGBA images directly to the system clipboard."
                            .to_string(),
                    ),
                    self.settings.screenshot_copy_to_clipboard,
                    ShellSettingsMessage::ToggleScreenshotCopyToClipboard,
                ),
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Storage Mode".to_string()),
                    description: Some(
                        "Relative to Archive saves inside a thread or conversation's local archive screenshots/ folder when archived/pinned, and falls back cleanly to Screenshots Directory for unarchived streams and Unified Feeds."
                            .to_string(),
                    ),
                    options: storage_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::PathRow(shots_path_row),
            ],
        )
        .with_id("scry_settings_screenshots_outputs_card")
        .with_subtitle(
            "Configure where card and stream screenshots are saved and copied across all plugins and Unified Feeds.",
        );

        let custom_width = self.settings.screenshot_render_width;
        let width_opts = vec![
            SettingsChoiceOption::new(
                "scry_settings_screenshot_width_viewport",
                "Active Viewport Width",
                custom_width.is_none(),
                ShellSettingsMessage::ToggleScreenshotCustomRenderWidth(false),
            ),
            SettingsChoiceOption::new(
                "scry_settings_screenshot_width_fixed",
                "Fixed Width Override",
                custom_width.is_some(),
                ShellSettingsMessage::ToggleScreenshotCustomRenderWidth(true),
            ),
        ];
        let mut geom_controls = vec![SettingsControlSpec::SegmentedChoices {
            label: Some("Offscreen Render Width".to_string()),
            description: Some(
                "Use the active tab's content width or lock offscreen captures to a consistent pixel width."
                    .to_string(),
            ),
            options: width_opts,
            trailing_badges: Vec::new(),
            reset: None,
        }];
        if let Some(clamped) = scry_core::normalize_screenshot_render_width(custom_width) {
            geom_controls.push(SettingsControlSpec::Stepper {
                label: "Fixed Render Width".to_string(),
                description: Some(
                    "Logical pixel width for offscreen card layout (240px – 4096px)."
                        .to_string(),
                ),
                value_display: format!("{clamped}px"),
                inline_input: Some(SettingsInlineInput {
                    value: self.screenshot_render_width_draft.clone(),
                    placeholder: scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET.to_string(),
                    width_px: 56.0,
                    on_input: Arc::new(ShellSettingsMessage::SetScreenshotRenderWidthInput),
                    on_submit: Some(ShellSettingsMessage::CommitScreenshotRenderWidthInput),
                }),
                decrement_label: "−80px".to_string(),
                on_decrement: (clamped > scry_core::MIN_SCREENSHOT_RENDER_WIDTH).then_some(
                    ShellSettingsMessage::StepScreenshotRenderWidth(
                        -scry_core::SCREENSHOT_RENDER_WIDTH_STEP,
                    ),
                ),
                increment_label: "+80px".to_string(),
                on_increment: (clamped < scry_core::MAX_SCREENSHOT_RENDER_WIDTH).then_some(
                    ShellSettingsMessage::StepScreenshotRenderWidth(
                        scry_core::SCREENSHOT_RENDER_WIDTH_STEP,
                    ),
                ),
                extra_chips: Vec::new(),
                reset: Some(SettingsButtonSpec::chip(
                    "Use Viewport",
                    ShellSettingsMessage::ResetScreenshotRenderWidth,
                )),
            });
        }
        let geom_card = SettingsCardSpec::new("Render Geometry", geom_controls).with_subtitle(
            "Cards are rendered headlessly without focus rings, hover highlights, or selection checkboxes.",
        );

        let fn_draft = &self.screenshot_filename_drafts;
        let fn_saved = &self.settings.screenshot_filename_config;
        let fn_default = scry_core::ScreenshotFilenameConfig::default();
        let fn_dirty = fn_draft.clone().normalized() != *fn_saved;
        let fn_modified = *fn_saved != fn_default || fn_dirty;
        let sample_preview = fn_draft.clone().normalized().format_filename_utc(
            &scry_core::ScreenshotFilenameContext {
                plugin: "chan".to_string(),
                site: "4chan".to_string(),
                collection: "g".to_string(),
                stream: "110203754".to_string(),
                author: "Anonymous".to_string(),
                title: "rust-daily".to_string(),
                mode: "thread".to_string(),
                scope: scry_core::ScreenshotCaptureScope::SelectedOrFocused,
                item_ids: vec![110203754, 110203800],
                is_container: false,
            },
            1_750_000_000,
        );

        let make_tpl_row = |field_key: &'static str,
                            label: &'static str,
                            desc: &'static str,
                            val: &str,
                            placeholder: &'static str| {
            SettingsControlSpec::TextInput {
                label: label.to_string(),
                description: Some(desc.to_string()),
                value: val.to_string(),
                placeholder: placeholder.to_string(),
                is_password: false,
                input_width: Some(320.0),
                on_input: Arc::new(move |value| {
                    ShellSettingsMessage::ScreenshotFilenameTemplateChanged {
                        field: field_key.to_string(),
                        value,
                    }
                }),
                on_submit: Some(ShellSettingsMessage::SaveScreenshotFilenameConfig),
                trailing_button: None,
                reset: None,
            }
        };

        let templates_card = SettingsCardSpec::new(
            "Filename Templates",
            vec![
                SettingsControlSpec::InfoCallout {
                    id: Some("scry_settings_screenshot_tokens_help".to_string()),
                    text: format!(
                        "Tokens: {{plugin}}, {{site}}, {{collection}}/{{board}}, {{stream}}/{{thread}}, {{author}}, {{title}}, {{mode}}, {{target}}, {{post}}, {{first}}, {{last}}, {{count}}, and strftime {{%Y%m%d-%H%M%S}}. Preview: {sample_preview}"
                    ),
                    tone: SettingsTone::Info,
                    trailing_button: None,
                },
                make_tpl_row(
                    "thread_template",
                    "Stream / Thread Filename",
                    "Used for single-tab threads, conversations, and timelines.",
                    &fn_draft.thread_template,
                    scry_core::DEFAULT_SCREENSHOT_THREAD_TEMPLATE,
                ),
                make_tpl_row(
                    "container_template",
                    "Container / Unified Feed Filename",
                    "Used for merged containers and cross-plugin Unified Feeds.",
                    &fn_draft.container_template,
                    scry_core::DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE,
                ),
                make_tpl_row(
                    "target_single_post",
                    "Single Card {target} Segment",
                    "Substituted into {target} when capturing one card.",
                    &fn_draft.target_single_post,
                    scry_core::DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
                ),
                make_tpl_row(
                    "target_selected_posts",
                    "Selected Cards {target} Segment",
                    "Substituted into {target} when capturing multiple selected cards.",
                    &fn_draft.target_selected_posts,
                    scry_core::DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS,
                ),
                make_tpl_row(
                    "target_full_stream",
                    "Full Stream {target} Segment",
                    "Substituted into {target} on Screenshot Stream.",
                    &fn_draft.target_full_stream,
                    scry_core::DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
                ),
                SettingsControlSpec::ButtonRow {
                    label: None,
                    description: None,
                    buttons: {
                        let mut btns = vec![SettingsButtonSpec::secondary(
                            "Save Filename Templates",
                            ShellSettingsMessage::SaveScreenshotFilenameConfig,
                        )];
                        if fn_modified {
                            btns.push(SettingsButtonSpec::secondary(
                                "Reset Filename Templates",
                                ShellSettingsMessage::ResetScreenshotFilenameConfig,
                            ));
                        }
                        btns.push(SettingsButtonSpec::secondary(
                            "Reset All Screenshot Settings",
                            ShellSettingsMessage::ResetScreenshotSettings,
                        ));
                        btns
                    },
                },
            ],
        )
        .with_subtitle("Customize automatic PNG filenames across all plugins.");

        SettingsSectionSpec::new(vec![outputs_card, geom_card, templates_card])
    }

    pub(super) fn build_appearance_spec(
        &self,
        plugins: &[PluginSettingsSummary],
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        let mut cards = Vec::new();
        let is_custom = self.settings.theme.eq_ignore_ascii_case("custom");

        // 1. Global Shell Theme
        let mut preset_opts = Vec::with_capacity(ThemePreset::ALL.len() + 1);
        for &preset in ThemePreset::ALL {
            preset_opts.push(SettingsChoiceOption::new(
                preset.id(),
                preset.label(),
                self.settings.theme.eq_ignore_ascii_case(preset.id()),
                ShellSettingsMessage::SetGlobalTheme(preset.id().to_string()),
            ));
        }
        preset_opts.push(SettingsChoiceOption::new(
            "custom",
            "Custom",
            is_custom,
            ShellSettingsMessage::SetGlobalTheme("custom".to_string()),
        ));

        let mut global_theme_controls = vec![SettingsControlSpec::SegmentedChoices {
            label: None,
            description: None,
            options: preset_opts,
            trailing_badges: Vec::new(),
            reset: None,
        }];
        if is_custom {
            let seed_buttons: Vec<SettingsButtonSpec<ShellSettingsMessage>> = ThemePreset::ALL
                .iter()
                .map(|&preset| {
                    SettingsButtonSpec::secondary(
                        preset.label(),
                        ShellSettingsMessage::LoadPresetIntoGlobalCustom(preset.id().to_string()),
                    )
                })
                .collect();
            global_theme_controls.push(SettingsControlSpec::ButtonRow {
                label: Some("Load Preset into Custom".to_string()),
                description: Some(
                    "Seed all 19 semantic color tokens from a built-in theme preset.".to_string(),
                ),
                buttons: seed_buttons,
            });
        }
        cards.push(
            SettingsCardSpec::new("Global Shell Theme", global_theme_controls).with_subtitle(
                "Applies across Browser Shell chrome and plugins that follow the global theme.",
            ),
        );

        if is_custom {
            let custom = self
                .settings
                .custom_colors
                .clone()
                .unwrap_or_else(|| self.settings.global_colors());
            self.append_custom_color_group_cards(
                &mut cards,
                &custom,
                None,
                |field, value| ShellSettingsMessage::SetCustomColorField { field, value },
            );
        }

        // 2. Display & Typography
        let vm = DisplayTypographyViewModel::from_settings(&self.settings);
        let mut typo_card = SettingsCardSpec::new(
            DISPLAY_TYPOGRAPHY_CARD_TITLE,
            vec![
                SettingsControlSpec::Stepper {
                    label: UI_SCALE_ROW_LABEL.to_string(),
                    description: Some(UI_SCALE_ROW_DESC.to_string()),
                    value_display: vm.scale_pill_label,
                    inline_input: None,
                    decrement_label: "−".to_string(),
                    on_decrement: vm
                        .can_dec_scale
                        .then_some(ShellSettingsMessage::DecreaseUiScale),
                    increment_label: "+".to_string(),
                    on_increment: vm
                        .can_inc_scale
                        .then_some(ShellSettingsMessage::IncreaseUiScale),
                    extra_chips: Vec::new(),
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        vm.is_scale_modified,
                        ShellSettingsMessage::ResetUiScale,
                    )),
                },
                SettingsControlSpec::Stepper {
                    label: UI_FONT_ROW_LABEL.to_string(),
                    description: Some(UI_FONT_ROW_DESC.to_string()),
                    value_display: vm.ui_font_pill_label,
                    inline_input: None,
                    decrement_label: "−1pt".to_string(),
                    on_decrement: vm
                        .can_dec_ui_pt
                        .then_some(ShellSettingsMessage::DecreaseUiFontSize),
                    increment_label: "+1pt".to_string(),
                    on_increment: vm
                        .can_inc_ui_pt
                        .then_some(ShellSettingsMessage::IncreaseUiFontSize),
                    extra_chips: Vec::new(),
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        vm.is_ui_pt_modified,
                        ShellSettingsMessage::ResetUiFontSize,
                    )),
                },
                SettingsControlSpec::Stepper {
                    label: TAB_FONT_ROW_LABEL.to_string(),
                    description: Some(TAB_FONT_ROW_DESC.to_string()),
                    value_display: vm.tab_font_pill_label,
                    inline_input: None,
                    decrement_label: "−1pt".to_string(),
                    on_decrement: vm
                        .can_dec_tab_pt
                        .then_some(ShellSettingsMessage::DecreaseTabFontSize),
                    increment_label: "+1pt".to_string(),
                    on_increment: vm
                        .can_inc_tab_pt
                        .then_some(ShellSettingsMessage::IncreaseTabFontSize),
                    extra_chips: Vec::new(),
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        vm.is_tab_pt_modified,
                        ShellSettingsMessage::ResetTabFontSize,
                    )),
                },
                SettingsControlSpec::Stepper {
                    label: POST_FONT_ROW_LABEL.to_string(),
                    description: Some(POST_FONT_ROW_DESC.to_string()),
                    value_display: vm.post_font_pill_label,
                    inline_input: None,
                    decrement_label: "−1pt".to_string(),
                    on_decrement: vm
                        .can_dec_post_pt
                        .then_some(ShellSettingsMessage::DecreasePostFontSize),
                    increment_label: "+1pt".to_string(),
                    on_increment: vm
                        .can_inc_post_pt
                        .then_some(ShellSettingsMessage::IncreasePostFontSize),
                    extra_chips: Vec::new(),
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        vm.is_post_pt_modified,
                        ShellSettingsMessage::ResetPostFontSize,
                    )),
                },
            ],
        )
        .with_subtitle(DISPLAY_TYPOGRAPHY_CARD_SUBTITLE);
        if vm.any_modified {
            typo_card = typo_card.with_reset(
                "Reset All",
                ShellSettingsMessage::ResetDisplayAndTypography,
            );
        }
        cards.push(typo_card);

        // 3. Sidebar Tabs
        let tab_style_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> = SidebarTabStyle::ALL
            .iter()
            .map(|&style| {
                SettingsChoiceOption::new(
                    format!("scry_settings_sidebar_tab_style_{}", style.id()),
                    style.label(),
                    self.settings.sidebar_tab_style == style,
                    ShellSettingsMessage::SetSidebarTabStyle(style),
                )
            })
            .collect();
        let mut sidebar_tabs_card = SettingsCardSpec::new(
            "Sidebar Tabs",
            vec![SettingsControlSpec::SegmentedChoices {
                label: Some("Tab Row Background".to_string()),
                description: Some(
                    "Choose transparent minimal rows or filled card backgrounds in the sidebar tab tree."
                        .to_string(),
                ),
                options: tab_style_opts,
                trailing_badges: Vec::new(),
                reset: None,
            }],
        );
        if self.settings.sidebar_tab_style != SidebarTabStyle::default() {
            sidebar_tabs_card = sidebar_tabs_card.with_reset(
                "Reset",
                ShellSettingsMessage::SetSidebarTabStyle(SidebarTabStyle::default()),
            );
        }
        cards.push(sidebar_tabs_card);

        // 3b. Post Timestamps
        let ts_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> =
            scry_core::TimestampDisplayMode::ALL
                .iter()
                .map(|&mode| {
                    SettingsChoiceOption::new(
                        format!("scry_settings_timestamp_mode_{}", mode.id()),
                        mode.label(),
                        self.settings.timestamp_display_mode == mode,
                        ShellSettingsMessage::SetTimestampDisplayMode(mode),
                    )
                })
                .collect();
        let mut timestamps_card = SettingsCardSpec::new(
            "Post Timestamps",
            vec![SettingsControlSpec::SegmentedChoices {
                label: Some("Timestamp Format".to_string()),
                description: Some(
                    "Display post timestamps in your system local time zone, as relative time for recent posts (< 24h), or always relative."
                        .to_string(),
                ),
                options: ts_opts,
                trailing_badges: Vec::new(),
                reset: None,
            }],
        );
        if self.settings.timestamp_display_mode != scry_core::TimestampDisplayMode::default() {
            timestamps_card = timestamps_card.with_reset(
                "Reset",
                ShellSettingsMessage::SetTimestampDisplayMode(
                    scry_core::TimestampDisplayMode::default(),
                ),
            );
        }
        cards.push(timestamps_card);

        // 4. Smooth Scrolling
        let focus_align_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> =
            scry_core::FocusScrollAlignment::ALL
                .iter()
                .map(|&mode| {
                    SettingsChoiceOption::new(
                        format!("scry_settings_focus_scroll_alignment_{}", mode.id()),
                        mode.label(),
                        self.settings.focus_scroll_alignment == mode,
                        ShellSettingsMessage::SetFocusScrollAlignment(mode),
                    )
                })
                .collect();
        let mut smooth_card = SettingsCardSpec::new(
            "Scrolling",
            vec![
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Focus scroll alignment".to_string()),
                    description: Some(
                        "Nearest Edge keeps minimal scroll (entering edge for tall posts); Top When Scrolling aligns the post top whenever scrolling is needed; Always Top aligns every keyboard focus step to the viewport top."
                            .to_string(),
                    ),
                    options: focus_align_opts,
                    reset: None,
                    trailing_badges: Vec::new(),
                },
                SettingsControlSpec::toggle_with_id(
                    "scry_settings_smooth_wheel_scrolling",
                    "Mouse wheel & scrollbar",
                    Some(
                        "Smoothly interpolate discrete mouse-wheel notches and scrollbar rail clicks across frames."
                            .to_string(),
                    ),
                    self.settings.smooth_wheel_scrolling,
                    ShellSettingsMessage::ToggleSmoothWheelScrolling,
                ),
                SettingsControlSpec::toggle_with_id(
                    "scry_settings_smooth_keyboard_scrolling",
                    "Keyboard & navigation",
                    Some(
                        "Animate keyboard steps, half/full-page scrolls, quote jumps, and search navigation."
                            .to_string(),
                    ),
                    self.settings.smooth_keyboard_scrolling,
                    ShellSettingsMessage::ToggleSmoothKeyboardScrolling,
                ),
                SettingsControlSpec::toggle_with_id(
                    "scry_settings_quote_hover_preview",
                    "Quote hover previews",
                    Some(
                        "Show a floating preview card when hovering quote/parent links and reply backlink pills."
                            .to_string(),
                    ),
                    self.settings.quote_hover_preview,
                    ShellSettingsMessage::ToggleQuoteHoverPreview,
                ),
                SettingsControlSpec::TextInput {
                    label: "Hint Mode label alphabet".to_string(),
                    description: Some(
                        "Lowercase characters used to generate prefix-free Hint Mode jump labels (minimum 2 unique characters)."
                            .to_string(),
                    ),
                    placeholder: scry_core::DEFAULT_HINT_LABEL_ALPHABET.to_string(),
                    value: self.settings.hint_label_alphabet.clone(),
                    is_password: false,
                    input_width: Some(260.0),
                    on_input: std::sync::Arc::new(ShellSettingsMessage::SetHintLabelAlphabet),
                    on_submit: None,
                    trailing_button: None,
                    reset: (self.settings.hint_label_alphabet
                        != scry_core::DEFAULT_HINT_LABEL_ALPHABET)
                        .then_some(SettingsButtonSpec::secondary(
                            "Reset",
                            ShellSettingsMessage::ResetHintLabelAlphabet,
                        )),
                },
            ],
        )
        .with_subtitle(
            "Control keyboard focus alignment, Hint Mode jump labels, and whether scroll movements interpolate across frames.",
        );
        if self.settings.smooth_wheel_scrolling
            || self.settings.smooth_keyboard_scrolling
            || !self.settings.quote_hover_preview
            || self.settings.focus_scroll_alignment != scry_core::FocusScrollAlignment::default()
        {
            smooth_card =
                smooth_card.with_reset("Reset", ShellSettingsMessage::ResetSmoothScrolling);
        }
        cards.push(smooth_card);

        // 5. Sidebar Chrome & Per-Plugin Theme Overrides (multi-plugin shell)
        if !self.profile.is_standalone && !plugins.is_empty() {
            cards.push(SettingsCardSpec::new(
                "Sidebar Chrome Theme",
                vec![SettingsControlSpec::toggle(
                    "Keep sidebar on global theme",
                    Some(
                        "Keep sidebar chrome on the global theme when viewing plugin tabs with custom overrides."
                            .to_string(),
                    ),
                    self.settings.keep_sidebar_global_theme,
                    ShellSettingsMessage::ToggleKeepSidebarGlobal,
                )],
            ));

            for plug in plugins {
                let current_override = self.settings.plugin_themes.get(&plug.plugin_id);
                let current_theme = current_override.map(|o| o.theme.as_str());
                let plug_is_custom =
                    current_theme.is_some_and(|cur| cur.eq_ignore_ascii_case("custom"));

                let ov_opts = self.build_plugin_theme_override_options(&plug.plugin_id, current_theme);
                let mut plug_controls = vec![SettingsControlSpec::SegmentedChoices {
                    label: None,
                    description: None,
                    options: ov_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                }];

                if plug_is_custom {
                    let pid_seed = plug.plugin_id.clone();
                    let seed_buttons: Vec<SettingsButtonSpec<ShellSettingsMessage>> =
                        ThemePreset::ALL
                            .iter()
                            .map(|&preset| {
                                SettingsButtonSpec::secondary(
                                    preset.label(),
                                    ShellSettingsMessage::LoadPresetIntoPluginCustom {
                                        plugin_id: pid_seed.clone(),
                                        preset_id: preset.id().to_string(),
                                    },
                                )
                            })
                            .collect();
                    plug_controls.push(SettingsControlSpec::ButtonRow {
                        label: Some("Load Preset into Custom".to_string()),
                        description: None,
                        buttons: seed_buttons,
                    });
                }

                let mut plug_card = SettingsCardSpec::new(
                    format!("{} ({})", plug.plugin_name, plug.plugin_id),
                    plug_controls,
                )
                .with_subtitle("Per-plugin theme override.");
                if current_theme.is_some() {
                    plug_card = plug_card.with_reset(
                        "Reset",
                        ShellSettingsMessage::SetPluginThemeOverride {
                            plugin_id: plug.plugin_id.clone(),
                            theme: None,
                        },
                    );
                }
                cards.push(plug_card);

                if plug_is_custom {
                    let plug_colors = current_override
                        .and_then(|o| o.custom_colors.clone())
                        .unwrap_or_else(|| self.settings.global_colors());
                    let pid_edit = plug.plugin_id.clone();
                    self.append_custom_color_group_cards(
                        &mut cards,
                        &plug_colors,
                        Some(&plug.plugin_id),
                        move |field, value| ShellSettingsMessage::SetPluginCustomColorField {
                            plugin_id: pid_edit.clone(),
                            field,
                            value,
                        },
                    );
                }
            }
        }

        // 5b. Global Card & Catalog Layout (default inherited by all plugins unless overridden)
        cards.push(crate::card_layout_settings_ui::build_card_layout_settings_card(
            crate::card_layout_settings_ui::CardLayoutSettingsCardConfig {
                id_prefix: "scry_global".to_string(),
                title: "Card & Catalog Layout".to_string(),
                subtitle: "Default card width mode, post card max/fixed width, and Gallery & Catalog card layout inherited by all plugins unless overridden per-plugin.".to_string(),
                inherit_toggle: None,
                active_settings: self.settings.card_layout,
                max_width_draft: self.card_layout_max_width_draft.clone(),
                show_gallery_layout: true,
                on_action: Arc::new(ShellSettingsMessage::CardLayout),
            },
        ));

        // 6. Unified Feed Cards
        let uf_mode = self.settings.unified_feed_card_width_mode;
        let uf_max_w = self.settings.unified_feed_max_card_width.clamp(320, 2400);
        let uf_opts = vec![
            SettingsChoiceOption::new(
                "scry_settings_uf_width_auto",
                "Auto (Match Plugins)",
                uf_mode.is_none(),
                ShellSettingsMessage::SetUnifiedFeedCardWidthMode(None),
            ),
            SettingsChoiceOption::new(
                "scry_settings_uf_width_tight",
                "Tight",
                uf_mode == Some(scry_core::CardWidthMode::Tight),
                ShellSettingsMessage::SetUnifiedFeedCardWidthMode(Some(
                    scry_core::CardWidthMode::Tight,
                )),
            ),
            SettingsChoiceOption::new(
                "scry_settings_uf_width_fixed",
                "Fixed",
                uf_mode == Some(scry_core::CardWidthMode::Fixed),
                ShellSettingsMessage::SetUnifiedFeedCardWidthMode(Some(
                    scry_core::CardWidthMode::Fixed,
                )),
            ),
            SettingsChoiceOption::new(
                "scry_settings_uf_width_expand",
                "Expand",
                uf_mode == Some(scry_core::CardWidthMode::Expand),
                ShellSettingsMessage::SetUnifiedFeedCardWidthMode(Some(
                    scry_core::CardWidthMode::Expand,
                )),
            ),
        ];
        let mut uf_controls = vec![SettingsControlSpec::SegmentedChoices {
            label: Some("Card Width Mode".to_string()),
            description: Some(
                "Auto inherits participating plugins' Tight/Fixed/Expand preference; or override explicitly."
                    .to_string(),
            ),
            options: uf_opts,
            trailing_badges: Vec::new(),
            reset: None,
        }];
        if matches!(
            uf_mode,
            Some(scry_core::CardWidthMode::Tight | scry_core::CardWidthMode::Fixed)
        ) {
            uf_controls.push(SettingsControlSpec::Stepper {
                label: "Max Card Width".to_string(),
                description: Some(
                    "Maximum width cap in logical pixels (320px – 2400px, default 860px)."
                        .to_string(),
                ),
                value_display: format!("{uf_max_w}px"),
                inline_input: Some(SettingsInlineInput {
                    value: self.unified_feed_max_card_width_draft.clone(),
                    placeholder: "860".to_string(),
                    width_px: 56.0,
                    on_input: Arc::new(ShellSettingsMessage::SetUnifiedFeedMaxCardWidthInput),
                    on_submit: Some(ShellSettingsMessage::CommitUnifiedFeedMaxCardWidthInput),
                }),
                decrement_label: "−40px".to_string(),
                on_decrement: (uf_max_w > 320)
                    .then_some(ShellSettingsMessage::StepUnifiedFeedMaxCardWidth(-40)),
                increment_label: "+40px".to_string(),
                on_increment: (uf_max_w < 2400)
                    .then_some(ShellSettingsMessage::StepUnifiedFeedMaxCardWidth(40)),
                extra_chips: Vec::new(),
                reset: Some(SettingsButtonSpec::reset_chip_if(
                    uf_max_w != 860,
                    ShellSettingsMessage::StepUnifiedFeedMaxCardWidth(860 - uf_max_w as i32),
                )),
            });
        }
        let mut uf_card = SettingsCardSpec::new("Unified Feed Cards", uf_controls).with_subtitle(
            "Controls card width behavior across cross-plugin Container Unified Feeds.",
        );
        if uf_mode.is_some() || uf_max_w != 860 {
            uf_card =
                uf_card.with_reset("Reset", ShellSettingsMessage::ResetUnifiedFeedCardWidth);
        }
        cards.push(uf_card);

        // 7. Unified Feed Content Filters
        let uf_filter_action_opts = vec![
            SettingsChoiceOption::new(
                "scry_settings_uf_filter_hide",
                "Hide",
                self.uf_filter_draft_action == scry_core::FeedFilterAction::Hide,
                ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(
                    scry_core::FeedFilterAction::Hide,
                ),
            ),
            SettingsChoiceOption::new(
                "scry_settings_uf_filter_stub",
                "Collapse Stub",
                self.uf_filter_draft_action == scry_core::FeedFilterAction::CollapseStub,
                ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(
                    scry_core::FeedFilterAction::CollapseStub,
                ),
            ),
        ];
        let mut uf_filter_controls = vec![
            SettingsControlSpec::SegmentedChoices {
                label: Some("Match Action".to_string()),
                description: Some(
                    "Hide removes matching items; Collapse Stub keeps a compact expandable stub."
                        .to_string(),
                ),
                options: uf_filter_action_opts,
                trailing_badges: vec![SettingsBadgeSpec::muted(format!(
                    "{} active",
                    self.settings
                        .unified_feed_filter_rules
                        .iter()
                        .filter(|r| r.enabled)
                        .count()
                ))],
                reset: (!self.settings.unified_feed_filter_rules.is_empty()).then(|| {
                    SettingsButtonSpec::chip(
                        "Clear All",
                        ShellSettingsMessage::ClearUnifiedFeedFilterRules,
                    )
                }),
            },
            SettingsControlSpec::TextInput {
                label: "Pattern".to_string(),
                description: None,
                value: self.uf_filter_draft_pattern.clone(),
                placeholder: "keyword, #hashtag, @handle, or /regex/i".to_string(),
                is_password: false,
                input_width: None,
                on_input: Arc::new(ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern),
                on_submit: Some(ShellSettingsMessage::AddUnifiedFeedFilterRule),
                trailing_button: Some(SettingsButtonSpec::primary(
                    "Add Rule",
                    ShellSettingsMessage::AddUnifiedFeedFilterRule,
                )),
                reset: None,
            },
        ];
        for (idx, rule) in self.settings.unified_feed_filter_rules.iter().enumerate() {
            let act_lbl = match rule.action {
                scry_core::FeedFilterAction::Hide => "Hide",
                scry_core::FeedFilterAction::CollapseStub => "Collapse Stub",
            };
            uf_filter_controls.push(SettingsControlSpec::SegmentedChoices {
                label: Some(format!("{} · {}", rule.pattern, act_lbl)),
                description: None,
                options: vec![SettingsChoiceOption::new(
                    format!("scry_settings_uf_rule_{idx}"),
                    if rule.enabled { "Enabled" } else { "Paused" },
                    rule.enabled,
                    ShellSettingsMessage::ToggleUnifiedFeedFilterRule(idx),
                )],
                trailing_badges: Vec::new(),
                reset: Some(
                    SettingsButtonSpec::chip(
                        "Remove",
                        ShellSettingsMessage::RemoveUnifiedFeedFilterRule(idx),
                    )
                    .with_icon(scry_core::IconId::Xmark),
                ),
            });
        }
        uf_filter_controls.push(SettingsControlSpec::section_header(
            "Rule Syntax (Bulk Edit / Copy-Paste)",
        ));
        uf_filter_controls.push(SettingsControlSpec::TextArea {
            id: "unified_feed_filter_rules_text".to_string(),
            label: None,
            description: Some(
                "One rule per line: /pattern/i; stub, #hashtag; hide, @handle; stub, keyword; hide, or # disabled: ... (# comments ignored)."
                    .to_string(),
            ),
            summary_badge: None,
            value: self.uf_filter_rules_text_draft.clone(),
            placeholder:
                "# Example rules:\n/spoiler\\s+alert/i; stub\n#ad; stub\n@noisy_bot; hide\ncrypto scam; hide"
                    .to_string(),
            min_height: 120.0,
            on_change: Arc::new(ShellSettingsMessage::SetUnifiedFeedFilterRulesText),
            header_reset: None,
            footer_caption: None,
        });
        if let Some(ref text_err) = self.uf_filter_rules_text_error {
            uf_filter_controls.push(SettingsControlSpec::InfoCallout {
                id: None,
                text: text_err.clone(),
                tone: SettingsTone::Danger,
                trailing_button: None,
            });
        }
        let mut uf_filter_card =
            SettingsCardSpec::new("Unified Feed Content Filters", uf_filter_controls)
                .with_subtitle(
                    "Filter cross-plugin Unified Feed items using keywords, #hashtags, @handles, or /regex/i.",
                );
        if !self.settings.unified_feed_filter_rules.is_empty() {
            uf_filter_card = uf_filter_card.with_reset(
                "Clear Rules",
                ShellSettingsMessage::ClearUnifiedFeedFilterRules,
            );
        }
        cards.push(uf_filter_card);

        SettingsSectionSpec::new(cards)
    }

    pub(super) fn build_media_spec(&self) -> SettingsSectionSpec<ShellSettingsMessage> {
        let mut cards = Vec::with_capacity(3);

        // 1. External Media Playback (placed first so both command inputs are immediately visible above the fold)
        let is_player_modified =
            self.settings.external_player_command != scry_core::DEFAULT_EXTERNAL_PLAYER_COMMAND;
        let is_ytdlp_modified = self.settings.yt_dlp_command != scry_core::DEFAULT_YT_DLP_COMMAND
            || (!self.yt_dlp_draft.is_empty()
                && self.yt_dlp_draft.trim() != scry_core::DEFAULT_YT_DLP_COMMAND);
        let mut playback_card = SettingsCardSpec::new(
            "External Media Playback",
            vec![
                SettingsControlSpec::TextInput {
                    label: "External Media Player Command".to_string(),
                    description: Some(
                        "Leave empty to use your OS default media player, or set a custom player command (e.g. mpv --keep-open=yes or vlc)."
                            .to_string(),
                    ),
                    value: self.external_player_draft.clone(),
                    placeholder: "OS Default Media Player (e.g. mpv --keep-open=yes)".to_string(),
                    is_password: false,
                    input_width: Some(250.0),
                    on_input: Arc::new(ShellSettingsMessage::SetExternalPlayerCommand),
                    on_submit: None,
                    trailing_button: None,
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        is_player_modified,
                        ShellSettingsMessage::ResetExternalPlayerCommand,
                    )),
                },
                SettingsControlSpec::TextInput {
                    label: "yt-dlp Command".to_string(),
                    description: Some(
                        "Leave empty to use default yt-dlp on PATH, or enter a custom executable path / flags (e.g. /usr/local/bin/yt-dlp)."
                            .to_string(),
                    ),
                    value: self.yt_dlp_draft.clone(),
                    placeholder: "Default: yt-dlp (e.g. /usr/local/bin/yt-dlp)".to_string(),
                    is_password: false,
                    input_width: Some(250.0),
                    on_input: Arc::new(ShellSettingsMessage::SetYtDlpCommand),
                    on_submit: None,
                    trailing_button: None,
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        is_ytdlp_modified,
                        ShellSettingsMessage::ResetYtDlpCommand,
                    )),
                },
            ],
        )
        .with_subtitle(
            "Shared across all plugins and Unified Feed containers when opening videos, animations, or media in an external player.",
        );
        if is_player_modified || is_ytdlp_modified {
            playback_card = playback_card.with_reset(
                "Reset",
                ShellSettingsMessage::ResetExternalPlaybackCommands,
            );
        }
        cards.push(playback_card);

        // 2. Expanded Image Scaling
        let scaling_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> = ImageScalingMode::ALL
            .iter()
            .map(|&mode| {
                SettingsChoiceOption::new(
                    format!("scry_settings_image_scaling_{}", mode.id()),
                    mode.label(),
                    self.settings.image_scaling_mode == mode,
                    ShellSettingsMessage::SetImageScalingMode(mode),
                )
            })
            .collect();
        let mut scaling_card = SettingsCardSpec::new(
            "Expanded Image Scaling",
            vec![SettingsControlSpec::SegmentedChoices {
                label: Some("Scaling Backend".to_string()),
                description: Some(
                    "Switch live to compare sharpness and scrolling performance.".to_string(),
                ),
                options: scaling_opts,
                trailing_badges: Vec::new(),
                reset: None,
            }],
        )
        .with_subtitle(
            "Tiled CPU resamples static expanded images, MediaLightbox, and oversized thumbnails with Lanczos3 filtering to exact window physical pixels across seamless synchronous tiles; Direct GPU uploads uncapped full-resolution textures directly.",
        );
        if self.settings.image_scaling_mode != ImageScalingMode::default() {
            scaling_card = scaling_card.with_reset(
                "Reset",
                ShellSettingsMessage::SetImageScalingMode(ImageScalingMode::default()),
            );
        }
        cards.push(scaling_card);

        // 2b. Inline Link Embeds (YouTube & X)
        let link_embed_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> =
            scry_core::LinkEmbedMode::ALL
                .iter()
                .map(|&mode| {
                    SettingsChoiceOption::new(
                        format!("scry_settings_link_embed_mode_{}", mode.id()),
                        mode.label(),
                        self.settings.link_embed_mode == mode,
                        ShellSettingsMessage::SetLinkEmbedMode(mode),
                    )
                })
                .collect();
        let mut link_embed_card = SettingsCardSpec::new(
            "Link Embeds",
            vec![SettingsControlSpec::SegmentedChoices {
                label: Some("Loading Policy".to_string()),
                description: Some(
                    "Controls how inline YouTube and X link preview cards load inside post bodies. Private tabs always enforce Click to Load with zero disk caching."
                        .to_string(),
                ),
                options: link_embed_opts,
                trailing_badges: Vec::new(),
                reset: None,
            }],
        )
        .with_subtitle(
            "Fetch cookieless oEmbed previews and thumbnails through the active network proxy. Defaults to Click to Load so anonymous browsing never leaks reader IPs without consent.",
        );
        if self.settings.link_embed_mode != scry_core::LinkEmbedMode::default() {
            link_embed_card = link_embed_card.with_reset(
                "Reset",
                ShellSettingsMessage::SetLinkEmbedMode(scry_core::LinkEmbedMode::default()),
            );
        }
        cards.push(link_embed_card);

        // 2. Media Memory & Residency
        let cur_res_policy = self.settings.media_residency_policy;
        let cur_pin_scope = self.settings.media_pin_scope;
        let warm_mib =
            scry_core::normalize_media_warm_budget_mib(self.settings.media_warm_budget_mib);
        let res_policy_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> =
            scry_core::MediaResidencyPolicy::ALL
                .iter()
                .map(|&pol| {
                    SettingsChoiceOption::new(
                        format!("scry_settings_media_residency_{}", pol.id()),
                        pol.label(),
                        cur_res_policy == pol,
                        ShellSettingsMessage::SetMediaResidencyPolicy(pol),
                    )
                })
                .collect();
        let pin_scope_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> =
            scry_core::MediaPinScope::ALL
                .iter()
                .map(|&scope| {
                    SettingsChoiceOption::new(
                        format!("scry_settings_media_pin_scope_{}", scope.id()),
                        scope.label(),
                        cur_pin_scope == scope,
                        ShellSettingsMessage::SetMediaPinScope(scope),
                    )
                })
                .collect();
        let mut residency_controls = vec![
            SettingsControlSpec::SegmentedChoices {
                label: Some("Collapse & Retention Policy".to_string()),
                description: Some(
                    "Warm LRU Budget keeps collapsed full-resolution media warm up to a byte ceiling for instant re-expansion; Evict on Collapse drops full-resolution assets immediately when unpinned."
                        .to_string(),
                ),
                options: res_policy_opts,
                trailing_badges: Vec::new(),
                reset: None,
            },
            SettingsControlSpec::SegmentedChoices {
                label: Some("Active Pinning Scope".to_string()),
                description: Some(
                    "Visible Viewport Only pins expanded media mounted in an active viewport so Expand All stays bounded; All Active-Tab Expanded keeps off-screen expanded items on active tabs pinned."
                        .to_string(),
                ),
                options: pin_scope_opts,
                trailing_badges: Vec::new(),
                reset: None,
            },
        ];
        if cur_res_policy == scry_core::MediaResidencyPolicy::WarmLru {
            residency_controls.push(SettingsControlSpec::Stepper {
                label: "Warm Media Budget".to_string(),
                description: Some(
                    "Maximum warm memory ceiling for collapsed or off-screen full-resolution media (32 MiB – 2048 MiB, default 256 MiB; thumbnails use an isolated 64 MiB floor)."
                        .to_string(),
                ),
                value_display: format!("{warm_mib} MiB"),
                inline_input: Some(SettingsInlineInput {
                    value: self.media_warm_budget_draft.clone(),
                    placeholder: "256".to_string(),
                    width_px: 56.0,
                    on_input: Arc::new(ShellSettingsMessage::SetMediaWarmBudgetInput),
                    on_submit: Some(ShellSettingsMessage::CommitMediaWarmBudgetInput),
                }),
                decrement_label: format!("−{} MiB", scry_core::MEDIA_WARM_BUDGET_STEP_MIB),
                on_decrement: (warm_mib > scry_core::MIN_MEDIA_WARM_BUDGET_MIB).then_some(
                    ShellSettingsMessage::StepMediaWarmBudgetMib(
                        -scry_core::MEDIA_WARM_BUDGET_STEP_MIB,
                    ),
                ),
                increment_label: format!("+{} MiB", scry_core::MEDIA_WARM_BUDGET_STEP_MIB),
                on_increment: (warm_mib < scry_core::MAX_MEDIA_WARM_BUDGET_MIB).then_some(
                    ShellSettingsMessage::StepMediaWarmBudgetMib(
                        scry_core::MEDIA_WARM_BUDGET_STEP_MIB,
                    ),
                ),
                extra_chips: Vec::new(),
                reset: Some(SettingsButtonSpec::reset_chip_if(
                    warm_mib != scry_core::DEFAULT_MEDIA_WARM_BUDGET_MIB,
                    ShellSettingsMessage::StepMediaWarmBudgetMib(
                        scry_core::DEFAULT_MEDIA_WARM_BUDGET_MIB as i32 - warm_mib as i32,
                    ),
                )),
            });
        }
        residency_controls.push(SettingsControlSpec::ButtonRow {
            label: Some("Immediate Reclamation".to_string()),
            description: Some(
                "Drop all cached decoded previews, resampled tiles, streamed GIF frames, and GPU textures while preserving private-tab source bytes and disk archives."
                    .to_string(),
            ),
            buttons: vec![
                SettingsButtonSpec::secondary(
                    "Purge Cached Media Now",
                    ShellSettingsMessage::PurgeMediaCaches,
                )
                .with_id("scry_settings_purge_media_caches"),
            ],
        });
        let mut residency_card = SettingsCardSpec::new(
            "Media Memory & Residency",
            residency_controls,
        )
        .with_subtitle(
            "Bounds resident memory across expanded images, physical tiles, streamed GIF rings, GPU textures, and unpinned original downloads.",
        );
        if cur_res_policy != scry_core::MediaResidencyPolicy::default()
            || cur_pin_scope != scry_core::MediaPinScope::default()
            || warm_mib != scry_core::DEFAULT_MEDIA_WARM_BUDGET_MIB
        {
            residency_card =
                residency_card.with_reset("Reset", ShellSettingsMessage::ResetMediaResidency);
        }
        cards.push(residency_card);

        SettingsSectionSpec::new(cards)
    }

    pub(super) fn build_plugin_theme_override_options(
        &self,
        plugin_id: &str,
        current_theme: Option<&str>,
    ) -> Vec<SettingsChoiceOption<ShellSettingsMessage>> {
        let mut opts = Vec::with_capacity(ThemePreset::ALL.len() + 2);
        opts.push(SettingsChoiceOption::new(
            format!("{plugin_id}_theme_inherit"),
            "Inherit Global",
            current_theme.is_none(),
            ShellSettingsMessage::SetPluginThemeOverride {
                plugin_id: plugin_id.to_string(),
                theme: None,
            },
        ));
        for &preset in ThemePreset::ALL {
            opts.push(SettingsChoiceOption::new(
                format!("{plugin_id}_theme_{}", preset.id()),
                preset.label(),
                current_theme.is_some_and(|cur| cur.eq_ignore_ascii_case(preset.id())),
                ShellSettingsMessage::SetPluginThemeOverride {
                    plugin_id: plugin_id.to_string(),
                    theme: Some(preset.id().to_string()),
                },
            ));
        }
        opts.push(SettingsChoiceOption::new(
            format!("{plugin_id}_theme_custom"),
            "Custom",
            current_theme.is_some_and(|cur| cur.eq_ignore_ascii_case("custom")),
            ShellSettingsMessage::SetPluginThemeOverride {
                plugin_id: plugin_id.to_string(),
                theme: Some("custom".to_string()),
            },
        ));
        opts
    }

    fn append_custom_color_group_cards(
        &self,
        cards: &mut Vec<SettingsCardSpec<ShellSettingsMessage>>,
        colors: &CustomColors,
        plugin_scope: Option<&str>,
        make_msg: impl Fn(String, String) -> ShellSettingsMessage + Clone + Send + Sync + 'static,
    ) {
        for &(group_title, fields) in CustomColors::GROUPS {
            let mut rows = Vec::with_capacity(fields.len());
            for &(field_key, field_label) in fields {
                let valid_hex = colors.get_field(field_key).unwrap_or("#000000").to_string();
                let draft_key = match plugin_scope {
                    Some(pid) => ColorDraftKey::Plugin {
                        plugin_id: pid.to_string(),
                        field: field_key.to_string(),
                    },
                    None => ColorDraftKey::Global(field_key.to_string()),
                };
                let shown_val = self
                    .custom_color_drafts
                    .get(&draft_key)
                    .cloned()
                    .unwrap_or_else(|| valid_hex.clone());
                let preview_rgba = parse_hex_rgba(&shown_val);
                let fallback_rgba = parse_hex_rgba(&valid_hex);
                let fk_change = field_key.to_string();
                let cb = make_msg.clone();
                let revert_btn = (shown_val != valid_hex).then(|| {
                    SettingsButtonSpec::chip(
                        "Revert",
                        make_msg(field_key.to_string(), valid_hex.clone()),
                    )
                });
                rows.push(SettingsControlSpec::ColorHexRow {
                    label: field_label.to_string(),
                    description: Some(field_key.to_string()),
                    value: shown_val,
                    preview_rgba,
                    fallback_rgba,
                    on_change: Arc::new(move |val| cb(fk_change.clone(), val)),
                    reset: revert_btn,
                });
            }
            let card_title = match plugin_scope {
                Some(pid) => format!("{group_title} ({pid})"),
                None => group_title.to_string(),
            };
            cards.push(SettingsCardSpec::new(card_title, rows));
        }
    }

}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::router::RuntimeRouter;
    use crate::settings_spec::SettingsControlSpec;

    #[test]
    fn test_media_and_playback_section_split_shell_headers_and_typable_numeric_steppers() {
        let (_sandbox, mut core) = crate::ShellCore::sandboxed(
            "media_section_and_typable_steppers",
            RuntimeRouter::new(),
        );

        // 1. Ordered global Shell sections: appearance, media, screenshots, keybindings, privacy, plugins, backup
        assert_eq!(
            ordered_settings_sections(false, &[]),
            vec![
                "appearance",
                "media",
                "screenshots",
                "keybindings",
                "privacy",
                "plugins",
                "backup",
            ]
        );
        assert_eq!(
            ordered_settings_sections(true, &[]),
            vec![
                "appearance",
                "media",
                "screenshots",
                "keybindings",
                "privacy",
                "backup",
            ]
        );

        // 2. "media" section owns the 4 media/playback cards; "appearance" does not duplicate them
        let media_spec = core
            .settings()
            .global_section_spec("media", core.router());
        let media_titles: Vec<&str> = media_spec.cards.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            media_titles,
            vec![
                "External Media Playback",
                "Expanded Image Scaling",
                "Link Embeds",
                "Media Memory & Residency",
            ]
        );
        let app_spec = core
            .settings()
            .global_section_spec("appearance", core.router());
        for moved in [
            "Expanded Image Scaling",
            "Media Memory & Residency",
            "External Media Playback",
        ] {
            assert!(
                !app_spec.cards.iter().any(|c| c.title == moved),
                "Card '{moved}' must live in 'media', not 'appearance'"
            );
        }

        // 3. Keybindings section uses "Shell" (not "Browser Shell") for scope pill and card title
        let kb_spec = core
            .settings()
            .global_section_spec("keybindings", core.router());
        assert!(
            kb_spec.cards.iter().any(|c| c.title == "Shell"),
            "Keybindings card must be titled 'Shell'"
        );
        assert!(
            !kb_spec.cards.iter().any(|c| c.title == "Browser Shell"),
            "Legacy 'Browser Shell' card title must be replaced by 'Shell'"
        );

        // 4. "Warm Media Budget" exposes inline_input and updates MediaStore live + clamps on commit!
        let warm_has_inline = media_spec.iter_controls().any(|c| {
            matches!(
                c,
                SettingsControlSpec::Stepper {
                    label,
                    inline_input: Some(inp),
                    reset: Some(_),
                    ..
                } if label == "Warm Media Budget" && inp.value == "256" && inp.placeholder == "256"
            )
        });
        assert!(
            warm_has_inline,
            "Warm Media Budget stepper must expose inline_input initialized to '256'"
        );

        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetMediaWarmBudgetInput("512".to_string()),
            false,
        )));
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitMediaWarmBudgetInput,
            false,
        )));
        assert_eq!(core.settings().shell_settings().media_warm_budget_mib, 512);
        assert_eq!(
            core.media_store().residency_config().warm_budget_bytes,
            512 * 1024 * 1024
        );

        // Out-of-range low ("8") clamps to 32 MiB on commit; high ("9999") clamps to 2048 MiB on commit
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetMediaWarmBudgetInput("8".to_string()),
            false,
        )));
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitMediaWarmBudgetInput,
            false,
        )));
        assert_eq!(core.settings().shell_settings().media_warm_budget_mib, 32);

        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetMediaWarmBudgetInput("9999".to_string()),
            false,
        )));
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitMediaWarmBudgetInput,
            false,
        )));
        assert_eq!(core.settings().shell_settings().media_warm_budget_mib, 2048);

        // ResetMediaResidency restores 256 MiB and syncs draft back to "256"
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::ResetMediaResidency,
            false,
        )));
        assert_eq!(core.settings().shell_settings().media_warm_budget_mib, 256);

        // 5. Unified Feed "Max Card Width" exposes inline_input and commits typed pixel widths!
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetUnifiedFeedCardWidthMode(Some(scry_core::CardWidthMode::Fixed)),
            false,
        )));
        let app_fixed = core
            .settings()
            .global_section_spec("appearance", core.router());
        assert!(app_fixed.iter_controls().any(|c| {
            matches!(
                c,
                SettingsControlSpec::Stepper {
                    label,
                    inline_input: Some(inp),
                    reset: Some(_),
                    ..
                } if label == "Max Card Width" && inp.value == "860"
            )
        }));
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetUnifiedFeedMaxCardWidthInput("1040".to_string()),
            false,
        )));
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitUnifiedFeedMaxCardWidthInput,
            false,
        )));
        assert_eq!(
            core.settings().shell_settings().unified_feed_max_card_width,
            1040
        );

        // 6. Focus scroll alignment segmented control updates live, exposes Reset, and resets to NearestEdge
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetFocusScrollAlignment(
                scry_core::FocusScrollAlignment::AlwaysTop,
            ),
            false,
        )));
        assert_eq!(
            core.settings().shell_settings().focus_scroll_alignment,
            scry_core::FocusScrollAlignment::AlwaysTop
        );
        assert_eq!(
            core.settings().shell_settings().scroll_prefs().focus_alignment,
            scry_core::FocusScrollAlignment::AlwaysTop
        );
        let app_scroll = core
            .settings()
            .global_section_spec("appearance", core.router());
        let scrolling_card = app_scroll
            .cards
            .iter()
            .find(|c| c.title == "Scrolling")
            .expect("Scrolling card in Appearance");
        assert!(scrolling_card.reset_action.is_some());
        assert!(scrolling_card.controls.iter().any(|c| matches!(
            c,
            SettingsControlSpec::SegmentedChoices { label: Some(l), options, .. }
                if l == "Focus scroll alignment"
                    && options.len() == 3
                    && options.iter().any(|o| o.label == "Always Top" && o.is_active)
        )));

        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::ResetSmoothScrolling,
            false,
        )));
        assert_eq!(
            core.settings().shell_settings().focus_scroll_alignment,
            scry_core::FocusScrollAlignment::NearestEdge
        );
    }
}
