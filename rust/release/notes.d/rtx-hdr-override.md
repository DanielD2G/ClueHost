# RTX HDR override and display-mode transitions

- Stopped client `rlRtxHdr` / `rlRtxVideo` launch parameters from overriding explicit per-device or per-app Off settings on the host, and made per-app RTX HDR a three-state setting (host / on / off) in the web console so explicit Off persists.
- Included effective display HDR mode in virtual display reuse checks so switching between RTX HDR and native Windows HDR reconfigures the display cleanly instead of reusing an SDR display, and logged the setting source when RTX HDR activates.
