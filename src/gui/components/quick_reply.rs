use iced::Widget;
use iced::widget::{
    button, checkbox, column, container, image as iced_image, mouse_area, row, scrollable, slider,
    stack, text, text_editor, text_input, Space,
};
use iced::{Alignment, Border, Color, Element, Length, Padding};

use crate::gui::components::rich_comment::{ChanHighlight, ChanHighlighter};
use crate::gui::components::toolbar::{
    toolbar_button, toolbar_button_style, toolbar_disabled_button_style, toolbar_toggle_button,
};
use crate::gui::theme::{text_editor_style, text_input_style, AppPalette};
use crate::model::api::{CaptchaChallenge, PostSubmissionOutcome};
use crate::model::session::{DeleteConfirmationState, PostDraft};
use crate::model::tab::{TabId, TabKind};

pub const QUICK_REPLY_COMMENT_INPUT_ID: &str = "quick_reply_comment_input";

struct HasFocusedInput {
    is_focused: bool,
}

impl iced::advanced::widget::Operation for HasFocusedInput {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        if !self.is_focused {
            operate(self);
        }
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        _bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        if state.is_focused() {
            self.is_focused = true;
        }
    }
}

/// Widget wrapper that captures keyboard events (`shell.capture_event()`) whenever any
/// descendant `Focusable` widget (`TextInput` or `TextEditor`) is focused, preventing
/// keys like `Enter`, arrow keys, `Tab`, `Delete`, `PageUp`/`PageDown`, etc. from leaking
/// out of text editors or inputs into global application keybindings.
pub struct FocusKeyboardCapturer<'a, Message> {
    content: Element<'a, Message>,
}

impl<'a, Message> FocusKeyboardCapturer<'a, Message> {
    pub fn new(content: Element<'a, Message>) -> Self {
        Self { content }
    }
}

pub fn capture_focused_keyboard<'a, Message: 'a>(
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    FocusKeyboardCapturer::new(content).boxed()
}

impl<Message> iced::advanced::widget::Meta for FocusKeyboardCapturer<'_, Message> {}

impl<Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for FocusKeyboardCapturer<'_, Message>
{
    fn size(&self) -> iced::Size<Length> {
        self.content.size()
    }

    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        self.content.tag()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        self.content.state()
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        self.content.diff(tree);
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        self.content.layout(tree, renderer, limits);
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .operate(tree, layout, viewport, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        let is_keyboard = matches!(event, iced::Event::Keyboard(_));
        let mut was_focused = false;
        if is_keyboard {
            let mut op = HasFocusedInput { is_focused: false };
            self.content
                .operate(tree, layout, viewport, renderer, &mut op);
            was_focused = op.is_focused;
        }

        self.content
            .update(tree, event, layout, cursor, renderer, shell, viewport);

        if is_keyboard && !shell.is_event_captured() {
            let mut is_now_focused = was_focused;
            if !is_now_focused {
                let mut op = HasFocusedInput { is_focused: false };
                self.content
                    .operate(tree, layout, viewport, renderer, &mut op);
                is_now_focused = op.is_focused;
            }
            if is_now_focused {
                shell.capture_event();
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.content
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        self.content
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
        window: iced::Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .overlay(tree, layout, renderer, viewport, translation, window)
    }
}

fn quick_reply_comment_key_binding(
    key_press: text_editor::KeyPress,
) -> Option<text_editor::Binding<QuickReplyMessage>> {
    use iced::keyboard::key::Named;
    use iced::keyboard::Key;
    use iced::widget::text_editor::{Binding, Motion};

    if !key_press.is_focused {
        return None;
    }

    let modifiers = key_press.modifiers;
    let ctrl = modifiers.control() || modifiers.command();
    let shift = modifiers.shift();
    let alt = modifiers.alt();

    if matches!(key_press.key.as_ref(), Key::Named(Named::Escape)) {
        return Some(Binding::Unfocus);
    }

    if ctrl && !alt {
        if matches!(key_press.key.as_ref(), Key::Named(Named::Enter)) {
            return Some(Binding::Custom(QuickReplyMessage::Submit));
        }
        if let Some('s') = key_press.key.to_latin(key_press.physical_key)
            && !shift
        {
            return Some(Binding::Custom(QuickReplyMessage::Submit));
        }
        if let Some('r') = key_press.key.to_latin(key_press.physical_key)
            && !shift
        {
            return Some(Binding::Custom(QuickReplyMessage::LoadCaptcha));
        }
    }

    // Tab (without Ctrl/Alt) inserts 4 spaces in the comment editor instead of leaking
    if !ctrl && !alt && matches!(key_press.key.as_ref(), Key::Named(Named::Tab)) {
        if !shift {
            return Some(Binding::Sequence(vec![
                Binding::Insert(' '),
                Binding::Insert(' '),
                Binding::Insert(' '),
                Binding::Insert(' '),
            ]));
        } else {
            return Some(Binding::Move(Motion::Left));
        }
    }

    // Enter (without Ctrl/Alt) inserts a newline at cursor
    if !ctrl && !alt && matches!(key_press.key.as_ref(), Key::Named(Named::Enter)) {
        return Some(Binding::Enter);
    }

    Binding::from_key_press(key_press)
}

#[derive(Debug, Clone)]
pub enum QuickReplyMessage {
    Open,
    ToggleOpen,
    Close,
    ToggleCollapse,
    TogglePreviewMode,
    SetPreviewMode(bool),
    ToggleShowSubject,
    TogglePin,
    ToggleAlwaysOnTop,
    DetachToWindow,
    DockToMainWindow,
    StartDragHeader,
    StartResizePanel,
    PointerMoved(iced::Point),
    PointerReleased,
    NameChanged(String),
    OptionsChanged(String),
    ToggleSage,
    SubjectChanged(String),
    CommentChanged(String),
    CommentEditorAction(text_editor::Action),
    AppendCommentNewline,
    QuotePost(u64),
    FilePathChanged(String),
    BrowseFile,
    FilePicked(Option<std::path::PathBuf>),
    PasteClipboardImage,
    ClearAttachment,
    ToggleSpoiler(bool),
    ToggleRandomizeFilename(bool),
    LoadCaptcha,
    CaptchaLoaded {
        tab_id: TabId,
        result: Result<CaptchaChallenge, String>,
    },
    CaptchaSliderChanged(f32),
    CaptchaResponseChanged(String),
    CaptchaTaskItemClicked {
        task_idx: usize,
        item_idx: usize,
    },
    Submit,
    PostSubmitted {
        tab_id: TabId,
        is_new_thread: bool,
        password: String,
        subject: String,
        comment: String,
        result: Result<PostSubmissionOutcome, String>,
    },
    OpenDeleteConfirm {
        post_no: u64,
        board_code: String,
        has_file: bool,
    },
    DeletePasswordChanged(String),
    ConfirmDelete {
        image_only: bool,
    },
    CancelDelete,
    DeleteCompleted {
        tab_id: TabId,
        board_code: String,
        post_no: u64,
        image_only: bool,
        result: Result<(), String>,
    },
    ToggleYouPost {
        post_no: u64,
        board_code: String,
        thread_no: u64,
    },
    OpenEmailVerificationSignIn,
    OpenBlockedFaq,
    PasteEmailVerificationFromClipboard,
    ImportEmailVerificationText(String),
    OpenAuthSettings,
}

#[derive(Debug, Clone)]
pub struct CachedCaptchaTaskHandles {
    pub prompt_images: Vec<iced_image::Handle>,
    pub title_image: Option<iced_image::Handle>,
    pub item_images: Vec<iced_image::Handle>,
}

#[derive(Debug, Clone)]
pub struct CachedCaptchaHandles {
    pub challenge_id: String,
    pub tasks: Vec<CachedCaptchaTaskHandles>,
    pub fg_image: Option<iced_image::Handle>,
    pub bg_image: Option<iced_image::Handle>,
}

fn png_bytes_to_handle(bytes: &[u8]) -> iced_image::Handle {
    if let Ok(dyn_img) = image::load_from_memory(bytes) {
        let rgba = dyn_img.to_rgba8();
        let w = rgba.width();
        let h = rgba.height();
        iced_image::Handle::from_rgba(w, h, rgba.into_raw())
    } else {
        iced_image::Handle::from_bytes(bytes.to_vec())
    }
}

impl CachedCaptchaHandles {
    pub fn from_challenge(challenge: &CaptchaChallenge) -> Self {
        let tasks = challenge
            .tasks
            .iter()
            .map(|t| CachedCaptchaTaskHandles {
                prompt_images: t
                    .prompt_images_png
                    .iter()
                    .map(|b| png_bytes_to_handle(b))
                    .collect(),
                title_image: t.title_image_png.as_ref().map(|b| png_bytes_to_handle(b)),
                item_images: t.items_png.iter().map(|b| png_bytes_to_handle(b)).collect(),
            })
            .collect();
        let fg_image = if challenge.img_png_bytes.is_empty() {
            None
        } else {
            Some(png_bytes_to_handle(&challenge.img_png_bytes))
        };
        let bg_image = challenge
            .bg_png_bytes
            .as_ref()
            .filter(|b| !b.is_empty())
            .map(|b| png_bytes_to_handle(b));
        Self {
            challenge_id: challenge.challenge.clone(),
            tasks,
            fg_image,
            bg_image,
        }
    }
}

/// Windowing, docking, drag, and resize state for the Quick Reply / Compose panel.
#[derive(Debug, Clone)]
pub struct QuickReplyWindowState {
    pub detached_window_id: Option<iced::window::Id>,
    pub pinned_tab_id: Option<TabId>,
    pub always_on_top: bool,
    pub float_x: Option<f32>,
    pub float_y: Option<f32>,
    pub width: f32,
    pub height: f32,
    pub is_dragging: bool,
    pub is_resizing: bool,
    pub drag_anchor_cursor: Option<(f32, f32)>,
    pub drag_anchor_rect: Option<(f32, f32, f32, f32)>,
    pub last_cursor_pos: Option<(f32, f32)>,
    pub captcha_handle_cache: std::sync::Arc<std::sync::Mutex<Option<CachedCaptchaHandles>>>,
    pub empty_comment_editor: text_editor::Content,
}

impl Default for QuickReplyWindowState {
    fn default() -> Self {
        Self {
            detached_window_id: None,
            pinned_tab_id: None,
            always_on_top: false,
            float_x: None,
            float_y: None,
            width: 410.0,
            height: 460.0,
            is_dragging: false,
            is_resizing: false,
            drag_anchor_cursor: None,
            drag_anchor_rect: None,
            last_cursor_pos: None,
            captcha_handle_cache: std::sync::Arc::new(std::sync::Mutex::new(None)),
            empty_comment_editor: text_editor::Content::new(),
        }
    }
}

impl QuickReplyWindowState {
    /// Returns cached `iced::widget::image::Handle`s for `challenge`, building and caching them once
    /// per `challenge.challenge` so Iced's GPU texture cache never re-decodes or flickers on redraws.
    pub fn get_or_build_captcha_handles(
        &self,
        challenge: &CaptchaChallenge,
    ) -> CachedCaptchaHandles {
        if let Ok(mut guard) = self.captcha_handle_cache.lock() {
            if let Some(existing) = guard.as_ref()
                && existing.challenge_id == challenge.challenge
                && existing.tasks.len() == challenge.tasks.len()
            {
                return existing.clone();
            }
            let built = CachedCaptchaHandles::from_challenge(challenge);
            *guard = Some(built.clone());
            return built;
        }
        CachedCaptchaHandles::from_challenge(challenge)
    }

    /// Resolves the `(x, y)` top-left position of the in-window floating Quick Reply panel.
    pub fn resolved_position(&self, win_w: f32, win_h: f32, is_collapsed: bool) -> (f32, f32) {
        let effective_h = if is_collapsed { 42.0 } else { self.height };
        let default_x = (win_w - self.width - 20.0).max(12.0);
        let default_y = (win_h - effective_h - 20.0).max(12.0);
        let x = self
            .float_x
            .unwrap_or(default_x)
            .clamp(0.0, (win_w - 80.0).max(0.0));
        let y = self
            .float_y
            .unwrap_or(default_y)
            .clamp(0.0, (win_h - 36.0).max(0.0));
        (x, y)
    }
}

pub struct QuickReplyPanel;

impl QuickReplyPanel {
    pub fn header_title(tab_kind: &TabKind) -> String {
        match tab_kind {
            TabKind::Thread {
                board_code,
                thread_no,
                ..
            } => format!("✏ Reply — /{}/ #{}", board_code.trim_matches('/'), thread_no),
            TabKind::Board { board_code, .. } | TabKind::Catalog { board_code, .. } => {
                format!("✏ New Thread — /{}/", board_code.trim_matches('/'))
            }
            TabKind::Container => "✏ Reply — Container".to_string(),
            _ => "✏ Quick Reply".to_string(),
        }
    }

    /// Renders the Quick Reply / New Thread composer either as an in-window floating overlay
    /// (`is_detached_window == false`) or filling a standalone native OS window (`is_detached_window == true`).
    pub fn view<'a>(
        draft: &'a PostDraft,
        comment_editor: Option<&'a text_editor::Content>,
        tab_kind: &'a TabKind,
        win_state: &'a QuickReplyWindowState,
        has_active_pass: bool,
        is_detached_window: bool,
        window_width: f32,
        window_height: f32,
        palette: &AppPalette,
    ) -> Element<'a, QuickReplyMessage> {
        let p = *palette;
        let is_new_thread = matches!(tab_kind, TabKind::Board { .. } | TabKind::Catalog { .. });
        let header_title = Self::header_title(tab_kind);

        let is_pinned = win_state.pinned_tab_id.is_some();
        let pin_btn = toolbar_toggle_button(
            if is_pinned { "📌 Pinned" } else { "📌 Pin" },
            is_pinned,
            palette,
            QuickReplyMessage::TogglePin,
        );

        let detach_or_dock_btn = if is_detached_window {
            let top_btn = toolbar_toggle_button(
                "⬆ Top",
                win_state.always_on_top,
                palette,
                QuickReplyMessage::ToggleAlwaysOnTop,
            );
            let dock_btn = toolbar_button(
                "↙ Dock",
                palette,
                QuickReplyMessage::DockToMainWindow,
            );
            row![top_btn, dock_btn].spacing(4)
        } else {
            let detach_btn = toolbar_button(
                "↗ Detach",
                palette,
                QuickReplyMessage::DetachToWindow,
            );
            let collapse_btn = toolbar_button(
                if draft.is_collapsed { "▢" } else { "—" },
                palette,
                QuickReplyMessage::ToggleCollapse,
            );
            row![detach_btn, collapse_btn].spacing(4)
        };

        let close_btn = toolbar_button(
            "✕",
            palette,
            QuickReplyMessage::Close,
        );

        let title_drag_area: Element<'a, QuickReplyMessage> = if is_detached_window {
            container(
                text(header_title)
                    .size(13)
                    .color(p.text_primary),
            )
            .width(Length::Fill)
            .boxed()
        } else {
            mouse_area(
                container(
                    row![
                        text("⠿").size(13).color(p.text_muted),
                        text(header_title).size(13).color(p.text_primary),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([2, 4]),
            )
            .on_press(QuickReplyMessage::StartDragHeader)
            .interaction(iced::mouse::Interaction::Grab)
            .boxed()
        };

        let header_bar = container(
            row![title_drag_area, pin_btn, detach_or_dock_btn, close_btn]
                .spacing(4)
                .align_y(Alignment::Center),
        )
        .padding([6, 10])
        .width(Length::Fill)
        .style(move |_theme| container::Style {
            background: Some(p.bg_card.into()),
            border: Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });

        if !is_detached_window && draft.is_collapsed {
            let (x, y) = win_state.resolved_position(window_width, window_height, true);
            let collapsed_card = container(header_bar)
                .width(Length::Fixed(win_state.width))
                .style(move |_theme| container::Style {
                    background: Some(p.bg_surface.into()),
                    border: Border {
                        color: p.accent,
                        width: 1.5,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                });
            return container(
                column![
                    Space::new().height(Length::Fixed(y)),
                    row![Space::new().width(Length::Fixed(x)), collapsed_card],
                ],
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed();
        }

        // Form Fields
        let is_sage = draft
            .options
            .split_whitespace()
            .any(|w| w.eq_ignore_ascii_case("sage"));

        let name_input = text_input("Name (Anonymous)", &draft.name)
            .on_input(QuickReplyMessage::NameChanged)
            .padding([5, 8])
            .size(12)
            .width(Length::FillPortion(2))
            .style(move |_t, status| text_input_style(&p, status));

        let options_input = text_input("Options", &draft.options)
            .on_input(QuickReplyMessage::OptionsChanged)
            .padding([5, 8])
            .size(12)
            .width(Length::FillPortion(2))
            .style(move |_t, status| text_input_style(&p, status));

        let sage_btn = toolbar_toggle_button(
            "Sage",
            is_sage,
            palette,
            QuickReplyMessage::ToggleSage,
        );

        let mut meta_row = row![name_input, options_input, sage_btn]
            .spacing(6)
            .align_y(Alignment::Center);

        if !is_new_thread {
            let subj_toggle = toolbar_toggle_button(
                "Subj",
                draft.show_subject || !draft.subject.is_empty(),
                palette,
                QuickReplyMessage::ToggleShowSubject,
            );
            meta_row = meta_row.push(subj_toggle);
        }

        let mut form_col = column![meta_row].spacing(8);

        if is_new_thread || draft.show_subject || !draft.subject.is_empty() {
            let subj_input = text_input("Subject", &draft.subject)
                .on_input(QuickReplyMessage::SubjectChanged)
                .padding([5, 8])
                .size(12)
                .width(Length::Fill)
                .style(move |_t, status| text_input_style(&p, status));
            form_col = form_col.push(subj_input.boxed());
        }

        // Comment Section: Edit Post and Preview Post replace each other (never shown simultaneously)
        let line_count = draft.comment.lines().count().max(1);
        let char_count = draft.comment.chars().count();

        let edit_mode_btn = toolbar_toggle_button(
            "✏ Edit",
            !draft.preview_mode,
            palette,
            QuickReplyMessage::SetPreviewMode(false),
        );
        let preview_mode_btn = toolbar_toggle_button(
            "👁 Preview",
            draft.preview_mode,
            palette,
            QuickReplyMessage::SetPreviewMode(true),
        );

        let comment_header = row![
            text(format!("Comment ({} chars, {} lines)", char_count, line_count))
                .size(11)
                .color(p.text_secondary),
            Space::new().width(Length::Fill),
            edit_mode_btn,
            preview_mode_btn,
        ]
        .spacing(4)
        .align_y(Alignment::Center);

        let comment_body: Element<'a, QuickReplyMessage> = if draft.preview_mode {
            let display_name = if draft.name.trim().is_empty() {
                "Anonymous"
            } else {
                draft.name.trim()
            };
            let mut preview_header = row![
                text(display_name).size(11).color(p.accent_green),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            if !draft.subject.trim().is_empty() {
                preview_header = preview_header.push(
                    text(draft.subject.trim())
                        .size(11)
                        .color(p.accent)
                        .boxed(),
                );
            }
            if is_sage {
                preview_header = preview_header.push(
                    text("[sage]")
                        .size(10)
                        .color(p.danger)
                        .boxed(),
                );
            }

            let mut lines_col = column![preview_header].spacing(3);
            if draft.comment.is_empty() {
                lines_col = lines_col.push(
                    text("(Empty comment)")
                        .size(12)
                        .color(p.text_muted)
                        .boxed(),
                );
            } else {
                for l in draft.comment.split('\n') {
                    let col_color = if l.starts_with(">>") {
                        p.accent
                    } else if l.starts_with('>') {
                        p.accent_green
                    } else {
                        p.text_primary
                    };
                    lines_col = lines_col.push(
                        text(if l.is_empty() { " " } else { l })
                            .size(12)
                            .color(col_color)
                            .boxed(),
                    );
                }
            }

            container(
                scrollable(lines_col)
                    .height(Length::Fixed(100.0))
                    .width(Length::Fill),
            )
            .padding([6, 8])
            .width(Length::Fill)
            .style(move |_t| container::Style {
                background: Some(p.bg_input.into()),
                border: Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed()
        } else {
            let editor_content = comment_editor.unwrap_or(&win_state.empty_comment_editor);
            text_editor(editor_content)
                .id(iced::widget::Id::new(QUICK_REPLY_COMMENT_INPUT_ID))
                .placeholder("Write comment or >>quote...")
                .on_action(QuickReplyMessage::CommentEditorAction)
                .key_binding(quick_reply_comment_key_binding)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .height(Length::Fixed(100.0))
                .padding([6, 8])
                .size(12)
                .style(move |_t, status| text_editor_style(&p, status))
                .highlight_with::<ChanHighlighter>(
                    (),
                    move |highlight: ChanHighlight, _theme: &iced::Theme| match highlight {
                        ChanHighlight::Greentext => iced::advanced::text::highlighter::Style {
                            color: Some(p.accent_green),
                            style: None,
                        },
                        ChanHighlight::Quote | ChanHighlight::Url => {
                            iced::advanced::text::highlighter::Style {
                                color: Some(p.accent),
                                style: None,
                            }
                        }
                    },
                )
                .boxed()
        };

        form_col = form_col
            .push(comment_header.boxed())
            .push(comment_body);

        // File Attachment Row
        let file_display: &str = if draft.clipboard_image_png.is_some() {
            "📋 Clipboard PNG attached"
        } else if let Some(path) = &draft.file_path {
            path.to_str().unwrap_or("")
        } else {
            ""
        };

        let file_input = text_input("File path (or drop file / paste image)...", file_display)
            .on_input(QuickReplyMessage::FilePathChanged)
            .padding([5, 8])
            .size(11)
            .width(Length::Fill)
            .style(move |_t, status| text_input_style(&p, status));

        let browse_btn = toolbar_button(
            "📁",
            palette,
            QuickReplyMessage::BrowseFile,
        );
        let paste_img_btn = toolbar_button(
            "📋 Img",
            palette,
            QuickReplyMessage::PasteClipboardImage,
        );
        let mut file_row = row![file_input, browse_btn, paste_img_btn]
            .spacing(4)
            .align_y(Alignment::Center);

        if draft.file_path.is_some() || draft.clipboard_image_png.is_some() {
            file_row = file_row.push(toolbar_button(
                "✕",
                palette,
                QuickReplyMessage::ClearAttachment,
            ));
        }

        let attachment_toggles = row![
            checkbox(draft.spoiler)
                .label("Spoiler")
                .on_toggle(QuickReplyMessage::ToggleSpoiler)
                .size(14)
                .text_size(11),
            checkbox(draft.randomize_filename)
                .label("Randomize Filename")
                .on_toggle(QuickReplyMessage::ToggleRandomizeFilename)
                .size(14)
                .text_size(11),
        ]
        .spacing(14)
        .align_y(Alignment::Center);

        form_col = form_col
            .push(file_row.boxed())
            .push(attachment_toggles.boxed());

        // Captcha / 4chan Pass Section
        let auth_section: Element<'a, QuickReplyMessage> = if has_active_pass {
            container(
                row![
                    text("✓ 4chan Pass Active — No CAPTCHA required")
                        .size(11)
                        .color(p.accent_green),
                ]
                .align_y(Alignment::Center),
            )
            .padding([6, 10])
            .width(Length::Fill)
            .style(move |_t| container::Style {
                background: Some(p.bg_input.into()),
                border: Border {
                    color: p.accent_green,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed()
        } else {
            let load_label = if draft.is_loading_captcha {
                "🔄 Loading CAPTCHA..."
            } else if draft.captcha_challenge.is_some() {
                "🔄 Reload CAPTCHA"
            } else {
                "🔐 Load CAPTCHA"
            };
            let load_btn = toolbar_button(
                load_label,
                palette,
                QuickReplyMessage::LoadCaptcha,
            );
            let verify_email_btn = toolbar_button(
                "✉ Verify Email",
                palette,
                QuickReplyMessage::OpenEmailVerificationSignIn,
            );
            let paste_verified_btn = toolbar_button(
                "📋 Paste Cookie",
                palette,
                QuickReplyMessage::PasteEmailVerificationFromClipboard,
            );

            let mut cap_col = column![
                row![
                    load_btn,
                    verify_email_btn,
                    paste_verified_btn,
                ]
                .spacing(6)
                .align_y(Alignment::Center)
            ]
            .spacing(6);

            if let Some(challenge) = &draft.captcha_challenge {
                if challenge.is_noop() {
                    cap_col = cap_col.push(
                        text("✓ No CAPTCHA required for this post (noop)")
                            .size(11)
                            .color(p.accent_green)
                            .boxed(),
                    );
                } else if !challenge.tasks.is_empty() {
                    let cached = win_state.get_or_build_captcha_handles(challenge);
                    // 2026 4chan multi-task image grid (`Chan4CaptchaLayout.kt`)
                    for (task_idx, task) in challenge.tasks.iter().enumerate() {
                        let task_handles = cached.tasks.get(task_idx);
                        let selected_item = draft
                            .captcha_task_selections
                            .get(task_idx)
                            .copied()
                            .flatten();

                        let mut task_header = row![
                            text(format!("#{}", task_idx + 1))
                                .size(11)
                                .color(p.accent),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center);

                        if !task.prompt_text.is_empty() {
                            task_header = task_header.push(
                                text(task.prompt_text.clone())
                                    .size(11)
                                    .color(p.text_primary)
                                    .boxed(),
                            );
                        }
                        if let Some(th_ref) = task_handles {
                            for h in &th_ref.prompt_images {
                                task_header = task_header.push(
                                    container(
                                        iced_image(h.clone())
                                            .width(Length::Fixed(52.0))
                                            .height(Length::Fixed(36.0)),
                                    )
                                    .padding(2)
                                    .style(move |_t| container::Style {
                                        background: Some(Color::WHITE.into()),
                                        border: Border {
                                            color: p.accent,
                                            width: 1.5,
                                            radius: 3.0.into(),
                                        },
                                        ..Default::default()
                                    })
                                    .boxed(),
                                );
                            }
                        }

                        let mut task_box_col = column![task_header].spacing(6);

                        if let Some(th) = task_handles.and_then(|th_ref| th_ref.title_image.clone())
                        {
                            task_box_col = task_box_col.push(
                                container(iced_image(th).height(Length::Fixed(48.0)))
                                    .padding(2)
                                    .style(move |_t| container::Style {
                                        background: Some(Color::WHITE.into()),
                                        ..Default::default()
                                    })
                                    .boxed(),
                            );
                        }

                        let mut items_grid = column![].spacing(4);
                        let mut current_row = row![].spacing(4).align_y(Alignment::Center);
                        let per_row = if task.items_png.len() <= 4 { 2 } else { 3 };

                        if let Some(th_ref) = task_handles {
                            for (item_idx, ih) in th_ref.item_images.iter().enumerate() {
                                let is_sel = selected_item == Some(item_idx);
                                let item_btn = button(
                                    container(
                                        iced_image(ih.clone())
                                            .width(Length::Fill)
                                            .height(Length::Fixed(58.0)),
                                    )
                                    .width(Length::Fill)
                                    .center_x(Length::Fill)
                                    .padding(2)
                                    .style(move |_t| container::Style {
                                        background: Some(Color::WHITE.into()),
                                        border: Border {
                                            color: if is_sel { p.accent } else { p.border_subtle },
                                            width: if is_sel { 3.0 } else { 1.0 },
                                            radius: 4.0.into(),
                                        },
                                        ..Default::default()
                                    }),
                                )
                                .padding(0)
                                .width(Length::FillPortion(1))
                                .on_press(QuickReplyMessage::CaptchaTaskItemClicked {
                                    task_idx,
                                    item_idx,
                                });

                                current_row = current_row.push(item_btn.boxed());
                                if (item_idx + 1) % per_row == 0
                                    || item_idx + 1 == th_ref.item_images.len()
                                {
                                    items_grid = items_grid.push(current_row.boxed());
                                    current_row = row![].spacing(4).align_y(Alignment::Center);
                                }
                            }
                        }

                        task_box_col = task_box_col.push(items_grid.boxed());
                        cap_col = cap_col.push(
                            container(task_box_col)
                                .padding(6)
                                .width(Length::Fill)
                                .style(move |_t| container::Style {
                                    background: Some(p.bg_card.into()),
                                    border: Border {
                                        color: p.border_subtle,
                                        width: 1.0,
                                        radius: 4.0.into(),
                                    },
                                    ..Default::default()
                                })
                                .boxed(),
                        );
                    }
                } else {
                    let cached = win_state.get_or_build_captcha_handles(challenge);
                    let img_h = (challenge.img_height as f32).clamp(40.0, 120.0);
                    let img_w = (challenge.img_width as f32).clamp(150.0, 340.0);
                    let max_slide = (challenge.bg_width.saturating_sub(challenge.img_width) as f32)
                        .max(50.0);

                    let fg_handle = cached
                        .fg_image
                        .unwrap_or_else(|| png_bytes_to_handle(&challenge.img_png_bytes));
                    let fg_widget = iced_image(fg_handle)
                        .width(Length::Fixed(img_w))
                        .height(Length::Fixed(img_h));

                    let visual_layer: Element<'a, QuickReplyMessage> =
                        if let Some(bg_handle) = cached.bg_image {
                            let bg_widget = container(
                                iced_image(bg_handle).height(Length::Fixed(img_h)),
                            )
                            .padding(Padding {
                                top: 0.0,
                                right: 0.0,
                                bottom: 0.0,
                                left: draft.captcha_slider_offset,
                            });
                            stack![bg_widget.boxed(), fg_widget.boxed()]
                                .width(Length::Fixed(img_w))
                                .height(Length::Fixed(img_h))
                                .boxed()
                        } else {
                            fg_widget.boxed()
                        };

                    let slider_row = row![
                        text("Slide:").size(11).color(p.text_secondary),
                        slider(
                            0.0..=max_slide,
                            draft.captcha_slider_offset,
                            QuickReplyMessage::CaptchaSliderChanged,
                        )
                        .width(Length::Fill),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center);

                    let resp_input =
                        text_input("Type CAPTCHA characters...", &draft.captcha_response)
                            .on_input(QuickReplyMessage::CaptchaResponseChanged)
                            .on_submit(QuickReplyMessage::Submit)
                            .padding([5, 8])
                            .size(12)
                            .width(Length::Fill)
                            .style(move |_t, status| text_input_style(&p, status));

                    cap_col = cap_col
                        .push(
                            container(visual_layer)
                                .width(Length::Fill)
                                .center_x(Length::Fill)
                                .padding(4)
                                .style(move |_t| container::Style {
                                    background: Some(Color::WHITE.into()),
                                    border: Border {
                                        color: p.border_color,
                                        width: 1.0,
                                        radius: 4.0.into(),
                                    },
                                    ..Default::default()
                                })
                                .boxed(),
                        )
                        .push(slider_row.boxed())
                        .push(resp_input.boxed());
                }
            }

            container(cap_col)
                .padding(8)
                .width(Length::Fill)
                .style(move |_t| container::Style {
                    background: Some(p.bg_input.into()),
                    border: Border {
                        color: p.border_subtle,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .boxed()
        };

        form_col = form_col.push(auth_section);

        if let Some(err) = &draft.status_error {
            let err_lower = err.to_ascii_lowercase();
            let needs_email_verification = err_lower.contains("verify")
                || err_lower.contains("e-mail")
                || err_lower.contains("email")
                || err_lower.contains("signin")
                || err_lower.contains("blocked");

            let mut err_col = column![text(format!("⚠ {}", err)).size(11).color(p.danger)].spacing(6);

            if needs_email_verification {
                let open_signin_btn = toolbar_button(
                    "🌐 1. Open sys.4chan.org/signin",
                    palette,
                    QuickReplyMessage::OpenEmailVerificationSignIn,
                );
                let paste_cookie_btn = toolbar_button(
                    "📋 2. Paste 4chan_pass / Headers",
                    palette,
                    QuickReplyMessage::PasteEmailVerificationFromClipboard,
                );
                let auth_settings_btn = toolbar_button(
                    "🔐 Auth Settings",
                    palette,
                    QuickReplyMessage::OpenAuthSettings,
                );
                let faq_btn = toolbar_button(
                    "ℹ More Info",
                    palette,
                    QuickReplyMessage::OpenBlockedFaq,
                );

                err_col = err_col
                    .push(
                        text("Email Verification (bypasses IP range blocks & cooldowns):")
                            .size(11)
                            .color(p.accent)
                            .boxed(),
                    )
                    .push(
                        text("1. Open sys.4chan.org/signin in Firefox, request the link, and open the email link until 'This session is now verified.'\n2. Copy the '4chan_pass' cookie (DevTools Shift+F9 → Cookies → sys.4chan.org) or Request Headers JSON, then click Paste:")
                            .size(10)
                            .color(p.text_secondary)
                            .boxed(),
                    )
                    .push(
                        row![open_signin_btn, paste_cookie_btn]
                            .spacing(6)
                            .align_y(Alignment::Center)
                            .boxed(),
                    )
                    .push(
                        row![auth_settings_btn, faq_btn]
                            .spacing(6)
                            .align_y(Alignment::Center)
                            .boxed(),
                    );
            }

            form_col = form_col.push(
                container(err_col)
                    .padding([6, 8])
                    .width(Length::Fill)
                    .style(move |_t| container::Style {
                        background: Some(p.bg_input.into()),
                        border: Border {
                            color: p.danger,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        if let Some(info) = &draft.status_info {
            form_col = form_col.push(
                text(info.clone())
                    .size(11)
                    .color(p.accent_green)
                    .boxed(),
            );
        }

        let submit_label = if draft.is_submitting {
            "⏳ Submitting..."
        } else if is_new_thread {
            "🚀 Create Thread (Ctrl+Enter)"
        } else {
            "🚀 Post Reply (Ctrl+Enter)"
        };

        let submit_btn: Element<'a, QuickReplyMessage> = if draft.is_submitting {
            button(text(submit_label).size(12))
                .padding([6, 14])
                .style(move |_t, _s| toolbar_disabled_button_style(&p))
                .boxed()
        } else {
            button(text(submit_label).size(12).color(p.text_primary))
                .padding([6, 14])
                .style(move |_t, status| {
                    let mut st = toolbar_button_style(&p, status);
                    st.background = Some(p.accent.into());
                    st.border.color = p.accent_hover;
                    st
                })
                .on_press(QuickReplyMessage::Submit)
                .boxed()
        };

        let mut footer_row = row![submit_btn, Space::new().width(Length::Fill)]
            .spacing(8)
            .align_y(Alignment::Center);

        if !is_detached_window {
            let resize_handle: Element<'a, QuickReplyMessage> = mouse_area(
                container(text("◢").size(12).color(p.text_muted)).padding([2, 4]),
            )
            .on_press(QuickReplyMessage::StartResizePanel)
            .interaction(iced::mouse::Interaction::ResizingDiagonallyDown)
            .boxed();
            footer_row = footer_row.push(resize_handle);
        }

        let scrollable_form = scrollable(form_col.padding([8, 10]))
            .height(Length::Fill)
            .width(Length::Fill);

        let body_col = column![
            header_bar,
            scrollable_form,
            container(footer_row).padding([6, 10]).width(Length::Fill),
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        let panel_root: Element<'a, QuickReplyMessage> = if is_detached_window {
            container(body_col)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_t| container::Style {
                    background: Some(p.bg_surface.into()),
                    ..Default::default()
                })
                .boxed()
        } else {
            let (x, y) = win_state.resolved_position(window_width, window_height, false);
            let panel_card = container(body_col)
                .width(Length::Fixed(win_state.width))
                .height(Length::Fixed(win_state.height))
                .style(move |_t| container::Style {
                    background: Some(p.bg_surface.into()),
                    border: Border {
                        color: p.accent,
                        width: 1.5,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                });

            container(
                column![
                    Space::new().height(Length::Fixed(y)),
                    row![Space::new().width(Length::Fixed(x)), panel_card],
                ],
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
        };
        capture_focused_keyboard(panel_root)
    }

    /// Renders the inline post/image deletion confirmation bar inside a `PostCard`.
    pub fn view_delete_confirmation<'a>(
        confirm: &'a DeleteConfirmationState,
        palette: &AppPalette,
    ) -> Element<'a, QuickReplyMessage> {
        let p = *palette;
        let pwd_input = text_input("Deletion password", &confirm.password)
            .on_input(QuickReplyMessage::DeletePasswordChanged)
            .padding([3, 6])
            .size(11)
            .width(Length::Fixed(130.0))
            .style(move |_t, status| text_input_style(&p, status));

        let del_post_btn = button(text("🗑 Delete Post").size(11).color(p.text_primary))
            .padding([3, 8])
            .style(move |_t, status| {
                let mut st = toolbar_button_style(&p, status);
                st.background = Some(p.danger.into());
                st.border.color = p.danger_hover;
                st
            })
            .on_press(QuickReplyMessage::ConfirmDelete {
                image_only: false,
            });

        let mut bar_row = row![
            text(format!("Delete #{}?", confirm.post_no))
                .size(11)
                .color(p.danger),
            text("Pwd:").size(11).color(p.text_secondary),
            pwd_input,
            del_post_btn,
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if confirm.has_file {
            let del_img_btn = toolbar_button(
                "🖼 File Only",
                palette,
                QuickReplyMessage::ConfirmDelete { image_only: true },
            );
            bar_row = bar_row.push(del_img_btn);
        }

        let cancel_btn = toolbar_button(
            "Cancel",
            palette,
            QuickReplyMessage::CancelDelete,
        );
        bar_row = bar_row.push(cancel_btn);

        if let Some(err) = &confirm.error {
            bar_row = bar_row.push(text(format!("⚠ {}", err)).size(11).color(p.danger).boxed());
        }

        let bar = container(bar_row)
            .padding([6, 10])
            .width(Length::Fill)
            .style(move |_t| container::Style {
                background: Some(p.bg_input.into()),
                border: Border {
                    color: p.danger,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed();
        capture_focused_keyboard(bar)
    }
}
