use std::f32::consts::PI;

/// Second-order Butterworth high-pass biquad to strip sub-70 Hz mic rumble, breath thumps, and DC.
pub struct HighPassFilter {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl HighPassFilter {
    pub fn new(sample_rate: f32, cutoff_hz: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let fc = cutoff_hz.clamp(20.0, sr * 0.4);
        let w0 = 2.0 * PI * fc / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let q = std::f32::consts::FRAC_1_SQRT_2;
        let alpha = sin_w0 / (2.0 * q);
        let a0 = 1.0 + alpha;

        Self {
            b0: ((1.0 + cos_w0) * 0.5) / a0,
            b1: (-(1.0 + cos_w0)) / a0,
            b2: ((1.0 + cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PitchResult {
    pub hz: Option<f32>,
    pub confidence: f32,
}

/// Real-time YIN pitch estimator with parabolic sub-sample interpolation and octave-jump guard.
pub struct YinPitchTracker {
    sample_rate: f32,
    window_size: usize,
    tau_min: usize,
    tau_max: usize,
    threshold: f32,
    diff: Vec<f32>,
    cmnd: Vec<f32>,
    last_stable_hz: Option<f32>,
    octave_jump_candidate: Option<f32>,
    octave_jump_count: u8,
}

impl YinPitchTracker {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        // ~32ms window at 48kHz (1536 samples) supports down to ~65 Hz with 2 full periods.
        let window_size = ((sr * 0.032).round() as usize).clamp(512, 4096);
        let half = window_size / 2;
        let tau_min = ((sr / 1200.0).floor() as usize).max(4);
        let tau_max = ((sr / 62.0).ceil() as usize).min(half - 2);

        Self {
            sample_rate: sr,
            window_size,
            tau_min,
            tau_max,
            threshold: 0.16,
            diff: vec![0.0; half],
            cmnd: vec![0.0; half],
            last_stable_hz: None,
            octave_jump_candidate: None,
            octave_jump_count: 0,
        }
    }

    pub fn window_size(&self) -> usize {
        self.window_size
    }

    pub fn reset_stability(&mut self) {
        self.last_stable_hz = None;
        self.octave_jump_candidate = None;
        self.octave_jump_count = 0;
    }

    /// Analyze a slice of at least `self.window_size()` samples (most recent audio at the end).
    pub fn detect(&mut self, samples: &[f32]) -> PitchResult {
        if samples.len() < self.window_size {
            return PitchResult::default();
        }
        let buf = &samples[samples.len() - self.window_size..];
        let half = self.window_size / 2;

        // 1. Difference function d(tau)
        self.diff[0] = 0.0;
        for tau in 1..=self.tau_max {
            let mut sum = 0.0f32;
            for i in 0..half {
                let delta = buf[i] - buf[i + tau];
                sum += delta * delta;
            }
            self.diff[tau] = sum;
        }

        // 2. Cumulative mean normalized difference function d'(tau)
        self.cmnd[0] = 1.0;
        let mut running_sum = 0.0f32;
        for tau in 1..=self.tau_max {
            running_sum += self.diff[tau];
            if running_sum > 1e-12 {
                self.cmnd[tau] = self.diff[tau] * (tau as f32) / running_sum;
            } else {
                self.cmnd[tau] = 1.0;
            }
        }

        // 3. Absolute threshold search: pick the first dip below threshold, then walk to local minimum
        let mut tau_found: Option<usize> = None;
        let mut tau = self.tau_min;
        while tau < self.tau_max {
            if self.cmnd[tau] < self.threshold {
                while tau + 1 <= self.tau_max && self.cmnd[tau + 1] < self.cmnd[tau] {
                    tau += 1;
                }
                tau_found = Some(tau);
                break;
            }
            tau += 1;
        }

        // Fallback: global minimum if nothing crossed strict threshold (still needs decent confidence)
        let (best_tau, cmnd_val) = if let Some(t) = tau_found {
            (t, self.cmnd[t])
        } else {
            let mut min_t = self.tau_min;
            let mut min_v = self.cmnd[self.tau_min];
            for t in (self.tau_min + 1)..=self.tau_max {
                if self.cmnd[t] < min_v {
                    min_v = self.cmnd[t];
                    min_t = t;
                }
            }
            if min_v > 0.34 {
                self.octave_jump_count = 0;
                return PitchResult {
                    hz: None,
                    confidence: (1.0 - min_v).clamp(0.0, 1.0),
                };
            }
            (min_t, min_v)
        };

        // 4. Parabolic interpolation around best_tau for sub-cent frequency precision
        let better_tau = if best_tau > 1 && best_tau + 1 <= self.tau_max {
            let s0 = self.cmnd[best_tau - 1];
            let s1 = self.cmnd[best_tau];
            let s2 = self.cmnd[best_tau + 1];
            let denom = 2.0 * (s0 - 2.0 * s1 + s2);
            if denom.abs() > 1e-9 {
                let shift = (s0 - s2) / denom;
                best_tau as f32 + shift.clamp(-0.5, 0.5)
            } else {
                best_tau as f32
            }
        } else {
            best_tau as f32
        };

        let raw_hz = self.sample_rate / better_tau;
        let confidence = (1.0 - cmnd_val).clamp(0.0, 1.0);

        if !(55.0..=1400.0).contains(&raw_hz) {
            return PitchResult {
                hz: None,
                confidence,
            };
        }

        // 5. Octave-jump guard: ignore brief single-frame ±12 semitone glitches
        let stabilized_hz = if let Some(prev) = self.last_stable_hz {
            let ratio = raw_hz / prev;
            let is_octave_up = (ratio - 2.0).abs() < 0.16;
            let is_octave_down = (ratio - 0.5).abs() < 0.08;
            if is_octave_up || is_octave_down {
                let same_cand = self
                    .octave_jump_candidate
                    .map(|c| (raw_hz / c - 1.0).abs() < 0.08)
                    .unwrap_or(false);
                if same_cand {
                    self.octave_jump_count += 1;
                } else {
                    self.octave_jump_candidate = Some(raw_hz);
                    self.octave_jump_count = 1;
                }

                if self.octave_jump_count >= 3 {
                    self.last_stable_hz = Some(raw_hz);
                    self.octave_jump_count = 0;
                    self.octave_jump_candidate = None;
                    raw_hz
                } else {
                    // Hold previous stable pitch during glitch frame
                    prev
                }
            } else {
                self.octave_jump_count = 0;
                self.octave_jump_candidate = None;
                self.last_stable_hz = Some(raw_hz);
                raw_hz
            }
        } else {
            self.last_stable_hz = Some(raw_hz);
            raw_hz
        };

        PitchResult {
            hz: Some(stabilized_hz),
            confidence,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::theory::hz_to_midi;

    fn sine_wave(hz: f32, sr: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| (2.0 * PI * hz * i as f32 / sr).sin() * 0.5)
            .collect()
    }

    #[test]
    fn yin_accuracy_across_vocal_range() {
        let sr = 48000.0;
        let mut yin = YinPitchTracker::new(sr);
        let test_freqs = [98.0_f32, 146.83, 220.0, 329.63, 440.0, 659.25];

        for &f in &test_freqs {
            yin.reset_stability();
            let buf = sine_wave(f, sr, yin.window_size());
            let res = yin.detect(&buf);
            let detected = res.hz.expect("should detect pitch");
            let cents_err = (hz_to_midi(detected) - hz_to_midi(f)).abs() * 100.0;
            assert!(
                cents_err < 5.0,
                "freq {f} detected {detected} (err {cents_err:.2} cents)"
            );
            assert!(res.confidence > 0.9, "low confidence {}", res.confidence);
        }
    }

    #[test]
    fn yin_rejects_single_frame_octave_glitch() {
        let sr = 48000.0;
        let mut yin = YinPitchTracker::new(sr);
        let a3 = sine_wave(220.0, sr, yin.window_size());
        let a4 = sine_wave(440.0, sr, yin.window_size());

        let r1 = yin.detect(&a3);
        assert!((r1.hz.unwrap() - 220.0).abs() < 2.0);

        // One frame at octave up should be suppressed to ~220 Hz
        let r2 = yin.detect(&a4);
        assert!((r2.hz.unwrap() - 220.0).abs() < 2.0);

        // Two more consecutive frames at 440 Hz should accept intentional octave jump
        let _ = yin.detect(&a4);
        let r4 = yin.detect(&a4);
        assert!((r4.hz.unwrap() - 440.0).abs() < 3.0);
    }
}
