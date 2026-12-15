#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

macro_rules! register_compiled_plugins {
    ($router:ident) => {
        #[cfg(feature = "chan")]
        {
            $router.register_plugin(scry_plugin_chan::ChanPlugin::new_plugin());
        }
        #[cfg(feature = "notes")]
        {
            $router.register_plugin(scry_plugin_notes::NotesPlugin::new());
        }
        #[cfg(feature = "x")]
        {
            $router.register_plugin(scry_plugin_x::XPlugin::new());
        }
        #[cfg(feature = "reddit")]
        {
            $router.register_plugin(scry_plugin_reddit::RedditPlugin::new());
        }
        #[cfg(feature = "rss")]
        {
            $router.register_plugin(scry_plugin_rss::RssPlugin::new());
        }
        #[cfg(feature = "hn")]
        {
            $router.register_plugin(scry_plugin_hn::HnPlugin::new());
        }
        #[cfg(feature = "forum")]
        {
            $router.register_plugin(scry_plugin_forum::ForumPlugin::new());
        }
    };
}

#[cfg(feature = "iced")]
fn build_iced_router() -> scry_iced::ViewRouter {
    #[allow(unused_mut)]
    let mut router = scry_iced::ViewRouter::new();
    register_compiled_plugins!(router);
    router
}

#[cfg(any(feature = "egui", feature = "egui-glow"))]
fn build_egui_router() -> scry_egui::ViewRouter {
    #[allow(unused_mut)]
    let mut router = scry_egui::ViewRouter::new();
    register_compiled_plugins!(router);
    router
}

#[cfg(not(any(feature = "iced", feature = "egui", feature = "egui-glow")))]
fn build_headless_router() -> scry_runtime::RuntimeRouter {
    #[allow(unused_mut)]
    let mut router = scry_runtime::RuntimeRouter::new();
    register_compiled_plugins!(router);
    router
}

fn main() {
    let launch_tk = scry_runtime::resolve_process_launch_toolkit(
        cfg!(feature = "iced"),
        cfg!(any(feature = "egui", feature = "egui-glow")),
    );
    let base_profile = scry_runtime::ShellProfile::multi_plugin("scry", "scry");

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
