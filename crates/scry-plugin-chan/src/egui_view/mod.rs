//! `egui` [`PluginView`] surface (`ChanEguiView`) for [`ChanCore`], compiled under feature `"egui"`.

pub mod archive_view;
pub mod board_view;
pub mod catalog_view;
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
    RegisteredPluginBundle, ScrollIntent, focus_and_select_all_text_edit,
    set_active_private_rendering_tab, unfocus_all, unimplemented_route_placeholder,
};
use scry_runtime::{FocusTarget, MediaStore, PluginCore, PluginInputRole};
use egui::{
    Align, CornerRadius, Frame, Id, Layout, Margin, RichText, Stroke, TextEdit, Ui,
};

use crate::core::screenshot::ChanScreenshotJob;
use crate::core::{ChanCore, Message, QUICK_REPLY_PANEL_KEY, TabSession};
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
    Id::unique(("chan_egui_catalog_card", tab_id, thread_no))
}

pub fn egui_archive_card_id(tab_id: TabId, thread_no: u64) -> Id {
    Id::unique(("chan_egui_archive_card", tab_id, thread_no))
}

pub fn egui_filter_input_id(tab_id: TabId) -> Id {
    Id::unique(("chan_egui_filter_input", tab_id))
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

// --- Shared ChanEguiView Top Toolbar Primitives ---

const TOOLBAR_RIGHT_RECORDING_ID: &str = "chan_egui_toolbar_recording_right_widths";

fn record_toolbar_item_width(ui: &Ui, width: f32) {
    let rec_id = Id::unique(TOOLBAR_RIGHT_RECORDING_ID);
    ui.ctx().data_mut(|d| {
        if let Some(vec) = d.get_temp_mut_or_default::<Option<Vec<f32>>>(rec_id).as_mut() {
            vec.push(width);
        }
    });
}

/// Responsive wrapping toolbar matching `scry-iced`'s `ResponsiveToolbarRow`:
/// lays out `render_left` followed by `render_right` in natural left-to-right visual order,
/// right-aligns the prefix of `render_right` controls that fit alongside `render_left` on the
/// top row, and wraps rightmost controls onto subsequent rows only when space runs out.
pub(crate) fn ui_chan_toolbar<T>(
    ui: &mut Ui,
    palette: &AppPalette,
    state: &mut T,
    render_left: impl FnOnce(&mut Ui, &mut T),
    render_right: impl FnOnce(&mut Ui, &mut T),
) {
    let p = *palette;
    let widths_id = ui.make_persistent_id("chan_toolbar_right_widths");
    let rec_id = Id::unique(TOOLBAR_RIGHT_RECORDING_ID);
    Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            ui.set_min_width(ui.available_width().max(200.0));
            let total_w = ui.available_width();
            let top_left = ui.cursor().min;
            let spacing_x = 6.0_f32;
            let spacing_y = 4.0_f32;

            let mut row_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        top_left,
                        egui::vec2(total_w, 26.0),
                    ))
                    .layout(Layout::left_to_right(Align::Center).with_main_wrap(true)),
            );
            row_ui.spacing_mut().item_spacing = egui::vec2(spacing_x, spacing_y);

            row_ui.ctx().data_mut(|d| {
                d.insert_temp::<Option<Vec<f32>>>(rec_id, None);
            });
            render_left(&mut row_ui, state);

            let after_left_x = row_ui.cursor().min.x;
            let avail_rem = (top_left.x + total_w - after_left_x).max(0.0);
            let cached_right_widths = row_ui
                .ctx()
                .data(|d| d.get_temp::<Vec<f32>>(widths_id));

            if let Some(widths) = &cached_right_widths {
                let mut fit_used = 0.0_f32;
                let mut fit_count = 0_usize;
                for &w in widths {
                    let needed = if fit_count == 0 { w } else { spacing_x + w };
                    if fit_used + needed + 1.0 <= avail_rem {
                        fit_used += needed;
                        fit_count += 1;
                    } else {
                        break;
                    }
                }
                if fit_count > 0 {
                    let slack = (avail_rem - fit_used - 1.0).floor().max(0.0);
                    if slack > 0.0 {
                        row_ui.add_space(slack);
                    }
                }
            }

            row_ui.ctx().data_mut(|d| {
                d.insert_temp::<Option<Vec<f32>>>(rec_id, Some(Vec::new()));
            });
            render_right(&mut row_ui, state);

            let recorded = row_ui
                .ctx()
                .data_mut(|d| {
                    d.get_temp_mut_or_default::<Option<Vec<f32>>>(rec_id)
                        .take()
                })
                .unwrap_or_default();

            let widths_changed = match &cached_right_widths {
                None => !recorded.is_empty(),
                Some(prev) => {
                    prev.len() != recorded.len()
                        || prev
                            .iter()
                            .zip(&recorded)
                            .any(|(a, b)| (a - b).abs() > 1.0)
                }
            };
            if widths_changed {
                row_ui.ctx().data_mut(|d| d.insert_temp(widths_id, recorded));
                row_ui.ctx().request_discard("chan toolbar right widths updated");
            }

            let row_rect = row_ui.min_rect();
            let bottom_y = row_rect.max.y.max(top_left.y + 26.0);
            let used_h = (bottom_y - top_left.y).max(26.0);
            ui.advance_cursor_after_rect(egui::Rect::from_min_size(
                top_left,
                egui::vec2(total_w, used_h),
            ));
        });
}

/// Idiomatic `egui` [`PluginView`] implementation for [`ChanCore`].
#[derive(Default)]
pub struct ChanEguiView {
    tabs: TabViewCache<ChanEguiTabCache>,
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

    /// Returns the last mounted `VirtualList` item range for `tab_id` (`Archive` Explorer).
    pub fn archive_mounted_range(&self, tab_id: TabId) -> Option<Range<usize>> {
        self.tabs
            .get(tab_id)
            .map(|c| c.archive_stream.last_mounted_range.clone())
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
                catalog_view::ui_catalog_view(
                    ui,
                    tab_cache,
                    core,
                    tab_id,
                    route,
                    board_code,
                    snap,
                    ctx,
                    &mut out_messages,
                );
            }
            ChanRoute::Archive { board_code, site } => {
                archive_view::ui_archive_view(
                    ui,
                    tab_cache,
                    core,
                    tab_id,
                    route,
                    site.as_deref(),
                    board_code.as_deref(),
                    snap,
                    ctx,
                    &mut out_messages,
                );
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
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.tabs.remove(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.tabs.reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.tabs.prune_closed(retained_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.tabs.purge_all_private();
    }
}

// --- Toolbar Control Helpers ---

pub(crate) fn ui_toolbar_pill(ui: &mut Ui, text: &str, palette: &AppPalette) {
    let p = *palette;
    let (_, _, small_pt, _) = scry_egui::ui_chrome_font_sizes(ui);
    let resp = scry_egui::universal_card_colored_pill(
        ui,
        text,
        small_pt,
        egui::vec2(8.0, 3.0),
        8,
        p.bg_input,
        Stroke::new(1.0, p.border_subtle),
        p.text_secondary,
    );
    record_toolbar_item_width(ui, resp.rect.width());
}

pub(crate) fn ui_toolbar_button(ui: &mut Ui, label: &str, palette: &AppPalette) -> egui::Response {
    let p = *palette;
    let (_, ctrl_pt, _, _) = scry_egui::ui_chrome_font_sizes(ui);
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(p.text_primary))
        .wrap_mode(egui::TextWrapMode::Extend)
        .fill(p.bg_input)
        .stroke(Stroke::new(1.0, p.border_color))
        .corner_radius(CornerRadius::same(4));
    let resp = ui.add(btn);
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

pub(crate) fn ui_toolbar_toggle_button(
    ui: &mut Ui,
    label: &str,
    active: bool,
    palette: &AppPalette,
) -> egui::Response {
    let p = *palette;
    let (_, ctrl_pt, _, _) = scry_egui::ui_chrome_font_sizes(ui);
    let (fill, fg, border) = if active {
        (p.accent, scry_egui::contrast_text_on_color(&p, p.accent), p.accent)
    } else {
        (p.bg_input, p.text_secondary, p.border_color)
    };
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(fg))
        .wrap_mode(egui::TextWrapMode::Extend)
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(4));
    let resp = ui.add(btn);
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

pub(crate) fn ui_toolbar_disabled_button(ui: &mut Ui, label: &str, palette: &AppPalette) {
    let p = *palette;
    let (_, ctrl_pt, _, _) = scry_egui::ui_chrome_font_sizes(ui);
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(p.text_muted))
        .wrap_mode(egui::TextWrapMode::Extend)
        .fill(p.bg_card_alt)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(4));
    let resp = ui.add_enabled(false, btn);
    record_toolbar_item_width(ui, resp.rect.width());
}

pub(crate) fn ui_toolbar_refresh_button(
    ui: &mut Ui,
    wave: scry_core::RefreshWave,
    palette: &AppPalette,
) -> egui::Response {
    let resp = scry_egui::ui_toolbar_refresh_button(ui, wave, palette);
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

pub(crate) fn ui_toolbar_filter_input(
    ui: &mut Ui,
    tab_id: TabId,
    current_filter: &str,
    palette: &AppPalette,
) -> Option<String> {
    let p = *palette;
    let mut val = current_filter.to_string();
    let resp = ui.add(
        TextEdit::singleline(&mut val)
            .id(egui_filter_input_id(tab_id))
            .hint_text("Filter")
            .desired_width(130.0)
            .text_color(p.text_primary),
    );
    record_toolbar_item_width(ui, resp.rect.width());
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) && !val.is_empty() {
        return Some(String::new());
    }
    (val != current_filter).then_some(val)
}
