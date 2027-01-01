//! Shared toolkit-free `LinkEmbed` helpers for `ChanPlugin`: private thumbnail hydration,
//! canonical hint-ID formatting, timestamp-preserving browser URL resolution, and `LinkEmbedSpec`
//! construction shared across `scry-iced` and `scry-egui`.

use scry_core::{LinkEmbedData, LinkEmbedKey, LinkEmbedSpec, LinkEmbedState, TabId};
use scry_plugin_sdk::{LinkEmbedService, MediaStore, SharedPrivateBytes};

use crate::core::message::PostStreamMessage;
use crate::model::session::TabSession;

/// Hydrates an ephemeral `private://` thumbnail byte buffer from [`LinkEmbedService`] into
/// `media` scoped to `tab_id` via [`MediaStore::store_ephemeral_bytes`], ensuring per-tab
/// ephemeral eviction (`MediaStore::purge_tab_ephemeral`) reclaims private embed thumbnails on
/// tab close while keeping `PrivateTab` rendering zero-disk.
pub(crate) fn hydrate_private_embed_thumbnail_for_tab(
    service: &LinkEmbedService,
    media: &MediaStore,
    tab_id: TabId,
    is_private: bool,
    data: &LinkEmbedData,
) {
    if is_private
        && let Some(ref mk) = data.thumbnail_media_key
        && let Some(bytes) = service.peek_private_thumbnail_bytes(mk)
    {
        media.store_ephemeral_bytes(
            tab_id,
            scry_core::EphemeralMediaRole::Thumbnail,
            true,
            mk,
            bytes,
        );
    }
}

/// Hydrates an ephemeral `private://` thumbnail byte buffer from [`LinkEmbedService`] into a
/// detached `private_bytes` snapshot (strictly for offscreen `ChanScreenshotJob` rendering).
pub(crate) fn hydrate_private_embed_thumbnail(
    service: &LinkEmbedService,
    private_bytes: &SharedPrivateBytes,
    is_private: bool,
    data: &LinkEmbedData,
) {
    if is_private
        && let Some(ref mk) = data.thumbnail_media_key
        && let Some(eph_key) = mk.as_ephemeral_key()
        && let Some(bytes) = service.peek_private_thumbnail_bytes(mk)
        && let Ok(mut guard) = private_bytes.write()
    {
        guard.insert(eph_key.to_string(), bytes);
    }
}

/// Canonical `HintMode` widget/target ID for the `embed_idx`-th inline `LinkEmbed` inside
/// a post at `path_key`.
pub(crate) fn chan_embed_hint_id(path_key: &str, embed_idx: usize) -> String {
    format!("chan:embed:{path_key}:{embed_idx}")
}

/// Resolves the external browser URL for a `LinkEmbed`, preserving YouTube `&t=` start
/// timestamps parsed from `raw_url`.
pub(crate) fn resolve_embed_browser_url(key: &LinkEmbedKey, raw_url: &str) -> String {
    let start_secs = scry_core::parse_link_embed_url(raw_url).and_then(|p| p.start_seconds);
    key.playback_url(start_secs)
}

/// Builds a [`LinkEmbedSpec`] for an inline `LinkEmbed` in a `ChanPlugin` post body, wired to
/// `PostStreamMessage::{LoadLinkEmbed, OpenLinkEmbedPrimary, OpenLinkEmbedBrowser}` via `map_msg`.
pub(crate) fn build_chan_link_embed_spec<M>(
    session: &TabSession,
    key: LinkEmbedKey,
    raw_url: String,
    post_no: u64,
    path_key: &str,
    embed_idx: usize,
    map_msg: impl Fn(PostStreamMessage) -> M,
) -> LinkEmbedSpec<M> {
    let state = session
        .link_embed_state(&key)
        .cloned()
        .unwrap_or(LinkEmbedState::Unloaded);
    let browser_url = resolve_embed_browser_url(&key, &raw_url);
    LinkEmbedSpec {
        key: key.clone(),
        raw_url: raw_url.clone(),
        state,
        on_load: Some(map_msg(PostStreamMessage::LoadLinkEmbed {
            key: key.clone(),
            post_no,
        })),
        on_primary: Some(map_msg(PostStreamMessage::OpenLinkEmbedPrimary {
            key,
            raw_url,
        })),
        on_open_browser: Some(map_msg(PostStreamMessage::OpenLinkEmbedBrowser {
            url: browser_url,
        })),
        hint_id: Some(chan_embed_hint_id(path_key, embed_idx)),
    }
}
