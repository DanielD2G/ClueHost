# 2026-12-03 — Native app, stage 1: host A/B with the control pipe and the app open

**What was compared:**
- **Previous:** the ClueHost that was installed (build from 2026-12-02 20:20, no control pipe).
- **This branch** (`feat/native-ui-stage1`): host with `\\.\pipe\ClueHost.Control`, plus the native app (`cluehost-app.exe`) open and connected during each run.

**Conditions:**
- TB323FU over home Wi-Fi, "Clue Bitrate Test".
- HEVC at 150 Mbps, client at 165 fps.
- `sweep.sh 120 "forceh265 150000 165"`, 120 s per run.
- Each build change restarts `ClueHostService`.
- `sweep.sh` launches against "DanielsPC" (Apollo) by default. A copy of `tools/` with the name `ClueHost` was used.

| Run | Build | Display helper | Stream fps | hostLatency p50 / p99 | Decode p50 / p99 | Complete→screen p50 / p99 | 1x cadence |
|---|---|---|---|---|---|---|---|
| A1 | previous | cold | **19.07** | 7.4 / 56.3 | 5.13 / 7.53 | 21.64 / 27.24 | 0.9% |
| B1 | this branch | inherited | 165.01 | 1.7 / 2.0 | 3.20 / 6.28 | 19.15 / 22.79 | 99.7% |
| A2 | previous | inherited | 165.01 | 1.7 / 2.0 | 3.20 / 6.37 | 19.35 / 22.42 | 99.7% |
| B2 | this branch | inherited | 165.01 | 1.7 / 2.0 | 3.21 / 6.05 | 18.08 / 22.82 | 99.7% |
| A3 | previous | cold | **18.89** | 8.5 / 44.4 | 5.17 / 7.53 | 21.70 / 26.84 | 1.0% |
| B3 | this branch | cold | 165.00 | 1.7 / 2.0 | 3.23 / 6.24 | 18.61 / 22.60 | 99.6% |

(ms. Traces in `Clue/traces`: `20261203-010442`, `-010751`, `-011055`, `-011404`, `-011754`, `-012120`.)

"Inherited" means the `sunshine_display_helper.exe` from the previous run stayed alive during the build change. In B2 this also prevented copying the new helper. "Cold" means all processes under `C:\ClueHost` were closed before starting.

## Reading

- **The control pipe and the open app don't change the host.** In the valid runs, `hostLatency` is 1.7 / 2.0 ms in both builds, identical down to the tenth. Decode and cadence are also the same. Complete→screen varies ±1 ms between runs with no ordering by build, as already seen in F3.
- **The previous build starts at ~19 fps when the display helper starts cold.** It happened in both cold runs of the previous build (A1, A3). This branch cold (B3) gives 165 fps. It's not an effect of the app: the previous build has no pipe and the app wasn't open in its runs. Noted in case it reappears in the current build.
