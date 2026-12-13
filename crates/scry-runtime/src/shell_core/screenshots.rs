use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use scry_core::{
    ContainerViewMode, FeedItem, ScreenshotCaptureScope, ScreenshotFilenameContext,
    ScreenshotStorageMode, ShellTabKind, TabId,
};

use crate::plugin::{
    ClipboardPayload, PluginScreenshotRequest, PreparedStreamScreenshot, ScreenshotWorkerPool,
    UNIFIED_FEED_SCREENSHOT_PLUGIN_ID, UnifiedFeedScreenshotJob,
};
use crate::route::SYSTEM_PLUGIN_ID;
use crate::router::{RouterMessage, RuntimeRouter};
use crate::settings_controller::SettingsPickerKind;
use crate::verified_io::write_atomic_0600;
use crate::workspace::RuntimeWindowId;

use super::{HostEffects, ShellCore};

#[derive(Debug, Clone)]
pub(super) struct ShellScreenshotCompletion {
    pub(super) seq: u64,
    pub(super) plugin_id: String,
    pub(super) tab_id: TabId,
    is_private: bool,
    private_epoch: u64,
    cancelled: bool,
    copy_to_clipboard: bool,
    saved_path: Option<PathBuf>,
    persist_err: Option<String>,
    pub(super) clipboard_rgba: Option<(u32, u32, Arc<Vec<u8>>)>,
    pub(super) render_err: Option<String>,
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + crate::settings_controller::SettingsPluginHost,
{
    pub fn screenshot_pool(&self) -> &ScreenshotWorkerPool {
        &self.screenshot_pool
    }

    /// Returns the active typed [`scry_core::TabToast`] for `tab_id` if present and unexpired.
    pub fn tab_toast(&self, tab_id: TabId) -> Option<&scry_core::TabToast> {
        let entry = self.tab_toasts.get(&tab_id)?;
        if let Some(exp) = entry.expires_at
            && Instant::now() >= exp
        {
            return None;
        }
        Some(&entry.toast)
    }

    /// Pushes a typed [`scry_core::TabToast`] for `tab_id` with an optional expiry TTL.
    pub fn push_tab_toast(
        &mut self,
        tab_id: TabId,
        toast: scry_core::TabToast,
        ttl: Option<Duration>,
    ) {
        let seq = self.next_screenshot_seq;
        self.next_screenshot_seq = self.next_screenshot_seq.saturating_add(1);
        self.tab_toasts.insert(
            tab_id,
            super::TabToastEntry {
                toast,
                expires_at: ttl.map(|d| Instant::now() + d),
                seq,
            },
        );
    }

    /// Dismisses any active [`scry_core::TabToast`] for `tab_id`.
    pub fn dismiss_tab_toast(&mut self, tab_id: TabId) {
        self.tab_toasts.remove(&tab_id);
    }

    /// Purges all expired toasts across open tabs.
    pub fn expire_tab_toasts(&mut self, now: Instant) {
        self.tab_toasts
            .retain(|_, entry| entry.expires_at.is_none_or(|exp| now < exp));
    }

    pub fn tab_screenshot_status(&self, tab_id: TabId) -> Option<&str> {
        self.tab_toast(tab_id).map(|t| t.message.as_str())
    }

    pub fn dismiss_tab_screenshot_status(&mut self, tab_id: TabId) {
        self.dismiss_tab_toast(tab_id);
    }

    /// Stages an explicit destination path for the next `Save Screenshot As…` (`Alt+Shift+S`)
    /// invocation in headless or sandboxed tests.
    pub fn stage_next_save_screenshot_path(&mut self, path: Option<PathBuf>) {
        self.staged_save_screenshot_path = path;
    }

    fn current_unix_seconds() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    fn resolve_screenshot_default_path(&self, prep: &PreparedStreamScreenshot) -> PathBuf {
        let dir = if !prep.is_private
            && self.settings.screenshot_storage_mode == ScreenshotStorageMode::RelativeToArchive
            && let Some(ref arch_dir) = prep.archive_screenshots_dir
        {
            arch_dir.clone()
        } else {
            self.settings.effective_screenshots_directory()
        };
        let fname = prep.preformatted_filename.clone().unwrap_or_else(|| {
            self.settings
                .screenshot_filename_config
                .format_filename_utc(&prep.metadata, Self::current_unix_seconds())
        });
        dir.join(fname)
    }

    pub fn prepare_tab_screenshot_snapshot(
        &mut self,
        tab_id: TabId,
        scope: ScreenshotCaptureScope,
        preferred_plugin_id: Option<&str>,
    ) -> Result<PreparedStreamScreenshot, String> {
        let Some(wid) = self.workspace.window_containing_tab(tab_id) else {
            return Err("Target tab is no longer open".to_string());
        };
        let Some(win) = self.workspace.window(wid) else {
            return Err("Target window is no longer open".to_string());
        };
        let tree = win.tab_tree();
        let Some(node) = tree.nodes.get(&tab_id) else {
            return Err("Target tab is no longer open".to_string());
        };
        let is_private = tree.is_private_window || node.is_private;
        let is_standalone = self.settings.profile().is_standalone;
        let render_width_override = self.settings.screenshot_render_width;

        match &node.kind {
            ShellTabKind::View(route) => {
                if route.plugin_id == SYSTEM_PLUGIN_ID {
                    return Err("Screenshots are only available on stream tabs".to_string());
                }
                if !self.router.as_ref().is_plugin_enabled(
                    &route.plugin_id,
                    &self.settings,
                    is_standalone,
                ) {
                    return Err("Plugin is currently disabled".to_string());
                }
                let pid = route.plugin_id.clone();
                let eff_theme = self.settings.content_colors(Some(&pid)).clone();
                let mut ctx = self.make_plugin_update_ctx(Some(wid));
                ctx.active_tab = Some(tab_id);
                ctx.is_private = is_private;
                self.router.as_mut().prepare_plugin_screenshot(
                    &self.workspace,
                    &pid,
                    ctx,
                    &mut self.media,
                    tab_id,
                    scope,
                    render_width_override,
                    eff_theme,
                )
            }
            ShellTabKind::Container => {
                if matches!(
                    node.container_view_mode,
                    ContainerViewMode::Auto | ContainerViewMode::PluginMerged
                ) {
                    if let Some(pid) = self
                        .homogeneous_container_plugin(tree, tab_id)
                        .map(|(pid, _)| pid.to_string())
                    {
                        let eff_theme = self.settings.content_colors(Some(&pid)).clone();
                        let mut ctx = self.make_plugin_update_ctx(Some(wid));
                        ctx.active_tab = Some(tab_id);
                        ctx.is_private = is_private;
                        return self.router.as_mut().prepare_plugin_screenshot(
                            &self.workspace,
                            &pid,
                            ctx,
                            &mut self.media,
                            tab_id,
                            scope,
                            render_width_override,
                            eff_theme,
                        );
                    }
                    let fallback_pid = preferred_plugin_id.map(str::to_string).or_else(|| {
                        is_standalone
                            .then(|| {
                                self.router
                                    .as_ref()
                                    .registered_ids()
                                    .into_iter()
                                    .find(|pid| *pid != SYSTEM_PLUGIN_ID)
                                    .map(str::to_string)
                            })
                            .flatten()
                    });
                    if let Some(pid) = fallback_pid {
                        let eff_theme = self.settings.content_colors(Some(&pid)).clone();
                        let mut ctx = self.make_plugin_update_ctx(Some(wid));
                        ctx.active_tab = Some(tab_id);
                        ctx.is_private = is_private;
                        if let Ok(prep) = self.router.as_mut().prepare_plugin_screenshot(
                            &self.workspace,
                            &pid,
                            ctx,
                            &mut self.media,
                            tab_id,
                            scope,
                            render_width_override,
                            eff_theme,
                        ) {
                            return Ok(prep);
                        }
                    }
                }
                self.prepare_unified_feed_screenshot(wid, tab_id, scope)
            }
            ShellTabKind::Blank => Err("Blank tabs have no cards to screenshot".to_string()),
        }
    }

    fn prepare_unified_feed_screenshot(
        &mut self,
        wid: RuntimeWindowId,
        container_id: TabId,
        scope: ScreenshotCaptureScope,
    ) -> Result<PreparedStreamScreenshot, String> {
        let Some((folder_title, is_private, win_geom, sidebar_w, all_items, mut stub_reasons)) =
            self.workspace.window(wid).and_then(|win| {
                let tree = win.tab_tree();
                let node = tree.nodes.get(&container_id)?;
                let is_priv = tree.is_private_window || node.is_private;
                let (items, stubs) =
                    self.collect_unfiltered_sorted_unified_feed_items_with_stubs(tree, container_id);
                let sw = if win.geometry.sidebar_visible {
                    self.sidebar_width(wid)
                } else {
                    0.0
                };
                Some((node.title.clone(), is_priv, win.geometry, sw, items, stubs))
            })
        else {
            return Err("Unified Feed container is no longer open".to_string());
        };
        if all_items.is_empty() {
            return Err("Unified Feed has no cards to screenshot".to_string());
        }

        let (card_width_mode, max_card_width) =
            self.effective_unified_feed_card_width(wid, container_id);
        let uf_stream = self
            .unified_feeds
            .entry_or_default(container_id, is_private)
            .clone();

        let target_items: Vec<FeedItem> = match scope {
            ScreenshotCaptureScope::FullStream => {
                if uf_stream.is_selected_only() {
                    all_items
                        .into_iter()
                        .filter(|it| uf_stream.is_card_selected(it.stable_u64_key()))
                        .collect()
                } else {
                    all_items
                }
            }
            ScreenshotCaptureScope::SelectedOrFocused => {
                if uf_stream.selected_count() > 0 {
                    all_items
                        .into_iter()
                        .filter(|it| uf_stream.is_card_selected(it.stable_u64_key()))
                        .collect()
                } else {
                    let vis_items: Vec<FeedItem> = if uf_stream.is_selected_only() {
                        all_items
                            .into_iter()
                            .filter(|it| uf_stream.is_card_selected(it.stable_u64_key()))
                            .collect()
                    } else {
                        all_items
                    };
                    let idx = uf_stream
                        .focused_idx
                        .min(vis_items.len().saturating_sub(1));
                    vis_items.get(idx).cloned().into_iter().collect()
                }
            }
        };
        if target_items.is_empty() {
            return Err("No cards matched screenshot selection".to_string());
        }

        let content_w = (win_geom.width - sidebar_w).max(360.0);
        let render_width = scry_core::normalize_screenshot_render_width(
            self.settings.screenshot_render_width,
        )
        .map(|px| px as f32)
        .unwrap_or_else(|| {
            if uf_stream.viewport_width > 200.0 {
                uf_stream.viewport_width
            } else {
                content_w
            }
        });
        let render_height = if uf_stream.viewport_height > 120.0 {
            uf_stream.viewport_height
        } else {
            win_geom.height.max(480.0)
        };
        let item_ids: Vec<u64> = target_items
            .iter()
            .map(FeedItem::stable_u64_key)
            .collect();
        stub_reasons.retain(|k, _| {
            !uf_stream.is_filter_stub_expanded(*k) && item_ids.contains(k)
        });
        let crop_to_content_width = matches!(
            card_width_mode,
            scry_core::CardWidthMode::Tight | scry_core::CardWidthMode::Fixed
        ) && self.settings.screenshot_render_width.is_none();
        let job = UnifiedFeedScreenshotJob {
            container_id,
            items: target_items,
            collapsed_stub_reasons: stub_reasons,
            stream: uf_stream,
            render_width,
            render_height,
            font_scale: self.settings.ui_scale
                * self.settings.shell_settings().effective_post_font_scale(),
            card_width_mode,
            max_card_width,
            crop_to_content_width,
            effective_theme: self.settings.global_colors().clone(),
            is_private,
        };
        Ok(PreparedStreamScreenshot {
            plugin_id: UNIFIED_FEED_SCREENSHOT_PLUGIN_ID.to_string(),
            tab_id: container_id,
            is_private,
            metadata: ScreenshotFilenameContext {
                plugin: "feed".to_string(),
                site: "scry".to_string(),
                collection: "feed".to_string(),
                stream: container_id.to_string(),
                author: String::new(),
                title: folder_title,
                mode: "unified-feed".to_string(),
                scope,
                item_ids,
                is_container: true,
            },
            preformatted_filename: None,
            archive_screenshots_dir: None,
            payload: Box::new(job),
        })
    }

    pub(super) fn start_save_screenshot_as_internal(
        &mut self,
        tab_id: TabId,
        preferred_plugin_id: Option<&str>,
    ) -> HostEffects {
        let prep = match self.prepare_tab_screenshot_snapshot(
            tab_id,
            ScreenshotCaptureScope::SelectedOrFocused,
            preferred_plugin_id,
        ) {
            Ok(p) => p,
            Err(err) => {
                let seq = self.next_screenshot_seq;
                self.next_screenshot_seq = self.next_screenshot_seq.saturating_add(1);
                let msg = err.to_string();
                if let Some(pid) = preferred_plugin_id {
                    self.router
                        .as_mut()
                        .notify_plugin_screenshot_status(pid, tab_id, Some(&msg), false);
                }
                self.tab_toasts.insert(
                    tab_id,
                    super::TabToastEntry {
                        toast: scry_core::TabToast::error(msg),
                        expires_at: Some(Instant::now() + Duration::from_secs(3)),
                        seq,
                    },
                );
                return HostEffects::none();
            }
        };

        if let Some(staged) = self.staged_save_screenshot_path.take() {
            return self.enqueue_prepared_screenshot(prep, Some(staged));
        }

        let default_path = self.resolve_screenshot_default_path(&prep);
        if self.settings.profile().is_sandboxed || !self.capabilities.native_file_dialogs {
            return self.enqueue_prepared_screenshot(prep, Some(default_path));
        }

        let mut fx = HostEffects::none();
        fx.settings_pickers.push(SettingsPickerKind::SaveScreenshotAs {
            tab_id,
            default_path,
        });
        fx
    }

    pub(super) fn start_tab_screenshot_internal(
        &mut self,
        tab_id: TabId,
        scope: ScreenshotCaptureScope,
        explicit_dest: Option<PathBuf>,
        preferred_plugin_id: Option<&str>,
    ) -> HostEffects {
        match self.prepare_tab_screenshot_snapshot(tab_id, scope, preferred_plugin_id) {
            Ok(prep) => self.enqueue_prepared_screenshot(prep, explicit_dest),
            Err(err) => {
                let seq = self.next_screenshot_seq;
                self.next_screenshot_seq = self.next_screenshot_seq.saturating_add(1);
                let msg = err.to_string();
                if let Some(pid) = preferred_plugin_id {
                    self.router
                        .as_mut()
                        .notify_plugin_screenshot_status(pid, tab_id, Some(&msg), false);
                }
                self.tab_toasts.insert(
                    tab_id,
                    super::TabToastEntry {
                        toast: scry_core::TabToast::error(msg),
                        expires_at: Some(Instant::now() + Duration::from_secs(3)),
                        seq,
                    },
                );
                HostEffects::none()
            }
        }
    }

    pub(super) fn enqueue_prepared_screenshot(
        &mut self,
        prep: PreparedStreamScreenshot,
        explicit_dest: Option<PathBuf>,
    ) -> HostEffects {
        let seq = self.next_screenshot_seq;
        self.next_screenshot_seq = self.next_screenshot_seq.saturating_add(1);
        let tab_id = prep.tab_id;
        let is_private = prep.is_private;

        let (save_to_disk, copy_to_clipboard) = if explicit_dest.is_some() {
            (true, false)
        } else if is_private {
            // PrivateTab safety: NEVER auto-write screenshots to disk!
            (false, self.settings.screenshot_copy_to_clipboard)
        } else {
            (
                self.settings.screenshot_save_to_disk,
                self.settings.screenshot_copy_to_clipboard,
            )
        };

        if !save_to_disk && !copy_to_clipboard {
            let msg = if is_private {
                "Enable Copy to Clipboard or use Save Screenshot As… in Private Tabs".to_string()
            } else {
                "Screenshot outputs are disabled in Settings → Screenshots".to_string()
            };
            self.router.as_mut().notify_plugin_screenshot_status(
                &prep.plugin_id,
                tab_id,
                Some(&msg),
                false,
            );
            self.tab_toasts.insert(
                tab_id,
                super::TabToastEntry {
                    toast: scry_core::TabToast::warning(msg),
                    expires_at: Some(Instant::now() + Duration::from_secs(3)),
                    seq,
                },
            );
            return HostEffects::none();
        }

        if !self.capabilities.offscreen_capture {
            let msg = "Offscreen screenshot capture disabled by host capabilities".to_string();
            self.router.as_mut().notify_plugin_screenshot_status(
                &prep.plugin_id,
                tab_id,
                Some(&msg),
                false,
            );
            self.tab_toasts.insert(
                tab_id,
                super::TabToastEntry {
                    toast: scry_core::TabToast::warning(msg),
                    expires_at: Some(Instant::now() + Duration::from_secs(3)),
                    seq,
                },
            );
            return HostEffects::none();
        }

        let private_epoch = self.private_screenshot_epoch.load(Ordering::Acquire);
        if is_private && copy_to_clipboard {
            self.clipboard_holds_private_screenshot = true;
        }
        self.tab_toasts.insert(
            tab_id,
            super::TabToastEntry {
                toast: scry_core::TabToast::progress("Capturing screenshot..."),
                expires_at: None,
                seq,
            },
        );
        self.router.as_mut().notify_plugin_screenshot_status(
            &prep.plugin_id,
            tab_id,
            Some("Capturing screenshot..."),
            true,
        );

        let target_dest = explicit_dest.or_else(|| {
            save_to_disk.then(|| self.resolve_screenshot_default_path(&prep))
        });
        let epoch_arc = Arc::clone(&self.private_screenshot_epoch);
        let plugin_id = prep.plugin_id;
        let pid_for_cb = plugin_id.clone();
        let req = PluginScreenshotRequest {
            tab_id: Some(tab_id),
            payload: prep.payload,
            on_complete: Box::new(move |res| {
                if is_private && epoch_arc.load(Ordering::Acquire) != private_epoch {
                    return RouterMessage::new(
                        SYSTEM_PLUGIN_ID,
                        ShellScreenshotCompletion {
                            seq,
                            plugin_id: pid_for_cb,
                            tab_id,
                            is_private,
                            private_epoch,
                            cancelled: true,
                            copy_to_clipboard,
                            saved_path: None,
                            persist_err: None,
                            clipboard_rgba: None,
                            render_err: None,
                        },
                    );
                }
                match res {
                    Ok(rendered) => {
                        let mut saved_path = None;
                        let mut persist_err = None;
                        if let Some(dest) = target_dest {
                            match write_atomic_0600(&dest, &rendered.png_bytes) {
                                Ok(()) => saved_path = Some(dest),
                                Err(e) => persist_err = Some(e),
                            }
                        }
                        let clipboard_rgba = copy_to_clipboard.then_some((
                            rendered.width,
                            rendered.height,
                            rendered.rgba,
                        ));
                        RouterMessage::new(
                            SYSTEM_PLUGIN_ID,
                            ShellScreenshotCompletion {
                                seq,
                                plugin_id: pid_for_cb,
                                tab_id,
                                is_private,
                                private_epoch,
                                cancelled: false,
                                copy_to_clipboard,
                                saved_path,
                                persist_err,
                                clipboard_rgba,
                                render_err: None,
                            },
                        )
                    }
                    Err(err) => RouterMessage::new(
                        SYSTEM_PLUGIN_ID,
                        ShellScreenshotCompletion {
                            seq,
                            plugin_id: pid_for_cb,
                            tab_id,
                            is_private,
                            private_epoch,
                            cancelled: false,
                            copy_to_clipboard,
                            saved_path: None,
                            persist_err: None,
                            clipboard_rgba: None,
                            render_err: Some(err),
                        },
                    ),
                }
            }),
        };

        let mut fx = HostEffects::none();
        fx.screenshot_requests.push((plugin_id, req));
        fx
    }

    pub(super) fn finish_stream_screenshot_completion(
        &mut self,
        comp: ShellScreenshotCompletion,
    ) -> HostEffects {
        if comp.cancelled
            || (comp.is_private
                && comp.private_epoch != self.private_screenshot_epoch.load(Ordering::Acquire))
        {
            if self
                .tab_toasts
                .get(&comp.tab_id)
                .is_some_and(|entry| entry.seq == comp.seq)
            {
                self.tab_toasts.remove(&comp.tab_id);
                self.router.as_mut().notify_plugin_screenshot_status(
                    &comp.plugin_id,
                    comp.tab_id,
                    None,
                    false,
                );
            }
            return HostEffects::none();
        }

        let mut fx = HostEffects::none();
        if comp.copy_to_clipboard && comp.seq >= self.latest_clipboard_screenshot_seq {
            self.latest_clipboard_screenshot_seq = comp.seq;
            if let Some((width, height, rgba)) = comp.clipboard_rgba.clone() {
                self.clipboard_holds_private_screenshot = comp.is_private;
                let payload = ClipboardPayload::RgbaImage {
                    width,
                    height,
                    rgba,
                };
                self.sandbox_clipboard = Some(payload.clone());
                self.router
                    .as_mut()
                    .notify_plugin_screenshot_clipboard(&comp.plugin_id, &payload);
                if self.capabilities.image_clipboard {
                    fx.clipboard_writes.push(payload);
                }
            }
        }

        let latest_for_tab = self
            .latest_toast_screenshot_seq
            .get(&comp.tab_id)
            .copied()
            .unwrap_or(0);
        if comp.seq >= latest_for_tab {
            self.latest_toast_screenshot_seq
                .insert(comp.tab_id, comp.seq);
            let toast = if let Some(err) = comp.render_err.or(comp.persist_err) {
                scry_core::TabToast::error(format!("Screenshot failed: {err}"))
            } else {
                let fname = comp
                    .saved_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "screenshot.png".to_string());
                let msg = match (comp.saved_path.is_some(), comp.copy_to_clipboard) {
                    (true, true) => format!("Saved & Copied ({fname})"),
                    (true, false) => format!("Saved {fname}"),
                    (false, true) => "Copied to clipboard".to_string(),
                    (false, false) => "Screenshot complete".to_string(),
                };
                scry_core::TabToast::success(msg)
            };
            self.router.as_mut().notify_plugin_screenshot_status(
                &comp.plugin_id,
                comp.tab_id,
                Some(&toast.message),
                false,
            );
            self.tab_toasts.insert(
                comp.tab_id,
                super::TabToastEntry {
                    toast,
                    expires_at: Some(Instant::now() + Duration::from_secs(3)),
                    seq: comp.seq,
                },
            );
        }

        fx
    }
}
