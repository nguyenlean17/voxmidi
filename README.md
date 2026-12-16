<div align="center">

<img src="assets/hero-banner.png" alt="Humdeck — Free Open-Source Dubler 2 Alternative & Voice to MIDI Studio" width="100%" />

<h1>Humdeck — Free Open-Source Dubler 2 Alternative for FL Studio &amp; DAWs</h1>

**Sing, hum, or beatbox into your mic — play any synth, chord progression, arpeggio, or drum rack at sub-10ms latency.**

Zero subscriptions, zero cloud latency, 100% local DSP written in Rust.

<p>
  <a href="https://github.com/nguyenlean17/humdeck/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/nguyenlean17/humdeck/ci.yml?branch=main&style=for-the-badge&logo=githubactions&logoColor=white&label=CI&color=222326" alt="CI Status" />
  </a>
  <a href="https://github.com/nguyenlean17/humdeck/releases/latest">
    <img src="https://img.shields.io/github/v/release/nguyenlean17/humdeck?style=for-the-badge&color=FF4E00&label=Release" alt="Latest Release" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-2B74E4?style=for-the-badge" alt="MIT License" />
  </a>
  <a href="https://www.rust-lang.org/">
    <img src="https://img.shields.io/badge/Built%20With-Rust%202021-161618?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 2021" />
  </a>
  <a href="#fl-studio-setup">
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-D69E00?style=for-the-badge&logo=windows&logoColor=white" alt="Windows 10/11" />
  </a>
  <a href="https://github.com/nguyenlean17/humdeck/stargazers">
    <img src="https://img.shields.io/github/stars/nguyenlean17/humdeck?style=for-the-badge&color=4C4C4A" alt="GitHub Stars" />
  </a>
</p>

<p>
  <a href="#download">Download</a> •
  <a href="#why-humdeck">Why Humdeck</a> •
  <a href="#features">Features</a> •
  <a href="#play-styles">Play Styles</a> •
  <a href="#fl-studio-setup">FL Studio Setup</a> •
  <a href="#architecture">Architecture</a> •
  <a href="#faq">FAQ</a>
</p>

</div>

---

## Studio Interface

<div align="center">
  <img src="assets/screenshot.png" alt="Humdeck 01 — Tactile Voice-to-MIDI Hardware Interface" width="100%" />
  <br />
  <sub>Real desktop capture of <b>Humdeck</b>: recessed OLED pitch &amp; parameter scope, 4 color-coded rotary encoders, 1-click Play Style keys, and interactive 12-note scale keybed.</sub>
</div>

---

<h2 id="download">Download (Zero Setup for Producers)</h2>

You do **not** need Rust or a compiler installed to use Humdeck:

1. Grab **`humdeck-windows-x86_64.zip`** from the [**Latest GitHub Release**](https://github.com/nguyenlean17/humdeck/releases/latest).
2. Extract and run `humdeck.exe` — the built-in **Monitor Synth** lets you hum melodies, lush chords, arpeggios, and beatbox drums immediately before even opening your DAW.

---

<h2 id="why-humdeck">Free Open-Source Dubler 2 Alternative</h2>

Most audio-to-MIDI tools either cost $200+, require you to sing with studio-perfect pitch, or lag noticeably on low notes. Humdeck is engineered around **forgiving musicality** so anyone can sketch chords, leads, and drum grooves in seconds.

| Capability | **Humdeck (v0.2.0)** | **Vochlea Dubler 2** | **Typical Audio-to-MIDI VST** |
| :--- | :---: | :---: | :---: |
| **Price & License** | **Free / MIT Open Source** | ~$249 Paid | $0 – $99 |
| **Scale Lock + Custom Keybed** | ✅ 11 scales + click-to-toggle keybed | ✅ | ⚠️ Usually basic |
| **Diatonic Auto-Chords** | ✅ 7 voicings (`Triad`, `7th`, `Open`, `Sus`…) | ✅ | ❌ Single note only |
| **BPM-Synced Arpeggiator** | ✅ Built-in (`Up`, `Down`, `Up/Down`, `Pulse`, `Random`) | ❌ | ❌ |
| **Imperfect-Hum Smoothing** | ✅ 5-frame median + Scoop Filter + Midpoint Hysteresis | ✅ | ❌ Raw / jittery |
| **Voiced vs. Beatbox Separation** | ✅ Pitch-first confirmation suppresses false hits | ✅ | ❌ |
| **2D Vowel Formant CC** | ✅ Live `OO → EE` FFT tracker (`CC 74` / `1` / `11`) | ✅ | ❌ |
| **5-Hit Beatbox Calibration** | ✅ Custom per-mic/voice centroids saved locally | ✅ | ❌ |
| **Standalone Built-in Synth** | ✅ Dual-saw + sub + feedback delay + 808s | ✅ | ❌ Needs DAW |

---

<h2 id="features">Core Features</h2>

- **Low-Latency YIN Pitch Engine (`~5.3 ms` hop @ `48 kHz`):** 70 Hz Butterworth high-pass filter, `1536`-sample YIN estimator with parabolic sub-cent interpolation, 5-frame median pitch smoothing, and a 3-frame octave-jump guard.
- **12-Note Tactile Scale Keybed & Auto-Chords:** Lock to 11 scales (defaults to **Pentatonic Minor** so casual humming can't hit a sour note), click any key on the keybed to customize your scale, shift octaves (`-2..+2`), and stack diatonic **Triads**, **7ths**, **Power**, **Octaves**, **Sus2**, **Sus4**, or **Open Triads**.
- **Forgiving Playability State Machine:**
  - Dual-threshold **Noise Gate** + hold timer so sustained humming doesn't chop.
  - **Scoop Filter** (`0..75 ms`) to suppress pitch slides at note attacks.
  - Scale-aware **Note Lock** hysteresis (`0.25..1.10 st`) to stop flutter across wide scale midpoints.
  - **Legato** (glide-friendly) & **Retrigger** modes, plus **Pitch Bend** (`Off`, `Natural` clamped safely in-key, `Continuous`) and **PANIC** (`All Notes Off` across Ch 1–16).
- **2D Vowel Formant Modulation:** Real-time `1024`-pt FFT spectral tracker (`OO → OH → AH → EH → EE`) driving smoothed MIDI CC (default `CC 74` Filter Cutoff) + optional Breath/Envelope CC (`CC 11` / `CC 1`).
- **Beatbox Drum Triggers + 5-Hit Training:** Voiced-vs-unvoiced separation keeps singing from firing accidental drums, while unvoiced transients classify into **Kick** (`36`), **Snare** (`38`), **Hi-Hat** (`42`), or **Clap** (`39`) — click **Train 5x** on any pad to calibrate to your own voice and mic.
- **`Center Voice` & Mic Gain (`+0..24 dB`):** Boost quiet mics cleanly and click **Center Voice** while humming comfortably to map your natural pitch straight to the key's tonic.

---

<h2 id="play-styles">1-Click Play Styles</h2>

Pick a style from the hardware deck depending on what you want to play:

| Play Style | Scale / Voicing | Best For |
| :--- | :--- | :--- |
| **Easy Melody** *(Default)* | Pentatonic Minor • Pitch Bend `Off` • Scoop `34 ms` | Effortless in-key humming with zero wrong notes |
| **Lush Chords** | Natural Minor • `Open Triad` • Hold `175 ms` | Turning single hummed notes into rich pad/synth chords |
| **Groove Arp** | Pentatonic Minor • `Up/Down` `1/8` @ `124 BPM` | Holding one hummed note to drive rhythmic synth arpeggios |
| **Expressive Lead** | Natural Minor • `Legato` • Safe In-Key Pitch Bend | Expressive bends, vibrato, and dynamic loudness velocity |
| **Beatbox Drums** | Melody `Off` • Beatbox `On` • `Ch 10 (FPC)` | Tight kick, snare, hi-hat, and clap finger-drumming by mouth |

---

<h2 id="fl-studio-setup">30-Second FL Studio Setup</h2>

Humdeck runs alongside FL Studio just like Dubler 2 and sends live MIDI over a virtual loopback cable:

1. **Create a Virtual MIDI Port (one-time):**
   - Open **[loopMIDI](https://www.tobias-erichsen.de/software/loopmidi.html)**, type `Humdeck` in **New port-name**, and click **`+`** *(or create a loopback port in Windows 11 MIDI Settings)*.
2. **Select the Port in Humdeck:**
   - Launch `humdeck.exe`, switch to the **`I/O`** mode key, click **`SCAN`** next to **MIDI OUT**, and pick **`* Humdeck`**.
   - *(Optional)* Toggle off **`MONITOR`** in the top bar once FL Studio is making sound.
3. **Enable in FL Studio:**
   - Press **`F10`** (**Options → MIDI Settings**), select **`Humdeck`** under **Input**, and click **Enable**.
   - **Melodies / Chords / Arp** send on **Channel 1** (plays whichever generator is selected in the Channel Rack).
   - **Beatbox Drums** send on **Channel 10** for **FPC** (or toggle **`Ch 1 (Rack)`** in **`DRUMS`** mode to trigger the active Channel Rack drum sampler).

<details>
<summary><b>Tuning, Latency & Troubleshooting Guide (Click to expand)</b></summary>

| Symptom | Quick Fix |
| :--- | :--- |
| **Mic signal is too quiet** | Turn up the **Mic Gain** encoder (`+6` to `+18 dB`) or switch `Mix` → `Ch 1 (L)` under `I/O` if using a 2-channel audio interface. |
| **Room noise triggers phantom notes** | Turn **Noise Gate** clockwise (just above your room's idle dB on the OLED meter, typically `-45` to `-36 dB`). |
| **Notes jump when starting a hum** | Switch to `TRACK` mode and raise **Scoop** to `35–45 ms` and **Note Lock** to `0.75 st`. |
| **No MIDI ports other than Microsoft GS Wavetable** | Make sure **loopMIDI** is running with a port created, then click `SCAN` next to **MIDI OUT** in `I/O`. |
| **Vowel CC filter control in FL Studio** | Right-click any synth cutoff knob in FL → **Link to controller...** → hum `"OO → EE"` so FL auto-detects `CC 74`. |

</details>

---

<h2 id="architecture">Signal &amp; DSP Architecture</h2>

<div align="center">
  <img src="assets/architecture.svg" alt="Humdeck Signal Flow and DSP Pipeline" width="100%" />
</div>

| Module | Responsibility |
| :--- | :--- |
| [`src/dsp/pitch.rs`](src/dsp/pitch.rs) | 70 Hz Butterworth HPF and YIN pitch tracker with parabolic interpolation & octave guard |
| [`src/dsp/theory.rs`](src/dsp/theory.rs) | Keys, 11 scales, custom 12-bit masks, and diatonic chord voicings |
| [`src/dsp/arp.rs`](src/dsp/arp.rs) | BPM-synced arpeggiator and rhythmic chord pulse engine |
| [`src/dsp/state_machine.rs`](src/dsp/state_machine.rs) | 5-frame median smoother, noise gate, scoop filter, midpoint hysteresis, & stuck-note guard |
| [`src/dsp/formant.rs`](src/dsp/formant.rs) | 1024-pt FFT vowel formant tracker (`OO`–`EE`) and breath/envelope CC modulator |
| [`src/dsp/beatbox.rs`](src/dsp/beatbox.rs) | Voiced-suppressed transient onset detector, 10-D classifier, and 5-hit calibration |
| [`src/audio/mod.rs`](src/audio/mod.rs) | `cpal` WASAPI audio capture/output, lock-free `rtrb` ring buffers, and DSP worker |
| [`src/audio/synth.rs`](src/audio/synth.rs) | Built-in detuned dual-saw + sub synth with feedback delay & 808 drum kit |
| [`src/midi/mod.rs`](src/midi/mod.rs) | `midir` WinMM port management, MIDI event stream, and All-Notes-Off panic |
| [`src/ui/mod.rs`](src/ui/mod.rs) | 4-mode hardware deck (`PERFORM`, `TRACK`, `DRUMS`, `I/O`), pitch scope, and scale keybed |
| [`src/ui/theme.rs`](src/ui/theme.rs) | Matte aluminum faceplate theme, DIN/Consolas typography, rotary encoders, and tactile keys |

---

## Building from Source

```powershell
git clone https://github.com/nguyenlean17/humdeck.git
cd humdeck

# Run all 15 DSP & state-machine unit tests
cargo test

# Build & launch optimized release binary (recommended for real-time audio)
cargo run --release
```

Requires **Windows 10/11 (x64)** with MSVC Build Tools and **Rust (stable)**. See [CONTRIBUTING.md](CONTRIBUTING.md) and [CHANGELOG.md](CHANGELOG.md) for details.

---

<h2 id="faq">FAQ</h2>

**Is Humdeck a free Dubler 2 alternative?**  
Yes. Humdeck is 100% free, open-source (MIT), and runs locally with real-time voice-to-MIDI pitch tracking, scale lock, auto-chords, BPM arpeggiator, vowel formant CC modulation, and calibrated beatbox drum triggers.

**Does Humdeck work with FL Studio, Ableton Live, and other DAWs?**  
Yes. Like Dubler 2, Humdeck runs as a standalone controller and routes live MIDI into FL Studio (or any DAW on Windows) over a virtual MIDI loopback port such as loopMIDI or Windows 11 MIDI Loopback.

**Do I need to be a good singer to use it?**  
No. **Easy Melody** defaults to Pentatonic Minor scale lock with a 5-frame median pitch smoother, scoop filter, and midpoint hysteresis so imperfect humming snaps cleanly into key.

---

<h2 id="roadmap">Roadmap</h2>

- [ ] Native **VST3 / CLAP** plugin target via `nih-plug` (zero virtual MIDI cable needed)
- [ ] **macOS** (CoreAudio / CoreMIDI) and **Linux** (ALSA / JACK / PipeWire) support
- [ ] **Ableton Link** tempo sync for the built-in arpeggiator
- [ ] **Audio-to-MIDI Drag & Drop** clip recorder (export hummed takes as `.mid` directly into FL Piano Roll)
- [ ] Experimental local neural **DDSP timbre transfer** (hum → live sax, violin, or brass)

---

<div align="center">

If **Humdeck** helped you catch a melody or beat idea faster, consider giving it a **Star** ⭐

Licensed under the [MIT License](LICENSE).

</div>
