use std::collections::{HashMap, HashSet};

use scry_core::{MediaKey, TabId};
use scry_runtime::{PluginTask, RequestPriority};

use crate::model::post::{ConversationThreadData, XMediaAttachment, XMediaKind, XPost};
use crate::model::store::{
    collect_thread_attachments_with_status, fetch_verified_image_bytes, fetch_verified_mp4_bytes,
    now_unix_secs,
};

use super::{XCore, XMessage};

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
}
