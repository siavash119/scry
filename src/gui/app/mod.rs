pub mod message;
pub mod state;
pub mod tasks;
pub mod update;
pub mod view;

pub use message::Message;
pub use state::{is_post_visible, is_thread_visible, TabViewState};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Storage,
    Theme,
    Keybinds,
    Filters,
}

#[derive(Debug, Clone)]
pub struct TabBlinkState {
    pub tab_id: TabId,
    pub start_time: std::time::Instant,
}

pub struct IcedApp {
    pub tab_tree: TabTree,
    pub settings: AppSettings,
    pub navbar: Navbar,
    pub tab_states: HashMap<TabId, TabViewState>,
    pub default_state: TabViewState,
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
    pub is_settings_open: bool,
    pub settings_active_tab: SettingsTab,
    pub settings_active_filter_category: String,
    pub settings_storage_input: String,
    pub settings_config_input: String,
    pub settings_session_input: String,
    pub settings_status_message: Option<String>,
    pub settings_keybind_inputs: HashMap<String, String>,
    pub settings_filter_inputs: HashMap<String, iced::widget::text_editor::Content>,
    pub default_editor_content: iced::widget::text_editor::Content,
    pub compiled_filters: Vec<crate::model::filter::FilterRule>,
    pub window_width: f32,
    pub window_height: f32,
    pub tab_blink: Option<TabBlinkState>,
    pub current_modifiers: iced::keyboard::Modifiers,
    pub last_clipboard_content: Option<iced::clipboard::Content>,
}

impl IcedApp {
    pub fn new() -> (Self, Task<Message>) {
        Self::new_with_tree(TabTree::load_or_default())
    }

    pub fn new_with_tree(mut tab_tree: TabTree) -> (Self, Task<Message>) {
        let settings = AppSettings::load_or_default();
        if tab_tree.session_path.is_none() {
            tab_tree.session_path = settings.session_path.clone();
        }
        let active_palette = settings.resolve_palette();
        let video_player = VideoPlayer::new().ok();
        let storage_dir = settings.storage_directory.clone();
        let initial_storage_input = storage_dir.to_string_lossy().to_string();
        let initial_config_input = settings.config_path.as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| AppSettings::settings_file_path().to_string_lossy().to_string());
        let initial_session_input = settings.session_path.as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| TabTree::session_file_path().to_string_lossy().to_string());
        let compiled_filters = settings.compile_filters();
        let mut settings_filter_inputs = HashMap::new();
        for (cat, text) in &settings.post_filters {
            settings_filter_inputs.insert(cat.clone(), iced::widget::text_editor::Content::with_text(text));
        }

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
            if node.unread_count > 0 || node.is_dead {
                let state = TabViewState {
                    unread_count: node.unread_count,
                    is_dead: node.is_dead,
                    viewport_width: (1280.0_f32 - 250.0).max(400.0),
                    viewport_height: (840.0_f32 - 80.0).max(300.0),
                    ..Default::default()
                };
                tab_states.insert(id, state);
            }
        }

        (
            Self {
                tab_tree,
                settings,
                navbar: Navbar::new(),
                tab_states,
                default_state: TabViewState {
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
                is_settings_open: false,
                settings_active_tab: SettingsTab::General,
                settings_active_filter_category: "comment".to_string(),
                settings_storage_input: initial_storage_input,
                settings_config_input: initial_config_input,
                settings_session_input: initial_session_input,
                settings_status_message: None,
                settings_keybind_inputs: HashMap::new(),
                settings_filter_inputs,
                default_editor_content: iced::widget::text_editor::Content::new(),
                compiled_filters,
                window_width: 1280.0,
                window_height: 840.0,
                tab_blink: None,
                current_modifiers: iced::keyboard::Modifiers::empty(),
                last_clipboard_content: None,
            },
            initial_task,
        )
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
    /// - Thread View: `{storage_dir}/{board}/{thread_no}`
    /// - Board View: `{storage_dir}/{board}`
    /// - Container View (with focused post): `{storage_dir}/{board}/{thread_no}`
    /// - Fallback: `{storage_dir}`
    pub fn active_target_archive_dir(&self) -> std::path::PathBuf {
        let storage_dir = self.settings.storage_directory.clone();
        if let Some(tab) = self.tab_tree.get_active_tab() {
            match &tab.kind {
                TabKind::Thread { board_code, thread_no, .. } => {
                    let clean_board = board_code.trim_matches('/').to_lowercase();
                    crate::model::api::client::find_thread_archive_dir(&storage_dir, &clean_board, *thread_no)
                        .unwrap_or_else(|| storage_dir.join(clean_board).join(thread_no.to_string()))
                }
                TabKind::Board { board_code, .. } => {
                    let clean_board = board_code.trim_matches('/').to_lowercase();
                    storage_dir.join(clean_board)
                }
                TabKind::Container => {
                    if let Some(id) = self.tab_tree.active_tab_id
                        && let Some(state) = self.tab_states.get(&id)
                        && let Some(item) = state.merged_posts.get(state.focused_idx) {
                            let clean_board = item.board_code.trim_matches('/').to_lowercase();
                            crate::model::api::client::find_thread_archive_dir(&storage_dir, &clean_board, item.thread_no)
                                .unwrap_or_else(|| storage_dir.join(clean_board).join(item.thread_no.to_string()))
                        } else {
                            storage_dir
                        }
                }
                TabKind::Archive { board_code } => {
                    if let Some(b) = board_code {
                        let clean_board = b.trim_matches('/').to_lowercase();
                        storage_dir.join(clean_board)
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
        let window_sub = iced::event::listen_with(|event, status, _window_id| match event {
            iced::Event::Window(iced::window::Event::Resized(size)) => {
                Some(Message::WindowResized {
                    width: size.width,
                    height: size.height,
                })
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

        if self.settings.auto_update_threads {
            subs.push(iced::time::every(std::time::Duration::from_secs(30)).map(|_| Message::AutoUpdateTick));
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

        let has_pending_scroll = self.tab_states.values().any(|s| s.pending_scroll_target.is_some());
        let has_pending_media_check = self.tab_states.values().any(|s| s.pending_media_check_path.is_some());
        if has_pending_scroll || has_pending_media_check {
            subs.push(iced::window::frames().map(|_| Message::ProcessPendingFrameLifecycle));
        }

        if self.tab_blink.is_some() {
            subs.push(iced::time::every(std::time::Duration::from_millis(50)).map(|_| Message::TabBlinkTick));
        }

        Subscription::batch(subs)
    }
}
