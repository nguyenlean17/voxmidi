use serde::{Deserialize, Serialize};

pub const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Key {
    C = 0,
    Cs = 1,
    D = 2,
    Ds = 3,
    E = 4,
    F = 5,
    Fs = 6,
    G = 7,
    Gs = 8,
    A = 9,
    As = 10,
    B = 11,
}

impl Key {
    pub const ALL: [Key; 12] = [
        Key::C,
        Key::Cs,
        Key::D,
        Key::Ds,
        Key::E,
        Key::F,
        Key::Fs,
        Key::G,
        Key::Gs,
        Key::A,
        Key::As,
        Key::B,
    ];

    pub fn name(self) -> &'static str {
        NOTE_NAMES[self as usize]
    }

    pub fn semitone(self) -> u8 {
        self as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScaleKind {
    Chromatic,
    Major,
    NaturalMinor,
    HarmonicMinor,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    PentatonicMajor,
    PentatonicMinor,
    Blues,
    Custom,
}

impl ScaleKind {
    pub const ALL: [ScaleKind; 12] = [
        ScaleKind::Chromatic,
        ScaleKind::Major,
        ScaleKind::NaturalMinor,
        ScaleKind::HarmonicMinor,
        ScaleKind::Dorian,
        ScaleKind::Phrygian,
        ScaleKind::Lydian,
        ScaleKind::Mixolydian,
        ScaleKind::PentatonicMajor,
        ScaleKind::PentatonicMinor,
        ScaleKind::Blues,
        ScaleKind::Custom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ScaleKind::Chromatic => "Chromatic",
            ScaleKind::Major => "Major",
            ScaleKind::NaturalMinor => "Minor",
            ScaleKind::HarmonicMinor => "Harmonic Minor",
            ScaleKind::Dorian => "Dorian",
            ScaleKind::Phrygian => "Phrygian",
            ScaleKind::Lydian => "Lydian",
            ScaleKind::Mixolydian => "Mixolydian",
            ScaleKind::PentatonicMajor => "Pentatonic Maj",
            ScaleKind::PentatonicMinor => "Pentatonic Min",
            ScaleKind::Blues => "Blues",
            ScaleKind::Custom => "Custom",
        }
    }

    pub fn intervals(self) -> &'static [u8] {
        match self {
            ScaleKind::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            ScaleKind::Major => &[0, 2, 4, 5, 7, 9, 11],
            ScaleKind::NaturalMinor => &[0, 2, 3, 5, 7, 8, 10],
            ScaleKind::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            ScaleKind::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            ScaleKind::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            ScaleKind::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            ScaleKind::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            ScaleKind::PentatonicMajor => &[0, 2, 4, 7, 9],
            ScaleKind::PentatonicMinor => &[0, 3, 5, 7, 10],
            ScaleKind::Blues => &[0, 3, 5, 6, 7, 10],
            ScaleKind::Custom => &[0, 2, 4, 5, 7, 9, 11],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChordMode {
    Off,
    Octaves,
    Power,
    Triad,
    Seventh,
    Sus2,
    Sus4,
    OpenTriad,
}

impl ChordMode {
    pub const ALL: [ChordMode; 8] = [
        ChordMode::Off,
        ChordMode::Octaves,
        ChordMode::Power,
        ChordMode::Triad,
        ChordMode::Seventh,
        ChordMode::Sus2,
        ChordMode::Sus4,
        ChordMode::OpenTriad,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ChordMode::Off => "Off (Single)",
            ChordMode::Octaves => "Octaves",
            ChordMode::Power => "Power (1+5)",
            ChordMode::Triad => "Diatonic Triad",
            ChordMode::Seventh => "Diatonic 7th",
            ChordMode::Sus2 => "Sus2",
            ChordMode::Sus4 => "Sus4",
            ChordMode::OpenTriad => "Open Triad",
        }
    }
}

pub fn build_scale_mask(key: Key, scale: ScaleKind) -> [bool; 12] {
    let mut mask = [false; 12];
    let root = key.semitone();
    for &iv in scale.intervals() {
        mask[((root + iv) % 12) as usize] = true;
    }
    mask
}

#[inline]
pub fn hz_to_midi(hz: f32) -> f32 {
    if hz <= 1.0 {
        0.0
    } else {
        69.0 + 12.0 * (hz / 440.0).log2()
    }
}

#[inline]
pub fn midi_to_hz(midi: f32) -> f32 {
    440.0 * 2.0_f32.powf((midi - 69.0) / 12.0)
}

pub fn midi_to_note_name(note: u8) -> String {
    let pc = (note % 12) as usize;
    let octave = (note as i32 / 12) - 1;
    format!("{}{}", NOTE_NAMES[pc], octave)
}

/// Quantize a continuous MIDI pitch to the nearest enabled note in `mask` within `[min_note, max_note]`.
pub fn quantize_to_scale(float_midi: f32, mask: &[bool; 12], min_note: u8, max_note: u8) -> u8 {
    let lo = min_note.min(max_note).min(127);
    let hi = max_note.max(min_note).min(127);

    let has_any = mask.iter().any(|&v| v);
    if !has_any {
        return float_midi.round().clamp(lo as f32, hi as f32) as u8;
    }

    let mut best_note = float_midi.round().clamp(lo as f32, hi as f32) as u8;
    let mut best_dist = f32::INFINITY;

    for n in lo..=hi {
        if mask[(n % 12) as usize] {
            let d = (n as f32 - float_midi).abs();
            if d < best_dist {
                best_dist = d;
                best_note = n;
            }
        }
    }
    best_note
}

/// Step upward through the active scale mask by `steps` scale degrees from `root`.
fn step_in_scale(root: u8, steps: usize, mask: &[bool; 12]) -> Option<u8> {
    if steps == 0 {
        return Some(root);
    }
    let mut count = 0usize;
    for n in (root as u16 + 1)..=127 {
        if mask[(n % 12) as usize] {
            count += 1;
            if count == steps {
                return Some(n as u8);
            }
        }
    }
    None
}

/// Generate voiced MIDI notes for `root` given `mode` and active `mask`.
pub fn build_chord(root: u8, mode: ChordMode, mask: &[bool; 12]) -> Vec<u8> {
    let mut notes = Vec::with_capacity(4);
    notes.push(root);

    let active_count = mask.iter().filter(|&&b| b).count();
    let is_chromatic = active_count >= 11;

    match mode {
        ChordMode::Off => {}
        ChordMode::Octaves => {
            if let Some(oct) = root.checked_add(12).filter(|&n| n <= 127) {
                notes.push(oct);
            }
        }
        ChordMode::Power => {
            if let Some(fifth) = root.checked_add(7).filter(|&n| n <= 127) {
                notes.push(fifth);
            }
        }
        ChordMode::Triad => {
            if is_chromatic {
                // Major triad fallback on chromatic
                if let Some(n) = root.checked_add(4).filter(|&n| n <= 127) {
                    notes.push(n);
                }
                if let Some(n) = root.checked_add(7).filter(|&n| n <= 127) {
                    notes.push(n);
                }
            } else if active_count >= 3 {
                if let Some(third) = step_in_scale(root, 2, mask) {
                    notes.push(third);
                }
                if let Some(fifth) = step_in_scale(root, 4, mask) {
                    notes.push(fifth);
                }
            }
        }
        ChordMode::Seventh => {
            if is_chromatic {
                for iv in [4u8, 7, 11] {
                    if let Some(n) = root.checked_add(iv).filter(|&n| n <= 127) {
                        notes.push(n);
                    }
                }
            } else if active_count >= 4 {
                for deg in [2usize, 4, 6] {
                    if let Some(n) = step_in_scale(root, deg, mask) {
                        notes.push(n);
                    }
                }
            } else if active_count >= 3 {
                for deg in [2usize, 4] {
                    if let Some(n) = step_in_scale(root, deg, mask) {
                        notes.push(n);
                    }
                }
            }
        }
        ChordMode::Sus2 => {
            if is_chromatic || active_count < 3 {
                for iv in [2u8, 7] {
                    if let Some(n) = root.checked_add(iv).filter(|&n| n <= 127) {
                        notes.push(n);
                    }
                }
            } else {
                if let Some(second) = step_in_scale(root, 1, mask) {
                    notes.push(second);
                }
                if let Some(fifth) = step_in_scale(root, 4, mask) {
                    notes.push(fifth);
                }
            }
        }
        ChordMode::Sus4 => {
            if is_chromatic || active_count < 3 {
                for iv in [5u8, 7] {
                    if let Some(n) = root.checked_add(iv).filter(|&n| n <= 127) {
                        notes.push(n);
                    }
                }
            } else {
                if let Some(fourth) = step_in_scale(root, 3, mask) {
                    notes.push(fourth);
                }
                if let Some(fifth) = step_in_scale(root, 4, mask) {
                    notes.push(fifth);
                }
            }
        }
        ChordMode::OpenTriad => {
            if is_chromatic || active_count < 3 {
                if let Some(fifth) = root.checked_add(7).filter(|&n| n <= 127) {
                    notes.push(fifth);
                }
                if let Some(tenth) = root.checked_add(16).filter(|&n| n <= 127) {
                    notes.push(tenth);
                }
            } else {
                if let Some(fifth) = step_in_scale(root, 4, mask) {
                    notes.push(fifth);
                }
                if let Some(third) = step_in_scale(root, 2, mask) {
                    if let Some(tenth) = third.checked_add(12).filter(|&n| n <= 127) {
                        notes.push(tenth);
                    }
                }
            }
        }
    }

    notes.sort_unstable();
    notes.dedup();
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantizes_to_c_major() {
        let mask = build_scale_mask(Key::C, ScaleKind::Major);
        // C#4 (61.2) -> D4 (62) or C4 (60)
        assert_eq!(quantize_to_scale(60.8, &mask, 36, 96), 60); // closer to C4 than D4? 0.8 vs 1.2 -> C4
        assert_eq!(quantize_to_scale(61.3, &mask, 36, 96), 62); // closer to D4 (0.7) than C4 (1.3)
    }

    #[test]
    fn diatonic_triad_in_c_major() {
        let mask = build_scale_mask(Key::C, ScaleKind::Major);
        // C4 (60) -> C E G
        assert_eq!(build_chord(60, ChordMode::Triad, &mask), vec![60, 64, 67]);
        // D4 (62) -> D F A (minor triad)
        assert_eq!(build_chord(62, ChordMode::Triad, &mask), vec![62, 65, 69]);
        // B3 (59) -> B D F (diminished triad)
        assert_eq!(build_chord(59, ChordMode::Triad, &mask), vec![59, 62, 65]);
    }

    #[test]
    fn frequency_midi_roundtrip() {
        let m = hz_to_midi(440.0);
        assert!((m - 69.0).abs() < 1e-5);
        assert!((midi_to_hz(60.0) - 261.62558).abs() < 1e-2);
    }
}
