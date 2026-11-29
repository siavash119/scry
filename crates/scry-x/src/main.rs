#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    let profile = scry_runtime::ShellProfile::standalone("scry-x", "scry-x")
        .with_url_placeholder("Open x.com URL, @handle, or search...");
    scry_runtime::launch_standalone!(profile, scry_plugin_x::XPlugin::new);
}
