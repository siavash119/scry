//! Pure, toolkit-free per-tab [`ThreadArchiveState`] state machine shared across
//! `ChanPlugin`, `XPlugin`, and `RedditPlugin`.
//!
//! Centralizes all `RetentionPolicy`, `PrivateTab`, `explicitly_unarchived`,
//! `archive_full_media_by_default`, live-refresh `FullMediaArchive` sync, and toolbar
//! button-state invariants behind one small, exhaustively testable interface.

use crate::profile::{ArchiveSettings, RetentionPolicy};

/// Action emitted when the user triggers 1-click Archive / Unarchive (`A` or toolbar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveToggleEffect {
    /// Persist thread into permanent `ThreadArchive`; when `download_full_media` is `true`,
    /// also kick off background full-resolution original media downloads.
    Archive { download_full_media: bool },
    /// Demote thread from `ThreadArchive` back into `RollingCache` (under `RollingWithArchived`).
    DemoteToRolling,
    /// Remove thread from `ThreadArchive` on disk while keeping the open tab alive in RAM
    /// (under `ArchivedOnly` or `ArchiveEverything`).
    RemoveFromArchive,
}

/// Action emitted when a thread finishes loading or refreshing from the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshArchiveEffect {
    /// Whether the refreshed thread should be persisted into permanent `ThreadArchive`.
    pub persist_permanent: bool,
    /// Whether the refreshed thread should be persisted into `RollingCache`.
    pub persist_rolling: bool,
    /// Whether newly arriving / missing original attachments should be downloaded in the
    /// background to keep a `FullMediaArchive` complete.
    pub download_missing_full_media: bool,
}

/// Visual & interactive state of the secondary `Archive Full` toolbar control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullMediaButtonState {
    /// Full media is not yet complete; clicking triggers `ArchiveThreadFullMedia`.
    Actionable,
    /// Background full-media download is currently running (rendered disabled).
    Downloading,
    /// All thread attachments are verified locally as a `FullMediaArchive` (rendered disabled).
    Complete,
}

impl FullMediaButtonState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Actionable => "⬇ Archive Full",
            Self::Downloading => "⬇ Archiving…",
            Self::Complete => "✓ Full Media",
        }
    }

    pub const fn text_label(self) -> &'static str {
        match self {
            Self::Actionable => "Archive Full",
            Self::Downloading => "Archiving…",
            Self::Complete => "Full Media",
        }
    }

    pub const fn icon(self) -> crate::IconId {
        match self {
            Self::Actionable => crate::IconId::Download,
            Self::Downloading => crate::IconId::Spinner,
            Self::Complete => crate::IconId::Check,
        }
    }

    pub fn is_enabled(self) -> bool {
        matches!(self, Self::Actionable)
    }
}

/// Per-tab `ThreadArchive` & `FullMediaArchive` state machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThreadArchiveState {
    /// Whether this thread is currently saved in permanent `ThreadArchive`.
    pub is_archived: bool,
    /// Whether this thread has been marked/verified as a `FullMediaArchive`.
    pub is_full_media_archived: bool,
    /// Whether a background `Archive Full` media download is currently in flight.
    pub full_media_downloading: bool,
    /// Session-scoped opt-out set when a user explicitly unarchives a thread under
    /// `RetentionPolicy::ArchiveEverything`, preventing subsequent refreshes from immediately
    /// re-archiving it unless the user clicks Archive again.
    pub explicitly_unarchived: bool,
}

impl ThreadArchiveState {
    pub const fn new() -> Self {
        Self {
            is_archived: false,
            is_full_media_archived: false,
            full_media_downloading: false,
            explicitly_unarchived: false,
        }
    }

    /// Label for the primary 1-click Archive toggle button.
    pub fn archive_button_label(self) -> &'static str {
        if self.is_archived {
            "💾 Archived"
        } else {
            "💾 Archive"
        }
    }

    /// Text-only label paired with [`Self::archive_button_icon`] in SVG-enabled frontends.
    pub const fn archive_button_text(self) -> &'static str {
        if self.is_archived {
            "Archived"
        } else {
            "Archive"
        }
    }

    /// Semantic icon for the primary 1-click Archive toggle button.
    pub const fn archive_button_icon(self) -> crate::IconId {
        crate::IconId::BoxArchive
    }

    /// Computes the secondary `Archive Full` button state.
    ///
    /// - `Downloading` (disabled) while a background download is in flight.
    /// - `Complete` (disabled) when archived as full media and no attachments are missing.
    /// - `Actionable` (`⬇ Archive Full`) otherwise — automatically reverting to clickable if new
    ///   replies arrive with un-downloaded attachments or a file is missing.
    pub fn full_media_button_state(self, has_missing_media: bool) -> FullMediaButtonState {
        if self.full_media_downloading {
            FullMediaButtonState::Downloading
        } else if self.is_archived && self.is_full_media_archived && !has_missing_media {
            FullMediaButtonState::Complete
        } else {
            FullMediaButtonState::Actionable
        }
    }

    /// Handles 1-click `ToggleArchiveThread` (`A` / `💾 Archive` button).
    /// Returns `None` in `PrivateTab`s (strict zero-disk-write invariant).
    pub fn toggle_archive(
        &mut self,
        is_private: bool,
        settings: ArchiveSettings,
    ) -> Option<ArchiveToggleEffect> {
        if is_private {
            return None;
        }
        if !self.is_archived {
            self.is_archived = true;
            self.explicitly_unarchived = false;
            let download_full_media = settings.archive_full_media_by_default;
            if download_full_media {
                self.is_full_media_archived = true;
                self.full_media_downloading = true;
            }
            Some(ArchiveToggleEffect::Archive {
                download_full_media,
            })
        } else {
            self.is_archived = false;
            self.is_full_media_archived = false;
            self.full_media_downloading = false;
            match settings.retention_policy {
                RetentionPolicy::RollingWithArchived => {
                    self.explicitly_unarchived = false;
                    Some(ArchiveToggleEffect::DemoteToRolling)
                }
                RetentionPolicy::ArchivedOnly => {
                    self.explicitly_unarchived = false;
                    Some(ArchiveToggleEffect::RemoveFromArchive)
                }
                RetentionPolicy::ArchiveEverything => {
                    self.explicitly_unarchived = true;
                    Some(ArchiveToggleEffect::RemoveFromArchive)
                }
            }
        }
    }

    /// Handles 1-click `ArchiveThreadFullMedia` (`Alt+Shift+a` / `⬇ Archive Full` button).
    /// Returns `false` in `PrivateTab`s or if a download is already in flight.
    pub fn request_full_media(&mut self, is_private: bool) -> bool {
        if is_private || self.full_media_downloading {
            return false;
        }
        self.is_archived = true;
        self.is_full_media_archived = true;
        self.full_media_downloading = true;
        self.explicitly_unarchived = false;
        true
    }

    /// Marks an in-flight `Archive Full` download as finished.
    pub fn finish_full_media_download(&mut self, all_verified: bool) {
        self.full_media_downloading = false;
        if self.is_archived {
            self.is_full_media_archived = all_verified;
        }
    }

    /// Reconciles tab state and persistence actions when a thread loads or refreshes.
    ///
    /// Guarantees:
    /// - `PrivateTab`s never write to disk (`persist_permanent == false`, `persist_rolling == false`).
    /// - Under `RollingWithArchived`, archiving is **strictly manual** (only previously archived
    ///   threads stay permanent; newly visited threads write to `RollingCache`).
    /// - Under `ArchiveEverything`, threads auto-archive unless `explicitly_unarchived` is set.
    /// - When a `FullMediaArchive` thread refreshes and has missing/new media, queues background
    ///   full-media download automatically.
    pub fn on_thread_refreshed(
        &mut self,
        is_private: bool,
        settings: ArchiveSettings,
        stored_archived: bool,
        stored_full_media: bool,
        has_missing_media: bool,
    ) -> RefreshArchiveEffect {
        if is_private {
            self.is_archived = false;
            self.is_full_media_archived = false;
            self.full_media_downloading = false;
            return RefreshArchiveEffect {
                persist_permanent: false,
                persist_rolling: false,
                download_missing_full_media: false,
            };
        }

        let prior_archived = !self.explicitly_unarchived && (self.is_archived || stored_archived);
        let auto_archive =
            !self.explicitly_unarchived && settings.retention_policy.archives_all_visited();
        let effective_archived = prior_archived || auto_archive;

        let prior_full_media =
            !self.explicitly_unarchived && (self.is_full_media_archived || stored_full_media);
        let effective_full_media = effective_archived
            && (prior_full_media || (auto_archive && settings.archive_full_media_by_default));

        self.is_archived = effective_archived;
        self.is_full_media_archived = effective_full_media;

        let persist_permanent = effective_archived;
        let persist_rolling = !effective_archived
            && !self.explicitly_unarchived
            && settings.retention_policy.persists_rolling();
        let download_missing_full_media = effective_full_media && has_missing_media;
        if download_missing_full_media {
            self.full_media_downloading = true;
        }

        RefreshArchiveEffect {
            persist_permanent,
            persist_rolling,
            download_missing_full_media,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_with_archived_is_strictly_manual_and_demotes_on_unarchive() {
        let settings = ArchiveSettings::default(); // RollingWithArchived, full_media=false
        let mut st = ThreadArchiveState::new();

        // Visiting a new thread writes only to RollingCache, never ThreadArchive
        let r = st.on_thread_refreshed(false, settings, false, false, true);
        assert!(!r.persist_permanent);
        assert!(r.persist_rolling);
        assert!(!r.download_missing_full_media);
        assert!(!st.is_archived);
        assert_eq!(st.archive_button_label(), "💾 Archive");
        assert_eq!(
            st.full_media_button_state(true),
            FullMediaButtonState::Actionable
        );

        // 1-click Archive promotes to ThreadArchive without full media
        assert_eq!(
            st.toggle_archive(false, settings),
            Some(ArchiveToggleEffect::Archive {
                download_full_media: false
            })
        );
        assert!(st.is_archived);
        assert!(!st.is_full_media_archived);
        assert_eq!(st.archive_button_label(), "💾 Archived");

        // 1-click Unarchive demotes back to RollingCache
        assert_eq!(
            st.toggle_archive(false, settings),
            Some(ArchiveToggleEffect::DemoteToRolling)
        );
        assert!(!st.is_archived);
        assert!(!st.explicitly_unarchived);
    }

    #[test]
    fn archive_everything_unarchive_sets_session_opt_out_until_rearchived() {
        let settings = ArchiveSettings {
            retention_policy: RetentionPolicy::ArchiveEverything,
            archive_full_media_by_default: true,
            ..Default::default()
        };
        let mut st = ThreadArchiveState::new();

        let r1 = st.on_thread_refreshed(false, settings, false, false, true);
        assert!(r1.persist_permanent);
        assert!(!r1.persist_rolling);
        assert!(r1.download_missing_full_media);
        assert!(st.is_archived);
        assert!(st.is_full_media_archived);
        st.finish_full_media_download(true);
        assert_eq!(
            st.full_media_button_state(false),
            FullMediaButtonState::Complete
        );
        assert!(!st.full_media_button_state(false).is_enabled());

        // Explicit unarchive removes from archive and opts out for this tab session
        assert_eq!(
            st.toggle_archive(false, settings),
            Some(ArchiveToggleEffect::RemoveFromArchive)
        );
        assert!(st.explicitly_unarchived);
        assert!(!st.is_archived);

        // Refresh must NOT re-archive while explicitly_unarchived is set
        let r2 = st.on_thread_refreshed(false, settings, false, false, true);
        assert!(!r2.persist_permanent);
        assert!(!r2.persist_rolling);
        assert!(!r2.download_missing_full_media);
        assert!(!st.is_archived);

        // Re-clicking Archive clears opt-out and triggers full media per default
        assert_eq!(
            st.toggle_archive(false, settings),
            Some(ArchiveToggleEffect::Archive {
                download_full_media: true
            })
        );
        assert!(!st.explicitly_unarchived);
        assert!(st.is_archived);
        assert!(st.full_media_downloading);
        assert_eq!(
            st.full_media_button_state(true),
            FullMediaButtonState::Downloading
        );
        assert!(!st.full_media_button_state(true).is_enabled());
    }

    #[test]
    fn full_media_archive_auto_downloads_new_replies_on_refresh_and_reverts_when_missing() {
        let settings = ArchiveSettings::default();
        let mut st = ThreadArchiveState::new();

        assert!(st.request_full_media(false));
        assert!(!st.request_full_media(false)); // already downloading
        st.finish_full_media_download(true);
        assert_eq!(
            st.full_media_button_state(false),
            FullMediaButtonState::Complete
        );
        // If new reply arrives with missing media, button reverts to Actionable and refresh downloads it
        assert_eq!(
            st.full_media_button_state(true),
            FullMediaButtonState::Actionable
        );
        let r = st.on_thread_refreshed(false, settings, true, true, true);
        assert!(r.persist_permanent);
        assert!(r.download_missing_full_media);
        assert!(st.full_media_downloading);
    }

    #[test]
    fn private_tab_never_persists_or_archives() {
        let settings = ArchiveSettings {
            retention_policy: RetentionPolicy::ArchiveEverything,
            archive_full_media_by_default: true,
            ..Default::default()
        };
        let mut st = ThreadArchiveState::new();
        assert_eq!(st.toggle_archive(true, settings), None);
        assert!(!st.request_full_media(true));
        let r = st.on_thread_refreshed(true, settings, true, true, true);
        assert!(!r.persist_permanent);
        assert!(!r.persist_rolling);
        assert!(!r.download_missing_full_media);
        assert!(!st.is_archived);
    }
}
