# Per-game emulated controller override and launcher sync diagnostics

- Added the `GamepadOverrideVersion` capability and `rlGamepad` launch parameter so clients can choose the emulated controller model per game (including Steam Controller), while letting live console edits win mid-stream.
- Logged a per-launcher summary when running manual Library Sync so zero-change scans are visible in `butterpollo.log`.
