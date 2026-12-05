//! Shared SQLite bootstrap (`open_sqlite_rw`) and two-tier persistence [`RetentionPolicy`]
//! reused across web plugins (`ChanPlugin`, `XPlugin`, `RedditPlugin`).

use std::path::Path;

use serde::{Deserialize, Serialize};

/// User-selected local persistence rule for normal (non-private) tabs across two-tier
/// `RollingCache` + `ThreadArchive` stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RetentionPolicy {
    /// Save visited streams to bounded `RollingCache` and keep explicitly archived threads
    /// permanently in `ThreadArchive`.
    #[default]
    #[serde(alias = "RollingWithPinned")]
    RollingWithArchived,
    /// Permanently archive every visited thread and stream into `ThreadArchive`.
    ArchiveEverything,
    /// Do not retain normal browsing in `RollingCache`; persist only explicitly archived threads.
    #[serde(alias = "PinnedOnly")]
    ArchivedOnly,
}

impl RetentionPolicy {
    pub const ALL: [Self; 3] = [
        Self::RollingWithArchived,
        Self::ArchiveEverything,
        Self::ArchivedOnly,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::RollingWithArchived => "Rolling Cache + Archived",
            Self::ArchiveEverything => "Archive Everything",
            Self::ArchivedOnly => "Archived Only",
        }
    }
}

/// Opens (or creates) a read-write SQLite database at `path` with standardized production pragmas:
/// - Creates parent directories if missing.
/// - Sets `0600` file permissions on Unix.
/// - Enables `journal_mode=WAL`, `synchronous=NORMAL`, `foreign_keys=ON`, and `busy_timeout=5000`.
pub fn open_sqlite_rw(path: &Path) -> Result<rusqlite::Connection, String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create SQLite directory {}: {e}", parent.display()))?;
    }

    let conn = rusqlite::Connection::open(path)
        .map_err(|e| format!("Failed to open SQLite database {}: {e}", path.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }

    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA foreign_keys=ON;
         PRAGMA busy_timeout=5000;",
    )
    .map_err(|e| format!("Failed to configure SQLite pragmas on {}: {e}", path.display()))?;

    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::TestSandbox;

    #[test]
    fn test_open_sqlite_rw_sets_wal_pragmas_and_0600_permissions() {
        let sandbox = TestSandbox::new("sqlite_open_rw_pragmas");
        let db_path = sandbox.path().join("nested").join("test.sqlite");
        let conn = open_sqlite_rw(&db_path).expect("open sqlite rw");

        let mode: String = conn
            .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
            .expect("journal_mode");
        assert_eq!(mode.to_ascii_lowercase(), "wal");

        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys;", [], |r| r.get(0))
            .expect("foreign_keys");
        assert_eq!(fk, 1);

        let busy: i64 = conn
            .query_row("PRAGMA busy_timeout;", [], |r| r.get(0))
            .expect("busy_timeout");
        assert_eq!(busy, 5000);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perm = std::fs::metadata(&db_path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(perm, 0o600);
        }
    }

    #[test]
    fn test_retention_policy_deserializes_legacy_pinned_aliases() {
        let legacy_roll: RetentionPolicy =
            serde_json::from_str("\"RollingWithPinned\"").expect("legacy RollingWithPinned");
        assert_eq!(legacy_roll, RetentionPolicy::RollingWithArchived);

        let legacy_only: RetentionPolicy =
            serde_json::from_str("\"PinnedOnly\"").expect("legacy PinnedOnly");
        assert_eq!(legacy_only, RetentionPolicy::ArchivedOnly);
    }
}
