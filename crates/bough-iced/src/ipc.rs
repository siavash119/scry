use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use bough_core::ExternalOpenRequest;
use iced::Subscription;

/// Attempts to forward `request` to an already-running `BrowserShell` instance listening on `socket_path`.
/// Returns `true` if a live instance accepted the request (so the CLI caller can exit `0`), or `false`
/// if no live instance is listening (cleaning up any stale socket file left by an unclean exit).
pub fn send_external_open_if_running(socket_path: &Path, request: &ExternalOpenRequest) -> bool {
    #[cfg(unix)]
    {
        if !socket_path.exists() {
            return false;
        }
        let Ok(mut stream) = std::os::unix::net::UnixStream::connect(socket_path) else {
            let _ = std::fs::remove_file(socket_path);
            return false;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));

        let Ok(mut line) = serde_json::to_string(request) else {
            return false;
        };
        line.push('\n');
        if stream.write_all(line.as_bytes()).is_err() || stream.flush().is_err() {
            return false;
        }

        let mut ack = String::new();
        let mut reader = BufReader::new(stream);
        reader.read_line(&mut ack).is_ok() && ack.trim() == "OK"
    }
    #[cfg(not(unix))]
    {
        let _ = (socket_path, request);
        false
    }
}

/// Background `iced::Subscription` listening on `socket_path` for single-instance CLI open requests.
pub fn ipc_listener_subscription(socket_path: PathBuf) -> Subscription<ExternalOpenRequest> {
    Subscription::run_with(socket_path, |path| {
        let path_owned = path.clone();
        iced::stream::channel(
            32,
            move |mut output: iced::futures::channel::mpsc::Sender<ExternalOpenRequest>| async move {
                #[cfg(unix)]
                {
                    use iced::futures::SinkExt;
                    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

                    if let Some(parent) = path_owned.parent() {
                        let _ = tokio::fs::create_dir_all(parent).await;
                    }
                    let _ = tokio::fs::remove_file(&path_owned).await;

                    let Ok(listener) = tokio::net::UnixListener::bind(&path_owned) else {
                        std::future::pending::<()>().await;
                        return;
                    };

                    loop {
                        let Ok((mut stream, _)) = listener.accept().await else {
                            continue;
                        };
                        let (read_half, mut write_half) = stream.split();
                        let mut lines = tokio::io::BufReader::new(read_half).lines();
                        if let Ok(Some(line)) = lines.next_line().await
                            && let Ok(req) = serde_json::from_str::<ExternalOpenRequest>(&line)
                        {
                            let _ = write_half.write_all(b"OK\n").await;
                            let _ = write_half.flush().await;
                            let _ = output.send(req).await;
                        }
                    }
                }
                #[cfg(not(unix))]
                {
                    let _ = (&path_owned, &mut output);
                    std::future::pending::<()>().await;
                }
            },
        )
    })
}
