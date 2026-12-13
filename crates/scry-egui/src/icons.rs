//! Shared vector icons for the egui frontend (matching `scry-iced` SVG silhouettes).

use egui::{Color32, CornerRadius, Painter, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};

/// Paints a crisp solid download icon matching Font Awesome Classic Solid `download`
/// (`viewBox="0 0 512 512"`: downward arrow + rounded bottom tray) inside `rect`.
pub fn paint_download_icon(painter: &Painter, rect: Rect, color: Color32) {
    let side = rect.width().min(rect.height()).max(6.0);
    let origin = pos2(
        rect.center().x - side * 0.5,
        rect.center().y - side * 0.5,
    );
    let p = |nx: f32, ny: f32| pos2(origin.x + nx * side, origin.y + ny * side);

    // Arrow shaft (x: 0.4375..0.5625, y: 0.04..0.58)
    let shaft_rect = Rect::from_min_max(p(0.4375, 0.04), p(0.5625, 0.58));
    painter.rect_filled(shaft_rect, (side * 0.06).max(0.5), color);

    // Arrowhead triangle pointing down into the tray notch
    let head = vec![p(0.20, 0.46), p(0.80, 0.46), p(0.50, 0.77)];
    painter.add(egui::Shape::convex_polygon(head, color, Stroke::NONE));

    // Bottom tray (x: 0.04..0.96, y: 0.70..0.96)
    let tray_rect = Rect::from_min_max(p(0.04, 0.70), p(0.96, 0.96));
    painter.rect_filled(tray_rect, (side * 0.11).max(1.0), color);
}

/// Interactive download icon button with configurable padding, background fill, border stroke,
/// and hover tint. Used for Save Media actions across Chan, X, Reddit, and the Media Lightbox.
#[allow(clippy::too_many_arguments)]
pub fn egui_download_icon_button(
    ui: &mut Ui,
    icon_size: f32,
    pad: Vec2,
    fill: Color32,
    hover_fill: Color32,
    stroke: Stroke,
    corner_radius: u8,
    base_color: Color32,
    hover_color: Color32,
) -> Response {
    let icon_px = icon_size.max(8.0);
    let desired = vec2(icon_px + pad.x * 2.0, icon_px + pad.y * 2.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let hot = response.hovered() || response.is_pointer_button_down_on();
        let bg = if hot { hover_fill } else { fill };
        if bg != Color32::TRANSPARENT || stroke.width > 0.0 {
            ui.painter()
                .rect(rect, CornerRadius::same(corner_radius), bg, stroke, egui::StrokeKind::Inside);
        }
        let icon_rect = Rect::from_center_size(rect.center(), vec2(icon_px, icon_px));
        paint_download_icon(
            ui.painter(),
            icon_rect,
            if hot { hover_color } else { base_color },
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
