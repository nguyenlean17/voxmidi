# Changelog

All notable changes to **Humdeck** are documented in this file.

## [0.2.0] - 2026-12-16 — *Effortless Musicality*

### Added
- **BPM-Synced Arpeggiator** (`Up`, `Down`, `Up/Down`, `Chord Pulse`, `Random`) with `1/4`, `1/8`, `1/8T`, and `1/16` rates, BPM control, and gate slider.
- **1-Click Play Style Presets** (`Easy Melody`, `Lush Chords`, `Groove Arp`, `Expressive Lead`, `Beatbox Drums`) in a top studio preset bar.
- **`◎ Center Voice` Calibration** to map your comfortable humming pitch directly onto the active Key's root note.
- **Mic Input Gain Boost** (`0..+24 dB`) before the pitch & onset stage.
- **Lush Upgraded Monitor Synth** with detuned dual-saw oscillators, warm sub sine, smoother `210 ms` release, and a lock-free `220 ms` feedback delay.
- Repository polish: custom SVG architecture diagram, GitHub issue/PR templates, and automated Windows release workflow.

### Fixed
- **Voiced vs. Beatbox Separation:** YIN pitch detection now runs before beatbox classification with a 3-hop (`~16 ms`) confirmation window so normal humming onsets never trigger accidental drums or block melody notes.
- **Pentatonic Midpoint Flutter:** Added a 5-frame median pitch smoother and scale-aware midpoint hysteresis so wide scale gaps don't chatter.
- **Out-of-Key Pitch Bend:** Clamped `Natural` pitch bend safely within `±0.40` semitones and defaulted `Easy Melody` to `Pentatonic Minor` + `Pitch Bend Off` for rock-solid autotune.
- **Soft Humming Velocity:** Raised dynamic velocity floor from `36` to `64` and enabled fixed velocity (`98`) by default in `Easy Melody`.

## [0.1.0] - 2026-12-14 — *Initial Release*

### Added
- Real-time YIN pitch tracking with 70 Hz Butterworth high-pass filter and 3-frame octave-jump guard.
- Circular 12-note scale wheel with 11 built-in scales, custom note toggling, and diatonic auto-chords.
- Dual-threshold noise gate, scoop filter, legato/retrigger modes, and 2D FFT vowel formant CC modulator.
- 4-pad beatbox classifier (**Kick**, **Snare**, **Hi-Hat**, **Clap**) with 5-hit calibration and WinMM MIDI output for FL Studio.
- Initial project release (originally under `voxmidi`, later renamed to **Humdeck**).
