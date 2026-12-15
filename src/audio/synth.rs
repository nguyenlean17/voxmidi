use std::f32::consts::PI;

use crate::dsp::theory::midi_to_hz;

#[derive(Debug, Clone, Copy)]
pub enum SynthCommand {
    NoteOn { note: u8, velocity: u8 },
    NoteOff { note: u8 },
    PitchBend { value: u16, range_semis: u8 },
    FilterNorm(f32),
    TriggerDrum { pad_index: usize, velocity: u8 },
    AllNotesOff,
    SetEnabled(bool),
    SetVolume(f32),
}

#[derive(Clone, Copy)]
struct SynthVoice {
    active: bool,
    releasing: bool,
    note: u8,
    phase_a: f32,
    phase_b: f32,
    phase_sub: f32,
    env: f32,
    vel_gain: f32,
}

impl Default for SynthVoice {
    fn default() -> Self {
        Self {
            active: false,
            releasing: false,
            note: 60,
            phase_a: 0.0,
            phase_b: 0.0,
            phase_sub: 0.0,
            env: 0.0,
            vel_gain: 0.0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct DrumVoice {
    active: bool,
    pad: usize,
    t: f32,
    phase: f32,
    gain: f32,
}

pub struct MonitorSynth {
    sample_rate: f32,
    enabled: bool,
    volume: f32,
    voices: [SynthVoice; 8],
    drums: [DrumVoice; 6],
    bend_semis: f32,
    filter_norm: f32,
    lp_y1: f32,
    lp_y2: f32,
    delay_buf: Vec<f32>,
    delay_idx: usize,
    rng: u32,
}

impl MonitorSynth {
    pub fn new(sample_rate: f32, enabled: bool, volume: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        // Pre-allocate ~220ms stereo/mono feedback delay line (zero runtime allocations)
        let delay_len = ((sr * 0.22).round() as usize).max(1024);
        Self {
            sample_rate: sr,
            enabled,
            volume: volume.clamp(0.0, 1.0),
            voices: [SynthVoice::default(); 8],
            drums: [DrumVoice::default(); 6],
            bend_semis: 0.0,
            filter_norm: 0.55,
            lp_y1: 0.0,
            lp_y2: 0.0,
            delay_buf: vec![0.0; delay_len],
            delay_idx: 0,
            rng: 0x1234_5678,
        }
    }

    pub fn apply(&mut self, cmd: SynthCommand) {
        match cmd {
            SynthCommand::SetEnabled(e) => {
                self.enabled = e;
                if !e {
                    self.all_notes_off();
                }
            }
            SynthCommand::SetVolume(v) => {
                self.volume = v.clamp(0.0, 1.0);
            }
            SynthCommand::FilterNorm(n) => {
                self.filter_norm = n.clamp(0.0, 1.0);
            }
            SynthCommand::PitchBend { value, range_semis } => {
                let norm = (value as f32 - 8192.0) / 8192.0;
                self.bend_semis = norm * (range_semis.max(1) as f32);
            }
            SynthCommand::NoteOn { note, velocity } => {
                let vel_gain = (velocity as f32 / 127.0).clamp(0.15, 1.0);
                let mut slot = self.voices.iter().position(|v| v.active && v.note == note);
                if slot.is_none() {
                    slot = self.voices.iter().position(|v| !v.active);
                }
                if slot.is_none() {
                    slot = self
                        .voices
                        .iter()
                        .enumerate()
                        .min_by(|a, b| a.1.env.partial_cmp(&b.1.env).unwrap())
                        .map(|(i, _)| i);
                }
                if let Some(idx) = slot {
                    self.voices[idx] = SynthVoice {
                        active: true,
                        releasing: false,
                        note,
                        phase_a: self.voices[idx].phase_a,
                        phase_b: self.voices[idx].phase_b,
                        phase_sub: self.voices[idx].phase_sub,
                        env: self.voices[idx].env.max(0.03),
                        vel_gain,
                    };
                }
            }
            SynthCommand::NoteOff { note } => {
                for v in &mut self.voices {
                    if v.active && v.note == note {
                        v.releasing = true;
                    }
                }
            }
            SynthCommand::TriggerDrum {
                pad_index,
                velocity,
            } => {
                let slot = self.drums.iter().position(|d| !d.active).unwrap_or(0);
                self.drums[slot] = DrumVoice {
                    active: true,
                    pad: pad_index,
                    t: 0.0,
                    phase: 0.0,
                    gain: (velocity as f32 / 127.0).clamp(0.15, 1.0),
                };
            }
            SynthCommand::AllNotesOff => self.all_notes_off(),
        }
    }

    fn all_notes_off(&mut self) {
        for v in &mut self.voices {
            v.releasing = true;
        }
    }

    #[inline]
    fn next_noise(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        ((self.rng >> 16) as f32 / 32768.0) - 1.0
    }

    pub fn next_sample(&mut self) -> f32 {
        if !self.enabled || self.volume <= 0.001 {
            return 0.0;
        }

        let dt = 1.0 / self.sample_rate;
        let attack_step = dt / 0.012;
        let release_step = dt / 0.210;

        // Lush detuned dual-saw + warm sub oscillator mix
        let mut synth_mix = 0.0f32;
        for v in &mut self.voices {
            if !v.active {
                continue;
            }
            if v.releasing {
                v.env -= release_step;
                if v.env <= 0.0 {
                    v.active = false;
                    v.env = 0.0;
                    continue;
                }
            } else {
                v.env = (v.env + attack_step).min(1.0);
            }

            let base_hz = midi_to_hz(v.note as f32 + self.bend_semis);
            let hz_a = base_hz * 0.9965; // ~ -6 cents
            let hz_b = base_hz * 1.0035; // ~ +6 cents
            let hz_sub = base_hz * 0.5;

            v.phase_a = (v.phase_a + hz_a * dt).fract();
            v.phase_b = (v.phase_b + hz_b * dt).fract();
            v.phase_sub = (v.phase_sub + hz_sub * dt).fract();

            let saw_a = v.phase_a * 2.0 - 1.0;
            let saw_b = v.phase_b * 2.0 - 1.0;
            let sub = (v.phase_sub * 2.0 * PI).sin();
            synth_mix += (0.36 * saw_a + 0.36 * saw_b + 0.28 * sub) * v.env * v.vel_gain * 0.25;
        }

        // Smooth 2-pole resonant low-pass controlled by Vowel CC (warmer 320..5200 Hz sweep)
        let cutoff = 320.0 * (16.25_f32).powf(self.filter_norm);
        let g = (1.0 - (-2.0 * PI * cutoff / self.sample_rate).exp()).clamp(0.01, 0.72);
        let fb = 0.22 * (self.lp_y1 - self.lp_y2);
        self.lp_y1 += g * (synth_mix + fb - self.lp_y1);
        self.lp_y2 += g * (self.lp_y1 - self.lp_y2);
        let filtered_synth = self.lp_y2;

        // Subtle ambient feedback delay on synth voice (makes humming melodies & arps feel musical)
        let delayed = self.delay_buf[self.delay_idx];
        self.delay_buf[self.delay_idx] = (filtered_synth + delayed * 0.30).clamp(-1.5, 1.5);
        self.delay_idx = (self.delay_idx + 1) % self.delay_buf.len();
        let wet_synth = filtered_synth + delayed * 0.24;

        // Synthesized drum voices
        let mut drum_mix = 0.0f32;
        for i in 0..self.drums.len() {
            if !self.drums[i].active {
                continue;
            }
            let d = &mut self.drums[i];
            let t = d.t;
            let pad = d.pad;
            let gain = d.gain;
            d.t += dt;

            let out = match pad {
                0 => {
                    // 808 Kick
                    if t > 0.32 {
                        d.active = false;
                        0.0
                    } else {
                        let freq = 46.0 + 135.0 * (-t * 28.0).exp();
                        d.phase += 2.0 * PI * freq * dt;
                        d.phase.sin() * (-t * 10.5).exp() * 0.75
                    }
                }
                1 => {
                    // Snare
                    if t > 0.20 {
                        d.active = false;
                        0.0
                    } else {
                        let body = (2.0 * PI * 185.0 * t).sin() * (-t * 26.0).exp();
                        let noise = self.next_noise() * (-t * 18.0).exp();
                        (body * 0.45 + noise * 0.55) * 0.65
                    }
                }
                2 => {
                    // Crisp Hi-Hat
                    if t > 0.075 {
                        d.active = false;
                        0.0
                    } else {
                        let n = self.next_noise();
                        let metallic = (2.0 * PI * 6400.0 * t).sin() * 0.25;
                        (n * 0.8 + metallic) * (-t * 62.0).exp() * 0.48
                    }
                }
                _ => {
                    // Clap (triple burst + tail)
                    if t > 0.22 {
                        d.active = false;
                        0.0
                    } else {
                        let burst = if t < 0.036 {
                            let step = (t / 0.012).fract();
                            (1.0 - step).powf(2.0)
                        } else {
                            (-((t - 0.036) * 19.0)).exp()
                        };
                        self.next_noise() * burst * 0.62
                    }
                }
            };

            drum_mix += out * gain;
        }

        ((wet_synth + drum_mix) * self.volume).tanh()
    }
}
