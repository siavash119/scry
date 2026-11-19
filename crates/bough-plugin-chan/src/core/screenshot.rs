//! Toolkit-free `ScreenshotPlan` target resolution, `ChanScreenshotJob`, and archive persistence.

use std::path::PathBuf;
use std::sync::Arc;

use bough_core::{CustomColors, PluginTabStore};
use bough_runtime::ClipboardPayload;

use crate::core::{ChanCore, ChanTopology};
use crate::model::api::ChanClient;
use crate::model::archive_store::ArchiveStore;
use crate::model::filter::FilterRule;
use crate::model::session::{ScreenshotPlan, ScreenshotScope, TabSession, ThreadViewMode};
use crate::model::settings::{AppSettings, PostCardWidthMode};
use crate::model::tab::{ChanRoute, TabId, TabKind};

/// Offscreen PNG screenshot result with optional persisted archive path.
#[derive(Debug, Clone)]
pub struct RenderedScreenshot {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub png_bytes: Vec<u8>,
    pub saved_path: Option<PathBuf>,
}

impl RenderedScreenshot {
    pub fn to_clipboard_payload(&self) -> ClipboardPayload {
        ClipboardPayload::RgbaImage {
            width: self.width,
            height: self.height,
            rgba: Arc::new(self.rgba.clone()),
        }
    }
}

/// Resolves the canonical destination path for saving a [`ScreenshotPlan`] according to `settings`.
pub fn resolve_screenshot_output_path(
    settings: &AppSettings,
    plan: &ScreenshotPlan,
    fallback_op_time: u64,
) -> PathBuf {
    settings.resolve_screenshot_output_path(plan, fallback_op_time)
}

/// Toolkit-free point-in-time snapshot of a tab's state, `ScreenshotPlan`, and layout settings
/// passed from [`ChanCore`] to the active frontend `PluginView::render_screenshot` rasterizer.
#[derive(Debug, Clone)]
pub struct ChanScreenshotJob {
    pub tab_id: TabId,
    pub tab_kind: TabKind,
    pub plan: ScreenshotPlan,
    pub session: TabSession,
    pub compiled_filters: Vec<FilterRule>,
    pub client: ChanClient,
    pub archive: Option<ArchiveStore>,
    pub render_width: f32,
    pub render_height: f32,
    pub font_scale: f32,
    pub op_comment_max_height: f32,
    pub post_card_width_mode: PostCardWidthMode,
    pub post_card_max_width: f32,
    pub crop_to_content_width: bool,
    pub effective_theme: CustomColors,
    pub save_dest: Option<PathBuf>,
    pub copy_to_clipboard: bool,
}

impl ChanScreenshotJob {
    /// Captures a toolkit-free [`ChanScreenshotJob`] from `core` and `tabs` for `tab_id`.
    pub fn from_tab_session(
        core: &mut ChanCore,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        scope: ScreenshotScope,
    ) -> Result<Self, String> {
        let tab_kind =
            ChanCore::tab_kind(topo, tab_id).ok_or_else(|| "Active tab not found".to_string())?;
        let tab_title = topo.tab_title(tab_id).unwrap_or_default().to_string();

        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
        ) {
            return Err("Screenshots are only supported in Thread and Container views".to_string());
        }

        let is_private = core.is_tab_private(tabs, topo, tab_id);
        let client = core.client.clone();
        let archive = core.archive_for_tab(tabs, topo, tab_id).cloned();
        let effective_theme = core.effective_theme_colors();
        let state = tabs.entry_or_default(tab_id, is_private);
        let plan = state
            .resolve_screenshot_request_with_config(
                &tab_kind,
                &tab_title,
                &core.compiled_filters,
                scope,
                &core.settings.screenshot_filename_config,
            )
            .ok_or_else(|| "No visible posts to screenshot".to_string())?;

        let fallback_op_time = state
            .thread_data()
            .and_then(|t| t.op().map(|p| p.time))
            .or_else(|| state.merged_posts().first().map(|i| i.post.time))
            .unwrap_or(0);

        let render_width = if state.viewport_width > 240.0 {
            state.viewport_width
        } else {
            960.0
        };
        let render_height = if state.viewport_height > 200.0 {
            state.viewport_height
        } else {
            900.0
        };

        let save_dest = if !is_private && core.settings.screenshot_save_to_archive {
            Some(resolve_screenshot_output_path(
                &core.settings,
                &plan,
                fallback_op_time,
            ))
        } else {
            None
        };

        let mut session = state.clone();
        session.set_focused_nested_path(None);
        session.view_mode = plan.view_mode;
        session.viewport_width = render_width;
        session.viewport_height = render_height;

        let post_card_width_mode = core.settings.post_card_width_mode;
        let post_card_max_width = core.settings.effective_post_card_max_width();
        let crop_to_content_width = post_card_width_mode != PostCardWidthMode::Expand
            && plan.view_mode != ThreadViewMode::Gallery;

        Ok(Self {
            tab_id,
            tab_kind,
            plan,
            session,
            compiled_filters: core.compiled_filters.clone(),
            client,
            archive,
            render_width,
            render_height,
            font_scale: core.settings.post_font_scale,
            op_comment_max_height: core.settings.op_comment_max_height,
            post_card_width_mode,
            post_card_max_width,
            crop_to_content_width,
            effective_theme,
            save_dest,
            copy_to_clipboard: core.settings.screenshot_copy_to_clipboard,
        })
    }

    /// Writes `raw.png_bytes` atomically to `self.save_dest` (when configured) and returns
    /// the completed [`RenderedScreenshot`].
    pub fn persist_rendered(
        &self,
        raw: bough_runtime::RenderedScreenshot,
    ) -> Result<RenderedScreenshot, String> {
        let mut saved_path = None;
        if let Some(ref dest) = self.save_dest {
            ArchiveStore::write_atomic(dest, &raw.png_bytes)?;
            saved_path = Some(dest.clone());
        }
        Ok(RenderedScreenshot {
            width: raw.width,
            height: raw.height,
            rgba: (*raw.rgba).clone(),
            png_bytes: raw.png_bytes,
            saved_path,
        })
    }
}
