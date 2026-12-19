use std::path::{Path, PathBuf};
use std::sync::Arc;

use scry_core::{
    AuthRecoveryAction, CookieClass, CookieDomainSpec, CookieImportFormat, CookieImportSource,
    CookieImportSourceOption, CookieStore, DEFAULT_SHELL_USER_AGENT, NetworkProxySettings,
    ProxyMode, ProxyPolicy, format_cookie_expiry, normalize_cookie_domain,
    parse_cookie_import_input, resolve_bare_cookie_name, resolve_domain_key,
};

use crate::cookies::{
    BrowserCookieImportReport, SharedCookieStore, build_cookie_import_source_options,
    current_unix_timestamp, discover_browser_profiles_in_dirs, discover_local_browser_profiles,
    import_cookies_from_browser_dirs, import_cookies_from_source, import_cookies_from_sqlite_file,
    is_sqlite_cookie_file,
};
use crate::plugin::{
    AuthRecoveryRequest, AuthRecoveryResolution, ClipboardReadKind, ClipboardReadRequest,
};
use crate::route::SettingsStatus;
use crate::settings_spec::{
    SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
    SettingsControlSpec, SettingsPathRowData, SettingsSectionSpec, SettingsTone,
};

use super::{
    CookieFileImportPayload, PickerAction, SettingsController, SettingsEvent, SettingsEventInner,
    SettingsIoFuture, SettingsOutcome, SettingsPluginHost, ShellSettingsMessage,
};

/// Scope identifier targeting every enabled plugin that exposes a [`SharedCookieStore`].
pub const ALL_PLUGINS_COOKIE_SCOPE: &str = "__all__";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct PluginProxyDraft {
    pub mode: Option<ProxyMode>,
    pub url: String,
    pub no_proxy: String,
    pub error: Option<String>,
}


#[derive(Debug, Clone, PartialEq, Eq)]
struct PrivacyCookieTargetSummary {
    plugin_id: String,
    plugin_name: String,
    total_cookies: usize,
    has_warning: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PrivacyCookieDomainSummary {
    domain_key: String,
    cookie_count: usize,
    is_cf_challenged: bool,
    has_unverified_clearance_ua: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct PrivacyStoredCookieRow {
    name: String,
    value_preview: String,
    path: String,
    secure: bool,
    host_only: bool,
    class: CookieClass,
    class_overridden: bool,
    expiry_label: String,
    is_expired: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct PrivacyCookiesViewModel {
    use_account_cookies_in_private_tabs: bool,
    default_user_agent_draft: String,
    is_default_user_agent_modified: bool,
    cookie_import_source: CookieImportSource,
    cookie_import_source_options: Vec<CookieImportSourceOption>,
    custom_browser_profile_dir_draft: String,
    import_scope: String,
    import_domain_draft: String,
    import_domain_pills: Vec<String>,
    import_text_draft: String,
    targets: Vec<PrivacyCookieTargetSummary>,
    active_plugin_id: Option<String>,
    active_plugin_name: Option<String>,
    active_plugin_total_cookies: usize,
    domains: Vec<PrivacyCookieDomainSummary>,
    active_domain: Option<String>,
    active_domain_is_cf_challenged: bool,
    active_domain_has_unverified_clearance_ua: bool,
    active_domain_ua_verified: bool,
    active_domain_user_agent_draft: String,
    active_domain_has_custom_ua: bool,
    cookies: Vec<PrivacyStoredCookieRow>,
}


pub(super) fn load_cookie_import_file_sync(
    path: PathBuf,
    domain_specs: &[CookieDomainSpec],
) -> Result<CookieFileImportPayload, String> {
    if is_sqlite_cookie_file(&path) {
        let report = import_cookies_from_sqlite_file(&path, domain_specs);
        Ok(CookieFileImportPayload::BrowserDb { path, report })
    } else {
        std::fs::read_to_string(&path)
            .map(|content| CookieFileImportPayload::Text {
                path: path.clone(),
                content,
            })
            .map_err(|e| format!("Failed to read cookie file {}: {e}", path.display()))
    }
}

pub(super) fn load_browser_cookies_sync(
    source: CookieImportSource,
    explicit_dirs: Option<Vec<PathBuf>>,
    sandbox_dirs: Vec<PathBuf>,
    domain_specs: &[CookieDomainSpec],
    is_sandboxed: bool,
) -> BrowserCookieImportReport {
    match explicit_dirs {
        Some(dirs) => import_cookies_from_browser_dirs(&dirs, domain_specs),
        None => {
            let staged = (!sandbox_dirs.is_empty()).then_some(sandbox_dirs.as_slice());
            import_cookies_from_source(&source, domain_specs, is_sandboxed, staged)
        }
    }
}


impl SettingsController {
    // --- Session & Privacy: HTTP User-Agent, Private Policy, Cookie Import & Inspector ---

    /// Configures deterministic sandbox browser profile directories used when
    /// [`ShellSettingsMessage::ImportCookiesFromLocalBrowser`] runs inside a sandboxed profile.
    pub fn set_sandbox_browser_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.sandbox_browser_dirs = dirs;
    }

    pub fn sandbox_browser_dirs(&self) -> &[PathBuf] {
        &self.sandbox_browser_dirs
    }

    /// Configures deterministic `$PATH` directories used when resolving browser executables inside
    /// a sandboxed test profile.
    pub fn set_sandbox_path_dirs(&mut self, dirs: Option<Vec<PathBuf>>) {
        self.sandbox_path_dirs = dirs;
    }

    /// Configures an explicit probe URL for [`ShellSettingsMessage::TestGlobalProxy`] in
    /// sandboxed/loopback tests so connectivity checks never touch the public internet.
    pub fn set_sandbox_proxy_probe_url(&mut self, url: Option<String>) {
        self.sandbox_proxy_probe_url = url;
    }

    pub fn global_proxy_error(&self) -> Option<&str> {
        self.global_proxy_error.as_deref()
    }

    pub fn proxy_test_status(&self) -> Option<(SettingsTone, &str)> {
        self.proxy_test_status
            .as_ref()
            .map(|(tone, msg)| (*tone, msg.as_str()))
    }

    fn apply_global_proxy_draft(&mut self, host: &mut impl SettingsPluginHost) {
        self.proxy_test_status = None;
        match self.global_proxy_mode_draft {
            ProxyMode::System => {
                self.global_proxy_error = None;
                self.settings.network_proxy.global = ProxyPolicy::system();
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
            }
            ProxyMode::Direct => {
                self.global_proxy_error = None;
                self.settings.network_proxy.global = ProxyPolicy::direct();
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
            }
            ProxyMode::Manual => {
                let candidate = ProxyPolicy::manual(
                    &self.global_proxy_url_draft,
                    &self.global_proxy_no_proxy_draft,
                );
                match candidate.validate() {
                    Ok(()) => {
                        self.global_proxy_error = None;
                        self.settings.network_proxy.global = candidate;
                        self.persist_shell_settings();
                        host.sync_shell_settings(&self.settings);
                    }
                    Err(err) => {
                        self.global_proxy_error = Some(err);
                    }
                }
            }
        }
    }

    fn effective_plugin_proxy_draft(&self, plugin_id: &str) -> PluginProxyDraft {
        if let Some(draft) = self.plugin_proxy_drafts.get(plugin_id) {
            draft.clone()
        } else if let Some(saved) = self.settings.network_proxy.plugin_overrides.get(plugin_id) {
            PluginProxyDraft {
                mode: Some(saved.mode),
                url: saved.url.clone(),
                no_proxy: saved.no_proxy.clone(),
                error: None,
            }
        } else {
            PluginProxyDraft::default()
        }
    }

    fn apply_plugin_proxy_draft(
        &mut self,
        plugin_id: &str,
        host: &mut impl SettingsPluginHost,
    ) {
        let Some(draft) = self.plugin_proxy_drafts.get_mut(plugin_id) else {
            return;
        };
        match draft.mode {
            None => {
                draft.error = None;
                self.settings
                    .network_proxy
                    .set_plugin_override(plugin_id, None);
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
            }
            Some(ProxyMode::System) => {
                draft.error = None;
                self.settings
                    .network_proxy
                    .set_plugin_override(plugin_id, Some(ProxyPolicy::system()));
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
            }
            Some(ProxyMode::Direct) => {
                draft.error = None;
                self.settings
                    .network_proxy
                    .set_plugin_override(plugin_id, Some(ProxyPolicy::direct()));
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
            }
            Some(ProxyMode::Manual) => {
                let candidate = ProxyPolicy::manual(&draft.url, &draft.no_proxy);
                match candidate.validate() {
                    Ok(()) => {
                        draft.error = None;
                        self.settings
                            .network_proxy
                            .set_plugin_override(plugin_id, Some(candidate));
                        self.persist_shell_settings();
                        host.sync_shell_settings(&self.settings);
                    }
                    Err(err) => {
                        draft.error = Some(err);
                    }
                }
            }
        }
    }

    fn start_global_proxy_connectivity_test(
        &mut self,
        host: &impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let policy = if let Some(cli) = host.cli_proxy_override() {
            cli.clone()
        } else if self.global_proxy_mode_draft == ProxyMode::Manual {
            let candidate = ProxyPolicy::manual(
                &self.global_proxy_url_draft,
                &self.global_proxy_no_proxy_draft,
            );
            if let Err(err) = candidate.validate() {
                self.global_proxy_error = Some(err.clone());
                self.proxy_test_status = Some((SettingsTone::Danger, err));
                return SettingsOutcome::none();
            }
            candidate
        } else {
            self.settings.network_proxy.global.clone()
        };

        self.proxy_test_in_flight = true;
        self.proxy_test_status = Some((
            SettingsTone::Info,
            format!(
                "Testing proxy connectivity via {}…",
                policy.redacted_display()
            ),
        ));
        let probe_url = self.sandbox_proxy_probe_url.clone();
        SettingsOutcome::none().with_async_task(Box::pin(async move {
            let timeout = std::time::Duration::from_secs(10);
            let res = match probe_url {
                Some(url) => crate::http::test_proxy_connectivity_url(&policy, &url, timeout).await,
                None => crate::http::test_proxy_connectivity(&policy, timeout).await,
            };
            SettingsEvent(SettingsEventInner::ProxyTestCompleted(res))
        }))
    }

    pub(super) fn finish_proxy_connectivity_test(&mut self, result: Result<String, String>) {
        self.proxy_test_in_flight = false;
        match result {
            Ok(msg) => {
                self.proxy_test_status = Some((SettingsTone::Success, msg));
            }
            Err(err) => {
                self.proxy_test_status = Some((SettingsTone::Danger, err));
            }
        }
    }

    pub fn cookie_import_source(&self) -> &CookieImportSource {
        &self.settings.cookie_import_source
    }

    pub fn available_cookie_import_sources(&self) -> Vec<CookieImportSourceOption> {
        let detected = if !self.sandbox_browser_dirs.is_empty() || self.profile.is_sandboxed {
            discover_browser_profiles_in_dirs(&self.sandbox_browser_dirs)
        } else {
            discover_local_browser_profiles(false)
        };
        build_cookie_import_source_options(&detected, &self.settings.cookie_import_source)
    }

    pub fn sync_cookie_import_sources_to_host<H: SettingsPluginHost + ?Sized>(&self, host: &H) {
        let options = self.available_cookie_import_sources();
        for pid in host.registered_ids() {
            if let Some(store) = host.plugin_cookie_store(pid) {
                store.set_cookie_import_source(self.settings.cookie_import_source.clone());
                store.set_available_import_sources(options.clone());
            }
        }
    }

    pub(super) fn set_cookie_import_source(
        &mut self,
        source: CookieImportSource,
        host: &mut impl SettingsPluginHost,
    ) {
        if let CookieImportSource::CustomDir(ref p) = source {
            self.custom_browser_profile_dir_draft = p.to_string_lossy().into_owned();
        }
        self.settings.cookie_import_source = source;
        self.settings = self.settings.clone().normalized();
        self.persist_shell_settings();
        host.sync_shell_settings(&self.settings);
        self.sync_cookie_import_sources_to_host(host);
    }

    pub fn set_use_account_cookies_in_private_tabs(&mut self, enabled: bool) {
        self.settings.use_account_cookies_in_private_tabs = enabled;
        self.persist_shell_settings();
    }

    pub fn set_default_user_agent(&mut self, user_agent: impl Into<String>) {
        let raw = user_agent.into();
        let sanitized: String = raw.chars().filter(|&c| c != '\r' && c != '\n').collect();
        self.default_user_agent_draft = sanitized.clone();
        let trimmed = sanitized.trim();
        if !trimmed.is_empty() {
            self.settings.default_user_agent = trimmed.to_string();
            self.persist_shell_settings();
        }
    }


    fn select_cookie_import_scope(&mut self, scope: impl Into<String>) {
        let s = scope.into();
        let trimmed = s.trim();
        if trimmed.is_empty() {
            self.cookie_import_scope = ALL_PLUGINS_COOKIE_SCOPE.to_string();
        } else {
            self.cookie_import_scope = trimmed.to_string();
            if trimmed != ALL_PLUGINS_COOKIE_SCOPE {
                self.cookie_inspector_plugin_id = Some(trimmed.to_string());
            }
        }
    }

    fn effective_plugin_specs(
        store: &SharedCookieStore,
        declared: &[CookieDomainSpec],
    ) -> Vec<CookieDomainSpec> {
        if !declared.is_empty() {
            if store.domain_specs() != declared {
                store.set_domain_specs(declared.to_vec());
            }
            declared.to_vec()
        } else {
            store.domain_specs()
        }
    }

    fn collect_scope_domain_specs<H: SettingsPluginHost + ?Sized>(
        &self,
        scope: &str,
        host: &H,
    ) -> Vec<CookieDomainSpec> {
        let mut out: Vec<CookieDomainSpec> = Vec::new();
        if scope == ALL_PLUGINS_COOKIE_SCOPE {
            for target in
                host.enabled_plugin_cookie_targets(&self.settings, self.profile.is_standalone)
            {
                for spec in Self::effective_plugin_specs(&target.store, &target.domains) {
                    if !out.contains(&spec) {
                        out.push(spec);
                    }
                }
            }
        } else if let Some(store) = host.plugin_cookie_store(scope) {
            let declared = host.plugin_cookie_domains(scope);
            for spec in Self::effective_plugin_specs(&store, &declared) {
                if !out.contains(&spec) {
                    out.push(spec);
                }
            }
            let custom_dom = normalize_cookie_domain(&self.cookie_import_domain_draft);
            if !custom_dom.is_empty() && !out.iter().any(|s| s.matches_host(&custom_dom)) {
                out.push(CookieDomainSpec::new(custom_dom));
            }
        }
        out
    }

    pub(super) fn start_cookie_file_import(
        &mut self,
        path: PathBuf,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let scope = self.cookie_import_scope.clone();
        let fallback_domain = (!self.cookie_import_domain_draft.trim().is_empty())
            .then(|| self.cookie_import_domain_draft.trim().to_string());
        let specs = self.collect_scope_domain_specs(&scope, host);
        match self.io.load_cookie_import_file(path, specs) {
            SettingsIoFuture::Immediate(Ok(CookieFileImportPayload::Text { path, content })) => {
                self.apply_raw_cookie_text_for_scope_with_source(
                    &scope,
                    fallback_domain.as_deref(),
                    &content,
                    Some(&path),
                    host,
                )
            }
            SettingsIoFuture::Immediate(Ok(CookieFileImportPayload::BrowserDb { path, report })) => {
                self.apply_browser_report_for_scope(&scope, report, Some(&path), host)
            }
            SettingsIoFuture::Immediate(Err(err)) => {
                self.status = Some(SettingsStatus::Error(err));
                SettingsOutcome::none()
            }
            SettingsIoFuture::Async(fut) => {
                SettingsOutcome::none().with_async_task(Box::pin(async move {
                    SettingsEvent(SettingsEventInner::CookieFileLoaded {
                        scope,
                        fallback_domain,
                        result: fut.await.map(Box::new),
                    })
                }))
            }
        }
    }

    fn start_browser_cookie_import(
        &mut self,
        custom_dirs: Option<Vec<PathBuf>>,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let scope = self.cookie_import_scope.clone();
        let specs = self.collect_scope_domain_specs(&scope, host);
        if specs.is_empty() {
            self.status = Some(SettingsStatus::Error(
                "No enabled plugin cookie domains are configured to import.".to_string(),
            ));
            return SettingsOutcome::none();
        }
        match self.io.load_browser_cookies(
            self.settings.cookie_import_source.clone(),
            custom_dirs,
            self.sandbox_browser_dirs.clone(),
            specs,
            self.profile.is_sandboxed,
        ) {
            SettingsIoFuture::Immediate(Ok(report)) => {
                self.apply_browser_report_for_scope(&scope, report, None, host)
            }
            SettingsIoFuture::Immediate(Err(err)) => {
                self.status = Some(SettingsStatus::Error(err));
                SettingsOutcome::none()
            }
            SettingsIoFuture::Async(fut) => {
                SettingsOutcome::none().with_async_task(Box::pin(async move {
                    let report = match fut.await {
                        Ok(r) => r,
                        Err(e) => BrowserCookieImportReport {
                            diagnostics: vec![e],
                            ..BrowserCookieImportReport::default()
                        },
                    };
                    SettingsEvent(SettingsEventInner::BrowserCookiesLoaded { scope, report })
                }))
            }
        }
    }

    fn parse_batch_with_store_json_fallback(
        raw: &str,
        fallback_domain: Option<&str>,
        specs: &[CookieDomainSpec],
    ) -> scry_core::CookieImportBatch {
        let bare_name = resolve_bare_cookie_name(fallback_domain, specs);
        let mut parsed = parse_cookie_import_input(raw, fallback_domain, bare_name, specs);
        if parsed.entries.is_empty()
            && parsed.user_agents.is_empty()
            && parsed.metadata.is_empty()
            && raw.trim().starts_with('{')
            && let Ok(loaded) = CookieStore::load_from_json(raw, specs)
        {
            for (dkey, jar) in loaded.origins {
                if let Some(ua) = jar.user_agent {
                    parsed.user_agents.insert(dkey.clone(), ua);
                    if jar.ua_verified && !parsed.verified_ua_domains.contains(&dkey) {
                        parsed.verified_ua_domains.push(dkey.clone());
                    }
                }
                for (_, cookie) in jar.cookies {
                    parsed.entries.push(scry_core::ImportedCookieEntry {
                        domain_key: dkey.clone(),
                        cookie,
                    });
                }
            }
            parsed.metadata = loaded.metadata;
        }
        parsed
    }

    pub(super) fn apply_raw_cookie_text_for_scope(
        &mut self,
        scope: &str,
        fallback_domain: Option<&str>,
        raw: &str,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        self.apply_raw_cookie_text_for_scope_with_source(scope, fallback_domain, raw, None, host)
    }

    pub(super) fn apply_raw_cookie_text_for_scope_with_source(
        &mut self,
        scope: &str,
        fallback_domain: Option<&str>,
        raw: &str,
        source_path: Option<&Path>,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let src_suffix = source_path
            .map(|p| format!(" from {}", p.display()))
            .unwrap_or_default();

        if scope == ALL_PLUGINS_COOKIE_SCOPE {
            let targets =
                host.enabled_plugin_cookie_targets(&self.settings, self.profile.is_standalone);
            if targets.is_empty() {
                self.status = Some(SettingsStatus::Error(
                    "No enabled plugins use cookie storage.".to_string(),
                ));
                return SettingsOutcome::none();
            }

            let mut total_applied = 0usize;
            let mut plugin_hits = 0usize;
            let mut first_hit: Option<(String, Option<String>)> = None;
            let mut warnings: Vec<String> = Vec::new();
            let mut resolutions: Vec<(String, AuthRecoveryResolution)> = Vec::new();

            for target in targets {
                let eff_specs = Self::effective_plugin_specs(&target.store, &target.domains);
                let parsed =
                    Self::parse_batch_with_store_json_fallback(raw, fallback_domain, &eff_specs);
                for w in &parsed.warnings {
                    if !warnings.contains(w) {
                        warnings.push(w.clone());
                    }
                }
                let filtered = parsed.filtered_to_specs(&eff_specs);
                let count = target.store.apply_import_batch(&filtered);
                let ua_count = filtered.user_agents.len();
                if count > 0 || ua_count > 0 {
                    for dom in filtered.user_agents.keys() {
                        self.domain_user_agent_drafts
                            .remove(&(target.plugin_id.clone(), dom.clone()));
                    }
                    target.store.save_nonblocking(self.profile.is_sandboxed);
                    host.notify_plugin_cookies_updated(&target.plugin_id);
                    let applied = count.max(usize::from(ua_count > 0));
                    resolutions.push((
                        target.plugin_id.clone(),
                        AuthRecoveryResolution {
                            tab_id: None,
                            sub_key: None,
                            is_private: false,
                            is_manual_retry: false,
                            imported_count: applied,
                            status_feedback: None,
                        },
                    ));
                    if first_hit.is_none() {
                        let first_dom = filtered
                            .entries
                            .first()
                            .map(|e| resolve_domain_key(&e.cookie.domain, &eff_specs))
                            .or_else(|| filtered.user_agents.keys().next().cloned());
                        first_hit = Some((target.plugin_id.clone(), first_dom));
                    }
                    total_applied = total_applied.saturating_add(applied);
                    plugin_hits = plugin_hits.saturating_add(1);
                }
            }

            let mut out = SettingsOutcome::none();
            if total_applied > 0 {
                if let Some((hit_pid, hit_dom)) = first_hit
                    && self.cookie_inspector_plugin_id.is_none()
                {
                    self.cookie_inspector_plugin_id = Some(hit_pid);
                    if let Some(d) = hit_dom {
                        self.cookie_inspector_domain = Some(d);
                    }
                }
                self.status = Some(SettingsStatus::Success(format!(
                    "Imported {total_applied} cookie update(s) across {plugin_hits} plugin(s){src_suffix}."
                )));
                out.auth_recovery_resolutions = resolutions;
            } else if let Some(first_warn) = warnings.first() {
                self.status = Some(SettingsStatus::Error(first_warn.clone()));
            } else {
                self.status = Some(SettingsStatus::Error(format!(
                    "No cookies matched any enabled plugin's declared domains{src_suffix}."
                )));
            }
            return out;
        }

        // Single-plugin target scope
        let Some(store) = host.plugin_cookie_store(scope) else {
            self.status = Some(SettingsStatus::Error(format!(
                "Plugin '{scope}' does not expose a CookieStore."
            )));
            return SettingsOutcome::none();
        };
        let declared = host.plugin_cookie_domains(scope);
        let eff_specs = Self::effective_plugin_specs(&store, &declared);
        let mut parse_specs = eff_specs.clone();
        if let Some(fb) = fallback_domain {
            let norm_fb = normalize_cookie_domain(fb);
            if !norm_fb.is_empty() && !parse_specs.iter().any(|s| s.matches_host(&norm_fb)) {
                parse_specs.push(CookieDomainSpec::new(norm_fb));
            }
        }
        let default_fb = fallback_domain
            .map(str::to_string)
            .or_else(|| {
                (self.cookie_inspector_plugin_id.as_deref() == Some(scope))
                    .then(|| self.cookie_inspector_domain.clone())
                    .flatten()
            })
            .or_else(|| eff_specs.first().map(|s| s.primary_domain.clone()));

        let parsed =
            Self::parse_batch_with_store_json_fallback(raw, default_fb.as_deref(), &parse_specs);
        let batch = if matches!(
            parsed.format,
            Some(CookieImportFormat::NetscapeCookiesTxt | CookieImportFormat::CookieEditorJson)
        ) && !parse_specs.is_empty()
        {
            parsed.filtered_to_specs(&parse_specs)
        } else {
            parsed.clone()
        };

        let mut out = SettingsOutcome::none();
        let count = store.apply_import_batch(&batch);
        let ua_count = batch.user_agents.len();
        if count > 0 || ua_count > 0 {
            for dom in batch.user_agents.keys() {
                self.domain_user_agent_drafts
                    .remove(&(scope.to_string(), dom.clone()));
            }
            store.save_nonblocking(self.profile.is_sandboxed);
            host.notify_plugin_cookies_updated(scope);
            self.cookie_inspector_plugin_id = Some(scope.to_string());
            if let Some(first_dom) = batch
                .entries
                .first()
                .map(|e| resolve_domain_key(&e.cookie.domain, &parse_specs))
                .or_else(|| batch.user_agents.keys().next().cloned())
            {
                self.cookie_inspector_domain = Some(first_dom);
            }
            let reported = count.max(usize::from(ua_count > 0));
            self.status = Some(SettingsStatus::Success(format!(
                "Imported {reported} cookie update(s) into {scope}{src_suffix}."
            )));
            out.auth_recovery_resolutions.push((
                scope.to_string(),
                AuthRecoveryResolution {
                    tab_id: None,
                    sub_key: None,
                    is_private: false,
                    is_manual_retry: false,
                    imported_count: reported,
                    status_feedback: None,
                },
            ));
        } else if let Some(first_warn) = parsed.warnings.first() {
            self.status = Some(SettingsStatus::Error(first_warn.clone()));
        } else {
            self.status = Some(SettingsStatus::Error(format!(
                "No matching cookies found for {scope}{src_suffix}."
            )));
        }
        out
    }

    pub(super) fn apply_browser_report_for_scope(
        &mut self,
        scope: &str,
        report: BrowserCookieImportReport,
        source_path: Option<&Path>,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let src_label = if let Some(p) = source_path {
            format!("from {}", p.display())
        } else if !report.scanned_profiles.is_empty() {
            format!("from {} browser profile(s)", report.scanned_profiles.len())
        } else {
            "from local browser profiles".to_string()
        };

        if scope == ALL_PLUGINS_COOKIE_SCOPE {
            let targets =
                host.enabled_plugin_cookie_targets(&self.settings, self.profile.is_standalone);
            let mut total_applied = 0usize;
            let mut plugin_hits = 0usize;
            let mut first_hit: Option<(String, Option<String>)> = None;
            let mut resolutions: Vec<(String, AuthRecoveryResolution)> = Vec::new();

            for target in targets {
                let eff_specs = Self::effective_plugin_specs(&target.store, &target.domains);
                let filtered = report.batch.filtered_to_specs(&eff_specs);
                let count = target.store.apply_import_batch(&filtered);
                if count > 0 {
                    for dom in filtered.user_agents.keys() {
                        self.domain_user_agent_drafts
                            .remove(&(target.plugin_id.clone(), dom.clone()));
                    }
                    target.store.save_nonblocking(self.profile.is_sandboxed);
                    host.notify_plugin_cookies_updated(&target.plugin_id);
                    resolutions.push((
                        target.plugin_id.clone(),
                        AuthRecoveryResolution {
                            tab_id: None,
                            sub_key: None,
                            is_private: false,
                            is_manual_retry: false,
                            imported_count: count,
                            status_feedback: None,
                        },
                    ));
                    if first_hit.is_none() {
                        let first_dom = filtered
                            .entries
                            .first()
                            .map(|e| resolve_domain_key(&e.cookie.domain, &eff_specs))
                            .or_else(|| filtered.user_agents.keys().next().cloned());
                        first_hit = Some((target.plugin_id.clone(), first_dom));
                    }
                    total_applied = total_applied.saturating_add(count);
                    plugin_hits = plugin_hits.saturating_add(1);
                }
            }

            let mut out = SettingsOutcome::none();
            if total_applied > 0 {
                if let Some((hit_pid, hit_dom)) = first_hit
                    && self.cookie_inspector_plugin_id.is_none()
                {
                    self.cookie_inspector_plugin_id = Some(hit_pid);
                    if let Some(d) = hit_dom {
                        self.cookie_inspector_domain = Some(d);
                    }
                }
                self.status = Some(SettingsStatus::Success(format!(
                    "Imported {total_applied} cookie update(s) across {plugin_hits} plugin(s) {src_label}."
                )));
                out.auth_recovery_resolutions = resolutions;
            } else if let Some(diag) = report.diagnostics.first() {
                self.status = Some(SettingsStatus::Error(diag.clone()));
            } else {
                self.status = Some(SettingsStatus::Error(format!(
                    "No matching cookies found {src_label}."
                )));
            }
            return out;
        }

        let Some(store) = host.plugin_cookie_store(scope) else {
            self.status = Some(SettingsStatus::Error(format!(
                "Plugin '{scope}' does not expose a CookieStore."
            )));
            return SettingsOutcome::none();
        };
        let declared = host.plugin_cookie_domains(scope);
        let mut filter_specs = Self::effective_plugin_specs(&store, &declared);
        let custom_dom = normalize_cookie_domain(&self.cookie_import_domain_draft);
        if !custom_dom.is_empty() && !filter_specs.iter().any(|s| s.matches_host(&custom_dom)) {
            filter_specs.push(CookieDomainSpec::new(custom_dom));
        }
        let filtered = report.batch.filtered_to_specs(&filter_specs);
        let mut out = SettingsOutcome::none();
        let count = store.apply_import_batch(&filtered);
        if count > 0 {
            for dom in filtered.user_agents.keys() {
                self.domain_user_agent_drafts
                    .remove(&(scope.to_string(), dom.clone()));
            }
            store.save_nonblocking(self.profile.is_sandboxed);
            host.notify_plugin_cookies_updated(scope);
            self.cookie_inspector_plugin_id = Some(scope.to_string());
            if let Some(first_dom) = filtered
                .entries
                .first()
                .map(|e| resolve_domain_key(&e.cookie.domain, &filter_specs))
                .or_else(|| filtered.user_agents.keys().next().cloned())
            {
                self.cookie_inspector_domain = Some(first_dom);
            }
            self.status = Some(SettingsStatus::Success(format!(
                "Imported {count} cookie update(s) into {scope} {src_label}."
            )));
            out.auth_recovery_resolutions.push((
                scope.to_string(),
                AuthRecoveryResolution {
                    tab_id: None,
                    sub_key: None,
                    is_private: false,
                    is_manual_retry: false,
                    imported_count: count,
                    status_feedback: None,
                },
            ));
        } else if let Some(diag) = report.diagnostics.first() {
            self.status = Some(SettingsStatus::Error(diag.clone()));
        } else {
            self.status = Some(SettingsStatus::Error(format!(
                "No matching cookies found for {scope} {src_label}."
            )));
        }
        out
    }

    /// Executes an inline [`AuthRecoveryRequest`] for `plugin_id` centrally through
    /// [`SettingsController`], returning any async/clipboard/picker tasks or ready
    /// [`AuthRecoveryResolution`]s.
    pub fn handle_auth_recovery_request(
        &mut self,
        plugin_id: &str,
        req: AuthRecoveryRequest,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        match req.action.clone() {
            AuthRecoveryAction::OpenBrowser => {
                self.launch_auth_recovery_url(&req.browser_url);
                SettingsOutcome::none()
            }
            AuthRecoveryAction::SelectSource(source) => {
                self.set_cookie_import_source(source, host);
                SettingsOutcome::none()
            }
            AuthRecoveryAction::BrowseCustomSourceDir => {
                self.handle_ui_message(ShellSettingsMessage::BrowseCustomBrowserProfileDir, false, host)
            }
            AuthRecoveryAction::Retry => {
                let mut out = SettingsOutcome::none();
                out.auth_recovery_resolutions.push((
                    plugin_id.to_string(),
                    AuthRecoveryResolution {
                        tab_id: req.tab_id,
                        sub_key: req.sub_key,
                        is_private: req.is_private,
                        is_manual_retry: true,
                        imported_count: 0,
                        status_feedback: None,
                    },
                ));
                out
            }
            AuthRecoveryAction::PasteCookies => {
                let pid = plugin_id.to_string();
                SettingsOutcome::none().with_clipboard_read(ClipboardReadRequest::new(
                    ClipboardReadKind::Text,
                    move |data| {
                        SettingsEvent(SettingsEventInner::AuthRecoveryClipboardRead(Box::new((
                            pid.clone(),
                            req.clone(),
                            data.text,
                        ))))
                    },
                ))
            }
            AuthRecoveryAction::ImportFromBrowser => {
                let Some(store) = host.plugin_cookie_store(plugin_id) else {
                    return SettingsOutcome::none();
                };
                let declared = host.plugin_cookie_domains(plugin_id);
                let mut specs = Self::effective_plugin_specs(&store, &declared);
                let norm_dom = normalize_cookie_domain(&req.domain);
                if !norm_dom.is_empty() && !specs.iter().any(|s| s.matches_host(&norm_dom)) {
                    specs.push(CookieDomainSpec::new(norm_dom));
                }
                let staged_dirs = if !self.sandbox_browser_dirs.is_empty() {
                    self.sandbox_browser_dirs.clone()
                } else {
                    req.sandbox_browser_dirs.clone()
                };
                let pid = plugin_id.to_string();
                let req_clone = req.clone();
                match self.io.load_browser_cookies(
                    self.settings.cookie_import_source.clone(),
                    None,
                    staged_dirs,
                    specs,
                    self.profile.is_sandboxed,
                ) {
                    SettingsIoFuture::Immediate(Ok(report)) => {
                        self.finish_auth_recovery_browser_import(&pid, req_clone, report, host)
                    }
                    SettingsIoFuture::Immediate(Err(err)) => {
                        let mut out = SettingsOutcome::none();
                        out.auth_recovery_resolutions.push((
                            pid,
                            AuthRecoveryResolution {
                                tab_id: req.tab_id,
                                sub_key: req.sub_key,
                                is_private: req.is_private,
                                is_manual_retry: false,
                                imported_count: 0,
                                status_feedback: Some(err),
                            },
                        ));
                        out
                    }
                    SettingsIoFuture::Async(fut) => {
                        SettingsOutcome::none().with_async_task(Box::pin(async move {
                            let report = match fut.await {
                                Ok(r) => r,
                                Err(e) => BrowserCookieImportReport {
                                    diagnostics: vec![e],
                                    ..BrowserCookieImportReport::default()
                                },
                            };
                            SettingsEvent(SettingsEventInner::AuthRecoveryBrowserCookiesLoaded(
                                Box::new((pid, req_clone, report)),
                            ))
                        }))
                    }
                }
            }
        }
    }

    pub(super) fn finish_auth_recovery_browser_import(
        &mut self,
        plugin_id: &str,
        req: AuthRecoveryRequest,
        report: BrowserCookieImportReport,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let mut out = SettingsOutcome::none();
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return out;
        };
        let declared = host.plugin_cookie_domains(plugin_id);
        let mut filter_specs = Self::effective_plugin_specs(&store, &declared);
        let norm_dom = normalize_cookie_domain(&req.domain);
        if !norm_dom.is_empty() && !filter_specs.iter().any(|s| s.matches_host(&norm_dom)) {
            filter_specs.push(CookieDomainSpec::new(norm_dom.clone()));
        }
        let filtered = report.batch.filtered_to_specs(&filter_specs);
        let count = store.apply_import_batch_with_privacy(&filtered, req.is_private);
        if count > 0 {
            if !req.is_private {
                for dom in filtered.user_agents.keys() {
                    self.domain_user_agent_drafts
                        .remove(&(plugin_id.to_string(), dom.clone()));
                }
                store.save_nonblocking(self.profile.is_sandboxed);
            }
            host.notify_plugin_cookies_updated(plugin_id);
        }
        let src_label = self.settings.cookie_import_source.display_label();
        let target_label = if norm_dom.is_empty() {
            plugin_id
        } else {
            norm_dom.as_str()
        };
        let feedback = if count > 0 {
            None
        } else if let Some(diag) = report.diagnostics.first() {
            Some(diag.clone())
        } else {
            Some(format!(
                "No matching cookies found in {src_label} for {target_label}."
            ))
        };
        out.auth_recovery_resolutions.push((
            plugin_id.to_string(),
            AuthRecoveryResolution {
                tab_id: req.tab_id,
                sub_key: req.sub_key,
                is_private: req.is_private,
                is_manual_retry: false,
                imported_count: count,
                status_feedback: feedback,
            },
        ));
        out
    }

    pub(super) fn finish_auth_recovery_clipboard_read(
        &mut self,
        plugin_id: &str,
        req: AuthRecoveryRequest,
        text: Option<String>,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let mut out = SettingsOutcome::none();
        let Some(raw) = text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
            out.auth_recovery_resolutions.push((
                plugin_id.to_string(),
                AuthRecoveryResolution {
                    tab_id: req.tab_id,
                    sub_key: req.sub_key,
                    is_private: req.is_private,
                    is_manual_retry: false,
                    imported_count: 0,
                    status_feedback: Some(
                        "Clipboard does not contain cookies, HTTP headers, or a Copy as cURL command."
                            .to_string(),
                    ),
                },
            ));
            return out;
        };
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return out;
        };
        let declared = host.plugin_cookie_domains(plugin_id);
        let eff_specs = Self::effective_plugin_specs(&store, &declared);
        let mut parse_specs = eff_specs.clone();
        let norm_dom = normalize_cookie_domain(&req.domain);
        if !norm_dom.is_empty() && !parse_specs.iter().any(|s| s.matches_host(&norm_dom)) {
            parse_specs.push(CookieDomainSpec::new(norm_dom.clone()));
        }
        let fallback_dom = (!norm_dom.is_empty())
            .then_some(norm_dom.as_str())
            .or_else(|| eff_specs.first().map(|s| s.primary_domain.as_str()));
        let parsed = Self::parse_batch_with_store_json_fallback(&raw, fallback_dom, &parse_specs);
        let filtered = if !parse_specs.is_empty() {
            parsed.filtered_to_specs(&parse_specs)
        } else {
            parsed.clone()
        };
        let count = store.apply_import_batch_with_privacy(&filtered, req.is_private);
        let ua_count = filtered.user_agents.len();
        let applied = count.max(usize::from(ua_count > 0));
        if applied > 0 {
            if !req.is_private {
                for dom in filtered.user_agents.keys() {
                    self.domain_user_agent_drafts
                        .remove(&(plugin_id.to_string(), dom.clone()));
                }
                store.save_nonblocking(self.profile.is_sandboxed);
            }
            host.notify_plugin_cookies_updated(plugin_id);
        }
        let target_label = fallback_dom.unwrap_or(plugin_id);
        let feedback = if applied > 0 {
            None
        } else if let Some(first_warn) = parsed.warnings.first() {
            Some(first_warn.clone())
        } else {
            Some(format!(
                "No matching cookies found in clipboard for {target_label}."
            ))
        };
        out.auth_recovery_resolutions.push((
            plugin_id.to_string(),
            AuthRecoveryResolution {
                tab_id: req.tab_id,
                sub_key: req.sub_key,
                is_private: req.is_private,
                is_manual_retry: false,
                imported_count: applied,
                status_feedback: feedback,
            },
        ));
        out
    }

    pub fn set_cookie_domain_user_agent(
        &mut self,
        plugin_id: &str,
        domain_key: &str,
        user_agent: impl Into<String>,
        host: &mut impl SettingsPluginHost,
    ) {
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return;
        };
        let specs = Self::effective_plugin_specs(&store, &host.plugin_cookie_domains(plugin_id));
        let norm_dom = resolve_domain_key(domain_key, &specs);
        if norm_dom.is_empty() {
            return;
        }
        let raw = user_agent.into();
        let sanitized: String = raw.chars().filter(|&c| c != '\r' && c != '\n').collect();
        self.domain_user_agent_drafts
            .insert((plugin_id.to_string(), norm_dom.clone()), sanitized.clone());
        let trimmed = sanitized.trim();
        let opt_ua = (!trimmed.is_empty()).then(|| trimmed.to_string());
        store.write(|s| s.set_domain_user_agent(&norm_dom, opt_ua));
        store.save_nonblocking(self.profile.is_sandboxed);
        host.notify_plugin_cookies_updated(plugin_id);
    }


    fn privacy_cookies_view_model<H: SettingsPluginHost + ?Sized>(
        &self,
        host: &H,
    ) -> PrivacyCookiesViewModel {
        let now_unix = current_unix_timestamp();
        let raw_targets =
            host.enabled_plugin_cookie_targets(&self.settings, self.profile.is_standalone);

        let mut targets: Vec<PrivacyCookieTargetSummary> = Vec::with_capacity(raw_targets.len());
        let mut import_domain_pills: Vec<String> = Vec::new();

        for target in &raw_targets {
            let eff_specs = Self::effective_plugin_specs(&target.store, &target.domains);
            let snap = target.store.snapshot();
            let challenged = target.store.cf_challenged_domains();
            let total_cookies: usize = snap.origins.values().map(|j| j.cookies.len()).sum();
            let has_warning = !challenged.is_empty()
                || snap
                    .origins
                    .keys()
                    .any(|dk| snap.has_unverified_clearance_ua(dk));

            targets.push(PrivacyCookieTargetSummary {
                plugin_id: target.plugin_id.clone(),
                plugin_name: target.plugin_name.clone(),
                total_cookies,
                has_warning,
            });

            if self.cookie_import_scope == ALL_PLUGINS_COOKIE_SCOPE
                || self.cookie_import_scope == target.plugin_id
            {
                for spec in &eff_specs {
                    let dom = normalize_cookie_domain(&spec.primary_domain);
                    if !dom.is_empty() && !import_domain_pills.contains(&dom) {
                        import_domain_pills.push(dom);
                    }
                }
                for dom in snap.origins.keys() {
                    if !dom.is_empty() && !import_domain_pills.contains(dom) {
                        import_domain_pills.push(dom.clone());
                    }
                }
            }
        }

        let eff_import_scope = if self.cookie_import_scope == ALL_PLUGINS_COOKIE_SCOPE
            || raw_targets
                .iter()
                .any(|t| t.plugin_id == self.cookie_import_scope)
        {
            self.cookie_import_scope.clone()
        } else {
            ALL_PLUGINS_COOKIE_SCOPE.to_string()
        };

        let resolved_plugin = self
            .cookie_inspector_plugin_id
            .as_ref()
            .and_then(|sel| raw_targets.iter().find(|t| &t.plugin_id == sel))
            .or_else(|| raw_targets.first());

        let mut domains: Vec<PrivacyCookieDomainSummary> = Vec::new();
        let mut active_plugin_id: Option<String> = None;
        let mut active_plugin_name: Option<String> = None;
        let mut active_plugin_total_cookies = 0usize;
        let mut active_domain: Option<String> = None;
        let mut active_domain_is_cf_challenged = false;
        let mut active_domain_has_unverified_clearance_ua = false;
        let mut active_domain_ua_verified = false;
        let mut active_domain_user_agent_draft = String::new();
        let mut active_domain_has_custom_ua = false;
        let mut cookies: Vec<PrivacyStoredCookieRow> = Vec::new();

        if let Some(target) = resolved_plugin {
            let pid = &target.plugin_id;
            let pname = &target.plugin_name;
            let store = &target.store;
            let specs = &target.domains;
            active_plugin_id = Some(pid.clone());
            active_plugin_name = Some(pname.clone());
            let eff_specs = Self::effective_plugin_specs(store, specs);
            let snap = store.snapshot();
            active_plugin_total_cookies = snap.origins.values().map(|j| j.cookies.len()).sum();

            let mut candidate_domains: Vec<String> = Vec::new();
            for spec in &eff_specs {
                let d = normalize_cookie_domain(&spec.primary_domain);
                if !d.is_empty() && !candidate_domains.contains(&d) {
                    candidate_domains.push(d);
                }
            }
            for dk in snap.origins.keys() {
                if !dk.is_empty() && !candidate_domains.contains(dk) {
                    candidate_domains.push(dk.clone());
                }
            }
            for ch in store.cf_challenged_domains() {
                if !ch.is_empty() && !candidate_domains.contains(&ch) {
                    candidate_domains.push(ch);
                }
            }

            for dk in &candidate_domains {
                let count = snap.origins.get(dk).map_or(0, |j| j.cookies.len());
                let is_cf = store.is_cf_challenged(dk);
                let unverified_ua = snap.has_unverified_clearance_ua(dk);
                domains.push(PrivacyCookieDomainSummary {
                    domain_key: dk.clone(),
                    cookie_count: count,
                    is_cf_challenged: is_cf,
                    has_unverified_clearance_ua: unverified_ua,
                });
            }

            let chosen_dom = self
                .cookie_inspector_domain
                .as_ref()
                .filter(|d| candidate_domains.contains(d))
                .cloned()
                .or_else(|| {
                    domains
                        .iter()
                        .find(|d| d.cookie_count > 0 || d.is_cf_challenged)
                        .map(|d| d.domain_key.clone())
                })
                .or_else(|| candidate_domains.first().cloned());

            if let Some(dom) = chosen_dom {
                active_domain_is_cf_challenged = store.is_cf_challenged(&dom);
                active_domain_has_unverified_clearance_ua = snap.has_unverified_clearance_ua(&dom);
                let stored_ua = snap
                    .origins
                    .get(&dom)
                    .and_then(|j| j.user_agent.as_deref())
                    .unwrap_or("");
                active_domain_ua_verified =
                    snap.origins.get(&dom).is_some_and(|j| j.ua_verified);
                active_domain_has_custom_ua = !stored_ua.trim().is_empty();
                active_domain_user_agent_draft = self
                    .domain_user_agent_drafts
                    .get(&(pid.clone(), dom.clone()))
                    .cloned()
                    .unwrap_or_else(|| stored_ua.to_string());

                if let Some(jar) = snap.origins.get(&dom) {
                    for cookie in jar.cookies.values() {
                        cookies.push(PrivacyStoredCookieRow {
                            name: cookie.name.clone(),
                            value_preview: mask_cookie_value_preview(&cookie.value),
                            path: cookie.path.clone(),
                            secure: cookie.secure,
                            host_only: cookie.host_only,
                            class: cookie.class,
                            class_overridden: cookie.class_overridden,
                            expiry_label: format_cookie_expiry(cookie.expires_at, now_unix),
                            is_expired: cookie.is_expired(now_unix),
                        });
                    }
                }
                active_domain = Some(dom);
            }
        }

        let is_default_user_agent_modified =
            self.settings.default_user_agent != DEFAULT_SHELL_USER_AGENT
                || self.default_user_agent_draft.trim() != DEFAULT_SHELL_USER_AGENT;

        PrivacyCookiesViewModel {
            use_account_cookies_in_private_tabs: self.settings.use_account_cookies_in_private_tabs,
            default_user_agent_draft: self.default_user_agent_draft.clone(),
            is_default_user_agent_modified,
            cookie_import_source: self.settings.cookie_import_source.clone(),
            cookie_import_source_options: self.available_cookie_import_sources(),
            custom_browser_profile_dir_draft: self.custom_browser_profile_dir_draft.clone(),
            import_scope: eff_import_scope,
            import_domain_draft: self.cookie_import_domain_draft.clone(),
            import_domain_pills,
            import_text_draft: self.cookie_import_text_draft.clone(),
            targets,
            active_plugin_id,
            active_plugin_name,
            active_plugin_total_cookies,
            domains,
            active_domain,
            active_domain_is_cf_challenged,
            active_domain_has_unverified_clearance_ua,
            active_domain_ua_verified,
            active_domain_user_agent_draft,
            active_domain_has_custom_ua,
            cookies,
        }
    }

    pub(super) fn handle_privacy_cookie_message(
        &mut self,
        msg: ShellSettingsMessage,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        match msg {
            ShellSettingsMessage::SetDesktopNotifications(mode) => {
                self.settings.desktop_notifications = mode;
                self.persist_shell_settings();
                self.set_status(Some(SettingsStatus::Success(format!(
                    "Desktop notifications set to {}.",
                    mode.label()
                ))));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::TestDesktopNotification => {
                if !self.profile.is_sandboxed {
                    let icon_variant = self.settings.app_icon_variant();
                    let icon = crate::profile::ensure_default_notification_icon_for_variant(
                        &self.profile.cache_dir,
                        icon_variant,
                    );
                    if let Err(err) = crate::profile::try_send_desktop_notification(
                        &self.profile.app_name,
                        &format!("{} Test Notification", self.profile.app_name),
                        "Desktop notifications are working!",
                        icon.as_deref(),
                    ) {
                        self.set_status(Some(SettingsStatus::Error(format!(
                            "Could not send test notification: {err}"
                        ))));
                        return SettingsOutcome::none();
                    }
                }
                let msg = if self.settings.desktop_notifications
                    == scry_core::DesktopNotificationMode::Off
                {
                    "Test desktop notification sent (Background Tab Alerts is currently Off)."
                } else {
                    "Test desktop notification sent."
                };
                self.set_status(Some(SettingsStatus::Success(msg.to_string())));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleTrayIcon(enabled) => {
                self.settings.set_tray_icon_enabled(enabled);
                self.persist_shell_settings();
                self.set_status(Some(SettingsStatus::Success(if enabled {
                    "System tray icon enabled.".to_string()
                } else {
                    "System tray icon disabled (Close and Minimize to Tray turned off).".to_string()
                })));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleCloseToTray(enabled) => {
                self.settings.set_close_to_tray(enabled);
                self.persist_shell_settings();
                self.set_status(Some(SettingsStatus::Success(if enabled {
                    "Close to System Tray enabled.".to_string()
                } else {
                    "Close to System Tray disabled.".to_string()
                })));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleMinimizeToTray(enabled) => {
                self.settings.set_minimize_to_tray(enabled);
                self.persist_shell_settings();
                self.set_status(Some(SettingsStatus::Success(if enabled {
                    "Minimize to System Tray enabled.".to_string()
                } else {
                    "Minimize to System Tray disabled.".to_string()
                })));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleUseAccountCookiesInPrivateTabs(enabled) => {
                self.set_use_account_cookies_in_private_tabs(enabled);
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetDefaultUserAgent(ua) => {
                self.set_default_user_agent(ua);
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetDefaultUserAgent => {
                self.settings.reset_default_user_agent();
                self.default_user_agent_draft = self.settings.default_user_agent.clone();
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetGlobalProxyMode(mode) => {
                self.global_proxy_mode_draft = mode;
                self.apply_global_proxy_draft(host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetGlobalProxyUrl(url) => {
                self.global_proxy_url_draft = url;
                if self.global_proxy_mode_draft == ProxyMode::Manual {
                    self.apply_global_proxy_draft(host);
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetGlobalNoProxy(no_proxy) => {
                self.global_proxy_no_proxy_draft = no_proxy;
                if self.global_proxy_mode_draft == ProxyMode::Manual {
                    self.apply_global_proxy_draft(host);
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::TestGlobalProxy => self.start_global_proxy_connectivity_test(host),
            ShellSettingsMessage::ResetNetworkProxy => {
                self.settings.reset_network_proxy();
                self.global_proxy_mode_draft = ProxyMode::System;
                self.global_proxy_url_draft.clear();
                self.global_proxy_no_proxy_draft.clear();
                self.global_proxy_error = None;
                self.plugin_proxy_drafts.clear();
                self.proxy_test_in_flight = false;
                self.proxy_test_status = None;
                self.persist_shell_settings();
                host.sync_shell_settings(&self.settings);
                self.status = Some(SettingsStatus::Success(
                    "Reset network proxy settings to System default.".to_string(),
                ));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetPluginProxyMode { plugin_id, mode } => {
                let mut draft = self.effective_plugin_proxy_draft(&plugin_id);
                draft.mode = mode;
                self.plugin_proxy_drafts.insert(plugin_id.clone(), draft);
                self.apply_plugin_proxy_draft(&plugin_id, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetPluginProxyUrl { plugin_id, url } => {
                let mut draft = self.effective_plugin_proxy_draft(&plugin_id);
                draft.url = url;
                self.plugin_proxy_drafts.insert(plugin_id.clone(), draft);
                if self
                    .plugin_proxy_drafts
                    .get(&plugin_id)
                    .is_some_and(|d| d.mode == Some(ProxyMode::Manual))
                {
                    self.apply_plugin_proxy_draft(&plugin_id, host);
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SelectCookieImportScope(scope) => {
                self.select_cookie_import_scope(scope);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SelectCookieImportSource(source) => {
                self.set_cookie_import_source(source, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CustomBrowserProfileDirChanged(val) => {
                self.custom_browser_profile_dir_draft = val;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveCustomBrowserProfileDir => {
                let raw = self.custom_browser_profile_dir_draft.trim().to_string();
                if raw.is_empty() {
                    self.status = Some(SettingsStatus::Error(
                        "Custom browser profile directory cannot be empty.".to_string(),
                    ));
                } else {
                    let path = PathBuf::from(&raw);
                    self.set_cookie_import_source(CookieImportSource::CustomDir(path), host);
                    self.status = Some(SettingsStatus::Success(format!(
                        "Selected custom browser profile directory: {raw}"
                    )));
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::BrowseCustomBrowserProfileDir => {
                let start = if self.custom_browser_profile_dir_draft.trim().is_empty() {
                    self.profile.config_dir.clone()
                } else {
                    PathBuf::from(self.custom_browser_profile_dir_draft.trim())
                };
                match self.io.pick_custom_browser_profile_dir(start) {
                    PickerAction::Immediate(Some(path)) => {
                        self.custom_browser_profile_dir_draft =
                            path.to_string_lossy().into_owned();
                        self.set_cookie_import_source(CookieImportSource::CustomDir(path), host);
                        SettingsOutcome::none()
                    }
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
                }
            }
            ShellSettingsMessage::ResetCustomBrowserProfileDir => {
                self.custom_browser_profile_dir_draft.clear();
                self.set_cookie_import_source(CookieImportSource::Auto, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetCookieImportDomain(dom) => {
                self.cookie_import_domain_draft = dom;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetCookieImportText(txt) => {
                self.cookie_import_text_draft = txt;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ImportCookiesFromText => {
                let raw = self.cookie_import_text_draft.clone();
                if raw.trim().is_empty() {
                    self.status = Some(SettingsStatus::Error(
                        "Paste cURL, HTTP headers, JSON, or cookies.txt before importing."
                            .to_string(),
                    ));
                    return SettingsOutcome::none();
                }
                let scope = self.cookie_import_scope.clone();
                let fallback_dom = (!self.cookie_import_domain_draft.trim().is_empty())
                    .then(|| self.cookie_import_domain_draft.trim().to_string());
                let out = self.apply_raw_cookie_text_for_scope(
                    &scope,
                    fallback_dom.as_deref(),
                    &raw,
                    host,
                );
                if matches!(self.status, Some(SettingsStatus::Success(_))) {
                    self.cookie_import_text_draft.clear();
                }
                out
            }
            ShellSettingsMessage::PasteAndImportCookies => SettingsOutcome::none()
                .with_clipboard_read(ClipboardReadRequest::new(ClipboardReadKind::Text, |data| {
                    SettingsEvent(SettingsEventInner::CookieClipboardRead(data.text))
                })),
            ShellSettingsMessage::BrowseCookieImportFile => {
                if let Some(staged) = self.sandbox_cookie_import_file.clone() {
                    return self.start_cookie_file_import(staged, host);
                }
                let start = self.profile.config_dir.clone();
                match self.io.pick_cookie_import_file(start) {
                    PickerAction::Immediate(Some(path)) => self.start_cookie_file_import(path, host),
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
                }
            }
            ShellSettingsMessage::ImportCookiesFromFile(path) => {
                self.start_cookie_file_import(path, host)
            }
            ShellSettingsMessage::ImportCookiesFromLocalBrowser => {
                self.start_browser_cookie_import(None, host)
            }
            ShellSettingsMessage::ImportCookiesFromBrowserDirs(dirs) => {
                self.start_browser_cookie_import(Some(dirs), host)
            }
            ShellSettingsMessage::SelectCookieInspectorPlugin(pid) => {
                self.cookie_inspector_plugin_id = Some(pid);
                self.cookie_inspector_domain = None;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SelectCookieInspectorDomain(dom) => {
                let norm = normalize_cookie_domain(&dom);
                if !norm.is_empty() {
                    self.cookie_inspector_domain = Some(norm);
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetCookieDomainUserAgent {
                plugin_id,
                domain_key,
                user_agent,
            } => {
                self.set_cookie_domain_user_agent(&plugin_id, &domain_key, user_agent, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearCookieDomainUserAgent {
                plugin_id,
                domain_key,
            } => {
                if let Some(store) = host.plugin_cookie_store(&plugin_id) {
                    let specs =
                        Self::effective_plugin_specs(&store, &host.plugin_cookie_domains(&plugin_id));
                    let norm_dom = resolve_domain_key(&domain_key, &specs);
                    if !norm_dom.is_empty() {
                        self.domain_user_agent_drafts
                            .remove(&(plugin_id.clone(), norm_dom.clone()));
                        store.write(|s| s.set_domain_user_agent(&norm_dom, None));
                        store.save_nonblocking(self.profile.is_sandboxed);
                        host.notify_plugin_cookies_updated(&plugin_id);
                    }
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleCookieClass {
                plugin_id,
                domain_key,
                cookie_name,
            } => {
                if let Some(store) = host.plugin_cookie_store(&plugin_id) {
                    let specs =
                        Self::effective_plugin_specs(&store, &host.plugin_cookie_domains(&plugin_id));
                    let norm_dom = resolve_domain_key(&domain_key, &specs);
                    let toggled = store.write(|s| s.toggle_cookie_class(&norm_dom, &cookie_name));
                    if toggled.is_some() {
                        store.save_nonblocking(self.profile.is_sandboxed);
                        host.notify_plugin_cookies_updated(&plugin_id);
                    }
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::DeleteStoredCookie {
                plugin_id,
                domain_key,
                cookie_name,
            } => {
                if let Some(store) = host.plugin_cookie_store(&plugin_id) {
                    let specs =
                        Self::effective_plugin_specs(&store, &host.plugin_cookie_domains(&plugin_id));
                    let norm_dom = resolve_domain_key(&domain_key, &specs);
                    let removed = store.write(|s| s.remove_cookie(&norm_dom, &cookie_name));
                    if removed {
                        store.save_nonblocking(self.profile.is_sandboxed);
                        host.notify_plugin_cookies_updated(&plugin_id);
                    }
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearCookieDomain {
                plugin_id,
                domain_key,
            } => {
                if let Some(store) = host.plugin_cookie_store(&plugin_id) {
                    let specs =
                        Self::effective_plugin_specs(&store, &host.plugin_cookie_domains(&plugin_id));
                    let norm_dom = resolve_domain_key(&domain_key, &specs);
                    self.domain_user_agent_drafts
                        .remove(&(plugin_id.clone(), norm_dom.clone()));
                    if store.clear_domain(&norm_dom) {
                        store.save_nonblocking(self.profile.is_sandboxed);
                        host.notify_plugin_cookies_updated(&plugin_id);
                        self.status = Some(SettingsStatus::Success(format!(
                            "Cleared cookies and User-Agent binding for {norm_dom}."
                        )));
                    }
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearPluginCookies { plugin_id } => {
                if let Some(store) = host.plugin_cookie_store(&plugin_id) {
                    self.domain_user_agent_drafts
                        .retain(|(pid, _), _| pid != &plugin_id);
                    store.clear_all();
                    store.save_nonblocking(self.profile.is_sandboxed);
                    host.notify_plugin_cookies_updated(&plugin_id);
                    self.status = Some(SettingsStatus::Success(format!(
                        "Cleared all stored cookies for {plugin_id}."
                    )));
                }
                SettingsOutcome::none()
            }
            _ => SettingsOutcome::none(),
        }
    }

    pub(super) fn build_privacy_spec<H: SettingsPluginHost + ?Sized>(
        &self,
        host: &H,
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        let vm = self.privacy_cookies_view_model(host);
        let mut cards = Vec::with_capacity(9);

        // 1. Privacy & HTTP User-Agent Policy Card
        let ua_reset = SettingsButtonSpec::reset_chip_if(
            vm.is_default_user_agent_modified,
            ShellSettingsMessage::ResetDefaultUserAgent,
        );
        cards.push(
            SettingsCardSpec::new(
                "Privacy & HTTP User-Agent Policy",
                vec![
                    SettingsControlSpec::toggle_with_id(
                        "scry_settings_privacy_account_in_private_toggle",
                        "Use Account Cookies in Private Tabs",
                        Some(
                            "Allow Private Tabs and Private Windows to send AccountCookies (login and session tokens). Set-Cookie updates in Private Tabs remain ephemeral in RAM and are never written to disk."
                                .to_string(),
                        ),
                        vm.use_account_cookies_in_private_tabs,
                        ShellSettingsMessage::ToggleUseAccountCookiesInPrivateTabs,
                    ),
                    SettingsControlSpec::TextInput {
                        label: "Global Default HTTP User-Agent".to_string(),
                        description: Some(
                            "Standard browser User-Agent sent when a domain does not have an imported or custom User-Agent binding."
                                .to_string(),
                        ),
                        value: vm.default_user_agent_draft,
                        placeholder: DEFAULT_SHELL_USER_AGENT.to_string(),
                        is_password: false,
                        input_width: Some(300.0),
                        on_input: Arc::new(ShellSettingsMessage::SetDefaultUserAgent),
                        on_submit: None,
                        trailing_button: None,
                        reset: Some(ua_reset),
                    },
                ],
            )
            .with_id("scry_settings_privacy_policy_card")
            .with_subtitle(
                "Control how AccountCookies behave in Private Tabs and configure the global fallback HTTP User-Agent.",
            ),
        );

        // 1a. Network Proxy Card
        let mut proxy_controls: Vec<SettingsControlSpec<ShellSettingsMessage>> = Vec::new();
        let cli_override = host.cli_proxy_override();
        if let Some(cli_policy) = cli_override {
            proxy_controls.push(SettingsControlSpec::InfoCallout {
                id: Some("scry_settings_proxy_cli_override_notice".to_string()),
                text: format!(
                    "CLI --proxy override active for this session: {} (overrides saved global proxy without modifying settings on disk).",
                    cli_policy.redacted_display()
                ),
                tone: SettingsTone::Info,
                trailing_button: None,
            });
        }

        let is_proxy_modified = self.settings.network_proxy != NetworkProxySettings::default()
            || self.global_proxy_mode_draft != ProxyMode::System
            || !self.global_proxy_url_draft.trim().is_empty()
            || !self.global_proxy_no_proxy_draft.trim().is_empty()
            || !self.plugin_proxy_drafts.is_empty();

        let effective_global_display = cli_override
            .unwrap_or(&self.settings.network_proxy.global)
            .redacted_display();

        let global_mode_opts = vec![
            SettingsChoiceOption::new(
                "scry_settings_proxy_mode_system",
                "System (Env)",
                self.global_proxy_mode_draft == ProxyMode::System,
                ShellSettingsMessage::SetGlobalProxyMode(ProxyMode::System),
            ),
            SettingsChoiceOption::new(
                "scry_settings_proxy_mode_direct",
                "Direct (No Proxy)",
                self.global_proxy_mode_draft == ProxyMode::Direct,
                ShellSettingsMessage::SetGlobalProxyMode(ProxyMode::Direct),
            ),
            SettingsChoiceOption::new(
                "scry_settings_proxy_mode_manual",
                "Manual",
                self.global_proxy_mode_draft == ProxyMode::Manual,
                ShellSettingsMessage::SetGlobalProxyMode(ProxyMode::Manual),
            ),
        ];
        proxy_controls.push(SettingsControlSpec::SegmentedChoices {
            label: Some("Global Proxy Mode".to_string()),
            description: Some(
                "Inherit OS/shell proxy environment variables (System), connect directly (Direct), or enforce an explicit proxy URL (Manual; fails closed if unreachable)."
                    .to_string(),
            ),
            options: global_mode_opts,
            trailing_badges: vec![SettingsBadgeSpec::muted(effective_global_display)],
            reset: Some(SettingsButtonSpec::reset_chip_if(
                is_proxy_modified,
                ShellSettingsMessage::ResetNetworkProxy,
            )),
        });

        if self.global_proxy_mode_draft == ProxyMode::Manual {
            proxy_controls.push(SettingsControlSpec::TextInput {
                label: "Proxy URL".to_string(),
                description: Some(
                    "Supported schemes: http://, https://, socks5://, socks5h:// (remote DNS). Embedded user:pass@ credentials are stored with 0600 permissions and redacted in UI/logs."
                        .to_string(),
                ),
                value: self.global_proxy_url_draft.clone(),
                placeholder: "socks5h://127.0.0.1:9050 or http://user:pass@proxy:8080".to_string(),
                is_password: false,
                input_width: Some(320.0),
                on_input: Arc::new(ShellSettingsMessage::SetGlobalProxyUrl),
                on_submit: Some(ShellSettingsMessage::TestGlobalProxy),
                trailing_button: None,
                reset: None,
            });
            if let Some(ref err) = self.global_proxy_error {
                proxy_controls.push(SettingsControlSpec::InfoCallout {
                    id: Some("scry_settings_proxy_global_error".to_string()),
                    text: err.clone(),
                    tone: SettingsTone::Danger,
                    trailing_button: None,
                });
            }
            proxy_controls.push(SettingsControlSpec::TextInput {
                label: "No Proxy (Bypass List)".to_string(),
                description: Some(
                    "Comma-separated hosts, domain suffixes, or CIDRs that bypass the manual proxy."
                        .to_string(),
                ),
                value: self.global_proxy_no_proxy_draft.clone(),
                placeholder: "localhost,127.0.0.1,.local".to_string(),
                is_password: false,
                input_width: Some(320.0),
                on_input: Arc::new(ShellSettingsMessage::SetGlobalNoProxy),
                on_submit: None,
                trailing_button: None,
                reset: None,
            });
        }

        let test_proxy_btn = if self.proxy_test_in_flight {
            SettingsButtonSpec::disabled("Testing Proxy…").with_id("scry_settings_proxy_test_btn")
        } else {
            SettingsButtonSpec::secondary("Test Proxy", ShellSettingsMessage::TestGlobalProxy)
                .with_icon(scry_core::IconId::Globe)
                .with_id("scry_settings_proxy_test_btn")
        };
        let reset_proxy_btn = if is_proxy_modified {
            SettingsButtonSpec::secondary(
                "Reset Network Proxy",
                ShellSettingsMessage::ResetNetworkProxy,
            )
            .with_id("scry_settings_proxy_reset_btn")
        } else {
            SettingsButtonSpec::disabled("Reset Network Proxy")
                .with_id("scry_settings_proxy_reset_btn")
        };
        proxy_controls.push(SettingsControlSpec::ButtonRow {
            label: None,
            description: None,
            buttons: vec![test_proxy_btn, reset_proxy_btn],
        });

        if let Some((tone, ref msg)) = self.proxy_test_status {
            proxy_controls.push(SettingsControlSpec::InfoCallout {
                id: Some("scry_settings_proxy_test_status".to_string()),
                text: msg.clone(),
                tone,
                trailing_button: None,
            });
        }

        let plugin_summaries = host.settings_summaries(&self.settings, self.profile.is_standalone);
        if !self.profile.is_standalone && plugin_summaries.len() > 1 {
            for plug in &plugin_summaries {
                let pid = plug.plugin_id.clone();
                let draft = self.effective_plugin_proxy_draft(&pid);
                let eff_plugin = self
                    .settings
                    .network_proxy
                    .effective_for_plugin(&pid, cli_override);
                let opts = vec![
                    SettingsChoiceOption::new(
                        format!("scry_settings_proxy_plugin_{pid}_inherit"),
                        "Inherit Global",
                        draft.mode.is_none(),
                        ShellSettingsMessage::SetPluginProxyMode {
                            plugin_id: pid.clone(),
                            mode: None,
                        },
                    ),
                    SettingsChoiceOption::new(
                        format!("scry_settings_proxy_plugin_{pid}_system"),
                        "System",
                        draft.mode == Some(ProxyMode::System),
                        ShellSettingsMessage::SetPluginProxyMode {
                            plugin_id: pid.clone(),
                            mode: Some(ProxyMode::System),
                        },
                    ),
                    SettingsChoiceOption::new(
                        format!("scry_settings_proxy_plugin_{pid}_direct"),
                        "Direct",
                        draft.mode == Some(ProxyMode::Direct),
                        ShellSettingsMessage::SetPluginProxyMode {
                            plugin_id: pid.clone(),
                            mode: Some(ProxyMode::Direct),
                        },
                    ),
                    SettingsChoiceOption::new(
                        format!("scry_settings_proxy_plugin_{pid}_manual"),
                        "Manual",
                        draft.mode == Some(ProxyMode::Manual),
                        ShellSettingsMessage::SetPluginProxyMode {
                            plugin_id: pid.clone(),
                            mode: Some(ProxyMode::Manual),
                        },
                    ),
                ];
                proxy_controls.push(SettingsControlSpec::SegmentedChoices {
                    label: Some(format!("{} Proxy Override", plug.plugin_name)),
                    description: None,
                    options: opts,
                    trailing_badges: vec![SettingsBadgeSpec::muted(eff_plugin.redacted_display())],
                    reset: None,
                });
                if draft.mode == Some(ProxyMode::Manual) {
                    let pid_for_url = pid.clone();
                    proxy_controls.push(SettingsControlSpec::TextInput {
                        label: format!("{} Proxy URL", plug.plugin_name),
                        description: None,
                        value: draft.url,
                        placeholder: "socks5h://127.0.0.1:9050 or http://proxy:8080".to_string(),
                        is_password: false,
                        input_width: Some(300.0),
                        on_input: Arc::new(move |url| ShellSettingsMessage::SetPluginProxyUrl {
                            plugin_id: pid_for_url.clone(),
                            url,
                        }),
                        on_submit: None,
                        trailing_button: None,
                        reset: None,
                    });
                    if let Some(ref err) = draft.error {
                        proxy_controls.push(SettingsControlSpec::InfoCallout {
                            id: Some(format!("scry_settings_proxy_plugin_{pid}_error")),
                            text: err.clone(),
                            tone: SettingsTone::Danger,
                            trailing_button: None,
                        });
                    }
                }
            }
        }

        cards.push(
            SettingsCardSpec::new("Network Proxy", proxy_controls)
                .with_id("scry_settings_network_proxy_card")
                .with_subtitle(
                    "Route HTTP, media, and subprocess traffic through a global or per-plugin proxy. Changes apply live without restarting.",
                ),
        );

        // 1b. Desktop Notifications Card
        let notif_mode = self.settings.desktop_notifications;
        let notif_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> =
            scry_core::DesktopNotificationMode::ALL
                .into_iter()
                .map(|m| {
                    SettingsChoiceOption::new(
                        format!("notif_{:?}", m).to_ascii_lowercase(),
                        m.label(),
                        notif_mode == m,
                        ShellSettingsMessage::SetDesktopNotifications(m),
                    )
                })
                .collect();
        cards.push(
            SettingsCardSpec::new(
                "Desktop Notifications",
                vec![
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Background Tab Alerts".to_string()),
                        description: Some(
                            "Off disables all OS notifications. Highlights & Watched notifies on (You) highlights across any non-private tab and on all new items in watched tabs or watched Container folders. All Unread notifies on all new unread items across all non-private tabs. Notifications are suppressed while viewing the active tab in a focused window; Private Tabs and Private Windows never emit notifications."
                                .to_string(),
                        ),
                        options: notif_opts,
                        trailing_badges: Vec::new(),
                        reset: Some(SettingsButtonSpec::reset_chip_if(
                            notif_mode != scry_core::DesktopNotificationMode::Off,
                            ShellSettingsMessage::SetDesktopNotifications(
                                scry_core::DesktopNotificationMode::Off,
                            ),
                        )),
                    },
                    SettingsControlSpec::ButtonRow {
                        label: None,
                        description: None,
                        buttons: vec![
                            SettingsButtonSpec::secondary(
                                "Test Notification",
                                ShellSettingsMessage::TestDesktopNotification,
                            )
                            .with_icon(scry_core::IconId::Bell)
                            .with_id("scry_settings_test_notification_btn"),
                        ],
                    },
                ],
            )
            .with_id("scry_settings_desktop_notifications_card")
            .with_subtitle(
                "Stay notified on highlights, watched tabs, and background activity across workspaces.",
            ),
        );

        // 1c. System Tray Card
        cards.push(
            SettingsCardSpec::new(
                "System Tray",
                vec![
                    SettingsControlSpec::toggle_with_id(
                        "scry_settings_tray_icon_enabled",
                        "Enable System Tray Icon",
                        Some(
                            "Show a persistent theme-matched icon in the host OS notification area. Disabling this also turns off Close to System Tray and Minimize to System Tray."
                                .to_string(),
                        ),
                        self.settings.tray_icon_enabled,
                        ShellSettingsMessage::ToggleTrayIcon,
                    ),
                    SettingsControlSpec::toggle_with_id(
                        "scry_settings_close_to_tray",
                        "Close to System Tray",
                        Some(
                            "Hide to the system tray instead of exiting when closing the last browser window. Automatically enables the system tray icon."
                                .to_string(),
                        ),
                        self.settings.close_to_tray,
                        ShellSettingsMessage::ToggleCloseToTray,
                    ),
                    SettingsControlSpec::toggle_with_id(
                        "scry_settings_minimize_to_tray",
                        "Minimize to System Tray",
                        Some(
                            "Hide to the system tray when minimizing a window (automatically enables the system tray icon). Note: Wayland compositors such as Sway do not report client minimize events; use Close to System Tray or --start-minimized on Wayland."
                                .to_string(),
                        ),
                        self.settings.minimize_to_tray,
                        ShellSettingsMessage::ToggleMinimizeToTray,
                    ),
                ],
            )
            .with_id("scry_settings_system_tray_card")
            .with_subtitle(
                "Keep background polling, watched tab alerts, and single-instance IPC active while browser windows are hidden.",
            ),
        );

        // 2. Import Cookies & Browser Clearance Card
        let mut scope_opts = vec![SettingsChoiceOption::new(
            ALL_PLUGINS_COOKIE_SCOPE,
            "All Enabled Plugins",
            vm.import_scope == ALL_PLUGINS_COOKIE_SCOPE,
            ShellSettingsMessage::SelectCookieImportScope(ALL_PLUGINS_COOKIE_SCOPE.to_string()),
        )];
        for target in &vm.targets {
            scope_opts.push(SettingsChoiceOption::new(
                format!("import_scope_{}", target.plugin_id),
                target.plugin_name.clone(),
                vm.import_scope == target.plugin_id,
                ShellSettingsMessage::SelectCookieImportScope(target.plugin_id.clone()),
            ));
        }

        let mut dom_opts = vec![SettingsChoiceOption::new(
            "import_dom_auto",
            "Auto-detect",
            vm.import_domain_draft.trim().is_empty(),
            ShellSettingsMessage::SetCookieImportDomain(String::new()),
        )];
        for dom in &vm.import_domain_pills {
            dom_opts.push(SettingsChoiceOption::new(
                format!("import_dom_{dom}"),
                dom.clone(),
                vm.import_domain_draft.trim().eq_ignore_ascii_case(dom),
                ShellSettingsMessage::SetCookieImportDomain(dom.clone()),
            ));
        }

        let import_text_btn = if !vm.import_text_draft.trim().is_empty() {
            SettingsButtonSpec::primary_active(
                "Import Text",
                true,
                ShellSettingsMessage::ImportCookiesFromText,
            )
        } else {
            SettingsButtonSpec::disabled("Import Text")
        };

        let mut source_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> = vm
            .cookie_import_source_options
            .iter()
            .enumerate()
            .map(|(idx, opt)| {
                SettingsChoiceOption::new(
                    format!("scry_settings_cookie_source_{idx}"),
                    opt.label.clone(),
                    vm.cookie_import_source == opt.source,
                    ShellSettingsMessage::SelectCookieImportSource(opt.source.clone()),
                )
            })
            .collect();
        let source_reset = (vm.cookie_import_source != CookieImportSource::Auto).then(|| {
            SettingsButtonSpec::chip(
                "Reset",
                ShellSettingsMessage::SelectCookieImportSource(CookieImportSource::Auto),
            )
        });
        // Ensure explicit Custom Dir chip is always reachable even before typing/browsing
        if !matches!(vm.cookie_import_source, CookieImportSource::CustomDir(_)) {
            let seed_dir = if !vm.custom_browser_profile_dir_draft.trim().is_empty() {
                PathBuf::from(vm.custom_browser_profile_dir_draft.trim())
            } else {
                self.profile.config_dir.clone()
            };
            source_opts.push(SettingsChoiceOption::new(
                "scry_settings_cookie_source_custom_dir",
                "Custom Dir…",
                false,
                ShellSettingsMessage::SelectCookieImportSource(CookieImportSource::CustomDir(
                    seed_dir,
                )),
            ));
        }

        let show_custom_dir_reset = matches!(vm.cookie_import_source, CookieImportSource::CustomDir(_))
            || !vm.custom_browser_profile_dir_draft.trim().is_empty();
        let custom_dir_row = SettingsPathRowData::new(
            "Custom Browser Profile Directory",
            "Path to Firefox or Chromium profile directory…",
            &vm.custom_browser_profile_dir_draft,
            "",
            ShellSettingsMessage::CustomBrowserProfileDirChanged,
        )
        .with_save(ShellSettingsMessage::SaveCustomBrowserProfileDir)
        .with_on_browse(ShellSettingsMessage::BrowseCustomBrowserProfileDir)
        .with_reset(
            show_custom_dir_reset.then_some(ShellSettingsMessage::ResetCustomBrowserProfileDir),
        );

        cards.push(
            SettingsCardSpec::new(
                "Import Cookies & Browser Clearance",
                vec![
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Browser Cookie Source".to_string()),
                        description: Some(
                            "Auto resolves duplicate cookies across browsers by newest timestamp; or pin a specific browser, profile, or custom directory."
                                .to_string(),
                        ),
                        options: source_opts,
                        trailing_badges: Vec::new(),
                        reset: source_reset,
                    },
                    SettingsControlSpec::PathRow(custom_dir_row),
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Target Plugin Scope".to_string()),
                        description: None,
                        options: scope_opts,
                        trailing_badges: Vec::new(),
                        reset: None,
                    },
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Optional Domain Scope".to_string()),
                        description: Some(
                            "For hostless Cookie: strings or Request Cookies JSON.".to_string(),
                        ),
                        options: dom_opts,
                        trailing_badges: Vec::new(),
                        reset: None,
                    },
                    SettingsControlSpec::TextInput {
                        label: "Domain Override".to_string(),
                        description: None,
                        value: vm.import_domain_draft,
                        placeholder: "e.g. 4chan.org or desuarchive.org".to_string(),
                        is_password: false,
                        input_width: Some(220.0),
                        on_input: Arc::new(ShellSettingsMessage::SetCookieImportDomain),
                        on_submit: None,
                        trailing_button: None,
                        reset: None,
                    },
                    SettingsControlSpec::TextInput {
                        label: "Raw Cookie / cURL Input".to_string(),
                        description: None,
                        value: vm.import_text_draft,
                        placeholder:
                            "Paste Copy as cURL, Request Headers / Request Cookies JSON, Cookie-Editor JSON, or cookies.txt…"
                                .to_string(),
                        is_password: false,
                        input_width: Some(320.0),
                        on_input: Arc::new(ShellSettingsMessage::SetCookieImportText),
                        on_submit: Some(ShellSettingsMessage::ImportCookiesFromText),
                        trailing_button: None,
                        reset: None,
                    },
                    SettingsControlSpec::ButtonRow {
                        label: None,
                        description: None,
                        buttons: vec![
                            import_text_btn,
                            SettingsButtonSpec::secondary(
                                "Paste & Import Clipboard",
                                ShellSettingsMessage::PasteAndImportCookies,
                            )
                            .with_icon(scry_core::IconId::Copy)
                            .with_id("scry_settings_privacy_paste_import_btn"),
                            SettingsButtonSpec::secondary(
                                "Import Cookie File…",
                                ShellSettingsMessage::BrowseCookieImportFile,
                            )
                            .with_icon(scry_core::IconId::FolderOpen),
                            SettingsButtonSpec::secondary(
                                "Import from Local Browser",
                                ShellSettingsMessage::ImportCookiesFromLocalBrowser,
                            )
                            .with_icon(scry_core::IconId::Globe)
                            .with_id("scry_settings_privacy_local_browser_import_btn"),
                        ],
                    },
                ],
            )
            .with_id("scry_settings_privacy_import_card")
            .with_subtitle(
                "Import Cloudflare clearance and session cookies from DevTools Copy as cURL, HTTP headers, Cookie-Editor JSON, Netscape cookies.txt, or local Firefox and Chromium profiles.",
            ),
        );

        // 3. Stored Cookies & Per-Domain User-Agent Card
        let mut insp_controls = Vec::new();
        if vm.targets.is_empty() {
            insp_controls.push(SettingsControlSpec::InfoCallout {
                id: None,
                text: "No enabled plugins use cookie storage.".to_string(),
                tone: SettingsTone::Muted,
                trailing_button: None,
            });
        } else {
            let plug_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> = vm
                .targets
                .iter()
                .map(|target| {
                    let is_active =
                        vm.active_plugin_id.as_deref() == Some(target.plugin_id.as_str());
                    let warn_suffix = if target.has_warning { " (!)" } else { "" };
                    let lbl = format!(
                        "{} ({}){}",
                        target.plugin_name, target.total_cookies, warn_suffix
                    );
                    SettingsChoiceOption::new(
                        format!("insp_plug_{}", target.plugin_id),
                        lbl,
                        is_active,
                        ShellSettingsMessage::SelectCookieInspectorPlugin(
                            target.plugin_id.clone(),
                        ),
                    )
                })
                .collect();
            let clear_plug_btn = vm
                .active_plugin_id
                .as_ref()
                .filter(|_| vm.active_plugin_total_cookies > 0)
                .map(|pid| {
                    SettingsButtonSpec::danger(
                        "Clear Plugin Cookies",
                        ShellSettingsMessage::ClearPluginCookies {
                            plugin_id: pid.clone(),
                        },
                    )
                });
            insp_controls.push(SettingsControlSpec::SegmentedChoices {
                label: None,
                description: None,
                options: plug_opts,
                trailing_badges: Vec::new(),
                reset: clear_plug_btn,
            });

            if !vm.domains.is_empty() {
                let dom_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> = vm
                    .domains
                    .iter()
                    .map(|dom| {
                        let is_active =
                            vm.active_domain.as_deref() == Some(dom.domain_key.as_str());
                        let flag = if dom.is_cf_challenged {
                            " [CF]"
                        } else if dom.has_unverified_clearance_ua {
                            " [UA]"
                        } else {
                            ""
                        };
                        let lbl = format!("{} ({}){}", dom.domain_key, dom.cookie_count, flag);
                        SettingsChoiceOption::new(
                            format!("insp_dom_{}", dom.domain_key),
                            lbl,
                            is_active,
                            ShellSettingsMessage::SelectCookieInspectorDomain(
                                dom.domain_key.clone(),
                            ),
                        )
                    })
                    .collect();
                insp_controls.push(SettingsControlSpec::SegmentedChoices {
                    label: None,
                    description: None,
                    options: dom_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                });
            }

            if let (Some(pid), Some(dom)) = (&vm.active_plugin_id, &vm.active_domain) {
                let mut badges = vec![SettingsBadgeSpec::muted(dom.clone())];
                if vm.active_domain_is_cf_challenged {
                    badges.push(
                        SettingsBadgeSpec::new("CF Challenge", SettingsTone::Danger)
                            .with_icon(scry_core::IconId::TriangleExclamation),
                    );
                }
                if vm.active_domain_has_unverified_clearance_ua {
                    badges.push(
                        SettingsBadgeSpec::new("Unmatched UA", SettingsTone::Warning)
                            .with_icon(scry_core::IconId::TriangleExclamation),
                    );
                } else if vm.active_domain_has_custom_ua {
                    badges.push(
                        SettingsBadgeSpec::new("Bound User-Agent", SettingsTone::Success)
                            .with_icon(scry_core::IconId::Check),
                    );
                } else {
                    badges.push(SettingsBadgeSpec::muted("Global Default User-Agent"));
                }
                insp_controls.push(SettingsControlSpec::StatusBadges { badges });

                if vm.active_domain_has_unverified_clearance_ua {
                    insp_controls.push(SettingsControlSpec::InfoCallout {
                        id: Some("scry_settings_privacy_unmatched_ua_warning".to_string()),
                        text: format!(
                            "cf_clearance is stored for {dom} without a matched browser User-Agent. Cloudflare binds cf_clearance to the exact User-Agent that solved the challenge — set this domain's User-Agent below or re-import via Copy as cURL or Import from Local Browser."
                        ),
                        tone: SettingsTone::Warning,
                        trailing_button: None,
                    });
                }

                let pid_for_ua = pid.clone();
                let dom_for_ua = dom.clone();
                let clear_ua = (vm.active_domain_has_custom_ua
                    || !vm.active_domain_user_agent_draft.is_empty())
                .then(|| {
                    SettingsButtonSpec::chip(
                        "Clear UA",
                        ShellSettingsMessage::ClearCookieDomainUserAgent {
                            plugin_id: pid.clone(),
                            domain_key: dom.clone(),
                        },
                    )
                });
                insp_controls.push(SettingsControlSpec::TextInput {
                    label: "Domain HTTP User-Agent".to_string(),
                    description: Some(
                        "Overrides the global User-Agent strictly for requests to this domain."
                            .to_string(),
                    ),
                    value: vm.active_domain_user_agent_draft,
                    placeholder: "Uses global default HTTP User-Agent".to_string(),
                    is_password: false,
                    input_width: Some(260.0),
                    on_input: Arc::new(move |user_agent| {
                        ShellSettingsMessage::SetCookieDomainUserAgent {
                            plugin_id: pid_for_ua.clone(),
                            domain_key: dom_for_ua.clone(),
                            user_agent,
                        }
                    }),
                    on_submit: None,
                    trailing_button: None,
                    reset: clear_ua,
                });

                if vm.cookies.is_empty() {
                    insp_controls.push(SettingsControlSpec::InfoCallout {
                        id: None,
                        text: format!("No cookies stored for {dom}."),
                        tone: SettingsTone::Muted,
                        trailing_button: None,
                    });
                } else {
                    for cookie in &vm.cookies {
                        let exp_txt = if cookie.is_expired {
                            "Expired"
                        } else {
                            cookie.expiry_label.as_str()
                        };
                        let desc = if cookie.path != "/" {
                            format!("{} · Path: {} · {exp_txt}", cookie.value_preview, cookie.path)
                        } else {
                            format!("{} · {exp_txt}", cookie.value_preview)
                        };
                        insp_controls.push(SettingsControlSpec::ButtonRow {
                            label: Some(cookie.name.clone()),
                            description: Some(desc),
                            buttons: vec![
                                SettingsButtonSpec::primary_active(
                                    cookie.class.label(),
                                    cookie.class == CookieClass::Access,
                                    ShellSettingsMessage::ToggleCookieClass {
                                        plugin_id: pid.clone(),
                                        domain_key: dom.clone(),
                                        cookie_name: cookie.name.clone(),
                                    },
                                )
                                .with_id(format!("scry_settings_cookie_class_{}", cookie.name)),
                                SettingsButtonSpec::chip(
                                    "",
                                    ShellSettingsMessage::DeleteStoredCookie {
                                        plugin_id: pid.clone(),
                                        domain_key: dom.clone(),
                                        cookie_name: cookie.name.clone(),
                                    },
                                )
                                .with_icon(scry_core::IconId::Xmark)
                                .with_tooltip("Delete Cookie"),
                            ],
                        });
                    }
                }

                if !vm.cookies.is_empty() || vm.active_domain_has_custom_ua {
                    insp_controls.push(SettingsControlSpec::ButtonRow {
                        label: None,
                        description: None,
                        buttons: vec![
                            SettingsButtonSpec::secondary(
                                "Clear Domain",
                                ShellSettingsMessage::ClearCookieDomain {
                                    plugin_id: pid.clone(),
                                    domain_key: dom.clone(),
                                },
                            )
                            .with_id("scry_settings_privacy_clear_domain_btn"),
                        ],
                    });
                }
            }
        }
        cards.push(
            SettingsCardSpec::new("Stored Cookies & Per-Domain User-Agent", insp_controls)
                .with_id("scry_settings_privacy_inspector_card")
                .with_subtitle(
                    "Inspect per-plugin origin jars, verify Cloudflare User-Agent bindings, and toggle cookies between Access and Account privacy classes.",
                ),
        );

        // 4. Fallback External Browser Command Card
        cards.push(
            SettingsCardSpec::new(
                "Fallback External Browser Command",
                vec![SettingsControlSpec::TextInput {
                    label: "Browser Command".to_string(),
                    description: Some(
                        "Optional explicit command (for example: firefox or chromium %u)."
                            .to_string(),
                    ),
                    value: self.fallback_browser_draft.clone(),
                    placeholder: "e.g. firefox --new-tab %u".to_string(),
                    is_password: false,
                    input_width: Some(280.0),
                    on_input: Arc::new(ShellSettingsMessage::SetFallbackBrowser),
                    on_submit: None,
                    trailing_button: None,
                    reset: None,
                }],
            )
            .with_subtitle(
                "Used when opening unclaimed links and prevents recursive OS default-browser loops when scry handles HTTP links.",
            ),
        );

        // 5. Closed Tabs & Windows History Card
        cards.push(
            SettingsCardSpec::new(
                "Closed Tabs & Windows History",
                vec![SettingsControlSpec::ButtonRow {
                    label: Some("Recently Closed History".to_string()),
                    description: Some(
                        "Clears recently closed tabs and windows from the current session."
                            .to_string(),
                    ),
                    buttons: vec![SettingsButtonSpec::secondary(
                        "Clear Closed History",
                        ShellSettingsMessage::ClearClosedHistory,
                    )],
                }],
            )
            .with_subtitle(
                "Private tabs and private windows never touch disk and automatically purge RAM caches when closed.",
            ),
        );

        // 6. Short Protocols Card
        let short_protocols_modified =
            self.settings.short_protocols != scry_core::default_short_protocols();
        let mut short_proto_controls = vec![SettingsControlSpec::TextArea {
            id: "short_protocols_text".to_string(),
            label: Some("Protocol Mappings".to_string()),
            description: Some(
                "One mapping per line: `prefix: = https://base.url/` (or include `{}` for query templates). Defaults: 4: (4chan), 8: (8chan), x: (X), r: (Reddit)."
                    .to_string(),
            ),
            summary_badge: Some(format!("{} active", self.settings.short_protocols.len())),
            value: self.short_protocols_draft.clone(),
            placeholder: "4: = https://boards.4chan.org/\n8: = https://8chan.moe/\nx: = https://x.com/\nr: = https://www.reddit.com/".to_string(),
            min_height: 110.0,
            on_change: Arc::new(ShellSettingsMessage::SetShortProtocolsText),
            header_reset: short_protocols_modified.then(|| {
                SettingsButtonSpec::chip("Reset Defaults", ShellSettingsMessage::ResetShortProtocols)
            }),
            footer_caption: Some(
                "Examples: `r:/r/rust`, `4:/g/catalog`, `8:/v/`, `x:rustlang`. Reserved schemes (`http`, `https`, `scry`, `note`) cannot be overridden."
                    .to_string(),
            ),
        }];
        if let Some(ref err) = self.short_protocols_error {
            short_proto_controls.push(SettingsControlSpec::InfoCallout {
                id: None,
                text: err.clone(),
                tone: SettingsTone::Danger,
                trailing_button: None,
            });
        }
        cards.push(
            SettingsCardSpec::new("Short Protocols", short_proto_controls)
                .with_id("scry_settings_short_protocols_card")
                .with_subtitle(
                    "Expand user-defined short URL prefixes in the address bar and CLI before routing to plugins or the fallback browser.",
                ),
        );

        // 7. Global Archiving & Rolling Cache Defaults Card (shared deep builder)
        let archive_default = scry_core::ArchiveSettings::default();
        let archive_modified = self.settings.archive != archive_default
            || self.settings.rolling_cache_dir_override.is_some()
            || self.settings.saved_media_dir_override.is_some();
        let default_rolling_root = self.profile.default_rolling_cache_root();
        let effective_rolling_root = self.profile.effective_rolling_cache_root(&self.settings);
        let default_saved_media = self.profile.default_saved_media_dir();
        let effective_saved_media = self.profile.effective_saved_media_dir(&self.settings);
        let rolling_path_row = SettingsPathRowData {
            label: "Shared Rolling Cache Directory".to_string(),
            description: Some(
                "App-wide RollingCache root shared across Chan, X, and Reddit (defaults to OS cache directory; never stores permanent ThreadArchives)."
                    .to_string(),
            ),
            draft_value: self.rolling_cache_dir_draft.clone(),
            active_value: effective_rolling_root.to_string_lossy().into_owned(),
            placeholder: default_rolling_root.to_string_lossy().into_owned(),
            show_active_caption: true,
            always_enable_save: false,
            on_input: Arc::new(ShellSettingsMessage::SetGlobalRollingCacheDirInput),
            on_save: Some(ShellSettingsMessage::SaveGlobalRollingCacheDir),
            on_browse: None,
            browse_dialog: None,
            on_open_folder: None,
            on_reset: self
                .settings
                .rolling_cache_dir_override
                .is_some()
                .then_some(ShellSettingsMessage::ResetGlobalRollingCacheDir),
        };
        let saved_media_path_row = SettingsPathRowData {
            label: "Saved Media Directory".to_string(),
            description: Some(
                "Default destination for Quick-Save Media and initial folder for Save Media As… across Chan, X, and Reddit. Defaults to your OS Downloads folder, or <data_dir>/saved_media/ when a custom Data Directory or --profile-dir (portable mode) is active."
                    .to_string(),
            ),
            draft_value: self.saved_media_dir_draft.clone(),
            active_value: effective_saved_media.to_string_lossy().into_owned(),
            placeholder: default_saved_media.to_string_lossy().into_owned(),
            show_active_caption: true,
            always_enable_save: false,
            on_input: Arc::new(ShellSettingsMessage::SetGlobalSavedMediaDirInput),
            on_save: Some(ShellSettingsMessage::SaveGlobalSavedMediaDir),
            on_browse: None,
            browse_dialog: None,
            on_open_folder: None,
            on_reset: self
                .settings
                .saved_media_dir_override
                .is_some()
                .then_some(ShellSettingsMessage::ResetGlobalSavedMediaDir),
        };
        let extra_controls = vec![
            SettingsControlSpec::PathRow(saved_media_path_row),
            SettingsControlSpec::InfoCallout {
                id: Some("scry_settings_rolling_cache_usage".to_string()),
                text: self
                    .cached_rolling_cache_stats
                    .summary_line(self.settings.archive.rolling_max_size_mib),
                tone: SettingsTone::Muted,
                trailing_button: Some(SettingsButtonSpec::secondary(
                    "Clear Rolling Cache",
                    ShellSettingsMessage::ClearAppRollingCache,
                )),
            },
        ];
        cards.push(crate::archive_settings_ui::build_archive_settings_card(
            crate::archive_settings_ui::ArchiveSettingsCardConfig {
                card_id: "scry_settings_archiving_cache_card".to_string(),
                id_prefix: "global".to_string(),
                title: "Archiving & Rolling Cache".to_string(),
                subtitle: "Global defaults and shared app-wide RollingCache budget across all plugins (Private tabs never write to disk).".to_string(),
                inherit_toggle: None,
                active_settings: self.settings.archive,
                max_age_draft: self.archive_drafts.max_age_days.clone(),
                max_size_draft: self.archive_drafts.max_size_mib.clone(),
                on_action: Arc::new(ShellSettingsMessage::ArchiveSettings),
                header_reset: archive_modified.then(|| {
                    (
                        "Reset Defaults".to_string(),
                        ShellSettingsMessage::ResetGlobalArchiveSettings,
                    )
                }),
                rolling_dir_path_row: Some(rolling_path_row),
                extra_controls,
            },
        ));

        SettingsSectionSpec::new(cards)
    }

}

fn mask_cookie_value_preview(value: &str) -> String {
    let trimmed = value.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.is_empty() {
        return "(empty)".to_string();
    }
    if chars.len() <= 8 {
        return trimmed.to_string();
    }
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars
        .iter()
        .skip(chars.len().saturating_sub(3))
        .collect();
    format!("{head}…{tail}")
}


#[cfg(test)]
mod tests {
    use super::*;
    use super::super::*;
    use crate::cookies::SharedCookieStore;
    use crate::plugin::{ClipboardReadData, PluginCore, PluginTask};
    use crate::profile::PluginContext;
    use crate::route::PluginRouteMeta;
    use crate::router::RuntimeRouter;
    use scry_core::{
        CookieClass, CookieDomainSpec, DEFAULT_SHELL_USER_AGENT, NavAction, PluginTabStore,
        TestSandbox,
    };

    struct MockCookiePlugin {
        id: &'static str,
        name: &'static str,
        domain: &'static str,
        store: SharedCookieStore,
        updated_count: usize,
    }

    impl MockCookiePlugin {
        fn new(id: &'static str, name: &'static str, domain: &'static str) -> Self {
            Self {
                id,
                name,
                domain,
                store: SharedCookieStore::in_memory(),
                updated_count: 0,
            }
        }
    }

    impl PluginCore for MockCookiePlugin {
        type Route = String;
        type Settings = ();
        type Message = ();
        type TabState = ();

        fn id(&self) -> &'static str {
            self.id
        }

        fn name(&self) -> &'static str {
            self.name
        }

        fn init(
            &mut self,
            ctx: &PluginContext,
            _settings: Self::Settings,
            _tabs: &mut PluginTabStore<Self::TabState>,
        ) -> PluginTask<Self::Message> {
            let specs = self.cookie_domains();
            self.store = SharedCookieStore::load_from_path(
                ctx.plugin_data_dir.join("cookies.json"),
                self.domain,
                &specs,
            );
            PluginTask::none()
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("{}://{route}", self.id)),
                default_title: format!("{}: {route}", self.name),
                icon: "🍪".to_string(),
                display_type: self.name.to_string(),
            }
        }

        fn parse_url(
            &mut self,
            _input: &str,
            _active: Option<&Self::Route>,
            _priv: bool,
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
            None
        }

        fn update(
            &mut self,
            _ctx: crate::plugin::PluginUpdateContext,
            _state: crate::plugin::PluginStateRef<'_, Self::Route, Self::TabState>,
            _msg: Self::Message,
        ) -> crate::plugin::PluginOutcome<Self::Route, Self::Message> {
            crate::plugin::PluginOutcome::none()
        }

        fn cookie_store(&self) -> Option<SharedCookieStore> {
            Some(self.store.clone())
        }

        fn cookie_domains(&self) -> Vec<CookieDomainSpec> {
            vec![CookieDomainSpec::new(self.domain)]
        }

        fn on_cookies_updated(&mut self) {
            self.updated_count += 1;
        }
    }

    fn create_gecko_fixture(dir: &Path) {
        std::fs::create_dir_all(dir).expect("gecko dir");
        std::fs::write(
            dir.join("compatibility.ini"),
            "[Compatibility]\nLastVersion=139.0_20260501000000/20260501000000\n",
        )
        .expect("compat ini");
        let conn = rusqlite::Connection::open(dir.join("cookies.sqlite")).expect("open gecko db");
        conn.execute_batch(
            "CREATE TABLE moz_cookies (
                id INTEGER PRIMARY KEY,
                name TEXT,
                value TEXT,
                host TEXT,
                path TEXT,
                expiry INTEGER,
                isSecure INTEGER
            );
            INSERT INTO moz_cookies (name, value, host, path, expiry, isSecure) VALUES
                ('cf_clearance', 'gecko_alpha_cf', '.alpha.example', '/', 1999999999, 1),
                ('alpha_sess', 'gecko_alpha_acct', '.alpha.example', '/', 1999999999, 1),
                ('ignored_tok', 'should_drop', '.unrelated.example', '/', 1999999999, 1);",
        )
        .expect("seed gecko db");
    }

    fn create_chromium_fixture(browser_root: &Path) {
        let def_dir = browser_root.join("Default");
        std::fs::create_dir_all(&def_dir).expect("chromium default dir");
        std::fs::write(browser_root.join("Last Version"), "136.0.7103.92\n").expect("last version");
        let conn = rusqlite::Connection::open(def_dir.join("Cookies")).expect("open chromium db");
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
            INSERT INTO meta (key, value) VALUES ('version', '20');
            CREATE TABLE cookies (
                host_key TEXT,
                name TEXT,
                value TEXT,
                encrypted_value BLOB,
                path TEXT,
                expires_utc INTEGER,
                is_secure INTEGER
            );
            INSERT INTO cookies (host_key, name, value, encrypted_value, path, expires_utc, is_secure) VALUES
                ('.beta.example', 'cf_clearance', 'chrome_beta_cf', X'', '/', 13900000000000000, 1),
                ('.beta.example', 'beta_login', 'chrome_beta_acct', X'', '/', 13900000000000000, 1),
                ('.other.example', 'other_tok', 'should_drop', X'', '/', 13900000000000000, 1);",
        )
        .expect("seed chromium db");
    }

    #[tokio::test]
    async fn test_privacy_policy_multi_plugin_cookie_isolation_async_io_and_inspector_vm() {
        let sandbox = TestSandbox::new("settings_ctrl_privacy_cookies_slice1");
        let mut ctrl = SettingsController::sandboxed(sandbox.path());
        let mut router = RuntimeRouter::new()
            .with_plugin(MockCookiePlugin::new("alpha", "Alpha", "alpha.example"))
            .with_plugin(MockCookiePlugin::new("beta", "Beta", "beta.example"));
        let _ = router.init_all(ctrl.profile(), ctrl.shell_settings());

        // 1. Policy toggle & default_user_agent editing/reset persist to shell.json
        assert!(!ctrl.shell_settings().use_account_cookies_in_private_tabs);
        assert_eq!(ctrl.shell_settings().default_user_agent, DEFAULT_SHELL_USER_AGENT);

        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::ToggleUseAccountCookiesInPrivateTabs(true),
                false,
            ),
            &mut router,
        );
        let custom_ua = "Mozilla/5.0 (X11; Linux x86_64) CustomTestBrowser/1.0";
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetDefaultUserAgent(custom_ua.to_string()),
                false,
            ),
            &mut router,
        );

        let reloaded = ctrl.reload_from_io();
        assert!(reloaded.shell_settings().use_account_cookies_in_private_tabs);
        assert_eq!(reloaded.shell_settings().default_user_agent, custom_ua);

        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::ResetDefaultUserAgent, false),
            &mut router,
        );
        assert_eq!(
            ctrl.reload_from_io().shell_settings().default_user_agent,
            DEFAULT_SHELL_USER_AGENT
        );

        // 2. Global "All Enabled Plugins" clipboard import (Netscape cookies.txt without UA):
        //    - Emits ClipboardReadRequest
        //    - Routes alpha.example ONLY to alpha/cookies.json and beta.example ONLY to beta/cookies.json
        //    - Surfaces has_unverified_clearance_ua warning until domain UA is set!
        assert_eq!(
            ctrl.privacy_cookies_view_model(&router).import_scope,
            ALL_PLUGINS_COOKIE_SCOPE
        );
        let paste_out = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::PasteAndImportCookies, false),
            &mut router,
        );
        let clip_req = paste_out
            .clipboard_read
            .expect("PasteAndImportCookies must emit ClipboardReadRequest");
        let cookies_txt = concat!(
            "# Netscape HTTP Cookie File\n",
            ".alpha.example\tTRUE\t/\tTRUE\t1999999999\tcf_clearance\ttxt_alpha_cf\n",
            ".beta.example\tTRUE\t/\tTRUE\t1999999999\tbeta_token\ttxt_beta_tok\n",
            ".stranger.example\tTRUE\t/\tTRUE\t1999999999\tleak\tnope\n",
        );
        let clip_ev = (clip_req.on_read)(ClipboardReadData {
            text: Some(cookies_txt.to_string()),
            ..Default::default()
        });
        let _ = ctrl.handle(clip_ev, &mut router);

        let alpha_cookie_file = ctrl
            .profile()
            .plugin_context_for("alpha", ctrl.shell_settings())
            .plugin_data_dir
            .join("cookies.json");
        let beta_cookie_file = ctrl
            .profile()
            .plugin_context_for("beta", ctrl.shell_settings())
            .plugin_data_dir
            .join("cookies.json");
        let alpha_disk = std::fs::read_to_string(&alpha_cookie_file).expect("alpha/cookies.json");
        let beta_disk = std::fs::read_to_string(&beta_cookie_file).expect("beta/cookies.json");
        assert!(alpha_disk.contains("txt_alpha_cf"));
        assert!(!alpha_disk.contains("txt_beta_tok"));
        assert!(!alpha_disk.contains("stranger.example"));
        assert!(beta_disk.contains("txt_beta_tok"));
        assert!(!beta_disk.contains("txt_alpha_cf"));
        assert_eq!(router.plugin::<MockCookiePlugin>("alpha").unwrap().updated_count, 1);
        assert_eq!(router.plugin::<MockCookiePlugin>("beta").unwrap().updated_count, 1);

        // 3. Missing-UA warning appears on alpha.example (cf_clearance from cookies.txt without UA)
        //    and clears once per-domain User-Agent is set!
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SelectCookieInspectorPlugin("alpha".to_string()),
                false,
            ),
            &mut router,
        );
        let vm_before_ua = ctrl.privacy_cookies_view_model(&router);
        assert_eq!(vm_before_ua.active_plugin_id.as_deref(), Some("alpha"));
        assert_eq!(vm_before_ua.active_domain.as_deref(), Some("alpha.example"));
        assert!(
            vm_before_ua.active_domain_has_unverified_clearance_ua,
            "cf_clearance imported from cookies.txt without UA must flag missing-UA warning"
        );

        let domain_ua = "Mozilla/5.0 (X11; Linux x86_64; rv:139.0) Gecko/20100101 Firefox/139.0";
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetCookieDomainUserAgent {
                    plugin_id: "alpha".to_string(),
                    domain_key: "alpha.example".to_string(),
                    user_agent: domain_ua.to_string(),
                },
                false,
            ),
            &mut router,
        );
        let vm_after_ua = ctrl.privacy_cookies_view_model(&router);
        assert!(!vm_after_ua.active_domain_has_unverified_clearance_ua);
        assert_eq!(vm_after_ua.active_domain_user_agent_draft, domain_ua);

        // 4. Access <-> Account toggle, single cookie delete, domain clear, and plugin clear
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SelectCookieInspectorPlugin("beta".to_string()),
                false,
            ),
            &mut router,
        );
        let vm_beta = ctrl.privacy_cookies_view_model(&router);
        assert_eq!(vm_beta.cookies.len(), 1);
        assert_eq!(vm_beta.cookies[0].name, "beta_token");
        assert_eq!(vm_beta.cookies[0].class, CookieClass::Account);

        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::ToggleCookieClass {
                    plugin_id: "beta".to_string(),
                    domain_key: "beta.example".to_string(),
                    cookie_name: "beta_token".to_string(),
                },
                false,
            ),
            &mut router,
        );
        let vm_beta_toggled = ctrl.privacy_cookies_view_model(&router);
        assert_eq!(vm_beta_toggled.cookies[0].class, CookieClass::Access);
        assert!(vm_beta_toggled.cookies[0].class_overridden);

        // Clear alpha domain leaves beta untouched
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::ClearCookieDomain {
                    plugin_id: "alpha".to_string(),
                    domain_key: "alpha.example".to_string(),
                },
                false,
            ),
            &mut router,
        );
        assert!(
            router
                .plugin::<MockCookiePlugin>("alpha")
                .unwrap()
                .store
                .snapshot()
                .origins
                .is_empty()
        );
        assert_eq!(
            router
                .plugin::<MockCookiePlugin>("beta")
                .unwrap()
                .store
                .snapshot()
                .origins
                .len(),
            1
        );

        // 5. Global Import from Local Browser (with sandbox Gecko + Chromium DBs) + async OsSettingsIo file/DB path
        let gecko_dir = sandbox.path().join("browsers/firefox-prof");
        let chrome_root = sandbox.path().join("browsers/google-chrome");
        create_gecko_fixture(&gecko_dir);
        create_chromium_fixture(&chrome_root);

        ctrl.set_sandbox_browser_dirs(vec![gecko_dir.clone(), chrome_root.clone()]);
        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::ImportCookiesFromLocalBrowser, false),
            &mut router,
        );

        let alpha_snap = router
            .plugin::<MockCookiePlugin>("alpha")
            .unwrap()
            .store
            .snapshot();
        let beta_snap = router
            .plugin::<MockCookiePlugin>("beta")
            .unwrap()
            .store
            .snapshot();
        assert_eq!(
            alpha_snap.origins["alpha.example"].cookies["cf_clearance"].value,
            "gecko_alpha_cf"
        );
        assert!(alpha_snap.origins["alpha.example"].ua_verified);
        assert!(!alpha_snap.origins.contains_key("beta.example"));
        assert!(!alpha_snap.origins.contains_key("unrelated.example"));

        assert_eq!(
            beta_snap.origins["beta.example"].cookies["cf_clearance"].value,
            "chrome_beta_cf"
        );
        assert!(beta_snap.origins["beta.example"].ua_verified);
        assert!(!beta_snap.origins.contains_key("alpha.example"));
        assert!(!beta_snap.origins.contains_key("other.example"));

        // Verify OsSettingsIo non-blocking async file & browser DB completion futures too!
        let mut async_ctrl = SettingsController::load_with_io(
            ctrl.profile().clone(),
            Box::new(OsSettingsIo),
        );
        let curl_file = sandbox.path().join("exported.curl");
        std::fs::write(
            &curl_file,
            "curl 'https://alpha.example/thread/1' -H 'User-Agent: AsyncCurlUA/2.0' -H 'Cookie: cf_clearance=async_file_cf'",
        )
        .expect("write curl file");
        let file_out = async_ctrl.handle(
            SettingsEvent::cookie_import_file_picked(Some(curl_file)),
            &mut router,
        );
        let file_ev = file_out
            .async_task
            .expect("OsSettingsIo file import must run off the UI thread")
            .await;
        let _ = async_ctrl.handle(file_ev, &mut router);
        assert_eq!(
            router
                .plugin::<MockCookiePlugin>("alpha")
                .unwrap()
                .store
                .snapshot()
                .origins["alpha.example"]
                .cookies["cf_clearance"]
                .value,
            "async_file_cf"
        );
    }

    #[tokio::test]
    async fn test_network_proxy_settings_ui_validation_live_broadcast_standalone_and_test_proxy() {
        struct ProxyTrackingPlugin {
            id: &'static str,
            name: &'static str,
            policies: Vec<ProxyPolicy>,
        }

        impl ProxyTrackingPlugin {
            fn new(id: &'static str, name: &'static str) -> Self {
                Self {
                    id,
                    name,
                    policies: Vec::new(),
                }
            }
        }

        impl PluginCore for ProxyTrackingPlugin {
            type Route = String;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                self.id
            }

            fn name(&self) -> &'static str {
                self.name
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("{}://{route}", self.id)),
                    default_title: route.clone(),
                    icon: "P".to_string(),
                    display_type: self.name.to_string(),
                }
            }

            fn parse_url(
                &mut self,
                _input: &str,
                _active: Option<&Self::Route>,
                _priv: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                None
            }

            fn update(
                &mut self,
                _ctx: crate::plugin::PluginUpdateContext,
                _state: crate::plugin::PluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> crate::plugin::PluginOutcome<Self::Route, Self::Message> {
                crate::plugin::PluginOutcome::none()
            }

            fn on_proxy_policy_changed(&mut self, policy: &ProxyPolicy) {
                self.policies.push(policy.clone());
            }
        }

        let sandbox = TestSandbox::new("settings_ctrl_network_proxy_ui");
        let mut ctrl = SettingsController::sandboxed(sandbox.path());
        let mut router = RuntimeRouter::new()
            .with_plugin(ProxyTrackingPlugin::new("alpha", "Alpha"))
            .with_plugin(ProxyTrackingPlugin::new("beta", "Beta"));
        let _ = router.init_all(ctrl.profile(), ctrl.shell_settings());

        // 1. Multi-plugin build renders Network Proxy card with per-plugin override rows.
        let spec = ctrl.global_section_spec("privacy", &router);
        let proxy_card = spec
            .cards
            .iter()
            .find(|c| c.id.as_deref() == Some("scry_settings_network_proxy_card"))
            .expect("Network Proxy card must exist in Privacy & Cookies");
        assert_eq!(proxy_card.title, "Network Proxy");
        assert!(proxy_card.controls.iter().any(|c| matches!(
            c,
            SettingsControlSpec::SegmentedChoices { label: Some(l), .. } if l == "Alpha Proxy Override"
        )));
        assert!(proxy_card.controls.iter().any(|c| matches!(
            c,
            SettingsControlSpec::SegmentedChoices { label: Some(l), .. } if l == "Beta Proxy Override"
        )));

        // 2. Switching to Manual with empty or malformed URL rejects without mutating ShellSettings.
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetGlobalProxyMode(ProxyMode::Manual),
                false,
            ),
            &mut router,
        );
        assert!(ctrl.global_proxy_error().is_some());
        assert_eq!(ctrl.shell_settings().network_proxy.global, ProxyPolicy::system());

        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetGlobalProxyUrl(
                    "ftp://alice:supersecret@proxy.local:1080".to_string(),
                ),
                false,
            ),
            &mut router,
        );
        let err = ctrl
            .global_proxy_error()
            .expect("unsupported scheme must show inline error");
        assert!(
            !err.contains("supersecret"),
            "validation error must redact credentials: {err}"
        );
        assert_eq!(ctrl.shell_settings().network_proxy.global, ProxyPolicy::system());

        // 3. Valid Manual URL + no_proxy persists with 0600 permissions and broadcasts live.
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetGlobalProxyUrl("socks5h://127.0.0.1:9050".to_string()),
                false,
            ),
            &mut router,
        );
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetGlobalNoProxy("localhost,127.0.0.1".to_string()),
                false,
            ),
            &mut router,
        );
        assert!(ctrl.global_proxy_error().is_none());
        let expected_global = ProxyPolicy::manual("socks5h://127.0.0.1:9050", "localhost,127.0.0.1");
        assert_eq!(ctrl.shell_settings().network_proxy.global, expected_global);
        assert_eq!(
            ctrl.reload_from_io().shell_settings().network_proxy.global,
            expected_global
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(ctrl.profile().shell_settings_path())
                .expect("shell.json metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "shell.json must be persisted with 0600 permissions");
        }
        assert_eq!(
            router
                .plugin::<ProxyTrackingPlugin>("alpha")
                .unwrap()
                .policies
                .last(),
            Some(&expected_global)
        );
        assert_eq!(
            router
                .plugin::<ProxyTrackingPlugin>("beta")
                .unwrap()
                .policies
                .last(),
            Some(&expected_global)
        );

        // 4. Per-plugin override: Direct on beta broadcasts only to beta; invalid Manual rejects.
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetPluginProxyMode {
                    plugin_id: "beta".to_string(),
                    mode: Some(ProxyMode::Direct),
                },
                false,
            ),
            &mut router,
        );
        assert_eq!(
            router
                .plugin::<ProxyTrackingPlugin>("beta")
                .unwrap()
                .policies
                .last(),
            Some(&ProxyPolicy::direct())
        );
        assert_eq!(
            router
                .plugin::<ProxyTrackingPlugin>("alpha")
                .unwrap()
                .policies
                .last(),
            Some(&expected_global)
        );

        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetPluginProxyMode {
                    plugin_id: "beta".to_string(),
                    mode: Some(ProxyMode::Manual),
                },
                false,
            ),
            &mut router,
        );
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetPluginProxyUrl {
                    plugin_id: "beta".to_string(),
                    url: "not-a-valid-url".to_string(),
                },
                false,
            ),
            &mut router,
        );
        // Saved override for beta remains Direct (not overwritten by invalid Manual draft).
        assert_eq!(
            ctrl.shell_settings().network_proxy.resolve_for_plugin("beta"),
            &ProxyPolicy::direct()
        );
        let spec_err = ctrl.global_section_spec("privacy", &router);
        assert!(spec_err.iter_controls().any(|c| matches!(
            c,
            SettingsControlSpec::InfoCallout {
                id: Some(id),
                tone: SettingsTone::Danger,
                ..
            } if id == "scry_settings_proxy_plugin_beta_error"
        )));

        // 5. Ephemeral CLI --proxy override displays redacted notice without mutating saved global.
        router.set_cli_proxy_override(Some(ProxyPolicy::manual(
            "http://bob:cli_secret_pw@127.0.0.1:8888",
            "",
        )));
        let spec_cli = ctrl.global_section_spec("privacy", &router);
        let cli_notice = spec_cli
            .iter_controls()
            .find_map(|c| match c {
                SettingsControlSpec::InfoCallout {
                    id: Some(id), text, ..
                } if id == "scry_settings_proxy_cli_override_notice" => Some(text.as_str()),
                _ => None,
            })
            .expect("CLI --proxy override notice must be shown");
        assert!(cli_notice.contains("***@127.0.0.1:8888"));
        assert!(!cli_notice.contains("cli_secret_pw"));

        // 5b. Test Proxy probes the active CLI --proxy override even when global draft is Manual.
        let cli_test_out = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::TestGlobalProxy, false),
            &mut router,
        );
        assert!(cli_test_out.async_task.is_some());
        let (cli_tone, cli_probe_msg) = ctrl
            .proxy_test_status()
            .expect("in-flight CLI proxy test status must be set");
        assert_eq!(cli_tone, SettingsTone::Info);
        assert!(
            cli_probe_msg.contains("***@127.0.0.1:8888"),
            "Test Proxy must probe active CLI override when set: {cli_probe_msg}"
        );
        assert!(!cli_probe_msg.contains("cli_secret_pw"));
        router.set_cli_proxy_override(None);

        // 6. Test Proxy async task returns redacted failure status (never leaks credentials).
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetGlobalProxyUrl(
                    "http://carol:my_secret_pw@127.0.0.1:1".to_string(),
                ),
                false,
            ),
            &mut router,
        );
        ctrl.set_sandbox_proxy_probe_url(Some("http://127.0.0.1:1/probe".to_string()));
        let test_out = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::TestGlobalProxy, false),
            &mut router,
        );
        let test_ev = test_out
            .async_task
            .expect("TestGlobalProxy must return an async connectivity task")
            .await;
        let _ = ctrl.handle(test_ev, &mut router);
        let (tone, status_msg) = ctrl
            .proxy_test_status()
            .expect("proxy test status must be populated");
        assert_eq!(tone, SettingsTone::Danger);
        assert!(
            status_msg.contains("***@127.0.0.1:1"),
            "status must contain redacted proxy host: {status_msg}"
        );
        assert!(
            !status_msg.contains("my_secret_pw"),
            "status must NEVER leak embedded password: {status_msg}"
        );

        // 7. Reset Network Proxy restores System default and broadcasts live.
        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::ResetNetworkProxy, false),
            &mut router,
        );
        assert_eq!(ctrl.shell_settings().network_proxy, NetworkProxySettings::default());
        assert_eq!(
            router
                .plugin::<ProxyTrackingPlugin>("alpha")
                .unwrap()
                .policies
                .last(),
            Some(&ProxyPolicy::system())
        );

        // 8. Standalone single-plugin profile omits redundant per-plugin override rows.
        let standalone_sandbox = TestSandbox::new("settings_ctrl_network_proxy_standalone");
        let standalone_profile = ShellProfile::sandboxed(
            "scry-chan",
            "scry-chan",
            true,
            standalone_sandbox.path(),
        );
        let standalone_ctrl = SettingsController::load(standalone_profile);
        let standalone_router =
            RuntimeRouter::new().with_plugin(ProxyTrackingPlugin::new("chan", "Chan"));
        let standalone_spec = standalone_ctrl.global_section_spec("privacy", &standalone_router);
        assert!(standalone_spec
            .cards
            .iter()
            .any(|c| c.id.as_deref() == Some("scry_settings_network_proxy_card")));
        assert!(
            !standalone_spec.iter_controls().any(|c| matches!(
                c,
                SettingsControlSpec::SegmentedChoices { label: Some(l), .. }
                    if l.ends_with("Proxy Override")
            )),
            "standalone build must omit redundant per-plugin proxy override rows"
        );
    }
}
