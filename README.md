# VoxMIDI

[![CI](https://github.com/nguyenlean17/voxmidi/actions/workflows/ci.yml/badge.svg)](https://github.com/nguyenlean17/voxmidi/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-38BDF8.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2021-orange.svg)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D6.svg)](#fl-studio-setup-guide)

**Turn your voice into a live MIDI controller for FL Studio and any DAW.**  
VoxMIDI is an open-source, low-latency Rust desktop application inspired by Vochlea Dubler 2 — sing or hum melodies and chords, shape synth filters with vowel formants, and trigger drums by beatboxing directly into your microphone.

---

## Features

- **Real-Time YIN Pitch Tracking (`~5.3 ms` hop @ `48 kHz`):** 70 Hz Butterworth high-pass filter, `1536`-sample YIN estimator with parabolic sub-cent interpolation, 5-frame median pitch smoothing, and a 3-frame octave-jump guard.
- **1-Click Play Styles & Voice Centering:** Switch between **Easy Melody**, **Lush Chords**, **Groove Arp**, **Expressive Lead**, and **Beatbox Drums**, plus **Center Voice** to map your natural humming pitch straight to the key's tonic and `+0..24 dB` Mic Gain boost.
- **Circular 12-Note Scale Wheel, Auto-Chords & BPM Arpeggiator:** Lock your voice to 11 built-in scales (defaults to **Pentatonic Minor** so imperfect humming never hits a sour note), stack diatonic chords, or drive a BPM-synced **Arpeggiator** (`Up`, `Down`, `Up/Down`, `Chord Pulse`, `Random`).
- **Playability & Expression State Machine:**
  - Dual-threshold **Noise Gate** with hold timer.
  - **Scoop Filter** (`0..75 ms`) to suppress pitch glides at note attacks.
  - Scale-aware **Note Lock** hysteresis (`0.25..1.10 st`) so vibrato and wide-scale midpoints don't flutter.
  - **Legato** (glide-friendly) and **Retrigger** modes with forgiving dynamic velocity (`64..127`) or fixed velocity.
  - **Pitch Bend** (`Off`, `Natural` clamped in-key with deadzone, `Continuous`) + **PANIC** (`All Notes Off` across Ch 1–16).
- **2D Vowel Formant Modulation:** Real-time `1024`-pt FFT spectral tracker (`OO → OH → AH → EH → EE`) driving smoothed MIDI CC (default `CC 74` Filter Cutoff) plus optional Breath/Envelope CC (`CC 11` / `CC 1`).
- **4-Pad Beatbox Drum Triggers + 5-Hit Calibration:** Voiced-vs-unvoiced separation prevents singing from triggering accidental drums, with 10-D spectral/ZCR classification (**Kick** `36`, **Snare** `38`, **Hi-Hat** `42`, **Clap** `39`) and **Train (5x)** per-pad calibration saved to `%APPDATA%\VoxMIDI\config.json`.
- **Lush Built-in Monitor Synth:** Lock-free detuned dual-saw + sub synth with vowel-controlled low-pass filter, ambient feedback delay, and synthesized 808/drum voices so you can audition and calibrate immediately without a DAW open.

---

## DSP & Routing Architecture

```mermaid
flowchart LR
    Mic["Microphone (WASAPI / cpal)"] -->|"Lock-free rtrb"| HPF["70 Hz High-Pass Filter"]
    HPF --> Beatbox["Transient Onset + 10-D Beatbox Classifier"]
    HPF --> YIN["YIN Pitch Tracker + Octave Guard"]
    HPF --> Formant["1024-pt FFT Vowel Formant Tracker"]
    YIN --> SM["Noise Gate + Scoop Filter + Scale & Chord State Machine"]
    SM -->|"Notes & Pitch Bend"| MIDI["WinMM MIDI Out (midir)"]
    Formant -->|"CC 74 / CC 11"| MIDI
    Beatbox -->|"Ch 10 / Ch 1 Drum Notes"| MIDI
    SM --> Synth["Built-in Monitor Synth"]
    Formant --> Synth
    Beatbox --> Synth
    MIDI -->|"Virtual MIDI Loopback"| DAW["FL Studio / Any DAW"]
```

---

## FL Studio Setup Guide

VoxMIDI runs as a standalone controller and outputs MIDI over a Windows virtual MIDI port (the same workflow as Dubler 2):

1. **Create a Virtual MIDI Port:**
   - Install/open **[loopMIDI](https://www.tobias-erichsen.de/software/loopmidi.html)** and add a port (e.g. `VoxMIDI`), **or** create a loopback endpoint in **Windows 11 MIDI Settings**.
2. **Connect in VoxMIDI:**
   - Launch `voxmidi.exe`, click `↻` next to **MIDI Out** in the top bar, and select your virtual port (e.g. `VoxMIDI`).
3. **Enable in FL Studio:**
   - Open **FL Studio → Options → MIDI Settings (`F10`)**.
   - Under **Input**, select your virtual MIDI port and click **Enable**.
   - **Melody/Chords** send on **MIDI Channel 1** by default (plays whatever generator is selected in the Channel Rack).
   - **Beatbox Drums** default to **MIDI Channel 10** (standard for **FPC**), or click **Ch 1 (Rack)** in the Beatbox panel to trigger single-channel drum racks.

---

## Quick Start & Building from Source

### Prerequisites
- **Windows 10 / 11 (x64)** with MSVC Build Tools
- **Rust toolchain** (`stable` — install via [rustup.rs](https://rustup.rs/))

### Build & Run

```powershell
git clone https://github.com/nguyenlean17/voxmidi.git
cd voxmidi

# Run DSP unit tests
cargo test

# Build and launch optimized release binary (recommended for low-latency audio)
cargo run --release
```

The compiled executable is written to `target\release\voxmidi.exe`.

---

## Tuning & Calibration Tips

| Control | What It Solves | Recommended Starting Point |
| :--- | :--- | :--- |
| **Noise Gate (dB)** | Room noise or headphone bleed triggering phantom notes | Just above your room floor (`-45` to `-38 dB`) |
| **Scoop Filter (ms)** | Stray semitones firing while your voice slides onto a note | `18–28 ms` (`0 ms` for snappy staccato) |
| **Note Lock (st)** | Vibrato fluttering between two adjacent notes | `0.55–0.70 st` |
| **Beatbox Sensitivity** | Missed soft hits vs accidental triggers while singing | `0.55–0.70` |
| **Train (5x)** | Customizes Kick / Snare / Hi-Hat / Clap detection to your voice & mic | Click **Train (5x)** on a pad and beatbox that sound 5 times |

---

## Project Structure

| File | Responsibility |
| :--- | :--- |
| [`src/main.rs`](src/main.rs) | Native `eframe` window setup and app entry point |
| [`src/config.rs`](src/config.rs) | Serializable settings, input channel modes, and `%APPDATA%\VoxMIDI\config.json` persistence |
| [`src/dsp/pitch.rs`](src/dsp/pitch.rs) | 70 Hz Butterworth HPF and YIN pitch tracker with octave-jump suppression |
| [`src/dsp/theory.rs`](src/dsp/theory.rs) | Keys, 11 scales, custom 12-bit masks, and diatonic chord voicings |
| [`src/dsp/arp.rs`](src/dsp/arp.rs) | BPM-synced arpeggiator and rhythmic chord pulse engine |
| [`src/dsp/state_machine.rs`](src/dsp/state_machine.rs) | Median smoothing, noise gate, scoop filter, midpoint hysteresis, pitch bend, and stuck-note guard |
| [`src/dsp/formant.rs`](src/dsp/formant.rs) | FFT vowel formant tracker (`OO`–`EE`) and breath/envelope CC generator |
| [`src/dsp/beatbox.rs`](src/dsp/beatbox.rs) | Transient onset detector, 10-D drum classifier, and 5-hit calibration |
| [`src/audio/mod.rs`](src/audio/mod.rs) | `cpal` WASAPI audio capture/output, lock-free `rtrb` worker, and DSP orchestration |
| [`src/audio/synth.rs`](src/audio/synth.rs) | Built-in low-latency polyphonic monitor synth and synthesized drum kit |
| [`src/midi/mod.rs`](src/midi/mod.rs) | `midir` WinMM port management, MIDI output, and panic handler |
| [`src/ui/mod.rs`](src/ui/mod.rs) | Dark-studio `egui` interface (pitch wheel, pitch ribbon, 2D vowel pad, drum pads) |

---

## Contributing

Contributions are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for development and testing guidelines.

## License

Licensed under the [MIT License](LICENSE).
