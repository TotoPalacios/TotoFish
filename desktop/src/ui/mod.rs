pub mod academy;
pub mod app;
pub mod board;
pub mod charts;
pub mod diagnostics_view;
pub mod drills_view;
pub mod explorer_panel;
pub mod home_view;
pub mod modals;
pub mod pieces;
pub mod repertoire_view;
pub mod review_panel;
pub mod theme;

use eframe::egui;

const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/icons/app_icon_256.png");

pub fn run_app() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("TotoFish")
        .with_inner_size([1360.0, 840.0])
        .with_min_inner_size([960.0, 620.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(APP_ICON_PNG) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "TotoFish",
        options,
        Box::new(|cc| Ok(Box::new(app::TotoFishApp::new(cc)))),
    )
}
