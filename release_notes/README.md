# Release notes

One Markdown file per ClueHost version, named after the version without the `v`:
`release_notes/0.1.0.md` for `v0.1.0`. Write it before you tag. The release workflow
([`.github/workflows/release.yml`](../.github/workflows/release.yml)) puts it under
**Changes** in the GitHub release, above the commit list GitHub generates.

- A release candidate (`v0.1.0-rc.1`) uses `0.1.0-rc.1.md` if it exists, otherwise `0.1.0.md`.
- A final release (`v0.1.0`) needs `0.1.0.md`: the workflow fails without it.
- Write only what this version changes, for people who use ClueHost: what is new, what is
  fixed, what to watch out for when updating.

The web UI also bundles these files as its offline changelog.

See [docs/clue/releasing.md](../docs/clue/releasing.md) for the whole release process.
