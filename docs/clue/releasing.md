# Releasing ClueHost

How ClueHost is versioned, built and released. The same rules as the Clue client
([DanielD2G/Clue](https://github.com/DanielD2G/Clue)), so both repositories release the same way.

## Version

- **One source:** [`VERSION.txt`](../../VERSION.txt), a single `X.Y.Z` line. ClueHost starts at
  **0.1.0**, alongside Clue 0.1.0. (It is `VERSION.txt`, not `VERSION`: the repository root is on
  the C++ include path, and on Windows a file named `VERSION` shadows the standard `<version>`
  header.)
- **Based on Vibepollo 2.24.0.** The Vibepollo tags still in the repository (2.x, 1.x) are
  upstream's and are never read for ClueHost's version.
- **Who reads it:**

  | Piece | How |
  |---|---|
  | Host (`sunshine.exe --version`, the web UI, the control pipe, and `ClueHostVersion` in `/serverinfo` for paired clients over HTTPS; `appversion` there is the GameStream protocol version and does not change) | [`cmake/prep/build_version.cmake`](../../cmake/prep/build_version.cmake) reads `VERSION.txt`; `BUILD_VERSION` overrides it |
  | Windows file versions | the numeric part, `X.Y.Z` |
  | Desktop app and tools (`ui/`) | the `version` in each `ui/*/Cargo.toml`, kept equal to `VERSION.txt` (CI checks it); `cluehost-app.exe`'s file version shows the build version (`CLUEHOST_VERSION`, set by CI), and the app shows the host's version |
  | Installer (`ClueHostSetup-<version>.exe`) | `build.ps1 -Version`, which CI passes from the build version |

- **Builds:** a release builds exactly the tag's version (`0.1.0`, `0.1.0-rc.1`). CI builds of pull
  requests and `master` are `X.Y.Z-ci.<run>`; a local build is plain `X.Y.Z`.

### Bumping the version

1. Set the new `X.Y.Z` in `VERSION.txt` and in the `version` of every `ui/*/Cargo.toml`, then run
   `cargo update --workspace --manifest-path ui/Cargo.toml` so `Cargo.lock` follows.
2. Add `release_notes/X.Y.Z.md` ([what goes in it](../../release_notes/README.md)).
3. Merge that to `master`. The CI job **Version and release checks** fails if the files disagree.

Patch for fixes, minor for new features, major once the host and Clue commit to a stable
protocol.

## Tags and release candidates

- `vX.Y.Z` is a final release, `vX.Y.Z-rc.N` (N from 1) a release candidate.
- The tag's `X.Y.Z` must equal `VERSION.txt` on the tagged commit, or the release fails. A release
  candidate doesn't touch `VERSION.txt`: `v0.1.0-rc.1` builds `0.1.0-rc.1` from a tree that says
  `0.1.0`.

## Making a release

1. Make sure `master` is green and `VERSION.txt` and `release_notes/X.Y.Z.md` are right.
2. Either push a tag:
   ```powershell
   git tag v0.1.0-rc.1 origin/master
   git push origin v0.1.0-rc.1
   ```
   or run **Actions → Release → Run workflow** on `master` with the version (`0.1.0-rc.1`). The
   manual run creates no tag: GitHub creates it on the built commit when you publish the draft.
3. [`.github/workflows/release.yml`](../../.github/workflows/release.yml) then:
   1. checks the version (shape, `VERSION.txt`, release notes for a final, no published release
      with that tag);
   2. builds the host, the desktop app and its tools, runs the tests, and builds the installer
      ([`ci-windows.yml`](../../.github/workflows/ci-windows.yml)). The build starts from the
      compiler cache (ccache) and the Rust cache that `master`'s CI saved, so a commit CI already
      built costs minutes, not an hour (see [Fast and cold release builds](#fast-and-cold-release-builds));
   3. signs the installer if SignPath is set up ([docs/signpath](../signpath/README.md));
   4. creates the **draft** release `vX.Y.Z` titled `ClueHost X.Y.Z` (a release candidate is
      marked as a prerelease) with the installer and `SHA256SUMS.txt`. A rerun replaces the draft.
4. Read the draft, download the installer, check it, and **Publish**. Publishing is always a person's
   call. Publishing creates the tag if it didn't exist; that tag push starts the workflow again,
   which sees the release is published and stops without building.

A published release is never replaced. To fix one, release the next version.

### Fast and cold release builds

By default a release build restores two caches before compiling: the ccache of the host's C++
objects and `ui/target` for the Rust workspace. Only CI runs on `master` (and releases run from
`master`) save them; pull requests, including ones from forks, can read them but never write them,
so everything a release reuses was compiled by our own workflows from merged code. The release
still compiles every file whose source, flags or compiler changed, stamps its own version, signs
the gamepad package with ClueHost's certificate, checks that the host reports that version, and
records the hashes in `SHA256SUMS.txt`, exactly as a cold build does.

The tests depend on the source, not on the version. When a CI run on `master` (a push or a manual
run, never a pull request) already passed on the exact commit being released, with every job
succeeded and the Windows build not skipped as docs-only, the release builds without the tests and
its summary links that run. Otherwise it runs them all.

To build a release from scratch instead, with no cache and every test, run **Actions → Release →
Run workflow** with **cold_build** ticked. A tag push always uses the caches. `CI` has the same switch
(**cold**) for a one-off cold build of `master` or a branch.

## The release page

The notes follow Clue's order:

1. An intro line, with a link to Clue and the Vibepollo version ClueHost is based on.
2. **Downloads**: a `File | Use it for` table with the two files a release ships,
   `ClueHostSetup-<version>.exe` and `SHA256SUMS.txt`.
3. One line on upgrading over earlier releases.
4. **Install**: the steps, including pairing with Clue.
5. **SHA-256**: the contents of `SHA256SUMS.txt`, which is also attached.
6. **Changes**: `release_notes/<version>.md` (for a release candidate, `release_notes/<version>.md`
   or else `X.Y.Z.md`), then the commits GitHub lists since the last published release (before the
   first release, since Vibepollo 2.24.0).

[`.github/scripts/release_notes.py`](../../.github/scripts/release_notes.py) writes it. An unsigned
build gets a warning about SmartScreen at the top.

## The installer

A release ships one installer, `ClueHostSetup-<version>.exe`, built by
`packaging/windows/clue-setup/build.ps1` ([docs/clue/installer.md](installer.md)) in the
installer steps of `ci-windows.yml`, plus `SHA256SUMS.txt`. The MSI inherited from Vibepollo is
no longer built or shipped.

New binaries from the Rust workspace in `ui/` (for example `cluehost-xbox-mode.exe`) are built by
`cargo build --workspace` with no CI change; the installer script decides what goes in the
installer.

## Update checks

Three places tell a user about a new release, all reading `DanielD2G/ClueHost`:

| Where | Reads | Announces |
|---|---|---|
| Host (tray notification, `/api/updates`) | `GET /releases`, [`src/update_release.h`](../../src/update_release.h) | a published release newer than the host with `ClueHostSetup-<version>.exe` (prereleases only when "notify pre-releases" is on) |
| Web UI | the same list, [`utils/updates.ts`](../../src_assets/common/assets/web/utils/updates.ts) | the same rule |
| Desktop app, Maintenance page | `GET /releases/latest`, [`maintenance/releases.rs`](../../ui/cluehost-app/src/maintenance/releases.rs) | the latest final release when newer |

Drafts are never announced. `0.1.0-rc.1 < 0.1.0-rc.2 < 0.1.0 < 0.1.1`. A release without the
installer is not announced by the host or the web UI. Updating the host from the client is studied separately (`docs/clue/host-update-study.md`).

## Signing

See [docs/signpath/README.md](../signpath/README.md). Without SignPath configured, releases are
unsigned and say so; nothing else changes.
