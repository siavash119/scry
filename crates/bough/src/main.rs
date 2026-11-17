use bough_iced::{BrowserShell, ShellProfile, ViewRouter};

fn build_router() -> ViewRouter {
    #[allow(unused_mut)]
    let mut router = ViewRouter::new();
    #[cfg(feature = "chan")]
    {
        router.register_plugin(bough_plugin_chan::ChanPlugin::new_plugin());
    }
    #[cfg(feature = "notes")]
    {
        router.register_plugin(bough_plugin_notes::NotesPlugin::new());
    }
    router
}

fn main() -> iced::Result {
    BrowserShell::run(ShellProfile::multi_plugin("bough", "Bough"), build_router)
}
