pub mod message;
pub mod state;
pub mod tasks;
pub mod update;
pub mod view;

pub use crate::gui::components::settings_modal::{
    SettingsMessage, SettingsModal, SettingsModalState, SettingsTab,
};
pub use message::Message;
pub use state::{is_post_visible, is_thread_visible, TabSession};
pub use tasks::{
    download_and_load_clipboard_media, download_and_open_video, download_thread_post_original,
    load_media_clipboard_content,
};

use std::collections::HashMap;
use std::path::PathBuf;
use iced::{Subscription, Task};

use crate::gui::app::tasks::{fetch_archive_threads, fetch_board, fetch_catalog, fetch_container, fetch_thread};
use crate::gui::components::navbar::Navbar;
use crate::gui::components::sidebar::{DropTarget, SidebarMessage};
use crate::gui::video::VideoPlayer;
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind, TabTree};

#[derive(Debug, Clone)]
pub struct TabBlinkState {
    pub tab_id: TabId,
    pub start_time: std::time::Instant,
}

pub struct IcedApp {
    pub tab_tree: TabTree,
    pub settings: AppSettings,
    pub navbar: Navbar,
    pub tab_states: HashMap<TabId, TabSession>,
    pub default_state: TabSession,
    pub sidebar_url_input: String,
    pub is_refreshing: bool,
    pub sidebar_visible: bool,
    pub is_search_open: bool,
    pub video_player: Option<VideoPlayer>,
    pub gif_cache: HashMap<PathBuf, crate::gui::gif::GifAnimation>,
    pub animation_start: std::time::Instant,
    pub dragged_tab: Option<TabId>,
    pub drop_target: Option<DropTarget>,
    pub is_resizing_sidebar: bool,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub active_palette: crate::gui::theme::AppPalette,
    pub settings_modal: SettingsModalState,
    pub compiled_filters: Vec<crate::model::filter::FilterRule>,
    pub compiled_keybinds: crate::model::command::CompiledKeybinds,
    pub window_width: f32,
    pub window_height: f32,
    pub tab_blink: Option<TabBlinkState>,
    pub current_modifiers: iced::keyboard::Modifiers,
    pub last_clipboard_content: Option<iced::clipboard::Content>,
    pub cookie_store: crate::model::cookie_store::CookieStore,
    pub quick_reply_window: crate::gui::components::quick_reply::QuickReplyWindowState,
    pub settings_window_id: Option<iced::window::Id>,
    pub settings_window_width: f32,
    pub settings_window_height: f32,
    pub main_window_id: Option<iced::window::Id>,
}

impl IcedApp {
    pub fn new() -> (Self, Task<Message>) {
        Self::new_with_tree(TabTree::load_or_default())
    }

    pub fn boot_daemon() -> (Self, Task<Message>) {
        let (mut app, initial_task) = Self::new();
        let (main_id, open_task) = iced::window::open(iced::window::Settings {
            size: iced::Size::new(1280.0, 840.0),
            position: iced::window::Position::Centered,
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: "rschan".to_string(),
                override_redirect: false,
            },
            ..Default::default()
        });
        app.main_window_id = Some(main_id);
        (
            app,
            Task::batch(vec![open_task.map(Message::MainWindowOpened), initial_task]),
        )
    }

    pub fn new_with_tree(mut tab_tree: TabTree) -> (Self, Task<Message>) {
        let settings = AppSettings::load_or_default();
        if tab_tree.session_path.is_none() {
            tab_tree.session_path = settings.session_path.clone();
        }
        let cookie_store = crate::model::cookie_store::CookieStore::load_or_default(
            settings.config_path.as_deref(),
        );
        let active_palette = settings.resolve_palette();
        let video_player = VideoPlayer::new().ok();
        let storage_dir = settings.storage_directory.clone();
        let mut settings_modal = SettingsModalState::new(&settings);
        settings_modal.sync_cookies(&cookie_store);
        let compiled_filters = settings.compile_filters();
        let compiled_keybinds = settings.compile_keybinds();

        let has_active_tab = tab_tree.get_active_tab().is_some();
        let initial_task = if let Some(tab) = tab_tree.get_active_tab() {
            let tab_id = tab.id;
            match &tab.kind {
                TabKind::Board { board_code, page, .. } => fetch_board(tab_id, board_code, *page, storage_dir),
                TabKind::Catalog { board_code, .. } => fetch_catalog(tab_id, board_code, storage_dir),
                TabKind::Thread { board_code, thread_no, .. } => fetch_thread(tab_id, board_code, *thread_no, storage_dir),
                TabKind::Container => fetch_container(tab_id, &tab_tree, tab.id, storage_dir),
                TabKind::Archive { board_code } => fetch_archive_threads(tab_id, board_code.clone(), storage_dir),
                _ => Task::none(),
            }
        } else {
            Task::none()
        };

        let mut tab_states = HashMap::new();
        for (&id, node) in &tab_tree.nodes {
            if node.unread_count > 0 || node.unread_you_count > 0 || node.is_dead {
                let state = TabSession {
                    unread_count: node.unread_count,
                    unread_you_count: node.unread_you_count,
                    is_dead: node.is_dead,
                    viewport_width: (1280.0_f32 - 250.0).max(400.0),
                    viewport_height: (840.0_f32 - 80.0).max(300.0),
                    ..Default::default()
                };
                tab_states.insert(id, state);
            }
        }

            let quick_reply_window = crate::gui::components::quick_reply::QuickReplyWindowState {
                width: settings.quick_reply_width.max(320.0),
                height: settings.quick_reply_height.max(240.0),
                ..Default::default()
            };
        let settings_window_width = settings.settings_window_width.max(540.0);
        let settings_window_height = settings.settings_window_height.max(420.0);
        let mut app = Self {
            tab_tree,
            settings,
            navbar: Navbar::new(),
            tab_states,
            default_state: TabSession {
                viewport_width: (1280.0_f32 - 250.0).max(400.0),
                viewport_height: (840.0_f32 - 80.0).max(300.0),
                ..Default::default()
            },
            sidebar_url_input: String::new(),
            is_refreshing: has_active_tab,
            sidebar_visible: true,
            is_search_open: false,
            video_player,
            gif_cache: HashMap::new(),
            animation_start: std::time::Instant::now(),
            dragged_tab: None,
            drop_target: None,
            is_resizing_sidebar: false,
            context_menu_tab: None,
            renaming_tab: None,
            renaming_title: String::new(),
            active_palette,
            settings_modal,
            compiled_filters,
            compiled_keybinds,
            window_width: 1280.0,
            window_height: 840.0,
            tab_blink: None,
            current_modifiers: iced::keyboard::Modifiers::empty(),
            last_clipboard_content: None,
            cookie_store,
            quick_reply_window,
            settings_window_id: None,
            settings_window_width,
            settings_window_height,
            main_window_id: None,
        };
        if let Some(active_id) = app.tab_tree.active_tab_id {
            app.load_you_posts_for_tab(active_id);
        }
        (app, initial_task)
    }

    pub fn window_title(&self, window_id: iced::window::Id) -> String {
        if Some(window_id) == self.settings_window_id {
            return "rschan — Settings".to_string();
        }
        if Some(window_id) == self.quick_reply_window.detached_window_id {
            if let Some(target_id) = self.quick_reply_target_tab_id()
                && let Some(node) = self.tab_tree.nodes.get(&target_id)
            {
                return format!(
                    "rschan — {}",
                    crate::gui::components::quick_reply::QuickReplyPanel::header_title(&node.kind)
                );
            }
            return "rschan — Quick Reply".to_string();
        }
        self.title()
    }

    pub fn theme(&self, _window_id: iced::window::Id) -> iced::Theme {
        if self.settings.theme.eq_ignore_ascii_case("light") {
            iced::Theme::Light
        } else {
            iced::Theme::Dark
        }
    }

    pub fn title(&self) -> String {
        if let Some(tab) = self.tab_tree.get_active_tab() {
            let tab_title = tab.title.trim();
            if tab_title.is_empty() {
                "rschan".to_string()
            } else {
                format!("rschan - {}", tab_title)
            }
        } else {
            "rschan".to_string()
        }
    }

    /// Resolves the archive target directory corresponding to the active view:
    /// - Thread View: `{storage_dir}/{board}/{YYYY-MM}/{thread_no}`
    /// - Board View: `{storage_dir}/{board}`
    /// - Container View (with focused post): `{storage_dir}/{board}/{YYYY-MM}/{thread_no}`
    /// - Fallback: `{storage_dir}`
    pub fn active_target_archive_dir(&self) -> std::path::PathBuf {
        let storage_dir = self.settings.storage_directory.clone();
        let store = crate::model::archive_store::ArchiveStore::new(&storage_dir);
        if let Some(tab) = self.tab_tree.get_active_tab() {
            match &tab.kind {
                TabKind::Thread { board_code, thread_no, .. } => {
                    let op_time = self
                        .tab_tree
                        .active_tab_id
                        .and_then(|id| self.tab_states.get(&id))
                        .and_then(|s| s.thread_data.as_ref())
                        .and_then(|t| t.op().map(|op| op.time))
                        .unwrap_or(1729324800);
                    store.resolve_thread_dir(board_code, op_time, *thread_no)
                }
                TabKind::Board { board_code, .. } => {
                    storage_dir.join(crate::model::archive_store::ArchiveStore::clean_board(board_code))
                }
                TabKind::Container => {
                    if let Some(id) = self.tab_tree.active_tab_id
                        && let Some(state) = self.tab_states.get(&id)
                        && let Some(item) = state.merged_posts.get(state.focused_idx)
                    {
                        store.resolve_thread_dir(&item.board_code, item.post.time, item.thread_no)
                    } else {
                        storage_dir
                    }
                }
                TabKind::Archive { board_code } => {
                    if let Some(b) = board_code {
                        storage_dir.join(crate::model::archive_store::ArchiveStore::clean_board(b))
                    } else {
                        storage_dir
                    }
                }
                _ => storage_dir,
            }
        } else {
            storage_dir
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let window_sub = iced::event::listen_with(|event, status, window_id| match event {
            iced::Event::Window(iced::window::Event::Resized(size)) => {
                Some(Message::WindowResized {
                    window_id: Some(window_id),
                    width: size.width,
                    height: size.height,
                })
            }
            iced::Event::Window(iced::window::Event::Closed) => {
                Some(Message::WindowClosed(window_id))
            }
            iced::Event::Window(iced::window::Event::FileDropped(path)) => {
                Some(Message::FileDropped(path))
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) => {
                let is_input_focused = matches!(status, iced::event::Status::Captured);
                let code = match physical_key {
                    iced::keyboard::key::Physical::Code(c) => c,
                    _ => iced::keyboard::key::Code::F24,
                };
                Some(Message::KeyPressed {
                    key,
                    code,
                    modifiers,
                    is_input_focused,
                })
            }
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) => {
                Some(Message::ModifiersChanged(modifiers))
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(button)) => {
                let is_input_focused = matches!(status, iced::event::Status::Captured);
                if !is_input_focused {
                    match button {
                        iced::mouse::Button::Back => {
                            Some(Message::CommandTriggered(crate::model::command::AppCommand::JumpBackward))
                        }
                        iced::mouse::Button::Forward => {
                            Some(Message::CommandTriggered(crate::model::command::AppCommand::JumpForward))
                        }
                        _ => None,
                    }
                } else {
                    None
                }
            }
            _ => None,
        });

        let mut subs = vec![window_sub];

        if self.dragged_tab.is_some() {
            subs.push(iced::event::listen_with(|event, _status, _window_id| match event {
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                    Some(Message::Sidebar(SidebarMessage::Drop))
                }
                _ => None,
            }));
        }

        if self.is_resizing_sidebar {
            subs.push(iced::event::listen_with(|event, _status, _window_id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::SidebarResized(position.x))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                    Some(Message::SidebarResizeEnded)
                }
                _ => None,
            }));
        }

        if self.quick_reply_window.is_dragging || self.quick_reply_window.is_resizing {
            subs.push(iced::event::listen_with(|event, _status, _window_id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::QuickReply(
                        crate::gui::components::quick_reply::QuickReplyMessage::PointerMoved(
                            position,
                        ),
                    ))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::QuickReply(
                    crate::gui::components::quick_reply::QuickReplyMessage::PointerReleased,
                )),
                _ => None,
            }));
        }

        let has_auto_updating_threads = self.tab_tree.nodes.iter().any(|(&id, node)| {
            !node.is_dead
                && matches!(node.kind, TabKind::Thread { .. })
                && self
                    .tab_states
                    .get(&id)
                    .map(|s| s.is_auto_update_enabled(self.settings.auto_update_threads))
                    .unwrap_or(self.settings.auto_update_threads)
        });
        if has_auto_updating_threads {
            subs.push(
                iced::time::every(std::time::Duration::from_secs(1)).map(|_| Message::AutoUpdateTick),
            );
        }

        // Animate expanded GIFs continuously (~25 FPS) when present in thread or container tabs
        let has_expanded_gifs = self.tab_states.values().any(|state| {
            let has_thread_gif = if let Some(thread) = &state.thread_data {
                thread.posts.iter().any(|p| {
                    state.expanded_media.iter().any(|path| path.last() == Some(&p.no))
                        && p.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false)
                })
            } else {
                false
            };
            let has_merged_gif = state.merged_posts.iter().any(|item| {
                state.expanded_media.iter().any(|path| path.last() == Some(&item.post.no))
                    && item.post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false)
            });
            has_thread_gif || has_merged_gif
        });

        if has_expanded_gifs {
            subs.push(iced::time::every(std::time::Duration::from_millis(40)).map(|_| Message::AnimationTick));
        }

        if crate::model::api::client::has_active_media_downloads() {
            subs.push(iced::time::every(std::time::Duration::from_millis(100)).map(|_| Message::MediaDownloadTick));
        }

        if self
            .tab_states
            .values()
            .any(|s| s.has_pending_frame_request())
        {
            subs.push(iced::window::frames().map(|_| Message::ProcessPendingFrameLifecycle));
        }

        if self.tab_blink.is_some() {
            subs.push(iced::time::every(std::time::Duration::from_millis(50)).map(|_| Message::TabBlinkTick));
        }

        let has_active_captcha_timer = self
            .quick_reply_target_tab_id()
            .and_then(|id| self.tab_states.get(&id))
            .map(|s| s.draft.is_open && s.draft.captcha_challenge.is_some())
            .unwrap_or(false);
        if has_active_captcha_timer {
            subs.push(
                iced::time::every(std::time::Duration::from_secs(1))
                    .map(|_| Message::AnimationTick),
            );
        }

        Subscription::batch(subs)
    }
}

/// Converts an `iced::keyboard` key event into the `iced`-free [`crate::model::command::KeyPressInput`] domain struct.
pub fn key_press_input_from_iced(
    key: &iced::keyboard::Key,
    code: &iced::keyboard::key::Code,
    modifiers: &iced::keyboard::Modifiers,
) -> crate::model::command::KeyPressInput {
    use crate::model::command::{DomainKey, DomainKeyCode, DomainNamedKey, KeyPressInput};
    use iced::keyboard::key::{Code, Named};
    use iced::keyboard::Key;

    let domain_key = match key {
        Key::Character(s) => DomainKey::Character(s.to_string()),
        Key::Named(named) => DomainKey::Named(match named {
            Named::Tab => DomainNamedKey::Tab,
            Named::Escape => DomainNamedKey::Escape,
            Named::Enter => DomainNamedKey::Enter,
            Named::Space => DomainNamedKey::Space,
            Named::Backspace => DomainNamedKey::Backspace,
            Named::Delete => DomainNamedKey::Delete,
            Named::ArrowUp => DomainNamedKey::ArrowUp,
            Named::ArrowDown => DomainNamedKey::ArrowDown,
            Named::ArrowLeft => DomainNamedKey::ArrowLeft,
            Named::ArrowRight => DomainNamedKey::ArrowRight,
            Named::PageUp => DomainNamedKey::PageUp,
            Named::PageDown => DomainNamedKey::PageDown,
            Named::Home => DomainNamedKey::Home,
            Named::End => DomainNamedKey::End,
            Named::F2 => DomainNamedKey::F2,
            _ => DomainNamedKey::Other,
        }),
        Key::Unidentified => DomainKey::Unidentified,
    };

    let domain_code = match code {
        Code::KeyA => DomainKeyCode::KeyA,
        Code::KeyB => DomainKeyCode::KeyB,
        Code::KeyC => DomainKeyCode::KeyC,
        Code::KeyD => DomainKeyCode::KeyD,
        Code::KeyE => DomainKeyCode::KeyE,
        Code::KeyF => DomainKeyCode::KeyF,
        Code::KeyG => DomainKeyCode::KeyG,
        Code::KeyH => DomainKeyCode::KeyH,
        Code::KeyI => DomainKeyCode::KeyI,
        Code::KeyJ => DomainKeyCode::KeyJ,
        Code::KeyK => DomainKeyCode::KeyK,
        Code::KeyL => DomainKeyCode::KeyL,
        Code::KeyM => DomainKeyCode::KeyM,
        Code::KeyN => DomainKeyCode::KeyN,
        Code::KeyO => DomainKeyCode::KeyO,
        Code::KeyP => DomainKeyCode::KeyP,
        Code::KeyQ => DomainKeyCode::KeyQ,
        Code::KeyR => DomainKeyCode::KeyR,
        Code::KeyS => DomainKeyCode::KeyS,
        Code::KeyT => DomainKeyCode::KeyT,
        Code::KeyU => DomainKeyCode::KeyU,
        Code::KeyV => DomainKeyCode::KeyV,
        Code::KeyW => DomainKeyCode::KeyW,
        Code::KeyX => DomainKeyCode::KeyX,
        Code::KeyY => DomainKeyCode::KeyY,
        Code::KeyZ => DomainKeyCode::KeyZ,
        Code::Digit0 => DomainKeyCode::Digit0,
        Code::Digit1 => DomainKeyCode::Digit1,
        Code::Digit2 => DomainKeyCode::Digit2,
        Code::Digit3 => DomainKeyCode::Digit3,
        Code::Digit4 => DomainKeyCode::Digit4,
        Code::Digit5 => DomainKeyCode::Digit5,
        Code::Digit6 => DomainKeyCode::Digit6,
        Code::Digit7 => DomainKeyCode::Digit7,
        Code::Digit8 => DomainKeyCode::Digit8,
        Code::Digit9 => DomainKeyCode::Digit9,
        Code::Numpad0 => DomainKeyCode::Numpad0,
        Code::Numpad1 => DomainKeyCode::Numpad1,
        Code::Numpad2 => DomainKeyCode::Numpad2,
        Code::Numpad3 => DomainKeyCode::Numpad3,
        Code::Numpad4 => DomainKeyCode::Numpad4,
        Code::Numpad5 => DomainKeyCode::Numpad5,
        Code::Numpad6 => DomainKeyCode::Numpad6,
        Code::Numpad7 => DomainKeyCode::Numpad7,
        Code::Numpad8 => DomainKeyCode::Numpad8,
        Code::Numpad9 => DomainKeyCode::Numpad9,
        Code::NumpadAdd => DomainKeyCode::NumpadAdd,
        Code::NumpadSubtract => DomainKeyCode::NumpadSubtract,
        Code::Equal => DomainKeyCode::Equal,
        Code::Minus => DomainKeyCode::Minus,
        Code::BracketLeft => DomainKeyCode::BracketLeft,
        Code::BracketRight => DomainKeyCode::BracketRight,
        Code::Slash => DomainKeyCode::Slash,
        Code::Comma => DomainKeyCode::Comma,
        Code::Tab => DomainKeyCode::Tab,
        Code::Escape => DomainKeyCode::Escape,
        Code::Enter => DomainKeyCode::Enter,
        Code::Space => DomainKeyCode::Space,
        Code::Backspace => DomainKeyCode::Backspace,
        Code::Delete => DomainKeyCode::Delete,
        Code::ArrowUp => DomainKeyCode::ArrowUp,
        Code::ArrowDown => DomainKeyCode::ArrowDown,
        Code::ArrowLeft => DomainKeyCode::ArrowLeft,
        Code::ArrowRight => DomainKeyCode::ArrowRight,
        Code::PageUp => DomainKeyCode::PageUp,
        Code::PageDown => DomainKeyCode::PageDown,
        Code::F2 => DomainKeyCode::F2,
        _ => DomainKeyCode::Other,
    };

    KeyPressInput {
        key: domain_key,
        code: domain_code,
        ctrl: modifiers.control(),
        shift: modifiers.shift(),
        alt: modifiers.alt(),
        command: modifiers.command(),
    }
}

impl Drop for IcedApp {
    fn drop(&mut self) {
        if crate::model::settings::is_test_env()
            && std::env::var("RSCHAN_ALLOW_REAL_CONFIG_IN_TEST").is_err()
        {
            let root = crate::model::settings::test_temp_root();
            let remove_under_root = |path: &std::path::Path| {
                if path.starts_with(&root) && path != root {
                    if let Some(parent) = path.parent()
                        && parent != root
                        && parent.starts_with(&root)
                    {
                        let _ = std::fs::remove_dir_all(parent);
                    } else if path.is_dir() {
                        let _ = std::fs::remove_dir_all(path);
                    } else {
                        let _ = std::fs::remove_file(path);
                    }
                }
            };
            remove_under_root(&self.settings.storage_directory);
            if let Some(cfg) = &self.settings.config_path {
                remove_under_root(cfg);
            }
            if let Some(sess) = &self.settings.session_path {
                remove_under_root(sess);
            }
            if let Some(cookie) = &self.cookie_store.cookie_path {
                remove_under_root(cookie);
            }
            crate::model::settings::cleanup_test_temp_root();
        }
    }
}
