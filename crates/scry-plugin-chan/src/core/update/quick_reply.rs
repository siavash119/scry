use std::io::Cursor;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use scry_core::PluginTabStore;
use scry_plugin_sdk::{
    ClipboardPayload, ClipboardReadKind, ClipboardReadRequest, CrossUrlMode, CrossUrlRequest,
    FileDialogRequest, FocusTarget, PluginInputRole, PluginPanelAction, PluginTask,
};

use crate::core::message::{Message, QuickReplyMessage};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession};
use crate::model::api::{BypassRenewOutcome, PostWriteError, SiteId};
use crate::model::draft::{
    DraftAttachment, DraftBlockBypassState, QuickReplyErrorKind, QuickReplyViewSpec,
};
use crate::model::repository::FetchedCaptchaPrompt;
use crate::model::session::{
    PostDestination, PostDestinationOption, PostDraft, is_thread_visible,
};
use crate::model::tab::{ChanRoute, TabId, TabKind};

pub const QUICK_REPLY_PANEL_KEY: &str = "quick_reply";
pub const QUICK_REPLY_MIN_WIDTH: f32 = 360.0;
pub const QUICK_REPLY_MIN_HEIGHT: f32 = 420.0;
pub const QUICK_REPLY_DEFAULT_WIDTH: f32 = 450.0;
pub const QUICK_REPLY_DEFAULT_HEIGHT: f32 = 480.0;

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

fn next_clipboard_filename(draft: &PostDraft, max_attachments: usize) -> String {
    if max_attachments <= 1
        || !draft
            .attachments
            .iter()
            .any(|a| a.display_name().eq_ignore_ascii_case("clipboard.png"))
    {
        return "clipboard.png".to_string();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("clipboard_{n}.png");
        if !draft
            .attachments
            .iter()
            .any(|a| a.display_name().eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
        n += 1;
    }
}

impl ChanCore {
    pub fn quick_reply_target_tab_id(topo: ChanTopology<'_>) -> Option<TabId> {
        topo.active_tab
    }

    pub fn open_quick_reply_target_tab_id(
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> Option<TabId> {
        if let Some(tid) = topo.active_tab
            && tabs.get(tid).is_some_and(|s| s.draft().is_open)
        {
            return Some(tid);
        }
        topo.open_panels
            .iter()
            .filter(|p| p.panel_key == QUICK_REPLY_PANEL_KEY)
            .find_map(|p| {
                let tid = p.tab_id.or(p.pinned_tab_id)?;
                tabs.get(tid)
                    .is_some_and(|s| s.draft().is_open)
                    .then_some(tid)
            })
    }

    pub fn effective_draft_site_id(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> SiteId {
        tabs.get(tab_id)
            .and_then(|s| s.draft().destination_site.clone())
            .unwrap_or_else(|| self.tab_site_id(topo, Some(tab_id)))
    }

    pub fn project_quick_reply_view_spec(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> Option<QuickReplyViewSpec> {
        let session = tabs.get(tab_id)?;
        if !session.draft().is_open {
            return None;
        }
        let (options, selected_destination) = self.view_post_destinations(tabs, topo, tab_id);
        let site_id = selected_destination
            .as_ref()
            .map(|o| o.site.clone())
            .or_else(|| session.draft().destination_site.clone())
            .unwrap_or_else(|| self.tab_site_id(topo, Some(tab_id)));
        let chan_site = self
            .settings
            .site_registry
            .get_by_id(&site_id)
            .cloned()
            .unwrap_or_else(|| self.repo.resolve_site(&site_id));
        let is_priv = self.is_tab_private(tabs, topo, tab_id);
        let has_pass = self
            .cookie_store
            .has_active_fourchan_pass_for_site(&chan_site, is_priv);
        let tab_kind = Self::tab_kind(topo, tab_id).unwrap_or(TabKind::Blank);
        let board_code_for_flags = selected_destination
            .as_ref()
            .map(|o| o.destination.board_code().to_string())
            .or_else(|| {
                session
                    .draft()
                    .destination
                    .as_ref()
                    .map(|d| d.board_code().to_string())
            })
            .unwrap_or_default();
        let mut spec = session.draft().project_view_spec(
            &chan_site,
            &self.settings.site_registry.default_site,
            &tab_kind,
            options,
            selected_destination,
            has_pass,
            Instant::now(),
        );
        spec.enable_math_tags = self.repo.board_has_math_tags_for_site(
            &chan_site.id,
            is_priv,
            &board_code_for_flags,
        );
        if chan_site.id.as_str() == crate::model::api::FOUR_CHAN_SITE_ID {
            spec.board_flag_options = self.board_flag_options_for(&board_code_for_flags).to_vec();
            if !spec.board_flag_options.is_empty() {
                spec.preferred_docked_height = (spec.preferred_docked_height + 34.0).min(800.0);
            }
            if self.settings.extra_flags_submit_enabled
                && !is_priv
                && crate::model::extra_flags::is_extra_flags_supported_board(
                    chan_site.id.as_str(),
                    &board_code_for_flags,
                )
                && let Some(sub_regions) = self.settings.extra_flags_region.get(1..)
                && !sub_regions.is_empty()
            {
                let label = sub_regions.join(" / ");
                spec.extra_flag_label = Some(label);
                spec.extra_flag_geo_required = !session.draft().is_geo_flag_selected();
                spec.extra_flag_checked = session.draft().should_send_extra_flag();
                spec.preferred_docked_height = (spec.preferred_docked_height + 24.0).min(800.0);
            }
        }
        Some(spec)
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
            TabKind::View(
                ref route @ ChanRoute::Thread {
                    ref board_code,
                    thread_no,
                    ref title,
                    ..
                },
            ) => {
                let site_id = self.route_site_id(route);
                if !self.site_supports_posting(&site_id) {
                    return Vec::new();
                }
                let b = board_code.trim_matches('/').to_string();
                let mut opts = Vec::with_capacity(2);
                if !self.is_thread_tab_dead_or_closed(tabs, topo, tab_id) {
                    let hint = Self::thread_tab_title_hint(tabs, tab_id, title);
                    opts.push(PostDestinationOption {
                        site: site_id.clone(),
                        destination: PostDestination::Reply {
                            board_code: b.clone(),
                            thread_no,
                        },
                        label: format_reply_destination_label(&b, thread_no, &hint),
                        is_dead: false,
                    });
                }
                opts.push(PostDestinationOption {
                    site: site_id,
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
                let mut seen_boards: Vec<(SiteId, String)> = Vec::new();
                let push_board = |boards: &mut Vec<(SiteId, String)>, sid: &SiteId, b: &str| {
                    let clean = b.trim_matches('/').to_string();
                    if !clean.is_empty()
                        && !boards.iter().any(|(es, eb)| {
                            es == sid && eb.eq_ignore_ascii_case(&clean)
                        })
                    {
                        boards.push((sid.clone(), clean));
                    }
                };

                for (cid, route) in topo.container_children(tab_id) {
                    let child_site = self.route_site_id(route);
                    if !self.site_supports_posting(&child_site) {
                        continue;
                    }
                    match route {
                        ChanRoute::Thread {
                            board_code,
                            thread_no,
                            title,
                            ..
                        } => {
                            let b = board_code.trim_matches('/').to_string();
                            push_board(&mut seen_boards, &child_site, &b);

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
                            if seen_threads.insert((
                                child_site.clone(),
                                b.to_ascii_lowercase(),
                                *thread_no,
                            )) {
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
                                let base_lbl = format_reply_destination_label(&b, *thread_no, &hint);
                                let lbl = self.format_site_tab_title(&child_site, &base_lbl);
                                reply_opts.push(PostDestinationOption {
                                    site: child_site,
                                    destination: PostDestination::Reply {
                                        board_code: b.clone(),
                                        thread_no: *thread_no,
                                    },
                                    label: lbl,
                                    is_dead: false,
                                });
                            }
                        }
                        ChanRoute::Board { board_code, .. }
                        | ChanRoute::Catalog { board_code, .. } => {
                            let dialect = self.repo.resolve_site(&child_site).dialect;
                            if let Some(spec) =
                                crate::model::api::BoardSpec::parse_for_dialect(board_code, dialect)
                            {
                                for bc in spec.boards() {
                                    push_board(&mut seen_boards, &child_site, bc.as_str());
                                }
                            }
                        }
                        _ => {}
                    }
                }

                for (sid, b) in seen_boards {
                    let base_lbl = format_new_thread_destination_label(&b);
                    let lbl = self.format_site_tab_title(&sid, &base_lbl);
                    reply_opts.push(PostDestinationOption {
                        site: sid,
                        destination: PostDestination::NewThread {
                            board_code: b.clone(),
                        },
                        label: lbl,
                        is_dead: false,
                    });
                }
                reply_opts
            }
            TabKind::View(ref route @ ChanRoute::Board { ref board_code, .. }) => {
                let site_id = self.route_site_id(route);
                if !self.site_supports_posting(&site_id) {
                    return Vec::new();
                }
                let dialect = self.repo.resolve_site(&site_id).dialect;
                let b = board_code.trim_matches('/').to_string();
                let mut opts = Vec::new();
                let mut new_thread_boards: Vec<String> = Vec::new();
                let push_unique_board = |vec: &mut Vec<String>, cand: &str| {
                    let clean = cand.trim().trim_matches('/');
                    if !clean.is_empty()
                        && !crate::model::api::BoardSpec::is_multiboard_code(clean)
                        && !vec.iter().any(|e| e.eq_ignore_ascii_case(clean))
                    {
                        vec.push(clean.to_string());
                    }
                };

                match crate::model::api::BoardSpec::parse_for_dialect(&b, dialect) {
                    Some(crate::model::api::BoardSpec::Multi(boards)) => {
                        for bc in boards {
                            push_unique_board(&mut new_thread_boards, bc.as_str());
                        }
                    }
                    Some(crate::model::api::BoardSpec::Overboard(_)) => {
                        if let Some(state) = tabs.get(tab_id)
                            && let Some(index) = state.board_data()
                        {
                            for t in &index.threads {
                                if let Some(op) = t.op() {
                                    push_unique_board(
                                        &mut new_thread_boards,
                                        op.effective_board(""),
                                    );
                                }
                            }
                        }
                    }
                    Some(crate::model::api::BoardSpec::Single(bc)) => {
                        push_unique_board(&mut new_thread_boards, bc.as_str());
                    }
                    None => {
                        push_unique_board(&mut new_thread_boards, &b);
                    }
                }

                for nb in new_thread_boards {
                    opts.push(PostDestinationOption {
                        site: site_id.clone(),
                        destination: PostDestination::NewThread {
                            board_code: nb.clone(),
                        },
                        label: format_new_thread_destination_label(&nb),
                        is_dead: false,
                    });
                }

                if let Some(state) = tabs.get(tab_id)
                    && let Some(index) = state.board_data()
                {
                    for t in &index.threads {
                        let Some(op) = t.op() else {
                            continue;
                        };
                        let eff_b = op.effective_board(&b).trim().trim_matches('/').to_string();
                        if eff_b.is_empty()
                            || crate::model::api::BoardSpec::is_multiboard_code(&eff_b)
                        {
                            continue;
                        }
                        if !is_thread_visible(
                            t,
                            &eff_b,
                            state.search_filter(),
                            &self.compiled_filters,
                        ) {
                            continue;
                        }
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
                            site: site_id.clone(),
                            destination: PostDestination::Reply {
                                board_code: eff_b.clone(),
                                thread_no: op.no,
                            },
                            label: format_reply_destination_label(&eff_b, op.no, &hint),
                            is_dead: false,
                        });
                    }
                }
                opts
            }
            TabKind::View(ref route @ ChanRoute::Catalog { ref board_code, .. }) => {
                let site_id = self.route_site_id(route);
                if !self.site_supports_posting(&site_id) {
                    return Vec::new();
                }
                let dialect = self.repo.resolve_site(&site_id).dialect;
                let b = board_code.trim_matches('/').to_string();
                let mut opts = Vec::new();
                let mut new_thread_boards: Vec<String> = Vec::new();
                let push_unique_board = |vec: &mut Vec<String>, cand: &str| {
                    let clean = cand.trim().trim_matches('/');
                    if !clean.is_empty()
                        && !crate::model::api::BoardSpec::is_multiboard_code(clean)
                        && !vec.iter().any(|e| e.eq_ignore_ascii_case(clean))
                    {
                        vec.push(clean.to_string());
                    }
                };

                let visible_cts = tabs
                    .get(tab_id)
                    .map(|state| state.visible_catalog_threads(&b, &self.compiled_filters))
                    .unwrap_or_default();

                match crate::model::api::BoardSpec::parse_for_dialect(&b, dialect) {
                    Some(crate::model::api::BoardSpec::Multi(boards)) => {
                        for bc in boards {
                            push_unique_board(&mut new_thread_boards, bc.as_str());
                        }
                    }
                    Some(crate::model::api::BoardSpec::Overboard(_)) => {
                        for ct in &visible_cts {
                            push_unique_board(&mut new_thread_boards, ct.effective_board(""));
                        }
                    }
                    Some(crate::model::api::BoardSpec::Single(bc)) => {
                        push_unique_board(&mut new_thread_boards, bc.as_str());
                    }
                    None => {
                        push_unique_board(&mut new_thread_boards, &b);
                    }
                }

                for nb in new_thread_boards {
                    opts.push(PostDestinationOption {
                        site: site_id.clone(),
                        destination: PostDestination::NewThread {
                            board_code: nb.clone(),
                        },
                        label: format_new_thread_destination_label(&nb),
                        is_dead: false,
                    });
                }

                for ct in visible_cts {
                    if ct.is_closed() {
                        continue;
                    }
                    let eff_b = ct.effective_board(&b).trim().trim_matches('/').to_string();
                    if eff_b.is_empty() || crate::model::api::BoardSpec::is_multiboard_code(&eff_b) {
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
                        site: site_id.clone(),
                        destination: PostDestination::Reply {
                            board_code: eff_b.clone(),
                            thread_no: ct.no,
                        },
                        label: format_reply_destination_label(&eff_b, ct.no, &hint),
                        is_dead: false,
                    });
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
        match Self::tab_kind(topo, tab_id) {
            Some(TabKind::Container) => {
                if let Some(state) = tabs.get(tab_id)
                    && let Some((post, focused_thread_no, focused_board)) =
                        state.focused_post_with_context(&TabKind::Container, &self.compiled_filters)
                {
                    let target = PostDestination::Reply {
                        board_code: focused_board,
                        thread_no: focused_thread_no,
                    };
                    if let Some(found) = opts
                        .iter()
                        .find(|o| {
                            o.destination.same_target(&target)
                                && post.site_id.as_ref().is_none_or(|ps| ps == &o.site)
                        })
                        .or_else(|| opts.iter().find(|o| o.destination.same_target(&target)))
                    {
                        return Some(found.destination.clone());
                    }
                }
            }
            Some(TabKind::View(ChanRoute::Board { ref board_code, .. }))
                if crate::model::api::BoardSpec::is_multiboard_code(board_code) =>
            {
                if let Some(state) = tabs.get(tab_id)
                    && let Some(index) = state.board_data()
                {
                    let visible: Vec<_> = index
                        .threads
                        .iter()
                        .filter(|t| {
                            let eff = t
                                .op()
                                .map_or(board_code.as_str(), |op| op.effective_board(board_code));
                            is_thread_visible(t, eff, state.search_filter(), &self.compiled_filters)
                        })
                        .collect();
                    if let Some(op) = visible.get(state.focused_idx()).and_then(|t| t.op()) {
                        let fb = op.effective_board("").trim().trim_matches('/');
                        if !fb.is_empty() && !crate::model::api::BoardSpec::is_multiboard_code(fb) {
                            let target = PostDestination::NewThread {
                                board_code: fb.to_string(),
                            };
                            if let Some(found) =
                                opts.iter().find(|o| o.destination.same_target(&target))
                            {
                                return Some(found.destination.clone());
                            }
                        }
                    }
                }
            }
            Some(TabKind::View(ChanRoute::Catalog { ref board_code, .. }))
                if crate::model::api::BoardSpec::is_multiboard_code(board_code) =>
            {
                if let Some(state) = tabs.get(tab_id) {
                    let visible = state.visible_catalog_threads(board_code, &self.compiled_filters);
                    if let Some(ct) = visible.get(state.focused_idx()) {
                        let fb = ct.effective_board("").trim().trim_matches('/');
                        if !fb.is_empty() && !crate::model::api::BoardSpec::is_multiboard_code(fb) {
                            let target = PostDestination::NewThread {
                                board_code: fb.to_string(),
                            };
                            if let Some(found) =
                                opts.iter().find(|o| o.destination.same_target(&target))
                            {
                                return Some(found.destination.clone());
                            }
                        }
                    }
                }
            }
            _ => {}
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
        let desired_site = tabs
            .get(tab_id)
            .and_then(|s| s.draft().destination_site.clone());
        if let Some(found) = options
            .iter()
            .find(|o| {
                o.destination.same_target(&dest)
                    && desired_site.as_ref().is_none_or(|ds| ds == &o.site)
            })
            .or_else(|| options.iter().find(|o| o.destination.same_target(&dest)))
            .cloned()
        {
            return (options, Some(found));
        }
        let fallback_site = desired_site.unwrap_or_else(|| self.tab_site_id(topo, Some(tab_id)));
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
            site: fallback_site,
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
                let site_id = self.tab_site_id(topo, Some(tab_id));
                if let Some(ram_you) =
                    self.repo.get_public_board_you_posts_for_site(&site_id, &clean_b)
                {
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
                        self.repo.scoped_for_site(&site_id, false),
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
                    let child_sid = if child.site.trim().is_empty() {
                        self.settings.site_registry.default_site.clone()
                    } else {
                        self.settings
                            .site_registry
                            .site_for_route_str(&child.site)
                            .id
                            .clone()
                    };
                    if let Some(bm) =
                        self.repo.get_public_board_you_posts_for_site(&child_sid, &cb)
                    {
                        ram_maps.insert((child_sid, cb), bm);
                    } else {
                        all_boards_in_ram = false;
                        break;
                    }
                }
                if all_boards_in_ram {
                    self.apply_prepared_site_board_you_posts(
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
        let site_id = self.tab_site_id(topo, Some(tab_id));
        let clean_b = crate::model::repository::ChanRepository::clean_board(board_code);
        let mut per_site_board = std::collections::HashMap::with_capacity(1);
        per_site_board.insert((site_id, clean_b), db_you);
        self.apply_prepared_site_board_you_posts(tabs, topo, out, tab_id, Some(per_site_board));
    }

    pub(crate) fn apply_prepared_site_board_you_posts(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        per_site_board_you_posts: Option<
            std::collections::HashMap<
                (SiteId, String),
                std::collections::HashMap<u64, String>,
            >,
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
        let Some(per_site_board) = per_site_board_you_posts else {
            let state = tabs.entry_or_default(tab_id, false);
            state.set_you_posts_loaded(true);
            state.recalculate_unread_you_count();
            self.sync_tab_unread_badges(tabs, topo, out, tab_id);
            return;
        };
        let keys: Vec<(SiteId, String)> = per_site_board
            .keys()
            .map(|(s, b)| {
                (
                    s.clone(),
                    crate::model::repository::ChanRepository::clean_board(b),
                )
            })
            .filter(|(_, b)| !b.is_empty())
            .collect();
        {
            let state = tabs.entry_or_default(tab_id, false);
            let _ = state.merge_site_board_you_posts(per_site_board);
            for (sid, cb) in keys {
                if let Some(effective) = state.site_board_you_posts().get(&(sid.clone(), cb.clone()))
                {
                    self.repo.set_public_board_you_posts_arc_for_site(
                        &sid,
                        &cb,
                        std::sync::Arc::clone(effective),
                    );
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
    ) -> Result<(SiteId, String, Option<u64>), String> {
        let options = self.available_post_destinations(tabs, topo, tab_id);
        if options.is_empty() {
            return Err("Posting is not available on this tab.".to_string());
        }
        let desired_site = tabs
            .get(tab_id)
            .and_then(|s| s.draft().destination_site.clone());
        let desired = tabs
            .get(tab_id)
            .and_then(|s| s.draft().destination.clone())
            .or_else(|| self.default_post_destination(tabs, topo, tab_id));
        let Some(dest) = desired else {
            return Err("Select a post destination.".to_string());
        };
        if let Some(live_opt) = options
            .iter()
            .find(|o| {
                !o.is_dead
                    && o.destination.same_target(&dest)
                    && desired_site.as_ref().is_none_or(|ds| ds == &o.site)
            })
            .or_else(|| {
                options
                    .iter()
                    .find(|o| !o.is_dead && o.destination.same_target(&dest))
            })
        {
            Ok((
                live_opt.site.clone(),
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
        let default_site = default_dest
            .as_ref()
            .and_then(|dd| {
                options
                    .iter()
                    .find(|o| o.destination.same_target(dd))
                    .map(|o| o.site.clone())
            })
            .unwrap_or_else(|| self.tab_site_id(topo, Some(tab_id)));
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
            state.update_draft(|d| d.set_destination_for_site(default_site, dest));
        } else if state.draft().destination_site.is_none() {
            state.update_draft(|d| d.destination_site = Some(default_site));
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
        let board_key = tabs
            .get(tab_id)
            .and_then(|s| s.draft().destination.as_ref())
            .map(|d| d.board_code().trim_matches('/').to_ascii_lowercase())
            .unwrap_or_default();
        let saved_flag = if !is_priv && !board_key.is_empty() {
            self.settings
                .board_selected_flags
                .get(&board_key)
                .cloned()
                .unwrap_or_default()
        } else {
            String::new()
        };
        let state = tabs.entry_or_default(tab_id, is_priv);
        state.update_draft(|d| {
            if d.name.is_empty() && !default_name.is_empty() {
                d.name = default_name;
            }
            if d.selected_board_flag.is_empty() && !saved_flag.is_empty() {
                d.selected_board_flag = saved_flag;
            }
        });
        if self.fourchan_board_flags.is_empty()
            && !self.fourchan_boards_loading
            && !self.is_sandboxed()
        {
            self.fourchan_boards_loading = true;
            let repo_4c = self.repo.for_site(&SiteId::four_chan()).scoped(is_priv);
            PluginTask::perform(
                async move {
                    let Ok(resp) = repo_4c.fetch_boards().await else {
                        return std::collections::HashMap::new();
                    };
                    let mut map = std::collections::HashMap::new();
                    for b in &resp.boards {
                        let opts = crate::model::draft::PostDraft::sorted_board_flag_options(b);
                        if !opts.is_empty() {
                            map.insert(b.board.trim_matches('/').to_ascii_lowercase(), opts);
                        }
                    }
                    map
                },
                Message::FourChanBoardFlagsLoaded,
            )
        } else {
            PluginTask::none()
        }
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

        let (needs_load, is_text_input) = {
            let state = tabs.entry_or_default(tab_id, is_priv);
            let needs_load = !state.draft().has_any_captcha_loaded()
                && !state.draft().is_loading_captcha;
            let is_text_input = state.draft().image_text_captcha.is_some()
                || state
                    .draft()
                    .captcha_challenge
                    .as_ref()
                    .map(|c| c.tasks.is_empty() && !c.is_noop())
                    .unwrap_or(false);
            if !needs_load {
                state.update_draft(|d| d.captcha_focused = true);
            }
            (needs_load, is_text_input)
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

        let role = if is_text_input {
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
            .map(|(p, t_no, b_code)| (p.site_id.clone(), b_code, t_no))
            .or(match kind {
                TabKind::View(ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                }) => Some((None, board_code, thread_no)),
                TabKind::View(ChanRoute::Board { board_code, .. })
                | TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                    Some((None, board_code, post_no))
                }
                _ => None,
            });
        let Some((post_site_opt, board_code, thread_no)) = resolved else {
            return PluginTask::none();
        };
        let site_id = post_site_opt.unwrap_or_else(|| self.tab_site_id(topo, Some(tab_id)));
        let caps = self.repo.capabilities(&site_id, Some(&board_code));
        let default_pwd = caps.cap_deletion_password(&self.settings.deletion_password);
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let clean_b = crate::model::repository::ChanRepository::clean_board(&board_code);
        let (known_current, optimistic_current) = {
            let st = tabs.entry_or_default(tab_id, is_private);
            let cur_in_tab = st
                .you_posts_for_site_board(&site_id, &clean_b)
                .is_some_and(|m| m.contains_key(&post_no))
                || (&site_id == st.active_site_id() && st.is_you_post(post_no));
            if is_private || st.you_posts_loaded() {
                (Some(cur_in_tab), cur_in_tab)
            } else if let Some(ram_arc) =
                self.repo.get_public_board_you_posts_arc_for_site(&site_id, &clean_b)
            {
                let in_ram = ram_arc.contains_key(&post_no) || cur_in_tab;
                (Some(in_ram), in_ram)
            } else {
                (None, cur_in_tab)
            }
        };
        let scoped = self.repo.scoped_for_site(&site_id, is_private);
        let (is_now_you, has_board_in_ram, shared_arc) = scoped.apply_user_post_toggle_in_ram(
            &board_code,
            post_no,
            optimistic_current,
            &default_pwd,
        );

        tabs.entry_or_default(tab_id, is_private)
            .apply_you_post_toggle_for_site(
                &site_id,
                Some(&board_code),
                post_no,
                is_now_you,
                &default_pwd,
            );
        if !is_private {
            self.propagate_public_you_post_change_in_ram(
                tabs,
                topo,
                Some(tab_id),
                &site_id,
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
            let site_for_msg = site_id;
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
                move |maybe_reconcile| match maybe_reconcile {
                    Some((board_code, post_no, is_now_you, password)) => {
                        Message::UserPostToggleReconciled {
                            site_id: site_for_msg,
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
        site_id: &SiteId,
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
            let matches_site_board = match Self::tab_kind(topo, other_id) {
                Some(TabKind::View(ref r @ ChanRoute::Thread {
                    board_code: ref b, ..
                }))
                | Some(TabKind::View(ref r @ ChanRoute::Board {
                    board_code: ref b, ..
                }))
                | Some(TabKind::View(ref r @ ChanRoute::Catalog {
                    board_code: ref b, ..
                })) => b.eq_ignore_ascii_case(clean_board) && &self.route_site_id(r) == site_id,
                Some(TabKind::Container) => Self::collect_child_threads(topo, other_id)
                    .iter()
                    .any(|c| {
                        let c_sid = if c.site.trim().is_empty() {
                            self.settings.site_registry.default_site.clone()
                        } else {
                            self.settings.site_registry.site_for_route_str(&c.site).id.clone()
                        };
                        &c_sid == site_id && c.board_code.eq_ignore_ascii_case(clean_board)
                    }),
                _ => false,
            };
            if let Some(state) = tabs.get_mut(other_id) {
                if matches_site_board {
                    state.apply_you_post_toggle_for_site(
                        site_id,
                        Some(clean_board),
                        post_no,
                        is_now_you,
                        password,
                    );
                    if !has_board_in_ram {
                        state.set_you_posts_loaded(false);
                    }
                } else {
                    state.update_cross_board_you_post_for_site(
                        site_id,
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
                if !self.guard_posting_for_tab(topo, out, target_id) {
                    return PluginTask::none();
                }
                let was_open = tabs.get(target_id).is_some_and(|s| s.draft().is_open);
                if !self.sync_draft_destination_on_open(tabs, topo, target_id, was_open) {
                    return PluginTask::none();
                }
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.is_open = true;
                    d.is_collapsed = false;
                    d.preview_mode = false;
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
                if !was_open {
                    if !self.guard_posting_for_tab(topo, out, target_id) {
                        return PluginTask::none();
                    }
                    if !self.sync_draft_destination_on_open(tabs, topo, target_id, false) {
                        return PluginTask::none();
                    }
                }
                let default_name = self.settings.default_post_name.clone();
                let is_now_open = tabs
                    .entry_or_default(target_id, is_priv)
                    .toggle_quick_reply(&default_name);
                if is_now_open {
                    tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                        d.is_collapsed = false;
                        d.preview_mode = false;
                        d.captcha_focused = false;
                    });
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
                let matched_site = self
                    .available_post_destinations(tabs, topo, target_id)
                    .into_iter()
                    .find(|o| o.destination.same_target(&dest))
                    .map(|o| o.site)
                    .unwrap_or_else(|| self.tab_site_id(topo, Some(target_id)));
                let saved_flag = if !is_priv && matched_site.as_str() == crate::model::api::FOUR_CHAN_SITE_ID {
                    let bc = dest.board_code().trim_matches('/').to_ascii_lowercase();
                    self.settings
                        .board_selected_flags
                        .get(&bc)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.set_destination_for_site(matched_site, dest);
                    d.selected_board_flag = saved_flag;
                });
                PluginTask::none()
            }
            QuickReplyMessage::DestinationOptionSelected { site, destination } => {
                let saved_flag = if !is_priv && site.as_str() == crate::model::api::FOUR_CHAN_SITE_ID {
                    let bc = destination.board_code().trim_matches('/').to_ascii_lowercase();
                    self.settings
                        .board_selected_flags
                        .get(&bc)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    d.set_destination_for_site(site, destination);
                    d.selected_board_flag = saved_flag;
                });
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
                let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                let caps = self.repo.capabilities(&target_site, None);
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.toggle_sage_for_site(&caps));
                PluginTask::none()
            }
            QuickReplyMessage::BoardFlagChanged(code) => {
                let trimmed = code.trim().to_string();
                let board_code = tabs
                    .entry_or_default(target_id, is_priv)
                    .draft()
                    .destination
                    .as_ref()
                    .map(|d| d.board_code().trim_matches('/').to_ascii_lowercase())
                    .unwrap_or_default();
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.selected_board_flag = trimmed.clone());
                if !is_priv && !board_code.is_empty() {
                    if trimmed.is_empty() || trimmed == "0" {
                        self.settings.board_selected_flags.remove(&board_code);
                    } else {
                        self.settings
                            .board_selected_flags
                            .insert(board_code, trimmed);
                    }
                    out.save_settings = true;
                }
                PluginTask::none()
            }
            QuickReplyMessage::ToggleSendExtraFlag => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.suppress_extra_flag = !d.suppress_extra_flag);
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
                if !self.guard_posting_for_tab(topo, out, target_id) {
                    return PluginTask::none();
                }
                let post_site_opt = Self::tab_kind(topo, target_id).and_then(|kind| {
                    let state = tabs.get(target_id)?;
                    if matches!(kind, TabKind::Container) {
                        let clean_b = crate::model::repository::ChanRepository::clean_board(&board_code);
                        state
                            .merged_posts()
                            .iter()
                            .find(|i| {
                                (i.post.stream_key() == post_no || i.post.no == post_no)
                                    && (thread_no == 0 || i.thread_no == thread_no)
                                    && (clean_b.is_empty()
                                        || i.board_code.eq_ignore_ascii_case(&clean_b))
                            })
                            .map(|i| i.site_id.clone())
                            .or_else(|| {
                                state
                                    .post_with_context_by_no(&kind, post_no)
                                    .and_then(|(p, _, _)| p.site_id.clone())
                            })
                            .or_else(|| {
                                (thread_no > 0).then(|| {
                                    state
                                        .merged_posts()
                                        .iter()
                                        .find(|i| {
                                            i.thread_no == thread_no
                                                && (clean_b.is_empty()
                                                    || i.board_code.eq_ignore_ascii_case(&clean_b))
                                        })
                                        .map(|i| i.site_id.clone())
                                })
                                .flatten()
                            })
                    } else {
                        state
                            .post_with_context_by_no(&kind, post_no)
                            .and_then(|(p, _, _)| p.site_id.clone())
                    }
                });
                if let Some(ref ps) = post_site_opt
                    && !self.guard_posting_for_site(out, target_id, ps)
                {
                    return PluginTask::none();
                }
                let opts = self.available_post_destinations(tabs, topo, target_id);
                if opts.is_empty() {
                    return PluginTask::none();
                }

                let resolved_board = if board_code.trim().is_empty()
                    || crate::model::api::BoardSpec::is_multiboard_code(&board_code)
                {
                    opts.iter()
                        .find(|o| {
                            o.destination.thread_no() == Some(thread_no)
                                && post_site_opt.as_ref().is_none_or(|ps| ps == &o.site)
                        })
                        .or_else(|| {
                            opts.iter()
                                .find(|o| o.destination.thread_no() == Some(thread_no))
                        })
                        .map(|o| o.destination.board_code().to_string())
                        .or_else(|| {
                            tabs.get(target_id)
                                .and_then(|s| s.board_data())
                                .and_then(|idx| {
                                    idx.threads.iter().find_map(|t| {
                                        let op = t.op()?;
                                        (op.no == thread_no || t.find_post(post_no).is_some())
                                            .then(|| op.effective_board("").to_string())
                                    })
                                })
                                .filter(|b| !b.is_empty())
                        })
                        .unwrap_or_else(|| {
                            opts.first()
                                .map(|o| o.destination.board_code().to_string())
                                .unwrap_or(board_code)
                        })
                } else {
                    board_code
                };

                let default_dest = self.default_post_destination(tabs, topo, target_id);
                let default_name = self.settings.default_post_name.clone();
                let reply_candidate = PostDestination::Reply {
                    board_code: resolved_board.trim_matches('/').to_string(),
                    thread_no,
                };
                let matched_reply_opt = opts
                    .iter()
                    .find(|o| {
                        o.destination.same_target(&reply_candidate)
                            && post_site_opt.as_ref().is_none_or(|ps| ps == &o.site)
                    })
                    .or_else(|| {
                        opts.iter()
                            .find(|o| o.destination.same_target(&reply_candidate))
                    });
                let effective_thread_no = if matched_reply_opt.is_some() {
                    thread_no
                } else {
                    0
                };
                let target_site = matched_reply_opt
                    .map(|o| o.site.clone())
                    .or(post_site_opt)
                    .or_else(|| {
                        default_dest.as_ref().and_then(|dd| {
                            opts.iter()
                                .find(|o| o.destination.same_target(dd))
                                .map(|o| o.site.clone())
                        })
                    })
                    .unwrap_or_else(|| self.tab_site_id(topo, Some(target_id)));
                {
                    let state = tabs.entry_or_default(target_id, is_priv);
                    let auto_set = !state.draft().is_open || state.draft().is_content_empty();
                    if (state.draft().destination.is_none()
                        || (auto_set && effective_thread_no == 0))
                        && let Some(dest) = default_dest
                    {
                        state.update_draft(|d| d.set_destination_for_site(target_site.clone(), dest));
                    } else if auto_set && effective_thread_no > 0 {
                        state.update_draft(|d| d.destination_site = Some(target_site.clone()));
                    }
                    state.quote_post_with_context_into_draft(
                        post_no,
                        &resolved_board,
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
                let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                let caps = self.repo.capabilities(&target_site, None);
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.set_file_path_input(&path_str, caps.max_attachments_per_post));
                PluginTask::none()
            }
            QuickReplyMessage::AddAttachmentPath(path_str) => {
                let trimmed = path_str.trim();
                if !trimmed.is_empty() {
                    let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                    let caps = self.repo.capabilities(&target_site, None);
                    tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                        if d.add_attachment(
                            DraftAttachment::from_path(PathBuf::from(trimmed)),
                            caps.max_attachments_per_post,
                        ) {
                            d.pending_file_path_input.clear();
                        }
                    });
                }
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
                    [
                        "png", "jpg", "jpeg", "gif", "webp", "bmp", "ogg", "webm", "mp4", "txt",
                        "pdf",
                    ],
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
                    let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                    let caps = self.repo.capabilities(&target_site, None);
                    tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                        let _ = d.add_attachment(
                            DraftAttachment::from_path(p),
                            caps.max_attachments_per_post,
                        );
                    });
                }
                PluginTask::none()
            }
            QuickReplyMessage::RemoveAttachment(idx) => {
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    let _ = d.remove_attachment(idx);
                });
                PluginTask::none()
            }
            QuickReplyMessage::MoveAttachment { from, to } => {
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    let _ = d.move_attachment(from, to);
                });
                PluginTask::none()
            }
            QuickReplyMessage::ClearAttachment => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.clear_attachments());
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
                    let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                    let caps = self.repo.capabilities(&target_site, None);
                    tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                        let fname = next_clipboard_filename(d, caps.max_attachments_per_post);
                        if d.add_attachment(
                            DraftAttachment::from_clipboard_png(fname, png_bytes),
                            caps.max_attachments_per_post,
                        ) {
                            d.status_info = Some("✓ Attached image from clipboard".to_string());
                        }
                    });
                }
                PluginTask::none()
            }
            QuickReplyMessage::PasteClipboardImage => {
                if self.plugin_ctx.as_ref().is_some_and(|c| c.is_sandboxed)
                    && let Some(ref payload) = self.last_clipboard_payload
                {
                    match payload {
                        ClipboardPayload::RgbaImage {
                            width,
                            height,
                            rgba,
                        } => {
                            if let Ok(png_bytes) = encode_rgba_to_png(*width, *height, rgba) {
                                let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                                let caps = self.repo.capabilities(&target_site, None);
                                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                                    let fname = next_clipboard_filename(d, caps.max_attachments_per_post);
                                    if d.add_attachment(
                                        DraftAttachment::from_clipboard_png(fname, png_bytes),
                                        caps.max_attachments_per_post,
                                    ) {
                                        d.status_info = Some("✓ Attached image from clipboard".to_string());
                                    }
                                });
                                return PluginTask::none();
                            }
                        }
                        ClipboardPayload::Files(files) if !files.is_empty() => {
                            let files_owned = files.clone();
                            let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                            let caps = self.repo.capabilities(&target_site, None);
                            tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                                attach_clipboard_files_to_draft(
                                    d,
                                    &files_owned,
                                    caps.max_attachments_per_post,
                                    false,
                                    None,
                                );
                            });
                            return PluginTask::none();
                        }
                        ClipboardPayload::Text(txt) => {
                            let uri_files = scry_plugin_sdk::parse_clipboard_file_uris(txt);
                            if !uri_files.is_empty() {
                                let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                                let caps = self.repo.capabilities(&target_site, None);
                                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                                    attach_clipboard_files_to_draft(
                                        d,
                                        &uri_files,
                                        caps.max_attachments_per_post,
                                        false,
                                        None,
                                    );
                                });
                                return PluginTask::none();
                            }
                        }
                        _ => {}
                    }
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
                            Message::QuickReplyForTab(
                                target_id,
                                QuickReplyMessage::PasteClipboardFilesFallback,
                            )
                        }
                    },
                ));
                PluginTask::none()
            }
            QuickReplyMessage::PasteClipboardFilesFallback => {
                out.clipboard_reads.push(ClipboardReadRequest::new(
                    ClipboardReadKind::Files,
                    move |data| {
                        Message::QuickReplyForTab(
                            target_id,
                            QuickReplyMessage::ClipboardFilesCheckedForPaste {
                                files: data.files,
                                insert_text_on_miss: false,
                                image_already_checked: true,
                            },
                        )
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
                        ClipboardPayload::Files(files) if !files.is_empty() => {
                            let files_owned = files.clone();
                            let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                            let caps = self.repo.capabilities(&target_site, None);
                            tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                                attach_clipboard_files_to_draft(
                                    d,
                                    &files_owned,
                                    caps.max_attachments_per_post,
                                    true,
                                    None,
                                );
                            });
                            PluginTask::none()
                        }
                        ClipboardPayload::Text(txt) => {
                            let uri_files = scry_plugin_sdk::parse_clipboard_file_uris(txt);
                            if !uri_files.is_empty() {
                                let raw_txt = txt.clone();
                                let target_site =
                                    self.effective_draft_site_id(tabs, topo, target_id);
                                let caps = self.repo.capabilities(&target_site, None);
                                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                                    attach_clipboard_files_to_draft(
                                        d,
                                        &uri_files,
                                        caps.max_attachments_per_post,
                                        true,
                                        Some(&raw_txt),
                                    );
                                });
                            }
                            PluginTask::none()
                        }
                        _ => PluginTask::none(),
                    };
                }
                out.clipboard_reads.push(ClipboardReadRequest::new(
                    ClipboardReadKind::Files,
                    move |data| {
                        Message::QuickReplyForTab(
                            target_id,
                            QuickReplyMessage::ClipboardFilesCheckedForPaste {
                                files: data.files,
                                insert_text_on_miss: false,
                                image_already_checked: false,
                            },
                        )
                    },
                ));
                PluginTask::none()
            }
            QuickReplyMessage::ClipboardFilesCheckedForPaste {
                files,
                insert_text_on_miss,
                image_already_checked,
            } => {
                let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                let caps = self.repo.capabilities(&target_site, None);
                let mut attached = 0usize;
                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                    attached = attach_clipboard_files_to_draft(
                        d,
                        &files,
                        caps.max_attachments_per_post,
                        !insert_text_on_miss && !image_already_checked,
                        None,
                    );
                });
                if attached > 0 {
                    return PluginTask::none();
                }
                out.clipboard_reads.push(ClipboardReadRequest::new(
                    ClipboardReadKind::Text,
                    move |data| {
                        let txt = data.text.filter(|s| !s.is_empty());
                        let next = if image_already_checked {
                            QuickReplyMessage::ClipboardTextCheckedForFileFallback(txt)
                        } else if insert_text_on_miss {
                            QuickReplyMessage::ClipboardTextCheckedForComposerPaste(txt)
                        } else {
                            QuickReplyMessage::ClipboardTextCheckedForPaste(txt)
                        };
                        Message::QuickReplyForTab(target_id, next)
                    },
                ));
                PluginTask::none()
            }
            QuickReplyMessage::ClipboardTextCheckedForPaste(txt_opt) => {
                if let Some(txt) = txt_opt {
                    let uri_files = scry_plugin_sdk::parse_clipboard_file_uris(&txt);
                    if !uri_files.is_empty() {
                        let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                        let caps = self.repo.capabilities(&target_site, None);
                        tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                            attach_clipboard_files_to_draft(
                                d,
                                &uri_files,
                                caps.max_attachments_per_post,
                                true,
                                Some(&txt),
                            );
                        });
                    }
                    return PluginTask::none();
                }
                self.handle_quick_reply_message_for_tab(
                    tabs,
                    topo,
                    out,
                    Some(target_id),
                    QuickReplyMessage::PasteClipboardImage,
                )
            }
            QuickReplyMessage::ClipboardTextCheckedForFileFallback(txt_opt) => {
                if let Some(txt) = txt_opt {
                    let uri_files = scry_plugin_sdk::parse_clipboard_file_uris(&txt);
                    if !uri_files.is_empty() {
                        let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                        let caps = self.repo.capabilities(&target_site, None);
                        tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                            attach_clipboard_files_to_draft(
                                d,
                                &uri_files,
                                caps.max_attachments_per_post,
                                false,
                                None,
                            );
                        });
                    }
                }
                PluginTask::none()
            }
            QuickReplyMessage::PasteComposerClipboard => {
                if self.plugin_ctx.as_ref().is_some_and(|c| c.is_sandboxed)
                    && let Some(ref payload) = self.last_clipboard_payload
                {
                    return match payload {
                        ClipboardPayload::Files(files) if !files.is_empty() => {
                            let files_owned = files.clone();
                            let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                            let caps = self.repo.capabilities(&target_site, None);
                            tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                                attach_clipboard_files_to_draft(
                                    d,
                                    &files_owned,
                                    caps.max_attachments_per_post,
                                    false,
                                    None,
                                );
                            });
                            PluginTask::none()
                        }
                        ClipboardPayload::Text(txt) if !txt.is_empty() => {
                            let uri_files = scry_plugin_sdk::parse_clipboard_file_uris(txt);
                            if !uri_files.is_empty() {
                                let target_site =
                                    self.effective_draft_site_id(tabs, topo, target_id);
                                let caps = self.repo.capabilities(&target_site, None);
                                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                                    attach_clipboard_files_to_draft(
                                        d,
                                        &uri_files,
                                        caps.max_attachments_per_post,
                                        false,
                                        None,
                                    );
                                });
                            } else {
                                let clip_txt = txt.clone();
                                tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                                    d.insert_at_comment_cursor(&clip_txt);
                                    d.preview_mode = false;
                                });
                            }
                            PluginTask::none()
                        }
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
                    ClipboardReadKind::Files,
                    move |data| {
                        Message::QuickReplyForTab(
                            target_id,
                            QuickReplyMessage::ClipboardFilesCheckedForPaste {
                                files: data.files,
                                insert_text_on_miss: true,
                                image_already_checked: false,
                            },
                        )
                    },
                ));
                PluginTask::none()
            }
            QuickReplyMessage::ClipboardTextCheckedForComposerPaste(txt_opt) => {
                if let Some(txt) = txt_opt {
                    let uri_files = scry_plugin_sdk::parse_clipboard_file_uris(&txt);
                    if !uri_files.is_empty() {
                        let target_site = self.effective_draft_site_id(tabs, topo, target_id);
                        let caps = self.repo.capabilities(&target_site, None);
                        tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                            attach_clipboard_files_to_draft(
                                d,
                                &uri_files,
                                caps.max_attachments_per_post,
                                false,
                                None,
                            );
                        });
                    } else {
                        tabs.entry_or_default(target_id, is_priv).update_draft(|d| {
                            d.insert_at_comment_cursor(&txt);
                            d.preview_mode = false;
                        });
                    }
                    PluginTask::none()
                } else {
                    self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::PasteClipboardImage,
                    )
                }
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
                let (target_site_id, board_code, thread_no_opt) =
                    match self.resolve_live_posting_target(tabs, topo, target_id) {
                        Ok(target) => target,
                        Err(err_msg) => {
                            tabs.entry_or_default(target_id, is_priv)
                                .update_draft(|d| {
                                    d.set_structured_error(err_msg, QuickReplyErrorKind::Generic);
                                });
                            return PluginTask::none();
                        }
                    };
                if !self.guard_posting_for_site(out, target_id, &target_site_id) {
                    return PluginTask::none();
                }
                let now = Instant::now();
                if tabs
                    .entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.begin_captcha_load(now))
                    .is_err()
                {
                    return self.set_captcha_focus_for_tab(tabs, topo, out, target_id, true);
                }

                let scoped_repo = self.repo.scoped_for_site(&target_site_id, is_priv);
                let thread_no = thread_no_opt.unwrap_or(0);
                let ticket = self.cookie_store.captcha_ticket_for_tab(is_priv);
                let tab_id = target_id;
                PluginTask::perform(
                    async move {
                        scoped_repo
                            .fetch_captcha_prompt(&board_code, thread_no, ticket.as_deref())
                            .await
                    },
                    move |prompt| match prompt {
                        FetchedCaptchaPrompt::LynxChan(result) => Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::ImageCaptchaLoaded { tab_id, result },
                        ),
                        FetchedCaptchaPrompt::FourChan(result) => Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::CaptchaLoaded { tab_id, result },
                        ),
                        FetchedCaptchaPrompt::Unsupported(reason) => Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::CaptchaLoaded {
                                tab_id,
                                result: Err(reason),
                            },
                        ),
                    },
                )
            }
            QuickReplyMessage::ImageCaptchaLoaded { tab_id, result } => {
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                if let Ok(ref img_cap) = result
                    && !img_cap.set_cookies.is_empty()
                {
                    let site_id = self.effective_draft_site_id(tabs, topo, tab_id);
                    let site = self.repo.resolve_site(&site_id);
                    self.cookie_store.shared().ingest_set_cookie_headers_for_url(
                        &site.lynxchan_captcha_url(),
                        &img_cap.set_cookies,
                        true,
                        tab_priv,
                    );
                    if !tab_priv {
                        self.cookie_store.save_nonblocking(self.is_sandboxed());
                    }
                    self.settings_state.sync_cookies(&self.cookie_store);
                }
                let now = Instant::now();
                let loaded_ok = tabs
                    .entry_or_default(tab_id, tab_priv)
                    .update_draft(|d| d.apply_image_captcha_loaded(result, now));
                if loaded_ok {
                    return self.set_captcha_focus_for_tab(tabs, topo, out, tab_id, true);
                }
                PluginTask::none()
            }
            QuickReplyMessage::SolveImageCaptcha => {
                let target_site_id = self.effective_draft_site_id(tabs, topo, target_id);
                let (captcha_id, answer) = {
                    let state = tabs.entry_or_default(target_id, is_priv);
                    let cid = state
                        .draft()
                        .image_text_captcha
                        .as_ref()
                        .map(|c| c.captcha_id.clone())
                        .unwrap_or_default();
                    let ans = state.draft().captcha_response.trim().to_string();
                    if cid.is_empty() {
                        state.update_draft(|d| {
                            d.set_structured_error(
                                "Load a CAPTCHA challenge first.",
                                QuickReplyErrorKind::Generic,
                            );
                        });
                        return PluginTask::none();
                    }
                    if ans.is_empty() {
                        state.update_draft(|d| {
                            d.set_structured_error(
                                "Enter the CAPTCHA characters before verifying.",
                                QuickReplyErrorKind::Generic,
                            );
                        });
                        return PluginTask::none();
                    }
                    (cid, ans)
                };
                let scoped_repo = self.repo.scoped_for_site(&target_site_id, is_priv);
                let tab_id = target_id;
                PluginTask::perform(
                    async move { scoped_repo.solve_lynxchan_captcha(&captcha_id, &answer).await },
                    move |result| {
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::ImageCaptchaSolved { tab_id, result },
                        )
                    },
                )
            }
            QuickReplyMessage::ImageCaptchaSolved { tab_id, result } => {
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                match result {
                    Ok(set_cookies) => {
                        if !set_cookies.is_empty() {
                            let site_id = self.effective_draft_site_id(tabs, topo, tab_id);
                            let site = self.repo.resolve_site(&site_id);
                            self.cookie_store.shared().ingest_set_cookie_headers_for_url(
                                &site.lynxchan_solve_captcha_url(),
                                &set_cookies,
                                true,
                                tab_priv,
                            );
                            if !tab_priv {
                                self.cookie_store.save_nonblocking(self.is_sandboxed());
                            }
                            self.settings_state.sync_cookies(&self.cookie_store);
                        }
                        tabs.entry_or_default(tab_id, tab_priv).update_draft(|d| {
                            if let Some(ref mut img_cap) = d.image_text_captcha {
                                img_cap.pre_solved = true;
                                img_cap.ttl_secs = 3600;
                            }
                            d.captcha_loaded_at = Some(Instant::now());
                            d.clear_error();
                            d.status_info =
                                Some("✓ CAPTCHA pre-verified (valid for 1 hour).".to_string());
                        });
                    }
                    Err(err) => {
                        tabs.entry_or_default(tab_id, tab_priv)
                            .update_draft(|d| d.apply_write_error(err));
                    }
                }
                PluginTask::none()
            }
            QuickReplyMessage::RenewBypass => {
                let target_site_id = self.effective_draft_site_id(tabs, topo, target_id);
                let answer = {
                    let state = tabs.entry_or_default(target_id, is_priv);
                    let d = state.draft();
                    let pre = d
                        .image_text_captcha
                        .as_ref()
                        .filter(|c| c.pre_solved)
                        .map(|c| c.captcha_id.clone());
                    let ans = pre.unwrap_or_else(|| d.captcha_response.trim().to_string());
                    if ans.is_empty() {
                        state.update_draft(|d| {
                            d.set_structured_error(
                                "Load and solve the bypass CAPTCHA first.",
                                QuickReplyErrorKind::Generic,
                            );
                        });
                        return PluginTask::none();
                    }
                    ans
                };
                let scoped_repo = self.repo.scoped_for_site(&target_site_id, is_priv);
                let tab_id = target_id;
                PluginTask::perform(
                    async move { scoped_repo.renew_lynxchan_bypass(&answer).await },
                    move |result| {
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::BypassRenewed { tab_id, result },
                        )
                    },
                )
            }
            QuickReplyMessage::BypassRenewed { tab_id, result } => {
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                match result {
                    Ok(BypassRenewOutcome::Active { set_cookies }) => {
                        if !set_cookies.is_empty() {
                            let site_id = self.effective_draft_site_id(tabs, topo, tab_id);
                            let site = self.repo.resolve_site(&site_id);
                            self.cookie_store.shared().ingest_set_cookie_headers_for_url(
                                &site.lynxchan_renew_bypass_url(),
                                &set_cookies,
                                true,
                                tab_priv,
                            );
                            if !tab_priv {
                                self.cookie_store.save_nonblocking(self.is_sandboxed());
                            }
                            self.settings_state.sync_cookies(&self.cookie_store);
                        }
                        tabs.entry_or_default(tab_id, tab_priv).update_draft(|d| {
                            d.block_bypass_state = None;
                            d.clear_captcha_state();
                            d.clear_error();
                            d.status_info =
                                Some("✓ Block bypass renewed! Click Submit to post.".to_string());
                        });
                    }
                    Ok(BypassRenewOutcome::RequiresBrowserPow {
                        domain,
                        open_url,
                        set_cookies,
                    }) => {
                        if !set_cookies.is_empty() {
                            self.cookie_store.shared().ingest_set_cookie_headers_for_url(
                                &open_url,
                                &set_cookies,
                                true,
                                tab_priv,
                            );
                            if !tab_priv {
                                self.cookie_store.save_nonblocking(self.is_sandboxed());
                            }
                            self.settings_state.sync_cookies(&self.cookie_store);
                        }
                        tabs.entry_or_default(tab_id, tab_priv).update_draft(|d| {
                            d.block_bypass_state = Some(DraftBlockBypassState {
                                can_renew_via_captcha: false,
                                domain: domain.clone(),
                            });
                            d.clear_captcha_state();
                            d.set_structured_error(
                                format!(
                                    "Attack-mode PoW bypass required on {domain}. Validate bypass in your browser and import cookies."
                                ),
                                QuickReplyErrorKind::BrowserClearanceRequired { domain, open_url },
                            );
                        });
                    }
                    Err(err) => {
                        tabs.entry_or_default(tab_id, tab_priv)
                            .update_draft(|d| d.apply_write_error(err));
                    }
                }
                PluginTask::none()
            }
            QuickReplyMessage::BypassOpenInBrowser { url } => {
                out.cross_url_actions.push(CrossUrlRequest {
                    source_tab: Some(target_id),
                    url,
                    mode: CrossUrlMode::ForceExternal,
                });
                PluginTask::none()
            }
            QuickReplyMessage::BypassImportFromBrowser { domain } => {
                self.sync_cookie_and_privacy_to_repo();
                if self.is_sandboxed() || !self.sandbox_browser_dirs.is_empty() {
                    let report = self.cookie_store.import_browser_dirs_for_domain(
                        &self.sandbox_browser_dirs,
                        Some(&domain),
                        is_priv,
                    );
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::BypassBrowserCookiesImported {
                            tab_id: target_id,
                            domain,
                            report,
                        },
                    );
                }
                let specs = self.cookie_store.domain_specs_for_target(Some(&domain));
                let tab_id = target_id;
                PluginTask::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            scry_plugin_sdk::import_from_local_browsers(&specs, false)
                        })
                        .await
                        .unwrap_or_default()
                    },
                    move |report| {
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::BypassBrowserCookiesImported {
                                tab_id,
                                domain,
                                report,
                            },
                        )
                    },
                )
            }
            QuickReplyMessage::BypassPasteFromClipboard { domain } => {
                let tab_id = target_id;
                out.clipboard_reads.push(ClipboardReadRequest::new(
                    ClipboardReadKind::Text,
                    move |data| {
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::BypassClipboardRead {
                                tab_id,
                                domain: domain.clone(),
                                text: data.text,
                            },
                        )
                    },
                ));
                PluginTask::none()
            }
            QuickReplyMessage::BypassClipboardRead {
                tab_id,
                domain,
                text,
            } => {
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                let Some(raw) = text.filter(|s| !s.trim().is_empty()) else {
                    tabs.entry_or_default(tab_id, tab_priv).update_draft(|d| {
                        d.set_structured_error(
                            "Clipboard did not contain cookies or headers.",
                            QuickReplyErrorKind::Generic,
                        );
                    });
                    return PluginTask::none();
                };
                let (count, _) =
                    self.cookie_store
                        .import_for_domain_with_privacy(&raw, Some(&domain), tab_priv);
                if count == 0 {
                    tabs.entry_or_default(tab_id, tab_priv).update_draft(|d| {
                        d.set_structured_error(
                            format!("No matching cookies found in clipboard for {domain}."),
                            QuickReplyErrorKind::Generic,
                        );
                    });
                    return PluginTask::none();
                }
                if !tab_priv {
                    self.cookie_store.save_nonblocking(self.is_sandboxed());
                }
                self.settings_state.sync_cookies(&self.cookie_store);
                tabs.entry_or_default(tab_id, tab_priv).update_draft(|d| {
                    d.block_bypass_state = None;
                    d.clear_error();
                    d.status_info = Some(format!(
                        "✓ Imported {count} cookie(s) for {domain}! Ready to submit."
                    ));
                });
                PluginTask::none()
            }
            QuickReplyMessage::BypassBrowserCookiesImported {
                tab_id,
                domain,
                report,
            } => {
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                let specs = self.cookie_store.domain_specs_for_target(Some(&domain));
                let filtered = report.batch.filtered_to_specs(&specs);
                let applied = self
                    .cookie_store
                    .shared()
                    .apply_import_batch_with_privacy(&filtered, tab_priv);
                let total = report.imported_count.max(applied);
                if total > 0 {
                    if !tab_priv {
                        self.cookie_store.save_nonblocking(self.is_sandboxed());
                    }
                    self.settings_state.sync_cookies(&self.cookie_store);
                    tabs.entry_or_default(tab_id, tab_priv).update_draft(|d| {
                        d.block_bypass_state = None;
                        d.clear_error();
                        d.status_info = Some(format!(
                            "✓ Imported {total} browser cookie(s) for {domain}! Ready to submit."
                        ));
                    });
                } else {
                    tabs.entry_or_default(tab_id, tab_priv).update_draft(|d| {
                        d.set_structured_error(
                            format!("No browser cookies found for {domain}."),
                            QuickReplyErrorKind::Generic,
                        );
                    });
                }
                PluginTask::none()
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
                let has_ticket = self.cookie_store.captcha_ticket_for_tab(tab_priv).is_some();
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
                let (target_site_id, board_code, thread_no_opt) =
                    match self.resolve_live_posting_target(tabs, topo, target_id) {
                        Ok(target) => target,
                        Err(err_msg) => {
                            tabs.entry_or_default(target_id, is_priv)
                                .update_draft(|d| {
                                    d.set_structured_error(err_msg, QuickReplyErrorKind::Generic);
                                });
                            return PluginTask::none();
                        }
                    };
                if !self.guard_posting_for_site(out, target_id, &target_site_id) {
                    return PluginTask::none();
                }
                let is_new_thread = thread_no_opt.is_none();
                let caps = self.repo.capabilities(&target_site_id, Some(&board_code));
                let pwd = caps.cap_deletion_password(&self.settings.deletion_password);

                let Some((req, subject_copy, comment_copy)) = tabs
                    .entry_or_default(target_id, is_priv)
                    .update_draft(|d| {
                        d.prepare_submission_for_site(
                            &target_site_id,
                            &caps,
                            &board_code,
                            thread_no_opt,
                            &pwd,
                        )
                    })
                else {
                    return PluginTask::none();
                };

                let scoped_repo = self.repo.scoped_for_site(&target_site_id, is_priv);
                let tab_id = target_id;
                let site_for_msg = target_site_id;
                PluginTask::perform(
                    async move { scoped_repo.submit_post_structured(&req).await },
                    move |result| {
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::SitePostSubmitted {
                                tab_id,
                                site_id: site_for_msg,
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
                let site_id = self.effective_draft_site_id(tabs, topo, tab_id);
                let site = self.repo.resolve_site(&site_id);
                let mapped = result.map_err(|raw_err| {
                    match crate::model::draft::classify_raw_posting_error(&raw_err, &site) {
                        QuickReplyErrorKind::EmailVerificationRequired => {
                            PostWriteError::EmailVerificationRequired { message: raw_err }
                        }
                        QuickReplyErrorKind::BrowserClearanceRequired { domain, open_url } => {
                            PostWriteError::BrowserClearanceRequired {
                                domain,
                                open_url,
                                message: raw_err,
                            }
                        }
                        QuickReplyErrorKind::Generic => PostWriteError::Message(raw_err),
                    }
                });
                self.handle_quick_reply_message_for_tab(
                    tabs,
                    topo,
                    out,
                    Some(tab_id),
                    QuickReplyMessage::SitePostSubmitted {
                        tab_id,
                        site_id,
                        is_new_thread,
                        password,
                        subject,
                        comment,
                        result: mapped,
                    },
                )
            }
            QuickReplyMessage::SitePostSubmitted {
                tab_id,
                site_id,
                is_new_thread,
                password,
                subject,
                comment,
                result,
            } => {
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                let caps = self.repo.capabilities(&site_id, None);
                let effective_pwd = caps.cap_deletion_password(&password);
                match result {
                    Ok(outcome) => {
                        if !outcome.set_cookies.is_empty() {
                            let site = self.repo.resolve_site(&site_id);
                            self.cookie_store.shared().ingest_set_cookie_headers_for_url(
                                &site.site_origin_url(),
                                &outcome.set_cookies,
                                true,
                                tab_priv,
                            );
                            if !tab_priv {
                                self.cookie_store.save_nonblocking(self.is_sandboxed());
                            }
                            self.settings_state.sync_cookies(&self.cookie_store);
                        }

                        let should_send_extra_flag = tabs
                            .get(tab_id)
                            .is_some_and(|s| s.draft().should_send_extra_flag());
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
                            if self.settings.extra_flags_submit_enabled
                                && !tab_priv
                                && should_send_extra_flag
                                && crate::model::extra_flags::is_extra_flags_supported_board(
                                    site_id.as_str(),
                                    &clean_b,
                                )
                                && self.settings.extra_flags_region.len() >= 2
                            {
                                let api_base = self.settings.extra_flags_api_base.clone();
                                let region_chain = self.settings.extra_flags_region.clone();
                                let b_for_ef = clean_b.clone();
                                let pno_for_ef = outcome.post_no;
                                let is_sandboxed = self.is_sandboxed();
                                let proxy_policy = self.repo.proxy_policy();
                                post_tasks.push(PluginTask::perform(
                                    async move {
                                        crate::model::repository::ScopedChanRepo::submit_extra_flag_with_proxy(
                                            &api_base,
                                            &b_for_ef,
                                            pno_for_ef,
                                            &region_chain,
                                            is_sandboxed,
                                            &proxy_policy,
                                        )
                                        .await
                                    },
                                    move |result| Message::ExtraFlagSubmitResult { tab_id, result },
                                ));
                            }
                            let scoped_persist = self.repo.scoped_for_site(&site_id, tab_priv);
                            let (has_board_in_ram, shared_arc) =
                                scoped_persist.record_user_post_in_ram(
                                    &outcome.board,
                                    outcome.post_no,
                                    &effective_pwd,
                                );
                            if !tab_priv {
                                let board_for_db = outcome.board.clone();
                                let post_no_for_db = outcome.post_no;
                                let pwd_for_db = effective_pwd.clone();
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
                                if self.tab_site_id(topo, Some(other_id)) != site_id {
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
                                            &effective_pwd,
                                        );
                                        if !tab_priv && !has_board_in_ram {
                                            state.set_you_posts_loaded(false);
                                        }
                                    } else if !tab_priv {
                                        state.update_cross_board_you_post(
                                            &clean_b,
                                            outcome.post_no,
                                            Some(effective_pwd.clone()),
                                            shared_arc.clone(),
                                        );
                                    }
                                }
                            }
                        }

                        let keep_open = tabs.get(tab_id).is_some_and(|s| s.draft().keep_open);
                        tabs.entry_or_default(tab_id, tab_priv)
                            .apply_submission_outcome(Ok(&outcome), &effective_pwd, keep_open);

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
                            post_tasks.push(self.open_child_thread_tab_from_site(
                                Some(tab_id),
                                site_id,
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
                    Err(write_err) => {
                        let raw_msg = write_err.message().to_string();
                        let state = tabs.entry_or_default(tab_id, tab_priv);
                        state.apply_submission_outcome(Err(raw_msg), &effective_pwd, false);
                        state.update_draft(|d| d.apply_write_error(write_err));
                        PluginTask::none()
                    }
                }
            }
            QuickReplyMessage::OpenDeleteConfirm {
                post_no,
                board_code,
                has_file,
            } => {
                let tab_kind = Self::tab_kind(topo, target_id);
                let ctx_resolved = tab_kind.as_ref().and_then(|k| {
                    tabs.get(target_id)
                        .and_then(|s| s.post_with_context_by_no(k, post_no))
                        .map(|(p, t_no, b_code)| (p.site_id.clone(), Some(t_no), b_code, p.has_file()))
                });
                let fallback_thread = match tab_kind {
                    Some(TabKind::View(ChanRoute::Thread { thread_no, .. })) => Some(thread_no),
                    _ => None,
                };
                let (post_site_opt, resolved_thread_no, actual_board, actual_has_file) =
                    ctx_resolved.unwrap_or((None, fallback_thread, board_code, has_file));
                let site_id = post_site_opt
                    .clone()
                    .unwrap_or_else(|| self.tab_site_id(topo, Some(target_id)));
                if !self.guard_posting_for_site(out, target_id, &site_id) {
                    return PluginTask::none();
                }
                let caps = self.repo.capabilities(&site_id, Some(&actual_board));
                let default_pwd = caps.cap_deletion_password(&self.settings.deletion_password);
                let state = tabs.entry_or_default(target_id, is_priv);
                state.open_delete_confirmation_with_context(
                    Some(site_id),
                    resolved_thread_no,
                    post_no,
                    &actual_board,
                    actual_has_file,
                    &default_pwd,
                );
                if let Some(cur_pwd) = state.delete_confirm().map(|d| d.password.clone()) {
                    let capped = caps.cap_deletion_password(&cur_pwd);
                    if capped != cur_pwd {
                        state.set_delete_password(capped);
                    }
                }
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
                let site_id = tabs
                    .get(target_id)
                    .and_then(|s| s.delete_confirm().and_then(|d| d.site_id.clone()))
                    .unwrap_or_else(|| self.tab_site_id(topo, Some(target_id)));
                let caps = self.repo.capabilities(&site_id, None);
                let capped: String = pwd
                    .chars()
                    .take(caps.max_deletion_password_chars)
                    .collect();
                tabs.entry_or_default(target_id, is_priv)
                    .set_delete_password(capped);
                PluginTask::none()
            }
            QuickReplyMessage::ConfirmDelete { image_only } => {
                let tab_kind = Self::tab_kind(topo, target_id);
                let stored_del_site = tabs
                    .get(target_id)
                    .and_then(|s| s.delete_confirm().and_then(|d| d.site_id.clone()));
                let mut req = {
                    let Some(r) = tabs
                        .entry_or_default(target_id, is_priv)
                        .prepare_delete_request(image_only)
                    else {
                        return PluginTask::none();
                    };
                    r
                };
                let post_no = req.post_no;
                let resolved_ctx = tab_kind
                    .as_ref()
                    .and_then(|k| {
                        tabs.get(target_id)
                            .and_then(|s| s.post_with_context_by_no(k, post_no))
                            .map(|(p, t_no, _b)| (p.site_id.clone(), Some(t_no)))
                    })
                    .or_else(|| match tab_kind {
                        Some(TabKind::View(ref r @ ChanRoute::Thread { thread_no, .. })) => {
                            Some((Some(self.route_site_id(r)), Some(thread_no)))
                        }
                        _ => None,
                    });
                let site_id = stored_del_site
                    .or_else(|| resolved_ctx.as_ref().and_then(|(s, _)| s.clone()))
                    .unwrap_or_else(|| self.tab_site_id(topo, Some(target_id)));
                let thread_no_opt = req.thread_no.or_else(|| resolved_ctx.and_then(|(_, t)| t));
                req.thread_no = thread_no_opt;
                let caps = self.repo.capabilities(&site_id, Some(&req.board));
                req.password = caps.cap_deletion_password(&req.password);
                if !caps.supports_file_only_delete {
                    req.image_only = false;
                }
                let board_code = req.board.clone();
                let actual_img_only = req.image_only;
                let scoped_repo = self.repo.scoped_for_site(&site_id, is_priv);
                let tab_id = target_id;
                PluginTask::perform(
                    async move { scoped_repo.delete_post_in_thread(&req, thread_no_opt).await },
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
                let signin_url = self.settings.default_site_config().signin_url();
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
            QuickReplyMessage::DismissStatusInfo => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.status_info = None);
                PluginTask::none()
            }
            QuickReplyMessage::DismissStatusError => {
                tabs.entry_or_default(target_id, is_priv)
                    .update_draft(|d| d.clear_error());
                PluginTask::none()
            }
        }
    }
}

fn attach_clipboard_files_to_draft(
    draft: &mut crate::model::draft::PostDraft,
    files: &[std::path::PathBuf],
    max_attachments: usize,
    strip_from_comment: bool,
    raw_clipboard_text: Option<&str>,
) -> usize {
    let mut attached_paths: Vec<std::path::PathBuf> = Vec::new();
    for raw_path in files {
        let path = scry_plugin_sdk::normalize_local_file_path(raw_path.clone());
        if !path.is_file() {
            continue;
        }
        if draft.add_attachment(DraftAttachment::from_path(path.clone()), max_attachments) {
            attached_paths.push(path);
        } else {
            break;
        }
    }
    let attached = attached_paths.len();
    if attached > 0 {
        draft.status_info = Some(if attached == 1 {
            "✓ Attached file from clipboard".to_string()
        } else {
            format!("✓ Attached {attached} files from clipboard")
        });
        if strip_from_comment {
            strip_pasted_file_refs_from_comment(draft, &attached_paths, raw_clipboard_text);
        }
    }
    attached
}

fn strip_pasted_file_refs_from_comment(
    draft: &mut crate::model::draft::PostDraft,
    files: &[std::path::PathBuf],
    raw_clipboard_text: Option<&str>,
) {
    let cursor_end = draft
        .comment_cursor
        .map(|(_, b)| b.min(draft.comment.len()))
        .unwrap_or(draft.comment.len());
    let mut safe_end = cursor_end;
    while safe_end > 0 && !draft.comment.is_char_boundary(safe_end) {
        safe_end -= 1;
    }
    let prefix = &draft.comment[..safe_end];
    let prefix_trimmed = prefix.trim_end_matches(['\r', '\n']);

    let mut candidates: Vec<String> = Vec::new();
    if let Some(raw) = raw_clipboard_text {
        let trimmed = raw.trim_end_matches(['\r', '\n']);
        if !trimmed.is_empty() {
            candidates.push(trimmed.to_string());
        }
    }
    let raw_paths: Vec<String> = files
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let file_uris: Vec<String> = raw_paths.iter().map(|p| format!("file://{p}")).collect();
    let encoded_uris: Vec<String> = raw_paths
        .iter()
        .map(|p| format!("file://{}", percent_encode_file_uri_path(p)))
        .collect();
    for sep in ["\r\n", "\n"] {
        if !encoded_uris.is_empty() {
            candidates.push(encoded_uris.join(sep));
        }
        if !file_uris.is_empty() {
            candidates.push(file_uris.join(sep));
        }
        if !raw_paths.is_empty() {
            candidates.push(raw_paths.join(sep));
        }
    }

    for cand in candidates {
        if cand.is_empty() {
            continue;
        }
        if let Some(before) = prefix_trimmed.strip_suffix(&cand) {
            let cut_start = before.len();
            if draft.comment.is_char_boundary(cut_start) {
                draft.comment.replace_range(cut_start..safe_end, "");
                draft.comment_cursor = Some((cut_start, cut_start));
                return;
            }
        }
    }
}

fn percent_encode_file_uri_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for &b in path.as_bytes() {
        let safe = b.is_ascii_alphanumeric()
            || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b':');
        if safe {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
