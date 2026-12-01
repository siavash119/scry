use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use scry_core::{
    CARD_MEDIA_GRID_GAP, CardMediaGridSpec, CardMediaTileKind, CardMediaTileSpec, CardWidthMode,
    CollapsedCardStubSpec, ContainerViewMode, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT, FeedItem,
    FeedMediaAttachment, FeedMediaLayout, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, ImageScalingMode,
    MAX_CARD_MEDIA_GRID_TILES, RouteMeta, TabId, TabTree, UNIFIED_FEED_THUMB_MAX_BOX,
};
use scry_runtime::{
    BlankTabViewModel, ContainerModeBarViewModel, DormantPluginViewModel, FolderOverviewChildModel,
    SidebarBadgeKind, UnclaimedUrlViewModel, matching_feed_item_indices, project_blank_tab_model,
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
use crate::toolbar::{Toolbar, toolbar_button, toolbar_toggle_button};
use crate::universal_card::{
    CardMediaSpec, HeaderItemSpec, UniversalCard, UniversalCardSpec, universal_card_action_button,
    universal_card_clickable_pill, universal_card_pill,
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

const fn uf_tile_sub_key(tile_idx: u8) -> Option<u8> {
    if tile_idx == 0 { None } else { Some(tile_idx) }
}

fn uf_attachment_card_media_kind(att: &FeedMediaAttachment) -> CardMediaKind {
    match att.kind {
        CardMediaTileKind::Video => CardMediaKind::Video {
            badge_label: att
                .full_media
                .as_ref()
                .and_then(|k| k.extension())
                .map(str::to_ascii_uppercase)
                .unwrap_or_else(|| "VIDEO".to_string()),
        },
        CardMediaTileKind::Gif => CardMediaKind::AnimatedGif,
        CardMediaTileKind::Image => {
            let is_gif = att
                .full_media
                .as_ref()
                .or(att.thumbnail.as_ref())
                .and_then(|k| k.extension())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"));
            if is_gif {
                CardMediaKind::AnimatedGif
            } else {
                CardMediaKind::StaticImage
            }
        }
    }
}

fn unified_feed_est_inner_width(
    vp_w: f32,
    card_width_mode: CardWidthMode,
    max_card_width: f32,
) -> f32 {
    let max_outer = if matches!(card_width_mode, CardWidthMode::Expand) || max_card_width <= 0.0 {
        (vp_w - 32.0).max(188.0)
    } else {
        (vp_w - 32.0).min(max_card_width).max(188.0)
    };
    (max_outer - 28.0).max(160.0)
}

fn unified_feed_header_text(item: &FeedItem) -> String {
    match (&item.author, &item.title) {
        (Some(a), Some(t)) if !t.is_empty() => format!("{a} — {t}"),
        (None, Some(t)) if !t.is_empty() => t.clone(),
        (Some(a), _) => a.clone(),
        _ => item.source_label.clone(),
    }
}

fn unified_feed_sub_header_lines(item: &FeedItem) -> Vec<String> {
    let mut lines = item.sub_headers.clone();
    if item.media_layout == FeedMediaLayout::SideBySideThumbs {
        for att in &item.media {
            if let Some(ref info) = att.file_info
                && !info.trim().is_empty()
            {
                lines.push(info.clone());
            }
        }
    }
    lines
}

fn unified_feed_stub_subject(item: &FeedItem) -> String {
    if let Some(ref handle) = item.handle_or_subtitle
        && !handle.is_empty()
    {
        format!("{} {} · {handle}", item.plugin_badge, item.source_label)
    } else if let Some(ref author) = item.author
        && !author.is_empty()
    {
        format!("{} {} · {author}", item.plugin_badge, item.source_label)
    } else {
        format!("{} {}", item.plugin_badge, item.source_label)
    }
}

fn unified_feed_card_spec<'a>(
    item: &'a FeedItem,
    stub_reason: Option<&'a str>,
    is_matched: bool,
    stream_ctrl: &VirtualStreamController<u8>,
    media_cache: Option<&MediaCache>,
    est_inner_w: f32,
    max_exp_h: f32,
) -> UniversalCardSpec<'a> {
    let badge_str = format!("{} {}", item.plugin_badge, item.source_label);
    let item_key = item.stable_u64_key();
    if let Some(reason) = stub_reason
        && !stream_ctrl.stream.is_filter_stub_expanded(item_key)
    {
        let stub_spec = CollapsedCardStubSpec::new(
            unified_feed_stub_subject(item),
            Some(Cow::Borrowed(reason)),
        );
        return UniversalCardSpec::from_collapsed_stub(&stub_spec, 1.0, 12.0.into(), is_matched);
    }

    let mut header_items = vec![
        HeaderItemSpec {
            label: Cow::Borrowed("☐"),
            font_size: 11.0,
            horizontal_padding: 8.0,
        },
        HeaderItemSpec {
            label: Cow::Owned(badge_str),
            font_size: 11.0,
            horizontal_padding: 12.0,
        },
    ];
    if let Some(ref handle) = item.handle_or_subtitle {
        if let Some(ref a) = item.author
            && !a.is_empty()
        {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed(a.as_str()),
                font_size: 13.5,
                horizontal_padding: 0.0,
            });
        }
        if !handle.is_empty() {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed(handle.as_str()),
                font_size: 12.5,
                horizontal_padding: 0.0,
            });
        }
        if let Some(ref t) = item.title
            && !t.is_empty()
        {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed(t.as_str()),
                font_size: 13.5,
                horizontal_padding: 0.0,
            });
        }
    } else {
        header_items.push(HeaderItemSpec {
            label: Cow::Owned(unified_feed_header_text(item)),
            font_size: 13.5,
            horizontal_padding: 0.0,
        });
    }
    if !item.timestamp_display.is_empty() {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed(&item.timestamp_display),
            font_size: 11.5,
            horizontal_padding: 0.0,
        });
    }
    for hb in &item.header_badges {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed(hb.as_str()),
            font_size: 11.0,
            horizontal_padding: 12.0,
        });
    }

    let sub_lines = unified_feed_sub_header_lines(item);
    let sub_header_texts: Vec<Cow<'a, str>> = sub_lines.into_iter().map(Cow::Owned).collect();

    let eff_media = item.effective_media();
    let media_items: Vec<CardMediaSpec> = if eff_media.is_empty() {
        Vec::new()
    } else if item.media_layout == FeedMediaLayout::PostBodyGrid {
        let grid_spec = if let Some(cache) = media_cache {
            let mut grid = CardMediaGrid::<()>::for_item(item_key)
                .layout_bounds(est_inner_w, max_exp_h)
                .after_body(true);
            for (t_idx, att) in eff_media.iter().take(MAX_CARD_MEDIA_GRID_TILES).enumerate() {
                let ti = t_idx as u8;
                let exp = stream_ctrl
                    .stream
                    .media_expansion_mode(item_key, uf_tile_sub_key(ti).as_ref());
                let blurred = att.sensitive_blurred
                    && !stream_ctrl.stream.is_sensitive_revealed(item_key, Some(&ti));
                grid = grid.push_tile(
                    CardMediaGridTile::for_item_tile(item_key, t_idx)
                        .thumbnail_maybe(att.thumbnail.clone())
                        .full_media_maybe(att.full_media.clone())
                        .thumbnail_dims(att.thumb_dims)
                        .natural_dims(att.natural_dims)
                        .kind(att.kind)
                        .expansion_mode(exp)
                        .sensitive_blurred(blurred),
                );
            }
            grid.resolve_spec(cache)
        } else {
            let tile_specs: Vec<CardMediaTileSpec> = eff_media
                .iter()
                .take(MAX_CARD_MEDIA_GRID_TILES)
                .enumerate()
                .map(|(t_idx, att)| {
                    let ti = t_idx as u8;
                    let exp = stream_ctrl
                        .stream
                        .media_expansion_mode(item_key, uf_tile_sub_key(ti).as_ref());
                    let blurred = att.sensitive_blurred
                        && !stream_ctrl.stream.is_sensitive_revealed(item_key, Some(&ti));
                    CardMediaTileSpec {
                        kind: att.kind,
                        thumb_dims: att.thumb_dims,
                        natural_dims: att.natural_dims.or(att.thumb_dims),
                        expansion_mode: exp,
                        full_ready: false,
                        sensitive_blurred: blurred,
                    }
                })
                .collect();
            CardMediaSpec::Grid(
                CardMediaGridSpec::from_slice(&tile_specs)
                    .with_gap(CARD_MEDIA_GRID_GAP)
                    .with_max_grid_height(DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT)
                    .with_max_expanded_height(max_exp_h)
                    .with_scrollbar_allowance(HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE)
                    .with_after_body(true),
            )
        };
        UniversalCardSpec::media_items_from_single(grid_spec)
    } else {
        eff_media
            .iter()
            .enumerate()
            .map(|(att_idx, att)| {
                let ti = att_idx.min(u8::MAX as usize) as u8;
                let exp = stream_ctrl
                    .stream
                    .media_expansion_mode(item_key, uf_tile_sub_key(ti).as_ref());
                let full_or_thumb = att.full_media.clone().or_else(|| att.thumbnail.clone());
                if let Some(cache) = media_cache {
                    CardMedia::<()>::for_item_attachment(item_key, att_idx)
                        .thumbnail_maybe(att.thumbnail.clone())
                        .full_media_maybe(full_or_thumb)
                        .thumbnail_dims(att.thumb_dims)
                        .natural_dims(att.natural_dims)
                        .kind(uf_attachment_card_media_kind(att))
                        .max_thumbnail_box(UNIFIED_FEED_THUMB_MAX_BOX)
                        .expansion_mode(exp)
                        .layout_bounds(est_inner_w, max_exp_h)
                        .resolve_spec(cache)
                } else if exp.is_expanded() && att.kind != CardMediaTileKind::Video {
                    let (ow, oh) = att
                        .natural_dims
                        .or(att.thumb_dims)
                        .unwrap_or((150, 150));
                    CardMediaSpec::ExpandedImage {
                        orig_w: ow,
                        orig_h: oh,
                        max_expanded_height: max_exp_h,
                    }
                } else {
                    let (tn_w, tn_h) = match att.thumb_dims {
                        Some((w, h)) => (Some(w), Some(h)),
                        None => (None, None),
                    };
                    let (orig_w, orig_h) = match att.natural_dims {
                        Some((w, h)) => (Some(w), Some(h)),
                        None => (None, None),
                    };
                    CardMediaSpec::Thumbnail {
                        tn_w,
                        tn_h,
                        orig_w,
                        orig_h,
                        max_box: UNIFIED_FEED_THUMB_MAX_BOX,
                        extra_height: if att.kind == CardMediaTileKind::Video {
                            24.0
                        } else {
                            0.0
                        },
                    }
                }
            })
            .collect()
    };

    let mut extra_children_height = 0.0_f32;
    let mut min_inner_width = 0.0_f32;
    if let Some(ref qc) = item.quoted_card {
        let lines = (qc.body_text.chars().count() / 68).clamp(1, 6) as f32;
        extra_children_height += 36.0 + lines * 18.0;
        min_inner_width = min_inner_width.max(300.0);
    }

    let (footer_min_width, footer_height) = if item.footer_badges.is_empty() {
        (0.0, 0.0)
    } else {
        let pills_w: f32 = item
            .footer_badges
            .iter()
            .map(|s| (s.chars().count() as f32) * 6.8 + 16.0)
            .sum::<f32>()
            + (item.footer_badges.len().saturating_sub(1) as f32) * 8.0;
        (pills_w.min(360.0), 22.0)
    };

    UniversalCardSpec {
        header_items,
        right_header_items: vec![HeaderItemSpec {
            label: Cow::Borrowed("Open →"),
            font_size: 12.0,
            horizontal_padding: 16.0,
        }],
        is_matched,
        sub_header_texts,
        media_items,
        body_text: (!item.body_summary.is_empty()).then_some(Cow::Borrowed(&item.body_summary)),
        extra_children_height,
        footer_min_width,
        footer_height,
        min_inner_width,
        ..UniversalCardSpec::default()
    }
}

fn unified_feed_state_hash(
    newest_first: bool,
    media_only: bool,
    items: &[FeedItem],
    highlight_query: Option<&str>,
    expansion_hash: u64,
    sub_focus: Option<u8>,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    newest_first.hash(&mut hasher);
    media_only.hash(&mut hasher);
    items.len().hash(&mut hasher);
    highlight_query.hash(&mut hasher);
    expansion_hash.hash(&mut hasher);
    sub_focus.hash(&mut hasher);
    let mut content_mix: u64 = 0;
    for (i, it) in items.iter().enumerate() {
        let media_ready_bits: u64 = it
            .media
            .iter()
            .enumerate()
            .fold(0u64, |acc, (mi, m)| {
                let t_bit = u64::from(m.thumbnail.is_some()) << ((mi * 2) & 62);
                let f_bit = u64::from(m.full_media.is_some()) << (((mi * 2) + 1) & 62);
                acc ^ t_bit ^ f_bit
            });
        let len_sig = (it.body_summary.len() as u64)
            ^ ((it.title.as_deref().map_or(0, str::len) as u64) << 16)
            ^ ((u64::from(it.thumbnail_path.is_some())) << 32)
            ^ ((it.media.len() as u64) << 36)
            ^ media_ready_bits.rotate_left(7);
        content_mix = content_mix.wrapping_add(len_sig.rotate_left((i & 63) as u32));
    }
    content_mix.hash(&mut hasher);
    hasher.finish()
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
    pub scale_factor: f32,
    pub smooth_wheel_scrolling: bool,
    pub card_width_mode: CardWidthMode,
    pub max_card_width: f32,
    pub media_only: bool,
    pub selected_count: usize,
    pub selected_only: bool,
    pub filter_query: &'a str,
    pub collapsed_stub_reasons: std::collections::HashMap<u64, String>,
    pub child_tab_count: usize,
    pub modifiers: iced::keyboard::Modifiers,
    pub palette: AppPalette,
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
    let scale_factor = ctx.scale_factor;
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
        format!("📁 {} ({} tabs)", folder_title, ctx.child_tab_count)
    } else {
        format!("📁 {}", folder_title)
    };

    let mut toolbar_builder = Toolbar::new(&p)
        .title(title_str)
        .push_pill(format!("{} items", items.len()))
        .push_toggle_button(
            "🖼 Media Only",
            media_only,
            DefaultViewMessage::ToggleFeedMediaOnly,
        );
    if selected_count > 0 || selected_only {
        toolbar_builder = toolbar_builder
            .push_toggle_button(
                format!("☑ Selected ({selected_count})"),
                selected_only,
                DefaultViewMessage::ToggleFeedSelectedOnly(container_id),
            )
            .push_button(
                "✕ Clear",
                DefaultViewMessage::ClearFeedSelection(container_id),
            );
    }
    let filter_query = ctx.filter_query;
    let collapsed_stub_reasons = ctx.collapsed_stub_reasons;
    let toolbar = toolbar_builder
        .push_button(sort_label, DefaultViewMessage::ToggleFeedSortOrder)
        .push_button("↻ Refresh", DefaultViewMessage::RefreshUnifiedFeed(container_id))
        .search_for_tab(
            container_id,
            "Filter (/regex/i)…",
            filter_query,
            move |query| DefaultViewMessage::SetUnifiedFeedFilterQuery {
                container_id,
                query,
            },
        )
        .push_right_button("+ New Child Tab", DefaultViewMessage::OpenNewChildTab)
        .view();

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
        let extra_stub_hash = if collapsed_stub_reasons.is_empty() && filter_query.is_empty() {
            0
        } else {
            let mut stub_hasher = std::collections::hash_map::DefaultHasher::new();
            collapsed_stub_reasons.len().hash(&mut stub_hasher);
            filter_query.hash(&mut stub_hasher);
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
        cfg.cache_item_layouts = true;

        stream_ctrl.view_cards_with_keys(
            items.len(),
            cfg,
            |idx| items[idx].stable_u64_key(),
            |idx| {
                let item = &items[idx];
                let item_key = item.stable_u64_key();
                let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
                unified_feed_card_spec(
                    item,
                    collapsed_stub_reasons.get(&item_key).map(String::as_str),
                    is_matched,
                    stream_ctrl,
                    Some(media_cache),
                    est_inner_w,
                    max_exp_h,
                )
            },
            |idx, width_len, outer_w| {
                let item = &items[idx];
                let item_key = item.stable_u64_key();
                let is_focused = idx == focused_idx;
                let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
                let stub_reason = collapsed_stub_reasons.get(&item_key);
                if let Some(reason) = stub_reason
                    && !stream_ctrl.stream.is_filter_stub_expanded(item_key)
                {
                    let stub_spec = CollapsedCardStubSpec::new(
                        unified_feed_stub_subject(item),
                        Some(Cow::Borrowed(reason.as_str())),
                    );
                    return UniversalCard::new(idx, &p)
                        .id(unified_feed_card_id(container_id, idx))
                        .width(width_len)
                        .focused(is_focused)
                        .matched(is_matched)
                        .collapsed_stub(
                            stub_spec,
                            DefaultViewMessage::ToggleFeedFilterStub {
                                container_id,
                                item_key,
                            },
                        )
                        .into_element();
                }
                let badge_str = format!("{} {}", item.plugin_badge, item.source_label);
                let time_str = item.timestamp_display.clone();

                let semantic_border = if item.is_highlighted {
                    Some((p.accent_orange, 2.0))
                } else if item.is_unread {
                    Some((p.accent, 1.5))
                } else {
                    None
                };

                let badge_btn = container(universal_card_clickable_pill(
                    badge_str,
                    DefaultViewMessage::FocusChild(item.source_tab_id),
                    &p,
                ))
                .id(unified_feed_badge_id(container_id, idx))
                .boxed();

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

                let is_selected = stream_ctrl.stream.is_card_selected(item_key);
                let mut card = UniversalCard::new(idx, &p)
                    .id(unified_feed_card_id(container_id, idx))
                    .width(width_len)
                    .focused(is_focused)
                    .matched(is_matched)
                    .semantic_border(semantic_border)
                    .modifiers(modifiers)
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
                    })
                    .push_header_item(badge_btn);

                if let Some(ref handle) = item.handle_or_subtitle {
                    if let Some(ref a) = item.author
                        && !a.is_empty()
                    {
                        card = card.push_header_item(
                            text(a.clone()).size(13.5).color(p.text_primary).boxed(),
                        );
                    }
                    if !handle.is_empty() {
                        card = card.push_header_item(
                            text(handle.clone())
                                .size(12.5)
                                .color(p.text_secondary)
                                .boxed(),
                        );
                    }
                    if let Some(ref t) = item.title
                        && !t.is_empty()
                    {
                        let title_ranges = if is_matched {
                            highlight_matcher.find_ranges(t)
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
                                    .size(13.5)
                                    .color(p.accent)
                                    .boxed(),
                            );
                        } else {
                            card = card.push_header_item(
                                text(t.clone()).size(13.5).color(p.accent).boxed(),
                            );
                        }
                    }
                } else {
                    let hdr_txt = unified_feed_header_text(item);
                    let hdr_ranges = if is_matched {
                        highlight_matcher.find_ranges(&hdr_txt)
                    } else {
                        Vec::new()
                    };
                    if !hdr_ranges.is_empty() {
                        let spans = scry_core::split_spans_with_match_ranges(
                            vec![scry_core::RichTextSpan::<()>::plain(hdr_txt)],
                            &hdr_ranges,
                        );
                        let built = crate::rich_text::build_iced_rich_text_spans(
                            &spans, p.accent, &p, false,
                        );
                        card = card.push_header_item(
                            iced::widget::rich_text(built)
                                .size(13.5)
                                .color(p.accent)
                                .boxed(),
                        );
                    } else {
                        card = card.push_header_item(
                            text(hdr_txt).size(13.5).color(p.accent).boxed(),
                        );
                    }
                }

                if !time_str.is_empty() {
                    card = card.push_header_item(
                        text(time_str)
                            .size(11.5)
                            .wrapping(iced::widget::text::Wrapping::None)
                            .color(p.text_muted)
                            .boxed(),
                    );
                }
                for hb in &item.header_badges {
                    card = card.push_header_item(universal_card_pill(hb.clone(), &p));
                }
                card = card.push_right_header_item(open_btn);

                for sub_line in unified_feed_sub_header_lines(item) {
                    card = card.push_sub_header(
                        text(sub_line)
                            .size(11.5)
                            .color(p.text_secondary)
                            .boxed(),
                    );
                }

                if !item.body_summary.is_empty() {
                    let body_ranges = if is_matched {
                        highlight_matcher.find_ranges(&item.body_summary)
                    } else {
                        Vec::new()
                    };
                    let body_el = if !body_ranges.is_empty() {
                        let spans = scry_core::split_spans_with_match_ranges(
                            vec![scry_core::RichTextSpan::<()>::plain(item.body_summary.clone())],
                            &body_ranges,
                        );
                        let built = crate::rich_text::build_iced_rich_text_spans(
                            &spans,
                            p.text_primary,
                            &p,
                            false,
                        );
                        iced::widget::rich_text(built)
                            .size(13.0)
                            .color(p.text_primary)
                            .width(Length::Fill)
                            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                            .selectable(true)
                            .boxed()
                    } else {
                        stream_ctrl.selectable_body(
                            idx,
                            item_key,
                            None,
                            &item.body_summary,
                            SelectableBodyStyle::new(&p, 1.0, 13.0),
                            move |message| DefaultViewMessage::UnifiedFeedStream {
                                container_id,
                                message,
                            },
                        )
                    };
                    card = card.body(body_el);
                }

                let eff_media = item.effective_media();
                if !eff_media.is_empty() {
                    let inner_w = (outer_w - 28.0).max(160.0);
                    if item.media_layout == FeedMediaLayout::PostBodyGrid {
                        let mut grid = CardMediaGrid::for_item(item_key)
                            .layout_bounds(inner_w, max_exp_h)
                            .after_body(true);
                        for (t_idx, att) in
                            eff_media.iter().take(MAX_CARD_MEDIA_GRID_TILES).enumerate()
                        {
                            let tile_u8 = t_idx as u8;
                            let sub_opt = uf_tile_sub_key(tile_u8);
                            let exp = stream_ctrl
                                .stream
                                .media_expansion_mode(item_key, sub_opt.as_ref());
                            let blurred = att.sensitive_blurred
                                && !stream_ctrl
                                    .stream
                                    .is_sensitive_revealed(item_key, Some(&tile_u8));
                            let is_sub =
                                is_focused && stream_ctrl.stream.sub_focus == Some(tile_u8);

                            let press_msg = if blurred {
                                DefaultViewMessage::RevealFeedSensitive {
                                    container_id,
                                    item_key,
                                    tile_idx: tile_u8,
                                }
                            } else if att.kind == CardMediaTileKind::Video {
                                if let Some(p_disk) = att
                                    .full_media
                                    .as_ref()
                                    .and_then(|k| k.as_disk_path())
                                    .filter(|p_disk| p_disk.is_file())
                                {
                                    DefaultViewMessage::PlayFeedMediaExternal {
                                        target: p_disk.to_string_lossy().into_owned(),
                                        is_file: true,
                                    }
                                } else {
                                    DefaultViewMessage::PlayFeedMediaExternal {
                                        target: att
                                            .external_url
                                            .clone()
                                            .unwrap_or_else(|| item.target_url.clone()),
                                        is_file: false,
                                    }
                                }
                            } else {
                                DefaultViewMessage::UnifiedFeedStream {
                                    container_id,
                                    message: VirtualStreamMessage::ToggleMedia {
                                        index: idx,
                                        item_key,
                                        sub_key: sub_opt,
                                    },
                                }
                            };

                            let tile = CardMediaGridTile::for_item_tile(item_key, t_idx)
                                .thumbnail_maybe(att.thumbnail.clone())
                                .full_media_maybe(att.full_media.clone())
                                .thumbnail_dims(att.thumb_dims)
                                .natural_dims(att.natural_dims)
                                .kind(att.kind)
                                .expansion_mode(exp)
                                .sensitive_blurred(blurred)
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
                            grid = grid.push_tile(tile);
                        }
                        card = card.card_media_grid(grid.build(media_cache, &p));
                    } else {
                        let multi_count = eff_media.len();
                        for (att_idx, att) in eff_media.iter().enumerate() {
                            let tile_u8 = att_idx.min(u8::MAX as usize) as u8;
                            let sub_opt = uf_tile_sub_key(tile_u8);
                            let exp = stream_ctrl
                                .stream
                                .media_expansion_mode(item_key, sub_opt.as_ref());
                            let full_or_thumb =
                                att.full_media.clone().or_else(|| att.thumbnail.clone());
                            let toggle_msg = if att.kind == CardMediaTileKind::Video {
                                if let Some(p_disk) = att
                                    .full_media
                                    .as_ref()
                                    .and_then(|k| k.as_disk_path())
                                    .filter(|p_disk| p_disk.is_file())
                                {
                                    DefaultViewMessage::PlayFeedMediaExternal {
                                        target: p_disk.to_string_lossy().into_owned(),
                                        is_file: true,
                                    }
                                } else {
                                    DefaultViewMessage::PlayFeedMediaExternal {
                                        target: att
                                            .external_url
                                            .clone()
                                            .unwrap_or_else(|| item.target_url.clone()),
                                        is_file: false,
                                    }
                                }
                            } else {
                                DefaultViewMessage::UnifiedFeedStream {
                                    container_id,
                                    message: VirtualStreamMessage::ToggleMedia {
                                        index: idx,
                                        item_key,
                                        sub_key: sub_opt,
                                    },
                                }
                            };
                            let built_media = CardMedia::for_item_attachment(item_key, att_idx)
                                .thumbnail_maybe(att.thumbnail.clone())
                                .full_media_maybe(full_or_thumb)
                                .thumbnail_dims(att.thumb_dims)
                                .natural_dims(att.natural_dims)
                                .kind(uf_attachment_card_media_kind(att))
                                .max_thumbnail_box(UNIFIED_FEED_THUMB_MAX_BOX)
                                .expansion_mode(exp)
                                .image_scaling_mode(image_scaling_mode)
                                .scale_factor(scale_factor)
                                .smooth_wheel_scrolling(smooth_wheel)
                                .modifiers(modifiers)
                                .layout_bounds(inner_w, max_exp_h)
                                .on_toggle(toggle_msg)
                                .on_toggle_zoom(DefaultViewMessage::UnifiedFeedStream {
                                    container_id,
                                    message: VirtualStreamMessage::ToggleMediaZoom {
                                        index: idx,
                                        item_key,
                                        sub_key: sub_opt,
                                    },
                                })
                                .build(media_cache, &p);
                            let is_active_slot = multi_count > 1
                                && is_focused
                                && stream_ctrl.stream.sub_focus == Some(tile_u8);
                            let on_select = (multi_count > 1).then_some(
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
                    let q_author = qc.author_label.clone();
                    let q_body = qc.body_text.clone();
                    let q_target = if qc.target_url.trim().is_empty() {
                        item.target_url.clone()
                    } else {
                        qc.target_url.clone()
                    };
                    let quote_el = button(
                        column![
                            text(q_author).size(12).color(p.text_primary).boxed(),
                            text(q_body)
                                .size(12.5)
                                .color(p.text_secondary)
                                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                                .boxed(),
                        ]
                        .spacing(4)
                        .width(Length::Fill),
                    )
                    .padding(Padding::from([8.0, 10.0]))
                    .width(Length::Fill)
                    .style(move |_theme, status| {
                        let hov = matches!(status, iced::widget::button::Status::Hovered);
                        iced::widget::button::Style {
                            background: Some(
                                if hov {
                                    p_copy.bg_card_hover
                                } else {
                                    p_copy.bg_surface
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
                    .boxed();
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
            },
            move |message| DefaultViewMessage::UnifiedFeedStream {
                container_id,
                message,
            },
        )
    };

    let full_body = if let Some(bar) = ctx.mode_bar {
        column![bar, body]
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        body
    };

    PageLayout::view(toolbar, full_body, &p)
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

    let mut cards = Vec::with_capacity(job.items.len());
    let mut max_outer_w = 0.0_f32;

    for (idx, item) in job.items.iter().enumerate() {
        let item_key = item.stable_u64_key();
        let stub_reason = job
            .collapsed_stub_reasons
            .get(&item_key)
            .filter(|_| !temp_ctrl.stream.is_filter_stub_expanded(item_key));
        let mut spec = unified_feed_card_spec(
            item,
            stub_reason.map(String::as_str),
            false,
            &temp_ctrl,
            Some(media_cache),
            est_inner_w,
            max_exp_h,
        );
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

        if let Some(reason) = stub_reason {
            let stub_spec = CollapsedCardStubSpec::new(
                unified_feed_stub_subject(item),
                Some(Cow::Borrowed(reason.as_str())),
            );
            cards.push(
                UniversalCard::<()>::new(idx, &p)
                    .width(width_len)
                    .font_scale(font_scale)
                    .for_screenshot(true)
                    .collapsed_stub(stub_spec, ())
                    .into_element(),
            );
            continue;
        }

        let badge_str = format!("{} {}", item.plugin_badge, item.source_label);
        let semantic_border = if item.is_highlighted {
            Some((p.accent_orange, 2.0))
        } else {
            None
        };

        let mut card = UniversalCard::<()>::new(idx, &p)
            .width(width_len)
            .font_scale(font_scale)
            .for_screenshot(true)
            .semantic_border(semantic_border)
            .push_header_item(universal_card_pill(badge_str, &p));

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
                card = card.push_header_item(
                    text(t.clone())
                        .size(13.5 * font_scale)
                        .color(p.accent)
                        .boxed(),
                );
            }
        } else {
            card = card.push_header_item(
                text(unified_feed_header_text(item))
                    .size(13.5 * font_scale)
                    .color(p.accent)
                    .boxed(),
            );
        }

        if !item.timestamp_display.is_empty() {
            card = card.push_header_item(
                text(item.timestamp_display.clone())
                    .size(11.5 * font_scale)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(p.text_muted)
                    .boxed(),
            );
        }
        for hb in &item.header_badges {
            card = card.push_header_item(universal_card_pill(hb.clone(), &p));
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
            card = card.body(
                text(item.body_summary.clone())
                    .size(13.0 * font_scale)
                    .color(p.text_primary)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .boxed(),
            );
        }

        let eff_media = item.effective_media();
        if !eff_media.is_empty() {
            let inner_w = (outer_w - 28.0).max(160.0);
            if item.media_layout == FeedMediaLayout::PostBodyGrid {
                let mut grid = CardMediaGrid::<()>::for_item(item_key)
                    .layout_bounds(inner_w, max_exp_h)
                    .after_body(true);
                for (t_idx, att) in eff_media.iter().take(MAX_CARD_MEDIA_GRID_TILES).enumerate() {
                    let tile_u8 = t_idx as u8;
                    let sub_opt = uf_tile_sub_key(tile_u8);
                    let exp = job
                        .stream
                        .media_expansion_mode(item_key, sub_opt.as_ref());
                    let blurred = att.sensitive_blurred
                        && !job.stream.is_sensitive_revealed(item_key, Some(&tile_u8));
                    let tile = CardMediaGridTile::<()>::for_item_tile(item_key, t_idx)
                        .thumbnail_maybe(att.thumbnail.clone())
                        .full_media_maybe(att.full_media.clone())
                        .thumbnail_dims(att.thumb_dims)
                        .natural_dims(att.natural_dims)
                        .kind(att.kind)
                        .expansion_mode(exp)
                        .sensitive_blurred(blurred);
                    grid = grid.push_tile(tile);
                }
                card = card.card_media_grid(grid.build(media_cache, &p));
            } else {
                for (att_idx, att) in eff_media.iter().enumerate() {
                    let tile_u8 = att_idx.min(u8::MAX as usize) as u8;
                    let sub_opt = uf_tile_sub_key(tile_u8);
                    let exp = job
                        .stream
                        .media_expansion_mode(item_key, sub_opt.as_ref());
                    let full_or_thumb = att.full_media.clone().or_else(|| att.thumbnail.clone());
                    let built_media = CardMedia::<()>::for_item_attachment(item_key, att_idx)
                        .thumbnail_maybe(att.thumbnail.clone())
                        .full_media_maybe(full_or_thumb)
                        .thumbnail_dims(att.thumb_dims)
                        .natural_dims(att.natural_dims)
                        .kind(uf_attachment_card_media_kind(att))
                        .max_thumbnail_box(UNIFIED_FEED_THUMB_MAX_BOX)
                        .expansion_mode(exp)
                        .image_scaling_mode(ImageScalingMode::TiledCpu)
                        .scale_factor(1.0)
                        .layout_bounds(inner_w, max_exp_h)
                        .build(media_cache, &p);
                    card = card.push_card_media(built_media, false, None);
                }
            }
        }

        if let Some(ref qc) = item.quoted_card {
            let p_copy = p;
            let quote_el = container(
                column![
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
                .width(Length::Fill),
            )
            .padding(Padding::from([8.0, 10.0]))
            .width(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p_copy.bg_surface.into()),
                border: iced::Border {
                    color: p_copy.border_color,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .boxed();
            card = card.push_extra_child(quote_el);
        }

        if !item.footer_badges.is_empty() {
            let pills: Vec<Element<'a, ()>> = item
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

        cards.push(card.into_element());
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
    let toolbar = Toolbar::new(palette)
        .title(format!("📁 {}", folder_title))
        .push_pill(format!("{} child tabs", rows.len()))
        .push_right_button("+ New Child Tab", DefaultViewMessage::OpenNewChildTab)
        .view();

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

            let focus_btn = button(
                row![
                    text(child.icon.clone()).size(14),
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
                let bg = match badge.kind {
                    SidebarBadgeKind::Alert => p.danger,
                    SidebarBadgeKind::Highlight => p.accent_orange,
                    SidebarBadgeKind::Unread => p.accent,
                };
                let pill = container(text(badge.label.clone()).size(11).color(p.text_primary))
                    .padding([3, 7])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(bg.into()),
                        border: iced::Border {
                            radius: 10.0.into(),
                            ..Default::default()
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

    let full_body = if let Some(bar) = mode_bar {
        column![bar, content_body]
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        content_body
    };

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
