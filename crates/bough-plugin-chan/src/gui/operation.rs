use iced::advanced::widget::{operation, Id, Operation};
use iced::{Rectangle, Vector};

#[derive(Debug, Clone, Copy)]
pub struct WidgetPlacement {
    pub card_screen_bounds: Rectangle,
    pub viewport_screen_bounds: Rectangle,
}

/// Screen-space bounds of an inline media element and its enclosing post body inside a scrollable viewport.
#[derive(Debug, Clone, Copy)]
pub struct ExpandedMediaPlacement {
    pub media_screen_bounds: Rectangle,
    pub post_screen_bounds: Option<Rectangle>,
    pub viewport_screen_bounds: Rectangle,
    pub content_height: Option<f32>,
}

/// Alignment rule applied when resolving a widget's screen bounds against the active scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAlignmentMode {
    /// Step-wise focus navigation (`j` when `is_down == true`, `k` when `is_down == false`).
    FocusStep { is_down: bool },
    /// Explicit edge alignment (`t` when `align_top == true`, `b` when `align_top == false`).
    AlignEdge { align_top: bool },
    /// Post-expansion media visibility check (`o` / `e` / thumbnail click).
    ExpandedMedia,
    /// Post-expansion card visibility check (expanding OP comment overflow or inline nested replies).
    ExpandedCard,
    /// Post-collapse card visibility check (collapsing OP comment overflow or inline nested replies).
    CollapsedCard,
}

/// Computes the vertical scroll adjustment needed to satisfy `mode` inside the scrollable
/// viewport (with a unified `12.0`px vertical inset matching `PostStream` padding).
pub fn compute_placement_scroll_delta(
    placement: &WidgetPlacement,
    mode: ScrollAlignmentMode,
) -> Option<f32> {
    let card_top = placement.card_screen_bounds.y;
    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
    let card_height = placement.card_screen_bounds.height;
    let win_top = placement.viewport_screen_bounds.y + 12.0;
    let win_bottom =
        placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 12.0;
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

/// Computes the vertical scroll adjustment needed to keep a collapsed post card or
/// parent nested reply card visible inside the scrollable viewport (with 12px vertical inset).
pub fn compute_collapse_scroll_delta(placement: &WidgetPlacement) -> Option<f32> {
    compute_placement_scroll_delta(placement, ScrollAlignmentMode::CollapsedCard)
}

/// Computes the vertical scroll adjustment after inline media expansion or collapse:
/// - When `is_expanded` and `is_selected_post`, if expanding the image pushes the bottom edge of
///   the post below the viewport (`post_bottom > win_bottom`), aligns `post_bottom` to `win_bottom`
///   **only if** doing so still keeps the expanded image completely inside `[win_top, win_bottom]`.
/// - Otherwise preserves expanded-image visibility (`media_top` at `win_top` when taller than or
///   above the viewport, or `media_bottom` at `win_bottom` when the image itself extends below).
/// - When `!is_expanded` (collapsed), pulls the post/media top back to `win_top` if it was above
///   the viewport without scrolling downward.
pub fn compute_expanded_media_scroll_delta(
    placement: &ExpandedMediaPlacement,
    is_expanded: bool,
    is_selected_post: bool,
) -> Option<f32> {
    let media_top = placement.media_screen_bounds.y;
    let media_bottom = media_top + placement.media_screen_bounds.height;
    let media_height = placement.media_screen_bounds.height;
    let win_top = placement.viewport_screen_bounds.y + 12.0;
    let win_bottom =
        placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 12.0;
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

pub fn find_bounds(target: Id) -> impl Operation<Option<WidgetPlacement>> {
    struct FindBounds {
        target: Id,
        current_scrollable: Option<(Vector, Rectangle)>,
        placement: Option<WidgetPlacement>,
    }

    impl Operation<Option<WidgetPlacement>> for FindBounds {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<WidgetPlacement>>)) {
            if self.placement.is_none() {
                operate(self);
            }
        }

        fn scrollable(
            &mut self,
            _id: Option<&Id>,
            bounds: Rectangle,
            _content: iced::Size,
            translation: Vector,
            _state: &mut dyn operation::Scrollable,
        ) {
            self.current_scrollable = Some((translation, bounds));
        }

        fn container(&mut self, id: Option<&Id>, bounds: Rectangle, _viewport: &Rectangle) {
            if self.placement.is_some() {
                return;
            }

            if id == Some(&self.target)
                && let Some((translation, viewport_bounds)) = self.current_scrollable {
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
        target,
        current_scrollable: None,
        placement: None,
    }
}

/// Single-pass widget tree operation that resolves both `media_target` and its enclosing
/// `post_target` (if provided) inside the active scrollable viewport.
pub fn find_expanded_media_bounds(
    media_target: Id,
    post_target: Option<Id>,
) -> impl Operation<Option<ExpandedMediaPlacement>> {
    struct FindExpandedMediaBounds {
        media_target: Id,
        post_target: Option<Id>,
        current_scrollable: Option<(Vector, Rectangle, f32)>,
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
            if !self.is_complete() {
                operate(self);
            }
        }

        fn scrollable(
            &mut self,
            _id: Option<&Id>,
            bounds: Rectangle,
            content: iced::Size,
            translation: Vector,
            _state: &mut dyn operation::Scrollable,
        ) {
            self.current_scrollable = Some((translation, bounds, content.height));
        }

        fn container(&mut self, id: Option<&Id>, bounds: Rectangle, _viewport: &Rectangle) {
            if self.is_complete() {
                return;
            }
            let Some((translation, viewport_bounds, content_h)) = self.current_scrollable else {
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
        media_target,
        post_target,
        current_scrollable: None,
        media_screen_bounds: None,
        post_screen_bounds: None,
        resolved_viewport: None,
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
    fn test_compute_placement_scroll_delta_all_modes() {
        // Viewport [100..500] -> inset window is [112..488] (height 376)
        // 1. Card already inside [112..488] -> None for FocusStep, ExpandedMedia, CollapsedCard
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
        // AlignEdge aligns to top (150 - 112 = 38) or bottom (250 - 488 = -238)
        assert_eq!(
            compute_placement_scroll_delta(&inside, ScrollAlignmentMode::AlignEdge { align_top: true }),
            Some(38.0)
        );
        assert_eq!(
            compute_placement_scroll_delta(&inside, ScrollAlignmentMode::AlignEdge { align_top: false }),
            Some(-238.0)
        );

        // 2. Oversized card (height 500 > 376):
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

        // 3. Collapsed/expanded card above or below viewport:
        let collapsed_above = placement(20.0, 60.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta(&collapsed_above, ScrollAlignmentMode::CollapsedCard),
            Some(-92.0)
        );
        // ExpandedCard when card_top < win_top but card_bottom <= win_bottom must NOT scroll
        assert_eq!(
            compute_placement_scroll_delta(&collapsed_above, ScrollAlignmentMode::ExpandedCard),
            None
        );
        // Expanded card whose bottom is below win_bottom (488.0) and fits in window (height 250 <= 376) -> aligns bottom (550 - 488 = 62)
        let expanded_fits = placement(300.0, 250.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta(&expanded_fits, ScrollAlignmentMode::ExpandedCard),
            Some(62.0)
        );
        // Expanded card whose bottom is below win_bottom and exceeds window height (500 > 376) -> aligns top (200 - 112 = 88)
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
                height: 800.0, // win_top = 12.0, win_bottom = 788.0, win_height = 776.0
            },
            content_height: Some(2000.0),
        };

        // 1. Selected post: expanded image [350..650] is inside [12..788], comment below pushes
        // post_bottom = 300 + 560 = 860 > 788 (delta = 72).
        // After scrolling 72px: image is [278..578] inside [12..788] -> aligns post_bottom to win_bottom!
        let p_fits = mk(350.0, 300.0, 300.0, 560.0);
        assert_eq!(compute_expanded_media_scroll_delta(&p_fits, true, true), Some(72.0));
        // Unselected post with image already inside [12..788] does not scroll
        assert_eq!(compute_expanded_media_scroll_delta(&p_fits, true, false), None);

        // 2. Selected post where header slightly exits win_top after scroll, yet expanded image STILL
        // stays 100% inside [12..788]: post [100..908] (height 808 > 776), image [146..746], comment [752..908].
        // delta = 908 - 788 = 120 -> new_media_top = 146 - 120 = 26 >= 12! Must align post_bottom!
        let p_header_above_but_img_in = mk(146.0, 600.0, 100.0, 808.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_header_above_but_img_in, true, true),
            Some(120.0)
        );

        // 3. Selected post with a long comment below the expanded image:
        // Image [200..600] is already inside [12..788], long comment pushes post_bottom = 1150 > 788 (delta = 362).
        // Aligning post_bottom would move media_top to 200 - 362 = -162 < 12 (clipping the image!).
        // Must NOT scroll!
        let p_long_comment_img_visible = mk(200.0, 400.0, 154.0, 996.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_long_comment_img_visible, true, true),
            None
        );

        // 4. Selected post near bottom with a long comment AND image itself partially below win_bottom:
        // Image [550..950] (media_bottom 950 > 788), post_bottom = 1450 (delta 662 -> media_top -112 < 12).
        // Cannot align post_bottom without clipping image, so falls back to aligning media_bottom (950 - 788 = 162).
        let p_long_comment_img_overflow = mk(550.0, 400.0, 504.0, 946.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_long_comment_img_overflow, true, true),
            Some(162.0)
        );

        // 5. Collapsing media (`is_expanded = false`) when post_bottom > win_bottom must NOT scroll down,
        // and when post_top < win_top (-30 < 12) pulls post_top back to win_top (-42).
        assert_eq!(compute_expanded_media_scroll_delta(&p_fits, false, true), None);
        let p_collapsed_above = mk(16.0, 120.0, -30.0, 200.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_collapsed_above, false, true),
            Some(-42.0)
        );
    }
}
