# 07 — Settings, Session Persistence, Bundles & Short Protocols

## 1. `ShellSettings` Schema (`<config_dir>/shell.json`)

On startup, Scry reads `<default_config_dir>/shell.json` (bootstrap). If `custom_config_dir` is set, subsequent reads/writes target `<custom_config_dir>/shell.json`. Missing fields fall back to their documented defaults; unknown fields SHOULD be ignored for forward compatibility.

| Field | JSON Type | Default | Constraints / Notes |
|---|---|---|---|
| `ui_scale` | `float` | `1.0` | Clamped `0.5..=2.5` |
| `ui_font_size` | `integer` | `13` | Clamped `9..=24` |
| `tab_font_size` | `integer` | `12` | Clamped `9..=22` |
| `post_font_size` | `integer` | `13` | Clamped `9..=28` |
| `theme` | `string` | `"dark"` | Preset name (`"dark"`, `"light"`, etc.) |
| `custom_colors` | `CustomColors \| null` | `null` (omitted) | 19 hex color strings (`#RRGGBB` / `#RRGGBBAA`) |
| `keep_sidebar_global_theme` | `boolean` | `false` | Keeps sidebar on global theme when plugin overrides theme |
| `sidebar_tab_style` | `"minimal" \| "filled"` | `"filled"` | Sidebar active tab indicator style |
| `image_scaling_mode` | `"tiled_cpu" \| "direct_gpu"` | `"tiled_cpu"` | Application-wide `Lanczos3` CPU tiled downscale vs. direct uncapped GPU upload |
| `link_embed_mode` | `"off" \| "click_to_load" \| "auto_load"` | `"click_to_load"` | Global inline YouTube/X `LinkEmbed` loading policy; `PrivateTab`s always downgrade `"auto_load"` to `"click_to_load"` with zero disk writes |
| `timestamp_display_mode` | `"SystemTime" \| "RelativeRecent" \| "Relative"` | `"SystemTime"` | Card timestamp formatting |
| `media_residency_policy` | `"warm_lru" \| "evict_on_collapse"` | `"warm_lru"` | `MediaStore` eviction strategy |
| `media_pin_scope` | `"viewport_visible" \| "active_tab_expanded"` | `"viewport_visible"` | `MediaStore` pinning scope |
| `media_warm_budget_mib` | `integer` | `256` | Clamped `32..=2048` |
| `smooth_wheel_scrolling` | `boolean` | `false` | Smooth mouse wheel animation |
| `smooth_keyboard_scrolling` | `boolean` | `false` | Smooth keyboard scroll animation |
| `focus_scroll_alignment` | `FocusScrollAlignment` | `"nearest_edge"` | Keyboard `FocusStep` viewport alignment (`nearest_edge`, `top_when_scrolling`, `always_top`) |
| `card_layout` | `CardLayoutSettings` | See below | Global Appearance defaults for `card_width_mode`, `max_card_width`, `gallery_layout_mode`, and `catalog_navigation_mode` (inherited by plugins unless overridden via `card_layout_override`) |
| `plugin_themes` | `map<string, PluginThemeOverride>` | `{}` | `{ theme: string, custom_colors?: CustomColors }` |
| `shell_keybinds` | `map<string, string[]>` | `{}` | Overrides `ShellCommand` defaults by `action_id` |
| `stream_keybinds` | `map<string, string[]>` | `{}` | Overrides `SharedKeybind` defaults by `action_id` |
| `plugin_keybinds` | `map<string, map<string, string[]>>` | `{}` | Outer key: `plugin_id`; inner key: `action_id` |
| `plugin_order` | `string[]` | `[]` | Routing priority order for plugins |
| `disabled_plugins` | `string[]` | `[]` | Plugin IDs excluded from routing & UI |
| `sidebar_width` | `float` | `250.0` | Clamped `140.0..=700.0` |
| `window_width` | `float` | `1280.0` | Min `480.0` |
| `window_height` | `float` | `840.0` | Min `360.0` |
| `settings_window_width` | `float` | `880.0` | Min `560.0` |
| `settings_window_height` | `float` | `640.0` | Min `420.0` |
| `dockable_panels` | `map<string, DockablePanelPrefs>` | `{}` | Keyed by panel ID (`"quick_reply"`, `"x_composer"`, `"quick_note"`) |
| `fallback_browser_command` | `string \| null` | `null` (omitted) | External web browser command for `open_in_browser` (`w`) |
| `external_player_command` | `string` | `""` | External media player command for `open_external_media` (`O`) |
| `yt_dlp_command` | `string` | `"yt-dlp"` | Executable path/name for video extraction |
| `default_user_agent` | `string` | `"Mozilla/5.0 (X11; Linux x86_64; rv:136.0) Gecko/20100101 Firefox/136.0"` | Default HTTP `User-Agent` |
| `network_proxy` | `NetworkProxySettings` | See below | Global `ProxyPolicy` and optional per-plugin overrides (persisted `0600`) |
| `use_account_cookies_in_private_tabs` | `boolean` | `false` | Whether `PrivateTab`s may send `"account"`-class cookies |
| `cookie_import_source` | `CookieImportSource` | `"auto"` | `"auto"`, `{"browser": Kind}`, `{"browser_profile": {kind, profile}}`, or `{"custom_dir": path}` |
| `unified_feed_newest_first` | `boolean` | `true` | Sort direction for `UnifiedFeed` |
| `unified_feed_card_width_mode` | `"tight" \| "fixed" \| "expand" \| null` | `null` (Auto) | Card width mode in `UnifiedFeed` |
| `unified_feed_max_card_width` | `integer` | `860` | Clamped `320..=2400` |
| `unified_feed_media_only` | `boolean` | `false` | Filter `UnifiedFeed` to cards with media |
| `unified_feed_filter_rules` | `FeedFilterRule[]` | `[]` | `{ pattern, action: "hide"\|"collapse_stub", enabled }` |
| `screenshot_save_to_disk` | `boolean` | `true` | Save rendered PNGs to disk |
| `screenshot_copy_to_clipboard` | `boolean` | `true` | Copy rendered PNG to OS clipboard |
| `screenshots_directory_override` | `string \| null` | `null` | Custom directory for `hard_path` screenshots (default `<Pictures>/<app_id>/` on standard OS profiles, or `<data_dir>/screenshots/` in portable/sandboxed mode or when no OS Pictures dir is available) |
| `screenshot_storage_mode` | `"hard_path" \| "relative_to_archive"` | `"hard_path"` | Destination directory mode |
| `screenshot_render_width` | `integer \| null` | `null` (`960`) | Clamped `240..=4096` |
| `screenshot_filename_config` | `ScreenshotFilenameConfig` | Default templates | `{ thread_template, container_template, target_single_post, target_selected_posts, target_full_stream }` |
| `short_protocols` | `ShortProtocolMapping[]` | 4 defaults | `[{ prefix, target }]` |
| `archive` | `ArchiveSettings` | See below | Two-tier retention & rolling limits |
| `rolling_cache_dir_override` | `string \| null` | `null` | Custom root for `RollingCache` |
| `saved_media_dir_override` | `string \| null` | `null` | Custom root for `SavedMedia` (default `<Downloads>/<app_id>/` on standard OS profiles, or `<data_dir>/saved_media/` in portable/sandboxed mode or when no OS Downloads dir is available) |
| `desktop_notifications` | `"off" \| "highlights_and_watched" \| "all_unread"` | `"off"` | OS desktop notification mode (`"highlights_only"` accepted as a backwards-compatible alias for `"highlights_and_watched"`) |
| `tray_icon_enabled` | `boolean` | `false` | Show persistent `SystemTray` icon (`TrayBehavior`). Disabling automatically disables `close_to_tray` and `minimize_to_tray` |
| `close_to_tray` | `boolean` | `false` | Hide last browser window (and open detached auxiliary windows) to `SystemTray` on close instead of exiting; enabling automatically enables `tray_icon_enabled` |
| `minimize_to_tray` | `boolean` | `false` | Hide to `SystemTray` when minimized (X11, Windows, macOS; Wayland compositors such as Sway do not report client minimize events); enabling automatically enables `tray_icon_enabled` |
| `hint_label_alphabet` | `string` | `"sadfjklewcmpgh"` | Configurable lowercase alphabet for prefix-free `HintMode` jump labels (minimum 2 unique characters) |
| `quote_hover_preview` | `boolean` | `true` | Show transient floating `QuoteHoverPreview` cards when hovering quote/parent links and reply backlink pills |
| `lightbox_filmstrip_open` | `boolean` | `true` | Show the collapsible right-edge thumbnail filmstrip inside `MediaLightbox` when viewing multi-item media streams |
| `context_sidebar_open` | `boolean` | `false` | Whether the docked right-edge `ContextSidebar` Info / Content pane is open by default (not persisted from `PrivateWindow`/`PrivateTab`) |
| `context_sidebar_width` | `float` | `280.0` | Resizable width of the `ContextSidebar` content pane, clamped `220.0..=520.0` |
| `context_sidebar_split_ratio` | `float` | `0.5` | Top/bottom vertical split ratio when two `ContextSidebar` content panels are stacked, clamped `0.2..=0.8` |
| `context_sidebar_slim_rail_open` | `boolean` | `false` | Whether the `52px` slim rail (e.g. `ThreadMinimap`) is open independently of the Info / Content pane (not persisted from `PrivateWindow`/`PrivateTab`) |
| `context_sidebar_panel_prefs` | `map<string, string>` | `{}` | Preferred active `ContextSidebar` content panel ID keyed by route kind (`"<plugin_id>:<display_type>"`) |
| `custom_config_dir` | `string \| null` | `null` | Override config directory |
| `custom_data_dir` | `string \| null` | `null` | Override data directory |
| `custom_session_file` | `string \| null` | `null` | Override `tab_tree_session.json` path |

### Default `ArchiveSettings`
```json
{
  "retention_policy": "RollingWithArchived",
  "rolling_max_age_days": 30,
  "rolling_max_size_mib": 2048,
  "archive_full_media_by_default": false
}
```
(`retention_policy` accepts PascalCase `"RollingWithArchived" | "ArchiveEverything" | "ArchivedOnly"`.)

### Default `CardLayoutSettings`
```json
{
  "card_width_mode": "tight",
  "max_card_width": 0,
  "gallery_layout_mode": "tight",
  "catalog_navigation_mode": "linear"
}
```
Plugins (`chan`, `x`, `reddit`, `rss`) persist an optional `card_layout_override` (`{ "inherit_global": boolean, "settings": CardLayoutSettings }`), defaulting to `inherit_global: true` so every plugin follows Main Appearance defaults until explicitly customized.

### Default `NetworkProxySettings` & `ProxyPolicy`
```json
{
  "global": {
    "mode": "system",
    "url": "",
    "no_proxy": ""
  },
  "plugin_overrides": {}
}
```
- **`ProxyMode` (`mode`):**
  - `"system"` *(default)*: Inherit OS/shell proxy environment variables (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`).
  - `"direct"`: Connect directly and ignore all environment proxy variables.
  - `"manual"`: Route traffic through an explicit proxy `url` with an optional comma-separated `no_proxy` bypass list (hosts, domain suffixes, or CIDRs).
- **Supported Schemes & Validation:** `Manual` mode **MUST** accept only `http://`, `https://`, `socks5://`, and `socks5h://` (remote DNS) URLs with a non-empty host, valid optional port (`1..=65535`), and no whitespace or control characters. Invalid or unreachable `Manual` proxies **MUST** fail closed and **MUST NEVER** silently fall back to a direct connection.
- **`plugin_overrides`:** Optional `map<string, ProxyPolicy>` keyed by `plugin_id` (omitted when empty). Effective routing for a plugin resolves in priority order: (1) explicit per-plugin override, (2) ephemeral CLI `--proxy` override, (3) `network_proxy.global`.
- **Persistence & Credential Redaction:** `shell.json` is written atomically with **`0600`** owner-only permissions so optional embedded `user:pass@` proxy credentials are protected at rest. All UI labels, status banners, logs, and error messages **MUST** redact embedded credentials (`user:pass@` → `***@`).
- **Live Reload:** Valid changes to global or per-plugin proxy policies **MUST** propagate immediately to all active plugins and media subprocesses without restarting the application.

### Default `ShortProtocolMapping[]`
```json
[
  { "prefix": "4", "target": "https://boards.4chan.org/" },
  { "prefix": "8", "target": "https://8chan.moe/" },
  { "prefix": "x", "target": "https://x.com/" },
  { "prefix": "r", "target": "https://www.reddit.com/" }
]
```

---

## 2. `WorkspaceSession` Schema (`<data_dir>/tab_tree_session.json`)

Persists all non-private windows, tab trees, route history, and closed undo stacks:

```json
{
  "windows": [
    {
      "nodes": {
        "1": {
          "id": 1,
          "parent_id": null,
          "children": [2],
          "title": "/g/ — Technology",
          "kind": { "View": { "plugin_id": "chan", "uri": "https://boards.4chan.org/g/", "title": "/g/", "icon": "🍀", "display_type": "Catalog", "payload": {} } },
          "is_collapsed": false,
          "badge": {},
          "is_private": false,
          "route_history": { "back_stack": [], "forward_stack": [] },
          "container_view_mode": "Auto"
        }
      },
      "root_tabs": [1],
      "active_tab_id": 1,
      "width": 1280,
      "height": 840,
      "sidebar_visible": true,
      "is_private_window": false
    }
  ],
  "focused_window_index": 0,
  "closed_tabs": [],
  "closed_windows": []
}
```
**Persistence Invariants:**
- Any window with `is_private_window == true` **MUST** be stripped before writing `tab_tree_session.json`.
- Within a normal window, any `TabNode` with `is_private == true` (and its subtree) **MUST** be stripped before writing `tab_tree_session.json`.
- `closed_tabs` and `closed_windows` are capped at **100** entries each.

---

## 3. Portable `SettingsBundle` Export / Import

Allows users to back up and migrate settings across machines (`<config_dir>/<app_id>-settings-backup.json` or user-chosen path):

```json
{
  "version": 1,
  "shell": { "...": "ShellSettings with machine-local paths stripped" },
  "plugins": {
    "chan": { "...": "Chan settings" },
    "x": { "...": "X settings" },
    "reddit": { "...": "Reddit settings" },
    "rss": { "...": "RSS settings" },
    "notes": { "...": "Notes settings" }
  }
}
```
**Portable Export Sanitization Rules:**
- Strip `custom_config_dir`, `custom_data_dir`, `custom_session_file`, `screenshots_directory_override`, `rolling_cache_dir_override`, `saved_media_dir_override`.
- Reset `cookie_import_source` from `{"custom_dir": "..."}` to `"auto"`.
- Strip embedded `user:pass@` credentials from `network_proxy.global.url` and every `network_proxy.plugin_overrides[*].url` (`http://alice:secret@proxy:8080` → `http://proxy:8080`) so portable exports preserve proxy host/port without leaking passwords.
- **NEVER** include cookies, session tokens, passpins, or `tab_tree_session.json` in `SettingsBundle`.

---

## 4. Declarative Settings UI (`scry://settings` & `SettingsWindow`)

Settings are rendered from toolkit-agnostic declarative `SettingsSectionSpec` descriptors contributed by `ShellCore` and each enabled plugin:
- **Supported Control Types:** `SectionHeader`, `Toggle`, `NumberSlider` / `NumberInput`, `TextInput`, `PathRow` (editable text input + native `Browse…` picker, suppressing OS dialogs when sandboxed), `Dropdown`, `ColorPicker`, `KeybindCaptureRow`, `ActionButton`, and `InfoBanner`.
- **Live Search:** A top search bar filters sections and rows in real time across titles, descriptions, action IDs, and current keybind strings.
- **Standalone vs. Tab Mode:** Accessible either as an embedded tab (`scry://settings`, `Ctrl+,`) or as a detached `SettingsWindow` (`880 × 640`, min `560 × 420`).

### Zero-Shift 3-Track `KeybindCaptureRow` Layout Contract
- Row height: **`30px`** (`26px` control height, `3px` vertical gap between rows), stacking cleanly into 2 rows only when `detail_width < 500px`:
  - **Track 1 (`Fill`):** Action label + modified dot + compact inline `⚠` cross-scope overlap badge with hover tooltip (zero page-shifting warning callouts).
  - **Track 2 (`220px` fixed width at an identical X-coordinate across every row):** Direct-type chord input (`Unbound` placeholder) that stages edits locally without mutating other rows mid-keystroke, commits on `Enter` / `✓ Save` / blur (`""` commits `Unbound`; invalid syntax shows `danger` border and reverts on blur/`Escape`), and swaps in-place to live key capture (`● Press keys…`) with `0.0px` X/Y shift when `Record` is clicked.
  - **Track 3 (`124px` fixed width):** `64px` `Record` / `✓ Save` button + `6px` gap + permanent `54px` `Reset` / `Cancel` button (rendered disabled/muted when unmodified rather than omitted).

### `Privacy & Cookies → Network Proxy` Declarative Controls
- **Global Proxy Mode:** Segmented selector (`System (Env)` / `Direct (No Proxy)` / `Manual`) with a trailing redacted effective-policy badge and `Reset` chip. When an ephemeral CLI `--proxy` override is active, an info banner displays the redacted active override and notes that saved settings on disk are not modified.
- **Manual Proxy Inputs:** When `Manual` is selected, displays a `Proxy URL` input (with immediate inline validation rejecting unsupported schemes or malformed URLs before persisting) and a `No Proxy (Bypass List)` input.
- **On-Demand Connectivity Probe (`Test Proxy`):** Runs an asynchronous connectivity probe against the active/draft policy and displays a credential-redacted pass/fail status callout, alongside a `Reset Network Proxy` button.
- **Per-Plugin Overrides:** In multi-plugin builds (more than one enabled plugin and not standalone), renders one override row per plugin (`Inherit Global`, `System`, `Direct`, `Manual`, plus inline `Proxy URL` and validation error when `Manual`). In standalone single-plugin builds (`standalone_plugin_id != null`), per-plugin override rows **MUST** be omitted.

### `Privacy & Cookies → System Tray` Declarative Controls
- Renders a **System Tray** card (`TrayBehavior`) with three toggles (all `Off` by default):
  1. **Enable System Tray Icon** (`tray_icon_enabled`): Disabling automatically disables both **Close to System Tray** and **Minimize to System Tray**.
  2. **Close to System Tray** (`close_to_tray`): Enabling automatically enables **Enable System Tray Icon**.
  3. **Minimize to System Tray** (`minimize_to_tray`): Enabling automatically enables **Enable System Tray Icon**; includes a clear description noting that Wayland compositors (such as Sway) do not report client minimize events and that Close-to-Tray / `--start-minimized` are the primary Wayland workflows.

### Canonical Plugin Settings Section Taxonomy
Content plugins follow a unified section order: (1) `Reading`, (2) `Session & Auth`, (3) `Archiving & Storage`, (4) plugin-specific extras, and (5) `Filters`:
- **`chan` (5 sections):** `chan:general`, `chan:auth`, `chan:storage`, `chan:external_archives`, `chan:filters`.
- **`x` (4 sections):** `x:reading`, `x:session`, `x:storage`, `x:filters`.
- **`reddit` (4 sections):** `reddit:reading`, `reddit:session`, `reddit:storage`, `reddit:filters`.
- **`rss` (2 sections):** `rss:general`, `rss:archiving`.
- **`notes` (1 section):** `notes:general`.
- **Zero-Shift Settings Controls:** Settings toggles (`Enabled` ↔ `Disabled`) occupy a fixed `88px` track, stepper value pills reserve at least `88px` (expanding smoothly for longer strings without wrapping/clipping), standard `"Reset"` chips reserve a `56px` slot in side-by-side rows so toggling between default and custom values does not shift adjacent controls, and the Settings search clear (`×`) button reserves a `26px` slot.
