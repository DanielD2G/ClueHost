# Study: turning the ClueHost launcher into a Playnite-style library

Date: 2026-12-04 · Branch: `feat/playnite-study-4bd7e7` (based on `origin/master` `0f226c53d`) · Status: **feasibility study, nothing implemented**.

## Decision (2026-12-04)

- **Our own integration, in Rust**, inside `ui/` (crate `cluehost-library` + page in `cluehost-app` + helpers `cluehost-launch` / `cluehost-optimize`).
- **No code, binaries or plugins are reused from Playnite**: only the architecture and the knowledge of where each store keeps its data. As a courtesy, the crate carries a `NOTICE` crediting Playnite (MIT) as a reference. **No GPL code is looked at** (Legendary, Heroic), nor AGPL.
- **Narrow exception in C++:** the host owns `apps.json` and the session lifecycle. It needs the `apps.sync` command and a startup hook that runs `cluehost-optimize revert-pending`. All the logic lives in Rust and the host only invokes it.
- `tools/playnite_launcher` and `steam_process_tracker` stay until the Rust helper replaces them; after that they are deleted along with the rest of Steam/Playnite in stage 5.
- This updates the "non-goal" in the native UI spec: the game library is now a goal, but in the app, not in the host.

## Verdict in 30 seconds

- **It is feasible, with medium difficulty.** 80 % of the value (*installed* games from all stores, with cover art, published to Clue and launchable) comes from reading local files and the registry. No store login is needed for that.
- **The hard part is not detecting, it is launching well.** Stores are launched with URIs (`steam://…`, `com.epicgames.launcher://…`) whose process exits immediately. The host has to follow the real game process to know when the session ended. Vibepollo already solved this for Steam and Playnite in C++; it has to be generalized.
- **"Optimal NVIDIA settings" is much more feasible than expected.** The NVIDIA App installed on this PC (11.0.9.585) runs a **local MCP server** (`http://127.0.0.1:13508/mcp`) with the tools `nvapp_client_get_applications` (lists games with their optimization state) and `nvapp_client_set_game_optimization` (applies *Recommended / Quality / Balanced / Performance / Revert*). That is: we can ask NVIDIA to apply **its** optimal settings, without writing a single game config file ourselves. Tested with The Witcher 3 ([§5.4](#54-real-test-with-the-witcher-3-2026-12-04)): it applies settings based on the active display's resolution, but **its `Revert` does not restore the previous settings**, so reverting needs our own backup.
- **The full library (games you own but have not installed) is the expensive and fragile part:** it requires OAuth/unofficial web APIs per store. I recommend leaving it out of the MVP.
- **Recommendation:** start with a Rust crate `cluehost-library` with Steam + Xbox + Epic (installed), a new `apps.sync` command in the host and the "Optimize with NVIDIA" button. MVP in ~3–4 weeks for one person. See [§8](#8-phases-effort-and-recommendation).

> **Watch out for an earlier decision:** the native UI spec (`docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md`) lists "Steam, Playnite and Lutris integrations (to be deleted)" as a **non-goal**, and the stage plan removes them from the schema and schedules them for deletion in stage 5. This study proposes reintroducing the concept, but **in the desktop app (Rust), not in the host**. Before deleting the Steam/Playnite C++ code in stage 5 this should be decided, because part of that code (process tracking) is exactly what is needed.

---

## 1. How `ui/cluehost-app` is built today

| Aspect | Current state |
|---|---|
| Workspace | `ui/Cargo.toml` with `cluehost-proto` (protocol), `cluehost-client` (tokio pipe client + `cluehostctl`), `cluehost-app` (the UI). |
| UI framework | **GPUI** via `gpui-kit = 0.12.0` (Zed's framework + components). Tray with `tray-icon`, HTTP with `ureq` (rustls), `image` PNG only. |
| Talks to the host | Local named pipe `\\.\pipe\ClueHost.Control`, **one JSON object per line** (`{id, cmd, args}` → `{id, ok, result|error}` + events `{event, data}`). Max line 4 MiB (for base64 covers). Protocol version 1. |
| Process | The app runs **as the logged-in user**; the host runs as a **SYSTEM** service (`ClueHostService`). This matters: everything that lives in `HKCU`, `%APPDATA%`, per-user Appx packages or the NVIDIA App is only properly visible from the app. |
| Library concept? | **Yes, visually.** The *Apps* page is already "a Steam-style library": a 280 px list with groups, filter, rows with cover, and on the right a hero + capsule + play bar (`apps/mod.rs`, vocabulary in `library.rs`, art in `art.rs`). There is even a "Steam" color in `art::Cover`. |
| App data | `apps.list`, `apps.save`, `apps.delete`, `apps.reorder`, `apps.get_cover`, `apps.set_cover`, event `apps.changed`. Each app: `{uuid, name, cmd, working_dir, has_cover, system}`. PNG/JPEG cover ≤ 2 MiB. |
| What it does **not** support | `apps.save` (host: `src/control/control_apps.cpp`) only accepts `name`, `cmd`, `working_dir`. There is no `detached`, `prep-cmd`, origin (store/ID), or "managed" flag. Elevated apps are rejected. |

**How it reaches Clue:** the host serves Moonlight/Clue the list from `C:\ClueHost\config\apps.json` (via `nvhttp`). Everything the desktop app saves with `apps.save` shows up in Clue. So the "streaming list" **already is** the natural output of a library: there is no need to invent a new channel to the Android client.

**Vibepollo legacy in the host (C++), currently turned off:**

- Steam: `src/steam_integration.*` (VDF parser, library scanning), `steam_auto_sync*`, `steam_artwork.*`, `steam_process_tracker.*`, `confighttp_steam.cpp`. It tags entries with `steam-managed`, `steam-id`, `steam-source`, `steam-install-dir`…
- Playnite: `src/platform/windows/playnite_*` + C# plugin `plugins/playnite/SunshinePlaynite` (exposes the Playnite library over a pipe) + `tools/playnite_launcher` (launches and **waits for the game process** by install folder, with focus and Lossless Scaling).
- Lutris (Linux, irrelevant).
- In the installed `sunshine.conf`: `steam_enabled = false`, `playnite_enabled = false`.

This is useful as a reference for *reconciliation* (managed vs manual entries) and *process tracking*, even if we do not use it as is.

---

## 2. Proposed architecture

```
ui/
  cluehost-library/        ← NEW crate with no UI, testable, Windows only
    src/model.rs           GameRecord, LaunchSpec, Source
    src/providers/{steam,xbox,epic,gog,ea,ubisoft,battlenet}.rs
    src/art.rs             cover resolution (local → CDN → SteamGridDB)
    src/nvidia.rs          NVIDIA App MCP client (optimization)
    src/cache.rs           %LOCALAPPDATA%\ClueHost\library\library.json
  cluehost-app/src/library_page/   ← NEW section (or extension of Apps)
  cluehost-proto / host    ← new command apps.sync
```

**Minimal model:**

```rust
pub struct GameRecord {
    pub source: Source,            // Steam, Xbox, Epic, Gog, Ea, Ubisoft, BattleNet, Manual
    pub store_id: String,          // appid, AUMID, AppName, gameId…
    pub name: String,
    pub installed: bool,
    pub install_dir: Option<PathBuf>,
    pub exe_hints: Vec<PathBuf>,   // to follow the real process
    pub launch: LaunchSpec,        // Uri(String) | Exe{path,args,cwd} | AppsFolder(AUMID)
    pub art: ArtRefs,              // cover 600x900, hero, logo (local paths or URLs)
}

pub trait LibraryProvider {
    fn source(&self) -> Source;
    fn is_present(&self) -> bool;                 // is the store installed?
    fn installed(&self) -> anyhow::Result<Vec<GameRecord>>;
}
```

**Flow:** the app scans on a background thread (on open + "Refresh" button + optionally `notify` on the manifests), shows the library grouped by store (the `group_header`s already exist) and the user picks what to publish to Clue (or "publish all installed").

**Host integration — new `apps.sync` command:**

```json
{"cmd":"apps.sync","args":{"source":"library","entries":[
  {"key":"steam:1649240","name":"Returnal","launch":{"uri":"steam://rungameid/1649240"},
   "install_dir":"C:\\…\\Returnal","exe_hints":["Returnal-Win64-Shipping.exe"]}]}}
```

- The host reconciles only entries with `library-managed: true` (add/remove/change), **never touches manual ones** or system ones, and emits a single `apps.changed`. It is the same pattern `steam_sync_policy.cpp` already uses.
- Covers keep using `apps.set_cover` (already exists, ≤ 2 MiB).
- Cheaper alternative: extend `apps.save` with `detached` and extra fields. Worse: N round trips, no removal of uninstalled games, no atomicity.

**Stream lifecycle (the critical point):** Sunshine/ClueHost ends the app when its `cmd` process exits. With `steam://rungameid/…` the process "exits" in milliseconds. Options:

1. `detached` + tracking of the real process (by `install_dir`/`exe_hints`, with startup and shutdown timeouts). This is what `tools/playnite_launcher` and `steam_process_tracker` do. **Recommended:** extract a generic "game watcher" from them in the host (or a Rust helper `cluehost-launch.exe` that the host runs as `cmd` and that exits when the game exits). The Rust helper is simpler to maintain next to the library and does not touch the stream's hot path.
2. Launch the `.exe` directly (without the store). Works for GOG/DRM-free games, **breaks** on Steam (DRM/overlay), EA, Ubisoft and Xbox. Fallback only.

---

## 3. Store by store

**Read-only** tests done on this PC on 2026-12-04:

| Store | Found on this PC |
|---|---|
| Steam | 2 libraries (`C:\Program Files (x86)\Steam`, `D:\SteamLibrary`), **20** `appmanifest_*.acf` (includes redistributables and SteamVR, they need filtering); local covers in `appcache\librarycache\<appid>\library_600x900.jpg`, `library_hero.jpg`, `logo.png` (694 folders). |
| Xbox / Game Pass | **3** games in `X:\XboxGames\*\Content\MicrosoftGame.config` (Flight Simulator 2024, Persona 5 Royal, Valor Mortis), the same 3 via `Get-AppxPackage` with `MicrosoftGame.config`. Gaming Services installed. |
| Epic | `LauncherInstalled.dat` exists but is empty (0 games), 0 `.item` manifests. |
| GOG | Not installed. |
| EA app | Not installed. |
| Ubisoft Connect | Installed, 0 games in `Launcher\Installs`. |
| Battle.net | Installed; **Diablo IV** detected via `Uninstall` keys (Publisher = Blizzard). `Agent\product.db` exists. |
| Playnite | Installed, with Steam/Epic/GOG/Xbox/Origin/Uplay/Battle.net/Humble plugins + the `SunshinePlaynite` connector. |

### 3.1 Summary

| Store | Installed (local) | Full library | Launch | Difficulty |
|---|---|---|---|---|
| **Steam** | `HKCU\Software\Valve\Steam\SteamPath` → `steamapps\libraryfolders.vdf` → `appmanifest_<id>.acf` (VDF). | Without login: `userdata\<id>\config\localconfig.vdf` has apps with playtime (not everything purchased). Full: Steam Web API `GetOwnedGames` with the user's API key + SteamID64 (public profile) or encrypted `licensecache` (no). | `steam://rungameid/<appid>` | **Low** |
| **Xbox / MS Store / Game Pass** | `Windows.Management.Deployment.PackageManager::FindPackagesForUser("")` + `MicrosoftGame.config` (GDK) or `AppxManifest.xml` (UWP); filter by having `MicrosoftGame.config` or being in `XboxGames`. AUMID = `PackageFamilyName!AppId`. | Xbox Live (titlehub) with XBL/XSTS auth: Microsoft OAuth, tokens that expire. The "not installed" Game Pass catalog requires that or the public catalog. | `explorer.exe shell:AppsFolder\<AUMID>` or `IApplicationActivationManager::ActivateApplication` (returns PID ✔). | **Medium** (WinRT + filtering non-games + protected `WindowsApps` folders) |
| **Epic** | `%ProgramData%\Epic\UnrealEngineLauncher\LauncherInstalled.dat` (JSON) + `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item` (JSON: `DisplayName`, `InstallLocation`, `LaunchExecutable`, `CatalogNamespace`, `CatalogItemId`, `AppName`). | Epic web API with OAuth (what Legendary/Heroic/Playnite do). Unofficial. | `com.epicgames.launcher://apps/<ns>%3A<itemId>%3A<appName>?action=launch&silent=true` | **Low** (installed) / **High** (library) |
| **GOG** | Playnite: `Uninstall\<id>_is1` keys with Publisher `GOG.com` + `goggame-<id>.info` (JSON with `playTasks`) in the folder. Alternative: `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\<gameId>`. | Playnite uses web login + account API. Offline: `%ProgramData%\GOG.com\Galaxy\storage\galaxy-2.0.db` (SQLite) holds the Galaxy library; undocumented format. | `GalaxyClient.exe /launchViaAutostart /gameId=<id> /command=runGame /path="<dir>"` or the `playTasks` exe (DRM-free). | **Low** (installed) / **Medium** (library via SQLite) |
| **EA app** | Registry `HKLM\SOFTWARE\WOW6432Node\Electronic Arts\<game>` / `EA Games\…` (`Install Dir`) + `__Installer\installerdata.xml` in the game folder (contentIDs); offer IDs in `%ProgramData%\EA Desktop\InstallData`. **Playnite has no EA plugin** in its official repo: there is no quality reference. | EA web API with login (fragile). | `link2ea://launchgame/<id>` or the old `origin2://game/launch?offerIds=…`; neither is documented, we have to test which one works in the current EA app. | **High** (undocumented IDs and URIs) |
| **Ubisoft Connect** | `HKLM\SOFTWARE\(WOW6432Node\)Ubisoft\Launcher\Installs\<id>` (`InstallDir`; the subkey name is the ID). | **Local, no login**: Playnite reads `…\Ubisoft Game Launcher\cache\configuration\configurations` (protobuf with embedded YAML) for names and library. | `uplay://launch/<id>` | **Medium** |
| **Battle.net** | `Uninstall` keys whose `UninstallString` matches `Battle\.net.*--uid=(…)`; fallback `%ProgramData%\Battle.net\Agent\product.db` (protobuf `InstalledProductInfo`), because some games do not create keys. Map uid → product code. | Blizzard web API with web login. | `"Battle.net.exe" --exec="launch <code>"` (this is what Playnite uses; the Diablo IV code should be `Fen`, to be confirmed). | **Medium** (hand-made code table) |
| Amazon Games | `%LOCALAPPDATA%\Amazon Games\Data\Games\Sql\GameInstallInfo.sqlite` | `GameProductInfo.sqlite` (local) | `amazon-games://play/<id>` | Low |
| itch.io | `%APPDATA%\itch\db\butler.db` (SQLite) | same | direct exe | Low |
| Manual / emulators | What "Add app" already does | — | exe | — |

### 3.2 Useful Rust crates

| Need | Crate | Comment |
|---|---|---|
| Steam (paths + VDF + manifests) | `steamlocate` 2.1 | Resolves `libraryfolders.vdf`, `appmanifest`, non-Steam shortcuts. MIT, maintained. |
| Ready-made multi-store scanner | — | None usable: `game-scanner` (MIT) has been abandoned since 2022 and `lib_game_detector` is AGPL. We have to write it. |
| Generic VDF | `keyvalues-parser` / `keyvalues-serde` | For `localconfig.vdf`, `loginusers.vdf`. |
| Registry | `winreg` | Already trivial; or `windows-sys`, which is already there. |
| Appx packages / activation | `windows` (features `Management_Deployment`, `ApplicationModel`, `Win32_UI_Shell`) | `PackageManager`, `IApplicationActivationManager`. It is the only new "heavy" dependency. |
| SQLite (GOG, Amazon, itch) | `rusqlite` (`bundled`) | |
| XML (`MicrosoftGame.config`, `installerdata.xml`) | `quick-xml` / `roxmltree` | |
| protobuf (Battle.net `product.db`) | `prost` | Requires rebuilding the `.proto`. Alternative: registry only. |
| Process tracking | `windows-sys` (`ToolHelp32`, `QueryFullProcessImageNameW`, Job objects) | The same thing `focus_utils.cpp` does. |
| MCP client (NVIDIA) | `ureq` + `serde_json` (already there) | It is 3 JSON-RPC POSTs; no MCP SDK needed. |

> The status and exact license of each crate are in [section 7](#7-licenses).

### 3.3 Port Playnite or reimplement?

**Reimplement, using Playnite as the specification.** Reasons:

- Playnite is C#/.NET Framework + WPF; its core (`Playnite.SDK`, `LibraryPlugin`, `GameMetadata`, LiteDB database) cannot be "ported" to Rust, it gets rewritten. The valuable part is **the details of each plugin** (which registry key, which manifest field, which "not a game" filter, which URI), and that fits in a few hundred lines of Rust per store.
- The installed-game detection part of each plugin is small (Steam, Epic, GOG, Ubisoft: ~200–400 lines of C#). The full-library part (OAuth, web API scraping) is most of the code and the part that breaks most; we do not want it in the MVP.
- Architecture to copy from Playnite: **one provider per store with a common interface**, **stable ID = (plugin, GameId)**, separation between *library provider* and *metadata provider*, and the rule of not deleting user-edited data on re-sync.

**Context:** Playnite itself is in transition. The GitHub plugin repo was archived on 2026-10-28, and Playnite 11 is an alpha rewrite whose Steam plugin, for now, only imports installed games, without linking an account. So not even Playnite considers "full library by login" a core piece. That reinforces starting with installed games.

**Optional shortcut:** if the user already has Playnite (this PC does), the host already knows how to import its library via the `SunshinePlaynite` connector. But that requires Playnite open, C#/.NET and Playnite 10 (the README warns that Playnite 11 changes the SDK). I do not recommend it as the main path; it could be an alternative importer later.

---

## 4. Metadata and art

| Source | What it provides | Access | License / terms |
|---|---|---|---|
| **Steam local cache** (`appcache\librarycache\<appid>\`) | `library_600x900.jpg` (vertical cover, fits the app's 132×176 capsules), `library_hero.jpg`, `logo.png`, `header.jpg` | Disk read, no network | Valve/publisher art. Local use to show the user their own library: the same use Steam makes. |
| **Steam CDN** | The same images by appid (`…/store_item_assets/steam/apps/<appid>/library_600x900.jpg`, hero 1920×620, `logo.png`) | No key | Same as above; do not redistribute. **Watch out:** many new games use a hashed folder (`…/apps/<appid>/<hash>/library_600x900.jpg`), so the fixed pattern does not always work: prefer the local cache or read the real path from the app/store data. |
| **Xbox package art** | `Square150x150Logo`, `StoreLogo`, splash from `MicrosoftGame.config`/`AppxManifest` | Disk | From the publisher, local use. Low quality for a vertical cover → supplement it. |
| **Epic / GOG / EA manifests** | Almost nothing local (Epic keeps art URLs in the web catalog) | — | — |
| **SteamGridDB** | Grids (600×900), heroes, logos, icons for **any** store, searchable by name or by Steam/GOG/Epic ID… | REST API with a **free per-user API key** | Community-uploaded art; service terms. The right thing is for **each user to enter their own key** (as Playnite does). |
| **IGDB** (Twitch) | Metadata: description, genres, date, covers | Twitch OAuth *client credentials* (client id + secret), 4 req/s | **Free only for non-commercial use**. Requires a secret → it cannot be embedded in an open source binary. Playnite solves this with its own proxy. |
| **PCGamingWiki** | Where each game's config file is, whether it supports HDR/ultrawide/frame cap, cross-store IDs | Public Cargo/MediaWiki API, no key | Content under a Creative Commons license (see §7). |

**Art recommendation:** Steam local → Steam CDN (if there is an appid) → Xbox package art → SteamGridDB (optional, with the user's key) → the generated capsule that already exists in `art.rs`. Convert to PNG/JPEG ≤ 2 MiB before `apps.set_cover` (the workspace's `image` currently only includes `png`; add `jpeg`).

---

## 5. Optimal graphics settings

### 5.1 Finding: the NVIDIA App already exposes this locally

On this PC, the **NVIDIA App 11.0.9.585** installs `NvAppMcpServer.exe` and publishes its descriptor in `%LOCALAPPDATA%\NVIDIA Corporation\NVIDIA app\McpServer\server.json`:

```json
{ "name": "nvidia-app", "http": "http://127.0.0.1:13508/mcp",
  "stdio": "C:\\Program Files\\NVIDIA Corporation\\NVIDIA App\\McpServer\\NvAppMcpServer.exe" }
```

It is an **MCP** server (Model Context Protocol, JSON-RPC over HTTP on localhost). `tools/list` returns 12 tools; the relevant ones:

| Tool | What it does | Read-only? |
|---|---|---|
| `nvapp_client_get_applications {game?, preset?}` | Lists the games the NVIDIA App detected with `opsSupported`, `belowMinimumSpec`, and per `ac`/`battery` profile: `currentState` (`UNOPTIMIZED`…), `availablePresets` and `unavailableReason`. | Yes |
| `nvapp_client_set_game_optimization {game, preset, powerSource?}` | Applies `Recommended` (NVIDIA's per-game recommendation), `Quality`, `Balanced`, `Performance` or `Revert` (back to defaults). | No (idempotent) |
| `nvapp_client_launch_application {game}` | Launches a detected game. | No |
| `nvapp_client_get_driver_status`, `…_release_notes` | Driver status. | Yes |
| `nvapp_overlay_*` | Recording, filters, stats overlay. | Mixed |

Actual result of `get_applications` here (read-only): **16 apps detected, 12 with OPS**. 10 have all 4 presets available (Assetto Corsa, League of Legends, Delta Force, The Thaumaturge, MSFS 2024, Armored Core VI, Diablo IV, The Witcher 3, Dragonsword Awakening, Sekiro). For Dragon's Dogma 2 and Clair Obscur it says *"the current game configuration is unavailable. Start and close the game…"*: NVIDIA needs the game to have been opened once so its config file exists.

Internally, NVIDIA downloads per game a table of configurations by GPU and resolution (`NvBackend\Recommendations\<game>\…\pops.pub.tsv`, from `wpc-download.gfe.nvidia.com`) and applies it with its own Lua scripts (`ini_parser_v1.lua`, `context_v1.lua`…) that edit the game's config file. **We do not need to reimplement any of that**: we request it over MCP.

**What is feasible with this:**

- In each game's detail view: a chip "NVIDIA: Optimized / Not optimized / Not supported", and an **"Apply NVIDIA optimal settings"** button (preset `Recommended`) with **"Revert"**.
- Option "apply `Recommended` before each stream" (idempotent).
- Game ↔ NVIDIA matching: by name (`game` is the name NVIDIA gives) cross-checked with the `InstallDirectory` the NVIDIA App keeps in `NvBackend\ApplicationStorage.json` (includes `Distributor`, `InstallDirectory`, `LaunchCmd`, `IsOpsSupported`). Matching by folder is more robust than by name (watch out: some names have broken encoding, e.g. "Sekiroâ¢").

**Limits and risks:**

- **Official feature but no public contract** (see §7): NVIDIA announced it in the NVIDIA App 11.0.9.565 notes ("AI Agent Support for MCP server"; enabled in *Settings > Features > AI Agents and App Connections*), but does not document the tools or give terms for third parties. It may change in any update. It has to be treated as *best effort*: detect `server.json`, try `initialize`, and hide the feature if it fails; if the user has it disabled, tell them where to enable it. There is no other public OPS API (NVIDIA treats it as its own per-game service).
- Requires the **NVIDIA App installed and running in the user's session**. This fits with the desktop app running as the user; the SYSTEM service should not call it.
- **Resolution matters.** OPS picks settings for the monitor's resolution. With streaming, the game runs on the virtual display at the client's (tablet's) resolution. If applied before that display exists, NVIDIA optimizes for the physical monitor. Plan: apply with the streaming display already active (session start hook) or pick the "target" resolution in the NVIDIA App. **This has to be tested**.
- NVIDIA GPUs only, and only games with OPS (thousands, but not all; 12 of 16 here). Xbox games with protected folders do show up (MSFS 2024 supports it).
- It touches game config files, but NVIDIA does it with its own logic and with `Revert`. The risk for us is low as long as we do not write configs ourselves.

### 5.2 Other routes (and why I would not pick them first)

| Route | What it allows | Risk / cost |
|---|---|---|
| **Driver profiles (DRS via NvAPI)** — what NVIDIA Profile Inspector uses | Driver-level settings per executable: fps limiter, V-Sync, low latency, DLSS override (preset/model), Smooth Motion, ReBAR. It does **not** change in-game settings (textures, shadows, RT). | Writes the driver's global database (`%ProgramData%\NVIDIA Corporation\Drs\nvdrsdb*.bin`). A mistake affects all games; a driver update can overwrite it. Requires backup + restore. Useful as a later phase for a "streaming profile" (e.g. frame cap = client fps). |
| **Writing the game's config file ourselves** (with PCGamingWiki paths) | Full control. | **High**: a different format per game (INI, JSON, XML, binary, registry), the game rewrites it on exit, Steam cloud sync can overwrite it, and we would have to maintain our own "optimal values" per GPU and resolution. Does not scale. Only for a handful of heavily played games. |
| **ClueHost's own presets** (e.g. "streaming mode": client's native resolution, fps cap = stream fps, HDR depending on client) | What matters most for the stream is not shadows but resolution/fps/HDR/latency. Much of that **the host already decides** (virtual display, HDR). | Low if limited to what the host already controls + DRS. |
| **GeForce Experience (legacy)** | The same as the NVIDIA App, through the internal `NvBackend` API (local HTTP with a token). | Discontinued in favor of the NVIDIA App; do not invest. |
| **AMD/Intel** | AMD Adrenalin has "HYPR-RX" and profiles, but no known equivalent local API. | Out of scope (ClueHost focuses on NVIDIA). |

### 5.3 Minimum viable settings plan

1. Read `server.json`; if it exists, a minimal MCP client (`initialize` → `notifications/initialized` → `tools/call`) with `ureq`. ~150 lines.
2. Show the OPS state per game (matching by `InstallDirectory`).
3. "Apply NVIDIA optimal settings" (`Recommended`) and "Revert" buttons; nothing automatic in the first version.
4. Verify with a game (e.g. The Witcher 3) that applying with the virtual display active gives the settings for the client's resolution.
5. Later, optional: "apply before each stream" and a DRS streaming profile.

### 5.4 Real test with The Witcher 3 (2026-12-04)

Done with the user's OK, with the game closed, and with a prior backup of `Documents\The Witcher 3`, of the install's `bin\config` and of `HKCU\Software\CD Projekt RED`. At the end the original file was restored, verified byte for byte (0 differences).

**What NVIDIA touches.** `set_game_optimization(Recommended)` wrote **a single game file**: `Documents\The Witcher 3\dx12user.settings`. It did not touch `user.settings` (DX11), nor the install's `.ini` files, nor the registry. It also updated its own state in `NvBackend\ApplicationState\<id>.json`. In that JSON it keeps an `Original` section with the 38 previous values and the applied `Tweak` (`Resolution 3840x2160`, slider position 16).

**What changed.** Only 2 keys, because the user's config was already close to the recommendation (RT, DLSS Performance, Frame Generation 2x):

| Key | Before | After Recommended |
|---|---|---|
| `[Viewport] Resolution` | `3040x1904` | `3840x2160` |
| `[Rendering/DRS] Enable` | (not present) | `false` |

**The resolution comes from the active display.** The real monitor is 3840x2160 at 120 Hz (Windows reports it as 2560x1440 because of 150 % scaling), and NVIDIA picked exactly that. The previous `3040x1904` **is almost certainly a tablet streaming resolution that got saved**: the problem this feature has to solve is already visible on this PC today.

**`Revert` does not restore your settings.** `set_game_optimization(Revert)` replied "restored the default settings" and rewrote the file, but **left `3840x2160` and `DRS Enable=false`**, and deleted the `Original` section from its state. That is: NVIDIA's `Revert` is no good for "going back to how it was". **Reverting has to be done with our own backup of the file.**

**Consequences for the design:**

1. **Our own backup is mandatory.** For Witcher 3 one file is enough. In general, the file NVIDIA touches can be discovered the first time, by comparing the candidate folders before and after applying, as in this test. For the general case, a preventive backup of the game's config folders is advisable.
2. **Apply with the streaming display already active.** Otherwise it optimizes for the physical monitor. It is still untested what NVIDIA picks when the virtual display and the monitor are both active.
3. **The alternative "re-apply Recommended when back on the monitor" works** and needs no backup: it leaves the game right for the monitor (it would have fixed the `3040x1904`). But it overwrites any manual tweak by the user, so it serves as a **plan B**: used when the backup is missing or the restore fails.

**Does NVIDIA say which file it will touch?** Not over MCP: `get_applications` gives no paths. Locally, each game ships *compiled* Lua scripts in `NvBackend\Recommendations\<game>\<hash>\wrappers\current_game.lua`. Sometimes the path can be read among the bytecode strings:

| Game | Path in the Lua |
|---|---|
| Dragon's Dogma 2 | `%game%\config.ini` |
| Diablo IV | `GSP_MYDOCUMENTS` + `Diablo IV\LocalPrefs.txt` |
| MSFS 2024 | `GSP_LOCAL_APPDATA` + `Packages\Microsoft.Limitless_8wekyb3d8bbwe\LocalCache\UserCfg.opt` |
| Armored Core VI | `GSP_APPDATA` + (path built at runtime, not readable) |
| The Witcher 3 | **does not appear** in any NvBackend file (not the Lua, not `.translation`, not `fingerprint.db`); it is built at runtime |

Parsing NVIDIA bytecode would be fragile and does not always work anyway. For Clue to **always** back up:

1. **First time per game (discovery):** preventive backup of small config files (for example < 2 MiB) in the candidate folders: `Documents\<game>`, `%APPDATA%`, `%LOCALAPPDATA%` (including `Packages\<PFN>\LocalCache` for Xbox), `Saved Games` and the install's `bin\config`. The preset is applied while watching those folders (`ReadDirectoryChangesW`, or comparing modification times as in this test) and the files NVIDIA touched are recorded. PCGamingWiki paths and the readable Lua strings help narrow down where to look.
2. **Subsequent times:** backup only of the learned files, stored in `%ProgramData%\ClueHost\optimize\<game>.json`. If after applying something outside that list turns out to be modified, it is added to the list and that session falls back to plan B (re-apply Recommended with the monitor active).

### 5.5 Proposed flow: optimize when playing in Clue and always revert

```
Clue: click on the game → host /launch
  1. prep-cmd "do" (as the user) → cluehost-optimize apply <game>
       a. if there is a pending journal from another session, revert first
       b. write the journal %ProgramData%\ClueHost\optimize\pending.json (with flush)
       c. back up the game's config files (discovered or candidates)
       d. with the virtual display already active: NVIDIA MCP Recommended
  2. launch the game through its store + follow the real process
End by any route (Clue exits the game, the user closes it, the network drops → timeout):
  3. close the game and wait for the process to exit (otherwise the game overwrites the config on exit)
  4. prep-cmd "undo" → cluehost-optimize revert
       restore the backups (temp file + MoveFileEx REPLACE_EXISTING|WRITE_THROUGH),
       verify the hash and only then delete the journal
  5. if the backup is missing or the restore fails: re-apply Recommended with the monitor active (plan B)
```

**"Always", even if the PC is turned off:** the journal is written **before** touching anything and the revert is idempotent. It is checked and reverted:

- when the session ends;
- **when the ClueHost service starts at boot**: restoring files does not need the NVIDIA App, so the service can do it before anyone plays locally;
- when the user logs in (the tray app), as a fallback;
- before each new launch.

**Accepted cost:** whatever the user changes in-game during the stream is lost on revert. In games that keep settings in Steam Cloud, the cloud may interfere.

---

## 6. Main risks

| Risk | Impact | Mitigation |
|---|---|---|
| Tracking the game process with store URIs (stream that ends instantly, or never ends) | High: breaks the experience in Clue | Launch helper with `install_dir`/`exe_hints`, timeouts, and reuse what was learned in `playnite_launcher`/`steam_process_tracker`. Test store by store. |
| Changing the host (C++) while other sessions touch it | Medium | Narrow change: `apps.sync` + fields in `apps.json`; nothing in the stream's hot path (anti-goal of the spec). |
| Reintroducing something the spec decided to delete | Medium (product) | Decide it explicitly; the library lives in the app, not in the host. |
| NVIDIA MCP API changes or disappears | Medium | *Feature detection*, degrade to "not available". |
| Store web APIs (full library) | High maintenance, ToS | Out of the MVP. If done, one store at a time and with explicit user login. |
| False positives (redistributables, tools, SteamVR, Store apps that are not games) | Low | Exclusion lists like Playnite's (Steamworks Redist `appid` 228980, `Tool` type, etc.). |
| Games that require elevation or have anti-cheat | Low–medium | The host already rejects elevated apps; always launch through the store. |

---

## 7. Licenses

See the verified table below. Summary of the criterion: **copying logic from Playnite and its plugins is legal (MIT) with attribution; copying code from GPL projects (Legendary, Heroic) is not**, only using them as protocol documentation.

| Component | License | Can it be reused in ClueHost? |
|---|---|---|
| **Playnite** (`JosefNemec/Playnite`, v10) | MIT | Yes, with the copyright notice. Playnite 11 (rewrite in a private repo, in **alpha**, new SDK incompatible with P10 plugins) promises the same license; its code would be published "probably with beta 2". |
| **Library plugins** (`JosefNemec/PlayniteExtensions`: Amazon, BattleNet, Epic, Gog, Humble, Itchio, Rockstar, Steam, Uplay, Xbox) | MIT | Yes, with attribution. Watch out: the GitHub repo has been **archived since 2026-10-28** and says it moved to Codeberg (`codeberg.org/CrowIsTaken/PlayniteExtensions`); I could not confirm that copy's license or who maintains it. Use the MIT GitHub copy as the reference. **There is no EA/Origin plugin** in that repo (the "OriginLibrary" installed here is a separate plugin). |
| Third-party Playnite plugins (HowLongToBeat, etc.) | Each has its own | Review one by one; we do not need them. |
| **Legendary** (Epic CLI) / **Heroic Games Launcher** | GPL-3.0 | **Do not copy code.** Reading them as documentation of the Epic/GOG protocol and reimplementing is fine. |
| `steamlocate` 2.1.1 | MIT | Yes |
| `keyvalues-parser` / `keyvalues-serde` 0.2.4 | MIT OR Apache-2.0 | Yes (now hosted on Codeberg) |
| `vdf-reader` 0.3.4 | MIT | Yes (alternative) |
| `new_vdf_parser` 1.0.0 | **LGPL-2.1** | Avoid (static linking in Rust complicates LGPL). |
| `lib_game_detector` 0.0.39 | **AGPL-3.0** | **Do not use.** |
| `game-scanner` 1.1.4 | MIT | Abandoned since 2022; reference only. |
| `windows` 0.101 | MIT OR Apache-2.0 | Yes |
| `rusqlite` 0.43 | MIT | Yes |
| `prost` 0.14 | Apache-2.0 | Yes |
| `steamgriddb_api` 0.3.1 | MIT OR Apache-2.0 | Old (2022); the API is simple, better our own client with `ureq`. |
| `nvapi` / `nvapi-sys` (Rust) | MIT | Abandoned (2018–2022), doubtful DRS coverage. |
| **NVAPI SDK** (`NVIDIA/nvapi`) | MIT | Yes: includes headers, `nvapi64.lib` and the DRS profile files (`NvApiDriverSettings.h/.c`). The implementation is provided by the installed driver. Our own bindings with `bindgen` if F6 happens. |
| NVIDIA Profile Inspector | MIT | Reference for DRS. |
| **NVIDIA App MCP** | No published terms | It is an official feature (NVIDIA App 11.0.9.565 release notes: "AI Agent Support for Model Context Protocol (MCP) server", which allows listing games, applying optimal settings and recording; enabled in *Settings > Features > AI Agents and App Connections*). But NVIDIA **does not publish tool names, protocol or terms for third parties**. Use it locally, with the user's consent and as an optional feature. |
| NVIDIA OPS as data | Proprietary, no public API | Do not download or redistribute the `pops` tables ourselves; only ask the NVIDIA App to apply them. |
| **SteamGridDB** | Free key per account; commercial use terms not verified | Each user enters their own key. |
| **IGDB** | Free **only for non-commercial use**; commercial use requires an agreement; needs a Twitch client secret | Optional, with the user's credentials. |
| **PCGamingWiki** | CC BY-NC-SA (version not verified) | Query at runtime with attribution; do not bundle its content. |
| Store art (Steam, Xbox) | From the publisher | Show it locally to the library owner; do not redistribute it. |

---

## 8. Phases, effort and recommendation

Effort in days for one person experienced in Rust/Windows (assisted), including tests.

| Phase | Content | Effort | Risk |
|---|---|---|---|
| **F0 — Decision and plumbing** | Decide that the library lives in the app; `apps.sync` command + `library-managed`/`source`/`store-id` flags in the host; empty `cluehost-library` crate with the model and tests. | 3–4 d | Low |
| **F1 — MVP** | Steam + Xbox + Epic (installed); local Steam covers / CDN / Xbox package; Library section in the app; "Publish to Clue"; launch helper that follows the process (start with Steam and Xbox, which give a PID or have an appid). | 8–12 d | Medium (launch) |
| **F2 — NVIDIA optimization** | MCP client, OPS state, Apply/Revert, test with virtual display. | 3–5 d | Medium (non-contractual API) |
| **F3 — Remaining installed stores** | GOG, Battle.net, Ubisoft, EA, Amazon; Battle.net code table; filters. | 8–10 d | Medium (EA, Battle.net) |
| **F4 — Metadata** | SteamGridDB with the user's key; description/genre (public Steam store API or PCGamingWiki); watch for changes with `notify`. | 4–6 d | Low |
| **F5 — Full library (not installed)** | GOG via `galaxy-2.0.db` (cheap), Steam via Web API with the user's key (cheap), then Epic/Xbox/EA/Ubisoft/Battle.net with OAuth (expensive and fragile). "Install" button that opens the store. | 3–6 weeks | High |
| **F6 — Streaming profiles** | DRS via NvAPI (frame cap, low latency, DLSS override) with backup/restore; our own presets. | 1–2 weeks | Medium–high |

**Useful MVP (F0+F1+F2): ~3–4 weeks.** Everything "installed" (F0–F4): ~6–8 weeks. Parity with Playnite on the full library: several months and ongoing maintenance.

**Recommendation:**

1. **Decide first** that this partially reverses the spec's "non-goal", and **do not delete yet** `tools/playnite_launcher` or `steam_process_tracker` in stage 5: they are the reference for process tracking.
2. Start with **F0 + Steam + Xbox**: they are the two stores with games on this PC, the easiest (Steam) and the one that adds most for a Game Pass user (Xbox), and together they validate the whole design: scan → publish → launch → session end.
3. Do **F2 (NVIDIA)** right after: it is cheap, a differentiator and does not depend on the other stores.
4. Leave the full library via OAuth for last, and only if there is real demand; the cheap substitute is GOG (SQLite) + Steam (Web API with the user's key).
