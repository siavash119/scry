//! `egui` `0.38` [`PluginView<RssCore>`] implementation (`RssEguiView`).
//!
//! Thin adapter over [`scry_egui::StandardEguiView`] consuming
//! [`crate::core::page_spec::project_rss_page_spec`].

use std::collections::HashSet;
use std::sync::Arc;

use scry_core::{CardWidthMode, StreamCardSpec, TabId, TimestampDisplayMode};
use scry_egui::{
    CustomColorsExt, EguiViewContext, IntoRegisteredPlugin, OffscreenScreenshotRenderer,
    PluginSnapshot, PluginView, RegisteredPluginBundle, RenderedScreenshot, StandardEguiCallbacks,
    StandardEguiView, render_standard_cards_to_screenshot,
};
use scry_runtime::{ScrollIntent, SharedPrivateBytes};

use crate::core::page_spec::{project_rss_entry_card_spec, project_rss_page_spec};
use crate::core::{RssCore, RssMessage, RssScreenshotJob, RssTabSession};
use crate::model::RssRoute;

#[derive(Default)]
pub struct RssEguiView {
    inner: StandardEguiView,
}

impl RssEguiView {
    pub fn new() -> Self {
        Self {
            inner: StandardEguiView::new(),
        }
    }

    pub fn stream_state(&self, tab_id: TabId) -> Option<&scry_egui::EguiVirtualStreamState<String>> {
        self.inner.stream_state(tab_id)
    }
}

impl IntoRegisteredPlugin for RssCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, RssEguiView::new())
    }
}

impl PluginView<RssCore> for RssEguiView {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &RssCore,
        tab_id: TabId,
        route: &RssRoute,
        snap: PluginSnapshot<'_, RssRoute, RssTabSession>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(RssMessage),
    ) {
        let sess = snap.tab(tab_id).unwrap_or(&core.default_session);
        let is_private = snap.is_tab_private(tab_id);
        let search_highlight_on = ctx
            .search
            .is_some_and(|s| s.highlight_enabled && !s.query.trim().is_empty());
        let page = project_rss_page_spec(
            core,
            tab_id,
            route,
            sess,
            is_private,
            search_highlight_on,
            ctx.timestamp_display_mode,
        );
        let layout_settings = core.settings.effective_card_layout(core.global_card_layout);
        let msgs = self.inner.show_page(
            ui,
            tab_id,
            is_private,
            layout_settings,
            page,
            Some(snap.media),
            ctx,
            StandardEguiCallbacks {
                on_scroll: Box::new(|tid, vp_w, vp_h, y| RssMessage::SyncViewport {
                    tab_id: tid,
                    scroll_y: y,
                    viewport_width: vp_w,
                    viewport_height: vp_h,
                    content_height: 0.0,
                }),
                on_catalog_scroll: None,
                on_auth_action: Box::new(|tid, _| RssMessage::RefreshTab(tid)),
                cookie_source: None,
            },
        );
        for msg in msgs {
            emit(msg);
        }
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(Arc::new(|payload, private_bytes| {
            let job = payload
                .downcast_ref::<RssScreenshotJob>()
                .ok_or_else(|| "Invalid RssScreenshotJob payload".to_string())?;
            render_rss_screenshot_job(job, private_bytes)
        }))
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        self.inner.on_scroll_intent(intent);
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        self.inner.on_tab_stashed(tab_id, is_private);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.inner.on_tab_closed(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.inner.on_tab_reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.inner.on_prune_closed(retained_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.inner.on_all_private_closed();
    }
}

/// Renders a toolkit-free [`RssScreenshotJob`] to a chrome-free PNG offscreen via `scry-egui`'s
/// `wgpu` offscreen rasterizer.
pub fn render_rss_screenshot_job(
    job: &RssScreenshotJob,
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    if job.captured_entries.is_empty() {
        return Err("No RSS entries to capture".to_string());
    }
    let palette = job.effective_theme.to_palette();
    let width_mode = if job.full_article {
        CardWidthMode::Expand
    } else {
        job.settings.card_width_mode
    };
    let max_card_w = job.settings.max_card_width;
    let stream_cards: Vec<StreamCardSpec<RssMessage>> = job
        .captured_entries
        .iter()
        .enumerate()
        .map(|(idx, entry)| {
            project_rss_entry_card_spec(
                job.tab_id,
                idx,
                entry,
                &job.tab_state,
                width_mode,
                max_card_w,
                TimestampDisplayMode::SystemTime,
                false,
                false,
                job.full_article,
                true,
            )
        })
        .collect();
    render_standard_cards_to_screenshot(
        "rss",
        &stream_cards,
        0,
        (job.render_width.round() as u32).clamp(240, 8192),
        job.crop_to_content_width,
        palette,
        job.font_scale.clamp(0.5, 3.0),
        private_bytes.clone(),
    )
}
