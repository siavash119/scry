//! Keyed virtual flex column (`KeyedVirtualColumn`) with widget-tree recycling and offscreen
//! `CursorMoved`/`RedrawRequested` event culling, geometry-keyed `MeasuredLayoutCache`, and
//! composable `VirtualStreamController` with two-phase post-layout scroll stabilization.

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use scry_core::{
    CardWidthMode, DEFAULT_CARD_MAX_WIDTH, MediaExpansionMode, StreamPostLayoutCheck,
    StreamScrollTarget, VIRTUAL_STREAM_CARD_SPACING, VIRTUAL_STREAM_SENTINEL_START,
    VIRTUAL_STREAM_THRESHOLD, VirtualStream, VirtualStreamPlan, clamp_stream_item_key,
    compute_virtual_stream_plan_with_spacing,
};
use iced::advanced::widget::Id;
use iced::widget::operation::scrollable::{
    AbsoluteOffset, RelativeOffset, scroll_by, scroll_to, snap_to,
};
use iced::widget::{Space, scrollable};
use iced::{Alignment, Element, Length, Padding, Rectangle, Size, Task, Widget};

use crate::media::stream_media_id;
use crate::scroll_ops::{
    ExpandedMediaPlacement, MaybeSend, ScrollAlignmentMode, WidgetPlacement,
    compute_expanded_media_scroll_delta, compute_placement_scroll_delta_with_options, find_bounds,
    find_expanded_media_bounds,
};
use crate::selectable_text::{
    BodyClickedToken, BodyInteractionOutcome, BodyLineHighlighter, HydratedBodyPool,
    SelectableBodyEvent, SelectableBodyStyle, build_selectable_body,
    build_unhydrated_body_fallback_highlighted, default_typed_url_highlighter,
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

pub use scry_core::compute_stream_geometry_key;

/// Exact laid-out card widths, heights, Y offsets, and total scrollable height populated during
/// [`KeyedVirtualColumn::layout`] and invalidated automatically when `geometry_key` changes.
#[derive(Debug, Default, Clone)]
pub struct MeasuredLayoutCache {
    pub geometry_key: u64,
    pub card_heights: HashMap<u64, f32>,
    pub card_widths: HashMap<u64, f32>,
    pub card_y_offsets: HashMap<u64, f32>,
    pub estimated_heights: HashMap<u64, f32>,
    pub total_content_height: f32,
    clear_gen: u64,
    invalidation_seq: u64,
    evicted_item_gens: HashMap<u64, u64>,
}

impl MeasuredLayoutCache {
    /// Clears all cached card dimensions and increments `clear_gen` so any mounted
    /// [`KeyedVirtualColumn`] discards its per-item laid-out reuse markers on the next pass.
    pub fn clear_items(&mut self) {
        self.card_heights.clear();
        self.card_widths.clear();
        self.card_y_offsets.clear();
        self.estimated_heights.clear();
        self.evicted_item_gens.clear();
        self.total_content_height = 0.0;
        self.clear_gen = self.clear_gen.wrapping_add(1);
    }

    /// Evicts a single item's cached width/height/offset in $O(1)$ and advances its per-item
    /// invalidation generation so [`KeyedVirtualColumn`] re-lays out that item even when
    /// `geometry_key`, viewport width, and child widget tags remain unchanged.
    pub fn evict_item(&mut self, item_key: u64) {
        let safe_key = clamp_stream_item_key(item_key);
        self.card_heights.remove(&safe_key);
        self.card_widths.remove(&safe_key);
        self.card_y_offsets.remove(&safe_key);
        self.estimated_heights.remove(&safe_key);
        if item_key != safe_key {
            self.card_heights.remove(&item_key);
            self.card_widths.remove(&item_key);
            self.card_y_offsets.remove(&item_key);
            self.estimated_heights.remove(&item_key);
        }
        self.invalidation_seq = self.invalidation_seq.wrapping_add(1);
        self.evicted_item_gens
            .insert(safe_key, self.invalidation_seq);
    }

    pub fn ensure_key(&mut self, expected_key: u64) {
        if self.geometry_key != expected_key {
            self.geometry_key = expected_key;
            self.clear_items();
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

    pub fn get_any_height(&self, expected_key: u64, item_key: u64) -> Option<f32> {
        if self.geometry_key != expected_key {
            return None;
        }
        self.card_heights
            .get(&item_key)
            .or_else(|| self.estimated_heights.get(&item_key))
            .copied()
    }
}

#[derive(Default)]
struct KeyedVirtualColumnState {
    cache_ptr: usize,
    keys: Vec<u64>,
    cached_trees: HashMap<u64, iced::advanced::widget::Tree>,
    laid_out_item_gens: HashMap<u64, u64>,
    seen_clear_gen: u64,
    laid_out_geom_key: u64,
    laid_out_max_w: f32,
    flex_cache: iced::advanced::layout::flex::Cache,
}

fn subtree_structure_hash(tree: &iced::advanced::widget::Tree) -> u64 {
    use std::hash::{Hash, Hasher};

    fn visit(
        node: &iced::advanced::widget::Tree,
        hasher: &mut std::collections::hash_map::DefaultHasher,
    ) {
        node.tag.hash(hasher);
        node.children.len().hash(hasher);
        (node.size == Size::ZERO).hash(hasher);
        for child in &node.children {
            visit(child, hasher);
        }
    }

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    visit(tree, &mut hasher);
    hasher.finish()
}

fn diff_child_tree<Message>(
    laid_out_item_gens: &mut HashMap<u64, u64>,
    key: u64,
    child_tree: &mut iced::advanced::widget::Tree,
    child: &mut Element<'_, Message>,
) {
    if child_tree.tag != iced::advanced::Widget::tag(&*child) {
        laid_out_item_gens.remove(&key);
    }
    let before_hash = laid_out_item_gens
        .contains_key(&key)
        .then(|| subtree_structure_hash(child_tree));
    child_tree.diff(child);
    if before_hash.is_some_and(|before| subtree_structure_hash(child_tree) != before) {
        laid_out_item_gens.remove(&key);
    }
}

fn subtree_has_valid_layout(tree: &iced::advanced::widget::Tree) -> bool {
    if (!tree.children.is_empty() || tree.tag != iced::advanced::widget::tree::Tag::stateless())
        && tree.size == Size::ZERO
    {
        return false;
    }
    if tree.tag
        == iced::advanced::widget::tree::Tag::of::<crate::collapsible::CollapsibleContainerTag>()
    {
        return tree.children.first().is_none_or(subtree_has_valid_layout)
            && tree
                .children
                .get(1)
                .filter(|btn| btn.size.height > 0.0)
                .is_none_or(subtree_has_valid_layout);
    }
    tree.children.iter().all(subtree_has_valid_layout)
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
    cache_item_layouts: bool,
    on_post_layout: Option<Message>,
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
            cache_item_layouts: false,
            on_post_layout: None,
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

    pub fn cache_item_layouts(mut self, enabled: bool) -> Self {
        self.cache_item_layouts = enabled;
        self
    }

    pub fn on_post_layout_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_post_layout = msg;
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
        let current_cache_ptr = Arc::as_ptr(&self.measured_cache) as usize;
        if state.cache_ptr != current_cache_ptr {
            // Switching tabs/views swaps the per-tab `MeasuredLayoutCache`. Purge all recycled
            // widget subtrees and layout generations immediately so `PrivateTab` subtrees never
            // linger in `cached_trees` across tabs and colliding `u64` keys never reuse stale sizes.
            state.cache_ptr = current_cache_ptr;
            state.cached_trees.clear();
            state.keys.clear();
            tree.children.clear();
            state.laid_out_item_gens.clear();
            state.seen_clear_gen = 0;
            state.laid_out_geom_key = 0;
            state.laid_out_max_w = 0.0;
        }

        if state.keys == self.keys && tree.children.len() == self.children.len() {
            for (&key, (child_tree, child)) in self
                .keys
                .iter()
                .zip(tree.children.iter_mut().zip(self.children.iter_mut()))
            {
                diff_child_tree(&mut state.laid_out_item_gens, key, child_tree, child);
            }
            return;
        }

        for (old_key, old_tree) in state.keys.drain(..).zip(tree.children.drain(..)) {
            state.cached_trees.insert(old_key, old_tree);
        }

        tree.children.reserve(self.children.len());
        state.keys.reserve(self.keys.len());

        for (&key, child) in self.keys.iter().zip(self.children.iter_mut()) {
            let mut child_tree = match state.cached_trees.remove(&key) {
                Some(existing) => existing,
                None => {
                    state.laid_out_item_gens.remove(&key);
                    iced::advanced::widget::Tree::new(&*child)
                }
            };
            diff_child_tree(&mut state.laid_out_item_gens, key, &mut child_tree, child);
            tree.children.push(child_tree);
            state.keys.push(key);
        }

        if state.cached_trees.len() > MAX_RECYCLED_WIDGET_TREES {
            state.cached_trees.clear();
            state.laid_out_item_gens.clear();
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

        let inner_limits = limits
            .width(Length::Fill)
            .height(Length::Shrink)
            .shrink(self.padding);
        let cross_dynamic = inner_limits.compression.width || inner_limits.infinite.width;
        let max_cross = inner_limits.max.width;

        if self.cache_item_layouts && !cross_dynamic && max_cross.is_finite() {
            let read_snapshot = match self.measured_cache.read() {
                Ok(guard) if guard.geometry_key == self.geometry_key => {
                    let c_gen = guard.clear_gen;
                    let item_gens: Vec<u64> = self
                        .keys
                        .iter()
                        .map(|&k| {
                            guard
                                .evicted_item_gens
                                .get(&clamp_stream_item_key(k))
                                .copied()
                                .unwrap_or(0)
                        })
                        .collect();
                    Some((c_gen, item_gens))
                }
                _ => None,
            };
            let (cache_clear_gen, current_item_gens) = match read_snapshot {
                Some(snapshot) => snapshot,
                None => match self.measured_cache.write() {
                    Ok(mut guard) => {
                        guard.ensure_key(self.geometry_key);
                        (guard.clear_gen, vec![0; self.keys.len()])
                    }
                    Err(_) => (0, vec![0; self.keys.len()]),
                },
            };

            if state.laid_out_geom_key != self.geometry_key
                || (state.laid_out_max_w - max_cross).abs() >= 0.5
                || state.seen_clear_gen != cache_clear_gen
            {
                state.laid_out_geom_key = self.geometry_key;
                state.laid_out_max_w = max_cross;
                state.seen_clear_gen = cache_clear_gen;
                state.laid_out_item_gens.clear();
            }

            let total_spacing = self.spacing * self.children.len().saturating_sub(1) as f32;
            let mut available = inner_limits.max.height - total_spacing;
            let main_compress = inner_limits.compression.height;
            let compression = Size::new(false, main_compress);
            let mut cross = 0.0f32;

            for (i, child) in self.children.iter_mut().enumerate() {
                let key = self.keys[i];
                let expected_gen = current_item_gens.get(i).copied().unwrap_or(0);
                let can_reuse = key < VIRTUAL_STREAM_SENTINEL_START
                    && state.laid_out_item_gens.get(&key) == Some(&expected_gen)
                    && tree.children[i].size.height > 0.0
                    && subtree_has_valid_layout(&tree.children[i]);

                if !can_reuse {
                    let child_limits = iced::advanced::layout::Limits::with_flags(
                        Size::ZERO,
                        Size::new(max_cross, available),
                        compression,
                        inner_limits.infinite,
                    );
                    child.layout(&mut tree.children[i], renderer, &child_limits);
                    if key < VIRTUAL_STREAM_SENTINEL_START && tree.children[i].size.height > 0.0 {
                        state.laid_out_item_gens.insert(key, expected_gen);
                    }
                }

                let sz = tree.children[i].size;
                available -= sz.height;
                cross = cross.max(sz.width);
            }

            let resolved_cross = inner_limits.resolve_width(Length::Fill, cross);
            let mut main_y = self.padding.top;
            for (i, child_tree) in tree.children.iter_mut().enumerate() {
                if i > 0 {
                    main_y += self.spacing;
                }
                child_tree.translation = iced::Vector::new(self.padding.left, main_y);
                main_y += child_tree.size.height;
            }
            let resolved_main =
                inner_limits.resolve_height(Length::Shrink, main_y - self.padding.top);
            tree.size = Size::new(resolved_cross, resolved_main).expand(self.padding);
        } else {
            state.laid_out_item_gens.clear();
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
        }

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
        let is_redraw = matches!(
            event,
            iced::Event::Window(iced::window::Event::RedrawRequested(_))
        );
        if is_redraw && let Some(msg) = self.on_post_layout.take() {
            shell.publish(msg);
        }
        let cull_offscreen = is_redraw
            || matches!(
                event,
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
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
    pub cache_item_layouts: bool,
    pub unvirtualized: bool,
    pub focused_vis_idx: Option<usize>,
    pub autoscroll_scope_key: u64,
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
            cache_item_layouts: false,
            unvirtualized: false,
            focused_vis_idx: None,
            autoscroll_scope_key: 0,
        }
    }

    pub fn focused(mut self, focused_vis_idx: Option<usize>) -> Self {
        self.focused_vis_idx = focused_vis_idx;
        self
    }

    pub fn with_autoscroll_scope_key(mut self, scope_key: u64) -> Self {
        self.autoscroll_scope_key = scope_key;
        self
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

/// Borrowed callback resolving the widget [`Id`] of a card or body at `(index, sub_key)`.
pub type StreamCardIdFn<'a, SubKey> = &'a dyn Fn(usize, Option<&SubKey>) -> Id;

/// Borrowed callback resolving the widget [`Id`] of an inline media block at `(index, item_key, sub_key)`.
pub type StreamMediaIdFn<'a, SubKey> = &'a dyn Fn(usize, u64, Option<&SubKey>) -> Id;

/// Layout and widget-ID resolution parameters for [`VirtualStreamController::update`].
pub struct VirtualStreamUpdateParams<'a, SubKey> {
    pub scroller_id: Id,
    pub est_heights: &'a [f32],
    pub card_spacing: f32,
    pub vertical_padding: f32,
    pub resolve_card_id: StreamCardIdFn<'a, SubKey>,
    pub resolve_body_id: Option<StreamCardIdFn<'a, SubKey>>,
    pub resolve_media_id: Option<StreamMediaIdFn<'a, SubKey>>,
}

impl<'a, SubKey> VirtualStreamUpdateParams<'a, SubKey> {
    pub fn new(
        scroller_id: impl Into<Id>,
        est_heights: &'a [f32],
        resolve_card_id: StreamCardIdFn<'a, SubKey>,
    ) -> Self {
        Self {
            scroller_id: scroller_id.into(),
            est_heights,
            card_spacing: VIRTUAL_STREAM_CARD_SPACING,
            vertical_padding: 16.0,
            resolve_card_id,
            resolve_body_id: None,
            resolve_media_id: None,
        }
    }

    pub fn card_spacing(mut self, spacing: f32) -> Self {
        self.card_spacing = spacing;
        self
    }

    pub fn vertical_padding(mut self, padding: f32) -> Self {
        self.vertical_padding = padding;
        self
    }

    pub fn with_body_id(mut self, resolve_body_id: StreamCardIdFn<'a, SubKey>) -> Self {
        self.resolve_body_id = Some(resolve_body_id);
        self
    }

    pub fn with_media_id(mut self, resolve_media_id: StreamMediaIdFn<'a, SubKey>) -> Self {
        self.resolve_media_id = Some(resolve_media_id);
        self
    }
}

/// Request parameters for [`mount_virtual_stream_slice`].
pub struct VirtualSliceMountSpec<'a, SubKey> {
    pub stream: &'a VirtualStream<SubKey>,
    pub cache: &'a RwLock<MeasuredLayoutCache>,
    pub geometry_key: u64,
    pub len: usize,
    pub focused_vis_idx: Option<usize>,
    pub spacing: f32,
    pub unvirtualized: bool,
    pub skip_premeasure_below_threshold: bool,
    pub viewport_height_override: Option<f32>,
}

/// Pushes `TOP_SPACER_KEY`, `first_range` items, `MIDDLE_SPACER_KEY`, `second_range` items, and
/// `BOTTOM_SPACER_KEY` from `vplan` onto `col`.
pub fn push_virtual_plan_items<'a, Message: 'a>(
    col: &mut KeyedVirtualColumn<'a, Message>,
    vplan: &VirtualStreamPlan,
    mut render_item: impl FnMut(usize) -> (u64, Element<'a, Message>),
) {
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
    if let Some(ref second_range) = vplan.second_range {
        if vplan.middle_spacer_px > 0.0 {
            col.push(
                MIDDLE_SPACER_KEY,
                Space::new()
                    .width(Length::Fill)
                    .height(Length::Fixed(vplan.middle_spacer_px))
                    .boxed(),
            );
        }
        for idx in second_range.clone() {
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
}

/// Configuration for rendering a multi-column `VirtualGrid` backed by
/// [`scry_core::UniformGridLayout`], [`KeyedVirtualColumn`], [`StreamScrollFilter`], and
/// [`crate::scroll_ops::autoscroll_scrollable`].
pub struct VirtualGridSpec<'s, 'a, Message, SubKey = ()> {
    pub layout: &'s scry_core::UniformGridLayout,
    pub stream: &'s VirtualStream<SubKey>,
    pub cache: &'s Arc<RwLock<MeasuredLayoutCache>>,
    pub geometry_key: u64,
    pub scroller_id: iced::widget::Id,
    pub autoscroll_scope_key: u64,
    pub viewport_height: f32,
    pub overscan_px: f32,
    pub padding: f32,
    pub focused_item_idx: Option<usize>,
    pub unvirtualized_row_threshold: usize,
    /// When `true`, `KeyedVirtualColumn` caches laid-out row `Node` trees keyed by `(row_key, geometry_key)`.
    /// Callers MUST include every field that can alter widget layout, shaped text, or media readiness
    /// (thumbnail presence/identity, decoded dimensions, text content, badges, focus/selection) in
    /// `item_state_bits` or `geometry_key`, because `diff_child_tree` cannot detect stateless-to-stateless
    /// swaps (`Svg`↔`Image`) or same-tag `Text` string updates.
    pub cache_row_layouts: bool,
    pub center_rows: bool,
    pub smooth_wheel_scrolling: bool,
    pub header: Option<Element<'a, Message>>,
    pub footer: Option<Element<'a, Message>>,
}

/// Computes a row-level [`VirtualStreamPlan`] directly from [`scry_core::UniformGridLayout`],
/// mounting only the rows intersecting `[scroll_y - overscan_px, scroll_y + viewport_height + overscan_px]`
/// (plus the row containing `focused_item_idx` when outside the visible window).
pub fn compute_virtual_grid_plan(
    layout: &scry_core::UniformGridLayout,
    scroll_y: f32,
    viewport_height: f32,
    overscan_px: f32,
    focused_item_idx: Option<usize>,
    unvirtualized_row_threshold: usize,
) -> VirtualStreamPlan {
    let row_count = layout.row_count();
    if row_count == 0 {
        return VirtualStreamPlan {
            top_spacer_px: 0.0,
            first_range: 0..0,
            middle_spacer_px: 0.0,
            second_range: None,
            bottom_spacer_px: 0.0,
        };
    }
    if row_count <= unvirtualized_row_threshold {
        return VirtualStreamPlan {
            top_spacer_px: 0.0,
            first_range: 0..row_count,
            middle_spacer_px: 0.0,
            second_range: None,
            bottom_spacer_px: 0.0,
        };
    }

    let vp_h = viewport_height.max(240.0);
    let max_scroll = (layout.total_height - vp_h).max(0.0);
    let clamped_scroll = scroll_y.clamp(0.0, max_scroll);
    let vis = layout.visible_row_range(clamped_scroll, clamped_scroll + vp_h, overscan_px);
    let v_start = vis.start.min(row_count);
    let v_end = vis.end.clamp(v_start.min(row_count), row_count);

    let v_gap = layout.v_gap.max(0.0);
    let spacer_px = |a: usize, b: usize| -> f32 {
        if b > a && a < row_count {
            let start_y = layout.row_y.get(a).copied().unwrap_or(0.0);
            let end_y = if b < row_count {
                layout.row_y.get(b).copied().unwrap_or(layout.total_height)
            } else {
                layout.total_height + v_gap
            };
            ((end_y - start_y) - v_gap).max(0.0)
        } else {
            0.0
        }
    };

    let cols = layout.cols.max(1);
    let focused_row = focused_item_idx
        .filter(|&i| i < layout.item_count)
        .map(|i| (i / cols).min(row_count.saturating_sub(1)));

    let Some(f_row) = focused_row else {
        return VirtualStreamPlan {
            top_spacer_px: spacer_px(0, v_start),
            first_range: v_start..v_end,
            middle_spacer_px: 0.0,
            second_range: None,
            bottom_spacer_px: spacer_px(v_end, row_count),
        };
    };

    if f_row + 1 >= v_start && f_row <= v_end {
        let u_start = v_start.min(f_row);
        let u_end = v_end.max(f_row + 1).min(row_count);
        VirtualStreamPlan {
            top_spacer_px: spacer_px(0, u_start),
            first_range: u_start..u_end,
            middle_spacer_px: 0.0,
            second_range: None,
            bottom_spacer_px: spacer_px(u_end, row_count),
        }
    } else {
        let f_range = f_row..(f_row + 1);
        let (r1, r2) = if v_start < f_row {
            (v_start..v_end, f_range)
        } else {
            (f_range, v_start..v_end)
        };
        VirtualStreamPlan {
            top_spacer_px: spacer_px(0, r1.start),
            first_range: r1.clone(),
            middle_spacer_px: spacer_px(r1.end, r2.start),
            second_range: Some(r2.clone()),
            bottom_spacer_px: spacer_px(r2.end, row_count),
        }
    }
}

/// Renders a virtualized multi-column uniform-width card grid (`VirtualGrid`) using
/// [`scry_core::UniformGridLayout`], [`KeyedVirtualColumn`], [`StreamScrollFilter`], and
/// [`crate::scroll_ops::autoscroll_scrollable`].
///
/// Only rows intersecting the active viewport (plus `overscan_px` and the focused row) are built
/// and laid out. Each row's cache key mixes every item's key in the row, `cols`, row index, and
/// per-item `item_state_bits` so focus, search-match, content, or media changes automatically
/// invalidate that row's cached layout when `cache_row_layouts` is enabled.
#[allow(clippy::too_many_arguments)]
pub fn view_virtual_grid<'s, 'a, Message: 'a, SubKey>(
    spec: VirtualGridSpec<'s, 'a, Message, SubKey>,
    item_key: impl Fn(usize) -> u64,
    item_state_bits: impl Fn(usize) -> u64,
    mut build_item: impl FnMut(usize) -> Element<'a, Message>,
    on_scroll: impl Fn(iced::widget::scrollable::Viewport) -> Message + 'a,
) -> Element<'a, Message> {
    let layout = spec.layout;
    if let Ok(mut guard) = spec.cache.write() {
        guard.ensure_key(spec.geometry_key);
    }

    let plan = compute_virtual_grid_plan(
        layout,
        spec.stream.effective_plan_scroll_y(),
        spec.viewport_height,
        spec.overscan_px,
        spec.focused_item_idx,
        spec.unvirtualized_row_threshold,
    );

    let has_wrapper = spec.header.is_some() || spec.footer.is_some();
    let mut col = KeyedVirtualColumn::new(Arc::clone(spec.cache), spec.geometry_key)
        .spacing(layout.v_gap)
        .padding(if has_wrapper { 0.0 } else { spec.padding })
        .cache_item_layouts(spec.cache_row_layouts);

    let cols = layout.cols.max(1);
    let h_gap = layout.h_gap;
    let center_rows = spec.center_rows;
    push_virtual_plan_items(&mut col, &plan, |row_i| {
        let range = layout.row_item_range(row_i);
        let mut row_key: u64 = ((cols as u64) << 48) ^ ((row_i as u64) << 32);
        for (offset, idx) in range.clone().enumerate() {
            let rot = ((offset * 11) % 64) as u32;
            let k = item_key(idx).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let bits = item_state_bits(idx);
            row_key ^= k.rotate_left(rot) ^ bits.rotate_left((rot + 17) % 64);
        }

        let mut row_cards: Vec<Element<'a, Message>> = Vec::with_capacity(range.len());
        for idx in range {
            row_cards.push(build_item(idx));
        }
        let row_widget = iced::widget::row(row_cards)
            .spacing(h_gap)
            .align_y(iced::Alignment::Start);
        let row_el: Element<'a, Message> = if center_rows {
            iced::widget::container(row_widget)
                .width(Length::Fill)
                .center_x(Length::Fill)
                .boxed()
        } else {
            row_widget.boxed()
        };
        (row_key, row_el)
    });

    let scroll_content: Element<'a, Message> = if has_wrapper {
        let mut stack_col = iced::widget::column![].spacing(12).width(Length::Fill);
        if let Some(header) = spec.header {
            stack_col = stack_col.push(header);
        }
        stack_col = stack_col.push(col.into_element());
        if let Some(footer) = spec.footer {
            stack_col = stack_col.push(footer);
        }
        iced::widget::container(stack_col)
            .padding(spec.padding)
            .width(Length::Fill)
            .boxed()
    } else {
        col.into_element()
    };

    let scroll_filter = StreamScrollFilter::from_stream(spec.stream);
    crate::scroll_ops::autoscroll_scrollable_keyed(
        spec.autoscroll_scope_key,
        iced::widget::scrollable(scroll_content)
            .id(spec.scroller_id)
            .smooth_scroll(spec.smooth_wheel_scrolling)
            .width(Length::Fill)
            .height(Length::Fill)
            .on_scroll(move |scroll| {
                should_emit_stream_scroll(scroll_filter, scroll).then(|| on_scroll(scroll.viewport))
            }),
    )
}

/// Snapshots [`MeasuredLayoutCache`] under a short read lock, computes and refines the active
/// [`VirtualStreamPlan`] with exact heights for mounted items, writes newly computed estimates back
/// to the cache before widget construction, and mounts top/middle/bottom spacers plus visible items
/// onto `col`.
pub fn mount_virtual_stream_slice<'a, Message: 'a, SubKey>(
    col: &mut KeyedVirtualColumn<'a, Message>,
    spec: VirtualSliceMountSpec<'_, SubKey>,
    key_for_item: impl Fn(usize) -> u64,
    mut measure_item: impl FnMut(usize, bool) -> (f32, f32),
    mut render_item: impl FnMut(usize, Option<(f32, f32)>) -> Element<'a, Message>,
) -> VirtualStreamPlan {
    let len = spec.len;
    let safe_keys: Vec<u64> = (0..len)
        .map(|i| clamp_stream_item_key(key_for_item(i)))
        .collect();
    let mut cached_exact: Vec<Option<(f32, f32)>> = vec![None; len];
    let mut cached_est: Vec<Option<f32>> = vec![None; len];
    {
        if let Ok(guard) = spec.cache.read()
            && guard.geometry_key == spec.geometry_key
        {
            for (i, &sk) in safe_keys.iter().enumerate() {
                if let Some(&h) = guard.card_heights.get(&sk) {
                    let w = guard.card_widths.get(&sk).copied().unwrap_or(0.0);
                    cached_exact[i] = Some((w, h));
                } else if let Some(&eh) = guard.estimated_heights.get(&sk) {
                    cached_est[i] = Some(eh);
                }
            }
        }
    }

    if spec.skip_premeasure_below_threshold
        && (spec.unvirtualized || len <= VIRTUAL_STREAM_THRESHOLD)
    {
        let vplan = VirtualStreamPlan {
            top_spacer_px: 0.0,
            first_range: 0..len,
            middle_spacer_px: 0.0,
            second_range: None,
            bottom_spacer_px: 0.0,
        };
        push_virtual_plan_items(col, &vplan, |idx| {
            (safe_keys[idx], render_item(idx, cached_exact[idx]))
        });
        return vplan;
    }

    let vp_h = spec
        .viewport_height_override
        .filter(|&h| h > 0.0)
        .unwrap_or(spec.stream.viewport_height)
        .max(240.0);
    let mut est_heights = Vec::with_capacity(len);
    let mut new_exact: Vec<(u64, f32, f32)> = Vec::with_capacity(256.min(len));
    let mut new_est: Vec<(u64, f32)> = Vec::with_capacity(len);

    let is_unvirtualized = spec.unvirtualized || len <= VIRTUAL_STREAM_THRESHOLD;
    for i in 0..len {
        if let Some((_, h)) = cached_exact[i] {
            est_heights.push(h.max(24.0));
            continue;
        }
        if !is_unvirtualized && let Some(eh) = cached_est[i] {
            est_heights.push(eh.max(24.0));
            continue;
        }
        let (outer_w, outer_h) = measure_item(i, is_unvirtualized);
        if is_unvirtualized {
            cached_exact[i] = Some((outer_w, outer_h));
            new_exact.push((safe_keys[i], outer_w, outer_h));
        } else {
            cached_est[i] = Some(outer_h);
            new_est.push((safe_keys[i], outer_h));
        }
        est_heights.push(outer_h.max(24.0));
    }

    let vplan = if is_unvirtualized {
        VirtualStreamPlan {
            top_spacer_px: 0.0,
            first_range: 0..len,
            middle_spacer_px: 0.0,
            second_range: None,
            bottom_spacer_px: 0.0,
        }
    } else {
        let total_est_h: f32 = est_heights.iter().copied().sum();
        let eff_scroll = spec
            .stream
            .effective_plan_scroll_y_for_total_height(total_est_h);
        let initial_plan = compute_virtual_stream_plan_with_spacing(
            &est_heights,
            eff_scroll,
            vp_h,
            spec.focused_vis_idx,
            spec.spacing,
        );
        let mut refined = false;
        for vis_i in initial_plan.mounted_indices() {
            if cached_exact[vis_i].is_some() {
                continue;
            }
            let (outer_w, exact_h) = measure_item(vis_i, true);
            cached_exact[vis_i] = Some((outer_w, exact_h));
            new_exact.push((safe_keys[vis_i], outer_w, exact_h));
            let resolved_h = exact_h.max(24.0);
            if (est_heights[vis_i] - resolved_h).abs() >= 0.5 {
                est_heights[vis_i] = resolved_h;
                refined = true;
            }
        }
        if refined {
            let next_plan = compute_virtual_stream_plan_with_spacing(
                &est_heights,
                eff_scroll,
                vp_h,
                spec.focused_vis_idx,
                spec.spacing,
            );
            for vis_i in next_plan.mounted_indices() {
                if cached_exact[vis_i].is_none() {
                    let (outer_w, exact_h) = measure_item(vis_i, true);
                    cached_exact[vis_i] = Some((outer_w, exact_h));
                    new_exact.push((safe_keys[vis_i], outer_w, exact_h));
                }
            }
            next_plan
        } else {
            initial_plan
        }
    };

    if (!new_exact.is_empty() || !new_est.is_empty())
        && let Ok(mut guard) = spec.cache.write()
    {
        guard.ensure_key(spec.geometry_key);
        for (sk, w, h) in new_exact {
            guard.card_widths.insert(sk, w);
            guard.card_heights.insert(sk, h);
        }
        for (sk, eh) in new_est {
            guard.estimated_heights.insert(sk, eh);
        }
    }

    push_virtual_plan_items(col, &vplan, |idx| {
        (safe_keys[idx], render_item(idx, cached_exact[idx]))
    });
    vplan
}

/// Messages emitted by [`VirtualStreamController`] for scroll tracking, focus selection,
/// inline media/body expansion toggles, and post-layout bounds resolution.
#[derive(Debug, Clone)]
pub enum VirtualStreamMessage<SubKey = ()> {
    Scrolled(iced::widget::scrollable::Viewport),
    FocusItem {
        index: usize,
        sub_key: Option<SubKey>,
    },
    Activate(usize),
    ToggleMedia {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
    },
    ToggleMediaZoom {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
    },
    ToggleBody {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
    },
    BodyEvent {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
        event: SelectableBodyEvent,
    },
    PostLayoutCheck,
    BoundsResolved {
        placement: Option<WidgetPlacement>,
        mode: ScrollAlignmentMode,
        clear_realign: bool,
    },
    ExpandedMediaBoundsResolved {
        placement: Option<ExpandedMediaPlacement>,
        is_expanded: bool,
        is_selected: bool,
    },
}

/// High-level state-change outcome returned by [`VirtualStreamController::update`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VirtualStreamOutcome<SubKey = (), T = String> {
    None,
    Activated(usize),
    FocusChanged {
        index: usize,
        sub_key: Option<SubKey>,
    },
    MediaToggled {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
        is_expanded: bool,
    },
    MediaZoomToggled {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
        mode: MediaExpansionMode,
    },
    BodyToggled {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
        is_expanded: bool,
    },
    LinkClicked(String),
    TokenClicked {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
        token: BodyClickedToken<T>,
        is_secondary: bool,
    },
}

/// Embeddable per-tab controller driving [`VirtualStream`], [`KeyedVirtualColumn`],
/// [`MeasuredLayoutCache`], window-hydrated [`HydratedBodyPool`] selectable body text, and
/// two-phase post-layout scroll stabilization.
pub struct VirtualStreamController<SubKey = (), T = String> {
    pub stream: VirtualStream<SubKey>,
    pub measured_cache: Arc<RwLock<MeasuredLayoutCache>>,
    pub body_pool: HydratedBodyPool<SubKey>,
    pub highlighter: Arc<dyn BodyLineHighlighter<T>>,
    pub smooth_wheel_scrolling: bool,
    pub smooth_keyboard_scrolling: bool,
    pub focus_scroll_alignment: scry_core::FocusScrollAlignment,
}

impl<SubKey: std::fmt::Debug, T> std::fmt::Debug for VirtualStreamController<SubKey, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirtualStreamController")
            .field("stream", &self.stream)
            .field("measured_cache", &self.measured_cache)
            .field("body_pool", &self.body_pool)
            .field("smooth_wheel_scrolling", &self.smooth_wheel_scrolling)
            .field("smooth_keyboard_scrolling", &self.smooth_keyboard_scrolling)
            .field("focus_scroll_alignment", &self.focus_scroll_alignment)
            .finish()
    }
}

impl<SubKey, T: 'static> Default for VirtualStreamController<SubKey, T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<SubKey: Clone, T> Clone for VirtualStreamController<SubKey, T> {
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
            body_pool: self.body_pool.clone(),
            highlighter: Arc::clone(&self.highlighter),
            smooth_wheel_scrolling: self.smooth_wheel_scrolling,
            smooth_keyboard_scrolling: self.smooth_keyboard_scrolling,
            focus_scroll_alignment: self.focus_scroll_alignment,
        }
    }
}

impl<SubKey, T: 'static> VirtualStreamController<SubKey, T> {
    pub fn new() -> Self {
        Self {
            stream: VirtualStream::new(),
            measured_cache: Arc::new(RwLock::new(MeasuredLayoutCache::default())),
            body_pool: HydratedBodyPool::new(),
            highlighter: default_typed_url_highlighter(),
            smooth_wheel_scrolling: false,
            smooth_keyboard_scrolling: false,
            focus_scroll_alignment: scry_core::FocusScrollAlignment::NearestEdge,
        }
    }

    pub fn set_smooth_scrolling(&mut self, wheel: bool, keyboard: bool) {
        self.smooth_wheel_scrolling = wheel;
        self.smooth_keyboard_scrolling = keyboard;
    }

    pub fn set_scroll_prefs(&mut self, prefs: scry_core::ScrollPrefs) {
        self.smooth_wheel_scrolling = prefs.smooth_wheel;
        self.smooth_keyboard_scrolling = prefs.smooth_keyboard;
        self.focus_scroll_alignment = prefs.focus_alignment;
    }

    pub fn with_highlighter(mut self, highlighter: Arc<dyn BodyLineHighlighter<T>>) -> Self {
        self.highlighter = highlighter;
        self
    }

    pub fn set_highlighter(&mut self, highlighter: Arc<dyn BodyLineHighlighter<T>>) {
        self.highlighter = highlighter;
    }

    pub fn focused_idx(&self) -> usize {
        self.stream.focused_idx
    }

    /// Hydrates selectable body text buffers strictly for the active [`VirtualStreamPlan`] window
    /// (pruning offscreen buffers when `len > VIRTUAL_STREAM_THRESHOLD`).
    pub fn hydrate_bodies<'b>(
        &mut self,
        len: usize,
        mut item_body: impl FnMut(usize) -> Option<(u64, Cow<'b, str>)>,
    ) where
        SubKey: Clone + Eq + Hash,
    {
        if len == 0 {
            self.body_pool.clear();
            return;
        }
        let mut est_heights = Vec::with_capacity(len);
        let mut texts: Vec<Option<(u64, Cow<'b, str>)>> = Vec::with_capacity(len);
        for i in 0..len {
            let entry = item_body(i);
            let h = if let Some((raw_k, _)) = &entry {
                let safe_k = clamp_stream_item_key(*raw_k);
                self.measured_cache
                    .read()
                    .ok()
                    .and_then(|g| g.card_heights.get(&safe_k).copied())
                    .unwrap_or(96.0)
            } else {
                96.0
            };
            est_heights.push(h.max(24.0));
            texts.push(entry);
        }
        let focused = Some(self.stream.focused_idx.min(len - 1));
        let plan = self.stream.plan(&est_heights, focused);
        self.body_pool
            .sync_with_plan(len, &plan, &[], |idx| texts.get_mut(idx).and_then(Option::take));
    }

    /// Renders a window-hydrated, read-only selectable body widget for `(index, item_key, sub_key)`
    /// using this controller's [`BodyLineHighlighter`] and [`HydratedBodyPool`], falling back to
    /// clickable static text when outside the hydrated window.
    pub fn selectable_body<'a, Message: Clone + 'a>(
        &'a self,
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
        fallback_text: &str,
        style: SelectableBodyStyle<'_>,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + Clone + 'a,
    ) -> Element<'a, Message>
    where
        SubKey: Clone + Eq + Hash + 'a,
    {
        let safe_key = clamp_stream_item_key(item_key);
        if let Some(entry) = self.body_pool.get(safe_key, sub_key.as_ref()) {
            let hl = Arc::clone(&self.highlighter);
            build_selectable_body(
                &entry.content,
                Some(entry.generation.get()),
                hl,
                style,
                move |event| {
                    map_msg(VirtualStreamMessage::BodyEvent {
                        index,
                        item_key: safe_key,
                        sub_key: sub_key.clone(),
                        event,
                    })
                },
            )
        } else {
            let focus_msg = map_msg(VirtualStreamMessage::FocusItem { index, sub_key });
            build_unhydrated_body_fallback_highlighted(
                fallback_text,
                self.highlighter.as_ref(),
                style,
                Some(focus_msg),
            )
        }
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
        self.scroll_to_target_with_body_id(
            target,
            scroller_id,
            &resolve_card_id,
            &resolve_card_id,
            map_msg,
        )
    }

    /// Initiates a programmatic scroll/stabilization task toward `target` (Phase 1) with a
    /// distinct `resolve_body_id` resolver for [`StreamScrollTarget::AlignBody`] targets.
    pub fn scroll_to_target_with_body_id<Message: MaybeSend + 'static>(
        &mut self,
        target: StreamScrollTarget<SubKey>,
        scroller_id: impl Into<Id>,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        resolve_body_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> Task<Message>
    where
        SubKey: Clone + MaybeSend + 'static,
    {
        let scroller = scroller_id.into();
        let anim = crate::scroll_ops::scroll_animation(self.smooth_keyboard_scrolling);
        match target {
            StreamScrollTarget::SnapStart => {
                self.stream.scroll_y = 0.0;
                self.stream.pending_scroll_realign = None;
                self.stream.suppress_next_scroll_focus_clamp = true;
                scroll_to(
                    scroller,
                    AbsoluteOffset { x: 0.0, y: 0.0 },
                    anim,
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
                    anim,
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
            StreamScrollTarget::FocusBody {
                ref sub_key,
                index,
                is_down,
            } => {
                let body_id = resolve_body_id(index, sub_key.as_ref());
                self.stream.pending_scroll_realign = Some(target);
                self.stream.suppress_next_scroll_focus_clamp = true;
                let mode = ScrollAlignmentMode::FocusStep { is_down };
                iced::advanced::widget::operate(find_bounds(body_id)).map(move |placement| {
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
            StreamScrollTarget::AlignBody {
                ref sub_key,
                index,
                align_top,
            } => {
                let body_id = resolve_body_id(index, sub_key.as_ref());
                self.stream.pending_scroll_realign = Some(target);
                self.stream.suppress_next_scroll_focus_clamp = true;
                let mode = ScrollAlignmentMode::AlignEdge { align_top };
                iced::advanced::widget::operate(find_bounds(body_id)).map(move |placement| {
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

    /// Steps intra-card `sub_focus` forward or backward within `focused_idx` (`J` / `K`) and
    /// scrolls the target child card (or root card when wrapping back to `None`) into view.
    pub fn step_sub_focus<Message: MaybeSend + 'static>(
        &mut self,
        sub_items: &[SubKey],
        is_down: bool,
        scroller_id: impl Into<Id>,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> Task<Message>
    where
        SubKey: Clone + PartialEq + MaybeSend + 'static,
    {
        let Some(target) = self.stream.navigate_sub_focus(sub_items, is_down) else {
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

    /// Processes a [`VirtualStreamMessage`] using [`VirtualStreamUpdateParams`].
    pub fn update<Message: MaybeSend + 'static>(
        &mut self,
        msg: VirtualStreamMessage<SubKey>,
        params: VirtualStreamUpdateParams<'_, SubKey>,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> (VirtualStreamOutcome<SubKey, T>, Task<Message>)
    where
        SubKey: Clone + Eq + Hash + MaybeSend + 'static,
    {
        self.update_inner(
            msg,
            params,
            None::<fn(usize) -> Option<(u64, Cow<'static, str>)>>,
            map_msg,
        )
    }

    /// Processes a [`VirtualStreamMessage`] while keeping [`Self::body_pool`] automatically
    /// synchronized with [`VirtualStreamPlan`]'s mounted hydration ranges on scroll and focus moves.
    pub fn update_with_bodies<'b, Message: MaybeSend + 'static>(
        &mut self,
        msg: VirtualStreamMessage<SubKey>,
        params: VirtualStreamUpdateParams<'_, SubKey>,
        item_body: impl FnMut(usize) -> Option<(u64, Cow<'b, str>)>,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> (VirtualStreamOutcome<SubKey, T>, Task<Message>)
    where
        SubKey: Clone + Eq + Hash + MaybeSend + 'static,
    {
        self.update_inner(msg, params, Some(item_body), map_msg)
    }

    fn update_inner<'b, Message: MaybeSend + 'static>(
        &mut self,
        msg: VirtualStreamMessage<SubKey>,
        params: VirtualStreamUpdateParams<'_, SubKey>,
        mut item_body: Option<impl FnMut(usize) -> Option<(u64, Cow<'b, str>)>>,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> (VirtualStreamOutcome<SubKey, T>, Task<Message>)
    where
        SubKey: Clone + Eq + Hash + MaybeSend + 'static,
    {
        let est_heights = params.est_heights;
        let card_spacing = params.card_spacing;
        let vertical_padding = params.vertical_padding;
        let resolve_card_id = params.resolve_card_id;
        let resolve_media_id = |idx: usize, item_key: u64, sub: Option<&SubKey>| match params
            .resolve_media_id
        {
            Some(f) => f(idx, item_key, sub),
            None => stream_media_id(item_key),
        };
        let scroller = params.scroller_id;
        let sync_pool = |this: &mut Self, body_fn: &mut Option<_>| {
            if let Some(f) = body_fn.as_mut()
                && !est_heights.is_empty()
            {
                let focused = Some(this.stream.focused_idx.min(est_heights.len() - 1));
                let total_est_h: f32 = est_heights.iter().copied().sum();
                let plan = compute_virtual_stream_plan_with_spacing(
                    est_heights,
                    this.stream
                        .effective_plan_scroll_y_for_total_height(total_est_h),
                    this.stream.viewport_height,
                    focused,
                    card_spacing,
                );
                this.body_pool
                    .sync_with_plan(est_heights.len(), &plan, &[], f);
            }
        };

        match msg {
            VirtualStreamMessage::FocusItem { index, sub_key } => {
                let changed = self.stream.set_focus(index, sub_key.clone());
                sync_pool(self, &mut item_body);
                let out = if changed {
                    VirtualStreamOutcome::FocusChanged { index, sub_key }
                } else {
                    VirtualStreamOutcome::None
                };
                (out, Task::none())
            }
            VirtualStreamMessage::Activate(index) => {
                let _ = self.stream.set_focus(index, None);
                sync_pool(self, &mut item_body);
                (VirtualStreamOutcome::Activated(index), Task::none())
            }
            VirtualStreamMessage::BodyEvent {
                index,
                item_key,
                sub_key,
                event,
            } => {
                let safe_key = clamp_stream_item_key(item_key);
                let fallback = item_body
                    .as_mut()
                    .and_then(|f| f(index).map(|(_, s)| s));
                let is_click = matches!(
                    event,
                    SelectableBodyEvent::EditorAction(iced::widget::text_editor::Action::Click(..))
                );
                if is_click {
                    let _ = self.stream.set_focus(index, sub_key.clone());
                }
                let hl = Arc::clone(&self.highlighter);
                let out = self.body_pool.apply_event(
                    safe_key,
                    sub_key.clone(),
                    fallback.as_deref(),
                    event,
                    hl.as_ref(),
                );
                match out {
                    BodyInteractionOutcome::ScrollDelta(delta) => {
                        self.sync_content_height_from_cache();
                        let max_scroll =
                            (self.stream.content_height - self.stream.viewport_height).max(0.0);
                        self.stream.scroll_y = if max_scroll > 0.0 {
                            (self.stream.scroll_y + delta).clamp(0.0, max_scroll)
                        } else {
                            (self.stream.scroll_y + delta).max(0.0)
                        };
                        (
                            VirtualStreamOutcome::None,
                            scroll_by(
                                scroller,
                                AbsoluteOffset { x: 0.0, y: delta },
                                iced::widget::operation::Animation::Instant,
                            ),
                        )
                    }
                    BodyInteractionOutcome::TokenClicked(BodyClickedToken::Url(url)) => {
                        (VirtualStreamOutcome::LinkClicked(url), Task::none())
                    }
                    BodyInteractionOutcome::TokenClicked(token) => (
                        VirtualStreamOutcome::TokenClicked {
                            index,
                            item_key: safe_key,
                            sub_key,
                            token,
                            is_secondary: false,
                        },
                        Task::none(),
                    ),
                    BodyInteractionOutcome::TokenSecondaryClicked(token) => (
                        VirtualStreamOutcome::TokenClicked {
                            index,
                            item_key: safe_key,
                            sub_key,
                            token,
                            is_secondary: true,
                        },
                        Task::none(),
                    ),
                    BodyInteractionOutcome::Focused | BodyInteractionOutcome::None => {
                        (VirtualStreamOutcome::None, Task::none())
                    }
                }
            }
            VirtualStreamMessage::ToggleMedia {
                index,
                item_key,
                sub_key,
            } => {
                let safe_key = clamp_stream_item_key(item_key);
                let is_expanded = self.stream.toggle_media_expanded(safe_key, sub_key.clone());
                self.stream.pending_post_layout_check = Some(StreamPostLayoutCheck::ExpandedMedia {
                    index,
                    item_key: safe_key,
                    sub_key: sub_key.clone(),
                    attachment_idx: 0,
                    is_expanded,
                });
                self.stream.suppress_next_scroll_focus_clamp = true;
                (
                    VirtualStreamOutcome::MediaToggled {
                        index,
                        item_key: safe_key,
                        sub_key,
                        is_expanded,
                    },
                    Task::none(),
                )
            }
            VirtualStreamMessage::ToggleMediaZoom {
                index,
                item_key,
                sub_key,
            } => {
                let safe_key = clamp_stream_item_key(item_key);
                let mode = self.stream.toggle_media_zoom(safe_key, sub_key.clone());
                self.stream.pending_post_layout_check = Some(StreamPostLayoutCheck::ExpandedMedia {
                    index,
                    item_key: safe_key,
                    sub_key: sub_key.clone(),
                    attachment_idx: 0,
                    is_expanded: mode.is_full_resolution(),
                });
                self.stream.suppress_next_scroll_focus_clamp = true;
                (
                    VirtualStreamOutcome::MediaZoomToggled {
                        index,
                        item_key: safe_key,
                        sub_key,
                        mode,
                    },
                    Task::none(),
                )
            }
            VirtualStreamMessage::ToggleBody {
                index,
                item_key,
                sub_key,
            } => {
                let safe_key = clamp_stream_item_key(item_key);
                let is_expanded = self.stream.toggle_body_expanded(safe_key, sub_key.clone());
                self.stream.pending_post_layout_check = Some(if is_expanded {
                    StreamPostLayoutCheck::ExpandedCard {
                        index,
                        item_key: safe_key,
                        sub_key: sub_key.clone(),
                    }
                } else {
                    StreamPostLayoutCheck::CollapsedCard {
                        index,
                        item_key: safe_key,
                        sub_key: sub_key.clone(),
                    }
                });
                self.stream.suppress_next_scroll_focus_clamp = true;
                (
                    VirtualStreamOutcome::BodyToggled {
                        index,
                        item_key: safe_key,
                        sub_key,
                        is_expanded,
                    },
                    Task::none(),
                )
            }
            VirtualStreamMessage::PostLayoutCheck => {
                self.sync_content_height_from_cache();
                if self.stream.content_height > 0.0
                    && self.stream.content_height <= self.stream.viewport_height
                {
                    self.stream.scroll_y = 0.0;
                }
                let Some(check) = self.stream.pending_post_layout_check.take() else {
                    return (VirtualStreamOutcome::None, Task::none());
                };
                match check {
                    StreamPostLayoutCheck::ExpandedMedia {
                        index,
                        item_key,
                        sub_key,
                        is_expanded,
                        ..
                    } => {
                        let is_selected = self.stream.focused_idx == index
                            && self.stream.sub_focus == sub_key;
                        let media_id = resolve_media_id(index, item_key, sub_key.as_ref());
                        let card_id = resolve_card_id(index, sub_key.as_ref());
                        let task = iced::advanced::widget::operate(find_expanded_media_bounds(
                            media_id,
                            Some(card_id),
                        ))
                        .map(move |placement| {
                            map_msg(VirtualStreamMessage::ExpandedMediaBoundsResolved {
                                placement,
                                is_expanded,
                                is_selected,
                            })
                        });
                        (VirtualStreamOutcome::None, task)
                    }
                    StreamPostLayoutCheck::ExpandedCard {
                        index,
                        sub_key,
                        ..
                    } => {
                        let card_id = resolve_card_id(index, sub_key.as_ref());
                        let task =
                            iced::advanced::widget::operate(find_bounds(card_id)).map(
                                move |placement| {
                                    map_msg(VirtualStreamMessage::BoundsResolved {
                                        placement,
                                        mode: ScrollAlignmentMode::ExpandedCard,
                                        clear_realign: false,
                                    })
                                },
                            );
                        (VirtualStreamOutcome::None, task)
                    }
                    StreamPostLayoutCheck::CollapsedCard {
                        index,
                        sub_key,
                        ..
                    } => {
                        let card_id = resolve_card_id(index, sub_key.as_ref());
                        let task =
                            iced::advanced::widget::operate(find_bounds(card_id)).map(
                                move |placement| {
                                    map_msg(VirtualStreamMessage::BoundsResolved {
                                        placement,
                                        mode: ScrollAlignmentMode::CollapsedCard,
                                        clear_realign: false,
                                    })
                                },
                            );
                        (VirtualStreamOutcome::None, task)
                    }
                }
            }
            VirtualStreamMessage::Scrolled(vp) => {
                let prev_focus = self.stream.focused_idx;
                let live_content_h = if vp.content.height > 0.0 {
                    vp.content.height
                } else {
                    self.measured_cache
                        .read()
                        .ok()
                        .map(|g| g.total_content_height)
                        .filter(|&h| h > 0.0)
                        .unwrap_or(self.stream.content_height)
                };
                let scroll_out = self.stream.on_scrolled(
                    scry_core::ScrollViewportMetrics {
                        scroll_y: vp.absolute_offset().y,
                        viewport_y: vp.bounds.y,
                        viewport_width: vp.bounds.width,
                        viewport_height: vp.bounds.height,
                        content_height: live_content_h,
                    },
                    est_heights,
                    card_spacing,
                    vertical_padding,
                );
                if !scroll_out.accepted {
                    return (VirtualStreamOutcome::None, Task::none());
                }
                sync_pool(self, &mut item_body);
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
                    Some(StreamScrollTarget::FocusBody {
                        index,
                        sub_key,
                        is_down,
                    }) => {
                        let body_id = match params.resolve_body_id {
                            Some(resolve_body) => resolve_body(index, sub_key.as_ref()),
                            None => resolve_card_id(index, sub_key.as_ref()),
                        };
                        let mode = ScrollAlignmentMode::FocusStep { is_down };
                        iced::advanced::widget::operate(find_bounds(body_id)).map(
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
                    Some(StreamScrollTarget::AlignBody {
                        index,
                        sub_key,
                        align_top,
                    }) => {
                        let body_id = match params.resolve_body_id {
                            Some(resolve_body) => resolve_body(index, sub_key.as_ref()),
                            None => resolve_card_id(index, sub_key.as_ref()),
                        };
                        let mode = ScrollAlignmentMode::AlignEdge { align_top };
                        iced::advanced::widget::operate(find_bounds(body_id)).map(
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
                    && let Some(delta) = compute_placement_scroll_delta_with_options(
                        &placement,
                        mode,
                        crate::scroll_ops::DEFAULT_SCROLL_INSET,
                        self.focus_scroll_alignment,
                    )
                {
                    if placement.viewport_screen_bounds.height > 0.0 {
                        self.stream.viewport_height = placement.viewport_screen_bounds.height;
                    }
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
                    sync_pool(self, &mut item_body);
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    let anim = crate::scroll_ops::scroll_animation(
                        self.smooth_keyboard_scrolling && self.stream.pending_scroll_realign.is_none(),
                    );
                    return (
                        VirtualStreamOutcome::None,
                        scroll_by(
                            scroller,
                            AbsoluteOffset { x: 0.0, y: delta },
                            anim,
                        ),
                    );
                }
                self.stream.pending_scroll_realign = None;
                if clear_realign {
                    self.stream.suppress_next_scroll_focus_clamp = false;
                }
                (VirtualStreamOutcome::None, Task::none())
            }
            VirtualStreamMessage::ExpandedMediaBoundsResolved {
                placement,
                is_expanded,
                is_selected,
            } => {
                if let Some(placement) = placement
                    && let Some(delta) =
                        compute_expanded_media_scroll_delta(&placement, is_expanded, is_selected)
                {
                    if let Some(live_h) = placement.content_height.filter(|&h| h > 0.0) {
                        self.stream.content_height = live_h;
                    } else {
                        self.sync_content_height_from_cache();
                    }
                    if placement.viewport_screen_bounds.height > 0.0 {
                        self.stream.viewport_height = placement.viewport_screen_bounds.height;
                    }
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
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    let anim = crate::scroll_ops::scroll_animation(self.smooth_keyboard_scrolling);
                    return (
                        VirtualStreamOutcome::None,
                        scroll_by(
                            scroller,
                            AbsoluteOffset { x: 0.0, y: delta },
                            anim,
                        ),
                    );
                }
                self.stream.suppress_next_scroll_focus_clamp = false;
                (VirtualStreamOutcome::None, Task::none())
            }
        }
    }

    pub fn effective_geometry_key(
        &self,
        config: &VirtualStreamConfig,
        vp_w: f32,
        vp_h: f32,
    ) -> u64
    where
        SubKey: Eq + Hash,
    {
        let exp_hash = self.stream.expansion_state_hash();
        if exp_hash == 0 {
            return config.geometry_key(vp_w, vp_h);
        }
        let mut combined = std::collections::hash_map::DefaultHasher::new();
        config.state_hash.hash(&mut combined);
        exp_hash.hash(&mut combined);
        let include_vh =
            config.include_viewport_height_in_key || !self.stream.expanded_media.is_empty();
        compute_stream_geometry_key(
            vp_w,
            vp_h,
            config.font_scale,
            config.width_mode,
            config.max_card_width,
            combined.finish(),
            include_vh,
        )
    }

    fn should_use_exact_shaping(
        index: usize,
        len: usize,
        focused_vis_idx: Option<usize>,
        scroll_y: f32,
        content_height: f32,
    ) -> bool {
        scry_core::is_within_geometry_lookahead(
            index,
            len,
            focused_vis_idx,
            scroll_y,
            content_height,
        )
    }

    /// Computes per-item virtualization heights by checking [`Self::measured_cache`] for each item's
    /// key FIRST and only invoking `spec_for_item(idx)` on cache misses, persisting newly computed
    /// estimates into [`MeasuredLayoutCache::estimated_heights`].
    pub fn estimate_card_heights_with_keys<'s>(
        &self,
        len: usize,
        config: &VirtualStreamConfig,
        key_for_item: impl Fn(usize) -> u64,
        spec_for_item: impl Fn(usize) -> UniversalCardSpec<'s>,
    ) -> Vec<f32>
    where
        SubKey: Eq + Hash,
    {
        if len == 0 {
            return Vec::new();
        }
        let vp_w = self.stream.viewport_width.max(320.0);
        let vp_h = self.stream.viewport_height.max(240.0);
        let h_stream_pad = (config.padding.left + config.padding.right).max(0.0);
        let geometry_key = self.effective_geometry_key(config, vp_w, vp_h);
        let focused_vis_idx = config
            .focused_vis_idx
            .or_else(|| Some(self.stream.focused_idx.min(len - 1)));
        let safe_keys: Vec<u64> = (0..len)
            .map(|idx| clamp_stream_item_key(key_for_item(idx)))
            .collect();
        let cached: Vec<Option<f32>> = if let Ok(guard) = self.measured_cache.read() {
            safe_keys
                .iter()
                .map(|&k| guard.get_any_height(geometry_key, k))
                .collect()
        } else {
            vec![None; len]
        };
        let mut newly_estimated: Vec<(u64, f32)> = Vec::new();
        let out: Vec<f32> = (0..len)
            .map(|idx| {
                if let Some(h) = cached[idx] {
                    return h.max(24.0);
                }
                let spec = spec_for_item(idx);
                let exact = Self::should_use_exact_shaping(
                    idx,
                    len,
                    focused_vis_idx,
                    self.stream.scroll_y,
                    self.stream.content_height,
                );
                let (_, _, outer_h) = compute_universal_card_geometry(
                    &spec,
                    config.width_mode,
                    config.max_card_width,
                    vp_w,
                    vp_h,
                    h_stream_pad,
                    exact,
                );
                let clamped = outer_h.max(24.0);
                newly_estimated.push((safe_keys[idx], clamped));
                clamped
            })
            .collect();
        if !newly_estimated.is_empty()
            && let Ok(mut guard) = self.measured_cache.write()
        {
            guard.ensure_key(geometry_key);
            for (k, h) in newly_estimated {
                guard.estimated_heights.entry(k).or_insert(h);
            }
        }
        out
    }

    /// Computes per-item virtualization heights (preferring cached exact measurements from
    /// [`Self::measured_cache`]) from `config` and each item's [`UniversalCardSpec`].
    pub fn estimate_card_heights<'s>(
        &self,
        len: usize,
        config: &VirtualStreamConfig,
        spec_for_item: impl Fn(usize) -> (u64, UniversalCardSpec<'s>),
    ) -> Vec<f32>
    where
        SubKey: Eq + Hash,
    {
        if len == 0 {
            return Vec::new();
        }
        let vp_w = self.stream.viewport_width.max(320.0);
        let vp_h = self.stream.viewport_height.max(240.0);
        let h_stream_pad = (config.padding.left + config.padding.right).max(0.0);
        let geometry_key = self.effective_geometry_key(config, vp_w, vp_h);
        let focused_vis_idx = config
            .focused_vis_idx
            .or_else(|| Some(self.stream.focused_idx.min(len - 1)));
        let specs: Vec<(u64, UniversalCardSpec<'s>)> = (0..len).map(&spec_for_item).collect();
        let safe_keys: Vec<u64> = specs
            .iter()
            .map(|(k, _)| clamp_stream_item_key(*k))
            .collect();
        let cached: Vec<Option<f32>> = if let Ok(guard) = self.measured_cache.read() {
            safe_keys
                .iter()
                .map(|&k| guard.get_any_height(geometry_key, k))
                .collect()
        } else {
            vec![None; len]
        };
        let mut newly_estimated: Vec<(u64, f32)> = Vec::new();
        let out: Vec<f32> = specs
            .into_iter()
            .enumerate()
            .map(|(idx, (_, spec))| {
                if let Some(h) = cached[idx] {
                    return h.max(24.0);
                }
                let exact = Self::should_use_exact_shaping(
                    idx,
                    len,
                    focused_vis_idx,
                    self.stream.scroll_y,
                    self.stream.content_height,
                );
                let (_, _, outer_h) = compute_universal_card_geometry(
                    &spec,
                    config.width_mode,
                    config.max_card_width,
                    vp_w,
                    vp_h,
                    h_stream_pad,
                    exact,
                );
                let clamped = outer_h.max(24.0);
                newly_estimated.push((safe_keys[idx], clamped));
                clamped
            })
            .collect();
        if !newly_estimated.is_empty()
            && let Ok(mut guard) = self.measured_cache.write()
        {
            guard.ensure_key(geometry_key);
            for (k, h) in newly_estimated {
                guard.estimated_heights.entry(k).or_insert(h);
            }
        }
        out
    }

    /// Dispatches a standard [`scry_core::default_stream_keybind_specs`] `action_id`
    /// (`stream_next`, `stream_prev`, `stream_top`, `stream_bottom`, `stream_activate`), returning
    /// the resulting [`VirtualStreamOutcome`] and scroll stabilization [`Task`].
    pub fn handle_stream_keybind<Message: MaybeSend + 'static>(
        &mut self,
        action_id: &str,
        len: usize,
        scroller_id: impl Into<Id>,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> (VirtualStreamOutcome<SubKey, T>, Task<Message>)
    where
        SubKey: Clone + PartialEq + MaybeSend + 'static,
    {
        match action_id {
            scry_core::STREAM_ACTION_NEXT => (
                VirtualStreamOutcome::None,
                self.step_next(len, None, scroller_id, resolve_card_id, map_msg),
            ),
            scry_core::STREAM_ACTION_PREV => (
                VirtualStreamOutcome::None,
                self.step_prev(len, None, scroller_id, resolve_card_id, map_msg),
            ),
            scry_core::STREAM_ACTION_TOP => (
                VirtualStreamOutcome::None,
                self.jump_top(len, scroller_id, resolve_card_id, map_msg),
            ),
            scry_core::STREAM_ACTION_BOTTOM => (
                VirtualStreamOutcome::None,
                self.jump_bottom(len, scroller_id, resolve_card_id, map_msg),
            ),
            scry_core::STREAM_ACTION_ALIGN_TOP if len > 0 => {
                self.stream.clamp_focus_index(len);
                let target = self.stream.align_focused(true);
                (
                    VirtualStreamOutcome::None,
                    self.scroll_to_target(target, scroller_id, resolve_card_id, map_msg),
                )
            }
            scry_core::STREAM_ACTION_ALIGN_BOTTOM if len > 0 => {
                self.stream.clamp_focus_index(len);
                let target = self.stream.align_focused(false);
                (
                    VirtualStreamOutcome::None,
                    self.scroll_to_target(target, scroller_id, resolve_card_id, map_msg),
                )
            }
            scry_core::STREAM_ACTION_SCROLL_UP => (
                VirtualStreamOutcome::None,
                scroll_by(
                    scroller_id.into(),
                    AbsoluteOffset { x: 0.0, y: -80.0 },
                    crate::scroll_ops::scroll_animation(self.smooth_keyboard_scrolling),
                ),
            ),
            scry_core::STREAM_ACTION_SCROLL_DOWN => (
                VirtualStreamOutcome::None,
                scroll_by(
                    scroller_id.into(),
                    AbsoluteOffset { x: 0.0, y: 80.0 },
                    crate::scroll_ops::scroll_animation(self.smooth_keyboard_scrolling),
                ),
            ),
            scry_core::STREAM_ACTION_PAGE_UP => {
                let dy = scry_core::stream_page_scroll_delta(self.stream.viewport_height);
                (
                    VirtualStreamOutcome::None,
                    scroll_by(
                        scroller_id.into(),
                        AbsoluteOffset { x: 0.0, y: -dy },
                        crate::scroll_ops::scroll_animation(self.smooth_keyboard_scrolling),
                    ),
                )
            }
            scry_core::STREAM_ACTION_PAGE_DOWN => {
                let dy = scry_core::stream_page_scroll_delta(self.stream.viewport_height);
                (
                    VirtualStreamOutcome::None,
                    scroll_by(
                        scroller_id.into(),
                        AbsoluteOffset { x: 0.0, y: dy },
                        crate::scroll_ops::scroll_animation(self.smooth_keyboard_scrolling),
                    ),
                )
            }
            scry_core::STREAM_ACTION_ACTIVATE if len > 0 => (
                VirtualStreamOutcome::Activated(self.stream.focused_idx.min(len - 1)),
                Task::none(),
            ),
            _ => (VirtualStreamOutcome::None, Task::none()),
        }
    }

    /// Renders a virtualized stream of arbitrary custom Iced elements backed by [`KeyedVirtualColumn`],
    /// [`MeasuredLayoutCache`], and a caller-supplied `(u64_key, estimated_height)` closure.
    pub fn view_custom<'a, Message: 'a>(
        &self,
        len: usize,
        focused_vis_idx: Option<usize>,
        config: VirtualStreamConfig,
        estimate_item: impl Fn(usize, bool) -> (u64, f32),
        render_item: impl FnMut(usize) -> (u64, Element<'a, Message>),
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + 'a,
    ) -> Element<'a, Message>
    where
        SubKey: Eq + Hash + 'a,
    {
        let vp_w = self.stream.viewport_width.max(320.0);
        let vp_h = self.stream.viewport_height.max(240.0);
        let geometry_key = self.effective_geometry_key(&config, vp_w, vp_h);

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
            let total_est_h: f32 = est_heights.iter().copied().sum();
            let eff_scroll = self
                .stream
                .effective_plan_scroll_y_for_total_height(total_est_h);
            let initial_plan = compute_virtual_stream_plan_with_spacing(
                &est_heights,
                eff_scroll,
                vp_h,
                focused_vis_idx,
                config.spacing,
            );
            let mut refined = false;
            for vis_i in initial_plan.mounted_indices() {
                if Self::should_use_exact_shaping(
                    vis_i,
                    len,
                    focused_vis_idx,
                    self.stream.scroll_y,
                    self.stream.content_height,
                ) {
                    continue;
                }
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

        let post_layout_msg = self
            .stream
            .pending_post_layout_check
            .is_some()
            .then(|| map_msg(VirtualStreamMessage::PostLayoutCheck));
        let mut col = KeyedVirtualColumn::new(Arc::clone(&self.measured_cache), geometry_key)
            .spacing(config.spacing)
            .padding(config.padding)
            .cache_item_layouts(config.cache_item_layouts)
            .on_post_layout_maybe(post_layout_msg);

        push_virtual_plan_items(&mut col, &vplan, render_item);
        self.finish_stream_element(
            col,
            config.scroller_id,
            config.autoscroll_scope_key,
            config.unvirtualized,
            map_msg,
        )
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
        SubKey: Eq + Hash + 'a,
    {
        self.view_cards_with_keys(
            len,
            config.focused(focused_vis_idx),
            |idx| spec_for_item(idx).0,
            |idx| spec_for_item(idx).1,
            |idx, width_len, outer_w| render_card(idx, width_len, outer_w).1,
            map_msg,
        )
    }

    /// Renders a virtualized stream of [`crate::universal_card::UniversalCard`]s where item keys
    /// are resolved up front without allocating [`UniversalCardSpec`]s on [`MeasuredLayoutCache`]
    /// hits.
    pub fn view_cards_with_keys<'a, 's, Message: 'a>(
        &self,
        len: usize,
        config: VirtualStreamConfig,
        key_for_item: impl Fn(usize) -> u64,
        spec_for_item: impl Fn(usize) -> UniversalCardSpec<'s>,
        mut render_card: impl FnMut(usize, Length, f32) -> Element<'a, Message>,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + 'a,
    ) -> Element<'a, Message>
    where
        SubKey: Eq + Hash + 'a,
    {
        let vp_w = self.stream.viewport_width.max(320.0);
        let vp_h = self.stream.viewport_height.max(240.0);
        let h_stream_pad = (config.padding.left + config.padding.right).max(0.0);
        let width_mode = config.width_mode;
        let max_card_width = config.max_card_width;
        let geometry_key = self.effective_geometry_key(&config, vp_w, vp_h);
        let focused_vis_idx = config
            .focused_vis_idx
            .or_else(|| (len > 0).then(|| self.stream.focused_idx.min(len - 1)));

        let post_layout_msg = self
            .stream
            .pending_post_layout_check
            .is_some()
            .then(|| map_msg(VirtualStreamMessage::PostLayoutCheck));
        let mut col = KeyedVirtualColumn::new(Arc::clone(&self.measured_cache), geometry_key)
            .spacing(config.spacing)
            .padding(config.padding)
            .cache_item_layouts(config.cache_item_layouts)
            .on_post_layout_maybe(post_layout_msg);

        let _ = mount_virtual_stream_slice(
            &mut col,
            VirtualSliceMountSpec {
                stream: &self.stream,
                cache: &self.measured_cache,
                geometry_key,
                len,
                focused_vis_idx,
                spacing: config.spacing,
                unvirtualized: config.unvirtualized,
                skip_premeasure_below_threshold: false,
                viewport_height_override: None,
            },
            key_for_item,
            |idx, exact| {
                let spec = spec_for_item(idx);
                let (_, outer_w, outer_h) = compute_universal_card_geometry(
                    &spec,
                    width_mode,
                    max_card_width,
                    vp_w,
                    vp_h,
                    h_stream_pad,
                    exact,
                );
                (outer_w, outer_h)
            },
            |idx, cached_exact| {
                let (width_len, outer_w) = crate::universal_card::resolve_stream_card_width(
                    width_mode,
                    max_card_width,
                    vp_w,
                    vp_h,
                    h_stream_pad,
                    cached_exact,
                    || spec_for_item(idx),
                );
                render_card(idx, width_len, outer_w)
            },
        );

        self.finish_stream_element(
            col,
            config.scroller_id,
            config.autoscroll_scope_key,
            config.unvirtualized,
            map_msg,
        )
    }

    fn finish_stream_element<'a, Message: 'a>(
        &self,
        col: KeyedVirtualColumn<'a, Message>,
        scroller_id: Id,
        autoscroll_scope_key: u64,
        unvirtualized: bool,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + 'a,
    ) -> Element<'a, Message>
    where
        SubKey: 'a,
    {
        if unvirtualized {
            return col.into_element();
        }

        let scroll_filter = StreamScrollFilter::from_stream(&self.stream);

        crate::scroll_ops::autoscroll_scrollable_keyed(
            autoscroll_scope_key,
            scrollable(col.into_element())
                .id(scroller_id)
                .smooth_scroll(self.smooth_wheel_scrolling)
                .on_scroll(move |scroll| {
                    should_emit_stream_scroll(scroll_filter, scroll)
                        .then(|| map_msg(VirtualStreamMessage::Scrolled(scroll.viewport)))
                })
                .height(Length::Fill),
        )
    }
}

/// Scroll delta threshold (`24.0`px) before `Scrollable::on_scroll` publishes a `Scrolled` message
/// for non-boundary interactive scrolls, avoiding full `view()` + `diff()` + `layout()` rebuilds
/// on sub-threshold ticks while `Scrollable` renders smooth pixel-exact offsets internally.
pub const STREAM_SCROLL_EMIT_DEADBAND: f32 = 24.0;

/// Copyable snapshot of [`VirtualStream`] scroll state captured before constructing a
/// `Scrollable::on_scroll` closure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamScrollFilter {
    pub prev_scroll_y: f32,
    pub prev_viewport_w: f32,
    pub prev_viewport_h: f32,
    pub prev_content_h: f32,
    pub has_realign: bool,
    pub has_suppressed_clamp: bool,
}

impl StreamScrollFilter {
    /// Captures scroll filter state from `stream`.
    pub fn from_stream<SubKey>(stream: &VirtualStream<SubKey>) -> Self {
        Self {
            prev_scroll_y: stream.scroll_y,
            prev_viewport_w: stream.viewport_width,
            prev_viewport_h: stream.viewport_height,
            prev_content_h: stream.content_height,
            has_realign: stream.pending_scroll_realign.is_some(),
            has_suppressed_clamp: stream.suppress_next_scroll_focus_clamp,
        }
    }
}

/// Decides inside `Scrollable::on_scroll` whether a [`iced::widget::scrollable::Scroll`] event
/// should publish a `Scrolled(viewport)` message to the application shell:
///
/// - Always emits on initial mount (`scroll.origin.is_none()`), pending two-phase realignment
///   (`has_realign`), or pending programmatic clamp suppression (`has_suppressed_clamp`).
/// - Suppresses passive `Source::Content` layout-echo notifications (`scroll.origin.is_some()`)
///   so mounting a new virtualized chunk inside `RedrawRequested` never triggers a feedback loop.
/// - Emits `Source::Resize` when viewport bounds changed by `>= 0.5`px.
/// - Emits programmatic `Source::Operation` updates whenever offset or bounds changed by `>= 0.5`px.
/// - Filters interactive scroll ticks (`AutoScroll`, `Wheel`, `Scrollbar`, `Touch`, `Action`, etc.)
///   at [`STREAM_SCROLL_EMIT_DEADBAND`] (`24.0`px) while always emitting exact top/bottom boundary
///   snaps and viewport resizes.
pub fn should_emit_stream_scroll(
    filter: StreamScrollFilter,
    scroll: iced::widget::scrollable::Scroll,
) -> bool {
    let vp = scroll.viewport;
    if matches!(scroll.source, iced::widget::scrollable::Source::Operation)
        && scroll.target.is_some()
        && !filter.has_realign
    {
        let new_y = vp.absolute_offset().y;
        return !filter.has_suppressed_clamp
            && (filter.prev_scroll_y - new_y).abs() >= STREAM_SCROLL_EMIT_DEADBAND * 4.0;
    }
    if scroll.origin.is_none() || filter.has_realign || filter.has_suppressed_clamp {
        return true;
    }
    match scroll.source {
        iced::widget::scrollable::Source::Content => {
            // Suppress passive chunk-mount jitter, but heal stale `content_height` when a stream
            // transitions between empty/loading (<= viewport) and loaded content.
            (vp.content.height - filter.prev_content_h).abs() >= 128.0
                && (filter.prev_content_h <= filter.prev_viewport_h + 64.0
                    || vp.content.height <= filter.prev_viewport_h + 64.0)
        }
        iced::widget::scrollable::Source::Resize => {
            (filter.prev_viewport_w - vp.bounds.width).abs() >= 0.5
                || (filter.prev_viewport_h - vp.bounds.height).abs() >= 0.5
        }
        iced::widget::scrollable::Source::Operation => {
            let new_y = vp.absolute_offset().y;
            (filter.prev_scroll_y - new_y).abs() >= 0.5
                || (filter.prev_viewport_w - vp.bounds.width).abs() >= 0.5
                || (filter.prev_viewport_h - vp.bounds.height).abs() >= 0.5
                || (filter.prev_content_h - vp.content.height).abs() >= 16.0
        }
        _ => {
            if (filter.prev_viewport_w - vp.bounds.width).abs() >= 1.0
                || (filter.prev_viewport_h - vp.bounds.height).abs() >= 1.0
            {
                return true;
            }
            let new_y = vp.absolute_offset().y;
            if (filter.prev_scroll_y - new_y).abs() >= STREAM_SCROLL_EMIT_DEADBAND {
                return true;
            }
            let snapping_top = new_y <= 0.5 && filter.prev_scroll_y > 0.5;
            let max_scroll = (vp.content.height - vp.bounds.height).max(0.0);
            let snapping_bottom = max_scroll > 0.0
                && new_y >= max_scroll - 0.5
                && filter.prev_scroll_y < max_scroll - 0.5;
            snapping_top || snapping_bottom
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::scrollable::{Offset, Scroll, Source, Viewport};

    fn mk_vp(y: f32, w: f32, h: f32, content_h: f32) -> Viewport {
        Viewport {
            x: Offset::Absolute(0.0),
            y: Offset::Absolute(y),
            bounds: Rectangle::new(iced::Point::ORIGIN, Size::new(w, h)),
            content: Size::new(w, content_h),
        }
    }

    #[test]
    fn test_should_emit_stream_scroll_suppresses_content_echo_and_applies_deadband() {
        let base_vp = mk_vp(500.0, 960.0, 700.0, 12000.0);
        let filter = StreamScrollFilter {
            prev_scroll_y: 500.0,
            prev_viewport_w: 960.0,
            prev_viewport_h: 700.0,
            prev_content_h: 12000.0,
            has_realign: false,
            has_suppressed_clamp: false,
        };

        // 0. Transitioning from loading/empty (`prev_content_h <= viewport_h`) to loaded content
        // heals stale `content_height` on both `Source::Content` and `Source::Operation`.
        let stale_loading_filter = StreamScrollFilter {
            prev_content_h: 200.0,
            ..filter
        };
        assert!(should_emit_stream_scroll(
            stale_loading_filter,
            Scroll {
                viewport: base_vp,
                origin: Some(base_vp),
                source: Source::Content,
                target: None,
            }
        ));
        assert!(should_emit_stream_scroll(
            stale_loading_filter,
            Scroll {
                viewport: base_vp,
                origin: Some(base_vp),
                source: Source::Operation,
                target: None,
            }
        ));

        // 1. Initial mount (`origin: None`) always emits
        assert!(should_emit_stream_scroll(
            filter,
            Scroll {
                viewport: base_vp,
                origin: None,
                source: Source::Content,
                target: None,
            }
        ));

        // 2. Passive `Source::Content` after initial mount (`origin: Some`) is suppressed even if content height changed
        assert!(!should_emit_stream_scroll(
            filter,
            Scroll {
                viewport: mk_vp(500.0, 960.0, 700.0, 12048.0),
                origin: Some(base_vp),
                source: Source::Content,
                target: None,
            }
        ));

        // 3. Sub-deadband (< 24px) interactive AutoScroll / Wheel ticks away from boundaries are suppressed
        assert!(!should_emit_stream_scroll(
            filter,
            Scroll {
                viewport: mk_vp(512.0, 960.0, 700.0, 12000.0),
                origin: Some(base_vp),
                source: Source::AutoScroll,
                target: None,
            }
        ));

        // 4. >= 24px interactive scroll step emits cleanly
        assert!(should_emit_stream_scroll(
            filter,
            Scroll {
                viewport: mk_vp(524.0, 960.0, 700.0, 12000.0),
                origin: Some(base_vp),
                source: Source::AutoScroll,
                target: None,
            }
        ));

        // 5. Boundary snaps to top (0.0) and bottom (max_scroll = 11300.0) emit even if step < 24px
        let near_top = StreamScrollFilter {
            prev_scroll_y: 10.0,
            ..filter
        };
        assert!(should_emit_stream_scroll(
            near_top,
            Scroll {
                viewport: mk_vp(0.0, 960.0, 700.0, 12000.0),
                origin: Some(mk_vp(10.0, 960.0, 700.0, 12000.0)),
                source: Source::Wheel,
                target: None,
            }
        ));
        let near_bottom = StreamScrollFilter {
            prev_scroll_y: 11292.0,
            ..filter
        };
        assert!(should_emit_stream_scroll(
            near_bottom,
            Scroll {
                viewport: mk_vp(11300.0, 960.0, 700.0, 12000.0),
                origin: Some(mk_vp(11292.0, 960.0, 700.0, 12000.0)),
                source: Source::AutoScroll,
                target: None,
            }
        ));

        // 6. Resize emits when bounds change >= 0.5px
        assert!(should_emit_stream_scroll(
            filter,
            Scroll {
                viewport: mk_vp(500.0, 1024.0, 700.0, 12000.0),
                origin: Some(base_vp),
                source: Source::Resize,
                target: None,
            }
        ));
    }

    #[test]
    fn test_keyed_virtual_column_re_layouts_evicted_item_and_aspect_fitted_image_without_geom_key_change() {
        use scry_core::MediaKey;
        use iced::advanced::Widget as _;
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::Headless;

        let renderer = iced::futures::executor::block_on(
            <iced::Renderer as Headless>::new(
                iced::advanced::renderer::Settings::default(),
                Some("vello-cpu"),
            ),
        )
        .expect("tiny-skia renderer");

        let media_cache = crate::media::MediaCache::new();
        let thumb_key = MediaKey::ephemeral("kvc_thumb_125x83.png");
        let orig_key = MediaKey::ephemeral("kvc_orig_759x508.png");
        let encode_png = |w: u32, h: u32| {
            let mut buf = Vec::new();
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                w,
                h,
                image::Rgba([20, 180, 90, 255]),
            ))
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode png");
            buf
        };
        media_cache.store_private_bytes(&thumb_key, encode_png(125, 83));
        media_cache.store_private_bytes(&orig_key, encode_png(759, 508));

        let cache = Arc::new(RwLock::new(MeasuredLayoutCache::default()));
        let geom_key = 42_u64;
        let item_key = 110_426_552_u64;
        let limits = Limits::new(Size::ZERO, Size::new(1400.0, 900.0));
        let mut tree = iced::advanced::widget::Tree::empty();

        let render_pass = |tree: &mut iced::advanced::widget::Tree, mode: MediaExpansionMode| -> (f32, f32) {
            let built = crate::media::CardMedia::<()>::new()
                .thumbnail(thumb_key.clone())
                .full_media_maybe(mode.is_expanded().then(|| orig_key.clone()))
                .thumbnail_dims(Some((125, 83)))
                .natural_dims(Some((759, 508)))
                .expansion_mode(mode)
                .max_thumbnail_box(200.0)
                .layout_bounds(1300.0, 760.0)
                .build(&media_cache, &crate::theme::DARK_PALETTE);
            let card = crate::universal_card::UniversalCard::new(0, &crate::theme::DARK_PALETTE)
                .width(Length::Fill)
                .card_media(built)
                .body(iced::widget::text("Side-by-side comment").boxed())
                .into_element();
            let mut col = KeyedVirtualColumn::new(Arc::clone(&cache), geom_key).cache_item_layouts(true);
            col.push(item_key, card);
            let mut elem = col.into_element();
            tree.diff(&mut elem);
            elem.layout(tree, &renderer, &limits);
            let guard = cache.read().expect("cache lock");
            (
                guard.card_widths.get(&item_key).copied().unwrap_or(0.0),
                guard.card_heights.get(&item_key).copied().unwrap_or(0.0),
            )
        };

        // 1. Thumbnail pass caches ~200x133 card height
        let (_, thumb_h) = render_pass(&mut tree, MediaExpansionMode::Thumbnail);
        assert!(thumb_h > 140.0 && thumb_h < 200.0, "expected ~160px thumb card height, got {thumb_h}");

        // 2. Evict item (keeping geom_key & limits identical!) and expand to 759x508 -> must re-layout immediately
        cache.write().expect("cache lock").evict_item(item_key);
        let (_, exp_h) = render_pass(&mut tree, MediaExpansionMode::Fit);
        assert!(exp_h > 515.0 && exp_h < 560.0, "expected ~536px expanded card height, got {exp_h}");

        // 3. Evict item and collapse back to thumbnail -> must restore ~160px height instead of keeping 536px
        cache.write().expect("cache lock").evict_item(item_key);
        let (_, collapsed_h) = render_pass(&mut tree, MediaExpansionMode::Thumbnail);
        assert!(
            (collapsed_h - thumb_h).abs() < 1.5,
            "collapsed card height ({collapsed_h}) must match initial thumbnail card height ({thumb_h})"
        );
    }

    #[test]
    fn test_virtual_grid_mounts_only_visible_rows_handles_offscreen_focus_and_header() {
        use iced::advanced::Widget as _;
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::Headless;
        use std::cell::Cell;

        let renderer = iced::futures::executor::block_on(
            <iced::Renderer as Headless>::new(
                iced::advanced::renderer::Settings::default(),
                Some("vello-cpu"),
            ),
        )
        .expect("tiny-skia renderer");

        // 300 items in 6 columns (50 rows of 200px height each)
        let layout = scry_core::UniformGridLayout::from_item_heights(
            300,
            1200.0,
            186.0,
            12.0,
            12.0,
            |_| 200.0,
        );
        assert_eq!(layout.cols, 6);
        assert_eq!(layout.row_count(), 50);

        let stream = VirtualStream::<()>::new();
        let cache = Arc::new(RwLock::new(MeasuredLayoutCache::default()));
        let built_count = Cell::new(0usize);

        // Focused item #295 is in row 49 (far off-screen at scroll_y = 0)
        let mut elem = view_virtual_grid(
            VirtualGridSpec {
                layout: &layout,
                stream: &stream,
                cache: &cache,
                geometry_key: 7,
                scroller_id: iced::widget::Id::new("test_virtual_grid"),
                autoscroll_scope_key: 0,
                viewport_height: 800.0,
                overscan_px: 400.0,
                padding: 16.0,
                focused_item_idx: Some(295),
                unvirtualized_row_threshold: 8,
                cache_row_layouts: true,
                center_rows: true,
                smooth_wheel_scrolling: true,
                header: Some(iced::widget::text("Grid Header Banner").boxed()),
                footer: None,
            },
            |i| 1000 + i as u64,
            |i| u64::from(i == 295),
            |i| {
                built_count.set(built_count.get() + 1);
                iced::widget::container(iced::widget::text(format!("Card {i}")))
                    .width(Length::Fixed(186.0))
                    .height(Length::Fixed(200.0))
                    .boxed()
            },
            |_| (),
        );

        let limits = Limits::new(Size::ZERO, Size::new(1240.0, 800.0));
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);

        // Must mount only visible + overscan rows + 1 off-screen focused row (far fewer than all 300 cards!)
        let built = built_count.get();
        assert!(
            built > 0 && built < 90,
            "VirtualGrid must mount O(visible) cards instead of all 300 (built {built})"
        );

        // Plan must include both visible slice and offscreen focused row 49
        let plan = compute_virtual_grid_plan(&layout, 0.0, 800.0, 400.0, Some(295), 8);
        assert!(plan.second_range.as_ref().is_some_and(|r| r.contains(&49)));
        assert!(plan.middle_spacer_px > 1000.0);

        // Moving focus to item #2 (row 0) changes row 0's item_state_bits and invalidates its cached row key
        let keys_before: std::collections::HashSet<u64> = cache
            .read()
            .expect("cache read")
            .card_heights
            .keys()
            .copied()
            .collect();
        let mut elem_moved = view_virtual_grid(
            VirtualGridSpec {
                layout: &layout,
                stream: &stream,
                cache: &cache,
                geometry_key: 7,
                scroller_id: iced::widget::Id::new("test_virtual_grid"),
                autoscroll_scope_key: 0,
                viewport_height: 800.0,
                overscan_px: 400.0,
                padding: 16.0,
                focused_item_idx: Some(2),
                unvirtualized_row_threshold: 8,
                cache_row_layouts: true,
                center_rows: true,
                smooth_wheel_scrolling: true,
                header: Some(iced::widget::text("Grid Header Banner").boxed()),
                footer: None,
            },
            |i| 1000 + i as u64,
            |i| u64::from(i == 2),
            |i| {
                let h = if i == 2 { 220.0 } else { 200.0 };
                iced::widget::container(iced::widget::text(format!("Card {i}")))
                    .width(Length::Fixed(186.0))
                    .height(Length::Fixed(h))
                    .boxed()
            },
            |_| (),
        );
        tree.diff(&mut elem_moved);
        elem_moved.layout(&mut tree, &renderer, &limits);
        let guard = cache.read().expect("cache read");
        let new_keys: Vec<u64> = guard
            .card_heights
            .keys()
            .copied()
            .filter(|k| !keys_before.contains(k))
            .collect();
        assert_eq!(
            new_keys.len(),
            1,
            "Moving focus to row 0 must insert exactly one new invalidated row cache key"
        );
        let new_row0_h = guard.card_heights.get(&new_keys[0]).copied().unwrap_or(0.0);
        assert!(
            (new_row0_h - 220.0).abs() < 1.0,
            "Row 0 must re-layout to new focused height 220px, got {new_row0_h}"
        );
    }

    #[test]
    fn test_keyed_virtual_column_relayouts_when_loading_placeholder_swaps_to_decoded_image() {
        use iced::advanced::Widget as _;
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::Headless;

        let mut renderer = iced::futures::executor::block_on(
            <iced::Renderer as Headless>::new(
                iced::advanced::renderer::Settings::default(),
                Some("vello-cpu"),
            ),
        )
        .expect("vello-cpu renderer");

        let media_cache = crate::media::MediaCache::new();
        let thumb_key = scry_core::MediaKey::ephemeral("x-cold-start-thumb-swap");
        let cache = Arc::new(RwLock::new(MeasuredLayoutCache::default()));
        let limits = Limits::new(Size::ZERO, Size::new(720.0, 900.0));
        let item_key = 42u64;
        let geom_key = 777u64;
        let mut tree = iced::advanced::widget::Tree::empty();

        let build_col = |media_cache: &crate::media::MediaCache| -> Element<'static, ()> {
            let tile = crate::media_grid::CardMediaGridTile::<()>::for_item_tile(item_key, 0)
                .thumbnail_maybe(Some(thumb_key.clone()))
                .thumbnail_dims(Some((680, 525)))
                .natural_dims(Some((680, 525)))
                .sub_focused(true)
                .on_press(());
            let grid = crate::media_grid::CardMediaGrid::for_item(item_key)
                .layout_bounds(600.0, 560.0)
                .after_body(true)
                .push_tile(tile)
                .build(media_cache, &crate::theme::DARK_PALETTE);
            let card = crate::universal_card::UniversalCard::new(0, &crate::theme::DARK_PALETTE)
                .width(Length::Fill)
                .card_media_grid(grid)
                .body(iced::widget::text("X post with cached thumbnail").boxed())
                .into_element();
            let mut col =
                KeyedVirtualColumn::new(Arc::clone(&cache), geom_key).cache_item_layouts(true);
            col.push(item_key, card);
            col.into_element()
        };

        // Frame 1: thumbnail is NOT yet decoded in MediaStore -> CardMediaGrid renders
        // `build_loading_tile_box` (`Container(Text)` with `Tag::of::<text::State>()`).
        let mut elem1 = build_col(&media_cache);
        tree.diff(&mut elem1);
        elem1.layout(&mut tree, &renderer, &limits);

        // Now async disk decode completes and populates MediaStore with bright orange pixels,
        // without changing `geom_key`, limits, or calling `MeasuredLayoutCache::evict_item`.
        let mut img = image::RgbaImage::new(160, 120);
        for px in img.pixels_mut() {
            *px = image::Rgba([255, 110, 0, 255]);
        }
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .expect("encode png");
        media_cache.store_private_bytes(&thumb_key, png_bytes);
        let decoded_handle = media_cache.resolve_handle(thumb_key.clone());
        assert!(
            crate::media::handle_pixel_dimensions(&decoded_handle).is_some(),
            "decoded handle must be ready before Frame 2"
        );

        // Frame 2: CardMediaGrid swaps `Container(Text)` -> `Image(handle)` (`Tag::stateless()`).
        // `Tree::diff` recreates the leaf `Tree` with `Size::ZERO`. `KeyedVirtualColumn` MUST
        // detect the subtree structural change and re-layout the item so the image actually draws.
        let mut elem2 = build_col(&media_cache);
        tree.diff(&mut elem2);
        elem2.layout(&mut tree, &renderer, &limits);

        let viewport = Rectangle::new(iced::Point::ORIGIN, Size::new(720.0, 900.0));
        <iced::Renderer as iced::advanced::Renderer>::reset(&mut renderer, viewport);
        elem2.draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            iced::advanced::Layout::new(tree.size),
            iced::advanced::mouse::Cursor::Unavailable,
            &viewport,
        );
        let rgba = renderer.screenshot(
            iced::Size::new(720, 900),
            1.0,
            iced::Color::BLACK,
        );
        let orange_pixels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 220 && px[1] > 80 && px[1] < 150 && px[2] < 40)
            .count();
        assert!(
            orange_pixels > 5_000,
            "Expected decoded orange thumbnail pixels after placeholder->Image swap under cache_item_layouts(true), got only {orange_pixels}"
        );
    }
}
