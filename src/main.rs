#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod app;
mod config;
mod style;
mod worker;
use eframe::egui;
fn main() -> eframe::Result {
    if let Some(code) = redgit::actions::rebase_helper() {
        std::process::exit(code)
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("RedGit")
        .with_inner_size([1280., 720.])
        .with_min_inner_size([900., 540.])
        .with_decorations(false);
    if let Ok(pic) = image::load_from_memory(include_bytes!("../assets/RedGit.ico")) {
        let rgba = pic.into_rgba8();
        let (width, height) = rgba.dimensions();
        viewport = viewport.with_icon(egui::IconData {
            rgba: rgba.into_raw(),
            width,
            height,
        });
    }
    let options = eframe::NativeOptions {
        viewport,
        vsync: true,
        multisampling: 0,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "RedGit",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx)))),
    )
}
