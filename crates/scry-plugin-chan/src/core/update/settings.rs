use scry_core::PluginTabStore;
use scry_runtime::{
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
            SettingsMessage::BrowseScreenshotsDirectory => {
                let start = self.settings.screenshots_directory.clone();
                out.file_dialogs.push(FileDialogRequest::new(
                    FileDialogSpec::directory("Select Screenshots Directory", Some(start)),
                    |picked| Message::Settings(SettingsMessage::ScreenshotsDirectoryPicked(picked)),
                ));
                PluginTask::none()
            }
            SettingsMessage::OpenScreenshotsDirectoryInFileManager => {
                let dir = self.settings.screenshots_directory.clone();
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
            SettingsMessage::PasteDomainCookiesFromClipboard { domain } => {
                out.clipboard_reads
                    .push(scry_runtime::ClipboardReadRequest::new(
                        scry_runtime::ClipboardReadKind::Text,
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
                            scry_runtime::import_from_local_browsers(&target_specs, false)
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
                let default_screenshots = self.default_screenshots_directory();
                let outcome = self.settings_state.apply_message(
                    &mut self.settings,
                    &mut self.cookie_store,
                    &default_storage,
                    &default_screenshots,
                    other,
                );
                let diff = self.reconcile_settings_change(&prev, Some(tabs), Some(topo));
                if self.settings.screenshot_save_to_archive != prev.screenshot_save_to_archive {
                    out.shell_settings_messages.push(
                        scry_runtime::ShellSettingsMessage::ToggleScreenshotSaveToDisk(
                            self.settings.screenshot_save_to_archive,
                        ),
                    );
                }
                if self.settings.screenshot_copy_to_clipboard != prev.screenshot_copy_to_clipboard {
                    out.shell_settings_messages.push(
                        scry_runtime::ShellSettingsMessage::ToggleScreenshotCopyToClipboard(
                            self.settings.screenshot_copy_to_clipboard,
                        ),
                    );
                }
                if self.settings.screenshot_storage_mode != prev.screenshot_storage_mode {
                    let shell_mode = match self.settings.screenshot_storage_mode {
                        crate::model::settings::ScreenshotStorageMode::HardPath => {
                            scry_core::ScreenshotStorageMode::HardPath
                        }
                        crate::model::settings::ScreenshotStorageMode::RelativeToData => {
                            scry_core::ScreenshotStorageMode::RelativeToArchive
                        }
                    };
                    out.shell_settings_messages.push(
                        scry_runtime::ShellSettingsMessage::SetScreenshotStorageMode(shell_mode),
                    );
                }
                if self.settings.screenshots_directory != prev.screenshots_directory
                    || self.settings.screenshots_directory_override
                        != prev.screenshots_directory_override
                {
                    if self.settings.screenshots_directory_override.is_none() {
                        out.shell_settings_messages
                            .push(scry_runtime::ShellSettingsMessage::ResetScreenshotsDir);
                    } else {
                        out.shell_settings_messages.push(
                            scry_runtime::ShellSettingsMessage::ScreenshotsDirChanged(
                                self.settings
                                    .screenshots_directory
                                    .to_string_lossy()
                                    .into_owned(),
                            ),
                        );
                        out.shell_settings_messages
                            .push(scry_runtime::ShellSettingsMessage::SaveScreenshotsDir);
                    }
                }
                if self.settings.screenshot_filename_config != prev.screenshot_filename_config {
                    let fc = &self.settings.screenshot_filename_config;
                    for (field, value) in [
                        ("thread_template", fc.thread_template.clone()),
                        ("container_template", fc.container_template.clone()),
                        ("target_single_post", fc.target_single_post.clone()),
                        ("target_selected_posts", fc.target_selected_posts.clone()),
                        ("target_full_stream", fc.target_full_stream.clone()),
                    ] {
                        out.shell_settings_messages.push(
                            scry_runtime::ShellSettingsMessage::ScreenshotFilenameTemplateChanged {
                                field: field.to_string(),
                                value,
                            },
                        );
                    }
                    out.shell_settings_messages
                        .push(scry_runtime::ShellSettingsMessage::SaveScreenshotFilenameConfig);
                }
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
