#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use iced::advanced::renderer::Headless;
use iced::advanced::widget::operation::Outcome;
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Layout, Widget, layout, renderer};
use scry_core::{ShellTabKind, TabTree, TestSandbox};
use scry_egui::find_span_screen_rect;
use scry_plugin_chan::egui_view::egui_post_comment_id;
use scry_plugin_chan::egui_view::rich_comment::RenderedCommentInspection;
use scry_plugin_chan::gui::components::thread_view::post_card_id;
use scry_plugin_chan::model::api::post::QuoteTarget;
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::model::settings::SettingsMessage;
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanCore, ChanIcedView, ChanPlugin, Message};
use scry_runtime::ShellAction;

#[tokio::test]
async fn chan_inline_search_match_span_highlights_and_quote_links_work_across_iced_and_egui() {
    let sample_thread = || {
        Thread::new(vec![
            Post {
                no: 600_100,
                com: Some("Compiler latency benchmark baseline".to_string()),
                ..Default::default()
            },
            Post {
                no: 600_101,
                resto: 600_100,
                com: Some(
                    "&gt;&gt;600100<br><span class=\"quote\">&gt;fast incremental linking</span><br>Check SIMD vectorization at https://example.org/simd"
                        .to_string(),
                ),
                ..Default::default()
            },
        ])
    };

    // =========================================================================
    // 1. Headless ChanEguiView: inline search-match highlight on matched spans
    //    while preserving >>600100 quote link hit-testing & Galley cache reuse
    // =========================================================================
    {
        let sandbox = TestSandbox::new("chan_egui_inline_search_hl");
        let profile =
            scry_egui::ShellProfile::sandboxed("scry-chan-egui", "scry-chan", true, &sandbox)
                .with_toolkit_id("egui");
        let mut router = scry_egui::ViewRouter::new();
        router.register_plugin(ChanPlugin::new_plugin());
        let mut init_tree: TabTree<scry_egui::PluginRoute> = TabTree::new();
        init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        let mut shell = scry_egui::BrowserShell::new_with_tree(profile, router, init_tree);
        for msg in [
            SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SiteImageBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SiteStaticBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SiteSysBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SaveSiteConfig,
        ] {
            shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, Message::Settings(msg));
        }
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
        );
        shell.submit_url("/g/thread/600100");
        let tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("chan egui tid");
        for _ in 0..40 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            let _ = shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
            );
            if !shell
                .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
                .is_some_and(|c| c.is_refreshing)
            {
                break;
            }
        }
        let repo = shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .repo
            .clone();
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            Message::prepared_thread(
                &repo,
                false,
                tid,
                "g".to_string(),
                600_100,
                false,
                Ok(sample_thread()),
            ),
        );

        for _ in 0..2 {
            let _ = shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
            );
        }

        let wid = shell
            .workspace()
            .focused_id()
            .expect("window id");
        let _ = shell.dispatch_shell(ShellAction::SearchQueryChanged {
            window_id: wid,
            query: "vectorization".to_string(),
        });
        let _ = shell.dispatch_shell(ShellAction::SearchToggleHighlight { window_id: wid });

        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
        );

        let inspected: RenderedCommentInspection = ctx
            .data(|d| d.get_temp(egui_post_comment_id(tid, &[600_101])))
            .expect("Post 600101 RenderedCommentInspection");
        let palette = shell.content_palette();
        let sess_dbg = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| {
                (
                    s.in_page_search_query().to_string(),
                    s.in_page_search_highlight(),
                    s.active_highlight_matcher().is_some(),
                )
            });
        let secs_dbg: Vec<(String, egui::Color32, egui::Color32)> = inspected
            .galley
            .job
            .sections
            .iter()
            .map(|sec| {
                (
                    inspected
                        .galley
                        .job
                        .text
                        .get(sec.byte_range.start.0..sec.byte_range.end.0)
                        .unwrap_or("")
                        .to_string(),
                    sec.format.background,
                    sec.format.color,
                )
            })
            .collect();
        assert!(
            inspected.galley.job.sections.iter().any(|sec| {
                inspected
                    .galley
                    .job
                    .text
                    .get(sec.byte_range.start.0..sec.byte_range.end.0)
                    .is_some_and(|s| s.contains("vectorization"))
                    && sec.format.background == palette.match_highlight
                    && sec.format.color == scry_egui::contrast_text_on_highlight(&palette)
            }),
            "ChanEguiView must highlight matched spans inline with palette.match_highlight: sess={sess_dbg:?}, palette_hl={:?}, secs={secs_dbg:?}",
            palette.match_highlight
        );

        // Verify `>>600100` quote link hit-testing remains intact alongside search highlight!
        let quote_rect = find_span_screen_rect(
            &inspected.galley,
            inspected.rect,
            &inspected.spans,
            |t| *t == QuoteTarget::Local(600_100),
        )
        .expect(">>600100 quote span rect");
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(quote_rect.center()),
                    egui::Event::PointerButton {
                        pos: quote_rect.center(),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerButton {
                    pos: quote_rect.center(),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
        let has_nested = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .is_some_and(|s| {
                s.nested_quotes()
                    .iter()
                    .any(|(p, q)| p.as_slice() == [600_101] && *q == 600_100)
            });
        assert!(
            has_nested,
            "clicking >>600100 on a search-highlighted comment must still nest post 600100"
        );
    }

    // =========================================================================
    // 2. Headless ChanIcedView: inline search-match pixel highlight inside
    //    Post 600101's card body!
    // =========================================================================
    {
        let sandbox = TestSandbox::new("chan_iced_inline_search_hl");
        let profile =
            scry_iced::ShellProfile::sandboxed("scry-chan-iced", "scry-chan", true, &sandbox)
                .with_toolkit_id("iced");
        let router = scry_iced::ViewRouter::new().with_plugin(scry_iced::ViewPlugin::new(
            ChanCore::new(),
            ChanIcedView::default(),
        ));
        let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
        shell.enable_headless_task_capture();
        for msg in [
            SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SiteImageBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SiteStaticBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SiteSysBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SaveSiteConfig,
        ] {
            let _ = shell.send_plugin_message::<ChanCore>(CHAN_PLUGIN_ID, Message::Settings(msg));
        }

        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged("/g/thread/600100".to_string()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        shell.settle_plugin_tasks_async().await;
        let tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("chan iced tid");
        let repo = shell
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan core")
            .repo
            .clone();
        let _ = shell.send_plugin_message::<ChanCore>(
            CHAN_PLUGIN_ID,
            Message::prepared_thread(
                &repo,
                false,
                tid,
                "g".to_string(),
                600_100,
                false,
                Ok(sample_thread()),
            ),
        );

        let mut renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("tiny-skia");
        let win_size = iced::Size::new(1280.0, 900.0);
        let limits = layout::Limits::new(iced::Size::ZERO, win_size);
        let viewport = iced::Rectangle::with_size(win_size);
        let palette = shell.content_palette_for_plugin(Some(CHAN_PLUGIN_ID));
        let hl_rgb = [
            (palette.match_highlight.r * 255.0).round() as i32,
            (palette.match_highlight.g * 255.0).round() as i32,
            (palette.match_highlight.b * 255.0).round() as i32,
        ];

        let measure_card_and_hl_px =
            |sh: &scry_iced::BrowserShell, ren: &mut iced::Renderer| -> usize {
                let mut tree = Tree::empty();
                let mut elem = sh.view();
                tree.diff(&mut elem);
                elem.layout(&mut tree, ren, &limits);
                let sz = tree.size;
                let mut op = scry_iced::find_bounds(post_card_id(600_101));
                elem.operate(
                    &mut tree,
                    Layout::new(sz),
                    &viewport,
                    ren,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                let r = match op.finish() {
                    Outcome::Some(Some(pl)) => pl.card_screen_bounds,
                    _ => panic!("expected post 600_101 card bounds"),
                };
                // Inset by 8px inside card so the outer matched-card border is excluded and ONLY
                // interior comment body pixels are counted!
                let x0 = ((r.x + 8.0).max(0.0) as usize).min(1279);
                let x1 = ((r.x + r.width - 8.0).ceil().max(0.0) as usize).min(1280);
                let y0 = ((r.y + 24.0).max(0.0) as usize).min(899);
                let y1 = ((r.y + r.height - 6.0).ceil().max(0.0) as usize).min(900);

                <iced::Renderer as iced::advanced::Renderer>::reset(ren, viewport);
                elem.draw(
                    &tree,
                    ren,
                    &iced::Theme::Dark,
                    &iced::advanced::renderer::Style {
                        text_color: palette.text_primary,
                    },
                    Layout::new(sz),
                    iced::advanced::mouse::Cursor::Unavailable,
                    &viewport,
                );
                let rgba = <iced::Renderer as Headless>::screenshot(
                    ren,
                    iced::Size::new(1280, 900),
                    1.0,
                    palette.bg_base,
                );
                let mut matches = 0usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let idx = (y * 1280 + x) * 4;
                        if let Some(px) = rgba.get(idx..idx + 4) {
                            let dr = (i32::from(px[0]) - hl_rgb[0]).abs();
                            let dg = (i32::from(px[1]) - hl_rgb[1]).abs();
                            let db = (i32::from(px[2]) - hl_rgb[2]).abs();
                            if dr <= 22 && dg <= 22 && db <= 22 {
                                matches += 1;
                            }
                        }
                    }
                }
                matches
            };

        let before_px = measure_card_and_hl_px(&shell, &mut renderer);
        let _ = shell.update(scry_iced::ShellMessage::SearchBar(
            scry_iced::SearchBarMessage::QueryChanged("vectorization".to_string()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::SearchBar(
            scry_iced::SearchBarMessage::ToggleHighlight,
        ));
        let after_px = measure_card_and_hl_px(&shell, &mut renderer);
        assert!(
            after_px > before_px + 80,
            "ChanIcedView must render inline palette.match_highlight span background inside Post 600101 comment body (before={before_px}, after={after_px})"
        );
    }
}
