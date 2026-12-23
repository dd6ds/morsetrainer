//! MorseTrainer: Offline-Koch-Trainer nach dem Vorbild von cw.openshack.com/de/morsetrainer.
//! Läuft vollständig lokal, ohne Internetverbindung.

mod app;
mod audio;
mod keyer;
mod morse;
mod progress;
mod session;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1020.0, 700.0])
            .with_min_inner_size([720.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "MorseTrainer",
        options,
        Box::new(|cc| Ok(Box::new(app::MorseApp::new(cc)))),
    )
}
