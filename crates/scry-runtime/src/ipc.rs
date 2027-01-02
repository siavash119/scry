#[cfg(any(unix, windows, test))]
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
#[cfg(any(unix, windows, test))]
use std::time::Duration;

#[cfg(any(unix, windows, test))]
const IPC_RPC_REPLY_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(any(unix, windows, test))]
const MAX_IPC_LINE_BYTES: u64 = 256 * 1024;
#[cfg(any(unix, windows, test))]
const IPC_READ_LINE_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(any(unix, windows))]
const MAX_CONCURRENT_IPC_READERS: usize = 16;
const IPC_INCOMING_CHANNEL_CAPACITY: usize = 64;

use scry_core::ExternalOpenRequest;
use sha2::{Digest, Sha256};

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

/// Derives a deterministic, local-only Windows Named Pipe path (`\\.\pipe\scry-<stem>-<16hex>`)
/// from a profile's `runtime_socket_path`, isolating apps, toolkits, and sandboxes while staying
/// well under Windows's 256-character pipe name limit.
pub fn windows_pipe_name_for_socket_path(socket_path: &Path) -> String {
    let normalized = socket_path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let file_name = normalized.rsplit('/').next().unwrap_or("scry");
    let raw_stem = file_name
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(file_name);
    let sanitized_stem: String = raw_stem
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    let stem = if sanitized_stem.is_empty() {
        "scry".to_string()
    } else {
        sanitized_stem
    };
    let digest = Sha256::digest(normalized.as_bytes());
    let mut hex = String::with_capacity(16);
    for b in &digest[..8] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    format!(r"\\.\pipe\scry-{stem}-{hex}")
}

#[cfg(windows)]
fn open_windows_named_pipe_with_retry(pipe_name: &str) -> std::io::Result<std::fs::File> {
    const ERROR_PIPE_BUSY: i32 = 231;
    let mut attempts = 0u8;
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_name)
        {
            Ok(file) => return Ok(file),
            Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempts < 5 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(err) => return Err(err),
        }
    }
}

/// Transport-agnostic client protocol for [`ExternalOpenRequest`]: writes a single JSON line
/// and expects `"OK\n"` back over `stream`.
#[cfg(any(unix, windows, test))]
fn send_external_open_over_stream<S: Read + Write>(
    mut stream: S,
    request: &ExternalOpenRequest,
) -> bool {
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

/// Transport-agnostic client protocol for [`IpcRpcRequest`]: writes a single JSON line and reads
/// one JSON-encoded [`IpcRpcResponse`] line back over `stream`.
#[cfg(any(unix, windows, test))]
fn send_ipc_rpc_over_stream<S: Read + Write>(
    mut stream: S,
    request: &IpcRpcRequest,
) -> Option<IpcRpcResponse> {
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

/// Transport-agnostic server protocol for a single accepted IPC stream: reads one bounded JSON
/// line (capped at 256 KiB and 2s read timeout), immediately acknowledges [`ExternalOpenRequest`]
/// with `"OK\n"`, or spawns a timed `oneshot` reply responder for [`IpcRpcRequest`]. Returns
/// `None` on EOF, timeout, oversized line, or malformed payload.
#[cfg(any(unix, windows, test))]
async fn handle_incoming_stream<R, W>(
    read_half: R,
    mut write_half: W,
    rpc_timeout: Duration,
) -> Option<IpcIncoming>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

    let limited = read_half.take(MAX_IPC_LINE_BYTES + 1);
    let mut reader = tokio::io::BufReader::new(limited);
    let mut line = String::new();
    let read_res = tokio::time::timeout(IPC_READ_LINE_TIMEOUT, reader.read_line(&mut line)).await;
    let Ok(Ok(n)) = read_res else {
        return None;
    };
    if n == 0 || (line.len() as u64) > MAX_IPC_LINE_BYTES {
        return None;
    }
    let trimmed = line.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(rpc_req) = serde_json::from_str::<IpcRpcRequest>(trimmed) {
        let (tx, rx) = tokio::sync::oneshot::channel::<IpcRpcResponse>();
        tokio::spawn(async move {
            let resp = match tokio::time::timeout(rpc_timeout, rx).await {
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
    if let Ok(req) = serde_json::from_str::<ExternalOpenRequest>(trimmed) {
        let _ = write_half.write_all(b"OK\n").await;
        let _ = write_half.flush().await;
        return Some(IpcIncoming::ExternalOpen(req));
    }
    None
}

/// Attempts to forward `request` to an already-running shell instance listening on `socket_path`.
/// Returns `true` if a live instance accepted the request (so the CLI caller can exit `0`), or `false`
/// if no live instance is listening (cleaning up any stale socket/marker file left by an unclean exit).
pub fn send_external_open_if_running(socket_path: &Path, request: &ExternalOpenRequest) -> bool {
    #[cfg(unix)]
    {
        if !socket_path.exists() {
            return false;
        }
        let Ok(stream) = std::os::unix::net::UnixStream::connect(socket_path) else {
            let _ = std::fs::remove_file(socket_path);
            return false;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        send_external_open_over_stream(stream, request)
    }
    #[cfg(windows)]
    {
        let pipe_name = windows_pipe_name_for_socket_path(socket_path);
        let pipe = match open_windows_named_pipe_with_retry(&pipe_name) {
            Ok(p) => p,
            Err(err) => {
                if err.kind() == std::io::ErrorKind::NotFound {
                    let _ = std::fs::remove_file(socket_path);
                }
                return false;
            }
        };
        send_external_open_over_stream(pipe, request)
    }
    #[cfg(not(any(unix, windows)))]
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
        let Ok(stream) = std::os::unix::net::UnixStream::connect(socket_path) else {
            return None;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_read_timeout(Some(IPC_RPC_REPLY_TIMEOUT));
        send_ipc_rpc_over_stream(stream, request)
    }
    #[cfg(windows)]
    {
        let pipe_name = windows_pipe_name_for_socket_path(socket_path);
        let Ok(pipe) = open_windows_named_pipe_with_retry(&pipe_name) else {
            return None;
        };
        send_ipc_rpc_over_stream(pipe, request)
    }
    #[cfg(not(any(unix, windows)))]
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

/// Bound single-instance local IPC listener (Unix domain socket on Unix, local-only Named Pipe
/// on Windows) receiving [`ExternalOpenRequest`] and [`IpcRpcRequest`] payloads through a
/// bounded concurrent accept/reader pipeline so a stalled client cannot block `accept()`.
#[derive(Debug)]
pub struct IpcListener {
    socket_path: PathBuf,
    rx: tokio::sync::Mutex<tokio::sync::mpsc::Receiver<IpcIncoming>>,
    #[cfg(any(unix, windows))]
    accept_task: tokio::task::JoinHandle<()>,
}

impl Drop for IpcListener {
    fn drop(&mut self) {
        #[cfg(any(unix, windows))]
        self.accept_task.abort();
        #[cfg(windows)]
        let _ = std::fs::remove_file(&self.socket_path);
    }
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
        self.rx.lock().await.recv().await
    }
}

/// Creates the parent directory (if needed, with `0700` permissions on Unix and ownership/symlink
/// checks), removes any stale socket file at `socket_path`, and binds a new [`IpcListener`] with
/// owner-only `0600` permissions on Unix.
pub async fn bind_ipc_listener(socket_path: &Path) -> std::io::Result<IpcListener> {
    let owned = socket_path.to_path_buf();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

        unsafe extern "C" {
            fn geteuid() -> u32;
        }

        if let Some(parent) = owned.parent()
            && !parent.as_os_str().is_empty()
        {
            if !parent.exists() {
                std::fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(parent)?;
            }
            let meta = std::fs::symlink_metadata(parent)?;
            if meta.file_type().is_symlink() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!(
                        "Refusing to bind IPC socket in symlink directory {}",
                        parent.display()
                    ),
                ));
            }
            if !meta.is_dir() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotADirectory,
                    format!("IPC socket parent {} is not a directory", parent.display()),
                ));
            }
            let euid = unsafe { geteuid() };
            if meta.uid() != euid {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!(
                        "Refusing to bind IPC socket in directory {} owned by uid {} (expected {})",
                        parent.display(),
                        meta.uid(),
                        euid
                    ),
                ));
            }
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
        let _ = tokio::fs::remove_file(&owned).await;
        let listener = tokio::net::UnixListener::bind(&owned)?;
        if let Err(err) = std::fs::set_permissions(&owned, std::fs::Permissions::from_mode(0o600)) {
            let _ = std::fs::remove_file(&owned);
            return Err(err);
        }
        let (tx, rx) = tokio::sync::mpsc::channel(IPC_INCOMING_CHANNEL_CAPACITY);
        let sem = Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_IPC_READERS));
        let accept_task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    continue;
                };
                let Ok(permit) = Arc::clone(&sem).acquire_owned().await else {
                    break;
                };
                let tx = tx.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let (read_half, write_half) = stream.into_split();
                    if let Some(msg) =
                        handle_incoming_stream(read_half, write_half, IPC_RPC_REPLY_TIMEOUT).await
                    {
                        let _ = tx.send(msg).await;
                    }
                });
            }
        });
        Ok(IpcListener {
            socket_path: owned,
            rx: tokio::sync::Mutex::new(rx),
            accept_task,
        })
    }
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ServerOptions;
        let pipe_name = windows_pipe_name_for_socket_path(&owned);
        let mut server = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(&pipe_name)?;
        if let Some(parent) = owned.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        let _ = tokio::fs::write(&owned, pipe_name.as_bytes()).await;
        let (tx, rx) = tokio::sync::mpsc::channel(IPC_INCOMING_CHANNEL_CAPACITY);
        let sem = Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_IPC_READERS));
        let accept_task = tokio::spawn(async move {
            loop {
                if server.connect().await.is_err() {
                    let Ok(replacement) = ServerOptions::new()
                        .reject_remote_clients(true)
                        .create(&pipe_name)
                    else {
                        break;
                    };
                    server = replacement;
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    continue;
                }
                let Ok(next_server) = ServerOptions::new()
                    .reject_remote_clients(true)
                    .create(&pipe_name)
                else {
                    break;
                };
                let connected = std::mem::replace(&mut server, next_server);
                let Ok(permit) = Arc::clone(&sem).acquire_owned().await else {
                    break;
                };
                let tx = tx.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let (read_half, write_half) = tokio::io::split(connected);
                    if let Some(msg) =
                        handle_incoming_stream(read_half, write_half, IPC_RPC_REPLY_TIMEOUT).await
                    {
                        let _ = tx.send(msg).await;
                    }
                });
            }
        });
        Ok(IpcListener {
            socket_path: owned,
            rx: tokio::sync::Mutex::new(rx),
            accept_task,
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        let (_tx, rx) = tokio::sync::mpsc::channel(IPC_INCOMING_CHANNEL_CAPACITY);
        Ok(IpcListener {
            socket_path: owned,
            rx: tokio::sync::Mutex::new(rx),
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_pipe_name_is_deterministic_isolated_and_bounded() {
        let p_iced = Path::new(r"C:\Users\Alice\AppData\Local\scry\run\scry-iced.sock");
        let p_iced_fwd = Path::new("c:/users/alice/appdata/local/scry/run/scry-iced.sock");
        let p_egui = Path::new(r"C:\Users\Alice\AppData\Local\scry\run\scry-egui.sock");
        let p_chan = Path::new(r"C:\Users\Alice\AppData\Local\scry-chan\run\scry-chan-iced.sock");

        let p_sandbox_a = Path::new(r"C:\Temp\scry-tests\sandbox_a\run\scry-iced.sock");
        let p_sandbox_b = Path::new(r"C:\Temp\scry-tests\sandbox_b\run\scry-iced.sock");
        let long_path_str = format!(
            r"C:\Users\Alice\AppData\Local\{}\very_long_application_toolkit_identifier_exceeding_thirty_two_chars.sock",
            "nested_dir/".repeat(24)
        );
        let p_long = Path::new(&long_path_str);

        let n_iced = windows_pipe_name_for_socket_path(p_iced);
        let n_iced_fwd = windows_pipe_name_for_socket_path(p_iced_fwd);
        let n_egui = windows_pipe_name_for_socket_path(p_egui);
        let n_chan = windows_pipe_name_for_socket_path(p_chan);
        let n_sandbox_a = windows_pipe_name_for_socket_path(p_sandbox_a);
        let n_sandbox_b = windows_pipe_name_for_socket_path(p_sandbox_b);
        let n_long = windows_pipe_name_for_socket_path(p_long);

        assert_eq!(
            n_iced, n_iced_fwd,
            "pipe name must normalize case and slash direction identically"
        );
        assert!(n_iced.starts_with(r"\\.\pipe\scry-scry-iced-"));
        assert!(n_iced.len() < 128);
        assert_ne!(n_iced, n_egui);
        assert_ne!(n_iced, n_chan);
        assert_ne!(
            n_sandbox_a, n_sandbox_b,
            "distinct sandbox directories with identical filenames must map to distinct pipe names"
        );
        assert!(
            n_long.len() < 128 && long_path_str.len() > 256,
            "over-length paths and stems must stay well under Windows's 256-char pipe limit"
        );
    }

    struct InMemoryClientStream {
        written: Vec<u8>,
        reply: std::io::Cursor<Vec<u8>>,
    }

    impl InMemoryClientStream {
        fn with_reply(reply: &[u8]) -> Self {
            Self {
                written: Vec::new(),
                reply: std::io::Cursor::new(reply.to_vec()),
            }
        }
    }

    impl Read for InMemoryClientStream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.reply.read(buf)
        }
    }

    impl Write for InMemoryClientStream {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn client_line_protocol_roundtrips_external_open_and_rpc_over_in_memory_stream() {
        let req = ExternalOpenRequest {
            urls: vec!["https://example.test/a".to_string()],
            ..ExternalOpenRequest::default()
        };
        assert!(send_external_open_over_stream(
            InMemoryClientStream::with_reply(b"OK\n"),
            &req
        ));
        assert!(!send_external_open_over_stream(
            InMemoryClientStream::with_reply(b"ERR\n"),
            &req
        ));

        let expected = IpcRpcResponse::Tabs { tabs: Vec::new() };
        let mut encoded = serde_json::to_string(&expected).expect("serialize reply");
        encoded.push('\n');
        let got = send_ipc_rpc_over_stream(
            InMemoryClientStream::with_reply(encoded.as_bytes()),
            &IpcRpcRequest::ListTabs,
        );
        assert_eq!(got, Some(expected));
    }

    #[test]
    fn server_line_protocol_handles_external_open_rpc_reply_timeout_and_malformed_lines() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");

        rt.block_on(async {
            // 1. ExternalOpenRequest -> immediate "OK\n"
            let (mut client, server) = tokio::io::duplex(1024);
            let req = ExternalOpenRequest {
                urls: vec!["note:welcome".to_string()],
                ..ExternalOpenRequest::default()
            };
            let mut line = serde_json::to_string(&req).expect("serialize");
            line.push('\n');
            client.write_all(line.as_bytes()).await.expect("write");
            let (sr, sw) = tokio::io::split(server);
            let incoming = handle_incoming_stream(sr, sw, Duration::from_secs(1))
                .await
                .expect("external open");
            assert!(matches!(incoming, IpcIncoming::ExternalOpen(r) if r.urls == req.urls));
            let mut ack = String::new();
            tokio::io::BufReader::new(client)
                .read_line(&mut ack)
                .await
                .expect("read ack");
            assert_eq!(ack.trim(), "OK");

            // 2. IpcRpcRequest -> reply delivered over stream
            let (mut client, server) = tokio::io::duplex(1024);
            let mut rpc_line = serde_json::to_string(&IpcRpcRequest::ListTabs).expect("serialize");
            rpc_line.push('\n');
            client.write_all(rpc_line.as_bytes()).await.expect("write");
            let (sr, sw) = tokio::io::split(server);
            let incoming = handle_incoming_stream(sr, sw, Duration::from_secs(1))
                .await
                .expect("rpc");
            let expected = IpcRpcResponse::Tabs { tabs: Vec::new() };
            match incoming {
                IpcIncoming::Rpc { request, reply } => {
                    assert_eq!(request, IpcRpcRequest::ListTabs);
                    reply.send(expected.clone());
                }
                other => panic!("expected Rpc, got {other:?}"),
            }
            let mut resp_line = String::new();
            tokio::io::BufReader::new(client)
                .read_line(&mut resp_line)
                .await
                .expect("read resp");
            let parsed: IpcRpcResponse =
                serde_json::from_str(resp_line.trim()).expect("parse resp");
            assert_eq!(parsed, expected);

            // 3. IpcRpcRequest timeout -> Error reply written after timeout
            let (mut client, server) = tokio::io::duplex(1024);
            client.write_all(rpc_line.as_bytes()).await.expect("write");
            let (sr, sw) = tokio::io::split(server);
            let _incoming = handle_incoming_stream(sr, sw, Duration::from_millis(40))
                .await
                .expect("rpc timeout");
            let mut timeout_line = String::new();
            tokio::io::BufReader::new(client)
                .read_line(&mut timeout_line)
                .await
                .expect("read timeout resp");
            let timeout_resp: IpcRpcResponse =
                serde_json::from_str(timeout_line.trim()).expect("parse timeout resp");
            assert!(matches!(
                timeout_resp,
                IpcRpcResponse::Error { ref message } if message.contains("Timed out")
            ));

            // 4. Malformed JSON -> None cleanly and zero bytes written back
            let (mut client, server) = tokio::io::duplex(1024);
            client.write_all(b"not-json\n").await.expect("write");
            let (sr, sw) = tokio::io::split(server);
            assert!(
                handle_incoming_stream(sr, sw, Duration::from_millis(50))
                    .await
                    .is_none()
            );
            let mut leftover = Vec::new();
            tokio::io::AsyncReadExt::read_to_end(&mut client, &mut leftover)
                .await
                .expect("read eof");
            assert!(leftover.is_empty(), "malformed payload must not write ACK/reply");

            // 5. Oversized IPC line (> MAX_IPC_LINE_BYTES) -> rejected cleanly
            let (mut client, server) = tokio::io::duplex(64 * 1024);
            let big_writer = tokio::spawn(async move {
                let chunk = vec![b'a'; 32 * 1024];
                for _ in 0..10 {
                    if client.write_all(&chunk).await.is_err() {
                        break;
                    }
                }
                let _ = client.write_all(b"\n").await;
            });
            let (sr, sw) = tokio::io::split(server);
            assert!(
                handle_incoming_stream(sr, sw, Duration::from_millis(50))
                    .await
                    .is_none(),
                "oversized IPC line must be rejected"
            );
            let _ = big_writer.await;
        });
    }

    #[cfg(unix)]
    #[test]
    fn bind_ipc_listener_rejects_symlink_parent_and_does_not_stall_on_silent_client() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");

        rt.block_on(async {
            let sandbox = scry_core::TestSandbox::new("ipc_security_hardening");
            let real_dir = sandbox.join("real_run");
            std::fs::create_dir_all(&real_dir).expect("mkdir real_dir");
            let link_dir = sandbox.join("link_run");
            std::os::unix::fs::symlink(&real_dir, &link_dir).expect("symlink");

            let symlink_sock = link_dir.join("scry-iced.sock");
            let err = bind_ipc_listener(&symlink_sock)
                .await
                .expect_err("symlink parent dir must be rejected");
            assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);

            // Real listener must accept a valid client immediately even while a stalled client
            // holds an open connection without writing anything.
            let sock = sandbox.join("run").join("scry-iced.sock");
            let listener = bind_ipc_listener(&sock).await.expect("bind real listener");
            let _stalled = std::os::unix::net::UnixStream::connect(&sock).expect("stalled connect");

            let sock_clone = sock.clone();
            let client_task = tokio::task::spawn_blocking(move || {
                send_ipc_rpc_on_socket(&sock_clone, &IpcRpcRequest::ListTabs)
            });

            let incoming = tokio::time::timeout(Duration::from_secs(1), listener.next_incoming())
                .await
                .expect("stalled client must not block next_incoming")
                .expect("incoming rpc");
            match incoming {
                IpcIncoming::Rpc { request, reply } => {
                    assert_eq!(request, IpcRpcRequest::ListTabs);
                    reply.send(IpcRpcResponse::Tabs { tabs: Vec::new() });
                }
                other => panic!("expected Rpc, got {other:?}"),
            }
            let resp = client_task.await.expect("client join");
            assert_eq!(resp, Some(IpcRpcResponse::Tabs { tabs: Vec::new() }));
        });
    }
}
