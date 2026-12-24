use std::collections::{HashMap, HashSet};
use std::path::Path;

use scry_core::{MediaKey, TabId};
use scry_plugin_sdk::{PluginTask, RequestPriority, sanitize_saved_media_filename};

use crate::model::post::{ConversationThreadData, XMediaAttachment, XMediaKind, XPost};
use crate::model::store::{
    collect_thread_attachments_with_status, fetch_verified_image_bytes, fetch_verified_mp4_bytes,
    now_unix_secs,
};

use super::{XCore, XMessage};

pub(crate) fn infer_attachment_extension(
    att: &XMediaAttachment,
    local_disk_path: Option<&Path>,
) -> &'static str {
    if let Some(ext) = local_disk_path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
    {
        match ext.to_ascii_lowercase().as_str() {
            "png" => return "png",
            "webp" => return "webp",
            "gif" => return "gif",
            "mp4" => return "mp4",
            "jpg" | "jpeg" => return "jpg",
            _ => {}
        }
    }
    if matches!(att.kind, XMediaKind::Video | XMediaKind::Gif) && att.video_mp4_url.is_some() {
        return "mp4";
    }
    let url = att
        .full_urls
        .first()
        .map(String::as_str)
        .unwrap_or(att.thumb_url.as_str())
        .to_ascii_lowercase();
    if url.contains("format=png") || url.ends_with(".png") {
        "png"
    } else if url.contains("format=webp") || url.ends_with(".webp") {
        "webp"
    } else if url.contains("format=gif") || url.ends_with(".gif") {
        "gif"
    } else if matches!(att.kind, XMediaKind::Video | XMediaKind::Gif) {
        "mp4"
    } else {
        "jpg"
    }
}

pub(crate) fn suggested_saved_media_filename(
    post: &XPost,
    attachment_idx: usize,
    att: &XMediaAttachment,
    local_disk_path: Option<&Path>,
    ext_override: Option<&str>,
) -> String {
    let raw_handle = post.author.handle.trim().trim_start_matches('@');
    let handle = if raw_handle.is_empty() {
        "x"
    } else {
        raw_handle
    };
    let ext = ext_override
        .filter(|e| !e.trim().is_empty())
        .unwrap_or_else(|| infer_attachment_extension(att, local_disk_path));
    sanitize_saved_media_filename(&format!("{handle}_{}_{attachment_idx}.{ext}", post.status_id))
}

/// Number of leading attachments in a newly loaded timeline/thread prioritized at
/// [`RequestPriority::Interactive`] so on-screen posts hydrate ahead of off-screen tail media
/// and background refreshes from other tabs.
const VISIBLE_THUMB_PRIORITY_WINDOW: usize = 12;

async fn persist_thumb_async(
    store: crate::model::store::XStore,
    owner_sid: u64,
    media_id: String,
    ext: &'static str,
    bytes: Vec<u8>,
    pinned: bool,
) -> Option<std::path::PathBuf> {
    store
        .write_thumb_bytes_async(
            owner_sid,
            media_id,
            ext.to_string(),
            bytes,
            pinned,
            now_unix_secs(),
        )
        .await
        .ok()
}

async fn persist_orig_async(
    store: crate::model::store::XStore,
    owner_sid: u64,
    media_id: String,
    suffix: String,
    bytes: Vec<u8>,
    pinned: bool,
) -> Option<std::path::PathBuf> {
    store
        .write_orig_bytes_async(owner_sid, media_id, suffix, bytes, pinned, now_unix_secs())
        .await
        .ok()
}

impl XCore {
    pub(crate) fn spawn_thumbnail_downloads_for_posts(
        &self,
        tab_id: TabId,
        posts: &[XPost],
        existing_thumbs: &HashMap<String, MediaKey>,
        is_private: bool,
    ) -> PluginTask<XMessage> {
        let mut attachments: Vec<(u64, XMediaAttachment)> = Vec::new();
        for p in posts {
            for m in &p.media {
                attachments.push((p.status_id, m.clone()));
            }
            if let Some(ref qp) = p.quoted_post {
                for m in &qp.media {
                    attachments.push((qp.status_id, m.clone()));
                }
            }
        }
        let policy = self.effective_archive_settings().retention_policy;
        let persist_to_disk = policy.persists_unpinned();
        let pinned = policy.pins_all_ingested();
        self.spawn_thumbnail_downloads_for_attachments(
            tab_id,
            attachments,
            existing_thumbs,
            persist_to_disk,
            pinned,
            is_private,
        )
    }

    pub(crate) fn spawn_thumbnail_downloads_for_thread(
        &self,
        tab_id: TabId,
        thread: &ConversationThreadData,
        existing_thumbs: &HashMap<String, MediaKey>,
        persist_to_disk: bool,
        pinned: bool,
        is_private: bool,
    ) -> PluginTask<XMessage> {
        let attachments = collect_thread_attachments_with_status(thread);
        self.spawn_thumbnail_downloads_for_attachments(
            tab_id,
            attachments,
            existing_thumbs,
            persist_to_disk,
            pinned,
            is_private,
        )
    }

    pub(crate) fn spawn_thumbnail_downloads_for_attachments(
        &self,
        tab_id: TabId,
        attachments: Vec<(u64, XMediaAttachment)>,
        existing_thumbs: &HashMap<String, MediaKey>,
        persist_to_disk: bool,
        pinned: bool,
        is_private: bool,
    ) -> PluginTask<XMessage> {
        let mut tasks = Vec::new();
        let mut scheduled_ids = HashSet::new();
        for (owner_sid, att) in attachments {
            if att.thumb_url.is_empty()
                || existing_thumbs.contains_key(&att.media_id)
                || !scheduled_ids.insert(att.media_id.clone())
            {
                continue;
            }
            let priority = if tasks.len() < VISIBLE_THUMB_PRIORITY_WINDOW {
                RequestPriority::Interactive
            } else {
                RequestPriority::Background
            };
            let client = self.client.clone();
            let media_id = att.media_id.clone();
            let thumb_url = att.thumb_url.clone();
            let store_opt = (!is_private && persist_to_disk)
                .then(|| self.store().cloned())
                .flatten();

            tasks.push(PluginTask::future(async move {
                if matches!(priority, RequestPriority::Background) {
                    // Let the leading `Interactive` visible-window tasks claim the first wave of
                    // `twimg` CDN permits before off-screen tail tasks enter the semaphore.
                    tokio::task::yield_now().await;
                }
                let Some((bytes, ext)) = fetch_verified_image_bytes(
                    &client,
                    std::slice::from_ref(&thumb_url),
                    priority,
                )
                .await
                else {
                    return XMessage::Noop;
                };
                if is_private || store_opt.is_none() {
                    XMessage::MediaFetched {
                        tab_id,
                        media_id,
                        is_orig: false,
                        is_private: true,
                        disk_path: None,
                        bytes: Some(bytes),
                    }
                } else if let Some(store) = store_opt {
                    match persist_thumb_async(store, owner_sid, media_id.clone(), ext, bytes, pinned)
                        .await
                    {
                        Some(path) => XMessage::MediaFetched {
                            tab_id,
                            media_id,
                            is_orig: false,
                            is_private: false,
                            disk_path: Some(path),
                            bytes: None,
                        },
                        None => XMessage::Noop,
                    }
                } else {
                    XMessage::Noop
                }
            }));
        }
        PluginTask::batch(tasks)
    }

    pub(crate) fn spawn_orig_download(
        &self,
        tab_id: TabId,
        owner_status_id: u64,
        att: &XMediaAttachment,
        persist_to_disk: bool,
        pinned: bool,
        is_private: bool,
    ) -> PluginTask<XMessage> {
        self.spawn_orig_download_with_priority(
            tab_id,
            owner_status_id,
            att,
            persist_to_disk,
            pinned,
            is_private,
            RequestPriority::Interactive,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spawn_orig_download_with_priority(
        &self,
        tab_id: TabId,
        owner_status_id: u64,
        att: &XMediaAttachment,
        persist_to_disk: bool,
        pinned: bool,
        is_private: bool,
        priority: RequestPriority,
    ) -> PluginTask<XMessage> {
        let client = self.client.clone();
        let media_id = att.media_id.clone();
        let store_opt = (!is_private && persist_to_disk)
            .then(|| self.store().cloned())
            .flatten();

        if !att.full_urls.is_empty() {
            let urls = att.full_urls.clone();
            return PluginTask::future(async move {
                let Some((bytes, ext)) = fetch_verified_image_bytes(&client, &urls, priority).await
                else {
                    return XMessage::Noop;
                };
                if is_private || store_opt.is_none() {
                    XMessage::MediaFetched {
                        tab_id,
                        media_id,
                        is_orig: true,
                        is_private: true,
                        disk_path: None,
                        bytes: Some(bytes),
                    }
                } else if let Some(store) = store_opt {
                    let suffix = format!("orig.{ext}");
                    match persist_orig_async(
                        store,
                        owner_status_id,
                        media_id.clone(),
                        suffix,
                        bytes,
                        pinned,
                    )
                    .await
                    {
                        Some(path) => XMessage::MediaFetched {
                            tab_id,
                            media_id,
                            is_orig: true,
                            is_private: false,
                            disk_path: Some(path),
                            bytes: None,
                        },
                        None => XMessage::Noop,
                    }
                } else {
                    XMessage::Noop
                }
            });
        }

        if att.kind == XMediaKind::Gif
            && let Some(mp4_url) = att.video_mp4_url.clone()
        {
            return PluginTask::future(async move {
                let Some((mp4_bytes, _)) =
                    fetch_verified_mp4_bytes(&client, &mp4_url, priority).await
                else {
                    return XMessage::Noop;
                };
                let allow_temp = !is_private;
                let gif_res = tokio::task::spawn_blocking(move || {
                    scry_plugin_sdk::media::transcode_mp4_to_gif_bytes(&mp4_bytes, allow_temp)
                })
                .await;
                let bytes = match gif_res {
                    Ok(Ok(gif_bytes)) => gif_bytes,
                    Ok(Err(err)) => {
                        tracing::warn!(
                            media_id = %media_id,
                            "X inline GIF transcode failed: {err}"
                        );
                        return XMessage::Noop;
                    }
                    Err(join_err) => {
                        tracing::warn!(
                            media_id = %media_id,
                            "X inline GIF transcode task panicked/cancelled: {join_err}"
                        );
                        return XMessage::Noop;
                    }
                };
                if is_private || store_opt.is_none() {
                    XMessage::MediaFetched {
                        tab_id,
                        media_id,
                        is_orig: true,
                        is_private: true,
                        disk_path: None,
                        bytes: Some(bytes),
                    }
                } else if let Some(store) = store_opt {
                    match persist_orig_async(
                        store,
                        owner_status_id,
                        media_id.clone(),
                        "orig.gif".to_string(),
                        bytes,
                        pinned,
                    )
                    .await
                    {
                        Some(path) => XMessage::MediaFetched {
                            tab_id,
                            media_id,
                            is_orig: true,
                            is_private: false,
                            disk_path: Some(path),
                            bytes: None,
                        },
                        None => XMessage::Noop,
                    }
                } else {
                    XMessage::Noop
                }
            });
        }

        PluginTask::none()
    }

    pub(crate) fn spawn_pin_archive_media_downloads(
        &self,
        tab_id: TabId,
        thread: &ConversationThreadData,
        existing_thumbs: &HashMap<String, MediaKey>,
        existing_origs: &HashMap<String, MediaKey>,
    ) -> (usize, PluginTask<XMessage>) {
        self.spawn_pin_archive_media_downloads_with_priority(
            tab_id,
            thread,
            existing_thumbs,
            existing_origs,
            RequestPriority::Interactive,
        )
    }

    pub(crate) fn spawn_pin_archive_media_downloads_with_priority(
        &self,
        tab_id: TabId,
        thread: &ConversationThreadData,
        existing_thumbs: &HashMap<String, MediaKey>,
        existing_origs: &HashMap<String, MediaKey>,
        priority: RequestPriority,
    ) -> (usize, PluginTask<XMessage>) {
        let attachments = collect_thread_attachments_with_status(thread);
        self.spawn_pin_media_downloads_for_attachments_with_priority(
            tab_id,
            attachments,
            existing_thumbs,
            existing_origs,
            priority,
        )
    }

    pub(crate) fn spawn_pin_post_media_downloads(
        &self,
        tab_id: TabId,
        post: &XPost,
        existing_thumbs: &HashMap<String, MediaKey>,
        existing_origs: &HashMap<String, MediaKey>,
    ) -> PluginTask<XMessage> {
        let mut attachments = Vec::new();
        for m in &post.media {
            attachments.push((post.status_id, m.clone()));
        }
        if let Some(ref qp) = post.quoted_post {
            for m in &qp.media {
                attachments.push((qp.status_id, m.clone()));
            }
        }
        self.spawn_pin_media_downloads_for_attachments_with_priority(
            tab_id,
            attachments,
            existing_thumbs,
            existing_origs,
            RequestPriority::Interactive,
        )
        .1
    }

    pub(crate) fn spawn_pin_media_downloads_for_attachments_with_priority(
        &self,
        tab_id: TabId,
        attachments: Vec<(u64, XMediaAttachment)>,
        existing_thumbs: &HashMap<String, MediaKey>,
        existing_origs: &HashMap<String, MediaKey>,
        priority: RequestPriority,
    ) -> (usize, PluginTask<XMessage>) {
        let Some(store_ref) = self.store() else {
            return (0, PluginTask::none());
        };
        let mut tasks = Vec::new();
        let mut orig_count = 0usize;

        for (owner_sid, att) in attachments {
            let need_thumb = !att.thumb_url.is_empty()
                && !existing_thumbs
                    .get(&att.media_id)
                    .is_some_and(|k| !k.is_ephemeral());
            if need_thumb {
                let client = self.client.clone();
                let store = store_ref.clone();
                let mid = att.media_id.clone();
                let turl = att.thumb_url.clone();
                tasks.push(PluginTask::future(async move {
                    let Some((bytes, ext)) = fetch_verified_image_bytes(
                        &client,
                        std::slice::from_ref(&turl),
                        priority,
                    )
                    .await
                    else {
                        return XMessage::Noop;
                    };
                    match persist_thumb_async(store, owner_sid, mid.clone(), ext, bytes, true).await
                    {
                        Some(path) => XMessage::MediaFetched {
                            tab_id,
                            media_id: mid,
                            is_orig: false,
                            is_private: false,
                            disk_path: Some(path),
                            bytes: None,
                        },
                        None => XMessage::Noop,
                    }
                }));
            }

            let has_disk_orig = existing_origs
                .get(&att.media_id)
                .is_some_and(|k| !k.is_ephemeral());
            if has_disk_orig {
                continue;
            }
            match att.kind {
                XMediaKind::Image if !att.full_urls.is_empty() => {
                    orig_count += 1;
                    let client = self.client.clone();
                    let store = store_ref.clone();
                    let mid = att.media_id.clone();
                    let urls = att.full_urls.clone();
                    tasks.push(PluginTask::future(async move {
                        let Some((bytes, ext)) =
                            fetch_verified_image_bytes(&client, &urls, priority).await
                        else {
                            return XMessage::FullMediaItemFailed { tab_id };
                        };
                        let suffix = format!("orig.{ext}");
                        match persist_orig_async(store, owner_sid, mid.clone(), suffix, bytes, true)
                            .await
                        {
                            Some(path) => XMessage::MediaFetched {
                                tab_id,
                                media_id: mid,
                                is_orig: true,
                                is_private: false,
                                disk_path: Some(path),
                                bytes: None,
                            },
                            None => XMessage::FullMediaItemFailed { tab_id },
                        }
                    }));
                }
                XMediaKind::Video | XMediaKind::Gif => {
                    if let Some(ref mp4_url) = att.video_mp4_url {
                        orig_count += 1;
                        let client = self.client.clone();
                        let store = store_ref.clone();
                        let mid = att.media_id.clone();
                        let vurl = mp4_url.clone();
                        let transcode_gif = att.kind == XMediaKind::Gif
                            && scry_plugin_sdk::media::is_ffmpeg_available();
                        tasks.push(PluginTask::future(async move {
                            let Some((bytes, suffix)) =
                                fetch_verified_mp4_bytes(&client, &vurl, priority).await
                            else {
                                return XMessage::FullMediaItemFailed { tab_id };
                            };
                            let (bytes, suffix) = if transcode_gif {
                                let mp4_for_transcode = bytes.clone();
                                match tokio::task::spawn_blocking(move || {
                                    scry_plugin_sdk::media::transcode_mp4_to_gif_bytes(
                                        &mp4_for_transcode,
                                        true,
                                    )
                                })
                                .await
                                {
                                    Ok(Ok(gif_bytes)) => (gif_bytes, "orig.gif".to_string()),
                                    _ => (bytes, suffix),
                                }
                            } else {
                                (bytes, suffix)
                            };
                            match persist_orig_async(
                                store,
                                owner_sid,
                                mid.clone(),
                                suffix,
                                bytes,
                                true,
                            )
                            .await
                            {
                                Some(path) => XMessage::MediaFetched {
                                    tab_id,
                                    media_id: mid,
                                    is_orig: true,
                                    is_private: false,
                                    disk_path: Some(path),
                                    bytes: None,
                                },
                                None => XMessage::FullMediaItemFailed { tab_id },
                            }
                        }));
                    }
                }
                _ => {}
            }
        }
        (orig_count, PluginTask::batch(tasks))
    }
}
