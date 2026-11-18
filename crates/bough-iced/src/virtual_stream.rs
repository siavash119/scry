//! Keyed virtual flex column (`KeyedVirtualColumn`) with widget-tree recycling and offscreen
//! `CursorMoved`/`RedrawRequested` event culling, geometry-keyed `MeasuredLayoutCache`, and
//! composable `VirtualStreamController` with two-phase post-layout scroll stabilization.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use bough_core::{
    CardWidthMode, DEFAULT_CARD_MAX_WIDTH, StreamScrollTarget, VIRTUAL_STREAM_CARD_SPACING,
    VIRTUAL_STREAM_SENTINEL_START, VIRTUAL_STREAM_THRESHOLD, VirtualStream, VirtualStreamPlan,
    clamp_stream_item_key, compute_virtual_stream_plan_with_spacing,
};
use iced::advanced::widget::Id;
use iced::widget::operation::scrollable::{AbsoluteOffset, RelativeOffset, scroll_by, scroll_to, snap_to};
use iced::widget::{Space, scrollable};
use iced::{Alignment, Element, Length, Padding, Rectangle, Size, Task, Widget};

use crate::scroll_ops::{
    MaybeSend, ScrollAlignmentMode, WidgetPlacement, compute_placement_scroll_delta, find_bounds,
};
use crate::universal_card::{UniversalCardSpec, compute_universal_card_geometry};

/// Reserved `u64` key for the top virtualization spacer inside [`KeyedVirtualColumn`].
pub const TOP_SPACER_KEY: u64 = u64::MAX - 1;
/// Reserved `u64` key for the middle virtualization spacer inside [`KeyedVirtualColumn`].
pub const MIDDLE_SPACER_KEY: u64 = u64::MAX - 2;
/// Reserved `u64` key for the bottom virtualization spacer inside [`KeyedVirtualColumn`].
pub const BOTTOM_SPACER_KEY: u64 = u64::MAX - 3;
/// Reserved `u64` key for an empty-stream or loading placeholder inside [`KeyedVirtualColumn`].
pub const PLACEHOLDER_KEY: u64 = u64::MAX - 4;

const MAX_RECYCLED_WIDGET_TREES: usize = 256;

/// Computes a `u64` geometry cache key incorporating viewport width, optional viewport height,
/// font scale, [`CardWidthMode`], max card width, and caller-provided state hash.
pub fn compute_stream_geometry_key(
    viewport_width: f32,
    viewport_height: f32,
    font_scale: f32,
    width_mode: CardWidthMode,
    max_card_width: f32,
    state_hash: u64,
    include_viewport_height: bool,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (viewport_width.max(1.0).round() as u32).hash(&mut hasher);
    if include_viewport_height {
        (viewport_height.max(1.0).round() as u32).hash(&mut hasher);
    }
    ((font_scale.clamp(0.5, 3.0) * 100.0).round() as u32).hash(&mut hasher);
    width_mode.hash(&mut hasher);
    (max_card_width.max(0.0).round() as u32).hash(&mut hasher);
    state_hash.hash(&mut hasher);
    hasher.finish()
}

/// Exact laid-out card widths, heights, Y offsets, and total scrollable height populated during
/// [`KeyedVirtualColumn::layout`] and invalidated automatically when `geometry_key` changes.
#[derive(Debug, Default, Clone)]
pub struct MeasuredLayoutCache {
    pub geometry_key: u64,
    pub card_heights: HashMap<u64, f32>,
    pub card_widths: HashMap<u64, f32>,
    pub card_y_offsets: HashMap<u64, f32>,
    pub total_content_height: f32,
}

impl MeasuredLayoutCache {
    pub fn ensure_key(&mut self, expected_key: u64) {
        if self.geometry_key != expected_key {
            self.geometry_key = expected_key;
            self.card_heights.clear();
            self.card_widths.clear();
            self.card_y_offsets.clear();
            self.total_content_height = 0.0;
        }
    }

    pub fn get_dims(&self, expected_key: u64, item_key: u64) -> Option<(f32, f32)> {
        if self.geometry_key != expected_key {
            return None;
        }
        let h = *self.card_heights.get(&item_key)?;
        let w = self.card_widths.get(&item_key).copied().unwrap_or(0.0);
        Some((w, h))
    }

    pub fn get_height(&self, expected_key: u64, item_key: u64) -> Option<f32> {
        if self.geometry_key != expected_key {
            return None;
        }
        self.card_heights.get(&item_key).copied()
    }
}

#[derive(Default)]
struct KeyedVirtualColumnState {
    keys: Vec<u64>,
    cached_trees: HashMap<u64, iced::advanced::widget::Tree>,
    flex_cache: iced::advanced::layout::flex::Cache,
}

/// Vertical flex column widget that recycles child `Widget::Tree` subtrees across frames by `u64`
/// item key, records exact laid-out card dimensions into [`MeasuredLayoutCache`], and culls
/// `CursorMoved` and `RedrawRequested` events (plus `draw` and `mouse_interaction`) for offscreen
/// items outside the active viewport.
pub struct KeyedVirtualColumn<'a, Message> {
    keys: Vec<u64>,
    children: Vec<Element<'a, Message>>,
    spacing: f32,
    padding: Padding,
    measured_cache: Arc<RwLock<MeasuredLayoutCache>>,
    geometry_key: u64,
}

impl<'a, Message> KeyedVirtualColumn<'a, Message> {
    pub fn new(measured_cache: Arc<RwLock<MeasuredLayoutCache>>, geometry_key: u64) -> Self {
        Self {
            keys: Vec::new(),
            children: Vec::new(),
            spacing: VIRTUAL_STREAM_CARD_SPACING,
            padding: 16.0.into(),
            measured_cache,
            geometry_key,
        }
    }

    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing.max(0.0);
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    pub fn push(&mut self, key: u64, child: Element<'a, Message>) {
        self.keys.push(key);
        self.children.push(child);
    }

    pub fn into_element(self) -> Element<'a, Message>
    where
        Message: 'a,
    {
        self.boxed()
    }
}

impl<'a, Message> iced::advanced::widget::Meta for KeyedVirtualColumn<'a, Message> {}

impl<'a, Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for KeyedVirtualColumn<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<KeyedVirtualColumnState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(KeyedVirtualColumnState::default())
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        let state = tree.state.downcast_mut::<KeyedVirtualColumnState>();

        for (old_key, old_tree) in state.keys.drain(..).zip(tree.children.drain(..)) {
            state.cached_trees.insert(old_key, old_tree);
        }

        tree.children.reserve(self.children.len());
        state.keys.reserve(self.keys.len());

        for (&key, child) in self.keys.iter().zip(self.children.iter_mut()) {
            let mut child_tree = state
                .cached_trees
                .remove(&key)
                .unwrap_or_else(|| iced::advanced::widget::Tree::new(&*child));
            child_tree.diff(child);
            tree.children.push(child_tree);
            state.keys.push(key);
        }

        if state.cached_trees.len() > MAX_RECYCLED_WIDGET_TREES {
            state.cached_trees.clear();
        }
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Shrink,
        }
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        let state = tree.state.downcast_mut::<KeyedVirtualColumnState>();

        tree.size = iced::advanced::layout::flex::resolve(
            iced::advanced::layout::flex::Axis::Vertical,
            renderer,
            limits,
            Length::Fill,
            Length::Shrink,
            self.padding,
            self.spacing,
            Alignment::Start,
            &mut tree.children,
            &mut self.children,
            &mut state.flex_cache,
        );

        if let Ok(mut guard) = self.measured_cache.write() {
            guard.ensure_key(self.geometry_key);
            guard.total_content_height = tree.size.height;
            for (&key, child_tree) in self.keys.iter().zip(tree.children.iter()) {
                if key < VIRTUAL_STREAM_SENTINEL_START && child_tree.size.height > 0.0 {
                    guard.card_heights.insert(key, child_tree.size.height);
                    guard.card_widths.insert(key, child_tree.size.width);
                    guard.card_y_offsets.insert(key, child_tree.translation.y);
                }
            }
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
        operation.container(None, layout.bounds(), viewport);
        operation.traverse(&mut |operation| {
            self.children
                .iter_mut()
                .zip(layout.iter_mut(&mut tree.children))
                .for_each(|(child, (child_layout, child_state))| {
                    child.operate(child_state, child_layout, viewport, renderer, operation);
                });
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
        let cull_offscreen = matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
                | iced::Event::Window(iced::window::Event::RedrawRequested(_))
        );
        for (child, (child_layout, child_tree)) in self
            .children
            .iter_mut()
            .zip(layout.iter_mut(&mut tree.children))
        {
            if cull_offscreen && !child_layout.bounds().intersects(viewport) {
                continue;
            }
            child.update(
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
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.children
            .iter()
            .zip(layout.iter(&tree.children))
            .filter(|(_, (child_layout, _))| child_layout.bounds().intersects(viewport))
            .map(|(child, (child_layout, child_tree))| {
                child.mouse_interaction(child_tree, child_layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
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
        if layout.bounds().intersects(viewport) {
            for (child, (child_layout, child_tree)) in
                self.children.iter().zip(layout.iter(&tree.children))
            {
                if child_layout.bounds().intersects(viewport) {
                    child.draw(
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
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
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

/// Configuration for rendering a [`VirtualStreamController`] view pass.
#[derive(Debug, Clone)]
pub struct VirtualStreamConfig {
    pub scroller_id: Id,
    pub spacing: f32,
    pub padding: Padding,
    pub width_mode: CardWidthMode,
    pub max_card_width: f32,
    pub font_scale: f32,
    pub state_hash: u64,
    pub include_viewport_height_in_key: bool,
    pub unvirtualized: bool,
}

impl VirtualStreamConfig {
    pub fn new(scroller_id: impl Into<Id>) -> Self {
        Self {
            scroller_id: scroller_id.into(),
            spacing: VIRTUAL_STREAM_CARD_SPACING,
            padding: 16.0.into(),
            width_mode: CardWidthMode::Tight,
            max_card_width: DEFAULT_CARD_MAX_WIDTH as f32,
            font_scale: 1.0,
            state_hash: 0,
            include_viewport_height_in_key: false,
            unvirtualized: false,
        }
    }

    pub fn geometry_key(&self, viewport_width: f32, viewport_height: f32) -> u64 {
        compute_stream_geometry_key(
            viewport_width,
            viewport_height,
            self.font_scale,
            self.width_mode,
            self.max_card_width,
            self.state_hash,
            self.include_viewport_height_in_key,
        )
    }
}

/// Messages emitted by [`VirtualStreamController`] for scroll tracking, focus selection, and
/// two-phase post-layout bounds resolution.
#[derive(Debug, Clone)]
pub enum VirtualStreamMessage<SubKey = ()> {
    Scrolled(iced::widget::scrollable::Viewport),
    FocusItem {
        index: usize,
        sub_key: Option<SubKey>,
    },
    BoundsResolved {
        placement: Option<WidgetPlacement>,
        mode: ScrollAlignmentMode,
        clear_realign: bool,
    },
}

/// High-level state-change outcome returned by [`VirtualStreamController::update`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VirtualStreamOutcome<SubKey = ()> {
    None,
    FocusChanged {
        index: usize,
        sub_key: Option<SubKey>,
    },
}

/// Embeddable per-tab controller driving [`VirtualStream`], [`KeyedVirtualColumn`],
/// [`MeasuredLayoutCache`], and two-phase post-layout scroll stabilization.
#[derive(Debug)]
pub struct VirtualStreamController<SubKey = ()> {
    pub stream: VirtualStream<SubKey>,
    pub measured_cache: Arc<RwLock<MeasuredLayoutCache>>,
}

impl<SubKey> Default for VirtualStreamController<SubKey> {
    fn default() -> Self {
        Self::new()
    }
}

impl<SubKey: Clone> Clone for VirtualStreamController<SubKey> {
    fn clone(&self) -> Self {
        let cloned_cache = self
            .measured_cache
            .read()
            .ok()
            .map(|g| g.clone())
            .unwrap_or_default();
        Self {
            stream: self.stream.clone(),
            measured_cache: Arc::new(RwLock::new(cloned_cache)),
        }
    }
}

impl<SubKey> VirtualStreamController<SubKey> {
    pub fn new() -> Self {
        Self {
            stream: VirtualStream::new(),
            measured_cache: Arc::new(RwLock::new(MeasuredLayoutCache::default())),
        }
    }

    pub fn focused_idx(&self) -> usize {
        self.stream.focused_idx
    }

    /// Syncs `stream.content_height` from [`MeasuredLayoutCache`] when available.
    pub fn sync_content_height_from_cache(&mut self) {
        if let Ok(guard) = self.measured_cache.read()
            && guard.total_content_height > 0.0
        {
            self.stream.content_height = guard.total_content_height;
        }
    }

    /// Initiates a programmatic scroll/stabilization task toward `target` (Phase 1), setting
    /// `pending_scroll_realign` and `suppress_next_scroll_focus_clamp`.
    pub fn scroll_to_target<Message: MaybeSend + 'static>(
        &mut self,
        target: StreamScrollTarget<SubKey>,
        scroller_id: impl Into<Id>,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> Task<Message>
    where
        SubKey: Clone + MaybeSend + 'static,
    {
        let scroller = scroller_id.into();
        match target {
            StreamScrollTarget::SnapStart => {
                self.stream.scroll_y = 0.0;
                self.stream.pending_scroll_realign = None;
                self.stream.suppress_next_scroll_focus_clamp = true;
                scroll_to(
                    scroller,
                    AbsoluteOffset { x: 0.0, y: 0.0 },
                    iced::widget::operation::Animation::Instant,
                )
            }
            StreamScrollTarget::SnapEnd => {
                self.stream.scroll_y = self
                    .stream
                    .content_height
                    .max(self.stream.viewport_height)
                    .max(1_000_000.0);
                self.stream.pending_scroll_realign = None;
                self.stream.suppress_next_scroll_focus_clamp = true;
                snap_to(
                    scroller,
                    RelativeOffset::END,
                    iced::widget::operation::Animation::Instant,
                )
            }
            StreamScrollTarget::FocusStep {
                ref sub_key,
                index,
                is_down,
            } => {
                let card_id = resolve_card_id(index, sub_key.as_ref());
                self.stream.pending_scroll_realign = Some(target);
                self.stream.suppress_next_scroll_focus_clamp = true;
                let mode = ScrollAlignmentMode::FocusStep { is_down };
                iced::advanced::widget::operate(find_bounds(card_id)).map(move |placement| {
                    map_msg(VirtualStreamMessage::BoundsResolved {
                        placement,
                        mode,
                        clear_realign: false,
                    })
                })
            }
            StreamScrollTarget::AlignEdge {
                ref sub_key,
                index,
                align_top,
            } => {
                let card_id = resolve_card_id(index, sub_key.as_ref());
                self.stream.pending_scroll_realign = Some(target);
                self.stream.suppress_next_scroll_focus_clamp = true;
                let mode = ScrollAlignmentMode::AlignEdge { align_top };
                iced::advanced::widget::operate(find_bounds(card_id)).map(move |placement| {
                    map_msg(VirtualStreamMessage::BoundsResolved {
                        placement,
                        mode,
                        clear_realign: false,
                    })
                })
            }
        }
    }

    /// Jumps focus to `index` (`0..len`) and runs two-phase scroll stabilization.
    pub fn jump_to_index<Message: MaybeSend + 'static>(
        &mut self,
        index: usize,
        len: usize,
        align_top: bool,
        scroller_id: impl Into<Id>,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> Task<Message>
    where
        SubKey: Clone + MaybeSend + 'static,
    {
        if len == 0 {
            return Task::none();
        }
        let clamped = index.min(len - 1);
        self.stream.focused_idx = clamped;
        self.stream.sub_focus = None;
        self.scroll_to_target(
            StreamScrollTarget::AlignEdge {
                index: clamped,
                sub_key: None,
                align_top,
            },
            scroller_id,
            resolve_card_id,
            map_msg,
        )
    }

    /// Steps focus forward (`j` / `ArrowDown`) and initiates scroll stabilization into view.
    pub fn step_next<Message: MaybeSend + 'static>(
        &mut self,
        len: usize,
        sub_items: Option<&dyn Fn(usize) -> Vec<SubKey>>,
        scroller_id: impl Into<Id>,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> Task<Message>
    where
        SubKey: Clone + PartialEq + MaybeSend + 'static,
    {
        let Some(target) = self.stream.navigate_next(len, sub_items) else {
            return Task::none();
        };
        self.scroll_to_target(target, scroller_id, resolve_card_id, map_msg)
    }

    /// Steps focus backward (`k` / `ArrowUp`) and initiates scroll stabilization into view.
    pub fn step_prev<Message: MaybeSend + 'static>(
        &mut self,
        len: usize,
        sub_items: Option<&dyn Fn(usize) -> Vec<SubKey>>,
        scroller_id: impl Into<Id>,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> Task<Message>
    where
        SubKey: Clone + PartialEq + MaybeSend + 'static,
    {
        let Some(target) = self.stream.navigate_prev(len, sub_items) else {
            return Task::none();
        };
        self.scroll_to_target(target, scroller_id, resolve_card_id, map_msg)
    }

    /// Jumps focus to the top item (`g g` / `Home`) and snaps the scroller to `0.0`.
    pub fn jump_top<Message: MaybeSend + 'static>(
        &mut self,
        len: usize,
        scroller_id: impl Into<Id>,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> Task<Message>
    where
        SubKey: Clone + MaybeSend + 'static,
    {
        let Some(target) = self.stream.navigate_top(len) else {
            return Task::none();
        };
        self.scroll_to_target(target, scroller_id, resolve_card_id, map_msg)
    }

    /// Jumps focus to the bottom item (`G` / `End`) and snaps the scroller to the end.
    pub fn jump_bottom<Message: MaybeSend + 'static>(
        &mut self,
        len: usize,
        scroller_id: impl Into<Id>,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> Task<Message>
    where
        SubKey: Clone + MaybeSend + 'static,
    {
        let Some(target) = self.stream.navigate_bottom(len) else {
            return Task::none();
        };
        self.scroll_to_target(target, scroller_id, resolve_card_id, map_msg)
    }

    /// Steps focus to the next or previous index in `matching_indices` with wrap-around and
    /// scrolls the target item into view.
    pub fn step_search_match<Message: MaybeSend + 'static>(
        &mut self,
        matching_indices: &[usize],
        forward: bool,
        scroller_id: impl Into<Id>,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> Task<Message>
    where
        SubKey: Clone + MaybeSend + 'static,
    {
        let Some(target) = self.stream.step_search_match(matching_indices, forward) else {
            return Task::none();
        };
        self.scroll_to_target(target, scroller_id, resolve_card_id, map_msg)
    }

    /// Processes a [`VirtualStreamMessage`], handling deadband-filtered viewport scroll updates,
    /// symmetrical focus clamping, card click-focus, and Phase-1 / Phase-2 bounds stabilization.
    #[allow(clippy::too_many_arguments)]
    pub fn update<Message: MaybeSend + 'static>(
        &mut self,
        msg: VirtualStreamMessage<SubKey>,
        scroller_id: impl Into<Id>,
        est_heights: &[f32],
        card_spacing: f32,
        vertical_padding: f32,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> (VirtualStreamOutcome<SubKey>, Task<Message>)
    where
        SubKey: Clone + PartialEq + MaybeSend + 'static,
    {
        let scroller = scroller_id.into();
        match msg {
            VirtualStreamMessage::FocusItem { index, sub_key } => {
                let changed = self.stream.set_focus(index, sub_key.clone());
                let out = if changed {
                    VirtualStreamOutcome::FocusChanged { index, sub_key }
                } else {
                    VirtualStreamOutcome::None
                };
                (out, Task::none())
            }
            VirtualStreamMessage::Scrolled(vp) => {
                let prev_focus = self.stream.focused_idx;
                let scroll_out = self.stream.on_scrolled(
                    vp.absolute_offset().y,
                    vp.bounds.y,
                    vp.bounds.width,
                    vp.bounds.height,
                    vp.content.height,
                    est_heights,
                    card_spacing,
                    vertical_padding,
                );
                if !scroll_out.accepted {
                    return (VirtualStreamOutcome::None, Task::none());
                }
                let out = if scroll_out.focus_clamped && self.stream.focused_idx != prev_focus {
                    VirtualStreamOutcome::FocusChanged {
                        index: self.stream.focused_idx,
                        sub_key: self.stream.sub_focus.clone(),
                    }
                } else {
                    VirtualStreamOutcome::None
                };
                let task = match scroll_out.realign_target {
                    Some(StreamScrollTarget::FocusStep {
                        index,
                        sub_key,
                        is_down,
                    }) => {
                        let card_id = resolve_card_id(index, sub_key.as_ref());
                        let mode = ScrollAlignmentMode::FocusStep { is_down };
                        iced::advanced::widget::operate(find_bounds(card_id)).map(
                            move |placement| {
                                map_msg(VirtualStreamMessage::BoundsResolved {
                                    placement,
                                    mode,
                                    clear_realign: true,
                                })
                            },
                        )
                    }
                    Some(StreamScrollTarget::AlignEdge {
                        index,
                        sub_key,
                        align_top,
                    }) => {
                        let card_id = resolve_card_id(index, sub_key.as_ref());
                        let mode = ScrollAlignmentMode::AlignEdge { align_top };
                        iced::advanced::widget::operate(find_bounds(card_id)).map(
                            move |placement| {
                                map_msg(VirtualStreamMessage::BoundsResolved {
                                    placement,
                                    mode,
                                    clear_realign: true,
                                })
                            },
                        )
                    }
                    _ => Task::none(),
                };
                (out, task)
            }
            VirtualStreamMessage::BoundsResolved {
                placement,
                mode,
                clear_realign,
            } => {
                if let Some(placement) = placement
                    && let Some(delta) = compute_placement_scroll_delta(&placement, mode)
                {
                    self.sync_content_height_from_cache();
                    let max_scroll =
                        (self.stream.content_height - self.stream.viewport_height).max(0.0);
                    let base_y = if self.stream.content_height > 0.0
                        && self.stream.scroll_y >= self.stream.content_height
                    {
                        max_scroll
                    } else {
                        self.stream.scroll_y
                    };
                    self.stream.scroll_y = if max_scroll > 0.0 && delta > 0.0 {
                        (base_y + delta).clamp(0.0, max_scroll)
                    } else {
                        (base_y + delta).max(0.0)
                    };
                    if clear_realign {
                        self.stream.pending_scroll_realign = None;
                    }
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    return (
                        VirtualStreamOutcome::None,
                        scroll_by(
                            scroller,
                            AbsoluteOffset { x: 0.0, y: delta },
                            iced::widget::operation::Animation::Instant,
                        ),
                    );
                }
                self.stream.pending_scroll_realign = None;
                if clear_realign {
                    self.stream.suppress_next_scroll_focus_clamp = false;
                }
                (VirtualStreamOutcome::None, Task::none())
            }
        }
    }

    fn should_use_exact_shaping(
        index: usize,
        len: usize,
        focused_vis_idx: Option<usize>,
        scroll_y: f32,
        content_height: f32,
    ) -> bool {
        if len <= 220 || index + 48 >= len {
            return true;
        }
        if let Some(f) = focused_vis_idx
            && index.abs_diff(f) <= 64
        {
            return true;
        }
        let ratio = if content_height > 1.0 {
            (scroll_y / content_height).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let approx_scroll_idx = ((ratio * (len as f32)).round() as usize).min(len.saturating_sub(1));
        index.abs_diff(approx_scroll_idx) <= 64
    }

    /// Renders a virtualized stream of arbitrary custom Iced elements backed by [`KeyedVirtualColumn`],
    /// [`MeasuredLayoutCache`], and a caller-supplied `(u64_key, estimated_height)` closure.
    pub fn view_custom<'a, Message: 'a>(
        &self,
        len: usize,
        focused_vis_idx: Option<usize>,
        config: VirtualStreamConfig,
        estimate_item: impl Fn(usize, bool) -> (u64, f32),
        mut render_item: impl FnMut(usize) -> (u64, Element<'a, Message>),
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + 'a,
    ) -> Element<'a, Message>
    where
        SubKey: 'a,
    {
        let vp_w = self.stream.viewport_width.max(320.0);
        let vp_h = self.stream.viewport_height.max(240.0);
        let geometry_key = config.geometry_key(vp_w, vp_h);

        let mut est_heights = Vec::with_capacity(len);
        for i in 0..len {
            let exact = Self::should_use_exact_shaping(
                i,
                len,
                focused_vis_idx,
                self.stream.scroll_y,
                self.stream.content_height,
            );
            let (raw_key, fallback_h) = estimate_item(i, exact);
            let safe_key = clamp_stream_item_key(raw_key);
            let cached_h = self
                .measured_cache
                .read()
                .ok()
                .and_then(|g| g.get_height(geometry_key, safe_key));
            let h = cached_h.unwrap_or(fallback_h);
            est_heights.push(h.max(24.0));
        }

        let vplan = if config.unvirtualized || len <= VIRTUAL_STREAM_THRESHOLD {
            VirtualStreamPlan {
                top_spacer_px: 0.0,
                first_range: 0..len,
                middle_spacer_px: 0.0,
                second_range: None,
                bottom_spacer_px: 0.0,
            }
        } else {
            let eff_scroll = self.stream.effective_plan_scroll_y();
            let initial_plan = compute_virtual_stream_plan_with_spacing(
                &est_heights,
                eff_scroll,
                vp_h,
                focused_vis_idx,
                config.spacing,
            );
            let mut refined = false;
            for vis_i in initial_plan.mounted_indices() {
                let (raw_key, exact_h) = estimate_item(vis_i, true);
                let safe_key = clamp_stream_item_key(raw_key);
                let resolved_h = self
                    .measured_cache
                    .read()
                    .ok()
                    .and_then(|g| g.get_height(geometry_key, safe_key))
                    .unwrap_or(exact_h)
                    .max(24.0);
                if (est_heights[vis_i] - resolved_h).abs() >= 0.5 {
                    est_heights[vis_i] = resolved_h;
                    refined = true;
                }
            }
            if refined {
                compute_virtual_stream_plan_with_spacing(
                    &est_heights,
                    eff_scroll,
                    vp_h,
                    focused_vis_idx,
                    config.spacing,
                )
            } else {
                initial_plan
            }
        };

        let mut col = KeyedVirtualColumn::new(Arc::clone(&self.measured_cache), geometry_key)
            .spacing(config.spacing)
            .padding(config.padding);

        if vplan.top_spacer_px > 0.0 {
            col.push(
                TOP_SPACER_KEY,
                Space::new()
                    .width(Length::Fill)
                    .height(Length::Fixed(vplan.top_spacer_px))
                    .boxed(),
            );
        }
        for idx in vplan.first_range.clone() {
            let (raw_key, el) = render_item(idx);
            col.push(clamp_stream_item_key(raw_key), el);
        }
        if let Some(second_range) = vplan.second_range {
            if vplan.middle_spacer_px > 0.0 {
                col.push(
                    MIDDLE_SPACER_KEY,
                    Space::new()
                        .width(Length::Fill)
                        .height(Length::Fixed(vplan.middle_spacer_px))
                        .boxed(),
                );
            }
            for idx in second_range {
                let (raw_key, el) = render_item(idx);
                col.push(clamp_stream_item_key(raw_key), el);
            }
        }
        if vplan.bottom_spacer_px > 0.0 {
            col.push(
                BOTTOM_SPACER_KEY,
                Space::new()
                    .width(Length::Fill)
                    .height(Length::Fixed(vplan.bottom_spacer_px))
                    .boxed(),
            );
        }

        if config.unvirtualized {
            return col.into_element();
        }

        let prev_scroll_y = self.stream.scroll_y;
        let prev_vp_h = self.stream.viewport_height;
        let prev_vp_w = self.stream.viewport_width;
        let prev_ch = self.stream.content_height;
        let has_realign = self.stream.pending_scroll_realign.is_some();

        scrollable(col.into_element())
            .id(config.scroller_id)
            .auto_scroll(true)
            .on_scroll(move |scroll| {
                let vp = scroll.viewport;
                let new_y = vp.absolute_offset().y;
                if scroll.origin.is_none()
                    || has_realign
                    || (prev_scroll_y - new_y).abs() >= 0.5
                    || (prev_vp_h - vp.bounds.height).abs() >= 0.5
                    || (prev_vp_w - vp.bounds.width).abs() >= 0.5
                    || (prev_ch - vp.content.height).abs() >= 1.0
                {
                    Some(map_msg(VirtualStreamMessage::Scrolled(vp)))
                } else {
                    None
                }
            })
            .height(Length::Fill)
            .boxed()
    }

    /// Renders a virtualized stream of [`crate::universal_card::UniversalCard`]s, automatically
    /// computing card widths (`Tight`, `Fixed`, `Expand`) and unmeasured virtualization heights
    /// from each item's [`UniversalCardSpec`].
    pub fn view_cards<'a, 's, Message: 'a>(
        &self,
        len: usize,
        focused_vis_idx: Option<usize>,
        config: VirtualStreamConfig,
        spec_for_item: impl Fn(usize) -> (u64, UniversalCardSpec<'s>),
        mut render_card: impl FnMut(usize, Length, f32) -> (u64, Element<'a, Message>),
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + 'a,
    ) -> Element<'a, Message>
    where
        SubKey: 'a,
    {
        let vp_w = self.stream.viewport_width.max(320.0);
        let vp_h = self.stream.viewport_height.max(240.0);
        let h_stream_pad = (config.padding.left + config.padding.right).max(0.0);
        let width_mode = config.width_mode;
        let max_card_width = config.max_card_width;
        let geometry_key = config.geometry_key(vp_w, vp_h);

        self.view_custom(
            len,
            focused_vis_idx,
            config,
            |idx, exact| {
                let (raw_key, spec) = spec_for_item(idx);
                let safe_key = clamp_stream_item_key(raw_key);
                if let Ok(guard) = self.measured_cache.read()
                    && let Some((_, cached_h)) = guard.get_dims(geometry_key, safe_key)
                {
                    return (safe_key, cached_h);
                }
                let (_, outer_w, outer_h) = compute_universal_card_geometry(
                    &spec,
                    width_mode,
                    max_card_width,
                    vp_w,
                    vp_h,
                    h_stream_pad,
                    exact,
                );
                if exact && let Ok(mut guard) = self.measured_cache.write() {
                    guard.ensure_key(geometry_key);
                    guard.card_widths.entry(safe_key).or_insert(outer_w);
                    guard.card_heights.entry(safe_key).or_insert(outer_h);
                }
                (safe_key, outer_h)
            },
            |idx| {
                let (raw_key, spec) = spec_for_item(idx);
                let safe_key = clamp_stream_item_key(raw_key);
                let cached_w = self
                    .measured_cache
                    .read()
                    .ok()
                    .and_then(|g| g.get_dims(geometry_key, safe_key).map(|(w, _)| w))
                    .filter(|&w| w > 0.0);
                let (width_len, outer_w) = match width_mode {
                    CardWidthMode::Expand => (
                        Length::Fill,
                        (vp_w - h_stream_pad).max(200.0),
                    ),
                    CardWidthMode::Fixed => {
                        let avail = (vp_w - h_stream_pad).max(200.0);
                        let fw = if max_card_width > 0.0 {
                            avail.min(max_card_width.max(220.0))
                        } else {
                            avail
                        };
                        (Length::Fixed(fw), fw)
                    }
                    CardWidthMode::Tight => {
                        if let Some(w) = cached_w {
                            (Length::Fixed(w), w)
                        } else {
                            let (len_v, w, _) = compute_universal_card_geometry(
                                &spec,
                                width_mode,
                                max_card_width,
                                vp_w,
                                vp_h,
                                h_stream_pad,
                                true,
                            );
                            (len_v, w)
                        }
                    }
                };
                render_card(idx, width_len, outer_w)
            },
            map_msg,
        )
    }
}
