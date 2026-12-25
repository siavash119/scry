use scry_core::TabId;
use scry_iced::{
    AppPalette, DockablePanelContent, IntoRegisteredPlugin, PageLayout, PluginSnapshot,
    PluginStateRef, PluginView, PluginViewContext, RegisteredPluginBundle,
    Toolbar, ViewEvent, execute_scroll_intents_with_scroll_prefs, text_input_style, toolbar_button,
    toolbar_button_style, toolbar_pill,
};
use scry_plugin_sdk::{PluginUpdateContext, ScrollIntent};
use iced::widget::{Id, Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length, Task, Widget};

use crate::{
    NOTES_SCROLLABLE_ID, NoteTabState, NotesCore, NotesMessage, QUICK_NOTE_PANEL_KEY, NotesRoute,
};

fn scaled_pt(base: f32, font_scale: f32) -> f32 {
    (base * font_scale).round().max(8.0)
}

fn scaled_note_pill<'a, Message: 'a>(
    label: impl Into<String>,
    font_size: f32,
    p: &AppPalette,
) -> Element<'a, Message> {
    let pal = *p;
    container(
        text(label.into())
            .size(font_size)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(pal.text_secondary),
    )
    .padding([4, 8])
    .style(move |_theme| iced::widget::container::Style {
        background: Some(pal.bg_input.into()),
        border: iced::Border {
            color: pal.border_color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

fn scaled_note_button<'a, Message: 'a + Clone>(
    label: impl Into<String>,
    font_size: f32,
    p: &AppPalette,
    on_press: Message,
) -> Element<'a, Message> {
    let pal = *p;
    button(
        text(label.into())
            .size(font_size)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([4, 8])
    .style(move |_theme, status| toolbar_button_style(&pal, status))
    .on_press(on_press)
    .boxed()
}

/// Iced [`PluginView`] implementation for [`NotesCore`], compiled only when the `"iced"` Cargo feature is enabled.
#[derive(Debug, Default, Clone, Copy)]
pub struct NotesIcedView {
    scroll_prefs: scry_core::ScrollPrefs,
}

impl NotesIcedView {
    pub fn new() -> Self {
        Self::default()
    }
}

impl IntoRegisteredPlugin for NotesCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, NotesIcedView::new())
    }
}

impl PluginView<NotesCore> for NotesIcedView {
    type ViewMessage = ();

    fn view<'a>(
        &'a self,
        core: &'a NotesCore,
        tab_id: TabId,
        route: &NotesRoute,
        snap: PluginSnapshot<'a, NotesRoute, NoteTabState>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<NotesMessage, ()>> {
        let p = ctx.palette;
        let font_scale = scry_core::post_font_scale(ctx.post_font_size);
        let para_pt = scaled_pt(14.0, font_scale);
        let link_label_pt = scaled_pt(13.0, font_scale);
        let link_btn_pt = scaled_pt(12.0, font_scale);
        let input_pt = scaled_pt(13.0, font_scale);
        let doc = core.get_note(&route.slug, ctx.is_private);
        let title_str = doc
            .map(|d| d.title.clone())
            .unwrap_or_else(|| format!("Note: {}", route.slug));

        let tb_title_pt = scry_iced::toolbar::scaled_toolbar_pt(14.0, ctx.ui_font_size);
        let tb_pill_pt = scry_iced::toolbar::scaled_toolbar_pt(11.0, ctx.ui_font_size);
        let tb_btn_icon_pt = scry_iced::toolbar::scaled_toolbar_pt(11.5, ctx.ui_font_size);
        let tb_btn_label_pt = scry_iced::toolbar::scaled_toolbar_pt(12.0, ctx.ui_font_size);
        let mut toolbar = Toolbar::new(&p)
            .ui_font_size(ctx.ui_font_size)
            .push_left(scry_iced::icons::icon_label(
                scry_core::IconId::NoteSticky,
                tb_title_pt,
                p.text_primary,
                title_str,
                tb_title_pt,
                p.text_primary,
            ));
        for pill in core.note_toolbar_pills(doc) {
            toolbar = toolbar.push_left(scaled_note_pill(pill, tb_pill_pt, &p));
        }
        toolbar = toolbar.push_right(scry_iced::icons::toolbar_icon_label_button(
            scry_core::IconId::NoteSticky,
            tb_btn_icon_pt,
            "Scratchpad",
            tb_btn_label_pt,
            &p,
            snap.is_panel_open(QUICK_NOTE_PANEL_KEY).then_some(p.accent),
            ViewEvent::Core(NotesMessage::ToggleScratchpad),
        ));

        let query = ctx.search.map(|s| s.query.as_str()).unwrap_or("");
        let highlight_on = ctx.search.map(|s| s.highlight_enabled).unwrap_or(true);
        let search_matcher = if highlight_on {
            scry_plugin_sdk::CompiledTextMatcher::compile_search(query)
        } else {
            scry_plugin_sdk::CompiledTextMatcher::empty()
        };
        let matches = core.matching_indices_for_slug(&route.slug, ctx.is_private, query);
        let current_match = snap
            .tab(tab_id)
            .map(|t| t.search_cursor)
            .and_then(|idx| matches.get(idx).copied());

        let mut col: iced::widget::Column<Element<'a, ViewEvent<NotesMessage, ()>>> =
            column![].spacing(10).padding(20);

        if let Some(d) = doc {
            for (idx, para) in d.paragraphs.iter().enumerate() {
                let is_curr = highlight_on && current_match == Some(idx);
                let is_hit = highlight_on && matches.contains(&idx);
                let ranges = if is_hit {
                    search_matcher.find_ranges(para)
                } else {
                    Vec::new()
                };
                let para_el: Element<'a, ViewEvent<NotesMessage, ()>> = if !ranges.is_empty() {
                    let mut spans: Vec<iced::widget::text::Span<'a, ()>> = Vec::new();
                    let mut cursor = 0usize;
                    let hl_fg = scry_iced::contrast_text_on_highlight(&p);
                    for r in ranges {
                        if r.start > cursor {
                            spans.push(
                                iced::widget::span(para[cursor..r.start].to_string())
                                    .color(p.text_primary),
                            );
                        }
                        spans.push(
                            iced::widget::span(para[r.start..r.end].to_string())
                                .color(hl_fg)
                                .background(p.match_highlight),
                        );
                        cursor = r.end;
                    }
                    if cursor < para.len() {
                        spans.push(
                            iced::widget::span(para[cursor..].to_string()).color(p.text_primary),
                        );
                    }
                    iced::widget::rich_text(spans)
                        .size(para_pt)
                        .selectable(true)
                        .boxed()
                } else {
                    iced::widget::rich_text([iced::widget::span(para.clone()).color(p.text_primary)])
                        .on_link_click(iced::never)
                        .size(para_pt)
                        .selectable(true)
                        .boxed()
                };
                col = col.push(
                    container(para_el)
                    .id(Id::from(format!("note_para_{idx}")))
                    .width(Length::Fill)
                    .padding([10, 14])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some((if is_hit { p.bg_card_hover } else { p.bg_card }).into()),
                        border: iced::Border {
                            color: if is_curr {
                                p.match_highlight
                            } else {
                                p.border_color
                            },
                            width: if is_curr { 2.0 } else { 1.0 },
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed(),
                );
            }

            if !d.cross_links.is_empty() {
                let mut link_row: iced::widget::Row<Element<'a, ViewEvent<NotesMessage, ()>>> =
                    row![text("Links:").size(link_label_pt).color(p.text_secondary).boxed()]
                        .spacing(8)
                        .align_y(Alignment::Center);
                for (idx, (label, url)) in d.cross_links.iter().enumerate() {
                    if let Some(badge) = ctx
                        .hint_mode
                        .and_then(|hm| hm.badge_for(&format!("notes:link:{idx}")))
                    {
                        link_row = link_row.push(scry_iced::hint_mode::view_hint_badge(badge, &p));
                    }
                    link_row = link_row.push(scaled_note_button(
                        label.clone(),
                        link_btn_pt,
                        &p,
                        ViewEvent::Core(NotesMessage::OpenCrossLink(url.clone())),
                    ));
                }
                col = col.push(link_row.boxed());
            }
        }

        let draft_val = snap.tab(tab_id).map(|t| t.draft.as_str()).unwrap_or("");
        let composer = row![
            text_input("Add paragraph to note...", draft_val)
                .size(input_pt)
                .padding([8, 12])
                .width(Length::Fill)
                .style(move |_theme, status| text_input_style(&p, status))
                .on_input(move |v| ViewEvent::Core(NotesMessage::DraftChanged(tab_id, v)))
                .on_submit(ViewEvent::Core(NotesMessage::AppendParagraph(tab_id))),
            scaled_note_button(
                "Append",
                link_btn_pt,
                &p,
                ViewEvent::Core(NotesMessage::AppendParagraph(tab_id)),
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        col = col.push(Space::new().height(Length::Fixed(6.0)).boxed());
        col = col.push(composer.boxed());

        let prev_scroll_y = snap.tabs.get(tab_id).map(|t| t.scroll_y).unwrap_or(0.0);
        PageLayout::view(
            toolbar.view(),
            scry_iced::autoscroll_scrollable_keyed(
                tab_id,
                scrollable(col)
                    .id(Id::from(format!("{NOTES_SCROLLABLE_ID}_{tab_id}")))
                    .on_scroll(move |ev| {
                        let y = ev.viewport.absolute_offset().y;
                        ((y - prev_scroll_y).abs() > 2.0 || (y == 0.0 && prev_scroll_y > 0.0))
                            .then_some(ViewEvent::Core(NotesMessage::Scrolled(tab_id, y)))
                    })
                    .smooth_scroll(ctx.smooth_wheel_scrolling)
                    .height(Length::Fill),
            ),
            &p,
        )
    }

    fn view_panel<'a>(
        &'a self,
        core: &'a NotesCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'a, NotesRoute, NoteTabState>,
        _window_size: iced::Size,
        _is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, ViewEvent<NotesMessage, ()>>> {
        if panel_key != QUICK_NOTE_PANEL_KEY {
            return None;
        }
        let p = palette;
        let target_slug = target_tab.and_then(|tid| snap.route(tid).map(|r| r.slug.as_str()));
        let target_label = match target_slug {
            Some(slug) => format!("Target: notes://{slug}"),
            None => "No active note tab".to_string(),
        };
        let badge = toolbar_pill(target_label, &p);

        let input = text_input("Jot down a quick thought...", &core.scratchpad_draft)
            .size(13)
            .padding([8, 12])
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status))
            .on_input(|v| ViewEvent::Core(NotesMessage::ScratchpadChanged(v)))
            .on_submit(ViewEvent::Core(NotesMessage::CommitScratchpadToActiveNote(
                target_tab,
            )));

        let actions = row![
            toolbar_button(
                "Append to Note",
                &p,
                ViewEvent::Core(NotesMessage::CommitScratchpadToActiveNote(target_tab)),
            ),
            toolbar_button("Clear", &p, ViewEvent::Core(NotesMessage::ClearScratchpad)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap();

        let body = column![
            text("Scratchpad persists across tab switches until committed or cleared.")
                .size(12)
                .color(p.text_muted),
            input,
            actions,
        ]
        .spacing(10)
        .padding(12)
        .width(Length::Fill)
        .boxed();

        Some(
            DockablePanelContent::new("📝 Quick Note Scratchpad", body)
                .with_badge(badge)
                .with_min_size(300.0, 170.0),
        )
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.scroll_prefs = settings.scroll_prefs();
    }

    fn on_core_outcome(
        &mut self,
        _core: &NotesCore,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, NotesRoute, NoteTabState>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<NotesMessage, ()>> {
        execute_scroll_intents_with_scroll_prefs(
            scroll_intents,
            self.scroll_prefs,
            |tid, _| Id::from(format!("{NOTES_SCROLLABLE_ID}_{tid}")),
            |_, item_key, _, _| Id::from(format!("note_para_{item_key}")),
        )
    }
}
