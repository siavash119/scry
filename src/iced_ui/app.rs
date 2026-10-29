use std::collections::HashMap;
use std::path::PathBuf;
use iced::widget::operation::{focus, scroll_by, scroll_to, snap_to, AbsoluteOffset, RelativeOffset};
use iced::widget::{button, column, container, mouse_area, row, scrollable, stack, text, text_input, Space, Id};
use iced::{Element, Length, Subscription, Task};
use crate::iced_ui::components::board_view::{thread_card_id, BoardMessage, BOARD_SCROLLABLE_ID};
use crate::iced_ui::components::container_merged_view::{
    container_post_card_id, ContainerMessage, MergedPostItem, CONTAINER_SCROLLABLE_ID,
};
use crate::iced_ui::components::search_bar::{SearchBarMessage, BOTTOM_SEARCH_INPUT_ID};
use crate::iced_ui::components::content::ContentArea;
use crate::iced_ui::components::navbar::Navbar;
use crate::iced_ui::components::sidebar::{
    DropPosition, DropTarget, Sidebar, SidebarMessage, SIDEBAR_URL_INPUT_ID, TAB_RENAME_INPUT_ID,
};
use crate::iced_ui::components::thread_view::{post_card_id, post_path_card_id, ThreadMessage, ThreadViewMode, THREAD_SCROLLABLE_ID};
use crate::iced_ui::operation::{find_bounds, WidgetPlacement};
use crate::iced_ui::video::VideoPlayer;
use crate::model::api::client::{list_archived_threads, load_cached_file, load_thread_archive, ChanClient};
use crate::model::api::endpoint::{parse_target_url, ChanSite, ParsedTarget};
use crate::model::api::index::IndexPage;
use crate::model::api::post::QuoteTarget;
use crate::model::api::{parse_index_page, parse_thread, Thread};
use crate::model::command::{parse_key_command_with_config, AppCommand};
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind, TabTree};

/// Preserved viewing state for an individual tab.
#[derive(Debug, Clone)]
pub struct TabViewState {
    pub thread_data: Option<Thread>,
    pub board_data: Option<IndexPage>,
    pub merged_posts: Vec<MergedPostItem>,
    pub search_filter: String,
    pub view_mode: ThreadViewMode,
    pub expanded_media: Vec<Vec<u64>>,
    pub nested_quotes: Vec<(Vec<u64>, u64)>,
    pub comment_contents: HashMap<Vec<u64>, iced::widget::text_editor::Content>,
    pub pending_target_post: Option<u64>,
    pub focused_idx: usize,
    pub unread_count: usize,
    pub scroll_y: f32,
    pub viewport_y: f32,
    pub viewport_height: f32,
    pub viewport_width: f32,
    pub content_height: f32,
    pub in_page_search_query: String,
    pub in_page_search_highlight: bool,
}

impl Default for TabViewState {
    fn default() -> Self {
        Self {
            thread_data: None,
            board_data: None,
            merged_posts: Vec::new(),
            search_filter: String::new(),
            view_mode: ThreadViewMode::All,
            expanded_media: Vec::new(),
            nested_quotes: Vec::new(),
            comment_contents: HashMap::new(),
            pending_target_post: None,
            focused_idx: 0,
            unread_count: 0,
            scroll_y: 0.0,
            viewport_y: 48.0,
            viewport_height: 700.0,
            viewport_width: 900.0,
            content_height: 1000.0,
            in_page_search_query: String::new(),
            in_page_search_highlight: false,
        }
    }
}

impl TabViewState {
    pub fn ensure_comment_contents(&mut self) {
        if let Some(thread) = &self.thread_data {
            for post in &thread.posts {
                if let Some(clean) = post.clean_com() {
                    self.comment_contents
                        .entry(vec![post.no])
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                }
            }
            for (parent_path, quoted_no) in &self.nested_quotes {
                let mut child_path = parent_path.clone();
                child_path.push(*quoted_no);
                if let Some(post) = thread.find_post(*quoted_no)
                    && let Some(clean) = post.clean_com() {
                        self.comment_contents
                            .entry(child_path)
                            .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                    }
            }
        }
        if let Some(index) = &self.board_data {
            for thread in &index.threads {
                if let Some(op) = thread.op()
                    && let Some(clean) = op.clean_com() {
                        self.comment_contents
                            .entry(vec![op.no])
                            .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                    }
                for reply in thread.replies() {
                    if let Some(clean) = reply.clean_com() {
                        self.comment_contents
                            .entry(vec![reply.no])
                            .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                    }
                }
            }
        }
        for item in &self.merged_posts {
            if let Some(clean) = item.post.clean_com() {
                self.comment_contents
                    .entry(vec![item.post.no])
                    .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
            }
        }
    }

    pub fn compile_in_page_search(&self) -> Option<regex::Regex> {
        let q = self.in_page_search_query.trim();
        if q.is_empty() {
            return None;
        }
        regex::RegexBuilder::new(q)
            .case_insensitive(true)
            .build()
            .or_else(|_| {
                regex::RegexBuilder::new(&regex::escape(q))
                    .case_insensitive(true)
                    .build()
            })
            .ok()
    }

    pub fn matching_visible_post_indices(&self) -> Vec<usize> {
        let re = match self.compile_in_page_search() {
            Some(r) => r,
            None => return Vec::new(),
        };

        if let Some(thread) = &self.thread_data {
            (0..thread.posts.len())
                .filter(|&i| {
                    let p = &thread.posts[i];
                    is_post_visible(p, self.view_mode, &self.search_filter)
                        && (re.is_match(&p.clean_com().unwrap_or_default())
                            || re.is_match(&p.clean_sub().unwrap_or_default())
                            || re.is_match(&p.clean_name())
                            || re.is_match(&p.no.to_string()))
                })
                .collect()
        } else if let Some(index) = &self.board_data {
            (0..index.threads.len())
                .filter(|&i| {
                    let thread = &index.threads[i];
                    if !is_thread_visible(thread, &self.search_filter) {
                        return false;
                    }
                    if let Some(op) = thread.op()
                        && (re.is_match(&op.clean_com().unwrap_or_default())
                            || re.is_match(&op.clean_sub().unwrap_or_default())
                            || re.is_match(&op.clean_name())
                            || re.is_match(&op.no.to_string()))
                        {
                            return true;
                        }
                    thread.replies().iter().any(|r| {
                        re.is_match(&r.clean_com().unwrap_or_default())
                            || re.is_match(&r.clean_sub().unwrap_or_default())
                            || re.is_match(&r.clean_name())
                            || re.is_match(&r.no.to_string())
                    })
                })
                .collect()
        } else if !self.merged_posts.is_empty() {
            let q_filter = self.search_filter.trim().to_lowercase();
            (0..self.merged_posts.len())
                .filter(|&i| {
                    let p = &self.merged_posts[i].post;
                    let matches_filter = if q_filter.is_empty() {
                        true
                    } else {
                        p.clean_sub().unwrap_or_default().to_lowercase().contains(&q_filter)
                            || p.clean_com().unwrap_or_default().to_lowercase().contains(&q_filter)
                            || p.clean_name().to_lowercase().contains(&q_filter)
                            || p.no.to_string().contains(&q_filter)
                    };
                    matches_filter
                        && (re.is_match(&p.clean_com().unwrap_or_default())
                            || re.is_match(&p.clean_sub().unwrap_or_default())
                            || re.is_match(&p.clean_name())
                            || re.is_match(&p.no.to_string()))
                })
                .collect()
        } else {
            Vec::new()
        }
    }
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
    pub gif_cache: HashMap<PathBuf, crate::iced_ui::gif::GifAnimation>,
    pub animation_start: std::time::Instant,
    pub dragged_tab: Option<TabId>,
    pub drop_target: Option<DropTarget>,
    pub is_resizing_sidebar: bool,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub active_palette: crate::iced_ui::theme::AppPalette,
    pub is_settings_open: bool,
    pub settings_storage_input: String,
    pub settings_status_message: Option<String>,
    pub settings_keybind_inputs: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    TabSelected(TabId),
    NavigateBack,
    NavigateForward,
    RefreshCurrentTab,
    AutoUpdateTick,
    AnimationTick,
    MediaDownloadTick,
    OpenSettings,
    CloseSettings,
    ThemeSelected(String),
    CustomColorInputChanged { field: String, value: String },
    ResetCustomColors(String),
    SettingsStorageInputChanged(String),
    SaveStorageDirectory,
    ResetStorageDirectoryToDefault,
    OpenStorageDirectoryInFileManager,
    ToggleSettingsAutoArchive,
    ToggleSettingsAutoUpdate,
    IncreaseFontSize,
    DecreaseFontSize,
    ResetFontSize,
    ResetKeybindsToDefault,
    UpdateActionKeybinds { action: String, keys_str: String },
    SidebarResizeStarted,
    SidebarResized(f32),
    SidebarResizeEnded,
    SidebarResizeReset,
    GifLoaded {
        path: PathBuf,
        animation: Result<crate::iced_ui::gif::GifAnimation, String>,
    },
    PostBoundsResolved {
        placement: Option<WidgetPlacement>,
        is_nav_down: bool,
        scroller_id: Id,
    },
    CheckMediaExpandedBounds(Vec<u64>),
    MediaExpandedBoundsResolved(Option<WidgetPlacement>),
    ScrollSelectedToTopResolved {
        placement: Option<WidgetPlacement>,
        scroller_id: Id,
    },
    ScrollSelectedToBottomResolved {
        placement: Option<WidgetPlacement>,
        scroller_id: Id,
    },
    ThreadAutoUpdated {
        tab_id: TabId,
        board_code: String,
        thread_no: u64,
        result: Result<Thread, String>,
    },
    KeyPressed {
        key: iced::keyboard::Key,
        code: iced::keyboard::key::Code,
        modifiers: iced::keyboard::Modifiers,
        is_input_focused: bool,
    },
    CommandTriggered(AppCommand),
    Sidebar(SidebarMessage),
    Board(BoardMessage),
    Thread(ThreadMessage),
    Container(ContainerMessage),
    SearchBar(SearchBarMessage),
    BoardLoaded {
        tab_id: TabId,
        result: Result<IndexPage, String>,
    },
    ThreadLoaded {
        tab_id: TabId,
        result: Result<Thread, String>,
    },
    MergedLoaded {
        tab_id: TabId,
        result: Result<Vec<MergedPostItem>, String>,
    },
    OriginalMediaDownloaded {
        tab_id: TabId,
        post_no: u64,
        result: Result<PathBuf, String>,
    },
}

pub async fn download_thread_post_original(
    storage_dir: PathBuf,
    board_code: String,
    thread_no: u64,
    post: crate::model::api::post::Post,
) -> (u64, Result<PathBuf, String>) {
    let clean_board = board_code.trim_matches('/').to_lowercase();
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".jpg");
    let clean_ext = if ext.starts_with('.') {
        ext.to_string()
    } else {
        format!(".{}", ext)
    };
    let filename = format!("{}{}", tim, clean_ext);
    let target = crate::model::api::client::thread_archive_dir(&storage_dir, &clean_board, thread_no).join(&filename);

    if target.exists() && crate::model::api::client::is_real_media_file(&target) {
        return (post.no, Ok(target));
    }

    let client = crate::model::api::client::ChanClient::default();
    let remote_url = format!("https://i.4cdn.org/{}/{}", clean_board, filename);
    match client.download_and_save_original(&clean_board, thread_no, &remote_url, &filename, &storage_dir).await {
        Ok(path) => (post.no, Ok(path)),
        Err(e) => (post.no, Err(e.to_string())),
    }
}

pub async fn download_and_open_video(
    storage_dir: PathBuf,
    board_code: String,
    thread_no: u64,
    post: crate::model::api::post::Post,
) -> (u64, Result<PathBuf, String>) {
    let clean_board = board_code.trim_matches('/').to_lowercase();
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".webm");
    let clean_ext = if ext.starts_with('.') {
        ext.to_string()
    } else {
        format!(".{}", ext)
    };
    let filename = format!("{}{}", tim, clean_ext);
    let target = crate::model::api::client::thread_archive_dir(&storage_dir, &clean_board, thread_no).join(&filename);

    if target.exists() && crate::model::api::client::is_real_media_file(&target) {
        let _ = crate::iced_ui::video::open_native_player(&target.to_string_lossy());
        return (post.no, Ok(target));
    }

    let client = crate::model::api::client::ChanClient::default();
    let remote_url = format!("https://i.4cdn.org/{}/{}", clean_board, filename);
    match client.download_and_save_original(&clean_board, thread_no, &remote_url, &filename, &storage_dir).await {
        Ok(path) => {
            let _ = crate::iced_ui::video::open_native_player(&path.to_string_lossy());
            (post.no, Ok(path))
        }
        Err(e) => (post.no, Err(e.to_string())),
    }
}

pub fn is_post_visible(
    post: &crate::model::api::post::Post,
    view_mode: ThreadViewMode,
    search_filter: &str,
) -> bool {
    if view_mode == ThreadViewMode::ImagesOnly && !post.has_file() {
        return false;
    }

    let q = search_filter.trim().to_lowercase();
    if !q.is_empty() {
        let sub = post.clean_sub().unwrap_or_default();
        let com = post.clean_com().unwrap_or_default();
        let name = post.clean_name();

        if !sub.to_lowercase().contains(&q)
            && !com.to_lowercase().contains(&q)
            && !name.to_lowercase().contains(&q)
            && !post.no.to_string().contains(&q)
        {
            return false;
        }
    }

    true
}

pub fn is_thread_visible(
    thread: &crate::model::api::index::PageThread,
    search_filter: &str,
) -> bool {
    let q = search_filter.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }

    if let Some(op) = thread.op() {
        let sub = op.clean_sub().unwrap_or_default();
        let com = op.clean_com().unwrap_or_default();
        let name = op.clean_name();

        if sub.to_lowercase().contains(&q)
            || com.to_lowercase().contains(&q)
            || name.to_lowercase().contains(&q)
            || op.no.to_string().contains(&q)
        {
            return true;
        }
    }

    thread.replies().iter().any(|r| {
        r.clean_com().unwrap_or_default().to_lowercase().contains(&q)
            || r.clean_name().to_lowercase().contains(&q)
            || r.no.to_string().contains(&q)
    })
}

impl IcedApp {
    pub fn new() -> (Self, Task<Message>) {
        Self::new_with_tree(TabTree::load_or_default())
    }

    pub fn new_with_tree(tab_tree: TabTree) -> (Self, Task<Message>) {
        let settings = AppSettings::load_or_default();
        let active_palette = settings.resolve_palette();
        let video_player = VideoPlayer::new().ok();
        let storage_dir = settings.storage_directory.clone();
        let initial_storage_input = storage_dir.to_string_lossy().to_string();

        let initial_task = if let Some(tab) = tab_tree.get_active_tab() {
            let tab_id = tab.id;
            match &tab.kind {
                TabKind::Board { board_code, page, .. } => Self::fetch_board(tab_id, board_code, *page, storage_dir),
                TabKind::Thread { board_code, thread_no, .. } => Self::fetch_thread(tab_id, board_code, *thread_no, storage_dir),
                TabKind::Container => Self::fetch_container(tab_id, &tab_tree, tab.id, storage_dir),
                _ => Task::none(),
            }
        } else {
            Task::none()
        };

        (
            Self {
                tab_tree,
                settings,
                navbar: Navbar::new(),
                tab_states: HashMap::new(),
                default_state: TabViewState::default(),
                sidebar_url_input: String::new(),
                is_refreshing: true,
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
                settings_storage_input: initial_storage_input,
                settings_status_message: None,
                settings_keybind_inputs: HashMap::new(),
            },
            initial_task,
        )
    }

    pub fn title(&self) -> String {
        String::from("rschan")
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let keyboard_sub = iced::event::listen_with(|event, status, _window_id| match event {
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
            _ => None,
        });

        let mut subs = vec![keyboard_sub];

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

        Subscription::batch(subs)
    }

    fn fetch_board(tab_id: TabId, board_code: &str, page: u32, storage_dir: PathBuf) -> Task<Message> {
        let b = board_code.to_string();
        Task::perform(
            async move {
                let client = ChanClient::new(ChanSite::four_chan());
                client.fetch_index_page(&b, page, Some(&storage_dir)).await.map_err(|e| e.to_string())
            },
            move |result| Message::BoardLoaded { tab_id, result },
        )
    }

    fn fetch_thread(tab_id: TabId, board_code: &str, thread_no: u64, storage_dir: PathBuf) -> Task<Message> {
        let b = board_code.to_string();
        Task::perform(
            async move {
                let client = ChanClient::new(ChanSite::four_chan());
                client.fetch_thread(&b, thread_no, Some(&storage_dir)).await.map_err(|e| e.to_string())
            },
            move |result| Message::ThreadLoaded { tab_id, result },
        )
    }

    fn fetch_container(target_tab_id: TabId, tab_tree: &TabTree, container_id: TabId, storage_dir: PathBuf) -> Task<Message> {
        let threads = tab_tree.collect_child_threads(container_id);
        Task::perform(
            async move {
                let client = ChanClient::new(ChanSite::four_chan());
                let mut combined: Vec<MergedPostItem> = Vec::new();
                for t in threads {
                    if let Ok(thread) = client.fetch_thread(&t.board_code, t.thread_no, Some(&storage_dir)).await {
                        for post in thread.posts {
                            combined.push(MergedPostItem {
                                post,
                                board_code: t.board_code.clone(),
                                thread_no: t.thread_no,
                            });
                        }
                    }
                }
                combined.sort_by_key(|i| i.post.time);
                combined.dedup_by_key(|i| (i.board_code.clone(), i.thread_no, i.post.no));
                Ok(combined)
            },
            move |result| Message::MergedLoaded { tab_id: target_tab_id, result },
        )
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let prev_tree = self.tab_tree.clone();
        let task = self.update_inner(message);
        if self.tab_tree != prev_tree {
            let _ = self.tab_tree.save_session();
        }
        task
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AutoUpdateTick => {
                let storage_dir = self.settings.storage_directory.clone();
                let mut tasks = Vec::new();

                for (&tab_id, node) in &self.tab_tree.nodes {
                    if let TabKind::Thread { board_code, thread_no, .. } = &node.kind {
                        let b = board_code.clone();
                        let t_no = *thread_no;
                        let s_dir = storage_dir.clone();
                        tasks.push(Task::perform(
                            async move {
                                let client = ChanClient::new(ChanSite::four_chan());
                                let res = client.fetch_thread(&b, t_no, Some(&s_dir)).await.map_err(|e| e.to_string());
                                (tab_id, b, t_no, res)
                            },
                            |(tab_id, board_code, thread_no, result)| {
                                Message::ThreadAutoUpdated {
                                    tab_id,
                                    board_code,
                                    thread_no,
                                    result,
                                }
                            },
                        ));
                    }
                }

                Task::batch(tasks)
            }
            Message::AnimationTick => Task::none(),
            Message::MediaDownloadTick => {
                let _ = crate::model::api::client::take_media_updated();
                Task::none()
            },
            Message::GifLoaded { path, animation } => {
                if let Ok(anim) = animation {
                    self.gif_cache.insert(path, anim);
                }
                Task::none()
            }
            Message::ThreadAutoUpdated { tab_id, result, .. } => {
                if let Ok(remote_thread) = result {
                    let state = self.tab_states.entry(tab_id).or_default();
                    let prev_opt = state.thread_data.as_ref().map(|t| t.posts.len());
                    let new_total = remote_thread.posts.len();

                    if let Some(prev) = prev_opt {
                        let new_posts = new_total.saturating_sub(prev);
                        if new_posts > 0 {
                            let is_active = self.tab_tree.active_tab_id == Some(tab_id);
                            let was_at_bottom = is_active
                                && (state.focused_idx + 1 >= prev
                                    || (state.content_height > 0.0
                                        && state.scroll_y + state.viewport_height >= state.content_height - 60.0));

                            if was_at_bottom {
                                state.unread_count = 0;
                                if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                    node.unread_count = 0;
                                }
                                state.focused_idx = new_total.saturating_sub(1);
                            } else {
                                state.unread_count += new_posts;
                                if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                    node.unread_count += new_posts;
                                }
                            }
                        }
                    } else {
                        state.unread_count = 0;
                    }

                    state.thread_data = Some(remote_thread);
                    state.ensure_comment_contents();
                }
                Task::none()
            }
            Message::OriginalMediaDownloaded { result, .. } => {
                if let Ok(path) = &result
                    && path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("gif")).unwrap_or(false)
                        && !self.gif_cache.contains_key(path)
                            && let Ok(anim) = crate::iced_ui::gif::GifAnimation::load_from_file(path) {
                                self.gif_cache.insert(path.clone(), anim);
                            }
                Task::none()
            }
            Message::PostBoundsResolved { placement, is_nav_down, scroller_id } => {
                if let Some(placement) = placement {
                    let card_top = placement.card_screen_bounds.y;
                    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
                    let card_height = placement.card_screen_bounds.height;
                    let win_top = placement.viewport_screen_bounds.y + 8.0;
                    let win_bottom = placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 8.0;
                    let win_height = win_bottom - win_top;

                    if is_nav_down {
                        // Scrolling forward/down using 'j':
                        if card_height > win_height {
                            // If post is larger than view, position post at the top of the view
                            let delta = card_top - win_top;
                            if delta.abs() > 1.0 {
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                        } else {
                            // Post fits inside view: ensure entire post is visible
                            if card_bottom > win_bottom {
                                let delta = card_bottom - win_bottom;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                            if card_top < win_top {
                                let delta = card_top - win_top;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                        }
                    } else {
                        // Scrolling backward/up using 'k':
                        if card_height > win_height {
                            // If post is larger than view, position bottom of post at the bottom of the view
                            let delta = card_bottom - win_bottom;
                            if delta.abs() > 1.0 {
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                        } else {
                            // Post fits inside view: ensure entire post is visible
                            if card_top < win_top {
                                let delta = card_top - win_top;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                            if card_bottom > win_bottom {
                                let delta = card_bottom - win_bottom;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::CheckMediaExpandedBounds(path) => {
                let target_id = if let Some(tab) = self.tab_tree.get_active_tab() {
                    match &tab.kind {
                        TabKind::Container => {
                            if let Some(post_no) = path.first() {
                                container_post_card_id(*post_no)
                            } else {
                                post_path_card_id(&path)
                            }
                        }
                        TabKind::Board { .. } => {
                            if let Some(post_no) = path.first() {
                                if let Some(id) = self.tab_tree.active_tab_id
                                    && let Some(state) = self.tab_states.get(&id)
                                    && let Some(index) = &state.board_data
                                    && index.threads.iter().any(|t| t.op().map(|op| op.no == *post_no).unwrap_or(false)) {
                                        thread_card_id(*post_no)
                                    } else {
                                        post_card_id(*post_no)
                                    }
                            } else {
                                post_path_card_id(&path)
                            }
                        }
                        _ => post_path_card_id(&path),
                    }
                } else {
                    post_path_card_id(&path)
                };
                iced::advanced::widget::operate(find_bounds(target_id))
                    .map(Message::MediaExpandedBoundsResolved)
            }
            Message::MediaExpandedBoundsResolved(placement) => {
                if let Some(placement) = placement {
                    let scroller_id = if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Container => Id::new(CONTAINER_SCROLLABLE_ID),
                            TabKind::Board { .. } => Id::new(BOARD_SCROLLABLE_ID),
                            _ => Id::new(THREAD_SCROLLABLE_ID),
                        }
                    } else {
                        Id::new(THREAD_SCROLLABLE_ID)
                    };
                    let card_top = placement.card_screen_bounds.y;
                    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
                    let card_height = placement.card_screen_bounds.height;
                    let win_top = placement.viewport_screen_bounds.y + 8.0;
                    let win_bottom = placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 8.0;
                    let win_height = win_bottom - win_top;

                    let delta = if card_height > win_height {
                        // Card is taller than viewport: position the top of the post at win_top so the post header and top of image are fully in view
                        card_top - win_top
                    } else if card_top < win_top {
                        // Card top extends above viewport (e.g. after collapsing or when scrolled down): scroll up so top of post is at win_top
                        card_top - win_top
                    } else if card_bottom > win_bottom {
                        // Card bottom extends below viewport: scroll down so bottom of post is at win_bottom
                        card_bottom - win_bottom
                    } else {
                        // Post is already fully in view!
                        0.0
                    };

                    if delta.abs() > 1.0 {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            state.scroll_y = (state.scroll_y + delta).max(0.0);
                        }
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta });
                    }
                }
                Task::none()
            }
            Message::ScrollSelectedToTopResolved { placement, scroller_id } => {
                if let Some(placement) = placement {
                    let card_top = placement.card_screen_bounds.y;
                    let win_top = placement.viewport_screen_bounds.y + 8.0;
                    let delta = card_top - win_top;
                    if delta.abs() > 0.5 {
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta });
                    }
                }
                Task::none()
            }
            Message::ScrollSelectedToBottomResolved { placement, scroller_id } => {
                if let Some(placement) = placement {
                    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
                    let win_bottom = placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 8.0;
                    let delta = card_bottom - win_bottom;
                    if delta.abs() > 0.5 {
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta });
                    }
                }
                Task::none()
            }
            Message::KeyPressed {
                key,
                code,
                modifiers,
                is_input_focused,
            } => {
                if let Some(cmd) = parse_key_command_with_config(
                    &key,
                    &code,
                    &modifiers,
                    is_input_focused,
                    &self.settings.keybinds,
                ) {
                    return self.update(Message::CommandTriggered(cmd));
                }
                Task::none()
            }
            Message::CommandTriggered(cmd) => {
                let active_id = self.tab_tree.active_tab_id;
                match cmd {
                    AppCommand::SelectNextTab => {
                        self.tab_tree.select_next();
                        return self.switch_to_active_tab();
                    }
                    AppCommand::SelectPrevTab => {
                        self.tab_tree.select_prev();
                        return self.switch_to_active_tab();
                    }
                    AppCommand::NewTab => {
                        let active_is_container = self.tab_tree.get_active_tab().map(|n| n.is_container()).unwrap_or(false);
                        let parent = if active_is_container { self.tab_tree.active_tab_id } else { None };
                        self.tab_tree.add_tab(parent, "New tab".to_string(), TabKind::Blank);
                    }
                    AppCommand::NewContainer => {
                        let active_is_container = self.tab_tree.get_active_tab().map(|n| n.is_container()).unwrap_or(false);
                        let parent = if active_is_container { self.tab_tree.active_tab_id } else { None };
                        self.tab_tree.add_container(parent, "New container".to_string());
                    }
                    AppCommand::CloseActiveTab => {
                        if let Some(player) = &self.video_player {
                            let _ = player.stop();
                        }
                        if let Some(id) = self.tab_tree.active_tab_id {
                            self.tab_states.remove(&id);
                            self.tab_tree.remove_tab(id);
                            return self.switch_to_active_tab();
                        }
                    }
                    AppCommand::ToggleSidebar => {
                        self.sidebar_visible = !self.sidebar_visible;
                    }
                    AppCommand::MoveTabUp => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            self.tab_tree.move_up(id);
                        }
                    }
                    AppCommand::MoveTabDown => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            self.tab_tree.move_down(id);
                        }
                    }
                    AppCommand::IncreaseIndent => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            self.tab_tree.increase_indent(id);
                        }
                    }
                    AppCommand::DecreaseIndent => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            self.tab_tree.decrease_indent(id);
                        }
                    }
                    AppCommand::CollapseActiveTab => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            self.tab_tree.set_collapsed(id, true);
                        }
                    }
                    AppCommand::ExpandActiveTab => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            self.tab_tree.set_collapsed(id, false);
                        }
                    }
                    AppCommand::NavigateNext => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(tab) = self.tab_tree.get_active_tab() {
                                match &tab.kind {
                                    TabKind::Thread { .. } => {
                                        if let Some(thread) = &state.thread_data {
                                            let next_idx = (state.focused_idx + 1..thread.posts.len())
                                                .find(|&i| is_post_visible(&thread.posts[i], state.view_mode, &state.search_filter));

                                            if let Some(curr_idx) = next_idx {
                                                state.focused_idx = curr_idx;
                                                let is_last = (curr_idx + 1..thread.posts.len())
                                                    .all(|i| !is_post_visible(&thread.posts[i], state.view_mode, &state.search_filter));
                                                if is_last {
                                                    state.unread_count = 0;
                                                    if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                                        node.unread_count = 0;
                                                    }
                                                }
                                                let post_no = thread.posts[curr_idx].no;
                                                let target_id = post_card_id(post_no);
                                                return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                    Message::PostBoundsResolved {
                                                        placement,
                                                        is_nav_down: true,
                                                        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                                    }
                                                });
                                            } else {
                                                state.unread_count = 0;
                                                if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                                    node.unread_count = 0;
                                                }
                                                return snap_to(Id::new(THREAD_SCROLLABLE_ID), RelativeOffset::END);
                                            }
                                        }
                                    }
                                    TabKind::Board { .. } => {
                                        if let Some(index) = &state.board_data {
                                            let next_idx = (state.focused_idx + 1..index.threads.len())
                                                .find(|&i| is_thread_visible(&index.threads[i], &state.search_filter));

                                            if let Some(curr_idx) = next_idx {
                                                state.focused_idx = curr_idx;
                                                let thread_no = index.threads[curr_idx].op().map(|o| o.no).unwrap_or(0);
                                                let target_id = thread_card_id(thread_no);
                                                return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                    Message::PostBoundsResolved {
                                                        placement,
                                                        is_nav_down: true,
                                                        scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                    }
                                                });
                                            } else {
                                                return snap_to(Id::new(BOARD_SCROLLABLE_ID), RelativeOffset::END);
                                            }
                                        }
                                    }
                                    TabKind::Container => {
                                        let posts = &state.merged_posts;
                                        let q = state.search_filter.trim().to_lowercase();
                                        let next_idx = (state.focused_idx + 1..posts.len()).find(|&i| {
                                            let p = &posts[i].post;
                                            if q.is_empty() {
                                                true
                                            } else {
                                                let sub = p.clean_sub().unwrap_or_default().to_lowercase();
                                                let com = p.clean_com().unwrap_or_default().to_lowercase();
                                                let name = p.clean_name().to_lowercase();
                                                sub.contains(&q) || com.contains(&q) || name.contains(&q) || p.no.to_string().contains(&q)
                                            }
                                        });

                                        if let Some(curr_idx) = next_idx {
                                            state.focused_idx = curr_idx;
                                            let post_no = posts[curr_idx].post.no;
                                            let target_id = container_post_card_id(post_no);
                                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                Message::PostBoundsResolved {
                                                    placement,
                                                    is_nav_down: true,
                                                    scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                                }
                                            });
                                        } else {
                                            return snap_to(Id::new(CONTAINER_SCROLLABLE_ID), RelativeOffset::END);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    AppCommand::NavigatePrev => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(tab) = self.tab_tree.get_active_tab() {
                                match &tab.kind {
                                    TabKind::Thread { .. } => {
                                        if let Some(thread) = &state.thread_data {
                                            let prev_idx = (0..state.focused_idx)
                                                .rfind(|&i| is_post_visible(&thread.posts[i], state.view_mode, &state.search_filter));

                                            if let Some(curr_idx) = prev_idx {
                                                state.focused_idx = curr_idx;
                                                let post_no = thread.posts[curr_idx].no;
                                                let target_id = post_card_id(post_no);
                                                return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                    Message::PostBoundsResolved {
                                                        placement,
                                                        is_nav_down: false,
                                                        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                                    }
                                                });
                                            } else {
                                                state.scroll_y = 0.0;
                                                return scroll_to(Id::new(THREAD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                            }
                                        }
                                    }
                                    TabKind::Board { .. } => {
                                        if let Some(index) = &state.board_data {
                                            let prev_idx = (0..state.focused_idx)
                                                .rfind(|&i| is_thread_visible(&index.threads[i], &state.search_filter));

                                            if let Some(curr_idx) = prev_idx {
                                                state.focused_idx = curr_idx;
                                                let thread_no = index.threads[curr_idx].op().map(|o| o.no).unwrap_or(0);
                                                let target_id = thread_card_id(thread_no);
                                                return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                    Message::PostBoundsResolved {
                                                        placement,
                                                        is_nav_down: false,
                                                        scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                    }
                                                });
                                            } else {
                                                state.scroll_y = 0.0;
                                                return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                            }
                                        }
                                    }
                                    TabKind::Container => {
                                        let posts = &state.merged_posts;
                                        let q = state.search_filter.trim().to_lowercase();
                                        let prev_idx = (0..state.focused_idx).rev().find(|&i| {
                                            let p = &posts[i].post;
                                            if q.is_empty() {
                                                true
                                            } else {
                                                let sub = p.clean_sub().unwrap_or_default().to_lowercase();
                                                let com = p.clean_com().unwrap_or_default().to_lowercase();
                                                let name = p.clean_name().to_lowercase();
                                                sub.contains(&q) || com.contains(&q) || name.contains(&q) || p.no.to_string().contains(&q)
                                            }
                                        });

                                        if let Some(curr_idx) = prev_idx {
                                            state.focused_idx = curr_idx;
                                            let post_no = posts[curr_idx].post.no;
                                            let target_id = container_post_card_id(post_no);
                                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                Message::PostBoundsResolved {
                                                    placement,
                                                    is_nav_down: false,
                                                    scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                                }
                                            });
                                        } else {
                                            state.scroll_y = 0.0;
                                            return scroll_to(Id::new(CONTAINER_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    AppCommand::NavigateTop => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            state.scroll_y = 0.0;
                            if let Some(tab) = self.tab_tree.get_active_tab() {
                                match &tab.kind {
                                    TabKind::Thread { .. } => {
                                        if let Some(thread) = &state.thread_data
                                            && let Some(first_idx) = (0..thread.posts.len()).find(|&i| is_post_visible(&thread.posts[i], state.view_mode, &state.search_filter)) {
                                                state.focused_idx = first_idx;
                                            }
                                        return scroll_to(Id::new(THREAD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                    }
                                    TabKind::Board { .. } => {
                                        if let Some(index) = &state.board_data
                                            && let Some(first_idx) = (0..index.threads.len()).find(|&i| is_thread_visible(&index.threads[i], &state.search_filter)) {
                                                state.focused_idx = first_idx;
                                            }
                                        return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                    }
                                    TabKind::Container => {
                                        state.focused_idx = 0;
                                        return scroll_to(Id::new(CONTAINER_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    AppCommand::NavigateBottom => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(tab) = self.tab_tree.get_active_tab() {
                                match &tab.kind {
                                    TabKind::Thread { .. } => {
                                        if let Some(thread) = &state.thread_data {
                                            if let Some(last_idx) = (0..thread.posts.len()).rfind(|&i| is_post_visible(&thread.posts[i], state.view_mode, &state.search_filter)) {
                                                state.focused_idx = last_idx;
                                            }
                                            state.unread_count = 0;
                                            if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                                node.unread_count = 0;
                                            }
                                            return snap_to(
                                                Id::new(THREAD_SCROLLABLE_ID),
                                                RelativeOffset::END,
                                            );
                                        }
                                    }
                                    TabKind::Board { .. } => {
                                        if let Some(index) = &state.board_data {
                                            if let Some(last_idx) = (0..index.threads.len()).rfind(|&i| is_thread_visible(&index.threads[i], &state.search_filter)) {
                                                state.focused_idx = last_idx;
                                            }
                                            return snap_to(
                                                Id::new(BOARD_SCROLLABLE_ID),
                                                RelativeOffset::END,
                                            );
                                        }
                                    }
                                    TabKind::Container => {
                                        if !state.merged_posts.is_empty() {
                                            state.focused_idx = state.merged_posts.len() - 1;
                                        }
                                        return snap_to(
                                            Id::new(CONTAINER_SCROLLABLE_ID),
                                            RelativeOffset::END,
                                        );
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    AppCommand::ScrollSelectedToTop => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(tab) = self.tab_tree.get_active_tab() {
                                match &tab.kind {
                                    TabKind::Thread { .. } => {
                                        if let Some(thread) = &state.thread_data
                                            && let Some(post) = thread.posts.get(state.focused_idx).or_else(|| thread.posts.first()) {
                                                let target_id = post_card_id(post.no);
                                                return iced::advanced::widget::operate(find_bounds(target_id))
                                                    .map(|placement| Message::ScrollSelectedToTopResolved {
                                                        placement,
                                                        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                                    });
                                            }
                                    }
                                    TabKind::Board { .. } => {
                                        if let Some(index) = &state.board_data
                                            && let Some(thread) = index.threads.get(state.focused_idx)
                                                && let Some(op) = thread.op() {
                                                    let target_id = thread_card_id(op.no);
                                                    return iced::advanced::widget::operate(find_bounds(target_id))
                                                        .map(|placement| Message::ScrollSelectedToTopResolved {
                                                            placement,
                                                            scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                        });
                                                }
                                    }
                                    TabKind::Container => {
                                        if let Some(item) = state.merged_posts.get(state.focused_idx) {
                                            let target_id = container_post_card_id(item.post.no);
                                            return iced::advanced::widget::operate(find_bounds(target_id))
                                                .map(|placement| Message::ScrollSelectedToTopResolved {
                                                    placement,
                                                    scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                                });
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    AppCommand::ScrollSelectedToBottom => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(tab) = self.tab_tree.get_active_tab() {
                                match &tab.kind {
                                    TabKind::Thread { .. } => {
                                        if let Some(thread) = &state.thread_data
                                            && let Some(post) = thread.posts.get(state.focused_idx).or_else(|| thread.posts.first()) {
                                                let target_id = post_card_id(post.no);
                                                return iced::advanced::widget::operate(find_bounds(target_id))
                                                    .map(|placement| Message::ScrollSelectedToBottomResolved {
                                                        placement,
                                                        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                                    });
                                            }
                                    }
                                    TabKind::Board { .. } => {
                                        if let Some(index) = &state.board_data
                                            && let Some(thread) = index.threads.get(state.focused_idx)
                                                && let Some(op) = thread.op() {
                                                    let target_id = thread_card_id(op.no);
                                                    return iced::advanced::widget::operate(find_bounds(target_id))
                                                        .map(|placement| Message::ScrollSelectedToBottomResolved {
                                                            placement,
                                                            scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                        });
                                                }
                                    }
                                    TabKind::Container => {
                                        if let Some(item) = state.merged_posts.get(state.focused_idx) {
                                            let target_id = container_post_card_id(item.post.no);
                                            return iced::advanced::widget::operate(find_bounds(target_id))
                                                .map(|placement| Message::ScrollSelectedToBottomResolved {
                                                    placement,
                                                    scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                                });
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    AppCommand::OpenSelected => {
                        if let Some(id) = active_id
                            && let Some(tab) = self.tab_tree.get_active_tab() {
                                match &tab.kind {
                                    TabKind::Board { board_code, .. } | TabKind::Catalog { board_code, .. } => {
                                        let b_code = board_code.clone();
                                        let state = self.tab_states.entry(id).or_default();
                                        if let Some(index) = &state.board_data
                                            && let Some(thread) = index.threads.get(state.focused_idx)
                                                && let Some(op) = thread.op().or_else(|| thread.posts.first()) {
                                                    let thread_no = op.no;
                                                    let title = format!("/{}/ - {}", b_code, op.tab_title(36));

                                                    // If thread is already open, switch to it
                                                    let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
                                                        TabKind::Thread { board_code: b, thread_no: t, .. } if b == &b_code && *t == thread_no => Some(*tid),
                                                        _ => None,
                                                    });

                                                    if let Some(existing_tab_id) = existing {
                                                        self.tab_tree.select_tab(existing_tab_id);
                                                        return self.switch_to_active_tab();
                                                    } else {
                                                        let parent_id = self.tab_tree.active_tab_id;
                                                        let new_tab_id = self.tab_tree.add_tab(
                                                            parent_id,
                                                            title,
                                                            TabKind::thread(b_code.clone(), thread_no, "".to_string(), "4chan".to_string()),
                                                        );
                                                        self.tab_states.entry(new_tab_id).or_default();
                                                        self.tab_tree.select_tab(new_tab_id);
                                                        self.is_refreshing = true;
                                                        return Self::fetch_thread(new_tab_id, &b_code, thread_no, self.settings.storage_directory.clone());
                                                    }
                                                }
                                    }
                                    TabKind::Thread { board_code, thread_no, .. } => {
                                        let b_code = board_code.clone();
                                        let t_no = *thread_no;
                                        let state = self.tab_states.entry(id).or_default();
                                        if let Some(t) = &state.thread_data
                                            && let Some(p) = t.posts.get(state.focused_idx).or_else(|| t.posts.first())
                                                && p.has_file() {
                                                    if p.is_video() {
                                                        let s_dir = self.settings.storage_directory.clone();
                                                        let b_code_cloned = b_code.clone();
                                                        let post_cloned = p.clone();
                                                        return Task::perform(
                                                            download_and_open_video(s_dir, b_code_cloned, t_no, post_cloned),
                                                            move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                                tab_id: id,
                                                                post_no: p_no,
                                                                result,
                                                            },
                                                        );
                                                    }

                                                    let path = vec![p.no];
                                                    if state.expanded_media.contains(&path) {
                                                        state.expanded_media.retain(|no| no != &path);
                                                    } else {
                                                        state.expanded_media.push(path.clone());
                                                        let mut tasks = Vec::new();
                                                        tasks.push(Task::perform(
                                                            async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                            move |_| Message::CheckMediaExpandedBounds(path),
                                                        ));

                                                        let s_dir = self.settings.storage_directory.clone();
                                                        let b_code_cloned = b_code.clone();
                                                        let post_cloned = p.clone();
                                                        tasks.push(Task::perform(
                                                            download_thread_post_original(s_dir, b_code_cloned, t_no, post_cloned),
                                                            move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                                tab_id: id,
                                                                post_no: p_no,
                                                                result,
                                                            },
                                                        ));

                                                        return Task::batch(tasks);
                                                    }
                                                }
                                    }
                                    TabKind::Container => {
                                        let state = self.tab_states.entry(id).or_default();
                                        if let Some(item) = state.merged_posts.get(state.focused_idx) {
                                            let b_code = item.board_code.clone();
                                            let thread_no = item.thread_no;
                                            let target_post = item.post.no;
                                            return self.open_cross_thread_tab(b_code, thread_no, Some(target_post));
                                        }
                                    }
                                    _ => {}
                                }
                            }
                    }
                    AppCommand::OpenImageExternal => {
                        if let Some(id) = active_id
                            && let Some(tab) = self.tab_tree.get_active_tab()
                                && let TabKind::Thread { board_code, thread_no, .. } = &tab.kind {
                                    let b_code = board_code.clone();
                                    let t_no = *thread_no;
                                    let state = self.tab_states.entry(id).or_default();
                                    if let Some(t) = &state.thread_data
                                        && let Some(p) = t.posts.get(state.focused_idx).or_else(|| t.posts.first())
                                            && p.has_file() {
                                                let s_dir = self.settings.storage_directory.clone();
                                                let post_cloned = p.clone();
                                                return Task::perform(
                                                    download_and_open_video(s_dir, b_code, t_no, post_cloned),
                                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                        tab_id: id,
                                                        post_no: p_no,
                                                        result,
                                                    },
                                                );
                                            }
                                }
                    }
                    AppCommand::OpenFileExplorer => {
                        if let Some(tab) = self.tab_tree.get_active_tab()
                            && let TabKind::Thread { board_code, thread_no, .. } = &tab.kind {
                                let clean_board = board_code.trim_matches('/').to_lowercase();
                                let dir = crate::model::api::client::thread_archive_dir(&self.settings.storage_directory, &clean_board, *thread_no);
                                let _ = std::fs::create_dir_all(&dir);
                                let _ = crate::iced_ui::video::open_native_player(&dir.to_string_lossy());
                            }
                    }
                    AppCommand::ExpandImage => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(tab) = self.tab_tree.get_active_tab() {
                                if let TabKind::Thread { board_code, thread_no, .. } = &tab.kind {
                                    let b_code = board_code.clone();
                                    let t_no = *thread_no;
                                    if let Some(thread) = &state.thread_data
                                        && let Some(p) = thread.posts.get(state.focused_idx)
                                            && p.has_file() && !p.is_video() {
                                                let path = vec![p.no];
                                                if state.expanded_media.contains(&path) {
                                                    state.expanded_media.retain(|no| no != &path);
                                                } else {
                                                    state.expanded_media.push(path);
                                                    let s_dir = self.settings.storage_directory.clone();
                                                    let post_clone = p.clone();
                                                    return Task::perform(
                                                        download_thread_post_original(s_dir, b_code, t_no, post_clone),
                                                        move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                            tab_id: id,
                                                            post_no: p_no,
                                                            result,
                                                        },
                                                    );
                                                }
                                            }
                                } else if let TabKind::Container = &tab.kind
                                    && let Some(item) = state.merged_posts.get(state.focused_idx)
                                        && item.post.has_file() && !item.post.is_video() {
                                            let path = vec![item.post.no];
                                            if state.expanded_media.contains(&path) {
                                                state.expanded_media.retain(|no| no != &path);
                                            } else {
                                                state.expanded_media.push(path);
                                                let s_dir = self.settings.storage_directory.clone();
                                                let b_code = item.board_code.clone();
                                                let t_no = item.thread_no;
                                                let post_clone = item.post.clone();
                                                return Task::perform(
                                                    download_thread_post_original(s_dir, b_code, t_no, post_clone),
                                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                        tab_id: id,
                                                        post_no: p_no,
                                                        result,
                                                    },
                                                );
                                            }
                                        }
                            }
                        }
                    }
                    AppCommand::RefreshView => {
                        return self.manual_refresh_active_tab();
                    }
                    AppCommand::ToggleAutoUpdate => {
                        self.settings.auto_update_threads = !self.settings.auto_update_threads;
                    }
                    AppCommand::ToggleImagesOnly => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            let is_toggling_on = state.view_mode != ThreadViewMode::ImagesOnly;
                            state.view_mode = if is_toggling_on {
                                ThreadViewMode::ImagesOnly
                            } else {
                                ThreadViewMode::All
                            };

                            if let Some(thread) = &state.thread_data
                                && !thread.posts.is_empty() {
                                    if is_toggling_on {
                                        // 1. When toggling ON images only: select next image post if current is not an image post
                                        if !is_post_visible(
                                            &thread.posts.get(state.focused_idx).cloned().unwrap_or_default(),
                                            ThreadViewMode::ImagesOnly,
                                            &state.search_filter,
                                        )
                                            && let Some(next_img) = (state.focused_idx..thread.posts.len())
                                                .chain(0..state.focused_idx)
                                                .find(|&i| is_post_visible(&thread.posts[i], ThreadViewMode::ImagesOnly, &state.search_filter))
                                            {
                                                state.focused_idx = next_img;
                                            }
                                    }
                                    // 2. In both cases (toggling on or off), ensure the selected post stays in view
                                    let post_no = thread.posts[state.focused_idx.min(thread.posts.len() - 1)].no;
                                    let target_id = post_card_id(post_no);
                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                        Message::PostBoundsResolved {
                                            placement,
                                            is_nav_down: true,
                                            scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                        }
                                    });
                                }
                        }
                    }
                    AppCommand::ToggleGallery => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            state.view_mode = match state.view_mode {
                                ThreadViewMode::Gallery => ThreadViewMode::All,
                                _ => ThreadViewMode::Gallery,
                            };
                        }
                    }
                    AppCommand::ToggleInlineExpand => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(tab) = self.tab_tree.get_active_tab() {
                                if let TabKind::Thread { board_code, thread_no, .. } = &tab.kind {
                                    let b_code = board_code.clone();
                                    let t_no = *thread_no;
                                    if let Some(t) = &state.thread_data
                                        && let Some(p) = t.posts.get(state.focused_idx).or_else(|| t.posts.first())
                                            && p.has_file() {
                                                if p.is_video() {
                                                    let s_dir = self.settings.storage_directory.clone();
                                                    let b_code_cloned = b_code.clone();
                                                    let post_cloned = p.clone();
                                                    return Task::perform(
                                                        download_and_open_video(s_dir, b_code_cloned, t_no, post_cloned),
                                                        move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                            tab_id: id,
                                                            post_no: p_no,
                                                            result,
                                                        },
                                                    );
                                                }

                                                let path = vec![p.no];
                                                if state.expanded_media.contains(&path) {
                                                    state.expanded_media.retain(|no| no != &path);
                                                    return Task::perform(
                                                        async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                        move |_| Message::CheckMediaExpandedBounds(path),
                                                    );
                                                } else {
                                                    state.expanded_media.push(path.clone());
                                                    let mut tasks = Vec::new();
                                                    tasks.push(Task::perform(
                                                        async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                        move |_| Message::CheckMediaExpandedBounds(path),
                                                    ));

                                                    let s_dir = self.settings.storage_directory.clone();
                                                    let b_code_cloned = b_code.clone();
                                                    let post_cloned = p.clone();
                                                    tasks.push(Task::perform(
                                                        download_thread_post_original(s_dir, b_code_cloned, t_no, post_cloned),
                                                        move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                            tab_id: id,
                                                            post_no: p_no,
                                                            result,
                                                        },
                                                    ));

                                                    return Task::batch(tasks);
                                                }
                                            }
                                } else if let TabKind::Container = &tab.kind
                                    && let Some(item) = state.merged_posts.get(state.focused_idx) {
                                        let p = &item.post;
                                        if p.has_file() {
                                            if p.is_video() {
                                                let s_dir = self.settings.storage_directory.clone();
                                                let b_code = item.board_code.clone();
                                                let t_no = item.thread_no;
                                                let post_cloned = p.clone();
                                                return Task::perform(
                                                    download_and_open_video(s_dir, b_code, t_no, post_cloned),
                                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                        tab_id: id,
                                                        post_no: p_no,
                                                        result,
                                                    },
                                                );
                                            }

                                            let path = vec![p.no];
                                            if state.expanded_media.contains(&path) {
                                                state.expanded_media.retain(|no| no != &path);
                                                return Task::perform(
                                                    async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                    move |_| Message::CheckMediaExpandedBounds(path),
                                                );
                                            } else {
                                                state.expanded_media.push(path.clone());
                                                let mut tasks = Vec::new();
                                                tasks.push(Task::perform(
                                                    async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                    move |_| Message::CheckMediaExpandedBounds(path),
                                                ));

                                                let s_dir = self.settings.storage_directory.clone();
                                                let b_code = item.board_code.clone();
                                                let t_no = item.thread_no;
                                                let post_cloned = p.clone();
                                                tasks.push(Task::perform(
                                                    download_thread_post_original(s_dir, b_code, t_no, post_cloned),
                                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                        tab_id: id,
                                                        post_no: p_no,
                                                        result,
                                                    },
                                                ));

                                                return Task::batch(tasks);
                                            }
                                        }
                                    } else if let TabKind::Board { board_code, .. } = &tab.kind {
                                        let b_code = board_code.clone();
                                        if let Some(index) = &state.board_data
                                            && let Some(thread) = index.threads.get(state.focused_idx)
                                            && let Some(p) = thread.op()
                                            && p.has_file() {
                                                let t_no = p.no;
                                                if p.is_video() {
                                                    let s_dir = self.settings.storage_directory.clone();
                                                    let b_code_cloned = b_code.clone();
                                                    let post_cloned = p.clone();
                                                    return Task::perform(
                                                        download_and_open_video(s_dir, b_code_cloned, t_no, post_cloned),
                                                        move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                            tab_id: id,
                                                            post_no: p_no,
                                                            result,
                                                        },
                                                    );
                                                }

                                                let path = vec![p.no];
                                                if state.expanded_media.contains(&path) {
                                                    state.expanded_media.retain(|no| no != &path);
                                                    return Task::perform(
                                                        async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                        move |_| Message::CheckMediaExpandedBounds(path),
                                                    );
                                                } else {
                                                    state.expanded_media.push(path.clone());
                                                    let mut tasks = Vec::new();
                                                    tasks.push(Task::perform(
                                                        async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                        move |_| Message::CheckMediaExpandedBounds(path),
                                                    ));

                                                    let s_dir = self.settings.storage_directory.clone();
                                                    let b_code_cloned = b_code.clone();
                                                    let post_cloned = p.clone();
                                                    tasks.push(Task::perform(
                                                        download_thread_post_original(s_dir, b_code_cloned, t_no, post_cloned),
                                                        move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                            tab_id: id,
                                                            post_no: p_no,
                                                            result,
                                                        },
                                                    ));

                                                    return Task::batch(tasks);
                                                }
                                            }
                                    }
                            }
                        }
                    }
                    AppCommand::ToggleAllInlineExpand => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            let storage_dir = self.settings.storage_directory.clone();
                            if let Some(tab) = self.tab_tree.get_active_tab() {
                                if let TabKind::Thread { board_code, thread_no, .. } = &tab.kind {
                                    let b_code = board_code.clone();
                                    let t_no = *thread_no;
                                    if let Some(t) = &state.thread_data {
                                        let all_images: Vec<u64> = t.posts.iter().filter(|p| p.has_file() && !p.is_video()).map(|p| p.no).collect();
                                        let all_already_expanded = !all_images.is_empty() && all_images.iter().all(|no| state.expanded_media.contains(&vec![*no]));
                                        let focused_post_no = t.posts.get(state.focused_idx).or_else(|| t.posts.first()).map(|p| p.no);

                                        if all_already_expanded {
                                            state.expanded_media.clear();
                                            if let Some(p_no) = focused_post_no {
                                                return Task::perform(
                                                    async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                    move |_| Message::CheckMediaExpandedBounds(vec![p_no]),
                                                );
                                            }
                                        } else {
                                            let mut to_expand = Vec::new();
                                            let mut tasks = Vec::new();

                                            for p in &t.posts {
                                                if p.has_file() {
                                                    if !p.is_video() {
                                                        to_expand.push(vec![p.no]);
                                                    }
                                                    let s_dir = storage_dir.clone();
                                                    let b_code_cloned = b_code.clone();
                                                    let post_cloned = p.clone();
                                                    tasks.push(Task::perform(
                                                        download_thread_post_original(s_dir, b_code_cloned, t_no, post_cloned),
                                                        move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                            tab_id: id,
                                                            post_no: p_no,
                                                            result,
                                                        },
                                                    ));
                                                }
                                            }

                                            state.expanded_media = to_expand;

                                            if let Some(p_no) = focused_post_no {
                                                tasks.push(Task::perform(
                                                    async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                    move |_| Message::CheckMediaExpandedBounds(vec![p_no]),
                                                ));
                                            }

                                            if !tasks.is_empty() {
                                                return Task::batch(tasks);
                                            }
                                        }
                                    }
                                } else if let TabKind::Container = &tab.kind {
                                    let all_images: Vec<u64> = state.merged_posts.iter().filter(|i| i.post.has_file() && !i.post.is_video()).map(|i| i.post.no).collect();
                                    let all_already_expanded = !all_images.is_empty() && all_images.iter().all(|no| state.expanded_media.contains(&vec![*no]));

                                    if all_already_expanded {
                                        state.expanded_media.clear();
                                    } else {
                                        let mut to_expand = Vec::new();
                                        let mut tasks = Vec::new();

                                        for item in &state.merged_posts {
                                            if item.post.has_file() {
                                                if !item.post.is_video() {
                                                    to_expand.push(vec![item.post.no]);
                                                }
                                                let s_dir = storage_dir.clone();
                                                let b_code = item.board_code.clone();
                                                let t_no = item.thread_no;
                                                let post_cloned = item.post.clone();
                                                tasks.push(Task::perform(
                                                    download_thread_post_original(s_dir, b_code, t_no, post_cloned),
                                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                        tab_id: id,
                                                        post_no: p_no,
                                                        result,
                                                    },
                                                ));
                                            }
                                        }

                                        state.expanded_media = to_expand;

                                        if !tasks.is_empty() {
                                            return Task::batch(tasks);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    AppCommand::ToggleVideoPlayback => {
                        if let Some(player) = &self.video_player {
                            let _ = player.toggle_pause();
                        }
                    }
                    AppCommand::ToggleVideoMute => {
                        if let Some(player) = &self.video_player {
                            let _ = player.toggle_mute();
                        }
                    }
                    AppCommand::NextPage => {
                        if let Some(tab) = self.tab_tree.get_active_tab()
                            && let TabKind::Board { board_code, page, site } = &tab.kind {
                                let next_page = *page + 1;
                                let b = board_code.clone();
                                let s = site.clone();
                                if let Some(active_id) = self.tab_tree.active_tab_id {
                                    self.tab_tree.rename_tab(active_id, format!("/{}/ - Page {}", b, next_page));
                                    if let Some(node) = self.tab_tree.get_node_mut(active_id) {
                                        node.kind = TabKind::Board {
                                            board_code: b.clone(),
                                            page: next_page,
                                            site: s,
                                        };
                                    }
                                    let state = self.tab_states.entry(active_id).or_default();
                                    state.focused_idx = 0;
                                    state.scroll_y = 0.0;
                                }
                                self.is_refreshing = true;
                                if let Some(t_id) = self.tab_tree.active_tab_id {
                                    let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                    let fetch_task = Self::fetch_board(t_id, &b, next_page, self.settings.storage_directory.clone());
                                    return Task::batch(vec![scroll_task, fetch_task]);
                                }
                            }
                    }
                    AppCommand::PrevPage => {
                        if let Some(tab) = self.tab_tree.get_active_tab()
                            && let TabKind::Board { board_code, page, site } = &tab.kind
                                && *page > 1 {
                                    let prev_page = *page - 1;
                                    let b = board_code.clone();
                                    let s = site.clone();
                                    if let Some(active_id) = self.tab_tree.active_tab_id {
                                        let title = if prev_page == 1 {
                                            format!("/{}/ - Index", b)
                                        } else {
                                            format!("/{}/ - Page {}", b, prev_page)
                                        };
                                        self.tab_tree.rename_tab(active_id, title);
                                        if let Some(node) = self.tab_tree.get_node_mut(active_id) {
                                            node.kind = TabKind::Board {
                                                board_code: b.clone(),
                                                page: prev_page,
                                                site: s,
                                            };
                                        }
                                        let state = self.tab_states.entry(active_id).or_default();
                                        state.focused_idx = 0;
                                        state.scroll_y = 0.0;
                                    }
                                    self.is_refreshing = true;
                                    if let Some(t_id) = self.tab_tree.active_tab_id {
                                        let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                        let fetch_task = Self::fetch_board(t_id, &b, prev_page, self.settings.storage_directory.clone());
                                        return Task::batch(vec![scroll_task, fetch_task]);
                                    }
                                }
                    }
                    AppCommand::OpenSearch => {
                        self.is_search_open = true;
                        return focus(Id::new(BOTTOM_SEARCH_INPUT_ID));
                    }
                    AppCommand::FindNext => {
                        return self.navigate_search_match(true);
                    }
                    AppCommand::FindPrev => {
                        return self.navigate_search_match(false);
                    }
                    AppCommand::RenameActiveTab => {
                        if let Some(id) = self.tab_tree.active_tab_id
                            && let Some(node) = self.tab_tree.get_node(id) {
                                self.renaming_tab = Some(id);
                                self.renaming_title = node.title.clone();
                                self.context_menu_tab = None;
                                return focus(Id::new(TAB_RENAME_INPUT_ID));
                            }
                    }
                    AppCommand::FocusUrlInput => {
                        self.sidebar_visible = true;
                        return focus(Id::new(SIDEBAR_URL_INPUT_ID));
                    }
                    AppCommand::FocusFilterInput => {
                        self.is_search_open = false;
                        return focus(Id::new(crate::iced_ui::components::toolbar::FILTER_POSTS_INPUT_ID));
                    }
                    AppCommand::OpenSettings => {
                        self.is_settings_open = true;
                        self.settings_storage_input = self.settings.storage_directory.to_string_lossy().to_string();
                        self.settings_status_message = None;
                        return Task::none();
                    }
                    AppCommand::CloseOverlay => {
                        if self.is_settings_open {
                            self.is_settings_open = false;
                            self.settings_status_message = None;
                            return Task::none();
                        }
                        if self.renaming_tab.is_some() {
                            self.renaming_tab = None;
                            self.renaming_title.clear();
                            return Task::none();
                        }
                        if self.context_menu_tab.is_some() {
                            self.context_menu_tab = None;
                            return Task::none();
                        }
                        if self.dragged_tab.is_some() {
                            self.dragged_tab = None;
                            self.drop_target = None;
                            return Task::none();
                        }
                        let was_search_open = self.is_search_open;
                        self.is_search_open = false;
                        if let Some(player) = &self.video_player {
                            let _ = player.stop();
                        }
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            state.in_page_search_highlight = false;
                            if !was_search_open {
                                state.expanded_media.clear();
                                if state.view_mode != ThreadViewMode::All {
                                    state.view_mode = ThreadViewMode::All;
                                }
                            }
                        }
                    }
                    AppCommand::IncreaseFontSize => {
                        let cur = self.settings.post_font_scale;
                        self.settings.post_font_scale = ((cur + 0.1).min(2.5) * 10.0).round() / 10.0;
                        let _ = self.settings.save();
                    }
                    AppCommand::DecreaseFontSize => {
                        let cur = self.settings.post_font_scale;
                        self.settings.post_font_scale = ((cur - 0.1).max(0.6) * 10.0).round() / 10.0;
                        let _ = self.settings.save();
                    }
                    AppCommand::ResetFontSize => {
                        self.settings.post_font_scale = 1.0;
                        let _ = self.settings.save();
                    }
                    AppCommand::TogglePostNesting => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(tab) = self.tab_tree.get_active_tab() {
                                match &tab.kind {
                                    TabKind::Thread { .. } => {
                                        if let Some(thread) = &state.thread_data
                                            && let Some(post) = thread.posts.get(state.focused_idx) {
                                                let post_no = post.no;
                                                let has_nested = state.nested_quotes.iter().any(|(p, _)| p.first() == Some(&post_no));

                                                if has_nested {
                                                    state.nested_quotes.retain(|(p, _)| p.first() != Some(&post_no));
                                                    state.expanded_media.retain(|p| p == &vec![post_no] || p.first() != Some(&post_no));
                                                    state.comment_contents.retain(|p, _| p == &vec![post_no] || p.first() != Some(&post_no));
                                                } else {
                                                    let mut targets = Vec::new();

                                                    for reply_no in thread.replies_to(post_no) {
                                                        if reply_no != post_no && thread.find_post(reply_no).is_some() && !targets.contains(&reply_no) {
                                                            targets.push(reply_no);
                                                        }
                                                    }

                                                    for target in post.extract_quote_targets() {
                                                        if let QuoteTarget::Local(q_no) = target
                                                            && q_no != post_no && thread.find_post(q_no).is_some() && !targets.contains(&q_no) {
                                                                targets.push(q_no);
                                                            }
                                                    }

                                                    targets.sort_unstable();
                                                    for target_no in targets {
                                                        state.nested_quotes.push((vec![post_no], target_no));
                                                    }
                                                    state.ensure_comment_contents();
                                                }
                                            }
                                    }
                                    TabKind::Container => {
                                        if let Some(item) = state.merged_posts.get(state.focused_idx) {
                                            let post_no = item.post.no;
                                            let has_nested = state.nested_quotes.iter().any(|(p, _)| p.first() == Some(&post_no));

                                            if has_nested {
                                                state.nested_quotes.retain(|(p, _)| p.first() != Some(&post_no));
                                                state.expanded_media.retain(|p| p == &vec![post_no] || p.first() != Some(&post_no));
                                                state.comment_contents.retain(|p, _| p == &vec![post_no] || p.first() != Some(&post_no));
                                            } else {
                                                let mut targets = Vec::new();

                                                for other in &state.merged_posts {
                                                    for target in other.post.extract_quote_targets() {
                                                        if let QuoteTarget::Local(q_no) = target
                                                            && q_no == post_no && other.post.no != post_no && !targets.contains(&other.post.no) {
                                                                targets.push(other.post.no);
                                                            }
                                                    }
                                                }

                                                for target in item.post.extract_quote_targets() {
                                                    if let QuoteTarget::Local(q_no) = target
                                                        && q_no != post_no && !targets.contains(&q_no) {
                                                            targets.push(q_no);
                                                        }
                                                }

                                                targets.sort_unstable();
                                                for target_no in targets {
                                                    state.nested_quotes.push((vec![post_no], target_no));
                                                }
                                                state.ensure_comment_contents();
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    AppCommand::ScrollViewUp => {
                        return self.scroll_active_view(-80.0);
                    }
                    AppCommand::ScrollViewDown => {
                        return self.scroll_active_view(80.0);
                    }
                    AppCommand::ScrollViewPageUp => {
                        let page_delta = if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            -(state.viewport_height * 0.85).max(200.0)
                        } else {
                            -500.0
                        };
                        return self.scroll_active_view(page_delta);
                    }
                    AppCommand::ScrollViewPageDown => {
                        let page_delta = if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            (state.viewport_height * 0.85).max(200.0)
                        } else {
                            500.0
                        };
                        return self.scroll_active_view(page_delta);
                    }
                }
                Task::none()
            }
            Message::Sidebar(sidebar_msg) => match sidebar_msg {
                SidebarMessage::TabSelected(tab_id) => {
                    self.tab_tree.select_tab(tab_id);
                    self.switch_to_active_tab()
                }
                SidebarMessage::UrlInputChanged(val) => {
                    self.sidebar_url_input = val;
                    Task::none()
                }
                SidebarMessage::UrlSubmitted => {
                    if let Some(target) = parse_target_url(&self.sidebar_url_input) {
                        self.sidebar_url_input.clear();
                        let parent_id = self.tab_tree.active_tab_id;
                        match target {
                            ParsedTarget::Board { board_code } => {
                                let tab_id = self.tab_tree.add_tab(
                                    parent_id,
                                    format!("/{}/ - Board", board_code),
                                    TabKind::board(board_code.clone(), "4chan".to_string()),
                                );
                                self.tab_tree.select_tab(tab_id);
                                self.is_refreshing = true;
                                return Self::fetch_board(tab_id, &board_code, 1, self.settings.storage_directory.clone());
                            }
                            ParsedTarget::Thread { board_code, thread_no } => {
                                let tab_id = self.tab_tree.add_tab(
                                    parent_id,
                                    format!("/{}/ - #{}", board_code, thread_no),
                                    TabKind::thread(board_code.clone(), thread_no, "".to_string(), "4chan".to_string()),
                                );
                                self.tab_tree.select_tab(tab_id);
                                self.is_refreshing = true;
                                return Self::fetch_thread(tab_id, &board_code, thread_no, self.settings.storage_directory.clone());
                            }
                        }
                    }
                    Task::none()
                }
                SidebarMessage::OpenArchives => {
                    let archived = list_archived_threads(&self.settings.storage_directory);
                    let parent_id = self.tab_tree.active_tab_id;
                    if let Some(first) = archived.first() {
                        let tab_id = self.tab_tree.add_tab(
                            parent_id,
                            format!("/{}/ - #{}", first.board, first.thread_no),
                            TabKind::thread(first.board.clone(), first.thread_no, "".to_string(), "4chan".to_string()),
                        );
                        self.tab_tree.select_tab(tab_id);
                        self.is_refreshing = true;
                        return Self::fetch_thread(tab_id, &first.board, first.thread_no, self.settings.storage_directory.clone());
                    }
                    Task::none()
                }
                SidebarMessage::OpenSettings => {
                    self.is_settings_open = true;
                    self.settings_storage_input = self.settings.storage_directory.to_string_lossy().to_string();
                    self.settings_status_message = None;
                    Task::none()
                }
                SidebarMessage::DragStarted(id) => {
                    self.dragged_tab = Some(id);
                    self.drop_target = None;
                    Task::none()
                }
                SidebarMessage::DragOver(target) => {
                    if let Some(dragged_id) = self.dragged_tab
                        && (target.position == DropPosition::RootEnd
                            || (dragged_id != target.target_id && !self.tab_tree.is_descendant(dragged_id, target.target_id)))
                        {
                            self.drop_target = Some(target);
                        }
                    Task::none()
                }
                SidebarMessage::DragLeave => {
                    self.drop_target = None;
                    Task::none()
                }
                SidebarMessage::Drop => {
                    if let Some(dragged_id) = self.dragged_tab
                        && let Some(drop_target) = self.drop_target {
                            match drop_target.position {
                                DropPosition::Before => {
                                    self.tab_tree.drop_before(dragged_id, drop_target.target_id);
                                }
                                DropPosition::Into => {
                                    self.tab_tree.drop_into(dragged_id, drop_target.target_id);
                                }
                                DropPosition::After => {
                                    self.tab_tree.drop_after(dragged_id, drop_target.target_id);
                                }
                                DropPosition::RootEnd => {
                                    self.tab_tree.move_to_root_end(dragged_id);
                                }
                            }
                            let _ = self.tab_tree.save_session();
                        }
                    self.dragged_tab = None;
                    self.drop_target = None;
                    Task::none()
                }
                SidebarMessage::CancelDrag => {
                    self.dragged_tab = None;
                    self.drop_target = None;
                    Task::none()
                }
                SidebarMessage::MoveTabUp(id) => {
                    self.context_menu_tab = None;
                    self.tab_tree.move_up(id);
                    let _ = self.tab_tree.save_session();
                    Task::none()
                }
                SidebarMessage::MoveTabDown(id) => {
                    self.context_menu_tab = None;
                    self.tab_tree.move_down(id);
                    let _ = self.tab_tree.save_session();
                    Task::none()
                }
                SidebarMessage::IncreaseIndent(id) => {
                    self.context_menu_tab = None;
                    self.tab_tree.increase_indent(id);
                    let _ = self.tab_tree.save_session();
                    Task::none()
                }
                SidebarMessage::DecreaseIndent(id) => {
                    self.context_menu_tab = None;
                    self.tab_tree.decrease_indent(id);
                    let _ = self.tab_tree.save_session();
                    Task::none()
                }
                SidebarMessage::TabContextMenu(id) => {
                    self.context_menu_tab = if self.context_menu_tab == Some(id) {
                        None
                    } else {
                        Some(id)
                    };
                    Task::none()
                }
                SidebarMessage::CloseContextMenu => {
                    self.context_menu_tab = None;
                    Task::none()
                }
                SidebarMessage::CloseTab(id) => {
                    self.context_menu_tab = None;
                    if self.renaming_tab == Some(id) {
                        self.renaming_tab = None;
                        self.renaming_title.clear();
                    }
                    if self.dragged_tab == Some(id) {
                        self.dragged_tab = None;
                        self.drop_target = None;
                    }
                    let was_active = self.tab_tree.active_tab_id == Some(id);
                    self.tab_tree.remove_tab(id);
                    let _ = self.tab_tree.save_session();
                    if was_active
                        && let Some(next_tab) = self.tab_tree.flatten_visible().first() {
                            let next_id = next_tab.id;
                            self.tab_tree.select_tab(next_id);
                            return self.switch_to_active_tab();
                        }
                    Task::none()
                }
                SidebarMessage::StartRename(id) => {
                    self.context_menu_tab = None;
                    if let Some(node) = self.tab_tree.get_node(id) {
                        self.renaming_tab = Some(id);
                        self.renaming_title = node.title.clone();
                        return focus(Id::new(TAB_RENAME_INPUT_ID));
                    }
                    Task::none()
                }
                SidebarMessage::RenameInputChanged(val) => {
                    self.renaming_title = val;
                    Task::none()
                }
                SidebarMessage::RenameSubmitted => {
                    if let Some(id) = self.renaming_tab {
                        let trimmed = self.renaming_title.trim();
                        if !trimmed.is_empty() {
                            self.tab_tree.rename_tab(id, trimmed.to_string());
                            let _ = self.tab_tree.save_session();
                        }
                    }
                    self.renaming_tab = None;
                    self.renaming_title.clear();
                    Task::none()
                }
                SidebarMessage::CancelRename => {
                    self.renaming_tab = None;
                    self.renaming_title.clear();
                    Task::none()
                }
            },
            Message::TabSelected(tab_id) => {
                self.context_menu_tab = None;
                self.tab_tree.select_tab(tab_id);
                self.switch_to_active_tab()
            }
            Message::SidebarResizeStarted => {
                self.is_resizing_sidebar = true;
                Task::none()
            }
            Message::SidebarResized(x) => {
                if self.is_resizing_sidebar {
                    self.settings.sidebar_width = x.clamp(140.0, 700.0);
                }
                Task::none()
            }
            Message::SidebarResizeEnded => {
                self.is_resizing_sidebar = false;
                let _ = self.settings.save();
                Task::none()
            }
            Message::SidebarResizeReset => {
                self.settings.sidebar_width = 250.0;
                let _ = self.settings.save();
                Task::none()
            }
            Message::OpenSettings => {
                self.is_settings_open = true;
                self.settings_storage_input = self.settings.storage_directory.to_string_lossy().to_string();
                self.settings_status_message = None;
                self.settings_keybind_inputs.clear();
                for (action, chords) in &self.settings.keybinds {
                    self.settings_keybind_inputs.insert(action.clone(), chords.join(", "));
                }
                Task::none()
            }
            Message::CloseSettings => {
                self.is_settings_open = false;
                self.settings_status_message = None;
                Task::none()
            }
            Message::ThemeSelected(theme) => {
                self.settings.theme = theme;
                if self.settings.theme == "custom" && self.settings.custom_colors.is_none() {
                    self.settings.custom_colors = Some(crate::model::settings::CustomColors::from_palette(&self.active_palette));
                }
                self.active_palette = self.settings.resolve_palette();
                let _ = self.settings.save();
                Task::none()
            }
            Message::CustomColorInputChanged { field, value } => {
                if self.settings.custom_colors.is_none() {
                    self.settings.custom_colors = Some(crate::model::settings::CustomColors::from_palette(&self.active_palette));
                }
                if let Some(colors) = &mut self.settings.custom_colors {
                    match field.as_str() {
                        "bg_base" => colors.bg_base = value,
                        "bg_surface" => colors.bg_surface = value,
                        "bg_card" => colors.bg_card = value,
                        "bg_card_alt" => colors.bg_card_alt = value,
                        "bg_card_hover" => colors.bg_card_hover = value,
                        "bg_input" => colors.bg_input = value,
                        "bg_input_alt" => colors.bg_input_alt = value,
                        "border_color" => colors.border_color = value,
                        "border_subtle" => colors.border_subtle = value,
                        "accent" => colors.accent = value,
                        "accent_hover" => colors.accent_hover = value,
                        "accent_green" => colors.accent_green = value,
                        "accent_orange" => colors.accent_orange = value,
                        "danger" => colors.danger = value,
                        "danger_hover" => colors.danger_hover = value,
                        "text_primary" => colors.text_primary = value,
                        "text_secondary" => colors.text_secondary = value,
                        "text_muted" => colors.text_muted = value,
                        "match_highlight" => colors.match_highlight = value,
                        _ => {}
                    }
                }
                self.active_palette = self.settings.resolve_palette();
                let _ = self.settings.save();
                Task::none()
            }
            Message::ResetCustomColors(base) => {
                let palette = match base.to_lowercase().as_str() {
                    "light" => crate::iced_ui::theme::LIGHT_PALETTE,
                    _ => crate::iced_ui::theme::DARK_PALETTE,
                };
                self.settings.custom_colors = Some(crate::model::settings::CustomColors::from_palette(&palette));
                self.active_palette = self.settings.resolve_palette();
                let _ = self.settings.save();
                Task::none()
            }
            Message::SettingsStorageInputChanged(val) => {
                self.settings_storage_input = val;
                Task::none()
            }
            Message::SaveStorageDirectory => {
                let trimmed = self.settings_storage_input.trim();
                if !trimmed.is_empty() {
                    let new_dir = PathBuf::from(trimmed);
                    let _ = std::fs::create_dir_all(&new_dir);
                    self.settings.storage_directory = new_dir.clone();
                    let _ = self.settings.save();
                    self.settings_status_message = Some(format!("✓ Saved & Active: {}", new_dir.display()));
                }
                Task::none()
            }
            Message::ResetStorageDirectoryToDefault => {
                let default_dir = AppSettings::default_storage_dir();
                self.settings_storage_input = default_dir.to_string_lossy().to_string();
                let _ = std::fs::create_dir_all(&default_dir);
                self.settings.storage_directory = default_dir.clone();
                let _ = self.settings.save();
                self.settings_status_message = Some(format!("✓ Reset to Default: {}", default_dir.display()));
                Task::none()
            }
            Message::OpenStorageDirectoryInFileManager => {
                let _ = std::fs::create_dir_all(&self.settings.storage_directory);
                let _ = crate::iced_ui::video::open_native_player(&self.settings.storage_directory.to_string_lossy());
                Task::none()
            }
            Message::ToggleSettingsAutoArchive => {
                self.settings.auto_archive = !self.settings.auto_archive;
                let _ = self.settings.save();
                Task::none()
            }
            Message::ToggleSettingsAutoUpdate => {
                self.settings.auto_update_threads = !self.settings.auto_update_threads;
                let _ = self.settings.save();
                Task::none()
            }
            Message::IncreaseFontSize => {
                let cur = self.settings.post_font_scale;
                self.settings.post_font_scale = ((cur + 0.1).min(2.5) * 10.0).round() / 10.0;
                let _ = self.settings.save();
                Task::none()
            }
            Message::DecreaseFontSize => {
                let cur = self.settings.post_font_scale;
                self.settings.post_font_scale = ((cur - 0.1).max(0.6) * 10.0).round() / 10.0;
                let _ = self.settings.save();
                Task::none()
            }
            Message::ResetFontSize => {
                self.settings.post_font_scale = 1.0;
                let _ = self.settings.save();
                Task::none()
            }
            Message::ResetKeybindsToDefault => {
                self.settings.keybinds = crate::model::command::default_keybinds();
                self.settings_keybind_inputs.clear();
                for (action, chords) in &self.settings.keybinds {
                    self.settings_keybind_inputs.insert(action.clone(), chords.join(", "));
                }
                let _ = self.settings.save();
                self.settings_status_message = Some("✓ Keybindings reset to defaults".to_string());
                Task::none()
            }
            Message::UpdateActionKeybinds { action, keys_str } => {
                self.settings_keybind_inputs.insert(action.clone(), keys_str.clone());

                let keys: Vec<String> = keys_str
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();

                for (other_action, other_keys) in self.settings.keybinds.iter_mut() {
                    if other_action != &action {
                        other_keys.retain(|k| {
                            let other_chord = crate::model::command::KeybindChord::parse(k);
                            !keys.iter().any(|new_k| crate::model::command::KeybindChord::parse(new_k) == other_chord)
                        });
                    }
                }

                self.settings.keybinds.insert(action, keys);
                let _ = self.settings.save();
                Task::none()
            }
            Message::NavigateBack => Task::none(),
            Message::NavigateForward => Task::none(),
            Message::RefreshCurrentTab => self.manual_refresh_active_tab(),
            Message::BoardLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(data) = result {
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.board_data = Some(data);
                    state.ensure_comment_contents();
                    state.scroll_y = 0.0;
                    state.focused_idx = 0;
                    return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                }
                Task::none()
            }
            Message::ThreadLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(remote_thread) = result {
                    let state = self.tab_states.entry(tab_id).or_default();
                    let prev_opt = state.thread_data.as_ref().map(|t| t.posts.len());
                    let new_total = remote_thread.posts.len();

                    if let Some(target_post) = state.pending_target_post.take()
                        && let Some(idx) = remote_thread.posts.iter().position(|p| p.no == target_post) {
                            state.focused_idx = idx;
                            let target_id = post_card_id(target_post);
                            state.thread_data = Some(remote_thread);
                            state.ensure_comment_contents();
                            return iced::advanced::widget::operate(find_bounds(target_id))
                                .map(|placement| Message::PostBoundsResolved {
                                    placement,
                                    is_nav_down: false,
                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                });
                        }

                    if let Some(prev) = prev_opt {
                        let new_posts = new_total.saturating_sub(prev);
                        if new_posts > 0 {
                            let is_active = self.tab_tree.active_tab_id == Some(tab_id);
                            let was_at_bottom = is_active
                                && (state.focused_idx + 1 >= prev
                                    || (state.content_height > 0.0
                                        && state.scroll_y + state.viewport_height >= state.content_height - 60.0));

                            if was_at_bottom {
                                state.unread_count = 0;
                                if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                    node.unread_count = 0;
                                }
                                state.focused_idx = new_total.saturating_sub(1);
                            } else {
                                state.unread_count += new_posts;
                                if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                    node.unread_count += new_posts;
                                }
                            }
                        }
                    } else {
                        state.unread_count = 0;
                    }

                    state.thread_data = Some(remote_thread);
                    state.ensure_comment_contents();
                }
                Task::none()
            }
            Message::MergedLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(posts) = result {
                    self.tab_states.entry(tab_id).or_default().merged_posts = posts;
                }
                Task::none()
            }
            Message::Board(board_msg) => match board_msg {
                BoardMessage::OpenThread { board_code, thread_no, title } => {
                    let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
                        TabKind::Thread { board_code: b, thread_no: t, .. } if b == &board_code && *t == thread_no => Some(*tid),
                        _ => None,
                    });

                    if let Some(existing_tab_id) = existing {
                        self.tab_tree.select_tab(existing_tab_id);
                        self.switch_to_active_tab()
                    } else {
                        let parent_id = self.tab_tree.active_tab_id;
                        let tab_id = self.tab_tree.add_tab(
                            parent_id,
                            title,
                            TabKind::thread(board_code.clone(), thread_no, "".to_string(), "4chan".to_string()),
                        );
                        self.tab_states.entry(tab_id).or_default();
                        self.tab_tree.select_tab(tab_id);
                        self.is_refreshing = true;
                        Self::fetch_thread(tab_id, &board_code, thread_no, self.settings.storage_directory.clone())
                    }
                }
                BoardMessage::FilterChanged(q) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().search_filter = q;
                    }
                    Task::none()
                }
                BoardMessage::ThreadFocused(idx) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().focused_idx = idx;
                    }
                    Task::none()
                }
                BoardMessage::ToggleExpandMedia(post_no) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        if let Some(tab) = self.tab_tree.get_active_tab()
                            && let TabKind::Board { board_code, .. } = &tab.kind
                            && let Some(index) = &state.board_data {
                                let target_post_and_thread = index.threads.iter().find_map(|t| {
                                    if let Some(op) = t.op() && op.no == post_no {
                                        Some((op.clone(), op.no))
                                    } else if let Some(reply) = t.replies().iter().find(|r| r.no == post_no) {
                                        Some((reply.clone(), t.op().map(|o| o.no).unwrap_or(post_no)))
                                    } else {
                                        None
                                    }
                                });

                                if let Some((p, t_no)) = target_post_and_thread
                                    && p.has_file() {
                                        let b_code = board_code.clone();
                                        let post_cloned = p.clone();
                                        if p.is_video() {
                                            let s_dir = self.settings.storage_directory.clone();
                                            return Task::perform(
                                                download_and_open_video(s_dir, b_code, t_no, post_cloned),
                                                move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                    tab_id: id,
                                                    post_no: p_no,
                                                    result,
                                                },
                                            );
                                        }

                                        let path = vec![p.no];
                                        if state.expanded_media.contains(&path) {
                                            state.expanded_media.retain(|no| no != &path);
                                            return Task::perform(
                                                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                move |_| Message::CheckMediaExpandedBounds(path),
                                            );
                                        } else {
                                            state.expanded_media.push(path.clone());
                                            let mut tasks = Vec::new();
                                            tasks.push(Task::perform(
                                                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                move |_| Message::CheckMediaExpandedBounds(path),
                                            ));

                                            let s_dir = self.settings.storage_directory.clone();
                                            let b_code_cloned = b_code.clone();
                                            tasks.push(Task::perform(
                                                download_thread_post_original(s_dir, b_code_cloned, t_no, post_cloned),
                                                move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                    tab_id: id,
                                                    post_no: p_no,
                                                    result,
                                                },
                                            ));

                                            return Task::batch(tasks);
                                        }
                                    }
                            }
                    }
                    Task::none()
                }
                BoardMessage::CommentAction { path, post_no: _, action } => {
                    match action {
                        iced::widget::text_editor::Action::Click(_) => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                if let Some(top_no) = path.first()
                                    && let Some(index) = &state.board_data
                                    && let Some(idx) = index.threads.iter().position(|t| t.op().map(|op| op.no == *top_no).unwrap_or(false)) {
                                        state.focused_idx = idx;
                                    }
                                if let Some(content) = state.comment_contents.get_mut(&path) {
                                    content.perform(action);
                                }
                            }
                        }
                        iced::widget::text_editor::Action::Scroll { lines } => {
                            let delta = (lines as f32) * 24.0;
                            return scroll_by(
                                Id::new(BOARD_SCROLLABLE_ID),
                                AbsoluteOffset { x: 0.0, y: delta },
                            );
                        }
                        iced::widget::text_editor::Action::Edit(_) => {}
                        action => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                if let Some(content) = state.comment_contents.get_mut(&path) {
                                    content.perform(action);
                                }
                            }
                        }
                    }
                    Task::none()
                }
                BoardMessage::Scrolled(viewport) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.scroll_y = viewport.absolute_offset().y;
                        state.viewport_y = viewport.bounds().y;
                        state.viewport_height = viewport.bounds().height;
                        state.viewport_width = viewport.bounds().width;
                        state.content_height = viewport.content_bounds().height;
                    }
                    Task::none()
                }
                BoardMessage::NextPage => {
                    if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Board { board_code, page, site } = &tab.kind {
                            let next_page = *page + 1;
                            let b = board_code.clone();
                            let s = site.clone();
                            if let Some(active_id) = self.tab_tree.active_tab_id {
                                self.tab_tree.rename_tab(active_id, format!("/{}/ - Page {}", b, next_page));
                                if let Some(node) = self.tab_tree.get_node_mut(active_id) {
                                    node.kind = TabKind::Board {
                                        board_code: b.clone(),
                                        page: next_page,
                                        site: s,
                                    };
                                }
                                let state = self.tab_states.entry(active_id).or_default();
                                state.focused_idx = 0;
                                state.scroll_y = 0.0;
                                self.is_refreshing = true;
                                let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                let fetch_task = Self::fetch_board(active_id, &b, next_page, self.settings.storage_directory.clone());
                                return Task::batch(vec![scroll_task, fetch_task]);
                            }
                        }
                    Task::none()
                }
                BoardMessage::PrevPage => {
                    if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Board { board_code, page, site } = &tab.kind
                            && *page > 1 {
                                let prev_page = *page - 1;
                                let b = board_code.clone();
                                let s = site.clone();
                                if let Some(active_id) = self.tab_tree.active_tab_id {
                                    let title = if prev_page == 1 {
                                        format!("/{}/ - Index", b)
                                    } else {
                                        format!("/{}/ - Page {}", b, prev_page)
                                    };
                                    self.tab_tree.rename_tab(active_id, title);
                                    if let Some(node) = self.tab_tree.get_node_mut(active_id) {
                                        node.kind = TabKind::Board {
                                            board_code: b.clone(),
                                            page: prev_page,
                                            site: s,
                                        };
                                    }
                                    let state = self.tab_states.entry(active_id).or_default();
                                    state.focused_idx = 0;
                                    state.scroll_y = 0.0;
                                    self.is_refreshing = true;
                                    let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                    let fetch_task = Self::fetch_board(active_id, &b, prev_page, self.settings.storage_directory.clone());
                                    return Task::batch(vec![scroll_task, fetch_task]);
                                }
                            }
                    Task::none()
                }
                BoardMessage::Refresh => {
                    self.manual_refresh_active_tab()
                }
            },
            Message::Thread(thread_msg) => match thread_msg {
                ThreadMessage::ViewModeChanged(mode) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        let is_toggling_on_images_only = mode == ThreadViewMode::ImagesOnly;
                        state.view_mode = mode;
                        if let Some(thread) = &state.thread_data
                            && !thread.posts.is_empty() {
                                if is_toggling_on_images_only
                                    && !is_post_visible(
                                        &thread.posts.get(state.focused_idx).cloned().unwrap_or_default(),
                                        ThreadViewMode::ImagesOnly,
                                        &state.search_filter,
                                    )
                                        && let Some(first_vis) = (state.focused_idx..thread.posts.len())
                                            .chain(0..state.focused_idx)
                                            .find(|&i| is_post_visible(&thread.posts[i], ThreadViewMode::ImagesOnly, &state.search_filter))
                                        {
                                            state.focused_idx = first_vis;
                                        }
                                let post_no = thread.posts[state.focused_idx.min(thread.posts.len() - 1)].no;
                                let target_id = post_card_id(post_no);
                                return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                    Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: true,
                                        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                    }
                                });
                            }
                    }
                    Task::none()
                }
                ThreadMessage::FilterChanged(q) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.search_filter = q;
                        if let Some(thread) = &state.thread_data
                            && !is_post_visible(&thread.posts.get(state.focused_idx).cloned().unwrap_or_default(), state.view_mode, &state.search_filter)
                                && let Some(first_vis) = (state.focused_idx..thread.posts.len())
                                    .chain(0..state.focused_idx)
                                    .find(|&i| is_post_visible(&thread.posts[i], state.view_mode, &state.search_filter))
                                {
                                    state.focused_idx = first_vis;
                                }
                    }
                    Task::none()
                }
                ThreadMessage::PostFocused(idx) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.focused_idx = idx;
                        if let Some(thread) = &state.thread_data
                            && idx + 1 >= thread.posts.len() {
                                state.unread_count = 0;
                                if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                    node.unread_count = 0;
                                }
                            }
                    }
                    Task::none()
                }
                ThreadMessage::Scrolled(viewport) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.scroll_y = viewport.absolute_offset().y;
                        state.viewport_y = viewport.bounds().y;
                        state.viewport_height = viewport.bounds().height;
                        state.viewport_width = viewport.bounds().width;
                        state.content_height = viewport.content_bounds().height;

                        if state.content_height > 0.0
                            && state.scroll_y + state.viewport_height >= state.content_height - 60.0
                        {
                            state.unread_count = 0;
                            if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                node.unread_count = 0;
                            }
                        }
                    }
                    Task::none()
                }
                ThreadMessage::JumpToNewPosts => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.unread_count = 0;
                        if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                            node.unread_count = 0;
                        }
                        if let Some(thread) = &state.thread_data {
                            state.focused_idx = thread.posts.len().saturating_sub(1);
                        }
                        return snap_to(
                            Id::new(THREAD_SCROLLABLE_ID),
                            RelativeOffset::END,
                        );
                    }
                    Task::none()
                }
                ThreadMessage::Refresh => {
                    self.manual_refresh_active_tab()
                }
                ThreadMessage::ToggleAutoUpdate => {
                    self.settings.auto_update_threads = !self.settings.auto_update_threads;
                    Task::none()
                }
                ThreadMessage::BackToBoard => {
                    if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Thread { board_code, .. } = &tab.kind {
                            let b = board_code.clone();
                            let tab_id = self.tab_tree.add_tab(
                                None,
                                format!("/{}/ - Board", b),
                                TabKind::board(b.clone(), "4chan".to_string()),
                            );
                            self.tab_tree.select_tab(tab_id);
                            self.is_refreshing = true;
                            return Self::fetch_board(tab_id, &b, 1, self.settings.storage_directory.clone());
                        }
                    Task::none()
                }
                ThreadMessage::ToggleExpandMedia(path) => {
                    let p_no = *path.last().unwrap_or(&0);
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        if let Some(tab) = self.tab_tree.get_active_tab()
                            && let TabKind::Thread { board_code, thread_no, .. } = &tab.kind
                                && let Some(thread) = &state.thread_data
                                    && let Some(post) = thread.posts.iter().find(|p| p.no == p_no)
                                        && post.is_video() {
                                            let s_dir = self.settings.storage_directory.clone();
                                            let b_code_cloned = board_code.clone();
                                            let t_no = *thread_no;
                                            let post_cloned = post.clone();
                                            return Task::perform(
                                                download_and_open_video(s_dir, b_code_cloned, t_no, post_cloned),
                                                move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                    tab_id: id,
                                                    post_no: p_no,
                                                    result,
                                                },
                                            );
                                        }

                        if state.expanded_media.contains(&path) {
                            state.expanded_media.retain(|no| no != &path);
                            let check_path = path;
                            return Task::perform(
                                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                move |_| Message::CheckMediaExpandedBounds(check_path),
                            );
                        } else {
                            state.expanded_media.push(path.clone());
                            let mut tasks = Vec::new();
                            let check_path = path;
                            tasks.push(Task::perform(
                                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                move |_| Message::CheckMediaExpandedBounds(check_path),
                            ));

                            if let Some(tab) = self.tab_tree.get_active_tab()
                                && let TabKind::Thread { board_code, thread_no, .. } = &tab.kind
                                    && let Some(thread) = &state.thread_data
                                        && let Some(post) = thread.posts.iter().find(|p| p.no == p_no).cloned() {
                                            let s_dir = self.settings.storage_directory.clone();
                                            let b_code_cloned = board_code.clone();
                                            let t_no = *thread_no;
                                            tasks.push(Task::perform(
                                                download_thread_post_original(s_dir, b_code_cloned, t_no, post),
                                                move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                    tab_id: id,
                                                    post_no: p_no,
                                                    result,
                                                },
                                            ));
                                        }
                            return Task::batch(tasks);
                        }
                    }
                    Task::none()
                }
                ThreadMessage::RequestLoadGif(path) => {
                    if !self.gif_cache.contains_key(&path) {
                        return Task::perform(
                            async move { (path.clone(), crate::iced_ui::gif::GifAnimation::load_from_file(&path)) },
                            |(path, animation)| Message::GifLoaded { path, animation },
                        );
                    }
                    Task::none()
                }
                ThreadMessage::PlayVideo(url) => {
                    if let Some(player) = &self.video_player {
                        let _ = player.play(&url);
                    }
                    Task::none()
                }
                ThreadMessage::StopVideo => {
                    if let Some(player) = &self.video_player {
                        let _ = player.stop();
                    }
                    Task::none()
                }
                ThreadMessage::CloseOverlay => {
                    if let Some(player) = &self.video_player {
                        let _ = player.stop();
                    }
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().expanded_media.clear();
                    }
                    Task::none()
                }
                ThreadMessage::BacklinkClicked(_) => Task::none(),
                ThreadMessage::QuoteLeftClicked { path, target } => {
                    match target {
                        QuoteTarget::Local(quoted_no) => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                let pair = (path.clone(), quoted_no);
                                if state.nested_quotes.contains(&pair) {
                                    let mut prefix = path;
                                    prefix.push(quoted_no);
                                    state.nested_quotes.retain(|(p, q)| !p.starts_with(&prefix) && !(p == &pair.0 && q == &pair.1));
                                    state.expanded_media.retain(|p| !p.starts_with(&prefix));
                                    state.comment_contents.retain(|p, _| !p.starts_with(&prefix));
                                } else {
                                    state.nested_quotes.push(pair);
                                    state.ensure_comment_contents();
                                }
                            }
                            Task::none()
                        }
                        QuoteTarget::CrossThread { board_code, thread_no, post_no } => {
                            self.open_cross_thread_tab(board_code, thread_no, post_no)
                        }
                        QuoteTarget::CrossBoard(board_code) => {
                            self.open_cross_board_tab(board_code)
                        }
                    }
                }
                ThreadMessage::CommentAction { path, post_no: _, action } => {
                    match action {
                        iced::widget::text_editor::Action::Click(_) => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                if let Some(top_no) = path.first()
                                    && let Some(thread) = &state.thread_data
                                        && let Some(idx) = thread.posts.iter().position(|p| p.no == *top_no) {
                                            state.focused_idx = idx;
                                        }
                                if let Some(content) = state.comment_contents.get_mut(&path) {
                                    content.perform(action);
                                    let cursor = content.cursor();
                                    if let Some(line) = content.line(cursor.position.line)
                                        && let Some(target) = crate::model::api::quote_target_at_col(&line.text, cursor.position.column) {
                                            return self.update(Message::Thread(ThreadMessage::QuoteLeftClicked {
                                                path,
                                                target,
                                            }));
                                        }
                                }
                            }
                        }
                        iced::widget::text_editor::Action::Scroll { lines } => {
                            let delta = (lines as f32) * 24.0;
                            return scroll_by(
                                Id::new(THREAD_SCROLLABLE_ID),
                                AbsoluteOffset { x: 0.0, y: delta },
                            );
                        }
                        iced::widget::text_editor::Action::Edit(_) => {}
                        action => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                if let Some(content) = state.comment_contents.get_mut(&path) {
                                    content.perform(action);
                                }
                            }
                        }
                    }
                    Task::none()
                }
                ThreadMessage::QuoteRightClicked { target } => {
                    match target {
                        QuoteTarget::Local(quoted_no) => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                if let Some(thread) = &state.thread_data
                                    && let Some(idx) = thread.posts.iter().position(|p| p.no == quoted_no) {
                                        state.focused_idx = idx;
                                        let target_id = post_card_id(quoted_no);
                                        return iced::advanced::widget::operate(find_bounds(target_id))
                                            .map(|placement| Message::PostBoundsResolved {
                                                placement,
                                                is_nav_down: false,
                                                scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                            });
                                    }
                            }
                            Task::none()
                        }
                        QuoteTarget::CrossThread { board_code, thread_no, post_no } => {
                            self.open_cross_thread_tab(board_code, thread_no, post_no)
                        }
                        QuoteTarget::CrossBoard(board_code) => {
                            self.open_cross_board_tab(board_code)
                        }
                    }
                }
            },
            Message::Container(container_msg) => match container_msg {
                ContainerMessage::FilterChanged(q) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().search_filter = q;
                    }
                    Task::none()
                }
                ContainerMessage::Refresh => {
                    self.manual_refresh_active_tab()
                }
                ContainerMessage::PostFocused(idx) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().focused_idx = idx;
                    }
                    Task::none()
                }
                ContainerMessage::ToggleExpandMedia(post_no) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        let path = vec![post_no];
                        if state.expanded_media.contains(&path) {
                            state.expanded_media.retain(|p| p != &path);
                            return Task::perform(
                                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                move |_| Message::CheckMediaExpandedBounds(path),
                            );
                        } else {
                            state.expanded_media.push(path.clone());
                            let mut tasks = Vec::new();
                            tasks.push(Task::perform(
                                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                move |_| Message::CheckMediaExpandedBounds(path),
                            ));

                            if let Some(item) = state.merged_posts.iter().find(|i| i.post.no == post_no)
                                && item.post.has_file() && !item.post.is_video() {
                                    let s_dir = self.settings.storage_directory.clone();
                                    let b_code = item.board_code.clone();
                                    let t_no = item.thread_no;
                                    let post_clone = item.post.clone();
                                    tasks.push(Task::perform(
                                        download_thread_post_original(s_dir, b_code, t_no, post_clone),
                                        move |(p_no, result)| Message::OriginalMediaDownloaded {
                                            tab_id: id,
                                            post_no: p_no,
                                            result,
                                        },
                                    ));
                                }
                            return Task::batch(tasks);
                        }
                    }
                    Task::none()
                }
                ContainerMessage::RequestLoadGif(path) => {
                    if !self.gif_cache.contains_key(&path) {
                        return Task::perform(
                            async move { (path.clone(), crate::iced_ui::gif::GifAnimation::load_from_file(&path)) },
                            |(path, animation)| Message::GifLoaded { path, animation },
                        );
                    }
                    Task::none()
                }
                ContainerMessage::OpenThread { board_code, thread_no, post_no } => {
                    self.open_cross_thread_tab(board_code, thread_no, Some(post_no))
                }
            },
            Message::SearchBar(search_msg) => match search_msg {
                SearchBarMessage::QueryChanged(q) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().in_page_search_query = q;
                    }
                    Task::none()
                }
                SearchBarMessage::Next => self.navigate_search_match(true),
                SearchBarMessage::Prev => self.navigate_search_match(false),
                SearchBarMessage::Submit => {
                    let nav_task = self.navigate_search_match(true);
                    let unfocus_task = iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus());
                    Task::batch(vec![nav_task, unfocus_task])
                }
                SearchBarMessage::ToggleHighlight => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.in_page_search_highlight = !state.in_page_search_highlight;
                    }
                    Task::none()
                }
                SearchBarMessage::Close => {
                    self.is_search_open = false;
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().in_page_search_highlight = false;
                    }
                    Task::none()
                }
            },
        }
    }

    fn navigate_search_match(&mut self, is_forward: bool) -> Task<Message> {
        let active_id = match self.tab_tree.active_tab_id {
            Some(id) => id,
            None => return Task::none(),
        };
        let state = self.tab_states.entry(active_id).or_default();
        let matches = state.matching_visible_post_indices();
        if matches.is_empty() {
            return Task::none();
        }

        let curr_focused = state.focused_idx;
        let target_idx = if is_forward {
            matches.iter().copied().find(|&i| i > curr_focused).unwrap_or(matches[0])
        } else {
            matches.iter().copied().rfind(|&i| i < curr_focused).unwrap_or(*matches.last().unwrap())
        };

        state.focused_idx = target_idx;

        if let Some(tab) = self.tab_tree.get_active_tab() {
            match &tab.kind {
                TabKind::Thread { .. } => {
                    if let Some(thread) = &state.thread_data
                        && let Some(p) = thread.posts.get(target_idx) {
                            let target_id = post_card_id(p.no);
                            return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                                Message::PostBoundsResolved {
                                    placement,
                                    is_nav_down: is_forward,
                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                }
                            });
                        }
                }
                TabKind::Container => {
                    if let Some(item) = state.merged_posts.get(target_idx) {
                        let target_id = container_post_card_id(item.post.no);
                        return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                            Message::PostBoundsResolved {
                                placement,
                                is_nav_down: is_forward,
                                scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                            }
                        });
                    }
                }
                TabKind::Board { .. } => {
                    if let Some(index) = &state.board_data
                        && let Some(thread) = index.threads.get(target_idx)
                            && let Some(op) = thread.op() {
                                let target_id = thread_card_id(op.no);
                                return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                                    Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: is_forward,
                                        scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                    }
                                });
                            }
                }
                _ => {}
            }
        }
        Task::none()
    }

    fn scroll_active_view(&mut self, delta: f32) -> Task<Message> {
        let active_id = match self.tab_tree.active_tab_id {
            Some(id) => id,
            None => return Task::none(),
        };
        let scroller_id = if let Some(tab) = self.tab_tree.get_active_tab() {
            match &tab.kind {
                TabKind::Thread { .. } => Id::new(THREAD_SCROLLABLE_ID),
                TabKind::Board { .. } => Id::new(BOARD_SCROLLABLE_ID),
                TabKind::Container => Id::new(CONTAINER_SCROLLABLE_ID),
                _ => return Task::none(),
            }
        } else {
            return Task::none();
        };

        let state = self.tab_states.entry(active_id).or_default();
        state.scroll_y = (state.scroll_y + delta).max(0.0);
        scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta })
    }

    /// Switches the active view to display the currently selected tab's content.
    /// Perfectly preserves all scroll, focus, view mode, search queries, and expanded media without reloading.
    fn switch_to_active_tab(&mut self) -> Task<Message> {
        let storage_dir = self.settings.storage_directory.clone();
        if let Some(tab) = self.tab_tree.get_active_tab() {
            let tab_id = tab.id;
            let state = self.tab_states.entry(tab_id).or_default();

            match &tab.kind {
                TabKind::Board { board_code, page, .. } => {
                    if state.board_data.is_some() {
                        self.is_refreshing = false;
                        return Task::none();
                    }
                    if let Some(cached_text) = load_cached_file(&storage_dir, board_code, &format!("index_page_{}.json", page))
                        && let Ok(index) = parse_index_page(&cached_text) {
                            state.board_data = Some(index);
                            state.ensure_comment_contents();
                            self.is_refreshing = false;
                            return Task::none();
                        }
                    self.is_refreshing = true;
                    return Self::fetch_board(tab_id, board_code, *page, storage_dir);
                }
                TabKind::Thread { board_code, thread_no, .. } => {
                    if state.thread_data.is_some() {
                        self.is_refreshing = false;
                        return Task::none();
                    }
                    if let Some(cached_text) = load_thread_archive(&storage_dir, board_code, *thread_no)
                        && let Ok(thread) = parse_thread(&cached_text) {
                            state.thread_data = Some(thread);
                            state.ensure_comment_contents();
                            self.is_refreshing = false;
                            return Task::none();
                        }
                    self.is_refreshing = true;
                    return Self::fetch_thread(tab_id, board_code, *thread_no, storage_dir);
                }
                TabKind::Container => {
                    if !state.merged_posts.is_empty() {
                        self.is_refreshing = false;
                        return Task::none();
                    }
                    self.is_refreshing = true;
                    return Self::fetch_container(tab_id, &self.tab_tree, tab.id, storage_dir);
                }
                _ => {
                    self.is_refreshing = false;
                }
            }
        }
        Task::none()
    }

    fn open_cross_thread_tab(&mut self, board_code: String, thread_no: u64, post_no: Option<u64>) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let target_post = post_no.unwrap_or(thread_no);

        // Check if thread tab already exists
        let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Thread { board_code: b, thread_no: t, .. } if b == &clean_board && *t == thread_no => Some(*tid),
            _ => None,
        });

        if let Some(existing_tab_id) = existing {
            self.tab_tree.select_tab(existing_tab_id);
            let state = self.tab_states.entry(existing_tab_id).or_default();
            if let Some(thread) = &state.thread_data {
                if let Some(idx) = thread.posts.iter().position(|p| p.no == target_post) {
                    state.focused_idx = idx;
                    let target_id = post_card_id(target_post);
                    return iced::advanced::widget::operate(find_bounds(target_id))
                        .map(|placement| Message::PostBoundsResolved {
                            placement,
                            is_nav_down: false,
                            scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                        });
                }
            } else {
                state.pending_target_post = Some(target_post);
            }
            return self.switch_to_active_tab();
        }

        // Open thread view of other thread as SIBLING tab in tree (same parent as current tab)
        let sibling_parent_id = self.tab_tree.get_active_tab().and_then(|t| t.parent_id);
        let title = format!("/{}/ - #{}", clean_board, thread_no);
        let tab_id = self.tab_tree.add_tab(
            sibling_parent_id,
            title,
            TabKind::thread(clean_board.clone(), thread_no, "".to_string(), "4chan".to_string()),
        );

        let state = self.tab_states.entry(tab_id).or_default();
        state.pending_target_post = Some(target_post);

        self.tab_tree.select_tab(tab_id);
        self.is_refreshing = true;
        Self::fetch_thread(tab_id, &clean_board, thread_no, self.settings.storage_directory.clone())
    }

    fn open_cross_board_tab(&mut self, board_code: String) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Board { board_code: b, .. } if b == &clean_board => Some(*tid),
            _ => None,
        });

        if let Some(existing_tab_id) = existing {
            self.tab_tree.select_tab(existing_tab_id);
            return self.switch_to_active_tab();
        }

        let sibling_parent_id = self.tab_tree.get_active_tab().and_then(|t| t.parent_id);
        let tab_id = self.tab_tree.add_tab(
            sibling_parent_id,
            format!("/{}/ - Board", clean_board),
            TabKind::board(clean_board.clone(), "4chan".to_string()),
        );
        self.tab_tree.select_tab(tab_id);
        self.is_refreshing = true;
        Self::fetch_board(tab_id, &clean_board, 1, self.settings.storage_directory.clone())
    }

    /// Triggers an explicit manual refresh from the network for the active tab.
    fn manual_refresh_active_tab(&mut self) -> Task<Message> {
        let storage_dir = self.settings.storage_directory.clone();
        if let Some(tab) = self.tab_tree.get_active_tab() {
            let tab_id = tab.id;
            match &tab.kind {
                TabKind::Board { board_code, page, .. } => {
                    self.is_refreshing = true;
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.scroll_y = 0.0;
                    state.focused_idx = 0;
                    let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                    let fetch_task = Self::fetch_board(tab_id, board_code, *page, storage_dir);
                    return Task::batch(vec![scroll_task, fetch_task]);
                }
                TabKind::Thread { board_code, thread_no, .. } => {
                    self.is_refreshing = true;
                    return Self::fetch_thread(tab_id, board_code, *thread_no, storage_dir);
                }
                TabKind::Container => {
                    self.is_refreshing = true;
                    return Self::fetch_container(tab_id, &self.tab_tree, tab.id, storage_dir);
                }
                _ => {}
            }
        }
        Task::none()
    }

    pub fn view(&self) -> Element<'_, Message> {
        let palette = &self.active_palette;
        let p = *palette;
        let navbar = self.navbar.view(palette);
        let sidebar = if self.sidebar_visible {
            let width = if self.settings.sidebar_width < 100.0 {
                250.0
            } else {
                self.settings.sidebar_width
            };
            Some(
                Sidebar::view(
                    &self.tab_tree,
                    &self.sidebar_url_input,
                    self.dragged_tab,
                    self.drop_target,
                    self.context_menu_tab,
                    self.renaming_tab,
                    &self.renaming_title,
                    width,
                    palette,
                )
                .map(Message::Sidebar),
            )
        } else {
            None
        };

        let active_state = self
            .tab_tree
            .active_tab_id
            .and_then(|id| self.tab_states.get(&id))
            .unwrap_or(&self.default_state);

        let content_area = ContentArea::view(
            &self.tab_tree,
            active_state,
            self.is_refreshing,
            self.settings.auto_update_threads,
            self.settings.post_font_scale,
            &self.settings.storage_directory,
            &self.gif_cache,
            self.animation_start.elapsed(),
            self.is_search_open,
            palette,
        );

        let mut main_body = row![].width(Length::Fill).height(Length::Fill);
        if let Some(s) = sidebar {
            main_body = main_body.push(s);

            let is_resizing = self.is_resizing_sidebar;
            let resizer = mouse_area(
                container(Space::new())
                    .width(Length::Fixed(5.0))
                    .height(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: if is_resizing {
                            Some(p.accent.into())
                        } else {
                            Some(p.border_color.into())
                        },
                        ..Default::default()
                    }),
            )
            .interaction(iced::mouse::Interaction::ResizingHorizontally)
            .on_press(Message::SidebarResizeStarted)
            .on_release(Message::SidebarResizeEnded)
            .on_double_click(Message::SidebarResizeReset);

            main_body = main_body.push(resizer);
        }
        main_body = main_body.push(content_area);

        let layout = column![
            navbar,
            main_body,
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        let base_layout = container(layout)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                ..Default::default()
            });

        if self.is_settings_open {
            stack![base_layout, self.view_settings_modal()]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            base_layout.into()
        }
    }

    fn view_settings_modal(&self) -> Element<'_, Message> {
        let p = self.active_palette;

        let title_row = row![
            text("⚙ Application Settings").size(18).color(p.text_primary),
            Space::new().width(Length::Fill),
            button(text("✕").size(14).color(p.text_muted))
                .padding([2, 6])
                .style(|_theme, _status| iced::widget::button::Style::default())
                .on_press(Message::CloseSettings),
        ]
        .align_y(iced::Alignment::Center);

        // Section: Storage Directory
        let storage_header = text("STORAGE DIRECTORY").size(11).color(p.accent);
        let storage_desc = text(
            "Directory where all viewed boards, thread archives, and media are saved and loaded locally.",
        )
        .size(12)
        .color(p.text_muted);

        let path_input = text_input("Enter storage directory path...", &self.settings_storage_input)
            .on_input(Message::SettingsStorageInputChanged)
            .on_submit(Message::SaveStorageDirectory)
            .padding([6, 10])
            .size(13)
            .width(Length::Fill);

        let save_btn = button(
            row![text("💾").size(12), text("Save & Apply").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([6, 12])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.accent.into()),
            text_color: p.text_primary,
            border: iced::Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .on_press(Message::SaveStorageDirectory);

        let open_btn = button(
            row![text("📂").size(12), text("Open in File Manager").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([6, 10])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(Message::OpenStorageDirectoryInFileManager);

        let reset_btn = button(
            row![text("↺").size(12), text("Reset Default").size(12)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([6, 10])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_muted,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(Message::ResetStorageDirectoryToDefault);

        let actions_row = row![save_btn, open_btn, reset_btn]
            .spacing(6)
            .align_y(iced::Alignment::Center);

        let active_info = text(format!("Currently active: {}", self.settings.storage_directory.display()))
            .size(11)
            .color(p.text_muted);

        let mut storage_col = column![
            storage_header,
            storage_desc,
            path_input,
            actions_row,
            active_info,
        ]
        .spacing(8);

        if let Some(msg) = &self.settings_status_message {
            let status_badge = container(text(msg).size(12).color(p.accent_green))
                .padding([4, 8])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_input.into()),
                    border: iced::Border {
                        color: p.accent_green,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });
            storage_col = storage_col.push(status_badge);
        }

        // Section: Theme & Colors
        let theme_header = text("THEME & COLORS").size(11).color(p.accent);
        let theme_desc = text(
            "Select a preset theme or customize all 19 application colors.",
        )
        .size(12)
        .color(p.text_muted);

        let is_dark = self.settings.theme.eq_ignore_ascii_case("dark");
        let is_light = self.settings.theme.eq_ignore_ascii_case("light");
        let is_custom = self.settings.theme.eq_ignore_ascii_case("custom");

        let dark_btn = button(text("🌙 Dark Preset").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if is_dark { Some(p.accent.into()) } else { Some(p.bg_card.into()) },
                text_color: p.text_primary,
                border: iced::Border {
                    color: if is_dark { p.accent } else { p.border_color },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .on_press(Message::ThemeSelected("dark".to_string()));

        let light_btn = button(text("☀️ Light Preset").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if is_light { Some(p.accent.into()) } else { Some(p.bg_card.into()) },
                text_color: p.text_primary,
                border: iced::Border {
                    color: if is_light { p.accent } else { p.border_color },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .on_press(Message::ThemeSelected("light".to_string()));

        let custom_btn = button(text("🎨 Custom Theme").size(12))
            .padding([6, 12])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if is_custom { Some(p.accent.into()) } else { Some(p.bg_card.into()) },
                text_color: p.text_primary,
                border: iced::Border {
                    color: if is_custom { p.accent } else { p.border_color },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .on_press(Message::ThemeSelected("custom".to_string()));

        let theme_buttons = row![dark_btn, light_btn, custom_btn]
            .spacing(8)
            .align_y(iced::Alignment::Center);

        let mut theme_col = column![
            theme_header,
            theme_desc,
            theme_buttons,
        ]
        .spacing(8);

        if is_custom {
            let colors = self.settings.custom_colors.clone().unwrap_or_else(|| {
                crate::model::settings::CustomColors::from_palette(&p)
            });

            let reset_dark_btn = button(text("↺ Reset to Dark Colors").size(11))
                .padding([4, 8])
                .style(move |_theme, _status| iced::widget::button::Style {
                    background: Some(p.bg_card.into()),
                    text_color: p.text_secondary,
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(Message::ResetCustomColors("dark".to_string()));

            let reset_light_btn = button(text("↺ Reset to Light Colors").size(11))
                .padding([4, 8])
                .style(move |_theme, _status| iced::widget::button::Style {
                    background: Some(p.bg_card.into()),
                    text_color: p.text_secondary,
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(Message::ResetCustomColors("light".to_string()));

            let reset_row = row![reset_dark_btn, reset_light_btn].spacing(6);

            let color_fields = [
                ("bg_base", "Base Background", colors.bg_base),
                ("bg_surface", "Surface Background", colors.bg_surface),
                ("bg_card", "Card Background", colors.bg_card),
                ("bg_card_alt", "Card Alt Background", colors.bg_card_alt),
                ("bg_card_hover", "Card Hover", colors.bg_card_hover),
                ("bg_input", "Input Background", colors.bg_input),
                ("bg_input_alt", "Input Alt Background", colors.bg_input_alt),
                ("border_color", "Border Color", colors.border_color),
                ("border_subtle", "Subtle Border", colors.border_subtle),
                ("accent", "Accent Color", colors.accent),
                ("accent_hover", "Accent Hover", colors.accent_hover),
                ("accent_green", "Accent Green", colors.accent_green),
                ("accent_orange", "Accent Orange", colors.accent_orange),
                ("danger", "Danger Color", colors.danger),
                ("danger_hover", "Danger Hover", colors.danger_hover),
                ("text_primary", "Primary Text", colors.text_primary),
                ("text_secondary", "Secondary Text", colors.text_secondary),
                ("text_muted", "Muted Text", colors.text_muted),
                ("match_highlight", "Search Match Highlight", colors.match_highlight),
            ];

            let mut custom_items_col = column![reset_row].spacing(6);

            for (field, label, val) in color_fields {
                let parsed_c = crate::iced_ui::theme::hex_to_color(&val).unwrap_or(p.accent);
                let swatch = container(Space::new().width(Length::Fixed(18.0)).height(Length::Fixed(18.0)))
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(parsed_c.into()),
                        border: iced::Border {
                            color: p.border_color,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    });

                let field_str = field.to_string();
                let input = text_input("#hex", &val)
                    .on_input(move |v| Message::CustomColorInputChanged {
                        field: field_str.clone(),
                        value: v,
                    })
                    .padding([3, 6])
                    .size(11)
                    .width(Length::Fixed(90.0));

                let item_row = row![
                    swatch,
                    text(label).size(11).color(p.text_secondary),
                    Space::new().width(Length::Fill),
                    input,
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center);

                custom_items_col = custom_items_col.push(item_row);
            }

            let custom_container = container(custom_items_col.padding(8))
                .width(Length::Fill)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_card.into()),
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });

            theme_col = theme_col.push(custom_container);
        }

        // Section: General Preferences
        let prefs_header = text("GENERAL PREFERENCES").size(11).color(p.accent);

        let archive_btn = button(
            text(if self.settings.auto_archive {
                "✓ Auto-Archive Viewed Threads (Enabled)"
            } else {
                "○ Auto-Archive Viewed Threads (Disabled)"
            })
            .size(12),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(Message::ToggleSettingsAutoArchive);

        let update_btn = button(
            text(if self.settings.auto_update_threads {
                "✓ Auto-Update Threads (Enabled)"
            } else {
                "○ Auto-Update Threads (Disabled)"
            })
            .size(12),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_primary,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(Message::ToggleSettingsAutoUpdate);

        let font_label = text(format!("Post Font Scale: {:.1}x", self.settings.post_font_scale))
            .size(12)
            .color(p.text_secondary);

        let dec_font_btn = button(text("－").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(Message::DecreaseFontSize);

        let inc_font_btn = button(text("＋").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_primary,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(Message::IncreaseFontSize);

        let reset_font_btn = button(text("Reset").size(11))
            .padding([2, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_card.into()),
                text_color: p.text_muted,
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .on_press(Message::ResetFontSize);

        let font_row = row![
            font_label,
            dec_font_btn,
            inc_font_btn,
            reset_font_btn,
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);

        let prefs_col = column![
            prefs_header,
            row![archive_btn, update_btn].spacing(6),
            font_row,
        ]
        .spacing(6);

        // Section: Keybindings
        let keybinds_header = text("KEYBINDINGS").size(11).color(p.accent);
        let keybinds_desc = text("Configure custom keybindings. Separate multiple keys with commas (e.g. 'j, Down').")
            .size(11)
            .color(p.text_muted);

        let reset_keys_btn = button(
            row![text("↺").size(11), text("Reset Keybindings to Default").size(11)]
                .spacing(6)
                .align_y(iced::Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            text_color: p.text_muted,
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(Message::ResetKeybindsToDefault);

        let mut keybinds_col = column![
            keybinds_header,
            keybinds_desc,
            reset_keys_btn,
        ]
        .spacing(6);

        let action_items = [
            ("increase_indent", "Indent Tab (Make Child)"),
            ("decrease_indent", "Outdent Tab (Promote)"),
            ("move_tab_up", "Move Tab Up"),
            ("move_tab_down", "Move Tab Down"),
            ("collapse_active_tab", "Collapse Active Tab"),
            ("expand_active_tab", "Expand Active Tab"),
            ("navigate_next", "Navigate Next Post"),
            ("navigate_prev", "Navigate Prev Post"),
            ("open_selected", "Open Selected"),
            ("toggle_images_only", "Toggle Images Only Mode"),
            ("toggle_gallery", "Toggle Gallery Mode"),
            ("toggle_inline_expand", "Expand Selected Media"),
            ("toggle_all_inline_expand", "Expand All Media"),
            ("toggle_video_playback", "Play / Pause Video"),
            ("toggle_video_mute", "Toggle Video Mute"),
            ("toggle_post_nesting", "Toggle Post Nesting"),
            ("open_image_external", "Open Image External"),
            ("scroll_selected_to_top", "Scroll Selected to Top"),
            ("scroll_selected_to_bottom", "Scroll Selected to Bottom"),
            ("refresh_view", "Refresh View"),
            ("toggle_auto_update", "Toggle Auto-Update"),
            ("close_active_tab", "Close Active Tab"),
            ("new_tab", "New Tab"),
            ("new_container", "New Container Tab"),
            ("toggle_sidebar", "Toggle Sidebar"),
            ("open_search", "Open Search"),
            ("scroll_view_up", "Scroll View Up"),
            ("scroll_view_down", "Scroll View Down"),
            ("rename_active_tab", "Rename Tab"),
            ("focus_url_input", "Focus URL Input"),
            ("focus_filter_input", "Focus Filter Posts Input"),
            ("open_settings", "Open Settings"),
        ];

        for (action, label) in action_items {
            let current_keys = self.settings_keybind_inputs
                .get(action)
                .cloned()
                .unwrap_or_else(|| {
                    self.settings.keybinds.get(action).map(|v| v.join(", ")).unwrap_or_default()
                });
            let action_cloned = action.to_string();
            let key_input = text_input("Keys...", &current_keys)
                .on_input(move |val| Message::UpdateActionKeybinds {
                    action: action_cloned.clone(),
                    keys_str: val,
                })
                .padding([2, 6])
                .size(11)
                .width(Length::Fixed(190.0));

            let action_row = row![
                text(label).size(11).color(p.text_primary),
                Space::new().width(Length::Fill),
                key_input,
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center);

            keybinds_col = keybinds_col.push(action_row);
        }

        let modal_body = column![
            storage_col,
            Space::new().height(Length::Fixed(6.0)),
            theme_col,
            Space::new().height(Length::Fixed(6.0)),
            prefs_col,
            Space::new().height(Length::Fixed(6.0)),
            keybinds_col,
        ]
        .spacing(8);

        let scrollable_body = scrollable(modal_body)
            .height(Length::Fixed(440.0));

        let close_btn = button(text("Done").size(13).color(p.text_primary))
            .padding([6, 16])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.accent.into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .on_press(Message::CloseSettings);

        let footer = row![Space::new().width(Length::Fill), close_btn];

        let modal_content = column![
            title_row,
            Space::new().height(Length::Fixed(4.0)),
            scrollable_body,
            Space::new().height(Length::Fixed(6.0)),
            footer,
        ]
        .spacing(8);

        let modal_card = container(modal_content)
            .width(Length::Fixed(580.0))
            .padding(20)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_surface.into()),
                border: iced::Border {
                    color: p.accent,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            });

        container(modal_card)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(|_theme| iced::widget::container::Style {
                background: Some(iced::Color::from_rgba(0.0, 0.0, 0.0, 0.75).into()),
                ..Default::default()
            })
            .into()
    }
}
