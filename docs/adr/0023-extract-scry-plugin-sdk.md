# ADR 0023: Extract `scry-plugin-sdk` from `scry-runtime`

- **Status:** Accepted
- **Date:** 2026-12-16
- **Scope:** Workspace crate graph (`crates/scry-plugin-sdk`, `crates/scry-runtime`, all 7 site plugin crates)

---

## Context

Previously, `scry-runtime` (~48k LOC) served two distinct roles:

1. **Plugin authoring SDK (~23k LOC):** `PluginCore`, `PluginContext`, `PluginOutcome`, `PluginTask`, `SettingsSectionSpec`, `OriginHttpSession`, `SharedCookieStore`, `EndpointRateLimiter`, `MediaStore`, `DocumentStore`, `HashedMediaDir`, `rolling_cache`, `stream_nav`, `plugin_policies`, `ScreenshotWorkerPool`, `ExternalMediaPlayer`, `CompiledTextMatcher`, `verified_io`, `math`, and plugin-facing DTOs.
2. **Shell orchestration runtime (~25k LOC):** `ShellCore`, `RuntimeRouter`, `SettingsController`, `AgentBridge` server/dispatcher, local IPC (`ipc`), and `UnifiedFeed`.

Because all 7 site plugins (`chan`, `x`, `reddit`, `rss`, `hn`, `forum`, `notes`) depended on `scry-runtime`, any edit to `ShellCore`, `RuntimeRouter`, `SettingsController`, `UnifiedFeed`, or `AgentBridge` invalidated the compilation of every plugin crate — creating a serial rebuild bottleneck even when no plugin-facing API changed.

---

## Decision

1. **Extract `crates/scry-plugin-sdk` (15th workspace crate)** as a strictly toolkit-free crate (zero `iced`, `egui`, `eframe`, `wgpu`, `tiny-skia`, `rfd`) sitting cleanly between `scry-core` and both `scry-runtime` and the 7 site plugins:
   - Holds all 23 plugin-facing runtime modules plus 3 pure DTO modules extracted from `scry-runtime`:
     - `media_requests` (`MediaBytesFetcher`, `LightboxOriginalFetcher`, `MediaLightboxItem`, `MediaLightboxRequest`, `SavedMediaExportRequest`)
     - `agent_dto` (`Agent*` DTOs, `PluginArchiveScanOptions`, `ArchiveSortOrder`, `ARCHIVE_EXPLORER_*` UI copy constants, `run_agent_async_blocking`, `truncate_agent_snippet`)
     - `shell_settings_msg` (`KeybindDraftKey`, `KeybindTarget`, `RecordingTarget`, `KeybindScopeFilter`, `ShellSettingsMessage`)
   - `profile::load_resolved_plugin_context` reads `shell.json` overrides directly via `apply_shell_path_overrides` instead of depending on `SettingsController`.
2. **Switch all 7 site plugins' `[dependencies]` from `scry-runtime` to `scry-plugin-sdk`:**
   - Site plugins may only reference `scry-runtime` in `[dev-dependencies]` for shell-level integration tests (`ShellCore` / `RuntimeRouter` / `SettingsController`).
   - Enforced by `tests/workspace_hygiene_and_arch_guards.rs` so no plugin can silently re-introduce a production `scry-runtime` dependency.
3. **Keep `scry-runtime` re-exporting `scry_plugin_sdk::*` and all SDK submodules:**
   - Frontends (`scry-iced`, `scry-egui`), launchers (`scry`, `scry-chan`, `scry-x`), and shell-level tests continue to import from `scry_runtime` without churn.
4. **Keep `scry-core` strictly `serde` + `serde_json` only:**
   - All OS/network/SQLite/crypto/HTML/LaTeX-Unicode crates (`cookie`, `cbc`, `aes-gcm`, `httpdate`, `unicodeit`, `rusqlite`, `reqwest`, `regex`, etc.) remain in `scry-plugin-sdk`, preserving `scry-core`'s zero-I/O pure-domain boundary.

---

## Consequences

- **Parallel plugin + shell compilation:** Cargo now compiles `scry-runtime` and all 7 site plugin libraries concurrently right after `scry-plugin-sdk` finishes.
- **Zero plugin rebuilds on shell edits:** Iterating on `ShellCore`, `RuntimeRouter`, `SettingsController`, `UnifiedFeed`, `ipc`, or `AgentBridge` server code no longer recompiles any of the 7 plugin crates.
- **Clearer architectural seam:** New plugin authors (see `docs/impl/new-plugin-guide.md`) depend only on `scry-core` + `scry-plugin-sdk`, making the exact plugin-authoring surface explicit and self-contained.
