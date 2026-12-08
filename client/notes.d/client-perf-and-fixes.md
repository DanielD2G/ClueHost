## en
- Added an Enthusiast preset for ultra-low-latency streaming across Desktop and Android.
- Improved high-bitrate GF(2^16) receive throughput with larger 64-datagram batches and zero-copy frame handoff.
- Improved 240-1000 Hz frame pacing and catch-up draining on 60 Hz TVs, boosted async callback threads with ADPF, and reduced GC pauses at 150-500 Mbps.
- Skipped redundant per-frame HDR10+ Binder updates once in-band HDR10+ output is confirmed.
- Fixed GameSir G8+ MFi USB disconnect loop in Controller test.

## desktop
- Always enforce DXGI `SetMaximumFrameLatency(1)` on Windows waitable swapchains and cut VRR scanline spin overhead.
- Fixed Windows packed 4:4:4 sampling fixture probe on dedicated D3D11VA devices.
- Fixed macOS Steam Controller (2026) Bluetooth LE detection.
- Cut LG webOS 4K120 latency with free-run NDL playback (`pts = 0`), bounded decode queue, and throttled render-buffer polling.
