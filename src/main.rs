#[cfg(feature = "iced")]
fn main() -> iced::Result {
    bough_iced::BrowserShell::run(
        bough_iced::ShellProfile::standalone("rschan", "rschan")
            .with_toolkit_id("iced")
            .with_url_placeholder("Open /board/ or URL..."),
        || bough_iced::ViewRouter::new().with_plugin(rschan::ChanPlugin::new_plugin()),
    )
}

#[cfg(not(feature = "iced"))]
fn main() {
    bough_runtime::RuntimeRouter::run_headless(
        bough_runtime::ShellProfile::standalone("rschan", "rschan")
            .with_url_placeholder("Open /board/ or URL..."),
        || bough_runtime::RuntimeRouter::new().with_plugin(rschan::ChanPlugin::new_plugin()),
    );
}
