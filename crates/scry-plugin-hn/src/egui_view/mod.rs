//! `egui` `0.38` [`PluginView<HnCore>`] implementation (`HnEguiView`), delegating all
//! layout, virtualization, `CatalogGrid`, nested reply rails, and offscreen screenshots to
//! [`scry_egui::StandardEguiView`].

use std::collections::HashSet;
use std::sync::Arc;

use egui::RichText;
use scry_core::{StreamCardSpec, TabId};
use scry_egui::{
    CustomColorsExt, EguiViewContext, IntoRegisteredPlugin, OffscreenScreenshotRenderer,
    PluginSnapshot, PluginView, RegisteredPluginBundle, RenderedScreenshot, StandardEguiCallbacks,
    StandardEguiView, render_standard_cards_to_screenshot,
};
use scry_runtime::{ScrollIntent, SharedPrivateBytes};

use crate::core::page_spec::{hn_card_to_stream_card, project_hn_page_spec};
use crate::core::{HnCore, HnMessage, HnScreenshotJob, HnTabSession};
use crate::model::route::HnRoute;

#[derive(Default)]
pub struct HnEguiView {
    inner: StandardEguiView,
}

impl HnEguiView {
    pub fn new() -> Self {
        Self::default()
    }
}

impl IntoRegisteredPlugin for HnCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, HnEguiView::new())
    }
}

impl PluginView<HnCore> for HnEguiView {
    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        self.inner.on_tab_stashed(tab_id, is_private);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.inner.on_tab_closed(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.inner.on_tab_reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_live_or_closed_ids: &HashSet<TabId>) {
        self.inner.on_prune_closed(retained_live_or_closed_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.inner.on_all_private_closed();
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        self.inner.on_scroll_intent(intent);
    }

    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &HnCore,
        tab_id: TabId,
        route: &HnRoute,
        snap: PluginSnapshot<'_, HnRoute, HnTabSession, scry_runtime::MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(HnMessage),
    ) {
        let p = ctx.palette;
        let Some(sess) = snap.tab(tab_id) else {
            ui.label(RichText::new("Loading Hacker News...").color(p.text_muted));
            return;
        };
        let page = project_hn_page_spec(core, tab_id, route, sess, ctx.timestamp_display_mode);
        let layout_settings = core.settings.effective_card_layout(core.global_card_layout);
        let is_private = snap.is_tab_private(tab_id);
        let msgs = self.inner.show_page(
            ui,
            tab_id,
            is_private,
            layout_settings,
            page,
            Some(snap.media),
            ctx,
            StandardEguiCallbacks {
                on_scroll: Box::new(|tid, vp_w, vp_h, y| HnMessage::StreamScrolled {
                    tab_id: tid,
                    scroll_y: y,
                    viewport_width: vp_w,
                    viewport_height: vp_h,
                    content_height: 0.0,
                }),
                on_catalog_scroll: Some(Box::new(|tid, y, cols, vp_w, vp_h| {
                    HnMessage::CatalogScrolled {
                        tab_id: tid,
                        scroll_y: y,
                        cols,
                        viewport_width: vp_w,
                        viewport_height: vp_h,
                    }
                })),
                on_auth_action: Box::new(|tid, _| HnMessage::RefreshTab(tid)),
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
                .downcast_ref::<HnScreenshotJob>()
                .ok_or_else(|| "Invalid HnScreenshotJob payload".to_string())?;
            render_hn_screenshot_job_with_private(job, private_bytes.clone())
        }))
    }
}

/// Renders an [`HnScreenshotJob`] to a chrome-free offscreen PNG via `StandardEguiView`.
pub fn render_hn_screenshot_job(job: &HnScreenshotJob) -> Result<RenderedScreenshot, String> {
    render_hn_screenshot_job_with_private(job, SharedPrivateBytes::default())
}

fn render_hn_screenshot_job_with_private(
    job: &HnScreenshotJob,
    private_bytes: SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    let p = job.effective_theme.to_palette();
    let stream_cards: Vec<StreamCardSpec<HnMessage>> = job
        .captured_cards
        .iter()
        .enumerate()
        .map(|(i, spec)| hn_card_to_stream_card(spec, job.tab_id, i, false, false, false))
        .collect();
    render_standard_cards_to_screenshot(
        "hn",
        &stream_cards,
        job.settings.max_comment_indent_depth,
        job.render_width.round().max(320.0) as u32,
        job.crop_to_content_width,
        p,
        job.font_scale,
        private_bytes,
    )
}
