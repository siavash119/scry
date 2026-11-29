use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XEndpoints {
    pub web_origin: String,
    pub api_origin: String,
    pub upload_origin: String,
    pub syndication_origin: String,
    pub abs_origin: String,
    pub pbs_origin: String,
    pub video_origin: String,
}

impl Default for XEndpoints {
    fn default() -> Self {
        Self {
            web_origin: "https://x.com".to_string(),
            api_origin: "https://api.x.com".to_string(),
            upload_origin: "https://upload.x.com".to_string(),
            syndication_origin: "https://cdn.syndication.twimg.com".to_string(),
            abs_origin: "https://abs.twimg.com".to_string(),
            pbs_origin: "https://pbs.twimg.com".to_string(),
            video_origin: "https://video.twimg.com".to_string(),
        }
    }
}

fn trim_trailing_slash(s: &str) -> &str {
    s.trim().trim_end_matches('/')
}

impl XEndpoints {
    pub fn with_loopback_base(base: &str) -> Self {
        let b = trim_trailing_slash(base).to_string();
        Self {
            web_origin: b.clone(),
            api_origin: b.clone(),
            upload_origin: b.clone(),
            syndication_origin: b.clone(),
            abs_origin: b.clone(),
            pbs_origin: b.clone(),
            video_origin: b,
        }
    }

    /// Returns `true` if `url` targets an authenticated X web/API/upload origin (and NOT
    /// `twimg.com` CDN/syndication origins, preventing session leakage).
    pub fn is_session_cookie_origin(&self, url: &str) -> bool {
        let u = url.trim();
        for (non_session_origin, same_as_web) in [
            (
                trim_trailing_slash(&self.pbs_origin),
                trim_trailing_slash(&self.pbs_origin) == trim_trailing_slash(&self.web_origin),
            ),
            (
                trim_trailing_slash(&self.video_origin),
                trim_trailing_slash(&self.video_origin) == trim_trailing_slash(&self.web_origin),
            ),
            (
                trim_trailing_slash(&self.syndication_origin),
                trim_trailing_slash(&self.syndication_origin)
                    == trim_trailing_slash(&self.web_origin),
            ),
            (
                trim_trailing_slash(&self.abs_origin),
                trim_trailing_slash(&self.abs_origin) == trim_trailing_slash(&self.web_origin),
            ),
        ] {
            if !same_as_web && !non_session_origin.is_empty() && u.starts_with(non_session_origin) {
                return false;
            }
        }

        if let Ok(parsed) = Url::parse(u)
            && let Some(host) = parsed.host_str()
        {
            let h = host.to_ascii_lowercase();
            if h == "twimg.com" || h.ends_with(".twimg.com") {
                return false;
            }
            if h == "x.com" || h.ends_with(".x.com") {
                return true;
            }
        }

        for origin in [&self.web_origin, &self.api_origin, &self.upload_origin] {
            let trimmed = trim_trailing_slash(origin);
            if !trimmed.is_empty() && u.starts_with(trimmed) {
                return true;
            }
        }
        false
    }

    pub fn graphql_url(&self, query_id: &str, operation_name: &str) -> String {
        format!(
            "{}/i/api/graphql/{query_id}/{operation_name}",
            trim_trailing_slash(&self.web_origin)
        )
    }

    pub fn graphql_path(query_id: &str, operation_name: &str) -> String {
        format!("/i/api/graphql/{query_id}/{operation_name}")
    }

    pub fn web_home_url(&self) -> String {
        format!("{}/", trim_trailing_slash(&self.web_origin))
    }

    pub fn web_referer(&self) -> String {
        self.web_home_url()
    }

    pub fn account_access_url(&self) -> String {
        format!("{}/account/access", trim_trailing_slash(&self.web_origin))
    }

    pub fn status_url(&self, status_id: u64) -> String {
        format!(
            "{}/i/status/{status_id}",
            trim_trailing_slash(&self.web_origin)
        )
    }

    pub fn user_status_url(&self, handle: &str, status_id: u64) -> String {
        let clean = handle.trim().trim_start_matches('@');
        if clean.is_empty() || clean.eq_ignore_ascii_case("unknown") || clean.eq_ignore_ascii_case("i")
        {
            self.status_url(status_id)
        } else {
            format!(
                "{}/{clean}/status/{status_id}",
                trim_trailing_slash(&self.web_origin)
            )
        }
    }

    pub fn is_web_origin(&self, url: &str) -> bool {
        let base = trim_trailing_slash(&self.web_origin);
        if base.is_empty() {
            return false;
        }
        let u = url.trim();
        u == base
            || u.strip_prefix(base)
                .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('?'))
    }

    pub fn rewrite_cdn_url(&self, raw_url: &str) -> String {
        let trimmed = raw_url.trim();
        for prefix in ["https://pbs.twimg.com", "http://pbs.twimg.com"] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                return format!("{}{rest}", trim_trailing_slash(&self.pbs_origin));
            }
        }
        for prefix in ["https://video.twimg.com", "http://video.twimg.com"] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                return format!("{}{rest}", trim_trailing_slash(&self.video_origin));
            }
        }
        trimmed.to_string()
    }

    pub fn status_ssr_url(&self, status_id: u64) -> String {
        self.status_url(status_id)
    }

    pub fn syndication_tweet_url(&self, status_id: u64, token: &str) -> String {
        format!(
            "{}/tweet-result?id={status_id}&token={token}",
            trim_trailing_slash(&self.syndication_origin)
        )
    }

    pub fn syndication_profile_url(&self, handle: &str) -> String {
        format!(
            "{}/srv/timeline-profile/screen-name/{handle}",
            trim_trailing_slash(&self.syndication_origin)
        )
    }

    pub fn guest_activate_url(&self) -> String {
        format!(
            "{}/1.1/guest/activate.json",
            trim_trailing_slash(&self.api_origin)
        )
    }

    pub fn trends_available_url(&self) -> String {
        format!(
            "{}/1.1/trends/available.json",
            trim_trailing_slash(&self.api_origin)
        )
    }

    pub fn trends_place_url(&self, woeid: u32) -> String {
        format!(
            "{}/1.1/trends/place.json?id={woeid}",
            trim_trailing_slash(&self.api_origin)
        )
    }

    pub fn media_upload_url(&self) -> String {
        format!(
            "{}/i/media/upload.json",
            trim_trailing_slash(&self.upload_origin)
        )
    }

    pub fn media_metadata_create_url(&self) -> String {
        format!(
            "{}/i/api/1.1/media/metadata/create.json",
            trim_trailing_slash(&self.web_origin)
        )
    }
}
