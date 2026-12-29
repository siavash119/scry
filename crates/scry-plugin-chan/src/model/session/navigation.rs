use super::*;

impl TabSession {
    pub fn matching_visible_post_indices(
        &self,
        board_code: &str,
        filters: &[FilterRule],
    ) -> Vec<usize> {
        let Some(re) = self.compile_in_page_search() else {
            return Vec::new();
        };

        let comment_matches = |eff_board: &str, clean: &str| {
            if re.is_match(clean) {
                return true;
            }
            if crate::model::api::board_has_math_tags(eff_board, &[])
                && crate::model::api::contains_math_or_eqn_tag(clean)
            {
                let rendered = crate::model::api::format_math_tags_plain(clean);
                return re.is_match(&rendered);
            }
            false
        };

        if let Some(stream) = self.post_stream_with_board(board_code) {
            let vis = self.stream_visibility(board_code, filters);
            let idx_data = self.stream_index();
            vis.visible_indices
                .iter()
                .copied()
                .filter(|&idx| {
                    let Some(item) = stream.get(idx) else {
                        return false;
                    };
                    let p = item.post;
                    let eff_board = if item.board_code.is_empty() {
                        board_code
                    } else {
                        item.board_code
                    };
                    let mut no_buf = [0u8; 20];
                    let no_str = format_u64_stack(p.no, &mut no_buf);
                    if re.is_match(no_str) {
                        return true;
                    }
                    if let Some(clean) = idx_data.clean_comments.get(&p.no) {
                        if comment_matches(eff_board, clean) {
                            return true;
                        }
                    } else if p.clean_com().is_some_and(|c| comment_matches(eff_board, &c)) {
                        return true;
                    }
                    p.clean_sub().is_some_and(|s| re.is_match(&s))
                        || re.is_match(&p.clean_name())
                })
                .collect()
        } else if let Some(index) = self.board_data() {
            (0..index.threads.len())
                .filter(|&i| {
                    let thread = &index.threads[i];
                    if !is_thread_visible(thread, board_code, &self.search_filter, filters) {
                        return false;
                    }
                    if let Some(op) = thread.op() {
                        let eff_board = op.effective_board(board_code);
                        if comment_matches(eff_board, &op.clean_com().unwrap_or_default())
                            || re.is_match(&op.clean_sub().unwrap_or_default())
                            || re.is_match(&op.clean_name())
                            || re.is_match(&op.no.to_string())
                        {
                            return true;
                        }
                    }
                    thread.replies().iter().any(|r| {
                        let eff_board = r.effective_board(board_code);
                        comment_matches(eff_board, &r.clean_com().unwrap_or_default())
                            || re.is_match(&r.clean_sub().unwrap_or_default())
                            || re.is_match(&r.clean_name())
                            || re.is_match(&r.no.to_string())
                    })
                })
                .collect()
        } else if let Some(archives) = self.archive_threads() {
            (0..archives.len())
                .filter(|&i| {
                    let r = &archives[i];
                    if !self.is_archive_record_visible_in_view(r) {
                        return false;
                    }
                    let no_str = r.thread_no.to_string();
                    comment_matches(&r.board, r.comment.as_deref().unwrap_or_default())
                        || re.is_match(r.subject.as_deref().unwrap_or_default())
                        || re.is_match(r.author.as_deref().unwrap_or_default())
                        || re.is_match(&no_str)
                        || re.is_match(&r.board)
                })
                .collect()
        } else if self.catalog_data().is_some() {
            let visible = self.visible_catalog_threads(board_code, filters);
            (0..visible.len())
                .filter(|&i| {
                    let thread = visible[i];
                    let eff_board = thread.effective_board(board_code);
                    let sub = thread.clean_sub();
                    let com = thread.clean_com();
                    let name = &thread.name;
                    let no_str = thread.no.to_string();
                    let fn_str = thread.filename.as_deref().unwrap_or_default();
                    re.is_match(sub)
                        || comment_matches(eff_board, com)
                        || re.is_match(name)
                        || re.is_match(&no_str)
                        || re.is_match(fn_str)
                })
                .collect()
        } else {
            Vec::new()
        }
    }

    /// Projects visible `Gallery` tiles (`1` tile per [`crate::model::api::post::PostAttachment`])
    /// across `stream`.
    pub fn visible_gallery_tiles<'a>(
        &self,
        stream: &'a PostStream<'a>,
        default_board: &str,
        filters: &[FilterRule],
    ) -> Vec<GalleryTileRef<'a>> {
        let vis = self.stream_visibility(default_board, filters);
        let mut tiles = Vec::with_capacity(vis.visible_indices.len());
        for &idx in &vis.visible_indices {
            let Some(item) = stream.get(idx) else {
                continue;
            };
            let count = item.post.attachment_count();
            if count == 0 {
                continue;
            }
            let pk = item.post.stream_key();
            for att_idx in 0..count {
                tiles.push(GalleryTileRef {
                    item,
                    attachment_idx: att_idx,
                    attachment_count: count,
                    tile_key: Self::gallery_tile_item_key(pk, att_idx),
                });
            }
        }
        tiles
    }

    pub(super) fn visible_stream_indices_and_keys(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> (Vec<usize>, Vec<u64>) {
        if matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
        ) {
            let default_board = match tab_kind {
                TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
                _ => "",
            };
            let vis = self.stream_visibility(default_board, filters);
            let indices = vis.visible_indices.clone();
            let keys = indices
                .iter()
                .map(|&i| self.stream_item_id_at(i, tab_kind, filters).unwrap_or(i as u64))
                .collect();
            (indices, keys)
        } else {
            let total_items = self.stream_item_len(tab_kind, filters);
            let mut indices = Vec::new();
            let mut keys = Vec::new();
            for i in 0..total_items {
                if self.is_stream_item_visible(i, tab_kind, filters) {
                    indices.push(i);
                    keys.push(self.stream_item_id_at(i, tab_kind, filters).unwrap_or(i as u64));
                }
            }
            (indices, keys)
        }
    }

    /// Marks posts up through `pos` (in a thread of length `total_posts`) as read, clamping
    /// `unread_count` and recalculating `unread_you_count`.
    pub fn mark_thread_index_read(&mut self, pos: usize, total_posts: usize) {
        let first_unread = total_posts.saturating_sub(self.unread_count);
        if pos >= first_unread {
            let remaining = total_posts.saturating_sub(pos + 1);
            self.unread_count = self.unread_count.min(remaining);
            self.recalculate_unread_you_count();
        }
    }

    /// Computes the active catalog grid column count from the current viewport width using the
    /// exact card width, gap, and padding constants shared by Iced and egui catalog renderers.
    pub fn catalog_grid_columns(&self) -> usize {
        use crate::core::geometry::{
            CATALOG_CARD_OUTER_WIDTH, GRID_CARD_GAP, GRID_VIEWPORT_PADDING,
        };
        let avail_w = self
            .stream
            .effective_grid_inner_width(GRID_VIEWPORT_PADDING, CATALOG_CARD_OUTER_WIDTH);
        scry_core::compute_uniform_grid_columns(avail_w, CATALOG_CARD_OUTER_WIDTH, GRID_CARD_GAP)
            .max(1)
    }

    /// Computes the active gallery grid column count from the current viewport width using the
    /// exact card width, gap, and padding constants shared by Iced and egui gallery renderers.
    pub fn gallery_grid_columns(&self) -> usize {
        use crate::core::geometry::{
            GALLERY_CARD_OUTER_WIDTH, GRID_CARD_GAP, GRID_VIEWPORT_PADDING,
        };
        let avail_w = self
            .stream
            .effective_grid_inner_width(GRID_VIEWPORT_PADDING, GALLERY_CARD_OUTER_WIDTH);
        scry_core::compute_uniform_grid_columns(avail_w, GALLERY_CARD_OUTER_WIDTH, GRID_CARD_GAP)
            .max(1)
    }

    /// Returns `true` when this tab is a `Thread` or `Container` displaying `ThreadViewMode::Gallery`.
    pub fn is_gallery_grid_view(&self, tab_kind: &TabKind) -> bool {
        self.view_mode == ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
    }

    /// Returns `true` when this tab is currently displaying a 2D uniform grid (`Catalog` route or
    /// `Thread` / `Container` in `ThreadViewMode::Gallery`).
    pub fn is_grid_view(&self, tab_kind: &TabKind) -> bool {
        matches!(tab_kind, TabKind::View(ChanRoute::Catalog { .. }))
            || self.is_gallery_grid_view(tab_kind)
    }

    /// Effective catalog navigation mode for this tab (per-tab toggle override or resolved setting).
    pub fn effective_catalog_navigation_mode(
        &self,
        default_mode: scry_core::CatalogNavigationMode,
    ) -> scry_core::CatalogNavigationMode {
        self.catalog_navigation_mode_override
            .unwrap_or(default_mode)
    }

    /// 2D Vim grid navigation (`Left`, `Right`, `Up`, `Down`) for `Catalog` and `Gallery` views.
    ///
    /// - `Left` / `Right` move within the current row, clamping at row edges.
    /// - `Down` / `Up` move one full row down/up, clamping to the last item when stepping onto a
    ///   shorter final row, and snapping to start/end at vertical boundaries.
    pub fn navigate_catalog_grid(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        direction: CatalogGridDirection,
    ) -> SessionTransition {
        self.navigate_catalog_grid_with_count(tab_kind, filters, direction, 1)
    }

    /// 2D Vim grid navigation (`Left`, `Right`, `Up`, `Down`) with a Vim `[count]` step multiplier
    /// for `Catalog` and `ThreadViewMode::Gallery` views.
    pub fn navigate_catalog_grid_with_count(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        direction: CatalogGridDirection,
        count: usize,
    ) -> SessionTransition {
        if self.is_gallery_grid_view(tab_kind) {
            return self.navigate_gallery_grid_with_count(tab_kind, filters, direction, count);
        }
        let total_items = self.stream_item_len(tab_kind, filters);
        if total_items == 0 {
            return match direction {
                CatalogGridDirection::Down => self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapEnd,
                ),
                CatalogGridDirection::Up => self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapStart,
                ),
                CatalogGridDirection::Left | CatalogGridDirection::Right => {
                    SessionTransition::default()
                }
            };
        }
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if vis_indices.is_empty() {
            return SessionTransition::default();
        }
        let cur_i = self.stream.focused_idx.min(total_items - 1);
        let vis_pos = match vis_indices.binary_search(&cur_i) {
            Ok(pos) => pos,
            Err(insert_pos) => insert_pos.min(vis_indices.len() - 1),
        };
        let cols = self.catalog_grid_columns();
        let len = vis_indices.len();
        let row = vis_pos / cols;
        let last_row = len.saturating_sub(1) / cols;

        let dir = match direction {
            CatalogGridDirection::Left => scry_core::CatalogGridDir::Left,
            CatalogGridDirection::Right => scry_core::CatalogGridDir::Right,
            CatalogGridDirection::Down => scry_core::CatalogGridDir::Down,
            CatalogGridDirection::Up => scry_core::CatalogGridDir::Up,
        };
        let target_vis_pos =
            scry_core::step_catalog_grid(vis_pos, len, cols, dir, true, count.max(1));
        if target_vis_pos == vis_pos {
            return match direction {
                CatalogGridDirection::Down if row >= last_row => self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapEnd,
                ),
                CatalogGridDirection::Up if row == 0 => self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapStart,
                ),
                _ => SessionTransition::default(),
            };
        }

        let next_idx = vis_indices[target_vis_pos];
        let target_item_key = vis_keys
            .get(target_vis_pos)
            .copied()
            .unwrap_or(next_idx as u64);
        self.stream.focused_idx = next_idx;
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::FocusStep {
                index: target_item_key as usize,
                sub_key: None,
                is_down: target_vis_pos >= vis_pos,
            },
        )
    }

    /// 2D Vim grid navigation (`Left`, `Right`, `Up`, `Down`) over flattened per-attachment
    /// tiles in `ThreadViewMode::Gallery` (`Thread` and `Container` tabs).
    fn navigate_gallery_grid_with_count(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        direction: CatalogGridDirection,
        count: usize,
    ) -> SessionTransition {
        let default_board = match tab_kind {
            TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        let total_items = self.stream_item_len(tab_kind, filters);
        let tiles: Vec<(usize, u64, usize, u64)> = self
            .post_stream(tab_kind)
            .map(|stream| {
                self.visible_gallery_tiles(&stream, default_board, filters)
                    .into_iter()
                    .map(|t| (t.item.index, t.item.post.stream_key(), t.attachment_idx, t.tile_key))
                    .collect()
            })
            .unwrap_or_default();

        if tiles.is_empty() {
            return match direction {
                CatalogGridDirection::Down => self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapEnd,
                ),
                CatalogGridDirection::Up => self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapStart,
                ),
                CatalogGridDirection::Left | CatalogGridDirection::Right => {
                    SessionTransition::default()
                }
            };
        }

        let cur_i = self.stream.focused_idx.min(total_items.saturating_sub(1));
        let cur_tile_pos = tiles
            .iter()
            .position(|&(item_idx, pk, att_idx, _)| {
                if item_idx != cur_i {
                    return false;
                }
                let att_count = tiles
                    .iter()
                    .filter(|&&(i, _, _, _)| i == item_idx)
                    .count()
                    .max(1);
                att_idx == self.active_attachment_at_path(&[pk], att_count)
            })
            .or_else(|| tiles.iter().position(|&(item_idx, _, _, _)| item_idx >= cur_i))
            .unwrap_or_else(|| tiles.len() - 1);

        let cols = self.gallery_grid_columns();
        let len = tiles.len();
        let row = cur_tile_pos / cols;
        let last_row = len.saturating_sub(1) / cols;

        let dir = match direction {
            CatalogGridDirection::Left => scry_core::CatalogGridDir::Left,
            CatalogGridDirection::Right => scry_core::CatalogGridDir::Right,
            CatalogGridDirection::Down => scry_core::CatalogGridDir::Down,
            CatalogGridDirection::Up => scry_core::CatalogGridDir::Up,
        };
        let target_pos =
            scry_core::step_catalog_grid(cur_tile_pos, len, cols, dir, true, count.max(1));
        if target_pos == cur_tile_pos {
            return match direction {
                CatalogGridDirection::Down if row >= last_row => {
                    if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                        self.unread_count = 0;
                        self.unread_you_count = 0;
                    }
                    self.apply_scroll_target_transition(
                        tab_kind,
                        scry_core::StreamScrollTarget::SnapEnd,
                    )
                }
                CatalogGridDirection::Up if row == 0 => self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapStart,
                ),
                _ => SessionTransition::default(),
            };
        }

        let (next_idx, next_pk, next_att, next_tile_key) = tiles[target_pos];
        self.stream.focused_idx = next_idx;
        self.set_active_attachment_at_path(vec![next_pk], next_att);
        self.set_focused_nested_path(None);
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }))
            && target_pos > cur_tile_pos
        {
            let first_unread = total_items.saturating_sub(self.unread_count);
            if next_idx >= first_unread {
                let remaining = total_items.saturating_sub(next_idx + 1);
                self.unread_count = self.unread_count.min(remaining);
                self.recalculate_unread_you_count();
            }
        }
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::FocusStep {
                index: next_tile_key as usize,
                sub_key: None,
                is_down: target_pos >= cur_tile_pos,
            },
        )
    }

    /// Advances focus to the next visible item in the active `PostStream` or `Catalog` (`j`).
    pub fn navigate_next(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> SessionTransition {
        if self.archive_site_picker_open() {
            let total = 1 + self.archive_sites().len();
            let s = self.archive_session_mut();
            s.site_picker_idx = (s.site_picker_idx + 1) % total;
            return SessionTransition::default();
        }
        if self.archive_board_picker_open() {
            let total = 1 + self.archive_boards().len();
            let s = self.archive_session_mut();
            s.board_picker_idx = (s.board_picker_idx + 1) % total;
            return SessionTransition::default();
        }
        let total_items = self.stream_item_len(tab_kind, filters);
        if total_items == 0 {
            return if matches!(tab_kind, TabKind::View(ChanRoute::Catalog { .. })) {
                self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapEnd,
                )
            } else {
                SessionTransition::default()
            };
        }
        let cur_i = self.stream.focused_idx.min(total_items - 1);
        if self.view_mode != ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
            && self.stream.sub_focus.as_deref().is_some_and(|p| p.len() >= 2)
        {
            return self.step_nested_sibling(tab_kind, true);
        }
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if self.view_mode == ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
            && vis_indices.binary_search(&cur_i).is_ok()
            && let Some((pk, count)) = self
                .post_stream(tab_kind)
                .and_then(|s| s.get(cur_i))
                .map(|it| (it.post.stream_key(), it.post.attachment_count()))
        {
            let cur_att = self.active_attachment_at_path(&[pk], count);
            if cur_att + 1 < count {
                let next_att = cur_att + 1;
                self.set_active_attachment_at_path(vec![pk], next_att);
                let tile_key = Self::gallery_tile_item_key(pk, next_att);
                return self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::FocusStep {
                        index: tile_key as usize,
                        sub_key: None,
                        is_down: true,
                    },
                );
            }
        }

        let preserve_sub = matches!(tab_kind, TabKind::View(ChanRoute::Catalog { .. }));
        let next_idx = match vis_indices.binary_search(&cur_i) {
            Ok(vis_pos) => {
                let saved_sub = self.stream.sub_focus.clone();
                self.stream.focused_idx = vis_pos;
                let res = self
                    .stream
                    .execute_command(scry_core::StreamCommand::Next, &vis_keys, 80.0);
                let resolved_raw = vis_indices.get(self.stream.focused_idx).copied().unwrap_or(cur_i);
                self.stream.focused_idx = resolved_raw;
                if preserve_sub {
                    self.stream.sub_focus = saved_sub;
                }
                if matches!(res.scroll_target, Some(scry_core::StreamScrollTarget::SnapEnd)) {
                    None
                } else {
                    Some(resolved_raw)
                }
            }
            Err(insert_pos) => vis_indices.get(insert_pos).copied(),
        };

        if let Some(idx) = next_idx {
            self.stream.focused_idx = idx;
            if self.view_mode == ThreadViewMode::Gallery
                && let Some(pk) = self
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(idx))
                    .map(|it| it.post.stream_key())
            {
                self.set_active_attachment_at_path(vec![pk], 0);
            }
            if !preserve_sub {
                self.set_focused_nested_path(None);
            }
            if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                let first_unread = total_items.saturating_sub(self.unread_count);
                if idx >= first_unread {
                    let remaining = total_items.saturating_sub(idx + 1);
                    self.unread_count = self.unread_count.min(remaining);
                    self.recalculate_unread_you_count();
                }
            }
            if let Some(item_no) = self.stream_item_id_at(idx, tab_kind, filters) {
                let target_no = if self.view_mode == ThreadViewMode::Gallery {
                    Self::gallery_tile_item_key(item_no, 0)
                } else {
                    item_no
                };
                return self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::FocusStep {
                        index: target_no as usize,
                        sub_key: None,
                        is_down: true,
                    },
                );
            }
            self.bump_focus_epoch();
            return SessionTransition {
                scroll: None,
                badge: matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }))
                    .then(|| self.tab_badge(false)),
                auto_title: None,
            };
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
            self.unread_count = 0;
            self.unread_you_count = 0;
        }
        self.apply_scroll_target_transition(tab_kind, scry_core::StreamScrollTarget::SnapEnd)
    }

    /// Moves focus to the previous visible item in the active `PostStream` or `Catalog` (`k`).
    pub fn navigate_prev(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> SessionTransition {
        if self.archive_site_picker_open() {
            let total = 1 + self.archive_sites().len();
            let s = self.archive_session_mut();
            s.site_picker_idx = s
                .site_picker_idx
                .checked_sub(1)
                .unwrap_or(total.saturating_sub(1));
            return SessionTransition::default();
        }
        if self.archive_board_picker_open() {
            let total = 1 + self.archive_boards().len();
            let s = self.archive_session_mut();
            s.board_picker_idx = s
                .board_picker_idx
                .checked_sub(1)
                .unwrap_or(total.saturating_sub(1));
            return SessionTransition::default();
        }
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Board { .. })
                | TabKind::View(ChanRoute::Catalog { .. })
        ) {
            return SessionTransition::default();
        }
        let total_items = self.stream_item_len(tab_kind, filters);
        if total_items > 0
            && self.view_mode != ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
            && self.stream.sub_focus.as_deref().is_some_and(|p| p.len() >= 2)
        {
            return self.step_nested_sibling(tab_kind, false);
        }
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if total_items > 0
            && self.view_mode == ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
        {
            let cur_i = self.stream.focused_idx.min(total_items - 1);
            if vis_indices.binary_search(&cur_i).is_ok()
                && let Some((pk, count)) = self
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(cur_i))
                    .map(|it| (it.post.stream_key(), it.post.attachment_count()))
            {
                let cur_att = self.active_attachment_at_path(&[pk], count);
                if cur_att > 0 {
                    let prev_att = cur_att - 1;
                    self.set_active_attachment_at_path(vec![pk], prev_att);
                    let tile_key = Self::gallery_tile_item_key(pk, prev_att);
                    return self.apply_scroll_target_transition(
                        tab_kind,
                        scry_core::StreamScrollTarget::FocusStep {
                            index: tile_key as usize,
                            sub_key: None,
                            is_down: false,
                        },
                    );
                }
            }
        }

        let preserve_sub = matches!(tab_kind, TabKind::View(ChanRoute::Catalog { .. }));
        let bound = self.stream.focused_idx.min(total_items);
        let prev_idx = if total_items > 0 && self.stream.focused_idx > 0 {
            match vis_indices.binary_search(&bound) {
                Ok(vis_pos) => {
                    let saved_sub = self.stream.sub_focus.clone();
                    self.stream.focused_idx = vis_pos;
                    let res = self
                        .stream
                        .execute_command(scry_core::StreamCommand::Prev, &vis_keys, 80.0);
                    let resolved_raw =
                        vis_indices.get(self.stream.focused_idx).copied().unwrap_or(bound);
                    self.stream.focused_idx = resolved_raw;
                    if preserve_sub {
                        self.stream.sub_focus = saved_sub;
                    }
                    if matches!(res.scroll_target, Some(scry_core::StreamScrollTarget::SnapStart)) {
                        None
                    } else {
                        Some(resolved_raw)
                    }
                }
                Err(insert_pos) => insert_pos
                    .checked_sub(1)
                    .and_then(|p| vis_indices.get(p).copied()),
            }
        } else {
            None
        };
        if let Some(idx) = prev_idx {
            self.stream.focused_idx = idx;
            let mut gallery_last_att = 0usize;
            if self.view_mode == ThreadViewMode::Gallery
                && let Some((pk, count)) = self
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(idx))
                    .map(|it| (it.post.stream_key(), it.post.attachment_count()))
            {
                gallery_last_att = count.saturating_sub(1);
                self.set_active_attachment_at_path(vec![pk], gallery_last_att);
            }
            if !preserve_sub {
                self.set_focused_nested_path(None);
            }
            if let Some(item_no) = self.stream_item_id_at(idx, tab_kind, filters) {
                let target_no = if self.view_mode == ThreadViewMode::Gallery {
                    Self::gallery_tile_item_key(item_no, gallery_last_att)
                } else {
                    item_no
                };
                return self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::FocusStep {
                        index: target_no as usize,
                        sub_key: None,
                        is_down: false,
                    },
                );
            }
            self.bump_focus_epoch();
            return SessionTransition::default();
        }
        self.apply_scroll_target_transition(tab_kind, scry_core::StreamScrollTarget::SnapStart)
    }

    /// Jumps focus to the first visible item and snaps to the top of the view (`g`), recording
    /// the prior focus and `scroll_y` in `stream.jump_list`.
    pub fn navigate_top(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> SessionTransition {
        let prev_idx = self.stream.focused_idx;
        let prev_scroll_y = self.stream.scroll_y;
        let prev_sub = self.stream.sub_focus.clone();
        let prev_item_id = self.stream_item_id_at(prev_idx, tab_kind, filters);
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Board { .. })
                | TabKind::View(ChanRoute::Catalog { .. })
        ) {
            self.stream.scroll_y = 0.0;
            return SessionTransition::default();
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            self.set_focused_nested_path(None);
        }
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if let Some(&first_idx) = vis_indices.first() {
            if let Ok(vis_pos) = vis_indices.binary_search(&prev_idx) {
                self.stream.focused_idx = vis_pos;
                let _ = self
                    .stream
                    .execute_command(scry_core::StreamCommand::Top, &vis_keys, 80.0);
                self.stream.focused_idx = first_idx;
            } else {
                if (prev_idx != first_idx || prev_sub.is_some())
                    && let Some(orig_id) = prev_item_id
                {
                    self.stream
                        .jump_list
                        .record_jump(scry_core::StreamJumpEntry::new(
                            orig_id,
                            prev_sub,
                            prev_scroll_y,
                        ));
                }
                self.stream.focused_idx = first_idx;
                self.stream.sub_focus = None;
                self.stream.scroll_y = 0.0;
            }
            if self.view_mode == ThreadViewMode::Gallery
                && let Some(pk) = self
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(first_idx))
                    .map(|it| it.post.stream_key())
            {
                self.set_active_attachment_at_path(vec![pk], 0);
            }
        } else {
            self.stream.scroll_y = 0.0;
            if matches!(
                tab_kind,
                TabKind::Container | TabKind::View(ChanRoute::Catalog { .. })
            ) {
                self.stream.focused_idx = 0;
            }
        }
        self.apply_scroll_target_transition(tab_kind, scry_core::StreamScrollTarget::SnapStart)
    }

    /// Jumps focus to a 1-based visible item index (`[count]g` / `[count]G`), clamped to
    /// `1..=vis_len`, recording the departure in `stream.jump_list`.
    pub fn navigate_to_1based_index(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        one_based_index: u32,
    ) -> SessionTransition {
        let prev_idx = self.stream.focused_idx;
        let prev_scroll_y = self.stream.scroll_y;
        let prev_sub = self.stream.sub_focus.clone();
        let prev_item_id = self.stream_item_id_at(prev_idx, tab_kind, filters);
        let (vis_indices, _) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if vis_indices.is_empty() {
            return SessionTransition::default();
        }
        let target_vis_pos = (one_based_index as usize)
            .saturating_sub(1)
            .min(vis_indices.len().saturating_sub(1));
        let target_idx = vis_indices[target_vis_pos];
        if (prev_idx != target_idx || prev_sub.is_some())
            && let Some(orig_id) = prev_item_id
        {
            self.stream
                .jump_list
                .record_jump(scry_core::StreamJumpEntry::new(
                    orig_id,
                    prev_sub,
                    prev_scroll_y,
                ));
        }
        self.stream.focused_idx = target_idx;
        self.stream.sub_focus = None;
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::AlignEdge {
                index: target_idx,
                sub_key: None,
                align_top: true,
            },
        )
    }

    /// Jumps focus to the last visible item and snaps to the bottom of the view (`G`), recording
    /// the prior focus and `scroll_y` in `stream.jump_list`.
    pub fn navigate_bottom(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> SessionTransition {
        let prev_idx = self.stream.focused_idx;
        let prev_scroll_y = self.stream.scroll_y;
        let prev_sub = self.stream.sub_focus.clone();
        let prev_item_id = self.stream_item_id_at(prev_idx, tab_kind, filters);
        let record_if_moved = |this: &mut Self, target_idx: usize| {
            if (prev_idx != target_idx || prev_sub.is_some())
                && let Some(orig_id) = prev_item_id
            {
                this.stream
                    .jump_list
                    .record_jump(scry_core::StreamJumpEntry::new(
                        orig_id,
                        prev_sub.clone(),
                        prev_scroll_y,
                    ));
            }
        };
        if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            self.set_focused_nested_path(None);
            if self.board_data().is_none() {
                return SessionTransition::default();
            }
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }))
            && self.post_stream(tab_kind).is_none()
        {
            return SessionTransition::default();
        }
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Board { .. })
                | TabKind::View(ChanRoute::Catalog { .. })
        ) {
            return SessionTransition::default();
        }
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if let Some(&last_idx) = vis_indices.last() {
            if let Ok(vis_pos) = vis_indices.binary_search(&prev_idx) {
                self.stream.focused_idx = vis_pos;
                let _ = self
                    .stream
                    .execute_command(scry_core::StreamCommand::Bottom, &vis_keys, 80.0);
                self.stream.focused_idx = last_idx;
            } else {
                record_if_moved(self, last_idx);
                self.stream.focused_idx = last_idx;
                self.stream.sub_focus = None;
            }
            if matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            ) && self.view_mode == ThreadViewMode::Gallery
                && let Some((pk, count)) = self
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(last_idx))
                    .map(|it| (it.post.stream_key(), it.post.attachment_count()))
            {
                self.set_active_attachment_at_path(vec![pk], count.saturating_sub(1));
            }
        } else if matches!(tab_kind, TabKind::Container) && !self.merged_posts().is_empty() {
            let idx = self.merged_posts().len() - 1;
            record_if_moved(self, idx);
            self.stream.focused_idx = idx;
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
            self.unread_count = 0;
            self.unread_you_count = 0;
        }
        self.apply_scroll_target_transition(tab_kind, scry_core::StreamScrollTarget::SnapEnd)
    }

    pub(super) fn resolve_selected_align_stream_target(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
        body_only: bool,
    ) -> Option<scry_core::StreamScrollTarget<NestedReplyPath>> {
        let idx_opt = if self.is_stream_item_visible(self.stream.focused_idx, tab_kind, filters) {
            Some(self.stream.focused_idx)
        } else if align_top {
            self.first_visible_stream_idx(tab_kind, filters)
        } else {
            self.last_visible_stream_idx(tab_kind, filters)
        };
        let idx = idx_opt?;
        let item_no = self.stream_item_id_at(idx, tab_kind, filters)?;
        let nested_path = if matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Board { .. })
        ) {
            self.stream.sub_focus.clone()
        } else {
            None
        };
        Some(if body_only {
            scry_core::StreamScrollTarget::AlignBody {
                index: item_no as usize,
                sub_key: nested_path,
                align_top,
            }
        } else {
            scry_core::StreamScrollTarget::AlignEdge {
                index: item_no as usize,
                sub_key: nested_path,
                align_top,
            }
        })
    }

    /// Resolves the target card to align to the top (`t`) or bottom (`b`) of the viewport.
    pub fn selected_scroll_target(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
    ) -> Option<scry_plugin_sdk::ScrollOp> {
        let target =
            self.resolve_selected_align_stream_target(tab_kind, filters, align_top, false)?;
        Some(self.scroll_target_to_op(tab_kind, &target))
    }

    /// Resolves the target post body (excluding preview replies on Board Index and child nested replies
    /// on Thread/Container views) to align to the top or bottom (`B`) of the viewport.
    pub fn selected_post_body_scroll_target(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
    ) -> Option<scry_plugin_sdk::ScrollOp> {
        let target =
            self.resolve_selected_align_stream_target(tab_kind, filters, align_top, true)?;
        Some(self.scroll_target_to_op(tab_kind, &target))
    }

    /// Aligns the currently selected card to the top (`t`) or bottom (`b`) of the viewport.
    pub fn align_selected_card(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
    ) -> SessionTransition {
        let cmd = if align_top {
            scry_core::StreamCommand::AlignTop
        } else {
            scry_core::StreamCommand::AlignBottom
        };
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if let Ok(vis_pos) = vis_indices.binary_search(&self.stream.focused_idx) {
            let saved_idx = self.stream.focused_idx;
            self.stream.focused_idx = vis_pos;
            let res = self.stream.execute_command(cmd, &vis_keys, 80.0);
            self.stream.focused_idx = saved_idx;
            if let Some(scry_core::StreamScrollTarget::AlignEdge {
                index,
                sub_key,
                align_top,
            }) = res.scroll_target
                && let Some(&item_no) = vis_keys.get(index)
            {
                let nested_path = if matches!(
                    tab_kind,
                    TabKind::View(ChanRoute::Thread { .. })
                        | TabKind::Container
                        | TabKind::View(ChanRoute::Board { .. })
                ) {
                    sub_key
                } else {
                    None
                };
                return self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::AlignEdge {
                        index: item_no as usize,
                        sub_key: nested_path,
                        align_top,
                    },
                );
            }
        }
        let Some(target) =
            self.resolve_selected_align_stream_target(tab_kind, filters, align_top, false)
        else {
            return SessionTransition::default();
        };
        self.apply_scroll_target_transition(tab_kind, target)
    }

    /// Aligns the currently selected post body to the top or bottom (`B`) of the viewport.
    pub fn align_selected_post_body(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
    ) -> SessionTransition {
        let Some(target) =
            self.resolve_selected_align_stream_target(tab_kind, filters, align_top, true)
        else {
            return SessionTransition::default();
        };
        self.apply_scroll_target_transition(tab_kind, target)
    }

    /// Toggles inline expansion of all direct replies and quoted posts under the currently focused root post (`c`).
    /// Returns `true` if newly nested replies were added, `false` if collapsed or no-op.
    pub fn toggle_root_post_nesting(&mut self, tab_kind: &TabKind) -> bool {
        let Some((post_no, targets)) = self.post_stream(tab_kind).and_then(|stream| {
            let post_no = stream.get(self.stream.focused_idx)?.post.stream_key();
            let targets = stream.replies_and_quotes_for(post_no, &[post_no]);
            Some((post_no, targets))
        }) else {
            return false;
        };

        let batch = self.stream.reply_tree.toggle_root_targets(post_no, targets);
        if batch.collapsed {
            self.retain_media_paths(|p| p == [post_no] || p.first() != Some(&post_no));
            self.set_focused_nested_path(None);
            self.set_pending_collapse_check(vec![post_no]);
            self.bump_comments_for_posts(&[post_no]);
            false
        } else {
            if batch.expanded {
                self.set_pending_expand_check(vec![post_no]);
                self.bump_comments_for_posts(&[post_no]);
            }
            batch.expanded
        }
    }

    /// Toggles inline expansion of sub-replies and quoted posts under the currently focused `NestedReplyPath` (`c`).
    /// Returns `true` if newly nested replies were added, `false` if collapsed or no-op.
    pub fn toggle_sub_post_nesting(&mut self, tab_kind: &TabKind) -> bool {
        let Some((target_path, targets)) = self.post_stream(tab_kind).and_then(|stream| {
            let r_no = stream.get(self.stream.focused_idx)?.post.stream_key();
            let target_path = self
                .stream
                .sub_focus
                .clone()
                .unwrap_or_else(|| vec![r_no]);
            let &target_no = target_path.last()?;
            let targets = stream
                .find_by_no(target_no)
                .map(|_| stream.replies_and_quotes_for(target_no, &target_path));
            Some((target_path, targets))
        }) else {
            return false;
        };

        let root_no_opt = target_path.first().copied();
        if self.stream.reply_tree.collapse_subtree(&target_path) {
            self.retain_media_paths(|p| !p.starts_with(&target_path) || p == target_path.as_slice());
            if self
                .focused_nested_path()
                .is_some_and(|fp| fp.starts_with(&target_path) && fp != target_path.as_slice())
            {
                self.set_focused_nested_path((target_path.len() > 1).then(|| target_path.clone()));
            }
            self.set_pending_collapse_check(target_path);
            if let Some(root_no) = root_no_opt {
                self.bump_comments_for_posts(&[root_no]);
            }
            false
        } else if let Some(targets) = targets {
            let added = self
                .stream
                .reply_tree
                .expand_targets(target_path.clone(), targets);
            if added {
                self.set_pending_expand_check(target_path);
                if let Some(root_no) = root_no_opt {
                    self.bump_comments_for_posts(&[root_no]);
                }
            }
            added
        } else {
            false
        }
    }

    /// Resolves sorted local direct reply/quote targets and cross-thread quote targets for
    /// `target_path`, excluding any keys already present in `target_path` (cycle-free).
    pub(super) fn resolve_direct_nesting_targets(
        &self,
        tab_kind: &TabKind,
        target_path: &[u64],
    ) -> Option<ResolvedNestingTargets> {
        use crate::model::api::post::{
            ResolvedQuote, encode_cross_thread_child_key, is_cross_thread_child_key,
        };
        use crate::model::archive_store::ArchiveStore;

        let root_single_thread = match tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => Some((ArchiveStore::clean_board(board_code), *thread_no)),
            _ => None,
        };

        let (post, post_board, post_thread_no, opt_thread) =
            self.post_and_thread_at_path(tab_kind, target_path)?;
        let clean_pb = ArchiveStore::clean_board(&post_board);
        let is_cross_parent = target_path
            .last()
            .is_some_and(|&k| is_cross_thread_child_key(k))
            && root_single_thread.as_ref() != Some(&(clean_pb.clone(), post_thread_no));
        let p_key = post.stream_key();
        let mut local_targets = Vec::new();
        let mut cross_items: Vec<(u64, String, Option<u64>, u64)> = Vec::new();

        if let Some(t) = opt_thread {
            let replies: Vec<u64> = if is_cross_parent {
                self.cross_threads_replies
                    .get(&(clean_pb.clone(), post_thread_no))
                    .and_then(|m| m.get(&p_key))
                    .cloned()
                    .unwrap_or_else(|| t.replies_to(p_key))
            } else {
                t.replies_to(p_key)
            };
            for reply_key in replies {
                if t.find_post(reply_key).is_none() {
                    continue;
                }
                if is_cross_parent {
                    let ck = encode_cross_thread_child_key(&clean_pb, reply_key);
                    if !target_path.contains(&ck)
                        && !cross_items.iter().any(|(e, ..)| *e == ck)
                    {
                        cross_items.push((
                            ck,
                            clean_pb.clone(),
                            Some(post_thread_no),
                            reply_key,
                        ));
                    }
                } else if !target_path.contains(&reply_key)
                    && !local_targets.contains(&reply_key)
                {
                    local_targets.push(reply_key);
                }
            }
        } else if let Some(PostStream::MergedContainer(items)) = self.post_stream(tab_kind) {
            for other in items {
                let other_key = other.post.stream_key();
                for quote in other.post.extract_quote_targets() {
                    if let QuoteTarget::Local(q_no) = quote
                        && q_no == p_key
                        && !target_path.contains(&other_key)
                        && !local_targets.contains(&other_key)
                    {
                        local_targets.push(other_key);
                    }
                }
            }
        }

        for rq in post.extract_resolved_quotes(&clean_pb, post_thread_no, |k| {
            if let Some(t) = opt_thread {
                t.find_post(k).is_some()
            } else {
                self.post_stream(tab_kind)
                    .is_some_and(|s| s.find_by_no(k).is_some())
            }
        }) {
            match rq {
                ResolvedQuote::Local(q_key) => {
                    if is_cross_parent {
                        let ck = encode_cross_thread_child_key(&clean_pb, q_key);
                        if !target_path.contains(&ck)
                            && !cross_items.iter().any(|(e, ..)| *e == ck)
                        {
                            cross_items.push((
                                ck,
                                clean_pb.clone(),
                                Some(post_thread_no),
                                q_key,
                            ));
                        }
                    } else if !target_path.contains(&q_key) && !local_targets.contains(&q_key) {
                        local_targets.push(q_key);
                    }
                }
                ResolvedQuote::CrossThread {
                    board_code,
                    thread_no,
                    post_key,
                } => {
                    let ck = encode_cross_thread_child_key(&board_code, post_key);
                    if !target_path.contains(&ck) && !cross_items.iter().any(|(e, ..)| *e == ck) {
                        cross_items.push((ck, board_code, thread_no, post_key));
                    }
                }
                ResolvedQuote::CrossBoard(_) | ResolvedQuote::Url(_) => {}
            }
        }

        local_targets.sort_unstable();
        Some((local_targets, cross_items))
    }

    /// Toggles root (`NestingTarget::Root`) or focused-post (`NestingTarget::FocusedOrRoot`)
    /// reply/quote nesting including cross-thread/cross-board quotes, returning
    /// `(board_code, thread_no, post_key)` tuples that require background cross-quote resolution.
    pub fn toggle_post_nesting_resolved(
        &mut self,
        tab_kind: &TabKind,
        target: NestingTarget,
    ) -> Vec<(String, Option<u64>, u64)> {
        use crate::model::api::post::{ResolvedQuote, encode_cross_thread_child_key};

        if target == NestingTarget::Root {
            let Some((root_key, mut local_targets, cross_items)) =
                self.post_stream(tab_kind).and_then(|stream| {
                    let item = stream.get(self.stream.focused_idx)?;
                    let root_key = item.post.stream_key();
                    let mut local_targets = Vec::new();
                    match stream {
                        PostStream::SingleThread { thread, .. } => {
                            for reply_no in thread.replies_to(root_key) {
                                if reply_no != root_key
                                    && thread.find_post(reply_no).is_some()
                                    && !local_targets.contains(&reply_no)
                                {
                                    local_targets.push(reply_no);
                                }
                            }
                        }
                        PostStream::MergedContainer(items) => {
                            for other in items {
                                let other_key = other.post.stream_key();
                                for quote in other.post.extract_quote_targets() {
                                    if let QuoteTarget::Local(q_no) = quote
                                        && q_no == root_key
                                        && other_key != root_key
                                        && !local_targets.contains(&other_key)
                                    {
                                        local_targets.push(other_key);
                                    }
                                }
                            }
                        }
                    }
                    let mut cross_items: Vec<(u64, String, Option<u64>, u64)> = Vec::new();
                    for rq in item.post.extract_resolved_quotes(
                        item.board_code,
                        item.thread_no,
                        |k| stream.find_by_no(k).is_some(),
                    ) {
                        match rq {
                            ResolvedQuote::Local(q_no) => {
                                if q_no != root_key
                                    && stream.find_by_no(q_no).is_some()
                                    && !local_targets.contains(&q_no)
                                {
                                    local_targets.push(q_no);
                                }
                            }
                            ResolvedQuote::CrossThread {
                                board_code,
                                thread_no,
                                post_key,
                            } => {
                                let ck = encode_cross_thread_child_key(&board_code, post_key);
                                if !cross_items.iter().any(|(existing, ..)| *existing == ck) {
                                    cross_items.push((ck, board_code, thread_no, post_key));
                                }
                            }
                            ResolvedQuote::CrossBoard(_) | ResolvedQuote::Url(_) => {}
                        }
                    }
                    Some((root_key, local_targets, cross_items))
                })
            else {
                return Vec::new();
            };

            if self.stream.reply_tree.collapse_root(root_key) {
                self.retain_media_paths(|p| p == [root_key] || p.first() != Some(&root_key));
                self.set_focused_nested_path(None);
                self.set_pending_collapse_check(vec![root_key]);
                self.bump_comments_for_posts(&[root_key]);
                return Vec::new();
            }

            local_targets.sort_unstable();
            let all_targets = local_targets
                .into_iter()
                .chain(cross_items.iter().map(|(ck, ..)| *ck));
            let added = self
                .stream
                .reply_tree
                .expand_targets(vec![root_key], all_targets);
            let reqs: Vec<(String, Option<u64>, u64)> = cross_items
                .into_iter()
                .filter(|(ck, ..)| self.stream.reply_tree.contains_edge(&[root_key], *ck))
                .map(|(_, b, t_opt, pk)| (b, t_opt, pk))
                .collect();
            if added {
                self.set_pending_expand_check(vec![root_key]);
                self.bump_comments_for_posts(&[root_key]);
            }
            reqs
        } else {
            let Some(root_key) = self
                .post_stream(tab_kind)
                .and_then(|s| s.get(self.stream.focused_idx))
                .map(|item| item.post.stream_key())
            else {
                return Vec::new();
            };
            let target_path = self
                .stream
                .sub_focus
                .clone()
                .unwrap_or_else(|| vec![root_key]);

            if self.stream.reply_tree.collapse_subtree(&target_path) {
                self.retain_media_paths(|p| {
                    !p.starts_with(&target_path) || p == target_path.as_slice()
                });
                if self
                    .focused_nested_path()
                    .is_some_and(|fp| fp.starts_with(&target_path) && fp != target_path.as_slice())
                {
                    self.set_focused_nested_path(
                        (target_path.len() > 1).then(|| target_path.clone()),
                    );
                }
                self.set_pending_collapse_check(target_path);
                self.bump_comments_for_posts(&[root_key]);
                return Vec::new();
            }

            let Some((local_targets, cross_items)) =
                self.resolve_direct_nesting_targets(tab_kind, &target_path)
            else {
                return Vec::new();
            };
            let all_targets = local_targets
                .into_iter()
                .chain(cross_items.iter().map(|(ck, ..)| *ck));
            let added = self
                .stream
                .reply_tree
                .expand_targets(target_path.clone(), all_targets);
            let reqs: Vec<(String, Option<u64>, u64)> = cross_items
                .into_iter()
                .filter(|(ck, ..)| self.stream.reply_tree.contains_edge(&target_path, *ck))
                .map(|(_, b, t_opt, pk)| (b, t_opt, pk))
                .collect();
            if added {
                self.set_pending_expand_check(target_path);
                self.bump_comments_for_posts(&[root_key]);
            }
            reqs
        }
    }

    pub(super) fn execute_post_stream_nested_command(
        &mut self,
        tab_kind: &TabKind,
        cmd: scry_core::NestedStreamCommand,
        lazy_targets: Vec<u64>,
    ) -> (SessionTransition, bool) {
        let Some(root_no) = self
            .post_stream(tab_kind)
            .and_then(|s| s.get(self.stream.focused_idx))
            .map(|item| item.post.stream_key())
        else {
            return (SessionTransition::default(), false);
        };
        let saved_idx = self.stream.focused_idx;
        self.stream.focused_idx = 0;
        let adapter =
            scry_core::InlineNestedPathAdapter::with_lazy_targets(|_, _| lazy_targets.clone());
        let res = self
            .stream
            .execute_inline_nested_command(cmd, &[root_no], &adapter, 80.0);
        self.stream.focused_idx = saved_idx;
        if !res.changed {
            return (SessionTransition::default(), false);
        }
        self.bump_focus_epoch();
        let tr = match res.scroll_target {
            Some(scry_core::StreamScrollTarget::FocusBody {
                sub_key, is_down, ..
            }) => self.apply_scroll_target_transition(
                tab_kind,
                scry_core::StreamScrollTarget::FocusBody {
                    index: root_no as usize,
                    sub_key,
                    is_down,
                },
            ),
            _ => SessionTransition::default(),
        };
        (tr, res.expanded_children)
    }

    pub(super) fn step_nested_sibling(&mut self, tab_kind: &TabKind, forward: bool) -> SessionTransition {
        let cmd = scry_core::NestedStreamCommand::Stream(if forward {
            scry_core::StreamCommand::Next
        } else {
            scry_core::StreamCommand::Prev
        });
        self.execute_post_stream_nested_command(tab_kind, cmd, Vec::new())
            .0
    }

    /// Steps one nesting level up (`h` / `stream_nest_parent`) in `Thread` and `Container` streams
    /// without collapsing any open inline replies; safe no-op at root or on non-post-stream tabs.
    pub fn navigate_nest_parent(&mut self, tab_kind: &TabKind) -> SessionTransition {
        if self.view_mode == ThreadViewMode::Gallery {
            return SessionTransition::default();
        }
        self.execute_post_stream_nested_command(
            tab_kind,
            scry_core::NestedStreamCommand::NestParent,
            Vec::new(),
        )
        .0
    }

    /// Steps one nesting level deeper into the first direct inline child (`l` / `stream_nest_child`)
    /// in `Thread` and `Container` streams, lazily auto-expanding direct replies/quotes if needed.
    /// Safe no-op on `Board`, `Catalog`, `Archive`, and `Gallery` views.
    pub fn navigate_nest_child(
        &mut self,
        tab_kind: &TabKind,
    ) -> (SessionTransition, Vec<(String, Option<u64>, u64)>) {
        if self.view_mode == ThreadViewMode::Gallery {
            return (SessionTransition::default(), Vec::new());
        }
        let Some(root_no) = self
            .post_stream(tab_kind)
            .and_then(|s| s.get(self.stream.focused_idx))
            .map(|item| item.post.stream_key())
        else {
            return (SessionTransition::default(), Vec::new());
        };
        let parent_path: NestedReplyPath = match self.stream.sub_focus.as_deref() {
            Some(p) if !p.is_empty() => p.to_vec(),
            _ => vec![root_no],
        };
        let precomputed = if self.stream.reply_tree.children_at(&parent_path).is_empty() {
            self.resolve_direct_nesting_targets(tab_kind, &parent_path)
        } else {
            None
        };
        let mut cross_items = Vec::new();
        let targets: Vec<u64> = if let Some((local_targets, ci)) = precomputed {
            cross_items = ci;
            local_targets
                .into_iter()
                .chain(cross_items.iter().map(|(ck, ..)| *ck))
                .collect()
        } else {
            Vec::new()
        };
        let (tr, did_expand) = self.execute_post_stream_nested_command(
            tab_kind,
            scry_core::NestedStreamCommand::NestChild,
            targets,
        );
        let cross_reqs = if did_expand {
            let reqs: Vec<(String, Option<u64>, u64)> = cross_items
                .into_iter()
                .filter(|(ck, ..)| self.stream.reply_tree.contains_edge(&parent_path, *ck))
                .map(|(_, b, t_opt, pk)| (b, t_opt, pk))
                .collect();
            self.set_pending_expand_check(parent_path);
            self.bump_comments_for_posts(&[root_no]);
            reqs
        } else {
            Vec::new()
        };
        (tr, cross_reqs)
    }

    /// Jumps straight back to the root stream post from any inline-nested depth (`H` /
    /// `stream_nest_root`) without collapsing any open inline replies.
    pub fn navigate_nest_root(&mut self, tab_kind: &TabKind) -> SessionTransition {
        if self.view_mode == ThreadViewMode::Gallery {
            return SessionTransition::default();
        }
        self.execute_post_stream_nested_command(
            tab_kind,
            scry_core::NestedStreamCommand::NestRoot,
            Vec::new(),
        )
        .0
    }

    /// Recursively expands all already-loaded local replies beneath the focused root or nested
    /// post (`L` / `stream_nest_expand_subtree`) using BFS with per-pass post-ID deduplication
    /// and a hard node cap (`DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES`). Strictly local-only
    /// (never fires cross-thread network requests).
    pub fn navigate_nest_expand_subtree(&mut self, tab_kind: &TabKind) -> SessionTransition {
        if self.view_mode == ThreadViewMode::Gallery {
            return SessionTransition::default();
        }
        let Some(root_no) = self
            .post_stream(tab_kind)
            .and_then(|s| s.get(self.stream.focused_idx))
            .map(|item| item.post.stream_key())
        else {
            return SessionTransition::default();
        };
        let cur_path = self
            .stream
            .sub_focus
            .as_deref()
            .filter(|p| !p.is_empty())
            .map(<[u64]>::to_vec);
        let mut tree = std::mem::take(&mut self.stream.reply_tree);
        let added = tree.expand_full_subtree(
            root_no,
            cur_path.as_deref(),
            scry_core::DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES,
            true,
            |parent_path| {
                self.resolve_direct_nesting_targets(tab_kind, parent_path)
                    .map(|(local, _cross)| local)
                    .unwrap_or_default()
            },
        );
        self.stream.reply_tree = tree;
        if added == 0 {
            return SessionTransition::default();
        }
        let start_path = cur_path.unwrap_or_else(|| vec![root_no]);
        self.set_pending_expand_check(start_path);
        self.bump_comments_for_posts(&[root_no]);
        self.bump_focus_epoch();
        SessionTransition::default()
    }

    /// Steps focus forward (`J`) or backward (`K`) through the inline `NestedReplyPath` tree
    /// (in `Thread` and `Container` views) or board preview replies (in `Board` view) under the current root post.
    pub fn navigate_nested(&mut self, tab_kind: &TabKind, is_forward: bool) -> SessionTransition {
        if self.post_stream(tab_kind).is_some() {
            let cmd = if is_forward {
                scry_core::NestedStreamCommand::NextNested
            } else {
                scry_core::NestedStreamCommand::PrevNested
            };
            return self
                .execute_post_stream_nested_command(tab_kind, cmd, Vec::new())
                .0;
        }
        if let TabKind::View(ChanRoute::Board { .. }) = tab_kind {
            let Some(thread) = self
                .board_data()
                .and_then(|b| b.threads.get(self.stream.focused_idx))
            else {
                return SessionTransition::default();
            };
            let Some(root_no) = thread.op().map(|op| op.no) else {
                return SessionTransition::default();
            };
            let paths: Vec<NestedReplyPath> = thread
                .replies()
                .iter()
                .map(|r| vec![root_no, r.no])
                .collect();
            if self
                .stream
                .navigate_sub_focus(&paths, is_forward)
                .is_none()
            {
                return SessionTransition::default();
            }
            self.bump_focus_epoch();
            let target_path = self.stream.sub_focus.clone();
            return self.apply_scroll_target_transition(
                tab_kind,
                scry_core::StreamScrollTarget::FocusBody {
                    index: root_no as usize,
                    sub_key: target_path,
                    is_down: is_forward,
                },
            );
        }
        SessionTransition::default()
    }

    /// Steps focus to the next (`n`) or previous (`N`) in-page search match across all 5 `TabKind` views.
    pub fn step_search_match(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        is_forward: bool,
    ) -> SessionTransition {
        let board_code = match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. })
            | TabKind::View(ChanRoute::Thread { board_code, .. })
            | TabKind::View(ChanRoute::Catalog { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        let matches = self.matching_visible_post_indices(board_code, filters);
        if matches.is_empty() {
            return SessionTransition::default();
        }

        let curr_focused = self.stream.focused_idx;
        let target_idx = if is_forward {
            matches
                .iter()
                .copied()
                .find(|&i| i > curr_focused)
                .unwrap_or(matches[0])
        } else {
            matches
                .iter()
                .copied()
                .rfind(|&i| i < curr_focused)
                .unwrap_or(matches[matches.len() - 1])
        };

        if (curr_focused != target_idx || self.stream.sub_focus.is_some())
            && let Some(orig_id) = self.stream_item_id_at(curr_focused, tab_kind, filters)
        {
            self.stream
                .jump_list
                .record_jump(scry_core::StreamJumpEntry::new(
                    orig_id,
                    self.stream.sub_focus.clone(),
                    self.stream.scroll_y,
                ));
        }

        self.stream.focused_idx = target_idx;
        self.stream.sub_focus = None;

        if let Some(item_no) = self.stream_item_id_at(target_idx, tab_kind, filters) {
            return self.apply_scroll_target_transition(
                tab_kind,
                scry_core::StreamScrollTarget::FocusStep {
                    index: item_no as usize,
                    sub_key: None,
                    is_down: is_forward,
                },
            );
        }
        self.bump_focus_epoch();
        SessionTransition::default()
    }

    /// Ensures `focused_idx` points to a visible item rather than one hidden by user filters or view mode.
    pub fn ensure_focused_visible(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) {
        let len = self.stream_item_len(tab_kind, filters);
        if len == 0 {
            return;
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Catalog { .. })) {
            if self.stream.focused_idx >= len {
                self.stream.focused_idx = len - 1;
                self.bump_focus_epoch();
            }
            return;
        }
        if !self.is_stream_item_visible(self.stream.focused_idx, tab_kind, filters) {
            self.stream.focused_idx = self
                .first_visible_stream_idx(tab_kind, filters)
                .unwrap_or(0);
            self.bump_focus_epoch();
        }
    }

    /// Returns all visible post indices in the active Thread or Container stream that are `(You)` posts or quote a `(You)` post.
    pub fn visible_you_reply_indices(&self, tab_kind: &TabKind, filters: &[FilterRule]) -> Vec<usize> {
        if self.you_map.flat_you_posts.is_empty() && self.you_map.by_site_board.is_empty() {
            return Vec::new();
        }
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
        ) {
            return Vec::new();
        }
        let default_board = match tab_kind {
            TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        self.stream_visibility(default_board, filters)
            .visible_you_reply_indices
            .clone()
    }

    /// Jumps to the next (`forward == true`) or previous (`forward == false`) visible `(You)` post or reply quoting `(You)`,
    /// recording the origin position and `scroll_y` in `stream.jump_list` (`Ctrl+o` / `Ctrl+i`) and returning the `SessionTransition`.
    pub fn jump_to_you_reply(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        forward: bool,
    ) -> SessionTransition {
        let indices = self.visible_you_reply_indices(tab_kind, filters);
        if indices.is_empty() {
            return SessionTransition::default();
        }
        let target_idx = if forward {
            indices
                .iter()
                .copied()
                .find(|&idx| idx > self.stream.focused_idx)
                .unwrap_or(indices[0])
        } else {
            indices
                .iter()
                .rev()
                .copied()
                .find(|&idx| idx < self.stream.focused_idx)
                .unwrap_or(indices[indices.len() - 1])
        };

        let (origin_no, target_no) = match self.post_stream(tab_kind) {
            Some(stream) => (
                stream
                    .get(self.stream.focused_idx)
                    .map(|i| i.post.stream_key()),
                stream.get(target_idx).map(|i| i.post.stream_key()),
            ),
            None => (None, None),
        };

        let Some(item_no) = target_no else {
            return SessionTransition::default();
        };

        if let Some(orig) = origin_no
            && orig != item_no
        {
            self.stream
                .jump_list
                .record_jump(scry_core::StreamJumpEntry::new(
                    orig,
                    self.stream.sub_focus.clone(),
                    self.stream.scroll_y,
                ));
        }
        self.stream.focused_idx = target_idx;
        self.set_focused_nested_path(None);
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::AlignEdge {
                index: item_no as usize,
                sub_key: None,
                align_top: true,
            },
        )
    }

    /// Currently highlighted (and optionally filtered) `PosterId` in this thread tab.
    pub fn active_poster_id(&self) -> Option<&str> {
        self.active_poster_id.as_deref()
    }

    /// Whether the active `PosterId` is currently narrowing the visible post stream (`[Only]`).
    pub fn poster_id_filter_only(&self) -> bool {
        self.poster_id_filter_only && self.active_poster_id.is_some()
    }

    /// Number of posts in the active stream authored by `poster_id`.
    pub fn poster_id_count(&self, poster_id: &str) -> usize {
        self.stream_index()
            .poster_id_counts
            .get(poster_id.trim())
            .copied()
            .unwrap_or(0)
    }

    /// Formats the thread toolbar unique-posters pill (single-thread views only):
    /// - `"{n} IPs"` when OP carries `unique_ips` (4chan / 8chan.moe),
    /// - `"{n} IDs"` when `unique_ips` is absent but posts carry board-assigned `PosterId`s,
    /// - `None` when not on a single-thread view or when neither is present.
    pub fn thread_unique_posters_pill(&self) -> Option<String> {
        let thread = self.thread_data()?;
        if let Some(op_ips) = thread
            .posts
            .first()
            .and_then(|op| op.unique_ips)
            .filter(|&n| n > 0)
        {
            return Some(format!("{op_ips} IPs"));
        }
        let unique_ids = self.stream_index().unique_poster_ids;
        if unique_ids > 0 {
            Some(format!("{unique_ids} IDs"))
        } else {
            None
        }
    }

    /// Returns the normalized `PosterId` of the currently focused post, if any.
    pub fn focused_poster_id(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<String> {
        self.focused_post_with_context(tab_kind, filters)
            .and_then(|(post, _, _)| post.normalized_poster_id().map(str::to_string))
    }

    /// Returns `true` when spoiler text on `post_no` is keyboard-revealed in this tab.
    pub fn is_post_spoiler_revealed(&self, post_no: u64) -> bool {
        self.stream.is_spoiler_revealed(post_no)
    }

    /// Toggles keyboard spoiler reveal for `post_no` and returns the new effective state.
    pub fn toggle_post_spoiler_revealed(&mut self, post_no: u64) -> bool {
        self.stream.toggle_spoiler_revealed(post_no)
    }

    /// Toggles tab-wide keyboard spoiler reveal and returns the new effective state.
    pub fn toggle_all_spoilers(&mut self) -> bool {
        self.stream.toggle_all_spoilers()
    }

    /// Toggles highlight on `poster_id` (clearing highlight + filter if already active for the same ID).
    pub fn toggle_poster_id_highlight(&mut self, poster_id: &str) {
        let trimmed = poster_id.trim();
        if trimmed.is_empty() {
            return;
        }
        let was_filtered = self.poster_id_filter_only;
        if self.active_poster_id.as_deref() == Some(trimmed) {
            self.active_poster_id = None;
            self.poster_id_filter_only = false;
        } else {
            self.active_poster_id = Some(trimmed.to_string());
            self.poster_id_filter_only = false;
        }
        if was_filtered {
            self.invalidate_all_layouts();
        }
    }

    /// Toggles `[Only]` filtering for the active `PosterId`, or activates and filters on
    /// `fallback_poster_id` when no `PosterId` is currently active.
    pub fn toggle_poster_id_filter_only(&mut self, fallback_poster_id: Option<&str>) {
        if self.active_poster_id.is_some() {
            self.poster_id_filter_only = !self.poster_id_filter_only;
            self.invalidate_all_layouts();
        } else if let Some(pid) = fallback_poster_id.map(str::trim).filter(|s| !s.is_empty()) {
            self.active_poster_id = Some(pid.to_string());
            self.poster_id_filter_only = true;
            self.invalidate_all_layouts();
        }
    }

    /// Clears any active `PosterId` highlight and filter, returning `true` if state changed.
    pub fn clear_poster_id(&mut self) -> bool {
        if self.active_poster_id.is_none() && !self.poster_id_filter_only {
            return false;
        }
        let was_filtered = self.poster_id_filter_only;
        self.active_poster_id = None;
        self.poster_id_filter_only = false;
        if was_filtered {
            self.invalidate_all_layouts();
        }
        true
    }

    /// Steps `PostFocus` forward or backward (wrapping) across visible posts matching the active
    /// `PosterId`. If no `PosterId` is active yet, targets the currently focused post's `PosterId`.
    pub fn jump_to_poster_id(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        forward: bool,
    ) -> SessionTransition {
        if self.active_poster_id.is_none() {
            let Some(pid) = self.focused_poster_id(tab_kind, filters) else {
                return SessionTransition::default();
            };
            self.active_poster_id = Some(pid);
            self.poster_id_filter_only = false;
        }
        let Some(target_id) = self.active_poster_id.clone() else {
            return SessionTransition::default();
        };

        let board_code = match tab_kind {
            TabKind::View(ChanRoute::Thread { board_code, .. })
            | TabKind::View(ChanRoute::Board { board_code, .. })
            | TabKind::View(ChanRoute::Catalog { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        let vis = self.stream_visibility(board_code, filters);
        let Some(stream) = self.post_stream(tab_kind) else {
            return SessionTransition::default();
        };
        let matching_indices: Vec<usize> = vis
            .visible_indices
            .iter()
            .copied()
            .filter(|&idx| {
                stream
                    .get(idx)
                    .and_then(|item| item.post.normalized_poster_id())
                    == Some(target_id.as_str())
            })
            .collect();
        if matching_indices.is_empty() {
            return SessionTransition::default();
        }
        let target_idx = if forward {
            matching_indices
                .iter()
                .copied()
                .find(|&idx| idx > self.stream.focused_idx)
                .unwrap_or(matching_indices[0])
        } else {
            matching_indices
                .iter()
                .rev()
                .copied()
                .find(|&idx| idx < self.stream.focused_idx)
                .unwrap_or(matching_indices[matching_indices.len() - 1])
        };

        let origin_no = stream
            .get(self.stream.focused_idx)
            .map(|i| i.post.stream_key());
        let Some(item_no) = stream.get(target_idx).map(|i| i.post.stream_key()) else {
            return SessionTransition::default();
        };

        if let Some(orig) = origin_no
            && orig != item_no
        {
            self.stream
                .jump_list
                .record_jump(scry_core::StreamJumpEntry::new(
                    orig,
                    self.stream.sub_focus.clone(),
                    self.stream.scroll_y,
                ));
        }
        self.stream.focused_idx = target_idx;
        self.set_focused_nested_path(None);
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::AlignEdge {
                index: item_no as usize,
                sub_key: None,
                align_top: true,
            },
        )
    }

    /// Jumps focus to the first unread post in the active thread (`total_posts - unread_count`),
    /// recording the origin position and `scroll_y` in `stream.jump_list` (`Ctrl+o` / `Ctrl+i`),
    /// updating `self.unread_count` for the newly reached position, and returning the `SessionTransition`.
    pub fn jump_to_new_posts(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> SessionTransition {
        if let TabKind::View(ChanRoute::Thread { board_code, .. }) = tab_kind {
            let resolved = self.thread_data().and_then(|thread| {
                let total_posts = thread.posts.len();
                if total_posts == 0 || self.unread_count == 0 {
                    return None;
                }
                let first_unread_idx = total_posts.saturating_sub(self.unread_count);
                let idx = (first_unread_idx..total_posts)
                    .find(|&i| self.is_post_visible_in_tab(&thread.posts[i], board_code, filters))
                    .or_else(|| {
                        (0..total_posts).rfind(|&i| {
                            self.is_post_visible_in_tab(&thread.posts[i], board_code, filters)
                        })
                    })?;
                let item_no = thread.posts[idx].stream_key();
                let orig_no = thread
                    .posts
                    .get(self.stream.focused_idx)
                    .map(|p| p.stream_key())
                    .filter(|&no| no != item_no);
                Some((idx, item_no, orig_no, total_posts, first_unread_idx))
            });
            let Some((idx, item_no, orig_no, total_posts, first_unread_idx)) = resolved else {
                return SessionTransition::default();
            };
            if let Some(orig) = orig_no {
                self.stream
                    .jump_list
                    .record_jump(scry_core::StreamJumpEntry::new(
                        orig,
                        self.stream.sub_focus.clone(),
                        self.stream.scroll_y,
                    ));
            }
            self.stream.focused_idx = idx;
            self.set_focused_nested_path(None);
            if idx >= first_unread_idx {
                let remaining = total_posts.saturating_sub(idx + 1);
                self.unread_count = self.unread_count.min(remaining);
                self.recalculate_unread_you_count();
            }
            return self.apply_scroll_target_transition(
                tab_kind,
                scry_core::StreamScrollTarget::AlignEdge {
                    index: item_no as usize,
                    sub_key: None,
                    align_top: true,
                },
            );
        }
        SessionTransition::default()
    }

    pub(super) fn position_by_stream_item_id(&self, tab_kind: &TabKind, item_key: u64) -> Option<usize> {
        if let Some(stream) = self.post_stream(tab_kind) {
            return stream.position_by_no(item_key);
        }
        let len = self.stream_item_len(tab_kind, &[]);
        (0..len).find(|&i| self.stream_item_id_at(i, tab_kind, &[]) == Some(item_key))
    }

    /// Steps backward in `stream.jump_list` (`Ctrl+o` or Mouse Back) and restores both the prior
    /// focused post/nested-reply path and exact vertical `scroll_y` offset.
    pub fn jump_backward_in_tab(&mut self, tab_kind: &TabKind) -> SessionTransition {
        self.execute_jump_command(tab_kind, scry_core::StreamCommand::JumpBack)
    }

    /// Steps forward in `stream.jump_list` (`Ctrl+i` or Mouse Forward) and restores both the target
    /// focused post/nested-reply path and exact vertical `scroll_y` offset.
    pub fn jump_forward_in_tab(&mut self, tab_kind: &TabKind) -> SessionTransition {
        self.execute_jump_command(tab_kind, scry_core::StreamCommand::JumpForward)
    }

    pub(super) fn execute_jump_command(
        &mut self,
        tab_kind: &TabKind,
        cmd: scry_core::StreamCommand,
    ) -> SessionTransition {
        let len = self.stream_item_len(tab_kind, &[]);
        if len == 0
            || self
                .stream_item_id_at(self.stream.focused_idx, tab_kind, &[])
                .is_none()
        {
            return SessionTransition::default();
        }
        let item_keys: Vec<u64> = (0..len)
            .map(|i| self.stream_item_id_at(i, tab_kind, &[]).unwrap_or(u64::MAX))
            .collect();
        let res = self.stream.execute_command(cmd, &item_keys, 80.0);
        if res.jump_restored {
            self.bump_focus_epoch();
            return SessionTransition {
                scroll: res.scroll_to_y.map(scry_plugin_sdk::ScrollOp::ScrollToY),
                ..Default::default()
            };
        }
        SessionTransition::default()
    }

    /// Applies a [`scry_core::StreamJumpEntry`] to `focused_idx`, `stream.sub_focus`, and
    /// `stream.scroll_y`, returning a `ScrollOp::ScrollToY` transition.
    pub fn apply_jump_entry(
        &mut self,
        tab_kind: &TabKind,
        entry: scry_core::StreamJumpEntry<NestedReplyPath>,
    ) -> Option<SessionTransition> {
        let idx = self.position_by_stream_item_id(tab_kind, entry.item_key)?;
        self.stream.focused_idx = idx;
        self.set_focused_nested_path(entry.sub_key);
        self.stream.scroll_y = entry.scroll_y;
        self.stream.pending_scroll_realign = None;
        self.stream.suppress_next_scroll_focus_clamp = true;
        self.bump_focus_epoch();
        Some(SessionTransition {
            scroll: Some(scry_plugin_sdk::ScrollOp::ScrollToY(entry.scroll_y)),
            ..Default::default()
        })
    }

    /// Applies a fetched/updated `Thread` to `TabSession` using default scroll-follow preferences
    /// (`auto_scroll_at_bottom = true`, `auto_scroll_background_at_bottom = false`).
    pub fn apply_loaded_thread(
        &mut self,
        remote_thread: Thread,
        is_active_tab: bool,
        node_unread: usize,
    ) -> (bool, usize, Option<u64>, bool) {
        self.apply_loaded_thread_with_scroll_prefs(
            remote_thread,
            is_active_tab,
            node_unread,
            true,
            false,
        )
    }

    /// Applies a fetched/updated `Thread` to `TabSession`, honoring `auto_scroll_at_bottom` and
    /// `auto_scroll_background_at_bottom` (which only applies when `auto_scroll_at_bottom` is also `true`
    /// and the tab was already at the bottom).
    pub fn apply_loaded_thread_with_scroll_prefs(
        &mut self,
        remote_thread: Thread,
        is_active_tab: bool,
        node_unread: usize,
        auto_scroll_at_bottom: bool,
        auto_scroll_background_at_bottom: bool,
    ) -> (bool, usize, Option<u64>, bool) {
        let is_dead = remote_thread.is_dead();
        let (prev_opt, pending_target, incremental_dirty) = {
            let ts = self.thread_session_mut();
            ts.last_refresh_at = std::time::Instant::now();
            ts.is_auto_updating = false;
            if is_dead {
                ts.is_dead = true;
            }
            let prev_len = ts.thread.as_ref().map(|t| t.posts.len());
            let pending = ts.pending_target_post.take();
            let dirty: Option<Option<Vec<u64>>> = ts.thread.as_ref().and_then(|prev_t| {
                if prev_t.posts.is_empty() {
                    return None;
                }
                if remote_thread.posts.len() < prev_t.posts.len() {
                    return Some(None);
                }
                let mut d = Vec::new();
                if let Some(op) = remote_thread.posts.first() {
                    d.push(op.stream_key());
                }
                for (old_p, new_p) in prev_t.posts.iter().zip(remote_thread.posts.iter()) {
                    if old_p.stream_key() != new_p.stream_key() {
                        return Some(None);
                    }
                    if old_p.deleted != new_p.deleted
                        || old_p.filedeleted != new_p.filedeleted
                        || old_p.closed != new_p.closed
                        || old_p.archived != new_p.archived
                        || old_p.sticky != new_p.sticky
                        || old_p.com != new_p.com
                    {
                        let k = new_p.stream_key();
                        if !d.contains(&k) {
                            d.push(k);
                        }
                    }
                }
                for new_p in &remote_thread.posts[prev_t.posts.len()..] {
                    let k = new_p.stream_key();
                    if !d.contains(&k) {
                        d.push(k);
                    }
                    for q in new_p.extract_reply_quotes() {
                        if !d.contains(&q) {
                            d.push(q);
                        }
                    }
                    if d.len() > DIRTY_POST_RING_CAPACITY {
                        return Some(None);
                    }
                }
                Some(Some(d))
            });
            (prev_len, pending, dirty)
        };
        let new_total = remote_thread.posts.len();

        let record_thread_load_epochs =
            |this: &mut Self, is_init: bool, prev_empty: bool, inc: Option<Option<Vec<u64>>>| {
                if is_init || prev_empty {
                    this.bump_route_epoch();
                } else {
                    this.bump_stream_items_epoch();
                    match inc {
                        Some(Some(dirty_nos)) => {
                            if !dirty_nos.is_empty() {
                                this.bump_comments_for_posts(&dirty_nos);
                            }
                        }
                        _ => this.bump_all_comments_and_layouts(),
                    }
                }
            };

        if let Some(target_post) = pending_target
            && let Some(idx) = remote_thread.posts.iter().position(|p| {
                p.stream_key() == target_post || (p.subnum == 0 && p.no == target_post)
            })
        {
            self.stream.focused_idx = idx;
            self.bump_focus_epoch();
            let prev_empty = prev_opt.unwrap_or(0) == 0;
            self.thread_session_mut().thread = Some(remote_thread);
            record_thread_load_epochs(self, prev_opt.is_none(), prev_empty, incremental_dirty);
            return (is_dead, self.unread_count, Some(target_post), false);
        }

        self.followed_bottom_on_refresh = false;
        if let Some(prev) = prev_opt {
            let new_posts = new_total.saturating_sub(prev);
            if new_posts > 0 {
                let scrolled_above_bottom = self.stream.content_height
                    > self.stream.viewport_height + 60.0
                    && self.stream.scroll_y
                        < self.stream.content_height - self.stream.viewport_height - 60.0;
                let allow_bottom_follow = auto_scroll_at_bottom
                    && (is_active_tab || auto_scroll_background_at_bottom);
                let was_at_bottom = allow_bottom_follow
                    && ((self.stream.focused_idx + 1 >= prev
                        && !(prev <= 1 && scrolled_above_bottom))
                        || (self.stream.content_height > self.stream.viewport_height
                            && self.stream.scroll_y > 0.0
                            && self.stream.scroll_y
                                >= self.stream.content_height - self.stream.viewport_height - 60.0));

                if was_at_bottom {
                    self.unread_count = 0;
                    self.stream.focused_idx = new_total.saturating_sub(1);
                    self.followed_bottom_on_refresh = true;
                    if !is_active_tab {
                        self.pending_snap_bottom_on_activate = true;
                    }
                    self.bump_focus_epoch();
                } else {
                    self.pending_snap_bottom_on_activate = false;
                    if self.unread_count == 0 && node_unread > 0 {
                        self.unread_count = node_unread;
                    }
                    self.unread_count += new_posts;
                }
            }
        } else if node_unread > 0 {
            self.unread_count = node_unread;
        }

        let is_initial_load = prev_opt.is_none();
        let prev_empty = prev_opt.unwrap_or(0) == 0;
        if is_initial_load {
            self.stream.scroll_y = 0.0;
        }
        self.thread_session_mut().thread = Some(remote_thread);
        record_thread_load_epochs(self, is_initial_load, prev_empty, incremental_dirty);
        self.recalculate_unread_you_count();

        (is_dead, self.unread_count, None, is_initial_load)
    }

    /// Unified thread ingestion domain transition consolidating `CachedDisk`, `RemoteSynced`, and
    /// `DirectSeed` phases into a single cohesive [`TabSession`] method returning [`SessionTransition`].
    pub fn ingest_thread(
        &mut self,
        incoming: Thread,
        params: ThreadIngestParams<'_>,
    ) -> SessionTransition {
        use scry_plugin_sdk::ScrollOp;
        use crate::model::repository::IngestionPhase;

        let thread = if params.merge_ghosts {
            self.merge_in_flight_ghost_posts(incoming)
        } else {
            incoming
        };

        self.set_auth_recovery(None);
        self.set_show_archive_subposts(params.show_archive_subposts);

        let route_board_tno = match params.tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => Some((board_code.as_str(), params.actual_thread_no.unwrap_or(*thread_no))),
            _ => None,
        };
        let auto_title = route_board_tno.map(|(b, tno)| thread.default_tab_title(b, tno));

        match params.phase {
            IngestionPhase::CachedDisk {
                needs_remote_catchup,
            } => {
                if thread.is_dead() {
                    self.mark_dead();
                }
                self.set_thread_data(Some(thread));
                let pending_target_post = self.pending_target_post();
                let target_idx = pending_target_post.and_then(|target_post| {
                    self.thread_data()
                        .and_then(|t| t.find_post_with_index(target_post))
                        .map(|(idx, _)| (target_post, idx))
                });
                let scroll = if let Some((target_post, idx)) = target_idx {
                    let _ = self.take_pending_target_post();
                    self.focus_item(idx);
                    let tr =
                        self.focus_and_align_post_body(params.tab_kind, target_post, None, false);
                    self.ensure_focused_visible(params.tab_kind, params.filters);
                    tr.scroll
                } else {
                    if !needs_remote_catchup {
                        let _ = self.take_pending_target_post();
                    }
                    self.ensure_focused_visible(params.tab_kind, params.filters);
                    params
                        .is_active_tab
                        .then(|| ScrollOp::ScrollToY(self.scroll_y()))
                };
                SessionTransition {
                    scroll,
                    badge: Some(self.tab_badge(params.extra_dead)),
                    auto_title,
                }
            }
            IngestionPhase::RemoteSynced | IngestionPhase::DirectSeed => {
                let (_is_dead, _unread, target_post, is_initial_load) = self
                    .apply_loaded_thread_with_scroll_prefs(
                        thread,
                        params.is_active_tab,
                        params.node_unread,
                        params.auto_scroll_at_bottom,
                        params.auto_scroll_background_at_bottom,
                    );
                let followed_bottom = std::mem::take(&mut self.followed_bottom_on_refresh);
                let badge = Some(self.tab_badge(params.extra_dead));
                if !params.is_auto_update
                    && let Some(item_no) = target_post
                {
                    let scroll = self
                        .focus_and_align_post_body(params.tab_kind, item_no, None, false)
                        .scroll;
                    return SessionTransition {
                        scroll,
                        badge,
                        auto_title,
                    };
                }
                self.ensure_focused_visible(params.tab_kind, params.filters);
                let scroll = if followed_bottom {
                    Some(ScrollOp::SnapBottom)
                } else if !params.is_auto_update && is_initial_load {
                    Some(ScrollOp::ScrollToY(0.0))
                } else {
                    None
                };
                SessionTransition {
                    scroll,
                    badge,
                    auto_title,
                }
            }
        }
    }

    /// Unified thread fetch error transition handling `CloudflareChallenge` banners, `404` dead marking,
    /// and local cache fallback when no thread is loaded yet.
    pub fn ingest_thread_error(
        &mut self,
        error: &crate::model::api::ChanTaskError,
        fallback_cached: Option<Thread>,
        params: ThreadIngestParams<'_>,
    ) -> SessionTransition {
        self.set_is_auto_updating(false);
        self.reset_refresh_timer();

        if let crate::model::api::ChanTaskError::CloudflareChallenge {
            domain,
            url,
            message,
        } = error
        {
            self.set_auth_recovery(Some(chan_auth_recovery_for_challenge(
                domain,
                url,
                Some(message.as_str()),
            )));
            return SessionTransition::default();
        }

        let is_404 = error.is_not_found();
        if is_404 {
            self.mark_dead();
        }

        let mut auto_title = None;
        if !params.is_private
            && self.thread_data().is_none()
            && let Some(cached) = fallback_cached
        {
            if let TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) = params.tab_kind
            {
                let actual_tno = params.actual_thread_no.unwrap_or(*thread_no);
                auto_title = Some(cached.default_tab_title(board_code, actual_tno));
            }
            self.set_thread_data(Some(cached));
        }

        SessionTransition {
            scroll: None,
            badge: is_404.then(|| self.tab_badge(params.extra_dead)),
            auto_title,
        }
    }

    /// Consumes the deferred snap-to-bottom flag set when a background tab followed new posts at
    /// the bottom (`auto_scroll_at_bottom && auto_scroll_background_at_bottom`) so activating that
    /// tab snaps directly to the updated bottom instead of restoring the stale pre-refresh `scroll_y`.
    pub fn take_pending_snap_bottom_on_activate(&mut self) -> bool {
        std::mem::take(&mut self.pending_snap_bottom_on_activate)
    }

    /// Chronologically merges and deduplicates posts from child threads into `Vec<MergedPostItem>`.
    pub fn build_merged_posts(
        threads: impl IntoIterator<Item = (String, u64, Thread)>,
    ) -> Vec<MergedPostItem> {
        Self::build_merged_posts_with_sites(threads.into_iter().map(|(board_code, thread_no, t)| {
            let site_id = t
                .posts
                .first()
                .and_then(|p| p.site_id.clone())
                .unwrap_or_else(crate::model::api::SiteId::four_chan);
            (site_id, board_code, thread_no, t)
        }))
    }

    /// Chronologically merges and deduplicates posts from mixed-site child threads into `Vec<MergedPostItem>`.
    pub fn build_merged_posts_with_sites(
        threads: impl IntoIterator<Item = (crate::model::api::SiteId, String, u64, Thread)>,
    ) -> Vec<MergedPostItem> {
        let mut combined: Vec<MergedPostItem> = Vec::new();
        for (site_id, board_code, thread_no, thread) in threads {
            for mut post in thread.posts {
                let eff_site = post.site_id.clone().unwrap_or_else(|| site_id.clone());
                if post.site_id.is_none() {
                    post.site_id = Some(eff_site.clone());
                }
                combined.push(MergedPostItem {
                    site_id: eff_site,
                    post,
                    board_code: board_code.clone(),
                    thread_no,
                });
            }
        }
        combined.sort_by_key(|i| (i.post.time, i.post.no, i.post.subnum));
        combined.dedup_by_key(|i| {
            (
                i.site_id.clone(),
                i.board_code.clone(),
                i.thread_no,
                i.post.stream_key(),
            )
        });
        combined
    }

    /// Computes per-child-thread read progress from the container's `merged_posts` and scroll/focus metrics.
    pub fn compute_container_unread_progress(&self) -> Option<ContainerUnreadProgress> {
        let merged_posts = self.merged_posts();
        let total_posts = merged_posts.len();
        if total_posts == 0 {
            return None;
        }

        let is_at_bottom = self.stream.content_height > self.stream.viewport_height
            && self.stream.scroll_y > 0.0
            && self.stream.scroll_y
                >= self.stream.content_height - self.stream.viewport_height - 60.0;

        let max_reached = if is_at_bottom {
            total_posts.saturating_sub(1)
        } else {
            let mut reached = self.stream.focused_idx;
            if self.stream.scroll_y > 0.0
                && self.stream.content_height > self.stream.viewport_height
                && self.stream.viewport_height > 0.0
            {
                let scroll_bottom = self.stream.scroll_y + self.stream.viewport_height;
                let progress = (scroll_bottom / self.stream.content_height).clamp(0.0, 1.0);
                let passed_posts = ((total_posts as f32) * progress).floor() as usize;
                if passed_posts > 0 {
                    reached = reached.max(passed_posts - 1);
                }
            }
            reached.min(total_posts.saturating_sub(1))
        };

        let mut remaining_in_container: HashMap<(crate::model::api::SiteId, String, u64), usize> =
            HashMap::new();
        if max_reached + 1 < total_posts {
            for item in &merged_posts[(max_reached + 1)..] {
                let key = (item.site_id.clone(), item.board_code.clone(), item.thread_no);
                *remaining_in_container.entry(key).or_insert(0) += 1;
            }
        }

        let mut max_seen_per_thread: HashMap<(crate::model::api::SiteId, String, u64), u64> =
            HashMap::new();
        for item in &merged_posts[..=max_reached] {
            let key = (item.site_id.clone(), item.board_code.clone(), item.thread_no);
            let entry = max_seen_per_thread.entry(key).or_insert(item.post.no);
            if item.post.no > *entry {
                *entry = item.post.no;
            }
        }

        Some(ContainerUnreadProgress {
            is_at_bottom,
            remaining_in_container,
            max_seen_per_thread,
        })
    }

    /// Reconciles a child thread tab's `unread_count` against the parent container's `ContainerUnreadProgress`.
    pub fn reconcile_child_unread(
        &mut self,
        child_node_unread: usize,
        max_seen_post_no: Option<u64>,
        container_remaining: usize,
        container_at_bottom: bool,
    ) -> usize {
        if let Some(max_post_no) = max_seen_post_no {
            if self.unread_count == 0 && child_node_unread > 0 {
                self.unread_count = child_node_unread;
            }
            if let Some(pos) = self
                .thread_data()
                .and_then(|t| t.posts.iter().position(|p| p.no == max_post_no))
            {
                let total = self.thread_data().map_or(0, |t| t.posts.len());
                let remaining = total.saturating_sub(pos + 1);
                self.unread_count = self.unread_count.min(remaining);
            } else if self.thread_data().is_none() {
                self.unread_count = self.unread_count.min(container_remaining);
            }
        } else if container_at_bottom {
            self.unread_count = 0;
        }
        self.unread_count
    }
}
