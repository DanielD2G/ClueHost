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
| The desktop app (`cluehost-app.exe`), `cluehostctl.exe`, the Xbox mode helper (`cluehost-xbox-mode.exe`), and the other ClueHost tools the build has (the game library's launcher and optimizer, the updater) | the install folder |
| Start menu and desktop shortcuts | all users |
| Start with Windows: `cluehost-app.exe --background` waits in the tray | `HKLM\...\Run\ClueHost` |
| The virtual display driver with its Vulkan HDR layer, and the virtual gamepad driver (see [Drivers](#drivers)) | through the bundled driver scripts |
| Firewall rules for the host and its capture helper, Private networks | Windows Defender Firewall |
| `config\sunshine.conf` with ClueHost's defaults, only if there is none | `config\` |
| `uninstall.exe`, and an entry in **Installed apps** | the install folder, `HKLM\...\Uninstall\ClueHost` |
| `Version` and `InstallPath`, for the app and its updater; `Certificates`, see [Drivers](#drivers) | `HKLM\SOFTWARE\ClueHost` |

The service runs the install folder's binaries as SYSTEM, so the folder doesn't inherit permissions from `C:\` (where Authenticated Users can modify). Every install sets them: SYSTEM and Administrators have full control, Users can read and run. `config\credentials` (the host's keys) is SYSTEM and Administrators only. The desktop app doesn't write to the folder.

### Drivers

Every driver ClueHost uses ships in the setup; nothing comes from Vibepollo. They install through `drivers\install-bundled-drivers.ps1` and each package's own `install.ps1`, the same scripts Vibepollo's MSI ran. `build.ps1` writes who signed each package's catalog to `drivers\signers.txt`, and the installer shows it before installing.

**Virtual display driver** (Sunshine Virtual Display driver, from the pinned `libvirtualdisplay` release). ClueHost can't stream without it, so it has no switch.
- Its catalog is signed with the producer's own self-signed certificate, `CN=Sunshine Virtual Display Release Signing`, thumbprint `37E100B2B382866FA7CE04EE33FE53DF53AEDC6D`. The driver's script adds it to LocalMachine `Root` and `TrustedPublisher`.
- When that would add it to a store that doesn't have it yet, the install screen says so first, with the certificate's name and thumbprint. Installing is the consent. A silent install trusts it too; `--help` says so as well.
- The **Vulkan HDR layer**, for 64-bit and 32-bit games, comes with it: `drivers\sunshine\vulkan-layer\VkLayer_sunshine_hdr.dll` and `VkLayer_sunshine_hdr_x86.dll`. The display driver's script registers both under `HKLM\SOFTWARE\Khronos\Vulkan\ImplicitLayers`, in the 64-bit and 32-bit registry views.

**Virtual gamepad** (VHF, the pinned `libvirtualgamepad` package): controllers, and also keyboard and mouse.
- Without it, controllers don't work: ViGEmBus isn't included, and the host only uses it if the PC already has it. Keyboard and mouse fall back to `SendInput`.
- The producer releases it **unsigned** on purpose (`"signing": {"channel": "msi-request-signing"}` in its release lock): whoever packages it signs it.
- **ClueHost signs it** with its own self-signed code-signing certificate, `CN=ClueHost Driver Signing`. In CI, [`sign-gamepad.ps1`](../../packaging/windows/clue-setup/sign-gamepad.ps1) signs the catalog and the device setup tool with the key from the `CLUEHOST_GAMEPAD_PFX_BASE64` and `CLUEHOST_GAMEPAD_PFX_PASSWORD` secrets. It uses upstream's verified pipeline (a copy of its `scripts/sign_daily_gamepad.ps1`, [`sign-vhf-package.ps1`](../../packaging/windows/clue-setup/sign-vhf-package.ps1): the producer's exact hashes in, catalog membership and signer checked out), and the public `.cer` ships next to the driver.
- The certificate's thumbprint, `C1EB109052BDAFCF353E226920FE6F9E14CAF64F`, is **pinned** in `src_assets/windows/drivers/vhf-gamepad/install.ps1` (`$pinnedGamepadSignerThumbprint`). That script adds a bundled certificate to LocalMachine `Root` and `TrustedPublisher` only if it is exactly that one; any other must already be trusted. `build.ps1` stops if the gamepad is signed by anything else, and so does the interim MSI's configure (`scripts/read_gamepad_certificate_identity.ps1`).
- Like the display driver, it has no switch: the install screen shows the certificate's name and thumbprint while it isn't trusted yet, and installing is the consent. A silent install trusts it too, and `--help` lists it.
- Without the pin or the secrets (a fork, or before the certificate exists), `sign-gamepad.ps1` warns and changes nothing. The catalog stays unsigned, `build.ps1` warns, and the setup leaves the driver out, saying so on the install screen ("Not in this build: its driver isn't signed, so controllers won't work").
- [`tools/clue/new-signing-cert.ps1`](../../tools/clue/new-signing-cert.ps1) created the certificate, once (2026-12-04; `-Rotate` makes a new one). It makes the certificate in memory (no store is touched), saves the PFX outside the repository, sets the two secrets with `gh secret set`, and writes the thumbprint into `install.ps1` for you to commit.
- **Installing it later**, without reinstalling ClueHost: `ClueHostSetup.exe --gamepad-only`, or the copy in the install folder, `C:\ClueHost\uninstall.exe --gamepad-only`, also with `--silent`. It shows the certificate and **Install**.
- **A gamepad driver already on the PC.** If a virtual gamepad root device already runs an equal or newer driver (Vibepollo's, say), it stays: the setup doesn't install ClueHost's and trusts nothing for it, and the install screen says so instead of showing the certificate. Otherwise ClueHost's driver goes in, also when an uninstall left an equal package staged in the Driver Store: the root device is created again (`Test-ActiveGamepadDeviceRetained` in the package's `install.ps1`; the setup asks Windows the same question first, in `ui/cluehost-setup/src/gamepad.rs`).
- **On uninstall**, `uninstall.exe` removes the gamepad driver only if an install of ClueHost put it there (`HKLM\SOFTWARE\ClueHost\GamepadDriverInstalled`): its root device and its Driver Store package, and its certificate from the stores the install added it to. A gamepad driver that was there before ClueHost stays, and the uninstaller says so.
- **The display driver's self-test.** After installing the display driver, its script opens a temporary display with `virtualdisplay_probe.exe`. The driver's control device admits only SYSTEM and the `SunshineVirtualDisplayBroker` service (the INF's `Security` SDDL), and the setup runs as an administrator, so the probe is denied (`native_error=5`) however healthy the driver is. A denial there is not a failed driver: if PnP reports the device healthy, the install ends there, with no revive and no restart; the host, which runs as SYSTEM, opens the control device at its first stream. Any other failure keeps the script's recovery (restart, disable/enable, restage, then a restart request).

**Certificates on uninstall.** Before the drivers install, the installer notes, per certificate, which of `Root` and `TrustedPublisher` already had it (`HKLM\SOFTWARE\ClueHost\Certificates`). It notes this at the first install and again for `--gamepad-only`; later updates keep the first note. `uninstall.exe` then takes each certificate out of the stores the install added it to, and puts it back into the ones that already had it. The display driver's own uninstall removes its certificate even if it was trusted before, so this step puts it back.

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
| Start | Location (**Change**), **Start with Windows**, the **Virtual display driver** and **Virtual gamepad driver** certificate notices (each only while its certificate isn't trusted yet and its driver will be installed; a gamepad driver that stays is shown as such, see [Drivers](#drivers)), **Install** (or **Update**) | **Keep settings and paired devices**, **Remove** |
| Working | progress bar and five steps | the same steps, removing |
| Done | **Open ClueHost**, or **Restart now** when a driver needs it | **Close**, or **Restart now** |
| Failed | the error, **Open log**, **Close** | the same |

`--gamepad-only` has its own start screen: the gamepad certificate and **Install**.

All the screens are in [`installer/screenshots`](installer/screenshots).

## Command line

```text
ClueHostSetup.exe [--silent] [--dir <folder>] [--no-autostart] [--launch] [--allow-downgrade]
                  [--skip-drivers] [--log <file>]
ClueHostSetup.exe --gamepad-only [--silent]
uninstall.exe     [--silent] [--delete-config] [--log <file>]
ClueHostSetup.exe --uninstall ...   same as uninstall.exe
ClueHostSetup.exe --help           the switches, and the certificates installing trusts
```

| Switch | What it does |
|---|---|
| `--silent` (also `/S`, `/silent`, `/quiet`, `/qn`) | No window. Progress goes to the log. |
| `--dir <folder>` | Install folder. Default: `C:\ClueHost`, or the folder of the existing install. |
| `--no-autostart` | Don't start the app with Windows; the service starts manually. |
| `--launch` | Open the app when it finishes, as the signed-in user (not elevated). Without it, an update that closed the open app opens it again anyway. |
| `--allow-downgrade` (also `/allow-downgrade`) | Install over a newer version (rolling back). |
| `--gamepad-only` | Install only the virtual gamepad driver again, from the install folder (works from `uninstall.exe` too). |
| `--help` (also `/?`) | The switches, and the certificates installing trusts, with their thumbprints. |
| `--skip-drivers` (also `/skip-drivers`) | Don't install or remove drivers. |
| `--log <file>` (also `/log`) | Log file. Default: `%TEMP%\ClueHostSetup.log` (the elevated user's TEMP). |
| `--delete-config` | Uninstall: delete `config\` too (settings, paired devices, apps). Without it they stay, in the window too (**Keep settings and paired devices** starts on). `--keep-config`, the old switch, is accepted and changes nothing. |

It asks for elevation (UAC) itself if it doesn't have it. Only one setup runs at a time.

### Exit codes

They follow msiexec's where it has one.

| Code | Meaning |
|---|---|
| 0 | Done. |
| 3010 | Done, Windows must restart (a driver, or a file that was in use). The log says which driver (`note: Windows has to restart to finish setting up the … driver`); the host runs meanwhile. |
| 1603 | Failed. The log says why. |
| 1602 | Cancelled from the window. |
| 1223 | The UAC prompt was declined. |
| 1618 | Another ClueHost setup is running. |
| 1638 | A newer version is installed (see `--allow-downgrade`). |
| 1639 | Bad command line. With `--silent` it shows no window, only this code. |

### Silent update from the app

This is the contract for the update flow in the desktop app (the host update study, `docs/clue/host-update-study.md`):

1. Download `ClueHostSetup-<version>.exe` and its `.sha256` from the GitHub release, and check the hash.
2. Run `ClueHostSetup-<version>.exe --silent --launch` with `ShellExecute` and the `runas` verb, and exit the app. The installer stops anything running from the install folder anyway.
3. The installer replaces the files, keeps `config\`, starts the service and, with `--launch`, opens the new app.
4. 3010 means the update is done but a restart is pending; 1603 leaves the log in `%TEMP%\ClueHostSetup.log` (or the `--log` path). With `--launch` the new app opens in both 0 and 3010.

It updates in place: the folder, autostart and service stay as they were. It is self-contained: it downloads nothing. A roll back runs the older setup with `--allow-downgrade`. If an updater (`cluehost-updater.exe`) relaunches the app in the user's session, leave out `--launch`; the installer still reopens an app it closed, and the app runs one copy, so the two don't clash. `build.ps1` ships `cluehost-updater.exe` once the workspace has it.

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

`build.ps1` is the one way to build it: the CMake target runs it, and so does CI. CI builds the Rust binaries in a job of their own with `build.ps1 -RustOnly -RustDir <dir> -Version <ver>`, beside the host, and the host job packs them with `build.ps1 -BuildDir build -OutDir build/cluehost-setup -Version <ver> -CMake <cmake> -RustDir <dir>`.

The output is `<OutDir>\ClueHostSetup-<version>.exe` (default `build\cluehost-setup\`) and `ClueHostSetup-<version>.exe.sha256`, which holds `<hash>  <file name>`.

The version is SemVer: `0.1.0`, or a prerelease such as `0.1.0-rc.1`. It appears in four places: the file name, the installer, Installed apps (`DisplayVersion`) and `HKLM\SOFTWARE\ClueHost\Version`. The update check compares versions by SemVer precedence, so `0.1.0-rc.1` < `0.1.0`. The version comes from the first of these that is set:
1. `-Version`;
2. `BUILD_VERSION`;
3. the `VERSION` file at the repo root;
4. `0.0.0-dev`. A `0.0.0` build is a dev build: it never blocks an update and is never blocked by one.

[`build.ps1`](../../packaging/windows/clue-setup/build.ps1) documents each step:

1. Builds the Rust workspace in `ui\` (release) into `-RustDir` (default `<OutDir>\rust`). `cluehost-setup` builds twice: with the uninstaller's version metadata (`uninstall.exe`), then with `CLUEHOST_SETUP_INSTALLER=1` and the installer's (`setup.exe`); only that crate relinks. With `-RustDir` and no `-RustOnly` it uses the binaries already there. Either way it checks that `setup.exe`, `uninstall.exe` and `cluehost-app.exe` report the version being built.
2. Stages the install: `cmake --install` of the `application`, `assets`, `virtual_display_driver` and `virtual_gamepad_driver` components, plus `sunshinesvc.exe` and the Rust binaries, `uninstall.exe` included.
   - The drivers come from the build tree's driver refresh targets, which `build.ps1` runs first (the CMake target `cluehost_setup` runs them as its dependencies and passes `-NoDriverRefresh`):
     - `refresh_sunshine_virtual_display_driver_assets` downloads the pinned display driver and the x64 Vulkan layer, and builds the x86 layer with MSVC (`VsDevCmd -arch=x86`).
     - `refresh_sunshine_virtual_gamepad_driver_assets` brings the VHF package; configure with `-DSUNSHINE_BUNDLE_VHF_GAMEPAD_DRIVER=ON` and the pinned package, as CI does.
   - The check in step 4 fails if the display driver, either Vulkan layer or the VHF package is missing. `-NoDrivers` builds a test setup without them, which must run with `--skip-drivers`.
   - The VHF package must already be signed by `sign-gamepad.ps1` for the setup to install the gamepad. Then configure with `-DSUNSHINE_LIBVIRTUALGAMEPAD_PREBUILT_DIR=<signed package>` and `-DSUNSHINE_ALLOW_LOCAL_VHF_GAMEPAD_TEST_PACKAGE=ON`, so the build accepts a package whose certificate ships next to it. A local build can sign with `sign-gamepad.ps1 -SourceRoot <producer package> -OutRoot <signed> -PfxPath <pfx>`.
   - It writes `drivers\signers.txt`, the signer of each driver catalog. An unsigned display driver catalog stops the build. An unsigned gamepad catalog gives a warning, and that setup leaves the gamepad out. A self-signed gamepad catalog whose signer isn't the thumbprint pinned in its `install.ps1` stops the build.
   - It always ships `cluehost-app.exe`, `cluehostctl.exe` and `cluehost-xbox-mode.exe` (the host offers Xbox mode only when the helper sits next to `sunshine.exe`).
   - It ships `cluehost-launch.exe`, `cluehost-optimize.exe` and `cluehost-updater.exe` once their crates are in the workspace.
3. Drops what ClueHost doesn't ship: Vibepollo's MSI scripts, the Playnite plugin and launcher, the SudoVDA driver, the CLI diagnostics.
4. Checks the stage, zips it (`--pack`), and adds the zip to a copy of `setup.exe` as an RCDATA resource (`--embed`); nothing is recompiled. `--check-payload` then reads the payload back from the finished setup.

### Not done yet

- **Signing.** For now the setup and `uninstall.exe` ship unsigned, so SmartScreen warns. The release pipeline can sign the outer `ClueHostSetup-*.exe` after `build.ps1`. Signing the binaries inside would need a hook in `build.ps1` between staging and packing.
- **The display driver with ClueHost's certificate too**, so a PC trusts one certificate instead of two (for later). It is signed by its producer's own self-signed certificate today.
- **SignPath Foundation**, if it accepts ClueHost: a publicly trusted signature, so Windows wouldn't need either self-signed certificate (being looked into separately).
- **The legacy MSI bootstrapper** (`packaging/windows/bootstrapper`) still approves only Nonary's nightly gamepad certificate. ClueHost ships this setup instead, so it was left as is.
- **The app**: it should say "controllers unavailable" when the virtual gamepad isn't installed, with a button that runs `uninstall.exe --gamepad-only`.
- **A clean PC.** This setup hasn't installed real drivers yet: there was no clean PC or VM, and the development PC runs other sessions' installs. The driver step was tested with stub scripts (see below).
- **Releases.** The release pipeline (`.github/workflows/`) publishes the setup and its `.sha256`.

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
| `--preview <screen>` | Show a screen with sample data, no elevation, no changes: `install`, `install-kept` (a PC whose gamepad driver stays), `update`, `gamepad`, `progress`, `done`, `done-restart`, `done-warning`, `failed`, `uninstall`, `removing`, `removed`. |
| `--pack <folder> <zip>` | Build a payload zip (used by `build.ps1`). |
| `--embed <zip> <exe>` | Add a payload zip to a copy of the setup as its embedded payload, replacing one it has (used by `build.ps1`). |
| `--check-payload <exe>` | Read the embedded payload of a setup without running it, and print its file count (used by `build.ps1`). |

For example, a test install that uninstalls cleanly:

```powershell
.\ClueHostSetup-0.1.0.exe --silent --test-id t1 --dir C:\Temp\clue-t1 --port 58989 --skip-drivers --no-start
C:\Temp\clue-t1\uninstall.exe --silent --test-id t1 --skip-drivers
```

`cargo test -p cluehost-setup` covers the arguments, the config defaults and top-up, the payload (safe paths, `config\` kept, stale files removed, embedding it in a copy of the binary and reading it back from the running copy), the progress spans, versions, the gamepad certificate (which thumbprint, the driver script's arguments), `signers.txt`, the certificate notes, the gamepad plan (an active equal or newer driver is kept and trusts nothing; a staged-only one doesn't count) and the uninstall wording. `packaging/windows/test_gamepad_certificate_trust.ps1` checks the gamepad script's trust rules with every store and driver call mocked, including that an empty pin trusts nothing and that a package left staged by an uninstall gets its root device back. `packaging/windows/test_driver_install_safety.ps1` checks `Test-ActiveGamepadDeviceRetained`.

To try the driver step without installing a driver, use a `--payload` folder whose `drivers\install-bundled-drivers.ps1`, `drivers\sunshine\install.ps1` and `drivers\vhf-gamepad\install.ps1` only log their arguments, with a made-up `catalog_signer_thumbprint` in `release-lock.json` and a matching line in `drivers\signers.txt`. Use thumbprints no store has, or ones already in both stores, so the test changes no trust.

## What was left out

The installer from Vibepollo (WiX MSI and a WPF bootstrapper) had these options. ClueHost is Windows-only and NVIDIA-only, so most of them have one right answer:

| Option | Now |
|---|---|
| Install folder | Kept: **Change** on the first screen, `--dir`. |
| Start the app with Windows | Kept: **Start with Windows**, `--no-autostart`. |
| Remove settings when uninstalling | Kept, reversed: **Keep settings and paired devices** (on by default), `--delete-config`. |
| Firewall rule checkbox | Always on. Without it Clue can't find the host. |
| Virtual display driver choice (Sunshine driver or legacy SudoVDA) | Always the Sunshine virtual display driver. SudoVDA isn't shipped. |
| Gamepad driver checkbox and the certificate consent page | Always installed, signed with ClueHost's certificate, which the install screen shows while it isn't trusted; `--gamepad-only` to install it again later. |
| DualSense USB/IP transport | Left out. Clue uses the virtual gamepad driver. |
| ViGEmBus | Not shipped, as upstream. Used if the PC already has it. |
| Tools components (audio-info, dxgi-info) | Left out. |
| Add to PATH | Left out. |
| Migrate the config from Sunshine or Apollo | Left out. ClueHost has its own config; an install.sh install is upgraded in place. |
| Playnite plugin and launcher | Left out. The game library is ClueHost's own. |
| Docs, website and support shortcuts | Left out. Only the ClueHost shortcut. |
| Uninstall: remove the display driver, remove the gamepad driver, factory reset | Automatic: the display driver goes unless Vibepollo still uses it; the gamepad driver goes only if ClueHost installed it. **Keep settings** replaces factory reset. |
| Save logs | Always: `%TEMP%\ClueHostSetup.log`. |
