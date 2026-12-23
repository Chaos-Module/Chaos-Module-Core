from contextlib import redirect_stderr
from io import StringIO
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import build
from toolchain.release import installer_names, publish


class ReleaseTests(unittest.TestCase):
    def test_installer_names_include_device(self):
        self.assertEqual(installer_names("p67-4.103.053"), {
            "core": "chaos-little-10pro.bin",
            "full": "chaos-full-10pro.bin",
        })
        self.assertEqual(installer_names("n67-3.1.190"), {
            "core": "chaos-little-9pro.bin",
            "full": "chaos-full-9pro.bin",
        })
        self.assertEqual(installer_names("p65-3.100.031"), {
            "core": "chaos-little-rw6.bin",
            "full": "chaos-full-rw6.bin",
        })

    @patch("build.shutil.rmtree", side_effect=AssertionError("unexpected cleanup"))
    def test_reject_conflicts_before_clean_or_build(self, _cleanup):
        for flags in (["--clean"], ["--approve-cube", "all"], ["--core"], ["--module", "keyboard"]):
            with self.subTest(flags=flags), patch.object(sys, "argv", [
                    "build.py", "--target", "p67-3.101.043", "release", *flags
            ]), redirect_stderr(StringIO()) as errors, self.assertRaises(SystemExit) as caught:
                build.main()
            self.assertEqual(caught.exception.code, 2)
            self.assertIn("release requires", errors.getvalue())

    def test_restore_previous_release_on_failed_rename(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            dest = root / "target"
            dest.mkdir()
            (dest / "old").touch()
            with self.assertRaises(FileNotFoundError):
                publish(root / "missing", dest)
            self.assertTrue((dest / "old").is_file())
            stage = root / "new"
            stage.mkdir()
            (stage / "new").touch()
            publish(stage, dest)
            self.assertEqual(list(dest.iterdir()), [dest / "new"])
