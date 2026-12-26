use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::tree::Tree;
use iced::advanced::{mouse, overlay, Shell, Widget as AdvancedWidget};
use iced::widget::text::Wrapping;
use iced::widget::{button, container, text, text_input};
use iced::{Element, Event, Length, Padding, Rectangle, Size, Vector, Widget};

use crate::theme::{text_input_style, AppPalette};

pub fn scaled_toolbar_pt(base: f32, ui_font_size: u16) -> f32 {
    (base * scry_core::ui_font_scale(ui_font_size)).clamp(8.0, 40.0)
}

pub fn scaled_toolbar_width(base: f32, ui_font_size: u16) -> f32 {
    (base * scry_core::ui_font_scale(ui_font_size).max(1.0)).round()
}

/// Standard pill badge used in toolbars (e.g. `"Page 1"`, `"50 items"`, `"12 notes"`).
pub fn toolbar_pill<'a, Message: 'a>(
    label: impl Into<String>,
    palette: &AppPalette,
) -> Element<'a, Message> {
    toolbar_pill_scaled(label, palette, scry_core::DEFAULT_UI_FONT_SIZE_PT)
}

pub fn toolbar_pill_scaled<'a, Message: 'a>(
    label: impl Into<String>,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, Message> {
    let p = *palette;
    let sz = scaled_toolbar_pt(12.0, ui_font_size);
    container(
        text(label.into())
            .size(sz)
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

pub fn filter_posts_input_id(tab_id: Option<scry_core::TabId>) -> iced::widget::Id {
    match tab_id {
        Some(tid) => iced::widget::Id::from(format!("{FILTER_POSTS_INPUT_ID}_{tid}")),
        None => iced::widget::Id::new(FILTER_POSTS_INPUT_ID),
    }
}

/// Standard toolbar search/filter text input with an explicit widget [`iced::widget::Id`].
pub fn toolbar_search_input_with_id<'a, Message: 'a + Clone>(
    id: iced::widget::Id,
    placeholder: &'a str,
    value: &'a str,
    palette: &AppPalette,
    on_change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    toolbar_search_input_with_id_scaled(
        id,
        placeholder,
        value,
        palette,
        scry_core::DEFAULT_UI_FONT_SIZE_PT,
        on_change,
    )
}

pub fn toolbar_search_input_with_id_scaled<'a, Message: 'a + Clone>(
    id: iced::widget::Id,
    placeholder: &'a str,
    value: &'a str,
    palette: &AppPalette,
    ui_font_size: u16,
    on_change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let p = *palette;
    text_input(placeholder, value)
        .id(id)
        .on_input(on_change)
        .size(scaled_toolbar_pt(13.0, ui_font_size))
        .padding(6)
        .width(Length::Fixed(scaled_toolbar_width(180.0, ui_font_size)))
        .style(move |_theme, status| text_input_style(&p, status))
        .boxed()
}

/// Standard toolbar search/filter text input.
pub fn toolbar_search_input<'a, Message: 'a + Clone>(
    placeholder: &'a str,
    value: &'a str,
    palette: &AppPalette,
    on_change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    toolbar_search_input_with_id(
        iced::widget::Id::new(FILTER_POSTS_INPUT_ID),
        placeholder,
        value,
        palette,
        on_change,
    )
}

/// Standard toolbar button style for normal/clickable buttons with hover support.
pub fn toolbar_button_style(
    palette: &AppPalette,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let p = *palette;
    let is_hovered = matches!(
        status,
        iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
    );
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
    let is_hovered = matches!(
        status,
        iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
    );
    if is_active {
        let bg = if is_hovered { p.accent_hover } else { p.accent };
        iced::widget::button::Style {
            background: Some(bg.into()),
            text_color: crate::theme::contrast_text_on_color(&p, bg),
            border: iced::Border {
                color: bg,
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
            text_color: if is_hovered {
                p.text_primary
            } else {
                p.text_secondary
            },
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
    toolbar_button_scaled(label, palette, scry_core::DEFAULT_UI_FONT_SIZE_PT, on_press)
}

pub fn toolbar_button_scaled<'a, Message: 'a + Clone>(
    label: impl Into<String>,
    palette: &AppPalette,
    ui_font_size: u16,
    on_press: Message,
) -> Element<'a, Message> {
    let p = *palette;
    let sz = scaled_toolbar_pt(12.0, ui_font_size);
    button(text(label.into()).size(sz).wrapping(Wrapping::None))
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
    toolbar_toggle_button_scaled(
        label,
        is_active,
        palette,
        scry_core::DEFAULT_UI_FONT_SIZE_PT,
        on_press,
    )
}

pub fn toolbar_toggle_button_scaled<'a, Message: 'a + Clone>(
    label: impl Into<String>,
    is_active: bool,
    palette: &AppPalette,
    ui_font_size: u16,
    on_press: Message,
) -> Element<'a, Message> {
    let p = *palette;
    let sz = scaled_toolbar_pt(12.0, ui_font_size);
    button(text(label.into()).size(sz).wrapping(Wrapping::None))
        .padding([4, 8])
        .style(move |_theme, status| toolbar_toggle_button_style(&p, is_active, status))
        .on_press(on_press)
        .boxed()
}

/// Fixed-width toolbar toggle button (`Length::Fixed(width_px)` applied directly to the button with
/// centered text) for Zero-Shift Control Sizing on label-swapping toggles such as Reddit's
/// `"≡ Flat"` ↔ `"↳ Threaded"` (`92px`).
pub fn toolbar_toggle_button_fixed<'a, Message: 'a + Clone>(
    label: impl Into<String>,
    is_active: bool,
    width_px: f32,
    palette: &AppPalette,
    on_press: Message,
) -> Element<'a, Message> {
    toolbar_toggle_button_fixed_scaled(
        label,
        is_active,
        width_px,
        palette,
        scry_core::DEFAULT_UI_FONT_SIZE_PT,
        on_press,
    )
}

pub fn toolbar_toggle_button_fixed_scaled<'a, Message: 'a + Clone>(
    label: impl Into<String>,
    is_active: bool,
    width_px: f32,
    palette: &AppPalette,
    ui_font_size: u16,
    on_press: Message,
) -> Element<'a, Message> {
    let p = *palette;
    let sz = scaled_toolbar_pt(12.0, ui_font_size);
    let content = container(text(label.into()).size(sz).wrapping(Wrapping::None))
        .center_x(Length::Fill);
    button(content)
        .width(Length::Fixed(scaled_toolbar_width(width_px, ui_font_size)))
        .padding([4, 8])
        .style(move |_theme, status| toolbar_toggle_button_style(&p, is_active, status))
        .on_press(on_press)
        .boxed()
}

/// Standard toolbar refresh button with fixed width (`TOOLBAR_REFRESH_BUTTON_MIN_WIDTH`)
/// and non-reentrant behavior while refreshing.
pub fn toolbar_refresh_button<'a, Message: 'a + Clone>(
    is_refreshing: bool,
    palette: &AppPalette,
    on_press: Message,
) -> Element<'a, Message> {
    toolbar_refresh_button_wave(
        scry_core::RefreshWave::from_active(is_refreshing),
        palette,
        on_press,
    )
}

/// Fixed-width toolbar refresh button driven by a [`scry_core::RefreshWave`] (`↻ Refresh`,
/// `⏳ Refreshing`, or `⏳ done/total`), disabled while active so neighboring controls never shift
/// and repeat clicks cannot trigger duplicate request storms.
pub fn toolbar_refresh_button_wave<'a, Message: 'a + Clone>(
    wave: scry_core::RefreshWave,
    palette: &AppPalette,
    on_press: Message,
) -> Element<'a, Message> {
    toolbar_refresh_button_wave_scaled(wave, palette, scry_core::DEFAULT_UI_FONT_SIZE_PT, on_press)
}

pub fn toolbar_refresh_button_wave_scaled<'a, Message: 'a + Clone>(
    wave: scry_core::RefreshWave,
    palette: &AppPalette,
    ui_font_size: u16,
    on_press: Message,
) -> Element<'a, Message> {
    let p = *palette;
    let is_refreshing = wave.is_active();
    let fg = if is_refreshing {
        crate::theme::contrast_text_on_color(&p, p.accent)
    } else {
        p.text_primary
    };
    let content = container(crate::icons::icon_label(
        wave.refresh_button_icon(),
        scaled_toolbar_pt(11.5, ui_font_size),
        fg,
        wave.refresh_button_text(),
        scaled_toolbar_pt(12.0, ui_font_size),
        fg,
    ))
    .center_x(Length::Fill);
    let btn = button(content)
        .width(Length::Fixed(scaled_toolbar_width(
            scry_core::TOOLBAR_REFRESH_BUTTON_MIN_WIDTH,
            ui_font_size,
        )))
        .padding([4, 8])
        .style(move |_theme, status| {
            if is_refreshing {
                toolbar_toggle_button_style(&p, true, status)
            } else {
                toolbar_button_style(&p, status)
            }
        });
    if is_refreshing {
        btn.boxed()
    } else {
        btn.on_press(on_press).boxed()
    }
}

/// Standard full-width toolbar container wrapping the toolbar row.
pub fn toolbar_container<'a, Message: 'a>(
    content: Element<'a, Message>,
    palette: &AppPalette,
) -> Element<'a, Message> {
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

impl<Message> iced::advanced::widget::Meta for ResponsiveToolbarRow<'_, Message> {}

impl<Message> AdvancedWidget<Message, iced::Theme, iced::Renderer>
    for ResponsiveToolbarRow<'_, Message>
{
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(&mut self.children);
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) {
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

/// Builder for constructing uniform view toolbars across `scry-iced` views.
pub struct Toolbar<'a, Message> {
    palette: AppPalette,
    ui_font_size: u16,
    left_items: Vec<Element<'a, Message>>,
    right_items: Vec<Element<'a, Message>>,
}

impl<'a, Message: 'a + Clone> Toolbar<'a, Message> {
    pub fn new(palette: &AppPalette) -> Self {
        Self {
            palette: *palette,
            ui_font_size: scry_core::DEFAULT_UI_FONT_SIZE_PT,
            left_items: Vec::new(),
            right_items: Vec::new(),
        }
    }

    pub fn ui_font_size(mut self, pt: u16) -> Self {
        self.ui_font_size = scry_core::normalize_ui_font_size(pt);
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        let t = text(title.into())
            .size(scaled_toolbar_pt(18.0, self.ui_font_size))
            .wrapping(Wrapping::WordOrGlyph)
            .color(self.palette.text_primary);
        self.left_items.push(t.boxed());
        self
    }

    pub fn push_left(mut self, element: impl Widget<Message> + 'a) -> Self {
        self.left_items.push(element.boxed());
        self
    }

    pub fn push_pill(mut self, label: impl Into<String>) -> Self {
        self.left_items
            .push(toolbar_pill_scaled(label, &self.palette, self.ui_font_size));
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
        self.right_items.push(toolbar_search_input_with_id_scaled(
            iced::widget::Id::new(FILTER_POSTS_INPUT_ID),
            placeholder,
            value,
            &self.palette,
            self.ui_font_size,
            on_change,
        ));
        self
    }

    pub fn search_for_tab(
        mut self,
        tab_id: scry_core::TabId,
        placeholder: &'a str,
        value: &'a str,
        on_change: impl Fn(String) -> Message + 'a,
    ) -> Self {
        self.right_items.push(toolbar_search_input_with_id_scaled(
            filter_posts_input_id(Some(tab_id)),
            placeholder,
            value,
            &self.palette,
            self.ui_font_size,
            on_change,
        ));
        self
    }

    pub fn push_button(mut self, label: impl Into<String>, on_press: Message) -> Self {
        self.left_items.push(toolbar_button_scaled(
            label,
            &self.palette,
            self.ui_font_size,
            on_press,
        ));
        self
    }

    fn build_fixed_button(
        palette: AppPalette,
        ui_font_size: u16,
        label: impl Into<String>,
        width_px: f32,
        on_press: Message,
    ) -> Element<'a, Message> {
        button(
            container(
                text(label.into())
                    .size(scaled_toolbar_pt(12.0, ui_font_size))
                    .wrapping(Wrapping::None)
                    .color(palette.text_primary),
            )
            .center_x(Length::Fill),
        )
        .width(Length::Fixed(scaled_toolbar_width(width_px, ui_font_size)))
        .padding([4, 8])
        .style(move |_theme, status| toolbar_button_style(&palette, status))
        .on_press(on_press)
        .boxed()
    }

    pub fn push_fixed_button(
        mut self,
        label: impl Into<String>,
        width_px: f32,
        on_press: Message,
    ) -> Self {
        self.left_items.push(Self::build_fixed_button(
            self.palette,
            self.ui_font_size,
            label,
            width_px,
            on_press,
        ));
        self
    }

    pub fn push_right_fixed_button(
        mut self,
        label: impl Into<String>,
        width_px: f32,
        on_press: Message,
    ) -> Self {
        self.right_items.push(Self::build_fixed_button(
            self.palette,
            self.ui_font_size,
            label,
            width_px,
            on_press,
        ));
        self
    }

    pub fn push_right_button(mut self, label: impl Into<String>, on_press: Message) -> Self {
        self.right_items.push(toolbar_button_scaled(
            label,
            &self.palette,
            self.ui_font_size,
            on_press,
        ));
        self
    }

    pub fn push_toggle_button(
        mut self,
        label: impl Into<String>,
        is_active: bool,
        on_press: Message,
    ) -> Self {
        self.right_items.push(toolbar_toggle_button_scaled(
            label,
            is_active,
            &self.palette,
            self.ui_font_size,
            on_press,
        ));
        self
    }

    /// Appends the fixed-width (`104px`) manual refresh button to the left toolbar group so it
    /// sits directly adjacent to the title / `"Refreshed …"` status pill near the left tab bar.
    pub fn refresh(mut self, is_refreshing: bool, on_press: Message) -> Self {
        self.left_items.push(toolbar_refresh_button_wave_scaled(
            scry_core::RefreshWave::from_active(is_refreshing),
            &self.palette,
            self.ui_font_size,
            on_press,
        ));
        self
    }

    /// Appends the fixed-width (`104px`) `RefreshWave`-driven manual refresh button to the left
    /// toolbar group next to the title / `"Refreshed …"` status pill.
    pub fn refresh_wave(mut self, wave: scry_core::RefreshWave, on_press: Message) -> Self {
        self.left_items.push(toolbar_refresh_button_wave_scaled(
            wave,
            &self.palette,
            self.ui_font_size,
            on_press,
        ));
        self
    }

    pub fn view(self) -> Element<'a, Message> {
        let row = ResponsiveToolbarRow::new(self.left_items, self.right_items);
        toolbar_container(row.boxed(), &self.palette)
    }
}

/// Renders a toolkit-free [`scry_core::ToolbarSpec<M>`] through the canonical Iced responsive
/// toolbar adapter (`Toolbar` + `ResponsiveToolbarRow` + `scry_iced::icons`) at the default UI
/// chrome font size.
pub fn view_toolbar_spec<'a, M: Clone + 'static>(
    spec: scry_core::ToolbarSpec<M>,
    palette: &AppPalette,
) -> Element<'a, M> {
    view_toolbar_spec_scaled(spec, palette, scry_core::DEFAULT_UI_FONT_SIZE_PT)
}

/// Renders a toolkit-free [`scry_core::ToolbarSpec<M>`] scaled to `ui_font_size` (**UI Chrome
/// Font Size**).
pub fn view_toolbar_spec_scaled<'a, M: Clone + 'static>(
    spec: scry_core::ToolbarSpec<M>,
    palette: &AppPalette,
    ui_font_size: u16,
) -> Element<'a, M> {
    let p = *palette;
    let ui_pt = scry_core::normalize_ui_font_size(ui_font_size);
    let title_pt = scaled_toolbar_pt(14.0, ui_pt);
    let btn_pt = scaled_toolbar_pt(12.0, ui_pt);
    let btn_icon_pt = scaled_toolbar_pt(11.5, ui_pt);
    let badge_icon_pt = scaled_toolbar_pt(11.0, ui_pt);
    let pill_icon_pt = scaled_toolbar_pt(10.5, ui_pt);
    let pill_label_pt = scaled_toolbar_pt(11.0, ui_pt);
    let mut tb = Toolbar::new(palette).ui_font_size(ui_pt);

    if let Some((icon_opt, title)) = spec.title {
        if let Some(icon_id) = icon_opt {
            tb = tb.push_left(crate::icons::icon_label(
                icon_id,
                title_pt,
                p.text_primary,
                title,
                title_pt,
                p.text_primary,
            ));
        } else {
            tb = tb.title(title);
        }
    }

    let render_item = |item: scry_core::ToolbarItem<M>| -> Option<Element<'a, M>> {
        match item {
            scry_core::ToolbarItem::Title { icon, label } => {
                if let Some(icon_id) = icon {
                    Some(crate::icons::icon_label(
                        icon_id,
                        title_pt,
                        p.text_primary,
                        label,
                        title_pt,
                        p.text_primary,
                    ))
                } else {
                    Some(
                        text(label)
                            .size(title_pt)
                            .wrapping(Wrapping::None)
                            .color(p.text_primary)
                            .font(iced::Font {
                                weight: iced::font::Weight::Bold,
                                ..iced::Font::DEFAULT
                            })
                            .boxed(),
                    )
                }
            }
            scry_core::ToolbarItem::Pill { icon, label } => {
                if let Some(icon_id) = icon {
                    Some(
                        container(crate::icons::icon_label(
                            icon_id,
                            pill_icon_pt,
                            p.text_muted,
                            label,
                            pill_label_pt,
                            p.text_muted,
                        ))
                        .padding([3, 7])
                        .style(move |_theme| container::Style {
                            background: Some(p.bg_card.into()),
                            border: iced::Border {
                                color: p.border_color,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        })
                        .boxed(),
                    )
                } else {
                    Some(toolbar_pill_scaled(label, &p, ui_pt))
                }
            }
            scry_core::ToolbarItem::Badge {
                icon,
                label,
                tone,
                on_press,
            } => {
                let bg = match tone {
                    scry_core::ToolbarBadgeTone::Neutral => p.bg_input,
                    scry_core::ToolbarBadgeTone::Accent => p.accent,
                    scry_core::ToolbarBadgeTone::Success => p.accent_green,
                    scry_core::ToolbarBadgeTone::Warning => p.accent_orange,
                    scry_core::ToolbarBadgeTone::Danger => p.danger,
                };
                let fg = if tone == scry_core::ToolbarBadgeTone::Neutral {
                    p.text_secondary
                } else {
                    crate::theme::contrast_text_on_color(&p, bg)
                };
                let content: Element<'a, M> = if let Some(icon_id) = icon {
                    crate::icons::icon_label(icon_id, badge_icon_pt, fg, label, btn_pt, fg)
                } else {
                    text(label)
                        .size(btn_pt)
                        .wrapping(Wrapping::None)
                        .color(fg)
                        .boxed()
                };
                if let Some(msg) = on_press {
                    Some(
                        button(content)
                            .padding([4, 8])
                            .style(move |_theme, _status| button::Style {
                                background: Some(bg.into()),
                                border: iced::Border {
                                    radius: 4.0.into(),
                                    ..Default::default()
                                },
                                text_color: fg,
                                ..Default::default()
                            })
                            .on_press(msg)
                            .boxed(),
                    )
                } else {
                    Some(
                        container(content)
                            .padding([3, 7])
                            .style(move |_theme| container::Style {
                                background: Some(bg.into()),
                                border: iced::Border {
                                    radius: 4.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            })
                            .boxed(),
                    )
                }
            }
            scry_core::ToolbarItem::Button {
                icon,
                label,
                active,
                min_width,
                enabled,
                tooltip,
                on_press,
            } => {
                let mut el: Element<'a, M> = if !enabled || on_press.is_none() {
                    let inner: Element<'a, M> = if let Some(icon_id) = icon {
                        crate::icons::icon_label(
                            icon_id,
                            btn_icon_pt,
                            p.text_muted,
                            label,
                            btn_pt,
                            p.text_muted,
                        )
                    } else {
                        text(label).size(btn_pt).wrapping(Wrapping::None).boxed()
                    };
                    let content: Element<'a, M> = if min_width.is_some() {
                        container(inner).center_x(Length::Fill).boxed()
                    } else {
                        inner
                    };
                    let mut b = button(content)
                        .padding([4, 8])
                        .style(move |_theme, _status| toolbar_disabled_button_style(&p));
                    if let Some(w) = min_width {
                        b = b.width(Length::Fixed(scaled_toolbar_width(w, ui_pt)));
                    }
                    b.boxed()
                } else {
                    let msg = on_press?;
                    if let Some(icon_id) = icon {
                        if let Some(w) = min_width {
                            let fg = if active {
                                crate::theme::contrast_text_on_color(&p, p.accent)
                            } else {
                                p.text_secondary
                            };
                            button(
                                container(crate::icons::icon_label(
                                    icon_id,
                                    btn_icon_pt,
                                    fg,
                                    label,
                                    btn_pt,
                                    fg,
                                ))
                                .center_x(Length::Fill),
                            )
                            .width(Length::Fixed(scaled_toolbar_width(w, ui_pt)))
                            .padding([4, 8])
                            .style(move |_theme, status| {
                                toolbar_toggle_button_style(&p, active, status)
                            })
                            .on_press(msg)
                            .boxed()
                        } else if active {
                            crate::icons::toolbar_icon_toggle_button(
                                icon_id,
                                btn_icon_pt,
                                label,
                                btn_pt,
                                true,
                                &p,
                                msg,
                            )
                        } else {
                            crate::icons::toolbar_icon_label_button(
                                icon_id,
                                btn_icon_pt,
                                label,
                                btn_pt,
                                &p,
                                None,
                                msg,
                            )
                        }
                    } else if let Some(w) = min_width {
                        toolbar_toggle_button_fixed_scaled(label, active, w, &p, ui_pt, msg)
                    } else if active {
                        toolbar_toggle_button_scaled(label, true, &p, ui_pt, msg)
                    } else {
                        toolbar_button_scaled(label, &p, ui_pt, msg)
                    }
                };
                if let Some(tip) = tooltip {
                    el = crate::icons::with_tooltip(el, tip, &p);
                }
                Some(el)
            }
            scry_core::ToolbarItem::Refresh { wave, on_press } => {
                Some(toolbar_refresh_button_wave_scaled(wave, &p, ui_pt, on_press))
            }
            scry_core::ToolbarItem::ArchiveControls {
                state,
                is_private,
                has_missing_media,
                on_toggle_archive,
                on_archive_full,
            } => crate::archive_toolbar::view_archive_toolbar_controls_scaled(
                state,
                is_private,
                has_missing_media,
                p,
                ui_pt,
                on_toggle_archive,
                on_archive_full,
            ),
            scry_core::ToolbarItem::FilterInput(f) => {
                let id = match f.custom_id {
                    Some(cid) => iced::widget::Id::new(cid),
                    None => filter_posts_input_id(f.tab_id),
                };
                let cb = f.on_change;
                let mut input = text_input(f.placeholder, f.value)
                    .id(id)
                    .on_input(move |s| cb(s))
                    .size(scaled_toolbar_pt(13.0, ui_pt))
                    .padding(6)
                    .width(Length::Fixed(scaled_toolbar_width(180.0, ui_pt)))
                    .style(move |_theme, status| text_input_style(&p, status));
                if let Some(submit_msg) = f.on_submit {
                    input = input.on_submit(submit_msg);
                }
                Some(input.boxed())
            }
        }
    };

    for item in spec.left {
        if let Some(el) = render_item(item) {
            tb = tb.push_left(el);
        }
    }
    for item in spec.right {
        if let Some(el) = render_item(item) {
            tb = tb.push_right(el);
        }
    }

    tb.view()
}
