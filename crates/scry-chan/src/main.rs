fn main() {
    let launch_tk = scry_runtime::resolve_process_launch_toolkit(
        cfg!(feature = "iced"),
        cfg!(any(feature = "egui", feature = "egui-glow")),
    );
    let profile = scry_runtime::ShellProfile::standalone("scry-chan", "Scry Chan")
        .with_url_placeholder("Open /board/ or URL...");

    match launch_tk {
        #[cfg(any(feature = "egui", feature = "egui-glow"))]
        Some("egui") => {
            if let Err(err) = scry_egui::BrowserShell::run_standalone(
                profile,
                scry_plugin_chan::ChanPlugin::new_plugin,
            ) {
                eprintln!("Error: {err}");
                std::process::exit(1);
            }
        }
        #[cfg(feature = "iced")]
        Some("iced") => {
            if let Err(err) = scry_iced::BrowserShell::run_standalone(
                profile,
                scry_plugin_chan::ChanPlugin::new_plugin,
            ) {
                eprintln!("Error: {err}");
                std::process::exit(1);
            }
        }
        _ => {
            #[cfg(not(any(feature = "iced", feature = "egui", feature = "egui-glow")))]
            {
                scry_runtime::RuntimeRouter::run_headless_standalone(
                    profile,
                    scry_plugin_chan::ChanPlugin::new_plugin,
                );
            }
            #[cfg(any(feature = "iced", feature = "egui", feature = "egui-glow"))]
            {
                let _ = profile;
            }
        }
    }
}
