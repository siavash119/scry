use dioxus::desktop::{Config, WindowBuilder};
use dioxus::prelude::*;
use rschan::app::App;

fn main() {
    let cfg = Config::new()
        .with_disable_drag_drop_handler(true)
        .with_window(
            WindowBuilder::new()
                .with_title("rschan - 4chan Browser")
                .with_inner_size(dioxus::desktop::LogicalSize::new(1280.0, 840.0)),
        );
    LaunchBuilder::desktop().with_cfg(cfg).launch(App);
}
