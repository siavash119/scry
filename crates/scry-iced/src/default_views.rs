use std::hash::{Hash, Hasher};

use scry_core::{
    CardWidthMode, ContainerViewMode, FeedItem, ImageScalingMode, RouteMeta, TabId, TabTree,
};
use scry_runtime::{
    BlankTabViewModel, ContainerModeBarViewModel, DormantPluginViewModel, FolderOverviewChildModel,
    UnclaimedUrlViewModel, matching_feed_item_indices, project_blank_tab_model,
    project_container_mode_bar, project_dormant_plugin_model, project_folder_overview_rows,
    project_unclaimed_url_model,
};
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length, Widget};

use crate::media::MediaCache;
use crate::page_layout::PageLayout;
use crate::search_bar::TabSearchState;
use crate::theme::AppPalette;
use crate::toolbar::toolbar_button;
use crate::universal_card::UniversalCardSpec;
use crate::virtual_stream::{
    VirtualStreamConfig, VirtualStreamController, VirtualStreamMessage,
};

/// Stable scrollable widget [`iced::widget::Id`] for a `Container`'s `UnifiedFeed`.
pub fn unified_feed_scroller_id(container_id: TabId) -> iced::widget::Id {
    iced::widget::Id::from(format!("unified_feed_scroller_{container_id}"))
}

/// Stable outer card widget [`iced::widget::Id`] for item `index` inside a `Container`'s `UnifiedFeed`.
pub fn unified_feed_card_id(container_id: TabId, index: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("unified_feed_card_{container_id}_{index}"))
}

/// Stable source badge button container [`iced::widget::Id`] for item `index` inside a `Container`'s `UnifiedFeed`.
pub fn unified_feed_badge_id(container_id: TabId, index: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("unified_feed_badge_{container_id}_{index}"))
}

/// Stable `"Open →"` button container [`iced::widget::Id`] for item `index` inside a `Container`'s `UnifiedFeed`.
pub fn unified_feed_open_btn_id(container_id: TabId, index: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("unified_feed_open_btn_{container_id}_{index}"))
}

/// Messages emitted by built-in `Blank`, `Container` (Overview & Unified Feed), Dormant Plugin,
/// and Unclaimed URL views.
#[derive(Debug, Clone)]
pub enum DefaultViewMessage {
    FocusChild(TabId),
    FolderOverviewScrolled(TabId, f32),
    CloseChild(TabId),
    OpenNewChildTab,
    FocusUrlBar,
    SetContainerMode(TabId, ContainerViewMode),
    ToggleFeedSortOrder,
    ToggleFeedMediaOnly,
    ToggleFeedCardSelection {
        container_id: TabId,
        item_key: u64,
    },
    ClearFeedSelection(TabId),
    ToggleFeedSelectedOnly(TabId),
    SetUnifiedFeedFilterQuery {
        container_id: TabId,
        query: String,
    },
    ToggleFeedFilterStub {
        container_id: TabId,
        item_key: u64,
    },
    RefreshUnifiedFeed(TabId),
    RevealFeedSensitive {
        container_id: TabId,
        item_key: u64,
        tile_idx: u8,
    },
    PlayFeedMediaExternal {
        target: String,
        is_file: bool,
    },
    OpenFeedItem {
        source_tab_id: TabId,
        target_url: String,
    },
    OpenFeedItemBackground {
        source_tab_id: TabId,
        target_url: String,
    },
    UnifiedFeedStream {
        container_id: TabId,
        message: VirtualStreamMessage<u8>,
    },
    EnablePlugin(String),
    OpenSettingsSection(String),
    OpenExplicitFallbackBrowser(String),
}

/// Built-in default surface for a `ShellTabKind::Blank` tab rendered from a [`BlankTabViewModel`].
pub fn view_blank_tab_from_model<'a>(
    model: &BlankTabViewModel,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let heading = model.heading;
    let subtitle = model.subtitle.clone();
    let open_url_btn = toolbar_button(
        model.open_url_label,
        &p,
        DefaultViewMessage::FocusUrlBar,
    );

    let heading_el: Element<'a, DefaultViewMessage> = if model.is_private {
        crate::icons::icon_label(
            scry_core::IconId::Mask,
            20.0,
            p.text_primary,
            heading,
            22.0,
            p.text_primary,
        )
    } else {
        text(heading).size(22).color(p.text_primary).boxed()
    };

    let card = container(
        column![
            heading_el,
            text(subtitle).size(13).color(p.text_secondary),
            Space::new().height(Length::Fixed(8.0)),
            open_url_btn,
        ]
        .spacing(8)
        .align_x(Alignment::Center),
    )
    .padding([28, 36])
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_surface.into()),
        border: iced::Border {
            color: p.border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    });

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_base.into()),
            ..Default::default()
        })
        .boxed()
}

/// Built-in default surface for a `ShellTabKind::Blank` tab.
pub fn view_blank_tab<'a>(
    is_private: bool,
    url_hint: &'a str,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let model = project_blank_tab_model(is_private, url_hint);
    view_blank_tab_from_model(&model, palette)
}

/// Non-destructive dormant tab placeholder rendered from a [`DormantPluginViewModel`].
pub fn view_dormant_plugin_tab_from_model<'a>(
    model: &DormantPluginViewModel,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let actions = row![
        toolbar_button(
            model.enable_label,
            &p,
            DefaultViewMessage::EnablePlugin(model.plugin_id.clone()),
        ),
        toolbar_button(
            model.manage_label,
            &p,
            DefaultViewMessage::OpenSettingsSection(model.manage_section.to_string()),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let card = container(
        column![
            text(model.heading).size(20).color(p.accent_orange),
            text(model.headline.clone()).size(15).color(p.text_primary),
            text(model.subtitle.clone()).size(13).color(p.text_secondary),
            Space::new().height(Length::Fixed(8.0)),
            actions,
        ]
        .spacing(8)
        .align_x(Alignment::Center),
    )
    .padding([28, 36])
    .width(Length::Fixed(560.0))
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_surface.into()),
        border: iced::Border {
            color: p.border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    });

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_base.into()),
            ..Default::default()
        })
        .boxed()
}

/// Non-destructive dormant tab placeholder rendered when a tab's owning plugin is disabled.
pub fn view_dormant_plugin_tab<'a>(
    plugin_id: &str,
    plugin_name: &str,
    tab_title: &str,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let model = project_dormant_plugin_model(plugin_id, plugin_name, tab_title);
    view_dormant_plugin_tab_from_model(&model, palette)
}

/// Safe fallback tab rendered from an [`UnclaimedUrlViewModel`].
pub fn view_unclaimed_url_tab_from_model<'a>(
    model: &UnclaimedUrlViewModel,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let mut action_row: iced::widget::Row<Element<'_, DefaultViewMessage>> =
        row![].spacing(8).align_y(Alignment::Center);
    if model.has_explicit_fallback {
        action_row = action_row.push(toolbar_button(
            model.open_fallback_label,
            &p,
            DefaultViewMessage::OpenExplicitFallbackBrowser(model.url.clone()),
        ));
    }
    action_row = action_row.push(toolbar_button(
        model.configure_fallback_label,
        &p,
        DefaultViewMessage::OpenSettingsSection(model.privacy_section.to_string()),
    ));
    if model.show_manage_plugins {
        action_row = action_row.push(toolbar_button(
            model.manage_plugins_label,
            &p,
            DefaultViewMessage::OpenSettingsSection(model.plugins_section.to_string()),
        ));
    }

    let card = container(
        column![
            row![
                crate::icons::icon(scry_core::IconId::Globe, 18.0, p.text_primary),
                text(model.heading).size(20).color(p.text_primary),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(model.headline.clone()).size(14).color(p.text_secondary),
            text(model.hint).size(12).color(p.text_muted),
            Space::new().height(Length::Fixed(8.0)),
            action_row,
        ]
        .spacing(8)
        .align_x(Alignment::Center),
    )
    .padding([28, 36])
    .width(Length::Fixed(600.0))
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_surface.into()),
        border: iced::Border {
            color: p.border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    });

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_base.into()),
            ..Default::default()
        })
        .boxed()
}

/// Safe fallback tab rendered when CLI/IPC opens a URL unclaimed by any enabled plugin and no
/// explicit fallback browser binary is configured (preventing OS default-browser spawn loops).
pub fn view_unclaimed_url_tab<'a>(
    url: &str,
    has_explicit_fallback: bool,
    is_standalone: bool,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let model = project_unclaimed_url_model(url, has_explicit_fallback, is_standalone);
    view_unclaimed_url_tab_from_model(&model, palette)
}

/// Renders a mode-switcher header bar from a [`ContainerModeBarViewModel`].
pub fn build_container_mode_bar_from_model<'a>(
    model: &ContainerModeBarViewModel,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    build_container_mode_bar_from_model_scaled(model, palette, scry_core::DEFAULT_UI_FONT_SIZE_PT)
}

/// Renders a mode-switcher header bar from a [`ContainerModeBarViewModel`] scaled to `ui_font_size`.
pub fn build_container_mode_bar_from_model_scaled<'a>(
    model: &ContainerModeBarViewModel,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let label_pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    let note_pt = crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size);
    let mut bar: iced::widget::Row<Element<'_, DefaultViewMessage>> =
        row![text("View:").size(label_pt).color(p.text_muted).boxed()]
            .spacing(6)
            .align_y(Alignment::Center);

    for btn in &model.buttons {
        bar = bar.push(crate::toolbar::toolbar_toggle_button_scaled(
            btn.label,
            btn.is_selected,
            &p,
            ui_font_size,
            DefaultViewMessage::SetContainerMode(model.container_id, btn.mode),
        ));
    }
    if let Some(ref note) = model.unprojected_note {
        bar = bar.push(Space::new().width(Length::Fixed(8.0)).boxed());
        bar = bar.push(text(note.clone()).size(note_pt).color(p.text_muted).boxed());
    }

    container(bar)
        .width(Length::Fill)
        .padding([6, 12])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_surface.into()),
            border: iced::Border {
                color: p.border_subtle,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

/// Renders a mode-switcher header bar for `Container` tabs (`Auto`, `Merged Stream`,
/// `Unified Feed`, and `Folder Overview`).
pub fn build_container_mode_bar<'a>(
    container_id: TabId,
    configured_mode: ContainerViewMode,
    resolved_mode: ContainerViewMode,
    can_plugin_merge: bool,
    has_feed_items: bool,
    unprojected_plugin_count: usize,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let mut model = project_container_mode_bar(
        container_id,
        configured_mode,
        can_plugin_merge,
        has_feed_items,
        unprojected_plugin_count,
    );
    model.resolved_mode = resolved_mode;
    model.unprojected_note = (resolved_mode == ContainerViewMode::UnifiedFeed
        && unprojected_plugin_count > 0)
        .then(|| format!("{unprojected_plugin_count} child tab(s) have no feed items yet"));
    build_container_mode_bar_from_model(&model, palette)
}

use scry_runtime::{
    UnifiedFeedCardAction, UnifiedFeedStreamCardCtx, project_unified_feed_card_spec,
    project_unified_feed_stream_card_live,
    unified_feed_est_inner_width as runtime_unified_feed_est_inner_width,
    unified_feed_state_hash, unified_feed_tile_sub_key as uf_tile_sub_key,
};

fn unified_feed_est_inner_width(
    vp_w: f32,
    card_width_mode: CardWidthMode,
    max_card_width: f32,
) -> f32 {
    runtime_unified_feed_est_inner_width(vp_w, 16.0, card_width_mode, max_card_width)
}

fn unified_feed_card_spec<'a>(
    item: &'a FeedItem,
    stub_reason: Option<&'a str>,
    is_matched: bool,
    stream_ctrl: &VirtualStreamController<u8>,
    media_cache: Option<&MediaCache>,
    _est_inner_w: f32,
    max_exp_h: f32,
) -> UniversalCardSpec<'a> {
    project_unified_feed_card_spec(
        item,
        stub_reason,
        is_matched,
        &stream_ctrl.stream,
        media_cache.map(MediaCache::store),
        max_exp_h,
    )
}

/// Computes per-item heights (preferring cached exact measurements from `stream_ctrl`) for
/// viewport focus clamping and scroll updates on a `Container` `UnifiedFeed`.
pub fn estimate_unified_feed_item_heights(
    items: &[FeedItem],
    stream_ctrl: &VirtualStreamController<u8>,
    newest_first: bool,
) -> Vec<f32> {
    estimate_unified_feed_item_heights_with_search(items, stream_ctrl, newest_first, None)
}

/// Computes per-item heights for a `Container` `UnifiedFeed`, accounting for active search
/// highlight state when present.
pub fn estimate_unified_feed_item_heights_with_search(
    items: &[FeedItem],
    stream_ctrl: &VirtualStreamController<u8>,
    newest_first: bool,
    search: Option<&TabSearchState>,
) -> Vec<f32> {
    estimate_unified_feed_item_heights_with_config(
        items,
        stream_ctrl,
        newest_first,
        false,
        CardWidthMode::Fixed,
        860.0,
        search,
        None,
    )
}

/// Computes the extra view-layer state hash mixed into `unified_feed_state_hash` so both
/// `view_container_unified_feed` and `estimate_unified_feed_item_heights_with_extra_hash`
/// produce identical `VirtualStreamConfig::state_hash` keys (preventing `measured_cache`
/// invalidation ping-pong on every `FocusItem` step).
///
/// Returns `0` when all inputs are at their defaults so callers that omit extra view context
/// (e.g. unit tests calling `estimate_unified_feed_item_heights_with_config`) still match the
/// default `view_container_unified_feed` cache key.
#[allow(clippy::too_many_arguments)]
pub fn unified_feed_extra_state_hash(
    collapsed_stub_reasons: &std::collections::HashMap<u64, String>,
    filter_query: &str,
    post_font_size: u16,
    timestamp_display_mode: scry_core::TimestampDisplayMode,
    image_scaling_mode: ImageScalingMode,
    scale_factor: f32,
    hint_hash: u64,
) -> u64 {
    if collapsed_stub_reasons.is_empty()
        && filter_query.is_empty()
        && post_font_size == scry_core::DEFAULT_POST_FONT_SIZE_PT
        && timestamp_display_mode == scry_core::TimestampDisplayMode::default()
        && image_scaling_mode == ImageScalingMode::default()
        && (scale_factor - 1.0).abs() < f32::EPSILON
        && hint_hash == 0
    {
        return 0;
    }
    let mut stub_hasher = std::collections::hash_map::DefaultHasher::new();
    collapsed_stub_reasons.len().hash(&mut stub_hasher);
    let mut stub_xor: u64 = 0;
    for (k, reason) in collapsed_stub_reasons {
        let mut kh = std::collections::hash_map::DefaultHasher::new();
        k.hash(&mut kh);
        reason.hash(&mut kh);
        stub_xor ^= kh.finish();
    }
    stub_xor.hash(&mut stub_hasher);
    filter_query.hash(&mut stub_hasher);
    post_font_size.hash(&mut stub_hasher);
    timestamp_display_mode.hash(&mut stub_hasher);
    image_scaling_mode.hash(&mut stub_hasher);
    scale_factor.to_bits().hash(&mut stub_hasher);
    hint_hash.hash(&mut stub_hasher);
    stub_hasher.finish()
}

/// Computes per-item heights for a `Container` `UnifiedFeed` with explicit [`CardWidthMode`],
/// `max_card_width`, `media_only`, search highlight state, optional [`MediaCache`], and view-layer
/// state hash / stub reasons so `update()` and `view()` share the exact same
/// `VirtualStreamConfig::state_hash`.
#[allow(clippy::too_many_arguments)]
pub fn estimate_unified_feed_item_heights_with_extra_hash(
    items: &[FeedItem],
    stream_ctrl: &VirtualStreamController<u8>,
    newest_first: bool,
    media_only: bool,
    card_width_mode: CardWidthMode,
    max_card_width: f32,
    search: Option<&TabSearchState>,
    media_cache: Option<&MediaCache>,
    collapsed_stub_reasons: Option<&std::collections::HashMap<u64, String>>,
    font_scale: f32,
    extra_state_hash: u64,
) -> Vec<f32> {
    let highlight_query = search
        .filter(|s| s.highlight_enabled && !s.query.trim().is_empty())
        .map(|s| s.query.trim());
    let mut matched_flags = vec![false; items.len()];
    if let Some(q) = highlight_query {
        for m_idx in matching_feed_item_indices(items, q) {
            if let Some(slot) = matched_flags.get_mut(m_idx) {
                *slot = true;
            }
        }
    }

    let vp_w = stream_ctrl.stream.viewport_width.max(320.0);
    let vp_h = stream_ctrl.stream.viewport_height.max(240.0);
    let est_inner_w = unified_feed_est_inner_width(vp_w, card_width_mode, max_card_width);
    let max_exp_h = (vp_h - 140.0).max(240.0);
    let mut cfg = VirtualStreamConfig::new("unified_feed_est");
    cfg.width_mode = card_width_mode;
    cfg.max_card_width = max_card_width;
    cfg.state_hash = unified_feed_state_hash(
        newest_first,
        media_only,
        items,
        highlight_query,
        stream_ctrl.stream.expansion_state_hash() ^ extra_state_hash,
        stream_ctrl.stream.sub_focus,
    );
    stream_ctrl.estimate_card_heights_with_keys(
        items.len(),
        &cfg,
        |idx| items[idx].stable_u64_key(),
        |idx| {
            let item = &items[idx];
            let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
            let stub_reason = collapsed_stub_reasons
                .and_then(|map| map.get(&item.stable_u64_key()))
                .map(String::as_str);
            let mut spec = unified_feed_card_spec(
                item,
                stub_reason,
                is_matched,
                stream_ctrl,
                media_cache,
                est_inner_w,
                max_exp_h,
            );
            spec.font_scale = font_scale;
            spec
        },
    )
}

/// Computes per-item heights for a `Container` `UnifiedFeed` with explicit [`CardWidthMode`],
/// `max_card_width`, `media_only`, search highlight state, and optional [`MediaCache`].
#[allow(clippy::too_many_arguments)]
pub fn estimate_unified_feed_item_heights_with_config(
    items: &[FeedItem],
    stream_ctrl: &VirtualStreamController<u8>,
    newest_first: bool,
    media_only: bool,
    card_width_mode: CardWidthMode,
    max_card_width: f32,
    search: Option<&TabSearchState>,
    media_cache: Option<&MediaCache>,
) -> Vec<f32> {
    estimate_unified_feed_item_heights_with_extra_hash(
        items,
        stream_ctrl,
        newest_first,
        media_only,
        card_width_mode,
        max_card_width,
        search,
        media_cache,
        None,
        1.0,
        0,
    )
}

/// Rendering context for [`view_container_unified_feed`].
pub struct UnifiedFeedViewContext<'a, 'b> {
    pub search: Option<&'b TabSearchState>,
    pub mode_bar: Option<Element<'a, DefaultViewMessage>>,
    pub media_cache: &'b MediaCache,
    pub image_scaling_mode: ImageScalingMode,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub scale_factor: f32,
    pub ui_font_size: u16,
    pub post_font_size: u16,
    pub smooth_wheel_scrolling: bool,
    pub card_width_mode: CardWidthMode,
    pub max_card_width: f32,
    pub media_only: bool,
    pub selected_count: usize,
    pub selected_only: bool,
    pub filter_query: &'a str,
    pub collapsed_stub_reasons: std::collections::HashMap<u64, String>,
    pub child_tab_count: usize,
    pub refresh_wave: scry_core::RefreshWave,
    pub modifiers: iced::keyboard::Modifiers,
    pub is_private: bool,
    pub hint_mode: Option<&'b scry_core::HintModeState>,
    pub palette: AppPalette,
}

struct UnifiedFeedCardBuildContext<'b> {
    container_id: TabId,
    is_private: bool,
    stream: &'b scry_core::VirtualStream<u8>,
    media_cache: &'b MediaCache,
    palette: AppPalette,
    card_width_mode: CardWidthMode,
    max_card_width: f32,
    font_scale: f32,
    timestamp_display_mode: scry_core::TimestampDisplayMode,
    image_scaling_mode: ImageScalingMode,
    scale_factor: f32,
    smooth_wheel: bool,
    modifiers: iced::keyboard::Modifiers,
    highlight_matcher: Option<&'b scry_runtime::CompiledTextMatcher>,
    hint_mode: Option<&'b scry_core::HintModeState>,
    max_exp_h: f32,
    for_screenshot: bool,
}

fn map_unified_feed_card_action(
    action: UnifiedFeedCardAction,
    container_id: TabId,
    idx: usize,
    item_key: u64,
    source_tab_id: TabId,
    target_url: String,
) -> DefaultViewMessage {
    match action {
        UnifiedFeedCardAction::FocusCard => DefaultViewMessage::UnifiedFeedStream {
            container_id,
            message: VirtualStreamMessage::FocusItem {
                index: idx,
                sub_key: None,
            },
        },
        UnifiedFeedCardAction::FocusMediaTile { tile_idx } => {
            DefaultViewMessage::UnifiedFeedStream {
                container_id,
                message: VirtualStreamMessage::FocusItem {
                    index: idx,
                    sub_key: Some(tile_idx),
                },
            }
        }
        UnifiedFeedCardAction::OpenUrl { background: false } => DefaultViewMessage::OpenFeedItem {
            source_tab_id,
            target_url,
        },
        UnifiedFeedCardAction::OpenUrl { background: true } => {
            DefaultViewMessage::OpenFeedItemBackground {
                source_tab_id,
                target_url,
            }
        }
        UnifiedFeedCardAction::FocusSourceTab(tid) => DefaultViewMessage::FocusChild(tid),
        UnifiedFeedCardAction::ToggleSelect => DefaultViewMessage::ToggleFeedCardSelection {
            container_id,
            item_key,
        },
        UnifiedFeedCardAction::ToggleStub => DefaultViewMessage::ToggleFeedFilterStub {
            container_id,
            item_key,
        },
        UnifiedFeedCardAction::OpenQuotedUrl(url) => DefaultViewMessage::OpenFeedItem {
            source_tab_id,
            target_url: url,
        },
        UnifiedFeedCardAction::ActivateMedia {
            tile_idx,
            external: Some((target, is_file)),
        } => {
            let _ = tile_idx;
            DefaultViewMessage::PlayFeedMediaExternal { target, is_file }
        }
        UnifiedFeedCardAction::ActivateMedia {
            tile_idx,
            external: None,
        } => DefaultViewMessage::UnifiedFeedStream {
            container_id,
            message: VirtualStreamMessage::ToggleMedia {
                index: idx,
                item_key,
                sub_key: uf_tile_sub_key(tile_idx),
            },
        },
        UnifiedFeedCardAction::ZoomMedia { tile_idx } => DefaultViewMessage::UnifiedFeedStream {
            container_id,
            message: VirtualStreamMessage::ToggleMediaZoom {
                index: idx,
                item_key,
                sub_key: uf_tile_sub_key(tile_idx),
            },
        },
        UnifiedFeedCardAction::RevealSensitiveMedia { tile_idx } => {
            DefaultViewMessage::RevealFeedSensitive {
                container_id,
                item_key,
                tile_idx,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_unified_feed_card<'a>(
    ctx: &UnifiedFeedCardBuildContext<'_>,
    idx: usize,
    item: &FeedItem,
    outer_w: f32,
    is_focused: bool,
    is_matched: bool,
    stub_reason: Option<&str>,
) -> Element<'a, DefaultViewMessage> {
    let container_id = ctx.container_id;
    let for_screenshot = ctx.for_screenshot;
    let item_key = item.stable_u64_key();
    let spec = project_unified_feed_stream_card_live(
        item,
        &UnifiedFeedStreamCardCtx {
            stub_reason,
            stream: ctx.stream,
            card_width_mode: ctx.card_width_mode,
            max_card_width: ctx.max_card_width,
            max_expanded_height: ctx.max_exp_h,
            timestamp_mode: ctx.timestamp_display_mode,
            is_focused,
            is_matched,
            highlight_matcher: ctx.highlight_matcher,
            for_screenshot,
        },
    );
    let overrides = crate::standard_view::StandardIcedCardOverrides {
        card_id: (!for_screenshot).then(|| unified_feed_card_id(container_id, idx)),
        first_header_chip_id: (!for_screenshot).then(|| unified_feed_badge_id(container_id, idx)),
        first_right_header_pill_id: (!for_screenshot)
            .then(|| unified_feed_open_btn_id(container_id, idx)),
        media_tab_id: Some((!for_screenshot && ctx.is_private).then_some(container_id)),
        outer_width_override: Some(outer_w),
    };
    let media_ctx = crate::standard_view::StandardIcedMediaCtx {
        media_cache: ctx.media_cache,
        image_scaling_mode: ctx.image_scaling_mode,
        scale_factor: ctx.scale_factor,
        smooth_wheel: ctx.smooth_wheel,
        modifiers: ctx.modifiers,
        for_screenshot,
    };
    let source_tab_id = item.source_tab_id;
    let target_url = item.target_url.clone();
    crate::standard_view::render_standard_standalone_card(
        &spec,
        idx,
        "uf",
        container_id,
        outer_w,
        0.0,
        ctx.font_scale,
        for_screenshot,
        &ctx.palette,
        ctx.hint_mode,
        Some(media_ctx),
        None,
        &overrides,
    )
    .map(move |act| {
        map_unified_feed_card_action(
            act,
            container_id,
            idx,
            item_key,
            source_tab_id,
            target_url.clone(),
        )
    })
    .boxed()
}

/// Built-in cross-plugin chronological `UnifiedFeed` surface for `Container` folders, rendered via
/// [`VirtualStreamController`] and [`UniversalCard`].
pub fn view_container_unified_feed<'a>(
    container_id: TabId,
    folder_title: &str,
    items: &[FeedItem],
    newest_first: bool,
    stream_ctrl: &'a VirtualStreamController<u8>,
    ctx: UnifiedFeedViewContext<'a, '_>,
) -> Element<'a, DefaultViewMessage> {
    let p = ctx.palette;
    let media_cache = ctx.media_cache;
    let image_scaling_mode = ctx.image_scaling_mode;
    let timestamp_display_mode = ctx.timestamp_display_mode;
    let scale_factor = ctx.scale_factor;
    let font_scale = scry_core::post_font_scale(ctx.post_font_size);
    let smooth_wheel = ctx.smooth_wheel_scrolling;
    let card_width_mode = ctx.card_width_mode;
    let max_card_width = ctx.max_card_width;
    let media_only = ctx.media_only;
    let selected_count = ctx.selected_count;
    let selected_only = ctx.selected_only;
    let modifiers = ctx.modifiers;
    let sort_label = if newest_first {
        "Sort: Newest"
    } else {
        "Sort: Oldest"
    };
    let title_str = if ctx.child_tab_count > 0 {
        format!("{} ({} tabs)", folder_title, ctx.child_tab_count)
    } else {
        folder_title.to_string()
    };

    let filter_query = ctx.filter_query;
    let collapsed_stub_reasons = ctx.collapsed_stub_reasons;
    let mut toolbar_spec = scry_core::ToolbarSpec::new()
        .title_with_icon(scry_core::IconId::Folder, title_str)
        .push_pill(format!("{} items", items.len()))
        .push_refresh(
            ctx.refresh_wave,
            DefaultViewMessage::RefreshUnifiedFeed(container_id),
        )
        .push_right_toggle(
            Some(scry_core::IconId::Image),
            "Media Only",
            media_only,
            None,
            DefaultViewMessage::ToggleFeedMediaOnly,
        );
    if selected_count > 0 || selected_only {
        toolbar_spec = toolbar_spec
            .push_right_toggle(
                Some(scry_core::IconId::Check),
                format!("Selected ({selected_count})"),
                selected_only,
                None,
                DefaultViewMessage::ToggleFeedSelectedOnly(container_id),
            )
            .push_right_button(
                Some(scry_core::IconId::Xmark),
                "Clear",
                DefaultViewMessage::ClearFeedSelection(container_id),
            );
    }
    toolbar_spec = toolbar_spec
        .push_right_toggle(
            None,
            sort_label,
            false,
            Some(92.0),
            DefaultViewMessage::ToggleFeedSortOrder,
        )
        .push_right_filter(
            Some(container_id),
            "Filter (/regex/i)…",
            filter_query,
            move |query| DefaultViewMessage::SetUnifiedFeedFilterQuery {
                container_id,
                query,
            },
        )
        .push_right_button(None, "+ New Child Tab", DefaultViewMessage::OpenNewChildTab);
    let toolbar = crate::toolbar::view_toolbar_spec_scaled(toolbar_spec, &p, ctx.ui_font_size);

    let body: Element<'a, DefaultViewMessage> = if items.is_empty() {
        let (empty_heading, empty_sub) = if selected_only {
            (
                "No Selected Items",
                "Mark cards or disable the Selected filter to show all items.",
            )
        } else if media_only {
            (
                "No Media Items Match",
                "Disable Media Only or refresh tabs inside this container.",
            )
        } else {
            (
                "No Unified Feed Items Yet",
                "Open or refresh tabs inside this container to populate the cross-plugin timeline.",
            )
        };
        container(
            column![
                text(empty_heading).size(16).color(p.text_primary),
                text(empty_sub).size(13).color(p.text_muted),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .boxed()
    } else {
        let highlight_query = ctx
            .search
            .filter(|s| s.highlight_enabled && !s.query.trim().is_empty())
            .map(|s| s.query.trim());
        let highlight_matcher = highlight_query
            .map(scry_runtime::CompiledTextMatcher::compile_search)
            .unwrap_or_default();
        let mut matched_flags = vec![false; items.len()];
        if let Some(q) = highlight_query {
            for m_idx in matching_feed_item_indices(items, q) {
                if let Some(slot) = matched_flags.get_mut(m_idx) {
                    *slot = true;
                }
            }
        }

        let vp_w = stream_ctrl.stream.viewport_width.max(320.0);
        let vp_h = stream_ctrl.stream.viewport_height.max(240.0);
        let est_inner_w = unified_feed_est_inner_width(vp_w, card_width_mode, max_card_width);
        let max_exp_h = (vp_h - 140.0).max(240.0);

        let focused_idx = stream_ctrl
            .focused_idx()
            .min(items.len().saturating_sub(1));
        let mut cfg = VirtualStreamConfig::new(unified_feed_scroller_id(container_id))
            .focused(Some(focused_idx))
            .with_autoscroll_scope_key(container_id);
        cfg.width_mode = card_width_mode;
        cfg.max_card_width = max_card_width;
        let hint_hash = ctx
            .hint_mode
            .map_or(0u64, scry_core::HintModeState::state_hash);
        let extra_stub_hash = unified_feed_extra_state_hash(
            &collapsed_stub_reasons,
            filter_query,
            ctx.post_font_size,
            timestamp_display_mode,
            image_scaling_mode,
            scale_factor,
            hint_hash,
        );
        cfg.state_hash = unified_feed_state_hash(
            newest_first,
            media_only,
            items,
            highlight_query,
            stream_ctrl.stream.expansion_state_hash() ^ extra_stub_hash,
            stream_ctrl.stream.sub_focus,
        );
        cfg.cache_item_layouts = hint_hash == 0;

        let card_build_ctx = UnifiedFeedCardBuildContext {
            container_id,
            is_private: ctx.is_private,
            stream: &stream_ctrl.stream,
            media_cache,
            palette: p,
            card_width_mode,
            max_card_width,
            font_scale,
            timestamp_display_mode,
            image_scaling_mode,
            scale_factor,
            smooth_wheel,
            modifiers,
            highlight_matcher: Some(&highlight_matcher),
            hint_mode: ctx.hint_mode,
            max_exp_h,
            for_screenshot: false,
        };

        stream_ctrl.view_cards_with_keys(
            items.len(),
            cfg,
            |idx| items[idx].stable_u64_key(),
            |idx| {
                let item = &items[idx];
                let item_key = item.stable_u64_key();
                let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
                let mut spec = unified_feed_card_spec(
                    item,
                    collapsed_stub_reasons.get(&item_key).map(String::as_str),
                    is_matched,
                    stream_ctrl,
                    Some(media_cache),
                    est_inner_w,
                    max_exp_h,
                );
                spec.font_scale = font_scale;
                spec
            },
            |idx, _width_len, outer_w| {
                let item = &items[idx];
                let item_key = item.stable_u64_key();
                let is_focused = idx == focused_idx;
                let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
                let stub_reason = collapsed_stub_reasons.get(&item_key).map(String::as_str);
                build_unified_feed_card(
                    &card_build_ctx,
                    idx,
                    item,
                    outer_w,
                    is_focused,
                    is_matched,
                    stub_reason,
                )
            },
            move |message| DefaultViewMessage::UnifiedFeedStream {
                container_id,
                message,
            },
        )
    };

    let full_body = wrap_with_stable_mode_bar(ctx.mode_bar, body);

    PageLayout::view(toolbar, full_body, &p)
}

fn wrap_with_stable_mode_bar<'a>(
    mode_bar: Option<Element<'a, DefaultViewMessage>>,
    body: Element<'a, DefaultViewMessage>,
) -> Element<'a, DefaultViewMessage> {
    // Always keep `body` at child index 1 so toggling `mode_bar` preserves `scrollable` state.
    let mode_bar_slot: Element<'a, DefaultViewMessage> = match mode_bar {
        Some(bar) => container(bar).width(Length::Fill).boxed(),
        None => container(Space::new().height(Length::Fixed(0.0)))
            .width(Length::Fill)
            .boxed(),
    };
    column![mode_bar_slot, body]
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

/// Built-in default overview surface for a `ShellTabKind::Container` folder tab.
pub fn view_container_overview<'a, R: RouteMeta + Clone>(
    container_id: TabId,
    tab_tree: &'a TabTree<R>,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    view_container_overview_with_bar(container_id, tab_tree, None, palette)
}

pub fn view_container_overview_with_bar<'a, R: RouteMeta + Clone>(
    container_id: TabId,
    tab_tree: &'a TabTree<R>,
    mode_bar: Option<Element<'a, DefaultViewMessage>>,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    view_container_overview_with_bar_and_scroll(container_id, tab_tree, mode_bar, false, palette)
}

/// Per-container `scrollable` widget ID for `FolderOverview` tabs.
pub fn folder_overview_scroller_id(container_id: TabId) -> iced::widget::Id {
    iced::widget::Id::from(format!("scry_folder_overview_scroller_{container_id}"))
}

pub fn view_container_overview_from_rows<'a>(
    container_id: TabId,
    folder_title: &str,
    rows: &[FolderOverviewChildModel],
    mode_bar: Option<Element<'a, DefaultViewMessage>>,
    smooth_wheel_scrolling: bool,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    view_container_overview_from_rows_scaled(
        container_id,
        folder_title,
        rows,
        mode_bar,
        smooth_wheel_scrolling,
        scry_core::DEFAULT_UI_FONT_SIZE_PT,
        palette,
    )
}

pub fn view_container_overview_from_rows_scaled<'a>(
    container_id: TabId,
    folder_title: &str,
    rows: &[FolderOverviewChildModel],
    mode_bar: Option<Element<'a, DefaultViewMessage>>,
    smooth_wheel_scrolling: bool,
    ui_font_size: u16,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let toolbar = crate::toolbar::view_toolbar_spec_scaled(
        scry_core::ToolbarSpec::new()
            .title_with_icon(scry_core::IconId::Folder, folder_title)
            .push_pill(format!("{} child tabs", rows.len()))
            .push_right_button(None, "+ New Child Tab", DefaultViewMessage::OpenNewChildTab),
        palette,
        ui_font_size,
    );

    let empty_heading_pt = crate::toolbar::scaled_toolbar_pt(16.0, ui_font_size);
    let sub_pt = crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size);
    let row_title_pt = crate::toolbar::scaled_toolbar_pt(14.0, ui_font_size);
    let row_uri_pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    let row_badge_pt = crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size);
    let content_body: Element<'a, DefaultViewMessage> = if rows.is_empty() {
        container(
            column![
                text("Empty Container").size(empty_heading_pt).color(p.text_primary),
                text("Drag tabs into this container or open a new child tab.")
                    .size(sub_pt)
                    .color(p.text_muted),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .boxed()
    } else {
        let mut list_col: iced::widget::Column<Element<'_, DefaultViewMessage>> =
            column![].spacing(6).padding(16);

        for child in rows {
            let child_id = child.tab_id;
            let uri_hint = child.canonical_uri.clone().unwrap_or_default();

            let mut row_items: iced::widget::Row<Element<'_, DefaultViewMessage>> =
                row![].spacing(8).align_y(Alignment::Center);

            if child.depth > 0 {
                row_items = row_items.push(
                    Space::new()
                        .width(Length::Fixed((child.depth as f32) * 16.0))
                        .boxed(),
                );
            }

            let child_icon_el: Element<'a, DefaultViewMessage> =
                crate::icons::icon(child.icon_id, sub_pt, p.text_primary);
            let focus_btn = button(
                row![
                    child_icon_el,
                    text(child.title.clone()).size(row_title_pt).color(p.text_primary),
                    text(uri_hint).size(row_uri_pt).color(p.text_muted),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .style(move |_theme, status| iced::widget::button::Style {
                background: Some(
                    if matches!(status, iced::widget::button::Status::Hovered) {
                        p.bg_card_hover
                    } else {
                        p.bg_card
                    }
                    .into(),
                ),
                text_color: p.text_primary,
                border: iced::Border {
                    color: if matches!(status, iced::widget::button::Status::Hovered) {
                        p.accent
                    } else {
                        p.border_color
                    },
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .on_press(DefaultViewMessage::FocusChild(child_id));

            row_items = row_items.push(focus_btn.boxed());

            if let Some(ref badge) = child.badge {
                let (bg, fg, border_col) = crate::sidebar::sidebar_badge_style(&p, badge.kind);
                let pill = container(text(badge.label.clone()).size(row_badge_pt).color(fg))
                    .padding([3, 7])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(bg.into()),
                        border: iced::Border {
                            radius: 10.0.into(),
                            width: if border_col.is_some() { 1.0 } else { 0.0 },
                            color: border_col.unwrap_or(iced::Color::TRANSPARENT),
                        },
                        ..Default::default()
                    });
                row_items = row_items.push(pill.boxed());
            }

            let close_btn = crate::icons::with_tooltip(
                button(crate::icons::icon(scry_core::IconId::Xmark, 12.0, p.danger))
                    .padding([6, 10])
                    .style(move |_theme, status| {
                        let hov = matches!(status, iced::widget::button::Status::Hovered);
                        iced::widget::button::Style {
                            background: Some(
                                if hov { p.bg_card_hover } else { p.bg_card }.into(),
                            ),
                            border: iced::Border {
                                color: if hov { p.danger } else { p.border_color },
                                width: 1.0,
                                radius: 6.0.into(),
                            },
                            ..Default::default()
                        }
                    })
                    .on_press(DefaultViewMessage::CloseChild(child_id))
                    .boxed(),
                "Close Tab",
                &p,
            );

            row_items = row_items.push(close_btn);
            list_col = list_col.push(row_items.boxed());
        }

        crate::scroll_ops::autoscroll_scrollable_keyed(
            container_id,
            scrollable(list_col)
                .id(folder_overview_scroller_id(container_id))
                .on_scroll(move |scroll| {
                    DefaultViewMessage::FolderOverviewScrolled(
                        container_id,
                        scroll.viewport.absolute_offset().y,
                    )
                })
                .smooth_scroll(smooth_wheel_scrolling)
                .height(Length::Fill),
        )
    };

    let full_body = wrap_with_stable_mode_bar(mode_bar, content_body);

    PageLayout::view(toolbar, full_body, palette)
}

pub fn view_container_overview_with_bar_and_scroll<'a, R: RouteMeta + Clone>(
    container_id: TabId,
    tab_tree: &'a TabTree<R>,
    mode_bar: Option<Element<'a, DefaultViewMessage>>,
    smooth_wheel_scrolling: bool,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let folder_title = tab_tree
        .nodes
        .get(&container_id)
        .map(|n| n.title.clone())
        .unwrap_or_else(|| "Container".to_string());
    let rows = project_folder_overview_rows(tab_tree, container_id);
    view_container_overview_from_rows(
        container_id,
        &folder_title,
        &rows,
        mode_bar,
        smooth_wheel_scrolling,
        palette,
    )
}
