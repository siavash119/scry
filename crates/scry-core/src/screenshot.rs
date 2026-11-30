//! Pure `StreamScreenshot` capture scope, storage location mode, and token-expanded
//! `ScreenshotFilenameConfig` shared across plugins and `UnifiedFeed`.

use serde::{Deserialize, Serialize};

pub const MIN_SCREENSHOT_RENDER_WIDTH: u32 = 240;
pub const MAX_SCREENSHOT_RENDER_WIDTH: u32 = 4096;
pub const SCREENSHOT_RENDER_WIDTH_STEP: i32 = 80;
pub const DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET: u32 = 960;

pub const DEFAULT_SCREENSHOT_THREAD_TEMPLATE: &str = "{%Y%m%d%H%M%S}-{board}-{thread}-{target}";
pub const DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE: &str =
    "{%Y%m%d%H%M%S}-container-{title}-{target}";
pub const DEFAULT_SCREENSHOT_TARGET_SINGLE_POST: &str = "p{post}";
pub const DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS: &str = "selected-{first}-{last}";
pub const DEFAULT_SCREENSHOT_TARGET_FULL_STREAM: &str = "{mode}";

/// Normalizes an optional screenshot render width override into
/// `[MIN_SCREENSHOT_RENDER_WIDTH, MAX_SCREENSHOT_RENDER_WIDTH]`.
pub fn normalize_screenshot_render_width(width: Option<u32>) -> Option<u32> {
    width
        .filter(|&w| w > 0)
        .map(|w| w.clamp(MIN_SCREENSHOT_RENDER_WIDTH, MAX_SCREENSHOT_RENDER_WIDTH))
}

/// Capture scope for a `StreamScreenshot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotCaptureScope {
    /// Captures all marked root cards in `StreamSelection`, or falls back to the focused root card
    /// (including any currently open inline nested replies).
    #[default]
    SelectedOrFocused,
    /// Captures all loaded visible cards in the active stream or container.
    FullStream,
}

/// Configures where rendered `StreamScreenshot` PNG files are saved on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotStorageMode {
    /// Save all screenshots into the dedicated hard path (`screenshots_directory`).
    #[default]
    HardPath,
    /// Delegate destination lookup to the owning plugin's local archive folder when archived,
    /// falling back to the global screenshots directory for unarchived streams and `UnifiedFeed`.
    #[serde(alias = "relative_to_data")]
    RelativeToArchive,
}

impl ScreenshotStorageMode {
    pub const ALL: &'static [Self] = &[Self::HardPath, Self::RelativeToArchive];

    pub const fn id(self) -> &'static str {
        match self {
            Self::HardPath => "hard_path",
            Self::RelativeToArchive => "relative_to_archive",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::HardPath => "Hard Path (Default)",
            Self::RelativeToArchive => "Relative to Archive",
        }
    }
}

fn default_screenshot_thread_template() -> String {
    DEFAULT_SCREENSHOT_THREAD_TEMPLATE.to_string()
}

fn default_screenshot_container_template() -> String {
    DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE.to_string()
}

fn default_screenshot_target_single_post() -> String {
    DEFAULT_SCREENSHOT_TARGET_SINGLE_POST.to_string()
}

fn default_screenshot_target_selected_posts() -> String {
    DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS.to_string()
}

fn default_screenshot_target_full_stream() -> String {
    DEFAULT_SCREENSHOT_TARGET_FULL_STREAM.to_string()
}

/// Metadata tokens supplied by a plugin stream or `UnifiedFeed` when formatting a
/// `StreamScreenshot` filename via [`ScreenshotFilenameConfig`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScreenshotFilenameContext {
    pub plugin: String,
    pub site: String,
    pub collection: String,
    pub stream: String,
    pub author: String,
    pub title: String,
    pub mode: String,
    pub scope: ScreenshotCaptureScope,
    pub item_ids: Vec<u64>,
    pub is_container: bool,
}

/// User-configurable filename templates for `StreamScreenshot` files, consisting of two base
/// templates (`thread_template` and `container_template`) and three `{target}` sub-templates
/// (`target_single_post`, `target_selected_posts`, and `target_full_stream`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenshotFilenameConfig {
    #[serde(default = "default_screenshot_thread_template")]
    pub thread_template: String,
    #[serde(default = "default_screenshot_container_template")]
    pub container_template: String,
    #[serde(default = "default_screenshot_target_single_post")]
    pub target_single_post: String,
    #[serde(default = "default_screenshot_target_selected_posts")]
    pub target_selected_posts: String,
    #[serde(default = "default_screenshot_target_full_stream")]
    pub target_full_stream: String,
}

impl Default for ScreenshotFilenameConfig {
    fn default() -> Self {
        Self {
            thread_template: default_screenshot_thread_template(),
            container_template: default_screenshot_container_template(),
            target_single_post: default_screenshot_target_single_post(),
            target_selected_posts: default_screenshot_target_selected_posts(),
            target_full_stream: default_screenshot_target_full_stream(),
        }
    }
}

impl ScreenshotFilenameConfig {
    /// Normalizes any empty/whitespace-only template fields back to their defaults.
    pub fn normalize(&mut self) {
        if self.thread_template.trim().is_empty() {
            self.thread_template = default_screenshot_thread_template();
        } else {
            self.thread_template = self.thread_template.trim().to_string();
        }
        if self.container_template.trim().is_empty() {
            self.container_template = default_screenshot_container_template();
        } else {
            self.container_template = self.container_template.trim().to_string();
        }
        if self.target_single_post.trim().is_empty() {
            self.target_single_post = default_screenshot_target_single_post();
        } else {
            self.target_single_post = self.target_single_post.trim().to_string();
        }
        if self.target_selected_posts.trim().is_empty() {
            self.target_selected_posts = default_screenshot_target_selected_posts();
        } else {
            self.target_selected_posts = self.target_selected_posts.trim().to_string();
        }
        if self.target_full_stream.trim().is_empty() {
            self.target_full_stream = default_screenshot_target_full_stream();
        } else {
            self.target_full_stream = self.target_full_stream.trim().to_string();
        }
    }

    pub fn normalized(mut self) -> Self {
        self.normalize();
        self
    }

    pub fn effective_thread_template(&self) -> &str {
        let t = self.thread_template.trim();
        if t.is_empty() {
            DEFAULT_SCREENSHOT_THREAD_TEMPLATE
        } else {
            t
        }
    }

    pub fn effective_container_template(&self) -> &str {
        let t = self.container_template.trim();
        if t.is_empty() {
            DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE
        } else {
            t
        }
    }

    pub fn effective_target_single_post(&self) -> &str {
        let t = self.target_single_post.trim();
        if t.is_empty() {
            DEFAULT_SCREENSHOT_TARGET_SINGLE_POST
        } else {
            t
        }
    }

    pub fn effective_target_selected_posts(&self) -> &str {
        let t = self.target_selected_posts.trim();
        if t.is_empty() {
            DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS
        } else {
            t
        }
    }

    pub fn effective_target_full_stream(&self) -> &str {
        let t = self.target_full_stream.trim();
        if t.is_empty() {
            DEFAULT_SCREENSHOT_TARGET_FULL_STREAM
        } else {
            t
        }
    }

    /// Formats a screenshot filename using the current UTC system clock.
    pub fn format_filename_now(&self, ctx: &ScreenshotFilenameContext) -> String {
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        self.format_filename_utc(ctx, now_unix)
    }

    /// Formats a screenshot filename at deterministic UTC `unix_secs`.
    pub fn format_filename_utc(&self, ctx: &ScreenshotFilenameContext, unix_secs: i64) -> String {
        self.format_filename_with_strftime(ctx, |fmt| format_utc_strftime(unix_secs, fmt))
    }

    /// Formats a screenshot filename using a caller-supplied `strftime` formatter for `{%...}` tokens.
    pub fn format_filename_with_strftime(
        &self,
        ctx: &ScreenshotFilenameContext,
        mut format_strftime: impl FnMut(&str) -> String,
    ) -> String {
        let plugin_tok = sanitize_ident_token(&ctx.plugin, "scry");
        let site_tok = sanitize_ident_token(&ctx.site, &plugin_tok);
        let collection_tok = sanitize_ident_token(
            &ctx.collection,
            if ctx.is_container {
                "container"
            } else {
                "stream"
            },
        );
        let title_slug = sanitize_filename_slug(&ctx.title);
        let stream_tok = if ctx.stream.trim().is_empty() {
            title_slug.clone()
        } else {
            sanitize_ident_token(&ctx.stream, &title_slug)
        };
        let author_tok = sanitize_ident_token(&ctx.author, "unknown");
        let mode_tok = sanitize_ident_token(&ctx.mode, "all");

        let first_no = ctx.item_ids.first().copied().unwrap_or(0);
        let last_no = ctx.item_ids.last().copied().unwrap_or(0);
        let count_str = ctx.item_ids.len().to_string();
        let first_str = first_no.to_string();
        let last_str = last_no.to_string();
        let post_str = if ctx.item_ids.len() <= 1 {
            first_str.clone()
        } else {
            format!("{first_no}-{last_no}")
        };

        let target_tmpl = match ctx.scope {
            ScreenshotCaptureScope::FullStream => self.effective_target_full_stream(),
            ScreenshotCaptureScope::SelectedOrFocused => {
                if !ctx.is_container && ctx.item_ids.len() == 1 {
                    self.effective_target_single_post()
                } else if ctx.item_ids.len() == 1 {
                    self.effective_target_single_post()
                } else {
                    self.effective_target_selected_posts()
                }
            }
        };

        let mut expand_tokens = |template: &str, target_expansion: Option<&str>| -> String {
            let mut out = String::with_capacity(template.len() + 32);
            let mut rest = template;
            while let Some(open_idx) = rest.find('{') {
                out.push_str(&rest[..open_idx]);
                let after_open = &rest[open_idx + 1..];
                if let Some(close_idx) = after_open.find('}') {
                    let token = &after_open[..close_idx];
                    if token.starts_with('%') {
                        out.push_str(&format_strftime(token));
                    } else {
                        match token {
                            "plugin" => out.push_str(&plugin_tok),
                            "site" => out.push_str(&site_tok),
                            "collection" | "board" => out.push_str(&collection_tok),
                            "stream" | "thread" => out.push_str(&stream_tok),
                            "author" => out.push_str(&author_tok),
                            "title" => out.push_str(&title_slug),
                            "post" => out.push_str(&post_str),
                            "first" | "first_post" => out.push_str(&first_str),
                            "last" | "last_post" => out.push_str(&last_str),
                            "count" => out.push_str(&count_str),
                            "mode" => out.push_str(&mode_tok),
                            "target" => {
                                if let Some(t_val) = target_expansion {
                                    out.push_str(t_val);
                                }
                            }
                            _ => {
                                out.push('{');
                                out.push_str(token);
                                out.push('}');
                            }
                        }
                    }
                    rest = &after_open[close_idx + 1..];
                } else {
                    out.push('{');
                    out.push_str(after_open);
                    rest = "";
                }
            }
            out.push_str(rest);
            out
        };

        let expanded_target = expand_tokens(target_tmpl, None);
        let base_tmpl = if ctx.is_container {
            self.effective_container_template()
        } else {
            self.effective_thread_template()
        };
        let raw_name = expand_tokens(base_tmpl, Some(&expanded_target));
        sanitize_png_filename(&raw_name)
    }
}

/// Sanitizes an arbitrary filename candidate and ensures a `.png` suffix.
pub fn sanitize_png_filename(raw_name: &str) -> String {
    let sanitized: String = raw_name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                || c.is_control()
            {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = sanitized.trim().trim_matches('.');
    let stem = if trimmed.is_empty() {
        "screenshot".to_string()
    } else {
        trimmed.to_string()
    };
    if stem.to_ascii_lowercase().ends_with(".png") {
        stem
    } else {
        format!("{stem}.png")
    }
}

/// Sanitizes a human-readable tab or stream title into a compact lowercase hyphenated slug.
pub fn sanitize_filename_slug(raw: &str) -> String {
    let mut slug = String::new();
    let mut prev_hyphen = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_hyphen = false;
        } else if !prev_hyphen && !slug.is_empty() {
            slug.push('-');
            prev_hyphen = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "container".to_string()
    } else {
        trimmed.chars().take(32).collect()
    }
}

fn sanitize_ident_token(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut prev_hyphen = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '@' | '.') {
            out.push(ch.to_ascii_lowercase());
            prev_hyphen = false;
        } else if ch == '-' || ch.is_whitespace() || ch == '/' {
            if !prev_hyphen && !out.is_empty() {
                out.push('-');
                prev_hyphen = true;
            }
        }
    }
    let trimmed = out.trim_matches(|c| c == '-' || c == '.');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// Converts Unix days since `1970-01-01` into `(year, month 1..=12, day 1..=31, day_of_year 1..=366, weekday 0=Sun..=6=Sat)`.
fn civil_from_days(days_since_epoch: i64) -> (i32, u32, u32, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = (yoe as i64) + era * 400;
    let doy_march = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy_march + 2) / 153; // [0, 11]
    let d = (doy_march - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    let year = (y + i64::from(m <= 2)) as i32;

    let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let month_offsets: [u32; 12] = if is_leap {
        [0, 31, 60, 91, 121, 152, 182, 213, 244, 274, 305, 335]
    } else {
        [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334]
    };
    let doy = month_offsets
        .get((m.saturating_sub(1)) as usize)
        .copied()
        .unwrap_or(0)
        + d;
    let wday = days_since_epoch.rem_euclid(7);
    let sunday_zero_wday = ((wday + 4) % 7) as u32;
    (year, m, d, doy, sunday_zero_wday)
}

/// Pure zero-dependency UTC `strftime` formatter supporting standard date/time directives.
pub fn format_utc_strftime(unix_secs: i64, fmt: &str) -> String {
    let days = unix_secs.div_euclid(86_400);
    let secs_of_day = unix_secs.rem_euclid(86_400) as u32;
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;
    let (year, month, day, doy, wday) = civil_from_days(days);

    const SHORT_WDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const LONG_WDAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    const SHORT_MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const LONG_MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];

    let mut out = String::with_capacity(fmt.len() + 16);
    let mut chars = fmt.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        let Some(spec) = chars.next() else {
            out.push('%');
            break;
        };
        match spec {
            '%' => out.push('%'),
            'Y' => out.push_str(&format!("{year:04}")),
            'y' => out.push_str(&format!("{:02}", year.rem_euclid(100))),
            'm' => out.push_str(&format!("{month:02}")),
            'd' => out.push_str(&format!("{day:02}")),
            'e' => out.push_str(&format!("{day:2}")),
            'H' => out.push_str(&format!("{hour:02}")),
            'I' => {
                let h12 = match hour % 12 {
                    0 => 12,
                    v => v,
                };
                out.push_str(&format!("{h12:02}"));
            }
            'M' => out.push_str(&format!("{minute:02}")),
            'S' => out.push_str(&format!("{second:02}")),
            'p' => out.push_str(if hour < 12 { "AM" } else { "PM" }),
            'P' => out.push_str(if hour < 12 { "am" } else { "pm" }),
            'F' => out.push_str(&format!("{year:04}-{month:02}-{day:02}")),
            'T' => out.push_str(&format!("{hour:02}:{minute:02}:{second:02}")),
            'R' => out.push_str(&format!("{hour:02}:{minute:02}")),
            'D' => out.push_str(&format!(
                "{month:02}/{day:02}/{:02}",
                year.rem_euclid(100)
            )),
            'j' => out.push_str(&format!("{doy:03}")),
            'w' => out.push_str(&wday.to_string()),
            'u' => {
                let iso_wday = if wday == 0 { 7 } else { wday };
                out.push_str(&iso_wday.to_string());
            }
            'a' => out.push_str(SHORT_WDAYS.get(wday as usize).copied().unwrap_or("Sun")),
            'A' => out.push_str(LONG_WDAYS.get(wday as usize).copied().unwrap_or("Sunday")),
            'b' | 'h' => out.push_str(
                SHORT_MONTHS
                    .get(month.saturating_sub(1) as usize)
                    .copied()
                    .unwrap_or("Jan"),
            ),
            'B' => out.push_str(
                LONG_MONTHS
                    .get(month.saturating_sub(1) as usize)
                    .copied()
                    .unwrap_or("January"),
            ),
            's' => out.push_str(&unix_secs.to_string()),
            other => {
                out.push('%');
                out.push(other);
            }
        }
    }
    out
}
