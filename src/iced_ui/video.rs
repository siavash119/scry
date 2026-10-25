use std::sync::{Arc, Mutex};
use libmpv2::Mpv;

pub struct VideoPlayer {
    mpv: Arc<Mutex<Option<Mpv>>>,
}

impl VideoPlayer {
    fn create_mpv() -> Result<Mpv, libmpv2::Error> {
        // Ok(Mpv::new().unwrap())
        Mpv::with_initializer(|init| {
            let _ = init.set_option("config-dir", "/home/arya/.config/mpv");
            let _ = init.set_option("config", "mpv.conf");
            // let _ = init.set_property("vo", "gpu");
            // let _ = init.set_property("hwdec", "auto-safe");
            // let _ = init.set_property("osc", true);
            // let _ = init.set_property("input-default-bindings", true);
            // let _ = init.set_property("input-vo-keyboard", true);
            let _ = init.set_property("loop-file", "inf");
            let _ = init.set_property("force-window", "no");
            let _ = init.set_property("idle", "yes");
            let _ = init.set_property("keep-open", "no");
            Ok(())
        })
    }

    pub fn new() -> Result<Self, libmpv2::Error> {
        let mpv = Self::create_mpv()?;
        Ok(Self {
            mpv: Arc::new(Mutex::new(Some(mpv))),
        })
    }

    pub fn play(&self, path_or_url: &str) -> Result<(), libmpv2::Error> {
        let mut guard = self.mpv.lock().unwrap();
        if guard.is_none() {
            if let Ok(new_mpv) = Self::create_mpv() {
                *guard = Some(new_mpv);
            }
        }

        if let Some(mpv) = guard.as_ref() {
            let _ = mpv.set_property("vid", "auto");
            let _ = mpv.set_property("force-window", "yes");
            let res = mpv.command("loadfile", &[path_or_url, "replace"]);
            if res.is_err() {
                if let Ok(new_mpv) = Self::create_mpv() {
                    let _ = new_mpv.set_property("vid", "auto");
                    let _ = new_mpv.set_property("force-window", "yes");
                    let res2 = new_mpv.command("loadfile", &[path_or_url, "replace"]);
                    *guard = Some(new_mpv);
                    return res2;
                }
            }
            res
        } else {
            Ok(())
        }
    }

    pub fn toggle_pause(&self) -> Result<(), libmpv2::Error> {
        let guard = self.mpv.lock().unwrap();
        if let Some(mpv) = guard.as_ref() {
            mpv.command("cycle", &["pause"])
        } else {
            Ok(())
        }
    }

    pub fn toggle_mute(&self) -> Result<(), libmpv2::Error> {
        let guard = self.mpv.lock().unwrap();
        if let Some(mpv) = guard.as_ref() {
            mpv.command("cycle", &["mute"])
        } else {
            Ok(())
        }
    }

    pub fn stop(&self) -> Result<(), libmpv2::Error> {
        let mut guard = self.mpv.lock().unwrap();
        if let Some(mpv) = guard.as_mut() {
            let _ = mpv.set_property("vid", "no");
            let _ = mpv.set_property("force-window", "no");
            let _ = mpv.command("stop", &[]);
        }
        Ok(())
    }
}
