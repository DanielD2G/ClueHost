> [!IMPORTANT]
> **Moved.** This work continues in [`DanielD2G/ClueLight`](https://github.com/DanielD2G/ClueLight), a fork of Rubylight, on its branch `clue/main` (the product is being renamed ClueLight). It moved on 2026-12-11 at this branch's commit `ff8d232ac71ab7e8b968071e0f4e79f2dab9ba6f` (the merge of #40). `git subtree split --prefix=rubylight` of that commit is `cb7baeb4edc8943100c5c23aca5b0439da96e7f1`, whose tree `4c491d53ffa39c83d34ebaf582d16a66ff25fa3c` equals this branch's `rubylight/`; `clue/main` continues from it. This branch is kept as history and gets no further changes: open pull requests and issues for the Rubylight-based host in `DanielD2G/ClueLight`.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/logo-dark.svg">
    <img src="docs/readme/logo-light.svg" width="120" alt="Clue logo">
  </picture>
</p>

<h1 align="center">ClueHost — <code>rubylight-base</code></h1>

<p align="center">
  <b>The Windows game-streaming host for Clue, rebuilt on Rubylight.</b><br>
  <a href="https://github.com/DanielD2G/Clue">Clue Android client</a> · <a href="https://github.com/RamazanKara/Rubylight">Rubylight</a>
</p>

---

> [!IMPORTANT]
> This is the **`rubylight-base`** branch. Its host is [Rubylight](https://github.com/RamazanKara/Rubylight), the Rust host by Ramazan Kara, imported under [`rubylight/`](rubylight/) with its full history, plus ClueHost's own changes on top. The C++ host (a fork of Vibepollo 2.24.0) is on [`master`](https://github.com/DanielD2G/ClueHost/tree/master). Nothing here is released yet.

## What is on this branch

| Path | What it is |
|---|---|
| [`rubylight/`](rubylight/) | Rubylight's monorepo at its last imported release: the host (`rubylight/rust/`), its drivers, setup and web console, and its Android client Nightjar (`rubylight/client/`, which the host build also uses for its shared protocol crates) |
| [`ui/cluehost-xbox-mode`](ui/cluehost-xbox-mode) | The helper that switches Windows into and out of its Xbox mode for the Xbox mode launch mode |
| [`tools/clue/photon`](tools/clue/photon) | Native measurement tools (photon test, full-screen noise at a fixed rate) |
| [`docs/rubylight-base.md`](docs/rubylight-base.md) | How the import was made, how to pull a newer Rubylight release, and the inventory of ClueHost's features with what has been ported |
| [`docs/clue/`](docs/clue/), [`docs/cluehost/`](docs/cluehost/) | ClueHost's studies and measurements, written against the C++ host on `master` |

## Build

See [`docs/rubylight-base.md`](docs/rubylight-base.md#3-build). In short, from a Visual Studio 2022 developer PowerShell with MSYS2 UCRT64 installed:

```powershell
rubylight\rust\build.ps1 -MsysRoot C:\msys64 -FetchDependencies -Stage Build
```

CI builds every push to `rubylight-base` and every pull request against it ([`.github/workflows/rubylight-base.yml`](.github/workflows/rubylight-base.yml)).

## Credits

- **[Rubylight](https://github.com/RamazanKara/Rubylight)** by Ramazan Kara and contributors, the base of this branch.
- **[Vibepollo](https://github.com/Nonary/Vibepollo)**, **[Apollo](https://github.com/ClassicOldSong/Apollo)** and **[Sunshine](https://github.com/LizardByte/Sunshine)**, the hosts Rubylight and ClueHost's `master` descend from.
- **[Moonlight](https://moonlight-stream.org)**, whose Android client Clue forks.

Notices are in [NOTICE](NOTICE) and [`rubylight/NOTICE`](rubylight/NOTICE).

## License

GNU General Public License v3.0 ([LICENSE](LICENSE)), like Rubylight and the hosts before it.
