//! Keyed virtual flex column (`KeyedVirtualColumn`) with widget-tree recycling and offscreen
//! `CursorMoved`/`RedrawRequested` event culling, geometry-keyed `MeasuredLayoutCache`, and
//! composable `VirtualStreamController` with two-phase post-layout scroll stabilization.

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use bough_core::{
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
    compute_expanded_media_scroll_delta, compute_placement_scroll_delta, find_bounds,
    find_expanded_media_bounds,
};
use crate::selectable_text::{
    BodyClickedToken, BodyInteractionOutcome, BodyLineHighlighter, HydratedBodyPool,
    SelectableBodyEvent, build_selectable_body, build_unhydrated_body_fallback,
    default_url_highlighter,
};
use crate::theme::AppPalette;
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
    pub estimated_heights: HashMap<u64, f32>,
    pub total_content_height: f32,
}

impl MeasuredLayoutCache {
    pub fn ensure_key(&mut self, expected_key: u64) {
        if self.geometry_key != expected_key {
            self.geometry_key = expected_key;
            self.card_heights.clear();
            self.card_widths.clear();
            self.card_y_offsets.clear();
            self.estimated_heights.clear();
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
    keys: Vec<u64>,
    cached_trees: HashMap<u64, iced::advanced::widget::Tree>,
    laid_out_keys: std::collections::HashSet<u64>,
    laid_out_geom_key: u64,
    laid_out_max_w: f32,
    flex_cache: iced::advanced::layout::flex::Cache,
}

fn subtree_has_valid_layout(tree: &iced::advanced::widget::Tree) -> bool {
    if !tree.children.is_empty() && tree.size == Size::ZERO {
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

        if state.keys == self.keys && tree.children.len() == self.children.len() {
            for (&key, (child_tree, child)) in self
                .keys
                .iter()
                .zip(tree.children.iter_mut().zip(self.children.iter_mut()))
            {
                if child_tree.tag != child.tag() {
                    state.laid_out_keys.remove(&key);
                }
                child_tree.diff(child);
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
                Some(existing) => {
                    if existing.tag != child.tag() {
                        state.laid_out_keys.remove(&key);
                    }
                    existing
                }
                None => {
                    state.laid_out_keys.remove(&key);
                    iced::advanced::widget::Tree::new(&*child)
                }
            };
            child_tree.diff(child);
            tree.children.push(child_tree);
            state.keys.push(key);
        }

        if state.cached_trees.len() > MAX_RECYCLED_WIDGET_TREES {
            state.cached_trees.clear();
            state.laid_out_keys.clear();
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
            if state.laid_out_geom_key != self.geometry_key
                || (state.laid_out_max_w - max_cross).abs() >= 0.5
            {
                state.laid_out_geom_key = self.geometry_key;
                state.laid_out_max_w = max_cross;
                state.laid_out_keys.clear();
            }

            let total_spacing = self.spacing * self.children.len().saturating_sub(1) as f32;
            let mut available = inner_limits.max.height - total_spacing;
            let main_compress = inner_limits.compression.height;
            let compression = Size::new(false, main_compress);
            let mut cross = 0.0f32;

            for (i, child) in self.children.iter_mut().enumerate() {
                let key = self.keys[i];
                let can_reuse = key < VIRTUAL_STREAM_SENTINEL_START
                    && state.laid_out_keys.contains(&key)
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
                        state.laid_out_keys.insert(key);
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
            state.laid_out_keys.clear();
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

/// Messages emitted by [`VirtualStreamController`] for scroll tracking, focus selection,
/// inline media/body expansion toggles, and post-layout bounds resolution.
#[derive(Debug, Clone)]
pub enum VirtualStreamMessage<SubKey = ()> {
    Scrolled(iced::widget::scrollable::Viewport),
    FocusItem {
        index: usize,
        sub_key: Option<SubKey>,
    },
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
pub enum VirtualStreamOutcome<SubKey = ()> {
    None,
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
        token: BodyClickedToken,
        is_secondary: bool,
    },
}

/// Embeddable per-tab controller driving [`VirtualStream`], [`KeyedVirtualColumn`],
/// [`MeasuredLayoutCache`], window-hydrated [`HydratedBodyPool`] selectable body text, and
/// two-phase post-layout scroll stabilization.
pub struct VirtualStreamController<SubKey = ()> {
    pub stream: VirtualStream<SubKey>,
    pub measured_cache: Arc<RwLock<MeasuredLayoutCache>>,
    pub body_pool: HydratedBodyPool<SubKey>,
    pub highlighter: Arc<dyn BodyLineHighlighter>,
}

impl<SubKey: std::fmt::Debug> std::fmt::Debug for VirtualStreamController<SubKey> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirtualStreamController")
            .field("stream", &self.stream)
            .field("measured_cache", &self.measured_cache)
            .field("body_pool", &self.body_pool)
            .finish()
    }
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
            body_pool: self.body_pool.clone(),
            highlighter: Arc::clone(&self.highlighter),
        }
    }
}

impl<SubKey> VirtualStreamController<SubKey> {
    pub fn new() -> Self {
        Self {
            stream: VirtualStream::new(),
            measured_cache: Arc::new(RwLock::new(MeasuredLayoutCache::default())),
            body_pool: HydratedBodyPool::new(),
            highlighter: default_url_highlighter(),
        }
    }

    pub fn with_highlighter(mut self, highlighter: Arc<dyn BodyLineHighlighter>) -> Self {
        self.highlighter = highlighter;
        self
    }

    pub fn set_highlighter(&mut self, highlighter: Arc<dyn BodyLineHighlighter>) {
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
    #[allow(clippy::too_many_arguments)]
    pub fn selectable_body<'a, Message: Clone + 'a>(
        &'a self,
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
        fallback_text: &str,
        palette: &AppPalette,
        font_scale: f32,
        base_font_size: f32,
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
                palette,
                font_scale,
                base_font_size,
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
            build_unhydrated_body_fallback(
                fallback_text,
                palette,
                font_scale,
                base_font_size,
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

    /// Processes a [`VirtualStreamMessage`] using default [`stream_media_id`] media-slot IDs.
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
        SubKey: Clone + Eq + Hash + MaybeSend + 'static,
    {
        self.update_with_media_id(
            msg,
            scroller_id,
            est_heights,
            card_spacing,
            vertical_padding,
            resolve_card_id,
            |_idx, item_key, _sub| stream_media_id(item_key),
            map_msg,
        )
    }

    /// Processes a [`VirtualStreamMessage`] with custom card and media widget ID resolvers,
    /// handling deadband-filtered viewport scroll updates, symmetrical focus clamping, card
    /// click-focus, inline media expansion, and post-layout scroll stabilization.
    #[allow(clippy::too_many_arguments)]
    pub fn update_with_media_id<Message: MaybeSend + 'static>(
        &mut self,
        msg: VirtualStreamMessage<SubKey>,
        scroller_id: impl Into<Id>,
        est_heights: &[f32],
        card_spacing: f32,
        vertical_padding: f32,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        resolve_media_id: impl Fn(usize, u64, Option<&SubKey>) -> Id,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> (VirtualStreamOutcome<SubKey>, Task<Message>)
    where
        SubKey: Clone + Eq + Hash + MaybeSend + 'static,
    {
        self.update_inner(
            msg,
            scroller_id,
            est_heights,
            card_spacing,
            vertical_padding,
            resolve_card_id,
            resolve_media_id,
            None::<fn(usize) -> Option<(u64, Cow<'static, str>)>>,
            map_msg,
        )
    }

    /// Processes a [`VirtualStreamMessage`] while keeping [`Self::body_pool`] automatically
    /// synchronized with [`VirtualStreamPlan`]'s mounted hydration ranges on scroll and focus moves.
    #[allow(clippy::too_many_arguments)]
    pub fn update_with_bodies<'b, Message: MaybeSend + 'static>(
        &mut self,
        msg: VirtualStreamMessage<SubKey>,
        scroller_id: impl Into<Id>,
        est_heights: &[f32],
        card_spacing: f32,
        vertical_padding: f32,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        resolve_media_id: impl Fn(usize, u64, Option<&SubKey>) -> Id,
        item_body: impl FnMut(usize) -> Option<(u64, Cow<'b, str>)>,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> (VirtualStreamOutcome<SubKey>, Task<Message>)
    where
        SubKey: Clone + Eq + Hash + MaybeSend + 'static,
    {
        self.update_inner(
            msg,
            scroller_id,
            est_heights,
            card_spacing,
            vertical_padding,
            resolve_card_id,
            resolve_media_id,
            Some(item_body),
            map_msg,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn update_inner<'b, Message: MaybeSend + 'static>(
        &mut self,
        msg: VirtualStreamMessage<SubKey>,
        scroller_id: impl Into<Id>,
        est_heights: &[f32],
        card_spacing: f32,
        vertical_padding: f32,
        resolve_card_id: impl Fn(usize, Option<&SubKey>) -> Id,
        resolve_media_id: impl Fn(usize, u64, Option<&SubKey>) -> Id,
        mut item_body: Option<impl FnMut(usize) -> Option<(u64, Cow<'b, str>)>>,
        map_msg: impl Fn(VirtualStreamMessage<SubKey>) -> Message + MaybeSend + 'static,
    ) -> (VirtualStreamOutcome<SubKey>, Task<Message>)
    where
        SubKey: Clone + Eq + Hash + MaybeSend + 'static,
    {
        let scroller = scroller_id.into();
        let sync_pool = |this: &mut Self,
                         body_fn: &mut Option<_>| {
            if let Some(f) = body_fn.as_mut()
                && !est_heights.is_empty()
            {
                let focused = Some(this.stream.focused_idx.min(est_heights.len() - 1));
                let plan = compute_virtual_stream_plan_with_spacing(
                    est_heights,
                    this.stream.effective_plan_scroll_y(),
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
                    Some(StreamScrollTarget::AlignEdge {
                        index,
                        sub_key,
                        align_top,
                    })
                    | Some(StreamScrollTarget::AlignBody {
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
                    sync_pool(self, &mut item_body);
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
                    return (
                        VirtualStreamOutcome::None,
                        scroll_by(
                            scroller,
                            AbsoluteOffset { x: 0.0, y: delta },
                            iced::widget::operation::Animation::Instant,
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
        bough_core::is_within_geometry_lookahead(
            index,
            len,
            focused_vis_idx,
            scroll_y,
            content_height,
        )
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
        let has_suppressed_clamp = self.stream.suppress_next_scroll_focus_clamp;

        scrollable(col.into_element())
            .id(config.scroller_id)
            .auto_scroll(true)
            .on_scroll(move |scroll| {
                let vp = scroll.viewport;
                let new_y = vp.absolute_offset().y;
                if scroll.origin.is_none()
                    || has_realign
                    || has_suppressed_clamp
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
        SubKey: Eq + Hash + 'a,
    {
        let vp_w = self.stream.viewport_width.max(320.0);
        let vp_h = self.stream.viewport_height.max(240.0);
        let h_stream_pad = (config.padding.left + config.padding.right).max(0.0);
        let width_mode = config.width_mode;
        let max_card_width = config.max_card_width;
        let geometry_key = self.effective_geometry_key(&config, vp_w, vp_h);

        self.view_custom(
            len,
            focused_vis_idx,
            config,
            |idx, exact| {
                let (raw_key, spec) = spec_for_item(idx);
                let safe_key = clamp_stream_item_key(raw_key);
                if let Ok(guard) = self.measured_cache.read() {
                    if let Some((_, cached_h)) = guard.get_dims(geometry_key, safe_key) {
                        return (safe_key, cached_h);
                    }
                    if !exact
                        && guard.geometry_key == geometry_key
                        && let Some(&est_h) = guard.estimated_heights.get(&safe_key)
                    {
                        return (safe_key, est_h);
                    }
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
                if let Ok(mut guard) = self.measured_cache.write() {
                    guard.ensure_key(geometry_key);
                    if exact {
                        guard.card_widths.entry(safe_key).or_insert(outer_w);
                        guard.card_heights.entry(safe_key).or_insert(outer_h);
                    } else {
                        guard.estimated_heights.entry(safe_key).or_insert(outer_h);
                    }
                }
                (safe_key, outer_h)
            },
            |idx| {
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
                        let (raw_key, spec) = spec_for_item(idx);
                        let safe_key = clamp_stream_item_key(raw_key);
                        let cached_w = self
                            .measured_cache
                            .read()
                            .ok()
                            .and_then(|g| g.get_dims(geometry_key, safe_key).map(|(w, _)| w))
                            .filter(|&w| w > 0.0);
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

    /// Renders a virtualized stream of [`crate::universal_card::UniversalCard`]s where item keys
    /// are resolved up front without allocating [`UniversalCardSpec`]s on [`MeasuredLayoutCache`]
    /// hits.
    #[allow(clippy::too_many_arguments)]
    pub fn view_cards_with_keys<'a, 's, Message: 'a>(
        &self,
        len: usize,
        focused_vis_idx: Option<usize>,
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

        let safe_keys: Vec<u64> = (0..len)
            .map(|i| clamp_stream_item_key(key_for_item(i)))
            .collect();
        let mut cached_exact: Vec<Option<(f32, f32)>> = vec![None; len];
        let mut cached_est: Vec<Option<f32>> = vec![None; len];
        {
            if let Ok(guard) = self.measured_cache.read()
                && guard.geometry_key == geometry_key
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

        let mut est_heights = Vec::with_capacity(len);
        let mut new_exact: Vec<(u64, f32, f32)> = Vec::new();
        let mut new_est: Vec<(u64, f32)> = Vec::new();

        for i in 0..len {
            let exact = Self::should_use_exact_shaping(
                i,
                len,
                focused_vis_idx,
                self.stream.scroll_y,
                self.stream.content_height,
            );
            if let Some((_, h)) = cached_exact[i] {
                est_heights.push(h.max(24.0));
                continue;
            }
            if !exact && let Some(eh) = cached_est[i] {
                est_heights.push(eh.max(24.0));
                continue;
            }
            let spec = spec_for_item(i);
            let (_, outer_w, outer_h) = compute_universal_card_geometry(
                &spec,
                width_mode,
                max_card_width,
                vp_w,
                vp_h,
                h_stream_pad,
                exact,
            );
            if exact {
                cached_exact[i] = Some((outer_w, outer_h));
                new_exact.push((safe_keys[i], outer_w, outer_h));
            } else {
                cached_est[i] = Some(outer_h);
                new_est.push((safe_keys[i], outer_h));
            }
            est_heights.push(outer_h.max(24.0));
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
                if cached_exact[vis_i].is_some() {
                    continue;
                }
                let spec = spec_for_item(vis_i);
                let (_, outer_w, exact_h) = compute_universal_card_geometry(
                    &spec,
                    width_mode,
                    max_card_width,
                    vp_w,
                    vp_h,
                    h_stream_pad,
                    true,
                );
                cached_exact[vis_i] = Some((outer_w, exact_h));
                new_exact.push((safe_keys[vis_i], outer_w, exact_h));
                let resolved_h = exact_h.max(24.0);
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

        if (!new_exact.is_empty() || !new_est.is_empty())
            && let Ok(mut guard) = self.measured_cache.write()
        {
            guard.ensure_key(geometry_key);
            for (sk, w, h) in new_exact {
                guard.card_widths.entry(sk).or_insert(w);
                guard.card_heights.entry(sk).or_insert(h);
            }
            for (sk, eh) in new_est {
                guard.estimated_heights.entry(sk).or_insert(eh);
            }
        }

        let resolve_width = |idx: usize| -> (Length, f32) {
            match width_mode {
                CardWidthMode::Expand => (Length::Fill, (vp_w - h_stream_pad).max(200.0)),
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
                    if let Some((w, _)) = cached_exact[idx].filter(|&(w, _)| w > 0.0) {
                        (Length::Fixed(w), w)
                    } else {
                        let spec = spec_for_item(idx);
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
            let (width_len, outer_w) = resolve_width(idx);
            col.push(safe_keys[idx], render_card(idx, width_len, outer_w));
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
                let (width_len, outer_w) = resolve_width(idx);
                col.push(safe_keys[idx], render_card(idx, width_len, outer_w));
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
        let has_suppressed_clamp = self.stream.suppress_next_scroll_focus_clamp;

        scrollable(col.into_element())
            .id(config.scroller_id)
            .auto_scroll(true)
            .on_scroll(move |scroll| {
                let vp = scroll.viewport;
                let new_y = vp.absolute_offset().y;
                if scroll.origin.is_none()
                    || has_realign
                    || has_suppressed_clamp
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
}
