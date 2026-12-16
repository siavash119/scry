# Scry Rust Implementation Guide (`docs/impl/`)

This directory documents **implementation-specific** details for the Rust + `iced` / `egui` codebase of `scry`, `scry-chan`, and `scry-x`.

It sits cleanly across the seam from [`docs/spec/`](../spec/README.md):
- **`docs/spec/`** owns *what* Scry does (portable behavior, SQLite DDL, JSON schemas, wire protocols, keybindings, UI layout contracts — zero Rust/toolkit idioms).
- **`docs/impl/`** owns *how* this Rust codebase implements it (Cargo workspace layout, crate/trait/struct map, feature flags, `iced` `0.15-dev` and `egui` `0.38` toolkit conventions, and Linux/macOS/Windows OS integration).

Do **not** duplicate schemas, keybinding tables, or protocol contracts here; link to [`docs/spec/`](../spec/README.md) instead.

---

## Index

| Document | Scope |
|---|---|
| [`rust-workspace.md`](rust-workspace.md) | 14-crate Cargo workspace map, dependency boundaries, feature-flag matrix, core Rust traits & symbols (`PluginCore`, `PluginView`, `ShellCore`, `RuntimeRouter`) |
| [`new-plugin-guide.md`](new-plugin-guide.md) | End-to-end checklist for adding a new built-in plugin (`Stream`/`CatalogGrid`, `Flat`/`Threaded` inline reply nesting, `Tight`/`Fixed`/`Expand` card widths, media, `HintMode`, auth/rate-limiting, SQLite archiving, `PrivateTab` isolation, `AgentBridge`, and tests) |
| [`iced.md`](iced.md) | `scry-iced` (`iced` `0.15-dev` pinned `rev`) widget, layout, `MeasuredLayoutCache`, `KeyedVirtualColumn`, and headless `vello-cpu` screenshot conventions |
| [`egui.md`](egui.md) | `scry-egui` (`eframe` / `egui` `0.38` + `egui_virtual_list` `0.13`) immediate-mode panels, trilinear mipmaps, zero-HTTP `PrivateMediaBytesLoader`, and serialized `wgpu` offscreen rendering |
| [`platform-os.md`](platform-os.md) | Linux (X11 `WM_CLASS`, Wayland, Mesa EGL, `0600`/`0700`, `XDG_RUNTIME_DIR`), macOS (Keychain, XDG/Library), and Windows (Named Pipes, DPAPI/Chromium cookie decryption, `arboard` clipboard) |
