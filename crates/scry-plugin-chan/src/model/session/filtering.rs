use super::*;

pub fn is_archive_record_visible(record: &ArchivedThreadRecord, search_filter: &str) -> bool {
    if search_filter.trim().is_empty() {
        return true;
    }
    let no_str = record.thread_no.to_string();
    matches_filter(
        search_filter,
        &[
            &record.board,
            &no_str,
            record.subject.as_deref().unwrap_or_default(),
            record.comment.as_deref().unwrap_or_default(),
            record.author.as_deref().unwrap_or_default(),
        ],
    )
}

pub fn is_archive_record_visible_with_options(
    record: &ArchivedThreadRecord,
    search_filter: &str,
    full_media_only: bool,
) -> bool {
    (!full_media_only || record.is_fully_archived)
        && is_archive_record_visible(record, search_filter)
}

#[inline]
pub(super) fn format_u64_stack(mut n: u64, buf: &mut [u8; 20]) -> &str {
    if n == 0 {
        buf[19] = b'0';
        return std::str::from_utf8(&buf[19..]).unwrap_or("0");
    }
    let mut pos = 20;
    while n > 0 {
        pos -= 1;
        buf[pos] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    std::str::from_utf8(&buf[pos..]).unwrap_or("")
}

/// Pre-compiled search filter backed by [`scry_plugin_sdk::CompiledTextMatcher`] avoiding per-post
/// regex compilation and heap allocations across 10,000+ post streams.
pub(crate) struct CompiledSearchFilter {
    pub(super) matcher: scry_plugin_sdk::CompiledTextMatcher,
}

impl CompiledSearchFilter {
    pub fn new(pattern: &str) -> Self {
        Self {
            matcher: scry_plugin_sdk::CompiledTextMatcher::compile_search(pattern),
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.matcher.is_empty()
    }

    #[inline]
    pub fn matches_str(&self, field: &str) -> bool {
        self.matcher.is_empty() || self.matcher.is_match(field)
    }

    #[inline]
    pub fn matches_any(&self, fields: &[&str]) -> bool {
        self.matcher.is_empty() || self.matcher.matches_any(fields)
    }
}

pub fn matches_filter(pattern: &str, fields: &[&str]) -> bool {
    CompiledSearchFilter::new(pattern).matches_any(fields)
}

pub(crate) fn is_post_visible_compiled(
    post: &Post,
    board_code: &str,
    view_mode: ThreadViewMode,
    compiled_search: &CompiledSearchFilter,
    precleaned_com: Option<&str>,
    filters: &[FilterRule],
) -> bool {
    if (view_mode == ThreadViewMode::ImagesOnly || view_mode == ThreadViewMode::Gallery)
        && !post.has_file()
    {
        return false;
    }

    for rule in filters {
        if rule.hide && rule.matches(post, board_code) {
            return false;
        }
    }

    if compiled_search.is_empty() {
        return true;
    }

    let mut no_buf = [0u8; 20];
    let no_str = format_u64_stack(post.no, &mut no_buf);
    if compiled_search.matches_str(no_str) {
        return true;
    }

    if let Some(com) = precleaned_com {
        if compiled_search.matches_str(com) {
            return true;
        }
    } else if let Some(com) = post.clean_com()
        && compiled_search.matches_str(&com)
    {
        return true;
    }

    if let Some(ref raw_sub) = post.sub
        && !raw_sub.is_empty()
        && let Some(sub) = post.clean_sub()
        && compiled_search.matches_str(&sub)
    {
        return true;
    }

    if !post.name.contains('&') {
        compiled_search.matches_str(post.name.trim())
    } else {
        compiled_search.matches_str(&post.clean_name())
    }
}

pub fn is_post_visible(
    post: &Post,
    board_code: &str,
    view_mode: ThreadViewMode,
    search_filter: &str,
    filters: &[FilterRule],
) -> bool {
    let compiled = CompiledSearchFilter::new(search_filter);
    is_post_visible_compiled(post, board_code, view_mode, &compiled, None, filters)
}

pub fn is_thread_visible(
    thread: &PageThread,
    board_code: &str,
    search_filter: &str,
    filters: &[FilterRule],
) -> bool {
    if let Some(op) = thread.op() {
        for rule in filters {
            if rule.hide && rule.matches(op, board_code) {
                return false;
            }
        }
    }

    if search_filter.trim().is_empty() {
        return true;
    }

    if let Some(op) = thread.op() {
        let sub = op.clean_sub().unwrap_or_default();
        let com = op.clean_com().unwrap_or_default();
        let name = op.clean_name();
        let no_str = op.no.to_string();

        if matches_filter(search_filter, &[&sub, &com, &name, &no_str]) {
            return true;
        }
    }

    thread.replies().iter().any(|r| {
        let com = r.clean_com().unwrap_or_default();
        let name = r.clean_name();
        let no_str = r.no.to_string();
        matches_filter(search_filter, &[&com, &name, &no_str])
    })
}

pub(crate) fn is_catalog_thread_visible_compiled(
    thread: &CatalogThread,
    board_code: &str,
    compiled_search: &CompiledSearchFilter,
    filters: &[FilterRule],
) -> bool {
    if !filters.is_empty() {
        let dummy_op = Post {
            no: thread.no,
            resto: 0,
            sticky: thread.sticky,
            closed: thread.closed,
            now: thread.now.clone(),
            time: thread.time,
            name: thread.name.clone(),
            trip: thread.trip.clone(),
            id: thread.id.clone(),
            capcode: thread.capcode.clone(),
            country: thread.country.clone(),
            country_name: thread.country_name.clone(),
            sub: thread.sub.clone(),
            com: thread.com.clone(),
            tim: thread.tim,
            filename: thread.filename.clone(),
            ext: thread.ext.clone(),
            fsize: thread.fsize,
            md5: thread.md5.clone(),
            w: thread.w,
            h: thread.h,
            tn_w: thread.tn_w,
            tn_h: thread.tn_h,
            filedeleted: thread.filedeleted,
            spoiler: thread.spoiler,
            custom_spoiler: thread.custom_spoiler,
            omitted_posts: thread.omitted_posts,
            omitted_images: thread.omitted_images,
            replies: thread.replies,
            images: thread.images,
            bumplimit: thread.bumplimit,
            imagelimit: thread.imagelimit,
            tag: thread.tag.clone(),
            semantic_url: thread.semantic_url.clone(),
            since4pass: None,
            unique_ips: None,
            deleted: None,
            archived: None,
            archived_on: None,
            site_id: thread.site_id.clone(),
            origin_board: thread.origin_board.clone(),
            ..Default::default()
        };

        for rule in filters {
            if rule.hide && rule.matches(&dummy_op, thread.effective_board(board_code)) {
                return false;
            }
        }
    }

    if compiled_search.is_empty() {
        return true;
    }

    let mut no_buf = [0u8; 20];
    let no_str = format_u64_stack(thread.no, &mut no_buf);
    let sub = thread.clean_sub();
    let com = thread.clean_com();
    let name = &thread.name;
    let fn_str = thread.filename.as_deref().unwrap_or_default();
    let tag_str = thread.tag.as_deref().unwrap_or_default();

    compiled_search.matches_any(&[sub, com, name, no_str, fn_str, tag_str])
}

pub fn is_catalog_thread_visible(
    thread: &CatalogThread,
    board_code: &str,
    search_filter: &str,
    filters: &[FilterRule],
) -> bool {
    let compiled = CompiledSearchFilter::new(search_filter);
    is_catalog_thread_visible_compiled(thread, board_code, &compiled, filters)
}

