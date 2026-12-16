mod audio;
mod config;
mod dsp;
mod midi;
mod ui;

use eframe::egui;
use std::path::PathBuf;
use ui::{LaunchOptions, VoxMidiApp};

fn parse_launch_options() -> LaunchOptions {
    let mut opts = LaunchOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--screenshot" => {
                if let Some(p) = args.next() {
                    opts.screenshot_path = Some(PathBuf::from(p));
                }
            }
            "--demo" => {
                opts.demo_mode = true;
            }
            _ => {}
        }
    }
    opts
}

fn main() -> eframe::Result<()> {
    let launch_opts = parse_launch_options();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("VoxMIDI MK II — Voice to MIDI Hardware Controller")
            .with_inner_size([1060.0, 642.0])
            .with_min_inner_size([960.0, 610.0]),
        ..Default::default()
    };

    eframe::run_native(
        "VoxMIDI",
        options,
        Box::new(move |cc| Ok(Box::new(VoxMidiApp::new(cc, launch_opts)))),
    )
}
