#!/usr/bin/env python3
"""Host checks for production runtime/components without a firmware runner.

    python3 tests/run_native_checks.py

Firmware calls are mocked; module parsing, registry, components and page owner
logic execute unchanged. ARM compilation/ELF and device checks remain separate.
"""
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def run(args):
    subprocess.run([str(arg) for arg in args], cwd=ROOT, check=True)


def main():
    with tempfile.TemporaryDirectory(prefix="chaos-native-checks-") as directory:
        out = Path(directory)
        libraries = {}
        sources = {
            "chaos_ui": "modules/Chaos-UI-Components/src/lib.rs",
            "chaos_module_resource_monitor": "modules/Chaos-Module-ResourceMonitor/src/lib.rs",
        }
        for name, source in sources.items():
            library = out / f"lib{name}.rlib"
            run(["rustc", "--edition=2021", "--crate-name", name, "--crate-type", "rlib", source, "-o", library])
            libraries[name] = library
        tests = [
            ("app_registration", "tests/app_registration.rs", []),
            ("ui_images", "tests/ui_images.rs", ["chaos_ui"]),
            ("io_access", "tests/io_access.rs", []),
            ("metrics", "tests/metrics.rs", []),
            ("settings_entry", "tests/settings_entry.rs", []),
            ("components", sources["chaos_ui"], []),
            ("resource_monitor", sources["chaos_module_resource_monitor"], []),
            ("homepage_runtime", "tests/homepage_runtime.rs", list(sources)),
        ]
        for name, source, dependencies in tests:
            print(f"[native] {name}", flush=True)
            command = ["rustc", "--edition=2021", "--test", source, "-o", out / name]
            for dependency in dependencies:
                command += ["--extern", f"{dependency}={libraries[dependency]}"]
            run(command)
            run([out / name])
        run([sys.executable, "-m", "unittest", "discover", "-s", "tests", "-p", "test_settings_abi.py"])


if __name__ == "__main__":
    main()
