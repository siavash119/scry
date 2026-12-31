//! Offscreen `wgpu` screenshot rasterizer (`scry-egui` `wgpu` feature) with multi-pass
//! local/`private://` image upload warmup and vertical tile stitching.

use scry_runtime::{RenderedScreenshot, SharedPrivateBytes};

use crate::theme::AppPalette;

/// Options controlling headless offscreen `egui` rasterization.
#[derive(Debug, Clone)]
pub struct OffscreenRenderOptions {
    pub width: u32,
    pub max_height: u32,
    pub pixels_per_point: f32,
    pub clear_color: egui::Color32,
    pub palette: Option<AppPalette>,
    pub crop_to_content_width: bool,
    pub max_tile_height_override: Option<u32>,
}

impl OffscreenRenderOptions {
    pub fn new(width: u32, clear_color: egui::Color32) -> Self {
        Self {
            width: width.clamp(1, 8192),
            max_height: 65_535,
            pixels_per_point: 1.0,
            clear_color,
            palette: None,
            crop_to_content_width: false,
            max_tile_height_override: None,
        }
    }
}

/// Capability diagnostic returned when offscreen screenshot capture is invoked on a `glow`-only
/// build of `scry-egui` compiled without `feature = "wgpu"`.
pub const NO_WGPU_SCREENSHOT_ERROR: &str = "Offscreen egui screenshot capture requires Cargo feature `wgpu` on `scry-egui` (current build is `glow`-only without `wgpu`)";

#[cfg(feature = "wgpu")]
#[derive(Default)]
struct OffscreenDiskBytesLoader {
    cache: std::sync::RwLock<std::collections::HashMap<String, std::sync::Arc<[u8]>>>,
}

#[cfg(feature = "wgpu")]
impl egui::load::BytesLoader for OffscreenDiskBytesLoader {
    fn id(&self) -> &str {
        egui::generate_loader_id!(OffscreenDiskBytesLoader)
    }

    fn load(&self, _ctx: &egui::Context, uri: &str) -> egui::load::BytesLoadResult {
        let Some(path_str) = crate::media::file_uri_to_path_str(uri) else {
            return Err(egui::load::LoadError::NotSupported);
        };
        if let Ok(guard) = self.cache.read()
            && let Some(existing) = guard.get(path_str)
        {
            return Ok(egui::load::BytesPoll::Ready {
                size: None,
                bytes: egui::load::Bytes::Shared(std::sync::Arc::clone(existing)),
                mime: None,
            });
        }
        let raw = std::fs::read(path_str)
            .map_err(|e| egui::load::LoadError::Loading(format!("failed reading {path_str}: {e}")))?;
        let shared: std::sync::Arc<[u8]> = std::sync::Arc::from(raw.into_boxed_slice());
        if let Ok(mut guard) = self.cache.write() {
            guard.insert(path_str.to_string(), std::sync::Arc::clone(&shared));
        }
        Ok(egui::load::BytesPoll::Ready {
            size: None,
            bytes: egui::load::Bytes::Shared(shared),
            mime: None,
        })
    }

    fn forget(&self, uri: &str) {
        if let Some(path_str) = crate::media::file_uri_to_path_str(uri)
            && let Ok(mut guard) = self.cache.write()
        {
            guard.remove(path_str);
        }
    }

    fn forget_all(&self) {
        if let Ok(mut guard) = self.cache.write() {
            guard.clear();
        }
    }

    fn byte_size(&self) -> usize {
        self.cache
            .read()
            .ok()
            .map_or(0, |g| g.values().map(|b| b.len()).sum())
    }
}

#[cfg(feature = "wgpu")]
static HEADLESS_WGPU_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(feature = "wgpu")]
fn acquire_headless_wgpu_device() -> Result<(wgpu::Device, wgpu::Queue), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        ..Default::default()
    }))
    .or_else(|_| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: true,
            compatible_surface: None,
            ..Default::default()
        }))
    })
    .map_err(|e| {
        format!("Offscreen egui screenshot capture requires a wgpu adapter, but none was available: {e}")
    })?;

    let required_limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("scry_egui_offscreen_device"),
        required_features: wgpu::Features::empty(),
        required_limits,
        ..Default::default()
    }))
    .map_err(|e| format!("Failed to request wgpu device for offscreen screenshot: {e}"))
}

/// Returns `true` when `scry-egui` is compiled with `feature = "wgpu"` and a hardware or
/// software fallback `wgpu` adapter can be acquired in the current environment.
#[cfg(feature = "wgpu")]
pub fn is_offscreen_wgpu_available() -> bool {
    let _headless_guard = match HEADLESS_WGPU_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    acquire_headless_wgpu_device().is_ok()
}

/// Returns `false` on `glow`-only builds compiled without `feature = "wgpu"`.
#[cfg(not(feature = "wgpu"))]
pub fn is_offscreen_wgpu_available() -> bool {
    false
}

/// Renders an unvirtualized `egui` UI closure onto an offscreen `wgpu::Texture` (tiling
/// vertically when height exceeds `max_texture_dimension_2d`) and encodes PNG/RGBA bytes.
#[cfg(feature = "wgpu")]
pub fn render_egui_offscreen_with_options(
    options: &OffscreenRenderOptions,
    private_bytes: SharedPrivateBytes,
    mut ui_fn: impl FnMut(&mut egui::Ui),
) -> Result<RenderedScreenshot, String> {
    use std::sync::Arc;
    use std::time::Duration;
    use image::ImageEncoder as _;

    let _headless_guard = match HEADLESS_WGPU_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let (device, queue) = acquire_headless_wgpu_device()?;
    let max_tex_dim = device.limits().max_texture_dimension_2d.clamp(256, 8192);
    let ppp = options.pixels_per_point.clamp(0.5, 4.0);

    let logical_canvas_w = ((options.width.clamp(1, max_tex_dim)) as f32 / ppp).max(1.0);
    let max_logical_h =
        ((options.max_height.clamp(1, 65_535)) as f32 / ppp).clamp(200.0, 100_000.0);

    let mut renderer = egui_wgpu::Renderer::new(
        &device,
        wgpu::TextureFormat::Rgba8Unorm,
        egui_wgpu::RendererOptions::PREDICTABLE,
    );

    let ctx = egui::Context::default();
    crate::media::install_scry_image_loaders(&ctx, private_bytes);
    ctx.add_bytes_loader(Arc::new(OffscreenDiskBytesLoader::default()));
    if let Some(ref pal) = options.palette {
        ctx.all_styles_mut(|style| {
            crate::theme::apply_palette_to_style(style, pal);
        });
    }

    let screen_rect =
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(logical_canvas_w, max_logical_h));
    let mut measured_rect =
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(logical_canvas_w, 1.0));
    let mut final_shapes: Vec<egui::epaint::ClippedShape> = Vec::new();
    let mut final_free: Vec<egui::TextureId> = Vec::new();

    const MAX_WARMUP_PASSES: usize = 400;
    let mut clean_streak: usize = 0;
    for pass in 0..MAX_WARMUP_PASSES {
        let pending_before = ctx.has_pending_images();
        let mut raw_input = egui::RawInput {
            screen_rect: Some(screen_rect),
            predicted_dt: 0.016,
            ..Default::default()
        };
        raw_input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(ppp);

        let mut full_output = ctx.run_ui(raw_input, |root_ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(root_ui, |panel_ui| {
                    let scope_resp = panel_ui.scope(|content_ui| {
                        content_ui.set_max_width(logical_canvas_w);
                        ui_fn(content_ui);
                    });
                    measured_rect = scope_resp.response.rect;
                });
        });

        let had_new_textures = !full_output.textures_delta.set.is_empty();
        for (tex_id, image_deltas) in &full_output.textures_delta.set {
            for image_delta in image_deltas {
                renderer.update_texture(&device, &queue, *tex_id, image_delta);
            }
        }

        let pending_after = ctx.has_pending_images();
        // Guard against the TOCTOU race where a background image decoder finishes *after*
        // `ctx.run_ui` painted a placeholder frame but *before* `ctx.has_pending_images()` runs:
        // require `pending_before == false`, `pending_after == false`, and `!had_new_textures`
        // for two consecutive passes before capturing `final_shapes`.
        if !pending_before && !pending_after && !had_new_textures {
            clean_streak += 1;
        } else {
            clean_streak = 0;
        }
        let converged = pass >= 2 && clean_streak >= 2;
        if converged || pass + 1 == MAX_WARMUP_PASSES {
            final_shapes = std::mem::take(&mut full_output.shapes);
            final_free = full_output.textures_delta.free.drain().collect();
            full_output.textures_delta.clear();
            break;
        }

        for tex_id in &full_output.textures_delta.free {
            renderer.free_texture(tex_id);
        }
        full_output.textures_delta.clear();

        if pending_after {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    let natural_w = measured_rect.max.x.clamp(1.0, logical_canvas_w);
    let natural_h = measured_rect.max.y.clamp(1.0, max_logical_h);
    let target_logical_w = if options.crop_to_content_width {
        natural_w
    } else {
        logical_canvas_w
    };

    let phys_w = ((target_logical_w * ppp).ceil() as u32).clamp(1, max_tex_dim);
    let phys_h = ((natural_h * ppp).ceil() as u32).clamp(1, options.max_height.clamp(1, 65_535));
    let max_tile_h = options
        .max_tile_height_override
        .map_or(max_tex_dim, |h| h.clamp(16, max_tex_dim));

    let [cr, cg, cb, ca] = options.clear_color.to_array();
    let clear_wgpu_color = wgpu::Color {
        r: f64::from(cr) / 255.0,
        g: f64::from(cg) / 255.0,
        b: f64::from(cb) / 255.0,
        a: f64::from(ca) / 255.0,
    };

    let unpadded_bytes_per_row = phys_w.saturating_mul(4);
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align).saturating_mul(align);

    let total_rgba_bytes = (phys_w as usize)
        .saturating_mul(phys_h as usize)
        .saturating_mul(4);
    let mut full_rgba = Vec::with_capacity(total_rgba_bytes);
    // Reusable CPU-cached row scratch buffer: mapped GPU `MAP_READ` memory may be uncached /
    // write-combined, so bulk-copying each row before per-pixel alpha unmultiplication avoids
    // severe byte-by-byte readback slowdowns (emilk/egui#9021).
    let mut row_buf = vec![0u8; unpadded_bytes_per_row as usize];

    let mut tile_y_px: u32 = 0;
    while tile_y_px < phys_h {
        let tile_phys_h = (phys_h - tile_y_px).min(max_tile_h).max(1);
        let tile_shapes: Vec<egui::epaint::ClippedShape> = if tile_y_px == 0 {
            final_shapes.clone()
        } else {
            let y_offset_pts = (tile_y_px as f32) / ppp;
            let xform = egui::emath::TSTransform::from_translation(egui::vec2(0.0, -y_offset_pts));
            final_shapes
                .iter()
                .cloned()
                .map(|mut cs| {
                    cs.transform(xform);
                    cs
                })
                .collect()
        };

        let paint_jobs = ctx.tessellate(tile_shapes, ppp);
        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [phys_w, tile_phys_h],
            pixels_per_point: ppp,
        };

        let tile_extent = wgpu::Extent3d {
            width: phys_w,
            height: tile_phys_h,
            depth_or_array_layers: 1,
        };
        let tile_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scry_egui_offscreen_tile_tex"),
            size: tile_extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let tile_view = tile_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let staging_size = u64::from(padded_bytes_per_row).saturating_mul(u64::from(tile_phys_h));
        let staging_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scry_egui_offscreen_staging_buf"),
            size: staging_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scry_egui_offscreen_encoder"),
        });
        let user_cmd_bufs =
            renderer.update_buffers(&device, &queue, &mut encoder, &paint_jobs, &screen_desc);

        {
            let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scry_egui_offscreen_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &tile_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_wgpu_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let mut render_pass_static = render_pass.forget_lifetime();
            renderer.render(&mut render_pass_static, &paint_jobs, &screen_desc);
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tile_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(tile_phys_h),
                },
            },
            tile_extent,
        );

        queue.submit(
            user_cmd_bufs
                .into_iter()
                .chain(std::iter::once(encoder.finish())),
        );

        let buf_slice = staging_buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        buf_slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| format!("Failed waiting for offscreen wgpu buffer readback: {e}"))?
            .map_err(|e| format!("Offscreen wgpu buffer map failed: {e}"))?;

        {
            let mapped = buf_slice
                .get_mapped_range()
                .map_err(|e| format!("Failed reading mapped offscreen wgpu buffer: {e}"))?;
            let row_stride = padded_bytes_per_row as usize;
            let row_bytes = unpadded_bytes_per_row as usize;
            for row in 0..(tile_phys_h as usize) {
                let start = row.saturating_mul(row_stride);
                let end = start.saturating_add(row_bytes);
                let Some(row_slice) = mapped.get(start..end) else {
                    return Err("Offscreen staging buffer smaller than expected row stride".to_string());
                };
                row_buf.copy_from_slice(row_slice);
                for px in row_buf.as_chunks_mut::<4>().0 {
                    let a = px[3];
                    if a != 255 && a != 0 {
                        *px = egui::Color32::from_rgba_premultiplied(px[0], px[1], px[2], a)
                            .to_srgba_unmultiplied();
                    }
                }
                full_rgba.extend_from_slice(&row_buf);
            }
        }
        staging_buffer.unmap();

        tile_y_px = tile_y_px.saturating_add(tile_phys_h);
    }

    for tex_id in &final_free {
        renderer.free_texture(tex_id);
    }

    if full_rgba.len() != total_rgba_bytes {
        return Err(
            "Failed to construct RGBA image from offscreen wgpu readback".to_string(),
        );
    }
    let mut png_bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png_bytes)
        .write_image(&full_rgba, phys_w, phys_h, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encoding failed: {e}"))?;

    Ok(RenderedScreenshot {
        width: phys_w,
        height: phys_h,
        rgba: Arc::new(full_rgba),
        png_bytes,
    })
}

/// Fallback when `scry-egui` is compiled without `feature = "wgpu"` (e.g. `glow`-only builds).
#[cfg(not(feature = "wgpu"))]
pub fn render_egui_offscreen_with_options(
    _options: &OffscreenRenderOptions,
    _private_bytes: SharedPrivateBytes,
    _ui_fn: impl FnMut(&mut egui::Ui),
) -> Result<RenderedScreenshot, String> {
    Err(NO_WGPU_SCREENSHOT_ERROR.to_string())
}

/// Renders an unvirtualized `egui` UI closure onto an offscreen texture and encodes PNG/RGBA bytes.
pub fn render_egui_offscreen_to_png(
    width: u32,
    height: u32,
    pixels_per_point: f32,
    clear_color: egui::Color32,
    private_bytes: SharedPrivateBytes,
    crop_to_content_width: bool,
    ui_fn: impl FnMut(&mut egui::Ui),
) -> Result<RenderedScreenshot, String> {
    let opts = OffscreenRenderOptions {
        width,
        max_height: height.max(4096),
        pixels_per_point,
        clear_color,
        palette: None,
        crop_to_content_width,
        max_tile_height_override: None,
    };
    render_egui_offscreen_with_options(&opts, private_bytes, ui_fn)
}

/// Renders a prepared [`scry_runtime::UnifiedFeedScreenshotJob`] offscreen via `scry-egui`'s
/// `wgpu` offscreen rasterizer through `StandardScreenshotJob`.
pub fn render_unified_feed_screenshot(
    payload: &(dyn std::any::Any + Send + Sync),
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    let job = payload
        .downcast_ref::<scry_runtime::UnifiedFeedScreenshotJob>()
        .ok_or_else(|| "Invalid UnifiedFeedScreenshotJob payload".to_string())?;
    if job.items.is_empty() {
        return Err("No UnifiedFeed items to capture".to_string());
    }
    let std_job = scry_runtime::project_unified_feed_screenshot_job(job);
    crate::standard_view::render_standard_screenshot_job(&std_job, private_bytes)
}

#[cfg(all(test, feature = "wgpu"))]
mod tests {
    use std::collections::HashMap;
    use std::io::Cursor;
    use std::sync::{Arc, RwLock};

    use scry_core::TestSandbox;
    use image::{ImageFormat, Rgba, RgbaImage};

    use super::*;
    use crate::media::{media_key_to_uri, trilinear_mipmap_texture_options};
    use crate::theme::DARK_PALETTE;

    #[test]
    fn test_offscreen_wgpu_renders_disk_and_private_images_and_crops_width() {
        let sandbox = TestSandbox::new("egui_offscreen_wgpu_images_and_crop");
        let disk_png_path = sandbox.join("disk_red.png");
        let mut disk_buf = Vec::new();
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(64, 48, Rgba([220, 30, 40, 255])))
            .write_to(&mut Cursor::new(&mut disk_buf), ImageFormat::Png)
            .expect("encode disk png");
        std::fs::write(&disk_png_path, &disk_buf).expect("write disk png");

        let mut priv_buf = Vec::new();
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(64, 48, Rgba([30, 200, 90, 255])))
            .write_to(&mut Cursor::new(&mut priv_buf), ImageFormat::Png)
            .expect("encode priv png");

        let private_bytes: SharedPrivateBytes = Arc::new(RwLock::new(HashMap::new()));
        private_bytes
            .write()
            .expect("write lock")
            .insert("secret/green.png".to_string(), Arc::from(priv_buf));

        let disk_uri = media_key_to_uri(&scry_core::MediaKey::Disk(disk_png_path));
        let priv_uri = media_key_to_uri(&scry_core::MediaKey::ephemeral("secret/green.png"));

        let mut opts = OffscreenRenderOptions::new(640, DARK_PALETTE.bg_base);
        opts.palette = Some(DARK_PALETTE);
        opts.crop_to_content_width = true;

        let res = render_egui_offscreen_with_options(&opts, private_bytes, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_max_width(280.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.add(
                            egui::Image::from_uri(&disk_uri)
                                .texture_options(trilinear_mipmap_texture_options())
                                .fit_to_exact_size(egui::vec2(64.0, 48.0)),
                        );
                        ui.add(
                            egui::Image::from_uri(&priv_uri)
                                .texture_options(trilinear_mipmap_texture_options())
                                .fit_to_exact_size(egui::vec2(64.0, 48.0)),
                        );
                        ui.label("Narrow cropped card");
                    });
                });
        });

        if !is_offscreen_wgpu_available() {
            let err = res.expect_err("must return clean diagnostic error when no wgpu adapter");
            assert!(err.contains("wgpu"), "unexpected error: {err}");
            return;
        }

        let shot = res.expect("offscreen wgpu render must succeed");
        assert!(
            shot.width < 320 && shot.width >= 80,
            "crop_to_content_width must crop 640px canvas down to narrow content width, got {}",
            shot.width
        );
        assert!(
            shot.height >= 110 && shot.height < 260,
            "natural content height expected ~140px, got {}",
            shot.height
        );

        let decoded = image::load_from_memory(&shot.png_bytes)
            .expect("valid PNG bytes")
            .into_rgba8();
        assert_eq!(decoded.dimensions(), (shot.width, shot.height));

        // Sample inside disk red image (~ x=30, y=30) and private green image (~ x=30, y=86)
        let px_red = decoded.get_pixel(30, 30).0;
        assert!(
            px_red[0] > 180 && px_red[1] < 80 && px_red[2] < 80,
            "disk file:// image texture must be uploaded & rendered red, got {px_red:?}"
        );
        let px_green = decoded.get_pixel(30, 86).0;
        assert!(
            px_green[1] > 160 && px_green[0] < 80 && px_green[2] < 120,
            "private:// image texture must be uploaded & rendered green, got {px_green:?}"
        );
    }

    #[test]
    fn test_offscreen_wgpu_vertical_tiling_stitches_tall_content_and_unaligned_width() {
        let private_bytes: SharedPrivateBytes = Arc::new(RwLock::new(HashMap::new()));
        // 333px width * 4 = 1332 bytes/row (unaligned to 256-byte COPY_BYTES_PER_ROW_ALIGNMENT!)
        // max_tile_height_override = 200px across 3 stacked 220px bands (total 660px -> 4 tiles!)
        let mut opts = OffscreenRenderOptions::new(333, egui::Color32::from_rgb(16, 18, 22));
        opts.max_tile_height_override = Some(200);

        let res = render_egui_offscreen_with_options(&opts, private_bytes, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let bands = [
                egui::Color32::from_rgb(230, 40, 50),
                egui::Color32::from_rgb(40, 210, 80),
                egui::Color32::from_rgb(50, 90, 240),
            ];
            for col in bands {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(333.0, 220.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, egui::CornerRadius::ZERO, col);
            }
        });

        if !is_offscreen_wgpu_available() {
            assert!(res.is_err());
            return;
        }

        let shot = res.expect("tiled offscreen wgpu render must succeed");
        assert_eq!(shot.width, 333);
        assert_eq!(shot.height, 660);

        let decoded = image::load_from_memory(&shot.png_bytes)
            .expect("valid stitched PNG")
            .into_rgba8();
        // Band 0 (y = 100, inside tile 0): Red
        let b0 = decoded.get_pixel(160, 100).0;
        assert!(b0[0] > 200 && b0[1] < 80, "band 0 expected red, got {b0:?}");
        // Band 1 (y = 330, crosses tile 0 -> tile 1 boundary at y=200): Green
        let b1 = decoded.get_pixel(160, 330).0;
        assert!(b1[1] > 180 && b1[0] < 80, "band 1 expected green, got {b1:?}");
        // Band 2 (y = 550, crosses tile 2 -> tile 3 boundary at y=400..600): Blue
        let b2 = decoded.get_pixel(160, 550).0;
        assert!(b2[2] > 200 && b2[0] < 90, "band 2 expected blue, got {b2:?}");
    }
}
