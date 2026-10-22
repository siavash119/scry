use dioxus::prelude::*;

/// Sleek in-content bottom search bar for finding posts and jumping between results.
#[component]
pub fn BottomSearchBar(
    query: Signal<String>,
    match_count: usize,
    current_match_idx: Option<usize>,
    on_next: EventHandler<()>,
    on_prev: EventHandler<()>,
    on_close: EventHandler<()>,
) -> Element {
    let q_str = query.read().clone();
    let is_empty = q_str.trim().is_empty();

    let badge_text = if is_empty {
        String::new()
    } else if match_count == 0 {
        "No matches".to_string()
    } else if let Some(idx) = current_match_idx {
        format!("{} of {}", idx + 1, match_count)
    } else {
        format!("{} matches", match_count)
    };

    let has_matches = !is_empty && match_count > 0;

    rsx! {
        div {
            class: "bottom-search-bar",
            div {
                class: "bottom-search-input-wrapper",
                span { class: "search-icon", "🔍" }
                input {
                    id: "bottom-search-input",
                    class: "bottom-search-input",
                    r#type: "text",
                    placeholder: "Search posts (Enter / n: next, Shift+Enter / N: prev, Esc: close)...",
                    autofocus: true,
                    value: "{q_str}",
                    onmounted: move |e| {
                        spawn(async move {
                            let _ = e.set_focus(true).await;
                        });
                        let _ = document::eval("let el = document.querySelector('.tab-pane-container.is-active .bottom-search-input') || document.querySelector('.bottom-search-input'); if (el && el.select) el.select();");
                    },
                    oninput: move |e| query.set(e.value()),
                    onkeydown: move |e| {
                        e.stop_propagation();
                        match e.key() {
                            Key::Enter => {
                                e.prevent_default();
                                if e.modifiers().shift() {
                                    on_prev.call(());
                                } else {
                                    on_next.call(());
                                }
                                let _ = document::eval("if (window.__rschan_focus_content) window.__rschan_focus_content(); else { let el = document.querySelector('.app-root'); if (el) el.focus(); }");
                            }
                            Key::Escape => {
                                e.prevent_default();
                                on_close.call(());
                                let _ = document::eval("if (window.__rschan_focus_content) window.__rschan_focus_content(); else { let el = document.querySelector('.app-root'); if (el) el.focus(); }");
                            }
                            Key::ArrowDown => {
                                e.prevent_default();
                                on_next.call(());
                            }
                            Key::ArrowUp => {
                                e.prevent_default();
                                on_prev.call(());
                            }
                            Key::F3 => {
                                e.prevent_default();
                                if e.modifiers().shift() {
                                    on_prev.call(());
                                } else {
                                    on_next.call(());
                                }
                            }
                            _ => {}
                        }
                    },
                }
                if !badge_text.is_empty() {
                    span {
                        class: format!("search-matches-badge {}", if has_matches { "has-matches" } else { "" }),
                        "{badge_text}"
                    }
                }
            }
            button {
                class: "search-nav-btn",
                title: "Previous result (N / Shift+Enter)",
                disabled: match_count == 0,
                onclick: move |_| on_prev.call(()),
                "▲ Prev (N)"
            }
            button {
                class: "search-nav-btn",
                title: "Next result (n / Enter)",
                disabled: match_count == 0,
                onclick: move |_| on_next.call(()),
                "▼ Next (n)"
            }
            button {
                class: "search-close-btn",
                title: "Close search (Esc)",
                onclick: move |_| on_close.call(()),
                "×"
            }
        }
    }
}
