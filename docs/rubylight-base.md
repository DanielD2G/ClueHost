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

**What `-FetchDependencies` downloads and builds** (into `%LOCALAPPDATA%\ButterpolloRust\sdk`): the PyroWave SDK at a pinned commit (`RL/rust/tools/build_pyrowave.sh`, with upstream's patches from `RL/rust/codec-patches/pyrowave`), FFmpeg 8.1.3's source release from ffmpeg.org, checked by SHA-256 and built with only the AC3/E-AC3 codecs (LGPL), and, for `-Package`, Vibepollo 2.0.0's setup from its GitHub release, checked by SHA-256, from which it takes only `nefconc.exe` and the Playnite plugin. Cargo takes its crates from crates.io (`--locked`). The package step also asks GitHub for upstream's previous release to reuse its signed service executable (`RL/rust/release/previous_service.py`); CI gives it an empty release list instead, so it ships the service it builds.

**Command** (from a VS 2022 developer PowerShell, at the repository root):

```powershell
rubylight\rust\build.ps1 -MsysRoot C:\msys64 -FetchDependencies -Stage Build
# -Stage Test, -Stage Lint, or -Stage Build -Package for the full package
```

The package lands in `%LOCALAPPDATA%\ButterpolloRust\target\butterpollo-rust-release\` (or under `-TargetDirectory`).

**CI.** `.github/workflows/rubylight-base.yml` runs on every push to `rubylight-base`, on pull requests against it and on manual runs. It has four jobs on `windows-2022`: `test`, `lint` (also the web console's `npm run check` and its node tests), `build` (Build stage with `-Package`; the package is uploaded as the artifact `cluehost-rubylight-base-windows-x64`, unsigned) and `xbox-mode-helper` (tests, clippy and release build of `ui/cluehost-xbox-mode`, uploaded as `cluehost-xbox-mode`). It mirrors upstream's `RL/.github/workflows/rust-windows.yml` (same toolchain setup, MSYS2 packages, caches and `build.ps1` calls) without its release, signing and publishing steps. Only pushes to `rubylight-base` save caches.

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

| Upstream file | What ClueHost changes | Port |
|---|---|---|
| — | — | — |

---

## 6. Porting inventory

Being written; it follows in the next commit.
