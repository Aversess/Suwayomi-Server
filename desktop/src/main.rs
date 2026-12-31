// No console window behind the app on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod engine;
mod local;
mod model;
mod selftest;
mod slicer;
mod store;
mod theme;
mod ui;

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--selftest") {
        std::process::exit(selftest::run());
    }
    // Leave a trace of any crash, since the release build has no console.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let dir = store::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let line = format!("{} {info}\n{}\n", store::now(), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")).and_then(|mut f| {
            std::io::Write::write_all(&mut f, line.as_bytes())
        });
        default_hook(info);
    }));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Suwayomi")
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([720.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native("Suwayomi", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
