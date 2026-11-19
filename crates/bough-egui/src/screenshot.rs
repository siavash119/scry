//! Offscreen `wgpu` screenshot rasterizer hook (Ticket `01` stub -> implemented in Ticket `05`).

use bough_runtime::{RenderedScreenshot, SharedPrivateBytes};

/// Renders an unvirtualized `egui` UI closure onto an offscreen texture and encodes PNG/RGBA bytes.
pub fn render_egui_offscreen_to_png(
    _width: u32,
    _height: u32,
    _pixels_per_point: f32,
    _clear_color: egui::Color32,
    _private_bytes: SharedPrivateBytes,
    _crop_to_content_width: bool,
    _ui_fn: impl FnMut(&mut egui::Ui),
) -> Result<RenderedScreenshot, String> {
    Err("Offscreen wgpu screenshot rasterizer not yet implemented".to_string())
}
