//! Shared declarative UI builders and reducers for global [`CardLayoutSettings`] (Main
//! Appearance) and per-plugin [`PluginCardLayoutOverride`] controls across `scry-iced` and
//! `scry-egui`.

use std::sync::Arc;

use scry_core::{
    CardLayoutSettings, CardWidthMode, CatalogNavigationMode, DEFAULT_CARD_MAX_WIDTH,
    GalleryLayoutMode, PluginCardLayoutOverride,
};

use crate::settings_spec::{
    SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec,
    SettingsInlineInput,
};

/// Unified action enum emitted by both global Appearance and per-plugin card layout controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardLayoutSettingsAction {
    SetInheritGlobal(bool),
    SetCardWidthMode(CardWidthMode),
    SetMaxCardWidthInput(String),
    CommitMaxCardWidthInput,
    StepMaxCardWidth(i32),
    SetMaxCardWidth(u32),
    SetGalleryLayoutMode(GalleryLayoutMode),
    SetCatalogNavigationMode(CatalogNavigationMode),
    ResetToDefaults,
}

/// Formats a max card width value (`0` = unlimited, otherwise `N px`) for display.
pub fn format_max_card_width_display(width: u32) -> String {
    if width == 0 {
        "Unlimited".to_string()
    } else {
        format!("{width} px")
    }
}

/// Applies a [`CardLayoutSettingsAction`] to global [`CardLayoutSettings`] and its inline width
/// draft. Returns `true` when persisted settings changed.
pub fn apply_global_card_layout_action(
    settings: &mut CardLayoutSettings,
    max_width_draft: &mut String,
    action: CardLayoutSettingsAction,
) -> bool {
    match action {
        CardLayoutSettingsAction::SetInheritGlobal(_) => false,
        CardLayoutSettingsAction::SetCardWidthMode(mode) => {
            if settings.card_width_mode == mode {
                return false;
            }
            settings.card_width_mode = mode;
            true
        }
        CardLayoutSettingsAction::SetMaxCardWidthInput(raw) => {
            *max_width_draft = raw;
            if let Ok(parsed) = max_width_draft.trim().parse::<u32>()
                && (parsed == 0 || parsed >= 240)
            {
                let next = if parsed == 0 { 0 } else { parsed.max(240) };
                if settings.max_card_width != next {
                    settings.max_card_width = next;
                    return true;
                }
            }
            false
        }
        CardLayoutSettingsAction::CommitMaxCardWidthInput => {
            if let Ok(parsed) = max_width_draft.trim().parse::<u32>() {
                let next = if parsed == 0 { 0 } else { parsed.max(240) };
                *max_width_draft = next.to_string();
                if settings.max_card_width != next {
                    settings.max_card_width = next;
                    return true;
                }
                false
            } else {
                *max_width_draft = settings.max_card_width.to_string();
                false
            }
        }
        CardLayoutSettingsAction::StepMaxCardWidth(delta) => {
            let base = if settings.max_card_width == 0 {
                DEFAULT_CARD_MAX_WIDTH as i64
            } else {
                settings.max_card_width as i64
            };
            let next = (base + i64::from(delta)).clamp(240, i64::from(u32::MAX)) as u32;
            *max_width_draft = next.to_string();
            if settings.max_card_width != next {
                settings.max_card_width = next;
                true
            } else {
                false
            }
        }
        CardLayoutSettingsAction::SetMaxCardWidth(width) => {
            let next = if width == 0 { 0 } else { width.max(240) };
            *max_width_draft = next.to_string();
            if settings.max_card_width != next {
                settings.max_card_width = next;
                true
            } else {
                false
            }
        }
        CardLayoutSettingsAction::SetGalleryLayoutMode(mode) => {
            if settings.gallery_layout_mode == mode {
                return false;
            }
            settings.gallery_layout_mode = mode;
            true
        }
        CardLayoutSettingsAction::SetCatalogNavigationMode(mode) => {
            if settings.catalog_navigation_mode == mode {
                return false;
            }
            settings.catalog_navigation_mode = mode;
            true
        }
        CardLayoutSettingsAction::ResetToDefaults => {
            let defaults = CardLayoutSettings::default();
            *max_width_draft = defaults.max_card_width.to_string();
            if *settings != defaults {
                *settings = defaults;
                true
            } else {
                false
            }
        }
    }
}

/// Applies a [`CardLayoutSettingsAction`] to a per-plugin [`PluginCardLayoutOverride`] and its
/// inline width draft. Returns `true` when persisted plugin settings changed.
pub fn apply_plugin_card_layout_override_action(
    override_cfg: &mut PluginCardLayoutOverride,
    global_defaults: CardLayoutSettings,
    max_width_draft: &mut String,
    action: CardLayoutSettingsAction,
) -> bool {
    match action {
        CardLayoutSettingsAction::SetInheritGlobal(inherit) => {
            if override_cfg.inherit_global == inherit {
                return false;
            }
            override_cfg.inherit_global = inherit;
            if inherit {
                *max_width_draft = global_defaults.max_card_width.to_string();
            } else {
                // Seed custom override from current global defaults so the user starts from what they see.
                override_cfg.settings = global_defaults.normalized();
                *max_width_draft = override_cfg.settings.max_card_width.to_string();
            }
            true
        }
        CardLayoutSettingsAction::ResetToDefaults => {
            let changed = !override_cfg.inherit_global;
            override_cfg.inherit_global = true;
            override_cfg.settings = global_defaults.normalized();
            *max_width_draft = global_defaults.max_card_width.to_string();
            changed
        }
        other => {
            let switched_from_inherit = override_cfg.inherit_global;
            if switched_from_inherit {
                override_cfg.inherit_global = false;
                override_cfg.settings = global_defaults.normalized();
            }
            let inner_changed =
                apply_global_card_layout_action(&mut override_cfg.settings, max_width_draft, other);
            switched_from_inherit || inner_changed
        }
    }
}

/// Configuration for [`build_card_layout_controls`] and [`build_card_layout_settings_card`].
pub struct CardLayoutSettingsCardConfig<Message> {
    pub id_prefix: String,
    pub title: String,
    pub subtitle: String,
    /// `None` for global Appearance settings; `Some((inherit_global, global_defaults))` for per-plugin override cards.
    pub inherit_toggle: Option<(bool, CardLayoutSettings)>,
    pub active_settings: CardLayoutSettings,
    pub max_width_draft: String,
    /// Set `false` for plugins without a Gallery / Catalog grid (e.g., RSS).
    pub show_gallery_layout: bool,
    pub on_action: Arc<dyn Fn(CardLayoutSettingsAction) -> Message + Send + Sync>,
}

/// Builds the declarative [`SettingsControlSpec`] rows for card width mode, max/fixed post card
/// width, and (optionally) gallery & catalog card layout, with optional per-plugin inherit toggle.
pub fn build_card_layout_controls<Message: Clone + 'static>(
    cfg: &CardLayoutSettingsCardConfig<Message>,
) -> Vec<SettingsControlSpec<Message>> {
    let mut controls = Vec::new();
    let on = Arc::clone(&cfg.on_action);
    let active = cfg.active_settings.normalized();

    if let Some((inherit_global, global)) = cfg.inherit_toggle {
        let g = global.normalized();
        let summary = if cfg.show_gallery_layout {
            format!(
                "Follow Main Appearance defaults ({:?}, {}, Gallery/Catalog: {}, Grid Nav: {}). Disable to customize for this plugin.",
                g.card_width_mode,
                format_max_card_width_display(g.max_card_width),
                g.gallery_layout_mode.short_label(),
                g.catalog_navigation_mode.short_label(),
            )
        } else {
            format!(
                "Follow Main Appearance defaults ({:?}, {}). Disable to customize for this plugin.",
                g.card_width_mode,
                format_max_card_width_display(g.max_card_width),
            )
        };
        let on_inh = Arc::clone(&on);
        controls.push(SettingsControlSpec::Toggle {
            id: Some(format!("{}_inherit_global_card_layout", cfg.id_prefix)),
            label: "Inherit Global Card & Catalog Layout".to_string(),
            description: Some(summary),
            value: inherit_global,
            enabled: true,
            on_toggle: Arc::new(move |val| on_inh(CardLayoutSettingsAction::SetInheritGlobal(val))),
        });
        if inherit_global {
            return controls;
        }
    }

    let on_mode = Arc::clone(&on);
    controls.push(SettingsControlSpec::SegmentedChoices {
        label: Some("Card Width Mode".to_string()),
        description: Some(
            "Tight shrinks cards horizontally to fit content up to max width; Fixed forces exact width; Expand stretches to full stream width."
                .to_string(),
        ),
        options: vec![
            SettingsChoiceOption::new(
                format!("{}_card_width_tight", cfg.id_prefix),
                "Tight (Hug Content)",
                active.card_width_mode == CardWidthMode::Tight,
                on_mode(CardLayoutSettingsAction::SetCardWidthMode(
                    CardWidthMode::Tight,
                )),
            ),
            SettingsChoiceOption::new(
                format!("{}_card_width_fixed", cfg.id_prefix),
                "Fixed Width",
                active.card_width_mode == CardWidthMode::Fixed,
                on_mode(CardLayoutSettingsAction::SetCardWidthMode(
                    CardWidthMode::Fixed,
                )),
            ),
            SettingsChoiceOption::new(
                format!("{}_card_width_expand", cfg.id_prefix),
                "Expand (Full Width)",
                active.card_width_mode == CardWidthMode::Expand,
                on_mode(CardLayoutSettingsAction::SetCardWidthMode(
                    CardWidthMode::Expand,
                )),
            ),
        ],
        trailing_badges: Vec::new(),
        reset: None,
    });

    if active.card_width_mode != CardWidthMode::Expand {
        let on_in = Arc::clone(&on);
        controls.push(SettingsControlSpec::Stepper {
            label: "Post Card Max / Fixed Width".to_string(),
            description: Some(
                "Width in px for Tight max width or Fixed width (0 = unlimited, or >= 240px)."
                    .to_string(),
            ),
            value_display: format_max_card_width_display(active.max_card_width),
            inline_input: Some(
                SettingsInlineInput::new(
                    cfg.max_width_draft.clone(),
                    DEFAULT_CARD_MAX_WIDTH.to_string(),
                    68.0,
                    move |raw| on_in(CardLayoutSettingsAction::SetMaxCardWidthInput(raw)),
                )
                .with_submit(on(CardLayoutSettingsAction::CommitMaxCardWidthInput)),
            ),
            decrement_label: "−40px".to_string(),
            on_decrement: Some(on(CardLayoutSettingsAction::StepMaxCardWidth(-40))),
            increment_label: "+40px".to_string(),
            on_increment: Some(on(CardLayoutSettingsAction::StepMaxCardWidth(40))),
            extra_chips: vec![SettingsButtonSpec::chip(
                "0 (No Cap)",
                on(CardLayoutSettingsAction::SetMaxCardWidth(0)),
            )],
            reset: (active.max_card_width != DEFAULT_CARD_MAX_WIDTH).then(|| {
                SettingsButtonSpec::chip(
                    "Reset",
                    on(CardLayoutSettingsAction::SetMaxCardWidth(
                        DEFAULT_CARD_MAX_WIDTH,
                    )),
                )
            }),
        });
    }

    if cfg.show_gallery_layout {
        controls.push(SettingsControlSpec::SegmentedChoices {
            label: Some("Gallery & Catalog Card Layout".to_string()),
            description: Some(
                "Tight hugs each card's thumbnail and text height; Fixed allocates uniform height across every card in Gallery and Catalog grids."
                    .to_string(),
            ),
            options: vec![
                SettingsChoiceOption::new(
                    format!("{}_gallery_layout_tight", cfg.id_prefix),
                    GalleryLayoutMode::Tight.label(),
                    active.gallery_layout_mode == GalleryLayoutMode::Tight,
                    on(CardLayoutSettingsAction::SetGalleryLayoutMode(
                        GalleryLayoutMode::Tight,
                    )),
                ),
                SettingsChoiceOption::new(
                    format!("{}_gallery_layout_fixed", cfg.id_prefix),
                    GalleryLayoutMode::Fixed.label(),
                    active.gallery_layout_mode == GalleryLayoutMode::Fixed,
                    on(CardLayoutSettingsAction::SetGalleryLayoutMode(
                        GalleryLayoutMode::Fixed,
                    )),
                ),
            ],
            trailing_badges: Vec::new(),
            reset: None,
        });
        controls.push(SettingsControlSpec::SegmentedChoices {
            label: Some("Catalog Grid Navigation".to_string()),
            description: Some(
                "Linear steps sequentially through catalog tiles; Vim Grid navigates in 2D across rows and columns."
                    .to_string(),
            ),
            options: vec![
                SettingsChoiceOption::new(
                    format!("{}_catalog_nav_linear", cfg.id_prefix),
                    CatalogNavigationMode::Linear.label(),
                    active.catalog_navigation_mode == CatalogNavigationMode::Linear,
                    on(CardLayoutSettingsAction::SetCatalogNavigationMode(
                        CatalogNavigationMode::Linear,
                    )),
                ),
                SettingsChoiceOption::new(
                    format!("{}_catalog_nav_vim_grid", cfg.id_prefix),
                    CatalogNavigationMode::VimGrid.label(),
                    active.catalog_navigation_mode == CatalogNavigationMode::VimGrid,
                    on(CardLayoutSettingsAction::SetCatalogNavigationMode(
                        CatalogNavigationMode::VimGrid,
                    )),
                ),
            ],
            trailing_badges: Vec::new(),
            reset: None,
        });
    }

    controls
}

/// Builds a standalone [`SettingsCardSpec`] wrapping [`build_card_layout_controls`].
pub fn build_card_layout_settings_card<Message: Clone + 'static>(
    cfg: CardLayoutSettingsCardConfig<Message>,
) -> SettingsCardSpec<Message> {
    let controls = build_card_layout_controls(&cfg);
    let mut card = SettingsCardSpec::new(cfg.title, controls).with_subtitle(cfg.subtitle);
    let show_reset = match cfg.inherit_toggle {
        Some((inherit, _)) => !inherit,
        None => cfg.active_settings.normalized() != CardLayoutSettings::default(),
    };
    if show_reset {
        let label = if cfg.inherit_toggle.is_some() {
            "Use Global"
        } else {
            "Reset"
        };
        card = card.with_reset(label, (cfg.on_action)(CardLayoutSettingsAction::ResetToDefaults));
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_card_layout_override_inherits_seeds_and_resets() {
        let global = CardLayoutSettings {
            card_width_mode: CardWidthMode::Fixed,
            max_card_width: 920,
            gallery_layout_mode: GalleryLayoutMode::Fixed,
            catalog_navigation_mode: CatalogNavigationMode::VimGrid,
        };
        let mut ov = PluginCardLayoutOverride::inherited();
        let mut draft = "920".to_string();
        assert_eq!(ov.resolve(global), global);

        // Switching to custom seeds from global.
        assert!(apply_plugin_card_layout_override_action(
            &mut ov,
            global,
            &mut draft,
            CardLayoutSettingsAction::SetInheritGlobal(false),
        ));
        assert!(!ov.inherit_global);
        assert_eq!(ov.settings, global);

        // Mutating gallery layout applies only to override.
        assert!(apply_plugin_card_layout_override_action(
            &mut ov,
            global,
            &mut draft,
            CardLayoutSettingsAction::SetGalleryLayoutMode(GalleryLayoutMode::Tight),
        ));
        assert_eq!(ov.resolve(global).gallery_layout_mode, GalleryLayoutMode::Tight);

        // Reset returns to inheriting global.
        assert!(apply_plugin_card_layout_override_action(
            &mut ov,
            global,
            &mut draft,
            CardLayoutSettingsAction::ResetToDefaults,
        ));
        assert!(ov.inherit_global);
        assert_eq!(ov.resolve(global), global);
    }
}
