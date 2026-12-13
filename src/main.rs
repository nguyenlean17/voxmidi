mod audio;
mod config;
mod dsp;
mod midi;
mod ui;

use eframe::egui;
use ui::VoxMidiApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("VoxMIDI — Voice-to-MIDI Studio Controller")
            .with_inner_size([1240.0, 780.0])
            .with_min_inner_size([980.0, 640.0]),
        ..Default::default()
    };

    eframe::run_native(
        "VoxMIDI",
        options,
        Box::new(|cc| Ok(Box::new(VoxMidiApp::new(cc)))),
    )
}
