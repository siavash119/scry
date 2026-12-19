# ADR 0024: Zero-GTK Linux `ksni` + Windows/macOS `tray-icon` System Tray Split

## Status
Accepted (2026-12-18)

## Context
`scry` (along with standalone `scry-chan` and `scry-x`) runs on Linux (X11 and Wayland, including wlroots compositors such as Sway/Waybar and Hyprland), Windows, and macOS, with two native frontends (`iced` and `egui`) and a zero-GUI headless CLI build (`--no-default-features`).

Users want an optional `SystemTray` resident icon with Close-to-Tray, Minimize-to-Tray, and `--start-minimized` support so background polling, `WatchedTab` desktop notifications, and local single-instance IPC remain active when windows are hidden.

The most common Rust tray crate, `tray-icon`, works natively on Windows (`Shell_NotifyIconW`) and macOS (`NSStatusBar`) with no extra system libraries, **but on Linux it requires `libayatana-appindicator3` / `libappindicator3`, `gtk3`, and a running GTK main loop**. Adding GTK3 + AppIndicator to Linux builds would:
- Break `scry`'s minimal Linux desktop build dependencies (`x11`/`wayland`/`xkbcommon`/`fontconfig` only) in CI and portable `.AppImage` / `.tar.gz` archives.
- Introduce a second native GUI toolkit event loop (`gtk::main`) alongside `winit` (`iced` / `eframe`).

## Decision
Gate `SystemTray` behind an optional Cargo feature (`tray`, enabled by default on GUI builds and disabled on headless `--no-default-features` builds) and split platform backends inside a single toolkit-agnostic adapter in `scry-runtime`:

- **Linux (`target_os = "linux"`):** Use pure-Rust **`ksni`** implementing the freedesktop `StatusNotifierItem` (SNI) D-Bus protocol directly — zero GTK3/AppIndicator C dependencies, native Wayland/Sway/Waybar/Hyprland/KDE/GNOME AppIndicator support, and clean graceful fallback when no D-Bus SNI watcher is present.
- **Windows & macOS (`target_os = "windows"`, `target_os = "macos"`):** Use **`tray-icon`** (native Win32 `Shell_NotifyIconW` and macOS `NSStatusBar`) with zero extra system libraries.

All tray actions (`ToggleVisibility`, `OpenSettings`, `QuitApplication`) are emitted as toolkit-agnostic `SystemTrayEvent` values over a channel consumed identically by `scry-iced` and `scry-egui`.

## Consequences
- **Positive:** Linux builds stay 100% zero-GTK and portable (including `.AppImage` releases); Wayland/Sway/Waybar works out of the box; Windows and macOS get native OS tray icons; headless CLI builds pay zero dependency cost; `TestSandbox` (`is_sandboxed`) suppresses tray registration cleanly in tests.
- **Negative:** Two platform backend implementations are maintained behind the `scry-runtime` tray adapter trait/struct, and Wayland compositors that do not expose client minimize events cannot trigger Minimize-to-Tray (documented in the setting description and spec; Close-to-Tray and `--start-minimized` work everywhere).
