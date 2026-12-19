//! Shared two-lane (`Interactive` ahead of `Background`) endpoint rate limiter, server-header
//! quota window tracker (`x-rate-limit-remaining` / `x-rate-limit-reset`), `429`/`503`
//! `Retry-After` backoff coordinator, in-flight request coalescer, and media concurrency semaphore.

use std::any::{Any, TypeId};
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::{Notify, oneshot};
use tokio::time::Instant;

/// Default server-reported `x-rate-limit-remaining` floor at or below which [`RequestPriority::Background`]
/// requests pause until the active quota window resets.
pub const DEFAULT_BACKGROUND_QUOTA_FLOOR: u32 = 5;

/// Media concurrency ceiling applied when `enforce_rate_limits` is disabled.
pub const BYPASS_MEDIA_CONCURRENCY_CEILING: usize = 32;

/// Priority lane for outgoing API and media requests.
/// [`RequestPriority::Interactive`] always drains strictly ahead of [`RequestPriority::Background`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RequestPriority {
    #[default]
    Interactive,
    Background,
}

/// Pacing and quota-floor rules for an endpoint bucket inside [`EndpointRateLimiter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndpointBucketConfig {
    pub min_interval: Duration,
    pub burst: usize,
    pub background_floor: u32,
}

impl Default for EndpointBucketConfig {
    fn default() -> Self {
        Self {
            min_interval: Duration::ZERO,
            burst: 1,
            background_floor: DEFAULT_BACKGROUND_QUOTA_FLOOR,
        }
    }
}

impl EndpointBucketConfig {
    pub const fn new(min_interval: Duration) -> Self {
        Self {
            min_interval,
            burst: 1,
            background_floor: DEFAULT_BACKGROUND_QUOTA_FLOOR,
        }
    }

    pub const fn with_burst(mut self, burst: usize) -> Self {
        self.burst = if burst == 0 { 1 } else { burst };
        self
    }

    pub const fn with_background_floor(mut self, background_floor: u32) -> Self {
        self.background_floor = background_floor;
        self
    }
}

fn lookup_with_colon_prefix<'a, V>(map: &'a HashMap<String, V>, key: &str) -> Option<&'a V> {
    if let Some(exact) = map.get(key) {
        return Some(exact);
    }
    let mut prefix = key;
    while let Some((head, _tail)) = prefix.rsplit_once(':') {
        if head.is_empty() {
            break;
        }
        if let Some(found) = map.get(head) {
            return Some(found);
        }
        prefix = head;
    }
    None
}

/// Live configuration for [`EndpointRateLimiter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointRateLimitConfig {
    pub enforce_rate_limits: bool,
    pub default_bucket: EndpointBucketConfig,
    pub bucket_overrides: HashMap<String, EndpointBucketConfig>,
    pub default_media_max_concurrent: usize,
    pub media_concurrency_overrides: HashMap<String, usize>,
    pub default_resource_min_interval: Option<Duration>,
    pub resource_min_interval_overrides: HashMap<String, Duration>,
}

impl Default for EndpointRateLimitConfig {
    fn default() -> Self {
        Self {
            enforce_rate_limits: true,
            default_bucket: EndpointBucketConfig::default(),
            bucket_overrides: HashMap::new(),
            default_media_max_concurrent: 6,
            media_concurrency_overrides: HashMap::new(),
            default_resource_min_interval: None,
            resource_min_interval_overrides: HashMap::new(),
        }
    }
}

impl EndpointRateLimitConfig {
    pub fn bucket_for(&self, bucket: &str) -> EndpointBucketConfig {
        let mut cfg = lookup_with_colon_prefix(&self.bucket_overrides, bucket)
            .copied()
            .unwrap_or(self.default_bucket);
        if cfg.burst == 0 {
            cfg.burst = 1;
        }
        cfg
    }

    pub fn media_limit_for(&self, origin: &str) -> usize {
        let base = lookup_with_colon_prefix(&self.media_concurrency_overrides, origin)
            .copied()
            .unwrap_or(self.default_media_max_concurrent)
            .max(1);
        if self.enforce_rate_limits {
            base
        } else {
            base.max(BYPASS_MEDIA_CONCURRENCY_CEILING)
        }
    }

    pub fn resource_min_interval_for(&self, bucket: &str) -> Option<Duration> {
        lookup_with_colon_prefix(&self.resource_min_interval_overrides, bucket)
            .copied()
            .or(self.default_resource_min_interval)
            .filter(|d| !d.is_zero())
    }
}

/// Snapshot of server-reported rate-limit window headers (`x-rate-limit-limit`,
/// `x-rate-limit-remaining`, `x-rate-limit-reset`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RateLimitWindowState {
    pub limit: Option<u32>,
    pub remaining: Option<u32>,
    pub reset_epoch_secs: Option<u64>,
}

/// Parses standard case-insensitive `x-rate-limit-limit`, `x-rate-limit-remaining`, and
/// `x-rate-limit-reset` HTTP response headers into a [`RateLimitWindowState`].
pub fn parse_rate_limit_headers<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<RateLimitWindowState> {
    let mut limit = None;
    let mut remaining = None;
    let mut reset_epoch_secs = None;
    for (name, val) in headers {
        let trimmed = val.trim();
        if name.eq_ignore_ascii_case("x-rate-limit-limit") {
            limit = trimmed.parse::<u32>().ok();
        } else if name.eq_ignore_ascii_case("x-rate-limit-remaining") {
            remaining = trimmed.parse::<u32>().ok();
        } else if name.eq_ignore_ascii_case("x-rate-limit-reset") {
            reset_epoch_secs = trimmed.parse::<u64>().ok();
        }
    }
    if limit.is_some() || remaining.is_some() || reset_epoch_secs.is_some() {
        Some(RateLimitWindowState {
            limit,
            remaining,
            reset_epoch_secs,
        })
    } else {
        None
    }
}

fn parse_http_date_epoch_secs(raw: &str) -> Option<u64> {
    let dt = httpdate::parse_http_date(raw.trim()).ok()?;
    dt.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

fn max_instant_opt(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.max(y)),
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}

#[derive(Debug)]
struct ApiWaiter {
    id: u64,
    tx: oneshot::Sender<()>,
}

#[derive(Debug)]
struct BucketState {
    tokens: f64,
    last_refill: Instant,
    backoff_until: Option<Instant>,
    consecutive_backoffs: u32,
    window_limit: Option<u32>,
    window_remaining: Option<u32>,
    window_reset_epoch_secs: Option<u64>,
    window_reset_until: Option<Instant>,
    driver_running: bool,
    next_waiter_id: u64,
    interactive_q: VecDeque<ApiWaiter>,
    background_q: VecDeque<ApiWaiter>,
}

impl BucketState {
    fn new(initial_burst: usize) -> Self {
        Self {
            tokens: (initial_burst.max(1)) as f64,
            last_refill: Instant::now(),
            backoff_until: None,
            consecutive_backoffs: 0,
            window_limit: None,
            window_remaining: None,
            window_reset_epoch_secs: None,
            window_reset_until: None,
            driver_running: false,
            next_waiter_id: 1,
            interactive_q: VecDeque::new(),
            background_q: VecDeque::new(),
        }
    }

    fn expire_window_if_elapsed(&mut self, now: Instant) {
        if let Some(until) = self.window_reset_until
            && now >= until
        {
            self.window_remaining = None;
            self.window_reset_epoch_secs = None;
            self.window_reset_until = None;
        }
    }

    fn refill(&mut self, now: Instant, min_interval: Duration, burst: usize) {
        let burst_f = (burst.max(1)) as f64;
        if min_interval.is_zero() {
            self.tokens = burst_f;
            self.last_refill = now;
            return;
        }
        if now > self.last_refill {
            let elapsed_secs = now.duration_since(self.last_refill).as_secs_f64();
            let interval_secs = min_interval.as_secs_f64().max(0.001);
            self.tokens = (self.tokens + elapsed_secs / interval_secs).min(burst_f);
            self.last_refill = now;
        } else if self.tokens > burst_f {
            self.tokens = burst_f;
        }
    }

    fn consume_slot(&mut self, now: Instant, min_interval: Duration, enforce: bool) {
        if !enforce {
            return;
        }
        if !min_interval.is_zero() {
            self.tokens = (self.tokens - 1.0).max(0.0);
        }
        if self.window_reset_until.is_some_and(|u| u > now)
            && let Some(ref mut rem) = self.window_remaining
        {
            *rem = rem.saturating_sub(1);
        }
    }

    fn prune_closed(&mut self) {
        self.interactive_q.retain(|w| !w.tx.is_closed());
        self.background_q.retain(|w| !w.tx.is_closed());
    }

    fn has_live_waiters(&mut self) -> bool {
        self.prune_closed();
        !self.interactive_q.is_empty() || !self.background_q.is_empty()
    }

    fn pop_live_interactive(&mut self) -> Option<oneshot::Sender<()>> {
        while let Some(w) = self.interactive_q.pop_front() {
            if !w.tx.is_closed() {
                return Some(w.tx);
            }
        }
        None
    }

    fn pop_live_background(&mut self) -> Option<oneshot::Sender<()>> {
        while let Some(w) = self.background_q.pop_front() {
            if !w.tx.is_closed() {
                return Some(w.tx);
            }
        }
        None
    }

    fn window_deadline_for(
        &self,
        now: Instant,
        priority: RequestPriority,
        background_floor: u32,
        enforce: bool,
    ) -> Option<Instant> {
        if !enforce {
            return None;
        }
        let reset_until = self.window_reset_until.filter(|&u| u > now)?;
        let rem = self.window_remaining?;
        match priority {
            RequestPriority::Interactive => (rem == 0).then_some(reset_until),
            RequestPriority::Background => (rem <= background_floor).then_some(reset_until),
        }
    }
}

#[derive(Debug)]
struct BucketController {
    bucket: String,
    state: Mutex<BucketState>,
    wake_notify: Notify,
}

#[derive(Debug)]
struct MediaBucketState {
    in_flight: usize,
    interactive_q: VecDeque<oneshot::Sender<()>>,
    background_q: VecDeque<oneshot::Sender<()>>,
    backoff_until: Option<Instant>,
    consecutive_backoffs: u32,
}

#[derive(Debug)]
struct MediaBucketController {
    origin: String,
    state: Mutex<MediaBucketState>,
}

/// Guard returned by [`EndpointRateLimiter::acquire_media_permit`] that releases its concurrency
/// slot and wakes the highest-priority waiting transfer on drop.
#[derive(Debug)]
pub struct EndpointMediaPermit {
    inner: Arc<EndpointRateLimiterInner>,
    controller: Arc<MediaBucketController>,
}

impl Drop for EndpointMediaPermit {
    fn drop(&mut self) {
        self.inner.release_media_slot(&self.controller);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CoalesceKey {
    bucket: String,
    key: String,
    type_id: TypeId,
}

struct TypedInflightSlot<T, E> {
    result: Mutex<Option<Result<T, E>>>,
}

/// Handle passed to the leader task of [`EndpointRateLimiter::coalesce`], tracking live
/// `Background` → `Interactive` priority promotion across duplicate concurrent callers.
pub struct EndpointInflightHandle {
    bucket: String,
    promoted: AtomicBool,
    promote_notify: Notify,
    ticket_slot: Mutex<Option<u64>>,
    done_notify: Notify,
    slot: Box<dyn Any + Send + Sync>,
}

impl std::fmt::Debug for EndpointInflightHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EndpointInflightHandle")
            .field("bucket", &self.bucket)
            .field("promoted", &self.promoted.load(Ordering::Relaxed))
            .finish()
    }
}

impl EndpointInflightHandle {
    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    pub fn effective_priority(&self, initial: RequestPriority) -> RequestPriority {
        if self.promoted.load(Ordering::Acquire) {
            RequestPriority::Interactive
        } else {
            initial
        }
    }

    pub fn promoted_notify(&self) -> &Notify {
        &self.promote_notify
    }
}

#[derive(Debug)]
struct EndpointRateLimiterInner {
    config: RwLock<EndpointRateLimitConfig>,
    api_buckets: Mutex<HashMap<String, Arc<BucketController>>>,
    media_buckets: Mutex<HashMap<String, Arc<MediaBucketController>>>,
    inflight: Mutex<HashMap<CoalesceKey, Arc<EndpointInflightHandle>>>,
    resource_polls: Mutex<HashMap<(String, String), Instant>>,
}

/// Shared two-lane (`Interactive` ahead of `Background`) request scheduler pacing outgoing API
/// and media calls per endpoint bucket using minimum-interval spacing, optional per-resource poll
/// cooldowns, and server-reported quota reset windows (`x-rate-limit-remaining` / `x-rate-limit-reset`).
#[derive(Clone, Debug)]
pub struct EndpointRateLimiter {
    inner: Arc<EndpointRateLimiterInner>,
}

impl Default for EndpointRateLimiter {
    fn default() -> Self {
        Self::new(EndpointRateLimitConfig::default())
    }
}

impl EndpointRateLimiter {
    pub fn new(config: EndpointRateLimitConfig) -> Self {
        Self {
            inner: Arc::new(EndpointRateLimiterInner {
                config: RwLock::new(config),
                api_buckets: Mutex::new(HashMap::new()),
                media_buckets: Mutex::new(HashMap::new()),
                inflight: Mutex::new(HashMap::new()),
                resource_polls: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn config(&self) -> EndpointRateLimitConfig {
        self.inner.config()
    }

    pub fn enforce_rate_limits(&self) -> bool {
        self.inner.config().enforce_rate_limits
    }

    pub fn set_enforce_rate_limits(&self, enforce: bool) {
        let mut next = self.config();
        next.enforce_rate_limits = enforce;
        self.update_config(next);
    }

    pub fn update_config(&self, next: EndpointRateLimitConfig) {
        self.inner.update_config(next);
    }

    pub fn window_state(&self, bucket: &str) -> Option<RateLimitWindowState> {
        let ctrl = self.inner.peek_api_controller(bucket)?;
        let mut st = match ctrl.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        st.expire_window_if_elapsed(Instant::now());
        if st.window_limit.is_none()
            && st.window_remaining.is_none()
            && st.window_reset_epoch_secs.is_none()
        {
            None
        } else {
            Some(RateLimitWindowState {
                limit: st.window_limit,
                remaining: st.window_remaining,
                reset_epoch_secs: st.window_reset_epoch_secs,
            })
        }
    }

    /// Returns `true` when `enforce_rate_limits` is enabled and `bucket` has either an active
    /// `429`/`503` backoff or a live quota reset window with `remaining <= background_floor`.
    pub fn should_pause_background(&self, bucket: &str) -> bool {
        let cfg = self.config();
        if !cfg.enforce_rate_limits {
            return false;
        }
        let Some(ctrl) = self.inner.peek_api_controller(bucket) else {
            return false;
        };
        let bucket_cfg = cfg.bucket_for(bucket);
        let mut st = match ctrl.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let now = Instant::now();
        st.expire_window_if_elapsed(now);
        if st.backoff_until.is_some_and(|u| u > now) {
            return true;
        }
        st.window_deadline_for(
            now,
            RequestPriority::Background,
            bucket_cfg.background_floor,
            true,
        )
        .is_some()
    }

    /// Updates `bucket`'s server-reported quota window from `x-rate-limit-*` values, deriving the
    /// monotonic reset deadline relative to the current system Unix timestamp.
    pub fn record_rate_limit_window(
        &self,
        bucket: &str,
        limit: Option<u32>,
        remaining: Option<u32>,
        reset_epoch_secs: Option<u64>,
    ) {
        let now_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let reset_in = reset_epoch_secs.map(|target| {
            if target > now_epoch {
                Duration::from_secs(target - now_epoch)
            } else {
                Duration::ZERO
            }
        });
        self.record_rate_limit_window_with_reset_after(
            bucket,
            limit,
            remaining,
            reset_epoch_secs,
            reset_in,
        );
    }

    /// Updates `bucket`'s server-reported quota window with an explicit monotonic `reset_in`
    /// duration (useful when server clocks skew or under paused test clocks).
    pub fn record_rate_limit_window_with_reset_after(
        &self,
        bucket: &str,
        limit: Option<u32>,
        remaining: Option<u32>,
        reset_epoch_secs: Option<u64>,
        reset_in: Option<Duration>,
    ) {
        let ctrl = self.inner.get_api_controller(bucket);
        let now = Instant::now();
        {
            let mut st = match ctrl.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some(l) = limit {
                st.window_limit = Some(l);
            }
            st.window_remaining = remaining;
            st.window_reset_epoch_secs = reset_epoch_secs;
            st.window_reset_until = reset_in.and_then(|d| {
                if d.is_zero() {
                    None
                } else {
                    Some(now + d)
                }
            });
            if st.window_reset_until.is_none() && reset_in == Some(Duration::ZERO) {
                st.window_remaining = None;
            }
        }
        ctrl.wake_notify.notify_waiters();
    }

    /// Parses `x-rate-limit-*` response headers and updates `bucket`'s quota window if present.
    pub fn record_response_headers<'a>(
        &self,
        bucket: &str,
        headers: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) {
        if let Some(win) = parse_rate_limit_headers(headers) {
            self.record_rate_limit_window(bucket, win.limit, win.remaining, win.reset_epoch_secs);
        }
    }

    pub fn record_success(&self, bucket: &str) {
        let ctrl = self.inner.get_api_controller(bucket);
        if let Ok(mut st) = ctrl.state.lock() {
            st.consecutive_backoffs = 0;
        }
    }

    /// Records a successful media transfer on `origin`, resetting media backoff escalation.
    pub fn record_media_success(&self, origin: &str) {
        if let Some(ctrl) = self.inner.peek_media_controller(origin)
            && let Ok(mut st) = ctrl.state.lock()
        {
            st.consecutive_backoffs = 0;
        }
    }

    /// Records a `429` or `503` server backoff on the **media** lane for `origin` only, honoring
    /// integer-second or HTTP-date `Retry-After` headers and falling back to bounded exponential
    /// backoff (`500ms ..= 30s`). Unlike [`Self::record_backoff`], this never stalls API calls
    /// (e.g. `catalog.json` / `thread.json`) on the same site.
    pub fn record_media_backoff(&self, origin: &str, retry_after_header: Option<&str>) -> Duration {
        let ctrl = self.inner.get_media_controller(origin);
        let mut st = match ctrl.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        st.consecutive_backoffs = st.consecutive_backoffs.saturating_add(1).min(8);
        let delay = compute_backoff_delay(st.consecutive_backoffs, retry_after_header);
        let target_until = Instant::now() + delay;
        st.backoff_until = Some(match st.backoff_until {
            Some(prev) if prev > target_until => prev,
            _ => target_until,
        });
        delay
    }

    /// Records a `429` or `503` server backoff on `bucket`, honoring integer-second or HTTP-date
    /// `Retry-After` headers and falling back to bounded exponential backoff (`500ms ..= 30s`).
    pub fn record_backoff(&self, bucket: &str, retry_after_header: Option<&str>) -> Duration {
        let ctrl = self.inner.get_api_controller(bucket);
        let mut st = match ctrl.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        st.consecutive_backoffs = st.consecutive_backoffs.saturating_add(1).min(8);
        let delay = compute_backoff_delay(st.consecutive_backoffs, retry_after_header);

        let now = Instant::now();
        let target_until = now + delay;
        st.backoff_until = Some(match st.backoff_until {
            Some(prev) if prev > target_until => prev,
            _ => target_until,
        });
        st.tokens = 0.0;
        st.last_refill = now;
        drop(st);
        ctrl.wake_notify.notify_waiters();
        delay
    }

    /// Records a completed poll of `resource_key` within `bucket` for per-resource background
    /// minimum-interval spacing ([`Self::await_resource_poll_guard`]).
    pub fn record_resource_poll(&self, bucket: &str, resource_key: &str) {
        let mut map = match self.inner.resource_polls.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        map.insert(
            (bucket.to_string(), resource_key.to_string()),
            Instant::now(),
        );
    }

    /// Waits for `bucket`'s configured per-resource minimum poll interval since the previous
    /// [`Self::record_resource_poll`] on `(bucket, resource_key)` when `priority` is
    /// [`RequestPriority::Background`] and `enforce_rate_limits` is enabled, without blocking
    /// requests for other resource keys on `bucket`. Returns immediately when promoted to
    /// [`RequestPriority::Interactive`] or when `enforce_rate_limits` is disabled live.
    pub async fn await_resource_poll_guard(
        &self,
        bucket: &str,
        resource_key: &str,
        priority: RequestPriority,
        inflight: Option<&EndpointInflightHandle>,
    ) {
        let ctrl = self.inner.get_api_controller(bucket);
        let key = (bucket.to_string(), resource_key.to_string());
        loop {
            let wake_fut = ctrl.wake_notify.notified();
            let prom_fut = inflight.map(|h| h.promoted_notify().notified());

            let eff_prio = inflight
                .map(|h| h.effective_priority(priority))
                .unwrap_or(priority);
            let cfg = self.config();
            if eff_prio == RequestPriority::Interactive || !cfg.enforce_rate_limits {
                return;
            }
            let Some(min_interval) = cfg.resource_min_interval_for(bucket) else {
                return;
            };
            let deadline = {
                let map = match self.inner.resource_polls.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                let Some(&last) = map.get(&key) else {
                    return;
                };
                let target = last + min_interval;
                if Instant::now() >= target {
                    return;
                }
                target
            };

            if let Some(prom) = prom_fut {
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => {}
                    _ = wake_fut => {}
                    _ = prom => {}
                }
            } else {
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => {}
                    _ = wake_fut => {}
                }
            }
        }
    }

    /// Acquires an execution slot for `bucket` in the `priority` lane.
    pub async fn acquire(&self, bucket: &str, priority: RequestPriority) {
        let _ = self
            .inner
            .acquire_with_ticket(bucket, priority, None)
            .await;
    }

    /// Acquires an execution slot for a coalesced leader `handle`, automatically promoting the
    /// queued ticket to [`RequestPriority::Interactive`] if an interactive caller joins mid-wait.
    pub async fn acquire_for_inflight(
        &self,
        handle: &EndpointInflightHandle,
        initial_priority: RequestPriority,
    ) {
        let eff = handle.effective_priority(initial_priority);
        let _ = self
            .inner
            .acquire_with_ticket(&handle.bucket, eff, Some(handle))
            .await;
    }

    /// Acquires a bounded media download concurrency permit for `origin`, honoring active `429`/`503`
    /// backoffs on `origin` and draining [`RequestPriority::Interactive`] strictly ahead of
    /// [`RequestPriority::Background`].
    pub async fn acquire_media_permit(
        &self,
        origin: &str,
        priority: RequestPriority,
    ) -> EndpointMediaPermit {
        self.inner.acquire_media_permit(origin, priority).await
    }

    /// Coalesces concurrent requests sharing `(bucket, key)` so `make_leader` executes once and
    /// broadcasts its `Result<T, E>` to all attached callers, promoting `Background` leaders to
    /// `Interactive` whenever an `Interactive` caller attaches.
    pub async fn coalesce<T, E, F, Fut>(
        &self,
        bucket: &str,
        key: &str,
        priority: RequestPriority,
        make_leader: F,
    ) -> Result<T, E>
    where
        T: Clone + Send + Sync + 'static,
        E: Clone + From<String> + Send + Sync + 'static,
        F: FnOnce(Arc<EndpointInflightHandle>) -> Fut,
        Fut: Future<Output = Result<T, E>> + Send + 'static,
    {
        self.coalesce_or_else(bucket, key, priority, make_leader, || {
            E::from("In-flight request aborted".to_string())
        })
        .await
    }

    /// Variant of [`Self::coalesce`] accepting a custom `on_aborted` error constructor for error
    /// types that do not implement `From<String>`.
    pub async fn coalesce_or_else<T, E, F, Fut>(
        &self,
        bucket: &str,
        key: &str,
        priority: RequestPriority,
        make_leader: F,
        on_aborted: impl Fn() -> E + Send + Sync + 'static,
    ) -> Result<T, E>
    where
        T: Clone + Send + Sync + 'static,
        E: Clone + Send + Sync + 'static,
        F: FnOnce(Arc<EndpointInflightHandle>) -> Fut,
        Fut: Future<Output = Result<T, E>> + Send + 'static,
    {
        let ckey = CoalesceKey {
            bucket: bucket.to_string(),
            key: key.to_string(),
            type_id: TypeId::of::<(T, E)>(),
        };

        let (handle, is_leader) = {
            let mut map = match self.inner.inflight.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some(existing) = map.get(&ckey) {
                (Arc::clone(existing), false)
            } else {
                let created = Arc::new(EndpointInflightHandle {
                    bucket: bucket.to_string(),
                    promoted: AtomicBool::new(priority == RequestPriority::Interactive),
                    promote_notify: Notify::new(),
                    ticket_slot: Mutex::new(None),
                    done_notify: Notify::new(),
                    slot: Box::new(TypedInflightSlot::<T, E> {
                        result: Mutex::new(None),
                    }),
                });
                map.insert(ckey.clone(), Arc::clone(&created));
                (created, true)
            }
        };

        if !is_leader && priority == RequestPriority::Interactive {
            handle.promoted.store(true, Ordering::Release);
            handle.promote_notify.notify_waiters();
            let maybe_ticket = match handle.ticket_slot.lock() {
                Ok(g) => *g,
                Err(p) => *p.into_inner(),
            };
            if let Some(tid) = maybe_ticket {
                self.inner.promote_api_waiter(&handle.bucket, tid);
            }
        }

        let abort_fn = Arc::new(on_aborted);
        if is_leader {
            let inner = Arc::clone(&self.inner);
            let handle_leader = Arc::clone(&handle);
            let abort_leader = Arc::clone(&abort_fn);
            let fut = make_leader(Arc::clone(&handle));
            tokio::spawn(async move {
                struct InflightCleanup<T: 'static, E: 'static> {
                    inner: Arc<EndpointRateLimiterInner>,
                    ckey: CoalesceKey,
                    handle: Arc<EndpointInflightHandle>,
                    abort_fn: Arc<dyn Fn() -> E + Send + Sync>,
                    _marker: std::marker::PhantomData<T>,
                }
                impl<T: 'static, E: 'static> Drop for InflightCleanup<T, E> {
                    fn drop(&mut self) {
                        if let Ok(mut map) = self.inner.inflight.lock() {
                            map.remove(&self.ckey);
                        }
                        if let Some(typed) = self.handle.slot.downcast_ref::<TypedInflightSlot<T, E>>()
                            && let Ok(mut r) = typed.result.lock()
                            && r.is_none()
                        {
                            *r = Some(Err((self.abort_fn)()));
                        }
                        self.handle.done_notify.notify_waiters();
                    }
                }
                let cleanup = InflightCleanup::<T, E> {
                    inner,
                    ckey,
                    handle: handle_leader,
                    abort_fn: abort_leader,
                    _marker: std::marker::PhantomData,
                };
                let res = fut.await;
                if let Ok(mut map) = cleanup.inner.inflight.lock() {
                    map.remove(&cleanup.ckey);
                }
                if let Some(typed) = cleanup.handle.slot.downcast_ref::<TypedInflightSlot<T, E>>()
                    && let Ok(mut r) = typed.result.lock()
                {
                    *r = Some(res);
                }
                cleanup.handle.done_notify.notify_waiters();
                std::mem::forget(cleanup);
            });
        }

        loop {
            let notified = handle.done_notify.notified();
            if let Some(typed) = handle.slot.downcast_ref::<TypedInflightSlot<T, E>>() {
                if let Ok(g) = typed.result.lock()
                    && let Some(ref res) = *g
                {
                    return res.clone();
                }
            } else {
                return Err(abort_fn());
            }
            notified.await;
        }
    }
}

impl EndpointRateLimiterInner {
    fn config(&self) -> EndpointRateLimitConfig {
        match self.config.read() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    fn update_config(&self, next: EndpointRateLimitConfig) {
        if let Ok(mut g) = self.config.write() {
            *g = next;
        }
        let api_ctrls: Vec<Arc<BucketController>> = match self.api_buckets.lock() {
            Ok(g) => g.values().cloned().collect(),
            Err(p) => p.into_inner().values().cloned().collect(),
        };
        for ctrl in api_ctrls {
            ctrl.wake_notify.notify_waiters();
        }
        let media_ctrls: Vec<Arc<MediaBucketController>> = match self.media_buckets.lock() {
            Ok(g) => g.values().cloned().collect(),
            Err(p) => p.into_inner().values().cloned().collect(),
        };
        for ctrl in media_ctrls {
            self.pump_media_waiters(&ctrl);
        }
    }

    fn peek_api_controller(&self, bucket: &str) -> Option<Arc<BucketController>> {
        let map = match self.api_buckets.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        map.get(bucket).cloned()
    }

    fn get_api_controller(&self, bucket: &str) -> Arc<BucketController> {
        let cfg = self.config();
        let bcfg = cfg.bucket_for(bucket);
        let mut map = match self.api_buckets.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if let Some(existing) = map.get(bucket) {
            return Arc::clone(existing);
        }
        let created = Arc::new(BucketController {
            bucket: bucket.to_string(),
            state: Mutex::new(BucketState::new(bcfg.burst)),
            wake_notify: Notify::new(),
        });
        map.insert(bucket.to_string(), Arc::clone(&created));
        created
    }

    fn peek_media_controller(&self, origin: &str) -> Option<Arc<MediaBucketController>> {
        let map = match self.media_buckets.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        map.get(origin).cloned()
    }

    fn get_media_controller(&self, origin: &str) -> Arc<MediaBucketController> {
        let mut map = match self.media_buckets.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if let Some(existing) = map.get(origin) {
            return Arc::clone(existing);
        }
        let created = Arc::new(MediaBucketController {
            origin: origin.to_string(),
            state: Mutex::new(MediaBucketState {
                in_flight: 0,
                interactive_q: VecDeque::new(),
                background_q: VecDeque::new(),
                backoff_until: None,
                consecutive_backoffs: 0,
            }),
        });
        map.insert(origin.to_string(), Arc::clone(&created));
        created
    }

    async fn acquire_with_ticket(
        self: &Arc<Self>,
        bucket: &str,
        priority: RequestPriority,
        inflight: Option<&EndpointInflightHandle>,
    ) -> u64 {
        let ctrl = self.get_api_controller(bucket);
        let cfg = self.config();
        let bcfg = cfg.bucket_for(bucket);

        let (rx, waiter_id, start_driver) = {
            let mut st = match ctrl.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let now = Instant::now();
            st.expire_window_if_elapsed(now);
            st.refill(now, bcfg.min_interval, bcfg.burst);

            let eff_prio = inflight
                .map(|h| h.effective_priority(priority))
                .unwrap_or(priority);
            let backoff_active = st.backoff_until.is_some_and(|u| u > now);
            let win_blocked = st
                .window_deadline_for(
                    now,
                    eff_prio,
                    bcfg.background_floor,
                    cfg.enforce_rate_limits,
                )
                .is_some();
            let tokens_ready =
                !cfg.enforce_rate_limits || bcfg.min_interval.is_zero() || st.tokens >= 1.0;

            let can_fast_path = match eff_prio {
                RequestPriority::Interactive => {
                    !st.driver_running
                        && !st.has_live_waiters()
                        && !backoff_active
                        && !win_blocked
                        && tokens_ready
                }
                RequestPriority::Background => {
                    !st.driver_running
                        && !st.has_live_waiters()
                        && !backoff_active
                        && !win_blocked
                        && tokens_ready
                }
            };

            if can_fast_path {
                st.consume_slot(now, bcfg.min_interval, cfg.enforce_rate_limits);
                return 0;
            }

            let id = st.next_waiter_id;
            st.next_waiter_id = st.next_waiter_id.saturating_add(1);
            if let Some(h) = inflight
                && let Ok(mut g) = h.ticket_slot.lock()
            {
                *g = Some(id);
            }
            let final_prio = inflight
                .map(|h| h.effective_priority(eff_prio))
                .unwrap_or(eff_prio);
            let (tx, rx) = oneshot::channel();
            match final_prio {
                RequestPriority::Interactive => st.interactive_q.push_back(ApiWaiter { id, tx }),
                RequestPriority::Background => st.background_q.push_back(ApiWaiter { id, tx }),
            }
            let start = !st.driver_running;
            if start {
                st.driver_running = true;
            }
            (rx, id, start)
        };

        if start_driver {
            let inner = Arc::clone(self);
            let ctrl_bg = Arc::clone(&ctrl);
            tokio::spawn(async move {
                inner.drive_api_bucket(ctrl_bg).await;
            });
        } else {
            ctrl.wake_notify.notify_waiters();
        }

        let _ = rx.await;
        waiter_id
    }

    fn promote_api_waiter(&self, bucket: &str, waiter_id: u64) {
        if waiter_id == 0 {
            return;
        }
        let ctrl = self.get_api_controller(bucket);
        let moved = {
            let mut st = match ctrl.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some(pos) = st.background_q.iter().position(|w| w.id == waiter_id)
                && let Some(waiter) = st.background_q.remove(pos)
            {
                st.interactive_q.push_back(waiter);
                true
            } else {
                false
            }
        };
        if moved {
            ctrl.wake_notify.notify_waiters();
        }
    }

    async fn drive_api_bucket(self: Arc<Self>, ctrl: Arc<BucketController>) {
        loop {
            let sleep_deadline = {
                let cfg = self.config();
                let bcfg = cfg.bucket_for(&ctrl.bucket);
                let mut st = match ctrl.state.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                if !st.has_live_waiters() {
                    st.driver_running = false;
                    return;
                }
                let now = Instant::now();
                st.expire_window_if_elapsed(now);
                st.refill(now, bcfg.min_interval, bcfg.burst);

                let backoff_deadline = st.backoff_until.filter(|&u| u > now);
                let token_deadline = if !cfg.enforce_rate_limits
                    || bcfg.min_interval.is_zero()
                    || st.tokens >= 1.0
                {
                    None
                } else {
                    let missing = (1.0 - st.tokens).max(0.0);
                    let wait_secs = missing * bcfg.min_interval.as_secs_f64();
                    Some(now + Duration::from_secs_f64(wait_secs))
                };
                let common_deadline = max_instant_opt(backoff_deadline, token_deadline);

                if !st.interactive_q.is_empty() {
                    let fg_win_deadline = st.window_deadline_for(
                        now,
                        RequestPriority::Interactive,
                        bcfg.background_floor,
                        cfg.enforce_rate_limits,
                    );
                    if let Some(d) = max_instant_opt(common_deadline, fg_win_deadline) {
                        Some(d)
                    } else {
                        while let Some(tx) = st.pop_live_interactive() {
                            if tx.send(()).is_ok() {
                                st.consume_slot(now, bcfg.min_interval, cfg.enforce_rate_limits);
                                break;
                            }
                        }
                        if !st.has_live_waiters() {
                            st.driver_running = false;
                            return;
                        }
                        None
                    }
                } else {
                    let bg_win_deadline = st.window_deadline_for(
                        now,
                        RequestPriority::Background,
                        bcfg.background_floor,
                        cfg.enforce_rate_limits,
                    );
                    if let Some(d) = max_instant_opt(common_deadline, bg_win_deadline) {
                        Some(d)
                    } else {
                        while let Some(tx) = st.pop_live_background() {
                            if tx.send(()).is_ok() {
                                st.consume_slot(now, bcfg.min_interval, cfg.enforce_rate_limits);
                                break;
                            }
                        }
                        if !st.has_live_waiters() {
                            st.driver_running = false;
                            return;
                        }
                        None
                    }
                }
            };

            if let Some(deadline) = sleep_deadline {
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => {}
                    _ = ctrl.wake_notify.notified() => {}
                }
            }
        }
    }

    async fn acquire_media_permit(
        self: &Arc<Self>,
        origin: &str,
        priority: RequestPriority,
    ) -> EndpointMediaPermit {
        loop {
            let now = Instant::now();
            let api_backoff = self.peek_api_controller(origin).and_then(|api_ctrl| {
                let st = match api_ctrl.state.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                st.backoff_until.filter(|&u| u > now)
            });
            let media_backoff = self.peek_media_controller(origin).and_then(|media_ctrl| {
                let st = match media_ctrl.state.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                st.backoff_until.filter(|&u| u > now)
            });
            let backoff = match (api_backoff, media_backoff) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            match backoff {
                Some(until) => tokio::time::sleep_until(until).await,
                None => break,
            }
        }

        let ctrl = self.get_media_controller(origin);
        let limit = self.config().media_limit_for(origin);

        let rx = {
            let mut st = match ctrl.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            st.interactive_q.retain(|tx| !tx.is_closed());
            st.background_q.retain(|tx| !tx.is_closed());

            if st.in_flight < limit && st.interactive_q.is_empty() && st.background_q.is_empty() {
                st.in_flight += 1;
                return EndpointMediaPermit {
                    inner: Arc::clone(self),
                    controller: Arc::clone(&ctrl),
                };
            }

            let (tx, rx) = oneshot::channel();
            match priority {
                RequestPriority::Interactive => st.interactive_q.push_back(tx),
                RequestPriority::Background => st.background_q.push_back(tx),
            }
            rx
        };

        if rx.await.is_err() {
            let mut st = match ctrl.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            st.in_flight += 1;
        }

        EndpointMediaPermit {
            inner: Arc::clone(self),
            controller: ctrl,
        }
    }

    fn release_media_slot(&self, ctrl: &Arc<MediaBucketController>) {
        let limit = self.config().media_limit_for(&ctrl.origin);
        let mut st = match ctrl.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        st.in_flight = st.in_flight.saturating_sub(1);
        Self::grant_media_waiters_locked(&mut st, limit);
    }

    fn pump_media_waiters(&self, ctrl: &Arc<MediaBucketController>) {
        let limit = self.config().media_limit_for(&ctrl.origin);
        let mut st = match ctrl.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        Self::grant_media_waiters_locked(&mut st, limit);
    }

    fn grant_media_waiters_locked(st: &mut MediaBucketState, limit: usize) {
        while st.in_flight < limit {
            let next_tx = loop {
                if let Some(tx) = st.interactive_q.pop_front() {
                    if !tx.is_closed() {
                        break Some(tx);
                    }
                } else if let Some(tx) = st.background_q.pop_front() {
                    if !tx.is_closed() {
                        break Some(tx);
                    }
                } else {
                    break None;
                }
            };
            let Some(tx) = next_tx else {
                break;
            };
            if tx.send(()).is_ok() {
                st.in_flight += 1;
            }
        }
    }
}

fn compute_backoff_delay(consecutive_backoffs: u32, retry_after_header: Option<&str>) -> Duration {
    let parsed_delay = retry_after_header.and_then(|raw| {
        let trimmed = raw.trim();
        if let Ok(secs) = trimmed.parse::<u64>() {
            if secs == 0 {
                Some(Duration::from_millis(50))
            } else {
                Some(Duration::from_secs(secs.min(120)))
            }
        } else if let Some(target_epoch) = parse_http_date_epoch_secs(trimmed) {
            let now_epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let delta_secs = target_epoch.saturating_sub(now_epoch);
            if delta_secs == 0 {
                Some(Duration::from_millis(50))
            } else {
                Some(Duration::from_secs(delta_secs.min(120)))
            }
        } else {
            None
        }
    });

    parsed_delay.unwrap_or_else(|| {
        let shift = consecutive_backoffs.saturating_sub(1).min(6);
        let ms = 500_u64.saturating_mul(1_u64 << shift).min(30_000);
        Duration::from_millis(ms)
    })
}

#[cfg(test)]
mod media_backoff_tests {
    use super::*;

    #[tokio::test]
    async fn media_backoff_does_not_stall_api_acquire() {
        let limiter = EndpointRateLimiter::new(EndpointRateLimitConfig::default());
        let bucket = "chan:site:4chan";

        // Record a 2-second 429/503 backoff on the media lane only.
        let delay = limiter.record_media_backoff(bucket, Some("2"));
        assert_eq!(delay, Duration::from_secs(2));

        // API catalog.json acquire on the exact same site bucket must NOT stall.
        let start = Instant::now();
        limiter.acquire(bucket, RequestPriority::Interactive).await;
        assert!(
            start.elapsed() < Duration::from_millis(250),
            "API acquire must not stall on media backoff (elapsed={:?})",
            start.elapsed()
        );
    }
}
