//! `iced` `0.15-dev` [`PluginView<RssCore>`] implementation (`RssIcedView`).
//!
//! Thin adapter over [`scry_iced::StandardIcedView`] consuming
//! [`crate::core::page_spec::project_rss_page_spec`].

use std::collections::HashSet;
use std::sync::{Arc, RwLock};

use iced::widget::Id;
use iced::{Element, Task, Widget};
use scry_core::{CardWidthMode, StreamCardSpec, TabId, TimestampDisplayMode};
use scry_iced::{
    CoreUpdateContext, CustomColorsExt, IntoRegisteredPlugin, MeasuredLayoutCache,
    OffscreenScreenshotRenderer, PluginSnapshot, PluginStateRef, PluginView, PluginViewContext,
    RegisteredPluginBundle, RenderedScreenshot, SharedPrivateBytes, StandardIcedCallbacks,
    StandardIcedView, ViewEvent, render_standard_cards_to_screenshot_with_media, standard_card_id,
    standard_scroller_id,
};
use scry_runtime::ScrollIntent;

use crate::core::page_spec::{project_rss_entry_card_spec, project_rss_page_spec};
use crate::core::{RssCore, RssMessage, RssScreenshotJob, RssTabSession};
use crate::model::RssRoute;

#[derive(Debug, Clone)]
pub enum RssIcedViewMsg {
    Noop,
}

#[derive(Default)]
pub struct RssIcedView {
    inner: StandardIcedView,
}

impl RssIcedView {
    pub fn new() -> Self {
        Self {
            inner: StandardIcedView::new(),
        }
    }

    /// Returns the per-tab [`MeasuredLayoutCache`] if this tab has been viewed.
    pub fn layout_cache(&self, tab_id: TabId) -> Option<Arc<RwLock<MeasuredLayoutCache>>> {
        self.inner.layout_cache(tab_id)
    }
}

pub fn rss_scroller_id(tab_id: TabId) -> Id {
    standard_scroller_id("rss", tab_id)
}

pub fn rss_card_id(tab_id: TabId, item_key: u64) -> Id {
    standard_card_id("rss", tab_id, item_key)
}

impl IntoRegisteredPlugin for RssCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, RssIcedView::new())
    }
}

impl PluginView<RssCore> for RssIcedView {
    type ViewMessage = RssIcedViewMsg;

    fn view<'a>(
        &'a self,
        core: &'a RssCore,
        tab_id: TabId,
        route: &RssRoute,
        snap: PluginSnapshot<'a, RssRoute, RssTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<RssMessage, Self::ViewMessage>> {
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
        self.inner
            .view_page(
                tab_id,
                is_private,
                &sess.stream,
                snap.media,
                layout_settings,
                page,
                ctx,
                StandardIcedCallbacks {
                    on_scroll: Box::new(|tid, vp_w, vp_h, y| RssMessage::SyncViewport {
                        tab_id: tid,
                        scroll_y: y,
                        viewport_width: vp_w,
                        viewport_height: vp_h,
                        content_height: 0.0,
                    }),
                    on_catalog_scroll: None,
                    on_auth_action: Box::new(|tid, _| RssMessage::RefreshTab(tid)),
                    noop: RssMessage::RefreshTab(tab_id),
                    cookie_source: None,
                },
            )
            .map(ViewEvent::Core)
            .boxed()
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

    fn on_prune_closed(&mut self, retained_live_or_closed_ids: &HashSet<TabId>) {
        self.inner.on_prune_closed(retained_live_or_closed_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.inner.on_all_private_closed();
    }

    fn on_core_outcome(
        &mut self,
        _core: &RssCore,
        _ctx: CoreUpdateContext,
        _state: PluginStateRef<'_, RssRoute, RssTabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<RssMessage, Self::ViewMessage>> {
        self.inner.execute_scroll_intents("rss", scroll_intents)
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(Arc::new(|payload, private_bytes, _fallback_palette| {
            let job = payload
                .downcast_ref::<RssScreenshotJob>()
                .ok_or_else(|| "Invalid RssScreenshotJob payload".to_string())?;
            render_rss_screenshot_job(job, private_bytes)
        }))
    }
}

/// Renders a toolkit-free [`RssScreenshotJob`] to a chrome-free PNG offscreen via `vello-cpu`.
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
    render_standard_cards_to_screenshot_with_media(
        "rss",
        &stream_cards,
        0,
        width_mode,
        max_card_w as f32,
        job.render_width.max(240.0),
        job.crop_to_content_width,
        palette,
        job.font_scale.clamp(0.5, 3.0),
        private_bytes,
    )
}
