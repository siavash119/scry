# 0014. Byte-Budgeted Media Residency, Zero-Copy Pixel Slices, and Streaming GIF Rings

Date: 2026-11-29

## Status

Accepted (extends [ADR 0005](0005-decouple-plugin-core-and-scry-runtime.md), [ADR 0006](0006-idiomatic-egui-frontend-for-side-by-side-evaluation.md), and [ADR 0009](0009-async-offscreen-screenshots-and-background-ingestion.md))

## Context

Expanding and collapsing high-resolution images and animated GIFs previously caused resident memory (RSS) to climb monotonically across both UI frontends:

1. Collapsing media only mutated `VirtualStream::expanded_media` without signaling `MediaStore`, `MediaCache`, or `egui` to demote full-resolution buffers or GPU textures.
2. `MediaStore` used entry-count limits (`128` full images, `256` `(MediaKey, width, height)` tile sets, uncapped GIF maps) instead of byte budgets, retained superseded resize dimensions, and duplicated RGBA `Vec<u8>`s and `private://` byte slices across `MediaCache` and `PrivateMediaBytesLoader`.
3. `scry-egui` only invoked `ctx.forget_image` on `PrivateTab` teardown (retaining public `file://` mipmapped textures and `egui_extras::GifLoader` all-frame sequences for the entire session), while unpinned public `XStream` tabs stored `FullOriginal` downloads inside `SharedPrivateBytes` until tab close.
4. Eager all-frame GIF decoding and multi-megabyte `"scry-media-worker"` decode churn fragmented per-thread `glibc` arenas.

## Decision

1. **Deepen `MediaStore` with `MediaResidencyPolicy` and `MediaPinScope`:** `ShellSettings` exposes `MediaResidencyPolicy` (`WarmLru` [default `256 MiB`, steppable `32..=2048 MiB`] vs `EvictOnCollapse`) and `MediaPinScope` (`ViewportVisible` [default per-window surface pass] vs `ActiveTabExpanded`), alongside an isolated `64 MiB` thumbnail preview LRU and an immediate **"Purge Cached Media Now"** control in `scry://settings`. Superseded `(width, height)` tile renders for a `MediaKey` are pruned immediately, and evicted `MediaKey`s drain each frame into both `scry-iced` (`MediaCache::sync_evictions`) and `scry-egui` (`ctx.forget_image` across `file://`, `private://`, and GIF ring textures).
2. **Zero-copy `Arc<[u8]>` pixel and ephemeral backing + screenshot isolation:** `MediaStore` and `SharedPrivateBytes` standardize on `Arc<[u8]>`, shared zero-copy with `scry-iced` (`iced::Bytes::from_owner`) and `scry-egui` (`egui::load::Bytes::Shared`), deleting `PrivateMediaBytesLoader::slice_cache`, second-copy RGBA clones in `MediaCache`, and the `128`-entry persistent `full_images` map. Offscreen `PostScreenshot` captures run in an ephemeral capture scope so screenshot-only decodes never pollute live caches.
3. **Tab-scoped ephemeral roles (`Thumbnail` vs `FullOriginal`):** `MediaStore` indexes ephemeral payloads by `(TabId, EphemeralMediaRole, is_private)` for `O(1)` tab-close teardown, separating `PrivateTab` secrecy from unpinned public `XStream` originals so collapsed unpinned originals are governed by `MediaResidencyPolicy` and re-fetched transparently on demand if evicted.
4. **Unified `4`-frame streaming GIF ring + worker scratch reuse + `mimalloc`:** Expanded GIFs stream sequentially on `"scry-media-worker"` through a `4`-frame capped RGBA ring (`STREAMING_GIF_RING_FRAMES = 4`) shared by both `scry-iced` and `scry-egui` and drop to `0` frames on collapse; `"scry-media-worker"` recycles transient pixel scratch buffers, and `scry`, `scry-chan`, and `scry-x` use `mimalloc::MiMalloc` as `#[global_allocator]` so freed multi-megabyte pages return to the OS.

## Consequences

- Resident memory stays bounded across repeated expand/collapse cycles, `Expand All` (`E`) on large image threads, 200-frame GIFs, and unpinned `XStream` browsing across both `scry-iced` and `scry-egui`.
- Users can choose between instant warm re-expansion (`WarmLru`) and immediate zero-retention collapse (`EvictOnCollapse`), as well as viewport-only versus active-tab pinning, directly in `scry://settings`.
