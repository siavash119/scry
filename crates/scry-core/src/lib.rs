//! Toolkit-independent Tree Style Tab browser model (`TabTree<R>`), per-tab `RouteHistory<R>`,
//! `TabBadge` rollups, private-browsing history isolation, session persistence, `FeedItem`
//! unified feed projections, `VirtualStream` window/hydration planning, `ShellSettings`,
//! CLI/IPC open requests, and keybinding sequence compilation.

pub mod archive_state;
pub mod auth_recovery;
pub mod catalog;
pub mod cookie;
pub mod feed;
pub mod icons;
pub mod bookmarks;
pub mod keybind;
pub mod palette;
pub mod profile;
pub mod refresh;
pub mod rich_text;
pub mod screenshot;
pub mod scroll_geometry;
pub mod tab;
pub mod tab_store;
pub mod tab_view_cache;
pub mod toast;
pub mod toolbar;
pub mod universal_card;
pub mod virtual_stream;
pub mod workspace;

pub use archive_state::{
    ArchiveToggleEffect, FullMediaButtonState, RefreshArchiveEffect, ThreadArchiveState,
};
pub use auth_recovery::{AuthRecoveryAction, AuthRecoveryKind, AuthRecoveryState};
pub use catalog::{
    CATALOG_CARD_INNER_WIDTH, CATALOG_CARD_OUTER_WIDTH, CATALOG_CARD_THUMB_BOX,
    CATALOG_MAX_SUBJECT_ROWS, CATALOG_MAX_TEASER_ROWS, CATALOG_NO_FILE_TIGHT_SLOT_H,
    CATALOG_TEXT_ONLY_MAX_TEASER_ROWS, CatalogCardMetrics, CatalogGridDir, CatalogTileSpec,
    GRID_CARD_GAP, GRID_VIEWPORT_PADDING, GalleryLayoutMode, ListingViewMode,
    compute_catalog_card_metrics, compute_catalog_tile_height, step_catalog_grid,
};
pub use icons::IconId;
pub use toast::{TabToast, TabToastTone};
pub use toolbar::{ToolbarBadgeTone, ToolbarFilterSpec, ToolbarItem, ToolbarSpec};
pub use cookie::{
    BrowserKind, CookieClass, CookieDomainSpec, CookieImportBatch, CookieImportFormat,
    CookieImportSource, CookieImportSourceOption, CookieStore, ImportedCookieEntry,
    OriginCookieJar, StoredCookie, extract_url_host, format_cookie_expiry, host_matches_domain,
    normalize_cookie_domain, parse_cookie_import_input, resolve_bare_cookie_name,
    resolve_domain_key,
};

pub use universal_card::{
    CARD_MEDIA_GRID_GAP, CardActionSpec, CardActionTone, CardBadgeSpec, CardMediaGridLayout,
    CardMediaGridSpec, CardMediaSpec,
    CardMediaTileKind, CardMediaTileLayout, CardMediaTileSpec, CardOuterWidth, CardPadding,
    CollapsedCardStubSpec, CollapsibleMetrics, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
    DEFAULT_COLLAPSED_STUB_EXPAND_LABEL, DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL,
    DEFAULT_COLLAPSIBLE_EXPAND_LABEL, DEFAULT_EXPANDED_STUB_COLLAPSE_LABEL,
    EXPANDED_GRID_SIBLING_THUMB_BOX, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, HeaderItemSpec,
    MAX_CARD_MEDIA_GRID_TILES, MIN_NESTED_CARD_WIDTH_PX, MIN_SIDE_BY_SIDE_TEXT_WIDTH,
    MULTI_MEDIA_ITEM_GAP, NESTED_CARD_RAIL_INDENT, NESTED_CARD_RAIL_INDENT_PX,
    NESTED_CARD_RAIL_OVERHEAD_PX, NESTED_CARD_RAIL_WIDTH, NestedCardWidthTree, Size2D,
    TextMeasurer, UniversalCardSpec, WrappedPillsSpec, child_nested_avail_width,
    compute_aspect_fitted_size_2d, compute_card_media_grid_layout, compute_collapsible_metrics,
    compute_cover_uv_bounds, compute_fitted_expanded_image_dims, compute_nested_card_outer_width,
    compute_thumbnail_pixel_dims, compute_universal_card_geometry, compute_universal_card_width,
    compute_universal_card_width_with_spacing, is_expanded_image_oversized,
    min_side_by_side_text_width, nested_card_rail_overhead, resolve_effective_intrinsic_dims,
    resolve_nested_tree_outer_widths, should_push_down_expanded_media,
};

pub use feed::{
    ContainerViewMode, FeedFilterAction, FeedFilterRule, FeedItem, FeedMediaAttachment,
    FeedMediaLayout, FeedQuotedCard, MediaKey, UNIFIED_FEED_THUMB_MAX_BOX,
    format_feed_filter_rules_text, matching_feed_item_indices, parse_feed_filter_rules_text,
    sort_feed_items_chronologically,
};
pub use screenshot::{
    DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE, DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET,
    DEFAULT_SCREENSHOT_TARGET_FULL_STREAM, DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS,
    DEFAULT_SCREENSHOT_TARGET_SINGLE_POST, DEFAULT_SCREENSHOT_THREAD_TEMPLATE,
    MAX_SCREENSHOT_RENDER_WIDTH, MIN_SCREENSHOT_RENDER_WIDTH, SCREENSHOT_RENDER_WIDTH_STEP,
    ScreenshotCaptureScope, ScreenshotFilenameConfig, ScreenshotFilenameContext,
    ScreenshotStorageMode, format_utc_strftime, normalize_screenshot_render_width,
    sanitize_filename_slug, sanitize_png_filename,
};
pub use scroll_geometry::{
    AUTOSCROLL_HOLD_DRAG_PX, AUTOSCROLL_HOLD_DURATION_MS, AUTOSCROLL_HOLD_DURATION_SECS,
    DEFAULT_SCROLL_INSET, ScrollAlignmentMode, VerticalSpan,
    compute_expanded_media_vertical_scroll_delta, compute_stream_geometry_key,
    compute_vertical_scroll_delta, is_span_substantially_visible, resolve_clamped_focus_by_spans,
};
pub use virtual_stream::{
    CardWidthMode, DEFAULT_CARD_MAX_WIDTH, DEFAULT_GRID_OVERSCAN_PX,
    DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES, DEFAULT_MAX_INLINE_REPLY_DEPTH, FlatNestedTree,
    FlatTreeNeighbors, InlineBatchOutcome,
    InlineNestedAdapter, InlineNestedPathAdapter, InlineReplyTree, InlineToggleOutcome,
    MAX_STREAM_JUMP_ENTRIES, MediaExpansionMode, NestedPath, NestedStreamCommand,
    NestedStreamOutcome, ScrollUpdateOutcome, ScrollViewportMetrics, StreamCommand,
    StreamCommandResult, StreamItemKey, StreamJumpEntry, StreamJumpList, StreamPostLayoutCheck,
    StreamScrollTarget, StreamSelection, UniformGridLayout, VIRTUAL_STREAM_CARD_SPACING,
    VIRTUAL_STREAM_CHUNK_SIZE, VIRTUAL_STREAM_SENTINEL_START, VIRTUAL_STREAM_THRESHOLD,
    VirtualStream, VirtualStreamPlan, clamp_stream_item_key, compute_uniform_grid_columns,
    compute_virtual_stream_plan, compute_virtual_stream_plan_with_spacing,
    is_within_geometry_lookahead, stream_page_scroll_delta,
};
pub use bookmarks::{
    BookmarkEntry, BookmarkStore, MAX_VISIT_HISTORY_ENTRIES, OpenTabSearchHit, QuickSwitcherItem,
    QuickSwitcherKind, VisitHistoryEntry, VisitHistoryStore, build_search_snippet,
    score_fuzzy_match,
};
pub use keybind::{
    CompiledKeybinds, CompiledPluginKeybinds, CompiledScopedKeybinds, CompiledSequenceMap,
    CountPrefix, DomainKey, DomainKeyCode, DomainNamedKey, KEYBIND_CONTROL_HEIGHT,
    KEYBIND_ROW_HEIGHT, KEYBIND_TRACK_GAP, KEYBIND_TRACK2_WIDTH, KEYBIND_TRACK3_GAP,
    KEYBIND_TRACK3_RECORD_WIDTH, KEYBIND_TRACK3_RESET_WIDTH, KEYBIND_TRACK3_WIDTH, KeyModifiers,
    KeyPressInput, KeySequenceScope, KeySequenceState, KeybindAction, KeybindChord,
    KeybindCollision, KeybindScope, KeybindSequence, MAX_KEYBIND_COUNT_PREFIX, PluginKeybindSpec,
    SETTINGS_CARD_HEADER_HEIGHT, STREAM_ACTION_ACTIVATE, STREAM_ACTION_ALIGN_BOTTOM,
    STREAM_ACTION_ALIGN_TOP, STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA,
    STREAM_ACTION_ATTACH_COMPOSER, STREAM_ACTION_BOTTOM, STREAM_ACTION_CLEAR_SELECTION,
    STREAM_ACTION_CLOSE_NESTED, STREAM_ACTION_COPY_MEDIA, STREAM_ACTION_COPY_TEXT,
    STREAM_ACTION_COPY_URL, STREAM_ACTION_DELETE_POST, STREAM_ACTION_FOCUS_FILTER,
    STREAM_ACTION_JUMP_BACK, STREAM_ACTION_JUMP_FORWARD, STREAM_ACTION_JUMP_TO_NESTED_POST,
    STREAM_ACTION_NEST_CHILD, STREAM_ACTION_NEST_EXPAND_SUBTREE, STREAM_ACTION_NEST_PARENT,
    STREAM_ACTION_NEST_ROOT, STREAM_ACTION_NEXT,
    STREAM_ACTION_NEXT_ATTACHMENT, STREAM_ACTION_NEXT_NESTED, STREAM_ACTION_OPEN_BACKGROUND,
    STREAM_ACTION_OPEN_COMPOSER, STREAM_ACTION_OPEN_EXTERNAL_MEDIA,
    STREAM_ACTION_OPEN_FILE_EXPLORER, STREAM_ACTION_OPEN_IN_BROWSER, STREAM_ACTION_OPEN_LIGHTBOX,
    STREAM_ACTION_OPEN_PRIVATE, STREAM_ACTION_OPEN_PRIVATE_BACKGROUND, STREAM_ACTION_PAGE_DOWN,
    STREAM_ACTION_PAGE_UP, STREAM_ACTION_PASTE_COMPOSER, STREAM_ACTION_PREV,
    STREAM_ACTION_PREV_ATTACHMENT, STREAM_ACTION_PREV_NESTED, STREAM_ACTION_REFRESH,
    STREAM_ACTION_REPLY_POST, STREAM_ACTION_SAVE_FOCUSED_MEDIA,
    STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS, STREAM_ACTION_SCREENSHOT_SAVE_AS,
    STREAM_ACTION_SCREENSHOT_SELECTED, STREAM_ACTION_SCREENSHOT_STREAM, STREAM_ACTION_SCROLL_DOWN,
    STREAM_ACTION_SCROLL_UP, STREAM_ACTION_SUBMIT_COMPOSER, STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
    STREAM_ACTION_TOGGLE_ARCHIVE_THREAD, STREAM_ACTION_TOGGLE_AUTO_REFRESH,
    STREAM_ACTION_TOGGLE_CATALOG, STREAM_ACTION_TOGGLE_INLINE_EXPAND,
    STREAM_ACTION_TOGGLE_MEDIA_ONLY,
    STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND, STREAM_ACTION_TOGGLE_POST_NESTING,
    STREAM_ACTION_TOGGLE_SELECTED_ONLY, STREAM_ACTION_TOGGLE_SELECTION,
    STREAM_ACTION_TOGGLE_ROOT_NESTING, STREAM_ACTION_TOP, STREAM_ACTION_ZOOM_MEDIA,
    SequenceMatchOutcome, SharedStreamAction, ShellCommand, assign_keybind_exclusive,
    assign_plugin_keybind_exclusive, assign_shell_keybind_exclusive, compile_action_map,
    deduplicate_keybind_sequences, default_shell_keybinds, default_stream_keybind_specs,
    extract_candidate_chords, is_editing_chord_blocked_in_input, parse_action_with_compiled,
    parse_keybind_sequence_csv, parse_plugin_sequence_csv, parse_shell_chord_csv,
    shell_command_category,
};
pub use palette::{
    CustomColors, PluginThemeOverride, ThemePreset, parse_hex_rgba, resolve_theme_colors,
};
pub use refresh::{RefreshWave, TOOLBAR_REFRESH_BUTTON_MIN_WIDTH};
pub use rich_text::{
    EntityTokenizeOptions, MarkdownLinkTarget, RawEntitySpan, RawEntityToken, RichTextSpan,
    RichTextStyle, decode_html_entities, normalize_match_ranges, parse_markdown_spans,
    scan_url_ranges, split_spans_with_match_ranges, tokenize_entities, tokenize_entity_spans,
    trim_url_candidate,
};
pub use profile::{
    ArchiveSettings, CardLayoutSettings, DEFAULT_EXTERNAL_PLAYER_COMMAND,
    DEFAULT_MEDIA_WARM_BUDGET_MIB,
    DEFAULT_POST_FONT_SIZE_PT, DEFAULT_ROLLING_MAX_AGE_DAYS, DEFAULT_ROLLING_MAX_SIZE_MIB,
    DEFAULT_SETTINGS_WINDOW_HEIGHT, DEFAULT_SETTINGS_WINDOW_WIDTH, DEFAULT_SHELL_USER_AGENT,
    DEFAULT_TAB_FONT_SIZE_PT, DEFAULT_THUMBNAIL_CACHE_BUDGET_MIB, DEFAULT_UI_FONT_SIZE_PT,
    DEFAULT_UI_SCALE, DEFAULT_YT_DLP_COMMAND, DesktopNotificationMode, DockablePanelPrefs,
    EphemeralMediaRole, ExternalOpenRequest, FocusScrollAlignment, ImageScalingMode, MAX_MEDIA_WARM_BUDGET_MIB, MAX_POST_FONT_SIZE_PT,
    MAX_TAB_FONT_SIZE_PT, MAX_UI_FONT_SIZE_PT, MAX_UI_SCALE, MEDIA_WARM_BUDGET_STEP_MIB,
    MIN_MEDIA_WARM_BUDGET_MIB, MIN_POST_FONT_SIZE_PT, MIN_SETTINGS_WINDOW_HEIGHT,
    MIN_SETTINGS_WINDOW_WIDTH, MIN_TAB_FONT_SIZE_PT, MIN_UI_FONT_SIZE_PT, MIN_UI_SCALE,
    MediaPinScope, MediaResidencyConfig, MediaResidencyPolicy, ParsedShellCli,
    PluginArchiveOverride, PluginCardLayoutOverride, PluginCliSubcommand, RetentionPolicy,
    SETTINGS_BUNDLE_VERSION,
    ScrollPrefs, SettingsBundle, ShellSettings, ShortProtocolMapping, SidebarTabStyle, TestSandbox,
    TimestampDisplayMode, UI_SCALE_STEP, cleanup_test_temp_root, default_short_protocols,
    expand_short_protocol, format_shell_help, format_short_protocols_text, is_test_env,
    normalize_media_warm_budget_mib, normalize_post_font_size, normalize_short_protocol_prefix,
    normalize_short_protocols, normalize_tab_font_size, normalize_ui_font_size, normalize_ui_scale,
    is_agent_bridge_cli_subcommand, parse_shell_cli_args, parse_short_protocols_text,
    post_font_scale, strip_profile_dir_args,
    test_process_temp_dir, test_temp_root,
};
pub use tab::{
    ClosedTabEntry, ClosedWindowEntry, FlatTabItem, MAX_CLOSED_TABS, MAX_CLOSED_WINDOWS,
    MAX_ROUTE_HISTORY, NavAction, NavOutcome, RouteHistory, RouteHistoryEntry, RouteMeta,
    ShellTabKind, TabBadge, TabId, TabNode, TabSubtree, TabTree, WindowTreeSnapshot,
    sanitize_tab_title,
};
pub use tab_store::PluginTabStore;
pub use tab_view_cache::TabViewCache;
pub use workspace::{
    ClosedHistorySlice, DEFAULT_MAX_TAB_JUMP_LIST_LEN, HistoryDirection, HistoryPruneOp,
    SubtreeDropPos, TabJumpList, TabModifyOp, TabStep, TreeArrange, WindowGeometry,
    WindowWorkspace, WorkspaceEffects, WorkspaceSession, WorkspaceWindow,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::collections::HashMap;
    use std::path::Path;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    enum TestRoute {
        Note(String),
        Bookmark(u64),
    }

    impl RouteMeta for TestRoute {
        fn default_icon(&self) -> &str {
            match self {
                Self::Note(_) => "📝",
                Self::Bookmark(_) => "🔖",
            }
        }

        fn display_type(&self) -> &str {
            match self {
                Self::Note(_) => "Note",
                Self::Bookmark(_) => "Bookmark",
            }
        }
    }

    #[test]
    fn test_scry_core_has_zero_iced_dependencies() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest =
            std::fs::read_to_string(manifest_dir.join("Cargo.toml")).expect("read Cargo.toml");
        let deps_section = manifest
            .split("[dependencies]")
            .nth(1)
            .unwrap_or("")
            .split("\n[")
            .next()
            .unwrap_or("");
        for line in deps_section
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let dep_name = line
                .split(['=', '.'])
                .next()
                .unwrap_or("")
                .trim();
            assert!(
                matches!(dep_name, "serde" | "serde_json"),
                "scry-core [dependencies] must contain only serde and serde_json, found '{dep_name}'"
            );
        }

        fn check_dir(dir: &Path) {
            let entries = std::fs::read_dir(dir).expect("read src dir");
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    check_dir(&path);
                } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                    let src = std::fs::read_to_string(&path).expect("read rs file");
                    let prod = src.split("#[cfg(test)]").next().unwrap_or(&src);
                    for forbidden in [
                        "iced::",
                        "use iced",
                        "scry_runtime",
                        "scry_iced",
                        "tokio::",
                        "use tokio",
                        "wgpu",
                        "tiny_skia",
                        "tiny-skia",
                        "egui",
                        "rfd::",
                        "use rfd",
                    ] {
                        assert!(
                            !prod.contains(forbidden),
                            "scry-core file {:?} must never depend on {forbidden}",
                            path
                        );
                    }
                }
            }
        }

        check_dir(manifest_dir.join("src").as_path());
    }

    #[test]
    fn test_route_history_back_and_forward_lifecycle() {
        let mut tree = TabTree::<TestRoute>::new();
        let tab_id = tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        assert!(!tree.can_go_back(tab_id));
        assert!(!tree.can_go_forward(tab_id));

        let out1 = tree.apply_nav_action(
            Some(tab_id),
            NavAction::OpenNew {
                title: "Intro Note".to_string(),
                route: TestRoute::Note("intro".to_string()),
            },
            PartialEq::eq,
        );
        assert_eq!(out1.tab_id, tab_id);
        assert!(out1.replaced_in_place);
        assert!(tree.can_go_back(tab_id));
        assert!(!tree.can_go_forward(tab_id));

        let out2 = tree.apply_nav_action(
            Some(tab_id),
            NavAction::ReplaceActive {
                title: "Design Doc".to_string(),
                route: TestRoute::Note("design".to_string()),
            },
            PartialEq::eq,
        );
        assert_eq!(out2.tab_id, tab_id);
        assert_eq!(tree.get_node(tab_id).unwrap().title, "Design Doc");

        let back1 = tree.go_back(tab_id).expect("go back to Intro Note");
        assert_eq!(back1.title, "Intro Note");
        assert_eq!(
            back1.kind,
            ShellTabKind::View(TestRoute::Note("intro".to_string()))
        );
        assert!(tree.can_go_back(tab_id));
        assert!(tree.can_go_forward(tab_id));

        let back2 = tree.go_back(tab_id).expect("go back to Blank");
        assert_eq!(back2.kind, ShellTabKind::Blank);
        assert!(!tree.can_go_back(tab_id));
        assert!(tree.can_go_forward(tab_id));

        let fwd1 = tree.go_forward(tab_id).expect("go forward to Intro Note");
        assert_eq!(
            fwd1.kind,
            ShellTabKind::View(TestRoute::Note("intro".to_string()))
        );

        tree.navigate_tab_in_place(
            tab_id,
            "Bookmark 42".to_string(),
            ShellTabKind::View(TestRoute::Bookmark(42)),
        );
        assert!(tree.can_go_back(tab_id));
        assert!(!tree.can_go_forward(tab_id));
    }

    #[test]
    fn test_badge_ancestor_rollup_and_alert_pills() {
        let mut tree = TabTree::<TestRoute>::new();
        let folder = tree.add_container(None, "Workspace".to_string());
        let child_a = tree.add_tab(
            Some(folder),
            "Inbox".to_string(),
            ShellTabKind::View(TestRoute::Note("inbox".to_string())),
        );
        let child_b = tree.add_tab(
            Some(folder),
            "Alerts".to_string(),
            ShellTabKind::View(TestRoute::Bookmark(7)),
        );

        tree.set_tab_badge(
            child_a,
            TabBadge {
                primary_count: 4,
                highlight_count: 1,
                highlight_label: Some("@me".to_string()),
                alert_label: None,
            },
        );
        tree.set_tab_badge(
            child_b,
            TabBadge {
                primary_count: 3,
                highlight_count: 2,
                highlight_label: Some("@me".to_string()),
                alert_label: Some("ERR".to_string()),
            },
        );

        tree.set_collapsed(folder, true);
        let flat = tree.flatten_visible();
        assert_eq!(flat.len(), 1);
        assert_eq!(flat[0].id, folder);
        assert_eq!(flat[0].total_primary_count, 7);
        assert_eq!(flat[0].total_highlight_count, 3);
        assert_eq!(
            flat[0].effective_highlight_label.as_deref(),
            Some("@me")
        );
    }

    #[test]
    fn test_private_sanitization_and_clean_session_roundtrip() {
        let mut tree = TabTree::<TestRoute>::new();
        let pub_tab = tree.add_tab(
            None,
            "Public Note".to_string(),
            ShellTabKind::View(TestRoute::Note("public".to_string())),
        );
        tree.navigate_tab_in_place(
            pub_tab,
            "Public Note v2".to_string(),
            ShellTabKind::View(TestRoute::Note("public-v2".to_string())),
        );
        let priv_tab = tree.add_private_tab(
            None,
            "Secret Note".to_string(),
            ShellTabKind::View(TestRoute::Note("secret".to_string())),
        );
        assert!(tree.get_node(priv_tab).unwrap().is_private);

        let (mut ws, _) =
            WindowWorkspace::from_single_tree(1u64, tree, WindowGeometry::default());
        let _ = ws.close_tab(priv_tab);
        assert_eq!(ws.private_closed_tabs().len(), 1);

        let json = ws.to_session_json().expect("serialize session");
        let (restored, _) =
            WindowWorkspace::<u64, TestRoute>::from_session_json(&json, || 1u64)
                .expect("load session");

        let restored_tree = restored.window(1).expect("primary window").tab_tree();
        assert_eq!(restored_tree.nodes.len(), 1);
        assert!(restored.private_closed_tabs().is_empty());
        assert!(restored_tree.can_go_back(pub_tab));
    }

    #[test]
    fn test_shell_keybind_compilation_and_input_blocking() {
        let compiled = CompiledKeybinds::<ShellCommand>::default();
        let indent_input =
            KeyPressInput::named(DomainNamedKey::ArrowLeft, DomainKeyCode::ArrowLeft).with_alt();
        assert_eq!(
            parse_action_with_compiled(&indent_input, false, &compiled),
            Some(ShellCommand::DecreaseIndent)
        );
        assert_eq!(
            parse_action_with_compiled(&indent_input, true, &compiled),
            None
        );
        let back_input = KeyPressInput::char("[", DomainKeyCode::BracketLeft).with_alt();
        assert_eq!(
            parse_action_with_compiled(&back_input, false, &compiled),
            Some(ShellCommand::NavigateBack)
        );

        let url_input = KeyPressInput::char("l", DomainKeyCode::KeyL).with_ctrl();
        assert_eq!(
            parse_action_with_compiled(&url_input, true, &compiled),
            Some(ShellCommand::FocusUrlInput)
        );

        let settings_input = KeyPressInput::char(",", DomainKeyCode::Comma).with_ctrl();
        assert_eq!(
            parse_action_with_compiled(&settings_input, false, &compiled),
            Some(ShellCommand::OpenSettings)
        );
    }

    #[test]
    fn test_multi_key_chord_sequence_and_collision_detection() {
        let specs = vec![
            PluginKeybindSpec {
                action_id: "jump_top".to_string(),
                label: "Jump to Top".to_string(),
                default_sequences: vec!["g g".to_string()],
                allow_while_input_focused: false,
                category: Some("Navigation".to_string()),
                scope: KeybindScope::Tab,
            },
            PluginKeybindSpec {
                action_id: "next_item".to_string(),
                label: "Next Item".to_string(),
                default_sequences: vec!["j".to_string()],
                allow_while_input_focused: false,
                category: Some("Navigation".to_string()),
                scope: KeybindScope::Tab,
            },
            PluginKeybindSpec {
                action_id: "collide_tab".to_string(),
                label: "Colliding Action".to_string(),
                default_sequences: vec!["Ctrl+t".to_string()],
                allow_while_input_focused: true,
                category: None,
                scope: KeybindScope::Tab,
            },
        ];

        let compiled = CompiledPluginKeybinds::compile(&specs, &HashMap::new());
        let shell_compiled = CompiledKeybinds::<ShellCommand>::default();
        let collisions = compiled.detect_shell_collisions("demo", &shell_compiled);
        assert_eq!(collisions.len(), 1);
        assert_eq!(collisions[0].plugin_action_id, "collide_tab");
        assert_eq!(collisions[0].shell_command, ShellCommand::NewTab);

        let mut seq_state = KeySequenceState::default();
        let g_key = KeyPressInput::char("g", DomainKeyCode::KeyG);
        let j_key = KeyPressInput::char("j", DomainKeyCode::KeyJ);

        // First 'g' enters PendingPrefix; 'j' aborts prefix and immediately matches 'next_item'
        assert_eq!(
            compiled.match_input("demo", &g_key, false, &mut seq_state),
            SequenceMatchOutcome::PendingPrefix
        );
        assert_eq!(
            compiled.match_input("demo", &j_key, false, &mut seq_state),
            SequenceMatchOutcome::Matched("next_item".to_string())
        );

        // Two consecutive 'g' presses complete 'g g' -> 'jump_top'
        assert_eq!(
            compiled.match_input("demo", &g_key, false, &mut seq_state),
            SequenceMatchOutcome::PendingPrefix
        );
        assert_eq!(
            compiled.match_input("demo", &g_key, false, &mut seq_state),
            SequenceMatchOutcome::Matched("jump_top".to_string())
        );
        assert!(seq_state.pending.is_empty());
    }

    #[test]
    fn test_plugin_theme_override_and_sidebar_lock_resolution() {
        let mut settings = ShellSettings {
            theme: "dark".to_string(),
            ..Default::default()
        };
        settings
            .plugin_themes
            .insert("x".to_string(), PluginThemeOverride::preset(ThemePreset::LightsOut));
        settings.plugin_themes.insert(
            "chan".to_string(),
            PluginThemeOverride::preset(ThemePreset::YotsubaB),
        );

        // Adaptive whole-window mode (default): both chrome and content adopt active plugin's theme
        assert_eq!(
            settings.resolve_content_colors(Some("x")),
            ThemePreset::LightsOut.colors()
        );
        assert_eq!(
            settings.resolve_chrome_colors(Some("x")),
            ThemePreset::LightsOut.colors()
        );
        assert_eq!(
            settings.resolve_chrome_colors(Some("chan")),
            ThemePreset::YotsubaB.colors()
        );

        // Keep sidebar on global theme toggle: chrome stays Dark while content uses plugin override
        settings.keep_sidebar_global_theme = true;
        assert_eq!(
            settings.resolve_chrome_colors(Some("chan")),
            ThemePreset::Dark.colors()
        );
        assert_eq!(
            settings.resolve_content_colors(Some("chan")),
            ThemePreset::YotsubaB.colors()
        );
    }

    #[test]
    fn test_cli_parsing_standalone_vs_multi_plugin_and_feed_sorting() {
        let chan_subs = &["download", "screenshot", "rescan", "rebuild-db"][..];

        // Standalone mode (`scry-chan`)
        let parsed_dl = parse_shell_cli_args(
            ["download", "https://boards.4chan.org/g/thread/123"],
            Some(("chan", chan_subs)),
            &[],
        )
        .unwrap();
        assert_eq!(
            parsed_dl,
            ParsedShellCli::PluginSubcommand {
                plugin_id: "chan".to_string(),
                subcommand: "download".to_string(),
                args: vec!["https://boards.4chan.org/g/thread/123".to_string()],
            }
        );

        let parsed_gui = parse_shell_cli_args(
            ["--private-tab", "https://boards.4chan.org/g/"],
            Some(("chan", chan_subs)),
            &[],
        )
        .unwrap();
        assert_eq!(
            parsed_gui,
            ParsedShellCli::GuiLaunch(ExternalOpenRequest {
                urls: vec!["https://boards.4chan.org/g/".to_string()],
                new_window: false,
                private_tab: true,
                private_window: false,
                background: false,
                profile_dir: None,
            })
        );

        // Multi-plugin mode (`scry`)
        let multi_subs = &[("chan", chan_subs)][..];
        let parsed_scry_sub = parse_shell_cli_args(
            ["chan", "rescan"],
            None,
            multi_subs,
        )
        .unwrap();
        assert_eq!(
            parsed_scry_sub,
            ParsedShellCli::PluginSubcommand {
                plugin_id: "chan".to_string(),
                subcommand: "rescan".to_string(),
                args: Vec::new(),
            }
        );

        let parsed_scry_url = parse_shell_cli_args(
            ["--background", "https://x.com/rustlang"],
            None,
            multi_subs,
        )
        .unwrap();
        assert_eq!(
            parsed_scry_url,
            ParsedShellCli::GuiLaunch(ExternalOpenRequest {
                urls: vec!["https://x.com/rustlang".to_string()],
                new_window: false,
                private_tab: false,
                private_window: false,
                background: true,
                profile_dir: None,
            })
        );

        // FeedItem sorting
        let mut items = vec![
            FeedItem {
                id: "1".to_string(),
                plugin_id: "chan".to_string(),
                plugin_badge: "🍀".to_string(),
                source_tab_id: 1,
                source_label: "/g/".to_string(),
                author: None,
                title: None,
                body_summary: "older".to_string(),
                timestamp_unix: 100,
                timestamp_display: "100".to_string(),
                thumbnail_path: None,
                is_unread: false,
                is_highlighted: false,
                target_url: "https://boards.4chan.org/g/".to_string(),
                ..Default::default()
            },
            FeedItem {
                id: "2".to_string(),
                plugin_id: "notes".to_string(),
                plugin_badge: "📝".to_string(),
                source_tab_id: 2,
                source_label: "Notes".to_string(),
                author: None,
                title: Some("Newer".to_string()),
                body_summary: "newer".to_string(),
                timestamp_unix: 200,
                timestamp_display: "200".to_string(),
                thumbnail_path: None,
                is_unread: true,
                is_highlighted: false,
                target_url: "note:2".to_string(),
                ..Default::default()
            },
        ];
        sort_feed_items_chronologically(&mut items, true);
        assert_eq!(items[0].id, "2");
        sort_feed_items_chronologically(&mut items, false);
        assert_eq!(items[0].id, "1");
    }

    #[test]
    fn test_tree_drag_drop_ancestor_promotion_and_closed_history() {
        let mut tree = TabTree::<TestRoute>::new();
        let t1 = tree.add_tab(
            None,
            "Root A".to_string(),
            ShellTabKind::View(TestRoute::Note("a".to_string())),
        );
        let t2 = tree.add_tab(
            Some(t1),
            "Child B".to_string(),
            ShellTabKind::View(TestRoute::Note("b".to_string())),
        );
        let t3 = tree.add_tab(
            None,
            "Root C".to_string(),
            ShellTabKind::View(TestRoute::Bookmark(3)),
        );

        assert!(tree.drop_into(t1, t2));
        assert_eq!(tree.get_node(t2).unwrap().parent_id, None);
        assert_eq!(tree.get_node(t2).unwrap().children, vec![t1]);
        assert_eq!(tree.get_node(t1).unwrap().parent_id, Some(t2));

        assert!(tree.increase_indent(t3));
        assert_eq!(tree.get_node(t3).unwrap().parent_id, Some(t2));
        assert!(tree.decrease_indent(t3));
        assert_eq!(tree.get_node(t3).unwrap().parent_id, None);

        let (mut ws, _) =
            WindowWorkspace::from_single_tree(1u64, tree, WindowGeometry::default());
        let _ = ws.close_tab(t2);
        assert_eq!(ws.closed_tabs().len(), 1);
        assert_eq!(ws.closed_tabs()[0].descendant_count(), 1);
        let reopen_fx = ws.reopen_closed_tab(1u64, None);
        assert_eq!(reopen_fx.affected_tab, Some(t2));
        assert_eq!(ws.get_tab(t1).unwrap().parent_id, Some(t2));
    }

    #[test]
    fn test_focus_or_open_respects_privacy_and_replaces_blank_tab() {
        let mut tree = TabTree::<TestRoute>::new();
        let pub_note = tree.add_tab(
            None,
            "Shared Note".to_string(),
            ShellTabKind::View(TestRoute::Note("shared".to_string())),
        );
        let blank_tab = tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        assert_eq!(tree.nodes.len(), 2);

        let out = tree.apply_nav_action(
            Some(blank_tab),
            NavAction::FocusOrOpen {
                title: "Shared Note".to_string(),
                route: TestRoute::Note("shared".to_string()),
                focus: true,
            },
            PartialEq::eq,
        );
        assert!(out.was_existing);
        assert_eq!(out.tab_id, pub_note);
        assert_eq!(tree.nodes.len(), 1);

        let priv_blank = tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        let priv_out = tree.apply_nav_action(
            Some(priv_blank),
            NavAction::FocusOrOpen {
                title: "Shared Note".to_string(),
                route: TestRoute::Note("shared".to_string()),
                focus: true,
            },
            PartialEq::eq,
        );
        assert!(!priv_out.was_existing);
        assert_eq!(priv_out.tab_id, priv_blank);
        assert!(tree.get_node(priv_blank).unwrap().is_private);
    }

    #[test]
    fn test_settings_bundle_roundtrip_and_window_size_normalization() {
        let mut shell = ShellSettings {
            theme: "catppuccin_mocha".to_string(),
            keep_sidebar_global_theme: true,
            settings_window_width: 200.0,
            settings_window_height: 150.0,
            ..ShellSettings::default()
        };
        shell
            .plugin_themes
            .insert("chan".to_string(), PluginThemeOverride {
                theme: "yotsuba_b".to_string(),
                custom_colors: None,
            });

        let mut plugins = HashMap::new();
        plugins.insert(
            "chan".to_string(),
            serde_json::json!({ "post_font_scale": 1.25 }),
        );
        plugins.insert(
            "uncompiled_future_plugin".to_string(),
            serde_json::json!({ "custom_flag": true }),
        );

        let bundle = SettingsBundle::new(shell, plugins);
        assert_eq!(bundle.version, SETTINGS_BUNDLE_VERSION);
        assert_eq!(bundle.shell.settings_window_width, MIN_SETTINGS_WINDOW_WIDTH);
        assert_eq!(bundle.shell.settings_window_height, MIN_SETTINGS_WINDOW_HEIGHT);

        let json = bundle.to_json_pretty().expect("serialize bundle");
        let parsed = SettingsBundle::from_json_str(&json).expect("deserialize bundle");
        assert_eq!(parsed, bundle);
        assert!(parsed.plugins.contains_key("uncompiled_future_plugin"));
        assert!(SettingsBundle::from_json_str("not json").is_err());
        assert!(SettingsBundle::from_json_str("[1, 2, 3]").is_err());
    }

    #[test]
    fn test_photon_and_light_preset_tokens_and_cli_flags() {
        assert_eq!(ThemePreset::from_id("photon"), Some(ThemePreset::Photon));
        assert!(ThemePreset::ALL.contains(&ThemePreset::Photon));
        for (alias, expected) in [
            ("tokyo_night", ThemePreset::TokyoNight),
            ("tokyo-night", ThemePreset::TokyoNight),
            ("tokyonight", ThemePreset::TokyoNight),
            ("arc_dark", ThemePreset::ArcDark),
            ("arc-dark", ThemePreset::ArcDark),
            ("arcdark", ThemePreset::ArcDark),
        ] {
            assert_eq!(ThemePreset::from_id(alias), Some(expected));
        }
        assert!(ThemePreset::ALL.contains(&ThemePreset::TokyoNight));
        assert!(ThemePreset::ALL.contains(&ThemePreset::ArcDark));
        for &preset in ThemePreset::ALL {
            let colors = preset.colors();
            for &(field, _) in CustomColors::FIELD_NAMES {
                let raw = colors.get_field(field).expect("known CustomColors field");
                assert!(
                    parse_hex_rgba(raw).is_some(),
                    "preset {} field {} must be valid hex, got {raw}",
                    preset.id(),
                    field
                );
            }
        }
        let light = ThemePreset::Light.colors();
        assert_eq!(light.bg_base, "#f5f6fa");
        assert_eq!(light.bg_surface, "#ffffff");
        assert_eq!(light.bg_card, "#eef0f6");
        assert_eq!(light.accent, "#2f56b8");
        assert_eq!(light.match_highlight, "#f0b030");

        let parsed = parse_shell_cli_args(
            ["-n", "--profile-dir", "/tmp/custom-prof", "note:hello"],
            None,
            &[("chan", &["rescan"])],
        )
        .expect("parse -n and --profile-dir");
        assert_eq!(
            parsed,
            ParsedShellCli::GuiLaunch(ExternalOpenRequest {
                urls: vec!["note:hello".to_string()],
                new_window: true,
                private_tab: false,
                private_window: false,
                background: false,
                profile_dir: Some(std::path::PathBuf::from("/tmp/custom-prof")),
            })
        );

        let (dir, rest) = strip_profile_dir_args(["--profile-dir=/tmp/prof2", "chan", "rescan"])
            .expect("strip --profile-dir=");
        assert_eq!(dir, Some(std::path::PathBuf::from("/tmp/prof2")));
        assert_eq!(rest, vec!["chan".to_string(), "rescan".to_string()]);
    }

    #[test]
    fn test_exclusive_keybind_assignment_removes_intra_scope_conflicts() {
        let mut shell_binds = HashMap::new();
        assign_shell_keybind_exclusive(
            &mut shell_binds,
            "toggle_sidebar",
            vec!["Ctrl+l".to_string()],
        );
        assert_eq!(
            shell_binds.get("focus_url_input").cloned(),
            Some(Vec::<String>::new()),
            "Ctrl+l must be stripped from default focus_url_input when claimed by toggle_sidebar"
        );
        assign_shell_keybind_exclusive(
            &mut shell_binds,
            "open_settings",
            vec!["Ctrl+l".to_string()],
        );
        assert_eq!(
            shell_binds.get("toggle_sidebar").cloned(),
            Some(Vec::<String>::new()),
            "Ctrl+l must also be stripped from previously customized toggle_sidebar"
        );
        let compiled = CompiledKeybinds::<ShellCommand>::compile(&shell_binds);
        assert_eq!(
            compiled.get(&KeybindChord::parse("Ctrl+l").unwrap()),
            Some(ShellCommand::OpenSettings)
        );

        let specs = vec![
            PluginKeybindSpec {
                action_id: "act_a".to_string(),
                label: "Action A".to_string(),
                default_sequences: vec!["g g".to_string()],
                allow_while_input_focused: false,
                category: None,
                scope: KeybindScope::Tab,
            },
            PluginKeybindSpec {
                action_id: "act_b".to_string(),
                label: "Action B".to_string(),
                default_sequences: vec!["G".to_string()],
                allow_while_input_focused: false,
                category: None,
                scope: KeybindScope::Tab,
            },
        ];
        let mut plugin_binds = HashMap::new();
        assign_plugin_keybind_exclusive(
            &mut plugin_binds,
            &specs,
            "act_b",
            vec!["g g".to_string()],
        );
        assert_eq!(
            plugin_binds.get("act_a").cloned(),
            Some(Vec::<String>::new())
        );
        assign_plugin_keybind_exclusive(
            &mut plugin_binds,
            &specs,
            "act_a",
            vec!["g g".to_string()],
        );
        assert_eq!(
            plugin_binds.get("act_b").cloned(),
            Some(Vec::<String>::new())
        );
    }

    #[test]
    fn test_keybind_csv_validation_and_custom_color_groups() {
        assert_eq!(parse_shell_chord_csv("  "), Ok(Vec::new()));
        assert_eq!(
            parse_shell_chord_csv("Ctrl+t, Alt+Left"),
            Ok(vec!["Ctrl+t".to_string(), "Alt+Left".to_string()])
        );
        assert!(parse_shell_chord_csv("Ctrl+").is_err());
        assert!(parse_shell_chord_csv("Ctrl+t, ").is_err());

        assert_eq!(parse_plugin_sequence_csv(""), Ok(Vec::new()));
        assert_eq!(
            parse_plugin_sequence_csv("g g, Ctrl+k Ctrl+c"),
            Ok(vec!["g g".to_string(), "Ctrl+k Ctrl+c".to_string()])
        );
        assert!(parse_plugin_sequence_csv("g g, ").is_err());
        assert!(parse_plugin_sequence_csv("Ctrl+").is_err());

        let total_grouped_fields: usize = CustomColors::GROUPS.iter().map(|(_, g)| g.len()).sum();
        assert_eq!(total_grouped_fields, CustomColors::FIELD_NAMES.len());
        assert_eq!(
            CustomColors::normalize_hex_color("1A2B3C"),
            Some("#1a2b3c".to_string())
        );
        assert_eq!(
            CustomColors::normalize_hex_color("#aabbccdd"),
            Some("#aabbccdd".to_string())
        );
        assert_eq!(parse_hex_rgba("#1A2B3C"), Some([0x1a, 0x2b, 0x3c, 0xff]));
        assert_eq!(parse_hex_rgba("aabbcc80"), Some([0xaa, 0xbb, 0xcc, 0x80]));
        assert_eq!(parse_hex_rgba("#123"), None);
        assert!(CustomColors::normalize_hex_color("#123").is_none());
        assert!(CustomColors::normalize_hex_color("#zzzzzz").is_none());
    }

    #[test]
    fn test_card_width_mode_serde_and_two_slice_virtual_stream_plan() {
        // 1. CardWidthMode defaults to Tight and round-trips snake_case JSON compatible with ChanPlugin
        assert_eq!(CardWidthMode::default(), CardWidthMode::Tight);
        assert_eq!(DEFAULT_CARD_MAX_WIDTH, 760);
        for (mode, expected_json) in [
            (CardWidthMode::Tight, "\"tight\""),
            (CardWidthMode::Fixed, "\"fixed\""),
            (CardWidthMode::Expand, "\"expand\""),
        ] {
            let encoded = serde_json::to_string(&mode).expect("serialize CardWidthMode");
            assert_eq!(encoded, expected_json);
            let decoded: CardWidthMode =
                serde_json::from_str(expected_json).expect("deserialize CardWidthMode");
            assert_eq!(decoded, mode);
        }

        // 2. <= 80 items mounts 0..n unvirtualized with zero spacers
        let small_heights = vec![100.0; 80];
        let small_plan = compute_virtual_stream_plan(&small_heights, 500.0, 700.0, Some(10));
        assert_eq!(small_plan.first_range, 0..80);
        assert_eq!(small_plan.second_range, None);
        assert_eq!(small_plan.top_spacer_px, 0.0);
        assert_eq!(small_plan.middle_spacer_px, 0.0);
        assert_eq!(small_plan.bottom_spacer_px, 0.0);
        assert_eq!(small_plan.mounted_count(), 80);

        // 3. > 80 items (320 cards, each 100px tall + 12px spacing => total height = 320*100 + 319*12 = 35828px)
        let heights = vec![100.0; 320];
        let expected_total_h = 320.0 * 100.0 + 319.0 * 12.0;

        // Scroll near top (0.0), focus near bottom (index 290): produces two distinct chunked slices
        let split_plan = compute_virtual_stream_plan(&heights, 0.0, 700.0, Some(290));
        assert_eq!(split_plan.first_range.start, 0);
        assert_eq!(split_plan.first_range.end % VIRTUAL_STREAM_CHUNK_SIZE, 0);
        assert_eq!(split_plan.top_spacer_px, 0.0);
        let second = split_plan
            .second_range
            .clone()
            .expect("distant focus produces second slice");
        assert!(second.contains(&290));
        assert_eq!(second.start % VIRTUAL_STREAM_CHUNK_SIZE, 0);
        assert!(split_plan.middle_spacer_px > 0.0);
        assert!(split_plan.bottom_spacer_px >= 0.0);
        assert!(split_plan.mounted_count() < 128);

        // Exact height conservation: spacers + mounted card heights + inter-element gaps == expected_total_h
        let mounted_count = split_plan.mounted_count();
        let mounted_cards_h = (mounted_count as f32) * 100.0;
        let element_count = mounted_count
            + usize::from(split_plan.top_spacer_px > 0.0)
            + usize::from(split_plan.middle_spacer_px > 0.0)
            + usize::from(split_plan.bottom_spacer_px > 0.0);
        let gaps_h = (element_count.saturating_sub(1) as f32) * 12.0;
        let reconstructed_h = split_plan.top_spacer_px
            + split_plan.middle_spacer_px
            + split_plan.bottom_spacer_px
            + mounted_cards_h
            + gaps_h;
        assert!(
            (reconstructed_h - expected_total_h).abs() < 0.01,
            "reconstructed_h={} vs expected_total_h={}",
            reconstructed_h,
            expected_total_h
        );

        // When focus is inside/adjacent to viewport slice, slices merge into one with zero middle spacer
        let merged_plan = compute_virtual_stream_plan(&heights, 0.0, 700.0, Some(12));
        assert_eq!(merged_plan.second_range, None);
        assert_eq!(merged_plan.middle_spacer_px, 0.0);
        assert!(merged_plan.contains(12));
        assert!(!merged_plan.contains(250));

        // 4. FeedItem::stable_u64_key is deterministic, distinct across items, and below sentinel range
        let item_a = FeedItem {
            id: "101".to_string(),
            plugin_id: "chan".to_string(),
            plugin_badge: "🍀".to_string(),
            source_tab_id: 3,
            source_label: "/g/".to_string(),
            author: None,
            title: None,
            body_summary: "hello".to_string(),
            timestamp_unix: 1,
            timestamp_display: "1".to_string(),
            thumbnail_path: None,
            is_unread: false,
            is_highlighted: false,
            target_url: "https://boards.4chan.org/g/thread/101".to_string(),
            ..Default::default()
        };
        let mut item_b = item_a.clone();
        item_b.id = "102".to_string();
        assert_eq!(item_a.stable_u64_key(), item_a.stable_u64_key());
        assert_ne!(item_a.stable_u64_key(), item_b.stable_u64_key());
        assert!(item_a.stable_u64_key() < VIRTUAL_STREAM_SENTINEL_START);
        assert!(item_b.stable_u64_key() < VIRTUAL_STREAM_SENTINEL_START);
    }

    #[test]
    fn test_virtual_stream_scroll_deadband_and_symmetrical_viewport_focus_clamping() {
        // 40 cards, each 100px tall, 12px spacing, 16px top/bottom padding
        let heights = vec![100.0; 40];
        let total_content_h = 32.0 + 40.0 * 100.0 + 39.0 * 12.0; // 4496.0 + 32 = 4500.0

        let mut stream = VirtualStream::<u64>::default();
        assert_eq!(stream.focused_idx, 0);
        assert_eq!(stream.sub_focus, None);

        // Initial viewport setup at top (0.0, viewport_h = 500.0)
        stream.scroll_y = 100.0;
        stream.viewport_width = 900.0;
        stream.viewport_height = 500.0;
        stream.content_height = total_content_h;

        // 1. Sub-deadband jitter (< 0.5px scroll delta, < 1.0px dimension delta) away from boundaries is ignored
        assert!(stream.is_within_scroll_deadband(100.3, 900.4, 500.2, total_content_h));
        // Snapping to top boundary (0.0) or moving >= 0.5px is NOT ignored by deadband
        assert!(!stream.is_within_scroll_deadband(0.0, 900.0, 500.0, total_content_h));
        assert!(!stream.is_within_scroll_deadband(100.6, 900.0, 500.0, total_content_h));
        assert!(!stream.is_within_scroll_deadband(100.0, 920.0, 500.0, total_content_h));

        // 2. Symmetrical focus clamping on downward scroll:
        // Start focused at card 0 with an intra-card sub_focus set.
        stream.focused_idx = 0;
        stream.sub_focus = Some(42);
        stream.scroll_y = 0.0;
        // At scroll_y = 0, card 0 [16..116] is substantially visible -> focus & sub_focus unchanged
        assert!(!stream.clamp_focus_to_viewport(&heights, 12.0, 16.0));
        assert_eq!(stream.focused_idx, 0);
        assert_eq!(stream.sub_focus, Some(42));

        // Scroll down to y = 1150.0 (viewport [1150..1650]):
        // Card k occupies [16 + 112*k .. 116 + 112*k]:
        //   k = 10 -> [1136 .. 1236] (overlap = 86px >= 50px -> first substantially visible card!)
        stream.scroll_y = 1150.0;
        assert!(stream.clamp_focus_to_viewport(&heights, 12.0, 16.0));
        assert_eq!(stream.focused_idx, 10);
        assert_eq!(
            stream.sub_focus, None,
            "Clamping focus to viewport must clear offscreen intra-card sub_focus"
        );

        // 3. Symmetrical focus clamping on upward scroll:
        // Focus is now at card 20 ([2256..2356]), and user scrolls UP to y = 500.0 (viewport [500..1000]).
        // Since cur_center (2306) > vp_center (750), clamping scans backward (`rfind`) to the last
        // substantially visible card near the bottom of [500..1000]:
        //   k = 8 -> [912 .. 1012] (overlap = 88px >= 50px!)
        //   k = 9 -> [1024 .. 1124] (overlap = 0px)
        stream.focused_idx = 20;
        stream.scroll_y = 500.0;
        assert!(stream.clamp_focus_to_viewport(&heights, 12.0, 16.0));
        assert_eq!(stream.focused_idx, 8);

        // 4. Programmatic scroll suppression prevents clamping on the next scroll tick
        stream.focused_idx = 35;
        stream.suppress_next_scroll_focus_clamp = true;
        let out = stream.on_scrolled(
            ScrollViewportMetrics {
                scroll_y: 200.0,
                viewport_y: 48.0,
                viewport_width: 900.0,
                viewport_height: 500.0,
                content_height: total_content_h,
            },
            &heights,
            12.0,
            16.0,
        );
        assert!(out.accepted);
        assert!(!out.focus_clamped);
        assert_eq!(stream.focused_idx, 35);
        assert!(!stream.suppress_next_scroll_focus_clamp);
    }

    #[test]
    fn test_virtual_stream_item_expansion_state_and_plan_hydration_ranges() {
        // 1. StreamItemKey clamps raw item keys below VIRTUAL_STREAM_SENTINEL_START
        let sentinel_key = StreamItemKey::<Vec<u64>>::root(u64::MAX);
        assert_eq!(sentinel_key.item_key, VIRTUAL_STREAM_SENTINEL_START - 1);
        assert_eq!(sentinel_key.sub_key, None);

        // 2. Per-item root and intra-card SubKey media & tall-body expansion state + deterministic hash
        let mut stream = VirtualStream::<Vec<u64>>::new();
        let initial_hash = stream.expansion_state_hash();
        assert!(!stream.is_root_media_expanded(101));
        assert!(!stream.is_root_body_expanded(101));

        // Toggle root media on item 101 and sub-item media on (101, [101, 205])
        assert!(stream.toggle_media_expanded(101, None));
        assert!(stream.is_root_media_expanded(101));
        assert!(!stream.is_media_expanded(101, Some(&vec![101, 205])));

        assert!(stream.toggle_media_expanded(101, Some(vec![101, 205])));
        assert!(stream.is_media_expanded(101, Some(&vec![101, 205])));
        let media_hash = stream.expansion_state_hash();
        assert_ne!(media_hash, initial_hash);

        // Toggle tall-body expansion on item 102
        assert!(stream.toggle_body_expanded(102, None));
        assert!(stream.is_root_body_expanded(102));
        let both_hash = stream.expansion_state_hash();
        assert_ne!(both_hash, media_hash);

        // Order-independent hash: a second stream expanding in reverse order yields the identical hash
        let mut stream_rev = VirtualStream::<Vec<u64>>::new();
        assert!(stream_rev.toggle_body_expanded(102, None));
        assert!(stream_rev.toggle_media_expanded(101, Some(vec![101, 205])));
        assert!(stream_rev.toggle_media_expanded(101, None));
        assert_eq!(stream_rev.expansion_state_hash(), both_hash);

        // Collapsing all expanded items restores initial hash
        assert!(!stream.toggle_media_expanded(101, None));
        assert!(!stream.toggle_media_expanded(101, Some(vec![101, 205])));
        assert!(!stream.toggle_body_expanded(102, None));
        assert_eq!(stream.expansion_state_hash(), initial_hash);

        // Bulk body expand/collapse helper
        stream.set_all_bodies_expanded([201, 202, 203], true);
        assert!(stream.is_root_body_expanded(201));
        assert!(stream.is_root_body_expanded(203));
        stream.set_all_bodies_expanded([201, 202], false);
        assert!(!stream.is_root_body_expanded(201));
        assert!(stream.is_root_body_expanded(203));

        // 3. Unified buffer-hydration ranges match VirtualStreamPlan's mounted slices 1:1
        let small_heights = vec![96.0; 50];
        let small_plan = compute_virtual_stream_plan(&small_heights, 0.0, 700.0, Some(5));
        assert_eq!(small_plan.hydration_ranges(), [Some(0..50), None]);
        let small_hydrated: Vec<usize> = small_plan.hydration_indices().collect();
        let small_mounted: Vec<usize> = small_plan.mounted_indices().collect();
        assert_eq!(small_hydrated, small_mounted);

        let large_heights = vec![100.0; 320];
        let split_plan = compute_virtual_stream_plan(&large_heights, 0.0, 700.0, Some(290));
        let [first_hyd, second_hyd] = split_plan.hydration_ranges();
        assert_eq!(first_hyd, Some(split_plan.first_range.clone()));
        assert_eq!(second_hyd, split_plan.second_range.clone());
        let split_hydrated: Vec<usize> = split_plan.hydration_indices().collect();
        let split_mounted: Vec<usize> = split_plan.mounted_indices().collect();
        assert_eq!(split_hydrated, split_mounted);
        assert!(split_plan.is_hydrated(0));
        assert!(split_plan.is_hydrated(290));
        assert!(!split_plan.is_hydrated(150));

        // Geometry lookahead covers focus +/- 64, scroll-ratio +/- 64, and tail 48 items
        assert!(is_within_geometry_lookahead(290, 400, Some(290), 0.0, 40_000.0));
        assert!(is_within_geometry_lookahead(380, 400, Some(10), 0.0, 40_000.0));
        assert!(!is_within_geometry_lookahead(180, 400, Some(10), 0.0, 40_000.0));
    }

    #[test]
    fn test_default_stream_keybind_specs_and_virtual_stream_navigation_and_search() {
        // 1. default_stream_keybind_specs compiles cleanly with zero ShellCommand collisions
        let specs = default_stream_keybind_specs();
        let compiled = CompiledPluginKeybinds::compile(&specs, &HashMap::new());
        let shell_compiled = CompiledKeybinds::<ShellCommand>::default();
        assert!(
            compiled
                .detect_shell_collisions("__unified_feed__", &shell_compiled)
                .is_empty(),
            "default_stream_keybind_specs must have zero ShellCommand collisions"
        );

        let mut seq_state = KeySequenceState::default();
        let j_key = KeyPressInput::char("j", DomainKeyCode::KeyJ);
        let down_key = KeyPressInput::named(DomainNamedKey::ArrowDown, DomainKeyCode::ArrowDown);
        let k_key = KeyPressInput::char("k", DomainKeyCode::KeyK);
        let up_key = KeyPressInput::named(DomainNamedKey::ArrowUp, DomainKeyCode::ArrowUp);
        let g_key = KeyPressInput::char("g", DomainKeyCode::KeyG);
        let home_key = KeyPressInput::named(DomainNamedKey::Home, DomainKeyCode::Home);
        let cap_g_key = KeyPressInput::char("G", DomainKeyCode::KeyG).with_shift();
        let end_key = KeyPressInput::named(DomainNamedKey::End, DomainKeyCode::End);
        let enter_key = KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter);
        let o_key = KeyPressInput::char("o", DomainKeyCode::KeyO);

        for (inp, expected) in [
            (&j_key, STREAM_ACTION_NEXT),
            (&down_key, STREAM_ACTION_SCROLL_DOWN),
            (&k_key, STREAM_ACTION_PREV),
            (&up_key, STREAM_ACTION_SCROLL_UP),
            (&g_key, STREAM_ACTION_TOP),
            (&home_key, STREAM_ACTION_TOP),
            (&cap_g_key, STREAM_ACTION_BOTTOM),
            (&end_key, STREAM_ACTION_BOTTOM),
            (&enter_key, STREAM_ACTION_ACTIVATE),
            (&o_key, STREAM_ACTION_ACTIVATE),
        ] {
            assert_eq!(
                compiled.match_input("__unified_feed__", inp, false, &mut seq_state),
                SequenceMatchOutcome::Matched(expected.to_string())
            );
            assert_eq!(
                compiled.match_input("__unified_feed__", inp, true, &mut seq_state),
                SequenceMatchOutcome::None,
                "Stream keybind {expected} must be blocked while a text input is focused"
            );
        }

        // 2. FeedItem case-insensitive matching across title, author, body_summary, and source_label
        let make_item = |id: &str, title: Option<&str>, author: Option<&str>, body: &str, src: &str| {
            FeedItem {
                id: id.to_string(),
                plugin_id: "demo".to_string(),
                plugin_badge: "📰".to_string(),
                source_tab_id: 1,
                source_label: src.to_string(),
                author: author.map(str::to_string),
                title: title.map(str::to_string),
                body_summary: body.to_string(),
                timestamp_unix: 100,
                timestamp_display: "12:00".to_string(),
                thumbnail_path: None,
                is_unread: false,
                is_highlighted: false,
                target_url: format!("demo://{id}"),
                ..Default::default()
            }
        };
        let feed = vec![
            make_item("0", Some("Compiler Architecture"), None, "plain body", "Tech"),
            make_item("1", None, Some("Ada Lovelace"), "analytical notes", "History"),
            make_item("2", None, None, "Virtualized Layout Engine", "Engineering"),
            make_item("3", None, None, "misc update", "CyberSecurity"),
        ];
        assert!(!feed[0].matches_query(""));
        assert!(!feed[0].matches_query("   "));
        assert!(feed[0].matches_query("compiler"));
        assert!(feed[1].matches_query("LOVELACE"));
        assert!(feed[2].matches_query("layout engine"));
        assert!(feed[3].matches_query("cybersec"));
        assert_eq!(
            matching_feed_item_indices(&feed, "e"),
            vec![0, 1, 2, 3]
        );
        assert_eq!(
            matching_feed_item_indices(&feed, "lovelace"),
            vec![1]
        );

        // 3. VirtualStream cursor navigation (flat + pre-order DFS sub_items) & wrap-around search stepping
        let mut stream = VirtualStream::<u64>::new();
        assert_eq!(
            stream.navigate_next(4, None),
            Some(StreamScrollTarget::FocusStep {
                index: 1,
                sub_key: None,
                is_down: true,
            })
        );
        assert_eq!(stream.focused_idx, 1);

        let sub_fn = |idx: usize| -> Vec<u64> {
            if idx == 1 { vec![101, 102] } else { Vec::new() }
        };
        assert_eq!(
            stream.navigate_next(4, Some(&sub_fn)),
            Some(StreamScrollTarget::FocusStep {
                index: 1,
                sub_key: Some(101),
                is_down: true,
            })
        );
        assert_eq!(
            stream.navigate_next(4, Some(&sub_fn)),
            Some(StreamScrollTarget::FocusStep {
                index: 1,
                sub_key: Some(102),
                is_down: true,
            })
        );
        assert_eq!(
            stream.navigate_next(4, Some(&sub_fn)),
            Some(StreamScrollTarget::FocusStep {
                index: 2,
                sub_key: None,
                is_down: true,
            })
        );
        assert_eq!(
            stream.navigate_prev(4, Some(&sub_fn)),
            Some(StreamScrollTarget::FocusStep {
                index: 1,
                sub_key: Some(102),
                is_down: false,
            })
        );

        assert_eq!(stream.navigate_bottom(4), Some(StreamScrollTarget::SnapEnd));
        assert_eq!(stream.focused_idx, 3);
        assert_eq!(stream.sub_focus, None);
        assert!(stream.suppress_next_scroll_focus_clamp);

        assert_eq!(stream.navigate_top(4), Some(StreamScrollTarget::SnapStart));
        assert_eq!(stream.focused_idx, 0);
        assert_eq!(stream.scroll_y, 0.0);

        // Wrap-around search match stepping across [2, 15, 280]
        stream.focused_idx = 2;
        stream.sub_focus = Some(999);
        assert_eq!(
            stream.step_search_match(&[2, 15, 280], true),
            Some(StreamScrollTarget::AlignEdge {
                index: 15,
                sub_key: None,
                align_top: true,
            })
        );
        assert_eq!(stream.focused_idx, 15);
        assert_eq!(stream.sub_focus, None);

        assert_eq!(
            stream.step_search_match(&[2, 15, 280], true),
            Some(StreamScrollTarget::AlignEdge {
                index: 280,
                sub_key: None,
                align_top: true,
            })
        );
        // Forward past 280 wraps around to 2
        assert_eq!(
            stream.step_search_match(&[2, 15, 280], true),
            Some(StreamScrollTarget::AlignEdge {
                index: 2,
                sub_key: None,
                align_top: true,
            })
        );
        // Backward before 2 wraps around to 280
        assert_eq!(
            stream.step_search_match(&[2, 15, 280], false),
            Some(StreamScrollTarget::AlignEdge {
                index: 280,
                sub_key: None,
                align_top: true,
            })
        );
        assert_eq!(stream.step_search_match(&[], true), None);
    }

    #[test]
    fn test_virtual_stream_media_expansion_modes_and_zoom_keybind() {
        // 1. STREAM_ACTION_ZOOM_MEDIA ('z') compiles in default_stream_keybind_specs with zero ShellCommand collisions
        let specs = default_stream_keybind_specs();
        let compiled = CompiledPluginKeybinds::compile(&specs, &HashMap::new());
        let shell_compiled = CompiledKeybinds::<ShellCommand>::default();
        assert!(
            compiled
                .detect_shell_collisions("__unified_feed__", &shell_compiled)
                .is_empty()
        );
        let mut seq_state = KeySequenceState::default();
        let z_key = KeyPressInput::char("z", DomainKeyCode::KeyZ);
        assert_eq!(
            compiled.match_input("__unified_feed__", &z_key, false, &mut seq_state),
            SequenceMatchOutcome::Matched(STREAM_ACTION_ZOOM_MEDIA.to_string())
        );
        assert_eq!(
            compiled.match_input("__unified_feed__", &z_key, true, &mut seq_state),
            SequenceMatchOutcome::None
        );

        // 2. MediaExpansionMode transitions: Thumbnail <-> Fit on toggle_media_expanded, Fit <-> FullResolution on toggle_media_zoom,
        //    and toggle_media_expanded from FullResolution collapses directly back to Thumbnail!
        let mut stream: VirtualStream<Vec<u64>> = VirtualStream::new();
        assert_eq!(
            stream.root_media_expansion_mode(500),
            MediaExpansionMode::Thumbnail
        );
        assert_eq!(stream.expansion_state_hash(), 0);

        // Normal toggle: Thumbnail -> Fit
        assert!(stream.toggle_media_expanded(500, None));
        assert_eq!(stream.root_media_expansion_mode(500), MediaExpansionMode::Fit);
        let fit_hash = stream.expansion_state_hash();
        assert_ne!(fit_hash, 0);

        // Zoom toggle: Fit -> FullResolution (1:1) with distinct geometry cache hash
        assert_eq!(
            stream.toggle_media_zoom(500, None),
            MediaExpansionMode::FullResolution
        );
        assert_eq!(
            stream.root_media_expansion_mode(500),
            MediaExpansionMode::FullResolution
        );
        assert!(stream.is_root_media_expanded(500));
        assert!(stream.is_root_media_zoomed(500));
        let zoom_hash = stream.expansion_state_hash();
        assert_ne!(zoom_hash, 0);
        assert_ne!(zoom_hash, fit_hash);

        // Zoom toggle again: FullResolution -> Fit
        assert_eq!(stream.toggle_media_zoom(500, None), MediaExpansionMode::Fit);
        assert_eq!(stream.root_media_expansion_mode(500), MediaExpansionMode::Fit);
        assert_eq!(stream.expansion_state_hash(), fit_hash);

        // Switch back to FullResolution, then normal left-click toggle -> collapses directly to Thumbnail!
        assert_eq!(
            stream.toggle_media_zoom(500, None),
            MediaExpansionMode::FullResolution
        );
        assert!(!stream.toggle_media_expanded(500, None));
        assert_eq!(
            stream.root_media_expansion_mode(500),
            MediaExpansionMode::Thumbnail
        );
        assert!(!stream.is_root_media_zoomed(500));
        assert_eq!(stream.expansion_state_hash(), 0);

        // Sub-item zoom toggle directly from Thumbnail -> FullResolution -> clear_expanded_media resets all
        assert_eq!(
            stream.toggle_media_zoom(500, Some(vec![500, 501])),
            MediaExpansionMode::FullResolution
        );
        assert_eq!(
            stream.media_expansion_mode(500, Some(&vec![500, 501])),
            MediaExpansionMode::FullResolution
        );
        stream.clear_expanded_media();
        assert_eq!(
            stream.media_expansion_mode(500, Some(&vec![500, 501])),
            MediaExpansionMode::Thumbnail
        );
        assert_eq!(stream.expansion_state_hash(), 0);
    }

    #[test]
    fn test_virtual_stream_subkey_dfs_sibling_cycling_align_body_and_bounds_clamping() {
        type Path = Vec<u64>;
        let mut stream: VirtualStream<Path> = VirtualStream::new();

        let sub_tree = |idx: usize| -> Vec<Path> {
            match idx {
                0 => vec![vec![100, 101], vec![100, 101, 102], vec![100, 103]],
                2 => vec![vec![300, 301]],
                _ => Vec::new(),
            }
        };

        // 1. Pre-order DFS j/k traversal across multi-level SubKey children
        let mut forward_visited = Vec::new();
        for _ in 0..6 {
            let target = stream
                .navigate_next(3, Some(&sub_tree))
                .expect("forward step target");
            forward_visited.push((stream.focused_idx, stream.sub_focus.clone(), target));
        }
        assert_eq!(
            forward_visited
                .iter()
                .map(|(i, s, _)| (*i, s.clone()))
                .collect::<Vec<_>>(),
            vec![
                (0, Some(vec![100, 101])),
                (0, Some(vec![100, 101, 102])),
                (0, Some(vec![100, 103])),
                (1, None),
                (2, None),
                (2, Some(vec![300, 301])),
            ]
        );
        assert_eq!(
            stream.navigate_next(3, Some(&sub_tree)),
            Some(StreamScrollTarget::SnapEnd)
        );

        let mut backward_visited = Vec::new();
        for _ in 0..6 {
            let target = stream
                .navigate_prev(3, Some(&sub_tree))
                .expect("backward step target");
            backward_visited.push((stream.focused_idx, stream.sub_focus.clone(), target));
        }
        assert_eq!(
            backward_visited
                .iter()
                .map(|(i, s, _)| (*i, s.clone()))
                .collect::<Vec<_>>(),
            vec![
                (2, None),
                (1, None),
                (0, Some(vec![100, 103])),
                (0, Some(vec![100, 101, 102])),
                (0, Some(vec![100, 101])),
                (0, None),
            ]
        );
        assert_eq!(
            stream.navigate_prev(3, Some(&sub_tree)),
            Some(StreamScrollTarget::SnapStart)
        );

        // 2. Intra-card sub-focus cycling (`navigate_sub_focus`) wraps None <-> children within focused_idx
        assert_eq!(stream.navigate_sub_focus(&[], true), None);
        let subs0 = sub_tree(0);
        assert_eq!(
            stream.navigate_sub_focus(&subs0, true),
            Some(StreamScrollTarget::FocusStep {
                index: 0,
                sub_key: Some(vec![100, 101]),
                is_down: true,
            })
        );
        assert_eq!(
            stream.navigate_sub_focus(&subs0, true),
            Some(StreamScrollTarget::FocusStep {
                index: 0,
                sub_key: Some(vec![100, 101, 102]),
                is_down: true,
            })
        );
        assert_eq!(
            stream.navigate_sub_focus(&subs0, true),
            Some(StreamScrollTarget::FocusStep {
                index: 0,
                sub_key: Some(vec![100, 103]),
                is_down: true,
            })
        );
        // Wrap back to root (None)
        assert_eq!(
            stream.navigate_sub_focus(&subs0, true),
            Some(StreamScrollTarget::FocusStep {
                index: 0,
                sub_key: None,
                is_down: true,
            })
        );
        // Reverse wrap from None -> last child
        assert_eq!(
            stream.navigate_sub_focus(&subs0, false),
            Some(StreamScrollTarget::FocusStep {
                index: 0,
                sub_key: Some(vec![100, 103]),
                is_down: false,
            })
        );

        // 3. Sub-card edge & body scroll alignment targets preserve active sub_focus
        assert_eq!(
            stream.align_focused(true),
            StreamScrollTarget::AlignEdge {
                index: 0,
                sub_key: Some(vec![100, 103]),
                align_top: true,
            }
        );
        assert_eq!(
            stream.align_focused_body(false),
            StreamScrollTarget::AlignBody {
                index: 0,
                sub_key: Some(vec![100, 103]),
                align_top: false,
            }
        );

        // 4. Sparse/filtered viewport bounds clamping (`clamp_focus_to_viewport_bounds`) clears sub_focus
        let sparse_bounds = vec![
            (0usize, 12.0f32, 312.0f32),
            (5usize, 324.0f32, 524.0f32),
            (12usize, 536.0f32, 736.0f32),
            (20usize, 748.0f32, 1048.0f32),
        ];
        stream.viewport_height = 400.0;
        stream.content_height = 1060.0;
        stream.scroll_y = 600.0; // viewport [600..1000]: card 0 is offscreen, card 12 [536..736] overlaps 136px >= 100px
        assert!(stream.clamp_focus_to_viewport_bounds(&sparse_bounds, 1060.0));
        assert_eq!(stream.focused_idx, 12);
        assert_eq!(stream.sub_focus, None);
    }

    #[test]
    fn test_feed_item_matches_query_regex_and_invalid_regex_literal_fallback() {
        let mk_item = |id: &str, title: Option<&str>, author: Option<&str>, body: &str, src: &str| {
            FeedItem {
                id: id.to_string(),
                plugin_id: "notes".to_string(),
                plugin_badge: "📝".to_string(),
                source_tab_id: 1,
                source_label: src.to_string(),
                author: author.map(str::to_string),
                title: title.map(str::to_string),
                body_summary: body.to_string(),
                timestamp_unix: 1000,
                timestamp_display: "now".to_string(),
                thumbnail_path: None,
                is_unread: false,
                is_highlighted: false,
                target_url: format!("note:{id}"),
                ..Default::default()
            }
        };

        let items = vec![
            mk_item(
                "1",
                Some("Architecture Spec v2"),
                Some("Alice"),
                "Covers VirtualStream and UniversalCard #402.",
                "note:arch",
            ),
            mk_item(
                "2",
                Some("Syntax Error Log"),
                Some("Bob"),
                "Parser reported [unclosed bracket and *leading star.",
                "note:errors",
            ),
            mk_item(
                "3",
                None,
                None,
                "Release 2026-11-18 shipped on tokio runtime.",
                "/g/ - Technology",
            ),
        ];

        // Case-insensitive regex across title, author, body_summary, and source_label
        assert_eq!(matching_feed_item_indices(&items, r"arch.*spec"), vec![0]);
        assert_eq!(matching_feed_item_indices(&items, r"#\d{3}"), vec![0]);
        assert_eq!(
            matching_feed_item_indices(&items, r"^(alice|bob)$"),
            vec![0, 1]
        );
        assert_eq!(
            matching_feed_item_indices(&items, r"\d{4}-\d{2}-\d{2}\s+shipped"),
            vec![2]
        );
        assert_eq!(matching_feed_item_indices(&items, r"^/g/\s+-\s+tech"), vec![2]);

        // Malformed regex syntax falls back gracefully to case-insensitive literal substring matching
        assert!(items[1].matches_query("[UNCLOSED"));
        assert_eq!(matching_feed_item_indices(&items, "[unclosed"), vec![1]);
        assert_eq!(matching_feed_item_indices(&items, "*leading"), vec![1]);
        assert_eq!(matching_feed_item_indices(&items, "(unclosed"), Vec::<usize>::new());
        assert_eq!(matching_feed_item_indices(&items, r"trailing\"), Vec::<usize>::new());
    }

    #[test]
    fn test_universal_card_spec_geometry_collapsible_metrics_and_dependency_purity() {
        use std::borrow::Cow;

        // 1. Cargo.toml must depend strictly on serde and serde_json only
        let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let manifest = std::fs::read_to_string(&manifest_path).expect("read scry-core Cargo.toml");
        let deps_section = manifest
            .split("[dependencies]")
            .nth(1)
            .expect("dependencies section")
            .split("\n[")
            .next()
            .expect("dependencies block");
        for line in deps_section.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let dep_name = trimmed.split(['=', '.']).next().unwrap().trim();
            assert!(
                dep_name == "serde" || dep_name == "serde_json",
                "scry-core must only depend on serde and serde_json, found '{dep_name}'"
            );
        }

        // 2. CollapsibleMetrics & compute_collapsible_metrics
        assert_eq!(
            compute_collapsible_metrics(120.0, 22.0, 200.0, 6.0, false),
            (false, 120.0, 120.0)
        );
        let collapsed = CollapsibleMetrics::compute(340.0, 22.0, 200.0, 6.0, false);
        assert_eq!(
            collapsed,
            CollapsibleMetrics {
                overflows: true,
                visible_body_height: 200.0,
                total_widget_height: 228.0,
            }
        );
        let expanded = CollapsibleMetrics::compute(340.0, 22.0, 200.0, 6.0, true);
        assert_eq!(
            expanded,
            CollapsibleMetrics {
                overflows: true,
                visible_body_height: 340.0,
                total_widget_height: 368.0,
            }
        );

        // 3. Deterministic character-width fallback (`measurer: None`) across Tight, Fixed, Expand
        let short_spec = UniversalCardSpec {
            header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed("Notes"),
                font_size: 11.0,
                horizontal_padding: 12.0,
            }],
            right_header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed("Open"),
                font_size: 12.0,
                horizontal_padding: 16.0,
            }],
            body_text: Some(Cow::Borrowed("Short note")),
            ..UniversalCardSpec::default()
        };
        let (tight_len, tight_w, tight_h) = compute_universal_card_geometry(
            &short_spec,
            CardWidthMode::Tight,
            760.0,
            1000.0,
            800.0,
            24.0,
            true,
            None,
        );
        assert_eq!(tight_len, CardOuterWidth::Fixed(tight_w));
        assert!(
            (220.0..400.0).contains(&tight_w),
            "got tight_w={tight_w}"
        );
        assert!(tight_h > 40.0);

        let (fixed_len, fixed_w, _) = compute_universal_card_geometry(
            &short_spec,
            CardWidthMode::Fixed,
            640.0,
            1000.0,
            800.0,
            24.0,
            true,
            None,
        );
        assert_eq!(fixed_len, CardOuterWidth::Fixed(640.0));
        assert_eq!(fixed_w, 640.0);

        let (expand_len, expand_w, _) = compute_universal_card_geometry(
            &short_spec,
            CardWidthMode::Expand,
            640.0,
            1000.0,
            800.0,
            24.0,
            true,
            None,
        );
        assert_eq!(expand_len, CardOuterWidth::Fill);
        assert_eq!(expand_w, 976.0);

        // 4. Wide ExpandedImage push-down vs FullResImage 1:1 horizontal scrollbar allowance
        let wide_media_spec = short_spec.clone().with_media(CardMediaSpec::ExpandedImage {
            orig_w: 1600,
            orig_h: 900,
            max_expanded_height: 600.0,
        });
        let (_, _, pushed_down_h) = compute_universal_card_geometry(
            &wide_media_spec,
            CardWidthMode::Fixed,
            760.0,
            1000.0,
            800.0,
            24.0,
            false,
            None,
        );
        assert!(pushed_down_h > 450.0, "got pushed_down_h={pushed_down_h}");

        let mut full_res_spec = short_spec.clone().with_media(CardMediaSpec::FullResImage {
            orig_w: 1800,
            orig_h: 900,
            scrollbar_allowance: HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
        });
        full_res_spec.body_text = None;
        let (_, _, full_res_h) = compute_universal_card_geometry(
            &full_res_spec,
            CardWidthMode::Fixed,
            760.0,
            1000.0,
            800.0,
            24.0,
            false,
            None,
        );
        // Header (23.6) + gap (8.0) + nat_h (900.0) + scrollbar (12.0) + v_pad (20.0) = 963.6
        assert!((full_res_h - 963.6).abs() < 0.1, "got full_res_h={full_res_h}");

        // 5. Exact TextMeasurer hook controls shaped Tight width and wrapped multi-line height
        struct FixedGlyphMeasurer;
        impl TextMeasurer for FixedGlyphMeasurer {
            fn measure_text(&self, text_str: &str, font_size: f32, max_width: f32) -> Size2D {
                let raw_w = (text_str.chars().count() as f32) * (font_size * 0.6);
                if !max_width.is_finite() || raw_w <= max_width {
                    Size2D::new(raw_w, font_size * 1.3)
                } else {
                    let lines = (raw_w / max_width.max(1.0)).ceil().max(1.0);
                    Size2D::new(max_width, lines * font_size * 1.3)
                }
            }
        }

        let long_body = "word ".repeat(200);
        let mut shaped_spec = UniversalCardSpec {
            padding: CardPadding::from([10.0, 14.0]),
            heading_text: Some(Cow::Borrowed("Subject Heading")),
            wrapped_pills: Some(WrappedPillsSpec {
                prefix_label: Some(Cow::Borrowed("Replies:")),
                sample_label: Cow::Borrowed(">>12345678"),
                pill_count: 3,
                font_size: 11.0,
                pill_horizontal_padding: 8.0,
            }),
            body_text: Some(Cow::Borrowed(&long_body)),
            ..UniversalCardSpec::default()
        };
        let shaped_w = compute_universal_card_width(&shaped_spec, 900.0, 760.0, Some(&FixedGlyphMeasurer));
        assert_eq!(shaped_w, 760.0);
        let (_, _, uncollapsed_h) = compute_universal_card_geometry(
            &shaped_spec,
            CardWidthMode::Tight,
            760.0,
            1000.0,
            800.0,
            24.0,
            true,
            Some(&FixedGlyphMeasurer),
        );
        shaped_spec.body_max_collapsed_height = Some(60.0);
        let (_, _, capped_h) = compute_universal_card_geometry(
            &shaped_spec,
            CardWidthMode::Tight,
            760.0,
            1000.0,
            800.0,
            24.0,
            true,
            Some(&FixedGlyphMeasurer),
        );
        assert!(capped_h < uncollapsed_h, "capped_h={capped_h}, uncollapsed_h={uncollapsed_h}");
    }

    #[test]
    fn test_stream_jump_list_back_forward_truncation_cap_and_keybinds() {
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        enum DemoSubKey {
            QuotedPost(u64),
        }

        let mut jumps = StreamJumpList::<DemoSubKey>::new();
        assert!(jumps.is_empty());
        assert!(!jumps.can_jump_forward());
        assert_eq!(
            jumps.jump_backward(StreamJumpEntry::root(100, 0.0)),
            None
        );

        // User is on post #100 (scroll_y = 120.0), clicks quote to #250 (scroll_y = 840.0),
        // then clicks quote on sub-item QuotedPost(777) at #250 to jump to #777 (scroll_y = 2400.0)
        jumps.record_jump(StreamJumpEntry::root(100, 120.0));
        // Recording duplicate consecutive focus target updates scroll_y in place without pushing duplicate entry
        jumps.record_jump(StreamJumpEntry::root(100, 145.0));
        assert_eq!(jumps.len(), 1);

        jumps.record_jump(StreamJumpEntry::sub(
            250,
            DemoSubKey::QuotedPost(777),
            840.0,
        ));
        assert_eq!(jumps.len(), 2);

        // Step backward (Ctrl+o) from live position #777 (scroll_y = 2400.0):
        // saves live tip #777 so Ctrl+i can return to it, and lands on #250 sub QuotedPost(777)
        let back1 = jumps
            .jump_backward(StreamJumpEntry::root(777, 2400.0))
            .expect("step back to #250");
        assert_eq!(
            back1,
            StreamJumpEntry::sub(250, DemoSubKey::QuotedPost(777), 840.0)
        );
        assert!(jumps.can_jump_forward());

        // Step backward again -> lands on #100 with updated scroll_y 145.0
        let back2 = jumps
            .jump_backward(back1.clone())
            .expect("step back to #100");
        assert_eq!(back2, StreamJumpEntry::root(100, 145.0));
        assert_eq!(jumps.jump_backward(back2), None);

        // Step forward (Ctrl+i) -> #250 -> #777 -> None
        let fwd1 = jumps.jump_forward().expect("forward to #250");
        assert_eq!(
            fwd1,
            StreamJumpEntry::sub(250, DemoSubKey::QuotedPost(777), 840.0)
        );
        let fwd2 = jumps.jump_forward().expect("forward to saved live tip #777");
        assert_eq!(fwd2, StreamJumpEntry::root(777, 2400.0));
        assert!(!jumps.can_jump_forward());
        assert_eq!(jumps.jump_forward(), None);

        // Step back once to #250, then record a brand-new jump from #250 to #900 -> truncates #777 forward branch!
        let back_again = jumps
            .jump_backward(StreamJumpEntry::root(777, 2400.0))
            .expect("back to #250");
        assert_eq!(back_again.item_key, 250);
        assert!(jumps.can_jump_forward());
        jumps.record_jump(StreamJumpEntry::root(250, 860.0));
        assert!(!jumps.can_jump_forward());
        assert_eq!(jumps.jump_forward(), None);

        // Bounded 100-entry cap evicts oldest entries deterministically
        let mut bounded = StreamJumpList::<()>::new();
        for idx in 1..=130u64 {
            bounded.record_jump(StreamJumpEntry::root(idx, (idx * 10) as f32));
        }
        assert_eq!(bounded.len(), MAX_STREAM_JUMP_ENTRIES);
        assert_eq!(MAX_STREAM_JUMP_ENTRIES, 100);
        assert_eq!(bounded.entries()[0], StreamJumpEntry::root(31, 310.0));
        assert_eq!(bounded.entries()[99], StreamJumpEntry::root(130, 1300.0));

        // Keybind specs expose Ctrl+o (STREAM_ACTION_JUMP_BACK) and Ctrl+i (STREAM_ACTION_JUMP_FORWARD) with zero shell collisions
        let specs = default_stream_keybind_specs();
        let compiled = CompiledPluginKeybinds::compile(&specs, &HashMap::new());
        let shell_compiled = CompiledKeybinds::<ShellCommand>::default();
        assert!(
            compiled
                .detect_shell_collisions("x", &shell_compiled)
                .is_empty()
        );
        let mut seq = KeySequenceState::default();
        let ctrl_o = KeyPressInput::char("o", DomainKeyCode::KeyO).with_ctrl();
        let ctrl_i = KeyPressInput::char("i", DomainKeyCode::KeyI).with_ctrl();
        assert_eq!(
            compiled.match_input("x", &ctrl_o, false, &mut seq),
            SequenceMatchOutcome::Matched(STREAM_ACTION_JUMP_BACK.to_string())
        );
        assert_eq!(
            compiled.match_input("x", &ctrl_i, false, &mut seq),
            SequenceMatchOutcome::Matched(STREAM_ACTION_JUMP_FORWARD.to_string())
        );
    }

    #[test]
    fn test_auth_recovery_state_all_variants_actions_and_serde_roundtrip() {
        let cases = [
            (
                AuthRecoveryState::missing_session("x.com", "https://x.com/i/flow/login"),
                AuthRecoveryKind::MissingSession,
                false,
                "x.com",
            ),
            (
                AuthRecoveryState::cloudflare_challenge("x.com", "https://x.com/rustlang")
                    .with_unmatched_user_agent(true),
                AuthRecoveryKind::CloudflareChallenge,
                true,
                "x.com",
            ),
            (
                AuthRecoveryState::site_challenge("8chan.moe", "https://8chan.moe/t/")
                    .with_status_feedback("No matching cookies found in Firefox."),
                AuthRecoveryKind::SiteChallenge,
                true,
                "8chan.moe",
            ),
            (
                AuthRecoveryState::account_locked("x.com", "https://x.com/account/access")
                    .with_detail("Arkose verification lock (code 326)."),
                AuthRecoveryKind::AccountLocked,
                true,
                "x.com",
            ),
            (
                AuthRecoveryState::guest_partial_replies(
                    "x.com",
                    "https://x.com/rustlang/status/123",
                ),
                AuthRecoveryKind::GuestPartialReplies,
                false,
                "x.com",
            ),
        ];

        for (state, expected_kind, expected_warn, expected_domain) in cases {
            assert_eq!(state.kind, expected_kind);
            assert_eq!(state.is_warning_tone(), expected_warn);
            assert!(state.title().contains(expected_domain));
            assert!(!state.explanation().is_empty());
            assert_eq!(state.open_browser_label(), "Open in Browser");
            assert_eq!(state.import_cookies_label(), "Import from Browser");
            assert_eq!(state.paste_cookies_label(), "Paste from Clipboard");
            assert_eq!(state.retry_label(), "Retry");

            let json = serde_json::to_string(&state).expect("serialize AuthRecoveryState");
            let decoded: AuthRecoveryState =
                serde_json::from_str(&json).expect("deserialize AuthRecoveryState");
            assert_eq!(decoded, state);
        }

        let actions = [
            AuthRecoveryAction::OpenBrowser,
            AuthRecoveryAction::ImportFromBrowser,
            AuthRecoveryAction::PasteCookies,
            AuthRecoveryAction::Retry,
            AuthRecoveryAction::SelectSource(CookieImportSource::Browser(BrowserKind::Firefox)),
            AuthRecoveryAction::BrowseCustomSourceDir,
        ];
        for act in actions {
            let json = serde_json::to_string(&act).expect("serialize AuthRecoveryAction");
            let decoded: AuthRecoveryAction =
                serde_json::from_str(&json).expect("deserialize AuthRecoveryAction");
            assert_eq!(decoded, act);
        }
    }

    #[test]
    fn test_card_media_grid_layouts_1_to_4_per_tile_expansion_cover_uv_and_sensitive_reveal() {
        let mk_tile = |kind: CardMediaTileKind, w: u32, h: u32| CardMediaTileSpec {
            kind,
            thumb_dims: Some((w, h)),
            natural_dims: Some((w * 2, h * 2)),
            expansion_mode: MediaExpansionMode::Thumbnail,
            full_ready: true,
            sensitive_blurred: false,
        };

        assert_eq!(CardMediaTileKind::Image.default_badge_label(), None);
        assert_eq!(
            CardMediaTileKind::Gif.default_badge_label(),
            Some("▶ GIF")
        );
        assert_eq!(
            CardMediaTileKind::Video.default_badge_label(),
            Some("▶ VIDEO")
        );

        // 1 tile: aspect-fitted within (600, 320)
        let g1 = CardMediaGridSpec::from_slice(&[mk_tile(CardMediaTileKind::Image, 800, 400)]);
        let l1 = compute_card_media_grid_layout(&g1, 600.0);
        assert_eq!(l1.tile_count, 1);
        assert!(!l1.any_expanded);
        assert_eq!((l1.tiles[0].width, l1.tiles[0].height), (600.0, 300.0));
        assert_eq!((l1.total_width, l1.total_height), (600.0, 300.0));

        // 2 tiles (1x2): two equal columns separated by 4px gap
        let g2 = CardMediaGridSpec::from_slice(&[
            mk_tile(CardMediaTileKind::Image, 800, 600),
            mk_tile(CardMediaTileKind::Gif, 600, 600),
        ]);
        let l2 = compute_card_media_grid_layout(&g2, 600.0);
        assert_eq!(l2.tile_count, 2);
        assert_eq!(l2.tiles[0].width, 298.0);
        assert_eq!(l2.tiles[1].x, 302.0);
        assert_eq!(l2.tiles[0].height, l2.tiles[1].height);
        assert_eq!(l2.total_width, 600.0);
        assert_eq!(l2.total_height, l2.tiles[0].height);

        // 3 tiles (1+2): left hero height == 2 * right tile height + gap (4px)
        let g3 = CardMediaGridSpec::from_slice(&[
            mk_tile(CardMediaTileKind::Image, 800, 800),
            mk_tile(CardMediaTileKind::Image, 600, 400),
            mk_tile(CardMediaTileKind::Video, 600, 400),
        ]);
        let l3 = compute_card_media_grid_layout(&g3, 600.0);
        assert_eq!(l3.tile_count, 3);
        assert_eq!(l3.tiles[1].height, l3.tiles[2].height);
        assert_eq!(l3.tiles[0].height, l3.tiles[1].height * 2.0 + 4.0);
        assert_eq!(l3.tiles[2].y, l3.tiles[1].height + 4.0);
        assert_eq!(l3.total_height, l3.tiles[0].height);

        // 4 tiles (2x2): two rows of two equal tiles
        let g4 = CardMediaGridSpec::from_slice(&[
            mk_tile(CardMediaTileKind::Image, 800, 600),
            mk_tile(CardMediaTileKind::Image, 800, 600),
            mk_tile(CardMediaTileKind::Image, 800, 600),
            mk_tile(CardMediaTileKind::Image, 800, 600),
        ]);
        let l4 = compute_card_media_grid_layout(&g4, 600.0);
        assert_eq!(l4.tile_count, 4);
        assert_eq!(l4.total_height, l4.tiles[0].height * 2.0 + 4.0);
        assert_eq!(l4.tiles[3].x, 302.0);
        assert_eq!(l4.tiles[3].y, l4.tiles[0].height + 4.0);

        // Sensitive-blurred tile ignores Fit expansion until revealed; once unblurred, Fit & FullResolution expand!
        let mut blurred_tile = mk_tile(CardMediaTileKind::Image, 600, 400);
        blurred_tile.natural_dims = Some((1200, 800));
        blurred_tile.expansion_mode = MediaExpansionMode::Fit;
        blurred_tile.sensitive_blurred = true;
        let g_blur = CardMediaGridSpec::from_slice(&[
            blurred_tile,
            mk_tile(CardMediaTileKind::Image, 600, 400),
        ]);
        let l_blur = compute_card_media_grid_layout(&g_blur, 600.0);
        assert!(
            !l_blur.any_expanded,
            "Sensitive-blurred tile must stay in compact thumbnail grid until revealed"
        );

        let mut full_tile = blurred_tile;
        full_tile.sensitive_blurred = false;
        full_tile.expansion_mode = MediaExpansionMode::FullResolution;
        let g_exp = CardMediaGridSpec::from_slice(&[
            full_tile,
            mk_tile(CardMediaTileKind::Image, 600, 400),
        ]);
        let l_exp = compute_card_media_grid_layout(&g_exp, 600.0);
        assert!(l_exp.any_expanded);
        assert!(l_exp.tiles[0].is_full_resolution_slot);
        assert!(l_exp.tiles[0].needs_horizontal_scroll);
        assert_eq!(
            l_exp.tiles[0].height,
            800.0 + HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE
        );

        // Cover UV bounds crop centered without stretching
        let (u0, v0, u1, v1) = compute_cover_uv_bounds(1000, 500, 250.0, 250.0);
        assert!((u0 - 0.25).abs() < 1e-4 && (u1 - 0.75).abs() < 1e-4);
        assert_eq!((v0, v1), (0.0, 1.0));

        // UniversalCardSpec geometry with CardMediaSpec::Grid (before-body and after_body)
        let card_spec = UniversalCardSpec {
            body_text: Some(std::borrow::Cow::Borrowed("Post text above 3-photo grid")),
            footer_height: 24.0,
            media_items: vec![CardMediaSpec::Grid(g3.with_after_body(true))],
            ..UniversalCardSpec::default()
        };
        let (_, _, grid_card_h) = compute_universal_card_geometry(
            &card_spec,
            CardWidthMode::Expand,
            0.0,
            660.0,
            800.0,
            32.0,
            false,
            None,
        );
        assert!(grid_card_h > l3.total_height + 40.0);

        // VirtualStream sensitive-reveal tracking per SubKey
        let mut vs = VirtualStream::<u8>::new();
        assert!(!vs.is_sensitive_revealed(9001, Some(&1)));
        assert!(vs.reveal_sensitive_media(9001, Some(1)));
        assert!(vs.is_sensitive_revealed(9001, Some(&1)));
        assert!(!vs.is_sensitive_revealed(9001, Some(&0)));
        assert_ne!(vs.expansion_state_hash(), 0);
    }

    #[test]
    fn test_multi_media_universal_card_spec_zero_one_parity_and_per_attachment_stream_state() {
        use std::borrow::Cow;

        let thumb_a = CardMediaSpec::Thumbnail {
            tn_w: Some(150),
            tn_h: Some(100),
            orig_w: Some(1500),
            orig_h: Some(1000),
            max_box: 150.0,
            extra_height: 0.0,
        };
        let thumb_b = CardMediaSpec::Thumbnail {
            tn_w: Some(120),
            tn_h: Some(150),
            orig_w: Some(1200),
            orig_h: Some(1500),
            max_box: 150.0,
            extra_height: 0.0,
        };

        // 1. 0-item and 1-item `with_media` / `media_items` produce 100% identical geometry
        for single in [
            CardMediaSpec::None,
            thumb_a,
            CardMediaSpec::ExpandedImage {
                orig_w: 1600,
                orig_h: 900,
                max_expanded_height: 600.0,
            },
            CardMediaSpec::FullResImage {
                orig_w: 2200,
                orig_h: 900,
                scrollbar_allowance: HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
            },
        ] {
            let helper_spec = UniversalCardSpec {
                header_items: vec![HeaderItemSpec {
                    label: Cow::Borrowed("#500"),
                    font_size: 13.0,
                    horizontal_padding: 4.0,
                }],
                body_text: Some(Cow::Borrowed("Post body text alongside media.")),
                ..UniversalCardSpec::default()
            }
            .with_media(single);
            assert_eq!(helper_spec.primary_media(), single);
            let multi_single_spec = UniversalCardSpec {
                media_items: vec![single],
                ..helper_spec.clone()
            };
            for mode in [CardWidthMode::Tight, CardWidthMode::Fixed, CardWidthMode::Expand] {
                assert_eq!(
                    compute_universal_card_geometry(
                        &helper_spec,
                        mode,
                        760.0,
                        1024.0,
                        800.0,
                        24.0,
                        false,
                        None,
                    ),
                    compute_universal_card_geometry(
                        &multi_single_spec,
                        mode,
                        760.0,
                        1024.0,
                        800.0,
                        24.0,
                        false,
                        None,
                    ),
                    "1-item media_items must produce bit-identical geometry to with_media under {mode:?}"
                );
                assert_eq!(
                    compute_universal_card_width(&helper_spec, 1000.0, 760.0, None),
                    compute_universal_card_width(&multi_single_spec, 1000.0, 760.0, None),
                );
            }
        }

        // 2. >= 2 attachments stack cleanly, push down when any attachment expands wide, and clamp 1:1 width
        let two_thumbs_spec = UniversalCardSpec {
            media_items: vec![thumb_a, thumb_b],
            body_text: Some(Cow::Borrowed("Short comment next to two thumbnails.")),
            ..UniversalCardSpec::default()
        };
        let (_, two_w, two_h) = compute_universal_card_geometry(
            &two_thumbs_spec,
            CardWidthMode::Tight,
            760.0,
            1024.0,
            800.0,
            24.0,
            true,
            None,
        );
        let one_thumb_spec = UniversalCardSpec {
            media_items: vec![thumb_a],
            body_text: Some(Cow::Borrowed("Short comment next to two thumbnails.")),
            ..UniversalCardSpec::default()
        };
        let (_, one_w, one_h) = compute_universal_card_geometry(
            &one_thumb_spec,
            CardWidthMode::Tight,
            760.0,
            1024.0,
            800.0,
            24.0,
            true,
            None,
        );
        assert_eq!(two_w, one_w, "max(150, 120) == 150 keeps Tight card width identical");
        assert!(
            (two_h - (one_h + 150.0 + universal_card::MULTI_MEDIA_ITEM_GAP)).abs() < 0.5,
            "second 150px tall thumbnail + gap must add 158px: one_h={one_h}, two_h={two_h}"
        );

        let full_res_plus_thumb = UniversalCardSpec {
            media_items: vec![
                CardMediaSpec::FullResImage {
                    orig_w: 2400,
                    orig_h: 800,
                    scrollbar_allowance: HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
                },
                thumb_b,
            ],
            body_text: Some(Cow::Borrowed("Oversized 1:1 attachment 0 + thumbnail attachment 1.")),
            ..UniversalCardSpec::default()
        };
        let (_, fixed_outer_w, full_multi_h) = compute_universal_card_geometry(
            &full_res_plus_thumb,
            CardWidthMode::Fixed,
            760.0,
            1024.0,
            800.0,
            24.0,
            false,
            None,
        );
        assert_eq!(fixed_outer_w, 760.0, "1:1 oversized image must never blow past Fixed 760px card width");
        assert!(full_multi_h > 960.0, "expected stacked 812 + 8 + 150 + body, got {full_multi_h}");

        // 3. Per-attachment expansion & zoom state in VirtualStream (with 0-idx backward compat)
        let mut vs = VirtualStream::<Vec<u64>>::new();
        assert_eq!(vs.attachment_expansion_mode(42, None, 0), MediaExpansionMode::Thumbnail);
        assert_eq!(vs.attachment_expansion_mode(42, None, 1), MediaExpansionMode::Thumbnail);

        assert!(vs.toggle_attachment_expanded(42, None, 1));
        assert_eq!(vs.media_expansion_mode(42, None), MediaExpansionMode::Thumbnail);
        assert_eq!(vs.attachment_expansion_mode(42, None, 1), MediaExpansionMode::Fit);
        let hash_fit_1 = vs.expansion_state_hash();
        assert_ne!(hash_fit_1, 0);

        assert_eq!(
            vs.toggle_attachment_zoom(42, None, 1),
            MediaExpansionMode::FullResolution
        );
        assert!(!vs.is_root_media_zoomed(42));
        assert!(vs.is_root_attachment_zoomed(42, 1));
        assert_ne!(vs.expansion_state_hash(), hash_fit_1);

        // Toggle all 3 attachments on item 42 (0 and 2 are Thumbnail, 1 is FullResolution -> expands all 3 to Fit/expanded)
        assert!(vs.toggle_all_item_attachments_expanded(42, None, 3));
        assert!(vs.is_root_attachment_expanded(42, 0));
        assert!(vs.is_root_attachment_expanded(42, 1));
        assert!(vs.is_root_attachment_expanded(42, 2));

        // Calling again when all 3 are expanded collapses all 3 back to Thumbnail!
        assert!(!vs.toggle_all_item_attachments_expanded(42, None, 3));
        assert_eq!(vs.attachment_expansion_mode(42, None, 0), MediaExpansionMode::Thumbnail);
        assert_eq!(vs.attachment_expansion_mode(42, None, 1), MediaExpansionMode::Thumbnail);
        assert_eq!(vs.attachment_expansion_mode(42, None, 2), MediaExpansionMode::Thumbnail);
        assert_eq!(vs.expansion_state_hash(), 0);
    }

    #[test]
    fn test_shared_stream_keybind_registry_scoped_compilation_dedup_categories_and_legacy_migration() {
        // 1. All 59 canonical SharedKeybind actions with Design B2 defaults and zero conflicts
        let specs = default_stream_keybind_specs();
        assert_eq!(specs.len(), 60);

        let expected_actions = [
            (STREAM_ACTION_NEXT, "stream_next", KeybindScope::Tab, &["j"][..], false),
            (STREAM_ACTION_PREV, "stream_prev", KeybindScope::Tab, &["k"][..], false),
            (STREAM_ACTION_TOP, "stream_top", KeybindScope::Tab, &["g", "Home"][..], false),
            (STREAM_ACTION_BOTTOM, "stream_bottom", KeybindScope::Tab, &["G", "End"][..], false),
            (STREAM_ACTION_ALIGN_TOP, "stream_align_top", KeybindScope::Tab, &["t"][..], false),
            (STREAM_ACTION_ALIGN_BOTTOM, "stream_align_bottom", KeybindScope::Tab, &["b"][..], false),
            (STREAM_ACTION_SCROLL_UP, "stream_scroll_up", KeybindScope::Tab, &["ArrowUp"][..], false),
            (STREAM_ACTION_SCROLL_DOWN, "stream_scroll_down", KeybindScope::Tab, &["ArrowDown"][..], false),
            (STREAM_ACTION_PAGE_UP, "stream_page_up", KeybindScope::Tab, &["Ctrl+u", "PageUp"][..], false),
            (STREAM_ACTION_PAGE_DOWN, "stream_page_down", KeybindScope::Tab, &["Ctrl+d", "PageDown"][..], false),
            (STREAM_ACTION_JUMP_BACK, "stream_jump_back", KeybindScope::Tab, &["Ctrl+o"][..], false),
            (STREAM_ACTION_JUMP_FORWARD, "stream_jump_forward", KeybindScope::Tab, &["Ctrl+i"][..], false),
            (STREAM_ACTION_TOGGLE_POST_NESTING, "toggle_post_nesting", KeybindScope::Tab, &["c"][..], false),
            (STREAM_ACTION_TOGGLE_ROOT_NESTING, "toggle_root_nesting", KeybindScope::Tab, &["C"][..], false),
            (STREAM_ACTION_NEXT_NESTED, "navigate_next_nested", KeybindScope::Tab, &["J", "Shift+ArrowDown"][..], false),
            (STREAM_ACTION_PREV_NESTED, "navigate_prev_nested", KeybindScope::Tab, &["K", "Shift+ArrowUp"][..], false),
            (STREAM_ACTION_CLOSE_NESTED, "close_focused_nested_post", KeybindScope::Tab, &["d"][..], false),
            (STREAM_ACTION_JUMP_TO_NESTED_POST, "jump_to_focused_nested_post", KeybindScope::Tab, &["T"][..], false),
            (STREAM_ACTION_NEST_PARENT, "stream_nest_parent", KeybindScope::Tab, &["h"][..], false),
            (STREAM_ACTION_NEST_CHILD, "stream_nest_child", KeybindScope::Tab, &["l"][..], false),
            (STREAM_ACTION_NEST_ROOT, "stream_nest_root", KeybindScope::Tab, &["H"][..], false),
            (
                STREAM_ACTION_NEST_EXPAND_SUBTREE,
                "stream_nest_expand_subtree",
                KeybindScope::Tab,
                &["L"][..],
                false,
            ),
            (STREAM_ACTION_ACTIVATE, "stream_activate", KeybindScope::Tab, &["Enter", "o"][..], false),
            (STREAM_ACTION_OPEN_BACKGROUND, "stream_open_background", KeybindScope::Tab, &["Alt+o"][..], false),
            (STREAM_ACTION_OPEN_PRIVATE, "stream_open_private", KeybindScope::Tab, &["Ctrl+Alt+o"][..], false),
            (STREAM_ACTION_OPEN_PRIVATE_BACKGROUND, "stream_open_private_background", KeybindScope::Tab, &["Alt+Shift+o", "Ctrl+Alt+Shift+o"][..], false),
            (STREAM_ACTION_TOGGLE_INLINE_EXPAND, "toggle_inline_expand", KeybindScope::Tab, &["e"][..], false),
            (STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND, "toggle_post_attachments_expand", KeybindScope::Tab, &["Alt+e"][..], false),
            (STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND, "toggle_all_inline_expand", KeybindScope::Tab, &["E"][..], false),
            (STREAM_ACTION_ZOOM_MEDIA, "stream_zoom_media", KeybindScope::Tab, &["z"][..], false),
            (STREAM_ACTION_OPEN_LIGHTBOX, "stream_open_lightbox", KeybindScope::Tab, &["Z"][..], false),
            (STREAM_ACTION_PREV_ATTACHMENT, "navigate_prev_attachment", KeybindScope::Tab, &["{", "Shift+ArrowLeft"][..], false),
            (STREAM_ACTION_NEXT_ATTACHMENT, "navigate_next_attachment", KeybindScope::Tab, &["}", "Shift+ArrowRight"][..], false),
            (STREAM_ACTION_OPEN_EXTERNAL_MEDIA, "open_external_media", KeybindScope::Tab, &["O"][..], false),
            (STREAM_ACTION_OPEN_IN_BROWSER, "open_in_browser", KeybindScope::Tab, &["w"][..], false),
            (STREAM_ACTION_REFRESH, "refresh_stream", KeybindScope::Tab, &["r"][..], false),
            (STREAM_ACTION_TOGGLE_AUTO_REFRESH, "toggle_auto_refresh", KeybindScope::Tab, &["u"][..], false),
            (STREAM_ACTION_TOGGLE_MEDIA_ONLY, "toggle_media_only", KeybindScope::Tab, &["i"][..], false),
            (STREAM_ACTION_TOGGLE_CATALOG, "toggle_catalog", KeybindScope::Tab, &["V"][..], false),
            (STREAM_ACTION_COPY_TEXT, "copy_post_text", KeybindScope::Tab, &["y"][..], false),
            (STREAM_ACTION_COPY_MEDIA, "copy_post_media", KeybindScope::Tab, &["Y"][..], false),
            (STREAM_ACTION_COPY_URL, "copy_post_url", KeybindScope::Tab, &["Alt+y"][..], false),
            (STREAM_ACTION_FOCUS_FILTER, "focus_filter_input", KeybindScope::Tab, &["Ctrl+f"][..], true),
            (STREAM_ACTION_DELETE_POST, "delete_focused_post", KeybindScope::Tab, &["D", "Delete"][..], false),
            (STREAM_ACTION_TOGGLE_SELECTION, "toggle_stream_selection", KeybindScope::Tab, &["Alt+s"][..], true),
            (STREAM_ACTION_CLEAR_SELECTION, "clear_stream_selection", KeybindScope::Tab, &["Ctrl+Alt+s"][..], true),
            (STREAM_ACTION_TOGGLE_SELECTED_ONLY, "toggle_selected_only", KeybindScope::Tab, &["Alt+Shift+v"][..], true),
            (STREAM_ACTION_SCREENSHOT_SELECTED, "screenshot_selected", KeybindScope::Tab, &["P"][..], false),
            (STREAM_ACTION_SCREENSHOT_STREAM, "screenshot_stream", KeybindScope::Tab, &["Ctrl+Shift+p"][..], true),
            (STREAM_ACTION_SCREENSHOT_SAVE_AS, "screenshot_save_as", KeybindScope::Tab, &["Alt+Shift+p"][..], true),
            (STREAM_ACTION_OPEN_COMPOSER, "open_composer", KeybindScope::Tab, &["a"][..], false),
            (STREAM_ACTION_REPLY_POST, "reply_focused_post", KeybindScope::Tab, &["q"][..], false),
            (STREAM_ACTION_SUBMIT_COMPOSER, "submit_composer", KeybindScope::AnyOpenPanel, &["Ctrl+Enter", "Ctrl+s"][..], true),
            (STREAM_ACTION_PASTE_COMPOSER, "paste_composer_clipboard", KeybindScope::AnyOpenPanel, &["Alt+v"][..], true),
            (STREAM_ACTION_ATTACH_COMPOSER, "attach_composer_file", KeybindScope::AnyOpenPanel, &["Alt+a"][..], true),
            (STREAM_ACTION_TOGGLE_ARCHIVE_THREAD, "toggle_archive_thread", KeybindScope::Tab, &["A"][..], false),
            (STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA, "archive_thread_full_media", KeybindScope::Tab, &["Alt+Shift+a"][..], false),
            (STREAM_ACTION_SAVE_FOCUSED_MEDIA, "save_focused_media", KeybindScope::Tab, &["S"][..], false),
            (STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS, "save_focused_media_as", KeybindScope::Tab, &["Alt+Shift+s"][..], false),
            (STREAM_ACTION_OPEN_FILE_EXPLORER, "open_file_explorer", KeybindScope::Tab, &["Ctrl+e"][..], false),
        ];
        for (const_val, expected_id, expected_scope, expected_seqs, expected_allow_input) in expected_actions {
            assert_eq!(const_val, expected_id);
            let spec = specs.iter().find(|s| s.action_id == expected_id).expect(expected_id);
            assert_eq!(spec.scope, expected_scope);
            let exp_vec: Vec<String> = expected_seqs.iter().map(|s| (*s).to_string()).collect();
            assert_eq!(spec.default_sequences, exp_vec);
            assert_eq!(spec.allow_while_input_focused, expected_allow_input);
        }
        let jump_nested_spec = specs
            .iter()
            .find(|s| s.action_id == STREAM_ACTION_JUMP_TO_NESTED_POST)
            .expect("jump_to_focused_nested_post");
        assert_eq!(jump_nested_spec.label, "Jump to Focused Nested Post");
        assert_eq!(
            jump_nested_spec.category.as_deref(),
            Some("Inline Reply Nesting")
        );

        // Zero intra-scope conflicts and zero ShellCommand collisions
        let mut seen: Vec<(String, KeybindSequence)> = Vec::new();
        for s in &specs {
            for raw in &s.default_sequences {
                let parsed = KeybindSequence::parse(raw).expect("valid default sequence");
                for (prev_id, prev_seq) in &seen {
                    assert!(
                        !prev_seq.conflicts_with(&parsed),
                        "SharedKeybind default conflict between '{prev_id}' and '{}'",
                        s.action_id
                    );
                }
                seen.push((s.action_id.clone(), parsed));
            }
        }
        let compiled_all = CompiledPluginKeybinds::compile(&specs, &HashMap::new());
        let shell_kb = CompiledKeybinds::<ShellCommand>::default();
        assert!(compiled_all.detect_shell_collisions("__shared__", &shell_kb).is_empty());

        // 2. Chord deduplication, canonical formatting & ShellCommand categories
        assert_eq!(
            deduplicate_keybind_sequences(&[
                "G".to_string(),
                "Shift+g".to_string(),
                "Alt+L".to_string(),
                "Alt+Shift+l".to_string(),
                "Ctrl+ArrowRight".to_string(),
                "Ctrl+Right".to_string(),
                "Shift+]".to_string(),
                "}".to_string(),
                "Shift+[".to_string(),
                "{".to_string(),
                "Down".to_string(),
                "esc".to_string(),
                "f12".to_string(),
            ]),
            vec![
                "G".to_string(),
                "Alt+Shift+l".to_string(),
                "Ctrl+ArrowRight".to_string(),
                "}".to_string(),
                "{".to_string(),
                "ArrowDown".to_string(),
                "Escape".to_string(),
                "F12".to_string(),
            ]
        );
        assert_eq!(
            deduplicate_keybind_sequences(&["Shift+g".to_string(), "End".to_string()]),
            vec!["G".to_string(), "End".to_string()]
        );
        assert_eq!(
            deduplicate_keybind_sequences(&["ctrl+t".to_string()]),
            vec!["Ctrl+t".to_string()]
        );
        assert_eq!(
            deduplicate_keybind_sequences(&["Down".to_string()]),
            vec!["ArrowDown".to_string()]
        );
        for seqs in default_shell_keybinds().values() {
            assert_eq!(seqs, &deduplicate_keybind_sequences(seqs));
        }
        for spec in &specs {
            assert_eq!(
                spec.default_sequences,
                deduplicate_keybind_sequences(&spec.default_sequences)
            );
        }
        for &cmd in ShellCommand::ALL {
            let cat = shell_command_category(cmd);
            assert!(matches!(
                cat,
                "Navigation & History" | "Tabs & Windows" | "Tree Structure" | "Search & Appearance"
            ));
        }

        // 3. CompiledScopedKeybinds separates Tab, Panel(panel_key), and AnyOpenPanel without cross-scope leaks
        let mut mixed_specs = specs.clone();
        mixed_specs.push(PluginKeybindSpec::panel(
            "quick_reply",
            "qr_toggle_sage",
            "Toggle Sage",
            ["Alt+g"],
            true,
            Some("Quick Reply"),
        ));
        let mut ov = HashMap::new();
        ov.insert(STREAM_ACTION_NEXT.to_string(), vec!["m".to_string()]);
        let scoped = CompiledScopedKeybinds::compile(&mixed_specs, &ov);
        let mut seq = KeySequenceState::default();
        assert_eq!(
            scoped.tab_map.match_input("tab", &KeyPressInput::char("m", DomainKeyCode::KeyM), false, &mut seq),
            SequenceMatchOutcome::Matched(STREAM_ACTION_NEXT.to_string())
        );
        assert_eq!(
            scoped.any_panel_map.match_input("any_panel", &KeyPressInput::char("m", DomainKeyCode::KeyM), false, &mut seq),
            SequenceMatchOutcome::None,
            "Tab override 'm' must NOT leak into any_panel_map"
        );
        assert_eq!(
            scoped.any_panel_map.match_input(
                "any_panel",
                &KeyPressInput::char("s", DomainKeyCode::KeyS).with_ctrl(),
                true,
                &mut seq
            ),
            SequenceMatchOutcome::Matched(STREAM_ACTION_SUBMIT_COMPOSER.to_string())
        );
        assert_eq!(
            scoped.tab_map.match_input(
                "tab",
                &KeyPressInput::char("s", DomainKeyCode::KeyS).with_ctrl(),
                true,
                &mut seq
            ),
            SequenceMatchOutcome::None,
            "AnyOpenPanel binding Ctrl+s must NOT fire in tab_map"
        );
        assert_eq!(
            scoped.panel_maps["quick_reply"].match_input(
                "qr",
                &KeyPressInput::char("g", DomainKeyCode::KeyG).with_alt(),
                true,
                &mut seq
            ),
            SequenceMatchOutcome::Matched("qr_toggle_sage".to_string())
        );

        // 4. Generic migrate_plugin_shared_keybinds + legacy "g g" normalization on load
        let sandbox = TestSandbox::new("scry_core_legacy_keybind_migration");
        let shell_json_path = sandbox.path().join("shell.json");
        let legacy_json = serde_json::json!({
            "stream_keybinds": {
                "scroll_top": ["g g", "Home"],
                "stream_bottom": ["Ctrl+End"]
            },
            "plugin_keybinds": {
                "alpha": {
                    "legacy_next": ["n"],
                    "legacy_bottom": ["Alt+End"],
                    "legacy_top_factory": ["g g"],
                    "custom_alpha_only": ["f9"]
                },
                "beta": {
                    "legacy_top_custom": ["Ctrl+Home"],
                    "legacy_compose": ["Ctrl+Alt+n"]
                }
            }
        });
        std::fs::write(&shell_json_path, serde_json::to_string_pretty(&legacy_json).unwrap()).unwrap();
        let mut loaded = ShellSettings::load_from(&shell_json_path).expect("load migrated shell.json");
        assert!(
            !loaded.stream_keybinds.contains_key("scroll_top")
                && !loaded.stream_keybinds.contains_key(STREAM_ACTION_TOP),
            "Uncustomized legacy factory 'g g' on scroll_top must normalize away so ['g', 'Home'] default applies"
        );
        loaded.migrate_plugin_shared_keybinds(
            "alpha",
            &[
                ("legacy_next", STREAM_ACTION_NEXT),
                ("legacy_bottom", STREAM_ACTION_BOTTOM),
                ("legacy_top_factory", STREAM_ACTION_TOP),
            ],
        );
        assert!(
            !loaded.stream_keybinds.contains_key(STREAM_ACTION_TOP),
            "Plugin legacy factory ['g g'] must be dropped rather than overriding ['g', 'Home']"
        );
        loaded.migrate_plugin_shared_keybinds(
            "beta",
            &[
                ("legacy_top_custom", STREAM_ACTION_TOP),
                ("legacy_compose", STREAM_ACTION_OPEN_COMPOSER),
            ],
        );
        assert_eq!(loaded.stream_keybinds.get(STREAM_ACTION_NEXT), Some(&vec!["n".to_string()]));
        assert_eq!(
            loaded.stream_keybinds.get(STREAM_ACTION_BOTTOM),
            Some(&vec!["Ctrl+End".to_string()]),
            "Existing stream_keybinds customization must take precedence over legacy plugin_keybinds"
        );
        assert_eq!(
            loaded.stream_keybinds.get(STREAM_ACTION_TOP),
            Some(&vec!["Ctrl+Home".to_string()]),
            "Custom non-'g g' top override must be preserved"
        );
        assert_eq!(
            loaded.stream_keybinds.get(STREAM_ACTION_OPEN_COMPOSER),
            Some(&vec!["Ctrl+Alt+n".to_string()])
        );
        assert_eq!(
            loaded.plugin_keybinds.get("alpha").and_then(|m| m.get("custom_alpha_only")),
            Some(&vec!["F9".to_string()])
        );
        assert!(!loaded.plugin_keybinds["alpha"].contains_key("legacy_next"));
        assert!(!loaded.plugin_keybinds["alpha"].contains_key("legacy_bottom"));
        assert!(!loaded.plugin_keybinds["alpha"].contains_key("legacy_top_factory"));
        assert!(
            !loaded.plugin_keybinds.contains_key("beta"),
            "Plugin map with only migrated keys must be pruned cleanly"
        );
    }

    #[test]
    fn test_scry_core_temp_sandbox_roots_and_help_branding() {
        assert_eq!(
            test_temp_root().file_name().and_then(|n| n.to_str()),
            Some("scry-tests")
        );
        assert_eq!(
            test_process_temp_dir().file_name().and_then(|n| n.to_str()),
            Some("scry")
        );
        let help = format_shell_help("scry", "scry", false, &[]);
        assert!(help.contains("scry"));
        assert!(help.contains("scry [OPTIONS] [URL...]"));
    }

    #[test]
    fn test_stream_selection_screenshot_filename_tokens_and_legacy_chan_migration() {
        // 1. VirtualStream owns StreamSelection (`selected_keys` + `selected_only`)
        let mut vs = VirtualStream::<u8>::new();
        assert!(vs.selected_keys().is_empty());
        assert!(!vs.is_selected_only());
        assert_eq!(vs.expansion_state_hash(), 0);

        vs.focused_idx = 1;
        assert_eq!(vs.toggle_focused_card_selected(&[100, 200, 300]), Some((200, true)));
        assert!(vs.is_card_selected(200));
        assert!(!vs.is_card_selected(100));
        assert!(vs.toggle_card_selected(300));
        assert_eq!(vs.selected_count(), 2);
        let sel_hash = vs.expansion_state_hash();
        assert_ne!(sel_hash, 0);

        assert!(vs.toggle_selected_only());
        assert!(vs.is_selected_only());
        assert_ne!(vs.expansion_state_hash(), sel_hash);

        // Clearing selection resets both `selected_keys` and `selected_only`
        assert!(vs.clear_selection());
        assert!(vs.selected_keys().is_empty());
        assert!(!vs.is_selected_only());
        assert_eq!(vs.expansion_state_hash(), 0);

        // 2. Generalized ScreenshotFilenameConfig expands all tokens across Chan, X, and UnifiedFeed
        let default_cfg = ScreenshotFilenameConfig::default();
        let fixed_unix: i64 = 1_700_000_000; // 2023-11-14 22:13:20 UTC

        let chan_ctx = ScreenshotFilenameContext {
            plugin: "chan".to_string(),
            site: "4chan".to_string(),
            collection: "g".to_string(),
            stream: "100".to_string(),
            author: "anonymous".to_string(),
            title: "/g/ - OP".to_string(),
            mode: "all".to_string(),
            scope: ScreenshotCaptureScope::SelectedOrFocused,
            item_ids: vec![101],
            is_container: false,
        };
        assert_eq!(
            default_cfg.format_filename_utc(&chan_ctx, fixed_unix),
            "20231114221320-g-100-p101.png"
        );

        let custom_cfg = ScreenshotFilenameConfig {
            thread_template: "{%Y-%m-%d}-{plugin}-{site}-{collection}-{stream}-{author}-{target}"
                .to_string(),
            container_template: "{%Y%m%d%H%M%S}-{plugin}-{title}-{target}".to_string(),
            target_single_post: "id-{post}".to_string(),
            target_selected_posts: "sel-{first}-{last}-{count}".to_string(),
            target_full_stream: "full-{mode}".to_string(),
        };
        let x_ctx = ScreenshotFilenameContext {
            plugin: "x".to_string(),
            site: "x".to_string(),
            collection: "@alice".to_string(),
            stream: "88001".to_string(),
            author: "alice".to_string(),
            title: "@alice status 88001".to_string(),
            mode: "thread".to_string(),
            scope: ScreenshotCaptureScope::SelectedOrFocused,
            item_ids: vec![88001, 88003],
            is_container: false,
        };
        assert_eq!(
            custom_cfg.format_filename_utc(&x_ctx, fixed_unix),
            "2023-11-14-x-x-@alice-88001-alice-sel-88001-88003-2.png"
        );

        let uf_ctx = ScreenshotFilenameContext {
            plugin: "scry".to_string(),
            site: "unified-feed".to_string(),
            collection: "unified-feed".to_string(),
            stream: "all-streams".to_string(),
            author: "feed".to_string(),
            title: "All Streams".to_string(),
            mode: "feed".to_string(),
            scope: ScreenshotCaptureScope::FullStream,
            item_ids: vec![10, 20, 30],
            is_container: true,
        };
        assert_eq!(
            custom_cfg.format_filename_utc(&uf_ctx, fixed_unix),
            "20231114221320-scry-all-streams-full-feed.png"
        );

        // 3. Legacy `chan.json` screenshot settings migrate into `ShellSettings` & `SettingsBundle`
        let legacy_bundle_json = r#"{
            "version": 1,
            "shell": { "theme": "nord" },
            "plugins": {
                "chan": {
                    "screenshot_save_to_archive": false,
                    "screenshot_copy_to_clipboard": true,
                    "screenshots_directory": "/tmp/custom-chan-shots",
                    "screenshot_storage_mode": "relative_to_data",
                    "screenshot_filename_config": {
                        "thread_template": "{board}_{thread}_{target}",
                        "container_template": "mix_{title}_{target}",
                        "target_single_post": "no{post}",
                        "target_selected_posts": "s_{first}_{last}",
                        "target_full_stream": "m_{mode}"
                    }
                }
            }
        }"#;
        let bundle = SettingsBundle::from_json_str(legacy_bundle_json).expect("valid bundle");
        assert!(!bundle.shell.screenshot_save_to_disk);
        assert!(bundle.shell.screenshot_copy_to_clipboard);
        assert_eq!(
            bundle.shell.screenshots_directory_override,
            Some(std::path::PathBuf::from("/tmp/custom-chan-shots"))
        );
        assert_eq!(
            bundle.shell.screenshot_storage_mode,
            ScreenshotStorageMode::RelativeToArchive
        );
        assert_eq!(
            bundle.shell.screenshot_filename_config.thread_template,
            "{board}_{thread}_{target}"
        );
    }

    #[test]
    fn test_virtual_stream_inline_reply_tree_dfs_dismiss_and_per_path_attachments() {
        let mut vs = VirtualStream::<NestedPath>::new();
        vs.reply_tree = InlineReplyTree::with_config(3, true, false);

        // 1. `c` (`toggle_root_targets`) expands direct replies (sorted, deduplicated, self-cycle skipped)
        let r_out = vs.reply_tree.toggle_root_targets(100, [110, 100, 105, 110]);
        assert!(r_out.expanded);
        assert_eq!(
            vs.reply_tree.edges(),
            &[(vec![100], 105), (vec![100], 110)]
        );

        // 2. `C` (`toggle_subtree_targets`) under [100, 105] skips ancestor cycle 100 & self 105, expands 108
        let sub_out = vs
            .reply_tree
            .toggle_subtree_targets(vec![100, 105], [100, 105, 108]);
        assert!(sub_out.expanded);
        assert_eq!(
            vs.reply_tree.dfs_paths(100),
            vec![vec![100, 105], vec![100, 105, 108], vec![100, 110]]
        );

        // Depth cap (max_depth = 3 -> max path len = 4) allows [100, 105, 108, 109] and rejects depth 4
        assert!(
            vs.reply_tree
                .toggle_subtree_targets(vec![100, 105, 108], [109])
                .expanded
        );
        assert!(
            !vs.reply_tree
                .toggle_subtree_targets(vec![100, 105, 108, 109], [112])
                .expanded
        );

        // 3. `J` / `K` pre-order DFS cursor stepping with wrap-around back to root (`None`)
        assert_eq!(vs.step_inline_reply_dfs(100, true), Some(Some(vec![100, 105])));
        assert_eq!(
            vs.step_inline_reply_dfs(100, true),
            Some(Some(vec![100, 105, 108]))
        );
        assert_eq!(
            vs.step_inline_reply_dfs(100, true),
            Some(Some(vec![100, 105, 108, 109]))
        );
        assert_eq!(vs.step_inline_reply_dfs(100, true), Some(Some(vec![100, 110])));
        assert_eq!(vs.step_inline_reply_dfs(100, true), Some(None));
        assert_eq!(vs.step_inline_reply_dfs(100, false), Some(Some(vec![100, 110])));

        // 4. Per-path active media attachment cycling (`{` / `}`) & pruning when ancestor branch un-nests
        assert_eq!(vs.active_attachment_at_path(&[100, 105], 3), 0);
        assert_eq!(vs.cycle_attachment_at_path(vec![100, 105], 3, true), Some(1));
        assert_eq!(vs.cycle_attachment_at_path(vec![100, 105], 3, true), Some(2));
        assert_eq!(vs.cycle_attachment_at_path(vec![100, 105], 3, true), Some(0));
        assert_eq!(vs.cycle_attachment_at_path(vec![100, 105], 3, false), Some(2));
        assert_eq!(
            vs.cycle_attachment_at_path(vec![100, 105, 108], 4, true),
            Some(1)
        );
        vs.set_attachment_expanded(100, Some(vec![100, 105, 108]), 1, true);

        // 5. `d` (`dismiss_focused_inline_reply`) on [100, 105] prunes [100, 105] + descendants,
        //    marks (vec![100], 105) user-collapsed (blocking auto-seed!), cleans media/attachment state,
        //    and advances `sub_focus` to next sibling `[100, 110]`!
        vs.sub_focus = Some(vec![100, 105]);
        let next_focus = vs.dismiss_focused_inline_reply();
        assert_eq!(next_focus, Some(Some(vec![100, 110])));
        assert_eq!(vs.sub_focus, Some(vec![100, 110]));
        assert_eq!(vs.active_attachment_at_path(&[100, 105, 108], 4), 0);
        assert!(
            !vs.is_attachment_expanded(100, Some(&vec![100, 105, 108]), 1),
            "Collapsing ancestor branch must prune descendant expanded media"
        );
        assert!(vs.reply_tree.is_user_collapsed(&[100], 105));
        assert!(
            !vs.reply_tree.seed_auto_edge(vec![100], 105),
            "User-collapsed edge must never be re-expanded by auto-seeding"
        );

        // Dismissing last remaining nested card [100, 110] returns focus to root (`None`)
        assert_eq!(vs.dismiss_focused_inline_reply(), Some(None));
        assert_eq!(vs.sub_focus, None);
        assert!(vs.reply_tree.is_empty());
    }

    #[test]
    fn test_virtual_stream_expanded_filter_stubs_card_stub_spec_and_slash_regex_feed_search() {
        use std::borrow::Cow;

        let mut vs: VirtualStream<()> = VirtualStream::new();
        assert_eq!(vs.expansion_state_hash(), 0);
        assert!(!vs.is_filter_stub_expanded(503));
        assert!(vs.toggle_filter_stub_expanded(503));
        assert!(vs.is_filter_stub_expanded(503));
        let h_expanded = vs.expansion_state_hash();
        assert_ne!(
            h_expanded, 0,
            "Expanding a filter stub must change expansion_state_hash so virtual row caches invalidate"
        );
        assert!(!vs.toggle_filter_stub_expanded(503));
        assert!(!vs.is_filter_stub_expanded(503));
        assert_eq!(vs.expansion_state_hash(), 0);

        let stub = CollapsedCardStubSpec::new(
            "post by @alice",
            Some(Cow::Borrowed("Keyword \"spoiler\"")),
        );
        assert_eq!(
            stub.format_label(),
            "🔇 Filtered post by @alice (Keyword \"spoiler\") — activate to expand"
        );
        let spec = stub.to_card_spec(1.0, CardPadding::from([10.0, 14.0]), false);
        let (_, outer_w, outer_h) = compute_universal_card_geometry(
            &spec,
            CardWidthMode::Tight,
            760.0,
            960.0,
            700.0,
            32.0,
            false,
            None,
        );
        assert!((240.0..=760.0).contains(&outer_w));
        assert!(
            outer_h <= 42.0,
            "Collapsed filter stub spec must size to a compact single-row card height, got {outer_h}"
        );

        let items = vec![
            FeedItem {
                id: "1".to_string(),
                plugin_id: "notes".to_string(),
                source_tab_id: 1,
                source_label: "notes://one".to_string(),
                body_summary: "Café ÜBER alles on Tokio".to_string(),
                ..Default::default()
            },
            FeedItem {
                id: "2".to_string(),
                plugin_id: "chan".to_string(),
                source_tab_id: 2,
                source_label: "/g/ - Technology".to_string(),
                body_summary: "Plain C kernel notes".to_string(),
                ..Default::default()
            },
        ];
        assert_eq!(matching_feed_item_indices(&items, "/tokio|kernel/i"), vec![0, 1]);
        assert_eq!(matching_feed_item_indices(&items, "/TOKIO/c"), Vec::<usize>::new());
        assert_eq!(matching_feed_item_indices(&items, "über"), vec![0]);
        assert_eq!(matching_feed_item_indices(&items, "/g/"), vec![1]);
    }
}
