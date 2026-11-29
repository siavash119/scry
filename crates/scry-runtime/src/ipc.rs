use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use scry_core::ExternalOpenRequest;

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
