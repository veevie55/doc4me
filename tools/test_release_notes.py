#!/usr/bin/env python3

from __future__ import annotations

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("release_notes.py")
COMMIT = "0123456789abcdef0123456789abcdef01234567"


class ReleaseNotesTests(unittest.TestCase):
    def run_generator(
        self, changelog: str, readme: str = "## ไฮไลต์ v1.2.4\n\n- Verified highlight.\n"
    ) -> tuple[subprocess.CompletedProcess[str], str]:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "notes.md"
            readme_source = root / "README.md"
            output = root / "release.md"
            source.write_text(changelog, encoding="utf-8")
            readme_source.write_text(readme, encoding="utf-8")
            result = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    COMMIT,
                    str(output),
                    "--repo",
                    "owner/repo",
                    "--commit",
                    COMMIT,
                    "--version",
                    "1.2.4",
                    "--readme",
                    str(readme_source),
                    "--changelog",
                    str(source),
                    "--unreleased-as",
                    "1.2.4 · 01234567",
                    "--date",
                    "2026-12-11",
                ],
                check=False,
                capture_output=True,
                text=True,
            )
            generated = output.read_text(encoding="utf-8") if output.exists() else ""
            return result, generated

    def test_unreleased_notes_do_not_repeat_older_releases(self) -> None:
        result, output = self.run_generator(
            "## [Unreleased]\n\n### Fixed\n\n- Fixed this release.\n\n"
            "## [1.2.3] - 2026-12-11\n\n- Older release.\n"
        )

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("## [1.2.4 · 01234567] - 2026-12-11", output)
        self.assertIn("- Fixed this release.", output)
        self.assertNotIn("Older release", output)

    def test_commit_section_does_not_repeat_older_releases(self) -> None:
        result, output = self.run_generator(
            "## [0123456] - 2026-12-11\n\n- Change from this commit.\n\n"
            "## [1.2.3] - 2026-12-10\n\n- Older release.\n"
        )

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("- Change from this commit.", output)
        self.assertNotIn("Older release", output)

    def test_empty_unreleased_section_blocks_release_notes(self) -> None:
        result, output = self.run_generator("## [Unreleased]\n\n## [1.2.3] - 2026-12-11\n\n- Older release.\n")

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("the [Unreleased] section is empty", result.stderr)
        self.assertEqual(output, "")

    def test_missing_readme_highlights_blocks_release_notes(self) -> None:
        result, output = self.run_generator("## [Unreleased]\n\n- Change this release.\n", "")

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("README must contain one non-empty '## ไฮไลต์ v1.2.4' section", result.stderr)
        self.assertEqual(output, "")

    def test_duplicate_readme_highlights_block_release_notes(self) -> None:
        readme = "## ไฮไลต์ v1.2.4\n\n- First.\n\n## ไฮไลต์ v1.2.4\n\n- Duplicate.\n"
        result, output = self.run_generator("## [Unreleased]\n\n- Change this release.\n", readme)

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("README must contain one non-empty '## ไฮไลต์ v1.2.4' section", result.stderr)
        self.assertEqual(output, "")

    def test_long_release_links_to_the_release_notes_file(self) -> None:
        result, output = self.run_generator("## [Unreleased]\n\n- " + ("x" * 130_000) + "\n")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(
            "https://github.com/owner/repo/blob/"
            "0123456789abcdef0123456789abcdef01234567/docs/RELEASE_NOTES.md#unreleased",
            output,
        )
        self.assertLess(len(output.encode("utf-8")), 125_000)


if __name__ == "__main__":
    unittest.main()
