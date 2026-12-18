use scry_core::PluginTabStore;
use scry_plugin_sdk::{
    CrossUrlMode, CrossUrlRequest, FileDialogRequest, FileDialogSpec, PluginTask, SettingsStatus,
    open_local_folder,
};

use crate::core::message::Message;
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession};
use crate::model::settings::SettingsMessage;

impl ChanCore {
    fn set_settings_ok(out: &mut ChanOutcome, msg: impl Into<String>) {
        out.settings_status = Some(SettingsStatus::Success(msg.into()));
    }

    fn set_settings_err(out: &mut ChanOutcome, msg: impl Into<String>) {
        out.settings_status = Some(SettingsStatus::Error(msg.into()));
    }

    fn open_directory_in_file_manager(&self, out: &mut ChanOutcome, dir: &std::path::Path) {
        if self.plugin_ctx.is_some() {
            let _ = std::fs::create_dir_all(dir);
        }
        if !self.is_sandboxed() {
            if open_local_folder(dir) {
                Self::set_settings_ok(out, format!("Opened folder {}", dir.display()));
            } else {
                Self::set_settings_err(out, format!("Failed to open folder {}", dir.display()));
            }
        } else {
            Self::set_settings_ok(out, format!("Opened folder {}", dir.display()));
        }
    }

    fn spawn_read_archives_json_file(path: std::path::PathBuf) -> PluginTask<Message> {
        PluginTask::perform(
            async move {
                let result = tokio::fs::read_to_string(&path)
                    .await
                    .map_err(|e| e.to_string());
                (path, result)
            },
            |(path, result)| {
                Message::Settings(SettingsMessage::ArchivesJsonFileLoaded { path, result })
            },
        )
    }

    pub(crate) fn handle_settings_message(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        msg: SettingsMessage,
    ) -> PluginTask<Message> {
        match msg {
            SettingsMessage::BrowseStorageDirectory => {
                let start = self.settings.storage_directory.clone();
                out.file_dialogs.push(FileDialogRequest::new(
                    FileDialogSpec::directory(
                        "Select Archives & Database Directory",
                        Some(start),
                    ),
                    |picked| Message::Settings(SettingsMessage::StorageDirectoryPicked(picked)),
                ));
                PluginTask::none()
            }
            SettingsMessage::OpenStorageDirectoryInFileManager => {
                let dir = self.settings.storage_directory.clone();
                self.open_directory_in_file_manager(out, &dir);
                PluginTask::none()
            }
            SettingsMessage::BrowseRollingCacheDirectory => {
                let start = self.effective_rolling_cache_dir();
                out.file_dialogs.push(FileDialogRequest::new(
                    FileDialogSpec::directory("Select Rolling Cache Directory", Some(start)),
                    |picked| Message::Settings(SettingsMessage::RollingCacheDirectoryPicked(picked)),
                ));
                PluginTask::none()
            }
            SettingsMessage::OpenRollingCacheDirectoryInFileManager => {
                let dir = self.effective_rolling_cache_dir();
                self.open_directory_in_file_manager(out, &dir);
                PluginTask::none()
            }
            SettingsMessage::LoginPass => {
                let token = self.settings_state.pass_token_input.trim().to_string();
                let pin = self.settings_state.pass_pin_input.trim().to_string();
                if token.is_empty() || pin.is_empty() {
                    Self::set_settings_err(out, "Please enter both your 4chan Pass Token and PIN.");
                    return PluginTask::none();
                }
                self.settings_state.is_authenticating_pass = true;
                let scoped_repo = self.repo.scoped(false);
                PluginTask::perform(
                    async move { scoped_repo.authenticate_pass(&token, &pin).await },
                    |res| Message::Settings(SettingsMessage::PassLoginCompleted(res)),
                )
            }
            SettingsMessage::OpenEmailVerificationSignIn => {
                let signin_url = self.settings.default_site_config().signin_url();
                out.cross_url_actions.push(CrossUrlRequest {
                    source_tab: topo.active_tab,
                    url: signin_url.clone(),
                    mode: CrossUrlMode::ForceExternal,
                });
                Self::set_settings_ok(
                    out,
                    format!(
                        "Opened {} — verify your email in browser, then paste '4chan_pass' and click Import Cookies.",
                        signin_url
                    ),
                );
                PluginTask::none()
            }
            SettingsMessage::ArchivesJsonFilePicked(picked) => {
                let Some(path) = picked else {
                    return PluginTask::none();
                };
                self.settings_state.archives_json_path_input = path.to_string_lossy().into_owned();
                Self::spawn_read_archives_json_file(path)
            }
            SettingsMessage::ImportArchivesJsonFromFile => {
                let trimmed = self.settings_state.archives_json_path_input.trim();
                if trimmed.is_empty() {
                    Self::set_settings_err(
                        out,
                        "Choose or enter a path to an archives.json file first.",
                    );
                    return PluginTask::none();
                }
                Self::spawn_read_archives_json_file(std::path::PathBuf::from(trimmed))
            }
            SettingsMessage::OpenPrivacySettings => {
                out.open_settings_section = Some("privacy".to_string());
                PluginTask::none()
            }
            SettingsMessage::LoadExtraFlagsLevel(depth) => {
                if depth == 0 && !self.settings.extra_flags_region.is_empty() {
                    let max_depth = self.settings.extra_flags_region.len();
                    let mut tasks: Vec<PluginTask<Message>> = (0..=max_depth)
                        .map(|d| self.spawn_load_extra_flags_level(d))
                        .collect();
                    // Also prefetch flag PNGs for the saved region chain so the preview row populates.
                    if let Some(country_name) = self.settings.extra_flags_region.first().cloned()
                        && let Some(sub_chain_slice) = self.settings.extra_flags_region.get(1..)
                        && !sub_chain_slice.is_empty()
                    {
                        let sub_chain = sub_chain_slice.to_vec();
                        let assets_base = self.settings.extra_flags_assets_base.clone();
                        let cache_dir = self.extra_flags_cache_dir.clone();
                        let is_sandboxed = self.is_sandboxed();
                        for lvl in 0..sub_chain.len() {
                            if let Some(local_p) = crate::model::extra_flags::local_flag_png_path(
                                &cache_dir,
                                &country_name,
                                &sub_chain,
                                lvl,
                            ) && !local_p.is_file()
                            {
                                let ab = assets_base.clone();
                                let cd = cache_dir.clone();
                                let cn = country_name.clone();
                                let sc = sub_chain.clone();
                                let pp = self.repo.proxy_policy();
                                tasks.push(PluginTask::perform(
                                    async move {
                                        match crate::model::repository::ScopedChanRepo::fetch_extra_flag_png_with_proxy(
                                            &ab,
                                            &cd,
                                            &cn,
                                            &sc,
                                            lvl,
                                            is_sandboxed,
                                            &pp,
                                        )
                                        .await
                                        {
                                            Ok(Some(_)) => (scry_core::MediaKey::Disk(local_p), true, false),
                                            Ok(None) => (scry_core::MediaKey::Disk(local_p), false, true),
                                            Err(_) => (scry_core::MediaKey::Disk(local_p), false, false),
                                        }
                                    },
                                    |(key, ok, not_found)| Message::ExtraFlagPngDownloaded {
                                        key,
                                        ok,
                                        not_found,
                                    },
                                ));
                            }
                        }
                    }
                    PluginTask::batch(tasks)
                } else {
                    self.spawn_load_extra_flags_level(depth)
                }
            }
            SettingsMessage::ExtraFlagsRegionLevelSelected { depth, value } => {
                let mut tasks = Vec::new();
                let default_storage = self.default_storage_directory();
                let outcome = self.settings_state.apply_message(
                    &mut self.settings,
                    &mut self.cookie_store,
                    &default_storage,
                    SettingsMessage::ExtraFlagsRegionLevelSelected {
                        depth,
                        value: value.clone(),
                    },
                );
                if outcome.force_save_settings {
                    out.save_settings = true;
                }
                if !value.trim().is_empty() {
                    tasks.push(self.spawn_load_extra_flags_level(depth + 1));
                }
                // Prefetch flag PNGs for the user's selected region chain so the Settings
                // preview row renders immediately.
                if let Some(country_name) = self.settings.extra_flags_region.first().cloned()
                    && let Some(sub_chain_slice) = self.settings.extra_flags_region.get(1..)
                    && !sub_chain_slice.is_empty()
                {
                    let sub_chain = sub_chain_slice.to_vec();
                    let assets_base = self.settings.extra_flags_assets_base.clone();
                    let cache_dir = self.extra_flags_cache_dir.clone();
                    let is_sandboxed = self.is_sandboxed();
                    for lvl in 0..sub_chain.len() {
                        if let Some(local_p) = crate::model::extra_flags::local_flag_png_path(
                            &cache_dir,
                            &country_name,
                            &sub_chain,
                            lvl,
                        ) && !local_p.is_file()
                        {
                            let ab = assets_base.clone();
                            let cd = cache_dir.clone();
                            let cn = country_name.clone();
                            let sc = sub_chain.clone();
                            let pp = self.repo.proxy_policy();
                            tasks.push(PluginTask::perform(
                                async move {
                                    match crate::model::repository::ScopedChanRepo::fetch_extra_flag_png_with_proxy(
                                        &ab,
                                        &cd,
                                        &cn,
                                        &sc,
                                        lvl,
                                        is_sandboxed,
                                        &pp,
                                    )
                                    .await
                                    {
                                        Ok(Some(_)) => (scry_core::MediaKey::Disk(local_p), true, false),
                                        Ok(None) => (scry_core::MediaKey::Disk(local_p), false, true),
                                        Err(_) => (scry_core::MediaKey::Disk(local_p), false, false),
                                    }
                                },
                                |(key, ok, not_found)| Message::ExtraFlagPngDownloaded {
                                    key,
                                    ok,
                                    not_found,
                                },
                            ));
                        }
                    }
                }
                PluginTask::batch(tasks)
            }
            SettingsMessage::PasteDomainCookiesFromClipboard { domain } => {
                out.clipboard_reads
                    .push(scry_plugin_sdk::ClipboardReadRequest::new(
                        scry_plugin_sdk::ClipboardReadKind::Text,
                        move |data| Message::SettingsDomainClipboardRead {
                            domain: domain.clone(),
                            text: data.text,
                        },
                    ));
                PluginTask::none()
            }
            SettingsMessage::ImportDomainCookiesFromBrowser { domain } => {
                self.sync_cookie_and_privacy_to_repo();
                if self.is_sandboxed() || !self.sandbox_browser_dirs.is_empty() {
                    let report = self.cookie_store.import_browser_dirs_for_domain(
                        &self.sandbox_browser_dirs,
                        Some(&domain),
                        false,
                    );
                    if report.imported_count > 0 {
                        self.cookie_store.save_nonblocking(self.is_sandboxed());
                    }
                    self.settings_state.sync_cookies(&self.cookie_store);
                    if report.imported_count > 0 {
                        Self::set_settings_ok(
                            out,
                            format!(
                                "Imported {} cookie(s) for {} from local browser profiles.",
                                report.imported_count, domain
                            ),
                        );
                    } else {
                        Self::set_settings_err(
                            out,
                            format!(
                                "No matching cookies found for {} in local browser profiles.",
                                domain
                            ),
                        );
                    }
                    return PluginTask::none();
                }
                let target_specs = self.cookie_store.domain_specs_for_target(Some(&domain));
                PluginTask::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            scry_plugin_sdk::import_from_local_browsers(&target_specs, false)
                        })
                        .await
                        .unwrap_or_default()
                    },
                    move |report| Message::SettingsBrowserCookiesImported {
                        domain: domain.clone(),
                        report,
                    },
                )
            }
            other => {
                let prev = self.settings.clone();
                let default_storage = self.default_storage_directory();
                let default_rolling = self.default_rolling_cache_directory();
                let outcome = self.settings_state.apply_message_with_globals(
                    &mut self.settings,
                    &mut self.cookie_store,
                    &default_storage,
                    &default_rolling,
                    self.global_archive,
                    self.global_card_layout,
                    other,
                );
                let diff = self.reconcile_settings_change(&prev, Some(tabs), Some(topo));
                if diff.settings_changed || outcome.force_save_settings {
                    out.save_settings = true;
                }
                if outcome.save_cookies {
                    let _ = self.cookie_store.save();
                }
                match outcome.status {
                    Some(Ok(msg)) => Self::set_settings_ok(out, msg),
                    Some(Err(msg)) => Self::set_settings_err(out, msg),
                    None => {}
                }
                PluginTask::none()
            }
        }
    }
}
