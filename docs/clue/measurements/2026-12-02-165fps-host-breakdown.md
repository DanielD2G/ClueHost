# 2026-12-02 — ClueHost at 165 fps: host, encoder and native input breakdown

**Client:** TB323FU at 165 Hz, Clue `feat/capture-timing` (with `captureTiming` and a synchronized clock). Home Wi-Fi.
**Host:** ClueHost (`ClueHostService`) alone, without Apollo. HEVC P1 with forced split-frame, 150 Mbps. Virtual display at 660 Hz (4×). `min_log_level = debug`.

## Content at a real 165 fps

**Why it didn't reach 165:** Chrome syncs the page to vsync and didn't render it at 165. With ClueHost it ran at 120, and with Apollo sometimes at ~49.

**How it was fixed:** the ClueHost test apps ("Clue Bitrate Test" and "Clue Photon") now start Chrome with `--disable-gpu-vsync --disable-frame-rate-limit`. The host's RTSS limiter then pins the content at 165. It's the same setup as a game without vsync and with a limiter.

| Run | Stream fps | 1x cadence | Decode p50 | Complete→screen p50 | Capture→complete p50 / p99 | Capture→screen (sched.) p50 / p99 | `hostLatency` p50 / p99 |
|---|---|---|---|---|---|---|---|
| B165-grid-1 | 165.03 | 99.6% | 3.25 | 17.46 | 4.73 / 8.67 | 22.07 / 28.59 | 2.1 / 3.1 |
| B165-grid-2 | 165.02 | 99.7% | 3.13 | 19.17 | 4.93 / 10.31 | 24.13 / 26.81 | 2.1 / 3.1 |
| B165-stages-1 | 165.02 | 99.6% | 3.16 | 18.20 | 4.85 / 9.16 | 23.11 / 28.97 | 2.1 / 3.1 |

This is the new reference baseline.

- Capture→screen varies by about 2 ms between identical runs. The difference comes almost entirely from queue→present in SurfaceFlinger (16.7–18.8 ms p50), that is, from the client side.
- Note: the ClueHost log says "Display refresh rate [120Hz]", but that refers to the physical monitor. The virtual display was at 660 Hz (`Win32_VideoController`).

## F2 (follow-present) was removed

With the virtual display at 660 Hz, follow mode left the stream at **18 fps**, with a `hostLatency` p50 of 27 ms. The capture thread stays blocked in `AcquireNextFrame` the whole time and hogs the D3D11 device lock, which the encoder also needs. This is the problem the original comment next to `sleep_for(10ms)` warns about.

Since it also showed no end-to-end gain (F3), the mode was removed. The present→snapshot log stays.

## Where the time goes on the host (165 fps, log averages)

| Segment | ms |
|---|---|
| DWM present → snapshot (`Clue capture present->snapshot`) | 0.4 |
| Snapshot → encode call (conversion + handoff to the queue, `Clue snapshot->encode start`) | 0.2 |
| Encode call, NVENC (`Video encode call duration`) | 1.4–1.9 |
| Encoder queue → send thread (`Video packet queue latency`) | 0.07 |
| FEC + frame send (`frame's overall network latency`) | 0.10 |
| **Present → last packet sent** | **~2.5** |

Capture→complete on the client is ~4.8 ms, so ~2.3 ms is Wi-Fi airtime plus clock skew. **The host is at its floor: almost all of it is NVENC.**

### Encoder variants (45 s per variant, average of the encode call)

| Variant | Encode |
|---|---|
| HEVC P1, forced split (current) | 1.57 ms |
| HEVC P1, no split | 2.51 ms |
| AV1 P1, forced split | 1.55 ms |

Split-frame saves ~1 ms. AV1 doesn't encode faster and decodes ~0.5 ms slower on the client (2026-11-08), so **HEVC with forced split is still the best option**.

## Input: native photon

`tools/clue/photon/clue_photon.cpp` is a native app: borderless window, D3D11 with flip and tearing, ~1 ms XInput polling, and a present as soon as the A button changes. It is installed at `C:\ProgramData\Clue\clue_photon.exe` as the ClueHost app "Clue Photon Native" and is read by the same Clue `photon`.

| Run | Content | Controller | Button → queued frame p50 / p95 / p99 |
|---|---|---|---|
| photon-165-1 | Chrome (`gamepad-photon.html`) | ViGEm X360 | 65.6 / 91.6 / 130.4 |
| photon-165-vhf-1 | Chrome | VHF | 61.8 / 88.7 / 101.8 |
| native-1 | **native** | ViGEm | **16.8** / 22.1 / 23.6 |
| native-vigem-2 | native | ViGEm | 17.3 / 21.4 / 34.7 |
| native-vhf-1 | native | VHF | 17.0 / 64.0 / 108.3 |
| native-vigem-3 | native | ViGEm | 17.6 / 21.3 / 23.2 |
| native-vhf-2 | native | VHF | 17.2 / 22.1 / 31.2 |

**Reading:**

- **Chrome added ~48 ms** (the Gamepad API and its render pipeline). That's also why the H3 baseline (33 ms, POCO Pad) was inflated by the browser.
- **The real button → frame is around 17 ms.** The host contributes ~3 ms: receive→inject 0.03 ms (F1), XInput polling ~0.5, present→snapshot ~0.5 and snapshot→sent ~2.2. The rest is network round trip, decode (~3.2) and release (~0.6).
- **ViGEm and VHF perform the same** at p50. There was a single bad p95 with VHF (64 ms). ViGEm stays, since it's the automatic choice for an Xbox client.
- With content that changes little, the capture grid adds no wait: present→snapshot averages 0.3–0.8 ms, with a maximum of ~6 ms.

## Conclusion

Only tenths of a millisecond are left on the host side; NVENC sets the floor (~1.5 ms). The large segments are outside the host:

- SurfaceFlinger queue→present on the tablet: ~17 ms, about 3 vsyncs at 165 Hz.
- Network: ~2 ms each way.
- Decode: ~3.2 ms.
