use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use tokio::sync::{Notify, oneshot};
use tokio::time::Instant;

use super::endpoint::{FOUR_CHAN_SITE_ID, SiteId};
use super::post::Thread;
use super::ApiError;

pub const DEFAULT_CHAN_API_MIN_INTERVAL_MS: u64 = 1050;
pub const DEFAULT_CHAN_MEDIA_MAX_CONCURRENT: usize = 6;
pub const DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS: u64 = 1500;
pub const DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT: usize = 3;
pub const DEFAULT_ARCHIVE_API_BURST: usize = 2;
pub const BYPASS_MEDIA_CONCURRENCY_CEILING: usize = 32;
pub const CHAN_SAME_THREAD_MIN_POLL_INTERVAL: Duration = Duration::from_secs(10);

/// Priority lane for outgoing HTTP API and media CDN requests.
/// [`RequestPriority::Interactive`] always drains strictly ahead of [`RequestPriority::Background`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RequestPriority {
    #[default]
    Interactive,
    Background,
}

/// Logical remote origin bucket key for per-origin rate limiting and concurrency control.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RateLimitOrigin {
    ChanSite,
    Site(SiteId),
    ExternalArchive(String),
}

impl RateLimitOrigin {
    pub fn for_site(site_id: &SiteId) -> Self {
        if site_id == FOUR_CHAN_SITE_ID {
            Self::ChanSite
        } else {
            Self::Site(site_id.clone())
        }
    }

    pub fn external_archive(domain: impl Into<String>) -> Self {
        let normalized = domain
            .into()
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        Self::ExternalArchive(normalized)
    }
}

/// Live rate-limiter and concurrency configuration applied to `ChanClient`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitConfig {
    pub enforce_rate_limits: bool,
    pub chan_api_min_interval_ms: u64,
    pub chan_media_max_concurrent: usize,
    pub archive_api_min_interval_ms: u64,
    pub archive_media_max_concurrent: usize,
    pub archive_interval_overrides_ms: HashMap<String, u64>,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            enforce_rate_limits: true,
            chan_api_min_interval_ms: DEFAULT_CHAN_API_MIN_INTERVAL_MS,
            chan_media_max_concurrent: DEFAULT_CHAN_MEDIA_MAX_CONCURRENT,
            archive_api_min_interval_ms: DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS,
            archive_media_max_concurrent: DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT,
            archive_interval_overrides_ms: HashMap::new(),
        }
    }
}

impl RateLimitConfig {
    pub fn api_params_for(&self, origin: &RateLimitOrigin) -> (Duration, f64) {
        match origin {
            RateLimitOrigin::ChanSite | RateLimitOrigin::Site(_) => (
                Duration::from_millis(self.chan_api_min_interval_ms.max(1)),
                1.0,
            ),
            RateLimitOrigin::ExternalArchive(domain) => {
                let ms = self
                    .archive_interval_overrides_ms
                    .get(domain)
                    .copied()
                    .unwrap_or(self.archive_api_min_interval_ms)
                    .max(1);
                (Duration::from_millis(ms), DEFAULT_ARCHIVE_API_BURST as f64)
            }
        }
    }

    pub fn media_limit_for(&self, origin: &RateLimitOrigin) -> usize {
        let base = match origin {
            RateLimitOrigin::ChanSite | RateLimitOrigin::Site(_) => {
                self.chan_media_max_concurrent.max(1)
            }
            RateLimitOrigin::ExternalArchive(_) => self.archive_media_max_concurrent.max(1),
        };
        if self.enforce_rate_limits {
            base
        } else {
            base.max(BYPASS_MEDIA_CONCURRENCY_CEILING)
        }
    }
}

#[derive(Debug)]
struct ApiWaiter {
    id: u64,
    tx: oneshot::Sender<()>,
}

#[derive(Debug)]
struct ApiBucketState {
    tokens: f64,
    last_refill: Instant,
    backoff_until: Option<Instant>,
    consecutive_backoffs: u32,
    driver_running: bool,
    next_waiter_id: u64,
    interactive_q: VecDeque<ApiWaiter>,
    background_q: VecDeque<ApiWaiter>,
}

impl ApiBucketState {
    fn new(initial_burst: f64) -> Self {
        Self {
            tokens: initial_burst,
            last_refill: Instant::now(),
            backoff_until: None,
            consecutive_backoffs: 0,
            driver_running: false,
            next_waiter_id: 1,
            interactive_q: VecDeque::new(),
            background_q: VecDeque::new(),
        }
    }

    fn refill(&mut self, now: Instant, min_interval: Duration, burst: f64) {
        if now > self.last_refill {
            let elapsed_secs = now.duration_since(self.last_refill).as_secs_f64();
            let interval_secs = min_interval.as_secs_f64().max(0.001);
            self.tokens = (self.tokens + elapsed_secs / interval_secs).min(burst);
            self.last_refill = now;
        } else if self.tokens > burst {
            self.tokens = burst;
        }
    }

    fn pop_next_live_waiter(&mut self) -> Option<oneshot::Sender<()>> {
        while let Some(w) = self.interactive_q.pop_front() {
            if !w.tx.is_closed() {
                return Some(w.tx);
            }
        }
        while let Some(w) = self.background_q.pop_front() {
            if !w.tx.is_closed() {
                return Some(w.tx);
            }
        }
        None
    }

    fn has_live_waiters(&mut self) -> bool {
        self.interactive_q.retain(|w| !w.tx.is_closed());
        self.background_q.retain(|w| !w.tx.is_closed());
        !self.interactive_q.is_empty() || !self.background_q.is_empty()
    }
}

#[derive(Debug)]
struct OriginApiController {
    origin: RateLimitOrigin,
    state: Mutex<ApiBucketState>,
    wake_notify: Notify,
}

#[derive(Debug)]
struct MediaBucketState {
    in_flight: usize,
    interactive_q: VecDeque<oneshot::Sender<()>>,
    background_q: VecDeque<oneshot::Sender<()>>,
}

#[derive(Debug)]
struct OriginMediaController {
    origin: RateLimitOrigin,
    state: Mutex<MediaBucketState>,
}

/// Guard returned by [`RateLimiter::acquire_media_permit`] that releases a media concurrency slot
/// and wakes the highest-priority waiting request on drop.
pub struct MediaPermit {
    limiter: Arc<RateLimiter>,
    controller: Arc<OriginMediaController>,
}

impl Drop for MediaPermit {
    fn drop(&mut self) {
        self.limiter.release_media_slot(&self.controller);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CoalesceThreadKey {
    pub origin: RateLimitOrigin,
    pub board: String,
    pub thread_no: u64,
    pub has_store: bool,
    pub is_private: bool,
}

#[derive(Debug, Clone)]
enum SharedThreadError {
    NotFound(String),
    InvalidFormat(String),
    CloudflareChallenge {
        domain: String,
        url: String,
        message: String,
    },
}

impl From<ApiError> for SharedThreadError {
    fn from(err: ApiError) -> Self {
        match err {
            ApiError::NotFound(m) => Self::NotFound(m),
            ApiError::Json(e) => Self::InvalidFormat(e.to_string()),
            ApiError::InvalidFormat(m) => Self::InvalidFormat(m),
            ApiError::CloudflareChallenge {
                domain,
                url,
                message,
            } => Self::CloudflareChallenge {
                domain,
                url,
                message,
            },
        }
    }
}

impl From<SharedThreadError> for ApiError {
    fn from(err: SharedThreadError) -> Self {
        match err {
            SharedThreadError::NotFound(m) => Self::NotFound(m),
            SharedThreadError::InvalidFormat(m) => Self::InvalidFormat(m),
            SharedThreadError::CloudflareChallenge {
                domain,
                url,
                message,
            } => Self::CloudflareChallenge {
                domain,
                url,
                message,
            },
        }
    }
}

#[derive(Debug)]
pub struct InflightThreadHandle {
    pub origin: RateLimitOrigin,
    pub promoted: AtomicBool,
    pub promote_notify: Notify,
    pub ticket_slot: Mutex<Option<u64>>,
    result: Mutex<Option<Result<Thread, SharedThreadError>>>,
    done_notify: Notify,
}

impl InflightThreadHandle {
    pub fn effective_priority(&self, initial: RequestPriority) -> RequestPriority {
        if self.promoted.load(Ordering::Acquire) {
            RequestPriority::Interactive
        } else {
            initial
        }
    }
}

#[derive(Debug)]
pub struct RateLimiter {
    config: RwLock<RateLimitConfig>,
    api_buckets: Mutex<HashMap<RateLimitOrigin, Arc<OriginApiController>>>,
    media_buckets: Mutex<HashMap<RateLimitOrigin, Arc<OriginMediaController>>>,
    inflight_threads: Mutex<HashMap<CoalesceThreadKey, Arc<InflightThreadHandle>>>,
    last_thread_polls: Mutex<HashMap<(String, u64), Instant>>,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(RateLimitConfig::default())
    }
}

impl RateLimiter {
    pub fn new(config: RateLimitConfig) -> Self {
        Self {
            config: RwLock::new(config),
            api_buckets: Mutex::new(HashMap::new()),
            media_buckets: Mutex::new(HashMap::new()),
            inflight_threads: Mutex::new(HashMap::new()),
            last_thread_polls: Mutex::new(HashMap::new()),
        }
    }

    pub fn config(&self) -> RateLimitConfig {
        match self.config.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn update_config(self: &Arc<Self>, next: RateLimitConfig) {
        if let Ok(mut guard) = self.config.write() {
            *guard = next;
        }
        let api_controllers: Vec<Arc<OriginApiController>> = match self.api_buckets.lock() {
            Ok(guard) => guard.values().cloned().collect(),
            Err(poisoned) => poisoned.into_inner().values().cloned().collect(),
        };
        for ctrl in api_controllers {
            ctrl.wake_notify.notify_waiters();
        }
        let media_controllers: Vec<Arc<OriginMediaController>> = match self.media_buckets.lock() {
            Ok(guard) => guard.values().cloned().collect(),
            Err(poisoned) => poisoned.into_inner().values().cloned().collect(),
        };
        for ctrl in media_controllers {
            self.pump_media_waiters(&ctrl);
        }
    }

    fn get_api_controller(&self, origin: &RateLimitOrigin) -> Arc<OriginApiController> {
        let cfg = self.config();
        let (_, burst) = cfg.api_params_for(origin);
        let mut map = match self.api_buckets.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(existing) = map.get(origin) {
            return Arc::clone(existing);
        }
        let created = Arc::new(OriginApiController {
            origin: origin.clone(),
            state: Mutex::new(ApiBucketState::new(burst)),
            wake_notify: Notify::new(),
        });
        map.insert(origin.clone(), Arc::clone(&created));
        created
    }

    fn get_media_controller(&self, origin: &RateLimitOrigin) -> Arc<OriginMediaController> {
        let mut map = match self.media_buckets.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(existing) = map.get(origin) {
            return Arc::clone(existing);
        }
        let created = Arc::new(OriginMediaController {
            origin: origin.clone(),
            state: Mutex::new(MediaBucketState {
                in_flight: 0,
                interactive_q: VecDeque::new(),
                background_q: VecDeque::new(),
            }),
        });
        map.insert(origin.clone(), Arc::clone(&created));
        created
    }

    pub fn record_thread_poll(&self, board: &str, thread_no: u64) {
        if let Ok(mut map) = self.last_thread_polls.lock() {
            map.insert((board.to_string(), thread_no), Instant::now());
        }
    }

    pub async fn await_same_thread_poll_guard(
        self: &Arc<Self>,
        board: &str,
        thread_no: u64,
        priority: RequestPriority,
        inflight: Option<&InflightThreadHandle>,
    ) {
        let ctrl = self.get_api_controller(&RateLimitOrigin::ChanSite);
        let key = (board.to_string(), thread_no);
        loop {
            let eff_prio = inflight
                .map(|h| h.effective_priority(priority))
                .unwrap_or(priority);
            if eff_prio == RequestPriority::Interactive || !self.config().enforce_rate_limits {
                return;
            }
            let deadline = {
                let Ok(map) = self.last_thread_polls.lock() else {
                    return;
                };
                let Some(&last) = map.get(&key) else {
                    return;
                };
                let target = last + CHAN_SAME_THREAD_MIN_POLL_INTERVAL;
                if Instant::now() >= target {
                    return;
                }
                target
            };
            if let Some(handle) = inflight {
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => {}
                    _ = ctrl.wake_notify.notified() => {}
                    _ = handle.promote_notify.notified() => {}
                }
            } else {
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => {}
                    _ = ctrl.wake_notify.notified() => {}
                }
            }
        }
    }

    pub fn record_success(&self, origin: &RateLimitOrigin) {
        let ctrl = self.get_api_controller(origin);
        if let Ok(mut st) = ctrl.state.lock() {
            st.consecutive_backoffs = 0;
        }
    }

    pub fn record_rate_limit_backoff(
        &self,
        origin: &RateLimitOrigin,
        retry_after_header: Option<&str>,
    ) -> Duration {
        let ctrl = self.get_api_controller(origin);
        let mut st = match ctrl.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        st.consecutive_backoffs = st.consecutive_backoffs.saturating_add(1).min(8);

        let parsed_delay = retry_after_header.and_then(|raw| {
            let trimmed = raw.trim();
            if let Ok(secs) = trimmed.parse::<u64>() {
                if secs == 0 {
                    Some(Duration::from_millis(50))
                } else {
                    Some(Duration::from_secs(secs.min(120)))
                }
            } else if let Ok(target) = httpdate::parse_http_date(trimmed) {
                let d = target
                    .duration_since(std::time::SystemTime::now())
                    .unwrap_or(Duration::from_millis(50));
                Some(d.min(Duration::from_secs(120)))
            } else {
                None
            }
        });

        let delay = parsed_delay.unwrap_or_else(|| {
            let shift = st.consecutive_backoffs.saturating_sub(1).min(6);
            let ms = 500_u64.saturating_mul(1_u64 << shift).min(30_000);
            Duration::from_millis(ms)
        });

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

    pub async fn coalesce_thread_fetch<F, Fut>(
        self: &Arc<Self>,
        key: CoalesceThreadKey,
        priority: RequestPriority,
        make_leader: F,
    ) -> Result<Thread, ApiError>
    where
        F: FnOnce(Arc<InflightThreadHandle>) -> Fut,
        Fut: Future<Output = Result<Thread, ApiError>> + Send + 'static,
    {
        let (handle, is_leader) = {
            let mut map = match self.inflight_threads.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some(existing) = map.get(&key) {
                (Arc::clone(existing), false)
            } else {
                let created = Arc::new(InflightThreadHandle {
                    origin: key.origin.clone(),
                    promoted: AtomicBool::new(priority == RequestPriority::Interactive),
                    promote_notify: Notify::new(),
                    ticket_slot: Mutex::new(None),
                    result: Mutex::new(None),
                    done_notify: Notify::new(),
                });
                map.insert(key.clone(), Arc::clone(&created));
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
                self.promote_api_waiter(&handle.origin, tid);
            }
        }

        if is_leader {
            let limiter = Arc::clone(self);
            let handle_leader = Arc::clone(&handle);
            let fut = make_leader(Arc::clone(&handle));
            tokio::spawn(async move {
                struct InflightCleanup {
                    limiter: Arc<RateLimiter>,
                    key: CoalesceThreadKey,
                    handle: Arc<InflightThreadHandle>,
                }
                impl Drop for InflightCleanup {
                    fn drop(&mut self) {
                        if let Ok(mut map) = self.limiter.inflight_threads.lock() {
                            map.remove(&self.key);
                        }
                        if let Ok(mut r) = self.handle.result.lock()
                            && r.is_none()
                        {
                            *r = Some(Err(SharedThreadError::InvalidFormat(
                                "In-flight thread request aborted".to_string(),
                            )));
                        }
                        self.handle.done_notify.notify_waiters();
                    }
                }
                let cleanup = InflightCleanup {
                    limiter: Arc::clone(&limiter),
                    key,
                    handle: Arc::clone(&handle_leader),
                };
                let res = fut.await.map_err(SharedThreadError::from);
                if let Ok(mut map) = cleanup.limiter.inflight_threads.lock() {
                    map.remove(&cleanup.key);
                }
                if let Ok(mut r) = cleanup.handle.result.lock() {
                    *r = Some(res);
                }
                cleanup.handle.done_notify.notify_waiters();
                std::mem::forget(cleanup);
            });
        }

        loop {
            let notified = handle.done_notify.notified();
            if let Ok(g) = handle.result.lock()
                && let Some(ref res) = *g
            {
                return res.clone().map_err(ApiError::from);
            }
            notified.await;
        }
    }

    pub async fn acquire_api_slot_for_inflight(
        self: &Arc<Self>,
        handle: &InflightThreadHandle,
        initial_priority: RequestPriority,
    ) {
        let eff_prio = handle.effective_priority(initial_priority);
        let _ = self
            .acquire_api_slot_with_ticket(&handle.origin, eff_prio, Some(&handle.ticket_slot))
            .await;
    }

    pub async fn acquire_api_slot(
        self: &Arc<Self>,
        origin: &RateLimitOrigin,
        priority: RequestPriority,
    ) {
        let _ = self
            .acquire_api_slot_with_ticket(origin, priority, None)
            .await;
    }

    pub(crate) async fn acquire_api_slot_with_ticket(
        self: &Arc<Self>,
        origin: &RateLimitOrigin,
        priority: RequestPriority,
        ticket_slot: Option<&Mutex<Option<u64>>>,
    ) -> u64 {
        let ctrl = self.get_api_controller(origin);
        let cfg = self.config();
        let (min_interval, burst) = cfg.api_params_for(origin);

        let (rx, waiter_id, start_driver) = {
            let mut st = match ctrl.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let now = Instant::now();
            st.refill(now, min_interval, burst);
            let backoff_active = st.backoff_until.is_some_and(|u| u > now);

            if !st.driver_running && !st.has_live_waiters() && !backoff_active {
                if !cfg.enforce_rate_limits {
                    return 0;
                }
                if st.tokens >= 1.0 {
                    st.tokens = (st.tokens - 1.0).max(0.0);
                    return 0;
                }
            }

            let id = st.next_waiter_id;
            st.next_waiter_id = st.next_waiter_id.saturating_add(1);
            if let Some(slot) = ticket_slot
                && let Ok(mut g) = slot.lock()
            {
                *g = Some(id);
            }
            let (tx, rx) = oneshot::channel();
            let final_prio = if ticket_slot.is_some()
                && priority == RequestPriority::Background
                && self.is_ticket_already_promoted(origin, id)
            {
                RequestPriority::Interactive
            } else {
                priority
            };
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
            let limiter = Arc::clone(self);
            let ctrl_bg = Arc::clone(&ctrl);
            tokio::spawn(async move {
                limiter.drive_api_bucket(ctrl_bg).await;
            });
        }

        let _ = rx.await;
        waiter_id
    }

    fn is_ticket_already_promoted(&self, origin: &RateLimitOrigin, waiter_id: u64) -> bool {
        let Ok(map) = self.inflight_threads.lock() else {
            return false;
        };
        map.values().any(|h| {
            h.origin == *origin
                && h.promoted.load(Ordering::Acquire)
                && h.ticket_slot.lock().ok().and_then(|g| *g) == Some(waiter_id)
        })
    }

    pub(crate) fn promote_api_waiter(&self, origin: &RateLimitOrigin, waiter_id: u64) {
        if waiter_id == 0 {
            return;
        }
        let ctrl = self.get_api_controller(origin);
        let mut st = match ctrl.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if let Some(pos) = st.background_q.iter().position(|w| w.id == waiter_id)
            && let Some(waiter) = st.background_q.remove(pos)
        {
            st.interactive_q.push_back(waiter);
        }
    }

    async fn drive_api_bucket(self: Arc<Self>, ctrl: Arc<OriginApiController>) {
        loop {
            let sleep_deadline = {
                let cfg = self.config();
                let (min_interval, burst) = cfg.api_params_for(&ctrl.origin);
                let mut st = match ctrl.state.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                if !st.has_live_waiters() {
                    st.driver_running = false;
                    return;
                }
                let now = Instant::now();
                st.refill(now, min_interval, burst);

                let backoff_deadline = st.backoff_until.filter(|&u| u > now);
                let token_deadline = if !cfg.enforce_rate_limits || st.tokens >= 1.0 {
                    None
                } else {
                    let missing = (1.0 - st.tokens).max(0.0);
                    let wait_secs = missing * min_interval.as_secs_f64();
                    Some(now + Duration::from_secs_f64(wait_secs))
                };

                let deadline = match (backoff_deadline, token_deadline) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };

                if let Some(d) = deadline {
                    Some(d)
                } else {
                    while let Some(tx) = st.pop_next_live_waiter() {
                        if tx.send(()).is_ok() {
                            if cfg.enforce_rate_limits {
                                st.tokens = (st.tokens - 1.0).max(0.0);
                            }
                            break;
                        }
                    }
                    if !st.has_live_waiters() {
                        st.driver_running = false;
                        return;
                    }
                    None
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

    pub async fn acquire_media_permit(
        self: &Arc<Self>,
        origin: &RateLimitOrigin,
        priority: RequestPriority,
    ) -> MediaPermit {
        // Respect any active server 429/503 backoff on this origin before opening new CDN transfers
        loop {
            let backoff = {
                let api_ctrl = self.get_api_controller(origin);
                let st = match api_ctrl.state.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                let now = Instant::now();
                st.backoff_until.filter(|&u| u > now)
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
                return MediaPermit {
                    limiter: Arc::clone(self),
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
            // Sender dropped only on shutdown; ensure permit count remains balanced
            let mut st = match ctrl.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            st.in_flight += 1;
        }

        MediaPermit {
            limiter: Arc::clone(self),
            controller: ctrl,
        }
    }

    fn release_media_slot(&self, ctrl: &Arc<OriginMediaController>) {
        let limit = self.config().media_limit_for(&ctrl.origin);
        let mut st = match ctrl.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        st.in_flight = st.in_flight.saturating_sub(1);
        Self::grant_media_waiters_locked(&mut st, limit);
    }

    fn pump_media_waiters(&self, ctrl: &Arc<OriginMediaController>) {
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
