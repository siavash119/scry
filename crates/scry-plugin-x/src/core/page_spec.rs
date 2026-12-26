//! Toolkit-free [`XPageSpec`] and declarative [`ToolbarSpec<XMessage>`] projection for `XPlugin`.
//!
//! Eliminates duplicated Iced/Egui toolbar assembly across all X route kinds (`ConversationThread`,
//! `HomeTimeline`, `UserProfile`, `Search`, `Trends`, `Bookmarks`, `List`) while keeping X's
//! bespoke composer, poll widget, quoted-post card, and trend-location picker plugin-owned.

use std::collections::HashSet;

use scry_core::{
    AuthRecoveryState, CardWidthMode, DEFAULT_MAX_INLINE_REPLY_DEPTH, IconId, ListingViewMode,
    MAX_CARD_MEDIA_GRID_TILES, MediaExpansionMode, RefreshWave, RichTextSpan, RichTextStyle,
    StandardScreenshotJob, StreamCalloutSpec, StreamCardSpec, StreamChipSpec, StreamFooterPillSpec,
    StreamMediaGridSpec, StreamMediaTileSpec, StreamPollSpec, StreamQuotedCardSpec,
    StreamQuotedMediaTileSpec, StreamSubHeaderSpec, StreamTone, TabId, TimestampDisplayMode,
    ToolbarItem, ToolbarSpec,
};

use crate::core::card_spec::{
    attachment_tile_kind, card_padding_for_depth, format_compact_count, format_poll_option_line,
    is_renderable_inline_orig_key,
};
use crate::core::nested_replies::{
    ProjectedXNestedNode, XReplyBacklink, build_tab_reply_index_filtered, project_x_nested_replies,
};
use crate::core::{XCore, XMessage, XScreenshotJob, XStreamItem, XTabSession};
use crate::model::post::{XNestedPath, XPost, XSubKey};
use crate::model::settings::XSettings;
use crate::model::timeline::XTrendItem;
use crate::{
    ConversationDisplayMode, ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XRoute,
};

/// Toolkit-free declarative page header & layout metadata projected once from [`XCore`] and
/// consumed identically by `XIcedView` and `XEguiView`.
pub struct XPageSpec {
    pub toolbar: ToolbarSpec<XMessage>,
    pub auth_recovery: Option<AuthRecoveryState>,
    pub display_mode: ConversationDisplayMode,
    pub is_catalog: bool,
}

/// Projects the declarative [`ToolbarSpec<XMessage>`] for any X route tab.
#[allow(clippy::too_many_arguments)]
pub fn build_x_toolbar_spec(
    core: &XCore,
    tab_id: TabId,
    route: &XRoute,
    tab_opt: Option<&XTabSession>,
    is_private: bool,
    compose_open: bool,
    timestamp_mode: TimestampDisplayMode,
) -> ToolbarSpec<XMessage> {
    let mode = tab_opt
        .map(XTabSession::display_mode)
        .unwrap_or(core.settings.default_conversation_mode);

    let mut tb = ToolbarSpec::new().title(format!("𝕏 {}", route.default_title()));
    if let Some(tab) = tab_opt {
        if let Some(th) = tab.thread() {
            let total_posts =
                th.ancestors.len() + usize::from(th.focal_post.is_some()) + th.replies.len();
            tb = tb.push_pill(format!("{total_posts} posts"));
        } else if let Some(tl) = tab.timeline() {
            if !tl.trends.is_empty() && tl.posts.is_empty() {
                tb = tb.push_pill(format!("{} trends", tl.trends.len()));
            } else {
                tb = tb.push_pill(format!("{} posts", tl.posts.len()));
            }
        }
        if let Some(refreshed_lbl) =
            scry_plugin_sdk::format_last_refreshed_pill(tab.last_refreshed_unix, timestamp_mode)
        {
            tb = tb.push_pill(refreshed_lbl);
        }
    }

    let manual_wave = tab_opt.map_or_else(
        RefreshWave::default,
        XTabSession::effective_manual_refresh_wave,
    );
    tb = tb.push_refresh(manual_wave, XMessage::RefreshTab(tab_id));

    match route {
        XRoute::ConversationThread { .. } => {
            tb = tb
                .push_right(ToolbarItem::ArchiveControls {
                    state: tab_opt.map(|t| t.archive_state).unwrap_or_default(),
                    is_private,
                    has_missing_media: tab_opt.is_some_and(XTabSession::has_missing_full_media),
                    on_toggle_archive: XMessage::TogglePinThread(tab_id),
                    on_archive_full: XMessage::ArchiveThreadFullMedia(tab_id),
                })
                .push_right_toggle(
                    Some(IconId::Sitemap),
                    "Nested",
                    mode == ConversationDisplayMode::ThreadedTree,
                    None,
                    if mode == ConversationDisplayMode::ThreadedTree {
                        XMessage::Noop
                    } else {
                        XMessage::ToggleConversationMode(tab_id)
                    },
                )
                .push_right_toggle(
                    Some(IconId::Clock),
                    "Flat",
                    mode == ConversationDisplayMode::FlatChronological,
                    None,
                    if mode == ConversationDisplayMode::FlatChronological {
                        XMessage::Noop
                    } else {
                        XMessage::ToggleConversationMode(tab_id)
                    },
                )
                .push_right_toggle(
                    Some(IconId::EyeSlash),
                    "Pre-OP",
                    core.settings.hide_posts_before_op,
                    None,
                    XMessage::ToggleHidePostsBeforeOp(!core.settings.hide_posts_before_op),
                );
        }
        XRoute::HomeTimeline { mode: hmode } => {
            tb = tb
                .push_right_toggle(
                    None,
                    "Following",
                    *hmode == HomeTimelineMode::Following,
                    None,
                    XMessage::SwitchHomeMode {
                        tab_id,
                        mode: HomeTimelineMode::Following,
                    },
                )
                .push_right_toggle(
                    None,
                    "For You",
                    *hmode == HomeTimelineMode::ForYou,
                    None,
                    XMessage::SwitchHomeMode {
                        tab_id,
                        mode: HomeTimelineMode::ForYou,
                    },
                );
        }
        XRoute::UserProfile { handle, tab: ptab } => {
            let draft = tab_opt
                .and_then(|t| t.live_search_draft.as_deref())
                .unwrap_or_default()
                .to_string();
            let placeholder = match crate::core::normalize_x_handle(handle) {
                Some(clean) => format!("Search @{clean}…"),
                None => "Search X…".to_string(),
            };
            tb = tb.push_right_search_input(
                crate::core::X_LIVE_SEARCH_INPUT_ID,
                placeholder,
                draft,
                move |q| XMessage::SetLiveSearchDraft { tab_id, query: q },
                XMessage::SubmitLiveSearch(tab_id),
            );
            for (t_val, lbl) in [
                (UserProfileTab::Posts, "Posts"),
                (UserProfileTab::Replies, "Replies"),
                (UserProfileTab::Media, "Media"),
            ] {
                tb = tb.push_right_toggle(
                    None,
                    lbl,
                    *ptab == t_val,
                    None,
                    XMessage::SwitchUserProfileTab { tab_id, tab: t_val },
                );
            }
        }
        XRoute::Search { query, tab: stab } => {
            let draft = tab_opt
                .and_then(|t| t.live_search_draft.as_deref())
                .unwrap_or(query.as_str())
                .to_string();
            tb = tb.push_right_search_input(
                crate::core::X_LIVE_SEARCH_INPUT_ID,
                "Search X…",
                draft,
                move |q| XMessage::SetLiveSearchDraft { tab_id, query: q },
                XMessage::SubmitLiveSearch(tab_id),
            );
            for (s_val, lbl) in [
                (SearchTab::Top, "Top"),
                (SearchTab::Latest, "Latest"),
                (SearchTab::Media, "Media"),
            ] {
                tb = tb.push_right_toggle(
                    None,
                    lbl,
                    *stab == s_val,
                    None,
                    XMessage::SwitchSearchTab { tab_id, tab: s_val },
                );
            }
        }
        XRoute::Trends { woeid, explore_tab } => {
            let draft = tab_opt
                .and_then(|t| t.live_search_draft.as_deref())
                .unwrap_or_default()
                .to_string();
            tb = tb.push_right_search_input(
                crate::core::X_LIVE_SEARCH_INPUT_ID,
                "Search X…",
                draft,
                move |q| XMessage::SetLiveSearchDraft { tab_id, query: q },
                XMessage::SubmitLiveSearch(tab_id),
            );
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
                tb = tb.push_right_toggle(
                    Some(IconId::Globe),
                    format!("Location: {loc_name}"),
                    tab_opt.is_some_and(|t| t.location_picker_open),
                    None,
                    XMessage::ToggleTrendLocationPicker(tab_id),
                );
            }
            tb = tb.push_right_toggle(
                Some(IconId::Thumbtack),
                "Regional",
                explore_tab.is_none(),
                None,
                XMessage::SwitchExploreCategory {
                    tab_id,
                    category: None,
                },
            );
            for cat in ExploreCategory::ALL {
                tb = tb.push_right_toggle(
                    None,
                    cat.label(),
                    *explore_tab == Some(cat),
                    None,
                    XMessage::SwitchExploreCategory {
                        tab_id,
                        category: Some(cat),
                    },
                );
            }
        }
        XRoute::Bookmarks | XRoute::List { .. } => {}
    }

    if route.supports_catalog_view() {
        let is_cat = tab_opt.is_some_and(|t| {
            t.effective_listing_view_mode(route, &core.settings) == ListingViewMode::Catalog
        });
        tb = tb.push_right_toggle(
            Some(IconId::WindowRestore),
            "Catalog",
            is_cat,
            None,
            XMessage::ToggleListingViewMode(tab_id),
        );
    }

    if !matches!(route, XRoute::Trends { explore_tab: None, .. }) {
        let hr = tab_opt.is_some_and(XTabSession::hide_reposts);
        let mo = tab_opt.is_some_and(XTabSession::media_only);
        tb = tb
            .push_right_toggle(
                Some(IconId::Retweet),
                "Hide Reposts",
                hr,
                None,
                XMessage::ToggleHideReposts(tab_id),
            )
            .push_right_toggle(
                Some(IconId::Image),
                "Media Only",
                mo,
                None,
                XMessage::ToggleMediaOnly(tab_id),
            );
    }

    if tab_opt.is_some_and(XTabSession::has_more_focal_posts) {
        let loading_more =
            tab_opt.is_some_and(|t| t.loading_more || !t.expanding_cursors.is_empty());
        tb = tb.push_right_toggle(
            Some(if loading_more {
                IconId::Spinner
            } else {
                IconId::Download
            }),
            if loading_more { "More…" } else { "More" },
            loading_more,
            None,
            XMessage::LoadMoreFocal(tab_id),
        );
    }

    if let Some(tab) = tab_opt
        && (tab.stream.selected_count() > 0 || tab.stream.is_selected_only())
    {
        let sel_n = tab.stream.selected_count();
        tb = tb
            .push_right_toggle(
                Some(IconId::Check),
                format!("Selected ({sel_n})"),
                tab.stream.is_selected_only(),
                None,
                XMessage::ToggleSelectedOnly(tab_id),
            )
            .push_right_button(
                Some(IconId::Xmark),
                "Clear",
                XMessage::ClearPostSelection(tab_id),
            );
    }

    let auto_on = tab_opt.is_some_and(|t| t.auto_refresh);
    tb = tb
        .push_right_toggle(
            Some(IconId::RotateRight),
            "Auto",
            auto_on,
            None,
            XMessage::ToggleAutoRefresh(tab_id),
        )
        .push_right_toggle(
            Some(IconId::Pen),
            "Compose",
            compose_open,
            None,
            XMessage::ToggleComposerPanel,
        );

    tb
}

/// Projects an [`XPageSpec`] (declarative toolbar, auth recovery, display mode, and catalog flag)
/// once from [`XCore`] for both Iced and Egui adapters.
#[allow(clippy::too_many_arguments)]
pub fn project_x_page_spec(
    core: &XCore,
    tab_id: TabId,
    route: &XRoute,
    tab_opt: Option<&XTabSession>,
    is_private: bool,
    compose_open: bool,
    timestamp_mode: TimestampDisplayMode,
) -> XPageSpec {
    let toolbar = build_x_toolbar_spec(
        core,
        tab_id,
        route,
        tab_opt,
        is_private,
        compose_open,
        timestamp_mode,
    );
    let display_mode = tab_opt
        .map(XTabSession::display_mode)
        .unwrap_or(core.settings.default_conversation_mode);
    let is_catalog = tab_opt.is_some_and(|t| {
        t.effective_listing_view_mode(route, &core.settings) == ListingViewMode::Catalog
    });
    XPageSpec {
        toolbar,
        auth_recovery: tab_opt.and_then(|t| t.auth_recovery.clone()),
        display_mode,
        is_catalog,
    }
}

/// Projects the declarative [`ToolbarSpec<XMessage>`] for an X `PluginMerged` container tab,
/// shared identically by `XIcedView::view_container` and `XEguiView::ui_container`.
pub fn build_x_container_toolbar_spec(
    container_id: TabId,
    descendant_count: usize,
    tab_opt: Option<&XTabSession>,
    compose_open: bool,
) -> ToolbarSpec<XMessage> {
    let mut tb = ToolbarSpec::new().title(format!("𝕏 Merged Stream ({descendant_count} tabs)"));
    if let Some(tab) = tab_opt
        && let Some(tl) = tab.timeline()
    {
        tb = tb.push_pill(format!("{} posts", tl.posts.len()));
    }
    let manual_wave = tab_opt.map_or_else(
        RefreshWave::default,
        XTabSession::effective_manual_refresh_wave,
    );
    let bg_wave = tab_opt.map_or_else(
        RefreshWave::default,
        XTabSession::effective_background_refresh_wave,
    );
    let hr = tab_opt.is_some_and(XTabSession::hide_reposts);
    let mo = tab_opt.is_some_and(XTabSession::media_only);
    tb = tb
        .push_refresh(manual_wave, XMessage::RefreshTab(container_id))
        .push_right_toggle(
            Some(IconId::Retweet),
            "Hide Reposts",
            hr,
            None,
            XMessage::ToggleHideReposts(container_id),
        )
        .push_right_toggle(
            Some(IconId::Image),
            "Media Only",
            mo,
            None,
            XMessage::ToggleMediaOnly(container_id),
        );
    if let Some(tab) = tab_opt
        && (tab.stream.selected_count() > 0 || tab.stream.is_selected_only())
    {
        let sel_n = tab.stream.selected_count();
        tb = tb
            .push_right_toggle(
                Some(IconId::Check),
                format!("Selected ({sel_n})"),
                tab.stream.is_selected_only(),
                None,
                XMessage::ToggleSelectedOnly(container_id),
            )
            .push_right_button(
                Some(IconId::Xmark),
                "Clear",
                XMessage::ClearPostSelection(container_id),
            );
    }
    let auto_active = tab_opt.is_some_and(|t| t.auto_refresh) || bg_wave.is_active();
    tb.push_right_toggle(
        Some(IconId::RotateRight),
        bg_wave.auto_button_label("Auto"),
        auto_active,
        None,
        XMessage::ToggleAutoRefresh(container_id),
    )
    .push_right_toggle(
        Some(IconId::Pen),
        "Compose",
        compose_open,
        None,
        XMessage::ToggleComposerPanel,
    )
}

/// Projects an [`XTrendItem`] into a toolkit-free [`StreamCardSpec<XMessage>`] rendered identically
/// by `StandardIcedView` and `StandardEguiView`.
#[allow(clippy::too_many_arguments)]
pub fn project_x_trend_stream_card(
    tab_id: TabId,
    item_key: u64,
    trend: &XTrendItem,
    is_focused: bool,
    is_selected: bool,
    is_matched: bool,
    width_mode: CardWidthMode,
    max_width_px: u32,
    for_screenshot: bool,
) -> StreamCardSpec<XMessage> {
    let mut header_chips = Vec::with_capacity(2);
    header_chips.push(StreamChipSpec {
        text: format!("#{}", trend.rank),
        tone: StreamTone::Muted,
        ..Default::default()
    });
    if let Some(vol) = trend.tweet_volume {
        header_chips.push(StreamChipSpec {
            text: format!("{} posts", format_compact_count(vol)),
            tone: StreamTone::Secondary,
            is_pill: true,
            ..Default::default()
        });
    }
    let sub_headers = trend
        .domain_context
        .as_ref()
        .map(|s| vec![StreamSubHeaderSpec::plain(s.clone())])
        .unwrap_or_default();

    StreamCardSpec {
        key: format!("x:trend:{item_key}"),
        item_key,
        header_chips,
        sub_headers,
        title: Some((trend.name.clone(), None)),
        is_focused: !for_screenshot && is_focused,
        is_selected: !for_screenshot && is_selected,
        is_matched: !for_screenshot && is_matched,
        on_toggle_select: (!for_screenshot).then_some(XMessage::TogglePostSelection {
            tab_id,
            status_id: item_key,
        }),
        on_click: (!for_screenshot).then(|| XMessage::ActivateTrend {
            tab_id,
            query: trend.query.clone(),
        }),
        width_mode,
        max_width_px,
        padding_override: Some(card_padding_for_depth(0)),
        ..Default::default()
    }
}

fn tokenize_x_body_spans_static(text: &str) -> Vec<RichTextSpan<()>> {
    if text.is_empty() {
        return Vec::new();
    }
    scry_core::tokenize_entities(
        text,
        scry_core::EntityTokenizeOptions {
            urls: true,
            mentions: true,
            hashtags: true,
        },
    )
    .into_iter()
    .map(|tok| match tok {
        scry_core::RawEntityToken::Text(s) => RichTextSpan::plain(s),
        scry_core::RawEntityToken::Url { text: s, .. }
        | scry_core::RawEntityToken::Mention { text: s, .. }
        | scry_core::RawEntityToken::Hashtag { text: s, .. } => {
            RichTextSpan::styled(s, RichTextStyle::Accent).with_underline(true)
        }
    })
    .collect()
}

/// Projects an [`XPost`] into a static read-only [`StreamCardSpec<()>`] used for both
/// [`StandardScreenshotJob`] offscreen captures and [`StreamCardSpec::to_quote_hover_preview_card`].
///
/// When `nested_media_key` is `Some((root_id, path))`, per-tile media expansion and sensitive
/// reveal states are queried under `(root_id, XSubKey::NestedPost { path, media_tile })` instead
/// of `(post.status_id, XSubKey::MediaTile(ti))`.
#[allow(clippy::too_many_arguments)]
pub fn project_x_post_stream_card_static(
    post: &XPost,
    depth: u8,
    is_focal: bool,
    is_ancestor: bool,
    tab: Option<&XTabSession>,
    settings: Option<&XSettings>,
    own_author_ids: Option<&HashSet<String>>,
    nested_media_key: Option<(u64, XNestedPath)>,
    thumb_override: Option<&scry_core::MediaKey>,
    timestamp_mode: TimestampDisplayMode,
) -> StreamCardSpec<()> {
    let mut header_chips = Vec::with_capacity(6);
    let author_name = if !post.author.name.trim().is_empty() {
        post.author.name.clone()
    } else if !post.author.handle.trim().is_empty() {
        format!("@{}", post.author.handle)
    } else {
        "Unknown".to_string()
    };
    header_chips.push(StreamChipSpec {
        text: author_name,
        tone: StreamTone::Primary,
        bold: true,
        ..Default::default()
    });
    if !post.author.handle.trim().is_empty() {
        header_chips.push(StreamChipSpec {
            text: format!("@{}", post.author.handle),
            tone: StreamTone::Secondary,
            ..Default::default()
        });
    }
    if post.author.verified {
        header_chips.push(StreamChipSpec {
            icon: Some(IconId::Check),
            tone: StreamTone::Accent,
            ..Default::default()
        });
    }
    if post.author.protected {
        header_chips.push(StreamChipSpec {
            icon: Some(IconId::Lock),
            tone: StreamTone::Muted,
            ..Default::default()
        });
    }
    if own_author_ids
        .is_some_and(|ids| !post.author.rest_id.is_empty() && ids.contains(&post.author.rest_id))
    {
        header_chips.push(StreamChipSpec {
            text: "(You)".to_string(),
            tone: StreamTone::Success,
            bold: true,
            is_pill: true,
            pill_tone: Some(StreamTone::Success),
            ..Default::default()
        });
    }
    if post.created_at_unix > 0 {
        let ts = scry_plugin_sdk::format_post_timestamp(
            post.created_at_unix,
            timestamp_mode,
            Some(&post.created_at_display),
        );
        if !ts.is_empty() {
            header_chips.push(StreamChipSpec {
                text: ts,
                tone: StreamTone::Muted,
                ..Default::default()
            });
        }
    }
    if is_focal {
        header_chips.push(StreamChipSpec {
            text: "Focal Post".to_string(),
            tone: StreamTone::Accent,
            is_pill: true,
            pill_tone: Some(StreamTone::Accent),
            ..Default::default()
        });
    } else if is_ancestor {
        header_chips.push(StreamChipSpec {
            text: "Ancestor".to_string(),
            tone: StreamTone::Muted,
            is_pill: true,
            pill_tone: Some(StreamTone::Muted),
            ..Default::default()
        });
    }
    if post.is_note_tweet {
        header_chips.push(StreamChipSpec {
            text: "Long-Form".to_string(),
            tone: StreamTone::Accent,
            is_pill: true,
            pill_tone: Some(StreamTone::Accent),
            ..Default::default()
        });
    }
    if post.deleted {
        header_chips.push(StreamChipSpec {
            text: "Deleted".to_string(),
            tone: StreamTone::Danger,
            is_pill: true,
            pill_tone: Some(StreamTone::Danger),
            ..Default::default()
        });
    }

    let mut sub_headers = Vec::new();
    if let Some(ref reposter) = post.reposted_by {
        let name = reposter.name.trim();
        let handle = reposter.handle.trim();
        let who = match (!name.is_empty(), !handle.is_empty()) {
            (true, true) => format!("{name} @{handle}"),
            (true, false) => name.to_string(),
            (false, true) => format!("@{handle}"),
            (false, false) => "Unknown".to_string(),
        };
        sub_headers.push(StreamSubHeaderSpec {
            icon: Some(IconId::Retweet),
            text: format!("Reposted by {who}"),
            tone: StreamTone::Secondary,
            ..Default::default()
        });
    }
    if let Some(ref handle) = post.in_reply_to_handle
        && !handle.trim().is_empty()
    {
        sub_headers.push(StreamSubHeaderSpec {
            text: format!("Replying to @{handle}"),
            tone: StreamTone::Muted,
            ..Default::default()
        });
    }

    let body_spans = tokenize_x_body_spans_static(&post.text);

    let poll = post.poll.as_ref().and_then(|pl| {
        if pl.options.is_empty() {
            return None;
        }
        let total = pl.total_votes();
        let options = pl
            .options
            .iter()
            .map(|opt| format_poll_option_line(&opt.label, opt.votes, total))
            .collect();
        let summary = if pl.counts_are_final {
            format!("Final results · {} votes", format_compact_count(total))
        } else {
            format!("Poll · {} votes", format_compact_count(total))
        };
        Some(StreamPollSpec { options, summary })
    });

    let media_grid = if let Some(override_thumb) = thumb_override {
        Some(StreamMediaGridSpec {
            tiles: vec![StreamMediaTileSpec {
                thumbnail: Some(override_thumb.clone()),
                full_media: Some(override_thumb.clone()),
                ..Default::default()
            }],
            ..Default::default()
        })
    } else if !post.media.is_empty() {
        let mut grid_exp = MediaExpansionMode::Thumbnail;
        let blur_enabled = post.possibly_sensitive && settings.is_none_or(|s| s.blur_sensitive_media);
        let tiles: Vec<StreamMediaTileSpec<()>> = post
            .media
            .iter()
            .enumerate()
            .take(MAX_CARD_MEDIA_GRID_TILES)
            .map(|(idx, att)| {
                let ti = idx.min(u8::MAX as usize) as u8;
                let (media_item_key, media_sub_key) = match nested_media_key {
                    Some((root_id, path)) => (
                        scry_core::clamp_stream_item_key(root_id),
                        XSubKey::NestedPost {
                            path,
                            media_tile: Some(ti),
                        },
                    ),
                    None => (
                        scry_core::clamp_stream_item_key(post.status_id),
                        XSubKey::MediaTile(ti),
                    ),
                };
                let exp = tab.map_or(MediaExpansionMode::Thumbnail, |t| {
                    t.stream
                        .media_expansion_mode(media_item_key, Some(&media_sub_key))
                });
                if exp != MediaExpansionMode::Thumbnail && grid_exp == MediaExpansionMode::Thumbnail
                {
                    grid_exp = exp;
                }
                let tile_blurred = blur_enabled
                    && tab.is_none_or(|t| {
                        !t.stream
                            .is_sensitive_revealed(media_item_key, Some(&media_sub_key))
                    });
                let thumb = tab
                    .and_then(|t| t.media_thumbs.get(&att.media_id).cloned())
                    .or_else(|| att.thumb_key.clone());
                let full = tab
                    .and_then(|t| {
                        t.media_origs
                            .get(&att.media_id)
                            .filter(|k| is_renderable_inline_orig_key(k))
                            .cloned()
                    })
                    .or_else(|| {
                        att.full_key
                            .as_ref()
                            .filter(|k| is_renderable_inline_orig_key(k))
                            .cloned()
                    })
                    .or_else(|| thumb.clone());
                let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                StreamMediaTileSpec {
                    attachment_idx: idx,
                    thumbnail: thumb,
                    full_media: full,
                    thumbnail_dims: dims,
                    natural_dims: dims,
                    kind: attachment_tile_kind(att),
                    expansion_mode: Some(exp),
                    sensitive_blurred: tile_blurred,
                    ..Default::default()
                }
            })
            .collect();
        let all_tiles_blurred = !tiles.is_empty() && tiles.iter().all(|t| t.sensitive_blurred);
        Some(StreamMediaGridSpec {
            tiles,
            expansion_mode: grid_exp,
            sensitive_blurred: all_tiles_blurred,
            max_expanded_height: 480.0,
            ..Default::default()
        })
    } else {
        None
    };

    let callout = if settings.is_none_or(|s| s.show_community_notes) {
        post.community_note.as_ref().map(|note| {
            let title = if note.subtitle.trim().is_empty() {
                "Readers added context".to_string()
            } else {
                note.subtitle.clone()
            };
            StreamCalloutSpec {
                icon: Some(IconId::NoteSticky),
                title,
                body_spans: tokenize_x_body_spans_static(&note.text),
            }
        })
    } else {
        None
    };

    let quoted_card = post.quoted_post.as_ref().map(|q| {
        let q_author = if !q.author.name.trim().is_empty() {
            format!("{} @{}", q.author.name, q.author.handle)
        } else {
            format!("@{}", q.author.handle)
        };
        let q_ts = if q.created_at_unix > 0 {
            scry_plugin_sdk::format_post_timestamp(
                q.created_at_unix,
                timestamp_mode,
                Some(&q.created_at_display),
            )
        } else {
            String::new()
        };
        let q_blur = q.possibly_sensitive && settings.is_none_or(|s| s.blur_sensitive_media);
        let media_tiles = q
            .media
            .iter()
            .take(MAX_CARD_MEDIA_GRID_TILES)
            .map(|att| StreamQuotedMediaTileSpec {
                thumbnail: tab
                    .and_then(|t| t.media_thumbs.get(&att.media_id).cloned())
                    .or_else(|| att.thumb_key.clone()),
                is_video: matches!(
                    att.kind,
                    crate::model::post::XMediaKind::Video | crate::model::post::XMediaKind::Gif
                ),
                sensitive_blurred: q_blur,
            })
            .collect();
        Box::new(StreamQuotedCardSpec {
            author_label: q_author,
            timestamp_label: q_ts,
            body_spans: tokenize_x_body_spans_static(&q.text),
            meta_label: None,
            media_tiles,
            on_click: None,
        })
    });

    let mut footer_pills = Vec::with_capacity(4);
    if post.reply_count > 0 {
        footer_pills.push(StreamFooterPillSpec {
            icon: Some(IconId::Comment),
            label: format_compact_count(post.reply_count),
            tone: StreamTone::Muted,
            ghost: true,
            show_in_screenshot: true,
            ..Default::default()
        });
    }
    if post.repost_count > 0 {
        footer_pills.push(StreamFooterPillSpec {
            icon: Some(IconId::Retweet),
            label: format_compact_count(post.repost_count),
            tone: StreamTone::Muted,
            ghost: true,
            show_in_screenshot: true,
            ..Default::default()
        });
    }
    if post.like_count > 0 {
        footer_pills.push(StreamFooterPillSpec {
            icon: Some(IconId::Heart),
            label: format_compact_count(post.like_count),
            tone: StreamTone::Muted,
            ghost: true,
            show_in_screenshot: true,
            ..Default::default()
        });
    }
    if let Some(views) = post.view_count
        && views > 0
    {
        footer_pills.push(StreamFooterPillSpec {
            icon: Some(IconId::ChartColumn),
            label: format_compact_count(views),
            tone: StreamTone::Muted,
            ghost: true,
            show_in_screenshot: true,
            ..Default::default()
        });
    }

    let width_mode = settings.map_or(CardWidthMode::Tight, |s| s.card_width_mode);
    let max_width_px = settings.map_or(820, |s| s.max_card_width);

    StreamCardSpec {
        key: format!("x:{}", post.status_id),
        item_key: post.status_id,
        header_chips,
        sub_headers,
        body_spans,
        poll,
        media_grid,
        callout,
        quoted_card,
        footer_pills,
        raw_depth: u16::from(depth),
        is_op: is_focal,
        border_tone: is_focal.then_some((StreamTone::Accent, 2.0)),
        width_mode,
        max_width_px,
        padding_override: Some(card_padding_for_depth(depth)),
        hover_target_key: Some(format!("x:{}", post.status_id)),
        ..Default::default()
    }
}

/// Converts an [`XScreenshotJob`] into a canonical [`StandardScreenshotJob`] renderable
/// identically by every frontend's standard offscreen screenshot renderer.
pub fn project_x_screenshot_job(job: &XScreenshotJob) -> StandardScreenshotJob {
    fn attach_reply_pills(
        card: &mut StreamCardSpec<()>,
        tab: &XTabSession,
        parent_path: XNestedPath,
        backlinks: &[XReplyBacklink],
    ) {
        if backlinks.is_empty() {
            return;
        }
        let immediate_parent_sid = parent_path.immediate_parent_id();
        card.pills_row_label = Some("Replies:".to_string());
        card.pills_row = backlinks
            .iter()
            .map(|bl| {
                let is_open = tab.is_nested_open(parent_path, bl.status_id);
                let is_parent_ref = immediate_parent_sid == Some(bl.status_id);
                let icon = if bl.is_quote { "❝" } else { "↪" };
                StreamFooterPillSpec {
                    label: format!("{icon} @{}", bl.author_handle),
                    tone: if is_open || is_parent_ref {
                        StreamTone::Accent
                    } else {
                        StreamTone::Secondary
                    },
                    active_tone: is_open.then_some(StreamTone::Accent),
                    is_parent_ref,
                    show_in_screenshot: true,
                    ..Default::default()
                }
            })
            .collect();
    }

    fn push_nested_nodes(
        root_id: u64,
        nodes: &[ProjectedXNestedNode],
        base_depth: u8,
        job: &XScreenshotJob,
        out: &mut Vec<StreamCardSpec<()>>,
    ) {
        for node in nodes {
            let d = base_depth.saturating_add(1);
            if let Some(ref post) = node.post {
                let mut card = project_x_post_stream_card_static(
                    post,
                    d,
                    false,
                    false,
                    Some(&job.tab_state),
                    Some(&job.settings),
                    Some(&job.own_author_ids),
                    Some((root_id, node.path)),
                    None,
                    job.timestamp_display_mode,
                );
                attach_reply_pills(&mut card, &job.tab_state, node.path, &node.backlinks);
                out.push(card);
                push_nested_nodes(root_id, &node.children, d, job, out);
            }
        }
    }

    let (by_id, backlinks_map) =
        build_tab_reply_index_filtered(&job.tab_state, job.settings.hide_posts_before_op);
    let mut cards: Vec<StreamCardSpec<()>> = Vec::with_capacity(job.captured_items.len());
    for item in &job.captured_items {
        match item {
            XStreamItem::Trend { trend } => {
                cards.push(
                    project_x_trend_stream_card(
                        job.tab_id,
                        item.stream_key(),
                        trend,
                        false,
                        false,
                        false,
                        job.settings.card_width_mode,
                        job.settings.max_card_width,
                        true,
                    )
                    .into_unit(),
                );
            }
            XStreamItem::CollapsedFilterStub {
                post,
                matched_rule_label,
                depth,
            } => {
                cards.push(StreamCardSpec {
                    key: format!("x:stub:{}", post.status_id),
                    item_key: post.status_id,
                    raw_depth: u16::from(*depth),
                    is_filtered_stub: true,
                    filtered_stub_label: Some(format!("post by @{}", post.author.handle)),
                    filtered_stub_reason: Some(matched_rule_label.clone()),
                    width_mode: job.settings.card_width_mode,
                    max_width_px: job.settings.max_card_width,
                    padding_override: Some(card_padding_for_depth(*depth)),
                    ..Default::default()
                });
            }
            XStreamItem::Post {
                post,
                depth,
                is_focal,
                is_ancestor,
            } => {
                let mut card = project_x_post_stream_card_static(
                    post,
                    *depth,
                    *is_focal,
                    *is_ancestor,
                    Some(&job.tab_state),
                    Some(&job.settings),
                    Some(&job.own_author_ids),
                    None,
                    None,
                    job.timestamp_display_mode,
                );
                if let Some(backlinks) = backlinks_map.get(&post.status_id) {
                    attach_reply_pills(
                        &mut card,
                        &job.tab_state,
                        XNestedPath::root(post.status_id),
                        backlinks,
                    );
                }
                cards.push(card);
                let nested = project_x_nested_replies(
                    &job.tab_state,
                    post.status_id,
                    &by_id,
                    &backlinks_map,
                );
                push_nested_nodes(post.status_id, &nested, *depth, job, &mut cards);
            }
            _ => {}
        }
    }
    StandardScreenshotJob {
        plugin_prefix: "x",
        cards,
        max_visual_depth: DEFAULT_MAX_INLINE_REPLY_DEPTH as u16,
        width_mode: job.settings.card_width_mode,
        max_card_width: job.settings.max_card_width as f32,
        render_width: job.render_width.max(240.0),
        font_scale: job.font_scale.clamp(0.5, 3.0),
        crop_to_content_width: job.crop_to_content_width,
        effective_theme: job.effective_theme.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x_page_spec_projects_route_specific_toolbar_controls() {
        let core = XCore::new();
        let tab = XTabSession::default();
        let home = project_x_page_spec(
            &core,
            1,
            &XRoute::HomeTimeline {
                mode: HomeTimelineMode::Following,
            },
            Some(&tab),
            false,
            false,
            TimestampDisplayMode::Relative,
        );
        assert!(home.toolbar.title.is_some());
        assert!(!home.toolbar.right.is_empty());

        let thread = project_x_page_spec(
            &core,
            2,
            &XRoute::ConversationThread {
                author_hint: Some("alice".to_string()),
                status_id: 42,
            },
            Some(&tab),
            false,
            true,
            TimestampDisplayMode::Relative,
        );
        assert!(thread
            .toolbar
            .right
            .iter()
            .any(|it| matches!(it, ToolbarItem::ArchiveControls { .. })));
    }

    #[test]
    fn x_container_toolbar_trend_and_screenshot_projection_preserve_fidelity() {
        let mut tab = XTabSession::default();
        let tb = build_x_container_toolbar_spec(7, 3, Some(&tab), true);
        assert!(tb.title.as_ref().is_some_and(|(_, t)| t.contains("3 tabs")));
        assert!(!tb.right.is_empty());

        let trend = XTrendItem {
            rank: 1,
            name: "#rustlang".to_string(),
            query: "#rustlang".to_string(),
            tweet_volume: Some(12_300),
            domain_context: Some("Technology".to_string()),
        };
        let tcard = project_x_trend_stream_card(
            7,
            99,
            &trend,
            true,
            true,
            false,
            CardWidthMode::Tight,
            820,
            false,
        );
        assert!(tcard.on_click.is_some());
        assert!(tcard.on_toggle_select.is_some());
        assert_eq!(tcard.padding_override, Some(card_padding_for_depth(0)));
        assert_eq!(tcard.sub_headers.len(), 1);

        let post = XPost {
            status_id: 100,
            author: crate::model::post::XAuthor {
                rest_id: "own_42".to_string(),
                name: "Ferris".to_string(),
                handle: "ferris".to_string(),
                ..Default::default()
            },
            text: "Hello #rust".to_string(),
            possibly_sensitive: true,
            media: vec![crate::model::post::XMediaAttachment {
                media_id: "m1".to_string(),
                kind: crate::model::post::XMediaKind::Video,
                thumb_url: String::new(),
                full_urls: Vec::new(),
                video_mp4_url: Some("https://video.twimg.com/v.mp4".to_string()),
                alt_text: None,
                width: Some(0),
                height: Some(0),
                thumb_key: Some(scry_core::MediaKey::ephemeral("thumb_1")),
                full_key: Some(scry_core::MediaKey::Disk(std::path::PathBuf::from(
                    "/tmp/clip.mp4",
                ))),
            }],
            ..Default::default()
        };
        tab.stream
            .reveal_sensitive_media(100, Some(XSubKey::MediaTile(0)));

        let own: HashSet<String> = ["own_42".to_string()].into_iter().collect();
        let scard = project_x_post_stream_card_static(
            &post,
            0,
            true,
            false,
            Some(&tab),
            None,
            Some(&own),
            None,
            None,
            TimestampDisplayMode::SystemTime,
        );
        assert!(
            scard.header_chips.iter().any(|c| c.text == "(You)"),
            "(You) badge must be preserved in static/screenshot X post projection"
        );
        let grid = scard.media_grid.as_ref().expect("media grid");
        assert!(
            !grid.tile_sensitive_blurred(&grid.tiles[0]),
            "per-tile sensitive reveal must clear blur in screenshots"
        );
        assert_eq!(
            grid.tiles[0].full_media,
            Some(scry_core::MediaKey::ephemeral("thumb_1")),
            ".mp4 full_key must fall back to thumbnail"
        );
        assert_eq!(
            grid.tiles[0].natural_dims, None,
            "zero dimensions must be filtered out"
        );
    }

    #[test]
    fn test_x_screenshot_job_preserves_community_note_quoted_media_repost_replies_and_stubs() {
        let mut tab = XTabSession::default();
        let reply = XPost {
            status_id: 201,
            in_reply_to_status_id: Some(200),
            author: crate::model::post::XAuthor {
                name: "Bob".to_string(),
                handle: "bob".to_string(),
                ..Default::default()
            },
            text: "Nice!".to_string(),
            ..Default::default()
        };
        let post = XPost {
            status_id: 200,
            author: crate::model::post::XAuthor {
                name: "Alice".to_string(),
                handle: "alice".to_string(),
                ..Default::default()
            },
            reposted_by: Some(crate::model::post::XAuthor {
                name: "Carol".to_string(),
                handle: "carol".to_string(),
                ..Default::default()
            }),
            community_note: Some(crate::model::post::XCommunityNote {
                subtitle: "Readers added context".to_string(),
                text: "Verified context note.".to_string(),
            }),
            quoted_post: Some(Box::new(XPost {
                status_id: 199,
                author: crate::model::post::XAuthor {
                    name: "Dave".to_string(),
                    handle: "dave".to_string(),
                    ..Default::default()
                },
                text: "Quoted post".to_string(),
                media: vec![crate::model::post::XMediaAttachment {
                    media_id: "qm1".to_string(),
                    kind: crate::model::post::XMediaKind::Video,
                    thumb_url: String::new(),
                    full_urls: Vec::new(),
                    video_mp4_url: None,
                    alt_text: None,
                    width: Some(640),
                    height: Some(360),
                    thumb_key: Some(scry_core::MediaKey::ephemeral("qthumb_1")),
                    full_key: None,
                }],
                ..Default::default()
            })),
            text: "Main post".to_string(),
            ..Default::default()
        };
        tab.thread = Some(crate::model::post::ConversationThreadData {
            focal_status_id: 200,
            ancestors: Vec::new(),
            focal_post: Some(post.clone()),
            replies: vec![(reply, 0)],
            reply_cursors: Vec::new(),
            bottom_cursor: None,
        });
        let stub_post = XPost {
            status_id: 202,
            author: crate::model::post::XAuthor {
                handle: "filtered".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let job = XScreenshotJob {
            tab_id: 1,
            tab_state: tab,
            captured_items: vec![
                XStreamItem::Post {
                    post: Box::new(post),
                    depth: 0,
                    is_focal: true,
                    is_ancestor: false,
                },
                XStreamItem::CollapsedFilterStub {
                    post: Box::new(stub_post),
                    matched_rule_label: "Muted keyword".to_string(),
                    depth: 0,
                },
            ],
            settings: XSettings::default(),
            own_author_ids: HashSet::new(),
            is_private: false,
            render_width: 960.0,
            render_height: 720.0,
            font_scale: 1.25,
            timestamp_display_mode: TimestampDisplayMode::Relative,
            crop_to_content_width: true,
            effective_theme: scry_core::CustomColors::default(),
        };

        let std_job = project_x_screenshot_job(&job);
        assert_eq!(std_job.cards.len(), 2);
        let c0 = &std_job.cards[0];
        assert!(
            c0.sub_headers
                .iter()
                .any(|s| s.text == "Reposted by Carol @carol" && s.tone == StreamTone::Secondary),
            "repost attribution must include name + @handle in Secondary tone"
        );
        let note = c0.callout.as_ref().expect("community note callout");
        assert_eq!(note.title, "Readers added context");
        let q = c0.quoted_card.as_ref().expect("quoted card");
        assert_eq!(q.media_tiles.len(), 1);
        assert!(q.media_tiles[0].is_video);
        assert!(c0.has_any_media());
        assert_eq!(c0.pills_row_label.as_deref(), Some("Replies:"));
        assert_eq!(c0.pills_row.len(), 1);
        assert!(c0.pills_row[0].label.contains("@bob"));

        let c1 = &std_job.cards[1];
        assert!(c1.is_filtered_stub);
        assert_eq!(c1.filtered_stub_reason.as_deref(), Some("Muted keyword"));
    }
}
