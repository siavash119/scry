//! Toolkit-free [`XPageSpec`] and declarative [`ToolbarSpec<XMessage>`] projection for `XPlugin`.
//!
//! Eliminates duplicated Iced/Egui toolbar assembly across all X route kinds (`ConversationThread`,
//! `HomeTimeline`, `UserProfile`, `Search`, `Trends`, `Bookmarks`, `List`) while keeping X's
//! bespoke composer, poll widget, quoted-post card, and trend-location picker plugin-owned.

use scry_core::{
    AuthRecoveryState, IconId, ListingViewMode, RefreshWave, TabId, TimestampDisplayMode,
    ToolbarItem, ToolbarSpec,
};

use crate::core::{XCore, XMessage, XTabSession};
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
        XRoute::UserProfile { tab: ptab, .. } => {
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
        XRoute::Search { tab: stab, .. } => {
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
}
