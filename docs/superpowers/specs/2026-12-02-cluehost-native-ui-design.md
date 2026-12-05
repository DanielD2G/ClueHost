# ClueHost — native control app (design)

Date: 2026-12-02. Status: draft for approval.

## Intent

ClueHost inherits a web interface from Vibepollo (`confighttp`, HTTPS on the config port, a ~43k-line Vue frontend) with login, sessions, CSRF, API tokens, WebRTC streaming and integrations we don't use. We want:

1. **Take everything tied to the web server out of the host.** Less code in the process that does the streaming, less attack surface and fewer upstream pieces to maintain.
2. **A local desktop app, in Rust with GPUI, with the look of the Clue client**, covering only what we use.
3. **Fix in code the settings we have already measured** (latency thread of 2026-12-02), so they stop being options that can be overridden by accident.

The app is ours and runs on our PC: **there is no login**.

## What the app does

What gets used day to day, according to the user: PIN, video settings and adding apps. Maintenance (including updating) and logs are kept as well.

| Section | Contents |
|---|---|
| Pair | Large PIN field and device name. Opens on its own when a client asks to pair. List of paired devices, with unpair one or all. |
| Apps | List of apps from `apps.json`. Add, edit and delete by hand: name, executable, working directory and cover (local image). Reorder. |
| Video | A single card with the few video settings that get touched (see "Settings"). |
| Display | Its own card: virtual display and target monitor, resolution, Hz and HDR (see "Settings"). |
| Input | Its own card: keyboard, mouse, controller, controller type, rumble (see "Settings"). |
| Audio | Its own card: stream audio, device, mute the PC (see "Settings"). |
| Advanced | All other config keys, grouped, with controls generated from a schema. |
| Logs | Live log with level filter and search; export to file. |
| Maintenance | Installed version, restart the host, virtual display driver status (including the software rendering warning, WARP), check for and install updates. |

## Goals, non-goals and anti-goals

**Goals**
- Pairing, apps, video, logs and maintenance from the app, without a browser.
- Remove from the host `confighttp`, the web frontend, WebRTC, the login/sessions/CSRF/API tokens system and the host's tray.
- The measured settings become code defaults or constants.

**Non-goals**
- Steam, Playnite and Lutris integrations (they are removed).
- Browser streaming (WebRTC, removed).
- Remote administration or administration from another PC on the LAN.
- Multiple users, permissions or login.
- Translations: the app is in Spanish.
- Linux and macOS (ClueHost is Windows-only).

**Anti-goals** (it would be a failure even if it works)
- Any regression in stream latency or smoothness. The control channel doesn't touch the hot path and runs on normal or low priority threads.
- Being left at any point with no way to pair the tablet. The web is removed only once the app covers everything.
- Breaking compatibility with stock Moonlight, Artemis and Clue (`nvhttp` and the streaming protocol don't change).

## Constraints

- **The host runs as SYSTEM** in the user's session (`ClueHostService` → `tools/sunshinesvc.exe` → `sunshine.exe`). The virtual display only works that way. The app runs as the user, so they don't share memory: IPC is needed.
- `nvhttp` (pairing and streaming with Moonlight) doesn't depend on `confighttp` at runtime, except for `confighttp::apps_file_mutex()` (`src/nvhttp.cpp:3343`). Today the PIN comes in only through `POST /api/pin` (`src/confighttp.cpp:5111` → `nvhttp::pin`).
- The logic that writes and applies the config (`persist_config`, `confighttp.cpp:3510`; applying live or deferred depending on whether there is a stream, `confighttp.cpp:510` and `config.cpp:3356`) and the logic that saves apps live inside `confighttp.cpp`. They have to be moved into their own module before removing the server.
- There is already named pipe infrastructure with an SDDL security descriptor (`src/platform/windows/ipc/pipes.cpp`), used to talk to the display helper, which also runs as the user.
- `wait_for_ui_ready()` (`src/entry_handler.cpp:253`) waits for the config port at startup. It has to be removed or replaced.
- Toolchain: the host builds with MSYS2 UCRT64. The app builds with Rust (`rustup`, MSVC toolchain), which needs Visual Studio Build Tools with C++ and the Windows SDK. Rust isn't installed on the PC today.
- GPUI and `gpui-component` (longbridge) are under active development: an exact version is pinned (crates.io crate or git commit).

## Approaches considered

| Approach | What it is | For | Against |
|---|---|---|---|
| **A. GPUI app + new named pipe (chosen)** | The host exposes a JSON control channel over a named pipe with an ACL; the app (user process, in the tray) talks to it through there. The web server is removed. | Meets the goal of removing the web. Reuses the existing pipes. No HTTP, TLS, cookies or CSRF. | The pipe server and its protocol (~25 commands) have to be written. |
| B. GPUI app over the current HTTPS API | Login is disabled for `127.0.0.1` and the app uses the existing endpoints. | The app works sooner, without touching the host. | The whole web server stays alive and has to be maintained. Goes against the intent. |
| C. UI inside `sunshine.exe` | The UI runs in the host process. | No IPC. | It would run as SYSTEM: the file picker and the tray work as another user. It isn't Rust/GPUI. |

The user chose **A** on 2026-12-02.

## Design

### Processes

```
ClueHostService (SYSTEM)
  └─ sunshine.exe (SYSTEM, user's session)
       ├─ nvhttp / RTSP / stream        (unchanged)
       └─ control pipe server            (new, normal priority)
              ▲  \\.\pipe\ClueHost.Control  (line-delimited JSON)
              │
cluehost-app.exe (user, tray, starts with Windows)
```

### Control channel

- **Transport:** a named pipe, `\\.\pipe\ClueHost.Control`, with newline-separated JSON messages. It accepts several connections (for example, the app and a command-line tool).
- **Security:** SDDL that allows SYSTEM, Administrators and the console session's user. No network access: the pipe is created with `PIPE_REJECT_REMOTE_CLIENTS`.
- **Boundary rule (design decision):** any user program can open the pipe, so **the host, which runs as SYSTEM, never opens a file path sent by the client and never runs anything sent by the client**. Covers cross the pipe as bytes (PNG/JPEG, with a size cap) and the host saves them under a name it chooses. The log export is written by the app with the lines it receives. The update installer is downloaded and launched by the app. The executable of an app in `apps.json` is the exception that already exists today: the host launches it when a paired client asks for that app, same as with the web.
- **Messages:**
  - Request: `{"id": 1, "cmd": "pairing.submit_pin", "args": {...}}`.
  - Response: `{"id": 1, "ok": true, "result": {...}}` or `{"id": 1, "ok": false, "error": {"code": "...", "message": "..."}}`.
  - Event, without `id`: `{"event": "pairing.pin_required", "data": {...}}`.
- **Versioning:** `host.hello` returns the host version and the protocol version. The app warns if they don't match.
- **Commands** (initial list; the builder may adjust names):

| Area | Commands | Events |
|---|---|---|
| Host | `host.hello`, `host.status` (version, active stream, connected client), `host.restart` | `host.status_changed` |
| Pair | `pairing.pending` (a request is waiting for a PIN), `pairing.submit_pin(pin, name)`, `pairing.request_otp(passphrase, name)`, `clients.list`, `clients.unpair(uuid)`, `clients.unpair_all`, `clients.rename(uuid, name)` | `pairing.pin_required`, `clients.changed` |
| Apps | `apps.list`, `apps.save(app)` (add or edit), `apps.delete(uuid)`, `apps.reorder(uuids)`, `apps.set_cover(uuid, bytes_base64)`, `apps.get_cover(uuid)` | `apps.changed` |
| Settings | `settings.schema` (keys with type, options, range, default, group and whether they need a restart), `settings.get(keys?)`, `settings.set(values)` → returns what was applied already, what waits until the stream ends and what needs a restart. Used by Video, Display, Input, Audio and Advanced. | `settings.changed` |
| Devices | `devices.displays` (monitors and adapters to pick the target), `devices.audio_sinks` (audio outputs) | |
| Logs | `logs.tail(lines)`, `logs.subscribe(min_level)`, `logs.unsubscribe` | `logs.line` |
| Maintenance | `maintenance.status` (virtual display driver, WARP, ViGEm) | `maintenance.warning` |

- The host implementation calls `nvhttp::pin`, `nvhttp::request_otp`, `nvhttp::get_all_clients`, `nvhttp::unpair_client` and `nvhttp::erase_all_clients` directly, plus the config and apps module extracted from `confighttp.cpp`.

### Settings

**They become code defaults or constants** (today some are only in `C:\ClueHost\config\sunshine.conf`):

| Setting | Value | Treatment |
|---|---|---|
| `capture` | `ddx` | Default |
| `nvenc_split_encode` | `enabled` | Default |
| `nvenc_twopass` | `disabled` | Default |
| `frame_limiter_enable` | `disabled` | Default |
| `dd_use_sunshine_virtual_display_driver` | `enabled` | Default |
| NVENC minimum QP | enabled, HEVC 23 | Already the default; doesn't appear in the UI |
| High-priority input thread, FEC tuned to 4 blocks, DSCP, `captureTiming` | — | Already fixed code behavior |

"Default" means: the code starts with that value and the app doesn't show it, but `sunshine.conf` can still override it for an A/B test. Only the keys for things that no longer exist in ClueHost are removed from the parser: AMD, QSV, Linux, WebRTC, Steam/Playnite/Lutris and the web options (login, CSRF, `origin_web_ui_allowed`, tokens). **A key that appears in the installed `sunshine.conf` is never removed** (`C:\ClueHost\config\sunshine.conf`). The rest (audio, input, display, encoder fine-tuning) stays in the parser with its current default.

**The app's video card** (initial proposal): preferred codec (HEVC or AV1, via `hevc_mode` and `av1_mode`) and maximum bitrate (`max_bitrate`). Resolution, fps and bitrate for each session are still chosen by the client.

**Hand-built sections** (initial field proposal; the user may adjust it):

| Section | Keys |
|---|---|
| Display | `dd_configuration_option`, `output_name` and `adapter_name` (picked from `devices.displays`), `dd_resolution_option` + `dd_manual_resolution`, `dd_refresh_rate_option` + `dd_manual_refresh_rate`, `dd_hdr_option`, `dd_config_revert_on_disconnect` |
| Input | `keyboard`, `mouse`, `controller`, `gamepad`, `forward_rumble`, `dualsense_haptics_gain`, `native_pen_touch`, `high_resolution_scrolling` |
| Audio | `stream_audio`, `audio_sink` and `virtual_sink` (picked from `devices.audio_sinks`), `keep_sink_default`, `high_quality_audio` |

**Advanced:** all keys left in the parser that aren't in the sections above and aren't fixed, grouped as they are today in the web (advanced display, smoothness, advanced input, advanced audio, advanced video, network, host, files). Each control comes from `settings.schema`: toggle, number with a range, list of options or text. Keys that need a restart say so.

**The schema lives in the host**, next to the parser (`config.cpp`), and is served through `settings.schema`. That way the app and the host don't drift apart, and a new key shows up in Advanced without touching the app. The texts (name and description of each key, in Spanish) also come from the schema; they can start from the Spanish translations the web already has.

On save: `settings.set` writes `sunshine.conf` with the same merge that `PATCH /api/config` does today and applies it right away if there is no stream, or when the stream ends if there is one. The app shows which of the two happened.

### Apps

- Saved to `apps.json` with the same format and the same mutex as today.
- The cover is picked with the Windows file picker, in the app process (as the user). The app reads the image and sends it to the host as bytes; the host saves it in its covers folder.
- Clue's test apps (Photon, Noise, Bitrate Test) remain normal apps.

### Update

- **Source:** GitHub releases of `DanielD2G/ClueHost`. The app queries the public API (`/repos/DanielD2G/ClueHost/releases/latest`) and compares with the host version.
- **While there are no releases:** the section shows the installed version and "no published releases", without errors. Installing is done with `ClueHostSetup-<version>.exe` built from source, or with `tools/clue/install.sh` for development.
- **With releases:** the app downloads `ClueHostSetup-<version>.exe` from the release, checks the SHA-256 published in the release (`ClueHostSetup-<version>.exe.sha256`) and launches it itself with `--silent --launch`, elevated (UAC). The host isn't involved. The installer stops the service and the app, replaces the files in `C:\ClueHost` without touching `config\`, starts the service again and opens the app. It exits with 0, 3010 (a restart is needed) or 1603 (failed; the log is left in `%TEMP%\ClueHostSetup.log`). The full contract is in [`docs/clue/installer.md`](../../clue/installer.md).
- The CI pipeline that publishes releases is part of this work, but of the last stage.

### Tray and startup

- The host's tray (`src/system_tray.cpp`) is removed. The tray is provided by the app: open, status (stream active or not), restart the host, quit.
- The app starts at sign-in (an entry in `HKCU\...\Run` or a scheduled task). If the host isn't there, it shows "ClueHost isn't running" and retries.
- On `pairing.pin_required`, the app brings its window to the front on the Pair section, with the PIN field focused.
- **If the app isn't running when a client asks to pair:** the request stays pending in the host, as today, until Moonlight's timeout expires. On connecting, the app queries `pairing.pending` and, if there is one, opens Pair. Opening the app from the Start menu is enough to pair; the host's tray isn't needed.

### Look

The Clue launcher theme is carried over (`ClueClient/app/src/main/res/values/clue_launcher.xml` and `clue_theme.xml`):

| Token | Value |
|---|---|
| Background | `#0B0F14` |
| Surface (dialogs, panels) | `#151C27` |
| Card | `#1A2230` |
| Row | white at 8 % (`#14FFFFFF`) |
| Divider | white at 12 % (`#1FFFFFFF`) |
| Accent | `#7CC4FF` |
| Text / dim text | `#FFFFFF` / white at 70 % |
| Focus glow | `#E8F1FF` |
| Card radius | 14 px |

Pill-shaped buttons, medium-weight type, tall rows (52–60 px) and visible focus with a glow, same as in Clue. The app has to look like part of the same family.

### Where it lives

- App code: `ui/cluehost-app/` in the ClueHost repo, as a Cargo project independent of the CMake build.
- Packaging copies `cluehost-app.exe` next to `sunshine.exe` in `C:\ClueHost`. `tools/clue/install.sh` also builds and installs it.

## Stages

Each stage leaves everything working. The web stays available until stage 5.

1. **Base:** Rust toolchain, app with the Clue theme and the tray, pipe server with `host.*`, pairing and devices. Pairing can be done from the app.
2. **Settings:** config module extracted from `confighttp.cpp`, schema in the host, `settings.*` and `devices.*`, Video, Display, Input, Audio and Advanced sections, fixed defaults in code and removal of keys for things that no longer exist.
3. **Apps:** apps module extracted, `apps.*`.
4. **Logs and maintenance:** `logs.*`, `maintenance.*`, release check.
5. **Web cleanup:** remove `confighttp*`, the web frontend, login/sessions/CSRF/API tokens, the host's tray (including its calls from `nvhttp.cpp`) and `wait_for_ui_ready`. App autostart. Release pipeline in CI. The installer already exists: `ClueHostSetup.exe` ([`ui/cluehost-setup`](../../../ui/cluehost-setup), [`docs/clue/installer.md`](../../clue/installer.md)) installs the host, the service, the app with start at sign-in (`--background`), the drivers and the firewall,; the release pipeline (its own branch) builds it with `packaging/windows/clue-setup/build.ps1` and publishes it.
6. **Remove WebRTC:** `webrtc_stream` has hooks in `nvhttp.cpp`, `audio.cpp`, `audio_context.cpp`, `display_helper_integration.cpp`, `frame_limiter.cpp`, `config.cpp` and `power_action.cpp`, several on the hot path. It goes in its own stage, after stage 5, with its own measurement. The `nvhttp` and stream code can be edited; what doesn't change is the protocol with the clients.

## Measurement

- **When:** before merging stages 1, 5 and 6.
- **What:** alternating runs (A, B, A, B) of `sweep.sh 120 "forceh265 150000 165"` against the previous version. The host can't get worse on `hostLatency`, capture→complete or cadence.
- **Where:** the script is at `C:\Users\Daniel\Documents\Clue\ClueClient\tools\sweep.sh` (Clue repo). It needs the reference tablet connected over `adb` and running Clue. The agent can run it if the tablet is connected, as was done in the latency thread; if not, the user runs it.

## Builder's decisions

- Exact version of GPUI and `gpui-component`, and the app's internal structure.
- Final names of the pipe commands and error format.
- How the console user's SID is detected for the SDDL.
- ~~Release package format~~: resolved, it is `ClueHostSetup-<version>.exe` (Rust + GPUI, with the app's theme) with its `.sha256` next to it. How it gets published in the release is still to be decided.

## Changes

- **2026-12-03, stages 2–4:**
  - The app is in English (user's request), with the tone of the Clue client on Android.
  - No native title bar: the app draws its own (drag strip and minimize/maximize/close buttons).
  - The cleanup of the web UI parsers moves to stage 5, together with the rest of the web removal.
  - Logs are read by polling (`logs.read` with an offset), not through events.
  - Updates: only check for the latest release on GitHub and open its page; no download or install.
