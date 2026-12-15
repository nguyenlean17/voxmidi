use crate::dsp::theory::{build_chord, hz_to_midi, quantize_to_scale, ChordMode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerMode {
    Legato,
    Retrigger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PitchBendMode {
    Off,
    Natural,
    Continuous,
}

impl PitchBendMode {
    pub const ALL: [PitchBendMode; 3] = [
        PitchBendMode::Off,
        PitchBendMode::Natural,
        PitchBendMode::Continuous,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PitchBendMode::Off => "Off",
            PitchBendMode::Natural => "Natural",
            PitchBendMode::Continuous => "Continuous",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidiAction {
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        note: u8,
    },
    PitchBend {
        channel: u8,
        /// 14-bit MIDI pitch bend value: 0..=16383, center = 8192
        value: u16,
    },
}

#[derive(Debug, Clone)]
pub struct StateMachineSettings {
    pub enabled: bool,
    pub channel: u8, // 0..=15
    pub open_db: f32,
    pub hold_ms: f32,
    pub scoop_filter_ms: f32,
    pub note_lock_semitones: f32,
    pub octave_shift: i8,
    pub comfort_offset_semitones: f32,
    pub min_note: u8,
    pub max_note: u8,
    pub scale_mask: [bool; 12],
    pub chord_mode: ChordMode,
    pub trigger_mode: TriggerMode,
    pub bend_mode: PitchBendMode,
    pub bend_range_semitones: u8,
    pub bend_deadzone_cents: f32,
    pub fixed_velocity: Option<u8>,
}

impl Default for StateMachineSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            channel: 0,
            open_db: -42.0,
            hold_ms: 85.0,
            scoop_filter_ms: 22.0,
            note_lock_semitones: 0.62,
            octave_shift: 0,
            comfort_offset_semitones: 0.0,
            min_note: 36,
            max_note: 96,
            scale_mask: [true; 12],
            chord_mode: ChordMode::Off,
            trigger_mode: TriggerMode::Legato,
            bend_mode: PitchBendMode::Natural,
            bend_range_semitones: 2,
            bend_deadzone_cents: 22.0,
            fixed_velocity: None,
        }
    }
}

pub struct MidiStateMachine {
    gate_open: bool,
    hold_elapsed_ms: f32,
    active_root: Option<u8>,
    active_notes: Vec<(u8, u8)>, // (channel, note)
    candidate_note: Option<u8>,
    candidate_elapsed_ms: f32,
    last_rms_db: f32,
    last_bend_value: u16,
    reattack_cooldown_ms: f32,
    median_buf: [f32; 5],
    median_idx: usize,
    median_len: usize,
    last_velocity: u8,
}

impl MidiStateMachine {
    pub fn new() -> Self {
        Self {
            gate_open: false,
            hold_elapsed_ms: 0.0,
            active_root: None,
            active_notes: Vec::with_capacity(8),
            candidate_note: None,
            candidate_elapsed_ms: 0.0,
            last_rms_db: -96.0,
            last_bend_value: 8192,
            reattack_cooldown_ms: 0.0,
            median_buf: [0.0; 5],
            median_idx: 0,
            median_len: 0,
            last_velocity: 96,
        }
    }

    pub fn last_velocity(&self) -> u8 {
        self.last_velocity
    }

    pub fn active_notes(&self) -> &[(u8, u8)] {
        &self.active_notes
    }

    pub fn active_root(&self) -> Option<u8> {
        self.active_root
    }

    pub fn is_gate_open(&self) -> bool {
        self.gate_open
    }

    /// Silence everything cleanly and return NoteOff actions + center pitch bend.
    pub fn flush(&mut self, channel: u8, out: &mut Vec<MidiAction>) {
        for (ch, note) in self.active_notes.drain(..) {
            out.push(MidiAction::NoteOff { channel: ch, note });
        }
        if self.last_bend_value != 8192 {
            self.last_bend_value = 8192;
            out.push(MidiAction::PitchBend {
                channel,
                value: 8192,
            });
        }
        self.active_root = None;
        self.candidate_note = None;
        self.candidate_elapsed_ms = 0.0;
        self.gate_open = false;
        self.hold_elapsed_ms = 0.0;
        self.median_len = 0;
        self.median_idx = 0;
    }

    fn smooth_pitch_median(&mut self, raw_midi: f32) -> f32 {
        self.median_buf[self.median_idx] = raw_midi;
        self.median_idx = (self.median_idx + 1) % 5;
        if self.median_len < 5 {
            self.median_len += 1;
        }
        let mut tmp = [0.0f32; 5];
        tmp[..self.median_len].copy_from_slice(&self.median_buf[..self.median_len]);
        tmp[..self.median_len]
            .sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        tmp[self.median_len / 2]
    }

    fn rms_db_to_velocity(rms_db: f32, open_db: f32, fixed: Option<u8>) -> u8 {
        if let Some(v) = fixed {
            return v.clamp(1, 127);
        }
        let norm = ((rms_db - open_db) / 30.0).clamp(0.0, 1.0);
        let curved = norm.powf(0.65);
        (64.0 + curved * 63.0).round().clamp(1.0, 127.0) as u8
    }

    /// Process one hop frame of audio telemetry (`dt_ms` elapsed since previous frame).
    pub fn process_frame(
        &mut self,
        dt_ms: f32,
        rms_db: f32,
        pitch_hz: Option<f32>,
        confidence: f32,
        is_unvoiced_transient: bool,
        settings: &StateMachineSettings,
        out: &mut Vec<MidiAction>,
    ) {
        if !settings.enabled {
            if !self.active_notes.is_empty() || self.gate_open {
                self.flush(settings.channel, out);
            }
            self.last_rms_db = rms_db;
            return;
        }

        if self.reattack_cooldown_ms > 0.0 {
            self.reattack_cooldown_ms = (self.reattack_cooldown_ms - dt_ms).max(0.0);
        }

        let open_db = settings.open_db;
        let close_db = open_db - 6.0;

        // 1. Dual-threshold RMS noise gate with hold timer
        if !self.gate_open {
            if rms_db >= open_db && !is_unvoiced_transient {
                self.gate_open = true;
                self.hold_elapsed_ms = 0.0;
            }
        } else if rms_db < close_db {
            self.hold_elapsed_ms += dt_ms;
            if self.hold_elapsed_ms >= settings.hold_ms {
                self.flush(settings.channel, out);
                self.last_rms_db = rms_db;
                return;
            }
        } else {
            self.hold_elapsed_ms = 0.0;
        }

        if !self.gate_open {
            self.last_rms_db = rms_db;
            return;
        }

        // 2. If pitch is absent or low-confidence during an active note, hold briefly until gate closes
        let Some(hz) = pitch_hz.filter(|_| confidence >= 0.62 && !is_unvoiced_transient) else {
            self.last_rms_db = rms_db;
            return;
        };

        let raw_midi = hz_to_midi(hz)
            + (settings.octave_shift as f32) * 12.0
            + settings.comfort_offset_semitones;
        let smoothed_midi = self.smooth_pitch_median(raw_midi);
        let quantized = quantize_to_scale(
            smoothed_midi,
            &settings.scale_mask,
            settings.min_note,
            settings.max_note,
        );

        // 3. Scale-aware midpoint hysteresis:
        // Holds current note across semitone/wide-scale boundaries until the new note is clearly closer by `margin`.
        let target_note = if let Some(curr) = self.active_root {
            if quantized == curr {
                curr
            } else {
                let d_curr = (smoothed_midi - curr as f32).abs();
                let d_new = (smoothed_midi - quantized as f32).abs();
                let margin = (settings.note_lock_semitones * 0.55).clamp(0.10, 0.70);
                if d_curr < settings.note_lock_semitones || (d_new + margin >= d_curr) {
                    curr
                } else {
                    quantized
                }
            }
        } else {
            quantized
        };

        // 4. Note transition & scoop filter
        let velocity = Self::rms_db_to_velocity(rms_db, open_db, settings.fixed_velocity);
        self.last_velocity = velocity;
        let sudden_loud_reattack = matches!(settings.trigger_mode, TriggerMode::Retrigger)
            && self.active_root == Some(target_note)
            && (rms_db - self.last_rms_db) > 9.5
            && rms_db > (open_db + 8.0)
            && self.reattack_cooldown_ms <= 0.0;

        if self.active_root != Some(target_note) || sudden_loud_reattack {
            if sudden_loud_reattack {
                self.trigger_notes(target_note, velocity, settings, true, out);
                self.reattack_cooldown_ms = 90.0;
            } else if self.candidate_note == Some(target_note) {
                self.candidate_elapsed_ms += dt_ms;
                if self.candidate_elapsed_ms >= settings.scoop_filter_ms {
                    let force_retrigger = matches!(settings.trigger_mode, TriggerMode::Retrigger);
                    self.trigger_notes(target_note, velocity, settings, force_retrigger, out);
                    self.candidate_note = None;
                    self.candidate_elapsed_ms = 0.0;
                }
            } else {
                self.candidate_note = Some(target_note);
                // First frame already counts toward stabilization
                self.candidate_elapsed_ms = dt_ms;
                if self.candidate_elapsed_ms >= settings.scoop_filter_ms {
                    let force_retrigger = matches!(settings.trigger_mode, TriggerMode::Retrigger);
                    self.trigger_notes(target_note, velocity, settings, force_retrigger, out);
                    self.candidate_note = None;
                    self.candidate_elapsed_ms = 0.0;
                }
            }
        } else {
            self.candidate_note = None;
            self.candidate_elapsed_ms = 0.0;
        }

        // 5. Expressive Pitch Bend (uses smoothed pitch so jitter doesn't wobble)
        if let Some(root) = self.active_root {
            let bend = self.compute_pitch_bend(smoothed_midi, root, settings);
            if bend != self.last_bend_value {
                self.last_bend_value = bend;
                out.push(MidiAction::PitchBend {
                    channel: settings.channel,
                    value: bend,
                });
            }
        }

        self.last_rms_db = rms_db;
    }

    fn trigger_notes(
        &mut self,
        root: u8,
        velocity: u8,
        settings: &StateMachineSettings,
        force_note_off_first: bool,
        out: &mut Vec<MidiAction>,
    ) {
        let new_notes = build_chord(root, settings.chord_mode, &settings.scale_mask);

        if force_note_off_first || matches!(settings.trigger_mode, TriggerMode::Retrigger) {
            for (ch, n) in self.active_notes.drain(..) {
                out.push(MidiAction::NoteOff {
                    channel: ch,
                    note: n,
                });
            }
            for &n in &new_notes {
                out.push(MidiAction::NoteOn {
                    channel: settings.channel,
                    note: n,
                    velocity,
                });
                self.active_notes.push((settings.channel, n));
            }
        } else {
            // Legato: turn on new notes before turning off obsolete notes so mono synths glide cleanly
            let mut next_active = Vec::with_capacity(new_notes.len());
            for &n in &new_notes {
                let already_on = self
                    .active_notes
                    .iter()
                    .any(|&(ch, old_n)| ch == settings.channel && old_n == n);
                if !already_on {
                    out.push(MidiAction::NoteOn {
                        channel: settings.channel,
                        note: n,
                        velocity,
                    });
                }
                next_active.push((settings.channel, n));
            }
            for &(ch, old_n) in &self.active_notes {
                if ch != settings.channel || !new_notes.contains(&old_n) {
                    out.push(MidiAction::NoteOff {
                        channel: ch,
                        note: old_n,
                    });
                }
            }
            self.active_notes = next_active;
        }

        self.active_root = Some(root);
    }

    fn compute_pitch_bend(
        &self,
        raw_midi: f32,
        active_root: u8,
        settings: &StateMachineSettings,
    ) -> u16 {
        let range = settings.bend_range_semitones.max(1) as f32;
        let diff_semis = raw_midi - active_root as f32;

        match settings.bend_mode {
            PitchBendMode::Off => 8192,
            PitchBendMode::Continuous => {
                let norm = (diff_semis / range).clamp(-1.0, 1.0);
                (8192.0 + norm * 8191.0).round().clamp(0.0, 16383.0) as u16
            }
            PitchBendMode::Natural => {
                let dz_semis = (settings.bend_deadzone_cents / 100.0).max(0.0);
                let abs_diff = diff_semis.abs();
                // Keep Natural pitch bend gently in-key (<= 0.40 semitones) so vibrato stays musical
                // and reset toward center if raw voice is sitting far in a wide scale gap.
                if abs_diff <= dz_semis || abs_diff > 0.70 {
                    8192
                } else {
                    let excess = (abs_diff - dz_semis).min(0.40);
                    let shifted = excess * diff_semis.signum();
                    let norm = (shifted / range).clamp(-1.0, 1.0);
                    (8192.0 + norm * 8191.0).round().clamp(0.0, 16383.0) as u16
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::theory::{build_scale_mask, midi_to_hz, Key, ScaleKind};

    #[test]
    fn scoop_filter_prevents_stray_attack_note() {
        let mut sm = MidiStateMachine::new();
        let mut settings = StateMachineSettings::default();
        settings.scoop_filter_ms = 20.0;
        settings.scale_mask = build_scale_mask(Key::C, ScaleKind::Chromatic);

        let mut actions = Vec::new();
        // Single 5.3ms frame at C4 (scoop) followed immediately by E4 held for 30ms
        sm.process_frame(
            5.33,
            -24.0,
            Some(midi_to_hz(60.0)),
            0.95,
            false,
            &settings,
            &mut actions,
        );
        assert!(
            actions.is_empty(),
            "scoop frame should not trigger immediately"
        );

        for _ in 0..5 {
            sm.process_frame(
                5.33,
                -22.0,
                Some(midi_to_hz(64.0)),
                0.96,
                false,
                &settings,
                &mut actions,
            );
        }

        let note_ons: Vec<u8> = actions
            .iter()
            .filter_map(|a| match a {
                MidiAction::NoteOn { note, .. } => Some(*note),
                _ => None,
            })
            .collect();
        assert_eq!(note_ons, vec![64]);
    }

    #[test]
    fn vibrato_hysteresis_holds_note() {
        let mut sm = MidiStateMachine::new();
        let mut settings = StateMachineSettings::default();
        settings.scoop_filter_ms = 10.0;
        settings.note_lock_semitones = 0.65;
        settings.scale_mask = build_scale_mask(Key::C, ScaleKind::Chromatic);

        let mut actions = Vec::new();
        // Establish A4 (69)
        for _ in 0..4 {
            sm.process_frame(
                5.33,
                -22.0,
                Some(midi_to_hz(69.0)),
                0.95,
                false,
                &settings,
                &mut actions,
            );
        }
        actions.clear();

        // Vibrato swinging +/- 58 cents (past 0.50 semitone boundary, but inside 0.65 lock)
        for &offset in &[-0.58_f32, 0.58, -0.55, 0.55] {
            sm.process_frame(
                5.33,
                -22.0,
                Some(midi_to_hz(69.0 + offset)),
                0.95,
                false,
                &settings,
                &mut actions,
            );
        }
        let note_changes = actions
            .iter()
            .filter(|a| matches!(a, MidiAction::NoteOn { .. } | MidiAction::NoteOff { .. }))
            .count();
        assert_eq!(note_changes, 0, "vibrato should not retrigger notes");
    }

    #[test]
    fn flush_cleans_up_all_chord_notes_zero_stuck_notes() {
        let mut sm = MidiStateMachine::new();
        let mut settings = StateMachineSettings::default();
        settings.scoop_filter_ms = 5.0;
        settings.chord_mode = ChordMode::Triad;
        settings.scale_mask = build_scale_mask(Key::C, ScaleKind::Major);

        let mut actions = Vec::new();
        for _ in 0..3 {
            sm.process_frame(
                5.33,
                -20.0,
                Some(midi_to_hz(60.0)),
                0.96,
                false,
                &settings,
                &mut actions,
            );
        }
        assert_eq!(sm.active_notes().len(), 3);

        actions.clear();
        sm.flush(0, &mut actions);
        assert!(sm.active_notes().is_empty());

        let offs: Vec<u8> = actions
            .iter()
            .filter_map(|a| match a {
                MidiAction::NoteOff { note, .. } => Some(*note),
                _ => None,
            })
            .collect();
        assert_eq!(offs.len(), 3);
    }

    #[test]
    fn midpoint_hysteresis_prevents_pentatonic_flutter() {
        let mut sm = MidiStateMachine::new();
        let mut settings = StateMachineSettings::default();
        settings.scoop_filter_ms = 5.0;
        settings.note_lock_semitones = 0.72;
        settings.scale_mask = build_scale_mask(Key::C, ScaleKind::PentatonicMinor); // C(60), Eb(63), F(65)

        let mut actions = Vec::new();
        for _ in 0..5 {
            sm.process_frame(
                5.33,
                -22.0,
                Some(midi_to_hz(60.0)),
                0.96,
                false,
                &settings,
                &mut actions,
            );
        }
        assert_eq!(sm.active_root(), Some(60));
        actions.clear();

        // Wobble across the 1.5-semitone midpoint between C4 (60) and Eb4 (63): 61.4 -> 61.6 -> 61.4
        for &m in &[61.4_f32, 61.6, 61.4, 61.6, 61.5] {
            sm.process_frame(
                5.33,
                -22.0,
                Some(midi_to_hz(m)),
                0.96,
                false,
                &settings,
                &mut actions,
            );
        }
        assert_eq!(
            sm.active_root(),
            Some(60),
            "should hold C4 across wide pentatonic midpoint wobble"
        );
    }

    #[test]
    fn natural_pitch_bend_clamped_in_key() {
        let mut sm = MidiStateMachine::new();
        let mut settings = StateMachineSettings::default();
        settings.scoop_filter_ms = 5.0;
        settings.bend_mode = PitchBendMode::Natural;
        settings.bend_range_semitones = 2;
        settings.bend_deadzone_cents = 20.0;
        settings.scale_mask = build_scale_mask(Key::C, ScaleKind::PentatonicMinor);

        let mut actions = Vec::new();
        for _ in 0..5 {
            sm.process_frame(
                5.33,
                -22.0,
                Some(midi_to_hz(60.0)),
                0.96,
                false,
                &settings,
                &mut actions,
            );
        }
        actions.clear();

        // Sing 1.1 semitones above C4 (sitting in the wide scale gap) -> bend should stay centered (8192)
        for _ in 0..5 {
            sm.process_frame(
                5.33,
                -22.0,
                Some(midi_to_hz(61.1)),
                0.96,
                false,
                &settings,
                &mut actions,
            );
        }
        let max_bend_dev = actions
            .iter()
            .filter_map(|a| match a {
                MidiAction::PitchBend { value, .. } => Some((*value as i32 - 8192).abs()),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        // At 2-semitone range, 0.40 semitones = 1638 bend units max
        assert!(
            max_bend_dev <= 1650,
            "bend deviation too large: {max_bend_dev}"
        );
    }
}
