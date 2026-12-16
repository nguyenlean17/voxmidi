use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::dsp::arp::{ArpMode, ArpRate};
use crate::dsp::beatbox::{default_drum_pads, DrumPadConfig, NUM_PADS};
use crate::dsp::state_machine::{PitchBendMode, StateMachineSettings, TriggerMode};
use crate::dsp::theory::{build_scale_mask, ChordMode, Key, ScaleKind};

pub const CURRENT_CONFIG_VERSION: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayPreset {
    EasyMelody,
    LushChords,
    GrooveArp,
    ExpressiveLead,
    BeatboxDrums,
}

impl PlayPreset {
    pub const ALL: [PlayPreset; 5] = [
        PlayPreset::EasyMelody,
        PlayPreset::LushChords,
        PlayPreset::GrooveArp,
        PlayPreset::ExpressiveLead,
        PlayPreset::BeatboxDrums,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PlayPreset::EasyMelody => "Easy Melody",
            PlayPreset::LushChords => "Lush Chords",
            PlayPreset::GrooveArp => "Groove Arp",
            PlayPreset::ExpressiveLead => "Expressive Lead",
            PlayPreset::BeatboxDrums => "Beatbox Drums",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            PlayPreset::EasyMelody => {
                "Pentatonic lock + hard autotune + stable notes for effortless humming"
            }
            PlayPreset::LushChords => {
                "Humming single notes plays lush open triads with vowel filter sweep"
            }
            PlayPreset::GrooveArp => {
                "Hold any hummed note to drive a rhythmic 1/8th-note BPM arpeggio"
            }
            PlayPreset::ExpressiveLead => {
                "Legato synth lead with safe in-key pitch bend & vowel modulation"
            }
            PlayPreset::BeatboxDrums => {
                "Turns off melody tracking so kick/snare/hat/clap triggers stay razor sharp"
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputChannelMode {
    AutoMix,
    LeftCh1,
    RightCh2,
}

impl InputChannelMode {
    pub const ALL: [InputChannelMode; 3] = [
        InputChannelMode::AutoMix,
        InputChannelMode::LeftCh1,
        InputChannelMode::RightCh2,
    ];

    pub fn name(self) -> &'static str {
        match self {
            InputChannelMode::AutoMix => "Mix",
            InputChannelMode::LeftCh1 => "Ch 1 (L)",
            InputChannelMode::RightCh2 => "Ch 2 (R)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub config_version: u32,
    pub selected_input_device: Option<String>,
    pub input_channel_mode: InputChannelMode,
    pub input_gain_db: f32,
    pub selected_midi_port: Option<String>,

    // Monitor synth
    pub monitor_enabled: bool,
    pub monitor_volume: f32,

    // Melody & Scale
    pub melody_enabled: bool,
    pub melody_channel: u8, // 0..=15
    pub key: Key,
    pub scale: ScaleKind,
    pub scale_mask: [bool; 12],
    pub chord_mode: ChordMode,
    pub octave_shift: i8,
    pub comfort_offset_semitones: f32,
    pub min_note: u8,
    pub max_note: u8,

    // Arpeggiator
    pub arp_mode: ArpMode,
    pub arp_rate: ArpRate,
    pub arp_bpm: f32,
    pub arp_gate: f32,

    // Tracking & Feel
    pub open_db: f32,
    pub hold_ms: f32,
    pub scoop_filter_ms: f32,
    pub note_lock_semitones: f32,
    pub trigger_mode: TriggerMode,
    pub bend_mode: PitchBendMode,
    pub bend_range_semitones: u8,
    pub bend_deadzone_cents: f32,
    pub fixed_velocity: Option<u8>,

    // Vowel / Modulation
    pub vowel_cc_enabled: bool,
    pub vowel_cc_num: u8,
    pub vowel_smoothing: f32,
    pub env_cc_enabled: bool,
    pub env_cc_num: u8,

    // Beatbox Triggers
    pub beatbox_enabled: bool,
    pub drum_channel: u8, // 0..=15 (default 9 = MIDI Ch 10)
    pub beatbox_sensitivity: f32,
    pub beatbox_cooldown_ms: f32,
    pub drum_pads: [DrumPadConfig; NUM_PADS],
}

impl Default for AppConfig {
    fn default() -> Self {
        let key = Key::C;
        let scale = ScaleKind::PentatonicMinor;
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            selected_input_device: None,
            input_channel_mode: InputChannelMode::AutoMix,
            input_gain_db: 6.0,
            selected_midi_port: None,
            monitor_enabled: true,
            monitor_volume: 0.48,
            melody_enabled: true,
            melody_channel: 0,
            key,
            scale,
            scale_mask: build_scale_mask(key, scale),
            chord_mode: ChordMode::Off,
            octave_shift: 0,
            comfort_offset_semitones: 0.0,
            min_note: 36,
            max_note: 96,
            arp_mode: ArpMode::Off,
            arp_rate: ArpRate::Eighth,
            arp_bpm: 124.0,
            arp_gate: 0.68,
            open_db: -42.0,
            hold_ms: 120.0,
            scoop_filter_ms: 34.0,
            note_lock_semitones: 0.72,
            trigger_mode: TriggerMode::Legato,
            bend_mode: PitchBendMode::Off,
            bend_range_semitones: 2,
            bend_deadzone_cents: 26.0,
            fixed_velocity: Some(98),
            vowel_cc_enabled: true,
            vowel_cc_num: 74,
            vowel_smoothing: 0.68,
            env_cc_enabled: false,
            env_cc_num: 11,
            beatbox_enabled: false,
            drum_channel: 9,
            beatbox_sensitivity: 0.62,
            beatbox_cooldown_ms: 110.0,
            drum_pads: default_drum_pads(),
        }
    }
}

impl AppConfig {
    pub fn apply_preset(&mut self, preset: PlayPreset) {
        match preset {
            PlayPreset::EasyMelody => {
                self.melody_enabled = true;
                self.scale = ScaleKind::PentatonicMinor;
                self.scale_mask = build_scale_mask(self.key, self.scale);
                self.chord_mode = ChordMode::Off;
                self.arp_mode = ArpMode::Off;
                self.trigger_mode = TriggerMode::Legato;
                self.bend_mode = PitchBendMode::Off;
                self.scoop_filter_ms = 34.0;
                self.note_lock_semitones = 0.72;
                self.hold_ms = 120.0;
                self.fixed_velocity = Some(98);
                self.vowel_cc_enabled = true;
                self.beatbox_enabled = false;
            }
            PlayPreset::LushChords => {
                self.melody_enabled = true;
                self.scale = ScaleKind::NaturalMinor;
                self.scale_mask = build_scale_mask(self.key, self.scale);
                self.chord_mode = ChordMode::OpenTriad;
                self.arp_mode = ArpMode::Off;
                self.trigger_mode = TriggerMode::Legato;
                self.bend_mode = PitchBendMode::Off;
                self.scoop_filter_ms = 40.0;
                self.note_lock_semitones = 0.75;
                self.hold_ms = 175.0;
                self.fixed_velocity = Some(92);
                self.vowel_cc_enabled = true;
                self.beatbox_enabled = false;
            }
            PlayPreset::GrooveArp => {
                self.melody_enabled = true;
                self.scale = ScaleKind::PentatonicMinor;
                self.scale_mask = build_scale_mask(self.key, self.scale);
                self.chord_mode = ChordMode::Triad;
                self.arp_mode = ArpMode::UpDown;
                self.arp_rate = ArpRate::Eighth;
                self.arp_bpm = 124.0;
                self.arp_gate = 0.68;
                self.trigger_mode = TriggerMode::Legato;
                self.bend_mode = PitchBendMode::Off;
                self.scoop_filter_ms = 32.0;
                self.note_lock_semitones = 0.75;
                self.hold_ms = 160.0;
                self.fixed_velocity = Some(100);
                self.vowel_cc_enabled = true;
                self.beatbox_enabled = false;
            }
            PlayPreset::ExpressiveLead => {
                self.melody_enabled = true;
                self.scale = ScaleKind::NaturalMinor;
                self.scale_mask = build_scale_mask(self.key, self.scale);
                self.chord_mode = ChordMode::Off;
                self.arp_mode = ArpMode::Off;
                self.trigger_mode = TriggerMode::Legato;
                self.bend_mode = PitchBendMode::Natural;
                self.bend_range_semitones = 2;
                self.bend_deadzone_cents = 28.0;
                self.scoop_filter_ms = 24.0;
                self.note_lock_semitones = 0.65;
                self.hold_ms = 100.0;
                self.fixed_velocity = None;
                self.vowel_cc_enabled = true;
                self.beatbox_enabled = false;
            }
            PlayPreset::BeatboxDrums => {
                self.melody_enabled = false;
                self.arp_mode = ArpMode::Off;
                self.beatbox_enabled = true;
                self.drum_channel = 9;
            }
        }
    }

    pub fn to_state_machine_settings(&self) -> StateMachineSettings {
        StateMachineSettings {
            enabled: self.melody_enabled,
            channel: self.melody_channel.min(15),
            open_db: self.open_db,
            hold_ms: self.hold_ms,
            scoop_filter_ms: self.scoop_filter_ms,
            note_lock_semitones: self.note_lock_semitones,
            octave_shift: self.octave_shift.clamp(-2, 2),
            comfort_offset_semitones: self.comfort_offset_semitones.clamp(-12.0, 12.0),
            min_note: self.min_note.min(127),
            max_note: self.max_note.min(127),
            scale_mask: self.scale_mask,
            chord_mode: self.chord_mode,
            trigger_mode: self.trigger_mode,
            bend_mode: self.bend_mode,
            bend_range_semitones: self.bend_range_semitones.max(1),
            bend_deadzone_cents: self.bend_deadzone_cents,
            fixed_velocity: self.fixed_velocity,
        }
    }

    pub fn config_path() -> PathBuf {
        if let Ok(appdata) = std::env::var("APPDATA") {
            PathBuf::from(appdata).join("Humdeck").join("config.json")
        } else {
            PathBuf::from("humdeck_config.json")
        }
    }

    pub fn legacy_config_path() -> Option<PathBuf> {
        std::env::var("APPDATA")
            .ok()
            .map(|a| PathBuf::from(a).join("VoxMIDI").join("config.json"))
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let raw = std::fs::read_to_string(&path).or_else(|_| {
            Self::legacy_config_path()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, ""))
                .and_then(std::fs::read_to_string)
        });
        if let Ok(data) = raw {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&data) {
                // Migrate v1 configs to forgiving v2 defaults while keeping device choices & drum calibration
                if cfg.config_version < CURRENT_CONFIG_VERSION {
                    let mut fresh = Self::default();
                    fresh.selected_input_device = cfg.selected_input_device;
                    fresh.input_channel_mode = cfg.input_channel_mode;
                    fresh.selected_midi_port = cfg.selected_midi_port;
                    fresh.monitor_enabled = cfg.monitor_enabled;
                    fresh.monitor_volume = cfg.monitor_volume;
                    fresh.drum_pads = cfg.drum_pads;
                    cfg = fresh;
                    let _ = cfg.save();
                }
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| e.to_string())?;
        Ok(path)
    }
}
