use std::process::Command;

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
