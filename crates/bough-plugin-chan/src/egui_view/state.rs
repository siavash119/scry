//! Per-tab transient `egui` state (`ChanEguiTabCache`): `EguiVirtualStreamState` instances,
//! cached `Galley` + span hit-test tables (`CachedRichComment`), cached height estimates, and
//! `ScrollIntent` / pull-based `SessionRevisions` reconciliation.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use bough_core::StreamPostLayoutCheck;
use bough_egui::{EguiVirtualStreamState, MiddleClickAutoScroll};
use bough_runtime::{ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamScrollerKind};

use crate::model::api::post::QuoteTarget;
use crate::model::session::{DirtyPosts, NestedReplyPath, SessionRevisions};

/// Cache key for a tokenized [`egui::text::LayoutJob`] + interactive span table of a post or
/// nested-reply comment (`Galley` shaping & atlas UV lifecycle are owned by `epaint::GalleyCache`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RichCommentCacheKey {
    pub path: Vec<u64>,
    pub wrap_width_px: u32,
    pub font_size_tenths: u32,
    pub palette_sig: u64,
    pub you_posts_sig: u64,
    pub clear_epoch: u64,
}

/// Pre-tokenized [`egui::text::LayoutJob`] paired with Unicode scalar (`CharIndex`) interactive
/// spans so HTML cleaning and quote/URL span parsing happen once while `ui.fonts_mut(|f| f.layout_job(...))`
/// keeps `Galley` atlas UVs synchronized with `epaint`'s `GlyphAtlas` across resets.
#[derive(Clone)]
pub struct CachedRichComment {
    pub job: Arc<egui::text::LayoutJob>,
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
    pub board_animating_until: f64,
    pub catalog_autoscroll: MiddleClickAutoScroll,
    pub pending_catalog_ops: Vec<ScrollOp>,
    pub catalog_scroll_y: f32,
    pub gallery_autoscroll: MiddleClickAutoScroll,
    pub pending_gallery_ops: Vec<ScrollOp>,
    pub gallery_scroll_y: f32,
    pub gallery_suppress_next_clamp: bool,
    pub est_heights: Vec<f32>,
    pub est_heights_key: u64,
    pub est_visible_post_nos: Vec<u64>,
    pub cached_est_heights: HashMap<u64, f32>,
    pub cached_est_width_key: u64,
    pub archive_est_heights: Vec<f32>,
    pub archive_est_heights_key: u64,
    pub rich_comments: RefCell<HashMap<RichCommentCacheKey, CachedRichComment>>,
    pub synced_revisions: SessionRevisions,
    pub last_seen_scroll_target_seq: u64,
    pub last_seen_layout_check_seq: u64,
    pub qr_last_bottom_height: f32,
    pub qr_last_bottom_sig: u64,
    pub qr_last_docked_pref_h: f32,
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
        self.cached_est_heights.clear();
        self.cached_est_width_key = 0;
        self.archive_est_heights_key = 0;
    }

    pub fn invalidate_post_layout(&mut self, post_no: u64) {
        self.invalidate_post_comments(post_no);
        self.post_stream.invalidate_measured_height(post_no);
        self.cached_est_heights.remove(&post_no);
        self.archive_stream.invalidate_measured_height(post_no);
    }

    pub fn cancel_all_autoscrolls(&mut self) {
        self.post_stream.autoscroll.cancel();
        self.archive_stream.autoscroll.cancel();
        self.board_autoscroll.cancel();
        self.catalog_autoscroll.cancel();
        self.gallery_autoscroll.cancel();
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

    /// Pull-based $O(1)$ reconciliation of `ChanEguiTabCache` from `session.revisions()` and
    /// `session.dirty_posts_since(...)`.
    pub fn reconcile(&mut self, session: &crate::core::TabSession) {
        let rev = session.revisions();
        if rev == self.synced_revisions {
            return;
        }
        let prev = self.synced_revisions;
        let dirty = session.dirty_posts_since(prev.layout_epoch);

        if rev.route_epoch != prev.route_epoch {
            self.clear_comments();
            self.reset_all_layouts();
        } else if prev.layout_epoch < session.dirty_all_epoch() {
            if rev.comments_epoch != prev.comments_epoch {
                self.clear_comments();
            }
            self.reset_all_layouts();
        } else {
            if matches!(dirty, DirtyPosts::All) {
                if rev.comments_epoch != prev.comments_epoch {
                    self.clear_comments();
                }
                self.post_stream.clear_measured_heights();
                self.cached_est_heights.clear();
                self.cached_est_width_key = 0;
                self.archive_stream.clear_measured_heights();
            } else if let DirtyPosts::Posts(post_nos) = dirty
                && !post_nos.is_empty()
            {
                for &no in post_nos {
                    self.invalidate_post_layout(no);
                }
            }
            if rev.comments_epoch != prev.comments_epoch {
                self.post_stream.virtual_list.reset();
                self.archive_stream.virtual_list.reset();
                self.est_heights_key = 0;
                self.archive_est_heights_key = 0;
            }
        }

        if rev.draft_epoch != prev.draft_epoch
            && session.draft().comment != self.qr_last_seen_comment
        {
            self.qr_sync_cursor_to_end = true;
        }

        self.synced_revisions = rev;
    }

    /// Synchronizes one-shot layout/scroll checks stored on `TabSession` (`pending_scroll_target`
    /// and `pending_post_layout_check`) into immediate-mode `ScrollOp`s without mutating `TabSession`.
    pub fn sync_session_frame_checks(
        &mut self,
        session: &crate::core::TabSession,
        tab_kind: &crate::model::tab::TabKind,
        compiled_filters: &[crate::model::filter::FilterRule],
    ) {
        self.reconcile(session);

        if session.pending_scroll_target_seq() != self.last_seen_scroll_target_seq {
            self.last_seen_scroll_target_seq = session.pending_scroll_target_seq();
            if let Some(post_no) = session.pending_scroll_target() {
                let sub_path = session
                    .focused_nested_path()
                    .filter(|p| p.len() > 1 && p.first() == Some(&post_no))
                    .map(<[u64]>::to_vec);
                let op = ScrollOp::AlignItem {
                    item_key: post_no,
                    sub_path,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                };
                match tab_kind {
                    crate::model::tab::TabKind::View(crate::model::tab::ChanRoute::Archive {
                        ..
                    }) => {
                        self.archive_stream.queue_scroll_op(op);
                    }
                    crate::model::tab::TabKind::View(crate::model::tab::ChanRoute::Board {
                        ..
                    }) => {
                        self.pending_board_ops.push(op);
                    }
                    _ => {
                        self.post_stream.queue_scroll_op(op.clone());
                        self.gallery_autoscroll.cancel();
                        self.gallery_suppress_next_clamp = true;
                        self.pending_gallery_ops.push(op);
                    }
                }
            }
        }

        if session.stream().pending_layout_check_seq != self.last_seen_layout_check_seq {
            self.last_seen_layout_check_seq = session.stream().pending_layout_check_seq;
            if let Some(ref check) = session.stream().pending_post_layout_check {
                let op = match check {
                    StreamPostLayoutCheck::ExpandedMedia {
                        item_key,
                        sub_key,
                        is_expanded,
                        ..
                    } => {
                        self.post_stream.invalidate_measured_height(*item_key);
                        self.archive_stream.invalidate_measured_height(*item_key);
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
                    } => {
                        self.post_stream.invalidate_measured_height(*item_key);
                        self.archive_stream.invalidate_measured_height(*item_key);
                        ScrollOp::AlignItem {
                            item_key: *item_key,
                            sub_path: sub_key.clone(),
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::ExpandedCard,
                        }
                    }
                    StreamPostLayoutCheck::CollapsedCard {
                        item_key, sub_key, ..
                    } => {
                        self.post_stream.invalidate_measured_height(*item_key);
                        self.archive_stream.invalidate_measured_height(*item_key);
                        ScrollOp::AlignItem {
                            item_key: *item_key,
                            sub_path: sub_key.clone(),
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::CollapsedCard,
                        }
                    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::api::Thread;
    use crate::model::api::post::Post;
    use crate::model::session::TabSession;

    #[test]
    fn test_chan_egui_tab_cache_reconcile_o1_dirty_post_eviction_and_ring_overflow() {
        let mut session = TabSession::with_thread(Thread::new(vec![
            Post {
                no: 100,
                com: Some("OP".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                com: Some("Reply".to_string()),
                ..Default::default()
            },
        ]));
        let mut cache = ChanEguiTabCache::new(false);
        cache.reconcile(&session);

        cache.post_stream.measured_heights.insert(100, 180.0);
        cache.post_stream.measured_heights.insert(101, 95.0);

        session.set_media_expanded_at_path(&[100], true);
        cache.reconcile(&session);
        assert!(!cache.post_stream.measured_heights.contains_key(&100));
        assert_eq!(cache.post_stream.measured_heights.get(&101), Some(&95.0));

        // External draft quote advances draft_epoch -> sets qr_sync_cursor_to_end
        session.update_draft(|d| d.comment = ">>100\n".to_string());
        cache.reconcile(&session);
        assert!(cache.qr_sync_cursor_to_end);

        // Ring overflow (>64 entries) resets all layouts
        for i in 0..70u64 {
            session.set_body_expanded(3000 + i, true);
        }
        cache.reconcile(&session);
        assert!(cache.post_stream.measured_heights.is_empty());
    }
}
