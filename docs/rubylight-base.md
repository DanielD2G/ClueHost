# The rubylight-base branch

**Started:** 2026-12-11. **Status:** Rubylight imported; launch modes and further ports in progress (section 6 has the status of each item).

**Why.** The owner decided that Rubylight is the primary host for Clue's next versions. Rubylight is a Rust rewrite of the same lineage as ClueHost (Sunshine → Apollo → Vibepollo → "Butterpollo"), by Ramazan Kara, and the Rubylight/Nightjar study (`docs/clue/rubylight-nightjar-study.md` on `master`) found it ahead of ClueHost's C++ host in several places (phase lock, link-rate control, adaptive FEC, frame-push capture). This branch starts from Rubylight's code and carries ClueHost's own improvements on top, the way Clue's `nightjar-base` branch starts from Nightjar (`docs/nightjar-base.md` in the Clue repository).

**Paths.** `RL/` = `rubylight/` on this branch (Rubylight's tree). `CH/` = the repository root on `master` (ClueHost's C++ host, `origin/master` at `c1b7d1a05` when this was written).

---

## 1. What the base is

| | |
|---|---|
| Upstream | [`RamazanKara/Rubylight`](https://github.com/RamazanKara/Rubylight) |
| Release | **Rubylight 7.8.5**, tag `v7.8.5`, commit **`026c955357c3b920b8f190b841eea8f32813fa2e`** (2026-12-10), the newest GitHub release on 2026-12-11 ("Latest"; the newer `v7.8.6-rc.*` tags are pre-releases) |
| Licence | GPL-3.0 (`RL/LICENSE`, checked on GitHub as `gpl-3.0`); Rubylight is by Ramazan Kara and contributors (`RL/CONTRIBUTORS.md`) |
| How it was imported | `git subtree add --prefix=rubylight` of that commit, **with full history**, on a branch cut from `master` after removing the C++ host (section 2) |
| Remote | `rubylight-upstream` → `https://github.com/RamazanKara/Rubylight.git` (local remote; it fetches only `main`, tags are not fetched by default) |

**Why the whole repository and not only the host.** Rubylight is a monorepo: the host (`RL/rust/`), its tests (`RL/tests/`), tools, docs, a site, and its Android client Nightjar (`RL/client/`). Taking only the host is not possible without rewriting history, and would not build anyway:
- **The host builds Nightjar's protocol crates.** `RL/Cargo.toml` patches `rusty_enet` to `client/protocol/vendor/rusty_enet`, and the host depends on the shared protocol crates in `RL/client/protocol` by path (`core`, `wire`, `native-api`, `traverse`, `client`, `policy`; upstream's own CI path filter lists them). Dropping `client/` breaks the build.
- **`git subtree` takes whole commits.** Importing a subfolder means `git subtree split` (or `filter-repo`) over upstream's history, which gives commits that match nothing upstream publishes and has to be redone over the whole history for each release. With the whole tree, a release merges with one command (section 4).
- **Deleting folders we don't build costs conflicts.** Upstream changes `client/`, `site/` and `docs/` every day; each change to a file deleted here would be a modify/delete conflict at every merge. The unused parts cost disk, not build time: the host build reads only the workspace in `RL/Cargo.toml`, which excludes `client`.

**Why under `rubylight/` and not at the root.**
- Upstream's `.github/` lands in `RL/.github/`, where GitHub does not run it, so none of upstream's release, signing, Pages, Play Store or mirror workflows can run in this repository (some need secrets and would publish to upstream's channels).
- Upstream's root files (`README.md`, `AGENTS.md`, `NOTICE`, `.gitignore`, `.gitattributes`) do not collide with ClueHost's, so they never conflict.
- Everything ClueHost owns is outside `rubylight/` or in new files inside it, which makes the boundary visible in every diff.
- Rubylight's scripts find their root from their own location (`RL/rust/build.ps1` resolves `$PSScriptRoot\..`), so they work unchanged under a prefix.

**Why full history.** Rubylight releases several times a day. With its history here, a new release merges as an ordinary three-way merge against the last imported release. The cost: about **785 MiB** of objects added to this repository (its packs went from about 145 MiB to 928 MiB; 20,681 upstream commits), a one-time download for a full clone. CI uses a shallow checkout and is not affected. If that cost turns out to matter, the branch can be re-made as a squashed import (`git subtree add --squash`), giving up easy merges.

**Submodules.** Rubylight has three: `third-party/nanors`, `third-party/moonlight-common-c` and Nightjar's `client/protocol/vendor/sdl3-src/SDL`. Git reads only the root `.gitmodules`, so they are mapped there under `rubylight/`. The host build does not need them: `RL/rust/build.ps1` never initialises them, the host's Reed-Solomon code is a Rust port that names nanors only in comments, and only a hand-run reference tool (`RL/rust/tests/build-fec-reference.ps1`) uses nanors. Upstream's CI does not check them out either, and neither does this branch's.

---

## 2. What was removed from `master`'s tree

The C++ host and everything that only served it, because Rubylight's code replaces it:

| Removed | Replaced by |
|---|---|
| `src/`, `cmake/`, `CMakeLists.txt`, `tests/`, `third-party/` (23 submodules), `src_assets/` (web UI and assets), `packaging/`, `plugins/`, `scripts/`, `tools/` (C++ helpers and `tools/clue/install.sh`, `setup-admin.ps1`, `switch.ps1`, `gen_settings_schema.py`, `new-signing-cert.ps1`), `behaviors/`, `VERSION.txt`, `sunshine_state.json`, icons at the root | Rubylight's host, service, setup, web console, drivers and tools under `RL/rust/` |
| `ui/cluehost-app`, `ui/cluehost-client`, `ui/cluehost-proto`, `ui/cluehost-setup` (the native desktop app, its control-pipe CLI and protocol, and the installer) | Rubylight's tray, web console and setup (`RL/rust/setup`); they talk to the C++ host's `\\.\pipe\ClueHost.Control`, which Rubylight does not serve. Inventory items 4 and 5 |
| Upstream docs in `docs/` (Sunshine/Vibepollo configuration, API, building, troubleshooting) | `RL/docs/` |
| `.github/workflows` (`ci.yml`, `ci-windows.yml`, `release.yml`), `.github/actions`, `.github/scripts`, `.signpath/` | `.github/workflows/rubylight-base.yml` (build only; release work is inventory item 7) |
| `.clang-format`, `.flake8`, `.rgignore`, `.vscode/`, `.workflow/`, `pyproject.toml`, `mockups/` | — |

**Dropped on this branch, not ported:** ClueHost's **native desktop app** (`ui/cluehost-app`, with `cluehostctl` and the control pipe) and the **installer `ClueHostSetup`** (`ui/cluehost-setup`). A build of this branch has neither: Rubylight's web console and tray take the app's place, and Rubylight's setup is the installer. Both stay on `master`. Section 6, items 5 and 6, say why.

**Kept** at the root: `AGENTS.md` and `CLAUDE.md` (rewritten for this branch), `LICENSE`, `NOTICE` (rewritten: credits Rubylight), `README.md` (rewritten), `docs/clue/` and `docs/cluehost/` (ClueHost's studies and measurements, written against the C++ host), `docs/readme/` (logos), `ui/cluehost-xbox-mode` (the Xbox mode helper, used by the launch modes), `tools/clue/photon` (native measurement tools, independent of the host) and `.github/CODEOWNERS` and the pull request template.

All of it stays on `master` to port from.

---

## 3. Build

The host builds with Rubylight's own script, unchanged: `RL/rust/build.ps1`. It runs in three stages that CI runs as parallel jobs: **Test** (`cargo nextest` over the host workspace, the service and the FFmpeg tests), **Lint** (`cargo fmt --check` and `cargo clippy -D warnings`) and **Build** (the release build of `butterpollo`, `butterpollo-start`, `butterpollo-setup`, the Vulkan layer and the probes; with `-Package`, the package with the service, the web console and Rubylight's own unsigned drivers).

**What it needs.**
- **Rust 1.98.1 for `x86_64-pc-windows-gnu`** (the host is a GNU build, linked with lld), with rustfmt and clippy. `build.ps1` calls it by name (`+1.98.1-x86_64-pc-windows-gnu`), the channel `RL/rust-toolchain.toml` pins. The drivers also need the MSVC target and the `1.98.1-x86_64-pc-windows-msvc` toolchain.
- **MSYS2 UCRT64** with `gcc`, `clang`, `lld`, `cmake`, `ninja`, `vulkan-headers`, `opus`, `nasm` and `make`.
- **Visual Studio 2022** with the C++ tools; `build.ps1` runs inside a VS developer shell (`Enter-VsDevShell -arch=x64`).
- **Node.js 22 and npm** for the web console (`RL/rust/web`, Vite 7), only for `-Package`.
- **The Windows Driver Kit 10.0.26100** (IddCx stub, `VhfUm.lib`, `stampinf`, `Inf2Cat`) for the drivers, only for `-Package`.
- `cargo-nextest` for the Test stage (without it, `build.ps1` falls back to `cargo test`).

**What `-FetchDependencies` downloads and builds** (into `%LOCALAPPDATA%\ButterpolloRust\sdk`): the PyroWave SDK at a pinned commit (`RL/rust/tools/build_pyrowave.sh`, with upstream's patches from `RL/rust/codec-patches/pyrowave`), FFmpeg 8.1.3's source release from ffmpeg.org, checked by SHA-256 and built with only the AC3/E-AC3 codecs (LGPL), and, for `-Package`, Vibepollo 2.0.0's setup from its GitHub release, checked by SHA-256, from which it takes only `nefconc.exe` and the Playnite plugin. Cargo takes its crates from crates.io (`--locked`). The package step also asks GitHub for upstream's previous release to reuse its signed service executable (`RL/rust/release/previous_service.py`); on this branch that script has no release source, so the package ships the service it builds.

**Command** (from a VS 2022 developer PowerShell, at the repository root):

```powershell
rubylight\rust\build.ps1 -MsysRoot C:\msys64 -FetchDependencies -Stage Build
# -Stage Test, -Stage Lint, or -Stage Build -Package for the full package
```

The package lands in `%LOCALAPPDATA%\ButterpolloRust\target\butterpollo-rust-release\` (or under `-TargetDirectory`).

**CI.** `.github/workflows/rubylight-base.yml` runs on every push to `rubylight-base`, on pull requests against it and on manual runs, except for a change to nothing but `docs/` or the Markdown files at the top of the repository. It has four jobs on `windows-2022`: `test`, `lint` (also the web console's `npm run check` and its node tests), `build` (Build stage with `-Package`; the package is uploaded as the artifact `cluehost-rubylight-base-windows-x64`, unsigned) and `xbox-mode-helper` (tests, clippy and release build of ClueHost's `ui/` workspace: `cluehost-xbox-mode` and `cluehostctl`, uploaded as artifacts of those names). It mirrors upstream's `RL/.github/workflows/rust-windows.yml` (same toolchain setup, MSYS2 packages, caches and `build.ps1` calls) without its release, signing and publishing steps. Only pushes to `rubylight-base` save caches.

**On the owner's PC (2026-12-11).** Present: Visual Studio 2022 Build Tools (MSVC 14.44), Windows SDK 10.0.26100, Rust 1.98.1 and 1.100.1 for MSVC, MSYS2 UCRT64 with `gcc`, `cmake`, `ninja`, `make`, `opus`, `python`, `node` 26 and `npm`. **Missing** for a local build: the Rust **1.98.1 GNU toolchain** (with rustfmt and clippy), the MSYS2 packages **`clang`, `lld`, `nasm` and `vulkan-headers`**, and for `-Package` the **WDK 10.0.26100**; `cargo-nextest` is optional. A local build would also download the sources listed above. None of it was installed: the branch is built in CI. The Xbox mode helper builds locally (Rust 1.100.1 MSVC, under `vcvars64.bat`): 20 tests pass and clippy is clean.

---

## 4. Pulling a later Rubylight release

```bash
git remote add rubylight-upstream https://github.com/RamazanKara/Rubylight.git   # once per clone
git config remote.rubylight-upstream.tagOpt --no-tags
git subtree pull --prefix=rubylight rubylight-upstream v7.8.6 -m "Merge Rubylight 7.8.6"   # any newer release tag
```

`git subtree pull` fetches the tag's commit and merges it into `rubylight/`. Then:
1. Expect conflicts only in the upstream files ClueHost changes (section 5). Keep upstream's version and re-apply ClueHost's lines.
2. Check `rubylight/rust-toolchain.toml` and `rubylight/.github/workflows/rust-windows.yml` for a new toolchain channel, new MSYS2 packages or new build steps, and mirror them in `.github/workflows/rubylight-base.yml`.
3. Check `rubylight/.gitmodules` for new submodules and map them in the root `.gitmodules`.
4. Update section 1 of this file (release, commit, date).
5. Push to a branch and open a pull request against `rubylight-base`: CI builds and tests it.

Only tags with a GitHub release that is not a pre-release should be merged (`gh release list -R RamazanKara/Rubylight`). Release tags can be listed without fetching them: `git ls-remote --tags rubylight-upstream 'v*'`.

---

## 5. Upstream files ClueHost changes

Every edit to a file under `rubylight/` that upstream also has. ClueHost's new files under `rubylight/` are listed with the port that added them (section 6).

| Upstream file | What ClueHost changes | Port | Date |
|---|---|---|---|
| `RL/rust/release/previous_service.py, release/test_release.py` | No default release source, so a package ships the service it builds and never stock Rubylight's; the release test passes a repository | CI | 2026-12-11 |
| `RL/rust/host/stream/src/lib.rs` | Declares the new module `cluehost_updates` | Updater source (item 7) | 2026-12-11 |
| `RL/rust/host/stream/src/maintenance.rs` | The release check returns no releases, without contacting GitHub, while `cluehost_updates::release_repository` has no repository (today) | Updater source | 2026-12-11 |

New files: `RL/rust/host/stream/src/cluehost_updates.rs` (updater source, 2026-12-11).
| `RL/rust/host/stream/src/lib.rs` | Declares the new module `launch_modes` | Launch modes (items 1, 2) | 2026-12-11 |
| `RL/rust/host/stream/src/state/auth.rs` | `save_apps` leaves the launch modes out of `apps.json`; `assign_apps` takes a `Vec` (was a slice), withdraws the modes before `catalog::assign` and publishes them after it | Launch modes | 2026-12-11 |
| `RL/rust/host/stream/src/state/lifecycle.rs` | The same withdraw and publish around the startup `catalog::assign`; runs the Xbox mode helper's `recover` after the privacy curtain's recovery | Launch modes | 2026-12-11 |
| `RL/rust/host/stream/src/nvhttp/launch_steps.rs` | `build_launch` lets a launch mode set `hostDisplay` in the launch options | Launch modes | 2026-12-11 |
| `RL/rust/host/stream/src/steam/tests.rs` | One test counts the saved apps without the launch modes, which live only in memory | Launch modes | 2026-12-11 |
| `RL/rust/host/stream/src/steamgriddb.rs` | `wanted` asks SteamGridDB for no cover for a launch mode | Launch modes | 2026-12-11 |
| `RL/rust/host/stream/src/maintenance/support_bundle.rs` | The support bundle does not redact the launch modes' names as game titles | Launch modes | 2026-12-11 |
| `RL/rust/host/stream/src/steamgriddb/tests.rs` | A library holding the four launch modes, even without covers, makes no SteamGridDB request | Launch modes | 2026-12-11 |
| `RL/rust/host/web/src/web/apps.rs` | The console refuses to change or delete a launch mode, which `apps.json` does not hold | Launch modes | 2026-12-11 |

New files: `RL/rust/host/stream/src/launch_modes.rs`; the covers `RL/rust/assets/package/cluehost-second-screen.png`, `cluehost-mirror.png` and `cluehost-xbox-mode.png`, in the style of Rubylight's `desktop.png` (launch modes, 2026-12-11).

---

## 6. Porting inventory

Every ClueHost improvement on `master` (its PRs #1–#29, `release_notes/0.1.0.md`, `docs/clue/`, `docs/cluehost/`), compared with Rubylight 7.8.5. Read on 2026-12-11 in `CH/` (`origin/master` `c1b7d1a05`) and `RL/` (paths below are under `RL/rust/` unless they start with `RL/`).

**Verdict**: **in Rubylight** (it already does this, or something better: nothing to port), **port** (worth porting), **no** (not worth porting), **measure first** (a streaming change that `master`'s rule says needs a measurement on this base before it lands). **Status** is where the port stands on this branch.

### 6.1 Inventory

| # | ClueHost improvement (`master`) | Rubylight 7.8.5 | Verdict | Why | Status |
|---|---|---|---|---|---|
| 1 | **Launch modes** Desktop, Second screen, Mirror, published as built-in apps with fixed IDs, which Clue shows apart from the apps (`CH/src/launch_modes.h`, `CH/src/process.cpp`) | **Partial.** A client can choose the PC's displays per launch (`hostDisplay`: `physical` or a layout; `core/media-policy/src/display_policy/arrangement.rs:258`, `host/stream/src/display_session/policy.rs:488`), and an app can carry `virtual-display-layout` / `virtual-display-mode`. No built-in entries: on this PC the four modes are hand-added to `apps.json` with the reserved UUIDs Clue PR #33 recognises | **port** | Clue's Library is built on them, and today they exist only as a hand edit. A new module adds them with the reserved UUIDs and ClueHost's fixed IDs, and makes the mode decide the PC's displays | PR open (section 6.2) |
| 2 | **Xbox mode**: Desktop's screen with Windows in its Xbox mode (full screen experience), `cluehost-xbox-mode.exe` `enter`/`exit` as the user, `recover` at host start, offered only when Windows supports it (`CH/ui/cluehost-xbox-mode`, `CH/src/platform/windows/xbox_mode.cpp`) | **Missing.** Nothing about the full screen experience in `RL/` | **port** | Only ClueHost has it; Clue already shows the tile. The helper is kept on this branch unchanged | PR open, with item 1 |
| 3 | Apps from the list always replace the monitor (`exclusive`), whatever the client asks (`CH/src/process.cpp`) | **Different, richer.** Layout precedence: the client's `hostDisplay`, then the device's own layout, then the app's, then the host's (default `exclusive`) (`display_session/policy.rs:313`) | **no** | Rubylight's per-device and per-app layouts are a superset; Clue sends no `hostDisplay` for apps, so apps follow the host's default, `exclusive` | — |
| 4 | **End an abandoned session**: a game left with no stream for 10 minutes is closed and the monitor comes back (`CH/src/clue_idle_session.h`, `dd_paused_virtual_display_timeout_secs` = 600) | **Partial, on purpose.** After the disconnect grace the host does "End session": the display is released, the game keeps running (`state/lifecycle.rs:333`, `RL/docs/configuration.md`, "Session actions") | **no** for the general rule; **port** the narrow case of item 2 | Keeping the game is Rubylight's documented design and Quick Suspend builds on it. But Xbox mode must not outlive its session: when an Xbox mode session ends (End session or grace expiry), run `exit` too | To do after item 1 |
| 5 | **Native desktop app** (Rust/GPUI): pairing PIN, apps, settings, logs, maintenance, tray, over `\\.\pipe\ClueHost.Control`; `cluehostctl pin` (`CH/ui/cluehost-app`, `cluehost-client`, `cluehost-proto`) | **Partial.** A web console (pairing, apps, settings, logs), a tray, an opt-in full-screen PIN prompt on the PC (`pairing_pin_popup`), approval of a new device from a paired one (`host/stream/src/pairing_approvals.rs`), QR pairing with Nightjar | **no** | The app is written against the C++ host's pipe protocol; porting it means re-implementing that protocol on Rubylight, for features its console and pairing already cover. Revisit if the owner wants a native app over Rubylight's native API | Removed from this branch (on `master`) |
| 6 | **Installer** `ClueHostSetup` in Clue's look: service, app, drivers, firewall (Private), keep settings on uninstall, beside Vibepollo (`CH/ui/cluehost-setup`) | **In Rubylight, larger.** `setup/`: install, update, repair, uninstall, driver install and clean-up, migration from Vibepollo/Apollo/Sunshine, `--side-by-side` with its own service and ports | **no** (the installer itself); see item 8 | Rubylight's setup does more and is maintained upstream; ClueHost's naming goes into it instead (item 8) | Removed from this branch (on `master`) |
| 7 | **Updater** reads `DanielD2G/ClueHost` releases (`ClueHostSetup-<version>.exe`) | **In Rubylight, hard-wired to upstream.** `host/stream/src/updater/release.rs:10` checks `RamazanKara/Rubylight` for `rubylight-setup-<version>.exe`; `updates` defaults to `tell_me` | **port** | As imported, a build of this branch would offer upstream Rubylight's installer, which would replace ClueHost with stock Rubylight. Small: point it at this repository (or default it off until there are releases) | PR open: the check is off and contacts nobody until ClueHost publishes its own releases; then `cluehost_updates::release_repository` names the repository and the updater reads it (items 8, 9) |
| 8 | **ClueHost naming and coexistence**: product name, `ClueHostService`, `C:\ClueHost`, own port (57989), firewall rule, registry and task names, mDNS name, icons (PRs #3, #5) | **Not applicable as is.** Rubylight names itself Rubylight (internal names Butterpollo/ApolloService, by upstream's rule), in about 40 files (`core/session/src/paths.rs`, `host_service.rs`, `setup/src/install.rs`, `detect.rs`, tray, updater). Two Rubylight-family hosts cannot be installed side by side: same service record, profile folder, process list and driver identities | **port**, after a decision | Needs the owner's call first: does ClueHost-on-Rubylight **replace** the installed Rubylight (then only user-facing names and the updater change, few files) or **install beside it** (then service, folders, registry, ports, process list and driver identities all change: many upstream files, a cost at every merge) | Waiting for a decision |
| 9 | **Release pipeline**: own versioning, CI-built installer, draft releases, optional SignPath (PR #11) | **In Rubylight, more complete.** `RL/.github/workflows/rust-windows.yml`: tag checks, SignPath and Certum signing, SHA256SUMS, release notes from fragments; it also auto-publishes a pre-release on every green push to `main` | **port** (adapted), after item 8 | ClueHost needs its own releases; the upstream workflow is the base, minus the auto-publish, publishing drafts only, signing only when this repository's own SignPath settings exist. No secret is read or added by this work | Later |
| 10 | **Virtual display driver** handling: Vibepollo's IddCx driver (`Root\SunshineVirtualDisplay`), its Vulkan HDR layer, the repair script (`CH/packaging/windows/virtual_display_driver`) | **In Rubylight, its own driver** (`drivers/rubylight-vdisplay`, `Root\RubylightVDisplay`), which the host talks to exclusively. Its setup removes `Root\SunshineVirtualDisplay` on every install or update (`setup/src/libvirtualdisplay.rs`, `install/drivers.rs`), which deleted `master`'s driver on this PC on 2026-12-10 | **no** on this branch; the conflict belongs to `master` and item 8 | On this branch the host uses Rubylight's driver, so there is nothing to fight over with an installed Rubylight. A ClueHost-on-Rubylight installed **beside** Rubylight would share that driver: the setup must then not remove or downgrade a driver it did not install (item 8). For `master`, the fix is its own driver identity (`cluehost-vdisplay-after-rubylight.md` in the notes) | — |
| 11 | **Virtual gamepad** (VHF) signed with ClueHost's own certificate, keyboard and mouse through it (PRs #6, #15, #16) | **In Rubylight, broader**: `drivers/rubylight-vgamepad` (Xbox, DS4, DualSense, Switch Pro, Steam Controller, VHF keyboard/mouse/touchpad) plus ViGEm | **no** | Rubylight's covers more controllers; its catalog is signed on the user's PC or by SignPath in a release | — |
| 12 | **Software-rendering check**: warns when the virtual display driver falls back to WARP (`CH/src/platform/windows/clue_vdd_health.cpp`) | **Partial.** Its driver pins its render GPU (`drivers/rubylight-vdisplay/driver/src/adapter.rs:132`) and capture skips the Basic Render adapter; no warning to the client | **no** for now | The fallback came from a handle leak in Vibepollo's driver, which this base does not use. Re-check if a stream on this base shows the symptom (capture stuck near 50 fps, `WUDFHost` at 100 %) | — |
| 13 | **NVENC minimum QP on by default** (HEVC 23): the frame after a still scene went from 2.5 MB to 710 kB and queue→present p99 from ~120 ms to ~23 ms on the tablet (`docs/clue/measurements/2026-12-02-peaks.md`) | **Removed on purpose.** The switch and then the per-codec minimum QPs were retired (`core/config/src/config/retired_gen.rs:107,138`); the encoder path still supports one (`windows/graphics/src/nvenc/rate_control.rs:156`), nothing sets it | **measure first** | A real gain on `master`, but Rubylight has its own rate control and link-rate controller and retired the setting deliberately. Port only if the same scene shows the burst stall on this base | Needs a stream test |
| 14 | **Dedicated high-priority input thread** (`CH/src/input.cpp`) | **Partial.** Input runs on the control thread, raised to MMCSS "Games" (`host/stream/src/stream/control/event_loop.rs:349`), and analog input can arrive over direct UDP | **no** | `master` measured no idle gain from its own thread; Rubylight's path is already prioritised | — |
| 15 | **FEC kept on large frames** (lower percentage to fit 4 blocks) | **In Rubylight, better**: same rule plus loss-driven FEC and GF(2^16) blocks (`core/media-policy/src/packet.rs:209`) | **no** | Already there | — |
| 16 | **HDR10 end to end and the Vulkan HDR layer for 64- and 32-bit games** | **Partial.** HDR10 (plus HDR10+ and Dolby Vision); the Vulkan layer is built for x86_64 only (`vulkan-layer/`) | **no** for now | 32-bit Vulkan HDR games are rare; `master` got its 32-bit layer from Vibepollo's driver package. Revisit on a concrete game | — |
| 17 | **Capture timing** (`x-ss-video.captureTiming`, clock sync `0x5510/0x5511`) | **In Rubylight** (`core/media-policy/src/rtsp.rs:145`, `clock_sync.rs`), plus its own clock sync `0x5537` and phase lock | **no** | Already there | — |
| 18 | **Power actions** (`/power-actions/v1`) | **In Rubylight**, plus restart and shutdown (`host/stream/src/power_action.rs`) | **no** | Already there | — |
| 19 | **`ClueHostVersion` in `/serverinfo`** | **In Rubylight** as `RustHostVersion` plus a capability list in its native API | **no** | Clue detects features by capability; a version field is part of item 8 if wanted | — |
| 20 | **New pairings get full permissions** (`ca3045e62`) | **Different, safer.** The first device gets everything but file transfer; later ones get view-only unless the console chooses at pairing (`core/session/src/state.rs:36`) | **no** | Rubylight's default is safer and the console lets the owner pick | — |
| 21 | **Game library groundwork** (`apps.sync` with `library-key`, Playnite study, `cluehost-optimize revert-pending`) | **In Rubylight, much larger**: its own Rust library sync for Steam, Epic, EA, Ubisoft, GOG, Microsoft, Battle.net, ROMs, Playnite, with SteamGridDB art (`core/session/src/library/`) | **no** | It is already the "own Rust integration" the owner wants; `cluehost-optimize` was never written | — |
| 22 | **Settings clean-up** (130 → 97 in the app; encoder fixed to automatic, PyroWave off; idle-session default repaired) (PR #12) | **Not applicable**: Rubylight has its own settings catalog, presets and retired keys | **no** | It was a clean-up of the C++ host's settings and of the removed app | — |
| 23 | **One tray icon, start with Windows** (PR #5) | **In Rubylight**: one tray icon, the service starts with Windows | **no** | Already the case | — |
| 24 | **Seeded "Desktop" app**: `master`'s migration v3 removed the stock Desktop entry, which the Desktop mode replaces | **Rubylight seeds Vibepollo's "Desktop"** in a new `apps.json` (`state/lifecycle.rs:530`) | **port** (small) | With item 1, a new install would show a Desktop mode and a "Desktop" app. Stop seeding it for new installs; leave existing libraries alone | To do after item 1 |
| 25 | **Measurement tools** (`tools/clue/photon`: photon test, full-screen noise at a fixed rate) | — | kept | Host-independent; kept on this branch as they are | Kept |
| 26 | **Studies and measurements** (`docs/clue/`, `docs/cluehost/`) | — | kept | Written against the C++ host; kept as history and as the baseline for "measure first" items | Kept |

**Where Rubylight is ahead** (nothing to port; for the record): phase lock with the client, the host link-rate controller and its link notice, loss-driven FEC, frame-push capture from its own display driver, direct UDP input, a larger controller set, its library sync, QR pairing, signed-release tooling, CI with tests and clippy as gates.

### 6.2 Porting order

1. **Launch modes and Xbox mode** (items 1, 2): built in, no `apps.json` edit. *PR open.*
2. **Updater source** (item 7): a build of this branch must never offer stock Rubylight's installer. *PR open.*
3. **Xbox mode ends with its session** (item 4, narrow) and **no seeded Desktop app** (item 24).
4. **Naming** (item 8), once the owner decides between replacing and installing beside Rubylight; then the **release pipeline** (item 9).
5. **Minimum QP** (item 13), only if a stream on this base shows the burst stall.

### 6.3 ClueHost's identity

The owner decided on 2026-12-11 that a build of this branch **is ClueHost**: it replaces an installed C++ ClueHost, and it never takes, changes or removes anything of an installed stock Rubylight. Running both hosts at once is not required: the ports stay Rubylight's and the drivers are shared, unchanged.

Every name that decides what is "ours" lives in one file, `rubylight/rust/core/session/src/cluehost_identity.rs`. The setup compiles it in; the service repeats only the profile folder, and a test keeps the copies equal. The names were picked once and stay:

| What | ClueHost | Stock Rubylight | C++ ClueHost |
|---|---|---|---|
| Service | `ClueHost` (`ClueHostBeside` side by side) | `ApolloService` (`RubylightService`) | `ClueHostService` |
| Service record | `HKLM\SOFTWARE\Clue\ClueHost` | `HKLM\SOFTWARE\Rubylight` | `HKLM\SOFTWARE\ClueHost` |
| Apps & features | `Uninstall\ClueHost2`, shown as "ClueHost" | `Uninstall\Butterpollo` | `Uninstall\ClueHost` |
| Profile | `%ProgramData%\ClueHost` | `%ProgramData%\Butterpollo` | `C:\ClueHost\config` |
| Portable profile | `%LocalAppData%\ClueHostPortable` | `%LocalAppData%\ButterpolloRust` | — |
| Install folder | `Program Files\ClueHost` | `Program Files\Rubylight` | `C:\ClueHost` |
| Firewall rule | `ClueHost Streaming` | `Rubylight` | `ClueHost`, `ClueHost WGC helper` |
| Start menu | `ClueHost.lnk` | `Rubylight.lnk` | `ClueHost.lnk` (replaced in place) |
| Console certificate | `ClueHost local console` | `Rubylight local console` | — |

None of ClueHost's names is one the C++ ClueHost or its uninstaller touches. As of `master` c1b7d1a054, they address everything by exact name: the service `ClueHostService`, `SOFTWARE\ClueHost` (deleted whole), `Uninstall\ClueHost`, and the firewall rules `ClueHost` and `ClueHost WGC helper`. They end only processes under `C:\ClueHost`, and remove their certificates by thumbprint. So uninstalling the old host after the new one is safe. The shared drivers keep their own state under `HKLM\SOFTWARE\Rubylight\VirtualDisplay` and `\VirtualGamepad`; that stays as it is, because the drivers are shared unchanged.

**What is ClueHost's.** ClueHost keeps Rubylight's executable names (`butterpollo.exe`, `butterpollo-service.exe`); only the launcher is renamed, to "Start ClueHost.exe", because people see it in the install folder and the Start menu. So the setup never decides by file name (`rubylight/rust/setup/src/cluehost_owner.rs`):

- A service is ClueHost's by its name (`ClueHost`, `ClueHostBeside`). Any other service that runs `butterpollo-service.exe` is stock Rubylight's (`ApolloService`, `RubylightService`), and the setup never stops, deletes or re-points it. Apollo's and Vibepollo's `ApolloService`, which runs `sunshinesvc.exe`, is still taken over.
- ClueHost's own processes are ended by their program's folder (the install folder and the folder of the installed ClueHost), never by name. Only the hosts a full install replaces (Sunshine, Apollo, Vibepollo) are still ended by their own executable names.
- The uninstall ends processes only in ClueHost's folder and tidies only ClueHost's own default folder.
- A package never ships a previous release's service from stock Rubylight's releases (`release/previous_service.py`). The developer scripts read ClueHost's record and services.
- Every program's version information names ClueHost as product and company.
- CI checks the package (`tools/cluehost/check_package.py`): the launcher's name, the version information, and that the setup names none of stock's services, keys or files and carries ClueHost's.

**What stock Rubylight's setup does to ClueHost.** Stock's setup reads services only by its fixed names (`OLD_SERVICES` and `RubylightService`, in `setup/src/detect.rs` and `uninstall.rs` `service_steps`), so it never stops, deletes or re-points the `ClueHost` service. But its install, update and uninstall end `butterpollo.exe` and `butterpollo-service.exe` by name, wherever they run (`install.rs` `install` and `uninstall.rs` `uninstall`, through `system::kill`). ClueHost's service then restarts by its failure actions (after 5 s, 5 s, then 30 s; the count resets daily) and starts its host again, so a stream running on ClueHost at that moment drops. Stock removes the shared drivers only when uninstalled with `--remove-drivers`. ClueHost then has no virtual display: a stream uses the physical display, and the host logs that the virtual display driver is unavailable and why (`display_session/virtual_dd.rs`), as the console's driver status does (`virtual_display/driver.rs` `problem_text`). ClueHost's service sets the driver up again a minute after it finds it missing, unless a stream is running and at most once a day per driver (`service/src/driver_watch.rs`); running ClueHost's setup, or `butterpollo-setup.exe --repair-drivers --now` from its folder, does it at once.

**The driver rule** (`rubylight/rust/setup/src/cluehost_drivers.rs`). ClueHost ships Rubylight's display, gamepad and USB audio drivers unchanged. Windows keeps one copy of each, the last setup to install one wins, and a host drives only a driver that speaks exactly its protocol. So while stock Rubylight is installed (its Apps entry `Uninstall\Butterpollo`, or an `ApolloService` that runs `butterpollo-service.exe`):

- ClueHost's setup, update and repair (including the service's daily repair) install the drivers only when ClueHost is built on the same Rubylight release as the installed one, whose drivers are then the same. Otherwise they leave the drivers as stock installed them, and the setup's notes and log say why. They never downgrade stock's drivers or replace them with another release's.
- ClueHost's uninstall never removes the drivers, with or without `--remove-drivers`, and says so.
- If ClueHost meets a driver that speaks another protocol, its log (once) and its console's driver status say that the driver is shared with Rubylight and that another release has probably set it up, and what to do.

The consequence: a ClueHost built on an older Rubylight release than the installed stock one runs against stock's drivers. If their protocol changed, ClueHost's virtual display or gamepad does not work until a ClueHost on the same release is installed, or stock Rubylight is uninstalled and ClueHost's setup run again. Stock Rubylight itself is never broken by ClueHost.

**The migration from the C++ ClueHost** (`rubylight/rust/setup/src/cluehost_migration.rs`). A full installation replaces the C++ ClueHost as Rubylight's setup replaces Vibepollo:

1. The scan takes its Apps entry (`Uninstall\ClueHost`, shown as "ClueHost") for a previous host and calls it "ClueHost (previous host)". Its service `ClueHostService` is one of the previous hosts' services. Its test installations (`ClueHost-<id>`) are left alone.
2. Setup stops `ClueHostService` and imports the settings, paired devices and apps from its `config\` folder (`butterpollo.exe --import-config`, as for Vibepollo, of which it is a fork). The import keeps `sunshine.conf`'s values, so the C++ ClueHost's port, 57989 by default, comes along, and an installed stock Rubylight keeps 47989 (read from `core/session/src/migration.rs`, not observed).
3. It runs the C++ ClueHost's `uninstall.exe --silent --relocated --dir <its folder>` and waits. Without `--relocated`, that uninstaller copies itself to `%TEMP%`, starts the copy and exits at once, and setup would go on while the copy still runs. It removes the service, its record, its Apps entry, its firewall rules and its `ClueHost.lnk` before setup writes ClueHost's own `ClueHost.lnk`. It keeps `config\`, so `C:\ClueHost` stays with the settings in it until the user deletes it. It keeps the drivers when an `ApolloService` exists (stock Rubylight's), and otherwise removes Vibepollo's display driver and its own gamepad driver, which ClueHost does not use.
4. Setup removes the firewall rules "ClueHost" and "ClueHost WGC helper" in case the uninstaller left them, and any `ClueHostService` still there.

Side by side, the C++ ClueHost stays as it is, and so do its firewall rules. ClueHost's update and uninstall remove those rules only once the C++ ClueHost is gone.
