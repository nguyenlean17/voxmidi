use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::dsp::beatbox::{default_drum_pads, DrumPadConfig, NUM_PADS};
use crate::dsp::state_machine::{PitchBendMode, StateMachineSettings, TriggerMode};
use crate::dsp::theory::{build_scale_mask, ChordMode, Key, ScaleKind};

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
pub struct AppConfig {
    pub selected_input_device: Option<String>,
    pub input_channel_mode: InputChannelMode,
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
    pub min_note: u8,
    pub max_note: u8,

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
        let scale = ScaleKind::NaturalMinor;
        Self {
            selected_input_device: None,
            input_channel_mode: InputChannelMode::AutoMix,
            selected_midi_port: None,
            monitor_enabled: true,
            monitor_volume: 0.45,
            melody_enabled: true,
            melody_channel: 0,
            key,
            scale,
            scale_mask: build_scale_mask(key, scale),
            chord_mode: ChordMode::Off,
            octave_shift: 0,
            min_note: 36,
            max_note: 96,
            open_db: -42.0,
            hold_ms: 85.0,
            scoop_filter_ms: 22.0,
            note_lock_semitones: 0.62,
            trigger_mode: TriggerMode::Legato,
            bend_mode: PitchBendMode::Natural,
            bend_range_semitones: 2,
            bend_deadzone_cents: 22.0,
            fixed_velocity: None,
            vowel_cc_enabled: true,
            vowel_cc_num: 74,
            vowel_smoothing: 0.65,
            env_cc_enabled: false,
            env_cc_num: 11,
            beatbox_enabled: true,
            drum_channel: 9,
            beatbox_sensitivity: 0.62,
            beatbox_cooldown_ms: 110.0,
            drum_pads: default_drum_pads(),
        }
    }
}

impl AppConfig {
    pub fn to_state_machine_settings(&self) -> StateMachineSettings {
        StateMachineSettings {
            enabled: self.melody_enabled,
            channel: self.melody_channel.min(15),
            open_db: self.open_db,
            hold_ms: self.hold_ms,
            scoop_filter_ms: self.scoop_filter_ms,
            note_lock_semitones: self.note_lock_semitones,
            octave_shift: self.octave_shift.clamp(-2, 2),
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
            PathBuf::from(appdata).join("VoxMIDI").join("config.json")
        } else {
            PathBuf::from("voxmidi_config.json")
        }
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(data) = std::fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&data) {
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
