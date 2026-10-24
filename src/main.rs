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

    // Optimize WebKitGTK and GStreamer video playback performance:
    // 1. Disable DMA-BUF renderer on Linux (prevents NVIDIA compositor stall and 100% CPU memory copies)
    if std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").is_err() {
        unsafe {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
    }
    // 2. Force hardware compositing mode
    if std::env::var("WEBKIT_FORCE_COMPOSITING_MODE").is_err() {
        unsafe {
            std::env::set_var("WEBKIT_FORCE_COMPOSITING_MODE", "1");
        }
    }
    // 3. Prioritize hardware decoders when present without spawning multi-threaded CPU thread pools
    if std::env::var("GST_PLUGIN_FEATURE_RANK").is_err() {
        unsafe {
            std::env::set_var("GST_PLUGIN_FEATURE_RANK", "vavp9dec:MAX,vah264dec:MAX");
        }
    }

    rschan::model::api::ensure_media_server_started();

    let cfg = Config::new()
        .with_disable_drag_drop_handler(true)
        .with_custom_protocol("archive", move |_webview_id, request| {
            handle_archive_request(&request)
        })
        // .with_custom_protocol("media".to_string(), |_webview_id, request| {

        //     let path = request.uri().to_string();
        //     let media_path = path.strip_prefix("media://file").unwrap_or_default();
        //     if let Ok(mut file) = File::open(media_path) {
        //         let mut buf = Vec::new();
        //         if file.read_to_end(&mut buf).is_ok() {
        //             return dioxus::desktop::wry::http::Response::builder()
        //                 .header("Content-Type", "video/mp4")
        //                 .body(buf.into())
        //                 .unwrap();
        //         }
        //     }
        //     // let path = request.uri().to_string();
        //     // let b64_path = path.strip_prefix("media://").unwrap_or_default().strip_suffix('/').unwrap_or_default();
        //     // // let b64_path = request.uri().path().trim_start_matches('/');
        //     // // 2. Decode the Base64 string back into the true absolute path bytes
        //     // if let Ok(decoded_bytes) = URL_SAFE_NO_PAD.decode(b64_path) {
        //     //     if let Ok(absolute_path) = String::from_utf8(decoded_bytes) {
                    
        //     //         // 3. Attempt to stream the file from the absolute external path
        //     //         if let Ok(mut file) = File::open(&absolute_path) {
        //     //             let mut buf = Vec::new();
        //     //             if file.read_to_end(&mut buf).is_ok() {
        //     //                 return dioxus::desktop::wry::http::Response::builder()
        //     //                     .header("Content-Type", "video/mp4")
        //     //                     .body(buf.into())
        //     //                     .unwrap();
        //     //             }
        //     //         }
        //     //     }
        //     // }
        //     // Return 404 if anything fails
        //     dioxus::desktop::wry::http::Response::builder()
        //         .status(404)
        //         .body(Vec::new().into())
        //         .unwrap()
        // })
        .with_window(
            WindowBuilder::new()
                .with_title("rschan - 4chan Browser")
                .with_inner_size(dioxus::desktop::LogicalSize::new(1280.0, 840.0)),
        );
    LaunchBuilder::desktop().with_cfg(cfg).launch(App);
}
