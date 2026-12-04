"""Build CLI boundaries, using disposable directories for cleanup checks."""
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import build


class BuildCliTests(unittest.TestCase):
    def test_clean_rejects_a_path_outside_the_selected_target(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            cache = root / "build"
            cache.mkdir()
            keep = root / "keep"
            keep.mkdir()
            sentinel = keep / "user-file.txt"
            sentinel.write_text("preserve me")
            with patch.object(build, "BUILD_DIR", cache), \
                    patch.object(build, "DIST_DIR", root / "dist"), \
                    patch.object(build, "discover_targets", return_value=["p67-3.101.043"]), \
                    patch.object(sys, "argv", ["build.py", "--target", "../keep", "--clean"]):
                with self.assertRaises(SystemExit):
                    build.main()
            self.assertEqual(sentinel.read_text(), "preserve me")

    def test_clean_only_removes_the_known_targets_outputs(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target = "p67-3.101.043"
            outputs = [root / "build" / target, root / "dist" / target]
            for output in outputs:
                output.mkdir(parents=True)
                (output / "artifact").touch()
            keep = root / "build" / "other-target"
            keep.mkdir()
            with patch.object(build, "BUILD_DIR", root / "build"), \
                    patch.object(build, "DIST_DIR", root / "dist"), \
                    patch.object(build, "discover_targets", return_value=[target]), \
                    patch.object(sys, "argv", ["build.py", "--target", target, "--clean"]):
                build.main()
            self.assertTrue(keep.exists())
            self.assertTrue(all(not output.exists() for output in outputs))


if __name__ == "__main__":
    unittest.main()
