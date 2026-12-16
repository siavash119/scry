//! Shared `PluginCore` policy coordinators for `AuthRecoveryBanner`, `ArchiveSettings`, and
//! `CardLayoutSettings`.
//!
//! Centralizes cross-cutting `BrowserShell` invariants (`PrivateTab`-scoped
//! [`AuthRecoveryResolution`] retry isolation, [`AuthRecoveryRequest`] construction, and
//! settings-persistence marking) in one audited `scry-runtime` seam instead of duplicating them
//! across every plugin's `update` and `on_event` switchboards.

use std::path::PathBuf;

use scry_core::{
    ArchiveSettings, AuthRecoveryAction, AuthRecoveryState, CardLayoutSettings,
    PluginArchiveOverride, PluginCardLayoutOverride, PluginTabStore, TabId,
};

use crate::{
    ArchiveSettingsAction, ArchiveSettingsDrafts, AuthRecoveryRequest, AuthRecoveryResolution,
    CardLayoutSettingsAction, PluginOutcome, apply_plugin_archive_override_action,
    apply_plugin_card_layout_override_action,
};

/// Result of routing an [`AuthRecoveryAction`] through [`classify_auth_recovery_action`].
#[derive(Debug)]
pub enum AuthRecoveryActionEffect {
    /// Caller should clear `auth_recovery` and re-fetch immediately in-place.
    RetryNow,
    /// Caller should forward this request to `ShellCore` via `outcome.auth_recovery_requests`.
    EmitRequest(AuthRecoveryRequest),
}

/// Normalizes an [`AuthRecoveryAction`] into either an immediate local retry (when
/// `handle_retry_locally` is `true`) or a canonical [`AuthRecoveryRequest`] for `ShellCore`.
#[allow(clippy::too_many_arguments)]
pub fn classify_auth_recovery_action(
    tab_id: Option<TabId>,
    sub_key: Option<u64>,
    is_private: bool,
    domain: impl Into<String>,
    browser_url: impl Into<String>,
    action: AuthRecoveryAction,
    sandbox_browser_dirs: Vec<PathBuf>,
    handle_retry_locally: bool,
) -> AuthRecoveryActionEffect {
    if handle_retry_locally && matches!(action, AuthRecoveryAction::Retry) {
        return AuthRecoveryActionEffect::RetryNow;
    }
    AuthRecoveryActionEffect::EmitRequest(AuthRecoveryRequest {
        tab_id,
        sub_key,
        is_private,
        domain: domain.into(),
        browser_url: browser_url.into(),
        action,
        sandbox_browser_dirs,
    })
}

/// Summary returned by [`apply_auth_recovery_resolved`].
#[derive(Debug, Default, PartialEq, Eq)]
pub struct AuthRecoveryResolvedSummary {
    pub retried_tabs: Vec<TabId>,
    pub updated_feedback: bool,
}

/// Applies a [`PluginEvent::AuthRecoveryResolved`](crate::PluginEvent::AuthRecoveryResolved)
/// notification to `tabs` while strictly enforcing `PrivateTab` isolation:
/// - If `res.tab_id` is `Some(tid)`, only that tab is updated/retried, and its privacy flag is
///   checked against `res.is_private` so a private-tab resolution never leaks into a normal tab
///   (and vice versa).
/// - When `res.imported_count > 0 || res.is_manual_retry`, invokes `on_retry(tab_id, is_private)`
///   after optionally clearing `auth_recovery`.
pub fn apply_auth_recovery_resolved<T>(
    res: &AuthRecoveryResolution,
    tabs: &mut PluginTabStore<T>,
    is_tab_private: impl Fn(TabId) -> bool,
    clear_on_retry: bool,
    mut auth_mut: impl FnMut(&mut T) -> &mut Option<AuthRecoveryState>,
    mut on_retry: impl FnMut(TabId, bool, &mut T),
) -> AuthRecoveryResolvedSummary {
    let mut summary = AuthRecoveryResolvedSummary::default();
    let Some(tab_id) = res.tab_id else {
        return summary;
    };
    let tab_is_private = is_tab_private(tab_id);
    if tab_is_private != res.is_private {
        return summary;
    }
    let Some(sess) = tabs.get_mut(tab_id) else {
        return summary;
    };
    let should_retry = res.imported_count > 0 || res.is_manual_retry;
    if should_retry {
        if clear_on_retry {
            *auth_mut(sess) = None;
        } else if let Some(ar) = auth_mut(sess).as_mut() {
            ar.status_feedback = res.status_feedback.clone();
            summary.updated_feedback = true;
        }
        on_retry(tab_id, tab_is_private, sess);
        summary.retried_tabs.push(tab_id);
    } else if let Some(ref fb) = res.status_feedback
        && let Some(ar) = auth_mut(sess).as_mut()
    {
        ar.status_feedback = Some(fb.clone());
        summary.updated_feedback = true;
    }
    summary
}

/// Applies a plugin-level [`CardLayoutSettingsAction`] override and marks `outcome.save_settings`
/// when any field changed.
pub fn apply_plugin_card_layout_policy<R, M>(
    override_cfg: &mut PluginCardLayoutOverride,
    global: CardLayoutSettings,
    max_width_draft: &mut String,
    action: CardLayoutSettingsAction,
    outcome: &mut PluginOutcome<R, M>,
) -> bool {
    let changed = apply_plugin_card_layout_override_action(
        override_cfg,
        global,
        max_width_draft,
        action,
    );
    if changed {
        outcome.save_settings = true;
    }
    changed
}

/// Applies a plugin-level [`ArchiveSettingsAction`] override and marks `outcome.save_settings`
/// when any field changed.
pub fn apply_plugin_archive_policy<R, M>(
    override_cfg: &mut PluginArchiveOverride,
    drafts: &mut ArchiveSettingsDrafts,
    global: ArchiveSettings,
    action: ArchiveSettingsAction,
    outcome: &mut PluginOutcome<R, M>,
) -> bool {
    let changed = apply_plugin_archive_override_action(override_cfg, drafts, global, action);
    if changed {
        outcome.save_settings = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::AuthRecoveryKind;

    #[derive(Default)]
    struct DummyTab {
        auth: Option<AuthRecoveryState>,
        retried: bool,
    }

    #[test]
    fn auth_recovery_resolved_enforces_private_tab_isolation() {
        let mut tabs = PluginTabStore::new();
        tabs.insert(
            1,
            DummyTab {
                auth: Some(AuthRecoveryState::new(
                    AuthRecoveryKind::CloudflareChallenge,
                    "example.com",
                    "https://example.com",
                )),
                retried: false,
            },
            false,
        );
        tabs.insert(
            2,
            DummyTab {
                auth: Some(AuthRecoveryState::new(
                    AuthRecoveryKind::CloudflareChallenge,
                    "example.com",
                    "https://example.com",
                )),
                retried: false,
            },
            true,
        );

        let is_priv = |tid: TabId| tid == 2;

        // Private resolution targeting normal tab 1 must be ignored (privacy mismatch).
        let mismatched = AuthRecoveryResolution {
            tab_id: Some(1),
            sub_key: None,
            is_private: true,
            imported_count: 2,
            is_manual_retry: false,
            status_feedback: Some("Imported 2".to_string()),
        };
        let sum_bad = apply_auth_recovery_resolved(
            &mismatched,
            &mut tabs,
            is_priv,
            true,
            |t| &mut t.auth,
            |_, _, t| t.retried = true,
        );
        assert!(sum_bad.retried_tabs.is_empty());
        assert!(!tabs.get(1).expect("tab 1").retried);

        // Matching private resolution targeting private tab 2 clears auth and retries.
        let matched = AuthRecoveryResolution {
            tab_id: Some(2),
            sub_key: None,
            is_private: true,
            imported_count: 1,
            is_manual_retry: false,
            status_feedback: Some("Imported 1".to_string()),
        };
        let sum_ok = apply_auth_recovery_resolved(
            &matched,
            &mut tabs,
            is_priv,
            true,
            |t| &mut t.auth,
            |_, _, t| t.retried = true,
        );
        assert_eq!(sum_ok.retried_tabs, vec![2]);
        assert!(tabs.get(2).expect("tab 2").retried);
        assert!(tabs.get(2).expect("tab 2").auth.is_none());
    }

    #[test]
    fn card_layout_and_archive_policy_coordinators_mark_save_settings_on_change() {
        let global_layout = CardLayoutSettings::default();
        let mut layout_override = PluginCardLayoutOverride::default();
        let mut width_draft = String::new();
        let mut outcome: PluginOutcome<(), ()> = PluginOutcome::none();

        let changed = apply_plugin_card_layout_policy(
            &mut layout_override,
            global_layout,
            &mut width_draft,
            CardLayoutSettingsAction::SetInheritGlobal(false),
            &mut outcome,
        );
        assert!(changed);
        assert!(outcome.save_settings);
        assert!(!layout_override.inherit_global);

        let global_archive = ArchiveSettings::default();
        let mut archive_override = PluginArchiveOverride::default();
        let mut drafts = ArchiveSettingsDrafts::from_settings(global_archive);
        let mut archive_outcome: PluginOutcome<(), ()> = PluginOutcome::none();

        let archive_changed = apply_plugin_archive_policy(
            &mut archive_override,
            &mut drafts,
            global_archive,
            ArchiveSettingsAction::SetInheritGlobal(false),
            &mut archive_outcome,
        );
        assert!(archive_changed);
        assert!(archive_outcome.save_settings);
        assert!(!archive_override.inherit_global);
    }
}
