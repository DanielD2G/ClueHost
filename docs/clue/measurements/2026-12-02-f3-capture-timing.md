# 2026-12-02 — F3: capture→screen with a synchronized clock, and F2 revisited

**What was added:**

- **ClueHost** (`ada2f60c4`): in `captureTiming`, the capture timestamp is now the DWM present (raw `frame_timestamp`, before pacing). It used to be the moment of the snapshot. If the backend has no present, the snapshot is used.
- **Clue** (branch `feat/capture-timing`):
  - `moonlight-common-c` (`clue/capture-timing`) negotiates `x-ml-video.captureTiming` when the host advertises `x-ss-video.captureTiming:1`.
  - It reads the 8 capture bytes that follow the short header.
  - It exchanges `0x5510`/`0x5511` five times per second over the control channel and takes the lowest-RTT sample among the last 32 as the clock offset.
  - The JNI converts the capture time to the trace clock. `frames.csv` gains the `captureUs` column, and `TraceAnalyze`/`sweep.sh` report `captura->completo` and `captura->pantalla(prog.)`.
  - Stock hosts don't advertise the attribute and don't change. Vibepollo 2.24.0 does advertise it, with the snapshot timestamp.

**Conditions:** ClueHost on the TB323FU (home Wi-Fi), "Clue Bitrate Test" (content at 120 fps), client at 120 fps, HEVC at 150 Mbps. `clue_capture_follow_present` alternated G, F, G, F, 120 s per run.

| Run | Mode | Stream fps | Capture→complete p50 / p95 / p99 | Capture→screen (sched.) p50 / p95 / p99 | Complete→screen p50 | 1x cadence |
|---|---|---|---|---|---|---|
| F3-grid-1 | grid | 120.01 | 5.53 / 7.99 / 9.45 | 24.99 / 31.76 / 32.91 | 18.19 | 99.7% |
| F3-follow-1 | follow | 120.74 | 4.94 / 7.15 / 11.01 | 25.99 / 30.85 / 31.38 | 21.48 | 99.5% |
| F3-grid-2 | grid | 120.01 | 5.13 / 6.93 / 9.56 | 25.79 / 30.29 / 31.54 | 21.25 | 99.3% |
| F3-follow-2 | follow | 120.77 | 5.09 / 7.70 / 9.86 | 24.81 / 28.46 / 32.90 | 18.61 | 99.7% |

(ms. Traces: `traces/20261202-153816`, `-154149`, `-154528`, `-154900`. Summary in `traces/cluehost-f3.txt`.)

## Reading

- **F2 doesn't improve end-to-end latency in this scenario.**
  - Capture→screen: grid 24.99 and 25.79 ms, follow 25.99 and 24.81 ms. The difference flips sign between rounds (±1 ms).
  - Capture→complete drops on average only ~0.3 ms with follow (0.6 and 0.04 ms per round).
  - The ~2 ms present→snapshot gain shown by the host log doesn't show up on the client at a magnitude that can be separated from the noise.
- **Complete→screen is not useful for comparing host modes.** This time it came out the opposite of the previous measurement: follow 21.48 / 18.61 ms vs. grid 18.19 / 21.25 ms. It's dominated by the phase between arrival and the panel vsync, which changes every session.
- **Capture→complete is the useful new metric**, and for the first time it measures host + network with the same clock: p50 ~5 ms and p99 ~9.5–11 ms.
  - Adding `hostLatency01ms` (~2 ms) and the network (~0.3 ms), ~2.5 ms remain for the DWM present to snapshot and the clock error.
- **Clock limit:** the offset comes from the exchange over Wi-Fi. An asymmetry in the link adds equally to all samples in a session, and can change between sessions on the order of 1 ms. Resolving differences smaller than ~1 ms needs more runs or logging the offset's RTT in the trace.

## Decision

- `clue_capture_follow_present` stays **off by default**. It doesn't improve end to end, it sends at the virtual display's rate instead of the client's, and in the follow runs the queue→present p99 comes out high (69–179 ms vs. 26–28 ms with grid).
- `captureTiming` with the DWM present becomes standard instrumentation: with ClueHost, every `sweep.sh` run reports capture→complete and capture→screen.

## Pending

- Log the clock's RTT and offset in `summary.txt`, to estimate the error per session.
- With this metric, measure what F2 didn't solve: content at a real 165 fps and real games with Reflex/a limiter.
