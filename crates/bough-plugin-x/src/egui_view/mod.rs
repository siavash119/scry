pub mod composer;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use bough_core::{TabId, VIRTUAL_STREAM_CARD_SPACING};
use bough_egui::{
    AppPalette, AuthRecoveryBanner, CardMediaGrid, CardMediaGridTile, CardSlotRects, EguiPanelMeta,
    EguiViewContext, EguiVirtualStreamState, IntoRegisteredPlugin, PluginSnapshot, PluginView,
    RegisteredPluginBundle, ScrollIntent, UniversalCard, compute_egui_card_geometry,
    compute_egui_stream_geometry_key, media_key_to_uri, note_inner_response_consumption,
    record_tab_private_media, trilinear_mipmap_texture_options, universal_card_colored_pill,
};
use bough_runtime::{FocusTarget, MediaStore};
use egui::{
    Align, CornerRadius, Frame, Id, Image, Layout, Margin, RichText, Sense, Stroke, TextEdit, Vec2,
};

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
    apply_egui_composer_focus, composer_panel_meta, render_egui_inline_confirmations,
    render_egui_post_footer, ui_composer_panel,
};

fn scan_urls_simple(text: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for word in text.split_whitespace() {
        let trimmed = word.trim_matches(['(', ')', '[', ']', '"', '\'', ',', '.', ';', '!', '?']);
        if (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
            && trimmed.len() > 10
            && !urls.iter().any(|u| u == trimmed)
        {
            urls.push(trimmed.to_string());
        }
    }
    urls
}

#[derive(Default)]
pub struct XEguiView {
    streams: HashMap<TabId, EguiVirtualStreamState<XSubKey>>,
    stashed_streams: HashMap<TabId, (EguiVirtualStreamState<XSubKey>, bool)>,
}

impl std::fmt::Debug for XEguiView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XEguiView")
            .field("stream_count", &self.streams.len())
            .finish()
    }
}

impl XEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has_stashed_tab(&self, tab_id: TabId) -> bool {
        self.stashed_streams.contains_key(&tab_id)
    }

    pub fn has_live_tab(&self, tab_id: TabId) -> bool {
        self.streams.contains_key(&tab_id)
    }

    fn ensure_stream_mut(&mut self, tab_id: TabId) -> &mut EguiVirtualStreamState<XSubKey> {
        let stashed = &mut self.stashed_streams;
        self.streams
            .entry(tab_id)
            .or_insert_with(|| stashed.remove(&tab_id).map(|(s, _)| s).unwrap_or_default())
    }

    #[allow(clippy::too_many_arguments)]
    fn render_egui_stream_surface(
        &mut self,
        ui: &mut egui::Ui,
        core: &XCore,
        tab_id: TabId,
        tab_opt: Option<&XTabState>,
        snap: PluginSnapshot<'_, XRoute, XTabState, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(XMessage),
    ) {
        let p = ctx.palette;
        let scale: f32 = 1.0;

        if let Some(tab) = tab_opt
            && let Some(ref recovery) = tab.auth_recovery
        {
            Frame::NONE
                .inner_margin(Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    let resp = AuthRecoveryBanner::new(recovery, &p)
                        .id_salt(("x_egui_recovery", tab_id))
                        .font_scale(scale)
                        .show(ui);
                    if resp.open_browser_clicked {
                        emit(XMessage::OpenAuthRecoveryBrowser(tab_id));
                    }
                    if resp.import_cookies_clicked {
                        emit(XMessage::ImportCookiesFromBrowser(tab_id));
                    }
                });
        }

        let Some(tab) = tab_opt else {
            ui.add_space(20.0);
            ui.label(RichText::new("Loading…").color(p.text_muted));
            return;
        };

        let items = core.projected_items_for_tab(tab);
        if items.is_empty() {
            let msg = if tab.loading {
                "Loading conversation…"
            } else if let Some(ref err) = tab.error_message {
                err.as_str()
            } else if tab.has_loaded_content() {
                "No posts match the active filters."
            } else {
                "No posts available for this route yet."
            };
            Frame::NONE
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    ui.label(RichText::new(msg).size(14.0).color(p.text_muted));
                });
            return;
        }

        let vp_rect = ui.available_rect_before_wrap();
        let vp_w = vp_rect.width().max(320.0);
        let vp_h = vp_rect.height().max(240.0);
        let width_mode = core.settings.card_width_mode;
        let max_card_w = core.settings.max_card_width as f32;

        let width_key = compute_egui_stream_geometry_key(
            vp_w,
            vp_h,
            scale,
            width_mode,
            max_card_w,
            0,
            false,
        );
        let filter_key = compute_egui_stream_geometry_key(
            vp_w,
            vp_h,
            scale,
            width_mode,
            max_card_w,
            Self::compute_filter_hash(core, tab),
            true,
        );

        let query = ctx.search.map(|s| s.query.as_str()).unwrap_or("");
        let highlight_on = ctx.search.map(|s| s.highlight_enabled).unwrap_or(true);
        let match_indices = core.matching_indices_for_tab(tab, query);

        let specs: Vec<_> = items
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let is_hit = highlight_on && match_indices.contains(&idx);
                build_stream_item_card_spec(
                    item,
                    tab,
                    &core.settings,
                    scale,
                    is_hit,
                    |mid| {
                        tab.media_origs
                            .get(mid)
                            .is_some_and(|fk| snap.media.is_media_available(fk.clone()))
                    },
                )
            })
            .collect();

        let est_heights: Vec<f32> = specs
            .iter()
            .map(|spec| {
                let (_, _, h) = compute_egui_card_geometry(
                    ui.ctx(),
                    spec,
                    width_mode,
                    max_card_w,
                    vp_w,
                    vp_h,
                    32.0,
                    false,
                );
                h.max(24.0)
            })
            .collect();

        let vstate = self.ensure_stream_mut(tab_id);
        vstate.set_smooth_keyboard_scrolling(ctx.smooth_keyboard_scrolling);
        vstate.ensure_geometry_keys(width_key, filter_key);

        let focused_idx = tab.stream.focused_idx.min(items.len() - 1);
        vstate.stream.focused_idx = focused_idx;
        vstate.stream.sub_focus = tab.stream.sub_focus;
        vstate.stream.expanded_media = tab.stream.expanded_media.clone();
        vstate.stream.zoomed_media = tab.stream.zoomed_media.clone();
        vstate.stream.revealed_sensitive_media = tab.stream.revealed_sensitive_media.clone();
        let current_scroll_y = vstate.stream.scroll_y;

        let mut pending_emits: Vec<XMessage> = Vec::new();
        let mut synced_click_focus = false;
        let store = snap.media;

        vstate.show_virtual_cards(
            ui,
            ("x_egui_stream", tab_id),
            items.len(),
            &est_heights,
            |idx| items[idx].stream_key(),
            16.0,
            16.0,
            VIRTUAL_STREAM_CARD_SPACING,
            &p,
            |ui, idx| {
                let item = &items[idx];
                let item_key = item.stream_key();
                let is_focused = idx == focused_idx;
                let is_matched = highlight_on && match_indices.contains(&idx);
                let spec = &specs[idx];

                match item {
                    XStreamItem::CollapsedFilterStub {
                        post,
                        matched_rule_label,
                        depth,
                    } => {
                        let mut pad = card_padding_for_depth(*depth);
                        pad.top = 6.0;
                        pad.bottom = 6.0;
                        let lbl = format!(
                            "🔇 Filtered post by @{} ({}) — activate to expand",
                            post.author.handle, matched_rule_label
                        );
                        let resp = UniversalCard::new(idx, &p)
                            .id(Id::unique(("x_egui_filter_stub", tab_id, item_key)))
                            .width_mode(width_mode, max_card_w, Some(spec))
                            .padding(pad)
                            .compact(true)
                            .font_scale(scale)
                            .focused(is_focused)
                            .matched(is_matched)
                            .sense_click(true)
                            .header_left(|ui| {
                                ui.label(
                                    RichText::new(&lbl)
                                        .size((12.0 * scale).round())
                                        .color(p.text_muted),
                                );
                            })
                            .show(ui);
                        if resp.clicked {
                            pending_emits.push(XMessage::ToggleFilterStubExpanded {
                                tab_id,
                                status_id: post.status_id,
                            });
                        }
                        (
                            item_key,
                            CardSlotRects {
                                card_rect: resp.card_rect,
                                body_rect: resp.body_rect,
                                media_rect: resp.media_rect,
                            },
                        )
                    }
                    XStreamItem::ShowMoreReplies { cursor_item } => {
                        let is_expanding = tab.expanding_cursors.contains(&cursor_item.cursor);
                        let lbl = if is_expanding {
                            "⏳ Loading replies…".to_string()
                        } else {
                            format!("💬 {}", cursor_item.label)
                        };
                        let resp = UniversalCard::new(idx, &p)
                            .id(Id::unique(("x_egui_cursor_card", tab_id, item_key)))
                            .width_mode(width_mode, max_card_w, Some(spec))
                            .padding(card_padding_for_depth(cursor_item.depth))
                            .font_scale(scale)
                            .focused(is_focused)
                            .sense_click(true)
                            .header_left(|ui| {
                                ui.label(
                                    RichText::new(&lbl)
                                        .size((13.0 * scale).round())
                                        .strong()
                                        .color(p.accent),
                                );
                            })
                            .show(ui);
                        if resp.clicked {
                            pending_emits.push(XMessage::ExpandReplyCursor {
                                tab_id,
                                cursor: cursor_item.cursor.clone(),
                            });
                        }
                        (
                            item_key,
                            CardSlotRects {
                                card_rect: resp.card_rect,
                                body_rect: resp.body_rect,
                                media_rect: resp.media_rect,
                            },
                        )
                    }
                    XStreamItem::Trend { trend } => {
                        let mut card = UniversalCard::new(idx, &p)
                            .id(Id::unique(("x_egui_trend_card", tab_id, item_key)))
                            .width_mode(width_mode, max_card_w, Some(spec))
                            .padding(card_padding_for_depth(0))
                            .font_scale(scale)
                            .focused(is_focused)
                            .matched(is_matched)
                            .sense_click(true)
                            .header_left(|ui| {
                                ui.label(
                                    RichText::new(format!("#{}", trend.rank))
                                        .size((12.5 * scale).round())
                                        .color(p.text_muted),
                                );
                                ui.label(
                                    RichText::new(&trend.name)
                                        .size((14.0 * scale).round())
                                        .strong()
                                        .color(p.accent),
                                );
                                if let Some(vol) = trend.tweet_volume {
                                    universal_card_colored_pill(
                                        ui,
                                        &format!("{} posts", format_compact_count(vol)),
                                        (11.0 * scale).round(),
                                        Vec2::new(6.0, 2.0),
                                        4,
                                        p.bg_input,
                                        Stroke::new(1.0, p.border_subtle),
                                        p.text_secondary,
                                    );
                                }
                            });
                        if let Some(ref ctx_str) = trend.domain_context {
                            let c_txt = ctx_str.clone();
                            card = card.push_sub_header(move |ui| {
                                ui.label(
                                    RichText::new(c_txt)
                                        .size((11.5 * scale).round())
                                        .color(p.text_secondary),
                                );
                            });
                        }
                        let resp = card.show(ui);
                        if resp.clicked {
                            pending_emits.push(XMessage::ActivateTrend {
                                tab_id,
                                query: trend.query.clone(),
                            });
                        }
                        (
                            item_key,
                            CardSlotRects {
                                card_rect: resp.card_rect,
                                body_rect: resp.body_rect,
                                media_rect: resp.media_rect,
                            },
                        )
                    }
                    XStreamItem::LoadMoreTimeline { .. } => {
                        let lbl = if tab.loading_more {
                            "⏳ Loading more posts…".to_string()
                        } else {
                            "⬇ Load more posts".to_string()
                        };
                        let resp = UniversalCard::new(idx, &p)
                            .id(Id::unique(("x_egui_load_more", tab_id, item_key)))
                            .width_mode(width_mode, max_card_w, Some(spec))
                            .padding(card_padding_for_depth(0))
                            .font_scale(scale)
                            .focused(is_focused)
                            .sense_click(true)
                            .header_left(|ui| {
                                ui.label(
                                    RichText::new(&lbl)
                                        .size((13.0 * scale).round())
                                        .strong()
                                        .color(p.accent),
                                );
                            })
                            .show(ui);
                        if resp.clicked {
                            pending_emits.push(XMessage::LoadNextTimelinePage(tab_id));
                        }
                        (
                            item_key,
                            CardSlotRects {
                                card_rect: resp.card_rect,
                                body_rect: resp.body_rect,
                                media_rect: resp.media_rect,
                            },
                        )
                    }
                    XStreamItem::Post {
                        post,
                        depth,
                        is_focal,
                        is_ancestor,
                    } => {
                        let row_emits = std::cell::RefCell::new(Vec::<XMessage>::new());
                        let pad = card_padding_for_depth(*depth);
                        let mut card = UniversalCard::new(idx, &p)
                            .id(Id::unique(("x_egui_post_card", tab_id, item_key)))
                            .width_mode(width_mode, max_card_w, Some(spec))
                            .padding(pad)
                            .font_scale(scale)
                            .focused(is_focused)
                            .matched(is_matched)
                            .sense_click(true);

                        if *is_focal {
                            card = card.semantic_border(Some((p.accent_green, 1.5)));
                        }

                        card = card.header_left(|ui| {
                            let author_lbl = if post.author.verified {
                                format!("{} ✓", post.author.name)
                            } else if post.author.protected {
                                format!("{} 🔒", post.author.name)
                            } else {
                                post.author.name.clone()
                            };
                            ui.label(
                                RichText::new(author_lbl)
                                    .size((13.5 * scale).round())
                                    .strong()
                                    .color(p.text_primary),
                            );
                            ui.label(
                                RichText::new(format!("@{}", post.author.handle))
                                    .size((12.5 * scale).round())
                                    .color(p.text_secondary),
                            );
                            if !post.created_at_display.is_empty() {
                                ui.label(
                                    RichText::new(&post.created_at_display)
                                        .size((11.5 * scale).round())
                                        .color(p.text_muted),
                                );
                            }
                            if *is_focal {
                                universal_card_colored_pill(
                                    ui,
                                    "Focal Post",
                                    (11.0 * scale).round(),
                                    Vec2::new(6.0, 2.0),
                                    4,
                                    p.bg_input,
                                    Stroke::new(1.0, p.accent_green),
                                    p.accent_green,
                                );
                            } else if *is_ancestor {
                                universal_card_colored_pill(
                                    ui,
                                    "Ancestor",
                                    (11.0 * scale).round(),
                                    Vec2::new(6.0, 2.0),
                                    4,
                                    p.bg_input,
                                    Stroke::new(1.0, p.border_subtle),
                                    p.text_secondary,
                                );
                            }
                            if post.is_note_tweet {
                                universal_card_colored_pill(
                                    ui,
                                    "Long-Form",
                                    (11.0 * scale).round(),
                                    Vec2::new(6.0, 2.0),
                                    4,
                                    p.bg_input,
                                    Stroke::new(1.0, p.accent),
                                    p.accent,
                                );
                            }
                            if post.deleted {
                                universal_card_colored_pill(
                                    ui,
                                    "👻 Deleted",
                                    (11.0 * scale).round(),
                                    Vec2::new(6.0, 2.0),
                                    4,
                                    p.bg_input,
                                    Stroke::new(1.0, p.danger),
                                    p.danger,
                                );
                            }
                        });

                        if let Some(ref reposter) = post.reposted_by {
                            let r_txt = format!(
                                "🔁 Reposted by {} (@{})",
                                reposter.name, reposter.handle
                            );
                            card = card.push_sub_header(move |ui| {
                                ui.label(
                                    RichText::new(r_txt)
                                        .size((11.5 * scale).round())
                                        .color(p.text_secondary),
                                );
                            });
                        }
                        if let Some(ref r_handle) = post.in_reply_to_handle {
                            let reply_txt = format!("↩ Replying to @{r_handle}");
                            card = card.push_sub_header(move |ui| {
                                ui.label(
                                    RichText::new(reply_txt)
                                        .size((11.5 * scale).round())
                                        .color(p.text_muted),
                                );
                            });
                        }

                        if !post.text.is_empty() {
                            let urls = scan_urls_simple(&post.text);
                            let body_txt = post.text.clone();
                            let row_emits_ref = &row_emits;
                            card = card.body(move |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&body_txt)
                                            .size((13.5 * scale).round())
                                            .color(p.text_primary),
                                    )
                                    .selectable(true),
                                );
                                if !urls.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        for u in &urls {
                                            let short_lbl = if u.chars().count() > 54 {
                                                let s: String = u.chars().take(52).collect();
                                                format!("🔗 {s}…")
                                            } else {
                                                format!("🔗 {u}")
                                            };
                                            let btn_resp = ui.button(
                                                RichText::new(short_lbl)
                                                    .size((11.5 * scale).round())
                                                    .color(p.accent),
                                            );
                                            note_inner_response_consumption(ui.ctx(), &btn_resp);
                                            if btn_resp.clicked() {
                                                row_emits_ref.borrow_mut().push(
                                                    XMessage::OpenOutboundUrl {
                                                        tab_id,
                                                        url: u.clone(),
                                                    },
                                                );
                                            }
                                        }
                                    });
                                }
                            });
                        }

                        if !post.media.is_empty() {
                            let row_emits_ref = &row_emits;
                            card = card.media_after_body(move |ui| {
                                let avail_w = ui.available_width().max(160.0);
                                let mut grid = CardMediaGrid::for_item(post.status_id)
                                    .tab_id(Some(tab_id))
                                    .layout_bounds(avail_w, 560.0)
                                    .after_body(true);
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
                                    let dims = att
                                        .width
                                        .zip(att.height)
                                        .filter(|&(w, h)| w > 0 && h > 0);
                                    let tk = tab.media_thumbs.get(&att.media_id).cloned();
                                    let fk = tab.media_origs.get(&att.media_id).cloned();
                                    grid = grid.push_tile(
                                        CardMediaGridTile::new()
                                            .thumbnail_maybe(tk)
                                            .full_media_maybe(fk)
                                            .thumbnail_dims(dims)
                                            .natural_dims(dims)
                                            .kind(to_core_tile_kind(att.kind))
                                            .expansion_mode(exp)
                                            .sensitive_blurred(blurred)
                                            .sub_focused(is_sub),
                                    );
                                }
                                let g_resp = grid.show(ui, store, &p);
                                for t_resp in g_resp.tiles {
                                    let tile_u8 = t_resp.tile_index as u8;
                                    if t_resp.reveal_sensitive_clicked {
                                        row_emits_ref.borrow_mut().push(
                                            XMessage::RevealSensitiveTile {
                                                tab_id,
                                                status_id: post.status_id,
                                                tile_idx: tile_u8,
                                            },
                                        );
                                    } else if t_resp.toggle_zoom_clicked {
                                        row_emits_ref.borrow_mut().push(
                                            XMessage::ToggleMediaZoom {
                                                tab_id,
                                                status_id: post.status_id,
                                                tile_idx: tile_u8,
                                            },
                                        );
                                    } else if t_resp.clicked {
                                        row_emits_ref.borrow_mut().push(
                                            XMessage::ActivateMediaTile {
                                                tab_id,
                                                status_id: post.status_id,
                                                tile_idx: tile_u8,
                                            },
                                        );
                                    }
                                }
                            });
                        }

                        let has_inline_confirm = tab.pending_repost_confirm == Some(post.status_id)
                            || tab.pending_delete_confirm == Some(post.status_id);
                        if post.poll.is_some() || post.quoted_post.is_some() || has_inline_confirm {
                            let row_emits_ref = &row_emits;
                            card = card.extra_children(move |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                if let Some(ref poll) = post.poll {
                                    render_egui_poll(ui, poll, scale, &p);
                                }
                                if let Some(ref qp) = post.quoted_post
                                    && render_egui_quoted_post(ui, qp, scale, &p)
                                {
                                    row_emits_ref.borrow_mut().push(
                                        XMessage::ActivateQuotedPost {
                                            tab_id,
                                            origin_status_id: post.status_id,
                                            quoted_status_id: qp.status_id,
                                            quoted_author_handle: qp.author.handle.clone(),
                                        },
                                    );
                                }
                                if has_inline_confirm {
                                    let mut conf_msgs = Vec::new();
                                    render_egui_inline_confirmations(
                                        ui,
                                        tab_id,
                                        post,
                                        tab,
                                        &p,
                                        &mut conf_msgs,
                                    );
                                    row_emits_ref.borrow_mut().extend(conf_msgs);
                                }
                            });
                        }

                        let is_own = core.is_own_post(post, ctx.is_private);
                        let is_post_pinned =
                            tab.is_pinned || tab.pinned_post_ids.contains(&post.status_id);
                        let is_priv = ctx.is_private;
                        let row_emits_ref = &row_emits;
                        card = card.footer(move |ui| {
                            let mut footer_msgs = Vec::new();
                            render_egui_post_footer(
                                ui,
                                tab_id,
                                post,
                                is_own,
                                is_priv,
                                is_post_pinned,
                                scale,
                                &p,
                                &mut footer_msgs,
                            );
                            row_emits_ref.borrow_mut().extend(footer_msgs);
                        });

                        let resp = card.show(ui);
                        let emitted = row_emits.into_inner();
                        let inner_acted = !emitted.is_empty();
                        pending_emits.extend(emitted);
                        if !inner_acted && resp.clicked && idx != focused_idx {
                            synced_click_focus = true;
                            pending_emits.push(XMessage::StreamFocusSynced {
                                tab_id,
                                focused_idx: idx,
                                sub_focus: None,
                                scroll_y: current_scroll_y,
                            });
                        }

                        (
                            item_key,
                            CardSlotRects {
                                card_rect: resp.card_rect,
                                body_rect: resp.body_rect,
                                media_rect: resp.media_rect,
                            },
                        )
                    }
                }
            },
        );

        if !synced_click_focus
            && ((vstate.stream.scroll_y - tab.stream.scroll_y).abs() >= 1.0
                || vstate.stream.focused_idx != focused_idx)
        {
            pending_emits.push(XMessage::StreamFocusSynced {
                tab_id,
                focused_idx: vstate.stream.focused_idx,
                sub_focus: vstate.stream.sub_focus,
                scroll_y: vstate.stream.scroll_y,
            });
        }

        for m in pending_emits {
            emit(m);
        }
    }

    fn compute_filter_hash(core: &XCore, tab: &XTabState) -> u64 {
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
        tab.media_thumbs.len().hash(&mut h);
        tab.media_origs.len().hash(&mut h);
        tab.user_profile.is_some().hash(&mut h);
        tab.trend_locations.len().hash(&mut h);
        tab.pending_repost_confirm.hash(&mut h);
        tab.pending_delete_confirm.hash(&mut h);
        tab.stream.expansion_state_hash().hash(&mut h);
        if let Some(ref th) = tab.thread {
            th.ancestors.len().hash(&mut h);
            th.focal_post.as_ref().map(|p| p.deleted).hash(&mut h);
            th.replies.len().hash(&mut h);
            th.replies.iter().filter(|(p, _)| p.deleted).count().hash(&mut h);
            th.reply_cursors.len().hash(&mut h);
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
        RegisteredPluginBundle::from_core_and_view(self, XEguiView::new())
    }
}

fn render_egui_poll(ui: &mut egui::Ui, poll: &XPoll, scale: f32, p: &AppPalette) {
    let total = poll.total_votes();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        for opt in &poll.options {
            let line = format_poll_option_line(&opt.label, opt.votes, total);
            Frame::NONE
                .fill(p.bg_input)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(80.0));
                    ui.label(
                        RichText::new(line)
                            .size((12.0 * scale).round())
                            .color(p.text_primary),
                    );
                });
        }
        let summary = if poll.counts_are_final {
            format!("📊 Final results · {} votes", format_compact_count(total))
        } else {
            format!("📊 Poll · {} votes", format_compact_count(total))
        };
        ui.label(
            RichText::new(summary)
                .size((11.0 * scale).round())
                .color(p.text_muted),
        );
    });
}

fn render_egui_quoted_post(
    ui: &mut egui::Ui,
    qp: &XPost,
    scale: f32,
    p: &AppPalette,
) -> bool {
    let mut clicked = false;
    let frame_resp = Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_color))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 2.0).max(100.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new(&qp.author.name)
                            .size((12.0 * scale).round())
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.label(
                        RichText::new(format!("@{}", qp.author.handle))
                            .size((11.5 * scale).round())
                            .color(p.text_secondary),
                    );
                });
                ui.label(
                    RichText::new(&qp.text)
                        .size((12.5 * scale).round())
                        .color(p.text_primary),
                );
            });
        });

    let hit = ui.interact(
        frame_resp.response.rect,
        Id::unique(("x_egui_quote_hit", qp.status_id)),
        Sense::click(),
    );
    note_inner_response_consumption(ui.ctx(), &hit);
    if hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if hit.clicked() {
        clicked = true;
    }
    clicked
}

fn render_egui_user_profile_header(
    ui: &mut egui::Ui,
    tab_id: TabId,
    prof: &XUserProfile,
    tab: &XTabState,
    scale: f32,
    p: &AppPalette,
    emit: &mut dyn FnMut(XMessage),
) {
    Frame::NONE
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| {
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_color))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(200.0));
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if let Some(av_key) = tab.media_thumbs.get(&prof.avatar_media_id()) {
                            record_tab_private_media(ui.ctx(), tab_id, av_key);
                            let uri = media_key_to_uri(av_key);
                            ui.add(
                                Image::from_uri(uri)
                                    .texture_options(trilinear_mipmap_texture_options())
                                    .fit_to_exact_size(Vec2::splat(48.0))
                                    .corner_radius(CornerRadius::same(24)),
                            );
                        } else {
                            let initial = prof
                                .name
                                .chars()
                                .next()
                                .unwrap_or('@')
                                .to_uppercase()
                                .to_string();
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                            ui.painter().rect(
                                rect,
                                CornerRadius::same(24),
                                p.bg_input,
                                Stroke::new(1.0, p.border_color),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                initial,
                                egui::FontId::proportional((18.0 * scale).round()),
                                p.text_primary,
                            );
                        }

                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let name_lbl = if prof.verified {
                                    format!("{} ✓", prof.name)
                                } else if prof.protected {
                                    format!("{} 🔒", prof.name)
                                } else {
                                    prof.name.clone()
                                };
                                ui.label(
                                    RichText::new(name_lbl)
                                        .size((16.0 * scale).round())
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.label(
                                    RichText::new(format!("@{}", prof.handle))
                                        .size((13.5 * scale).round())
                                        .color(p.text_secondary),
                                );
                            });

                            let stats_lbl = format!(
                                "{} Followers · {} Following · {} Posts",
                                format_compact_count(prof.followers_count),
                                format_compact_count(prof.following_count),
                                format_compact_count(prof.statuses_count),
                            );
                            ui.label(
                                RichText::new(stats_lbl)
                                    .size((12.0 * scale).round())
                                    .color(p.text_muted),
                            );

                            if !prof.bio.is_empty() {
                                ui.label(
                                    RichText::new(&prof.bio)
                                        .size((13.0 * scale).round())
                                        .color(p.text_primary),
                                );
                                let bio_urls = scan_urls_simple(&prof.bio);
                                if !bio_urls.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        for u in bio_urls {
                                            if ui
                                                .button(
                                                    RichText::new(format!("🔗 {u}"))
                                                        .size((11.5 * scale).round())
                                                        .color(p.accent),
                                                )
                                                .clicked()
                                            {
                                                emit(XMessage::OpenOutboundUrl { tab_id, url: u });
                                            }
                                        }
                                    });
                                }
                            }

                            if let Some(ref site) = prof.website_url
                                && ui
                                    .button(
                                        RichText::new(format!("🔗 {site}"))
                                            .size((11.5 * scale).round())
                                            .color(p.accent),
                                    )
                                    .clicked()
                            {
                                emit(XMessage::OpenOutboundUrl {
                                    tab_id,
                                    url: site.clone(),
                                });
                            }
                        });
                    });
                });
        });
}

fn render_egui_trend_location_picker(
    ui: &mut egui::Ui,
    tab_id: TabId,
    active_woeid: u32,
    tab: &XTabState,
    scale: f32,
    p: &AppPalette,
    emit: &mut dyn FnMut(XMessage),
) {
    let fallback_locs = fallback_common_trend_locations();
    let all_locs = if tab.trend_locations.is_empty() {
        fallback_locs.as_slice()
    } else {
        tab.trend_locations.as_slice()
    };
    let filtered = filter_trend_locations(all_locs, &tab.location_filter_query);
    let summary_txt = format!("{} / {} locations", filtered.len(), all_locs.len());

    Frame::NONE
        .inner_margin(Margin::symmetric(16, 6))
        .show(ui, |ui| {
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_color))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(200.0));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.horizontal(|ui| {
                            let mut q = tab.location_filter_query.clone();
                            let resp = ui.add_sized(
                                [260.0, 26.0],
                                TextEdit::singleline(&mut q)
                                    .id(Id::unique(("x_egui_trend_loc_filter", tab_id)))
                                    .hint_text("Search country, city, or WOEID…"),
                            );
                            if resp.changed() {
                                emit(XMessage::SetTrendLocationFilter { tab_id, query: q });
                            }
                            ui.label(
                                RichText::new(summary_txt)
                                    .size((12.0 * scale).round())
                                    .color(p.text_muted),
                            );
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            for loc in filtered.into_iter().take(24) {
                                let is_active = loc.woeid == active_woeid;
                                if ui
                                    .selectable_label(is_active, loc.display_label())
                                    .clicked()
                                {
                                    emit(XMessage::SelectTrendLocation {
                                        tab_id,
                                        woeid: loc.woeid,
                                    });
                                }
                            }
                        });
                    });
                });
        });
}

impl PluginView<XCore> for XEguiView {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &XCore,
        tab_id: TabId,
        route: &XRoute,
        snap: PluginSnapshot<'_, XRoute, XTabState, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(XMessage),
    ) {
        let p = ctx.palette;
        let scale: f32 = 1.0;
        let tab_opt = snap.tab(tab_id);
        let mode = tab_opt
            .map(|t| t.display_mode)
            .unwrap_or(core.settings.default_conversation_mode);

        // Top Toolbar
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("𝕏 {}", route.default_title()))
                            .size(15.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    if let Some(tab) = tab_opt {
                        let pill_txt = if let Some(ref th) = tab.thread {
                            let total_posts = th.ancestors.len()
                                + usize::from(th.focal_post.is_some())
                                + th.replies.len();
                            Some(format!("{total_posts} posts"))
                        } else if let Some(ref tl) = tab.timeline {
                            if !tl.trends.is_empty() && tl.posts.is_empty() {
                                Some(format!("{} trends", tl.trends.len()))
                            } else {
                                Some(format!("{} posts", tl.posts.len()))
                            }
                        } else {
                            None
                        };
                        if let Some(lbl) = pill_txt {
                            Frame::NONE
                                .fill(p.bg_input)
                                .stroke(Stroke::new(1.0, p.border_subtle))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(7, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(lbl)
                                            .size(11.0)
                                            .color(p.text_secondary),
                                    );
                                });
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let refresh_lbl = if tab_opt.is_some_and(|t| t.loading) {
                            "⏳ Refreshing"
                        } else {
                            "↻ Refresh"
                        };
                        if ui.button(refresh_lbl).clicked() {
                            emit(XMessage::RefreshTab(tab_id));
                        }
                        let compose_open = snap.is_panel_open(X_COMPOSER_PANEL_KEY);
                        let compose_lbl = if compose_open {
                            RichText::new("✍ Compose").color(p.accent).strong()
                        } else {
                            RichText::new("✍ Compose").color(p.text_primary)
                        };
                        if ui.button(compose_lbl).clicked() {
                            emit(XMessage::ToggleComposerPanel);
                        }
                        let auto_on = tab_opt.is_some_and(|t| t.auto_refresh);
                        if ui.selectable_label(auto_on, "🔄 Auto").clicked() {
                            emit(XMessage::ToggleAutoRefresh(tab_id));
                        }
                        if !matches!(route, XRoute::Trends { explore_tab: None, .. }) {
                            let mo = tab_opt.is_some_and(|t| t.media_only);
                            if ui.selectable_label(mo, "🖼 Media Only").clicked() {
                                emit(XMessage::ToggleMediaOnly(tab_id));
                            }
                            let hr = tab_opt.is_some_and(|t| t.hide_reposts);
                            if ui.selectable_label(hr, "🔁 Hide Reposts").clicked() {
                                emit(XMessage::ToggleHideReposts(tab_id));
                            }
                        }
                        match route {
                            XRoute::ConversationThread { .. } => {
                                let flat_active = mode == ConversationDisplayMode::FlatChronological;
                                let threaded_active = mode == ConversationDisplayMode::ThreadedTree;
                                if ui.selectable_label(flat_active, "🕒 Flat").clicked()
                                    && !flat_active
                                {
                                    emit(XMessage::ToggleConversationMode(tab_id));
                                }
                                if ui.selectable_label(threaded_active, "🌳 Threaded").clicked()
                                    && !threaded_active
                                {
                                    emit(XMessage::ToggleConversationMode(tab_id));
                                }
                                if !snap.is_tab_private(tab_id) {
                                    let is_pinned = tab_opt.is_some_and(|t| t.is_pinned);
                                    let pin_lbl = if is_pinned {
                                        "📌 Pinned"
                                    } else {
                                        "📌 Pin / Archive"
                                    };
                                    if ui.selectable_label(is_pinned, pin_lbl).clicked() {
                                        emit(XMessage::TogglePinThread(tab_id));
                                    }
                                }
                            }
                            XRoute::HomeTimeline { mode: hmode } => {
                                let fy_active = *hmode == HomeTimelineMode::ForYou;
                                let fl_active = *hmode == HomeTimelineMode::Following;
                                if ui.selectable_label(fy_active, "For You").clicked() && !fy_active
                                {
                                    emit(XMessage::SwitchHomeMode {
                                        tab_id,
                                        mode: HomeTimelineMode::ForYou,
                                    });
                                }
                                if ui.selectable_label(fl_active, "Following").clicked()
                                    && !fl_active
                                {
                                    emit(XMessage::SwitchHomeMode {
                                        tab_id,
                                        mode: HomeTimelineMode::Following,
                                    });
                                }
                            }
                            XRoute::UserProfile { tab: ptab, .. } => {
                                for (t_val, lbl) in [
                                    (UserProfileTab::Media, "Media"),
                                    (UserProfileTab::Replies, "Replies"),
                                    (UserProfileTab::Posts, "Posts"),
                                ] {
                                    let active = *ptab == t_val;
                                    if ui.selectable_label(active, lbl).clicked() && !active {
                                        emit(XMessage::SwitchUserProfileTab {
                                            tab_id,
                                            tab: t_val,
                                        });
                                    }
                                }
                            }
                            XRoute::Search { tab: stab, .. } => {
                                for (s_val, lbl) in [
                                    (SearchTab::Media, "Media"),
                                    (SearchTab::Latest, "Latest"),
                                    (SearchTab::Top, "Top"),
                                ] {
                                    let active = *stab == s_val;
                                    if ui.selectable_label(active, lbl).clicked() && !active {
                                        emit(XMessage::SwitchSearchTab {
                                            tab_id,
                                            tab: s_val,
                                        });
                                    }
                                }
                            }
                            XRoute::Trends { woeid, explore_tab } => {
                                for cat in ExploreCategory::ALL.into_iter().rev() {
                                    let active = *explore_tab == Some(cat);
                                    if ui.selectable_label(active, cat.label()).clicked() && !active
                                    {
                                        emit(XMessage::SwitchExploreCategory {
                                            tab_id,
                                            category: Some(cat),
                                        });
                                    }
                                }
                                let reg_active = explore_tab.is_none();
                                if ui.selectable_label(reg_active, "📍 Regional").clicked()
                                    && !reg_active
                                {
                                    emit(XMessage::SwitchExploreCategory {
                                        tab_id,
                                        category: None,
                                    });
                                }
                                if reg_active {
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
                                    let picker_open =
                                        tab_opt.is_some_and(|t| t.location_picker_open);
                                    if ui
                                        .selectable_label(
                                            picker_open,
                                            format!("🌐 Location: {loc_name}"),
                                        )
                                        .clicked()
                                    {
                                        emit(XMessage::ToggleTrendLocationPicker(tab_id));
                                    }
                                }
                            }
                            XRoute::Bookmarks | XRoute::List { .. } => {}
                        }
                    });
                });
            });

        if let Some(tab) = tab_opt
            && matches!(route, XRoute::UserProfile { .. })
            && let Some(ref prof) = tab.user_profile
        {
            render_egui_user_profile_header(ui, tab_id, prof, tab, scale, &p, emit);
        }

        if let Some(tab) = tab_opt
            && let XRoute::Trends {
                woeid,
                explore_tab: None,
            } = route
            && tab.location_picker_open
        {
            render_egui_trend_location_picker(ui, tab_id, *woeid, tab, scale, &p, emit);
        }

        self.render_egui_stream_surface(ui, core, tab_id, tab_opt, snap, ctx, emit);
    }

    fn supports_custom_container_view(&self, _core: &XCore) -> bool {
        true
    }

    fn ui_container(
        &mut self,
        ui: &mut egui::Ui,
        core: &XCore,
        container_id: TabId,
        descendants: &[(TabId, XRoute)],
        snap: PluginSnapshot<'_, XRoute, XTabState, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(XMessage),
    ) -> bool {
        let p = ctx.palette;
        let tab_opt = snap.tab(container_id);

        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "𝕏 Merged Stream ({} tabs)",
                            descendants.len()
                        ))
                        .size(15.0)
                        .strong()
                        .color(p.text_primary),
                    );
                    if let Some(tab) = tab_opt
                        && let Some(ref tl) = tab.timeline
                    {
                        Frame::NONE
                            .fill(p.bg_input)
                            .stroke(Stroke::new(1.0, p.border_subtle))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(7, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("{} posts", tl.posts.len()))
                                        .size(11.0)
                                        .color(p.text_secondary),
                                );
                            });
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let refresh_lbl = if tab_opt.is_some_and(|t| t.loading) {
                            "⏳ Refreshing"
                        } else {
                            "↻ Refresh"
                        };
                        if ui.button(refresh_lbl).clicked() {
                            emit(XMessage::RefreshTab(container_id));
                        }
                        let compose_open = snap.is_panel_open(X_COMPOSER_PANEL_KEY);
                        let compose_lbl = if compose_open {
                            RichText::new("✍ Compose").color(p.accent).strong()
                        } else {
                            RichText::new("✍ Compose").color(p.text_primary)
                        };
                        if ui.button(compose_lbl).clicked() {
                            emit(XMessage::ToggleComposerPanel);
                        }
                        let mo = tab_opt.is_some_and(|t| t.media_only);
                        if ui.selectable_label(mo, "🖼 Media Only").clicked() {
                            emit(XMessage::ToggleMediaOnly(container_id));
                        }
                        let auto_on = tab_opt.is_some_and(|t| t.auto_refresh);
                        if ui.selectable_label(auto_on, "🔄 Auto").clicked() {
                            emit(XMessage::ToggleAutoRefresh(container_id));
                        }
                        let hr = tab_opt.is_some_and(|t| t.hide_reposts);
                        if ui.selectable_label(hr, "🔁 Hide Reposts").clicked() {
                            emit(XMessage::ToggleHideReposts(container_id));
                        }
                    });
                });
            });

        self.render_egui_stream_surface(ui, core, container_id, tab_opt, snap, ctx, emit);
        true
    }

    fn panel_meta(
        &self,
        core: &XCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'_, XRoute, XTabState, MediaStore>,
    ) -> Option<EguiPanelMeta> {
        composer_panel_meta(core, panel_key, target_tab, snap)
    }

    fn ui_panel(
        &mut self,
        ui: &mut egui::Ui,
        core: &XCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'_, XRoute, XTabState, MediaStore>,
        palette: &AppPalette,
        _is_detached: bool,
        emit: &mut dyn FnMut(XMessage),
    ) -> Option<EguiPanelMeta> {
        ui_composer_panel(ui, core, panel_key, target_tab, snap, palette, emit)
    }

    fn on_focus_target(&mut self, target: &FocusTarget, ctx: &egui::Context) {
        apply_egui_composer_focus(target, ctx);
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        let vstate = self.ensure_stream_mut(intent.tab_id);
        vstate.suppress_core_focus_clamp();
        vstate.queue_scroll_intent(intent);
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        if let Some(st) = self.streams.remove(&tab_id) {
            self.stashed_streams.insert(tab_id, (st, is_private));
        } else if let Some(entry) = self.stashed_streams.get_mut(&tab_id) {
            entry.1 |= is_private;
        }
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.streams.remove(&tab_id);
        self.stashed_streams.remove(&tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.streams.remove(&tab_id);
    }

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.stashed_streams
            .retain(|tid, _| retained_ids.contains(tid));
    }

    fn on_all_private_closed(&mut self) {
        self.stashed_streams.retain(|_, (_, is_priv)| !*is_priv);
    }
}
