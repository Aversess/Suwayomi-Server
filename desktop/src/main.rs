mod app;
mod engine;
mod local;
mod model;
mod slicer;
mod store;
mod theme;
mod ui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Suwayomi")
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([720.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native("Suwayomi", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
