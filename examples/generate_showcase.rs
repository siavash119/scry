use std::path::Path;

use iced::Widget as _;
use scry_core::{ContainerViewMode, MediaKey, ShellCommand, TestSandbox, ThemePreset};
use scry_iced::{
    BrowserShell, DefaultViewMessage, DropPosition, DropTarget, ShellMessage, ShellProfile,
    SidebarMessage, ViewRouter,
};
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin};
use scry_plugin_reddit::{
    REDDIT_PLUGIN_ID, RedditComment, RedditCommentNode, RedditCommentTree, RedditMediaKind,
    RedditPlugin, RedditSubmission,
};
use scry_plugin_rss::{RSS_PLUGIN_ID, RssEntry, RssFeed, RssPlugin};
use scry_plugin_x::{
    ConversationThreadData, XAuthor, XMediaAttachment, XMediaKind, XPlugin, XPost, X_PLUGIN_ID,
};
use scry_runtime::ShellAction;

/// Generates a crisp procedural image (smooth diagonal gradient + subtle geometric accents) so
/// thumbnails in the showcase screenshots look clean and authentic without external downloads.
fn write_art_png(path: &Path, w: u32, h: u32, c0: [u8; 3], c1: [u8; 3], accent: [u8; 3]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut img = image::RgbaImage::new(w, h);
    for y in 0..h {
        let fy = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let fx = x as f32 / w.max(1) as f32;
            let t = (fx * 0.65 + fy * 0.35).clamp(0.0, 1.0);
            let mut r = (c0[0] as f32 * (1.0 - t) + c1[0] as f32 * t) as u8;
            let mut g = (c0[1] as f32 * (1.0 - t) + c1[1] as f32 * t) as u8;
            let mut b = (c0[2] as f32 * (1.0 - t) + c1[2] as f32 * t) as u8;

            if x % 32 == 0 || y % 32 == 0 {
                r = r.saturating_add(10);
                g = g.saturating_add(10);
                b = b.saturating_add(14);
            }
            let dx = fx - 0.68;
            let dy = fy - 0.36;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < 0.22 {
                let blend = (1.0 - dist / 0.22) * 0.72;
                r = (r as f32 * (1.0 - blend) + accent[0] as f32 * blend) as u8;
                g = (g as f32 * (1.0 - blend) + accent[1] as f32 * blend) as u8;
                b = (b as f32 * (1.0 - blend) + accent[2] as f32 * blend) as u8;
            }
            let ridge = 0.66 + 0.08 * (fx * 9.0).sin() + 0.05 * (fx * 19.0 + 1.2).cos();
            if fy > ridge {
                r = (r as f32 * 0.35) as u8;
                g = (g as f32 * 0.38) as u8;
                b = (b as f32 * 0.45) as u8;
            }
            img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }
    image::DynamicImage::ImageRgba8(img)
        .to_rgb8()
        .save(path)
        .expect("save art image");
}

async fn render_shell_to_png(
    shell: &BrowserShell,
    out_path: &Path,
    logical_w: f32,
    logical_h: f32,
) {
    let sh = shell.shell_settings();
    let palette = scry_iced::resolve_palette(&sh.theme, sh.custom_colors.as_ref());

    for pass in 0..3 {
        let root = iced::widget::container(shell.view())
            .width(logical_w)
            .height(logical_h)
            .boxed();
        let (w, h, _rgba, png_bytes) =
            scry_iced::render_element_to_png(root, logical_w, &palette).expect("render png");
        if pass == 2 {
            std::fs::write(out_path, &png_bytes).expect("save screenshot png");
            println!("Saved {} ({w}x{h})", out_path.display());
        } else {
            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        }
    }
}

fn set_theme(shell: &mut BrowserShell, preset: ThemePreset) {
    let _ = shell.apply_settings(|ctrl, _| ctrl.set_global_theme(preset.id()));
}

fn open_url(shell: &mut BrowserShell, url: &str) -> u64 {
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        url.to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active tab id")
}

fn run_cmd(shell: &mut BrowserShell, command: ShellCommand) {
    let _ = shell.shell_core_mut().dispatch(ShellAction::Command {
        window_id: None,
        command,
    });
}

fn rename_tab(shell: &mut BrowserShell, tab_id: u64, title: &str) {
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::StartRename(tab_id)));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::RenameInputChanged(
        title.to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::RenameSubmitted));
}

#[tokio::main]
async fn main() {
    let out_dir = Path::new("pictures");
    std::fs::create_dir_all(out_dir).expect("create pictures/");

    let sandbox = TestSandbox::new("showcase_screenshots");
    let media_dir = sandbox.path().join("showcase_media");
    std::fs::create_dir_all(&media_dir).expect("create media dir");

    let x_img1 = media_dir.join("x_img1.png");
    let x_img2 = media_dir.join("x_img2.png");
    let reddit_op_img = media_dir.join("reddit_op.png");
    let rss_img = media_dir.join("rss_img.png");

    write_art_png(&x_img1, 480, 320, [30, 30, 46], [88, 91, 112], [203, 166, 247]);
    write_art_png(&x_img2, 480, 320, [24, 24, 37], [69, 71, 90], [243, 139, 168]);
    write_art_png(&reddit_op_img, 460, 280, [28, 25, 23], [92, 45, 28], [249, 115, 22]);
    write_art_png(&rss_img, 420, 240, [22, 32, 42], [48, 72, 98], [56, 189, 248]);

    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(XPlugin::new());
    router.register_plugin(RedditPlugin::new());
    router.register_plugin(RssPlugin::new());
    let (mut shell, _) = BrowserShell::new(profile, router);

    // 1. Open Chan /g/ thread in default tab, then create UnifiedFeed Container + X, Reddit, RSS tabs
    let chan_tid = open_url(&mut shell, "https://boards.4chan.org/g/thread/110561735");

    // Create a UnifiedFeed container folder
    run_cmd(&mut shell, ShellCommand::NewContainer);
    let container_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container tid");
    rename_tab(&mut shell, container_tid, "Tech & Rust Feed");
    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::SetContainerMode(container_tid, ContainerViewMode::UnifiedFeed),
    ));

    // Open X, Reddit, and RSS tabs, then nest them inside the UnifiedFeed container
    run_cmd(&mut shell, ShellCommand::NewTab);
    let x_tid = open_url(&mut shell, "https://x.com/rustlang/status/1890001001");
    run_cmd(&mut shell, ShellCommand::NewTab);
    let reddit_tid = open_url(
        &mut shell,
        "https://www.reddit.com/r/rust/comments/1rust99/scry_browser/",
    );
    run_cmd(&mut shell, ShellCommand::NewTab);
    let rss_tid = open_url(&mut shell, "rss:https://blog.rust-lang.org/feed.xml");

    for child_tid in [x_tid, reddit_tid, rss_tid] {
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::DragStarted(child_tid)));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::DragOver(DropTarget {
            target_id: container_tid,
            position: DropPosition::Into,
        })));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::Drop));
    }

    // Add a Private Tab to showcase PrivateTab badge in sidebar
    run_cmd(&mut shell, ShellCommand::NewPrivateTab);
    let _priv_tid = open_url(&mut shell, "https://boards.4chan.org/sci/catalog");

    // Clean up tab titles in sidebar
    rename_tab(&mut shell, chan_tid, "/g/ — Native Rust desktop browsers");
    rename_tab(&mut shell, x_tid, "@rustlang — Zero-copy streams");
    rename_tab(&mut shell, reddit_tid, "r/rust — scry desktop browser");
    rename_tab(&mut shell, rss_tid, "Inside Rust Blog");

    // Populate realistic Chan /g/ thread data + thumbnails + archive record
    let now_ts: i64 = 1_765_648_200;
    let p0 = Post {
        no: 110561735,
        sub: Some("Native Rust desktop browsers & Iced 0.15".to_string()),
        name: "Anonymous".to_string(),
        time: (now_ts - 2400) as u64,
        filename: Some("iced_vello_architecture".to_string()),
        ext: Some(".png".to_string()),
        w: Some(1920),
        h: Some(1080),
        fsize: Some(412_800),
        tim: Some(1765645800001),
        com: Some(
            "<span class=\"quote\">&gt;mfw a multi-plugin desktop browser uses 60 MB RAM instead of 4 GB</span><br>\
             <span class=\"quote\">&gt;full Vim keybinds, Tree Style Tabs, offline SQLite archiving, zero Electron</span><br><br>\
             Anyone else building native GUI apps with Iced + wgpu or egui lately? Virtualized streams + HiDPI SVG icons feel insanely snappy."
                .to_string(),
        ),
        ..Default::default()
    };
    let p1 = Post {
        no: 110561789,
        resto: 110561735,
        name: "Anonymous".to_string(),
        time: (now_ts - 1800) as u64,
        com: Some(
            "<a href=\"#p110561735\" class=\"quotelink\">&gt;&gt;110561735</a><br>\
             The biggest win is offline-first SQLite caching. Closing a thread and still having full-text search + archived media locally without a browser eating 80 tabs of Chromium processes is unbeatable."
                .to_string(),
        ),
        ..Default::default()
    };
    let p2 = Post {
        no: 110561842,
        resto: 110561735,
        name: "Anonymous".to_string(),
        time: (now_ts - 1100) as u64,
        filename: Some("flamegraph_60fps".to_string()),
        ext: Some(".png".to_string()),
        w: Some(1280),
        h: Some(720),
        fsize: Some(184_200),
        tim: Some(1765647100002),
        com: Some(
            "<a href=\"#p110561789\" class=\"quotelink\">&gt;&gt;110561789</a><br>\
             <span class=\"quote\">&gt;60fps scrolling with 500+ posts and streaming 4-frame GIF ring buffers</span><br>\
             Inline reply nesting (press <code>c</code> on any post) is genuinely better than jumping up and down a 400-post thread."
                .to_string(),
        ),
        ..Default::default()
    };
    let p3 = Post {
        no: 110561904,
        resto: 110561735,
        name: "Anonymous".to_string(),
        time: (now_ts - 420) as u64,
        com: Some(
            "<a href=\"#p110561842\" class=\"quotelink\">&gt;&gt;110561842</a><br>\
             Agreed. Plus having 4chan, 8chan, X, Reddit, and RSS all share the exact same keybinds and unified feed containers means I barely touch the mouse anymore."
                .to_string(),
        ),
        ..Default::default()
    };
    let chan_thread = Thread {
        posts: vec![p0.clone(), p1, p2.clone(), p3],
        ..Default::default()
    };

    if let Some(chan_core) = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID) {
        let store = chan_core.repo.archive_store();
        let p0_thumb = store.thread_thumbnail_save_path("g", 110561735, &p0);
        let p2_thumb = store.thread_thumbnail_save_path("g", 110561735, &p2);
        write_art_png(&p0_thumb, 320, 220, [26, 27, 38], [65, 72, 104], [122, 162, 247]);
        write_art_png(&p2_thumb, 280, 190, [24, 34, 48], [42, 74, 82], [115, 218, 202]);
        let _ = store.save_thread("g", 110561735, &chan_thread);
        store.warm_thread_media_cache("g", 110561735, &chan_thread);
    }
    if let Some(tabs) = shell.plugin_tabs_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
        && let Some(tab) = tabs.get_mut(chan_tid)
    {
        tab.set_thread_data(Some(chan_thread));
        tab.set_last_refreshed_unix(Some(now_ts - 12));
    }

    // Populate realistic X ConversationThread
    if let Some(tabs) = shell.plugin_tabs_mut::<XPlugin>(X_PLUGIN_ID)
        && let Some(tab) = tabs.get_mut(x_tid)
    {
        let rust_author = XAuthor {
            rest_id: "u_rust".to_string(),
            name: "Rust Systems".to_string(),
            handle: "rustlang".to_string(),
            verified: true,
            ..Default::default()
        };
        let dev_author = XAuthor {
            rest_id: "u_dev".to_string(),
            name: "Maya Lin".to_string(),
            handle: "mayalin_dev".to_string(),
            verified: true,
            ..Default::default()
        };
        let sys_author = XAuthor {
            rest_id: "u_sys".to_string(),
            name: "Kieran Patel".to_string(),
            handle: "kieran_gpu".to_string(),
            ..Default::default()
        };

        let quoted = XPost {
            status_id: 1889999000,
            author: sys_author.clone(),
            text: "Bounded 4-frame GIF ring buffers + 2048px GPU atlas tiling keeps VRAM flat even on media-heavy threads.".to_string(),
            created_at_unix: now_ts - 7200,
            created_at_display: "2h ago".to_string(),
            like_count: 842,
            repost_count: 134,
            ..Default::default()
        };

        let focal = XPost {
            status_id: 1890001001,
            author: rust_author,
            text: "Shipping zero-copy virtualized streams in native Rust desktop UIs: O(1) projection caching, tight adaptive card widths, and inline animated GIF expansion.\n\nNo Chromium. No 4 GB idle footprint. Just instant keyboard-first browsing.".to_string(),
            created_at_unix: now_ts - 3600,
            created_at_display: "1h ago".to_string(),
            media: vec![
                XMediaAttachment {
                    media_id: "xm_1".to_string(),
                    kind: XMediaKind::Image,
                    thumb_url: "https://pbs.twimg.com/media/xm_1.png".to_string(),
                    full_urls: vec!["https://pbs.twimg.com/media/xm_1.png".to_string()],
                    video_mp4_url: None,
                    alt_text: Some("Architecture overview".to_string()),
                    width: Some(480),
                    height: Some(320),
                    thumb_key: None,
                    full_key: None,
                },
                XMediaAttachment {
                    media_id: "xm_2".to_string(),
                    kind: XMediaKind::Gif,
                    thumb_url: "https://pbs.twimg.com/media/xm_2.png".to_string(),
                    full_urls: Vec::new(),
                    video_mp4_url: Some("https://video.twimg.com/tweet_video/xm_2.mp4".to_string()),
                    alt_text: Some("Live scroll demo".to_string()),
                    width: Some(480),
                    height: Some(320),
                    thumb_key: None,
                    full_key: None,
                },
            ],
            quoted_post: Some(Box::new(quoted)),
            reply_count: 42,
            repost_count: 318,
            like_count: 2490,
            bookmark_count: 615,
            view_count: Some(128_400),
            ..Default::default()
        };

        let r1 = XPost {
            status_id: 1890001050,
            author: dev_author,
            text: "Flat chronological view with on-demand inline reply nesting (`c` / `J` / `K`) makes long X threads actually readable without losing your place.".to_string(),
            created_at_unix: now_ts - 2100,
            created_at_display: "35m ago".to_string(),
            in_reply_to_status_id: Some(1890001001),
            in_reply_to_handle: Some("rustlang".to_string()),
            reply_count: 3,
            repost_count: 14,
            like_count: 187,
            bookmark_count: 29,
            view_count: Some(9_400),
            ..Default::default()
        };

        let r2 = XPost {
            status_id: 1890001099,
            author: sys_author,
            text: "And pressing `A` archives the entire conversation + media into local SQLite WAL with zero external dependencies.".to_string(),
            created_at_unix: now_ts - 900,
            created_at_display: "15m ago".to_string(),
            in_reply_to_status_id: Some(1890001050),
            in_reply_to_handle: Some("mayalin_dev".to_string()),
            reply_count: 1,
            repost_count: 5,
            like_count: 94,
            ..Default::default()
        };

        tab.set_thread(Some(ConversationThreadData {
            focal_status_id: 1890001001,
            ancestors: Vec::new(),
            focal_post: Some(focal),
            replies: vec![(r1, 1), (r2, 2)],
            reply_cursors: Vec::new(),
            bottom_cursor: None,
        }));
        tab.media_thumbs.insert("xm_1".to_string(), MediaKey::disk(&x_img1));
        tab.media_origs.insert("xm_1".to_string(), MediaKey::disk(&x_img1));
        tab.media_thumbs.insert("xm_2".to_string(), MediaKey::disk(&x_img2));
        tab.media_origs.insert("xm_2".to_string(), MediaKey::disk(&x_img2));
        tab.loading = false;
        tab.last_refreshed_unix = Some(now_ts - 30);
        tab.stream.focused_idx = 0;
    }

    // Populate realistic Reddit /r/rust thread
    if let Some(tabs) = shell.plugin_tabs_mut::<RedditPlugin>(REDDIT_PLUGIN_ID)
        && let Some(tab) = tabs.get_mut(reddit_tid)
    {
        let sub = RedditSubmission {
            id: "1rust99".to_string(),
            fullname: "t3_1rust99".to_string(),
            subreddit: "rust".to_string(),
            title: "Show r/rust: scry — an offline-first Tree Style Tab desktop browser in Rust (Iced + egui)".to_string(),
            author: "systems_craft".to_string(),
            flair_text: Some("Showcase".to_string()),
            score: 1420,
            num_comments: 94,
            created_utc: now_ts - 5400,
            selftext: "Built a multi-plugin, mouseless desktop browser shell in Rust with:\n\n> Full Tree Style Tabs, cross-plugin Unified Feeds, offline SQLite archiving, and Vim-style navigation across 4chan, 8chan, X, Reddit, and RSS.\n\n```rust\n// Zero-copy MediaStore with 4-frame GIF ring & 2048px GPU atlas tiling\nMediaResidencyPolicy::WarmLru\n```".to_string(),
            permalink: "/r/rust/comments/1rust99/scry_browser/".to_string(),
            url: "https://i.redd.it/scry_showcase.png".to_string(),
            domain: "i.redd.it".to_string(),
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: RedditMediaKind::Image {
                url: "https://i.redd.it/scry_showcase.png".to_string(),
                thumb_url: Some("https://i.redd.it/scry_showcase.png".to_string()),
                width: Some(460),
                height: Some(280),
            },
            crosspost: None,
        };

        let c1 = RedditCommentNode::Comment {
            comment: RedditComment {
                id: "c_101".to_string(),
                fullname: "t1_c_101".to_string(),
                parent_id: "t3_1rust99".to_string(),
                author: "async_executor".to_string(),
                body: "Having **Flat chronological mode** as the default with on-demand inline replies (`c` / `l`) + `v` to switch to classic Threaded DFS is such a nice touch.".to_string(),
                score: 214,
                created_utc: now_ts - 4100,
                depth: 0,
                is_submitter: false,
                distinguished: None,
                stickied: false,
                author_flair: Some("tokio".to_string()),
                permalink: "/r/rust/comments/1rust99/scry_browser/c_101/".to_string(),
                inline_media: Vec::new(),
            },
            replies: vec![RedditCommentNode::Comment {
                comment: RedditComment {
                    id: "c_102".to_string(),
                    fullname: "t1_c_102".to_string(),
                    parent_id: "t1_c_101".to_string(),
                    author: "systems_craft".to_string(),
                    body: "Thanks! And `Collapse` only appears on comments that actually have replies, so leaf comments stay clean.".to_string(),
                    score: 88,
                    created_utc: now_ts - 3200,
                    depth: 1,
                    is_submitter: true,
                    distinguished: None,
                    stickied: false,
                    author_flair: Some("rustacean".to_string()),
                    permalink: "/r/rust/comments/1rust99/scry_browser/c_102/".to_string(),
                    inline_media: Vec::new(),
                },
                replies: Vec::new(),
            }],
        };

        let c2 = RedditCommentNode::Comment {
            comment: RedditComment {
                id: "c_103".to_string(),
                fullname: "t1_c_103".to_string(),
                parent_id: "t3_1rust99".to_string(),
                author: "wayland_enjoyer".to_string(),
                body: "The built-in `scry mcp` server and `--json` CLI for searching local archives is awesome. Works seamlessly in private tabs without touching disk too.".to_string(),
                score: 129,
                created_utc: now_ts - 1600,
                depth: 0,
                is_submitter: false,
                distinguished: None,
                stickied: false,
                author_flair: None,
                permalink: "/r/rust/comments/1rust99/scry_browser/c_103/".to_string(),
                inline_media: Vec::new(),
            },
            replies: Vec::new(),
        };

        tab.thread = Some(RedditCommentTree {
            submission: sub,
            roots: vec![c1, c2],
        });
        tab.downloaded_media.insert(
            "https://i.redd.it/scry_showcase.png".to_string(),
            MediaKey::disk(&reddit_op_img),
        );
        tab.loading = false;
        tab.last_refreshed_unix = Some(now_ts - 45);
        tab.stream.focused_idx = 0;
    }

    // Populate realistic RSS feed
    if let Some(tabs) = shell.plugin_tabs_mut::<RssPlugin>(RSS_PLUGIN_ID)
        && let Some(tab) = tabs.get_mut(rss_tid)
    {
        tab.feed = Some(RssFeed {
            url: "https://blog.rust-lang.org/feed.xml".to_string(),
            title: "Inside Rust Blog".to_string(),
            site_url: Some("https://blog.rust-lang.org".to_string()),
            description: Some("Updates from the Rust language & compiler teams".to_string()),
            icon_url: None,
            last_fetched_ts: Some(now_ts - 60),
            is_archived: false,
            is_full_media: false,
            etag: None,
            last_modified: None,
        });
        tab.entries = vec![RssEntry {
            key: 9001,
            feed_url: "https://blog.rust-lang.org/feed.xml".to_string(),
            entry_id: "rust-1-92".to_string(),
            title: "Announcing Rust 1.92: Faster Incremental Builds & Diagnostic Polish".to_string(),
            author: Some("The Rust Release Team".to_string()),
            link: Some("https://blog.rust-lang.org/2026/12/rust-1-92.html".to_string()),
            published_ts: Some(now_ts - 1400),
            summary: "Today we are excited to announce Rust 1.92 with improved parallel frontend throughput, tighter borrow-checker diagnostics, and stabilized std APIs.".to_string(),
            content_text: String::new(),
            media_url: Some("https://blog.rust-lang.org/images/rust-1-92.png".to_string()),
            is_read: false,
        }];
        tab.downloaded_media.insert(
            "https://blog.rust-lang.org/images/rust-1-92.png".to_string(),
            MediaKey::disk(&rss_img),
        );
        tab.loading = false;
        tab.last_refreshed_unix = Some(now_ts - 60);
    }

    // Shot 1: Chan /g/ thread in Tokyo Night
    set_theme(&mut shell, ThemePreset::TokyoNight);
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(chan_tid)));
    render_shell_to_png(&shell, &out_dir.join("01-chan-thread-tokyo-night.png"), 1440.0, 900.0).await;

    // Shot 2: X ConversationThread in Catppuccin Mocha
    set_theme(&mut shell, ThemePreset::CatppuccinMocha);
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(x_tid)));
    render_shell_to_png(&shell, &out_dir.join("02-x-thread-catppuccin.png"), 1440.0, 900.0).await;

    // Shot 3: Reddit /r/rust thread in Dark
    set_theme(&mut shell, ThemePreset::Dark);
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(reddit_tid)));
    render_shell_to_png(&shell, &out_dir.join("03-reddit-thread-dark.png"), 1440.0, 900.0).await;

    // Shot 4: Cross-plugin UnifiedFeed Container in Arc Dark
    set_theme(&mut shell, ThemePreset::ArcDark);
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(container_tid)));
    render_shell_to_png(&shell, &out_dir.join("04-unified-feed-container.png"), 1440.0, 900.0).await;

    // Shot 5: Settings (`scry://settings`) in Tokyo Night
    set_theme(&mut shell, ThemePreset::TokyoNight);
    let _ = shell.open_settings_tab(None);
    render_shell_to_png(&shell, &out_dir.join("05-settings-tokyo-night.png"), 1440.0, 900.0).await;
}
