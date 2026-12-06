# Audio reconnect stability and startup capture timing

- Skipped redundant Windows audio format writes and default-endpoint switches when the virtual speaker is already configured at 48 kHz with the requested channel layout, preventing multi-second audio stalls and silent games (such as Forza Horizon 6) after reconnecting.
- Deferred restoring the virtual speaker's channel format while it remains the active Windows default endpoint so running games are not reset to stereo mid-session.
- Started the WASAPI low-latency keepalive before loopback capture initialization and ignored initial capture priming jumps so streams no longer emit a false `audio_loss` warning immediately after connecting.
