pub mod beatbox;
pub mod formant;
pub mod pitch;
pub mod state_machine;
pub mod theory;

use beatbox::{BeatboxDetector, BeatboxTriggerEvent, DrumPadConfig, NUM_PADS};
use formant::{FormantTracker, VowelTelemetry};
use pitch::{HighPassFilter, YinPitchTracker};
use state_machine::{MidiAction, MidiStateMachine, StateMachineSettings};
use theory::hz_to_midi;

pub const HOP_SIZE: usize = 256;

#[derive(Debug, Clone)]
pub enum DspOutputEvent {
    Midi(MidiAction),
    ControlChange { channel: u8, cc: u8, value: u8 },
    Beatbox(BeatboxTriggerEvent),
}

#[derive(Debug, Clone, Default)]
pub struct DspFrameTelemetry {
    pub rms_db: f32,
    pub gate_open: bool,
    pub pitch_hz: Option<f32>,
    pub raw_midi: Option<f32>,
    pub confidence: f32,
    pub active_root: Option<u8>,
    pub active_notes: Vec<u8>,
    pub vowel: VowelTelemetry,
    pub training_status: Option<(usize, u8)>,
    pub calibrated_pads_snapshot: Option<[DrumPadConfig; NUM_PADS]>,
}

pub struct DspEngine {
    sample_rate: f32,
    hpf: HighPassFilter,
    yin: YinPitchTracker,
    formant: FormantTracker,
    beatbox: BeatboxDetector,
    state_machine: MidiStateMachine,
    ring: Vec<f32>,
    hop_accum: Vec<f32>,
}

impl DspEngine {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let yin = YinPitchTracker::new(sr);
        let ring_cap = yin.window_size().max(1536) + 512;
        Self {
            sample_rate: sr,
            hpf: HighPassFilter::new(sr, 70.0),
            yin,
            formant: FormantTracker::new(sr),
            beatbox: BeatboxDetector::new(sr),
            state_machine: MidiStateMachine::new(),
            ring: vec![0.0; ring_cap],
            hop_accum: Vec::with_capacity(HOP_SIZE),
        }
    }

    pub fn start_beatbox_training(&mut self, pad_idx: usize) {
        self.beatbox.start_training(pad_idx);
    }

    pub fn cancel_beatbox_training(&mut self) {
        self.beatbox.cancel_training();
    }

    pub fn training_status(&self) -> Option<(usize, u8)> {
        self.beatbox
            .training_pad
            .map(|p| (p, self.beatbox.training_samples.len() as u8))
    }

    pub fn flush(&mut self, channel: u8) -> Vec<MidiAction> {
        let mut out = Vec::new();
        self.state_machine.flush(channel, &mut out);
        out
    }

    /// Feed raw mono samples; invokes `on_hop` every `HOP_SIZE` (256) samples with generated events & telemetry.
    pub fn push_samples<F>(
        &mut self,
        samples: &[f32],
        sm_settings: &StateMachineSettings,
        vowel_cc_enabled: bool,
        vowel_cc_num: u8,
        vowel_smoothing: f32,
        env_cc_enabled: bool,
        env_cc_num: u8,
        beatbox_enabled: bool,
        beatbox_sensitivity: f32,
        beatbox_cooldown_ms: f32,
        pads: &mut [DrumPadConfig; NUM_PADS],
        mut on_hop: F,
    ) where
        F: FnMut(DspFrameTelemetry, Vec<DspOutputEvent>),
    {
        for &raw in samples {
            let filtered = self.hpf.process(raw);
            self.hop_accum.push(filtered);

            if self.hop_accum.len() >= HOP_SIZE {
                // Shift ring buffer left by HOP_SIZE and append new hop
                let shift = HOP_SIZE;
                let rlen = self.ring.len();
                self.ring.copy_within(shift..rlen, 0);
                self.ring[rlen - shift..].copy_from_slice(&self.hop_accum[..shift]);

                let dt_ms = (HOP_SIZE as f32 / self.sample_rate) * 1000.0;

                // RMS in dBFS
                let mut sum_sq = 0.0f32;
                for &s in &self.hop_accum {
                    sum_sq += s * s;
                }
                let rms = (sum_sq / HOP_SIZE as f32).sqrt().max(1e-6);
                let rms_db = 20.0 * rms.log10();

                // 1. Beatbox transient & classifier
                let (is_transient, beatbox_ev) = self.beatbox.process_hop(
                    &self.hop_accum,
                    &self.ring,
                    dt_ms,
                    beatbox_enabled,
                    beatbox_sensitivity,
                    beatbox_cooldown_ms,
                    sm_settings.open_db,
                    pads,
                );

                // 2. Pitch detection (only run full YIN when near or above gate to save CPU in silence)
                let pitch = if rms_db >= sm_settings.open_db - 10.0 {
                    self.yin.detect(&self.ring)
                } else {
                    self.yin.reset_stability();
                    pitch::PitchResult::default()
                };

                // 3. Melody / Chord state machine
                let mut midi_actions = Vec::with_capacity(8);
                self.state_machine.process_frame(
                    dt_ms,
                    rms_db,
                    pitch.hz,
                    pitch.confidence,
                    is_transient,
                    sm_settings,
                    &mut midi_actions,
                );

                // 4. Formant / Vowel tracker
                let (vowel_tel, emit_vowel, emit_env) = self.formant.process(
                    &self.ring,
                    self.state_machine.is_gate_open(),
                    rms_db,
                    sm_settings.open_db,
                    vowel_smoothing,
                    pitch.hz,
                );

                let mut events = Vec::with_capacity(midi_actions.len() + 3);
                for act in midi_actions {
                    events.push(DspOutputEvent::Midi(act));
                }
                if vowel_cc_enabled {
                    if let Some(val) = emit_vowel {
                        events.push(DspOutputEvent::ControlChange {
                            channel: sm_settings.channel,
                            cc: vowel_cc_num,
                            value: val,
                        });
                    }
                }
                if env_cc_enabled {
                    if let Some(val) = emit_env {
                        events.push(DspOutputEvent::ControlChange {
                            channel: sm_settings.channel,
                            cc: env_cc_num,
                            value: val,
                        });
                    }
                }

                let mut calibrated_snap = None;
                if let Some(bev) = beatbox_ev {
                    if bev.is_training_sample && bev.training_count >= 5 {
                        calibrated_snap = Some(pads.clone());
                    }
                    events.push(DspOutputEvent::Beatbox(bev));
                }

                let active_notes = self
                    .state_machine
                    .active_notes()
                    .iter()
                    .map(|&(_, n)| n)
                    .collect();

                let tel = DspFrameTelemetry {
                    rms_db,
                    gate_open: self.state_machine.is_gate_open(),
                    pitch_hz: pitch.hz,
                    raw_midi: pitch
                        .hz
                        .map(|h| hz_to_midi(h) + (sm_settings.octave_shift as f32) * 12.0),
                    confidence: pitch.confidence,
                    active_root: self.state_machine.active_root(),
                    active_notes,
                    vowel: vowel_tel,
                    training_status: self.training_status(),
                    calibrated_pads_snapshot: calibrated_snap,
                };

                on_hop(tel, events);
                self.hop_accum.clear();
            }
        }
    }
}
