use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use bough_runtime::ephemeral_runtime_base_dir;

static YTDLP_STAGE_SEQ: AtomicU64 = AtomicU64::new(1);

pub struct YtDlpDownloadedMedia {
    pub bytes: Vec<u8>,
    pub filename_suffix: String,
    pub extension: String,
}

struct TempStageDir {
    path: PathBuf,
}

impl TempStageDir {
    fn create(base_dir: &Path) -> Result<Self, String> {
        let seq = YTDLP_STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = base_dir.join(format!("bough_x_ytdlp_{}_{}", std::process::id(), seq));
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true).mode(0o700);
            builder
                .create(&dir)
                .map_err(|e| format!("Failed to create yt-dlp stage dir: {e}"))?;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        #[cfg(not(unix))]
        {
            std::fs::create_dir_all(&dir)
                .map_err(|e| format!("Failed to create yt-dlp stage dir: {e}"))?;
        }
        Ok(Self { path: dir })
    }
}

impl Drop for TempStageDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn write_restricted_file(path: &Path, content: &[u8]) -> Result<(), String> {
    use std::io::Write;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| format!("Failed to create restricted temp file: {e}"))?;
        f.write_all(content)
            .map_err(|e| format!("Failed to write restricted temp file: {e}"))?;
        f.flush()
            .map_err(|e| format!("Failed to flush restricted temp file: {e}"))?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, content)
            .map_err(|e| format!("Failed to write temp file: {e}"))?;
    }
    Ok(())
}

fn allow_ytdlp_process(program: &str, is_sandboxed: bool) -> bool {
    if !is_sandboxed {
        return true;
    }
    let p = Path::new(program);
    p.is_absolute() && p.is_file()
}

#[allow(clippy::too_many_arguments)]
pub fn download_with_yt_dlp_blocking(
    yt_dlp_command: &str,
    post_url: &str,
    tile_idx: Option<usize>,
    netscape_cookies: Option<&str>,
    user_agent: Option<&str>,
    data_dir: Option<&Path>,
    is_private: bool,
    is_sandboxed: bool,
) -> Option<YtDlpDownloadedMedia> {
    let trimmed_cmd = yt_dlp_command.trim();
    if trimmed_cmd.is_empty() || post_url.trim().is_empty() {
        return None;
    }
    let mut cmd_parts = trimmed_cmd.split_whitespace();
    let program = cmd_parts.next()?;
    let extra_args: Vec<&str> = cmd_parts.collect();

    if !allow_ytdlp_process(program, is_sandboxed) {
        return None;
    }

    let base_dir = if is_private {
        ephemeral_runtime_base_dir()
    } else if let Some(dd) = data_dir {
        dd.join("tmp")
    } else {
        ephemeral_runtime_base_dir()
    };
    let stage = TempStageDir::create(&base_dir).ok()?;
    let out_template = stage.path.join("out.%(ext)s");

    let mut cmd = Command::new(program);
    cmd.args(&extra_args)
        .arg("--no-part")
        .arg("--no-mtime")
        .arg("--no-progress")
        .arg("--no-warnings")
        .args(["-S", "res,ext:mp4:m4a,vcodec:h264"])
        .args(["--merge-output-format", "mp4"]);

    if let Some(idx) = tile_idx {
        cmd.args(["-I", &(idx + 1).to_string()]);
    } else {
        cmd.args(["-I", "1"]);
    }

    if let Some(ua) = user_agent.filter(|s| !s.trim().is_empty()) {
        cmd.args(["--user-agent", ua.trim()]);
    }

    if let Some(cookies_txt) = netscape_cookies.filter(|s| !s.trim().is_empty()) {
        let cookies_path = stage.path.join("cookies.txt");
        if write_restricted_file(&cookies_path, cookies_txt.as_bytes()).is_ok() {
            cmd.arg("--cookies").arg(&cookies_path);
        }
    }

    cmd.arg("-o")
        .arg(&out_template)
        .arg("--")
        .arg(post_url.trim());

    let output = match cmd.output() {
        Ok(out) => out,
        Err(err) => {
            tracing::debug!(error = %err, program, "yt-dlp invocation unavailable; falling back");
            return None;
        }
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        tracing::warn!(
            status = ?output.status.code(),
            url = post_url,
            stderr = %stderr.trim(),
            "yt-dlp exited with non-zero status"
        );
        return None;
    }

    let entries = std::fs::read_dir(&stage.path).ok()?;
    let mut best_file: Option<(PathBuf, u64)> = None;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !fname.starts_with("out.")
            || fname.ends_with(".part")
            || fname.ends_with(".ytdl")
            || fname == "cookies.txt"
        {
            continue;
        }
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if len > 0 && best_file.as_ref().is_none_or(|(_, prev_len)| len > *prev_len) {
            best_file = Some((p, len));
        }
    }

    let (chosen_path, _) = best_file?;
    let bytes = std::fs::read(&chosen_path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let raw_ext = chosen_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4");
    let clean_ext: String = raw_ext
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let extension = if clean_ext.is_empty() {
        "mp4".to_string()
    } else {
        clean_ext
    };
    let filename_suffix = format!("ytdlp.{extension}");

    tracing::info!(
        url = post_url,
        bytes = bytes.len(),
        extension = %extension,
        "yt-dlp downloaded X media successfully"
    );
    Some(YtDlpDownloadedMedia {
        bytes,
        filename_suffix,
        extension,
    })
}
