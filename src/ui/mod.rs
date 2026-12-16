pub mod theme;

use eframe::egui;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::audio::{AudioManager, PitchRibbonPoint, UiTelemetry, WorkerCommand};
use crate::config::{AppConfig, InputChannelMode, PlayPreset};
use crate::dsp::arp::{ArpMode, ArpRate};
use crate::dsp::beatbox::{default_drum_pads, NUM_PADS};
use crate::dsp::state_machine::{PitchBendMode, TriggerMode};
use crate::dsp::theory::{
    build_scale_mask, hz_to_midi, midi_to_note_name, ChordMode, Key, ScaleKind, NOTE_NAMES,
};
use theme::{
    draw_speaker_grille, hardware_key, oled_frame, rotary_encoder, setup_te_theme, CHASSIS,
    GRAPHITE, INK, INK_MUTED, KEY_DARK, KEY_EDGE, KEY_TOP, LINE, OCHRE, OLED_DIM, OLED_FG,
    OLED_GRID, SIGNAL_ORANGE, STEEL_BLUE, WELL,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckMode {
    Perform,
    Track,
    Drums,
    Io,
}

impl DeckMode {
    const ALL: [(DeckMode, &'static str); 4] = [
        (DeckMode::Perform, "PERFORM"),
        (DeckMode::Track, "TRACK"),
        (DeckMode::Drums, "DRUMS"),
        (DeckMode::Io, "I/O"),
    ];
}

#[derive(Debug, Clone, Default)]
pub struct LaunchOptions {
    pub screenshot_path: Option<PathBuf>,
    pub demo_mode: bool,
}

pub struct VoxMidiApp {
    audio: AudioManager,
    cfg: AppConfig,
    mode: DeckMode,
    active_preset: Option<PlayPreset>,
    save_toast: Option<(String, Instant)>,
    launch_opts: LaunchOptions,
    frame_count: u32,
    screenshot_requested: bool,
    screenshot_saved: bool,
}

impl VoxMidiApp {
    pub fn new(cc: &eframe::CreationContext<'_>, launch_opts: LaunchOptions) -> Self {
        setup_te_theme(&cc.egui_ctx);

        let mut cfg = AppConfig::load();
        if launch_opts.demo_mode {
            cfg.apply_preset(PlayPreset::LushChords);
            cfg.key = Key::C;
            cfg.scale = ScaleKind::PentatonicMinor;
            cfg.scale_mask = build_scale_mask(cfg.key, cfg.scale);
            cfg.open_db = -42.0;
            cfg.input_gain_db = 8.0;
            cfg.monitor_volume = 0.68;
            cfg.arp_mode = ArpMode::UpDown;
        }
        let audio = AudioManager::start(cfg.clone());

        Self {
            audio,
            cfg,
            mode: DeckMode::Perform,
            active_preset: Some(if launch_opts.demo_mode {
                PlayPreset::LushChords
            } else {
                PlayPreset::EasyMelody
            }),
            save_toast: None,
            launch_opts,
            frame_count: 0,
            screenshot_requested: false,
            screenshot_saved: false,
        }
    }

    fn sync_config_to_worker(&self) {
        if let Ok(mut shared) = self.audio.config_shared.lock() {
            let prev_pads = shared.drum_pads.clone();
            *shared = self.cfg.clone();
            for i in 0..NUM_PADS {
                if prev_pads[i].calibrated && !self.cfg.drum_pads[i].calibrated {
                    shared.drum_pads[i].centroid = prev_pads[i].centroid;
                    shared.drum_pads[i].calibrated = true;
                }
            }
        }
    }

    fn pull_calibrated_pads_from_worker(&mut self) {
        if let Ok(shared) = self.audio.config_shared.lock() {
            for i in 0..NUM_PADS {
                if shared.drum_pads[i].calibrated {
                    self.cfg.drum_pads[i].centroid = shared.drum_pads[i].centroid;
                    self.cfg.drum_pads[i].calibrated = true;
                }
            }
        }
    }

    fn apply_demo_telemetry(tel: &mut UiTelemetry) {
        tel.rms_db = -21.0;
        tel.gate_open = true;
        tel.pitch_hz = Some(311.13); // D#4
        tel.raw_midi = Some(63.04);
        tel.confidence = 0.96;
        tel.active_root = Some(63);
        tel.active_notes = vec![63, 67, 70]; // D#4 G4 A#4
        tel.vowel_x = 0.72;
        tel.vowel_y = 0.48;
        tel.vowel_cc = 91;
        tel.vowel_label = "EH";
        tel.active_input_device = Some("Focusrite Scarlett 2i2".to_string());
        tel.active_midi_port = Some("VoxMIDI (FL Studio)".to_string());
        tel.has_virtual_midi_port = true;
        tel.audio_status = "LIVE @ 48000 HZ".to_string();
        tel.midi_status = "MIDI -> VOXMIDI".to_string();

        // Populate rich dual-trace pitch ribbon (C4 -> D#4 -> F4 -> D#4)
        let mut ribbon = VecDeque::with_capacity(180);
        for i in 0..180 {
            let t = i as f32 / 180.0;
            let (q, base) = if t < 0.25 {
                (60u8, 60.0_f32)
            } else if t < 0.52 {
                (63u8, 63.0_f32)
            } else if t < 0.76 {
                (65u8, 65.0_f32)
            } else {
                (63u8, 63.0_f32)
            };
            let vib = (i as f32 * 0.28).sin() * 1.15;
            ribbon.push_back(PitchRibbonPoint {
                raw_midi: Some(base + vib),
                quantized_midi: Some(q),
                gate_open: true,
            });
        }
        tel.ribbon = ribbon;
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("VOXMIDI")
                            .size(21.0)
                            .strong()
                            .color(INK),
                    );
                    ui.label(
                        egui::RichText::new("MK II")
                            .monospace()
                            .size(10.5)
                            .strong()
                            .color(SIGNAL_ORANGE),
                    );
                });
            });

            ui.add_space(6.0);
            draw_speaker_grille(ui);
            ui.add_space(12.0);

            // 4 Hardware Mode Keys
            for (m, lbl) in DeckMode::ALL {
                let active = self.mode == m;
                if hardware_key(ui, lbl, active, false, true, 84.0, 28.0).clicked() {
                    self.mode = m;
                }
                ui.add_space(2.0);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if hardware_key(ui, "PANIC", false, true, false, 70.0, 28.0)
                    .on_hover_text("Send All Notes Off (Ch 1-16)")
                    .clicked()
                {
                    self.audio.send_command(WorkerCommand::Panic);
                }
                ui.add_space(4.0);
                if hardware_key(
                    ui,
                    "MONITOR",
                    self.cfg.monitor_enabled,
                    false,
                    true,
                    84.0,
                    28.0,
                )
                .on_hover_text("Toggle built-in preview synth")
                .clicked()
                {
                    self.cfg.monitor_enabled = !self.cfg.monitor_enabled;
                }
            });
        });
    }

    fn render_oled_screen(&self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        oled_frame().show(ui, |ui| {
            ui.set_min_height(198.0);
            ui.set_max_height(198.0);

            match self.mode {
                DeckMode::Perform => self.draw_oled_perform(ui, tel),
                DeckMode::Track => self.draw_oled_track(ui, tel),
                DeckMode::Drums => self.draw_oled_drums(ui, tel),
                DeckMode::Io => self.draw_oled_io(ui, tel),
            }
        });
    }

    fn draw_oled_perform(&self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        ui.horizontal(|ui| {
            // Left Readout Column inside OLED
            ui.vertical(|ui| {
                ui.set_width(188.0);
                let style_lbl = self
                    .active_preset
                    .map(|p| p.name().to_uppercase())
                    .unwrap_or_else(|| "CUSTOM".to_string());
                ui.label(
                    egui::RichText::new(format!("PERFORM // {style_lbl}"))
                        .monospace()
                        .size(10.0)
                        .color(OLED_DIM),
                );
                ui.add_space(6.0);

                let root_txt = tel
                    .active_root
                    .map(midi_to_note_name)
                    .unwrap_or_else(|| "--".to_string());
                let note_col = if tel.active_root.is_some() {
                    SIGNAL_ORANGE
                } else {
                    OLED_DIM
                };
                ui.label(
                    egui::RichText::new(root_txt)
                        .size(48.0)
                        .strong()
                        .color(note_col),
                );

                let chord_txt = if tel.active_notes.len() > 1 {
                    tel.active_notes
                        .iter()
                        .map(|&n| midi_to_note_name(n))
                        .collect::<Vec<_>>()
                        .join("  ")
                } else if let Some(hz) = tel.pitch_hz.filter(|_| tel.gate_open) {
                    format!("{hz:.1} HZ")
                } else {
                    "HUM OR SING".to_string()
                };
                ui.label(
                    egui::RichText::new(chord_txt)
                        .monospace()
                        .size(12.0)
                        .color(OLED_FG),
                );

                ui.add_space(10.0);
                // 16-segment horizontal LED input meter inside OLED
                let (m_rect, _) =
                    ui.allocate_exact_size(egui::vec2(176.0, 14.0), egui::Sense::hover());
                let mp = ui.painter_at(m_rect);
                let norm_db = ((tel.rms_db + 70.0) / 70.0).clamp(0.0, 1.0);
                let segs = 16usize;
                let seg_w = (m_rect.width() - (segs as f32 - 1.0) * 2.0) / segs as f32;
                for s in 0..segs {
                    let frac = (s as f32 + 0.5) / segs as f32;
                    let sx = m_rect.left() + s as f32 * (seg_w + 2.0);
                    let r = egui::Rect::from_min_size(
                        egui::pos2(sx, m_rect.top()),
                        egui::vec2(seg_w, m_rect.height()),
                    );
                    let lit = frac <= norm_db;
                    let col = if lit {
                        if s >= 13 {
                            SIGNAL_ORANGE
                        } else {
                            OLED_FG
                        }
                    } else {
                        OLED_GRID
                    };
                    mp.rect_filled(r, egui::CornerRadius::same(1), col);
                }
                // Gate marker tick
                let gate_x = m_rect.left()
                    + ((self.cfg.open_db + 70.0) / 70.0).clamp(0.0, 1.0) * m_rect.width();
                mp.line_segment(
                    [
                        egui::pos2(gate_x, m_rect.top() - 2.0),
                        egui::pos2(gate_x, m_rect.bottom() + 2.0),
                    ],
                    egui::Stroke::new(2.0_f32, SIGNAL_ORANGE),
                );

                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "IN {:.0} DB  |  CONF {:.0}%",
                        tel.rms_db.max(-70.0),
                        tel.confidence * 100.0
                    ))
                    .monospace()
                    .size(10.0)
                    .color(OLED_DIM),
                );
            });

            ui.add_space(10.0);

            // Center Pitch Oscilloscope
            let scope_w = (ui.available_width() - 210.0).max(240.0);
            let (s_rect, _) =
                ui.allocate_exact_size(egui::vec2(scope_w, 186.0), egui::Sense::hover());
            self.paint_pitch_scope(ui.painter_at(s_rect), s_rect, tel);

            ui.add_space(10.0);

            // Right Encoder Telemetry Bars inside OLED (mirrors the 4 knobs below)
            ui.vertical(|ui| {
                ui.set_width(188.0);
                ui.label(
                    egui::RichText::new("ENCODER PARAMETERS")
                        .monospace()
                        .size(10.0)
                        .color(OLED_DIM),
                );
                ui.add_space(8.0);
                self.paint_oled_param_bar(
                    ui,
                    "GAIN",
                    &format!("+{:.1} DB", self.cfg.input_gain_db),
                    self.cfg.input_gain_db / 24.0,
                    GRAPHITE,
                );
                self.paint_oled_param_bar(
                    ui,
                    "GATE",
                    &format!("{:.0} DB", self.cfg.open_db),
                    (self.cfg.open_db + 65.0) / 50.0,
                    OCHRE,
                );
                self.paint_oled_param_bar(
                    ui,
                    "ARP BPM",
                    &format!("{:.0}", self.cfg.arp_bpm),
                    (self.cfg.arp_bpm - 60.0) / 130.0,
                    STEEL_BLUE,
                );
                self.paint_oled_param_bar(
                    ui,
                    "MONITOR",
                    &format!("{:.0}%", self.cfg.monitor_volume * 100.0),
                    self.cfg.monitor_volume,
                    SIGNAL_ORANGE,
                );
            });
        });
    }

    fn paint_oled_param_bar(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        val: &str,
        norm: f32,
        accent: egui::Color32,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("{name:<8}"))
                    .monospace()
                    .size(10.5)
                    .color(OLED_DIM),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(val)
                        .monospace()
                        .size(10.5)
                        .strong()
                        .color(OLED_FG),
                );
            });
        });
        let (r, _) = ui.allocate_exact_size(egui::vec2(184.0, 6.0), egui::Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, egui::CornerRadius::same(1), OLED_GRID);
        let fw = r.width() * norm.clamp(0.0, 1.0);
        p.rect_filled(
            egui::Rect::from_min_size(r.min, egui::vec2(fw, r.height())),
            egui::CornerRadius::same(1),
            accent,
        );
        ui.add_space(7.0);
    }

    fn paint_pitch_scope(&self, p: egui::Painter, rect: egui::Rect, tel: &UiTelemetry) {
        p.rect_filled(
            rect,
            egui::CornerRadius::same(4),
            egui::Color32::from_rgb(12, 13, 15),
        );
        p.rect_stroke(
            rect,
            egui::CornerRadius::same(4),
            egui::Stroke::new(1.0_f32, OLED_GRID),
            egui::StrokeKind::Inside,
        );

        let min_m = self.cfg.min_note as f32;
        let max_m = (self.cfg.max_note as f32).max(min_m + 12.0);
        let map_y = |m: f32| -> f32 {
            let norm = ((m - min_m) / (max_m - min_m)).clamp(0.0, 1.0);
            rect.bottom() - norm * (rect.height() - 16.0) - 8.0
        };

        for oct_note in [48u8, 60, 72, 84] {
            if (oct_note as f32) >= min_m + 3.0 && (oct_note as f32) <= max_m - 3.0 {
                let y = map_y(oct_note as f32);
                p.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    egui::Stroke::new(1.0_f32, OLED_GRID),
                );
                p.text(
                    egui::pos2(rect.left() + 6.0, y - 2.0),
                    egui::Align2::LEFT_BOTTOM,
                    midi_to_note_name(oct_note),
                    egui::FontId::monospace(9.5),
                    OLED_DIM,
                );
            }
        }

        let len = tel.ribbon.len().max(1);
        let dx = rect.width() / 180.0;
        let offset_x = rect.right() - (len as f32) * dx;
        let mut prev_raw: Option<egui::Pos2> = None;
        let mut prev_quant: Option<egui::Pos2> = None;

        for (i, pt) in tel.ribbon.iter().enumerate() {
            let x = offset_x + i as f32 * dx;
            if pt.gate_open {
                if let Some(q) = pt.quantized_midi {
                    let cur_q = egui::pos2(x, map_y(q as f32));
                    if let Some(pq) = prev_quant {
                        p.line_segment([pq, cur_q], egui::Stroke::new(2.8_f32, SIGNAL_ORANGE));
                    }
                    prev_quant = Some(cur_q);
                } else {
                    prev_quant = None;
                }

                if let Some(rm) = pt.raw_midi {
                    let cur_r = egui::pos2(x, map_y(rm));
                    if let Some(pr) = prev_raw {
                        if (pr.y - cur_r.y).abs() < 42.0 {
                            p.line_segment(
                                [pr, cur_r],
                                egui::Stroke::new(1.3_f32, OLED_FG.gamma_multiply(0.65)),
                            );
                        }
                    }
                    prev_raw = Some(cur_r);
                } else {
                    prev_raw = None;
                }
            } else {
                prev_raw = None;
                prev_quant = None;
            }
        }

        p.text(
            egui::pos2(rect.right() - 8.0, rect.top() + 8.0),
            egui::Align2::RIGHT_TOP,
            "RAW  /  MIDI STEP",
            egui::FontId::monospace(9.5),
            OLED_DIM,
        );
    }

    fn draw_oled_track(&self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        ui.horizontal(|ui| {
            let scope_w = (ui.available_width() - 290.0).max(300.0);
            ui.vertical(|ui| {
                ui.set_width(scope_w);
                ui.label(
                    egui::RichText::new("TRACK // PITCH & GATE RESPONSE")
                        .monospace()
                        .size(10.0)
                        .color(OLED_DIM),
                );
                ui.add_space(4.0);
                let (s_rect, _) =
                    ui.allocate_exact_size(egui::vec2(scope_w, 168.0), egui::Sense::hover());
                self.paint_pitch_scope(ui.painter_at(s_rect), s_rect, tel);
            });

            ui.add_space(12.0);

            // 2D Vowel Formant Vectorscope
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "FORMANT VECTORSCOPE // {} (CC {} = {})",
                        tel.vowel_label, self.cfg.vowel_cc_num, tel.vowel_cc
                    ))
                    .monospace()
                    .size(10.0)
                    .color(OLED_FG),
                );
                ui.add_space(4.0);
                let (v_rect, _) =
                    ui.allocate_exact_size(egui::vec2(266.0, 168.0), egui::Sense::hover());
                let p = ui.painter_at(v_rect);
                p.rect_filled(
                    v_rect,
                    egui::CornerRadius::same(4),
                    egui::Color32::from_rgb(12, 13, 15),
                );
                p.rect_stroke(
                    v_rect,
                    egui::CornerRadius::same(4),
                    egui::Stroke::new(1.0_f32, OLED_GRID),
                    egui::StrokeKind::Inside,
                );
                // Crosshairs
                p.line_segment(
                    [
                        egui::pos2(v_rect.center().x, v_rect.top()),
                        egui::pos2(v_rect.center().x, v_rect.bottom()),
                    ],
                    egui::Stroke::new(1.0_f32, OLED_GRID),
                );
                p.line_segment(
                    [
                        egui::pos2(v_rect.left(), v_rect.center().y),
                        egui::pos2(v_rect.right(), v_rect.center().y),
                    ],
                    egui::Stroke::new(1.0_f32, OLED_GRID),
                );

                for (lbl, lx, ly) in [
                    ("OO", 0.14, 0.20),
                    ("OH", 0.30, 0.62),
                    ("AH", 0.50, 0.84),
                    ("EH", 0.72, 0.52),
                    ("EE", 0.88, 0.20),
                ] {
                    let pos = egui::pos2(
                        v_rect.left() + lx * v_rect.width(),
                        v_rect.bottom() - ly * v_rect.height(),
                    );
                    p.text(
                        pos,
                        egui::Align2::CENTER_CENTER,
                        lbl,
                        egui::FontId::monospace(10.0),
                        OLED_DIM,
                    );
                }

                let dot = egui::pos2(
                    v_rect.left() + tel.vowel_x.clamp(0.05, 0.95) * v_rect.width(),
                    v_rect.bottom() - tel.vowel_y.clamp(0.08, 0.92) * v_rect.height(),
                );
                let ret_col = if tel.gate_open { STEEL_BLUE } else { OLED_DIM };
                p.circle_stroke(dot, 11.0, egui::Stroke::new(1.4_f32, ret_col));
                p.circle_filled(dot, 4.5, ret_col);
            });
        });
    }

    fn draw_oled_drums(&self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        ui.horizontal(|ui| {
            let status = if let Some((t_pad, count)) = tel.training_status {
                format!(
                    "CALIBRATING '{}' — HIT INTO MIC ({}/5)",
                    self.cfg.drum_pads[t_pad].name.to_uppercase(),
                    count
                )
            } else if self.cfg.beatbox_enabled {
                format!("BEATBOX ARMED // MIDI CH {}", self.cfg.drum_channel + 1)
            } else {
                "BEATBOX STANDBY (ENABLE TRIGGERS OR CLICK BEATBOX PRESET)".to_string()
            };
            let col = if tel.training_status.is_some() || self.cfg.beatbox_enabled {
                SIGNAL_ORANGE
            } else {
                OLED_DIM
            };
            ui.label(
                egui::RichText::new(status)
                    .monospace()
                    .size(11.0)
                    .strong()
                    .color(col),
            );
        });
        ui.add_space(10.0);

        let now = Instant::now();
        ui.columns(NUM_PADS, |cols| {
            for idx in 0..NUM_PADS {
                let ui = &mut cols[idx];
                let flashing = tel.pad_flash_until[idx].map(|t| now < t).unwrap_or(false);
                let is_train = tel.training_status.map(|(p, _)| p == idx).unwrap_or(false);

                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 148.0),
                    egui::Sense::hover(),
                );
                let p = ui.painter_at(rect);
                let bg = if flashing {
                    SIGNAL_ORANGE.gamma_multiply(0.28)
                } else {
                    egui::Color32::from_rgb(12, 13, 15)
                };
                let border = if flashing {
                    SIGNAL_ORANGE
                } else if is_train {
                    STEEL_BLUE
                } else {
                    OLED_GRID
                };
                p.rect_filled(rect, egui::CornerRadius::same(4), bg);
                p.rect_stroke(
                    rect,
                    egui::CornerRadius::same(4),
                    egui::Stroke::new(if flashing { 2.0_f32 } else { 1.0_f32 }, border),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    egui::pos2(rect.center().x, rect.top() + 34.0),
                    egui::Align2::CENTER_CENTER,
                    self.cfg.drum_pads[idx].name.to_uppercase(),
                    egui::FontId::proportional(20.0),
                    if flashing { SIGNAL_ORANGE } else { OLED_FG },
                );
                p.text(
                    egui::pos2(rect.center().x, rect.center().y + 6.0),
                    egui::Align2::CENTER_CENTER,
                    format!(
                        "MIDI {} ({})",
                        self.cfg.drum_pads[idx].midi_note,
                        midi_to_note_name(self.cfg.drum_pads[idx].midi_note)
                    ),
                    egui::FontId::monospace(11.5),
                    OLED_DIM,
                );
                let cal_txt = if self.cfg.drum_pads[idx].calibrated {
                    "CUSTOM CAL"
                } else {
                    "FACTORY"
                };
                p.text(
                    egui::pos2(rect.center().x, rect.bottom() - 22.0),
                    egui::Align2::CENTER_CENTER,
                    cal_txt,
                    egui::FontId::monospace(10.0),
                    if self.cfg.drum_pads[idx].calibrated {
                        STEEL_BLUE
                    } else {
                        OLED_DIM
                    },
                );
            }
        });
    }

    fn draw_oled_io(&self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(360.0);
                ui.label(
                    egui::RichText::new("HARDWARE I/O TELEMETRY")
                        .monospace()
                        .size(10.5)
                        .color(OLED_DIM),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(format!("AUDIO  : {}", tel.audio_status))
                        .monospace()
                        .size(11.5)
                        .color(OLED_FG),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!("MIDI   : {}", tel.midi_status))
                        .monospace()
                        .size(11.5)
                        .color(if tel.active_midi_port.is_some() {
                            SIGNAL_ORANGE
                        } else {
                            OLED_DIM
                        }),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!(
                        "LOOP   : {}",
                        if tel.has_virtual_midi_port {
                            "VIRTUAL PORT DETECTED"
                        } else {
                            "NO VIRTUAL PORT (USE LOOPMIDI)"
                        }
                    ))
                    .monospace()
                    .size(11.5)
                    .color(if tel.has_virtual_midi_port {
                        STEEL_BLUE
                    } else {
                        OCHRE
                    }),
                );
            });

            ui.add_space(16.0);

            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("MIDI STREAM MONITOR")
                        .monospace()
                        .size(10.5)
                        .color(OLED_DIM),
                );
                ui.add_space(6.0);
                if tel.midi_log.is_empty() {
                    ui.label(
                        egui::RichText::new("Waiting for vocal or trigger activity...")
                            .monospace()
                            .size(11.0)
                            .color(OLED_DIM),
                    );
                } else {
                    for line in tel.midi_log.iter().rev().take(7).rev() {
                        ui.label(
                            egui::RichText::new(line)
                                .monospace()
                                .size(11.0)
                                .color(OLED_FG),
                        );
                    }
                }
            });
        });
    }

    fn render_middle_deck(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        let total_w = ui.available_width();
        let right_w = 392.0_f32;
        let gap = 10.0_f32;
        let left_w = (total_w - right_w - gap).max(460.0);

        ui.horizontal(|ui| {
            // Left: Play Style Selector Keys + Center Voice (explicitly bounded vertical column)
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, 126.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::Frame::NONE
                        .fill(WELL)
                        .stroke(egui::Stroke::new(1.0_f32, LINE))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(left_w - 22.0);
                            ui.set_min_height(104.0);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("PLAY STYLE PRESETS")
                                            .size(10.5)
                                            .strong()
                                            .color(INK_MUTED),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if self.cfg.comfort_offset_semitones.abs() > 0.05 {
                                                if hardware_key(
                                                    ui, "RST", false, false, false, 36.0, 22.0,
                                                )
                                                .clicked()
                                                {
                                                    self.cfg.comfort_offset_semitones = 0.0;
                                                }
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "{:+.1} ST",
                                                        self.cfg.comfort_offset_semitones
                                                    ))
                                                    .monospace()
                                                    .size(10.5)
                                                    .strong()
                                                    .color(SIGNAL_ORANGE),
                                                );
                                            }
                                            let can_center =
                                                tel.gate_open && tel.pitch_hz.is_some();
                                            ui.add_enabled_ui(can_center, |ui| {
                                                if hardware_key(
                                                    ui,
                                                    "CENTER VOICE",
                                                    self.cfg.comfort_offset_semitones.abs() > 0.05,
                                                    false,
                                                    true,
                                                    108.0,
                                                    22.0,
                                                )
                                                .on_hover_text(
                                                    "Hum comfortably and click to snap your voice to the Key root",
                                                )
                                                .clicked()
                                                {
                                                    if let Some(hz) = tel.pitch_hz {
                                                        let sung_midi = hz_to_midi(hz)
                                                            + (self.cfg.octave_shift as f32) * 12.0;
                                                        let sung_pc = sung_midi.rem_euclid(12.0);
                                                        let key_pc = self.cfg.key.semitone() as f32;
                                                        let mut delta = key_pc - sung_pc;
                                                        if delta > 6.0 {
                                                            delta -= 12.0;
                                                        } else if delta < -6.0 {
                                                            delta += 12.0;
                                                        }
                                                        self.cfg.comfort_offset_semitones =
                                                            delta.clamp(-6.0, 6.0);
                                                    }
                                                }
                                            });
                                        },
                                    );
                                });
                                ui.add_space(12.0);

                                ui.horizontal(|ui| {
                                    let inner_w = left_w - 26.0;
                                    let btn_gap = 6.0_f32;
                                    let btn_w = ((inner_w - btn_gap * 4.0) / 5.0).max(76.0);
                                    for (idx, preset) in PlayPreset::ALL.iter().enumerate() {
                                        let active = self.active_preset == Some(*preset);
                                        let short = match preset {
                                            PlayPreset::EasyMelody => "EASY MELODY",
                                            PlayPreset::LushChords => "LUSH CHORDS",
                                            PlayPreset::GrooveArp => "GROOVE ARP",
                                            PlayPreset::ExpressiveLead => "LEAD",
                                            PlayPreset::BeatboxDrums => "BEATBOX",
                                        };
                                        if hardware_key(ui, short, active, false, true, btn_w, 48.0)
                                            .on_hover_text(preset.hint())
                                            .clicked()
                                        {
                                            self.cfg.apply_preset(*preset);
                                            self.active_preset = Some(*preset);
                                            if *preset == PlayPreset::BeatboxDrums {
                                                self.mode = DeckMode::Drums;
                                            }
                                        }
                                        if idx < 4 {
                                            ui.add_space(btn_gap - 4.0);
                                        }
                                    }
                                });
                            });
                        });
                },
            );

            ui.add_space(gap - 4.0);

            // Right: 4 Physical OP-1 Rotary Encoders (explicitly bounded)
            ui.allocate_ui_with_layout(
                egui::vec2(right_w, 126.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::Frame::NONE
                        .fill(WELL)
                        .stroke(egui::Stroke::new(1.0_f32, LINE))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 9))
                        .show(ui, |ui| {
                            ui.set_width(right_w - 22.0);
                            ui.set_min_height(104.0);
                            ui.horizontal(|ui| match self.mode {
                                DeckMode::Perform => {
                                    let g_txt = format!("+{:.1} dB", self.cfg.input_gain_db);
                                    rotary_encoder(
                                        ui,
                                        "enc_gain",
                                        "MIC GAIN",
                                        &mut self.cfg.input_gain_db,
                                        0.0..=24.0,
                                        6.0,
                                        &g_txt,
                                        GRAPHITE,
                                    );
                                    let gate_txt = format!("{:.0} dB", self.cfg.open_db);
                                    rotary_encoder(
                                        ui,
                                        "enc_gate",
                                        "NOISE GATE",
                                        &mut self.cfg.open_db,
                                        -65.0..=-15.0,
                                        -42.0,
                                        &gate_txt,
                                        OCHRE,
                                    );
                                    let bpm_txt = format!("{:.0} BPM", self.cfg.arp_bpm);
                                    rotary_encoder(
                                        ui,
                                        "enc_bpm",
                                        "ARP BPM",
                                        &mut self.cfg.arp_bpm,
                                        60.0..=190.0,
                                        124.0,
                                        &bpm_txt,
                                        STEEL_BLUE,
                                    );
                                    let mon_txt = format!("{:.0}%", self.cfg.monitor_volume * 100.0);
                                    rotary_encoder(
                                        ui,
                                        "enc_mon",
                                        "MONITOR",
                                        &mut self.cfg.monitor_volume,
                                        0.0..=1.0,
                                        0.48,
                                        &mon_txt,
                                        SIGNAL_ORANGE,
                                    );
                                }
                                DeckMode::Track => {
                                    let gate_txt = format!("{:.0} dB", self.cfg.open_db);
                                    rotary_encoder(
                                        ui,
                                        "enc_t_gate",
                                        "NOISE GATE",
                                        &mut self.cfg.open_db,
                                        -65.0..=-15.0,
                                        -42.0,
                                        &gate_txt,
                                        SIGNAL_ORANGE,
                                    );
                                    let scoop_txt = format!("{:.0} ms", self.cfg.scoop_filter_ms);
                                    rotary_encoder(
                                        ui,
                                        "enc_t_scoop",
                                        "SCOOP",
                                        &mut self.cfg.scoop_filter_ms,
                                        0.0..=75.0,
                                        34.0,
                                        &scoop_txt,
                                        STEEL_BLUE,
                                    );
                                    let lock_txt = format!("{:.2} st", self.cfg.note_lock_semitones);
                                    rotary_encoder(
                                        ui,
                                        "enc_t_lock",
                                        "NOTE LOCK",
                                        &mut self.cfg.note_lock_semitones,
                                        0.25..=1.10,
                                        0.72,
                                        &lock_txt,
                                        OCHRE,
                                    );
                                    let hold_txt = format!("{:.0} ms", self.cfg.hold_ms);
                                    rotary_encoder(
                                        ui,
                                        "enc_t_hold",
                                        "GATE HOLD",
                                        &mut self.cfg.hold_ms,
                                        20.0..=300.0,
                                        120.0,
                                        &hold_txt,
                                        GRAPHITE,
                                    );
                                }
                                DeckMode::Drums => {
                                    let sens_txt =
                                        format!("{:.0}%", self.cfg.beatbox_sensitivity * 100.0);
                                    rotary_encoder(
                                        ui,
                                        "enc_d_sens",
                                        "SENSITIVITY",
                                        &mut self.cfg.beatbox_sensitivity,
                                        0.1..=1.0,
                                        0.62,
                                        &sens_txt,
                                        SIGNAL_ORANGE,
                                    );
                                    let cd_txt = format!("{:.0} ms", self.cfg.beatbox_cooldown_ms);
                                    rotary_encoder(
                                        ui,
                                        "enc_d_cd",
                                        "COOLDOWN",
                                        &mut self.cfg.beatbox_cooldown_ms,
                                        50.0..=250.0,
                                        110.0,
                                        &cd_txt,
                                        OCHRE,
                                    );
                                    let g_txt = format!("+{:.1} dB", self.cfg.input_gain_db);
                                    rotary_encoder(
                                        ui,
                                        "enc_d_gain",
                                        "MIC GAIN",
                                        &mut self.cfg.input_gain_db,
                                        0.0..=24.0,
                                        6.0,
                                        &g_txt,
                                        STEEL_BLUE,
                                    );
                                    let mon_txt = format!("{:.0}%", self.cfg.monitor_volume * 100.0);
                                    rotary_encoder(
                                        ui,
                                        "enc_d_mon",
                                        "MONITOR",
                                        &mut self.cfg.monitor_volume,
                                        0.0..=1.0,
                                        0.48,
                                        &mon_txt,
                                        GRAPHITE,
                                    );
                                }
                                DeckMode::Io => {
                                    let g_txt = format!("+{:.1} dB", self.cfg.input_gain_db);
                                    rotary_encoder(
                                        ui,
                                        "enc_io_gain",
                                        "MIC GAIN",
                                        &mut self.cfg.input_gain_db,
                                        0.0..=24.0,
                                        6.0,
                                        &g_txt,
                                        GRAPHITE,
                                    );
                                    let gate_txt = format!("{:.0} dB", self.cfg.open_db);
                                    rotary_encoder(
                                        ui,
                                        "enc_io_gate",
                                        "NOISE GATE",
                                        &mut self.cfg.open_db,
                                        -65.0..=-15.0,
                                        -42.0,
                                        &gate_txt,
                                        OCHRE,
                                    );
                                    let sm_txt = format!("{:.0}%", self.cfg.vowel_smoothing * 100.0);
                                    rotary_encoder(
                                        ui,
                                        "enc_io_sm",
                                        "CC SMOOTH",
                                        &mut self.cfg.vowel_smoothing,
                                        0.0..=0.92,
                                        0.68,
                                        &sm_txt,
                                        STEEL_BLUE,
                                    );
                                    let mon_txt = format!("{:.0}%", self.cfg.monitor_volume * 100.0);
                                    rotary_encoder(
                                        ui,
                                        "enc_io_mon",
                                        "MONITOR",
                                        &mut self.cfg.monitor_volume,
                                        0.0..=1.0,
                                        0.48,
                                        &mon_txt,
                                        SIGNAL_ORANGE,
                                    );
                                }
                            });
                        });
                },
            );
        });
    }

    fn render_bottom_deck(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        egui::Frame::NONE
            .fill(WELL)
            .stroke(egui::Stroke::new(1.0_f32, LINE))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_height(180.0);
                ui.set_width(ui.available_width());

                match self.mode {
                    DeckMode::Perform => self.draw_bottom_perform(ui, tel),
                    DeckMode::Track => self.draw_bottom_track(ui),
                    DeckMode::Drums => self.draw_bottom_drums(ui, tel),
                    DeckMode::Io => self.draw_bottom_io(ui, tel),
                }
            });
    }

    fn draw_bottom_perform(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        let total_w = ui.available_width();
        let left_w = 376.0_f32;
        let gap = 14.0_f32;
        let right_w = (total_w - left_w - gap).max(380.0);

        ui.horizontal(|ui| {
            // Left: Scale / Chord / Arp Controls
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, 164.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("HARMONY & ARP")
                                .size(10.5)
                                .strong()
                                .color(INK_MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if hardware_key(
                                ui,
                                "MELODY",
                                self.cfg.melody_enabled,
                                false,
                                true,
                                78.0,
                                22.0,
                            )
                            .clicked()
                            {
                                self.cfg.melody_enabled = !self.cfg.melody_enabled;
                            }
                        });
                    });
                    ui.add_space(10.0);

                    egui::Grid::new("perform_grid")
                        .num_columns(2)
                        .spacing([12.0, 10.0])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("KEY").size(10.5).color(INK_MUTED));
                                egui::ComboBox::from_id_salt("te_key")
                                    .width(56.0)
                                    .selected_text(self.cfg.key.name())
                                    .show_ui(ui, |ui| {
                                        for k in Key::ALL {
                                            if ui
                                                .selectable_value(&mut self.cfg.key, k, k.name())
                                                .clicked()
                                                && self.cfg.scale != ScaleKind::Custom
                                            {
                                                self.cfg.scale_mask =
                                                    build_scale_mask(self.cfg.key, self.cfg.scale);
                                            }
                                        }
                                    });
                            });
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("SCALE").size(10.5).color(INK_MUTED));
                                egui::ComboBox::from_id_salt("te_scale")
                                    .width(126.0)
                                    .selected_text(self.cfg.scale.name())
                                    .show_ui(ui, |ui| {
                                        for sc in ScaleKind::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut self.cfg.scale,
                                                    sc,
                                                    sc.name(),
                                                )
                                                .clicked()
                                                && sc != ScaleKind::Custom
                                            {
                                                self.cfg.scale_mask =
                                                    build_scale_mask(self.cfg.key, self.cfg.scale);
                                            }
                                        }
                                    });
                            });
                            ui.end_row();

                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("CHORD").size(10.5).color(INK_MUTED));
                                egui::ComboBox::from_id_salt("te_chord")
                                    .width(110.0)
                                    .selected_text(self.cfg.chord_mode.name())
                                    .show_ui(ui, |ui| {
                                        for cm in ChordMode::ALL {
                                            ui.selectable_value(
                                                &mut self.cfg.chord_mode,
                                                cm,
                                                cm.name(),
                                            );
                                        }
                                    });
                            });
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("OCT").size(10.5).color(INK_MUTED));
                                if hardware_key(ui, "-", false, false, false, 24.0, 22.0).clicked()
                                {
                                    self.cfg.octave_shift = (self.cfg.octave_shift - 1).max(-2);
                                }
                                ui.label(
                                    egui::RichText::new(format!("{:+}", self.cfg.octave_shift))
                                        .monospace()
                                        .strong(),
                                );
                                if hardware_key(ui, "+", false, false, false, 24.0, 22.0).clicked()
                                {
                                    self.cfg.octave_shift = (self.cfg.octave_shift + 1).min(2);
                                }
                                ui.label(egui::RichText::new("CH").size(10.5).color(INK_MUTED));
                                egui::ComboBox::from_id_salt("te_ch")
                                    .width(50.0)
                                    .selected_text(format!("{}", self.cfg.melody_channel + 1))
                                    .show_ui(ui, |ui| {
                                        for ch in 0..16u8 {
                                            ui.selectable_value(
                                                &mut self.cfg.melody_channel,
                                                ch,
                                                format!("Ch {}", ch + 1),
                                            );
                                        }
                                    });
                            });
                            ui.end_row();

                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("ARP").size(10.5).color(INK_MUTED));
                                egui::ComboBox::from_id_salt("te_arp_mode")
                                    .width(96.0)
                                    .selected_text(self.cfg.arp_mode.name())
                                    .show_ui(ui, |ui| {
                                        for am in ArpMode::ALL {
                                            ui.selectable_value(
                                                &mut self.cfg.arp_mode,
                                                am,
                                                am.name(),
                                            );
                                        }
                                    });
                            });
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("RATE").size(10.5).color(INK_MUTED));
                                egui::ComboBox::from_id_salt("te_arp_rate")
                                    .width(54.0)
                                    .selected_text(self.cfg.arp_rate.name())
                                    .show_ui(ui, |ui| {
                                        for ar in ArpRate::ALL {
                                            ui.selectable_value(
                                                &mut self.cfg.arp_rate,
                                                ar,
                                                ar.name(),
                                            );
                                        }
                                    });
                                ui.label(egui::RichText::new("GATE").size(10.5).color(INK_MUTED));
                                ui.add(
                                    egui::DragValue::new(&mut self.cfg.arp_gate)
                                        .range(0.25..=0.95)
                                        .speed(0.01)
                                        .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                                );
                            });
                            ui.end_row();
                        });
                },
            );

            ui.add_space(gap - 4.0);

            // Right: Iconic OP-1 12-Note Tactile Scale Keybed (bounded strictly to remaining width)
            ui.allocate_ui_with_layout(
                egui::vec2(right_w, 164.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.label(
                        egui::RichText::new("SCALE KEYBED (CLICK KEYS TO LOCK / UNLOCK)")
                            .size(10.5)
                            .strong()
                            .color(INK_MUTED),
                    );
                    ui.add_space(6.0);
                    self.draw_op1_keybed(ui, tel, right_w);
                },
            );
        });
    }

    fn draw_op1_keybed(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry, width: f32) {
        let height = 134.0_f32;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        let p = ui.painter_at(rect);

        // Keybed dark chassis tray
        p.rect_filled(rect, egui::CornerRadius::same(5), LINE);

        let white_pcs = [0usize, 2, 4, 5, 7, 9, 11];
        let black_specs: [(usize, f32); 5] =
            [(1, 0.72), (3, 1.78), (6, 3.72), (8, 4.75), (10, 5.78)];

        let gap = 4.0_f32;
        let kw = (rect.width() - gap * 8.0) / 7.0;

        // 1. White Keys
        for (idx, &pc) in white_pcs.iter().enumerate() {
            let x = rect.left() + gap + idx as f32 * (kw + gap);
            let krect = egui::Rect::from_min_max(
                egui::pos2(x, rect.top() + 4.0),
                egui::pos2(x + kw, rect.bottom() - 4.0),
            );
            let resp = ui.interact(
                krect,
                ui.make_persistent_id(format!("wk_{pc}")),
                egui::Sense::click(),
            );
            if resp.clicked() {
                self.cfg.scale_mask[pc] = !self.cfg.scale_mask[pc];
                self.cfg.scale = ScaleKind::Custom;
            }

            let in_scale = self.cfg.scale_mask[pc];
            let is_root = tel
                .active_root
                .map(|r| (r % 12) as usize == pc)
                .unwrap_or(false);
            let is_chord = tel.active_notes.iter().any(|&n| (n % 12) as usize == pc);

            let fill = if is_root {
                SIGNAL_ORANGE
            } else if is_chord {
                STEEL_BLUE
            } else if resp.hovered() {
                egui::Color32::WHITE
            } else {
                KEY_TOP
            };
            let text_col = if is_root || is_chord { KEY_TOP } else { INK };

            p.rect_filled(krect, egui::CornerRadius::same(4), fill);
            p.rect_stroke(
                krect,
                egui::CornerRadius::same(4),
                egui::Stroke::new(1.0_f32, KEY_EDGE),
                egui::StrokeKind::Inside,
            );

            // Scale lock LED dot near bottom of white key
            let led_col = if is_root || is_chord {
                KEY_TOP
            } else if in_scale {
                SIGNAL_ORANGE
            } else {
                KEY_EDGE
            };
            p.circle_filled(
                egui::pos2(krect.center().x, krect.bottom() - 24.0),
                3.2,
                led_col,
            );
            p.text(
                egui::pos2(krect.center().x, krect.bottom() - 10.0),
                egui::Align2::CENTER_CENTER,
                NOTE_NAMES[pc],
                egui::FontId::proportional(11.0),
                text_col,
            );
        }

        // 2. Black Keys (drawn over top portion of white keys)
        let bw = kw * 0.62;
        let bh = (rect.height() - 8.0) * 0.56;
        for &(pc, slot) in &black_specs {
            let x = rect.left() + gap + slot * (kw + gap);
            let brect =
                egui::Rect::from_min_size(egui::pos2(x, rect.top() + 4.0), egui::vec2(bw, bh));
            let resp = ui.interact(
                brect,
                ui.make_persistent_id(format!("bk_{pc}")),
                egui::Sense::click(),
            );
            if resp.clicked() {
                self.cfg.scale_mask[pc] = !self.cfg.scale_mask[pc];
                self.cfg.scale = ScaleKind::Custom;
            }

            let in_scale = self.cfg.scale_mask[pc];
            let is_root = tel
                .active_root
                .map(|r| (r % 12) as usize == pc)
                .unwrap_or(false);
            let is_chord = tel.active_notes.iter().any(|&n| (n % 12) as usize == pc);

            let fill = if is_root {
                SIGNAL_ORANGE
            } else if is_chord {
                STEEL_BLUE
            } else if resp.hovered() {
                egui::Color32::from_rgb(52, 54, 60)
            } else {
                KEY_DARK
            };

            p.rect_filled(brect, egui::CornerRadius::same(4), fill);
            p.rect_stroke(
                brect,
                egui::CornerRadius::same(4),
                egui::Stroke::new(1.0_f32, INK),
                egui::StrokeKind::Inside,
            );

            let led_col = if is_root || is_chord {
                KEY_TOP
            } else if in_scale {
                SIGNAL_ORANGE
            } else {
                egui::Color32::from_rgb(72, 74, 80)
            };
            p.circle_filled(
                egui::pos2(brect.center().x, brect.bottom() - 20.0),
                2.8,
                led_col,
            );
            p.text(
                egui::pos2(brect.center().x, brect.bottom() - 9.0),
                egui::Align2::CENTER_CENTER,
                NOTE_NAMES[pc],
                egui::FontId::proportional(9.5),
                KEY_TOP,
            );
        }
    }

    fn draw_bottom_track(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new("TRIGGER, PITCH BEND & FORMANT ROUTING")
                .size(10.5)
                .strong()
                .color(INK_MUTED),
        );
        ui.add_space(10.0);

        egui::Grid::new("te_track_grid")
            .num_columns(3)
            .spacing([28.0, 12.0])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("TRIGGER").size(10.5).color(INK_MUTED));
                    if hardware_key(
                        ui,
                        "LEGATO",
                        self.cfg.trigger_mode == TriggerMode::Legato,
                        false,
                        true,
                        84.0,
                        24.0,
                    )
                    .clicked()
                    {
                        self.cfg.trigger_mode = TriggerMode::Legato;
                    }
                    if hardware_key(
                        ui,
                        "RETRIG",
                        self.cfg.trigger_mode == TriggerMode::Retrigger,
                        false,
                        true,
                        84.0,
                        24.0,
                    )
                    .clicked()
                    {
                        self.cfg.trigger_mode = TriggerMode::Retrigger;
                    }
                });

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("PITCH BEND")
                            .size(10.5)
                            .color(INK_MUTED),
                    );
                    egui::ComboBox::from_id_salt("te_bend_mode")
                        .width(96.0)
                        .selected_text(self.cfg.bend_mode.name())
                        .show_ui(ui, |ui| {
                            for bm in PitchBendMode::ALL {
                                ui.selectable_value(&mut self.cfg.bend_mode, bm, bm.name());
                            }
                        });
                    if hardware_key(
                        ui,
                        "±2",
                        self.cfg.bend_range_semitones == 2,
                        false,
                        false,
                        34.0,
                        24.0,
                    )
                    .clicked()
                    {
                        self.cfg.bend_range_semitones = 2;
                    }
                    if hardware_key(
                        ui,
                        "±12",
                        self.cfg.bend_range_semitones == 12,
                        false,
                        false,
                        38.0,
                        24.0,
                    )
                    .clicked()
                    {
                        self.cfg.bend_range_semitones = 12;
                    }
                });

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("DEADZONE").size(10.5).color(INK_MUTED));
                    ui.add(
                        egui::Slider::new(&mut self.cfg.bend_deadzone_cents, 0.0..=50.0)
                            .suffix(" ct"),
                    );
                });
                ui.end_row();

                ui.horizontal(|ui| {
                    let fixed_on = self.cfg.fixed_velocity.is_some();
                    if hardware_key(ui, "FIXED VEL", fixed_on, false, true, 92.0, 24.0).clicked() {
                        self.cfg.fixed_velocity = if fixed_on { None } else { Some(98) };
                    }
                    if let Some(ref mut vel) = self.cfg.fixed_velocity {
                        ui.add(egui::Slider::new(vel, 20..=127));
                    } else {
                        ui.label(
                            egui::RichText::new("Dynamic (64..127)")
                                .monospace()
                                .size(11.0)
                                .color(INK_MUTED),
                        );
                    }
                });

                ui.horizontal(|ui| {
                    if hardware_key(
                        ui,
                        "VOWEL CC",
                        self.cfg.vowel_cc_enabled,
                        false,
                        true,
                        92.0,
                        24.0,
                    )
                    .clicked()
                    {
                        self.cfg.vowel_cc_enabled = !self.cfg.vowel_cc_enabled;
                    }
                    egui::ComboBox::from_id_salt("te_vcc")
                        .width(114.0)
                        .selected_text(cc_label(self.cfg.vowel_cc_num))
                        .show_ui(ui, |ui| {
                            for cc in [74u8, 1, 11, 2, 71] {
                                ui.selectable_value(&mut self.cfg.vowel_cc_num, cc, cc_label(cc));
                            }
                        });
                });

                ui.horizontal(|ui| {
                    if hardware_key(
                        ui,
                        "BREATH CC",
                        self.cfg.env_cc_enabled,
                        false,
                        true,
                        96.0,
                        24.0,
                    )
                    .clicked()
                    {
                        self.cfg.env_cc_enabled = !self.cfg.env_cc_enabled;
                    }
                    egui::ComboBox::from_id_salt("te_ecc")
                        .width(114.0)
                        .selected_text(cc_label(self.cfg.env_cc_num))
                        .show_ui(ui, |ui| {
                            for cc in [11u8, 1, 2, 7] {
                                ui.selectable_value(&mut self.cfg.env_cc_num, cc, cc_label(cc));
                            }
                        });
                });
                ui.end_row();
            });
    }

    fn draw_bottom_drums(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        ui.horizontal(|ui| {
            if hardware_key(
                ui,
                "TRIGGERS",
                self.cfg.beatbox_enabled,
                false,
                true,
                96.0,
                24.0,
            )
            .clicked()
            {
                self.cfg.beatbox_enabled = !self.cfg.beatbox_enabled;
            }
            ui.add_space(6.0);
            if hardware_key(
                ui,
                "CH 10 (FPC)",
                self.cfg.drum_channel == 9,
                false,
                true,
                98.0,
                24.0,
            )
            .clicked()
            {
                self.cfg.drum_channel = 9;
            }
            if hardware_key(
                ui,
                "CH 1 (RACK)",
                self.cfg.drum_channel == 0,
                false,
                true,
                98.0,
                24.0,
            )
            .clicked()
            {
                self.cfg.drum_channel = 0;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if hardware_key(ui, "RESET CAL", false, false, false, 88.0, 24.0).clicked() {
                    let defaults = default_drum_pads();
                    for i in 0..NUM_PADS {
                        self.cfg.drum_pads[i].centroid = defaults[i].centroid;
                        self.cfg.drum_pads[i].calibrated = false;
                    }
                    if let Ok(mut shared) = self.audio.config_shared.lock() {
                        shared.drum_pads = self.cfg.drum_pads.clone();
                    }
                }
                if tel.training_status.is_some()
                    && hardware_key(ui, "CANCEL TRAIN", false, true, false, 108.0, 24.0).clicked()
                {
                    self.audio.send_command(WorkerCommand::CancelPadTraining);
                }
            });
        });

        ui.add_space(10.0);
        let now = Instant::now();
        ui.columns(NUM_PADS, |cols| {
            for idx in 0..NUM_PADS {
                let ui = &mut cols[idx];
                let flashing = tel.pad_flash_until[idx].map(|t| now < t).unwrap_or(false);
                let is_train = tel.training_status.map(|(p, _)| p == idx).unwrap_or(false);

                egui::Frame::NONE
                    .fill(if flashing {
                        SIGNAL_ORANGE.gamma_multiply(0.18)
                    } else {
                        KEY_TOP
                    })
                    .stroke(egui::Stroke::new(
                        if flashing || is_train {
                            1.8_f32
                        } else {
                            1.0_f32
                        },
                        if flashing {
                            SIGNAL_ORANGE
                        } else if is_train {
                            STEEL_BLUE
                        } else {
                            KEY_EDGE
                        },
                    ))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        let name = self.cfg.drum_pads[idx].name.to_uppercase();
                        if hardware_key(
                            ui,
                            &name,
                            flashing,
                            false,
                            true,
                            ui.available_width(),
                            44.0,
                        )
                        .on_hover_text("Click to audition pad")
                        .clicked()
                        {
                            self.audio.send_command(WorkerCommand::AuditionPad(idx));
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let note = self.cfg.drum_pads[idx].midi_note;
                            if hardware_key(ui, "-", false, false, false, 24.0, 22.0).clicked()
                                && note > 24
                            {
                                self.cfg.drum_pads[idx].midi_note -= 1;
                            }
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} ({})",
                                    note,
                                    midi_to_note_name(note)
                                ))
                                .monospace()
                                .size(11.0),
                            );
                            if hardware_key(ui, "+", false, false, false, 24.0, 22.0).clicked()
                                && note < 96
                            {
                                self.cfg.drum_pads[idx].midi_note += 1;
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let lbl = if is_train { "WAIT..." } else { "TRAIN 5X" };
                                    if hardware_key(
                                        ui,
                                        lbl,
                                        is_train || self.cfg.drum_pads[idx].calibrated,
                                        false,
                                        true,
                                        80.0,
                                        22.0,
                                    )
                                    .clicked()
                                    {
                                        self.audio
                                            .send_command(WorkerCommand::StartPadTraining(idx));
                                    }
                                },
                            );
                        });
                    });
            }
        });
    }

    fn draw_bottom_io(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                ui.label(
                    egui::RichText::new("DEVICE PATCHBAY")
                        .size(10.5)
                        .strong()
                        .color(INK_MUTED),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("MIC IN").size(10.5).color(INK_MUTED));
                    let cur_in = tel
                        .active_input_device
                        .clone()
                        .unwrap_or_else(|| "None".to_string());
                    egui::ComboBox::from_id_salt("te_mic")
                        .width(210.0)
                        .selected_text(truncate_str(&cur_in, 26))
                        .show_ui(ui, |ui| {
                            for dev in &tel.input_devices {
                                let sel = tel.active_input_device.as_deref() == Some(dev.as_str());
                                if ui.selectable_label(sel, dev).clicked() {
                                    self.cfg.selected_input_device = Some(dev.clone());
                                    self.audio.send_command(WorkerCommand::SelectInputDevice(
                                        dev.clone(),
                                    ));
                                }
                            }
                        });
                    egui::ComboBox::from_id_salt("te_chmode")
                        .width(72.0)
                        .selected_text(self.cfg.input_channel_mode.name())
                        .show_ui(ui, |ui| {
                            for m in InputChannelMode::ALL {
                                ui.selectable_value(&mut self.cfg.input_channel_mode, m, m.name());
                            }
                        });
                    if hardware_key(ui, "SCAN", false, false, false, 50.0, 22.0).clicked() {
                        self.audio
                            .send_command(WorkerCommand::RefreshAudioDevices);
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("MIDI OUT").size(10.5).color(INK_MUTED));
                    let cur_m = tel
                        .active_midi_port
                        .clone()
                        .unwrap_or_else(|| "Disconnected".to_string());
                    egui::ComboBox::from_id_salt("te_midi")
                        .width(210.0)
                        .selected_text(truncate_str(&cur_m, 26))
                        .show_ui(ui, |ui| {
                            for p in &tel.midi_ports {
                                let sel = tel.active_midi_port.as_deref() == Some(p.name.as_str());
                                let label = if p.is_wavetable {
                                    format!("{} (GM)", p.name)
                                } else {
                                    format!("* {}", p.name)
                                };
                                if ui.selectable_label(sel, label).clicked() {
                                    self.cfg.selected_midi_port = Some(p.name.clone());
                                    self.audio
                                        .send_command(WorkerCommand::SelectMidiPort(p.name.clone()));
                                }
                            }
                        });
                    if hardware_key(ui, "SCAN", false, false, false, 50.0, 22.0).clicked() {
                        self.audio.send_command(WorkerCommand::RefreshMidiPorts);
                    }
                });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if hardware_key(ui, "SAVE PRESET", false, false, true, 108.0, 26.0).clicked() {
                        match self.cfg.save() {
                            Ok(_) => {
                                self.save_toast = Some((
                                    "SAVED TO %APPDATA%\\VOXMIDI\\CONFIG.JSON".to_string(),
                                    Instant::now() + Duration::from_secs(3),
                                ));
                            }
                            Err(e) => {
                                self.save_toast = Some((
                                    format!("ERR: {e}"),
                                    Instant::now() + Duration::from_secs(4),
                                ));
                            }
                        }
                    }
                    if let Some((msg, until)) = &self.save_toast {
                        if Instant::now() < *until {
                            ui.label(
                                egui::RichText::new(msg)
                                    .monospace()
                                    .size(10.5)
                                    .color(SIGNAL_ORANGE),
                            );
                        }
                    }
                });
            });

            cols[1].vertical(|ui| {
                ui.label(
                    egui::RichText::new("FL STUDIO 2026 PATCH GUIDE")
                        .size(10.5)
                        .strong()
                        .color(INK_MUTED),
                );
                ui.add_space(8.0);
                for step in [
                    "1. Open loopMIDI and create a port named \"VoxMIDI\" (or Windows 11 MIDI Loopback).",
                    "2. Click SCAN next to MIDI OUT on the left and select \"VoxMIDI\".",
                    "3. In FL Studio: Options -> MIDI Settings (F10) -> Input -> enable \"VoxMIDI\".",
                    "4. Melody/Arp sends on Ch 1 (Channel Rack); Drums default to Ch 10 (FPC).",
                ] {
                    ui.label(egui::RichText::new(step).size(11.5).color(INK));
                    ui.add_space(3.0);
                }
            });
        });
    }
}

impl eframe::App for VoxMidiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.pull_calibrated_pads_from_worker();
        let mut tel = self.audio.telemetry.lock().unwrap().clone();
        if self.launch_opts.demo_mode {
            Self::apply_demo_telemetry(&mut tel);
        }

        // Check for requested screenshot event
        if let Some(ref out_path) = self.launch_opts.screenshot_path {
            let mut captured_img: Option<std::sync::Arc<egui::ColorImage>> = None;
            ctx.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Screenshot { image, .. } = ev {
                        captured_img = Some(image.clone());
                    }
                }
            });
            if let Some(img) = captured_img {
                if let Some(parent) = out_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                }
                let _ = image::save_buffer_with_format(
                    out_path,
                    img.as_raw(),
                    img.width() as u32,
                    img.height() as u32,
                    image::ColorType::Rgba8,
                    image::ImageFormat::Png,
                );
                self.screenshot_saved = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(CHASSIS)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                self.render_top_bar(ui);
                ui.add_space(8.0);
                self.render_oled_screen(ui, &tel);
                ui.add_space(10.0);
                self.render_middle_deck(ui, &tel);
                ui.add_space(10.0);
                self.render_bottom_deck(ui, &tel);
            });

        self.sync_config_to_worker();

        if self.launch_opts.screenshot_path.is_some() && !self.screenshot_saved {
            self.frame_count += 1;
            if self.frame_count >= 6 && !self.screenshot_requested {
                self.screenshot_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if !self.launch_opts.demo_mode && self.launch_opts.screenshot_path.is_none() {
            let _ = self.cfg.save();
        }
    }
}

fn cc_label(cc: u8) -> String {
    match cc {
        1 => "CC 1 (Mod)".to_string(),
        2 => "CC 2 (Breath)".to_string(),
        7 => "CC 7 (Vol)".to_string(),
        11 => "CC 11 (Expr)".to_string(),
        71 => "CC 71 (Reso)".to_string(),
        74 => "CC 74 (Cutoff)".to_string(),
        other => format!("CC {other}"),
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
