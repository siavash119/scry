//! Toolkit-free presentation models for `scry-plugin-x` UI surfaces (`ProfileHeader`,
//! `TrendLocationPicker`, and `XComposer`).
//!
//! Shared by both `iced_view` and `egui_view` so formatting, filtering, badge derivation,
//! and privacy checks live in one place and are testable under `--no-default-features`.

use scry_core::TabId;
use scry_plugin_sdk::PluginSnapshot;

use crate::core::card_spec::format_compact_count;
use crate::core::{XCore, XTabSession};
use crate::model::route::XRoute;
use crate::model::draft::XDraftTarget;
use crate::model::timeline::{
    TrendLocation, XUserProfile, fallback_common_trend_locations, filter_trend_locations,
};

/// Resolves whether a composer panel targeting `target_tab` operates in private-RAM mode.
pub fn is_x_panel_private<M>(
    target_tab: Option<TabId>,
    snap: &PluginSnapshot<'_, XRoute, XTabSession, M>,
) -> bool {
    if let Some(tid) = target_tab.or(snap.active_tab)
        && snap.is_tab_private(tid)
    {
        return true;
    }
    snap.workspace
        .focused_id()
        .and_then(|wid| snap.workspace.window(wid))
        .is_some_and(|w| w.tab_tree().is_private_window)
}

/// Pre-resolved presentation model for `XUserProfile` header cards across Iced & egui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XProfileHeaderModel {
    pub avatar_initial: String,
    pub display_name: String,
    pub is_verified: bool,
    pub is_protected: bool,
    pub handle_label: String,
    pub stats_label: String,
    pub website_label: Option<String>,
}

pub fn build_x_profile_header_model(prof: &XUserProfile) -> XProfileHeaderModel {
    let avatar_initial = prof
        .name
        .chars()
        .next()
        .unwrap_or('@')
        .to_uppercase()
        .to_string();
    let display_name = prof.name.clone();
    let handle_label = format!("@{}", prof.handle);
    let stats_label = format!(
        "{} Followers · {} Following · {} Posts",
        format_compact_count(prof.followers_count),
        format_compact_count(prof.following_count),
        format_compact_count(prof.statuses_count),
    );
    let website_label = prof.website_url.clone();
    XProfileHeaderModel {
        avatar_initial,
        display_name,
        is_verified: prof.verified,
        is_protected: prof.protected,
        handle_label,
        stats_label,
        website_label,
    }
}

/// Single selectable chip in the X regional trend location picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XTrendLocationChip {
    pub woeid: u32,
    pub label: String,
    pub is_active: bool,
}

/// Pre-resolved presentation model for the X regional trend location picker across Iced & egui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XTrendLocationPickerModel {
    pub summary_text: String,
    pub chips: Vec<XTrendLocationChip>,
}

pub fn build_x_trend_location_picker_model(
    trend_locations: &[TrendLocation],
    filter_query: &str,
    active_woeid: u32,
) -> XTrendLocationPickerModel {
    let fallback_locs = fallback_common_trend_locations();
    let all_locs = if trend_locations.is_empty() {
        fallback_locs.as_slice()
    } else {
        trend_locations
    };
    let filtered = filter_trend_locations(all_locs, filter_query);
    let summary_text = format!("{} / {} locations", filtered.len(), all_locs.len());

    let typed_woeid = filter_query
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|&n| n > 0);
    let mut saw_typed_woeid = false;
    let mut chips: Vec<XTrendLocationChip> = Vec::with_capacity(25);
    for loc in filtered.into_iter().take(24) {
        if typed_woeid == Some(loc.woeid) {
            saw_typed_woeid = true;
        }
        chips.push(XTrendLocationChip {
            woeid: loc.woeid,
            label: loc.display_label(),
            is_active: loc.woeid == active_woeid,
        });
    }
    if let Some(w) = typed_woeid
        && !saw_typed_woeid
    {
        chips.push(XTrendLocationChip {
            woeid: w,
            label: format!("WOEID {w}"),
            is_active: w == active_woeid,
        });
    }
    XTrendLocationPickerModel {
        summary_text,
        chips,
    }
}

/// Pre-resolved header/chrome view spec for the X composer `DockablePanel`.
#[derive(Debug, Clone, PartialEq)]
pub struct XComposerViewSpec {
    pub panel_title: &'static str,
    pub chip_label: String,
    pub private_badge: Option<&'static str>,
    pub min_size: (f32, f32),
    pub can_reset_target: bool,
}

pub fn build_x_composer_view_spec(core: &XCore, is_private: bool) -> XComposerViewSpec {
    let draft = &core.composer_lane(is_private).draft;
    XComposerViewSpec {
        panel_title: "✍ Compose X Post",
        chip_label: draft.target.chip_label(),
        private_badge: is_private.then_some("🕶️ Private RAM"),
        min_size: (340.0, 240.0),
        can_reset_target: !matches!(draft.target, XDraftTarget::NewPost),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_header_and_trend_picker_models_format_consistently() {
        let prof = XUserProfile {
            rest_id: "1".to_string(),
            name: "rustlang".to_string(),
            handle: "rustlang".to_string(),
            bio: "Systems programming".to_string(),
            avatar_url: None,
            followers_count: 250_000,
            following_count: 42,
            statuses_count: 1_500,
            verified: true,
            protected: false,
            website_url: Some("https://rust-lang.org".to_string()),
        };
        let model = build_x_profile_header_model(&prof);
        assert_eq!(model.avatar_initial, "R");
        assert_eq!(model.display_name, "rustlang");
        assert!(model.is_verified);
        assert!(!model.is_protected);
        assert_eq!(model.handle_label, "@rustlang");
        assert!(model.stats_label.contains("Followers"));
        assert_eq!(
            model.website_label.as_deref(),
            Some("https://rust-lang.org")
        );

        // Synthetic WOEID chip appears when typing an unknown numeric WOEID.
        let picker = build_x_trend_location_picker_model(&[], "9999999", 9999999);
        assert!(picker.summary_text.contains("locations"));
        assert!(picker.chips.iter().any(|c| c.woeid == 9999999 && c.is_active && c.label == "WOEID 9999999"));
    }

    #[test]
    fn composer_view_spec_and_panel_privacy_reflect_lane_state() {
        let mut core = XCore::new();
        let normal = build_x_composer_view_spec(&core, false);
        assert_eq!(normal.panel_title, "✍ Compose X Post");
        assert_eq!(normal.private_badge, None);
        assert!(!normal.can_reset_target);

        core.composer_lane_mut(true).draft.target = XDraftTarget::Reply {
            status_id: 12345,
            author_handle: "rustlang".to_string(),
        };
        let private_reply = build_x_composer_view_spec(&core, true);
        assert_eq!(private_reply.private_badge, Some("🕶️ Private RAM"));
        assert!(private_reply.can_reset_target);
        assert!(private_reply.chip_label.contains("rustlang"));

        let mut ws = scry_plugin_sdk::ShellWorkspace::new();
        let mut pub_tree = scry_core::TabTree::new();
        let pub_id = pub_tree.add_tab(None, "Home".to_string(), scry_core::ShellTabKind::Blank);
        let _ = ws.open_window(
            scry_plugin_sdk::RuntimeWindowId(1),
            pub_tree,
            scry_core::WindowGeometry::default(),
            true,
        );
        let mut priv_tree = scry_core::TabTree::new();
        priv_tree.is_private_window = true;
        let _ = priv_tree.add_tab(
            None,
            "Private Home".to_string(),
            scry_core::ShellTabKind::Blank,
        );
        let _ = ws.open_window(
            scry_plugin_sdk::RuntimeWindowId(2),
            priv_tree,
            scry_core::WindowGeometry::default(),
            false,
        );
        let priv_id = ws
            .window(scry_plugin_sdk::RuntimeWindowId(2))
            .and_then(|w| w.tab_tree().get_active_tab())
            .map(|t| t.id)
            .expect("private tab remapped");
        let store = scry_core::PluginTabStore::<XTabSession>::new();
        let snap = scry_plugin_sdk::PluginSnapshot {
            tabs: &store,
            topology: scry_plugin_sdk::PluginTopology::<XRoute>::new(&ws, "x", Some(pub_id), &[]),
            media: &(),
        };
        assert!(!is_x_panel_private(Some(pub_id), &snap));
        assert!(is_x_panel_private(Some(priv_id), &snap));
        assert!(!is_x_panel_private(None, &snap));
    }
}
