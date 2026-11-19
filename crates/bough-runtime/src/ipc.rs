use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use bough_core::ExternalOpenRequest;

use crate::profile::ShellProfile;

/// Extracts any `--no-ipc` flags occurring before `--`, returning `(no_ipc, remaining_args)`.
pub fn strip_no_ipc_args<I, S>(args: I) -> (bool, Vec<String>)
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    let mut no_ipc = false;
    let mut rest = Vec::with_capacity(raw.len());
    let mut idx = 0;
    while idx < raw.len() {
        let arg = raw[idx].as_str();
        if arg == "--" {
            rest.extend_from_slice(&raw[idx..]);
            break;
        } else if arg == "--no-ipc" {
            no_ipc = true;
            idx += 1;
            continue;
        }
        rest.push(raw[idx].clone());
        idx += 1;
    }
    (no_ipc, rest)
}

/// Attempts to forward `request` to an already-running shell instance listening on `socket_path`.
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
        let _ = socket_path;
        false
    }
}

/// Alias for [`send_external_open_if_running`].
pub fn try_send_urls_to_running_instance(socket_path: &Path, request: &ExternalOpenRequest) -> bool {
    send_external_open_if_running(socket_path, request)
}

/// Attempts to forward `request` to a running instance for `profile`, returning `false` immediately
/// when `!profile.ipc_enabled`.
pub fn try_forward_for_profile(profile: &ShellProfile, request: &ExternalOpenRequest) -> bool {
    if !profile.ipc_enabled {
        return false;
    }
    send_external_open_if_running(&profile.runtime_socket_path, request)
}

/// Bound single-instance Unix domain socket listener receiving [`ExternalOpenRequest`] payloads.
#[derive(Debug)]
pub struct IpcListener {
    socket_path: PathBuf,
    #[cfg(unix)]
    listener: tokio::net::UnixListener,
}

impl IpcListener {
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Awaits the next valid [`ExternalOpenRequest`] over the Unix socket and acknowledges with `"OK\n"`.
    pub async fn next_request(&self) -> Option<ExternalOpenRequest> {
        #[cfg(unix)]
        {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            loop {
                let Ok((mut stream, _)) = self.listener.accept().await else {
                    continue;
                };
                let (read_half, mut write_half) = stream.split();
                let mut lines = tokio::io::BufReader::new(read_half).lines();
                if let Ok(Some(line)) = lines.next_line().await
                    && let Ok(req) = serde_json::from_str::<ExternalOpenRequest>(&line)
                {
                    let _ = write_half.write_all(b"OK\n").await;
                    let _ = write_half.flush().await;
                    return Some(req);
                }
            }
        }
        #[cfg(not(unix))]
        {
            std::future::pending::<Option<ExternalOpenRequest>>().await
        }
    }
}

/// Creates the parent directory (if needed), removes any stale socket file at `socket_path`, and
/// binds a new [`IpcListener`].
pub async fn bind_ipc_listener(socket_path: &Path) -> std::io::Result<IpcListener> {
    let owned = socket_path.to_path_buf();
    #[cfg(unix)]
    {
        if let Some(parent) = owned.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        let _ = tokio::fs::remove_file(&owned).await;
        let listener = tokio::net::UnixListener::bind(&owned)?;
        Ok(IpcListener {
            socket_path: owned,
            listener,
        })
    }
    #[cfg(not(unix))]
    {
        Ok(IpcListener { socket_path: owned })
    }
}

/// Binds an [`IpcListener`] for `profile` when `profile.ipc_enabled` is `true`, or returns `Ok(None)`
/// when IPC is disabled (e.g. sandboxed profiles or `--no-ipc` side-by-side runs).
pub async fn bind_ipc_listener_for_profile(
    profile: &ShellProfile,
) -> std::io::Result<Option<IpcListener>> {
    if !profile.ipc_enabled {
        return Ok(None);
    }
    bind_ipc_listener(&profile.runtime_socket_path)
        .await
        .map(Some)
}
