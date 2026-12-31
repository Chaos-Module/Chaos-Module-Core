"""Check target isolation and exercise each N67-specific module entry."""
from pathlib import Path
import subprocess
import os
import shutil
import tempfile
import unittest

from toolchain.cube_modules import discover

ROOT = Path(__file__).resolve().parents[1]
IDS = {"gyro_pointer", "floating_dot", "screen_capture", "quick_app_animation",
       "system_appearance", "application_management"}


class N67Variants(unittest.TestCase):
    def test_host_lifecycle(self):
        with tempfile.TemporaryDirectory() as temp:
            sdk = Path(temp) / "libchaos_sdk.rlib"
            binary = Path(temp) / ("host.exe" if os.name == "nt" else "host")
            subprocess.run(["rustc", "--edition=2021", "--crate-name=chaos_sdk",
                            "--crate-type=rlib", "sdk/src/lib.rs", "-o", sdk], cwd=ROOT, check=True)
            subprocess.run(["rustc", "--edition=2021", "--test", "tests/n67_local_host.rs",
                            "--extern", f"chaos_sdk={sdk}", "-o", binary], cwd=ROOT, check=True)
            subprocess.run([binary], check=True)

    def test_variant_selection(self):
        for target in ("n67-3.1.190", "p67-3.101.043", "p67-4.103.053", "p65-3.100.031"):
            selected, _ = discover(ROOT, target)
            variants = {m["metadata"]["id"] for m in selected if m["source"].name == "n67.c"}
            self.assertEqual(variants, IDS if target.startswith("n67-") else set())
            for module in selected:
                if module["source"].name == "n67.c":
                    self.assertIsNone(module["rust_model"])
                    self.assertFalse(module["resources"])

    def test_module_callbacks(self):
        with tempfile.TemporaryDirectory() as temp:
            binary = Path(temp) / ("run.exe" if os.name == "nt" else "run")
            compiler = os.environ.get("CC") or shutil.which("cc") or shutil.which("clang") or "gcc"
            for entry in (ROOT / "modules").glob("Chaos-Module-*/src/n67.c"):
                with self.subTest(module=entry.parents[1].name):
                    subprocess.run([compiler, "-std=c11", "-Wall", "-Wextra", "-Werror",
                                    "-I", ROOT / "sdk/include", ROOT / "tests/n67_variants.c",
                                    entry, "-o", binary], check=True)
                    subprocess.run([binary], check=True, cwd=temp)
