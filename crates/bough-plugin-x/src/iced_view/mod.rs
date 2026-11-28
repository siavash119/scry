pub mod composer;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use bough_core::{PluginTabStore, TabId, clamp_stream_item_key};
use bough_iced::{
    AppPalette, AuthRecoveryBanner, CardMediaGrid, CardMediaGridTile, DockablePanelContent,
    IntoRegisteredPlugin, MediaCache, PageLayout, PluginInputRole, PluginSnapshot, PluginStateRef,
    PluginView, PluginViewContext, PluginViewUpdateResult, RegisteredPluginBundle, Toolbar,
    UniversalCard, ViewEvent, VirtualStreamConfig, VirtualStreamController, VirtualStreamMessage,
    VirtualStreamOutcome, VirtualStreamUpdateParams, execute_scroll_intents_with_animation,
    scan_url_spans, stream_media_tile_id, text_input_style, toolbar_toggle_button_style,
    universal_card_pill,
};
use bough_runtime::{PluginUpdateContext, ScrollIntent};
use iced::widget::{Id, Space, button, column, container, image, row, text, text_editor, text_input};
use iced::{Alignment, Element, Length, Padding, Task, Widget};

use crate::core::card_spec::{
    build_stream_item_card_spec, card_padding_for_depth, format_compact_count,
    format_poll_option_line, to_core_tile_kind,
};
use crate::core::{X_COMPOSER_PANEL_KEY, XCore, XMessage, XTabState};
use crate::model::post::{ConversationDisplayMode, XPoll, XPost, XStreamItem, XSubKey};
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

fn x_card_id(tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!(
        "x_card_{}_{}",
        tab_id,
        clamp_stream_item_key(item_key)
    ))
}

#[derive(Debug, Default)]
pub struct XIcedView {
    controllers: HashMap<TabId, VirtualStreamController<XSubKey>>,
    stashed_controllers: HashMap<TabId, (VirtualStreamController<XSubKey>, bool)>,
    composer_buffers: XIcedComposerBuffers,
    smooth_wheel_scrolling: bool,
    smooth_keyboard_scrolling: bool,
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

    fn ensure_controller_mut(&mut self, tab_id: TabId) -> &mut VirtualStreamController<XSubKey> {
        let stashed = &mut self.stashed_controllers;
        self.controllers
            .entry(tab_id)
            .or_insert_with(|| stashed.remove(&tab_id).map(|(c, _)| c).unwrap_or_default())
    }

    #[allow(clippy::too_many_arguments)]
    fn render_stream_surface<'a>(
        &'a self,
        core: &'a XCore,
        tab_id: TabId,
        tab_opt: Option<&'a XTabState>,
        snap: PluginSnapshot<'a, XRoute, XTabState>,
        ctx: PluginViewContext<'a>,
        toolbar: Toolbar<'a, ViewEvent<XMessage, XIcedViewMsg>>,
        mut outer_col: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>>,
    ) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
        let p = ctx.palette;
        let scale: f32 = 1.0;

        if let Some(tab) = tab_opt
            && let Some(ref recovery) = tab.auth_recovery
        {
            let banner = AuthRecoveryBanner::new(recovery, &p)
                .scope(format!("x_tab_{tab_id}"))
                .font_scale(scale)
                .on_open_browser(ViewEvent::Core(XMessage::OpenAuthRecoveryBrowser(tab_id)))
                .on_import_cookies(ViewEvent::Core(XMessage::ImportCookiesFromBrowser(tab_id)))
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

        let items = core.projected_items_for_tab(tab);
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

        let query = ctx.search.map(|s| s.query.as_str()).unwrap_or("");
        let highlight_on = ctx.search.map(|s| s.highlight_enabled).unwrap_or(true);
        let match_indices = core.matching_indices_for_tab(tab, query);

        let fallback_ctrl = VirtualStreamController::<XSubKey>::new();
        let ctrl = self.controllers.get(&tab_id).unwrap_or(&fallback_ctrl);
        let focused_idx = tab.stream.focused_idx.min(items.len() - 1);

        let mut config = VirtualStreamConfig::new(x_scroller_id(tab_id)).focused(Some(focused_idx));
        config.width_mode = core.settings.card_width_mode;
        config.max_card_width = core.settings.max_card_width as f32;
        config.font_scale = scale;
        config.state_hash = Self::compute_state_hash(core, tab);

        let items_for_keys = items.clone();
        let items_for_specs = items.clone();
        let match_for_specs = match_indices.clone();
        let media_cache = snap.media;

        let stream_el = ctrl.view_cards_with_keys(
            items.len(),
            config,
            move |idx| items_for_keys[idx].stream_key(),
            move |idx| {
                let is_hit = highlight_on && match_for_specs.contains(&idx);
                build_stream_item_card_spec(
                    &items_for_specs[idx],
                    tab,
                    &core.settings,
                    scale,
                    is_hit,
                    |mid| {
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
                let is_matched = highlight_on && match_indices.contains(&idx);

                match item {
                    XStreamItem::CollapsedFilterStub {
                        post,
                        matched_rule_label,
                        depth,
                    } => {
                        let pad = card_padding_for_depth(*depth);
                        let lbl = format!(
                            "🔇 Filtered post by @{} ({}) — activate to expand",
                            post.author.handle, matched_rule_label
                        );
                        UniversalCard::new(idx, &p)
                            .id(x_card_id(tab_id, item_key))
                            .width(width_len)
                            .padding(Padding {
                                top: 6.0,
                                right: pad.right,
                                bottom: 6.0,
                                left: pad.left,
                            })
                            .compact(true)
                            .font_scale(scale)
                            .focused(is_focused)
                            .matched(is_matched)
                            .push_header_item(
                                text(lbl)
                                    .size((12.0 * scale).round())
                                    .color(p.text_muted)
                                    .boxed(),
                            )
                            .on_press(ViewEvent::Core(XMessage::ToggleFilterStubExpanded {
                                tab_id,
                                status_id: post.status_id,
                            }))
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
                            .width(width_len)
                            .padding(Padding {
                                top: pad.top,
                                right: pad.right,
                                bottom: pad.bottom,
                                left: pad.left,
                            })
                            .font_scale(scale)
                            .focused(is_focused)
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
                            .width(width_len)
                            .padding(Padding {
                                top: pad.top,
                                right: pad.right,
                                bottom: pad.bottom,
                                left: pad.left,
                            })
                            .font_scale(scale)
                            .focused(is_focused)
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

                        let mut card = UniversalCard::new(idx, &p)
                            .id(x_card_id(tab_id, item_key))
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

                        if !post.created_at_display.is_empty() {
                            card = card.push_header_item(
                                text(post.created_at_display.clone())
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
                            card = card.push_sub_header(
                                text(format!("↩ Replying to @{r_handle}"))
                                    .size((11.5 * scale).round())
                                    .color(p.text_muted)
                                    .boxed(),
                            );
                        }

                        if !post.text.is_empty() {
                            card = card.body(render_clickable_body(tab_id, &post.text, scale, &p));
                        }

                        if !post.media.is_empty() {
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
                                let is_sub =
                                    is_focused && tab.stream.sub_focus == Some(sub);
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
                                scale,
                                &p,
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
                        card = card.footer(render_iced_post_footer(
                            tab_id,
                            post,
                            is_own,
                            ctx.is_private,
                            is_post_pinned,
                            scale,
                            &p,
                        ));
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

    fn compute_state_hash(core: &XCore, tab: &XTabState) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        tab.display_mode.hash(&mut h);
        tab.loading_more.hash(&mut h);
        tab.location_picker_open.hash(&mut h);
        tab.is_pinned.hash(&mut h);
        tab.pinned_post_ids.len().hash(&mut h);
        let mut pin_xor = 0u64;
        for &pid in &tab.pinned_post_ids {
            pin_xor ^= pid.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        pin_xor.hash(&mut h);
        tab.hide_reposts.hash(&mut h);
        tab.media_only.hash(&mut h);
        tab.auto_refresh.hash(&mut h);
        tab.expanded_filter_stubs.len().hash(&mut h);
        core.settings.blur_sensitive_media.hash(&mut h);
        core.settings.filter_rules.hash(&mut h);
        tab.stream.expansion_state_hash().hash(&mut h);
        tab.media_thumbs.len().hash(&mut h);
        tab.media_origs.len().hash(&mut h);
        tab.user_profile.is_some().hash(&mut h);
        tab.trend_locations.len().hash(&mut h);
        tab.pending_repost_confirm.hash(&mut h);
        tab.pending_delete_confirm.hash(&mut h);
        if let Some(ref th) = tab.thread {
            th.ancestors.len().hash(&mut h);
            th.focal_post.as_ref().map(|p| p.deleted).hash(&mut h);
            th.replies.len().hash(&mut h);
            th.replies.iter().filter(|(p, _)| p.deleted).count().hash(&mut h);
            th.reply_cursors.len().hash(&mut h);
            if let Some(ref fp) = th.focal_post {
                (fp.liked, fp.reposted, fp.bookmarked).hash(&mut h);
            }
        }
        if let Some(ref tl) = tab.timeline {
            tl.posts.len().hash(&mut h);
            tl.trends.len().hash(&mut h);
            tl.bottom_cursor.hash(&mut h);
        }
        h.finish()
    }
}

impl IntoRegisteredPlugin for XCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, XIcedView::new())
    }
}

fn render_clickable_body<'a>(
    tab_id: TabId,
    raw_text: &str,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let font_sz = (13.5 * scale).round();
    let urls = scan_url_spans(raw_text);
    let body_el = text(raw_text.to_string())
        .size(font_sz)
        .color(p.text_primary)
        .boxed();
    if urls.is_empty() {
        return body_el;
    }

    let mut link_chips: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = Vec::new();
    let mut seen = HashSet::new();
    for (_, u) in urls {
        if !seen.insert(u.clone()) {
            continue;
        }
        let p_copy = *p;
        let label = if u.chars().count() > 56 {
            let truncated: String = u.chars().take(54).collect();
            format!("🔗 {truncated}…")
        } else {
            format!("🔗 {u}")
        };
        let chip = button(text(label).size((11.5 * scale).round()))
            .padding([3, 7])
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
            .on_press(ViewEvent::Core(XMessage::OpenOutboundUrl {
                tab_id,
                url: u,
            }))
            .boxed();
        link_chips.push(chip);
    }

    column![body_el, row(link_chips).spacing(6).wrap().boxed()]
        .spacing(6)
        .boxed()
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

fn render_quoted_post_element<'a>(
    tab_id: TabId,
    origin_status_id: u64,
    qp: &XPost,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let inner = column![
        row![
            text(qp.author.name.clone())
                .size((12.0 * scale).round())
                .color(p.text_primary)
                .boxed(),
            text(format!("@{}", qp.author.handle))
                .size((11.5 * scale).round())
                .color(p.text_secondary)
                .boxed(),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .boxed(),
        text(qp.text.clone())
            .size((12.5 * scale).round())
            .color(p.text_primary)
            .boxed(),
    ]
    .spacing(4)
    .width(Length::Fill);

    button(inner)
        .padding([8, 10])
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
        .on_press(ViewEvent::Core(XMessage::ActivateQuotedPost {
            tab_id,
            origin_status_id,
            quoted_status_id: qp.status_id,
            quoted_author_handle: qp.author.handle.clone(),
        }))
        .boxed()
}

fn render_user_profile_header<'a>(
    tab_id: TabId,
    prof: &XUserProfile,
    tab: &XTabState,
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
        .boxed(),
        text(stats_lbl)
            .size((12.0 * scale).round())
            .color(p.text_muted)
            .boxed(),
    ];

    if !prof.bio.is_empty() {
        info_col.push(render_clickable_body(tab_id, &prof.bio, scale, p));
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
    tab: &'a XTabState,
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
        .padding(6)
        .width(Length::Fixed(260.0))
        .style(move |_t, status| text_input_style(&p_copy, status))
        .boxed();

    let mut chips: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = Vec::new();
    for loc in filtered.into_iter().take(24) {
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
        tabs: &PluginTabStore<XTabState>,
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
        }
    }

    fn view<'a>(
        &'a self,
        core: &'a XCore,
        tab_id: TabId,
        route: &XRoute,
        snap: PluginSnapshot<'a, XRoute, XTabState>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<XMessage, Self::ViewMessage>> {
        let p = ctx.palette;
        let scale: f32 = 1.0;
        let tab_opt = snap.tab(tab_id);
        let mode = tab_opt
            .map(|t| t.display_mode)
            .unwrap_or(core.settings.default_conversation_mode);

        let mut toolbar = Toolbar::new(&p).title(format!("𝕏 {}", route.default_title()));
        if let Some(tab) = tab_opt {
            if let Some(ref th) = tab.thread {
                let total_posts =
                    th.ancestors.len() + usize::from(th.focal_post.is_some()) + th.replies.len();
                toolbar = toolbar.push_pill(format!("{total_posts} posts"));
            } else if let Some(ref tl) = tab.timeline {
                if !tl.trends.is_empty() && tl.posts.is_empty() {
                    toolbar = toolbar.push_pill(format!("{} trends", tl.trends.len()));
                } else {
                    toolbar = toolbar.push_pill(format!("{} posts", tl.posts.len()));
                }
            }
        }
        match route {
            XRoute::ConversationThread { .. } => {
                let is_priv = snap.is_tab_private(tab_id);
                let is_pinned = tab_opt.is_some_and(|t| t.is_pinned);
                if !is_priv {
                    let pin_lbl = if is_pinned {
                        "📌 Pinned"
                    } else {
                        "📌 Pin / Archive"
                    };
                    toolbar = toolbar.push_toggle_button(
                        pin_lbl,
                        is_pinned,
                        ViewEvent::Core(XMessage::TogglePinThread(tab_id)),
                    );
                }
                toolbar = toolbar
                    .push_toggle_button(
                        "🌳 Threaded",
                        mode == ConversationDisplayMode::ThreadedTree,
                        ViewEvent::Core(XMessage::ToggleConversationMode(tab_id)),
                    )
                    .push_toggle_button(
                        "🕒 Flat",
                        mode == ConversationDisplayMode::FlatChronological,
                        ViewEvent::Core(XMessage::ToggleConversationMode(tab_id)),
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
                            t.timeline
                                .as_ref()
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
                    tab_opt.is_some_and(|t| t.hide_reposts),
                    ViewEvent::Core(XMessage::ToggleHideReposts(tab_id)),
                )
                .push_toggle_button(
                    "🖼 Media Only",
                    tab_opt.is_some_and(|t| t.media_only),
                    ViewEvent::Core(XMessage::ToggleMediaOnly(tab_id)),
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
        snap: PluginSnapshot<'a, XRoute, XTabState>,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, ViewEvent<XMessage, Self::ViewMessage>>> {
        let p = ctx.palette;
        let tab_opt = snap.tab(container_id);
        let mut toolbar = Toolbar::new(&p)
            .title(format!("𝕏 Merged Stream ({} tabs)", descendants.len()));
        if let Some(tab) = tab_opt
            && let Some(ref tl) = tab.timeline
        {
            toolbar = toolbar.push_pill(format!("{} posts", tl.posts.len()));
        }
        toolbar = toolbar
            .push_toggle_button(
                "🔁 Hide Reposts",
                tab_opt.is_some_and(|t| t.hide_reposts),
                ViewEvent::Core(XMessage::ToggleHideReposts(container_id)),
            )
            .push_toggle_button(
                "🖼 Media Only",
                tab_opt.is_some_and(|t| t.media_only),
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
        snap: PluginSnapshot<'a, XRoute, XTabState>,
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
        mut state: PluginStateRef<'_, XRoute, XTabState>,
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
                let Some(tab) = state.tab(tab_id) else {
                    return (None, Task::none());
                };
                let items = core.projected_items_for_tab(tab);
                if items.is_empty() {
                    return (None, Task::none());
                }
                let item_keys: Vec<u64> = items.iter().map(XStreamItem::stream_key).collect();
                let scroller_id = x_scroller_id(tab_id);
                let width_mode = core.settings.card_width_mode;
                let max_card_width = core.settings.max_card_width as f32;
                let ctrl = self.ensure_controller_mut(tab_id);
                let mut cfg = VirtualStreamConfig::new(scroller_id.clone());
                cfg.width_mode = width_mode;
                cfg.max_card_width = max_card_width;
                let est_heights = ctrl.estimate_card_heights(items.len(), &cfg, |idx| {
                    (
                        item_keys[idx],
                        build_stream_item_card_spec(
                            &items[idx],
                            tab,
                            &core.settings,
                            1.0,
                            false,
                            |_| false,
                        ),
                    )
                });
                let resolve_card = |idx: usize, _sub: Option<&XSubKey>| {
                    let k = item_keys.get(idx).copied().unwrap_or(0);
                    x_card_id(tab_id, k)
                };
                let resolve_media = |_idx: usize, item_key: u64, sub: Option<&XSubKey>| {
                    let tile = match sub {
                        Some(XSubKey::MediaTile(i)) => usize::from(*i),
                        _ => 0,
                    };
                    stream_media_tile_id(item_key, tile)
                };
                let params = VirtualStreamUpdateParams::new(
                    scroller_id,
                    &est_heights,
                    &resolve_card,
                )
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
                        bough_runtime::PluginOutcome::none().with_cross_url(
                            Some(tab_id),
                            url,
                            bough_runtime::CrossUrlMode::OpenChild,
                        ),
                    ),
                    _ => None,
                };
                (core_outcome, task)
            }
        }
    }

    fn on_shell_settings_changed(&mut self, settings: &bough_core::ShellSettings) {
        self.smooth_wheel_scrolling = settings.smooth_wheel_scrolling;
        self.smooth_keyboard_scrolling = settings.smooth_keyboard_scrolling;
    }

    fn on_core_outcome(
        &mut self,
        _core: &XCore,
        _ctx: PluginUpdateContext,
        state: PluginStateRef<'_, XRoute, XTabState>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<XMessage, Self::ViewMessage>> {
        for intent in scroll_intents {
            if let Some(tab) = state.tab(intent.tab_id) {
                let ctrl = self.ensure_controller_mut(intent.tab_id);
                ctrl.stream.focused_idx = tab.stream.focused_idx;
                ctrl.stream.sub_focus = tab.stream.sub_focus;
                ctrl.stream.expanded_media = tab.stream.expanded_media.clone();
                ctrl.stream.zoomed_media = tab.stream.zoomed_media.clone();
                ctrl.stream.revealed_sensitive_media =
                    tab.stream.revealed_sensitive_media.clone();
                if let bough_runtime::ScrollOp::ScrollToY(y) = intent.op {
                    ctrl.stream.scroll_y = y.max(0.0);
                    ctrl.stream.pending_scroll_realign = None;
                }
                ctrl.stream.suppress_next_scroll_focus_clamp = true;
            }
        }
        execute_scroll_intents_with_animation(
            scroll_intents,
            self.smooth_keyboard_scrolling,
            |tid, _| x_scroller_id(tid),
            |tid, item_key, sub_path, slot| match slot {
                bough_runtime::ScrollSlot::Media => {
                    let tile = sub_path
                        .and_then(|p| p.first().copied())
                        .unwrap_or(0) as usize;
                    stream_media_tile_id(item_key, tile)
                }
                _ => x_card_id(tid, item_key),
            },
        )
    }

    fn on_core_event(
        &mut self,
        _core: &XCore,
        _ctx: PluginUpdateContext,
        state: PluginStateRef<'_, XRoute, XTabState>,
        event: &bough_iced::PluginEvent<XRoute>,
        _scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<XMessage, Self::ViewMessage>> {
        if let bough_iced::PluginEvent::TabRestored { tab_id, .. } = event {
            let ctrl = self.ensure_controller_mut(*tab_id);
            if let Some(tab) = state.tab(*tab_id) {
                ctrl.stream.focused_idx = tab.stream.focused_idx;
                ctrl.stream.sub_focus = tab.stream.sub_focus;
                ctrl.stream.expanded_media = tab.stream.expanded_media.clone();
                ctrl.stream.zoomed_media = tab.stream.zoomed_media.clone();
                ctrl.stream.revealed_sensitive_media =
                    tab.stream.revealed_sensitive_media.clone();
            }
        }
        Task::none()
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
