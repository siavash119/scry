use std::io::Cursor;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bough_core::PluginTabStore;
use bough_runtime::{
    ClipboardPayload, ClipboardReadKind, ClipboardReadRequest, CrossUrlMode, CrossUrlRequest,
    FileDialogRequest, FocusTarget, PluginInputRole, PluginPanelAction, PluginTask,
};

use crate::core::message::{Message, QuickReplyMessage};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession};
use crate::model::session::{
    PostDestination, PostDestinationOption, PostDraft, is_thread_visible,
};
use crate::model::tab::{ChanRoute, TabId, TabKind};

pub const QUICK_REPLY_PANEL_KEY: &str = "quick_reply";

fn clean_thread_label_suffix(board_code: &str, thread_no: u64, raw: &str) -> String {
    let b = board_code.trim_matches('/');
    let trimmed = raw.trim();
    let prefix = format!("/{}/ - ", b);
    let stripped = if trimmed.len() >= prefix.len()
        && trimmed.is_char_boundary(prefix.len())
        && trimmed[..prefix.len()].eq_ignore_ascii_case(&prefix)
    {
        trimmed[prefix.len()..].trim()
    } else {
        trimmed
    };
    let num_tag = format!("#{}", thread_no);
    if stripped.is_empty() || stripped == num_tag || stripped == thread_no.to_string() {
        return String::new();
    }
    let single_line: String = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    let max_chars = 44;
    if single_line.chars().count() > max_chars {
        let mut s: String = single_line.chars().take(max_chars).collect();
        s.push('…');
        s
    } else {
        single_line
    }
}

fn format_reply_destination_label(board_code: &str, thread_no: u64, raw_title: &str) -> String {
    let b = board_code.trim_matches('/');
    let suffix = clean_thread_label_suffix(b, thread_no, raw_title);
    if suffix.is_empty() {
        format!("Reply — /{}/ #{}", b, thread_no)
    } else {
        format!("Reply — /{}/ #{} — {}", b, thread_no, suffix)
    }
}

fn format_new_thread_destination_label(board_code: &str) -> String {
    format!("New Thread — /{}/", board_code.trim_matches('/'))
}

fn encode_rgba_to_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let Some(rgba_buf) = image::RgbaImage::from_raw(width, height, rgba.to_vec()) else {
        return Err("Invalid clipboard image dimensions".to_string());
    };
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgba8(rgba_buf)
        .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .map_err(|e| format!("Failed to encode clipboard PNG: {e}"))?;
    Ok(png_bytes)
}

fn virtual_clipboard_filename() -> PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    PathBuf::from(format!("clipboard_{ts}.png"))
}

impl ChanCore {
    pub fn quick_reply_target_tab_id(topo: ChanTopology<'_>) -> Option<TabId> {
        topo.active_tab
    }

    fn open_quick_reply_panel_and_focus(out: &mut ChanOutcome, tab_id: TabId) {
        out.panel_actions.push(PluginPanelAction::OpenForTab {
            panel_key: QUICK_REPLY_PANEL_KEY.to_string(),
            tab_id,
        });
        out.focus_target = Some(FocusTarget::PluginInput {
            role: PluginInputRole::ComposerBody,
            select_all: false,
        });
    }

    fn close_quick_reply_panel_for_tab(out: &mut ChanOutcome, tab_id: TabId) {
        out.panel_actions.push(PluginPanelAction::CloseForTab {
            panel_key: QUICK_REPLY_PANEL_KEY.to_string(),
            tab_id,
        });
    }

    fn is_thread_tab_dead_or_closed(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> bool {
        if Self::is_tab_dead(topo, tab_id) {
            return true;
        }
        let Some(state) = tabs.get(tab_id) else {
            return false;
        };
        if state.is_dead() {
            return true;
        }
        state.thread_data().is_some_and(|t| {
            t.is_dead() || t.op().is_some_and(|op| op.is_archived() || op.closed == Some(1))
        })
    }

    fn thread_tab_title_hint(
        tabs: &PluginTabStore<TabSession>,
        tab_id: TabId,
        route_title: &str,
    ) -> String {
        if let Some(op) = tabs
            .get(tab_id)
            .and_then(|s| s.thread_data())
            .and_then(|t| t.op())
        {
            if let Some(sub) = op.sub.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                return sub.to_string();
            }
            let com = op.clean_comment();
            if !com.trim().is_empty() {
                return com;
            }
        }
        route_title.to_string()
    }

    pub fn available_post_destinations(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> Vec<PostDestinationOption> {
        let Some(kind) = Self::tab_kind(topo, tab_id) else {
            return Vec::new();
        };
        match kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                title,
                ..
            }) => {
                let b = board_code.trim_matches('/').to_string();
                let mut opts = Vec::with_capacity(2);
                if !self.is_thread_tab_dead_or_closed(tabs, topo, tab_id) {
                    let hint = Self::thread_tab_title_hint(tabs, tab_id, &title);
                    opts.push(PostDestinationOption {
                        destination: PostDestination::Reply {
                            board_code: b.clone(),
                            thread_no,
                        },
                        label: format_reply_destination_label(&b, thread_no, &hint),
                        is_dead: false,
                    });
                }
                opts.push(PostDestinationOption {
                    destination: PostDestination::NewThread {
                        board_code: b.clone(),
                    },
                    label: format_new_thread_destination_label(&b),
                    is_dead: false,
                });
                opts
            }
            TabKind::Container => {
                let container_state = tabs.get(tab_id);
                let mut reply_opts = Vec::new();
                let mut seen_threads = std::collections::HashSet::new();
                let mut seen_boards: Vec<String> = Vec::new();
                let push_board = |boards: &mut Vec<String>, b: &str| {
                    let clean = b.trim_matches('/').to_string();
                    if !clean.is_empty()
                        && !boards.iter().any(|existing| existing.eq_ignore_ascii_case(&clean))
                    {
                        boards.push(clean);
                    }
                };

                for (cid, route) in topo.container_children(tab_id) {
                    match route {
                        ChanRoute::Thread {
                            board_code,
                            thread_no,
                            title,
                            ..
                        } => {
                            let b = board_code.trim_matches('/').to_string();
                            push_board(&mut seen_boards, &b);

                            let closed_in_merged = container_state.is_some_and(|cs| {
                                cs.merged_posts().iter().any(|item| {
                                    item.thread_no == *thread_no
                                        && item.post.no == *thread_no
                                        && item.board_code.trim_matches('/').eq_ignore_ascii_case(&b)
                                        && (item.post.is_archived() || item.post.closed == Some(1))
                                })
                            });
                            if self.is_thread_tab_dead_or_closed(tabs, topo, cid)
                                || closed_in_merged
                            {
                                continue;
                            }
                            if seen_threads.insert((b.to_ascii_lowercase(), *thread_no)) {
                                let mut hint = Self::thread_tab_title_hint(tabs, cid, title);
                                if clean_thread_label_suffix(&b, *thread_no, &hint).is_empty()
                                    && let Some(cs) = container_state
                                    && let Some(op_item) = cs.merged_posts().iter().find(|i| {
                                        i.thread_no == *thread_no
                                            && i.post.no == *thread_no
                                            && i.board_code
                                                .trim_matches('/')
                                                .eq_ignore_ascii_case(&b)
                                    })
                                {
                                    if let Some(sub) = op_item
                                        .post
                                        .sub
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                    {
                                        hint = sub.to_string();
                                    } else {
                                        let com = op_item.post.clean_comment();
                                        if !com.trim().is_empty() {
                                            hint = com;
                                        }
                                    }
                                }
                                reply_opts.push(PostDestinationOption {
                                    destination: PostDestination::Reply {
                                        board_code: b.clone(),
                                        thread_no: *thread_no,
                                    },
                                    label: format_reply_destination_label(&b, *thread_no, &hint),
                                    is_dead: false,
                                });
                            }
                        }
                        ChanRoute::Board { board_code, .. }
                        | ChanRoute::Catalog { board_code, .. } => {
                            push_board(&mut seen_boards, board_code);
                        }
                        _ => {}
                    }
                }

                for b in seen_boards {
                    reply_opts.push(PostDestinationOption {
                        destination: PostDestination::NewThread {
                            board_code: b.clone(),
                        },
                        label: format_new_thread_destination_label(&b),
                        is_dead: false,
                    });
                }
                reply_opts
            }
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                let b = board_code.trim_matches('/').to_string();
                let mut opts = vec![PostDestinationOption {
                    destination: PostDestination::NewThread {
                        board_code: b.clone(),
                    },
                    label: format_new_thread_destination_label(&b),
                    is_dead: false,
                }];
                if let Some(state) = tabs.get(tab_id)
                    && let Some(index) = state.board_data()
                {
                    for t in &index.threads {
                        if !is_thread_visible(t, &b, state.search_filter(), &self.compiled_filters)
                        {
                            continue;
                        }
                        let Some(op) = t.op() else {
                            continue;
                        };
                        if op.is_archived() || op.closed == Some(1) {
                            continue;
                        }
                        let hint = op
                            .sub
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| op.clean_comment());
                        opts.push(PostDestinationOption {
                            destination: PostDestination::Reply {
                                board_code: b.clone(),
                                thread_no: op.no,
                            },
                            label: format_reply_destination_label(&b, op.no, &hint),
                            is_dead: false,
                        });
                    }
                }
                opts
            }
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                let b = board_code.trim_matches('/').to_string();
                let mut opts = vec![PostDestinationOption {
                    destination: PostDestination::NewThread {
                        board_code: b.clone(),
                    },
                    label: format_new_thread_destination_label(&b),
                    is_dead: false,
                }];
                if let Some(state) = tabs.get(tab_id) {
                    for ct in state.visible_catalog_threads(&b, &self.compiled_filters) {
                        if ct.is_closed() {
                            continue;
                        }
                        let hint = ct
                            .sub
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| ct.clean_com().to_string());
                        opts.push(PostDestinationOption {
                            destination: PostDestination::Reply {
                                board_code: b.clone(),
                                thread_no: ct.no,
                            },
                            label: format_reply_destination_label(&b, ct.no, &hint),
                            is_dead: false,
                        });
                    }
                }
                opts
            }
            _ => Vec::new(),
        }
    }

    pub fn default_post_destination(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> Option<PostDestination> {
        let opts = self.available_post_destinations(tabs, topo, tab_id);
        if opts.is_empty() {
            return None;
        }
        if matches!(Self::tab_kind(topo, tab_id), Some(TabKind::Container))
            && let Some(state) = tabs.get(tab_id)
            && let Some((_post, focused_thread_no, focused_board)) =
                state.focused_post_with_context(&TabKind::Container, &self.compiled_filters)
        {
            let target = PostDestination::Reply {
                board_code: focused_board,
                thread_no: focused_thread_no,
            };
            if let Some(found) = opts.iter().find(|o| o.destination.same_target(&target)) {
                return Some(found.destination.clone());
            }
        }
        opts.first().map(|o| o.destination.clone())
    }

    pub fn view_post_destinations(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> (Vec<PostDestinationOption>, Option<PostDestinationOption>) {
        let mut options = self.available_post_destinations(tabs, topo, tab_id);
        let desired = tabs
            .get(tab_id)
            .and_then(|s| s.draft().destination.clone())
            .or_else(|| self.default_post_destination(tabs, topo, tab_id));
        let Some(dest) = desired else {
            return (options, None);
        };
        if let Some(found) = options
            .iter()
            .find(|o| o.destination.same_target(&dest))
            .cloned()
        {
            return (options, Some(found));
        }
        let dead_label = match &dest {
            PostDestination::Reply {
                board_code,
                thread_no,
            } => format!(
                "⚠ [Dead / Closed] /{}/ #{}",
                board_code.trim_matches('/'),
                thread_no
            ),
            PostDestination::NewThread { board_code } => format!(
                "⚠ [Unavailable] New Thread — /{}/",
                board_code.trim_matches('/')
            ),
        };
        let dead_opt = PostDestinationOption {
            destination: dest,
            label: dead_label,
            is_dead: true,
        };
        options.insert(0, dead_opt.clone());
        (options, Some(dead_opt))
    }

    pub(crate) fn request_you_posts_for_tab_kind(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        kind: &TabKind,
    ) -> PluginTask<Message> {
        if tabs.get(tab_id).is_some_and(|s| s.you_posts_loaded()) {
            return PluginTask::none();
        }
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        if is_private {
            let state = tabs.entry_or_default(tab_id, true);
            state.set_you_posts_loaded(true);
            state.recalculate_unread_you_count();
            self.sync_tab_unread_badges(tabs, topo, out, tab_id);
            return PluginTask::none();
        }
        match kind {
            TabKind::View(ChanRoute::Thread { board_code, .. })
            | TabKind::View(ChanRoute::Board { board_code, .. })
            | TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                let clean_b = crate::model::repository::ChanRepository::clean_board(board_code);
                if let Some(ram_you) = self.repo.get_public_board_you_posts(&clean_b) {
                    self.apply_prepared_single_board_you_posts(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        &clean_b,
                        Some(ram_you),
                    );
                    PluginTask::none()
                } else {
                    crate::core::tasks::fetch_you_posts_for_tab(
                        self.repo.scoped(false),
                        tab_id,
                        kind.clone(),
                        Vec::new(),
                    )
                }
            }
            TabKind::Container => {
                let children = Self::collect_child_threads(topo, tab_id);
                let mut ram_maps = std::collections::HashMap::new();
                let mut all_boards_in_ram = true;
                for child in &children {
                    if child.is_private {
                        continue;
                    }
                    let cb =
                        crate::model::repository::ChanRepository::clean_board(&child.board_code);
                    if cb.is_empty() {
                        continue;
                    }
                    if let Some(bm) = self.repo.get_public_board_you_posts(&cb) {
                        ram_maps.insert(cb, bm);
                    } else {
                        all_boards_in_ram = false;
                        break;
                    }
                }
                if all_boards_in_ram {
                    self.apply_prepared_multi_board_you_posts(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        Some(ram_maps),
                    );
                    PluginTask::none()
                } else {
                    crate::core::tasks::fetch_you_posts_for_tab(
                        self.repo.scoped(false),
                        tab_id,
                        TabKind::Container,
                        children,
                    )
                }
            }
            _ => {
                let state = tabs.entry_or_default(tab_id, false);
                state.set_you_posts_loaded(true);
                state.recalculate_unread_you_count();
                self.sync_tab_unread_badges(tabs, topo, out, tab_id);
                PluginTask::none()
            }
        }
    }

    pub(crate) fn apply_prepared_single_board_you_posts(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        board_code: &str,
        board_you_posts: Option<std::collections::HashMap<u64, String>>,
    ) {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        if is_private {
            let state = tabs.entry_or_default(tab_id, true);
            state.set_you_posts_loaded(true);
            state.recalculate_unread_you_count();
            self.sync_tab_unread_badges(tabs, topo, out, tab_id);
            return;
        }
        let Some(db_you) = board_you_posts else {
            let state = tabs.entry_or_default(tab_id, false);
            state.set_you_posts_loaded(true);
            state.recalculate_unread_you_count();
            self.sync_tab_unread_badges(tabs, topo, out, tab_id);
            return;
        };
        let clean_b = crate::model::repository::ChanRepository::clean_board(board_code);
        let mut per_board = std::collections::HashMap::with_capacity(1);
        per_board.insert(clean_b, db_you);
        self.apply_prepared_multi_board_you_posts(tabs, topo, out, tab_id, Some(per_board));
    }

    pub(crate) fn apply_prepared_multi_board_you_posts(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        per_board_you_posts: Option<
            std::collections::HashMap<String, std::collections::HashMap<u64, String>>,
        >,
    ) {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        if is_private {
            let state = tabs.entry_or_default(tab_id, true);
            state.set_you_posts_loaded(true);
            state.recalculate_unread_you_count();
            self.sync_tab_unread_badges(tabs, topo, out, tab_id);
            return;
        }
        let Some(per_board) = per_board_you_posts else {
            let state = tabs.entry_or_default(tab_id, false);
            state.set_you_posts_loaded(true);
            state.recalculate_unread_you_count();
            self.sync_tab_unread_badges(tabs, topo, out, tab_id);
            return;
        };
        let board_keys: Vec<String> = per_board
            .keys()
            .map(|b| crate::model::repository::ChanRepository::clean_board(b))
            .filter(|b| !b.is_empty())
            .collect();
        {
            let state = tabs.entry_or_default(tab_id, false);
            let _ = state.merge_background_you_posts(per_board);
            for cb in board_keys {
                if let Some(effective) = state.cross_board_you_posts().get(&cb) {
                    self.repo
                        .set_public_board_you_posts_arc(&cb, std::sync::Arc::clone(effective));
                }
            }
        }
        self.sync_tab_unread_badges(tabs, topo, out, tab_id);
    }

    pub(crate) fn resolve_live_posting_target(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> Result<(String, Option<u64>), String> {
        let options = self.available_post_destinations(tabs, topo, tab_id);
        if options.is_empty() {
            return Err("Posting is not available on this tab.".to_string());
        }
        let desired = tabs
            .get(tab_id)
            .and_then(|s| s.draft().destination.clone())
            .or_else(|| self.default_post_destination(tabs, topo, tab_id));
        let Some(dest) = desired else {
            return Err("Select a post destination.".to_string());
        };
        if let Some(live_opt) = options
            .iter()
            .find(|o| !o.is_dead && o.destination.same_target(&dest))
        {
            Ok((
                live_opt.destination.board_code().to_string(),
                live_opt.destination.thread_no(),
            ))
        } else {
            Err("Target thread is closed or 404. Select another destination.".to_string())
        }
    }

    pub(crate) fn sync_draft_destination_on_open(
        &self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        was_open: bool,
    ) -> bool {
        let options = self.available_post_destinations(tabs, topo, tab_id);
        if options.is_empty() {
            return false;
        }
        let default_dest = self.default_post_destination(tabs, topo, tab_id);
        let is_priv = self.is_tab_private(tabs, topo, tab_id);
        let state = tabs.entry_or_default(tab_id, is_priv);
        let needs_default = match &state.draft().destination {
            None => true,
            Some(cur) => {
                if !was_open && state.draft().is_content_empty() {
                    true
                } else if state.draft().is_content_empty() {
                    !options.iter().any(|o| o.destination.same_target(cur))
                } else {
                    false
                }
            }
        };
        if needs_default && let Some(dest) = default_dest {
            state.update_draft(|d| d.set_destination(dest));
        }
        true
    }

    pub(crate) fn prepare_quick_reply_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> PluginTask<Message> {
        if self.available_post_destinations(tabs, topo, tab_id).is_empty()
            && tabs
                .get(tab_id)
                .is_none_or(|s| s.draft().destination.is_none())
        {
            return PluginTask::none();
        }
        let default_name = self.settings.default_post_name.clone();
        let is_priv = self.is_tab_private(tabs, topo, tab_id);
        let state = tabs.entry_or_default(tab_id, is_priv);
        state.update_draft(|d| {
            if d.name.is_empty() && !default_name.is_empty() {
                d.name = default_name;
            }
        });
        PluginTask::none()
    }

    pub(crate) fn set_captcha_focus_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        focused: bool,
    ) -> PluginTask<Message> {
        let is_priv = self.is_tab_private(tabs, topo, tab_id);
        if !focused {
            let state = tabs.entry_or_default(tab_id, is_priv);
            state.update_draft(|d| {
                d.captcha_focused = false;
                d.preview_mode = false;
            });
            out.focus_target = Some(FocusTarget::PluginInput {
                role: PluginInputRole::ComposerBody,
                select_all: false,
            });
            return PluginTask::none();
        }

        let (needs_load, is_legacy_text) = {
            let state = tabs.entry_or_default(tab_id, is_priv);
            let needs_load =
                state.draft().captcha_challenge.is_none() && !state.draft().is_loading_captcha;
            let is_legacy_text = state
                .draft()
                .captcha_challenge
                .as_ref()
                .map(|c| c.tasks.is_empty() && !c.is_noop())
                .unwrap_or(false);
            if !needs_load {
                state.update_draft(|d| d.captcha_focused = true);
            }
            (needs_load, is_legacy_text)
        };

        if needs_load {
            return self.handle_quick_reply_message_for_tab(
                tabs,
                topo,
                out,
                Some(tab_id),
                QuickReplyMessage::LoadCaptcha,
            );
        }

        let role = if is_legacy_text {
            PluginInputRole::CaptchaAnswer
        } else {
            PluginInputRole::CaptchaChallenge
        };
        out.focus_target = Some(FocusTarget::PluginInput {
            role,
            select_all: false,
        });
        PluginTask::none()
    }

    pub(crate) fn toggle_post_you_on_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        post_no: u64,
    ) -> PluginTask<Message> {
        let Some(kind) = Self::tab_kind(topo, tab_id) else {
            return PluginTask::none();
        };
        let resolved = tabs
            .get(tab_id)
            .and_then(|s| s.post_with_context_by_no(&kind, post_no))
            .map(|(_p, t_no, b_code)| (b_code, t_no))
            .or(match kind {
                TabKind::View(ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                }) => Some((board_code, thread_no)),
                TabKind::View(ChanRoute::Board { board_code, .. })
                | TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                    Some((board_code, post_no))
                }
                _ => None,
            });
        let Some((board_code, thread_no)) = resolved else {
            return PluginTask::none();
        };
        let default_pwd = self.settings.deletion_password.clone();
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let clean_b = crate::model::repository::ChanRepository::clean_board(&board_code);
        let (known_current, optimistic_current) = {
            let st = tabs.entry_or_default(tab_id, is_private);
            let cur_in_tab = st.is_you_post(post_no);
            if is_private || st.you_posts_loaded() {
                (Some(cur_in_tab), cur_in_tab)
            } else if let Some(ram_arc) = self.repo.get_public_board_you_posts_arc(&clean_b) {
                let in_ram = ram_arc.contains_key(&post_no) || cur_in_tab;
                (Some(in_ram), in_ram)
            } else {
                (None, cur_in_tab)
            }
        };
        let scoped = self.repo.scoped(is_private);
        let (is_now_you, has_board_in_ram, shared_arc) = scoped.apply_user_post_toggle_in_ram(
            &board_code,
            post_no,
            optimistic_current,
            &default_pwd,
        );

        tabs.entry_or_default(tab_id, is_private)
            .apply_you_post_toggle_on_board(Some(&board_code), post_no, is_now_you, &default_pwd);
        if !is_private {
            self.propagate_public_you_post_change_in_ram(
                tabs,
                topo,
                Some(tab_id),
                &clean_b,
                post_no,
                is_now_you,
                &default_pwd,
                has_board_in_ram,
                shared_arc,
            );
        }
        self.sync_tab_unread_badges(tabs, topo, out, tab_id);

        if is_private {
            PluginTask::none()
        } else {
            PluginTask::perform(
                async move {
                    scoped
                        .persist_or_reconcile_user_post_toggle(
                            board_code,
                            thread_no,
                            post_no,
                            known_current,
                            is_now_you,
                            default_pwd,
                        )
                        .await
                },
                |maybe_reconcile| match maybe_reconcile {
                    Some((board_code, post_no, is_now_you, password)) => {
                        Message::UserPostToggleReconciled {
                            board_code,
                            post_no,
                            is_now_you,
                            password,
                        }
                    }
                    None => Message::Noop,
                },
            )
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn propagate_public_you_post_change_in_ram(
        &self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        skip_tab: Option<TabId>,
        clean_board: &str,
        post_no: u64,
        is_now_you: bool,
        password: &str,
        has_board_in_ram: bool,
        shared_arc: Option<std::sync::Arc<std::collections::HashMap<u64, String>>>,
    ) {
        let other_ids: Vec<TabId> = tabs
            .iter_live_mut()
            .filter_map(|(oid, _)| (Some(oid) != skip_tab).then_some(oid))
            .collect();
        for other_id in other_ids {
            if self.is_tab_private(tabs, topo, other_id) {
                continue;
            }
            let matches_board = match Self::tab_kind(topo, other_id) {
                Some(TabKind::View(ChanRoute::Thread {
                    board_code: ref b, ..
                }))
                | Some(TabKind::View(ChanRoute::Board {
                    board_code: ref b, ..
                }))
                | Some(TabKind::View(ChanRoute::Catalog {
                    board_code: ref b, ..
                })) => b.eq_ignore_ascii_case(clean_board),
                Some(TabKind::Container) => Self::collect_child_threads(topo, other_id)
                    .iter()
                    .any(|c| c.board_code.eq_ignore_ascii_case(clean_board)),
                _ => false,
            };
            if let Some(state) = tabs.get_mut(other_id) {
                if matches_board {
                    state.apply_you_post_toggle_on_board(
                        Some(clean_board),
                        post_no,
                        is_now_you,
                        password,
                    );
                    if !has_board_in_ram {
                        state.set_you_posts_loaded(false);
                    }
                } else {
                    state.update_cross_board_you_post(
                        clean_board,
                        post_no,
                        is_now_you.then(|| password.to_string()),
                        shared_arc.clone(),
                    );
                }
            }
        }
    }

    pub(crate) fn handle_quick_reply_message(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        msg: QuickReplyMessage,
    ) -> PluginTask<Message> {
        let target_opt = Self::quick_reply_target_tab_id(topo);
        self.handle_quick_reply_message_for_tab(tabs, topo, out, target_opt, msg)
    }

    pub(crate) fn handle_quick_reply_message_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        target_opt: Option<TabId>,
        msg: QuickReplyMessage,
    ) -> PluginTask<Message> {
        let Some(target_id) = target_opt.or_else(|| Self::quick_reply_target_tab_id(topo)) else {
            return PluginTask::none();
        };
        let is_priv = self.is_tab_private(tabs, topo, target_id);

        match msg {
            QuickReplyMessage::Open => {
                let was_open = tabs.get(target_id).is_some_and(|s| s.draft().is_open);
                if !self.sync_draft_destination_on_open(tabs, topo, target_id, was_open) {
                    return PluginTask::none();
                }
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.is_open = true;
                    d.captcha_focused = false;
                });
                let prep_task = self.prepare_quick_reply_for_tab(tabs, topo, target_id);
                Self::open_quick_reply_panel_and_focus(out, target_id);
                prep_task
            }
            QuickReplyMessage::ToggleOpen => {
                let was_open = tabs
                    .get(target_id)
                    .is_some_and(|s| s.draft().is_open && !s.draft().is_collapsed);
                if !was_open
                    && !self.sync_draft_destination_on_open(tabs, topo, target_id, false)
                {
                    return PluginTask::none();
                }
                let default_name = self.settings.default_post_name.clone();
                let is_now_open = tabs
                    .entry_or_default(target_id, is_priv)
                    .toggle_quick_reply(&default_name);
                if is_now_open {
                    tabs.entry_or_default(target_id, is_priv)
                        .update_draft(|d| d.captcha_focused = false);
                    let prep_task = self.prepare_quick_reply_for_tab(tabs, topo, target_id);
                    Self::open_quick_reply_panel_and_focus(out, target_id);
                    prep_task
                } else {
                    tabs.entry_or_default(target_id, is_priv)
                        .update_draft(|d| d.captcha_focused = false);
                    Self::close_quick_reply_panel_for_tab(out, target_id);
                    PluginTask::none()
                }
            }
            QuickReplyMessage::Close => {
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.is_open = false;
                    d.captcha_focused = false;
                });
                Self::close_quick_reply_panel_for_tab(out, target_id);
                PluginTask::none()
            }
            QuickReplyMessage::ToggleKeepOpen => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.keep_open = !d.keep_open);
                PluginTask::none()
            }
            QuickReplyMessage::DestinationChanged(dest) => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.set_destination(dest));
                PluginTask::none()
            }
            QuickReplyMessage::TogglePreviewMode => {
                let is_edit = tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.preview_mode = !d.preview_mode;
                    !d.preview_mode
                });
                if is_edit {
                    out.focus_target = Some(FocusTarget::PluginInput {
                        role: PluginInputRole::ComposerBody,
                        select_all: false,
                    });
                }
                PluginTask::none()
            }
            QuickReplyMessage::SetPreviewMode(preview) => {
                let is_edit = tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.preview_mode = preview;
                    !d.preview_mode
                });
                if is_edit {
                    out.focus_target = Some(FocusTarget::PluginInput {
                        role: PluginInputRole::ComposerBody,
                        select_all: false,
                    });
                }
                PluginTask::none()
            }
            QuickReplyMessage::NameChanged(val) => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.name = val);
                PluginTask::none()
            }
            QuickReplyMessage::OptionsChanged(val) => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.options = val);
                PluginTask::none()
            }
            QuickReplyMessage::ToggleSage => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.toggle_sage());
                PluginTask::none()
            }
            QuickReplyMessage::SubjectChanged(val) => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.subject = val);
                PluginTask::none()
            }
            QuickReplyMessage::ToggleShowSubject => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.show_subject = !d.show_subject);
                PluginTask::none()
            }
            QuickReplyMessage::CommentChanged(val) => {
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.comment = val;
                    if let Some((a, b)) = d.comment_cursor {
                        d.set_comment_cursor_bytes(a, b);
                    }
                });
                PluginTask::none()
            }
            QuickReplyMessage::CommentCursorChanged {
                start_byte,
                end_byte,
            } => {
                tabs.entry_or_default(target_id, is_priv)
                    .sync_draft_from_editor(None, start_byte, end_byte);
                PluginTask::none()
            }
            QuickReplyMessage::AppendCommentNewline => {
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.insert_at_comment_cursor("\n");
                    d.preview_mode = false;
                });
                out.focus_target = Some(FocusTarget::PluginInput {
                    role: PluginInputRole::ComposerBody,
                    select_all: false,
                });
                PluginTask::none()
            }
            QuickReplyMessage::QuotePost(post_no) => {
                let resolved_ctx = Self::tab_kind(topo, target_id).and_then(|kind| {
                    tabs.get(target_id)
                        .and_then(|s| s.post_with_context_by_no(&kind, post_no))
                        .map(|(_p, t_no, b_code)| (b_code, t_no))
                        .or(match kind {
                            TabKind::View(ChanRoute::Thread {
                                board_code,
                                thread_no,
                                ..
                            }) => Some((board_code, thread_no)),
                            _ => None,
                        })
                });
                let (board_code, thread_no) = resolved_ctx.unwrap_or_default();
                self.handle_quick_reply_message_for_tab(
                    tabs,
                    topo,
                    out,
                    Some(target_id),
                    QuickReplyMessage::QuotePostWithContext {
                        board_code,
                        thread_no,
                        post_no,
                    },
                )
            }
            QuickReplyMessage::QuotePostWithContext {
                board_code,
                thread_no,
                post_no,
            } => {
                let opts = self.available_post_destinations(tabs, topo, target_id);
                if opts.is_empty() {
                    return PluginTask::none();
                }
                let default_dest = self.default_post_destination(tabs, topo, target_id);
                let default_name = self.settings.default_post_name.clone();
                let reply_candidate = PostDestination::Reply {
                    board_code: board_code.trim_matches('/').to_string(),
                    thread_no,
                };
                let effective_thread_no = if opts
                    .iter()
                    .any(|o| o.destination.same_target(&reply_candidate))
                {
                    thread_no
                } else {
                    0
                };
                {
                    let state = tabs.entry_or_default(target_id, is_priv);
                    let auto_set = !state.draft().is_open || state.draft().is_content_empty();
                    if (state.draft().destination.is_none()
                        || (auto_set && effective_thread_no == 0))
                        && let Some(dest) = default_dest
                    {
                        state.update_draft(|d| d.set_destination(dest));
                    }
                    state.quote_post_with_context_into_draft(
                        post_no,
                        &board_code,
                        effective_thread_no,
                        None,
                        &default_name,
                    );
                    state.update_draft(|d| d.captcha_focused = false);
                }
                let prep_task = self.prepare_quick_reply_for_tab(tabs, topo, target_id);
                Self::open_quick_reply_panel_and_focus(out, target_id);
                prep_task
            }
            QuickReplyMessage::FilePathChanged(path_str) => {
                let trimmed = path_str.trim();
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.clipboard_image_png = None;
                    if trimmed.is_empty() {
                        d.file_path = None;
                    } else {
                        d.file_path = Some(PathBuf::from(trimmed));
                    }
                });
                PluginTask::none()
            }
            QuickReplyMessage::BrowseFile => {
                let start = tabs
                    .get(target_id)
                    .and_then(|s| s.draft().file_path.clone());
                out.file_dialogs.push(FileDialogRequest::open_file(
                    "Select Media Attachment",
                    start,
                    "Media Files",
                    ["png", "jpg", "jpeg", "gif", "webp", "webm", "mp4", "pdf"],
                    move |path_opt| {
                        Message::QuickReplyForTab(
                            target_id,
                            QuickReplyMessage::FilePicked(path_opt),
                        )
                    },
                ));
                PluginTask::none()
            }
            QuickReplyMessage::FilePicked(path_opt) => {
                if let Some(p) = path_opt {
                    tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                        d.clipboard_image_png = None;
                        d.file_path = Some(p);
                    });
                }
                PluginTask::none()
            }
            QuickReplyMessage::ClearAttachment => {
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.file_path = None;
                    d.clipboard_image_png = None;
                });
                PluginTask::none()
            }
            QuickReplyMessage::ToggleSpoiler(val) => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.spoiler = val);
                PluginTask::none()
            }
            QuickReplyMessage::ToggleRandomizeFilename(val) => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.randomize_filename = val);
                PluginTask::none()
            }
            QuickReplyMessage::ClipboardPngPicked(png_bytes) => {
                if !png_bytes.is_empty() {
                    tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                        d.clipboard_image_png = Some(png_bytes);
                        d.file_path = Some(virtual_clipboard_filename());
                        d.status_info = Some("✓ Attached image from clipboard".to_string());
                    });
                }
                PluginTask::none()
            }
            QuickReplyMessage::PasteClipboardImage => {
                if self.plugin_ctx.as_ref().is_some_and(|c| c.is_sandboxed)
                    && let Some(ClipboardPayload::RgbaImage {
                        width,
                        height,
                        ref rgba,
                    }) = self.last_clipboard_payload
                    && let Ok(png_bytes) = encode_rgba_to_png(width, height, rgba)
                {
                    tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                        d.clipboard_image_png = Some(png_bytes);
                        d.file_path = Some(virtual_clipboard_filename());
                        d.status_info = Some("✓ Attached image from clipboard".to_string());
                    });
                    return PluginTask::none();
                }
                out.clipboard_reads.push(ClipboardReadRequest::new(
                    ClipboardReadKind::Image,
                    move |data| {
                        if let Some(png_bytes) = data.image_png {
                            Message::QuickReplyForTab(
                                target_id,
                                QuickReplyMessage::ClipboardPngPicked(png_bytes),
                            )
                        } else {
                            Message::Noop
                        }
                    },
                ));
                PluginTask::none()
            }
            QuickReplyMessage::PasteOrAttachClipboard => {
                if self.plugin_ctx.as_ref().is_some_and(|c| c.is_sandboxed)
                    && let Some(ref payload) = self.last_clipboard_payload
                {
                    return match payload {
                        ClipboardPayload::RgbaImage { .. } => self
                            .handle_quick_reply_message_for_tab(
                                tabs,
                                topo,
                                out,
                                Some(target_id),
                                QuickReplyMessage::PasteClipboardImage,
                            ),
                        _ => PluginTask::none(),
                    };
                }
                out.clipboard_reads.push(ClipboardReadRequest::new(
                    ClipboardReadKind::Text,
                    move |data| {
                        let txt = data.text.filter(|s| !s.is_empty());
                        Message::QuickReplyForTab(
                            target_id,
                            QuickReplyMessage::ClipboardTextCheckedForPaste(txt),
                        )
                    },
                ));
                PluginTask::none()
            }
            QuickReplyMessage::ClipboardTextCheckedForPaste(txt_opt) => {
                if txt_opt.is_none() {
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::PasteClipboardImage,
                    );
                }
                PluginTask::none()
            }
            QuickReplyMessage::SetCaptchaFocus(focused) => {
                self.set_captcha_focus_for_tab(tabs, topo, out, target_id, focused)
            }
            QuickReplyMessage::ToggleCaptchaFocus => {
                let is_currently_focused = tabs
                    .get(target_id)
                    .map(|s| s.draft().captcha_focused)
                    .unwrap_or(false);
                self.set_captcha_focus_for_tab(tabs, topo, out, target_id, !is_currently_focused)
            }
            QuickReplyMessage::CaptchaPrevTask => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.prev_captcha_task());
                PluginTask::none()
            }
            QuickReplyMessage::CaptchaNextTask => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.next_captcha_task());
                PluginTask::none()
            }
            QuickReplyMessage::CaptchaMoveFocus { dx, dy } => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.move_captcha_focus(dx as isize, dy as isize));
                PluginTask::none()
            }
            QuickReplyMessage::CaptchaActivateFocused => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.activate_focused_captcha_item());
                PluginTask::none()
            }
            QuickReplyMessage::LoadCaptcha => {
                let (board_code, thread_no_opt) =
                    match self.resolve_live_posting_target(tabs, topo, target_id) {
                        Ok(target) => target,
                        Err(err_msg) => {
                            tabs.entry_or_default(target_id, is_priv)
                                .update_draft(|d| d.status_error = Some(err_msg));
                            return PluginTask::none();
                        }
                    };
                let now = Instant::now();
                if tabs
                    .entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.begin_captcha_load(now))
                    .is_err()
                {
                    return self.set_captcha_focus_for_tab(tabs, topo, out, target_id, true);
                }

                let thread_no = thread_no_opt.unwrap_or(0);
                let allow_acct = self.use_account_cookies_in_private_tabs;
                let cookie_header = self.cookie_store.shared().cookie_header_for_url(
                    &self.settings.site.captcha_url(&board_code, thread_no),
                    is_priv,
                    allow_acct,
                );
                let ticket = self.cookie_store.captcha_ticket_for_tab(is_priv, allow_acct);
                let ua = self.cookie_store.shared().user_agent_for_url_in_context(
                    &self.settings.site.captcha_url(&board_code, thread_no),
                    &self.effective_default_user_agent(),
                    is_priv,
                );
                let scoped_repo = self.repo.scoped(is_priv);
                let tab_id = target_id;
                PluginTask::perform(
                    async move {
                        scoped_repo
                            .fetch_captcha_with_ticket(
                                &board_code,
                                thread_no,
                                ticket.as_deref(),
                                &ua,
                                cookie_header.as_deref(),
                            )
                            .await
                    },
                    move |result| {
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::CaptchaLoaded { tab_id, result },
                        )
                    },
                )
            }
            QuickReplyMessage::CaptchaLoaded { tab_id, result } => {
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                if let Ok(ref challenge) = result {
                    if !tab_priv {
                        self.cookie_store.update_captcha_ticket(
                            challenge.ticket.as_deref(),
                            challenge.remove_ticket,
                        );
                    }
                    if !challenge.set_cookies.is_empty() {
                        self.cookie_store
                            .ingest_response_cookies_for_tab(&challenge.set_cookies, true, tab_priv);
                    }
                    if !tab_priv {
                        self.cookie_store.save_nonblocking(self.is_sandboxed());
                    }
                    self.settings_state.sync_cookies(&self.cookie_store);
                }
                let has_ticket = self
                    .cookie_store
                    .captcha_ticket_for_tab(tab_priv, self.use_account_cookies_in_private_tabs)
                    .is_some();
                let now = Instant::now();
                let outcome = tabs
                    .entry_or_default(tab_id, tab_priv)
                    .update_draft(|d| d.apply_captcha_loaded(result, has_ticket, now));
                match outcome {
                    Ok(Some(wait_secs)) if wait_secs > 0 => PluginTask::perform(
                        async move {
                            tokio::time::sleep(Duration::from_secs(wait_secs + 1)).await;
                        },
                        move |_| Message::QuickReplyForTab(tab_id, QuickReplyMessage::LoadCaptcha),
                    ),
                    Ok(None) => self.set_captcha_focus_for_tab(tabs, topo, out, tab_id, true),
                    _ => PluginTask::none(),
                }
            }
            QuickReplyMessage::CaptchaTaskItemClicked { task_idx, item_idx } => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.select_captcha_task_item(task_idx, item_idx));
                PluginTask::none()
            }
            QuickReplyMessage::CaptchaResponseChanged(val) => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.captcha_response = val);
                PluginTask::none()
            }
            QuickReplyMessage::CaptchaSliderChanged(val) => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.captcha_slider_offset = val.max(0.0));
                PluginTask::none()
            }
            QuickReplyMessage::Submit => {
                let (board_code, thread_no_opt) =
                    match self.resolve_live_posting_target(tabs, topo, target_id) {
                        Ok(target) => target,
                        Err(err_msg) => {
                            tabs.entry_or_default(target_id, is_priv)
                                .update_draft(|d| d.status_error = Some(err_msg));
                            return PluginTask::none();
                        }
                    };
                let is_new_thread = thread_no_opt.is_none();
                let pwd = self.settings.deletion_password.clone();

                let Some((req, subject_copy, comment_copy)) = tabs
                    .entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.prepare_submission(&board_code, thread_no_opt, &pwd))
                else {
                    return PluginTask::none();
                };

                let post_url = self.settings.site.post_url(&board_code);
                let cookie_header = self.cookie_store.shared().cookie_header_for_url(
                    &post_url,
                    is_priv,
                    self.use_account_cookies_in_private_tabs,
                );
                let ua = self
                    .cookie_store
                    .shared()
                    .user_agent_for_url_in_context(
                        &post_url,
                        &self.effective_default_user_agent(),
                        is_priv,
                    );
                let scoped_repo = self.repo.scoped(is_priv);
                let tab_id = target_id;
                PluginTask::perform(
                    async move {
                        scoped_repo
                            .submit_post(&req, &ua, cookie_header.as_deref())
                            .await
                    },
                    move |result| {
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::PostSubmitted {
                                tab_id,
                                is_new_thread,
                                password: pwd,
                                subject: subject_copy,
                                comment: comment_copy,
                                result,
                            },
                        )
                    },
                )
            }
            QuickReplyMessage::PostSubmitted {
                tab_id,
                is_new_thread,
                password,
                subject,
                comment,
                result,
            } => {
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                match result {
                    Ok(outcome) => {
                        if !outcome.set_cookies.is_empty() {
                            self.cookie_store.ingest_response_cookies_for_tab(
                                &outcome.set_cookies,
                                true,
                                tab_priv,
                            );
                            if !tab_priv {
                                self.cookie_store.save_nonblocking(self.is_sandboxed());
                            }
                            self.settings_state.sync_cookies(&self.cookie_store);
                        }

                        let mut post_tasks = Vec::new();
                        if outcome.post_no > 0 {
                            let t_no = if outcome.thread_no > 0 {
                                outcome.thread_no
                            } else {
                                outcome.post_no
                            };
                            let clean_b =
                                crate::model::repository::ChanRepository::clean_board(
                                    &outcome.board,
                                );
                            let scoped_persist = self.repo.scoped(tab_priv);
                            let (has_board_in_ram, shared_arc) =
                                scoped_persist.record_user_post_in_ram(
                                    &outcome.board,
                                    outcome.post_no,
                                    &password,
                                );
                            if !tab_priv {
                                let board_for_db = outcome.board.clone();
                                let post_no_for_db = outcome.post_no;
                                let pwd_for_db = password.clone();
                                post_tasks.push(PluginTask::perform(
                                    async move {
                                        scoped_persist
                                            .persist_user_post(
                                                board_for_db,
                                                t_no,
                                                post_no_for_db,
                                                Some(pwd_for_db),
                                            )
                                            .await
                                    },
                                    |()| Message::Noop,
                                ));
                            }
                            let other_ids: Vec<TabId> = tabs
                                .iter_live_mut()
                                .filter_map(|(oid, _)| (oid != tab_id).then_some(oid))
                                .collect();
                            for other_id in other_ids {
                                let other_priv = self.is_tab_private(tabs, topo, other_id);
                                if other_priv != tab_priv {
                                    continue;
                                }
                                let matches_board = match Self::tab_kind(topo, other_id) {
                                    Some(TabKind::View(ChanRoute::Thread {
                                        board_code, ..
                                    }))
                                    | Some(TabKind::View(ChanRoute::Board {
                                        board_code, ..
                                    }))
                                    | Some(TabKind::View(ChanRoute::Catalog {
                                        board_code, ..
                                    })) => board_code.eq_ignore_ascii_case(&outcome.board),
                                    Some(TabKind::Container) => {
                                        Self::collect_child_threads(topo, other_id)
                                            .iter()
                                            .any(|c| c.board_code.eq_ignore_ascii_case(&outcome.board))
                                    }
                                    _ => false,
                                };
                                if let Some(state) = tabs.get_mut(other_id) {
                                    if matches_board {
                                        state.record_live_you_post(
                                            Some(&outcome.board),
                                            outcome.post_no,
                                            &password,
                                        );
                                        if !tab_priv && !has_board_in_ram {
                                            state.set_you_posts_loaded(false);
                                        }
                                    } else if !tab_priv {
                                        state.update_cross_board_you_post(
                                            &clean_b,
                                            outcome.post_no,
                                            Some(password.clone()),
                                            shared_arc.clone(),
                                        );
                                    }
                                }
                            }
                        }

                        let keep_open = tabs.get(tab_id).is_some_and(|s| s.draft().keep_open);
                        tabs.entry_or_default(tab_id, tab_priv)
                            .apply_submission_outcome(Ok(&outcome), &password, keep_open);

                        if !keep_open {
                            Self::close_quick_reply_panel_for_tab(out, tab_id);
                        }
                        if is_new_thread && outcome.thread_no > 0 {
                            let title = PostDraft::format_submitted_thread_title(
                                &outcome.board,
                                outcome.thread_no,
                                &subject,
                                &comment,
                            );
                            post_tasks.push(self.open_child_thread_tab_from(
                                Some(tab_id),
                                out,
                                outcome.board,
                                outcome.thread_no,
                                title,
                            ));
                        } else {
                            let reply_board = outcome.board.clone();
                            let reply_thread_no = outcome.thread_no;
                            let is_container =
                                matches!(Self::tab_kind(topo, tab_id), Some(TabKind::Container));
                            let mut matched_threads = 0usize;
                            if reply_thread_no > 0 {
                                let (count, match_task) = self.refresh_matching_open_thread_tabs(
                                    tabs,
                                    topo,
                                    tab_id,
                                    &reply_board,
                                    reply_thread_no,
                                );
                                matched_threads = count;
                                post_tasks.push(match_task);
                            }
                            if !is_container || matched_threads == 0 {
                                post_tasks.push(self.manual_refresh_tab(tabs, topo, out, tab_id));
                            }
                        }
                        PluginTask::batch(post_tasks)
                    }
                    Err(err) => {
                        tabs.entry_or_default(tab_id, tab_priv)
                            .apply_submission_outcome(Err(err), &password, false);
                        PluginTask::none()
                    }
                }
            }
            QuickReplyMessage::OpenDeleteConfirm {
                post_no,
                board_code,
                has_file,
            } => {
                let default_pwd = self.settings.deletion_password.clone();
                let tab_kind = Self::tab_kind(topo, target_id);
                let state = tabs.entry_or_default(target_id, is_priv);
                let (actual_board, actual_has_file) = tab_kind
                    .as_ref()
                    .and_then(|k| state.post_with_context_by_no(k, post_no))
                    .map(|(p, _t_no, b_code)| (b_code, p.has_file()))
                    .unwrap_or((board_code, has_file));
                state.open_delete_confirmation(
                    post_no,
                    &actual_board,
                    actual_has_file,
                    &default_pwd,
                );
                out.focus_target = Some(FocusTarget::PluginInput {
                    role: PluginInputRole::ConfirmationSecret,
                    select_all: false,
                });
                PluginTask::none()
            }
            QuickReplyMessage::CancelDelete => {
                tabs.entry_or_default(target_id, is_priv)
                    .cancel_delete_confirmation();
                PluginTask::none()
            }
            QuickReplyMessage::DeletePasswordChanged(pwd) => {
                tabs.entry_or_default(target_id, is_priv)
                    .set_delete_password(pwd);
                PluginTask::none()
            }
            QuickReplyMessage::ConfirmDelete { image_only } => {
                let Some(req) = tabs
                    .entry_or_default(target_id, is_priv)
                    .prepare_delete_request(image_only)
                else {
                    return PluginTask::none();
                };
                let post_no = req.post_no;
                let board_code = req.board.clone();
                let actual_img_only = req.image_only;
                let del_url = self.settings.site.delete_url(&board_code);
                let cookie_header = self.cookie_store.shared().cookie_header_for_url(
                    &del_url,
                    is_priv,
                    self.use_account_cookies_in_private_tabs,
                );
                let ua = self
                    .cookie_store
                    .shared()
                    .user_agent_for_url_in_context(
                        &del_url,
                        &self.effective_default_user_agent(),
                        is_priv,
                    );
                let scoped_repo = self.repo.scoped(is_priv);
                let tab_id = target_id;
                PluginTask::perform(
                    async move {
                        scoped_repo
                            .delete_post(&req, &ua, cookie_header.as_deref())
                            .await
                    },
                    move |result| {
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::DeleteCompleted {
                                tab_id,
                                board_code,
                                post_no,
                                image_only: actual_img_only,
                                result,
                            },
                        )
                    },
                )
            }
            QuickReplyMessage::DeleteCompleted {
                tab_id,
                board_code: _,
                post_no,
                image_only,
                result,
            } => {
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                if tabs
                    .entry_or_default(tab_id, tab_priv)
                    .apply_delete_outcome(post_no, image_only, result)
                {
                    return self.manual_refresh_tab(tabs, topo, out, tab_id);
                }
                PluginTask::none()
            }
            QuickReplyMessage::ToggleYouPost { post_no, .. } => {
                self.toggle_post_you_on_tab(tabs, topo, out, target_id, post_no)
            }
            QuickReplyMessage::OpenEmailVerificationSignIn => {
                let signin_url = self.settings.site.signin_url();
                out.cross_url_actions.push(CrossUrlRequest {
                    source_tab: Some(target_id),
                    url: signin_url.clone(),
                    mode: CrossUrlMode::ForceExternal,
                });
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.status_info = Some(format!(
                        "🌐 Opened {} — after verifying your email, copy the '4chan_pass' cookie (or Request Headers) and click '📋 Paste Cookie'.",
                        signin_url
                    ));
                });
                PluginTask::none()
            }
            QuickReplyMessage::OpenBlockedFaq => {
                out.cross_url_actions.push(CrossUrlRequest {
                    source_tab: Some(target_id),
                    url: "https://www.4chan.org/faq#blocked".to_string(),
                    mode: CrossUrlMode::ForceExternal,
                });
                PluginTask::none()
            }
            QuickReplyMessage::PasteEmailVerificationFromClipboard => {
                out.clipboard_reads.push(ClipboardReadRequest::new(
                    ClipboardReadKind::Text,
                    move |data| {
                        if let Some(txt) = data.text {
                            Message::QuickReplyForTab(
                                target_id,
                                QuickReplyMessage::ImportEmailVerificationText(txt),
                            )
                        } else {
                            Message::Noop
                        }
                    },
                ));
                PluginTask::none()
            }
            QuickReplyMessage::ImportEmailVerificationText(raw_text) => {
                let (count, extracted_ua) = self
                    .cookie_store
                    .import_email_verification_or_headers_for_tab(&raw_text, is_priv);
                if count == 0 && extracted_ua.is_none() {
                    tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                        d.status_error = Some(
                            "Clipboard did not contain a valid 4chan_pass cookie or Request Headers JSON."
                                .to_string(),
                        );
                    });
                    return PluginTask::none();
                }
                if !is_priv {
                    let _ = self.cookie_store.save();
                }
                self.settings_state.sync_cookies(&self.cookie_store);
                if !is_priv
                    && let Some(ua) = extracted_ua
                {
                    self.settings.user_agent = ua.clone();
                    self.settings_state.user_agent_input = ua;
                    out.save_settings = true;
                }
                let has_4chan_pass = self.cookie_store.has_posting_cookie();
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.status_error = None;
                    d.status_info = Some(if has_4chan_pass {
                        "✓ Verified email cookie (4chan_pass) imported! Click Load CAPTCHA when ready."
                            .to_string()
                    } else {
                        format!(
                            "✓ Imported {} cookie(s)! Click Load CAPTCHA when ready.",
                            count
                        )
                    });
                });
                PluginTask::none()
            }
            QuickReplyMessage::OpenAuthSettings => {
                self.settings_state.sync_cookies(&self.cookie_store);
                out.open_settings_section = Some("chan:auth".to_string());
                PluginTask::none()
            }
        }
    }
}
