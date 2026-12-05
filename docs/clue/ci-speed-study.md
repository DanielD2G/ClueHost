# Making CI/CD fast: study

State on 5 December 2026. Sections 1 to 9 are the study as written before any workflow changed;
one throwaway experiment ran on its own branch (section 4) and was deleted afterwards. **Section 10
records what landed and what it measured**: a code change now takes about 7 minutes instead of 62,
a docs-only change skips the build, and a cold build takes about 46 minutes.

## The short answer

**Today a ClueHost CI run takes about 62 minutes, and a release takes another 45 to 62 minutes,
because every run compiles everything from zero.** No cache works for C++ (there is none), and the
Rust cache never hits. Most of the hour is not the cost of the code: it is the cost of throwing the
previous build away each time.

**100x is reachable only for a docs-only change** (62 min → under 1 min, by not building at all).
For code changes the realistic factor is **5x to 8x on GitHub's free runners**:

| Case | Today | After tier 1 | After tier 2 |
| --- | --- | --- | --- |
| Docs-only change | 62 min | **< 1 min** (build skipped) | < 1 min |
| Rust-only change (app or installer) | 62 min | ~11–12 min | ~7–8 min |
| Small C++ change | 62 min | ~9–10 min | ~8–9 min |
| Cold build, empty caches | 62 min | ~48 min | ~35 min |
| Release of a commit CI already built | 45–62 min | ~12–13 min | ~7–8 min |

The floor on a free GitHub runner is about 5 to 7 minutes for any change that needs the installer:
starting a Windows runner, checking out the submodules, installing MSYS2 and packing the installer
cost that much before a single line compiles. Going lower needs a faster machine (section 6).

**Tier 1, one PR, free, low risk:** add ccache (measured: the host compile drops from ~30 to 7
minutes, and to 1.5 minutes once the version and commit are stamped in one file instead of in
every C++ compile command), make the Rust cache actually hit, let `master` runs finish so they can
save caches, fix the installer step that rebuilds half the Rust workspace, run the host tests in
parallel (201 s → 70 s, measured), stop checking out the 1.5 GB `build-deps` submodule, skip the
build for docs-only changes, and move the driver-policy tests to their own job.

**Tier 2:** split the build into parallel jobs (C++, Rust, driver tests), let releases skip the
tests CI already ran on the same commit, pin MSYS2, and remove duplicated test compiles.

Clue's APK build is already fast (3–4 minutes); section 8 has small wins, and docs/site-only
changes can skip it.

## 1. What a run does today

Run [47475762480](https://github.com/DanielD2G/ClueHost/actions/runs/47475762480) (pull request,
green, 61.3 min for the build job). The other recent green runs agree: 62.1 min
([47476794538](https://github.com/DanielD2G/ClueHost/actions/runs/47476794538)) and 44.6 min for
the release `v0.1.0-rc.1` ([47431910711](https://github.com/DanielD2G/ClueHost/actions/runs/47431910711)),
which did the same work on a faster runner. The spread between those two (the host compile took
1463 s on one and 2046 s on the other) is runner speed, not code.

The CI workflow has five jobs. Four are short and run in parallel: Version and release checks
(12 s), Host regressions (1.3 min), Windows HID regressions (30 s), Fetch pinned VHF producer
release (20 s). The fifth, **Build host, app and installer**, is the hour, and it waits for the
VHF fetch. Its steps:

| Step | Seconds | Share | What it is |
| --- | ---: | ---: | --- |
| Checkout (recursive submodules) | 159 | 4.3% | 25 submodules plus their own; `third-party/build-deps` with its FFmpeg, AMF, SVT-AV1, x264 and Vulkan sources is 1.5 GB of it, and the Windows build never reads it (FFmpeg comes from a pinned release download) |
| Setup MSYS2 | 110 | 3.0% | package cache hits (225 MB), but `update: true` runs `pacman -Syu` every time |
| Setup dotnet, Node | 15 | 0.4% | npm cache hits (63 MB) |
| VHF checks, signing, downloads | 15 | 0.4% | |
| Test driver install safety and rollback | 200 | 5.4% | PowerShell tests with mocks; they need nothing from the build |
| **Build the host** | **2008** | **54.6%** | CMake + Ninja, 1012 steps, 4 parallel jobs, no compiler cache |
| Run the host tests | 212 | 5.8% | 207 tests, run one at a time |
| Install Rust, cache restore | 12 | 0.3% | the cache **missed** |
| **Build the desktop app and its tools** | **598** | **16.3%** | 856 crates compiled from zero |
| Run the Rust tests | 26 | 0.7% | |
| Build ClueHostSetup | 279 | 7.6% | ~235 s of it rebuilds Rust crates already built (section 3.4); packing and compressing take ~25 s |
| Uploads and post steps | 35 | 1.0% | the Rust cache save writes 771 MB |
| **Total** | **3678** | | plus ~20 s waiting for the VHF fetch job |

Inside **Build the host**, attributing Ninja's progress lines to their targets:

| Part | Seconds (approx.) | Share | Steps |
| --- | ---: | ---: | ---: |
| Test executables (tests/) | 880 | 44% | 598 |
| `sunshine` sources | 824 | 41% | 198 |
| Tools (playnite launcher, etc.) | 123 | 6% | 42 |
| Web UI (npm, vite) and other custom steps | 88 | 4% | 9 |
| Third-party code (Granite, etc.) | 74 | 4% | 87 |
| Linking the host | < 10 | < 1% | 9 |
| CMake configure | 10 | | |

Two things stand out in the test half: `tests/tests_main.cpp` (a four-line gtest `main`) is
compiled **131 times**, once per test executable, and 163 `src/` files are compiled again inside
test targets (`provider_scan_protocol.cpp` seven times, the display helper files five times each).
Linking is not a bottleneck: a faster linker would save nothing measurable.

The host tests run serially: the 207 tests add up to exactly the 212 s wall time. The slowest is
24 s (`regression_windows_display_reboot_state`), and only six take more than 9 s.

### The release

`release.yml` calls the same reusable workflow (`ci-windows.yml`) with the release version, so a
release repeats the whole hour for a commit CI already built and tested. Signing (SignPath, when
configured) and the draft release add under a minute.

## 2. Why nothing is cached

**C++: no compiler cache exists.** There is also a trap for one: `cmake/prep/build_version.cmake`
puts the version (`0.1.0-ci.109`), the commit SHA, the branch and the release date into
`SUNSHINE_DEFINITIONS`, which `cmake/targets/common.cmake` applies as `PUBLIC` compile
definitions on the whole `sunshine` target. Every CI run has a new run number and commit, so every
one of the ~200 `sunshine` compile commands changes. Ninja recompiles all of them (locally too,
after every commit), and ccache can't use its fast "direct" lookup for them. ccache still hits
through its slower preprocessor mode, which leaves `-D` flags out of the hash, so the cost is
~5.5 minutes per run instead of a total miss (measured, section 4). Only nine `.cpp` files and the
two `.rc` files read those macros (`main.cpp`, `config.cpp`, `confighttp.cpp`, `nvhttp.cpp`,
`stream.cpp`, `update.cpp`, `webrtc_stream.cpp`, `control/control_host_backend.cpp`,
`platform/windows/display_helper_integration.cpp`). Test targets don't link `sunshine`, so their
objects are already stable between runs.

**Rust: the cache exists but never hits.** GitHub's cache is scoped by branch: a pull request can
read its own caches and the default branch's, never another pull request's. Every `master` run in
the merge chain of 5 December was cancelled by the next push (`cancel-in-progress: true` on
`ci-${{ github.ref }}`), and a cancelled job saves no cache, so **`master` has no Rust cache at
all**. Each pull request therefore starts cold, saves 771 MB under its own merge ref, and nobody
else can read it. The run above logs `Cache not found for input keys: rust-Windows-00e2…`.

**The cache budget is nearly full.** The repository holds 41 caches, 9.5 GB of the free 10 GB:
mostly copies of the same MSYS2 (225 MB) and Rust (556–771 MB) caches, one per pull request.
Past 10 GB GitHub evicts the least recently used entries, so adding a C++ cache without changing
who saves would push out the caches that do work.

What does hit today: the MSYS2 package cache (saves the downloads, not `pacman -Syu`) and the npm
cache.

## 3. Options for ClueHost

Savings are for the build job on a standard `windows-2022` runner (4 vCPU, 16 GB), measured where
marked, estimated otherwise.

### 3.1 Stamp the version in one file, not in every compile command

Move `PROJECT_VERSION*`, `PROJECT_VERSION_COMMIT`, `PROJECT_VERSION_BRANCH`,
`PROJECT_RELEASE_DATE` and `PROJECT_BUILD_CHANNEL` out of `SUNSHINE_DEFINITIONS` into a generated
`version.cpp` (or a header only those ten files include), written by `configure_file` so it changes
only when the values do. A version change then recompiles one file and relinks.

- **Saving:** with ccache, the next run's build drops from 409 s to 79 s (measured, builds B and
  C in section 4): ~5.5 min per run. It also ends the full host rebuild after every commit
  locally.
- **Effort:** small (CMake plus ten includes). **Risk:** low; `--version` is already checked by CI.

### 3.2 ccache for the host

Install `mingw-w64-ucrt-x86_64-ccache`, configure with
`-DCMAKE_C_COMPILER_LAUNCHER=ccache -DCMAKE_CXX_COMPILER_LAUNCHER=ccache`, and keep `CCACHE_DIR`
in `actions/cache`: restore everywhere, **save only from `master`**, with a key that changes on
every run and a `restore-keys` prefix (the usual ccache pattern), plus the GCC version in the key.

Measured in the experiment (section 4):

- cold build with an empty ccache: 1820 s (today's build without ccache: 1463–2046 s), so no
  measurable overhead;
- next run, new version and commit, **today's layout**: 409 s (98.9% hits, 9 misses);
- next run with identical flags, **what 3.1 gives**: 79 s (100% hits);
- ccache size: 61 MB after the cold build, 77 MB after all three (zstd-compressed). Tiny next to
  the 771 MB Rust cache.

- **Saving:** the host build goes from ~33 min to ~7 min on its own, and to ~1.5–2.5 min with 3.1
  (79 s plus whatever the change really recompiles; a header included everywhere costs more).
- **Risk:** low. ccache keys on the preprocessed source, the flags and the compiler binary
  (`CCACHE_COMPILERCHECK=content`), so a stale hit needs a hash collision. A header change misses
  only the files that include it. If a cached build ever looks wrong, a run with an empty cache
  is one input away (3.8).

### 3.3 A Rust cache that hits

- Save the Rust cache from `master` only (`actions/cache/restore` everywhere, `actions/cache/save`
  when `github.ref == 'refs/heads/master'`), so pull requests and releases read `master`'s cache
  instead of each writing their own.
- Keep caching all of `ui/target` (not `Swatinem/rust-cache`, which deletes the workspace's own
  crates by design): when a change does not touch Rust, the build then takes seconds instead of
  the ~3 minutes the five workspace crates need.
- **Saving:** 598 s → ~10 s when Rust did not change; → ~3 min when it did (the dependency
  compile, ~6.5 min of the 10, is what the cache keeps).
- **Risk:** low. Cargo rebuilds whatever is stale; a cache from an older `Cargo.lock` is still a
  valid starting point.

### 3.4 Stop the installer step from rebuilding the Rust workspace

`packaging/windows/clue-setup/build.ps1` runs `cargo build --release -p cluehost-setup` twice,
after CI already built the whole workspace. With resolver 2, building one package resolves features
for that package alone: `windows-sys` and `percent-encoding` get a smaller feature set than in the
workspace build (`cargo tree -e features` shows `Win32_Graphics_Gdi`, `Wdk_System_IO`,
`Win32_System_Pipes` and more only in the workspace), so they and everything above them (`rustix`,
`gpui-kit`, …) compile again. The log shows it: `Compiling windows-sys v0.61.2 … rustix …` at
04:51:02, staging only at 04:54:57.

- **Fix:** build the setup with `--workspace` in `build.ps1` (the payload is passed through an
  environment variable its `build.rs` watches, so only `cluehost-setup` relinks), or pin the
  missing features on the setup's own `windows-sys` dependency.
- **Saving:** ~235 s (279 s → ~45 s). **Risk:** low; the installer check step already verifies the
  stage and the output.

### 3.5 Let `master` runs finish

`cancel-in-progress: ${{ github.event_name == 'pull_request' }}` keeps cancelling superseded pull
request runs but lets a `master` run finish. GitHub keeps at most one running and one pending run
per concurrency group (a newer pending run replaces the older pending one), so a chain of ten
merges costs two runs, not ten, and the last commit is always built. Finished `master` runs are
what save the caches everybody else reads.

- **Saving:** none directly; it is what makes 3.2 and 3.3 hit. **Risk:** none. **Cost:** free.

A merge queue would also serialize merges, but it needs branch protection (`master` has none
today) and adds a second build per merge; not worth it for one maintainer.

### 3.6 Don't build what a change doesn't touch

A first job (`git diff --name-only` against the base, or a pinned `dorny/paths-filter`) decides
what changed; later jobs use `if:`. Skipped jobs count as passed for required checks, so this keeps
working if branch protection is added later (workflow-level `paths-ignore` would leave required
checks pending).

- Docs-only (`docs/**`, `*.md`, `release_notes/**`, `mockups/**`): skip the Windows build and the
  host regressions. **62 min → under 1 min.**
- Rust-only (`ui/**` minus `ui/cluehost-setup`'s packaging inputs): with 3.2 and 3.1 the host
  compile is all cache hits, so it costs a few minutes, not 33. Skipping it entirely needs the host
  output cache in 3.12.

### 3.7 Run the driver-policy tests in their own job

"Test driver install safety and rollback" (200 s) and "Test VHF driver packaging policy" need only
a checkout and PowerShell. In a parallel job they leave the critical path. **Saving:** ~200 s.
**Risk:** none.

### 3.8 Keep an escape hatch

A `workflow_dispatch` input `cold: true` that skips every cache restore, for the day a cached build
is suspected. Releases can use it too if the owner prefers fully cold releases (section 5).

### 3.9 Host tests in parallel

`ctest -j 4` instead of serial. Measured in the experiment: serial 201 s, `-j4` 70 s, and all
tests passed both ways (the same two skip in both). **Saving:** ~130 s. **Risk:** tests that share
a file, port or registry key could interfere on some run; one green run is not proof. Any test
that ever flakes under `-j4` gets a `RESOURCE_LOCK` property.

### 3.10 MSYS2: no full update every run

`update: true` runs `pacman -Syu` on each run (~40 s of the 110 s) and lets GCC change under the
build whenever MSYS2 publishes a new one (the local build already met a test that GCC 16.2 does not
compile). Pinning the toolchain (no update, or a dated package snapshot) saves the update and keeps
the ccache key stable. **Saving:** ~40 s. **Risk:** low; a deliberate bump replaces a surprise one.

### 3.11 Split the build into parallel jobs (tier 2)

Today C++ (33 min), Rust (10 min), tests and packaging run one after another on one runner. Split:

- **host**: MSYS2, CMake build, host tests; uploads `build/` outputs the installer needs (the
  `cmake --install` stage, a few hundred MB, or the binaries plus `install_manifest`).
- **rust**: toolchain, `cargo build --workspace`, `cargo test`, and clippy; uploads the binaries.
- **driver-tests**: as in 3.7.
- **package**: downloads both, runs `build.ps1 -SkipRustBuild` against them, checks, uploads the
  installer.

Standard runners are free for public repositories and up to 20 jobs run at once, so parallel jobs
cost nothing. Critical path: max(host, rust) + package. **Saving:** the Rust time on cold builds
(~10 min) and on Rust changes (~3 min); ~1–2 min of artifact transfer is added. **Effort:** medium:
`build.ps1` must accept prebuilt inputs from two places. **Risk:** low.

### 3.12 Skip the host entirely when nothing it depends on changed (tier 2, optional)

Cache the host's install stage keyed by a hash of everything that feeds it (`src/`, `cmake/`,
`CMakeLists.txt`, `tests/`, `src_assets/`, the third-party gitlinks and lock files, the MSYS2
package list, the version). A Rust-only or installer-only change then restores the stage and skips
MSYS2, CMake and the host tests. **Saving:** another ~3–5 min on those changes. **Risk:** medium:
a missed input means a stale host; the hash list must be maintained. Worth it only after 3.11, and
only if Rust-only changes stay common.

### 3.13 Releases: build once, promote

A true "promote" (ship the CI artifact as the release) does not fit today: CI builds `0.1.0-ci.N`,
and the version is compiled into `sunshine.exe`, the Rust binaries (`CLUEHOST_VERSION`), the
Windows version resources and the installer name. Rewriting PE resources after the fact would break
the "one version in the whole build" rule SignPath checks (`signpath-study.md`).

What works instead:

- **Release builds use `master`'s caches.** Caches from the default branch are readable from any
  branch or tag, so a release of a commit `master` already built compiles one version file, relinks,
  and gets all other objects from ccache. With 3.1–3.4 that is ~12–13 min.
- **Skip the tests in the release when CI already passed for the exact same commit.**
  `release.yml` can ask the API for a successful `CI` run on `github.sha` and pass
  `build_tests: false` then (tests stay on when there is none). The release still compiles its own
  binaries from that commit, so nothing built elsewhere is shipped.
- **Optional:** an input for a cold release (3.8) if the owner wants releases built with no cache.

### 3.14 Trim the checkout

The experiment measured the submodules after checkout: **`third-party/build-deps` is 1.5 GB**;
every other submodule is 13 MB or less. The Windows build does not read it: FFmpeg comes from a
pinned release download (`cmake/dependencies/ffmpeg-release.cmake`), and no CMake file uses the
`third-party/build-deps` path (one comment says the AMF headers come from the FFmpeg package,
which is that download). So checkout `submodules: false`, then
`git submodule update --init --depth 1 --recursive` for the list the build needs, without
`build-deps`. Other Linux-only candidates (`packaging/linux/flatpak/deps/*`,
`wayland-protocols`, `wlr-protocols`, `plasma-wayland-protocols`, `inputtino`, `doxyconfig`,
`depot_tools`, the `libwebrtc` sources) are small; dropping them is tidiness.
**Saving:** ~2 min (160 s → ~40 s, estimated). **Risk:** low: a missing submodule fails the
build loudly, so the PR's own CI run proves it.

### 3.15 Duplicate test compiles (tier 2)

Build `tests_main.cpp` once (an `OBJECT` library linked into every test) and move `src/` files
that several tests compile into shared object libraries. **Saving:** cold builds only (ccache
already absorbs repeated identical compiles): roughly 2–4 min. **Risk:** low for `tests_main`,
medium for shared `src/` objects (different compile definitions per test).

### 3.16 Bigger machines (owner's decision)

From GitHub's price list (`docs.github.com/en/billing/reference/actions-runner-pricing`, read on
5 December 2026): Windows 8-core $0.042/min, 16-core $0.082/min, 32-core $0.162/min. "Larger
runners are not free for public repositories"; standard runners are.

| Runner | Cold build (estimate) | Warm small change (estimate) | Cost per warm run |
| --- | ---: | ---: | ---: |
| windows-2022, 4 vCPU (today) | ~48 min | ~9–10 min | free |
| Windows 8-core | ~25–30 min | ~9 min | ~$0.38 |
| Windows 16-core | ~15–20 min | ~8.5 min | ~$0.70 |

Cold builds scale with cores (1012 compile steps); warm runs do not, because the fixed costs
(runner start, checkout, MSYS2, packing) dominate once ccache hits. So bigger runners mostly help
cold builds, which tier 1 makes rare. Memory: 16 GB on 4 vCPU is enough for `-j4`; an 8-core
runner has 32 GB.

### 3.17 A self-hosted runner on the owner's PC (owner's decision)

The owner's PC builds the host incrementally in minutes, keeps its caches on disk between runs,
and has more cores than the free runner. A warm run there could take 3–5 minutes end to end.

Risks, for a public repository that ships signed drivers:

- **Untrusted code on a personal machine.** Any workflow that runs on that runner executes code
  from the commit it builds. A pull request from a fork must never reach it. Limits: label the
  runner (`self-hosted, cluehost-pc`) and use it only in jobs whose `if:` admits
  `push` to `master`, tags and `workflow_dispatch`; keep the repository setting that requires
  approval for workflows from outside contributors; never use `pull_request_target` with it.
- **The runner sees the secrets** (the gamepad PFX) and anything its account can read. Run it as a
  dedicated local user without admin rights, with its own work folder, and `--ephemeral` if a clean
  state per job is wanted (that loses the warm caches, which are the point).
- **It competes with streaming.** The PC is the streaming host; a 1012-step build while a game is
  streaming would cost frames. The runner can be paused while streaming, at the cost of CI waiting.
- **Availability.** CI waits when the PC is off. A fallback to `windows-2022` after a timeout is
  awkward in GitHub Actions; in practice the PC runner would serve `master` and releases, and pull
  requests would stay on hosted runners.

## 4. The experiment

Workflow `exp-ci-speed-ccache.yml` on branch `exp/ci-speed-study-ccache` (both deleted), run
[47484364047](https://github.com/DanielD2G/ClueHost/actions/runs/47484364047). One
`windows-2022` job, no secrets, no caches saved. It copied the host build from `ci-windows.yml`
with ccache added and built it three times from a fresh build folder:

| Build | Setting | Configure | Build | ccache hits |
| --- | --- | ---: | ---: | ---: |
| A | empty ccache, version `ci.9001`, commit `1111…` | 11 s | 1820 s | — |
| B | new version `ci.9002`, commit `2222…` (today's layout) | 10 s | 409 s | 98.9% |
| C | same version and commit as B (what 3.1 gives) | 10 s | 79 s | 100% |

What it showed:

- **ccache costs nothing on a cold build.** Build A took 1820 s, inside the 1463–2046 s range of
  today's builds without it. It even hit 29% of its own 821 compilations: the repeated
  `tests_main.cpp` and `src/` compiles inside test targets (section 1) are identical commands.
- **ccache alone already works across runs.** Build B (a new version and commit, as every CI run
  has) hit 98.9%: ccache's direct lookup missed the ~200 `sunshine` files whose command line
  changed, then its preprocessor mode found them anyway. The 9 misses are the files that really
  read the version macros. The cost is running the preprocessor on those files and compiling the
  nine: 409 s.
- **Stamping the version in one file (3.1) takes that to 79 s.** Build C, with identical flags,
  hit 100% through the direct lookup. What is left is linking, the web UI build and Ninja's custom
  steps.
- **The cache is small:** 77 MB compressed for all three builds.
- **The tests pass in parallel:** `ctest -j4` ran in 70 s against 201 s serial, with the same
  results (all pass, the same two skip).
- **The checkout is mostly one submodule:** `third-party/build-deps` is 1.5 GB; the next largest
  are `tray`, `moonlight-common-c` and `libdisplaydevice` at 12–13 MB.

The experiment did not measure the Rust cache or the `build.ps1` fix; those estimates come from
the step timings in section 1 and from `cargo tree` (section 3.4).

## 5. Risk notes: caches, supply chain, reproducibility

- **Who can write a cache.** Only workflows on `master` save (tier 1 makes this explicit). Pull
  requests, including ones from forks, can only write caches under their own merge ref, which no
  other branch reads. So a cache that a release reads was written by a `master` run, which ran code
  that was already merged: the same trust as the code itself.
- **What a poisoned cache could do.** ccache returns object files; Cargo reuses compiled crates.
  Either would end up in the signed installer. The protection is the one above (only `master`
  writes) plus pinned action SHAs, which the workflows already use. For more, the owner can
  build releases cold (3.8), at ~50 minutes each.
- **Correctness of cached builds.** ccache and Cargo invalidate on content, flags and compiler;
  neither has a known class of stale-output bugs for this setup. Unity builds would add real
  correctness risk; they are not recommended (section 7).
- **Reproducibility of releases.** A cached release and a cold release compile the same sources
  with the same compiler and flags; the binaries should match except for embedded paths and
  timestamps that already differ between runs. Pinning MSYS2 (3.10) improves reproducibility more
  than any cache hurts it.

## 6. What is realistic, and where the floor is

Expected wall clock for the whole CI run (the slowest job), standard runners:

| Case | Today | Tier 1 | Tier 2 | Owner's PC runner (rough guess) |
| --- | ---: | ---: | ---: | ---: |
| Docs-only change | 62 min | < 1 min | < 1 min | < 1 min |
| Rust-only change | 62 min | ~11–12 min | ~7–8 min | ~3 min |
| Small C++ change | 62 min | ~9–10 min | ~8–9 min | ~4 min |
| Cold build, empty caches | 62 min | ~48 min | ~35 min | ~15 min |
| Release of a commit CI built | 45–62 min | ~12–13 min | ~7–8 min | ~4 min |

How the tier 1 small C++ change adds up (seconds, one job): VHF fetch job and runner start 25,
checkout without `build-deps` ~40, MSYS2 ~105, Node, dotnet and downloads ~35, configure 10 plus
cached build 79 plus ~60 for the files the change really recompiles, host tests with `-j4` 70,
Rust restored and unchanged ~45, installer ~45, uploads and post steps ~30: ~545 s, about
9–10 minutes. A Rust-only change swaps the ~60 s of C++ for ~210 s of the five workspace crates:
~11–12 minutes. A release recompiles the version file and the workspace crates (the version
reaches them through `CLUEHOST_VERSION`) and adds the prepare and draft jobs: ~12–13 minutes.
Tier 2 runs C++ and Rust side by side, pins MSYS2 (~70 s) and skips the tests in a release whose
commit already passed CI; the extra packaging job adds ~2 minutes of start, checkout and artifact
transfer, which is why a small C++ change gains little from it while cold builds, Rust changes and
releases gain a lot. All times move ±25% with the runner: the same build took 1463 s and 2046 s on
two runners a few hours apart.

**100x?** Only for docs-only changes, where the answer is not to build. For code, the floor on a
free runner is set by fixed costs: ~30 s to get a runner, 0.5–2.5 min of checkout, ~1–2 min of
MSYS2, ~1 min of web UI build, ~1 min of packing, and the uploads. That is 5–7 minutes before
compiling anything, so a code change cannot drop below ~6 minutes there (10x). Larger runners do
not move that floor much; the owner's PC moves it to 2–3 minutes (20–30x).

## 7. Ranking and recommendation

| Option | Saving (small C++ change) | Effort | Risk | Money |
| --- | --- | --- | --- | --- |
| 3.2 ccache, saved from `master` | ~26 min (measured) | small | low | free |
| 3.1 Version in one file | ~5.5 min more (measured) | small | low | free |
| 3.3 Rust cache that hits | ~10 min | small | low | free |
| 3.4 No Rust rebuild in `build.ps1` | ~4 min | small | low | free |
| 3.5 `master` runs finish | enables 3.2–3.3 | tiny | none | free |
| 3.6 Path filters | 62 → <1 min for docs | small | low | free |
| 3.7 Driver tests in parallel | ~3.3 min | tiny | none | free |
| 3.9 `ctest -j4` | ~2 min (measured) | tiny | low–medium | free |
| 3.14 No `build-deps` checkout | ~2 min | small | low | free |
| 3.10 Pin MSYS2 | ~0.7 min | small | low | free |
| 3.11 Parallel jobs | ~10 min cold, ~3 min Rust | medium | low | free |
| 3.13 Release reuses caches, skips re-testing | ~35–50 min per release (with tier 1) | small | low | free |
| 3.15 Duplicate test compiles | 2–4 min cold | small–medium | low–medium | free |
| 3.12 Host output cache | 3–5 min on Rust-only | medium | medium | free |
| 3.16 8/16-core runners | ~half of cold builds | tiny | none | ~$0.38–$0.70 per run |
| 3.17 Owner's PC runner | down to 3–5 min | medium | **high** unless fenced | free |

**Tier 1, one PR:** 3.1, 3.2, 3.3, 3.4, 3.5, 3.6, 3.7, 3.8, 3.9 (they passed with `-j4` in the
experiment) and 3.14. Also make pull requests stop saving caches (part of 3.2 and 3.3), which
brings the cache footprint from 9.5 GB to about 1.5 GB (MSYS2 225 MB, npm 63 MB, Rust ~770 MB,
ccache ~80 MB per kept entry). It needs the small CMake and C++ change for 3.1 and one line in
`build.ps1`; everything else is workflow YAML. Since releases call the same reusable workflow,
they get the same caches with no change to `release.yml`: **a release drops from ~1 hour to
~12–13 minutes in tier 1.** If 3.1 has to wait, ccache alone still brings a small C++ change to
~13–14 minutes.

**Tier 2:** 3.11, 3.13 (skip re-testing in releases), 3.10, 3.15. Then decide on 3.12 with real
numbers.

**What I would not do:**

- **Unity builds (`CMAKE_UNITY_BUILD`).** They can cut a cold compile by a third, but this code was
  not written for them (anonymous namespaces, `static` helpers and macros in `.cpp` files would
  collide), and ccache already removes most of what they would save on warm runs.
- **Precompiled headers.** Modest gain with GCC, and they complicate ccache (it needs
  `sloppiness=pch_defines,time_macros` and care with `-include`).
- **A faster linker.** Linking takes seconds of the 33 minutes.
- **Lower installer compression.** Packing and compressing take ~25 s.
- **sccache or ccache with a remote backend (S3, GCS, Redis).** It costs money and a new secret,
  and GitHub's cache holds a ccache of this size for free once pull requests stop filling it.
- **A merge queue.** No branch protection to hang it on, and it doubles builds per merge.
- **Skipping tests to save time.** They are ~10 minutes of compile and ~3.5 minutes of run; with
  ccache and `-j4` they become cheap without losing them.

## 8. Clue (Android)

`build-apk.yml`, one `ubuntu-latest` job. Recent green runs: 4.2 min (manual release run
[47475590498](https://github.com/DanielD2G/Clue/actions/runs/47475590498)), 3.5 min (push to `main`
[47475195580](https://github.com/DanielD2G/Clue/actions/runs/47475195580)), 2.7 min (pull request
[47412372435](https://github.com/DanielD2G/Clue/actions/runs/47412372435)).

| Step (run 47475195580) | Seconds | Share |
| --- | ---: | ---: |
| Checkout, Java, Gradle setup (caches hit) | 9 | 4% |
| Android SDK packages | 10 | 5% |
| JVM tests | 23 | 11% |
| Build both variants | 141 | 67% |
| Check, upload | 4 | 2% |
| Gradle cache save (post step) | 20 | 10% |

Inside "Build both variants": the standard APK takes 102 s (Gradle start and configuration ~29 s,
`ndkBuild` for four ABIs ~14 s, javac ~17 s, `lintVitalAnalyze` ~14 s, R8 ~25 s); the game APK
then takes 38 s (lint again ~24 s, R8 ~7 s; native and Java are up to date).

Options, in order:

1. **Path filters.** Changes only to `site/**` (published by `pages.yml`), `docs/**` or `*.md`
   skip the APK build: ~3.5 min → ~10 s.
2. **Skip `lintVital` for the second variant** (`-x lintVitalNonRootRelease` on the game build;
   the two variants differ only in the merged manifest): ~24 s.
3. **Gradle build cache and configuration cache** (`org.gradle.caching=true`,
   `org.gradle.configuration-cache=true`; `setup-gradle` already saves the Gradle home from `main`):
   ~15–30 s on repeat builds.
4. **Build both variants in one Gradle invocation** (make the game category a product flavor):
   saves one Gradle start and configuration, ~10 s, at the cost of touching `build.gradle`.
5. **ABIs.** Four ABIs cost ~14 s; dropping `x86`/`armeabi-v7a` is a product decision, not a CI one.

Realistic: ~3.5 min → ~2.5 min per code change, ~10 s for docs/site-only, and a release stays
~3–4 min (it already builds once and creates the draft in the same job). The floor is ~1.5–2 min
(runner start, JDK, Gradle configuration, R8). 100x is not reachable except by skipping the build.

## 9. Questions for the owner

Answered on 5 December 2026: no paid runners, no self-hosted runner, cached releases with a
cold option kept (**cold_build**, `docs/clue/releasing.md`). The questions as asked:

1. **Paid larger runners?** An 8-core Windows runner (~$0.042/min) would roughly halve cold builds
   and cost about $0.38 per warm run. Worth it only if, after tier 1, cold builds are still
   common; my recommendation is to wait for tier 1 numbers.
2. **A self-hosted runner on your PC** for `master` and releases only (never pull requests), as a
   dedicated non-admin user, paused while you stream? It is the only way below ~6 minutes, and it
   brings real security and availability costs (section 3.17).
3. **Cold or cached releases?** Cached releases (master-written caches only) take ~12–13 min;
   fully cold releases take ~50 min. Recommendation: cached, with the cold option kept.

## 10. Results: what landed and what it measured

Measured on 5 December 2026, on GitHub's free `windows-2022` runners, after these pull requests:

| PR | What it did |
| --- | --- |
| [#21](https://github.com/DanielD2G/ClueHost/pull/21) | Tier 1: version stamped in one generated file (3.1), ccache saved from `master` (3.2), a Rust cache that hits (3.3), `build.ps1` builds with `--workspace` (3.4), `master` runs finish (3.5), docs-only changes skip the builds (3.6), driver tests in their own job (3.7), `cold` switches (3.8), `ctest --parallel 4` (3.9), no `build-deps` checkout (3.14), old caches pruned |
| [#22](https://github.com/DanielD2G/ClueHost/pull/22) | Releases skip the tests when CI on `master` already passed on the same commit (3.13) |
| [#23](https://github.com/DanielD2G/ClueHost/pull/23) | The Rust workspace builds in its own job beside the host (3.11), and the installer gets its payload as an RCDATA resource instead of a recompile |
| [#26](https://github.com/DanielD2G/ClueHost/pull/26) | Pull requests that touch only `ui/` skip the host's tests; building without the tests no longer changes the host's compile flags |
| [Clue#17](https://github.com/DanielD2G/Clue/pull/17) | Clue: docs/site-only changes skip the APK build, `main` builds finish, lint runs once |

### Before and after

Wall clock from the first job's start to the last job's end, so time spent queued behind another
run is not counted.

| Case | Before | After | Run |
| --- | ---: | ---: | --- |
| Docs-only change | 62 min | **12 s** (builds skipped) | [47500421379](https://github.com/DanielD2G/ClueHost/actions/runs/47500421379) |
| Small C++ change (one line in one `.cpp`) | 62 min | **6 min 52 s** | [47498050815](https://github.com/DanielD2G/ClueHost/actions/runs/47498050815) |
| Rust-only change (one line in `cluehost-app`), before #26 | 62 min | 7 min 44 s | [47498054432](https://github.com/DanielD2G/ClueHost/actions/runs/47498054432) |
| Rust-only change, after #26 | 62 min | **4 min 24 s** | [47499911644](https://github.com/DanielD2G/ClueHost/actions/runs/47499911644) |
| Push to `master` with warm caches | 62 min | **7 min 22 s** | [47497101033](https://github.com/DanielD2G/ClueHost/actions/runs/47497101033) |
| Cold build, empty caches (on `master`) | 62 min | **46 min 31 s** | [47491169275](https://github.com/DanielD2G/ClueHost/actions/runs/47491169275) |
| Release of a commit CI already built | 45–62 min | **~6 min** (estimated) | see below |

That is about 9x for a C++ change, about 14x for a change that touches only `ui/`, and docs-only
changes no longer build at all. The tier 2 estimate in the short answer was 7–9 minutes for code
changes; the measured runs land at or below its low end. In the `ui/`-only run the host job (3 min
43 s, now without its tests) and the driver tests (3 min 34 s) finish within half a minute of
each other, so skipping more of the host would not shorten it.

**Release.** No release has run since these changes (0.1.0 was built before them), and a test
release would create a real draft, so this number is derived, not measured. Every `master` CI
run already builds a new version (`0.1.0-ci.N`), so it compiles exactly what a release compiles:
the generated version file, the version resources, the Rust crates that read
`CLUEHOST_VERSION`, and the links. A release of a commit CI already tested also skips the host
tests (~75 s), the Rust tests (~27 s) and the driver tests (parallel), and adds the prepare and
draft jobs (~30 s): about 6 minutes, against 45–62 before. With **cold_build** ticked it takes
about as long as the cold row.

**Cold.** The cold host compile took 36 min 49 s on `master`, against 1820 s in the experiment
(section 4) and 1630 s in #21's own run of the same code. ccache adds little on a miss (it
compresses and stores 606 objects; the saved cache is 56 MiB), so most of the gap is the runner:
the same build has measured from 1463 s to 2209 s on different runners. Even cold, 216 of 822
compiles hit, because the tests compile some of the same sources as `sunshine` with the same flags.

### Where a warm run's time goes now

The `master` push with warm caches (run 47497101033). Three jobs run side by side. The host job is
the critical path:

| Host job step | Seconds |
| --- | ---: |
| Runner start, wait for the VHF package job | ~25 |
| Checkout and the submodules the build needs | 39 |
| Setup MSYS2 (double `pacman -Syuu` ~32 s, installing 106 packages from cache ~45 s) | 93 |
| Node, dotnet, downloads | ~20 |
| Build the host (configure 15 s, ccache hits, linking `sunshine` and ~200 test programs) | 81 |
| Host tests (`ctest --parallel 4`, 207 tests, 248 s of test time) | 75 |
| Wait for and download the Rust binaries | 7 |
| Build ClueHostSetup (stage, pack, embed, check) | 40 |
| Uploads and post steps | ~15 |

Beside it, the Rust job takes about 3 minutes and the driver tests about 3.7 minutes (one of them,
the install-safety and rollback test, alone takes ~3.5 minutes).

### What was not done, and why

- **Pin MSYS2 (3.10).** `update: false` would install the packages of the installer snapshot the
  pinned `setup-msys2` carries, from December 2025: a GCC and Boost a year older than what the
  code is built with today, whose package files may no longer be on the mirrors once the package
  cache misses. That is not worth ~30 s. A deliberate pin (a dated mirror) is possible, but it
  needs someone to own the updates.
- **Duplicate test compiles (3.15).** ccache already removes them within a run (the 216 hits in
  the cold build), so there is nothing left to save on warm runs and little on cold ones.
- **Cache the host's output for Rust-only changes (3.12).** It can't be done: every CI run builds
  a new version, which is compiled into `sunshine.exe` and its version resources, so a cached host
  from another run has the wrong version. #26 does what is possible instead: a `ui/`-only pull
  request skips building and running the host's tests.
- **A larger `ctest --parallel`.** Most of the remaining test time is a handful of 10–25 s
  regression tests; more parallelism would save ~30 s at the price of more contention between
  tests that already share the machine. Not done without a run that shows them stable.

One finding along the way: with `BUILD_TESTS=ON`, linking `Boost::log_setup` added
`BOOST_SERIALIZATION_*` definitions to every `sunshine` source, so a build without the tests (a
release whose commit CI tested, after #22) would have missed every ccache entry and rebuilt the
host from scratch. #26 makes the flags identical either way.

### The floor, and what money or a self-hosted runner would still buy

On free runners the floor for a code change is now about 6–7 minutes, set by fixed costs: a
Windows runner, checkout, MSYS2 (~1.5 min), configuring and linking (~1.5 min), the host tests
(~1.3 min) and the installer (~40 s). Compiling the change itself is seconds.

- **Larger paid runners (3.16).** They speed up what scales with cores: a cold build would drop
  from ~46 min to roughly 15–25 min on 8 or 16 cores. A warm run would gain about a minute (tests
  and linking), because runner start, checkout and MSYS2 don't get faster with cores. Not a large
  factor for everyday changes.
- **A self-hosted runner on the owner's PC (3.17).** It keeps MSYS2, the toolchains and the build
  folder between runs, so it skips the runner start, the checkout, MSYS2 and the cache restores, and
  builds incrementally. Rough estimate: 2–3 minutes for a warm code change (about 2.5–3x faster than
  now) and 10–15 minutes cold (about 3–4x). The security costs in 3.17 are unchanged: on a public
  repository it must never run pull requests.

The owner decided against both for now (no paid runners, no self-hosted runner).

### Clue

[Clue#17](https://github.com/DanielD2G/Clue/pull/17)'s own run took 2.7 min (building both
variants 111 s, JVM tests 18 s), at the low end of the 2.7–4.2 min of earlier runs; the second
variant no longer runs lint. Site, docs and Markdown-only changes no longer start the build. The
Gradle build and configuration caches (option 3 in section 8) were left for a separate change.
