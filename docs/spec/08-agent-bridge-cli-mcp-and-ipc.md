# 08 — Agent Bridge: `--json` CLI, MCP Stdio Server & Local IPC

## 1. Machine-Readable CLI (`--json`)

Every `AgentBridge` CLI subcommand executes headlessly (no GUI required) and supports `--json` for structured `stdout` output (diagnostics/logs go strictly to `stderr`):

### Global `--proxy <URL|direct|system>` Override
- Any GUI launch or headless CLI subcommand (`fetch`, `search`, `archive`, `export`, `save-media`, `download`, `screenshot`, `mcp`, and plugin-scoped subcommands) accepts a top-level `--proxy <URL|direct|system>` flag (`--proxy=<VALUE>` also supported).
- Accepts `"system"` (case-insensitive), `"direct"` (case-insensitive), or a validated manual proxy URL (`http://`, `https://`, `socks5://`, `socks5h://`). Empty or malformed values **MUST** fail immediately with a non-zero exit code and a credential-redacted diagnostic on `stderr`.
- **Ephemeral Scope:** Overrides the global `ProxyPolicy` for the lifetime of the current process **without** mutating `network_proxy` in `shell.json` on disk; explicit per-plugin overrides in `shell.json` remain respected.
- Propagates identically to plugin HTTP clients, `PublicCookieless` fetches, `yt-dlp`, and external media players via `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`/`NO_PROXY` environment variable overrides (cleared in `Direct` mode, inherited unchanged in `System` mode; see `05-storage-archiving-and-media.md` §7).

### GUI Launch `--start-minimized` Flag
- Passing `--start-minimized` on a GUI launch starts the application hidden in the `SystemTray` without flashing a window, temporarily enabling the tray icon for the session even if `tray_icon_enabled == false`.
- If no host OS tray service is available (or in sandboxed mode), the application logs a warning and falls back to opening the main window normally.

| Command | Arguments | Behavior |
|---|---|---|
| `fetch <URL>` | `[--json]` | Fetch a board/catalog/thread/timeline/subreddit/feed/note via the claiming plugin and return normalized JSON (`items`, `title`, `uri`, `plugin_id`). |
| `search <QUERY>` | `[--plugin <id>] [--scope archive\|live] [--limit N] [--json]` | Search archived items (default) or live endpoints across one or all enabled plugins. |
| `archive <URL>` | `[--full-media] [--json]` | Promote a thread/feed to `ThreadArchive` (or `FullMediaArchive` with `--full-media`). |
| `export <URL>` | `[--format json\|markdown] [--out <PATH>] [--json]` | Export a thread/feed/note to JSON or Markdown. |
| `save-media <URL>` | `[--out-dir <DIR>] [--json]` | Download/copy media from the target URL or post into `<saved_media_dir>` or `--out-dir`. |
| `tabs` | `[--json]` | Query the running GUI instance over local IPC for the live tab list and active tab. |
| `open <URL...>` | `[--container <TITLE>] [--background] [--json]` | Forward URL(s) to the running GUI instance over local IPC (optionally grouped under a container tab). |
| `keybinds` | `[--png [PATH]] [-o <PATH>] [--all] [--plugin <ID>] [--width <PX>] [--theme <PRESET>]` | Print effective keybindings as text, or render a multi-column `KeybindCheatSheet` PNG offscreen. |
| `mcp` | *(none)* | Launch the stdio MCP JSON-RPC 2.0 server (Section 2). |

---

## 2. MCP Stdio Server (`scry mcp`)

Implements the Model Context Protocol over newline-delimited JSON-RPC 2.0 on `stdin` / `stdout` (`stderr` reserved for diagnostics).

### Standard Client Registration Snippet
```json
{
  "mcpServers": {
    "scry": {
      "command": "scry",
      "args": ["mcp"]
    }
  }
}
```

### Handshake & Protocol Version
- `protocolVersion`: **`"2024-11-05"`**
- Supported JSON-RPC methods:
  - `initialize` → returns `{ protocolVersion: "2024-11-05", capabilities: { tools: {} }, serverInfo: { name: "<app_id>-mcp", version: "<version>" } }`.
  - `notifications/initialized` → no response (notification).
  - `ping` → `{}`.
  - `tools/list` → returns all 7 tool definitions below.
  - `tools/call` → executes tool and returns `{ content: [{ type: "text", text: "<JSON string>" }], isError?: boolean }`.
- Standard JSON-RPC 2.0 errors:
  - `-32700`: Parse error (malformed JSON line).
  - `-32600`: Invalid Request (including oversized `stdin` lines exceeding the **`2 MiB`** per-line cap).
  - `-32601`: Method not found.

### The 7 Canonical MCP Tools

| Tool Name | Input Schema (Required in **bold**) | Behavior |
|---|---|---|
| `scry_search` | `{ **query**: string, plugin?: string, scope?: "archive" \| "live" \| "all", target?: string, limit?: integer }` | Search local archives and/or live feeds across plugins (or a single plugin/target). |
| `scry_read` | `{ **url**: string, limit?: integer, offset?: integer, post_ids?: string[], media_only?: boolean, include_raw_html?: boolean }` | Fetch or read from archive the normalized thread/feed/note at `url`. |
| `scry_archive_list` | `{ plugin?: string, site?: string, container?: string, query?: string, full_media_only?: boolean, sort?: "newest" \| "oldest" \| "most_replies" \| "title_asc", limit?: integer, offset?: integer }` | List permanently archived threads/feeds/notes from plugin SQLite indices (including optional local `thumbnail_path`). |
| `scry_archive_thread` | `{ **url**: string }` | Archive the target URL (`ThreadArchive`). |
| `scry_save_media` | `{ **url**: string, post_id?: string, attachment_idx?: integer, output_path?: string }` | Save media attachments for `url` to disk within `<saved_media_dir>` and return saved file paths. Optional `output_path` **MUST** be a relative path contained within `<saved_media_dir>` (absolute paths and `..` traversal escaping `<saved_media_dir>` are rejected). |
| `scry_tabs` | `{ active_only?: boolean }` | Query running GUI instance via IPC for open tabs (or active tab only). |
| `scry_open` | `{ **urls**: string[], container_title?: string, background?: boolean }` | Open one or more URLs in the running GUI instance via IPC. |

**Privacy Invariant:** `scry_tabs` **MUST** redact or omit `PrivateTab`s (never exposing private URLs/titles to external MCP clients or CLI `tabs`).

---

## 3. Single-Instance Local IPC Wire Protocol

### Transport & Addressing
- **Unix (Linux / macOS):** Unix domain stream socket at:
  - `<runtime_dir>/<app_id>/<app_id>-<toolkit_id>.sock` (or `<DIR>/run/<app_id>/<app_id>-<toolkit_id>.sock` when `--profile-dir <DIR>` is set).
  - When no OS `<runtime_dir>` is available, falls back to `<data_dir>/run/<app_id>-<toolkit_id>.sock`, or a compact `<cache_dir>/r/...` path when needed to stay within OS Unix socket path length limits.
  - Stale socket files are unlinked before binding; socket permissions **MUST** be set to **`0600`** (owner-only).
- **Windows:** Named Pipe at:
  - `\\.\pipe\scry-<sanitized_stem>-<16_hex_hash>` (derived deterministically from the socket path).
  - Created with `first_pipe_instance = true` and `reject_remote_clients = true`.
  - Clients retry `ERROR_PIPE_BUSY` up to **5 times** with **20 ms** backoff.

### Disjoint Message Envelopes (Newline-Delimited UTF-8 JSON)

The server distinguishes two mutually exclusive request envelopes on each connection:

#### A. External URL Open (`ExternalOpenRequest`)
Sent when a second CLI invocation launches with positional URLs (without `--no-ipc`):
- **Request:** `{"urls": ["https://boards.4chan.org/g/"], "new_window": false, "private_tab": false, "private_window": false, "background": false, "start_minimized": false, "profile_dir": null}\n` (or legacy plain-text newline-separated URLs).
- **Response:** `OK\n` (server restores the window from `SystemTray` if hidden—unless `background` or `start_minimized` is `true`—brings the focused window to front, and opens URLs).

#### B. Structured IPC RPC (`IpcRpcRequest` / `IpcRpcResponse`)
Used by `scry tabs`, `scry open`, and MCP `scry_tabs` / `scry_open` (client reply timeout: **`3 seconds`**):

- **Requests:**
  1. `{"rpc": "list_tabs"}\n`
  2. `{"rpc": "get_active_tab"}\n`
  3. `{"rpc": "open_urls", "urls": ["..."], "container_title": null, "background": false}\n`

- **Responses:**
  1. `{"status": "tabs", "tabs": [{"window_id": 0, "tab_id": 1, "parent_tab_id": null, "title": "...", "url": "...", "plugin_id": "chan", "is_active": true, "is_container": false}]}\n`
  2. `{"status": "active_tab", "tab": { ... } | null}\n`
  3. `{"status": "opened", "urls": ["..."], "container_title": null}\n`
  4. `{"status": "error", "message": "..."}\n`

### Security & Failure Handling
- IPC connections are strictly local-user only (`0600` Unix socket / `reject_remote_clients` Windows pipe).
- Server connections enforce a **`2 second`** read timeout and a **`256 KiB`** maximum line length. Malformed lines, timed-out reads, or oversized payloads (> `256 KiB`) are rejected cleanly (returning `{"status": "error", ...}` and closing the connection) — never crashing or stalling the GUI event loop.
- If no GUI instance is listening on the socket, `tabs` / `open` / `scry_tabs` / `scry_open` return a structured error indicating no running GUI instance was found for the active profile/toolkit.
