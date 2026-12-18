# 01 — Architecture, Profiles, Routing & Plugin Lifecycle

## 1. Layered System Boundaries

Scry is structured into three strict dependency tiers. Lower layers **MUST NOT** depend on higher layers, and UI toolkits **MUST NOT** leak into domain or runtime logic:

```
┌──────────────────────────────────────────────────────────────────────┐
│  Tier 3: Presentation Frontends & Plugin Views                       │
│  Desktop GUI shells, VirtualStream renderer, UniversalCard,          │
│  MediaLightbox, DockablePanel, offscreen StreamScreenshot            │
├──────────────────────────────────────────────────────────────────────┤
│  Tier 2: Headless Runtime & Plugin Cores                             │
│  ShellCore, RuntimeRouter, ShellProfile, SharedCookieStore,          │
│  EndpointRateLimiter, MediaStore, IPC, AgentBridge (CLI + MCP),      │
│  SQLite stores, HTTP/GraphQL/RSS/HTML clients                        │
├──────────────────────────────────────────────────────────────────────┤
│  Tier 1: Pure Domain Model (Zero I/O, Zero Network, Zero UI)         │
│  TabTree, WindowWorkspace, RouteHistory, VirtualStream,              │
│  InlineReplyTree, StreamJumpList, RefreshWave, CountPrefix,          │
│  Keybind Engine, UniversalCardSpec, RichTextSpan, RetentionPolicy    │
└──────────────────────────────────────────────────────────────────────┘
```

### Architectural Invariants
1. **Headless-first:** Every network fetch, SQLite archive operation, filter evaluation, cookie import, CLI command, and MCP tool **MUST** run without initializing a windowing system or GPU context.
2. **Plugin core vs. view split:** Each plugin separates headless state/networking/persistence (`PluginCore`) from presentation rendering (`PluginView`). Multiple GUI toolkits MAY mount the same `PluginCore` simultaneously or independently.
3. **Zero global mutable state for profiles:** All paths (config, data, cache, IPC socket) are resolved through an explicit `ShellProfile` passed into `ShellCore` and `PluginContext`, enabling full sandbox isolation for testing and `--profile-dir`.

---

## 2. Shell Profiles & Distribution Modes

Scry supports three profile modes via `ShellProfile`:

| Mode | `app_id` Example | Plugin Set | Default Storage Root |
|---|---|---|---|
| **Multi-Plugin** | `"scry"` | All enabled plugins (`chan`, `x`, `reddit`, `rss`, `notes`) | OS standard config/data/cache dirs under `<app_id>` |
| **Standalone Single-Plugin** | `"scry-chan"`, `"scry-x"` | Exactly one domain plugin (no cross-plugin switcher clutter) | OS standard dirs under `<app_id>` |
| **Sandboxed (`--profile-dir <DIR>`)** | Any | Configured plugin set | `<DIR>/config`, `<DIR>/data`, `<DIR>/cache`, `<DIR>/run/<app_id>/...` |

### Profile Identity Fields
- `app_id`: Lowercase identifier used for directory names, IPC socket names, and backup filenames.
- `display_name`: Human-readable window title prefix (e.g., `"Scry"`, `"Scry Chan"`).
- `standalone_plugin_id`: `string | null`. When non-null, the shell operates in standalone mode: single-plugin CLI subcommands are promoted to the top level, plugin enable/disable toggles are hidden, and the URL bar defaults to that plugin.
- `toolkit_id`: Short identifier of the active GUI frontend (e.g., `"frontend-a"`, `"frontend-b"`, or custom frontend ID). Used to namespace the single-instance IPC socket (`<app_id>-<toolkit_id>.sock`) so two different toolkits can run side-by-side without colliding.

---

## 3. URL Resolution & Routing Pipeline

When a user enters text in the URL bar, passes positional URLs on the CLI, clicks a link, or sends an IPC `open_urls` request, the runtime resolves the target through the following ordered pipeline:

1. **Trim & Normalize:** Strip leading/trailing whitespace.
2. **Short Protocol Expansion (`ShortProtocol`):**
   - If the input begins with `<prefix>:` matching a configured `ShortProtocolMapping` (case-insensitive prefix, excluding full `http:`, `https:`, `scry:`, `note:`, `notes:`, `rss:`, `feed:`), replace `<prefix>:` with `<target>`.
   - Default mappings:
     - `4:` → `https://boards.4chan.org/`
     - `8:` → `https://8chan.moe/`
     - `x:` → `https://x.com/`
     - `r:` → `https://www.reddit.com/`
3. **System Routes (`plugin_id = "__scry__"`):**
   - `scry://settings` (optional `?q=<query>` or `#<section>`) → Settings tab
   - `scry://archive` / `scry://archive/<plugin>` (optional `?plugin=<id>&site=<site>&container=<container>` or `board=<board>`) plus archive shorthands (`archive`, `archives`, `about:archive`, `chan://archive`, `chan://{board}/archive`, `/{board}/archive`, `https://boards.4chan.org/{board}/archive`, `https://8chan.moe/{board}/archive`) → `ArchiveExplorer` tab
   - `scry://unclaimed?url=<encoded>` → Unclaimed URL fallback page (offers "Open in External Browser" and "Copy URL")
4. **Plugin Routing (`RuntimeRouter`):**
   - Query enabled plugins in configured `plugin_order` (plugins not listed in `plugin_order` follow in registration order; plugins in `disabled_plugins` are skipped).
   - The first plugin whose `parse_url(input)` returns a valid `PluginRoute` claims the URL.
5. **Fallback:**
   - If no plugin claims the URL, route to `scry://unclaimed?url=<encoded>` (or invoke `fallback_browser_command` if explicitly triggered by the "Open in External Browser" action).

### Canonical `PluginRoute` Record
Every routed tab stores a portable `PluginRoute`:
```json
{
  "plugin_id": "chan",
  "uri": "https://boards.4chan.org/g/thread/110203754",
  "title": "/g/ — Thread #110203754",
  "icon": "🍀",
  "display_type": "Thread",
  "payload": { "site": "4chan", "board": "g", "thread_no": 110203754 }
}
```
- `plugin_id`: Stable lowercase plugin ID (`"chan"`, `"x"`, `"reddit"`, `"rss"`, `"notes"`, or `"__scry__"`).
- `uri`: Canonical normalized URI used for deduplication, history, bookmarks, and IPC.
- `title`: Human-readable tab title (updated dynamically when content loads).
- `icon`: Short text/emoji glyph or icon identifier for sidebar/switcher display.
- `display_type`: Short category label (e.g., `"Catalog"`, `"Thread"`, `"Timeline"`, `"Subreddit"`, `"Feed"`, `"Article"`, `"Note"`, `"Page"`).
- `payload`: Plugin-private JSON value sufficient to rehydrate the route without re-parsing the URI.

---

## 4. Plugin Lifecycle Contract

Every plugin implements a uniform lifecycle mediated by `PluginContext`:

| Hook | Trigger | Required Behavior |
|---|---|---|
| `init(context)` | Shell startup | Load `<config_dir>/plugins/<id>.json`, open SQLite store(s) in `<data_dir>/plugins/<id>/`, initialize `SharedCookieStore` if applicable. **MUST NOT** block startup on network I/O. |
| `on_tab_opened(tab_id, route, is_private)` | Tab created or navigated | Allocate per-tab state in `PluginTabStore`. If `is_private == true`, **MUST** suppress all persistent disk/DB writes for that tab. |
| `on_tab_closed(tab_id)` | Tab closed or navigated away | Cancel in-flight fetches for `tab_id`, release per-tab state, decrement media pins. |
| `on_all_private_closed()` | Last `PrivateTab` across all windows closes | Purge all private RAM caches, private cookie overlays, private scratchpads, private screenshot buffers, and private clipboard payloads. |
| `on_tick(now_unix)` | Periodic timer (e.g., 1s) | Advance auto-refresh timers, check rate-limit cooldowns, emit pending badge/notification updates. |
| `on_keybind(tab_id, action_id, count)` | Scoped keybind dispatch | Execute `SharedKeybind` or plugin-specific action, honoring `CountPrefix` where applicable. |
| `feed_items(tab_ids)` | Container `UnifiedFeed` projection | Return normalized `FeedItem[]` for the requested child tabs without mutating tab state. |
| `archive_entries(filter)` | `ArchiveExplorer` / `AgentBridge` | Query permanently archived items (`ThreadArchive` / `FullMediaArchive`) from the plugin's SQLite store. |
| `settings_sections()` | `scry://settings` | Return declarative `SettingsSectionSpec[]` describing plugin settings and keybinds. |
| `export_settings()` / `import_settings(json)` | `SettingsBundle` | Serialize/deserialize plugin settings (stripping machine-local paths on portable export). |

---

## 5. CLI Entrypoints & Startup Sequence

### Global Flags
- `-h`, `--help`, `help`: Print CLI usage and exit `0`.
- `-V`, `--version`: Print `<app_id> <version>` and exit `0`.
- `--profile-dir <DIR>`: Run against an isolated sandbox directory.
- `--proxy <URL|direct|system>`: Ephemerally override the global `ProxyPolicy` for this process without modifying saved `shell.json` settings (`07-settings-and-persistence.md`, `08-agent-bridge-cli-mcp-and-ipc.md`).
- `--toolkit <NAME>`: Select GUI frontend (when multiple toolkits are compiled in).
- `--no-ipc`: Disable single-instance IPC socket binding and forwarding (allows multiple simultaneous GUI instances against the same profile).
- `--json`: Emit machine-readable JSON on `stdout` for `AgentBridge` commands.

### Command Dispatch
1. **No subcommand / positional URLs only:**
   - Unless `--no-ipc` is set, attempt to forward positional URLs to an existing running instance via the toolkit-namespaced IPC socket (`08-agent-bridge-cli-mcp-and-ipc.md`). If forwarded successfully, exit `0`.
   - Otherwise, bind the IPC listener, load `shell.json` and `tab_tree_session.json`, initialize plugins, open any positional URLs in the focused window, and launch the GUI event loop.
2. **Top-level AgentBridge commands:** `fetch`, `search`, `archive`, `export`, `save-media`, `tabs`, `open`, `mcp` (see `08-agent-bridge-cli-mcp-and-ipc.md`).
3. **Top-level convenience commands (auto-routed by URL or plugin):**
   - `import-cookies [--from-browser ...]`
   - `download <URL>`
   - `screenshot <URL> [--width N] ...`
4. **Plugin-scoped CLI subcommands:**
   - Multi-plugin binary: `scry <plugin_id> <subcommand> [args...]` (e.g., `scry chan download ...`, `scry x trends "United States"`).
   - Standalone binary: `<bin> <subcommand> [args...]` (e.g., `scry-chan download ...`, `scry-x post "..."`).

---

## 6. Clean-Room Acceptance Criteria

1. Launching with `--profile-dir /tmp/test` **MUST NOT** read or write any file outside `/tmp/test`.
2. Running two instances with different `--toolkit` values **MUST** bind distinct IPC sockets and operate concurrently.
3. Disabling a plugin in `shell.json` (`disabled_plugins`) **MUST** prevent it from claiming URLs while preserving its saved config and archive files on disk.
4. All headless CLI and MCP commands **MUST** execute cleanly when `DISPLAY` / `WAYLAND_DISPLAY` are unset.
