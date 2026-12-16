//! Shared `StreamNavigationController` for standard site plugins (`Forum`, `HN`, `Reddit`, `RSS`).
//!
//! Centralizes the two biggest sources of duplicated keybind/scroll logic across plugins:
//! 1. **Catalog grid navigation** (`dispatch_catalog_action`): `Linear` vs `VimGrid` (`h/j/k/l`),
//!    `Alt+Shift+g` (`ToggleCatalogNavigationMode`), live column count from `viewport_width` /
//!    `window_width`, exclusive `Load More` tile focus, `gg`/`G`, `Ctrl+d`/`Ctrl+u`, `ToggleCatalog`,
//!    and `ScrollIntent` emission.
//! 2. **Linear stream navigation & screenshots** (`dispatch_linear_stream_action`): `j`/`k`,
//!    `[count]g`/`[count]G`, `zt`/`zb`, `Ctrl+d`/`Ctrl+u`, `Space`/`S`/`C`/`F` selection lifecycle,
//!    `Ctrl+o`/`Ctrl+i` jump list, and `Ctrl+Shift+s`/`Ctrl+Shift+p`/`Ctrl+Alt+s` screenshots.

use std::hash::Hash;

use scry_core::{
    CATALOG_CARD_OUTER_WIDTH, CatalogGridDir, CatalogNavigationMode, GRID_CARD_GAP,
    GRID_VIEWPORT_PADDING, ListingViewMode, NestedStreamCommand, NestedStreamOutcome,
    ScreenshotCaptureScope, SharedStreamAction, StreamCommand, StreamJumpList, TabId,
    VirtualStream, compute_uniform_grid_columns, step_catalog_grid, stream_page_scroll_delta,
};

use crate::{
    ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamScreenshotIntent,
    StreamScrollerKind, nested_stream_outcome_to_scroll_intent,
};

/// Computes the live catalog grid column count from the stream's measured viewport width, falling
/// back to the window width and finally `fallback_cols`.
pub fn compute_live_catalog_columns(
    viewport_width: f32,
    window_width: f32,
    fallback_cols: usize,
) -> usize {
    let raw_vp_w = if viewport_width >= 200.0 {
        viewport_width
    } else {
        window_width
    };
    if raw_vp_w >= 200.0 {
        let grid_w = (raw_vp_w - 2.0 * GRID_VIEWPORT_PADDING).max(CATALOG_CARD_OUTER_WIDTH);
        compute_uniform_grid_columns(grid_w, CATALOG_CARD_OUTER_WIDTH, GRID_CARD_GAP)
    } else {
        fallback_cols.max(1)
    }
}

/// Inputs required by [`dispatch_catalog_action`] for a single catalog-grid keybind dispatch.
#[derive(Debug, Clone, Copy)]
pub struct CatalogNavContext<'a> {
    pub tab_id: TabId,
    pub item_keys: &'a [u64],
    pub has_more: bool,
    pub window_width: f32,
    pub default_nav_mode: CatalogNavigationMode,
    pub fallback_cols: usize,
    pub count: Option<u32>,
}

/// Outcome of [`dispatch_catalog_action`].
#[derive(Debug, Clone)]
pub enum CatalogNavOutcome {
    /// Action was handled by the catalog controller; emit the optional [`ScrollIntent`].
    Handled(Option<ScrollIntent>),
    /// Action is plugin-specific (e.g., `Activate`, `Refresh`, `CopyUrl`, `Search`); handle in plugin.
    Unhandled,
}

/// Dispatches universal catalog-grid navigation actions (`Next`, `Prev`, `NestParent`/`NestChild`
/// when in `VimGrid`, `ToggleCatalogNavigationMode`, `Top`, `Bottom`, `ScrollDown`/`PageDown`,
/// `ScrollUp`/`PageUp`, `ToggleCatalog`) while keeping `load_more_focused` strictly mutually
/// exclusive with tile focus.
pub fn dispatch_catalog_action<K: Clone + Eq + Hash>(
    stream: &mut VirtualStream<K>,
    load_more_focused: &mut bool,
    listing_view_mode_override: &mut Option<ListingViewMode>,
    catalog_nav_mode_override: &mut Option<CatalogNavigationMode>,
    action: SharedStreamAction,
    ctx: CatalogNavContext<'_>,
) -> CatalogNavOutcome {
    let step = ctx.count.unwrap_or(1).max(1) as usize;
    let total = ctx.item_keys.len().saturating_add(usize::from(ctx.has_more));
    let effective_nav_mode = catalog_nav_mode_override.unwrap_or(ctx.default_nav_mode);
    let grid_nav_2d = effective_nav_mode.is_2d();
    let cols = compute_live_catalog_columns(
        stream.viewport_width,
        ctx.window_width,
        ctx.fallback_cols,
    );

    let step_grid = |dir: CatalogGridDir,
                     stream: &mut VirtualStream<K>,
                     load_more_focused: &mut bool|
     -> Option<ScrollIntent> {
        if total == 0 {
            return None;
        }
        let cur = if *load_more_focused && ctx.has_more {
            ctx.item_keys.len()
        } else {
            stream.focused_idx.min(ctx.item_keys.len().saturating_sub(1))
        };
        let next = step_catalog_grid(cur, total, cols, dir, grid_nav_2d, step);
        *load_more_focused = ctx.has_more && next == ctx.item_keys.len();
        if !*load_more_focused {
            stream.focused_idx = next;
        }
        if *load_more_focused {
            Some(ScrollIntent {
                tab_id: ctx.tab_id,
                scroller: StreamScrollerKind::Catalog,
                op: ScrollOp::SnapBottom,
            })
        } else {
            ctx.item_keys
                .get(stream.focused_idx)
                .map(|&item_key| ScrollIntent {
                    tab_id: ctx.tab_id,
                    scroller: StreamScrollerKind::Catalog,
                    op: ScrollOp::AlignItem {
                        item_key,
                        sub_path: None,
                        slot: ScrollSlot::Card,
                        mode: ScrollAlignMode::FocusStep {
                            is_down: matches!(dir, CatalogGridDir::Down | CatalogGridDir::Right),
                        },
                    },
                })
        }
    };

    match action {
        SharedStreamAction::Next => {
            CatalogNavOutcome::Handled(step_grid(CatalogGridDir::Down, stream, load_more_focused))
        }
        SharedStreamAction::Prev => {
            CatalogNavOutcome::Handled(step_grid(CatalogGridDir::Up, stream, load_more_focused))
        }
        SharedStreamAction::NestParent => {
            if grid_nav_2d {
                CatalogNavOutcome::Handled(step_grid(
                    CatalogGridDir::Left,
                    stream,
                    load_more_focused,
                ))
            } else {
                CatalogNavOutcome::Handled(None)
            }
        }
        SharedStreamAction::NestChild => {
            if grid_nav_2d {
                CatalogNavOutcome::Handled(step_grid(
                    CatalogGridDir::Right,
                    stream,
                    load_more_focused,
                ))
            } else {
                CatalogNavOutcome::Handled(None)
            }
        }
        SharedStreamAction::ToggleCatalogNavigationMode => {
            *catalog_nav_mode_override = Some(effective_nav_mode.toggle());
            CatalogNavOutcome::Handled(None)
        }
        SharedStreamAction::Top => {
            if total == 0 {
                return CatalogNavOutcome::Handled(None);
            }
            stream.focused_idx = 0;
            *load_more_focused = false;
            CatalogNavOutcome::Handled(Some(ScrollIntent {
                tab_id: ctx.tab_id,
                scroller: StreamScrollerKind::Catalog,
                op: ScrollOp::SnapTop,
            }))
        }
        SharedStreamAction::Bottom => {
            if total == 0 {
                return CatalogNavOutcome::Handled(None);
            }
            *load_more_focused = ctx.has_more;
            stream.focused_idx = ctx.item_keys.len().saturating_sub(1);
            CatalogNavOutcome::Handled(Some(ScrollIntent {
                tab_id: ctx.tab_id,
                scroller: StreamScrollerKind::Catalog,
                op: ScrollOp::SnapBottom,
            }))
        }
        SharedStreamAction::ScrollDown | SharedStreamAction::PageDown => {
            let vp_h = stream.viewport_height.max(240.0);
            let delta = if action == SharedStreamAction::PageDown {
                stream_page_scroll_delta(vp_h) * (step as f32)
            } else {
                120.0 * (step as f32)
            };
            CatalogNavOutcome::Handled(Some(ScrollIntent {
                tab_id: ctx.tab_id,
                scroller: StreamScrollerKind::Catalog,
                op: ScrollOp::ScrollBy(delta),
            }))
        }
        SharedStreamAction::ScrollUp | SharedStreamAction::PageUp => {
            let vp_h = stream.viewport_height.max(240.0);
            let delta = if action == SharedStreamAction::PageUp {
                stream_page_scroll_delta(vp_h) * (step as f32)
            } else {
                120.0 * (step as f32)
            };
            CatalogNavOutcome::Handled(Some(ScrollIntent {
                tab_id: ctx.tab_id,
                scroller: StreamScrollerKind::Catalog,
                op: ScrollOp::ScrollBy(-delta),
            }))
        }
        SharedStreamAction::ToggleCatalog => {
            *listing_view_mode_override = Some(ListingViewMode::Stream);
            *load_more_focused = false;
            CatalogNavOutcome::Handled(None)
        }
        _ => CatalogNavOutcome::Unhandled,
    }
}

/// Inputs required by [`dispatch_linear_stream_action`] for linear stream navigation, selection,
/// jump-list, and screenshot commands.
#[derive(Debug, Clone)]
pub struct LinearNavContext<'a> {
    pub tab_id: TabId,
    pub scroller: StreamScrollerKind,
    pub item_keys: &'a [u64],
    pub count: Option<u32>,
    pub line_scroll_px: f32,
    pub allow_selection: bool,
}

/// Outcome of [`dispatch_linear_stream_action`].
#[derive(Debug, Clone)]
pub enum StreamNavOutcome {
    /// Action was handled; emit the optional [`ScrollIntent`].
    Handled(Option<ScrollIntent>),
    /// Action requested a stream screenshot capture or save-as dialog.
    Screenshot(StreamScreenshotIntent),
    /// Action is plugin-specific (e.g., `Activate`, `Refresh`, nested comment commands, media).
    Unhandled,
}

/// Dispatches canonical linear stream navigation (`Next`, `Prev`, `Top`, `Bottom`, `AlignTop`,
/// `AlignBottom`, `ScrollDown`/`Up`, `PageDown`/`Up`), selection (`ToggleSelection`,
/// `ClearSelection`, `ToggleSelectedOnly`), jump-list (`JumpBack`, `JumpForward`), and screenshot
/// intents (`ScreenshotSelected`, `ScreenshotStream`, `ScreenshotSaveAs`).
pub fn dispatch_linear_stream_action<K: Clone + Eq + Hash>(
    stream: &mut VirtualStream<K>,
    jump_list: Option<&mut StreamJumpList>,
    load_more_focused: Option<&mut bool>,
    action: SharedStreamAction,
    ctx: LinearNavContext<'_>,
) -> StreamNavOutcome {
    match action {
        SharedStreamAction::ScreenshotSelected => {
            return StreamNavOutcome::Screenshot(StreamScreenshotIntent::Capture {
                tab_id: ctx.tab_id,
                scope: ScreenshotCaptureScope::SelectedOrFocused,
            });
        }
        SharedStreamAction::ScreenshotStream => {
            return StreamNavOutcome::Screenshot(StreamScreenshotIntent::Capture {
                tab_id: ctx.tab_id,
                scope: ScreenshotCaptureScope::FullStream,
            });
        }
        SharedStreamAction::ScreenshotSaveAs => {
            return StreamNavOutcome::Screenshot(StreamScreenshotIntent::SaveAs {
                tab_id: ctx.tab_id,
            });
        }
        SharedStreamAction::JumpBack | SharedStreamAction::JumpForward => {
            if let Some(jl) = jump_list {
                let steps = ctx.count.unwrap_or(1).max(1);
                let current_key = ctx
                    .item_keys
                    .get(stream.focused_idx)
                    .copied()
                    .unwrap_or(0);
                let current_entry = scry_core::StreamJumpEntry {
                    item_key: current_key,
                    sub_key: None,
                    scroll_y: stream.scroll_y,
                };
                let mut entry = None;
                for step in 0..steps {
                    let next = if action == SharedStreamAction::JumpBack {
                        if step == 0 {
                            jl.jump_backward(current_entry.clone())
                        } else {
                            let cur = entry.clone().unwrap_or_else(|| current_entry.clone());
                            jl.jump_backward(cur)
                        }
                    } else {
                        jl.jump_forward()
                    };
                    if let Some(e) = next {
                        entry = Some(e);
                    } else {
                        break;
                    }
                }
                if let Some(target) = entry {
                    if let Some(pos) = ctx.item_keys.iter().position(|&k| k == target.item_key) {
                        stream.focused_idx = pos;
                    }
                    if let Some(lm) = load_more_focused {
                        *lm = false;
                    }
                    return StreamNavOutcome::Handled(Some(ScrollIntent {
                        tab_id: ctx.tab_id,
                        scroller: ctx.scroller,
                        op: ScrollOp::ScrollToY(target.scroll_y),
                    }));
                }
                return StreamNavOutcome::Handled(None);
            }
            // When no external jump list is supplied, fall through to `stream.execute_command_with_count`
            // which handles counted `JumpBack`/`JumpForward` directly on `stream.jump_list`.
        }
        _ => {}
    }

    let Some(NestedStreamCommand::Stream(cmd)) = action.as_nested_stream_command() else {
        return StreamNavOutcome::Unhandled;
    };

    if matches!(
        cmd,
        StreamCommand::ToggleSelection
            | StreamCommand::ClearSelection
            | StreamCommand::ToggleSelectedOnly
    ) && !ctx.allow_selection
    {
        return StreamNavOutcome::Handled(None);
    }

    if let Some(lm) = load_more_focused {
        *lm = false;
    }
    let res: NestedStreamOutcome<K> = stream
        .execute_command_with_count(cmd, ctx.count, ctx.item_keys, ctx.line_scroll_px)
        .into();
    let intent = nested_stream_outcome_to_scroll_intent(
        ctx.tab_id,
        ctx.scroller,
        &res,
        |idx| ctx.item_keys.get(idx).copied(),
        |_| None,
    );
    StreamNavOutcome::Handled(intent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_nav_respects_linear_vs_vim_grid_and_load_more_exclusivity() {
        let mut stream: VirtualStream<u64> = VirtualStream::new();
        stream.viewport_width = 960.0; // > 1 column
        let mut load_more = false;
        let mut view_override = None;
        let mut nav_override = None;
        let keys = vec![10, 20, 30, 40, 50];
        let tab_id: TabId = 1;

        let ctx = |mode, count| CatalogNavContext {
            tab_id,
            item_keys: &keys,
            has_more: true,
            window_width: 960.0,
            default_nav_mode: mode,
            fallback_cols: 4,
            count,
        };

        // Linear mode: NestChild is a no-op, Next advances by 1.
        let _ = dispatch_catalog_action(
            &mut stream,
            &mut load_more,
            &mut view_override,
            &mut nav_override,
            SharedStreamAction::NestChild,
            ctx(CatalogNavigationMode::Linear, None),
        );
        assert_eq!(stream.focused_idx, 0);

        let _ = dispatch_catalog_action(
            &mut stream,
            &mut load_more,
            &mut view_override,
            &mut nav_override,
            SharedStreamAction::Next,
            ctx(CatalogNavigationMode::Linear, None),
        );
        assert_eq!(stream.focused_idx, 1);

        // ToggleCatalogNavigationMode switches to VimGrid!
        let _ = dispatch_catalog_action(
            &mut stream,
            &mut load_more,
            &mut view_override,
            &mut nav_override,
            SharedStreamAction::ToggleCatalogNavigationMode,
            ctx(CatalogNavigationMode::Linear, None),
        );
        assert_eq!(nav_override, Some(CatalogNavigationMode::VimGrid));

        // Now NestChild moves right (+1).
        let _ = dispatch_catalog_action(
            &mut stream,
            &mut load_more,
            &mut view_override,
            &mut nav_override,
            SharedStreamAction::NestChild,
            ctx(CatalogNavigationMode::Linear, None),
        );
        assert_eq!(stream.focused_idx, 2);

        // Bottom focuses Load More exclusively.
        let _ = dispatch_catalog_action(
            &mut stream,
            &mut load_more,
            &mut view_override,
            &mut nav_override,
            SharedStreamAction::Bottom,
            ctx(CatalogNavigationMode::Linear, None),
        );
        assert!(load_more);

        // Top clears Load More and focuses index 0.
        let _ = dispatch_catalog_action(
            &mut stream,
            &mut load_more,
            &mut view_override,
            &mut nav_override,
            SharedStreamAction::Top,
            ctx(CatalogNavigationMode::Linear, None),
        );
        assert!(!load_more);
        assert_eq!(stream.focused_idx, 0);
    }

    #[test]
    fn linear_stream_nav_handles_count_selection_and_screenshots() {
        let mut stream: VirtualStream<u64> = VirtualStream::new();
        let keys = vec![101, 102, 103, 104, 105];
        let tab_id: TabId = 2;
        let ctx = LinearNavContext {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            item_keys: &keys,
            count: Some(3),
            line_scroll_px: 80.0,
            allow_selection: true,
        };

        let res = dispatch_linear_stream_action(
            &mut stream,
            None,
            None,
            SharedStreamAction::Next,
            ctx.clone(),
        );
        assert!(matches!(res, StreamNavOutcome::Handled(Some(_))));
        assert_eq!(stream.focused_idx, 3);

        let shot = dispatch_linear_stream_action(
            &mut stream,
            None,
            None,
            SharedStreamAction::ScreenshotStream,
            ctx,
        );
        assert!(matches!(
            shot,
            StreamNavOutcome::Screenshot(StreamScreenshotIntent::Capture {
                scope: ScreenshotCaptureScope::FullStream,
                ..
            })
        ));
    }
}
