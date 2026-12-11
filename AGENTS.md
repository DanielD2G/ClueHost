# ClueHost — fork rules (branch `rubylight-base`)

> **Moved.** This work continues in [`DanielD2G/ClueLight`](https://github.com/DanielD2G/ClueLight), a fork of Rubylight, on its branch `clue/main` (the product is being renamed ClueLight). It moved on 2026-12-11 at this branch's commit `ff8d232ac71ab7e8b968071e0f4e79f2dab9ba6f` (the merge of #40). `git subtree split --prefix=rubylight` of that commit is `cb7baeb4edc8943100c5c23aca5b0439da96e7f1`, whose tree `4c491d53ffa39c83d34ebaf582d16a66ff25fa3c` equals this branch's `rubylight/`; `clue/main` continues from it. This branch is kept as history and gets no further changes: open pull requests and issues for the Rubylight-based host in `DanielD2G/ClueLight`.

ClueHost is Clue's streaming host. **On this branch its host is Rubylight**, the Rust host by Ramazan Kara ([`RamazanKara/Rubylight`](https://github.com/RamazanKara/Rubylight), GPL-3.0), imported under `rubylight/` with its full history, plus ClueHost's own changes on top. `master` keeps the C++ host (a fork of Vibepollo) and is not touched from this branch. How the import was made, how to pull a newer Rubylight release and what has been ported from `master` are in [`docs/rubylight-base.md`](docs/rubylight-base.md). These rules apply to any person or agent who touches this branch.

## Language

- **Everything written to this repository and to GitHub is in English only:** code, comments, log and UI source strings, docs, studies, commit messages, branch names, PR and issue titles and descriptions, and release notes.
- Conversation with the owner may be in Spanish, but nothing in Spanish gets committed or posted.

## Upstream comes first

- `rubylight/` is Rubylight's tree. Upstream releases several times a day, and every line ClueHost changes there can conflict at the next merge. So:
  - Put ClueHost's code in **new files** (new modules, new crates) wherever possible, and keep edits to upstream files to the few lines that wire them in.
  - Mark every edit to an upstream file with a `// ClueHost:` comment, and list the file in `docs/rubylight-base.md` (section "Upstream files ClueHost changes").
  - Never reformat, rename or move upstream files. Never delete upstream files you don't use: a deleted file turns each upstream change to it into a conflict.
- Do not edit `rubylight/AGENTS.md` or `rubylight/CLAUDE.md`. They are upstream's rules for Rubylight itself; where they conflict with this file (product name, update source, client), this file wins on this branch.
- Rubylight's workflows sit in `rubylight/.github/`, where GitHub does not run them. This branch's CI is `.github/workflows/rubylight-base.yml`.

## Platform and clients

- **ClueHost is Windows-only.** The code, the drivers and the tests target Windows 11.
- **Clue is the client that matters.** Nightjar (Rubylight's own client) and other Moonlight clients may keep working, but they do not have to.
- **Gate features on capabilities, never on the host's name or version.** Clue detects what a host can do from what it announces.

## Launch modes

- The host publishes four launch modes, which Clue shows at the top of the Library, apart from the app list. On this branch they are built in (not entries of `apps.json`) and carry four reserved UUIDs that Clue recognises:
  - **Desktop** `7fffffe4-0000-4000-8000-00000000c1e0`: a single virtual screen that replaces the user's monitor (`exclusive` layout).
  - **Second screen** `7fffffe5-0000-4000-8000-00000000c1e0`: adds a virtual screen and leaves the monitor on (`extended` layout).
  - **Mirror** `7fffffe6-0000-4000-8000-00000000c1e0`: streams the user's monitor as it is, with no virtual screen.
  - **Xbox mode** `7fffffe7-0000-4000-8000-00000000c1e0`: Desktop's screen, with Windows in its Xbox mode (the full screen experience) for the length of the session. Published only if Windows supports it on that PC and `cluehost-xbox-mode.exe` is installed next to the host.
- Xbox mode is turned on and off by `cluehost-xbox-mode.exe` (`ui/cluehost-xbox-mode`), which the host runs as the user: `enter` is the last step of preparing the session and `exit` the first step when it ends. `exit` also puts back the windows that Windows minimizes when leaving the mode. On startup the host runs `recover`, which undoes a session that never ended; it never touches an Xbox mode the user turned on.

## Build and tests

- Rubylight's build: from a VS 2022 developer PowerShell, `rubylight\rust\build.ps1 -MsysRoot C:\msys64 -FetchDependencies -Stage Build` (see `docs/rubylight-base.md` for what it needs and downloads).
- ClueHost's tools in `ui/` (the Xbox mode helper and `cluehostctl`): from `ui/`, under `vcvars64.bat` (not Git Bash, whose `link.exe` shadows MSVC's), `cargo test --workspace` and `cargo clippy --workspace --all-targets`.
- To pair a test device from this PC without the console: `cluehostctl.exe pin <PIN> --name <NAME>` (`docs/cluehost-pairing.md`).
- Do not run the built host on a PC where Rubylight or ClueHost is installed and running: it uses the same ports and the same drivers.

## Repository

- Add files with explicit paths.
- `gh` points to the upstream repo by default: always pass `-R DanielD2G/ClueHost`.
- Pull requests for this branch go against `rubylight-base`, never against `master`.
