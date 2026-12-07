# AgentBridge: Headless Structured CLI, Stdio MCP Server, and Privacy-Isolated Local IPC

`scry` exposes a unified headless **AgentBridge** in `scry-runtime` so external scripts and AI agents can search, read, archive, export media, and organize non-private tabs across every registered `ViewPlugin` (`ChanPlugin`, `XPlugin`, `RedditPlugin`, `NotesPlugin`) through two thin transports over one shared implementation: structured `--json` CLI subcommands (`fetch`, `search`, `archive`, `save-media`, `tabs`, `open`) and a built-in stdio Model Context Protocol server (`scry mcp`), paired with a request/response extension of `scry`'s existing `0600` local Unix socket IPC.

## Considered Options

- **Shared `scry-runtime` `AgentBridge` + `--json` CLI + stdio `scry mcp` + `0600` Unix IPC RPC (chosen)**: Reuses `PluginCore`, `CookieStore`, `EndpointRateLimiter`, `ThreadArchive`, `SavedMedia`, and the existing per-toolkit Unix socket (`<app>-<toolkit>.sock`) with zero GUI dependencies and zero network listening ports. `PrivateTab`s and `PrivateWindow`s are filtered out at `ShellCore` before any IPC response is serialized, and remote write actions stay opt-in.
- **Embedded local HTTP/REST daemon (`127.0.0.1:<port>`)**: Rejected because a loopback TCP server introduces port conflicts across profiles/standalone binaries, expands local attack surface (DNS rebinding / cross-origin browser requests), and duplicates the single-instance Unix socket `scry` already manages.
- **External wrapper scripts scraping GUI state or SQLite files directly**: Rejected because direct SQLite readers bypass `EndpointRateLimiter`, `CookieStore`, `RetentionPolicy`, and `verified_io` invariants and break whenever plugin schemas evolve.

## Consequences

- **Zero-duplication reuse for Milestone 2 (`scry://archive`) and Milestone 3 (`QuickSwitcher`)**: Cross-plugin archive listing (`PluginCore::agent_list_archives`) and search (`PluginCore::agent_search`) are implemented once per plugin and reused directly by both `AgentBridge` and future in-app UI views.
- **Strict privacy boundary**: All `PrivateTab`s and `PrivateWindow`s remain invisible to CLI, MCP, and IPC queries, and live GUI commands return `gui_running: false` rather than unexpectedly spawning a window when no GUI socket is active.
- **Zero-bloat MCP transport**: Implementing JSON-RPC 2.0 MCP (`initialize`, `tools/list`, `tools/call`) directly over stdio with `serde_json` avoids adding heavy async transport dependencies while keeping `scry-runtime` toolkit-free and fast to compile.
