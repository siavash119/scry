# Rich Interleaved Post Bodies & Cross-Plugin `LinkEmbed` Architecture — Primary-Source Research

**Date:** 2027-01-01  
**Scope:** Primary-source audit of how `scry-core`, `scry-iced`, `scry-egui`, all 6 stream plugins (`Chan`, `Reddit`, `HN`, `Forum`, `RSS`, `X`), and `UnifiedFeed` currently model, measure, virtualize, screenshot, and hint-target post bodies and embeds — plus architectural trade-offs for **interleaved rich body blocks** and **cross-plugin `LinkEmbed` cards**.  
**Companion Research:** [`link-embeds-youtube-x.md`](link-embeds-youtube-x.md) (HTTP oEmbed/thumbnail probes, SSRF/privacy rules, `EndpointRateLimiter`, `HashedMediaDir`, and `ExternalMediaPlayer` integration).

---

## 1. Shared Body & Card Primitives (`scry-core`, `scry-iced`, `scry-egui`)

### 1.1 `scry-core`: Flat Spans + Trailing Card Sections

| Primitive | File & Lines | Current Role & Limitations |
|---|---|---|
| `RichTextSpan<Link>` & `RichTextStyle` | `crates/scry-core/src/rich_text.rs:10-65` | Domain-neutral styled text spans (`Plain`, `Muted`, `Accent`, `QuoteLink`, `AccentOrange`, `Quote`, `PinkQuote`, `Danger`, `Callout`, `InlineCode`, `BlockCode`, `Spoiler { revealed }`, `MathInline`, `MathBlock { boxed }`), with `link: Option<Link>`, `underline`, `bold`, `highlight`, `is_parent_ref`, `hover_preview_key`. Pure inline text — cannot embed non-text widgets mid-body. |
| `StreamCardSpec<M>` | `crates/scry-core/src/stream_page.rs:350-445` | Declarative card projection consumed by `StandardIcedView` and `StandardEguiView`. Currently models body content as a **single flat** `pub body_spans: Vec<RichTextSpan<M>>` (line 366), followed by **trailing card-level slots**: `callout`, `poll`, `media_grid`, `quoted_card`, `media_pills`, `embeds: Vec<StreamEmbedSpec<M>>` (line 373), `inline_banner`, and `footer_pills`. |
| `StreamEmbedSpec<M>` | `crates/scry-core/src/stream_page.rs:344-348` | Currently a minimal 3-field link pill: `{ pub label: String, pub url: String, pub on_click: Option<M> }`. Has canonical `HintMode` helper `stream_embed_hint_id(prefix, item_key, embed_idx)` (`stream_page.rs:47-50`) and `into_unit()` stripping (`stream_page.rs:1002-1010`). |
| `UniversalCardSpec<'a>` | `crates/scry-core/src/universal_card.rs:975-1025` | Toolkit-free width/height geometry descriptor (`header_items`, `sub_header_texts`, `media_items`, `heading_text`, `wrapped_pills`, `body_text: Option<Cow<'a, str>>`, `footer_min_width`, `footer_height`, `extra_children_height`). `StreamCardSpec::to_universal_card_spec_with_media` (`stream_page.rs:581-860`) projects `body_spans` to concatenated `body_text` and floors `footer_min_width` to `240.0` when `!self.embeds.is_empty()` (line 759). |
| `StreamItemKey<SubKey>` | `crates/scry-core/src/virtual_stream.rs:277-315` | `{ pub item_key: u64, pub sub_key: Option<SubKey>, pub attachment_idx: usize }`. Already supports a `usize` sub-slot index (`attachment_idx`, defaulting to `0` for root/body slots). |
| `StandardScreenshotJob` | `crates/scry-core/src/stream_page.rs:1054-1065` | Toolkit-free offscreen screenshot job carrying `Vec<StreamCardSpec<()>>` (`into_unit()`). Rendered directly by both `scry-iced` and `scry-egui` with zero per-plugin screenshot boilerplate. |

### 1.2 `scry-iced`: Two Distinct Body Renderers

`scry-iced` has **two** body-rendering paths:

1. **`render_rich_text_spans_with_hover` (`crates/scry-iced/src/rich_text.rs:43-140`, `StandardIcedView` at `crates/scry-iced/src/standard_view.rs:1390-1410`)**
   - Converts `Vec<RichTextSpan<M>>` into `iced::widget::rich_text` wrapped by `wrap_snapped_rich_text` (`rich_text.rs:180-285`) for HiDPI-crisp 1px underlines.
   - Stateless (no `HydratedBodyPool` entries needed), supports inline spoilers, monospace code spans, math blocks, search highlights, `HintMode` inline badges, and `QuoteHoverPreview`.
   - **Used by:** `StandardIcedView` (`Forum`, `HN`, `Reddit`, `RSS`, `UnifiedFeed`), `XPlugin` live view, and `ChanPlugin` fallback for rich markup / search highlights / `HintMode` / nested parent refs.
   - **Trade-off:** `iced::widget::rich_text` is **not** drag-selectable.
2. **`HydratedBodyPool<SubKey>` + `build_selectable_body_with_hover` (`crates/scry-iced/src/selectable_text.rs:855-1380`)**
   - Window-hydrated pool of read-only `text_editor::Content` buffers keyed by `StreamItemKey<SubKey>` (`selectable_text.rs:1168-1270`), wrapped in `ReadOnlyEditorGuard` (`selectable_text.rs:369-490`) for drag-selection + single-click URL/quote activation + `QuoteHoverPreview` + 1px underlines.
   - `sync_with_plan` (`selectable_text.rs:1244-1270`) prunes unmounted entries when `total_len > VIRTUAL_STREAM_THRESHOLD` (`80`).
   - **Used exclusively by:** `ChanPlugin` (via `ChanBodyPool(HydratedBodyPool<NestedReplyPath>)` in `crates/scry-plugin-chan/src/gui/app/state.rs:43`) and `VirtualStreamController` (`crates/scry-iced/src/virtual_stream.rs:1226`).
   - **Layout invalidation:** `MeasuredLayoutCache` (`crates/scry-iced/src/virtual_stream.rs:52-125`) supports both global `geometry_key` invalidation (`ensure_key`) and **$O(1)$ per-item invalidation** via `MeasuredLayoutCache::evict_item(item_key)` (lines 76-92), which bumps `evicted_item_gens` so `KeyedVirtualColumn` re-measures only the mutated card without clearing the entire stream.

### 1.3 `scry-egui`: Unified Selectable `Galley` Renderer

- `crates/scry-egui/src/rich_text.rs:197-500`: `build_rich_text_layout_job` + `show_selectable_rich_text_with_hover` render **all** `RichTextSpan<Link>` bodies as drag-selectable `Arc<egui::Galley>` with `CharIndex` link hit-testing, `RichTextCache<K, Link>` caching, and `QuoteHoverPreview`.
- Because `egui` has **no** `text_editor::Content` / `HydratedBodyPool` split, splitting a post body into multiple text chunks around an interleaved `LinkEmbed` card in `scry-egui` is trivial: each `BodyBlock::Text` simply calls `show_selectable_rich_text_with_hover` (or `show_egui_rich_text_spans` in `crates/scry-egui/src/standard_view.rs:1165`) with a `(card_key, block_idx)` widget/cache ID.
- Virtualization uses `EguiVirtualStreamState` (`crates/scry-egui/src/virtual_stream.rs`), which recomputes card heights immediately when `state_hash` / `filter_key` changes (`crates/scry-egui/src/standard_view.rs:380-405`).

---

## 2. How All 6 Stream Plugins + `UnifiedFeed` Render Bodies & Embeds Today

| Surface | Live View Adapter | Screenshot Pipeline | Body Representation Today | Current Embed / Link Card Support |
|---|---|---|---|---|
| **`ForumPlugin`** | `StandardIcedView` / `StandardEguiView` (`crates/scry-plugin-forum/src/{iced,egui}_view/mod.rs`) | `StandardScreenshotJob` | `StreamCardSpec::body_spans` (`crates/scry-plugin-forum/src/core/page_spec.rs:54-78`) | **Only current user of `StreamCardSpec::embeds`** (`page_spec.rs:106-119`), extracted from XenForo2 iframes (`engine/xenforo2.rs:720`) and rendered as flat clickable pills at the bottom of the card (`scry-iced/src/standard_view.rs:1741-1780`, `scry-egui/src/standard_view.rs:1349-1380`). |
| **`RedditPlugin`** | `StandardIcedView` / `StandardEguiView` (`crates/scry-plugin-reddit/src/{iced,egui}_view/mod.rs`) | `StandardScreenshotJob` | `StreamCardSpec::body_spans` (`crates/scry-plugin-reddit/src/core/page_spec.rs:39-67`) | Uses `media_grid` (galleries/images/video thumbs) and `quoted_card` (crossposts). `embeds` is empty; YouTube/X URLs in comments or self-text are plain `RichTextSpan::link`. |
| **`HnPlugin`** | `StandardIcedView` / `StandardEguiView` (`crates/scry-plugin-hn/src/{iced,egui}_view/mod.rs`) | `StandardScreenshotJob` | `StreamCardSpec::body_spans` (`crates/scry-plugin-hn/src/core/page_spec.rs:75-100`) | `embeds` is empty; URLs in HN comments and story titles are plain `RichTextSpan::link`. |
| **`RssPlugin`** | `StandardIcedView` / `StandardEguiView` (`crates/scry-plugin-rss/src/{iced,egui}_view/mod.rs`) | `StandardScreenshotJob` | `StreamCardSpec::body_spans` (`crates/scry-plugin-rss/src/core/page_spec.rs:66-70`) — currently a single `RichTextSpan::plain(model.body_text)` (doesn't even tokenize inline URLs yet!). | `media_grid` for enclosure image/video; `embeds` is empty. |
| **`UnifiedFeed`** | Projects `FeedItem` → `StreamCardSpec<UnifiedFeedCardAction>` via `project_unified_feed_stream_card_live` (`crates/scry-runtime/src/unified_feed_spec.rs:604`), rendered by `scry-iced/src/default_views.rs:455-760` & `scry-egui/src/default_views.rs:452-565` (calling into `StandardIcedView`/`StandardEguiView` card renderers!) | `UnifiedFeedScreenshotJob` → `project_unified_feed_screenshot_job` → `StandardScreenshotJob` (`crates/scry-egui/src/screenshot.rs:483-495`) | `StreamCardSpec::body_spans` | Automatically inherits any `StreamCardSpec` body/embed rendering if `FeedItem` carries embed metadata (or if `UnifiedFeed` keeps feeds compact and opts out). |
| **`ChanPlugin`** | Custom `PostCard` (`crates/scry-plugin-chan/src/gui/components/post_card.rs:971`, `crates/scry-plugin-chan/src/egui_view/post_card.rs:506`) directly on `UniversalCard` | Custom `ChanScreenshotJob` (`crates/scry-plugin-chan/src/core/screenshot.rs:72-160`) | **Iced:** `ChanBodyPool` (`HydratedBodyPool<NestedReplyPath>`) for plain comments (`rich_comment.rs:337-350`), falling back to `render_rich_text_spans_with_hover` for spoilers/code/math/highlights/hints/nested parent refs (`rich_comment.rs:205-335`). **Egui:** `render_selectable_rich_comment_hinted` (`egui_view/rich_comment.rs:155-285`) via `RichCommentCache`. | No link embeds yet; URLs are `CommentToken::Url` → `QuoteTarget::Url(url)`. Geometry uses `build_post_universal_card_spec` (`core/geometry.rs:703-815`) with `extra_children_height`. |
| **`XPlugin`** | Custom live `XIcedView` (`crates/scry-plugin-x/src/iced_view/mod.rs:915-935, 1749`) & `XEguiView` (`crates/scry-plugin-x/src/egui_view/mod.rs:177`); uses `StreamCardSpec` only for `Trends` (`core/page_spec.rs:465`) and `StandardScreenshotJob` (`core/page_spec.rs:547-920`) | `StandardScreenshotJob` (`core/page_spec.rs:990`) | `build_x_rich_spans` → `render_rich_text_spans` (iced) / `show_selectable_rich_text` (egui) | Already has native X `quoted_post` cards, `media_grid`, `poll`, and `callout` (`CommunityNote`). X-link embeds are redundant on X itself; only YouTube embeds would ever apply. |

**Key Architectural Insight:** `StandardIcedView` / `StandardEguiView` + `StreamCardSpec<M>` already power **4 full plugins (`Forum`, `Reddit`, `HN`, `RSS`) + `UnifiedFeed` + `XPlugin` screenshots/trends** through a single rendering seam. Only `ChanPlugin` (and `XPlugin`'s live stream view) use bespoke `UniversalCard` assembly.

---

## 3. Rich Interleaved Post Body Design Trade-Offs (`scry-iced` & `scry-egui`)

### 3.1 Modeling Interleaved Blocks vs. Trailing Embed Strip

Two candidate data models in `scry-core`:

#### Option A: Typed Interleaved `Vec<BodyBlock<M>>` (Inline at URL Position)
```rust
pub enum BodyBlock<M> {
    Text(Vec<RichTextSpan<M>>),
    LinkEmbed(LinkEmbedCardSpec<M>),
    // Future-ready extensibility (opt-in later):
    // CodeBlock { language: Option<String>, code: String },
    // QuoteBlock { author: Option<String>, spans: Vec<RichTextSpan<M>> },
    // InlineMedia(StreamMediaTileSpec<M>),
}
```
- **How splitting works:** A pure `scry-core` splitter scans `Vec<RichTextSpan<M>>` (or lines) and splits **only** when a recognized embeddable URL appears on its own line (or immediately after the line containing the URL, preserving the clickable URL text itself in the preceding `BodyBlock::Text` so drag-selection / copying the original URL still works!).
- **Pros:**
  - True chronological reading flow: when a poster writes *"Watch this:\nhttps://youtu.be/...\nAnd compare to:\nhttps://x.com/..."*, each embed appears directly beneath the sentence that introduced it rather than dumped in a pile at the bottom.
  - Naturally generalizes later to fenced `CodeBlock`, forum `QuoteBlock`, or RSS `InlineMedia` without redesigning `StreamCardSpec` again.
  - Zero overhead for the ~95%+ of posts with no embeds: `body_blocks` is empty (or single `BodyBlock::Text`), taking the exact fast path we have today.
- **Cons:**
  - In `ChanPlugin` (Iced), a post with an interleaved embed splits its text into 2+ chunks — breaking single continuous drag-selection across the embed boundary (same as Discord/Slack/browsers with inline embeds).
  - Slightly more work in `UniversalCardSpec` width/height estimation (must sum `BodyBlock` heights and max widths instead of measuring one `body_text`).

#### Option B: Keep Single `body_spans` + Upgrade Trailing `StreamCardSpec::embeds` to Rich `LinkEmbedCardSpec`
- **Pros:**
  - Zero changes to `HydratedBodyPool` keying or `ChanPlugin`'s `render_selectable_comment`! Single continuous drag-selection across the entire comment text is always preserved.
  - `StreamCardSpec::embeds` already exists (`stream_page.rs:373`), already has `stream_embed_hint_id` (`stream_page.rs:47`), and already renders below `body_spans` in both `StandardIcedView` and `StandardEguiView`.
  - Trivially fits `UniversalCardSpec::extra_children_height` in `ChanPlugin` (`core/geometry.rs:812`) with zero changes to `body_text` measurement.
- **Cons:**
  - Multi-paragraph posts with several links lose positional context (all embeds pile up at the bottom of the card).
  - Does not establish a `BodyBlock` primitive for future rich blocks (`CodeBlock`, `QuoteBlock`, `InlineMedia`).

### 3.2 `HydratedBodyPool` Keying Under Option A (Iced `ChanPlugin`)

If Option A (interleaved `BodyBlock`) is chosen, how does `ChanBodyPool(HydratedBodyPool<NestedReplyPath>)` handle a post with `N` text chunks?

1. **Fast path (95%+ of posts — no interleaved blocks):** Keep a single entry at `StreamItemKey::new(root, sub)` (`attachment_idx = 0`). Zero extra allocations, zero behavior change.
2. **Multi-chunk path (posts containing >= 1 interleaved `LinkEmbed`):**
   - **Sub-option 1 (Reuse `StreamItemKey::attachment_idx`):** `StreamItemKey<SubKey>` (`crates/scry-core/src/virtual_stream.rs:277-282`) **already** has `pub attachment_idx: usize`! Adding `get_chunk` / `ensure_chunk` / `apply_chunk_event` on `HydratedBodyPool` that passes `chunk_idx` into `attachment_idx` requires **zero** new key structs and keeps `sync_with_plan` pruning trivial (retain all entries whose `(item_key, sub_key)` is in `active_keys`).
   - **Sub-option 2 (Route posts with interleaved embeds through `render_rich_text_spans_with_hover`):** `ChanPlugin` (`crates/scry-plugin-chan/src/gui/components/rich_comment.rs:285-335`) *already* routes comments with rich inline markup (`[spoiler]`, `[code]`, `==redtext==`, `[math]`, search highlights, `HintMode`, nested replies) through `render_rich_text_spans_with_hover` instead of `HydratedBodyPool`. However, doing this for embeds would disable drag-selection on Iced posts that contain a YouTube/X link — **Sub-option 1 (reusing `attachment_idx`) is strictly better** if preserving drag-selection on Iced plain comments with embeds is desired.

### 3.3 Height Estimation & Zero-Jitter Async Transitions (`Placeholder` → `Loading` → `Loaded`)

When a `LinkEmbed` transitions asynchronously from `Placeholder` (Click-to-Load) → `Loading` → `Loaded` (16:9 YouTube thumbnail or 2–4 line X quote) → `Failed`:

- **Why scroll jump happens:** If a card's height grows above the current viewport (or if `KeyedVirtualColumn` / `EguiVirtualStreamState` serves a stale cached height), the viewport either jumps or clips the expanded embed.
- **Deterministic height contract in `scry-core`:**
  - Define explicit, font-scaled height constants per `LinkEmbedState` in `scry-core`:
    - `Unloaded` / `Loading` / `Failed` compact bar: fixed single-row height (~`32.0 * scale` px, e.g. `[▶ YouTube · Click to load] https://youtu.be/...` or `[𝕏 Post · Loading…]`).
    - `Loaded` YouTube card: fixed compact horizontal card height (`76.0` px min, housing a fixed `120×68` 16:9 `mqdefault.jpg` thumbnail on the left + 2-line clamped title + author + `[Play]`/`[Open]` actions on the right). Because the thumbnail box is fixed `120×68` regardless of whether the JPEG has finished decoding, **image decode never triggers a second layout shift**!
    - `Loaded` X quote card: bounded height (header row + 2–4 line clamped `body_spans` + footer timestamp/open row, measured via `TextMeasurer` or fixed 4-line cap ~`96.0–120.0 * scale` px).
- **Cache invalidation without redraw loops:**
  - **Iced (`MeasuredLayoutCache`):** When an embed fetch completes for `item_key`, call `MeasuredLayoutCache::evict_item(item_key)` (`crates/scry-iced/src/virtual_stream.rs:76-92`) — or include an `embed_state_hash` in the tab's `state_hash` / `geometry_key`. Note: `evict_item(item_key)` is $O(1)$ and avoids invalidating every other card in a 500-post thread, whereas bumping `state_hash` clears the whole `MeasuredLayoutCache`. For `StandardIcedView`, exposing a per-item invalidation hook (or bumping `state_hash` only on embed state transitions, which are user-initiated or bounded per-batch) prevents any redraw loop because state transitions are strictly monotonic (`Unloaded` → `Loading` → `Loaded`/`Failed`).
  - **Egui (`EguiVirtualStreamState`):** Include `embed_state_hash` in `page.state_hash` (used as `filter_key` at `crates/scry-egui/src/standard_view.rs:380-405`) and add each embed's deterministic height to the estimator closure (`standard_view.rs:514-535`).
  - **Scroll-jump prevention for `AutoLoad`:** Only auto-fetch embeds for items **currently within or below the visible viewport** (or keep `ClickToLoad` as the default!). Never auto-expand cards *above* `scroll_y` without scroll-offset compensation.

### 3.4 `StreamScreenshot` & `PostScreenshot` Fidelity (`for_screenshot: true`)

- **Purity rule (`CODING_STANDARDS.md` §4):** Offscreen screenshot rendering (`StandardScreenshotJob` at `crates/scry-iced/src/standard_view.rs:2335`, `crates/scry-egui/src/standard_view.rs:2380`, and `ChanScreenshotJob` at `crates/scry-plugin-chan/src/core/screenshot.rs:72`) MUST remain pure and never trigger network fetches.
- **Behavior per embed state when `for_screenshot: true`:**
  - `Loaded`: Render the rich embed card (thumbnail via `MediaCache::resolve_handle_ref` / `MediaStore` with `private_bytes` snapshot — note `StreamCardSpec::has_any_media()` at `stream_page.rs:864` must be updated to return `true` when any `LinkEmbed` carries a `thumbnail: Option<MediaKey>` so `render_standard_cards_to_screenshot_with_media` initializes `MediaCache`/`MediaStore`!). Strip interactive action buttons (`Play`, `Retry`, `Close`) and hint badges.
  - `Unloaded` / `Loading` / `Failed`: Suppress placeholder/retry chrome in screenshots (since the raw URL is already visible in the post body text, avoiding ugly `"Click to load"` buttons in exported PNGs).

### 3.5 `HintMode` Targeting for `LinkEmbed` Actions

- **`StandardPluginView` (`crates/scry-core/src/stream_page.rs:47-50, 1403-1410`):**
  - `stream_embed_hint_id(prefix, item_key, embed_idx)` (`"{prefix}:embed:{item_key}:{embed_idx}"`) **already exists** and is wired into `StreamPageSpec::collect_visible_hints` (`stream_page.rs:1403`), `StandardIcedView` (`standard_view.rs:1770`), and `StandardEguiView` (`standard_view.rs:1367`).
  - If a `Loaded` embed has a primary action (e.g. `Play in mpv` for YouTube, `Open in X tab` for X) and an `Unloaded` embed has `Load preview`, `stream_embed_hint_id` maps cleanly to the embed's primary action! If a secondary action (e.g. `Open in browser` vs `Play`) also needs a hint, we can add `stream_embed_action_hint_id(prefix, item_key, embed_idx, action_idx)` — or keep 1 primary hint per embed card to avoid HintMode badge clutter.
- **`ChanPlugin` (`crates/scry-plugin-chan/src/core/plugin.rs:2108, 2421`):**
  - Follows the exact same path-keyed convention as `chan:span:{path_key}:{span_idx}`: add `chan:embed:{path_key}:{embed_idx}` in `collect_visible_hint_targets` and `activate_hint_target`.

---

## 4. Cross-Plugin Wiring & `docs/impl/new-plugin-guide.md` Assessment

### 4.1 What `docs/impl/new-plugin-guide.md` Currently Documents

`docs/impl/new-plugin-guide.md` (§1, lines 11–18; §2, lines 115–128; §3, lines 130–136; §4–6) documents **6 deep plugin-authoring seams**:
1. `OriginHttpSession`
2. `FlatReplyTree` + `NestedCardNode`
3. `StreamNavigationController`
4. `DocumentStore` + `HashedMediaDir`
5. `StreamPageSpec` + `StandardIcedView` / `StandardEguiView` + `StandardScreenshotJob`
6. `plugin_policies` + `TabToast`

It does **not** yet document `StreamEmbedSpec` or a shared `LinkEmbed` service. Adding a shared **7th seam** (or sub-seam under #5) — `scry_plugin_sdk::LinkEmbedService` (fetch + `EndpointRateLimiter` + `ProxyPolicy` + `PrivateTab`-safe cache) + `scry_core::LinkEmbedCardSpec` rendered automatically by `StandardIcedView` / `StandardEguiView` — fits the workspace architecture cleanly and means any future plugin gets YouTube/X embeds with ~15 lines of glue.

### 4.2 Effort & Cleanest Seam Per Plugin Group

| Target | Cleanest Seam | Concrete Effort | Notes |
|---|---|---|---|
| **Shared Core + SDK + Frontends** | 1. `scry-core`: `LinkEmbedSpec` / `LinkEmbedState` + URL parser (`youtube.com`/`youtu.be`/`x.com`/`twitter.com`) + optional `BodyBlock<M>` splitter.<br>2. `scry-plugin-sdk`: `LinkEmbedStore` / `LinkEmbedFetcher` (cookieless HTTP + `ProxyPolicy` + `EndpointRateLimiter` + `PrivateTab` RAM-only isolation + bounded disk cache).<br>3. `scry-iced` & `scry-egui`: shared `render_link_embed_card` widget used by both `Standard*View` and `ChanPlugin`. | **Medium-High (one-time foundation)** | Zero plugin-to-plugin coupling; obeys `CODING_STANDARDS.md` §2 & §3. |
| **`StandardPluginView` Plugins (`Forum`, `Reddit`, `HN`, `RSS`)** | `StreamCardSpec` + `StandardIcedView` / `StandardEguiView` render `LinkEmbedCardSpec` automatically (and `StandardScreenshotJob` + `collect_visible_hints` come for free!). Each plugin only wires: (a) embed policy setting/global inheritance, (b) `LoadEmbed` / `PlayEmbed` message → `LinkEmbedFetcher` task, (c) passing resolved embed state into `page_spec.rs`. | **Low per plugin** (~40–80 LOC each after foundation; `RssPlugin` also benefits from tokenizing URLs in `body_spans`). | **Yes — `StandardPluginView` gives us all 4 plugins' dual-toolkit UI, screenshots, and `HintMode` for free!** |
| **`UnifiedFeed`** | `FeedItem` + `project_unified_feed_stream_card_live` (`crates/scry-runtime/src/unified_feed_spec.rs:604`) already projects to `StreamCardSpec`. | **Trivial (opt-in or opt-out)** | Recommend **omitting** interactive link embeds in `UnifiedFeed` (or showing only already-cached embeds read-only) to keep multi-source feed scanning compact and fast. |
| **`ChanPlugin`** | Custom `PostCard` (`gui/components/post_card.rs`, `egui_view/post_card.rs`) + `ChanBodyPool` + `core/geometry.rs` + `core/screenshot.rs`. Calls the shared `scry-iced`/`scry-egui` `render_link_embed_card` widget directly. | **Medium** (both toolkits + `geometry.rs` height/width + `ChanScreenshotJob` + `ChanCore` `chan:embed:` hints + `ChanBodyPool` chunking if Option A). | Primary target for v1 because imageboard threads rely heavily on raw YouTube/X links with zero native previews. |
| **`XPlugin`** | Custom live `XIcedView` / `XEguiView` (already renders native `quoted_post`, `poll`, `media_grid`, `callout`). | **Low–Medium (optional / deferrable)** | X-status embeds are redundant on X (native `quoted_post` already exists); only YouTube embeds would ever add value, so `XPlugin` can cleanly be deferred or limited to YouTube only. |
