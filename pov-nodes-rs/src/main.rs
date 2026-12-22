//! Pov'Nodes — interface Rust (egui) sur le moteur Python existant.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod engine;
mod flow;
mod i18n;
mod state;
mod theme;

use eframe::egui;

/// Icône de la fenêtre et de la barre des tâches : décodée depuis le .ico du
/// projet (même source que la ressource embarquée par build.rs).
fn app_icon() -> Option<egui::IconData> {
    const ICO: &[u8] = include_bytes!("../../Pov-nodes.ico");
    let img = image::load_from_memory(ICO).ok()?.to_rgba8();
    let (w, h) = (img.width(), img.height());
    Some(egui::IconData {
        width: w,
        height: h,
        rgba: img.into_raw(),
    })
}

fn main() -> eframe::Result {
    state::adopt_old_settings();
    let icon = app_icon();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Pov'Nodes")
        .with_inner_size([1180.0, 720.0])
        .with_min_inner_size([820.0, 520.0]);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "PovNodes",
        options,
        Box::new(|cc| Ok(Box::new(app::PovNodesApp::new(cc)))),
    )
}
