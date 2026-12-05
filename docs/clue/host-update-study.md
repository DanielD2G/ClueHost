# Study: updating ClueHost from Clue with one tap

Date: 2026-12-04. Status: feasibility and design study, not implemented. Implementing the updater
waits until the new installer and the first release (`0.1.0`) exist.
Base: `origin/master` at `6d5cef54a` (host) and `origin/main` at `88e41407` of `DanielD2G/Clue` (client).

**Verdict:** it can be done, and the client side is small. The hard part is not the UI or the protocol: it is
that the PC runs new code as SYSTEM because a device on the network asked for it, with nobody
watching, and that it recovers on its own if something goes wrong. Before that, basic pieces are missing: releases, versioning,
signing, a silent installer, and fixing the permissions on `C:\ClueHost`.

---

## 1. What exists today

### 1.1 Three update checks, none of them installs anything

| Where | What it queries | What it does with the result |
|---|---|---|
| C++ host, `src/update.cpp:107-217` | `api.github.com/repos/<OWNER>/<REPO>/releases`, up to 10 pages. `OWNER/REPO` come from `cmake/prep/build_version.cmake:29-47` and default to **`Nonary/vibepollo`** | Tray notice ("New update available") with a link (`update.cpp:138-167`). Runs at startup, every `update_check_interval_seconds` (86400, `config.cpp:1139`) and 3 s after a stream starts. `update.cpp:245` says "update command removed". `asset_info_t` has a `sha256` field nobody uses (`update.h:19`) |
| Web UI, `src_assets/common/assets/web/utils/updates.ts:253-278` and `components/layout/UpdateNotice.vue:42-100` | `Nonary/Vibepollo` directly from the browser | Notice and link. The link is only allowed if it points to `github.com/Nonary/Vibepollo/releases/...`. The old UI (`web-legacy/`) does the same |
| Rust app, `ui/cluehost-app/src/maintenance/releases.rs:7` | `api.github.com/repos/DanielD2G/ClueHost/releases/latest` | "Update" chip and a button that opens the release page (`maintenance/mod.rs:623-662`). Since there are no releases, it shows "No releases published yet" |

Only the app points to the right repo. `DanielD2G/ClueHost` is public, is a fork of `Nonary/Vibepollo`, and
`gh release list` returns nothing. The same goes for `DanielD2G/Clue`.

### 1.2 Version, and what the client sees

- The version is resolved in `cmake/prep/build_version.cmake`: first `BUILD_VERSION`, then the tag from the
  environment, and finally the highest merged numeric tag. It requires strict `X.Y.Z` (lines 173-176).
  Today it yields **`2.24.0`**, a tag inherited from Vibepollo. The `releases.rs` tests assume `2026.12.x` versions.
  The decision for ClueHost is SemVer starting at `0.1.0` (see section 5).
- The app gets the real version over the pipe: `host.hello` and `maintenance.status`
  (`src/control/control_commands.cpp:63-69`, `control_maintenance.cpp:104-126`).
- **The client doesn't get it anywhere.** In `/serverinfo` (`src/nvhttp.cpp:4528-4760`), `appversion`
  is `7.1.431.-1` and `GfeVersion` is `3.23.0.74`: these are GameStream protocol constants (`nvhttp.h:54,59`).
  Also, Clue requires `appversion` to have exactly four integers (`NvHTTP.getServerAppVersionQuad`,
  `NvHTTP.java:852-866`, used by pairing), so another version can't go there.
- Today's extensions are optional fields in `/serverinfo` (`PowerActionVersion`, `SleepAllowed`,
  `VirtualDisplay*`, `Permission`...). The sensitive ones only appear over HTTPS with a paired client
  (`nvhttp.cpp:4556-4562`). Stateful features use versioned endpoints, such as `/power-actions/v1`.
  A stock client ignores fields it doesn't know and never calls those endpoints.
- `docs/clue/ROADMAP.md:3-10` says the host has to keep working with stock Moonlight, and that
  every improvement that needs the client is negotiated as an optional extension. `Clue/ClueClient/AGENTS.md:47-49`
  now says Clue only has to work with ClueHost. The two rules don't clash: the host negotiates,
  and Clue can assume the host is ClueHost.

### 1.3 How it is installed and updated today

- **`tools/clue/install.sh`** (MSYS bash, development install): builds the Rust app, stops
  `ClueHostService`, kills the processes, runs `cmake --install` for the `application` and `assets` components
  into `C:/ClueHost`, copies `sunshinesvc.exe`, `cluehost-app.exe` and `cluehostctl.exe`, and creates
  `config\sunshine.conf` (base port 57989) if it doesn't exist. **It doesn't install drivers**: it uses Apollo's.
  It doesn't restart the service, has no silent mode or version check, and doesn't roll back.
- **`tools/clue/setup-admin.ps1:21-40`** (once, as admin): firewall rules and
  `New-Service ClueHostService` with `C:\ClueHost\tools\sunshinesvc.exe` and `Manual` startup. On this PC the
  service is currently set to `Auto`, running as `LocalSystem`.
- **`tools/clue/switch.ps1`**: switches between `ApolloService` and `ClueHostService`.
- **Inherited installer** (`packaging/windows/`): a WiX MSI (`cmake/packaging/windows_wix.cmake`) plus a
  C# bootstrapper (`packaging/windows/bootstrapper/VibeshineInstaller.cs`, about 8,900 lines). It has a
  silent mode (`/quiet /qn /passive`), in-place MSI major upgrade, optional drivers
  (virtual display, VHF gamepad, usbip) as deferred actions, and exit codes 0, 3010, 1603, 1223 and
  3017. But it installs `ApolloService` in `%ProgramFiles%\Apollo`, with Vibepollo's upgrade GUID and
  branding. It doesn't work as-is for ClueHost; another session is redoing it (branch
  `feat/installer-redesign-40c64b`, no committed changes yet).

### 1.4 Service, process and pipe

- `ClueHostService` runs `tools/sunshinesvc.cpp`, the same wrapper as Apollo. Every 3 s it waits for a console
  session and launches `Sunshine.exe` with `CreateProcessAsUserW` in `winsta0\default`, as SYSTEM, inside
  a job with `KILL_ON_JOB_CLOSE` **and `BREAKAWAY_OK`** (lines 62-76 and 445-478). If the child dies it relaunches it
  with backoff; if it exits with `ERROR_SHUTDOWN_IN_PROGRESS`, the service stops.
- Inherited names remain: the host opens `"ApolloService"` in `src/entry_handler.cpp:157` and in
  `src/platform/windows/service_startup.h:43,91`, and the `sunshinesvc` service table also says
  `ApolloService`.
- The pipe `\\.\pipe\ClueHost.Control` is served by `sunshine.exe`
  (`src/platform/windows/control_pipe_server.cpp`), with `PIPE_REJECT_REMOTE_CLIENTS` and DACL
  `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x0012019B;;;<console user SID>)`. Commands: `host.*`,
  `pairing.*`, `clients.*`, `settings.*`, `apps.*`, `logs.read` and `maintenance.status`. `host.restart`
  ends the process and `sunshinesvc` relaunches it; there is no command to restart the service itself.
- The app (`ui/cluehost-app`) runs as the user and talks to the host over the pipe (`ui/cluehost-client`).
- **Boundary rule from the app design**
  (`docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md:89`): the host, which runs as SYSTEM,
  never opens a path or runs anything a client sends. The same spec (lines 147-152) says the app
  downloads the installer, verifies the SHA-256 published in the release and launches it with UAC. That design doesn't
  work for updating from the tablet: see section 3.

### 1.5 Per-device permissions: the PC sleep case

- Permissions are a `PERM` mask (`src/crypto.h:48-77`) stored per device in
  `sunshine_state.json`, under `named_devices[]`.
- Sleep is **not** a `PERM` bit: it is a separate field, `named_cert_t::allow_sleep`, with the comment
  "Separate administrator opt-in, never inferred from PERM" (`crypto.h:121`).
- But ClueHost changed pairing: **every new device gets `PERM::_all` and
  `allow_sleep = true`** (`nvhttp.cpp:4031-4035`). The reason is that the PIN already proves the user is at
  the PC.
- How it is checked (`src/power_action.cpp:37-126`, `nvhttp.cpp:4121-4150`):
  1. `GET /power-actions/v1`: requires a paired TLS identity and hands out a single-use token (64 hex).
  2. `POST /power-actions/v1/sleep?token=…`: checks, in order, POST, identity, `allow_sleep` (403),
     support (501), that there are no apps or sessions (409), and the token (which is consumed). It replies 202 and only
     then sleeps.
- On the web it is turned on or off with a toggle (`ClientSettingsEditor.vue:435-447`). The Rust app has no
  permission controls.
- That pattern (per-device flag, single-use token, only when the PC is idle, 202 before acting) is
  exactly what updating needs. The difference is that updating must **not** be granted
  automatically on pairing.

### 1.6 Signing and releases

- `.signpath/policies/Vibepollo/release-signing.yml` and `ci-windows.yml:106-135` configure SignPath with
  **Nonary**'s organization and project. They only sign if the `signpath_api_token` secret exists.
- `sign-release.yml` signs and creates a draft release in `${GITHUB_REPOSITORY}`. `daily-prerelease.yml` and
  `allocate-release-version.yml` only run in `Nonary/Vibepollo`. `ci-windows.yml` downloads dependencies from
  Nonary (`libvirtualdisplay`, symbols, TrueHDR) and **doesn't build the Rust app** (there is no cargo step).
- No release was ever published in `DanielD2G/ClueHost`. ClueHost has no code signing.

### 1.7 File permissions of the current install (finding)

```
C:\ClueHost                        NT AUTHORITY\Authenticated Users:(I)(M)  and  (I)(OI)(CI)(IO)(M)
C:\ClueHost\tools\sunshinesvc.exe  NT AUTHORITY\Authenticated Users:(I)(M)
```

`C:\ClueHost` hangs off `C:\`, so it inherits **Modify for any authenticated user**. Any
program running as Daniel can replace `sunshinesvc.exe` or `sunshine.exe`, which run as SYSTEM.
It can also touch `config\sunshine_state.json`, which stores the paired devices and their permissions.
Today this is already a local privilege escalation, and an updater running as SYSTEM can't rely on
that folder. **Fixing it is a prerequisite**: install to `C:\Program Files\ClueHost`, or set on
`C:\ClueHost` an ACL without inheritance (SYSTEM and Administrators with full control, Users with read and
execute). The configuration has to stay out of the user's write reach.

### 1.8 What matters about the Clue client

(The local `main` of `C:\Users\Daniel\Documents\Clue` is 47 commits behind `origin/main`; I read the new version.)

- Everything is Java with XML Views. There is no Compose and no Fragments.
- `ComputerManagerService` polls `serverinfo` every 1.5 s over HTTPS when paired. It marks the PC
  `OFFLINE` after 3 consecutive failures. If the PC goes down with the Library open, `AppView` shows
  `lost_connection` and closes (`AppView.java:224-249`). A host restart closes the Library in about 5 s
  unless it is handled separately.
- PC sleep is the exact template: the `action_sleep_pc` button in the Library's top bar
  (`activity_launcher.xml:158-173`), visible only if `getPowerActions()` says it is allowed; confirmation
  with a `StepOut`; if an app is open, it closes it first; it sends the POST only once; and it maps
  409/401/403/501 to messages.
- The host picker (`ui/HostPicker.java`) already has a transient state, "Waking…", with a
  90 s time limit (`markWaking`, `WAKE_TIMEOUT_MS`). It serves as a model for an "Updating…" state.
- Visual language: tokens from `clue_theme.xml` (background `#0A0B0D`, accent `#1A9FFF`, danger `#FF8A80`),
  `StepOut` for confirmations, the `clue_home_badge` pill, `SegmentedProgressView` with 4 animated
  segments, and the spec `docs/superpowers/specs/2026-12-03-clue-droiddeck-look.md`. There are no banners or
  snackbars: notices are Toasts.
- Clue doesn't update itself: it has no `REQUEST_INSTALL_PACKAGES`, no `PackageInstaller`, no FileProvider.
  `versionCode = 1` fixed, `targetSdk 36`, `minSdk 21`. It is distributed by sideload; CI builds the APKs and creates a
  release with a `v*` tag, but there are no tags yet. If `keystore.properties` is missing, CI signs with the
  debug key.

---

## 2. Proposed flow, end to end

### 2.1 Summary

```
 Tablet (Clue)                     PC: sunshine.exe (SYSTEM)                 cluehost-updater.exe (SYSTEM)        GitHub
 ─────────────                     ──────────────────────────                 ─────────────────────────────        ──────
                                    every 12 h: runs "updater check" ───────► queries releases, gets manifest ──► api.github.com
                                                                              verifies the signature, writes status.json
 serverinfo poll (1.5 s) ◄───────── ClueUpdateAvailable=0.2.0
 badge "Update available"
 taps Update → GET /clue-update/v1 ► permission, PC idle → token
 confirms → POST …/apply?token&version ► revalidates everything, logs who,
                                    writes request.json, launches the
                                    updater outside the job ────────────────► revalidates the release, downloads,
 progress (GET every 1 s) ◄──────── rereads status.json                       verifies SHA-256 and signature
                                                                              tells the host: "installing"
 "Restarting…" (host down)                                                    installer /quiet /upgrade
                                    (the installer stops the service,         waits for the exit code
                                     replaces binaries and starts it)         health check: pipe host.hello == 0.2.0
 PC ONLINE again ◄───────────────── new host reads last_result.json           on failure: reinstalls the previous version
 "Updated to 0.2.0"                                                       relaunches the desktop app as the user
```

### 2.2 Who detects the update

The **host**, never the client. It runs `cluehost-updater.exe check` at startup and every 12 h (with no active stream,
as `update.cpp` does today). The updater:

1. Reads `https://api.github.com/repos/DanielD2G/ClueHost/releases` (compiled-in constant, not configurable).
2. Takes the newest release from the channel chosen on the PC (stable or test).
3. Downloads the signed manifest `clue-release.json` and its signature, and verifies them (section 4).
4. Writes `status.json` to the protected folder `%ProgramData%\ClueHost\update\`.

Only a version whose manifest verified is announced. That way a fake release never even gets shown.
The web UI and `update.cpp` stop querying Nonary: they either read that same `status.json`, or are turned off. The desktop
app also reads it over the pipe (`update.status`), instead of querying GitHub on its own.

### 2.3 How the client is notified: negotiated extension

Two pieces, following the power actions pattern:

**a) New fields in `/serverinfo`, only over HTTPS with a paired client.** They ride for free on the 1.5 s
poll and are enough to draw the badge:

```xml
<ClueHostVersion>0.1.0</ClueHostVersion>
<ClueUpdateVersion>1</ClueUpdateVersion>          <!-- capability: the host understands /clue-update/v1 -->
<ClueUpdateAvailable>0.2.0</ClueUpdateAvailable> <!-- empty if up to date -->
<ClueUpdateState>idle</ClueUpdateState>
```

**b) Versioned endpoint `/clue-update/v1`** (HTTPS, paired client certificate; 404 on stock hosts):

- `GET /clue-update/v1` returns XML with `CurrentVersion`, `LatestVersion`, `Channel`, `NotesSummary`
  (short plain text, length-capped), `CheckedAt`, `State`, `Stage`, `Progress` (0-100), `LastResult`,
  `Allowed` (0/1), `BlockedReason` (`not_allowed`, `disabled`, `busy`, `needs_local_install`,
  `reboot_pending`, `client_too_old`) and, if `Allowed=1`, `UpdateToken` with `TokenLifetimeSeconds`.
- `POST /clue-update/v1/apply?token=…&version=0.2.0` returns 202 with `UpdateAccepted=1`. The version
  doesn't choose anything: it is an assertion ("update to what you showed me"). If it no longer matches the latest
  verified one, the host replies 409. Errors: 401 no identity, 403 no permission, 409 busy or version
  changed, 423 update in progress, 429 rate limit, 501 not supported.
- `POST /clue-update/v1/check?token=…` forces a new query (rate-limited). It goes over POST and
  with a token because the host rejects extra parameters on GETs (`NvHTTP.java:745-747`).

Stock Moonlight sees nothing new: the fields are unknown and it never calls the endpoint. Clue detects
the feature the same way as with sleep: if it gets a 404 or `ClueUpdateVersion` is missing, the feature doesn't exist.

### 2.4 Where Clue shows it

Following the DroidDeck language (no new screens):

1. **Host picker** (`HostPicker`): below the status, a second line in accent:
   "Update available · 0.2.0". During the update the status changes to **"Updating…"**, like
   "Waking…".
2. **Library top bar**: a 44 dp button next to `action_sleep_pc` (down-arrow icon,
   `clue_host_chip_bg` background), visible only when `ClueUpdateAvailable` is not empty. Plus an accent dot
   on the host chip. It is shown even if `Allowed=0`: when tapped, the `StepOut` explains "Allow updates for
   this device in ClueHost on the PC".
3. **Confirmation** (a `StepOut` that grows from the button, like `confirmSleep`): "Update ClueHost to
   0.2.0?", the current version, the notes summary, "The host restarts; about a minute", and the
   Cancel / **Update** buttons in accent. If a game is open: "Ends <game> first" (as sleep does). If the
   manifest requires a newer Clue: "Update Clue first" (section 6).
4. **Progress**: the same `StepOut` stays open with `SegmentedProgressView`, whose 4 segments match
   the 4 stages: **Downloading · Verifying · Installing · Restarting**. If it is closed, the progress continues in the
   picker ("Updating… 40%").
5. **Settings > Host Settings**: a "ClueHost" section with the version, the channel (read-only; changed on the
   PC), the last check, "Check now" and the result of the last update. And the host version in
   "View details".

### 2.5 What happens when Update is tapped, and how the client comes back

1. Clue calls `GET /clue-update/v1`. If `Allowed=0` or `BlockedReason` is not empty, it shows the reason.
2. On confirmation (and after closing the game if needed, as in `doSleep()`), it sends **a
   single** `POST …/apply`. It never retries it: the token is consumed.
3. While the host is up, Clue queries `GET /clue-update/v1` every 1 s and animates the stages.
4. When `State=installing` arrives, Clue enters a waiting state ("Updating…") that **suppresses**
   `AppView`'s `lost_connection`. It takes the Library to the picker with the row at "Updating…", calls
   `invalidateStateForComputer` to poll quickly, and sets a 5 min time limit.
5. When the PC is back `ONLINE`, Clue queries the endpoint again:
   - `LastResult=succeeded` and `CurrentVersion` equal to the requested one: "ClueHost updated to 0.2.0" and it
     reopens the Library.
   - `rolled_back`: "Update failed. ClueHost went back to 0.1.0" with the short reason.
   - `succeeded` with `reboot_pending`: "Updated. Restart the PC to finish" (Clue doesn't restart the PC).
   - If the time limit is reached: "The host hasn't come back. Check the PC". That is the case to
     avoid with the rollback.
6. Pairing survives because the installer keeps `config\` (certificates and
   `sunshine_state.json`). If it didn't, the tablet would lose the pairing. It is a mandatory
   installer test.

---

## 3. How the host updates itself

### 3.1 Designs compared

| | A. The desktop app downloads and launches the installer with UAC (current spec) | **B. Own Rust updater, launched by the host as SYSTEM, that runs the installer silently** | C. winget |
|---|---|---|---|
| Works with nobody at the PC | **No**: the UAC prompt appears on the secure desktop and someone has to accept it. Also the app has to be open | Yes | Partly: winget as SYSTEM is not officially supported; it is per-user (AppX package) |
| Who decides what runs | The app, as the user, from a folder the user can write to (file swap between verifying and running) | The updater, as SYSTEM, from a SYSTEM-only folder, with a key pinned in the binary | The `microsoft/winget-pkgs` manifest (installer hash) |
| Progress, health check, rollback | Nothing fine-grained | All custom | No: winget doesn't report progress or roll back |
| Test channel | Yes | Yes (prereleases) | Poor: every version goes through winget-pkgs PR review (hours or days) |
| Effort | Low, but doesn't meet the request | Medium | Low in code, high in process, and depends on third parties |
| New risk | Low | It is the component that needs the most care (section 4) | Trust in a third party |

Discarded: doing it inside `sunshinesvc` (C++; it would force networking and cryptography into the wrapper, and
it would replace itself), and a custom binary patch (the installer logic would have to be duplicated:
service, firewall, drivers).

**Recommendation: B.** The desktop app stops downloading: its Maintenance "Update" button calls
`update.apply` over the pipe, which follows the same path as the tablet. A (launching the installer by hand with UAC)
remains only as a manual fallback when someone is at the PC. The spec has to be updated
(`2026-12-02-cluehost-native-ui-design.md:147-152`). The boundary rule on line 89 is respected: the
client sends no code, paths or URLs, only an intent. The host runs a binary it installed
itself, and that binary only accepts what it verifies against a pinned key.

Variant of B, if the job causes trouble: register at install time a scheduled task "ClueHost Updater" as
SYSTEM, which the host triggers with `IRegisteredTask::Run`. It runs outside the service's process tree.
It adds one more piece; I would start with the direct launch.

### 3.2 Design B step by step

1. **Launch.** `sunshine.exe` copies `cluehost-updater.exe` from the install folder to
   `%ProgramData%\ClueHost\update\bin\`. That folder has an ACL for SYSTEM and Administrators only, and the copy
   is verified by hash against the original. Then it launches it with `CREATE_BREAKAWAY_FROM_JOB` and
   `CREATE_NO_WINDOW`. The `sunshinesvc` job already allows breaking away (`BREAKAWAY_OK`, `sunshinesvc.cpp:74-76`).
   Because it runs from a copy, the installer can replace the original updater while it runs, and
   the process survives when the installer stops the service.
2. **Exclusion.** The updater takes a lock (a `Global\` named mutex and a lock file) so that
   there is only one update at a time.
3. **Revalidation.** It doesn't trust `request.json` beyond the requested version: it queries the
   release again, downloads the manifest, verifies the signature and checks version, channel and that it isn't a downgrade.
4. **Download.** It downloads the installer to `%ProgramData%\ClueHost\update\staging\`. It computes the SHA-256 while
   downloading and compares it with the manifest's. Then it verifies Authenticode against the pinned signer (once
   there is code signing). The file is opened without write sharing between verification and execution.
5. **Final check.** It asks the host over the pipe (`host.status`) whether it is still idle: no stream, no
   held app, no pairing in progress. If it is busy, it aborts with `busy`.
6. **Notice.** It calls `update.prepare` over the pipe. The host marks `installing` (clients see it) and
   sends an event to the desktop app so it closes itself. If it doesn't close within 5 s, the installer
   kills it.
7. **Install.** It runs `ClueHostSetup-<ver>.exe /quiet /upgrade /norestart /log <path>` and waits up to
   10 min. The installer stops `ClueHostService` (which brings down `sunshine.exe` and its job), replaces the
   binaries, keeps `config\` and starts the service.
8. **Exit code.** 0 is success. 3010 is success with a pending restart. Anything else is failure and goes
   to rollback.
9. **Health check** (up to 120 s):
   - the service is `Running`;
   - the pipe answers `host.hello` with `version == target`;
   - the HTTPS port is listening;
   - and `sunshine.exe` doesn't restart within a 60 s window (no crash loop).

   If nobody is logged in, there is no `sunshine.exe`: the updater settles for the service being
   stable and marks `verified=partial`.
10. **Success.** It writes `last_result.json`, raises `max_installed_version`, caches the new
    installer (which will be the rollback next time) and deletes the one before it. It relaunches
    `cluehost-app.exe` in the user's session (`WTSQueryUserToken` and `CreateProcessAsUserW`; SYSTEM has
    `SeTcbPrivilege`) if it was open. The app shows a toast on the PC "ClueHost updated to X (requested
    by <device>)".
11. **Failure and rollback.** It runs the previous version's installer from the local cache, with
    `/quiet /allow-downgrade`. It repeats the health check and writes `rolled_back` with the reason. If the
    rollback also fails, it writes `failed_needs_attention` and leaves the service on Automatic, so that
    at least a Windows restart tries again. It never downloads anything to roll back: it only uses what
    was already on the PC.

The first update has no cached installer. That's why the new installer, when it installs, keeps a copy
of itself in `update\cache\` (or the updater copies the binaries folder before
installing). Without that, the first remote update has no rollback and should be done with someone at the PC.

### 3.3 Binaries in use, service and app

- `sunshine.exe`, `sunshinesvc.exe` and the WGC capture driver are released when the service stops.
  `cluehost-app.exe` closes on the pipe event and, if not, the installer kills it.
  `cluehost-updater.exe` runs from the copy in `update\bin\`.
- The installer has to leave `ClueHostService` on Automatic, with recovery actions (restart on
  failures 1 and 2). That way a service crash doesn't leave it down until someone goes to the PC.
- Before this, the leftover `ApolloService` references in the host have to be fixed. Otherwise, autostart and
  service control point to another service.

### 3.4 Drivers and Windows restart

- Today ClueHost ships no drivers of its own (it uses Apollo's), so the MVP doesn't touch them.
- When the new installer includes them, the manifest declares each driver's version. The installer
  only touches the ones that changed (`pnputil /add-driver /install` as SYSTEM is silent if the publisher's
  certificate is already in `TrustedPublisher`, which is added on the first install, with someone at the PC).
- An IddCx driver in use may require a restart. Then the installer returns 3010, the host reports
  `reboot_pending` and Clue shows "Restart the PC to finish". **The updater never restarts Windows.**
  A remote restart would be another power action with its own permission, outside this study.
- MVP: if the manifest marks `drivers_changed` or `remote_update: false`, the host reports
  `needs_local_install` and Clue says "This update must be installed at the PC".

### 3.5 Active stream or open game

The same policy as sleep: **only when the PC is idle** (`activity_t::busy()` from `power_action.cpp:30-32`:
app, sessions, RTSP, capture, WebRTC). Clue offers "End game and update", which closes the app first. If
someone starts a stream between the `apply` and the install, step 5 aborts. The periodic check
doesn't run during a stream either.

### 3.6 What the new installer needs (branch `installer-redesign`)

| Requirement | Detail |
|---|---|
| Silent mode | `/quiet`: no UI, no prompts, no restart (`/norestart` implied), with `/log <path>` |
| In-place update | Detects the existing install (path in `HKLM\SOFTWARE\ClueHost\InstallPath`), stops the service, replaces binaries, **keeps `config\`** (credentials, `sunshine_state.json`, `apps.json`, cover art) and the logs, and starts the service. Reinstalling the same version works as a repair |
| Downgrade only when explicit | Without `/allow-downgrade`, it refuses to install a lower version (custom code). With the flag, it allows rollback |
| Exit codes | 0 success; 3010 success with restart; 1602/1223 cancelled; 1603 fatal error; 1618 another install in progress; a custom one for "newer version installed". If it is an MSI, the standard ones are enough |
| ACL | Install folder and `config\` without inheritance from `C:\` (see 1.7). Creates `%ProgramData%\ClueHost\update\` with an ACL for SYSTEM and Administrators only |
| Service | `ClueHostService` on Automatic, with recovery actions and the updated path |
| Drivers | Only those that change. `/skip-drivers` for the MVP remote mode. Reports 3010 if a driver is left pending |
| Self-contained | Downloads nothing during install: only what was verified is run |
| Registered version | Writes `HKLM\SOFTWARE\ClueHost\Version`, which is the source for the updater |
| Includes | `cluehost-updater.exe` (with the public key inside) and a copy of itself for the rollback cache |
| Signed | Authenticode once signing exists. Stable name: `ClueHostSetup-<version>.exe` |
| Doesn't relaunch the app | As SYSTEM it can't open it in the user's session: the updater does that |

If the new installer is an MSI, rollback means reinstalling the previous MSI from the cache (the MSI
blocks downgrades unless allowed in `MajorUpgrade`). If it is a custom installer that copies files,
restoring a copy of the folder can also work. Either one works if it meets the table.

---

## 4. Security

### 4.1 What is being protected

The ability to run code as SYSTEM on Daniel's PC. Whoever controls the update chain
controls the PC.

### 4.2 Threat model

| # | Attacker | What they try | Defense |
|---|---|---|---|
| T1 | Someone on the LAN, not paired | Trigger an update or inject an installer | The endpoint only answers over HTTPS with a paired client certificate; the update fields don't appear in `serverinfo` over HTTP; the client can't send a URL or file |
| T2 | Stolen or compromised paired tablet | Install something of its own or force updates | It can't choose what gets installed: only "the latest verified version". It needs `allow_update` (off by default, turned on at the PC). Rate limit, only when the PC is idle, logging. The worst it can do is install the newest official version |
| T3 | Man in the middle between the PC and GitHub (Wi-Fi, DNS, proxy) | Serve a modified installer | TLS with system validation, allowed hosts (`api.github.com`, `github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`) and, above all, **manifest signature with a pinned key**: even if they break TLS, they can't sign |
| T4 | Compromised GitHub account or repo | Publish a malicious release or replace an asset | The key that signs the manifest **doesn't live on GitHub** (section 4.4). The SHA-256 proposed by the current spec, written in the release body, is no help against this: the same account controls it |
| T5 | Unprivileged local process on the PC | Swap the installer between verification and execution; plant DLLs; edit `sunshine_state.json` to grant itself `allow_update` | `update\` and install folders for SYSTEM and Administrators only (today this is **not** the case, see 1.7); the file is opened without write sharing; `SetDefaultDllDirectories` in the updater; the installer runs from a protected folder |
| T6 | Anyone with an old signed installer | Downgrade to a version with a known flaw | Manifest version greater than the installed one **and** greater than `max_installed_version` (stored SYSTEM-only); rollback only uses the local cache |
| T7 | Replay | Resend a captured `apply` | Single-use, short-lived token bound to the TLS identity; also TLS prevents capturing it |
| T8 | Nuisance or denial of service | Request updates in a loop, or one in the middle of a game | Only when the PC is idle; at most one update every 10 min; after 2 consecutive rollbacks of the same version, it isn't retried automatically |
| T9 | The updater itself | A bug parsing JSON, XML or the file as SYSTEM | Rust, small code, no decompression (it runs a signed installer), size limits, and the manifest JSON is parsed **after** verifying the signature |

### 4.3 Defenses, concretely

1. **Fixed origin.** The owner and repo are compiled into the updater (`DanielD2G/ClueHost`), with no
   configuration option in release builds. `SUNSHINE_REPO_OWNER` and
   `SUNSHINE_REPO_NAME` in CMake have to be fixed, or no longer used.
2. **Signed manifest** (`clue-release.json` and `clue-release.json.sig`), signed with Ed25519 (minisign
   format or custom). The public key goes inside `cluehost-updater.exe` and it accepts two keys so
   they can be rotated. Contents:

   ```json
   {
     "product": "ClueHost", "version": "0.2.0", "channel": "stable",
     "released_at": "2026-12-09T18:00:00Z",
     "min_from_version": "0.1.0", "min_client_version": "0.3.0",
     "remote_update": true, "drivers_changed": false,
     "files": [{ "name": "ClueHostSetup-0.2.0.exe", "size": 48123456,
                 "sha256": "…", "authenticode_thumbprint": "…" }]
   }
   ```

   Verification is: valid signature, `product` equal to ClueHost, `version` equal to the release tag,
   channel allowed on the PC, version greater than the installed one and than the historical maximum,
   `min_from_version` less than or equal to the installed one, and then the file's size and SHA-256.
3. **Authenticode** for the installer (once code signing exists): `WinVerifyTrust` and the signing
   certificate compared against a pinned one. It is a second layer and also avoids SmartScreen on manual
   installs.
4. **Provenance (later phase).** GitHub artifact attestations (Sigstore, free on public
   repos) to prove the binary came from the `DanielD2G/ClueHost` workflow. Useful for auditing with
   `gh attestation verify`; verifying it inside the updater is optional.
5. **The client never chooses.** The `apply` carries only the token and the version the user saw, and the version
   can only **match** the one the host already verified. There is no URL, path, file
   or argument parameter.
6. **Explicit per-device permission.** A new field, `named_cert_t::allow_update`, next to
   `allow_sleep`, **`false` by default and not granted on pairing** (unlike
   `nvhttp.cpp:4031-4035`). It can only be changed from the PC:
   - in the app, when pairing finishes, a checkbox "Allow this device to install ClueHost updates",
     unchecked (Daniel is already at the PC to enter the PIN);
   - and on the app's devices page and in the web UI.

   No network endpoint can change it. There is also a global switch, `remote_update_enabled`
   (off by default), and the channel (`update_channel`), both PC-only.
7. **Single-use token**, same as sleep: 64 hex, 60 s lifetime, bound to the certificate UUID, consumed
   on `apply`.
8. **Logging.** Every request and every result are recorded in:
   - the host log;
   - `%ProgramData%\ClueHost\update\history.jsonl` (SYSTEM only), with date, device name, UUID,
     certificate fingerprint, IP, source and target version, hashes, result and duration;
   - and the Windows event log (Application, source ClueHost).

   The app shows it in Maintenance and notifies with a toast on the PC.
9. **Folders.** `update\{bin,staging,cache}` and the install folder, for SYSTEM and
   Administrators only. Never the user's `%TEMP%`.

### 4.4 If the repo or the release account is compromised

- **The manifest signing key lives outside GitHub**: on Daniel's PC, encrypted, with an offline
  backup, or better on a hardware key. Signing is a manual step (`cluehost-release sign`)
  after CI publishes the draft. With that, an attacker with the GitHub account can publish
  releases, but no host accepts them.
- If the key were in an Actions secret, compromising the account would equal SYSTEM on Daniel's
  PC the next time he taps Update. If that is chosen for convenience, at least use an
  `environment` with a required reviewer, protected tags and 2FA with a physical key. But the recommendation is the
  offline key.
- **Revocation:** the updater accepts two public keys. If one is lost, a release signed with the
  other can remove it. If both are lost, a manual reinstall at the PC is needed.
- That updating is never automatic (it always takes a tap on an authorized device)
  limits the damage: a malicious release doesn't install itself, even if it passes the signature check.

### 4.5 Risks that remain even with all that

1. **Signed doesn't mean healthy.** An official version with a bug or a vulnerability installs all the same.
   Rollback covers "doesn't start", but not "starts and misbehaves".
2. **Theft of the signing key.** If the PC where signing happens is compromised, the attacker already has the PC: the
   new risk is small, but it exists.
3. **The updater is new attack surface as SYSTEM.** That's why it has to be small, in Rust, and reviewed.
4. **Local escalation through the pipe.** If the pipe gains `update.apply`, any user process can
   request an update. It can only install the newest official version, so it is acceptable, but
   it should also require the global switch.
5. **A paired tablet with `allow_update` can force** official updates at inconvenient
   moments (only when the PC is idle).
6. **Rollback doesn't undo everything**: it doesn't undo installed drivers or configuration migrations. If
   a version migrates `sunshine.conf` or `sunshine_state.json`, the installer has to save a copy
   first.
7. **Being left without a host far from the PC.** If both the installer and the rollback fail, Daniel loses
   streaming until he gets to the PC. It is reduced by the health check, the test channel and the MVP without
   drivers; it doesn't go away.
8. **Outside this study, but related:** pairing grants `PERM::_all` and `allow_sleep`, and
   today any local process can edit the binaries and the state (1.7). The latter has to be fixed
   before the updater.
9. GitHub as a dependency: the unauthenticated API allows 60 requests per hour per IP (more than enough
   every 12 h), and if GitHub doesn't respond there are no updates, with no other effect.

---

## 5. What is missing before it can be done

1. **Versioning (decided: SemVer, starting at `0.1.0`).** Tags `v0.1.0`; test-channel prereleases
   like `v0.2.0-beta.1`. It fits the `X.Y.Z[-pre]` that CMake requires. There is a catch: `0.1.0` is **lower**
   than the tags inherited from Vibepollo (`2.24.0`), so:
   - CI always has to pass `BUILD_VERSION` from the tag, and `build_version.cmake` has to stop
     taking "the highest merged numeric tag" (which today gives `2.24.0`): only ClueHost tags, or
     `0.0.0-dev` in local builds;
   - the PC reports `2.24.0` today, so any comparison (`releases.rs`, the updater) would see
     `0.1.0` as a downgrade. The first `0.1.0` release is installed by hand, and the updater's historical maximum
     (`max_installed_version`) starts from there;
   - the `releases.rs` tests, which today assume `2026.12.x` versions, switch to `0.x.y`.
2. **Expose the version to the client** (`ClueHostVersion` in `serverinfo` over HTTPS).
3. **Point the check to `DanielD2G/ClueHost`** and unify it: `update.cpp`, `updates.ts`,
   `UpdateNotice.vue` and `releases.rs` switch to reading a single source (the updater's `status.json`), or
   are turned off.
4. **Fix the service names**: the leftover `ApolloService` references, and the `sunshinesvc` table.
5. **Install ACL** (1.7) and a final path (`Program Files\ClueHost` or a hardened
   `C:\ClueHost`).
6. **New installer** with everything in table 3.6. This depends on the `installer-redesign` branch.
7. **ClueHost's own release pipeline**: a workflow on `v*` tags that builds the host (MSYS2), **the
   Rust app and updater (today there is no cargo in CI)** and the installer; that generates
   `clue-release.json` and the attestation (`actions/attest-build-provenance`); and that uploads everything to a
   **draft** release. Without the self-hosted runner or the Nonary dependencies that `ci-windows.yml` asks for, or
   replacing them.
8. **Signing:**
   - Ed25519 manifest key (mandatory): generate it, store it offline with a backup, and a
     command to sign and publish the draft.
   - Authenticode code signing (recommended, can wait): SignPath Foundation (free for open
     source, but you have to apply with your own project; the `.signpath/` policy is Nonary's) or
     Azure Artifact Signing (monthly fee, with identity validation and availability by country). Without
     Authenticode, the pinned ed25519 is enough for the updater; only the second layer and the
     SmartScreen warning on manual installs are lost.
9. **Channels:** stable for normal releases, test for prereleases. The manifest's `channel` field
   has to match the release type. The channel is chosen on the PC.
10. **Installer tests in CI:** install, update from the previous version and roll back on a
    `windows-latest` runner, checking that `config\` survives and that the service stays up. There is
    an inherited `tester-windows-installer.yml` that can serve as a base.

---

## 6. Along the way: announcing a new Clue (APK)

**The same mechanism works**, and it also solves a real problem. Since the protocol changes with paired PRs
in both repos, a host update may require a newer Clue. Proposal:

- The updater also queries the `DanielD2G/Clue` releases, with their own signed manifest
  (`versionCode`, `versionName`, variant, SHA-256 of each APK).
- `GET /clue-update/v1` adds `ClientLatestVersionCode`, `ClientLatestVersionName` and
  `MinClientVersionCode` (from the host manifest). Clue compares against `BuildConfig.VERSION_CODE`.
- If the tablet's Clue is older than the `min_client_version` of the host about to be installed, the
  confirmation says "Update Clue first" and offers to do it.
- **Download:** the tablet has internet, so the simplest thing is to download the APK directly from the GitHub
  release. Having the host act as a proxy (`GET /clue-update/v1/client.apk`, already verified) is only worth it if
  the tablet had no internet access.

**What Android allows:**

- **Permission** `REQUEST_INSTALL_PACKAGES` and the `PackageInstaller` API (session, write the APK, `commit`).
  The user has to enable "Install unknown apps" for Clue once.
- **Free integrity:** Android only accepts the update if the APK is signed with **the same
  key** as the installed one, and if the `versionCode` is higher. Therefore:
  - releases always have to be signed with the real key. Today CI falls back to the debug key if
    `keystore.properties` is missing: it has to be made mandatory for tags;
  - `versionCode` has to come from CI and grow with each release (today it is fixed at 1);
  - the APK of the installed variant has to be chosen (`standard` or `game`, which share `applicationId`).
- **No confirmation:** since Android 12 (API 31), with
  `SessionParams.setRequireUserAction(USER_ACTION_NOT_REQUIRED)`, an app that updates itself
  can install without asking, if it is the registered installer of its current version and has a
  recent `targetSdk` (36 qualifies). The first time (installed via adb or from the browser) Android asks for
  confirmation; after that it can be one tap or none. It is not guaranteed: it is a hint to the system,
  and layers like HyperOS may add their own scan. On Android below 12 it always asks for confirmation.
- **Google developer verification:** since September 30, 2026 it applies in Brazil,
  Indonesia, Singapore and Thailand, and Google announced it extends to all countries in 2027. Apps from
  unverified developers will need the advanced sideload flow or adb. There is an account type
  for hobbyists (up to 20 devices, no ID or payment). It is worth registering before it reaches
  Daniel's region.

---

## 7. Phases, effort, risks and recommendation

### 7.1 Phases

Approximate effort in working days with agents, not counting waiting on third parties (SignPath, Google).

| Phase | What | Effort | Depends on |
|---|---|---|---|
| **0. Foundations** | SemVer `0.1.0`, `BUILD_VERSION` from the tag and ignoring the inherited `2.x` tags; `ClueHostVersion` in `serverinfo`; check pointing to `DanielD2G/ClueHost` from a single source; service names; install ACL | 1-2 days | Nothing |
| **1. Releases** | Release workflow (host, Rust, installer); manifest; offline Ed25519 key and signing command; draft release; first `0.1.0` release installed by hand | 3-5 days | Installer with silent mode and in-place update (`installer-redesign` branch) |
| **2. MVP** | `cluehost-updater.exe` (check, apply, health check, rollback with cache); `/clue-update/v1` and the `serverinfo` fields; `allow_update` with a checkbox on pairing; `update.*` over the pipe and Maintenance using them; in Clue, badge, button, `StepOut` with 4 stages, "Updating…" in the picker and result | 6-9 days | Phases 0 and 1 |
| **3. Hardening** | Authenticode with pinned signer; attestations; history in the app and Event Log; test channel; drivers with 3010 and `reboot_pending`; install, update and rollback test in CI | 4-6 days | Code signing |
| **4. Clue (APK)** | Clue manifest, `min_client_version`, `PackageInstaller` with `USER_ACTION_NOT_REQUIRED`, `versionCode` from CI and mandatory signing | 3-4 days | Phase 2 |

### 7.2 MVP

- Stable channel only. Only when the PC is idle. Never drivers: a release with `drivers_changed` shows "Install
  at the PC". Never restarts Windows.
- Ed25519 manifest with an offline key as the only cryptographic barrier. Authenticode comes later.
- Per-device `allow_update`, off by default, turned on only at the PC, plus the global switch.
- Rollback with the previous installer from the cache, and health check over the pipe.
- Logging to `history.jsonl` and the host log.
- In Clue: button in the Library bar, confirmation, 4-stage progress, "Updating…" in the
  picker, result messages and a 5 min time limit.
- The first remote update, with someone at the PC, to test rollback live.

### 7.3 Main risks

1. **Security (the central one):** execution as SYSTEM through the update chain. Mitigated by the
   manifest signature with a key outside GitHub, the fixed origin, the explicit permission and the protected
   folders. Today the install folder is writable by the user, and that has to be fixed
   first.
2. **Leaving the PC without a host when far from it:** health check, rollback, service on Automatic
   with recovery, MVP without drivers and test channel.
3. **Losing the pairing** if the installer overwrites `config\`: it has to be a mandatory test.
4. **Old Clue against a new host:** `min_client_version` in the manifest.
5. **Dependency on the new installer:** without silent mode, in-place update and exit
   codes, there is nothing to launch.
6. **Vibepollo merges** that touch `update.cpp` or the workflows again: keeping ClueHost's code
   separate (the Rust updater and its own workflow) reduces conflicts.

### 7.4 Recommendation

Do it with design B, but in order: first the foundations (phase 0) and the release pipeline with a signed
manifest (phase 1), coordinating the 3.6 requirements with the installer session. Only after that, the
updater and the Clue UI. Without signed releases there is nothing to update, and with `C:\ClueHost`
writable by the user, an updater running as SYSTEM makes security worse instead of better.

---

## Short summary

- **Verdict:** feasible with an own Rust updater that the host launches as SYSTEM. It runs the
  new installer silently, checks health and rolls back on its own. The client only asks; it never chooses
  what gets installed.
- **Difficulty:** medium. About 15-25 working days with agents up to the hardened MVP. The heaviest parts are
  the release pipeline, the silent installer and the updater. On Clue it is little (it copies the PC sleep
  pattern).
- **Main risk:** running code as SYSTEM at the network's request. Covered by a manifest
  signed with an Ed25519 key outside GitHub, fixed origin, `allow_update` permission off by default and
  protected folders. What remains: an official version with bugs, and theft of the key.
- **Where to start:** phase 0. Fix the ACL of `C:\ClueHost` (today any user can replace
  binaries that run as SYSTEM), adopt SemVer `0.1.0` without the inherited `2.x` tags winning, expose `ClueHostVersion` and point the check to
  `DanielD2G/ClueHost`. In parallel, hand the 3.6 table to the installer session.
