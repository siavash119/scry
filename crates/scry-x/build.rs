#[path = "../../build.rs"]
mod root_build;

fn main() {
    root_build::embed_windows_icon("../../assets/icons/scry.ico");
}
