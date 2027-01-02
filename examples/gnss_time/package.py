# SPDX-License-Identifier: Apache-2.0
"""Run with python -m examples.gnss_time.package from the Core root."""
from pathlib import Path
import sys
import subprocess
from tempfile import TemporaryDirectory

from toolchain.cube_modules import shared_icon


def main():
    root = Path(__file__).resolve().parents[2]
    here = Path(__file__).resolve().parent
    dest = root / 'build' / 'gnss_time.cube'
    dest.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory() as tmp:
        icon = Path(tmp) / 'icon.bin'
        icon.write_bytes(shared_icon(root))
        subprocess.run([
            sys.executable, '-m', 'toolchain.cube_authoring',
            '--target', 'p67-3.101.043', '--source', here / 'src/main.c',
            '--manifest', here / 'cube/manifest.json', '--icon', icon,
            '--output', dest,
        ], check=True, cwd=root)


if __name__ == '__main__':
    main()
