use iced::advanced::widget::{operation, Id, Operation};
use iced::{Rectangle, Vector};

#[derive(Debug, Clone, Copy)]
pub struct WidgetPlacement {
    pub card_screen_bounds: Rectangle,
    pub viewport_screen_bounds: Rectangle,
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
}
