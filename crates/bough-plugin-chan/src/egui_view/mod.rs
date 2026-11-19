//! `egui` [`PluginView`] surface (`ChanEguiView`) for [`ChanCore`], compiled under feature `"egui"`.
//!
//! Ticket `01` mounts `ChanCore` with `unimplemented_route_placeholder` route fallbacks; Ticket `03`
//! expands full Board, Catalog, Thread / Merged Container, Gallery, and Archive reading views here.

use bough_core::TabId;
use bough_egui::{
    EguiViewContext, IntoRegisteredPlugin, PluginSnapshot, PluginView, RegisteredPluginBundle,
    unimplemented_route_placeholder,
};
use bough_runtime::MediaStore;

use crate::core::{ChanCore, TabSession};
use crate::model::tab::ChanRoute;

/// Idiomatic `egui` [`PluginView`] implementation for [`ChanCore`].
#[derive(Debug, Default)]
pub struct ChanEguiView;

impl ChanEguiView {
    pub fn new() -> Self {
        Self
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
        _tab_id: TabId,
        route: &ChanRoute,
        _snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
        ctx: &EguiViewContext<'_>,
        _emit: &mut dyn FnMut(crate::Message),
    ) {
        let meta = bough_runtime::PluginCore::route_meta(core, route);
        unimplemented_route_placeholder(ui, &meta, &ctx.palette);
    }
}
