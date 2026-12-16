## Summary
Describe what changed and why.

## Checklist
- [ ] `cargo fmt --check` passes cleanly
- [ ] `cargo test` passes with zero warnings
- [ ] Audio callbacks (`cpal`) remain lock-free and allocation-free
- [ ] DSP changes respect dynamic `sample_rate` (no hardcoded `48000 Hz`)
