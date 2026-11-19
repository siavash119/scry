#[cfg(feature = "iced")]
fn build_iced_router() -> bough_iced::ViewRouter {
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

#[cfg(any(feature = "egui", feature = "egui-glow"))]
fn build_egui_router() -> bough_egui::ViewRouter {
    #[allow(unused_mut)]
    let mut router = bough_egui::ViewRouter::new();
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

#[cfg(not(any(feature = "iced", feature = "egui", feature = "egui-glow")))]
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

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let env_tk = std::env::var("BOUGH_TOOLKIT").ok();
    let requested_tk = match bough_runtime::peek_cli_toolkit(&raw_args, env_tk.as_deref()) {
        Ok(tk) => tk,
        Err(err) => {
            eprintln!("Error: {err}");
            std::process::exit(1);
        }
    };

    let base_profile = bough_runtime::ShellProfile::multi_plugin("bough", "Bough");

    match requested_tk.as_deref() {
        Some("egui") => {
            #[cfg(any(feature = "egui", feature = "egui-glow"))]
            {
                if let Err(err) = bough_egui::BrowserShell::run(
                    base_profile.with_toolkit_id("egui"),
                    build_egui_router,
                ) {
                    eprintln!("Error: {err}");
                    std::process::exit(1);
                }
            }
            #[cfg(not(any(feature = "egui", feature = "egui-glow")))]
            {
                let _ = base_profile;
                eprintln!(
                    "Error: Toolkit 'egui' is not compiled into this binary (enable Cargo feature `egui` or `egui-glow`)"
                );
                std::process::exit(1);
            }
        }
        Some("iced") => {
            #[cfg(feature = "iced")]
            {
                if let Err(err) = bough_iced::BrowserShell::run(
                    base_profile.with_toolkit_id("iced"),
                    build_iced_router,
                ) {
                    eprintln!("Error: {err}");
                    std::process::exit(1);
                }
            }
            #[cfg(not(feature = "iced"))]
            {
                let _ = base_profile;
                eprintln!(
                    "Error: Toolkit 'iced' is not compiled into this binary (enable Cargo feature `iced`)"
                );
                std::process::exit(1);
            }
        }
        _ => {
            #[cfg(feature = "iced")]
            {
                if let Err(err) = bough_iced::BrowserShell::run(
                    base_profile.with_toolkit_id("iced"),
                    build_iced_router,
                ) {
                    eprintln!("Error: {err}");
                    std::process::exit(1);
                }
            }
            #[cfg(all(
                not(feature = "iced"),
                any(feature = "egui", feature = "egui-glow")
            ))]
            {
                if let Err(err) = bough_egui::BrowserShell::run(
                    base_profile.with_toolkit_id("egui"),
                    build_egui_router,
                ) {
                    eprintln!("Error: {err}");
                    std::process::exit(1);
                }
            }
            #[cfg(not(any(feature = "iced", feature = "egui", feature = "egui-glow")))]
            {
                bough_runtime::RuntimeRouter::run_headless(base_profile, build_headless_router);
            }
        }
    }
}
