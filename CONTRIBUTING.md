# Contributing to Humdeck

Thanks for your interest in improving **Humdeck**!

## Development Setup

- **OS:** Windows 10/11 (x64) with MSVC build tools (for WASAPI / WinMM bindings)
- **Toolchain:** Stable Rust (`rustup toolchain install stable`)

### Useful Commands

```powershell
# Format code
cargo fmt

# Run DSP unit tests
cargo test

# Build and run the app in release mode (recommended for low-latency audio)
cargo run --release
```

## Guidelines

1. Keep audio callbacks lock-free and allocation-free (communicate with the DSP/UI threads via `rtrb` or snapshot state).
2. Parameterize all DSP constants by the active stream `sample_rate` (do not assume `48000 Hz`).
3. Ensure `cargo fmt --check` and `cargo test` pass with zero warnings before opening a pull request.
4. Add unit tests for new DSP modules or theory helpers.
