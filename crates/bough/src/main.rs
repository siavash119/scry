#[cfg(feature = "iced")]
fn build_router() -> bough_iced::ViewRouter {
    #[allow(unused_mut)]
    let mut router = bough_iced::ViewRouter::new();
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

#[cfg(not(feature = "iced"))]
fn build_headless_router() -> bough_runtime::RuntimeRouter {
    #[allow(unused_mut)]
    let mut router = bough_runtime::RuntimeRouter::new();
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

#[cfg(feature = "iced")]
fn main() -> iced::Result {
    bough_iced::BrowserShell::run(
        bough_iced::ShellProfile::multi_plugin("bough", "Bough").with_toolkit_id("iced"),
        build_router,
    )
}

#[cfg(not(feature = "iced"))]
fn main() {
    bough_runtime::RuntimeRouter::run_headless(
        bough_runtime::ShellProfile::multi_plugin("bough", "Bough"),
        build_headless_router,
    );
}
