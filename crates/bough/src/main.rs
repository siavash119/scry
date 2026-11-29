#[cfg(feature = "iced")]
fn build_iced_router() -> scry_iced::ViewRouter {
    #[allow(unused_mut)]
    let mut router = scry_iced::ViewRouter::new();
    #[cfg(feature = "chan")]
    {
        router.register_plugin(scry_plugin_chan::ChanPlugin::new_plugin());
    }
    #[cfg(feature = "notes")]
    {
        router.register_plugin(scry_plugin_notes::NotesPlugin::new());
    }
    #[cfg(feature = "x")]
    {
        router.register_plugin(scry_plugin_x::XPlugin::new());
    }
    router
}

#[cfg(any(feature = "egui", feature = "egui-glow"))]
fn build_egui_router() -> scry_egui::ViewRouter {
    #[allow(unused_mut)]
    let mut router = scry_egui::ViewRouter::new();
    #[cfg(feature = "chan")]
    {
        router.register_plugin(scry_plugin_chan::ChanPlugin::new_plugin());
    }
    #[cfg(feature = "notes")]
    {
        router.register_plugin(scry_plugin_notes::NotesPlugin::new());
    }
    #[cfg(feature = "x")]
    {
        router.register_plugin(scry_plugin_x::XPlugin::new());
    }
    router
}

#[cfg(not(any(feature = "iced", feature = "egui", feature = "egui-glow")))]
fn build_headless_router() -> scry_runtime::RuntimeRouter {
    #[allow(unused_mut)]
    let mut router = scry_runtime::RuntimeRouter::new();
    #[cfg(feature = "chan")]
    {
        router.register_plugin(scry_plugin_chan::ChanPlugin::new_plugin());
    }
    #[cfg(feature = "notes")]
    {
        router.register_plugin(scry_plugin_notes::NotesPlugin::new());
    }
    #[cfg(feature = "x")]
    {
        router.register_plugin(scry_plugin_x::XPlugin::new());
    }
    router
}

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let launch_tk = match scry_runtime::resolve_launch_toolkit(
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

    let base_profile = scry_runtime::ShellProfile::multi_plugin("bough", "Bough");

    match launch_tk {
        #[cfg(any(feature = "egui", feature = "egui-glow"))]
        Some("egui") => {
            if let Err(err) = scry_egui::BrowserShell::run(
                base_profile.with_toolkit_id("egui"),
                build_egui_router,
            ) {
                eprintln!("Error: {err}");
                std::process::exit(1);
            }
        }
        #[cfg(feature = "iced")]
        Some("iced") => {
            if let Err(err) = scry_iced::BrowserShell::run(
                base_profile.with_toolkit_id("iced"),
                build_iced_router,
            ) {
                eprintln!("Error: {err}");
                std::process::exit(1);
            }
        }
        _ => {
            #[cfg(not(any(feature = "iced", feature = "egui", feature = "egui-glow")))]
            {
                scry_runtime::RuntimeRouter::run_headless(base_profile, build_headless_router);
            }
            #[cfg(any(feature = "iced", feature = "egui", feature = "egui-glow"))]
            {
                let _ = base_profile;
            }
        }
    }
}
