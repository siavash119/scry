//! ICCCM `WM_CLASS` (`instance`, `class`) helper for X11 multi-viewport windows in `bough-egui`.
//!
//! `egui-winit` `0.37` forwards [`egui::ViewportBuilder::with_app_id`] on Wayland, but does not
//! populate `WindowAttributesExtX11::with_name` on X11. When running natively on X11, this module
//! sets `WM_CLASS(STRING) = "<instance>", "<class>"` on both the root window and newly created
//! unmapped child viewports (`SettingsWindow`, detached `DockablePanel`s, and secondary browser
//! windows) strictly before `XMapWindow` runs so tiling/floating window managers match
//! `[class="rschan" instance="settings"]` and `[class="rschan" instance="post"]` rules on map.

use std::collections::HashSet;

/// Encodes ICCCM `WM_CLASS` payload bytes (`"<instance>\0<class>\0"`).
///
/// Embedded NUL bytes are stripped from both components so the resulting property always contains
/// exactly two NUL-terminated strings (`res_name` followed by `res_class`).
pub fn format_wm_class_bytes(instance: &str, class: &str) -> Vec<u8> {
    let clean_instance: String = instance.chars().filter(|&c| c != '\0').collect();
    let clean_class: String = class.chars().filter(|&c| c != '\0').collect();
    let mut out = Vec::with_capacity(clean_instance.len() + clean_class.len() + 2);
    out.extend_from_slice(clean_instance.as_bytes());
    out.push(0);
    out.extend_from_slice(clean_class.as_bytes());
    out.push(0);
    out
}

#[cfg(target_os = "linux")]
struct X11Session {
    conn: x11rb::rust_connection::RustConnection,
    root: u32,
    net_wm_pid_atom: u32,
    pid: u32,
}

#[cfg(target_os = "linux")]
impl X11Session {
    fn connect_for_window(window_xid: Option<u32>) -> Option<Self> {
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xproto::ConnectionExt as _;

        let (conn, screen_num) = x11rb::connect(None).ok()?;
        let fallback_root = conn.setup().roots.get(screen_num).map(|s| s.root)?;
        let root = window_xid
            .and_then(|xid| conn.query_tree(xid).ok()?.reply().ok().map(|r| r.root))
            .unwrap_or(fallback_root);
        let net_wm_pid_atom = conn
            .intern_atom(false, b"_NET_WM_PID")
            .ok()?
            .reply()
            .ok()?
            .atom;
        Some(Self {
            conn,
            root,
            net_wm_pid_atom,
            pid: std::process::id(),
        })
    }

    fn set_wm_class_and_sync(&self, window: u32, instance: &str, class: &str) -> bool {
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
        use x11rb::wrapper::ConnectionExt as _;

        let bytes = format_wm_class_bytes(instance, class);
        let Ok(data_len) = u32::try_from(bytes.len()) else {
            return false;
        };
        if self
            .conn
            .change_property(
                PropMode::REPLACE,
                window,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                8,
                data_len,
                &bytes,
            )
            .is_err()
        {
            return false;
        }
        self.conn.sync().is_ok()
    }

    fn root_children(&self) -> Option<HashSet<u32>> {
        use x11rb::protocol::xproto::ConnectionExt as _;

        let reply = self.conn.query_tree(self.root).ok()?.reply().ok()?;
        Some(reply.children.into_iter().collect())
    }

    fn window_matches_pid(&self, window: u32, expected_pid: u32) -> bool {
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

        let Ok(cookie) = self.conn.get_property(
            false,
            window,
            self.net_wm_pid_atom,
            AtomEnum::CARDINAL,
            0,
            1,
        ) else {
            return false;
        };
        let Ok(reply) = cookie.reply() else {
            return false;
        };
        reply
            .value32()
            .and_then(|mut vals| vals.next())
            .is_some_and(|pid| pid == expected_pid)
    }

    fn window_has_wm_class(&self, window: u32) -> bool {
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

        let Ok(cookie) =
            self.conn
                .get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64)
        else {
            return false;
        };
        let Ok(reply) = cookie.reply() else {
            return false;
        };
        !reply.value.is_empty()
    }
}

/// Applies ICCCM `WM_CLASS` (`instance`, `class`) onto X11 windows created by `eframe` / `winit`.
///
/// Inactive (strict no-op) on Wayland, non-Linux targets, and headless tests.
#[derive(Default)]
pub struct X11WmClassApplier {
    #[cfg(target_os = "linux")]
    session: Option<X11Session>,
}

impl X11WmClassApplier {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` only when the active `eframe` session owns a native X11 window.
    pub fn is_active_x11(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.session.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }

    /// Inspects the root `eframe` window handle at startup; if it is an X11 (`Xlib`/`Xcb`) window,
    /// opens a dedicated `x11rb` connection and sets `WM_CLASS = "<instance>\0<class>\0"` before
    /// `eframe` maps the root window.
    pub fn init_from_creation_context(
        &mut self,
        cc: &eframe::CreationContext<'_>,
        instance: &str,
        class: &str,
    ) {
        #[cfg(target_os = "linux")]
        {
            use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};

            let xid = match cc.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Xlib(h)) => u32::try_from(h.window).ok(),
                Ok(RawWindowHandle::Xcb(h)) => Some(h.window.get()),
                _ => None,
            };
            let Some(root_win_xid) = xid else {
                // Running on Wayland or headless: leave `self.session = None` so XWayland is untouched.
                return;
            };
            if let Some(session) = X11Session::connect_for_window(Some(root_win_xid)) {
                let _ = session.set_wm_class_and_sync(root_win_xid, instance, class);
                self.session = Some(session);
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (cc, instance, class);
        }
    }

    /// Snapshots direct children of the X11 root window right before creating a new unmapped child
    /// viewport (`is_initial && !embed_viewports`). Returns `None` on Wayland, non-Linux, or
    /// subsequent frames.
    pub fn snapshot_before_child_viewport(
        &self,
        is_initial: bool,
        embed_viewports: bool,
    ) -> Option<HashSet<u32>> {
        if !is_initial || embed_viewports {
            return None;
        }
        #[cfg(target_os = "linux")]
        {
            self.session.as_ref()?.root_children()
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }

    /// Locates any new unmapped top-level X11 window belonging to this process created since
    /// `before` and writes `WM_CLASS = "<instance>\0<class>\0"` synchronously before mapping.
    pub fn apply_to_new_child_viewport(
        &self,
        before: &HashSet<u32>,
        instance: &str,
        class: &str,
    ) -> usize {
        #[cfg(target_os = "linux")]
        {
            let Some(ref session) = self.session else {
                return 0;
            };
            self.apply_with_expected_pid(before, session.pid, instance, class)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (before, instance, class);
            0
        }
    }

    #[cfg(target_os = "linux")]
    fn apply_with_expected_pid(
        &self,
        before: &HashSet<u32>,
        expected_pid: u32,
        instance: &str,
        class: &str,
    ) -> usize {
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
        use x11rb::wrapper::ConnectionExt as _;

        let Some(ref session) = self.session else {
            return 0;
        };
        let Some(after) = session.root_children() else {
            return 0;
        };
        let bytes = format_wm_class_bytes(instance, class);
        let Ok(data_len) = u32::try_from(bytes.len()) else {
            return 0;
        };

        let mut updated = 0usize;
        for xid in after {
            if before.contains(&xid) {
                continue;
            }
            if session.window_matches_pid(xid, expected_pid)
                && session.window_has_wm_class(xid)
                && session
                    .conn
                    .change_property(
                        PropMode::REPLACE,
                        xid,
                        AtomEnum::WM_CLASS,
                        AtomEnum::STRING,
                        8,
                        data_len,
                        &bytes,
                    )
                    .is_ok()
            {
                updated += 1;
            }
        }
        if updated > 0 {
            let _ = session.conn.sync();
        }
        updated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_wm_class_bytes_follows_icccm_instance_then_class() {
        assert_eq!(
            format_wm_class_bytes("settings", "rschan"),
            b"settings\0rschan\0"
        );
        assert_eq!(format_wm_class_bytes("post", "rschan"), b"post\0rschan\0");
        assert_eq!(
            format_wm_class_bytes("rschan", "rschan"),
            b"rschan\0rschan\0"
        );
        assert_eq!(
            format_wm_class_bytes("po\0st", "rs\0chan"),
            b"post\0rschan\0"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_x11_wm_class_applier_sets_settings_and_post_instances_before_map() {
        use x11rb::COPY_DEPTH_FROM_PARENT;
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xproto::{
            AtomEnum, ConnectionExt as _, CreateWindowAux, PropMode, WindowClass,
        };
        use x11rb::wrapper::ConnectionExt as _;

        let Some(session) = X11Session::connect_for_window(None) else {
            // Headless environment without an X11 server (`DISPLAY` unset/unreachable).
            return;
        };
        let root = session.root;
        let pid = session.pid;
        let applier = X11WmClassApplier {
            session: Some(session),
        };

        let (test_conn, _) = x11rb::connect(None).expect("secondary X11 test client must connect");
        let pid_atom = test_conn
            .intern_atom(false, b"_NET_WM_PID")
            .expect("intern _NET_WM_PID")
            .reply()
            .expect("reply _NET_WM_PID")
            .atom;

        for (expected_instance, expected_class) in [("settings", "rschan"), ("post", "rschan")] {
            let before = applier
                .snapshot_before_child_viewport(true, false)
                .expect("X11 root children snapshot must succeed");

            let win_id = test_conn.generate_id().expect("generate XID");
            test_conn
                .create_window(
                    COPY_DEPTH_FROM_PARENT,
                    win_id,
                    root,
                    0,
                    0,
                    16,
                    16,
                    0,
                    WindowClass::INPUT_OUTPUT,
                    0,
                    &CreateWindowAux::new(),
                )
                .expect("create unmapped test X11 window");
            test_conn
                .change_property8(
                    PropMode::REPLACE,
                    win_id,
                    AtomEnum::WM_CLASS,
                    AtomEnum::STRING,
                    b"rschan\0rschan\0",
                )
                .expect("set default winit WM_CLASS");
            test_conn
                .change_property32(
                    PropMode::REPLACE,
                    win_id,
                    pid_atom,
                    AtomEnum::CARDINAL,
                    &[pid],
                )
                .expect("set _NET_WM_PID");
            test_conn.sync().expect("sync unmapped window creation");

            let updated =
                applier.apply_to_new_child_viewport(&before, expected_instance, expected_class);
            assert_eq!(
                updated, 1,
                "applier must update exactly the newly created unmapped child window for ({expected_instance}, {expected_class})"
            );

            let prop = test_conn
                .get_property(false, win_id, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 128)
                .expect("query WM_CLASS")
                .reply()
                .expect("WM_CLASS reply");
            assert_eq!(
                prop.value,
                format_wm_class_bytes(expected_instance, expected_class),
                "X11 WM_CLASS must equal '<instance>\\0<class>\\0' before mapping"
            );

            test_conn
                .destroy_window(win_id)
                .expect("destroy unmapped test window");
            test_conn.sync().expect("sync destroy");
        }
    }
}
