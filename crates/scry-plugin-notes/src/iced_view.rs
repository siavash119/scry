use scry_core::TabId;
use scry_iced::{
    AppPalette, DockablePanelContent, IntoRegisteredPlugin, PageLayout, PluginSnapshot,
    PluginStateRef, PluginView, PluginViewContext, RegisteredPluginBundle,
    Toolbar, ViewEvent, execute_scroll_intents_with_animation, text_input_style, toolbar_button,
    toolbar_pill,
};
use scry_runtime::{PluginUpdateContext, ScrollIntent};
use iced::widget::{Id, Space, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length, Task, Widget};

use crate::{
    NOTES_SCROLLABLE_ID, NoteTabState, NotesCore, NotesMessage, QUICK_NOTE_PANEL_KEY, NotesRoute,
};

/// Iced [`PluginView`] implementation for [`NotesCore`], compiled only when the `"iced"` Cargo feature is enabled.
#[derive(Debug, Default, Clone, Copy)]
pub struct NotesIcedView {
    smooth_keyboard_scrolling: bool,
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
        let doc = core.get_note(&route.slug, ctx.is_private);
        let title_str = doc
            .map(|d| d.title.clone())
            .unwrap_or_else(|| format!("Note: {}", route.slug));

        let mut toolbar = Toolbar::new(&p).title(format!("📝 {}", title_str));
        for pill in core.note_toolbar_pills(doc) {
            toolbar = toolbar.push_pill(pill);
        }
        toolbar = toolbar.push_toggle_button(
            "📝 Scratchpad",
            snap.is_panel_open(QUICK_NOTE_PANEL_KEY),
            ViewEvent::Core(NotesMessage::ToggleScratchpad),
        );

        let query = ctx.search.map(|s| s.query.as_str()).unwrap_or("");
        let highlight_on = ctx.search.map(|s| s.highlight_enabled).unwrap_or(true);
        let search_matcher = if highlight_on {
            scry_runtime::CompiledTextMatcher::compile_search(query)
        } else {
            scry_runtime::CompiledTextMatcher::empty()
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
                let ranges = if is_hit && !is_curr {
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
                    iced::widget::rich_text(spans).size(14).boxed()
                } else {
                    text(para.clone())
                        .size(14)
                        .color(if is_curr {
                            scry_iced::contrast_text_on_highlight(&p)
                        } else {
                            p.text_primary
                        })
                        .boxed()
                };
                col = col.push(
                    container(para_el)
                    .id(Id::from(format!("note_para_{idx}")))
                    .width(Length::Fill)
                    .padding([10, 14])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(
                            if is_curr {
                                p.match_highlight
                            } else if is_hit {
                                p.bg_card_hover
                            } else {
                                p.bg_card
                            }
                            .into(),
                        ),
                        border: iced::Border {
                            color: p.border_color,
                            width: 1.0,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed(),
                );
            }

            if !d.cross_links.is_empty() {
                let mut link_row: iced::widget::Row<Element<'a, ViewEvent<NotesMessage, ()>>> =
                    row![text("Links:").size(13).color(p.text_secondary).boxed()]
                        .spacing(8)
                        .align_y(Alignment::Center);
                for (label, url) in &d.cross_links {
                    link_row = link_row.push(toolbar_button(
                        label.clone(),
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
                .size(13)
                .padding([8, 12])
                .width(Length::Fill)
                .style(move |_theme, status| text_input_style(&p, status))
                .on_input(move |v| ViewEvent::Core(NotesMessage::DraftChanged(tab_id, v)))
                .on_submit(ViewEvent::Core(NotesMessage::AppendParagraph(tab_id))),
            toolbar_button(
                "Append",
                &p,
                ViewEvent::Core(NotesMessage::AppendParagraph(tab_id)),
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        col = col.push(Space::new().height(Length::Fixed(6.0)).boxed());
        col = col.push(composer.boxed());

        PageLayout::view(
            toolbar.view(),
            scrollable(col)
                .id(Id::new(NOTES_SCROLLABLE_ID))
                .auto_scroll(true)
                .smooth_scroll(ctx.smooth_wheel_scrolling)
                .height(Length::Fill)
                .boxed(),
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
        self.smooth_keyboard_scrolling = settings.smooth_keyboard_scrolling;
    }

    fn on_core_outcome(
        &mut self,
        _core: &NotesCore,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, NotesRoute, NoteTabState>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<NotesMessage, ()>> {
        execute_scroll_intents_with_animation(
            scroll_intents,
            self.smooth_keyboard_scrolling,
            |_, _| Id::new(NOTES_SCROLLABLE_ID),
            |_, item_key, _, _| Id::from(format!("note_para_{item_key}")),
        )
    }
}
