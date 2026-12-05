pub mod composer;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use scry_core::{
    CardWidthMode, PluginTabStore, TabId, TimestampDisplayMode, clamp_stream_item_key,
};
use scry_iced::{
    AppPalette, AuthRecoveryBanner, CardMediaGrid, CardMediaGridTile, CustomColorsExt,
    DockablePanelContent, IntoRegisteredPlugin, MediaCache, OffscreenScreenshotRenderer,
    PageLayout, PluginInputRole, PluginSnapshot, PluginStateRef, PluginView, PluginViewContext,
    PluginViewUpdateResult, RegisteredPluginBundle, RenderedScreenshot, SharedPrivateBytes,
    Toolbar, UniversalCard, ViewEvent, VirtualStreamConfig, VirtualStreamController,
    VirtualStreamMessage, VirtualStreamOutcome, VirtualStreamUpdateParams,
    build_iced_rich_text_spans, compute_universal_card_geometry,
    execute_scroll_intents_with_animation, link_yielding_click_area,
    render_element_to_rendered_screenshot, render_rich_text_spans, stream_media_tile_id,
    text_input_style, toolbar_toggle_button_style, universal_card_nested_rail, universal_card_pill,
    wrap_screenshot_card_column,
};
use scry_runtime::{CompiledTextMatcher, PluginUpdateContext, ScrollIntent};
use iced::widget::{
    Id, Space, button, column, container, image, rich_text, row, span, text, text_editor,
    text_input,
};
use iced::{Alignment, Element, Length, Padding, Task, Widget};

use crate::core::card_spec::{
    build_nested_node_card_spec, build_stream_item_card_spec_with_index, card_padding_for_depth,
    format_compact_count, format_poll_option_line, format_x_post_timestamp, to_core_tile_kind,
    unloaded_reply_count_for_post,
};
use crate::core::nested_replies::{
    ProjectedXNestedNode, XReplyBacklink, build_tab_reply_index_filtered, project_x_nested_replies,
};
use crate::core::{
    X_COMPOSER_PANEL_KEY, XCore, XMessage, XScreenshotJob, XStreamProjection, XTabSession,
    format_x_last_refreshed_pill,
};
use crate::model::post::{
    ConversationDisplayMode, XNestedPath, XPoll, XPost, XRichLink, XStreamItem, XSubKey,
    build_x_rich_spans,
};
use crate::model::route::{
    ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XRoute,
};
use crate::model::timeline::{
    XUserProfile, fallback_common_trend_locations, filter_trend_locations,
};

use self::composer::{
    X_COMPOSER_BODY_INPUT_ID, XIcedComposerBuffers, render_iced_inline_confirmations,
    render_iced_post_footer, view_composer_panel,
};

#[derive(Debug, Clone)]
pub enum XIcedViewMsg {
    Stream(TabId, VirtualStreamMessage<XSubKey>),
    ComposerEditorAction {
        is_private: bool,
        action: text_editor::Action,
    },
}

fn x_scroller_id(tab_id: TabId) -> Id {
    Id::from(format!("x_stream_scroller_{tab_id}"))
}

pub fn x_card_id(tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!(
        "x_card_{}_{}",
        tab_id,
        clamp_stream_item_key(item_key)
    ))
}

pub fn x_card_body_id(tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!(
        "x_card_body_{}_{}",
        tab_id,
        clamp_stream_item_key(item_key)
    ))
}

fn x_nested_card_id(tab_id: TabId, path_slice: &[u64]) -> Id {
    let mut s = format!("x_nested_card_{tab_id}");
    for &id in path_slice {
        s.push('_');
        s.push_str(&id.to_string());
    }
    Id::from(s)
}

fn x_nested_body_id(tab_id: TabId, path_slice: &[u64]) -> Id {
    let mut s = format!("x_nested_body_{tab_id}");
    for &id in path_slice {
        s.push('_');
        s.push_str(&id.to_string());
    }
    Id::from(s)
}

pub fn x_quoted_card_id(tab_id: TabId, origin_status_id: u64, quoted_id: u64) -> Id {
    Id::from(format!("x_quoted_card_{tab_id}_{origin_status_id}_{quoted_id}"))
}

pub fn x_nested_media_tile_id(tab_id: TabId, path_slice: &[u64], tile_idx: usize) -> Id {
    let mut s = format!("x_nested_media_{tab_id}");
    for &id in path_slice {
        s.push('_');
        s.push_str(&id.to_string());
    }
    s.push('_');
    s.push_str(&tile_idx.to_string());
    Id::from(s)
}

fn x_nested_media_tile_zoom_id(tab_id: TabId, path_slice: &[u64], tile_idx: usize) -> Id {
    let mut s = format!("x_nested_media_zoom_{tab_id}");
    for &id in path_slice {
        s.push('_');
        s.push_str(&id.to_string());
    }
    s.push('_');
    s.push_str(&tile_idx.to_string());
    Id::from(s)
}

fn x_nested_media_tile_hscroll_id(tab_id: TabId, path_slice: &[u64], tile_idx: usize) -> Id {
    let mut s = format!("x_nested_media_hscroll_{tab_id}");
    for &id in path_slice {
        s.push('_');
        s.push_str(&id.to_string());
    }
    s.push('_');
    s.push_str(&tile_idx.to_string());
    Id::from(s)
}

#[derive(Debug, Default)]
pub struct XIcedView {
    controllers: HashMap<TabId, VirtualStreamController<XSubKey>>,
    stashed_controllers: HashMap<TabId, (VirtualStreamController<XSubKey>, bool)>,
    composer_buffers: XIcedComposerBuffers,
    smooth_wheel_scrolling: bool,
    smooth_keyboard_scrolling: bool,
    last_post_font_size: std::cell::Cell<Option<u16>>,
}

impl XIcedView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has_stashed_tab(&self, tab_id: TabId) -> bool {
        self.stashed_controllers.contains_key(&tab_id)
    }

    pub fn has_live_tab(&self, tab_id: TabId) -> bool {
        self.controllers.contains_key(&tab_id)
    }

    pub fn controller(&self, tab_id: TabId) -> Option<&VirtualStreamController<XSubKey>> {
        self.controllers.get(&tab_id)
    }

    fn ensure_controller_mut(&mut self, tab_id: TabId) -> &mut VirtualStreamController<XSubKey> {
        let stashed = &mut self.stashed_controllers;
        self.controllers
            .entry(tab_id)
            .or_insert_with(|| stashed.remove(&tab_id).map(|(c, _)| c).unwrap_or_default())
    }

    fn resolve_projection(core: &XCore, tab: &XTabSession) -> XStreamProjection {
        tab.projection(&core.settings)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_stream_surface<'a>(
        &'a self,
        core: &'a XCore,
        tab_id: TabId,
        tab_opt: Option<&'a XTabSession>,
        snap: PluginSnapshot<'a, XRoute, XTabSession>,
        ctx: PluginViewContext<'a>,
        toolbar: Toolbar<'a, ViewEvent<XMessage, XIcedViewMsg>>,
        mut outer_col: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>>,
    ) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
        let p = ctx.palette;
        self.last_post_font_size.set(Some(ctx.post_font_size));
        let scale = scry_core::post_font_scale(ctx.post_font_size);

        if let Some(tab) = tab_opt
            && let Some(ref recovery) = tab.auth_recovery
        {
            let is_priv = snap.is_tab_private(tab_id);
            let active_src = core.cookie_store.shared().cookie_import_source();
            let src_opts = core.cookie_store.shared().available_import_sources();
            let banner = AuthRecoveryBanner::new(recovery, &p)
                .scope(format!("x_tab_{tab_id}"))
                .font_scale(scale)
                .import_source(&active_src, &src_opts)
                .on_action(move |action| {
                    ViewEvent::Core(XMessage::AuthRecovery {
                        tab_id: Some(tab_id),
                        is_private: is_priv,
                        action,
                    })
                })
                .into_element();
            outer_col.push(
                container(banner)
                    .padding(Padding {
                        top: 12.0,
                        right: 16.0,
                        bottom: 4.0,
                        left: 16.0,
                    })
                    .width(Length::Fill)
                    .boxed(),
            );
        }

        let Some(tab) = tab_opt else {
            outer_col.push(
                container(text("Loading…").size(14).color(p.text_muted))
                    .padding(24)
                    .boxed(),
            );
            return PageLayout::view(
                toolbar.view(),
                column(outer_col).height(Length::Fill).boxed(),
                &p,
            );
        };

        let XStreamProjection {
            items,
            by_id: by_id_rc,
            backlinks: backlinks_rc,
            ..
        } = Self::resolve_projection(core, tab);
        if items.is_empty() {
            let status_msg = if tab.loading {
                "Loading conversation…"
            } else if let Some(ref err) = tab.error_message {
                err.as_str()
            } else if tab.has_loaded_content() {
                "No posts match the active filters."
            } else {
                "No posts available for this route yet."
            };
            outer_col.push(
                container(text(status_msg.to_string()).size(14).color(p.text_muted))
                    .padding(24)
                    .boxed(),
            );
            return PageLayout::view(
                toolbar.view(),
                column(outer_col).height(Length::Fill).boxed(),
                &p,
            );
        }

        let active_highlight_q = if let Some(s) = ctx.search {
            (s.highlight_enabled && !s.query.trim().is_empty()).then_some(s.query.trim())
        } else {
            (tab.search_highlight_enabled && !tab.search_query.trim().is_empty())
                .then_some(tab.search_query.trim())
        };
        let search_matcher = active_highlight_q.map(CompiledTextMatcher::compile_search);
        let match_set: HashSet<usize> = if let Some(hl_q) = active_highlight_q {
            core.matching_indices_for_tab(tab, hl_q).into_iter().collect()
        } else {
            HashSet::new()
        };

        let fallback_ctrl = VirtualStreamController::<XSubKey>::new();
        let ctrl = self.controllers.get(&tab_id).unwrap_or(&fallback_ctrl);
        let focused_idx = tab.stream.focused_idx.min(items.len() - 1);

        let mut config = VirtualStreamConfig::new(x_scroller_id(tab_id)).focused(Some(focused_idx));
        config.width_mode = core.settings.card_width_mode;
        config.max_card_width = core.settings.max_card_width as f32;
        config.font_scale = scale;
        let timestamp_display_mode = ctx.timestamp_display_mode;
        config.state_hash = Self::compute_state_hash_with_search(
            core,
            tab,
            active_highlight_q,
            timestamp_display_mode,
            ctx.post_font_size,
        );
        config.cache_item_layouts = true;

        let items_for_keys = std::sync::Arc::clone(&items);
        let items_for_specs = std::sync::Arc::clone(&items);
        let match_rc = std::sync::Arc::new(match_set);
        let match_for_specs = std::sync::Arc::clone(&match_rc);
        let media_cache = snap.media;
        let is_priv = ctx.is_private;
        let by_id_for_specs = std::sync::Arc::clone(&by_id_rc);
        let backlinks_for_specs = std::sync::Arc::clone(&backlinks_rc);
        let mut own_ids = HashSet::new();
        if let Some(twid) = core.cookie_store.logged_in_twid(is_priv) {
            own_ids.insert(twid);
        }
        let own_ids_rc = std::sync::Arc::new(own_ids);
        let own_for_specs = std::sync::Arc::clone(&own_ids_rc);

        let stream_el = ctrl.view_cards_with_keys(
            items.len(),
            config,
            move |idx| items_for_keys[idx].stream_key(),
            move |idx| {
                let is_hit = match_for_specs.contains(&idx);
                build_stream_item_card_spec_with_index(
                    &items_for_specs[idx],
                    tab,
                    &core.settings,
                    scale,
                    is_hit,
                    timestamp_display_mode,
                    &by_id_for_specs,
                    &backlinks_for_specs,
                    &own_for_specs,
                    is_priv,
                    &|mid| {
                        tab.media_origs
                            .get(mid)
                            .is_some_and(|fk| media_cache.store().is_media_available(fk.clone()))
                    },
                )
            },
            |idx, width_len, outer_w| {
                let item = &items[idx];
                let item_key = item.stream_key();
                let is_focused = idx == focused_idx;
                let is_matched = match_rc.contains(&idx);

                match item {
                    XStreamItem::CollapsedFilterStub {
                        post,
                        matched_rule_label,
                        depth,
                    } => {
                        let pad = card_padding_for_depth(*depth);
                        let stub = scry_iced::CollapsedCardStubSpec::new(
                            format!("post by @{}", post.author.handle),
                            Some(std::borrow::Cow::Borrowed(matched_rule_label.as_str())),
                        );
                        UniversalCard::new(idx, &p)
                            .id(x_card_id(tab_id, item_key))
                            .body_id(x_card_body_id(tab_id, item_key))
                            .width(width_len)
                            .padding(Padding {
                                top: 6.0,
                                right: pad.right,
                                bottom: 6.0,
                                left: pad.left,
                            })
                            .font_scale(scale)
                            .focused(is_focused)
                            .matched(is_matched)
                            .pointer_cursor(true)
                            .modifiers(ctx.modifiers)
                            .selectable(
                                tab.stream.is_card_selected(post.status_id),
                                ViewEvent::Core(XMessage::TogglePostSelection {
                                    tab_id,
                                    status_id: post.status_id,
                                }),
                            )
                            .collapsed_stub(
                                stub,
                                ViewEvent::Core(XMessage::ToggleFilterStubExpanded {
                                    tab_id,
                                    status_id: post.status_id,
                                }),
                            )
                            .into_element()
                    }
                    XStreamItem::ShowMoreReplies { cursor_item } => {
                        let is_expanding = tab.expanding_cursors.contains(&cursor_item.cursor);
                        let lbl = if is_expanding {
                            "⏳ Loading replies…".to_string()
                        } else {
                            format!("💬 {}", cursor_item.label)
                        };
                        let pad = card_padding_for_depth(cursor_item.depth);
                        UniversalCard::new(idx, &p)
                            .id(x_card_id(tab_id, item_key))
                            .body_id(x_card_body_id(tab_id, item_key))
                            .width(width_len)
                            .padding(Padding {
                                top: pad.top,
                                right: pad.right,
                                bottom: pad.bottom,
                                left: pad.left,
                            })
                            .font_scale(scale)
                            .focused(is_focused)
                            .pointer_cursor(true)
                            .push_header_item(
                                text(lbl).size((13.0 * scale).round()).color(p.accent).boxed(),
                            )
                            .on_press(ViewEvent::Core(XMessage::ExpandReplyCursor {
                                tab_id,
                                cursor: cursor_item.cursor.clone(),
                            }))
                            .into_element()
                    }
                    XStreamItem::Trend { trend } => {
                        let pad = card_padding_for_depth(0);
                        let mut card = UniversalCard::new(idx, &p)
                            .id(x_card_id(tab_id, item_key))
                            .body_id(x_card_body_id(tab_id, item_key))
                            .width(width_len)
                            .padding(Padding {
                                top: pad.top,
                                right: pad.right,
                                bottom: pad.bottom,
                                left: pad.left,
                            })
                            .font_scale(scale)
                            .focused(is_focused)
                            .matched(is_matched)
                            .pointer_cursor(true)
                            .modifiers(ctx.modifiers)
                            .selectable(
                                tab.stream.is_card_selected(item_key),
                                ViewEvent::Core(XMessage::TogglePostSelection {
                                    tab_id,
                                    status_id: item_key,
                                }),
                            )
                            .push_header_item(
                                text(format!("#{}", trend.rank))
                                    .size((12.5 * scale).round())
                                    .color(p.text_muted)
                                    .boxed(),
                            )
                            .push_header_item(
                                text(trend.name.clone())
                                    .size((14.0 * scale).round())
                                    .color(p.accent)
                                    .boxed(),
                            )
                            .on_press(ViewEvent::Core(XMessage::ActivateTrend {
                                tab_id,
                                query: trend.query.clone(),
                            }));
                        if let Some(vol) = trend.tweet_volume {
                            card = card.push_header_item(universal_card_pill(
                                format!("{} posts", format_compact_count(vol)),
                                &p,
                            ));
                        }
                        if let Some(ref ctx_str) = trend.domain_context {
                            card = card.push_sub_header(
                                text(ctx_str.clone())
                                    .size((11.5 * scale).round())
                                    .color(p.text_secondary)
                                    .boxed(),
                            );
                        }
                        card.into_element()
                    }
                    XStreamItem::LoadMoreTimeline { .. } => {
                        let lbl = if tab.loading_more {
                            "⏳ Loading more posts…".to_string()
                        } else {
                            "⬇ Load more posts".to_string()
                        };
                        let pad = card_padding_for_depth(0);
                        UniversalCard::new(idx, &p)
                            .id(x_card_id(tab_id, item_key))
                            .body_id(x_card_body_id(tab_id, item_key))
                            .width(width_len)
                            .padding(Padding {
                                top: pad.top,
                                right: pad.right,
                                bottom: pad.bottom,
                                left: pad.left,
                            })
                            .font_scale(scale)
                            .focused(is_focused)
                            .pointer_cursor(true)
                            .push_header_item(
                                text(lbl).size((13.0 * scale).round()).color(p.accent).boxed(),
                            )
                            .on_press(ViewEvent::Core(XMessage::LoadNextTimelinePage(tab_id)))
                            .into_element()
                    }
                    XStreamItem::Post {
                        post,
                        depth,
                        is_focal,
                        is_ancestor,
                    } => {
                        let pad = card_padding_for_depth(*depth);
                        let inner_w = (outer_w - pad.left - pad.right - 4.0).max(160.0);

                        let is_expanded_stub = tab.stream.is_filter_stub_expanded(post.status_id);
                        let mut card = UniversalCard::new(idx, &p)
                            .id(x_card_id(tab_id, item_key))
                            .body_id(x_card_body_id(tab_id, item_key))
                            .width(width_len)
                            .padding(Padding {
                                top: pad.top,
                                right: pad.right,
                                bottom: pad.bottom,
                                left: pad.left,
                            })
                            .font_scale(scale)
                            .focused(is_focused)
                            .matched(is_matched)
                            .modifiers(ctx.modifiers)
                            .selectable(
                                tab.stream.is_card_selected(post.status_id),
                                ViewEvent::Core(XMessage::TogglePostSelection {
                                    tab_id,
                                    status_id: post.status_id,
                                }),
                            )
                            .expanded_filter_stub_maybe(is_expanded_stub.then(|| {
                                ViewEvent::Core(XMessage::ToggleFilterStubExpanded {
                                    tab_id,
                                    status_id: post.status_id,
                                })
                            }))
                            .on_press(ViewEvent::View(XIcedViewMsg::Stream(
                                tab_id,
                                VirtualStreamMessage::FocusItem {
                                    index: idx,
                                    sub_key: None,
                                },
                            )));

                        if *is_focal {
                            card = card.semantic_border(Some((p.accent_green, 1.5)));
                        }

                        let author_lbl = if post.author.verified {
                            format!("{} ✓", post.author.name)
                        } else if post.author.protected {
                            format!("{} 🔒", post.author.name)
                        } else {
                            post.author.name.clone()
                        };
                        card = card
                            .push_header_item(
                                text(author_lbl)
                                    .size((13.5 * scale).round())
                                    .color(p.text_primary)
                                    .boxed(),
                            )
                            .push_header_item(
                                text(format!("@{}", post.author.handle))
                                    .size((12.5 * scale).round())
                                    .color(p.text_secondary)
                                    .boxed(),
                            );

                        let ts_display = format_x_post_timestamp(post, timestamp_display_mode);
                        if !ts_display.is_empty() {
                            card = card.push_header_item(
                                text(ts_display)
                                    .size((11.5 * scale).round())
                                    .color(p.text_muted)
                                    .boxed(),
                            );
                        }
                        if *is_focal {
                            card = card.push_header_item(universal_card_pill("Focal Post", &p));
                        } else if *is_ancestor {
                            card = card.push_header_item(universal_card_pill("Ancestor", &p));
                        }
                        if post.is_note_tweet {
                            card = card.push_header_item(universal_card_pill("Long-Form", &p));
                        }
                        if post.deleted {
                            card = card.push_header_item(universal_card_pill("👻 Deleted", &p));
                        }

                        if let Some(ref reposter) = post.reposted_by {
                            card = card.push_sub_header(
                                text(format!(
                                    "🔁 Reposted by {} (@{})",
                                    reposter.name, reposter.handle
                                ))
                                .size((11.5 * scale).round())
                                .color(p.text_secondary)
                                .boxed(),
                            );
                        }
                        if let Some(ref r_handle) = post.in_reply_to_handle {
                            let root_path = XNestedPath::root(post.status_id);
                            if let Some(parent_sid) = post.in_reply_to_status_id {
                                let is_parent_open = tab.is_nested_open(root_path, parent_sid);
                                card = card.push_sub_header(render_iced_reply_to_chip(
                                    tab_id,
                                    root_path,
                                    parent_sid,
                                    r_handle,
                                    is_parent_open,
                                    scale,
                                    &p,
                                ));
                            } else {
                                card = card.push_sub_header(render_iced_static_reply_to(
                                    r_handle,
                                    (11.5 * scale).round(),
                                    &p,
                                ));
                            }
                        }

                        let root_path = XNestedPath::root(post.status_id);
                        let backlinks = backlinks_rc
                            .get(&post.status_id)
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        let (unloaded_replies, _) =
                            unloaded_reply_count_for_post(post, backlinks, tab);
                        if let Some(pills_el) = render_iced_reply_pills_row(
                            tab_id,
                            root_path,
                            backlinks,
                            unloaded_replies,
                            tab,
                            scale,
                            &p,
                        ) {
                            card = card.pills_row(pills_el);
                        }

                        if !post.text.is_empty() {
                            card = card.body(render_clickable_body(
                                tab_id,
                                &post.text,
                                search_matcher.as_ref(),
                                scale,
                                &p,
                                false,
                            ));
                        }

                        if !post.media.is_empty() {
                            let media_count = post.media.len().min(4);
                            let active_tile =
                                tab.active_tile_for_root_post(post.status_id, media_count);
                            let mut grid = CardMediaGrid::for_item(post.status_id)
                                .layout_bounds(inner_w, 560.0)
                                .after_body(true)
                                .view_context(&ctx);
                            for (t_idx, att) in post.media.iter().take(4).enumerate() {
                                let tile_u8 = t_idx as u8;
                                let sub = XSubKey::MediaTile(tile_u8);
                                let exp = tab
                                    .stream
                                    .media_expansion_mode(post.status_id, Some(&sub));
                                let blurred = post.possibly_sensitive
                                    && core.settings.blur_sensitive_media
                                    && !tab
                                        .stream
                                        .is_sensitive_revealed(post.status_id, Some(&sub));
                                let is_sub = is_focused
                                    && (tab.stream.sub_focus == Some(sub)
                                        || (media_count >= 2 && usize::from(active_tile) == t_idx));
                                let dims =
                                    att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                                let tk = tab.media_thumbs.get(&att.media_id).cloned();
                                let fk = tab.media_origs.get(&att.media_id).cloned();

                                let tile = CardMediaGridTile::for_item_tile(post.status_id, t_idx)
                                    .thumbnail_maybe(tk)
                                    .full_media_maybe(fk)
                                    .thumbnail_dims(dims)
                                    .natural_dims(dims)
                                    .kind(to_core_tile_kind(att.kind))
                                    .expansion_mode(exp)
                                    .sensitive_blurred(blurred)
                                    .sub_focused(is_sub)
                                    .on_press(ViewEvent::Core(XMessage::ActivateMediaTile {
                                        tab_id,
                                        status_id: post.status_id,
                                        tile_idx: tile_u8,
                                    }))
                                    .on_toggle_zoom(ViewEvent::Core(XMessage::ToggleMediaZoom {
                                        tab_id,
                                        status_id: post.status_id,
                                        tile_idx: tile_u8,
                                    }))
                                    .on_reveal_sensitive(ViewEvent::Core(
                                        XMessage::RevealSensitiveTile {
                                            tab_id,
                                            status_id: post.status_id,
                                            tile_idx: tile_u8,
                                        },
                                    ));
                                grid = grid.push_tile(tile);
                            }
                            card = card.card_media_grid(grid.build(media_cache, &p));
                        }

                        if let Some(ref poll) = post.poll {
                            card = card.push_extra_child(render_poll_element(poll, scale, &p));
                        }
                        if let Some(ref qp) = post.quoted_post {
                            card = card.push_extra_child(render_quoted_post_element(
                                tab_id,
                                post.status_id,
                                qp,
                                search_matcher.as_ref(),
                                scale,
                                timestamp_display_mode,
                                (core.settings.card_width_mode == CardWidthMode::Tight)
                                    .then_some(inner_w),
                                &p,
                                false,
                            ));
                        }
                        if let Some(confirm_bar) =
                            render_iced_inline_confirmations(tab_id, post, tab, &p)
                        {
                            card = card.push_extra_child(confirm_bar);
                        }

                        let is_own = core.is_own_post(post, ctx.is_private);
                        let is_post_pinned =
                            tab.is_pinned || tab.pinned_post_ids.contains(&post.status_id);
                        let is_dl_play = tab.downloading_player_posts.contains(&post.status_id);
                        card = card.footer(render_iced_post_footer(
                            tab_id,
                            post,
                            is_own,
                            ctx.is_private,
                            is_post_pinned,
                            is_dl_play,
                            scale,
                            &p,
                        ));

                        let nested_nodes = project_x_nested_replies(
                            tab,
                            post.status_id,
                            &by_id_rc,
                            &backlinks_rc,
                        );
                        if !nested_nodes.is_empty() {
                            card = card.push_extra_child(render_iced_nested_nodes(
                                tab_id,
                                &nested_nodes,
                                core,
                                tab,
                                &ctx,
                                media_cache,
                                search_matcher.as_ref(),
                                (inner_w - scry_core::NESTED_CARD_RAIL_INDENT).max(140.0),
                                scale,
                                &p,
                            ));
                        }

                        card.into_element()
                    }
                }
            },
            move |vs_msg| ViewEvent::View(XIcedViewMsg::Stream(tab_id, vs_msg)),
        );

        if outer_col.is_empty() {
            PageLayout::view(toolbar.view(), stream_el, &p)
        } else {
            outer_col.push(Space::new().height(Length::Fixed(2.0)).boxed());
            outer_col.push(stream_el);
            PageLayout::view(
                toolbar.view(),
                column(outer_col).height(Length::Fill).boxed(),
                &p,
            )
        }
    }

    fn compute_state_hash_with_search(
        core: &XCore,
        tab: &XTabSession,
        active_highlight_query: Option<&str>,
        timestamp_display_mode: TimestampDisplayMode,
        post_font_size: u16,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        tab.projection(&core.settings).revision.hash(&mut h);
        tab.loading_more.hash(&mut h);
        tab.location_picker_open.hash(&mut h);
        tab.is_pinned.hash(&mut h);
        tab.pinned_post_ids.len().hash(&mut h);
        let mut pin_xor = 0u64;
        for &pid in &tab.pinned_post_ids {
            pin_xor ^= pid.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        pin_xor.hash(&mut h);
        tab.auto_refresh.hash(&mut h);
        core.settings.blur_sensitive_media.hash(&mut h);
        tab.stream.expansion_state_hash().hash(&mut h);
        tab.stream.selection.state_hash().hash(&mut h);
        tab.stream.sub_focus.hash(&mut h);
        tab.media_thumbs.len().hash(&mut h);
        tab.media_origs.len().hash(&mut h);
        tab.user_profile.is_some().hash(&mut h);
        tab.trend_locations.len().hash(&mut h);
        tab.pending_repost_confirm.hash(&mut h);
        tab.pending_delete_confirm.hash(&mut h);
        tab.loading_inline_threads.len().hash(&mut h);
        tab.downloading_player_posts.len().hash(&mut h);
        active_highlight_query.hash(&mut h);
        timestamp_display_mode.hash(&mut h);
        post_font_size.hash(&mut h);
        h.finish()
    }
}

impl IntoRegisteredPlugin for XCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, XIcedView::new())
    }
}

pub type XRichBodyLink = XRichLink;

/// Builds syntax-highlighted [`iced::widget::text::Span`] fragments for an X post body, coloring
/// `@handle` mentions, `#hashtags`, and inline `http(s)://` URLs in `palette.accent` while keeping
/// surrounding prose in `palette.text_primary`.
pub fn build_x_highlighted_spans<'a>(
    raw_text: &str,
    p: &AppPalette,
    interactive_links: bool,
) -> Vec<iced::widget::text::Span<'a, XRichBodyLink>> {
    let spans = build_x_rich_spans(raw_text, &[]);
    build_iced_rich_text_spans(&spans, p.text_primary, p, interactive_links)
}

fn dispatch_iced_x_link(
    tab_id: TabId,
    lnk: XRichLink,
) -> ViewEvent<XMessage, XIcedViewMsg> {
    match lnk {
        XRichLink::Mention(handle) => ViewEvent::Core(XMessage::ActivateMention { tab_id, handle }),
        XRichLink::Hashtag(tag) => ViewEvent::Core(XMessage::ActivateHashtag { tab_id, tag }),
        XRichLink::Url(url) => ViewEvent::Core(XMessage::OpenOutboundUrl { tab_id, url }),
    }
}

fn render_iced_static_reply_to<'a>(
    reply_handle: &str,
    font_sz: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    rich_text([
        span("↩ Replying to ").color(p.text_muted),
        span(format!("@{reply_handle}")).color(p.accent),
    ])
    .on_link_click(iced::never)
    .size(font_sz)
    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
    .boxed()
}

fn render_clickable_body<'a>(
    tab_id: TabId,
    raw_text: &str,
    search_matcher: Option<&CompiledTextMatcher>,
    scale: f32,
    p: &AppPalette,
    for_screenshot: bool,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let font_sz = (13.5 * scale).round();
    let match_ranges = search_matcher
        .map(|m| m.find_ranges(raw_text))
        .unwrap_or_default();
    let spans = build_x_rich_spans(raw_text, &match_ranges);
    render_rich_text_spans(
        &spans,
        font_sz,
        p.text_primary,
        p,
        true,
        for_screenshot,
        move |lnk| dispatch_iced_x_link(tab_id, lnk),
    )
}

fn render_poll_element<'a>(
    poll: &XPoll,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let total = poll.total_votes();
    let mut rows: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = Vec::new();
    for opt in &poll.options {
        let line = format_poll_option_line(&opt.label, opt.votes, total);
        rows.push(
            container(
                text(line)
                    .size((12.0 * scale).round())
                    .color(p.text_primary),
            )
            .padding([5, 10])
            .width(Length::Fill)
            .style(move |_t| iced::widget::container::Style {
                background: Some(p_copy.bg_input.into()),
                border: iced::Border {
                    color: p_copy.border_subtle,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed(),
        );
    }
    let status_lbl = if poll.counts_are_final {
        format!("📊 Final results · {} votes", format_compact_count(total))
    } else {
        format!("📊 Poll · {} votes", format_compact_count(total))
    };
    rows.push(
        text(status_lbl)
            .size((11.0 * scale).round())
            .color(p.text_muted)
            .boxed(),
    );
    column(rows).spacing(4).width(Length::Fill).boxed()
}

fn render_iced_reply_to_chip<'a>(
    tab_id: TabId,
    parent_path: XNestedPath,
    parent_status_id: u64,
    reply_handle: &str,
    is_open: bool,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let lbl = if is_open {
        format!("↩ @{reply_handle} ▾")
    } else {
        format!("↩ Replying to @{reply_handle}")
    };
    button(text(lbl).size((11.0 * scale).round()))
        .padding([2, 6])
        .style(move |_theme, status| {
            let hov = matches!(status, iced::widget::button::Status::Hovered);
            iced::widget::button::Style {
                background: Some(
                    if hov {
                        p_copy.bg_card_hover
                    } else {
                        p_copy.bg_input
                    }
                    .into(),
                ),
                text_color: if is_open || hov {
                    p_copy.accent_hover
                } else {
                    p_copy.accent
                },
                border: iced::Border {
                    color: if is_open || hov {
                        p_copy.accent
                    } else {
                        p_copy.border_subtle
                    },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .on_press(ViewEvent::Core(XMessage::ToggleNestedTarget {
            tab_id,
            parent_path,
            target_status_id: parent_status_id,
        }))
        .boxed()
}

fn render_iced_reply_pills_row<'a>(
    tab_id: TabId,
    parent_path: XNestedPath,
    backlinks: &[XReplyBacklink],
    unloaded_replies: u64,
    tab: &XTabSession,
    scale: f32,
    p: &AppPalette,
) -> Option<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> {
    let p_copy = *p;
    if backlinks.is_empty() {
        if unloaded_replies == 0 {
            return None;
        }
        let is_fetching = tab.loading_inline_threads.contains(&parent_path.leaf_id());
        let lbl = if is_fetching {
            "⏳ Loading replies…".to_string()
        } else {
            format!("💬 Show {} replies", format_compact_count(unloaded_replies))
        };
        let chip = button(text(lbl).size((11.0 * scale).round()))
            .padding([2, 7])
            .style(move |_theme, status| {
                let hov = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if hov {
                            p_copy.bg_card_hover
                        } else {
                            p_copy.bg_input
                        }
                        .into(),
                    ),
                    text_color: p_copy.accent,
                    border: iced::Border {
                        color: if hov {
                            p_copy.accent
                        } else {
                            p_copy.border_subtle
                        },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(ViewEvent::Core(XMessage::LoadMoreForPost {
                tab_id,
                status_id: parent_path.leaf_id(),
                parent_path: Some(parent_path),
            }))
            .boxed();
        return Some(chip);
    }

    let mut pills: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> =
        Vec::with_capacity(backlinks.len() + 2);
    pills.push(
        text("Replies:")
            .size((11.0 * scale).round())
            .color(p.text_muted)
            .boxed(),
    );
    for bl in backlinks {
        let is_open = tab.is_nested_open(parent_path, bl.status_id);
        let icon = if bl.is_quote { "❝" } else { "↪" };
        let lbl = format!("{icon} @{}", bl.author_handle);
        let target_sid = bl.status_id;
        pills.push(
            button(
                text(lbl)
                    .size((11.0 * scale).round())
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .padding([2, 6])
            .style(move |_theme, status| {
                let hov = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if hov {
                            p_copy.bg_card_hover
                        } else {
                            p_copy.bg_card_alt
                        }
                        .into(),
                    ),
                    text_color: if is_open || hov {
                        p_copy.accent
                    } else {
                        p_copy.text_secondary
                    },
                    border: iced::Border {
                        color: if is_open || hov {
                            p_copy.accent
                        } else {
                            p_copy.border_subtle
                        },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(ViewEvent::Core(XMessage::ToggleNestedTarget {
                tab_id,
                parent_path,
                target_status_id: target_sid,
            }))
            .boxed(),
        );
    }
    if unloaded_replies > 0 {
        let leaf_sid = parent_path.leaf_id();
        let is_fetching = tab.loading_inline_threads.contains(&leaf_sid);
        let more_lbl = if is_fetching {
            "⏳ Loading…".to_string()
        } else {
            format!("⬇ +{} more", format_compact_count(unloaded_replies))
        };
        pills.push(
            button(
                text(more_lbl)
                    .size((11.0 * scale).round())
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .padding([2, 6])
            .style(move |_theme, status| {
                let hov = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if hov {
                            p_copy.bg_card_hover
                        } else {
                            p_copy.bg_input
                        }
                        .into(),
                    ),
                    text_color: p_copy.accent,
                    border: iced::Border {
                        color: if hov {
                            p_copy.accent
                        } else {
                            p_copy.border_subtle
                        },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(ViewEvent::Core(XMessage::LoadMoreForPost {
                tab_id,
                status_id: leaf_sid,
                parent_path: Some(parent_path),
            }))
            .boxed(),
        );
    }
    Some(
        row(pills)
            .spacing(6)
            .align_y(Alignment::Center)
            .wrap()
            .boxed(),
    )
}

fn resolve_iced_nested_node_widths(
    node: &ProjectedXNestedNode,
    tab: &XTabSession,
    settings: &crate::model::settings::XSettings,
    media_cache: &MediaCache,
    avail_outer_w: f32,
    scale: f32,
    timestamp_display_mode: TimestampDisplayMode,
) -> (Length, Length, f32) {
    if settings.card_width_mode == CardWidthMode::Tight {
        let nested_spec = build_nested_node_card_spec(
            node,
            tab,
            settings,
            scale,
            timestamp_display_mode,
            &|mid| {
                tab.media_origs
                    .get(mid)
                    .is_some_and(|fk| media_cache.store().is_media_available(fk.clone()))
            },
        );
        let configured_max_w = settings.max_card_width as f32;
        let max_avail_w = if configured_max_w > 0.0 {
            avail_outer_w.min(configured_max_w).max(140.0)
        } else {
            avail_outer_w.max(140.0)
        };
        let (_, raw_outer_w, _) = compute_universal_card_geometry(
            &nested_spec,
            CardWidthMode::Tight,
            max_avail_w,
            max_avail_w,
            720.0,
            0.0,
            true,
        );
        let child_outer_w = raw_outer_w.min(max_avail_w).max(140.0);
        let rail_w = child_outer_w + scry_core::NESTED_CARD_RAIL_INDENT;
        let child_inner_w = (child_outer_w - 26.0).max(140.0);
        (
            Length::Fixed(child_outer_w),
            Length::Fixed(rail_w),
            child_inner_w,
        )
    } else {
        let child_inner_w = (avail_outer_w - 26.0).max(140.0);
        (Length::Fill, Length::Fill, child_inner_w)
    }
}

#[allow(clippy::too_many_arguments)]
fn render_iced_nested_nodes<'a>(
    tab_id: TabId,
    nodes: &[ProjectedXNestedNode],
    core: &'a XCore,
    tab: &'a XTabSession,
    ctx: &PluginViewContext<'a>,
    media_cache: &'a MediaCache,
    search_matcher: Option<&CompiledTextMatcher>,
    avail_inner_w: f32,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let width_mode = core.settings.card_width_mode;
    let mut cards: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> =
        Vec::with_capacity(nodes.len());

    for node in nodes {
        let depth = node.path.depth();
        let (card_w_len, rail_w_len, child_inner_w) = resolve_iced_nested_node_widths(
            node,
            tab,
            &core.settings,
            media_cache,
            avail_inner_w,
            scale,
            ctx.timestamp_display_mode,
        );
        let bg_color = if depth.is_multiple_of(2) {
            p.bg_input_alt
        } else {
            p.bg_input
        };
        let is_sub_focused = matches!(
            tab.stream.sub_focus,
            Some(XSubKey::NestedPost { path, .. }) if path == node.path
        );
        let unnest_btn = button(text("✕").size((11.0 * scale).round()))
            .padding([1, 6])
            .style(move |_theme, status| {
                let hov = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(
                        if hov {
                            p_copy.bg_card_hover
                        } else {
                            p_copy.bg_card
                        }
                        .into(),
                    ),
                    text_color: if hov { p_copy.danger } else { p_copy.text_muted },
                    border: iced::Border {
                        color: if hov {
                            p_copy.danger
                        } else {
                            p_copy.border_subtle
                        },
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(ViewEvent::Core(XMessage::UnnestPath {
                tab_id,
                path: node.path,
            }))
            .boxed();

        let Some(ref post) = node.post else {
            let lbl = if node.is_loading {
                format!("⏳ Loading post #{}…", node.status_id)
            } else {
                format!("Post #{} unavailable", node.status_id)
            };
            cards.push(universal_card_nested_rail(
                UniversalCard::new(depth, p)
                    .id(x_nested_card_id(tab_id, node.path.as_slice()))
                    .body_id(x_nested_body_id(tab_id, node.path.as_slice()))
                    .width(card_w_len)
                    .background_override(Some(bg_color))
                    .padding(Padding::from([8.0, 12.0]))
                    .compact(true)
                    .font_scale(scale)
                    .focused(is_sub_focused)
                    .push_header_item(
                        text(lbl)
                            .size((12.0 * scale).round())
                            .color(p.text_muted)
                            .boxed(),
                    )
                    .push_right_header_item(unnest_btn)
                    .into_element(),
                rail_w_len,
                is_sub_focused,
                false,
                p,
            ));
            continue;
        };

        let author_lbl = if post.author.verified {
            format!("{} ✓", post.author.name)
        } else if post.author.protected {
            format!("{} 🔒", post.author.name)
        } else {
            post.author.name.clone()
        };

        let mut card = UniversalCard::new(depth, p)
            .id(x_nested_card_id(tab_id, node.path.as_slice()))
            .body_id(x_nested_body_id(tab_id, node.path.as_slice()))
            .width(card_w_len)
            .background_override(Some(bg_color))
            .padding(Padding::from([8.0, 12.0]))
            .font_scale(scale)
            .focused(is_sub_focused)
            .push_header_item(
                text(author_lbl)
                    .size((13.0 * scale).round())
                    .color(p.text_primary)
                    .boxed(),
            )
            .push_header_item(
                text(format!("@{}", post.author.handle))
                    .size((12.0 * scale).round())
                    .color(p.text_secondary)
                    .boxed(),
            )
            .push_right_header_item(unnest_btn)
            .on_press(ViewEvent::Core(XMessage::StreamFocusSynced {
                tab_id,
                focused_idx: tab.stream.focused_idx,
                sub_focus: Some(XSubKey::NestedPost {
                    path: node.path,
                    media_tile: None,
                }),
                scroll_y: tab.stream.scroll_y,
            }));

        let ts_display = format_x_post_timestamp(post, ctx.timestamp_display_mode);
        if !ts_display.is_empty() {
            card = card.push_header_item(
                text(ts_display)
                    .size((11.0 * scale).round())
                    .color(p.text_muted)
                    .boxed(),
            );
        }
        if post.deleted {
            card = card.push_header_item(universal_card_pill("👻 Deleted", p));
        }

        if let Some(ref r_handle) = post.in_reply_to_handle {
            if let Some(parent_sid) = post.in_reply_to_status_id
                && !node.path.contains(parent_sid)
            {
                let is_open = tab.is_nested_open(node.path, parent_sid);
                card = card.push_sub_header(render_iced_reply_to_chip(
                    tab_id,
                    node.path,
                    parent_sid,
                    r_handle,
                    is_open,
                    scale,
                    p,
                ));
            } else {
                card = card.push_sub_header(render_iced_static_reply_to(
                    r_handle,
                    (11.0 * scale).round(),
                    p,
                ));
            }
        }

        let (unloaded_replies, _) = unloaded_reply_count_for_post(post, &node.backlinks, tab);
        if let Some(pills_el) = render_iced_reply_pills_row(
            tab_id,
            node.path,
            &node.backlinks,
            unloaded_replies,
            tab,
            scale,
            p,
        ) {
            card = card.pills_row(pills_el);
        }

        if !post.text.is_empty() {
            card = card.body(render_clickable_body(
                tab_id,
                &post.text,
                search_matcher,
                scale,
                p,
                false,
            ));
        }

        if !post.media.is_empty() {
            let root_id = node.path.root_id();
            let media_count = post.media.len().min(4);
            let focused_media_tile = match tab.stream.sub_focus {
                Some(XSubKey::NestedPost { path, media_tile }) if path == node.path => media_tile,
                _ => None,
            };
            let active_tile =
                tab.active_tile_for_nested_path(node.path, focused_media_tile, media_count);
            let mut grid = CardMediaGrid::for_item(post.status_id)
                .layout_bounds(child_inner_w.max(140.0), 480.0)
                .after_body(true)
                .view_context(ctx);
            for (t_idx, att) in post.media.iter().take(4).enumerate() {
                let tile_u8 = t_idx as u8;
                let sub = XSubKey::NestedPost {
                    path: node.path,
                    media_tile: Some(tile_u8),
                };
                let exp = tab.stream.media_expansion_mode(root_id, Some(&sub));
                let blurred = post.possibly_sensitive
                    && core.settings.blur_sensitive_media
                    && !tab.stream.is_sensitive_revealed(root_id, Some(&sub));
                let is_tile_focused = is_sub_focused
                    && (focused_media_tile == Some(tile_u8)
                        || (media_count >= 2 && usize::from(active_tile) == t_idx));
                let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                let tk = tab.media_thumbs.get(&att.media_id).cloned();
                let fk = tab.media_origs.get(&att.media_id).cloned();

                let tile = CardMediaGridTile::new()
                    .id(x_nested_media_tile_id(tab_id, node.path.as_slice(), t_idx))
                    .zoom_button_id(x_nested_media_tile_zoom_id(
                        tab_id,
                        node.path.as_slice(),
                        t_idx,
                    ))
                    .hscroll_id(x_nested_media_tile_hscroll_id(
                        tab_id,
                        node.path.as_slice(),
                        t_idx,
                    ))
                    .thumbnail_maybe(tk)
                    .full_media_maybe(fk)
                    .thumbnail_dims(dims)
                    .natural_dims(dims)
                    .kind(to_core_tile_kind(att.kind))
                    .expansion_mode(exp)
                    .sensitive_blurred(blurred)
                    .sub_focused(is_tile_focused)
                    .on_press(ViewEvent::Core(XMessage::ActivateNestedMediaTile {
                        tab_id,
                        path: node.path,
                        tile_idx: tile_u8,
                    }))
                    .on_toggle_zoom(ViewEvent::Core(XMessage::ToggleNestedMediaZoom {
                        tab_id,
                        path: node.path,
                        tile_idx: tile_u8,
                    }))
                    .on_reveal_sensitive(ViewEvent::Core(XMessage::RevealNestedSensitiveTile {
                        tab_id,
                        path: node.path,
                        tile_idx: tile_u8,
                    }));
                grid = grid.push_tile(tile);
            }
            card = card.card_media_grid(grid.build(media_cache, p));
        }

        if let Some(ref poll) = post.poll {
            card = card.push_extra_child(render_poll_element(poll, scale, p));
        }
        if let Some(ref qp) = post.quoted_post {
            card = card.push_extra_child(render_quoted_post_element(
                tab_id,
                post.status_id,
                qp,
                search_matcher,
                scale,
                ctx.timestamp_display_mode,
                (width_mode == CardWidthMode::Tight).then_some(child_inner_w),
                p,
                false,
            ));
        }
        if let Some(confirm_bar) = render_iced_inline_confirmations(tab_id, post, tab, p) {
            card = card.push_extra_child(confirm_bar);
        }

        let is_own = core.is_own_post(post, ctx.is_private);
        let is_pinned = tab.is_pinned || tab.pinned_post_ids.contains(&post.status_id);
        let is_dl_play = tab.downloading_player_posts.contains(&post.status_id);
        card = card.footer(render_iced_post_footer(
            tab_id,
            post,
            is_own,
            ctx.is_private,
            is_pinned,
            is_dl_play,
            scale,
            p,
        ));

        if !node.children.is_empty() {
            card = card.push_extra_child(render_iced_nested_nodes(
                tab_id,
                &node.children,
                core,
                tab,
                ctx,
                media_cache,
                search_matcher,
                (child_inner_w - scry_core::NESTED_CARD_RAIL_INDENT).max(140.0),
                scale,
                p,
            ));
        }

        cards.push(universal_card_nested_rail(
            card.into_element(),
            rail_w_len,
            is_sub_focused,
            false,
            p,
        ));
    }

    let container_w = if width_mode == CardWidthMode::Tight {
        Length::Shrink
    } else {
        Length::Fill
    };
    container(column(cards).spacing(6).width(container_w))
        .padding(Padding {
            top: 4.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .width(container_w)
        .boxed()
}

#[allow(clippy::too_many_arguments)]
fn render_quoted_post_element<'a>(
    tab_id: TabId,
    origin_status_id: u64,
    qp: &XPost,
    search_matcher: Option<&CompiledTextMatcher>,
    scale: f32,
    timestamp_display_mode: TimestampDisplayMode,
    tight_max_w: Option<f32>,
    p: &AppPalette,
    for_screenshot: bool,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let match_ranges = search_matcher
        .map(|m| m.find_ranges(&qp.text))
        .unwrap_or_default();
    let qp_spans = build_x_rich_spans(&qp.text, &match_ranges);
    let qp_body = render_rich_text_spans(
        &qp_spans,
        (12.5 * scale).round(),
        p.text_primary,
        p,
        true,
        for_screenshot,
        move |lnk| dispatch_iced_x_link(tab_id, lnk),
    );
    let mut header_items = vec![
        text(qp.author.name.clone())
            .size((12.0 * scale).round())
            .color(p.text_primary)
            .boxed(),
        text(format!("@{}", qp.author.handle))
            .size((11.5 * scale).round())
            .color(p.text_secondary)
            .boxed(),
    ];
    let qp_ts = format_x_post_timestamp(qp, timestamp_display_mode);
    if !qp_ts.is_empty() {
        header_items.push(
            text(qp_ts)
                .size((11.0 * scale).round())
                .color(p.text_muted)
                .boxed(),
        );
    }
    let inner = column![
        row(header_items)
            .spacing(6)
            .align_y(Alignment::Center)
            .wrap()
            .boxed(),
        qp_body,
    ]
    .spacing(4)
    .width(Length::Fill);

    let box_width = tight_max_w
        .map(|w| Length::Fixed(w.max(120.0)))
        .unwrap_or(Length::Fill);
    let mut box_el = container(inner)
        .padding([8, 10])
        .width(box_width);
    if !for_screenshot {
        box_el = box_el.id(x_quoted_card_id(tab_id, origin_status_id, qp.status_id));
    }
    let box_el = box_el
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p_copy.bg_surface.into()),
            text_color: Some(p_copy.text_primary),
            border: iced::Border {
                color: p_copy.border_color,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .boxed();

    link_yielding_click_area(
        box_el,
        (!for_screenshot).then(|| {
            ViewEvent::Core(XMessage::ActivateQuotedPost {
                tab_id,
                origin_status_id,
                quoted_status_id: qp.status_id,
                quoted_author_handle: qp.author.handle.clone(),
            })
        }),
    )
}

fn render_user_profile_header<'a>(
    tab_id: TabId,
    prof: &XUserProfile,
    tab: &XTabSession,
    media_cache: &MediaCache,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let avatar_el: Element<'a, ViewEvent<XMessage, XIcedViewMsg>> =
        if let Some(av_key) = tab.media_thumbs.get(&prof.avatar_media_id()) {
            let handle = media_cache.resolve_handle_ref(av_key);
            image(handle)
                .width(Length::Fixed(48.0))
                .height(Length::Fixed(48.0))
                .boxed()
        } else {
            let initial = prof
                .name
                .chars()
                .next()
                .unwrap_or('@')
                .to_uppercase()
                .to_string();
            container(
                text(initial)
                    .size((18.0 * scale).round())
                    .color(p.text_primary),
            )
            .width(Length::Fixed(48.0))
            .height(Length::Fixed(48.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_t| iced::widget::container::Style {
                background: Some(p_copy.bg_input.into()),
                border: iced::Border {
                    color: p_copy.border_color,
                    width: 1.0,
                    radius: 24.0.into(),
                },
                ..Default::default()
            })
            .boxed()
        };

    let name_lbl = if prof.verified {
        format!("{} ✓", prof.name)
    } else if prof.protected {
        format!("{} 🔒", prof.name)
    } else {
        prof.name.clone()
    };

    let stats_lbl = format!(
        "{} Followers · {} Following · {} Posts",
        format_compact_count(prof.followers_count),
        format_compact_count(prof.following_count),
        format_compact_count(prof.statuses_count),
    );

    let mut info_col: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = vec![
        row![
            text(name_lbl)
                .size((16.0 * scale).round())
                .color(p.text_primary)
                .boxed(),
            text(format!("@{}", prof.handle))
                .size((13.5 * scale).round())
                .color(p.text_secondary)
                .boxed(),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap()
        .boxed(),
        text(stats_lbl)
            .size((12.0 * scale).round())
            .color(p.text_muted)
            .boxed(),
    ];

    if !prof.bio.is_empty() {
        info_col.push(render_clickable_body(
            tab_id,
            &prof.bio,
            None,
            scale,
            p,
            false,
        ));
    }
    if let Some(ref site) = prof.website_url {
        let site_url = site.clone();
        let site_lbl = format!("🔗 {site}");
        info_col.push(
            button(text(site_lbl).size((11.5 * scale).round()))
                .padding([3, 8])
                .style(move |_theme, status| {
                    let hov = matches!(status, iced::widget::button::Status::Hovered);
                    iced::widget::button::Style {
                        background: Some(
                            if hov {
                                p_copy.bg_card_hover
                            } else {
                                p_copy.bg_input
                            }
                            .into(),
                        ),
                        text_color: p_copy.accent,
                        border: iced::Border {
                            color: p_copy.border_subtle,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    }
                })
                .on_press(ViewEvent::Core(XMessage::OpenOutboundUrl {
                    tab_id,
                    url: site_url,
                }))
                .boxed(),
        );
    }

    let card_inner = row![avatar_el, column(info_col).spacing(5).width(Length::Fill)]
        .spacing(12)
        .align_y(Alignment::Start);

    container(
        container(card_inner)
            .padding([12, 16])
            .width(Length::Fill)
            .style(move |_t| iced::widget::container::Style {
                background: Some(p_copy.bg_surface.into()),
                border: iced::Border {
                    color: p_copy.border_color,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
    )
    .padding(Padding {
        top: 10.0,
        right: 16.0,
        bottom: 4.0,
        left: 16.0,
    })
    .width(Length::Fill)
    .boxed()
}

fn render_trend_location_picker<'a>(
    tab_id: TabId,
    active_woeid: u32,
    tab: &'a XTabSession,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let fallback_locs = fallback_common_trend_locations();
    let all_locs = if tab.trend_locations.is_empty() {
        fallback_locs.as_slice()
    } else {
        tab.trend_locations.as_slice()
    };
    let filtered = filter_trend_locations(all_locs, &tab.location_filter_query);
    let summary_txt = format!("{} / {} locations", filtered.len(), all_locs.len());

    let filter_input = text_input("Search country, city, or WOEID…", &tab.location_filter_query)
        .id(Id::from(format!("x_trend_loc_filter_{tab_id}")))
        .on_input(move |q| {
            ViewEvent::Core(XMessage::SetTrendLocationFilter { tab_id, query: q })
        })
        .on_submit(ViewEvent::Core(XMessage::SubmitTrendLocationFilter(tab_id)))
        .padding(6)
        .width(Length::Fixed(260.0))
        .style(move |_t, status| text_input_style(&p_copy, status))
        .boxed();

    let mut chips: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = Vec::new();
    let typed_woeid = tab
        .location_filter_query
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|&n| n > 0);
    let mut saw_typed_woeid = false;
    for loc in filtered.into_iter().take(24) {
        if typed_woeid == Some(loc.woeid) {
            saw_typed_woeid = true;
        }
        let is_active = loc.woeid == active_woeid;
        let lbl = loc.display_label();
        let target_woeid = loc.woeid;
        chips.push(
            button(text(lbl).size((11.5 * scale).round()))
                .padding([4, 8])
                .style(move |_t, status| toolbar_toggle_button_style(&p_copy, is_active, status))
                .on_press(ViewEvent::Core(XMessage::SelectTrendLocation {
                    tab_id,
                    woeid: target_woeid,
                }))
                .boxed(),
        );
    }
    if let Some(w) = typed_woeid
        && !saw_typed_woeid
    {
        let is_active = w == active_woeid;
        chips.push(
            button(text(format!("WOEID {w}")).size((11.5 * scale).round()))
                .padding([4, 8])
                .style(move |_t, status| toolbar_toggle_button_style(&p_copy, is_active, status))
                .on_press(ViewEvent::Core(XMessage::SelectTrendLocation {
                    tab_id,
                    woeid: w,
                }))
                .boxed(),
        );
    }

    let panel = column![
        row![
            filter_input,
            text(summary_txt)
                .size((12.0 * scale).round())
                .color(p.text_muted)
                .boxed(),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .wrap()
        .boxed(),
        row(chips).spacing(6).wrap().boxed(),
    ]
    .spacing(8)
    .width(Length::Fill);

    container(
        container(panel)
            .padding([10, 14])
            .width(Length::Fill)
            .style(move |_t| iced::widget::container::Style {
                background: Some(p_copy.bg_surface.into()),
                border: iced::Border {
                    color: p_copy.border_color,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
    )
    .padding(Padding {
        top: 8.0,
        right: 16.0,
        bottom: 4.0,
        left: 16.0,
    })
    .width(Length::Fill)
    .boxed()
}

impl PluginView<XCore> for XIcedView {
    type ViewMessage = XIcedViewMsg;

    fn sync_before_view(
        &mut self,
        core: &XCore,
        tabs: &PluginTabStore<XTabSession>,
        _media: &mut MediaCache,
    ) {
        self.composer_buffers.sync_from_core(core);
        let sw = self.smooth_wheel_scrolling;
        let sk = self.smooth_keyboard_scrolling;
        for (tid, tstate) in tabs.iter_live() {
            let ctrl = self.ensure_controller_mut(tid);
            ctrl.set_smooth_scrolling(sw, sk);
            ctrl.stream.focused_idx = tstate.stream.focused_idx;
            ctrl.stream.sub_focus = tstate.stream.sub_focus;
            ctrl.stream.expanded_media = tstate.stream.expanded_media.clone();
            ctrl.stream.zoomed_media = tstate.stream.zoomed_media.clone();
            ctrl.stream.expanded_bodies = tstate.stream.expanded_bodies.clone();
            ctrl.stream.revealed_sensitive_media = tstate.stream.revealed_sensitive_media.clone();
            ctrl.stream.selection = tstate.stream.selection.clone();
        }
    }

    fn view<'a>(
        &'a self,
        core: &'a XCore,
        tab_id: TabId,
        route: &XRoute,
        snap: PluginSnapshot<'a, XRoute, XTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<XMessage, Self::ViewMessage>> {
        let p = ctx.palette;
        self.last_post_font_size.set(Some(ctx.post_font_size));
        let scale = scry_core::post_font_scale(ctx.post_font_size);
        let tab_opt = snap.tab(tab_id);
        let mode = tab_opt
            .map(XTabSession::display_mode)
            .unwrap_or(core.settings.default_conversation_mode);

        let mut toolbar = Toolbar::new(&p).title(format!("𝕏 {}", route.default_title()));
        if let Some(tab) = tab_opt {
            if let Some(th) = tab.thread() {
                let total_posts =
                    th.ancestors.len() + usize::from(th.focal_post.is_some()) + th.replies.len();
                toolbar = toolbar.push_pill(format!("{total_posts} posts"));
            } else if let Some(tl) = tab.timeline() {
                if !tl.trends.is_empty() && tl.posts.is_empty() {
                    toolbar = toolbar.push_pill(format!("{} trends", tl.trends.len()));
                } else {
                    toolbar = toolbar.push_pill(format!("{} posts", tl.posts.len()));
                }
            }
            if let Some(refreshed_lbl) =
                format_x_last_refreshed_pill(tab.last_refreshed_unix, ctx.timestamp_display_mode)
            {
                toolbar = toolbar.push_pill(refreshed_lbl);
            }
        }
        match route {
            XRoute::ConversationThread { .. } => {
                let is_priv = snap.is_tab_private(tab_id);
                let is_pinned = tab_opt.is_some_and(|t| t.is_pinned);
                if !is_priv {
                    let pin_lbl = if is_pinned {
                        "💾 Archived"
                    } else {
                        "💾 Archive"
                    };
                    toolbar = toolbar.push_toggle_button(
                        pin_lbl,
                        is_pinned,
                        ViewEvent::Core(XMessage::TogglePinThread(tab_id)),
                    );
                }
                toolbar = toolbar
                    .push_toggle_button(
                        "🌳 Nested",
                        mode == ConversationDisplayMode::ThreadedTree,
                        ViewEvent::Core(XMessage::ToggleConversationMode(tab_id)),
                    )
                    .push_toggle_button(
                        "🕒 Flat",
                        mode == ConversationDisplayMode::FlatChronological,
                        ViewEvent::Core(XMessage::ToggleConversationMode(tab_id)),
                    )
                    .push_toggle_button(
                        "🚫 Pre-OP",
                        core.settings.hide_posts_before_op,
                        ViewEvent::Core(XMessage::ToggleHidePostsBeforeOp(
                            !core.settings.hide_posts_before_op,
                        )),
                    );
            }
            XRoute::HomeTimeline { mode: hmode } => {
                toolbar = toolbar
                    .push_toggle_button(
                        "Following",
                        *hmode == HomeTimelineMode::Following,
                        ViewEvent::Core(XMessage::SwitchHomeMode {
                            tab_id,
                            mode: HomeTimelineMode::Following,
                        }),
                    )
                    .push_toggle_button(
                        "For You",
                        *hmode == HomeTimelineMode::ForYou,
                        ViewEvent::Core(XMessage::SwitchHomeMode {
                            tab_id,
                            mode: HomeTimelineMode::ForYou,
                        }),
                    );
            }
            XRoute::UserProfile { tab: ptab, .. } => {
                for (t_val, lbl) in [
                    (UserProfileTab::Posts, "Posts"),
                    (UserProfileTab::Replies, "Replies"),
                    (UserProfileTab::Media, "Media"),
                ] {
                    toolbar = toolbar.push_toggle_button(
                        lbl,
                        *ptab == t_val,
                        ViewEvent::Core(XMessage::SwitchUserProfileTab {
                            tab_id,
                            tab: t_val,
                        }),
                    );
                }
            }
            XRoute::Search { tab: stab, .. } => {
                for (s_val, lbl) in [
                    (SearchTab::Top, "Top"),
                    (SearchTab::Latest, "Latest"),
                    (SearchTab::Media, "Media"),
                ] {
                    toolbar = toolbar.push_toggle_button(
                        lbl,
                        *stab == s_val,
                        ViewEvent::Core(XMessage::SwitchSearchTab {
                            tab_id,
                            tab: s_val,
                        }),
                    );
                }
            }
            XRoute::Trends { woeid, explore_tab } => {
                if explore_tab.is_none() {
                    let loc_name = tab_opt
                        .and_then(|t| {
                            t.timeline()
                                .and_then(|tl| tl.resolved_location_name.clone())
                                .or_else(|| {
                                    t.trend_locations
                                        .iter()
                                        .find(|l| l.woeid == *woeid)
                                        .map(|l| l.name.clone())
                                })
                        })
                        .unwrap_or_else(|| {
                            if *woeid == 1 {
                                "Worldwide".to_string()
                            } else {
                                format!("WOEID {woeid}")
                            }
                        });
                    toolbar = toolbar.push_toggle_button(
                        format!("🌐 Location: {loc_name}"),
                        tab_opt.is_some_and(|t| t.location_picker_open),
                        ViewEvent::Core(XMessage::ToggleTrendLocationPicker(tab_id)),
                    );
                }
                toolbar = toolbar.push_toggle_button(
                    "📍 Regional",
                    explore_tab.is_none(),
                    ViewEvent::Core(XMessage::SwitchExploreCategory {
                        tab_id,
                        category: None,
                    }),
                );
                for cat in ExploreCategory::ALL {
                    toolbar = toolbar.push_toggle_button(
                        cat.label(),
                        *explore_tab == Some(cat),
                        ViewEvent::Core(XMessage::SwitchExploreCategory {
                            tab_id,
                            category: Some(cat),
                        }),
                    );
                }
            }
            XRoute::Bookmarks | XRoute::List { .. } => {}
        }
        if !matches!(route, XRoute::Trends { explore_tab: None, .. }) {
            toolbar = toolbar
                .push_toggle_button(
                    "🔁 Hide Reposts",
                    tab_opt.is_some_and(XTabSession::hide_reposts),
                    ViewEvent::Core(XMessage::ToggleHideReposts(tab_id)),
                )
                .push_toggle_button(
                    "🖼 Media Only",
                    tab_opt.is_some_and(XTabSession::media_only),
                    ViewEvent::Core(XMessage::ToggleMediaOnly(tab_id)),
                );
        }
        if tab_opt.is_some_and(XTabSession::has_more_focal_posts) {
            let loading_more = tab_opt
                .is_some_and(|t| t.loading_more || !t.expanding_cursors.is_empty());
            toolbar = toolbar.push_toggle_button(
                if loading_more { "⏳ More…" } else { "⬇ More" },
                loading_more,
                ViewEvent::Core(XMessage::LoadMoreFocal(tab_id)),
            );
        }
        if let Some(tab) = tab_opt
            && (tab.stream.selected_count() > 0 || tab.stream.is_selected_only())
        {
            let sel_n = tab.stream.selected_count();
            toolbar = toolbar
                .push_toggle_button(
                    format!("☑ Selected ({sel_n})"),
                    tab.stream.is_selected_only(),
                    ViewEvent::Core(XMessage::ToggleSelectedOnly(tab_id)),
                )
                .push_button(
                    "✕ Clear",
                    ViewEvent::Core(XMessage::ClearPostSelection(tab_id)),
                );
        }
        toolbar = toolbar
            .push_toggle_button(
                "🔄 Auto",
                tab_opt.is_some_and(|t| t.auto_refresh),
                ViewEvent::Core(XMessage::ToggleAutoRefresh(tab_id)),
            )
            .push_toggle_button(
                "✍ Compose",
                snap.is_panel_open(X_COMPOSER_PANEL_KEY),
                ViewEvent::Core(XMessage::ToggleComposerPanel),
            )
            .refresh(
                tab_opt.is_some_and(|t| t.loading),
                ViewEvent::Core(XMessage::RefreshTab(tab_id)),
            );

        let mut outer_col: Vec<Element<'a, ViewEvent<XMessage, Self::ViewMessage>>> = Vec::new();

        if let Some(tab) = tab_opt
            && matches!(route, XRoute::UserProfile { .. })
            && let Some(ref prof) = tab.user_profile
        {
            outer_col.push(render_user_profile_header(
                tab_id,
                prof,
                tab,
                snap.media,
                scale,
                &p,
            ));
        }

        if let Some(tab) = tab_opt
            && let XRoute::Trends {
                woeid,
                explore_tab: None,
            } = route
            && tab.location_picker_open
        {
            outer_col.push(render_trend_location_picker(tab_id, *woeid, tab, scale, &p));
        }

        self.render_stream_surface(core, tab_id, tab_opt, snap, ctx, toolbar, outer_col)
    }

    fn supports_custom_container_view(&self, _core: &XCore) -> bool {
        true
    }

    fn view_container<'a>(
        &'a self,
        core: &'a XCore,
        container_id: TabId,
        descendants: &[(TabId, XRoute)],
        snap: PluginSnapshot<'a, XRoute, XTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, ViewEvent<XMessage, Self::ViewMessage>>> {
        let p = ctx.palette;
        let tab_opt = snap.tab(container_id);
        let mut toolbar = Toolbar::new(&p)
            .title(format!("𝕏 Merged Stream ({} tabs)", descendants.len()));
        if let Some(tab) = tab_opt
            && let Some(tl) = tab.timeline()
        {
            toolbar = toolbar.push_pill(format!("{} posts", tl.posts.len()));
        }
        if let Some(tab) = tab_opt
            && (tab.stream.selected_count() > 0 || tab.stream.is_selected_only())
        {
            let sel_n = tab.stream.selected_count();
            toolbar = toolbar
                .push_toggle_button(
                    format!("☑ Selected ({sel_n})"),
                    tab.stream.is_selected_only(),
                    ViewEvent::Core(XMessage::ToggleSelectedOnly(container_id)),
                )
                .push_button(
                    "✕ Clear",
                    ViewEvent::Core(XMessage::ClearPostSelection(container_id)),
                );
        }
        toolbar = toolbar
            .push_toggle_button(
                "🔁 Hide Reposts",
                tab_opt.is_some_and(XTabSession::hide_reposts),
                ViewEvent::Core(XMessage::ToggleHideReposts(container_id)),
            )
            .push_toggle_button(
                "🖼 Media Only",
                tab_opt.is_some_and(XTabSession::media_only),
                ViewEvent::Core(XMessage::ToggleMediaOnly(container_id)),
            )
            .push_toggle_button(
                "🔄 Auto",
                tab_opt.is_some_and(|t| t.auto_refresh),
                ViewEvent::Core(XMessage::ToggleAutoRefresh(container_id)),
            )
            .push_toggle_button(
                "✍ Compose",
                snap.is_panel_open(X_COMPOSER_PANEL_KEY),
                ViewEvent::Core(XMessage::ToggleComposerPanel),
            )
            .refresh(
                tab_opt.is_some_and(|t| t.loading),
                ViewEvent::Core(XMessage::RefreshTab(container_id)),
            );

        Some(self.render_stream_surface(
            core,
            container_id,
            tab_opt,
            snap,
            ctx,
            toolbar,
            Vec::new(),
        ))
    }

    fn view_panel<'a>(
        &'a self,
        core: &'a XCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'a, XRoute, XTabSession>,
        _window_size: iced::Size,
        _is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, ViewEvent<XMessage, Self::ViewMessage>>> {
        view_composer_panel(&self.composer_buffers, core, panel_key, target_tab, snap, palette)
    }

    fn resolve_input_widget_id(&self, role: &PluginInputRole) -> Option<Id> {
        match role {
            PluginInputRole::ComposerBody => Some(Id::new(X_COMPOSER_BODY_INPUT_ID)),
            _ => None,
        }
    }

    fn handle_view_message(
        &mut self,
        core: &mut XCore,
        _ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, XRoute, XTabSession>,
        msg: Self::ViewMessage,
    ) -> PluginViewUpdateResult<XCore, Self::ViewMessage> {
        match msg {
            XIcedViewMsg::ComposerEditorAction { is_private, action } => {
                if let Some(new_text) = self.composer_buffers.apply_action(is_private, action) {
                    let lane = core.composer_lane_mut(is_private);
                    lane.draft.text = new_text;
                    lane.status_error = None;
                    core.persist_normal_draft_if_allowed(is_private);
                }
                (None, Task::none())
            }
            XIcedViewMsg::Stream(tab_id, vs_msg) => {
                let post_font_size = self
                    .last_post_font_size
                    .get()
                    .unwrap_or(scry_core::DEFAULT_POST_FONT_SIZE_PT);
                let font_scale = scry_core::post_font_scale(post_font_size);
                let (items, by_id, backlinks, width_mode, max_card_width, state_hash) = {
                    let Some(tab) = state.tab(tab_id) else {
                        return (None, Task::none());
                    };
                    let XStreamProjection {
                        items,
                        by_id,
                        backlinks,
                        ..
                    } = Self::resolve_projection(core, tab);
                    if items.is_empty() {
                        return (None, Task::none());
                    }
                    (
                        items,
                        by_id,
                        backlinks,
                        core.settings.card_width_mode,
                        core.settings.max_card_width as f32,
                        Self::compute_state_hash_with_search(
                            core,
                            tab,
                            None,
                            TimestampDisplayMode::SystemTime,
                            post_font_size,
                        ),
                    )
                };
                let scroller_id = x_scroller_id(tab_id);
                let is_priv = state.is_tab_private(tab_id);
                let est_heights = {
                    let stashed = &mut self.stashed_controllers;
                    let ctrl = self.controllers.entry(tab_id).or_insert_with(|| {
                        stashed.remove(&tab_id).map(|(c, _)| c).unwrap_or_default()
                    });
                    let Some(tab) = state.tab(tab_id) else {
                        return (None, Task::none());
                    };
                    let mut cfg = VirtualStreamConfig::new(scroller_id.clone());
                    cfg.width_mode = width_mode;
                    cfg.max_card_width = max_card_width;
                    cfg.font_scale = font_scale;
                    cfg.state_hash = state_hash;
                    let own_cell: std::cell::OnceCell<HashSet<String>> = std::cell::OnceCell::new();
                    ctrl.estimate_card_heights_with_keys(
                        items.len(),
                        &cfg,
                        |idx| items[idx].stream_key(),
                        |idx| {
                            let own_ids = own_cell.get_or_init(|| {
                                let mut s = HashSet::new();
                                if let Some(twid) = core.cookie_store.logged_in_twid(is_priv) {
                                    s.insert(twid);
                                }
                                s
                            });
                            build_stream_item_card_spec_with_index(
                                &items[idx],
                                tab,
                                &core.settings,
                                font_scale,
                                false,
                                TimestampDisplayMode::SystemTime,
                                &by_id,
                                &backlinks,
                                own_ids,
                                is_priv,
                                &|mid| {
                                    tab.media_origs
                                        .get(mid)
                                        .is_some_and(|fk| state.media.is_media_available(fk.clone()))
                                },
                            )
                        },
                    )
                };
                let ctrl = self.ensure_controller_mut(tab_id);
                let resolve_card = |idx: usize, sub: Option<&XSubKey>| {
                    if let Some(XSubKey::NestedPost { path, .. }) = sub
                        && path.len >= 2
                    {
                        return x_nested_card_id(tab_id, path.as_slice());
                    }
                    let k = items.get(idx).map_or(0, XStreamItem::stream_key);
                    x_card_id(tab_id, k)
                };
                let resolve_body = |idx: usize, sub: Option<&XSubKey>| {
                    if let Some(XSubKey::NestedPost { path, .. }) = sub
                        && path.len >= 2
                    {
                        return x_nested_body_id(tab_id, path.as_slice());
                    }
                    let k = items.get(idx).map_or(0, XStreamItem::stream_key);
                    x_card_body_id(tab_id, k)
                };
                let resolve_media = |_idx: usize, item_key: u64, sub: Option<&XSubKey>| match sub {
                    Some(XSubKey::NestedPost { path, media_tile }) if path.len >= 2 => {
                        x_nested_media_tile_id(
                            tab_id,
                            path.as_slice(),
                            usize::from(media_tile.unwrap_or(0)),
                        )
                    }
                    Some(XSubKey::MediaTile(i)) => stream_media_tile_id(item_key, usize::from(*i)),
                    _ => stream_media_tile_id(item_key, 0),
                };
                let params = VirtualStreamUpdateParams::new(
                    scroller_id,
                    &est_heights,
                    &resolve_card,
                )
                .with_body_id(&resolve_body)
                .with_media_id(&resolve_media);

                let (outcome, task) = ctrl.update(vs_msg, params, move |m| {
                    ViewEvent::View(XIcedViewMsg::Stream(tab_id, m))
                });

                if let Some(tstate) = state.tab_mut(tab_id) {
                    tstate.stream.focused_idx = ctrl.stream.focused_idx;
                    tstate.stream.sub_focus = ctrl.stream.sub_focus;
                    tstate.stream.scroll_y = ctrl.stream.scroll_y;
                    tstate.stream.viewport_width = ctrl.stream.viewport_width;
                    tstate.stream.viewport_height = ctrl.stream.viewport_height;
                    tstate.stream.content_height = ctrl.stream.content_height;
                }

                let core_outcome = match outcome {
                    VirtualStreamOutcome::LinkClicked(url) => Some(
                        scry_runtime::PluginOutcome::none().with_cross_url(
                            Some(tab_id),
                            url,
                            scry_runtime::CrossUrlMode::OpenChild,
                        ),
                    ),
                    _ => None,
                };
                (core_outcome, task)
            }
        }
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.smooth_wheel_scrolling = settings.smooth_wheel_scrolling;
        self.smooth_keyboard_scrolling = settings.smooth_keyboard_scrolling;
    }

    fn on_core_outcome(
        &mut self,
        core: &XCore,
        _ctx: PluginUpdateContext,
        state: PluginStateRef<'_, XRoute, XTabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<XMessage, Self::ViewMessage>> {
        if scroll_intents.is_empty() {
            return Task::none();
        }
        let mut tasks = Vec::new();
        let mut fallback_intents = Vec::new();
        let smooth_w = self.smooth_wheel_scrolling;
        let smooth_k = self.smooth_keyboard_scrolling;

        for intent in scroll_intents {
            let tid = intent.tab_id;
            let Some(tab) = state.tab(tid) else {
                fallback_intents.push(intent.clone());
                continue;
            };
            let items = core.projected_items_for_tab(tab);
            let item_keys: Vec<u64> = items.iter().map(XStreamItem::stream_key).collect();
            let ctrl = self.ensure_controller_mut(tid);
            let is_scroll_by = matches!(intent.op, scry_runtime::ScrollOp::ScrollBy(_));
            ctrl.set_smooth_scrolling(smooth_w, smooth_k);
            ctrl.stream.focused_idx = tab.stream.focused_idx;
            ctrl.stream.sub_focus = tab.stream.sub_focus;
            ctrl.stream.expanded_media = tab.stream.expanded_media.clone();
            ctrl.stream.zoomed_media = tab.stream.zoomed_media.clone();
            ctrl.stream.revealed_sensitive_media = tab.stream.revealed_sensitive_media.clone();
            ctrl.stream.reply_tree = tab.stream.reply_tree.clone();
            ctrl.stream.active_attachments = tab.stream.active_attachments.clone();
            ctrl.stream.selection = tab.stream.selection.clone();
            ctrl.stream.suppress_next_scroll_focus_clamp = !is_scroll_by;

            let target_opt: Option<scry_core::StreamScrollTarget<XSubKey>> = match &intent.op {
                scry_runtime::ScrollOp::SnapTop => Some(scry_core::StreamScrollTarget::SnapStart),
                scry_runtime::ScrollOp::SnapBottom => {
                    Some(scry_core::StreamScrollTarget::SnapEnd)
                }
                scry_runtime::ScrollOp::ScrollBy(_) => {
                    ctrl.stream.pending_scroll_realign = None;
                    None
                }
                scry_runtime::ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: slot @ (scry_runtime::ScrollSlot::Card | scry_runtime::ScrollSlot::Body),
                    mode,
                } => {
                    let index = item_keys
                        .iter()
                        .position(|&k| k == *item_key)
                        .unwrap_or_else(|| tab.stream.focused_idx.min(items.len().saturating_sub(1)));
                    let sub_key = sub_path
                        .as_deref()
                        .filter(|p| p.len() >= 2)
                        .and_then(XNestedPath::from_slice)
                        .map(|path| XSubKey::NestedPost {
                            path,
                            media_tile: None,
                        });
                    let is_body = matches!(slot, scry_runtime::ScrollSlot::Body);
                    match mode {
                        scry_runtime::ScrollAlignMode::FocusStep { is_down } => {
                            if is_body {
                                Some(scry_core::StreamScrollTarget::FocusBody {
                                    index,
                                    sub_key,
                                    is_down: *is_down,
                                })
                            } else {
                                Some(scry_core::StreamScrollTarget::FocusStep {
                                    index,
                                    sub_key,
                                    is_down: *is_down,
                                })
                            }
                        }
                        scry_runtime::ScrollAlignMode::AlignEdge { align_top } => {
                            if is_body {
                                Some(scry_core::StreamScrollTarget::AlignBody {
                                    index,
                                    sub_key,
                                    align_top: *align_top,
                                })
                            } else {
                                Some(scry_core::StreamScrollTarget::AlignEdge {
                                    index,
                                    sub_key,
                                    align_top: *align_top,
                                })
                            }
                        }
                        _ => None,
                    }
                }
                scry_runtime::ScrollOp::ScrollToY(y) => {
                    ctrl.stream.scroll_y = y.max(0.0);
                    ctrl.stream.pending_scroll_realign = None;
                    None
                }
                _ => None,
            };

            if let Some(target) = target_opt
                && !items.is_empty()
            {
                let resolve_card = |idx: usize, sub: Option<&XSubKey>| {
                    if let Some(XSubKey::NestedPost { path, .. }) = sub
                        && path.len >= 2
                    {
                        return x_nested_card_id(tid, path.as_slice());
                    }
                    let k = item_keys.get(idx).copied().unwrap_or(0);
                    x_card_id(tid, k)
                };
                let resolve_body = |idx: usize, sub: Option<&XSubKey>| {
                    if let Some(XSubKey::NestedPost { path, .. }) = sub
                        && path.len >= 2
                    {
                        return x_nested_body_id(tid, path.as_slice());
                    }
                    let k = item_keys.get(idx).copied().unwrap_or(0);
                    x_card_body_id(tid, k)
                };
                tasks.push(ctrl.scroll_to_target_with_body_id(
                    target,
                    x_scroller_id(tid),
                    resolve_card,
                    resolve_body,
                    move |m| ViewEvent::View(XIcedViewMsg::Stream(tid, m)),
                ));
            } else {
                fallback_intents.push(intent.clone());
            }
        }

        if !fallback_intents.is_empty() {
            tasks.push(execute_scroll_intents_with_animation(
                &fallback_intents,
                self.smooth_keyboard_scrolling,
                |tid, _| x_scroller_id(tid),
                |tid, item_key, sub_path, slot| match slot {
                    slot @ (scry_runtime::ScrollSlot::Media
                    | scry_runtime::ScrollSlot::MediaAttachment(_)) => {
                        let slot_idx = slot.media_attachment_index();
                        let tile = if slot_idx > 0 {
                            slot_idx
                        } else {
                            sub_path
                                .filter(|p| p.len() == 1)
                                .and_then(|p| p.first().copied())
                                .unwrap_or(0) as usize
                        };
                        if let Some(p) = sub_path.filter(|s| s.len() >= 2) {
                            x_nested_media_tile_id(tid, p, tile)
                        } else {
                            stream_media_tile_id(item_key, tile)
                        }
                    }
                    scry_runtime::ScrollSlot::Body => {
                        if let Some(p) = sub_path.filter(|s| s.len() >= 2) {
                            x_nested_body_id(tid, p)
                        } else {
                            x_card_body_id(tid, item_key)
                        }
                    }
                    scry_runtime::ScrollSlot::Card => {
                        if let Some(p) = sub_path.filter(|s| s.len() >= 2) {
                            x_nested_card_id(tid, p)
                        } else {
                            x_card_id(tid, item_key)
                        }
                    }
                },
            ));
        }

        Task::batch(tasks)
    }

    fn on_core_event(
        &mut self,
        core: &XCore,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, XRoute, XTabSession>,
        event: &scry_iced::PluginEvent<XRoute>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<XMessage, Self::ViewMessage>> {
        if let scry_iced::PluginEvent::TabRestored { tab_id, .. }
        | scry_iced::PluginEvent::TabActivated { tab_id, .. } = event
        {
            let ctrl = self.ensure_controller_mut(*tab_id);
            if let Some(tab) = state.tab(*tab_id) {
                ctrl.stream.focused_idx = tab.stream.focused_idx;
                ctrl.stream.sub_focus = tab.stream.sub_focus;
                ctrl.stream.expanded_media = tab.stream.expanded_media.clone();
                ctrl.stream.zoomed_media = tab.stream.zoomed_media.clone();
                ctrl.stream.revealed_sensitive_media =
                    tab.stream.revealed_sensitive_media.clone();
                ctrl.stream.reply_tree = tab.stream.reply_tree.clone();
                ctrl.stream.active_attachments = tab.stream.active_attachments.clone();
                ctrl.stream.selection = tab.stream.selection.clone();
            }
        }
        self.on_core_outcome(core, ctx, state, scroll_intents)
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(std::sync::Arc::new(
            |payload, private_bytes, _fallback_palette| {
                let job = payload
                    .downcast_ref::<XScreenshotJob>()
                    .ok_or_else(|| "Invalid XScreenshotJob payload".to_string())?;
                render_x_screenshot_job(job, private_bytes)
            },
        ))
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        if let Some(ctrl) = self.controllers.remove(&tab_id) {
            self.stashed_controllers.insert(tab_id, (ctrl, is_private));
        } else if let Some(entry) = self.stashed_controllers.get_mut(&tab_id) {
            entry.1 |= is_private;
        }
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.controllers.remove(&tab_id);
        self.stashed_controllers.remove(&tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.controllers.remove(&tab_id);
    }

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.stashed_controllers
            .retain(|tid, _| retained_ids.contains(tid));
    }

    fn on_all_private_closed(&mut self) {
        self.stashed_controllers.retain(|_, (_, is_priv)| !*is_priv);
        self.composer_buffers.private_content = text_editor::Content::new();
        self.composer_buffers.private_synced.clear();
    }
}

#[allow(clippy::too_many_arguments)]
fn render_iced_nested_nodes_for_screenshot<'a>(
    tab_id: TabId,
    nodes: &[ProjectedXNestedNode],
    job: &'a XScreenshotJob,
    ctx: &PluginViewContext<'a>,
    media_cache: &'a MediaCache,
    avail_inner_w: f32,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let tab = &job.tab_state;
    let width_mode = job.settings.card_width_mode;
    let mut cards: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> =
        Vec::with_capacity(nodes.len());

    for node in nodes {
        let depth = node.path.depth();
        let (card_w_len, rail_w_len, child_inner_w) = resolve_iced_nested_node_widths(
            node,
            tab,
            &job.settings,
            media_cache,
            avail_inner_w,
            scale,
            ctx.timestamp_display_mode,
        );
        let bg_color = if depth.is_multiple_of(2) {
            p.bg_input_alt
        } else {
            p.bg_input
        };
        let Some(ref post) = node.post else {
            let lbl = format!("Post #{} unavailable", node.status_id);
            cards.push(universal_card_nested_rail(
                UniversalCard::new(depth, p)
                    .width(card_w_len)
                    .background_override(Some(bg_color))
                    .padding(Padding::from([8.0, 12.0]))
                    .compact(true)
                    .font_scale(scale)
                    .for_screenshot(true)
                    .push_header_item(
                        text(lbl)
                            .size((12.0 * scale).round())
                            .color(p.text_muted)
                            .boxed(),
                    )
                    .into_element(),
                rail_w_len,
                false,
                true,
                p,
            ));
            continue;
        };

        let author_lbl = if post.author.verified {
            format!("{} ✓", post.author.name)
        } else if post.author.protected {
            format!("{} 🔒", post.author.name)
        } else {
            post.author.name.clone()
        };

        let mut card = UniversalCard::new(depth, p)
            .width(card_w_len)
            .background_override(Some(bg_color))
            .padding(Padding::from([8.0, 12.0]))
            .font_scale(scale)
            .for_screenshot(true)
            .push_header_item(
                text(author_lbl)
                    .size((13.0 * scale).round())
                    .color(p.text_primary)
                    .boxed(),
            )
            .push_header_item(
                text(format!("@{}", post.author.handle))
                    .size((12.0 * scale).round())
                    .color(p.text_secondary)
                    .boxed(),
            );

        let ts_display = format_x_post_timestamp(post, ctx.timestamp_display_mode);
        if !ts_display.is_empty() {
            card = card.push_header_item(
                text(ts_display)
                    .size((11.0 * scale).round())
                    .color(p.text_muted)
                    .boxed(),
            );
        }
        if post.deleted {
            card = card.push_header_item(universal_card_pill("👻 Deleted", p));
        }

        if let Some(ref r_handle) = post.in_reply_to_handle {
            card = card.push_sub_header(render_iced_static_reply_to(
                r_handle,
                (11.0 * scale).round(),
                p,
            ));
        }

        if !post.text.is_empty() {
            card = card.body(render_clickable_body(
                tab_id,
                &post.text,
                None,
                scale,
                p,
                true,
            ));
        }

        if !post.media.is_empty() {
            let root_id = node.path.root_id();
            let mut grid = CardMediaGrid::for_item(post.status_id)
                .layout_bounds(child_inner_w.max(140.0), 480.0)
                .after_body(true)
                .view_context(ctx);
            for (t_idx, att) in post.media.iter().take(4).enumerate() {
                let tile_u8 = t_idx as u8;
                let sub = XSubKey::NestedPost {
                    path: node.path,
                    media_tile: Some(tile_u8),
                };
                let exp = tab.stream.media_expansion_mode(root_id, Some(&sub));
                let blurred = post.possibly_sensitive
                    && job.settings.blur_sensitive_media
                    && !tab.stream.is_sensitive_revealed(root_id, Some(&sub));
                let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                let tk = tab.media_thumbs.get(&att.media_id).cloned();
                let fk = tab.media_origs.get(&att.media_id).cloned();

                grid = grid.push_tile(
                    CardMediaGridTile::for_item_tile(post.status_id, t_idx)
                        .thumbnail_maybe(tk)
                        .full_media_maybe(fk)
                        .thumbnail_dims(dims)
                        .natural_dims(dims)
                        .kind(to_core_tile_kind(att.kind))
                        .expansion_mode(exp)
                        .sensitive_blurred(blurred),
                );
            }
            card = card.card_media_grid(grid.build(media_cache, p));
        }

        if let Some(ref poll) = post.poll {
            card = card.push_extra_child(render_poll_element(poll, scale, p));
        }
        if let Some(ref qp) = post.quoted_post {
            card = card.push_extra_child(render_quoted_post_element(
                tab_id,
                post.status_id,
                qp,
                None,
                scale,
                ctx.timestamp_display_mode,
                (width_mode == CardWidthMode::Tight).then_some(child_inner_w),
                p,
                true,
            ));
        }

        let is_own = !post.author.rest_id.is_empty()
            && job.own_author_ids.contains(post.author.rest_id.trim());
        let is_pinned = tab.is_pinned || tab.pinned_post_ids.contains(&post.status_id);
        card = card.footer(render_iced_post_footer(
            tab_id,
            post,
            is_own,
            job.is_private,
            is_pinned,
            false,
            scale,
            p,
        ));

        if !node.children.is_empty() {
            card = card.push_extra_child(render_iced_nested_nodes_for_screenshot(
                tab_id,
                &node.children,
                job,
                ctx,
                media_cache,
                (child_inner_w - scry_core::NESTED_CARD_RAIL_INDENT).max(140.0),
                scale,
                p,
            ));
        }

        cards.push(universal_card_nested_rail(
            card.into_element(),
            rail_w_len,
            false,
            true,
            p,
        ));
    }

    let container_w = if width_mode == CardWidthMode::Tight {
        Length::Shrink
    } else {
        Length::Fill
    };
    container(column(cards).spacing(6).width(container_w))
        .padding(Padding {
            top: 4.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .width(container_w)
        .boxed()
}

/// Renders a toolkit-free [`XScreenshotJob`] to a chrome-free PNG offscreen via `tiny-skia`.
pub fn render_x_screenshot_job(
    job: &XScreenshotJob,
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    if job.captured_items.is_empty() {
        return Err("No X stream cards to capture".to_string());
    }
    let palette = job.effective_theme.to_palette();
    let media_cache =
        MediaCache::with_shared_private_bytes(private_bytes.clone()).without_progressive_async();
    let tab = &job.tab_state;
    let tab_id = job.tab_id;
    let scale = job.font_scale.clamp(0.5, 3.0);
    let width_mode = job.settings.card_width_mode;
    let max_card_w = job.settings.max_card_width as f32;
    let vp_w = job.render_width.max(240.0);
    let vp_h = job.render_height.max(240.0);

    let (by_id, backlinks_map) =
        build_tab_reply_index_filtered(tab, job.settings.hide_posts_before_op);

    let ctx = PluginViewContext {
        is_private: job.is_private,
        search: None,
        palette,
        window_size: iced::Size::new(vp_w, vp_h),
        sidebar_width: 0.0,
        scale_factor: 1.0,
        post_font_size: scry_core::normalize_post_font_size(
            (f32::from(scry_core::DEFAULT_POST_FONT_SIZE_PT) * scale).round() as u16,
        ),
        image_scaling_mode: scry_core::ImageScalingMode::default(),
        timestamp_display_mode: TimestampDisplayMode::SystemTime,
        scroll: scry_core::ScrollPrefs::default(),
        smooth_wheel_scrolling: false,
        smooth_keyboard_scrolling: false,
        modifiers: iced::keyboard::Modifiers::empty(),
    };

    let mut cards: Vec<Element<'_, ViewEvent<XMessage, XIcedViewMsg>>> =
        Vec::with_capacity(job.captured_items.len());
    let mut max_outer_w = 0.0_f32;

    for (idx, item) in job.captured_items.iter().enumerate() {
        let mut spec = build_stream_item_card_spec_with_index(
            item,
            tab,
            &job.settings,
            scale,
            false,
            ctx.timestamp_display_mode,
            &by_id,
            &backlinks_map,
            &job.own_author_ids,
            job.is_private,
            &|mid| {
                tab.media_origs
                    .get(mid)
                    .is_some_and(|fk| media_cache.store().is_media_available(fk.clone()))
            },
        );
        if matches!(item, XStreamItem::Post { .. }) && !spec.header_items.is_empty() {
            spec.header_items.remove(0);
        }
        let (width_len, outer_w, _) = compute_universal_card_geometry(
            &spec,
            width_mode,
            max_card_w,
            vp_w,
            vp_h,
            24.0,
            true,
        );
        max_outer_w = max_outer_w.max(outer_w);

        match item {
            XStreamItem::Trend { trend } => {
                let pad = card_padding_for_depth(0);
                let mut card = UniversalCard::new(idx, &palette)
                    .width(width_len)
                    .padding(Padding {
                        top: pad.top,
                        right: pad.right,
                        bottom: pad.bottom,
                        left: pad.left,
                    })
                    .font_scale(scale)
                    .for_screenshot(true)
                    .push_header_item(
                        text(format!("#{}", trend.rank))
                            .size((12.5 * scale).round())
                            .color(palette.text_muted)
                            .boxed(),
                    )
                    .push_header_item(
                        text(trend.name.clone())
                            .size((14.0 * scale).round())
                            .color(palette.accent)
                            .boxed(),
                    );
                if let Some(vol) = trend.tweet_volume {
                    card = card.push_header_item(universal_card_pill(
                        format!("{} posts", format_compact_count(vol)),
                        &palette,
                    ));
                }
                if let Some(ref ctx_str) = trend.domain_context {
                    card = card.push_sub_header(
                        text(ctx_str.clone())
                            .size((11.5 * scale).round())
                            .color(palette.text_secondary)
                            .boxed(),
                    );
                }
                cards.push(card.into_element());
            }
            XStreamItem::Post {
                post,
                depth,
                is_focal,
                is_ancestor,
            } => {
                let pad = card_padding_for_depth(*depth);
                let inner_w = (outer_w - pad.left - pad.right - 4.0).max(160.0);
                let mut card = UniversalCard::new(idx, &palette)
                    .width(width_len)
                    .padding(Padding {
                        top: pad.top,
                        right: pad.right,
                        bottom: pad.bottom,
                        left: pad.left,
                    })
                    .font_scale(scale)
                    .for_screenshot(true);

                if *is_focal {
                    card = card.semantic_border(Some((palette.accent_green, 1.5)));
                }

                let author_lbl = if post.author.verified {
                    format!("{} ✓", post.author.name)
                } else if post.author.protected {
                    format!("{} 🔒", post.author.name)
                } else {
                    post.author.name.clone()
                };
                card = card
                    .push_header_item(
                        text(author_lbl)
                            .size((13.5 * scale).round())
                            .color(palette.text_primary)
                            .boxed(),
                    )
                    .push_header_item(
                        text(format!("@{}", post.author.handle))
                            .size((12.5 * scale).round())
                            .color(palette.text_secondary)
                            .boxed(),
                    );
                let ts_display = format_x_post_timestamp(post, ctx.timestamp_display_mode);
                if !ts_display.is_empty() {
                    card = card.push_header_item(
                        text(ts_display)
                            .size((11.5 * scale).round())
                            .color(palette.text_muted)
                            .boxed(),
                    );
                }
                if *is_focal {
                    card = card.push_header_item(universal_card_pill("Focal Post", &palette));
                } else if *is_ancestor {
                    card = card.push_header_item(universal_card_pill("Ancestor", &palette));
                }
                if post.is_note_tweet {
                    card = card.push_header_item(universal_card_pill("Long-Form", &palette));
                }
                if post.deleted {
                    card = card.push_header_item(universal_card_pill("👻 Deleted", &palette));
                }

                if let Some(ref reposter) = post.reposted_by {
                    card = card.push_sub_header(
                        text(format!(
                            "🔁 Reposted by {} (@{})",
                            reposter.name, reposter.handle
                        ))
                        .size((11.5 * scale).round())
                        .color(palette.text_secondary)
                        .boxed(),
                    );
                }
                if let Some(ref r_handle) = post.in_reply_to_handle {
                    card = card.push_sub_header(render_iced_static_reply_to(
                        r_handle,
                        (11.5 * scale).round(),
                        &palette,
                    ));
                }

                let root_path = XNestedPath::root(post.status_id);
                let backlinks = backlinks_map
                    .get(&post.status_id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let (unloaded_replies, _) = unloaded_reply_count_for_post(post, backlinks, tab);
                if let Some(pills_el) = render_iced_reply_pills_row(
                    tab_id,
                    root_path,
                    backlinks,
                    unloaded_replies,
                    tab,
                    scale,
                    &palette,
                ) {
                    card = card.pills_row(pills_el);
                }

                if !post.text.is_empty() {
                    card = card.body(render_clickable_body(
                        tab_id,
                        &post.text,
                        None,
                        scale,
                        &palette,
                        true,
                    ));
                }

                if !post.media.is_empty() {
                    let mut grid = CardMediaGrid::for_item(post.status_id)
                        .layout_bounds(inner_w, 560.0)
                        .after_body(true)
                        .view_context(&ctx);
                    for (t_idx, att) in post.media.iter().take(4).enumerate() {
                        let tile_u8 = t_idx as u8;
                        let sub = XSubKey::MediaTile(tile_u8);
                        let exp = tab.stream.media_expansion_mode(post.status_id, Some(&sub));
                        let blurred = post.possibly_sensitive
                            && job.settings.blur_sensitive_media
                            && !tab.stream.is_sensitive_revealed(post.status_id, Some(&sub));
                        let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                        let tk = tab.media_thumbs.get(&att.media_id).cloned();
                        let fk = tab.media_origs.get(&att.media_id).cloned();

                        grid = grid.push_tile(
                            CardMediaGridTile::for_item_tile(post.status_id, t_idx)
                                .thumbnail_maybe(tk)
                                .full_media_maybe(fk)
                                .thumbnail_dims(dims)
                                .natural_dims(dims)
                                .kind(to_core_tile_kind(att.kind))
                                .expansion_mode(exp)
                                .sensitive_blurred(blurred),
                        );
                    }
                    card = card.card_media_grid(grid.build(&media_cache, &palette));
                }

                if let Some(ref poll) = post.poll {
                    card = card.push_extra_child(render_poll_element(poll, scale, &palette));
                }
                if let Some(ref qp) = post.quoted_post {
                    card = card.push_extra_child(render_quoted_post_element(
                        tab_id,
                        post.status_id,
                        qp,
                        None,
                        scale,
                        ctx.timestamp_display_mode,
                        (width_mode == CardWidthMode::Tight).then_some(inner_w),
                        &palette,
                        true,
                    ));
                }

                let is_own = !post.author.rest_id.is_empty()
                    && job.own_author_ids.contains(post.author.rest_id.trim());
                let is_post_pinned =
                    tab.is_pinned || tab.pinned_post_ids.contains(&post.status_id);
                card = card.footer(render_iced_post_footer(
                    tab_id,
                    post,
                    is_own,
                    job.is_private,
                    is_post_pinned,
                    false,
                    scale,
                    &palette,
                ));

                let nested_nodes =
                    project_x_nested_replies(tab, post.status_id, &by_id, &backlinks_map);
                if !nested_nodes.is_empty() {
                    card = card.push_extra_child(render_iced_nested_nodes_for_screenshot(
                        tab_id,
                        &nested_nodes,
                        job,
                        &ctx,
                        &media_cache,
                        (inner_w - scry_core::NESTED_CARD_RAIL_INDENT).max(140.0),
                        scale,
                        &palette,
                    ));
                }

                cards.push(card.into_element());
            }
            _ => {}
        }
    }

    let root = wrap_screenshot_card_column(cards, width_mode, max_outer_w, vp_w, &palette);
    render_element_to_rendered_screenshot(root, vp_w, job.crop_to_content_width, &palette)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::post::XAuthor;
    use crate::model::settings::XSettings;

    fn make_short_nested_node() -> ProjectedXNestedNode {
        let root_path = XNestedPath::root(100);
        let child_path = root_path.push(200).expect("child nested path");
        ProjectedXNestedNode {
            path: child_path,
            parent_path: root_path,
            status_id: 200,
            post: Some(XPost {
                status_id: 200,
                author: XAuthor {
                    rest_id: "u_200".to_string(),
                    handle: "alice".to_string(),
                    name: "Alice".to_string(),
                    ..Default::default()
                },
                text: "Short nested reply.".to_string(),
                created_at_display: "2026-01-01".to_string(),
                created_at_unix: 1_767_225_600,
                in_reply_to_status_id: Some(100),
                in_reply_to_handle: Some("bob".to_string()),
                like_count: 1,
                ..Default::default()
            }),
            is_loading: false,
            backlinks: Vec::new(),
            children: Vec::new(),
        }
    }

    #[test]
    fn post_font_size_changes_iced_state_hash() {
        let core = XCore::new();
        let tab = XTabSession::default();
        let h_13 = XIcedView::compute_state_hash_with_search(
            &core,
            &tab,
            None,
            TimestampDisplayMode::SystemTime,
            13,
        );
        let h_20 = XIcedView::compute_state_hash_with_search(
            &core,
            &tab,
            None,
            TimestampDisplayMode::SystemTime,
            20,
        );
        assert_ne!(
            h_13, h_20,
            "Changing post_font_size from 13 to 20 must invalidate iced state_hash"
        );
    }

    #[test]
    fn iced_nested_node_widths_snug_in_tight_and_fill_in_fixed() {
        let tab = XTabSession::default();
        let node = make_short_nested_node();
        let media_cache = MediaCache::new();

        let tight_settings = XSettings {
            card_width_mode: CardWidthMode::Tight,
            max_card_width: 960,
            ..Default::default()
        };

        let (card_len, rail_len, _) = resolve_iced_nested_node_widths(
            &node,
            &tab,
            &tight_settings,
            &media_cache,
            940.0,
            1.0,
            TimestampDisplayMode::SystemTime,
        );
        match (card_len, rail_len) {
            (Length::Fixed(card_w), Length::Fixed(rail_w)) => {
                assert!(
                    card_w < 620.0,
                    "Tight nested card width should be snug (< 620px), got {card_w}px"
                );
                assert!(
                    (rail_w - (card_w + scry_core::NESTED_CARD_RAIL_INDENT)).abs() < 0.01,
                    "Rail width should equal card_w + NESTED_CARD_RAIL_INDENT"
                );
            }
            other => panic!("Expected Fixed widths in Tight mode, got {other:?}"),
        }

        let mut fixed_settings = tight_settings;
        fixed_settings.card_width_mode = CardWidthMode::Fixed;
        let (card_len, rail_len, _) = resolve_iced_nested_node_widths(
            &node,
            &tab,
            &fixed_settings,
            &media_cache,
            940.0,
            1.0,
            TimestampDisplayMode::SystemTime,
        );
        assert_eq!(card_len, Length::Fill);
        assert_eq!(rail_len, Length::Fill);
    }
}
