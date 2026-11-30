use serde::{Deserialize, Serialize};

use crate::model::session::ThreadViewMode;

/// Capture scope for a `PostScreenshot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenshotScope {
    /// Captures all marked posts in `selected_posts`, or falls back to the single focused post.
    SelectedOrFocused,
    /// Captures all visible posts in the active `Thread` or `Container` stream.
    EntireThread,
}

pub const DEFAULT_SCREENSHOT_THREAD_TEMPLATE: &str = "{%Y%m%d%H%M%S}-{board}-{thread}-{target}";
pub const DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE: &str =
    "{%Y%m%d%H%M%S}-container-{title}-{target}";
pub const DEFAULT_SCREENSHOT_TARGET_SINGLE_POST: &str = "p{post}";
pub const DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS: &str = "selected-{first}-{last}";
pub const DEFAULT_SCREENSHOT_TARGET_FULL_STREAM: &str = "{mode}";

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

/// User-configurable filename templates for `PostScreenshot` files, consisting of two base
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

    /// Formats a screenshot filename using the current local system time (`chrono::Local::now()`).
    pub fn format_filename(
        &self,
        single_thread: Option<&(String, u64)>,
        tab_title: &str,
        scope: ScreenshotScope,
        post_nos: &[u64],
        view_mode: ThreadViewMode,
    ) -> String {
        self.format_filename_with_timestamp(
            single_thread,
            tab_title,
            scope,
            post_nos,
            view_mode,
            &chrono::Local::now(),
        )
    }

    /// Formats a screenshot filename using the provided `chrono::DateTime` via `chrono`'s `strftime` engine.
    pub fn format_filename_with_timestamp<Tz: chrono::TimeZone>(
        &self,
        single_thread: Option<&(String, u64)>,
        tab_title: &str,
        scope: ScreenshotScope,
        post_nos: &[u64],
        view_mode: ThreadViewMode,
        now: &chrono::DateTime<Tz>,
    ) -> String
    where
        Tz::Offset: std::fmt::Display,
    {
        let clean_board = single_thread
            .map(|(b, _)| crate::model::archive_store::ArchiveStore::clean_board(b))
            .unwrap_or_else(|| "container".to_string());
        let title_slug = sanitize_filename_slug(tab_title);
        let thread_str = single_thread
            .map(|(_, t)| t.to_string())
            .unwrap_or_else(|| title_slug.clone());
        let first_no = post_nos.first().copied().unwrap_or(0);
        let last_no = post_nos.last().copied().unwrap_or(0);
        let count_str = post_nos.len().to_string();
        let first_str = first_no.to_string();
        let last_str = last_no.to_string();
        let post_str = if post_nos.len() <= 1 {
            first_str.clone()
        } else {
            format!("{}-{}", first_no, last_no)
        };
        let mode_str = view_mode.slug();

        let target_tmpl = match scope {
            ScreenshotScope::EntireThread => self.effective_target_full_stream(),
            ScreenshotScope::SelectedOrFocused => {
                if single_thread.is_some() && post_nos.len() == 1 {
                    self.effective_target_single_post()
                } else {
                    self.effective_target_selected_posts()
                }
            }
        };

        let expand_tokens = |template: &str, target_expansion: Option<&str>| -> String {
            let mut out = String::with_capacity(template.len() + 32);
            let mut rest = template;
            while let Some(open_idx) = rest.find('{') {
                out.push_str(&rest[..open_idx]);
                let after_open = &rest[open_idx + 1..];
                if let Some(close_idx) = after_open.find('}') {
                    let token = &after_open[..close_idx];
                    if token.starts_with('%') {
                        let mut formatted = String::new();
                        if std::fmt::Write::write_fmt(
                            &mut formatted,
                            format_args!("{}", now.format(token)),
                        )
                        .is_ok()
                        {
                            out.push_str(&formatted);
                        } else {
                            out.push_str(token);
                        }
                    } else {
                        match token {
                            "plugin" => out.push_str("chan"),
                            "site" => out.push_str("4chan"),
                            "board" | "collection" => out.push_str(&clean_board),
                            "thread" | "stream" => out.push_str(&thread_str),
                            "author" => out.push_str("anonymous"),
                            "title" => out.push_str(&title_slug),
                            "post" => out.push_str(&post_str),
                            "first" | "first_post" => out.push_str(&first_str),
                            "last" | "last_post" => out.push_str(&last_str),
                            "count" => out.push_str(&count_str),
                            "mode" => out.push_str(mode_str),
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
        let base_tmpl = if single_thread.is_some() {
            self.effective_thread_template()
        } else {
            self.effective_container_template()
        };
        let raw_name = expand_tokens(base_tmpl, Some(&expanded_target));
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
            format!("{}.png", stem)
        }
    }
}

/// Resolved plan for rendering and saving a `PostScreenshot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenshotPlan {
    pub post_nos: Vec<u64>,
    pub single_thread: Option<(String, u64)>,
    pub filename: String,
    pub view_mode: ThreadViewMode,
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_screenshot_filename_config_normalization_and_timestamp_formatting() {
        let mut cfg = ScreenshotFilenameConfig {
            thread_template: "   ".to_string(),
            container_template: " custom-{title}-{target} ".to_string(),
            target_single_post: String::new(),
            target_selected_posts: " sel-{first}-{last} ".to_string(),
            target_full_stream: "   ".to_string(),
        };
        cfg.normalize();
        assert_eq!(cfg.thread_template, DEFAULT_SCREENSHOT_THREAD_TEMPLATE);
        assert_eq!(cfg.container_template, "custom-{title}-{target}");
        assert_eq!(cfg.target_single_post, DEFAULT_SCREENSHOT_TARGET_SINGLE_POST);
        assert_eq!(cfg.target_selected_posts, "sel-{first}-{last}");
        assert_eq!(cfg.target_full_stream, DEFAULT_SCREENSHOT_TARGET_FULL_STREAM);

        let fixed_dt = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        assert_eq!(
            ScreenshotFilenameConfig::default().format_filename_with_timestamp(
                Some(&("g".to_string(), 100)),
                "/g/ - OP",
                ScreenshotScope::SelectedOrFocused,
                &[101],
                ThreadViewMode::All,
                &fixed_dt,
            ),
            "20231114221320-g-100-p101.png"
        );
    }
}
