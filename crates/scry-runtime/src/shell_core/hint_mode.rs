//! Toolkit-independent **`HintMode`** (`Ctrl+Shift+u` / `;`) controller embedded in [`ShellCore`].
//! Collects visible-viewport [`scry_core::HintCandidate`]s from the active plugin tab or
//! `UnifiedFeed`, intercepts single-character keystrokes pre-Stage-1, and executes primary,
//! secondary (`Shift`), background (`Ctrl`), or copy-URL (`Alt`) activations.

use std::time::Duration;

use scry_core::{
    ContainerViewMode, DomainKey, DomainNamedKey, HintActivationKind, HintCandidate,
    HintKeyOutcome, HintModeState, HintTarget, HintTargetAction, KeyPressInput, ShellTabKind,
    TabId, TabToast,
};

use crate::plugin::{ClipboardPayload, CrossUrlMode, CrossUrlRequest};
use crate::route::SYSTEM_PLUGIN_ID;
use crate::router::RuntimeRouter;
use crate::settings_controller::SettingsPluginHost;
use crate::shell_core::{ActiveModal, HostEffects, ShellCore, resolve_target_window};
use crate::workspace::RuntimeWindowId;

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    /// Read-only view of the active `HintMode` state.
    pub fn hint_mode(&self) -> &HintModeState {
        &self.hint_mode
    }

    /// Returns `Some(&HintModeState)` when `HintMode` is currently active in `wid`.
    pub fn hint_mode_for_window(&self, wid: RuntimeWindowId) -> Option<&HintModeState> {
        (self.hint_mode.active && self.active_modal == ActiveModal::HintMode(wid))
            .then_some(&self.hint_mode)
    }

    /// Cancels `HintMode` immediately (used on scroll, tab switch, resize, or view-mode change).
    pub fn cancel_hint_mode(&mut self) {
        let _ = self.close_hint_mode_internal();
    }

    pub(super) fn close_hint_mode_internal(&mut self) -> HostEffects {
        self.hint_mode.cancel();
        if matches!(self.active_modal, ActiveModal::HintMode(_)) {
            self.active_modal = ActiveModal::None;
        }
        HostEffects::none()
    }

    /// Enters `HintMode` for the active tab in `wid`, collecting visible `HintCandidate`s.
    /// If no visible targets exist, emits a `"No visible hints"` toast and does not enter `HintMode`.
    pub fn enter_hint_mode(&mut self, wid: Option<RuntimeWindowId>) -> HostEffects {
        let Some(target_wid) = resolve_target_window(&self.workspace, wid) else {
            return HostEffects::none();
        };
        let mut fx = self.close_active_modal_internal();

        let (active_tab_id, tab_kind, is_private, is_unified_feed, vp_w, vp_h) = {
            let Some(win) = self.workspace.window(target_wid) else {
                return fx;
            };
            let tree = win.tab_tree();
            let Some(tid) = tree.active_tab_id else {
                return fx;
            };
            let Some(node) = tree.nodes.get(&tid) else {
                return fx;
            };
            let is_priv = tree.is_private_window || node.is_private;
            let is_uf = matches!(node.kind, ShellTabKind::Container)
                && node.container_view_mode == ContainerViewMode::UnifiedFeed;
            let sidebar_w = self
                .sidebar_widths
                .get(&target_wid)
                .copied()
                .unwrap_or(self.settings.shell_settings().sidebar_width);
            let win_w = win
                .geometry
                .width
                .max(self.settings.shell_settings().window_width);
            let win_h = win
                .geometry
                .height
                .max(self.settings.shell_settings().window_height);
            let w = (win_w - sidebar_w).max(320.0);
            let h = (win_h - 80.0).max(240.0);
            (tid, node.kind.clone(), is_priv, is_uf, w, h)
        };

        let candidates = match tab_kind {
            ShellTabKind::View(ref route) if route.plugin_id != SYSTEM_PLUGIN_ID => {
                self.router.as_ref().collect_visible_hint_targets(
                    &self.workspace,
                    active_tab_id,
                    route,
                    is_private,
                    vp_w,
                    vp_h,
                    &self.media,
                )
            }
            ShellTabKind::Container if is_unified_feed => {
                self.collect_unified_feed_hint_targets(target_wid, active_tab_id)
            }
            _ => Vec::new(),
        };

        if candidates.is_empty() {
            self.push_tab_toast(
                active_tab_id,
                TabToast::info("No visible hints"),
                Some(Duration::from_secs(2)),
            );
            return fx;
        }

        let alphabet = self.settings.shell_settings().hint_label_alphabet.clone();
        self.hint_mode = HintModeState::enter(Some(active_tab_id), candidates, &alphabet);
        if self.hint_mode.active {
            self.active_modal = ActiveModal::HintMode(target_wid);
        }
        fx.key_consumed = true;
        fx
    }

    fn collect_unified_feed_hint_targets(
        &self,
        wid: RuntimeWindowId,
        container_id: TabId,
    ) -> Vec<HintCandidate> {
        let Some(win) = self.workspace.window(wid) else {
            return Vec::new();
        };
        let items = self.collect_sorted_unified_feed_items(win.tab_tree(), container_id);
        if items.is_empty() {
            return Vec::new();
        }
        let (start_idx, end_idx) = if let Some(uf) = self.unified_feeds.get(container_id) {
            let vp_h = if uf.viewport_height > 120.0 {
                uf.viewport_height
            } else {
                760.0
            };
            let scroll_y = uf.scroll_y.max(0.0);
            let est_h = 148.0f32;
            let start = ((scroll_y / est_h).floor() as usize).min(items.len());
            let visible_count = ((vp_h / est_h).ceil() as usize).saturating_add(2);
            (start, start.saturating_add(visible_count).min(items.len()))
        } else {
            (0, items.len().min(20))
        };

        let mut out = Vec::new();
        for item in &items[start_idx..end_idx.min(items.len())] {
            let key = item.stable_u64_key();
            if !item.target_url.trim().is_empty() {
                out.push(HintCandidate::open_url(
                    format!("uf:target:{key}"),
                    item.target_url.trim(),
                ));
            }
        }
        out
    }

    /// Pre-Stage-1 keystroke handler when `ActiveModal::HintMode` is active in `wid`.
    pub(super) fn handle_hint_mode_key_pressed(
        &mut self,
        wid: Option<RuntimeWindowId>,
        input: &KeyPressInput,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        fx.key_consumed = true;
        match &input.key {
            DomainKey::Named(DomainNamedKey::Escape) => {
                fx.merge(self.close_hint_mode_internal());
                fx
            }
            DomainKey::Named(DomainNamedKey::Backspace) => {
                self.hint_mode.pop_char();
                fx
            }
            // Bare modifier key presses (Shift, Ctrl, Alt, Super) must not cancel HintMode so the
            // user can hold a modifier before pressing the final hint character.
            DomainKey::Named(DomainNamedKey::Other) | DomainKey::Unidentified => fx,
            DomainKey::Character(s) => {
                let mut chars = s.chars();
                let Some(ch) = chars.next() else {
                    return fx;
                };
                if chars.next().is_some() {
                    fx.merge(self.close_hint_mode_internal());
                    return fx;
                }
                let mods = input.modifiers();
                let kind = if mods.alt {
                    HintActivationKind::CopyUrl
                } else if mods.ctrl {
                    HintActivationKind::Background
                } else if mods.shift {
                    HintActivationKind::Secondary
                } else {
                    HintActivationKind::Primary
                };
                match self.hint_mode.push_char(ch, kind) {
                    HintKeyOutcome::PrefixMatched => fx,
                    HintKeyOutcome::Cancelled => {
                        fx.merge(self.close_hint_mode_internal());
                        fx
                    }
                    HintKeyOutcome::Matched { target, kind } => {
                        if matches!(self.active_modal, ActiveModal::HintMode(_)) {
                            self.active_modal = ActiveModal::None;
                        }
                        fx.merge(self.execute_hint_target(wid, target, kind));
                        fx
                    }
                }
            }
            _ => {
                fx.merge(self.close_hint_mode_internal());
                fx
            }
        }
    }

    fn execute_hint_target(
        &mut self,
        wid: Option<RuntimeWindowId>,
        target: HintTarget,
        kind: HintActivationKind,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        let active_tab_info = resolve_target_window(&self.workspace, wid).and_then(|w| {
            let win = self.workspace.window(w)?;
            let tree = win.tab_tree();
            let tid = tree.active_tab_id?;
            let node = tree.nodes.get(&tid)?;
            let is_priv = tree.is_private_window || node.is_private;
            Some((w, tid, node.kind.clone(), is_priv))
        });

        if kind == HintActivationKind::CopyUrl {
            if let Some(url) = target.action.copyable_url() {
                fx.clipboard_writes
                    .push(ClipboardPayload::Text(url.to_string()));
                if let Some((_, tid, _, _)) = active_tab_info {
                    self.push_tab_toast(
                        tid,
                        TabToast::success("Copied URL"),
                        Some(Duration::from_secs(2)),
                    );
                }
            } else if let Some((_, tid, _, _)) = active_tab_info {
                self.push_tab_toast(
                    tid,
                    TabToast::info("No URL to copy"),
                    Some(Duration::from_secs(2)),
                );
            }
            return fx;
        }

        match target.action {
            HintTargetAction::OpenUrl { url } => {
                let (source_tab, is_private) = active_tab_info
                    .map(|(_, tid, _, is_priv)| (Some(tid), is_priv))
                    .unwrap_or((None, false));
                let mode = match kind {
                    HintActivationKind::Primary => {
                        if is_private {
                            CrossUrlMode::OpenPrivateChild
                        } else {
                            CrossUrlMode::OpenChild
                        }
                    }
                    HintActivationKind::Secondary => CrossUrlMode::ForceExternal,
                    HintActivationKind::Background => {
                        if is_private {
                            CrossUrlMode::OpenPrivateChildBackground
                        } else {
                            CrossUrlMode::OpenChildBackground
                        }
                    }
                    HintActivationKind::CopyUrl => CrossUrlMode::OpenChild,
                };
                fx.merge(self.handle_cross_url_internal(CrossUrlRequest {
                    source_tab,
                    url,
                    mode,
                }));
            }
            HintTargetAction::PluginAction {
                plugin_id,
                tab_id,
                target_id,
                ..
            } => {
                let route_and_priv = active_tab_info
                    .as_ref()
                    .and_then(|(_, _, k, is_priv)| match k {
                        ShellTabKind::View(r) => Some((r.clone(), *is_priv)),
                        _ => None,
                    });
                if let Some((route, is_private)) = route_and_priv {
                    let outcome = self.router.as_mut().activate_hint_target(
                        &self.workspace,
                        tab_id,
                        &route,
                        is_private,
                        &target_id,
                        kind,
                        &mut self.media,
                    );
                    fx.merge(self.apply_plugin_outcome(Some(plugin_id.as_str()), outcome));
                }
            }
        }
        fx
    }
}
