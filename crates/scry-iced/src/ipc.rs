use std::path::PathBuf;

use scry_core::ExternalOpenRequest;
use iced::Subscription;

pub use scry_runtime::{
    IpcIncoming, IpcListener, IpcRpcReplySender, bind_ipc_listener, bind_ipc_listener_for_profile,
    send_external_open_if_running, try_forward_for_profile, try_send_urls_to_running_instance,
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

/// Background `iced::Subscription` listening on `socket_path` for both legacy [`ExternalOpenRequest`]
/// messages and request/response `AgentBridge` [`scry_runtime::IpcRpcRequest`] payloads.
pub fn ipc_incoming_subscription(socket_path: PathBuf) -> Subscription<IpcIncoming> {
    Subscription::run_with(socket_path, |path| {
        let path_owned = path.clone();
        iced::stream::channel(
            32,
            move |mut output: iced::futures::channel::mpsc::Sender<IpcIncoming>| async move {
                use iced::futures::SinkExt;

                let Ok(listener) = bind_ipc_listener(&path_owned).await else {
                    std::future::pending::<()>().await;
                    return;
                };

                while let Some(inc) = listener.next_incoming().await {
                    if output.send(inc).await.is_err() {
                        break;
                    }
                }
                std::future::pending::<()>().await;
            },
        )
    })
}
