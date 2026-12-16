mod audio;
mod config;
mod dsp;
mod midi;
mod ui;

use eframe::egui;
use std::path::PathBuf;
use ui::{HumdeckApp, LaunchOptions};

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
            .with_title("Humdeck — Voice to MIDI Studio")
            .with_inner_size([1060.0, 642.0])
            .with_min_inner_size([960.0, 610.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Humdeck",
        options,
        Box::new(move |cc| Ok(Box::new(HumdeckApp::new(cc, launch_opts)))),
    )
}
