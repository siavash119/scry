use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use crate::cookies::SharedCookieStore;
use crate::verified_io::{
    create_exclusive_random_dir_0700, verify_media_payload, write_atomic_0600,
};

const MAX_YTDLP_MEDIA_BYTES: u64 = 256 * 1024 * 1024;
const MAX_YTDLP_FILESIZE_ARG: &str = "256M";

static EPHEMERAL_PLAYER_SEQ: AtomicU64 = AtomicU64::new(1);
static YTDLP_STAGE_SEQ: AtomicU64 = AtomicU64::new(1);
static PRIVATE_MEDIA_STAGE_EPOCH: AtomicU64 = AtomicU64::new(0);

static STAGED_EPHEMERAL_PLAYER_FILES: LazyLock<Mutex<Vec<(PathBuf, PathBuf)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
static ACTIVE_PRIVATE_YTDLP_DIRS: LazyLock<Mutex<Vec<PathBuf>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

fn allow_sandboxed_executable(program: &str, is_sandboxed: bool) -> bool {
    if !is_sandboxed {
        return true;
    }
    let p = Path::new(program);
    if !p.is_absolute() || !p.is_file() {
        return false;
    }
    p.starts_with(std::env::temp_dir()) || p.starts_with(scry_core::test_temp_root())
}

fn apply_proxy_env_to_command(cmd: &mut Command, policy: &scry_core::ProxyPolicy) {
    for (key, val) in policy.child_env_overrides() {
        match val {
            Some(v) => {
                cmd.env(key, v);
            }
            None => {
                cmd.env_remove(key);
            }
        }
    }
}

fn is_remote_http_url(target: &str) -> bool {
    target
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
        || target
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
}

/// Normalizes a local relative filename starting with `-` (e.g. `"-video.mp4"`) to `"./-video.mp4"`
/// so no media player or wrapper script can interpret it as a CLI flag.
fn normalize_local_player_target(target: &str) -> std::borrow::Cow<'_, str> {
    if !is_remote_http_url(target) && target.starts_with('-') {
        std::borrow::Cow::Owned(format!("./{target}"))
    } else {
        std::borrow::Cow::Borrowed(target)
    }
}

fn program_basename_lower(program: &str) -> String {
    let base = Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program);
    let lower = base.to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
}

fn is_known_getopt_media_player(program: &str, extra_args: &[&str]) -> bool {
    match program_basename_lower(program).as_str() {
        "mpv" | "vlc" | "celluloid" | "haruna" | "totem" => true,
        "gio" => extra_args.first().copied() == Some("open"),
        _ => false,
    }
}

fn build_custom_player_args(program: &str, extra_args: &[&str], target: &str) -> Vec<String> {
    let effective_target = normalize_local_player_target(target);
    let mut args: Vec<String> = extra_args.iter().map(|s| (*s).to_string()).collect();
    if is_known_getopt_media_player(program, extra_args) && !extra_args.contains(&"--") {
        args.push("--".to_string());
    }
    args.push(effective_target.into_owned());
    args
}

/// Launcher for opening video, audio, or external media targets in the user's native OS player,
/// honoring sandboxed test isolation (`is_sandboxed == true` only executes explicit mock scripts
/// staged inside the test temporary directory).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExternalMediaPlayer {
    custom_command: Option<String>,
    proxy_policy: scry_core::ProxyPolicy,
}

impl ExternalMediaPlayer {
    pub fn new() -> Self {
        Self {
            custom_command: None,
            proxy_policy: scry_core::ProxyPolicy::system(),
        }
    }

    pub fn with_command(command: impl Into<String>) -> Self {
        let trimmed = command.into().trim().to_string();
        Self {
            custom_command: (!trimmed.is_empty()).then_some(trimmed),
            proxy_policy: scry_core::ProxyPolicy::system(),
        }
    }

    pub fn with_proxy_policy(mut self, policy: scry_core::ProxyPolicy) -> Self {
        self.proxy_policy = policy;
        self
    }

    pub fn proxy_policy(&self) -> &scry_core::ProxyPolicy {
        &self.proxy_policy
    }

    pub fn from_settings(settings: &scry_core::ShellSettings) -> Self {
        Self::with_command(&settings.external_player_command)
            .with_proxy_policy(settings.network_proxy.global.clone())
    }

    pub fn command(&self) -> Option<&str> {
        self.custom_command.as_deref()
    }

    fn has_sandboxed_mock_executable(&self) -> bool {
        self.custom_command
            .as_deref()
            .and_then(|c| c.split_whitespace().next())
            .is_some_and(|prog| allow_sandboxed_executable(prog, true))
    }

    pub fn play(&self, path_or_url: &str, is_sandboxed: bool) -> Result<(), String> {
        let target = path_or_url.trim();
        if target.is_empty() {
            return Err("Media path or URL must not be empty".to_string());
        }
        if is_remote_http_url(target) {
            self.proxy_policy.validate()?;
        }
        if let Some(ref custom) = self.custom_command {
            let mut parts = custom.split_whitespace();
            if let Some(program) = parts.next() {
                if !allow_sandboxed_executable(program, is_sandboxed) {
                    return Ok(());
                }
                let extra_args: Vec<&str> = parts.collect();
                let final_args = build_custom_player_args(program, &extra_args, target);
                let mut cmd = Command::new(program);
                cmd.args(&final_args);
                if is_remote_http_url(target) {
                    apply_proxy_env_to_command(&mut cmd, &self.proxy_policy);
                }
                if is_sandboxed {
                    let status = retry_on_executable_busy(|| cmd.status())
                        .map_err(|e| format!("Failed to launch media player '{program}': {e}"))?;
                    return if status.success() {
                        Ok(())
                    } else {
                        Err(format!(
                            "Media player '{program}' exited with status {status}"
                        ))
                    };
                }
                return retry_on_executable_busy(|| cmd.spawn())
                    .map(|_| ())
                    .map_err(|e| format!("Failed to launch media player '{program}': {e}"));
            }
        }
        if is_sandboxed {
            return Ok(());
        }
        open_native_media_player_with_proxy(target, &self.proxy_policy, false)
    }

    /// Opens a remote `http(s)://` media or post URL in the user's configured custom player or
    /// the OS's default native video player (`video/mp4` handler on Linux rather than routing
    /// `https:` to a web browser via `xdg-open`).
    pub fn play_url(&self, url: &str, is_sandboxed: bool) -> Result<(), String> {
        let validated = crate::profile::validate_external_http_url(url)?;
        self.proxy_policy.validate()?;
        if self.custom_command.is_some() {
            return self.play(&validated, is_sandboxed);
        }
        if is_sandboxed {
            return Ok(());
        }
        open_url_in_native_media_player_with_proxy(&validated, &self.proxy_policy, false)
    }

    /// Launches a local media file (`media_path`) paired with a verified local companion audio file
    /// (`audio_path`, e.g. a Chan `Soundpost`) via `mpv --audio-file=<audio_path> --loop-file=inf`
    /// (plus `--image-display-duration=inf` when `is_still_image` is `true`).
    ///
    /// Returns an actionable error if the user configured a non-`mpv` external player that does not
    /// support `--audio-file`, or if `mpv` is unavailable on `PATH`.
    pub fn play_with_audio(
        &self,
        media_path: &str,
        audio_path: &str,
        is_still_image: bool,
        is_sandboxed: bool,
    ) -> Result<(), String> {
        let media_target = media_path.trim();
        let audio_target = audio_path.trim();
        if media_target.is_empty() || audio_target.is_empty() {
            return Err("Media and companion audio paths must not be empty".to_string());
        }
        if media_target.chars().any(char::is_control)
            || audio_target.chars().any(char::is_control)
        {
            return Err(
                "Media and companion audio paths must not contain control characters".to_string(),
            );
        }
        if media_target.contains("://") || audio_target.contains("://") {
            return Err(
                "Media and companion audio paths must be local file paths (URI schemes are not allowed)"
                    .to_string(),
            );
        }

        let mut sound_args: Vec<String> = vec![
            format!("--audio-file={audio_target}"),
            "--loop-file=inf".to_string(),
        ];
        if is_still_image {
            sound_args.push("--image-display-duration=inf".to_string());
        }

        if let Some(ref custom) = self.custom_command {
            let mut parts = custom.split_whitespace();
            if let Some(program) = parts.next() {
                let is_mock = is_sandboxed && allow_sandboxed_executable(program, true);
                if !is_mock && !is_mpv_program(program) {
                    return Err(format!(
                        "Configured external player '{program}' does not support companion audio (--audio-file). Configure mpv in Settings → Media & Playback for Soundpost playback."
                    ));
                }
                if is_sandboxed && !is_mock {
                    return Ok(());
                }
                let extra_args: Vec<&str> = parts.collect();
                let safe_media = normalize_local_player_target(media_target);
                let mut cmd = Command::new(program);
                cmd.args(&extra_args).args(&sound_args);
                if !extra_args.contains(&"--") {
                    cmd.arg("--");
                }
                cmd.arg(safe_media.as_ref());
                if is_sandboxed {
                    let status = cmd
                        .status()
                        .map_err(|e| format!("Failed to launch media player '{program}': {e}"))?;
                    return if status.success() {
                        Ok(())
                    } else {
                        Err(format!(
                            "Media player '{program}' exited with status {status}"
                        ))
                    };
                }
                return cmd
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| format!("Failed to launch media player '{program}': {e}"));
            }
        }

        if is_sandboxed {
            return Ok(());
        }

        Command::new("mpv")
            .args(&sound_args)
            .arg("--")
            .arg(media_target)
            .spawn()
            .map(|_| ())
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    "mpv was not found on PATH; install mpv or configure it in Settings → Media & Playback for Soundpost playback.".to_string()
                } else {
                    format!("Failed to launch mpv for Soundpost playback: {e}")
                }
            })
    }
}

fn is_mpv_program(program: &str) -> bool {
    let base = Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program);
    base.eq_ignore_ascii_case("mpv") || base.eq_ignore_ascii_case("mpv.exe")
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
    open_url_in_native_media_player_with_proxy(url, &scry_core::ProxyPolicy::system(), is_sandboxed)
}

/// Opens a remote URL directly in the user's native video player, applying `proxy_policy`
/// environment variable overrides (`HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`/`NO_PROXY`) for remote
/// `http(s)://` URLs.
pub fn open_url_in_native_media_player_with_proxy(
    url: &str,
    proxy_policy: &scry_core::ProxyPolicy,
    is_sandboxed: bool,
) -> Result<(), String> {
    let validated = crate::profile::validate_external_http_url(url)?;
    let target = validated.as_str();
    proxy_policy.validate()?;
    if is_sandboxed {
        return Ok(());
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(exec_line) = resolve_linux_default_video_player_exec() {
            let mut parts = exec_line.split_whitespace();
            if let Some(prog) = parts.next() {
                let args: Vec<&str> = parts.collect();
                let mut cmd = Command::new(prog);
                cmd.args(&args).arg(target);
                apply_proxy_env_to_command(&mut cmd, proxy_policy);
                if cmd.spawn().is_ok() {
                    return Ok(());
                }
            }
        }
        for fallback_prog in ["mpv", "celluloid", "vlc", "haruna", "totem"] {
            let mut cmd = Command::new(fallback_prog);
            cmd.arg("--").arg(target);
            apply_proxy_env_to_command(&mut cmd, proxy_policy);
            if cmd.spawn().is_ok() {
                return Ok(());
            }
        }
        open_native_media_player_with_proxy(target, proxy_policy, false)
    }

    #[cfg(target_os = "macos")]
    {
        for fallback_prog in ["iina", "mpv", "vlc"] {
            let mut cmd = Command::new(fallback_prog);
            if fallback_prog == "iina" {
                cmd.arg(target);
            } else {
                cmd.arg("--").arg(target);
            }
            apply_proxy_env_to_command(&mut cmd, proxy_policy);
            if cmd.spawn().is_ok() {
                return Ok(());
            }
        }
        open_native_media_player_with_proxy(target, proxy_policy, false)
    }

    #[cfg(target_os = "windows")]
    {
        for fallback_prog in ["mpv", "vlc"] {
            let mut cmd = Command::new(fallback_prog);
            cmd.arg("--").arg(target);
            apply_proxy_env_to_command(&mut cmd, proxy_policy);
            if cmd.spawn().is_ok() {
                return Ok(());
            }
        }
        open_native_media_player_with_proxy(target, proxy_policy, false)
    }
}

/// Opens `path_or_url` in the platform's default external media player, returning `Ok(())`
/// without spawning any external process when `is_sandboxed` is `true`.
pub fn open_native_media_player(path_or_url: &str, is_sandboxed: bool) -> Result<(), String> {
    open_native_media_player_with_proxy(path_or_url, &scry_core::ProxyPolicy::system(), is_sandboxed)
}

/// Opens `path_or_url` in the platform's default external media player, applying `proxy_policy`
/// environment variable overrides when `path_or_url` is a remote `http(s)://` URL.
pub fn open_native_media_player_with_proxy(
    path_or_url: &str,
    proxy_policy: &scry_core::ProxyPolicy,
    is_sandboxed: bool,
) -> Result<(), String> {
    let target = path_or_url.trim();
    if target.is_empty() {
        return Err("Media path or URL must not be empty".to_string());
    }
    let apply_proxy = is_remote_http_url(target);
    if apply_proxy {
        proxy_policy.validate()?;
    }
    if is_sandboxed {
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        crate::profile::win32_shell_execute_open(target)
            .map_err(|e| format!("Failed to open media in native player: {e}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        let safe_target = normalize_local_player_target(target);
        let mut cmd = Command::new("open");
        cmd.arg(safe_target.as_ref());
        if apply_proxy {
            apply_proxy_env_to_command(&mut cmd, proxy_policy);
        }
        cmd.spawn()
            .map_err(|e| format!("Failed to open media in native player: {e}"))?;
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let safe_target = normalize_local_player_target(target);
        let mut xdg = Command::new("xdg-open");
        xdg.arg(safe_target.as_ref());
        if apply_proxy {
            apply_proxy_env_to_command(&mut xdg, proxy_policy);
        }
        let mut gio = Command::new("gio");
        gio.args(["open", "--", safe_target.as_ref()]);
        if apply_proxy {
            apply_proxy_env_to_command(&mut gio, proxy_policy);
        }
        if xdg.spawn().is_err() && gio.spawn().is_err() {
            let mut mpv = Command::new("mpv");
            mpv.arg("--").arg(safe_target.as_ref());
            if apply_proxy {
                apply_proxy_env_to_command(&mut mpv, proxy_policy);
            }
            mpv.spawn()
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
    create_exclusive_random_dir_0700(base, "scry-ephemeral-media", &EPHEMERAL_PLAYER_SEQ)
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

/// Stages `bytes` into an owner-only (`0700`/`0600`) ephemeral runtime directory (RAM-backed
/// `tmpfs` where available on Linux) with an opaque metadata-free filename, registering it for
/// automatic deletion on [`purge_ephemeral_player_files`].
pub fn stage_ephemeral_media_file(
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

    let base = if is_sandboxed {
        scry_core::test_temp_root()
    } else {
        resolve_ephemeral_runtime_base_dir()
    };
    let dir = create_private_ephemeral_dir(&base)?;
    let file_path = dir.join(opaque_name);
    write_atomic_0600(&file_path, bytes)?;

    if let Ok(mut guard) = STAGED_EPHEMERAL_PLAYER_FILES.lock() {
        guard.push((file_path.clone(), dir));
    }
    Ok(file_path)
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
    if is_sandboxed && !player.has_sandboxed_mock_executable() {
        let ext = sanitize_media_extension(extension);
        return Ok(PathBuf::from(format!("<sandboxed>/media.{ext}")));
    }
    let file_path = stage_ephemeral_media_file(bytes, extension, is_sandboxed)?;
    if let Err(err) = player.play(&file_path.to_string_lossy(), is_sandboxed) {
        let _ = std::fs::remove_file(&file_path);
        return Err(err);
    }
    Ok(file_path)
}

/// Verified media payload staged and downloaded via `yt-dlp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YtDlpDownloadedMedia {
    pub bytes: Vec<u8>,
    pub filename_suffix: String,
    pub extension: String,
}

struct TempYtDlpStageDir {
    path: PathBuf,
    is_private: bool,
}

impl TempYtDlpStageDir {
    fn create(base_dir: &Path, is_private: bool) -> Result<Self, String> {
        let dir = create_exclusive_random_dir_0700(base_dir, "scry_ytdlp", &YTDLP_STAGE_SEQ)?;
        if is_private
            && let Ok(mut guard) = ACTIVE_PRIVATE_YTDLP_DIRS.lock()
        {
            guard.push(dir.clone());
        }
        Ok(Self {
            path: dir,
            is_private,
        })
    }
}

impl Drop for TempYtDlpStageDir {
    fn drop(&mut self) {
        if self.is_private
            && let Ok(mut guard) = ACTIVE_PRIVATE_YTDLP_DIRS.lock()
        {
            guard.retain(|p| p != &self.path);
        }
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Domain-agnostic `yt-dlp` staging runner resolving Netscape `cookies.txt` and `User-Agent`
/// automatically from `cookie_store` when cookies exist for `target_url`.
pub fn download_with_yt_dlp_and_cookie_store_blocking(
    yt_dlp_command: &str,
    target_url: &str,
    playlist_item_idx: Option<usize>,
    cookie_store: Option<&SharedCookieStore>,
    data_dir: Option<&Path>,
    is_private: bool,
    is_sandboxed: bool,
) -> Option<YtDlpDownloadedMedia> {
    download_with_yt_dlp_and_cookie_store_blocking_with_proxy(
        yt_dlp_command,
        target_url,
        playlist_item_idx,
        cookie_store,
        data_dir,
        is_private,
        is_sandboxed,
        &scry_core::ProxyPolicy::system(),
    )
}

/// Domain-agnostic `yt-dlp` staging runner with explicit [`scry_core::ProxyPolicy`] propagation.
#[allow(clippy::too_many_arguments)]
pub fn download_with_yt_dlp_and_cookie_store_blocking_with_proxy(
    yt_dlp_command: &str,
    target_url: &str,
    playlist_item_idx: Option<usize>,
    cookie_store: Option<&SharedCookieStore>,
    data_dir: Option<&Path>,
    is_private: bool,
    is_sandboxed: bool,
    proxy_policy: &scry_core::ProxyPolicy,
) -> Option<YtDlpDownloadedMedia> {
    let cookies = cookie_store.and_then(|cs| cs.netscape_cookies_for_url(target_url, is_private));
    let ua = cookie_store.map(|cs| cs.effective_user_agent_for_url(target_url, is_private));
    download_with_yt_dlp_blocking_with_proxy(
        yt_dlp_command,
        target_url,
        playlist_item_idx,
        cookies.as_deref(),
        ua.as_deref(),
        data_dir,
        is_private,
        is_sandboxed,
        proxy_policy,
    )
}

/// Domain-agnostic `yt-dlp` temporary staging runner (inherits system proxy environment).
#[allow(clippy::too_many_arguments)]
pub fn download_with_yt_dlp_blocking(
    yt_dlp_command: &str,
    target_url: &str,
    playlist_item_idx: Option<usize>,
    netscape_cookies: Option<&str>,
    user_agent: Option<&str>,
    data_dir: Option<&Path>,
    is_private: bool,
    is_sandboxed: bool,
) -> Option<YtDlpDownloadedMedia> {
    download_with_yt_dlp_blocking_with_proxy(
        yt_dlp_command,
        target_url,
        playlist_item_idx,
        netscape_cookies,
        user_agent,
        data_dir,
        is_private,
        is_sandboxed,
        &scry_core::ProxyPolicy::system(),
    )
}

/// Domain-agnostic `yt-dlp` temporary staging runner with explicit [`scry_core::ProxyPolicy`]
/// propagation:
/// - Creates a `0700` temporary stage directory (`ephemeral_runtime_base_dir()` `tmpfs` for
///   `PrivateTab`s or `<data_dir>/tmp` for regular tabs) cleaned up on completion/drop.
/// - Injects `0600` Netscape `cookies.txt` when supplied and deletes `cookies.txt` immediately
///   after `yt-dlp` exits.
/// - Propagates proxy settings via child environment variables (`HTTP_PROXY`/`HTTPS_PROXY`/
///   `ALL_PROXY`/`NO_PROXY`) rather than `--proxy` CLI arguments so credentials never appear in
///   process command lines (`Direct` clears proxy env vars; `System` inherits the environment).
/// - Enforces `TestSandbox` isolation (`is_sandboxed == true` blocks non-sandbox executables).
/// - Verifies the staged media output via [`verify_media_payload`] before returning bytes.
#[allow(clippy::too_many_arguments)]
pub fn download_with_yt_dlp_blocking_with_proxy(
    yt_dlp_command: &str,
    target_url: &str,
    playlist_item_idx: Option<usize>,
    netscape_cookies: Option<&str>,
    user_agent: Option<&str>,
    data_dir: Option<&Path>,
    is_private: bool,
    is_sandboxed: bool,
    proxy_policy: &scry_core::ProxyPolicy,
) -> Option<YtDlpDownloadedMedia> {
    let trimmed_cmd = yt_dlp_command.trim();
    if trimmed_cmd.is_empty() {
        return None;
    }
    let validated_url = match crate::profile::validate_external_http_url(target_url) {
        Ok(u) => u,
        Err(err) => {
            tracing::warn!(
                error = %err,
                "Refusing to invoke yt-dlp with disallowed URL"
            );
            return None;
        }
    };
    let trimmed_url = validated_url.as_str();
    if let Err(err) = proxy_policy.validate() {
        tracing::warn!(
            error = %err,
            url = trimmed_url,
            "Refusing to invoke yt-dlp with invalid proxy policy (fail-closed)"
        );
        return None;
    }
    let mut cmd_parts = trimmed_cmd.split_whitespace();
    let program = cmd_parts.next()?;
    let extra_args: Vec<&str> = cmd_parts.collect();

    if !allow_sandboxed_executable(program, is_sandboxed) {
        return None;
    }

    let pre_epoch = PRIVATE_MEDIA_STAGE_EPOCH.load(Ordering::Acquire);
    let ephem_dir = if is_sandboxed {
        scry_core::test_temp_root()
    } else {
        resolve_ephemeral_runtime_base_dir()
    };
    let base_dir = if is_private {
        ephem_dir
    } else if let Some(dd) = data_dir.filter(|d| !is_sandboxed || d.starts_with(&ephem_dir)) {
        dd.join("tmp")
    } else {
        ephem_dir
    };
    let stage = TempYtDlpStageDir::create(&base_dir, is_private).ok()?;
    let out_template = stage.path.join("out.%(ext)s");

    let mut cmd = Command::new(program);
    cmd.args(&extra_args)
        .arg("--no-part")
        .arg("--no-mtime")
        .arg("--no-progress")
        .arg("--no-warnings")
        .args(["--max-filesize", MAX_YTDLP_FILESIZE_ARG])
        .args(["-S", "res,ext:mp4:m4a,vcodec:h264"])
        .args(["--merge-output-format", "mp4"]);

    if let Some(idx) = playlist_item_idx {
        cmd.args(["-I", &(idx.saturating_add(1)).to_string()]);
    } else {
        cmd.args(["-I", "1"]);
    }

    if let Some(ua) = user_agent.filter(|s| !s.trim().is_empty()) {
        cmd.args(["--user-agent", ua.trim()]);
    }

    // Pass proxy settings via environment variables (`HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`/
    // `NO_PROXY`) rather than `--proxy` on the CLI so credentials never appear in `/proc/<pid>/cmdline`.
    apply_proxy_env_to_command(&mut cmd, proxy_policy);

    let staged_cookies_path = if let Some(cookies_txt) = netscape_cookies.filter(|s| !s.trim().is_empty()) {
        let cookies_path = stage.path.join("cookies.txt");
        if write_atomic_0600(&cookies_path, cookies_txt.as_bytes()).is_ok() {
            cmd.arg("--cookies").arg(&cookies_path);
            Some(cookies_path)
        } else {
            None
        }
    } else {
        None
    };

    cmd.arg("-o")
        .arg(&out_template)
        .arg("--")
        .arg(trimmed_url);

    let output_res = retry_on_executable_busy(|| cmd.output());
    if let Some(ref cpath) = staged_cookies_path {
        let _ = std::fs::remove_file(cpath);
    }

    let output = match output_res {
        Ok(out) => out,
        Err(err) => {
            tracing::debug!(error = %err, program, "yt-dlp invocation unavailable; falling back");
            return None;
        }
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let safe_stderr = redact_yt_dlp_stderr(&stderr, proxy_policy);
        tracing::warn!(
            status = ?output.status.code(),
            url = trimmed_url,
            stderr = %safe_stderr,
            "yt-dlp exited with non-zero status"
        );
        return None;
    }

    if is_private && PRIVATE_MEDIA_STAGE_EPOCH.load(Ordering::Acquire) != pre_epoch {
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
    let chosen_len = std::fs::metadata(&chosen_path).ok()?.len();
    if chosen_len > MAX_YTDLP_MEDIA_BYTES {
        tracing::warn!(
            url = trimmed_url,
            bytes = chosen_len,
            max_bytes = MAX_YTDLP_MEDIA_BYTES,
            "Refusing to read oversized yt-dlp media payload into memory"
        );
        return None;
    }
    let bytes = std::fs::read(&chosen_path).ok()?;
    let sniffed_fmt = verify_media_payload(&bytes, None).ok()?;

    let raw_ext = chosen_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_else(|| sniffed_fmt.bare_extension());
    let clean_ext: String = raw_ext
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let extension = if clean_ext.is_empty() {
        sniffed_fmt.bare_extension().to_string()
    } else {
        clean_ext
    };
    let filename_suffix = format!("ytdlp.{extension}");

    tracing::info!(
        url = trimmed_url,
        bytes = bytes.len(),
        extension = %extension,
        "yt-dlp staged verified media successfully"
    );
    Some(YtDlpDownloadedMedia {
        bytes,
        filename_suffix,
        extension,
    })
}

/// Immediately deletes all staged ephemeral media playback files and active `PrivateTab` `yt-dlp`
/// staging directories (`AllPrivateClosed` / exit).
pub fn purge_ephemeral_player_files() {
    PRIVATE_MEDIA_STAGE_EPOCH.fetch_add(1, Ordering::AcqRel);

    let active_ytdlp_dirs: Vec<PathBuf> = ACTIVE_PRIVATE_YTDLP_DIRS
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default();
    for dir in active_ytdlp_dirs {
        let _ = std::fs::remove_dir_all(&dir);
    }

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

fn redact_yt_dlp_stderr(stderr: &str, proxy_policy: &scry_core::ProxyPolicy) -> String {
    scry_core::redact_proxy_error(stderr.trim(), &proxy_policy.url)
}

/// Retries `op` briefly on transient `ETXTBSY` (`ExecutableFileBusy`), which Linux can return
/// when another thread in the same process calls `fork()` while a freshly written executable
/// script/binary is still closing its writable file descriptor.
fn retry_on_executable_busy<T>(mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    const MAX_ATTEMPTS: usize = 6;
    for attempt in 0..MAX_ATTEMPTS {
        match op() {
            Err(err)
                if err.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && attempt + 1 < MAX_ATTEMPTS =>
            {
                std::thread::sleep(std::time::Duration::from_millis(5 * (attempt as u64 + 1)));
            }
            res => return res,
        }
    }
    op()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_external_media_player_fails_closed_on_invalid_manual_proxy_for_remote_url() {
        let invalid = scry_core::ProxyPolicy::manual("ftp://alice:s3cr3t@proxy.local:8080", "");
        let player = ExternalMediaPlayer::new().with_proxy_policy(invalid.clone());

        let err = player
            .play("https://example.com/video.mp4", true)
            .expect_err("invalid manual proxy must fail closed for remote play()");
        assert!(!err.contains("s3cr3t"), "error must redact password: {err}");

        let err_url = player
            .play_url("https://example.com/video.mp4", true)
            .expect_err("invalid manual proxy must fail closed for play_url()");
        assert!(
            !err_url.contains("s3cr3t"),
            "error must redact password: {err_url}"
        );

        let empty_manual = scry_core::ProxyPolicy::manual("", "");
        assert!(
            open_url_in_native_media_player_with_proxy(
                "https://example.com/video.mp4",
                &empty_manual,
                true
            )
            .is_err()
        );
        assert!(
            open_native_media_player_with_proxy(
                "https://example.com/video.mp4",
                &empty_manual,
                true
            )
            .is_err()
        );

        // Local paths do not require remote proxy validation.
        assert!(player.play("/tmp/local_video.mp4", true).is_ok());
    }

    #[test]
    fn test_yt_dlp_fails_closed_on_invalid_manual_proxy_and_redacts_stderr() {
        let sandbox = scry_core::TestSandbox::new("yt_dlp_invalid_proxy");
        let sentinel = sandbox.join("invoked.txt");
        let mock_script = sandbox.join("mock_yt_dlp.sh");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let script = format!("#!/bin/sh\necho ran > '{}'\nexit 1\n", sentinel.display());
            std::fs::write(&mock_script, script).expect("write mock script");
            std::fs::set_permissions(&mock_script, std::fs::Permissions::from_mode(0o700))
                .expect("chmod mock script");
        }

        let invalid = scry_core::ProxyPolicy::manual("ftp://alice:s3cr3t@proxy.local:8080", "");
        let res = download_with_yt_dlp_blocking_with_proxy(
            &mock_script.to_string_lossy(),
            "https://example.com/watch?v=1",
            None,
            None,
            None,
            Some(sandbox.path()),
            false,
            true,
            &invalid,
        );
        assert!(res.is_none(), "invalid manual proxy must fail closed");
        assert!(
            !sentinel.exists(),
            "yt-dlp must not be spawned when proxy policy is invalid"
        );

        let policy_with_creds =
            scry_core::ProxyPolicy::manual("http://alice:s3cr3tYtPass@proxy.local:8080", "");
        let raw_stderr = "ERROR: Unable to connect to proxy http://alice:s3cr3tYtPass@proxy.local:8080 (auth alice:s3cr3tYtPass)";
        let redacted = redact_yt_dlp_stderr(raw_stderr, &policy_with_creds);
        assert!(!redacted.contains("s3cr3tYtPass"), "stderr must be redacted: {redacted}");
        assert!(redacted.contains("http://***@proxy.local:8080"), "redacted stderr: {redacted}");
    }

    #[test]
    fn test_player_and_yt_dlp_reject_non_http_urls_and_pass_double_dash() {
        let player = ExternalMediaPlayer::new();
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/plain,hi",
            "-evil-flag",
            "https://example.com/a\nb",
        ] {
            assert!(
                player.play_url(bad, true).is_err(),
                "play_url must reject {bad:?}"
            );
            assert!(
                open_url_in_native_media_player_with_proxy(
                    bad,
                    &scry_core::ProxyPolicy::system(),
                    true
                )
                .is_err(),
                "open_url_in_native_media_player_with_proxy must reject {bad:?}"
            );
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let sandbox = scry_core::TestSandbox::new("player_double_dash_and_ytdlp_url");
            let args_log = sandbox.join("args.log");
            let mock_player = sandbox.join("mock_player.sh");
            std::fs::write(
                &mock_player,
                format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", args_log.display()),
            )
            .expect("write mock player");
            std::fs::set_permissions(&mock_player, std::fs::Permissions::from_mode(0o700))
                .expect("chmod mock player");

            let custom = ExternalMediaPlayer::with_command(mock_player.to_string_lossy());
            custom
                .play("-dash-prefixed.mp4", true)
                .expect("play with dash-prefixed filename");
            let lines: Vec<String> = std::fs::read_to_string(&args_log)
                .expect("read args")
                .lines()
                .map(String::from)
                .collect();
            assert_eq!(lines, vec!["./-dash-prefixed.mp4"]);

            // yt-dlp must reject non-http URLs without spawning the script
            let sentinel = sandbox.join("ytdlp_ran.txt");
            let mock_ytdlp = sandbox.join("mock_ytdlp.sh");
            std::fs::write(
                &mock_ytdlp,
                format!("#!/bin/sh\necho ran > '{}'\n", sentinel.display()),
            )
            .expect("write mock ytdlp");
            std::fs::set_permissions(&mock_ytdlp, std::fs::Permissions::from_mode(0o700))
                .expect("chmod mock ytdlp");
            let res = download_with_yt_dlp_blocking_with_proxy(
                &mock_ytdlp.to_string_lossy(),
                "file:///etc/passwd",
                None,
                None,
                None,
                Some(sandbox.path()),
                false,
                true,
                &scry_core::ProxyPolicy::system(),
            );
            assert!(res.is_none(), "yt-dlp must reject file:// URL");
            assert!(!sentinel.exists(), "yt-dlp must not spawn for rejected URL");
        }
    }

    #[test]
    fn test_is_remote_http_url_case_insensitive_and_play_with_audio_validation() {
        assert!(is_remote_http_url("http://example.com/a.mp4"));
        assert!(is_remote_http_url("https://example.com/a.mp4"));
        assert!(is_remote_http_url("HTTPS://example.com/a.mp4"));
        assert!(is_remote_http_url("HtTp://example.com/a.mp4"));
        assert!(!is_remote_http_url("/tmp/video.mp4"));

        let invalid = scry_core::ProxyPolicy::manual("ftp://proxy.local:8080", "");
        let player = ExternalMediaPlayer::new().with_proxy_policy(invalid);
        assert!(
            player.play("HTTPS://example.com/video.mp4", true).is_err(),
            "uppercase HTTPS:// must be recognized as remote and fail closed on invalid proxy"
        );

        let clean_player = ExternalMediaPlayer::new();
        for (media, audio) in [
            ("/tmp/video.mp4\n--evil", "/tmp/audio.ogg"),
            ("/tmp/video.mp4", "/tmp/audio.ogg\0bad"),
            ("https://example.com/v.mp4", "/tmp/audio.ogg"),
            ("/tmp/video.mp4", "file:///etc/passwd"),
            ("/tmp/video.mp4", "http://127.0.0.1/a.ogg"),
        ] {
            assert!(
                clean_player
                    .play_with_audio(media, audio, false, true)
                    .is_err(),
                "play_with_audio must reject ({media:?}, {audio:?})"
            );
        }
        assert!(
            clean_player
                .play_with_audio("/tmp/video.mp4", "/tmp/audio.ogg", false, true)
                .is_ok()
        );
    }

    #[test]
    fn test_private_ephemeral_and_ytdlp_stage_dirs_are_exclusive_randomized_0700() {
        let sandbox = scry_core::TestSandbox::new("exclusive_random_0700_dirs");
        let e1 = create_private_ephemeral_dir(sandbox.path()).expect("ephemeral dir 1");
        let e2 = create_private_ephemeral_dir(sandbox.path()).expect("ephemeral dir 2");
        assert_ne!(e1, e2, "ephemeral dirs must have unique randomized names");
        assert!(e1.is_dir() && e2.is_dir());

        let y1 = TempYtDlpStageDir::create(sandbox.path(), false).expect("ytdlp stage 1");
        let y2 = TempYtDlpStageDir::create(sandbox.path(), false).expect("ytdlp stage 2");
        assert_ne!(
            y1.path, y2.path,
            "yt-dlp stage dirs must have unique randomized names"
        );
        assert!(y1.path.is_dir() && y2.path.is_dir());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for dir in [&e1, &e2, &y1.path, &y2.path] {
                let mode = std::fs::metadata(dir)
                    .expect("metadata")
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(mode, 0o700, "dir {} must be 0o700", dir.display());
            }
        }
    }

    #[test]
    fn test_custom_player_args_do_not_inject_bogus_double_dash_and_normalize_leading_dash() {
        // 1. Non-getopt players / wrapper scripts / xdg-open / iina must NOT get `--` injected.
        assert_eq!(
            build_custom_player_args("xdg-open", &[], "https://example.com/v.mp4"),
            vec!["https://example.com/v.mp4"]
        );
        assert_eq!(
            build_custom_player_args("iina", &[], "https://example.com/v.mp4"),
            vec!["https://example.com/v.mp4"]
        );
        assert_eq!(
            build_custom_player_args("/usr/local/bin/my-wrapper.sh", &[], "/tmp/clip.mp4"),
            vec!["/tmp/clip.mp4"]
        );

        // 2. Local filename starting with `-` is normalized to `./-...` for ALL players.
        assert_eq!(
            build_custom_player_args("xdg-open", &[], "-evil.mp4"),
            vec!["./-evil.mp4"]
        );
        assert_eq!(
            build_custom_player_args("/usr/local/bin/my-wrapper.sh", &[], "-evil.mp4"),
            vec!["./-evil.mp4"]
        );

        // 3. Known getopt players (mpv, vlc, gio open) still get `--` without duplicating it.
        assert_eq!(
            build_custom_player_args("mpv", &["--fullscreen"], "https://example.com/v.mp4"),
            vec!["--fullscreen", "--", "https://example.com/v.mp4"]
        );
        assert_eq!(
            build_custom_player_args("mpv", &["--fullscreen", "--"], "https://example.com/v.mp4"),
            vec!["--fullscreen", "--", "https://example.com/v.mp4"]
        );
        assert_eq!(
            build_custom_player_args("gio", &["open"], "-evil.mp4"),
            vec!["open", "--", "./-evil.mp4"]
        );

        // 4. End-to-end sandboxed wrapper script receives $1 directly without a bogus `--`.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let sandbox = scry_core::TestSandbox::new("player_wrapper_no_double_dash");
            let out_file = sandbox.path().join("argv.txt");
            let script = sandbox.path().join("wrapper.sh");
            std::fs::write(
                &script,
                format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\n", out_file.display()),
            )
            .expect("write wrapper");
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
                .expect("chmod wrapper");

            let player = ExternalMediaPlayer::with_command(script.to_string_lossy());
            player
                .play("https://example.com/media.mp4", true)
                .expect("play url via wrapper");
            let recorded = std::fs::read_to_string(&out_file).expect("read argv");
            assert_eq!(recorded.trim(), "https://example.com/media.mp4");

            player.play("-evil.mp4", true).expect("play dash file via wrapper");
            let recorded_dash = std::fs::read_to_string(&out_file).expect("read dash argv");
            assert_eq!(recorded_dash.trim(), "./-evil.mp4");
        }
    }
}
