//! `egui` `0.38` [`PluginView<RedditCore>`] implementation (`RedditEguiView`).
//!
//! Thin adapter over [`scry_egui::StandardEguiView`] consuming
//! [`crate::core::page_spec::project_reddit_page_spec`].

use std::collections::HashSet;
use std::sync::Arc;

use scry_core::TabId;
use scry_egui::{
    CustomColorsExt, EguiViewContext, EguiVirtualStreamState, IntoRegisteredPlugin,
    OffscreenScreenshotRenderer, PluginSnapshot, PluginView, RegisteredPluginBundle,
    RenderedScreenshot, StandardEguiCallbacks, StandardEguiView,
    render_standard_cards_to_screenshot,
};
use scry_runtime::{ScrollIntent, SharedPrivateBytes};

use crate::core::page_spec::{project_reddit_page_spec, project_reddit_screenshot_cards};
use crate::core::{RedditCore, RedditMessage, RedditScreenshotJob, RedditTabSession};
use crate::model::RedditRoute;

#[derive(Default)]
pub struct RedditEguiView {
    inner: StandardEguiView,
}

impl RedditEguiView {
    pub fn new() -> Self {
        Self {
            inner: StandardEguiView::new(),
        }
    }

    pub fn stream_state(&self, tab_id: TabId) -> Option<&EguiVirtualStreamState<String>> {
        self.inner.stream_state(tab_id)
    }
}

impl IntoRegisteredPlugin for RedditCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, RedditEguiView::new())
    }
}

impl PluginView<RedditCore> for RedditEguiView {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &RedditCore,
        tab_id: TabId,
        route: &RedditRoute,
        snap: PluginSnapshot<'_, RedditRoute, RedditTabSession>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(RedditMessage),
    ) {
        let sess = snap.tab(tab_id).unwrap_or(&core.default_session);
        let is_private = snap.is_tab_private(tab_id);
        let search_highlight_on = ctx
            .search
            .is_some_and(|s| s.highlight_enabled && !s.query.trim().is_empty());
        let cmd_held = ui.input(|i| i.modifiers.command);
        let page = project_reddit_page_spec(
            core,
            tab_id,
            route,
            sess,
            is_private,
            search_highlight_on,
            cmd_held,
            ctx.timestamp_display_mode,
        );
        let layout_settings = core.settings.effective_card_layout(core.global_card_layout);
        let cookie_source = Some((
            core.cookies.cookie_import_source(),
            core.cookies.available_import_sources(),
        ));
        let msgs = self.inner.show_page(
            ui,
            tab_id,
            is_private,
            layout_settings,
            page,
            Some(snap.media),
            ctx,
            StandardEguiCallbacks {
                on_scroll: Box::new(|tid, vp_w, vp_h, y| RedditMessage::SyncViewport {
                    tab_id: tid,
                    scroll_y: y,
                    viewport_width: vp_w,
                    viewport_height: vp_h,
                    content_height: 0.0,
                }),
                on_catalog_scroll: Some(Box::new(|tid, y, _cols, vp_w, vp_h| {
                    RedditMessage::SyncViewport {
                        tab_id: tid,
                        scroll_y: y,
                        viewport_width: vp_w,
                        viewport_height: vp_h,
                        content_height: 0.0,
                    }
                })),
                on_auth_action: Box::new(|tid, action| RedditMessage::AuthRecoveryAction {
                    tab_id: tid,
                    action,
                }),
                cookie_source,
            },
        );
        for msg in msgs {
            emit(msg);
        }
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(Arc::new(|payload, private_bytes| {
            let job = payload
                .downcast_ref::<RedditScreenshotJob>()
                .ok_or_else(|| "Invalid RedditScreenshotJob payload".to_string())?;
            render_reddit_screenshot_job(job, private_bytes)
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

/// Renders a toolkit-free [`RedditScreenshotJob`] to a chrome-free PNG offscreen via `scry-egui`'s
/// `wgpu` offscreen rasterizer.
pub fn render_reddit_screenshot_job(
    job: &RedditScreenshotJob,
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    if job.captured_cards.is_empty() {
        return Err("No Reddit items to capture".to_string());
    }
    let palette = job.effective_theme.to_palette();
    let stream_cards =
        project_reddit_screenshot_cards(job.tab_id, &job.captured_cards, &job.tab_state);
    render_standard_cards_to_screenshot(
        "reddit",
        &stream_cards,
        6,
        (job.render_width.round() as u32).clamp(240, 8192),
        job.crop_to_content_width,
        palette,
        job.font_scale.clamp(0.5, 3.0),
        private_bytes.clone(),
    )
}
