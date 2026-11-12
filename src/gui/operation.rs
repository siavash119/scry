use iced::advanced::widget::{operation, Id, Operation};
use iced::{Rectangle, Vector};

#[derive(Debug, Clone, Copy)]
pub struct WidgetPlacement {
    pub card_screen_bounds: Rectangle,
    pub viewport_screen_bounds: Rectangle,
}

/// Computes the vertical scroll adjustment needed to keep a collapsed post card or
/// parent nested reply card visible inside the scrollable viewport (with 12px vertical inset).
///
/// - If `card_top < win_top`, scrolls up (`card_top - win_top`) so the card's top edge aligns with `win_top`.
/// - If `card_bottom > win_bottom` and the card fits within the viewport (`card_height <= win_height`),
///   scrolls down (`card_bottom - win_bottom`) so the entire card is visible.
/// - If `card_bottom > win_bottom` on a card taller than the viewport whose top edge is in the lower half
///   or below the viewport, aligns `card_top` to `win_top`.
/// - Returns `None` when the card is already in view (`|delta| <= 1.0`).
pub fn compute_collapse_scroll_delta(placement: &WidgetPlacement) -> Option<f32> {
    let card_top = placement.card_screen_bounds.y;
    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
    let card_height = placement.card_screen_bounds.height;
    let win_top = placement.viewport_screen_bounds.y + 12.0;
    let win_bottom =
        placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 12.0;
    let win_height = (win_bottom - win_top).max(0.0);

    let delta = if card_top < win_top {
        card_top - win_top
    } else if card_bottom > win_bottom {
        if card_height <= win_height {
            card_bottom - win_bottom
        } else if card_top > win_bottom || card_top + (win_height * 0.5) > win_bottom {
            card_top - win_top
        } else {
            0.0
        }
    } else {
        0.0
    };

    if delta.abs() > 1.0 {
        Some(delta)
    } else {
        None
    }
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
