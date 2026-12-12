use std::collections::HashSet;

use scry_core::TabId;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::text::Ellipsis;
use iced::advanced::widget::tree::Tree;
use iced::advanced::{Shell, Widget as AdvancedWidget, mouse, overlay};
use iced::widget::text::Wrapping;
use iced::widget::{column, container, mouse_area, row, scrollable, stack, text};
use iced::{Alignment, Border, Element, Event, Length, Point, Rectangle, Size, Vector, Widget};

use crate::input_capture::capture_focused_keyboard;
use crate::theme::AppPalette;
use crate::toolbar::{toolbar_button, toolbar_toggle_button};

/// Approximate height of a collapsed dockable panel header card when computing drag clamping.
pub const DOCKABLE_COLLAPSED_HEIGHT: f32 = 42.0;

/// Distance past the host window's outer edge at which dragging a docked panel triggers auto-detach.
pub const DOCKABLE_AUTO_DETACH_MARGIN: f32 = 40.0;

/// Stable compound identifier (`plugin_id` + `panel_key` + optional `tab_id`) for a
/// [`BrowserShell`](crate::BrowserShell) dockable panel.
///
/// - **Workspace-scoped (`tab_id: None`):** singleton per `(plugin_id, panel_key)` across the shell.
/// - **Tab-scoped (`tab_id: Some(TabId)`):** independent panel / detached OS window per tab,
///   sharing persisted geometry defaults under `"{plugin_id}:{panel_key}"` in `shell.json`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct DockablePanelId {
    pub plugin_id: String,
    pub panel_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<TabId>,
}

impl DockablePanelId {
    pub fn new(plugin_id: impl Into<String>, panel_key: impl Into<String>) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            panel_key: panel_key.into(),
            tab_id: None,
        }
    }

    pub fn for_tab(
        plugin_id: impl Into<String>,
        panel_key: impl Into<String>,
        tab_id: TabId,
    ) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            panel_key: panel_key.into(),
            tab_id: Some(tab_id),
        }
    }

    pub fn is_tab_scoped(&self) -> bool {
        self.tab_id.is_some()
    }

    pub fn prefs_key(&self) -> String {
        format!("{}:{}", self.plugin_id, self.panel_key)
    }

    pub fn from_prefs_key(raw: &str) -> Option<Self> {
        let (plugin_id, panel_key) = raw.split_once(':')?;
        if plugin_id.is_empty() || panel_key.is_empty() {
            return None;
        }
        Some(Self {
            plugin_id: plugin_id.to_string(),
            panel_key: panel_key.to_string(),
            tab_id: None,
        })
    }

    pub fn to_logical(&self) -> scry_runtime::LogicalPanelId {
        scry_runtime::LogicalPanelId {
            plugin_id: self.plugin_id.clone(),
            panel_key: self.panel_key.clone(),
            tab_id: self.tab_id,
        }
    }

    pub fn from_logical(id: &scry_runtime::LogicalPanelId) -> Self {
        Self {
            plugin_id: id.plugin_id.clone(),
            panel_key: id.panel_key.clone(),
            tab_id: id.tab_id,
        }
    }
}

/// Result of feeding a cursor-move event into [`DockablePanelState::on_cursor_moved`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DockableDragOutcome {
    None,
    Moved(Point),
    Resized { width: f32, height: f32 },
    AutoDetach,
}

impl DockableDragOutcome {
    pub fn is_changed(&self) -> bool {
        !matches!(self, Self::None)
    }

    pub fn is_auto_detach(&self) -> bool {
        matches!(self, Self::AutoDetach)
    }
}

/// User chrome action emitted by [`view_docked_panel`] and [`view_detached_panel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockablePanelAction {
    StartDrag,
    StartResize,
    TogglePin,
    ToggleCollapse,
    ToggleAlwaysOnTop,
    ToggleDetach,
    Close,
}

/// Windowing, docking, pinning, collapse, drag, and resize state for a [`DockablePanelId`].
#[derive(Debug, Clone, PartialEq)]
pub struct DockablePanelState {
    pub is_open: bool,
    pub is_detached: bool,
    pub detached_window_id: Option<iced::window::Id>,
    pub always_on_top: bool,
    pub is_collapsed: bool,
    pub opened_in_private: bool,
    pub pinned_tab_id: Option<TabId>,
    pub position: Option<Point>,
    pub detached_position: Option<Point>,
    pub width: f32,
    pub height: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub dragging_offset: Option<Vector>,
    pub resizing_origin: Option<(Point, f32, f32)>,
    pub last_cursor: Point,
}

impl Default for DockablePanelState {
    fn default() -> Self {
        Self::new(410.0, 460.0, 300.0, 200.0)
    }
}

impl DockablePanelState {
    pub fn new(width: f32, height: f32, min_width: f32, min_height: f32) -> Self {
        let min_w = min_width.max(160.0);
        let min_h = min_height.max(80.0);
        Self {
            is_open: false,
            is_detached: false,
            detached_window_id: None,
            always_on_top: false,
            is_collapsed: false,
            opened_in_private: false,
            pinned_tab_id: None,
            position: None,
            detached_position: None,
            width: width.max(min_w),
            height: height.max(min_h),
            min_width: min_w,
            min_height: min_h,
            dragging_offset: None,
            resizing_origin: None,
            last_cursor: Point::ORIGIN,
        }
    }

    pub fn from_logical(logical: &scry_runtime::LogicalPanelState) -> Self {
        let mut st = Self::new(
            logical.width,
            logical.height,
            logical.min_width,
            logical.min_height,
        );
        st.sync_from_logical(logical);
        st
    }

    pub fn sync_from_logical(&mut self, logical: &scry_runtime::LogicalPanelState) {
        self.is_open = logical.is_open;
        self.is_detached = logical.is_detached;
        self.always_on_top = logical.always_on_top;
        self.is_collapsed = logical.is_collapsed;
        self.opened_in_private = logical.opened_in_private;
        self.pinned_tab_id = logical.pinned_tab_id;
        self.position = logical.docked_pos.map(|(x, y)| Point::new(x, y));
        self.detached_position = logical.detached_pos.map(|(x, y)| Point::new(x, y));
        self.min_width = logical.min_width.max(160.0);
        self.min_height = logical.min_height.max(80.0);
        self.width = logical.width.max(self.min_width);
        self.height = logical.height.max(self.min_height);
    }

    pub fn sync_to_logical(&self, logical: &mut scry_runtime::LogicalPanelState) {
        logical.is_open = self.is_open;
        logical.is_detached = self.is_detached;
        logical.always_on_top = self.always_on_top;
        logical.is_collapsed = self.is_collapsed;
        logical.opened_in_private = self.opened_in_private;
        logical.pinned_tab_id = self.pinned_tab_id;
        logical.docked_pos = self.position.map(|p| (p.x, p.y));
        logical.detached_pos = self.detached_position.map(|p| (p.x, p.y));
        logical.min_width = self.min_width.max(160.0);
        logical.min_height = self.min_height.max(80.0);
        logical.width = self.width.max(logical.min_width);
        logical.height = self.height.max(logical.min_height);
    }

    pub fn effective_width(&self) -> f32 {
        self.width.max(self.min_width).max(160.0)
    }

    pub fn effective_height(&self) -> f32 {
        if self.is_collapsed {
            DOCKABLE_COLLAPSED_HEIGHT
        } else {
            self.height.max(self.min_height).max(80.0)
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging_offset.is_some()
    }

    pub fn is_resizing(&self) -> bool {
        self.resizing_origin.is_some()
    }

    pub fn is_interacting(&self) -> bool {
        self.is_dragging() || self.is_resizing()
    }

    pub fn is_visible_on_tab(&self, active_tab: Option<TabId>) -> bool {
        self.is_open && (self.pinned_tab_id.is_none() || self.pinned_tab_id == active_tab)
    }

    /// Resolves the floating `(x, y)` origin inside `(win_w, win_h)` using `actual_h`.
    /// Defaults to bottom-right `(win_w - width - 20.0, win_h - actual_h - 20.0)` when `position`
    /// is `None`, and clamps `x` to `[8.0, (win_w - w - 8.0).max(8.0)]` and `y` to
    /// `[8.0, (win_h - actual_h - 8.0).max(8.0)]` so dynamic inner expansion never overflows off-screen.
    pub fn resolved_position(&self, win_w: f32, win_h: f32, actual_h: f32) -> Point {
        let w = self.effective_width();
        let h = actual_h.max(0.0);
        let raw = self
            .position
            .unwrap_or_else(|| Point::new(win_w - w - 20.0, win_h - h - 20.0));
        let max_x = (win_w - w - 8.0).max(8.0);
        let max_y = (win_h - h - 8.0).max(8.0);
        Point::new(raw.x.clamp(8.0, max_x), raw.y.clamp(8.0, max_y))
    }

    pub fn start_drag(&mut self, win_w: f32, win_h: f32) {
        self.start_drag_at(self.last_cursor, win_w, win_h);
    }

    pub fn start_drag_at(&mut self, cursor: Point, win_w: f32, win_h: f32) {
        self.last_cursor = cursor;
        let current = self.resolved_position(win_w, win_h, self.effective_height());
        self.position = Some(current);
        self.dragging_offset = Some(Vector::new(cursor.x - current.x, cursor.y - current.y));
        self.resizing_origin = None;
    }

    pub fn start_resize(&mut self) {
        self.start_resize_at(self.last_cursor);
    }

    pub fn start_resize_at(&mut self, cursor: Point) {
        self.last_cursor = cursor;
        let w = self.effective_width();
        let h = self.height.max(self.min_height);
        self.resizing_origin = Some((cursor, w, h));
        self.dragging_offset = None;
    }

    pub fn on_cursor_moved(&mut self, pos: Point, win_w: f32, win_h: f32) -> DockableDragOutcome {
        self.last_cursor = pos;

        if let Some(offset) = self.dragging_offset {
            let new_x = pos.x - offset.x;
            let new_y = pos.y - offset.y;
            let w = self.effective_width();
            let eff_h = self.effective_height();

            if !self.is_detached
                && self.detached_window_id.is_none()
                && win_w > 0.0
                && win_h > 0.0
                && (new_x < -DOCKABLE_AUTO_DETACH_MARGIN
                    || new_y < -DOCKABLE_AUTO_DETACH_MARGIN
                    || new_x + w > win_w + DOCKABLE_AUTO_DETACH_MARGIN
                    || new_y + eff_h > win_h + DOCKABLE_AUTO_DETACH_MARGIN)
            {
                self.end_pointer_interaction();
                return DockableDragOutcome::AutoDetach;
            }

            let max_x = (win_w - w - 8.0).max(8.0);
            let max_y = (win_h - eff_h - 8.0).max(8.0);
            let clamped = Point::new(new_x.clamp(8.0, max_x), new_y.clamp(8.0, max_y));
            self.position = Some(clamped);
            return DockableDragOutcome::Moved(clamped);
        }

        if let Some((origin, orig_w, orig_h)) = self.resizing_origin {
            let dx = pos.x - origin.x;
            let dy = pos.y - origin.y;
            let min_w = self.min_width.max(160.0);
            let min_h = self.min_height.max(80.0);
            let max_w = (win_w - 16.0).max(min_w);
            let max_h = (win_h - 16.0).max(min_h);
            self.width = (orig_w + dx).clamp(min_w, max_w);
            self.height = (orig_h + dy).clamp(min_h, max_h);
            return DockableDragOutcome::Resized {
                width: self.width,
                height: self.height,
            };
        }

        DockableDragOutcome::None
    }

    pub fn end_pointer_interaction(&mut self) -> bool {
        let was_active = self.is_interacting();
        self.dragging_offset = None;
        self.resizing_origin = None;
        was_active
    }

    pub fn toggle_pin(&mut self, active_tab: Option<TabId>) {
        if self.pinned_tab_id.is_some() {
            self.pinned_tab_id = None;
        } else {
            self.pinned_tab_id = active_tab;
        }
    }

    pub fn clear_if_pinned_to_missing(&mut self, live_tabs: &HashSet<TabId>) -> bool {
        if let Some(pinned) = self.pinned_tab_id
            && !live_tabs.contains(&pinned)
        {
            self.pinned_tab_id = None;
            return true;
        }
        false
    }

    pub fn clear_if_pinned_to_private(&mut self, private_tabs: &HashSet<TabId>) -> bool {
        if let Some(pinned) = self.pinned_tab_id
            && private_tabs.contains(&pinned)
        {
            self.pinned_tab_id = None;
            return true;
        }
        false
    }
}

/// Content descriptor passed by a plugin or shell view into [`view_docked_panel`] / [`view_detached_panel`].
pub struct DockablePanelContent<'a, M> {
    pub title: String,
    pub header_badges: Vec<Element<'a, M>>,
    pub body: Element<'a, M>,
    pub min_width: f32,
    pub min_height: f32,
    pub smooth_wheel_scrolling: bool,
}

impl<'a, M> DockablePanelContent<'a, M> {
    pub fn new(title: impl Into<String>, body: Element<'a, M>) -> Self {
        Self {
            title: title.into(),
            header_badges: Vec::new(),
            body,
            min_width: 300.0,
            min_height: 200.0,
            smooth_wheel_scrolling: false,
        }
    }

    pub fn smooth_wheel_scrolling(mut self, smooth: bool) -> Self {
        self.smooth_wheel_scrolling = smooth;
        self
    }

    pub fn with_badge(mut self, badge: Element<'a, M>) -> Self {
        self.header_badges.push(badge);
        self
    }

    pub fn with_min_size(mut self, min_width: f32, min_height: f32) -> Self {
        self.min_width = min_width;
        self.min_height = min_height;
        self
    }

    pub fn map<N>(self, f: impl Fn(M) -> N + Clone + 'a) -> DockablePanelContent<'a, N>
    where
        M: 'static,
        N: 'static,
    {
        let header_badges = self
            .header_badges
            .into_iter()
            .map(|b| {
                let f_badge = f.clone();
                b.map(f_badge).boxed()
            })
            .collect();
        DockablePanelContent {
            title: self.title,
            header_badges,
            body: self.body.map(f).boxed(),
            min_width: self.min_width,
            min_height: self.min_height,
            smooth_wheel_scrolling: self.smooth_wheel_scrolling,
        }
    }
}

/// Overlay positioner widget that measures the floating panel card's actual laid-out height
/// during `layout()`, clamps `(x, y)` inside `limits.max` so dynamic expansion never clips
/// off-screen, and only captures pointer/scroll events inside the card's bounds so the
/// underlying tab view remains scrollable and clickable everywhere outside the card.
pub struct FloatingPanelOverlay<'a, M> {
    card: Element<'a, M>,
    state: DockablePanelState,
}

impl<'a, M> FloatingPanelOverlay<'a, M> {
    pub fn new(card: Element<'a, M>, state: DockablePanelState) -> Self {
        Self { card, state }
    }
}

impl<M> iced::advanced::widget::Meta for FloatingPanelOverlay<'_, M> {}

impl<M> AdvancedWidget<M, iced::Theme, iced::Renderer> for FloatingPanelOverlay<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.card));
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) {
        let win_w = limits.max.width;
        let win_h = limits.max.height;
        let card_w = self
            .state
            .effective_width()
            .min((win_w - 16.0).max(self.state.min_width.max(80.0)));
        let max_card_h = (win_h - 16.0).max(40.0);

        let child_limits = layout::Limits::with_flags(
            Size::ZERO,
            Size::new(card_w, max_card_h),
            Size::new(false, true),
            Size::new(false, false),
        );
        self.card
            .layout(&mut tree.children[0], renderer, &child_limits);
        let actual_h = tree.children[0].size.height;
        let pos = self.state.resolved_position(win_w, win_h, actual_h);
        tree.children[0].translation = Vector::new(pos.x, pos.y);
        tree.size = limits.max;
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
            if let Some((child_layout, child_tree)) = layout.iter_mut(&mut tree.children).next() {
                self.card
                    .operate(child_tree, child_layout, viewport, renderer, operation);
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let Some((child_layout, child_tree)) = layout.iter_mut(&mut tree.children).next() else {
            return;
        };
        let over_card = cursor.is_over(child_layout.bounds());
        if matches!(
            event,
            Event::Mouse(iced::mouse::Event::WheelScrolled { .. })
        ) && !over_card
        {
            return;
        }

        self.card.update(
            child_tree,
            event,
            child_layout,
            cursor,
            renderer,
            shell,
            viewport,
        );

        if over_card
            && !shell.is_event_captured()
            && matches!(
                event,
                Event::Mouse(
                    iced::mouse::Event::ButtonPressed(_)
                        | iced::mouse::Event::ButtonReleased(_)
                        | iced::mouse::Event::WheelScrolled { .. }
                )
            )
        {
            shell.capture_event();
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
        let Some((child_layout, child_tree)) = layout.iter(&tree.children).next() else {
            return mouse::Interaction::None;
        };
        if !cursor.is_over(child_layout.bounds()) {
            return mouse::Interaction::None;
        }
        let interaction =
            self.card
                .mouse_interaction(child_tree, child_layout, cursor, viewport, renderer);
        if interaction == mouse::Interaction::None {
            mouse::Interaction::Idle
        } else {
            interaction
        }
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
        if let Some((child_layout, child_tree)) = layout.iter(&tree.children).next()
            && child_layout.bounds().intersects(viewport)
        {
            self.card.draw(
                child_tree,
                renderer,
                theme,
                style,
                child_layout,
                cursor,
                viewport,
            );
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
    ) -> Vec<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        let Some((child_layout, child_tree)) = layout.iter_mut(&mut tree.children).next() else {
            return Vec::new();
        };
        self.card
            .overlay(child_tree, child_layout, renderer, viewport, translation, window)
    }
}

#[derive(Clone, Copy)]
enum ViewportBridgeMode {
    Record,
    Inject { vertical_padding: f32 },
}

struct PanelViewportBridge<'a, M> {
    child: Element<'a, M>,
    shared_height: std::sync::Arc<std::sync::atomic::AtomicU32>,
    mode: ViewportBridgeMode,
}

impl<M> iced::advanced::widget::Meta for PanelViewportBridge<'_, M> {}

impl<M> AdvancedWidget<M, iced::Theme, iced::Renderer> for PanelViewportBridge<'_, M> {
    fn size(&self) -> Size<Length> {
        match self.mode {
            ViewportBridgeMode::Record => Size::new(Length::Fill, Length::Fill),
            ViewportBridgeMode::Inject { .. } => self.child.size(),
        }
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.child));
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) {
        match self.mode {
            ViewportBridgeMode::Record => {
                self.shared_height.store(
                    limits.max.height.to_bits(),
                    std::sync::atomic::Ordering::Relaxed,
                );
                self.child.layout(&mut tree.children[0], renderer, limits);
            }
            ViewportBridgeMode::Inject { vertical_padding } => {
                let vh =
                    f32::from_bits(self.shared_height.load(std::sync::atomic::Ordering::Relaxed));
                let child_limits = if vh.is_finite() && vh > 0.0 {
                    layout::Limits::new(
                        limits.min,
                        Size::new(limits.max.width, (vh - vertical_padding).max(0.0)),
                    )
                } else {
                    *limits
                };
                self.child
                    .layout(&mut tree.children[0], renderer, &child_limits);
            }
        }
        tree.size = tree.children[0].size;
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
            if let Some((child_layout, child_tree)) = layout.iter_mut(&mut tree.children).next() {
                self.child
                    .operate(child_tree, child_layout, viewport, renderer, operation);
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        if let Some((child_layout, child_tree)) = layout.iter_mut(&mut tree.children).next() {
            self.child.update(
                child_tree,
                event,
                child_layout,
                cursor,
                renderer,
                shell,
                viewport,
            );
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
        let Some((child_layout, child_tree)) = layout.iter(&tree.children).next() else {
            return mouse::Interaction::None;
        };
        self.child
            .mouse_interaction(child_tree, child_layout, cursor, viewport, renderer)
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
        if let Some((child_layout, child_tree)) = layout.iter(&tree.children).next()
            && child_layout.bounds().intersects(viewport)
        {
            self.child.draw(
                child_tree,
                renderer,
                theme,
                style,
                child_layout,
                cursor,
                viewport,
            );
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
    ) -> Vec<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        let Some((child_layout, child_tree)) = layout.iter_mut(&mut tree.children).next() else {
            return Vec::new();
        };
        self.child
            .overlay(child_tree, child_layout, renderer, viewport, translation, window)
    }
}

fn wrap_panel_body_scroll<'a, M: 'a>(
    body: Element<'a, M>,
    smooth_wheel_scrolling: bool,
) -> Element<'a, M> {
    let shared_height =
        std::sync::Arc::new(std::sync::atomic::AtomicU32::new(f32::INFINITY.to_bits()));
    let injected = PanelViewportBridge {
        child: body,
        shared_height: shared_height.clone(),
        mode: ViewportBridgeMode::Inject {
            vertical_padding: 16.0,
        },
    }
    .boxed();
    let scroll_el = crate::scroll_ops::autoscroll_scrollable(
        scrollable(container(injected).width(Length::Fill).padding([8, 10]))
            .smooth_scroll(smooth_wheel_scrolling)
            .width(Length::Fill)
            .height(Length::Fill),
    );
    PanelViewportBridge {
        child: scroll_el,
        shared_height,
        mode: ViewportBridgeMode::Record,
    }
    .boxed()
}

/// Renders a docked floating panel overlay inside a [`BrowserShell`](crate::BrowserShell) window
/// with consistent header chrome (`⠿` drag handle, title, badges, optional `📌` Pin toggle,
/// `—`/`▢` Collapse toggle, `↗ Detach`, `✕` Close) and bottom-right `◢` resize grip.
pub fn view_docked_panel<'a, M: Clone + 'a>(
    state: &DockablePanelState,
    content: DockablePanelContent<'a, M>,
    allow_pin: bool,
    on_action: impl Fn(DockablePanelAction) -> M + 'a,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let eff_min_w = state.min_width.max(content.min_width).max(160.0);
    let eff_min_h = state.min_height.max(content.min_height).max(80.0);
    let mut effective_state = state.clone();
    effective_state.min_width = eff_min_w;
    effective_state.min_height = eff_min_h;
    effective_state.width = effective_state.width.max(eff_min_w);
    effective_state.height = effective_state.height.max(eff_min_h);

    let drag_handle_area: Element<'a, M> = mouse_area(
        container(
            row![
                text("⠿").size(13).color(p.text_muted),
                text(content.title)
                    .size(13)
                    .width(Length::Fill)
                    .wrapping(Wrapping::None)
                    .ellipsis(Ellipsis::End)
                    .color(p.text_primary),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([2, 4]),
    )
    .on_press(on_action(DockablePanelAction::StartDrag))
    .interaction(if effective_state.is_dragging() {
        iced::mouse::Interaction::Grabbing
    } else {
        iced::mouse::Interaction::Grab
    })
    .boxed();

    let mut controls_row = row![].spacing(4).align_y(Alignment::Center);
    for badge in content.header_badges {
        controls_row = controls_row.push(badge);
    }

    if allow_pin {
        let is_pinned = effective_state.pinned_tab_id.is_some();
        controls_row = controls_row.push(
            container(toolbar_toggle_button(
                if is_pinned { "● Pinned" } else { "○ Pin" },
                is_pinned,
                &p,
                on_action(DockablePanelAction::TogglePin),
            ))
            .width(Length::Fixed(80.0))
            .align_x(iced::alignment::Horizontal::Center)
            .boxed(),
        );
    }

    controls_row = controls_row.push(toolbar_button(
        if effective_state.is_collapsed {
            "▢"
        } else {
            "—"
        },
        &p,
        on_action(DockablePanelAction::ToggleCollapse),
    ));
    controls_row = controls_row.push(toolbar_button(
        "↗ Detach",
        &p,
        on_action(DockablePanelAction::ToggleDetach),
    ));
    controls_row = controls_row.push(toolbar_button(
        "✕",
        &p,
        on_action(DockablePanelAction::Close),
    ));

    let header_inner: Element<'a, M> = if effective_state.width < 340.0 {
        column![
            drag_handle_area,
            controls_row.wrap().vertical_spacing(4).boxed(),
        ]
        .spacing(4)
        .width(Length::Fill)
        .boxed()
    } else {
        row![drag_handle_area, controls_row.boxed()]
            .spacing(4)
            .align_y(Alignment::Center)
            .boxed()
    };
    let header_bar = container(header_inner)
    .padding([6, 10])
    .width(Length::Fill)
    .style(move |_theme| container::Style {
        background: Some(p.bg_card.into()),
        border: Border {
            color: p.border_color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    });

    let card: Element<'a, M> = if effective_state.is_collapsed {
        container(header_bar)
            .width(Length::Fixed(effective_state.width))
            .style(move |_theme| container::Style {
                background: Some(p.bg_surface.into()),
                border: Border {
                    color: p.accent,
                    width: 1.5,
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    } else {
        let body_scroll = wrap_panel_body_scroll(content.body, content.smooth_wheel_scrolling);

        let resize_grip: Element<'a, M> = mouse_area(
            container(text("◢").size(11).color(p.text_muted)).padding([1, 4]),
        )
        .on_press(on_action(DockablePanelAction::StartResize))
        .interaction(iced::mouse::Interaction::ResizingDiagonallyDown)
        .boxed();

        let grip_overlay = container(resize_grip)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Bottom);

        container(
            stack![
                column![header_bar.boxed(), body_scroll]
                    .width(Length::Fill)
                    .height(Length::Fill),
                grip_overlay,
            ]
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::Fixed(effective_state.width))
        .height(Length::Fixed(effective_state.height))
        .style(move |_theme| container::Style {
            background: Some(p.bg_surface.into()),
            border: Border {
                color: p.accent,
                width: 1.5,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .boxed()
    };

    capture_focused_keyboard(FloatingPanelOverlay::new(card, effective_state).boxed())
}

/// Renders a detached panel filling its standalone native OS window with consistent header chrome
/// (title, badges, optional `📌` Pin toggle, `⬆ Top` always-on-top toggle, `↙ Dock`, `✕` Close).
pub fn view_detached_panel<'a, M: Clone + 'a>(
    state: &DockablePanelState,
    content: DockablePanelContent<'a, M>,
    allow_pin: bool,
    on_action: impl Fn(DockablePanelAction) -> M + 'a,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;

    let title_el = text(content.title)
        .size(13)
        .wrapping(Wrapping::None)
        .ellipsis(Ellipsis::End)
        .color(p.text_primary)
        .width(Length::Fill)
        .boxed();

    let mut controls_row = row![].spacing(4).align_y(Alignment::Center);

    for badge in content.header_badges {
        controls_row = controls_row.push(badge);
    }

    if allow_pin {
        let is_pinned = state.pinned_tab_id.is_some();
        controls_row = controls_row.push(
            container(toolbar_toggle_button(
                if is_pinned { "● Pinned" } else { "○ Pin" },
                is_pinned,
                &p,
                on_action(DockablePanelAction::TogglePin),
            ))
            .width(Length::Fixed(80.0))
            .align_x(iced::alignment::Horizontal::Center)
            .boxed(),
        );
    }

    controls_row = controls_row.push(toolbar_toggle_button(
        "⬆ Top",
        state.always_on_top,
        &p,
        on_action(DockablePanelAction::ToggleAlwaysOnTop),
    ));
    controls_row = controls_row.push(toolbar_button(
        "↙ Dock",
        &p,
        on_action(DockablePanelAction::ToggleDetach),
    ));
    controls_row = controls_row.push(toolbar_button(
        "✕",
        &p,
        on_action(DockablePanelAction::Close),
    ));

    let header_inner: Element<'a, M> = if state.width < 340.0 {
        column![
            title_el,
            controls_row.wrap().vertical_spacing(4).boxed(),
        ]
        .spacing(4)
        .width(Length::Fill)
        .boxed()
    } else {
        row![title_el, controls_row.boxed()]
            .spacing(4)
            .align_y(Alignment::Center)
            .boxed()
    };
    let header_bar = container(header_inner)
    .padding([6, 10])
    .width(Length::Fill)
    .style(move |_theme| container::Style {
        background: Some(p.bg_card.into()),
        border: Border {
            color: p.border_color,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    });

    let body_scroll = wrap_panel_body_scroll(content.body, content.smooth_wheel_scrolling);

    let root = container(
        column![header_bar.boxed(), body_scroll]
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_theme| container::Style {
        background: Some(p.bg_surface.into()),
        ..Default::default()
    })
    .boxed();

    capture_focused_keyboard(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;
    use iced::advanced::renderer::Headless;
    use iced::widget::Space;

    #[test]
    fn test_dockable_panel_id_prefs_key_roundtrip() {
        let id = DockablePanelId::new("chan", "quick_reply");
        assert_eq!(id.prefs_key(), "chan:quick_reply");
        assert_eq!(
            DockablePanelId::from_prefs_key("chan:quick_reply"),
            Some(id)
        );
        assert_eq!(DockablePanelId::from_prefs_key("invalid"), None);
    }

    #[test]
    fn test_resolved_position_defaults_bottom_right_and_clamps_dynamic_height_growth() {
        let mut state = DockablePanelState::new(400.0, 300.0, 280.0, 180.0);
        // Default bottom-right anchor when position is None: (1280 - 400 - 20, 800 - 300 - 20)
        let default_pt = state.resolved_position(1280.0, 800.0, 300.0);
        assert_eq!(default_pt, Point::new(860.0, 480.0));

        // User anchors panel near bottom at y = 520, then inner content dynamically expands to actual_h = 560:
        // max_y = 800 - 560 - 8 = 232 -> y shifts upward to 232 so bottom edge is 792 <= 800 - 8!
        state.position = Some(Point::new(860.0, 520.0));
        let expanded_pt = state.resolved_position(1280.0, 800.0, 560.0);
        assert_eq!(expanded_pt, Point::new(860.0, 232.0));
        assert!(expanded_pt.y + 560.0 <= 800.0 - 8.0);

        // Even if window shrinks smaller than panel, top-left clamps to 8.0 instead of going negative
        let tiny_pt = state.resolved_position(320.0, 250.0, 560.0);
        assert_eq!(tiny_pt, Point::new(8.0, 8.0));
    }

    #[test]
    fn test_drag_move_resize_and_auto_detach_past_window_edge() {
        let mut state = DockablePanelState::new(400.0, 300.0, 280.0, 180.0);
        state.is_open = true;

        // Start drag from default bottom-right (860, 480) with cursor at (900, 495)
        state.start_drag_at(Point::new(900.0, 495.0), 1280.0, 800.0);
        assert!(state.is_dragging());

        let moved = state.on_cursor_moved(Point::new(500.0, 215.0), 1280.0, 800.0);
        assert_eq!(moved, DockableDragOutcome::Moved(Point::new(460.0, 200.0)));
        assert_eq!(state.position, Some(Point::new(460.0, 200.0)));

        // Dragging past outer window edge triggers AutoDetach and ends pointer interaction
        let auto_det = state.on_cursor_moved(Point::new(-20.0, 215.0), 1280.0, 800.0);
        assert_eq!(auto_det, DockableDragOutcome::AutoDetach);
        assert!(!state.is_interacting());

        // Resize enforces min_width / min_height and window bounds
        state.start_resize_at(Point::new(860.0, 500.0));
        assert!(state.is_resizing());
        let shrunk = state.on_cursor_moved(Point::new(500.0, 200.0), 1280.0, 800.0);
        assert_eq!(
            shrunk,
            DockableDragOutcome::Resized {
                width: 280.0,
                height: 180.0,
            }
        );
        let grown = state.on_cursor_moved(Point::new(980.0, 620.0), 1280.0, 800.0);
        assert_eq!(
            grown,
            DockableDragOutcome::Resized {
                width: 520.0,
                height: 420.0,
            }
        );
        assert!(state.end_pointer_interaction());
    }

    #[test]
    fn test_pin_clearing_for_missing_and_private_tabs() {
        let mut state = DockablePanelState {
            is_open: true,
            ..Default::default()
        };
        state.toggle_pin(Some(42));
        assert_eq!(state.pinned_tab_id, Some(42));
        assert!(state.is_visible_on_tab(Some(42)));
        assert!(!state.is_visible_on_tab(Some(99)));

        let live: HashSet<TabId> = [1, 42, 99].into_iter().collect();
        assert!(!state.clear_if_pinned_to_missing(&live));
        assert_eq!(state.pinned_tab_id, Some(42));

        let priv_tabs: HashSet<TabId> = [42].into_iter().collect();
        assert!(state.clear_if_pinned_to_private(&priv_tabs));
        assert_eq!(state.pinned_tab_id, None);

        state.toggle_pin(Some(77));
        assert!(state.clear_if_pinned_to_missing(&live));
        assert_eq!(state.pinned_tab_id, None);
    }

    #[test]
    fn test_dockable_panel_id_workspace_vs_tab_scoped_share_prefs_key() {
        let ws = DockablePanelId::new("notes", "quick_note");
        assert!(!ws.is_tab_scoped());
        assert_eq!(ws.tab_id, None);
        assert_eq!(ws.prefs_key(), "notes:quick_note");

        let t1 = DockablePanelId::for_tab("chan", "quick_reply", 1);
        let t2 = DockablePanelId::for_tab("chan", "quick_reply", 2);
        assert!(t1.is_tab_scoped());
        assert!(t2.is_tab_scoped());
        assert_ne!(t1, t2);
        assert_eq!(t1.prefs_key(), "chan:quick_reply");
        assert_eq!(t2.prefs_key(), "chan:quick_reply");
    }

    #[tokio::test]
    async fn test_floating_panel_overlay_clamps_dynamic_layout_and_isolates_mouse_bounds() {
        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        let mut state = DockablePanelState::new(360.0, 260.0, 240.0, 160.0);
        state.is_open = true;
        state.position = Some(Point::new(500.0, 480.0));

        // FloatingPanelOverlay clamps dynamic inner card height (520px inside 700px window -> y = 172)
        let mut dyn_overlay: Element<'_, ()> = FloatingPanelOverlay::new(
            Space::new()
                .width(Length::Fill)
                .height(Length::Fixed(520.0))
                .boxed(),
            state.clone(),
        )
        .boxed();
        let mut dyn_tree = Tree::empty();
        dyn_tree.diff(&mut dyn_overlay);
        let limits = layout::Limits::new(Size::ZERO, Size::new(1000.0, 700.0));
        dyn_overlay.layout(&mut dyn_tree, &renderer, &limits);
        assert_eq!(dyn_tree.children[0].size, Size::new(360.0, 520.0));
        assert_eq!(dyn_tree.children[0].translation, Vector::new(500.0, 172.0));

        // Full docked panel chrome: outside card returns Interaction::None, inside returns active cursor
        state.position = Some(Point::new(500.0, 300.0));
        let mut elem = view_docked_panel(
            &state,
            DockablePanelContent::new("Quick Reply", text("Composer body").boxed()),
            true,
            |act| act,
            &DARK_PALETTE,
        );
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);
        let viewport = Rectangle::with_size(Size::new(1000.0, 700.0));
        let root_layout = Layout::new(tree.size);

        let out_interaction = elem.mouse_interaction(
            &tree,
            root_layout,
            mouse::Cursor::Available(Point::new(100.0, 100.0)),
            &viewport,
            &renderer,
        );
        assert_eq!(out_interaction, mouse::Interaction::None);

        let in_interaction = elem.mouse_interaction(
            &tree,
            root_layout,
            mouse::Cursor::Available(Point::new(550.0, 350.0)),
            &viewport,
            &renderer,
        );
        assert_ne!(in_interaction, mouse::Interaction::None);
    }
}
