fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let launch_tk = match bough_runtime::resolve_launch_toolkit(
        &raw_args,
        cfg!(feature = "iced"),
        cfg!(any(feature = "egui", feature = "egui-glow")),
    ) {
        Ok(tk) => tk,
        Err(err) => {
            eprintln!("Error: {err}");
            std::process::exit(1);
        }
    };

    let base_profile = bough_runtime::ShellProfile::standalone("rschan", "rschan")
        .with_url_placeholder("Open /board/ or URL...");

    match launch_tk {
        #[cfg(any(feature = "egui", feature = "egui-glow"))]
        Some("egui") => {
            if let Err(err) = bough_egui::BrowserShell::run(
                base_profile.with_toolkit_id("egui"),
                || bough_egui::ViewRouter::new().with_plugin(rschan::ChanPlugin::new_plugin()),
            ) {
                eprintln!("Error: {err}");
                std::process::exit(1);
            }
        }
        #[cfg(feature = "iced")]
        Some("iced") => {
            if let Err(err) = bough_iced::BrowserShell::run(
                base_profile.with_toolkit_id("iced"),
                || bough_iced::ViewRouter::new().with_plugin(rschan::ChanPlugin::new_plugin()),
            ) {
                eprintln!("Error: {err}");
                std::process::exit(1);
            }
        }
        _ => {
            #[cfg(not(any(feature = "iced", feature = "egui", feature = "egui-glow")))]
            {
                bough_runtime::RuntimeRouter::run_headless(base_profile, || {
                    bough_runtime::RuntimeRouter::new()
                        .with_plugin(rschan::ChanPlugin::new_plugin())
                });
            }
            #[cfg(any(feature = "iced", feature = "egui", feature = "egui-glow"))]
            {
                let _ = base_profile;
            }
        }
    }
}
