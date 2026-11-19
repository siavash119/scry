use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::route::PluginRoute;

/// Toolkit-independent unique window identifier mapped bijectively by each UI frontend
/// to its native window handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RuntimeWindowId(pub u64);

impl RuntimeWindowId {
    /// Allocates a monotonically increasing process-unique [`RuntimeWindowId`].
    pub fn unique() -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        Self(NEXT_ID.fetch_add(1, Ordering::Relaxed))
    }
}

/// Concrete [`bough_core::WindowWorkspace`] specialization keyed by toolkit-free [`RuntimeWindowId`].
pub type ShellWorkspace = bough_core::WindowWorkspace<RuntimeWindowId, PluginRoute>;
