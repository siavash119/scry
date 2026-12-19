# Platform & OS-Specific Implementation Notes

For portable filesystem layouts, `0600`/`0700` permission contracts, and IPC wire formats, see [`docs/spec/05-storage-archiving-and-media.md`](../spec/05-storage-archiving-and-media.md) and [`docs/spec/08-agent-bridge-cli-mcp-and-ipc.md`](../spec/08-agent-bridge-cli-mcp-and-ipc.md).

---

## 1. Linux (X11 & Wayland)

- **X11 `WM_CLASS` (ICCCM):** `crates/scry-egui/src/x11_wm_class.rs` sets `<instance>\0<class>\0` on `WM_CLASS` before window map so desktop environments and window managers group `SettingsWindow`, detached panels, and main windows accurately.
- **Mesa EGL Multi-Thread Guard:** Headless `wgpu` offscreen screenshot passes (`scry-egui`) serialize via `HEADLESS_WGPU_LOCK` to avoid Mesa EGL context races across parallel worker/test threads.
- **Unix Domain IPC Socket:** Bound at `<XDG_RUNTIME_DIR | /tmp>/<app_id>/<app_id>-<toolkit_id>.sock` with `0o600` mode (`crates/scry-runtime/src/ipc.rs`).
- **Ephemeral Private Media Staging:** Uses `<XDG_RUNTIME_DIR | /dev/shm | temp_dir>/scry-ephemeral-media-<pid>/` (`0o700`) so private `yt-dlp`/external-player temp files prefer RAM-backed `tmpfs` and are wiped on `AllPrivateClosed`.
- **Chromium Cookie Decryption:** Reads `v10`/`v11` PBKDF2-AES-128-CBC (`cbc`) keys via `secret-tool` (with KDE `kwallet-query` fallback) / `"peanuts"` fallback and strips DB `v24` 32-byte SHA-256 host-digest prefixes.
- **Desktop Notifications:** `scry_plugin_sdk::send_desktop_notification` invokes `notify-send [-i <icon_path>] -- <title> <body>` (omitting `-a` so it remains compatible with both `libnotify` and `tinynotify-send`, where `-a` is `--action DESC:CMD`), passing a locally cached post thumbnail when available or falling back to `<cache_dir>/scry-notification-icon-<dark|light>.png` (matching the active theme's luminance).
- **Application Icons, Desktop Entry & AppImage:** Canonical light/dark SVGs, freedesktop symbolic SVG, multi-size PNGs (`16`–`1024`), `.ico`, and `.icns` live under `assets/icons/`. Native windows in both `scry-iced` (`iced::window::Settings::icon` + live `iced::window::set_icon` on theme switches) and `scry-egui` (`egui::ViewportBuilder::with_icon` + live `egui::ViewportCommand::Icon` on theme switches) load the embedded theme-matched 256×256 RGBA icon via `scry_plugin_sdk::load_app_icon_rgba`. On Linux, `packaging/linux/scry.desktop` and `scripts/install-icons.sh [--dark|--light]` install the hicolor icon set and desktop entry into `~/.local/share/`, and `scripts/build-appimage.sh` packages portable `x86_64`/`aarch64` AppImages for CI and local builds.
- **System Tray (`tray` feature, ADR 0024):** `crates/scry-runtime/src/system_tray.rs` uses pure-Rust `ksni` (freedesktop `StatusNotifierItem` over D-Bus) on Linux — zero GTK3/AppIndicator C dependencies, native Wayland/Sway/Waybar/Hyprland/KDE/GNOME support, converting dedicated full-bleed bold 32×32 and 64×64 RGBA tray icons (`assets/icons/{dark,light}/scry-tray-{32,64}.png`) to network-byte-order `ARGB32` pixmaps and degrading gracefully when no D-Bus SNI watcher is present. Because `winit` `Window::set_visible(false)` is a no-op on Wayland (`scry_runtime::is_wayland_display()`), `scry-iced` sets `exit_on_close_request: false` and implements Wayland `HideToTray` / `RestoreFromTray` by closing and re-opening OS windows inside `iced::daemon` while keeping the workspace and tray alive; `scry-egui` (`eframe`, which exits when the root viewport closes) guards against cancelling close requests on Wayland so compositor kill bindings (`Super+Shift+q`) never get swallowed (use `iced` or `WINIT_UNIX_BACKEND=x11` for close-to-tray on Wayland). Headless `--no-default-features` builds disable `tray` with zero tray dependencies.

---

## 2. macOS

- **Standard Directories:** Resolved via `dirs::{config_dir, data_local_dir, cache_dir}` (`~/Library/Application Support/<app_id>` and `~/Library/Caches/<app_id>`), bypassed cleanly when `--profile-dir` / `ShellProfile::sandboxed` is active.
- **Unix IPC & Permissions:** Uses the same `0o600` Unix domain socket and `write_atomic_0600` sibling-temp rename semantics as Linux.
- **Browser Cookie Import:** Supports macOS Firefox/LibreWolf/Zen `cookies.sqlite` (including parent `profiles.ini` discovery), Chromium `Cookies` (Chrome, Edge, Brave, Chromium, Vivaldi via native `security-framework` Keychain lookup with 1003 PBKDF2 iterations + `"peanuts"` mock-keychain fallback), and Safari `Cookies.binarycookies` (with an actionable macOS TCC Full Disk Access diagnostic on `EPERM`/`EACCES`).
- **Desktop Notifications:** Dispatched via `osascript display notification`; note that AppleScript's `display notification` does not support custom per-notification image attachments.
- **Application Icon:** Multi-resolution Apple `.icns` bundles (`assets/icons/scry.icns` dark default, `assets/icons/scry-light.icns`) provide `16`–`1024` px (`1x`/`2x`) icons alongside runtime window icons.
- **System Tray (`tray` feature):** Uses `tray-icon` (`NSStatusBar`) inside `crates/scry-runtime/src/system_tray.rs` with zero external system libraries.

---

## 3. Windows

- **Single-Instance & RPC IPC (Named Pipes):** Maps `<socket_path>` deterministically via `windows_pipe_name_for_socket_path` to `\\.\pipe\scry-<stem>-<16hex>`, created with `first_pipe_instance(true)` and `reject_remote_clients(true)` (`tokio::net::windows::named_pipe::ServerOptions`), with 5× `20ms` client retries on `ERROR_PIPE_BUSY`.
- **Clipboard (`arboard`):** Cross-platform PNG and text clipboard writes in CLI and GUI modes route through `arboard` with sandbox-mode suppression during automated tests.
- **Browser Cookie Import:** Copies live browser SQLite files (+ `-wal`/`-shm`) to a temporary working directory before reading so running browsers on Windows never fail with file-sharing lock errors; supports Gecko (`Firefox`, `LibreWolf`, `Zen` with `profiles.ini` root discovery) and Chromium `v10`/`v11` (`Chrome`, `Edge`, `Brave`, `Chromium`, `Vivaldi` via `windows-sys` DPAPI `CryptUnprotectData` + `aes-gcm` AES-256-GCM), emitting an actionable diagnostic on Chrome 127+ `v20` App-Bound Encryption without process injection.
- **Desktop Notifications (WinRT Toasts):** `scry_plugin_sdk::send_desktop_notification` spawns hidden `powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden` with `CREATE_NO_WINDOW` (`0x08000000`), passing XML-escaped payload (`SCRY_TOAST_XML`, illegal XML 1.0 control characters stripped, with an optional `<image placement="appLogoOverride" src="file:///..."/>` for post thumbnails or the fallback app icon) and app name (`SCRY_TOAST_APP`) via environment variables to a static `Windows.UI.Notifications.ToastNotificationManager` script so untrusted tab titles never enter PowerShell's lexer.
- **Executable Icon Resource:** Root `build.rs` (shared by `crates/scry-chan/build.rs` and `crates/scry-x/build.rs`) embeds `assets/icons/scry.ico` (`16`–`256` px) into the `scry.exe`, `scry-chan.exe`, and `scry-x.exe` resource tables on Windows targets via `rc.exe`/`llvm-rc`/arch-matched `windres` (gracefully skipping with a warning if no resource compiler is present), complementing runtime window icons.
- **System Tray (`tray` feature):** Uses `tray-icon` (Win32 `Shell_NotifyIconW`) inside `crates/scry-runtime/src/system_tray.rs` with zero external system libraries.

---

## 4. Test Sandbox Isolation (`scry_core::TestSandbox`)

- Every integration test spawning a child CLI process uses `TestSandbox::isolate_command(...)`, overriding `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`, and `XDG_RUNTIME_DIR` (`0o700`) to prevent any test from touching live user profiles, sockets, or clipboards.
- `SystemTrayHandle::try_spawn` checks `ShellProfile::is_sandboxed` and returns `None` immediately in sandboxed mode so no test ever registers a live OS tray icon on the host desktop.
