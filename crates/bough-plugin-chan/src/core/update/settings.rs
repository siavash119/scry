use bough_core::PluginTabStore;
use bough_runtime::{
    CrossUrlMode, CrossUrlRequest, FileDialogRequest, FileDialogSpec, PluginTask, SettingsStatus,
    open_local_folder,
};

use crate::core::message::Message;
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession};
use crate::model::settings::{SettingsEdit, SettingsEffect, SettingsMessage};

impl ChanCore {
    fn set_settings_ok(out: &mut ChanOutcome, msg: impl Into<String>) {
        out.settings_status = Some(SettingsStatus::Success(msg.into()));
    }

    fn set_settings_err(out: &mut ChanOutcome, msg: impl Into<String>) {
        out.settings_status = Some(SettingsStatus::Error(msg.into()));
    }

    fn apply_settings_effect(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        effect: SettingsEffect,
    ) {
        if self.plugin_ctx.is_some() {
            for dir in &effect.ensure_dirs {
                let _ = std::fs::create_dir_all(dir);
            }
        }
        if effect.rebind_archive {
            self.rebuild_repo_storage();
        }
        if effect.rebind_client {
            self.rebuild_repo_transport();
        } else {
            if effect.update_rate_limits {
                self.repo
                    .apply_rate_limits(self.settings.rate_limit_config());
            }
            if effect.sync_external_archives {
                self.repo
                    .set_external_archives(self.effective_client_external_archives());
            }
            self.repo.set_auto_archive(self.settings.auto_archive);
            self.sync_cookie_and_privacy_to_repo();
        }
        if effect.recompile_filters || effect.sync_archive_subpost_visibility {
            if effect.recompile_filters {
                self.compiled_filters = self.settings.compile_filters();
            }
            let show_subposts = self.settings.show_archive_subposts;
            let tab_ids: Vec<_> = tabs.iter_live().map(|(id, _)| id).collect();
            for tab_id in tab_ids {
                if let Some(st) = tabs.get_mut(tab_id) {
                    st.set_show_archive_subposts(show_subposts);
                }
                self.ensure_focused_item_visible(tabs, topo, tab_id);
            }
        }
        if effect.save_settings {
            out.save_settings = true;
        }
        if effect.save_cookies {
            let _ = self.cookie_store.save();
        }
        match effect.status {
            Some(Ok(msg)) => Self::set_settings_ok(out, msg),
            Some(Err(msg)) => Self::set_settings_err(out, msg),
            None => {}
        }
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
        let edit = match msg {
            SettingsMessage::BrowseStorageDirectory => {
                let start = self.settings.storage_directory.clone();
                out.file_dialogs.push(FileDialogRequest::new(
                    FileDialogSpec::directory(
                        "Select Archives & Database Directory",
                        Some(start),
                    ),
                    |picked| Message::Settings(SettingsMessage::StorageDirectoryPicked(picked)),
                ));
                return PluginTask::none();
            }
            SettingsMessage::OpenStorageDirectoryInFileManager => {
                let dir = self.settings.storage_directory.clone();
                self.open_directory_in_file_manager(out, &dir);
                return PluginTask::none();
            }
            SettingsMessage::BrowseScreenshotsDirectory => {
                let start = self.settings.screenshots_directory.clone();
                out.file_dialogs.push(FileDialogRequest::new(
                    FileDialogSpec::directory("Select Screenshots Directory", Some(start)),
                    |picked| Message::Settings(SettingsMessage::ScreenshotsDirectoryPicked(picked)),
                ));
                return PluginTask::none();
            }
            SettingsMessage::OpenScreenshotsDirectoryInFileManager => {
                let dir = self.settings.screenshots_directory.clone();
                self.open_directory_in_file_manager(out, &dir);
                return PluginTask::none();
            }
            SettingsMessage::LoginPass => {
                let token = self.settings_state.pass_token_input.trim().to_string();
                let pin = self.settings_state.pass_pin_input.trim().to_string();
                if token.is_empty() || pin.is_empty() {
                    Self::set_settings_err(out, "Please enter both your 4chan Pass Token and PIN.");
                    return PluginTask::none();
                }
                self.settings_state.is_authenticating_pass = true;
                let cookie_header = self.cookie_store.cookie_header_value();
                let ua = self.settings.user_agent.clone();
                let scoped_repo = self.repo.scoped(false);
                return PluginTask::perform(
                    async move {
                        scoped_repo
                            .authenticate_pass(&token, &pin, &ua, cookie_header.as_deref())
                            .await
                    },
                    |res| Message::Settings(SettingsMessage::PassLoginCompleted(res)),
                );
            }
            SettingsMessage::OpenEmailVerificationSignIn => {
                let signin_url = self.settings.site.signin_url();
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
                return PluginTask::none();
            }
            SettingsMessage::SiteNameChanged(v) => SettingsEdit::SiteNameChanged(v),
            SettingsMessage::SiteApiBaseChanged(v) => SettingsEdit::SiteApiBaseChanged(v),
            SettingsMessage::SiteImageBaseChanged(v) => SettingsEdit::SiteImageBaseChanged(v),
            SettingsMessage::SiteStaticBaseChanged(v) => SettingsEdit::SiteStaticBaseChanged(v),
            SettingsMessage::SiteSysBaseChanged(v) => SettingsEdit::SiteSysBaseChanged(v),
            SettingsMessage::SaveSiteConfig => SettingsEdit::SaveSiteConfig,
            SettingsMessage::ResetSiteConfig => SettingsEdit::ResetSiteConfig,
            SettingsMessage::StorageInputChanged(v) => SettingsEdit::StorageInputChanged(v),
            SettingsMessage::StorageDirectoryPicked(p) => SettingsEdit::StorageDirectoryPicked(p),
            SettingsMessage::SaveStorageDirectory => SettingsEdit::SaveStorageDirectory,
            SettingsMessage::ResetStorageDirectoryToDefault => {
                SettingsEdit::ResetStorageDirectoryToDefault
            }
            SettingsMessage::ToggleAutoArchive => SettingsEdit::ToggleAutoArchive,
            SettingsMessage::ToggleAutoUpdate => SettingsEdit::ToggleAutoUpdate,
            SettingsMessage::ToggleScreenshotSaveToArchive => {
                SettingsEdit::ToggleScreenshotSaveToArchive
            }
            SettingsMessage::ToggleScreenshotCopyToClipboard => {
                SettingsEdit::ToggleScreenshotCopyToClipboard
            }
            SettingsMessage::ScreenshotStorageModeSelected(m) => {
                SettingsEdit::ScreenshotStorageModeSelected(m)
            }
            SettingsMessage::ScreenshotsInputChanged(v) => SettingsEdit::ScreenshotsInputChanged(v),
            SettingsMessage::ScreenshotsDirectoryPicked(p) => {
                SettingsEdit::ScreenshotsDirectoryPicked(p)
            }
            SettingsMessage::SaveScreenshotsDirectory => SettingsEdit::SaveScreenshotsDirectory,
            SettingsMessage::ResetScreenshotsDirectoryToDefault => {
                SettingsEdit::ResetScreenshotsDirectoryToDefault
            }
            SettingsMessage::ScreenshotThreadTemplateChanged(v) => {
                SettingsEdit::ScreenshotThreadTemplateChanged(v)
            }
            SettingsMessage::ScreenshotContainerTemplateChanged(v) => {
                SettingsEdit::ScreenshotContainerTemplateChanged(v)
            }
            SettingsMessage::ScreenshotTargetSingleChanged(v) => {
                SettingsEdit::ScreenshotTargetSingleChanged(v)
            }
            SettingsMessage::ScreenshotTargetSelectedChanged(v) => {
                SettingsEdit::ScreenshotTargetSelectedChanged(v)
            }
            SettingsMessage::ScreenshotTargetFullChanged(v) => {
                SettingsEdit::ScreenshotTargetFullChanged(v)
            }
            SettingsMessage::SaveScreenshotFilenameConfig => {
                SettingsEdit::SaveScreenshotFilenameConfig
            }
            SettingsMessage::ResetScreenshotFilenameConfig => {
                SettingsEdit::ResetScreenshotFilenameConfig
            }
            SettingsMessage::AutoUpdateIntervalInputChanged(v) => {
                SettingsEdit::AutoUpdateIntervalInputChanged(v)
            }
            SettingsMessage::IncreaseAutoUpdateInterval => {
                SettingsEdit::IncreaseAutoUpdateInterval
            }
            SettingsMessage::DecreaseAutoUpdateInterval => {
                SettingsEdit::DecreaseAutoUpdateInterval
            }
            SettingsMessage::ResetAutoUpdateInterval => SettingsEdit::ResetAutoUpdateInterval,
            SettingsMessage::PostFontSizeInputChanged(v) => {
                SettingsEdit::PostFontSizeInputChanged(v)
            }
            SettingsMessage::IncreasePostFontSize => SettingsEdit::IncreasePostFontSize,
            SettingsMessage::DecreasePostFontSize => SettingsEdit::DecreasePostFontSize,
            SettingsMessage::ResetPostFontSize => SettingsEdit::ResetPostFontSize,
            SettingsMessage::OpCommentMaxHeightInputChanged(v) => {
                SettingsEdit::OpCommentMaxHeightInputChanged(v)
            }
            SettingsMessage::IncreaseOpCommentMaxHeight => {
                SettingsEdit::IncreaseOpCommentMaxHeight
            }
            SettingsMessage::DecreaseOpCommentMaxHeight => {
                SettingsEdit::DecreaseOpCommentMaxHeight
            }
            SettingsMessage::ResetOpCommentMaxHeight => SettingsEdit::ResetOpCommentMaxHeight,
            SettingsMessage::PostCardWidthModeSelected(m) => {
                SettingsEdit::PostCardWidthModeSelected(m)
            }
            SettingsMessage::GalleryLayoutModeSelected(m) => {
                SettingsEdit::GalleryLayoutModeSelected(m)
            }
            SettingsMessage::PostCardMaxWidthInputChanged(v) => {
                SettingsEdit::PostCardMaxWidthInputChanged(v)
            }
            SettingsMessage::IncreasePostCardMaxWidth => SettingsEdit::IncreasePostCardMaxWidth,
            SettingsMessage::DecreasePostCardMaxWidth => SettingsEdit::DecreasePostCardMaxWidth,
            SettingsMessage::ZeroPostCardMaxWidth => SettingsEdit::ZeroPostCardMaxWidth,
            SettingsMessage::ResetPostCardMaxWidth => SettingsEdit::ResetPostCardMaxWidth,
            SettingsMessage::FilterCategorySelected(c) => SettingsEdit::FilterCategorySelected(c),
            SettingsMessage::UpdatePostFilter {
                category,
                filter_text,
            } => SettingsEdit::UpdatePostFilter {
                category,
                filter_text,
            },
            SettingsMessage::ClearFilterCategory(c) => SettingsEdit::ClearFilterCategory(c),
            SettingsMessage::SavePostFilters => SettingsEdit::SavePostFilters,
            SettingsMessage::PassTokenChanged(v) => SettingsEdit::PassTokenChanged(v),
            SettingsMessage::PassPinChanged(v) => SettingsEdit::PassPinChanged(v),
            SettingsMessage::PassLoginCompleted(r) => SettingsEdit::PassLoginCompleted(r),
            SettingsMessage::RawCookieInputChanged(v) => SettingsEdit::RawCookieInputChanged(v),
            SettingsMessage::ImportRawCookies => SettingsEdit::ImportRawCookies,
            SettingsMessage::ClearCookies => SettingsEdit::ClearCookies,
            SettingsMessage::UserAgentChanged(v) => SettingsEdit::UserAgentChanged(v),
            SettingsMessage::DefaultNameChanged(v) => SettingsEdit::DefaultNameChanged(v),
            SettingsMessage::DeletionPasswordChanged(v) => SettingsEdit::DeletionPasswordChanged(v),
            SettingsMessage::SavePostingDefaults => SettingsEdit::SavePostingDefaults,
            SettingsMessage::ToggleEnforceRateLimits => SettingsEdit::ToggleEnforceRateLimits,
            SettingsMessage::ChanApiMinIntervalInputChanged(v) => {
                SettingsEdit::ChanApiMinIntervalInputChanged(v)
            }
            SettingsMessage::IncreaseChanApiMinInterval => SettingsEdit::IncreaseChanApiMinInterval,
            SettingsMessage::DecreaseChanApiMinInterval => SettingsEdit::DecreaseChanApiMinInterval,
            SettingsMessage::ResetChanApiMinInterval => SettingsEdit::ResetChanApiMinInterval,
            SettingsMessage::ChanMediaMaxConcurrentInputChanged(v) => {
                SettingsEdit::ChanMediaMaxConcurrentInputChanged(v)
            }
            SettingsMessage::IncreaseChanMediaMaxConcurrent => {
                SettingsEdit::IncreaseChanMediaMaxConcurrent
            }
            SettingsMessage::DecreaseChanMediaMaxConcurrent => {
                SettingsEdit::DecreaseChanMediaMaxConcurrent
            }
            SettingsMessage::ResetChanMediaMaxConcurrent => {
                SettingsEdit::ResetChanMediaMaxConcurrent
            }
            SettingsMessage::ArchiveApiMinIntervalInputChanged(v) => {
                SettingsEdit::ArchiveApiMinIntervalInputChanged(v)
            }
            SettingsMessage::IncreaseArchiveApiMinInterval => {
                SettingsEdit::IncreaseArchiveApiMinInterval
            }
            SettingsMessage::DecreaseArchiveApiMinInterval => {
                SettingsEdit::DecreaseArchiveApiMinInterval
            }
            SettingsMessage::ResetArchiveApiMinInterval => SettingsEdit::ResetArchiveApiMinInterval,
            SettingsMessage::ArchiveMediaMaxConcurrentInputChanged(v) => {
                SettingsEdit::ArchiveMediaMaxConcurrentInputChanged(v)
            }
            SettingsMessage::IncreaseArchiveMediaMaxConcurrent => {
                SettingsEdit::IncreaseArchiveMediaMaxConcurrent
            }
            SettingsMessage::DecreaseArchiveMediaMaxConcurrent => {
                SettingsEdit::DecreaseArchiveMediaMaxConcurrent
            }
            SettingsMessage::ResetArchiveMediaMaxConcurrent => {
                SettingsEdit::ResetArchiveMediaMaxConcurrent
            }
            SettingsMessage::ResetRateLimits => SettingsEdit::ResetRateLimits,
            SettingsMessage::ToggleShowArchiveSubposts => SettingsEdit::ToggleShowArchiveSubposts,
            SettingsMessage::SelectExternalArchiveProvider(id) => {
                SettingsEdit::SelectExternalArchiveProvider(id)
            }
            SettingsMessage::ToggleSelectedArchiveProviderEnabled => {
                SettingsEdit::ToggleSelectedArchiveProviderEnabled
            }
            SettingsMessage::MoveSelectedArchiveProviderUp => {
                SettingsEdit::MoveSelectedArchiveProviderUp
            }
            SettingsMessage::MoveSelectedArchiveProviderDown => {
                SettingsEdit::MoveSelectedArchiveProviderDown
            }
            SettingsMessage::SelectedArchiveNameChanged(v) => {
                SettingsEdit::SelectedArchiveNameChanged(v)
            }
            SettingsMessage::SelectedArchiveBaseUrlChanged(v) => {
                SettingsEdit::SelectedArchiveBaseUrlChanged(v)
            }
            SettingsMessage::SelectedArchiveBoardsChanged(v) => {
                SettingsEdit::SelectedArchiveBoardsChanged(v)
            }
            SettingsMessage::SelectedArchiveFilesChanged(v) => {
                SettingsEdit::SelectedArchiveFilesChanged(v)
            }
            SettingsMessage::SelectedArchiveIntervalOverrideChanged(v) => {
                SettingsEdit::SelectedArchiveIntervalOverrideChanged(v)
            }
            SettingsMessage::SaveSelectedArchiveProvider => {
                SettingsEdit::SaveSelectedArchiveProvider
            }
            SettingsMessage::DeleteSelectedArchiveProvider => {
                SettingsEdit::DeleteSelectedArchiveProvider
            }
            SettingsMessage::NewArchiveNameChanged(v) => SettingsEdit::NewArchiveNameChanged(v),
            SettingsMessage::NewArchiveBaseUrlChanged(v) => {
                SettingsEdit::NewArchiveBaseUrlChanged(v)
            }
            SettingsMessage::NewArchiveBoardsChanged(v) => {
                SettingsEdit::NewArchiveBoardsChanged(v)
            }
            SettingsMessage::NewArchiveFilesChanged(v) => SettingsEdit::NewArchiveFilesChanged(v),
            SettingsMessage::AddCustomArchiveProvider => SettingsEdit::AddCustomArchiveProvider,
            SettingsMessage::ResetExternalArchiveProviders => {
                SettingsEdit::ResetExternalArchiveProviders
            }
            SettingsMessage::ArchivesJsonPathChanged(v) => {
                SettingsEdit::ArchivesJsonPathChanged(v)
            }
            SettingsMessage::ArchivesJsonFilePicked(picked) => {
                let Some(path) = picked else {
                    return PluginTask::none();
                };
                self.settings_state.archives_json_path_input = path.to_string_lossy().into_owned();
                return Self::spawn_read_archives_json_file(path);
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
                return Self::spawn_read_archives_json_file(std::path::PathBuf::from(trimmed));
            }
            SettingsMessage::ArchivesJsonFileLoaded { path, result } => match result {
                Ok(raw_json) => SettingsEdit::ImportArchivesJsonRaw {
                    raw_json,
                    clear_paste_input: false,
                },
                Err(e) => {
                    Self::set_settings_err(out, format!("Failed to read {}: {e}", path.display()));
                    return PluginTask::none();
                }
            },
            SettingsMessage::ArchivesJsonPasteChanged(v) => {
                SettingsEdit::ArchivesJsonPasteChanged(v)
            }
            SettingsMessage::ImportArchivesJsonPasted => SettingsEdit::ImportArchivesJsonPasted,
            SettingsMessage::ClearArchivesJsonPaste => SettingsEdit::ClearArchivesJsonPaste,
            SettingsMessage::OpenPrivacySettings => {
                out.open_settings_section = Some("privacy".to_string());
                return PluginTask::none();
            }
            SettingsMessage::PasteDomainCookiesFromClipboard { domain } => {
                out.clipboard_reads.push(bough_runtime::ClipboardReadRequest::new(
                    bough_runtime::ClipboardReadKind::Text,
                    move |data| Message::SettingsDomainClipboardRead {
                        domain: domain.clone(),
                        text: data.text,
                    },
                ));
                return PluginTask::none();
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
                return PluginTask::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            bough_runtime::import_from_local_browsers(&target_specs, false)
                        })
                        .await
                        .unwrap_or_default()
                    },
                    move |report| Message::SettingsBrowserCookiesImported {
                        domain: domain.clone(),
                        report,
                    },
                );
            }
        };

        let default_storage = self.default_storage_directory();
        let default_screenshots = self.default_screenshots_directory();
        let effect = self.settings_state.apply_edit(
            &mut self.settings,
            &mut self.cookie_store,
            &default_storage,
            &default_screenshots,
            edit,
        );
        self.apply_settings_effect(tabs, topo, out, effect);
        PluginTask::none()
    }
}
