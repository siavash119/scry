use dioxus::desktop::{Config, WindowBuilder};
use dioxus::prelude::*;
use rschan::app::App;
use rschan::model::api::client::handle_archive_request;

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            *s
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "unknown panic payload"
        };
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        eprintln!("rschan caught panic at [{}]: {}", loc, msg);
    }));

    rschan::model::api::ensure_media_server_started();

    let cfg = Config::new()
        .with_disable_drag_drop_handler(true)
        .with_custom_protocol("archive", move |_webview_id, request| {
            handle_archive_request(&request)
        })
        .with_window(
            WindowBuilder::new()
                .with_title("rschan - 4chan Browser")
                .with_inner_size(dioxus::desktop::LogicalSize::new(1280.0, 840.0)),
        );
    LaunchBuilder::desktop().with_cfg(cfg).launch(App);
}
