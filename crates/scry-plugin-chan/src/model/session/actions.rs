use super::*;

impl TabSession {
    /// Returns `true` when `path` is currently expanded in `self.stream.expanded_media`.
    pub fn is_media_path_expanded(&self, path: &[u64]) -> bool {
        let Some(&root_no) = path.first() else {
            return false;
        };
        let sub_key = (path.len() > 1).then(|| path.to_vec());
        let active_idx = self
            .stream
            .active_attachments
            .get(path)
            .copied()
            .unwrap_or(0);
        self.stream
            .is_attachment_expanded(root_no, sub_key.as_ref(), active_idx)
    }

    /// Returns `true` when `attachment_idx` at `path` is currently expanded in `self.stream.expanded_media`.
    pub fn is_attachment_path_expanded(&self, path: &[u64], attachment_idx: usize) -> bool {
        let Some(&root_no) = path.first() else {
            return false;
        };
        let sub_key = (path.len() > 1).then(|| path.to_vec());
        self.stream
            .is_attachment_expanded(root_no, sub_key.as_ref(), attachment_idx)
    }

    /// Extracts the cleaned comment text of the currently focused item across all 5 `TabKind` views.
    pub fn focused_text_for_copy(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<String> {
        if let TabKind::View(ChanRoute::Catalog { board_code, .. }) = tab_kind {
            let visible = self.visible_catalog_threads(board_code, filters);
            let cat_thread = visible
                .get(self.stream.focused_idx)
                .or_else(|| visible.first())?;
            let com = cat_thread.clean_com();
            if !com.is_empty() {
                return Some(com.to_string());
            }
            let sub = cat_thread.clean_sub();
            return (!sub.is_empty()).then(|| sub.to_string());
        }

        let (post, _, _) = self.focused_post_with_context(tab_kind, filters)?;
        post.clean_com()
            .filter(|s| !s.is_empty())
            .or_else(|| post.clean_sub())
            .filter(|s| !s.is_empty())
    }

    /// Returns `true` if this tab session has any pending post-render layout/scroll check queued.
    pub fn has_pending_frame_request(&self) -> bool {
        self.pending_scroll_target.is_some() || self.stream.pending_post_layout_check.is_some()
    }

    /// Takes the highest-priority pending post-render frame request (`ScrollToPost`, `CheckExpandedMedia`, `CheckExpandedCard`, or `CheckCollapsedCard`).
    pub fn take_pending_frame_request(&mut self) -> Option<PendingFrameRequest> {
        if let Some(target_no) = self.pending_scroll_target.take() {
            return Some(PendingFrameRequest::ScrollToPost(target_no));
        }
        match self.stream.pending_post_layout_check.take()? {
            scry_core::StreamPostLayoutCheck::ExpandedMedia {
                item_key,
                sub_key,
                attachment_idx,
                ..
            } => Some(PendingFrameRequest::CheckExpandedMedia {
                path: sub_key.unwrap_or_else(|| vec![item_key]),
                attachment_idx,
            }),
            scry_core::StreamPostLayoutCheck::ExpandedCard {
                item_key, sub_key, ..
            } => Some(PendingFrameRequest::CheckExpandedCard(
                sub_key.unwrap_or_else(|| vec![item_key]),
            )),
            scry_core::StreamPostLayoutCheck::CollapsedCard {
                item_key, sub_key, ..
            } => Some(PendingFrameRequest::CheckCollapsedCard(
                sub_key.unwrap_or_else(|| vec![item_key]),
            )),
        }
    }

    /// Returns the list of site options in the Archive site picker (`"All Sites"` followed by `archive_sites`).
    pub fn archive_site_picker_options(&self) -> Vec<String> {
        let mut options = vec!["All Sites".to_string()];
        for s in self.archive_sites() {
            options.push(s.clone());
        }
        options
    }

    /// Toggles the Archive site picker dropdown and aligns `archive_site_picker_idx` with `current_site`.
    pub fn toggle_archive_site_picker(&mut self, current_site: Option<&str>) {
        let next_open = !self.archive_site_picker_open();
        let options = self.archive_site_picker_options();
        let s = self.archive_session_mut();
        s.site_picker_open = next_open;
        if next_open {
            s.board_picker_open = false;
            s.site_picker_idx = current_site
                .and_then(|site| options.iter().position(|opt| opt == site))
                .unwrap_or(0);
        }
    }

    /// Returns the currently highlighted site in the Archive site picker (`None` for `"All Sites"`).
    pub fn selected_archive_site_choice(&self) -> Option<String> {
        let options = self.archive_site_picker_options();
        let choice = options
            .get(self.archive_site_picker_idx())
            .cloned()
            .unwrap_or_else(|| "All Sites".to_string());
        if choice == "All Sites" || choice == "All" {
            None
        } else {
            Some(choice)
        }
    }

    /// Returns the list of board options in the Archive board picker (`"All"` followed by `archive_boards`).
    pub fn archive_board_picker_options(&self) -> Vec<String> {
        let mut options = vec!["All".to_string()];
        for b in self.archive_boards() {
            options.push(b.clone());
        }
        options
    }

    /// Toggles the Archive board picker dropdown and aligns `archive_board_picker_idx` with `current_board`.
    pub fn toggle_archive_board_picker(&mut self, current_board: Option<&str>) {
        let next_open = !self.archive_board_picker_open();
        let options = self.archive_board_picker_options();
        let s = self.archive_session_mut();
        s.board_picker_open = next_open;
        if next_open {
            s.site_picker_open = false;
            s.board_picker_idx = current_board
                .and_then(|b| options.iter().position(|opt| opt == b))
                .unwrap_or(0);
        }
    }

    /// Returns the currently highlighted board in the Archive board picker (`None` for `"All"`).
    pub fn selected_archive_board_choice(&self) -> Option<String> {
        let options = self.archive_board_picker_options();
        let choice = options
            .get(self.archive_board_picker_idx())
            .cloned()
            .unwrap_or_else(|| "All".to_string());
        if choice == "All" {
            None
        } else {
            Some(choice)
        }
    }

    /// Resolves the `(board_code, thread_no, subject)` of the focused thread item in `Board`, `Catalog`, or `Archive` views.
    pub fn resolve_open_thread_target(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(String, u64, String)> {
        self.resolve_open_thread_target_with_site(tab_kind, filters)
            .map(|(_, b, t, s)| (b, t, s))
    }

    /// Resolves `(site, board_code, thread_no, subject)` for the focused thread item across `Board`, `Catalog`, `Archive`, or `Container`.
    pub fn resolve_open_thread_target_with_site(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(Option<String>, String, u64, String)> {
        self.resolve_open_thread_target_for_mode(tab_kind, filters, false)
    }

    /// Resolves `(site, board_code, thread_no, subject)` for the focused thread item across `Board`,
    /// `Catalog`, `Archive`, `Container` (focused post's thread), and optionally `Thread` itself
    /// (`allow_self_thread == true`, e.g. when opening the active public thread in a private tab).
    pub fn resolve_open_thread_target_for_mode(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        allow_self_thread: bool,
    ) -> Option<(Option<String>, String, u64, String)> {
        match tab_kind {
            TabKind::View(ChanRoute::Board {
                board_code, site, ..
            }) => {
                let index = self.board_data()?;
                let thread = index
                    .threads
                    .get(self.stream.focused_idx)
                    .filter(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    .or_else(|| {
                        index
                            .threads
                            .iter()
                            .find(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    })?;
                let op = thread.op()?;
                let eff_b = op.effective_board(board_code).to_string();
                let eff_site = op
                    .site_id
                    .as_ref()
                    .map(|s| s.as_str().to_string())
                    .or_else(|| (!site.trim().is_empty()).then(|| site.clone()));
                Some((eff_site, eff_b, op.no, op.tab_title()))
            }
            TabKind::View(ChanRoute::Catalog {
                board_code, site, ..
            }) => {
                let visible = self.visible_catalog_threads(board_code, filters);
                let ct = visible
                    .get(self.stream.focused_idx)
                    .or_else(|| visible.first())?;
                let eff_b = ct.effective_board(board_code).to_string();
                let eff_site = ct
                    .site_id
                    .as_ref()
                    .map(|s| s.as_str().to_string())
                    .or_else(|| (!site.trim().is_empty()).then(|| site.clone()));
                Some((eff_site, eff_b, ct.no, ct.display_title().to_string()))
            }
            TabKind::Container => {
                let stream = self.post_stream(tab_kind)?;
                let item = stream
                    .get(self.focused_idx())
                    .or_else(|| stream.get(0))?;
                let eff_site = item.site_id.map(|s| s.as_str().to_string());
                let subj = item.post.tab_title();
                Some((
                    eff_site,
                    item.board_code.to_string(),
                    item.thread_no,
                    subj,
                ))
            }
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                title,
                site,
            }) if allow_self_thread => {
                let subj = if let Some(td) = self.thread_data()
                    && let Some(op) = td.op()
                {
                    op.tab_title()
                } else if !title.trim().is_empty() {
                    title.clone()
                } else {
                    format!("#{thread_no}")
                };
                let eff_site = (!site.trim().is_empty()).then(|| site.clone());
                Some((eff_site, board_code.clone(), *thread_no, subj))
            }
            _ => None,
        }
    }

    /// Activates the currently focused item (`Enter`/`o`) across `Board`, `Catalog`, `Thread`, and
    /// `Container` views, including thread opening and root/nested media toggling.
    pub fn activate_selected(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> SelectionAction {
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                if self.focused_nested_path().is_none()
                    && let Some(index) = self.board_data()
                    && let Some(thread) = index.threads.get(self.focused_idx())
                    && let Some(op) = thread.op()
                    && matches!(
                        crate::model::filter::evaluate_post_filter_rules(op, board_code, filters),
                        Some((crate::model::filter::FilterAction::CollapseStub, _))
                    )
                    && !self.is_filter_stub_expanded(op.no)
                {
                    self.toggle_filter_stub_expanded(op.no);
                    return SelectionAction::None;
                }
                if let Some((site, board_code, thread_no, subject)) =
                    self.resolve_open_thread_target_with_site(tab_kind, filters)
                {
                    SelectionAction::OpenThread {
                        site,
                        board_code,
                        thread_no,
                        subject,
                    }
                } else {
                    SelectionAction::None
                }
            }
            TabKind::View(ChanRoute::Catalog { .. }) => {
                if let Some((site, board_code, thread_no, subject)) =
                    self.resolve_open_thread_target_with_site(tab_kind, filters)
                {
                    SelectionAction::OpenThread {
                        site,
                        board_code,
                        thread_no,
                        subject,
                    }
                } else {
                    SelectionAction::None
                }
            }
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container => {
                if self.focused_nested_path().is_none()
                    && let Some((p, _, b_code)) = self.focused_post_with_context(tab_kind, filters)
                {
                    let post_key = p.stream_key();
                    let is_stub = matches!(
                        crate::model::filter::evaluate_post_filter_rules(&p, &b_code, filters),
                        Some((crate::model::filter::FilterAction::CollapseStub, _))
                    );
                    if is_stub && (!self.is_filter_stub_expanded(post_key) || !p.has_file()) {
                        self.toggle_filter_stub_expanded(post_key);
                        return SelectionAction::None;
                    }
                }
                let target_path = if let Some(path) = self.focused_nested_path() {
                    Some(path.to_vec())
                } else {
                    self.focused_post_with_context(tab_kind, filters)
                        .map(|(p, _, _)| vec![p.stream_key()])
                };
                if let Some(path) = target_path {
                    SelectionAction::MediaToggled(
                        self.toggle_media_at_path(tab_kind, path, filters, true),
                    )
                } else {
                    SelectionAction::None
                }
            }
            _ => SelectionAction::None,
        }
    }

    /// Resolves the currently focused post narrowed to its active [`PostAttachment`] (`0..N`)
    /// along with `(attachment_idx, thread_no, board_code)`.
    pub fn focused_active_attachment_post(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(Post, usize, u64, String)> {
        let (post, thread_no, board_code) = self.focused_post_with_context(tab_kind, filters)?;
        let count = post.attachment_count();
        if count == 0 {
            return None;
        }
        let path: NestedReplyPath = if let Some(nested) = self.focused_nested_path() {
            nested.to_vec()
        } else if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            vec![post.no]
        } else {
            vec![post.stream_key()]
        };
        let att_idx = self.active_attachment_at_path(&path, count);
        let narrowed = post.single_attachment_post(att_idx)?;
        Some((narrowed, att_idx, thread_no, board_code))
    }

    /// Resolves the external media viewer or container origin-thread jump action (`O`) for the focused item.
    pub fn activate_external_or_origin(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> ExternalAction {
        let Some((post, thread_no, board_code)) = self.focused_post_with_context(tab_kind, filters)
        else {
            return ExternalAction::None;
        };
        if post.has_file() {
            let target_post = self
                .focused_active_attachment_post(tab_kind, filters)
                .map(|(ap, _, _, _)| ap)
                .unwrap_or(post);
            ExternalAction::OpenMedia {
                post: target_post,
                thread_no,
                board_code,
            }
        } else if matches!(tab_kind, TabKind::Container) {
            let site = post.site_id.as_ref().map(|s| s.as_str().to_string()).or_else(|| {
                self.merged_posts()
                    .get(self.stream.focused_idx)
                    .map(|it| it.site_id.as_str().to_string())
            });
            ExternalAction::VisitOriginThread {
                site,
                board_code,
                thread_no,
                post_no: post.no,
            }
        } else {
            ExternalAction::None
        }
    }

    /// Dismisses high-priority per-tab modal/dropdown overlays (`delete_confirm`, `archive_site_picker_open`, `archive_board_picker_open`).
    /// Returns `true` if a modal/dropdown overlay was dismissed.
    pub fn dismiss_modal_overlay(&mut self) -> bool {
        if let Some(prev) = self.delete_confirm.take() {
            self.invalidate_post_layout(prev.post_no);
            return true;
        }
        if let RouteSession::Archive(s) = &mut self.route {
            if s.site_picker_open {
                s.site_picker_open = false;
                return true;
            }
            if s.board_picker_open {
                s.board_picker_open = false;
                return true;
            }
        }
        false
    }

    /// Returns `true` if any active per-tab overlay (`archive_site_picker_open`, `archive_board_picker_open`, `in_page_search_highlight`,
    /// `screenshot_status`, `selected_posts`, `expanded_media`, `expanded_bodies`, or filtered `view_mode`) is open.
    pub fn has_active_overlay(&self) -> bool {
        self.archive_site_picker_open()
            || self.archive_board_picker_open()
            || self.in_page_search_highlight
            || self.screenshot_status.is_some()
            || self.active_poster_id.is_some()
            || self.stream.selected_count() > 0
            || !self.stream.expanded_media.is_empty()
            || !self.stream.expanded_bodies.is_empty()
            || self.view_mode != ThreadViewMode::All
    }

    /// Clears active per-tab view overlays (`in_page_search_highlight`, `screenshot_status`,
    /// `selected_posts`, or `stream.expanded_media`/`stream.expanded_bodies`/`view_mode` in priority order) on `Escape`.
    pub fn clear_active_overlays(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        was_search_open: bool,
    ) {
        if let RouteSession::Archive(s) = &mut self.route {
            s.site_picker_open = false;
            s.board_picker_open = false;
        }
        let had_highlight = self.in_page_search_highlight;
        self.in_page_search_highlight = false;
        self.screenshot_status = None;
        if was_search_open {
            if had_highlight {
                self.invalidate_all_layouts();
            }
            return;
        }
        if self.clear_poster_id() {
            self.ensure_focused_visible(tab_kind, filters);
            return;
        }
        if self.stream.selected_count() > 0 {
            self.clear_post_selection();
            return;
        }
        let focus_expanded_comment = if self.stream.expanded_bodies.is_empty() {
            None
        } else {
            self.focused_post_with_context(tab_kind, filters)
                .map(|(p, _, _)| p.no)
                .filter(|&no| self.is_comment_expanded(no))
                .or_else(|| {
                    self.stream
                        .expanded_bodies
                        .iter()
                        .map(|k| k.item_key)
                        .max()
                })
        };
        let had_expanded_media = !self.stream.expanded_media.is_empty();
        let had_expanded_bodies = !self.stream.expanded_bodies.is_empty();
        self.stream.clear_expanded_media();
        self.stream.clear_expanded_bodies();
        if let Some(no) = focus_expanded_comment {
            self.set_pending_collapse_check(vec![no]);
        } else if had_expanded_media
            && let Some((post, _, _)) = self.focused_post_with_context(tab_kind, filters)
        {
            self.set_pending_media_check(vec![post.stream_key()]);
        }
        let mode_changed = self.view_mode != ThreadViewMode::All;
        if mode_changed {
            self.view_mode = ThreadViewMode::All;
            self.bump_stream_items_epoch();
        }
        if had_highlight || had_expanded_media || had_expanded_bodies || mode_changed {
            if had_expanded_bodies {
                self.bump_all_comments_and_layouts();
            } else {
                self.invalidate_all_layouts();
            }
        }
    }

    /// Returns `true` if `post_no` is currently marked in `StreamSelection`.
    pub fn is_post_selected(&self, post_no: u64) -> bool {
        self.stream.is_card_selected(post_no)
    }

    /// Toggles `post_no` in `StreamSelection`, returning `true` if now selected.
    pub fn toggle_post_selection(&mut self, post_no: u64) -> bool {
        let now_selected = self.stream.toggle_card_selected(post_no);
        if self.stream.selected_count() == 0 && self.view_mode == ThreadViewMode::SelectedOnly {
            self.view_mode = ThreadViewMode::All;
        }
        self.bump_stream_items_epoch();
        self.invalidate_post_layout(post_no);
        now_selected
    }

    /// Clears all marked posts in `StreamSelection`.
    pub fn clear_post_selection(&mut self) {
        let was_selected_only = self.view_mode == ThreadViewMode::SelectedOnly;
        self.stream.set_selected_only(was_selected_only);
        let res = self
            .stream
            .execute_command(scry_core::StreamCommand::ClearSelection, &[], 80.0);
        if res.selection_changed || was_selected_only {
            if was_selected_only {
                self.view_mode = ThreadViewMode::All;
            }
            self.bump_stream_items_epoch();
            self.invalidate_all_layouts();
        }
    }

    /// Toggles `PostSelection` for the currently focused root post in `Thread` or `Container` views.
    /// Returns `Some((post_no, is_now_selected))` when a post was toggled.
    pub fn toggle_focused_post_selection(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(u64, bool)> {
        if !matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container) {
            return None;
        }
        let root_no = if let Some(&first) = self.focused_nested_path().and_then(|p| p.first()) {
            first
        } else {
            self.focused_post_with_context(tab_kind, filters)?.0.no
        };
        let saved_idx = self.stream.focused_idx;
        let saved_sub = self.stream.sub_focus.clone();
        self.stream.focused_idx = 0;
        let _ = self.stream.execute_command(
            scry_core::StreamCommand::ToggleSelection,
            &[root_no],
            80.0,
        );
        self.stream.focused_idx = saved_idx;
        self.stream.sub_focus = saved_sub;
        let selected = self.stream.is_card_selected(root_no);
        if self.stream.selected_count() == 0 && self.view_mode == ThreadViewMode::SelectedOnly {
            self.view_mode = ThreadViewMode::All;
        }
        self.bump_stream_items_epoch();
        self.invalidate_post_layout(root_no);
        Some((root_no, selected))
    }

    /// Toggles `SelectedOnly` filter mode via [`scry_core::VirtualStream::execute_command`],
    /// returning the new [`ThreadViewMode`] when the mode changed.
    pub fn toggle_selected_only_command(&mut self) -> Option<ThreadViewMode> {
        self.stream
            .set_selected_only(self.view_mode == ThreadViewMode::SelectedOnly);
        let res = self.stream.execute_command(
            scry_core::StreamCommand::ToggleSelectedOnly,
            &[],
            80.0,
        );
        if res.selection_changed {
            Some(if self.stream.is_selected_only() {
                ThreadViewMode::SelectedOnly
            } else {
                ThreadViewMode::All
            })
        } else {
            None
        }
    }

    /// Executes a canonical scroll/page [`scry_core::StreamCommand`] (`ScrollUp`, `ScrollDown`,
    /// `PageUp`, `PageDown`) via `self.stream.execute_command`, returning the signed pixel delta.
    pub fn execute_scroll_command(&mut self, cmd: scry_core::StreamCommand) -> Option<f32> {
        self.stream.execute_command(cmd, &[], 80.0).scroll_delta
    }

    /// Resolves the ordered list of post numbers, target thread metadata, and output filename
    /// for a `PostScreenshot` in `Thread` or `Container` views using `ScreenshotFilenameConfig::default()`.
    pub fn resolve_screenshot_request(
        &self,
        tab_kind: &TabKind,
        tab_title: &str,
        filters: &[FilterRule],
        scope: ScreenshotScope,
    ) -> Option<ScreenshotPlan> {
        self.resolve_screenshot_request_with_config(
            tab_kind,
            tab_title,
            filters,
            scope,
            &ScreenshotFilenameConfig::default(),
        )
    }

    /// Resolves the ordered list of post numbers, target thread metadata, and output filename
    /// for a `PostScreenshot` in `Thread` or `Container` views using the specified `filename_config`.
    pub fn resolve_screenshot_request_with_config(
        &self,
        tab_kind: &TabKind,
        tab_title: &str,
        filters: &[FilterRule],
        scope: ScreenshotScope,
        filename_config: &ScreenshotFilenameConfig,
    ) -> Option<ScreenshotPlan> {
        let stream = self.post_stream(tab_kind)?;
        let visible_items: Vec<(u64, String, u64)> = stream
            .iter()
            .filter(|item| self.is_post_visible_in_tab(item.post, item.board_code, filters))
            .map(|item| (item.post.no, item.board_code.to_string(), item.thread_no))
            .collect();

        if visible_items.is_empty() {
            return None;
        }

        let captured: Vec<(u64, String, u64)> = match scope {
            ScreenshotScope::EntireThread => visible_items,
            ScreenshotScope::SelectedOrFocused => {
                if self.stream.selected_count() > 0 {
                    let selected: Vec<_> = visible_items
                        .iter()
                        .filter(|(no, _, _)| self.stream.is_card_selected(*no))
                        .cloned()
                        .collect();
                    if !selected.is_empty() {
                        selected
                    } else {
                        return None;
                    }
                } else {
                    let root_no = if let Some(&first) =
                        self.focused_nested_path().and_then(|p| p.first())
                    {
                        first
                    } else {
                        self.focused_post_with_context(tab_kind, filters)?.0.no
                    };
                    visible_items
                        .into_iter()
                        .find(|(no, _, _)| *no == root_no)
                        .map(|item| vec![item])?
                }
            }
        };

        let post_nos: Vec<u64> = captured.iter().map(|(no, _, _)| *no).collect();
        let first_thread = (&captured[0].1, captured[0].2);
        let all_same_thread = captured
            .iter()
            .all(|(_, b, t)| b == first_thread.0 && *t == first_thread.1);

        let single_thread = match tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => Some((board_code.clone(), *thread_no)),
            TabKind::Container => {
                if all_same_thread {
                    Some((first_thread.0.clone(), first_thread.1))
                } else {
                    None
                }
            }
            _ => None,
        };

        let author = self
            .thread_data()
            .and_then(|t| t.op().map(|p| p.clean_name()))
            .unwrap_or_default();
        let fn_ctx = build_chan_screenshot_filename_context(
            self.active_site_id().as_str(),
            single_thread.as_ref(),
            tab_title,
            &author,
            scope,
            &post_nos,
            self.view_mode,
        );
        let filename = filename_config.format_filename_now(&fn_ctx);

        Some(ScreenshotPlan {
            post_nos,
            single_thread,
            filename,
            view_mode: self.view_mode,
        })
    }

    /// Constructs a `TabSession`, `TabKind::Thread`, and resolved `ScreenshotPlan` from CLI screenshot arguments.
    pub fn from_cli_screenshot_request(
        board: &str,
        thread_no: u64,
        thread: Thread,
        posts: &[u64],
        mode: ThreadViewMode,
        expand_images: bool,
        width: f32,
    ) -> Result<(Self, TabKind, ScreenshotPlan), String> {
        Self::from_cli_screenshot_request_with_config(
            board,
            thread_no,
            thread,
            posts,
            mode,
            expand_images,
            width,
            &ScreenshotFilenameConfig::default(),
        )
    }

    /// Constructs a `TabSession`, `TabKind::Thread`, and resolved `ScreenshotPlan` from CLI screenshot arguments
    /// using the provided `filename_config`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_cli_screenshot_request_with_config(
        board: &str,
        thread_no: u64,
        thread: Thread,
        posts: &[u64],
        mode: ThreadViewMode,
        expand_images: bool,
        width: f32,
        filename_config: &ScreenshotFilenameConfig,
    ) -> Result<(Self, TabKind, ScreenshotPlan), String> {
        let inferred_site = thread
            .posts
            .first()
            .and_then(|p| p.site_id.clone())
            .unwrap_or_else(crate::model::api::SiteId::four_chan);
        Self::from_cli_screenshot_request_for_site(
            &inferred_site,
            board,
            thread_no,
            thread,
            posts,
            mode,
            expand_images,
            width,
            filename_config,
        )
    }

    /// Constructs a site-qualified `TabSession`, `TabKind::Thread`, and resolved `ScreenshotPlan`
    /// from CLI screenshot arguments.
    #[allow(clippy::too_many_arguments)]
    pub fn from_cli_screenshot_request_for_site(
        site_id: &crate::model::api::SiteId,
        board: &str,
        thread_no: u64,
        thread: Thread,
        posts: &[u64],
        mode: ThreadViewMode,
        expand_images: bool,
        width: f32,
        filename_config: &ScreenshotFilenameConfig,
    ) -> Result<(Self, TabKind, ScreenshotPlan), String> {
        let mut session = Self {
            view_mode: mode,
            ..Default::default()
        };
        session.set_active_site(site_id.clone());
        session.stream.viewport_width = width;
        session.stream.viewport_height = 900.0;
        let tab_kind = TabKind::View(ChanRoute::Thread {
            board_code: board.to_string(),
            thread_no,
            title: String::new(),
            site: site_id.as_str().to_string(),
        });

        if expand_images {
            for p in &thread.posts {
                let count = p.attachment_count();
                for att_idx in 0..count {
                    if p.attachment_at(att_idx).is_some_and(|a| !a.is_video()) {
                        session
                            .stream
                            .set_attachment_expanded(p.no, None, att_idx, true);
                    }
                }
            }
        }

        session.set_thread_data(Some(thread));

        let scope = if !posts.is_empty() {
            for &no in posts {
                let _ = session.stream.toggle_card_selected(no);
            }
            ScreenshotScope::SelectedOrFocused
        } else {
            ScreenshotScope::EntireThread
        };

        let plan = session
            .resolve_screenshot_request_with_config(&tab_kind, "", &[], scope, filename_config)
            .ok_or_else(|| "No matching posts found in thread for screenshot".to_string())?;

        Ok((session, tab_kind, plan))
    }

    /// Returns the per-attachment narrowed [`Post`]s included in `plan` that have media attachments.
    pub fn required_media_posts(&self, tab_kind: &TabKind, plan: &ScreenshotPlan) -> Vec<Post> {
        let Some(stream) = self.post_stream(tab_kind) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in stream.iter() {
            if plan.post_nos.contains(&item.post.no) && item.post.has_file() {
                let count = item.post.attachment_count();
                if count <= 1 {
                    out.push(item.post.clone());
                } else {
                    for att_idx in 0..count {
                        if let Some(ap) = item.post.single_attachment_post(att_idx) {
                            out.push(ap);
                        }
                    }
                }
            }
        }
        out
    }

    /// Resolves the canonical OP post number for `post` within this tab session.
    /// For cross-thread posts (`is_cross_thread == true`), always uses `post.op_no()` so a
    /// cross-thread OP (`resto == 0`) never borrows the host thread's OP number.
    pub fn op_no_for_post(&self, post: &crate::model::api::Post, is_cross_thread: bool) -> u64 {
        if is_cross_thread || post.resto != 0 {
            post.op_no()
        } else {
            self.thread_data()
                .and_then(|t| t.op())
                .map(|op| op.no)
                .unwrap_or(post.no)
        }
    }

    /// Annotates local quotes referencing the thread OP (`(OP)`) and/or `(You)` posts in `clean` comment text.
    pub fn annotate_clean_com_for_op(&self, clean: String, op_no: Option<u64>) -> String {
        if self.you_map.flat_you_posts.is_empty() && op_no.is_none() {
            clean
        } else {
            crate::model::api::annotate_quote_references(
                &clean,
                &self.you_map.flat_you_posts,
                op_no,
            )
        }
    }

    /// Annotates local quotes referencing the active thread OP (`(OP)`) and `(You)` posts in `clean` comment text.
    pub fn annotate_clean_com(&self, clean: String) -> String {
        let op_no = self.thread_data().and_then(|t| t.op()).map(|op| op.no);
        self.annotate_clean_com_for_op(clean, op_no)
    }

    /// Returns the cleaned and `(OP)`/`(You)`-annotated comment string for `post_no` across any loaded data in this tab.
    pub fn clean_comment_for_post(&self, tab_kind: Option<&TabKind>, post_no: u64) -> String {
        if crate::model::api::post::is_cross_thread_child_key(post_no) {
            let host_board = match tab_kind {
                Some(TabKind::View(ChanRoute::Thread { board_code, .. })) => board_code.as_str(),
                _ => "",
            };
            return self
                .cross_post_by_child_key(post_no)
                .and_then(|(p, _, b_code)| {
                    let clean = p.clean_com()?;
                    let empty = std::collections::HashMap::new();
                    let you_map = self
                        .you_posts_for_board(host_board, b_code)
                        .unwrap_or(&empty);
                    Some(crate::model::api::annotate_quote_references(
                        &clean,
                        you_map,
                        Some(p.op_no()),
                    ))
                })
                .unwrap_or_default();
        }
        let thread_op_no = self.thread_data().and_then(|t| t.op()).map(|op| op.no);
        if let Some(clean) = self.stream_index().clean_comments.get(&post_no) {
            let op_no = self
                .merged_posts()
                .iter()
                .find(|i| i.post.no == post_no)
                .map(|i| self.op_no_for_post(&i.post, false))
                .or(thread_op_no);
            return self.annotate_clean_com_for_op(clean.clone(), op_no);
        }
        if let Some(kind) = tab_kind
            && let Some((p, _, _)) = self.post_with_context_by_no(kind, post_no)
            && let Some(clean) = p.clean_com()
        {
            return self.annotate_clean_com_for_op(clean, Some(self.op_no_for_post(&p, false)));
        }
        if let Some(p) = self.thread_data().and_then(|t| t.find_post(post_no))
            && let Some(clean) = p.clean_com()
        {
            return self.annotate_clean_com_for_op(clean, Some(self.op_no_for_post(p, false)));
        }
        if let Some(item) = self.merged_posts().iter().find(|i| i.post.no == post_no)
            && let Some(clean) = item.post.clean_com()
        {
            return self
                .annotate_clean_com_for_op(clean, Some(self.op_no_for_post(&item.post, false)));
        }
        if let Some((op_no, clean)) = self.board_data().and_then(|index| {
            index.threads.iter().find_map(|t| {
                let t_op = t.op().map(|op| op.no);
                t.posts
                    .iter()
                    .find(|p| p.no == post_no)
                    .and_then(|p| p.clean_com().map(|c| (t_op.unwrap_or_else(|| p.op_no()), c)))
            })
        }) {
            return self.annotate_clean_com_for_op(clean, Some(op_no));
        }
        if let Some(clean) = self.catalog_data().and_then(|catalog| {
            catalog
                .iter()
                .find(|t| t.no == post_no)
                .and_then(|t| t.com.as_deref())
                .map(crate::model::api::clean_html_comment)
        }) {
            return clean;
        }
        if let Some(clean) = self.archive_threads().and_then(|threads| {
            threads
                .iter()
                .find(|t| t.thread_no == post_no)
                .and_then(|t| t.to_op_post().clean_com())
        }) {
            return self.annotate_clean_com(clean);
        }
        String::new()
    }

    /// Updates `focused_idx` and `stream.sub_focus` when a post comment buffer at `path` is clicked.
    pub fn focus_comment_path(
        &mut self,
        tab_kind: Option<&TabKind>,
        path: &NestedReplyPath,
        post_no: u64,
    ) {
        let prev_idx = self.stream.focused_idx;
        if let Some(&top_no) = path.first() {
            if let Some(idx) = self
                .post_stream_with_board("")
                .and_then(|stream| stream.position_by_no(top_no))
            {
                self.stream.focused_idx = idx;
            } else if let Some(index) = self.board_data() {
                if let Some((idx, is_reply, op_no)) =
                    index.threads.iter().enumerate().find_map(|(i, t)| {
                        let op_no = t.op()?.no;
                        if op_no == top_no {
                            Some((i, false, op_no))
                        } else if t.replies().iter().any(|r| r.no == top_no) {
                            Some((i, true, op_no))
                        } else {
                            None
                        }
                    })
                {
                    self.stream.focused_idx = idx;
                    if is_reply {
                        self.set_focused_nested_path(Some(vec![op_no, top_no]));
                    } else {
                        self.set_focused_nested_path(None);
                    }
                }
            } else if let Some(threads) = self.archive_threads()
                && let Some(idx) = threads
                    .iter()
                    .position(|t| t.thread_no == post_no || t.thread_no == top_no)
            {
                self.stream.focused_idx = idx;
            }
        }
        if self.thread_data().is_some()
            || !self.merged_posts().is_empty()
            || matches!(
                tab_kind,
                Some(TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
            )
        {
            if path.len() > 1 {
                self.set_focused_nested_path(Some(path.clone()));
            } else {
                self.set_focused_nested_path(None);
            }
        }
        if self.stream.focused_idx != prev_idx {
            self.bump_focus_epoch();
        }
    }

    /// Returns `true` if the OP post comment for `post_no` has been expanded beyond the default max height.
    pub fn is_comment_expanded(&self, post_no: u64) -> bool {
        self.stream.is_root_body_expanded(post_no)
    }

    /// Toggles full comment expansion for `post_no` in Board Index or Archive views, returning `true` if now expanded.
    pub fn toggle_comment_expansion(&mut self, post_no: u64) -> bool {
        let now_expanded = if self.stream.toggle_body_expanded(post_no, None) {
            self.set_pending_expand_check(vec![post_no]);
            true
        } else {
            self.set_pending_collapse_check(vec![post_no]);
            false
        };
        self.bump_comments_for_posts(&[post_no]);
        now_expanded
    }

    /// Toggles full comment expansion on the currently focused OP post in `Board` or `Archive` views.
    /// Returns `Some(post_no)` when an OP post was toggled.
    pub fn toggle_focused_op_comment_expansion(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<u64> {
        if !matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            return None;
        }
        let (post, _, _) = self.focused_post_with_context(tab_kind, filters)?;
        if post.com.as_ref().is_none_or(|c| c.trim().is_empty()) {
            return None;
        }
        let post_no = post.no;
        self.toggle_comment_expansion(post_no);
        Some(post_no)
    }

    /// Toggles full comment expansion for all visible OP posts with comments in `Board` or `Archive` views.
    /// Returns `true` if comments were expanded, or `false` if collapsed.
    pub fn toggle_all_op_comment_expansion(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> bool {
        let visible_ids: Vec<u64> = match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                let Some(index) = self.board_data() else {
                    return false;
                };
                index
                    .threads
                    .iter()
                    .filter(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    .filter_map(|t| t.op())
                    .filter(|op| op.com.as_ref().is_some_and(|c| !c.trim().is_empty()))
                    .map(|op| op.no)
                    .collect()
            }
            _ => return false,
        };

        if visible_ids.is_empty() {
            return false;
        }

        let all_expanded = visible_ids
            .iter()
            .all(|&no| self.is_comment_expanded(no));
        let focus_no = self
            .focused_post_with_context(tab_kind, filters)
            .map(|(p, _, _)| p.no)
            .filter(|no| visible_ids.contains(no))
            .or_else(|| visible_ids.first().copied());
        if all_expanded {
            self.stream.set_all_bodies_expanded(visible_ids, false);
            if let Some(no) = focus_no {
                self.set_pending_collapse_check(vec![no]);
            }
            self.bump_all_comments_and_layouts();
            false
        } else {
            self.stream.set_all_bodies_expanded(visible_ids, true);
            if let Some(no) = focus_no {
                self.set_pending_expand_check(vec![no]);
            }
            self.bump_all_comments_and_layouts();
            true
        }
    }

    /// Toggles a local quote `(path, quoted_no)` in `stream.reply_tree`.
    /// When unnesting, prunes all descendant edges and `stream.expanded_media`
    /// rooted at `[path.., quoted_no]`. Returns `true` if newly nested, `false` if unnested.
    pub fn toggle_quote_at_path(&mut self, path: NestedReplyPath, quoted_no: u64) -> bool {
        let root_no_opt = path.first().copied();
        let added = match self.stream.reply_tree.toggle_single(path.clone(), quoted_no) {
            scry_core::InlineToggleOutcome::Collapsed { pruned_prefix } => {
                self.retain_media_paths(|p| !p.starts_with(&pruned_prefix));
                if self
                    .focused_nested_path()
                    .is_some_and(|fp| fp.starts_with(&pruned_prefix))
                {
                    self.set_focused_nested_path((path.len() > 1).then(|| path.clone()));
                }
                self.set_pending_collapse_check(path);
                false
            }
            scry_core::InlineToggleOutcome::Expanded(_) => {
                self.set_pending_expand_check(path);
                true
            }
            scry_core::InlineToggleOutcome::Rejected => return false,
        };
        if let Some(root_no) = root_no_opt {
            self.bump_comments_for_posts(&[root_no]);
        } else {
            self.bump_all_comments_and_layouts();
        }
        added
    }

    /// Closes (unnests) the currently `J`/`K`-focused inline nested post (`stream.sub_focus`)
    /// along with any deeper nested descendants underneath it, stepping `sub_focus` to the next
    /// sorted sibling nested post, else the previous sibling, else the parent nested post, else
    /// back to the root post (`None`). Returns `None` if no removable nested post is focused.
    pub fn close_focused_nested_post(&mut self, tab_kind: &TabKind) -> Option<SessionTransition> {
        let focused_path = self.focused_nested_path()?.to_vec();
        if focused_path.len() < 2 {
            return None;
        }
        let root_no = *focused_path.first()?;
        let quoted_no = *focused_path.last()?;
        let parent_path = focused_path[..focused_path.len() - 1].to_vec();

        let next_focus = self.stream.reply_tree.dismiss_at_path(&focused_path)?;
        self.retain_media_paths(|p| !p.starts_with(&focused_path));
        self.set_pending_collapse_check(parent_path);
        self.bump_comments_for_posts(&[root_no]);

        let is_down = next_focus
            .as_ref()
            .and_then(|nf| nf.last())
            .is_some_and(|&k| k > quoted_no);
        self.set_focused_nested_path(next_focus.clone());

        Some(self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::FocusBody {
                index: root_no as usize,
                sub_key: next_focus,
                is_down,
            },
        ))
    }

    /// Toggles media expansion for the active attachment at `path` across `Thread`, `Container`, `Board`, and `Archive` views.
    /// Videos always return `MediaToggleOutcome::OpenVideo` without entering `stream.expanded_media`.
    pub fn toggle_media_at_path(
        &mut self,
        tab_kind: &TabKind,
        path: NestedReplyPath,
        filters: &[FilterRule],
        require_visible_if_root: bool,
    ) -> MediaToggleOutcome {
        let att_idx = path
            .last()
            .and_then(|&post_no| self.post_with_context_by_no(tab_kind, post_no))
            .map(|(p, _, _)| self.active_attachment_at_path(&path, p.attachment_count()))
            .unwrap_or(0);
        self.toggle_attachment_at_path(
            tab_kind,
            path,
            att_idx,
            filters,
            require_visible_if_root,
        )
    }

    /// Toggles media expansion for `attachment_idx` at `path`, selecting `attachment_idx` as active when `>= 2` files exist.
    pub fn toggle_attachment_at_path(
        &mut self,
        tab_kind: &TabKind,
        path: NestedReplyPath,
        attachment_idx: usize,
        filters: &[FilterRule],
        require_visible_if_root: bool,
    ) -> MediaToggleOutcome {
        let Some(&post_no) = path.last() else {
            return MediaToggleOutcome::None;
        };
        let Some(&root_no) = path.first() else {
            return MediaToggleOutcome::None;
        };
        let sub_key = (path.len() > 1).then(|| path.clone());
        let Some((post, thread_no, board_code)) = self.post_with_context_by_no(tab_kind, post_no)
        else {
            if !require_visible_if_root
                && self.thread_data().is_none()
                && self.merged_posts().is_empty()
            {
                self.stream
                    .toggle_attachment_expanded(root_no, sub_key, attachment_idx);
                self.invalidate_post_layout(root_no);
                return MediaToggleOutcome::Collapsed;
            }
            return MediaToggleOutcome::None;
        };

        let att_count = post.attachment_count();
        if att_count == 0 {
            return MediaToggleOutcome::None;
        }

        if require_visible_if_root
            && path.len() == 1
            && matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
            && !self.is_post_visible_in_tab(&post, &board_code, filters)
        {
            return MediaToggleOutcome::None;
        }

        let clamped_idx = attachment_idx.min(att_count - 1);
        if att_count >= 2 {
            self.set_active_attachment_at_path(path.clone(), clamped_idx);
        }
        let Some(att_post) = post.single_attachment_post(clamped_idx) else {
            return MediaToggleOutcome::None;
        };

        if att_post.is_video() {
            return MediaToggleOutcome::OpenVideo {
                post: att_post,
                thread_no,
                board_code,
            };
        }

        let is_now_expanded = self
            .stream
            .toggle_attachment_expanded(root_no, sub_key, clamped_idx);
        if is_now_expanded {
            self.last_interactively_expanded_media = Some((path.clone(), clamped_idx));
        } else if self
            .last_interactively_expanded_media
            .as_ref()
            .is_some_and(|(p, idx)| p == &path && *idx == clamped_idx)
        {
            self.last_interactively_expanded_media = None;
        }
        self.invalidate_post_layout(root_no);
        self.set_pending_attachment_media_check(path, clamped_idx);
        if is_now_expanded {
            MediaToggleOutcome::ExpandedImage {
                post: att_post,
                thread_no,
                board_code,
            }
        } else {
            MediaToggleOutcome::Collapsed
        }
    }

    /// Returns the [`scry_core::MediaExpansionMode`] (`Thumbnail`, `Fit`, or `FullResolution`)
    /// for attachment `0` at `path`.
    pub fn media_expansion_mode_at_path(&self, path: &[u64]) -> scry_core::MediaExpansionMode {
        self.attachment_expansion_mode_at_path(path, 0)
    }

    /// Returns the [`scry_core::MediaExpansionMode`] (`Thumbnail`, `Fit`, or `FullResolution`)
    /// for `attachment_idx` at `path`.
    pub fn attachment_expansion_mode_at_path(
        &self,
        path: &[u64],
        attachment_idx: usize,
    ) -> scry_core::MediaExpansionMode {
        let Some(&root_no) = path.first() else {
            return scry_core::MediaExpansionMode::Thumbnail;
        };
        if path.len() == 1 {
            self.stream
                .attachment_expansion_mode(root_no, None, attachment_idx)
        } else {
            self.stream
                .attachment_expansion_mode(root_no, Some(&path.to_vec()), attachment_idx)
        }
    }

    /// Toggles `Fit ↔ FullResolution` (`1:1`) zoom for the active attachment at `path` (expanding
    /// directly to `FullResolution` if currently a `Thumbnail`) on `Thread`, `Container`, and `Archive` tabs.
    pub fn toggle_media_zoom_at_path(
        &mut self,
        tab_kind: &TabKind,
        path: NestedReplyPath,
        filters: &[FilterRule],
        require_visible_if_root: bool,
    ) -> MediaToggleOutcome {
        let att_idx = path
            .last()
            .and_then(|&post_no| self.post_with_context_by_no(tab_kind, post_no))
            .map(|(p, _, _)| self.active_attachment_at_path(&path, p.attachment_count()))
            .unwrap_or(0);
        self.toggle_attachment_zoom_at_path(
            tab_kind,
            path,
            att_idx,
            filters,
            require_visible_if_root,
        )
    }

    /// Toggles `Fit ↔ FullResolution` (`1:1`) zoom for `attachment_idx` at `path`.
    pub fn toggle_attachment_zoom_at_path(
        &mut self,
        tab_kind: &TabKind,
        path: NestedReplyPath,
        attachment_idx: usize,
        filters: &[FilterRule],
        require_visible_if_root: bool,
    ) -> MediaToggleOutcome {
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
        ) {
            return MediaToggleOutcome::None;
        }
        let Some(&post_no) = path.last() else {
            return MediaToggleOutcome::None;
        };
        let Some(&root_no) = path.first() else {
            return MediaToggleOutcome::None;
        };
        let Some((post, thread_no, board_code)) = self.post_with_context_by_no(tab_kind, post_no)
        else {
            return MediaToggleOutcome::None;
        };
        let att_count = post.attachment_count();
        if att_count == 0 {
            return MediaToggleOutcome::None;
        }
        if require_visible_if_root
            && path.len() == 1
            && matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
            && !self.is_post_visible_in_tab(&post, &board_code, filters)
        {
            return MediaToggleOutcome::None;
        }

        let clamped_idx = attachment_idx.min(att_count - 1);
        if att_count >= 2 {
            self.set_active_attachment_at_path(path.clone(), clamped_idx);
        }
        let Some(att_post) = post.single_attachment_post(clamped_idx) else {
            return MediaToggleOutcome::None;
        };
        if att_post.is_video() {
            return MediaToggleOutcome::None;
        }
        let is_gif = att_post
            .ext
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
        if is_gif {
            return MediaToggleOutcome::None;
        }

        let sub_key = (path.len() > 1).then(|| path.clone());
        let mode = self
            .stream
            .toggle_attachment_zoom(root_no, sub_key, clamped_idx);
        if mode.is_expanded() {
            self.last_interactively_expanded_media = Some((path.clone(), clamped_idx));
        }
        self.invalidate_post_layout(root_no);
        self.set_pending_attachment_media_check(path, clamped_idx);
        match mode {
            scry_core::MediaExpansionMode::FullResolution => MediaToggleOutcome::ExpandedImage {
                post: att_post,
                thread_no,
                board_code,
            },
            _ => MediaToggleOutcome::Collapsed,
        }
    }

    /// Cycles the active [`PostAttachment`] (`0..N`) on the focused post or inline nested reply
    /// (`}` / `{` / `Shift+]` / `Shift+[` / `Shift+Right` / `Shift+Left`), or steps to the next/prev
    /// `Gallery` attachment tile when in `Gallery` mode.
    pub fn cycle_active_attachment(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        forward: bool,
    ) -> SessionTransition {
        if self.view_mode == ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
        {
            return if forward {
                self.navigate_next(tab_kind, filters)
            } else {
                self.navigate_prev(tab_kind, filters)
            };
        }

        let Some((post, _, _)) = self.focused_post_with_context(tab_kind, filters) else {
            return SessionTransition::default();
        };
        let count = post.attachment_count();
        if count < 2 {
            return SessionTransition::default();
        }
        let path: NestedReplyPath = if let Some(nested) = self.focused_nested_path() {
            nested.to_vec()
        } else if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            vec![post.no]
        } else {
            vec![post.stream_key()]
        };
        let cur = self.active_attachment_at_path(&path, count);
        let next = if forward {
            (cur + 1) % count
        } else {
            cur.checked_sub(1).unwrap_or(count - 1)
        };
        let scroll = if self.attachment_expansion_mode_at_path(&path, next)
            != scry_core::MediaExpansionMode::Thumbnail
            && let Some(&item_key) = path.first()
        {
            Some(scry_plugin_sdk::ScrollOp::AlignItem {
                item_key,
                sub_path: (path.len() > 1).then(|| path.clone()),
                slot: scry_plugin_sdk::ScrollSlot::for_media_attachment(next),
                mode: scry_plugin_sdk::ScrollAlignMode::ExpandedMedia {
                    is_expanded: true,
                    is_selected: true,
                },
            })
        } else {
            None
        };
        self.set_active_attachment_at_path(path, next);
        SessionTransition {
            scroll,
            ..SessionTransition::default()
        }
    }

    /// Expands or collapses all non-video image/GIF attachments (`0..N`) on the currently focused
    /// post or inline nested reply (`Alt+e`), returning narrowed `(Post, thread_no, board_code)`
    /// entries for newly expanded attachments that require original downloads.
    pub fn toggle_focused_post_all_attachments(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Vec<(Post, u64, String)> {
        let Some((post, thread_no, board_code)) = self.focused_post_with_context(tab_kind, filters)
        else {
            return Vec::new();
        };
        let count = post.attachment_count();
        if count == 0 {
            return Vec::new();
        }
        let path: NestedReplyPath = if let Some(nested) = self.focused_nested_path() {
            nested.to_vec()
        } else if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            vec![post.no]
        } else {
            vec![post.stream_key()]
        };
        let Some(&root_no) = path.first() else {
            return Vec::new();
        };
        let sub_key = (path.len() > 1).then(|| path.clone());
        let non_video_indices: Vec<usize> = (0..count)
            .filter(|&idx| post.attachment_at(idx).is_some_and(|a| !a.is_video()))
            .collect();
        if non_video_indices.is_empty() {
            return Vec::new();
        }
        let all_expanded = non_video_indices
            .iter()
            .all(|&idx| self.stream.is_attachment_expanded(root_no, sub_key.as_ref(), idx));

        let mut downloads = Vec::new();
        if all_expanded {
            for idx in non_video_indices {
                self.stream
                    .set_attachment_expanded(root_no, sub_key.clone(), idx, false);
            }
        } else {
            for idx in non_video_indices {
                self.stream
                    .set_attachment_expanded(root_no, sub_key.clone(), idx, true);
                if let Some(ap) = post.single_attachment_post(idx) {
                    downloads.push((ap, thread_no, board_code.clone()));
                }
            }
        }
        let target_att_idx = self.active_attachment_at_path(&path, count);
        if all_expanded {
            if self
                .last_interactively_expanded_media
                .as_ref()
                .is_some_and(|(p, _)| p == &path)
            {
                self.last_interactively_expanded_media = None;
            }
        } else {
            self.last_interactively_expanded_media = Some((path.clone(), target_att_idx));
        }
        self.invalidate_post_layout(root_no);
        self.set_pending_attachment_media_check(path, target_att_idx);
        downloads
    }

    /// Toggles inline expansion for all non-video image/GIF attachments across the active `Thread`, `Container`, or `Archive`.
    /// Returns the list of `(Post, thread_no, board_code)` that need original downloads.
    pub fn toggle_all_inline_media(&mut self, tab_kind: &TabKind) -> Vec<(Post, u64, String)> {
        if let Some(stream) = self.post_stream(tab_kind) {
            let mut expandable_slots: Vec<(u64, usize)> = Vec::new();
            let mut all_download_slots: Vec<(Post, u64, String)> = Vec::new();
            for item in stream.iter() {
                let count = item.post.attachment_count();
                if count == 0 {
                    continue;
                }
                let pk = item.post.stream_key();
                for att_idx in 0..count {
                    if item
                        .post
                        .attachment_at(att_idx)
                        .is_some_and(|a| !a.is_video())
                    {
                        expandable_slots.push((pk, att_idx));
                        if let Some(ap) = item.post.single_attachment_post(att_idx) {
                            all_download_slots.push((ap, item.thread_no, item.board_code.to_string()));
                        }
                    }
                }
            }
            let all_already_expanded = !expandable_slots.is_empty()
                && expandable_slots
                    .iter()
                    .all(|&(no, att_idx)| self.stream.is_attachment_expanded(no, None, att_idx));
            let focused_post_no = self
                .focused_nested_path()
                .and_then(|p| p.first().copied())
                .or_else(|| {
                    stream
                        .get(self.stream.focused_idx)
                        .map(|item| item.post.stream_key())
                })
                .or_else(|| stream.get(0).map(|item| item.post.stream_key()));

            let downloads: Vec<(Post, u64, String)> = if all_already_expanded {
                self.stream.clear_expanded_media();
                Vec::new()
            } else {
                for (no, att_idx) in expandable_slots {
                    self.stream.set_attachment_expanded(no, None, att_idx, true);
                }
                all_download_slots
            };
            self.invalidate_all_layouts();

            if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
                && let Some(p_no) = focused_post_no
            {
                self.stream.pending_post_layout_check = None;
                self.set_pending_scroll_target(p_no);
            }

            return downloads;
        }
        Vec::new()
    }

    /// Updates `view_mode`, advances `focused_idx` to the next visible post if toggling into a filtered
    /// mode while focused on a hidden post, and sets `pending_scroll_target`.
    pub fn apply_view_mode(
        &mut self,
        mode: ThreadViewMode,
        board_code: &str,
        filters: &[FilterRule],
    ) {
        let is_toggling_filtered_mode = mode != ThreadViewMode::All;
        self.view_mode = mode;
        self.stream
            .set_selected_only(mode == ThreadViewMode::SelectedOnly);
        let nested_focus_no = self.focused_nested_path().and_then(|p| p.last().copied());
        let vis = self.stream_visibility(board_code, filters);

        let resolved = self.post_stream_with_board(board_code).and_then(|stream| {
            if stream.is_empty() {
                return None;
            }
            let mut next_idx = nested_focus_no
                .and_then(|no| {
                    stream
                        .iter()
                        .find(|it| it.post.stream_key() == no || it.post.no == no)
                        .map(|it| it.index)
                })
                .unwrap_or(self.stream.focused_idx)
                .min(stream.len() - 1);
            if is_toggling_filtered_mode
                && vis.visible_indices.binary_search(&next_idx).is_err()
                && !vis.visible_indices.is_empty()
            {
                let pos = vis.visible_indices.partition_point(|&i| i < next_idx);
                next_idx = if pos < vis.visible_indices.len() {
                    vis.visible_indices[pos]
                } else {
                    vis.visible_indices[0]
                };
            }
            let clamped = next_idx.min(stream.len() - 1);
            let post_no = stream.get(clamped)?.post.stream_key();
            Some((clamped, post_no))
        });

        self.set_focused_nested_path(None);
        if let Some((next_idx, post_no)) = resolved {
            self.stream.focused_idx = next_idx;
            self.set_pending_scroll_target(post_no);
        }
        self.bump_stream_items_epoch();
        self.bump_focus_epoch();
    }

    /// Updates `search_filter` and advances `focused_idx` to the next visible post if the current post is hidden.
    pub fn apply_search_filter(
        &mut self,
        query: String,
        board_code: &str,
        filters: &[FilterRule],
    ) {
        self.search_filter = query;
        let next_vis = if self.post_stream_with_board(board_code).is_some() {
            let vis = self.stream_visibility(board_code, filters);
            if vis.visible_indices.binary_search(&self.stream.focused_idx).is_ok()
                || vis.visible_indices.is_empty()
            {
                None
            } else {
                let pos = vis
                    .visible_indices
                    .partition_point(|&i| i < self.stream.focused_idx);
                Some(if pos < vis.visible_indices.len() {
                    vis.visible_indices[pos]
                } else {
                    vis.visible_indices[0]
                })
            }
        } else {
            None
        };
        if let Some(first_vis) = next_vis {
            self.stream.focused_idx = first_vis;
            self.bump_focus_epoch();
        }
        self.bump_stream_items_epoch();
    }

    /// Records the current cursor position and `scroll_y` into `stream.jump_list` and focuses
    /// `target_post_no` if found in the active stream.
    pub fn jump_to_local_post(&mut self, target_post_no: u64) -> Option<usize> {
        let (idx, cur_no) = self.post_stream_with_board("").and_then(|stream| {
            let idx = stream.position_by_no(target_post_no)?;
            let cur_no = stream
                .get(self.stream.focused_idx)
                .map(|item| item.post.stream_key());
            Some((idx, cur_no))
        })?;
        if let Some(post_no) = cur_no {
            self.stream
                .jump_list
                .record_jump(scry_core::StreamJumpEntry::new(
                    post_no,
                    self.stream.sub_focus.clone(),
                    self.stream.scroll_y,
                ));
        }
        self.stream.focused_idx = idx;
        self.set_focused_nested_path(None);
        self.bump_focus_epoch();
        Some(idx)
    }

    /// Focuses and aligns the body of `item_no` (or `nested_path`), arming two-phase realignment.
    pub fn focus_and_align_post_body(
        &mut self,
        tab_kind: &TabKind,
        item_no: u64,
        nested_path: Option<NestedReplyPath>,
        is_down: bool,
    ) -> SessionTransition {
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::FocusBody {
                index: item_no as usize,
                sub_key: nested_path,
                is_down,
            },
        )
    }

    /// Jumps to `target_post_no` in the local stream and returns a card-edge alignment transition.
    pub fn jump_to_local_post_and_align_card(
        &mut self,
        tab_kind: &TabKind,
        target_post_no: u64,
        align_top: bool,
    ) -> Option<SessionTransition> {
        self.jump_to_local_post(target_post_no)?;
        Some(self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::AlignEdge {
                index: target_post_no as usize,
                sub_key: None,
                align_top,
            },
        ))
    }

    /// Jumps to `target_post_no` in the local stream and returns a card focus-step transition.
    pub fn jump_to_local_post_and_focus_card(
        &mut self,
        tab_kind: &TabKind,
        target_post_no: u64,
        is_down: bool,
    ) -> Option<SessionTransition> {
        self.jump_to_local_post(target_post_no)?;
        Some(self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::FocusStep {
                index: target_post_no as usize,
                sub_key: None,
                is_down,
            },
        ))
    }

    /// Returns the filtered and sorted catalog threads matching the active `catalog_sort` and search/rules.
    pub fn visible_catalog_threads<'a>(
        &'a self,
        board_code: &str,
        filters: &[FilterRule],
    ) -> Vec<&'a CatalogThread> {
        let mut list: Vec<&'a CatalogThread> = if let Some(threads) = self.catalog_data() {
            let compiled = CompiledSearchFilter::new(&self.search_filter);
            threads
                .iter()
                .filter(|t| is_catalog_thread_visible_compiled(t, board_code, &compiled, filters))
                .collect()
        } else {
            Vec::new()
        };

        match self.catalog_sort() {
            CatalogSort::BumpOrder => {}
            CatalogSort::Date => {
                list.sort_by_key(|a| {
                    std::cmp::Reverse((
                        if a.time_is_bump_fallback { 0 } else { a.time },
                        a.no,
                    ))
                });
            }
            CatalogSort::Replies => {
                list.sort_by_key(|a| std::cmp::Reverse((a.replies.unwrap_or(0), a.no)));
            }
            CatalogSort::Images => {
                list.sort_by_key(|a| std::cmp::Reverse((a.images.unwrap_or(0), a.no)));
            }
        }

        list
    }

    pub fn compile_in_page_search(&self) -> Option<&scry_plugin_sdk::CompiledTextMatcher> {
        (!self.in_page_search_matcher.is_empty()).then_some(&self.in_page_search_matcher)
    }

}
