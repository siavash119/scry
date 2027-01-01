//! `egui` [`PluginView`] surface (`ChanEguiView`) for [`ChanCore`], compiled under feature `"egui"`.

pub mod board_view;
pub mod media;
pub mod post_card;
pub mod quick_reply;
pub mod rich_comment;
pub mod screenshot;
pub mod state;
pub mod thread_view;

use std::collections::HashSet;
use std::ops::Range;
use std::time::Instant;

use scry_core::{TabId, TabViewCache};
use scry_egui::{
    AppPalette, EguiPanelMeta, EguiViewContext, IntoRegisteredPlugin, PluginSnapshot, PluginView,
    RegisteredPluginBundle, ScrollIntent, StandardEguiCallbacks, StandardEguiView,
    focus_and_select_all_text_edit, set_active_private_rendering_tab, unfocus_all,
    unimplemented_route_placeholder,
};
use scry_plugin_sdk::{FocusTarget, MediaStore, PluginCore, PluginInputRole, StreamScrollerKind};
use egui::{Id, Ui};

use crate::core::page_spec::{ChanCatalogPageInput, prepare_chan_catalog_view};
use crate::core::screenshot::ChanScreenshotJob;
use crate::core::{CatalogMessage, ChanCore, Message, QUICK_REPLY_PANEL_KEY, TabSession};
use crate::egui_view::state::ChanEguiTabCache;
use crate::egui_view::thread_view::{EguiPostStreamVariant, ui_post_stream};
use crate::model::tab::ChanRoute;

// --- Deterministic Widget ID Helpers for Focus Routing & Headless UI Inspection ---

pub fn egui_post_card_id(tab_id: TabId, post_no: u64) -> Id {
    Id::unique(("chan_egui_post_card", tab_id, post_no))
}

pub fn egui_nested_post_card_id(tab_id: TabId, path: &[u64]) -> Id {
    Id::unique(("chan_egui_nested_post_card", tab_id, path))
}

pub fn egui_post_comment_id(tab_id: TabId, path: &[u64]) -> Id {
    Id::unique(("chan_egui_post_comment", tab_id, path))
}

pub fn egui_post_backlink_id(tab_id: Option<TabId>, path: &[u64], reply_no: u64) -> Id {
    Id::unique(("chan_egui_post_backlink", tab_id, path, reply_no))
}

pub fn egui_post_number_id(tab_id: Option<TabId>, post_no: u64, is_nested: bool) -> Id {
    Id::unique(("chan_egui_post_number", tab_id, post_no, is_nested))
}

pub fn egui_gallery_card_id(tab_id: TabId, post_no: u64) -> Id {
    Id::unique(("chan_egui_gallery_card", tab_id, post_no))
}

pub fn egui_board_thread_card_id(tab_id: TabId, thread_no: u64) -> Id {
    Id::unique(("chan_egui_board_card", tab_id, thread_no))
}

pub fn egui_catalog_card_id(tab_id: TabId, thread_no: u64) -> Id {
    scry_egui::egui_catalog_tile_id(tab_id, thread_no)
}

pub fn egui_archive_card_id(tab_id: TabId, thread_no: u64) -> Id {
    Id::unique(("chan_egui_archive_card", tab_id, thread_no))
}

pub fn egui_filter_input_id(tab_id: TabId) -> Id {
    scry_egui::toolbar_filter_input_id(tab_id)
}

/// Canonical per-tab temporary `egui::Id` slot for `QuoteHoverPreview` hits in `ChanEguiView`.
/// Shared by `thread_view`, `rich_comment`, and `post_card` so all writers/readers hash `TabId`
/// identically.
pub(crate) fn egui_chan_hover_preview_slot_id(tab_id: TabId) -> Id {
    Id::unique(("scry_chan_hover_preview", tab_id))
}

/// Computes the initial `origin_keys` stored on a Chan `egui` `QuoteHoverPreview` hit:
/// - Root cards (`current_path.len() < 2`) stamp their own local post key immediately.
/// - Nested cards (`current_path.len() >= 2`) leave `origin_keys` empty so the enclosing
///   `render_projected_nested_replies` frame stamps full `chan_nested_hover_target_keys` (covering
///   cross-thread keys as well as local keys) when unwinding.
pub(crate) fn egui_chan_hover_origin_keys(current_path: &[u64]) -> Vec<String> {
    if current_path.len() >= 2 {
        Vec::new()
    } else {
        current_path
            .last()
            .map(|&no| vec![crate::core::quote_hover::chan_local_quote_hover_key(no)])
            .unwrap_or_default()
    }
}

/// Canonical per-tab temporary `egui::Id` slot storing the last active `QuoteHoverPreview` target
/// key in `ChanEguiView` so `thread_view` and `post_card` read/write the identical `Id`.
pub(crate) fn egui_chan_last_hover_key_slot_id(tab_id: TabId) -> Id {
    Id::unique(("scry_chan_last_hover_key", tab_id))
}

pub fn egui_plugin_input_id(role: &PluginInputRole) -> Id {
    match role {
        PluginInputRole::ComposerBody => Id::unique("chan_egui_qr_comment_input"),
        PluginInputRole::CaptchaAnswer => Id::unique("chan_egui_qr_captcha_answer_input"),
        PluginInputRole::CaptchaChallenge => Id::unique("chan_egui_qr_captcha_solver_focus"),
        PluginInputRole::ConfirmationSecret => Id::unique("chan_egui_delete_confirm_secret_input"),
        PluginInputRole::Custom(name) => Id::unique(("chan_egui_custom_input", *name)),
    }
}

/// Idiomatic `egui` [`PluginView`] implementation for [`ChanCore`].
#[derive(Default)]
pub struct ChanEguiView {
    tabs: TabViewCache<ChanEguiTabCache>,
    catalog_standard_view: StandardEguiView,
}

impl std::fmt::Debug for ChanEguiView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChanEguiView")
            .field("cached_tabs", &self.tabs.live_len())
            .finish()
    }
}

impl ChanEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the last mounted `VirtualList` item range for `tab_id` (`Thread` or `Container`),
    /// allowing headless tests and benchmarks to verify bounded virtualization.
    pub fn post_stream_mounted_range(&self, tab_id: TabId) -> Option<Range<usize>> {
        self.tabs
            .get(tab_id)
            .map(|c| c.post_stream.last_mounted_range.clone())
    }

    /// Returns `true` if middle-click auto-scroll is currently active on `tab_id`'s post stream.
    pub fn is_post_stream_autoscroll_active(&self, tab_id: TabId) -> bool {
        self.tabs
            .get(tab_id)
            .is_some_and(|c| c.post_stream.autoscroll.is_active())
    }

    /// Returns the `1:1` horizontal media scroller ID bound to active post-stream auto-scroll on `tab_id`, if any.
    pub fn post_stream_autoscroll_hscroll_id(&self, tab_id: TabId) -> Option<u64> {
        self.tabs
            .get(tab_id)
            .and_then(|c| c.post_stream.autoscroll.target_hscroll_id())
    }

    /// Returns the last recorded screen-space media slot rectangle for `(post_no, sub_path)` on `tab_id`.
    pub fn post_stream_media_rect(
        &self,
        tab_id: TabId,
        post_no: u64,
        sub_path: Option<Vec<u64>>,
    ) -> Option<egui::Rect> {
        let key = scry_core::clamp_stream_item_key(post_no);
        self.tabs
            .get(tab_id)?
            .post_stream
            .slot_rects
            .get(&(key, sub_path))
            .and_then(|s| s.media_rect)
    }
}

impl IntoRegisteredPlugin for ChanCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, ChanEguiView::new())
    }
}

impl PluginView<ChanCore> for ChanEguiView {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &ChanCore,
        tab_id: TabId,
        route: &ChanRoute,
        snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(Message),
    ) {
        let tab_cache = self
            .tabs
            .get_or_insert_with(tab_id, ctx.is_private, || ChanEguiTabCache::new(ctx.is_private));
        tab_cache.is_private = ctx.is_private;
        if snap.topology().active_tab != Some(tab_id) {
            tab_cache.cancel_all_autoscrolls();
        }
        if let Some(session) = snap.tab(tab_id) {
            tab_cache.reconcile(session);
        }

        let mut out_messages = Vec::new();
        match route {
            ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            } => {
                let session = snap.tab(tab_id).unwrap_or(&core.default_state);
                let auto_update = session.is_auto_update_enabled(core.settings.auto_update_threads);
                let auto_update_secs = session.remaining_auto_update_secs(
                    core.settings.effective_auto_update_interval_secs(),
                    Instant::now(),
                );
                let unread_count =
                    ChanCore::tab_unread_count(snap.topology(), tab_id).max(session.unread_count());
                let is_dead = ChanCore::is_tab_dead(snap.topology(), tab_id) || session.is_dead();

                ui_post_stream(
                    ui,
                    tab_cache,
                    core,
                    tab_id,
                    EguiPostStreamVariant::Thread {
                        board_code,
                        thread_no: *thread_no,
                        auto_update,
                        auto_update_secs,
                        unread_count,
                        is_dead,
                    },
                    snap,
                    ctx,
                    &mut out_messages,
                );
            }
            ChanRoute::Board {
                board_code, page, ..
            } => {
                board_view::ui_board_view(
                    ui,
                    tab_cache,
                    core,
                    tab_id,
                    route,
                    board_code,
                    *page,
                    snap,
                    ctx,
                    &mut out_messages,
                );
            }
            ChanRoute::Catalog { board_code, .. } => {
                let session = snap.tab(tab_id).unwrap_or(&core.default_state);
                let is_private =
                    ctx.is_private || core.is_tab_private(snap.tabs, snap.topology(), tab_id);
                let prepared = prepare_chan_catalog_view(
                    core,
                    session,
                    ChanCatalogPageInput {
                        tab_id,
                        board_code,
                        is_private,
                        supports_posting: core.route_supports_posting(route),
                        timestamp_display_mode: ctx.timestamp_display_mode,
                        search_highlight_enabled: ctx.search.is_some_and(|s| s.highlight_enabled),
                    },
                );
                let auth_domain = prepared.auth_domain;
                let auth_url = prepared.auth_url;
                let callbacks = StandardEguiCallbacks {
                    on_scroll: Box::new(|tid, w, h, y, _ch| {
                        Message::Catalog(CatalogMessage::Scrolled {
                            tab_id: tid,
                            scroll_y: y,
                            cols: 1,
                            viewport_width: w,
                            viewport_height: h,
                        })
                    }),
                    on_catalog_scroll: Some(Box::new(|tid, y, cols, w, h, _ch| {
                        Message::Catalog(CatalogMessage::Scrolled {
                            tab_id: tid,
                            scroll_y: y,
                            cols,
                            viewport_width: w,
                            viewport_height: h,
                        })
                    })),
                    on_auth_action: Box::new(move |_tid, action| {
                        Message::PostStream(crate::core::PostStreamMessage::AuthRecovery {
                            cross_child_key: None,
                            domain: auth_domain.clone(),
                            browser_url: auth_url.clone(),
                            action,
                        })
                    }),
                    cookie_source: prepared.cookie_source,
                };
                let catalog_msgs = self.catalog_standard_view.show_page(
                    ui,
                    tab_id,
                    is_private,
                    prepared.layout_settings,
                    prepared.page,
                    Some(snap.media),
                    ctx,
                    callbacks,
                );
                out_messages.extend(catalog_msgs);
            }
            ChanRoute::Custom { .. } => {
                let meta = PluginCore::route_meta(core, route);
                unimplemented_route_placeholder(ui, &meta, &ctx.palette);
            }
        }

        for msg in out_messages {
            emit(msg);
        }
    }

    fn supports_custom_container_view(&self, _core: &ChanCore) -> bool {
        true
    }

    fn ui_container(
        &mut self,
        ui: &mut egui::Ui,
        core: &ChanCore,
        container_id: TabId,
        descendants: &[(TabId, ChanRoute)],
        snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(Message),
    ) -> bool {
        let tab_cache = self.tabs.get_or_insert_with(
            container_id,
            ctx.is_private,
            || ChanEguiTabCache::new(ctx.is_private),
        );
        tab_cache.is_private = ctx.is_private;
        if snap.topology().active_tab != Some(container_id) {
            tab_cache.cancel_all_autoscrolls();
        }
        if let Some(session) = snap.tab(container_id) {
            tab_cache.reconcile(session);
        }

        let container_title = snap
            .topology()
            .workspace
            .get_tab(container_id)
            .map(|n| n.title.as_str())
            .unwrap_or("Container");
        let child_thread_count = descendants
            .iter()
            .filter(|(_, r)| matches!(r, ChanRoute::Thread { .. }))
            .count();

        let ctx_clone = ui.ctx().clone();
        set_active_private_rendering_tab(&ctx_clone, ctx.is_private.then_some(container_id));

        let mut out_messages = Vec::new();
        ui_post_stream(
            ui,
            tab_cache,
            core,
            container_id,
            EguiPostStreamVariant::Container {
                container_title,
                child_thread_count,
            },
            snap,
            ctx,
            &mut out_messages,
        );

        set_active_private_rendering_tab(&ctx_clone, None);

        for msg in out_messages {
            emit(msg);
        }
        true
    }

    fn panel_meta(
        &self,
        core: &ChanCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
    ) -> Option<EguiPanelMeta> {
        if panel_key != QUICK_REPLY_PANEL_KEY {
            return None;
        }
        quick_reply::quick_reply_panel_meta(core, snap, target_tab)
    }

    fn ui_panel(
        &mut self,
        ui: &mut egui::Ui,
        core: &ChanCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
        palette: &AppPalette,
        is_detached: bool,
        emit: &mut dyn FnMut(Message),
    ) -> Option<EguiPanelMeta> {
        if panel_key != QUICK_REPLY_PANEL_KEY {
            return None;
        }
        let tid = target_tab?;
        let is_priv = snap.is_tab_private(tid);
        let tab_cache = self
            .tabs
            .get_or_insert_with(tid, is_priv, || ChanEguiTabCache::new(is_priv));
        tab_cache.is_private = is_priv;
        if let Some(session) = snap.tab(tid) {
            tab_cache.reconcile(session);
        }

        let mut out_messages = Vec::new();
        let meta = quick_reply::render_quick_reply_panel(
            ui,
            tab_cache,
            core,
            snap,
            tid,
            is_detached,
            palette,
            &mut out_messages,
        );
        for msg in out_messages {
            emit(msg);
        }
        meta
    }

    fn render_screenshot(&self) -> Option<scry_egui::OffscreenScreenshotRenderer> {
        Some(std::sync::Arc::new(|payload, private_bytes| {
            let Some(job) = payload.downcast_ref::<ChanScreenshotJob>() else {
                return Err("Invalid screenshot payload for ChanEguiView".to_string());
            };
            screenshot::render_chan_screenshot_job_with_private_bytes(job, Some(private_bytes))
        }))
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        if intent.scroller == StreamScrollerKind::Catalog {
            self.catalog_standard_view.on_scroll_intent(intent);
            return;
        }
        let is_priv = self.tabs.is_private(intent.tab_id);
        self.tabs
            .get_or_insert_with(intent.tab_id, is_priv, || ChanEguiTabCache::new(is_priv))
            .on_scroll_intent(intent);
    }

    fn on_focus_target(&mut self, target: &FocusTarget, ctx: &egui::Context) {
        match target {
            FocusTarget::FilterPostsInput(tab_id) => {
                focus_and_select_all_text_edit(ctx, egui_filter_input_id(*tab_id), 4096);
            }
            FocusTarget::PluginInput { role, select_all } => {
                let id = egui_plugin_input_id(role);
                ctx.data_mut(|d| {
                    d.insert_temp(Id::unique(("chan_egui_pending_focus", id)), *select_all);
                });
                if *select_all {
                    focus_and_select_all_text_edit(ctx, id, 65536);
                } else {
                    ctx.memory_mut(|m| m.request_focus(id));
                }
            }
            FocusTarget::Unfocus => {
                unfocus_all(ctx);
            }
        }
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        let was_priv = is_private || self.tabs.is_private(tab_id);
        if let Some(cache) = self.tabs.get_mut(tab_id) {
            cache.cancel_all_autoscrolls();
            if was_priv {
                cache.qr_clipboard_preview_tex = None;
                cache.qr_captcha_textures = None;
            }
        }
        self.tabs.stash(tab_id, was_priv);
        self.catalog_standard_view.on_tab_stashed(tab_id, was_priv);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.tabs.remove(tab_id);
        self.catalog_standard_view.on_tab_closed(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.tabs.reset(tab_id);
        self.catalog_standard_view.on_tab_reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.tabs.prune_closed(retained_ids);
        self.catalog_standard_view.on_prune_closed(retained_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.tabs.purge_all_private();
        self.catalog_standard_view.on_all_private_closed();
    }
}

// --- Toolbar Control Helpers (shared with QuickReply panel & PosterId overlay) ---

pub(crate) fn ui_toolbar_button(ui: &mut Ui, label: &str, palette: &AppPalette) -> egui::Response {
    scry_egui::ui_toolbar_button(ui, label, palette)
}

pub(crate) fn ui_toolbar_toggle_button(
    ui: &mut Ui,
    label: &str,
    active: bool,
    palette: &AppPalette,
) -> egui::Response {
    scry_egui::ui_toolbar_toggle_button(ui, label, active, palette)
}

pub(crate) fn ui_toolbar_disabled_button(ui: &mut Ui, label: &str, palette: &AppPalette) {
    let _ = scry_egui::ui_toolbar_disabled_button(ui, label, palette);
}
