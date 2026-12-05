#!/usr/bin/env python3
"""Compose the body of a ClueHost GitHub release.

Sections, in the same order as Clue's releases: an intro line, Downloads, a compatibility
line, Install, SHA-256, Changes. See docs/clue/releasing.md.

    release_notes.py --version 0.1.0-rc.1 --dist dist --sums dist/SHA256SUMS.txt \
        --generated generated.md --signed false --out notes.md
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CLIENT_REPO = 'https://github.com/DanielD2G/Clue'
UPSTREAM = 'Vibepollo 2.24.0'

VERSION_RE = re.compile(r'^(\d+\.\d+\.\d+)(-rc\.\d+)?$')


def curated_notes(version: str) -> str | None:
    """release_notes/<version>.md, or for a release candidate release_notes/<X.Y.Z>.md."""
    base = VERSION_RE.match(version).group(1)
    for name in dict.fromkeys((version, base)):
        path = ROOT / 'release_notes' / f'{name}.md'
        if path.is_file():
            return path.read_text(encoding='utf-8').strip()
    return None


def downloads(dist: Path, version: str) -> list[tuple[str, str]]:
    rows = []
    for path in sorted(dist.iterdir()):
        name = path.name
        if name == f'ClueHostSetup-{version}.exe':
            use = 'Install or update ClueHost on a Windows 10 or 11 PC with an NVIDIA GPU.'
        elif name.endswith('.msi'):
            use = ('Interim installer, the one inherited from Vibepollo. '
                   'Install it only if you know you need it.')
        elif name.startswith('ClueHost-app-') and name.endswith('.zip'):
            use = 'The desktop app (`cluehost-app.exe`, `cluehostctl.exe`) for the interim installer.'
        elif name == 'SHA256SUMS.txt':
            use = 'SHA-256 of every file here, to check your download.'
        else:
            use = ''
        rows.append((name, use))
    return rows


def compose(version: str, dist: Path, sums: Path, generated: str, signed: bool) -> str:
    rows = downloads(dist, version)
    names = {name for name, _ in rows}
    new_installer = f'ClueHostSetup-{version}.exe' in names
    lines = [
        f'ClueHost {version} is the Windows host for [Clue]({CLIENT_REPO}), the Android '
        f'game-streaming client. Based on {UPSTREAM}.',
        '',
    ]
    if VERSION_RE.match(version).group(2):
        lines += ['> [!NOTE]', '> This is a release candidate, for testing before the final release.', '']
    if not signed:
        lines += [
            '> [!WARNING]',
            '> This build is not code-signed. Windows SmartScreen will warn that the publisher is '
            'unknown: choose **More info → Run anyway** after checking the SHA-256 below.',
            '',
        ]
    lines += ['## Downloads', '', '| File | Use it for |', '|---|---|']
    lines += [f'| `{name}` | {use} |' for name, use in rows]
    lines += ['']
    if new_installer:
        lines += [
            'Installs over earlier ClueHost releases and over a `tools/clue/install.sh` install in '
            '`C:\\ClueHost`, keeping your settings and paired devices. Vibepollo can stay installed '
            'next to it.',
        ]
    else:
        lines += [
            'This release ships the interim installer inherited from Vibepollo; ClueHost\'s own '
            'installer replaces it in a later release.',
        ]
    lines += ['', '## Install', '']
    if new_installer:
        lines += [
            f'1. Download `ClueHostSetup-{version}.exe` and run it. It asks for administrator rights '
            'once, installs the host, the desktop app and the drivers, and starts `ClueHostService`.',
            '2. Open **ClueHost** from the Start menu (it also waits in the tray).',
        ]
    else:
        lines += [
            '1. Run the `.msi`, then unzip the desktop app next to the installed host.',
            '2. Open `cluehost-app.exe`.',
        ]
    lines += [
        f'3. Pair: open [Clue]({CLIENT_REPO}) on the tablet (same network, which Windows must see '
        'as Private) and pick **ClueHost**. Clue shows a 4-digit PIN: type it on the app\'s '
        '**Pair** page with a name for the device.',
        '',
        '## SHA-256',
        '',
        '```text',
        sums.read_text(encoding='utf-8').strip(),
        '```',
        '',
        '## Changes',
        '',
    ]
    curated = curated_notes(version)
    if curated:
        lines += [curated, '']
    generated = generated.strip()
    if generated:
        if curated:
            lines += ['### Commits', '']
        # GitHub's generated notes start at "## What's Changed": nest them under this section.
        depth = 4 if curated else 3
        generated = re.sub(r'^(#{1,4}) ', lambda m: '#' * min(6, len(m.group(1)) + depth - 2) + ' ',
                           generated, flags=re.MULTILINE)
        lines += [generated, '']
    if not curated and not generated:
        lines += ['No changes listed.', '']
    return '\n'.join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--version', required=True)
    parser.add_argument('--dist', required=True, type=Path)
    parser.add_argument('--sums', required=True, type=Path)
    parser.add_argument('--generated', type=Path)
    parser.add_argument('--signed', choices=('true', 'false'), required=True)
    parser.add_argument('--require-curated', action='store_true',
                        help='fail when release_notes/<version>.md is missing')
    parser.add_argument('--out', required=True, type=Path)
    args = parser.parse_args()

    if not VERSION_RE.match(args.version):
        print(f'::error::{args.version} is not X.Y.Z or X.Y.Z-rc.N', file=sys.stderr)
        return 1
    if args.require_curated and curated_notes(args.version) is None:
        print(f'::error::release_notes/{args.version}.md is missing; a final release needs it.',
              file=sys.stderr)
        return 1
    generated = args.generated.read_text(encoding='utf-8') if args.generated else ''
    args.out.write_text(compose(args.version, args.dist, args.sums, generated, args.signed == 'true'),
                        encoding='utf-8', newline='\n')
    return 0


if __name__ == '__main__':
    sys.exit(main())
