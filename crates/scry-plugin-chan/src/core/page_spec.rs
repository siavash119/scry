//! Toolkit-free declarative [`ToolbarSpec<Message>`] and [`StreamPageSpec<Message>`]
//! projections for `scry-plugin-chan` Phase 1 (Route Toolbars + `Catalog` view).
//!
//! Consumed identically by both `scry-iced` (`gui/`) and `scry-egui` (`egui_view/`), collapsing
//! duplicated catalog grid and route toolbar chrome onto `StandardPluginView` and
//! `view_toolbar_spec` / `ui_toolbar_spec`.

use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

use scry_core::{
    CardLayoutSettings, CatalogTileSpec, CookieImportSource, CookieImportSourceOption, IconId,
    StreamCatalogTileItem, StreamEmptyActionSpec, StreamPageBody, StreamPageSpec, TabId,
    TimestampDisplayMode, ToolbarBadgeTone, ToolbarItem, ToolbarSpec,
};
use scry_plugin_sdk::format_last_refreshed_pill;

use crate::core::message::{BoardMessage, CatalogMessage, Message, PostStreamMessage};
use crate::core::{ChanCore, TabSession};
use crate::model::api::BoardSpec;
use crate::model::api::catalog::CatalogThread;
use crate::model::repository::ChanRepository;
use crate::model::session::{CatalogSort, ThreadViewMode};

/// Variant selector for [`project_post_stream_toolbar`] (`Thread` vs `Container`).
pub enum ChanPostStreamToolbarVariant<'a> {
    Thread {
        board_code: &'a str,
        thread_no: u64,
        auto_update: bool,
        auto_update_secs: u64,
        unread_count: usize,
        is_dead: bool,
    },
    Container {
        container_title: &'a str,
        child_thread_count: usize,
    },
}

/// Input parameters for [`project_post_stream_toolbar`].
pub struct ChanPostStreamToolbarInput<'a> {
    pub tab_id: TabId,
    pub variant: ChanPostStreamToolbarVariant<'a>,
    pub total_posts: usize,
    pub total_images: usize,
    pub you_reply_count: usize,
    pub is_private: bool,
    pub supports_posting: bool,
}

/// Input context for [`project_catalog_page`] and [`prepare_chan_catalog_view`].
pub struct ChanCatalogPageInput<'a> {
    pub tab_id: TabId,
    pub board_code: &'a str,
    pub is_private: bool,
    pub supports_posting: bool,
    pub timestamp_display_mode: TimestampDisplayMode,
    pub search_highlight_enabled: bool,
}

/// Prepared toolkit-agnostic catalog page projection plus shared `CardLayoutSettings` and
/// `AuthRecoveryBanner` wiring consumed identically by `ChanIcedView` and `ChanEguiView`.
pub struct PreparedChanCatalogView {
    pub page: StreamPageSpec<Message>,
    pub layout_settings: CardLayoutSettings,
    pub auth_domain: String,
    pub auth_url: String,
    pub cookie_source: Option<(CookieImportSource, Vec<CookieImportSourceOption>)>,
}

/// Projects the declarative [`ToolbarSpec<Message>`] for `ChanRoute::Catalog`.
pub fn project_catalog_toolbar(
    tab_id: TabId,
    board_code: &str,
    total_count: usize,
    session: &TabSession,
    timestamp_display_mode: TimestampDisplayMode,
    supports_posting: bool,
) -> ToolbarSpec<Message> {
    let active_sort = session.catalog_sort();
    let mut tb = ToolbarSpec::new()
        .title(format!("/{board_code}/ - Catalog"))
        .push_pill(format!("{total_count} threads"));
    if let Some(refreshed_lbl) =
        format_last_refreshed_pill(session.last_refreshed_unix(), timestamp_display_mode)
    {
        tb = tb.push_pill(refreshed_lbl);
    }
    tb = tb
        .push_refresh(
            session.manual_refresh_wave(),
            Message::Catalog(CatalogMessage::Refresh),
        )
        .push_left_button(
            None,
            "Index",
            Message::Catalog(CatalogMessage::BackToBoard),
        );
    if supports_posting {
        tb = tb.push_left_toggle(
            Some(IconId::Pen),
            "New Thread",
            session.draft().is_open,
            None,
            Message::Catalog(CatalogMessage::ToggleQuickReply),
        );
    }

    for (sort_type, label) in [
        (CatalogSort::BumpOrder, "Bump Order"),
        (CatalogSort::Date, "Creation Date"),
        (CatalogSort::Replies, "Reply Count"),
        (CatalogSort::Images, "Image Count"),
    ] {
        tb = tb.push_right_toggle(
            None,
            label,
            active_sort == sort_type,
            None,
            Message::Catalog(CatalogMessage::SortChanged(sort_type)),
        );
    }

    tb.push_right_filter(
        Some(tab_id),
        "Filter",
        session.search_filter(),
        |q| Message::Catalog(CatalogMessage::FilterChanged(q)),
    )
}

/// Projects the declarative [`ToolbarSpec<Message>`] for `ChanRoute::Board`.
pub fn project_board_toolbar(
    tab_id: TabId,
    board_code: &str,
    page: u32,
    session: &TabSession,
    timestamp_display_mode: TimestampDisplayMode,
    supports_posting: bool,
) -> ToolbarSpec<Message> {
    let mut tb = ToolbarSpec::new()
        .title(format!("/{board_code}/ - Board Index"))
        .push_pill(format!("Page {page}"));
    if let Some(refreshed_lbl) =
        format_last_refreshed_pill(session.last_refreshed_unix(), timestamp_display_mode)
    {
        tb = tb.push_pill(refreshed_lbl);
    }
    tb = tb
        .push_refresh(
            session.manual_refresh_wave(),
            Message::Board(BoardMessage::Refresh),
        )
        .push_left_button(
            None,
            "Catalog",
            Message::Board(BoardMessage::OpenCatalog(board_code.to_string())),
        )
        .push_left_button(
            Some(IconId::BoxArchive),
            "Archive",
            Message::Board(BoardMessage::OpenArchive(board_code.to_string())),
        );
    if supports_posting {
        tb = tb.push_left_toggle(
            Some(IconId::Pen),
            "New Thread",
            session.draft().is_open,
            None,
            Message::Board(BoardMessage::ToggleQuickReply),
        );
    }
    tb = tb.push_right_filter(
        Some(tab_id),
        "Filter",
        session.search_filter(),
        |q| Message::Board(BoardMessage::FilterChanged(q)),
    );

    if page > 1 {
        tb = tb.push_right_button(None, "◀ Prev", Message::Board(BoardMessage::PrevPage));
    } else {
        tb = tb.push_right(ToolbarItem::Button {
            icon: None,
            label: "◀ Prev".to_string(),
            active: false,
            min_width: None,
            enabled: false,
            tooltip: None,
            on_press: None,
        });
    }
    tb.push_right_button(None, "Next ▶", Message::Board(BoardMessage::NextPage))
}

/// Projects the declarative [`ToolbarSpec<Message>`] for `ChanRoute::Thread` and
/// `PluginMerged` `Container` post streams.
pub fn project_post_stream_toolbar(
    input: ChanPostStreamToolbarInput<'_>,
    session: &TabSession,
) -> ToolbarSpec<Message> {
    let ChanPostStreamToolbarInput {
        tab_id,
        variant,
        total_posts,
        total_images,
        you_reply_count,
        is_private,
        supports_posting,
    } = input;
    let view_mode = session.view_mode();
    let mut tb = ToolbarSpec::new();
    let mut auto_item: Option<ToolbarItem<Message>> = None;

    match variant {
        ChanPostStreamToolbarVariant::Thread {
            board_code,
            thread_no,
            auto_update,
            auto_update_secs,
            unread_count,
            is_dead,
        } => {
            tb = tb
                .push_left_button(
                    None,
                    format!("← /{board_code}/"),
                    Message::PostStream(PostStreamMessage::BackToBoard),
                )
                .push_left_title(None, format!("Thread #{thread_no}"))
                .push_pill(format!("{total_posts} posts"))
                .push_pill(format!("{total_images} images"));

            if let Some(unique_pill) = session.thread_unique_posters_pill() {
                tb = tb.push_pill(unique_pill);
            }

            if is_dead {
                tb = tb.push_left(ToolbarItem::Badge {
                    icon: None,
                    label: "404".to_string(),
                    tone: ToolbarBadgeTone::Danger,
                    on_press: None,
                });
            }

            if let Some(domain) = session
                .thread_data()
                .and_then(|t| t.external_archive_source.as_deref())
            {
                tb = tb.push_icon_pill(IconId::BoxArchive, domain.to_string());
            }

            tb = tb.push_left(ToolbarItem::ArchiveControls {
                state: session.archive_state(),
                is_private,
                has_missing_media: !session.is_fully_archived(),
                on_toggle_archive: Message::PostStream(PostStreamMessage::ToggleArchiveThread),
                on_archive_full: Message::PostStream(PostStreamMessage::ArchiveThreadFullMedia),
            });

            if unread_count > 0 {
                let unread_you = session.unread_you_count();
                let badge_label = if unread_you > 0 {
                    format!("▼ +{unread_count} new ({unread_you} You)")
                } else {
                    format!("▼ +{unread_count} new")
                };
                let tone = if unread_you > 0 {
                    ToolbarBadgeTone::Warning
                } else {
                    ToolbarBadgeTone::Success
                };
                tb = tb.push_left(ToolbarItem::Badge {
                    icon: None,
                    label: badge_label,
                    tone,
                    on_press: Some(Message::PostStream(PostStreamMessage::JumpToNewPosts)),
                });
            }

            auto_item = Some(if is_dead {
                ToolbarItem::Button {
                    icon: Some(IconId::Clock),
                    label: "Auto: OFF (Dead)".to_string(),
                    active: false,
                    min_width: None,
                    enabled: false,
                    tooltip: None,
                    on_press: None,
                }
            } else {
                let label = if auto_update {
                    format!("Auto ({auto_update_secs}s): ON")
                } else {
                    format!("Auto ({auto_update_secs}s): OFF")
                };
                ToolbarItem::Button {
                    icon: Some(IconId::Clock),
                    label,
                    active: auto_update,
                    min_width: None,
                    enabled: true,
                    tooltip: None,
                    on_press: Some(Message::PostStream(PostStreamMessage::ToggleAutoUpdate)),
                }
            });
        }
        ChanPostStreamToolbarVariant::Container {
            container_title,
            child_thread_count,
        } => {
            tb = tb
                .title_with_icon(IconId::Folder, container_title.to_string())
                .push_pill(format!("{child_thread_count} threads"))
                .push_pill(format!("{total_posts} posts"))
                .push_pill(format!("{total_images} images"));

            if let Some(unique_pill) = session.thread_unique_posters_pill() {
                tb = tb.push_pill(unique_pill);
            }

            let bg_wave = session.background_refresh_wave();
            if bg_wave.is_active() {
                auto_item = Some(ToolbarItem::Pill {
                    icon: Some(IconId::Clock),
                    label: bg_wave.auto_button_label("Auto"),
                });
            }
        }
    }

    tb = tb.push_refresh(
        session.manual_refresh_wave(),
        Message::PostStream(PostStreamMessage::Refresh),
    );

    if you_reply_count > 0 {
        tb = tb.push_left_button(
            Some(IconId::Reply),
            format!("{you_reply_count} (You)"),
            Message::PostStream(PostStreamMessage::JumpToNextYouReply),
        );
    }

    let selected_count = session.selected_posts().len();
    let selected_mode_label = if selected_count > 0 {
        format!("Selected ({selected_count})")
    } else {
        "Selected".to_string()
    };
    let selected_mode_target = if view_mode == ThreadViewMode::SelectedOnly {
        ThreadViewMode::All
    } else {
        ThreadViewMode::SelectedOnly
    };
    let shot_post_label = if selected_count > 0 {
        format!("Selected ({selected_count})")
    } else {
        "Post".to_string()
    };

    if supports_posting {
        tb = tb.push_left_toggle(
            Some(IconId::Pen),
            "Reply",
            session.draft().is_open,
            None,
            Message::PostStream(PostStreamMessage::ToggleQuickReply),
        );
    }
    tb = tb
        .push_left_button(
            Some(IconId::Camera),
            shot_post_label,
            Message::PostStream(PostStreamMessage::ScreenshotSelectedPosts),
        )
        .push_left_button(
            Some(IconId::Camera),
            "Thread",
            Message::PostStream(PostStreamMessage::ScreenshotThread),
        );

    if selected_count > 0 {
        tb = tb.push_left_button(
            Some(IconId::Xmark),
            format!("Clear ({selected_count})"),
            Message::PostStream(PostStreamMessage::ClearSelectedPosts),
        );
    }

    tb = tb
        .push_right_toggle(
            None,
            "All Posts",
            view_mode == ThreadViewMode::All,
            None,
            Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::All)),
        )
        .push_right_toggle(
            Some(IconId::Camera),
            "Images",
            view_mode == ThreadViewMode::ImagesOnly,
            None,
            Message::PostStream(PostStreamMessage::ViewModeChanged(
                ThreadViewMode::ImagesOnly,
            )),
        )
        .push_right_toggle(
            Some(IconId::Image),
            "Gallery",
            view_mode == ThreadViewMode::Gallery,
            None,
            Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery)),
        )
        .push_right_toggle(
            Some(IconId::Check),
            selected_mode_label,
            view_mode == ThreadViewMode::SelectedOnly,
            None,
            Message::PostStream(PostStreamMessage::ViewModeChanged(selected_mode_target)),
        )
        .push_right_filter(
            Some(tab_id),
            "Filter",
            session.search_filter(),
            |q| Message::PostStream(PostStreamMessage::FilterChanged(q)),
        );

    if let Some(auto) = auto_item {
        tb = tb.push_right(auto);
    }

    tb
}

/// Projects a single [`CatalogThread`] into a shared [`CatalogTileSpec`].
pub fn project_chan_catalog_tile(
    board_code: &str,
    thread: &CatalogThread,
    is_focused: bool,
    is_matched: bool,
    repo: &ChanRepository,
    is_private: bool,
) -> CatalogTileSpec {
    let item_key = thread.stream_item_key(board_code);
    let thumb_key = repo.peek_media(is_private, &thread.thumb_ref(board_code));
    let has_file = thread.has_file();
    let thumbnail_dims = if has_file {
        match (thread.tn_w, thread.tn_h) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
            _ => match (thread.w, thread.h) {
                (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
                _ => None,
            },
        }
    } else {
        Some((
            scry_core::CATALOG_CARD_THUMB_BOX as u32,
            scry_core::CATALOG_NO_FILE_TIGHT_SLOT_H as u32,
        ))
    };
    let is_multiboard = BoardSpec::is_multiboard_code(board_code);
    let eff_board = thread.effective_board(board_code);
    let header_eyebrow = is_multiboard.then(|| format!("/{eff_board}/"));
    let clean_sub = thread.clean_sub();
    let title = (!clean_sub.is_empty()).then(|| clean_sub.to_string());
    let teaser = thread.clean_com().to_string();
    let teaser_trimmed = teaser.trim();
    let enable_math_tags = repo.board_has_math_tags(is_private, eff_board);
    let teaser_spans: Vec<scry_core::RichTextSpan<()>> = if !teaser_trimmed.is_empty() {
        crate::model::api::build_comment_rich_spans_with_math(
            teaser_trimmed,
            &[],
            enable_math_tags,
        )
        .into_iter()
        .map(|s| s.without_link())
        .collect()
    } else {
        Vec::new()
    };
    let replies = thread.replies.unwrap_or(0);
    let images = thread.images.unwrap_or(0);
    let stats_line = format!("R: {replies} / I: {images}");

    CatalogTileSpec {
        item_key,
        thumbnail: thumb_key.clone(),
        placeholder_thumbnail: thumb_key.is_none(),
        thumbnail_dims,
        media_badge: thread.is_spoiler().then(|| "Spoiler".to_string()),
        sensitive_blurred: thread.is_spoiler(),
        header_eyebrow,
        title,
        title_normal_weight: false,
        title_accent: true,
        flair: None,
        teaser,
        teaser_spans,
        teaser_is_link: false,
        stats_line,
        is_focused,
        is_matched,
        is_selected: false,
        is_sticky: thread.is_sticky(),
        is_closed: thread.is_closed(),
        hint_id: Some(format!("cat:{}", thread.no)),
    }
}

/// Projects the complete [`StreamPageSpec<Message>`] (`StreamPageBody::Catalog`) for
/// `ChanRoute::Catalog`.
pub fn project_catalog_page(
    core: &ChanCore,
    session: &TabSession,
    input: ChanCatalogPageInput<'_>,
) -> StreamPageSpec<Message> {
    let threads = session.visible_catalog_threads(input.board_code, &core.compiled_filters);
    let total_count = threads.len();
    let focused_idx = session.focused_idx();
    let highlight_on = (session.in_page_search_highlight() || input.search_highlight_enabled)
        && !session.in_page_search_query().trim().is_empty();
    let highlight_matches: BTreeSet<usize> = if highlight_on {
        session
            .matching_visible_post_indices(input.board_code, &core.compiled_filters)
            .into_iter()
            .collect()
    } else {
        BTreeSet::new()
    };

    let toolbar = project_catalog_toolbar(
        input.tab_id,
        input.board_code,
        total_count,
        session,
        input.timestamp_display_mode,
        input.supports_posting,
    );

    let tiles: Vec<StreamCatalogTileItem<Message>> = threads
        .iter()
        .enumerate()
        .map(|(idx, thread)| {
            let eff_board = thread.effective_board(input.board_code).to_string();
            let title = thread.display_title().to_string();
            let spec = project_chan_catalog_tile(
                input.board_code,
                thread,
                focused_idx == idx,
                highlight_matches.contains(&idx),
                &core.repo,
                input.is_private,
            );
            StreamCatalogTileItem {
                spec,
                on_click: Message::Catalog(CatalogMessage::OpenThread {
                    board_code: eff_board.clone(),
                    thread_no: thread.no,
                    title: title.clone(),
                }),
                on_middle_click: Some(Message::Catalog(CatalogMessage::OpenThreadBackground {
                    board_code: eff_board,
                    thread_no: thread.no,
                    title,
                })),
            }
        })
        .collect();

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    input.board_code.hash(&mut hasher);
    (session.catalog_sort() as u8).hash(&mut hasher);
    session.search_filter().hash(&mut hasher);
    core.settings.gallery_layout_mode.hash(&mut hasher);
    total_count.hash(&mut hasher);
    session.last_refreshed_unix().hash(&mut hasher);
    let state_hash = hasher.finish();

    let cookie_store = core.repo.cookie_store();
    let auth_recovery = session.auth_recovery().map(|rec| {
        let unmatched =
            cookie_store.has_unverified_clearance_ua_in_context(&rec.domain, input.is_private);
        rec.clone().with_unmatched_user_agent(unmatched)
    });
    let error = if auth_recovery.is_none() {
        session.load_error().map(str::to_string)
    } else {
        None
    };

    let empty_action = error.as_ref().map(|_| StreamEmptyActionSpec {
        label: "Retry".to_string(),
        on_click: Message::Catalog(CatalogMessage::Refresh),
    });

    let is_loading =
        session.catalog_data().is_none() && error.is_none() && auth_recovery.is_none();
    let focus_item_key = tiles.get(focused_idx).map(|t| t.spec.item_key);

    StreamPageSpec {
        plugin_prefix: "chan",
        toolbar,
        auth_recovery,
        error,
        is_loading,
        loading_message: "Loading catalog…".to_string(),
        empty_action,
        state_hash,
        focus_item_key,
        hover_previews: HashMap::new(),
        body: StreamPageBody::Catalog {
            tiles,
            load_more: None,
            empty_message: "No catalog threads found matching filter.".to_string(),
        },
    }
}

/// Projects the full [`PreparedChanCatalogView`] consumed by both `ChanIcedView` and
/// `ChanEguiView`, ensuring identical `AuthRecoveryBanner` cookie-import wiring,
/// `CardLayoutSettings`, and search-highlight behavior across toolkits.
pub fn prepare_chan_catalog_view(
    core: &ChanCore,
    session: &TabSession,
    input: ChanCatalogPageInput<'_>,
) -> PreparedChanCatalogView {
    let page = project_catalog_page(core, session, input);
    let auth_domain = page
        .auth_recovery
        .as_ref()
        .map(|r| r.domain.clone())
        .unwrap_or_default();
    let auth_url = page
        .auth_recovery
        .as_ref()
        .map(|r| r.browser_url.clone())
        .unwrap_or_default();
    let cookie_store = core.repo.cookie_store();
    let cookie_source = page.auth_recovery.as_ref().map(|_| {
        (
            cookie_store.cookie_import_source(),
            cookie_store.available_import_sources(),
        )
    });
    let layout_settings = CardLayoutSettings {
        card_width_mode: core.settings.post_card_width_mode,
        max_card_width: core.settings.effective_post_card_max_width() as u32,
        gallery_layout_mode: core.settings.gallery_layout_mode,
        catalog_navigation_mode: core.settings.catalog_navigation_mode,
    };
    PreparedChanCatalogView {
        page,
        layout_settings,
        auth_domain,
        auth_url,
        cookie_source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::api::catalog::CatalogThread;
    use scry_core::{GalleryLayoutMode, compute_catalog_card_metrics, compute_catalog_tile_height};

    #[test]
    fn chan_catalog_tight_height_invariant_matches_with_and_without_subject() {
        let mut t0 = CatalogThread {
            no: 780001,
            sub: Some(
                "Very Long Subject Line That Wraps Across Three Full Visual Rows In Narrow Cards"
                    .to_string(),
            ),
            com: Some(
                "A full multi-sentence comment body that easily fills the remaining catalog teaser rows completely."
                    .to_string(),
            ),
            tim: Some(1700000001),
            ext: Some(".jpg".to_string()),
            tn_w: Some(250),
            tn_h: Some(140),
            sticky: Some(1),
            closed: Some(1),
            replies: Some(120),
            images: Some(45),
            ..Default::default()
        };
        let t1 = CatalogThread {
            no: 780002,
            sub: None,
            com: Some(
                "A full multi-sentence comment body without any subject that easily fills all six catalog teaser rows completely with plenty of text to spare."
                    .to_string(),
            ),
            tim: Some(1700000002),
            ext: Some(".jpg".to_string()),
            tn_w: Some(250),
            tn_h: Some(140),
            replies: Some(88),
            images: Some(12),
            ..Default::default()
        };
        let t2_short = CatalogThread {
            no: 780003,
            sub: None,
            com: Some("Short.".to_string()),
            tim: Some(1700000003),
            ext: Some(".jpg".to_string()),
            tn_w: Some(250),
            tn_h: Some(140),
            replies: Some(5),
            images: Some(1),
            ..Default::default()
        };
        let t4_portrait = CatalogThread {
            no: 780004,
            sub: Some("Portrait".to_string()),
            com: t0.com.clone(),
            tim: Some(1700000004),
            ext: Some(".jpg".to_string()),
            tn_w: Some(120),
            tn_h: Some(250),
            replies: Some(10),
            images: Some(2),
            ..Default::default()
        };

        let sb = scry_core::TestSandbox::new("chan_page_spec_catalog_tile");
        let client = crate::model::api::ChanClient::new(crate::model::api::ChanSite::default());
        let archive = crate::model::archive_store::ArchiveStore::new(sb.root());
        let repo = ChanRepository::new(client, archive);
        let metrics = compute_catalog_card_metrics(1.0);

        let s0 = project_chan_catalog_tile("g", &t0, true, false, &repo, false);
        let s1 = project_chan_catalog_tile("g", &t1, false, false, &repo, false);
        let s2 = project_chan_catalog_tile("g", &t2_short, false, false, &repo, false);
        let s4 = project_chan_catalog_tile("g", &t4_portrait, false, false, &repo, false);

        assert!(s0.placeholder_thumbnail);
        assert!(s0.is_sticky && s0.is_closed);
        assert_eq!(s0.hint_id.as_deref(), Some("cat:780001"));
        assert_eq!(s0.stats_line, "R: 120 / I: 45");

        let h0 = compute_catalog_tile_height(&s0, metrics, GalleryLayoutMode::Tight);
        let h1 = compute_catalog_tile_height(&s1, metrics, GalleryLayoutMode::Tight);
        let h2 = compute_catalog_tile_height(&s2, metrics, GalleryLayoutMode::Tight);
        let h4 = compute_catalog_tile_height(&s4, metrics, GalleryLayoutMode::Tight);

        assert!(
            (h0 - h1).abs() < 0.1,
            "Tight height with multi-line subject+sticky+closed ({h0}) must match no-subject full teaser ({h1})"
        );
        assert!(
            h2 < h0 - 30.0,
            "Short teaser card ({h2}) must hug tightly below full teaser ({h0})"
        );
        assert!(
            h0 < h4 - 40.0,
            "Landscape thumb card ({h0}) must be shorter than portrait thumb card ({h4})"
        );

        // Multiboard populates header_eyebrow with origin board.
        t0.origin_board = Some("v".to_string());
        let multi = project_chan_catalog_tile("g+v", &t0, false, false, &repo, false);
        assert_eq!(multi.header_eyebrow.as_deref(), Some("/v/"));
    }

    #[test]
    fn chan_catalog_tile_projects_rich_teaser_spans_and_sci_math() {
        let sb = scry_core::TestSandbox::new("chan_page_spec_rich_teaser");
        let client = crate::model::api::ChanClient::new(crate::model::api::ChanSite::default());
        let archive = crate::model::archive_store::ArchiveStore::new(sb.root());
        let repo = ChanRepository::new(client, archive);

        let thread = CatalogThread {
            no: 780101,
            com: Some(
                "&gt;greentext<br>Check &gt;&gt;999999 and [math]x^2[/math]".to_string(),
            ),
            ..Default::default()
        };

        let g_tile = project_chan_catalog_tile("g", &thread, false, false, &repo, false);
        assert!(
            g_tile
                .teaser_spans
                .iter()
                .any(|s| s.style == scry_core::RichTextStyle::Quote && s.text.contains(">greentext")),
            "expected Quote span in /g/ catalog teaser: {:?}",
            g_tile.teaser_spans
        );
        assert!(
            g_tile
                .teaser_spans
                .iter()
                .any(|s| s.style == scry_core::RichTextStyle::QuoteLink && s.text == ">>999999"),
            "expected QuoteLink span in /g/ catalog teaser: {:?}",
            g_tile.teaser_spans
        );
        assert!(
            !g_tile
                .teaser_spans
                .iter()
                .any(|s| s.style == scry_core::RichTextStyle::MathInline),
            "/g/ catalog teaser must not parse [math] tags: {:?}",
            g_tile.teaser_spans
        );

        let sci_tile = project_chan_catalog_tile("sci", &thread, false, false, &repo, false);
        assert!(
            sci_tile
                .teaser_spans
                .iter()
                .any(|s| s.style == scry_core::RichTextStyle::MathInline),
            "/sci/ catalog teaser must parse [math] tags: {:?}",
            sci_tile.teaser_spans
        );
    }

    #[test]
    fn route_toolbars_project_expected_controls() {
        let session = TabSession::default();
        let cat_tb =
            project_catalog_toolbar(1, "g", 12, &session, TimestampDisplayMode::Relative, true);
        assert_eq!(cat_tb.title, Some((None, "/g/ - Catalog".to_string())));
        assert_eq!(cat_tb.right.len(), 5); // 4 sort toggles + FilterInput

        let board_tb =
            project_board_toolbar(1, "g", 1, &session, TimestampDisplayMode::Relative, true);
        assert_eq!(board_tb.title, Some((None, "/g/ - Board Index".to_string())));
        assert_eq!(board_tb.right.len(), 3); // FilterInput + disabled Prev + Next

        let thread_tb = project_post_stream_toolbar(
            ChanPostStreamToolbarInput {
                tab_id: 1,
                variant: ChanPostStreamToolbarVariant::Thread {
                    board_code: "g",
                    thread_no: 12345,
                    auto_update: true,
                    auto_update_secs: 60,
                    unread_count: 3,
                    is_dead: false,
                },
                total_posts: 42,
                total_images: 10,
                you_reply_count: 2,
                is_private: false,
                supports_posting: true,
            },
            &session,
        );
        assert!(thread_tb.title.is_none()); // Back button precedes inline Title
        assert!(matches!(
            thread_tb.left.get(1),
            Some(ToolbarItem::Title { label, .. }) if label == "Thread #12345"
        ));
    }

    #[test]
    fn read_only_site_toolbars_hide_new_thread_and_reply_while_writable_sites_keep_them() {
        let session = TabSession::default();
        let has_toggle_label = |tb: &ToolbarSpec<Message>, needle: &str| {
            tb.left
                .iter()
                .any(|item| matches!(item, ToolbarItem::Button { label, .. } if label == needle))
        };

        // Writable site (4chan / 8chan.moe): New Thread & Reply controls are projected.
        let cat_writable =
            project_catalog_toolbar(1, "g", 10, &session, TimestampDisplayMode::Relative, true);
        let board_writable =
            project_board_toolbar(1, "g", 1, &session, TimestampDisplayMode::Relative, true);
        let thread_writable = project_post_stream_toolbar(
            ChanPostStreamToolbarInput {
                tab_id: 1,
                variant: ChanPostStreamToolbarVariant::Thread {
                    board_code: "g",
                    thread_no: 1000,
                    auto_update: false,
                    auto_update_secs: 60,
                    unread_count: 0,
                    is_dead: false,
                },
                total_posts: 5,
                total_images: 1,
                you_reply_count: 0,
                is_private: false,
                supports_posting: true,
            },
            &session,
        );
        assert!(has_toggle_label(&cat_writable, "New Thread"));
        assert!(has_toggle_label(&board_writable, "New Thread"));
        assert!(has_toggle_label(&thread_writable, "Reply"));

        // Read-only site (umigalaxy.com): New Thread & Reply controls are hidden.
        let cat_ro = project_catalog_toolbar(
            2,
            "anime-manga",
            10,
            &session,
            TimestampDisplayMode::Relative,
            false,
        );
        let board_ro = project_board_toolbar(
            2,
            "anime-manga",
            1,
            &session,
            TimestampDisplayMode::Relative,
            false,
        );
        let thread_ro = project_post_stream_toolbar(
            ChanPostStreamToolbarInput {
                tab_id: 2,
                variant: ChanPostStreamToolbarVariant::Thread {
                    board_code: "anime-manga",
                    thread_no: 133,
                    auto_update: false,
                    auto_update_secs: 60,
                    unread_count: 0,
                    is_dead: false,
                },
                total_posts: 5,
                total_images: 1,
                you_reply_count: 0,
                is_private: false,
                supports_posting: false,
            },
            &session,
        );
        assert!(!has_toggle_label(&cat_ro, "New Thread"));
        assert!(!has_toggle_label(&board_ro, "New Thread"));
        assert!(!has_toggle_label(&thread_ro, "Reply"));
    }
}
