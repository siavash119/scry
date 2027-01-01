//! Compact, deterministic-height inline `LinkEmbed` preview card renderer for `scry-egui`.
//!
//! Renders YouTube and X `LinkEmbedSpec<M>` cards with exact parity to `scry-iced`:
//! `Unloaded`, `Loading`, `Loaded` (120×68 16:9 YouTube thumbnail + title + channel; 2–4 line X
//! quote with author + `@handle` + timestamp), and `Failed` states, embedded [`IconId`] SVGs,
//! `HintMode` badges, and cached-only `for_screenshot` suppression.

use std::hash::Hash;

use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Ui, Vec2, vec2,
};
use scry_core::{
    HintModeState, IconId, LINK_EMBED_STUB_HEIGHT_PX, LINK_EMBED_X_CARD_MAX_HEIGHT_PX,
    LINK_EMBED_X_CARD_MIN_HEIGHT_PX, LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX,
    LINK_EMBED_YOUTUBE_THUMB_HEIGHT_PX, LINK_EMBED_YOUTUBE_THUMB_WIDTH_PX, LinkEmbedData,
    LinkEmbedProvider, LinkEmbedSpec, LinkEmbedState, clamp_x_embed_body_lines, scaled_font_pt,
    truncate_link_embed_snippet,
};

use crate::hint_mode::ui_inline_hint_badge;
use crate::icons::{egui_icon, paint_icon, egui_ghost_icon_button};
use crate::media::{media_key_to_uri, trilinear_mipmap_texture_options};
use crate::theme::AppPalette;

/// Rendering context for [`show_link_embed`].
#[derive(Clone, Copy)]
pub struct EguiLinkEmbedOptions<'a> {
    pub palette: &'a AppPalette,
    pub font_scale: f32,
    pub for_screenshot: bool,
    pub hint_mode: Option<&'a HintModeState>,
    pub max_width: f32,
}

impl<'a> EguiLinkEmbedOptions<'a> {
    pub fn new(palette: &'a AppPalette, font_scale: f32, max_width: f32) -> Self {
        Self {
            palette,
            font_scale,
            for_screenshot: false,
            hint_mode: None,
            max_width,
        }
    }

    pub fn for_screenshot(mut self, for_screenshot: bool) -> Self {
        self.for_screenshot = for_screenshot;
        self
    }

    pub fn with_hint_mode(mut self, hint_mode: Option<&'a HintModeState>) -> Self {
        self.hint_mode = hint_mode;
        self
    }
}

fn provider_icon(provider: LinkEmbedProvider) -> IconId {
    match provider {
        LinkEmbedProvider::YouTube => IconId::Play,
        LinkEmbedProvider::X => IconId::QuoteRight,
    }
}

fn provider_accent(provider: LinkEmbedProvider, p: &AppPalette) -> Color32 {
    match provider {
        LinkEmbedProvider::YouTube => p.danger,
        LinkEmbedProvider::X => p.accent,
    }
}

fn show_hint_badge_if_active<M>(
    ui: &mut Ui,
    spec: &LinkEmbedSpec<M>,
    opts: &EguiLinkEmbedOptions<'_>,
) {
    if opts.for_screenshot {
        return;
    }
    if let Some(hm) = opts.hint_mode.filter(|h| h.active)
        && let Some(hid) = spec.hint_id.as_deref()
        && let Some(badge) = hm.badge_for(hid)
    {
        ui_inline_hint_badge(ui, badge, opts.palette);
    }
}

fn clamp_layout_scale(font_scale: f32) -> f32 {
    if font_scale.is_finite() {
        font_scale.clamp(0.5, 3.0)
    } else {
        1.0
    }
}

/// Renders a single [`LinkEmbedSpec`] card in `scry-egui` and returns any triggered message `M`.
///
/// When `opts.for_screenshot` is `true` and `spec.state` is not [`LinkEmbedState::Loaded`],
/// renders nothing and allocates zero layout space.
pub fn show_link_embed<M: Clone>(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    spec: &LinkEmbedSpec<M>,
    opts: &EguiLinkEmbedOptions<'_>,
) -> Option<M> {
    if opts.for_screenshot && !spec.state.is_loaded() {
        return None;
    }

    let scale = clamp_layout_scale(opts.font_scale);
    let p = opts.palette;
    let width = opts.max_width.max(180.0).min(ui.available_width().max(180.0));

    let mut action: Option<M> = None;
    ui.push_id(id_salt, |ui| {
        ui.set_max_width(width);
        match &spec.state {
            LinkEmbedState::Unloaded => {
                action = show_unloaded_stub(ui, spec, opts, scale, p, width);
            }
            LinkEmbedState::Loading => {
                show_loading_stub(ui, spec, scale, p, width);
            }
            LinkEmbedState::Failed(err) => {
                action = show_failed_stub(ui, spec, err, opts, scale, p, width);
            }
            LinkEmbedState::Loaded(data) => match data.provider {
                LinkEmbedProvider::YouTube => {
                    action = show_youtube_loaded(ui, spec, data, opts, scale, p, width);
                }
                LinkEmbedProvider::X => {
                    action = show_x_loaded(ui, spec, data, opts, scale, p, width);
                }
            },
        }
    });

    action
}

fn show_unloaded_stub<M: Clone>(
    ui: &mut Ui,
    spec: &LinkEmbedSpec<M>,
    opts: &EguiLinkEmbedOptions<'_>,
    scale: f32,
    p: &AppPalette,
    width: f32,
) -> Option<M> {
    let stub_h = (LINK_EMBED_STUB_HEIGHT_PX * scale).round();
    let s_label = scaled_font_pt(11.5, scale).max(9.0);
    let s_url = scaled_font_pt(11.0, scale).max(9.0);
    let icon_sz = scaled_font_pt(12.0, scale).max(10.0);
    let accent = provider_accent(spec.key.provider, p);

    let (rect, resp) = ui.allocate_exact_size(vec2(width, stub_h), Sense::click());
    let hovered = resp.hovered() && spec.on_load.is_some();
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        if hovered { p.bg_card_hover } else { p.bg_surface },
        Stroke::new(1.0, if hovered { p.accent } else { p.border_color }),
        egui::StrokeKind::Inside,
    );

    let inner_rect = rect.shrink2(vec2(10.0, 2.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 6.0;
    egui_icon(&mut child, provider_icon(spec.key.provider), icon_sz, accent);
    child.label(
        RichText::new(spec.key.provider.label())
            .size(s_label)
            .strong()
            .color(p.text_primary),
    );
    child.label(
        RichText::new(truncate_link_embed_snippet(&spec.key.canonical_url, 44))
            .size(s_url)
            .color(p.text_muted),
    );
    child.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(
            RichText::new("Load preview")
                .size(s_label)
                .color(p.accent),
        );
        show_hint_badge_if_active(ui, spec, opts);
    });

    if resp.clicked() {
        spec.on_load.clone()
    } else {
        None
    }
}

fn show_loading_stub<M>(
    ui: &mut Ui,
    spec: &LinkEmbedSpec<M>,
    scale: f32,
    p: &AppPalette,
    width: f32,
) {
    let stub_h = (LINK_EMBED_STUB_HEIGHT_PX * scale).round();
    let s_label = scaled_font_pt(11.5, scale).max(9.0);
    let s_url = scaled_font_pt(11.0, scale).max(9.0);
    let icon_sz = scaled_font_pt(12.0, scale).max(10.0);

    let (rect, _resp) = ui.allocate_exact_size(vec2(width, stub_h), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        p.bg_surface,
        Stroke::new(1.0, p.border_color),
        egui::StrokeKind::Inside,
    );

    let inner_rect = rect.shrink2(vec2(10.0, 2.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 6.0;
    egui_icon(&mut child, IconId::Spinner, icon_sz, p.accent);
    child.label(
        RichText::new(format!("Loading {} preview…", spec.key.provider.label()))
            .size(s_label)
            .color(p.text_secondary),
    );
    child.label(
        RichText::new(truncate_link_embed_snippet(&spec.key.canonical_url, 40))
            .size(s_url)
            .color(p.text_muted),
    );
}

fn show_failed_stub<M: Clone>(
    ui: &mut Ui,
    spec: &LinkEmbedSpec<M>,
    err: &str,
    opts: &EguiLinkEmbedOptions<'_>,
    scale: f32,
    p: &AppPalette,
    width: f32,
) -> Option<M> {
    let stub_h = (LINK_EMBED_STUB_HEIGHT_PX * scale).round();
    let s_label = scaled_font_pt(11.0, scale).max(9.0);
    let icon_sz = scaled_font_pt(12.0, scale).max(10.0);
    let mut out: Option<M> = None;

    Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.danger))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_min_size(vec2((width - 18.0).max(120.0), (stub_h - 10.0).max(20.0)));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                egui_icon(ui, IconId::TriangleExclamation, icon_sz, p.danger);
                ui.label(
                    RichText::new(truncate_link_embed_snippet(
                        &format!("{} preview failed: {}", spec.key.provider.label(), err),
                        52,
                    ))
                    .size(s_label)
                    .color(p.text_secondary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(browser_msg) = spec.on_open_browser.clone()
                        && egui_ghost_icon_button(
                            ui,
                            IconId::ArrowUpRightFromSquare,
                            icon_sz,
                            p,
                            None,
                            "Open in Browser",
                        )
                        .clicked()
                    {
                        out = Some(browser_msg);
                    }
                    if let Some(retry_msg) = spec.on_load.clone()
                        && egui_ghost_icon_button(
                            ui,
                            IconId::RotateRight,
                            icon_sz,
                            p,
                            Some(p.accent),
                            "Retry preview",
                        )
                        .clicked()
                    {
                        out = Some(retry_msg);
                    }
                    show_hint_badge_if_active(ui, spec, opts);
                });
            });
        });

    out
}

fn show_youtube_loaded<M: Clone>(
    ui: &mut Ui,
    spec: &LinkEmbedSpec<M>,
    data: &LinkEmbedData,
    opts: &EguiLinkEmbedOptions<'_>,
    scale: f32,
    p: &AppPalette,
    width: f32,
) -> Option<M> {
    let card_h = (LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX * scale)
        .max(LINK_EMBED_YOUTUBE_THUMB_HEIGHT_PX + 8.0)
        .round();
    let thumb_sz = vec2(
        LINK_EMBED_YOUTUBE_THUMB_WIDTH_PX,
        LINK_EMBED_YOUTUBE_THUMB_HEIGHT_PX,
    );
    let s_title = scaled_font_pt(12.5, scale).max(10.0);
    let s_meta = scaled_font_pt(11.0, scale).max(9.0);
    let icon_sz = scaled_font_pt(12.0, scale).max(10.0);
    let mut out: Option<M> = None;

    let frame = Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_color))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(6, 4));

    frame.show(ui, |ui| {
        ui.set_min_size(vec2((width - 14.0).max(160.0), (card_h - 10.0).max(68.0)));
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            let action_btn_reserve = if !opts.for_screenshot && spec.on_open_browser.is_some() {
                32.0
            } else {
                0.0
            };
            let primary_w = (ui.available_width() - action_btn_reserve).max(140.0);

            let primary_resp = ui
                .allocate_ui_with_layout(
                    vec2(primary_w, thumb_sz.y),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (thumb_rect, thumb_resp) =
                            ui.allocate_exact_size(thumb_sz, Sense::click());
                        ui.painter().rect(
                            thumb_rect,
                            CornerRadius::same(4),
                            p.bg_card,
                            Stroke::new(1.0, p.border_subtle),
                            egui::StrokeKind::Inside,
                        );
                        if let Some(ref mk) = data.thumbnail_media_key {
                            let uri = media_key_to_uri(mk);
                            egui::Image::new(uri)
                                .fit_to_exact_size(thumb_sz)
                                .texture_options(trilinear_mipmap_texture_options())
                                .corner_radius(CornerRadius::same(4))
                                .paint_at(ui, thumb_rect);
                        } else {
                            paint_icon(
                                ui,
                                egui::Rect::from_center_size(
                                    thumb_rect.center(),
                                    Vec2::splat(20.0),
                                ),
                                IconId::Play,
                                p.danger,
                            );
                        }

                        let text_resp = ui
                            .vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                let title_str = if data.title.is_empty() {
                                    truncate_link_embed_snippet(&data.display_url, 64)
                                } else {
                                    truncate_link_embed_snippet(&data.title, 96)
                                };
                                ui.label(
                                    RichText::new(title_str)
                                        .size(s_title)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    egui_icon(
                                        ui,
                                        IconId::Play,
                                        scaled_font_pt(10.0, scale).max(9.0),
                                        p.danger,
                                    );
                                    let channel = if data.author_name.is_empty() {
                                        "YouTube"
                                    } else {
                                        data.author_name.as_str()
                                    };
                                    ui.label(
                                        RichText::new(channel)
                                            .size(s_meta)
                                            .color(p.text_secondary),
                                    );
                                    show_hint_badge_if_active(ui, spec, opts);
                                });
                            })
                            .response;

                        thumb_resp.union(text_resp.interact(Sense::click()))
                    },
                )
                .inner;

            if !opts.for_screenshot
                && primary_resp.clicked()
                && let Some(msg) = spec.on_primary.clone()
            {
                out = Some(msg);
            }

            if !opts.for_screenshot
                && let Some(browser_msg) = spec.on_open_browser.clone()
                && egui_ghost_icon_button(
                    ui,
                    IconId::ArrowUpRightFromSquare,
                    icon_sz,
                    p,
                    None,
                    "Open in Browser",
                )
                .clicked()
            {
                out = Some(browser_msg);
            }
        });
    });

    out
}

fn show_x_loaded<M: Clone>(
    ui: &mut Ui,
    spec: &LinkEmbedSpec<M>,
    data: &LinkEmbedData,
    opts: &EguiLinkEmbedOptions<'_>,
    scale: f32,
    p: &AppPalette,
    width: f32,
) -> Option<M> {
    let min_h = (LINK_EMBED_X_CARD_MIN_HEIGHT_PX * scale).round();
    let max_h = (LINK_EMBED_X_CARD_MAX_HEIGHT_PX * scale).round();
    let s_author = scaled_font_pt(12.0, scale).max(10.0);
    let s_meta = scaled_font_pt(11.0, scale).max(9.0);
    let s_body = scaled_font_pt(12.0, scale).max(10.0);
    let icon_sz = scaled_font_pt(12.0, scale).max(10.0);
    let mut out: Option<M> = None;

    let inner_min_h = (min_h - 14.0).max(20.0);
    let inner_max_h = (max_h - 14.0).max(inner_min_h);

    Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_color))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            let inner_w = (width - 18.0).max(160.0);
            ui.set_min_size(vec2(inner_w, inner_min_h));
            ui.set_max_height(inner_max_h);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let has_browser_btn = !opts.for_screenshot && spec.on_open_browser.is_some();
                let action_btn_reserve = if has_browser_btn { 32.0 } else { 0.0 };
                let primary_w = (inner_w - action_btn_reserve).max(120.0);

                let primary_id = ui.scope_id().with("x_primary_area");
                let start_pos = ui.cursor().min;
                let max_rect =
                    egui::Rect::from_min_size(start_pos, vec2(primary_w, inner_max_h));

                let mut primary_child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(max_rect)
                        .layout(Layout::top_down(Align::LEFT)),
                );
                primary_child.set_clip_rect(max_rect.intersect(ui.clip_rect()));
                primary_child.set_min_width(primary_w);
                primary_child.spacing_mut().item_spacing.y = 4.0;

                primary_child.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    egui_icon(
                        ui,
                        IconId::QuoteRight,
                        scaled_font_pt(11.0, scale).max(9.0),
                        p.accent,
                    );
                    if !data.author_name.is_empty() {
                        ui.label(
                            RichText::new(&data.author_name)
                                .size(s_author)
                                .strong()
                                .color(p.text_primary),
                        );
                    }
                    if let Some(ref handle) = data.author_handle {
                        ui.label(RichText::new(handle).size(s_meta).color(p.text_muted));
                    }
                    if let Some(ref ts) = data.timestamp_label {
                        ui.label(
                            RichText::new(format!("· {ts}"))
                                .size(s_meta)
                                .color(p.text_muted),
                        );
                    }
                    show_hint_badge_if_active(ui, spec, opts);
                });

                if let Some(ref raw_body) = data.body_text {
                    let clamped = clamp_x_embed_body_lines(raw_body, 4, 240);
                    if !clamped.is_empty() {
                        primary_child.add(
                            egui::Label::new(
                                RichText::new(clamped).size(s_body).color(p.text_primary),
                            )
                            .selectable(false),
                        );
                    }
                }

                let used_h = (primary_child.min_rect().height())
                    .clamp(inner_min_h, inner_max_h);
                let (primary_rect, _) =
                    ui.allocate_exact_size(vec2(primary_w, used_h), Sense::hover());
                let primary_resp = ui.interact(
                    primary_rect,
                    primary_id,
                    if !opts.for_screenshot && spec.on_primary.is_some() {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                if !opts.for_screenshot && spec.on_primary.is_some() && primary_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if !opts.for_screenshot
                    && primary_resp.clicked()
                    && let Some(msg) = spec.on_primary.clone()
                {
                    out = Some(msg);
                }

                if has_browser_btn
                    && let Some(browser_msg) = spec.on_open_browser.clone()
                    && egui_ghost_icon_button(
                        ui,
                        IconId::ArrowUpRightFromSquare,
                        icon_sz,
                        p,
                        None,
                        "Open in Browser",
                    )
                    .clicked()
                {
                    out = Some(browser_msg);
                }
            });
        });

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::LinkEmbedKey;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum TestMsg {
        Load,
        Primary,
        Browser,
    }

    fn yt_spec(state: LinkEmbedState) -> LinkEmbedSpec<TestMsg> {
        LinkEmbedSpec {
            key: LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key"),
            raw_url: "https://youtu.be/dQw4w9WgXcQ".into(),
            state,
            on_load: Some(TestMsg::Load),
            on_primary: Some(TestMsg::Primary),
            on_open_browser: Some(TestMsg::Browser),
            hint_id: Some("chan:embed:100:0".into()),
        }
    }

    fn loaded_yt_data() -> LinkEmbedData {
        LinkEmbedData {
            provider: LinkEmbedProvider::YouTube,
            canonical_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
            display_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
            title: "Never Gonna Give You Up".into(),
            author_name: "Rick Astley".into(),
            author_handle: None,
            body_text: None,
            timestamp_label: None,
            thumbnail_url: None,
            thumbnail_media_key: None,
        }
    }

    fn loaded_x_data() -> LinkEmbedData {
        LinkEmbedData {
            provider: LinkEmbedProvider::X,
            canonical_url: "https://x.com/jack/status/20".into(),
            display_url: "https://x.com/jack/status/20".into(),
            title: "jack (@jack)".into(),
            author_name: "jack".into(),
            author_handle: Some("@jack".into()),
            body_text: Some("just setting up my twttr".into()),
            timestamp_label: Some("March 21, 2006".into()),
            thumbnail_url: None,
            thumbnail_media_key: None,
        }
    }

    fn run_frame_height(spec: &LinkEmbedSpec<TestMsg>, for_screenshot: bool) -> f32 {
        let ctx = egui::Context::default();
        let palette = AppPalette::default();
        let mut measured_h = 0.0f32;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(800.0, 600.0),
            )),
            predicted_dt: 1.0 / 60.0,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let start_y = ui.cursor().top();
                let opts = EguiLinkEmbedOptions::new(&palette, 1.0, 500.0)
                    .for_screenshot(for_screenshot);
                let _ = show_link_embed(ui, "test_embed", spec, &opts);
                measured_h = ui.cursor().top() - start_y;
            });
        });
        out.textures_delta.clear();
        measured_h
    }

    #[test]
    fn test_egui_link_embed_deterministic_heights_and_screenshot_suppression() {
        let unloaded = yt_spec(LinkEmbedState::Unloaded);
        let loading = yt_spec(LinkEmbedState::Loading);
        let failed = yt_spec(LinkEmbedState::Failed("timeout".into()));
        let loaded_yt = yt_spec(LinkEmbedState::loaded(loaded_yt_data()));
        let loaded_x = LinkEmbedSpec {
            key: LinkEmbedKey::parse("https://x.com/jack/status/20").expect("x key"),
            raw_url: "https://x.com/jack/status/20".into(),
            state: LinkEmbedState::loaded(loaded_x_data()),
            on_load: Some(TestMsg::Load),
            on_primary: Some(TestMsg::Primary),
            on_open_browser: Some(TestMsg::Browser),
            hint_id: Some("chan:embed:100:1".into()),
        };

        // Live mode renders positive heights for all states.
        assert!(run_frame_height(&unloaded, false) >= LINK_EMBED_STUB_HEIGHT_PX);
        assert!(run_frame_height(&loading, false) >= LINK_EMBED_STUB_HEIGHT_PX);
        assert!(run_frame_height(&failed, false) >= LINK_EMBED_STUB_HEIGHT_PX);
        assert!(run_frame_height(&loaded_yt, false) >= LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX);
        assert!(run_frame_height(&loaded_x, false) >= 40.0);

        // Screenshot mode allocates ZERO height for Unloaded/Loading/Failed, positive for Loaded.
        assert_eq!(run_frame_height(&unloaded, true), 0.0);
        assert_eq!(run_frame_height(&loading, true), 0.0);
        assert_eq!(run_frame_height(&failed, true), 0.0);
        assert!(run_frame_height(&loaded_yt, true) >= LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX);
        assert!(run_frame_height(&loaded_x, true) >= 40.0);
    }

    #[test]
    fn test_egui_x_loaded_header_click_triggers_primary_and_height_is_bounded() {
        let ctx = egui::Context::default();
        let palette = AppPalette::default();
        let long_x_data = LinkEmbedData {
            provider: LinkEmbedProvider::X,
            canonical_url: "https://x.com/jack/status/20".into(),
            display_url: "https://x.com/jack/status/20".into(),
            title: "jack (@jack)".into(),
            author_name: "jack".into(),
            author_handle: Some("@jack".into()),
            body_text: Some(String::from(
                "Line one with plenty of words that wrap in a narrow column\n\
                 Line two with plenty of words that wrap in a narrow column\n\
                 Line three with plenty of words that wrap in a narrow column\n\
                 Line four with plenty of words that wrap in a narrow column\n\
                 Line five should be clamped",
            )),
            timestamp_label: Some("March 21, 2006".into()),
            thumbnail_url: None,
            thumbnail_media_key: None,
        };
        let x_spec = LinkEmbedSpec {
            key: LinkEmbedKey::parse("https://x.com/jack/status/20").expect("x key"),
            raw_url: "https://x.com/jack/status/20".into(),
            state: LinkEmbedState::loaded(long_x_data),
            on_load: Some(TestMsg::Load),
            on_primary: Some(TestMsg::Primary),
            on_open_browser: Some(TestMsg::Browser),
            hint_id: Some("chan:embed:100:1".into()),
        };

        // Pass 1: measure height in a narrow 220px column and find header-row click point.
        let mut card_rect = egui::Rect::NOTHING;
        let base_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(800.0, 600.0),
            )),
            predicted_dt: 1.0 / 60.0,
            ..Default::default()
        };
        let mut out = ctx.run_ui(base_input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let start = ui.cursor().min;
                let opts = EguiLinkEmbedOptions::new(&palette, 1.0, 220.0);
                let _ = show_link_embed(ui, "narrow_x", &x_spec, &opts);
                card_rect = egui::Rect::from_min_max(start, egui::pos2(start.x + 220.0, ui.cursor().top()));
            });
        });
        out.textures_delta.clear();
        assert!(
            card_rect.height() >= LINK_EMBED_X_CARD_MIN_HEIGHT_PX - 2.0
                && card_rect.height() <= LINK_EMBED_X_CARD_MAX_HEIGHT_PX + 6.0,
            "narrow loaded X card height ({}) must stay bounded within {}..={}",
            card_rect.height(),
            LINK_EMBED_X_CARD_MIN_HEIGHT_PX,
            LINK_EMBED_X_CARD_MAX_HEIGHT_PX,
        );

        // Pass 2 & 3: click directly on the header row (top-left inside the card, away from the body).
        let header_pt = egui::pos2(card_rect.left() + 36.0, card_rect.top() + 12.0);
        let mut press_input = base_input.clone();
        press_input.events.push(egui::Event::PointerMoved(header_pt));
        press_input.events.push(egui::Event::PointerButton {
            pos: header_pt,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        let mut out = ctx.run_ui(press_input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let opts = EguiLinkEmbedOptions::new(&palette, 1.0, 220.0);
                let _ = show_link_embed(ui, "narrow_x", &x_spec, &opts);
            });
        });
        out.textures_delta.clear();

        let mut release_input = base_input;
        release_input.events.push(egui::Event::PointerMoved(header_pt));
        release_input.events.push(egui::Event::PointerButton {
            pos: header_pt,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut triggered = None;
        let mut out = ctx.run_ui(release_input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let opts = EguiLinkEmbedOptions::new(&palette, 1.0, 220.0);
                triggered = show_link_embed(ui, "narrow_x", &x_spec, &opts);
            });
        });
        out.textures_delta.clear();
        assert_eq!(
            triggered,
            Some(TestMsg::Primary),
            "clicking the header row of a loaded X embed card must trigger on_primary"
        );
    }
}
