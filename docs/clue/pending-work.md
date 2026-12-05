# Pending work in ClueHost and Clue

Audit of 2026-12-04, read only. Base: `DanielD2G/ClueHost` `origin/master` at `6d5cef54a` and `DanielD2G/Clue` `origin/main` at `88e41407`, after `git fetch` in both repos. Each status was checked against the code, the branches and the PRs, not against what each plan says about itself. In the client, every checkbox in the plans is still `[ ]`, even where the work is done, so the checkboxes are not a reliable source.

**How to read the tables**

- **Status:** done, partial, not started, or untested (it is in the code, but the real test is missing).
- **Effort:** XS (under 1 h), S (a few hours), M (1 to 3 days), L (1 to 2 weeks), XL (more than 2 weeks).
- **Who:** **Execute** means it can be sent to a thread without asking anything. **Decision** means Daniel has to decide first. **Permission** means the task is already clear, but it uses the installed host, the tablet or the PC (reboot, suspend), so it needs Daniel's OK for that moment.
- PRs are named as `ClueHost#N` and `Clue#N`.

## Status at the close of 2026-12-04

The tables below are the snapshot from the audit. This section adds what was decided and what was sent for execution afterwards. The session that coordinates the threads made these decisions as Daniel's representative.

**Decisions made** (the full question for each one is in section 4)

| Decision | What was decided | Affected rows |
|---|---|---|
| D1 | For now the installer ships unsigned. The signing step stays ready | H6 |
| D2 | The installer installs its own drivers and stops depending on Apollo. The first release is published when the pipelines work, and Daniel publishes it | H6, C26 |
| D3 | The host's Steam and Playnite import stays until the Rust library replaces it | H1 |
| D4 | The upstream workflows are deleted. Pages comes out of the Clue repo | H14, H15 |
| D5 | The host detects updates and the app shows them | H16, H7 |
| D6 | The library goes inside Apps | H20 |
| D7 | NVIDIA optimization is manual, per game and with Revert. SteamGridDB, not for now | H22, H24 |
| D9 | Closed: `host.status_changed` (H10) and the device name (C27) | H10, C27 |
| D12 | The `cluehost-steam` mockups are kept in `docs/`: they are in [`docs/cluehost/mockups/cluehost-steam/`](../cluehost/mockups/cluehost-steam/decision.md) | H38 |
| D13 | The "Coming soon" entries in the Quick Menu are hidden | C9 |
| D15 | The product name is corrected in every language | C22 |
| D16 | Moonlight's network test and STUN stay in use | C24 |

**Still open for Daniel**

- **D8:** how to identify the network in the tuner.
- **D10:** the order of the roadmap proposals.
- **D11:** the by-eye color tests.
- **D14:** the high-priority send thread (controller link detection was discarded, see below).

**Criterion: we focus on Clue and ClueHost.** Whatever does not add to the two products is discarded instead of staying as pending. Daniel asked for it in these words (translated): "that stuff doesn't matter anymore. We focus on Clue".

**Discarded or closed**

| What | Status | Evidence |
|---|---|---|
| C3: [Clue#1](https://github.com/DanielD2G/Clue/pull/1), the old autotuner | Closed on 2026-12-04 with a comment: it is replaced by the plan in `docs/clue/bitrate-tuner-study.md` | The `clue/bitrate-tuner` branch is kept, because the study reuses the search, the per-PC-and-network storage, the UI and the tests |
| C16: detect the controller link (USB, BT or 2.4 GHz) and the part of D14 that asked about it | Discarded | The Bluetooth controller diagnosis (worktree `adoring-hodgkin-931aa6`, local branch `claude/adoring-hodgkin-931aa6`, one unpushed commit) is discarded. It was checked that it only contains `measurements/2026-10-19-mandos-bluetooth.md`, `tools/controller/*` and ignored build artifacts. **They still have to be deleted:** the environment's permissions blocked `git worktree remove` and `git branch -D`, so Daniel has to delete them |

**In progress**

| Rows | Who owns it |
|---|---|
| H19 | **Done:** the `ui/cluehost-library` crate is already on `origin`, commit `d589a828e`, branch `feat/playnite-study-4bd7e7` |
| H20 to H24 (library) | **Paused by Daniel's decision.** The focus now is Xbox mode and Clue. The work done stays on the `feat/playnite-study-4bd7e7` branch |
| H11 (merge of `ClueHost#2`) | The Xbox mode session |
| H6, H12, H13, H16 | The release pipeline session |
| H7 | The installer session, [ClueHost#6](https://github.com/DanielD2G/ClueHost/pull/6) |
| H3, H4 | [ClueHost#5](https://github.com/DanielD2G/ClueHost/pull/5) |
| Host settings | Branch `feat/settings-cleanup-4064f7` |
| C1, C2 and [Clue#12](https://github.com/DanielD2G/Clue/pull/12) | The Library panel session |
| C21, C22, C25, C26 | The Clue release and settings sessions |
| C4 | The tuner study is being pushed |
| H38 | Done in this PR (mockups copied to `docs/cluehost/mockups/`) |

---

## 1. ClueHost

### 1.1 Native UI (spec `docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md`)

Stages 1 to 4 are in `master`: control protocol, pipe, `cluehost-proto`, `cluehost-client` and `cluehostctl`, Pairing, Settings, Apps, Logs and Maintenance. They came with `ClueHost#1`, commits `3a2fa3714` to `0b5f28df7`. What follows is what is missing.

| # | What it is | Plan or stage | Status | Evidence | What exactly is missing | Depends on | Effort | Who |
|---|---|---|---|---|---|---|---|---|
| H1 | Delete the web UI and `confighttp` | Stage 5 | Not started | `src/confighttp.cpp` and `confighttp_{steam,playnite,lutris,rtss}.cpp` are still there. `main.cpp:1111` starts `confighttp::start`. CMake builds the web with npm (`cmake/targets/common.cmake:9-10`, `web.cmake:36`). `src_assets/common/assets/web` is intact | 1) Move `apps_file_mutex`, `refresh_client_apps_cache` and `ensure_remote_session_apps` from `confighttp` to `apps_store` (used by `apps_store.cpp:31,42,57` and `nvhttp.cpp:3344`). 2) Replace the uses of `confighttp::PORT_HTTPS` (`upnp.cpp:97`, `entry_handler.cpp:33,280`, `http_auth.cpp:1302+`) and `wait_for_ui_ready` (`entry_handler.cpp:253`, `config.cpp:2646`). 3) Delete the web, the npm target and the dead keys in `config.cpp` (8 keys for steam, playnite, webrtc and csrf). 4) Run the A/B measurement the spec asks for | Merge H11. Decide about the Steam and Playnite import that lives in `confighttp_*` today (D3) | L | Decision (D3) and then Execute |
| H2 | Web login, sessions, CSRF and tokens | Stage 5 | Not started | `http_auth.cpp`, `config_http_login_limiter.h` and `config_http_policy.cpp` are still present | Delete them together with H1 | H1 | (within H1) | Execute with H1 |
| H3 | The host's own tray | Stage 5 | Partial | `src/system_tray*.cpp/h` are still there and active by default (`config.cpp:1133`, `true // system_tray`). `main.cpp:742` starts the tray and `nvhttp.cpp` calls it on lines 2996, 4400 and 7136. `ClueHost#5` only adds `system_tray = disabled` from `tools/clue/install.sh` | Merge `ClueHost#5`. Then, in stage 5, delete `system_tray*` and its calls | `ClueHost#5` should be merged together with H4 or after it (without the host's tray and without autostart, after a reboot there is no icon and no PIN notice) | S (#5) + S | Execute (another session is already on #5) |
| H4 | Automatic start of `cluehost-app` at sign-in | Stage 5 | Not started | There is no Run key or scheduled task code in `ui/` | Register the app at sign-in (Run key or scheduled task) from `install.sh` and, later, from the installer | — | S | Execute |
| H5 | `ClueHost#5` follow-ups in the app's tray | Stage 1 T6 and `ClueHost#5` | Partial | `ui/cluehost-app/src/tray.rs:27-31` only has Open, Restart host and Quit | Show the stream status in the icon or the tooltip, as the spec asked for in stage 1. Restore the notices that are lost with the host's tray off: client paired or connected, launch error, ViGEm missing, update available | H4 | S–M | Execute |
| H6 | Own release pipeline and installer | Stage 5 | Not started | `.github/workflows/*` are the upstream ones (`sign-release.yml` with SignPath, `daily-prerelease.yml`, no cargo step at all). WiX and CPack (`cmake/packaging/windows*.cmake`) do not package `cluehost-app`, `cluehostctl` or `cluehost-xbox-mode`. The only installation is `tools/clue/install.sh`, which depends on an installed Apollo (it uses its drivers and copies its `apps.json`). There is no release in either repo | A workflow that builds the host and `ui/` and publishes an installer with the Rust binaries and the drivers, without depending on Apollo, with its own version | Decisions D1 and D2 (signing and drivers) | L | Decision |
| H7 | Downloading and installing updates from the app | Stage 4, moved to 5 | Not started | `ui/cluehost-app/src/maintenance/releases.rs:7` only queries `DanielD2G/ClueHost/releases/latest`, and since there are no releases it always says there are none | Download, SHA-256 verification and installation with UAC | H6 | M | Execute after H6 |
| H8 | Delete WebRTC | Stage 6 | Not started | `src/webrtc_stream.cpp` and its hooks in about 12 files. It is only left out of the build by `SUNSHINE_ENABLE_WEBRTC OFF` (`cmake/prep/options.cmake:18`) | Delete the code, the options and `cmake/dependencies/webrtc.cmake`. A/B measurement | H1 | M | Execute |
| H9 | "ClueHost Web UI" texts in messages the client sees | Stage 5 | Not started | `nvhttp.cpp:4204` and `nvhttp_bitrate_policy.h:38` | Change the text so it points to the desktop app | — | XS | Execute |
| H10 | `host.status_changed` event | Stage 1 T2 | Not started, replaced by polling | The app queries `host.status` periodically (`shell.rs:36`) | Nothing, unless the polling becomes a problem. Proposal: close it as discarded | — | — | Minor decision (D9) |

### 1.2 PRs, CI and publishing

| # | What it is | Origin | Status | Evidence | What exactly is missing | Depends on | Effort | Who |
|---|---|---|---|---|---|---|---|---|
| H11 | [ClueHost#2](https://github.com/DanielD2G/ClueHost/pull/2): launch modes, Xbox mode and the library base | 2026-12-04 release | Partial: open, MERGEABLE, 16 commits, head `e1763580a` | Its client counterpart, `Clue#8`, is already merged, so the client shows buttons that the host on `master` does not have yet. Red checks: `host-regressions` and `windows / Windows` (see H12 and H13), which were already failing in `ClueHost#1` | Approve the merge. Before or after, fix H12 and H13 so CI goes green. The fork's `AGENTS.md` and `docs/cluehost/` exist only on this branch | H12 and H13 if green CI is wanted | XS (merge) | Decision (approve merge) |
| H12 | CI `host-regressions` fails | CI | Broken | `tests/input/test_legacy_feedback_admission.py:46` reads `src/platform/linux/input/inputtino_gamepad.cpp`, which was deleted in the Windows-only cleanup | Remove the Linux part from the test, or the whole test if it only covers Linux | — | XS | Execute |
| H13 | CI `windows / Windows` fails | CI | Broken | `test_component_resource_config_catalog` fails (1 of 207, run `47388691421`). Locally, 10 more tests fail that were already failing on the base: `steam_artwork`, `encoder_probe_lifetime`, `video_capture_demand`, `wgc_gpu_priority`, `vulkan_hdr_layer_registration`, `legacy_driver_trust_plan`, `display_reboot_state`, `usbip_package`, `bootstrap_migration` and `common_assets`. `video_pacing_admission` does not compile with GCC 16 | Fix `resource_config_catalog` for CI and go over the others: fix them, or delete them if they test code that no longer exists | — | S–M | Execute |
| H14 | "Deploy GitHub Pages" fails on every push to `master` | Upstream CI (`update-pages.yml`) | Broken | `actions/configure-pages`: "Get Pages site failed … Not Found". Pages is not enabled in the repo. The workflow published upstream's Arch packages | Delete the workflow, or enable Pages if a site is wanted | — | XS | Decision (D4) |
| H15 | Upstream workflows that do not apply | CI | Not started | `daily-prerelease`, `sign-release` (Nonary's SignPath), `allocate-release-version`, issue bots (`logs-needed-*`, `fixed-issue-follow-up`, `environment-specific-closure`, `_top-issues`), `localize` and `tester-windows-installer` | Delete what does not apply and rewrite what remains as part of H6 | D4 | S | Decision (D4) and then Execute |
| H16 | Update notices and links that point to Vibepollo | Branding | Not started | `cmake/prep/build_version.cmake:29-30`: `SUNSHINE_REPO_OWNER "Nonary"`, `SUNSHINE_REPO_NAME "vibepollo"`. Used by `src/update.cpp:129`, with a check every 24 h by default (`config.cpp:1139`). Also `CMakeLists.txt:9`, `cmake/prep/options.cmake:4,6`, `cmake/packaging/common.cmake:12`, `OverviewView.vue:532,538`, `src_assets/windows/misc/sunshine-setup.ps1:18` and 121 mentions in `packaging/windows/bootstrapper/VibeshineInstaller.cs` | Change the default to `DanielD2G/ClueHost` (or turn off the host's check and keep only the app's) and change URLs and names. The `Vibeshine*` installer is rewritten with H6 | — | S | Execute (see D5 to decide who notifies) |
| H17 | Host installed on this PC predates the logo change | Branding | Outdated | `C:\ClueHost\sunshine.exe` is from 2026-12-04 at 14:21 and `cluehost-app.exe` from 14:24, both from the `feat/xbox-mode-study-129542` branch. The logos (`ClueHost#3`) were merged at 15:18 | Reinstall from `master` with `tools/clue/install.sh` once #2 and #5 are merged | H11, H3 | XS | Permission (touches the installed host) |
| H18 | Windows-only cleanup | Roadmap and project memory | Partial | 34 files in `src/` still have `__linux__` or `__APPLE__` blocks. The flatpak submodules are still in `.gitmodules` | Delete the non-Windows code and submodules | — | M | Execute |

### 1.3 Playnite-style game library (study `docs/cluehost/playnite-study.md`, in `ClueHost#2`)

> **Paused by Daniel's decision (2026-12-04).** The focus now is Xbox mode and Clue. H19 is already done: the crate was pushed to `origin` in commit `d589a828e` on the `feat/playnite-study-4bd7e7` branch. H20 to H24 are paused, not discarded.

| # | What it is | Plan or stage | Status | Evidence | What exactly is missing | Depends on | Effort | Who |
|---|---|---|---|---|---|---|---|---|
| H19 | **Uncommitted `ui/cluehost-library` crate** | F0, F1 and F3 | Partial and **at risk**: it is lost if the worktree is deleted | Worktree `playnite-study-4bd7e7`: 20 `.rs` files, about 2,200 lines, about 30 tests, `ui/Cargo.toml` with the new member and `Cargo.lock`. There are already real providers with tests for Steam, Xbox, Epic, GOG, Battle.net, Ubisoft and EA. `art.rs` reads local art and the Steam CDN. `procs.rs`, `sync.rs`, `model.rs`, `vdf.rs` and `settings.rs` are there | Commit it on a branch and push it before any cleanup, without the `build-*.log` files. The `NOTICE` crediting Playnite, promised by the study's Decision section, is missing | — | XS | Execute (urgent) |
| H20 | Library page in `cluehost-app` and "Publish to Clue" button | F1 | Not started | `cluehost-app/Cargo.toml` does not depend on `cluehost-library`. The `library.rs` on `master` is something else: the UI vocabulary from the mockups. There is no `apps.sync` wrapper in `ui/` | A page with background scanning and publishing through `apps.sync` (called from `cluehost-client`) | H19, H11 | L | Decision (D6: new page or part of Apps) |
| H21 | `cluehost-launch.exe` helper (launch and track the game process) | F1 | Not started | `ui/cluehost-launch/src` is empty, with no `Cargo.toml`. The tracking logic is already in `procs.rs` and `LaunchSpec` in `sync.rs` | Create the binary and add it to the workspace, to `install.sh` and to the installer | H19 | M | Execute |
| H22 | NVIDIA optimization and `cluehost-optimize.exe` helper | F2 | Not started (the files are skeletons) | `nvidia.rs` and `optimize.rs` only contain `//! (in progress)`. `ui/cluehost-optimize/src` is empty. The host in `ClueHost#2` already calls `revert-pending --all-users` at startup, but only if the exe exists (`control_host_backend.cpp:251-255`; if it is missing, it does nothing) | NVIDIA App MCP client, `pending.json` registry, backup and restore, the exe. The NVIDIA App has no published MCP contract | H19 | L | Decision (D7: whether to do it and with what consent) |
| H23 | `apps.sync` and the revert at startup, tested against the real library | F0 | Untested | `ClueHost#2` lists it under "Not tested": only its unit tests ran | End-to-end test once H20 and H22 exist | H20, H22 | S | Execute later |
| H24 | Metadata (SteamGridDB, watching for changes with `notify`), full library and DRS profiles | F4 to F6 | Not started | — | Everything. SteamGridDB needs an API key from the user | H20 | XL | Decision (D7) |

### 1.4 Xbox mode (study `docs/cluehost/xbox-mode-study.md`, in `ClueHost#2`)

The implementation is done and was tested with a real stream: enter, disconnect, resume and exit (§11.1). This is what is missing:

| # | What it is | Plan or stage | Status | Evidence | What exactly is missing | Depends on | Effort | Who |
|---|---|---|---|---|---|---|---|---|
| H25 | Pending live tests | §8.3 and §11.1 (T4 to T8) | Untested | §11.1 of the study. The `implementacion.md` note from the xbox-mode-study session says so too | Test with a controller (Guide, and exiting with the controller alone), the 10-minute idle cutoff, a real network drop, Win+L with the mode on, and the first-time confirmation dialog for a new user. Also that `exit` closes the Xbox app if it was not open before, and respects a mode that was already on (today there are only unit tests). T7 (calling it from SYSTEM) is optional | H11 | S–M | Permission (host and tablet) |
| H26 | Recovery when the host starts after a crash | §5.5 | Not started | §11: "There is no revert at host startup yet" | Marker file and `exit` at startup if the mode was left on | H11 | S | Execute |
| H27 | Details when restoring the windows | §11.1 | Minor defect | Steam ends up above the other windows, ClueHost loses focus and Riot Client ends up shifted 16 px | Restore the Z order and the focus, and look into the 16 px shift | H11 | S | Execute |
| H28 | Package `cluehost-xbox-mode.exe` | `ClueHost#2` | Not started | Only `install.sh` copies it. "The release installer does not package it yet" | Add it to the installer | H6 | (within H6) | Execute with H6 |

### 1.5 Streaming roadmap (`docs/clue/ROADMAP.md`) and open measurements

| # | What it is | Plan or stage | Status | Evidence | What exactly is missing | Depends on | Effort | Who |
|---|---|---|---|---|---|---|---|---|
| H29 | Align the host's phase with the tablet's vsync (the client reports the phase and the host aligns capture and encoding) | ROADMAP F3 and client spec §H6 | Not started: proposal | There is no `x-clue-*` code and nothing in the `0x7A00` range in `src/` | Protocol design with moonlight-common-c and Clue (C23) | C23 | L | Decision (D10) |
| H30 | Adaptive FEC with the `0x5502` reports plus LTR with ACK and reference invalidation | ROADMAP | Not started: proposal | Only the fixed FEC setting of 4 blocks exists (`41b3f6491`). Upstream already has RFI (`nvenc_base.cpp:373`) and FEC status parsing (`stream.cpp:1778`) | Design and measurement | — | L | Decision (D10) |
| H31 | Pacing based on the real link instead of a fixed 800 Mbps | ROADMAP | Not started | Upstream has `host_adaptive_pacing` as an option (`config.cpp:2261`), never measured by us | Measure the upstream option and decide whether it stays | — | S–M | Execute (measurement) |
| H32 | Pipelined slice sending. IddCx with frame push instead of DDA | ROADMAP | Not started: proposal | — | Study | — | L | Decision (D10) |
| H33 | Handle leak in libvirtualdisplay | ROADMAP | Not started | The submodule has no changes of ours | Reproduce and fix | — | M | Execute |
| H34 | Virtual display driver rendering in software (WARP) on this PC | Finding from the xbox-mode-study session | Open | The host log says "Restart the host PC to recover it". The notice exists (`clue_vdd_health`, `3198ce068`) | Reboot the PC and check that it goes back to the GPU. If it happens again, investigate | — | XS | Permission (reboot the PC) |
| H35 | Open measurements | `docs/clue/measurements/*` | Untested | f0-f1-f2: why Apollo stays at about 49 fps (probably WARP, unconfirmed) and the photon A/B under contention. F1: A/B of the input thread with the task pool busy. f3: save the RTT and the clock offset in `summary.txt` and measure real games with Reflex or with a limiter. peaks: whether the router honors DSCP, bursts, and background Wi-Fi traffic. stage1: the old build at about 19 fps with the display helper cold | Run those measurements and write up the results | Some with H34 | M | Permission (host and tablet) |
| H36 | Washed-out stream colors | `2026-12-03-washed-out-colors.md` | Cause unconfirmed | The SDR chain arrives exact end to end (±1 code). Range, the 601/709 matrix, HDR/PQ and ACM were ruled out. Two untested causes remain: the PC reference is enhanced (LG monitor with HDR on, Auto HDR or RTX HDR, NVIDIA digital vibrance), and the tablet is in `ColorMode::SRGB`. HDR costs no measurable latency | The two manual tests in the document: PC with HDR off and vibrance at 50 %, and tablet in vivid or native mode. It is a by-eye judgment, so Daniel has to do it | — | S | Decision (D11) and Permission |
| H37 | Full permissions on pairing | `ca3045e62` (in `master`) | Untested | `nvhttp.cpp:2974`: "Clue: full access, as on first pairing" | Pair a new client and re-pair an existing one, and check that it has every permission (for example, suspend) | — | XS | Permission (tablet) |
| H38 | Uncommitted "cluehost-steam" mockups | Desktop app redesign | Done in the code. The mockups were left loose | Worktree `optimistic-elbakyan-ae48d6`, untracked `mockups/cluehost-steam/`: `decision.md`, 4 HTML options, `research.md`, previews. The app on `master` already implements the chosen direction | Commit them in `docs/` as a record, or delete them with the worktree. **Done:** copied to `docs/cluehost/mockups/cluehost-steam/` | — | XS | Done (D12) |

---

## 2. Clue

### 2.1 PRs and work in progress

| # | What it is | Origin | Status | Evidence | What exactly is missing | Depends on | Effort | Who |
|---|---|---|---|---|---|---|---|---|
| C1 | [Clue#11](https://github.com/DanielD2G/Clue/pull/11): lock the client to landscape | Daniel's request | Untested: draft, green build, MERGEABLE | The PR body says "Not tested: inside a live stream" | With a stream running and auto-rotate off, set `user_rotation` to 0, 1, 2 and 3 and confirm that `dumpsys window` says ROTATION_90 or ROTATION_270. Also test the PIN dialog and the POCO Pad. Note: the `PROPERTY_COMPAT_ALLOW_RESTRICTED_RESIZABILITY` property stops working with targetSdk 37 | Host free | S | Permission (host and tablet) |
| C2 | Library bottom panel | `clue-library-detail` session | In progress | `origin/feat/library-detail-panel-6e91a5`: 2 commits (`40007015`, `c8302943`), no PR | That session is following it | — | — | In progress |
| C3 | [Clue#1](https://github.com/DanielD2G/Clue/pull/1): old autotuner | October 2026 | Superseded | 9 commits, CONFLICTING, 61 commits behind `main`, no checks. The tuner study says "do not merge it as is. Open a new one from `main` … When opening it, close the old one with a link" | **Closed on 2026-12-04.** The `clue/bitrate-tuner` branch is kept: the study reuses `BitrateSearch`, `TunerStore`, `TunerOffer`, the UI, the decoder counters and the tests | — | — | Closed |

### 2.2 Bitrate tuner (study `docs/clue/bitrate-tuner-study.md`, in ClueHost)

The study is on the local branch `feat/bitrate-tuner-study-1180c3` of the ClueHost repo, commit `0fe91e62c`, **not pushed and with no PR**. The study itself says "Nothing was implemented", and that was confirmed: `BitrateSearch`, `TunerStore`, `StepVerdict`, `x-clue-rate` and `NV_ENC_CAPS_SUPPORT_DYN_BITRATE_CHANGE` do not exist in `main` or in `master`.

| # | What it is | Plan or stage | Status | Evidence | What exactly is missing | Depends on | Effort | Who |
|---|---|---|---|---|---|---|---|---|
| C4 | Publish the study | — | Done locally, not published | Commit `0fe91e62c` is local only | Push the branch and open a docs PR | — | XS | Execute |
| C5 | Phase 0 (host): `set_bitrate` without forcing an IDR, DYN_BITRATE capability check, log of the frame type and the QP | Study, phase 0 | Not started | — | Everything | C4 | M | Execute |
| C6 | Phase 1, MVP: active test in a session through `/bitrate`, noise app on the host, new criteria, per-PC-and-network storage | Study, phase 1 | Not started | — | Everything, reusing parts of `Clue#1` | C5. Decision D8 on the network key | L | Decision (D8) |
| C7 | Phases 2 and 3: UDP probes with revalidation at launch, and an in-session control loop | Study, phases 2 and 3 | Not started | — | Everything | C6 | XL | Execute after C6 |
| C8 | Phases 4 and 5: `x-clue-rate` protocol, per-session FEC, and resolution, fps and codec recommendations based on VMAF | Study, phases 4 and 5 | Not started | — | Everything | C7, C23 | XL | Decision (D10) |

### 2.3 Client plans (`ClueClient/docs/superpowers/`, spec `2026-10-19-clue-client-design.md`)

Already done: H0 (identity, signing, defaults), H1 (traces, overlay, analyzer, baseline, clock synced with ClueHost), the H2 presenter (`ready-margin`, PR #5), H3 T1 to T3 and T5, H4 (AAudio), the console launcher, the DroidDeck look, 165 Hz, AV1 and 300 Mbps, and the launch modes. This is what is missing:

| # | What it is | Plan or stage | Status | Evidence | What exactly is missing | Depends on | Effort | Who |
|---|---|---|---|---|---|---|---|---|
| C9 | Quick Menu entries that only show "Coming soon" | Artemis port | Partial, **visible to the user** | `Game.java:3411-3441` has 7 `CLUE: TODO port from Artemis`: pan and zoom, rotate, floating button, on-screen special keys, full keyboard and touch sensitivity. They are wired to visible entries (`GameMenu.java:385, 404-405, 422-424, 436`). The whole Display tab is skeletons. A 4- or 5-finger tap calls the keyboard skeleton (`Game.java:2192, 2295`) | Port them or hide them until they exist | — | S (hide) / L (port) | Decision (D13) |
| C10 | Test the real PC sleep and wake cycle | PR #6 | Untested | `1982c6ee`. Sleep uses `GET` and `POST /power-actions/v1` (`NvHTTP.java:745-810`) from `AppView.java:787-960`. Wake uses Wake-on-LAN from the host picker (`AppView.java:766`). PR #6, "Not verified": "it would suspend the dev PC" | Suspend the PC from Clue, wake it with WoL and reconnect | H37 (suspend permission) | S | Permission (suspends the PC) |
| C11 | Launch modes when the host is asleep on a cold start | PR #7 and PR #8 | Untested | Both PRs mark it as not tested | Test that it goes back to the host picker | — | XS | Permission (tablet) |
| C12 | Measured async decode. ADPF / PerformanceHintManager. RFI on c2.qti | Spec §H2 | Partial | Async decode is off by default, "off until measured" (`PreferenceConfiguration.java:470,807`), and runs in Java, not with the native `AMediaCodec` the spec asked for. There is no `PerformanceHint` in the code. No document verifies RFI | A/B of async decode. Decide whether ADPF and native decode are worth it. Verify RFI | — | M | Execute (measurement) and then Decision |
| C13 | POCO Pad and image quality tests | PR #3, PR #5, measurements | Untested | Presenter on the POCO Pad and on the home Wi-Fi (`2026-11-13-presenter-keep-if-ready.md:54-55`). 165 Hz on the POCO Pad without the game category. 144 fps at 144 Hz (`165hz.md:55-56`). AV1 quality with real content (`av1-bitrate.md:30`). Trace overhead, target ≤1 % CPU (`baseline-clue-0.1.md:47-49`) | Run them and write up the results | POCO Pad available | M | Permission (devices) |
| C14 | H3: high-priority send thread (T4) and sending on the calling thread (T6) | H3 plan | Not started | It is not on the branch of the moonlight-common-c fork. The baseline says the gain (≤0.3 ms) cannot be validated | Implement it, or write down that it is discarded | — | S (discard) / M | Decision (D14) |
| C15 | H3: results document (T7) and T5 measurement | H3 plan | Partial | `2026-10-19-h3-input.md` does not exist. The 10 % loss result for T5 (redundancy) is only in the message of `21ebc909` | Write the document with what is already measured | — | S | Execute |
| C16 | Detect the controller link (USB, BT or 2.4 GHz), its report rate, and recommend | Spec §H3.4 | Not started | There is no code. The local branch `claude/adoring-hodgkin-931aa6` (not pushed) has the Bluetooth controller diagnosis (the G8+ is limited to 25 Hz by its BLE firmware) and tools in `ClueClient/tools/controller/` | **Discarded** (criterion: focus on Clue and ClueHost). The diagnosis is discarded | — | — | Discarded |
| C17 | H5: `recvmmsg`, socket buffers and a 2.4 GHz or low RSSI warning | Spec §H5 | Not started | There is no `recvmmsg` and no RSSI code | Everything | — | M | Execute |
| C18 | H4: document the "0 lost audio in 10 min" target. Lower-latency audio on the host | Spec §H4 and roadmap proposal | The client is done, the document is missing. The host has nothing | AAudio EXCLUSIVE is on by default (`clue_aaudio.c:280`). The roadmap rates the host's audio as "Acceptable" (WASAPI about 10 ms, Opus 5 ms) | 10-minute measurement. Decide whether to pursue lower latency on the host side | — | S / M | Execute (measurement) and Decision (D10) |
| C19 | DroidDeck: compare with `sweep.sh` with the overlay on and off. Long-press menus in games | DroidDeck spec and PR #6 | Untested | There is no document | Measure and verify | — | S | Permission (tablet) |
| C20 | queue→present: ideas that were not tested | `2026-12-02-tb323fu-queue-present.md:48-53` | Closed by Daniel | Untested: frame rate category, GameManager, fewer buffers in the BufferQueue | Nothing, unless it is reopened | — | — | Closed |

### 2.4 Branding, version and publishing

| # | What it is | Origin | Status | Evidence | What exactly is missing | Depends on | Effort | Who |
|---|---|---|---|---|---|---|---|---|
| C21 | Moonlight icons still in use | H0 T2 and logo change | Partial | `ClueClient/app/src/main/ic_launcher-web.png` is identical (blob `59244cec`) to upstream's `824c37f9`, from 2017. `res/mipmap-{h,m,xh,xxh,xxxh}dpi/ic_launcher.png` and `ic_launcher_foreground.png` are upstream's and are the icon on API 21 to 25. `drawable-xhdpi/atv_banner.png` is the Android TV banner (`AndroidManifest.xml:53`). `drawable/app_icon.png` seems unused | Generate the PNGs from `ic_clue_foreground.xml` and delete `app_icon.png` if nothing uses it | — | S | Execute |
| C22 | Texts that name "Moonlight" as the product | Branding | Partial | `res/values/strings.xml:29,32-34,70,180,185,243,285`. `values-es/strings.xml` has 11 lines, among them `:264` "Mostrar la política de privacidad de Moonlight" ("Show Moonlight's privacy policy"), which is no longer true because the link goes to Clue's policy. There are 25 more languages with 245 mentions, and the languages are selectable (`locales_config.xml`). The "About" (`preferences.xml:355`), the `schemas.moonlight-stream.com` namespace, the `com.limelight` packages and the comments linking upstream issues must stay | Fix English and Spanish. For the other languages, see D15 | D15 | S (en and es) | Execute (en and es), Decision (the rest) |
| C23 | `x-clue-*` protocol (SDP negotiation, vsync phase report, per-frame feedback) | Spec §H6 and §7 | Not started | There is no `x-clue` anywhere. `AGENTS.md` allows changing the protocol together with ClueHost | Joint design with H29 and C8 | — | L | Decision (D10) |
| C24 | Moonlight services the app still uses | Branding and external dependency | Not started | Network test against `android.conntest.moonlight-stream.org` (`utils/ServerHelper.java:27`, used from `PcView.java:959`). STUN at `stun.moonlight-stream.org` (`ComputerManagerService.java:381`). Link to the Artemis wiki (`preferences.xml:282`) | Replace them, remove them or accept the dependency | — | S | Decision (D16) |
| C25 | Fixed version 0.1.0 | H0 | Partial | `versionName "0.1.0"` and `versionCode = 1` (`build.gradle:32-33`) never changed. The "About" writes "Clue 0.1.0" by hand (`preferences.xml:355`) | Take the version from `BuildConfig` and bump it on every release | C26 | XS | Execute |
| C26 | First published release | CI | Not started | `.github/workflows/build-apk.yml` creates a Release when a `v*` tag is pushed, and the signing key secrets are loaded. There has never been a tag and `gh release list` is empty. The README (`:108`) and `setup.md:33` admit it | Decide when to publish and push the `v0.1.0` tag | C21, C22, C25 | XS | Decision (D2) |
| C27 | Device name the client sends when pairing | Spec §H0 | Moved to the host | `NvHTTP.java:831` still sends `devicename=roth`, the upstream value. The name is entered on the host when pairing (`docs/setup.md:52`) | Nothing, if that is enough | — | — | Close (D9) |

---

## 3. Next steps, in order

First what is at risk of being lost, then what unblocks other things and what is one step from done.

1. **H19: commit and push the `ui/cluehost-library` crate.** Today it exists only as uncommitted changes in a worktree. It is XS and avoids losing about 2,200 lines.
2. **C4: push the bitrate tuner study** (`feat/bitrate-tuner-study-1180c3`) and open a docs PR.
3. **H12 and H13: get the host CI green.** One is a line in a Python test and the other is a component test. It makes it possible to see any PR clearly.
4. **H11: merge `ClueHost#2`.** The client already shows the modes (`Clue#8`). It unblocks H1, H20, H25, H26 and H27, and brings `AGENTS.md` and `docs/cluehost/` to `master`.
5. **H4 and then H3: app autostart and merge of `ClueHost#5`.** Without autostart, turning off the host's tray leaves the PC with no icon and no PIN notice after a reboot.
6. **H16 and H9: stop announcing Vibepollo updates** and change the "Web UI" texts. They are small and they reach the user.
7. **C1: test `Clue#11` inside a stream** and merge it.
8. **C21, C22 (en and es) and C25: finish the client branding.** Then C26: Clue's first release, `v0.1.0`.
9. **H17: reinstall the host from `master`** once #2 and #5 are in (with permission). Along with that, **H34: reboot the PC** to get out of WARP.
10. **H36, H37, C10 and C11: short manual tests with Daniel** (colors, permissions on pairing, sleep and wake, cold start).
11. **C15: write the H3 results document** with what is already measured.
12. **H1, H2 and H8: stages 5 and 6 of the native UI**, after D3.
13. **H6 and H7: release pipeline and installer**, after D1 and D2. Includes H28.
14. **C5 and C6: phases 0 and 1 of the bitrate tuner**, after D8. `Clue#1` is already closed.
15. **H20 and H21: Library page and launch helper**, after D6.
16. The rest: H5, H18, H25 to H27, H31, H33, H35, C12 to C19, and the roadmap proposals once they are decided.

## 4. Decisions only Daniel can make

> At the close of 2026-12-04 all of them are decided except D8, D10, D11 and D14. The answer to each one is in "Status at the close of 2026-12-04", at the start of the document.

- **D1.** How is the host installer signed: own certificate, SignPath, or unsigned for now?
- **D2.** Does the host install its own drivers (virtual display, controller) or keep depending on an installed Apollo? And when does each project's first release come out (ClueHost and Clue `v0.1.0`)?
- **D3.** When deleting `confighttp`: is the host's Steam and Playnite import lost right away, or do we wait for the Rust library to replace it?
- **D4.** Do we delete the upstream workflows (Pages, daily-prerelease, issue bots) or enable Pages for something?
- **D5.** Who announces updates: the host, the app or both?
- **D6.** Does the game library go on a new page or as part of Apps?
- **D7.** Is per-game NVIDIA optimization done, and with what consent? Is SteamGridDB used with an API key of yours?
- **D8.** Tuner: what identifies "this network" if the location permission is not requested? (`Clue#1` is already closed.)
- **D9.** Do we consider the `host.status_changed` event (H10) and the device name in the client (C27) closed?
- **D10.** Which of these roadmap proposals are taken on, and in what order: vsync alignment, LTR with adaptive FEC, slice sending or IddCx, the `x-clue-*` protocol, and lower-latency audio on the host?
- **D11.** Colors: do we do the two by-eye tests together? Do we recommend the tablet's vivid mode or HDR in the guide?
- **D12.** The `cluehost-steam` mockups: are they kept in `docs/` or deleted?
- **D13.** The "Coming soon" entries in the Quick Menu: are they ported from Artemis or hidden?
- **D14.** H3: is the high-priority send thread discarded? (Controller link detection was discarded.)
- **D15.** The 25 languages that name Moonlight: are they translated, fixed by hand, or do we keep only English and Spanish?
- **D16.** Do we keep using Moonlight's network test and STUN or replace them?
- **Pending approvals:** merge of `ClueHost#2`, reinstalling the host, rebooting the PC, suspending the PC and using the tablet for the tests (H17, H25, H34 to H37, C1, C10, C11, C13, C19).

## 5. What can be deleted

Checked with `git cherry` against `origin/master` and `origin/main`: "0 unique" means all its commits are already in the main branch, or have their equivalent there.

**ClueHost**

| What | Contents | What is lost |
|---|---|---|
| Worktrees and branches `clue/windows-only` (`agent-a3dbc366…`), `feat/confident-lederberg-41a706`, `feat/elastic-ardinghelli-10d2a0` and `feat/clue-branding-readme-7269a2` | 0 unique, no loose changes | Nothing |
| Worktree `determined-cannon-12e9db` (branch `feat/optimistic-elbakyan-ae48d6`) | 1 commit, equivalent to `ca3045e62` in `master` | Nothing |
| Worktree and branch `feat/stream-colors-95d090` | 2 docs commits, already in `master` (`0521d0231`, `e72e3ca90`) | Nothing |
| Worktree `optimistic-elbakyan-ae48d6` (branch `release/2026-12-04`, already merged as `ClueHost#1`) | Untracked: `mockups/cluehost-steam/`, plus a `third-party/build-deps` submodule pointer | Nothing: the mockups are already copied to `docs/cluehost/mockups/` |
| Worktree `xbox-mode-study-129542` (local branch `feat/xbox-mode-study-129542`) | Same commit as the head of `ClueHost#2` (`e1763580a`). The loose changes are only line endings in `tokens.ts` and `tokens.css`, plus the submodule | Nothing, once #2 is merged. Before the merge, nothing that is not on `origin` |
| Worktree `wonderful-napier-76784f` | Local branch 11 commits behind its `origin`. The loose changes are only line endings | Nothing (everything is on `origin/feat/wonderful-napier-76784f`) |
| Worktree `playnite-study-4bd7e7` | Its 6 commits are in #2, **but it has the uncommitted crate** | **The library crate, if H19 is not done first** |
| Worktree `bitrate-tuner-study-1180c3` | 1 unpushed commit | **The tuner study, if C4 is not done first** |
| Remote branches `feat/single-tray-icon-7d9fc3` and `feat/clue-branding-readme-7269a2` | The first is `ClueHost#5`, open. The second is merged | Nothing for the second. The first is deleted after the merge |
| Remote branches inherited from upstream: `archive/*`, `codex/*`, `copilot/*`, `fix/*`, `release/2.*`, `signpath-*`, `arch-repo`, `canary`, `validation/*`, `vibe-test`, `wgc/simplified` and `merge/vibe-vibe` | Vibepollo history | Nothing of ours. Best decided together with D4 |
| Main checkout `C:\Users\Daniel\Documents\ClueHost` on `master` | It is upstream's `master`: 347 commits behind `origin/master` and 0 ahead | Nothing. Best brought up to date with `git pull` |

**Clue**

| What | Contents | What is lost |
|---|---|---|
| [Clue#1](https://github.com/DanielD2G/Clue/pull/1) and the `clue/bitrate-tuner` branch | Old autotuner, in conflict | The PR is already closed (2026-12-04). The branch is kept, because the study reuses parts of it |
| Worktree `agent-adf0e03c96114a904` | The first 8 of the 9 commits of `clue/bitrate-tuner` | Nothing |
| Worktrees `agent-a34add9a…`, `agent-a5ba1b92…`, `agent-ac4907f6…`, `bold-ptolemy-ba3ee7`, `capture-timing`, `clue-165hz-3b1658` (`ci/apk-builds`), `friendly-bell-3c98ad` (`measure/tb323fu-queue-present`), `launcher-ui`, `droiddeck-look-985b4d`, `launch-modes`, `xbox-mode` and `clue-readme-docs-30ad32` | 0 unique, no loose changes | Nothing |
| Worktree `clue-pc-env` (`tools/clue-pc-env`) | 1 commit, equivalent already in `main` | Nothing |
| Worktree `adoring-hodgkin-931aa6` (`claude/adoring-hodgkin-931aa6`) | 1 unpushed commit: BT controller diagnosis, 11 files, 655 lines (`measurements/2026-10-19-mandos-bluetooth.md` and `tools/controller/*`) | Nothing worth keeping: Daniel asked to discard it. It is still waiting to be deleted, because the environment's permissions blocked the deletion |
| Merged remote branches: `ci/apk-builds`, `clue/bitrate-300-av1`, `clue/h0-h1`, `clue/launcher-ui`, `feat/clue-165hz-3b1658`, `feat/clue-readme-docs-30ad32`, `feat/droiddeck-look-985b4d`, `feat/launch-modes`, `fix/shortest-path-host-address` and `docs/credit-droiddeck` | Already in `main` | Nothing |
| Main checkout `C:\Users\Daniel\Documents\Clue` on `main` | 47 commits behind `origin/main`. The `moonlight-common-c` submodule is modified | Check the submodule before running `git pull` |

---

## Summary

- **Pending:** 65 rows. That is 38 for ClueHost (H1 to H38) and 27 for Clue (C1 to C27). Two are in progress in other sessions (H3 with `ClueHost#5`, and C2) and two are closed or nearly so (C20 and C27).
- **The five most important:**
  1. H19: the library crate is uncommitted and can be lost.
  2. H11: `ClueHost#2` is still open, even though the client side is already merged.
  3. H12 and H13: the host CI is red.
  4. H1 to H6: stage 5 of the native UI, with autostart, installer and release, was not done. It is what the tray removal left out.
  5. C9 and C21 to C26: the client shows "Coming soon" features, keeps Moonlight icons and texts, and has never had a release.
- **Can be sent for execution without asking anything:** 26 (H4, H5, H9, H12, H13, H16, H18, H19, H21, H23, H26, H27, H31, H33, C4, C5, C12 for its measurement part, C15, C17, C21, C22 in English and Spanish, C25, plus H7, H8, H28 and C7 once their dependencies are met). Another 11 rows (H17, H25, H34 to H37, C1, C10, C11, C13 and C19) only need a one-off permission to use the host, the tablet or the PC, and the rest wait on one of the 16 decisions.
