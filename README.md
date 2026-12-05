<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/logo-dark.svg">
    <img src="docs/readme/logo-light.svg" width="120" alt="Clue logo">
  </picture>
</p>

<h1 align="center">ClueHost</h1>

<p align="center">
  <b>The Windows game-streaming host built for Clue.</b><br>
  Streams your PC to the <a href="https://github.com/DanielD2G/Clue">Clue Android client</a> with a host that sits at its latency floor.<br>
  <a href="https://danield2g.github.io/Clue/"><b>danield2g.github.io/Clue</b></a>
</p>

<p align="center">
  <a href="https://github.com/DanielD2G/ClueHost/releases"><img alt="Release" src="https://img.shields.io/github/v/release/DanielD2G/ClueHost?include_prereleases&style=flat-square&color=1A9FFF"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/github/license/DanielD2G/ClueHost?style=flat-square&color=3DDC97"></a>
  <img alt="Platform: Windows" src="https://img.shields.io/badge/platform-Windows-0F1720?style=flat-square&logo=windows&logoColor=white">
  <a href="https://github.com/DanielD2G/ClueHost/actions/workflows/ci.yml"><img alt="Build" src="https://img.shields.io/github/actions/workflow/status/DanielD2G/ClueHost/ci.yml?branch=master&style=flat-square&label=build"></a>
  <a href="https://github.com/Nonary/Vibepollo"><img alt="Based on Vibepollo 2.24.0" src="https://img.shields.io/badge/based%20on-Vibepollo%202.24.0-262A31?style=flat-square"></a>
</p>

<p align="center">
  <img src="docs/readme/screenshots/pair.png" width="860" alt="The ClueHost desktop app on its Pair page: this PC is ready, one paired tablet, and the three steps to pair a new one.">
</p>

<p align="center">
  <a href="https://github.com/DanielD2G/Clue"><b>Get the Clue client for Android →</b></a>
</p>

---

## What is ClueHost?

ClueHost runs on your Windows gaming PC and streams it to **[Clue](https://github.com/DanielD2G/Clue)**, an Android client for tablets. It is a fork of [Vibepollo](https://github.com/Nonary/Vibepollo), which builds on [Apollo](https://github.com/ClassicOldSong/Apollo) and [Sunshine](https://github.com/LizardByte/Sunshine), so it speaks the same protocol: Clue gets ClueHost's extras, and stock Moonlight and Artemis clients keep working.

Every change on the host is measured against the upstream baseline before it lands, input comes before video and audio, and no queue in the pipeline grows past one frame. The measurements live in [`docs/clue/measurements/`](docs/clue/measurements/).

## Highlights

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/readme/icons/clue.svg" width="48" alt=""><br>
      <b>Made for Clue</b><br>
      Pairs with the Clue tablet app in three steps. Clue negotiates the host's optional extensions; other Moonlight clients connect as usual.
    </td>
    <td width="50%" valign="top">
      <img src="docs/readme/icons/app.svg" width="48" alt=""><br>
      <b>Native desktop app</b><br>
      A Rust app for pairing, apps, settings, logs and maintenance, with a tray icon. It talks to the host over a local pipe, not a browser.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <img src="docs/readme/icons/speed.svg" width="48" alt=""><br>
      <b>≈ 2.5 ms on the host</b><br>
      From the DWM present to the last packet sent at 165 fps. Most of it is NVENC itself (<a href="docs/clue/measurements/2026-12-02-165fps-host-breakdown.md">report</a>).
    </td>
    <td valign="top">
      <img src="docs/readme/icons/input.svg" width="48" alt=""><br>
      <b>Input first</b><br>
      Controller, touch and keyboard input run on their own high-priority thread instead of a shared task pool, and the host logs receive → inject time.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <img src="docs/readme/icons/timing.svg" width="48" alt=""><br>
      <b>Capture timing</b><br>
      Each frame carries its DWM present time, and Clue syncs clocks with the host, so capture → on-screen latency is measured on one clock.
    </td>
    <td valign="top">
      <img src="docs/readme/icons/hdr.svg" width="48" alt=""><br>
      <b>HDR10 end to end</b><br>
      HEVC Main10 with PQ metadata to an HDR tablet, with no measurable latency cost over SDR (<a href="docs/clue/measurements/2026-12-03-washed-out-colors.md">report</a>).
    </td>
  </tr>
  <tr>
    <td valign="top">
      <img src="docs/readme/icons/burst.svg" width="48" alt=""><br>
      <b>No burst stalls</b><br>
      A minimum QP (HEVC 23) is on by default: the first frame after a still scene drops from 2.5 MB to 710 kB, and the tablet stops hitching (<a href="docs/clue/measurements/2026-12-02-peaks.md">report</a>).
    </td>
    <td valign="top">
      <img src="docs/readme/icons/health.svg" width="48" alt=""><br>
      <b>Virtual display health</b><br>
      Detects when the virtual display driver falls back to software rendering and tells the client to restart the PC, instead of streaming at 50 fps.
    </td>
  </tr>
</table>

Everything Vibepollo 2.24.0 does is still here: per-client virtual displays at the tablet's resolution and refresh rate, display automation, Remote Monitor and Remote Input, Playnite sync, frame generation helpers and the rest of [its feature list](https://github.com/Nonary/Vibepollo#key-features).

## How it works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/how-it-works-dark.svg">
    <img src="docs/readme/how-it-works-light.svg" width="900" alt="On the Windows PC, the ClueHost service captures the desktop, encodes it with NVENC and sends it over UDP to Clue on an Android tablet; input comes back to a dedicated thread. The ClueHost app talks to the service over a local named pipe.">
  </picture>
</p>

The host runs as a Windows service under SYSTEM in your session, which the virtual display needs. The desktop app runs as you and drives the host through the `\\.\pipe\ClueHost.Control` named pipe ([design](docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md)).

Measured with a Lenovo Legion Tab (TB323FU) at 165 Hz, HEVC at 150 Mbps, over home Wi-Fi:

| Stage | Median | Source |
|---|---|---|
| DWM present → last packet sent (host) | ≈ 2.5 ms | [165 fps breakdown](docs/clue/measurements/2026-12-02-165fps-host-breakdown.md) |
| NVENC encode call | 1.4–1.9 ms | [165 fps breakdown](docs/clue/measurements/2026-12-02-165fps-host-breakdown.md) |
| Capture → frame complete on the tablet (host + Wi-Fi) | 4.7–4.9 ms | [165 fps breakdown](docs/clue/measurements/2026-12-02-165fps-host-breakdown.md) |
| Capture → on screen (includes ~17 ms in the tablet's compositor) | 22–24 ms | [165 fps breakdown](docs/clue/measurements/2026-12-02-165fps-host-breakdown.md) |
| Button → frame queued (native probe) | ~17 ms | [roadmap](docs/clue/ROADMAP.md) |

## Install and pair with Clue

ClueHost installs on its own: Vibepollo (Apollo) is not needed. If Vibepollo is installed, both can stay: ClueHost listens on base port **57989** (Vibepollo keeps 47989) and has its own service, `ClueHostService`. It needs Windows 10 or 11 and an NVIDIA GPU.

> [!NOTE]
> There is no published release yet. Build `ClueHostSetup-<version>.exe` from source (see [The installer](docs/clue/installer.md)), or download it from the `cluehost-installer` artifact of a CI run on `master`.

1. **Install**: run `ClueHostSetup-<version>.exe` and press **Install**. It installs to `C:\ClueHost` the host, `ClueHostService`, the desktop app (Start menu and desktop shortcuts, starts with Windows in the tray), the virtual display driver, the virtual gamepad driver (both drivers' certificates are shown before installing, see [Drivers](docs/clue/installer.md#drivers)), and the firewall rule (Private networks). Running it over an existing install updates it and keeps the config and the paired devices.
2. **Open** ClueHost from the last screen of the installer, or from the Start menu.
3. **Pair**: open Clue on the tablet (same network, and Windows must see it as a Private network) and pick **ClueHost**. Clue shows a 4-digit PIN: type it on the app's **Pair** page with a name for the device and press <kbd>Enter</kbd>.

To remove it, use **Settings > Apps > Installed apps > ClueHost**. It can keep the settings and paired devices for a later install.

<details>
<summary>Developer install, without the installer</summary>

From an elevated MSYS2 UCRT64 shell (only Administrators can write to the install folder), after [building](#build-from-source), `tools/clue/install.sh` copies the build to `C:\ClueHost` and adds the desktop app to the Start menu and to Windows sign-in (it starts in the tray). Then, once, from an elevated PowerShell, `tools\clue\setup-admin.ps1` creates the firewall rule and `ClueHostService` (automatic start; `-ManualApollo` sets Vibepollo's service to manual start, so ClueHost is the only host that starts with Windows) and locks the folder's permissions. This path reuses the drivers of an existing Vibepollo install. The installer can later upgrade such an install in place.

</details>

## The desktop app

<p align="center">
  <img src="docs/readme/screenshots/apps.png" width="49%" alt="The Apps page: the apps a paired device can launch, with covers.">
  <img src="docs/readme/screenshots/settings.png" width="49%" alt="The Settings page: Video settings grouped by codec and bitrate, with search.">
</p>

`cluehost-app.exe` replaces the browser UI for everyday use. Built with Rust and [GPUI](https://www.gpui.rs/), it lives in [`ui/cluehost-app`](ui/cluehost-app):

- **Pair**: approve requests with the tablet's PIN, rename or unpair devices, see who is connected and streaming.
- **Apps**: add, edit, reorder and delete the apps Clue can launch, with cover art.
- **Settings**: Video, Display, Input, Audio and Advanced, with search (<kbd>Ctrl</kbd>+<kbd>F</kbd>) and a command palette (<kbd>Ctrl</kbd>+<kbd>K</kbd>). Changes apply to the next stream.
- **Logs** and **Maintenance**: the live host log, host status, restart, and a check for new ClueHost releases.
- Closing the window keeps it in the tray. A second launch brings the window back.

`cluehostctl call <command> [json]` sends the same commands from a terminal.

The web UI from Vibepollo is still served by the host for anything the app does not cover yet.

## Build from source

You need [MSYS2](https://www.msys2.org) (UCRT64) with the packages listed in [docs/building.md](docs/building.md#windows), Node.js and npm (web UI), the .NET SDK (Playnite plugin) and [Rust](https://rustup.rs) (the desktop app, pinned in [`ui/rust-toolchain.toml`](ui/rust-toolchain.toml)).

```bash
# In an MSYS2 UCRT64 shell
git clone --recurse-submodules https://github.com/DanielD2G/ClueHost.git
cd ClueHost
cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build

# The desktop app and its CLI (install.sh builds them too)
cargo build --release --manifest-path ui/Cargo.toml -p cluehost-app -p cluehost-client
```

The app's icons and every ClueHost logo are generated from the Clue monogram by [`scripts/icons/clue-icons`](scripts/icons/clue-icons/src/main.rs):

```bash
cargo run --release --manifest-path scripts/icons/clue-icons/Cargo.toml
```

## Documentation

| Document | What it covers |
|---|---|
| [Roadmap and status](docs/clue/ROADMAP.md) | Phases, what is done and how the host is measured (Spanish) |
| [Measurements](docs/clue/measurements/) | Every A/B run behind the numbers above (Spanish) |
| [Desktop app design](docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md) | Architecture of the app and its control pipe |
| [Building](docs/building.md) | Full dependency list and build options (from upstream) |
| [Configuration](docs/configuration.md) | Every `sunshine.conf` option (from upstream) |
| [Troubleshooting](docs/troubleshooting.md) | Common problems and logs (from upstream) |

## Credits

ClueHost stands on the work of:

- **[Vibepollo](https://github.com/Nonary/Vibepollo)** by Nonary, the direct upstream (from tag 2.24.0).
- **[Apollo](https://github.com/ClassicOldSong/Apollo)** by ClassicOldSong, which Vibepollo builds on.
- **[Sunshine](https://github.com/LizardByte/Sunshine)** by LizardByte, the original open-source GameStream host.
- **[Moonlight](https://moonlight-stream.org)**, whose Android client Clue forks.
- **[DroidDeck](https://github.com/Droid-Deck/DroidDeck)**, whose visual language and motion the desktop app follows, as Clue does.

Third-party notices are in [NOTICE](NOTICE).

## License

ClueHost is licensed under the [GNU General Public License v3.0](LICENSE), like its upstream projects.
