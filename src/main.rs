use rschan::iced_ui::app::IcedApp;

fn main() -> iced::Result {
    std::panic::set_hook(Box::new(|info| {
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            *s
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "unknown panic payload"
        };
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        eprintln!("rschan caught panic at [{}]: {}", loc, msg);
    }));

    rschan::model::api::ensure_media_server_started();

    iced::application(
        IcedApp::new,
        IcedApp::update,
        IcedApp::view,
    )
    .title(IcedApp::title)
    .subscription(IcedApp::subscription)
    .window(iced::window::Settings {
        size: iced::Size::new(1280.0, 840.0),
        ..Default::default()
    })
    .centered()
    .run()
}
