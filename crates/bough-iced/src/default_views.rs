use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use bough_core::{
    CardWidthMode, ContainerViewMode, FeedItem, ImageScalingMode, RouteMeta, TabId, TabTree,
    matching_feed_item_indices,
};
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length, Widget};

use crate::media::{CardMedia, MediaCache};
use crate::page_layout::PageLayout;
use crate::search_bar::TabSearchState;
use crate::selectable_text::SelectableBodyStyle;
use crate::theme::AppPalette;
use crate::toolbar::{Toolbar, toolbar_button, toolbar_toggle_button};
use crate::universal_card::{
    CardMediaSpec, HeaderItemSpec, UniversalCard, UniversalCardSpec,
    compute_universal_card_geometry, universal_card_action_button, universal_card_clickable_pill,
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
        message: VirtualStreamMessage<()>,
    },
    EnablePlugin(String),
    OpenSettingsSection(String),
    OpenExplicitFallbackBrowser(String),
}

/// Built-in default surface for a `ShellTabKind::Blank` tab.
pub fn view_blank_tab<'a>(
    is_private: bool,
    url_hint: &'a str,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let heading = if is_private {
        "🕶️ Private Tab"
    } else {
        "New Tab"
    };
    let subtitle = if is_private {
        "Ephemeral session — closed tabs stay out of persistent history."
    } else {
        url_hint
    };

    let open_url_btn = toolbar_button("Open URL Bar", &p, DefaultViewMessage::FocusUrlBar);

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

/// Non-destructive dormant tab placeholder rendered when a tab's owning plugin is disabled.
pub fn view_dormant_plugin_tab<'a>(
    plugin_id: &str,
    plugin_name: &str,
    tab_title: &str,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let pid = plugin_id.to_string();
    let title_line = format!("Plugin \"{}\" ({}) is currently disabled", plugin_name, plugin_id);
    let sub_line = format!(
        "\"{}\" is preserved in your tab tree and will resume as soon as the plugin is re-enabled.",
        tab_title
    );

    let actions = row![
        toolbar_button(
            "Enable Plugin",
            &p,
            DefaultViewMessage::EnablePlugin(pid),
        ),
        toolbar_button(
            "Manage Plugins",
            &p,
            DefaultViewMessage::OpenSettingsSection("plugins".to_string()),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let card = container(
        column![
            text("⏸ Dormant Tab").size(20).color(p.accent_orange),
            text(title_line).size(15).color(p.text_primary),
            text(sub_line).size(13).color(p.text_secondary),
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

/// Safe fallback tab rendered when CLI/IPC opens a URL unclaimed by any enabled plugin and no
/// explicit fallback browser binary is configured (preventing OS default-browser spawn loops).
pub fn view_unclaimed_url_tab<'a>(
    url: &str,
    has_explicit_fallback: bool,
    is_standalone: bool,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let url_owned = url.to_string();
    let msg_line = format!("No enabled plugin claims: {}", url);

    let mut action_row: iced::widget::Row<Element<'_, DefaultViewMessage>> =
        row![].spacing(8).align_y(Alignment::Center);
    if has_explicit_fallback {
        action_row = action_row.push(toolbar_button(
            "Open in Fallback Browser",
            &p,
            DefaultViewMessage::OpenExplicitFallbackBrowser(url_owned),
        ));
    }
    action_row = action_row.push(toolbar_button(
        "Configure Fallback Browser",
        &p,
        DefaultViewMessage::OpenSettingsSection("privacy".to_string()),
    ));
    if !is_standalone {
        action_row = action_row.push(toolbar_button(
            "Manage Plugins",
            &p,
            DefaultViewMessage::OpenSettingsSection("plugins".to_string()),
        ));
    }

    let card = container(
        column![
            text("🌐 Unclaimed External Link")
                .size(20)
                .color(p.text_primary),
            text(msg_line).size(14).color(p.text_secondary),
            text("Configure an explicit fallback browser command in Settings to open unclaimed links safely without OS default-browser loops.")
                .size(12)
                .color(p.text_muted),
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
    let p = *palette;
    let mut bar: iced::widget::Row<Element<'_, DefaultViewMessage>> =
        row![text("View:").size(12).color(p.text_muted).boxed()]
            .spacing(6)
            .align_y(Alignment::Center);

    bar = bar.push(toolbar_toggle_button(
        "Auto",
        configured_mode == ContainerViewMode::Auto,
        &p,
        DefaultViewMessage::SetContainerMode(container_id, ContainerViewMode::Auto),
    ));
    if can_plugin_merge {
        bar = bar.push(toolbar_toggle_button(
            "Merged Stream",
            configured_mode == ContainerViewMode::PluginMerged,
            &p,
            DefaultViewMessage::SetContainerMode(container_id, ContainerViewMode::PluginMerged),
        ));
    }
    if has_feed_items || !can_plugin_merge {
        bar = bar.push(toolbar_toggle_button(
            "Unified Feed",
            configured_mode == ContainerViewMode::UnifiedFeed,
            &p,
            DefaultViewMessage::SetContainerMode(container_id, ContainerViewMode::UnifiedFeed),
        ));
    }
    bar = bar.push(toolbar_toggle_button(
        "Folder Overview",
        configured_mode == ContainerViewMode::FolderOverview,
        &p,
        DefaultViewMessage::SetContainerMode(container_id, ContainerViewMode::FolderOverview),
    ));

    if resolved_mode == ContainerViewMode::UnifiedFeed && unprojected_plugin_count > 0 {
        let note = format!(
            "{} child tab(s) have no feed items yet",
            unprojected_plugin_count
        );
        bar = bar.push(Space::new().width(Length::Fixed(8.0)).boxed());
        bar = bar.push(text(note).size(11).color(p.text_muted).boxed());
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

fn unified_feed_header_text(item: &FeedItem) -> String {
    match (&item.author, &item.title) {
        (Some(a), Some(t)) if !t.is_empty() => format!("{a} — {t}"),
        (None, Some(t)) if !t.is_empty() => t.clone(),
        (Some(a), _) => a.clone(),
        _ => item.source_label.clone(),
    }
}

fn unified_feed_card_spec<'a>(
    item: &'a FeedItem,
    is_matched: bool,
    stream_ctrl: &VirtualStreamController<()>,
    media_cache: Option<&MediaCache>,
    est_inner_w: f32,
    max_exp_h: f32,
) -> UniversalCardSpec<'a> {
    let badge_str = format!("{} {}", item.plugin_badge, item.source_label);
    let header_str = unified_feed_header_text(item);
    let item_key = item.stable_u64_key();
    let media = match (&item.thumbnail_path, media_cache) {
        (Some(thumb_path), Some(cache)) => CardMedia::<()>::for_item(item_key)
            .thumbnail(thumb_path.clone())
            .full_media(thumb_path.clone())
            .max_thumbnail_box(56.0)
            .expansion_mode(stream_ctrl.stream.root_media_expansion_mode(item_key))
            .layout_bounds(est_inner_w, max_exp_h)
            .resolve_spec(cache),
        (Some(_), None) => {
            let mode = stream_ctrl.stream.root_media_expansion_mode(item_key);
            if mode.is_expanded() {
                CardMediaSpec::ExpandedImage {
                    orig_w: 125,
                    orig_h: 125,
                    max_expanded_height: max_exp_h,
                }
            } else {
                CardMediaSpec::Fixed {
                    width: 56.0,
                    height: 56.0,
                }
            }
        }
        (None, _) => CardMediaSpec::None,
    };
    UniversalCardSpec {
        header_items: vec![
            HeaderItemSpec {
                label: Cow::Owned(badge_str),
                font_size: 11.0,
                horizontal_padding: 12.0,
            },
            HeaderItemSpec {
                label: Cow::Owned(header_str),
                font_size: 13.0,
                horizontal_padding: 0.0,
            },
            HeaderItemSpec {
                label: Cow::Borrowed(&item.timestamp_display),
                font_size: 11.0,
                horizontal_padding: 0.0,
            },
        ],
        right_header_items: vec![HeaderItemSpec {
            label: Cow::Borrowed("Open →"),
            font_size: 12.0,
            horizontal_padding: 16.0,
        }],
        is_matched,
        media,
        body_text: Some(Cow::Borrowed(&item.body_summary)),
        ..UniversalCardSpec::default()
    }
}

fn unified_feed_state_hash(
    newest_first: bool,
    items: &[FeedItem],
    highlight_query: Option<&str>,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    newest_first.hash(&mut hasher);
    items.len().hash(&mut hasher);
    highlight_query.hash(&mut hasher);
    let mut content_mix: u64 = 0;
    for (i, it) in items.iter().enumerate() {
        let len_sig = (it.body_summary.len() as u64)
            ^ ((it.title.as_deref().map_or(0, str::len) as u64) << 16)
            ^ ((u64::from(it.thumbnail_path.is_some())) << 32);
        content_mix = content_mix.wrapping_add(len_sig.rotate_left((i & 63) as u32));
    }
    content_mix.hash(&mut hasher);
    hasher.finish()
}

/// Computes per-item heights (preferring cached exact measurements from `stream_ctrl`) for
/// viewport focus clamping and scroll updates on a `Container` `UnifiedFeed`.
pub fn estimate_unified_feed_item_heights(
    items: &[FeedItem],
    stream_ctrl: &VirtualStreamController<()>,
    newest_first: bool,
) -> Vec<f32> {
    estimate_unified_feed_item_heights_with_search(items, stream_ctrl, newest_first, None)
}

/// Computes per-item heights for a `Container` `UnifiedFeed`, accounting for active search
/// highlight state when present.
pub fn estimate_unified_feed_item_heights_with_search(
    items: &[FeedItem],
    stream_ctrl: &VirtualStreamController<()>,
    newest_first: bool,
    search: Option<&TabSearchState>,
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
    let est_inner_w = (vp_w - 32.0 - 28.0).max(160.0);
    let max_exp_h = (vp_h * 0.82).max(200.0);
    let mut cfg = VirtualStreamConfig::new("unified_feed_est");
    cfg.width_mode = CardWidthMode::Expand;
    cfg.state_hash = unified_feed_state_hash(newest_first, items, highlight_query);
    let geometry_key = stream_ctrl.effective_geometry_key(&cfg, vp_w, vp_h);

    let mut heights = Vec::with_capacity(items.len());
    let keys: Vec<u64> = items
        .iter()
        .map(|it| bough_core::clamp_stream_item_key(it.stable_u64_key()))
        .collect();
    let cached_heights: Vec<Option<f32>> =
        if let Ok(guard) = stream_ctrl.measured_cache.read() {
            keys.iter()
                .map(|&k| guard.get_any_height(geometry_key, k))
                .collect()
        } else {
            vec![None; items.len()]
        };
    for (idx, item) in items.iter().enumerate() {
        if let Some(h) = cached_heights[idx] {
            heights.push(h);
            continue;
        }
        let exact = items.len() <= 220
            || idx.abs_diff(stream_ctrl.focused_idx()) <= 64
            || idx + 48 >= items.len();
        let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
        let (_, _, h) = compute_universal_card_geometry(
            &unified_feed_card_spec(
                item,
                is_matched,
                stream_ctrl,
                None,
                est_inner_w,
                max_exp_h,
            ),
            CardWidthMode::Expand,
            0.0,
            vp_w,
            vp_h,
            32.0,
            exact,
        );
        heights.push(h);
    }
    heights
}

/// Rendering context for [`view_container_unified_feed`].
pub struct UnifiedFeedViewContext<'a, 'b> {
    pub search: Option<&'b TabSearchState>,
    pub mode_bar: Option<Element<'a, DefaultViewMessage>>,
    pub media_cache: &'b MediaCache,
    pub image_scaling_mode: ImageScalingMode,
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
    stream_ctrl: &'a VirtualStreamController<()>,
    ctx: UnifiedFeedViewContext<'a, '_>,
) -> Element<'a, DefaultViewMessage> {
    let p = ctx.palette;
    let media_cache = ctx.media_cache;
    let image_scaling_mode = ctx.image_scaling_mode;
    let modifiers = ctx.modifiers;
    let sort_label = if newest_first {
        "Sort: Newest"
    } else {
        "Sort: Oldest"
    };

    let toolbar = Toolbar::new(&p)
        .title(format!("📁 {}", folder_title))
        .push_pill(format!("{} feed items", items.len()))
        .push_button(sort_label, DefaultViewMessage::ToggleFeedSortOrder)
        .push_right_button("+ New Child Tab", DefaultViewMessage::OpenNewChildTab)
        .view();

    let body: Element<'a, DefaultViewMessage> = if items.is_empty() {
        container(
            column![
                text("No Unified Feed Items Yet")
                    .size(16)
                    .color(p.text_primary),
                text("Open or refresh tabs inside this container to populate the cross-plugin timeline.")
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
        let highlight_query = ctx
            .search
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
        let est_inner_w = (vp_w - 32.0 - 28.0).max(160.0);
        let max_exp_h = (vp_h * 0.82).max(200.0);

        let focused_idx = stream_ctrl
            .focused_idx()
            .min(items.len().saturating_sub(1));
        let mut cfg = VirtualStreamConfig::new(unified_feed_scroller_id(container_id))
            .focused(Some(focused_idx));
        cfg.width_mode = CardWidthMode::Expand;
        cfg.state_hash = unified_feed_state_hash(newest_first, items, highlight_query);
        cfg.cache_item_layouts = true;

        stream_ctrl.view_cards_with_keys(
            items.len(),
            cfg,
            |idx| items[idx].stable_u64_key(),
            |idx| {
                let item = &items[idx];
                let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
                unified_feed_card_spec(
                    item,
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
                let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
                let header_str = unified_feed_header_text(item);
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

                let body_el = stream_ctrl.selectable_body(
                    idx,
                    item_key,
                    None,
                    &item.body_summary,
                    SelectableBodyStyle::new(&p, 1.0, 13.0),
                    move |message| DefaultViewMessage::UnifiedFeedStream {
                        container_id,
                        message,
                    },
                );

                let mut card = UniversalCard::new(idx, &p)
                    .id(unified_feed_card_id(container_id, idx))
                    .width(width_len)
                    .focused(idx == focused_idx)
                    .matched(is_matched)
                    .semantic_border(semantic_border)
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
                    .push_header_item(badge_btn)
                    .push_header_item(text(header_str).size(13).color(p.accent).boxed())
                    .push_header_item(
                        text(time_str)
                            .size(11)
                            .wrapping(iced::widget::text::Wrapping::None)
                            .color(p.text_muted)
                            .boxed(),
                    )
                    .push_right_header_item(open_btn)
                    .body(body_el);

                if let Some(ref thumb_path) = item.thumbnail_path {
                    let inner_w = (outer_w - 28.0).max(160.0);
                    let built_media = CardMedia::for_stream_item(
                        &stream_ctrl.stream,
                        idx,
                        item_key,
                        None,
                        move |message| DefaultViewMessage::UnifiedFeedStream {
                            container_id,
                            message,
                        },
                    )
                    .thumbnail(thumb_path.clone())
                    .full_media(thumb_path.clone())
                    .max_thumbnail_box(56.0)
                    .image_scaling_mode(image_scaling_mode)
                    .modifiers(modifiers)
                    .layout_bounds(inner_w, max_exp_h)
                    .build(media_cache, &p);
                    card = card.card_media(built_media);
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

pub fn view_container_overview_with_bar_and_scroll<'a, R: RouteMeta + Clone>(
    container_id: TabId,
    tab_tree: &'a TabTree<R>,
    mode_bar: Option<Element<'a, DefaultViewMessage>>,
    smooth_wheel_scrolling: bool,
    palette: &AppPalette,
) -> Element<'a, DefaultViewMessage> {
    let p = *palette;
    let folder_title = tab_tree
        .nodes
        .get(&container_id)
        .map(|n| n.title.clone())
        .unwrap_or_else(|| "Container".to_string());

    let mut descendants = Vec::new();
    collect_descendants_with_depth(tab_tree, container_id, 0, &mut descendants);

    let toolbar = Toolbar::new(palette)
        .title(format!("📁 {}", folder_title))
        .push_pill(format!("{} child tabs", descendants.len()))
        .push_right_button("+ New Child Tab", DefaultViewMessage::OpenNewChildTab)
        .view();

    let content_body: Element<'a, DefaultViewMessage> = if descendants.is_empty() {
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

        for (child_id, rel_depth) in descendants {
            let Some(node) = tab_tree.nodes.get(&child_id) else {
                continue;
            };
            let icon = node.kind.default_icon().to_string();
            let uri_hint = node.kind.canonical_uri().unwrap_or_default();

            let mut row_items: iced::widget::Row<Element<'_, DefaultViewMessage>> =
                row![].spacing(8).align_y(Alignment::Center);

            if rel_depth > 0 {
                row_items = row_items.push(
                    Space::new()
                        .width(Length::Fixed((rel_depth as f32) * 16.0))
                        .boxed(),
                );
            }

            let focus_btn = button(
                row![
                    text(icon).size(14),
                    text(node.title.clone()).size(14).color(p.text_primary),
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

            if let Some(alert) = &node.badge.alert_label {
                let pill = container(text(alert.clone()).size(11).color(p.text_primary))
                    .padding([3, 7])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.danger.into()),
                        border: iced::Border {
                            radius: 10.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                row_items = row_items.push(pill.boxed());
            } else if node.badge.primary_count > 0 {
                let label = if node.badge.highlight_count > 0 {
                    let hl = node.badge.highlight_label.as_deref().unwrap_or("You");
                    format!(
                        "+{} ({} {})",
                        node.badge.primary_count, node.badge.highlight_count, hl
                    )
                } else {
                    format!("+{}", node.badge.primary_count)
                };
                let bg = if node.badge.highlight_count > 0 {
                    p.accent_orange
                } else {
                    p.accent
                };
                let pill = container(text(label).size(11).color(p.text_primary))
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

        scrollable(list_col)
            .auto_scroll(true)
            .smooth_scroll(smooth_wheel_scrolling)
            .height(Length::Fill)
            .boxed()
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

fn collect_descendants_with_depth<R: RouteMeta + Clone>(
    tab_tree: &TabTree<R>,
    parent_id: TabId,
    depth: usize,
    out: &mut Vec<(TabId, usize)>,
) {
    if let Some(node) = tab_tree.nodes.get(&parent_id) {
        for &child_id in &node.children {
            out.push((child_id, depth));
            collect_descendants_with_depth(tab_tree, child_id, depth + 1, out);
        }
    }
}
