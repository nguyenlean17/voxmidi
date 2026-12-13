use rustfft::{num_complex::Complex, Fft, FftPlanner};
use std::f32::consts::PI;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, Default)]
pub struct VowelTelemetry {
    /// 0.0 = back/dark ("OO"), 1.0 = front/bright ("EE")
    pub x: f32,
    /// 0.0 = closed ("OO"/"EE"), 1.0 = open ("AH")
    pub y: f32,
    pub cc_value: u8,
    pub env_cc_value: u8,
    pub label: &'static str,
}

pub struct FormantTracker {
    sample_rate: f32,
    fft_size: usize,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    scratch: Vec<Complex<f32>>,
    smooth_x: f32,
    smooth_y: f32,
    smooth_env: f32,
    last_vowel_cc: Option<u8>,
    last_env_cc: Option<u8>,
}

impl FormantTracker {
    pub fn new(sample_rate: f32) -> Self {
        let fft_size = 1024;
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
            smooth_x: 0.35,
            smooth_y: 0.35,
            smooth_env: 0.0,
            last_vowel_cc: None,
            last_env_cc: None,
        }
    }

    pub fn process(
        &mut self,
        samples: &[f32],
        gate_open: bool,
        rms_db: f32,
        open_db: f32,
        smoothing: f32,
        pitch_hz: Option<f32>,
    ) -> (VowelTelemetry, Option<u8>, Option<u8>) {
        if samples.len() < self.fft_size || !gate_open {
            // Gently decay envelope CC toward 0 when gate is closed
            self.smooth_env *= 0.85;
            let env_cc = (self.smooth_env * 127.0).round().clamp(0.0, 127.0) as u8;
            let emit_env = if self.last_env_cc != Some(env_cc) {
                self.last_env_cc = Some(env_cc);
                Some(env_cc)
            } else {
                None
            };
            return (
                VowelTelemetry {
                    x: self.smooth_x,
                    y: self.smooth_y,
                    cc_value: (self.smooth_x * 127.0).round().clamp(0.0, 127.0) as u8,
                    env_cc_value: env_cc,
                    label: Self::classify_label(self.smooth_x, self.smooth_y),
                },
                None,
                emit_env,
            );
        }

        let slice = &samples[samples.len() - self.fft_size..];
        for i in 0..self.fft_size {
            self.scratch[i] = Complex::new(slice[i] * self.window[i], 0.0);
        }
        self.fft.process(&mut self.scratch);

        let bin_hz = self.sample_rate / self.fft_size as f32;
        let max_bin = ((3600.0 / bin_hz).ceil() as usize).min(self.fft_size / 2 - 1);
        let min_bin = ((200.0 / bin_hz).floor() as usize).max(2);

        // Downweight fundamental bin vicinity so pitch changes affect vowel brightness less
        let f0 = pitch_hz.unwrap_or(0.0);

        let mut e_low_f1 = 1e-9_f32; // 220..520 Hz (OO/EE closed F1)
        let mut e_open_f1 = 1e-9_f32; // 550..1150 Hz (AH/OH open F1)
        let mut e_back = 1e-9_f32; // 300..1100 Hz (OO/OH F2)
        let mut e_front = 1e-9_f32; // 1550..3400 Hz (EH/EE F2/F3)
        let mut weighted_log_f = 0.0_f32;
        let mut total_energy = 1e-9_f32;

        for b in min_bin..=max_bin {
            let freq = b as f32 * bin_hz;
            let mut mag2 = self.scratch[b].norm_sqr();
            if f0 > 60.0 && (freq - f0).abs() < bin_hz * 1.6 {
                mag2 *= 0.25;
            }
            if (220.0..520.0).contains(&freq) {
                e_low_f1 += mag2;
            }
            if (550.0..=1150.0).contains(&freq) {
                e_open_f1 += mag2;
            }
            if (300.0..1100.0).contains(&freq) {
                e_back += mag2;
            }
            if (1550.0..=3400.0).contains(&freq) {
                e_front += mag2;
            }
            if (300.0..=3400.0).contains(&freq) {
                weighted_log_f += mag2 * freq.ln();
                total_energy += mag2;
            }
        }

        let centroid_hz = (weighted_log_f / total_energy).exp();
        let norm_centroid = ((centroid_hz - 420.0) / (2300.0 - 420.0)).clamp(0.0, 1.0);
        let front_ratio = (e_front / (e_back + e_front)).clamp(0.0, 1.0);
        // Combined frontness/brightness score ("OO" near 0 -> "EE" near 1)
        let raw_x =
            (0.58 * norm_centroid + 0.42 * (front_ratio * 2.2).clamp(0.0, 1.0)).clamp(0.0, 1.0);

        let open_ratio = (e_open_f1 / (e_low_f1 + e_open_f1)).clamp(0.0, 1.0);
        let raw_y = ((open_ratio - 0.15) / 0.72).clamp(0.0, 1.0);

        let alpha = (1.0 - smoothing.clamp(0.0, 0.94)).clamp(0.05, 1.0);
        self.smooth_x += alpha * (raw_x - self.smooth_x);
        self.smooth_y += alpha * (raw_y - self.smooth_y);

        let norm_env = ((rms_db - open_db) / 34.0).clamp(0.0, 1.0);
        self.smooth_env += 0.35 * (norm_env - self.smooth_env);

        let vowel_cc = (self.smooth_x * 127.0).round().clamp(0.0, 127.0) as u8;
        let env_cc = (self.smooth_env * 127.0).round().clamp(0.0, 127.0) as u8;

        let emit_vowel = if self.last_vowel_cc != Some(vowel_cc) {
            self.last_vowel_cc = Some(vowel_cc);
            Some(vowel_cc)
        } else {
            None
        };
        let emit_env = if self.last_env_cc != Some(env_cc) {
            self.last_env_cc = Some(env_cc);
            Some(env_cc)
        } else {
            None
        };

        let tel = VowelTelemetry {
            x: self.smooth_x,
            y: self.smooth_y,
            cc_value: vowel_cc,
            env_cc_value: env_cc,
            label: Self::classify_label(self.smooth_x, self.smooth_y),
        };
        (tel, emit_vowel, emit_env)
    }

    fn classify_label(x: f32, y: f32) -> &'static str {
        if x < 0.25 {
            if y > 0.55 {
                "OH"
            } else {
                "OO"
            }
        } else if x < 0.48 {
            if y > 0.52 {
                "AH"
            } else {
                "OH"
            }
        } else if x < 0.72 {
            if y > 0.58 {
                "AH"
            } else {
                "EH"
            }
        } else {
            "EE"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_formant(f1: f32, f2: f32, sr: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| {
                let t = i as f32 / sr;
                0.5 * (2.0 * PI * f1 * t).sin() + 0.4 * (2.0 * PI * f2 * t).sin()
            })
            .collect()
    }

    #[test]
    fn distinguishes_oo_from_ee_vowel() {
        let sr = 48000.0;
        let mut tracker = FormantTracker::new(sr);
        let oo = synth_formant(320.0, 780.0, sr, 1024);
        let ee = synth_formant(300.0, 2450.0, sr, 1024);

        let mut tel_oo = VowelTelemetry::default();
        for _ in 0..8 {
            tel_oo = tracker.process(&oo, true, -18.0, -42.0, 0.5, Some(150.0)).0;
        }
        let mut tel_ee = VowelTelemetry::default();
        for _ in 0..8 {
            tel_ee = tracker.process(&ee, true, -18.0, -42.0, 0.5, Some(150.0)).0;
        }

        assert!(
            tel_ee.x > tel_oo.x + 0.35,
            "expected EE ({}) >> OO ({})",
            tel_ee.x,
            tel_oo.x
        );
        assert!(tel_ee.cc_value > tel_oo.cc_value + 40);
    }
}
