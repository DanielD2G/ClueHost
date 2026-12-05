# Bitrate tuner for Clue + ClueHost: feasibility study and design

**Date:** 2026-12-04. **Status:** study. Nothing was implemented.
**Scope:** read the ClueHost code (`origin/master` @ `0f226c53d`) and the Clue code (`origin/main` @ `482f439c`, plus the `clue/bitrate-tuner` branch of PR `DanielD2G/Clue#1`). Also read the existing measurements and web sources. No streams were started, and neither the tablet nor `ClueHostService` was touched.

## Summary

**Verdict: it is feasible, and cheaper than it looked.** Three pieces already exist that the earlier plan did not account for:

1. **The host already changes the bitrate live.** The HTTPS endpoint `/bitrate?bitrate=<kbps>` (`nvhttp.cpp:7405` `setBitrate`) ends in `nvEncReconfigureEncoder` (`nvenc/nvenc_base.cpp:1137`) without dropping the session.
   - Today, when **raising**, it forces an IDR and resets rate control (`nvenc_base.cpp:1173-1176`). When **lowering**, it does not.
   - Clue's PR #1 restarts the host app at every step because it did not know this existed.
2. **The host already has video-shaped UDP capacity probes.** The `/pyrowave-udp-probe` endpoint (`nvhttp.cpp:7537`, `pyrowave_udp_probe.h`) sends per-frame bursts at a given fps and send rate.
   - The endpoint does not depend on the codec: it only requires a paired client and no active stream. The only thing tied to PyroWave is the announcement in `serverinfo` (`nvhttp.cpp:4698`).
3. **The client already has a clock synced with the host and a per-frame capture timestamp** (`captureTiming`, messages `0x5510`/`0x5511`).
   - With that it can measure, frame by frame, the one-way capture→complete delay. It is the queue signal that GCC and BBR use, and Steam does not have it.

**Overall difficulty:** medium. The MVP is small (1–2 weeks) and almost all of it is client-side. The in-session control loop is the delicate part: not because of the code, but because of validating it on Wi-Fi.

**Where to start:**
- **Phase 0, on the host:** raising the bitrate should not force an IDR.
- **Phase 1, in Clue:** active test in **a single session**, with bitrate steps via `/bitrate`.
  - Reuse from PR #1 the search, the UI, the per-PC+network storage and the tests.
  - Replace "one step = one session" and add criteria based on the capture→complete delay.

**A fact that changes the question.** On the home network, the tablet decodes 300 Mbps and the link is 1.7–2.4 Gbps (`ClueClient/docs/measurements/2026-11-08-tb323fu-av1-bitrate.md`). Capacity is **not** the limit there: raising the bitrate from 80 to 300 Mbps only adds network queue, with a p99 that goes from 1.2 to 3.4 ms. So:
- The tuner should not look for "the maximum that does not lose packets".
- It should look for **the bitrate where quality stops improving and the latency queue has not yet started growing**.
- It must also defend itself when the network gets worse: another room, 2.4 GHz, background traffic, another network.

---

## 1. How others do it

**Labels:**
- **[doc]**: official documentation, code, RFC or paper.
- **[community]**: forums, press or reverse engineering.
- **[inferred]**: my own reading.

Valve's support pages are rendered with JavaScript and their body could not be read; almost everything about Steam is [community].

### 1.1 Steam Link / Steam Remote Play

**Network test**
- [community] The Steam Link app tests the network on the first connection and has a "Network Test" button ([Android Authority](https://www.androidauthority.com/steam-link-android-app-review-876645/)).
- [community] The result is reported as a successful maximum, for example "Successful up to 100 Mb/s" on 5 GHz or "up to 45 Mb/s" on 2.4 GHz ([MakeTechEasier](https://maketecheasier.com/play-steam-games-on-phone-steam-link)).
- [community] According to users, it raises the rate until loss appears and looks at frame loss, network time and variance. The results are not very consistent ([Steam Community](https://steamcommunity.com/app/353380/discussions/0/2994296376469437412)). Sometimes it says "your network is not good enough" and then plays fine ([How-To Geek](https://www.howtogeek.com/354158/how-to-stream-your-pc-games-to-android-with-steam-link/)).
- **Not documented:** the method (ramp or trains), the duration, the thresholds and the result format. The page "[Steam Link - Suggested Network Settings](https://help.steampowered.com/en/faqs/view/3E3D-BE6B-787D-A5D2)" exists, but could not be read.

**Settings**
- [community] The bandwidth limit offers "Automatic", "Unlimited" and fixed values. The Fast/Balanced/Beautiful presets are around 10/15/30 Mbps according to one reviewer. "Automatic" works better after running the test (same sources).
- [community, beta notes cited by the press] In June 2026 "Unlimited" came to mean **adaptive bitrate up to 250 Mbit/s** if both ends run the beta ([linuxcompatible](https://www.linuxcompatible.org/story/valve-updates-stable-steam-client-with-250-mbit-s-remote-play-and-multicontroller-support/), [GamingOnLinux](https://www.gamingonlinux.com/2026/06/steam-beta-gets-improved-pipewire-session-logic-on-linux/page=1/)).
- [community] The October 1, 2026 beta (Pyrowave codec) includes ([GamingOnLinux](https://www.gamingonlinux.com/2026/10/steam-client-beta-for-october-1st-brings-many-remote-play-pyrowave-improvements/)):
  - Pyrowave "automatic bitrate calculation" with convars `@PyrowavePSNR` and `@PyrowaveHeightFactor`;
  - a fix for "latency that gradually grows on slow links";
  - a dialog to recover if the network cannot sustain the configuration.
- [inferred] A PSNR convar indicates that Pyrowave's "automatic" targets, at least in part, a **quality target**, not only the network's capacity. It is the same idea as the `B_ceiling` of §3.0.

**In-session adjustment**
- [community] Steam keeps an **"estimated bandwidth"** and adapts to it. Users report estimates that exceed the real capacity and congest the link, for example 26 Mbit/s estimated on a 16 Mbit/s link ([thread 1](https://steamcommunity.com/groups/homestream/discussions/0/522730701265877068), [thread 2](https://steamcommunity.com/groups/homestream/discussions/0/517141624285535875)).
- [community] The detailed performance overlay shows estimated and used bandwidth, fps, loss, display latency and ping ([thread](https://steamcommunity.com/groups/homestream/discussions/0/540732889636623310)).
- [community] The beta notes break latency down into encode + network + decode + display ([Mixed](https://mixed-news.com/en/steam-client-beta-pyrowave-1-gbit-manual-bitrate-reset-latency/)).
- **Not documented:** the algorithm, its signals (delay or loss) and its steps.
- [doc] GameNetworkingSockets, Valve's open-source code, **does not estimate bandwidth**: the send rate is a manual cap ("Eventually we hope to have the library estimate the bandwidth", [`steamnetworkingtypes.h`](https://raw.githubusercontent.com/ValveSoftware/GameNetworkingSockets/master/include/steam/steamnetworkingtypes.h)). Nothing indicates that Remote Play uses it for rate control.

**What to take from Steam:**
- The initial test is only a **seed**, and the in-session adjustment does the real work. Steam has it and still gets complaints about overestimating.
- A single number ("up to X Mbps") is enough for the user.
- The quality target sets a ceiling in addition to the network's.

**Difference with Clue:** Steam controls both ends just like we do, but there is no evidence that it uses one-way delay with a synced clock. We already have it (`captureTiming`).

### 1.2 Moonlight / Sunshine and forks

- [doc] Moonlight uses a **fixed** bitrate. The default comes from a per-resolution table and a per-fps factor (`getDefaultBitrate` in [`PreferenceConfiguration.java`](https://raw.githubusercontent.com/moonlight-stream/moonlight-android/master/app/src/main/java/com/limelight/preferences/PreferenceConfiguration.java)). It gives ~71 Mbps at 2560×1600@160.
  - The requested bitrate includes FEC: the encoder gets ~20 % less ([`Limelight.h`](https://raw.githubusercontent.com/moonlight-stream/moonlight-common-c/master/src/Limelight.h)).
- [doc] The "poor connection" warning (`ControlStream.c`) uses 3 s windows:
  - POOR with ≥ 30 % of frames lost, or ≥ 15 % in two consecutive windows.
  - OKAY with ≤ 5 %.
  - It is only a UI warning, with no rate control ([source](https://raw.githubusercontent.com/moonlight-stream/moonlight-common-c/master/src/ControlStream.c)). It is too coarse to use as a signal.
- [doc] Stock Sunshine only logs loss statistics. It does not change the bitrate in session ([`stream.cpp`](https://raw.githubusercontent.com/LizardByte/Sunshine/master/src/stream.cpp)).
  - It has `fec_percentage` (20 by default), `max_bitrate` and `nvenc_vbv_increase`, which "can cause loss" ([configuration](https://docs.lizardbyte.dev/projects/sunshine/latest/md_docs_2configuration.html)).
- **Forks:**
  - Apollo has issue [#399](https://github.com/ClassicOldSong/Apollo/issues/399) open, with no implementation.
  - The fork [lesj0610/Sunshine PR #14](https://github.com/lesj0610/Sunshine/pull/14) (merged into the fork in October 2026, off by default):
    - Lowers the bitrate on missing packets, lost frames or RTT well above the idle RTT.
    - Uses a floor of 1/5 of the requested bitrate and climbs back up gradually.
    - Says that **"NVENC changes the encoder bitrate on the fly without a keyframe"**. This supports Phase 0.
  - Vibepollo (our base) has `/bitrate` and `/api/abr/capabilities` (§2.3), meant for a "Foundation-compatible" client to run its local ABR.
- **What to take:** the "client decides, host applies via `/bitrate`" pattern is already proven in forks, and so is the bitrate floor as a fraction of the requested value.

### 1.3 Parsec

- [doc] "Bandwidth Limit" is a **maximum**, shared among guests ([support](https://support.parsec.app/hc/en-us/articles/32381199341716-Parsec-App-for-Windows)). The key is `encoder_bitrate`, in Mbps ([options](https://support.parsec.app/hc/en-us/articles/360001562772-All-Advanced-Configuration-Options)).
- [doc] The BUD protocol is UDP + DTLS with its own congestion control ([blog](https://parsec.app/blog/a-networking-protocol-built-for-the-lowest-latency-interactive-game-streaming-1fd5a03a6007/)):
  - Since there is no video buffer, it has to "detect the congestion event before it starts".
  - It aims to saturate the link "right at the edge without loss or latency".
  - It admits being conservative with high RTT.
  - The founder's slides mention "dynamic bitrate adjustment" ([slides](https://www.slideshare.net/BenjyBoxer/building-a-udp-protocol-for-cloud-gaming)).
  - **Signals and numbers: not documented.**
- **What to take:** the user's value is a ceiling, the encoder runs below what the controller estimates, and detection is delay-based (before loss).

### 1.4 GeForce NOW

- [doc, release notes] ([release highlights](https://www.nvidia.com/en-in/geforce-now/release-highlights/)):
  - The network test went down from ~15 s to 5 s.
  - The test also runs in the background when launching a game.
  - It raises and lowers **the resolution** on bad networks.
  - The "Adjust for network conditions" option lets you choose "Optimal Latency" or "Optimal Quality".
- [doc] NVIDIA talk, December 2023 ([slides](https://www.slideshare.net/slideshow/111223extcloudgaminglatencygfnperspectivepdf/266026877)):
  - "Loss- and OWD-based" and "OWD- and BWE-based" congestion control.
  - **Per-frame** metrics: loss, one-way delay (OWD), RTT, bandwidth estimate and ECN marks.
  - Mitigations: pacing, NACK + FEC, IDR or concealment.
  - L4S under evaluation, with RTT p99 −85 % on one carrier.
- [community] L4S ended up enabled by default. It only helps if the ISP or router supports it ([Wccftech](https://wccftech.com/nvidia-shows-off-significant-level-up-of-the-geforce-now-experience-at-gamescom-2025/)).
  - [inferred] On a home Wi-Fi LAN without an L4S queue it adds nothing.
- **What to take:** a short test (5 s) repeated in the background on launch, which is our stage A revalidation. Per-frame one-way delay as the main signal. Lowering resolution when the bitrate hits the floor.

### 1.5 WebRTC congestion control and related work

- [doc] **GCC** ([draft-ietf-rmcat-gcc-02](https://datatracker.ietf.org/doc/html/draft-ietf-rmcat-gcc-02)):
  - Groups packets into 5 ms bursts and filters the delay variation between groups (Kalman in the draft).
  - Detects overuse with an adaptive threshold that starts at 12.5 ms and requires 10 ms sustained.
  - AIMD controller: raises at most **8 %/s** (additive near the convergence point) and lowers to **0.85 × the received rate**.
  - Loss-based controller: +5 % below 2 %, holds between 2 and 10 %, and ×(1 − 0.5p) above 10 %.
- [doc] **Current libwebrtc:**
  - Replaced Kalman with a **trendline** estimator: least-squares slope of the accumulated delay, 20-group window, 0.9 smoothing, gain 4 ([`trendline_estimator.cc`](https://webrtc.googlesource.com/src/+/refs/heads/main/modules/congestion_controller/goog_cc/trendline_estimator.cc)).
  - In [`aimd_rate_control.cc`](https://webrtc.googlesource.com/src/+/refs/heads/main/modules/remote_bitrate_estimator/aimd_rate_control.cc) the increase is capped at **1.5 × the measured throughput**: it never runs far ahead of what is being delivered.
  - Feedback moved to the sender with *transport-wide CC* (per-packet arrival).
  - `ProbeController` sends probe clusters at 3× and 6× on startup, with ≥ 5 packets and ≥ 15 ms per cluster ([`probe_controller.cc`](https://webrtc.googlesource.com/src/+/refs/heads/main/modules/congestion_controller/goog_cc/probe_controller.cc)).
- [doc] **BBR** ([draft-ietf-ccwg-bbr](https://www.ietf.org/archive/id/draft-ietf-ccwg-bbr-07.html)):
  - Model: maximum delivery rate over a window plus minimum RTT over 10 s.
  - Probes the minimum RTT by deliberately lowering the rate.
  - Leaves ~15 % headroom.
- [doc] **SQP** (Google) uses "frame-coupled, paced packet trains" to sample bandwidth, plus one-way-delay-based recovery. It improved good Wi-Fi sessions by 15 % compared with Copa ([arXiv 2207.11857](https://arxiv.org/abs/2207.11857)). **It is exactly the pattern of PyroWave's `burst_t` probes.**
- [doc] **Packet trains and pairs on Wi-Fi:**
  - A-MPDU aggregation is the factor that most degrades the estimate ([Marina et al.](https://homepages.inf.ed.ac.uk/mmarina/papers/secon14.pdf)).
  - Packet pairs are a biased measurement on WLAN ([arXiv 0902.0558](https://ar5iv.labs.arxiv.org/html/0902.0558)).
  - Conclusion: measure over whole frames, not pairs, and always together with delay.
- [doc] **SCReAM** ([RFC 8298](https://datatracker.ietf.org/doc/html/rfc8298)) and **NADA** ([RFC 8698](https://datatracker.ietf.org/doc/html/rfc8698)) use queuing delay as the main signal. Their constants (100 ms target, 1.5 Mbps RMAX) are WAN constants and do not work as-is.
- [doc] **Cloud gaming literature:**
  - **Zhuge** ([SIGCOMM'22](https://chensun-me.github.io/papers/zhuge-sigcomm22.pdf)) confirms that the queue forms at the Wi-Fi AP. Its solution requires changing the AP.
  - **Pudica** ([NSDI'24](https://www.usenix.org/conference/nsdi24/presentation/wang-shibo), Tencent) aims for near-zero queue with adaptive pacing and probe packets. It reports 3.1× lower mean frame delay and 10× fewer stalls across 57,000 sessions.

### 1.6 What gets copied and what doesn't

| Idea | Origin | In this design |
|---|---|---|
| Initial test = seed, not truth | Steam, GeForce NOW | Stage A + B stored per network; the loop corrects (§3.1, §3.2) |
| Short test repeated on launch | GeForce NOW (5 s in the background) | Revalidation with stage A |
| Quality ceiling in addition to the network's | Steam Pyrowave (PSNR convar) | `B_ceiling` |
| Per-frame one-way delay as the main signal | GCC, GeForce NOW, SQP, Pudica | `q` and `g` with a synced clock |
| AIMD: −15 % of what was received, +≤ 8 %/s | GCC / libwebrtc | Same, with a plateau near the last failure |
| Don't raise beyond what is delivered | libwebrtc (1.5× throughput), ALR | Rule `rx ≥ 0.8·B` |
| Frame-shaped trains, not pairs | SQP, Wi-Fi literature | `burst_t` probes, frames of 20 packets or more |
| Bitrate change without a keyframe | lesj0610/Sunshine, NVENC header | Phase 0 |
| Lower resolution at the floor | GeForce NOW | Recommendation for the next session |
| **Not copied:** GCC's 12.5 ms threshold | — | WAN scale; on LAN we use ~2–2.5 ms (a third of the period) |
| **Not copied:** Moonlight's default (~71 Mbps) as a ceiling | — | On the tablet we measured 150–300 Mbps with no problem; the ceiling comes from quality and the test

---

## 2. What we already have

### 2.1 PR `DanielD2G/Clue#1` "feat(tuner): bitrate autotuner"

Branch `clue/bitrate-tuner`, opened on 2026-11-08: 9 commits, +2212/−5 lines across 27 files. It is 52 commits behind `main`. A `merge-tree` against `origin/main` gives **a single conflict**, in `res/values/strings.xml`.

**What it does:**

- **Spec and plan:** `ClueClient/docs/superpowers/specs/2026-10-20-bitrate-tuner-design.md`.
  - The test is "like Steam Link's": it runs on its own the first time per PC + network, can be launched by hand and suggests a bitrate.
  - It does not cover adaptive bitrate during gameplay, nor resolution or fps.
- **Test content:** a "Clue Bitrate Test" app on the host, which is Chrome in kiosk mode with WebGL noise (`tools/host/bitrate-test.html`).
  - The `install-bitrate-test.ps1` installer edits `apps.json` and **restarts the service**.
  - Better native generators now exist in ClueHost: `tools/clue/photon/clue_noise.exe` and `clue_noise_burst.exe` (see `docs/clue/measurements/2026-12-02-peaks.md`).
- **Search** (`com/clue/tuner/BitrateSearch.java`):
  - ×1.3 steps from 20 Mbps, capped at 150 Mbps.
  - Then bisection until the gap is below 10 %.
  - Suggests the best stable step × 0.85, rounded to 5 Mbps and bounded by the maximum the decoder declares.
- **Running each step** (`BitrateTunerActivity` + test mode in `Game.java`):
  - **Each step is a new session.** It closes the host app (`quitApp`), launches `Game` with the step's bitrate, warms up for 4 s, measures for 12 s and disconnects.
  - It does it this way because, according to the comment at `BitrateTunerActivity.java:279`, "a resumed session stayed at ~12 Mbps".
- **Per-step verdict** (`StepVerdict.java`): the step is stable if it meets all of these.
  - Lost frames < 0.5 %.
  - Received fps ≥ 90 %.
  - Decode p95 ≤ 2 periods.
  - Not presented < 2 %.
  - Received bitrate ≥ 65 % of requested.
  - ENet RTT p95 ≤ first step's RTT + 15 ms.
- **Measurement** (`StepCollector.java`, `MediaCodecDecoderRenderer`):
  - New cumulative counters for received, lost and rendered frames, and video bytes.
  - Decode p95 taken from `FrameTrace`.
  - RTT sampled at 10 Hz.
- **Storage** (`TunerStore.java`): by PC UUID and SSID, with "wired" or "unknown" as fallbacks.
- **Offer** (`TunerOffer.java`): dialog on the first launch to each PC+network, plus entries in the PC menu and in Settings.
- **Unit tests:** search, collector, verdict and store.

**What it lacks or gets wrong:**

| Problem | Why it matters |
|---|---|
| One step = one session (quit + launch + RTSP + 4 s warm-up) | With ~8–10 steps it takes several minutes and adds a lot of noise between steps: each one opens the app and renegotiates. With `/bitrate` it all fits in **one** 60–90 s session. |
| The network criterion is frame loss and ENet RTT | ENet RTT travels over the control channel, not the video channel, and has coarse granularity. It arrives late: by the time frames are lost, the queue has already filled. The early signal is missing, which is the **capture→complete delay** (synced clock) and its trend. |
| Doesn't use FEC recovery | Recovered blocks (`reportFinalFrameFecStatus`) give warning before a frame is lost. |
| 150 Mbps cap and fixed 0.85 factor | At home there is plenty of capacity, so the result would always be "150 × 0.85 = 125". It doesn't measure the quality/latency knee. |
| Uses the maximum bitrate the decoder declares | The vendor declares 100 Mbps (HEVC) and 80 Mbps (AV1), but both worked at 300. That cap would cut too much. |
| Content: Chrome + WebGL installed with UAC and a service restart | It is fragile. ClueHost's native noise already exists and the host can offer it without editing `apps.json` by hand. |
| SSID as the network key | Since Android 10, reading the SSID requires location permission. Without that permission it falls back to "unknown" and mixes networks. |
| No in-session adjustment | It is out of scope by design, but it is half of the value. |

**Conclusion: pick it up in part.** Step execution has to be redone; the rest is reused.
- **Kept:** `BitrateSearch` (with different parameters), `TunerStore` (with a different network key), `TunerOffer`, the UI, the cumulative counters in `MediaCodecDecoderRenderer` (including received bytes, which don't exist in `main`) and the tests.
- **Replaced:** the "one step = one session" mode of `Game`, the verdict and the Chrome app.
- It should not be merged as-is: the result at home would always be the same, and on a bad network it would take minutes.

### 2.2 PyroWave calibration and adaptive FEC on the host

**The probes** are `src/pyrowave_udp_probe.h` and the endpoints in `src/nvhttp.cpp`:

- **`GET /pyrowave-udp-probe?kbps&port&packetsize&token[&handshake=1][&fps&pacekbps]`** (`getPyroWaveUdpProbe`, `nvhttp.cpp:7537`).
  - Requires HTTPS with a paired client and no active stream ("Stop streaming before testing bandwidth").
  - Does a token-based UDP handshake to get through the client's firewall.
  - Sends **2 s** of packets. Each one carries the token (32 B) and a 32-bit sequence number (bytes 32–35).
  - Without `fps`, it spreads the rate into 1 ms groups.
  - With `fps` + `pacekbps` (`burst_t`), it sends **video-shaped** traffic: one frame every 1/fps, and in each ms a group of back-to-back packets at the `pacekbps` rate. It is the same pattern as the stream's pacer.
  - Responds via XML with `expected`, `sent`, `elapsedMs` and `sendRetries`. **The client counts what arrived.**
- **`GET /pyrowave-bandwidth-probe`:** 32 MiB download over HTTPS/TCP. It measures TCP throughput, not what matters for bursty UDP video.
- **The `serverinfo` announcement** (`PyroWaveUdpProbeVersion`, `PyroWaveUdpProbeBurstVersion`, `PyroWaveHostLinkMbps`, etc.) **is only sent if `pyrowave_mode >= 2`** (`nvhttp.cpp:4698`).
- **How the host uses the result:** the calibrating client sends `x-ss-video[0].pyrowavePaceMbps` in the ANNOUNCE (`rtsp.cpp:2601`). The host uses it as the send rate, but **only in PyroWave sessions** (`stream.cpp:2795`). For HEVC/AV1 the rate comes from `pacing_max_bitrate_kbps`, with a fixed 800 Mbps by default.
- **The budget model** is in `src/pyrowave_bandwidth.h`: real cost on the wire with 134 B of overhead per packet, critical-block FEC, `wire_ms(total_kbps, fps, link_mbps)` = ms a frame occupies on the link, and `delivery_target_ms = 4.0`.
  - **This is exactly the relationship worth using to pick the bitrate:** `t_frame = B_wire / (fps · C)`.

**PyroWave's "adaptive FEC"** (`pyrowave_policy.h:166-262`, `stream.cpp:2636-2668`) is no use for HEVC/AV1.
- It protects the *critical block* (the coarsest wavelet) with fixed parity.
- It adds parity to the detail **only if there is spare bitrate** with a still image and low cadence.
- It depends on PyroWave being intra-only and layered; HEVC/AV1 don't have that critical/detail split.

**What is reused for HEVC/AV1:**

- **The frame-shaped UDP probes.** Reused as-is, except for two changes:
  1. Announce them in `serverinfo` even when PyroWave is off. For example with `ClueLinkProbeVersion`, or simply `PyroWaveUdpProbeBurstVersion` without the condition.
  2. Add to the packet a host send timestamp (µs, `capture_clock` clock) and the frame index and packet index within the frame.
  - Without the timestamp the relative delay can still be estimated, because the send schedule is deterministic (`frame_start = start + k/fps`). But the host timer can wake up late, and the timestamp removes that doubt for 8 bytes.
- **`pyrowave::bandwidth::wire_bytes` / `wire_ms`:** to translate measured capacity into "ms per frame on the air".
- **The calibrated rate (`pyrowavePaceMbps`)** can be extended to HEVC/AV1 (it is the ROADMAP item "Pacing based on the real link").

**The `host_adaptive_pacing` controller** (`src/video_adaptive_pacing.h`, a port of Rubylight's `adaptive_pacing.rs`, off by default):
- Already **consumes `0x5502`** (`stream.cpp:1780`) and the `0x0200` ping.
- Adjusts **only the packet spacing, never the encoder bitrate**.
- Its probing logic is the closest thing in the repo to what is needed: tentative increase, acceptance after a feedback interval, rejection on loss, halving on loss outside probing, and "two distinct failed frames" before cutting.
- The block report deduplication (`video_fec_status.h` `fec_reports.record`) is reused directly.

### 2.3 Signal inventory

**Client (Clue `origin/main` + `moonlight-common-c` submodule @ `7a00b8a`):**

| Signal | Where | Unit / frequency | Reaches the host? |
|---|---|---|---|
| First packet of the frame (`receiveTimeUs`) | `VideoDepacketizer.c` (~l.831) → `DECODE_UNIT` → `MediaCodecDecoderRenderer.submitDecodeUnit` → `FrameTrace.onReceived` | µs, per frame | No |
| Frame complete (`enqueueTimeUs`) | `VideoDepacketizer.c` (~l.491), same path | µs, per frame | No |
| Host capture, in client clock (`hostCaptureTimeUs` − offset) | `VideoDepacketizer.c` `processRtpPayload` (u64 after the header) → `callbacks.c` `clueCaptureMonoUs` → `FrameTrace.captureUs` | µs, per frame (with `captureTiming`) | It's from the host |
| Host↔client clock offset | `ControlStream.c` `sendCaptureClockRequest` (0x5510, 5 Hz) / `handleCaptureClockReply` (0x5511), the lowest-RTT one out of 32 → `LiGetHostClockOffset` | µs. The minimum RTT does **not** reach Java (`callbacks.c` passes `NULL`) | Exchange |
| Host latency (`frameHostProcessingLatency`) | Sunshine header (~l.902) → `FrameTrace.hostLatency01ms` | 0.1 ms, per frame | It's from the host |
| Decode in/out, release, target vsync, present | `FrameTrace.onDecodeInput/onDecodeOutput/onRelease/onPresented` (MCDR) | ns, per frame. `presentNs` is the scheduled vsync | No |
| Per-FEC-block loss (`SS_FRAME_FEC_STATUS` 0x5502) | `RtpVideoQueue.c` `reportFinalFrameFecStatus` → `ControlStream.c` `connectionSendFrameFecStatus` → `lossStatsThreadFunc` | Only **recovered or unrecoverable** blocks. Max. 8 per 100 ms, unsequenced. Only if `IS_SUNSHINE()` | **Yes** |
| Lost frames (gaps in `frameNumber`) | `MCDR.submitDecodeUnit` (l.1733) → `VideoStats.framesLost` | Counter; 1 s windows | No (indirectly: IDR/RFI) |
| IDR request / RFI / LTR ACK | `ControlStream.c` `requestIdrFrame`, `requestInvalidateReferenceFrames`, `connectionReceivedCompleteFrame` | Events | **Yes** |
| Periodic 0x0200 ping | `lossStatsThreadFunc` | 100 ms, reliable (feeds the ENet RTT) | **Yes** |
| ENet RTT | `LiGetEstimatedRttInfo` → `MoonBridge.getEstimatedRttInfo` | ms; only the overlay uses it | No |
| ConnectionStatus POOR/OKAY | `ControlStream.c` `connectionSawFrame` (3 s window; POOR ≥ 30 %, or ≥ 15 % twice) → `Game.connectionStatusUpdate` | Event; only shows a warning | No |
| One-way delay variation (host PTS → decoder output) | `com/clue/video/PresentPolicy.trackArrival` (smoothed offset, 240-frame histogram, `marginNs`, `remaps`) | Per frame, local | No |
| Live statistics | `TraceStats` (240 frames, 1 Hz, only with overlay), `FrameMeterStats` (2048 frames, 5 Hz), `PerfOverlayListener.onPerfNumbers` (1 Hz) | — | No |
| Received bitrate | **Doesn't exist in `main`.** PR #1 adds `clueBytesReceived` | — | — |
| RTP FEC counters (`LiGetRTPVideoStats`) | Exist in C; only `packetCountVideo/Fec` are filled. No JNI | — | No |
| Decoder capability | `MCDR.decoderCanMeetPerformancePoint` (performance points). `getBitrateRange` is not queried in `main` | — | No |
| Wi-Fi link speed | Not read (`WifiInfo.getRxLinkSpeedMbps` doesn't require location permission) | — | No |

**Host (ClueHost `origin/master`):**

| Signal / actuator | Where | Notes |
|---|---|---|
| Per-frame host latency (snapshot → send) | `stream.cpp:2584-2589` → frame header, `frame_processing_latency_logger`, `session->stats.last_encode_latency_us10` | 0.1 ms. The client receives it per frame |
| Capture timestamp (DWM present) | `stream.cpp:2566-2577` (with `captureTiming`) | `capture_clock_microseconds` clock |
| Clock server | `stream.cpp:1744` (`capture_clock_request` → reply) | 5 Hz from the client |
| 0x5502 reports | `stream.cpp:1780` → `video_fec_status.h` (parsing, dedupe) → `adaptive_pacing.on_block` | **Only if `host_adaptive_pacing`.** Otherwise they are logged as unknown |
| Send counters (`traffic_t`: frames, bytes, packets, `send_losses`) | `video_adaptive_pacing.h:33`, send loop in `stream.cpp` | Losses from a full socket buffer |
| Size of each encoded frame | Send loop (`payload.size()`) | Useful to tell "big frame" apart from "slow network" |
| **Live bitrate** | `nvhttp.cpp:7405` `setBitrate` → `stream_broadcast_runtime.cpp:53` (admits against the pacing ceiling) → `dynamic_bitrate` mail → `video.cpp:5713` → `nvenc_base::set_bitrate` (`nvEncReconfigureEncoder`) | **Raise = `resetEncoder` + `forceIDR`.** Lower = no IDR. AMF has its own `set_bitrate`. The avcodec encoders rebuild the session |
| ABR capabilities | `GET /api/abr/capabilities` → `{"supported":false,"features":["runtime_bitrate"]}` | "Moonlight V+"-style clients already run their local ABR against `/bitrate` |
| FEC | `config::stream.fec_percentage` (global, 20 %); lowered on large frames to fit in 4 blocks | Not per session nor dynamic |
| VBV | `nvenc_base.cpp:503-510`: 1 frame (`averageBitRate / fps`) + `vbv_percentage_increase` | With a 1-frame VBV, rate control adjusts within ~1 frame |
| Minimum QP | Enabled by default (HEVC 23) since `2026-12-02-peaks.md` | Makes the real bitrate land **below** the requested one with easy content |

**Bitrate semantics.** At startup, the host takes `configuredBitrateKbps` and subtracts audio and 500 kbps (`rtsp.cpp:2472-2515`). `/bitrate` goes **straight to the encoder**. In both cases FEC (20 %) and headers go on top. On the wire that gives ≈ 1.2–1.25 × the encoder bitrate. The design has to settle on a single unit: I propose **encoder bitrate**, and computing the wire cost with `pyrowave::bandwidth`.

### 2.4 Existing measurements and tools

| Source | What it brings to the tuner |
|---|---|
| `ClueClient/docs/measurements/2026-11-08-tb323fu-av1-bitrate.md` | HEVC/AV1 at 80/150/300 Mbps with noise at 3040×1904@120. HEVC decode p95: 3.8 → 4.5 → 6.4 ms. Network+assembly p99: 1.2 → 2.1 → 3.4 ms. AV1 at 300: decode p95 9.4 ms. **Did not measure loss or quality.** |
| `ClueClient/docs/measurements/2026-11-08-tb323fu-165hz.md` | HEVC 150 @165: decode p50 2.6 ms, host 1.5–1.6 ms, 165.01 fps with no missing frames |
| `ClueClient/docs/measurements/2026-11-13-router-ab-puppis-vs-home.md` | At 150 Mbps there is no difference in the median between networks. The tail does differ: ping p99 7.5 (Puppis, clear channel) versus 10–20 ms (home, shared channel), and home-2 with 52 unpresented frames. **The real problem is the queue, not capacity.** |
| `ClueClient/docs/measurements/2026-12-02-tb323fu-queue-present.md` | Capture→display p50 25.6–28.0 ms. Capture→complete p50 between 5.4 and 9.9 ms depending on the run |
| `docs/clue/measurements/2026-12-02-peaks.md` | Continuous noise: capture→complete p50/p99 6.2/9.7 ms, network p99 ~2.6 ms, decode p99 ~7.5 ms. Huge frames after still scenes (solved with minimum QP). DSCP CS5 on video |
| `docs/clue/measurements/2026-12-02-165fps-host-breakdown.md`, `-f3-capture-timing.md` | Host breakdown (~2.5 ms) and validation of the synced clock |
| `ClueClient/tools/sweep.sh` | Codec × bitrate × fps sweep against "Clue Bitrate Test". SurfaceFlinger cadence, TraceAnalyze, and cross-check with the host log (`host-bitrate-mismatch` mark). **It is the basis for the A/B validation.** |
| `ClueClient/tools/TraceAnalyze.java` | p50/p95/p99 per segment, capture→complete and capture→display, scheduled cadence |
| `tools/clue/photon/clue_noise*.exe` | Content that saturates the bitrate. `--burst` alternates still and motion |

What remains to be measured: **loss and queue versus bitrate with background traffic or injected loss**, and **quality versus bitrate with real content**. Without that the quality ceiling cannot be set (see §4).

---

## 3. Proposed design

### 3.0 Core idea

For a frame of `B` encoder bits/s at `fps` frames/s, over an effective burst link capacity `C`, the airtime per frame is:

```
t_air ≈ 1.25 · B / (fps · C)        (1.25 = 20 % FEC + headers)
```

That time is added to every frame in capture→display. For example, at 150 Mbps and 165 fps (0.91 Mbit per encoder frame):

| Effective C | t_air |
|---|---|
| 1200 Mbps (5 GHz at 160 MHz, close by) | ~0.9 ms |
| 400 Mbps (another room) | ~2.8 ms |
| 150 Mbps (2.4 GHz or congested) | ~7.6 ms: more than a 6.06 ms period. **The queue grows without bound.** |

So the tuner picks `B` under three constraints, and keeps the lowest:

1. **Network:** `t_air(B, C_burst) ≤ T_air`, with a target of ~2 ms (a third of the period at 165 fps), and sustained loss ≈ 0 at that average rate.
2. **Decoder:** decode p95 ≤ ~0.6 of the period at the chosen resolution, fps and codec.
3. **Quality:** do not exceed `B_ceiling(res, fps, codec)`, the point where quality stops improving. Lacking a measurement, a configurable value: today 150 Mbps at 3040×1904@165 HEVC.

### 3.1 Active test (before playing, from the app)

It has two stages. The first needs no stream; the second is **one** session.

**Stage A: network (≈10–14 s, no stream).** Uses the host's probe endpoint, generalized.
- Clue requests `serverinfo`, sees `ClueLinkProbeVersion ≥ 1` and launches the **video-shaped** UDP probes at `fps` = the stream's:
  - `pacekbps` = the host's real send rate (today 800 Mbps).
  - Increasing average rates: 40, 80, 150, 250, 400 Mbps on the wire, 2 s each. It stops at the first one that fails.
- **Reception on the client:** UDP socket on its own thread, in Java with `DatagramSocket`, or in C inside `moonlight-core` for finer timestamps. Per packet it records arrival (`System.nanoTime`), sequence, frame and host timestamp.
- **What it computes:**
  - **Loss** per rate, and whether it comes in bursts or isolated.
  - **Burst capacity `C_burst`:** per frame, `frame_bytes / (last_arrival − first_arrival)`. The median and p10 over the ~330 frames of each rate are used.
    - Only frames of 20 packets or more count: with short trains, Wi-Fi A-MPDU aggregation inflates the estimate.
  - **Relative one-way delay** per packet: `arrival − host_send − min(...)`. From that come the jitter (p99 − p50) and **the trend** (regression slope over the 2 s).
    - Sustained positive slope = the queue is growing = that average rate exceeds the sustained capacity `C_sust`.
  - The interpretation is like GCC's *trendline* estimator, only offline and with a known schedule.
- **Result:** `C_burst`, `C_sust` (the highest rate with no slope and no loss), base loss and jitter.
- **Watch out for the tablet's Wi-Fi power saving.** Between bursts, the chip can sleep and the first packet arrives late. So:
  - The probe starts with ~200 ms of warm-up traffic that is not measured.
  - It measures at high fps, so as not to leave gaps.

**Stage B: real stream (≈60–90 s, one session).**
- **Content:** Clue launches the host's noise app, with the profile's resolution, fps and codec.
  - The right way is for ClueHost to offer it **without installing anything**: an internal "Clue Bitrate Test" app with `clue_noise.exe`, hidden in the library, like the input-only app.
  - It replaces PR #1's kiosk Chrome.
- **Steps within the session, via `GET /bitrate?bitrate=`:**
  - Starts at `B0 = min(0.5 · C_sust/1.25, 100 Mbps)`.
  - Raises ×1.25 every **6 s** (2 s of settling discarded and 4 s measured) until the first step that fails or until `min(C_sust/1.25 · 0.9, 300 Mbps)`.
  - Then does 1–2 bisection steps and **confirms by going down** one step: hysteresis matters on Wi-Fi.
  - With Phase 0 done there is no IDR when raising; without it, the IDR falls within the 2 discarded seconds.
- **Per-step criteria** (they replace `StepVerdict`): all must be met.
  - Lost frames = 0 and unrecoverable FEC blocks = 0.
  - Recovered blocks < 1 % of blocks. This needs a local counter in `reportFinalFrameFecStatus` exposed through JNI.
  - **Capture→complete p95 − the base step's p50 ≤ 2 ms**, and slope ≈ 0. This is the queue signal.
  - Decode p95 ≤ 0.6 × period (3.6 ms at 165 fps) and not growing by more than 1 ms from step to step.
  - Scheduled repeats (`TraceStats.repeatedPct`) ≤ 0.5 %.
  - Host latency p99 ≤ 0.8 × period. If it fails, the limit is the **encoder**: it is reported, and lowering the bitrate makes no sense.
  - Received bitrate ≥ 75 % of requested. With noise it should be ~100 %; less points to an encoder or pacing ceiling.
- **Recommendation:**
  - `B_rec = min(B_net, B_dec, B_ceiling)`, where:
    - `B_net` = the highest stable step × 0.8.
    - `B_dec` = the highest step with the decoder within criteria × 0.9.
    - `B_ceiling` = the quality ceiling.
  - If `B_net` ends up below a useful minimum, for example 30 Mbps at native resolution, the test recommends **lowering fps or resolution**, or switching to AV1 if the decoder can handle it: more quality per bit when the bitrate is low. That recommendation applies to the next session.

**What the user sees.** A result screen, in line with the new launcher:

> **Network "Home 5 GHz" · DanielsPC**
> Capacity: ~900 Mbps burst · no loss · jitter 0.8 ms
> Tablet: decodes HEVC 3040×1904 at 165 fps up to ≥ 250 Mbps
> **Recommended: 150 Mbps** (≈ 1 ms per frame on the air) — *limit: quality*
> [Apply] [See details] [Repeat]

"Limit: network", "limit: tablet" or "limit: PC" says which bottleneck was in charge; that avoids questions. The details view shows the step table.

**How it is stored:**
- **Key:** host UUID + network identity.
  - Without location permission there is no SSID or BSSID on Android 10+.
  - Proposal: SSID if the user granted the permission (ask for it **only** for this, explaining why). Otherwise, a fingerprint made of the gateway IP + the subnet + the band (`WifiInfo.getFrequency`).
- **Value:** `{C_burst, C_sust, loss, jitter, B_net, B_dec(res,fps,codec), B_rec, link speed at measurement time (getRxLinkSpeedMbps), date, test version}`.
- **Revalidation:** on launch, if the current *link speed* is < 60 % of the measured one, or the result is more than 30 days old, **only stage A** runs (≈ 6 s, in parallel with the launch). If `C_sust` dropped, the session's `B_max` goes down. The full test stays manual.
- It is applied by writing the bitrate preference, as in PR #1, and also as the **ceiling** (`B_max`) of the in-session loop.

### 3.2 In-session adjustment

**Where the loop runs: on the client first, on the host later.**

The client already has almost all the signals: capture→complete delay with a synced clock, the size of each frame, per-frame host latency, local FEC, decode and presenter. The actuator (`/bitrate`) also already exists.
- Running in Java it can be tested with unit tests, and it also works against stock Vibepollo/Apollo with `/bitrate`.
- **The only things only the host sees:** losses from a full socket buffer, frames the encoder pushed over budget, and the pacer state. They are sent in a host→client message (see §3.3).

**Signals per window** (250 ms ≈ 41 frames at 165 fps):

| Signal | Computation | What it indicates |
|---|---|---|
| `q` queue | p95(capture→complete − host_latency) − 10 s moving minimum of the same | Queue in the network or at the AP |
| `g` trend | Slope (regression) of the per-frame one-way delay, **corrected for size**: `bytes_i / C_est` is subtracted so that a big frame after a still scene doesn't look like congestion | Growing queue (like GCC's *trendline*) |
| `C_est` | Median of `frame_bytes / (complete − first_packet)` over frames of 20 packets or more | Instantaneous burst capacity |
| `Lu` | Lost frames, unrecoverable blocks, IDR requests | Real loss |
| `Lr` | Recovered FEC blocks / blocks | Early warning |
| `D` | Decode p95 | Decoder saturated |
| `R` | `PresentPolicy` remaps and scheduled repeats | Visible effect |
| `H` | Host latency p99 | Encoder saturated (bitrate doesn't fix it) |
| `rx` | Received bitrate | Whether the encoder uses what it is given |

**Controller** (AIMD with an overuse detector, GCC-style but with LAN thresholds):

```
state: B (encoder bitrate), B_max (active test), B_min = max(10 Mbps, 0.25·B_max),
       B_bad (last level where it had to go down, forgotten after 60 s), t_last_change

every 250 ms window:
  overuse  = Lu > 0 in 2 consecutive windows
          or q > Q_high (2.5 ms) in 2 consecutive windows
          or g > G_high (sustained over 2 windows)
          or Lr > 5 %
  decoder  = D > 0.75·period in 4 consecutive windows

  if overuse:       B_bad = B; B = max(B_min, min(0.85·B, 0.9·rx)); hold = 5 s
  else if decoder:  B_max_session = 0.9·B; B = min(B, B_max_session); hold = 10 s
  else if hold expired and rx ≥ 0.8·B (not content-limited):
       if B < 0.9·B_bad:  B = min(B_max, 1.08·B)  per second   (fast increase far from the last failure)
       else:              B = min(B_max, 1.02·B)  per second   (plateau near the last failure)
  if H p99 > period: don't touch B; warn "the PC can't keep up" and suggest lower fps or resolution next time
```

**How oscillation is avoided:**
- **Asymmetry:** goes down fast (×0.85 in ≥ 500 ms) and up slowly (+2–8 %/s).
- **Hold** of 5 s after each decrease.
- **Memory of the last failure** (`B_bad`): rises more slowly near it, like CUBIC's plateau or BBRv2's `inflight_hi`.
- **Dead band:** changes smaller than 3 % are not applied.
- **Rate-limited changes:** at most one `/bitrate` per second when raising and one every 500 ms when lowering. The host already merges bursts of requests (`video.cpp:5713`).
- **Don't raise if the content doesn't use the bitrate** (`rx < 0.8·B`). It is GCC's *application-limited region*: with minimum QP and easy scenes the encoder doesn't fill the budget, and "raising" proves nothing.
- **Filter single-frame spikes:** scene changes and big frames. That is why `q` uses a window's p95 and `g` is corrected for size, instead of using the maximum.
- **Limits:** never above the test's `B_max` (nor below `B_min`). If it stays at `B_min` for more than 10 s with overuse, a warning is due: "The network can't handle this resolution".

**Changing the bitrate without a keyframe (Phase 0).**
- Today `nvenc_base::set_bitrate` sets `resetEncoder = 1` and `forceIDR = 1` when raising (`nvenc_base.cpp:1173-1176`). The reason in the comment is "so as not to drain the old VBV".
- With a 1-frame VBV (`averageBitRate / fps`) the VBV drains in ~1 frame, so the IDR buys nothing. And it costs a frame several times the normal size right when we are testing whether the network can take more.
- The NVENC header (`nvEncodeAPI.h`, `NV_ENC_RECONFIGURE_PARAMS`) says `resetEncoder` "should be used only with an IDR frame". That is: the IDR-free path is `resetEncoder = 0, forceIDR = 0`, with only `averageBitRate`, `maxBitRate` and `vbvBufferSize` changed.
- The capability `NV_ENC_CAPS_SUPPORT_DYN_BITRATE_CHANGE` exists; it has to be queried first.
- The fork [lesj0610/Sunshine PR #14](https://github.com/lesj0610/Sunshine/pull/14) says it already does it this way: it changes the NVENC bitrate on the fly without a keyframe.
- **There are reports that NVENC forces an IDR anyway** in CQP or when changing the framerate ([NVIDIA forum](https://forums.developer.nvidia.com/t/change-constant-qp-value-without-generating-idr/74004), [another](https://forums.developer.nvidia.com/t/nvenc-generates-idr-frames-when-reconfiguring-the-codec-with-a-new-framerate/125469)). We use CBR and don't change the framerate, but it has to be **measured**: see "Requested measurement" in §4.
- **Proposal:** a `nvenc_bitrate_change_idr` option (default `false` in ClueHost), and logging of the frame type after the change.
- If the IDR turned out to be unavoidable on some driver, the loop still works: increases are infrequent (≤ 1/s) and decreases don't need it.
- Resolution and fps are **not** changed in session: they require an IDR, reconfiguring `MediaCodec` and renegotiating. They remain a recommendation for the next session.

**Adaptive FEC** (after the bitrate, same loop). With `Lr ≈ 0` sustained on a clean network, 20 % FEC is wasted bandwidth. The host could drop to the minimum parity (2 packets per block) and go up to 20–30 % with high `Lr` but `Lu = 0`, which is isolated loss and not congestion: there FEC helps and lowering the bitrate doesn't. It requires `fec_percentage` to become per-session. It is the ROADMAP item "Adaptive FEC with the `0x5502` report".

### 3.3 Protocol

**What needs nothing new (Phases 0–2):**
- **Active test, stage B, and client-side loop:** `GET /bitrate?bitrate=<kbps>` and `GET /api/abr/capabilities`, which already exist. Clue uses them only if `capabilities.features` contains `"runtime_bitrate"`. Against a stock host without that endpoint, the tuner stays at "static test only" and the loop is turned off.
- **Stage A:** `/pyrowave-udp-probe` as-is, if the host announces `PyroWaveUdpProbeBurstVersion`.

**New extensions** (all optional, negotiated):

| What | Channel | Negotiation | Compatibility |
|---|---|---|---|
| `ClueLinkProbeVersion` = 2 in `serverinfo`: probe with send timestamp (u64 µs) + frame and packet, announced even when PyroWave is off | HTTPS (nvhttp) to request it, UDP for the data | The client reads the XML field; if it's missing, it uses PyroWave's v1 or skips stage A | Stock clients ignore unknown XML fields |
| Internal "Clue Bitrate Test" app (native noise) | `applist` / `launch` | An attribute in `applist` (`<ClueTestPattern>1</ClueTestPattern>`) | Stock hosts: the tuner asks to install it or skips stage B |
| `x-clue-rate` in the SDP: `a=x-clue-rate.version:1` from the host in the DESCRIBE; the client replies `x-clue-rate.version=1` in the ANNOUNCE | RTSP | Same pattern as `x-ss-video.captureTiming` (`rtsp.cpp:2169`, `2379`) | Stock moonlight-common-c ignores unknown attributes; a stock host never offers it |
| `0x7A01 CLUE_RATE_FEEDBACK` client→host, every 250 ms: `q`, `g`, `C_est`, `Lr`, `Lu`, `D`, `R`, `rx`, window number | Control stream (ENet), generic channel, **unsequenced** (like 0x5502: losing one doesn't matter and doesn't block the queue) | Only if `x-clue-rate` was negotiated | A stock host never receives it |
| `0x7A02 CLUE_RATE_STATE` host→client, on state change and at 1 Hz: applied bitrate, `send_losses`, over-budget frames, current FEC and reason for the last change | Same | Same | — |
| `0x7A03 CLUE_RATE_SET` client→host: bitrate request over the control channel, instead of HTTPS | Same, reliable | Same | Replaces `/bitrate`, which does a TLS handshake per request (the host closes the connection after each response) |

The `0x7A00–0x7AFF` range is the one the ROADMAP reserves for `x-clue-*`. The clock is already handled by `captureTiming`; no other exchange is needed.

**Where to move the loop.** With `0x7A01` the host can run the controller itself, combining the client's feedback with its own signals (frame size, `send_losses`, pacer). It reacts without TLS or HTTP, and can combine bitrate, FEC and pacing in one place: `adaptive_pacing_t` is already there and shares the 0x5502 dedupe. I recommend **starting with the loop on the client** and moving it to the host only if measurement shows that `/bitrate` latency or the lack of host signals matters.

---

## 4. How it is validated

**Arms to compare:**
1. **Fixed 150 Mbps** (today).
2. **Fixed at the value the active test recommends.**
3. **Adaptive** (in-session loop with the test's `B_max`).

**Network conditions** (each in a block, with the arms interleaved ABCABC):

| Condition | How it is reproduced |
|---|---|
| Clean | Puppis, channel 149, wired PC, no other devices |
| Background traffic | Another device on the same AP with downstream UDP `iperf3` at 200 and 400 Mbps (or TCP with several flows), from the PC or a second device. Intermittent variant: 5 s on and 5 s off, which is what tests the loop |
| Injected loss | On the host, `clumsy` (WinDivert) on the video port (57998): 0.5 % and 2 % random loss, and a bursty variant. It serves to separate "isolated loss → FEC" from "congestion → lower bitrate" |
| Degraded link | The tablet in another room or on 2.4 GHz (PHY < 300 Mbps). The `link speed` is noted |

**Content:**
- `clue_noise.exe` at 165 fps: worst case, saturates.
- `clue_noise_burst.exe --burst 3`: still → motion, tests the big-frame filter and the *app-limited* mode.
- A real game with a repeatable scene, for quality.

**Runs:** ≥ 3 per arm and condition, 120 s each, with an extended `sweep.sh` (it already interleaves and cross-checks the host log). The first 10 s are discarded.

**Metrics** (from highest to lowest weight):

| Metric | Source | "Better" means |
|---|---|---|
| Capture→display p50 and **p99** | `TraceAnalyze` (synced clock) | Lower p99 without worsening p50 by more than 0.5 ms on a clean network |
| Stalls: gaps between presents > 50 ms and > 200 ms, per minute | `frames.csv` | Fewer |
| Repeated frames (SF 1x cadence, `repeatedPct`) | `sweep.sh`, `TraceStats` | More 1x |
| Lost frames, IDR requests, unrecoverable blocks | Client and host log | Fewer |
| Average delivered bitrate and **bitrate changes per minute** in steady state | Host log ("Applied runtime bitrate") | On clean: ≤ 1 change/min and bitrate close to `B_rec`. With intermittent background: follows capacity without oscillating |
| Quality | Average per-frame QP from the encoder (NVENC provides it in `NV_ENC_LOCK_BITSTREAM::frameAvgQP`; not logged today, add it), and offline VMAF/PSNR on a recording of the stream against the source for the real-game scene | Equal or better quality at equal queue. On clean, arm 2 must not lose visible quality against arm 1 |

**Acceptance criterion:**
- On a clean network, arms 2 and 3 don't worsen p50 (±0.5 ms) or quality.
- With background traffic or a degraded link, arm 3 lowers p99 and stalls consistently across the 3 runs, with no more than 2 changes per minute in stable stretches.

**Requested measurement** (before Phase 0; it needs the host and tablet free, so **I did not run it**):
1. With `clue_noise.exe` at 165 fps and HEVC, start a stream at 80 Mbps and call `/bitrate` with 120, 150, 100 and 60 Mbps every 10 s (`curl` with the client certificate, or a debug button in Clue).
2. On the host: check the log for "NvEnc: ... bitrate reconfigured" and the size of the frame after each change.
3. On the client: `frames.csv` (capture→complete) and SurfaceFlinger, to see whether there is a jump or a stall.
4. Repeat with a build that uses `resetEncoder = 0, forceIDR = 0` when raising.
- **Decides:** whether Phase 0 is needed, and how long rate control takes to settle after a change. That sets stage B's 2 s of settling and the loop window.

**Another missing measurement:** quality versus bitrate (VMAF) with real content at 3040×1904@165, HEVC and AV1, to set `B_ceiling` with data.

---

## 5. Risks, phases and recommendation

**Risks:**

| Risk | Mitigation |
|---|---|
| Wi-Fi changes within seconds (rate adaptation, neighbors, power saving): the active test is a snapshot | 0.8 factor, revalidation with stage A, and above all the in-session loop |
| Packet trains lie on Wi-Fi (A-MPDU aggregation, AP queues) | Only frames of 20 packets or more, median and p10; the final decision is made by stage B with real video |
| Content: CBR + minimum QP make the real bitrate land low with easy scenes | *Application-limited* mode: don't raise if `rx < 0.8·B` |
| Big frames after still scenes look like congestion | Size correction in `g`; p95 per window; minimum QP already bounds the spikes |
| `/bitrate` over HTTPS: one TLS handshake per request (~10–30 ms on Wi-Fi, to be estimated) | Enough for ≤ 1 change/s; if not, `0x7A03` over the control channel |
| IDR when raising (Phase 0 not validated on all drivers) | Config option and measurement; the loop raises rarely and slowly |
| Other sessions use the same host (`set_bitrate_for_sessions` filters by client UUID) | Today there is one client; if there are more, the loop should consider the aggregate |
| Location permission for the SSID | Alternative network fingerprint |
| Stock hosts and clients | Everything sits behind announced capabilities; without them the tuner degrades to "static test" or turns off |

**Phases:**

| Phase | What | Where | Difficulty |
|---|---|---|---|
| **0** | Requested measurement. `set_bitrate` without IDR when raising (option), querying `NV_ENC_CAPS_SUPPORT_DYN_BITRATE_CHANGE`. Log of frame type and QP after the change | ClueHost | Low (1–2 days) |
| **1 · MVP** | Active test stage B in **one** session via `/bitrate`. Internal noise app on the host. New criteria (capture→complete, recovered FEC, decode, repeats, host). Result and storage per PC+network. Pick up from PR #1: search, store, offer, UI, counters and tests | Clue + a little host | Medium (1–2 weeks) |
| **2** | Stage A: UDP probes announced without PyroWave, v2 with timestamp. Receiver in Clue. Quick revalidation on launch | Both | Medium (1 week) |
| **3** | In-session loop on the client against `/bitrate`, with the signals from §3.2, controller tests with recorded traces (the ones in `traces/` work for *replay*) and full A/B validation | Clue | Medium-high (2–3 weeks, half of it validation) |
| **4** | `x-clue-rate` (`0x7A01`–`0x7A03`): host state to the client; optionally the loop on the host next to `adaptive_pacing_t`; per-session, adaptive FEC | Both (+ moonlight-common-c) | High (3–4 weeks) |
| **5** | Resolution, fps or codec recommendations with quality data (VMAF) per profile | Clue | Medium |

**Recommendation:**
1. Do **Phase 0 and Phase 1** now. They cost little, don't change the protocol, and solve what Daniel asked for: "run one test and get the bitrate".
2. **Phase 3** is the one that adds the most in real use, because the measured problem is the queue on shared networks, not capacity. It is best done after Phase 2, which gives it `B_max` and the revalidation.
3. Leave Phase 4 for when Phase 3 shows it is needed.
4. **About PR #1:** don't merge it as-is. Open a new one from `main` that brings over its reusable pieces and replaces the step execution with a single session. When opening it, close the old one with a link.
