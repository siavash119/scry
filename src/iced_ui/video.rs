use std::process::Command;

#[derive(Debug, Clone, Default)]
pub struct VideoPlayer;

impl VideoPlayer {
    pub fn new() -> Result<Self, String> {
        Ok(Self)
    }

    pub fn play(&self, path_or_url: &str) -> Result<(), String> {
        open_native_player(path_or_url)
    }

    pub fn toggle_pause(&self) -> Result<(), String> {
        Ok(())
    }

    pub fn toggle_mute(&self) -> Result<(), String> {
        Ok(())
    }

    pub fn stop(&self) -> Result<(), String> {
        Ok(())
    }
}

pub fn open_native_player(path_or_url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(&["/C", "start", "", path_or_url])
            .spawn()
            .map_err(|e| format!("Failed to open video in native player: {}", e))?;
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(path_or_url)
            .spawn()
            .map_err(|e| format!("Failed to open video in native player: {}", e))?;
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let res = Command::new("xdg-open")
            .arg(path_or_url)
            .spawn();

        if res.is_err() {
            let res_gio = Command::new("gio")
                .args(&["open", path_or_url])
                .spawn();

            if res_gio.is_err() {
                Command::new("mpv")
                    .arg(path_or_url)
                    .spawn()
                    .map_err(|e| format!("Failed to open video in native player: {}", e))?;
            }
        }
    }

    Ok(())
}
