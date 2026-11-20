//! Domain-neutral viewport scroll-clamping geometry, widget bounds `Operation`s, and
//! high-level `scroll_into_view` tasks shared across browser plugins.

use iced::advanced::widget::{Id, Operation, operation};
use iced::widget::operation::scrollable::{AbsoluteOffset, scroll_by};
use iced::{Rectangle, Task, Vector};

/// Default vertical viewport padding inset (`12.0`px) used when clamping cards into view.
pub const DEFAULT_SCROLL_INSET: f32 = 12.0;

/// Marker trait mirroring `iced`'s desktop `Send` requirement for task output types.
pub trait MaybeSend: Send {}
impl<T: Send> MaybeSend for T {}

/// Resolved screen-space bounds of a target card and its enclosing scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetPlacement {
    pub card_screen_bounds: Rectangle,
    pub viewport_screen_bounds: Rectangle,
}

/// Screen-space bounds of an inline media element and its optional enclosing card inside a
/// scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExpandedMediaPlacement {
    pub media_screen_bounds: Rectangle,
    pub post_screen_bounds: Option<Rectangle>,
    pub viewport_screen_bounds: Rectangle,
    pub content_height: Option<f32>,
}

/// Alignment rule applied when resolving a widget's screen bounds against the active scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAlignmentMode {
    /// Step-wise focus navigation (`is_down == true` when moving forward, `false` when moving backward).
    FocusStep { is_down: bool },
    /// Explicit edge alignment (`align_top == true` aligns top edge, `false` aligns bottom edge).
    AlignEdge { align_top: bool },
    /// Inline media expansion visibility check.
    ExpandedMedia,
    /// Card expansion visibility check (expanding overflow text or nested child cards).
    ExpandedCard,
    /// Card collapse visibility check (collapsing overflow text or nested child cards).
    CollapsedCard,
}

/// Computes the vertical scroll adjustment needed to satisfy `mode` inside the scrollable
/// viewport using a caller-specified vertical `inset` (clamped to `>= 0.0`).
pub fn compute_placement_scroll_delta_with_inset(
    placement: &WidgetPlacement,
    mode: ScrollAlignmentMode,
    inset: f32,
) -> Option<f32> {
    let eff_inset = inset.max(0.0);
    let card_top = placement.card_screen_bounds.y;
    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
    let card_height = placement.card_screen_bounds.height;
    let win_top = placement.viewport_screen_bounds.y + eff_inset;
    let win_bottom =
        placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - eff_inset;
    let win_height = (win_bottom - win_top).max(0.0);

    match mode {
        ScrollAlignmentMode::FocusStep { is_down } => {
            if is_down {
                if card_height > win_height {
                    let d = card_top - win_top;
                    (d.abs() > 1.0).then_some(d)
                } else if card_bottom > win_bottom {
                    Some(card_bottom - win_bottom)
                } else if card_top < win_top {
                    Some(card_top - win_top)
                } else {
                    None
                }
            } else if card_height > win_height {
                let d = card_bottom - win_bottom;
                (d.abs() > 1.0).then_some(d)
            } else if card_top < win_top {
                Some(card_top - win_top)
            } else if card_bottom > win_bottom {
                Some(card_bottom - win_bottom)
            } else {
                None
            }
        }
        ScrollAlignmentMode::AlignEdge { align_top } => {
            let d = if align_top {
                card_top - win_top
            } else {
                card_bottom - win_bottom
            };
            (d.abs() > 0.5).then_some(d)
        }
        ScrollAlignmentMode::ExpandedMedia => {
            let d = if card_height >= win_height || card_top < win_top {
                card_top - win_top
            } else if card_bottom > win_bottom {
                card_bottom - win_bottom
            } else {
                0.0
            };
            (d.abs() > 1.0).then_some(d)
        }
        ScrollAlignmentMode::ExpandedCard => {
            let d = if card_bottom > win_bottom {
                if card_height <= win_height {
                    card_bottom - win_bottom
                } else {
                    card_top - win_top
                }
            } else {
                0.0
            };
            (d.abs() > 1.0).then_some(d)
        }
        ScrollAlignmentMode::CollapsedCard => {
            let d = if card_top < win_top {
                card_top - win_top
            } else if card_bottom > win_bottom {
                if card_height <= win_height {
                    card_bottom - win_bottom
                } else {
                    card_top - win_top
                }
            } else {
                0.0
            };
            (d.abs() > 1.0).then_some(d)
        }
    }
}

/// Computes the vertical scroll adjustment needed to satisfy `mode` inside the scrollable
/// viewport using [`DEFAULT_SCROLL_INSET`] (`12.0`px).
pub fn compute_placement_scroll_delta(
    placement: &WidgetPlacement,
    mode: ScrollAlignmentMode,
) -> Option<f32> {
    compute_placement_scroll_delta_with_inset(placement, mode, DEFAULT_SCROLL_INSET)
}

/// Computes the vertical scroll adjustment needed to keep a collapsed card visible inside the
/// scrollable viewport using [`DEFAULT_SCROLL_INSET`] (`12.0`px).
pub fn compute_collapse_scroll_delta(placement: &WidgetPlacement) -> Option<f32> {
    compute_placement_scroll_delta(placement, ScrollAlignmentMode::CollapsedCard)
}

/// Computes the vertical scroll adjustment after inline media expansion or collapse using a
/// caller-specified vertical `inset`.
pub fn compute_expanded_media_scroll_delta_with_inset(
    placement: &ExpandedMediaPlacement,
    is_expanded: bool,
    is_selected_post: bool,
    inset: f32,
) -> Option<f32> {
    let eff_inset = inset.max(0.0);
    let media_top = placement.media_screen_bounds.y;
    let media_bottom = media_top + placement.media_screen_bounds.height;
    let media_height = placement.media_screen_bounds.height;
    let win_top = placement.viewport_screen_bounds.y + eff_inset;
    let win_bottom =
        placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - eff_inset;
    let win_height = (win_bottom - win_top).max(0.0);

    if !is_expanded {
        let top = placement
            .post_screen_bounds
            .map_or(media_top, |post_bounds| post_bounds.y.min(media_top));
        let d = if top < win_top { top - win_top } else { 0.0 };
        return (d.abs() > 1.0).then_some(d);
    }

    let d = if media_height >= win_height || media_top < win_top {
        media_top - win_top
    } else if is_selected_post
        && let Some(post_bounds) = placement.post_screen_bounds
        && (post_bounds.y + post_bounds.height) > win_bottom
        && {
            let post_delta = (post_bounds.y + post_bounds.height) - win_bottom;
            (media_top - post_delta) >= win_top - 0.5
                && (media_bottom - post_delta) <= win_bottom + 0.5
        }
    {
        (post_bounds.y + post_bounds.height) - win_bottom
    } else if media_bottom > win_bottom {
        media_bottom - win_bottom
    } else {
        0.0
    };
    (d.abs() > 1.0).then_some(d)
}

/// Computes the vertical scroll adjustment after inline media expansion or collapse using
/// [`DEFAULT_SCROLL_INSET`] (`12.0`px).
pub fn compute_expanded_media_scroll_delta(
    placement: &ExpandedMediaPlacement,
    is_expanded: bool,
    is_selected_post: bool,
) -> Option<f32> {
    compute_expanded_media_scroll_delta_with_inset(
        placement,
        is_expanded,
        is_selected_post,
        DEFAULT_SCROLL_INSET,
    )
}

/// Single-pass widget tree [`Operation`] resolving `target`'s screen-space bounds inside its
/// enclosing scrollable viewport.
pub fn find_bounds(target: impl Into<Id>) -> impl Operation<Option<WidgetPlacement>> {
    struct FindBounds {
        target: Id,
        active_scrollable: Option<(Vector, Rectangle)>,
        pending_scrollable: Option<(Vector, Rectangle)>,
        placement: Option<WidgetPlacement>,
    }

    impl Operation<Option<WidgetPlacement>> for FindBounds {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn Operation<Option<WidgetPlacement>>),
        ) {
            let pushed = self.pending_scrollable.take();
            let prev = self.active_scrollable;
            if let Some((child_translation, child_bounds)) = pushed {
                self.active_scrollable = Some(match prev {
                    Some((parent_translation, parent_viewport)) => {
                        (parent_translation + child_translation, parent_viewport)
                    }
                    None => (child_translation, child_bounds),
                });
            }
            if self.placement.is_none() {
                operate(self);
            }
            self.active_scrollable = prev;
            self.pending_scrollable = None;
        }

        fn scrollable(
            &mut self,
            _id: Option<&Id>,
            bounds: Rectangle,
            _content: iced::Size,
            translation: Vector,
            _state: &mut dyn operation::Scrollable,
        ) {
            self.pending_scrollable = Some((translation, bounds));
        }

        fn container(&mut self, id: Option<&Id>, bounds: Rectangle, _viewport: &Rectangle) {
            if self.placement.is_some() {
                return;
            }

            if id == Some(&self.target)
                && let Some((translation, viewport_bounds)) = self.active_scrollable
            {
                let card_screen_bounds = bounds - translation;
                self.placement = Some(WidgetPlacement {
                    card_screen_bounds,
                    viewport_screen_bounds: viewport_bounds,
                });
            }
        }

        fn finish(&self) -> operation::Outcome<Option<WidgetPlacement>> {
            operation::Outcome::Some(self.placement)
        }
    }

    FindBounds {
        target: target.into(),
        active_scrollable: None,
        pending_scrollable: None,
        placement: None,
    }
}

/// Single-pass widget tree [`Operation`] resolving both `media_target` and its enclosing
/// `post_target` (if provided) inside the active scrollable viewport.
pub fn find_expanded_media_bounds(
    media_target: impl Into<Id>,
    post_target: Option<Id>,
) -> impl Operation<Option<ExpandedMediaPlacement>> {
    struct FindExpandedMediaBounds {
        media_target: Id,
        post_target: Option<Id>,
        active_scrollable: Option<(Vector, Rectangle, f32)>,
        pending_scrollable: Option<(Vector, Rectangle, f32)>,
        media_screen_bounds: Option<Rectangle>,
        post_screen_bounds: Option<Rectangle>,
        resolved_viewport: Option<(Rectangle, f32)>,
    }

    impl FindExpandedMediaBounds {
        fn is_complete(&self) -> bool {
            self.media_screen_bounds.is_some()
                && (self.post_target.is_none() || self.post_screen_bounds.is_some())
        }
    }

    impl Operation<Option<ExpandedMediaPlacement>> for FindExpandedMediaBounds {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn Operation<Option<ExpandedMediaPlacement>>),
        ) {
            let pushed = self.pending_scrollable.take();
            let prev = self.active_scrollable;
            if let Some((child_translation, child_bounds, child_content_h)) = pushed {
                self.active_scrollable = Some(match prev {
                    Some((parent_translation, parent_viewport, parent_content_h)) => (
                        parent_translation + child_translation,
                        parent_viewport,
                        parent_content_h,
                    ),
                    None => (child_translation, child_bounds, child_content_h),
                });
            }
            if !self.is_complete() {
                operate(self);
            }
            self.active_scrollable = prev;
            self.pending_scrollable = None;
        }

        fn scrollable(
            &mut self,
            _id: Option<&Id>,
            bounds: Rectangle,
            content: iced::Size,
            translation: Vector,
            _state: &mut dyn operation::Scrollable,
        ) {
            self.pending_scrollable = Some((translation, bounds, content.height));
        }

        fn container(&mut self, id: Option<&Id>, bounds: Rectangle, _viewport: &Rectangle) {
            if self.is_complete() {
                return;
            }
            let Some((translation, viewport_bounds, content_h)) = self.active_scrollable else {
                return;
            };
            if self.post_screen_bounds.is_none()
                && let Some(ref p_target) = self.post_target
                && id == Some(p_target)
            {
                self.post_screen_bounds = Some(bounds - translation);
                self.resolved_viewport = Some((viewport_bounds, content_h));
            }
            if self.media_screen_bounds.is_none() && id == Some(&self.media_target) {
                self.media_screen_bounds = Some(bounds - translation);
                self.resolved_viewport = Some((viewport_bounds, content_h));
            }
        }

        fn finish(&self) -> operation::Outcome<Option<ExpandedMediaPlacement>> {
            operation::Outcome::Some(self.media_screen_bounds.zip(self.resolved_viewport).map(
                |(media_screen_bounds, (viewport_screen_bounds, content_h))| {
                    ExpandedMediaPlacement {
                        media_screen_bounds,
                        post_screen_bounds: self.post_screen_bounds,
                        viewport_screen_bounds,
                        content_height: Some(content_h),
                    }
                },
            ))
        }
    }

    FindExpandedMediaBounds {
        media_target: media_target.into(),
        post_target,
        active_scrollable: None,
        pending_scrollable: None,
        media_screen_bounds: None,
        post_screen_bounds: None,
        resolved_viewport: None,
    }
}

/// Maps a boolean smooth-scrolling preference onto [`iced::widget::operation::Animation`].
#[inline]
pub fn scroll_animation(smooth: bool) -> iced::widget::operation::Animation {
    if smooth {
        iced::widget::operation::Animation::Smooth
    } else {
        iced::widget::operation::Animation::Instant
    }
}

/// Locates `target_id` inside `scrollable_id` and scrolls by the minimal delta required to
/// satisfy `mode` using a caller-specified vertical `inset` and `smooth` animation preference.
pub fn scroll_into_view_with_inset_animated<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    target_id: impl Into<Id>,
    mode: ScrollAlignmentMode,
    inset: f32,
    smooth: bool,
) -> Task<M> {
    let scroller = scrollable_id.into();
    let target = target_id.into();
    let anim = scroll_animation(smooth);
    iced::advanced::widget::operate(find_bounds(target)).then(move |placement| {
        if let Some(ref p) = placement
            && let Some(delta) = compute_placement_scroll_delta_with_inset(p, mode, inset)
        {
            scroll_by(scroller.clone(), AbsoluteOffset { x: 0.0, y: delta }, anim)
        } else {
            Task::none()
        }
    })
}

/// Locates `target_id` inside `scrollable_id` and scrolls by the minimal delta required to
/// satisfy `mode` using a caller-specified vertical `inset`.
pub fn scroll_into_view_with_inset<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    target_id: impl Into<Id>,
    mode: ScrollAlignmentMode,
    inset: f32,
) -> Task<M> {
    scroll_into_view_with_inset_animated(scrollable_id, target_id, mode, inset, false)
}

/// Locates `target_id` inside `scrollable_id` and scrolls by the minimal delta required to
/// satisfy `mode` using [`DEFAULT_SCROLL_INSET`] (`12.0`px) and `smooth` animation preference.
pub fn scroll_into_view_animated<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    target_id: impl Into<Id>,
    mode: ScrollAlignmentMode,
    smooth: bool,
) -> Task<M> {
    scroll_into_view_with_inset_animated(scrollable_id, target_id, mode, DEFAULT_SCROLL_INSET, smooth)
}

/// Locates `target_id` inside `scrollable_id` and scrolls by the minimal delta required to
/// satisfy `mode` using [`DEFAULT_SCROLL_INSET`] (`12.0`px).
pub fn scroll_into_view<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    target_id: impl Into<Id>,
    mode: ScrollAlignmentMode,
) -> Task<M> {
    scroll_into_view_with_inset(scrollable_id, target_id, mode, DEFAULT_SCROLL_INSET)
}

/// Locates `media_target` (and optional `post_target`) inside `scrollable_id` and scrolls to
/// keep expanded or collapsed inline media properly aligned in view using `smooth` animation.
pub fn scroll_expanded_media_into_view_animated<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    media_target: impl Into<Id>,
    post_target: Option<Id>,
    is_expanded: bool,
    is_selected_post: bool,
    smooth: bool,
) -> Task<M> {
    let scroller = scrollable_id.into();
    let media = media_target.into();
    let anim = scroll_animation(smooth);
    iced::advanced::widget::operate(find_expanded_media_bounds(media, post_target)).then(
        move |placement| {
            if let Some(ref p) = placement
                && let Some(delta) =
                    compute_expanded_media_scroll_delta(p, is_expanded, is_selected_post)
            {
                scroll_by(scroller.clone(), AbsoluteOffset { x: 0.0, y: delta }, anim)
            } else {
                Task::none()
            }
        },
    )
}

/// Locates `media_target` (and optional `post_target`) inside `scrollable_id` and scrolls to
/// keep expanded or collapsed inline media properly aligned in view.
pub fn scroll_expanded_media_into_view<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    media_target: impl Into<Id>,
    post_target: Option<Id>,
    is_expanded: bool,
    is_selected_post: bool,
) -> Task<M> {
    scroll_expanded_media_into_view_animated(
        scrollable_id,
        media_target,
        post_target,
        is_expanded,
        is_selected_post,
        false,
    )
}

/// Translates toolkit-free [`bough_runtime::ScrollIntent`]s into Iced scrollable [`Task`]s using
/// caller-supplied `scroller_id` and `slot_id` widget ID resolvers and `smooth` animation preference.
pub fn execute_scroll_intents_with_animation<M: MaybeSend + 'static>(
    intents: &[bough_runtime::ScrollIntent],
    smooth: bool,
    scroller_id: impl Fn(bough_core::TabId, &bough_runtime::StreamScrollerKind) -> Id,
    slot_id: impl Fn(
        bough_core::TabId,
        u64,
        Option<&[u64]>,
        bough_runtime::ScrollSlot,
    ) -> Id,
) -> Task<M> {
    use bough_runtime::{ScrollAlignMode, ScrollOp, ScrollSlot};
    use iced::widget::operation::scrollable::{RelativeOffset, scroll_to, snap_to};

    let anim = scroll_animation(smooth);
    let mut tasks = Vec::with_capacity(intents.len());
    for intent in intents {
        let scroller = scroller_id(intent.tab_id, &intent.scroller);
        let t = match &intent.op {
            ScrollOp::SnapTop => snap_to(scroller, RelativeOffset::START, anim),
            ScrollOp::SnapBottom => snap_to(scroller, RelativeOffset::END, anim),
            ScrollOp::ScrollBy(delta) => {
                scroll_by(scroller, AbsoluteOffset { x: 0.0, y: *delta }, anim)
            }
            ScrollOp::ScrollToY(y) => scroll_to(
                scroller,
                AbsoluteOffset {
                    x: None,
                    y: Some(*y),
                },
                anim,
            ),
            ScrollOp::AlignItem {
                item_key,
                sub_path,
                slot,
                mode,
            } => {
                let target = slot_id(intent.tab_id, *item_key, sub_path.as_deref(), *slot);
                match mode {
                    ScrollAlignMode::ExpandedMedia {
                        is_expanded,
                        is_selected,
                    } => {
                        let card = (*slot == ScrollSlot::Media).then(|| {
                            slot_id(
                                intent.tab_id,
                                *item_key,
                                sub_path.as_deref(),
                                ScrollSlot::Card,
                            )
                        });
                        scroll_expanded_media_into_view_animated(
                            scroller,
                            target,
                            card,
                            *is_expanded,
                            *is_selected,
                            smooth,
                        )
                    }
                    ScrollAlignMode::FocusStep { is_down } => scroll_into_view_animated(
                        scroller,
                        target,
                        ScrollAlignmentMode::FocusStep { is_down: *is_down },
                        smooth,
                    ),
                    ScrollAlignMode::AlignEdge { align_top } => scroll_into_view_animated(
                        scroller,
                        target,
                        ScrollAlignmentMode::AlignEdge {
                            align_top: *align_top,
                        },
                        smooth,
                    ),
                    ScrollAlignMode::ExpandedCard => scroll_into_view_animated(
                        scroller,
                        target,
                        ScrollAlignmentMode::ExpandedCard,
                        smooth,
                    ),
                    ScrollAlignMode::CollapsedCard => scroll_into_view_animated(
                        scroller,
                        target,
                        ScrollAlignmentMode::CollapsedCard,
                        smooth,
                    ),
                }
            }
        };
        tasks.push(t);
    }
    Task::batch(tasks)
}

/// Translates toolkit-free [`bough_runtime::ScrollIntent`]s into Iced scrollable [`Task`]s using
/// caller-supplied `scroller_id` and `slot_id` widget ID resolvers.
pub fn execute_scroll_intents<M: MaybeSend + 'static>(
    intents: &[bough_runtime::ScrollIntent],
    scroller_id: impl Fn(bough_core::TabId, &bough_runtime::StreamScrollerKind) -> Id,
    slot_id: impl Fn(
        bough_core::TabId,
        u64,
        Option<&[u64]>,
        bough_runtime::ScrollSlot,
    ) -> Id,
) -> Task<M> {
    execute_scroll_intents_with_animation(intents, false, scroller_id, slot_id)
}

/// Widget tree [`Operation`] scrolling `target` by `offset` (`Animation::Instant`), useful for
/// headless integration tests and custom scroll coordinators.
pub fn scroll_by_offset_op(target: impl Into<Id>, offset: AbsoluteOffset) -> impl Operation<()> {
    struct ScrollByOffset {
        target: Id,
        offset: AbsoluteOffset,
    }

    impl Operation<()> for ScrollByOffset {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            content: iced::Size,
            _translation: Vector,
            state: &mut dyn operation::Scrollable,
        ) {
            if id == Some(&self.target) {
                state.scroll_by(
                    self.offset,
                    iced::widget::operation::Animation::Instant,
                    bounds,
                    content,
                );
            }
        }
    }

    ScrollByOffset {
        target: target.into(),
        offset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(card_y: f32, card_h: f32, vp_y: f32, vp_h: f32) -> WidgetPlacement {
        WidgetPlacement {
            card_screen_bounds: Rectangle {
                x: 0.0,
                y: card_y,
                width: 600.0,
                height: card_h,
            },
            viewport_screen_bounds: Rectangle {
                x: 0.0,
                y: vp_y,
                width: 800.0,
                height: vp_h,
            },
        }
    }

    #[test]
    fn test_compute_placement_scroll_delta_all_modes_and_custom_inset() {
        // Viewport [100..500] -> default 12px inset window is [112..488] (height 376)
        let inside = placement(150.0, 100.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta(&inside, ScrollAlignmentMode::FocusStep { is_down: true }),
            None
        );
        assert_eq!(
            compute_placement_scroll_delta(&inside, ScrollAlignmentMode::ExpandedMedia),
            None
        );
        assert_eq!(
            compute_placement_scroll_delta(&inside, ScrollAlignmentMode::CollapsedCard),
            None
        );
        assert_eq!(
            compute_placement_scroll_delta(&inside, ScrollAlignmentMode::AlignEdge { align_top: true }),
            Some(38.0)
        );
        assert_eq!(
            compute_placement_scroll_delta(&inside, ScrollAlignmentMode::AlignEdge { align_top: false }),
            Some(-238.0)
        );

        // Custom 24px inset window is [124..476]: card at [115..215] is above 124 -> delta = -9.0
        let custom_inset_card = placement(115.0, 100.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta(
                &custom_inset_card,
                ScrollAlignmentMode::FocusStep { is_down: false },
            ),
            None
        );
        assert_eq!(
            compute_placement_scroll_delta_with_inset(
                &custom_inset_card,
                ScrollAlignmentMode::FocusStep { is_down: false },
                24.0,
            ),
            Some(-9.0)
        );

        // Oversized card (height 500 > 376):
        // FocusStep down aligns top (80 - 112 = -32), FocusStep up aligns bottom (580 - 488 = 92)
        let tall = placement(80.0, 500.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta(&tall, ScrollAlignmentMode::FocusStep { is_down: true }),
            Some(-32.0)
        );
        assert_eq!(
            compute_placement_scroll_delta(&tall, ScrollAlignmentMode::FocusStep { is_down: false }),
            Some(92.0)
        );
        assert_eq!(
            compute_placement_scroll_delta(&tall, ScrollAlignmentMode::ExpandedMedia),
            Some(-32.0)
        );

        // Collapsed/expanded card above or below viewport:
        let collapsed_above = placement(20.0, 60.0, 100.0, 400.0);
        assert_eq!(compute_collapse_scroll_delta(&collapsed_above), Some(-92.0));
        assert_eq!(
            compute_placement_scroll_delta(&collapsed_above, ScrollAlignmentMode::ExpandedCard),
            None
        );

        let expanded_fits = placement(300.0, 250.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta(&expanded_fits, ScrollAlignmentMode::ExpandedCard),
            Some(62.0)
        );

        let expanded_tall = placement(200.0, 500.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta(&expanded_tall, ScrollAlignmentMode::ExpandedCard),
            Some(88.0)
        );
    }

    #[test]
    fn test_compute_expanded_media_scroll_delta_post_bottom_alignment_and_image_guard() {
        let mk = |media_y: f32, media_h: f32, post_y: f32, post_h: f32| ExpandedMediaPlacement {
            media_screen_bounds: Rectangle {
                x: 0.0,
                y: media_y,
                width: 600.0,
                height: media_h,
            },
            post_screen_bounds: Some(Rectangle {
                x: 0.0,
                y: post_y,
                width: 600.0,
                height: post_h,
            }),
            viewport_screen_bounds: Rectangle {
                x: 0.0,
                y: 0.0,
                width: 1000.0,
                height: 800.0,
            },
            content_height: Some(2000.0),
        };

        let p_fits = mk(350.0, 300.0, 300.0, 560.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_fits, true, true),
            Some(72.0)
        );
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_fits, true, false),
            None
        );

        let p_header_above_but_img_in = mk(146.0, 600.0, 100.0, 808.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_header_above_but_img_in, true, true),
            Some(120.0)
        );

        let p_long_comment_img_visible = mk(200.0, 400.0, 154.0, 996.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_long_comment_img_visible, true, true),
            None
        );

        let p_long_comment_img_overflow = mk(550.0, 400.0, 504.0, 946.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_long_comment_img_overflow, true, true),
            Some(162.0)
        );

        assert_eq!(
            compute_expanded_media_scroll_delta(&p_fits, false, true),
            None
        );
        let p_collapsed_above = mk(16.0, 120.0, -30.0, 200.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_collapsed_above, false, true),
            Some(-42.0)
        );
    }
}
