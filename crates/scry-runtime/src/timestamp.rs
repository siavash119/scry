//! Shared post-timestamp formatting across `ChanPlugin`, `XPlugin`, and `UnifiedFeed` honoring
//! [`TimestampDisplayMode`] (`SystemTime`, `RelativeRecent`, and `Relative`) in the user's system
//! local time zone.

use chrono::{DateTime, Local, TimeZone as _};
use scry_core::TimestampDisplayMode;

const RECENT_RELATIVE_CUTOFF_SECS: i64 = 24 * 60 * 60;

/// Formats a non-negative elapsed duration in seconds into a compact relative label (`just now`,
/// `5m ago`, `2h ago`, `3d ago`, `4mo ago`, `2y ago`).
pub fn format_relative_elapsed(elapsed_secs: i64) -> String {
    if elapsed_secs < 60 {
        return "just now".to_string();
    }
    let mins = elapsed_secs / 60;
    if mins < 60 {
        return format!("{mins}m ago");
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("{hours}h ago");
    }
    let days = hours / 24;
    if days < 30 {
        return format!("{days}d ago");
    }
    let months = days / 30;
    if months < 12 {
        return format!("{months}mo ago");
    }
    let years = days / 365;
    format!("{}y ago", years.max(1))
}

/// Deterministic post-timestamp formatter parameterized over `now_local`, converting `unix_secs`
/// into the user's system local time zone (or relative elapsed time) according to `mode`.
pub fn format_post_timestamp_at(
    unix_secs: i64,
    mode: TimestampDisplayMode,
    now_local: DateTime<Local>,
    fallback: Option<&str>,
) -> String {
    if unix_secs <= 0 {
        return fallback.unwrap_or_default().to_string();
    }
    let Some(local_dt) = Local.timestamp_opt(unix_secs, 0).single() else {
        return fallback.unwrap_or_default().to_string();
    };
    let elapsed = now_local.timestamp().saturating_sub(unix_secs);
    match mode {
        TimestampDisplayMode::SystemTime => local_dt.format("%Y-%m-%d %H:%M:%S").to_string(),
        TimestampDisplayMode::Relative => format_relative_elapsed(elapsed),
        TimestampDisplayMode::RelativeRecent => {
            if elapsed < RECENT_RELATIVE_CUTOFF_SECS {
                format_relative_elapsed(elapsed)
            } else {
                local_dt.format("%Y-%m-%d %H:%M").to_string()
            }
        }
    }
}

/// Formats `unix_secs` for post display using `chrono::Local::now()` and `mode`.
pub fn format_post_timestamp(
    unix_secs: i64,
    mode: TimestampDisplayMode,
    fallback: Option<&str>,
) -> String {
    format_post_timestamp_at(unix_secs, mode, Local::now(), fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_post_timestamp_modes_and_fallback() {
        let now_unix = 1_764_750_000_i64;
        let now_local = Local
            .timestamp_opt(now_unix, 0)
            .single()
            .expect("valid test timestamp");

        // Zero/invalid unix_secs falls back gracefully
        assert_eq!(
            format_post_timestamp_at(0, TimestampDisplayMode::SystemTime, now_local, Some("raw")),
            "raw"
        );

        // SystemTime formats in local timezone with seconds
        let recent_ts = now_unix - 180; // 3m ago
        let expected_local_full = Local
            .timestamp_opt(recent_ts, 0)
            .single()
            .expect("valid")
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        assert_eq!(
            format_post_timestamp_at(recent_ts, TimestampDisplayMode::SystemTime, now_local, None),
            expected_local_full
        );

        // Relative formats recent and old timestamps
        assert_eq!(
            format_post_timestamp_at(now_unix - 20, TimestampDisplayMode::Relative, now_local, None),
            "just now"
        );
        assert_eq!(
            format_post_timestamp_at(recent_ts, TimestampDisplayMode::Relative, now_local, None),
            "3m ago"
        );
        assert_eq!(
            format_post_timestamp_at(
                now_unix - 5 * 86_400,
                TimestampDisplayMode::Relative,
                now_local,
                None
            ),
            "5d ago"
        );

        // RelativeRecent uses relative < 24h and static local time >= 24h
        assert_eq!(
            format_post_timestamp_at(
                recent_ts,
                TimestampDisplayMode::RelativeRecent,
                now_local,
                None
            ),
            "3m ago"
        );
        let old_ts = now_unix - 3 * 86_400;
        let expected_old_local = Local
            .timestamp_opt(old_ts, 0)
            .single()
            .expect("valid")
            .format("%Y-%m-%d %H:%M")
            .to_string();
        assert_eq!(
            format_post_timestamp_at(old_ts, TimestampDisplayMode::RelativeRecent, now_local, None),
            expected_old_local
        );
    }
}
