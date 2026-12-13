//! Per-tab and per-container [`RefreshWave`] progress tracking (`done/total`) separating explicit
//! manual refreshes / cold loads from silent background auto-refresh waves.

/// Fixed minimum pixel width for toolbar `Refresh` buttons (`↻ Refresh`, `⏳ Refreshing`,
/// `⏳ 12/20`) so neighboring toolbar buttons never shift horizontally as the label changes.
pub const TOOLBAR_REFRESH_BUTTON_MIN_WIDTH: f32 = 104.0;

/// Progress of an active refresh wave (`done/total`) across one or more tabs/children.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct RefreshWave {
    pub done: u32,
    pub total: u32,
}

impl RefreshWave {
    /// Constructs a single-item active wave (`0/1`), used for single-tab manual/cold loads.
    pub const fn single_active() -> Self {
        Self { done: 0, total: 1 }
    }

    /// Constructs a single-item active wave when `active` is `true`, or an idle wave otherwise.
    pub const fn from_active(active: bool) -> Self {
        if active {
            Self::single_active()
        } else {
            Self { done: 0, total: 0 }
        }
    }

    /// Returns `true` while at least one item in this wave is still in flight.
    pub const fn is_active(self) -> bool {
        self.total > 0 && self.done < self.total
    }

    /// Number of items still in flight in this wave.
    pub const fn in_flight(self) -> u32 {
        self.total.saturating_sub(self.done)
    }

    /// Starts a fresh batch of `count` items (replacing any previous wave).
    pub fn start_batch(&mut self, count: u32) {
        self.done = 0;
        self.total = count;
    }

    /// Adds `count` newly started items to an active wave (e.g. staggered background polls).
    pub fn add_started(&mut self, count: u32) {
        if count == 0 {
            return;
        }
        if !self.is_active() {
            self.done = 0;
            self.total = count;
        } else {
            self.total = self.total.saturating_add(count);
        }
    }

    /// Marks `count` items as settled (`Ok` or `Err`). Automatically resets to idle `(0, 0)`
    /// once all started items have settled so the wave never gets stuck.
    pub fn mark_settled(&mut self, count: u32) {
        if self.total == 0 {
            return;
        }
        self.done = self.done.saturating_add(count).min(self.total);
        if self.done >= self.total {
            self.done = 0;
            self.total = 0;
        }
    }

    /// Clears this wave back to idle `(0, 0)`.
    pub fn clear(&mut self) {
        self.done = 0;
        self.total = 0;
    }

    /// Formats the fixed-width `Refresh` button label for a manual refresh / initial cold load:
    /// - Idle: `"↻ Refresh"`
    /// - Single-tab (`total == 1`): `"⏳ Refreshing"`
    /// - Multi-child container (`total > 1`): `"⏳ {done}/{total}"`
    pub fn refresh_button_label(self) -> String {
        if !self.is_active() {
            "↻ Refresh".to_string()
        } else if self.total > 1 {
            format!("⏳ {}/{}", self.done, self.total)
        } else {
            "⏳ Refreshing".to_string()
        }
    }

    /// Semantic icon paired with [`Self::refresh_button_text`] in SVG-enabled frontends.
    pub const fn refresh_button_icon(self) -> crate::IconId {
        if self.is_active() {
            crate::IconId::Spinner
        } else {
            crate::IconId::RotateRight
        }
    }

    /// Text-only label paired with [`Self::refresh_button_icon`] in SVG-enabled frontends.
    pub fn refresh_button_text(self) -> String {
        if !self.is_active() {
            "Refresh".to_string()
        } else if self.total > 1 {
            format!("{}/{}", self.done, self.total)
        } else {
            "Refreshing".to_string()
        }
    }

    /// Formats an `Auto` toggle pill label, appending ` (done/total)` while a background
    /// child refresh wave is active.
    pub fn auto_button_label(self, base_label: &str) -> String {
        if self.is_active() {
            format!("{base_label} ({}/{})", self.done, self.total)
        } else {
            base_label.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_wave_batch_and_staggered_background_lifecycle() {
        let mut wave = RefreshWave::default();
        assert!(!wave.is_active());
        assert_eq!(wave.refresh_button_label(), "↻ Refresh");
        assert_eq!(wave.auto_button_label("🔄 Auto"), "🔄 Auto");

        // Single-tab manual refresh shows plain "⏳ Refreshing"
        wave.start_batch(1);
        assert!(wave.is_active());
        assert_eq!(wave.in_flight(), 1);
        assert_eq!(wave.refresh_button_label(), "⏳ Refreshing");
        wave.mark_settled(1);
        assert!(!wave.is_active());
        assert_eq!(wave.refresh_button_label(), "↻ Refresh");

        // Multi-child container manual refresh counts 0/3 -> 1/3 -> 2/3 -> idle
        wave.start_batch(3);
        assert_eq!(wave.refresh_button_label(), "⏳ 0/3");
        wave.mark_settled(1);
        assert_eq!(wave.refresh_button_label(), "⏳ 1/3");
        wave.mark_settled(1);
        assert_eq!(wave.refresh_button_label(), "⏳ 2/3");
        wave.mark_settled(1);
        assert!(!wave.is_active());
        assert_eq!(wave.refresh_button_label(), "↻ Refresh");

        // Staggered background auto-refresh wave accumulates total while active and resets on 0 in-flight
        let mut bg = RefreshWave::default();
        bg.add_started(2);
        assert_eq!(bg.auto_button_label("🔄 Auto"), "🔄 Auto (0/2)");
        bg.mark_settled(1);
        assert_eq!(bg.auto_button_label("🔄 Auto"), "🔄 Auto (1/2)");
        bg.add_started(3);
        assert_eq!(bg.auto_button_label("🔄 Auto"), "🔄 Auto (1/5)");
        bg.mark_settled(4);
        assert!(!bg.is_active());
        assert_eq!(bg.auto_button_label("🔄 Auto"), "🔄 Auto");

        // Extra settle on idle never underflows or panics
        bg.mark_settled(5);
        assert!(!bg.is_active());
    }
}
