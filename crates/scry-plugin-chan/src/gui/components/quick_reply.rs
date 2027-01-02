use iced::Widget;
use iced::widget::text::Wrapping;
use iced::widget::{
    button, checkbox, column, container, image as iced_image, pick_list, row,
    scrollable, slider, stack, text, text_editor, text_input,
};
use iced::{Alignment, Border, Color, Element, Length, Padding};

pub use scry_iced::{FocusKeyboardCapturer, capture_focused_keyboard};
use scry_iced::{
    DockablePanelContent, toolbar_button, toolbar_button_style, toolbar_disabled_button_style,
    toolbar_toggle_button,
};

use crate::gui::components::rich_comment::{
    build_highlighted_comment_spans_with_math, chan_body_highlighter,
};
use crate::gui::iced_view::{ChanIcedEvent, ChanViewMessage, quick_reply_event};
use scry_iced::theme::{AppPalette, checkbox_style, text_editor_style, text_input_style};
use scry_iced::{
    BodyHighlight, BodyHighlighterSettings, BodyTextParser, ViewEvent,
    compute_body_highlighter_fingerprint, format_body_highlight,
};
pub use crate::core::QuickReplyMessage;
pub use crate::core::update::quick_reply::{
    QUICK_REPLY_DEFAULT_HEIGHT, QUICK_REPLY_DEFAULT_WIDTH, QUICK_REPLY_MIN_HEIGHT,
    QUICK_REPLY_MIN_WIDTH,
};
use crate::model::api::{CaptchaChallenge, ImageTextCaptcha};
use crate::model::draft::{
    CaptchaPrompt, CaptchaTtlUrgency, QuickReplyRecoveryAction, QuickReplyViewSpec,
    format_quick_reply_header_title,
};
use crate::model::session::{DeleteConfirmationState, PostDestination, PostDraft};
use crate::model::tab::{TabId, TabKind};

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

    if alt
        && !ctrl
        && key_press
            .key
            .to_latin(key_press.physical_key)
            .is_some_and(|c| c.is_ascii_alphanumeric())
    {
        return None;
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
    if let Ok(dyn_img) = scry_plugin_sdk::media::decode_image_with_limits(
        bytes,
        scry_plugin_sdk::media::MAX_CAPTCHA_IMAGE_DIM,
        scry_plugin_sdk::media::MAX_CAPTCHA_ALLOC_BYTES,
    ) {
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
    pub image_captcha_handle_cache:
        std::sync::Arc<std::sync::Mutex<Option<(String, iced_image::Handle)>>>,
    pub empty_comment_editor: text_editor::Content,
}

impl Default for QuickReplyComposerCache {
    fn default() -> Self {
        Self {
            last_comment_height: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(
                QUICK_REPLY_COMMENT_MIN_HEIGHT.to_bits(),
            )),
            captcha_handle_cache: std::sync::Arc::new(std::sync::Mutex::new(None)),
            image_captcha_handle_cache: std::sync::Arc::new(std::sync::Mutex::new(None)),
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

    pub fn get_or_build_image_captcha_handle(
        &self,
        challenge: &ImageTextCaptcha,
    ) -> iced_image::Handle {
        if let Ok(mut guard) = self.image_captcha_handle_cache.lock() {
            if let Some((cid, handle)) = guard.as_ref()
                && cid == &challenge.captcha_id
            {
                return handle.clone();
            }
            let built = png_bytes_to_handle(&challenge.image_bytes);
            *guard = Some((challenge.captcha_id.clone(), built.clone()));
            return built;
        }
        png_bytes_to_handle(&challenge.image_bytes)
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

fn iced_ttl_color(urgency: CaptchaTtlUrgency, p: &AppPalette) -> Color {
    match urgency {
        CaptchaTtlUrgency::Normal => p.text_secondary,
        CaptchaTtlUrgency::ExpiringSoon => p.accent_orange,
        CaptchaTtlUrgency::Expired => p.danger,
    }
}

fn iced_recovery_action_button<'a>(
    tab_id: Option<TabId>,
    action: &QuickReplyRecoveryAction,
    palette: &AppPalette,
) -> Element<'a, ChanIcedEvent> {
    match action {
        QuickReplyRecoveryAction::OpenAuthSettings { label } => toolbar_button(
            label.clone(),
            palette,
            quick_reply_event(tab_id, QuickReplyMessage::OpenAuthSettings),
        ),
        QuickReplyRecoveryAction::OpenBlockedFaq { label } => toolbar_button(
            label.clone(),
            palette,
            quick_reply_event(tab_id, QuickReplyMessage::OpenBlockedFaq),
        ),
        QuickReplyRecoveryAction::OpenInBrowser { label, url } => toolbar_button(
            label.clone(),
            palette,
            quick_reply_event(
                tab_id,
                QuickReplyMessage::BypassOpenInBrowser { url: url.clone() },
            ),
        ),
        QuickReplyRecoveryAction::ImportBrowserCookies { label, domain } => toolbar_button(
            label.clone(),
            palette,
            quick_reply_event(
                tab_id,
                QuickReplyMessage::BypassImportFromBrowser {
                    domain: domain.clone(),
                },
            ),
        ),
        QuickReplyRecoveryAction::PasteClipboardCookies { label, domain } => toolbar_button(
            label.clone(),
            palette,
            quick_reply_event(
                tab_id,
                QuickReplyMessage::BypassPasteFromClipboard {
                    domain: domain.clone(),
                },
            ),
        ),
    }
}

fn iced_lynxchan_image_captcha_body<'a>(
    tab_id: Option<TabId>,
    draft: &'a PostDraft,
    challenge: &ImageTextCaptcha,
    composer_cache: &QuickReplyComposerCache,
    submit_for_bypass: bool,
    palette: &AppPalette,
) -> Element<'a, ChanIcedEvent> {
    let p = *palette;
    let qr = move |m: QuickReplyMessage| quick_reply_event(tab_id, m);
    let (img_w, img_h) = crate::model::draft::clamp_captcha_display_size(
        challenge.width,
        challenge.height,
        None,
        crate::model::draft::CaptchaDisplayBounds::IMAGE_TEXT,
    );
    let handle = composer_cache.get_or_build_image_captcha_handle(challenge);
    let img_card = container(
        iced_image(handle)
            .width(Length::Fixed(img_w))
            .height(Length::Fixed(img_h)),
    )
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
    });

    let submit_msg = if submit_for_bypass {
        QuickReplyMessage::RenewBypass
    } else {
        QuickReplyMessage::Submit
    };
    let resp_input = text_input("Type 6-char CAPTCHA...", &draft.captcha_response)
        .id(iced::widget::Id::new(QUICK_REPLY_CAPTCHA_INPUT_ID))
        .on_input(move |s| qr(QuickReplyMessage::CaptchaResponseChanged(s)))
        .on_submit(qr(submit_msg))
        .padding([5, 8])
        .size(12)
        .width(Length::Fill)
        .style(move |_t, status| text_input_style(&p, status));

    column![img_card.boxed(), resp_input.boxed()]
        .spacing(6)
        .width(Length::Fill)
        .boxed()
}

pub struct QuickReplyPanel;

impl QuickReplyPanel {
    pub fn header_title(destination: Option<&PostDestination>, tab_kind: &TabKind) -> String {
        format_quick_reply_header_title(destination, None, None, tab_kind)
    }

    /// Builds the Quick Reply / New Thread composer body for [`scry_iced::DockablePanelContent`]
    /// from the toolkit-free [`QuickReplyViewSpec`].
    #[allow(clippy::too_many_arguments)]
    pub fn view_dockable<'a>(
        tab_id: Option<TabId>,
        draft: &'a PostDraft,
        spec: &QuickReplyViewSpec,
        comment_editor: Option<&'a text_editor::Content>,
        you_posts: &'a std::collections::HashMap<u64, String>,
        composer_cache: &'a QuickReplyComposerCache,
        media: &'a scry_iced::MediaCache,
        smooth_wheel_scrolling: bool,
        palette: &AppPalette,
    ) -> DockablePanelContent<'a, ChanIcedEvent> {
        let p = *palette;
        let qr = move |m: QuickReplyMessage| quick_reply_event(tab_id, m);
        let is_new_thread = spec.is_new_thread;
        let is_dead_target = spec.is_dead_target;
        let header_title = spec.header_title.clone();

        let dest_picker = pick_list(
            spec.selected_destination.clone(),
            spec.destination_options.clone(),
            |opt| opt.to_string(),
        )
        .on_select(move |opt| {
            qr(QuickReplyMessage::DestinationOptionSelected {
                site: opt.site,
                destination: opt.destination,
            })
        })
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

        let is_sage = spec.is_sage;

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

        if spec.show_subject_row {
            let subj_input = text_input("Subject", &draft.subject)
                .on_input(move |s| qr(QuickReplyMessage::SubjectChanged(s)))
                .padding([5, 8])
                .size(12)
                .width(Length::Fill)
                .style(move |_t, status| text_input_style(&p, status));
            top_col = top_col.push(subj_input.boxed());
        }

        if !spec.board_flag_options.is_empty() {
            let flag_options = spec.board_flag_options.clone();
            let selected_pair = flag_options
                .iter()
                .find(|(code, _)| code == &spec.selected_board_flag)
                .cloned()
                .or_else(|| flag_options.first().cloned());
            let flag_picker = pick_list(selected_pair, flag_options, |(_, label)| label.clone())
                .on_select(move |(code, _)| qr(QuickReplyMessage::BoardFlagChanged(code)))
                .placeholder("Select flag...")
                .text_size(12)
                .padding([5, 8])
                .width(Length::Fill)
                .style(move |_theme, _status| iced::widget::pick_list::Style {
                    text_color: p.text_primary,
                    placeholder_color: p.text_muted,
                    handle_color: p.accent,
                    background: p.bg_input.into(),
                    border: Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                });
            let flag_row = row![
                text("Flag")
                    .size(11)
                    .color(p.text_secondary)
                    .wrapping(Wrapping::None),
                flag_picker,
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            top_col = top_col.push(flag_row.boxed());
        }

        if let Some(ref ef_label) = spec.extra_flag_label {
            let cb_label = if spec.extra_flag_geo_required {
                format!("Extra Flag: {ef_label} (Geo flag required)")
            } else {
                format!("Extra Flag: {ef_label}")
            };
            let mut cb = checkbox(spec.extra_flag_checked)
                .label(cb_label)
                .size(14)
                .text_size(11)
                .style(move |_t, status| checkbox_style(&p, status));
            if !spec.extra_flag_geo_required {
                cb = cb.on_toggle(move |_| qr(QuickReplyMessage::ToggleSendExtraFlag));
            }
            top_col = top_col.push(cb.boxed());
        }

        // Comment Section: Edit Post and Preview Post replace each other (wrapping toolbar row)
        let line_count = spec.comment_line_count;
        let char_count = spec.comment_char_count;

        let sage_btn = toolbar_toggle_button(
            "Sage",
            is_sage,
            palette,
            qr(QuickReplyMessage::ToggleSage),
        );
        let edit_mode_btn = scry_iced::icons::toolbar_icon_toggle_button(
            scry_core::IconId::Pen,
            11.0,
            "Edit",
            12.0,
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

            let spoiler_tag = if draft.spoiler { " (Spoiler)" } else { "" };
            for att in &spec.attachments {
                card_col = card_col.push(
                    text(format!("{}{}", att.display_name, spoiler_tag))
                        .size(11)
                        .color(p.text_muted)
                        .width(Length::Fill)
                        .wrapping(Wrapping::WordOrGlyph)
                        .boxed(),
                );
            }
            let mut media_thumb: Option<Element<'a, ChanIcedEvent>> = None;
            if let Some(png_bytes) = spec
                .attachments
                .iter()
                .find_map(|a| a.clipboard_png.as_deref())
            {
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
            } else if let Some(path) = spec.attachments.iter().find_map(|a| a.disk_path.as_ref()) {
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

            let annotated = crate::model::api::post::annotate_quote_references(
                &draft.comment,
                you_posts,
                draft.destination.as_ref().and_then(|d| d.thread_no()),
            );
            let preview_text_el: Element<'a, ChanIcedEvent> = if annotated.trim().is_empty() {
                text("(Empty comment)")
                    .size(12)
                    .color(p.text_muted)
                    .width(Length::Fill)
                    .wrapping(Wrapping::WordOrGlyph)
                    .boxed()
            } else {
                let spans = build_highlighted_comment_spans_with_math::<std::convert::Infallible>(
                    &annotated,
                    &[],
                    p.text_primary,
                    palette,
                    spec.enable_math_tags,
                );
                scry_iced::wrap_snapped_rich_text(
                    spans,
                    12.0,
                    p.text_primary,
                    Wrapping::WordOrGlyph,
                    |w| w.on_link_click(iced::never).width(Length::Fill).boxed(),
                )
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

            container(scry_iced::autoscroll_scrollable(
                scrollable(card_col)
                    .direction(scry_iced::slim_vertical_scrollbar())
                    .smooth_scroll(smooth_wheel_scrolling)
                    .height(Length::Fill)
                    .width(Length::Fill),
            ))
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

        // File Attachment Section (full-width path input + multi-attachment chips + wrapping controls)
        let multi_files = spec.capabilities.max_attachments_per_post > 1;
        let file_value_ref: &'a str = if multi_files {
            &draft.pending_file_path_input
        } else if draft.clipboard_image_png.is_some() {
            "Clipboard PNG attached"
        } else if let Some(path) = &draft.file_path {
            path.to_str().unwrap_or("")
        } else {
            ""
        };
        let file_placeholder_static: &'static str = if multi_files {
            "Add file path (or Browse / Paste Img)..."
        } else {
            "File path (or drop file / paste image)..."
        };
        let file_display_owned = spec.file_input_display.clone();
        let mut file_input = text_input(file_placeholder_static, file_value_ref)
            .on_input(move |s| qr(QuickReplyMessage::FilePathChanged(s)))
            .padding([5, 8])
            .size(11)
            .width(Length::Fill)
            .style(move |_t, status| text_input_style(&p, status));
        if multi_files && !file_display_owned.trim().is_empty() {
            file_input = file_input.on_submit(qr(QuickReplyMessage::AddAttachmentPath(
                file_display_owned,
            )));
        }

        let file_input_row: Element<'a, ChanIcedEvent> =
            if multi_files && !spec.file_input_display.trim().is_empty() {
                row![
                    file_input,
                    toolbar_button(
                        "Add",
                        palette,
                        qr(QuickReplyMessage::AddAttachmentPath(
                            spec.file_input_display.clone(),
                        )),
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .boxed()
            } else {
                file_input.boxed()
            };

        let browse_btn: Element<'a, ChanIcedEvent> =
            if multi_files && !spec.can_add_more_attachments {
                button(scry_iced::icons::icon_label(
                    scry_core::IconId::FolderOpen,
                    11.0,
                    p.text_muted,
                    "Browse",
                    11.0,
                    p.text_muted,
                ))
                .padding([4, 10])
                .style(move |_t, _s| toolbar_disabled_button_style(&p))
                .boxed()
            } else {
                scry_iced::icons::toolbar_icon_label_button(
                    scry_core::IconId::FolderOpen,
                    11.0,
                    "Browse",
                    12.0,
                    palette,
                    None,
                    qr(QuickReplyMessage::BrowseFile),
                )
            };
        let paste_img_btn: Element<'a, ChanIcedEvent> =
            if multi_files && !spec.can_add_more_attachments {
                button(scry_iced::icons::icon_label(
                    scry_core::IconId::Image,
                    11.0,
                    p.text_muted,
                    "Paste Img",
                    11.0,
                    p.text_muted,
                ))
                .padding([4, 10])
                .style(move |_t, _s| toolbar_disabled_button_style(&p))
                .boxed()
            } else {
                scry_iced::icons::toolbar_icon_label_button(
                    scry_core::IconId::Image,
                    11.0,
                    "Paste Img",
                    12.0,
                    palette,
                    None,
                    qr(QuickReplyMessage::PasteClipboardImage),
                )
            };
        let mut attachment_controls = row![browse_btn, paste_img_btn]
            .spacing(6)
            .align_y(Alignment::Center);

        if !spec.attachments.is_empty() {
            attachment_controls = attachment_controls.push(
                scry_iced::icons::toolbar_icon_label_button(
                    scry_core::IconId::Xmark,
                    11.0,
                    "Clear",
                    12.0,
                    palette,
                    None,
                    qr(QuickReplyMessage::ClearAttachment),
                ),
            );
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

        let mut bottom_col = column![file_input_row].spacing(6);

        if multi_files && !spec.attachments.is_empty() {
            let mut chips_row = row![].spacing(6).align_y(Alignment::Center);
            let total_atts = spec.attachments.len();
            for att in &spec.attachments {
                let mut chip_inner = row![
                    text(format!("{}. {}", att.index + 1, att.display_name))
                        .size(11)
                        .color(p.text_primary)
                        .wrapping(Wrapping::WordOrGlyph),
                ]
                .spacing(4)
                .align_y(Alignment::Center);
                if att.index > 0 {
                    chip_inner = chip_inner.push(toolbar_button(
                        "◀",
                        palette,
                        qr(QuickReplyMessage::MoveAttachment {
                            from: att.index,
                            to: att.index - 1,
                        }),
                    ));
                }
                if att.index + 1 < total_atts {
                    chip_inner = chip_inner.push(toolbar_button(
                        "▶",
                        palette,
                        qr(QuickReplyMessage::MoveAttachment {
                            from: att.index,
                            to: att.index + 1,
                        }),
                    ));
                }
                chip_inner = chip_inner.push(toolbar_button(
                    "✕",
                    palette,
                    qr(QuickReplyMessage::RemoveAttachment(att.index)),
                ));
                chips_row = chips_row.push(
                    container(chip_inner)
                        .padding([2, 6])
                        .style(move |_t| container::Style {
                            background: Some(scry_iced::nested_card_surface(&p, false).into()),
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
            bottom_col = bottom_col.push(chips_row.wrap().vertical_spacing(4).boxed());
        }

        bottom_col = bottom_col.push(attachment_controls.wrap().vertical_spacing(4).boxed());

        // Captcha / Auth / Bypass Section (projected from `spec.captcha_prompt`)
        let auth_section: Element<'a, ChanIcedEvent> = match &spec.captcha_prompt {
            CaptchaPrompt::NotRequired { reason } => container(
                text(reason.clone())
                    .size(11)
                    .color(p.accent_green)
                    .width(Length::Fill)
                    .wrapping(Wrapping::WordOrGlyph),
            )
            .padding([6, 10])
            .width(Length::Fill)
            .style(move |_t| container::Style {
                background: Some(scry_iced::nested_card_surface(&p, false).into()),
                border: Border {
                    color: p.accent_green,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed(),
            CaptchaPrompt::ImageText { challenge } => {
                let load_btn = toolbar_button(
                    spec.captcha_load_button_label.clone(),
                    palette,
                    qr(QuickReplyMessage::LoadCaptcha),
                );
                let mut top_cap_row = row![load_btn].spacing(6).align_y(Alignment::Center);
                if let Some((ref ttl_text, urgency)) = spec.captcha_ttl_badge {
                    top_cap_row = top_cap_row.push(
                        text(ttl_text.clone())
                            .size(11)
                            .color(iced_ttl_color(urgency, &p))
                            .wrapping(Wrapping::None)
                            .boxed(),
                    );
                }
                if let Some(ref focus_lbl) = spec.captcha_focus_button_label {
                    top_cap_row = top_cap_row.push(toolbar_toggle_button(
                        focus_lbl.clone(),
                        draft.captcha_focused,
                        palette,
                        qr(QuickReplyMessage::ToggleCaptchaFocus),
                    ));
                }
                if let Some(ch) = challenge {
                    if ch.pre_solved {
                        top_cap_row = top_cap_row.push(
                            text("✓ Pre-verified")
                                .size(11)
                                .color(p.accent_green)
                                .wrapping(Wrapping::None)
                                .boxed(),
                        );
                    } else {
                        top_cap_row = top_cap_row.push(toolbar_button(
                            "✓ Verify",
                            palette,
                            qr(QuickReplyMessage::SolveImageCaptcha),
                        ));
                    }
                }
                let mut cap_col = column![top_cap_row.wrap().vertical_spacing(4)].spacing(6);
                if let Some(ch) = challenge {
                    cap_col = cap_col.push(iced_lynxchan_image_captcha_body(
                        tab_id,
                        draft,
                        ch,
                        composer_cache,
                        false,
                        palette,
                    ));
                }
                container(cap_col)
                    .padding(8)
                    .width(Length::Fill)
                    .style(move |_t| container::Style {
                        background: Some(scry_iced::nested_card_surface(&p, false).into()),
                        border: Border {
                            color: p.border_subtle,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed()
            }
            CaptchaPrompt::BlockBypassRequired {
                can_renew_via_captcha,
                domain,
                challenge,
            } => {
                let stroke_col = if *can_renew_via_captcha {
                    p.accent_orange
                } else {
                    p.danger
                };
                let note = if *can_renew_via_captcha {
                    format!(
                        "🛡 Block bypass required on {domain} — solve CAPTCHA to renew bypass cookie."
                    )
                } else {
                    format!(
                        "🛡 Attack-mode PoW bypass required on {domain} — validate in browser and import cookies."
                    )
                };
                let mut cap_col = column![
                    text(note)
                        .size(11)
                        .color(stroke_col)
                        .width(Length::Fill)
                        .wrapping(Wrapping::WordOrGlyph)
                        .boxed(),
                ]
                .spacing(6);

                if *can_renew_via_captcha {
                    let mut top_row = row![toolbar_button(
                        spec.captcha_load_button_label.clone(),
                        palette,
                        qr(QuickReplyMessage::LoadCaptcha),
                    )]
                    .spacing(6)
                    .align_y(Alignment::Center);
                    if let Some((ref ttl_text, urgency)) = spec.captcha_ttl_badge {
                        top_row = top_row.push(
                            text(ttl_text.clone())
                                .size(11)
                                .color(iced_ttl_color(urgency, &p))
                                .wrapping(Wrapping::None)
                                .boxed(),
                        );
                    }
                    if challenge.is_some() {
                        top_row = top_row.push(toolbar_button(
                            "✓ Renew Bypass",
                            palette,
                            qr(QuickReplyMessage::RenewBypass),
                        ));
                    }
                    cap_col = cap_col.push(top_row.wrap().vertical_spacing(4).boxed());
                    if let Some(ch) = challenge {
                        cap_col = cap_col.push(iced_lynxchan_image_captcha_body(
                            tab_id,
                            draft,
                            ch,
                            composer_cache,
                            true,
                            palette,
                        ));
                    }
                } else if spec.error_banner.is_none() {
                    let recovery_row = row![
                        toolbar_button(
                            "Import Cookies",
                            palette,
                            qr(QuickReplyMessage::BypassImportFromBrowser {
                                domain: domain.clone(),
                            }),
                        ),
                        toolbar_button(
                            "Paste Cookies",
                            palette,
                            qr(QuickReplyMessage::BypassPasteFromClipboard {
                                domain: domain.clone(),
                            }),
                        ),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .wrap()
                    .vertical_spacing(4);
                    cap_col = cap_col.push(recovery_row.boxed());
                }

                container(cap_col)
                    .padding(8)
                    .width(Length::Fill)
                    .style(move |_t| container::Style {
                        background: Some(scry_iced::nested_card_surface(&p, false).into()),
                        border: Border {
                            color: stroke_col,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed()
            }
            CaptchaPrompt::FourChanTwister { challenge } => {
                let load_btn = toolbar_button(
                    spec.captcha_load_button_label.clone(),
                    palette,
                    qr(QuickReplyMessage::LoadCaptcha),
                );
                let mut top_cap_row = row![load_btn].spacing(6).align_y(Alignment::Center);
                if let Some((ref ttl_text, urgency)) = spec.captcha_ttl_badge {
                    top_cap_row = top_cap_row.push(
                        text(ttl_text.clone())
                            .size(11)
                            .color(iced_ttl_color(urgency, &p))
                            .wrapping(Wrapping::None)
                            .boxed(),
                    );
                }
                if let Some(ref focus_lbl) = spec.captcha_focus_button_label {
                    top_cap_row = top_cap_row.push(toolbar_toggle_button(
                        focus_lbl.clone(),
                        draft.captcha_focused,
                        palette,
                        qr(QuickReplyMessage::ToggleCaptchaFocus),
                    ));
                }

                let mut cap_col = column![top_cap_row.wrap().vertical_spacing(4)].spacing(6);

                if let Some(challenge) = challenge.as_ref() {
                    if !challenge.tasks.is_empty() {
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
                                let key_bg = if is_sel {
                                    p.accent
                                } else if is_kbd_focused {
                                    p.match_highlight
                                } else {
                                    p.bg_card
                                };
                                let key_fg = if is_sel || is_kbd_focused {
                                    scry_iced::theme::contrast_text_on_color(&p, key_bg)
                                } else {
                                    p.text_primary
                                };
                                let key_badge = container(
                                    text(format!("{}", item_idx + 1))
                                        .size(10)
                                        .color(key_fg)
                                        .wrapping(Wrapping::None),
                                )
                                .padding([1, 4])
                                .style(move |_t| container::Style {
                                    background: Some(key_bg.into()),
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
                    let (img_w, img_h) = crate::model::draft::clamp_captcha_display_size(
                        challenge.img_width,
                        challenge.img_height,
                        None,
                        crate::model::draft::CaptchaDisplayBounds::SLIDER,
                    );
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
                        background: Some(scry_iced::nested_card_surface(&p, false).into()),
                        border: Border {
                            color: p.border_subtle,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed()
            }
        };

        bottom_col = bottom_col.push(auth_section);

        if let Some(ref banner) = spec.error_banner {
            let dismiss_err_btn = toolbar_button(
                "✕",
                palette,
                qr(QuickReplyMessage::DismissStatusError),
            );
            let err_header = row![
                text(format!("⚠ {}", banner.message))
                    .size(11)
                    .color(p.danger)
                    .width(Length::Fill)
                    .wrapping(Wrapping::WordOrGlyph),
                dismiss_err_btn,
            ]
            .spacing(6)
            .align_y(Alignment::Start);

            let mut err_col = column![err_header.boxed()].spacing(6);

            if let Some(ref helper) = banner.helper_text {
                err_col = err_col.push(
                    text(helper.clone())
                        .size(11)
                        .color(p.text_secondary)
                        .width(Length::Fill)
                        .wrapping(Wrapping::WordOrGlyph)
                        .boxed(),
                );
            }
            if !banner.actions.is_empty() {
                let mut actions_row = row![].spacing(6).align_y(Alignment::Center);
                for action in &banner.actions {
                    actions_row = actions_row.push(iced_recovery_action_button(
                        tab_id,
                        action,
                        palette,
                    ));
                }
                err_col = err_col.push(actions_row.wrap().vertical_spacing(4).boxed());
            }

            bottom_col = bottom_col.push(
                container(err_col)
                    .padding([6, 8])
                    .width(Length::Fill)
                    .style(move |_t| container::Style {
                        background: Some(scry_iced::nested_card_surface(&p, false).into()),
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

        if let Some(ref info) = spec.info_banner {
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
                        background: Some(scry_iced::nested_card_surface(&p, false).into()),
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

        let submit_label = spec.submit_button_label.clone();

        let submit_btn: Element<'a, ChanIcedEvent> = if !spec.submit_enabled {
            button(text(submit_label).size(12).wrapping(Wrapping::None))
                .padding([6, 14])
                .style(move |_t, _s| toolbar_disabled_button_style(&p))
                .boxed()
        } else {
            button(text(submit_label).size(12).wrapping(Wrapping::None))
                .padding([6, 14])
                .style(move |_t, status| {
                    let is_hovered = matches!(
                        status,
                        iced::widget::button::Status::Hovered
                            | iced::widget::button::Status::Pressed
                    );
                    let bg = if is_hovered { p.accent_hover } else { p.accent };
                    let mut st = toolbar_button_style(&p, status);
                    st.background = Some(bg.into());
                    st.text_color = scry_iced::theme::contrast_text_on_color(&p, bg);
                    st.border.color = bg;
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
            "Keep Open",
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

        let del_post_btn = button(text("Delete Post").size(11).wrapping(Wrapping::None))
            .padding([3, 8])
            .style(move |_t, status| {
                let hovered = matches!(
                    status,
                    iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
                );
                let bg = if hovered { p.danger_hover } else { p.danger };
                let mut st = toolbar_button_style(&p, status);
                st.background = Some(bg.into());
                st.text_color = scry_iced::theme::contrast_text_on_color(&p, bg);
                st.border.color = bg;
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
                "File Only",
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
                background: Some(scry_iced::nested_card_surface(&p, false).into()),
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
    use scry_iced::theme::DARK_PALETTE;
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
        use crate::model::api::{ChanSite, SiteId};
        use crate::model::session::PostDestinationOption;
        use crate::model::tab::ChanRoute;

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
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
        let media = scry_iced::MediaCache::new();
        let four_chan = ChanSite::four_chan();
        let def_site = SiteId::four_chan();

        for preview_mode in [false, true] {
            draft.preview_mode = preview_mode;
            let reply_opt = PostDestinationOption {
                site: SiteId::four_chan(),
                destination: PostDestination::Reply {
                    board_code: "g".to_string(),
                    thread_no: 110203754,
                },
                label: "Reply — /g/ #110203754".to_string(),
                is_dead: false,
            };
            let new_thread_opt = PostDestinationOption {
                site: SiteId::four_chan(),
                destination: PostDestination::NewThread {
                    board_code: "g".to_string(),
                },
                label: "New Thread — /g/".to_string(),
                is_dead: false,
            };
            let spec = draft.project_view_spec(
                &four_chan,
                &def_site,
                &tab_kind,
                vec![reply_opt.clone(), new_thread_opt],
                Some(reply_opt),
                false,
                std::time::Instant::now(),
            );
            let content = QuickReplyPanel::view_dockable(
                Some(1),
                &draft,
                &spec,
                None,
                &you_posts,
                &composer_cache,
                &media,
                false,
                &DARK_PALETTE,
            );
            assert_eq!(content.title, "Reply — /g/ #110203754");
            assert_eq!(content.header_badges.len(), 1);
            assert_eq!(content.min_width, QUICK_REPLY_MIN_WIDTH);
            assert_eq!(content.min_height, QUICK_REPLY_MIN_HEIGHT);

            // Full `view_docked_panel` at default 450x480 must expand comment to fill body height (no bottom gap)
            let mut docked_state = scry_iced::DockablePanelState::new(
                QUICK_REPLY_DEFAULT_WIDTH,
                QUICK_REPLY_DEFAULT_HEIGHT,
                QUICK_REPLY_MIN_WIDTH,
                QUICK_REPLY_MIN_HEIGHT,
            );
            docked_state.is_open = true;
            let mut docked_el = scry_iced::view_docked_panel(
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
                    site: SiteId::four_chan(),
                    destination: PostDestination::Reply {
                        board_code: "g".to_string(),
                        thread_no: 110203754,
                    },
                    label: "Reply — /g/ #110203754".to_string(),
                    is_dead: false,
                };
                let spec2 = draft_with_banners.project_view_spec(
                    &four_chan,
                    &def_site,
                    &tab_kind,
                    vec![reply_opt2.clone()],
                    Some(reply_opt2),
                    false,
                    std::time::Instant::now(),
                );
                let c2 = QuickReplyPanel::view_dockable(
                    Some(1),
                    &draft_with_banners,
                    &spec2,
                    None,
                    &you_posts,
                    &composer_cache,
                    &media,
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

    #[tokio::test]
    async fn test_quick_reply_iced_eight_chan_multi_attachments_image_captcha_and_bypass_layout() {
        use crate::model::api::posting::PostWriteError;
        use crate::model::api::{ChanSite, SiteId};
        use crate::model::draft::DraftAttachment;
        use crate::model::session::PostDestinationOption;
        use crate::model::tab::ChanRoute;

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("headless tiny-skia renderer should initialize");

        let png_bytes = {
            let mut buf = Vec::new();
            let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([30, 140, 210, 255]));
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .expect("encode png");
            buf
        };

        let eight_chan = ChanSite::eight_chan_moe();
        let caps = eight_chan.capabilities();
        let def_site = SiteId::four_chan();
        let tab_kind = TabKind::View(ChanRoute::Board {
            site: "8chan.moe".to_string(),
            board_code: "v+tech".to_string(),
            page: 1,
        });
        let you_posts = std::collections::HashMap::new();
        let composer_cache = QuickReplyComposerCache::default();
        let media = scry_iced::MediaCache::new();

        let mut draft = PostDraft {
            is_open: true,
            sage: true,
            comment: "Multi-file LynxChan post".to_string(),
            ..Default::default()
        };
        assert!(draft.add_attachment(
            DraftAttachment::from_path(std::path::PathBuf::from("one.png")),
            caps.max_attachments_per_post,
        ));
        assert!(draft.add_attachment(
            DraftAttachment::from_path(std::path::PathBuf::from("two.png")),
            caps.max_attachments_per_post,
        ));
        assert!(draft.add_attachment(
            DraftAttachment::from_clipboard_png("clip.png", png_bytes.clone()),
            caps.max_attachments_per_post,
        ));
        draft.set_image_text_captcha(
            ImageTextCaptcha {
                captcha_id: "6630aabbccdd112233445566".to_string(),
                image_bytes: png_bytes.clone(),
                width: 180,
                height: 60,
                ttl_secs: 300,
                pre_solved: false,
                set_cookies: Vec::new(),
            },
            std::time::Instant::now(),
        );

        let dest_tech = PostDestinationOption {
            site: SiteId::eight_chan_moe(),
            destination: PostDestination::NewThread {
                board_code: "tech".to_string(),
            },
            label: "New Thread — /tech/".to_string(),
            is_dead: false,
        };
        let dest_v = PostDestinationOption {
            site: SiteId::eight_chan_moe(),
            destination: PostDestination::NewThread {
                board_code: "v".to_string(),
            },
            label: "New Thread — /v/".to_string(),
            is_dead: false,
        };

        for mode in [0u8, 1, 2] {
            let mut d = draft.clone();
            if mode == 1 {
                d.apply_write_error(PostWriteError::BlockBypassRequired {
                    can_renew_via_captcha: true,
                    domain: "8chan.moe".to_string(),
                    open_url: "https://8chan.moe/".to_string(),
                    message: "Block bypass required on 8chan.moe.".to_string(),
                });
            } else if mode == 2 {
                d.apply_write_error(PostWriteError::BlockBypassRequired {
                    can_renew_via_captcha: false,
                    domain: "8chan.moe".to_string(),
                    open_url: "https://8chan.moe/".to_string(),
                    message: "Attack-mode PoW bypass required on 8chan.moe.".to_string(),
                });
            }
            for preview_mode in [false, true] {
                d.preview_mode = preview_mode;
                let spec = d.project_view_spec(
                    &eight_chan,
                    &def_site,
                    &tab_kind,
                    vec![dest_tech.clone(), dest_v.clone()],
                    Some(dest_tech.clone()),
                    false,
                    std::time::Instant::now(),
                );
                assert_eq!(spec.header_title, "New Thread — [8chan.moe] /tech/");
                assert_eq!(spec.attachments.len(), 3);
                let content = QuickReplyPanel::view_dockable(
                    Some(2),
                    &d,
                    &spec,
                    None,
                    &you_posts,
                    &composer_cache,
                    &media,
                    false,
                    &DARK_PALETTE,
                );
                let mut body = content.body;
                let mut tree = iced::advanced::widget::Tree::empty();
                tree.diff(&mut body);
                body.layout(
                    &mut tree,
                    &renderer,
                    &layout::Limits::new(
                        iced::Size::ZERO,
                        iced::Size::new(QUICK_REPLY_MIN_WIDTH, f32::INFINITY),
                    ),
                );
                assert!(
                    tree.size.width <= QUICK_REPLY_MIN_WIDTH + 0.5
                        && tree.size.height.is_finite()
                        && tree.size.height >= QUICK_REPLY_COMMENT_MIN_HEIGHT
                );
            }
        }
    }

    #[tokio::test]
    async fn test_quick_reply_comment_arrow_up_on_wrapped_lines_does_not_jump_to_top() {
        use crate::gui::app::state::ChanTabViewCache;
        use crate::model::draft::PostDestinationOption;
        use crate::model::session::TabSession;
        use crate::model::settings::{ChanSite, SiteId};
        use crate::model::tab::ChanTabKindExt as _;
        use iced::advanced::Widget as _;
        use iced::advanced::layout;
        use iced::advanced::renderer::{self, Headless};
        use iced::advanced::widget::Tree;
        use iced::Size;
        use std::collections::HashMap;
        use std::time::Instant;

        let renderer =
            <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
                .await
                .expect("vello-cpu renderer");
        let site = ChanSite::four_chan();
        let tab_kind = TabKind::thread("g", 1000, "Test", "4chan");
        let dest = PostDestination::Reply {
            board_code: "g".to_string(),
            thread_no: 1000,
        };
        let dest_opt = PostDestinationOption {
            site: SiteId::four_chan(),
            destination: dest.clone(),
            label: "Reply — /g/ #1000".to_string(),
            is_dead: false,
        };
        let you_posts: HashMap<u64, String> = HashMap::new();
        let media = scry_iced::MediaCache::default();
        let vp_size = Size::new(420.0, 520.0);
        let limits = layout::Limits::new(Size::ZERO, vp_size);
        let composer_cache = QuickReplyComposerCache::default();

        let wrapped = "This is a fairly long paragraph in the quick reply comment box that wraps across at least three visual lines without any hard newline characters inside it at all.";

        let layout_cache = |session: &TabSession,
                            vc: &ChanTabViewCache,
                            tree: &mut Tree,
                            renderer: &iced::Renderer| {
            let spec = session.draft().project_view_spec(
                &site,
                &site.id,
                &tab_kind,
                vec![dest_opt.clone()],
                Some(dest_opt.clone()),
                false,
                Instant::now(),
            );
            let content = QuickReplyPanel::view_dockable(
                Some(1),
                session.draft(),
                &spec,
                vc.draft_comment_content.as_ref(),
                &you_posts,
                &composer_cache,
                &media,
                false,
                &DARK_PALETTE,
            );
            let mut body = content.body;
            tree.diff(&mut body);
            body.layout(tree, renderer, &limits);
        };

        // 1. Regression for H1: End / DocumentEnd / typing at EOL after Up must move up 1 visual
        //    line instead of jumping to (0, 0) due to stale cosmic_text Affinity::After.
        {
            let mut session = TabSession::default();
            session.update_draft(|d| {
                d.is_open = true;
                d.set_destination(dest.clone());
                d.comment = wrapped.to_string();
            });
            let mut vc = ChanTabViewCache::default();
            vc.sync_draft_comment_editor(&session);
            let mut tree = Tree::empty();
            layout_cache(&session, &vc, &mut tree, &renderer);

            vc.apply_draft_comment_action(
                &mut session,
                text_editor::Action::Move(text_editor::Motion::DocumentEnd),
            );
            vc.apply_draft_comment_action(
                &mut session,
                text_editor::Action::Move(text_editor::Motion::Up),
            );
            vc.apply_draft_comment_action(
                &mut session,
                text_editor::Action::Move(text_editor::Motion::DocumentEnd),
            );
            let before = vc
                .draft_comment_content
                .as_ref()
                .expect("editor")
                .cursor()
                .position;
            vc.apply_draft_comment_action(
                &mut session,
                text_editor::Action::Move(text_editor::Motion::Up),
            );
            let after = vc
                .draft_comment_content
                .as_ref()
                .expect("editor")
                .cursor()
                .position;
            assert!(
                after.index > 0 && after.index < before.index,
                "DocEnd->Up->DocEnd->Up must step up one visual line, got {before:?} -> {after:?}"
            );

            // Also test Insert at EOL after DocEnd -> Up
            vc.apply_draft_comment_action(
                &mut session,
                text_editor::Action::Move(text_editor::Motion::DocumentEnd),
            );
            vc.apply_draft_comment_action(
                &mut session,
                text_editor::Action::Edit(text_editor::Edit::Insert('!')),
            );
            layout_cache(&session, &vc, &mut tree, &renderer);
            let before_ins = vc
                .draft_comment_content
                .as_ref()
                .expect("editor")
                .cursor()
                .position;
            vc.apply_draft_comment_action(
                &mut session,
                text_editor::Action::Move(text_editor::Motion::Up),
            );
            let after_ins = vc
                .draft_comment_content
                .as_ref()
                .expect("editor")
                .cursor()
                .position;
            assert!(
                after_ins.index > 0 && after_ins.index < before_ins.index,
                "DocEnd->Insert->Up must step up one visual line, got {before_ins:?} -> {after_ins:?}"
            );
        }

        // 2. Regression for H2a & H2b: Every cursor position on visual lines 2..3 reached via
        //    ArrowLeft from DocumentEnd or ArrowRight from DocumentStart (including both sides
        //    of dropped wrap spaces) must step up one visual line, never jumping to (0, 0).
        for from_end in [true, false] {
            for steps in 0..=wrapped.len() {
                let mut session = TabSession::default();
                session.update_draft(|d| {
                    d.is_open = true;
                    d.set_destination(dest.clone());
                    d.comment = wrapped.to_string();
                });
                let mut vc = ChanTabViewCache::default();
                vc.sync_draft_comment_editor(&session);
                let mut tree = Tree::empty();
                layout_cache(&session, &vc, &mut tree, &renderer);

                if from_end {
                    vc.apply_draft_comment_action(
                        &mut session,
                        text_editor::Action::Move(text_editor::Motion::DocumentEnd),
                    );
                    for _ in 0..steps {
                        vc.apply_draft_comment_action(
                            &mut session,
                            text_editor::Action::Move(text_editor::Motion::Left),
                        );
                    }
                } else {
                    vc.apply_draft_comment_action(
                        &mut session,
                        text_editor::Action::Move(text_editor::Motion::DocumentStart),
                    );
                    for _ in 0..steps {
                        vc.apply_draft_comment_action(
                            &mut session,
                            text_editor::Action::Move(text_editor::Motion::Right),
                        );
                    }
                }

                let before = vc
                    .draft_comment_content
                    .as_ref()
                    .expect("editor")
                    .cursor()
                    .position;
                // Byte index beyond visual line 1 of `wrapped` at `vp_size = 420x520`; any
                // cursor past this threshold sits on visual line 2+ so ArrowUp must stay > 0.
                const FIRST_VISUAL_LINE_MAX_INDEX: usize = 75;
                if before.index <= FIRST_VISUAL_LINE_MAX_INDEX {
                    continue;
                }
                vc.apply_draft_comment_action(
                    &mut session,
                    text_editor::Action::Move(text_editor::Motion::Up),
                );
                let after = vc
                    .draft_comment_content
                    .as_ref()
                    .expect("editor")
                    .cursor()
                    .position;
                assert!(
                    after.index > 0 && after.index < before.index,
                    "ArrowUp (from_end={from_end}, steps={steps}) jumped from {before:?} to {after:?} instead of up one visual line"
                );
            }
        }

        // 3. Regression for Shift+ArrowRight onto wrapped-line start -> Shift+ArrowUp & ArrowDown
        //    plus multi-paragraph wrapped text and multi-space wrap runs.
        {
            let multi = format!(">>1000\n{wrapped}\n\nNext   paragraph   with   spaces   and more words that wrap cleanly across visual lines.");
            let mut session = TabSession::default();
            session.update_draft(|d| {
                d.is_open = true;
                d.set_destination(dest.clone());
                d.comment = multi.clone();
            });
            let mut vc = ChanTabViewCache::default();
            vc.sync_draft_comment_editor(&session);
            let mut tree = Tree::empty();
            layout_cache(&session, &vc, &mut tree, &renderer);

            // Walk to line 1, visual line 3 start via Shift+ArrowRight from index 100
            vc.apply_draft_comment_action(
                &mut session,
                text_editor::Action::Move(text_editor::Motion::DocumentStart),
            );
            vc.apply_draft_comment_action(
                &mut session,
                text_editor::Action::Move(text_editor::Motion::Down),
            );
            for _ in 0..100 {
                vc.apply_draft_comment_action(
                    &mut session,
                    text_editor::Action::Move(text_editor::Motion::Right),
                );
            }
            for _ in 0..30 {
                vc.apply_draft_comment_action(
                    &mut session,
                    text_editor::Action::Select(text_editor::Motion::Right),
                );
                let cur = vc.draft_comment_content.as_ref().expect("editor").cursor();
                if cur.position.line == 1 && cur.position.index > 120 {
                    let prev_idx = cur.position.index;
                    let anchor = cur.selection;
                    vc.apply_draft_comment_action(
                        &mut session,
                        text_editor::Action::Select(text_editor::Motion::Up),
                    );
                    let after_sel_up = vc.draft_comment_content.as_ref().expect("editor").cursor();
                    assert_eq!(
                        after_sel_up.selection, anchor,
                        "Shift+ArrowUp must preserve selection anchor"
                    );
                    assert!(
                        after_sel_up.position.line == 1
                            && after_sel_up.position.index > 0
                            && after_sel_up.position.index < prev_idx,
                        "Shift+ArrowUp at wrapped-line start jumped from (1, {prev_idx}) to {:?}",
                        after_sel_up.position
                    );
                    // Now test ArrowDown from visual line 2 -> must move forward onto visual line 3
                    vc.apply_draft_comment_action(
                        &mut session,
                        text_editor::Action::Move(text_editor::Motion::Left),
                    );
                    let before_down = vc
                        .draft_comment_content
                        .as_ref()
                        .expect("editor")
                        .cursor()
                        .position;
                    vc.apply_draft_comment_action(
                        &mut session,
                        text_editor::Action::Move(text_editor::Motion::Down),
                    );
                    let after_down = vc
                        .draft_comment_content
                        .as_ref()
                        .expect("editor")
                        .cursor()
                        .position;
                    assert!(
                        after_down.line > before_down.line
                            || after_down.index > before_down.index,
                        "ArrowDown from {before_down:?} moved backwards to {after_down:?}"
                    );
                    break;
                }
            }
        }
    }
}
