//! Per-tab transient `egui` state (`ChanEguiTabCache`): `EguiVirtualStreamState` instances,
//! cached `Galley` + span hit-test tables (`CachedRichComment`), cached height estimates, and
//! `ScrollIntent` / `ViewSyncHint` invalidation hooks.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use bough_core::StreamPostLayoutCheck;
use bough_egui::{EguiVirtualStreamState, MiddleClickAutoScroll};
use bough_runtime::{ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamScrollerKind};

use crate::model::api::post::QuoteTarget;
use crate::model::session::NestedReplyPath;

/// Cache key for a shaped `LayoutJob` (`Galley`) of a post or nested-reply comment.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RichCommentCacheKey {
    pub path: Vec<u64>,
    pub wrap_width_px: u32,
    pub font_size_tenths: u32,
    pub palette_sig: u64,
    pub you_posts_len: usize,
    pub clear_epoch: u64,
}

/// Pre-shaped `egui::Galley` paired with Unicode scalar (`CharIndex`) interactive spans for
/// zero-allocation per-frame rendering and $O(1)$ pointer hit-testing.
#[derive(Clone)]
pub struct CachedRichComment {
    pub galley: Arc<egui::Galley>,
    pub interactive_spans: Arc<Vec<(Range<usize>, QuoteTarget)>>,
}

/// Decoded RAM-only `egui::TextureHandle`s for a single step in a 2026 multi-task CAPTCHA.
#[derive(Clone)]
pub struct CachedEguiCaptchaTaskTextures {
    pub prompt_images: Vec<egui::TextureHandle>,
    pub title_image: Option<egui::TextureHandle>,
    pub item_images: Vec<egui::TextureHandle>,
}

/// Decoded RAM-only `egui::TextureHandle`s for an active `CaptchaChallenge` on a tab.
/// Dropping this struct frees all uploaded CAPTCHA textures from `egui`'s `TextureManager`.
#[derive(Clone)]
pub struct CachedEguiCaptchaTextures {
    pub challenge_id: String,
    pub tasks: Vec<CachedEguiCaptchaTaskTextures>,
    pub fg_image: Option<egui::TextureHandle>,
    pub bg_image: Option<egui::TextureHandle>,
}

/// Per-tab immediate-mode UI cache owned by [`super::ChanEguiView`].
#[derive(Default)]
pub struct ChanEguiTabCache {
    pub is_private: bool,
    pub post_stream: EguiVirtualStreamState<NestedReplyPath>,
    pub archive_stream: EguiVirtualStreamState<()>,
    pub board_autoscroll: MiddleClickAutoScroll,
    pub pending_board_ops: Vec<ScrollOp>,
    pub board_scroll_y: f32,
    pub catalog_autoscroll: MiddleClickAutoScroll,
    pub pending_catalog_ops: Vec<ScrollOp>,
    pub catalog_scroll_y: f32,
    pub gallery_autoscroll: MiddleClickAutoScroll,
    pub pending_gallery_ops: Vec<ScrollOp>,
    pub gallery_scroll_y: f32,
    pub est_heights: Vec<f32>,
    pub est_heights_key: u64,
    pub est_visible_post_nos: Vec<u64>,
    pub archive_est_heights: Vec<f32>,
    pub archive_est_heights_key: u64,
    pub rich_comments: RefCell<HashMap<RichCommentCacheKey, CachedRichComment>>,
    pub last_seen_clear_epoch: u64,
    pub last_seen_scroll_target: Option<u64>,
    pub last_seen_layout_check: Option<StreamPostLayoutCheck<NestedReplyPath>>,
    pub qr_last_bottom_height: f32,
    pub qr_last_min_height: f32,
    pub qr_last_seen_comment: String,
    pub qr_sync_cursor_to_end: bool,
    pub qr_clipboard_preview_tex: Option<(u64, egui::TextureHandle)>,
    pub qr_captcha_textures: Option<CachedEguiCaptchaTextures>,
}

impl ChanEguiTabCache {
    pub fn new(is_private: bool) -> Self {
        Self {
            is_private,
            ..Default::default()
        }
    }

    pub fn clear_comments(&mut self) {
        if let Ok(mut map) = self.rich_comments.try_borrow_mut() {
            map.clear();
        }
    }

    pub fn invalidate_post_comments(&mut self, post_no: u64) {
        if let Ok(mut map) = self.rich_comments.try_borrow_mut() {
            map.retain(|k, _| !k.path.contains(&post_no));
        }
    }

    pub fn reset_all_layouts(&mut self) {
        self.post_stream.reset_virtual_list();
        self.archive_stream.reset_virtual_list();
        self.est_heights_key = 0;
        self.archive_est_heights_key = 0;
    }

    pub fn invalidate_post_layout(&mut self, post_no: u64) {
        self.invalidate_post_comments(post_no);
        self.post_stream.measured_heights.remove(&post_no);
    }

    pub fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        match intent.scroller {
            StreamScrollerKind::Thread
            | StreamScrollerKind::Container
            | StreamScrollerKind::Primary => {
                self.post_stream.queue_scroll_intent(intent);
                self.gallery_autoscroll.cancel();
                self.pending_gallery_ops.push(intent.op.clone());
            }
            StreamScrollerKind::Archive => {
                self.archive_stream.queue_scroll_intent(intent);
            }
            StreamScrollerKind::Board => {
                self.board_autoscroll.cancel();
                self.pending_board_ops.push(intent.op.clone());
            }
            StreamScrollerKind::Catalog => {
                self.catalog_autoscroll.cancel();
                self.pending_catalog_ops.push(intent.op.clone());
            }
            StreamScrollerKind::Custom(_) => {
                self.post_stream.queue_scroll_intent(intent);
            }
        }
    }

    /// Synchronizes one-shot layout/scroll checks stored on `TabSession` (`pending_scroll_target`
    /// and `pending_post_layout_check`) into immediate-mode `ScrollOp`s without mutating `TabSession`.
    pub fn sync_session_frame_checks(
        &mut self,
        session: &crate::core::TabSession,
        tab_kind: &crate::model::tab::TabKind,
        compiled_filters: &[crate::model::filter::FilterRule],
    ) {
        if self.last_seen_clear_epoch != session.body_pool_clear_epoch {
            self.last_seen_clear_epoch = session.body_pool_clear_epoch;
            self.clear_comments();
            self.reset_all_layouts();
        }

        if session.pending_scroll_target != self.last_seen_scroll_target {
            self.last_seen_scroll_target = session.pending_scroll_target;
            if let Some(post_no) = session.pending_scroll_target {
                self.post_stream.queue_scroll_op(ScrollOp::AlignItem {
                    item_key: post_no,
                    sub_path: None,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                });
            }
        }

        if session.stream.pending_post_layout_check != self.last_seen_layout_check {
            self.last_seen_layout_check = session.stream.pending_post_layout_check.clone();
            if let Some(ref check) = session.stream.pending_post_layout_check {
                let op = match check {
                    StreamPostLayoutCheck::ExpandedMedia {
                        item_key,
                        sub_key,
                        is_expanded,
                        ..
                    } => {
                        let full_path = sub_key.clone().unwrap_or_else(|| vec![*item_key]);
                        let is_selected =
                            session.is_focused_media_path(tab_kind, &full_path, compiled_filters);
                        ScrollOp::AlignItem {
                            item_key: *item_key,
                            sub_path: sub_key.clone(),
                            slot: ScrollSlot::Media,
                            mode: ScrollAlignMode::ExpandedMedia {
                                is_expanded: *is_expanded,
                                is_selected,
                            },
                        }
                    }
                    StreamPostLayoutCheck::ExpandedCard {
                        item_key, sub_key, ..
                    } => ScrollOp::AlignItem {
                        item_key: *item_key,
                        sub_path: sub_key.clone(),
                        slot: ScrollSlot::Card,
                        mode: ScrollAlignMode::ExpandedCard,
                    },
                    StreamPostLayoutCheck::CollapsedCard {
                        item_key, sub_key, ..
                    } => ScrollOp::AlignItem {
                        item_key: *item_key,
                        sub_path: sub_key.clone(),
                        slot: ScrollSlot::Card,
                        mode: ScrollAlignMode::CollapsedCard,
                    },
                };
                match tab_kind {
                    crate::model::tab::TabKind::View(crate::model::tab::ChanRoute::Board {
                        ..
                    }) => {
                        self.pending_board_ops.push(op);
                    }
                    crate::model::tab::TabKind::View(crate::model::tab::ChanRoute::Archive {
                        ..
                    }) => {
                        self.archive_stream.queue_scroll_op(op);
                    }
                    _ => {
                        self.post_stream.queue_scroll_op(op);
                    }
                }
            }
        }
    }
}
