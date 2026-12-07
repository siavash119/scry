use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use scry_core::{MediaKey, TabId};
use scry_runtime::{
    PluginTask, RequestPriority, sanitize_saved_media_filename, write_saved_media_to_path,
    write_saved_media_unique,
};

use crate::model::post::{ConversationThreadData, XMediaAttachment, XMediaKind, XPost};
use crate::model::store::{
    collect_thread_attachments_with_status, fetch_verified_image_bytes, fetch_verified_mp4_bytes,
    now_unix_secs, verify_image_bytes, verify_mp4_bytes,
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
            let client = self.client.clone();
            let media_id = att.media_id.clone();
            let thumb_url = att.thumb_url.clone();
            let store_opt = (!is_private && persist_to_disk)
                .then(|| self.store.clone())
                .flatten();

            tasks.push(PluginTask::future(async move {
                let Some((bytes, ext)) = fetch_verified_image_bytes(
                    &client,
                    std::slice::from_ref(&thumb_url),
                    RequestPriority::Background,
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
                    match store.write_thumb_bytes(
                        owner_sid,
                        &media_id,
                        ext,
                        &bytes,
                        pinned,
                        now_unix_secs(),
                    ) {
                        Ok(path) => XMessage::MediaFetched {
                            tab_id,
                            media_id,
                            is_orig: false,
                            is_private: false,
                            disk_path: Some(path),
                            bytes: None,
                        },
                        Err(_) => XMessage::Noop,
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
        if att.full_urls.is_empty() {
            return PluginTask::none();
        }
        let client = self.client.clone();
        let media_id = att.media_id.clone();
        let urls = att.full_urls.clone();
        let store_opt = (!is_private && persist_to_disk)
            .then(|| self.store.clone())
            .flatten();

        PluginTask::future(async move {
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
                match store.write_orig_bytes(
                    owner_status_id,
                    &media_id,
                    &suffix,
                    &bytes,
                    pinned,
                    now_unix_secs(),
                ) {
                    Ok(path) => XMessage::MediaFetched {
                        tab_id,
                        media_id,
                        is_orig: true,
                        is_private: false,
                        disk_path: Some(path),
                        bytes: None,
                    },
                    Err(_) => XMessage::Noop,
                }
            } else {
                XMessage::Noop
            }
        })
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
        let Some(ref store_ref) = self.store else {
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
                    match store.write_thumb_bytes(
                        owner_sid,
                        &mid,
                        ext,
                        &bytes,
                        true,
                        now_unix_secs(),
                    ) {
                        Ok(path) => XMessage::MediaFetched {
                            tab_id,
                            media_id: mid,
                            is_orig: false,
                            is_private: false,
                            disk_path: Some(path),
                            bytes: None,
                        },
                        Err(_) => XMessage::Noop,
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
                        match store.write_orig_bytes(
                            owner_sid,
                            &mid,
                            &suffix,
                            &bytes,
                            true,
                            now_unix_secs(),
                        ) {
                            Ok(path) => XMessage::MediaFetched {
                                tab_id,
                                media_id: mid,
                                is_orig: true,
                                is_private: false,
                                disk_path: Some(path),
                                bytes: None,
                            },
                            Err(_) => XMessage::FullMediaItemFailed { tab_id },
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
                        tasks.push(PluginTask::future(async move {
                            let Some((bytes, suffix)) =
                                fetch_verified_mp4_bytes(&client, &vurl, priority).await
                            else {
                                return XMessage::FullMediaItemFailed { tab_id };
                            };
                            match store.write_orig_bytes(
                                owner_sid,
                                &mid,
                                &suffix,
                                &bytes,
                                true,
                                now_unix_secs(),
                            ) {
                                Ok(path) => XMessage::MediaFetched {
                                    tab_id,
                                    media_id: mid,
                                    is_orig: true,
                                    is_private: false,
                                    disk_path: Some(path),
                                    bytes: None,
                                },
                                Err(_) => XMessage::FullMediaItemFailed { tab_id },
                            }
                        }));
                    }
                }
                _ => {}
            }
        }
        (orig_count, PluginTask::batch(tasks))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spawn_save_post_media_task(
        &self,
        tab_id: TabId,
        post: XPost,
        attachment_idx: usize,
        att: XMediaAttachment,
        is_private: bool,
        local_private_bytes: Option<Vec<u8>>,
        local_disk_path: Option<PathBuf>,
        explicit_dest: Option<PathBuf>,
    ) -> PluginTask<XMessage> {
        let client = self.client.clone();
        let store_opt = (!is_private).then(|| self.store.clone()).flatten();
        let saved_media_dir = self.effective_saved_media_dir();

        PluginTask::future(async move {
            let resolved: Option<(Vec<u8>, Option<&'static str>)> =
                if let Some(priv_bytes) = local_private_bytes.filter(|b| !b.is_empty()) {
                    let ext = verify_image_bytes(&priv_bytes).or_else(|| {
                        verify_mp4_bytes(&priv_bytes).then_some("mp4")
                    });
                    Some((priv_bytes, ext))
                } else {
                    let disk_cand = local_disk_path
                        .filter(|p| p.is_file())
                        .or_else(|| store_opt.as_ref().and_then(|s| s.find_orig_media_path(&att.media_id)));
                    if let Some(ref p) = disk_cand
                        && let Ok(bytes) = std::fs::read(p)
                        && !bytes.is_empty()
                    {
                        let ext = verify_image_bytes(&bytes).or_else(|| {
                            verify_mp4_bytes(&bytes).then_some("mp4")
                        });
                        Some((bytes, ext))
                    } else if matches!(att.kind, XMediaKind::Video | XMediaKind::Gif) {
                        if let Some(ref mp4_url) = att.video_mp4_url {
                            fetch_verified_mp4_bytes(&client, mp4_url, RequestPriority::Interactive)
                                .await
                                .map(|(b, _)| (b, Some("mp4")))
                        } else if !att.full_urls.is_empty() {
                            fetch_verified_image_bytes(
                                &client,
                                &att.full_urls,
                                RequestPriority::Interactive,
                            )
                            .await
                            .map(|(b, ext)| (b, Some(ext)))
                        } else {
                            None
                        }
                    } else if !att.full_urls.is_empty() {
                        fetch_verified_image_bytes(
                            &client,
                            &att.full_urls,
                            RequestPriority::Interactive,
                        )
                        .await
                        .map(|(b, ext)| (b, Some(ext)))
                    } else if !att.thumb_url.is_empty() {
                        fetch_verified_image_bytes(
                            &client,
                            std::slice::from_ref(&att.thumb_url),
                            RequestPriority::Interactive,
                        )
                        .await
                        .map(|(b, ext)| (b, Some(ext)))
                    } else {
                        None
                    }
                };

            let Some((bytes, detected_ext)) = resolved else {
                return XMessage::SavedMediaComplete {
                    tab_id,
                    result: Err(format!(
                        "Failed to load media attachment {} for post {}",
                        attachment_idx, post.status_id
                    )),
                };
            };

            let result = if let Some(dest) = explicit_dest {
                write_saved_media_to_path(&dest, &bytes)
            } else {
                let suggested = suggested_saved_media_filename(
                    &post,
                    attachment_idx,
                    &att,
                    None,
                    detected_ext,
                );
                write_saved_media_unique(&saved_media_dir, &suggested, &bytes)
            };

            XMessage::SavedMediaComplete { tab_id, result }
        })
    }
}
