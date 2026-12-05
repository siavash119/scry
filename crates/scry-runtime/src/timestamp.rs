//! Shared post-timestamp formatting across `ChanPlugin`, `XPlugin`, and `UnifiedFeed` honoring
//! [`TimestampDisplayMode`] (`SystemTime`, `RelativeRecent`, and `Relative`) in the user's system
//! local time zone.

use chrono::{DateTime, Datelike as _, Local, TimeZone as _};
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

fn format_static_refreshed_time(dt_local: DateTime<Local>, now_local: DateTime<Local>) -> String {
    if dt_local.date_naive() == now_local.date_naive() {
        format!("Refreshed {}", dt_local.format("%H:%M"))
    } else if dt_local.year() == now_local.year() {
        format!("Refreshed {}", dt_local.format("%b %d %H:%M"))
    } else {
        format!("Refreshed {}", dt_local.format("%Y-%m-%d %H:%M"))
    }
}

/// Deterministic formatter for the toolbar `"Refreshed …"` pill, honoring [`TimestampDisplayMode`]:
/// - [`TimestampDisplayMode::SystemTime`]: compact local static time (`Refreshed HH:MM`,
///   `Refreshed %b %d %H:%M`, or `Refreshed %Y-%m-%d %H:%M`).
/// - [`TimestampDisplayMode::Relative`]: elapsed relative label (`Refreshed just now`,
///   `Refreshed 5m ago`, `Refreshed 3d ago`).
/// - [`TimestampDisplayMode::RelativeRecent`]: relative when `< 24h`, compact local static time
///   when `>= 24h`.
pub fn format_last_refreshed_pill_at(
    unix_ts: Option<i64>,
    mode: TimestampDisplayMode,
    now_local: DateTime<Local>,
) -> Option<String> {
    let ts = unix_ts.filter(|&t| t > 0)?;
    let dt_local = Local.timestamp_opt(ts, 0).single()?;
    let elapsed = now_local.timestamp().saturating_sub(ts);
    let label = match mode {
        TimestampDisplayMode::SystemTime => format_static_refreshed_time(dt_local, now_local),
        TimestampDisplayMode::Relative => format!("Refreshed {}", format_relative_elapsed(elapsed)),
        TimestampDisplayMode::RelativeRecent => {
            if elapsed < RECENT_RELATIVE_CUTOFF_SECS {
                format!("Refreshed {}", format_relative_elapsed(elapsed))
            } else {
                format_static_refreshed_time(dt_local, now_local)
            }
        }
    };
    Some(label)
}

/// Returns `true` when `stale_after_mins > 0` and at least `stale_after_mins` minutes have
/// elapsed between `cached_at_unix` and `now_unix`.
pub fn is_cache_stale(cached_at_unix: i64, stale_after_mins: u32, now_unix: i64) -> bool {
    if stale_after_mins == 0 || cached_at_unix <= 0 {
        return false;
    }
    now_unix.saturating_sub(cached_at_unix) >= i64::from(stale_after_mins) * 60
}

/// Formats `unix_ts` for the toolbar `"Refreshed …"` pill using `chrono::Local::now()` and `mode`.
pub fn format_last_refreshed_pill(
    unix_ts: Option<i64>,
    mode: TimestampDisplayMode,
) -> Option<String> {
    format_last_refreshed_pill_at(unix_ts, mode, Local::now())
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

    #[test]
    fn test_format_last_refreshed_pill_honors_timestamp_display_mode() {
        let now_local = Local
            .with_ymd_and_hms(2026, 12, 4, 15, 30, 0)
            .single()
            .expect("valid local datetime");
        let same_day = Local
            .with_ymd_and_hms(2026, 12, 4, 15, 25, 0)
            .single()
            .expect("same day");
        let earlier_this_year = Local
            .with_ymd_and_hms(2026, 3, 4, 18, 42, 0)
            .single()
            .expect("earlier this year");
        let prev_year = Local
            .with_ymd_and_hms(2025, 12, 31, 23, 59, 0)
            .single()
            .expect("previous year");

        assert_eq!(
            format_last_refreshed_pill_at(None, TimestampDisplayMode::SystemTime, now_local),
            None
        );
        assert_eq!(
            format_last_refreshed_pill_at(Some(0), TimestampDisplayMode::Relative, now_local),
            None
        );

        // SystemTime => compact static local dates
        assert_eq!(
            format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                TimestampDisplayMode::SystemTime,
                now_local,
            )
            .as_deref(),
            Some("Refreshed 15:25")
        );
        assert_eq!(
            format_last_refreshed_pill_at(
                Some(earlier_this_year.timestamp()),
                TimestampDisplayMode::SystemTime,
                now_local,
            )
            .as_deref(),
            Some("Refreshed Mar 04 18:42")
        );
        assert_eq!(
            format_last_refreshed_pill_at(
                Some(prev_year.timestamp()),
                TimestampDisplayMode::SystemTime,
                now_local,
            )
            .as_deref(),
            Some("Refreshed 2025-12-31 23:59")
        );

        // Relative => always relative elapsed
        assert_eq!(
            format_last_refreshed_pill_at(
                Some(now_local.timestamp() - 15),
                TimestampDisplayMode::Relative,
                now_local,
            )
            .as_deref(),
            Some("Refreshed just now")
        );
        assert_eq!(
            format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                TimestampDisplayMode::Relative,
                now_local,
            )
            .as_deref(),
            Some("Refreshed 5m ago")
        );
        assert_eq!(
            format_last_refreshed_pill_at(
                Some(now_local.timestamp() - 3 * 86_400),
                TimestampDisplayMode::Relative,
                now_local,
            )
            .as_deref(),
            Some("Refreshed 3d ago")
        );

        // RelativeRecent => relative < 24h, static >= 24h
        assert_eq!(
            format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                TimestampDisplayMode::RelativeRecent,
                now_local,
            )
            .as_deref(),
            Some("Refreshed 5m ago")
        );
        assert_eq!(
            format_last_refreshed_pill_at(
                Some(earlier_this_year.timestamp()),
                TimestampDisplayMode::RelativeRecent,
                now_local,
            )
            .as_deref(),
            Some("Refreshed Mar 04 18:42")
        );
        assert_eq!(
            format_last_refreshed_pill_at(
                Some(prev_year.timestamp()),
                TimestampDisplayMode::RelativeRecent,
                now_local,
            )
            .as_deref(),
            Some("Refreshed 2025-12-31 23:59")
        );
    }
}
