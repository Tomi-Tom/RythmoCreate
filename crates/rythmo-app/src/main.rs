#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod jobs;
mod player;
mod timeline;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RythmoCreate")
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    let arg = std::env::args().nth(1).map(std::path::PathBuf::from);
    eframe::run_native("RythmoCreate", options, Box::new(move |cc| Ok(Box::new(app::RythmoApp::new(cc, arg)))))
}
