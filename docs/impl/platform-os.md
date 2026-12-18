# Platform & OS-Specific Implementation Notes

For portable filesystem layouts, `0600`/`0700` permission contracts, and IPC wire formats, see [`docs/spec/05-storage-archiving-and-media.md`](../spec/05-storage-archiving-and-media.md) and [`docs/spec/08-agent-bridge-cli-mcp-and-ipc.md`](../spec/08-agent-bridge-cli-mcp-and-ipc.md).

---

## 1. Linux (X11 & Wayland)

- **X11 `WM_CLASS` (ICCCM):** `crates/scry-egui/src/x11_wm_class.rs` sets `<instance>\0<class>\0` on `WM_CLASS` before window map so desktop environments and window managers group `SettingsWindow`, detached panels, and main windows accurately.
- **Mesa EGL Multi-Thread Guard:** Headless `wgpu` offscreen screenshot passes (`scry-egui`) serialize via `HEADLESS_WGPU_LOCK` to avoid Mesa EGL context races across parallel worker/test threads.
- **Unix Domain IPC Socket:** Bound at `<XDG_RUNTIME_DIR | /tmp>/<app_id>/<app_id>-<toolkit_id>.sock` with `0o600` mode (`crates/scry-runtime/src/ipc.rs`).
- **Ephemeral Private Media Staging:** Uses `<XDG_RUNTIME_DIR | /dev/shm | temp_dir>/scry-ephemeral-media-<pid>/` (`0o700`) so private `yt-dlp`/external-player temp files prefer RAM-backed `tmpfs` and are wiped on `AllPrivateClosed`.
- **Chromium Cookie Decryption:** Reads `v10`/`v11` PBKDF2-AES-128-CBC (`cbc`) keys via `secret-tool` (with KDE `kwallet-query` fallback) / `"peanuts"` fallback and strips DB `v24` 32-byte SHA-256 host-digest prefixes.

---

## 2. macOS

- **Standard Directories:** Resolved via `dirs::{config_dir, data_local_dir, cache_dir}` (`~/Library/Application Support/<app_id>` and `~/Library/Caches/<app_id>`), bypassed cleanly when `--profile-dir` / `ShellProfile::sandboxed` is active.
- **Unix IPC & Permissions:** Uses the same `0o600` Unix domain socket and `write_atomic_0600` sibling-temp rename semantics as Linux.
- **Browser Cookie Import:** Supports macOS Firefox/LibreWolf/Zen `cookies.sqlite` (including parent `profiles.ini` discovery), Chromium `Cookies` (Chrome, Edge, Brave, Chromium, Vivaldi via native `security-framework` Keychain lookup with 1003 PBKDF2 iterations + `"peanuts"` mock-keychain fallback), and Safari `Cookies.binarycookies` (with an actionable macOS TCC Full Disk Access diagnostic on `EPERM`/`EACCES`).

---

## 3. Windows

- **Single-Instance & RPC IPC (Named Pipes):** Maps `<socket_path>` deterministically via `windows_pipe_name_for_socket_path` to `\\.\pipe\scry-<stem>-<16hex>`, created with `first_pipe_instance(true)` and `reject_remote_clients(true)` (`tokio::net::windows::named_pipe::ServerOptions`), with 5× `20ms` client retries on `ERROR_PIPE_BUSY`.
- **Clipboard (`arboard`):** Cross-platform PNG and text clipboard writes in CLI and GUI modes route through `arboard` with sandbox-mode suppression during automated tests.
- **Browser Cookie Import:** Copies live browser SQLite files (+ `-wal`/`-shm`) to a temporary working directory before reading so running browsers on Windows never fail with file-sharing lock errors; supports Gecko (`Firefox`, `LibreWolf`, `Zen` with `profiles.ini` root discovery) and Chromium `v10`/`v11` (`Chrome`, `Edge`, `Brave`, `Chromium`, `Vivaldi` via `windows-sys` DPAPI `CryptUnprotectData` + `aes-gcm` AES-256-GCM), emitting an actionable diagnostic on Chrome 127+ `v20` App-Bound Encryption without process injection.
- **Desktop Notifications (WinRT Toasts):** `scry_plugin_sdk::send_desktop_notification` spawns hidden `powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden` with `CREATE_NO_WINDOW` (`0x08000000`), passing XML-escaped payload (`SCRY_TOAST_XML`, illegal XML 1.0 control characters stripped) and app name (`SCRY_TOAST_APP`) via environment variables to a static `Windows.UI.Notifications.ToastNotificationManager` script so untrusted tab titles never enter PowerShell's lexer.

---

## 4. Test Sandbox Isolation (`scry_core::TestSandbox`)

- Every integration test spawning a child CLI process uses `TestSandbox::isolate_command(...)`, overriding `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`, and `XDG_RUNTIME_DIR` (`0o700`) to prevent any test from touching live user profiles, sockets, or clipboards.
