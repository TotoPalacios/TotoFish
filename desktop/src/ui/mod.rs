pub mod academy;
pub mod app;
pub mod board;
pub mod charts;
pub mod diagnostics_view;
pub mod drills_view;
pub mod explorer_panel;
pub mod modals;
pub mod pieces;
pub mod repertoire_view;
pub mod review_panel;
pub mod theme;

use eframe::egui;

pub fn run_app() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TotoFish")
            .with_inner_size([1360.0, 840.0])
            .with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "TotoFish",
        options,
        Box::new(|cc| Ok(Box::new(app::TotoFishApp::new(cc)))),
    )
}
