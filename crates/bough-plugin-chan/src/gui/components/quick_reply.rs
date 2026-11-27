use iced::Widget;
use iced::widget::text::Wrapping;
use iced::widget::{
    button, checkbox, column, container, image as iced_image, pick_list, rich_text, row,
    scrollable, slider, stack, text, text_editor, text_input,
};
use iced::{Alignment, Border, Color, Element, Length, Padding};

pub use bough_iced::{FocusKeyboardCapturer, capture_focused_keyboard};
use bough_iced::{
    DockablePanelContent, toolbar_button, toolbar_button_style, toolbar_disabled_button_style,
    toolbar_toggle_button,
};

use crate::gui::components::rich_comment::{
    build_highlighted_comment_spans, chan_body_highlighter,
};
use crate::gui::iced_view::{ChanIcedEvent, ChanViewMessage, quick_reply_event};
use bough_iced::theme::{AppPalette, checkbox_style, text_editor_style, text_input_style};
use bough_iced::{
    BodyHighlight, BodyHighlighterSettings, BodyTextParser, ViewEvent,
    compute_body_highlighter_fingerprint, format_body_highlight,
};
pub use crate::core::QuickReplyMessage;
pub use crate::core::update::quick_reply::{
    QUICK_REPLY_DEFAULT_HEIGHT, QUICK_REPLY_DEFAULT_WIDTH, QUICK_REPLY_MIN_HEIGHT,
    QUICK_REPLY_MIN_WIDTH,
};
use crate::model::api::CaptchaChallenge;
use crate::model::session::{
    DeleteConfirmationState, PostDestination, PostDestinationOption, PostDraft,
};
use crate::model::tab::{ChanRoute, TabId, TabKind};

pub const QUICK_REPLY_COMMENT_INPUT_ID: &str = "quick_reply_comment_input";
pub const QUICK_REPLY_CAPTCHA_INPUT_ID: &str = "quick_reply_captcha_input";
pub const QUICK_REPLY_CAPTCHA_SOLVER_FOCUS_ID: &str = "quick_reply_captcha_solver_focus";
pub const DELETE_CONFIRM_PASSWORD_INPUT_ID: &str = "delete_confirm_password_input";
pub const QUICK_REPLY_COMMENT_MIN_HEIGHT: f32 = 110.0;

/// Pure calculation for the comment editor / preview height inside `QuickReplyFormLayout`.
/// Guarantees the returned `comment_h` is never smaller than `min_comment_height`, while
/// expanding to fill `available_h - non_comment_h` when extra vertical space is available.
pub fn compute_comment_height(
    available_h: f32,
    top_h: f32,
    bottom_h: f32,
    spacing: f32,
    min_comment_height: f32,
) -> (f32, f32) {
    let non_comment_h = top_h + bottom_h + spacing * 2.0;
    let comment_h = (available_h - non_comment_h).max(min_comment_height);
    (comment_h, non_comment_h)
}

/// Three-part vertical layout (`top`, `comment`, `bottom`) that guarantees `comment` always
/// receives at least `min_comment_height` while expanding `comment` to fill any remaining
/// vertical space in the viewport when `available_height > non_comment_height + min_comment_height`.
struct QuickReplyFormLayout<'a, Message> {
    children: [Element<'a, Message>; 3],
    min_comment_height: f32,
    spacing: f32,
    padding: Padding,
    can_comment_scroll: bool,
    last_comment_height: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

impl<'a, Message> QuickReplyFormLayout<'a, Message> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        top: Element<'a, Message>,
        comment: Element<'a, Message>,
        bottom: Element<'a, Message>,
        min_comment_height: f32,
        spacing: f32,
        padding: Padding,
        can_comment_scroll: bool,
        last_comment_height: std::sync::Arc<std::sync::atomic::AtomicU32>,
    ) -> Self {
        Self {
            children: [top, comment, bottom],
            min_comment_height,
            spacing,
            padding,
            can_comment_scroll,
            last_comment_height,
        }
    }
}

impl<Message> iced::advanced::widget::Meta for QuickReplyFormLayout<'_, Message> {}

impl<Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for QuickReplyFormLayout<'_, Message>
{
    fn size(&self) -> iced::Size<Length> {
        iced::Size::new(Length::Fill, Length::Shrink)
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(&mut self.children);
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        let total_w = limits.max.width;
        let content_w = (total_w - self.padding.x()).max(0.0);
        let raw_max_h = if limits.max.height.is_finite() {
            limits.max.height
        } else {
            360.0
        };
        let available_h = (raw_max_h - self.padding.y()).max(0.0);

        let section_limits = iced::advanced::layout::Limits::with_flags(
            iced::Size::ZERO,
            iced::Size::new(content_w, f32::INFINITY),
            iced::Size::new(false, true),
            iced::Size::new(false, true),
        );

        self.children[0].layout(&mut tree.children[0], renderer, &section_limits);
        let top_h = tree.children[0].size.height;

        self.children[2].layout(&mut tree.children[2], renderer, &section_limits);
        let bottom_h = tree.children[2].size.height;

        let (comment_h, non_comment_h) = compute_comment_height(
            available_h,
            top_h,
            bottom_h,
            self.spacing,
            self.min_comment_height,
        );

        let comment_limits = iced::advanced::layout::Limits::new(
            iced::Size::new(content_w, comment_h),
            iced::Size::new(content_w, comment_h),
        );
        self.children[1].layout(&mut tree.children[1], renderer, &comment_limits);
        let actual_comment_h = tree.children[1].size.height.max(self.min_comment_height);
        self.last_comment_height.store(
            actual_comment_h.to_bits(),
            std::sync::atomic::Ordering::Relaxed,
        );

        tree.children[0].translation = iced::Vector::new(self.padding.left, self.padding.top);
        tree.children[1].translation = iced::Vector::new(
            self.padding.left,
            self.padding.top + top_h + self.spacing,
        );
        tree.children[2].translation = iced::Vector::new(
            self.padding.left,
            self.padding.top + top_h + self.spacing + actual_comment_h + self.spacing,
        );

        let total_h = self.padding.y() + non_comment_h + actual_comment_h;
        tree.size = iced::Size::new(total_w, total_h);
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        operation.container(None, layout.bounds(), viewport);
        operation.traverse(&mut |operation| {
            self.children
                .iter_mut()
                .zip(layout.iter_mut(&mut tree.children))
                .for_each(|(child, (layout, state))| {
                    child.operate(state, layout, viewport, renderer, operation);
                });
        });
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
        let is_wheel = matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::WheelScrolled { .. })
        );
        for (idx, (child, (layout, tree))) in self
            .children
            .iter_mut()
            .zip(layout.iter_mut(&mut tree.children))
            .enumerate()
        {
            if is_wheel && idx == 1 && !self.can_comment_scroll {
                continue;
            }
            child.update(tree, event, layout, cursor, renderer, shell, viewport);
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
        self.children
            .iter()
            .zip(layout.iter(&tree.children))
            .map(|(child, (layout, tree))| {
                child.mouse_interaction(tree, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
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
        if layout.bounds().intersects(viewport) {
            for (child, (layout, tree)) in self
                .children
                .iter()
                .zip(layout.iter(&tree.children))
                .filter(|(_, (layout, _))| layout.bounds().intersects(viewport))
            {
                child.draw(tree, renderer, theme, style, layout, cursor, viewport);
            }
        }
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
        iced::advanced::overlay::from_children(
            &mut self.children,
            tree,
            layout,
            renderer,
            viewport,
            translation,
            window,
        )
    }
}

fn quick_reply_comment_key_binding(
    tab_id: Option<TabId>,
    key_press: text_editor::KeyPress,
) -> Option<text_editor::Binding<ChanIcedEvent>> {
    use iced::keyboard::Key;
    use iced::keyboard::key::Named;
    use iced::widget::text_editor::{Binding, Motion};

    if !key_press.is_focused {
        return None;
    }

    let modifiers = key_press.modifiers;
    let ctrl = modifiers.control() || modifiers.command();
    let shift = modifiers.shift();
    let alt = modifiers.alt();

    if matches!(key_press.key.as_ref(), Key::Named(Named::Escape)) {
        // Unfocus the editor; shell key handling closes the overlay once on a subsequent Escape.
        return Some(Binding::Unfocus);
    }

    if ctrl && !alt {
        if matches!(key_press.key.as_ref(), Key::Named(Named::Enter)) {
            return None;
        }
        if let Some('s' | 'r' | 'p' | 'k') = key_press.key.to_latin(key_press.physical_key)
            && !shift
        {
            return None;
        }
        if let Some('v') = key_press.key.to_latin(key_press.physical_key)
            && !shift
        {
            return Some(Binding::Sequence(vec![
                Binding::Paste,
                Binding::Custom(quick_reply_event(
                    tab_id,
                    QuickReplyMessage::PasteOrAttachClipboard,
                )),
            ]));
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
        crate::gui::media::rgba_image_handle_capped(dyn_img.into_rgba8())
    } else {
        crate::gui::media::fallback_transparent_handle()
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

/// Form layout measurement and decoded CAPTCHA texture cache for the Quick Reply composer.
#[derive(Debug, Clone)]
pub struct QuickReplyComposerCache {
    pub last_comment_height: std::sync::Arc<std::sync::atomic::AtomicU32>,
    pub captcha_handle_cache: std::sync::Arc<std::sync::Mutex<Option<CachedCaptchaHandles>>>,
    pub empty_comment_editor: text_editor::Content,
}

impl Default for QuickReplyComposerCache {
    fn default() -> Self {
        Self {
            last_comment_height: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(
                QUICK_REPLY_COMMENT_MIN_HEIGHT.to_bits(),
            )),
            captcha_handle_cache: std::sync::Arc::new(std::sync::Mutex::new(None)),
            empty_comment_editor: text_editor::Content::new(),
        }
    }
}

impl QuickReplyComposerCache {
    /// Returns cached image handles for `challenge`, building and caching them once per
    /// `challenge.challenge` so Iced's GPU texture cache never re-decodes or flickers on redraws.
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

    pub fn comment_height(&self) -> f32 {
        let h = f32::from_bits(
            self.last_comment_height
                .load(std::sync::atomic::Ordering::Relaxed),
        );
        if h.is_finite() && h >= QUICK_REPLY_COMMENT_MIN_HEIGHT {
            h
        } else {
            QUICK_REPLY_COMMENT_MIN_HEIGHT
        }
    }
}

pub struct QuickReplyPanel;

impl QuickReplyPanel {
    pub fn header_title(destination: Option<&PostDestination>, tab_kind: &TabKind) -> String {
        if let Some(dest) = destination {
            return match dest {
                PostDestination::Reply {
                    board_code,
                    thread_no,
                } => format!("✏ Reply — /{}/ #{}", board_code.trim_matches('/'), thread_no),
                PostDestination::NewThread { board_code } => {
                    format!("✏ New Thread — /{}/", board_code.trim_matches('/'))
                }
            };
        }
        match tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => format!("✏ Reply — /{}/ #{}", board_code.trim_matches('/'), thread_no),
            TabKind::View(ChanRoute::Board { board_code, .. })
            | TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                format!("✏ New Thread — /{}/", board_code.trim_matches('/'))
            }
            TabKind::Container => "✏ Reply — Container".to_string(),
            _ => "✏ Quick Reply".to_string(),
        }
    }

    /// Builds the Quick Reply / New Thread composer body for [`bough_iced::DockablePanelContent`].
    #[allow(clippy::too_many_arguments)]
    pub fn view_dockable<'a>(
        tab_id: Option<TabId>,
        draft: &'a PostDraft,
        destination_options: Vec<PostDestinationOption>,
        selected_destination: Option<PostDestinationOption>,
        comment_editor: Option<&'a text_editor::Content>,
        you_posts: &'a std::collections::HashMap<u64, String>,
        tab_kind: &TabKind,
        composer_cache: &'a QuickReplyComposerCache,
        media: &'a bough_iced::MediaCache,
        has_active_pass: bool,
        smooth_wheel_scrolling: bool,
        palette: &AppPalette,
    ) -> DockablePanelContent<'a, ChanIcedEvent> {
        let p = *palette;
        let qr = move |m: QuickReplyMessage| quick_reply_event(tab_id, m);
        let effective_dest = selected_destination
            .as_ref()
            .map(|o| &o.destination)
            .or(draft.destination.as_ref());
        let is_new_thread = effective_dest
            .map(|d| d.is_new_thread())
            .unwrap_or_else(|| {
                matches!(
                    tab_kind,
                    TabKind::View(ChanRoute::Board { .. })
                        | TabKind::View(ChanRoute::Catalog { .. })
                )
            });
        let is_dead_target = selected_destination.as_ref().is_some_and(|o| o.is_dead);
        let header_title = Self::header_title(effective_dest, tab_kind);

        let dest_picker = pick_list(selected_destination, destination_options, |opt| {
            opt.to_string()
        })
        .on_select(move |opt| qr(QuickReplyMessage::DestinationChanged(opt.destination)))
        .placeholder("Select post destination...")
        .text_size(12)
        .padding([5, 8])
        .width(Length::Fill)
        .style(move |_theme, _status| iced::widget::pick_list::Style {
            text_color: if is_dead_target { p.danger } else { p.text_primary },
            placeholder_color: p.text_muted,
            handle_color: if is_dead_target { p.danger } else { p.accent },
            background: p.bg_input.into(),
            border: Border {
                color: if is_dead_target {
                    p.danger
                } else {
                    p.border_color
                },
                width: 1.0,
                radius: 4.0.into(),
            },
        });

        let is_sage = draft
            .options
            .split_whitespace()
            .any(|w| w.eq_ignore_ascii_case("sage"));

        let name_input = text_input("Name (Anonymous)", &draft.name)
            .on_input(move |s| qr(QuickReplyMessage::NameChanged(s)))
            .padding([5, 8])
            .size(12)
            .width(Length::FillPortion(1))
            .style(move |_t, status| text_input_style(&p, status));

        let options_input = text_input("Options", &draft.options)
            .on_input(move |s| qr(QuickReplyMessage::OptionsChanged(s)))
            .padding([5, 8])
            .size(12)
            .width(Length::FillPortion(1))
            .style(move |_t, status| text_input_style(&p, status));

        let meta_row = row![name_input, options_input]
            .spacing(6)
            .align_y(Alignment::Center);

        let mut top_col = column![dest_picker.boxed(), meta_row.boxed()].spacing(6);

        if is_new_thread || draft.show_subject || !draft.subject.is_empty() {
            let subj_input = text_input("Subject", &draft.subject)
                .on_input(move |s| qr(QuickReplyMessage::SubjectChanged(s)))
                .padding([5, 8])
                .size(12)
                .width(Length::Fill)
                .style(move |_t, status| text_input_style(&p, status));
            top_col = top_col.push(subj_input.boxed());
        }

        // Comment Section: Edit Post and Preview Post replace each other (wrapping toolbar row)
        let line_count = draft.comment.lines().count().max(1);
        let char_count = draft.comment.chars().count();

        let sage_btn = toolbar_toggle_button(
            "Sage",
            is_sage,
            palette,
            qr(QuickReplyMessage::ToggleSage),
        );
        let edit_mode_btn = toolbar_toggle_button(
            "✏ Edit",
            !draft.preview_mode,
            palette,
            qr(QuickReplyMessage::SetPreviewMode(false)),
        );
        let preview_mode_btn = toolbar_toggle_button(
            "Preview",
            draft.preview_mode,
            palette,
            qr(QuickReplyMessage::SetPreviewMode(true)),
        );

        let mut comment_header = row![
            text(format!("Comment ({} chars, {} lines)", char_count, line_count))
                .size(11)
                .color(p.text_secondary)
                .wrapping(Wrapping::WordOrGlyph),
            sage_btn,
        ]
        .spacing(5)
        .align_y(Alignment::Center);

        if !is_new_thread {
            let subj_toggle = toolbar_toggle_button(
                "Subj",
                draft.show_subject || !draft.subject.is_empty(),
                palette,
                qr(QuickReplyMessage::ToggleShowSubject),
            );
            comment_header = comment_header.push(subj_toggle);
        }
        let comment_mode_btns = row![edit_mode_btn, preview_mode_btn]
            .spacing(5)
            .align_y(Alignment::Center);
        let comment_header_bar = row![
            container(comment_header.wrap().vertical_spacing(4)).width(Length::Fill),
            comment_mode_btns,
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let comment_body: Element<'a, ChanIcedEvent> = if draft.preview_mode {
            let display_name = if draft.name.trim().is_empty() {
                "Anonymous"
            } else {
                draft.name.trim()
            };
            let mut preview_header = row![].spacing(6).align_y(Alignment::Center);
            if is_new_thread {
                preview_header = preview_header.push(
                    container(text("OP").size(10).color(p.accent).wrapping(Wrapping::None))
                        .padding([1, 5])
                        .style(move |_t| container::Style {
                            background: Some(p.bg_base.into()),
                            border: Border {
                                color: p.accent,
                                width: 1.0,
                                radius: 3.0.into(),
                            },
                            ..Default::default()
                        })
                        .boxed(),
                );
            }
            if !draft.subject.trim().is_empty() {
                preview_header = preview_header.push(
                    text(draft.subject.trim())
                        .size(12)
                        .color(p.accent)
                        .wrapping(Wrapping::WordOrGlyph)
                        .boxed(),
                );
            }
            preview_header = preview_header.push(
                text(display_name)
                    .size(12)
                    .color(p.accent_green)
                    .wrapping(Wrapping::WordOrGlyph)
                    .boxed(),
            );
            preview_header = preview_header.push(
                container(
                    text("(You)")
                        .size(10)
                        .color(p.accent_green)
                        .wrapping(Wrapping::None),
                )
                .padding([1, 5])
                .style(move |_t| container::Style {
                    background: Some(p.bg_base.into()),
                    border: Border {
                        color: p.accent_green,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
            );
            if is_sage {
                preview_header = preview_header.push(
                    text("[sage]")
                        .size(11)
                        .color(p.danger)
                        .wrapping(Wrapping::None)
                        .boxed(),
                );
            }
            preview_header = preview_header.push(
                text("No. preview")
                    .size(11)
                    .color(p.text_muted)
                    .wrapping(Wrapping::None)
                    .boxed(),
            );

            let mut card_col = column![preview_header.wrap().vertical_spacing(4)]
                .spacing(6)
                .width(Length::Fill);

            let mut media_thumb: Option<Element<'a, ChanIcedEvent>> = None;
            if let Some(png_bytes) = &draft.clipboard_image_png {
                let spoiler_tag = if draft.spoiler { " (Spoiler)" } else { "" };
                card_col = card_col.push(
                    text(format!("📁 clipboard.png{}", spoiler_tag))
                        .size(11)
                        .color(p.text_muted)
                        .width(Length::Fill)
                        .wrapping(Wrapping::WordOrGlyph)
                        .boxed(),
                );
                media_thumb = Some(
                    container(
                        iced_image(png_bytes_to_handle(png_bytes))
                            .width(Length::Fixed(72.0))
                            .height(Length::Fixed(72.0)),
                    )
                    .padding(2)
                    .style(move |_t| container::Style {
                        background: Some(p.bg_base.into()),
                        border: Border {
                            color: p.border_subtle,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed(),
                );
            } else if let Some(path) = &draft.file_path {
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("attachment");
                let spoiler_tag = if draft.spoiler { " (Spoiler)" } else { "" };
                card_col = card_col.push(
                    text(format!("📁 {}{}", fname, spoiler_tag))
                        .size(11)
                        .color(p.text_muted)
                        .width(Length::Fill)
                        .wrapping(Wrapping::WordOrGlyph)
                        .boxed(),
                );
                let ext_lower = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(ext_lower.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp") {
                    media_thumb = Some(
                        container(
                            iced_image(media.resolve_handle(path))
                                .width(Length::Fixed(72.0))
                                .height(Length::Fixed(72.0)),
                        )
                        .padding(2)
                        .style(move |_t| container::Style {
                            background: Some(p.bg_base.into()),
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
            }

            let annotated =
                crate::model::api::post::annotate_you_quotes(&draft.comment, you_posts);
            let preview_text_el: Element<'a, ChanIcedEvent> = if annotated.trim().is_empty() {
                text("(Empty comment)")
                    .size(12)
                    .color(p.text_muted)
                    .width(Length::Fill)
                    .wrapping(Wrapping::WordOrGlyph)
                    .boxed()
            } else {
                let spans = build_highlighted_comment_spans::<std::convert::Infallible>(
                    &annotated,
                    p.text_primary,
                    palette,
                );
                rich_text(spans)
                    .on_link_click(iced::never)
                    .size(12)
                    .color(p.text_primary)
                    .width(Length::Fill)
                    .wrapping(Wrapping::WordOrGlyph)
                    .boxed()
            };

            if let Some(thumb) = media_thumb {
                card_col = card_col.push(
                    row![thumb, preview_text_el]
                        .spacing(8)
                        .align_y(Alignment::Start)
                        .boxed(),
                );
            } else {
                card_col = card_col.push(preview_text_el);
            }

            container(
                scrollable(card_col)
                    .auto_scroll(true)
                    .smooth_scroll(smooth_wheel_scrolling)
                    .height(Length::Fill)
                    .width(Length::Fill),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_t| container::Style {
                background: Some(p.bg_card.into()),
                border: Border {
                    color: p.accent_green,
                    width: 2.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .boxed()
        } else {
            let editor_content = comment_editor.unwrap_or(&composer_cache.empty_comment_editor);
            let highlighter_settings = BodyHighlighterSettings {
                fingerprint: compute_body_highlighter_fingerprint(editor_content, None, palette, 0),
                highlighter: chan_body_highlighter(),
            };
            text_editor(editor_content)
                .id(iced::widget::Id::new(QUICK_REPLY_COMMENT_INPUT_ID))
                .placeholder("Write comment or >>quote...")
                .on_action(move |action| {
                    ViewEvent::View(ChanViewMessage::QuickReplyCommentEditorAction {
                        tab_id,
                        action,
                    })
                })
                .key_binding(move |kp| quick_reply_comment_key_binding(tab_id, kp))
                .wrapping(Wrapping::WordOrGlyph)
                .height(Length::Fill)
                .padding([6, 8])
                .size(12)
                .style(move |_t, status| text_editor_style(&p, status))
                .highlight_with::<BodyTextParser<crate::model::api::post::QuoteTarget>>(
                    highlighter_settings,
                    move |hl: BodyHighlight, _theme: &iced::Theme| format_body_highlight(hl, &p),
                )
                .boxed()
        };

        top_col = top_col.push(comment_header_bar.boxed());

        // File Attachment Section (full-width path input + wrapping controls & checkboxes)
        let file_display: &str = if draft.clipboard_image_png.is_some() {
            "📋 Clipboard PNG attached"
        } else if let Some(path) = &draft.file_path {
            path.to_str().unwrap_or("")
        } else {
            ""
        };

        let file_input = text_input("File path (or drop file / paste image)...", file_display)
            .on_input(move |s| qr(QuickReplyMessage::FilePathChanged(s)))
            .padding([5, 8])
            .size(11)
            .width(Length::Fill)
            .style(move |_t, status| text_input_style(&p, status));

        let browse_btn = toolbar_button("📁 Browse", palette, qr(QuickReplyMessage::BrowseFile));
        let paste_img_btn = toolbar_button(
            "📋 Paste Img",
            palette,
            qr(QuickReplyMessage::PasteClipboardImage),
        );
        let mut attachment_controls = row![browse_btn, paste_img_btn]
            .spacing(6)
            .align_y(Alignment::Center);

        if draft.file_path.is_some() || draft.clipboard_image_png.is_some() {
            attachment_controls = attachment_controls.push(toolbar_button(
                "✕ Clear",
                palette,
                qr(QuickReplyMessage::ClearAttachment),
            ));
        }

        attachment_controls = attachment_controls
            .push(
                checkbox(draft.spoiler)
                    .label("Spoiler")
                    .on_toggle(move |v| qr(QuickReplyMessage::ToggleSpoiler(v)))
                    .size(14)
                    .text_size(11)
                    .style(move |_t, status| checkbox_style(&p, status))
                    .boxed(),
            )
            .push(
                checkbox(draft.randomize_filename)
                    .label("Randomize Filename")
                    .on_toggle(move |v| qr(QuickReplyMessage::ToggleRandomizeFilename(v)))
                    .size(14)
                    .text_size(11)
                    .style(move |_t, status| checkbox_style(&p, status))
                    .boxed(),
            );

        let mut bottom_col = column![
            file_input.boxed(),
            attachment_controls.wrap().vertical_spacing(4).boxed(),
        ]
        .spacing(6);

        // Captcha / 4chan Pass Section
        let auth_section: Element<'a, ChanIcedEvent> = if has_active_pass {
            container(
                text("✓ 4chan Pass Active — No CAPTCHA required")
                    .size(11)
                    .color(p.accent_green)
                    .width(Length::Fill)
                    .wrapping(Wrapping::WordOrGlyph),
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
            let now = std::time::Instant::now();
            let cooldown_rem = draft.captcha_reload_cooldown_remaining(now);
            let ttl_rem = draft.captcha_ttl_remaining(now);
            let load_label = if draft.is_loading_captcha {
                "🔄 Loading CAPTCHA...".to_string()
            } else if draft.captcha_challenge.is_some() {
                if cooldown_rem > 0 {
                    format!("🔄 Reload ({}s)", cooldown_rem)
                } else {
                    "🔄 Reload".to_string()
                }
            } else {
                "🔐 Load CAPTCHA".to_string()
            };
            let load_btn = toolbar_button(load_label, palette, qr(QuickReplyMessage::LoadCaptcha));

            let mut top_cap_row = row![load_btn].spacing(6).align_y(Alignment::Center);
            if let Some(ttl) = ttl_rem {
                let (ttl_text, ttl_col) = if ttl == 0 {
                    ("⚠ Expired".to_string(), p.danger)
                } else if ttl <= 20 {
                    (format!("⏱ {}s", ttl), p.accent_orange)
                } else {
                    (format!("⏱ {}s", ttl), p.text_secondary)
                };
                top_cap_row = top_cap_row.push(
                    text(ttl_text)
                        .size(11)
                        .color(ttl_col)
                        .wrapping(Wrapping::None)
                        .boxed(),
                );
            }
            if draft.captcha_challenge.is_some() {
                let focus_toggle = toolbar_toggle_button(
                    if draft.captcha_focused {
                        "⌨ Solving"
                    } else {
                        "⌨ Focus"
                    },
                    draft.captcha_focused,
                    palette,
                    qr(QuickReplyMessage::ToggleCaptchaFocus),
                );
                top_cap_row = top_cap_row.push(focus_toggle);
            }

            let mut cap_col = column![top_cap_row.wrap().vertical_spacing(4)].spacing(6);

            if let Some(challenge) = &draft.captcha_challenge {
                if challenge.is_noop() {
                    cap_col = cap_col.push(
                        text("✓ No CAPTCHA required for this post (noop)")
                            .size(11)
                            .color(p.accent_green)
                            .width(Length::Fill)
                            .wrapping(Wrapping::WordOrGlyph)
                            .boxed(),
                    );
                } else if !challenge.tasks.is_empty() {
                    let cached = composer_cache.get_or_build_captcha_handles(challenge);
                    let total_tasks = challenge.tasks.len();
                    let task_idx = draft
                        .active_captcha_task_idx
                        .min(total_tasks.saturating_sub(1));

                    let mut wizard_row = row![
                        text(format!("Step {}/{}", task_idx + 1, total_tasks))
                            .size(11)
                            .color(p.accent)
                            .wrapping(Wrapping::None),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center);

                    let mut dots = String::with_capacity(total_tasks * 2);
                    for i in 0..total_tasks {
                        let answered = draft
                            .captcha_task_selections
                            .get(i)
                            .copied()
                            .flatten()
                            .is_some();
                        if !dots.is_empty() {
                            dots.push(' ');
                        }
                        dots.push(if answered { '●' } else { '○' });
                    }
                    wizard_row = wizard_row.push(
                        text(dots)
                            .size(11)
                            .color(if draft.is_captcha_complete() {
                                p.accent_green
                            } else {
                                p.text_secondary
                            })
                            .wrapping(Wrapping::WordOrGlyph)
                            .boxed(),
                    );

                    if task_idx > 0 {
                        wizard_row = wizard_row.push(toolbar_button(
                            "← Prev",
                            palette,
                            qr(QuickReplyMessage::CaptchaPrevTask),
                        ));
                    }
                    if task_idx + 1 < total_tasks {
                        wizard_row = wizard_row.push(toolbar_button(
                            "Next →",
                            palette,
                            qr(QuickReplyMessage::CaptchaNextTask),
                        ));
                    }
                    cap_col = cap_col.push(wizard_row.wrap().vertical_spacing(4).boxed());

                    if let Some(task) = challenge.tasks.get(task_idx) {
                        let task_handles = cached.tasks.get(task_idx);
                        let selected_item = draft
                            .captcha_task_selections
                            .get(task_idx)
                            .copied()
                            .flatten();

                        let mut task_header = row![
                            text(format!("#{}", task_idx + 1))
                                .size(11)
                                .color(p.accent)
                                .wrapping(Wrapping::None),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center);

                        if !task.prompt_text.is_empty() {
                            task_header = task_header.push(
                                text(task.prompt_text.clone())
                                    .size(11)
                                    .color(p.text_primary)
                                    .wrapping(Wrapping::WordOrGlyph)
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

                        let mut task_box_col =
                            column![task_header.wrap().vertical_spacing(4)].spacing(6);

                        if let Some(th) = task_handles.and_then(|th_ref| th_ref.title_image.clone())
                        {
                            task_box_col = task_box_col.push(
                                container(iced_image(th).height(Length::Fixed(48.0)))
                                    .padding(2)
                                    .clip(true)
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
                                let is_kbd_focused = draft.captcha_focused
                                    && item_idx == draft.focused_captcha_item_idx;
                                let key_badge = container(
                                    text(format!("{}", item_idx + 1))
                                        .size(10)
                                        .color(p.text_primary)
                                        .wrapping(Wrapping::None),
                                )
                                .padding([1, 4])
                                .style(move |_t| container::Style {
                                    background: Some(
                                        (if is_sel {
                                            p.accent
                                        } else if is_kbd_focused {
                                            p.match_highlight
                                        } else {
                                            p.bg_card
                                        })
                                        .into(),
                                    ),
                                    border: Border {
                                        color: p.border_color,
                                        width: 1.0,
                                        radius: 3.0.into(),
                                    },
                                    ..Default::default()
                                });

                                let tile_stack = stack![
                                    container(
                                        iced_image(ih.clone())
                                            .width(Length::Fill)
                                            .height(Length::Fixed(58.0)),
                                    )
                                    .width(Length::Fill)
                                    .center_x(Length::Fill),
                                    container(key_badge).padding(2),
                                ];

                                let item_btn = button(
                                    container(tile_stack)
                                        .width(Length::Fill)
                                        .padding(2)
                                        .style(move |_t| container::Style {
                                            background: Some(Color::WHITE.into()),
                                            border: Border {
                                                color: if is_kbd_focused {
                                                    p.match_highlight
                                                } else if is_sel {
                                                    p.accent
                                                } else {
                                                    p.border_subtle
                                                },
                                                width: if is_kbd_focused || is_sel {
                                                    3.0
                                                } else {
                                                    1.0
                                                },
                                                radius: 4.0.into(),
                                            },
                                            ..Default::default()
                                        }),
                                )
                                .padding(0)
                                .width(Length::FillPortion(1))
                                .on_press(qr(QuickReplyMessage::CaptchaTaskItemClicked {
                                    task_idx,
                                    item_idx,
                                }));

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
                        let is_solver_focused = draft.captcha_focused;
                        cap_col = cap_col.push(
                            container(task_box_col)
                                .padding(6)
                                .width(Length::Fill)
                                .style(move |_t| container::Style {
                                    background: Some(p.bg_card.into()),
                                    border: Border {
                                        color: if is_solver_focused {
                                            p.accent
                                        } else {
                                            p.border_subtle
                                        },
                                        width: if is_solver_focused { 1.5 } else { 1.0 },
                                        radius: 4.0.into(),
                                    },
                                    ..Default::default()
                                })
                                .boxed(),
                        );
                    }
                } else {
                    let cached = composer_cache.get_or_build_captcha_handles(challenge);
                    let img_h = (challenge.img_height as f32).clamp(40.0, 120.0);
                    let img_w = (challenge.img_width as f32).clamp(150.0, 310.0);
                    let max_slide = (challenge.bg_width.saturating_sub(challenge.img_width) as f32)
                        .max(50.0);

                    let fg_handle = cached
                        .fg_image
                        .unwrap_or_else(|| png_bytes_to_handle(&challenge.img_png_bytes));
                    let fg_widget = iced_image(fg_handle)
                        .width(Length::Fixed(img_w))
                        .height(Length::Fixed(img_h));

                    let visual_layer: Element<'a, ChanIcedEvent> =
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
                        text("Slide:")
                            .size(11)
                            .color(p.text_secondary)
                            .wrapping(Wrapping::None),
                        slider(
                            0.0..=max_slide,
                            draft.captcha_slider_offset,
                            move |v| qr(QuickReplyMessage::CaptchaSliderChanged(v)),
                        )
                        .width(Length::Fill),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center);

                    let resp_input =
                        text_input("Type CAPTCHA characters...", &draft.captcha_response)
                            .id(iced::widget::Id::new(QUICK_REPLY_CAPTCHA_INPUT_ID))
                            .on_input(move |s| qr(QuickReplyMessage::CaptchaResponseChanged(s)))
                            .on_submit(qr(QuickReplyMessage::Submit))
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
                                .clip(true)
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

        bottom_col = bottom_col.push(auth_section);

        if let Some(err) = &draft.status_error {
            let err_lower = err.to_ascii_lowercase();
            let needs_email_verification = err_lower.contains("verify")
                || err_lower.contains("e-mail")
                || err_lower.contains("email")
                || err_lower.contains("signin")
                || err_lower.contains("blocked");

            let dismiss_err_btn = toolbar_button(
                "✕",
                palette,
                qr(QuickReplyMessage::DismissStatusError),
            );
            let err_header = row![
                text(format!("⚠ {}", err))
                    .size(11)
                    .color(p.danger)
                    .width(Length::Fill)
                    .wrapping(Wrapping::WordOrGlyph),
                dismiss_err_btn,
            ]
            .spacing(6)
            .align_y(Alignment::Start);

            let mut err_col = column![err_header.boxed()].spacing(6);

            if needs_email_verification {
                let auth_settings_btn = toolbar_button(
                    "🔐 Auth Settings",
                    palette,
                    qr(QuickReplyMessage::OpenAuthSettings),
                );
                let faq_btn = toolbar_button(
                    "ℹ More Info",
                    palette,
                    qr(QuickReplyMessage::OpenBlockedFaq),
                );

                err_col = err_col
                    .push(
                        text("Verify your email or import posting cookies in Auth Settings to bypass IP range blocks & cooldowns.")
                            .size(11)
                            .color(p.text_secondary)
                            .width(Length::Fill)
                            .wrapping(Wrapping::WordOrGlyph)
                            .boxed(),
                    )
                    .push(
                        row![auth_settings_btn, faq_btn]
                            .spacing(6)
                            .align_y(Alignment::Center)
                            .wrap()
                            .vertical_spacing(4)
                            .boxed(),
                    );
            }

            bottom_col = bottom_col.push(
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
            let dismiss_info_btn = toolbar_button(
                "✕",
                palette,
                qr(QuickReplyMessage::DismissStatusInfo),
            );
            let info_row = row![
                text(info.clone())
                    .size(11)
                    .color(p.accent_green)
                    .width(Length::Fill)
                    .wrapping(Wrapping::WordOrGlyph),
                dismiss_info_btn,
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            bottom_col = bottom_col.push(
                container(info_row)
                    .padding([6, 8])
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
                    .boxed(),
            );
        }

        let submit_label = if draft.is_submitting {
            "⏳ Submitting..."
        } else if is_new_thread {
            "Create Thread"
        } else {
            "Post Reply"
        };

        let submit_btn: Element<'a, ChanIcedEvent> = if draft.is_submitting {
            button(text(submit_label).size(12).wrapping(Wrapping::None))
                .padding([6, 14])
                .style(move |_t, _s| toolbar_disabled_button_style(&p))
                .boxed()
        } else {
            button(
                text(submit_label)
                    .size(12)
                    .color(p.text_primary)
                    .wrapping(Wrapping::None),
            )
            .padding([6, 14])
            .style(move |_t, status| {
                let mut st = toolbar_button_style(&p, status);
                st.background = Some(p.accent.into());
                st.border.color = p.accent_hover;
                st
            })
            .on_press(qr(QuickReplyMessage::Submit))
            .boxed()
        };

        let footer_row = row![
            submit_btn,
            text("Ctrl+Enter to submit")
                .size(10)
                .color(p.text_muted)
                .wrapping(Wrapping::WordOrGlyph),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .wrap()
        .vertical_spacing(4);
        bottom_col = bottom_col.push(footer_row.boxed());

        let can_comment_scroll = draft.preview_mode || line_count > 5;
        let form_layout = QuickReplyFormLayout::new(
            top_col.width(Length::Fill).boxed(),
            comment_body,
            bottom_col.width(Length::Fill).boxed(),
            QUICK_REPLY_COMMENT_MIN_HEIGHT,
            8.0,
            Padding::ZERO,
            can_comment_scroll,
            composer_cache.last_comment_height.clone(),
        )
        .boxed();

        let keep_open_badge = toolbar_toggle_button(
            "📌 Keep Open",
            draft.keep_open,
            palette,
            qr(QuickReplyMessage::ToggleKeepOpen),
        );

        DockablePanelContent::new(header_title, form_layout)
            .with_badge(keep_open_badge)
            .with_min_size(QUICK_REPLY_MIN_WIDTH, QUICK_REPLY_MIN_HEIGHT)
    }

    /// Renders the inline post/image deletion confirmation bar inside a `PostCard`.
    pub fn view_delete_confirmation<'a>(
        confirm: &'a DeleteConfirmationState,
        palette: &AppPalette,
    ) -> Element<'a, ChanIcedEvent> {
        let p = *palette;
        let qr = |m: QuickReplyMessage| quick_reply_event(None, m);
        let pwd_input = text_input("Deletion password", &confirm.password)
            .id(iced::widget::Id::new(DELETE_CONFIRM_PASSWORD_INPUT_ID))
            .on_input(move |s| qr(QuickReplyMessage::DeletePasswordChanged(s)))
            .on_submit(qr(QuickReplyMessage::ConfirmDelete { image_only: false }))
            .padding([3, 6])
            .size(11)
            .width(Length::Fixed(130.0))
            .style(move |_t, status| text_input_style(&p, status));

        let del_post_btn = button(
            text("🗑 Delete Post")
                .size(11)
                .color(p.text_primary)
                .wrapping(Wrapping::None),
        )
        .padding([3, 8])
        .style(move |_t, status| {
            let mut st = toolbar_button_style(&p, status);
            st.background = Some(p.danger.into());
            st.border.color = p.danger_hover;
            st
        })
        .on_press(qr(QuickReplyMessage::ConfirmDelete { image_only: false }));

        let mut bar_row = row![
            text(format!("Delete #{}?", confirm.post_no))
                .size(11)
                .color(p.danger)
                .wrapping(Wrapping::None),
            text("Pwd:")
                .size(11)
                .color(p.text_secondary)
                .wrapping(Wrapping::None),
            pwd_input,
            del_post_btn,
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if confirm.has_file {
            let del_img_btn = toolbar_button(
                "🖼 File Only",
                palette,
                qr(QuickReplyMessage::ConfirmDelete { image_only: true }),
            );
            bar_row = bar_row.push(del_img_btn);
        }

        let cancel_btn = toolbar_button("Cancel", palette, qr(QuickReplyMessage::CancelDelete));
        bar_row = bar_row.push(cancel_btn);

        if let Some(err) = &confirm.error {
            bar_row = bar_row.push(
                text(format!("⚠ {}", err))
                    .size(11)
                    .color(p.danger)
                    .wrapping(Wrapping::WordOrGlyph)
                    .boxed(),
            );
        }

        let bar = container(bar_row.wrap().vertical_spacing(6))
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

#[cfg(test)]
mod tests {
    use super::*;
    use bough_iced::theme::DARK_PALETTE;
    use iced::advanced::Widget as AdvancedWidget;
    use iced::advanced::layout;
    use iced::advanced::renderer::Headless;

    #[test]
    fn test_compute_comment_height_enforces_minimum_and_expands() {
        let (comment_h, non_comment_h) =
            compute_comment_height(380.0, 56.0, 110.0, 8.0, QUICK_REPLY_COMMENT_MIN_HEIGHT);
        assert_eq!(non_comment_h, 56.0 + 110.0 + 16.0);
        assert_eq!(comment_h, 380.0 - 182.0);
        assert!(comment_h > QUICK_REPLY_COMMENT_MIN_HEIGHT);

        let (cramped_comment_h, cramped_non_comment_h) =
            compute_comment_height(360.0, 84.0, 340.0, 8.0, QUICK_REPLY_COMMENT_MIN_HEIGHT);
        assert_eq!(cramped_non_comment_h, 84.0 + 340.0 + 16.0);
        assert_eq!(cramped_comment_h, QUICK_REPLY_COMMENT_MIN_HEIGHT);
    }

    #[tokio::test]
    async fn test_quick_reply_view_dockable_layout_under_scrollable_and_dockable_panel() {
        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("headless tiny-skia renderer should initialize");

        let mut draft = PostDraft {
            comment: ">>110203754\n>implying".to_string(),
            ..Default::default()
        };
        let you_posts = std::collections::HashMap::new();
        let tab_kind = TabKind::View(ChanRoute::Thread {
            site: "4chan".to_string(),
            board_code: "g".to_string(),
            thread_no: 110203754,
            title: String::new(),
        });
        let composer_cache = QuickReplyComposerCache::default();
        let media = bough_iced::MediaCache::new();

        for preview_mode in [false, true] {
            draft.preview_mode = preview_mode;
            let reply_opt = PostDestinationOption {
                destination: PostDestination::Reply {
                    board_code: "g".to_string(),
                    thread_no: 110203754,
                },
                label: "Reply — /g/ #110203754".to_string(),
                is_dead: false,
            };
            let new_thread_opt = PostDestinationOption {
                destination: PostDestination::NewThread {
                    board_code: "g".to_string(),
                },
                label: "New Thread — /g/".to_string(),
                is_dead: false,
            };
            let content = QuickReplyPanel::view_dockable(
                Some(1),
                &draft,
                vec![reply_opt.clone(), new_thread_opt],
                Some(reply_opt),
                None,
                &you_posts,
                &tab_kind,
                &composer_cache,
                &media,
                false,
                false,
                &DARK_PALETTE,
            );
            assert_eq!(content.title, "✏ Reply — /g/ #110203754");
            assert_eq!(content.header_badges.len(), 1);
            assert_eq!(content.min_width, QUICK_REPLY_MIN_WIDTH);
            assert_eq!(content.min_height, QUICK_REPLY_MIN_HEIGHT);

            // Full `view_docked_panel` at default 450x480 must expand comment to fill body height (no bottom gap)
            let mut docked_state = bough_iced::DockablePanelState::new(
                QUICK_REPLY_DEFAULT_WIDTH,
                QUICK_REPLY_DEFAULT_HEIGHT,
                QUICK_REPLY_MIN_WIDTH,
                QUICK_REPLY_MIN_HEIGHT,
            );
            docked_state.is_open = true;
            let mut docked_el = bough_iced::view_docked_panel(
                &docked_state,
                content,
                false,
                |_a| ViewEvent::Core(crate::core::Message::Noop),
                &DARK_PALETTE,
            );
            let mut docked_tree = iced::advanced::widget::Tree::empty();
            docked_tree.diff(&mut docked_el);
            docked_el.layout(
                &mut docked_tree,
                &renderer,
                &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 900.0)),
            );
            assert!(
                composer_cache.comment_height() >= 180.0,
                "Docked 450x480 Quick Reply comment height must expand to fill panel down to Post Reply (got {})",
                composer_cache.comment_height()
            );

            // Direct layout under both 390px and narrow 360px minimum width (with notifications)
            for test_w in [QUICK_REPLY_MIN_WIDTH, 390.0] {
                let mut draft_with_banners = draft.clone();
                draft_with_banners.status_info =
                    Some("✓ Post #110203999 submitted!".to_string());
                draft_with_banners.status_error = Some(
                    "Verification required: please verify your email via sys.4chan.org/signin"
                        .to_string(),
                );
                let reply_opt2 = PostDestinationOption {
                    destination: PostDestination::Reply {
                        board_code: "g".to_string(),
                        thread_no: 110203754,
                    },
                    label: "Reply — /g/ #110203754".to_string(),
                    is_dead: false,
                };
                let c2 = QuickReplyPanel::view_dockable(
                    Some(1),
                    &draft_with_banners,
                    vec![reply_opt2.clone()],
                    Some(reply_opt2),
                    None,
                    &you_posts,
                    &tab_kind,
                    &composer_cache,
                    &media,
                    false,
                    false,
                    &DARK_PALETTE,
                );
                let mut body = c2.body;
                let mut tree = iced::advanced::widget::Tree::empty();
                tree.diff(&mut body);
                let unbounded_limits = layout::Limits::new(
                    iced::Size::ZERO,
                    iced::Size::new(test_w, f32::INFINITY),
                );
                body.layout(&mut tree, &renderer, &unbounded_limits);
                assert!(
                    tree.size.width <= test_w + 0.5
                        && tree.size.height.is_finite()
                        && tree.size.height >= QUICK_REPLY_COMMENT_MIN_HEIGHT,
                    "QuickReplyFormLayout must wrap within width={test_w} and stay finite (got {:?})",
                    tree.size
                );
                assert!(composer_cache.comment_height() >= QUICK_REPLY_COMMENT_MIN_HEIGHT);
            }
        }
    }
}
