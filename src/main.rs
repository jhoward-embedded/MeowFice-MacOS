// Hide the console on Windows; harmless on macOS/Linux.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod bridge;
mod model;
mod scene;

fn main() -> eframe::Result<()> {
    let icon = load_icon();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1024.0, 640.0])
            .with_maximized(true)
            .with_title("MeowFice - Pixel Cat Office")
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "MeowFice",
        options,
        Box::new(|cc| Ok(Box::new(app::MeowFice::new(cc)))),
    )
}

fn load_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .expect("embedded icon")
        .resize_to_fill(128, 128, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let (width, height) = img.dimensions();
    egui::IconData { rgba: img.into_raw(), width, height }
}
