# The ClueHost installer

`ClueHostSetup-<version>.exe` installs ClueHost on a clean PC, ready to pair with Clue. Vibepollo is not needed. The code is in [`ui/cluehost-setup`](../../ui/cluehost-setup).

<p align="center">
  <img src="installer/screenshots/install.png" width="49%" alt="The install screen: the location, Start with Windows, and Install.">
  <img src="installer/screenshots/progress.png" width="49%" alt="Installing: a progress bar and five steps.">
</p>

## What it installs

| Piece | Where |
|---|---|
| The host (`sunshine.exe`, its DLLs, `tools\`, `assets\`) | `C:\ClueHost` by default |
| `ClueHostService` (display name `ClueHost`), automatic start, restarts if it crashes | Windows services |
| The desktop app (`cluehost-app.exe`), `cluehostctl.exe`, and the other ClueHost tools the build has (Xbox mode, the game library's launcher and optimizer, the updater) | the install folder |
| Start menu and desktop shortcuts | all users |
| Start with Windows: `cluehost-app.exe --background` waits in the tray | `HKLM\...\Run\ClueHost` |
| The virtual display driver with its Vulkan HDR layer, and the virtual gamepad driver (see [Drivers](#drivers)) | through the bundled driver scripts |
| Firewall rules for the host and its capture helper, Private networks | Windows Defender Firewall |
| `config\sunshine.conf` with ClueHost's defaults, only if there is none | `config\` |
| `uninstall.exe`, and an entry in **Installed apps** | the install folder, `HKLM\...\Uninstall\ClueHost` |
| `Version` and `InstallPath`, for the app and its updater; `GamepadCertificate` (see [Drivers](#drivers)) | `HKLM\SOFTWARE\ClueHost` |

The service runs the install folder's binaries as SYSTEM, so the folder doesn't inherit permissions from `C:\` (where Authenticated Users can modify). Every install sets them: SYSTEM and Administrators have full control, Users can read and run. `config\credentials` (the host's keys) is SYSTEM and Administrators only. The desktop app doesn't write to the folder.

### Drivers

Every driver ClueHost uses ships in the setup; nothing comes from Vibepollo. They install through `drivers\install-bundled-drivers.ps1` and each package's own `install.ps1`, the same scripts Vibepollo's MSI ran.

- **Virtual display** (Sunshine Virtual Display driver, from the pinned `libvirtualdisplay` release). Its catalog is signed with the producer's own certificate, `CN=Sunshine Virtual Display Release Signing`; the driver's script adds it to LocalMachine `Root` and `TrustedPublisher` without asking, as Vibepollo's MSI did, and its uninstall takes it out again.
- **Vulkan HDR layer**, for 64-bit and 32-bit games: `drivers\sunshine\vulkan-layer\VkLayer_sunshine_hdr.dll` and `VkLayer_sunshine_hdr_x86.dll`, registered under `HKLM\SOFTWARE\Khronos\Vulkan\ImplicitLayers` in the 64-bit and 32-bit registry views by the display driver's script.
- **Virtual gamepad** (VHF, pinned `libvirtualgamepad` package): gamepads, and also keyboard and mouse. Its catalog is signed with the producer's test certificate, `CN=Nonary Nightly VHF Gamepad Signing`, which Windows has to trust in `Root` and `TrustedPublisher` before it installs the driver. That trust is machine-wide and lasting, and could authorize other code signed with that key, so the package's script adds it only with consent for that exact thumbprint:
  - The **Virtual gamepad** switch on the install screen, off by default. It shows only when the certificate isn't trusted yet.
  - Silent: `--trust-gamepad-certificate <thumbprint>`, the `catalog_signer_thumbprint` in `drivers\vhf-gamepad\release-lock.json` (today `7F1868BF86698A8674F40E686B02C8C702BD3B88`). A silent install without it leaves the gamepad driver out. Once the certificate is trusted, updates install it with no switch.
  - Without the gamepad driver ClueHost still works: gamepads use ViGEmBus if the PC has it, and keyboard and mouse use `SendInput`.
  - The installer writes the thumbprint it had trusted to `HKLM\SOFTWARE\ClueHost\GamepadCertificate`. The package's own uninstall leaves the certificate trusted, so `uninstall.exe` takes it out of both stores.

Not shipped: **ViGEmBus** (upstream no longer bundles it, and the host uses the VHF gamepad first), **USB/IP** (only used with `gamepad = usbip_ds5`), and **SudoVDA** (the legacy display driver).

### Next to Vibepollo

Both stay installed. ClueHost has its own service (`ClueHostService`), folder, firewall rules and base port (**57989**; Vibepollo keeps 47989). Both use the same drivers. The driver scripts stop Vibepollo's service while they update a driver and start it again. If Vibepollo is installed, uninstalling ClueHost leaves the drivers alone.

### Updates

Running the installer over an existing install updates it:

- The service and the app stop, the files are replaced, and the service starts again.
- `config\` is never replaced: `sunshine.conf`, the paired devices, the certificates, `apps.json` and the covers stay. A key ClueHost needs and the file lacks is added at the end (today, `system_tray = disabled`).
- Files the previous version installed and this one doesn't are removed (`install-manifest.txt` lists them). Anything else in the folder stays.
- "Start with Windows" keeps its previous value.
- The same version installs again, as a repair. An older version over a newer one stops with 1638 unless `--allow-downgrade` is given.
- A `tools/clue/install.sh` install in `C:\ClueHost` is detected and upgraded in place. Files from Vibepollo's layout that ClueHost doesn't ship are removed (`scripts\`, `plugins\`, `drivers\sudovda\`, `tools\playnite-launcher.exe`, `tools\audio-info.exe`, `tools\dxgi-info.exe`). The service created by `setup-admin.ps1` is reconfigured, not duplicated. The per-user Run value and Start menu shortcut that `install.sh` adds for the app are removed, since the installer adds them for every user.
- A file that is still in use is renamed to `<file>.old` and deleted at the next restart.

## Screens

Four screens, one main action each. <kbd>Enter</kbd> presses it, <kbd>Esc</kbd> closes. The window can't be closed while it is working.

| Screen | Install | Uninstall |
|---|---|---|
| Start | Location (**Change**), **Start with Windows**, **Virtual gamepad** (only when its certificate needs consent), **Install** (or **Update**) | **Keep settings and paired devices**, **Remove** |
| Working | progress bar and five steps | the same steps, removing |
| Done | **Open ClueHost**, or **Restart now** when a driver needs it | **Close**, or **Restart now** |
| Failed | the error, **Open log**, **Close** | the same |

All the screens are in [`installer/screenshots`](installer/screenshots).

## Command line

```text
ClueHostSetup.exe [--silent] [--dir <folder>] [--no-autostart] [--launch] [--allow-downgrade]
                  [--trust-gamepad-certificate <thumbprint>] [--skip-drivers] [--log <file>]
uninstall.exe     [--silent] [--keep-config] [--log <file>]
ClueHostSetup.exe --uninstall ...   same as uninstall.exe
```

| Switch | What it does |
|---|---|
| `--silent` (also `/S`, `/silent`, `/quiet`, `/qn`) | No window. Progress goes to the log. |
| `--dir <folder>` | Install folder. Default: `C:\ClueHost`, or the folder of the existing install. |
| `--no-autostart` | Don't start the app with Windows; the service starts manually. |
| `--launch` | Open the app when it finishes, as the signed-in user (not elevated). |
| `--allow-downgrade` (also `/allow-downgrade`) | Install over a newer version (rolling back). |
| `--trust-gamepad-certificate <thumbprint>` | Agree to trust the virtual gamepad driver's certificate (see [Drivers](#drivers)). Only its exact thumbprint counts. |
| `--skip-drivers` (also `/skip-drivers`) | Don't install or remove drivers. |
| `--log <file>` (also `/log`) | Log file. Default: `%TEMP%\ClueHostSetup.log` (the elevated user's TEMP). |
| `--keep-config` | Uninstall: keep `config\` (settings, paired devices, apps). |

It asks for elevation (UAC) itself if it doesn't have it. Only one setup runs at a time.

### Exit codes

They follow msiexec's where it has one.

| Code | Meaning |
|---|---|
| 0 | Done. |
| 3010 | Done, Windows must restart (a driver, or a file that was in use). |
| 1603 | Failed. The log says why. |
| 1602 | Cancelled from the window. |
| 1223 | The UAC prompt was declined. |
| 1618 | Another ClueHost setup is running. |
| 1638 | A newer version is installed (see `--allow-downgrade`). |
| 1639 | Bad command line. |

### Silent update from the app

This is the contract for the update flow in the desktop app (the host update study, `docs/clue/host-update-study.md`):

1. Download `ClueHostSetup-<version>.exe` and its `.sha256` from the GitHub release, and check the hash.
2. Run `ClueHostSetup-<version>.exe --silent --launch` with `ShellExecute` and the `runas` verb, and exit the app. The installer stops anything running from the install folder anyway.
3. The installer replaces the files, keeps `config\`, starts the service and, with `--launch`, opens the new app.
4. 3010 means the update is done but a restart is pending; 1603 leaves the log in `%TEMP%\ClueHostSetup.log` (or the `--log` path). With `--launch` the new app opens in both 0 and 3010.

It updates in place: the folder, autostart and service stay as they were. It is self-contained: it downloads nothing. A roll back runs the older setup with `--allow-downgrade`. If an updater (`cluehost-updater.exe`) relaunches the app in the user's session, leave out `--launch`. `build.ps1` ships `cluehost-updater.exe` once the workspace has it.

Not done yet from the study's list: keeping a copy of the setup for roll back, a `%ProgramData%\ClueHost\update\` folder for SYSTEM and Administrators only, and installing only the drivers that changed (the driver scripts decide what to update).

## Build it

The installer embeds the whole install as a zip. To build it you need a CMake build of the host (see [Build from source](../../README.md#build-from-source)), Rust (`rustup`; `ui/rust-toolchain.toml` picks the version) and the MSYS2 UCRT64 `cmake`:

```bash
cmake --build build --target cluehost_setup
```

or, from PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\clue-setup\build.ps1 -BuildDir build
```

`build.ps1` is the one way to build it: the CMake target runs it, and so does CI. The release pipeline owns the CI step and calls `build.ps1 -BuildDir build -OutDir build/cluehost-setup -Version <ver> -CMake <cmake> -Cargo <cargo>`.

The output is `<OutDir>\ClueHostSetup-<version>.exe` (default `build\cluehost-setup\`) and `ClueHostSetup-<version>.exe.sha256`, which holds `<hash>  <file name>`.

The version is SemVer: `0.1.0`, or a prerelease such as `0.1.0-rc.1`. It appears in four places: the file name, the installer, Installed apps (`DisplayVersion`) and `HKLM\SOFTWARE\ClueHost\Version`. The update check compares versions by SemVer precedence, so `0.1.0-rc.1` < `0.1.0`. The version comes from the first of these that is set:
1. `-Version`;
2. `BUILD_VERSION`;
3. the `VERSION` file at the repo root;
4. `0.0.0-dev`. A `0.0.0` build is a dev build: it never blocks an update and is never blocked by one.

[`build.ps1`](../../packaging/windows/clue-setup/build.ps1) documents each step:

1. Builds the Rust workspace in `ui\` (release).
2. Stages the install: `cmake --install` of the `application`, `assets`, `virtual_display_driver` and `virtual_gamepad_driver` components, plus `sunshinesvc.exe` and the Rust binaries. `cluehost-setup.exe` without a payload becomes `uninstall.exe`.
   - The drivers come from the build tree's driver refresh targets, which the CMake target `cluehost_setup` runs first:
     - `refresh_sunshine_virtual_display_driver_assets` downloads the pinned display driver and the x64 Vulkan layer, and builds the x86 layer with MSVC (`VsDevCmd -arch=x86`).
     - `refresh_sunshine_virtual_gamepad_driver_assets` brings the VHF package; configure with `-DSUNSHINE_BUNDLE_VHF_GAMEPAD_DRIVER=ON` and the pinned package, as CI does.
   - The check in step 4 fails if the display driver, either Vulkan layer or the VHF package is missing. `-NoDrivers` builds a test setup without them, which must run with `--skip-drivers`.
   - It always ships `cluehost-app.exe` and `cluehostctl.exe`.
   - It ships `cluehost-xbox-mode.exe`, `cluehost-launch.exe`, `cluehost-optimize.exe` and `cluehost-updater.exe` once their crates are in the workspace.
3. Drops what ClueHost doesn't ship: Vibepollo's MSI scripts, the Playnite plugin and launcher, the SudoVDA driver, the CLI diagnostics.
4. Checks the stage, zips it, and builds `cluehost-setup` again with the zip compiled in (`CLUEHOST_SETUP_PAYLOAD`).

### Not done yet

- **Signing.** For now the setup and `uninstall.exe` ship unsigned, so SmartScreen warns. The release pipeline can sign the outer `ClueHostSetup-*.exe` after `build.ps1`. Signing the binaries inside would need a hook in `build.ps1` between staging and packing.
- **Signing the gamepad driver.** The pinned VHF package is signed with its producer's test certificate, hence the consent switch. A catalog signed by ClueHost (SignPath, or a certificate kept as a CI secret) would make it install like any driver, with no switch.
- **A clean PC.** The drivers haven't been installed by this setup on a clean PC yet (they were never installed on the development PC, which has other sessions' installs).
- **Releases.** The release pipeline (its own branch) publishes the setup and its `.sha256`.

## Testing it without touching the real install

These switches are for development. They let several test installs live next to the real one:

| Switch | What it does |
|---|---|
| `--test-id <id>` | Names become `ClueHostService-<id>`, `ClueHost (<id>)` and the firewall rules, the Run value, the uninstall key and the shortcuts get the same suffix. Default folder: `C:\ClueHost-<id>`. |
| `--port <n>` | Port written to a new `sunshine.conf`. |
| `--skip-drivers` | Don't install or remove drivers. |
| `--no-start` | Don't start the service. |
| `--no-shortcuts` | No shortcuts. |
| `--payload <folder or zip>` | Install from there instead of the embedded payload (`uninstall.exe` can then install). |
| `--preview <screen>` | Show a screen with sample data, no elevation, no changes: `install`, `update`, `progress`, `done`, `done-restart`, `done-warning`, `failed`, `uninstall`, `removing`, `removed`. |
| `--pack <folder> <zip>` | Build a payload zip (used by `build.ps1`). |

For example, a test install that uninstalls cleanly:

```powershell
.\ClueHostSetup-0.1.0.exe --silent --test-id t1 --dir C:\Temp\clue-t1 --port 58989 --skip-drivers --no-start
C:\Temp\clue-t1\uninstall.exe --silent --test-id t1 --skip-drivers
```

`cargo test -p cluehost-setup` covers the arguments, the config defaults and top-up, the payload (safe paths, `config\` kept, stale files removed), the progress spans, versions, and the gamepad consent (which thumbprint, the driver script's arguments).

To try the driver step without installing a driver, use a `--payload` folder whose `drivers\install-bundled-drivers.ps1`, `drivers\sunshine\install.ps1` and `drivers\vhf-gamepad\install.ps1` only log their arguments, with a made-up `catalog_signer_thumbprint` in `release-lock.json`.

## What was left out

The installer from Vibepollo (WiX MSI and a WPF bootstrapper) had these options. ClueHost is Windows-only and NVIDIA-only, so most of them have one right answer:

| Option | Now |
|---|---|
| Install folder | Kept: **Change** on the first screen, `--dir`. |
| Start the app with Windows | Kept: **Start with Windows**, `--no-autostart`. |
| Remove settings when uninstalling | Kept, reversed: **Keep settings and paired devices**, `--keep-config`. |
| Firewall rule checkbox | Always on. Without it Clue can't find the host. |
| Virtual display driver choice (Sunshine driver or legacy SudoVDA) | Always the Sunshine virtual display driver. SudoVDA isn't shipped. |
| Gamepad driver checkbox and the certificate consent page | One switch, **Virtual gamepad**, shown only while its certificate isn't trusted; `--trust-gamepad-certificate`. |
| DualSense USB/IP transport | Left out. Clue uses the virtual gamepad driver. |
| ViGEmBus | Not shipped, as upstream. Used if the PC already has it. |
| Tools components (audio-info, dxgi-info) | Left out. |
| Add to PATH | Left out. |
| Migrate the config from Sunshine or Apollo | Left out. ClueHost has its own config; an install.sh install is upgraded in place. |
| Playnite plugin and launcher | Left out. The game library is ClueHost's own. |
| Docs, website and support shortcuts | Left out. Only the ClueHost shortcut. |
| Uninstall: remove the display driver, remove the gamepad driver, factory reset | Automatic: the drivers go unless Vibepollo still uses them. **Keep settings** replaces factory reset. |
| Save logs | Always: `%TEMP%\ClueHostSetup.log`. |
