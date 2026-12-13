//! Toolkit-independent `AuthRecoveryState`, `AuthRecoveryKind`, and `AuthRecoveryAction` model
//! for reusable inline session/challenge recovery banners across browser shell frontends.

use serde::{Deserialize, Serialize};

use crate::cookie::CookieImportSource;

/// Domain-neutral reason why an origin withheld full content or rejected an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthRecoveryKind {
    MissingSession,
    CloudflareChallenge,
    SiteChallenge,
    AccountLocked,
    GuestPartialReplies,
}

/// Domain-neutral user action emitted by an inline `AuthRecoveryBanner` and orchestrated centrally
/// by `ShellCore`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthRecoveryAction {
    OpenBrowser,
    ImportFromBrowser,
    PasteCookies,
    Retry,
    SelectSource(CookieImportSource),
    BrowseCustomSourceDir,
}

/// Toolkit-free descriptor for [`AuthRecoveryKind`] inline recovery banners, carrying the origin
/// domain, external browser target URL, optional context detail, optional User-Agent mismatch
/// warning state, and optional inline status feedback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthRecoveryState {
    pub kind: AuthRecoveryKind,
    pub domain: String,
    pub browser_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default)]
    pub unmatched_user_agent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_feedback: Option<String>,
}

impl AuthRecoveryState {
    pub fn new(
        kind: AuthRecoveryKind,
        domain: impl Into<String>,
        browser_url: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            domain: domain.into(),
            browser_url: browser_url.into(),
            detail: None,
            unmatched_user_agent: false,
            status_feedback: None,
        }
    }

    pub fn missing_session(domain: impl Into<String>, browser_url: impl Into<String>) -> Self {
        Self::new(AuthRecoveryKind::MissingSession, domain, browser_url)
    }

    pub fn cloudflare_challenge(
        domain: impl Into<String>,
        browser_url: impl Into<String>,
    ) -> Self {
        Self::new(AuthRecoveryKind::CloudflareChallenge, domain, browser_url)
    }

    pub fn site_challenge(domain: impl Into<String>, browser_url: impl Into<String>) -> Self {
        Self::new(AuthRecoveryKind::SiteChallenge, domain, browser_url)
    }

    pub fn account_locked(domain: impl Into<String>, browser_url: impl Into<String>) -> Self {
        Self::new(AuthRecoveryKind::AccountLocked, domain, browser_url)
    }

    pub fn guest_partial_replies(
        domain: impl Into<String>,
        browser_url: impl Into<String>,
    ) -> Self {
        Self::new(AuthRecoveryKind::GuestPartialReplies, domain, browser_url)
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        let d = detail.into();
        if !d.trim().is_empty() {
            self.detail = Some(d);
        }
        self
    }

    pub fn with_unmatched_user_agent(mut self, unmatched: bool) -> Self {
        self.unmatched_user_agent = unmatched;
        self
    }

    pub fn with_status_feedback(mut self, feedback: impl Into<String>) -> Self {
        let f = feedback.into();
        let trimmed = f.trim();
        if !trimmed.is_empty() {
            self.status_feedback = Some(trimmed.to_string());
        }
        self
    }

    pub fn set_status_feedback(&mut self, feedback: Option<String>) {
        self.status_feedback = feedback
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty());
    }

    pub fn is_warning_tone(&self) -> bool {
        matches!(
            self.kind,
            AuthRecoveryKind::CloudflareChallenge
                | AuthRecoveryKind::SiteChallenge
                | AuthRecoveryKind::AccountLocked
        )
    }

    pub fn title_icon(&self) -> crate::IconId {
        match self.kind {
            AuthRecoveryKind::MissingSession => crate::IconId::Lock,
            AuthRecoveryKind::CloudflareChallenge | AuthRecoveryKind::SiteChallenge => {
                crate::IconId::ShieldHalved
            }
            AuthRecoveryKind::AccountLocked => crate::IconId::TriangleExclamation,
            AuthRecoveryKind::GuestPartialReplies => crate::IconId::Globe,
        }
    }

    pub fn title(&self) -> String {
        let suffix = if self.domain.trim().is_empty() {
            String::new()
        } else {
            format!(" ({})", self.domain.trim())
        };
        match self.kind {
            AuthRecoveryKind::MissingSession => format!("Session Required{suffix}"),
            AuthRecoveryKind::CloudflareChallenge => {
                format!("Security Verification Required{suffix}")
            }
            AuthRecoveryKind::SiteChallenge => {
                format!("Site Verification Required{suffix}")
            }
            AuthRecoveryKind::AccountLocked => {
                format!("Account Verification Required{suffix}")
            }
            AuthRecoveryKind::GuestPartialReplies => {
                format!("Viewing Guest Preview{suffix}")
            }
        }
    }

    pub fn explanation(&self) -> String {
        if let Some(ref custom) = self.detail {
            return custom.clone();
        }
        let host = if self.domain.trim().is_empty() {
            "this site"
        } else {
            self.domain.trim()
        };
        match self.kind {
            AuthRecoveryKind::MissingSession => format!(
                "Sign in to {host} in your browser, then import your browser cookies or paste from clipboard to view this page."
            ),
            AuthRecoveryKind::CloudflareChallenge => format!(
                "Complete the challenge on {host} in your browser on the same network, then import cookies or paste from clipboard to continue. Automated retries are paused."
            ),
            AuthRecoveryKind::SiteChallenge => format!(
                "Open {host} in your browser on the same network, complete any site verification or proof-of-work prompt and accept Terms of Service if shown, then import cookies or paste from clipboard to continue."
            ),
            AuthRecoveryKind::AccountLocked => format!(
                "Your session was flagged or locked by {host}. Resolve any verification prompt in your browser, then import updated cookies. Automated retries are paused."
            ),
            AuthRecoveryKind::GuestPartialReplies => format!(
                "Only a limited subset of replies is available without an active {host} session. Open in your browser or import cookies to load the full conversation."
            ),
        }
    }

    pub fn unmatched_user_agent_warning(&self) -> &'static str {
        "Unmatched User-Agent: clearance or session cookies are present without a verified matching User-Agent. Re-import from your local browser or via Copy as cURL."
    }

    pub fn open_browser_label(&self) -> &'static str {
        "Open in Browser"
    }

    pub fn import_cookies_label(&self) -> &'static str {
        "Import from Browser"
    }

    pub fn paste_cookies_label(&self) -> &'static str {
        "Paste from Clipboard"
    }

    pub fn retry_label(&self) -> &'static str {
        "Retry"
    }
}
