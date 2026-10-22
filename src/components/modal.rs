use dioxus::prelude::*;
use crate::model::settings::AppSettings;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModalType {
    Settings,
}

#[component]
pub fn ModalManager(
    mut active_modal: Signal<Option<ModalType>>,
    settings: Signal<AppSettings>,
) -> Element {
    let current_modal = active_modal.read().clone();

    match current_modal {
        Some(ModalType::Settings) => rsx! {
            SettingsModal {
                settings: settings,
                on_close: move |_| active_modal.set(None),
            }
        },
        None => rsx! {},
    }
}

#[component]
fn SettingsModal(
    mut settings: Signal<AppSettings>,
    on_close: EventHandler<()>,
) -> Element {
    let mut storage_dir = use_signal(|| {
        settings.read().storage_directory.to_string_lossy().to_string()
    });
    let mut api_url = use_signal(|| settings.read().api_base_url.clone());
    let mut auto_update = use_signal(|| settings.read().auto_update_threads);

    rsx! {
        div {
            class: "modal-backdrop",
            onclick: move |_| on_close.call(()),
            div {
                class: "modal-dialog modal-lg",
                onclick: move |e| e.stop_propagation(),

                div {
                    class: "modal-header",
                    h2 { class: "modal-title", "⚙ Application Settings" }
                    button {
                        class: "btn-close",
                        onclick: move |_| on_close.call(()),
                        "×"
                    }
                }

                div {
                    class: "modal-body",
                    div {
                        class: "form-group",
                        label { "Archive Storage Directory (Rule 3):" }
                        input {
                            class: "form-control",
                            value: "{storage_dir}",
                            oninput: move |e| storage_dir.set(e.value()),
                            onkeydown: move |e| e.stop_propagation(),
                        }
                        span { class: "form-help", "User-defined directory where viewed boards, threads, and media will be saved." }
                    }

                    div {
                        class: "form-group",
                        label { "API Base Endpoint (Rule 2):" }
                        input {
                            class: "form-control",
                            value: "{api_url}",
                            oninput: move |e| api_url.set(e.value()),
                            onkeydown: move |e| e.stop_propagation(),
                        }
                        span { class: "form-help", "Reference endpoint is https://a.4cdn.org. Other imageboard endpoints can be configured." }
                    }

                    div {
                        class: "form-group",
                        label {
                            style: "display: flex; align-items: center; gap: 8px; cursor: pointer; user-select: none;",
                            input {
                                r#type: "checkbox",
                                checked: *auto_update.read(),
                                onchange: move |e| auto_update.set(e.checked()),
                            }
                            span { "Automatically fetch new thread replies every 30 seconds" }
                        }
                        span { class: "form-help", "When enabled, thread views will periodically check for and display new posts every 30 seconds." }
                    }
                }

                div {
                    class: "modal-footer",
                    button {
                        class: "btn btn-secondary",
                        onclick: move |_| on_close.call(()),
                        "Cancel"
                    }
                    button {
                        class: "btn btn-primary",
                        onclick: move |_| {
                            let dir = storage_dir.read().trim().to_string();
                            let url = api_url.read().trim().to_string();

                            let mut s = settings.write();
                            if !dir.is_empty() {
                                s.storage_directory = PathBuf::from(dir);
                            }
                            if !url.is_empty() {
                                s.api_base_url = url;
                            }
                            s.auto_update_threads = *auto_update.read();
                            on_close.call(());
                        },
                        "Save Settings"
                    }
                }
            }
        }
    }
}
