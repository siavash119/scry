use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use scry_core::{
    CardWidthMode, CollapsedCardStubSpec, ContainerViewMode, FeedItem, FeedMediaAttachment, FeedMediaLayout, ImageScalingMode, MAX_CARD_MEDIA_GRID_TILES, RouteMeta,
    TabId, TabTree, UNIFIED_FEED_THUMB_MAX_BOX,
};
use scry_runtime::{
    BlankTabViewModel, ContainerModeBarViewModel, DormantPluginViewModel, FolderOverviewChildModel,
    UnclaimedUrlViewModel, matching_feed_item_indices, project_blank_tab_model,
    project_container_mode_bar, project_dormant_plugin_model, project_folder_overview_rows,
    project_unclaimed_url_model,
};
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length, Padding, Widget};

use crate::media::{CardMedia, CardMediaKind, MediaCache};
use crate::media_grid::{CardMediaGrid, CardMediaGridTile};
use crate::page_layout::PageLayout;
use crate::search_bar::TabSearchState;
use crate::selectable_text::SelectableBodyStyle;
use crate::theme::AppPalette;
use crate::toolbar::{toolbar_button, toolbar_toggle_button};
use crate::universal_card::{
    UniversalCard, UniversalCardSpec, universal_card_action_button, universal_card_clickable_pill,
    universal_card_pill,
};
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

    let card = container(
        column![
            text(heading).size(22).color(p.text_primary),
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
            text(model.heading).size(20).color(p.text_primary),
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
    let p = *palette;
    let mut bar: iced::widget::Row<Element<'_, DefaultViewMessage>> =
        row![text("View:").size(12).color(p.text_muted).boxed()]
            .spacing(6)
            .align_y(Alignment::Center);

    for btn in &model.buttons {
        bar = bar.push(toolbar_toggle_button(
            btn.label,
            btn.is_selected,
            &p,
            DefaultViewMessage::SetContainerMode(model.container_id, btn.mode),
        ));
    }
    if let Some(ref note) = model.unprojected_note {
        bar = bar.push(Space::new().width(Length::Fixed(8.0)).boxed());
        bar = bar.push(text(note.clone()).size(11).color(p.text_muted).boxed());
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
    UnifiedFeedMediaKind, project_unified_feed_card_spec, unified_feed_attachment_media_kind,
    unified_feed_est_inner_width as runtime_unified_feed_est_inner_width,
    unified_feed_header_text, unified_feed_state_hash, unified_feed_stub_subject,
    unified_feed_sub_header_lines, unified_feed_tile_sub_key as uf_tile_sub_key,
};

fn uf_attachment_card_media_kind(att: &FeedMediaAttachment) -> CardMediaKind {
    match unified_feed_attachment_media_kind(att) {
        UnifiedFeedMediaKind::StaticImage => CardMediaKind::StaticImage,
        UnifiedFeedMediaKind::AnimatedGif => CardMediaKind::AnimatedGif,
        UnifiedFeedMediaKind::Video { badge_label } => CardMediaKind::Video { badge_label },
    }
}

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
    let max_exp_h = (vp_h * 0.82).clamp(200.0, 560.0);
    let mut cfg = VirtualStreamConfig::new("unified_feed_est");
    cfg.width_mode = card_width_mode;
    cfg.max_card_width = max_card_width;
    cfg.state_hash = unified_feed_state_hash(
        newest_first,
        media_only,
        items,
        highlight_query,
        stream_ctrl.stream.expansion_state_hash(),
        stream_ctrl.stream.sub_focus,
    );
    stream_ctrl.estimate_card_heights_with_keys(
        items.len(),
        &cfg,
        |idx| items[idx].stable_u64_key(),
        |idx| {
            let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
            unified_feed_card_spec(
                &items[idx],
                None,
                is_matched,
                stream_ctrl,
                media_cache,
                est_inner_w,
                max_exp_h,
            )
        },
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
    pub hint_mode: Option<&'b scry_core::HintModeState>,
    pub palette: AppPalette,
}

struct UnifiedFeedCardBuildContext<'a, 'b> {
    container_id: TabId,
    stream: &'b scry_core::VirtualStream<u8>,
    live_stream_ctrl: Option<&'a VirtualStreamController<u8>>,
    media_cache: &'b MediaCache,
    palette: AppPalette,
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

#[allow(clippy::too_many_arguments)]
fn build_unified_feed_card<'a>(
    ctx: &UnifiedFeedCardBuildContext<'a, '_>,
    idx: usize,
    item: &FeedItem,
    width_len: Length,
    outer_w: f32,
    is_focused: bool,
    is_matched: bool,
    stub_reason: Option<&str>,
) -> Element<'a, DefaultViewMessage> {
    let p = ctx.palette;
    let container_id = ctx.container_id;
    let font_scale = ctx.font_scale;
    let for_screenshot = ctx.for_screenshot;
    let item_key = item.stable_u64_key();

    if let Some(reason) = stub_reason
        && !ctx.stream.is_filter_stub_expanded(item_key)
    {
        let stub_spec = CollapsedCardStubSpec::new(
            unified_feed_stub_subject(item),
            Some(Cow::Owned(reason.to_string())),
        );
        let mut card = UniversalCard::new(idx, &p)
            .width(width_len)
            .font_scale(font_scale)
            .for_screenshot(for_screenshot);
        if !for_screenshot {
            card = card
                .id(unified_feed_card_id(container_id, idx))
                .focused(is_focused)
                .matched(is_matched);
        }
        return card
            .collapsed_stub(
                stub_spec,
                DefaultViewMessage::ToggleFeedFilterStub {
                    container_id,
                    item_key,
                },
            )
            .into_element();
    }

    let badge_str = scry_runtime::format_unified_feed_source_badge(item);
    let time_str = scry_runtime::unified_feed_timestamp_display(item, ctx.timestamp_display_mode);

    let semantic_border = if item.is_highlighted {
        Some((p.accent_orange, 2.0))
    } else if !for_screenshot && item.is_unread {
        Some((p.accent, 1.5))
    } else {
        None
    };

    let badge_el = if for_screenshot {
        universal_card_pill(badge_str, &p)
    } else {
        container(universal_card_clickable_pill(
            badge_str,
            DefaultViewMessage::FocusChild(item.source_tab_id),
            &p,
        ))
        .id(unified_feed_badge_id(container_id, idx))
        .boxed()
    };

    let mut card = UniversalCard::new(idx, &p)
        .width(width_len)
        .font_scale(font_scale)
        .for_screenshot(for_screenshot)
        .semantic_border(semantic_border);

    if !for_screenshot {
        let is_selected = ctx.stream.is_card_selected(item_key);
        card = card
            .id(unified_feed_card_id(container_id, idx))
            .focused(is_focused)
            .matched(is_matched)
            .modifiers(ctx.modifiers)
            .selectable(
                is_selected,
                DefaultViewMessage::ToggleFeedCardSelection {
                    container_id,
                    item_key,
                },
            )
            .expanded_filter_stub_maybe(stub_reason.map(|_| {
                DefaultViewMessage::ToggleFeedFilterStub {
                    container_id,
                    item_key,
                }
            }))
            .on_press(DefaultViewMessage::UnifiedFeedStream {
                container_id,
                message: VirtualStreamMessage::FocusItem {
                    index: idx,
                    sub_key: None,
                },
            })
            .on_middle_press(DefaultViewMessage::OpenFeedItemBackground {
                source_tab_id: item.source_tab_id,
                target_url: item.target_url.clone(),
            });
    }

    card = card.push_header_item(badge_el);

    if let Some(ref handle) = item.handle_or_subtitle {
        if let Some(ref a) = item.author
            && !a.is_empty()
        {
            card = card.push_header_item(
                text(a.clone())
                    .size(13.5 * font_scale)
                    .color(p.text_primary)
                    .boxed(),
            );
        }
        if !handle.is_empty() {
            card = card.push_header_item(
                text(handle.clone())
                    .size(12.5 * font_scale)
                    .color(p.text_secondary)
                    .boxed(),
            );
        }
        if let Some(ref t) = item.title
            && !t.is_empty()
        {
            let title_ranges = if !for_screenshot && is_matched {
                ctx.highlight_matcher
                    .map(|m| m.find_ranges(t))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            if !title_ranges.is_empty() {
                let spans = scry_core::split_spans_with_match_ranges(
                    vec![scry_core::RichTextSpan::<()>::plain(t.clone())],
                    &title_ranges,
                );
                let built = crate::rich_text::build_iced_rich_text_spans(
                    &spans, p.accent, &p, false,
                );
                card = card.push_header_item(
                    iced::widget::rich_text(built)
                        .size(13.5 * font_scale)
                        .color(p.accent)
                        .boxed(),
                );
            } else {
                card = card.push_header_item(
                    text(t.clone())
                        .size(13.5 * font_scale)
                        .color(p.accent)
                        .boxed(),
                );
            }
        }
    } else {
        let hdr_txt = unified_feed_header_text(item);
        let hdr_ranges = if !for_screenshot && is_matched {
            ctx.highlight_matcher
                .map(|m| m.find_ranges(&hdr_txt))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if !hdr_ranges.is_empty() {
            let spans = scry_core::split_spans_with_match_ranges(
                vec![scry_core::RichTextSpan::<()>::plain(hdr_txt)],
                &hdr_ranges,
            );
            let built =
                crate::rich_text::build_iced_rich_text_spans(&spans, p.accent, &p, false);
            card = card.push_header_item(
                iced::widget::rich_text(built)
                    .size(13.5 * font_scale)
                    .color(p.accent)
                    .boxed(),
            );
        } else {
            card = card.push_header_item(
                text(hdr_txt)
                    .size(13.5 * font_scale)
                    .color(p.accent)
                    .boxed(),
            );
        }
    }

    if !time_str.is_empty() {
        card = card.push_header_item(
            text(time_str)
                .size(11.5 * font_scale)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(p.text_muted)
                .boxed(),
        );
    }
    for hb in &item.header_badges {
        card = card.push_header_item(universal_card_pill(hb.clone(), &p));
    }

    if !for_screenshot {
        if let Some(badge) = ctx
            .hint_mode
            .and_then(|hm| hm.badge_for(&format!("uf:target:{item_key}")))
        {
            card = card.push_right_header_item(crate::hint_mode::view_hint_badge(badge, &p));
        }
        let open_btn = container(universal_card_action_button(
            "Open →",
            Some(DefaultViewMessage::OpenFeedItem {
                source_tab_id: item.source_tab_id,
                target_url: item.target_url.clone(),
            }),
            &p,
        ))
        .id(unified_feed_open_btn_id(container_id, idx))
        .boxed();
        card = card.push_right_header_item(open_btn);
    }

    for sub_line in unified_feed_sub_header_lines(item) {
        card = card.push_sub_header(
            text(sub_line)
                .size(11.5 * font_scale)
                .color(p.text_secondary)
                .boxed(),
        );
    }

    if !item.body_summary.is_empty() {
        let body_el = if for_screenshot {
            text(item.body_summary.clone())
                .size(13.0 * font_scale)
                .color(p.text_primary)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .boxed()
        } else {
            let body_ranges = if is_matched {
                ctx.highlight_matcher
                    .map(|m| m.find_ranges(&item.body_summary))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            if !body_ranges.is_empty() {
                let spans = scry_core::split_spans_with_match_ranges(
                    vec![scry_core::RichTextSpan::<()>::plain(
                        item.body_summary.clone(),
                    )],
                    &body_ranges,
                );
                let built = crate::rich_text::build_iced_rich_text_spans(
                    &spans,
                    p.text_primary,
                    &p,
                    false,
                );
                iced::widget::rich_text(built)
                    .size(13.0 * font_scale)
                    .color(p.text_primary)
                    .width(Length::Fill)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .selectable(true)
                    .boxed()
            } else if let Some(stream_ctrl) = ctx.live_stream_ctrl {
                stream_ctrl.selectable_body(
                    idx,
                    item_key,
                    None,
                    &item.body_summary,
                    SelectableBodyStyle::new(&p, font_scale, 13.0),
                    move |message| DefaultViewMessage::UnifiedFeedStream {
                        container_id,
                        message,
                    },
                )
            } else {
                text(item.body_summary.clone())
                    .size(13.0 * font_scale)
                    .color(p.text_primary)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .boxed()
            }
        };
        card = card.body(body_el);
    }

    let eff_media = item.effective_media();
    if !eff_media.is_empty() {
        let inner_w = (outer_w - 28.0).max(160.0);
        if item.media_layout == FeedMediaLayout::PostBodyGrid {
            let mut grid = CardMediaGrid::for_item(item_key)
                .layout_bounds(inner_w, ctx.max_exp_h)
                .after_body(true);
            for (t_idx, att) in eff_media.iter().take(MAX_CARD_MEDIA_GRID_TILES).enumerate() {
                let tile_u8 = t_idx as u8;
                let sub_opt = uf_tile_sub_key(tile_u8);
                let exp = ctx
                    .stream
                    .media_expansion_mode(item_key, sub_opt.as_ref());
                let blurred = att.sensitive_blurred
                    && !ctx
                        .stream
                        .is_sensitive_revealed(item_key, Some(&tile_u8));
                let mut tile = CardMediaGridTile::for_item_tile(item_key, t_idx)
                    .thumbnail_maybe(att.thumbnail.clone())
                    .full_media_maybe(att.full_media.clone())
                    .thumbnail_dims(att.thumb_dims)
                    .natural_dims(att.natural_dims)
                    .kind(att.kind)
                    .expansion_mode(exp)
                    .sensitive_blurred(blurred);

                if !for_screenshot {
                    let is_sub = is_focused && ctx.stream.sub_focus == Some(tile_u8);
                    let press_msg = if blurred {
                        DefaultViewMessage::RevealFeedSensitive {
                            container_id,
                            item_key,
                            tile_idx: tile_u8,
                        }
                    } else {
                        match scry_runtime::resolve_feed_media_click_action(att, item) {
                            scry_runtime::UnifiedFeedMediaClickAction::PlayExternal {
                                target,
                                is_file,
                            } => DefaultViewMessage::PlayFeedMediaExternal { target, is_file },
                            scry_runtime::UnifiedFeedMediaClickAction::ToggleInline => {
                                DefaultViewMessage::UnifiedFeedStream {
                                    container_id,
                                    message: VirtualStreamMessage::ToggleMedia {
                                        index: idx,
                                        item_key,
                                        sub_key: sub_opt,
                                    },
                                }
                            }
                        }
                    };
                    tile = tile
                        .sub_focused(is_sub)
                        .on_press(press_msg)
                        .on_toggle_zoom(DefaultViewMessage::UnifiedFeedStream {
                            container_id,
                            message: VirtualStreamMessage::ToggleMediaZoom {
                                index: idx,
                                item_key,
                                sub_key: sub_opt,
                            },
                        })
                        .on_reveal_sensitive(DefaultViewMessage::RevealFeedSensitive {
                            container_id,
                            item_key,
                            tile_idx: tile_u8,
                        });
                }
                grid = grid.push_tile(tile);
            }
            card = card.card_media_grid(grid.build(ctx.media_cache, &p));
        } else {
            let multi_count = eff_media.len();
            for (att_idx, att) in eff_media.iter().enumerate() {
                let tile_u8 = att_idx.min(u8::MAX as usize) as u8;
                let sub_opt = uf_tile_sub_key(tile_u8);
                let exp = ctx
                    .stream
                    .media_expansion_mode(item_key, sub_opt.as_ref());
                let full_or_thumb = att.full_media.clone().or_else(|| att.thumbnail.clone());
                let mut media_builder = CardMedia::for_item_attachment(item_key, att_idx)
                    .thumbnail_maybe(att.thumbnail.clone())
                    .full_media_maybe(full_or_thumb)
                    .thumbnail_dims(att.thumb_dims)
                    .natural_dims(att.natural_dims)
                    .kind(uf_attachment_card_media_kind(att))
                    .max_thumbnail_box(UNIFIED_FEED_THUMB_MAX_BOX)
                    .expansion_mode(exp)
                    .image_scaling_mode(ctx.image_scaling_mode)
                    .scale_factor(ctx.scale_factor)
                    .layout_bounds(inner_w, ctx.max_exp_h);

                if !for_screenshot {
                    let toggle_msg = match scry_runtime::resolve_feed_media_click_action(att, item) {
                        scry_runtime::UnifiedFeedMediaClickAction::PlayExternal {
                            target,
                            is_file,
                        } => DefaultViewMessage::PlayFeedMediaExternal { target, is_file },
                        scry_runtime::UnifiedFeedMediaClickAction::ToggleInline => {
                            DefaultViewMessage::UnifiedFeedStream {
                                container_id,
                                message: VirtualStreamMessage::ToggleMedia {
                                    index: idx,
                                    item_key,
                                    sub_key: sub_opt,
                                },
                            }
                        }
                    };
                    media_builder = media_builder
                        .smooth_wheel_scrolling(ctx.smooth_wheel)
                        .modifiers(ctx.modifiers)
                        .on_toggle(toggle_msg)
                        .on_toggle_zoom(DefaultViewMessage::UnifiedFeedStream {
                            container_id,
                            message: VirtualStreamMessage::ToggleMediaZoom {
                                index: idx,
                                item_key,
                                sub_key: sub_opt,
                            },
                        });
                }

                let built_media = media_builder.build(ctx.media_cache, &p);
                let is_active_slot =
                    !for_screenshot && multi_count > 1 && is_focused && ctx.stream.sub_focus == Some(tile_u8);
                let on_select = (!for_screenshot && multi_count > 1).then_some(
                    DefaultViewMessage::UnifiedFeedStream {
                        container_id,
                        message: VirtualStreamMessage::FocusItem {
                            index: idx,
                            sub_key: Some(tile_u8),
                        },
                    },
                );
                card = card.push_card_media(built_media, is_active_slot, on_select);
            }
        }
    }

    if let Some(ref qc) = item.quoted_card {
        let p_copy = p;
        let q_content = column![
            text(qc.author_label.clone())
                .size(12.0 * font_scale)
                .color(p.text_primary)
                .boxed(),
            text(qc.body_text.clone())
                .size(12.5 * font_scale)
                .color(p.text_secondary)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .boxed(),
        ]
        .spacing(4)
        .width(Length::Fill);

        let quote_el = if for_screenshot {
            container(q_content)
                .padding(Padding::from([8.0, 10.0]))
                .width(Length::Fill)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p_copy.bg_input.into()),
                    border: iced::Border {
                        color: p_copy.border_color,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                })
                .boxed()
        } else {
            let q_target = if qc.target_url.trim().is_empty() {
                item.target_url.clone()
            } else {
                qc.target_url.clone()
            };
            button(q_content)
                .padding(Padding::from([8.0, 10.0]))
                .width(Length::Fill)
                .style(move |_theme, status| {
                    let hov = matches!(
                        status,
                        iced::widget::button::Status::Hovered
                            | iced::widget::button::Status::Pressed
                    );
                    iced::widget::button::Style {
                        background: Some(
                            if hov {
                                p_copy.bg_card_hover
                            } else {
                                p_copy.bg_input
                            }
                            .into(),
                        ),
                        text_color: p_copy.text_primary,
                        border: iced::Border {
                            color: if hov {
                                p_copy.accent
                            } else {
                                p_copy.border_color
                            },
                            width: 1.0,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    }
                })
                .on_press(DefaultViewMessage::OpenFeedItem {
                    source_tab_id: item.source_tab_id,
                    target_url: q_target,
                })
                .boxed()
        };
        card = card.push_extra_child(quote_el);
    }

    if !item.footer_badges.is_empty() {
        let pills: Vec<Element<'a, DefaultViewMessage>> = item
            .footer_badges
            .iter()
            .map(|fb| universal_card_pill(fb.clone(), &p))
            .collect();
        card = card.footer(
            row(pills)
                .spacing(8)
                .align_y(Alignment::Center)
                .wrap()
                .boxed(),
        );
    }

    card.into_element()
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
    let toolbar = crate::toolbar::view_toolbar_spec(toolbar_spec, &p);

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
        let max_exp_h = (vp_h * 0.82).clamp(200.0, 560.0);

        let focused_idx = stream_ctrl
            .focused_idx()
            .min(items.len().saturating_sub(1));
        let mut cfg = VirtualStreamConfig::new(unified_feed_scroller_id(container_id))
            .focused(Some(focused_idx));
        cfg.width_mode = card_width_mode;
        cfg.max_card_width = max_card_width;
        let hint_hash = ctx
            .hint_mode
            .map_or(0u64, scry_core::HintModeState::state_hash);
        let extra_stub_hash = if collapsed_stub_reasons.is_empty()
            && filter_query.is_empty()
            && ctx.post_font_size == scry_core::DEFAULT_POST_FONT_SIZE_PT
            && hint_hash == 0
        {
            0
        } else {
            let mut stub_hasher = std::collections::hash_map::DefaultHasher::new();
            collapsed_stub_reasons.len().hash(&mut stub_hasher);
            filter_query.hash(&mut stub_hasher);
            ctx.post_font_size.hash(&mut stub_hasher);
            hint_hash.hash(&mut stub_hasher);
            stub_hasher.finish()
        };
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
            stream: &stream_ctrl.stream,
            live_stream_ctrl: Some(stream_ctrl),
            media_cache,
            palette: p,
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
            |idx, width_len, outer_w| {
                let item = &items[idx];
                let item_key = item.stable_u64_key();
                let is_focused = idx == focused_idx;
                let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
                let stub_reason = collapsed_stub_reasons.get(&item_key).map(String::as_str);
                build_unified_feed_card(
                    &card_build_ctx,
                    idx,
                    item,
                    width_len,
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

/// Builds chrome-free [`UniversalCard`] elements (`for_screenshot(true)`, no checkboxes, focus
/// borders, or `"Open →"` buttons) for offscreen `UnifiedFeed` screenshot rasterization.
pub fn build_unified_feed_screenshot_cards<'a>(
    job: &'a scry_runtime::UnifiedFeedScreenshotJob,
    media_cache: &'a MediaCache,
    palette: &AppPalette,
) -> (Vec<Element<'a, ()>>, f32) {
    let p = *palette;
    let vp_w = job.render_width.max(320.0);
    let vp_h = job.render_height.max(240.0);
    let est_inner_w = unified_feed_est_inner_width(vp_w, job.card_width_mode, job.max_card_width);
    let max_exp_h = (vp_h * 0.82).clamp(200.0, 560.0);
    let font_scale = job.font_scale.clamp(0.5, 3.0);

    let mut temp_ctrl = VirtualStreamController::<u8>::new();
    temp_ctrl.stream = job.stream.clone();

    let card_build_ctx = UnifiedFeedCardBuildContext {
        container_id: 0,
        stream: &job.stream,
        live_stream_ctrl: None,
        media_cache,
        palette: p,
        font_scale,
        timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
        image_scaling_mode: ImageScalingMode::TiledCpu,
        scale_factor: 1.0,
        smooth_wheel: false,
        modifiers: iced::keyboard::Modifiers::default(),
        highlight_matcher: None,
        hint_mode: None,
        max_exp_h,
        for_screenshot: true,
    };

    let mut cards = Vec::with_capacity(job.items.len());
    let mut max_outer_w = 0.0_f32;

    for (idx, item) in job.items.iter().enumerate() {
        let item_key = item.stable_u64_key();
        let stub_reason = job
            .collapsed_stub_reasons
            .get(&item_key)
            .filter(|_| !temp_ctrl.stream.is_filter_stub_expanded(item_key))
            .map(String::as_str);
        let mut spec = unified_feed_card_spec(
            item,
            stub_reason,
            false,
            &temp_ctrl,
            Some(media_cache),
            est_inner_w,
            max_exp_h,
        );
        spec.font_scale = font_scale;
        spec.right_header_items.clear();
        if !spec.header_items.is_empty() {
            spec.header_items.remove(0);
        }
        let (width_len, outer_w, _) = crate::universal_card::compute_universal_card_geometry(
            &spec,
            job.card_width_mode,
            job.max_card_width,
            vp_w,
            vp_h,
            24.0,
            true,
        );
        max_outer_w = max_outer_w.max(outer_w);

        cards.push(
            build_unified_feed_card(
                &card_build_ctx,
                idx,
                item,
                width_len,
                outer_w,
                false,
                false,
                stub_reason,
            )
            .map(|_| ())
            .boxed(),
        );
    }

    (cards, max_outer_w)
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

pub fn view_container_overview_from_rows<'a>(
    folder_title: &str,
    rows: &[FolderOverviewChildModel],
    mode_bar: Option<Element<'a, DefaultViewMessage>>,
    smooth_wheel_scrolling: bool,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let toolbar = crate::toolbar::view_toolbar_spec(
        scry_core::ToolbarSpec::new()
            .title_with_icon(scry_core::IconId::Folder, folder_title)
            .push_pill(format!("{} child tabs", rows.len()))
            .push_right_button(None, "+ New Child Tab", DefaultViewMessage::OpenNewChildTab),
        palette,
    );

    let content_body: Element<'a, DefaultViewMessage> = if rows.is_empty() {
        container(
            column![
                text("Empty Container").size(16).color(p.text_primary),
                text("Drag tabs into this container or open a new child tab.")
                    .size(13)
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

            let child_icon_el: Element<'a, DefaultViewMessage> = crate::icons::icon(
                if child.is_container {
                    scry_core::IconId::Folder
                } else {
                    scry_core::IconId::FileLines
                },
                13.0,
                p.text_primary,
            );
            let focus_btn = button(
                row![
                    child_icon_el,
                    text(child.title.clone()).size(14).color(p.text_primary),
                    text(uri_hint).size(12).color(p.text_muted),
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
                let pill = container(text(badge.label.clone()).size(11).color(fg))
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

            let close_btn = button(text("✕").size(12).color(p.danger))
                .padding([6, 10])
                .style(move |_theme, status| iced::widget::button::Style {
                    background: Some(
                        if matches!(status, iced::widget::button::Status::Hovered) {
                            p.bg_card_hover
                        } else {
                            p.bg_card
                        }
                        .into(),
                    ),
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(DefaultViewMessage::CloseChild(child_id));

            row_items = row_items.push(close_btn.boxed());
            list_col = list_col.push(row_items.boxed());
        }

        crate::scroll_ops::autoscroll_scrollable(
            scrollable(list_col)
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
        &folder_title,
        &rows,
        mode_bar,
        smooth_wheel_scrolling,
        palette,
    )
}
