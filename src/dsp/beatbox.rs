use rustfft::{num_complex::Complex, Fft, FftPlanner};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::sync::Arc;

pub const FEATURE_DIM: usize = 10;
pub const NUM_PADS: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrumPadConfig {
    pub name: String,
    pub midi_note: u8,
    pub centroid: [f32; FEATURE_DIM],
    pub calibrated: bool,
}

pub fn default_drum_pads() -> [DrumPadConfig; NUM_PADS] {
    [
        DrumPadConfig {
            name: "Kick".to_string(),
            midi_note: 36,
            // Strong low bands (60-350 Hz), low ZCR, low centroid, low flatness
            centroid: [0.68, 0.56, 0.16, 0.05, 0.02, 0.01, 0.06, 0.06, 0.18, 0.03],
            calibrated: false,
        },
        DrumPadConfig {
            name: "Snare".to_string(),
            midi_note: 38,
            // Mid punch + upper snap (350-5000 Hz), moderate ZCR & flatness
            centroid: [0.16, 0.30, 0.52, 0.54, 0.42, 0.22, 0.34, 0.36, 0.48, 0.45],
            calibrated: false,
        },
        DrumPadConfig {
            name: "Hi-Hat".to_string(),
            midi_note: 42,
            // Dominant high bands (2.2-12 kHz), high ZCR, high centroid, noise-like flatness
            centroid: [0.02, 0.04, 0.10, 0.28, 0.58, 0.72, 0.78, 0.76, 0.78, 0.92],
            calibrated: false,
        },
        DrumPadConfig {
            name: "Clap".to_string(),
            midi_note: 39,
            // Bright upper-mid crack (900-5000 Hz), distinct from Hi-Hat's 5-12 kHz sizzle
            centroid: [0.06, 0.14, 0.36, 0.64, 0.56, 0.28, 0.52, 0.48, 0.62, 0.68],
            calibrated: false,
        },
    ]
}

#[derive(Debug, Clone)]
pub struct BeatboxTriggerEvent {
    pub pad_index: usize,
    pub midi_note: u8,
    pub velocity: u8,
    pub is_training_sample: bool,
    pub training_count: u8,
}

pub struct BeatboxDetector {
    sample_rate: f32,
    fft_size: usize,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    scratch: Vec<Complex<f32>>,
    fast_env: f32,
    slow_env: f32,
    cooldown_remaining_ms: f32,
    pending_classify_delay_hops: u8,
    pending_peak_rms: f32,
    pub training_pad: Option<usize>,
    pub training_samples: Vec<[f32; FEATURE_DIM]>,
}

impl BeatboxDetector {
    pub fn new(sample_rate: f32) -> Self {
        let fft_size = 512;
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(fft_size);
        let window: Vec<f32> = (0..fft_size)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (fft_size - 1) as f32).cos()))
            .collect();

        Self {
            sample_rate: sample_rate.max(8000.0),
            fft_size,
            fft,
            window,
            scratch: vec![Complex::new(0.0, 0.0); fft_size],
            fast_env: 0.0,
            slow_env: 1e-4,
            cooldown_remaining_ms: 0.0,
            pending_classify_delay_hops: 0,
            pending_peak_rms: 0.0,
            training_pad: None,
            training_samples: Vec::with_capacity(5),
        }
    }

    pub fn start_training(&mut self, pad_index: usize) {
        if pad_index < NUM_PADS {
            self.training_pad = Some(pad_index);
            self.training_samples.clear();
        }
    }

    pub fn cancel_training(&mut self) {
        self.training_pad = None;
        self.training_samples.clear();
    }

    /// Process one hop of new audio and the trailing ring buffer (len >= 512).
    /// Returns `(is_unvoiced_transient, Option<BeatboxTriggerEvent>)`.
    pub fn process_hop(
        &mut self,
        hop: &[f32],
        history: &[f32],
        dt_ms: f32,
        enabled: bool,
        sensitivity: f32,
        cooldown_ms: f32,
        gate_open_db: f32,
        pads: &mut [DrumPadConfig; NUM_PADS],
    ) -> (bool, Option<BeatboxTriggerEvent>) {
        if self.cooldown_remaining_ms > 0.0 {
            self.cooldown_remaining_ms = (self.cooldown_remaining_ms - dt_ms).max(0.0);
        }

        // Compute hop RMS
        let mut sum_sq = 0.0f32;
        for &s in hop {
            sum_sq += s * s;
        }
        let hop_rms = (sum_sq / hop.len().max(1) as f32).sqrt();

        // Update dual envelopes
        self.fast_env = 0.65 * hop_rms + 0.35 * self.fast_env;
        self.slow_env = 0.08 * hop_rms + 0.92 * self.slow_env;

        let min_rms = 10.0_f32.powf((gate_open_db - 4.0) / 20.0).max(0.0025);
        // sensitivity in 0.0..=1.0 -> higher sensitivity = lower ratio threshold
        let ratio_thresh = 2.6 - sensitivity.clamp(0.0, 1.0) * 1.25; // 2.6 down to 1.35

        let onset_spike =
            self.fast_env > min_rms && (self.fast_env / (self.slow_env + 1e-5)) > ratio_thresh;

        let mut is_transient = onset_spike;

        if self.pending_classify_delay_hops > 0 {
            if !enabled && self.training_pad.is_none() {
                self.pending_classify_delay_hops = 0;
                return (false, None);
            }
            self.pending_peak_rms = self.pending_peak_rms.max(hop_rms);
            self.pending_classify_delay_hops -= 1;
            is_transient = true;
            if self.pending_classify_delay_hops == 0 && history.len() >= self.fft_size {
                let feats = self.extract_features(&history[history.len() - self.fft_size..]);
                let velocity = (((self.pending_peak_rms.max(1e-5).log10() * 20.0) - gate_open_db)
                    / 32.0)
                    .clamp(0.0, 1.0);
                let vel_u8 = (48.0 + velocity * 79.0).round().clamp(1.0, 127.0) as u8;

                // If we are calibrating a pad, record this sample
                if let Some(train_idx) = self.training_pad {
                    self.training_samples.push(feats);
                    let count = self.training_samples.len() as u8;
                    if self.training_samples.len() >= 5 {
                        let mut mean = [0.0f32; FEATURE_DIM];
                        for sample in &self.training_samples {
                            for d in 0..FEATURE_DIM {
                                mean[d] += sample[d] / self.training_samples.len() as f32;
                            }
                        }
                        pads[train_idx].centroid = mean;
                        pads[train_idx].calibrated = true;
                        self.training_pad = None;
                        self.training_samples.clear();
                    }
                    return (
                        true,
                        Some(BeatboxTriggerEvent {
                            pad_index: train_idx,
                            midi_note: pads[train_idx].midi_note,
                            velocity: vel_u8,
                            is_training_sample: true,
                            training_count: count,
                        }),
                    );
                }

                if enabled {
                    let pad_idx = Self::classify(&feats, pads);
                    return (
                        true,
                        Some(BeatboxTriggerEvent {
                            pad_index: pad_idx,
                            midi_note: pads[pad_idx].midi_note,
                            velocity: vel_u8,
                            is_training_sample: false,
                            training_count: 0,
                        }),
                    );
                }
            }
            return (is_transient, None);
        }

        if (enabled || self.training_pad.is_some())
            && onset_spike
            && self.cooldown_remaining_ms <= 0.0
        {
            self.cooldown_remaining_ms = cooldown_ms.max(45.0);
            // Wait 3 hops (~16ms @ 48kHz) so YIN can confirm voiced singing vs percussive beatbox
            self.pending_classify_delay_hops = 3;
            self.pending_peak_rms = hop_rms;
        }

        (is_transient, None)
    }

    pub fn extract_features(&mut self, slice: &[f32]) -> [f32; FEATURE_DIM] {
        let n = self.fft_size.min(slice.len());
        let mut zcr_count = 0usize;
        for i in 0..n {
            self.scratch[i] = Complex::new(slice[i] * self.window[i], 0.0);
            if i > 0 && ((slice[i] >= 0.0) != (slice[i - 1] >= 0.0)) {
                zcr_count += 1;
            }
        }
        for i in n..self.fft_size {
            self.scratch[i] = Complex::new(0.0, 0.0);
        }
        self.fft.process(&mut self.scratch);

        let zcr = (zcr_count as f32 / n.max(1) as f32 * 2.0).clamp(0.0, 1.0);
        let bin_hz = self.sample_rate / self.fft_size as f32;

        // 6 log-ish bands: [55..160, 160..380, 380..950, 950..2300, 2300..5200, 5200..12000]
        let band_edges = [55.0_f32, 160.0, 380.0, 950.0, 2300.0, 5200.0, 12000.0];
        let mut bands = [0.0f32; 6];
        let mut weighted_f = 0.0f32;
        let mut total_e = 1e-12f32;
        let mut log_mag_sum = 0.0f32;
        let mut mag_sum = 1e-12f32;
        let mut flat_bins = 0usize;

        for b in 1..(self.fft_size / 2) {
            let f = b as f32 * bin_hz;
            if !(55.0..=12000.0).contains(&f) {
                continue;
            }
            let power = self.scratch[b].norm_sqr();
            let mag = power.sqrt().max(1e-9);
            weighted_f += power * f;
            total_e += power;
            log_mag_sum += mag.ln();
            mag_sum += mag;
            flat_bins += 1;

            for k in 0..6 {
                if f >= band_edges[k] && f < band_edges[k + 1] {
                    bands[k] += power;
                    break;
                }
            }
        }

        // Convert band energies to sqrt (amplitude-like) and L2-normalize
        let mut l2 = 1e-12f32;
        for b in &mut bands {
            *b = b.sqrt();
            l2 += *b * *b;
        }
        let inv_l2 = 1.0 / l2.sqrt();
        for b in &mut bands {
            *b *= inv_l2;
        }

        let centroid = ((weighted_f / total_e) / 6500.0).clamp(0.0, 1.0);
        let geom_mean = if flat_bins > 0 {
            (log_mag_sum / flat_bins as f32).exp()
        } else {
            0.0
        };
        let arith_mean = if flat_bins > 0 {
            mag_sum / flat_bins as f32
        } else {
            1.0
        };
        let flatness = (geom_mean / arith_mean.max(1e-9)).clamp(0.0, 1.0);

        let low_e = bands[0] + bands[1];
        let high_e = bands[4] + bands[5];
        let hi_lo_ratio = (high_e / (low_e + high_e + 1e-6)).clamp(0.0, 1.0);

        [
            bands[0],
            bands[1],
            bands[2],
            bands[3],
            bands[4],
            bands[5],
            zcr,
            centroid,
            flatness,
            hi_lo_ratio,
        ]
    }

    pub fn classify(feats: &[f32; FEATURE_DIM], pads: &[DrumPadConfig; NUM_PADS]) -> usize {
        let mut best_idx = 0usize;
        let mut best_dist = f32::INFINITY;
        for (i, pad) in pads.iter().enumerate() {
            let mut dist = 0.0f32;
            for d in 0..FEATURE_DIM {
                let diff = feats[d] - pad.centroid[d];
                dist += diff * diff;
            }
            if dist < best_dist {
                best_dist = dist;
                best_idx = i;
            }
        }
        best_idx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_kick_and_hihat_bursts() {
        let sr = 48000.0;
        let mut det = BeatboxDetector::new(sr);
        let pads = default_drum_pads();

        // Synthetic kick: 85 Hz decaying thump
        let kick: Vec<f32> = (0..512)
            .map(|i| {
                let t = i as f32 / sr;
                (2.0 * PI * 85.0 * t).sin() * (-t * 15.0).exp() * 0.8
            })
            .collect();
        let kick_f = det.extract_features(&kick);
        assert_eq!(
            BeatboxDetector::classify(&kick_f, &pads),
            0,
            "expected Kick"
        );

        // Synthetic hi-hat: alternating high-frequency noise-like signal
        let mut rng_state = 1234567_u32;
        let hat: Vec<f32> = (0..512)
            .map(|i| {
                rng_state = rng_state.wrapping_mul(1664525).wrapping_add(1013904223);
                let n = ((rng_state >> 16) as f32 / 32768.0) - 1.0;
                // Emphasize high frequencies via simple differentiator
                if i % 2 == 0 {
                    n * 0.6
                } else {
                    -n * 0.6
                }
            })
            .collect();
        let hat_f = det.extract_features(&hat);
        assert_eq!(
            BeatboxDetector::classify(&hat_f, &pads),
            2,
            "expected Hi-Hat"
        );
    }

    #[test]
    fn onset_respects_cooldown() {
        let sr = 48000.0;
        let mut det = BeatboxDetector::new(sr);
        let mut pads = default_drum_pads();
        let mut history = vec![0.0f32; 1024];

        let loud_hop = vec![0.6f32; 256];
        let silent_hop = vec![0.0f32; 256];

        // Prime slow env low, then trigger 1 loud spike and advance through 3-hop classification window
        let mut ev1 = None;
        for _ in 0..4 {
            history.extend_from_slice(&loud_hop);
            let (_, ev) = det.process_hop(
                &loud_hop, &history, 5.33, true, 0.7, 120.0, -42.0, &mut pads,
            );
            if ev.is_some() {
                ev1 = ev;
            }
        }
        assert!(ev1.is_some(), "first transient should trigger");

        // Silence briefly then another loud burst within 120ms cooldown -> blocked
        for _ in 0..4 {
            history.extend_from_slice(&silent_hop);
            let _ = det.process_hop(
                &silent_hop,
                &history,
                5.33,
                true,
                0.7,
                120.0,
                -42.0,
                &mut pads,
            );
        }
        history.extend_from_slice(&loud_hop);
        let (_, ev2) = det.process_hop(
            &loud_hop, &history, 5.33, true, 0.7, 120.0, -42.0, &mut pads,
        );
        history.extend_from_slice(&loud_hop);
        let (_, ev3) = det.process_hop(
            &loud_hop, &history, 5.33, true, 0.7, 120.0, -42.0, &mut pads,
        );
        assert!(
            ev2.is_none() && ev3.is_none(),
            "cooldown should prevent double-trigger"
        );
    }
}
