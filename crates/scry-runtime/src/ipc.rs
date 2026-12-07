#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::time::Duration;

use scry_core::ExternalOpenRequest;

use crate::agent_bridge::{IpcRpcRequest, IpcRpcResponse};
use crate::profile::ShellProfile;

fn parse_normalized_toolkit(raw: &str) -> Result<String, String> {
    let norm = raw.trim().to_ascii_lowercase();
    if matches!(norm.as_str(), "iced" | "egui") {
        Ok(norm)
    } else {
        Err(format!(
            "Invalid value '{raw}' for --toolkit (expected 'iced' or 'egui')"
        ))
    }
}

/// Extracts any `--toolkit <iced|egui>` or `--toolkit=<iced|egui>` flags occurring before `--`,
/// returning `Ok((toolkit_opt, remaining_args))` or a descriptive validation error.
pub fn strip_toolkit_args<I, S>(args: I) -> Result<(Option<String>, Vec<String>), String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    let mut toolkit: Option<String> = None;
    let mut rest = Vec::with_capacity(raw.len());
    let mut idx = 0;
    while idx < raw.len() {
        let arg = raw[idx].as_str();
        if arg == "--" {
            rest.extend_from_slice(&raw[idx..]);
            break;
        } else if arg == "--toolkit" {
            let Some(val) = raw.get(idx + 1) else {
                return Err("Missing value for --toolkit <iced|egui>".to_string());
            };
            toolkit = Some(parse_normalized_toolkit(val)?);
            idx += 2;
            continue;
        } else if let Some(val) = arg.strip_prefix("--toolkit=") {
            if val.trim().is_empty() {
                return Err("Missing value for --toolkit <iced|egui>".to_string());
            }
            toolkit = Some(parse_normalized_toolkit(val)?);
            idx += 1;
            continue;
        }
        rest.push(raw[idx].clone());
        idx += 1;
    }
    Ok((toolkit, rest))
}

/// Resolves an explicit UI toolkit override from CLI `--toolkit <iced|egui>`, returning
/// `Ok(None)` when not specified.
pub fn peek_cli_toolkit(raw_args: &[String]) -> Result<Option<String>, String> {
    let (cli_tk, _) = strip_toolkit_args(raw_args)?;
    Ok(cli_tk)
}

/// Resolves the UI toolkit (`Some("iced")`, `Some("egui")`, or `None` for headless zero-GUI
/// builds) from CLI `--toolkit <iced|egui>` and compiled Cargo frontend features.
pub fn resolve_launch_toolkit(
    raw_args: &[String],
    has_iced: bool,
    has_egui: bool,
) -> Result<Option<&'static str>, String> {
    match peek_cli_toolkit(raw_args)?.as_deref() {
        Some("egui") => {
            if has_egui {
                Ok(Some("egui"))
            } else {
                Err(
                    "Toolkit 'egui' is not compiled into this binary (enable Cargo feature `egui` or `egui-glow`)"
                        .to_string(),
                )
            }
        }
        Some("iced") => {
            if has_iced {
                Ok(Some("iced"))
            } else {
                Err(
                    "Toolkit 'iced' is not compiled into this binary (enable Cargo feature `iced`)"
                        .to_string(),
                )
            }
        }
        _ => {
            if has_iced {
                Ok(Some("iced"))
            } else if has_egui {
                Ok(Some("egui"))
            } else {
                Ok(None)
            }
        }
    }
}

/// Resolves the UI toolkit (`Some("iced")`, `Some("egui")`, or `None` for headless zero-GUI
/// builds) from `std::env::args()`, printing a diagnostic and exiting with status `1` when an
/// unavailable or invalid `--toolkit` flag is passed.
pub fn resolve_process_launch_toolkit(has_iced: bool, has_egui: bool) -> Option<&'static str> {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    match resolve_launch_toolkit(&raw_args, has_iced, has_egui) {
        Ok(tk) => tk,
        Err(err) => {
            eprintln!("Error: {err}");
            std::process::exit(1);
        }
    }
}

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
        let _ = (socket_path, request);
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

/// Cloneable one-shot reply handle for responding to an [`IpcRpcRequest`] over a live Unix socket.
#[derive(Clone)]
pub struct IpcRpcReplySender {
    tx: Arc<Mutex<Option<tokio::sync::oneshot::Sender<IpcRpcResponse>>>>,
}

impl std::fmt::Debug for IpcRpcReplySender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IpcRpcReplySender").finish()
    }
}

impl IpcRpcReplySender {
    pub fn new(tx: tokio::sync::oneshot::Sender<IpcRpcResponse>) -> Self {
        Self {
            tx: Arc::new(Mutex::new(Some(tx))),
        }
    }

    pub fn send(&self, response: IpcRpcResponse) {
        if let Ok(mut guard) = self.tx.lock()
            && let Some(tx) = guard.take()
        {
            let _ = tx.send(response);
        }
    }
}

/// Incoming local Unix IPC message: either a legacy fire-and-forget [`ExternalOpenRequest`]
/// or a request/response [`IpcRpcRequest`] carrying a reply channel.
#[derive(Debug, Clone)]
pub enum IpcIncoming {
    ExternalOpen(ExternalOpenRequest),
    Rpc {
        request: IpcRpcRequest,
        reply: IpcRpcReplySender,
    },
}

/// Sends a synchronous request/response [`IpcRpcRequest`] to a specific Unix domain socket.
/// Returns `None` if no live instance is listening (without deleting sockets owned by other toolkits).
pub fn send_ipc_rpc_on_socket(
    socket_path: &Path,
    request: &IpcRpcRequest,
) -> Option<IpcRpcResponse> {
    #[cfg(unix)]
    {
        if !socket_path.exists() {
            return None;
        }
        let Ok(mut stream) = std::os::unix::net::UnixStream::connect(socket_path) else {
            return None;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));

        let Ok(mut line) = serde_json::to_string(request) else {
            return None;
        };
        line.push('\n');
        if stream.write_all(line.as_bytes()).is_err() || stream.flush().is_err() {
            return None;
        }

        let mut reply_line = String::new();
        let mut reader = BufReader::new(stream);
        if reader.read_line(&mut reply_line).is_err() {
            return None;
        }
        serde_json::from_str::<IpcRpcResponse>(reply_line.trim()).ok()
    }
    #[cfg(not(unix))]
    {
        let _ = (socket_path, request);
        None
    }
}

/// Discovers a live `<app_id>-<toolkit>.sock` for `profile` (preferring `profile.runtime_socket_path`,
/// then scanning sibling `<app_id>-*.sock` files in the same directory) and sends `request`.
pub fn send_ipc_rpc_discover(
    profile: &ShellProfile,
    request: &IpcRpcRequest,
) -> Option<(String, IpcRpcResponse)> {
    if !profile.ipc_enabled {
        return None;
    }
    if let Some(resp) = send_ipc_rpc_on_socket(&profile.runtime_socket_path, request) {
        return Some((profile.toolkit_id.clone(), resp));
    }
    let dir = profile.runtime_socket_path.parent()?;
    let prefix = format!("{}-", profile.app_id);
    let mut candidates: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path == profile.runtime_socket_path {
                return None;
            }
            let name = path.file_name()?.to_str()?;
            let rest = name.strip_prefix(&prefix)?;
            let toolkit = rest.strip_suffix(".sock")?.to_string();
            Some((toolkit, path))
        })
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    for (toolkit, path) in candidates {
        if let Some(resp) = send_ipc_rpc_on_socket(&path, request) {
            return Some((toolkit, resp));
        }
    }
    None
}

/// Bound single-instance Unix domain socket listener receiving [`ExternalOpenRequest`] and [`IpcRpcRequest`] payloads.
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
        loop {
            match self.next_incoming().await? {
                IpcIncoming::ExternalOpen(req) => return Some(req),
                IpcIncoming::Rpc { reply, .. } => {
                    reply.send(IpcRpcResponse::Error {
                        message: "RPC handler unavailable on legacy listener".to_string(),
                    });
                }
            }
        }
    }

    /// Awaits the next incoming IPC message — either a legacy [`ExternalOpenRequest`] (immediately
    /// acked with `"OK\n"`) or a request/response [`IpcRpcRequest`] whose reply is written back
    /// over the open Unix stream once the shell responds.
    pub async fn next_incoming(&self) -> Option<IpcIncoming> {
        #[cfg(unix)]
        {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            loop {
                let Ok((stream, _)) = self.listener.accept().await else {
                    continue;
                };
                let (read_half, mut write_half) = stream.into_split();
                let mut lines = tokio::io::BufReader::new(read_half).lines();
                let Ok(Some(line)) = lines.next_line().await else {
                    continue;
                };
                if let Ok(rpc_req) = serde_json::from_str::<IpcRpcRequest>(&line) {
                    let (tx, rx) = tokio::sync::oneshot::channel::<IpcRpcResponse>();
                    tokio::spawn(async move {
                        let resp =
                            match tokio::time::timeout(Duration::from_secs(3), rx).await {
                                Ok(Ok(r)) => r,
                                _ => IpcRpcResponse::Error {
                                    message: "Timed out waiting for shell IPC response".to_string(),
                                },
                            };
                        if let Ok(mut encoded) = serde_json::to_string(&resp) {
                            encoded.push('\n');
                            let _ = write_half.write_all(encoded.as_bytes()).await;
                            let _ = write_half.flush().await;
                        }
                    });
                    return Some(IpcIncoming::Rpc {
                        request: rpc_req,
                        reply: IpcRpcReplySender::new(tx),
                    });
                }
                if let Ok(req) = serde_json::from_str::<ExternalOpenRequest>(&line) {
                    let _ = write_half.write_all(b"OK\n").await;
                    let _ = write_half.flush().await;
                    return Some(IpcIncoming::ExternalOpen(req));
                }
            }
        }
        #[cfg(not(unix))]
        {
            std::future::pending::<Option<IpcIncoming>>().await
        }
    }
}

/// Creates the parent directory (if needed), removes any stale socket file at `socket_path`, and
/// binds a new [`IpcListener`] with owner-only `0600` permissions on Unix.
pub async fn bind_ipc_listener(socket_path: &Path) -> std::io::Result<IpcListener> {
    let owned = socket_path.to_path_buf();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(parent) = owned.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        let _ = tokio::fs::remove_file(&owned).await;
        let listener = tokio::net::UnixListener::bind(&owned)?;
        let _ = std::fs::set_permissions(&owned, std::fs::Permissions::from_mode(0o600));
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
