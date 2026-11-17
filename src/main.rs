use bough_iced::{BrowserShell, ShellProfile, ViewRouter};
use rschan::ChanPlugin;

fn build_standalone_router() -> ViewRouter {
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router
}

fn main() -> iced::Result {
    BrowserShell::run(
        ShellProfile::standalone("rschan", "rschan")
            .with_url_placeholder("Open /board/ or URL..."),
        build_standalone_router,
    )
}
