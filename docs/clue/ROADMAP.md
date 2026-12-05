# ClueHost — roadmap

ClueHost is [Clue](https://github.com/DanielD2G/Clue)'s own host: a fork of Vibepollo (`Nonary/Vibepollo`, GPL-3.0) starting from the **2.24.0** tag of `canary`, the same version running today on the reference PC. The rules from `ClueClient/AGENTS.md` apply:

- No optimization goes in without a measurement against the baseline.
- Input has priority over video and audio.
- No pipeline queue grows beyond one frame.
- The stock Moonlight and Artemis clients keep working. Any improvement that needs the client is negotiated as an optional extension.

Agreed with the user on 2026-12-02: phase 0 first, then **input**, then **capture and smoothness**, and finally the extensions.

## Where the latency is today

Clue measurements (TB323FU at 165 Hz, HEVC 150 Mbps, Vibepollo P1 with forced split-frame):

| Segment | p50 | Source |
|---|---|---|
| Host, from `snapshot` to before sending (`hostLatency01ms`) | 1.5 ms | `frames.csv` |
| Network and assembly | ~0–2 ms | Clue trace |
| Decode | 2.7 ms | Clue trace |
| Complete frame → actual display | 17.4 ms | SurfaceFlinger |
| Button → queued frame (POCO Pad, 120 Hz) | 33 ms, of which ~22 ms are "host + network" without breakdown | `photon.sh` |

`hostLatency01ms` **does not include** the wait for the capture grid or the send, so it underestimates the host's real latency (see F2).

## Host hot path (2.24.0)

| Stage | What it does | File | Assessment |
|---|---|---|---|
| DDA capture | Sleeps until a fixed grid at the client's fps and then does `snapshot(0ms)` | `src/platform/windows/display_base.cpp:509-546` | Half a period of waiting on average (~3 ms at 165 fps), one in the worst case. Not included in `hostLatency` |
| DDA capture | Blocking `AcquireNextFrame`, `CopyResource` with keyed mutex | `display_base.cpp:341`, `display_vram.cpp:2714` | Fine |
| WGC capture | Out-of-process helper: up to 3 copies, 2 hops and 2 keyed mutexes | `tools/sunshine_wgc_capture.cpp:1867-2016` | `ddx` is used; off the path |
| Conversion | Pixel shader on another device, `AcquireSync(0,3000)` | `display_vram.cpp:507-680` | Fine |
| GPU priority | REALTIME (HIGH with HAGS unless `nv_realtime_hags`) | `display_base.cpp:1134-1179` | Fine |
| Capture → encode | Single-slot `safe::event_t`, newest overwrites | `src/video.h:113`, `video.cpp:3424` | Fine (no queue) |
| NVENC | P1, ULL, CBR, 1-frame VBV, no B-frames, synchronous with one frame in flight | `src/nvenc/nvenc_base.cpp:385-498, 940-1083` | Fine. Split-frame and two-pass already configured in `sunshine.conf` |
| Encode → send | 32-slot `queue_t` that is flushed on overflow; hop to `videoBroadcastThread` | `video.cpp:3737-3765`, `stream.cpp:2414` | One thread hop; 2–3 full-frame memcpys |
| FEC | Per-block RS on the send thread, allocates per block | `stream.cpp:1302-1378` | Fine |
| Pacing | Fixed 800 Mbps, the next frame waits for the previous one's tail | `stream.cpp:2752, 2955, 3102` | ~0.3 ms per frame at 1 GbE: low |
| Input | A single `task_pool` thread, normal priority, shared with other tasks | `src/main.cpp:725`, `src/input.cpp:2081-2219` | **Risk**: input can wait behind other tasks |
| ENet control | `iterate(5ms or 150ms)`, one event per pass | `stream.cpp:2295` | Rumble can wait up to 150 ms without incoming traffic |
| Audio | Shared WASAPI (~10 ms), 5 ms Opus | `platform/windows/audio.cpp:410` | Acceptable |
| Extensions | `x-ss-video.captureTiming` (capture timestamp + clock sync), FEC status `0x5502`, RFI | `rtsp.cpp:2169`, `stream.cpp:1744` | Basis for F3 |

## Status (2026-12-02)

| Phase | Status | Detail |
|---|---|---|
| F0 build and install | Done | MSYS2 UCRT64 + .NET 8 SDK; `tools/clue/install.sh`, `setup-admin.ps1` (firewall + `ClueHostService`), `switch.ps1` |
| F0 A/A baseline | Done, 1 run per host | ClueHost = Apollo within 0.1 ms. The content did not reach 165 fps (see report) |
| F0.4 instrumentation | Partial | present→snapshot and receive→inject logs. The per-frame encode/send log is missing |
| F1 input | Implemented | Dedicated high-priority thread. At idle, receive→inject = 0.03 ms. A/B under contention is missing |
| F2 follow-present | Implemented, off by default | On the host, −2 ms of present→snapshot. With a synchronized clock (F3), capture→display does not change (±1 ms between rounds) |
| F3 captureTiming | Done (instrumentation) | ClueHost sends the DWM present and Clue (`feat/capture-timing`) negotiates, syncs the clock and records capture→complete (p50 ~5 ms) and capture→display. The vsync phase report and per-frame feedback are missing |
| Windows only | Done (whole files) | Branch `clue/windows-only` merged. `#ifdef` blocks in shared files and Linux submodules remain |
| Native app, stage 1 | Done | `cluehost-app.exe` (Rust/GPUI) with control pipe `\\.\pipe\ClueHost.Control`, tray and the Pair section ("Momento" design). `install.sh` installs it. A/B: the host does not change (hostLatency 1.7 / 2.0 ms in both builds) |
| Native app, stages 2–4 | Done | Apps, Video, Display, Input, Audio, Advanced, Logs and Maintenance pages, in English. Settings come from `assets/clue/settings_schema.json` (`settings.*`, `devices.*` commands); apps via `apps.*` with base64 covers; logs via `logs.read` (offset + `file_id` that changes on rotation); status via `maintenance.status`; update check against GitHub releases (notice and link only). `cluehostctl call <cmd> [json]` to test the pipe by hand |

Reports: [measurements/2026-12-02-f0-f1-f2.md](measurements/2026-12-02-f0-f1-f2.md), [measurements/2026-12-02-f3-capture-timing.md](measurements/2026-12-02-f3-capture-timing.md) and [measurements/2026-12-03-native-ui-stage1.md](measurements/2026-12-03-native-ui-stage1.md).

## Phases

### F0 — Bootstrap and baseline

1. **Build on Windows.** MSYS2 UCRT64 with the packages from `ci-windows.yml` and `cmake -B build -G Ninja`. No WebRTC or own drivers: the drivers from the Apollo install are reused.
2. **Install without overwriting Apollo.** Portable package (`package_portable`) in `C:\ClueHost`, with its own config and the credentials copied over, so the already-paired tablet recognizes it. To switch hosts: stop `ApolloService`, run ClueHost and then restore the service. `tools/clue/` has scripts to switch both ways.
3. **Baseline.** With `ClueClient/tools/sweep.sh 120 "forceh265 150000 165"`, two runs against stock Vibepollo 2.24.0 and two against unmodified ClueHost, alternated. Our build has to match the official one (A/A control). For input, `photon.sh` with `tools/host/gamepad-photon.html`.
4. **Host instrumentation.** Per-frame log (capture → encode → first and last packet sent) and per input event (receive → inject), to break down what `hostLatency01ms` does not see today.

**Risk:** low. The local build may differ from the official one (WebRTC, TrueHDR, signing), and the A/A detects that.

### F1 — Input (top priority)

- **Dedicated input thread** with high priority (and MMCSS), instead of the shared `task_pool`. Processing and injection happen as soon as the packet arrives; `batch()` coalescing only kicks in if the thread falls behind.
- **Instrumentation:** ENet receive → `SendInput`/ViGEm, with p50 and p99 in the log.
- **Measurement:** `photon.sh` 100 presses × 2 runs per variant, alternated, plus the receive → inject segment from the log.
- **Expected gain:** lower input p99 when the `task_pool` is busy. At idle, p50 may not move.
- **Risk:** low. Event order and the contract with VHF and ViGEm have to be preserved.

### F2 — Capture that follows the present (smoothness and video latency)

- With DDA, instead of sleeping until the grid and sampling, wait for the frame with `AcquireNextFrame(timeout)` and send it as soon as it arrives. The grid stays only as a rate cap: if it arrives before the next slot, it is sent anyway and the slot shifts. It sits behind a config option, so A/B comparison is possible.
- **Measurement:** `hostLatency01ms` does not capture this improvement. It is measured with the present → snapshot offset from the new host log and, on the client side, with complete → display and SurfaceFlinger cadence (`sweep.sh`).
- **Expected gain:** ~half a period of waiting on average (~3 ms at 165 fps) between the game's present and the capture.
- **Risk:** medium. With desktop content at 660 Hz (virtual display at 4×) the frame rate or the timestamp jitter may increase. The rate cap guards against it.

### F3 — Host↔client extensions (`x-clue-*`)

- **Vsync phase report** from client to host: the host aligns its capture/encode grid to the panel's phase and removes clock beating (~50 s cycle at 120.02 fps).
- **Per-frame feedback:** completion and presentation per frame. Useful for rate control and to close the latency loop.
- Negotiated in the SDP with our own prefix, after the stock lines, and with our own range of control types (for example `0x7A00`–`0x7AFF`). The `captureTiming` clock sync is reused.
- **Measurement:** SurfaceFlinger cadence (repeats per minute) and complete → display.
- **Risk:** medium. Needs changes in the client's `moonlight-common-c`.

### Later

- **Windows only.** ClueHost is developed for Windows only (decision of 2026-12-02). The Linux, macOS and FreeBSD code (`src/platform/linux`, `src/platform/macos`, their workflows and packaging) can be deleted whenever convenient. Meanwhile it is neither maintained nor tested.
- Pipelined sending by slices (slice i → FEC block i), if NVENC on Blackwell delivers partial output.
- Pacing based on the real link instead of a fixed 800 Mbps (small gain at 1 GbE).
- Adaptive FEC with the `0x5502` report and LTR with ACK.
- IddCx frame-push capture (already an opt-in in 2.24.0): measure it against DDA.

## How we measure

| Tool | What it gives |
|---|---|
| `ClueClient/tools/sweep.sh 120 "forceh265 150000 165"` | SurfaceFlinger cadence, complete → display, decode, `hostLatency01ms` and what the host logged in that run |
| `ClueClient/tools/measure.sh` | One run in one pacing mode |
| `ClueClient/tools/photon.sh 100` | Button → queued frame, without a camera |
| ClueHost per-frame log (F0.4) | Capture, encode and send on the host clock |

Always alternated runs (A, B, A, B) of at least 120 s. Results go to `docs/clue/measurements/`.

## Update 2026-12-02 (afternoon): 165 fps and breakdown

- **Content at 165 fps:** achieved with Chrome without vsync and the host's RTSS limiter. New baseline: capture→display ~22–24 ms and capture→complete ~4.8 ms ([report](measurements/2026-12-02-165fps-host-breakdown.md)).
- **F2 removed:** with the virtual display at 4× it monopolized the D3D11 lock and left the stream at 18 fps.
- **Host at its floor:** present→sent ~2.5 ms, with NVENC ~1.5 ms (forced split saves 1 ms; AV1 is not faster).
- **Input:** with the native app `tools/clue/photon`, button→queued frame is ~17 ms. The Chrome page added ~48 ms. ViGEm and VHF give the same result.
- **Next big segments, outside the host:** SurfaceFlinger on the tablet (~17 ms) and Wi-Fi (~2 ms each way). On the host side only tenths of a millisecond remain.

## Finding 2026-12-02 (night): the virtual display was rendering in software

With a native noise generator (`tools/clue/photon/clue_noise.cpp`, changes every pixel on every frame at exactly 165 fps), capture did not go above **~50 fps** and the app itself not above **~76 fps**: `Present` was blocking. The GPU was idle and `WUDFHost.exe` (the process of the `sunshinevirtualdisplaydriver.dll` driver) was at **100 % of one core**.

- **Cause:** the driver had `D3D10Warp.dll` loaded (software rendering). In ETW (provider `3d5d3bd9-8500-4523-9334-583f4b5e6f80`) every swapchain assignment showed this sequence: `RenderDeviceFallback`, with `D3D11CreateDevice` on the RTX (correct LUID) failing with `0x8007000E` (`E_OUTOFMEMORY`); then a WARP device, and `SwapChainSetDevice` failing with `E_INVALIDARG`. That happened 318 times in 6 s.
- The driver process had **83 874 handles** open, accumulated since 14:30 over dozens of streams. There is a leak in the driver (or in IddCx) that ends up exhausting the process's GPU resources.
- **Effect:** every frame goes through the CPU. With full-screen motion (games), capture drops to ~50 fps and stutters appear. Apollo is affected the same way, since it uses the same driver. It probably explains the "49 fps" with Apollo.
- **Immediate fix:** reboot the PC. `pnputil /restart-device` leaves the device pending a reboot.
- **Pending:** find the leak in `third-party/libvirtualdisplay` (`driver_main.cpp`, swapchain assignment and release cycle) and have ClueHost detect the fallback to WARP (`WUDFHost` handles or `D3D10Warp.dll` loaded) and warn.

## Update 2026-12-02 (night): spikes eliminated

[Report](measurements/2026-12-02-peaks.md).

- After rebooting, the virtual display goes back to the GPU: real noise at 165 fps, capture every 6.06 ms exactly and `hostLatency` p99 of 1.6 ms. ClueHost detects and warns if the driver falls back to WARP again.
- **Minimum QP enabled by default** (HEVC 23): the frame after a still scene drops from 2.5 MB to 710 kB, and queue→present p99 from ~120 ms to ~23 ms.
- FEC no longer turns off on large frames: it lowers the percentage to fit in 4 blocks.
- DSCP verified in capture: video CS5, audio and control CS7.
