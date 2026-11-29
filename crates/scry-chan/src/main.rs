#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    let profile = scry_runtime::ShellProfile::standalone("scry-chan", "scry-chan")
        .with_url_placeholder("Open /board/ or URL...");
    scry_runtime::launch_standalone!(profile, scry_plugin_chan::ChanPlugin::new_plugin);
}
