## en
- Hardened Android decoder stall recovery, trackpad cursor visibility, and Steam Controller 2026 BLE disconnect and Guide-hold handling.

## desktop
- Fixed Gamescope HDR streams opening to a black screen by defaulting to scRGB output with PQ fallback and `NIGHTJAR_GAMESCOPE_PQ=1` opt-in (#263).
- Fixed Steam Controller 2026 capacitive grip and stick touch cancelling Guide-button holds (#264).
- Fixed macOS direct VideoToolbox fallback to a cached FFmpeg decoder prematurely triggering frame-1 decoder resets.
