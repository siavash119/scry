//! `iced` `0.15-dev` [`PluginView<HnCore>`] implementation (`HnIcedView`), delegating all
//! layout, virtualization, `CatalogGrid`, nested reply rails, and offscreen screenshots to
//! [`scry_iced::StandardIcedView`].

use std::collections::HashSet;
use std::sync::{Arc, RwLock};

use iced::widget::{Id, Space, container, text};
use iced::{Element, Task, Widget};
use scry_core::TabId;
use scry_iced::{
    CoreUpdateContext, IntoRegisteredPlugin, MeasuredLayoutCache, OffscreenScreenshotRenderer,
    PageLayout, PluginSnapshot, PluginStateRef, PluginView, PluginViewContext,
    RegisteredPluginBundle, RenderedScreenshot, StandardIcedCallbacks, StandardIcedView, ViewEvent,
    standard_card_id, standard_scroller_id,
};
use scry_plugin_sdk::ScrollIntent;

use crate::core::page_spec::project_hn_page_spec;
use crate::core::{HnCore, HnMessage, HnScreenshotJob, HnTabSession};
use crate::model::route::HnRoute;

#[derive(Debug, Clone)]
pub enum HnIcedViewMsg {
    Noop,
}

#[derive(Default)]
pub struct HnIcedView {
    inner: StandardIcedView,
}

impl HnIcedView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn layout_cache(&self, tab_id: TabId) -> Option<Arc<RwLock<MeasuredLayoutCache>>> {
        self.inner.layout_cache(tab_id)
    }
}

pub fn hn_scroller_id(tab_id: TabId) -> Id {
    standard_scroller_id("hn", tab_id)
}

pub fn hn_card_id(tab_id: TabId, item_key: u64) -> Id {
    standard_card_id("hn", tab_id, item_key)
}

impl PluginView<HnCore> for HnIcedView {
    type ViewMessage = HnIcedViewMsg;

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.inner.sync_scroll_prefs(settings.scroll_prefs());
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
        _core: &HnCore,
        _ctx: CoreUpdateContext,
        _state: PluginStateRef<'_, HnRoute, HnTabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<HnMessage, Self::ViewMessage>> {
        self.inner.execute_scroll_intents("hn", scroll_intents)
    }

    fn view<'a>(
        &'a self,
        core: &'a HnCore,
        tab_id: TabId,
        route: &HnRoute,
        snap: PluginSnapshot<'a, HnRoute, HnTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<HnMessage, Self::ViewMessage>> {
        let p = ctx.palette;
        let Some(sess) = snap.tab(tab_id) else {
            return PageLayout::view(
                Space::new().height(0).boxed(),
                container(text("Loading Hacker News...").size(13).color(p.text_muted))
                    .padding(16)
                    .boxed(),
                &p,
            );
        };
        let is_private = snap.is_tab_private(tab_id);
        let page = project_hn_page_spec(
            core,
            tab_id,
            route,
            sess,
            is_private,
            ctx.timestamp_display_mode,
        );
        let layout_settings = core.settings.effective_card_layout(core.global_card_layout);
        let el = self.inner.view_page(
            tab_id,
            is_private,
            &sess.stream,
            snap.media,
            layout_settings,
            page,
            ctx,
            StandardIcedCallbacks {
                on_scroll: Box::new(|tid, vp_w, vp_h, y, ch| HnMessage::StreamScrolled {
                    tab_id: tid,
                    scroll_y: y,
                    viewport_width: vp_w,
                    viewport_height: vp_h,
                    content_height: ch,
                }),
                on_catalog_scroll: Some(Box::new(|tid, y, cols, vp_w, vp_h, ch| {
                    HnMessage::CatalogScrolled {
                        tab_id: tid,
                        scroll_y: y,
                        cols,
                        viewport_width: vp_w,
                        viewport_height: vp_h,
                        content_height: ch,
                    }
                })),
                on_auth_action: Box::new(|tid, _| HnMessage::RefreshTab(tid)),
                cookie_source: None,
                noop: HnMessage::Noop,
            },
        );
        el.map(ViewEvent::Core).boxed()
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(scry_iced::standard_screenshot_renderer())
    }
}

/// Renders an [`HnScreenshotJob`] to a chrome-free offscreen PNG via `StandardIcedView`.
pub fn render_hn_screenshot_job(job: &HnScreenshotJob) -> Result<RenderedScreenshot, String> {
    scry_iced::render_standard_screenshot_job(
        &job.to_standard_screenshot_job(),
        &scry_plugin_sdk::SharedPrivateBytes::default(),
    )
}

impl IntoRegisteredPlugin for HnCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, HnIcedView::new())
    }
}
