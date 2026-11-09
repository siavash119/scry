use iced::advanced::widget::{operation, Id, Operation};
use iced::{Rectangle, Vector};

#[derive(Debug, Clone, Copy)]
pub struct WidgetPlacement {
    pub card_screen_bounds: Rectangle,
    pub viewport_screen_bounds: Rectangle,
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
