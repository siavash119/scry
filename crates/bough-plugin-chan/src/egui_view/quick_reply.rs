//! Quick Reply `DockablePanel` composer, multi-layer CAPTCHA solver, and inline post-deletion
//! confirmation bar (`egui` implementation owned by Ticket `04`).

use bough_core::TabId;
use bough_egui::{EguiPalette, EguiPanelMeta, PluginSnapshot};
use bough_runtime::MediaStore;

use crate::core::{ChanCore, Message, QUICK_REPLY_PANEL_KEY, TabSession};
use crate::model::draft::DeleteConfirmationState;
use crate::model::tab::ChanRoute;

/// Computes window metadata for the Quick Reply `DockablePanel` when `panel_key == QUICK_REPLY_PANEL_KEY`.
pub(crate) fn quick_reply_panel_meta(
    _core: &ChanCore,
    snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
    target_tab: Option<TabId>,
) -> Option<EguiPanelMeta> {
    let tid = target_tab?;
    let session = snap.tab(tid)?;
    if !session.draft.is_open {
        return None;
    }
    let _ = QUICK_REPLY_PANEL_KEY;
    Some(EguiPanelMeta::new("✏ Quick Reply").with_min_size(340.0, 260.0))
}

/// Called by `ChanEguiView::ui_panel` in `egui_view/mod.rs` when `panel_key == QUICK_REPLY_PANEL_KEY`.
/// Ticket `03` stub returns `None`; Ticket `04` implements the full Quick Reply + CAPTCHA panel here.
pub(crate) fn render_quick_reply_panel(
    _ui: &mut egui::Ui,
    _core: &ChanCore,
    _snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
    _target_tab: Option<TabId>,
    _palette: &EguiPalette,
    _out_messages: &mut Vec<Message>,
) -> Option<EguiPanelMeta> {
    None
}

/// Called by `post_card.rs` when `!for_screenshot` and `session.delete_confirm` targets `post.no`.
/// Ticket `03` stub is a no-op; Ticket `04` implements the inline password + Delete Post / File Only / Cancel bar here.
pub(crate) fn render_delete_confirmation_bar(
    _ui: &mut egui::Ui,
    _confirm: &DeleteConfirmationState,
    _palette: &EguiPalette,
    _out_messages: &mut Vec<Message>,
) {
}
