use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::tree::Tree;
use iced::advanced::{mouse, overlay, Shell, Widget as AdvancedWidget};
use iced::widget::text::Wrapping;
use iced::widget::{button, container, text, text_input};
use iced::{Element, Event, Length, Padding, Rectangle, Size, Vector, Widget};
use crate::gui::theme::AppPalette;

/// Standard pill badge used in toolbars (e.g. "Page 1", "50 posts", "12 images").
pub fn toolbar_pill<'a, Message: 'a>(label: impl Into<String>, palette: &AppPalette) -> Element<'a, Message> {
    let p = *palette;
    container(
        text(label.into())
            .size(12)
            .wrapping(Wrapping::None)
            .color(p.text_secondary),
    )
    .padding([4, 8])
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_input.into()),
        border: iced::Border {
            color: p.border_color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

pub const FILTER_POSTS_INPUT_ID: &str = "filter_posts_input";

/// Standard toolbar search text input.
pub fn toolbar_search_input<'a, Message: 'a + Clone>(
    placeholder: &'a str,
    value: &'a str,
    palette: &AppPalette,
    on_change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let p = *palette;
    text_input(placeholder, value)
        .id(iced::widget::Id::new(FILTER_POSTS_INPUT_ID))
        .on_input(on_change)
        .padding(6)
        .width(Length::Fixed(180.0))
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status))
        .boxed()
}

/// Standard toolbar button style for normal/clickable buttons with hover support.
pub fn toolbar_button_style(palette: &AppPalette, status: iced::widget::button::Status) -> iced::widget::button::Style {
    let p = *palette;
    let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
    iced::widget::button::Style {
        background: if is_hovered {
            Some(p.bg_card_hover.into())
        } else {
            Some(p.bg_card.into())
        },
        text_color: p.text_primary,
        border: iced::Border {
            color: if is_hovered { p.accent } else { p.border_color },
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

/// Standard toolbar button style for toggleable/active state buttons with hover support.
pub fn toolbar_toggle_button_style(
    palette: &AppPalette,
    is_active: bool,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let p = *palette;
    let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
    if is_active {
        iced::widget::button::Style {
            background: if is_hovered {
                Some(p.accent_hover.into())
            } else {
                Some(p.accent.into())
            },
            text_color: p.text_primary,
            border: iced::Border {
                color: if is_hovered { p.accent_hover } else { p.accent },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    } else {
        iced::widget::button::Style {
            background: if is_hovered {
                Some(p.bg_card_hover.into())
            } else {
                Some(p.bg_card.into())
            },
            text_color: if is_hovered { p.text_primary } else { p.text_secondary },
            border: iced::Border {
                color: if is_hovered { p.accent } else { p.border_color },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Standard toolbar button style for disabled/non-clickable buttons.
pub fn toolbar_disabled_button_style(palette: &AppPalette) -> iced::widget::button::Style {
    let p = *palette;
    iced::widget::button::Style {
        background: Some(p.bg_input.into()),
        text_color: p.text_muted,
        border: iced::Border {
            color: p.border_subtle,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

/// Standard toolbar button with consistent padding, font size, and hover style.
pub fn toolbar_button<'a, Message: 'a + Clone>(
    label: impl Into<String>,
    palette: &AppPalette,
    on_press: Message,
) -> Element<'a, Message> {
    let p = *palette;
    button(text(label.into()).size(12).wrapping(Wrapping::None))
        .padding([4, 8])
        .style(move |_theme, status| toolbar_button_style(&p, status))
        .on_press(on_press)
        .boxed()
}

/// Standard toolbar toggle button with consistent padding, font size, active highlight, and hover style.
pub fn toolbar_toggle_button<'a, Message: 'a + Clone>(
    label: impl Into<String>,
    is_active: bool,
    palette: &AppPalette,
    on_press: Message,
) -> Element<'a, Message> {
    let p = *palette;
    button(text(label.into()).size(12).wrapping(Wrapping::None))
        .padding([4, 8])
        .style(move |_theme, status| toolbar_toggle_button_style(&p, is_active, status))
        .on_press(on_press)
        .boxed()
}

/// Standard toolbar refresh button.
pub fn toolbar_refresh_button<'a, Message: 'a + Clone>(
    is_refreshing: bool,
    palette: &AppPalette,
    on_press: Message,
) -> Element<'a, Message> {
    let p = *palette;
    let label = if is_refreshing {
        "🔄 Refreshing..."
    } else {
        "🔄 Refresh"
    };
    button(text(label).size(12).wrapping(Wrapping::None))
        .padding([4, 8])
        .style(move |_theme, status| {
            if is_refreshing {
                toolbar_toggle_button_style(&p, true, status)
            } else {
                toolbar_button_style(&p, status)
            }
        })
        .on_press(on_press)
        .boxed()
}

/// Standard full-width toolbar container wrapping the toolbar row.
pub fn toolbar_container<'a, Message: 'a>(content: Element<'a, Message>, palette: &AppPalette) -> Element<'a, Message> {
    let p = *palette;
    container(content)
        .width(Length::Fill)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_surface.into()),
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

/// Responsive wrapping row widget for view toolbars.
/// Measures each toolbar control at its natural single-line width so controls are never squeezed,
/// right-aligns `right_items` on any line shared with `left_items`, and wraps overflowing controls
/// onto subsequent rows when the window is narrow.
struct ResponsiveToolbarRow<'a, Message> {
    children: Vec<Element<'a, Message>>,
    left_count: usize,
    padding: Padding,
    spacing: f32,
    vertical_spacing: f32,
}

impl<'a, Message> ResponsiveToolbarRow<'a, Message> {
    fn new(
        mut left_items: Vec<Element<'a, Message>>,
        mut right_items: Vec<Element<'a, Message>>,
    ) -> Self {
        let left_count = left_items.len();
        left_items.append(&mut right_items);
        Self {
            children: left_items,
            left_count,
            padding: Padding::new(12.0),
            spacing: 8.0,
            vertical_spacing: 8.0,
        }
    }

    fn finish_line(
        left_count: usize,
        row_start: usize,
        row_end: usize,
        row_height: f32,
        line_width: f32,
        max_width: f32,
        children: &mut [Tree],
    ) {
        for child in &mut children[row_start..row_end] {
            let h = child.size.height;
            child.translation.y += (row_height - h) / 2.0;
        }

        if row_start < left_count && row_end > left_count {
            let slack = (max_width - line_width).max(0.0);
            if slack > 0.0 {
                for child in &mut children[left_count..row_end] {
                    child.translation.x += slack;
                }
            }
        }
    }
}

impl<'a, Message> iced::advanced::widget::Meta for ResponsiveToolbarRow<'a, Message> {}

impl<'a, Message> AdvancedWidget<Message, iced::Theme, iced::Renderer>
    for ResponsiveToolbarRow<'a, Message>
{
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(&mut self.children);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) {
        let limits = limits
            .width(Length::Fill)
            .height(Length::Shrink)
            .shrink(self.padding);
        let child_limits = limits.loose();
        let max_width = limits.bounds().width;
        let left_count = self.left_count;

        let mut row_start = 0;
        let mut row_height = 0.0f32;
        let mut x = 0.0f32;
        let mut y = 0.0f32;

        for (i, child) in self.children.iter_mut().enumerate() {
            child.layout(&mut tree.children[i], renderer, &child_limits);
            let child_size = tree.children[i].size;

            if x != 0.0 && x + child_size.width > max_width {
                let line_width = (x - self.spacing).max(0.0);
                Self::finish_line(
                    left_count,
                    row_start,
                    i,
                    row_height,
                    line_width,
                    max_width,
                    &mut tree.children,
                );

                y += row_height + self.vertical_spacing;
                x = 0.0;
                row_start = i;
                row_height = 0.0;
            }

            row_height = row_height.max(child_size.height);
            tree.children[i].translation =
                Vector::new(x + self.padding.left, y + self.padding.top);
            x += child_size.width + self.spacing;
        }

        if !tree.children.is_empty() {
            let line_width = (x - self.spacing).max(0.0);
            let total_len = tree.children.len();
            Self::finish_line(
                left_count,
                row_start,
                total_len,
                row_height,
                line_width,
                max_width,
                &mut tree.children,
            );
        }

        let intrinsic_size = Size::new(max_width, y + row_height);
        let size = limits.resolve(Length::Fill, Length::Shrink, intrinsic_size);
        tree.size = size.expand(self.padding);
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        operation.container(None, layout.bounds(), viewport);
        operation.traverse(&mut |operation| {
            self.children
                .iter_mut()
                .zip(layout.iter_mut(&mut tree.children))
                .for_each(|(child, (layout, state))| {
                    child.operate(state, layout, viewport, renderer, operation);
                });
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for (child, (layout, state)) in self
            .children
            .iter_mut()
            .zip(layout.iter_mut(&mut tree.children))
        {
            child.update(state, event, layout, cursor, renderer, shell, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.children
            .iter()
            .zip(layout.iter(&tree.children))
            .map(|(child, (layout, state))| {
                child.mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if let Some(clipped_viewport) = layout.bounds().intersection(viewport) {
            for (child, (layout, state)) in self
                .children
                .iter()
                .zip(layout.iter(&tree.children))
                .filter(|(_, (layout, _))| layout.bounds().intersects(&clipped_viewport))
            {
                child.draw(state, renderer, theme, style, layout, cursor, viewport);
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
        window: Size,
    ) -> Vec<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        overlay::from_children(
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

/// Builder for constructing uniform view toolbars across BoardView, ContainerView, and ThreadView.
pub struct Toolbar<'a, Message> {
    palette: &'a AppPalette,
    left_items: Vec<Element<'a, Message>>,
    right_items: Vec<Element<'a, Message>>,
}

impl<'a, Message: 'a + Clone> Toolbar<'a, Message> {
    pub fn new(palette: &'a AppPalette) -> Self {
        Self {
            palette,
            left_items: Vec::new(),
            right_items: Vec::new(),
        }
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        let t = text(title.into())
            .size(18)
            .wrapping(Wrapping::None)
            .color(self.palette.text_primary);
        self.left_items.push(t.boxed());
        self
    }

    pub fn push_left(mut self, element: impl Widget<Message> + 'a) -> Self {
        self.left_items.push(element.boxed());
        self
    }

    pub fn push_pill(mut self, label: impl Into<String>) -> Self {
        self.left_items.push(toolbar_pill(label, self.palette));
        self
    }

    pub fn push_right(mut self, element: impl Widget<Message> + 'a) -> Self {
        self.right_items.push(element.boxed());
        self
    }

    pub fn search(
        mut self,
        placeholder: &'a str,
        value: &'a str,
        on_change: impl Fn(String) -> Message + 'a,
    ) -> Self {
        self.right_items.push(toolbar_search_input(placeholder, value, self.palette, on_change));
        self
    }

    pub fn push_button(mut self, label: impl Into<String>, on_press: Message) -> Self {
        self.left_items.push(toolbar_button(label, self.palette, on_press));
        self
    }

    pub fn push_right_button(mut self, label: impl Into<String>, on_press: Message) -> Self {
        self.right_items.push(toolbar_button(label, self.palette, on_press));
        self
    }

    pub fn push_toggle_button(
        mut self,
        label: impl Into<String>,
        is_active: bool,
        on_press: Message,
    ) -> Self {
        self.right_items.push(toolbar_toggle_button(label, is_active, self.palette, on_press));
        self
    }

    pub fn refresh(mut self, is_refreshing: bool, on_press: Message) -> Self {
        self.right_items.push(toolbar_refresh_button(is_refreshing, self.palette, on_press));
        self
    }

    pub fn view(self) -> Element<'a, Message> {
        let row = ResponsiveToolbarRow::new(self.left_items, self.right_items);
        toolbar_container(row.boxed(), self.palette)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::theme::DARK_PALETTE;
    use iced::advanced::renderer::Headless;

    fn build_full_thread_toolbar<'a>() -> Element<'a, &'static str> {
        let p = &DARK_PALETTE;
        Toolbar::new(p)
            .push_button("← /g/", "back")
            .title("Thread #110203754")
            .push_pill("142 posts")
            .push_pill("38 images")
            .push_toggle_button("✏ Reply", false, "reply")
            .push_button("📸 Post", "shot_post")
            .push_button("📸 Thread", "shot_thread")
            .push_toggle_button("All Posts", true, "all")
            .push_toggle_button("📷 Images", false, "images")
            .push_toggle_button("🖼 Gallery", false, "gallery")
            .search("Filter", "", |_| "filter")
            .push_toggle_button("⏱ Auto (30s): ON", true, "auto")
            .refresh(false, "refresh")
            .view()
    }

    #[tokio::test]
    async fn test_toolbar_wraps_without_squeezing_or_overflowing_on_narrow_window() {
        let renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("headless renderer");

        // 1. Wide window (1600px): fits on a single row
        let mut wide_elem = build_full_thread_toolbar();
        let mut wide_tree = Tree::empty();
        wide_tree.diff(&mut wide_elem);
        let wide_limits = layout::Limits::new(Size::ZERO, Size::new(1600.0, 1000.0));
        wide_elem.layout(&mut wide_tree, &renderer, &wide_limits);
        assert!(
            wide_tree.size.height <= 60.0,
            "Wide toolbar should fit on 1 row, got height {}",
            wide_tree.size.height
        );

        // 2. Narrow window (520px): wraps onto multiple rows without overflowing or squeezing buttons
        let mut narrow_elem = build_full_thread_toolbar();
        let mut narrow_tree = Tree::empty();
        narrow_tree.diff(&mut narrow_elem);
        let narrow_limits = layout::Limits::new(Size::ZERO, Size::new(520.0, 1000.0));
        narrow_elem.layout(&mut narrow_tree, &renderer, &narrow_limits);

        assert!(
            narrow_tree.size.height > wide_tree.size.height,
            "Narrow toolbar must wrap onto multiple rows ({} vs {})",
            narrow_tree.size.height,
            wide_tree.size.height
        );

        let row_tree = &narrow_tree.children[0];
        for (idx, child) in row_tree.children.iter().enumerate() {
            let x = child.translation.x;
            let w = child.size.width;
            let h = child.size.height;
            assert!(
                x >= 0.0 && x + w <= 520.5,
                "Toolbar child {} overflowed narrow width: x={} w={}",
                idx,
                x,
                w
            );
            assert!(
                h <= 36.0,
                "Toolbar child {} was vertically squeezed into multi-line height: h={}",
                idx,
                h
            );
        }
    }
}
