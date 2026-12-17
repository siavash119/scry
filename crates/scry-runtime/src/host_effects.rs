//! Toolkit-free execution of shared [`HostEffects`] policies across `BrowserShell` adapters and
//! headless `ShellCore::settle` tests.
//!
//! Centralizes sandbox short-circuiting, canonical [`SettingsPickerKind`] ↔ [`FileDialogSpec`] /
//! [`ShellAction`] mapping, clipboard capability fallbacks, [`ScreenshotWorkerPool`] submission
//! with cancel-token guards, and per-tab private-media eviction behind the narrow
//! [`HostEffectAdapter`] seam.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use scry_core::{MediaKey, TabId};

use crate::media::{MediaStore, SharedPrivateBytes, snapshot_shared_private_bytes};
use crate::plugin::{
    ClipboardReadData, ClipboardReadKind, ClipboardReadRequest, PluginScreenshotRequest,
    RenderedScreenshot, ScreenshotJobTicket, ScreenshotWorkerPool,
};
use crate::router::RouterMessage;
use crate::settings_controller::{ProfilePathKind, SettingsEvent, SettingsPickerKind};
use crate::settings_spec::{FileDialogRequest, FileDialogSpec};
use crate::shell_core::{HostCapabilities, ShellAction, ViewLifecycleStep};

/// Toolkit-supplied offscreen screenshot rasterizer job executed on [`ScreenshotWorkerPool`].
pub type ScreenshotRenderJob = Box<
    dyn FnOnce(&(dyn Any + Send + Sync), &SharedPrivateBytes) -> Result<RenderedScreenshot, String>
        + Send,
>;

/// Toolkit-free policy inputs extracted from [`crate::ShellCore`] for [`HostEffectExecutor`].
pub struct HostEffectPolicyInput<'a> {
    pub is_sandboxed: bool,
    pub capabilities: HostCapabilities,
    pub screenshot_pool: &'a ScreenshotWorkerPool,
    pub private_bytes: &'a SharedPrivateBytes,
    pub internal_text_clipboard: ClipboardReadData,
    pub internal_image_clipboard: ClipboardReadData,
}

impl<'a> HostEffectPolicyInput<'a> {
    pub fn read_internal_clipboard(&self, kind: ClipboardReadKind) -> ClipboardReadData {
        match kind {
            ClipboardReadKind::Text => self.internal_text_clipboard.clone(),
            ClipboardReadKind::Image => self.internal_image_clipboard.clone(),
            ClipboardReadKind::TextOrImage => {
                if self.internal_text_clipboard.text.is_some() {
                    self.internal_text_clipboard.clone()
                } else {
                    self.internal_image_clipboard.clone()
                }
            }
            ClipboardReadKind::Files => ClipboardReadData::default(),
        }
    }
}

/// Subset of [`crate::HostEffects`] owned by [`HostEffectExecutor`].
#[derive(Default)]
pub struct RuntimeEffectBatch {
    pub clipboard_reads: Vec<ClipboardReadRequest<RouterMessage>>,
    pub settings_clipboard_reads: Vec<ClipboardReadRequest<SettingsEvent>>,
    pub file_dialogs: Vec<FileDialogRequest<RouterMessage>>,
    pub settings_pickers: Vec<SettingsPickerKind>,
    pub screenshot_requests: Vec<(String, PluginScreenshotRequest<RouterMessage>)>,
}

impl RuntimeEffectBatch {
    /// Returns `true` when this batch contains no effects to execute.
    pub fn is_empty(&self) -> bool {
        self.clipboard_reads.is_empty()
            && self.settings_clipboard_reads.is_empty()
            && self.file_dialogs.is_empty()
            && self.settings_pickers.is_empty()
            && self.screenshot_requests.is_empty()
    }

    /// Returns `true` when this batch requests any clipboard read.
    pub fn has_clipboard_reads(&self) -> bool {
        !self.clipboard_reads.is_empty() || !self.settings_clipboard_reads.is_empty()
    }

    /// Returns `true` when this batch requests an image or text-or-image clipboard read.
    pub fn has_image_clipboard_reads(&self) -> bool {
        self.clipboard_reads
            .iter()
            .any(|r| matches!(r.kind, ClipboardReadKind::Image | ClipboardReadKind::TextOrImage))
            || self.settings_clipboard_reads.iter().any(|r| {
                matches!(
                    r.kind,
                    ClipboardReadKind::Image | ClipboardReadKind::TextOrImage
                )
            })
    }
}

/// Narrow toolkit adapter seam satisfied by `scry-iced`, `scry-egui`, and in-memory test hosts.
pub trait HostEffectAdapter {
    /// Optional frontend-local sandbox clipboard cache (falls back to `ShellCore`'s internal
    /// clipboard when `None`).
    fn read_sandbox_clipboard(&mut self, _kind: ClipboardReadKind) -> Option<ClipboardReadData> {
        None
    }

    /// Reads the OS clipboard asynchronously and delivers the mapped [`ShellAction`].
    fn read_os_clipboard(
        &mut self,
        kind: ClipboardReadKind,
        fallback_image: Option<ClipboardReadData>,
        on_done: Box<dyn FnOnce(ClipboardReadData) -> ShellAction + Send>,
    );

    /// Opens an OS file/directory dialog for `spec` and delivers the mapped [`ShellAction`].
    fn run_os_file_dialog(
        &mut self,
        spec: FileDialogSpec,
        on_picked: Box<dyn FnOnce(Option<PathBuf>) -> ShellAction + Send>,
    );

    /// Resolves the toolkit's offscreen screenshot rasterizer for `plugin_id` (including
    /// [`crate::UNIFIED_FEED_SCREENSHOT_PLUGIN_ID`]).
    fn resolve_screenshot_renderer(
        &mut self,
        plugin_id: &str,
    ) -> Result<Option<ScreenshotRenderJob>, String>;

    /// Wakeup closure invoked by [`ScreenshotWorkerPool`] when a screenshot job completes.
    fn screenshot_wake_callback(&self) -> Box<dyn Fn() + Send + Sync> {
        Box::new(|| {})
    }

    /// Optional custom private-bytes source (defaults to `policy.private_bytes`).
    fn screenshot_private_bytes(&self) -> Option<&SharedPrivateBytes> {
        None
    }

    /// Receives the [`ScreenshotJobTicket`] for a successfully queued screenshot job.
    fn on_screenshot_ticket(&mut self, _ticket: ScreenshotJobTicket) {}

    /// Enqueues a synchronous follow-up [`ShellAction`] produced by sandbox short-circuiting or
    /// immediate error fallbacks.
    fn enqueue_immediate_action(&mut self, action: ShellAction);
}

/// Canonical [`FileDialogSpec`] for every [`SettingsPickerKind`].
pub fn settings_picker_dialog_spec(picker: &SettingsPickerKind) -> FileDialogSpec {
    match picker {
        SettingsPickerKind::BackupFile { default_path } => FileDialogSpec::save_file(
            "Select Settings Backup File",
            Some(default_path.clone()),
            "JSON",
            ["json"],
        ),
        SettingsPickerKind::ExportFile { default_path } => FileDialogSpec::save_file(
            "Export Settings Bundle",
            Some(default_path.clone()),
            "JSON",
            ["json"],
        ),
        SettingsPickerKind::ImportFile { default_path } => FileDialogSpec::open_file(
            "Import Settings Bundle",
            Some(default_path.clone()),
            "JSON",
            ["json"],
        ),
        SettingsPickerKind::CookieImportFile { start_dir } => FileDialogSpec::open_file(
            "Import Cookies",
            Some(start_dir.clone()),
            "Cookie & Browser Files",
            ["txt", "json", "curl", "sqlite", "sqlite3", "db"],
        ),
        SettingsPickerKind::CustomBrowserProfileDir { start_dir } => {
            FileDialogSpec::directory("Select Browser Profile Directory", Some(start_dir.clone()))
        }
        SettingsPickerKind::ProfilePath { kind, start } => match kind {
            ProfilePathKind::ConfigDir => {
                FileDialogSpec::directory("Select Config Directory", Some(start.clone()))
            }
            ProfilePathKind::DataDir => {
                FileDialogSpec::directory("Select Data Directory", Some(start.clone()))
            }
            ProfilePathKind::SessionFile => FileDialogSpec::save_file(
                "Select Session File",
                Some(start.clone()),
                "JSON Files",
                ["json"],
            ),
        },
        SettingsPickerKind::ScreenshotsDirectory { start } => {
            FileDialogSpec::directory("Select Screenshots Directory", Some(start.clone()))
        }
        SettingsPickerKind::SaveScreenshotAs { default_path, .. } => FileDialogSpec::save_file(
            "Save Screenshot As",
            Some(default_path.clone()),
            "PNG Images",
            ["png"],
        ),
        SettingsPickerKind::SaveMediaAs { default_path, .. } => {
            let ext = default_path
                .extension()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("png");
            FileDialogSpec::save_file(
                "Save Media As...",
                Some(default_path.clone()),
                "Media Files",
                [ext],
            )
        }
        SettingsPickerKind::ExportArchiveAs {
            format,
            default_path,
            ..
        } => {
            let (filter_name, ext) = match format {
                crate::agent_bridge::ArchiveExportFormat::Markdown => ("Markdown", "md"),
                crate::agent_bridge::ArchiveExportFormat::Json => ("JSON", "json"),
            };
            FileDialogSpec::save_file(
                "Export Archive As",
                Some(default_path.clone()),
                filter_name,
                [ext],
            )
        }
    }
}

/// Maps any [`SettingsPickerKind`] and picked path (`None` when cancelled or sandboxed) onto its
/// follow-up [`ShellAction`].
pub fn settings_picker_followup_action(
    picker: SettingsPickerKind,
    picked: Option<PathBuf>,
) -> ShellAction {
    match picker {
        SettingsPickerKind::BackupFile { .. } => {
            ShellAction::Settings(SettingsEvent::backup_file_picked(picked))
        }
        SettingsPickerKind::ExportFile { .. } => {
            ShellAction::Settings(SettingsEvent::export_file_picked(picked))
        }
        SettingsPickerKind::ImportFile { .. } => {
            ShellAction::Settings(SettingsEvent::import_file_picked(picked))
        }
        SettingsPickerKind::CookieImportFile { .. } => {
            ShellAction::Settings(SettingsEvent::cookie_import_file_picked(picked))
        }
        SettingsPickerKind::CustomBrowserProfileDir { .. } => {
            ShellAction::Settings(SettingsEvent::custom_browser_profile_dir_picked(picked))
        }
        SettingsPickerKind::ProfilePath { kind, .. } => {
            ShellAction::Settings(SettingsEvent::profile_path_picked(kind, picked))
        }
        SettingsPickerKind::ScreenshotsDirectory { .. } => {
            ShellAction::Settings(SettingsEvent::screenshots_dir_picked(picked))
        }
        SettingsPickerKind::SaveScreenshotAs { tab_id, .. } => {
            ShellAction::SaveScreenshotAsPicked {
                tab_id,
                path: picked,
            }
        }
        SettingsPickerKind::SaveMediaAs { export_id, .. } => {
            ShellAction::SavedMediaAsPicked {
                export_id,
                path: picked,
            }
        }
        SettingsPickerKind::ExportArchiveAs { url, format, .. } => {
            ShellAction::ArchiveExportPicked {
                url,
                format,
                path: picked,
            }
        }
    }
}

/// Evicts unreferenced ephemeral [`MediaKey`]s owned by tabs stashed (private), permanently
/// closed, or reset across plugins in `view_events` from `media_store` and returns the set of
/// evicted keys for frontend texture-cache invalidation.
///
/// `live_tabs` must contain *all* live tab IDs (both normal and private) because frontends track
/// ephemeral media for normal tabs as well as private tabs.
pub fn evict_closed_tab_private_media(
    tab_private_media: &mut HashMap<TabId, HashSet<MediaKey>>,
    view_events: &[ViewLifecycleStep],
    live_tabs: &HashSet<TabId>,
    media_store: &mut MediaStore,
) -> HashSet<MediaKey> {
    let mut evicted: HashSet<MediaKey> = HashSet::new();
    for step in view_events {
        let closed_tab = match step {
            ViewLifecycleStep::TabStashed {
                tab_id,
                is_private: true,
                ..
            }
            | ViewLifecycleStep::TabClosed { tab_id }
            | ViewLifecycleStep::TabViewReset {
                tab_id,
                evict_media: true,
                ..
            } => Some(*tab_id),
            ViewLifecycleStep::PurgeAllPrivate => {
                tab_private_media.retain(|tid, _| live_tabs.contains(tid));
                None
            }
            _ => None,
        };
        if let Some(tab_id) = closed_tab
            && let Some(closed_keys) = tab_private_media.remove(&tab_id)
        {
            tab_private_media.retain(|other_tid, _| live_tabs.contains(other_tid));
            for key in closed_keys {
                let still_used = tab_private_media.values().any(|set| set.contains(&key));
                if !still_used {
                    if let MediaKey::Ephemeral(ref ephem) = key
                        && let Ok(mut pbytes) = media_store.private_bytes().write()
                    {
                        pbytes.remove(ephem);
                    }
                    media_store.invalidate_key(key.clone());
                    evicted.insert(key);
                }
            }
        }
    }
    evicted
}

/// Deep toolkit-free executor for non-visual [`crate::HostEffects`] policies.
pub struct HostEffectExecutor;

impl HostEffectExecutor {
    /// Executes clipboard reads, plugin file dialogs, settings pickers, and offscreen screenshot
    /// submissions according to `policy`, delegating only raw OS/toolkit hooks to `adapter`.
    pub fn execute_runtime_batch(
        policy: &HostEffectPolicyInput<'_>,
        batch: RuntimeEffectBatch,
        adapter: &mut dyn HostEffectAdapter,
    ) {
        let suppress_native_dialogs = policy.is_sandboxed || !policy.capabilities.native_file_dialogs;

        // 1. Plugin clipboard reads
        for read_req in batch.clipboard_reads {
            if policy.is_sandboxed {
                let data = adapter
                    .read_sandbox_clipboard(read_req.kind)
                    .unwrap_or_else(|| policy.read_internal_clipboard(read_req.kind));
                adapter.enqueue_immediate_action(ShellAction::PluginMessage((read_req.on_read)(
                    data,
                )));
            } else {
                let on_read = read_req.on_read;
                let fallback_img = (!policy.capabilities.image_clipboard)
                    .then(|| policy.read_internal_clipboard(ClipboardReadKind::Image));
                adapter.read_os_clipboard(
                    read_req.kind,
                    fallback_img,
                    Box::new(move |data| ShellAction::PluginMessage(on_read(data))),
                );
            }
        }

        // 2. Settings clipboard reads
        for read_req in batch.settings_clipboard_reads {
            if policy.is_sandboxed {
                let data = adapter
                    .read_sandbox_clipboard(read_req.kind)
                    .unwrap_or_else(|| policy.read_internal_clipboard(read_req.kind));
                adapter.enqueue_immediate_action(ShellAction::Settings((read_req.on_read)(data)));
            } else {
                let on_read = read_req.on_read;
                adapter.read_os_clipboard(
                    read_req.kind,
                    None,
                    Box::new(move |data| ShellAction::Settings(on_read(data))),
                );
            }
        }

        // 3. Plugin file dialogs
        for dialog_req in batch.file_dialogs {
            if suppress_native_dialogs {
                adapter.enqueue_immediate_action(ShellAction::PluginMessage(
                    (dialog_req.on_picked)(None),
                ));
            } else {
                let on_picked = dialog_req.on_picked;
                adapter.run_os_file_dialog(
                    dialog_req.spec,
                    Box::new(move |picked| ShellAction::PluginMessage(on_picked(picked))),
                );
            }
        }

        // 4. Settings pickers
        for picker_req in batch.settings_pickers {
            if suppress_native_dialogs {
                let fallback_picked = match &picker_req {
                    SettingsPickerKind::ExportArchiveAs { default_path, .. } => {
                        Some(default_path.clone())
                    }
                    _ => None,
                };
                adapter.enqueue_immediate_action(settings_picker_followup_action(
                    picker_req,
                    fallback_picked,
                ));
            } else {
                let spec = settings_picker_dialog_spec(&picker_req);
                adapter.run_os_file_dialog(
                    spec,
                    Box::new(move |picked| settings_picker_followup_action(picker_req, picked)),
                );
            }
        }

        // 5. Offscreen screenshot submission via ScreenshotWorkerPool
        for (pid, shot_req) in batch.screenshot_requests {
            match adapter.resolve_screenshot_renderer(&pid) {
                Ok(Some(render_job)) => {
                    let private_source = adapter
                        .screenshot_private_bytes()
                        .unwrap_or(policy.private_bytes);
                    let private_snapshot = snapshot_shared_private_bytes(private_source);
                    let wake_cb = adapter.screenshot_wake_callback();
                    let payload = shot_req.payload;
                    let on_complete = shot_req.on_complete;
                    match policy.screenshot_pool.submit(
                        on_complete,
                        move |cancel| {
                            if cancel.is_aborted() {
                                return None;
                            }
                            let res = render_job(payload.as_ref(), &private_snapshot);
                            if cancel.is_aborted() {
                                return None;
                            }
                            Some(res)
                        },
                        wake_cb,
                    ) {
                        Ok(ticket) => adapter.on_screenshot_ticket(ticket),
                        Err(fallback_reply) => {
                            adapter.enqueue_immediate_action(ShellAction::PluginMessage(
                                fallback_reply,
                            ));
                        }
                    }
                }
                Ok(None) => {
                    let reply = (shot_req.on_complete)(Err(
                        "Screenshot rasterizer not implemented for this view".to_string(),
                    ));
                    adapter.enqueue_immediate_action(ShellAction::PluginMessage(reply));
                }
                Err(err) => {
                    let reply = (shot_req.on_complete)(Err(err));
                    adapter.enqueue_immediate_action(ShellAction::PluginMessage(reply));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::media::MediaStore;
    use crate::plugin::{PluginScreenshotRequest, RenderedScreenshot};

    struct RecordingAdapter {
        immediate: Vec<ShellAction>,
        os_dialogs: Vec<FileDialogSpec>,
        os_clip_reads: Vec<(ClipboardReadKind, Option<ClipboardReadData>)>,
        tickets: Vec<ScreenshotJobTicket>,
        renderer_mode: &'static str,
        wakes: Arc<AtomicUsize>,
    }

    impl RecordingAdapter {
        fn new(renderer_mode: &'static str) -> Self {
            Self {
                immediate: Vec::new(),
                os_dialogs: Vec::new(),
                os_clip_reads: Vec::new(),
                tickets: Vec::new(),
                renderer_mode,
                wakes: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl HostEffectAdapter for RecordingAdapter {
        fn read_os_clipboard(
            &mut self,
            kind: ClipboardReadKind,
            fallback_image: Option<ClipboardReadData>,
            _on_done: Box<dyn FnOnce(ClipboardReadData) -> ShellAction + Send>,
        ) {
            self.os_clip_reads.push((kind, fallback_image));
        }

        fn run_os_file_dialog(
            &mut self,
            spec: FileDialogSpec,
            _on_picked: Box<dyn FnOnce(Option<PathBuf>) -> ShellAction + Send>,
        ) {
            self.os_dialogs.push(spec);
        }

        fn resolve_screenshot_renderer(
            &mut self,
            _plugin_id: &str,
        ) -> Result<Option<ScreenshotRenderJob>, String> {
            match self.renderer_mode {
                "ok" => Ok(Some(Box::new(|_payload, _priv_bytes| {
                    Ok(RenderedScreenshot {
                        rgba: Arc::new(vec![255, 0, 0, 255]),
                        width: 1,
                        height: 1,
                        png_bytes: vec![1, 2, 3],
                    })
                }))),
                "none" => Ok(None),
                _ => Err("renderer init failed".to_string()),
            }
        }

        fn screenshot_wake_callback(&self) -> Box<dyn Fn() + Send + Sync> {
            let wakes = Arc::clone(&self.wakes);
            Box::new(move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            })
        }

        fn on_screenshot_ticket(&mut self, ticket: ScreenshotJobTicket) {
            self.tickets.push(ticket);
        }

        fn enqueue_immediate_action(&mut self, action: ShellAction) {
            self.immediate.push(action);
        }
    }

    #[test]
    fn test_host_effect_executor_sandbox_vs_native_pickers_and_clipboard_fallback() {
        let pool = ScreenshotWorkerPool::new(1);
        let media = MediaStore::new();
        let policy_sandbox = HostEffectPolicyInput {
            is_sandboxed: true,
            capabilities: HostCapabilities::default(),
            screenshot_pool: &pool,
            private_bytes: media.private_bytes(),
            internal_text_clipboard: ClipboardReadData {
                text: Some("sandbox-clip".to_string()),
                ..Default::default()
            },
            internal_image_clipboard: ClipboardReadData {
                image_png: Some(vec![9, 8, 7]),
                ..Default::default()
            },
        };

        let mut adapter = RecordingAdapter::new("none");
        HostEffectExecutor::execute_runtime_batch(
            &policy_sandbox,
            RuntimeEffectBatch {
                settings_pickers: vec![
                    SettingsPickerKind::BackupFile {
                        default_path: PathBuf::from("/tmp/a.json"),
                    },
                    SettingsPickerKind::SaveScreenshotAs {
                        tab_id: 42,
                        default_path: PathBuf::from("/tmp/shot.png"),
                    },
                ],
                clipboard_reads: vec![ClipboardReadRequest {
                    kind: ClipboardReadKind::Text,
                    on_read: Arc::new(|d| RouterMessage::new("p", d.text.unwrap_or_default())),
                }],
                ..Default::default()
            },
            &mut adapter,
        );
        assert!(adapter.os_dialogs.is_empty());
        assert!(adapter.os_clip_reads.is_empty());
        assert_eq!(adapter.immediate.len(), 3);
        assert!(matches!(
            adapter.immediate[2],
            ShellAction::SaveScreenshotAsPicked {
                tab_id: 42,
                path: None
            }
        ));

        // Non-sandbox with image_clipboard=false passes fallback image and builds canonical specs
        let caps = HostCapabilities {
            image_clipboard: false,
            ..Default::default()
        };
        let policy_native = HostEffectPolicyInput {
            is_sandboxed: false,
            capabilities: caps,
            screenshot_pool: &pool,
            private_bytes: media.private_bytes(),
            internal_text_clipboard: ClipboardReadData::default(),
            internal_image_clipboard: ClipboardReadData {
                image_png: Some(vec![4, 5, 6]),
                ..Default::default()
            },
        };
        let mut native_adapter = RecordingAdapter::new("ok");
        HostEffectExecutor::execute_runtime_batch(
            &policy_native,
            RuntimeEffectBatch {
                settings_pickers: vec![
                    SettingsPickerKind::ProfilePath {
                        kind: ProfilePathKind::SessionFile,
                        start: PathBuf::from("/tmp/session.json"),
                    },
                    SettingsPickerKind::SaveScreenshotAs {
                        tab_id: 7,
                        default_path: PathBuf::from("/tmp/out.png"),
                    },
                ],
                clipboard_reads: vec![ClipboardReadRequest {
                    kind: ClipboardReadKind::Image,
                    on_read: Arc::new(|d| RouterMessage::new("p", d.image_png.is_some())),
                }],
                ..Default::default()
            },
            &mut native_adapter,
        );
        assert_eq!(native_adapter.os_dialogs.len(), 2);
        assert_eq!(native_adapter.os_dialogs[0].title, "Select Session File");
        assert_eq!(native_adapter.os_dialogs[1].title, "Save Screenshot As");
        assert_eq!(native_adapter.os_clip_reads.len(), 1);
        assert_eq!(
            native_adapter.os_clip_reads[0].1.as_ref().and_then(|d| d.image_png.as_deref()),
            Some(&[4, 5, 6][..])
        );
    }

    #[test]
    fn test_host_effect_executor_screenshot_pool_and_private_media_eviction() {
        let pool = ScreenshotWorkerPool::new(1);
        let mut media = MediaStore::new();
        let policy = HostEffectPolicyInput {
            is_sandboxed: false,
            capabilities: HostCapabilities::default(),
            screenshot_pool: &pool,
            private_bytes: media.private_bytes(),
            internal_text_clipboard: ClipboardReadData::default(),
            internal_image_clipboard: ClipboardReadData::default(),
        };

        // 1. Successful submission wakes adapter and completes on pool
        let mut ok_adapter = RecordingAdapter::new("ok");
        let req = PluginScreenshotRequest {
            tab_id: Some(1),
            payload: Box::new(123u32),
            on_complete: Box::new(|res: Result<RenderedScreenshot, String>| {
                RouterMessage::new("p", res.is_ok())
            }),
        };
        HostEffectExecutor::execute_runtime_batch(
            &policy,
            RuntimeEffectBatch {
                screenshot_requests: vec![("p".to_string(), req)],
                ..Default::default()
            },
            &mut ok_adapter,
        );
        assert_eq!(ok_adapter.tickets.len(), 1);
        assert!(pool.wait_idle(std::time::Duration::from_secs(2)));
        assert_eq!(ok_adapter.wakes.load(Ordering::SeqCst), 1);

        // 2. Missing renderer emits immediate error fallback
        let mut none_adapter = RecordingAdapter::new("none");
        let req2 = PluginScreenshotRequest {
            tab_id: Some(1),
            payload: Box::new(0u8),
            on_complete: Box::new(|res: Result<RenderedScreenshot, String>| {
                RouterMessage::new("p", res.unwrap_err())
            }),
        };
        HostEffectExecutor::execute_runtime_batch(
            &policy,
            RuntimeEffectBatch {
                screenshot_requests: vec![("p".to_string(), req2)],
                ..Default::default()
            },
            &mut none_adapter,
        );
        assert_eq!(none_adapter.immediate.len(), 1);

        // 3. Per-tab private media eviction retains shared keys and evicts unreferenced keys
        let shared = MediaKey::Ephemeral("shared".to_string());
        let unique = MediaKey::Ephemeral("unique".to_string());
        {
            let mut pb = media.private_bytes().write().expect("private_bytes lock");
            pb.insert("shared".to_string(), Arc::from(&[1u8][..]));
            pb.insert("unique".to_string(), Arc::from(&[2u8][..]));
        }
        let mut tab_map: HashMap<TabId, HashSet<MediaKey>> = HashMap::new();
        tab_map.insert(1, [shared.clone(), unique.clone()].into_iter().collect());
        tab_map.insert(2, [shared.clone()].into_iter().collect());
        let live: HashSet<TabId> = [2].into_iter().collect();
        let evicted = evict_closed_tab_private_media(
            &mut tab_map,
            &[ViewLifecycleStep::TabClosed { tab_id: 1 }],
            &live,
            &mut media,
        );
        assert!(evicted.contains(&unique));
        assert!(!evicted.contains(&shared));
        let pb = media.private_bytes().read().expect("private_bytes lock");
        assert!(pb.contains_key("shared"));
        assert!(!pb.contains_key("unique"));
        drop(pb);

        // 4. TabViewReset with evict_media=false (single-plugin OR mixed-container tab switch)
        //    MUST NOT evict the active tab's ephemeral media; evict_media=true (cross-plugin
        //    navigation) MUST evict unshared ephemeral media; PurgeAllPrivate preserves live tabs.
        let reddit_thumb = MediaKey::Ephemeral("reddit_10_thumb_abc".to_string());
        let container_thumb = MediaKey::Ephemeral("container_11_thumb_xyz".to_string());
        {
            let mut pb = media.private_bytes().write().expect("private_bytes lock");
            pb.insert("reddit_10_thumb_abc".to_string(), Arc::from(&[9u8][..]));
            pb.insert("container_11_thumb_xyz".to_string(), Arc::from(&[8u8][..]));
        }
        let mut live_tab_map: HashMap<TabId, HashSet<MediaKey>> = HashMap::new();
        live_tab_map.insert(10, [reddit_thumb.clone()].into_iter().collect());
        live_tab_map.insert(11, [container_thumb.clone()].into_iter().collect());
        let live_normal: HashSet<TabId> = [10, 11].into_iter().collect();

        let evicted_on_switch = evict_closed_tab_private_media(
            &mut live_tab_map,
            &[
                ViewLifecycleStep::TabViewReset {
                    tab_id: 10,
                    except_plugin_id: Some("reddit".to_string()),
                    evict_media: false,
                },
                ViewLifecycleStep::TabViewReset {
                    tab_id: 11,
                    except_plugin_id: None,
                    evict_media: false,
                },
            ],
            &live_normal,
            &mut media,
        );
        assert!(
            evicted_on_switch.is_empty(),
            "TabViewReset with evict_media=false must never evict active tab or mixed-container media"
        );
        assert!(media.has_private_bytes(&reddit_thumb));
        assert!(media.has_private_bytes(&container_thumb));

        // PurgeAllPrivate when private tabs close must keep live normal tabs tracked.
        let evicted_purge = evict_closed_tab_private_media(
            &mut live_tab_map,
            &[ViewLifecycleStep::PurgeAllPrivate],
            &live_normal,
            &mut media,
        );
        assert!(evicted_purge.is_empty());
        assert!(live_tab_map.contains_key(&10));
        assert!(live_tab_map.contains_key(&11));

        // Cross-plugin navigation on tab 10 (evict_media=true) evicts tab 10's old media
        // without disturbing tab 11.
        let evicted_nav = evict_closed_tab_private_media(
            &mut live_tab_map,
            &[ViewLifecycleStep::TabViewReset {
                tab_id: 10,
                except_plugin_id: Some("x".to_string()),
                evict_media: true,
            }],
            &live_normal,
            &mut media,
        );
        assert!(evicted_nav.contains(&reddit_thumb));
        assert!(!media.has_private_bytes(&reddit_thumb));
        assert!(media.has_private_bytes(&container_thumb));
        assert!(live_tab_map.contains_key(&11));
    }
}
