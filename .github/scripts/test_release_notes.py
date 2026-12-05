#!/usr/bin/env python3
"""Checks for release_notes.py: python -m unittest discover -s .github/scripts -p test_release_notes.py"""
import tempfile
import unittest
from pathlib import Path

import release_notes


class ComposeTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dist = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def files(self, *names):
        for name in names:
            (self.dist / name).write_bytes(b'x')
        sums = self.dist / 'SHA256SUMS.txt'
        sums.write_text('abc  ClueHostSetup-0.1.0.exe\n', encoding='utf-8')
        return sums

    def test_sections_in_order(self):
        sums = self.files('ClueHostSetup-0.1.0.exe')
        body = release_notes.compose('0.1.0', self.dist, sums, '* a change', signed=True)
        headings = [line for line in body.splitlines() if line.startswith('## ')]
        self.assertEqual(headings, ['## Downloads', '## Install', '## SHA-256', '## Changes'])
        self.assertIn('[Clue](https://github.com/DanielD2G/Clue)', body.splitlines()[0])
        self.assertIn('| `ClueHostSetup-0.1.0.exe` | Install or update', body)
        self.assertIn('abc  ClueHostSetup-0.1.0.exe', body)
        self.assertIn('Installs over earlier ClueHost releases', body)
        self.assertNotIn('not code-signed', body)
        self.assertNotIn('release candidate', body)

    def test_release_candidate_unsigned_uses_base_notes(self):
        sums = self.files('ClueHostSetup-0.1.0-rc.1.exe')
        body = release_notes.compose('0.1.0-rc.1', self.dist, sums, '* a change', signed=False)
        self.assertIn('release candidate', body)
        self.assertIn('not code-signed', body)
        # No 0.1.0-rc.1.md: the 0.1.0 notes stand in, followed by the generated commit list.
        self.assertIn(release_notes.curated_notes('0.1.0'), body)
        self.assertIn('### Commits', body)

    def test_interim_msi(self):
        sums = self.files('ClueHost-0.1.0.msi', 'ClueHost-app-0.1.0-windows-x64.zip')
        body = release_notes.compose('0.1.0', self.dist, sums, '', signed=False)
        self.assertIn('Interim installer', body)
        self.assertIn('interim installer inherited from Vibepollo', body)

    def test_generated_headings_nest_under_changes(self):
        sums = self.files('ClueHostSetup-0.2.0.exe')
        generated = "## What's Changed\n* a change\n\n## New Contributors\n* someone"
        notes = release_notes.compose('0.2.0', self.dist, sums, generated, signed=True)
        # 0.2.0 has no curated notes, so the generated ones sit directly under "## Changes".
        self.assertIn("\n### What's Changed\n", notes)
        self.assertIn('\n### New Contributors\n', notes)
        self.assertNotIn("\n## What's Changed", notes)

    def test_version_shape(self):
        for good in ('0.1.0', '0.1.0-rc.1', '12.3.45-rc.98'):
            self.assertTrue(release_notes.VERSION_RE.match(good), good)
        for bad in ('v0.1.0', '0.1', '0.1.0-beta.1', '0.1.0-rc', '0.1.0-rc.1.2'):
            self.assertFalse(release_notes.VERSION_RE.match(bad), bad)


if __name__ == '__main__':
    unittest.main()
