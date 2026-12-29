//! `iced` `0.15-dev` [`PluginView<RedditCore>`] implementation (`RedditIcedView`).
//!
//! Thin adapter over [`scry_iced::StandardIcedView`] consuming
//! [`crate::core::page_spec::project_reddit_page_spec`].

use std::collections::HashSet;
use std::sync::{Arc, RwLock};

use iced::widget::Id;
use iced::{Element, Task, Widget};
use scry_core::TabId;
use scry_iced::{
    CoreUpdateContext, IntoRegisteredPlugin, MeasuredLayoutCache, OffscreenScreenshotRenderer,
    PluginSnapshot, PluginStateRef, PluginView, PluginViewContext, RegisteredPluginBundle,
    RenderedScreenshot, SharedPrivateBytes, StandardIcedCallbacks, StandardIcedView, ViewEvent,
    standard_card_id, standard_scroller_id,
};
use scry_plugin_sdk::ScrollIntent;

use crate::core::page_spec::project_reddit_page_spec;
use crate::core::{RedditCore, RedditMessage, RedditScreenshotJob, RedditTabSession};
use crate::model::RedditRoute;

#[derive(Debug, Clone)]
pub enum RedditIcedViewMsg {
    Noop,
}

#[derive(Default)]
pub struct RedditIcedView {
    inner: StandardIcedView,
}

impl RedditIcedView {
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

pub fn reddit_scroller_id(tab_id: TabId) -> Id {
    standard_scroller_id("reddit", tab_id)
}

pub fn reddit_card_id(tab_id: TabId, item_key: u64) -> Id {
    standard_card_id("reddit", tab_id, item_key)
}

impl IntoRegisteredPlugin for RedditCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, RedditIcedView::new())
    }
}

impl PluginView<RedditCore> for RedditIcedView {
    type ViewMessage = RedditIcedViewMsg;

    fn view<'a>(
        &'a self,
        core: &'a RedditCore,
        tab_id: TabId,
        route: &RedditRoute,
        snap: PluginSnapshot<'a, RedditRoute, RedditTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<RedditMessage, Self::ViewMessage>> {
        let sess = snap.tab(tab_id).unwrap_or(&core.default_session);
        let is_private = snap.is_tab_private(tab_id);
        let search_highlight_on = ctx
            .search
            .is_some_and(|s| s.highlight_enabled && !s.query.trim().is_empty());
        let cmd_held = ctx.modifiers.command();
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
                    on_scroll: Box::new(|tid, vp_w, vp_h, y, ch| RedditMessage::SyncViewport {
                        tab_id: tid,
                        scroll_y: y,
                        viewport_width: vp_w,
                        viewport_height: vp_h,
                        content_height: ch,
                    }),
                    on_catalog_scroll: Some(Box::new(|tid, y, _cols, vp_w, vp_h, ch| {
                        RedditMessage::SyncViewport {
                            tab_id: tid,
                            scroll_y: y,
                            viewport_width: vp_w,
                            viewport_height: vp_h,
                            content_height: ch,
                        }
                    })),
                    on_auth_action: Box::new(|tid, action| RedditMessage::AuthRecoveryAction {
                        tab_id: tid,
                        action,
                    }),
                    noop: RedditMessage::Noop,
                    cookie_source,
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
        _core: &RedditCore,
        _ctx: CoreUpdateContext,
        _state: PluginStateRef<'_, RedditRoute, RedditTabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<RedditMessage, Self::ViewMessage>> {
        self.inner.execute_scroll_intents("reddit", scroll_intents)
    }

    fn visual_subscription(
        &self,
        core: &RedditCore,
        snap: PluginSnapshot<'_, RedditRoute, RedditTabSession>,
    ) -> iced::Subscription<ViewEvent<RedditMessage, Self::ViewMessage>> {
        let has_expanded_gifs = snap
            .tabs
            .iter_live()
            .any(|(_, sess)| sess.has_expanded_gif(&core.settings));
        if has_expanded_gifs {
            iced::time::every(std::time::Duration::from_millis(40))
                .map(|_| ViewEvent::View(RedditIcedViewMsg::Noop))
        } else {
            iced::Subscription::none()
        }
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(scry_iced::standard_screenshot_renderer())
    }
}

/// Renders a toolkit-free [`RedditScreenshotJob`] to a chrome-free PNG offscreen via `vello-cpu`.
pub fn render_reddit_screenshot_job(
    job: &RedditScreenshotJob,
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    if job.captured_cards.is_empty() {
        return Err("No Reddit items to capture".to_string());
    }
    scry_iced::render_standard_screenshot_job(&job.to_standard_screenshot_job(), private_bytes)
}
