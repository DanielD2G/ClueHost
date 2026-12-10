# Rubylight and Nightjar compared with ClueHost and Clue

**Date:** 2026-12-10. **Status:** study. Nothing was implemented; nothing in this repo or in the Clue repo was changed.

**Question.** Rubylight and Nightjar are a host and a client in the Moonlight family that the owner tried and found very good. What do they do better than ClueHost and Clue? What are we missing? What do we already do better?

**Sources.**
- **Their code.** Both public repositories were cloned into a scratch folder outside this repo and read:
  - `RamazanKara/Rubylight` at `78cdd1870` (2026-12-10, tag `v7.8.3-rc.2`).
  - `RamazanKara/nightjar` at `22065a162` (2026-12-09, `v7.8.1`).
- **Our code.**
  - This repo at `3e256eaef` (`master`).
  - Clue at `origin/main` `a2f05d85`, read with `git show`. The local Clue checkout is 92 commits behind and was not touched.
- **Rubylight installed on the owner's PC.** Version 7.8.2 was installed on 2026-12-10 and used from the TB323FU tablet with Nightjar. Its log (`C:\ProgramData\Butterpollo\config\logs\butterpollo.log`) and `session-history.json` were read without touching the service, its configuration or its credentials. This is the only real-hardware evidence in this study from the owner's own setup.
- **No binaries were run.** Neither project's binaries were installed or run by this study, and the tablet was not touched.

**Tags.** Each claim carries one:
- **[code]**: verified in source, with a path.
- **[doc]**: stated only in their docs.
- **[log]**: seen in the owner's Rubylight log.
- **[inference]**: my conclusion.

**Paths.**
- `RL/` = Rubylight repo root.
- `NJ/` = Nightjar repo root.
- `CH/` = this repo.
- `CL/` = `Clue/ClueClient/` on `origin/main`.

**Effort scale** (same as `pending-work.md`): XS under 1 h, S a few hours, M 1–3 days, L 1–2 weeks, XL more than 2 weeks.

---

## 1. Summary

**What they are.**
- Rubylight is a Windows-only host for AMD and NVIDIA, written in Rust.
- Nightjar is its client: Android, Android TV, Windows, Linux and macOS, also in Rust (engine) and Java (Android UI and decoding).
- One person, RamazanKara, writes both, in one repository. Both are GPL-3.0.
- Rubylight started exactly where ClueHost started: as a fork of Vibepollo (then called Butterpollo). The C++ host was then replaced by a Rust rewrite. Nightjar is a moonlight-android fork whose moonlight-common-c engine was replaced by a Rust engine.
- Both projects are two to three months old and release several times a day.

**Why it feels good.** The verified reasons that matter for the owner's goals:

1. **Phase lock** [code][log]. The client reports, every 500 ms, how early its frames reach the display latch. The host shifts its capture clock so frames arrive just before the latch, at the panel's exact refresh period. This removes the slow phase drift between the PC's 165 Hz and the tablet's 165 Hz. It was active in every tablet session in the owner's log.
2. **Driver-push capture from their own virtual display** [code][log]. On the owner's PC the capture stage takes about 0.05 ms and the frame is claimed almost immediately. Present to the last packet sent is about 2.6 ms at 3040×1904, 165 fps, AV1.
3. **A host that reacts to the network** [code]. It lowers the bitrate on unrecoverable loss or a standing queue and probes back up. It tells the client when it does so. It can size FEC from the client's loss reports, re-encode an oversize scene cut as a keyframe that fits in FEC, and pace packets differently for Wi-Fi clients.
4. **A client that survives drops** [code]. It reconnects automatically into the running game (up to 5 tries in 60 s), holds input during short silences, and can follow an IP change on Rubylight.
5. **A per-chip decoder setup and async MediaCodec by default** on Android [code].

**What we lack most**, in order of value for the owner (details in section 6):
1. Phase lock between the host capture clock and the tablet's display latch.
2. A runtime network controller on the host: bitrate down and up, adaptive FEC, a link notice to the client.
3. Automatic reconnect into the running game in Clue.
4. Driver-push capture as the default capture path. ClueHost already contains an experimental one, compiled out.
5. Per-frame host stage timing sent to the client, so Clue's overlay can say where a stutter came from.

**What we already do better or equally well:**
- Clue's presenter is tuned and measured on the actual tablet at 165 Hz. Nothing in Nightjar has been measured on a Snapdragon 8 Gen 1-class device or a 165 Hz panel.
- ClueHost's NVENC path has been measured on the owner's NVIDIA GPU. Rubylight's own hardware matrix says its NVENC path has essentially not been run on NVIDIA by its author, although the owner's log shows it working.
- Clue sends controller state redundantly over an unreliable channel.
- We have the four launch modes, including Xbox mode.
- We have a smaller, focused codebase.

**First steps** (section 8):
1. A one-evening A/B on this PC: Rubylight + Nightjar vs ClueHost + Clue, same game, same tablet.
2. Phase lock, in both repos.
3. A host link-rate controller with link notices.
4. Auto-reconnect in Clue.
5. Measure the frame-push capture we already have.

---

## 2. What each project is

| | Rubylight | Nightjar |
|---|---|---|
| Role | Host (server) | Client |
| Platforms | Windows 10/11, AMD Radeon (AMF) and NVIDIA (NVENC). Quick Sync and software encoders were removed in 3.0 [code: `RL/docs/architecture.md`] | Android phone/tablet, Android TV, Fire TV, Windows, Linux, macOS; iOS is listed in the README but was not checked [doc] |
| Language | Rust (about 664k lines under `rust/`, drivers and tests included); Svelte web console [code] | Rust engine `nightjar-core` (about 529k lines under `protocol/`, about 279k of them desktop crates) + Java Android app (about 216k lines, no Kotlin) [code] |
| Forked from | Vibepollo 2.0.0-beta.3 (as "Butterpollo 1.x"); the C++ host was removed after tag `2.0.0-rc.23` and replaced by Rust [code: `RL/docs/butterpollo-cpp.md`, git history with Sunshine, Apollo and Vibepollo authors] | moonlight-android (history from 2013-09-21); moonlight-common-c removed, there is no C streaming engine left [code: `NJ/app/src/main/java/.../RustBridge.java:7-10`] |
| Licence | GPL-3.0-only | GPL-3.0 |
| Maintainer | Ramazan Kara (GitHub `RamazanKara`), plus occasional contributors | Same person; Nightjar is developed inside the Rubylight repo (`RL/client/`) and mirrored to its own repo [code: `NJ/docs/code-map.md:7`] |
| Created | 2026-09-29 (repo); Butterpollo C++ releases before that | 2026-10-07 |
| Activity | 20,638 commits in total, 3,673 in the last 30 days. Releases on 2026-12-07, 12-08 (×3), 12-09 (×3), 12-10. 462 stars, 12 open issues | 8,687 commits. Releases 7.4.0 to 7.8.1 between 12-06 and 12-09. 339 stars, 26 open issues; on Google Play as `com.butterpollo.client` |
| Compatibility | Any Moonlight client; extras are gated by capability | Any Moonlight host; extras only when the host advertises them |

**How they are built** [inference]. The commit volume, the `AGENTS.md`/`CLAUDE.md` files and the house rules point to heavy use of AI coding agents, much like this project. That matters in two ways:
- Their docs often lag the code. Section 7 lists contradictions found while reading.
- Breadth runs far ahead of hardware validation. Their own `RL/docs/hardware-matrix.md` lists only AMD test hardware, a Retroid Pocket 6, a TCL TV and an Intel NUC. Every NVIDIA row is "Experimental", backed by fake-driver tests (`RL/docs/hardware-matrix.md:14,20,30`).

**Names.** There was no ambiguity. Both names lead to the same author's repositories, and each README names the other. No other project with either name exists in the streaming ecosystem.

---

## 3. Evidence from the owner's PC (Rubylight 7.8.2, TB323FU, Nightjar)

From the log and session history, 2026-12-10 between 04:31 and 04:41 UTC. Five "Desktop" sessions were run, plus a game started inside one of them.

| What | Value | Source |
|---|---|---|
| Stream mode | 3040×1904 at 165 fps, AV1 8-bit SDR, 76.6 Mbps requested (one session at 239 Mbps) | `session-history.json` [log] |
| NVENC config | Preset P1, CBR, two-pass at quarter resolution (`multipass=1`), temporal AQ off, split-frame forced by "budget" across 2 engines (3040×1904×165 is above their 500 Mpix/s rule), D3D12, 2 frames in flight, 8 references, RFI on. That matches the Balanced preset, which also turns spatial AQ on [code] | `nvenc::config` line at 04:32:04 [log] |
| Capture | `idd-push` from Rubylight's own virtual display, which ran at **330 Hz (2× the stream)** | `run::timings` warnings [log] |
| Host stages, steady desktop motion (p50/p95/p99, ms) | capture 0.05/0.09/0.11, claim 0.02/0.03/0.06, convert 0.27/0.41/0.42, encode 2.21/2.36/2.42, send 0.01/0.01/0.02 | `stream timings` 04:32:19 [log] |
| Present → last packet sent | **2.60 / 2.72 / 2.79 ms** (p50/p95/p99); send interval p99 6.6 ms against a 6.06 ms period | same line [log] |
| Phase lock | "phase lock applied … interval_ns=6060606" every 10 s; "stands aside" when the source presents at or below the stream rate (a static desktop) | `stream::video` lines [log] |
| Negotiated extras | Host timing reports on, link notices on, QoS tagging of video and audio traffic, adaptive burst pacing for a wireless client (`client_wireless=true`, `client_recv_buf_kib=5632`) | `control::qos`, `video_send::recovery` [log] |
| Game behaviour | A game in exclusive fullscreen changed the virtual display from 330 Hz to 120 Hz and later to 240 Hz; Rubylight detected this and warned that capture was below the stream rate | `run::timings` warnings 04:40 [log] |

**How this compares with ClueHost** [inference]. The numbers are not directly comparable. ClueHost's baseline (`ROADMAP.md`) is `hostLatency01ms` p50 1.5 ms for HEVC at 150 Mbps. That figure starts at the snapshot, so it leaves out the wait for the capture grid, about half a period on average (~3 ms at 165 fps). Rubylight's "present → sent" starts at the game's present, so it includes that wait. If the estimate holds, Rubylight's host path is roughly 1.5–2 ms shorter on average at 165 fps, and steadier, because the capture wait is gone. This needs the A/B in section 8 before anyone acts on it.

---

## 4. Area-by-area comparison

The **We** column covers both ClueHost (host) and Clue (client).

### 4.1 Latency pipeline

| Topic | Rubylight / Nightjar | We | Verdict |
|---|---|---|---|
| Capture source | Own IddCx driver pushes each composed frame into a 4-texture ring with fences. The host takes only the newest; the driver drops instead of waiting. Default on its own virtual displays (`RL/rust/windows/graphics/src/capture/idd_push.rs:1-17`, `RL/rust/drivers/rubylight-vdisplay-proto/src/ring.rs`). WGC in a user-session worker; DDA as fallback and on lock/UAC screens [code] | DDA by default (`CH/src/config.cpp:931`), capture sleeps to a fixed grid at the client fps (`CH/src/platform/windows/display_base.cpp:530-589`). An **experimental frame-push path from libvirtualdisplay exists but is compiled out** (`SUNSHINE_ENABLE_FRAME_PUSH_CAPTURE`, default OFF, `CH/cmake/dependencies/libvirtualdisplay_source.cmake:6`; `CH/src/platform/windows/display_frame_push.*`) [code] | **They do better.** We have a starting point |
| Virtual display refresh | 2× the stream rate by default (`legacy`), with 4×, 480 Hz and 1000 Hz (VRR) modes (`RL/rust/core/media-policy/src/framegen.rs:155-189`) [code][log: 330 Hz] | Display created at the client refresh, multiplied only for framegen (`CH/src/display_helper_request_helpers.cpp:431-450`) [code] | Different. Their 2× choice was measured on AMD in their C++ days (`RL/docs/butterpollo-cpp.md`) [doc] |
| Capture timing vs client display | **Phase lock** `0x5530`: the client reports slack to the latch every 500 ms (frames, refresh period, p10 lead, p10–p90 spread). The host moves the capture interval so the early edge lands 1.5 ms before the latch, at most 250 µs per step. 3 s timeout; stands aside under VRR and for slow sources. On by default (`RL/client/protocol/core/src/phase_lock.rs:1-67`, `RL/rust/core/media-policy/src/phase_sync.rs`, `RL/rust/core/config/settings.toml:2306`) [code][log] | None. Clue's presenter absorbs drift with hysteresis, at most one drop per beat (`CL/app/src/main/java/com/clue/video/PresentPolicy.java:17-20`). `ROADMAP.md` lists "the vsync phase report" as missing under F3 [code][doc] | **We lack it.** Top item |
| Encoder (NVIDIA) | Native NVENC on D3D12 with a GPU fence wait; P1; CBR; one-frame VBV; no B-frames. Three presets: Balanced (default; quarter-res two-pass, spatial AQ, auto split at ≥500 Mpix/s, 2 in flight), Lowest latency (no two-pass, forced split, 1 in flight), Reference quality. A frame-time guard steps down to a faster preset when the encode would exceed 65% of the frame interval (`RL/rust/core/media-policy/src/nvenc.rs:408-608`) [code][log] | NVENC on D3D11, P1, ULL tuning, CBR, one-frame VBV, no B-frames, two-pass off, split forced, min QP on (`CH/src/nvenc/nvenc_base.cpp:385-510`, `CH/src/config.cpp:863-869`) [code] | Roughly equal. The frame-time guard and D3D12 fence are nice. Their NVENC path is barely validated on NVIDIA by its author [doc], but it works on the owner's PC [log] |
| Encode → send | Separate packetizer and paced sender; early FEC-block dispatch (each block leaves as soon as it is built, `RL/rust/host/stream/src/video_send/early.rs`); 4K slice delivery for H.264/HEVC (`RL/rust/core/media-policy/src/encoder_policy.rs:82-108`); admission control so old frames never queue [code] | 32-slot queue, flushed on overflow, then one hop to `videoBroadcastThread` at HIGHEST priority; per-block FEC on the send thread (`CH/src/stream.cpp:2414-2426`) [code] | Slight edge to them. Early blocks help mainly large frames. Slice delivery is disabled when split-frame is on, which is our case [code] |
| Host timing to the client | `0x5536`: per-frame records of present→sent, queue, encode and send, plus capture, convert and present time on the video clock. `0x5537`: NTP-style clock sync [code] | Vibepollo `captureTiming` header (8-byte capture time per frame) plus `0x5510`/`0x5511` clock sync (`CH/src/rtsp.cpp:2169`, `CH/src/stream.cpp:1744-1767`); Clue uses it only in traces (`CL/app/src/main/jni/moonlight-core/callbacks.c:31-39`) [code] | They do better (stage breakdown). We have the clock part |
| Client decode setup | Per-chip vendor keys. On Snapdragon: `qti-ext-dec-low-latency`, `picture-order`, sw-fence, output-fence, plus `instant-decode` / `info-misr.disable` when declared. A fallback ladder, and a hang detector that remembers bad keys per decoder (`NJ/app/src/main/java/.../VendorLowLatencyKeys.java:58-151`, `VendorKeyHangs.java`). Qualcomm keys are only sent to Qualcomm decoder names, because the Lenovo Legion Tab Y700's Dolby Vision decoder showed artefacts with them (`VendorLowLatencyKeys.java:46-49`) [code] | `low-latency`, `KEY_OPERATING_RATE`, `qti-ext-dec-low-latency`, `picture-order` on the first try (`CL/.../MediaCodecHelper.java:503-568`); ranking prefers `*.low_latency` decoders [code] | They have more keys. The fence and instant-decode keys are worth an A/B on the tablet |
| Async MediaCodec | Callback mode on by default from API 30; callback thread `URGENT_DISPLAY`; a separate drain thread (`NJ/.../MediaCodecAsyncMode.java:21-133`). Receive thread waits at most 3 ms for an input buffer, otherwise hands off (`InputBufferWait.java:23`, `SubmitHandoff.java`) [code] | Async path exists but is off by default (`clue_async_decode=false`, `CL/.../PreferenceConfiguration.java:755`) [code] | They do better by default. Cheap to A/B |
| Present / pacing | Default "Lowest latency" (immediate release; they avoid timestamp 0 because of a Qualcomm C2 callback bug). Balanced with phase lock picks the next free refresh. "Real VRR" plays frames on the host timeline. Fractional V-Sync. CompositorWatch keepalive for TVs (`NJ/.../MediaCodecFramePresenter.java:570-580`, `HostFrameClock.java`) [code]. Android numbers come from a Retroid Pocket 6 (8 Gen 2, 120 Hz) and a TCL TV; Real VRR was only measured on desktop [doc] | "Clue" presenter is forced for every install. Vsync-timeline targets half a period before present, `ready-margin` variant, at most one frame queued in SurfaceFlinger (`CL/.../PresentPolicy.java`, `ClueVsyncSource.java`). Measured on the TB323FU at 165 Hz: complete frame → display 17.4 ms p50, 0.3–0.4% irregular intervals (`CL/docs/measurements/2026-12-02-tb323fu-queue-present.md`) [code][doc] | **We do at least as well on the tablet**, and we have the measurements. Phase lock is the piece that would make our presenter better still |

### 4.2 Network resilience

| Topic | Rubylight / Nightjar | We | Verdict |
|---|---|---|---|
| Host bitrate control | Link-rate controller **on by default** (`bitrate_adaptation = "on"`, `RL/rust/core/config/settings.toml:2401-2404`). It cuts on loss FEC could not absorb (3 unrecoverable frames in 2 s, or more than 5% packets missing in two 500 ms windows) or on a standing queue (RTT 15 ms over its 30 s floor for 2 s → 88%), then probes up every 500 ms. Inputs are the client's standard `0x5502` FEC status and `0x0200` pings. A client `/bitrate` request takes ownership (`RL/rust/core/media-policy/src/link_rate.rs`, `link_rate/types.rs:202-223`). An opt-in delay-based controller (a port of GCC's trendline) uses `0x5547` per-packet feedback (`congestion.rs`) [code] | None on the host. `/bitrate` reconfigures NVENC live but only when the client asks (`CH/src/nvhttp.cpp:7408-7460`, `CH/src/nvenc/nvenc_base.cpp:1137-1192`); `/api/abr/capabilities` returns `supported:false`. Clue has a fixed bitrate per session; the tuner in `bitrate-tuner-study.md` is a search, not a runtime controller [code] | **We lack it** |
| Client bitrate control | Optional client ABR (default off, "PC default"): loss, jitter, queueing, decode time and thermal state; floor 2 Mbps; recovery to the last clean rate; sent with `0x553C` (`NJ/protocol/policy/src/bitrate.rs:209-330`) [code] | None [code] | Not needed if the host controller exists [inference] |
| Link notice | `0x5538` tells the client "limited" or "floor" and the current bitrate, at most once a second [code] | None | We lack it (small, goes with the controller) |
| FEC | Fixed 20% by default. Clients that launch with `rlFecPercentage=auto` get statistical FEC from `0x5539` reports: ten 1 s buckets, the smallest parity that keeps P(frame loss) under 0.1%, minimum 10%. Ported from Foundation Sunshine (`RL/rust/core/media-policy/src/statistical_fec.rs`). The encoder budget leaves room for FEC and audio [code] | Fixed 20%; lowers parity to fit 4 blocks on large frames (`CH/src/stream.cpp:2680-2705`); `0x5502` is parsed only for the experimental pacer [code] | We lack adaptive FEC |
| Oversize frames | An inter frame that would exceed what 4 FEC blocks protect is re-encoded once as a keyframe from the same input (`RL/rust/windows/graphics/src/nvenc/output.rs:340`, `nvenc/encoder.rs:571`) [code]. On AMD it went from 15 freezes to 0 [doc] | Parity is lowered so the frame fits, so the frame goes out less protected [code] | They do better on scene cuts over Wi-Fi |
| Loss recovery | NVENC: RFI only on references still in the DPB (a `DpbTracker`), keyframe otherwise. LTR slice-header rewrite is **AMD only** (`RL/rust/core/media-policy/src/nvenc.rs:646-852`, `ltr.rs`) [code] | NVENC RFI with IDR fallback when the range ≥ DPB size (`CH/src/nvenc/nvenc_base.cpp:1094-1135`) [code] | Equal on NVIDIA |
| Packet pacing | Wired: bursts up to 800 Mbps. Wi-Fi clients (hinted by `x-rl-video[0].clientWireless`): 2× the encoder bitrate in 1 ms windows, adaptive (`network_pacing.rs`, `adaptive_pacing.rs`) [code][log] | Fixed 800 Mbps; a port of Rubylight's `adaptive_pacing.rs` exists, off by default and unmeasured (`CH/src/video_adaptive_pacing.h:12`, `CH/src/config.cpp:1009`) [code] | They do better by default; we already hold the code |
| Reconnect | Client: up to 5 attempts in 60 s (1/2/4/8/12 s), reset after 30 s stable; retries never launch or quit an app; on by default (`NJ/protocol/policy/src/recovery.rs:11-16`). Optional grace up to 60 s of silence, input held after 1 s. Host: disconnect moves the session to Suspended; the game keeps running [code] | Host keeps the app and the virtual display (`/resume`, `virtual_display_keep_while_paused=true`). Clue stops the stream and shows an error on `connectionTerminated` (`CL/.../Game.java:2544-2620`) [code] | **We lack it** on the client; the host side is already there |
| Roaming | Authenticated probe/challenge/confirm on IP change; Rubylight only (`RL/rust/core/session/src/roaming.rs`, `NJ/protocol/client/src/roaming.rs`) [code] | None | Low value for a home tablet [inference] |
| QoS / Wi-Fi | DSCP tagging of video and audio [log]; client holds both Wi-Fi locks [code] | Clue holds both Wi-Fi locks (`CL/.../Game.java:362-372`); host QoS not checked in this study | Equal on the client; host not verified |

### 4.3 Video

| Topic | Rubylight / Nightjar | We | Verdict |
|---|---|---|---|
| Codecs | H.264, HEVC, AV1 plus PyroWave (wavelet, intra-only, up to 8 Gbps, Vulkan) [code] | H.264, HEVC, AV1; PyroWave fixed off (`CH/src/config.cpp:1795-1809`) [code] | PyroWave targets wired LANs at Gbps rates; not useful for a Wi-Fi tablet [inference] |
| HDR | HDR10, HDR10+, Dolby Vision (8.1, 8.4, 10.1) and HLG with metadata from per-frame GPU statistics [code] | HDR10 (Clue, off by default); RTX HDR off [code] | Different. The tablet is an HDR10 panel at most; not a priority |
| 4:4:4 | Native NVENC 4:4:4 (H.264 8-bit, HEVC 8/10-bit) and packed 4:4:4 over 4:2:0 [code], Experimental on NVIDIA [doc] | Host supports YUV444 on NVENC; Clue never asks [code] | Different; only matters for desktop text |
| Mid-stream changes | `0x5532` reconfigure (size and rate without reconnecting), `0x553C` rate change [code] | None | Low value; the tablet's mode is fixed [inference] |

### 4.4 Audio

| Topic | Rubylight / Nightjar | We | Verdict |
|---|---|---|---|
| Capture and Opus | WASAPI loopback, minimum period via `IAudioClient3`, Opus with 5 ms packets by default, up to 7.1.4 [code] | WASAPI loopback on an MMCSS thread, Opus CBR LOWDELAY, 5 ms packets, up to 7.1 (`CH/src/audio.cpp:297-314`) [code] | Equal for a tablet |
| Client output | AAudio low-latency, exclusive first, 2-burst buffer; Opus decoded in Rust with concealment [code] | AAudio low-latency, exclusive first, a lock-free ring with drift control (`CL/app/src/main/jni/moonlight-core/clue_aaudio.c`) [code] | Equal |
| Microphone | Client mic with WebRTC AEC3 echo cancellation; host plays it into Steam Streaming Microphone [code] | None [code] | Lack; low priority for the owner [inference] |
| Party audio, passthrough | Per-listener mixer (`0x554C`). "AC-3/E-AC-3 passthrough" is really an FFmpeg re-encode of PCM (`RL/.../audio_passthrough.rs:1-3`) [code] | Optional AC-3/E-AC-3 offer (`CH/src/rtsp.cpp:2155-2165`) [code] | Not worth copying |

### 4.5 Input

| Topic | Rubylight / Nightjar | We | Verdict |
|---|---|---|---|
| Virtual gamepads | Own UMDF2 VHF driver (Xbox 360/One/Series, DS4, DualSense, Switch Pro, Steam Controller), ViGEm optional, USB/IP DualSense for waveform haptics (`RL/rust/drivers/rubylight-vgamepad-proto/src/protocol.rs:117-127`) [code] | VHF driver (inherited from Vibepollo, shipped and signed by our installer) with the same family of profiles, ViGEm optional (`CH/src/platform/windows/input.cpp:2249-2282`) [code] | Equal in kind |
| Input threading | Controllers on their own worker so a blocking driver call cannot stall mouse or keyboard (`RL/rust/windows/io/src/input/gamepad_thread.rs`) [code] | One dedicated HIGHEST-priority input pool (`CH/src/main.cpp:731-738`) [code] | Small edge to them; their split is cheap to copy |
| Controller packets on the client | Not checked | Unreliable channel, 2 copies on change, resend every 4 ms for 500 ms (`CL/app/src/main/jni/moonlight-core/moonlight-common-c/src/ClueRedundancy.h:8-10`) [code] | Ours is verified to be robust to loss; theirs was not checked |
| Client-drawn cursor | `0x5540`–`0x5542`: the host sends cursor shape and position, the client draws it at panel rate [code] | None; the cursor is in the video | Lack; matters only for mouse/touch use of Desktop mode |
| Frame Warp | Host learns per-game camera gain and lag from small GPU passes and tags frames with the input they show; the client shifts the picture by the turn not yet drawn (`0x5543`–`0x5546`, `0x5549`) [code]. Measured once, on AMD loopback, for version 1 [doc] | None | Interesting, but large and unproven on Android; later, if ever [inference] |
| Touch, OSC, keyboard | Rich on-screen controls editor, FPS touch zones, a keyboard that follows text focus (`0x553B`) [code] | Six touch modes, stock on-screen controls, stylus [code] | Different; not a goal |

### 4.6 Protocol, pairing, session, UI, setup, diagnostics

| Topic | Rubylight / Nightjar | We | Verdict |
|---|---|---|---|
| Extension mechanism | DESCRIBE `a=x-rl-control:` lists the control IDs the host takes; `/serverinfo` fields; a native HTTPS API (`/api/native/v1`, about 60 endpoints) with per-device permissions; the client gates by capability, never by host name [code] | Ad-hoc: `x-ss-video.captureTiming`, `0x5510`/`0x5511`, HTTP extras (`/bitrate`, `/power-actions/v1`) [code] | **Worth copying the pattern**: one advertised list of extension IDs makes both repos' changes safer [inference] |
| Pairing | PIN, one-time PIN, QR code (`rubylight://pair`, 60 s) [code] | PIN entered in the ClueHost app; OTP exists but only from the web UI [code] | QR is a small nicety |
| Session model | Explicit states (Idle, Preparing, Launching, Streaming, Suspended, Stopping); display changes journaled and restored after crashes (`RL/rust/core/session/src/session_state.rs`, `RL/rust/windows/display/src/display_recovery.rs`) [code] | libdisplaydevice snapshot restore, idle-session reaper, Xbox mode `recover` [code] | Equal in purpose |
| Launch modes | Desktop, per-game virtual displays, "a game's window", Continue here, Dual screen [doc] | Desktop, Second screen, Mirror, **Xbox mode** (`CH/src/launch_modes.h`) [code] | We have Xbox mode; they don't |
| Host UI | Svelte web console: QR pairing, live per-stage graph, Sessions, display map, log analysis, support bundle; a couch menu drawn into the stream [code] | Native Rust app (Pair, Apps, Settings, Logs, Maintenance) [code] | Different. Their live stage view and log analysis are good ideas for our app |
| Updates | Service downloads from a fixed GitHub allowlist, checks size and SHA-256 against GitHub's asset digest, waits for an idle host; **no Authenticode check** (`RL/rust/host/stream/src/updater/download.rs:54,371-377`) [code] | Check and link only (`CH/ui/cluehost-app/src/maintenance/releases.rs:7`) [code] | They do more; the idle-wait design is worth copying when we build the updater |
| Driver self-repair | Service watches the display and gamepad drivers and repairs them, at most daily (`RL/rust/service/src/driver_watch.rs`) [code] | Detection only (`CH/src/platform/windows/clue_vdd_health.h`) [code] | They do better |
| Diagnostics | `stream timings` every 5 s with every stage, end-of-stream stutter report, Timing record CSV joinable with the client, Stream Doctor on the client with root causes (`NJ/protocol/policy/src/doctor_v2.rs:27-55`) [code] | Periodic debug min/max/avg loggers, SQLite session history; Clue frames.csv, frame meter, photon test, SurfaceFlinger cadence tools [code] | They attribute stutter better (host stages to the client). Our client-side measurement tooling is as good or better |

---

## 5. Things we already do better (or equally well)

1. **Presenter on the actual tablet** [code][doc]. Clue's presenter was designed and measured on the TB323FU at 165 Hz (17.4 ms complete→display p50, 0.3–0.4% irregular). Nightjar's Android numbers come from a 120 Hz Retroid and a 60 Hz TV. Its default is "Lowest latency" (immediate release); its own measurements show immediately released frames sitting in SurfaceFlinger's queue (`NJ/docs/measurements.md`) [doc].
2. **NVIDIA validation** [doc][log]. ClueHost's NVENC settings were measured on the owner's GPU. Rubylight's NVENC is "Experimental" in its own matrix, with one RTX 4070 run (`RL/rust/PERFORMANCE.md:164-200`). It does work on the owner's PC [log], so this advantage is about measurement, not function.
3. **Controller robustness to loss** [code]. Redundant controller state over an unreliable channel in Clue (`ClueRedundancy.h`). Nightjar's equivalent was not checked.
4. **Xbox mode** [code]. Rubylight has no equivalent of the full-screen experience mode: no match for it in `RL/docs/` or `RL/rust/core/config/settings.toml`.
5. **A small, focused surface** [inference]. Rubylight's breadth (WebRTC, co-op, DVR, USB forwarding, party audio, AMD) is code that can break the core path. We have deliberately stayed Windows-, NVIDIA- and Clue-only.
6. **Measurement tooling** [code]. Our photon test, frames.csv, SurfaceFlinger cadence analysis and presenter replay are as good as theirs for client-side work.

---

## 6. Prioritized gap list

**Columns.** Each row says:
- **What they do**, with **where** (path) and **what we do** (path).
- **Why it matters** for the goals: latency, no stutter, robustness to drops, quality at high bitrate.
- **Effort.**
- **Licence.**

**Licence note for every row.** All four projects are GPL-3.0; Rubylight is GPL-3.0-only. Porting or translating their code into ClueHost (C++) or Clue (Java/C) is allowed. The derived file has to keep their copyright notice and say it was modified (GPL §5). It also has to be credited in our `NOTICE`, as Rubylight's own `AGENTS.md` and `NOTICE` ask. Rubylight itself contains code ported from Foundation Sunshine (GPLv3) and from WebRTC's GCC design. A port of those parts has to carry those credits too. Reimplementing an idea from the docs or the wire format needs no credit. The wire formats can be reused as they are; keeping their message IDs costs nothing.

### 6.1 Things they do better (we have a weaker version)

| # | What they do | Where | What we do | Why it matters | Effort | Licence |
|---|---|---|---|---|---|---|
| B1 | Capture from their own virtual display driver via a fenced push ring; display at 2× the stream rate | `RL/rust/windows/graphics/src/capture/idd_push.rs`, `RL/rust/drivers/rubylight-vdisplay-proto/src/ring.rs`, `framegen.rs:155-189` [code][log] | DDA with a capture grid; frame push exists but is compiled out (`CH/cmake/dependencies/libvirtualdisplay_source.cmake:6`, `CH/src/platform/windows/display_frame_push.*`) [code] | Removes the grid wait (~3 ms average at 165 fps, [inference]) and capture jitter | M to build, enable and measure ours; L if our driver's push path is not ready | Ours is Vibepollo/libvirtualdisplay code already in-tree; theirs is GPL-3.0-only, so port with credit or reimplement |
| B2 | Host pacing tuned for Wi-Fi clients by default | `RL/rust/core/media-policy/src/network_pacing.rs`, `adaptive_pacing.rs` [code][log] | Same code ported, off and unmeasured (`CH/src/video_adaptive_pacing.h`) [code] | Fewer burst losses on Wi-Fi at high bitrate | S to measure and decide a default | Already ported; **our `NOTICE` lacks the credit** (follow-up F1) |
| B3 | Oversize scene cuts re-encoded once as a keyframe that fits in FEC | `RL/rust/windows/graphics/src/nvenc/output.rs:340`, `nvenc/encoder.rs:571` [code] | Parity lowered so the frame fits (`CH/src/stream.cpp:2680-2705`) [code] | Avoids freezes on scene cuts over lossy Wi-Fi | M | Port with credit or reimplement |
| B4 | Async MediaCodec and extra Snapdragon keys (sw-fence, output-fence, instant-decode, info-misr.disable) by default | `NJ/.../MediaCodecAsyncMode.java`, `VendorLowLatencyKeys.java:58-151` [code] | Async path off (`clue_async_decode`), fewer keys (`CL/.../MediaCodecHelper.java:503-568`) [code] | Decode latency and input-buffer stalls on the tablet | S per A/B on the tablet | Reimplement (they are config keys) |
| B5 | Host stage timing sent per frame (`0x5536`) with present time on the clock-synced axis | `RL/docs/control-messages.md` §0x5536, handler `RL/rust/host/stream/src/stream/control/qos.rs:94` [code] | Capture time + clock sync only; Clue uses it in traces (`CH/src/stream.cpp:2566-2620`) [code] | Lets Clue say which stage stuttered; every later tuning step gets faster | M (both repos) | Wire format reusable; reimplement |
| B6 | Controllers on their own input worker | `RL/rust/windows/io/src/input/gamepad_thread.rs` [code] | One input pool (`CH/src/main.cpp:731-738`) [code] | A blocking VHF call cannot delay mouse or keyboard | S | Reimplement |
| B7 | NVENC frame-time guard (steps to a faster preset when the encode would exceed 65% of the frame period) | `RL/rust/core/media-policy/src/nvenc.rs:470-608` [code] | Fixed settings [code] | Protects 165 fps at high resolutions from encoder overrun | S–M | Its per-preset timings come from Foundation Sunshine; credit both if ported |
| B8 | Driver self-repair from the service | `RL/rust/service/src/driver_watch.rs` [code] | Detection only (`clue_vdd_health.h`) [code] | Robustness of unattended use | M | Reimplement |

### 6.2 Things we lack entirely

| # | What they do | Where | What we do | Why it matters | Effort | Licence |
|---|---|---|---|---|---|---|
| L1 | **Phase lock** (`0x5530`): client slack reports; host steers capture to the client's latch at its exact period | `RL/client/protocol/core/src/phase_lock.rs`, `RL/rust/core/media-policy/src/phase_sync.rs`, client `NJ/.../MediaCodecVsyncPacer.java:286-370` [code][log] | Nothing; F3 left it open (`docs/clue/ROADMAP.md`) [doc] | Removes the drift between PC and tablet clocks: steady frame age, fewer held or doubled frames. Directly "no stutter" and lower average latency | M–L: host side M (interval nudge on the DDA/push grid), client side S–M (Clue already has the vsync timeline in `ClueVsyncSource`) | Both GPL-3.0: port the filter with credit, or reimplement from the doc. Reuse ID `0x5530` and the 16-byte format |
| L2 | **Host link-rate controller** (on by default) + link notice `0x5538` | `RL/rust/core/media-policy/src/link_rate.rs`, `link_rate/types.rs`, `RL/docs/control-messages.md` §0x5538 [code] | Nothing at runtime; `/bitrate` exists and reconfigures NVENC live (`CH/src/nvhttp.cpp:7408`, `CH/src/nvenc/nvenc_base.cpp:1137-1192`) [code] | Keeps the stream alive during Wi-Fi dips instead of freezing; the notice tells the user why it got softer. Directly "robust to drops" | L (controller, tests, notice in both repos). It must fit with `bitrate-tuner-study.md`: the tuner picks the ceiling, the controller works under it [inference] | Port with credit or reimplement; inputs are standard `0x5502` and `0x0200` |
| L3 | **Auto-reconnect into the running game** | `NJ/protocol/policy/src/recovery.rs:11-16` [code] | Clue shows an error and stops (`CL/.../Game.java:2544-2620`); the host already keeps the game and display [code] | A Wi-Fi drop becomes a pause of a few seconds instead of a menu trip. Directly "robust to drops" | S–M (Clue only) | Reimplement (simple policy) |
| L4 | **Adaptive FEC** from client loss reports | `RL/rust/core/media-policy/src/statistical_fec.rs` (from Foundation Sunshine) [code] | Fixed 20% (`CH/src/config.cpp:1005`) [code] | Less overhead on a clean link, more protection on a lossy one | M (host) + S (Clue: send `0x5539`, or reuse `0x5502` counts) | Credit both Rubylight and Foundation Sunshine if ported |
| L5 | Capability list in DESCRIBE (`a=x-rl-control`) and a versioned native API | `RL/docs/control-messages.md` §Negotiation, `RL/rust/host/stream/src/extensions.rs` [code] | Ad-hoc attributes [code] | Makes every later two-repo change safer | S | Reimplement |
| L6 | Client-drawn cursor (`0x5540`–`0x5542`) | `RL/rust/host/stream/src/stream/control/cursor.rs`, `NJ/protocol/core/src/cursor_shape.rs` [code] | None | Mouse feels instant in Desktop mode | L | Port with credit or reimplement |
| L7 | Stream Doctor (client-side root cause: receive buffer, host overload, decode pressure, jitter, pacing) | `NJ/protocol/policy/src/doctor_v2.rs:27-55` [code] | Frame meter shows numbers, no diagnosis [code] | Helps the owner tell a host problem from a Wi-Fi problem | M (needs B5) | Reimplement |
| L8 | QR pairing | `RL/rust/host/web/src/web/clients.rs:312-364` [code] | PIN in the app [code] | Convenience | S–M | Reimplement |
| L9 | Client microphone with echo cancellation | `NJ/.../EchoCanceller.java`, `RL/rust/core/session/src/mic.rs` [code] | None | Voice chat; not a stated goal | M | AEC3 is WebRTC (BSD); the rest GPL |

### 6.3 Different, not worth copying

| What | Why not |
|---|---|
| WebRTC browser streaming, browser guests, P2P internet play, away wake relay | Clue is the only client; it is not used away from home today |
| Nucleus Co-op split-screen, Couch Party Audio, guests, Continue here | Single user, single tablet |
| Instant Replay / Stream DVR, Quick Suspend, USB forwarding, clipboard images, file transfer | Off the core path; each adds risk to it |
| AMD AMF, PyroWave, 7.1.4, Dolby Vision, HDR10+, HLG, packed 4:4:4, RTX HDR | NVIDIA host, Wi-Fi HDR10 tablet; PyroWave needs Gbps links |
| Frame Warp 2 | Very large, needs a GPU presenter in Clue, measured once on AMD loopback. Worth a look only after L1–L3 |
| Multi-platform client, Android TV UI, per-device settings layers, presets | Clue targets one device class |
| Svelte web console | We are moving to the native app; borrow ideas (live stage view, log analysis), not the stack |
| Mid-stream reconfigure (`0x5532`) and rate change (`0x553C`) | The tablet's mode is fixed; `0x553C`'s bitrate part is covered by L2 |

---

## 7. Where their docs and their code disagree

The study relied on code wherever the two disagreed. Each of these was found while reading:

- `RL/docs/nvenc.md` describes `nvenc_rate_control`, `nvenc_vbv_increase`, `nvenc_split_encode`, `nvenc_spatial_aq`, two-pass and min QP settings. All of them are retired keys (`RL/rust/core/config/src/config/retired_gen.rs:125-140`); the tuning is fixed per preset.
- `RL/docs/nvenc.md:104` describes NVENC inside the virtual display driver. No such code exists under `rust/`.
- The LTR slice-header rewrite ("no-keyframe LTR recovery") is AMD only. NVENC uses RFI.
- "AC-3/E-AC-3 passthrough" is a re-encode of PCM.
- `NJ/docs/decoder-flags.md` says there is no async codec path; async is the default. `PARITY-MATRIX.md` calls decode priority a Debug setting; it is always on.
- The rate-change doc says 500 Mbps; the code caps at 2 Gbps (`RL/rust/core/media-policy/src/rtsp.rs:15`).
- Nightjar's own rule says host features are gated by capability, never by name. Its ABR still checks `family() != RUBYLIGHT` (`NJ/.../GameAdaptation.java:116-130`).

---

## 8. What I would do first

1. **A/B Rubylight + Nightjar against ClueHost + Clue on this PC, with the same game and the tablet** (owner's action, S).
   - Today the only comparison is across different codecs and resolutions (section 3). Use one game, one mode (e.g. 2560×1600 at 165 fps, HEVC, 150 Mbps), and the same Wi-Fi.
   - Record Clue's photon test and frames.csv, Nightjar's latency CSV, and both hosts' stage logs.
   - This tells us how much of "it works very well" is phase lock, capture, client pacing or network behaviour, before we spend weeks.
   - Both hosts are installed. Only one should run at a time, and ClueHost is currently stopped at the owner's request.
2. **Phase lock (L1), in both repos.**
   - It is the one verified mechanism that attacks drift-driven stutter at its root, and it was active in every session the owner liked.
   - The F3 groundwork (clock sync, capture timing, Clue's vsync timeline) is already done. Reusing `0x5530` and its 16-byte report keeps the design proven.
3. **Host link-rate controller with link notices (L2), plus adaptive FEC (L4) once it works.**
   - This is the biggest robustness gap: today a Wi-Fi dip at 150 Mbps can only freeze or drop the stream.
   - Fit it under the tuner's ceiling (`bitrate-tuner-study.md`).
4. **Auto-reconnect in Clue (L3).**
   - Small, client-only. The host already keeps the game and the virtual display.
5. **Build, enable and measure the frame-push capture we already have (B1), and decide the default for the ported adaptive pacing (B2).**
   - Both are already in the tree. The step is measuring them on this PC, not writing new code.

The rest (B3–B8, L5–L9) can follow from the A/B results. B4 (async MediaCodec and the extra Snapdragon keys) is a cheap tablet A/B that can run any time.

**Follow-ups found on the way** (not part of this study):

- **F1.** `CH/src/video_adaptive_pacing.h` says it is a port of Rubylight's `adaptive_pacing.rs`, but `CH/NOTICE` does not credit Rubylight or its author. GPL-3.0 §5 and Rubylight's notice ask for that credit.
- **F2.** The local Clue checkout is 92 commits behind `origin/main`.

---

## 9. What I could not verify

- **No hands-on test by this study.** The owner's own Rubylight sessions are the only runtime evidence, and they were desktop-heavy: the game portion is a few minutes, and there is no client-side log from Nightjar. Nightjar's client-side behaviour on the TB323FU (which pacing mode it picked, decode times, whether async and the vendor keys helped) is unknown.
- **Which client was used.** The log does not name the client. That it was Nightjar is inferred from the phase-lock reports and Rubylight extensions, which Clue never sends.
- **Their measurements.**
  - Rubylight's latency claims were measured mostly on AMD.
  - Nightjar's Android claims were measured on a Retroid Pocket 6 and a TCL TV. Real VRR was measured only on desktop.
  - None were reproduced here.
- **Not checked:**
  - Nightjar's controller packet redundancy.
  - Host DSCP/QoS tagging in ClueHost.
  - The iOS and macOS clients.
  - The WebRTC, co-op, DVR and USB forwarding code beyond existence.
- **Our own frame-push capture path** (`display_frame_push.*`) was found but not reviewed for readiness with our current driver.
