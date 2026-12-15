#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod history;
mod jobs;
mod player;
mod preview;
mod settings;
mod theme;
mod timeline;
mod waveform;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RythmoCreate")
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([900.0, 600.0])
            .with_app_id("rythmocreate")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon-256.png")).unwrap_or_default()),
        ..Default::default()
    };
    let mut file = None;
    let mut mode = None;
    for a in std::env::args().skip(1) {
        match a.strip_prefix("--mode=") {
            Some(m) => mode = Some(m.to_string()),
            None => file = Some(std::path::PathBuf::from(a)),
        }
    }
    eframe::run_native("RythmoCreate", options, Box::new(move |cc| Ok(Box::new(app::RythmoApp::new(cc, file, mode.as_deref())))))
}
