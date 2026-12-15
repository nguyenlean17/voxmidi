use eframe::egui;
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use crate::audio::{AudioManager, UiTelemetry, WorkerCommand};
use crate::config::{AppConfig, InputChannelMode, PlayPreset};
use crate::dsp::arp::{ArpMode, ArpRate};
use crate::dsp::beatbox::{default_drum_pads, NUM_PADS};
use crate::dsp::state_machine::{PitchBendMode, TriggerMode};
use crate::dsp::theory::{
    build_scale_mask, hz_to_midi, midi_to_note_name, ChordMode, Key, ScaleKind, NOTE_NAMES,
};

const BG_DARK: egui::Color32 = egui::Color32::from_rgb(11, 14, 20);
const CARD_BG: egui::Color32 = egui::Color32::from_rgb(20, 25, 35);
const CARD_BORDER: egui::Color32 = egui::Color32::from_rgb(38, 46, 64);
const CYAN: egui::Color32 = egui::Color32::from_rgb(56, 189, 248);
const VIOLET: egui::Color32 = egui::Color32::from_rgb(167, 139, 250);
const EMERALD: egui::Color32 = egui::Color32::from_rgb(52, 211, 153);
const AMBER: egui::Color32 = egui::Color32::from_rgb(245, 158, 11);
const DANGER: egui::Color32 = egui::Color32::from_rgb(239, 68, 68);
const TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(148, 163, 184);

pub struct VoxMidiApp {
    audio: AudioManager,
    cfg: AppConfig,
    active_preset: Option<PlayPreset>,
    show_fl_guide: bool,
    show_midi_log: bool,
    save_toast: Option<(String, Instant)>,
}

impl VoxMidiApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG_DARK;
        visuals.window_fill = CARD_BG;
        visuals.widgets.noninteractive.bg_fill = CARD_BG;
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(28, 34, 48);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(38, 48, 68);
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(48, 62, 88);
        visuals.selection.bg_fill = CYAN.gamma_multiply(0.35);
        visuals.selection.stroke = egui::Stroke::new(1.0_f32, CYAN);
        cc.egui_ctx.set_visuals(visuals);

        let cfg = AppConfig::load();
        let audio = AudioManager::start(cfg.clone());

        Self {
            audio,
            cfg,
            active_preset: Some(PlayPreset::EasyMelody),
            show_fl_guide: false,
            show_midi_log: false,
            save_toast: None,
        }
    }

    fn render_preset_bar(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        egui::Frame::NONE
            .fill(egui::Color32::from_rgb(15, 19, 28))
            .stroke(egui::Stroke::new(1.0_f32, CARD_BORDER))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("Play Style:")
                            .strong()
                            .size(12.0)
                            .color(TEXT_MUTED),
                    );
                    for preset in PlayPreset::ALL {
                        let selected = self.active_preset == Some(preset);
                        let btn = egui::Button::new(
                            egui::RichText::new(preset.name()).size(12.0).color(if selected {
                                BG_DARK
                            } else {
                                egui::Color32::WHITE
                            }),
                        )
                        .fill(if selected {
                            CYAN
                        } else {
                            egui::Color32::from_rgb(28, 34, 48)
                        });
                        if ui.add(btn).on_hover_text(preset.hint()).clicked() {
                            self.cfg.apply_preset(preset);
                            self.active_preset = Some(preset);
                        }
                    }

                    ui.separator();

                    let can_center = tel.gate_open && tel.pitch_hz.is_some();
                    if ui
                        .add_enabled(
                            can_center,
                            egui::Button::new(
                                egui::RichText::new("◎ Center Voice")
                                    .size(12.0)
                                    .color(EMERALD),
                            ),
                        )
                        .on_hover_text(
                            "Hum comfortably and click to map your natural pitch to the current Key's root note",
                        )
                        .clicked()
                    {
                        if let Some(hz) = tel.pitch_hz {
                            let sung_midi =
                                hz_to_midi(hz) + (self.cfg.octave_shift as f32) * 12.0;
                            let sung_pc = sung_midi.rem_euclid(12.0);
                            let key_pc = self.cfg.key.semitone() as f32;
                            let mut delta = key_pc - sung_pc;
                            if delta > 6.0 {
                                delta -= 12.0;
                            } else if delta < -6.0 {
                                delta += 12.0;
                            }
                            self.cfg.comfort_offset_semitones = delta.clamp(-6.0, 6.0);
                        }
                    }

                    if self.cfg.comfort_offset_semitones.abs() > 0.05 {
                        ui.label(
                            egui::RichText::new(format!(
                                "{:+.1} st",
                                self.cfg.comfort_offset_semitones
                            ))
                            .size(11.0)
                            .color(EMERALD),
                        );
                        if ui.small_button("Reset").clicked() {
                            self.cfg.comfort_offset_semitones = 0.0;
                        }
                    }
                });
            });
    }

    fn sync_config_to_worker(&self) {
        if let Ok(mut shared) = self.audio.config_shared.lock() {
            // Preserve calibrated centroids if worker updated them since UI last read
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

    fn card_frame() -> egui::Frame {
        egui::Frame::NONE
            .fill(CARD_BG)
            .stroke(egui::Stroke::new(1.0_f32, CARD_BORDER))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(12))
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        egui::Frame::NONE
            .fill(egui::Color32::from_rgb(15, 19, 28))
            .stroke(egui::Stroke::new(1.0_f32, CARD_BORDER))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("VOXMIDI")
                            .size(18.0)
                            .strong()
                            .color(CYAN),
                    );
                    ui.label(
                        egui::RichText::new("Voice -> MIDI")
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                    ui.separator();

                    // Mic Input Device
                    ui.label(egui::RichText::new("Mic:").color(TEXT_MUTED));
                    let current_in = tel
                        .active_input_device
                        .clone()
                        .unwrap_or_else(|| "None".to_string());
                    egui::ComboBox::from_id_salt("mic_select")
                        .width(185.0)
                        .selected_text(truncate_str(&current_in, 24))
                        .show_ui(ui, |ui| {
                            for dev in &tel.input_devices {
                                let selected =
                                    tel.active_input_device.as_deref() == Some(dev.as_str());
                                if ui.selectable_label(selected, dev).clicked() {
                                    self.cfg.selected_input_device = Some(dev.clone());
                                    self.audio.send_command(WorkerCommand::SelectInputDevice(
                                        dev.clone(),
                                    ));
                                }
                            }
                        });

                    egui::ComboBox::from_id_salt("mic_ch_mode")
                        .width(68.0)
                        .selected_text(self.cfg.input_channel_mode.name())
                        .show_ui(ui, |ui| {
                            for mode in InputChannelMode::ALL {
                                ui.selectable_value(
                                    &mut self.cfg.input_channel_mode,
                                    mode,
                                    mode.name(),
                                );
                            }
                        });

                    if ui
                        .button("↻")
                        .on_hover_text("Refresh audio devices")
                        .clicked()
                    {
                        self.audio.send_command(WorkerCommand::RefreshAudioDevices);
                    }

                    ui.separator();

                    // MIDI Output Port
                    ui.label(egui::RichText::new("MIDI Out:").color(TEXT_MUTED));
                    let current_midi = tel
                        .active_midi_port
                        .clone()
                        .unwrap_or_else(|| "Disconnected".to_string());
                    egui::ComboBox::from_id_salt("midi_select")
                        .width(175.0)
                        .selected_text(truncate_str(&current_midi, 22))
                        .show_ui(ui, |ui| {
                            for p in &tel.midi_ports {
                                let selected =
                                    tel.active_midi_port.as_deref() == Some(p.name.as_str());
                                let label = if p.is_wavetable {
                                    format!("{} (GM)", p.name)
                                } else {
                                    format!("★ {}", p.name)
                                };
                                if ui.selectable_label(selected, label).clicked() {
                                    self.cfg.selected_midi_port = Some(p.name.clone());
                                    self.audio.send_command(WorkerCommand::SelectMidiPort(
                                        p.name.clone(),
                                    ));
                                }
                            }
                        });

                    if ui.button("↻").on_hover_text("Refresh MIDI ports").clicked() {
                        self.audio.send_command(WorkerCommand::RefreshMidiPorts);
                    }

                    ui.separator();

                    // Monitor Synth
                    ui.checkbox(&mut self.cfg.monitor_enabled, "Monitor Synth");
                    ui.add_enabled(
                        self.cfg.monitor_enabled,
                        egui::Slider::new(&mut self.cfg.monitor_volume, 0.0..=1.0)
                            .show_value(false)
                            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let panic_btn = egui::Button::new(
                            egui::RichText::new("PANIC")
                                .strong()
                                .color(egui::Color32::WHITE),
                        )
                        .fill(DANGER);
                        if ui
                            .add(panic_btn)
                            .on_hover_text("Send All Notes Off (Ch 1-16)")
                            .clicked()
                        {
                            self.audio.send_command(WorkerCommand::Panic);
                        }

                        let fl_label = if tel.has_virtual_midi_port {
                            "FL Guide"
                        } else {
                            "⚠ Setup FL MIDI"
                        };
                        if ui.toggle_value(&mut self.show_fl_guide, fl_label).clicked() {}
                    });
                });
            });
    }

    fn render_fl_banner(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        let should_show = self.show_fl_guide || !tel.has_virtual_midi_port;
        if !should_show {
            return;
        }
        egui::Frame::NONE
            .fill(egui::Color32::from_rgb(30, 26, 18))
            .stroke(egui::Stroke::new(1.0_f32, AMBER.gamma_multiply(0.65)))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("FL Studio Routing:")
                            .strong()
                            .color(AMBER),
                    );
                    ui.label(
                        "1) Create a virtual MIDI port using loopMIDI (add a port named \"VoxMIDI\") or Windows 11 MIDI Settings Loopback.  \
                         2) Click ↻ next to MIDI Out above and pick that port.  \
                         3) In FL Studio: Options -> MIDI Settings (F10) -> Input -> select that port and click Enable.",
                    );
                });
            });
    }

    fn render_pitch_scale_hub(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        Self::card_frame().show(ui, |ui| {
            ui.set_min_width(310.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("PITCH & SCALE HUB")
                        .strong()
                        .color(CYAN),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut self.cfg.melody_enabled, "Melody On");
                });
            });
            ui.add_space(6.0);

            // Mic Gain + Input Level dB Meter
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Mic Gain:")
                        .size(11.5)
                        .color(TEXT_MUTED),
                );
                ui.add(
                    egui::Slider::new(&mut self.cfg.input_gain_db, 0.0..=24.0)
                        .prefix("+")
                        .suffix(" dB"),
                );
            });
            self.draw_input_meter(ui, tel);
            ui.add_space(8.0);

            // Circular 12-note pitch wheel
            self.draw_pitch_wheel(ui, tel);
            ui.add_space(8.0);

            // Key & Scale Controls
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Key:").color(TEXT_MUTED));
                egui::ComboBox::from_id_salt("key_combo")
                    .width(62.0)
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

                ui.label(egui::RichText::new("Scale:").color(TEXT_MUTED));
                egui::ComboBox::from_id_salt("scale_combo")
                    .width(130.0)
                    .selected_text(self.cfg.scale.name())
                    .show_ui(ui, |ui| {
                        for sc in ScaleKind::ALL {
                            if ui
                                .selectable_value(&mut self.cfg.scale, sc, sc.name())
                                .clicked()
                                && sc != ScaleKind::Custom
                            {
                                self.cfg.scale_mask =
                                    build_scale_mask(self.cfg.key, self.cfg.scale);
                            }
                        }
                    });
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Arp:").color(TEXT_MUTED));
                egui::ComboBox::from_id_salt("arp_mode_combo")
                    .width(96.0)
                    .selected_text(self.cfg.arp_mode.name())
                    .show_ui(ui, |ui| {
                        for am in ArpMode::ALL {
                            ui.selectable_value(&mut self.cfg.arp_mode, am, am.name());
                        }
                    });
                egui::ComboBox::from_id_salt("arp_rate_combo")
                    .width(58.0)
                    .selected_text(self.cfg.arp_rate.name())
                    .show_ui(ui, |ui| {
                        for ar in ArpRate::ALL {
                            ui.selectable_value(&mut self.cfg.arp_rate, ar, ar.name());
                        }
                    });
                ui.add(
                    egui::DragValue::new(&mut self.cfg.arp_bpm)
                        .range(60.0..=190.0)
                        .speed(0.5)
                        .suffix(" BPM"),
                );
            });

            if self.cfg.arp_mode != ArpMode::Off {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Arp Gate:").color(TEXT_MUTED));
                    ui.add(
                        egui::Slider::new(&mut self.cfg.arp_gate, 0.25..=0.95)
                            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                    );
                });
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Chords:").color(TEXT_MUTED));
                egui::ComboBox::from_id_salt("chord_combo")
                    .width(120.0)
                    .selected_text(self.cfg.chord_mode.name())
                    .show_ui(ui, |ui| {
                        for cm in ChordMode::ALL {
                            ui.selectable_value(&mut self.cfg.chord_mode, cm, cm.name());
                        }
                    });

                ui.label(egui::RichText::new("Oct:").color(TEXT_MUTED));
                if ui.small_button("-").clicked() {
                    self.cfg.octave_shift = (self.cfg.octave_shift - 1).max(-2);
                }
                ui.label(format!("{:+}", self.cfg.octave_shift));
                if ui.small_button("+").clicked() {
                    self.cfg.octave_shift = (self.cfg.octave_shift + 1).min(2);
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Arp:").color(TEXT_MUTED));
                egui::ComboBox::from_id_salt("arp_mode_combo")
                    .width(96.0)
                    .selected_text(self.cfg.arp_mode.name())
                    .show_ui(ui, |ui| {
                        for am in ArpMode::ALL {
                            ui.selectable_value(&mut self.cfg.arp_mode, am, am.name());
                        }
                    });
                egui::ComboBox::from_id_salt("arp_rate_combo")
                    .width(58.0)
                    .selected_text(self.cfg.arp_rate.name())
                    .show_ui(ui, |ui| {
                        for ar in ArpRate::ALL {
                            ui.selectable_value(&mut self.cfg.arp_rate, ar, ar.name());
                        }
                    });
                ui.add(
                    egui::DragValue::new(&mut self.cfg.arp_bpm)
                        .range(60.0..=190.0)
                        .speed(0.5)
                        .suffix(" BPM"),
                );
            });

            if self.cfg.arp_mode != ArpMode::Off {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Arp Gate:").color(TEXT_MUTED));
                    ui.add(
                        egui::Slider::new(&mut self.cfg.arp_gate, 0.25..=0.95)
                            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                    );
                });
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("MIDI Ch:").color(TEXT_MUTED));
                egui::ComboBox::from_id_salt("mel_ch_combo")
                    .width(72.0)
                    .selected_text(format!("Ch {}", self.cfg.melody_channel + 1))
                    .show_ui(ui, |ui| {
                        for ch in 0..16u8 {
                            ui.selectable_value(
                                &mut self.cfg.melody_channel,
                                ch,
                                format!("Ch {}", ch + 1),
                            );
                        }
                    });
                ui.label(
                    egui::RichText::new("Click notes on wheel to toggle")
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
            });
        });
    }

    fn draw_input_meter(&self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        let desired = egui::vec2(ui.available_width(), 22.0);
        let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
        let p = ui.painter_at(rect);

        p.rect_filled(rect, egui::CornerRadius::same(4), BG_DARK);

        // Map -70..0 dB to 0..1
        let norm_db = ((tel.rms_db + 70.0) / 70.0).clamp(0.0, 1.0);
        let fill_w = rect.width() * norm_db;
        let fill_rect = egui::Rect::from_min_size(rect.min, egui::vec2(fill_w, rect.height()));
        let bar_color = if tel.gate_open {
            EMERALD
        } else {
            CYAN.gamma_multiply(0.5)
        };
        p.rect_filled(fill_rect, egui::CornerRadius::same(4), bar_color);

        // Gate threshold marker
        let gate_norm = ((self.cfg.open_db + 70.0) / 70.0).clamp(0.0, 1.0);
        let gx = rect.left() + rect.width() * gate_norm;
        p.line_segment(
            [egui::pos2(gx, rect.top()), egui::pos2(gx, rect.bottom())],
            egui::Stroke::new(2.0_f32, AMBER),
        );

        let text = format!(
            "{:.0} dB  |  Conf {:.0}%",
            tel.rms_db.max(-70.0),
            tel.confidence * 100.0
        );
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::monospace(11.5),
            egui::Color32::WHITE,
        );
    }

    fn draw_pitch_wheel(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        let size = ui.available_width().min(250.0).max(210.0);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
        let p = ui.painter_at(rect);
        let center = rect.center();
        let outer_r = size * 0.41;
        let node_r = 16.5;

        // Outer ring
        p.circle_stroke(center, outer_r, egui::Stroke::new(1.5_f32, CARD_BORDER));
        p.circle_filled(center, outer_r * 0.46, BG_DARK);
        p.circle_stroke(
            center,
            outer_r * 0.46,
            egui::Stroke::new(1.0_f32, CARD_BORDER),
        );

        // Tuning needle for raw pitch
        if let (true, Some(raw_m)) = (tel.gate_open, tel.raw_midi) {
            let pc_float = raw_m.rem_euclid(12.0);
            let angle = (pc_float / 12.0) * TAU - std::f32::consts::FRAC_PI_2;
            let tip = center + egui::vec2(angle.cos(), angle.sin()) * (outer_r - node_r - 4.0);
            let start = center + egui::vec2(angle.cos(), angle.sin()) * (outer_r * 0.46);
            p.line_segment([start, tip], egui::Stroke::new(2.5_f32, CYAN));
        }

        let click_pos = if response.clicked() {
            response.interact_pointer_pos()
        } else {
            None
        };

        for pc in 0..12usize {
            let angle = (pc as f32 / 12.0) * TAU - std::f32::consts::FRAC_PI_2;
            let pos = center + egui::vec2(angle.cos(), angle.sin()) * outer_r;

            if let Some(cp) = click_pos {
                if cp.distance(pos) <= node_r + 3.0 {
                    self.cfg.scale_mask[pc] = !self.cfg.scale_mask[pc];
                    self.cfg.scale = ScaleKind::Custom;
                }
            }

            let in_scale = self.cfg.scale_mask[pc];
            let is_root = tel
                .active_root
                .map(|r| (r % 12) as usize == pc)
                .unwrap_or(false);
            let is_chord = tel.active_notes.iter().any(|&n| (n % 12) as usize == pc);

            let (fill, stroke, text_col) = if is_root {
                (
                    EMERALD,
                    egui::Stroke::new(2.0_f32, egui::Color32::WHITE),
                    BG_DARK,
                )
            } else if is_chord {
                (
                    VIOLET,
                    egui::Stroke::new(1.5_f32, egui::Color32::WHITE),
                    BG_DARK,
                )
            } else if in_scale {
                (
                    egui::Color32::from_rgb(26, 48, 68),
                    egui::Stroke::new(1.5_f32, CYAN),
                    egui::Color32::WHITE,
                )
            } else {
                (
                    egui::Color32::from_rgb(18, 22, 30),
                    egui::Stroke::new(1.0_f32, CARD_BORDER),
                    TEXT_MUTED.gamma_multiply(0.5),
                )
            };

            p.circle_filled(pos, node_r, fill);
            p.circle_stroke(pos, node_r, stroke);
            p.text(
                pos,
                egui::Align2::CENTER_CENTER,
                NOTE_NAMES[pc],
                egui::FontId::proportional(12.0),
                text_col,
            );
        }

        // Center readout
        let root_txt = tel
            .active_root
            .map(midi_to_note_name)
            .unwrap_or_else(|| "--".to_string());
        p.text(
            center + egui::vec2(0.0, -10.0),
            egui::Align2::CENTER_CENTER,
            root_txt,
            egui::FontId::proportional(24.0),
            if tel.active_root.is_some() {
                EMERALD
            } else {
                TEXT_MUTED
            },
        );
        let sub = if let Some(hz) = tel.pitch_hz.filter(|_| tel.gate_open) {
            if tel.active_notes.len() > 1 {
                let names: Vec<String> = tel
                    .active_notes
                    .iter()
                    .map(|&n| midi_to_note_name(n))
                    .collect();
                names.join(" ")
            } else {
                format!("{hz:.1} Hz")
            }
        } else {
            "Sing / Hum".to_string()
        };
        p.text(
            center + egui::vec2(0.0, 14.0),
            egui::Align2::CENTER_CENTER,
            sub,
            egui::FontId::monospace(10.5),
            TEXT_MUTED,
        );
    }

    fn render_center_panel(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        // 1. Live Pitch Ribbon
        Self::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("LIVE PITCH RIBBON")
                        .strong()
                        .color(CYAN),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("Cyan = Raw Voice  |  Emerald = MIDI Out")
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                });
            });
            ui.add_space(4.0);
            self.draw_pitch_ribbon(ui, tel);
        });

        ui.add_space(8.0);

        // 2. Tracking & Feel
        Self::card_frame().show(ui, |ui| {
            ui.label(
                egui::RichText::new("TRACKING & EXPRESSION")
                    .strong()
                    .color(VIOLET),
            );
            ui.add_space(4.0);
            egui::Grid::new("tracking_grid")
                .num_columns(2)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Noise Gate:");
                        ui.add(
                            egui::Slider::new(&mut self.cfg.open_db, -65.0..=-15.0).suffix(" dB"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Gate Hold:");
                        ui.add(
                            egui::Slider::new(&mut self.cfg.hold_ms, 20.0..=300.0).suffix(" ms"),
                        );
                    });
                    ui.end_row();

                    ui.horizontal(|ui| {
                        ui.label("Scoop Filter:");
                        ui.add(
                            egui::Slider::new(&mut self.cfg.scoop_filter_ms, 0.0..=75.0)
                                .suffix(" ms"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Note Lock:");
                        ui.add(
                            egui::Slider::new(&mut self.cfg.note_lock_semitones, 0.25..=1.10)
                                .suffix(" st"),
                        );
                    });
                    ui.end_row();

                    ui.horizontal(|ui| {
                        ui.label("Trigger:");
                        ui.selectable_value(
                            &mut self.cfg.trigger_mode,
                            TriggerMode::Legato,
                            "Legato",
                        );
                        ui.selectable_value(
                            &mut self.cfg.trigger_mode,
                            TriggerMode::Retrigger,
                            "Retrigger",
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Pitch Bend:");
                        egui::ComboBox::from_id_salt("bend_mode")
                            .width(96.0)
                            .selected_text(self.cfg.bend_mode.name())
                            .show_ui(ui, |ui| {
                                for bm in PitchBendMode::ALL {
                                    ui.selectable_value(&mut self.cfg.bend_mode, bm, bm.name());
                                }
                            });
                        if ui
                            .selectable_label(self.cfg.bend_range_semitones == 2, "±2")
                            .clicked()
                        {
                            self.cfg.bend_range_semitones = 2;
                        }
                        if ui
                            .selectable_label(self.cfg.bend_range_semitones == 12, "±12")
                            .clicked()
                        {
                            self.cfg.bend_range_semitones = 12;
                        }
                    });
                    ui.end_row();

                    ui.horizontal(|ui| {
                        ui.label("Deadzone:");
                        ui.add(
                            egui::Slider::new(&mut self.cfg.bend_deadzone_cents, 0.0..=50.0)
                                .suffix(" ct"),
                        );
                    });
                    ui.horizontal(|ui| {
                        let mut fixed_on = self.cfg.fixed_velocity.is_some();
                        if ui.checkbox(&mut fixed_on, "Fixed Vel").changed() {
                            self.cfg.fixed_velocity = if fixed_on { Some(100) } else { None };
                        }
                        if let Some(ref mut vel) = self.cfg.fixed_velocity {
                            ui.add(egui::Slider::new(vel, 20..=127));
                        }
                    });
                    ui.end_row();
                });
        });

        ui.add_space(8.0);

        // 3. Vowel Formant Pad
        Self::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("VOWEL FORMANT MODULATION")
                        .strong()
                        .color(CYAN),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut self.cfg.vowel_cc_enabled, "Vowel CC");
                });
            });
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                self.draw_vowel_pad(ui, tel);
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "Vowel: {}  (CC {}: {})",
                            tel.vowel_label, self.cfg.vowel_cc_num, tel.vowel_cc
                        ))
                        .strong()
                        .color(egui::Color32::WHITE),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Vowel CC #:");
                        egui::ComboBox::from_id_salt("vowel_cc_combo")
                            .width(120.0)
                            .selected_text(cc_label(self.cfg.vowel_cc_num))
                            .show_ui(ui, |ui| {
                                for cc in [74u8, 1, 11, 2, 71] {
                                    ui.selectable_value(
                                        &mut self.cfg.vowel_cc_num,
                                        cc,
                                        cc_label(cc),
                                    );
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Smoothing:");
                        ui.add(egui::Slider::new(&mut self.cfg.vowel_smoothing, 0.0..=0.92));
                    });
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.cfg.env_cc_enabled, "Breath/Env CC:");
                        egui::ComboBox::from_id_salt("env_cc_combo")
                            .width(105.0)
                            .selected_text(cc_label(self.cfg.env_cc_num))
                            .show_ui(ui, |ui| {
                                for cc in [11u8, 1, 2, 7] {
                                    ui.selectable_value(&mut self.cfg.env_cc_num, cc, cc_label(cc));
                                }
                            });
                    });
                });
            });
        });
    }

    fn draw_pitch_ribbon(&self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        let size = egui::vec2(ui.available_width(), 128.0);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, egui::CornerRadius::same(6), BG_DARK);

        let min_m = self.cfg.min_note as f32;
        let max_m = (self.cfg.max_note as f32).max(min_m + 12.0);
        let map_y = |m: f32| -> f32 {
            let norm = ((m - min_m) / (max_m - min_m)).clamp(0.0, 1.0);
            rect.bottom() - norm * (rect.height() - 10.0) - 5.0
        };

        // Octave grid lines (C2..C7)
        for oct_note in [36u8, 48, 60, 72, 84, 96] {
            if (oct_note as f32) >= min_m && (oct_note as f32) <= max_m {
                let y = map_y(oct_note as f32);
                p.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    egui::Stroke::new(1.0_f32, CARD_BORDER.gamma_multiply(0.55)),
                );
                p.text(
                    egui::pos2(rect.left() + 4.0, y - 2.0),
                    egui::Align2::LEFT_BOTTOM,
                    midi_to_note_name(oct_note),
                    egui::FontId::monospace(9.5),
                    TEXT_MUTED.gamma_multiply(0.6),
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
                        p.line_segment([pq, cur_q], egui::Stroke::new(3.0_f32, EMERALD));
                    }
                    prev_quant = Some(cur_q);
                } else {
                    prev_quant = None;
                }

                if let Some(rm) = pt.raw_midi {
                    let cur_r = egui::pos2(x, map_y(rm));
                    if let Some(pr) = prev_raw {
                        if (pr.y - cur_r.y).abs() < 45.0 {
                            p.line_segment([pr, cur_r], egui::Stroke::new(1.6_f32, CYAN));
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
    }

    fn draw_vowel_pad(&self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        let size = egui::vec2(150.0, 120.0);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = ui.painter_at(rect);

        p.rect_filled(rect, egui::CornerRadius::same(8), BG_DARK);
        p.rect_stroke(
            rect,
            egui::CornerRadius::same(8),
            egui::Stroke::new(1.0_f32, CARD_BORDER),
            egui::StrokeKind::Inside,
        );

        // Vowel landmark labels
        let landmarks = [
            ("OO", 0.14, 0.20),
            ("OH", 0.30, 0.62),
            ("AH", 0.50, 0.84),
            ("EH", 0.72, 0.52),
            ("EE", 0.88, 0.20),
        ];
        for (lbl, lx, ly) in landmarks {
            let pos = egui::pos2(
                rect.left() + lx * rect.width(),
                rect.bottom() - ly * rect.height(),
            );
            p.text(
                pos,
                egui::Align2::CENTER_CENTER,
                lbl,
                egui::FontId::monospace(10.0),
                TEXT_MUTED.gamma_multiply(0.75),
            );
        }

        // Live glowing vowel dot
        let dot_pos = egui::pos2(
            rect.left() + tel.vowel_x.clamp(0.05, 0.95) * rect.width(),
            rect.bottom() - tel.vowel_y.clamp(0.08, 0.92) * rect.height(),
        );
        let active_col = if tel.gate_open {
            CYAN
        } else {
            CYAN.gamma_multiply(0.35)
        };
        p.circle_filled(dot_pos, 14.0, active_col.gamma_multiply(0.22));
        p.circle_filled(dot_pos, 6.0, active_col);
    }

    fn render_beatbox_panel(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        Self::card_frame().show(ui, |ui| {
            ui.set_min_width(290.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("BEATBOX TRIGGERS")
                        .strong()
                        .color(AMBER),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut self.cfg.beatbox_enabled, "Triggers On");
                });
            });
            ui.add_space(6.0);

            // Drum Channel quick presets for FL Studio
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Drum Ch:").color(TEXT_MUTED));
                if ui
                    .selectable_label(self.cfg.drum_channel == 9, "Ch 10 (FPC)")
                    .clicked()
                {
                    self.cfg.drum_channel = 9;
                }
                if ui
                    .selectable_label(self.cfg.drum_channel == 0, "Ch 1 (Rack)")
                    .clicked()
                {
                    self.cfg.drum_channel = 0;
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Arp:").color(TEXT_MUTED));
                egui::ComboBox::from_id_salt("arp_mode_combo")
                    .width(96.0)
                    .selected_text(self.cfg.arp_mode.name())
                    .show_ui(ui, |ui| {
                        for am in ArpMode::ALL {
                            ui.selectable_value(&mut self.cfg.arp_mode, am, am.name());
                        }
                    });
                egui::ComboBox::from_id_salt("arp_rate_combo")
                    .width(58.0)
                    .selected_text(self.cfg.arp_rate.name())
                    .show_ui(ui, |ui| {
                        for ar in ArpRate::ALL {
                            ui.selectable_value(&mut self.cfg.arp_rate, ar, ar.name());
                        }
                    });
                ui.add(
                    egui::DragValue::new(&mut self.cfg.arp_bpm)
                        .range(60.0..=190.0)
                        .speed(0.5)
                        .suffix(" BPM"),
                );
            });

            if self.cfg.arp_mode != ArpMode::Off {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Arp Gate:").color(TEXT_MUTED));
                    ui.add(
                        egui::Slider::new(&mut self.cfg.arp_gate, 0.25..=0.95)
                            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                    );
                });
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Sensitivity:");
                ui.add(egui::Slider::new(
                    &mut self.cfg.beatbox_sensitivity,
                    0.1..=1.0,
                ));
            });
            ui.horizontal(|ui| {
                ui.label("Cooldown:");
                ui.add(
                    egui::Slider::new(&mut self.cfg.beatbox_cooldown_ms, 50.0..=250.0)
                        .suffix(" ms"),
                );
            });

            if let Some((t_pad, count)) = tel.training_status {
                ui.add_space(4.0);
                egui::Frame::NONE
                    .fill(AMBER.gamma_multiply(0.18))
                    .stroke(egui::Stroke::new(1.0_f32, AMBER))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Training '{}': Hit into mic ({}/5)",
                                    self.cfg.drum_pads[t_pad].name, count
                                ))
                                .strong()
                                .color(AMBER),
                            );
                            if ui.small_button("Cancel").clicked() {
                                self.audio.send_command(WorkerCommand::CancelPadTraining);
                            }
                        });
                    });
            }

            ui.add_space(8.0);
            let now = Instant::now();

            for idx in 0..NUM_PADS {
                let flashing = tel.pad_flash_until[idx].map(|t| now < t).unwrap_or(false);
                let is_training = tel.training_status.map(|(p, _)| p == idx).unwrap_or(false);

                let pad_bg = if flashing {
                    AMBER.gamma_multiply(0.32)
                } else if is_training {
                    CYAN.gamma_multiply(0.18)
                } else {
                    BG_DARK
                };
                let pad_stroke = if flashing {
                    egui::Stroke::new(2.0_f32, AMBER)
                } else if is_training {
                    egui::Stroke::new(1.5_f32, CYAN)
                } else {
                    egui::Stroke::new(1.0_f32, CARD_BORDER)
                };

                egui::Frame::NONE
                    .fill(pad_bg)
                    .stroke(pad_stroke)
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let pad_name = self.cfg.drum_pads[idx].name.clone();
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(pad_name)
                                            .size(15.0)
                                            .strong()
                                            .color(egui::Color32::WHITE),
                                    )
                                    .min_size(egui::vec2(76.0, 34.0)),
                                )
                                .on_hover_text("Click to audition pad")
                                .clicked()
                            {
                                self.audio.send_command(WorkerCommand::AuditionPad(idx));
                            }

                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    let note = self.cfg.drum_pads[idx].midi_note;
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Note {} ({})",
                                            note,
                                            midi_to_note_name(note)
                                        ))
                                        .size(11.5),
                                    );
                                    if ui.small_button("-").clicked() && note > 24 {
                                        self.cfg.drum_pads[idx].midi_note -= 1;
                                    }
                                    if ui.small_button("+").clicked() && note < 96 {
                                        self.cfg.drum_pads[idx].midi_note += 1;
                                    }
                                });
                                ui.horizontal(|ui| {
                                    let train_lbl = if self.cfg.drum_pads[idx].calibrated {
                                        "Retrain (5x)"
                                    } else {
                                        "Train (5x)"
                                    };
                                    if ui.small_button(train_lbl).clicked() {
                                        self.audio
                                            .send_command(WorkerCommand::StartPadTraining(idx));
                                    }
                                    let badge = if self.cfg.drum_pads[idx].calibrated {
                                        egui::RichText::new("Calibrated").size(10.5).color(EMERALD)
                                    } else {
                                        egui::RichText::new("Default").size(10.5).color(TEXT_MUTED)
                                    };
                                    ui.label(badge);
                                });
                            });
                        });
                    });
                ui.add_space(6.0);
            }

            ui.horizontal(|ui| {
                if ui.button("Reset Drum Calibration").clicked() {
                    let defaults = default_drum_pads();
                    for i in 0..NUM_PADS {
                        self.cfg.drum_pads[i].centroid = defaults[i].centroid;
                        self.cfg.drum_pads[i].calibrated = false;
                    }
                    if let Ok(mut shared) = self.audio.config_shared.lock() {
                        shared.drum_pads = self.cfg.drum_pads.clone();
                    }
                }
            });
        });
    }

    fn render_bottom_bar(&mut self, ui: &mut egui::Ui, tel: &UiTelemetry) {
        egui::Frame::NONE
            .fill(egui::Color32::from_rgb(15, 19, 28))
            .stroke(egui::Stroke::new(1.0_f32, CARD_BORDER))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&tel.audio_status)
                            .size(11.5)
                            .color(EMERALD),
                    );
                    ui.separator();
                    let midi_col = if tel.active_midi_port.is_some() {
                        CYAN
                    } else {
                        AMBER
                    };
                    ui.label(
                        egui::RichText::new(&tel.midi_status)
                            .size(11.5)
                            .color(midi_col),
                    );
                    ui.separator();

                    let last_msg = tel
                        .midi_log
                        .back()
                        .map(|s| s.as_str())
                        .unwrap_or("Waiting for voice input...");
                    ui.label(
                        egui::RichText::new(last_msg)
                            .monospace()
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Save Preset").clicked() {
                            match self.cfg.save() {
                                Ok(_) => {
                                    self.save_toast = Some((
                                        "Saved!".to_string(),
                                        Instant::now() + Duration::from_secs(2),
                                    ));
                                }
                                Err(e) => {
                                    self.save_toast = Some((
                                        format!("Err: {e}"),
                                        Instant::now() + Duration::from_secs(4),
                                    ));
                                }
                            }
                        }

                        if ui
                            .toggle_value(&mut self.show_midi_log, "MIDI Log")
                            .clicked()
                        {}

                        if let Some((msg, until)) = &self.save_toast {
                            if Instant::now() < *until {
                                ui.label(egui::RichText::new(msg).color(EMERALD).size(11.5));
                            }
                        }
                    });
                });

                if self.show_midi_log {
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(88.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &tel.midi_log {
                                ui.label(
                                    egui::RichText::new(line)
                                        .monospace()
                                        .size(11.0)
                                        .color(TEXT_MUTED),
                                );
                            }
                        });
                }
            });
    }
}

impl eframe::App for VoxMidiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.pull_calibrated_pads_from_worker();
        let tel = self.audio.telemetry.lock().unwrap().clone();

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(BG_DARK)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| {
                self.render_top_bar(ui, &tel);
                ui.add_space(5.0);
                self.render_preset_bar(ui, &tel);
                ui.add_space(5.0);
                self.render_fl_banner(ui, &tel);
                if self.show_fl_guide || !tel.has_virtual_midi_port {
                    ui.add_space(5.0);
                }

                ui.columns(3, |cols| {
                    // Use flexible 3-column studio grid
                    cols[0].vertical(|ui| self.render_pitch_scale_hub(ui, &tel));
                    cols[1].vertical(|ui| self.render_center_panel(ui, &tel));
                    cols[2].vertical(|ui| self.render_beatbox_panel(ui, &tel));
                });

                ui.add_space(6.0);
                self.render_bottom_bar(ui, &tel);
            });

        self.sync_config_to_worker();
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.cfg.save();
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
