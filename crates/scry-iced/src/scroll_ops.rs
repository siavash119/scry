//! Domain-neutral viewport scroll-clamping geometry, widget bounds `Operation`s, and
//! high-level `scroll_into_view` tasks shared across browser plugins.

use iced::advanced::widget::{Id, Operation, operation};
use iced::widget::operation::scrollable::{AbsoluteOffset, scroll_by};
use iced::{Rectangle, Task, Vector};
pub use scry_core::{DEFAULT_SCROLL_INSET, ScrollAlignmentMode};
use scry_core::{
    VerticalSpan, compute_expanded_media_vertical_scroll_delta, compute_vertical_scroll_delta,
};

#[inline]
fn rect_to_span(r: Rectangle) -> VerticalSpan {
    VerticalSpan::from_top_height(r.y, r.height)
}

/// Returns a slim vertical `scrollable::Direction` (`width: 6, scroller_width: 6, spacing: 6`)
/// that reserves dedicated layout gutter space when visible so the scrollbar never overlays
/// right-aligned controls (close buttons, action pills, keycaps, or badges).
pub fn slim_vertical_scrollbar() -> iced::widget::scrollable::Direction {
    iced::widget::scrollable::Direction::Vertical(
        iced::widget::scrollable::Scrollbar::new()
            .width(6)
            .scroller_width(6)
            .spacing(6),
    )
}

/// Marker trait mirroring `iced`'s desktop `Send` requirement for task output types.
pub trait MaybeSend: Send {}
impl<T: Send> MaybeSend for T {}

/// Resolved screen-space bounds of a target card and its enclosing scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetPlacement {
    pub card_screen_bounds: Rectangle,
    pub viewport_screen_bounds: Rectangle,
}

/// Screen-space bounds of an inline media element and its optional enclosing card inside a
/// scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExpandedMediaPlacement {
    pub media_screen_bounds: Rectangle,
    pub post_screen_bounds: Option<Rectangle>,
    pub viewport_screen_bounds: Rectangle,
    pub content_height: Option<f32>,
}

/// Computes the vertical scroll adjustment needed to satisfy `mode` inside the scrollable
/// viewport using a caller-specified vertical `inset` (clamped to `>= 0.0`).
pub fn compute_placement_scroll_delta_with_inset(
    placement: &WidgetPlacement,
    mode: ScrollAlignmentMode,
    inset: f32,
) -> Option<f32> {
    compute_placement_scroll_delta_with_options(
        placement,
        mode,
        inset,
        scry_core::FocusScrollAlignment::NearestEdge,
    )
}

/// Computes the signed vertical scroll delta (`+` = scroll down, `-` = scroll up) required to
/// satisfy `mode` with `inset` and `focus_alignment`, returning `None` when already aligned.
pub fn compute_placement_scroll_delta_with_options(
    placement: &WidgetPlacement,
    mode: ScrollAlignmentMode,
    inset: f32,
    focus_alignment: scry_core::FocusScrollAlignment,
) -> Option<f32> {
    compute_vertical_scroll_delta(
        rect_to_span(placement.card_screen_bounds),
        rect_to_span(placement.viewport_screen_bounds),
        mode,
        inset,
        focus_alignment,
    )
}

/// Computes the vertical scroll adjustment needed to satisfy `mode` inside the scrollable
/// viewport using [`DEFAULT_SCROLL_INSET`] (`12.0`px).
pub fn compute_placement_scroll_delta(
    placement: &WidgetPlacement,
    mode: ScrollAlignmentMode,
) -> Option<f32> {
    compute_placement_scroll_delta_with_inset(placement, mode, DEFAULT_SCROLL_INSET)
}

/// Computes the vertical scroll adjustment needed to keep a collapsed card visible inside the
/// scrollable viewport using [`DEFAULT_SCROLL_INSET`] (`12.0`px).
pub fn compute_collapse_scroll_delta(placement: &WidgetPlacement) -> Option<f32> {
    compute_placement_scroll_delta(placement, ScrollAlignmentMode::CollapsedCard)
}

/// Computes the vertical scroll adjustment after inline media expansion or collapse using a
/// caller-specified vertical `inset`.
pub fn compute_expanded_media_scroll_delta_with_inset(
    placement: &ExpandedMediaPlacement,
    is_expanded: bool,
    is_selected_post: bool,
    inset: f32,
) -> Option<f32> {
    compute_expanded_media_vertical_scroll_delta(
        rect_to_span(placement.media_screen_bounds),
        placement.post_screen_bounds.map(rect_to_span),
        rect_to_span(placement.viewport_screen_bounds),
        is_expanded,
        is_selected_post,
        inset,
    )
}

/// Computes the vertical scroll adjustment after inline media expansion or collapse using
/// [`DEFAULT_SCROLL_INSET`] (`12.0`px).
pub fn compute_expanded_media_scroll_delta(
    placement: &ExpandedMediaPlacement,
    is_expanded: bool,
    is_selected_post: bool,
) -> Option<f32> {
    compute_expanded_media_scroll_delta_with_inset(
        placement,
        is_expanded,
        is_selected_post,
        DEFAULT_SCROLL_INSET,
    )
}

/// Single-pass widget tree [`Operation`] resolving `target`'s screen-space bounds inside its
/// enclosing scrollable viewport.
pub fn find_bounds(target: impl Into<Id>) -> impl Operation<Option<WidgetPlacement>> {
    struct FindBounds {
        target: Id,
        active_scrollable: Option<(Vector, Rectangle)>,
        pending_scrollable: Option<(Vector, Rectangle)>,
        placement: Option<WidgetPlacement>,
    }

    impl Operation<Option<WidgetPlacement>> for FindBounds {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn Operation<Option<WidgetPlacement>>),
        ) {
            let pushed = self.pending_scrollable.take();
            let prev = self.active_scrollable;
            if let Some((child_translation, child_bounds)) = pushed {
                self.active_scrollable = Some(match prev {
                    Some((parent_translation, parent_viewport)) => {
                        (parent_translation + child_translation, parent_viewport)
                    }
                    None => (child_translation, child_bounds),
                });
            }
            if self.placement.is_none() {
                operate(self);
            }
            self.active_scrollable = prev;
            self.pending_scrollable = None;
        }

        fn scrollable(
            &mut self,
            _id: Option<&Id>,
            bounds: Rectangle,
            _content: iced::Size,
            translation: Vector,
            _state: &mut dyn operation::Scrollable,
        ) {
            self.pending_scrollable = Some((translation, bounds));
        }

        fn container(&mut self, id: Option<&Id>, bounds: Rectangle, _viewport: &Rectangle) {
            if self.placement.is_some() {
                return;
            }

            if id == Some(&self.target)
                && let Some((translation, viewport_bounds)) = self.active_scrollable
            {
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
        target: target.into(),
        active_scrollable: None,
        pending_scrollable: None,
        placement: None,
    }
}

/// Single-pass widget tree [`Operation`] resolving both `media_target` and its enclosing
/// `post_target` (if provided) inside the active scrollable viewport.
pub fn find_expanded_media_bounds(
    media_target: impl Into<Id>,
    post_target: Option<Id>,
) -> impl Operation<Option<ExpandedMediaPlacement>> {
    struct FindExpandedMediaBounds {
        media_target: Id,
        post_target: Option<Id>,
        active_scrollable: Option<(Vector, Rectangle, f32)>,
        pending_scrollable: Option<(Vector, Rectangle, f32)>,
        media_screen_bounds: Option<Rectangle>,
        post_screen_bounds: Option<Rectangle>,
        resolved_viewport: Option<(Rectangle, f32)>,
    }

    impl FindExpandedMediaBounds {
        fn is_complete(&self) -> bool {
            self.media_screen_bounds.is_some()
                && (self.post_target.is_none() || self.post_screen_bounds.is_some())
        }
    }

    impl Operation<Option<ExpandedMediaPlacement>> for FindExpandedMediaBounds {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn Operation<Option<ExpandedMediaPlacement>>),
        ) {
            let pushed = self.pending_scrollable.take();
            let prev = self.active_scrollable;
            if let Some((child_translation, child_bounds, child_content_h)) = pushed {
                self.active_scrollable = Some(match prev {
                    Some((parent_translation, parent_viewport, parent_content_h)) => (
                        parent_translation + child_translation,
                        parent_viewport,
                        parent_content_h,
                    ),
                    None => (child_translation, child_bounds, child_content_h),
                });
            }
            if !self.is_complete() {
                operate(self);
            }
            self.active_scrollable = prev;
            self.pending_scrollable = None;
        }

        fn scrollable(
            &mut self,
            _id: Option<&Id>,
            bounds: Rectangle,
            content: iced::Size,
            translation: Vector,
            _state: &mut dyn operation::Scrollable,
        ) {
            self.pending_scrollable = Some((translation, bounds, content.height));
        }

        fn container(&mut self, id: Option<&Id>, bounds: Rectangle, _viewport: &Rectangle) {
            if self.is_complete() {
                return;
            }
            let Some((translation, viewport_bounds, content_h)) = self.active_scrollable else {
                return;
            };
            if self.post_screen_bounds.is_none()
                && let Some(ref p_target) = self.post_target
                && id == Some(p_target)
            {
                self.post_screen_bounds = Some(bounds - translation);
                self.resolved_viewport = Some((viewport_bounds, content_h));
            }
            if self.media_screen_bounds.is_none() && id == Some(&self.media_target) {
                self.media_screen_bounds = Some(bounds - translation);
                self.resolved_viewport = Some((viewport_bounds, content_h));
            }
        }

        fn finish(&self) -> operation::Outcome<Option<ExpandedMediaPlacement>> {
            operation::Outcome::Some(self.media_screen_bounds.zip(self.resolved_viewport).map(
                |(media_screen_bounds, (viewport_screen_bounds, content_h))| {
                    ExpandedMediaPlacement {
                        media_screen_bounds,
                        post_screen_bounds: self.post_screen_bounds,
                        viewport_screen_bounds,
                        content_height: Some(content_h),
                    }
                },
            ))
        }
    }

    FindExpandedMediaBounds {
        media_target: media_target.into(),
        post_target,
        active_scrollable: None,
        pending_scrollable: None,
        media_screen_bounds: None,
        post_screen_bounds: None,
        resolved_viewport: None,
    }
}

/// Maps a boolean smooth-scrolling preference onto [`iced::widget::operation::Animation`].
#[inline]
pub fn scroll_animation(smooth: bool) -> iced::widget::operation::Animation {
    if smooth {
        iced::widget::operation::Animation::Smooth
    } else {
        iced::widget::operation::Animation::Instant
    }
}

/// Locates `target_id` inside `scrollable_id` and scrolls by the minimal delta required to
/// satisfy `mode` using a caller-specified vertical `inset` and `smooth` animation preference.
pub fn scroll_into_view_with_inset_animated<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    target_id: impl Into<Id>,
    mode: ScrollAlignmentMode,
    inset: f32,
    smooth: bool,
) -> Task<M> {
    scroll_into_view_with_options(
        scrollable_id,
        target_id,
        mode,
        inset,
        smooth,
        scry_core::FocusScrollAlignment::NearestEdge,
    )
}

/// Locates `target_id` inside `scrollable_id` and scrolls by the delta required to satisfy `mode`
/// using `inset`, `smooth`, and `focus_alignment`.
pub fn scroll_into_view_with_options<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    target_id: impl Into<Id>,
    mode: ScrollAlignmentMode,
    inset: f32,
    smooth: bool,
    focus_alignment: scry_core::FocusScrollAlignment,
) -> Task<M> {
    let scroller = scrollable_id.into();
    let target = target_id.into();
    let anim = scroll_animation(smooth);
    iced::advanced::widget::operate(find_bounds(target)).then(move |placement| {
        if let Some(ref p) = placement
            && let Some(delta) =
                compute_placement_scroll_delta_with_options(p, mode, inset, focus_alignment)
        {
            scroll_by(scroller.clone(), AbsoluteOffset { x: 0.0, y: delta }, anim)
        } else {
            Task::none()
        }
    })
}

/// Locates `target_id` inside `scrollable_id` and scrolls by the minimal delta required to
/// satisfy `mode` using a caller-specified vertical `inset`.
pub fn scroll_into_view_with_inset<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    target_id: impl Into<Id>,
    mode: ScrollAlignmentMode,
    inset: f32,
) -> Task<M> {
    scroll_into_view_with_inset_animated(scrollable_id, target_id, mode, inset, false)
}

/// Locates `target_id` inside `scrollable_id` and scrolls by the minimal delta required to
/// satisfy `mode` using [`DEFAULT_SCROLL_INSET`] (`12.0`px) and `smooth` animation preference.
pub fn scroll_into_view_animated<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    target_id: impl Into<Id>,
    mode: ScrollAlignmentMode,
    smooth: bool,
) -> Task<M> {
    scroll_into_view_with_inset_animated(scrollable_id, target_id, mode, DEFAULT_SCROLL_INSET, smooth)
}

/// Locates `target_id` inside `scrollable_id` and scrolls by the minimal delta required to
/// satisfy `mode` using [`DEFAULT_SCROLL_INSET`] (`12.0`px).
pub fn scroll_into_view<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    target_id: impl Into<Id>,
    mode: ScrollAlignmentMode,
) -> Task<M> {
    scroll_into_view_with_inset(scrollable_id, target_id, mode, DEFAULT_SCROLL_INSET)
}

/// Locates `media_target` (and optional `post_target`) inside `scrollable_id` and scrolls to
/// keep expanded or collapsed inline media properly aligned in view using `smooth` animation.
pub fn scroll_expanded_media_into_view_animated<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    media_target: impl Into<Id>,
    post_target: Option<Id>,
    is_expanded: bool,
    is_selected_post: bool,
    smooth: bool,
) -> Task<M> {
    let scroller = scrollable_id.into();
    let media = media_target.into();
    let anim = scroll_animation(smooth);
    iced::advanced::widget::operate(find_expanded_media_bounds(media, post_target)).then(
        move |placement| {
            if let Some(ref p) = placement
                && let Some(delta) =
                    compute_expanded_media_scroll_delta(p, is_expanded, is_selected_post)
            {
                scroll_by(scroller.clone(), AbsoluteOffset { x: 0.0, y: delta }, anim)
            } else {
                Task::none()
            }
        },
    )
}

/// Locates `media_target` (and optional `post_target`) inside `scrollable_id` and scrolls to
/// keep expanded or collapsed inline media properly aligned in view.
pub fn scroll_expanded_media_into_view<M: MaybeSend + 'static>(
    scrollable_id: impl Into<Id>,
    media_target: impl Into<Id>,
    post_target: Option<Id>,
    is_expanded: bool,
    is_selected_post: bool,
) -> Task<M> {
    scroll_expanded_media_into_view_animated(
        scrollable_id,
        media_target,
        post_target,
        is_expanded,
        is_selected_post,
        false,
    )
}

/// Translates toolkit-free [`scry_runtime::ScrollIntent`]s into Iced scrollable [`Task`]s using
/// caller-supplied `scroller_id` and `slot_id` widget ID resolvers and `smooth` animation preference.
pub fn execute_scroll_intents_with_animation<M: MaybeSend + 'static>(
    intents: &[scry_runtime::ScrollIntent],
    smooth: bool,
    scroller_id: impl Fn(scry_core::TabId, &scry_runtime::StreamScrollerKind) -> Id,
    slot_id: impl Fn(
        scry_core::TabId,
        u64,
        Option<&[u64]>,
        scry_runtime::ScrollSlot,
    ) -> Id,
) -> Task<M> {
    execute_scroll_intents_with_scroll_prefs(
        intents,
        scry_core::ScrollPrefs {
            smooth_wheel: false,
            smooth_keyboard: smooth,
            focus_alignment: scry_core::FocusScrollAlignment::NearestEdge,
        },
        scroller_id,
        slot_id,
    )
}

/// Translates toolkit-free [`scry_runtime::ScrollIntent`]s into Iced scrollable [`Task`]s using
/// caller-supplied `scroller_id` and `slot_id` widget ID resolvers and bundled [`scry_core::ScrollPrefs`].
pub fn execute_scroll_intents_with_scroll_prefs<M: MaybeSend + 'static>(
    intents: &[scry_runtime::ScrollIntent],
    scroll_prefs: scry_core::ScrollPrefs,
    scroller_id: impl Fn(scry_core::TabId, &scry_runtime::StreamScrollerKind) -> Id,
    slot_id: impl Fn(
        scry_core::TabId,
        u64,
        Option<&[u64]>,
        scry_runtime::ScrollSlot,
    ) -> Id,
) -> Task<M> {
    use scry_runtime::{ScrollAlignMode, ScrollOp, ScrollSlot};
    use iced::widget::operation::scrollable::{RelativeOffset, scroll_to, snap_to};

    let smooth = scroll_prefs.smooth_keyboard;
    let focus_alignment = scroll_prefs.focus_alignment;
    let anim = scroll_animation(smooth);
    let mut tasks = Vec::with_capacity(intents.len());
    for intent in intents {
        let scroller = scroller_id(intent.tab_id, &intent.scroller);
        let t = match &intent.op {
            ScrollOp::SnapTop => snap_to(scroller, RelativeOffset::START, anim),
            ScrollOp::SnapBottom => snap_to(scroller, RelativeOffset::END, anim),
            ScrollOp::ScrollBy(delta) => {
                scroll_by(scroller, AbsoluteOffset { x: 0.0, y: *delta }, anim)
            }
            ScrollOp::ScrollToY(y) => scroll_to(
                scroller,
                AbsoluteOffset {
                    x: None,
                    y: Some(*y),
                },
                scroll_animation(false),
            ),
            ScrollOp::AlignItem {
                item_key,
                sub_path,
                slot,
                mode,
            } => {
                let target = slot_id(intent.tab_id, *item_key, sub_path.as_deref(), *slot);
                match mode {
                    ScrollAlignMode::ExpandedMedia {
                        is_expanded,
                        is_selected,
                    } => {
                        let card = slot.is_media().then(|| {
                            slot_id(
                                intent.tab_id,
                                *item_key,
                                sub_path.as_deref(),
                                ScrollSlot::Card,
                            )
                        });
                        scroll_expanded_media_into_view_animated(
                            scroller,
                            target,
                            card,
                            *is_expanded,
                            *is_selected,
                            smooth,
                        )
                    }
                    ScrollAlignMode::FocusStep { is_down } => scroll_into_view_with_options(
                        scroller,
                        target,
                        ScrollAlignmentMode::FocusStep { is_down: *is_down },
                        DEFAULT_SCROLL_INSET,
                        smooth,
                        focus_alignment,
                    ),
                    ScrollAlignMode::AlignEdge { align_top } => scroll_into_view_animated(
                        scroller,
                        target,
                        ScrollAlignmentMode::AlignEdge {
                            align_top: *align_top,
                        },
                        smooth,
                    ),
                    ScrollAlignMode::ExpandedCard => scroll_into_view_animated(
                        scroller,
                        target,
                        ScrollAlignmentMode::ExpandedCard,
                        smooth,
                    ),
                    ScrollAlignMode::CollapsedCard => scroll_into_view_animated(
                        scroller,
                        target,
                        ScrollAlignmentMode::CollapsedCard,
                        smooth,
                    ),
                }
            }
        };
        tasks.push(t);
    }
    Task::batch(tasks)
}

/// Translates toolkit-free [`scry_runtime::ScrollIntent`]s into Iced scrollable [`Task`]s using
/// caller-supplied `scroller_id` and `slot_id` widget ID resolvers.
pub fn execute_scroll_intents<M: MaybeSend + 'static>(
    intents: &[scry_runtime::ScrollIntent],
    scroller_id: impl Fn(scry_core::TabId, &scry_runtime::StreamScrollerKind) -> Id,
    slot_id: impl Fn(
        scry_core::TabId,
        u64,
        Option<&[u64]>,
        scry_runtime::ScrollSlot,
    ) -> Id,
) -> Task<M> {
    execute_scroll_intents_with_animation(intents, false, scroller_id, slot_id)
}

/// Widget tree [`Operation`] scrolling `target` by `offset` (`Animation::Instant`), useful for
/// headless integration tests and custom scroll coordinators.
pub fn scroll_by_offset_op(target: impl Into<Id>, offset: AbsoluteOffset) -> impl Operation<()> {
    struct ScrollByOffset {
        target: Id,
        offset: AbsoluteOffset,
    }

    impl Operation<()> for ScrollByOffset {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            content: iced::Size,
            _translation: Vector,
            state: &mut dyn operation::Scrollable,
        ) {
            if id == Some(&self.target) {
                state.scroll_by(
                    self.offset,
                    iced::widget::operation::Animation::Instant,
                    bounds,
                    content,
                );
            }
        }
    }

    ScrollByOffset {
        target: target.into(),
        offset,
    }
}

/// Hold duration threshold (`220ms`) distinguishing a quick middle-click toggle from a
/// press-and-hold middle-mouse auto-scroll gesture that clears on release.
pub const AUTOSCROLL_HOLD_DURATION: std::time::Duration =
    std::time::Duration::from_millis(scry_core::AUTOSCROLL_HOLD_DURATION_MS);

/// Pointer movement threshold (`6.0px`) while the middle mouse button is held that classifies the
/// press as a hold-and-drag auto-scroll gesture (clearing on button release).
pub use scry_core::AUTOSCROLL_HOLD_DRAG_PX;

const ICED_AUTOSCROLL_DEADZONE_PX: f32 = 20.0;

/// Wraps an [`iced::widget::Scrollable`] with reliable middle-mouse auto-scroll lifecycle
/// management:
///
/// - **Quick middle-click (`< 220ms`, `<= 6px` drift):** toggles auto-scroll ON/OFF.
/// - **Click-and-hold middle mouse (`>= 220ms` or `> 6px` drag while held):** auto-scrolls while
///   held and clears immediately on `ButtonReleased(Middle)`.
/// - **Self-healing state:** clears orphaned `ScrollerGrabbed` / `RailHeld` states on window
///   unfocus or before middle-press, shields active auto-scroll from Wayland `ModifiersChanged` /
///   `KeyReleased` events, and keeps redraws alive whenever deflected outside the deadzone.
pub fn autoscroll_scrollable<'a, Message: 'a, Content>(
    scroller: iced::widget::Scrollable<'a, Message, Content>,
) -> iced::Element<'a, Message>
where
    Content: iced::advanced::Widget<Message, iced::Theme, iced::Renderer> + 'a,
{
    autoscroll_scrollable_keyed(0, scroller)
}

/// Like [`autoscroll_scrollable`], but scopes middle-click auto-scroll state to `scope_key`
/// (typically `tab_id`) so switching tabs via keyboard cancels any active auto-scroll
/// instead of bleeding it into the newly focused tab.
pub fn autoscroll_scrollable_keyed<'a, Message: 'a, Content>(
    scope_key: u64,
    scroller: iced::widget::Scrollable<'a, Message, Content>,
) -> iced::Element<'a, Message>
where
    Content: iced::advanced::Widget<Message, iced::Theme, iced::Renderer> + 'a,
{
    use iced::Widget as _;
    ScrollableAutoScrollGuard {
        scope_key,
        child: scroller.auto_scroll(true).boxed(),
    }
    .boxed()
}

static AUTOSCROLL_DEBUG_INIT: std::sync::Once = std::sync::Once::new();
static AUTOSCROLL_DEBUG_ENABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static AUTOSCROLL_DEBUG_LAST_TOGGLE_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
static AUTOSCROLL_DEBUG_REDRAW_TICK: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

fn autoscroll_debug_enabled() -> bool {
    AUTOSCROLL_DEBUG_INIT.call_once(|| {
        if std::env::var_os("SCRY_DEBUG_AUTOSCROLL").is_some() {
            AUTOSCROLL_DEBUG_ENABLED.store(true, std::sync::atomic::Ordering::Relaxed);
            eprintln!("[DEBUG-auto] enabled via SCRY_DEBUG_AUTOSCROLL");
        }
    });
    AUTOSCROLL_DEBUG_ENABLED.load(std::sync::atomic::Ordering::Relaxed)
}

fn maybe_toggle_autoscroll_debug(event: &iced::Event) -> bool {
    let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
        physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyD),
        modifiers,
        ..
    }) = event
    else {
        return false;
    };
    if !(modifiers.control() && modifiers.alt() && modifiers.shift()) {
        return false;
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let prev = AUTOSCROLL_DEBUG_LAST_TOGGLE_MS.load(std::sync::atomic::Ordering::Relaxed);
    if now_ms.saturating_sub(prev) < 250 {
        return true;
    }
    AUTOSCROLL_DEBUG_LAST_TOGGLE_MS.store(now_ms, std::sync::atomic::Ordering::Relaxed);
    let next = !autoscroll_debug_enabled();
    AUTOSCROLL_DEBUG_ENABLED.store(next, std::sync::atomic::Ordering::Relaxed);
    eprintln!(
        "[DEBUG-auto] runtime toggle Ctrl+Alt+Shift+d -> {}",
        if next { "ON" } else { "OFF" }
    );
    true
}

#[derive(Debug, Clone, Copy)]
struct ActiveIcedAutoScroll {
    origin: iced::Point,
    current: iced::Point,
    press_wall: std::time::Instant,
    press_sim: Option<std::time::Instant>,
    latest_sim: Option<std::time::Instant>,
    holding_initial_press: bool,
    is_hold_gesture: bool,
}

/// Guards against `iced_winit::FrameClock::quantize` snapping timestamps wildly into the future
/// or repeating the exact same quantized `Instant` across real wall-clock frames (for example,
/// when Wayland/X11 reports `refresh_rate_millihertz == Some(0)` after monitor sleep/DPMS,
/// yielding a 1000-second period and a +500s forward snap).
///
/// - Rejects bogus future timestamps (`sim_now > wall_now + 2s`) and anchors to `wall_now` so
///   timed redraws (e.g., cursor blink) are never scheduled hundreds of seconds in the future and
///   recovery back to normal `sim_now` after DPMS resyncs cleanly.
/// - When `sim_now` advances normally (`sim_now != last_raw_sim` and within `wall_now + 2s`),
///   passes `sim_now` unchanged (preserving deterministic simulated clocks in headless tests).
/// - When `sim_now` repeats within the same frame (`wall_delta < 6ms`, e.g. `iced_winit`'s
///   up-to-3-pass same-frame relayout loop), returns `last_delivered` unchanged so same-frame
///   duplicate guards still hold.
/// - When `sim_now` repeats across a real frame boundary (`wall_delta >= 6ms`), advances
///   monotonically via `last_delivered.checked_add(wall_delta).unwrap_or(wall_now)`.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct MonotonicFrameClock {
    last_raw_sim: Option<std::time::Instant>,
    last_delivered: Option<std::time::Instant>,
    last_wall: Option<std::time::Instant>,
}

const SAME_FRAME_RELAYOUT_THRESHOLD: std::time::Duration = std::time::Duration::from_millis(6);
const MAX_FUTURE_CLOCK_SKEW: std::time::Duration = std::time::Duration::from_secs(2);

impl MonotonicFrameClock {
    pub(crate) fn sanitize(&mut self, sim_now: std::time::Instant) -> (std::time::Instant, bool) {
        self.sanitize_at(sim_now, std::time::Instant::now())
    }

    pub(crate) fn sanitize_at(
        &mut self,
        sim_now: std::time::Instant,
        wall_now: std::time::Instant,
    ) -> (std::time::Instant, bool) {
        let bogus_future = sim_now.saturating_duration_since(wall_now) > MAX_FUTURE_CLOCK_SKEW;
        let raw_changed = self.last_raw_sim != Some(sim_now);
        self.last_raw_sim = Some(sim_now);

        let (delivered, sanitized) = match (self.last_delivered, self.last_wall) {
            (Some(prev_del), Some(prev_wall)) => {
                if !bogus_future && raw_changed {
                    (sim_now, false)
                } else {
                    let wall_delta = wall_now.saturating_duration_since(prev_wall);
                    if wall_delta >= SAME_FRAME_RELAYOUT_THRESHOLD {
                        let next = prev_del
                            .checked_add(wall_delta)
                            .unwrap_or(wall_now)
                            .max(wall_now);
                        (next, true)
                    } else {
                        (prev_del, bogus_future || prev_del != sim_now)
                    }
                }
            }
            _ => {
                if bogus_future {
                    (wall_now, true)
                } else {
                    (sim_now, false)
                }
            }
        };

        if self.last_delivered != Some(delivered) || self.last_wall.is_none() {
            self.last_delivered = Some(delivered);
            self.last_wall = Some(wall_now);
        }
        (delivered, sanitized)
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct ScrollableAutoScrollGuardState {
    scope_key: u64,
    active: Option<ActiveIcedAutoScroll>,
    frame_clock: MonotonicFrameClock,
}

struct ScrollableAutoScrollGuard<'a, Message> {
    scope_key: u64,
    child: iced::Element<'a, Message>,
}

/// Flushes orphaned primary-button drag/press states (e.g., `TextInput`, `TextEditor`, `Slider`,
/// `Scrollable`) across `child` by delivering a silent synthetic `ButtonReleased(Left)` with
/// `Cursor::Unavailable` so no click actions or messages are published.
pub(crate) fn flush_primary_drag_state<Message>(
    child: &mut iced::Element<'_, Message>,
    child_tree: &mut iced::advanced::widget::Tree,
    layout: iced::advanced::Layout,
    renderer: &iced::Renderer,
    viewport: &Rectangle,
) {
    use iced::advanced::Widget as _;
    let mut silent_bus = iced::advanced::shell::Bus::new();
    let mut silent_shell = iced::advanced::Shell::new(
        &iced::window::Headless,
        iced::advanced::shell::Waker::noop(),
        &mut silent_bus,
    );
    child.update(
        child_tree,
        &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
        layout,
        iced::advanced::mouse::Cursor::Unavailable,
        renderer,
        &mut silent_shell,
        viewport,
    );
}

impl<'a, Message> iced::advanced::widget::Meta for ScrollableAutoScrollGuard<'a, Message> {}

impl<'a, Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for ScrollableAutoScrollGuard<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<ScrollableAutoScrollGuardState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(ScrollableAutoScrollGuardState::default())
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        let st = tree.state.downcast_mut::<ScrollableAutoScrollGuardState>();
        if st.scope_key != self.scope_key {
            st.scope_key = self.scope_key;
            if st.active.take().is_some() {
                // Force a fresh inner `Scrollable` state so `Interaction::AutoScrolling`
                // cannot survive a tab switch that bypassed `KeyPressed`.
                tree.children.clear();
                crate::media::bump_iced_autoscroll_cancel_epoch();
            }
        }
        tree.diff_children(std::slice::from_mut(&mut self.child));
    }

    fn size(&self) -> iced::Size<iced::Length> {
        self.child.size()
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        self.child.layout(&mut tree.children[0], renderer, limits);
        tree.size = tree.children[0].size;
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.child
            .operate(&mut tree.children[0], layout, viewport, renderer, operation);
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
        let st = tree.state.downcast_mut::<ScrollableAutoScrollGuardState>();
        let child_tree = &mut tree.children[0];

        if maybe_toggle_autoscroll_debug(event) {
            return;
        }
        let dbg = autoscroll_debug_enabled();

        if matches!(event, iced::Event::Window(iced::window::Event::Unfocused)) {
            let had_active = st.active.take().is_some();
            if dbg && had_active {
                eprintln!("[DEBUG-auto] Unfocused -> clearing active autoscroll");
            }
            flush_primary_drag_state(
                &mut self.child,
                child_tree,
                layout,
                renderer,
                viewport,
            );
            if had_active {
                crate::media::bump_iced_autoscroll_cancel_epoch();
                shell.invalidate_layout();
                shell.request_redraw();
            }
            self.child
                .update(child_tree, event, layout, cursor, renderer, shell, viewport);
            return;
        }

        if let Some(mut act) = st.active {
            match event {
                iced::Event::Keyboard(
                    iced::keyboard::Event::ModifiersChanged(_)
                    | iced::keyboard::Event::KeyReleased { .. },
                )
                | iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => {
                    // Shield `Scrollable`'s `Interaction::AutoScrolling` from Wayland modifier
                    // syncs, key-up events, and stray primary button releases.
                    return;
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Middle,
                )) => {
                    if act.holding_initial_press {
                        let wall_held = act.press_wall.elapsed() >= AUTOSCROLL_HOLD_DURATION;
                        let sim_held =
                            act.press_sim.zip(act.latest_sim).is_some_and(|(t0, t1)| {
                                t1.saturating_duration_since(t0) >= AUTOSCROLL_HOLD_DURATION
                            });
                        let moved_past = cursor
                            .position()
                            .or(Some(act.current))
                            .is_some_and(|p| act.origin.distance(p) > AUTOSCROLL_HOLD_DRAG_PX);
                        if wall_held || sim_held || moved_past {
                            act.is_hold_gesture = true;
                        }
                        act.holding_initial_press = false;
                        if act.is_hold_gesture {
                            if dbg {
                                eprintln!(
                                    "[DEBUG-auto] ButtonReleased(Middle) hold-clear wall_held={wall_held} sim_held={sim_held} moved_past={moved_past} origin={:?} cur={:?}",
                                    act.origin, act.current
                                );
                            }
                            st.active = None;
                            flush_primary_drag_state(
                                &mut self.child,
                                child_tree,
                                layout,
                                renderer,
                                viewport,
                            );
                            crate::media::bump_iced_autoscroll_cancel_epoch();
                            shell.capture_event();
                            shell.invalidate_layout();
                            shell.request_redraw();
                            return;
                        }
                        if dbg {
                            eprintln!(
                                "[DEBUG-auto] ButtonReleased(Middle) click-toggle kept active origin={:?} cur={:?}",
                                act.origin, act.current
                            );
                        }
                        st.active = Some(act);
                    }
                    self.child
                        .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                    return;
                }
                iced::Event::Mouse(
                    iced::mouse::Event::ButtonPressed(_)
                    | iced::mouse::Event::WheelScrolled { .. },
                )
                | iced::Event::Touch(_)
                | iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { .. }) => {
                    if dbg {
                        eprintln!("[DEBUG-auto] cancel event={event:?}");
                    }
                    st.active = None;
                    self.child
                        .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                    return;
                }
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    act.current = *position;
                    if act.holding_initial_press
                        && (act.origin.distance(*position) > AUTOSCROLL_HOLD_DRAG_PX
                            || act.press_wall.elapsed() >= AUTOSCROLL_HOLD_DURATION)
                    {
                        act.is_hold_gesture = true;
                    }
                    st.active = Some(act);
                    let cap_before = shell.is_event_captured();
                    if cap_before {
                        // A sibling widget earlier in the tree (e.g. a `TextInput` with an
                        // orphaned drag state after `Window::Unfocused`) captured `CursorMoved`.
                        // `iced::widget::Scrollable::state::update` bails out early when
                        // `is_event_captured` is true, leaving `Interaction::AutoScrolling.current`
                        // stuck at `origin` (scroll icon visible, viewport frozen). Deliver
                        // `CursorMoved` through an uncaptured local proxy shell and merge all
                        // effects (messages, exact invalidation, redraw request, IME, clipboard)
                        // back into `shell`.
                        let mut proxy_bus = iced::advanced::shell::Bus::new();
                        let mut proxy_shell = shell.local(&mut proxy_bus);
                        self.child.update(
                            child_tree,
                            event,
                            layout,
                            cursor,
                            renderer,
                            &mut proxy_shell,
                            viewport,
                        );
                        shell.merge(proxy_shell, std::convert::identity);
                    } else {
                        self.child
                            .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                    }
                    let delta = act.current - act.origin;
                    if dbg {
                        eprintln!(
                            "[DEBUG-auto] CursorMoved pos={position:?} delta=({:.1},{:.1}) hold={} cap_before={cap_before} cap_after={} inv={:?} redraw={:?}",
                            delta.x,
                            delta.y,
                            act.is_hold_gesture,
                            shell.is_event_captured(),
                            shell.invalidation(),
                            shell.redraw_request()
                        );
                    }
                    if delta.x.abs() >= ICED_AUTOSCROLL_DEADZONE_PX
                        || delta.y.abs() >= ICED_AUTOSCROLL_DEADZONE_PX
                    {
                        shell.request_redraw();
                    }
                    return;
                }
                iced::Event::Window(iced::window::Event::RedrawRequested(now)) => {
                    let (eff_now, local_sanitized) = st.frame_clock.sanitize(*now);
                    let eff_event =
                        iced::Event::Window(iced::window::Event::RedrawRequested(eff_now));
                    let t0 = *act.press_sim.get_or_insert(eff_now);
                    act.latest_sim = Some(eff_now);
                    if act.holding_initial_press
                        && (eff_now.saturating_duration_since(t0) >= AUTOSCROLL_HOLD_DURATION
                            || act.press_wall.elapsed() >= AUTOSCROLL_HOLD_DURATION)
                    {
                        act.is_hold_gesture = true;
                    }
                    st.active = Some(act);
                    self.child.update(
                        child_tree,
                        &eff_event,
                        layout,
                        cursor,
                        renderer,
                        shell,
                        viewport,
                    );
                    let delta = act.current - act.origin;
                    if dbg {
                        let tick = AUTOSCROLL_DEBUG_REDRAW_TICK
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if tick.is_multiple_of(10) {
                            let frozen_clock = local_sanitized
                                || crate::media::last_root_frame_clock_sanitized();
                            eprintln!(
                                "[DEBUG-auto] RedrawRequested#{tick} delta=({:.1},{:.1}) inv={:?} redraw={:?} cap={} frozen_clock={frozen_clock}",
                                delta.x,
                                delta.y,
                                shell.invalidation(),
                                shell.redraw_request(),
                                shell.is_event_captured(),
                            );
                        }
                    }
                    if delta.x.abs() >= ICED_AUTOSCROLL_DEADZONE_PX
                        || delta.y.abs() >= ICED_AUTOSCROLL_DEADZONE_PX
                    {
                        shell.request_redraw();
                    }
                    return;
                }
                _ => {
                    self.child
                        .update(child_tree, event, layout, cursor, renderer, shell, viewport);
                    return;
                }
            }
        }

        if matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Middle))
        ) && let Some(pos) = cursor.position_over(layout.bounds())
        {
            flush_primary_drag_state(
                &mut self.child,
                child_tree,
                layout,
                renderer,
                viewport,
            );
            let was_captured = shell.is_event_captured();
            self.child
                .update(child_tree, event, layout, cursor, renderer, shell, viewport);
            let started = !was_captured
                && shell.is_event_captured()
                && matches!(
                    shell.invalidation(),
                    iced::advanced::shell::Invalidation::Layout(_)
                );
            if dbg {
                eprintln!(
                    "[DEBUG-auto] ButtonPressed(Middle) pos={pos:?} bounds={:?} was_cap={was_captured} cap_after={} inv={:?} redraw={:?} started={started}",
                    layout.bounds(),
                    shell.is_event_captured(),
                    shell.invalidation(),
                    shell.redraw_request()
                );
            }
            if started {
                st.active = Some(ActiveIcedAutoScroll {
                    origin: pos,
                    current: pos,
                    press_wall: std::time::Instant::now(),
                    press_sim: None,
                    latest_sim: None,
                    holding_initial_press: true,
                    is_hold_gesture: false,
                });
            }
            return;
        }

        if let iced::Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            let (eff_now, _) = st.frame_clock.sanitize(*now);
            if eff_now != *now {
                let eff_event = iced::Event::Window(iced::window::Event::RedrawRequested(eff_now));
                self.child.update(
                    child_tree,
                    &eff_event,
                    layout,
                    cursor,
                    renderer,
                    shell,
                    viewport,
                );
                return;
            }
        }

        if dbg
            && matches!(
                event,
                iced::Event::Mouse(
                    iced::mouse::Event::ButtonPressed(iced::mouse::Button::Middle)
                        | iced::mouse::Event::ButtonReleased(iced::mouse::Button::Middle)
                )
            )
            && cursor.is_over(layout.bounds())
        {
            eprintln!(
                "[DEBUG-auto] inactive middle event={event:?} bounds={:?} cap={}",
                layout.bounds(),
                shell.is_event_captured()
            );
        }

        self.child
            .update(child_tree, event, layout, cursor, renderer, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.child
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        self.child.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
        window: iced::Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.child.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
            window,
        )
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
    fn test_compute_placement_scroll_delta_all_modes_and_custom_inset() {
        // Viewport [100..500] -> default 12px inset window is [112..488] (height 376)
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
        assert_eq!(
            compute_placement_scroll_delta(&inside, ScrollAlignmentMode::AlignEdge { align_top: true }),
            Some(38.0)
        );
        assert_eq!(
            compute_placement_scroll_delta(&inside, ScrollAlignmentMode::AlignEdge { align_top: false }),
            Some(-238.0)
        );

        // Custom 24px inset window is [124..476]: card at [115..215] is above 124 -> delta = -9.0
        let custom_inset_card = placement(115.0, 100.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta(
                &custom_inset_card,
                ScrollAlignmentMode::FocusStep { is_down: false },
            ),
            None
        );
        assert_eq!(
            compute_placement_scroll_delta_with_inset(
                &custom_inset_card,
                ScrollAlignmentMode::FocusStep { is_down: false },
                24.0,
            ),
            Some(-9.0)
        );

        // Oversized card (height 500 > 376):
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
        // TopWhenScrolling and AlwaysTop modes on visible short, off-screen short, and tall cards:
        let visible_short = placement(200.0, 80.0, 100.0, 400.0);
        let below_short = placement(460.0, 80.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &visible_short,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                scry_core::FocusScrollAlignment::TopWhenScrolling,
            ),
            None
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &below_short,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                scry_core::FocusScrollAlignment::TopWhenScrolling,
            ),
            Some(348.0)
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &tall,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                scry_core::FocusScrollAlignment::TopWhenScrolling,
            ),
            Some(-32.0)
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &tall,
                ScrollAlignmentMode::FocusStep { is_down: false },
                DEFAULT_SCROLL_INSET,
                scry_core::FocusScrollAlignment::TopWhenScrolling,
            ),
            Some(-32.0)
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &visible_short,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                scry_core::FocusScrollAlignment::AlwaysTop,
            ),
            Some(88.0)
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &tall,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                scry_core::FocusScrollAlignment::AlwaysTop,
            ),
            Some(-32.0)
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &tall,
                ScrollAlignmentMode::FocusStep { is_down: false },
                DEFAULT_SCROLL_INSET,
                scry_core::FocusScrollAlignment::AlwaysTop,
            ),
            Some(-32.0)
        );
        assert_eq!(
            compute_placement_scroll_delta(&tall, ScrollAlignmentMode::ExpandedMedia),
            Some(-32.0)
        );

        // Collapsed/expanded card above or below viewport:
        let collapsed_above = placement(20.0, 60.0, 100.0, 400.0);
        assert_eq!(compute_collapse_scroll_delta(&collapsed_above), Some(-92.0));
        assert_eq!(
            compute_placement_scroll_delta(&collapsed_above, ScrollAlignmentMode::ExpandedCard),
            None
        );

        let expanded_fits = placement(300.0, 250.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta(&expanded_fits, ScrollAlignmentMode::ExpandedCard),
            Some(62.0)
        );

        let expanded_tall = placement(200.0, 500.0, 100.0, 400.0);
        assert_eq!(
            compute_placement_scroll_delta(&expanded_tall, ScrollAlignmentMode::ExpandedCard),
            Some(88.0)
        );
    }

    #[test]
    fn test_compute_expanded_media_scroll_delta_post_bottom_alignment_and_image_guard() {
        let mk = |media_y: f32, media_h: f32, post_y: f32, post_h: f32| ExpandedMediaPlacement {
            media_screen_bounds: Rectangle {
                x: 0.0,
                y: media_y,
                width: 600.0,
                height: media_h,
            },
            post_screen_bounds: Some(Rectangle {
                x: 0.0,
                y: post_y,
                width: 600.0,
                height: post_h,
            }),
            viewport_screen_bounds: Rectangle {
                x: 0.0,
                y: 0.0,
                width: 1000.0,
                height: 800.0,
            },
            content_height: Some(2000.0),
        };

        let p_fits = mk(350.0, 300.0, 300.0, 560.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_fits, true, true),
            Some(72.0)
        );
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_fits, true, false),
            None
        );

        let p_header_above_but_img_in = mk(146.0, 600.0, 100.0, 808.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_header_above_but_img_in, true, true),
            Some(120.0)
        );

        let p_long_comment_img_visible = mk(200.0, 400.0, 154.0, 996.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_long_comment_img_visible, true, true),
            None
        );

        let p_long_comment_img_overflow = mk(550.0, 400.0, 504.0, 946.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_long_comment_img_overflow, true, true),
            Some(162.0)
        );

        assert_eq!(
            compute_expanded_media_scroll_delta(&p_fits, false, true),
            None
        );
        let p_collapsed_above = mk(16.0, 120.0, -30.0, 200.0);
        assert_eq!(
            compute_expanded_media_scroll_delta(&p_collapsed_above, false, true),
            Some(-42.0)
        );
    }

    #[tokio::test]
    async fn test_autoscroll_scrollable_click_toggle_hold_release_modifier_shield_and_grab_recovery()
    {
        use iced::advanced::Widget as _;
        use iced::advanced::layout::{Layout, Limits};
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::Tree;
        use iced::widget::{column, container, scrollable, space};
        use iced::{Length, Point, Size};
        use std::time::{Duration, Instant};

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            None,
        )
        .await
        .expect("headless renderer");

        let viewport = Rectangle::with_size(Size::new(400.0, 200.0));
        let limits = Limits::new(Size::ZERO, viewport.size());

        let build_el = || -> iced::Element<'static, f32> {
            let tall = column![container(space().width(360.0).height(2000.0))].width(Length::Fill);
            autoscroll_scrollable(
                scrollable(tall)
                    .width(Length::Fixed(400.0))
                    .height(Length::Fixed(200.0))
                    .on_scroll(|s| Some(s.viewport.absolute_offset().y)),
            )
        };

        let mut el = build_el();
        let mut tree = Tree::new(&el);
        el.diff(&mut tree);
        el.layout(&mut tree, &renderer, &limits);
        let lay = Layout::new(tree.size);

        let is_overlay_active =
            |el: &mut iced::Element<'static, f32>, tree: &mut Tree| -> bool {
                !el.overlay(
                    tree,
                    lay,
                    &renderer,
                    &viewport,
                    Vector::ZERO,
                    viewport.size(),
                )
                .is_empty()
            };

        let send_ev = |el: &mut iced::Element<'static, f32>,
                       tree: &mut Tree,
                       ev: iced::Event,
                       pt: Point|
         -> (Vec<f32>, bool) {
            let mut bus = iced::advanced::shell::Bus::new();
            let redraw_requested = {
                let mut sh = iced::advanced::Shell::new(
                    &iced::window::Headless,
                    iced::advanced::shell::Waker::noop(),
                    &mut bus,
                );
                el.update(
                    tree,
                    &ev,
                    lay,
                    iced::mouse::Cursor::Available(pt),
                    &renderer,
                    &mut sh,
                    &viewport,
                );
                !matches!(sh.redraw_request(), iced::window::RedrawRequest::Wait)
            };
            let msgs = bus.drain().map(|(m, _)| m).collect();
            (msgs, redraw_requested)
        };

        let origin = Point::new(100.0, 100.0);
        let down_pt = Point::new(100.0, 180.0);
        let t0 = Instant::now();

        // 1. Quick middle-click (< 220ms, 0px drift) latches auto-scroll ON.
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: origin }),
            origin,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Middle,
            )),
            origin,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Middle,
            )),
            origin,
        );
        assert!(
            is_overlay_active(&mut el, &mut tree),
            "Quick middle-click must latch auto-scroll ON after button release"
        );

        // Deflect cursor +80px down and step RedrawRequested -> scrolls and keeps requesting redraws!
        let (_, move_redraw) = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: down_pt }),
            down_pt,
        );
        assert!(
            move_redraw,
            "Deflecting cursor outside deadzone must request a redraw"
        );
        let _ = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Window(iced::window::Event::RedrawRequested(t0)),
            down_pt,
        );
        let (scroll_msgs, step_redraw) = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Window(iced::window::Event::RedrawRequested(
                t0 + Duration::from_millis(50),
            )),
            down_pt,
        );
        assert!(
            scroll_msgs.last().copied().unwrap_or(0.0) > 0.0,
            "Latched auto-scroll must advance vertical scroll offset"
        );
        assert!(step_redraw, "Active deflected auto-scroll must keep redraws alive");

        // Wayland ModifiersChanged and KeyReleased must NOT cancel active auto-scroll!
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
                iced::keyboard::Modifiers::CTRL,
            )),
            down_pt,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Keyboard(iced::keyboard::Event::KeyReleased {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Control),
                modified_key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Control),
                physical_key: iced::keyboard::key::Physical::Code(
                    iced::keyboard::key::Code::ControlLeft,
                ),
                location: iced::keyboard::Location::Standard,
                modifiers: iced::keyboard::Modifiers::empty(),
            }),
            down_pt,
        );
        assert!(
            is_overlay_active(&mut el, &mut tree),
            "ModifiersChanged and KeyReleased must not cancel active auto-scroll"
        );

        // Normal click while latched toggles auto-scroll OFF.
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Middle,
            )),
            down_pt,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Middle,
            )),
            down_pt,
        );
        assert!(
            !is_overlay_active(&mut el, &mut tree),
            "Second quick middle-click must toggle auto-scroll OFF"
        );

        // 2. Hold-and-drag middle mouse (> 6px while held) clears immediately on release!
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: origin }),
            origin,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Middle,
            )),
            origin,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: down_pt }),
            down_pt,
        );
        let _ = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Window(iced::window::Event::RedrawRequested(
                t0 + Duration::from_millis(100),
            )),
            down_pt,
        );
        let (held_scroll_msgs, _) = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Window(iced::window::Event::RedrawRequested(
                t0 + Duration::from_millis(140),
            )),
            down_pt,
        );
        assert!(
            !held_scroll_msgs.is_empty(),
            "Holding middle mouse and dragging must auto-scroll while held"
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Middle,
            )),
            down_pt,
        );
        assert!(
            !is_overlay_active(&mut el, &mut tree),
            "Releasing middle mouse after hold-and-drag must clear auto-scroll immediately"
        );
        let (post_release_msgs, _) = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Window(iced::window::Event::RedrawRequested(
                t0 + Duration::from_millis(200),
            )),
            down_pt,
        );
        assert!(
            post_release_msgs.is_empty(),
            "Auto-scroll must stop advancing after hold-and-drag release"
        );

        // 3. Stationary press-and-hold (>= 220ms with 0px movement) clears immediately on release!
        let t_hold = t0 + Duration::from_secs(1);
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: origin }),
            origin,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Middle,
            )),
            origin,
        );
        assert!(is_overlay_active(&mut el, &mut tree));
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Window(iced::window::Event::RedrawRequested(t_hold)),
            origin,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Window(iced::window::Event::RedrawRequested(
                t_hold + Duration::from_millis(250),
            )),
            origin,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Middle,
            )),
            origin,
        );
        assert!(
            !is_overlay_active(&mut el, &mut tree),
            "Releasing middle mouse after holding >= 220ms (even with 0px movement) must clear auto-scroll"
        );

        // 4. Orphaned scrollbar grab recovery: grab scrollbar with Left press, unfocus window
        // without ButtonReleased(Left), then middle-click -> auto-scroll STILL activates!
        let rail_pt = Point::new(396.0, 150.0);
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: rail_pt }),
            rail_pt,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            rail_pt,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Window(iced::window::Event::Unfocused),
            rail_pt,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: origin }),
            origin,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Middle,
            )),
            origin,
        );
        send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Middle,
            )),
            origin,
        );
        assert!(
            is_overlay_active(&mut el, &mut tree),
            "Middle-click auto-scroll must recover cleanly from an orphaned scrollbar grab"
        );
    }

    #[tokio::test]
    async fn test_autoscroll_recovers_from_orphaned_sibling_text_input_drag_and_root_unfocus() {
        use iced::Widget as _;
        use iced::advanced::Widget as _;
        use iced::advanced::layout::{Layout, Limits};
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::Tree;
        use iced::widget::{column, container, scrollable, space};
        use iced::{Length, Point, Size};
        use std::time::{Duration, Instant};

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            None,
        )
        .await
        .expect("headless renderer");

        let viewport = Rectangle::with_size(Size::new(400.0, 200.0));
        let limits = Limits::new(Size::ZERO, viewport.size());
        let scroller_id = iced::widget::Id::new("repro_scroller");

        let send_ev = |el: &mut iced::Element<'_, f32>,
                       tree: &mut Tree,
                       ev: iced::Event,
                       pt: Point|
         -> (Vec<f32>, bool) {
            let lay = Layout::new(tree.size);
            let mut bus = iced::advanced::shell::Bus::new();
            let captured = {
                let mut sh = iced::advanced::Shell::new(
                    &iced::window::Headless,
                    iced::advanced::shell::Waker::noop(),
                    &mut bus,
                );
                el.update(
                    tree,
                    &ev,
                    lay,
                    iced::mouse::Cursor::Available(pt),
                    &renderer,
                    &mut sh,
                    &viewport,
                );
                sh.is_event_captured()
            };
            (bus.into_iter().collect(), captured)
        };

        let mut sim_now = Instant::now();
        for wrap_root in [false, true] {
            let inner: iced::Element<'_, f32> = iced::widget::row![
                iced::widget::text_input("URL...", "https://boards.4chan.org/g/")
                    .width(Length::Fixed(150.0))
                    .on_input(|_| 0.0f32),
                autoscroll_scrollable_keyed(
                    1,
                    scrollable(
                        column![container(space().width(240.0).height(2000.0))].width(Length::Fill),
                    )
                    .id(scroller_id.clone())
                    .width(Length::Fixed(250.0))
                    .height(Length::Fixed(200.0))
                    .on_scroll(|s| Some(s.viewport.absolute_offset().y)),
                ),
            ]
            .boxed();
            let mut el = if wrap_root {
                crate::media::wrap_iced_autoscroll_root(inner)
            } else {
                inner
            };
            let mut tree = Tree::new(&el);
            el.diff(&mut tree);
            el.layout(&mut tree, &renderer, &limits);
            let lay = Layout::new(tree.size);

            // Simulate left-press inside sibling text_input followed by Window::Unfocused without ButtonReleased(Left).
            let _ = send_ev(
                &mut el,
                &mut tree,
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                Point::new(50.0, 15.0),
            );
            let _ = send_ev(
                &mut el,
                &mut tree,
                iced::Event::Window(iced::window::Event::Unfocused),
                Point::new(50.0, 15.0),
            );

            let origin = Point::new(280.0, 80.0);
            let deflected = Point::new(280.0, 180.0);
            let (_, moved_captured_before_autoscroll) = send_ev(
                &mut el,
                &mut tree,
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: origin }),
                origin,
            );
            if wrap_root {
                assert!(
                    !moved_captured_before_autoscroll,
                    "wrap_iced_autoscroll_root must flush orphaned sibling TextInput drag on Window::Unfocused"
                );
            } else {
                assert!(
                    moved_captured_before_autoscroll,
                    "Without root unfocus flush, orphaned sibling TextInput captures CursorMoved"
                );
            }

            let _ = send_ev(
                &mut el,
                &mut tree,
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Middle)),
                origin,
            );
            let _ = send_ev(
                &mut el,
                &mut tree,
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Middle)),
                origin,
            );
            let icon_visible = !el
                .overlay(
                    &mut tree,
                    lay,
                    &renderer,
                    &viewport,
                    Vector::ZERO,
                    viewport.size(),
                )
                .is_empty();
            assert!(icon_visible, "wrap_root={wrap_root}: autoscroll icon must be visible");

            let _ = send_ev(
                &mut el,
                &mut tree,
                iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position: deflected,
                }),
                deflected,
            );
            let mut scrolled_ys = Vec::new();
            for _ in 0..8 {
                sim_now += Duration::from_millis(20);
                let (ys, _) = send_ev(
                    &mut el,
                    &mut tree,
                    iced::Event::Window(iced::window::Event::RedrawRequested(sim_now)),
                    deflected,
                );
                scrolled_ys.extend(ys);
            }
            assert!(
                scrolled_ys.len() >= 2 && scrolled_ys.last() > scrolled_ys.first(),
                "wrap_root={wrap_root}: moving mouse while autoscroll icon is visible must scroll viewport; scrolled_ys={scrolled_ys:?}"
            );
        }
    }

    #[tokio::test]
    async fn test_autoscroll_recovers_when_frame_clock_repeats_frozen_redraw_instant() {
        use iced::Widget as _;
        use iced::advanced::Widget as _;
        use iced::advanced::layout::{Layout, Limits};
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::Tree;
        use iced::widget::{column, container, scrollable, space};
        use iced::{Length, Point, Size};
        use std::time::{Duration, Instant};

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            None,
        )
        .await
        .expect("headless renderer");

        let viewport = Rectangle::with_size(Size::new(600.0, 500.0));
        let limits = Limits::new(Size::ZERO, viewport.size());
        let rows: Vec<iced::Element<'_, f32>> = (0..60)
            .map(|_| container(space()).height(60.0).boxed())
            .collect();
        let scroller = scrollable(column(rows).width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .on_scroll(|s| s.viewport.absolute_offset().y);
        let mut el = autoscroll_scrollable_keyed(1, scroller);
        let mut tree = Tree::new(&el);
        el.diff(&mut tree);
        el.layout(&mut tree, &renderer, &limits);

        let send_ev = |el: &mut iced::Element<'_, f32>,
                       tree: &mut Tree,
                       ev: iced::Event,
                       pt: Point|
         -> Vec<f32> {
            let lay = Layout::new(tree.size);
            let mut bus = iced::advanced::shell::Bus::new();
            let mut sh = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            el.update(
                tree,
                &ev,
                lay,
                iced::mouse::Cursor::Available(pt),
                &renderer,
                &mut sh,
                &viewport,
            );
            bus.drain().map(|(m, _)| m).collect()
        };

        let origin = Point::new(250.0, 200.0);
        let deflected = Point::new(250.0, 420.0);
        let _ = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Middle)),
            origin,
        );
        let _ = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Middle)),
            origin,
        );
        let _ = send_ev(
            &mut el,
            &mut tree,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: deflected,
            }),
            deflected,
        );

        // Simulate `iced_winit::FrameClock::quantize` repeating the exact same quantized `Instant`
        // across real wall-clock frames (e.g., when Wayland/X11 reports `refresh_rate_millihertz == Some(0)`
        // after monitor sleep/DPMS, yielding a 1000-second quantization period).
        let frozen_now = Instant::now();
        let mut scrolled_ys = Vec::new();
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(12));
            let ys = send_ev(
                &mut el,
                &mut tree,
                iced::Event::Window(iced::window::Event::RedrawRequested(frozen_now)),
                deflected,
            );
            scrolled_ys.extend(ys);
        }

        assert!(
            scrolled_ys.iter().copied().any(|y| y > 0.0),
            "autoscroll must keep scrolling even when iced_winit delivers repeated frozen RedrawRequested instants; scrolled_ys={scrolled_ys:?}"
        );
    }

    #[test]
    fn test_monotonic_frame_clock_rejects_future_dpms_snap_resyncs_and_preserves_same_frame_guard() {
        use std::time::{Duration, Instant};

        let mut clock = MonotonicFrameClock::default();
        let base = Instant::now();

        // 1. Normal advancing frames pass through untouched
        let (t1, s1) = clock.sanitize_at(base, base);
        assert_eq!(t1, base);
        assert!(!s1);
        let (t2, s2) = clock.sanitize_at(
            base + Duration::from_millis(16),
            base + Duration::from_millis(16),
        );
        assert_eq!(t2, base + Duration::from_millis(16));
        assert!(!s2);

        // 2. Same-frame relayout pass (< 6ms wall delta with repeated sim_now) does not double-step
        let (t2_relayout, s2_r) = clock.sanitize_at(
            base + Duration::from_millis(16),
            base + Duration::from_millis(20),
        );
        assert_eq!(t2_relayout, t2);
        assert!(!s2_r);

        // 3. Bogus +500s DPMS forward snap is rejected and anchored to wall_now (never +500s in future)
        let wall_dpms = base + Duration::from_millis(32);
        let bogus_future = wall_dpms + Duration::from_secs(500);
        let (t3, s3) = clock.sanitize_at(bogus_future, wall_dpms);
        assert_eq!(t3, wall_dpms);
        assert!(s3);

        // 4. Subsequent frozen +500s ticks advance smoothly with wall time
        let wall_dpms2 = wall_dpms + Duration::from_millis(16);
        let (t4, s4) = clock.sanitize_at(bogus_future, wall_dpms2);
        assert_eq!(t4, wall_dpms2);
        assert!(s4);

        // 5. After DPMS recovery, real advancing sim_now resyncs cleanly back to vsync clock
        let wall_wake = wall_dpms2 + Duration::from_millis(16);
        let real_vsync = wall_wake + Duration::from_millis(4);
        let (t5, s5) = clock.sanitize_at(real_vsync, wall_wake);
        assert_eq!(t5, real_vsync);
        assert!(!s5);
    }
}
