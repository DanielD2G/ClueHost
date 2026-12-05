# ClueHost — fork rules

ClueHost is Clue's streaming host. It is a fork of [Vibepollo](https://github.com/Nonary/Vibepollo), which in turn comes from Sunshine and Apollo. Its only client is Clue, the moonlight-android fork that lives in the `Clue` repo. These rules apply to any person or agent who touches this code.

## Language

- **Everything written to this repository and to GitHub is in English only:** code, comments, log and UI source strings, docs, studies, commit messages, branch names, PR and issue titles and descriptions, and release notes.
- Translations of the product UI live only in the locale files (for example `src_assets/common/assets/web/public/assets/locale/*.json`).
- Conversation with the owner may be in Spanish, but nothing in Spanish gets committed or posted.

## Platform

- **ClueHost is Windows-only.** The code, the drivers and the tests target Windows 11.
- Code that only works on Linux or macOS can be removed when it gets in the way. It doesn't have to keep compiling.

## Compatibility

- **ClueHost only has to work with Clue.** Compatibility with Moonlight, Artemis or other clients is not required.
- Nor does it have to follow the behavior of Sunshine, Apollo or Vibepollo. If a stock piece is unneeded or in the way, it is changed or removed.
- The protocol can be changed as needed. A change that needs the client is made in both repos at once, with a PR in each.
- When removing stock code, remove only what is truly dead. If it isn't clear that it's unneeded, leave it for another change.

## Launch modes

- The host publishes four modes with fixed IDs (`src/launch_modes.h`). Clue shows them at the top of the Library, apart from the app list:
  - **Desktop**: a single virtual screen that replaces the user's monitor (`exclusive` layout).
  - **Second screen**: adds a virtual screen and leaves the monitor on (`extended` layout).
  - **Mirror**: streams the user's monitor as it is, with no virtual screen.
  - **Xbox mode**: Desktop's screen, with Windows in its Xbox mode (the full screen experience) for the length of the session. Published only if Windows supports it on that PC.
- Xbox mode is turned on and off by `cluehost-xbox-mode.exe` (`ui/cluehost-xbox-mode`), which the host runs as the user: `enter` is the last step of preparing the session and `exit` the first step when it ends. `exit` also puts back the windows that Windows minimizes when leaving the mode. On startup, the host runs `recover`: if a session never finished (the host hung) and Windows is still in the mode that session set, it takes Windows out of it and restores the windows. It never touches an Xbox mode the user turned on.
- Apps from the list always replace the monitor (`exclusive`), whatever the client picks.

## Build and tests

- Build: `export PATH=/c/msys64/ucrt64/bin:$PATH; ninja -C build sunshine`.
- Fast tests: `ctest -L fast` from `build`.
- Native app: from `ui/`, `cargo test -p cluehost-app` and `cargo clippy -p cluehost-app`.
- Local install: `tools/clue/install.sh` (installs to `C:/ClueHost`, with the `ClueHostService` service).

## Repository

- Never add `third-party/build-deps`, `src_assets/common/assets/web/generated/*` or `mockups/` to the index. Add files with explicit paths.
- `gh` points to the upstream repo by default: always pass `-R DanielD2G/ClueHost`.
