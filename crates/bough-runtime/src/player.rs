use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

static EPHEMERAL_PLAYER_SEQ: AtomicU64 = AtomicU64::new(1);
static STAGED_EPHEMERAL_PLAYER_FILES: LazyLock<Mutex<Vec<(PathBuf, PathBuf)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// Launcher for opening video, audio, or external media targets in the user's native OS player,
/// honoring sandboxed test isolation (`is_sandboxed == true`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExternalMediaPlayer {
    custom_command: Option<String>,
}

impl ExternalMediaPlayer {
    pub fn new() -> Self {
        Self {
            custom_command: None,
        }
    }

    pub fn with_command(command: impl Into<String>) -> Self {
        let trimmed = command.into().trim().to_string();
        Self {
            custom_command: (!trimmed.is_empty()).then_some(trimmed),
        }
    }

    pub fn play(&self, path_or_url: &str, is_sandboxed: bool) -> Result<(), String> {
        let target = path_or_url.trim();
        if target.is_empty() {
            return Err("Media path or URL must not be empty".to_string());
        }
        if is_sandboxed {
            return Ok(());
        }
        if let Some(ref custom) = self.custom_command {
            let mut parts = custom.split_whitespace();
            if let Some(program) = parts.next() {
                let extra_args: Vec<&str> = parts.collect();
                return Command::new(program)
                    .args(&extra_args)
                    .arg(target)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| format!("Failed to launch media player '{program}': {e}"));
            }
        }
        open_native_media_player(target, false)
    }

    /// Opens a remote `http(s)://` media or post URL in the user's configured custom player or
    /// the OS's default native video player (`video/mp4` handler on Linux rather than routing
    /// `https:` to a web browser via `xdg-open`).
    pub fn play_url(&self, url: &str, is_sandboxed: bool) -> Result<(), String> {
        let target = url.trim();
        if target.is_empty() {
            return Err("Media URL must not be empty".to_string());
        }
        if is_sandboxed {
            return Ok(());
        }
        if self.custom_command.is_some() {
            return self.play(target, false);
        }
        open_url_in_native_media_player(target, false)
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn resolve_linux_default_video_player_exec() -> Option<String> {
    let out = Command::new("xdg-mime")
        .args(["query", "default", "video/mp4"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let desktop_name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if desktop_name.is_empty() || !desktop_name.ends_with(".desktop") {
        return None;
    }
    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
        search_dirs.push(data_home.join("applications"));
    } else if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        search_dirs.push(home.join(".local/share/applications"));
    }
    search_dirs.push(PathBuf::from("/usr/local/share/applications"));
    search_dirs.push(PathBuf::from("/usr/share/applications"));
    search_dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));

    for dir in search_dirs {
        let candidate = dir.join(&desktop_name);
        let Ok(contents) = std::fs::read_to_string(&candidate) else {
            continue;
        };
        for line in contents.lines() {
            let trimmed = line.trim();
            if let Some(exec_rhs) = trimmed.strip_prefix("Exec=") {
                let mut tokens: Vec<&str> = exec_rhs
                    .split_whitespace()
                    .filter(|tok| !tok.starts_with('%'))
                    .collect();
                if tokens.first() == Some(&"env") {
                    tokens.remove(0);
                    while tokens.first().is_some_and(|t| t.contains('=')) {
                        tokens.remove(0);
                    }
                }
                if !tokens.is_empty() {
                    let joined = tokens
                        .into_iter()
                        .map(|t| t.trim_matches('"'))
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !joined.is_empty() {
                        return Some(joined);
                    }
                }
            }
        }
    }
    None
}

/// Opens a remote URL directly in the user's native video player rather than their web browser.
pub fn open_url_in_native_media_player(url: &str, is_sandboxed: bool) -> Result<(), String> {
    let target = url.trim();
    if target.is_empty() {
        return Err("Media URL must not be empty".to_string());
    }
    if is_sandboxed {
        return Ok(());
    }
    if !target.starts_with("http://") && !target.starts_with("https://") {
        return open_native_media_player(target, false);
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(exec_line) = resolve_linux_default_video_player_exec() {
            let mut parts = exec_line.split_whitespace();
            if let Some(prog) = parts.next() {
                let args: Vec<&str> = parts.collect();
                if Command::new(prog).args(&args).arg(target).spawn().is_ok() {
                    return Ok(());
                }
            }
        }
        for fallback_prog in ["mpv", "celluloid", "vlc", "haruna", "totem"] {
            if Command::new(fallback_prog).arg(target).spawn().is_ok() {
                return Ok(());
            }
        }
        open_native_media_player(target, false)
    }

    #[cfg(target_os = "macos")]
    {
        for fallback_prog in ["iina", "mpv", "vlc"] {
            if Command::new(fallback_prog).arg(target).spawn().is_ok() {
                return Ok(());
            }
        }
        open_native_media_player(target, false)
    }

    #[cfg(target_os = "windows")]
    {
        for fallback_prog in ["mpv", "vlc"] {
            if Command::new(fallback_prog).arg(target).spawn().is_ok() {
                return Ok(());
            }
        }
        open_native_media_player(target, false)
    }
}

/// Opens `path_or_url` in the platform's default external media player, returning `Ok(())`
/// without spawning any external process when `is_sandboxed` is `true`.
pub fn open_native_media_player(path_or_url: &str, is_sandboxed: bool) -> Result<(), String> {
    let target = path_or_url.trim();
    if target.is_empty() {
        return Err("Media path or URL must not be empty".to_string());
    }
    if is_sandboxed {
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", target])
            .spawn()
            .map_err(|e| format!("Failed to open media in native player: {e}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to open media in native player: {e}"))?;
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if Command::new("xdg-open").arg(target).spawn().is_err()
            && Command::new("gio").args(["open", target]).spawn().is_err()
        {
            Command::new("mpv")
                .arg(target)
                .spawn()
                .map_err(|e| format!("Failed to open media in native player: {e}"))?;
        }
    }

    Ok(())
}

fn sanitize_media_extension(ext: Option<&str>) -> String {
    let cleaned: String = ext
        .unwrap_or_default()
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if cleaned.is_empty() {
        "bin".to_string()
    } else {
        cleaned
    }
}

/// Returns the preferred owner-private ephemeral runtime directory (`$XDG_RUNTIME_DIR`, `/dev/shm`,
/// or OS temp dir) for staging transient media bytes without touching persistent disk.
pub fn ephemeral_runtime_base_dir() -> PathBuf {
    resolve_ephemeral_runtime_base_dir()
}

fn resolve_ephemeral_runtime_base_dir() -> PathBuf {
    if let Some(xdg_rt) = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
    {
        return xdg_rt;
    }
    #[cfg(target_os = "linux")]
    {
        let shm = Path::new("/dev/shm");
        if shm.is_dir() {
            return shm.to_path_buf();
        }
    }
    std::env::temp_dir()
}

fn create_private_ephemeral_dir(base: &Path) -> Result<PathBuf, String> {
    let dir = base.join(format!("bough-ephemeral-media-{}", std::process::id()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder
            .create(&dir)
            .map_err(|e| format!("Failed to create ephemeral media directory: {e}"))?;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create ephemeral media directory: {e}"))?;
    }
    Ok(dir)
}

fn write_private_ephemeral_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| format!("Failed to stage ephemeral media file: {e}"))?;
        file.write_all(bytes)
            .map_err(|e| format!("Failed to write ephemeral media bytes: {e}"))?;
        file.flush()
            .map_err(|e| format!("Failed to flush ephemeral media bytes: {e}"))?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, bytes)
            .map_err(|e| format!("Failed to stage ephemeral media file: {e}"))?;
    }
    Ok(())
}

/// Stages in-memory `PrivateTab` media bytes under an owner-only (`0700`/`0600`) runtime `tmpfs`
/// directory with an opaque metadata-free filename so external OS media players can seek and play
/// `MediaKey::Ephemeral` videos/media without touching `ArchiveStore`, and registers the staged
/// path for automatic deletion on [`purge_ephemeral_player_files`] (`AllPrivateClosed` / exit).
pub fn open_ephemeral_media_player(
    bytes: &[u8],
    extension: Option<&str>,
    is_sandboxed: bool,
) -> Result<PathBuf, String> {
    open_ephemeral_media_player_with(&ExternalMediaPlayer::new(), bytes, extension, is_sandboxed)
}

/// Stages in-memory `PrivateTab` media bytes under an owner-only (`0700`/`0600`) runtime `tmpfs`
/// directory and launches `player` against the staged file path.
pub fn open_ephemeral_media_player_with(
    player: &ExternalMediaPlayer,
    bytes: &[u8],
    extension: Option<&str>,
    is_sandboxed: bool,
) -> Result<PathBuf, String> {
    if bytes.is_empty() {
        return Err("Ephemeral media bytes must not be empty".to_string());
    }
    let ext = sanitize_media_extension(extension);
    let seq = EPHEMERAL_PLAYER_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut hasher = DefaultHasher::new();
    std::process::id().hash(&mut hasher);
    seq.hash(&mut hasher);
    SystemTime::now().hash(&mut hasher);
    bytes.len().hash(&mut hasher);
    let opaque_name = format!("media_{:016x}.{ext}", hasher.finish());

    if is_sandboxed {
        return Ok(PathBuf::from(format!("<sandboxed>/{opaque_name}")));
    }

    let dir = create_private_ephemeral_dir(&resolve_ephemeral_runtime_base_dir())?;
    let file_path = dir.join(opaque_name);
    write_private_ephemeral_file(&file_path, bytes)?;

    if let Err(err) = player.play(&file_path.to_string_lossy(), false) {
        let _ = std::fs::remove_file(&file_path);
        return Err(err);
    }

    if let Ok(mut guard) = STAGED_EPHEMERAL_PLAYER_FILES.lock() {
        guard.push((file_path.clone(), dir));
    }
    Ok(file_path)
}

/// Immediately deletes all staged ephemeral media playback files and removes empty staging directories.
pub fn purge_ephemeral_player_files() {
    let entries: Vec<(PathBuf, PathBuf)> = STAGED_EPHEMERAL_PLAYER_FILES
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default();
    let mut dirs = Vec::new();
    for (file_path, dir_path) in entries {
        let _ = std::fs::remove_file(&file_path);
        if !dirs.contains(&dir_path) {
            dirs.push(dir_path);
        }
    }
    for dir in dirs {
        let _ = std::fs::remove_dir(&dir);
    }
}
