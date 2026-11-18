//! Height-capped `CollapsibleContainer` widget that clips overflowing card bodies (`with_layer` +
//! cursor hit-test masking) and renders a themed expand/collapse toggle button only when content
//! exceeds `max_height`, leaving zero clickable dead space.

use iced::Widget;
use iced::widget::{button, text};
use iced::{Element, Length, Rectangle, Size, Vector};

use crate::theme::AppPalette;

/// Default collapsed toggle label (`"▼ Show Full"`).
pub const DEFAULT_COLLAPSIBLE_EXPAND_LABEL: &str = "▼ Show Full";
/// Default expanded toggle label (`"▲ Collapse"`).
pub const DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL: &str = "▲ Collapse";

/// Computes `(overflows, visible_content_height, total_container_height)` for a [`CollapsibleContainer`].
pub fn compute_collapsible_metrics(
    full_content_height: f32,
    button_height: f32,
    max_height: f32,
    spacing: f32,
    is_expanded: bool,
) -> (bool, f32, f32) {
    let overflows =
        max_height.is_finite() && max_height > 0.0 && full_content_height > max_height + 0.5;
    if !overflows {
        (false, full_content_height, full_content_height)
    } else {
        let visible_h = if is_expanded {
            full_content_height
        } else {
            full_content_height.min(max_height)
        };
        let total_h = visible_h + spacing.max(0.0) + button_height;
        (true, visible_h, total_h)
    }
}

/// Builds a standard themed expand/collapse toggle button for [`CollapsibleContainer`].
pub fn collapsible_toggle_button<'a, Message: Clone + 'a>(
    is_expanded: bool,
    expand_label: impl Into<String>,
    collapse_label: impl Into<String>,
    on_toggle: Message,
    palette: &AppPalette,
    font_scale: f32,
) -> Element<'a, Message> {
    let p = *palette;
    let scale = font_scale.clamp(0.5, 3.0);
    let label = if is_expanded {
        collapse_label.into()
    } else {
        expand_label.into()
    };

    button(text(label).size((11.0 * scale).round()).color(p.accent))
        .padding([3, 8])
        .style(move |_theme, status| button::Style {
            background: Some(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    p.bg_card_hover.into()
                } else {
                    p.bg_input.into()
                },
            ),
            text_color: p.accent,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(on_toggle)
        .boxed()
}

/// Custom layout widget that measures its content child's unbounded height at layout time:
/// - When content height `<= max_height + 0.5` (or `!max_height.is_finite()` / `max_height <= 0.0`),
///   hides the toggle button with zero bounds.
/// - When content exceeds `max_height` and `is_expanded == false`, clips content to `max_height`
///   with `renderer.with_layer` and masks cursor events below `max_height` so hidden overflow is
///   never clickable, placing the toggle button directly beneath `max_height`.
/// - When `is_expanded == true`, renders the full content height with the collapse button beneath it.
pub struct CollapsibleContainer<'a, Message> {
    id: Option<iced::widget::Id>,
    children: [Element<'a, Message>; 2],
    max_height: f32,
    is_expanded: bool,
    spacing: f32,
}

impl<'a, Message> CollapsibleContainer<'a, Message> {
    pub fn new(
        content: Element<'a, Message>,
        toggle_button: Element<'a, Message>,
        max_height: f32,
        is_expanded: bool,
    ) -> Self {
        Self {
            id: None,
            children: [content, toggle_button],
            max_height,
            is_expanded,
            spacing: 6.0,
        }
    }

    /// Creates a [`CollapsibleContainer`] with a themed `"▼ Show Full"` / `"▲ Collapse"` toggle button.
    pub fn themed(
        content: Element<'a, Message>,
        max_height: f32,
        is_expanded: bool,
        on_toggle: Message,
        palette: &AppPalette,
        font_scale: f32,
    ) -> Self
    where
        Message: Clone + 'a,
    {
        let btn = collapsible_toggle_button(
            is_expanded,
            DEFAULT_COLLAPSIBLE_EXPAND_LABEL,
            DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL,
            on_toggle,
            palette,
            font_scale,
        );
        Self::new(content, btn, max_height, is_expanded)
    }

    pub fn id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn id_maybe(mut self, id: Option<iced::widget::Id>) -> Self {
        self.id = id;
        self
    }

    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing.max(0.0);
        self
    }

    pub fn into_element(self) -> Element<'a, Message>
    where
        Message: 'a,
    {
        self.boxed()
    }

    fn visible_content_bounds(
        &self,
        content_bounds: Rectangle,
        button_bounds: Rectangle,
    ) -> Rectangle {
        let overflows = button_bounds.height > 0.0;
        if overflows && !self.is_expanded && self.max_height.is_finite() && self.max_height > 0.0 {
            Rectangle {
                height: content_bounds.height.min(self.max_height),
                ..content_bounds
            }
        } else {
            content_bounds
        }
    }
}

pub(crate) struct CollapsibleContainerTag;

impl<Message> iced::advanced::widget::Meta for CollapsibleContainer<'_, Message> {}

impl<Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for CollapsibleContainer<'_, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<CollapsibleContainerTag>()
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(&mut self.children);
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        let max_w = limits.max.width;
        let fill_w = if limits.infinite.width { 0.0 } else { max_w };
        let unbounded_limits = iced::advanced::layout::Limits::with_flags(
            Size::ZERO,
            Size::new(max_w, f32::INFINITY),
            Size::new(limits.infinite.width, true),
            Size::new(limits.infinite.width, true),
        );

        self.children[0].layout(&mut tree.children[0], renderer, &unbounded_limits);
        let full_content_size = tree.children[0].size;
        let full_h = full_content_size.height;

        self.children[1].layout(&mut tree.children[1], renderer, &unbounded_limits);
        let btn_size = tree.children[1].size;

        let (overflows, visible_h, total_h) = compute_collapsible_metrics(
            full_h,
            btn_size.height,
            self.max_height,
            self.spacing,
            self.is_expanded,
        );

        tree.children[0].translation = Vector::ZERO;

        if !overflows {
            let zero_limits = iced::advanced::layout::Limits::new(Size::ZERO, Size::ZERO);
            self.children[1].layout(&mut tree.children[1], renderer, &zero_limits);
            tree.children[1].size = Size::ZERO;
            tree.children[1].translation = Vector::ZERO;
            tree.size = Size::new(full_content_size.width.max(fill_w), total_h);
        } else {
            tree.children[0].size.height = visible_h;
            tree.children[1].translation = Vector::new(0.0, visible_h + self.spacing);
            let total_w = full_content_size.width.max(btn_size.width).max(fill_w);
            tree.size = Size::new(total_w, total_h);
        }
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        operation.container(self.id.as_ref(), layout.bounds(), viewport);
        operation.traverse(&mut |operation| {
            let mut iter = layout.iter_mut(&mut tree.children);
            if let Some((content_layout, content_tree)) = iter.next() {
                self.children[0].operate(content_tree, content_layout, viewport, renderer, operation);
            }
            if let Some((button_layout, button_tree)) = iter.next()
                && button_layout.bounds().height > 0.0
            {
                self.children[1].operate(button_tree, button_layout, viewport, renderer, operation);
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let mut iter = layout.iter_mut(&mut tree.children);
        let Some((content_layout, content_tree)) = iter.next() else {
            return;
        };
        let Some((button_layout, button_tree)) = iter.next() else {
            return;
        };
        let button_bounds = button_layout.bounds();
        let overflows = button_bounds.height > 0.0;

        if overflows {
            self.children[1].update(
                button_tree,
                event,
                button_layout,
                cursor,
                renderer,
                shell,
                viewport,
            );
            if shell.is_event_captured() {
                return;
            }
        }

        let visible_bounds = self.visible_content_bounds(content_layout.bounds(), button_bounds);
        let content_cursor = if overflows && !self.is_expanded && !cursor.is_over(visible_bounds) {
            iced::advanced::mouse::Cursor::Unavailable
        } else {
            cursor
        };

        self.children[0].update(
            content_tree,
            event,
            content_layout,
            content_cursor,
            renderer,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        let mut iter = layout.iter(&tree.children);
        let Some((content_layout, content_tree)) = iter.next() else {
            return iced::advanced::mouse::Interaction::default();
        };
        let Some((button_layout, button_tree)) = iter.next() else {
            return iced::advanced::mouse::Interaction::default();
        };
        let button_bounds = button_layout.bounds();
        let overflows = button_bounds.height > 0.0;

        let button_interaction = if overflows {
            self.children[1].mouse_interaction(
                button_tree,
                button_layout,
                cursor,
                viewport,
                renderer,
            )
        } else {
            iced::advanced::mouse::Interaction::default()
        };

        let visible_bounds = self.visible_content_bounds(content_layout.bounds(), button_bounds);
        let content_cursor = if overflows && !self.is_expanded && !cursor.is_over(visible_bounds) {
            iced::advanced::mouse::Cursor::Unavailable
        } else {
            cursor
        };
        let content_interaction = self.children[0].mouse_interaction(
            content_tree,
            content_layout,
            content_cursor,
            viewport,
            renderer,
        );

        button_interaction.max(content_interaction)
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if !layout.bounds().intersects(viewport) {
            return;
        }
        let mut iter = layout.iter(&tree.children);
        let Some((content_layout, content_tree)) = iter.next() else {
            return;
        };
        let Some((button_layout, button_tree)) = iter.next() else {
            return;
        };
        let button_bounds = button_layout.bounds();
        let overflows = button_bounds.height > 0.0;
        let visible_bounds = self.visible_content_bounds(content_layout.bounds(), button_bounds);
        let content_cursor = if overflows && !self.is_expanded && !cursor.is_over(visible_bounds) {
            iced::advanced::mouse::Cursor::Unavailable
        } else {
            cursor
        };

        if let Some(clipped_viewport) = visible_bounds.intersection(viewport) {
            if overflows && !self.is_expanded {
                use iced::advanced::Renderer as _;
                renderer.with_layer(clipped_viewport, |renderer| {
                    self.children[0].draw(
                        content_tree,
                        renderer,
                        theme,
                        style,
                        content_layout,
                        content_cursor,
                        &clipped_viewport,
                    );
                });
            } else {
                self.children[0].draw(
                    content_tree,
                    renderer,
                    theme,
                    style,
                    content_layout,
                    content_cursor,
                    viewport,
                );
            }
        }

        if overflows && button_bounds.intersects(viewport) {
            self.children[1].draw(
                button_tree,
                renderer,
                theme,
                style,
                button_layout,
                cursor,
                viewport,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
        window: Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        iced::advanced::overlay::from_children(
            &mut self.children,
            tree,
            layout,
            renderer,
            viewport,
            translation,
            window,
        )
    }
}
