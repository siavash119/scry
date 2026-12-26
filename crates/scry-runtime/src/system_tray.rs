//! Toolkit-agnostic cross-platform `SystemTray` backend.
//!
//! Per ADR 0024, Linux uses pure-Rust [`ksni`] (`StatusNotifierItem` over D-Bus, zero GTK/C
//! dependencies) and Windows/macOS use [`tray_icon`] (native Win32 `Shell_NotifyIconW` and
//! macOS `NSStatusBar`). Headless `--no-default-features` builds disable the `tray` feature
//! and compile with zero tray dependencies.

#[cfg(all(
    feature = "tray",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
use std::sync::mpsc;
use std::sync::Arc;

/// Returns `true` when running under a Linux Wayland display session (unless forced to X11),
/// where compositors do not support hiding an existing top-level window without unmapping it.
pub fn is_wayland_display() -> bool {
    #[cfg(target_os = "linux")]
    {
        let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let forced_x11 = std::env::var("WINIT_UNIX_BACKEND")
            .ok()
            .is_some_and(|v| v.eq_ignore_ascii_case("x11"));
        has_wayland && !forced_x11
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Callback invoked whenever a host OS `SystemTray` event arrives so the UI event loop can wake
/// immediately without idle timer polling.
pub type TrayWakeCallback = Arc<dyn Fn() + Send + Sync>;

/// Toolkit-agnostic user interaction emitted by the host OS `SystemTray`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemTrayEvent {
    /// Primary tray activation (left-click) or clicking the `Show`/`Hide` menu item.
    ToggleVisibility,
    /// Clicking `Open Settings` in the tray context menu.
    OpenSettings,
    /// Clicking `Quit` in the tray context menu.
    QuitApplication,
}

/// Immutable snapshot of the host OS `SystemTray` presentation state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemTraySnapshot {
    /// Stable application identifier from `ShellProfile::app_id` (e.g. `scry`, `scry-chan`, `scry-x`).
    pub app_id: String,
    /// Human-readable application name from `ShellProfile::app_name`.
    pub app_name: String,
    /// Current tray tooltip text (non-private summary only).
    pub tooltip: String,
    /// Whether the browser windows are currently hidden in the tray.
    pub is_hidden: bool,
    /// Theme-matched embedded Tetraskele icon variant.
    pub icon_variant: scry_core::AppIconVariant,
}

/// Returns the Show/Hide tray context menu label for the current visibility state.
pub fn toggle_visibility_menu_label(is_hidden: bool) -> &'static str {
    if is_hidden { "Show" } else { "Hide" }
}

/// Converts packed 8-bit `RGBA` pixel bytes (`[R, G, B, A]`) into freedesktop
/// `StatusNotifierItem` `ARGB32` network byte order (`[A, R, G, B]`).
///
/// Trailing incomplete bytes (fewer than 4 bytes) are ignored without panicking.
pub fn rgba_to_sni_argb32(rgba: &[u8]) -> Vec<u8> {
    let (pixels, _remainder) = rgba.as_chunks::<4>();
    let mut out = Vec::with_capacity(pixels.len().saturating_mul(4));
    for &[r, g, b, a] in pixels {
        out.push(a);
        out.push(r);
        out.push(g);
        out.push(b);
    }
    out
}

/// Live handle to a host OS `SystemTray` icon.
///
/// Dropping the handle cleanly removes/shuts down the tray icon.
pub struct SystemTrayHandle {
    event_notify: Arc<tokio::sync::Notify>,
    #[cfg(all(
        feature = "tray",
        any(target_os = "linux", target_os = "windows", target_os = "macos")
    ))]
    last_snapshot: SystemTraySnapshot,
    #[cfg(all(feature = "tray", target_os = "linux"))]
    backend: linux_ksni::KsniBackend,
    #[cfg(all(feature = "tray", any(target_os = "windows", target_os = "macos")))]
    backend: desktop_tray_icon::TrayIconBackend,
    #[cfg(not(all(
        feature = "tray",
        any(target_os = "linux", target_os = "windows", target_os = "macos")
    )))]
    _unavailable: std::marker::PhantomData<()>,
}

impl SystemTrayHandle {
    /// Attempts to register a host OS `SystemTray` icon without a UI wake callback.
    ///
    /// Returns `None` immediately when:
    /// - `is_sandboxed` is `true` (strict `TestSandbox` suppression),
    /// - the `tray` Cargo feature is disabled, or
    /// - the host OS tray service / D-Bus SNI watcher is unavailable (logged via `tracing::warn!`).
    pub fn try_spawn(is_sandboxed: bool, initial: SystemTraySnapshot) -> Option<Self> {
        Self::try_spawn_with_waker(is_sandboxed, initial, None)
    }

    /// Attempts to register a host OS `SystemTray` icon with an optional synchronous UI wake
    /// callback invoked whenever a [`SystemTrayEvent`] is queued.
    pub fn try_spawn_with_waker(
        is_sandboxed: bool,
        initial: SystemTraySnapshot,
        wake: Option<TrayWakeCallback>,
    ) -> Option<Self> {
        if is_sandboxed {
            return None;
        }

        let event_notify = Arc::new(tokio::sync::Notify::new());

        #[cfg(all(feature = "tray", target_os = "linux"))]
        {
            let backend = linux_ksni::KsniBackend::try_spawn(
                initial.clone(),
                Arc::clone(&event_notify),
                wake,
            )?;
            Some(Self {
                event_notify,
                last_snapshot: initial,
                backend,
            })
        }

        #[cfg(all(feature = "tray", any(target_os = "windows", target_os = "macos")))]
        {
            let backend = desktop_tray_icon::TrayIconBackend::try_spawn(
                &initial,
                Arc::clone(&event_notify),
                wake,
            )?;
            Some(Self {
                event_notify,
                last_snapshot: initial,
                backend,
            })
        }

        #[cfg(not(all(
            feature = "tray",
            any(target_os = "linux", target_os = "windows", target_os = "macos")
        )))]
        {
            let _ = (initial, wake, event_notify);
            None
        }
    }

    /// Returns a cloneable async [`tokio::sync::Notify`] signalled whenever a [`SystemTrayEvent`]
    /// is queued by the host OS tray backend.
    pub fn event_notify(&self) -> Arc<tokio::sync::Notify> {
        Arc::clone(&self.event_notify)
    }

    /// Updates the tray icon, tooltip, and Show/Hide menu label when the snapshot has changed.
    ///
    /// No-op when `snapshot` is identical to the last applied snapshot.
    pub fn update(&mut self, snapshot: SystemTraySnapshot) {
        #[cfg(all(feature = "tray", target_os = "linux"))]
        {
            if self.last_snapshot == snapshot {
                return;
            }
            self.last_snapshot = snapshot.clone();
            self.backend.update(snapshot);
        }

        #[cfg(all(feature = "tray", any(target_os = "windows", target_os = "macos")))]
        {
            if self.last_snapshot == snapshot {
                return;
            }
            self.backend.update(&self.last_snapshot, &snapshot);
            self.last_snapshot = snapshot;
        }

        #[cfg(not(all(
            feature = "tray",
            any(target_os = "linux", target_os = "windows", target_os = "macos")
        )))]
        {
            let _ = snapshot;
        }
    }

    /// Drains all pending [`SystemTrayEvent`]s without blocking.
    pub fn poll_events(&self) -> Vec<SystemTrayEvent> {
        #[cfg(all(feature = "tray", target_os = "linux"))]
        {
            self.backend.poll_events()
        }

        #[cfg(all(feature = "tray", any(target_os = "windows", target_os = "macos")))]
        {
            self.backend.poll_events()
        }

        #[cfg(not(all(
            feature = "tray",
            any(target_os = "linux", target_os = "windows", target_os = "macos")
        )))]
        {
            Vec::new()
        }
    }
}

#[cfg(all(feature = "tray", target_os = "linux"))]
mod linux_ksni {
    use super::*;
    use ksni::TrayMethods;
    use std::time::Duration;

    const STARTUP_TIMEOUT: Duration = Duration::from_secs(3);

    enum KsniCommand {
        Update(SystemTraySnapshot),
        Shutdown,
    }

    struct ScryKsniTray {
        snapshot: SystemTraySnapshot,
        icon_pixmap: Vec<ksni::Icon>,
        events_tx: mpsc::Sender<SystemTrayEvent>,
        event_notify: Arc<tokio::sync::Notify>,
        wake: Option<TrayWakeCallback>,
    }

    impl ScryKsniTray {
        fn emit(&self, event: SystemTrayEvent) {
            let _ = self.events_tx.send(event);
            self.event_notify.notify_one();
            if let Some(ref wake) = self.wake {
                wake();
            }
        }
    }

    fn build_ksni_icon(variant: scry_core::AppIconVariant) -> Vec<ksni::Icon> {
        let mut icons = Vec::with_capacity(2);
        for loaded in [
            crate::load_tray_icon_32_rgba(variant),
            crate::load_tray_icon_rgba(variant),
        ]
        .into_iter()
        .flatten()
        {
            let (rgba, width, height) = loaded;
            if let (Ok(width), Ok(height)) = (i32::try_from(width), i32::try_from(height)) {
                icons.push(ksni::Icon {
                    width,
                    height,
                    data: rgba_to_sni_argb32(rgba),
                });
            }
        }
        icons
    }

    impl ksni::Tray for ScryKsniTray {
        fn id(&self) -> String {
            self.snapshot.app_id.clone()
        }

        fn title(&self) -> String {
            self.snapshot.app_name.clone()
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.icon_pixmap.clone()
        }

        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: self.snapshot.tooltip.clone(),
                ..Default::default()
            }
        }

        fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
            self.emit(SystemTrayEvent::ToggleVisibility);
        }

        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::StandardItem;

            vec![
                StandardItem {
                    label: toggle_visibility_menu_label(self.snapshot.is_hidden).to_string(),
                    activate: Box::new(|this: &mut Self, _xdg_token: Option<String>| {
                        this.emit(SystemTrayEvent::ToggleVisibility);
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Open Settings".to_string(),
                    activate: Box::new(|this: &mut Self, _xdg_token: Option<String>| {
                        this.emit(SystemTrayEvent::OpenSettings);
                    }),
                    ..Default::default()
                }
                .into(),
                ksni::MenuItem::Separator,
                StandardItem {
                    label: "Quit".to_string(),
                    activate: Box::new(|this: &mut Self, _xdg_token: Option<String>| {
                        this.emit(SystemTrayEvent::QuitApplication);
                    }),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    pub(super) struct KsniBackend {
        cmd_tx: tokio::sync::mpsc::UnboundedSender<KsniCommand>,
        events_rx: mpsc::Receiver<SystemTrayEvent>,
    }

    impl KsniBackend {
        pub(super) fn try_spawn(
            initial: SystemTraySnapshot,
            event_notify: Arc<tokio::sync::Notify>,
            wake: Option<TrayWakeCallback>,
        ) -> Option<Self> {
            let (events_tx, events_rx) = mpsc::channel();
            let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel::<KsniCommand>();
            let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

            let app_id = initial.app_id.clone();
            let spawn_res = std::thread::Builder::new()
                .name(format!("{app_id}-system-tray"))
                .spawn(move || {
                    let rt = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt,
                        Err(err) => {
                            let _ = ready_tx.send(Err(format!(
                                "failed to build system tray tokio runtime: {err}"
                            )));
                            return;
                        }
                    };

                    rt.block_on(async move {
                        let icon_pixmap = build_ksni_icon(initial.icon_variant);
                        let tray = ScryKsniTray {
                            snapshot: initial,
                            icon_pixmap,
                            events_tx,
                            event_notify,
                            wake,
                        };
                        let handle = match tray.spawn().await {
                            Ok(handle) => {
                                let _ = ready_tx.send(Ok(()));
                                handle
                            }
                            Err(err) => {
                                let _ = ready_tx.send(Err(err.to_string()));
                                return;
                            }
                        };

                        let mut shut_down = false;
                        while let Some(cmd) = cmd_rx.recv().await {
                            match cmd {
                                KsniCommand::Update(next) => {
                                    let next_variant = next.icon_variant;
                                    let _ = handle
                                        .update(move |tray: &mut ScryKsniTray| {
                                            if tray.snapshot.icon_variant != next_variant {
                                                tray.icon_pixmap = build_ksni_icon(next_variant);
                                            }
                                            tray.snapshot = next;
                                        })
                                        .await;
                                }
                                KsniCommand::Shutdown => {
                                    handle.shutdown().await;
                                    shut_down = true;
                                    break;
                                }
                            }
                        }
                        if !shut_down {
                            handle.shutdown().await;
                        }
                    });
                });

            if let Err(err) = spawn_res {
                tracing::warn!(error = %err, "Failed to spawn Linux system tray worker thread");
                return None;
            }

            match ready_rx.recv_timeout(STARTUP_TIMEOUT) {
                Ok(Ok(())) => Some(Self { cmd_tx, events_rx }),
                Ok(Err(err)) => {
                    tracing::warn!(
                        error = %err,
                        "Host Linux StatusNotifierItem system tray unavailable; continuing without tray icon"
                    );
                    None
                }
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "Timed out waiting for Linux StatusNotifierItem system tray registration"
                    );
                    None
                }
            }
        }

        pub(super) fn update(&self, snapshot: SystemTraySnapshot) {
            let _ = self.cmd_tx.send(KsniCommand::Update(snapshot));
        }

        pub(super) fn poll_events(&self) -> Vec<SystemTrayEvent> {
            let mut events = Vec::new();
            while let Ok(event) = self.events_rx.try_recv() {
                events.push(event);
            }
            events
        }
    }

    impl Drop for KsniBackend {
        fn drop(&mut self) {
            let _ = self.cmd_tx.send(KsniCommand::Shutdown);
        }
    }
}

#[cfg(all(feature = "tray", any(target_os = "windows", target_os = "macos")))]
mod desktop_tray_icon {
    use super::*;
    use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent, TrayIconId};

    fn build_tray_icon(variant: scry_core::AppIconVariant) -> Option<Icon> {
        let (rgba, width, height) = crate::load_tray_icon_rgba(variant)?;
        match Icon::from_rgba(rgba.to_vec(), width, height) {
            Ok(icon) => Some(icon),
            Err(err) => {
                tracing::warn!(error = %err, "Failed to construct RGBA system tray icon");
                None
            }
        }
    }

    struct ActiveTrayDispatch {
        tray_id: TrayIconId,
        toggle_id: MenuId,
        settings_id: MenuId,
        quit_id: MenuId,
        events_tx: mpsc::Sender<SystemTrayEvent>,
        event_notify: Arc<tokio::sync::Notify>,
        wake: Option<TrayWakeCallback>,
    }

    static ACTIVE_DISPATCH: std::sync::Mutex<Option<ActiveTrayDispatch>> =
        std::sync::Mutex::new(None);
    static HANDLERS_INSTALLED: std::sync::Once = std::sync::Once::new();

    fn install_global_handlers_once() {
        HANDLERS_INSTALLED.call_once(|| {
            TrayIconEvent::set_event_handler(Some(|ev: TrayIconEvent| {
                let to_notify = if let TrayIconEvent::Click {
                    id,
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = ev
                    && let Ok(guard) = ACTIVE_DISPATCH.lock()
                    && let Some(ref active) = *guard
                    && id == active.tray_id
                {
                    let _ = active.events_tx.send(SystemTrayEvent::ToggleVisibility);
                    Some((Arc::clone(&active.event_notify), active.wake.clone()))
                } else {
                    None
                };
                if let Some((notify, wake)) = to_notify {
                    notify.notify_one();
                    if let Some(wake) = wake {
                        wake();
                    }
                }
            }));
            MenuEvent::set_event_handler(Some(Arc::new(|ev: MenuEvent| {
                let to_notify = if let Ok(guard) = ACTIVE_DISPATCH.lock()
                    && let Some(ref active) = *guard
                {
                    let mapped = if ev.id == active.toggle_id {
                        Some(SystemTrayEvent::ToggleVisibility)
                    } else if ev.id == active.settings_id {
                        Some(SystemTrayEvent::OpenSettings)
                    } else if ev.id == active.quit_id {
                        Some(SystemTrayEvent::QuitApplication)
                    } else {
                        None
                    };
                    mapped.map(|event| {
                        let _ = active.events_tx.send(event);
                        (Arc::clone(&active.event_notify), active.wake.clone())
                    })
                } else {
                    None
                };
                if let Some((notify, wake)) = to_notify {
                    notify.notify_one();
                    if let Some(wake) = wake {
                        wake();
                    }
                }
            })));
        });
    }

    pub(super) struct TrayIconBackend {
        tray_icon: TrayIcon,
        toggle_item: MenuItem,
        tray_id: TrayIconId,
        events_rx: mpsc::Receiver<SystemTrayEvent>,
    }

    impl TrayIconBackend {
        pub(super) fn try_spawn(
            initial: &SystemTraySnapshot,
            event_notify: Arc<tokio::sync::Notify>,
            wake: Option<TrayWakeCallback>,
        ) -> Option<Self> {
            let toggle_id = MenuId::new(format!("{}.tray.toggle", initial.app_id));
            let settings_id = MenuId::new(format!("{}.tray.settings", initial.app_id));
            let quit_id = MenuId::new(format!("{}.tray.quit", initial.app_id));

            let toggle_item = MenuItem::with_id(
                toggle_id.clone(),
                toggle_visibility_menu_label(initial.is_hidden),
                true,
                None,
            );
            let settings_item =
                MenuItem::with_id(settings_id.clone(), "Open Settings", true, None);
            let separator = PredefinedMenuItem::separator();
            let quit_item = MenuItem::with_id(quit_id.clone(), "Quit", true, None);

            let menu = Menu::new();
            if let Err(err) = menu.append_items(&[&toggle_item, &settings_item, &separator, &quit_item])
            {
                tracing::warn!(error = %err, "Failed to populate system tray menu");
                return None;
            }

            let tray_id = TrayIconId::new(initial.app_id.clone());
            let mut builder = TrayIconBuilder::new()
                .with_id(tray_id.clone())
                .with_tooltip(&initial.tooltip)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false);
            if let Some(icon) = build_tray_icon(initial.icon_variant) {
                builder = builder.with_icon(icon);
            }

            let tray_icon = match builder.build() {
                Ok(icon) => icon,
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "Host OS system tray unavailable; continuing without tray icon"
                    );
                    return None;
                }
            };

            let (events_tx, events_rx) = mpsc::channel();
            install_global_handlers_once();
            if let Ok(mut guard) = ACTIVE_DISPATCH.lock() {
                *guard = Some(ActiveTrayDispatch {
                    tray_id: tray_id.clone(),
                    toggle_id,
                    settings_id,
                    quit_id,
                    events_tx,
                    event_notify,
                    wake,
                });
            }

            Some(Self {
                tray_icon,
                toggle_item,
                tray_id,
                events_rx,
            })
        }

        pub(super) fn update(&self, prev: &SystemTraySnapshot, next: &SystemTraySnapshot) {
            if prev.tooltip != next.tooltip
                && let Err(err) = self.tray_icon.set_tooltip(Some(&next.tooltip))
            {
                tracing::warn!(error = %err, "Failed to update system tray tooltip");
            }
            if prev.is_hidden != next.is_hidden {
                self.toggle_item
                    .set_text(toggle_visibility_menu_label(next.is_hidden));
            }
            if prev.icon_variant != next.icon_variant
                && let Some(icon) = build_tray_icon(next.icon_variant)
                && let Err(err) = self.tray_icon.set_icon(Some(icon))
            {
                tracing::warn!(error = %err, "Failed to update system tray icon");
            }
        }

        pub(super) fn poll_events(&self) -> Vec<SystemTrayEvent> {
            let mut events = Vec::new();
            while let Ok(ev) = self.events_rx.try_recv() {
                events.push(ev);
            }
            events
        }
    }

    impl Drop for TrayIconBackend {
        fn drop(&mut self) {
            if let Ok(mut guard) = ACTIVE_DISPATCH.lock()
                && guard.as_ref().is_some_and(|a| a.tray_id == self.tray_id)
            {
                *guard = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot(is_hidden: bool) -> SystemTraySnapshot {
        SystemTraySnapshot {
            app_id: "scry".to_string(),
            app_name: "scry".to_string(),
            tooltip: "scry".to_string(),
            is_hidden,
            icon_variant: scry_core::AppIconVariant::Dark,
        }
    }

    #[test]
    fn sandboxed_try_spawn_always_returns_none() {
        assert!(SystemTrayHandle::try_spawn(true, sample_snapshot(false)).is_none());
        assert!(SystemTrayHandle::try_spawn(true, sample_snapshot(true)).is_none());
    }

    #[test]
    fn rgba_to_sni_argb32_swizzles_pixels_and_ignores_trailing_bytes() {
        let rgba = [
            0x11, 0x22, 0x33, 0xFF, // pixel 0: R=11, G=22, B=33, A=FF
            0xAA, 0xBB, 0xCC, 0x80, // pixel 1: R=AA, G=BB, B=CC, A=80
            0x99, 0x88, // trailing incomplete bytes
        ];
        let argb = rgba_to_sni_argb32(&rgba);
        assert_eq!(
            argb,
            vec![
                0xFF, 0x11, 0x22, 0x33, // pixel 0: A, R, G, B
                0x80, 0xAA, 0xBB, 0xCC, // pixel 1: A, R, G, B
            ]
        );
        assert!(rgba_to_sni_argb32(&[]).is_empty());
    }

    #[test]
    fn toggle_visibility_menu_label_tracks_hidden_state() {
        assert_eq!(toggle_visibility_menu_label(false), "Hide");
        assert_eq!(toggle_visibility_menu_label(true), "Show");
    }

    #[test]
    fn snapshot_equality_distinguishes_all_fields() {
        let base = sample_snapshot(false);
        assert_eq!(base, sample_snapshot(false));

        let mut hidden = base.clone();
        hidden.is_hidden = true;
        assert_ne!(base, hidden);

        let mut tooltip = base.clone();
        tooltip.tooltip = "scry — 3 unread".to_string();
        assert_ne!(base, tooltip);

        let mut light = base.clone();
        light.icon_variant = scry_core::AppIconVariant::Light;
        assert_ne!(base, light);

        let mut chan = base.clone();
        chan.app_id = "scry-chan".to_string();
        assert_ne!(base, chan);
    }

    #[test]
    fn embedded_app_icons_convert_cleanly_to_argb32() {
        for variant in [
            scry_core::AppIconVariant::Dark,
            scry_core::AppIconVariant::Light,
        ] {
            let (rgba, w, h) = crate::load_app_icon_rgba(variant).expect("embedded icon rgba");
            let argb = rgba_to_sni_argb32(rgba);
            assert_eq!(argb.len(), (w as usize) * (h as usize) * 4);
            assert_eq!(argb.len(), rgba.len());

            let (t64, tw64, th64) = crate::load_tray_icon_rgba(variant).expect("tray 64 rgba");
            assert_eq!((tw64, th64), (64, 64));
            assert_eq!(rgba_to_sni_argb32(t64).len(), 64 * 64 * 4);

            let (t32, tw32, th32) = crate::load_tray_icon_32_rgba(variant).expect("tray 32 rgba");
            assert_eq!((tw32, th32), (32, 32));
            assert_eq!(rgba_to_sni_argb32(t32).len(), 32 * 32 * 4);
        }
    }
}
