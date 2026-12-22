//! Immediate-mode `PluginView<C>` contract, `EguiViewContext`, `IntoRegisteredPlugin`, and
//! `unimplemented_route_placeholder` for `scry-egui`.

use std::any::Any;
use std::collections::HashSet;
use std::marker::PhantomData;

use scry_core::{ImageScalingMode, KeyModifiers, TabId};
use scry_runtime::{
    FocusTarget, MediaStore, PluginCore, PluginRouteMeta, PluginSnapshot, RenderedScreenshot,
    ScrollIntent, SharedPrivateBytes, TabSearchState,
};
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke, Vec2};

use crate::theme::AppPalette;

/// Read-only shell and theme context passed to [`PluginView::ui`] and [`PluginView::ui_container`].
#[derive(Debug, Clone, Copy)]
pub struct EguiViewContext<'a> {
    pub is_private: bool,
    pub search: Option<&'a TabSearchState>,
    pub hint_mode: Option<&'a scry_core::HintModeState>,
    pub palette: AppPalette,
    pub window_size: Vec2,
    pub sidebar_width: f32,
    pub scale_factor: f32,
    pub post_font_size: u16,
    pub image_scaling_mode: ImageScalingMode,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub scroll: scry_core::ScrollPrefs,
    pub smooth_wheel_scrolling: bool,
    pub smooth_keyboard_scrolling: bool,
    pub quote_hover_preview: bool,
    pub modifiers: KeyModifiers,
}

/// Metadata describing an open `DockablePanel`'s window title, optional header badge pill,
/// minimum dimensions, and optional X11 `WM_CLASS` instance (`res_name`) override when detached.
#[derive(Debug, Clone, PartialEq)]
pub struct EguiPanelMeta {
    pub title: String,
    pub badge_text: Option<String>,
    pub min_width: f32,
    pub min_height: f32,
    pub preferred_docked_height: Option<f32>,
    pub window_instance: Option<String>,
}

impl EguiPanelMeta {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            badge_text: None,
            min_width: 300.0,
            min_height: 180.0,
            preferred_docked_height: None,
            window_instance: None,
        }
    }

    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge_text = Some(badge.into());
        self
    }

    pub fn with_min_size(mut self, min_width: f32, min_height: f32) -> Self {
        self.min_width = min_width;
        self.min_height = min_height;
        self
    }

    pub fn with_preferred_docked_height(mut self, height: f32) -> Self {
        self.preferred_docked_height = Some(height);
        self
    }

    pub fn with_window_instance(mut self, instance: impl Into<String>) -> Self {
        self.window_instance = Some(instance.into());
        self
    }
}

/// Renders a clean themed placeholder card for routes whose [`PluginView`] is not yet implemented.
pub fn unimplemented_route_placeholder(
    ui: &mut egui::Ui,
    meta: &PluginRouteMeta,
    palette: &AppPalette,
) {
    let p = *palette;
    let uri_line = meta
        .canonical_uri
        .as_deref()
        .unwrap_or("unported route")
        .to_string();

    ui.with_layout(Layout::centered_and_justified(egui::Direction::TopDown), |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.25).max(16.0));
            Frame::NONE
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0, p.border_color))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(28, 20))
                .show(ui, |ui| {
                    ui.set_max_width(480.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} {} ({})",
                                meta.icon, meta.default_title, meta.display_type
                            ))
                            .size(15.0)
                            .color(p.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.label(RichText::new(uri_line).size(12.0).color(p.accent));
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Route view not yet ported to this frontend.")
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    });
                });
        });
    });
    let _ = Align::Center;
}

/// Thread-safe offscreen screenshot rasterizer closure executed off the UI thread by `BrowserShell`.
pub type OffscreenScreenshotRenderer = std::sync::Arc<
    dyn Fn(&(dyn Any + Send + Sync), &SharedPrivateBytes) -> Result<RenderedScreenshot, String>
        + Send
        + Sync,
>;

/// Immediate-mode `egui` rendering surface paired with a toolkit-independent [`PluginCore`].
pub trait PluginView<C: PluginCore>: Any + Send + 'static {
    #[allow(clippy::too_many_arguments)]
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &C,
        tab_id: TabId,
        route: &C::Route,
        snap: PluginSnapshot<'_, C::Route, C::TabState, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(C::Message),
    );

    fn supports_custom_container_view(&self, _core: &C) -> bool {
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn ui_container(
        &mut self,
        _ui: &mut egui::Ui,
        _core: &C,
        _container_id: TabId,
        _descendants: &[(TabId, C::Route)],
        _snap: PluginSnapshot<'_, C::Route, C::TabState, MediaStore>,
        _ctx: &EguiViewContext<'_>,
        _emit: &mut dyn FnMut(C::Message),
    ) -> bool {
        false
    }

    fn panel_meta(
        &self,
        _core: &C,
        _panel_key: &str,
        _target_tab: Option<TabId>,
        _snap: PluginSnapshot<'_, C::Route, C::TabState, MediaStore>,
    ) -> Option<EguiPanelMeta> {
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn ui_panel(
        &mut self,
        _ui: &mut egui::Ui,
        _core: &C,
        _panel_key: &str,
        _target_tab: Option<TabId>,
        _snap: PluginSnapshot<'_, C::Route, C::TabState, MediaStore>,
        _palette: &AppPalette,
        _is_detached: bool,
        _emit: &mut dyn FnMut(C::Message),
    ) -> Option<EguiPanelMeta> {
        None
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        None
    }

    fn on_scroll_intent(&mut self, _intent: &ScrollIntent) {}
    fn on_focus_target(&mut self, _target: &FocusTarget, _ctx: &egui::Context) {}
    fn on_tab_stashed(&mut self, _tab_id: TabId, _is_private: bool) {}
    fn on_tab_closed(&mut self, _tab_id: TabId) {}
    fn on_tab_reset(&mut self, _tab_id: TabId) {}
    fn on_prune_closed(&mut self, _retained_ids: &HashSet<TabId>) {}
    fn on_all_private_closed(&mut self) {}
}

/// Default [`PluginView`] rendering [`unimplemented_route_placeholder`] for any [`PluginCore`].
pub struct PlaceholderPluginView<C>(PhantomData<fn() -> C>);

impl<C> Default for PlaceholderPluginView<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C> PlaceholderPluginView<C> {
    pub fn new() -> Self {
        Self(PhantomData)
    }
}

impl<C: PluginCore> PluginView<C> for PlaceholderPluginView<C> {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &C,
        _tab_id: TabId,
        route: &C::Route,
        _snap: PluginSnapshot<'_, C::Route, C::TabState, MediaStore>,
        ctx: &EguiViewContext<'_>,
        _emit: &mut dyn FnMut(C::Message),
    ) {
        let meta = core.route_meta(route);
        unimplemented_route_placeholder(ui, &meta, &ctx.palette);
    }
}

/// Explicit `(PluginCore, PluginView)` pair ready for registration in [`crate::ViewRouter`].
pub struct ViewPlugin<C: PluginCore, V: PluginView<C>> {
    pub core: C,
    pub view: V,
}

impl<C: PluginCore, V: PluginView<C>> ViewPlugin<C, V> {
    pub fn new(core: C, view: V) -> Self {
        Self { core, view }
    }
}
