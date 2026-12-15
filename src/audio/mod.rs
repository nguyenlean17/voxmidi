pub mod synth;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, SampleFormat, Stream, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};
use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::config::{AppConfig, InputChannelMode};
use crate::dsp::beatbox::NUM_PADS;
use crate::dsp::state_machine::MidiAction;
use crate::dsp::{DspEngine, DspOutputEvent, HOP_SIZE};
use crate::midi::{MidiEngine, MidiPortInfo};
use synth::{MonitorSynth, SynthCommand};

#[derive(Debug, Clone)]
pub struct PitchRibbonPoint {
    pub raw_midi: Option<f32>,
    pub quantized_midi: Option<u8>,
    pub gate_open: bool,
}

#[derive(Debug, Clone)]
pub struct UiTelemetry {
    pub rms_db: f32,
    pub gate_open: bool,
    pub pitch_hz: Option<f32>,
    pub raw_midi: Option<f32>,
    pub confidence: f32,
    pub active_root: Option<u8>,
    pub active_notes: Vec<u8>,
    pub vowel_x: f32,
    pub vowel_y: f32,
    pub vowel_cc: u8,
    pub env_cc: u8,
    pub vowel_label: &'static str,
    pub ribbon: VecDeque<PitchRibbonPoint>,
    pub pad_flash_until: [Option<Instant>; NUM_PADS],
    pub training_status: Option<(usize, u8)>,
    pub input_devices: Vec<String>,
    pub active_input_device: Option<String>,
    pub input_sample_rate: u32,
    pub audio_status: String,
    pub midi_ports: Vec<MidiPortInfo>,
    pub active_midi_port: Option<String>,
    pub has_virtual_midi_port: bool,
    pub midi_status: String,
    pub midi_log: VecDeque<String>,
}

impl Default for UiTelemetry {
    fn default() -> Self {
        Self {
            rms_db: -96.0,
            gate_open: false,
            pitch_hz: None,
            raw_midi: None,
            confidence: 0.0,
            active_root: None,
            active_notes: Vec::new(),
            vowel_x: 0.35,
            vowel_y: 0.35,
            vowel_cc: 44,
            env_cc: 0,
            vowel_label: "OH",
            ribbon: VecDeque::with_capacity(180),
            pad_flash_until: [None; NUM_PADS],
            training_status: None,
            input_devices: Vec::new(),
            active_input_device: None,
            input_sample_rate: 48000,
            audio_status: "Starting audio...".to_string(),
            midi_ports: Vec::new(),
            active_midi_port: None,
            has_virtual_midi_port: false,
            midi_status: "Initializing MIDI...".to_string(),
            midi_log: VecDeque::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum WorkerCommand {
    SelectInputDevice(String),
    SelectMidiPort(String),
    RefreshMidiPorts,
    RefreshAudioDevices,
    Panic,
    StartPadTraining(usize),
    CancelPadTraining,
    AuditionPad(usize),
}

pub struct AudioManager {
    pub config_shared: Arc<Mutex<AppConfig>>,
    pub telemetry: Arc<Mutex<UiTelemetry>>,
    cmd_tx: Arc<Mutex<VecDeque<WorkerCommand>>>,
    running: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl AudioManager {
    pub fn start(initial_config: AppConfig) -> Self {
        let config_shared = Arc::new(Mutex::new(initial_config));
        let telemetry = Arc::new(Mutex::new(UiTelemetry::default()));
        let cmd_tx = Arc::new(Mutex::new(VecDeque::new()));
        let running = Arc::new(AtomicBool::new(true));

        let cfg_clone = Arc::clone(&config_shared);
        let tel_clone = Arc::clone(&telemetry);
        let cmd_clone = Arc::clone(&cmd_tx);
        let run_clone = Arc::clone(&running);

        let worker = thread::Builder::new()
            .name("voxmidi-dsp".to_string())
            .spawn(move || {
                run_worker_loop(cfg_clone, tel_clone, cmd_clone, run_clone);
            })
            .expect("failed to spawn voxmidi-dsp thread");

        Self {
            config_shared,
            telemetry,
            cmd_tx,
            running,
            worker: Some(worker),
        }
    }

    pub fn send_command(&self, cmd: WorkerCommand) {
        if let Ok(mut q) = self.cmd_tx.lock() {
            q.push_back(cmd);
        }
    }
}

impl Drop for AudioManager {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

struct PendingDrumOff {
    channel: u8,
    note: u8,
    at: Instant,
}

fn enumerate_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    match host.input_devices() {
        Ok(devs) => devs.filter_map(|d| d.name().ok()).collect(),
        Err(_) => Vec::new(),
    }
}

fn open_input_stream(
    preferred_name: Option<&str>,
    channel_mode: Arc<Mutex<InputChannelMode>>,
) -> Result<(Stream, Consumer<f32>, u32, String), String> {
    let host = cpal::default_host();
    let device = if let Some(name) = preferred_name {
        host.input_devices()
            .map_err(|e| format!("Audio enum error: {e}"))?
            .find(|d| d.name().ok().as_deref() == Some(name))
            .or_else(|| host.default_input_device())
    } else {
        host.default_input_device()
    }
    .ok_or_else(|| "No microphone / audio input device found".to_string())?;

    let dev_name = device.name().unwrap_or_else(|_| "Input Device".to_string());
    let default_cfg = device
        .default_input_config()
        .map_err(|e| format!("Input config error: {e}"))?;

    let sample_rate = default_cfg.sample_rate().0;
    let channels = default_cfg.channels() as usize;
    let sample_format = default_cfg.sample_format();

    let (prod, cons) = RingBuffer::<f32>::new((sample_rate as usize).max(16384));

    let try_build = |buf_size: BufferSize,
                     prod_cell: &mut Option<Producer<f32>>|
     -> Result<Stream, String> {
        let config = StreamConfig {
            channels: default_cfg.channels(),
            sample_rate: default_cfg.sample_rate(),
            buffer_size: buf_size,
        };
        let mut prod = prod_cell.take().unwrap();
        let ch_mode = Arc::clone(&channel_mode);

        let push_mono = move |frames: &[f32]| {
            let mode = ch_mode
                .lock()
                .map(|m| *m)
                .unwrap_or(InputChannelMode::AutoMix);
            for frame in frames.chunks_exact(channels.max(1)) {
                let mono = match (channels, mode) {
                    (1, _) => frame[0],
                    (_, InputChannelMode::LeftCh1) => frame[0],
                    (_, InputChannelMode::RightCh2) => frame[1.min(channels - 1)],
                    (_, InputChannelMode::AutoMix) => {
                        let sum: f32 = frame.iter().copied().sum();
                        sum / channels as f32
                    }
                };
                let _ = prod.push(mono);
            }
        };

        let err_fn = |err| {
            eprintln!("Audio input stream error: {err}");
        };

        match sample_format {
            SampleFormat::F32 => {
                let mut push = push_mono;
                device.build_input_stream(&config, move |data: &[f32], _| push(data), err_fn, None)
            }
            SampleFormat::I16 => {
                let mut push = push_mono;
                let mut scratch = Vec::with_capacity(2048);
                device.build_input_stream(
                    &config,
                    move |data: &[i16], _| {
                        scratch.clear();
                        scratch.extend(data.iter().map(|&s| s as f32 / 32768.0));
                        push(&scratch);
                    },
                    err_fn,
                    None,
                )
            }
            SampleFormat::U16 => {
                let mut push = push_mono;
                let mut scratch = Vec::with_capacity(2048);
                device.build_input_stream(
                    &config,
                    move |data: &[u16], _| {
                        scratch.clear();
                        scratch.extend(data.iter().map(|&s| (s as f32 - 32768.0) / 32768.0));
                        push(&scratch);
                    },
                    err_fn,
                    None,
                )
            }
            other => {
                return Err(format!("Unsupported input format: {other:?}"));
            }
        }
        .map_err(|e| format!("Failed to build input stream: {e}"))
    };

    let mut prod_holder = Some(prod);
    let stream = match try_build(BufferSize::Fixed(HOP_SIZE as u32), &mut prod_holder) {
        Ok(s) => s,
        Err(_) => {
            // Recreate producer if moved into failed attempt
            let (p2, c2) = RingBuffer::<f32>::new((sample_rate as usize).max(16384));
            let mut p2_holder = Some(p2);
            let s = try_build(BufferSize::Default, &mut p2_holder)?;
            s.play().map_err(|e| format!("Stream play error: {e}"))?;
            return Ok((s, c2, sample_rate, dev_name));
        }
    };

    stream
        .play()
        .map_err(|e| format!("Input stream play error: {e}"))?;
    Ok((stream, cons, sample_rate, dev_name))
}

fn open_monitor_output_stream(
    enabled: bool,
    volume: f32,
) -> Result<(Stream, Producer<SynthCommand>), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "No audio output device found".to_string())?;
    let default_cfg = device
        .default_output_config()
        .map_err(|e| format!("Output config error: {e}"))?;

    let sr = default_cfg.sample_rate().0 as f32;
    let channels = default_cfg.channels() as usize;
    let format = default_cfg.sample_format();
    let (cmd_prod, cmd_cons) = RingBuffer::<SynthCommand>::new(512);
    let synth = MonitorSynth::new(sr, enabled, volume);

    let err_fn = |err| {
        eprintln!("Audio output stream error: {err}");
    };

    let build_with =
        |buf_size: BufferSize, synth_in: MonitorSynth, cons_in: Consumer<SynthCommand>| {
            let config = StreamConfig {
                channels: default_cfg.channels(),
                sample_rate: default_cfg.sample_rate(),
                buffer_size: buf_size,
            };
            let mut s = synth_in;
            let mut cons = cons_in;
            match format {
                SampleFormat::F32 => device.build_output_stream(
                    &config,
                    move |data: &mut [f32], _| {
                        while let Ok(cmd) = cons.pop() {
                            s.apply(cmd);
                        }
                        for frame in data.chunks_mut(channels.max(1)) {
                            let sample = s.next_sample();
                            for ch in frame.iter_mut() {
                                *ch = sample;
                            }
                        }
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::I16 => device.build_output_stream(
                    &config,
                    move |data: &mut [i16], _| {
                        while let Ok(cmd) = cons.pop() {
                            s.apply(cmd);
                        }
                        for frame in data.chunks_mut(channels.max(1)) {
                            let sample = (s.next_sample().clamp(-1.0, 1.0) * 32767.0) as i16;
                            for ch in frame.iter_mut() {
                                *ch = sample;
                            }
                        }
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::U16 => device.build_output_stream(
                    &config,
                    move |data: &mut [u16], _| {
                        while let Ok(cmd) = cons.pop() {
                            s.apply(cmd);
                        }
                        for frame in data.chunks_mut(channels.max(1)) {
                            let sample =
                                ((s.next_sample().clamp(-1.0, 1.0) * 32767.0) + 32768.0) as u16;
                            for ch in frame.iter_mut() {
                                *ch = sample;
                            }
                        }
                    },
                    err_fn,
                    None,
                ),
                _ => {
                    return Err(cpal::BuildStreamError::StreamConfigNotSupported);
                }
            }
        };

    let stream = build_with(BufferSize::Fixed(256), synth, cmd_cons).or_else(|_| {
        let (p2, c2) = RingBuffer::<SynthCommand>::new(512);
        let s2 = MonitorSynth::new(sr, enabled, volume);
        // If fallback needed, return new producer via panic-free helper below
        let _ = (p2, c2, s2);
        Err(cpal::BuildStreamError::StreamConfigNotSupported)
    });

    // Cleanly handle fallback without moving cmd_prod twice
    let final_stream = match stream {
        Ok(s) => {
            s.play().map_err(|e| format!("Output play error: {e}"))?;
            return Ok((s, cmd_prod));
        }
        Err(_) => {
            let (p2, mut c2) = RingBuffer::<SynthCommand>::new(512);
            let mut s2 = MonitorSynth::new(sr, enabled, volume);
            let config = StreamConfig {
                channels: default_cfg.channels(),
                sample_rate: default_cfg.sample_rate(),
                buffer_size: BufferSize::Default,
            };
            let s = match format {
                SampleFormat::F32 => device.build_output_stream(
                    &config,
                    move |data: &mut [f32], _| {
                        while let Ok(cmd) = c2.pop() {
                            s2.apply(cmd);
                        }
                        for frame in data.chunks_mut(channels.max(1)) {
                            let sample = s2.next_sample();
                            for ch in frame.iter_mut() {
                                *ch = sample;
                            }
                        }
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::I16 => device.build_output_stream(
                    &config,
                    move |data: &mut [i16], _| {
                        while let Ok(cmd) = c2.pop() {
                            s2.apply(cmd);
                        }
                        for frame in data.chunks_mut(channels.max(1)) {
                            let sample = (s2.next_sample().clamp(-1.0, 1.0) * 32767.0) as i16;
                            for ch in frame.iter_mut() {
                                *ch = sample;
                            }
                        }
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::U16 => device.build_output_stream(
                    &config,
                    move |data: &mut [u16], _| {
                        while let Ok(cmd) = c2.pop() {
                            s2.apply(cmd);
                        }
                        for frame in data.chunks_mut(channels.max(1)) {
                            let sample =
                                ((s2.next_sample().clamp(-1.0, 1.0) * 32767.0) + 32768.0) as u16;
                            for ch in frame.iter_mut() {
                                *ch = sample;
                            }
                        }
                    },
                    err_fn,
                    None,
                ),
                other => return Err(format!("Unsupported output format: {other:?}")),
            }
            .map_err(|e| format!("Output stream error: {e}"))?;
            s.play().map_err(|e| format!("Output play error: {e}"))?;
            return Ok((s, p2));
        }
    };
    #[allow(unreachable_code)]
    Ok((final_stream, cmd_prod))
}

fn run_worker_loop(
    config_shared: Arc<Mutex<AppConfig>>,
    telemetry: Arc<Mutex<UiTelemetry>>,
    cmd_rx: Arc<Mutex<VecDeque<WorkerCommand>>>,
    running: Arc<AtomicBool>,
) {
    let initial_cfg = config_shared.lock().unwrap().clone();
    let ch_mode = Arc::new(Mutex::new(initial_cfg.input_channel_mode));

    let mut midi = MidiEngine::new();
    midi.connect_preferred(initial_cfg.selected_midi_port.as_deref());

    let input_devices = enumerate_input_devices();
    let mut _active_input_stream: Option<Stream> = None;
    let mut audio_cons: Option<Consumer<f32>> = None;
    let mut sample_rate: u32 = 48000;
    let mut active_input_name: Option<String> = None;
    let mut audio_status: String;

    match open_input_stream(
        initial_cfg.selected_input_device.as_deref(),
        Arc::clone(&ch_mode),
    ) {
        Ok((stream, cons, sr, name)) => {
            _active_input_stream = Some(stream);
            audio_cons = Some(cons);
            sample_rate = sr;
            active_input_name = Some(name.clone());
            audio_status = format!("Live @ {sr} Hz ({name})");
        }
        Err(e) => {
            audio_status = e;
        }
    }

    let mut _monitor_stream: Option<Stream> = None;
    let mut synth_prod: Option<Producer<SynthCommand>> = None;
    if let Ok((out_stream, p)) =
        open_monitor_output_stream(initial_cfg.monitor_enabled, initial_cfg.monitor_volume)
    {
        _monitor_stream = Some(out_stream);
        synth_prod = Some(p);
    }

    let mut dsp = DspEngine::new(sample_rate as f32);
    let mut sample_buf = Vec::with_capacity(2048);
    let mut pending_drum_offs: Vec<PendingDrumOff> = Vec::new();
    let mut pad_flash_until: [Option<Instant>; NUM_PADS] = [None; NUM_PADS];
    let mut last_monitor_enabled = initial_cfg.monitor_enabled;
    let mut last_monitor_vol = initial_cfg.monitor_volume;
    let mut last_melody_enabled = initial_cfg.melody_enabled;

    {
        let mut tel = telemetry.lock().unwrap();
        tel.input_devices = input_devices;
        tel.active_input_device = active_input_name.clone();
        tel.input_sample_rate = sample_rate;
        tel.audio_status = audio_status.clone();
        tel.midi_ports = midi.ports().to_vec();
        tel.active_midi_port = midi.connected_name().map(|s| s.to_string());
        tel.has_virtual_midi_port = midi.has_virtual_port();
        tel.midi_status = if let Some(n) = midi.connected_name() {
            format!("MIDI -> {n}")
        } else {
            midi.last_error()
                .unwrap_or("No MIDI output selected")
                .to_string()
        };
    }

    while running.load(Ordering::Relaxed) {
        // 1. Handle UI commands
        let mut cmds = Vec::new();
        if let Ok(mut q) = cmd_rx.lock() {
            while let Some(c) = q.pop_front() {
                cmds.push(c);
            }
        }

        for cmd in cmds {
            match cmd {
                WorkerCommand::SelectInputDevice(name) => {
                    _active_input_stream = None;
                    audio_cons = None;
                    match open_input_stream(Some(&name), Arc::clone(&ch_mode)) {
                        Ok((stream, cons, sr, dev_name)) => {
                            _active_input_stream = Some(stream);
                            audio_cons = Some(cons);
                            sample_rate = sr;
                            active_input_name = Some(dev_name.clone());
                            audio_status = format!("Live @ {sr} Hz ({dev_name})");
                            dsp = DspEngine::new(sr as f32);
                        }
                        Err(e) => {
                            audio_status = e;
                        }
                    }
                    if let Ok(mut tel) = telemetry.lock() {
                        tel.active_input_device = active_input_name.clone();
                        tel.input_sample_rate = sample_rate;
                        tel.audio_status = audio_status.clone();
                    }
                }
                WorkerCommand::RefreshAudioDevices => {
                    let devs = enumerate_input_devices();
                    if let Ok(mut tel) = telemetry.lock() {
                        tel.input_devices = devs;
                    }
                }
                WorkerCommand::SelectMidiPort(name) => {
                    let res = midi.connect_by_name(&name);
                    if let Ok(mut tel) = telemetry.lock() {
                        tel.active_midi_port = midi.connected_name().map(|s| s.to_string());
                        tel.midi_status = match res {
                            Ok(()) => format!("MIDI -> {name}"),
                            Err(e) => e,
                        };
                    }
                }
                WorkerCommand::RefreshMidiPorts => {
                    midi.refresh_ports();
                    if let Ok(mut tel) = telemetry.lock() {
                        tel.midi_ports = midi.ports().to_vec();
                        tel.has_virtual_midi_port = midi.has_virtual_port();
                    }
                }
                WorkerCommand::Panic => {
                    let ch = config_shared.lock().map(|c| c.melody_channel).unwrap_or(0);
                    let actions = dsp.flush(ch);
                    for a in actions {
                        if let MidiAction::NoteOff { channel, note } = a {
                            midi.send_note_off(channel, note);
                        }
                    }
                    midi.panic();
                    if let Some(p) = synth_prod.as_mut() {
                        let _ = p.push(SynthCommand::AllNotesOff);
                    }
                }
                WorkerCommand::StartPadTraining(pad) => {
                    dsp.start_beatbox_training(pad);
                }
                WorkerCommand::CancelPadTraining => {
                    dsp.cancel_beatbox_training();
                }
                WorkerCommand::AuditionPad(pad_idx) => {
                    let (drum_ch, note) = {
                        let cfg = config_shared.lock().unwrap();
                        (
                            cfg.drum_channel.min(15),
                            cfg.drum_pads
                                .get(pad_idx)
                                .map(|p| p.midi_note)
                                .unwrap_or(36),
                        )
                    };
                    midi.send_note_on(drum_ch, note, 112);
                    pending_drum_offs.push(PendingDrumOff {
                        channel: drum_ch,
                        note,
                        at: Instant::now() + Duration::from_millis(55),
                    });
                    pad_flash_until[pad_idx] = Some(Instant::now() + Duration::from_millis(180));
                    if let Some(p) = synth_prod.as_mut() {
                        let _ = p.push(SynthCommand::TriggerDrum {
                            pad_index: pad_idx,
                            velocity: 112,
                        });
                    }
                }
            }
        }

        // 2. Snapshot current config
        let cfg = config_shared.lock().unwrap().clone();
        if let Ok(mut m) = ch_mode.lock() {
            *m = cfg.input_channel_mode;
        }
        if cfg.monitor_enabled != last_monitor_enabled {
            last_monitor_enabled = cfg.monitor_enabled;
            if let Some(p) = synth_prod.as_mut() {
                let _ = p.push(SynthCommand::SetEnabled(cfg.monitor_enabled));
            }
        }
        if (cfg.monitor_volume - last_monitor_vol).abs() > 0.002 {
            last_monitor_vol = cfg.monitor_volume;
            if let Some(p) = synth_prod.as_mut() {
                let _ = p.push(SynthCommand::SetVolume(cfg.monitor_volume));
            }
        }
        if cfg.melody_enabled != last_melody_enabled {
            last_melody_enabled = cfg.melody_enabled;
            if !cfg.melody_enabled {
                for a in dsp.flush(cfg.melody_channel) {
                    if let MidiAction::NoteOff { channel, note } = a {
                        midi.send_note_off(channel, note);
                        if let Some(p) = synth_prod.as_mut() {
                            let _ = p.push(SynthCommand::NoteOff { note });
                        }
                    }
                }
            }
        }

        // 3. Process timed drum NoteOffs
        let now = Instant::now();
        let mut i = 0;
        while i < pending_drum_offs.len() {
            if now >= pending_drum_offs[i].at {
                let ev = pending_drum_offs.swap_remove(i);
                midi.send_note_off(ev.channel, ev.note);
            } else {
                i += 1;
            }
        }

        // 4. Drain audio samples into DSP
        sample_buf.clear();
        if let Some(cons) = audio_cons.as_mut() {
            while let Ok(s) = cons.pop() {
                sample_buf.push(s);
                if sample_buf.len() >= 1024 {
                    break;
                }
            }
        }

        if sample_buf.is_empty() {
            // Update training status & logs periodically even in silence
            if let Ok(mut tel) = telemetry.lock() {
                tel.training_status = dsp.training_status();
                tel.midi_log = midi.log_entries().clone();
                tel.pad_flash_until = pad_flash_until;
            }
            thread::sleep(Duration::from_millis(2));
            continue;
        }

        let sm_settings = cfg.to_state_machine_settings();
        let mut pads_local = cfg.drum_pads.clone();

        dsp.push_samples(
            &sample_buf,
            cfg.input_gain_db,
            &sm_settings,
            cfg.arp_mode,
            cfg.arp_rate,
            cfg.arp_bpm,
            cfg.arp_gate,
            cfg.vowel_cc_enabled,
            cfg.vowel_cc_num,
            cfg.vowel_smoothing,
            cfg.env_cc_enabled,
            cfg.env_cc_num,
            cfg.beatbox_enabled,
            cfg.beatbox_sensitivity,
            cfg.beatbox_cooldown_ms,
            &mut pads_local,
            |frame_tel, events| {
                for ev in events {
                    match ev {
                        DspOutputEvent::Midi(act) => match act {
                            MidiAction::NoteOn {
                                channel,
                                note,
                                velocity,
                            } => {
                                midi.send_note_on(channel, note, velocity);
                                if let Some(p) = synth_prod.as_mut() {
                                    let _ = p.push(SynthCommand::NoteOn { note, velocity });
                                }
                            }
                            MidiAction::NoteOff { channel, note } => {
                                midi.send_note_off(channel, note);
                                if let Some(p) = synth_prod.as_mut() {
                                    let _ = p.push(SynthCommand::NoteOff { note });
                                }
                            }
                            MidiAction::PitchBend { channel, value } => {
                                midi.send_pitch_bend(channel, value);
                                if let Some(p) = synth_prod.as_mut() {
                                    let _ = p.push(SynthCommand::PitchBend {
                                        value,
                                        range_semis: sm_settings.bend_range_semitones,
                                    });
                                }
                            }
                        },
                        DspOutputEvent::ControlChange { channel, cc, value } => {
                            midi.send_cc(channel, cc, value);
                            if cc == cfg.vowel_cc_num {
                                if let Some(p) = synth_prod.as_mut() {
                                    let _ = p.push(SynthCommand::FilterNorm(value as f32 / 127.0));
                                }
                            }
                        }
                        DspOutputEvent::Beatbox(bev) => {
                            pad_flash_until[bev.pad_index] =
                                Some(Instant::now() + Duration::from_millis(180));
                            if !bev.is_training_sample {
                                let dch = cfg.drum_channel.min(15);
                                midi.send_note_on(dch, bev.midi_note, bev.velocity);
                                pending_drum_offs.push(PendingDrumOff {
                                    channel: dch,
                                    note: bev.midi_note,
                                    at: Instant::now() + Duration::from_millis(55),
                                });
                                if let Some(p) = synth_prod.as_mut() {
                                    let _ = p.push(SynthCommand::TriggerDrum {
                                        pad_index: bev.pad_index,
                                        velocity: bev.velocity,
                                    });
                                }
                            } else if let Some(p) = synth_prod.as_mut() {
                                // Subtle click/drum feedback during training
                                let _ = p.push(SynthCommand::TriggerDrum {
                                    pad_index: bev.pad_index,
                                    velocity: 75,
                                });
                            }
                        }
                    }
                }

                // If training just completed, copy calibrated pads back to shared config
                if let Some(ref updated_pads) = frame_tel.calibrated_pads_snapshot {
                    if let Ok(mut shared) = config_shared.lock() {
                        shared.drum_pads = updated_pads.clone();
                        let _ = shared.save();
                    }
                }

                if let Ok(mut tel) = telemetry.lock() {
                    tel.rms_db = frame_tel.rms_db;
                    tel.gate_open = frame_tel.gate_open;
                    tel.pitch_hz = frame_tel.pitch_hz;
                    tel.raw_midi = frame_tel.raw_midi;
                    tel.confidence = frame_tel.confidence;
                    tel.active_root = frame_tel.active_root;
                    tel.active_notes = frame_tel.active_notes;
                    tel.vowel_x = frame_tel.vowel.x;
                    tel.vowel_y = frame_tel.vowel.y;
                    tel.vowel_cc = frame_tel.vowel.cc_value;
                    tel.env_cc = frame_tel.vowel.env_cc_value;
                    tel.vowel_label = frame_tel.vowel.label;
                    tel.training_status = frame_tel.training_status;
                    tel.pad_flash_until = pad_flash_until;
                    tel.midi_log = midi.log_entries().clone();

                    if tel.ribbon.len() >= 180 {
                        tel.ribbon.pop_front();
                    }
                    tel.ribbon.push_back(PitchRibbonPoint {
                        raw_midi: frame_tel.raw_midi,
                        quantized_midi: frame_tel.active_root,
                        gate_open: frame_tel.gate_open,
                    });
                }
            },
        );
    }

    // Clean exit: flush any sounding notes
    let ch = config_shared.lock().map(|c| c.melody_channel).unwrap_or(0);
    for a in dsp.flush(ch) {
        if let MidiAction::NoteOff { channel, note } = a {
            midi.send_note_off(channel, note);
        }
    }
    midi.panic();
}
