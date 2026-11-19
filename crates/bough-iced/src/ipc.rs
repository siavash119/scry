use std::path::PathBuf;

use bough_core::ExternalOpenRequest;
use iced::Subscription;

pub use bough_runtime::{
    IpcListener, bind_ipc_listener, bind_ipc_listener_for_profile, send_external_open_if_running,
    try_forward_for_profile, try_send_urls_to_running_instance,
};

/// Background `iced::Subscription` listening on `socket_path` for single-instance CLI open requests.
pub fn ipc_listener_subscription(socket_path: PathBuf) -> Subscription<ExternalOpenRequest> {
    Subscription::run_with(socket_path, |path| {
        let path_owned = path.clone();
        iced::stream::channel(
            32,
            move |mut output: iced::futures::channel::mpsc::Sender<ExternalOpenRequest>| async move {
                use iced::futures::SinkExt;

                let Ok(listener) = bind_ipc_listener(&path_owned).await else {
                    std::future::pending::<()>().await;
                    return;
                };

                while let Some(req) = listener.next_request().await {
                    if output.send(req).await.is_err() {
                        break;
                    }
                }
                std::future::pending::<()>().await;
            },
        )
    })
}
