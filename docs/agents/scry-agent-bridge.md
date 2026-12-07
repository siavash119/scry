# Using `scry` with AI Agents (`AgentBridge`: CLI & MCP)

`scry` ships a built-in headless **`AgentBridge`** so AI agents and shell scripts can search, read, archive, screenshot, export media, and organize non-private GUI tabs across `4chan` / `8chan.moe`, `x.com`, `reddit.com`, and local `notes` — reusing `scry`'s existing `CookieStore`, `EndpointRateLimiter`, `ThreadArchive`, and `SavedMedia` with zero HTML scraping.

## Safety Invariants
- **`PrivateTab` / `PrivateWindow` invisibility:** Private tabs and private windows are strictly excluded from every CLI, MCP, and IPC query.
- **Read + local-save by default:** `AgentBridge` never posts, replies, votes, or deletes remotely.
- **No surprise GUI launch:** `tabs` and `open` auto-discover a running `<app>-*.sock` and return `gui_running: false` if no desktop window is active.

---

## 1. Built-in Stdio MCP Server (`scry mcp`)

Register `scry` as a standard stdio MCP server in your agent client (Antigravity, Claude Code, Cursor, etc.):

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

### Available MCP Tools
| Tool | Purpose |
| :--- | :--- |
| `scry_search` | Search local `ThreadArchive`s (default) or live boards/subreddits/X timelines (`scope: "archive" \| "live" \| "all"`). |
| `scry_read` | Fetch & read any thread, board, catalog, timeline, subreddit, or note URL in compact JSON (`limit`, `offset`, `post_ids`, `media_only`). |
| `scry_archive_list` | List permanently archived threads across Chan, X, Reddit, and Notes (`plugin`, `query`, `full_media_only`, `limit`, `offset`). |
| `scry_archive_thread` | Download and permanently archive a thread + media into `ThreadArchive`. |
| `scry_save_media` | Save an individual verified media attachment into `SavedMedia` (or an explicit `output_path`), returning path + SHA-256. |
| `scry_tabs` | List open non-private tabs (or the active non-private tab) in a live running `scry` GUI over local IPC. |
| `scry_open` | Open URLs in a live running `scry` GUI, optionally grouped inside a new named `Container` tab. |

---

## 2. Structured `--json` CLI

Every MCP capability is also available directly from the shell:

```bash
# Search local archives across all plugins (zero network calls)
scry search "rust wgpu" --json

# Search a live 4chan board catalog or Reddit subreddit or X
scry search "wayland sway" --board g --scope live --json
scry search "egui" --subreddit rust --scope live --json
scry search "iced rs" --plugin x --scope live --json

# Fetch a thread with pagination or media-only filtering
scry fetch https://boards.4chan.org/g/thread/110203754 --limit 30 --json
scry fetch https://www.reddit.com/r/rust/comments/abc123/example/ --media-only --json

# List or add ThreadArchives
scry archive list --plugin chan --full-media-only --json
scry archive add https://boards.4chan.org/g/thread/110203754

# Export a single verified media file to SavedMedia (or --output)
scry save-media https://boards.4chan.org/g/thread/110203754 --post 110203754 --json

# Inspect & organize a running GUI session (strictly non-private)
scry tabs --json
scry open https://boards.4chan.org/g/thread/110203754 https://x.com/rustlang/status/1800000000000000000 \
  --container "Research" --json
```
