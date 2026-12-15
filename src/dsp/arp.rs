use serde::{Deserialize, Serialize};

use crate::dsp::state_machine::MidiAction;
use crate::dsp::theory::{build_chord, ChordMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArpMode {
    Off,
    Up,
    Down,
    UpDown,
    ChordPulse,
    Random,
}

impl ArpMode {
    pub const ALL: [ArpMode; 6] = [
        ArpMode::Off,
        ArpMode::Up,
        ArpMode::Down,
        ArpMode::UpDown,
        ArpMode::ChordPulse,
        ArpMode::Random,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ArpMode::Off => "Off",
            ArpMode::Up => "Up",
            ArpMode::Down => "Down",
            ArpMode::UpDown => "Up/Down",
            ArpMode::ChordPulse => "Chord Pulse",
            ArpMode::Random => "Random",
        }
    }
}

impl Default for ArpMode {
    fn default() -> Self {
        ArpMode::Off
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArpRate {
    Quarter,
    Eighth,
    EighthTriplet,
    Sixteenth,
}

impl ArpRate {
    pub const ALL: [ArpRate; 4] = [
        ArpRate::Quarter,
        ArpRate::Eighth,
        ArpRate::EighthTriplet,
        ArpRate::Sixteenth,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ArpRate::Quarter => "1/4",
            ArpRate::Eighth => "1/8",
            ArpRate::EighthTriplet => "1/8T",
            ArpRate::Sixteenth => "1/16",
        }
    }

    pub fn step_ms(self, bpm: f32) -> f32 {
        let quarter_ms = 60_000.0 / bpm.clamp(50.0, 220.0);
        match self {
            ArpRate::Quarter => quarter_ms,
            ArpRate::Eighth => quarter_ms * 0.5,
            ArpRate::EighthTriplet => quarter_ms / 3.0,
            ArpRate::Sixteenth => quarter_ms * 0.25,
        }
    }
}

impl Default for ArpRate {
    fn default() -> Self {
        ArpRate::Eighth
    }
}

pub struct Arpeggiator {
    elapsed_ms: f32,
    step_index: usize,
    up_down_dir: i8,
    sounding: Vec<(u8, u8)>,
    gate_closed_this_step: bool,
    was_active: bool,
    rng: u32,
}

impl Arpeggiator {
    pub fn new() -> Self {
        Self {
            elapsed_ms: 0.0,
            step_index: 0,
            up_down_dir: 1,
            sounding: Vec::with_capacity(6),
            gate_closed_this_step: false,
            was_active: false,
            rng: 0x9E37_79B9,
        }
    }

    pub fn sounding_notes(&self) -> Vec<u8> {
        self.sounding.iter().map(|&(_, n)| n).collect()
    }

    pub fn flush(&mut self, out: &mut Vec<MidiAction>) {
        for (ch, note) in self.sounding.drain(..) {
            out.push(MidiAction::NoteOff { channel: ch, note });
        }
        self.elapsed_ms = 0.0;
        self.step_index = 0;
        self.up_down_dir = 1;
        self.gate_closed_this_step = false;
        self.was_active = false;
    }

    fn next_rand(&mut self, len: usize) -> usize {
        self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        ((self.rng >> 16) as usize) % len.max(1)
    }

    /// Process one hop frame when `mode != ArpMode::Off`.
    /// `held_pool` contains the currently held root/chord notes from the state machine.
    pub fn process(
        &mut self,
        dt_ms: f32,
        mode: ArpMode,
        rate: ArpRate,
        bpm: f32,
        gate_ratio: f32,
        channel: u8,
        velocity: u8,
        held_pool: &[u8],
        scale_mask: &[bool; 12],
        out: &mut Vec<MidiAction>,
    ) {
        if mode == ArpMode::Off || held_pool.is_empty() {
            if !self.sounding.is_empty() || self.was_active {
                self.flush(out);
            }
            return;
        }

        // Expand single-note pool to a diatonic triad so Arp always grooves even with Chords=Off
        let pool: Vec<u8> = if held_pool.len() == 1 {
            build_chord(held_pool[0], ChordMode::Triad, scale_mask)
        } else {
            let mut v = held_pool.to_vec();
            v.sort_unstable();
            v.dedup();
            v
        };

        let step_ms = rate.step_ms(bpm);
        let gate_ms = step_ms * gate_ratio.clamp(0.2, 0.95);

        // Trigger step 0 immediately on fresh voice onset for instant response
        if !self.was_active {
            self.was_active = true;
            self.elapsed_ms = 0.0;
            self.step_index = 0;
            self.up_down_dir = 1;
            self.gate_closed_this_step = false;
            self.trigger_step(mode, channel, velocity, &pool, out);
            return;
        }

        self.elapsed_ms += dt_ms;

        if !self.gate_closed_this_step && self.elapsed_ms >= gate_ms {
            for (ch, note) in self.sounding.drain(..) {
                out.push(MidiAction::NoteOff { channel: ch, note });
            }
            self.gate_closed_this_step = true;
        }

        if self.elapsed_ms >= step_ms {
            self.elapsed_ms -= step_ms;
            self.gate_closed_this_step = false;
            self.advance_step(mode, pool.len());
            self.trigger_step(mode, channel, velocity, &pool, out);
        }
    }

    fn advance_step(&mut self, mode: ArpMode, len: usize) {
        if len <= 1 {
            self.step_index = 0;
            return;
        }
        match mode {
            ArpMode::Off | ArpMode::ChordPulse => {
                self.step_index = 0;
            }
            ArpMode::Up => {
                self.step_index = (self.step_index + 1) % len;
            }
            ArpMode::Down => {
                self.step_index = (self.step_index + 1) % len;
            }
            ArpMode::UpDown => {
                let last = len - 1;
                if self.up_down_dir >= 0 {
                    if self.step_index >= last {
                        self.up_down_dir = -1;
                        self.step_index = last.saturating_sub(1);
                    } else {
                        self.step_index += 1;
                    }
                } else if self.step_index == 0 {
                    self.up_down_dir = 1;
                    self.step_index = 1.min(last);
                } else {
                    self.step_index -= 1;
                }
            }
            ArpMode::Random => {
                self.step_index = self.next_rand(len);
            }
        }
    }

    fn trigger_step(
        &mut self,
        mode: ArpMode,
        channel: u8,
        velocity: u8,
        pool: &[u8],
        out: &mut Vec<MidiAction>,
    ) {
        for (ch, note) in self.sounding.drain(..) {
            out.push(MidiAction::NoteOff { channel: ch, note });
        }
        if pool.is_empty() {
            return;
        }

        match mode {
            ArpMode::Off => {}
            ArpMode::ChordPulse => {
                for &note in pool {
                    out.push(MidiAction::NoteOn {
                        channel,
                        note,
                        velocity,
                    });
                    self.sounding.push((channel, note));
                }
            }
            ArpMode::Down => {
                let idx = pool.len() - 1 - (self.step_index % pool.len());
                let note = pool[idx];
                out.push(MidiAction::NoteOn {
                    channel,
                    note,
                    velocity,
                });
                self.sounding.push((channel, note));
            }
            ArpMode::Up | ArpMode::UpDown | ArpMode::Random => {
                let note = pool[self.step_index % pool.len()];
                out.push(MidiAction::NoteOn {
                    channel,
                    note,
                    velocity,
                });
                self.sounding.push((channel, note));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::theory::{build_scale_mask, Key, ScaleKind};

    #[test]
    fn arp_steps_and_flushes_zero_stuck_notes() {
        let mut arp = Arpeggiator::new();
        let mask = build_scale_mask(Key::C, ScaleKind::Major);
        let pool = vec![60u8, 64, 67];
        let mut out = Vec::new();

        // 120 BPM eighth note = 250ms per step. Step 0 fires immediately.
        arp.process(
            5.33,
            ArpMode::Up,
            ArpRate::Eighth,
            120.0,
            0.5,
            0,
            100,
            &pool,
            &mask,
            &mut out,
        );
        assert_eq!(arp.sounding_notes(), vec![60]);

        // Advance past gate (125ms) -> NoteOff, then past step (250ms) -> NoteOn(64)
        for _ in 0..48 {
            arp.process(
                5.33,
                ArpMode::Up,
                ArpRate::Eighth,
                120.0,
                0.5,
                0,
                100,
                &pool,
                &mask,
                &mut out,
            );
        }
        let note_ons: Vec<u8> = out
            .iter()
            .filter_map(|a| match a {
                MidiAction::NoteOn { note, .. } => Some(*note),
                _ => None,
            })
            .collect();
        assert!(
            note_ons.starts_with(&[60, 64]),
            "expected [60, 64, ...], got {:?}",
            note_ons
        );

        // Release voice -> must flush with zero stuck notes
        out.clear();
        arp.process(
            5.33,
            ArpMode::Up,
            ArpRate::Eighth,
            120.0,
            0.5,
            0,
            100,
            &[],
            &mask,
            &mut out,
        );
        assert!(arp.sounding_notes().is_empty());
    }
}
