//! Deep `SavedMedia` export module owned by [`ShellCore`].
//!
//! Consolidates Quick-Save (`saved_media_dir`), Save Media As… (native parented file dialog),
//! off-thread RAM → disk → remote resolution via [`HostEffects::shell_tasks`], atomic file writes,
//! and uniform 3-second transient status toast reporting across `ChanCore`, `XCore`, `RedditCore`,
//! and `MediaLightbox`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use scry_core::{MediaKey, TabId};

use crate::rolling_cache::{
    sanitize_saved_media_filename, write_saved_media_to_path, write_saved_media_unique,
};
use crate::router::RuntimeRouter;
use crate::settings_controller::{SettingsPickerKind, SettingsPluginHost};
use crate::shell_core::{HostEffects, ShellAction, ShellCore};

type MediaBytesFetchFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<u8>, String>> + Send + 'static>>;
type MediaBytesFetchFn = dyn Fn() -> MediaBytesFetchFuture + Send + Sync;

/// Boxed async fetcher supplied by a plugin to download and verify full-resolution original
/// media bytes on demand (reusing the plugin's own `CookieStore`, `User-Agent`, and
/// `EndpointRateLimiter`) for both `MediaLightbox` and `SavedMedia` exports.
#[derive(Clone)]
pub struct MediaBytesFetcher(Arc<MediaBytesFetchFn>);

impl MediaBytesFetcher {
    pub fn new<F, Fut>(f: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<Vec<u8>, String>> + Send + 'static,
    {
        Self(Arc::new(move || Box::pin(f())))
    }

    pub fn fetch(&self) -> MediaBytesFetchFuture {
        (self.0)()
    }
}

impl std::fmt::Debug for MediaBytesFetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MediaBytesFetcher(..)")
    }
}

impl PartialEq for MediaBytesFetcher {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for MediaBytesFetcher {}

/// Declarative `SavedMedia` export request emitted by any `PluginCore` (`PluginOutcome::with_saved_media_export`)
/// or `MediaLightbox` into [`ShellCore`].
#[derive(Debug, Clone)]
pub struct SavedMediaExportRequest {
    pub tab_id: Option<TabId>,
    pub cached_key: Option<MediaKey>,
    pub fallback_key: Option<MediaKey>,
    pub disk_candidates: Vec<PathBuf>,
    pub remote_fetcher: Option<MediaBytesFetcher>,
    pub suggested_filename: String,
    pub save_as: bool,
    pub from_lightbox: bool,
}

enum SavedMediaDest {
    UniqueInDir { save_dir: PathBuf, filename: String },
    ExplicitPath(PathBuf),
}

fn effective_suggested_filename(raw: &str, disk_candidates: &[PathBuf]) -> String {
    let trimmed = raw.trim();
    if !trimmed.is_empty() {
        return sanitize_saved_media_filename(trimmed);
    }
    for cand in disk_candidates {
        if let Some(name) = cand.file_name().and_then(|s| s.to_str())
            && !name.trim().is_empty()
        {
            return sanitize_saved_media_filename(name);
        }
    }
    "media.bin".to_string()
}

fn extension_from_filename(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    /// Starts a unified `SavedMedia` export (Quick-Save or Save Media As…) off the GUI thread.
    pub(super) fn start_saved_media_export_internal(
        &mut self,
        req: SavedMediaExportRequest,
    ) -> HostEffects {
        let save_dir = self
            .settings
            .profile()
            .effective_saved_media_dir(&self.settings);
        let filename = effective_suggested_filename(&req.suggested_filename, &req.disk_candidates);

        if req.save_as {
            let default_path = save_dir.join(&filename);
            if self.settings.profile().is_sandboxed || !self.capabilities.native_file_dialogs {
                return self.spawn_saved_media_write_task(req, SavedMediaDest::ExplicitPath(default_path));
            }
            self.next_saved_media_export_id = self.next_saved_media_export_id.wrapping_add(1);
            let export_id = self.next_saved_media_export_id;
            self.pending_saved_media_exports.insert(export_id, req);
            let mut fx = HostEffects::none();
            fx.settings_pickers.push(SettingsPickerKind::SaveMediaAs {
                export_id,
                default_path,
            });
            return fx;
        }

        self.spawn_saved_media_write_task(
            req,
            SavedMediaDest::UniqueInDir { save_dir, filename },
        )
    }

    /// Completes a native Save Media As… dialog opened by [`Self::start_saved_media_export_internal`].
    pub(super) fn handle_saved_media_as_picked(
        &mut self,
        export_id: u64,
        path: Option<PathBuf>,
    ) -> HostEffects {
        let Some(req) = self.pending_saved_media_exports.remove(&export_id) else {
            return HostEffects::none();
        };
        let Some(dest) = path else {
            return HostEffects::none();
        };
        self.spawn_saved_media_write_task(req, SavedMediaDest::ExplicitPath(dest))
    }

    /// Applies an off-thread `SavedMedia` export result to both the uniform 3-second tab status
    /// toast and (when initiated from `MediaLightbox`) `MediaLightboxState::status`.
    pub(super) fn handle_saved_media_export_finished(
        &mut self,
        tab_id: Option<TabId>,
        from_lightbox: bool,
        lightbox_save_gen: u64,
        result: Result<PathBuf, String>,
    ) -> HostEffects {
        let (msg, is_ok) = match result {
            Ok(saved) => (format!("Saved to {}", saved.display()), true),
            Err(err) => (format!("Save failed: {err}"), false),
        };
        if from_lightbox
            && lightbox_save_gen == self.media_lightbox.save_gen
            && self.media_lightbox.is_open
        {
            self.media_lightbox.status = Some(if is_ok {
                crate::shell_core::LightboxStatus::success(msg.clone())
            } else {
                crate::shell_core::LightboxStatus::error(msg.clone())
            });
        }
        if let Some(tid) = tab_id {
            let toast_msg = if is_ok {
                format!("✓ {msg}")
            } else {
                format!("⚠ {msg}")
            };
            let seq = self.next_screenshot_seq;
            self.next_screenshot_seq = self.next_screenshot_seq.saturating_add(1);
            self.tab_screenshot_statuses.insert(
                tid,
                (toast_msg.clone(), Some(Instant::now() + Duration::from_secs(3)), seq),
            );
            if let Some(pid) = self.plugin_id_for_tab(tid) {
                self.router
                    .as_mut()
                    .notify_plugin_screenshot_status(&pid, tid, Some(&toast_msg), false);
            }
        }
        HostEffects::none()
    }

    fn plugin_id_for_tab(&self, tab_id: TabId) -> Option<String> {
        let wid = self.workspace.window_containing_tab(tab_id)?;
        let win = self.workspace.window(wid)?;
        let node = win.tab_tree().nodes.get(&tab_id)?;
        match &node.kind {
            scry_core::ShellTabKind::View(route) => Some(route.plugin_id.clone()),
            _ => None,
        }
    }

    fn spawn_saved_media_write_task(
        &mut self,
        req: SavedMediaExportRequest,
        dest: SavedMediaDest,
    ) -> HostEffects {
        let primary_ephem = req.cached_key.as_ref().and_then(|k| match k {
            MediaKey::Ephemeral(_) => self.media.get_private_bytes(k),
            MediaKey::Disk(_) => None,
        });
        let primary_disk = req.cached_key.as_ref().and_then(|k| match k {
            MediaKey::Disk(p) => Some(p.clone()),
            MediaKey::Ephemeral(_) => None,
        });
        let fallback_ephem = req.fallback_key.as_ref().and_then(|k| match k {
            MediaKey::Ephemeral(_) => self.media.get_private_bytes(k),
            MediaKey::Disk(_) => None,
        });
        let fallback_disk = req.fallback_key.as_ref().and_then(|k| match k {
            MediaKey::Disk(p) => Some(p.clone()),
            MediaKey::Ephemeral(_) => None,
        });
        let disk_candidates = req.disk_candidates;
        let remote_fetcher = req.remote_fetcher;
        let tab_id = req.tab_id;
        let from_lightbox = req.from_lightbox;
        let ext_hint = extension_from_filename(&req.suggested_filename);

        let lightbox_save_gen = if from_lightbox {
            self.media_lightbox.save_gen = self.media_lightbox.save_gen.wrapping_add(1);
            self.media_lightbox.status = Some(crate::shell_core::LightboxStatus::info("Saving…"));
            self.media_lightbox.save_gen
        } else {
            0
        };

        let mut fx = HostEffects::none();
        fx.shell_tasks.push(Box::pin(async move {
            let result: Result<PathBuf, String> = async {
                // 1. In-memory ephemeral RAM hit (zero-copy Arc<[u8]>).
                let mut resolved_bytes: Option<Vec<u8>> = primary_ephem.map(|b| b.to_vec());

                // 2. Local disk cache / archive hit off the GUI thread.
                if resolved_bytes.is_none() {
                    let mut paths = Vec::new();
                    if let Some(p) = primary_disk {
                        paths.push(p);
                    }
                    paths.extend(disk_candidates);
                    if !paths.is_empty() {
                        let read_job = move || -> Option<Vec<u8>> {
                            for p in paths {
                                if let Ok(bytes) = std::fs::read(&p)
                                    && !bytes.is_empty()
                                {
                                    return Some(bytes);
                                }
                            }
                            None
                        };
                        resolved_bytes = match tokio::runtime::Handle::try_current() {
                            Ok(h) => h.spawn_blocking(read_job).await.ok().flatten(),
                            Err(_) => read_job(),
                        };
                    }
                }

                // 3. Full-resolution remote fallback via the plugin's authenticated fetcher adapter.
                if resolved_bytes.is_none()
                    && let Some(fetcher) = remote_fetcher
                {
                    let fetched = fetcher.fetch().await?;
                    crate::verified_io::verify_attachment_payload(
                        &fetched,
                        ext_hint.as_deref(),
                        None,
                    )?;
                    resolved_bytes = Some(fetched);
                }

                // 4. Fallback key ONLY if no full-resolution source or remote fetcher succeeded/existed.
                if resolved_bytes.is_none() {
                    if let Some(buf) = fallback_ephem {
                        resolved_bytes = Some(buf.to_vec());
                    } else if let Some(p) = fallback_disk {
                        let read_fb = move || std::fs::read(&p).ok().filter(|b| !b.is_empty());
                        resolved_bytes = match tokio::runtime::Handle::try_current() {
                            Ok(h) => h.spawn_blocking(read_fb).await.ok().flatten(),
                            Err(_) => read_fb(),
                        };
                    }
                }

                let Some(bytes) = resolved_bytes else {
                    return Err("Media bytes are not loaded yet".to_string());
                };

                // 5. Atomic write off the GUI thread.
                let write_job = move || match dest {
                    SavedMediaDest::UniqueInDir { save_dir, filename } => {
                        write_saved_media_unique(&save_dir, &filename, &bytes)
                    }
                    SavedMediaDest::ExplicitPath(path) => write_saved_media_to_path(&path, &bytes),
                };
                match tokio::runtime::Handle::try_current() {
                    Ok(h) => match h.spawn_blocking(write_job).await {
                        Ok(res) => res,
                        Err(e) => Err(format!("SavedMedia write task failed: {e}")),
                    },
                    Err(_) => write_job(),
                }
            }
            .await;

            ShellAction::SavedMediaExportFinished {
                tab_id,
                from_lightbox,
                lightbox_save_gen,
                result,
            }
        }));
        fx
    }
}
